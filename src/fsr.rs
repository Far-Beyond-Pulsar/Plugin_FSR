//! FSR on AMD's library, through `fsr_ffx` (`ffx/`).
//!
//! The library is loaded once, when a project first asks for FSR. A view's
//! history is in a context made for an output size and the largest render size
//! seen: it is kept while the render size moves below that, and made again,
//! without its history, above it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use engine_backend::services::device_extensions;
use fsr_ffx::Ffx;
use helio_pass_external_upscaler::{Engine, Evaluator, Frame};

/// The process's FSR.
pub fn engine() -> Arc<dyn Engine> {
    static FSR: OnceLock<Arc<Fsr>> = OnceLock::new();
    FSR.get_or_init(Default::default).clone()
}

/// The library, where it has an upscaler for the device that asked last.
#[derive(Default)]
struct Fsr(Mutex<Option<(wgpu::Device, Option<Ffx>)>>);

impl Fsr {
    fn on(&self, device: &wgpu::Device) -> Option<Ffx> {
        let mut held = self.0.lock().unwrap();
        if held.as_ref().is_none_or(|(of, _)| of != device) {
            let ffx = open(device)
                .inspect_err(|error| log::warn!("FSR does not run here: {error}"))
                .ok();
            *held = Some((device.clone(), ffx));
        }
        held.as_ref().and_then(|(_, ffx)| ffx.clone())
    }
}

fn open(device: &wgpu::Device) -> Result<Ffx, String> {
    static LIBRARY: OnceLock<Result<Ffx, String>> = OnceLock::new();
    if !device_extensions::has_all(device, device_extensions::SHADERS) {
        return Err("it needs Vulkan, on a card with 8-bit storage".into());
    }
    let ffx = LIBRARY
        .get_or_init(|| Ffx::load(&library_folders()))
        .clone()?;
    let versions = ffx.versions(device)?;
    log::info!("FSR here: {}", versions.join(", "));
    Ok(ffx)
}

/// Where AMD's library is: beside the program in a shipped game, or where the
/// editor downloaded it.
fn library_folders() -> Vec<PathBuf> {
    let sdk = match std::env::var_os("FSR_SDK") {
        Some(sdk) => PathBuf::from(sdk),
        None => pulsar_install_layout::external_dir().join(downloaded()),
    };
    let program = std::env::current_exe().ok();
    program
        .and_then(|program| Some(program.parent()?.to_owned()))
        .into_iter()
        .chain([sdk.join("signedbin")])
        .collect()
}

/// The SDK's folder among the downloaded files, by this plugin's descriptor.
fn downloaded() -> PathBuf {
    let plugin = pulsar_plugins::PluginDescriptor::parse(include_str!("../pulsar-plugin.toml"))
        .expect("the plugin's own descriptor");
    let sdk = plugin.external.first().expect("the plugin lists the SDK");
    [&plugin.id, &sdk.id, &sdk.version].iter().collect()
}

impl Engine for Fsr {
    fn supports(&self, device: &wgpu::Device, _: &wgpu::Queue) -> bool {
        self.on(device).is_some()
    }

    fn evaluator(
        &self,
        device: &wgpu::Device,
        _: &wgpu::Queue,
    ) -> Result<Box<dyn Evaluator>, String> {
        let ffx = self.on(device).ok_or("FSR does not run on this device")?;
        Ok(Box::new(View { ffx, fsr: None }))
    }
}

struct View {
    ffx: Ffx,
    fsr: Option<fsr_ffx::View>,
}

impl Evaluator for View {
    fn evaluate(&mut self, frame: &Frame<'_>) -> Result<Vec<wgpu::CommandBuffer>, String> {
        let (render, output) = (frame.render_size, frame.output_size);
        let kept = self.fsr.take().filter(|view| view.takes(render, output));
        let reset = frame.reset || kept.is_none();
        let view = match kept {
            Some(view) => view,
            None => {
                let view = fsr_ffx::View::new(&self.ffx, frame.device, render, output, false)
                    .map_err(|error| format!("{render:?} to {output:?}: {error}"))?;
                log::info!("FSR {}: {render:?} to {output:?}", view.version());
                view
            }
        };
        self.fsr.insert(view).upscale(&fsr_ffx::Frame {
            color: frame.color,
            depth: frame.depth,
            motion: frame.motion,
            reactive: frame.reactive,
            output: frame.output,
            render_size: render,
            jitter: frame.jitter,
            reset,
            seconds: frame.seconds,
            near: frame.near,
            fov_y: frame.fov_y,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_is_looked_for_where_the_editor_downloads_it() {
        assert_eq!(
            downloaded(),
            ["amd.fsr", "sdk", "2.4.0"].iter().collect::<PathBuf>()
        );
    }

    /// A device opened without the shader features AMD's library chooses by is
    /// answered no, whether or not the library is here.
    #[test]
    fn a_device_fsr_does_not_run_on_keeps_the_engines_upscaler() {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(descriptor);
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
            eprintln!("skipping: no Vulkan adapter");
            return;
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        assert!(!Fsr::default().supports(&device, &queue));
    }

    /// FSR itself, on a device opened as the engine opens it. Skipped where it
    /// does not run, unless UPSCALER_REQUIRED is set.
    #[test]
    fn it_upscales_where_it_runs() {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(descriptor);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }));
        let runs = adapter
            .map_err(|error| error.to_string())
            .and_then(|adapter| {
                println!("on {}", adapter.get_info().name);
                let (device, queue) =
                    device_extensions::request_device(&adapter, &Default::default())
                        .map_err(|error| error.to_string())?;
                let engine = engine();
                engine
                    .evaluator(&device, &queue)
                    .map(|_| (engine, device, queue))
            });
        match runs {
            Ok((engine, device, queue)) => {
                helio_pass_external_upscaler::conformance::check(&*engine, &device, &queue).unwrap()
            }
            Err(error) => {
                assert!(std::env::var_os("UPSCALER_REQUIRED").is_none(), "{error}");
                eprintln!("skipping: {error}");
            }
        }
    }
}
