//! A view and the thread it lives on.

use crate::bindings::Graphical;
use crate::end::{End, How, Once};
use crate::host::Host;
use crate::keep::Kept;
use crate::picture::{Next, Surface};
use crate::senses::Senses;
use crate::state::{Place, State};
use crate::terminal::bindings::Around;
use crate::terminal::{Said, Text};
use crate::text::bindings::Writes;
use crate::text::{Field, Written};
use crate::{Deed, Input, Press, Setting, Uses, Window};
use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::timeout_at;
use wasmtime::component::{Accessor, Component, Linker};
use wasmtime::{Engine, Store, UpdateDeadline};

/// How long a view has: to say that it went a step back; to put away its things; to give a sign of life
/// once the person has left it, before it is taken for one that hangs; to bring another device for one
/// that was lost. The page's host has the same.
const BACK: Duration = Duration::from_millis(300);
const CLOSE: Duration = Duration::from_secs(1);
const SIGN: Duration = Duration::from_secs(3);
const MOURNING: Duration = Duration::from_secs(3);

/// What a view tells its caller.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Word {
    /// It has started.
    On(Began),
    /// It wants a frame: [`View::frame`], when the next picture is due. One for each of these.
    Frame,
    /// The input that is its own.
    Uses(Uses),
    /// The words that belong beside the picture.
    Say(String),
    /// A picture was shown.
    Drawn(Drawn),
    /// What it keeps is this now: the bytes for its next opening ([`Host::open_keeping`]). They are to be put down
    /// whole, so that the old ones or these are there and nothing between. Said soon after a change, and at once when
    /// the view is no longer shown or at its end; a process that is killed loses what was not said yet.
    Kept(Vec<u8>),
    /// The person writes here from now on, or as before where the number of the field is the same: the keyboard is to
    /// come. What is done there goes to [`View::hear`], by [`crate::text::Writing`].
    Write(Field),
    /// The person writes nowhere now.
    Leave,
    /// This is to be put on the clipboard. The person touched or pressed something just before.
    Copy(String),
    /// What is on the clipboard is to take the place of what is chosen in the field; on the same condition.
    Paste,
    /// The microphone is open, or is no more: the caller says so where the view cannot draw, with the view's name.
    Hears(bool),
    /// There is something to say of the program of a terminal ([`crate::terminal`]).
    Program(Said),
    /// It is at its end. Said once; nothing comes after it.
    Ended(End),
}

/// Where the time went from its opening to the end of its `start`.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Began {
    /// Making it from its component.
    pub loaded: Duration,
    /// From there until it had a device of its GPU's.
    pub device: Duration,
    /// The rest: what it makes to draw with.
    pub rest: Duration,
}

/// Where the time of one frame went.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Drawn {
    /// The moment the caller gave with it.
    pub at: u64,
    /// Waiting for a picture to draw on. A display that is behind keeps one waiting here.
    pub waited: Duration,
    /// The view's own code, with what it had its GPU do.
    pub drew: Duration,
    /// Handing the picture to the display.
    pub showed: Duration,
    /// From the end of the view's own code until its GPU had done all of it, where the pictures are kept and no window
    /// shows them: the next waits for that, as it would for a display.
    pub finished: Option<Duration>,
}

/// What a view's thread says of itself.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Look {
    /// Whether it has started.
    pub on: bool,
    /// How many pictures it has drawn.
    pub frames: u64,
    /// Whether the picture is no longer right.
    pub wanted: bool,
    /// How often it called out of its own code.
    #[cfg(feature = "trial")]
    pub calls: u64,
}

/// What a view is opened with.
pub(crate) struct Opened {
    pub(crate) component: Component,
    pub(crate) setting: Setting,
    pub(crate) window: Option<Arc<dyn Window>>,
    pub(crate) keep: Option<Kept>,
    #[cfg(feature = "trial")]
    pub(crate) trial: Option<crate::Trial>,
    #[cfg(feature = "trial")]
    pub(crate) glass: Option<crate::Glass>,
}

