//! The box: run by `bramble-native-host` on a thread of its own, and what there is to show of it ([`Shown`]), kept
//! apart from the drawing. It has no edge and no discovery. It has a way out once the owner's meeting line was
//! kept ([`keep_meet`]), and then meets its key's places at that relay, as `brambled --meet` does (decision 0089); and one to
//! the Internet alone while it has a workbench and no such line.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use bramble_native_host::components::Components;
use bramble_native_host::{
    AppGrant, Console, Embedder, EngineSettings, Handle, Inputs, Machine, Making, Meet, Name,
    Overview, Ready, Settings, Step, Workbench as Works,
};

use screens::{Devenv, Draws, Here, Invites, Key, Leaves, Line, Made, Runs, Standing, State};

use crate::away::{AtPort, AtWork};
use crate::heard::{Heard, host_of};
use crate::join::sentence;
use crate::overview::Shows;
use crate::views::{AGAIN, At, Views};
use crate::workbench::{self, Next, Parts, Says, Workbench};

/// How many of the lines are kept, to be shared.
const KEPT: usize = 400;
/// How many of them, the newest, the screen shows.
const SHOWN: usize = 100;

/// What makes the box's components machine code, on the thread that runs it.
pub type Machines = Arc<dyn Fn() -> Arc<dyn Machine> + Send + Sync>;

/// Where the box lives, and what it is.
#[derive(Clone)]
pub struct Place {
    /// What it runs on.
    pub here: Here,
    /// The box's directory (its disks).
    pub dir: PathBuf,
    /// The components directory.
    pub components: PathBuf,
    /// The components a program has in it, each by its file's name: written there first.
    pub built: &'static [(&'static str, &'static [u8])],
    /// How they become machine code, and the engine's settings if those are not the host's own.
    pub machine: Machines,
    /// See [`Embedder::engine`].
    pub engine: Option<EngineSettings>,
    /// The port of the machine's own address its browser opens the mesh's apps at; 0 for one the system picks.
    pub port: u16,
    /// What the box is called in its mesh ([`crate::naming`]); none leaves it the name it has.
    pub name: Option<Name>,
    /// It sleeps with its screen, so the mesh gives it last what it holds and runs (decision 0031).
    pub low_power: bool,
    /// What it reaches once it meets.
    pub reach: Reach,
    /// The time zone of the clock on the wall, by its name (`Europe/Brussels`), where the system tells that to this program
    /// and not to the box's host ([`Settings::zone`]).
    pub zone: Option<String>,
    /// The one file of its workbench, if its owner brought one. It is read while the box runs, so it is not to change:
    /// another version is another file ([`Home::works_at`](crate::Home::works_at)).
    pub workbench: Option<PathBuf>,
}

/// What a box that meets others is let reach beyond its own segments.
#[derive(Clone, Debug)]
pub struct Reach {
    /// The grant, as `brambled --way-out` takes it.
    pub grant: String,
    /// The authorities it trusts beside the public ones, as PEM text.
    pub roots: Option<String>,
    /// The STUN server it asks for its address as the Internet sees it. Without it a box offers only addresses of its own
    /// network, which nobody elsewhere reaches. It learns this device's address, and nothing else.
    pub stun: Option<String>,
}

impl Default for Reach {
    /// The Internet and a home's private IPv4 ranges, and the published page's STUN server.
    fn default() -> Self {
        Self {
            grant: "any,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16".to_owned(),
            roots: None,
            stun: Some("stun.cloudflare.com:3478".to_owned()),
        }
    }
}

/// Has these components in `dir` and no others: writes each whose bytes differ or that is missing, and removes those an
/// earlier version of the program had, which its box would go on running.
fn write_components(dir: &Path, built: &[(&str, &[u8])]) -> Result<usize, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut written = 0;
    for (file, bytes) in built {
        let path = dir.join(file);
        if std::fs::read(&path).is_ok_and(|have| have == *bytes) {
            continue;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        written += 1;
    }
    for path in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = path.file_name();
        let ours = built.iter().any(|(file, _)| name == *file);
        if !ours && path.path().extension().is_some_and(|is| is == "wasm") {
            std::fs::remove_file(path.path())
                .map_err(|e| format!("{}: {e}", path.path().display()))?;
        }
    }
    Ok(written)
}

/// Where the box stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Being built: its components read and made machine code.
    Starting,
    /// Running.
    Running,
    /// Stopped, and why; nothing where it was asked to.
    Stopped(Option<String>),
}

/// Whether the box is in a mesh, as its node said last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Mesh {
    /// It has not said yet.
    #[default]
    Unknown,
    /// In none.
    Out,
    /// In this one, by its id.
    In(Arc<str>),
    /// Its key was taken back: for good, or it may enter again.
    Removed {
        /// Its id can never be in the mesh again.
        for_good: bool,
    },
}

/// What there is to show of the box: its node id and mesh once the node said them, where it
/// stands, and its last lines.
#[derive(Clone, Debug)]
pub struct Shown {
    /// What it runs on.
    here: Here,
    /// The node id, 64 hex digits, once the node booted.
    pub node: Option<Arc<str>>,
    /// Whether it is in a mesh. What a run said holds for the next, until that says it again.
    pub mesh: Mesh,
    /// Where the box stands.
    pub phase: Phase,
    /// The last lines, oldest first, the app's own words among the box's.
    pub lines: VecDeque<Line>,
    /// How many lines there were in all.
    pub count: u64,
    /// How far what the owner asked for is: the way into a mesh, or why it led into none.
    pub(crate) asked: Option<Standing>,
    /// How far letting another device in is.
    invites: Invites,
    /// Counts the codes that were asked for and left.
    invited: u64,
    /// What the owner said to the device that has come by the code.
    admits: Option<bool>,
    /// Counts what the owner asked for and left: what goes on for an earlier one is not shown.
    turn: u64,
    /// How often the meeting device has begun to listen without a root: from then on it can be asked to call.
    pub(crate) listens: u64,
    /// How often the node has answered an `enter`, and what it answered last. Counted here, for a box says
    /// more at once than the lines that are kept.
    entered: (u64, Result<(), String>),
    /// What this run said of its relay.
    pub heard: Heard,
    /// What this run's host said last of the mesh, once it did.
    pub overview: Option<Overview>,
    /// What the last run's said of it: which apps there are, until this run says that.
    before: Option<Overview>,
    /// The app that is opened as soon as it can be.
    opening: Option<Arc<str>>,
    /// What the apps have said of a view of theirs, and which are here, by their names ([`crate::views`]).
    pub(crate) draws: BTreeMap<Arc<str>, Draws>,
    /// The apps that were asked for one since they were ready.
    asked_views: BTreeSet<Arc<str>>,
    /// What the box is called, in its mesh or before it is in one.
    name: Option<Arc<str>>,
    /// The mesh the box is being taken out of, from the owner's asking until it is a new box.
    pub(crate) leaving: Option<Arc<str>>,
    /// Why it was not, the last time it was asked.
    not_left: Option<Arc<str>>,
    /// How often the node has refused to leave, and in which words the last time.
    kept_in: (u64, String),
    /// Why the last app opened did not open.
    pub(crate) unopened: Option<Arc<str>>,
    /// Its workbench.
    pub workbench: Workbench,
    /// The one that is to take its place, while that is made ready.
    pub next: Option<Next>,
    /// The workbench's file, or none, that the last run was started with; nothing from when it is to change.
    started_with: Option<Option<PathBuf>>,
    /// The file of the workbench of the last run, if that had one.
    pub(crate) runs_with: Option<PathBuf>,
    /// The development environments of its workbench ([`crate::devenv`]).
    pub devenvs: Vec<Devenv>,
    /// Others are installed than the run began with.
    pub(crate) waits: bool,
    /// When the last run began.
    pub(crate) began: Option<SystemTime>,
    /// When the box said that it had started, in seconds of the clock it checks signatures by.
    booted: Option<u64>,
    /// What the last run's workbench said of what goes on there.
    pub(crate) at_work: AtWork,
    /// Who is at the box's port.
    pub(crate) port: AtPort,
    /// The apps that are being put into the mesh here, by their names in it.
    pub adding: Vec<Arc<str>>,
    /// How many requests the visitor was given, and what it answered to the last, once it did.
    asked_store: (u64, Option<String>),
}

