//! The program around the view: the app's screens, and where among them the view is.

use std::collections::VecDeque;
use std::fs::File;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bramble_window::{
    Ask, Deed, Front, Glass, Held, NoView, Part, Place as At, Press, Report, Said, Scroll, Spot,
    Start, Tool, about, begins,
};
use home::bench::Files;
use home::views::PLACE;
use home::{Home, Opens, View};
use look::tree::parts;
use masonry::accesskit::{Action, NodeId};
use masonry::core::TextEvent;
use oxidroid_xilem::raster::Way;
use oxidroid_xilem::{App, Device, Fonts, Insets, Letters, Size, Touch, Ui, Wants};
use screens::{
    Adds, Comes, From, Instead, Invites, Key, MeshApp, Own, Place, Screens, Spot as Room, Standing,
    State, WORKBENCH, Wish,
};

use crate::bench::{Bench, Named};
use crate::hands::{Choice, Hands, Pick};
use crate::input::{Mouse, key};
use crate::shelf::{Shelf, hash, number};
use crate::starting::Starting;
use crate::told::{NAME, Told, keeps, keeps_on, never_said};

/// So often at the most the box's news are shown.
const OFTEN: Duration = Duration::from_millis(100);
/// It is said for so long how the whole screen is left.
const SAID: Duration = Duration::from_secs(3);
/// What a view says of itself until it has started.
const COMES: &str = "Being made ready";
/// The code that is shown while none is made: no way into anything.
const CODE: &str = "THIS-IS-NO-CODE-AS-YET-IT-LETS-NOBODY-INTO-ANY-MESH-0000000000";

/// What there is to say of going on without a window: where nothing is by the clock, how one has the window again.
const STAYS: &str = if cfg!(windows) {
    "Stay up when this window is closed"
} else {
    "Stay up when this window is closed. Start Bramble again to see it"
};

/// An app whose file lies beside the program, or was named at its start.
struct Beside {
    /// By what it is known here, and what it keeps goes by.
    id: Arc<str>,
    name: Arc<str>,
    mark: Arc<str>,
    file: PathBuf,
    /// It is no view: it runs on the boxes of the mesh, which can have it by this name.
    of_mesh: Option<String>,
}

/// What the cards of this computer's own follow of the mesh: whether an app can be put there with the key that is here,
/// which it has, and which are on their way.
#[derive(Default, PartialEq, Eq)]
struct Mesh {
    adds: bool,
    has: Vec<Arc<str>>,
    comes: Vec<Arc<str>>,
}

/// One that is to be added and may take the place of another.
enum Coming {
    /// An app that has the name of another.
    App {
        name: String,
        bytes: Vec<u8>,
        /// The place of that other.
        there: String,
    },
    /// One for the boxes of the mesh, which has one of that name.
    OfMesh(String, Vec<u8>),
    /// A workbench, by its name and its file.
    Bench(Arc<str>, PathBuf),
    /// A development environment for it, by what is asked about it and its file.
    Devenv(Comes, PathBuf),
}

/// An app of a computer's own that is not on the screen.
fn card(id: Arc<str>, name: Arc<str>, from: From, mark: Arc<str>) -> Own {
    Own {
        id,
        name,
        about: "".into(),
        from,
        mark,
        shows: None,
        unopened: None,
        parts: None,
        hears: false,
        goes: "".into(),
        place: Place::Inside,
    }
}

pub(crate) struct Desk {
    ui: Ui<Screens>,
    device: Device,
    scale: f64,
    /// The clock of all that moves.
    since: Instant,
    /// The box; none where the mesh is made up.
    home: Option<Arc<Home>>,
    /// The app's own directory.
    dir: PathBuf,
    /// Its directory is this program's alone while this is had.
    _alone: Option<File>,
    hands: Hands,
    /// There is another state of the box's to show, and when the last was.
    news: Arc<AtomicBool>,
    told: Option<Instant>,
    /// What came of copying the key that is here.
    copied: Option<Key>,
    /// Why the file that was to be an app last is none.
    wrong: Option<Arc<str>>,
    /// Whether a name was written when that was looked at last.
    named: bool,
    /// What the screens show; `state.own` and what is of this program is had here alone.
    state: State,
    starting: Option<Starting>,
    /// The apps that were added.
    shelf: Shelf,
    /// Those that lie beside the program.
    beside: Vec<Beside>,
    mesh: Mesh,
    /// Those of a mesh that is made up.
    made: Vec<Own>,
    /// The view of an app of the mesh that is on the screen, and its card, which nobody sees; and one that is to be there,
    /// as soon as it is here.
    of_mesh: Option<(Own, PathBuf)>,
    fetched: Arc<Mutex<Option<View>>>,
    /// What the views of the mesh's apps kept is gone since the box is in none.
    forgot: bool,
    /// The workbench, where there can be one; and what came of a copy of one that was added.
    bench: Option<Bench>,
    copied_bench: Arc<Mutex<Option<Result<PathBuf, String>>>>,
    wakes: Arc<dyn Fn() + Send + Sync>,
    /// Those about which the owner is asked, the first of them now.
    coming: VecDeque<Coming>,
    /// The one that was opened last, while it is.
    open: Option<Arc<str>>,
    asks: Vec<Ask>,
    mouse: Mouse,
    /// A frame is wanted.
    wants: bool,
    /// Since when an app is on the whole screen, while that is said there.
    says: Option<Instant>,
}

/// How many seconds the clock on the wall is ahead of UTC; elsewhere than on Windows times are UTC's as yet.
fn east() -> i64 {
    #[cfg(windows)]
    return crate::windows::east();
    #[cfg(not(windows))]
    0
}

fn fail(error: impl std::fmt::Display) -> String {
    format!("the interface: {error}")
}

