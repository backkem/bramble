//! A box, run: what a host is given, what it gives back, and the one call that builds the box and
//! runs it until an orderly stop ends (decisions 0051, 0053 and 0063).
//!
//! The host is given the box's [`Settings`], an [`Embedder`] (its components, how they become
//! machine code, its edge if it has one, and its [`Console`]) and the [`Inputs`] that its
//! [`Handle`]s feed from any thread. It gives back every console line through [`Console::say`],
//! once [`Ready`] through [`Console::ready`], and, when the box has stopped, whether it stopped in
//! order. Stats are console lines too: `host stats` in, `host stats ...` out.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::compile::{EngineSettings, Machine};
use crate::components::Components;
use crate::devenv::{Devenv, Part, opened};
use crate::edge::Edge;
use crate::files::Brought;
use crate::pace::Input;
use crate::way_out::Grant;
use bramble_name::Name;

/// What a box is: its directory, its number and what it is set to do.
pub struct Settings {
    /// The box's directory: its disks are directories in it. Made if it is not there.
    pub dir: PathBuf,
    /// The box's number, 1 to 99: its index (`N - 1`) and its host number on the hosts' one LAN
    /// (`N`).
    pub n: u8,
    /// The node's configured peers, as it dials them (`203.0.113.<M>:7000`).
    pub dial: Vec<String>,
    /// The node says itself on its LAN and hears the others (decision 0054).
    pub discovery: bool,
    /// The name the box gives itself for people to read (decision 0093): every member shows it
    /// beside the box's node id. `None` states nothing new: the box keeps the name it was given
    /// before, at a start or by [`Handle::rename`], and a new box has none. A name every member
    /// is told, so an embedder that gives the machine's own says so to its owner.
    pub name: Option<Name>,
    /// The box states that it is short of power (decision 0031): placement takes it last,
    /// for what the others are too few to hold or run. Only for a machine that is never the mesh's
    /// one lasting box.
    pub low_power: bool,
    /// Images beyond the tree's, `(image, value)`.
    pub images: Vec<(String, String)>,
    /// The box's way out and what the host grants it (decision 0067).
    pub way_out: Option<Grant>,
    /// The out side's one rule: the meeting device to this relay.
    pub relay: Option<String>,
    /// The owner's out rules, each written whole (decision 0074).
    pub allow: Vec<String>,
    /// The owner's app grant (decision 0077, a shortcut).
    pub grant: Option<AppGrant>,
    /// Certificate authorities the box's HTTP client trusts besides Mozilla's, as
    /// `app.bramble-http-client.roots` takes them.
    pub roots: Option<String>,
    /// The time zone its workbench is to have, by its name in the table of zones (`Europe/Brussels`), from who knows it
    /// better than `TZ` and `/etc/localtime` say it here: an Android has neither.
    pub zone: Option<String>,
    /// The box meets its key's other places (decision 0067).
    pub meet: Option<Meet>,
    /// The box's sign-in device (decision 0091).
    pub sign_in: Option<bramble_box::SignIn>,
    /// The box's workbench (decision 0096). The box runs before it is ready, and without it if it cannot be made
    /// ([`Console::making`]).
    pub workbench: Option<Workbench>,
    /// The devices beside it, at most [`bramble_box::MAX_BESIDE`] (decision 0096, section 5).
    pub beside: Vec<Beside>,
    /// When the box draws its system address, if its directory keeps none (decision 0089).
    pub system: crate::Draw,
    /// The port of this machine's loopback, `127.0.0.1` and `::1`, where a browser on it opens the
    /// mesh's apps, each at `http://<name>.localhost:<port>/` (decision 0092); 0 is any free one, which
    /// [`Overview::browser`](crate::overview::Overview::browser) says once it is open. `None`: no
    /// port. Any program on the machine reaches it, as any device of a LAN reaches a box there.
    pub localhost: Option<u16>,
    /// The host asks its node how its mesh stands and gives it to [`Console::overview`].
    pub overview: bool,
}

/// The owner's app grant (decision 0077, a shortcut): its text, which the node alone reads: the
/// host is no place that decides access, and repeats it on the console. Nor does [`run`] refuse a grant whose
/// prefix covers an app an out rule names (a grant never widens a rule): that check is the
/// program's to make before it starts the box, as `brambled` does.
#[derive(Clone, Debug)]
pub struct AppGrant {
    /// The grant, written whole (`app-grant 1 ...`).
    pub text: String,
}