impl Default for Shown {
    fn default() -> Shown {
        Shown {
            here: Here::default(),
            node: None,
            mesh: Mesh::Unknown,
            phase: Phase::Starting,
            lines: VecDeque::new(),
            count: 0,
            asked: None,
            invites: Invites::No,
            invited: 0,
            admits: None,
            turn: 0,
            listens: 0,
            entered: (0, Ok(())),
            heard: Heard::default(),
            overview: None,
            before: None,
            opening: None,
            draws: BTreeMap::new(),
            asked_views: BTreeSet::new(),
            name: None,
            leaving: None,
            not_left: None,
            kept_in: (0, String::new()),
            unopened: None,
            workbench: Workbench::No,
            next: None,
            started_with: None,
            runs_with: None,
            devenvs: Vec::new(),
            waits: false,
            began: None,
            booted: None,
            at_work: AtWork::default(),
            port: AtPort::default(),
            adding: Vec::new(),
            asked_store: (0, None),
        }
    }
}

impl Shown {
    /// The lines said after the first `count`, of those kept.
    pub fn after(&self, count: u64) -> impl Iterator<Item = &str> {
        let first = self.count.saturating_sub(self.lines.len() as u64);
        let skip = usize::try_from(count.saturating_sub(first)).unwrap_or(usize::MAX);
        self.lines.iter().skip(skip).map(|line| &*line.text)
    }

    /// Where a browser on this machine finds the mesh's apps, once it can.
    pub fn browser_at(&self) -> Option<std::net::SocketAddr> {
        match self.overview.as_ref()?.browser {
            bramble_native_host::overview::Browser::Open(at) => Some(at),
            _ => None,
        }
    }

    /// Whatever the last run was started with is to be started with anew.
    pub(crate) fn starts_with_another(&mut self) {
        self.started_with = None;
    }

    /// The mesh's id, if the box is in one.
    pub fn mesh_id(&self) -> Option<&str> {
        match &self.mesh {
            Mesh::In(id) => Some(id),
            _ => None,
        }
    }

    /// Which apps are ready now and were not when they were asked for their views last, and where each is asked. They
    /// count as asked from now on.
    fn asks_views(&mut self) -> Vec<(Arc<str>, At)> {
        let Some((overview, port)) = self.overview.as_ref().zip(self.browser_at()) else {
            return Vec::new();
        };
        let (ready, not): (Vec<_>, Vec<_>) = (overview.apps.iter()).partition(|app| app.opens());
        for app in not {
            self.asked_views.remove(&*app.name);
        }
        let asks = ready.into_iter().filter_map(|app| {
            let (name, page) = (Arc::from(&*app.name), overview.url(app)?);
            let new = self.asked_views.insert(Arc::clone(&name));
            new.then_some((name, At { port, page }))
        });
        asks.collect()
    }

    /// What the screens show. `keeps`: the box is to keep running out of sight; `kept_off`: the owner did
    /// not allow the app the devices on this Wi-Fi; `east`: how many seconds the clock on the wall is ahead of UTC.
    pub fn state(&self, keeps: bool, kept_off: bool, east: i64) -> State {
        let mesh = Shows::of(self.here, self.overview.as_ref(), SystemTime::now(), east);
        // The apps there were are there to be opened, and no more is known of them yet.
        let before = (self.before.as_ref())
            .filter(|_| mesh.apps.is_none() && matches!(self.mesh, Mesh::In(_)));
        let mut apps = mesh
            .apps
            .or_else(|| before.map(|before| crate::overview::apps_alone(self.here, before)));
        for app in apps.iter_mut().flatten() {
            app.draws = self.draws.get(&app.name).copied().unwrap_or_default();
        }
        State {
            here: self.here,
            runs: match &self.phase {
                Phase::Running if before.is_none() => Runs::Running,
                Phase::Starting | Phase::Running => Runs::Starting,
                Phase::Stopped(why) => Runs::Stopped(why.as_deref().map(Arc::from)),
            },
            id: self.node.clone(),
            mesh: match (&self.mesh, &self.asked) {
                // It is in it to the owner until it is out of it.
                _ if self.leaving.is_some() => {
                    Standing::In(self.leaving.clone().unwrap_or_default())
                }
                (Mesh::In(id), _) => Standing::In(id.clone()),
                (_, Some(asked)) => asked.clone(),
                (Mesh::Unknown, None) => Standing::Unknown,
                (Mesh::Out, None) => Standing::Out,
                (Mesh::Removed { for_good }, None) => {
                    Standing::Refused(removed(self.here, *for_good).into())
                }
            },
            members: mesh.members,
            held: mesh.held,
            apps,
            browser: mesh.browser,
            opening: self.opening.clone(),
            name: self.name.clone(),
            unopened: self.unopened.clone(),
            // Nothing of the box's: whoever shows it says (`own`).
            own: Vec::new(),
            leaves: match (&self.leaving, &self.not_left) {
                (Some(_), _) => Leaves::Now,
                (None, Some(why)) => Leaves::Failed(why.clone()),
                (None, None) => Leaves::No,
            },
            invites: self.invites.clone(),
            keeps,
            // Neither are these.
            comes: None,
            devenvs: None,
            memory: None,
            worked: false,
            left: false,
            stays: None,
            starts: None,
            key: Key::Unknown,
            relay: self.heard.relay(self.here, kept_off),
            lines: {
                let skip = self.lines.len().saturating_sub(SHOWN);
                self.lines.iter().skip(skip).cloned().collect()
            },
        }
    }

    /// Takes how far the box is with a workbench: its own, or the next.
    fn makes(&mut self, making: &Making) {
        if making.device != workbench::DEVICE {
            if let Some(devenv) = self.devenv(&making.device).filter(|_| !making.next) {
                devenv.made = match &making.step {
                    Step::Pieces { done, all } => Made::Comes(*done, *all),
                    Step::Ready => Made::Here,
                    Step::Failed(why) => Made::Failed(sentence(why).into()),
                };
            }
            return;
        }
        if making.next {
            self.next = self.next.take().map(|next| match (next, &making.step) {
                (_, Step::Failed(why)) => Next::Fails(sentence(why).into()),
                (Next::Comes(says, _), Step::Pieces { done, all }) => {
                    let (done, all) = (*done, *all);
                    Next::Comes(says, Parts { done, all })
                }
                (Next::Comes(says, parts), Step::Ready) => {
                    let all = parts.all.max(1);
                    Next::Comes(says, Parts { done: all, all })
                }
                (fails, _) => fails,
            });
            return;
        }
        let there = matches!(self.workbench, Workbench::Comes(..) | Workbench::Here(_));
        match (&making.step, &self.workbench) {
            (Step::Pieces { done, all }, Workbench::Comes(says, _)) => {
                let (done, all) = (*done, *all);
                self.workbench = Workbench::Comes(Arc::clone(says), Parts { done, all });
            }
            (Step::Ready, Workbench::Comes(says, _)) => {
                self.workbench = Workbench::Here(Arc::clone(says));
            }
            (Step::Failed(why), _) if there => {
                self.workbench = Workbench::Fails(sentence(why).into());
            }
            _ => {}
        }
    }

