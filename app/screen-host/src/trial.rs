//! For checks: the same round every time, its pictures kept in memory and read.

use crate::end::{End, How};
use crate::glass::Glass;
use crate::gpu::Gpu;
use crate::host::Host;
use crate::keep::Kept;
use crate::lay::{Pixels, pixels, queue_of};
use crate::picture::{Form, Next};
use crate::state::{Place, State};
use crate::view::{Opened, View, Word};
use crate::{Component, Setting};
use wasi_webgpu_wasmtime::Texture;
use wasi_webgpu_wasmtime::reexports::wgpu_core::device::DeviceError;
use wasi_webgpu_wasmtime::reexports::wgpu_core::id::TextureId;
use wasi_webgpu_wasmtime::reexports::wgpu_core::resource::CreateTextureError;
use wasi_webgpu_wasmtime::reexports::wgpu_types as wgt;
use wasmtime::component::{Linker, Resource, ResourceType};
use wasmtime::{CallHook, Result, Store};
use wasmtime_wasi::{Deterministic, WasiCtxBuilder};

/// What a check asks of a host beside showing the view.
#[derive(Clone, Copy, Debug, Default)]
pub struct Trial {
    /// The view's randomness: this number, again and again. Without it, the system's own.
    pub seed: Option<u64>,
    /// Every [`View::frame`] draws, and none is asked for.
    pub stepped: bool,
}

impl Host {
    /// Starts a view whose pictures are kept in memory, for [`View::read`].
    pub fn try_out(
        &self,
        component: &Component,
        setting: Setting,
        trial: Trial,
        hear: impl Fn(Word) + Send + Sync + 'static,
    ) -> Result<View> {
        self.try_out_on(component, setting, trial, None, None, hear)
    }

    /// As [`Host::try_out`], for a view that keeps something ([`Host::open_keeping`]).
    pub fn try_out_keeping(
        &self,
        component: &Component,
        setting: Setting,
        trial: Trial,
        kept: &[u8],
        hear: impl Fn(Word) + Send + Sync + 'static,
    ) -> Result<View> {
        self.try_out_on(component, setting, trial, None, Some(kept), hear)
    }

    /// As [`Host::try_out`], on a glass if there is one: the same pictures are kept and shown there, where the glass has
    /// a place for them. That takes one copy more for each. With `kept` it keeps something ([`Host::open_keeping`]).
    pub fn try_out_on(
        &self,
        component: &Component,
        setting: Setting,
        trial: Trial,
        glass: Option<Glass>,
        kept: Option<&[u8]>,
        hear: impl Fn(Word) + Send + Sync + 'static,
    ) -> Result<View> {
        let mut opened = Opened::new(component, setting, None);
        opened.glass = glass;
        opened.trial = Some(trial);
        opened.keep = kept.map(Kept::new);
        View::open(self, opened, hear)
    }

    /// How many things of the GPU's the views have between them: devices, buffers, textures and all else.
    pub fn held(&self) -> usize {
        let all = self.gpu.global.generate_report();
        let hub = &all.hub;
        [
            &all.surfaces,
            &hub.adapters,
            &hub.devices,
            &hub.queues,
            &hub.pipeline_layouts,
            &hub.shader_modules,
            &hub.bind_group_layouts,
            &hub.bind_groups,
            &hub.command_encoders,
            &hub.command_buffers,
            &hub.render_pipelines,
            &hub.buffers,
            &hub.textures,
            &hub.texture_views,
            &hub.samplers,
            &hub.render_passes,
        ]
        .map(|kind| kind.num_kept_from_user)
        .iter()
        .sum()
    }
}

impl Trial {
    pub(crate) fn seeds(self, wasi: &mut WasiCtxBuilder) {
        if let Some(seed) = self.seed {
            wasi.secure_random(Deterministic::new(seed.to_be_bytes().into()));
        }
    }

    pub(crate) fn prepare(self, state: &mut State, gpu: &Gpu, glass: Option<Glass>) {
        state.stepped = self.stepped;
        state.place = Some(Place::Held(Held {
            gpu: gpu.clone(),
            form: None,
            texture: None,
            old: None,
            on: glass.iter().cloned().collect(),
            glass,
        }));
    }
}

