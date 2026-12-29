//! What is Android's: a layer, touches, the display's signals, the app's own threads.
//!
//! - The view's pictures go to a layer of the app's own, laid beside the bar at each window Android gives, and again when
//!   that is turned: the view draws in the new size at once, and Android scales the last picture until then.
//! - A frame is due when the display says so: a thread for the view alone has Android's signals, so what the bar
//!   does costs the view no frame, and what the view does costs the bar none.
//! - Touches on the layer are the view's, each finger of them. Where it writes is `writes.rs`, and what it sounds and
//!   hears by `sounds.rs`.
//! - A view that is likely to be opened is started before, unseen: a driver takes long over the first device it is
//!   asked for, and the view is who asks.

use std::collections::{BTreeSet, VecDeque};
use std::hash::{Hash as _, Hasher};
#[cfg(feature = "compile")]
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};
use std::{fmt, mem, thread};

use bramble_screen_host::terminal::{Program, Said as Told};
use bramble_screen_host::{
    Began, Button, Component, Deed, Drawn, Edges, Host, How, Input, Pointer, Setting, Tool, View,
    Word,
};
use oxidroid_activity::{Choreographer, Looper, Priority, Waker, log};
use oxidroid_layer::{Layer, NativeWindow, Place, touches_at_once};
use oxidroid_xilem::{Device, Input as Touch, Phase, Phone, Size, changed, now};
use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle,
};

use crate::keeps::{Keeps, Opening};
use crate::kept::{Kept, Shelf, hash};
use crate::sounds::{self, Sounds};
use crate::writes::Writes;
use crate::{Spot, VIEWS, covered, late, panics, place, press};

/// A second, between two times that the app is told to look again.
const SECOND: Duration = Duration::from_secs(1);
/// Until a window that was not there is asked for again.
const SOON: Duration = Duration::from_millis(50);
/// How long nothing else is to happen before a view is started that nobody has opened yet.
const CALM: Duration = Duration::from_secs(1);
/// How long the app thread may wait, when its window goes, for what a view keeps to be written.
const KEEPS: Duration = Duration::from_millis(300);
/// What stands for a view's own line while it is compiled.
pub const COMES: &str = "Being made ready for this phone";
/// By when a view that was left has said the last it had to, or will not: the host of a view gives it a second.
const LAST: Duration = Duration::from_millis(1500);

/// What there is to say of a view, on any thread. The app's `news` comes after each but [`Said::Drawn`], and once a
/// second while a view is shown.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Said {
    /// It has started, and what that took.
    On(Began),
    /// It was compiled first, for so long, to so many bytes: its file is new here, or the app has another engine than when
    /// that was done last. [`COMES`] was its line then.
    Made(Duration, usize),
    /// Its own line for whoever looks at it.
    Line(String),
    /// A picture of it was handed to the display, and whether it has asked for the next.
    Drawn(Drawn, bool),
    /// That picture was the first made since a finger moved: how old the finger's last word in it was when the app had
    /// it, when the picture was handed over, and when Android expects to show it, if it says so.
    Followed(Duration, Duration, Option<Duration>),
    /// The display's signals and the ways of a picture from one to the screen, in words: once for an opening.
    Signals(String),
    /// Its layer is to be laid here; and it comes back into sight with that, or changes its shape.
    Lays(Place, bool, bool),
    /// The layer is laid, or there was no window for it: then it is tried again.
    Laid(bool),
    /// The microphone is open for it, or no longer: the app says so beside it, where it cannot draw.
    Hears(bool),
    /// The speaker or the microphone was opened: how soon, and what Android gave, in words.
    Opened(String),
    /// A sound was heard after a silence, so long after the finger that came down before it, by Android's word on when it
    /// is.
    Sounded(Duration),
    /// It is a terminal, and this is said of the program at its other end.
    Program(Told),
    /// It is over: why, in a sentence, or nothing where the person went back out of it. The app leaves it.
    Over(String),
}

/// What all views of the process share, once it is made.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Ready {
    /// The GPU that a view is given, by name and driver.
    pub gpu: String,
    /// What it took to make the engine.
    pub engine: Duration,
    /// To load the views' machine code.
    pub code: Duration,
    /// To find the GPU.
    pub card: Duration,
}

/// The view that is not built in and was opened last, by its hash; none yet while it is loaded.
type Brought = Option<(String, Option<Result<Component, String>>)>;

struct Engine {
    host: Host,
    /// As [`VIEWS`].
    views: Vec<Component>,
    /// What stands for the engine where machine code is kept: its version, its settings and what it uses of the
    /// processor.
    key: String,
    brought: Mutex<Brought>,
    ready: Ready,
}

/// Where the views lie that were added, once the app has said.
static SHELF: OnceLock<Shelf> = OnceLock::new();
/// What they keep.
static KEPT: OnceLock<Keeps> = OnceLock::new();

/// The views that are added lie in `dir` from now on, a directory of the app's own that nothing else is in; and with them
/// what is made here of those `lent` ([`Shelf::lends`]). The first word on it counts.
pub fn lies(dir: PathBuf, lent: impl IntoIterator<Item = (String, PathBuf)>) -> &'static Shelf {
    let built = || VIEWS.iter().map(|view| view.name).collect();
    SHELF.get_or_init(|| Shelf::at(dir, built(), lent))
}

/// Has a sentence against what takes so many bytes of memory, if it has one.
#[cfg(feature = "compile")]
type Weighs = Box<dyn Fn(u64) -> Result<(), String> + Send + Sync>;

/// What weighs a file before it is compiled, once the app has said.
#[cfg(feature = "compile")]
static WEIGHS: OnceLock<Weighs> = OnceLock::new();

/// Nothing is compiled from now on that `weighs` has a sentence against: it is given how many bytes of memory that takes
/// ([`crate::takes`]). The first word on it counts.
#[cfg(feature = "compile")]
pub fn weighs(weighs: impl Fn(u64) -> Result<(), String> + Send + Sync + 'static) {
    let _ = WEIGHS.set(Box::new(weighs));
}