    /// Takes one line of the console.
    fn take(&mut self, line: &str) {
        if let Some(said) = clock_stepped(line) {
            self.keep(&said, true);
        }
        self.heard.take(line);
        self.at_work.take(line);
        self.port.take(line);
        if line.starts_with("booted ") {
            self.node = field(line, "node").map(Arc::from);
            self.booted = Some(clock() / 1000);
        }
        if line.starts_with("reply command=enter ") {
            let answer = words(line, "refused").map_or(Ok(()), Err);
            self.entered = (self.entered.0 + 1, answer);
        }
        if let Some(why) = line
            .starts_with("reply command=leave ")
            .then(|| words(line, "refused"))
            .flatten()
        {
            self.kept_in = (self.kept_in.0 + 1, why);
        }
        // A program there that ended is said on its page; this is the device itself, which the box does not start again.
        if line.starts_with(WORKBENCH_SAYS)
            && line.contains(" device-crashed ")
            && self.workbench != Workbench::Changes
        {
            self.workbench = Workbench::Fails(CRASHED.into());
        }
        let (id, answer) = &mut self.asked_store;
        if line.starts_with("host visit-failed")
            || (line.starts_with("host v")
                && (line.contains(&format!(" response id=add-{id} "))
                    || line.contains(" command-error ")))
        {
            answer.get_or_insert_with(|| line.to_owned());
        }
        if line.contains(" meeting-say words=no signaller root yet") {
            self.listens += 1;
        }
        let entered = line.starts_with("reply command=enter mesh=");
        // A box that was taken back says so at every start, and still names the mesh it was in.
        let asked =
            line.starts_with("reply command=id ") && !matches!(self.mesh, Mesh::Removed { .. });
        if entered || asked {
            match field(line, "mesh") {
                Some("none") => self.mesh = Mesh::Out,
                Some(mesh) => self.mesh = Mesh::In(mesh.into()),
                None => {}
            }
        }
        if line.starts_with("removed ") {
            // With a record its key itself was taken back, for good.
            let for_good = field(line, "record").is_some();
            self.mesh = Mesh::Removed { for_good };
        }
        // What the app asks for itself is not for the owner's eyes.
        if !line.starts_with("reply command=id ") {
            self.keep(line, false);
        }
    }

    fn keep(&mut self, text: &str, told: bool) {
        if self.lines.len() == KEPT {
            self.lines.pop_front();
        }
        self.lines.push_back(Line {
            text: text.into(),
            told,
        });
        self.count = self.count.saturating_add(1);
    }
}

/// What the host's lines about the device of the workbench begin with, on a machine's one box.
pub(crate) const WORKBENCH_SAYS: &str = "host w0 ";
/// What its owner is told when that device ended by a fault.
const CRASHED: &str =
    "It stopped by a fault. What was worked on is kept, and is there when Bramble starts again.";

/// What one is told that was taken out of its mesh by its owner, for good; or whose admission fell with the box that
/// made it.
fn removed(here: Here, for_good: bool) -> String {
    let this = here.word();
    match for_good {
        true => format!(
            "This {this} was taken out of its mesh, for good. A new code lets it in again, as a new box."
        ),
        false => format!(
            "This {this} is no longer in its mesh: the box that let it in was taken out. It may join again."
        ),
    }
}

/// The value of `key` in one of the node's lines as words: the node writes a space and what is no plain
/// character as `\x20`.
fn words(line: &str, key: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut rest = field(line, key)?.as_bytes();
    while let Some((&b, after)) = rest.split_first() {
        rest = after;
        let hex = after.strip_prefix(b"x").and_then(|h| h.get(..2));
        let code = hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match code.filter(|_| b == b'\\') {
            Some(code) => {
                out.push(code);
                rest = after.get(3..).unwrap_or_default();
            }
            None => out.push(b),
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// A `host clock-stepped by-ms=<ms> wall-ms=<ms>` line (the wall step after a sleep) in the
/// owner's words: `clock put right at 07:12 UTC, 8 h 03 min behind`. None for any other line.
pub fn clock_stepped(line: &str) -> Option<String> {
    if !line.starts_with("host clock-stepped ") {
        return None;
    }
    let by: u64 = field(line, "by-ms")?.parse().ok()?;
    let wall: u64 = field(line, "wall-ms")?.parse().ok()?;
    let minute_of_day = (wall / 60_000) % (24 * 60);
    let (h, m) = (minute_of_day / 60, minute_of_day % 60);
    let behind = match by / 1_000 {
        s if s < 60 => format!("{s} s"),
        s if s < 3_600 => format!("{} min {:02} s", s / 60, s % 60),
        s => format!("{} h {:02} min", s / 3_600, (s % 3_600) / 60),
    };
    Some(format!(
        "clock put right at {h:02}:{m:02} UTC, {behind} behind"
    ))
}

/// The value of `key` in a console line (`... key=value ...`).
pub fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split(' ')
        .find_map(|part| part.strip_prefix(key)?.strip_prefix('='))
}

/// The box's store on the segment its visitor is on: box 1's, as every box of this program is.
pub(crate) const STORE: &str = "[fd00:1a::1]:8080";

/// One run of the box.
pub(crate) struct Run {
    handle: Handle,
    /// It was asked to stop. Asked again, the host would leave without its word to the other boxes.
    pub(crate) ends: bool,
}

impl Run {
    pub(crate) fn stops(&mut self) {
        self.ends = self.ends || self.handle.stop();
    }
}

/// The box, whether it runs or not, and how to reach it.
pub struct Node {
    pub(crate) shown: Mutex<Shown>,
    pub(crate) run: Mutex<Option<Run>>,
    /// The relay of a code the box is called by, while it is ([`crate::join`]). In memory alone: a box
    /// that starts after the app ended half way knows of no code.
    calls: Mutex<Option<String>>,
    /// The box is stopped only to start again.
    pub(crate) again: AtomicBool,
    /// Counts how often the box was to run ([`crate::away`]).
    pub(crate) woken: AtomicU64,
    /// Held by whoever takes the box into a mesh: one after the other.
    pub(crate) entering: Mutex<()>,
    /// Held by whoever has the visitor ask the store for something: one after the other.
    visiting: Mutex<()>,
    changed: Changed,
    log: Log,
}

/// Is called whenever what is shown changed, on any thread.
pub type Changed = Box<dyn Fn() + Send + Sync>;
/// Gets every line, on any thread.
pub type Log = Box<dyn Fn(&str) + Send + Sync>;

/// The box's console: what it says goes to [`Shown`], and the screen is told.
struct Screen<'a> {
    node: &'a Arc<Node>,
    views: Views,
}

impl Screen<'_> {
    /// Asks the apps that are ready now whether they hold a view, on a thread of its own; those of apps the mesh has no
    /// more go.
    fn finds_views(&self, overview: &Overview) {
        if overview.boxes.is_empty() {
            return;
        }
        let names: BTreeSet<&str> = overview.apps.iter().map(|app| &*app.name).collect();
        let (gone, asks) = {
            let mut shown = lock(&self.node.shown);
            let had = shown.draws.len();
            shown.draws.retain(|name, _| names.contains(&**name));
            (shown.draws.len() < had, shown.asks_views())
        };
        if gone {
            self.views.only(&names);
        }
        if asks.is_empty() {
            return;
        }
        let (node, views) = (Arc::clone(self.node), self.views.clone());
        let finds = move || {
            let asked = |(name, at): &(Arc<str>, At)| {
                let holds = at.holds();
                if let Some(holds) = holds {
                    node.draws(name, holds, &views);
                }
                holds.is_some()
            };
            // The box's port may hear of an app after the overview does: one that did not answer itself is asked once more.
            let mut asks = asks;
            asks.retain(|ask| !asked(ask));
            if !asks.is_empty() {
                std::thread::sleep(AGAIN);
                asks.iter().for_each(|ask| _ = asked(ask));
            }
        };
        // Without a thread they are asked when they are opened.
        let _ = std::thread::Builder::new()
            .name("views".into())
            .spawn(finds);
    }
}

