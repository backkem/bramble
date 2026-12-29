//! The apps of the phone's own: views that were added, each from a file, one at a time shown by `stage` while the box
//! runs on beside it. And the box's workbench, whose file is added like theirs: what is on the
//! screen of that one is a view this build holds, a terminal, which finds it at the box's port.
//!
//! They are this phone's and not the mesh's, which knows nothing of them. **An app of the mesh that draws** is shown the
//! same way (decision 0125): `home` has its view here and says which version, and it is one of these while it is
//! on the screen. It has its card among the mesh's, and why it did not open is said there.
//!
//! What one costs beside the box is said in the box's lines: the process's memory before, with it, and after, how long
//! it took to start, and from "Open" to its first picture; and once it is left, what its pictures came to.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use home::View;
use home::bench::{Bench, Files};
use oxidroid_xilem::{Device, Input, Phone, Size, changed};
use screens::{From, MeshApp, Own, Place, Spot, WORKBENCH};
use stage::count::Count;
use stage::terminal::{Program, Said as Told};
use stage::{COMES, Kept, Said, Stage, VIEWS};

use crate::phone::{home, node};
use crate::{added, making, permission, phone, place};

/// Those that were added.
static ADDED: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
/// The one that is being added.
static COMING: Mutex<Option<Coming>> = Mutex::new(None);
/// The workbench, or that there is none.
static BENCH: Mutex<Option<Bench>> = Mutex::new(None);

/// The view of an app of the mesh that was opened last.
static OF_MESH: Mutex<Option<OfMesh>> = Mutex::new(None);
/// One that is here to be opened, until the app's thread sees it.
static CAME: Mutex<Option<OfMesh>> = Mutex::new(None);

/// Does this with the workbench; nothing before the app's directory is known. Nothing else of this module is held then.
pub(crate) fn bench<T>(with: impl FnOnce(&mut Bench) -> T) -> Option<T> {
    let mut bench = BENCH.lock().unwrap_or_else(PoisonError::into_inner);
    bench.as_mut().map(with)
}

/// One that is being added.
pub(crate) struct Coming {
    /// Its file's.
    pub(crate) sha256: String,
    pub(crate) name: String,
    /// The one it is a later version of, by its id.
    pub(crate) instead: Option<String>,
}

/// The view of an app of the mesh.
struct OfMesh {
    /// What it keeps goes by this, whichever version of it is there.
    id: String,
    /// What people call the app.
    name: String,
    sha256: String,
}

fn of_mesh() -> MutexGuard<'static, Option<OfMesh>> {
    OF_MESH.lock().unwrap_or_else(PoisonError::into_inner)
}

fn added() -> MutexGuard<'static, Vec<Kept>> {
    ADDED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The views of the mesh's apps that lie here, for what is compiled of them.
fn lent() -> impl Iterator<Item = (String, PathBuf)> {
    let all = phone::home().map(|home| home.views()).unwrap_or_default();
    all.into_iter()
        .map(|view| (view.sha256.to_string(), view.file))
}

/// Those that were added lie in the app's directory `files`.
pub(crate) fn begins(files: &Path) {
    stage::lies(files.join("apps"), lent());
    let dir = files.to_owned();
    stage::weighs(move |takes| added::has_memory(&dir, takes));
    stage::asks(may_hear);
    let its = Bench::of_the_box(Files::at(files), false).clears(place::cache(files));
    *BENCH.lock().unwrap_or_else(PoisonError::into_inner) = Some(its);
    looks();
}

/// Looks again at which were added.
pub(crate) fn looks() {
    if let Some(shelf) = stage::shelf() {
        let all = shelf.all();
        *added() = all;
        changed();
    }
}

/// One is being added, or no longer.
pub(crate) fn coming(which: Option<Coming>) {
    *COMING.lock().unwrap_or_else(PoisonError::into_inner) = which;
    looks();
}