impl Desk {
    /// What was told, and what it starts with.
    pub(crate) fn new(told: &Told, start: &Start) -> Result<Self, String> {
        let device = Device {
            insets: Insets::default(),
            dark: false,
            letters: Letters::DRAWN,
            still: false,
        };
        let way = |_: &Screens, _: Duration| Way {
            threads: 4,
            changed_only: true,
        };
        let news = Arc::new(AtomicBool::new(false));
        let (home, alone) = match told.made_up {
            true => (None, None),
            false => {
                let (news, wakes) = (Arc::clone(&news), Arc::clone(&start.wakes));
                // Many things may change before one is shown: it is woken once.
                let changed = move || {
                    if !news.swap(true, Ordering::SeqCst) {
                        wakes();
                    }
                };
                let (home, alone) = told.home(Arc::new(changed))?;
                (Some(home), Some(alone))
            }
        };
        let files = Files::at(&told.dir);
        let bench = match (&told.workbench, &home) {
            (Some(Named::Behind(dir)), _) => Some(Bench::behind(files, dir, told.terminal())),
            (named, Some(home)) => {
                let named = named.is_some();
                Some(Bench::of(home, files, named, told.terminal()))
            }
            (_, None) => None,
        };
        let mut state = match &home {
            None => screens::made_up::computer(),
            Some(home) => home.state(keeps(&told.dir), false, 0),
        };
        let own =
            Some(&*told.dir).filter(|dir| bramble_window::directory(NAME).as_deref() != Some(dir));
        let starting = match start.seen {
            true => Starting::real(own),
            false => Some(Starting::made_up()),
        };
        state.stays = Some(STAYS);
        state.starts = starting.as_ref().map(Starting::is_on);
        // One with no box is beside another that has one: they do not share it.
        let shelf = match told.made_up {
            true => told.dir.join("made-up"),
            false => told.dir.join("apps"),
        };
        let mut app = Screens::begin(&[], &device);
        app.take(Arc::new(state.clone()));
        let ui = Ui::new(app, device, (1, 1), 1.0, Fonts::System, way).map_err(fail)?;
        let mut desk = Self {
            ui,
            device,
            scale: 1.0,
            since: Instant::now(),
            home,
            dir: told.dir.clone(),
            _alone: alone,
            hands: Hands::new(start.seen, Arc::clone(&start.wakes), &told.bench_at()),
            news,
            told: None,
            copied: None,
            wrong: None,
            named: false,
            starting,
            shelf: Shelf::at(shelf),
            beside: Vec::new(),
            mesh: Mesh::default(),
            made: std::mem::take(&mut state.own),
            of_mesh: None,
            fetched: Arc::default(),
            forgot: false,
            bench,
            copied_bench: Arc::default(),
            wakes: Arc::clone(&start.wakes),
            coming: VecDeque::new(),
            state,
            open: None,
            asks: Vec::new(),
            mouse: Mouse::default(),
            wants: true,
            says: None,
        };
        for file in &told.files {
            desk.lies(Path::new(file))?;
        }
        desk.lays();
        if let Some(home) = &desk.home {
            home.start();
        }
        Ok(desk)
    }

    fn now(&self) -> Duration {
        self.since.elapsed()
    }

    /// After anything that was done to the interface: what it wants, and what was wished there.
    fn after(&mut self, wants: Wants) {
        self.wants |= wants.frame;
        let asked = self.ui.take_asked();
        let cursor = asked.cursor.map(|cursor| Ask::Cursor(cursor.name()));
        self.asks.extend(cursor);
        self.asks.extend(asked.copy.map(Ask::Copy));
        match (asked.writes, asked.writes_at) {
            (Some(false), _) => self.asks.push(Ask::Writes(None)),
            (_, Some(at)) => {
                let at = [at.x0, at.y0, at.width(), at.height()].map(|length| length * self.scale);
                self.asks.push(Ask::Writes(Some(at)));
            }
            _ => {}
        }
        for wish in self.ui.take(Screens::wishes) {
            self.does(wish);
        }
        // Who asked to give it a name writes at once.
        let names = self.ui.app().names();
        if names && !std::mem::replace(&mut self.named, names) {
            let line = parts(&mut self.ui)
                .into_iter()
                .find(|part| part.text.is_some());
            if let Some(line) = line {
                let wants = self.ui.access(line.node, Action::Focus);
                self.after(wants);
            }
        }
        self.named = names;
    }

    /// Takes what the box says now, if it may be another than it was.
    fn hears(&mut self) {
        let Some(home) = self.home.clone() else {
            return;
        };
        let soon = self.told.is_some_and(|told| told.elapsed() < OFTEN);
        if soon || !self.news.swap(false, Ordering::SeqCst) {
            return;
        }
        self.told = Some(Instant::now());
        self.hears_of_bench(&home);
        self.forgets(&home);
        let mut state = home.state(self.state.keeps, false, east());
        state.own = std::mem::take(&mut self.state.own);
        state.comes = self.state.comes.take();
        (state.stays, state.starts) = (self.state.stays, self.state.starts);
        state.unopened = state.unopened.or_else(|| self.wrong.clone());
        // What was said of a mesh's key is not said of the next one's.
        if !matches!(state.mesh, Standing::In(_)) {
            self.copied = None;
        }
        if let (Key::Kept, Some(copied)) = (&state.key, &self.copied) {
            state.key = copied.clone();
        }
        let other = state != self.state;
        self.state = state;
        let has = self.state.apps.iter().flatten();
        let mesh = Mesh {
            adds: self.state.key.is_here(),
            has: has.map(|app| app.name.clone()).collect(),
            comes: home.node().shown().adding,
        };
        if mesh != self.mesh {
            self.mesh = mesh;
            self.lays();
        } else if other {
            self.shows();
        }
    }

    /// Takes what the box says of its workbench now.
    fn hears_of_bench(&mut self, home: &Home) {
        let Some(bench) = &mut self.bench else { return };
        let (news, wrong) = bench.hears_of(&home.node().shown());
        if let Some(wrong) = wrong {
            self.wrong = Some(wrong.into());
        }
        if news {
            self.lays();
        }
    }