impl Console for Screen<'_> {
    fn say(&self, line: &str) {
        (self.node.log)(line);
        self.node.change(|shown| shown.take(line));
        if line.starts_with("booted ") {
            // Whether it is in a mesh it says only when asked.
            let _ = self.node.line("id");
        }
    }

    fn making(&self, making: &Making) {
        self.node.change(|shown| shown.makes(making));
    }

    fn overview(&self, overview: &Overview) {
        let ready = crate::overview::ready(overview);
        let said = self.node.change(|shown| {
            let last = shown.overview.replace(overview.clone());
            last.is_none_or(|last| crate::overview::ready(&last) != ready)
        });
        if said {
            (self.node.log)(&ready);
        }
        self.finds_views(overview);
    }

    fn ready(&self, ready: &Ready) -> Result<(), String> {
        self.node.change(|shown| shown.phase = Phase::Running);
        self.say(&format!(
            "host ready load-ms={} components={} {}",
            ready.load.as_millis(),
            ready.catalog.join(","),
            ready.machine
        ));
        Ok(())
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Node {
    /// One not yet started, of `here`.
    pub fn new(here: Here, changed: Changed, log: Log) -> Node {
        let shown = Shown {
            here,
            ..Shown::default()
        };
        Node {
            shown: Mutex::new(shown),
            run: Mutex::new(None),
            calls: Mutex::new(None),
            again: AtomicBool::new(false),
            woken: AtomicU64::new(0),
            entering: Mutex::new(()),
            visiting: Mutex::new(()),
            changed,
            log,
        }
    }

    /// What there is to show, as it stands.
    pub fn shown(&self) -> Shown {
        lock(&self.shown).clone()
    }

    /// What the screens show, as it stands ([`Shown::state`]).
    pub fn state(&self, keeps: bool, kept_off: bool, east: i64) -> State {
        lock(&self.shown).state(keeps, kept_off, east)
    }

    pub(crate) fn change<T>(&self, change: impl FnOnce(&mut Shown) -> T) -> T {
        let done = change(&mut lock(&self.shown));
        (self.changed)();
        done
    }

    /// Says `line` among the box's as the app's own word to the owner, and logs it.
    pub fn tell(&self, line: &str) {
        (self.log)(&format!("told: {line}"));
        self.change(|shown| shown.keep(line, true));
    }

    /// Starts the box at `place` on a thread of its own, unless it runs. Returns the thread, or
    /// `None` if the box already runs.
    pub fn start(self: &Arc<Self>, place: Place) -> Option<std::thread::JoinHandle<()>> {
        let (inputs, handle) = Inputs::new();
        {
            let mut run = lock(&self.run);
            if run.is_some() {
                return None;
            }
            // Before anybody finds that it runs.
            let mut shown = lock(&self.shown);
            shown.phase = Phase::Starting;
            shown.name = place.name.as_ref().map(|name| name.as_str().into());
            shown.next = None;
            shown.started_with = Some(place.workbench.clone());
            shown.began = Some(SystemTime::now());
            shown.booted = None;
            shown.asked_views.clear();
            shown.at_work = AtWork::default();
            // Nobody is at a port that was closed since.
            shown.port.open = 0;
            *run = Some(Run {
                handle,
                ends: false,
            });
        }
        (self.changed)();
        let node = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("box".into())
            .spawn(move || {
                let ended = node.run(&place, inputs);
                let words = ended.as_ref().err().map_or("as it was asked", |e| e);
                (node.log)(&format!("host stopped: {words}"));
                let again = ended.is_ok() && node.again.load(Ordering::SeqCst);
                node.change(|shown| {
                    shown.devenvs_wait();
                    shown.phase = match again {
                        true => Phase::Starting,
                        false => Phase::Stopped(ended.err()),
                    }
                });
                // Last: who waits for the box to be gone finds all of it said.
                *lock(&node.run) = None;
            });
        match spawned {
            Ok(thread) => Some(thread),
            Err(e) => {
                *lock(&self.run) = None;
                let words = format!("no thread for the box: {e}");
                self.change(|shown| shown.phase = Phase::Stopped(Some(words)));
                None
            }
        }
    }

    fn run(self: &Arc<Self>, place: &Place, inputs: Inputs) -> Result<(), String> {
        if !place.built.is_empty() {
            let written = write_components(&place.components, place.built)?;
            (self.log)(&format!("host components written={written}"));
        }
        if renews(&place.dir)? {
            // Another box from here on: nothing the last one said is of it.
            self.change(|shown| {
                (shown.node, shown.mesh, shown.leaving) = (None, Mesh::Unknown, None);
                (shown.overview, shown.before) = (None, None);
                shown.draws.clear();
            });
        }
        wiped(&place.dir)?;
        // What the app left of a code when it ended half way.
        crate::join::forget(&place.dir);
        let components = Components::open_dir(place.components.clone(), None)?;
        // A box the owner's meeting line was kept for meets its key's places at that relay, as
        // `brambled --meet` does: its way out every public address and names (decision 0089). So does
        // one a code is called from (decision 0090).
        let relay = kept_meet(&place.dir)?.or_else(|| lock(&self.calls).clone());
        self.change(|shown| {
            shown.heard = Heard::of_run(relay.as_deref());
            // One that ended before it said anything of its mesh leaves what the last one said.
            if let Some(last) = shown.overview.take().filter(|last| !last.boxes.is_empty()) {
                shown.before = Some(last);
            }
        });
        let workbench = self.works_with(place.workbench.as_deref());
        self.finds_devenvs(&place.dir, true);
        use bramble_native_host::way_out::{grant, pem_roots};
        let (way_out, roots) = match (&relay, &workbench) {
            (Some(_), _) => {
                let roots = place.reach.roots.as_deref().map(pem_roots).transpose()?;
                // For the meeting, and so with the home's own networks. The access core lets the workbench to neither
                // those nor this machine, whatever is granted here (decision 0096, section 1).
                (Some(grant(&place.reach.grant)?), roots)
            }
            (None, Some(_)) => (Some(grant(workbench::REACH)?), None),
            (None, None) => (None, None),
        };
        let stun = place.reach.stun.as_deref();
        let stun = stun.map(bramble_native_host::way_out::stun).transpose()?;
        let settings = Settings {
            dir: place.dir.clone(),
            n: 1,
            dial: Vec::new(),
            discovery: false,
            name: place.name.clone(),
            low_power: place.low_power,
            images: Vec::new(),
            way_out,
            relay: relay.clone(),
            allow: Vec::new(),
            grant: workbench.as_ref().map(|_| AppGrant {
                text: bramble_owner::WORKBENCH_GRANT.to_owned(),
            }),
            roots,
            zone: place.zone.clone(),
            meet: relay.map(|relay| Meet { relay, stun }),
            sign_in: None,
            workbench: workbench.map(|from| Works {
                from,
                opened_at: None,
                shut: false,
                of_an_app: true,
            }),
            beside: Vec::new(),
            system: bramble_native_host::Draw::IfAbsent,
            localhost: Some(place.port),
            overview: true,
        };
        let embedder = Embedder {
            components: &components,
            machine: (place.machine)(),
            engine: place.engine.clone(),
            edge: None,
            console: &Screen {
                node: self,
                views: Views::of(&place.dir),
            },
        };
        bramble_native_host::run(&settings, &embedder, inputs)
    }

    /// The workbench of a run that begins, and says so. A box whose workbench's file is gone, or is none, is its
    /// mesh's all the same: it runs without.
    fn works_with(&self, file: Option<&Path>) -> Option<PathBuf> {
        let found = file.map(|file| (file, workbench::read(file)));
        let (shows, from) = match found {
            None => (Workbench::No, None),
            Some((file, Ok(says))) => {
                let comes = Workbench::Comes(says, Parts::default());
                (comes, Some(file.to_owned()))
            }
            Some((_, Err(why))) => {
                self.tell(&format!("no workbench: {why}"));
                (Workbench::Fails(why.into()), None)
            }
        };
        self.change(|shown| {
            shown.workbench = shows;
            shown.runs_with = from.clone();
        });
        from
    }

    /// Whether a run was started with this file, or with none, since the workbench was to change: the box started again
    /// for something else meanwhile.
    pub(crate) fn started_with(&self, file: &Option<PathBuf>) -> bool {
        lock(&self.shown).started_with.as_ref() == Some(file)
    }

    /// So it is with the workbench now.
    pub(crate) fn shows_workbench(&self, workbench: Workbench) {
        self.change(|shown| {
            (shown.workbench, shown.next) = (workbench, None);
            shown.started_with = None;
        });
    }

    /// The box makes this workbench ready beside what it does, or gives up the one it does so for. [`Shown::next`] says
    /// how far that is.
    pub(crate) fn makes_next(&self, next: Option<(PathBuf, Arc<Says>)>) {
        let (file, says) = next.unzip();
        self.change(|shown| {
            shown.next = says.map(|says| Next::Comes(says, Parts::default()));
            shown.started_with = None;
        });
        if let Some(run) = lock(&self.run).as_ref() {
            run.handle.makes(file);
        }
    }

    /// The file of the workbench that the box runs with.
    pub(crate) fn runs_with(&self) -> Option<PathBuf> {
        lock(&self.shown).runs_with.clone()
    }

    /// Types `line` into the node's console, as its owner would. Whether the box took it (it
    /// runs).
    pub fn line(&self, line: &str) -> bool {
        lock(&self.run)
            .as_ref()
            .is_some_and(|run| run.handle.line(line.to_owned()))
    }

    /// Has the box's visitor (`host visit`) make this request of the store, `then` the bytes after its line, and gives
    /// its line in answer.
    pub(crate) fn visits(
        &self,
        verb: &str,
        says: &str,
        then: Vec<u8>,
        time: Duration,
    ) -> Result<String, String> {
        let _alone = lock(&self.visiting);
        let id = self.change(|shown| {
            shown.asked_store = (shown.asked_store.0 + 1, None);
            shown.asked_store.0
        });
        let line = format!("host visit {verb} add-{id} {STORE} {says}");
        let took = lock(&self.run).as_ref().is_some_and(|run| {
            run.handle.line(line) && (then.is_empty() || run.handle.visit(then))
        });
        if !took {
            return Err("the box does not run".to_owned());
        }
        let answer = within(time, || {
            let shown = lock(&self.shown);
            match &shown.phase {
                Phase::Stopped(_) => Some(Err("the box was stopped".to_owned())),
                _ => shown.asked_store.1.clone().map(Ok),
            }
        });
        let answer = answer.unwrap_or_else(|| Err("the box did not answer".to_owned()))?;
        match answer.strip_prefix("host visit-failed ") {
            Some(why) => Err(why.trim_start_matches("reason=").trim_matches('"').into()),
            None => Ok(answer),
        }
    }

    /// The app of this name is on its way into the mesh, or no more.
    pub(crate) fn adding(&self, name: &str, on: bool) {
        self.change(|shown| {
            shown.adding.retain(|other| **other != *name);
            shown.adding.extend(on.then(|| name.into()));
        });
    }

    /// The box is called `name` from now on. It is given that again at its next start ([`Place::name`]).
    pub fn rename(&self, name: &Name) {
        self.change(|shown| shown.name = Some(name.as_str().into()));
        if let Some(run) = lock(&self.run).as_ref() {
            run.handle.rename(Some(name));
        }
    }

    /// Stops the box, as `host quit` does. Whether it ran.
    pub fn stop(&self) -> bool {
        lock(&self.run).as_mut().map(Run::stops).is_some()
    }

    /// Stops the box and has `start` start it, which it finds as what is kept, and
    /// [`Node::calls_at`], has it now. To the owner it starts, and never stopped.
    pub(crate) fn start_again(&self, start: &dyn Fn()) -> Result<(), String> {
        self.again.store(true, Ordering::SeqCst);
        self.stop();
        let long = self.stops_within();
        let stopped = within(long, || (!self.running()).then_some(())).is_some();
        if stopped {
            start();
        }
        self.again.store(false, Ordering::SeqCst);
        match stopped {
            true => Ok(()),
            false => {
                Err("the box did not stop to start again: close the app and open it".to_owned())
            }
        }
    }

    /// Whether the box runs, or is being built.
    pub fn running(&self) -> bool {
        lock(&self.run).is_some()
    }

    /// Whether it is at its end within this time; it is to be asked to stop first.
    pub fn ends_within(&self, time: Duration) -> bool {
        within(time, || (!self.running()).then_some(())).is_some()
    }

    /// The box's id, once it has said it; an error when it stopped before, or never does.
    pub(crate) fn booted(&self) -> Result<Arc<str>, String> {
        let id = within(STOPS, || {
            let shown = lock(&self.shown);
            match (&shown.phase, &shown.node) {
                (Phase::Running, Some(node)) => Some(Ok(node.clone())),
                (Phase::Stopped(why), _) => Some(Err(why
                    .clone()
                    .unwrap_or_else(|| "The box was stopped".to_owned()))),
                _ => None,
            }
        });
        id.unwrap_or_else(|| Err("The box did not get ready".to_owned()))
    }

    /// The address a browser on this device opens the app of this name at, once it can.
    pub fn url(&self, name: &str) -> Option<String> {
        let shown = lock(&self.shown);
        // What the last run said of its port is no longer so.
        let overview = (shown.overview.as_ref()).filter(|_| shown.phase == Phase::Running)?;
        let app = overview.apps.iter().find(|app| app.name == name)?;
        overview.url(app)
    }

    /// The app of this name holds a view, or none.
    pub(crate) fn draws(&self, name: &str, holds: bool, views: &Views) {
        let draws = match (holds, views.held(name)) {
            (true, Some(_)) => Draws::Here,
            (true, None) => Draws::There,
            (false, _) => {
                views.drops(name);
                Draws::No
            }
        };
        self.change(|shown| shown.draws.insert(name.into(), draws));
    }

    /// Looks what views there are in the box's directory.
    pub(crate) fn has_views(&self, views: &Views) {
        let all = views.all().into_iter().map(|view| (view.name, Draws::Here));
        self.change(|shown| shown.draws.extend(all));
    }

    /// Where the app of this name is asked for its view, if it answers now.
    pub(crate) fn asked_at(&self, name: &str) -> Option<At> {
        let page = self.url(name)?;
        let shown = lock(&self.shown);
        let mut apps = shown.overview.iter().flat_map(|overview| &overview.apps);
        let port = shown.browser_at()?;
        (apps.any(|app| app.name == name && app.opens())).then_some(At { port, page })
    }

    /// The address of the app that is being opened, as soon as it answers on a box, for one whose box may be just starting.
    /// None, and said, if that does not come about, or another was to be opened since. Otherwise it is on its way until it
    /// [has come](Self::came).
    pub(crate) fn comes(&self, name: &str) -> Option<String> {
        let name: Arc<str> = name.into();
        self.change(|shown| {
            shown.opening = Some(name.clone());
            shown.unopened = None;
        });
        let ready = || {
            let shown = lock(&self.shown);
            if shown.opening.as_ref() != Some(&name)
                || matches!(shown.phase, Phase::Stopped(Some(_)))
            {
                return Some(false);
            }
            let overview = (shown.overview.as_ref()).filter(|_| shown.phase == Phase::Running)?;
            if let bramble_native_host::overview::Browser::Refused(_) = overview.browser {
                return Some(false);
            }
            let app = overview.apps.iter().find(|app| app.name == *name)?;
            (!app.ready.is_empty() && overview.url(app).is_some()).then_some(true)
        };
        let ready = within(OPENS, ready);
        let url = self.url(&name).filter(|_| ready == Some(true));
        if url.is_none() {
            let why = ready
                .is_none()
                .then(|| "It cannot be opened yet".to_owned());
            self.came(&name, why);
        }
        url
    }

    /// The app that was being opened is there, or is not, and why. Whether it still is the one that was to be opened.
    pub(crate) fn came(&self, name: &str, why: Option<String>) -> bool {
        self.change(|shown| {
            let still = shown.opening.as_deref() == Some(name);
            if still {
                shown.opening = None;
                shown.unopened = why.map(Arc::from).or(shown.unopened.take());
            }
            still
        })
    }

    /// The last app opened did not open, or it did.
    pub fn unopened(&self, why: Option<String>) {
        self.change(|shown| shown.unopened = why.map(Arc::from));
    }

    /// Takes the box out of its mesh for good, forgets all it kept in `dir`, and has `start` start it: a new
    /// box, in no mesh. Whether it came to that; if not, the screens say why. An app that ends in the middle
    /// goes on with it at its next start.
    pub fn leave_mesh(&self, dir: &Path, start: &dyn Fn()) -> bool {
        let _alone = self.alone();
        let Some(mesh) = self.shown().mesh_id().map(Arc::from) else {
            return false;
        };
        let had = self.change(|shown| {
            shown.leaving = Some(mesh);
            shown.not_left = None;
            shown.kept_in.0
        });
        let left = self.leaves_mesh(had).and_then(|()| {
            begins_anew(dir)?;
            self.start_again(start)
        });
        match left {
            Ok(()) => self.tell("left the mesh"),
            Err(why) => {
                self.tell(&format!("the mesh not left: {why}"));
                self.change(|shown| {
                    shown.leaving = None;
                    shown.not_left = Some(why.into());
                });
                return false;
            }
        }
        true
    }

    /// Has the node take back its own membership, and those who are there hear of it.
    fn leaves_mesh(&self, had: u64) -> Result<(), String> {
        if !lock(&self.run)
            .as_ref()
            .is_some_and(|run| run.handle.leave_for_good())
        {
            return Err("The box does not run".to_owned());
        }
        let answer = within(WAIT, || {
            let shown = lock(&self.shown);
            match (&shown.mesh, shown.kept_in.0 > had) {
                (Mesh::Removed { .. }, _) => Some(Ok(())),
                (_, true) => Some(Err(crate::join::sentence(&shown.kept_in.1))),
                _ => None,
            }
        });
        answer.unwrap_or_else(|| Err("The box did not answer".to_owned()))?;
        let others = |shown: &Shown| {
            use bramble_native_host::overview::State::Up;
            let boxes = shown.overview.iter().flat_map(|overview| &overview.boxes);
            boxes.into_iter().any(|b| !b.own && b.state == Up)
        };
        if others(&lock(&self.shown)) {
            std::thread::sleep(HEARD);
        }
        Ok(())
    }

    /// Whether its owner took the box out of its mesh for good: it can be in one again only as a new box.
    pub(crate) fn taken_out(&self) -> bool {
        matches!(&lock(&self.shown).mesh, Mesh::Removed { for_good: true })
    }

    /// Waits until the box runs and says that it is in a mesh.
    pub(crate) fn settled(&self) -> Result<(), String> {
        self.booted()?;
        let settled = || {
            let shown = lock(&self.shown);
            let known = shown.overview.as_ref().is_some_and(|o| !o.boxes.is_empty());
            (known && shown.mesh_id().is_some()).then_some(())
        };
        within(WAIT, settled).ok_or_else(|| "The box did not get ready".to_owned())
    }

    /// Waits until the box can take what its owner signs now, and says what time it is, in milliseconds. A box that comes into a mesh
    /// starts anew to be met there, and for its workbench too; and one takes no signature dated in the second it started or before,
    /// since it may have taken that one in its last run.
    pub(crate) fn takes_signed(&self) -> Result<u64, String> {
        let enters = || {
            let shown = lock(&self.shown);
            matches!(
                shown.asked,
                Some(Standing::Entering(_) | Standing::Joining(_))
            )
        };
        let restarts = || self.again.load(Ordering::SeqCst);
        within(STOPS, || (!enters() && !restarts()).then_some(()))
            .ok_or("The box did not get ready")?;
        self.settled()?;
        let past = || {
            let now = clock();
            let since = lock(&self.shown).booted;
            since.is_some_and(|since| now / 1000 > since).then_some(now)
        };
        within(WAIT, past).ok_or_else(|| "The clock of this device was put back".to_owned())
    }

    /// The relay the box's next start calls a code at, or none.
    pub(crate) fn calls_at(&self, relay: Option<&str>) {
        *lock(&self.calls) = relay.map(str::to_owned);
    }

    /// The owner asks for a way into a mesh, and it is so far. What an earlier one still says is not heard
    /// from here on.
    pub fn begins(&self, standing: Standing) -> Turn {
        self.change(|shown| {
            shown.turn += 1;
            shown.asked = Some(standing);
            Turn(shown.turn)
        })
    }

    /// It is so far now, or over. Whether it is still asked for.
    pub fn goes(&self, turn: Turn, standing: Option<Standing>) -> bool {
        self.change(|shown| {
            let still = shown.turn == turn.0;
            if still {
                shown.asked = standing;
            }
            still
        })
    }

    /// Whether it is still asked for.
    pub fn asks(&self, turn: Turn) -> bool {
        lock(&self.shown).turn == turn.0
    }

    /// The owner leaves what was asked for.
    pub fn leaves(&self) {
        self.change(|shown| {
            shown.turn += 1;
            shown.asked = None;
        });
    }

    /// The owner asks for a code that lets a device in, and it is so far.
    pub(crate) fn invites(&self, invites: Invites) -> Turn {
        self.change(|shown| {
            shown.invited += 1;
            (shown.invites, shown.admits) = (invites, None);
            Turn(shown.invited)
        })
    }

    /// It is so far now. Whether the code is still wanted.
    pub(crate) fn invited(&self, turn: Turn, invites: Option<Invites>) -> bool {
        if lock(&self.shown).invited != turn.0 {
            return false;
        }
        let Some(invites) = invites else { return true };
        self.change(|shown| {
            let still = shown.invited == turn.0;
            if still {
                shown.invites = invites;
            }
            still
        })
    }

    /// The device that has come by the code is let in, or not.
    pub fn admits(&self, yes: bool) {
        self.change(|shown| shown.admits = Some(yes));
    }

    pub(crate) fn admitted(&self) -> Option<bool> {
        lock(&self.shown).admits
    }

    /// No code is wanted any more.
    pub fn ends_invite(&self) {
        self.invites(Invites::No);
    }

    /// The relay it meets at, if it meets.
    pub(crate) fn relay(dir: &Path) -> Result<Option<String>, String> {
        kept_meet(dir)
    }

    /// Waits until no other takes the box into a mesh, and keeps others from it.
    pub fn alone(&self) -> MutexGuard<'_, ()> {
        lock(&self.entering)
    }

    /// Types an `enter` line and waits for the node's answer: refused, in the words of its core.
    pub(crate) fn enter(&self, line: &str) -> Result<(), String> {
        let had = lock(&self.shown).entered.0;
        if !self.line(line) {
            return Err("the box is not running".to_owned());
        }
        let answer = within(WAIT, || {
            let shown = lock(&self.shown);
            (shown.entered.0 > had).then(|| shown.entered.1.clone())
        });
        answer.unwrap_or_else(|| Err("the node did not answer".to_owned()))
    }
}