impl Opened {
    pub(crate) fn new(
        component: &Component,
        setting: Setting,
        window: Option<Arc<dyn Window>>,
    ) -> Self {
        Self {
            component: component.clone(),
            setting,
            window,
            keep: None,
            #[cfg(feature = "trial")]
            trial: None,
            #[cfg(feature = "trial")]
            glass: None,
        }
    }
}

enum Job {
    Change(Setting),
    Take(Input),
    Hear(u32, Written),
    Frame(u64),
    Show(Option<Arc<dyn Window>>, SyncSender<()>),
    Back(SyncSender<bool>),
    Look(SyncSender<Look>),
    Text(SyncSender<Text>),
    Close(SyncSender<()>),
    #[cfg(feature = "trial")]
    ShowAt(crate::Glass),
    #[cfg(feature = "trial")]
    Read(SyncSender<Option<crate::Pixels>>),
}

/// A view that was opened, in the caller's hand. Dropped, the view is ended at once, with no moment for its things.
pub struct View {
    jobs: UnboundedSender<Job>,
    end: Once,
    engine: Engine,
    senses: Arc<Senses>,
    thread: thread::JoinHandle<()>,
}

impl View {
    pub(crate) fn open(
        host: &Host,
        opened: Opened,
        hear: impl Fn(Word) + Send + Sync + 'static,
    ) -> wasmtime::Result<Self> {
        let hear: Arc<dyn Fn(Word) + Send + Sync> = Arc::new(hear);
        let end = Once::new({
            let hear = Arc::clone(&hear);
            move |end| hear(Word::Ended(end))
        });
        let (jobs, todo) = unbounded_channel();
        let (engine, linker, gpu) = (
            host.engine.clone(),
            Arc::clone(&host.linker),
            host.gpu.clone(),
        );
        let program = host.program.clone();
        let senses = Senses::new(host.audio.clone(), opened.setting.shown, Arc::clone(&hear));
        let (sounds, sounding) = (Arc::clone(&senses), Arc::clone(&senses));
        let ends = end.clone();
        let live = move || {
            let mut wasi = wasmtime_wasi::WasiCtx::builder();
            #[cfg(feature = "trial")]
            if let Some(trial) = &opened.trial {
                trial.seeds(&mut wasi);
            }
            if let Some(at) = &program {
                crate::terminal::lets(&mut wasi, at);
            }
            let mut state = State::new(
                &gpu,
                wasi.build(),
                opened.setting,
                sounds,
                hear,
                ends.clone(),
            );
            state.keep = opened.keep;
            state.program = program;
            let lived = catch_unwind(AssertUnwindSafe(|| {
                #[cfg(feature = "trial")]
                if let Some(trial) = &opened.trial {
                    trial.prepare(&mut state, &gpu, opened.glass);
                } else if let Some(window) = opened.window {
                    state.place = Some(Place::Surface(Surface::new(&gpu, window)?));
                }
                #[cfg(not(feature = "trial"))]
                if let Some(window) = opened.window {
                    state.place = Some(Place::Surface(Surface::new(&gpu, window)?));
                }
                live(state, &linker, &opened.component, todo)
            }));
            sounding.end();
            ends.say(match lived {
                Ok(Ok(())) => End::closed(),
                Ok(Err(end)) => end,
                Err(panic) => panicked(&*panic),
            });
        };
        let thread = thread::Builder::new()
            .name("bramble-view".into())
            .spawn(live)?;
        Ok(Self {
            jobs,
            end,
            engine,
            senses,
            thread,
        })
    }

    /// Its screen is like this now.
    pub fn change(&self, setting: Setting) {
        self.senses.seen(setting.shown);
        self.give(Job::Change(setting));
    }

    /// Input happened on its screen. A view that has not started hears nothing of it.
    pub fn take(&self, input: Input) {
        self.give(Job::Take(input));
    }

    /// Something was done to the text of this field. A view that has no part for that hears nothing of it.
    pub fn hear(&self, field: u32, word: Written) {
        self.give(Job::Hear(field, word));
    }

    /// The next picture is due, at the moment `now`, in nanoseconds of a clock that only goes on.
    pub fn frame(&self, now: u64) {
        self.give(Job::Frame(now));
    }

    /// Its pictures go to this window from now on, or to none.
    pub fn show_on(&self, window: Option<Arc<dyn Window>>) {
        self.give(Job::Show(window, sync_channel(1).0));
    }