/// What all views kept that are lent goes, for good: they are nobody's any more.
pub fn forgets_lent() {
    if let Some(keeps) = keeps() {
        keeps.forgets_lent();
    }
}

/// The views that were added, once [`lies`] was called.
pub fn shelf() -> Option<&'static Shelf> {
    SHELF.get()
}

/// What the views keep, once [`lies`] was called.
fn keeps() -> Option<&'static Keeps> {
    let shelf = shelf()?;
    Some(KEPT.get_or_init(|| Keeps::new(shelf, |why| log(Priority::Warn, why))))
}

/// A view that was added, and what that took.
#[cfg(feature = "compile")]
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Added {
    /// It.
    pub kept: Kept,
    /// How long it took to compile.
    pub took: Duration,
    /// How many bytes of machine code that gave.
    pub code: usize,
}

/// Compiles the view in `file`, which `about` has nothing against, and keeps it under this name, in the place `instead`
/// of an earlier version if there is one ([`Shelf::keep`]). It takes its time, a processor's all: on a thread of the
/// caller's own.
///
/// How much memory it takes nobody can say before: the compiler holds a function at a time for each processor, and what
/// it made of the others. For the components of this tree it was at most 70 times their size.
///
/// # Errors
/// In a sentence, why it is not added.
#[cfg(feature = "compile")]
pub fn add(name: &str, file: &[u8], instead: Option<&str>) -> Result<Added, String> {
    let shelf = shelf().ok_or("This phone has no place for it yet.")?;
    let engine = waited()?;
    let Compiled { code, took, .. } = engine.compiles(file)?;
    let sha256 = hash(file);
    let kept = shelf
        .keep_code(&sha256, &engine.key, &code)
        .and_then(|()| shelf.keep(name, file, instead))
        .map_err(|error| format!("It cannot be kept on this phone: {error}."))?;
    Ok(Added {
        kept,
        took,
        code: code.len(),
    })
}

/// Takes away the view at this place, which was added, and all that is of it. If it is on the screen, it stays there
/// until it is left.
///
/// # Errors
/// In a sentence, why it is there still.
pub fn remove(id: &str) -> Result<(), String> {
    let shelf = shelf().ok_or("This phone has none.")?;
    let kept = shelf.get(id);
    let removed = shelf.remove(id);
    removed.map_err(|error| format!("It cannot be removed: {error}."))?;
    if let Some(keeps) = keeps() {
        keeps.forget(id);
    }
    if let (Some(Ok(engine)), Some(kept)) = (ENGINE.get(), kept) {
        let mut brought = engine.brought();
        brought.take_if(|(brought, _)| *brought == kept.sha256);
    }
    Ok(())
}

/// The engine, waited for.
#[cfg(feature = "compile")]
fn waited() -> Result<&'static Engine, String> {
    prepare();
    ENGINE.wait().as_ref().map_err(String::clone)
}

/// What was made of a view for this phone.
struct Compiled {
    view: Component,
    /// Its machine code.
    code: Vec<u8>,
    took: Duration,
}

/// How far a view is on its way to the screen.
enum Way {
    There(Component),
    /// It is being loaded; the app's `news` comes after.
    Coming,
    Not(String),
}

impl Engine {
    fn brought(&self) -> MutexGuard<'_, Brought> {
        self.brought.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The view of this hash; one that was added is loaded beside, the first time it is asked for. `says` is told if
    /// that takes longer.
    fn view(&'static self, sha256: &str, says: &Arc<dyn Fn(Said) + Send + Sync>) -> Way {
        if let Some(which) = VIEWS.iter().position(|view| view.sha256 == sha256) {
            return match self.views.get(which) {
                Some(view) => Way::There(view.clone()),
                None => Way::Not("There is no such app.".into()),
            };
        }
        let mut brought = self.brought();
        match &mut *brought {
            Some((of, Some(Ok(view)))) if of == sha256 => return Way::There(view.clone()),
            Some((of, None)) if of == sha256 => return Way::Coming,
            Some((of, Some(Err(why)))) if of == sha256 => {
                // The next time it is tried again.
                let why = mem::take(why);
                *brought = None;
                return Way::Not(why);
            }
            _ => {}
        }
        *brought = Some((sha256.to_owned(), None));
        let (of, says) = (sha256.to_owned(), says.clone());
        let spawned = thread::Builder::new().name("bring".into()).spawn(move || {
            let view = self.brings(&of, &says);
            let mut brought = self.brought();
            // Another may have been asked for since, or this one removed.
            if let Some((_, its)) = brought.as_mut().filter(|(brought, _)| *brought == of) {
                *its = Some(view);
            }
            drop(brought);
            changed();
        });
        match spawned {
            Ok(_) => Way::Coming,
            Err(error) => {
                *brought = None;
                Way::Not(format!("It could not start: {error}."))
            }
        }
    }

    /// Loads a view that was added, or is lent: what this engine made of it before, or what it makes of its file now.
    fn brings(
        &self,
        sha256: &str,
        says: &Arc<dyn Fn(Said) + Send + Sync>,
    ) -> Result<Component, String> {
        let shelf = shelf().ok_or("There is no such app.")?;
        if let Some(code) = shelf.code(sha256, &self.key) {
            // SAFETY: these bytes are what `keep_code` was given by an engine of this very version, with these settings,
            // for this processor (`key`): what its `serialize` gave (`compiles`). They lie in the app's own directory,
            // where nobody else writes, and are whole and unchanged by the hash behind them. Of what was opened only the
            // component is ever kept, in a file of its own that is not run but compiled.
            #[allow(unsafe_code)]
            let view = unsafe { self.host.load(&code) };
            match view {
                Ok(view) => return Ok(view),
                Err(error) => log(Priority::Warn, &format!("kept code was refused: {error:#}")),
            }
        }
        says(Said::Line(COMES.into()));
        changed();
        let file = shelf.file(sha256);
        let file = file.map_err(|error| format!("Its file cannot be read: {error}."))?;
        let Compiled { view, code, took } = self.compiles(&file)?;
        says(Said::Made(took, code.len()));
        if let Err(error) = shelf.keep_code(sha256, &self.key, &code) {
            log(
                Priority::Warn,
                &format!("its machine code was not kept: {error}"),
            );
        }
        Ok(view)
    }