/// The view of an app of the mesh is here, in the version the mesh has now: it is opened by the app's thread. On any
/// other.
pub(crate) fn came(view: &View) {
    if let Some(shelf) = stage::shelf() {
        shelf.lends(lent());
    }
    let state = node().state(false, false, 0);
    let mut apps = state.apps.iter().flatten();
    let app = apps.find(|app| app.name == view.name);
    let its = OfMesh {
        id: view.place(),
        name: app.map_or_else(|| view.name.to_string(), MeshApp::called),
        sha256: view.sha256.to_string(),
    };
    *CAME.lock().unwrap_or_else(PoisonError::into_inner) = Some(its);
    changed();
}

/// What the views of the mesh's apps kept goes when the box is in none any more, and what was compiled of them.
pub(crate) fn forgets(out: bool) {
    static FORGOT: AtomicBool = AtomicBool::new(false);
    if out && !FORGOT.swap(out, Ordering::AcqRel) {
        stage::forgets_lent();
        if let Some(shelf) = stage::shelf() {
            shelf.lends([]);
        }
    }
    FORGOT.store(out, Ordering::Release);
}

/// Where the program is that the workbench's terminal is for, once the box answers there, and the box's key, which the workbench
/// answers nobody without (Bramble's decision 0127). The box tells the workbench apart from what else answers at its port by the
/// name it is asked for by.
fn program() -> Option<Program> {
    let (port, host, key) = home().ok()?.terminal()?;
    let key = Some(key);
    Some(Program { port, host, key })
}

/// What the one of this id is called, and the SHA-256 of its file.
pub(crate) fn has(id: &str) -> Option<(String, String)> {
    if id == WORKBENCH {
        let view = VIEWS.iter().find(|view| view.name == id)?;
        let card = bench(|bench| bench.card()).flatten()?;
        return Some((card.name.to_string(), view.sha256.to_owned()));
    }
    if let Some(its) = of_mesh().as_ref().filter(|its| its.id == id) {
        return Some((its.name.clone(), its.sha256.clone()));
    }
    let added = added();
    let added = added.iter().find(|kept| kept.id == id);
    added.map(|kept| (kept.name.clone(), kept.sha256.clone()))
}

/// What the one with this file is called, if there is one.
pub(crate) fn has_file(sha256: &str) -> Option<String> {
    let added = added();
    let added = added.iter().find(|kept| kept.sha256 == sha256);
    added.map(|kept| kept.name.clone())
}

/// The one of those that were added that is called so; the first, where there are more.
pub(crate) fn called(name: &str) -> Option<Kept> {
    added().iter().find(|kept| kept.name == name).cloned()
}

/// What there is to show of them.
struct Shows {
    /// The one that was opened last, by its id, of which the rest is.
    which: Option<Arc<str>>,
    /// Its line, while it is on the screen.
    says: Option<Arc<str>>,
    /// Why it is not, where that was not the owner's doing.
    why: Option<Arc<str>>,
    /// The microphone is open for it.
    hears: bool,
}

impl Shows {
    /// Nothing yet.
    const NONE: Shows = Shows {
        which: None,
        says: None,
        why: None,
        hears: false,
    };
}

static SHOWS: Mutex<Shows> = Mutex::new(Shows::NONE);

fn shows() -> MutexGuard<'static, Shows> {
    SHOWS.lock().unwrap_or_else(PoisonError::into_inner)
}

thread_local! {
    /// The app thread's, as the window is.
    static STAGE: RefCell<Option<Stage>> = const { RefCell::new(None) };
    /// There was a view, and it is not said yet that nothing is left of it.
    static WAS: Cell<bool> = const { Cell::new(false) };
}

/// When it was opened, until its first picture.
static OPENED: Mutex<Option<Instant>> = Mutex::new(None);

/// The pictures of the one that is open.
static COUNT: Mutex<Option<Count>> = Mutex::new(None);

fn count() -> MutexGuard<'static, Option<Count>> {
    COUNT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is said is of this one.
fn name() -> String {
    let last = shows().which.clone();
    let its = last.as_deref().and_then(has).map(|(name, _)| name);
    its.unwrap_or_else(|| "An app".to_owned())
}

fn stage<T>(with: impl FnOnce(&mut Stage) -> T) -> Option<T> {
    STAGE.with_borrow_mut(|stage| stage.as_mut().map(with))
}