/// One asking of the owner's for a way into a mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn(u64);

/// What the owner's block holds, as the clipboard gives it (decision 0089): the `enter` line
/// `brambled admit` prints, and the meeting line it prints after it with `--meet`, decoded.
#[derive(Debug, PartialEq, Eq)]
pub struct OwnerLines {
    /// The `enter` line, typed into the node as it is.
    pub enter: Option<String>,
    /// The meeting line's signaller root and relay URL.
    pub meet: Option<([u8; 32], String)>,
}

/// The owner's block, its lines in either order, empty lines and a line break of either kind at
/// a line's end left out. Refused in words: a line that is neither (by its number, never its
/// text: a clipboard can hold anything, and a console command typed from it would run), two of
/// one kind, a meeting line that is not one, and a block with neither. This is the lines' form,
/// not access: the node's core judges the admission, and the relay is trusted with nothing.
pub fn owner_lines(text: &str) -> Result<OwnerLines, String> {
    let mut lines = OwnerLines {
        enter: None,
        meet: None,
    };
    for (n, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        if line.starts_with("enter ") && !line.contains('\r') {
            if lines.enter.replace(line.to_owned()).is_some() {
                return Err("the clipboard holds two `enter` lines: copy one block".to_owned());
            }
        } else if line.starts_with("meet ") {
            let (root, relay) = bramble_owner::decode_meet_line(line)
                .map_err(|e| format!("the clipboard's `meet` line: {e}"))?;
            if lines.meet.replace((root, relay.to_owned())).is_some() {
                return Err("the clipboard holds two `meet` lines: copy one block".to_owned());
            }
        } else {
            return Err(format!(
                "line {} of the clipboard is neither the `enter` line nor the `meet` line \
                 `brambled admit` prints: copy its block as it is",
                n.saturating_add(1)
            ));
        }
    }
    if lines.enter.is_none() && lines.meet.is_none() {
        return Err(
            "the clipboard holds no `enter` line: copy what `brambled admit` printed".to_owned(),
        );
    }
    Ok(lines)
}

