//! `wgpu`'s API over `wasi:webgpu`, for a WebAssembly component: what is written against `wgpu`
//! draws and computes through the interface its host gives it.
//!
//! It is a backend for `wgpu`'s `custom` feature. `instance` gives a `wgpu::Instance`; adapter,
//! device, buffers, pipelines and passes are then used as with any other backend:
//!
//! ```ignore
//! let adapter = wgpu_wasi::instance().request_adapter(&Default::default()).await?;
//! let (device, queue) = adapter.request_device(&Default::default()).await?;
//! ```
//!
//! # What is drawn on
//!
//! `wasi:webgpu` says nothing of screens, so this crate knows of no surface: `Instance::create_surface`
//! panics. A component that has one, whatever its interface, gives it the device by `device` and
//! draws on the texture it hands out by `texture`.
//!
//! # What differs from `wgpu` elsewhere
//!
//! - Every call crosses to the host as it is made; nothing is recorded here.
//! - Data is copied both ways: a mapped range is read whole when it is asked for and written back
//!   when it is dropped (the interface has only `…-with-copy`).
//! - Callbacks (`map_async`, `on_submitted_work_done`, a device lost, an error nobody caught) run as
//!   tasks beside the export that asked, so they need an async export that is still running.
//! - An error scope is popped when its future is first awaited: await them in the order they are popped.
//! - `Device::poll` cannot wait: it answers `wgpu::PollError::CantWait`.
//! - What WebGPU does not have panics, naming itself: mesh shaders, ray tracing, shaders that are not
//!   WGSL, counted multi-draws, timestamps inside an encoder or a pass, `clear_texture`, external
//!   textures, pipeline caches.
#![cfg(target_family = "wasm")]

mod convert;
mod gpu;
mod pass;
mod resource;

#[allow(
    unsafe_code,
    unreachable_pub,
    missing_docs,
    clippy::all,
    reason = "generated bindings"
)]
mod bindings {
    wit_bindgen::generate!({
        world: "wasi:webgpu/imports",
        path: "../../wit/screen/deps/wasi-webgpu-0.3.0-rc.2",
        generate_all,
    });
}

/// The bindings this crate calls. A component generates its own world's with
/// `with: { "wasi:webgpu/webgpu@0.3.0-rc.2": wgpu_wasi::webgpu }`, so that both name the same types.
pub use bindings::wasi::webgpu::webgpu;

/// The host's GPU, as `wgpu` sees it.
#[must_use]
pub fn instance() -> wgpu::Instance {
    wgpu::Instance::from_custom(gpu::Instance::new())
}

/// The host's device under a device of this crate's: what a surface is configured with.
///
/// `None` if the device is another backend's.
#[must_use]
pub fn device(device: &wgpu::Device) -> Option<&webgpu::GpuDevice> {
    Some(device.as_custom::<gpu::Device>()?.raw())
}

/// A texture of the host's as `wgpu`'s: what a surface hands out for a frame.
#[must_use]
pub fn texture(texture: webgpu::GpuTexture) -> wgpu::Texture {
    wgpu::Texture::from_custom(resource::Texture(texture))
}

/// A format of the host's as `wgpu`'s.
#[must_use]
pub fn texture_format(format: webgpu::GpuTextureFormat) -> wgpu::TextureFormat {
    convert::from_texture_format(format)
}

/// The format the host shows without converting, `gpu.get-preferred-canvas-format`.
#[must_use]
pub fn preferred_format() -> wgpu::TextureFormat {
    texture_format(webgpu::get_gpu().get_preferred_canvas_format())
}

/// Ends the call: WebGPU, and so the interface, has nothing for it.
#[track_caller]
fn absent(what: &str) -> ! {
    panic!("wasi:webgpu has no {what}")
}
