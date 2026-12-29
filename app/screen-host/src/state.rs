//! What a view's store holds, and what the view asks of its host.

use crate::bindings::bramble::screen::host;
use crate::end::{End, Once};
use crate::gpu::Gpu;
use crate::keep::Kept;
use crate::picture::{Form, Surface};
use crate::senses::Senses;
use crate::sound::Heard;
use crate::terminal::Where;
use crate::view::{Began, Word};
use crate::{Setting, Uses};
use std::sync::Arc;
use std::time::Instant;
use wasi_webgpu_wasmtime::reexports::{wgpu_core::id::TextureId, wgpu_types as wgt};
use wasi_webgpu_wasmtime::wasi::webgpu::webgpu::{Gpu as GpuOfTheView, GpuDevice, HostGpu};
use wasi_webgpu_wasmtime::{Device, Texture, WasiWebGpuCtx, WasiWebGpuCtxView};
use wasmtime::Result;
use wasmtime::component::{HasSelf, Linker, Resource, ResourceTable};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

/// Where pictures go.
pub(crate) enum Place {
    Surface(Surface),
    #[cfg(feature = "trial")]
    Held(crate::trial::Held),
}

pub(crate) struct State {
    pub(crate) table: ResourceTable,
    wasi: WasiCtx,
    gpu: Gpu,
    pub(crate) hear: Arc<dyn Fn(Word) + Send + Sync>,
    pub(crate) end: Once,
    /// What it keeps, where its caller has a place for it.
    pub(crate) keep: Option<Kept>,
    /// Where its program is, of a terminal.
    pub(crate) program: Option<Where>,
    pub(crate) setting: Setting,
    pub(crate) senses: Arc<Senses>,
    /// What the microphone that was opened last has heard.
    pub(crate) heard: Option<Arc<Heard>>,
    /// When the person last touched or pressed something.
    pub(crate) acted: Option<Instant>,
    pub(crate) place: Option<Place>,
    /// The device the pictures are of.
    pub(crate) device: Option<Device>,
    /// When its thread began, and how long its first steps took.
    pub(crate) since: Instant,
    pub(crate) began: Began,
    /// The device is lost, and no other has been brought.
    pub(crate) mourning: bool,
    /// Its `start` has answered: before that it is given no frame, and none is asked for.
    pub(crate) started: bool,
    /// The picture is no longer right.
    pub(crate) wanted: bool,
    /// The caller was asked for a frame and has not come with one.
    pub(crate) coming: bool,
    /// Frames come by themselves, for a check.
    pub(crate) stepped: bool,
    /// How often the view called out of its own code.
    #[cfg(feature = "trial")]
    pub(crate) calls: u64,
}

impl State {
    pub(crate) fn new(
        gpu: &Gpu,
        wasi: WasiCtx,
        setting: Setting,
        senses: Arc<Senses>,
        hear: Arc<dyn Fn(Word) + Send + Sync>,
        end: Once,
    ) -> Self {
        Self {
            table: ResourceTable::new(),
            wasi,
            gpu: gpu.clone(),
            hear,
            end,
            keep: None,
            program: None,
            setting,
            senses,
            heard: None,
            acted: None,
            place: None,
            device: None,
            since: Instant::now(),
            began: Began::default(),
            mourning: false,
            started: false,
            wanted: false,
            coming: false,
            stepped: false,
            #[cfg(feature = "trial")]
            calls: 0,
        }
    }

    /// Asks the caller for a frame, if one is wanted, somebody can see it, and there is where to draw it.
    pub(crate) fn wake(&mut self) {
        let can = self.setting.shown && self.place.is_some() && self.device.is_some();
        if self.started && self.wanted && can && !self.coming && !self.mourning && !self.stepped {
            self.coming = true;
            self.tell(Word::Frame);
        }
    }

    /// A view that is at its end says nothing more.
    pub(crate) fn tell(&self, word: Word) {
        if !self.end.is() {
            (self.hear)(word);
        }
    }

    /// What changed of what it keeps goes to the caller, to be put down.
    pub(crate) fn put_down(&mut self) {
        if let Some(bytes) = self.keep.as_mut().and_then(Kept::taken) {
            self.tell(Word::Kept(bytes));
        }
    }