/// The memory the process has, its own and that of files, in MB.
fn memories() -> (u64, u64) {
    // The second field and the third, in pages of 4 KiB: all that is in memory, and what of it is of files.
    let pages = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let mut pages = pages
        .split(' ')
        .skip(1)
        .map_while(|n| n.parse::<u64>().ok());
    let (all, files) = (pages.next().unwrap_or(0), pages.next().unwrap_or(0));
    let mb = |pages: u64| pages * 4096 / 1_000_000;
    (mb(all.saturating_sub(files)), mb(files))
}

/// The memory that is the process's own, in MB.
pub(crate) fn memory() -> u64 {
    memories().0
}

/// Says `what` of it among the box's lines, with the memory the process has.
fn tells(what: &str) {
    let (own, files) = memories();
    let name = name();
    node().tell(&format!(
        "{name}: {what}; memory {own} MB, {files} of files"
    ));
}

/// Says what its pictures came to, once.
fn counted() {
    let Some(count) = count().take() else { return };
    let gpu = match stage::ready() {
        Some(Ok(ready)) => ready.gpu.clone(),
        _ => String::new(),
    };
    for line in [gpu.as_str()].into_iter().chain(count.whole().lines()) {
        node().tell(&format!("{}: {line}", name()));
    }
}

/// What the view says, on any thread.
fn hear(said: Said) {
    if let Some(count) = &mut *count() {
        count.hears(Instant::now(), &said);
    }
    if let Said::On(began) = &said {
        tells(&format!(
            "started, made in {} ms, a device in {} more, all else in {} more",
            began.loaded.as_millis(),
            began.device.as_millis(),
            began.rest.as_millis()
        ));
    }
    if let Said::Drawn(..) = &said {
        let opened = OPENED.lock().unwrap_or_else(PoisonError::into_inner).take();
        let Some(opened) = opened else { return };
        tells(&format!(
            "on the screen {} ms after it was opened",
            opened.elapsed().as_millis()
        ));
        return;
    }
    if let Said::Opened(what) = &said {
        tells(what);
    }
    if let Said::Made(took, long) = &said {
        tells(&format!("compiled in {} ms to {long}", took.as_millis()));
    }
    if let Said::Sounded(took) = &said {
        tells(&format!(
            "{} ms from a finger to the sound",
            took.as_millis()
        ));
    }
    if shows().which.as_deref() == Some(WORKBENCH) && hears_bench(&said) {
        return;
    }
    let tried = name() == TRY_IT;
    let mut shows = shows();
    match said {
        Said::Hears(hears) => shows.hears = hears && shows.says.is_some(),
        Said::Sounded(took) if tried && shows.says.is_some() => {
            let line = format!("{} ms from your finger to the sound", took.as_millis());
            shows.says = Some(line.into());
        }
        Said::On(_) if shows.says.as_deref() == Some(COMES) => shows.says = Some("".into()),
        // One that is left may have had a word on its way.
        Said::Line(line) if shows.says.is_some() => shows.says = Some(line.into()),
        Said::Over(why) => {
            shows.says = None;
            shows.hears = false;
            let why = (!why.is_empty()).then_some(why);
            let which = shows.which.clone();
            let is = |its: &OfMesh| Some(&*its.id) == which.as_deref();
            let of_mesh = of_mesh().as_ref().is_some_and(is);
            // One of the mesh's has no card here to say that on.
            shows.why = why.clone().filter(|_| !of_mesh).map(Into::into);
            drop(shows);
            if of_mesh {
                node().unopened(why);
            }
            counted();
        }
        _ => {}
    }
}

/// What the workbench's terminal says, of itself or of the workbench: the line beside it. Whether it was that.
fn hears_bench(said: &Said) -> bool {
    if let Said::Program(Told::Told((making::ECHOES, words))) = said {
        making::types(words);
        return true;
    }
    let line = bench(|bench| {
        match said {
            Said::Line(line) => bench.hears_view(line),
            Said::Program(Told::Joins(why)) => bench.joins(Some(why)),
            Said::Program(Told::Joined) => bench.joins(None),
            Said::Program(Told::Told((number, words))) => bench.tells(*number, words),
            Said::Program(Told::Hears(goes)) => bench.hears(goes),
            Said::Program(Told::Follow(_)) => {}
            _ => return None,
        }
        Some(bench.says())
    });
    let Some(line) = line.flatten() else {
        return false;
    };
    if let Said::Program(Told::Follow(address)) = said {
        follows(address.clone());
    }
    let mut shows = shows();
    if shows.says.is_some() {
        shows.says = Some(line);
    }
    true
}

