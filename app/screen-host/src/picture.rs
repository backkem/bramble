//! Where a view's pictures go: a surface of the system's, made of a window's raw handle.

use crate::end::{End, How};
use crate::gpu::Gpu;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::sync::Arc;
use wasi_webgpu_wasmtime::reexports::wgpu_core::{
    device::DeviceError,
    id::{DeviceId, SurfaceId, TextureId},
    present::{ConfigureSurfaceError, SurfaceError},
};
use wasi_webgpu_wasmtime::reexports::wgpu_types as wgt;

/// Something of the system's that pictures can be shown on: a window, or a part of one.
///
/// It is held for as long as pictures may go there, so its handle stays good until it is dropped; it may
/// have gone from the screen long before.
pub trait Window: HasWindowHandle + HasDisplayHandle + Send + Sync {}
impl<W: HasWindowHandle + HasDisplayHandle + Send + Sync> Window for W {}

/// What pictures are now like.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Form {
    pub(crate) device: DeviceId,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// What `get-preferred-canvas-format` tells every view.
    pub(crate) format: wgt::TextureFormat,
}

impl Form {
    /// The texture a view is given.
    pub(crate) fn texture(self, usage: wgt::TextureUsages) -> wgt::TextureDescriptor<(), ()> {
        wgt::TextureDescriptor {
            label: (),
            size: wgt::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgt::TextureDimension::D2,
            format: self.format,
            usage,
            view_formats: (),
        }
    }
}

/// What came of asking for the next picture.
pub(crate) enum Next {
    Here(TextureId),
    /// None now; it may be asked again.
    Later,
    /// The device is lost.
    Lost,
}

/// A window's surface.
pub(crate) struct Surface {
    gpu: Gpu,
    id: SurfaceId,
    form: Option<Form>,
    /// What is done with its pictures.
    usage: wgt::TextureUsages,
    /// Dropped after the surface that was made of it.
    _window: Arc<dyn Window>,
}

impl Surface {
    pub(crate) fn new(gpu: &Gpu, window: Arc<dyn Window>) -> Result<Self, End> {
        Self::for_use(gpu, window, wgt::TextureUsages::RENDER_ATTACHMENT)
    }

    #[allow(unsafe_code)]
    pub(crate) fn for_use(
        gpu: &Gpu,
        window: Arc<dyn Window>,
        usage: wgt::TextureUsages,
    ) -> Result<Self, End> {
        let sentence = "It has nowhere to draw: the window gave no surface.";
        let unfit =
            |error: &dyn std::fmt::Debug| End::new(How::Unfit, sentence, format!("{error:?}"));
        let shown = window.window_handle().map_err(|e| unfit(&e))?.as_raw();
        let display = window.display_handle().map_err(|e| unfit(&e))?.as_raw();
        // SAFETY: the handles are good while `window` lives, and it is kept beside the surface, which is
        // dropped first.
        let id = unsafe {
            gpu.global
                .instance_create_surface(Some(display), shown, None)
        };
        Ok(Self {
            id: id.map_err(|e| unfit(&e))?,
            gpu: gpu.clone(),
            form: None,
            usage,
            _window: window,
        })
    }

    /// The next picture, of the given form.
    pub(crate) fn next(&mut self, form: Form) -> Result<Next, End> {
        // Once more when the system has changed the surface meanwhile.
        for _ in 0..2 {
            if self.form != Some(form) && !self.set(form)? {
                return Ok(Next::Lost);
            }
            use wgt::SurfaceStatus as Status;
            match self.gpu.global.surface_get_current_texture(self.id, None) {
                Ok(got) => match (got.status, got.texture) {
                    // Suboptimal: shown all the same, by a system that turns or scales it.
                    (Status::Good | Status::Suboptimal, Some(texture)) => {
                        return Ok(Next::Here(texture));
                    }
                    (Status::Outdated | Status::Lost, _) => self.form = None,
                    _ => return Ok(Next::Later),
                },
                Err(SurfaceError::Device(DeviceError::Lost)) => return Ok(Next::Lost),
                Err(error) => return Err(Self::failed(error)),
            }
        }
        Ok(Next::Later)
    }

    /// Shows what was drawn on the last picture.
    pub(crate) fn show(&mut self) -> Result<(), End> {
        match self.gpu.global.surface_present(self.id) {
            // A picture the system could not take is made again when the next one is asked for.
            Ok(_) | Err(SurfaceError::Device(DeviceError::Lost)) => Ok(()),
            Err(error) => Err(Self::failed(error)),
        }
    }

    /// What its pictures are like, once there was one.
    #[cfg(feature = "trial")]
    pub(crate) fn form(&self) -> Option<Form> {
        self.form
    }

    /// Nothing is drawn on this one, which was the next.
    #[cfg(feature = "trial")]
    pub(crate) fn discard(&mut self, next: TextureId) {
        let _ = self.gpu.global.surface_texture_discard(self.id);
        self.gpu.global.texture_drop(next);
    }

    /// Whether the device still is there.
    fn set(&mut self, form: Form) -> Result<bool, End> {
        let config = wgt::SurfaceConfiguration {
            usage: self.usage,
            format: form.format,
            color_space: wgt::SurfaceColorSpace::Auto,
            width: form.width,
            height: form.height,
            present_mode: wgt::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgt::CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        let global = &self.gpu.global;
        match global.surface_configure(self.id, form.device, &config) {
            None => {
                self.form = Some(form);
                Ok(true)
            }
            Some(ConfigureSurfaceError::Device(DeviceError::Lost)) => Ok(false),
            Some(error) => Err(Self::failed(error)),
        }
    }

    fn failed(error: impl ToString) -> End {
        let sentence = "It stopped: the window takes no pictures of this GPU.";
        End::new(How::Stopped, sentence, error)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.gpu.global.surface_drop(self.id);
    }
}