/// Counts how often the view calls out of its own code.
pub(crate) fn count(store: &mut Store<State>) {
    store.call_hook(|mut store, what| {
        if matches!(what, CallHook::CallingHost) {
            store.data_mut().calls += 1;
        }
        Ok(())
    });
}

/// A picture that is kept is not given back when the view lets go of it.
pub(crate) fn link(linker: &mut Linker<State>) -> Result<()> {
    linker.allow_shadowing(true);
    linker.instance("wasi:webgpu/webgpu@0.3.0-rc.2")?.resource(
        "gpu-texture",
        ResourceType::host::<Texture>(),
        |mut store, rep| {
            let state = store.data_mut();
            if let Some(Place::Held(held)) = &mut state.place
                && (held.texture.is_some_and(|(_, kept)| kept == rep) || held.old == Some(rep))
            {
                return Ok(());
            }
            state.table.delete(Resource::<Texture>::new_own(rep))?;
            Ok(())
        },
    )?;
    linker.allow_shadowing(false);
    Ok(())
}

/// The last picture.
pub(crate) struct Held {
    gpu: Gpu,
    form: Option<Form>,
    /// With where it is in the view's table.
    pub(crate) texture: Option<(TextureId, u32)>,
    /// The one before, in that table, until the next is drawn: it may still be shown.
    pub(crate) old: Option<u32>,
    /// Where it is shown.
    glass: Option<Glass>,
    /// All that have something on this view's device.
    on: Vec<Glass>,
}

impl Held {
    pub(crate) const USAGE: wgt::TextureUsages =
        wgt::TextureUsages::RENDER_ATTACHMENT.union(wgt::TextureUsages::COPY_SRC);

    pub(crate) fn next(&mut self, form: Form) -> Result<Next, End> {
        // The display's turn is waited for here, as by a view that draws on it.
        if let Some(glass) = &self.glass
            && !glass.turn(form.device)?
        {
            return Ok(Next::Later);
        }
        let about = form.texture(Self::USAGE);
        let about = about.map_label_and_view_formats(|()| None, |()| vec![]);
        let made = self
            .gpu
            .global
            .device_create_texture(form.device, &about, None);
        match made {
            (texture, None) => {
                self.form = Some(form);
                Ok(Next::Here(texture))
            }
            (texture, Some(error)) => {
                self.gpu.global.texture_drop(texture);
                match error {
                    CreateTextureError::Device(DeviceError::Lost) => Ok(Next::Lost),
                    error => Err(End::new(How::Stopped, "It stopped.", error)),
                }
            }
        }
    }

    /// Waits until the GPU has done all that it was given, where no window has its turns. Whether it did.
    pub(crate) fn finish(&self) -> bool {
        let Some(form) = self
            .form
            .filter(|_| !self.glass.as_ref().is_some_and(Glass::has_window))
        else {
            return false;
        };
        let wait = wgt::PollType::wait_indefinitely();
        self.gpu.global.device_poll(form.device, wait).is_ok()
    }

    /// The last picture is what was drawn now; the one before may go.
    pub(crate) fn show(&mut self) -> Result<Option<u32>, End> {
        if let (Some(glass), Some((texture, _)), Some(form)) =
            (&self.glass, self.texture, self.form)
        {
            glass.brought(texture, form)?;
        }
        Ok(self.old.take())
    }

    /// It is shown on this one from now on. Those it was on before stay, if the program keeps them.
    pub(crate) fn show_at(&mut self, glass: Glass) -> Result<(), End> {
        if let Some(before) = self.glass.replace(glass.clone()) {
            before.away();
        }
        if !self.on.iter().any(|one| one.is(&glass)) {
            self.on.push(glass.clone());
        }
        // One the program let go of, this lets go of too, and with it its window.
        self.on.retain(|one| one.is(&glass) || !one.is_alone());
        match (self.texture, self.form) {
            (Some((texture, _)), Some(form)) => glass.brought(texture, form),
            _ => Ok(()),
        }
    }

    /// The last picture's pixels; none if there is none, or its device is gone.
    pub(crate) fn read(&self) -> Option<Pixels> {
        let (texture, _) = self.texture?;
        let form = self.form?;
        pixels(&self.gpu.global, form, queue_of(form.device), texture)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.on.iter().for_each(Glass::left);
    }
}
