//! The GPUs of this machine, once for the process.

use std::io;
use std::sync::Arc;
#[cfg(feature = "trial")]
use std::sync::{Mutex, PoisonError};
#[cfg(feature = "trial")]
use wasi_webgpu_wasmtime::reexports::wgpu_core::id::{DeviceId, QueueId};
use wasi_webgpu_wasmtime::reexports::{wgpu_core::global::Global, wgpu_types as wgt};
use wasi_webgpu_wasmtime::{
    MpscPollNotifier, PollDevicesConfig, WasiWebGpuOptions, spawn_poll_devices_thread,
};

/// A GPU of this machine, as its driver names it.
#[derive(Clone, Debug)]
pub struct Card {
    /// Its name.
    pub name: String,
    /// The driver, and what it says of its version.
    pub driver: String,
    /// The system's interface it is reached by: `vulkan`, `dx12`, `metal`.
    pub by: String,
    /// Whether it is none, but a program that stands in for one.
    pub software: bool,
}

/// What every view's `wasi:webgpu` is behind.
#[derive(Clone)]
pub(crate) struct Gpu {
    pub(crate) global: Arc<Global>,
    pub(crate) poll: MpscPollNotifier,
    pub(crate) options: Arc<WasiWebGpuOptions>,
}

/// What pictures are like here, as `get-preferred-canvas-format` tells every view.
#[cfg(feature = "trial")]
pub(crate) const FORMAT: wgt::TextureFormat = if cfg!(target_os = "android") {
    wgt::TextureFormat::Rgba8Unorm
} else {
    wgt::TextureFormat::Bgra8Unorm
};

impl Gpu {
    pub(crate) fn new() -> io::Result<Self> {
        let mut about = wgt::InstanceDescriptor::new_without_display_handle();
        // The backend that draws nothing would pass for a GPU.
        about.backends.remove(wgt::Backends::NOOP);
        let global = Arc::new(Global::new("bramble-screen", about, None));
        // Its thread sleeps while nothing is under way on the GPU, and ends with the last view and host.
        let config = PollDevicesConfig::default();
        let (poll, _) = spawn_poll_devices_thread(Arc::clone(&global), config)?;
        Ok(Self {
            global,
            poll,
            options: Arc::default(),
        })
    }

    pub(crate) fn cards(&self) -> Vec<Card> {
        let found = self.global.enumerate_adapters(wgt::Backends::all(), false);
        let card = |id| {
            let about = self.global.adapter_get_info(id);
            self.global.adapter_drop(id);
            Card {
                name: about.name,
                driver: format!("{} {}", about.driver, about.driver_info)
                    .trim()
                    .to_owned(),
                by: about.backend.to_string(),
                software: about.device_type == wgt::DeviceType::Cpu,
            }
        };
        found.into_iter().map(card).collect()
    }
}

/// A device of the host's own, for what is drawn beside a view.
#[cfg(feature = "trial")]
#[derive(Clone)]
pub(crate) struct Own {
    gpu: Gpu,
    made: Arc<Mutex<Option<(DeviceId, QueueId)>>>,
}

#[cfg(feature = "trial")]
impl Own {
    pub(crate) fn new(gpu: &Gpu) -> Self {
        Self {
            gpu: gpu.clone(),
            made: Arc::default(),
        }
    }

    /// It, made if there is none: that takes some tenths of a second. None if there is no GPU.
    pub(crate) fn get(&self) -> Option<(DeviceId, QueueId)> {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if made.is_none() {
            let global = &self.gpu.global;
            let any = wgt::RequestAdapterOptions::default();
            let adapter = global.request_adapter(&any, wgt::Backends::all(), None);
            let adapter = adapter.ok()?;
            // As large as the adapter's own pictures may be: a window may be.
            let about = wgt::DeviceDescriptor {
                required_limits: global.adapter_limits(adapter),
                ..wgt::DeviceDescriptor::default()
            };
            let device = global.adapter_request_device(adapter, &about, None, None);
            global.adapter_drop(adapter);
            *made = device.ok();
        }
        *made
    }

    /// It is given back; who asks next has another.
    pub(crate) fn drop(&self) {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((device, queue)) = made.take() {
            self.gpu.global.queue_drop(queue);
            self.gpu.global.device_drop(device);
        }
    }
}
