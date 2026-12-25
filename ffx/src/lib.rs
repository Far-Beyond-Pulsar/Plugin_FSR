//! AMD FSR on a wgpu device that runs on Vulkan, through the FidelityFX SDK's
//! signed library.
//!
//! [`Ffx`] is the library, loaded while the program runs: nothing is linked,
//! and a machine without it gets an error. Each [`View`] keeps its history in
//! a context of its own, made for an output size and the largest render size
//! it takes. The library picks the FSR the card runs best (FSR 4 on Radeon RX
//! 6000 and later, FSR 3.1 elsewhere).
//!
//! The library's backend asks the *adapter* which shader features it has. A
//! device must have on every one of those it chooses by, or its pipelines are
//! made against the device's rules.
//!
//! Every call holds one lock, and a context lives until the GPU is done with
//! what it recorded.

mod ffi;

use std::ffi::{CStr, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ash::vk::{self, Handle as _};
use wgpu::hal::api::Vulkan;
use wgpu::{TextureUses, TextureView};

/// What the program loads, which finds the upscaler's own library next to it.
#[cfg(windows)]
const LIBRARY: &str = "amd_fidelityfx_loader_vk.dll";
/// AMD ships the library for Windows alone. This is the name it would have.
#[cfg(not(windows))]
const LIBRARY: &str = "libamd_fidelityfx_loader_vk.so";

/// Frames recorded and not done that a context has room for besides the one
/// being recorded: of its ring of four, recording a frame frees the views of
/// the one three before it.
const FRAMES_AHEAD: u32 = 2;

/// One frame of a view. Colour is linear and HDR, depth reversed without a far
/// plane, and motion where a texel's surface was minus where it is, in render
/// pixels.
pub struct Frame<'a> {
    pub color: &'a TextureView,
    pub depth: &'a TextureView,
    pub motion: &'a TextureView,
    /// How much of each texel must not accumulate.
    pub reactive: Option<&'a TextureView>,
    /// Storage, all of it written.
    pub output: &'a TextureView,
    pub render_size: [u32; 2],
    /// How far the jitter moved the picture, in render pixels.
    pub jitter: [f32; 2],
    /// Forget the frames before.
    pub reset: bool,
    /// Since the last frame.
    pub seconds: f32,
    /// The near plane's distance.
    pub near: f32,
    /// The vertical field of view, in radians.
    pub fov_y: f32,
}

/// AMD's library. Clones share it.
#[derive(Clone)]
pub struct Ffx(Arc<Library>);

struct Library {
    create: ffi::Create,
    destroy: ffi::Destroy,
    query: ffi::Query,
    dispatch: ffi::Dispatch,
    /// Nothing says the library can be called from two threads.
    calls: Mutex<()>,
}

impl Ffx {
    /// Loads the library from the first of `folders` that has it. It stays
    /// loaded.
    pub fn load(folders: &[PathBuf]) -> Result<Self, String> {
        let mut errors = Vec::new();
        let library = folders
            .iter()
            .find_map(|folder| {
                open(&folder.join(LIBRARY))
                    .map_err(|error| errors.push(error))
                    .ok()
            })
            .ok_or_else(|| errors.join("; "))?;
        // Never unloaded: the graphics driver may keep what it made.
        let library: &'static _ = Box::leak(Box::new(library));
        // SAFETY: the symbols have these types in `ffx_api.h`.
        unsafe {
            Ok(Self(Arc::new(Library {
                create: *symbol(library, "ffxCreateContext")?,
                destroy: *symbol(library, "ffxDestroyContext")?,
                query: *symbol(library, "ffxQuery")?,
                dispatch: *symbol(library, "ffxDispatch")?,
                calls: Mutex::new(()),
            })))
        }
    }