/// The file in the box's directory that holds the relay its meeting line named: with the
/// signaller root on the meeting device's disk, the box meets at it from its next start.
const MEET_FILE: &str = "meet-relay";

/// Keeps the meeting line's root (its text) on the meeting device's disk and its relay in the box's
/// directory, each readable by the app alone and written whole. Only once the box entered: a
/// refused admission leaves nothing behind.
pub fn keep_meet(dir: &Path, root: &str, relay: &str) -> Result<(), String> {
    use bramble_native_host::meet::{replace_private, root_file, write_root};
    let file = root_file(dir);
    write_root(&file, root).map_err(|e| format!("{}: {e}", file.display()))?;
    let file = dir.join(MEET_FILE);
    replace_private(&file, &format!("{relay}\n")).map_err(|e| format!("{}: {e}", file.display()))
}

/// How long the node is given to say it entered.
const WAIT: Duration = Duration::from_secs(20);
/// How long the box is given to stop: one that is still starting hears of it only when it has.
pub(crate) const STOPS: Duration = Duration::from_secs(90);

/// How long an app that is to be opened may take until it answers.
const OPENS: Duration = Duration::from_secs(30);

/// How long those who are linked are given to hear that the box left, before it is gone.
const HEARD: Duration = Duration::from_secs(3);