impl AppGrant {
    /// What the console says of it at the start and to `host grant`.
    pub(crate) fn line(&self) -> String {
        let fields = self.text.strip_prefix("app-grant 1 ").unwrap_or(&self.text);
        format!("host app-grant {fields} (a shortcut: decision 0077)")
    }
}

/// A device the box's owner brings to work at (decision 0096). Its home is on the box's disk
/// (`<dir>/workbench/`), so that another version of it, in a directory of its own, goes on where
/// this one stopped.
#[derive(Clone, Debug)]
pub struct Workbench {
    /// What its owner names: a directory with its component, `workbench.wasm`, and `files/`, which it reads
    /// and nothing writes; or one file that is all of it (decision 0119).
    pub from: PathBuf,
    /// The port its owner's browser opens the box's pages at, if not [`Settings::localhost`]'s: one forwarded
    /// from another machine.
    pub opened_at: Option<u16>,
    /// Started shut (decision 0096, section 7): it may connect to nothing until its owner opens it.
    pub shut: bool,
    /// The box is an app's, which opens the workbench's page: whoever is refused there is told so, and of no command.
    pub of_an_app: bool,
}

/// A workbench, its files found: where its component is, its files, and what it says of itself if it is one
/// file.
#[derive(Clone, Debug)]
pub(crate) struct Bench {
    pub(crate) component: Part,
    pub(crate) files: Brought,
    pub(crate) says: Option<crate::devenv::Workbench>,
}

impl Workbench {
    /// What there is of it, or why it is no workbench, in `brambled`'s words.
    pub(crate) fn open(&self) -> Result<Bench, String> {
        let shown = |e: String| format!("--workbench {}: {e}", self.from.display());
        if self.from.is_file() {
            let (says, component, inside) = opened(&self.from).map_err(shown)?;
            return Ok(Bench {
                component,
                files: Brought::Inside(inside),
                says: Some(says),
            });
        }
        let (component, files) = (self.from.join("workbench.wasm"), self.from.join("files"));
        if !component.is_file() || !files.is_dir() {
            return Err(shown(
                "a workbench's file is needed, or a directory with `workbench.wasm` and `files/`"
                    .to_owned(),
            ));
        }
        Ok(Bench {
            component: Part::open(&component).map_err(shown)?,
            files: Brought::Folder(files),
            says: None,
        })
    }
}

/// A device its owner brings for the workbench to use (decision 0096, section 5): the workbench
/// reaches its one port, through its node, as `<name>`. What lasts of it is on the box's disk
/// (`<dir>/beside-<name>/`).
#[derive(Clone, Debug)]
pub struct Beside {
    /// Its name, as [`bramble_box::Beside::name`] says one is.
    pub name: String,
    /// What its owner names: a directory with its component, `device.wasm`, `files/`, which it reads
    /// and nothing writes, and `port`, the number of the port it serves on; or a development
    /// environment's one file (decision 0117), which says its port itself.
    pub from: PathBuf,
}

/// A device beside the workbench, its files found: what the box is told of it, where its component is,
/// its files, and what it says of itself if it is a development environment.
#[derive(Clone, Debug)]
pub(crate) struct Brings {
    pub(crate) device: bramble_box::Beside,
    pub(crate) component: Part,
    pub(crate) files: Brought,
    pub(crate) devenv: Option<Devenv>,
}

impl Beside {
    /// What there is of it, or why it is no such device, in `brambled`'s words.
    pub(crate) fn open(&self) -> Result<Brings, String> {
        let shown = format!("--beside {}={}", self.name, self.from.display());
        let brings = if self.from.is_file() {
            let (devenv, component, inside) =
                crate::devenv::open(&self.from).map_err(|e| format!("{shown}: {e}"))?;
            Brings {
                device: bramble_box::Beside {
                    name: self.name.clone(),
                    port: devenv.port,
                },
                component,
                files: Brought::Inside(inside),
                devenv: Some(devenv),
            }
        } else {
            let (component, files) = (self.from.join("device.wasm"), self.from.join("files"));
            if !component.is_file() || !files.is_dir() {
                return Err(format!(
                    "{shown}: a development environment's file is needed, or a directory with \
                     `device.wasm`, `files/` and `port`"
                ));
            }
            let port = std::fs::read_to_string(self.from.join("port"));
            let port = port.ok().and_then(|text| text.trim_end().parse().ok());
            let port = port.ok_or_else(|| format!("{shown}: `port` holds no port's number"))?;
            Brings {
                device: bramble_box::Beside {
                    name: self.name.clone(),
                    port,
                },
                component: Part::open(&component).map_err(|e| format!("{shown}: {e}"))?,
                files: Brought::Folder(files),
                devenv: None,
            }
        };
        brings.device.check().map_err(|e| e.to_string())?;
        Ok(brings)
    }
}