    /// The upscalers the library has for `device`, best first. An error where
    /// there is none.
    pub fn versions(&self, device: &wgpu::Device) -> Result<Vec<String>, String> {
        let vulkan = vulkan_device(device)?;
        let mut count = 0;
        let mut names = Vec::new();
        // How many there are, then their names.
        for _ in 0..2 {
            names.resize(count as usize, ptr::null());
            let mut query = ffi::QueryVersions {
                header: header(ffi::QUERY_VERSIONS),
                create: ffi::CREATE_UPSCALE,
                device: &vulkan,
                count: &mut count,
                ids: ptr::null_mut(),
                names: match names.is_empty() {
                    true => ptr::null_mut(),
                    false => names.as_mut_ptr(),
                },
            };
            let _calls = self.0.lock();
            // SAFETY: the array holds `count`, and all of it outlives the call.
            check(unsafe { (self.0.query)(ptr::null_mut(), &mut query.header) })?;
        }
        names.truncate(count as usize);
        match names.is_empty() {
            true => Err("the library has no upscaler for this device".into()),
            // SAFETY: the library's own strings, or null.
            false => Ok(names.iter().map(|name| unsafe { text(*name) }).collect()),
        }
    }
}

impl Library {
    fn lock(&self) -> MutexGuard<'_, ()> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A context of the library's, with what it must not outlive.
struct Context {
    raw: ffi::Context,
    ffx: Ffx,
    device: wgpu::Device,
    /// Frames recorded that the GPU has not finished.
    ahead: AtomicU32,
    /// What it was made from, which the library may read until it is gone.
    _made_from: Box<Descriptions>,
}

struct Descriptions {
    upscale: ffi::CreateUpscale,
    version: ffi::CreateUpscaleVersion,
    vulkan: ffi::CreateVulkan,
}

// SAFETY: the library has no thread of its own to stay on; it is used under
// its lock, and nothing else reads the pointers.
unsafe impl Send for Context {}
// SAFETY: as above.
unsafe impl Sync for Context {}

impl Drop for Context {
    fn drop(&mut self) {
        let _calls = self.ffx.0.lock();
        // SAFETY: no view and no GPU work uses it, and the device lives.
        let result = unsafe { (self.ffx.0.destroy)(&mut self.raw, ptr::null()) };
        if let Err(error) = check(result) {
            log::warn!("FSR: a context was not freed: {error}");
        }
    }
}

/// FSR for one view, with its history.
pub struct View {
    context: Arc<Context>,
    largest: [u32; 2],
    output: [u32; 2],
    version: String,
}

impl View {
    /// A view without history, for frames up to `largest` upscaled to
    /// `output`. Slow. `check` has the library look at what it is given and
    /// log what it finds.
    pub fn new(
        ffx: &Ffx,
        device: &wgpu::Device,
        largest: [u32; 2],
        output: [u32; 2],
        check_frames: bool,
    ) -> Result<Self, String> {
        let checked = match check_frames {
            true => ffi::ENABLE_DEBUG_CHECKING,
            false => 0,
        };
        let mut made_from = Box::new(Descriptions {
            upscale: ffi::CreateUpscale {
                header: header(ffi::CREATE_UPSCALE),
                flags: ffi::ENABLE_HIGH_DYNAMIC_RANGE
                    | ffi::ENABLE_DEPTH_INVERTED
                    | ffi::ENABLE_DEPTH_INFINITE
                    | ffi::ENABLE_AUTO_EXPOSURE
                    | ffi::ENABLE_DYNAMIC_RESOLUTION
                    | checked,
                max_render_size: largest,
                max_upscale_size: output,
                message: Some(message),
            },
            version: ffi::CreateUpscaleVersion {
                header: header(ffi::CREATE_UPSCALE_VERSION),
                version: ffi::UPSCALER_VERSION,
            },
            vulkan: ffi::CreateVulkan {
                header: header(ffi::CREATE_VULKAN),
                device: vulkan_device(device)?,
            },
        });
        made_from.version.header.next = &mut made_from.vulkan.header;
        made_from.upscale.header.next = &mut made_from.version.header;
        let mut raw = ptr::null_mut();
        let calls = ffx.0.lock();
        // SAFETY: the descriptions are linked and live as long as the context.
        check(unsafe { (ffx.0.create)(&mut raw, &mut made_from.upscale.header, ptr::null()) })?;
        let mut provider = ffi::QueryProviderVersion {
            header: header(ffi::QUERY_PROVIDER_VERSION),
            id: 0,
            name: ptr::null(),
        };
        // SAFETY: the context was just made; the name is the library's own.
        let version = unsafe {
            match (ffx.0.query)(&mut raw, &mut provider.header) {
                0 => text(provider.name),
                _ => text(ptr::null()),
            }
        };
        drop(calls);
        Ok(Self {
            context: Arc::new(Context {
                raw,
                ffx: ffx.clone(),
                device: device.clone(),
                ahead: AtomicU32::new(0),
                _made_from: made_from,
            }),
            largest,
            output,
            version,
        })
    }