    /// Works at the workbench in this file from now on, or at none.
    fn works_at(&mut self, file: Option<PathBuf>) -> Result<(), String> {
        self.turns(|bench, home| bench.works_at(home, file))
    }

    /// Does this to the workbench, and shows what it is like then.
    fn turns(
        &mut self,
        turns: impl FnOnce(&mut Bench, &Arc<Home>) -> Result<(), String>,
    ) -> Result<(), String> {
        let home = self.home.clone().ok_or("No box runs here")?;
        let bench = self.bench.as_mut().ok_or("No box runs here")?;
        let turned = turns(bench, &home);
        self.asks_box();
        // Where that is so already, the box does not say it again.
        self.lays();
        turned
    }

    /// Copies the workbench in this file, and has the box work at it as soon as it is here.
    fn brings(&mut self, file: PathBuf) {
        let Some(bench) = &mut self.bench else { return };
        let (files, copied) = (bench.files().clone(), Arc::clone(&self.copied_bench));
        let wakes = Arc::clone(&self.wakes);
        bench.comes(true);
        self.lays();
        std::thread::spawn(move || {
            let is = files.copies(&file);
            let is = is.map_err(|error| format!("The workbench was not added: {error}"));
            *copied.lock().unwrap_or_else(PoisonError::into_inner) = Some(is);
            wakes();
        });
    }

    /// That copy is there, or is not to be had.
    fn brought(&mut self) {
        let copied = self.copied_bench.lock();
        let Some(copied) = copied.unwrap_or_else(PoisonError::into_inner).take() else {
            return;
        };
        match copied.and_then(|file| self.works_at(Some(file))) {
            Ok(()) => {}
            Err(why) => {
                if let Some(bench) = &mut self.bench {
                    bench.comes(false);
                }
                self.asks_box();
                self.is_wrong(why);
            }
        }
    }

    /// The box has news, whether it said so or not.
    fn asks_box(&mut self) {
        self.news.store(true, Ordering::SeqCst);
        self.told = None;
        self.hears();
    }

    /// The screens show the state as it is now.
    fn shows(&mut self) {
        let state = Arc::new(self.state.clone());
        let wants = self.ui.change(|app| app.take(state));
        self.after(wants);
    }

    fn own(&mut self, id: &str) -> Option<&mut Own> {
        self.state.own.iter_mut().find(|own| *own.id == *id)
    }

    /// The app that is on the screen.
    fn shown(&self) -> Option<&Own> {
        self.state.own.iter().find(|own| own.shows.is_some())
    }

    /// Does what was wished.
    fn does(&mut self, wish: Wish) {
        if self.wrong.take().is_some() {
            self.state.unopened = None;
        }
        if let Some(home) = self.home.clone() {
            match self.has_done(&home, wish) {
                Some(wish) => self.does_alone(wish),
                None => self.asks_box(),
            }
        } else {
            self.does_alone(wish);
        }
    }

    /// What is the box's to do; it gives back what is not.
    fn has_done(&mut self, home: &Arc<Home>, wish: Wish) -> Option<Wish> {
        match wish {
            Wish::Start => home.start(),
            Wish::NewMesh => home.begins_mesh(),
            Wish::Leave => home.leaves(),
            Wish::LeaveMesh => home.leaves_mesh(),
            Wish::Invite => home.invites(None),
            Wish::EndInvite => home.node().ends_invite(),
            Wish::Admit(yes) => home.node().admits(yes),
            Wish::OpenKey => self.hands.picks(Pick::Key),
            Wish::SaveKey => self.hands.picks(Pick::KeyCopy),
            // What may be a name is all that can be written there.
            Wish::Name(name) => {
                if let Err(why) = home.renames(&name) {
                    home.node().tell(&why);
                }
            }
            Wish::Open(name) => {
                let (fetched, wakes) = (Arc::clone(&self.fetched), Arc::clone(&self.wakes));
                let browses = self.browses(home);
                let weighs = |bytes: &[u8]| about(bytes).map(drop).map_err(|no| no.to_string());
                home.opens(name, weighs, move |opens| match opens {
                    Opens::Page(page) => browses(page),
                    Opens::View(view) => {
                        *fetched.lock().unwrap_or_else(PoisonError::into_inner) = Some(view);
                        wakes();
                    }
                });
            }
            Wish::Browse(name) => home.browses(name, self.browses(home)),
            Wish::CopyCode => {
                if let Invites::Code(code) = &self.state.invites {
                    self.asks.push(Ask::Copy(code.to_string()));
                }
            }
            Wish::AddOffered(id) => {
                let file = self.file(&id).ok_or("Its file is not here.".to_owned());
                let added = file.and_then(|file| self.adds(&file));
                added.unwrap_or_else(|why| self.is_wrong(why));
            }
            Wish::RemoveDevenv(name) => home.removes_devenv(name),
            Wish::RemoveApp(name) => match home.removes_app(Arc::clone(&name)) {
                Ok(()) => self.asks.push(Ask::Forget(home::views::place(&name))),
                Err(why) => self.is_wrong(why),
            },
            wish => return Some(wish),
        }
        None
    }