    /// A view compiled for this phone, if the phone has the memory for that and the view what it asks for. One at a time:
    /// another waits.
    #[cfg(feature = "compile")]
    fn compiles(&self, file: &[u8]) -> Result<Compiled, String> {
        static ONE: Mutex<()> = Mutex::new(());
        let warns = |what: &str, error| log(Priority::Warn, &format!("{what}: {error:#}"));
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        if let (Some(weighs), Ok(takes)) = (WEIGHS.get(), crate::takes(&mut Cursor::new(file))) {
            weighs(takes)?;
        }
        let since = Instant::now();
        let made = || {
            let view = self.host.compile(file)?;
            let code = view.serialize()?;
            Ok::<_, bramble_screen_host::Error>((view, code))
        };
        let (view, code) = made().map_err(|error| {
            warns("a view was not compiled", error);
            "This file is damaged. Get it once more."
        })?;
        let took = since.elapsed();
        self.host.fits(&view).map_err(|error| {
            warns("a view that does not fit", error);
            "This app asks for something that this Bramble does not have. A newer one may have it."
        })?;
        Ok(Compiled { view, code, took })
    }

    #[cfg(not(feature = "compile"))]
    fn compiles(&self, _: &[u8]) -> Result<Compiled, String> {
        Err("This Bramble makes no app ready.".into())
    }
}

/// A hash of an engine that is the same whichever standard library the app was built with.
#[derive(Default)]
struct Key(Vec<u8>);

impl Hasher for Key {
    fn write(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }

    fn finish(&self) -> u64 {
        0
    }
}

static ENGINE: OnceLock<Result<Engine, String>> = OnceLock::new();

/// Makes the engine and looks for the GPU, once for the process and on a thread of its own: a driver may take its
/// time. The app's `news` comes after.
pub fn prepare() {
    static MAKING: Once = Once::new();
    MAKING.call_once(|| {
        panics(|line| log(Priority::Error, line));
        let made = thread::Builder::new().name("engine".into()).spawn(|| {
            let engine = engine();
            let gpu = engine.as_ref().map(|engine| &engine.ready);
            for view in VIEWS {
                let (name, hash) = (view.name, view.sha256);
                log(Priority::Info, &format!("view sha256:{hash} {name}"));
            }
            log(Priority::Info, &format!("the views' GPU: {gpu:?}"));
            let _ = ENGINE.set(engine);
            changed();
        });
        if let Err(error) = made {
            let _ = ENGINE.set(Err(format!("A view cannot be made ready here: {error}")));
        }
    });
}

/// What [`prepare`] came to, or in a sentence why no view can be shown; none while it is at it.
pub fn ready() -> Option<Result<&'static Ready, &'static str>> {
    let made = ENGINE.get()?.as_ref();
    Some(made.map(|engine| &engine.ready).map_err(String::as_str))
}

fn engine() -> Result<Engine, String> {
    #[allow(unsafe_code)]
    let made = || -> bramble_screen_host::Result<_> {
        let since = Instant::now();
        let host = Host::new(&crate::engine::config())?.with_audio(Sounds);
        let engine = since.elapsed();
        // SAFETY: these are the bytes `../make` had from the engine's own `precompile_component`, built into this
        // library; no others ever come here.
        let views = VIEWS.iter().map(|view| unsafe { host.load(view.code) });
        let views = views.collect::<bramble_screen_host::Result<_>>()?;
        Ok((host, views, engine, since.elapsed() - engine))
    };
    let (host, views, engine, code) =
        made().map_err(|error| format!("A view cannot be made ready here: {error:#}"))?;
    let mut key = Key::default();
    host.engine().precompile_compatibility_hash().hash(&mut key);
    let key = hash(&key.0)[..16].to_owned();
    let since = Instant::now();
    let none = "This phone gives the app no Vulkan, by which a view draws.";
    let card = host.cards().into_iter().next().ok_or(none)?;
    let stands_in = if card.software {
        ", which is no GPU but a program"
    } else {
        ""
    };
    let ready = Ready {
        gpu: format!("{}{stands_in}. {} {}", card.name, card.by, card.driver),
        engine,
        code,
        card: since.elapsed(),
    };
    Ok(Engine {
        host,
        views,
        key,
        brought: Mutex::new(None),
        ready,
    })
}

/// A layer's window, as wgpu and the host of a view take one.
struct Shown(Arc<NativeWindow>);

impl HasWindowHandle for Shown {
    #[allow(unsafe_code)]
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(self.0.raw()));
        // SAFETY: the window lives while `self` does.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl HasDisplayHandle for Shown {
    #[allow(unsafe_code)]
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let raw = RawDisplayHandle::Android(AndroidDisplayHandle::new());
        // SAFETY: Android's has nothing in it that could go.
        Ok(unsafe { DisplayHandle::borrow_raw(raw) })
    }
}

/// The display's signals for one view, on a thread of their own. It ends when it is told to, whatever the view does.
struct Ticks {
    waker: Waker,
    wanted: AtomicBool,
    /// The view asked for a frame since it was last given one.
    asked: AtomicBool,
    over: AtomicBool,
    /// When the view was last given one, in nanoseconds of the signals' own clock.
    given: AtomicU64,
    /// It has one whose picture is not handed over.
    drawing: AtomicBool,
    /// Pictures are begun as late as they may be ([`Stage::late`]).
    late: Arc<AtomicBool>,
    /// How long pictures take from the word to the view to the handing over: the longest lately, in nanoseconds.
    takes: AtomicU64,
    /// The first one was handed over, which is no measure of the others.
    began: AtomicBool,
    /// When Android expects to show the one the view was last given; 0, if it does not say.
    expected: AtomicU64,
    /// [`Said::Signals`], until it is said.
    signals: Mutex<Option<String>>,
    view: OnceLock<Weak<View>>,
}