    /// Whether it takes frames of `render` upscaled to `output`.
    pub fn takes(&self, render: [u32; 2], output: [u32; 2]) -> bool {
        self.output == output && (0..2).all(|i| (1..=self.largest[i]).contains(&render[i]))
    }

    /// The largest render size it takes.
    pub fn largest(&self) -> [u32; 2] {
        self.largest
    }

    /// The FSR the library picked, by AMD's name.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// Commands that upscale `frame`, to submit in this order with nothing
    /// between them, after what writes the inputs. Waits for the GPU where
    /// more frames are under way than the library has room for.
    pub fn upscale(&mut self, frame: &Frame<'_>) -> Result<Vec<wgpu::CommandBuffer>, String> {
        if !self.takes(frame.render_size, self.output) {
            return Err(format!(
                "it was made for {:?}, not {:?}",
                self.largest, frame.render_size
            ));
        }
        let read = |view| picture(view, false);
        let color = read(frame.color)?;
        let depth = read(frame.depth)?;
        let motion = read(frame.motion)?;
        let reactive = frame.reactive.map(read).transpose()?.unwrap_or(NONE);
        let output = picture(frame.output, true)?;
        let depth_image = vk::Image::from_raw(depth.image as usize as u64);

        let context = &self.context;
        let device = &context.device;
        for wait in [wgpu::PollType::Poll, wgpu::PollType::wait_indefinitely()] {
            if context.ahead.load(Ordering::Acquire) > FRAMES_AHEAD {
                device.poll(wait).map_err(|error| error.to_string())?;
            }
        }

        let encoder = |label| {
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(label) })
        };
        let inputs = [frame.color, frame.depth, frame.motion]
            .into_iter()
            .chain(frame.reactive);
        let mut barriers = encoder("FSR Inputs");
        barriers.transition_resources(
            std::iter::empty(),
            inputs
                .clone()
                .map(|view| (view, TextureUses::RESOURCE))
                .chain([(frame.output, TextureUses::STORAGE_READ_WRITE)])
                .map(|(view, state)| wgpu::TextureTransition {
                    texture: view.texture(),
                    selector: None,
                    state,
                }),
        );

        let mut dispatch = ffi::DispatchUpscale {
            header: header(ffi::DISPATCH_UPSCALE),
            commands: ptr::null_mut(),
            color,
            depth,
            motion,
            exposure: NONE,
            reactive,
            transparency_and_composition: NONE,
            output,
            jitter: frame.jitter,
            motion_scale: [1.0; 2],
            render_size: frame.render_size,
            upscale_size: self.output,
            sharpen: false,
            sharpness: 0.0,
            frame_time_ms: frame.seconds * 1000.0,
            pre_exposure: 1.0,
            reset: frame.reset,
            // Reversed, so the far plane's is the smaller.
            camera_near: f32::MAX,
            camera_far: frame.near,
            camera_fov_y: frame.fov_y,
            view_space_to_meters: 1.0,
            flags: 0,
        };
        let mut commands = encoder("FSR");
        // SAFETY: the context is this device's and the library is locked; the
        // pictures' textures outlive the GPU's work (`keep_until_done`), and
        // every state is left as wgpu knows it.
        let recorded = unsafe {
            commands.as_hal_mut::<Vulkan, _, _>(|commands| {
                let commands = commands?.raw_handle();
                let hal = device.as_hal::<Vulkan>()?;
                let mut raw = context.raw;
                dispatch.commands = pointer(commands);
                // wgpu reads a depth texture in a layout of its own; the
                // library reads all it is given in one.
                lend_depth(hal.raw_device(), commands, depth_image, true);
                let result = {
                    let _calls = context.ffx.0.lock();
                    (context.ffx.0.dispatch)(&mut raw, &dispatch.header)
                };
                lend_depth(hal.raw_device(), commands, depth_image, false);
                Some(result)
            })
        };
        check(recorded.ok_or("it needs Vulkan")?)?;