    /// Shows a page in the browser.
    fn browses(&self, home: &Arc<Home>) -> impl FnOnce(String) + Send + 'static {
        let (hands, home) = (self.hands.clone(), Arc::clone(home));
        move |page| {
            if let Err(why) = hands.browses(page) {
                home.node().tell(&why);
            }
        }
    }

    /// The view of an app of the mesh is here that was to be opened.
    fn draws(&mut self) {
        let fetched = self.fetched.lock();
        let Some(view) = fetched.unwrap_or_else(PoisonError::into_inner).take() else {
            return;
        };
        let mut apps = self.state.apps.iter().flatten();
        let name = apps.find(|app| app.name == view.name);
        let name = name.map_or_else(|| view.name.to_string(), MeshApp::called);
        let id: Arc<str> = view.place().into();
        // Another version of the one that is there is opened in its place.
        self.gone(None);
        let card = card(id.clone(), name.into(), From::Mesh, view.sha256.clone());
        self.of_mesh = Some((card, view.file));
        self.lays();
        self.opens(&id);
    }

    /// What the views of the mesh's apps kept goes when the box is in none any more.
    fn forgets(&mut self, home: &Home) {
        let out = home.is_out();
        if out && !self.forgot {
            self.asks.push(Ask::ForgetAll(PLACE.to_owned()));
        }
        self.forgot = out;
    }

    /// The owner is told this among what the box says.
    fn tells(&self, what: &str) {
        if let Some(home) = &self.home {
            home.node().tell(what);
        }
    }

    /// The program goes on without its window from now on, or not.
    fn keeps_running(&mut self, on: bool) {
        // Of a made-up mesh nothing is kept.
        let kept = match self.home {
            Some(_) => keeps_on(&self.dir, on),
            None => Ok(()),
        };
        match kept {
            Ok(()) => self.state.keeps = on,
            Err(why) => self.tells(&format!("keep running: {why}")),
        }
    }

    fn starts_with(&mut self, on: bool) {
        let Some(starting) = &self.starting else {
            return;
        };
        let turned = starting.turns(on);
        self.state.starts = Some(starting.is_on());
        if let Err(why) = turned {
            self.tells(&format!("start with the computer: {why}"));
        }
    }

    /// A file was picked for this, or none was.
    fn picked(&mut self, what: Pick, file: Result<Option<PathBuf>, String>) {
        if what == Pick::App {
            match file {
                Ok(Some(file)) => self.dropped(&file),
                Ok(None) => {}
                Err(why) => self.is_wrong(why),
            }
            return;
        }
        let Some(home) = self.home.clone() else {
            return;
        };
        match (what, file) {
            (_, Ok(None)) => {}
            (_, Err(why)) => home.node().tell(&why),
            (Pick::Key, Ok(Some(file))) if matches!(self.state.mesh, Standing::In(_)) => {
                home.invites(Some(file));
            }
            (Pick::Key, Ok(Some(file))) => home.enters_by_key(file),
            (Pick::KeyCopy, Ok(Some(file))) => {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                let copied = home.saves_key(&file);
                let copied = copied.map(|()| (&*name).into()).map_err(Into::into);
                self.copied = Some(Key::Copied(copied));
            }
            (Pick::App, _) => {}
        }
        self.asks_box();
    }

    /// What is this program's to do. Of a mesh that is made up it is what the screens would show of it.
    fn does_alone(&mut self, wish: Wish) {
        let state = &mut self.state;
        match wish {
            Wish::OpenOwn(id) => return self.opens(&id),
            Wish::LeaveOwn | Wish::BackInOwn => return self.leaves(),
            Wish::PlaceOwn(place) => return self.places(place),
            Wish::DeafOwn => return self.asks.push(Ask::Deaf),
            Wish::RemoveOwn(id) => return self.removes(&id),
            Wish::RemoveWork => return self.removes_work(),
            Wish::Adds(adds) => return self.answered(adds),
            Wish::CopyId(id) => self.asks.push(Ask::Copy(id.to_string())),
            Wish::AddOwn => return self.hands.picks(Pick::App),
            Wish::KeepRunning(on) => self.keeps_running(on),
            Wish::StartWith(on) => self.starts_with(on),
            Wish::Invite => state.invites = Invites::Code(CODE.into()),
            Wish::CopyCode => self.asks.push(Ask::Copy(CODE.to_owned())),
            Wish::EndInvite | Wish::Admit(_) => state.invites = Invites::No,
            Wish::Enter => self.asks.push(Ask::Paste),
            Wish::NewMesh => state.mesh = screens::made_up::computer().mesh,
            Wish::LeaveMesh => state.mesh = Standing::Out,
            _ => return,
        }
        self.shows();
    }

    fn opens(&mut self, id: &Arc<str>) {
        if self.shown().is_some_and(|own| own.id == *id) {
            return;
        }
        // One of the mesh's is there only while it is on the screen.
        if let Some((own, _)) = self.of_mesh.take_if(|(own, _)| own.id != *id) {
            self.state.own.retain(|there| there.id != own.id);
        }
        let bench = self.bench.as_mut().filter(|_| **id == *WORKBENCH);
        let ask = if let Some(bench) = bench {
            let name = bench.card().map(|own| own.name.to_string());
            bench.opens().map(|(view, program)| Ask::Terminal {
                view,
                name: name.unwrap_or_default(),
                place: WORKBENCH.to_owned(),
                program,
            })
        } else {
            let name = self.own(id).map(|own| own.name.to_string());
            let file = self.file(id).zip(name);
            let ask = file.map(|(file, name)| Ask::Open {
                file,
                name,
                place: id.to_string(),
            });
            ask.ok_or_else(|| Arc::from("Its file is not here."))
        };
        let says = self.says_of(id, COMES);
        for own in &mut self.state.own {
            own.shows = None;
            own.hears = false;
            own.unopened = None;
            if own.id == *id {
                own.place = Place::Inside;
                match &ask {
                    Ok(_) => own.shows = Some(Arc::clone(&says)),
                    Err(why) => own.unopened = Some(Arc::clone(why)),
                }
            }
        }
        if let Ok(ask) = ask {
            self.open = Some(id.clone());
            self.asks.push(ask);
            // What goes on at a workbench is to go on without a window, unless its person has once said otherwise.
            if **id == *WORKBENCH && !self.state.keeps && never_said(&self.dir) {
                self.keeps_running(true);
            }
        }
        self.shows();
    }

    /// The line beside this one, which says so of itself.
    fn says_of(&self, id: &str, says: &str) -> Arc<str> {
        let bench = self.bench.as_ref().filter(|_| *id == *WORKBENCH);
        bench.map_or_else(|| says.into(), |bench| bench.says())
    }

    fn leaves(&mut self) {
        self.asks.push(Ask::Close);
        self.gone(None);
    }

    /// The app that was on the screen is not any more, and why.
    fn gone(&mut self, why: Option<Arc<str>>) {
        let Some(open) = self.open.take() else {
            return;
        };
        self.says = None;
        // One of the mesh's has no card of its own to say that on.
        if self.of_mesh.take().is_some() {
            self.lays();
            if let Some(why) = why {
                self.is_wrong(why.to_string());
            }
            return;
        }
        if let Some(own) = self.own(&open) {
            own.shows = None;
            own.hears = false;
            own.unopened = why;
            own.place = Place::Inside;
        }
        self.shows();
    }

    fn places(&mut self, place: Place) {
        let shown = self.state.own.iter_mut().find(|own| own.shows.is_some());
        let Some(own) = shown.filter(|own| own.place != place) else {
            return;
        };
        own.place = place;
        self.says = (place == Place::Whole).then(Instant::now);
        self.shows();
    }

    /// The app in this file is one of those that lie beside the program, in the place of one of the same file's name.
    fn lies(&mut self, path: &Path) -> Result<Arc<str>, String> {
        let (bytes, name, of_mesh) = read(path)?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        // No place is two apps'.
        let id: Arc<str> = match number(&stem) {
            Some(_) => format!("beside-{stem}").into(),
            None if *stem == *WORKBENCH || stem.starts_with(PLACE) => {
                format!("beside-{stem}").into()
            }
            None => (&*stem).into(),
        };
        self.beside.retain(|beside| beside.id != id);
        self.beside.push(Beside {
            id: id.clone(),
            name: name.into(),
            mark: hash(&bytes).into(),
            file: path.to_owned(),
            of_mesh,
        });
        Ok(id)
    }

    /// The file of the app of this id.
    fn file(&self, id: &str) -> Option<PathBuf> {
        let added = self.shelf.get(id);
        let added = added.map(|app| self.shelf.file(&app.sha256));
        let of_mesh = self.of_mesh.as_ref().filter(|(own, _)| *own.id == *id);
        let mut beside = self.beside.iter();
        added
            .or_else(|| Some(of_mesh?.1.clone()))
            .or_else(|| Some(beside.find(|beside| *beside.id == *id)?.file.clone()))
    }

    /// Has a card for each app of this computer's own, by their names: of one that lies beside the program and was added
    /// too, for the one that was added.
    fn lays(&mut self) {
        let added = self.shelf.all().into_iter();
        let mut all: Vec<Own> = added
            .map(|app| card(app.id.into(), app.name.into(), From::File, app.mark.into()))
            .collect();
        // One for the mesh is offered while the mesh has none of its name, to whoever can add it.
        let mesh = &self.mesh;
        let offered = |name: &str| {
            let there = |has: &Arc<str>| **has == *name;
            mesh.adds && !mesh.has.iter().any(there) && !mesh.comes.iter().any(there)
        };
        for beside in &self.beside {
            if let Some(of_mesh) = &beside.of_mesh {
                if offered(of_mesh) {
                    let (id, name) = (beside.id.clone(), beside.name.clone());
                    all.push(card(id, name, From::Offered, beside.mark.clone()));
                }
                continue;
            }
            if all.iter().all(|own| own.name != beside.name) {
                let (id, name) = (beside.id.clone(), beside.name.clone());
                all.push(card(id, name, From::Beside, beside.mark.clone()));
            }
        }
        for name in &mesh.comes {
            let id = format!("comes-{name}").into();
            all.push(card(id, name.clone(), From::Coming, "".into()));
        }
        all.extend(self.bench.as_ref().and_then(|bench| bench.card()));
        all.extend(self.of_mesh.iter().map(|(own, _)| own.clone()));
        for made in &self.made {
            all.retain(|own| own.id != made.id);
            all.push(made.clone());
        }
        all.sort_by_key(|own| (own.name.to_lowercase(), number(&own.id)));
        for was in std::mem::take(&mut self.state.own) {
            if let Some(own) = all.iter_mut().find(|own| own.id == was.id) {
                let is = own.clone();
                // How it is on the screen is not its card's to say.
                *own = Own {
                    shows: was.shows,
                    hears: was.hears,
                    place: was.place,
                    unopened: is.unopened.or(was.unopened),
                    ..is
                };
            }
        }
        self.state.own = all;
        // What has no card is not on the screen either.
        if self
            .open
            .clone()
            .is_some_and(|open| self.own(&open).is_none())
        {
            (self.open, self.says) = (None, None);
            self.asks.push(Ask::Close);
        }
        self.shows();
    }

    /// Adds the app in this file, or has the owner asked which it is to be.
    fn adds(&mut self, path: &Path) -> Result<(), String> {
        if let Some(new) = home::devenv::find(path)? {
            return self.adds_devenv(&new);
        }
        if let Ok(says) = home::workbench::read(path) {
            return self.adds_bench(&says.name, path);
        }
        let (bytes, name, of_mesh) = read(path)?;
        if let Some(name) = of_mesh {
            if self
                .state
                .apps
                .iter()
                .flatten()
                .any(|app| *app.name == *name)
            {
                self.coming.push_back(Coming::OfMesh(name, bytes));
                self.asks_which();
                return Ok(());
            }
            return self.puts_in_mesh(&name, bytes);
        }
        let mut there = self.shelf.all();
        there.retain(|app| app.name == name);
        there.sort_by_key(|app| number(&app.id));
        let is = hash(&bytes);
        if there.iter().any(|app| app.sha256 == is) {
            return Err(format!("{name} is here already"));
        }
        let Some(first) = there.into_iter().next() else {
            return self.puts(&name, &bytes, None);
        };
        self.coming.push_back(Coming::App {
            name,
            bytes,
            there: first.id,
        });
        self.asks_which();
        Ok(())
    }

    /// Has the owner asked about this development environment.
    fn adds_devenv(&mut self, new: &home::devenv::Installed) -> Result<(), String> {
        let home = self.home.as_ref();
        let home =
            home.ok_or("This is for a workbench, and no box runs here that could have one")?;
        let free = bramble_native_host::free::at(&self.dir);
        let comes = home.asks_devenv(new, free)?;
        self.coming
            .push_back(Coming::Devenv(comes, new.file.clone()));
        self.asks_which();
        Ok(())
    }

    fn adds_bench(&mut self, name: &str, path: &Path) -> Result<(), String> {
        let bench = self.bench.as_ref().filter(|_| self.home.is_some());
        let bench = bench.ok_or("This is a workbench, and no box runs here that could run it")?;
        if let Some(why) = bench.stays() {
            return Err(why.to_owned());
        }
        if !bench.is_there() {
            self.brings(path.to_owned());
            return Ok(());
        }
        self.coming
            .push_back(Coming::Bench(name.into(), path.to_owned()));
        self.asks_which();
        Ok(())
    }

    /// Has the mesh run it, in the place of one it has by this name.
    fn puts_in_mesh(&mut self, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        let home = self.home.clone();
        let home = home.ok_or("This app runs on the boxes of a mesh, and no box runs here")?;
        home.adds_app(name, bytes)?;
        self.asks_box();
        Ok(())
    }

    /// Adds it, in this place if it is a later version of what is there.
    fn puts(&mut self, name: &str, bytes: &[u8], instead: Option<&str>) -> Result<(), String> {
        let added = self.shelf.put(name, bytes, instead);
        let added = added.map_err(|error| format!("{name} was not added: {error}"))?;
        if instead != Some(&*added.id) {
            // The number may have been another's, long ago.
            self.asks.push(Ask::Forget(added.id.clone()));
        } else if self.open.as_deref() == instead {
            // The one before is at its end, and the later one is there to be opened.
            self.leaves();
        }
        self.tells(&format!("added {name}, sha256:{}", added.sha256));
        self.lays();
        Ok(())
    }

    /// Asks the owner about the first of those that come, unless they are asked.
    fn asks_which(&mut self) {
        if self.state.comes.is_none()
            && let Some(first) = self.coming.front()
        {
            self.state.comes = Some(match first {
                Coming::App { name, .. } => Comes {
                    name: (&**name).into(),
                    instead: Instead::Own,
                },
                Coming::OfMesh(name, _) => Comes {
                    name: (&**name).into(),
                    instead: Instead::OfMesh,
                },
                Coming::Bench(name, _) => Comes {
                    name: Arc::clone(name),
                    instead: Instead::Workbench,
                },
                Coming::Devenv(comes, _) => comes.clone(),
            });
            self.shows();
        }
    }

    /// The owner has said what becomes of the first of those that come.
    fn answered(&mut self, adds: Adds) {
        self.state.comes = None;
        self.shows();
        if let Some(coming) = self.coming.pop_front() {
            let put = match (adds, coming) {
                (Adds::Not, _) => Ok(()),
                (Adds::Instead, Coming::App { name, bytes, there }) => {
                    self.puts(&name, &bytes, Some(&there))
                }
                (Adds::Another, Coming::App { name, bytes, .. }) => self.puts(&name, &bytes, None),
                (_, Coming::OfMesh(name, bytes)) => self.puts_in_mesh(&name, bytes),
                (_, Coming::Bench(_, file)) => {
                    self.brings(file);
                    Ok(())
                }
                (_, Coming::Devenv(_, file)) => {
                    if let Some(home) = &self.home {
                        home.adds_devenv(file, false);
                    }
                    Ok(())
                }
            };
            if let Err(why) = put {
                self.is_wrong(why);
            }
        }
        self.asks_which();
    }

    /// Removes the workbench, and what was worked on there with it. The owner has been asked.
    fn removes_work(&mut self) {
        if let Err(why) = self.turns(|bench, home| bench.deletes_work(home)) {
            self.is_wrong(why);
        }
    }

    /// Takes away the app at this place, and what its view keeps.
    fn removes(&mut self, id: &Arc<str>) {
        if **id == *WORKBENCH {
            if let Err(why) = self.works_at(None) {
                self.is_wrong(why);
            }
            return;
        }
        self.made.retain(|own| own.id != *id);
        match self.shelf.remove(id) {
            Ok(()) => {
                let name = self.own(id).map(|own| own.name.to_string());
                self.lays();
                self.asks.push(Ask::Forget(id.to_string()));
                self.tells(&format!("removed {}", name.unwrap_or_default()));
            }
            Err(error) => self.is_wrong(format!("It was not removed: {error}")),
        }
    }

    /// Says this above the cards, until something is wished for.
    fn is_wrong(&mut self, why: String) {
        self.wrong = Some(why.into());
        self.state.unopened = self.wrong.clone();
        self.shows();
    }

    /// Lengths for the eye as pixels: what is beside each other stays so.
    fn spot(&self, room: Room) -> Spot {
        let at = |length: f64| (length * self.scale).round().max(0.0) as u32;
        let (x, y) = (at(room.x), at(room.y));
        Spot {
            x,
            y,
            width: at(room.x + room.width) - x,
            height: at(room.y + room.height) - y,
        }
    }
}