impl Ticks {
    fn start(late: Arc<AtomicBool>) -> Option<Arc<Ticks>> {
        let (tx, rx) = sync_channel::<Arc<Ticks>>(1);
        thread::Builder::new()
            .name("ticks".into())
            .spawn(move || {
                let Some(looper) = Looper::prepare() else {
                    return;
                };
                let Some(choreographer) = Choreographer::instance(&looper) else {
                    return;
                };
                let ticks = Arc::new(Ticks {
                    waker: looper.waker(),
                    wanted: AtomicBool::new(false),
                    asked: AtomicBool::new(false),
                    over: AtomicBool::new(false),
                    given: AtomicU64::new(0),
                    drawing: AtomicBool::new(false),
                    late,
                    takes: AtomicU64::new(0),
                    began: AtomicBool::new(false),
                    expected: AtomicU64::new(0),
                    signals: Mutex::new(None),
                    view: OnceLock::new(),
                });
                if tx.send(ticks.clone()).is_ok() {
                    ticks.run(&looper, &choreographer);
                }
            })
            .ok()?;
        rx.recv().ok()
    }

    fn run(&self, looper: &Looper, choreographer: &Choreographer) {
        let mut told = Instant::now();
        // A picture that is late is shown one signal later, and one made for the signal it missed would wait behind it,
        // as would each after that: a queue that grew by one stays so, and the finger is a picture further off. So that
        // signal is let go by. Only the one: what was asked for may have come to no picture.
        let mut let_go = false;
        let mut first = true;
        // The next signal is asked for and has not come.
        let mut comes = false;
        while !self.over.load(Ordering::Acquire) {
            let wait = (told + SECOND).saturating_duration_since(Instant::now());
            looper.poll(i32::try_from(wait.as_millis() + 1).unwrap_or(1000));
            if let Some(at) = choreographer.take_frame()
                && let Some(view) = self.view.get().and_then(Weak::upgrade)
            {
                comes = false;
                if !self.asked.load(Ordering::Acquire) {
                    // It was asked for ahead, and the view wants none.
                    continue;
                }
                let_go = self.drawing.swap(true, Ordering::AcqRel) && !let_go;
                if let_go {
                    choreographer.post_frame_with_timelines();
                    comes = true;
                } else {
                    let at = at.unsigned_abs();
                    let ways = choreographer.take_timelines().into_iter();
                    let ways: Vec<_> = ways
                        .map(|way| (way.deadline.unsigned_abs(), way.shown.unsigned_abs()))
                        .collect();
                    if mem::take(&mut first) {
                        *self.signals() = Some(late::told(at, &ways));
                    }
                    let taken =
                        late::taken(at, nanos(now()), self.takes.load(Ordering::Acquire), &ways);
                    let (wait, expected) = taken.unwrap_or_default();
                    if self.late.load(Ordering::Acquire) {
                        // Before the wait: near the next signal it is too late to ask for that one.
                        choreographer.post_frame_with_timelines();
                        comes = true;
                        thread::sleep(Duration::from_nanos(wait));
                    }
                    self.expected.store(expected, Ordering::Release);
                    self.asked.store(false, Ordering::Release);
                    self.given.store(nanos(now()), Ordering::Release);
                    view.frame(at);
                }
            }
            if self.wanted.swap(false, Ordering::AcqRel) && !mem::replace(&mut comes, true) {
                choreographer.post_frame_with_timelines();
            }
            if told.elapsed() >= SECOND {
                told = Instant::now();
                // The bar may say how the view does.
                changed();
            }
        }
    }

    fn signals(&self) -> MutexGuard<'_, Option<String>> {
        self.signals.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The picture is handed over.
    fn drawn(&self) {
        if self.began.swap(true, Ordering::AcqRel) {
            let took = nanos(now()).saturating_sub(self.given.load(Ordering::Acquire));
            let takes = self.takes.load(Ordering::Acquire);
            self.takes
                .store(late::takes(takes, took), Ordering::Release);
        }
        self.drawing.store(false, Ordering::Release);
    }

    fn want(&self) {
        self.asked.store(true, Ordering::Release);
        self.wanted.store(true, Ordering::Release);
        self.waker.wake();
    }

    fn end(&self) {
        self.over.store(true, Ordering::Release);
        self.waker.wake();
    }
}

/// Whether the app hears of a view.
enum Hears {
    /// Not yet, as nobody has opened it: this is what there will be to say.
    Later(Vec<Said>),
    Now,
    /// It was left: the next is not to be taken for it.
    Never,
}

/// How the app hears of one view.
#[derive(Clone)]
struct Ear {
    says: Arc<dyn Fn(Said) + Send + Sync>,
    hears: Arc<Mutex<Hears>>,
    /// From when it is on the screen.
    ticks: Arc<OnceLock<Arc<Ticks>>>,
    /// The words of fingers that no picture has yet: when the view was told, and when Android has it that it was.
    fingers: Arc<Mutex<VecDeque<(Duration, Duration)>>>,
    /// Where what it keeps goes, if it has a place.
    keeps: Option<Opening>,
    writes: Arc<Writes>,
}

impl Ear {
    fn fingers(&self) -> MutexGuard<'_, VecDeque<(Duration, Duration)>> {
        self.fingers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The view is told of a finger, `at` this moment of Android's.
    fn finger(&self, at: Duration) {
        let mut fingers = self.fingers();
        // Of a view that draws nothing the first ones go.
        if fingers.len() == 64 {
            fingers.pop_front();
        }
        fingers.push_back((now(), at));
    }

