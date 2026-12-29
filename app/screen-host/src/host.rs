//! What all views of a process share.

use crate::gpu::{Card, Gpu};
use crate::keep::Kept;
use crate::sound::Audio;
use crate::state::State;
use crate::terminal::{self, Program, Where};
use crate::view::{Opened, View, Word};
use crate::{Setting, Window, state};
use std::sync::Arc;
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Result};

/// The stack a view's calls run on, the GPU driver's part of them too: a driver compiles shaders there.
const STACK: usize = 8 << 20;

/// How the engine of a [`Host`] is set. What is compiled ahead for a [`Host::load`] is compiled with it.
pub fn config() -> Config {
    let mut config = Config::new();
    config
        .wasm_component_model_async(true)
        .epoch_interruption(true)
        .async_stack_size(STACK);
    config
}

/// Runs views: the engine, this machine's GPUs, and what a view may import. One for a process.
pub struct Host {
    pub(crate) engine: Engine,
    pub(crate) linker: Arc<Linker<State>>,
    pub(crate) gpu: Gpu,
    pub(crate) audio: Option<Arc<dyn Audio>>,
    /// Where the program of its views is, of a host for terminals.
    pub(crate) program: Option<Where>,
}

/// What any view may import.
fn linker(engine: &Engine) -> Result<Linker<State>> {
    let mut linker = Linker::new(engine);
    state::link(&mut linker)?;
    #[cfg(feature = "trial")]
    crate::trial::link(&mut linker)?;
    Ok(linker)
}

impl Host {
    /// Without a GPU too: then each view says by itself, at its start, that it has none.
    ///
    /// `config` is [`config`]'s, or that changed in what a system needs. Whatever else runs on its
    /// engine would hear of this crate's epochs, so the engine is the host's own.
    pub fn new(config: &Config) -> Result<Self> {
        let engine = Engine::new(config)?;
        let linker = linker(&engine)?;
        Ok(Self {
            engine,
            linker: Arc::new(linker),
            gpu: Gpu::new()?,
            audio: None,
            program: None,
        })
    }

    /// One for terminals whose program is at the other end of a connection: `at` says where it is now, on any thread, and is not
    /// to wait. Its views reach that and nothing else ([`crate::terminal`]). It shares with this one its engine, its GPUs and its audio.
    pub fn reaching(
        &self,
        at: impl Fn() -> Option<Program> + Send + Sync + 'static,
    ) -> Result<Self> {
        let mut linker = linker(&self.engine)?;
        terminal::link(&mut linker)?;
        Ok(Self {
            engine: self.engine.clone(),
            linker: Arc::new(linker),
            gpu: self.gpu.clone(),
            audio: self.audio.clone(),
            program: Some(Arc::new(at)),
        })
    }

    /// This machine plays and hears by `audio`. Without it there is no speaker and no microphone, which a view that
    /// asks for one is told.
    #[must_use]
    pub fn with_audio(mut self, audio: impl Audio) -> Self {
        self.audio = Some(Arc::new(audio));
        self
    }

    /// What views are compiled and run with: for who keeps what was compiled, to say by which it was.
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// This machine's GPUs, the first the one a view is most likely given.
    pub fn cards(&self) -> Vec<Card> {
        self.gpu.cards()
    }

    /// A window's glass, or one that nobody sees and that is only read ([`crate::Glass::read`]).
    #[cfg(feature = "trial")]
    pub fn glass(&self, window: Option<Arc<dyn Window>>) -> crate::Glass {
        crate::Glass::new(&self.gpu, window)
    }

    /// Compiles a view for this machine.
    #[cfg(feature = "compile")]
    pub fn compile(&self, component: &[u8]) -> Result<Component> {
        Component::new(&self.engine, component)
    }

    /// Whether a view that was compiled can run here: all that it asks for is there, and what a host calls it has. An
    /// error says what is amiss, for who made it.
    pub fn fits(&self, component: &Component) -> Result<()> {
        crate::bindings::GraphicalPre::new(self.linker.instantiate_pre(component)?)?;
        Ok(())
    }

    /// Takes a view that was compiled before, by an engine with this one's [`Config`] and for this
    /// machine's kind; one that was not is refused.
    ///
    /// # Safety
    ///
    /// The bytes are run as they are: they must be what [`wasmtime::Engine::precompile_component`] gave.
    #[allow(unsafe_code)]
    pub unsafe fn load(&self, compiled: &[u8]) -> Result<Component> {
        // SAFETY: as this function's own.
        unsafe { Component::deserialize(&self.engine, compiled) }
    }

    /// As [`Host::load`], and copies nothing: for a system that lets no memory be made executable, where the view is
    /// part of the program's own file and `config` says how its instructions are published
    /// ([`Config::with_custom_code_memory`]).
    ///
    /// # Safety
    ///
    /// As of [`Host::load`]; and the bytes stay where and as they are for as long as anything is of them.
    #[allow(unsafe_code)]
    pub unsafe fn load_in_place(&self, compiled: std::ptr::NonNull<[u8]>) -> Result<Component> {
        // SAFETY: as this function's own.
        unsafe { Component::deserialize_raw(&self.engine, compiled) }
    }

    /// Starts a view, on a thread of its own. Every [`Word`] comes to `hear`, on that thread or another:
    /// it must not wait for long, nor for the view.
    ///
    /// Without a window yet, the view starts all the same and is asked for its first frame when
    /// [`View::show_on`] brings one.
    pub fn open(
        &self,
        component: &Component,
        setting: Setting,
        window: Option<Arc<dyn Window>>,
        hear: impl Fn(Word) + Send + Sync + 'static,
    ) -> Result<View> {
        View::open(self, Opened::new(component, setting, window), hear)
    }

    /// As [`Host::open`], for a view that has a place of its own here where it keeps a little from one opening to the
    /// next (decision 0107). `kept` is what [`Word::Kept`] gave last for that place, whichever version of the view it
    /// was; empty the first time. Bytes that are damaged or not its own are as none. A view opened without this is
    /// told that it has no store.
    pub fn open_keeping(
        &self,
        component: &Component,
        setting: Setting,
        window: Option<Arc<dyn Window>>,
        kept: &[u8],
        hear: impl Fn(Word) + Send + Sync + 'static,
    ) -> Result<View> {
        let mut opened = Opened::new(component, setting, window);
        opened.keep = Some(Kept::new(kept));
        View::open(self, opened, hear)
    }
}