/// The app in this file, and what it is called: by itself, or else by its file. One that is no view runs on the boxes
/// of a mesh, which has it by the third.
pub(crate) fn read(path: &Path) -> Result<(Vec<u8>, String, Option<String>), String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let about = match about(&bytes) {
        Err(NoView::NotDrawing) if begins(&bytes).is_ok() => {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let of_mesh = home::adding::name_of(&name);
            let of_mesh = of_mesh.ok_or("Its file's name has no letter or digit to call it by")?;
            return Ok((bytes, name.into_owned(), Some(of_mesh)));
        }
        about => about.map_err(|error| error.to_string())?,
    };
    let name = about.name.unwrap_or_default();
    let name = name.lines().next().unwrap_or_default().trim();
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = if name.is_empty() { &*stem } else { name };
    Ok((bytes, name.to_owned(), None))
}

/// The first and the last rows of a part whose corners are `round`, each with how far the corner is from its side
/// there. `whole` is what becomes of the pixel on the corner's edge.
fn corners(spot: Spot, round: u32, whole: fn(f64) -> f64) -> impl Iterator<Item = (Spot, u32)> {
    let round = round.min(spot.width / 2).min(spot.height / 2);
    let cut = move |row: u32| {
        let (round, up) = (f64::from(round), f64::from(round - row) - 0.5);
        whole(round - (round * round - up * up).max(0.0).sqrt()) as u32
    };
    (0..round).flat_map(move |row| {
        let line = |y| Spot {
            y,
            height: 1,
            ..spot
        };
        let last = spot.y + spot.height - 1 - row;
        [(line(spot.y + row), cut(row)), (line(last), cut(row))]
    })
}