/// The file in the box's directory that says that its box can be in no mesh any more: the next start forgets it,
/// and is a new one's.
const LEFT_FILE: &str = "left-for-good";

/// Has the box in `dir` be a new one from its next start on.
pub(crate) fn begins_anew(dir: &Path) -> Result<(), String> {
    let file = dir.join(LEFT_FILE);
    std::fs::write(&file, b"").map_err(|e| format!("{}: {e}", file.display()))
}

/// The file in the box's directory that says that what was worked on at its workbench is to be deleted, and its environments.
const WIPE_FILE: &str = "delete-the-work";

/// Has what was worked on at the workbench of the box in `dir` be gone at its next start.
pub(crate) fn wipes(dir: &Path) -> Result<(), String> {
    let file = dir.join(WIPE_FILE);
    std::fs::write(&file, b"").map_err(|e| format!("{}: {e}", file.display()))
}

/// Deletes it if it is to be. The file goes last, so that what was cut short is made good by the next start.
pub(crate) fn wiped(dir: &Path) -> Result<(), String> {
    let file = dir.join(WIPE_FILE);
    if !file.exists() {
        return Ok(());
    }
    bramble_native_host::forget_workbench(dir)?;
    // Whoever has no workbench would find them nowhere.
    for devenv in bramble_native_host::devenv::installed(dir).iter().flatten() {
        bramble_native_host::devenv::remove(dir, &devenv.devenv.name)?;
    }
    std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))
}

/// Forgets the box in `dir` if it is to be: whether it was. The file goes last, so that a start that was cut
/// short is made good by the next.
fn renews(dir: &Path) -> Result<bool, String> {
    let file = dir.join(LEFT_FILE);
    if !file.exists() {
        return Ok(false);
    }
    bramble_native_host::forget(dir)?;
    Views::forget(dir)?;
    for file in [dir.join(MEET_FILE), file] {
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{}: {e}", file.display()));
            }
            _ => {}
        }
    }
    Ok(true)
}

/// The clock on the wall, in milliseconds since 1970.
fn clock() -> u64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}