        let texture = frame.output.texture();
        if [texture.width(), texture.height()] == self.output {
            // wgpu did not see FSR write it, and would clear it before its
            // next use.
            // SAFETY: FSR writes every texel of the output's size.
            unsafe { texture.mark_externally_initialized() };
        }
        context.ahead.fetch_add(1, Ordering::AcqRel);
        let views: Vec<TextureView> = inputs.chain([frame.output]).cloned().collect();
        let kept = context.clone();
        commands.on_submitted_work_done(move || {
            kept.ahead.fetch_sub(1, Ordering::AcqRel);
            drop((kept, views));
        });
        Ok(vec![barriers.finish(), commands.finish()])
    }
}

/// Moves `depth` from the layout wgpu reads it in to the library's, or back.
///
/// # Safety
/// `commands` is recording on `device`, and `depth` is a depth image of it in
/// the layout moved from.
unsafe fn lend_depth(
    device: &ash::Device,
    commands: vk::CommandBuffer,
    depth: vk::Image,
    to_library: bool,
) {
    let wgpu = (
        vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
        vk::PipelineStageFlags::ALL_COMMANDS,
        vk::AccessFlags::SHADER_READ | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ,
    );
    let library = (
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        vk::PipelineStageFlags::COMPUTE_SHADER,
        vk::AccessFlags::SHADER_READ,
    );
    let (from, to) = match to_library {
        true => (wgpu, library),
        false => (library, wgpu),
    };
    let barrier = vk::ImageMemoryBarrier::default()
        .image(depth)
        .old_layout(from.0)
        .new_layout(to.0)
        .dst_access_mask(to.2)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::DEPTH,
            base_mip_level: 0,
            level_count: vk::REMAINING_MIP_LEVELS,
            base_array_layer: 0,
            layer_count: vk::REMAINING_ARRAY_LAYERS,
        });
    // SAFETY: the caller's.
    unsafe {
        device.cmd_pipeline_barrier(
            commands,
            from.1,
            to.1,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[barrier],
        );
    }
}

const NONE: ffi::Resource = ffi::Resource {
    image: ptr::null_mut(),
    ty: 0,
    format: 0,
    width: 0,
    height: 0,
    depth: 0,
    mip_count: 0,
    flags: 0,
    usage: 0,
    state: 0,
};

fn picture(view: &TextureView, written: bool) -> Result<ffi::Resource, String> {
    let texture = view.texture();
    // SAFETY: only read, while `view` is borrowed.
    let image = unsafe {
        texture
            .as_hal::<Vulkan>()
            .ok_or("it needs Vulkan")?
            .raw_handle()
    };
    let (usage, state) = match (written, texture.format().has_depth_aspect()) {
        (true, _) => (ffi::USAGE_UNORDERED_ACCESS, ffi::STATE_UNORDERED_ACCESS),
        (_, true) => (ffi::USAGE_DEPTH_TARGET, ffi::STATE_COMPUTE_READ),
        _ => (0, ffi::STATE_COMPUTE_READ),
    };
    Ok(ffi::Resource {
        image: pointer(image),
        ty: ffi::TEXTURE_2D,
        format: format(texture.format())?,
        width: texture.width(),
        height: texture.height(),
        depth: 1,
        mip_count: 1,
        flags: 0,
        usage,
        state,
    })
}