/// What lies beside a part with round corners. The pixels on their edge are the part's: what is drawn under them is dark.
fn beside(spot: Spot, round: u32) -> Vec<Spot> {
    let ends = |(line, cut): (Spot, u32)| {
        let end = |x| Spot {
            x,
            width: cut,
            ..line
        };
        [end(line.x), end(line.x + line.width - cut)]
    };
    let all = corners(spot, round, f64::floor).flat_map(ends);
    all.filter(|spot| spot.width > 0).collect()
}

/// A part with round corners.
fn within(spot: Spot, round: u32) -> Vec<Spot> {
    let line = |(line, cut): (Spot, u32)| Spot {
        x: line.x + cut,
        width: line.width - 2 * cut,
        ..line
    };
    let middle = Spot {
        y: spot.y + round,
        height: spot.height.saturating_sub(2 * round),
        ..spot
    };
    let all = corners(spot, round, f64::ceil).map(line).chain([middle]);
    all.filter(|spot| spot.width > 0 && spot.height > 0)
        .collect()
}

impl Front for Desk {
    fn sized(&mut self, width: u32, height: u32, scale: f64) {
        if self.scale != scale {
            self.scale = scale;
            let wants = self.ui.rescale(scale);
            self.after(wants);
        }
        // Its pixels are as many as they were where that fails, and the window says so by its look.
        if let Ok(wants) = self.ui.resize(width, height) {
            self.after(wants);
        }
        let wants = self.ui.laid(Some(Size {
            width,
            height,
            scale,
        }));
        self.after(wants);
        self.wants = true;
    }

