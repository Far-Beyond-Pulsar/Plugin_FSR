//! The part of the FidelityFX API used here, by the declarations of
//! `ffx_api.h`, `ffx_api_types.h`, `ffx_upscale.h` and `vk/ffx_api_vk.h`
//! (FidelityFX SDK 2.4.0), under their licence:

// Copyright (C) 2026 Advanced Micro Devices, Inc.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files(the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and /or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions :
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

use std::ffi::{c_char, c_void};

/// C's `wchar_t`.
#[cfg(windows)]
pub type Wide = u16;
/// C's `wchar_t`.
#[cfg(not(windows))]
pub type Wide = u32;

pub type Context = *mut c_void;
pub type Create = unsafe extern "C" fn(*mut Context, *mut Header, *const c_void) -> u32;
pub type Destroy = unsafe extern "C" fn(*mut Context, *const c_void) -> u32;
pub type Query = unsafe extern "C" fn(*mut Context, *mut Header) -> u32;
pub type Dispatch = unsafe extern "C" fn(*mut Context, *const Header) -> u32;
pub type Message = unsafe extern "C" fn(kind: u32, text: *const Wide);

pub const MESSAGE_ERROR: u32 = 0;

pub const QUERY_VERSIONS: u64 = 4;
pub const QUERY_PROVIDER_VERSION: u64 = 6;
pub const CREATE_UPSCALE: u64 = 0x0001_0000;
pub const DISPATCH_UPSCALE: u64 = 0x0001_0001;
pub const CREATE_UPSCALE_VERSION: u64 = 0x0001_000b;
pub const CREATE_VULKAN: u64 = 0x0100_0003;

/// The upscaler's interface these declarations are of: 4.1.2.
pub const UPSCALER_VERSION: u32 = (4 << 22) | (1 << 12) | 2;

pub const ENABLE_HIGH_DYNAMIC_RANGE: u32 = 1 << 0;
pub const ENABLE_DEPTH_INVERTED: u32 = 1 << 3;
pub const ENABLE_DEPTH_INFINITE: u32 = 1 << 4;
pub const ENABLE_AUTO_EXPOSURE: u32 = 1 << 5;
pub const ENABLE_DYNAMIC_RESOLUTION: u32 = 1 << 6;
pub const ENABLE_DEBUG_CHECKING: u32 = 1 << 7;

pub const TEXTURE_2D: u32 = 2;
pub const USAGE_UNORDERED_ACCESS: u32 = 1 << 1;
pub const USAGE_DEPTH_TARGET: u32 = 1 << 2;
pub const STATE_UNORDERED_ACCESS: u32 = 1 << 1;
pub const STATE_COMPUTE_READ: u32 = 1 << 2;

/// What every description starts with.
#[repr(C)]
pub struct Header {
    pub ty: u64,
    pub next: *mut Header,
}

/// `VkDeviceContext`.
#[repr(C)]
pub struct VulkanDevice {
    pub device: *mut c_void,
    pub physical_device: *mut c_void,
    pub get_device_proc_addr: *mut c_void,
}

#[repr(C)]
pub struct CreateVulkan {
    pub header: Header,
    pub device: VulkanDevice,
}

#[repr(C)]
pub struct CreateUpscale {
    pub header: Header,
    pub flags: u32,
    pub max_render_size: [u32; 2],
    pub max_upscale_size: [u32; 2],
    pub message: Option<Message>,
}

#[repr(C)]
pub struct CreateUpscaleVersion {
    pub header: Header,
    pub version: u32,
}

#[repr(C)]
pub struct Resource {
    /// The `VkImage`. Null where there is none.
    pub image: *mut c_void,
    pub ty: u32,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mip_count: u32,
    pub flags: u32,
    pub usage: u32,
    pub state: u32,
}

#[repr(C)]
pub struct DispatchUpscale {
    pub header: Header,
    /// The `VkCommandBuffer`.
    pub commands: *mut c_void,
    pub color: Resource,
    pub depth: Resource,
    pub motion: Resource,
    pub exposure: Resource,
    pub reactive: Resource,
    pub transparency_and_composition: Resource,
    pub output: Resource,
    pub jitter: [f32; 2],
    pub motion_scale: [f32; 2],
    pub render_size: [u32; 2],
    pub upscale_size: [u32; 2],
    pub sharpen: bool,
    pub sharpness: f32,
    pub frame_time_ms: f32,
    pub pre_exposure: f32,
    pub reset: bool,
    pub camera_near: f32,
    pub camera_far: f32,
    pub camera_fov_y: f32,
    pub view_space_to_meters: f32,
    pub flags: u32,
}

#[repr(C)]
pub struct QueryVersions {
    pub header: Header,
    pub create: u64,
    pub device: *const VulkanDevice,
    /// Room in the arrays; how many there are, after.
    pub count: *mut u64,
    pub ids: *mut u64,
    pub names: *mut *const c_char,
}

#[repr(C)]
pub struct QueryProviderVersion {
    pub header: Header,
    pub id: u64,
    pub name: *const c_char,
}

// As AMD's headers lay them out.
const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(size_of::<CreateVulkan>() == 40);
    assert!(size_of::<CreateUpscale>() == 48);
    assert!(offset_of!(CreateUpscale, message) == 40);
    assert!(size_of::<CreateUpscaleVersion>() == 24);
    assert!(size_of::<Resource>() == 48);
    assert!(size_of::<DispatchUpscale>() == 432);
    assert!(offset_of!(DispatchUpscale, output) == 312);
    assert!(offset_of!(DispatchUpscale, sharpness) == 396);
    assert!(offset_of!(DispatchUpscale, camera_near) == 412);
    assert!(offset_of!(DispatchUpscale, flags) == 428);
    assert!(size_of::<QueryVersions>() == 56);
    assert!(size_of::<QueryProviderVersion>() == 32);
};