/// The devices beside the workbench of `settings`: those it names, and one for each development
/// environment installed in the box that is not named so already. One that cannot be used is said and
/// left out: what somebody installed does not keep the box from starting.
fn beside(settings: &Settings, console: &dyn Console) -> Result<Vec<Brings>, String> {
    let mut all: Vec<Brings> =
        (settings.beside.iter().map(Beside::open)).collect::<Result<_, _>>()?;
    if settings.workbench.is_none() {
        return Ok(all);
    }
    for found in crate::devenv::installed(&settings.dir) {
        let opened = found.and_then(|i| {
            let name = i.devenv.name;
            if all.iter().any(|b| b.device.name == name) {
                return Err(format!("{name}: one of this name was given with --beside"));
            }
            if all.len() >= bramble_box::MAX_BESIDE {
                return Err(format!("{name}: the box has {} already", all.len()));
            }
            Beside { name, from: i.file }.open()
        });
        match opened {
            Ok(brings) => all.push(brings),
            Err(why) => console.say(&format!("host devenv-left-out reason={why:?}")),
        }
    }
    for b in &all {
        if let Some(d) = &b.devenv {
            console.say(&format!(
                "host devenv name={} mark={} version={:?}",
                b.device.name, d.mark, d.version
            ));
        }
    }
    Ok(all)
}

/// Where a box meets (decision 0067, section 11.9).
pub struct Meet {
    /// The relay's URL; the settings' `relay` must be the same.
    pub relay: String,
    /// The STUN server its peers ask besides the uplink (section 11.10).
    pub stun: Option<bramble_box::Stun>,
}

impl Settings {
    /// Refuses settings no box may start with, in `brambled`'s words: a number out of 1 to 99, a
    /// meeting without its relay or a way out, and a sign-in device without a way out. [`run`]
    /// refuses them first; a program may call this sooner, to refuse them where it refuses its
    /// own arguments.
    pub fn check(&self) -> Result<(), String> {
        // The box's address on the hosts' shared LAN: given by the owner until a component owns
        // the address plan (decision 0053, question 4, assumed).
        if !(1..=99).contains(&self.n) {
            return Err("--box: 1 to 99".to_owned());
        }
        if let Some(meet) = &self.meet
            && (self.relay.as_ref() != Some(&meet.relay) || self.way_out.is_none())
        {
            return Err("--meet names the relay and needs a way out".to_owned());
        }
        // The sign-in device asks its edge for a tunnel: a box without a way out has none (0091).
        if self.sign_in.is_some() && self.way_out.is_none() {
            return Err("--sign-in needs a way out: give --way-out too".to_owned());
        }
        if let Some(w) = &self.workbench {
            if self.way_out.is_none() {
                return Err("--workbench needs a way out: give --way-out too".to_owned());
            }
            w.open()?;
        }
        if !self.beside.is_empty() && self.workbench.is_none() {
            return Err("--beside needs a workbench to use it: give --workbench too".to_owned());
        }
        for device in &self.beside {
            device.open()?;
        }
        Ok(())
    }
}

/// Where a host's console lines go, and what hears that the box is ready.
pub trait Console {
    /// One line of the console, as the node or the host wrote it.
    fn say(&self, line: &str);

    /// The box is built and its loop is about to run. An `Err` stops the box before it runs,
    /// and [`run`] returns it.
    fn ready(&self, ready: &Ready) -> Result<(), String>;

    /// How far a device its owner brought is with being made ready, beside a box that runs: called between two steps of
    /// the box's loop, so it must not wait. The console's line of it (`host making ...`) was said before.
    fn making(&self, making: &crate::Making) {
        let _ = making;
    }

    /// How the mesh stands, whole, each time it is another than before, with
    /// [`Settings::overview`] on: called between two steps of the box's loop, so it must not wait.
    fn overview(&self, overview: &crate::Overview) {
        let _ = overview;
    }
}