    /// A picture was handed over. What the view was told before it was given that one is in it.
    fn followed(&self, ticks: &Ticks) {
        let given = Duration::from_nanos(ticks.given.load(Ordering::Acquire));
        let mut last = None;
        {
            let mut fingers = self.fingers();
            while fingers.front().is_some_and(|(told, _)| *told <= given) {
                last = fingers.pop_front();
            }
        }
        if let Some((told, at)) = last {
            let since = |then: Duration| then.saturating_sub(at);
            let expected = Some(ticks.expected.load(Ordering::Acquire)).filter(|&at| at > 0);
            let expected = expected.map(|at| since(Duration::from_nanos(at)));
            self.say(Said::Followed(since(told), since(now()), expected));
        }
    }

    fn hears(&self) -> MutexGuard<'_, Hears> {
        self.hears.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn say(&self, said: Said) {
        let picture = matches!(said, Said::Drawn(..) | Said::Followed(..));
        match &mut *self.hears() {
            Hears::Later(kept) => kept.push(said),
            Hears::Now => (self.says)(said),
            Hears::Never => return,
        }
        if !picture {
            changed();
        }
    }

    /// Whether it ended before anybody opened it.
    fn is_over(&self) -> bool {
        matches!(&*self.hears(), Hears::Later(kept) if kept.iter().any(|said| matches!(said, Said::Over(_))))
    }

    /// It is opened: what was kept is said.
    fn opened(&self) {
        let mut hears = self.hears();
        if let Hears::Later(kept) = mem::replace(&mut *hears, Hears::Now) {
            kept.into_iter().for_each(|said| (self.says)(said));
        }
        drop(hears);
        self.writes.opened();
    }

    /// What the view says, on its thread or another.
    fn hear(&self, word: Word) {
        let ticks = self.ticks.get();
        match word {
            // None is asked for before it is on the screen.
            Word::Frame => {
                if let Some(ticks) = ticks {
                    ticks.want();
                }
            }
            Word::Drawn(drawn) => {
                let asked = ticks.is_some_and(|ticks| ticks.asked.load(Ordering::Acquire));
                self.say(Said::Drawn(drawn, asked));
                if let Some(ticks) = ticks {
                    self.followed(ticks);
                    ticks.drawn();
                    let signals = ticks.signals().take();
                    if let Some(signals) = signals {
                        self.say(Said::Signals(signals));
                    }
                }
            }
            Word::On(began) => self.say(Said::On(began)),
            Word::Say(line) => {
                log(Priority::Info, &format!("the view says: {line}"));
                self.say(Said::Line(line));
            }
            Word::Ended(end) => {
                log(Priority::Info, &format!("the view ended: {end:?}"));
                if end.how != How::Closed {
                    self.say(Said::Over(end.sentence));
                }
            }
            // Of one that was left too.
            Word::Kept(bytes) => {
                if let Some(opening) = &self.keeps {
                    opening.keep(bytes);
                }
            }
            Word::Hears(hears) => self.say(Said::Hears(hears)),
            Word::Program(told) => self.say(Said::Program(told)),
            Word::Write(_) | Word::Leave | Word::Copy(_) | Word::Paste => self.writes.hears(word),
            // No keys and no wheel here.
            _ => {}
        }
    }
}

/// Which view: the one at a place, in the version whose file has this hash.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Which {
    place: Arc<str>,
    sha256: Arc<str>,
}

impl Which {
    fn new(place: &str, sha256: &str) -> Self {
        Self {
            place: place.into(),
            sha256: sha256.into(),
        }
    }
}

/// A view on the screen, or ready to be.
struct Open {
    which: Which,
    view: Arc<View>,
    ear: Ear,
    /// None before the main thread has made it, and again when it is closed.
    layer: Arc<Mutex<Option<Layer>>>,
    /// Where it lies in the app's window, and what that window is.
    place: Place,
    size: Size,
    setting: Setting,
    /// The fingers that came down on it.
    down: BTreeSet<i32>,
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(ticks) = self.ear.ticks.get() {
            ticks.end();
        }
    }
}

/// Says where the program is that a terminal is for, on any thread, and does not wait.
pub type Where = Arc<dyn Fn() -> Option<Program> + Send + Sync>;

/// What is to be done at the next [`Stage::act`].
#[derive(Default)]
struct Due {
    out: bool,
    /// This one shown; a terminal, with its program there.
    open: Option<(Which, Option<Where>)>,
    lay: bool,
}

/// Where a view is shown: in the part of the window that the app's screens leave for it. It is the app thread's.
pub struct Stage {
    says: Arc<dyn Fn(Said) + Send + Sync>,
    /// Where the screens have room for a view, while they do.
    spot: Option<Spot>,
    size: Option<Size>,
    device: Device,
    due: Due,
    /// There was no window to lay the layer on.
    again: Arc<AtomicBool>,
    open: Option<Open>,
    /// One that is started and that nobody has opened yet.
    waits: Option<Open>,
    /// [`Stage::expect`].
    expects: Option<Which>,
    /// Since when one could be started, if that is so.
    calm: Option<Instant>,
    /// One ended before it was opened: no other is started for as long as one is expected.
    failed: bool,
    /// Views that were left and may still be putting away their things: the place of each, and since when.
    leaving: Vec<(Arc<str>, Instant, Arc<View>)>,
    /// They are looked at again soon.
    looks: Arc<AtomicBool>,
    late: Arc<AtomicBool>,
}

impl fmt::Debug for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stage")
            .field("open", &self.open.is_some())
            .field("waits", &self.waits.is_some())
            .field("due", &self.due.open.is_some())
            .field("leaving", &self.leaving.len())
            .finish_non_exhaustive()
    }
}

impl Stage {
    /// An empty one. `says` is called on any thread, and returns at once.
    pub fn new(device: &Device, says: impl Fn(Said) + Send + Sync + 'static) -> Self {
        Self {
            says: Arc::new(says),
            spot: None,
            size: None,
            device: *device,
            due: Due::default(),
            again: Arc::default(),
            open: None,
            waits: None,
            expects: None,
            calm: None,
            failed: false,
            leaving: Vec::new(),
            looks: Arc::default(),
            late: Arc::default(),
        }
    }