    fn dark(&mut self, dark: bool) {
        self.device.dark = dark;
        let wants = self.ui.device(self.device);
        self.after(wants);
        self.wants = true;
    }

    fn focused(&mut self, on: bool) {
        let wants = self.ui.focus(on);
        self.after(wants);
    }

    fn point(&mut self, id: u32, tool: Tool, deed: Deed, (x, y): (f64, f64)) {
        let wants = match (tool, deed) {
            (Tool::Finger, _) if id > 1 => return,
            (Tool::Finger, deed) => {
                let touch = match deed {
                    Deed::Down(_) => Touch::Down(x, y),
                    Deed::Move => Touch::Move(x, y),
                    Deed::Up(_) => Touch::Up(x, y),
                    Deed::Gone => Touch::Cancel,
                };
                self.ui.touch(touch, self.now())
            }
            _ => self.ui.pointer(self.mouse.does(deed, (x, y), self.scale)),
        };
        self.after(wants);
    }

    fn scroll(&mut self, scroll: Scroll) {
        let wants = self.ui.pointer(self.mouse.scrolls(scroll, self.scale));
        self.after(wants);
    }

    fn key(&mut self, press: Press, place: &str, text: Option<&str>, held: Held) {
        if (place, press) == ("Escape", Press::Down) {
            let wants = self.ui.back();
            return self.after(wants);
        }
        if (place, press, held.control) == ("KeyV", Press::Down, true) {
            return self.asks.push(Ask::Paste);
        }
        let event = TextEvent::Keyboard(key(press, place, text, held));
        let (_, wants) = self.ui.text(event);
        self.after(wants);
    }

    fn write(&mut self, text: &str) -> bool {
        let event = TextEvent::Ime(masonry::core::Ime::Commit(text.to_owned()));
        let (taken, wants) = self.ui.text(event);
        self.after(wants);
        taken
    }

    fn compose(&mut self, text: &str) {
        let event = TextEvent::Ime(masonry::core::Ime::Preedit(text.to_owned(), None));
        let (_, wants) = self.ui.text(event);
        self.after(wants);
    }

    fn pasted(&mut self, text: String) {
        if matches!(self.state.mesh, Standing::In(_)) {
            let (_, wants) = self.ui.text(TextEvent::ClipboardPaste(text));
            return self.after(wants);
        }
        if let Some(home) = &self.home {
            home.enters(text);
            return self.asks_box();
        }
        self.state.mesh = match text.trim().is_empty() {
            true => Standing::Refused("There is no code on the clipboard.".into()),
            false => Standing::Refused("No box runs here that a code could let in.".into()),
        };
        self.shows();
    }

    fn dropped(&mut self, path: &Path) {
        (self.wrong, self.state.unopened) = (None, None);
        match self.adds(path) {
            Ok(()) => self.shows(),
            Err(why) => self.is_wrong(why),
        }
    }

    fn open(&mut self, path: &Path) -> Result<(), String> {
        let id = self.lies(path)?;
        self.lays();
        if self.own(&id).is_none() {
            return Err("an app of that name was added, and is shown instead".to_owned());
        }
        self.opens(&id);
        Ok(())
    }