    /// The pictures of a view that is on a [`crate::Glass`] go to this one from now on, the last of them at once.
    #[cfg(feature = "trial")]
    pub fn show_at(&self, glass: crate::Glass) {
        self.give(Job::ShowAt(glass));
    }

    /// Its window is about to go. Returns when no picture goes there any more, or after a moment: a view
    /// that hangs is not drawing.
    pub fn leave_window(&self) {
        let (done, gone) = sync_channel(1);
        self.give(Job::Show(None, done));
        let _ = gone.recv_timeout(BACK);
    }

    /// The person wants back. `answer` hears, on some thread, whether the view went a step back by itself
    /// and stays; one that does not say so in time has none.
    pub fn back(&self, answer: impl FnOnce(bool) + Send + 'static) {
        let (stays, said) = sync_channel(1);
        self.give(Job::Back(stays));
        aside(move || answer(said.recv_timeout(BACK).unwrap_or(false)));
    }

    /// The person went on to something else and the view stays, unseen. One that hangs would go on using
    /// the machine: it is ended.
    pub fn left(&self) {
        self.senses.seen(false);
        let (alive, sign) = sync_channel(1);
        self.give(Job::Look(alive));
        let end = self.ending();
        aside(move || {
            if sign.recv_timeout(SIGN).is_err() {
                end(End::hung());
            }
        });
    }

    /// Ends the view, after a moment for it to put away its things.
    pub fn close(&self) {
        self.senses.end();
        let (closed, done) = sync_channel(1);
        self.give(Job::Close(closed));
        let end = self.ending();
        aside(move || {
            let _ = done.recv_timeout(CLOSE);
            end(End::closed());
        });
    }

    /// What its thread says of itself, if it says it in time. Waits for it.
    pub fn look(&self, within: Duration) -> Option<Look> {
        self.looked().recv_timeout(within).ok()
    }

    /// As [`View::look`], and waits for nothing: it comes once the view has seen to all that it was told before this,
    /// and never from one that hangs or is at its end.
    pub fn looked(&self) -> Receiver<Look> {
        let (said, seen) = sync_channel(1);
        self.give(Job::Look(said));
        seen
    }

    /// What stands on its screen, of a terminal: it comes as what [`View::looked`] gives does, and never of another view.
    pub fn text(&self) -> Receiver<Text> {
        let (said, seen) = sync_channel(1);
        self.give(Job::Text(said));
        seen
    }

    /// Closes its microphone, if it has one open. It may open one again, by its own rules.
    pub fn deaf(&self) {
        self.senses.deaf();
    }

    /// The last picture. Waits for it.
    #[cfg(feature = "trial")]
    pub fn read(&self) -> Option<crate::Pixels> {
        self.pick().recv().ok().flatten()
    }

    /// As [`View::read`], and waits for nothing: it comes as what [`View::looked`] gives does.
    #[cfg(feature = "trial")]
    pub fn pick(&self) -> Receiver<Option<crate::Pixels>> {
        let (said, seen) = sync_channel(1);
        self.give(Job::Read(said));
        seen
    }

    /// Whether nothing is left of it: its thread, its memory and what it had of the GPU are given back.
    pub fn is_gone(&self) -> bool {
        self.thread.is_finished()
    }

    /// A view at its end takes nothing more, and whoever waits for an answer hears so.
    fn give(&self, job: Job) {
        if !self.end.is() {
            let _ = self.jobs.send(job);
        }
    }

    /// Ends the view whatever it does: its code is stopped at its next step.
    fn ending(&self) -> impl Fn(End) + Send + 'static {
        let (end, engine) = (self.end.clone(), self.engine.clone());
        move |how| {
            end.say(how);
            engine.increment_epoch();
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.senses.end();
        self.ending()(End::closed());
    }
}

/// Waits for something on a thread of its own: once for a step of the person's.
pub(crate) fn aside(wait: impl FnOnce() + Send + 'static) {
    let _ = thread::Builder::new()
        .name("bramble-view-wait".into())
        .spawn(wait);
}