/// What a host says of a box once it is built.
pub struct Ready {
    /// How long making the engine and reading and compiling the switch and the node took.
    pub load: Duration,
    /// What the box's catalog read: `name=<bytes>`, or `name=none` for a file that is not there.
    pub catalog: Vec<String>,
    /// How the components became machine code, as the console says it
    /// (`compile-cache=... compiled=<n> cached=<n>`).
    pub machine: String,
    /// The box's directory held no node state: no mesh holds it yet.
    pub new_box: bool,
}

/// What a host runs a box with, for the whole run.
pub struct Embedder<'a> {
    /// Where the components are read from, checked against their manifest.
    pub components: &'a Components,
    /// How a component becomes machine code: the host's [`Compiler`](crate::Compiler), or the
    /// embedder's own.
    pub machine: Arc<dyn Machine>,
    /// The embedder's settings of the engine, if any: what its machine code was compiled for.
    pub engine: Option<EngineSettings>,
    /// The tunnel of frames to other hosts, if the box has one.
    pub edge: Option<&'a Edge>,
    /// The console.
    pub console: &'a dyn Console,
}

/// The inputs of one run: what its [`Handle`]s send.
pub struct Inputs {
    receiver: Receiver<Input>,
    sender: Sender<Input>,
}

/// A way into a running box, from any thread: a line, a visitor's bytes, a stop. Each says
/// `false` once the box has stopped.
#[derive(Clone)]
pub struct Handle(pub(crate) Sender<Input>);

impl Inputs {
    /// A run's inputs, and the first handle to them.
    pub fn new() -> (Inputs, Handle) {
        let (sender, receiver) = mpsc::channel();
        (
            Inputs {
                receiver,
                sender: sender.clone(),
            },
            Handle(sender),
        )
    }
}

impl Handle {
    /// A line for the node, or `host <command>`.
    pub fn line(&self, line: String) -> bool {
        self.0.send(Input::Line(line)).is_ok()
    }

    /// The box's name for people is `name` from now on, or none (decision 0093): its mesh is told,
    /// and it keeps it over a stop. [`Settings::name`], if given, wins at the next start. For a box
    /// in no mesh yet, type it before the `enter` it joins by: it is kept with the first facts the
    /// box writes as a member.
    pub fn rename(&self, name: Option<&Name>) -> bool {
        self.line(crate::name::name_line(name))
    }

    /// The box leaves its mesh for good, as `ctl leave --for-good` (decision 0081, section 6): it
    /// takes back its own membership, a record its mesh keeps, and its key can never be a member
    /// again. The node answers `reply command=leave`, with `refused=` and why if it did not, and
    /// says `removed ...` once it holds the record. A box linked to no other then is, to the
    /// others, one that went down: the record reaches them only over a link. Give it a moment
    /// before [`Handle::stop`]; then [`forget`](crate::forget()) makes the directory a new
    /// box's.
    pub fn leave_for_good(&self) -> bool {
        self.line("leave for-good".to_owned())
    }

    /// Has the box make the code of the workbench `from` ready beside what it does, in the place of one asked for before; `None`
    /// gives that one up. The box goes on with the workbench it has: the next box of this directory starts with the new one
    /// at once, where one with the old engine's settings and compile cache would first have to make it. How far it is
    /// comes by [`Console::making`], with [`Making::next`](crate::Making::next); [`Step::Failed`](crate::Step::Failed)
    /// for what is no workbench. With a [`Machine`] that keeps nothing it is said to be ready at once.
    pub fn makes(&self, from: Option<PathBuf>) -> bool {
        self.0.send(Input::Makes(from)).is_ok()
    }

    /// Bytes for the visitor's stdin as they are (`host visit-frame`).
    pub fn visit(&self, bytes: Vec<u8>) -> bool {
        self.0.send(Input::Visit(bytes)).is_ok()
    }

    /// An orderly stop, as `host quit` (decision 0063): the node says `leave` first; a second
    /// stop meanwhile ends the box at once.
    pub fn stop(&self) -> bool {
        self.0.send(Input::Stop).is_ok()
    }

    /// The owner's input ended: an orderly stop, as `host quit`.
    pub fn closed(&self) -> bool {
        self.0.send(Input::Closed).is_ok()
    }
}