/// What `found` finds within `time`, asked every tenth of a second.
pub(crate) fn within<T>(time: Duration, found: impl Fn() -> Option<T>) -> Option<T> {
    let until = Instant::now() + time;
    loop {
        if let Some(found) = found() {
            return Some(found);
        }
        if Instant::now() >= until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The owner's block, taken (decision 0089), as "Enter from clipboard" takes it: the `enter` line
/// typed into `node`, and once the node says it is in a mesh, the meeting line kept in the box's
/// directory `dir`, `ask` called (where the system asks its owner whether the local network may be reached: the
/// answer in words), the box stopped and `start` called to start it again, meeting. What the app says of
/// it.
pub fn take(
    node: &Node,
    dir: &Path,
    lines: OwnerLines,
    ask: impl FnOnce() -> Option<String>,
    start: &dyn Fn(),
) -> Result<String, String> {
    if let Some(enter) = &lines.enter {
        node.enter(enter)?;
    }
    let Some((root, relay)) = lines.meet else {
        return Ok("entered the mesh".to_owned());
    };
    if node.shown().mesh_id().is_none() {
        return Err(
            "the box is in no mesh: a meeting line is kept only once it entered".to_owned(),
        );
    }
    let mut root = bramble_owner::encode_root(&root);
    let kept = keep_meet(dir, &root, &relay);
    // A secret: not left in this heap longer than its writing.
    let mut bytes = std::mem::take(&mut root).into_bytes();
    bytes.fill(0);
    std::hint::black_box(&bytes);
    kept?;
    let asked = ask().map_or_else(String::new, |asked| format!("{asked}; "));
    node.start_again(start)?;
    Ok(format!(
        "entered; {asked}the box starts again to meet at {}",
        host_of(&relay)
    ))
}

/// The relay the box meets at, if a meeting line was kept and its root is there.
fn kept_meet(dir: &Path) -> Result<Option<String>, String> {
    let file = dir.join(MEET_FILE);
    let relay = match std::fs::read_to_string(&file) {
        Ok(text) => text.trim_end().to_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", file.display())),
    };
    if !bramble_native_host::meet::root_file(dir).exists() {
        return Ok(None);
    }
    Ok(Some(relay))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_clock_step_is_said_with_its_hour_and_how_far_behind() {
        use super::clock_stepped;
        // 07:12:30 UTC, 8 h 3 min 19 s behind.
        let wall = 1_798_009_950_000u64;
        let line = format!("host clock-stepped by-ms=28999000 wall-ms={wall}");
        assert_eq!(
            clock_stepped(&line).as_deref(),
            Some("clock put right at 07:12 UTC, 8 h 03 min behind")
        );
        let line = format!("host clock-stepped by-ms=95000 wall-ms={wall}");
        assert_eq!(
            clock_stepped(&line).as_deref(),
            Some("clock put right at 07:12 UTC, 1 min 35 s behind")
        );
        assert_eq!(clock_stepped("host clock-ahead by-ms=5000"), None);
        assert_eq!(clock_stepped("host clock-stepped by-ms=x wall-ms=1"), None);
    }

    use super::*;
    use screens::Step;

    #[test]
    fn what_an_earlier_version_had_built_in_goes() {
        let dir = std::env::temp_dir().join(format!("bramble-built-{}", std::process::id()));
        let has = || {
            let files = std::fs::read_dir(&dir).unwrap().flatten();
            let mut files: Vec<_> = files
                .map(|f| f.file_name().into_string().unwrap())
                .collect();
            files.sort();
            files
        };
        assert_eq!(
            write_components(&dir, &[("app.wasm", b"1"), ("node.wasm", b"1")]),
            Ok(2)
        );
        assert_eq!(
            write_components(&dir, &[("node.wasm", b"2"), ("view.wasm", b"1")]),
            Ok(2)
        );
        assert_eq!(has(), ["node.wasm", "view.wasm"]);
        assert_eq!(
            write_components(&dir, &[("node.wasm", b"2"), ("view.wasm", b"1")]),
            Ok(0)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_owners_block_is_taken_in_either_order() {
        let root = [9u8; 32];
        let meet = bramble_owner::encode_meet_line(&root, "https://relay.example").unwrap();
        let want = OwnerLines {
            enter: Some("enter BRAMBLE-ADMISSION:x".to_owned()),
            meet: Some((root, "https://relay.example".to_owned())),
        };
        for text in [
            format!("enter BRAMBLE-ADMISSION:x\n{meet}\n"),
            format!("{meet}\r\nenter BRAMBLE-ADMISSION:x"),
            format!("\nenter BRAMBLE-ADMISSION:x\n\n{meet}\n\n"),
        ] {
            assert_eq!(owner_lines(&text).as_ref(), Ok(&want), "{text:?}");
        }
        let alone = owner_lines("enter x\n").unwrap();
        assert_eq!(
            (alone.enter.as_deref(), alone.meet),
            (Some("enter x"), None)
        );
        assert_eq!(
            owner_lines(&meet).unwrap().meet,
            Some((root, "https://relay.example".to_owned()))
        );
    }

    #[test]
    fn a_line_the_app_does_not_know_is_refused_by_its_number() {
        let meet = bramble_owner::encode_meet_line(&[9; 32], "https://relay.example").unwrap();
        for refused in [
            String::new(),
            "enter".to_owned(),
            "host quit".to_owned(),
            " enter x".to_owned(),
            "enter x\nhost quit".to_owned(),
            "enter x\rhost quit".to_owned(),
            "put a b".to_owned(),
            "enter x\nenter y".to_owned(),
            format!("{meet}\n{meet}"),
            format!("enter x\n{}", meet.replace("relay=https", "relay=http")),
        ] {
            let said = owner_lines(&refused).expect_err(&refused);
            assert!(!said.contains("quit") && !said.contains("put a"), "{said}");
        }
        assert!(
            owner_lines("enter x\nhost quit")
                .unwrap_err()
                .starts_with("line 2 ")
        );
    }

    #[test]
    fn the_meeting_is_kept_only_whole_and_read_back() {
        let dir = std::env::temp_dir().join(format!("bramble-home-meet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept_meet(&dir), Ok(None));
        keep_meet(
            &dir,
            &bramble_owner::encode_root(&[5; 32]),
            "https://relay.example",
        )
        .unwrap();
        assert_eq!(
            kept_meet(&dir),
            Ok(Some("https://relay.example".to_owned()))
        );
        let root = std::fs::read_to_string(bramble_native_host::meet::root_file(&dir)).unwrap();
        assert_eq!(bramble_owner::decode_root(root.trim_end()), Ok([5; 32]));
        std::fs::remove_file(bramble_native_host::meet::root_file(&dir)).unwrap();
        assert_eq!(
            kept_meet(&dir),
            Ok(None),
            "a relay without its root is no meeting"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A box that left is forgotten whole, by the next start if the app ended before.
    #[test]
    fn a_box_that_left_is_forgotten() {
        let dir = std::env::temp_dir().join(format!("bramble-home-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        keep_meet(&dir, "root", "https://relay.example").unwrap();
        std::fs::create_dir_all(dir.join("state")).unwrap();
        assert_eq!(renews(&dir), Ok(false));
        assert!(dir.join("state").exists() && dir.join(MEET_FILE).exists());
        begins_anew(&dir).unwrap();
        assert_eq!(renews(&dir), Ok(true));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        assert_eq!(renews(&dir), Ok(false));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The console's lines, one after the other, and where the box then stands.
    #[test]
    fn it_stands_where_the_node_says() {
        let mesh = "cd".repeat(32);
        let mut shown = Shown::default();
        let mut stands = |line: &str| {
            shown.take(line);
            shown.state(false, false, 0).mesh
        };
        let node = format!(
            "booted node={} stored=no entries=0 objects=0",
            "ab".repeat(32)
        );
        assert_eq!(stands(&node), Standing::Unknown);
        let out = format!("reply command=id node={} mesh=none", "ab".repeat(32));
        assert_eq!(stands(&out), Standing::Out);
        let refused = r"reply command=enter refused=not\x20of\x20this\x20node";
        assert_eq!(stands(refused), Standing::Out);
        let entered = format!("reply command=enter mesh={mesh}");
        assert_eq!(stands(&entered), Standing::In(mesh.as_str().into()));
        // Taken out for good: it still names its mesh when it is asked.
        let gone = format!(r"removed mesh={mesh} record=12 by=owner words=this\x20box");
        assert_eq!(
            stands(&gone),
            Standing::Refused(removed(Here::Phone, true).into())
        );
        let id = format!("reply command=id node={} mesh={mesh}", "ab".repeat(32));
        assert_eq!(
            stands(&id),
            Standing::Refused(removed(Here::Phone, true).into())
        );
        // One whose admission fell may enter again.
        let fell = format!(r"removed mesh={mesh} words=this\x20box");
        assert_eq!(
            stands(&fell),
            Standing::Refused(removed(Here::Phone, false).into())
        );
        assert_eq!(stands(&entered), Standing::In(mesh.as_str().into()));
        assert_eq!(shown.entered, (3, Ok(())));
        assert_eq!(shown.node.as_deref(), Some(&*"ab".repeat(32)));
    }

    #[test]
    fn a_line_s_words_are_read_as_they_were_meant() {
        let line = r"reply command=enter refused=a\x20b\x5cx20\xzz\";
        assert_eq!(words(line, "refused").as_deref(), Some(r"a b\x20\xzz\"));
        assert_eq!(words(line, "mesh"), None);
    }

    /// What goes on for something that was left is not shown any more.
    #[test]
    fn only_what_was_asked_last_is_shown() {
        let node = Node::new(Here::Phone, Box::new(|| {}), Box::new(|_| {}));
        let first = node.begins(Standing::Joining(Step::Calls));
        assert!(node.goes(first, Some(Standing::Joining(Step::Enters))));
        node.leaves();
        assert!(!node.asks(first));
        assert!(!node.goes(first, Some(Standing::Refused("late".into()))));
        assert_eq!(node.state(false, false, 0).mesh, Standing::Unknown);
        let second = node.begins(Standing::Entering(None));
        assert!(!node.goes(first, None));
        assert_eq!(node.state(false, false, 0).mesh, Standing::Entering(None));
        assert!(node.goes(second, None));
    }
}