/// What is between the view and the GPU panics where it finds itself wrong, and at some of what a view may
/// say. That is the view's end, and the caller goes on: only where a panic unwinds, decision 0102.
fn panicked(panic: &(dyn Any + Send)) -> End {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    let text = text.or(panic.downcast_ref::<&str>().copied());
    let error = format!("a panic on the view's thread: {}", text.unwrap_or("?"));
    let sentence = "It stopped: what draws for it here went wrong.";
    End::new(How::Stopped, sentence, error)
}

/// A view's life, from its component to its end.
fn live(
    state: State,
    linker: &Linker<State>,
    component: &Component,
    todo: UnboundedReceiver<Job>,
) -> Result<(), End> {
    let end = state.end.clone();
    let mut store = Store::new(linker.engine(), state);
    // An epoch passes only when some view is to end. The others go on.
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(move |_| {
        if end.is() {
            wasmtime::bail!("ended");
        }
        Ok(UpdateDeadline::Continue(1))
    });
    #[cfg(feature = "trial")]
    crate::trial::count(&mut store);
    let mut clock = tokio::runtime::Builder::new_current_thread();
    clock.enable_time();
    if store.data().program.is_some() {
        // It reaches its program by a socket.
        clock.enable_all();
    }
    let clock = clock.build().map_err(|error| End::stopped(&error.into()))?;
    let gone = store.data().end.clone();
    let life = async {
        let sentence = "It is not made for this host.";
        let unfit = |error| End::new(How::Unfit, sentence, format!("{error:?}"));
        let instance = linker.instantiate_async(&mut store, component).await;
        let instance = instance.map_err(unfit)?;
        let view = Graphical::new(&mut store, &instance).map_err(unfit)?;
        let typing = crate::text::typing(component, &instance, &mut store).map_err(unfit)?;
        let seen = crate::terminal::seen(component, &instance, &mut store).map_err(unfit)?;
        store.data_mut().began.loaded = store.data().since.elapsed();
        // One event loop for its whole life: what `start` left running goes on in it.
        store
            .run_concurrent(async |store| {
                Life {
                    store,
                    view: &view,
                    typing,
                    seen,
                    todo,
                    kept: None,
                    frames: 0,
                }
                .run()
                .await
            })
            .await
            .unwrap_or_else(|error| Err(End::stopped(&error)))
    };
    // An end that somebody else said stops it wherever it waits; where it runs, the epoch does.
    let life = async {
        tokio::select! {
            () = gone.came() => Ok(()),
            lived = life => lived,
        }
    };
    // A panic is caught before the store goes, with the device and all the view had of the GPU: one more
    // panic there, while the first still unwinds, would end the process.
    let lived = catch_unwind(AssertUnwindSafe(|| clock.block_on(life)))
        .unwrap_or_else(|panic| Err(panicked(&*panic)));
    // Its fault is not what it kept before.
    store.data_mut().put_down();
    // While its device still is there.
    store.data_mut().place = None;
    lived
}

struct Life<'a> {
    store: &'a Accessor<State>,
    view: &'a Graphical,
    typing: Option<Writes>,
    seen: Option<Around>,
    todo: UnboundedReceiver<Job>,
    /// The next thing to do, where it was looked at and was not input.
    kept: Option<Job>,
    frames: u64,
}