/// 64 bits from the operating system's randomness, through the standard library's hash keys:
/// the network's root seed, for the streams the network derives for itself. The devices' random
/// bytes do not come from it but from the operating system (`system_random`, decision 0053).
fn os_seed() -> u64 {
    use std::hash::BuildHasher as _;
    std::collections::hash_map::RandomState::new().hash_one(std::process::id())
}

/// Builds the box of `settings` and runs it until an orderly stop ends. In this order: refuses
/// the settings ([`Settings::check`]), makes the box's directory, refuses a secret, a lease or a
/// sign-in others can read (`secrets::check`), says what a box that meets says and the app grant,
/// builds the box, calls [`Console::ready`] and runs the loop. `Err` names what refused the box,
/// or says that the box stopped because it could not work.
pub fn run(settings: &Settings, with: &Embedder<'_>, inputs: Inputs) -> Result<(), String> {
    settings.check()?;
    let dir = &settings.dir;
    std::fs::create_dir_all(dir).map_err(|e| format!("making {}: {e}", dir.display()))?;
    crate::secrets::check(dir)?;
    let started = Instant::now();

    // A box that meets: its ground, and the words a person reads before anything leaves.
    let ground = match &settings.meet {
        Some(meet) => {
            let ground = crate::meet::ground(dir)?;
            for line in crate::meet::said(&meet.relay, meet.stun.as_ref()) {
                with.console.say(&line);
            }
            if let Some(waiting) = crate::meet::waiting(dir) {
                with.console.say(&waiting);
            }
            Some(ground)
        }
        None => None,
    };
    if let Some(g) = &settings.grant {
        with.console.say(&g.line());
    }
    if let Some(line) = with.machine.note() {
        with.console.say(line);
    }
    let bench = match &settings.workbench {
        Some(w) => Some((w.clone(), w.open()?)),
        None => None,
    };
    if let Some((_, Bench { says: Some(b), .. })) = &bench {
        let (name, version) = (&b.name, &b.version);
        (with.console).say(&format!("host workbench name={name} version={version:?}"));
    }
    let host = crate::fabric::host(
        settings.way_out.is_some() || settings.localhost.is_some(),
        &*with.machine,
        with.engine.as_ref(),
    )?;
    let parts = crate::fabric::load(&host, with.components, Arc::clone(&with.machine))?;
    let load = started.elapsed();
    let mut spec = crate::fabric::Spec {
        n: settings.n,
        dial: settings.dial.clone(),
        edges: with.edge.map_or(0, Edge::ports),
        dir: dir.clone(),
        seed: os_seed(),
        discovery: settings.discovery,
        name: settings.name.as_ref().map(ToString::to_string),
        low_power: settings.low_power,
        images: settings.images.clone(),
        // The STUN server is granted with the rest (an address: that address and port alone).
        way_out: settings.way_out.clone().map(|mut g| {
            g.stun = settings.meet.as_ref().and_then(|m| m.stun.clone());
            g
        }),
        relay: settings.relay.clone(),
        allow: settings.allow.clone(),
        grant: settings.grant.clone(),
        roots: settings.roots.clone(),
        zone: crate::zone::of_this_machine(settings.zone.as_deref()),
        meet: ground,
        sign_in: settings.sign_in.clone(),
        workbench: None,
        beside: beside(settings, with.console)?,
        system: None,
        localhost: match settings.localhost {
            Some(0) => Some(crate::way_out::free_port()?),
            port => port,
        },
    };
    if let Some((w, bench)) = bench {
        let opened_at = w.opened_at.or(spec.localhost);
        let key = crate::WorkbenchKey::at_start(dir, opened_at, spec.localhost)?;
        spec.workbench = Some((w, bench, key.key));
    }
    // A directory with no node state yet is a new box: no mesh holds it.
    let new_box = !dir.join("state").is_dir();
    spec.system = crate::system::drawn(dir, settings.system, new_box)?;
    let mut box_ = crate::fabric::build(&host, &parts, &spec)?;
    with.console.ready(&Ready {
        load,
        catalog: box_.catalog.clone(),
        machine: with.machine.said(),
        new_box,
    })?;
    crate::pace::run(
        &mut box_,
        with.edge,
        with.console,
        &inputs.receiver,
        &inputs.sender,
        crate::wall::system,
        crate::overview::View::new(settings.overview, settings.localhost.is_some()),
    )
}