    /// Whether a picture is begun as late as it may be and still be shown when it would have been, by what Android says
    /// of its ways and by how long the last ones took. What a finger does until then is in it. Not so before this is
    /// called.
    pub fn late(&mut self, late: bool) {
        self.late.store(late, Ordering::Release);
    }

    /// The window has come, or has another size, or is gone (`App::window`).
    pub fn window(&mut self, window: Option<Size>) {
        self.size = window;
        self.due.lay = window.is_some();
        if window.is_none() {
            // Here and now: once this returns, Android may end the app at any moment.
            self.unseen();
        }
    }

    /// The device is another (`App::device`), or the window lies on it otherwise.
    pub fn device(&mut self, device: &Device) {
        self.device = *device;
        self.due.lay = true;
        if self.open.is_some() {
            // A phone turned from one side to the other has a window of the same size, and the app is asked to do nothing.
            changed();
        }
    }

    /// Where the app's screens leave room for the view, said before each [`Stage::act`]. None is opened while they leave none.
    pub fn at(&mut self, spot: Option<Spot>) {
        self.due.lay |= self.spot != spot;
        self.spot = spot;
    }

    /// The same in the window there is.
    fn place(&self) -> Option<(Place, Size)> {
        let size = self.size?;
        Some((place(&self.spot?, &size), size))
    }

    /// Which view may well be opened soon, by its place and its hash, from what the app shows now. While that is so and the app has its
    /// window, one is started and stands ready, unseen: opened, it has only to draw. It has the memory of one that is
    /// shown, and gives it back when it is no longer expected, another is opened, or the app is left. May be said again
    /// and again.
    pub fn expect(&mut self, which: Option<(&str, &str)>) {
        let is = self.expects.as_ref().map(|it| (&*it.place, &*it.sha256));
        if is != which {
            self.failed = false;
            self.expects = which.map(|(place, sha256)| Which::new(place, sha256));
        }
    }

    /// The view of this hash is to be shown, one of [`VIEWS`] or one that was added, as soon as there is an engine and a
    /// window. Not while another is. What it keeps is kept for its `place`: the id of one that was added, the name of
    /// one that is built in, or of one that is lent what follows [`LENT`](crate::LENT).
    pub fn enter(&mut self, place: &str, sha256: &str) {
        self.enters(place, sha256, None);
    }

    /// The same for a terminal whose program is where `at` says, on this phone. It reaches that and nothing else.
    pub fn enter_at(&mut self, place: &str, sha256: &str, at: Where) {
        self.enters(place, sha256, Some(at));
    }

    fn enters(&mut self, place: &str, sha256: &str, at: Option<Where>) {
        prepare();
        if self.open.is_none() || self.due.out {
            self.due.open = Some((Which::new(place, sha256), at));
        }
    }

    /// The microphone that is open for the view closes.
    pub fn deaf(&self) {
        if let Some(open) = &self.open {
            open.view.deaf();
        }
    }

    /// The view is to go. It does at the next [`Stage::act`], whatever it does itself; it has a moment for its things.
    pub fn leave(&mut self) {
        self.due.open = None;
        self.due.out = true;
    }

    /// Whether a view is shown, or is about to be.
    pub fn shows(&self) -> bool {
        self.due.open.is_some() || (self.open.is_some() && !self.due.out)
    }

    /// Whether one is started and stands ready to be opened.
    pub fn is_ready(&self) -> bool {
        let started = |open: &Open| match &*open.ear.hears() {
            Hears::Later(kept) => kept.iter().any(|said| matches!(said, Said::On(_))),
            _ => false,
        };
        self.waits.as_ref().is_some_and(started)
    }

    /// Whether nothing is left of any view that was shown: each has given back its memory, and what it had of the GPU.
    /// One that stands ready is none of them.
    pub fn rests(&self) -> bool {
        self.due.open.is_none() && self.open.is_none() && self.leaving.is_empty()
    }

    /// The person wants back: the view may have a step of its own. If it has none, or says nothing soon, it is
    /// [`Said::Over`].
    pub fn back(&self) {
        let Some(open) = &self.open else {
            // It is not there yet.
            (self.says)(Said::Over(String::new()));
            changed();
            return;
        };
        let ear = open.ear.clone();
        open.view.back(move |stays| {
            if !stays {
                ear.say(Said::Over(String::new()));
            }
        });
    }

    /// Does what is due. Called in each `App::act`.
    pub fn act(&mut self, phone: &Phone) {
        self.leaving.retain(|(_, _, view)| !view.is_gone());
        if mem::take(&mut self.due.out) {
            self.out(phone);
        }
        if let Some((which, _)) = &self.due.open
            && let Some(open) = self
                .waits
                .take_if(|open| open.which != *which || open.ear.is_over())
        {
            self.put_away(open);
        }
        if let (Some((which, at)), Some(lies), Some(engine)) =
            (self.due.open.clone(), self.place(), ENGINE.get())
            && !self.may_keep(&which.place)
            && let Some(opened) = self.found(engine, &which.sha256)
        {
            self.due.open = None;
            let waits = self.waits.take();
            let opened = opened.and_then(|(engine, view)| match waits {
                Some(open) => Ok(open),
                None => match at {
                    None => self.start(phone, &engine.host, &which, &view, lies),
                    Some(at) => {
                        let host = engine.host.reaching(move || at());
                        let host = host.map_err(|error| format!("It could not start: {error:#}"));
                        host.and_then(|host| self.start(phone, &host, &which, &view, lies))
                    }
                },
            });
            match opened.and_then(|open| open.enter(self.late.clone())) {
                Ok(open) => {
                    self.open = Some(open);
                    self.due.lay = true;
                }
                Err(why) => {
                    (self.says)(Said::Over(why));
                    changed();
                }
            }
        }
        if self.again.swap(false, Ordering::AcqRel) | mem::take(&mut self.due.lay) {
            // Without a window it is told of the next.
            self.lay(phone);
        }
        if let Some(open) = &mut self.open {
            open.hears_of(&self.device);
        }
        for line in sounds::told() {
            (self.says)(Said::Opened(line));
        }
        if let Some(took) = sounds::sounded() {
            (self.says)(Said::Sounded(took));
        }
        self.ahead(phone);
        // Looked at again, so that the last of it goes without waiting for a touch.
        if !self.leaving.is_empty() && !self.looks.swap(true, Ordering::AcqRel) {
            soon(self.looks.clone(), false);
        }
    }