impl Life<'_> {
    async fn next(&mut self) -> Option<Job> {
        match self.kept.take() {
            Some(job) => Some(job),
            None => self.todo.recv().await,
        }
    }

    async fn run(mut self) -> Result<(), End> {
        if !self.start().await? {
            return Ok(());
        }
        let mut lost: Option<Instant> = None;
        loop {
            let now = Instant::now();
            let (mourning, keeps) = self.with(|state| {
                let seen = state.setting.shown;
                let due = |state: &State| state.keep.as_ref().and_then(|keep| keep.due(seen));
                if due(state).is_some_and(|due| due <= now) {
                    state.put_down();
                }
                (state.mourning, due(state))
            });
            let ends = lost.filter(|_| mourning).map(|since| since + MOURNING);
            if ends.is_some_and(|ends| ends <= now) {
                return Err(End::lost());
            }
            let job = match ends.into_iter().chain(keeps).min() {
                Some(wakes) => match timeout_at(wakes.into(), self.next()).await {
                    Ok(job) => job,
                    Err(_) => continue,
                },
                None => self.next().await,
            };
            let Some(job) = job else { return Ok(()) };
            if !self.see_to(job).await? {
                return Ok(());
            }
            let mourning = self.with(|state| state.mourning);
            lost = mourning.then(|| lost.unwrap_or_else(Instant::now));
        }
    }

    /// Has the view start; meanwhile only what does not concern it is done. Whether it goes on.
    async fn start(&mut self) -> Result<bool, End> {
        let given = self.with(|state| state.setting);
        let mut start = Box::pin(
            self.view
                .bramble_screen_view()
                .call_start(self.store, given),
        );
        let mut changed = false;
        let said = loop {
            let job = tokio::select! {
                said = &mut start => break said,
                job = self.todo.recv() => job,
            };
            match job {
                None | Some(Job::Close(_)) => {
                    self.with(State::put_down);
                    return Ok(false);
                }
                Some(Job::Change(setting)) => {
                    changed = true;
                    self.store.with(|mut state| state.get().setting = setting);
                }
                Some(Job::Show(window, done)) => self.show_on(window, &done)?,
                Some(Job::Look(said)) => self.look(false, &said),
                #[cfg(feature = "trial")]
                Some(Job::ShowAt(glass)) => self.show_at(glass)?,
                // Neither a frame nor input before it has started. Back: it has no step.
                Some(_) => {}
            }
        };
        match said {
            Ok(Ok(())) => {}
            Ok(Err(sentence)) => return Err(End::new(How::Refused, &sentence, "its own word")),
            Err(error) => return Err(End::stopped(&error)),
        }
        drop(start);
        self.with(|state| {
            state.started = true;
            let Began { loaded, device, .. } = state.began;
            state.began.rest = state.since.elapsed().saturating_sub(loaded + device);
            state.tell(Word::On(state.began));
            state.wake();
        });
        if changed {
            let setting = self.with(|state| state.setting);
            self.call_change(setting).await?;
        }
        Ok(true)
    }

    /// Whether the view goes on.
    async fn see_to(&mut self, job: Job) -> Result<bool, End> {
        let view = self.view.bramble_screen_view();
        match job {
            Job::Change(setting) => self.change(setting).await?,
            Job::Take(input) => self.take(input).await?,
            Job::Hear(field, word) => self.hear(field, word).await?,
            Job::Frame(now) => self.frame(now).await?,
            Job::Show(window, done) => self.show_on(window, &done)?,
            Job::Back(stays) => {
                let _ = stays.try_send(went(view.call_back(self.store).await)?);
            }
            Job::Look(said) => self.look(true, &said),
            Job::Text(said) => {
                if let Some(seen) = &self.seen {
                    let seen = seen.bramble_tty_seen();
                    let rows = went(seen.call_text(self.store).await)?;
                    let links = went(seen.call_links(self.store).await)?;
                    let _ = said.try_send(Text { rows, links });
                }
            }
            Job::Close(closed) => {
                went(view.call_close(self.store).await)?;
                self.with(State::put_down);
                let _ = closed.try_send(());
                return Ok(false);
            }
            #[cfg(feature = "trial")]
            Job::ShowAt(glass) => self.show_at(glass)?,
            #[cfg(feature = "trial")]
            Job::Read(said) => {
                let pixels = self.with(|state| match &mut state.place {
                    Some(Place::Held(held)) => held.read(),
                    _ => None,
                });
                let _ = said.try_send(pixels);
            }
        }
        Ok(true)
    }

    async fn take(&self, input: Input) -> Result<(), End> {
        let acts = match &input {
            Input::Pointer(pointer) => matches!(pointer.deed, Deed::Down(_) | Deed::Up(_)),
            Input::Key(key) => key.press == Press::Down,
            _ => false,
        };
        self.with(|state| state.acted = acts.then(Instant::now).or(state.acted));
        went(
            self.view
                .bramble_screen_view()
                .call_take(self.store, input)
                .await,
        )
    }

    async fn hear(&self, field: u32, word: Written) -> Result<(), End> {
        let Some(typing) = &self.typing else {
            return Ok(());
        };
        self.with(|state| state.acted = Some(Instant::now()));
        went(
            typing
                .bramble_text_typing()
                .call_hear(self.store, field, word)
                .await,
        )
    }

    async fn change(&mut self, setting: Setting) -> Result<(), End> {
        self.with(|state| {
            let old = std::mem::replace(&mut state.setting, setting);
            let sized = (old.width, old.height) != (setting.width, setting.height);
            state.wanted |= sized || (setting.shown && !old.shown);
        });
        self.call_change(setting).await
    }

    async fn call_change(&self, setting: Setting) -> Result<(), End> {
        went(
            self.view
                .bramble_screen_view()
                .call_change(self.store, setting)
                .await,
        )?;
        self.with(State::wake);
        Ok(())
    }

    fn show_on(&self, window: Option<Arc<dyn Window>>, done: &SyncSender<()>) -> Result<(), End> {
        self.with(|state| {
            // The old one goes first: a window has one surface at a time.
            state.place = None;
            if let Some(window) = window {
                state.place = Some(Place::Surface(Surface::new(state.gpu(), window)?));
                state.wanted = true;
            }
            state.wake();
            let _ = done.try_send(());
            Ok(())
        })
    }

    #[cfg(feature = "trial")]
    fn show_at(&self, glass: crate::Glass) -> Result<(), End> {
        self.with(|state| match &mut state.place {
            Some(Place::Held(held)) => held.show_at(glass),
            _ => Ok(()),
        })
    }

    fn look(&self, on: bool, said: &SyncSender<Look>) {
        let _ = said.try_send(self.with(|state| Look {
            on,
            frames: self.frames,
            wanted: state.wanted,
            #[cfg(feature = "trial")]
            calls: state.calls,
        }));
    }

    async fn frame(&mut self, now: u64) -> Result<(), End> {
        let begun = Instant::now();
        let picture = self.with(|state| -> Result<_, End> {
            state.coming = false;
            let can = state.stepped || (state.wanted && state.setting.shown);
            let Some(form) = state.form().map_err(|e| End::stopped(&e))?.filter(|_| can) else {
                return Ok(None);
            };
            let next = match &mut state.place {
                Some(Place::Surface(surface)) => surface.next(form)?,
                #[cfg(feature = "trial")]
                Some(Place::Held(held)) => held.next(form)?,
                None => return Ok(None),
            };
            match next {
                Next::Here(texture) => {
                    state.wanted = false;
                    state.picture(texture, form).map(Some)
                }
                Next::Later => {
                    state.wake();
                    Ok(None)
                }
                Next::Lost => {
                    state.mourning = true;
                    Ok(None)
                }
            }
        })?;
        let Some(picture) = picture else {
            return Ok(());
        };
        let got = Instant::now();
        let view = self.view.bramble_screen_view();
        // What was done on its screen while this waited for a picture to draw on is in it already.
        while self.kept.is_none() {
            match self.todo.try_recv() {
                Ok(Job::Take(input)) => self.take(input).await?,
                Ok(Job::Hear(field, word)) => self.hear(field, word).await?,
                Ok(job) => self.kept = Some(job),
                Err(_) => break,
            }
        }
        went(view.call_frame(self.store, now, picture).await)?;
        let drawn = Instant::now();
        self.with(State::show)?;
        self.frames += 1;
        let showed = drawn.elapsed();
        let finished = self.with(|state| match &state.place {
            #[cfg(feature = "trial")]
            Some(Place::Held(held)) => held.finish(),
            _ => false,
        });
        let drawn = Drawn {
            at: now,
            waited: got - begun,
            drew: drawn - got,
            showed,
            finished: finished.then(|| drawn.elapsed()),
        };
        self.with(|state| state.tell(Word::Drawn(drawn)));
        Ok(())
    }

    fn with<R>(&self, job: impl FnOnce(&mut State) -> R) -> R {
        self.store.with(|mut access| job(access.get()))
    }
}

/// What a call into the view came to.
fn went<T>(answer: wasmtime::Result<T>) -> Result<T, End> {
    answer.map_err(|error| End::stopped(&error))
}
