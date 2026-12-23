//! A box, run: what a host is given, what it gives back, and the one call that builds the box and
//! runs it until an orderly stop ends (decisions 0051, 0053 and 0063).
//!
//! The host is given the box's [`Settings`], an [`Embedder`] (its components, how they become
//! machine code, its edge if it has one, and its [`Console`]) and the [`Inputs`] that its
//! [`Handle`]s feed from any thread. It gives back every console line through [`Console::say`],
//! once [`Ready`] through [`Console::ready`], and, when the box has stopped, whether it stopped in
//! order. Stats are console lines too: `host stats` in, `host stats ...` out.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::compile::{EngineSettings, Machine};
use crate::components::Components;
use crate::edge::Edge;
use crate::pace::Input;
use crate::way_out::Grant;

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
    /// The box meets its key's other places (decision 0067).
    pub meet: Option<Meet>,
    /// The box's sign-in device (decision 0091).
    pub sign_in: Option<bramble_box::SignIn>,
    /// When the box draws its system address, if its directory keeps none (decision 0089).
    pub system: crate::Draw,
}

/// The owner's app grant (decision 0077, a shortcut): its text, which the node alone reads, and
/// the line the console says of it at the start and to `host grant`, which the program words (the
/// host reads no grant: it is no place that decides access). Nor does [`run`] refuse a grant whose
/// prefix covers an app an out rule names (a grant never widens a rule): that check is the
/// program's to make before it starts the box, as `brambled` does.
#[derive(Clone, Debug)]
pub struct AppGrant {
    /// The grant, written whole (`app-grant 1 ...`).
    pub text: String,
    /// What the console says of it (`host app-grant app=... (a shortcut: decision 0077)`).
    pub line: String,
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
    pub machine: Rc<dyn Machine>,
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
        with.console.say(&g.line);
    }
    if let Some(line) = with.machine.note() {
        with.console.say(line);
    }
    let host = crate::fabric::host(
        settings.way_out.is_some(),
        &*with.machine,
        with.engine.as_ref(),
    )?;
    let parts = crate::fabric::load(&host, with.components, Rc::clone(&with.machine))?;
    let load = started.elapsed();
    let mut spec = crate::fabric::Spec {
        n: settings.n,
        dial: settings.dial.clone(),
        edges: with.edge.map_or(0, Edge::ports),
        dir: dir.clone(),
        seed: os_seed(),
        discovery: settings.discovery,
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
        meet: ground,
        sign_in: settings.sign_in.clone(),
        system: None,
    };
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
    )
}