    /// Whether the last view at this place may still say what it keeps: the next is to find that.
    fn may_keep(&self, place: &str) -> bool {
        let mut leaving = self.leaving.iter();
        leaving.any(|(its, since, _)| **its == *place && since.elapsed() < LAST)
    }

    /// The view of this hash, or why there is none; nothing yet while it is loaded.
    fn found(
        &self,
        engine: &'static Result<Engine, String>,
        which: &str,
    ) -> Option<Result<(&'static Engine, Component), String>> {
        let engine = match engine {
            Ok(engine) => engine,
            Err(why) => return Some(Err(why.clone())),
        };
        match engine.view(which, &self.says) {
            Way::There(view) => Some(Ok((engine, view))),
            Way::Coming => None,
            Way::Not(why) => Some(Err(why)),
        }
    }

    /// Has a view stand ready where one is expected, and none where it is not.
    fn ahead(&mut self, phone: &Phone) {
        if self.waits.as_ref().is_some_and(|open| open.ear.is_over()) {
            self.failed = true;
        }
        if self
            .waits
            .as_ref()
            .is_some_and(|open| self.expects.as_ref() != Some(&open.which))
            && let Some(open) = self.waits.take()
        {
            self.put_away(open);
        }
        let may = !self.failed && !self.shows() && self.rests();
        // The screens have no room for one that nobody has opened: it is as large as the window until then.
        let window = self.size.map(|size| {
            let whole = Place {
                left: 0,
                top: 0,
                width: size.width,
                height: size.height,
            };
            (whole, size)
        });
        let (Some(which), Some(lies)) = (self.expects.clone().filter(|_| may), window) else {
            self.calm = None;
            if let Some(open) = self.waits.take() {
                self.put_away(open);
            }
            return;
        };
        if let Some(open) = &mut self.waits {
            open.changes(lies, &self.device);
            return;
        }
        let Some(since) = self.calm else {
            self.calm = Some(Instant::now());
            let _ = thread::Builder::new().name("calm".into()).spawn(|| {
                thread::sleep(CALM);
                changed();
            });
            return;
        };
        if since.elapsed() < CALM {
            return;
        }
        prepare();
        // What is wrong with an engine, or a view, is said when it is opened.
        let Some(found) = ENGINE
            .get()
            .and_then(|engine| self.found(engine, &which.sha256))
        else {
            return;
        };
        let started = |(engine, view): (&Engine, Component)| {
            self.start(phone, &engine.host, &which, &view, lies)
        };
        match found.and_then(started) {
            Ok(open) => {
                // One that hangs at its start would go on using the machine: it is ended.
                open.view.left();
                self.waits = Some(open);
            }
            Err(_) => self.failed = true,
        }
    }

    /// Starts a view that is not on the screen yet.
    fn start(
        &self,
        phone: &Phone,
        host: &Host,
        which: &Which,
        component: &Component,
        (place, size): (Place, Size),
    ) -> Result<Open, String> {
        let (keeps, kept) = keeps().and_then(|keeps| keeps.open(&which.place)).unzip();
        let ear = Ear {
            keeps,
            says: self.says.clone(),
            hears: Arc::new(Mutex::new(Hears::Later(Vec::new()))),
            ticks: Arc::default(),
            fingers: Arc::default(),
            writes: Writes::new(phone),
        };
        let mut setting = setting(&place, &size, &self.device, 0);
        setting.shown = false;
        let hear = {
            let ear = ear.clone();
            move |word| ear.hear(word)
        };
        let view = match kept {
            Some(kept) => host.open_keeping(component, setting, None, &kept, hear),
            None => host.open(component, setting, None, hear),
        };
        let view = view.map_err(|error| format!("It could not start: {error:#}"))?;
        let view = Arc::new(view);
        ear.writes.of(&view);
        Ok(Open {
            which: which.clone(),
            view,
            ear,
            layer: Arc::default(),
            place,
            size,
            setting,
            down: BTreeSet::new(),
        })
    }

    /// Lays the view's layer on the window there is now, and tells the view of it.
    fn lay(&mut self, phone: &Phone) {
        let Some((place, size)) = self.place() else {
            return;
        };
        let Some(open) = &mut self.open else { return };
        if (open.place, open.size) != (place, size) {
            // Where the fingers are that are down is said in the window as it was.
            open.lift();
        }
        (open.place, open.size) = (place, size);
        open.ear.writes.lies(place.left, place.top);
        let covers = open.ear.writes.covers();
        let before = mem::replace(
            &mut open.setting,
            setting(&place, &size, &self.device, covers),
        );
        open.view.change(open.setting);
        let turned = (before.width, before.height) != (place.width, place.height);
        open.ear.say(Said::Lays(place, !before.shown, turned));
        let (view, layer, ear) = (open.view.clone(), open.layer.clone(), open.ear.clone());
        let again = self.again.clone();
        phone.on_main("the view's layer", move |env, activity| {
            let mut held = layer.lock().unwrap_or_else(PoisonError::into_inner);
            if matches!(*ear.hears(), Hears::Never) {
                return Ok(());
            }
            let fresh = held.is_none();
            let layer = match &mut *held {
                Some(layer) => layer,
                none => none.insert(Layer::new(env, "view", (place.width, place.height))?),
            };
            if fresh {
                view.show_on(Some(Arc::new(Shown(layer.window()))));
            }
            let laid = layer.place(env, activity, place)?;
            touches_at_once(env, activity, true)?;
            ear.say(Said::Laid(laid));
            if !laid {
                soon(again.clone(), true);
            }
            Ok(())
        });
    }