/// `FfxApiSurfaceFormat` of the formats a frame comes in.
fn format(format: wgpu::TextureFormat) -> Result<u32, String> {
    use wgpu::TextureFormat as Wgpu;
    Ok(match format {
        Wgpu::Rgba32Float => 3,
        Wgpu::Rgba16Float => 4,
        Wgpu::Rg11b10Ufloat => 16,
        Wgpu::Rg16Float => 18,
        Wgpu::R16Float => 21,
        Wgpu::R8Unorm => 25,
        Wgpu::R32Float | Wgpu::Depth32Float => 28,
        other => return Err(format!("it takes no {other:?} texture")),
    })
}

fn vulkan_device(device: &wgpu::Device) -> Result<ffi::VulkanDevice, String> {
    // SAFETY: the handles are only read, and are the device's own.
    unsafe {
        let hal = device.as_hal::<Vulkan>().ok_or("it needs Vulkan")?;
        let instance = hal.shared_instance().raw_instance();
        Ok(ffi::VulkanDevice {
            device: pointer(hal.raw_device().handle()),
            physical_device: pointer(hal.raw_physical_device()),
            get_device_proc_addr: instance.fp_v1_0().get_device_proc_addr as *mut c_void,
        })
    }
}

fn pointer(handle: impl vk::Handle) -> *mut c_void {
    handle.as_raw() as usize as *mut c_void
}

fn header(ty: u64) -> ffi::Header {
    ffi::Header {
        ty,
        next: ptr::null_mut(),
    }
}

/// `FfxApiReturnCodes`.
fn check(result: u32) -> Result<(), String> {
    Err(match result {
        0 => return Ok(()),
        2 => "the library does not know what it was asked".into(),
        3 => "the graphics driver refused a call of the library's".into(),
        4 => "the library has no upscaler for this device".into(),
        5 => "out of memory".into(),
        6 => "the library refused a parameter".into(),
        7 => "the library's upscaler is older than the plugin".into(),
        other => format!("the library failed ({other})"),
    })
}

/// # Safety
/// `text` ends in zero, or is null.
unsafe fn text(text: *const std::ffi::c_char) -> String {
    match text.is_null() {
        true => "unnamed".into(),
        // SAFETY: the caller's.
        false => unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned(),
    }
}

/// The library's messages, in the log.
unsafe extern "C" fn message(kind: u32, text: *const ffi::Wide) {
    if text.is_null() {
        return;
    }
    // SAFETY: the library's string, which ends in zero.
    let text = unsafe {
        let length = (0..).take_while(|i| *text.add(*i) != 0).count();
        std::slice::from_raw_parts(text, length)
    };
    #[cfg(windows)]
    let text = String::from_utf16_lossy(text);
    #[cfg(not(windows))]
    let text: String = text.iter().filter_map(|c| char::from_u32(*c)).collect();
    let level = match kind {
        ffi::MESSAGE_ERROR => log::Level::Error,
        _ => log::Level::Warn,
    };
    log::log!(level, "FSR: {}", text.trim_end());
}

#[cfg(windows)]
fn open(path: &Path) -> Result<libloading::Library, String> {
    use libloading::os::windows::{
        LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library,
    };
    // What it needs comes from its own folder or the system's, never from the
    // folder the program was started in.
    let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
    // SAFETY: AMD's library, whose start-up code asks nothing of the program.
    unsafe { Library::load_with_flags(path, flags) }
        .map(Into::into)
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(not(windows))]
fn open(path: &Path) -> Result<libloading::Library, String> {
    // SAFETY: as on Windows.
    unsafe { libloading::Library::new(path) }
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// # Safety
/// `name` is of type `T` in the library.
unsafe fn symbol<T>(
    library: &'static libloading::Library,
    name: &str,
) -> Result<libloading::Symbol<'static, T>, String> {
    // SAFETY: the caller's.
    unsafe { library.get(name.as_bytes()) }.map_err(|error| error.to_string())
}