    fn view(&mut self, report: &Report) {
        let Some(open) = self.open.clone() else {
            return;
        };
        if let Some(over) = &report.over {
            let why = (!over.sentence.is_empty()).then(|| (&*over.sentence).into());
            return self.gone(why);
        }
        if let Some(bench) = self.bench.as_mut().filter(|_| *open == *WORKBENCH) {
            bench.hears_view(&report.says);
        }
        let says = if report.on { &*report.says } else { COMES };
        let says = self.says_of(&open, says);
        if let Some(own) = self.own(&open)
            && (own.shows.as_ref(), own.hears) != (Some(&says), report.hears)
        {
            (own.shows, own.hears) = (Some(says), report.hears);
            self.shows();
        }
    }

    fn said(&mut self, said: &Said) {
        let Some(bench) = &mut self.bench else { return };
        let address = bench.hears(said);
        let goes = bench.card().map(|card| card.goes);
        if let Some(address) = address
            && let Err(why) = self.hands.follows(address)
        {
            self.tells(&why);
        }
        let says = self.says_of(WORKBENCH, "");
        let Some(own) = self.own(WORKBENCH) else {
            return;
        };
        let goes = goes.unwrap_or_default();
        let shows = own.shows.is_some().then_some(says);
        if (&own.shows, &own.goes) != (&shows, &goes) {
            (own.shows, own.goes) = (shows, goes);
            self.shows();
        }
    }

    fn place(&self) -> Option<At> {
        let place = self.shown()?.place;
        let spot = || Some(At::In(self.spot(self.ui.app().spot()?)));
        match place {
            Place::Inside => spot(),
            Place::Whole => Some(At::Whole),
            Place::Apart => Some(At::Apart),
        }
    }

    fn over(&self) -> Vec<Spot> {
        let app = self.ui.app();
        let round = self.shown().map_or(0.0, Own::round);
        let round = (round * self.scale).round() as u32;
        match self.place() {
            Some(At::In(spot)) if app.is_round() => beside(spot, round),
            Some(At::Whole) if self.says.is_some() || self.shown().is_some_and(|own| own.hears) => {
                let says = app.says_out().map(|says| self.spot(says));
                says.map_or_else(Vec::new, |says| within(says, says.height / 2))
            }
            _ => Vec::new(),
        }
    }

    fn whole(&mut self, on: bool) {
        self.places(if on { Place::Whole } else { Place::Inside });
    }

    fn asks(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.asks)
    }

    fn due(&self) -> Option<Instant> {
        let now = Instant::now();
        let moves = (self.wants || self.ui.moving()).then_some(now);
        let waits = self.ui.next_timer(self.now()).map(|wait| now + wait);
        let says = self.says.map(|since| since + SAID);
        let news = self.news.load(Ordering::SeqCst);
        let news = news.then(|| self.told.map_or(now, |told| told + OFTEN));
        [moves, waits, says, news].into_iter().flatten().min()
    }

    fn draw(&mut self, glass: &Glass) -> bool {
        self.hears();
        let over = self.says.take_if(|since| since.elapsed() >= SAID).is_some();
        let now = self.now();
        let wants = self.ui.timers(now);
        self.after(wants);
        self.wants = false;
        let rows: Option<Range<u32>> = self.ui.draw(now).ok().flatten();
        if let Some(rows) = &rows {
            glass.draw(rows.clone(), |y| self.ui.pixels().row(y));
        }
        rows.is_some() || over
    }

    fn parts(&mut self) -> Vec<Part> {
        // Out of sight nothing is drawn, and so nothing heard.
        if self.news.load(Ordering::SeqCst) {
            self.asks_box();
        }
        let parts = parts(&mut self.ui).into_iter().map(|part| Part {
            node: part.node.0,
            name: part.name,
            pressed: part.pressed,
            text: part.text,
            on: part.on,
            depth: part.depth,
            at: [part.at.x0, part.at.y0, part.at.width(), part.at.height()],
            seen: part.seen,
        });
        parts.collect()
    }

    fn seek(&mut self, node: u64) {
        let wants = self.ui.access(NodeId(node), Action::ScrollIntoView);
        self.after(wants);
    }

    fn at(&self) -> String {
        self.ui.place().0.to_owned()
    }

    fn woken(&mut self) {
        self.brought();
        self.draws();
        for (what, file) in self.hands.taken() {
            self.picked(what, file);
        }
        for choice in self.hands.choices() {
            self.asks.push(match choice {
                Choice::Open => Ask::Show,
                Choice::Quit => Ask::End,
            });
        }
        self.hears();
    }

    fn step(&mut self, step: &str) -> Option<Result<String, String>> {
        self.hands.step(step)
    }

    fn closes(&mut self) -> bool {
        // An app of its own goes with the window.
        if self.state.keeps {
            self.leaves();
        }
        !self.state.keeps
    }

    fn away(&mut self, on: bool) {
        self.hands.icon(on);
    }

    fn ends(&mut self) {
        self.hands.icon(false);
        if let Some(home) = &self.home {
            home.stops();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_part_and_what_is_beside_it_are_all_of_it() {
        let spot = Spot {
            x: 10,
            y: 20,
            width: 100,
            height: 60,
        };
        let area = |spots: &[Spot]| -> u32 { spots.iter().map(|s| s.width * s.height).sum() };
        let (beside, within) = (beside(spot, 20), within(spot, 20));
        let edge = 100 * 60 - area(&beside) - area(&within);
        assert!(edge <= 4 * 20, "{edge}");
        // A square less a circle, but for the pixels at its edge.
        let corners = f64::from(area(&beside));
        let exact = (4.0 - std::f64::consts::PI) * 400.0;
        assert!((exact - 80.0..exact).contains(&corners), "{corners}");
    }
}