    /// What pictures are like now, once there is a device.
    pub(crate) fn form(&mut self) -> Result<Option<Form>> {
        let format = self.webgpu_ctx();
        let format =
            { format }.get_preferred_canvas_format(Resource::<GpuOfTheView>::new_own(0))?;
        Ok(self.device.as_ref().map(|device| Form {
            device: *device.device_id(),
            width: self.setting.width,
            height: self.setting.height,
            format: format.into(),
        }))
    }

    pub(crate) fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// The next picture as the view is given it.
    #[allow(unsafe_code)]
    pub(crate) fn picture(
        &mut self,
        texture: TextureId,
        form: Form,
    ) -> Result<Resource<Texture>, End> {
        let device = self.device.as_ref().expect("a picture is of a device");
        let usage = match self.place {
            #[cfg(feature = "trial")]
            Some(Place::Held(_)) => crate::trial::Held::USAGE,
            _ => wgt::TextureUsages::RENDER_ATTACHMENT,
        };
        // SAFETY: `texture` was made for this device with this form just now, and is given away here.
        let connected = unsafe { device.connect_texture(texture, &form.texture(usage)) };
        let picture = self.table.push(connected);
        let picture = picture.map_err(|error| End::stopped(&error.into()))?;
        #[cfg(feature = "trial")]
        if let Some(Place::Held(held)) = &mut self.place
            && let Some((_, old)) = held.texture.replace((texture, picture.rep()))
        {
            held.old = Some(old);
        }
        Ok(picture)
    }

    /// Shows what was drawn on the last picture.
    pub(crate) fn show(&mut self) -> Result<(), End> {
        match &mut self.place {
            Some(Place::Surface(surface)) => surface.show(),
            #[cfg(feature = "trial")]
            Some(Place::Held(held)) => {
                // The one before goes, whatever the view kept of it.
                if let Some(old) = held.show()? {
                    let _ = self.table.delete(Resource::<Texture>::new_own(old));
                }
                Ok(())
            }
            None => Ok(()),
        }
    }
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl WasiWebGpuCtxView for State {
    fn webgpu_ctx(&mut self) -> WasiWebGpuCtx<'_> {
        WasiWebGpuCtx {
            instance: &self.gpu.global,
            poll_notifier: &self.gpu.poll,
            table: &mut self.table,
            options: &self.gpu.options,
        }
    }
}

impl host::Host for State {
    fn draw_with(&mut self, device: Resource<GpuDevice>) -> Result<()> {
        if self.device.is_none() {
            self.began.device = self.since.elapsed() - self.began.loaded;
        }
        self.device = Some(self.table.get(&device)?.clone());
        self.mourning = false;
        self.ask_frame()
    }

    fn ask_frame(&mut self) -> Result<()> {
        self.wanted = true;
        self.wake();
        Ok(())
    }

    fn use_input(&mut self, uses: Uses) -> Result<()> {
        self.tell(Word::Uses(uses));
        Ok(())
    }

    fn say(&mut self, line: String) -> Result<()> {
        self.tell(Word::Say(line));
        Ok(())
    }
}

/// All that a view may import. One that wants more of WASI, files or sockets, is refused by name when
/// it is opened.
pub(crate) fn link(linker: &mut Linker<State>) -> Result<()> {
    use wasmtime_wasi::{cli, p2, p3, random};
    wasi_webgpu_wasmtime::add_to_linker(linker)?;
    host::add_to_linker::<_, HasSelf<State>>(linker, |state| state)?;
    crate::keep::link(linker)?;
    crate::text::link(linker)?;
    crate::senses::link(linker)?;

    p2::add_to_linker_proxy_interfaces_async(linker)?;
    // What Rust's `std` imports beside those, whether it is used or not.
    macro_rules! more {
        ($($interface:ident)*) => {$(
            p2::bindings::cli::$interface::add_to_linker::<State, cli::WasiCli>(linker, |state| {
                cli::WasiCliView::cli(state)
            })?;
        )*};
    }
    more!(environment exit terminal_input terminal_output terminal_stdin terminal_stdout terminal_stderr);
    // Where its maps with chance in them take it from.
    p2::bindings::random::insecure_seed::add_to_linker::<State, random::WasiRandom>(
        linker,
        |state| random::WasiRandomView::random(state),
    )?;

    p3::cli::add_to_linker(linker)?;
    p3::clocks::add_to_linker(linker)?;
    p3::random::add_to_linker(linker)
}