/// A link that was touched at the workbench, in the phone's browser.
fn follows(address: String) {
    if let Some(phone) = phone_there() {
        phone.on_main("a link", move |env, activity| {
            phone::follows(env, activity, &address);
            Ok(())
        });
    }
}

/// The workbench's card, once what the box says of it was taken; why one that was added is not to be had is told.
fn stands_bench() -> Option<Own> {
    let shown = node().shown();
    making::sees(&shown);
    let ((_, wrong), mut card) = bench(|bench| (bench.hears_of(&shown), bench.card()))?;
    if let (Some(card), Some(took)) = (
        card.as_mut().filter(|card| !card.about.is_empty()),
        making::took(),
    ) {
        card.about = format!("{}. {took}", card.about).into();
    }
    if let Some(wrong) = wrong {
        node().tell(&wrong);
        if let Some(phone) = phone_there() {
            phone.on_main("the workbench", move |env, activity| {
                added::says(env, activity, "Not added", &wrong)
            });
        }
    }
    card
}

/// They, for the screens: the workbench, the one that is being added, those that were, and an app of the mesh while it is on
/// the screen.
pub(crate) fn stands() -> Vec<Own> {
    let works = stands_bench();
    let shows = shows();
    let works = works.map(|own| Own {
        shows: (shows.which.as_deref() == Some(WORKBENCH))
            .then(|| shows.says.clone())
            .flatten(),
        hears: shows.hears && shows.which.as_deref() == Some(WORKBENCH),
        unopened: own.unopened.or_else(|| {
            let last = shows.which.as_deref() == Some(WORKBENCH);
            shows.why.clone().filter(|_| last)
        }),
        ..own
    });
    let own = |id: &str, name: &str, from, mark: &str| {
        let last = shows.which.as_deref() == Some(id);
        Own {
            id: id.into(),
            name: name.into(),
            about: "".into(),
            from,
            mark: mark.into(),
            shows: shows.says.clone().filter(|_| last),
            unopened: shows.why.clone().filter(|_| last),
            parts: None,
            hears: shows.hears && last,
            goes: "".into(),
            place: Place::Inside,
        }
    };
    let coming = COMING.lock().unwrap_or_else(PoisonError::into_inner);
    let new = coming.iter().filter(|new| new.instead.is_none());
    let new = new.map(|new| own("coming", &new.name, From::Coming, &new.sha256));
    let later = coming.as_ref().and_then(|new| new.instead.as_deref());
    let added = added();
    let added = added.iter().map(|kept| {
        let from = if later == Some(kept.id.as_str()) {
            From::Coming
        } else {
            From::File
        };
        own(&kept.id, &kept.name, from, &kept.mark)
    });
    let of_mesh = of_mesh();
    let of_mesh = of_mesh.iter();
    let of_mesh = of_mesh.map(|its| own(&its.id, &its.name, From::Mesh, &its.sha256));
    let of_mesh = of_mesh.filter(|own| own.shows.is_some());
    let all = works.into_iter().chain(new).chain(added);
    all.chain(of_mesh).collect()
}

/// The device is so. The first word to an app that begins, which has nothing on its screen yet.
pub(crate) fn device(device: &Device) {
    if stage(|stage| stage.device(device)).is_none() {
        *shows() = Shows::NONE;
        STAGE.set(Some(Stage::new(device, hear)));
    }
}

pub(crate) fn window(window: Option<Size>) {
    if window.is_none()
        && let Some(count) = &mut *count()
    {
        count.pause();
    }
    stage(|stage| stage.window(window));
}

pub(crate) fn touched(touch: &Input) -> bool {
    stage(|stage| stage.touched(touch)).unwrap_or_default()
}