    /// The window has gone, and with it all that was seen. A view that keeps something says so now, and that is waited
    /// for, a moment.
    fn unseen(&mut self) {
        let Some(open) = &mut self.open else { return };
        open.lift();
        open.setting.shown = false;
        open.view.change(open.setting);
        open.view.left();
        if let (Some(_), Some(keeps)) = (&open.ear.keeps, keeps()) {
            let since = Instant::now();
            // It says what it keeps before it looks up.
            open.view.look(KEEPS);
            keeps.written(KEEPS.saturating_sub(since.elapsed()));
        }
    }

    /// Off the screen now, whatever the view does.
    fn out(&mut self, phone: &Phone) {
        let Some(open) = self.open.take() else { return };
        let layer = open.layer.clone();
        self.put_away(open);
        phone.on_main("the view's layer closed", move |env, activity| {
            touches_at_once(env, activity, false)?;
            let layer = layer.lock().unwrap_or_else(PoisonError::into_inner).take();
            layer.map_or(Ok(()), |layer| layer.close(env))
        });
    }

    /// Has the view end, with a moment for its things, and say nothing more.
    fn put_away(&mut self, open: Open) {
        *open.ear.hears() = Hears::Never;
        open.ear.writes.close();
        open.view.close();
        let place = open.which.place.clone();
        self.leaving
            .push((place, Instant::now(), open.view.clone()));
    }

    /// Whether the touch is the view's; if so it hears of it (`App::touched`).
    pub fn touched(&mut self, touch: &Touch) -> bool {
        let Some(open) = self.open.as_mut().filter(|_| !self.due.out) else {
            return false;
        };
        let Touch::Touch {
            phase,
            pointer,
            x,
            y,
            at,
            ..
        } = *touch
        else {
            return false;
        };
        let (x, y) = (f64::from(x), f64::from(y));
        let at_its = (
            x - f64::from(open.place.left),
            y - f64::from(open.place.top),
        );
        let deed = match phase {
            Phase::Down | Phase::PointerDown if open.place.has(x, y) => {
                open.down.insert(pointer);
                open.ear.writes.touched(open.down.len() == 1, at_its);
                sounds::touched(at);
                Deed::Down(Button::Main)
            }
            Phase::Down => return false,
            Phase::Move if open.down.contains(&pointer) => {
                let far = press::STAYS * open.setting.scale;
                open.ear.writes.moved(at_its, far);
                Deed::Move
            }
            Phase::Up | Phase::PointerUp if open.down.remove(&pointer) => {
                open.ear.writes.lifted();
                Deed::Up(Button::Main)
            }
            Phase::Cancel => {
                open.lift();
                return true;
            }
            // A finger that came down beside it.
            _ => return true,
        };
        open.ear.finger(at);
        open.tell(pointer, deed, x, y);
        true
    }
}

impl Open {
    /// It is opened: from now on it is seen, has the display's signals, and is heard.
    fn enter(mut self, late: Arc<AtomicBool>) -> Result<Open, String> {
        let ticks = Ticks::start(late).ok_or("Android gives no signals of the display.")?;
        let _ = ticks.view.set(Arc::downgrade(&self.view));
        let _ = self.ear.ticks.set(ticks);
        // It comes to the screen, and does not come back to it.
        self.setting.shown = true;
        self.ear.opened();
        Ok(self)
    }

    /// The screen it is to be on, if that is another now.
    fn changes(&mut self, (place, size): (Place, Size), device: &Device) {
        let mut setting = setting(&place, &size, device, 0);
        setting.shown = false;
        if place != self.place || !alike(&setting, &self.setting) {
            (self.place, self.size) = (place, size);
            self.setting = setting;
            self.view.change(setting);
        }
    }

    /// The keyboard may have come or gone: the view is told how much of it that covers.
    fn hears_of(&mut self, device: &Device) {
        let now = setting(&self.place, &self.size, device, self.ear.writes.covers());
        if self.setting.shown && !alike(&now, &self.setting) {
            self.setting = now;
            self.view.change(self.setting);
        }
    }

    fn tell(&self, pointer: i32, deed: Deed, x: f64, y: f64) {
        self.view.take(Input::Pointer(Pointer {
            id: pointer.unsigned_abs(),
            tool: Tool::Finger,
            deed,
            x: x - f64::from(self.place.left),
            y: y - f64::from(self.place.top),
        }));
    }

    /// Nothing more comes of the fingers that are down.
    fn lift(&mut self) {
        self.ear.writes.lifted();
        for pointer in mem::take(&mut self.down) {
            self.tell(pointer, Deed::Gone, 0.0, 0.0);
        }
    }
}

fn nanos(time: Duration) -> u64 {
    u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)
}

/// Has `flag` be so and the app act again, soon.
fn soon(flag: Arc<AtomicBool>, so: bool) {
    let _ = thread::Builder::new().name("again".into()).spawn(move || {
        thread::sleep(SOON);
        flag.store(so, Ordering::Release);
        changed();
    });
}

/// Whether a view shown with the one is shown as with the other.
fn alike(one: &Setting, other: &Setting) -> bool {
    let of = |it: &Setting| {
        let edges = &it.covered;
        let edges = [edges.top, edges.right, edges.bottom, edges.left];
        let is = (it.focused, it.dark, it.calm);
        (it.width, it.height, it.scale, edges, is)
    };
    of(one) == of(other)
}

/// What the view is told of its screen, a `keyboard` covering so many pixels of the window.
fn setting(place: &Place, size: &Size, device: &Device, keyboard: u32) -> Setting {
    let [left, top, right, bottom] = covered(place, size, device, keyboard);
    Setting {
        width: place.width,
        height: place.height,
        scale: size.scale,
        covered: Edges {
            left,
            top,
            right,
            bottom,
        },
        shown: true,
        // While it is there, what is typed goes to the view.
        focused: keyboard > 0,
        dark: device.dark,
        calm: device.still,
    }
}