/// The one of this id on the screen.
pub(crate) fn enter(id: &str) {
    let Some((_, sha256)) = has(id) else {
        return;
    };
    if shows().says.is_some() {
        return;
    }
    let works = id == WORKBENCH;
    let says = if works {
        match bench(|bench| bench.opens().map(|()| bench.says())) {
            Some(Ok(says)) => says,
            // Its card says why.
            _ => return,
        }
    } else {
        "".into()
    };
    let now = Instant::now();
    *OPENED.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
    *count() = Some(Count::new(now));
    *shows() = Shows {
        which: Some(id.into()),
        says: Some(says),
        ..Shows::NONE
    };
    tells("opened");
    WAS.set(true);
    stage(|stage| match works {
        true => stage.enter_at(id, &sha256, Arc::new(program)),
        false => stage.enter(id, &sha256),
    });
    changed();
}

/// Off the screen.
pub(crate) fn leave() {
    {
        let mut shows = shows();
        shows.says = None;
        shows.hears = false;
    }
    counted();
    changed();
}

pub(crate) fn back() {
    stage(|stage| stage.back());
}

/// The microphone that is open for it closes.
pub(crate) fn deaf() {
    stage(|stage| stage.deaf());
}

/// The app that is there to hear how soon a finger sounds: beside this one the figure stands.
const TRY_IT: &str = "Try it";

/// The window that is there now, by which Android is asked.
static PHONE: Mutex<Option<Phone>> = Mutex::new(None);

pub(crate) fn phone_there() -> Option<Phone> {
    *PHONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether an app may hear the person: Android asks them, if they were not asked. On a thread that may wait for it.
fn may_hear() -> bool {
    const PERMISSION: &str = "android.permission.RECORD_AUDIO";
    const HERE: Duration = Duration::from_secs(5);
    let Some(phone) = phone_there() else {
        return false;
    };
    let (tell, there) = sync_channel(1);
    phone.on_main("the window to ask in", move |env, activity| {
        let _ = tell.try_send(jrt::Global::new(env, activity)?);
        Ok(())
    });
    let Ok(activity) = there.recv_timeout(HERE) else {
        return false;
    };
    let works = shows().which.as_deref() == Some(WORKBENCH);
    let goes = works.then(|| bench(|bench| bench.asks_to_hear())).flatten();
    let asked = || node().tell("the microphone is asked for");
    let may = jrt::attach("hear", |env| {
        if let Some(goes) = goes.flatten()
            && !told_where(env, &activity, &goes)?
        {
            return Ok(false);
        }
        permission::ask(env, &activity, PERMISSION, &asked)
    });
    match may {
        Ok(Ok(true)) => true,
        Ok(Ok(false)) => {
            node().tell("the microphone is not allowed");
            false
        }
        other => {
            node().tell(&format!("the microphone could not be asked for: {other:?}"));
            false
        }
    }
}

/// Where the words go that are said to the workbench, told before the first of them. Whether its person goes on.
fn told_where(
    env: &mut jrt::Env<'_>,
    activity: &framework::android::app::Activity,
    goes: &str,
) -> Result<bool, String> {
    let its = jrt::Global::new(env, activity).map_err(|e| e.describe(env))?;
    let title = format!("Speak to {}?", name());
    node().tell("where the words go is told, before the microphone is asked for");
    let yes = added::agrees(env, its, &title, goes);
    if yes {
        bench(|bench| bench.told(goes));
    }
    Ok(yes)
}

/// Does what is due. The screens leave room for the one that is open at this `spot`.
pub(crate) fn act(phone: &Phone, spot: Option<Spot>) {
    *PHONE.lock().unwrap_or_else(PoisonError::into_inner) = Some(*phone);
    let came = CAME.lock().unwrap_or_else(PoisonError::into_inner).take();
    // Another may have been opened while this one was fetched: that one stays.
    if let Some(came) = came.filter(|_| shows().says.is_none()) {
        let id = came.id.clone();
        *of_mesh() = Some(came);
        enter(&id);
    }
    let on = shows().says.is_some();
    let rests = stage(|stage| {
        if !on && stage.shows() {
            stage.leave();
        }
        stage.at(spot.map(|spot| stage::Spot {
            x: spot.x,
            y: spot.y,
            width: spot.width,
            height: spot.height,
        }));
        stage.act(phone);
        stage.rests()
    });
    if rests.unwrap_or_default() && WAS.take() {
        tells("gone");
    }
}
