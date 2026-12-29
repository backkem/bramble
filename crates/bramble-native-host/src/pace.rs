//! Pacing: the network's virtual time follows the host's monotonic clock (decision 0051).
//!
//! The loop runs the network up to *now* (nanoseconds since the host started), sends what the
//! transmit hook put in the outbox, prints what the node said, and then waits for the network's
//! next event or the next input, whichever comes first. Inputs (a frame from a peer, a line from
//! the owner) are placed at the start of the instant the loop wakes at. Virtual time never runs
//! ahead of the wall clock; while the devices compute it falls behind, and catches up at the next
//! step.
//!
//! **A device that always computes** (a workbench's, decision 0096) shares the box's one thread by
//! turns: the network is given the machine's clock (`Network::set_turn_clock`), and a step takes at
//! most one turn of each device. So a step is as long as those that compute take for one turn each,
//! however much time it makes up for; the box keeps the machine's time, and nothing is held back that
//! could compute. How long a turn is, is the device's own (a workbench's settings, `--quantum`).
//!
//! **At rest** a box must let its machine sleep (decision 0110): the loop makes a step for an
//! event that is due or an input, and for nothing else. It waits by the input channel's own
//! timeout, one wait and no thread beside it, which an event that was put off or taken back never
//! wakes. Where that timeout is as coarse as the system's timer (up to 16 ms late on Windows,
//! where a sleeping thread is about a millisecond late; 0051, section 2), the last [`COARSE`]
//! before the event are slept by a thread, which then sends a tick; a tick for an event that was
//! put off meanwhile makes no step. What a device wakes of itself during a step is part of that
//! step (`way_out::Woken`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, PoisonError};
use std::task::Waker;
use std::time::{Duration, Instant, SystemTime};

use bramble_box::WORKBENCH;
use wasmnet_host::sim::{Op, Placement};
use wasmnet_host::wasmtime::Engine;
use wasmnet_host::{CoreModules, Nanos, Record, Stream};

use crate::app_lines::AppLines;
use crate::compile::Machine;
use crate::edge::Edge;
use crate::fabric::{Entry, Fabric};
use crate::host::{Bench, Console, Workbench};
use crate::making::{Maker, Making, Said, Step};
use crate::outdated::Outdated;
use crate::overview::{Heard, View};
use crate::wall::Watch;
use crate::way_out::Woken;

/// Something for the loop: from the edge's thread, the console's or a timer's.
pub(crate) enum Input {
    /// A frame from the peer of edge port `.0`.
    Frame(usize, Vec<u8>),
    /// A line from the owner: a line for the node, or `host <command>`.
    Line(String),
    /// Bytes for the visitor's stdin as they are (`host visit-frame`, `ctl`).
    Visit(Vec<u8>),
    /// The owner's input ended: stop.
    Closed,
    /// A signal to stop (`signals`: Ctrl-C, Ctrl-Break; SIGINT, SIGTERM, SIGHUP): stop, as
    /// `host quit` does.
    Stop,
    /// A datagram from an address that is no peer, or a failed receive.
    Stray,
    /// The thread that slept until `.0` woke ([`Timer`]).
    Tick(Instant),
    /// A line of the host's own for the console: a peer heard or forgotten (decision 0054).
    Say(String),
    /// The network's outside waker: a device's socket answered on another thread (decision
    /// 0067, `way_out::Woken`).
    Woken,
    /// How far what the box's owner brought is with being made machine code.
    Making(Box<Said>),
    /// The owner's: this workbench is made ready for the box's next start, in the place of one asked for before; or
    /// that one is given up.
    Makes(Option<PathBuf>),
}

/// What the loop counted, for `host stats`.
#[derive(Default)]
struct Stats {
    steps: u64,
    timer_wakes: u64,
    input_wakes: u64,
    frames_in: u64,
    frames_out: u64,
    send_failed: u64,
    stray: u64,
}

impl Stats {
    fn line(&self, up: Duration) -> String {
        format!(
            "host stats up-ms={} steps={} timer-wakes={} input-wakes={} frames-in={} \
             frames-out={} send-failed={} stray={}",
            up.as_millis(),
            self.steps,
            self.timer_wakes,
            self.input_wakes,
            self.frames_in,
            self.frames_out,
            self.send_failed,
            self.stray,
        )
    }
}

/// After the node answers `leave`, how long the host goes on before it exits: the word is in the
/// outbox at the step of the reply and leaves at once; the rest is room for the links' own
/// acknowledgements, and for a frame lost on the way to be sent again, while a stop stays prompt.
const LEAVE_GRACE: Duration = Duration::from_millis(500);
/// How long a stop waits for the node's answer to `leave` at most.
const LEAVE_MOST: Duration = Duration::from_secs(2);

/// After the node is told `close`, how long the host goes on before it exits: the ends of the
/// links leave at once, and this is room for one round trip, so that the other box's own end is
/// taken too.
const CLOSE_GRACE: Duration = Duration::from_millis(100);

/// How long a stop waits at most for the workbench and the devices beside it to save what changed
/// of what they keep: a home of a gigabyte that no look has seen yet, read and written.
const SAVE_MOST: Duration = Duration::from_secs(180);

/// An orderly stop under way (decision 0063): since when, when the node answered `leave`, and when
/// it was told `close`.
struct Stopping {
    since: Instant,
    replied: Option<Instant>,
    closed: Option<Instant>,
    /// The devices that still save what they keep (decision 0096), and how many bytes each last
    /// said are left.
    saving: BTreeMap<String, u64>,
}

impl Stopping {
    /// Of a box whose devices `saving` were told `leave` as well.
    fn new(now: Instant, saving: impl IntoIterator<Item = String>) -> Self {
        Self {
            since: now,
            replied: None,
            closed: None,
            saving: saving.into_iter().map(|d| (d, 0)).collect(),
        }
    }

    /// A device journalled `kind`: whether it still saves what it keeps, and how much is left.
    fn heard(&mut self, device: &str, kind: &str, fields: &[(String, String)]) {
        match kind {
            "home-saving" => {
                let left = fields.iter().find(|(k, _)| k == "left");
                if let (Some((_, left)), Some(of)) = (left, self.saving.get_mut(device)) {
                    *of = left.parse().unwrap_or(0);
                }
            }
            "home-saved" | "home-not-saved" | "device-crashed" => {
                self.saving.remove(device);
            }
            _ => {}
        }
    }

    /// What a stop at its bound did not wait for: a line for each device that was still saving.
    fn unsaved(&self) -> Vec<String> {
        (self.saving.iter())
            .map(|(device, left)| format!("host stopped-unsaved device={device} left={left}"))
            .collect()
    }

    /// When what is under way is over: the time to leave, or to close.
    fn next(&self) -> Instant {
        match (self.closed, self.replied) {
            (Some(closed), _) => closed + CLOSE_GRACE,
            (None, Some(replied)) => (replied + LEAVE_GRACE).min(self.since + LEAVE_MOST),
            (None, None) => self.since + LEAVE_MOST,
        }
    }

    /// Whether the node is to be told `close` now: once.
    fn closes(&mut self, now: Instant) -> bool {
        let closes = self.closed.is_none() && now >= self.next();
        if closes {
            self.closed = Some(now);
        }
        closes
    }

    fn done(&self, now: Instant) -> bool {
        self.closed.is_some()
            && now >= self.next()
            && (self.saving.is_empty() || now >= self.since + SAVE_MOST)
    }

    /// How long the loop may wait for an input before it looks again.
    fn wait(&self, now: Instant) -> Duration {
        let step = Duration::from_millis(20);
        let left = self.next().saturating_duration_since(now);
        if left.is_zero() { step } else { left.min(step) }
    }
}

/// The devices beside the workbench that are started again after a crash (decision 0117): one that
/// stands still without them waits for them, and nobody is at the box to start it. The first time
/// after [`AGAIN_FIRST`], and after twice as long each time it crashes again within [`AGAIN_CALM`]
/// of its last start, at most [`AGAIN_MOST`], so that one that dies at once does not keep the box busy.
#[derive(Default)]
struct Again(BTreeMap<String, (Duration, Duration)>);

const AGAIN_FIRST: Duration = Duration::from_secs(1);
const AGAIN_MOST: Duration = Duration::from_secs(120);
const AGAIN_CALM: Duration = Duration::from_secs(60);

impl Again {
    /// `device` crashed at `now`, since the run began: how long until it is started again.
    fn crashed(&mut self, device: &str, now: Duration) -> Duration {
        let last = self.0.get(device);
        let pause = match last {
            Some((pause, start)) if now < *start + AGAIN_CALM => (*pause * 2).min(AGAIN_MOST),
            _ => AGAIN_FIRST,
        };
        self.0.insert(device.to_owned(), (pause, now + pause));
        pause
    }
}

/// How late a channel's own timeout may come: more than one tick of Windows' timer (15.6 ms).
const COARSE: Duration = if cfg!(windows) {
    Duration::from_millis(20)
} else {
    Duration::ZERO
};

/// What waiting for the next input gave.
enum Received {
    Input(Input),
    /// The event waited for is due.
    Due,
    /// Nothing, in the time a stop under way waits at most.
    Quiet,
    /// Every sender is gone.
    Closed,
}

/// The wait for the next event or input.
struct Timer {
    /// Into the inputs waited on, for the thread that sleeps the last [`COARSE`].
    ticks: Sender<Input>,
    /// When the earliest thread still asleep wakes.
    asleep: Option<Instant>,
}

impl Timer {
    /// A tick of the thread that slept until `due` was taken.
    fn ticked(&mut self, due: Instant) {
        if self.asleep == Some(due) {
            self.asleep = None;
        }
    }

    /// Sleeps the rest of the time until `at` on a thread, unless one wakes before then: the wait
    /// looks at the time again at every tick.
    fn arm(&mut self, at: Instant) {
        if self.asleep.is_none_or(|a| a > at) {
            self.asleep = Some(at);
            let ticks = self.ticks.clone();
            std::thread::spawn(move || {
                std::thread::sleep(at.saturating_duration_since(Instant::now()));
                let _ = ticks.send(Input::Tick(at));
            });
        }
    }

    /// The next input, or that the event at `at` is due, whichever comes first; while a stop is
    /// under way, waiting no longer than it allows.
    fn receive(
        &mut self,
        inputs: &Receiver<Input>,
        at: Option<Instant>,
        stopping: Option<&Stopping>,
    ) -> Received {
        let most = stopping.map(|s| {
            let now = Instant::now();
            now + s.wait(now)
        });
        loop {
            let now = Instant::now();
            let left = |until: Instant| until.saturating_duration_since(now);
            if at.is_some_and(|a| left(a).is_zero()) {
                return Received::Due;
            }
            if most.is_some_and(|m| left(m).is_zero()) {
                return Received::Quiet;
            }
            // The event's last stretch is left to a thread, where the channel's timeout is coarse.
            let event = at.and_then(|a| {
                let far = left(a).checked_sub(COARSE).filter(|d| !d.is_zero());
                if far.is_none() {
                    self.arm(a);
                }
                far
            });
            let got = match [event, most.map(left)].into_iter().flatten().min() {
                Some(d) => inputs.recv_timeout(d),
                None => inputs.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match got {
                Ok(Input::Tick(due)) => self.ticked(due),
                Ok(input) => return Received::Input(input),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Received::Closed,
            }
        }
    }
}

/// The thread that makes what the owner brought, begun when there is something for it.
fn maker_of<'m>(
    maker: &'m mut Option<Maker>,
    with: (&Engine, &Arc<dyn Machine>),
    to: &Sender<Input>,
) -> Result<&'m mut Maker, String> {
    let there = match maker.take() {
        Some(maker) => maker,
        None => Maker::new(with.0.clone(), Arc::clone(with.1), to.clone())?,
    };
    Ok(maker.insert(there))
}

/// A console line as typed: without trailing white space, and without the byte order mark that
/// Windows PowerShell puts before what it pipes to a program when its output encoding is UTF-8
/// with one (`"host quit" | brambled ctl <dir>`; decision 0066).
fn typed(line: &str) -> &str {
    let line = line.trim_end();
    line.strip_prefix('\u{feff}').unwrap_or(line)
}

/// Runs the box until the owner's input ends, says `host quit`, or a signal says stop. A stop is
/// orderly (decision 0063): the node is told `leave`, so that the other boxes see it `down` at
/// once and cover for its copies; [`LEAVE_GRACE`] after its answer ([`LEAVE_MOST`] at most) it is
/// told `close`, so that no link of this run is left at another box; and the host exits
/// [`CLOSE_GRACE`] later, once the workbench and the devices beside it, told `leave` too, have saved
/// what changed of what they keep ([`SAVE_MOST`] at most; decision 0096). A second stop meanwhile exits at once. `ticks` is a
/// sender into `inputs`, for the timers.
pub(crate) fn run(
    fabric: &mut Fabric<'_>,
    edge: Option<&Edge>,
    console: &dyn Console,
    inputs: &Receiver<Input>,
    ticks: &Sender<Input>,
    real_wall: fn() -> Option<Duration>,
    mut view: View,
) -> Result<(), String> {
    let start = Instant::now();
    let elapsed =
        move || -> Nanos { u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX) };
    fabric.network.set_turn_clock(Some(Box::new(elapsed)));
    let mut timer = Timer {
        ticks: ticks.clone(),
        asleep: None,
    };
    let mut stats = Stats::default();
    let mut journal = 0usize;
    let mut pending: Vec<Input> = Vec::new();
    let mut stopping: Option<Stopping> = None;
    // Those that keep something, and say at their start what they found of it.
    let mut keeps = BTreeSet::new();
    // The devices that crashed: nothing is waited for from them.
    let mut crashed = BTreeSet::new();
    // Those of them that start again.
    let mut again = Again::default();
    // What the fabric could not do for one of the box's own devices: the box stops, and says so
    // (decision 0067, section 11.9).
    let mut broken: Option<String> = None;
    // What its apps write, within its bounds (`app_lines`).
    let mut apps = AppLines::new(&fabric.segment, fabric.n);
    // Which of its apps' machine code a later version took the place of.
    let mut outdated = Outdated::default();
    // The box's wall clock kept up with the machine's (`wall`).
    let mut watch = Watch::default();
    // What its owner brought is made machine code beside the box (`making`), and one that is to come after a stop.
    let mut maker = None;
    let (engine, machine) = (fabric.host.engine().clone(), Arc::clone(&fabric.compiler));
    for (device, part) in std::mem::take(&mut fabric.brought) {
        let modules = fabric.host.core_modules().clone();
        maker_of(&mut maker, (&engine, &machine), ticks)?.order(&device, false, part, modules);
    }
    let mut next: Option<u64> = None;
    // What was heard of it since the last step.
    let mut made: Vec<Making> = Vec::new();
    // With the host's sockets granted, the loop also wakes when one of them answers.
    let woken = fabric.sockets.then(|| Woken::new(ticks.clone()));
    if let Some(w) = &woken {
        fabric
            .network
            .set_outside_waker(Some(Waker::from(Arc::clone(w))));
    }

    loop {
        let mut visits = Vec::new();
        #[cfg(feature = "probe")]
        let mut probes = Vec::new();
        let net = &mut fabric.network;
        let t = elapsed().max(net.now() + 1);
        // The clocks compared before the devices are handed anything of this step: a step is placed
        // at the instant after now, before this step's inputs and timers (wasmnet's wall step).
        let boxes = net.clock().wall_now() + Duration::from_nanos(t.saturating_sub(net.now()));
        let seen = watch.at(real_wall(), boxes);
        if let Some(by) = seen.step {
            let now = net.now();
            net.add_op(Op::wall_step(by), Placement::StartOf(now + 1))
                .map_err(|e| format!("a wall step: {e}"))?;
        }
        if let Some(line) = seen.line {
            console.say(&line);
        }
        let mut quit = false;
        let mut now_stop = false;
        for input in pending.drain(..) {
            match input {
                Input::Making(said) => {
                    let Said {
                        order,
                        making,
                        made: has,
                    } = *said;
                    // What was given up may have been on its way.
                    if maker.as_ref().is_none_or(|m: &Maker| !m.wants(order)) {
                        continue;
                    }
                    if let Some((component, line)) = has {
                        console.say(&line);
                        if !making.next {
                            let entry = Entry::Compiled(component);
                            let mut entries = fabric.entries.borrow_mut();
                            entries.insert(making.device.clone(), entry);
                        }
                    }
                    made.push(making);
                }
                Input::Makes(file) => {
                    if let (Some(maker), Some(order)) = (&mut maker, next.take()) {
                        maker.gives_up(order);
                    }
                    let Some(from) = file else { continue };
                    let bench = Workbench {
                        from,
                        opened_at: None,
                        shut: false,
                        of_an_app: false,
                    };
                    let step = match bench.open() {
                        Err(why) => Step::Failed(why),
                        // Nothing would be left of it.
                        Ok(_) if !machine.keeps() => Step::Ready,
                        Ok(Bench { component, .. }) => {
                            let maker = maker_of(&mut maker, (&engine, &machine), ticks)?;
                            let modules = CoreModules::new();
                            next = Some(maker.order(WORKBENCH, true, component, modules));
                            continue;
                        }
                    };
                    let device = WORKBENCH.to_owned();
                    made.push(Making {
                        device,
                        next: true,
                        step,
                    });
                }
                Input::Line(line) if typed(&line).starts_with("host make ") => {
                    let file = typed(&line).trim_start_matches("host make ");
                    let file = (file != "nothing").then(|| PathBuf::from(file));
                    let _ = ticks.send(Input::Makes(file));
                }
                Input::Woken => {
                    if let Some(w) = &woken {
                        w.taken();
                    }
                    net.woken_outside();
                }
                Input::Line(line)
                    if typed(&line)
                        .split(' ')
                        .take(3)
                        .eq(["host", "visit", "owner"]) =>
                {
                    // The owner's key never reaches the box (decision 0072, part B): the tools
                    // that write as the owner sign their requests themselves.
                    console.say("host visit-failed reason=\"the owner's key is not for the box: ctl image and ctl put sign their own requests\"",
                    );
                }
                Input::Line(line) if typed(&line).starts_with("host visit ") => {
                    let line = typed(&line).strip_prefix("host visit ").unwrap_or("");
                    visits.push(format!("{line}\n").into_bytes());
                }
                Input::Visit(bytes) => visits.push(bytes),
                #[cfg(feature = "probe")]
                Input::Line(line) if typed(&line).starts_with("host probe") => {
                    probes.push(typed(&line).trim_start_matches("host probe").to_owned());
                }
                Input::Frame(k, bytes) => {
                    let Some(&from) = fabric.edges.get(k) else {
                        continue;
                    };
                    stats.frames_in += 1;
                    net.add_op(Op::inject(from, bytes), Placement::StartOf(t))
                        .map_err(|e| format!("injecting a frame: {e}"))?;
                }
                Input::Line(line) => match typed(&line) {
                    "host quit" => quit = true,
                    // The box's app grant, for the owner's `ctl made` (decision 0077).
                    "host grant" => console.say(&fabric.grant),
                    "host stats" => {
                        console.say(&format!(
                            "{} {}{}",
                            stats.line(start.elapsed()),
                            fabric.compiler.said(),
                            fabric
                                .host
                                .cache_stats()
                                .map_or_else(String::new, |s| format!(
                                    " supplied-compiled={} supplied-cached={}",
                                    s.misses, s.hits
                                ))
                        ));
                        // What the node and the box's own devices spent: the peak instant is
                        // what has to fit in each one's fuel per instant.
                        for (device, cost) in net.costs() {
                            if fabric.own.holds(&device) {
                                console.say(&format!(
                                    "host cost device={device} fuel={} peak={} per-instant={}",
                                    cost.fuel,
                                    cost.peak_fuel,
                                    crate::fabric::FUEL_PER_INSTANT
                                ));
                            }
                        }
                    }
                    "" => {}
                    line => {
                        view.typed(line);
                        net.add_op(
                            Op::stdin_named(fabric.node.clone(), format!("{line}\n").into_bytes()),
                            Placement::StartOf(t),
                        )
                        .map_err(|e| format!("a line for the node: {e}"))?;
                    }
                },
                Input::Closed | Input::Stop => quit = true,
                Input::Stray => stats.stray += 1,
                Input::Say(line) => console.say(&line),
                Input::Tick(due) => timer.ticked(due),
            }
        }

        if quit {
            if stopping.is_some() {
                now_stop = true;
            } else {
                net.add_op(
                    Op::stdin_named(fabric.node.clone(), b"leave\n".to_vec()),
                    Placement::StartOf(t),
                )
                .map_err(|e| format!("a line for the node: {e}"))?;
                // What changed since the last look at what they keep is saved now. A development environment
                // without a Linux (decision 0117) keeps nothing, and has no word for it.
                let mut saving = Vec::new();
                let left = |d: &&String| keeps.contains(*d) && !crashed.contains(*d);
                for device in fabric.own.brought.iter().filter(left) {
                    let leave = Op::stdin_named(device.clone(), b"leave\n".to_vec());
                    if net.add_op(leave, Placement::StartOf(t)).is_ok() {
                        saving.push(device.clone());
                    }
                }
                // What is being made ready is given up: the next start goes on with it.
                (maker, next) = (None, None);
                console.say("host leaving");
                stopping = Some(Stopping::new(Instant::now(), saving));
            }
        }
        if stopping.as_mut().is_some_and(|s| s.closes(Instant::now())) {
            net.add_op(
                Op::stdin_named(fabric.node.clone(), b"close\n".to_vec()),
                Placement::StartOf(t),
            )
            .map_err(|e| format!("a line for the node: {e}"))?;
        }
        // A box without links any more says nothing of the mesh: what was last given stands.
        let closing = stopping.as_ref().is_some_and(|s| s.closed.is_some());

        for bytes in visits {
            match fabric.visitor() {
                Ok(name) => {
                    fabric
                        .network
                        .add_op(Op::stdin_named(name, bytes), Placement::StartOf(t))
                        .map_err(|e| format!("a line for the visitor: {e}"))?;
                }
                Err(said) => console.say(&said),
            }
        }
        #[cfg(feature = "probe")]
        for settings in probes {
            let said = fabric.start_probe(&settings);
            console.say(&said);
        }
        for making in made.drain(..) {
            console.say(&making.line());
            // The node starts what is ready, and says of the rest on the workbench's page how far it is.
            if let Some(line) = making.typed() {
                let line = Op::stdin_named(fabric.node.clone(), format!("{line}\n").into_bytes());
                (fabric.network)
                    .add_op(line, Placement::StartOf(t))
                    .map_err(|e| format!("a line for the node: {e}"))?;
            }
            console.making(&making);
        }
        // What the host asks its node for its embedder (decision 0092).
        let asked = if closing {
            Vec::new()
        } else {
            view.look(Instant::now())
        };
        for line in asked {
            fabric
                .network
                .add_op(
                    Op::stdin_named(fabric.node.clone(), format!("{line}\n").into_bytes()),
                    Placement::StartOf(t),
                )
                .map_err(|e| format!("a line for the node: {e}"))?;
        }
        let net = &mut fabric.network;
        if let Some(w) = &woken {
            w.running(true);
        }
        let ran = net.run_until(t);
        if let Some(w) = &woken {
            w.running(false);
        }
        ran.map_err(|e| format!("the network failed: {e}"))?;
        stats.steps += 1;

        let frames =
            std::mem::take(&mut *fabric.outbox.lock().unwrap_or_else(PoisonError::into_inner));
        for (k, frame) in frames {
            if edge.is_some_and(|e| e.send(k, &frame)) {
                stats.frames_out += 1;
            } else {
                stats.send_failed += 1;
            }
        }

        // The node's lines as it wrote them; wasmnet's own events as `host <device> <kind> ...`.
        let entries = net.journal_from(journal);
        journal = journal.max(net.journal_first()) + entries.len();
        let mut starts = Vec::new();
        for e in entries {
            match &e.record {
                Record::Output {
                    stream: Stream::Stdout,
                    line,
                } if e.device == fabric.node => {
                    if line.starts_with("reply command=leave ")
                        && let Some(s) = &mut stopping
                    {
                        s.replied.get_or_insert_with(Instant::now);
                    }
                    outdated.heard(line, start.elapsed());
                    if view.heard(line, SystemTime::now()) == Heard::Say {
                        console.say(line);
                    }
                }
                // The box's own devices' lines (the meeting device's peers: what each STUN
                // server saw, a link that never opened), and the visitor's,
                // as `host <device> <line>`.
                Record::Output {
                    stream: Stream::Stdout,
                    line,
                } if fabric.own.holds(&e.device)
                    || fabric.visitor.made.as_deref() == Some(e.device.as_str()) =>
                {
                    console.say(&format!("host {} {line}", e.device));
                }
                // What one of them, or the node, says of its own end: `device-crashed` names a trap alone.
                Record::Output {
                    stream: Stream::Stderr,
                    line,
                } if e.device == fabric.node || fabric.own.holds(&e.device) => {
                    console.say(&format!("host {} stderr {line}", e.device));
                }
                Record::Output { stream, line } => {
                    if let Some(said) = apps.heard(&e.device, *stream, line, start.elapsed()) {
                        console.say(&said);
                    }
                }
                Record::Event { kind, fields } => {
                    if e.device == fabric.router {
                        view.router(kind, fields);
                    }
                    let said: Vec<String> =
                        fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
                    console.say(&format!("host {} {kind} {}", e.device, said.join(" ")));
                    if kind == "component-dropped"
                        && let Some((_, digest)) = fields.iter().find(|(k, _)| k == "digest")
                    {
                        outdated.dropped(digest, start.elapsed());
                    }
                    if kind == "device-crashed" {
                        crashed.insert(e.device.clone());
                        if stopping.is_none() && fabric.own.beside(&e.device) {
                            let pause = again.crashed(&e.device, start.elapsed());
                            starts.push((e.device.clone(), pause));
                        }
                    }
                    if kind == "home-restored" {
                        keeps.insert(e.device.clone());
                    }
                    if kind == "device-started" {
                        crashed.remove(&e.device);
                    }
                    if let Some(s) = &mut stopping {
                        s.heard(&e.device, kind, fields);
                    }
                    if let Some((device, why)) = fabric.own.unmade(&e.device, kind, fields) {
                        made.push(Making {
                            device: device.to_owned(),
                            next: false,
                            step: Step::Failed(why),
                        });
                    }
                    if broken.is_none()
                        && let Some(words) = fabric.own.failed(&e.device, kind, fields)
                    {
                        console.say(&format!("host failed {words}"));
                        broken = Some(words);
                        let _ = ticks.send(Input::Stop);
                    }
                }
                _ => {}
            }
        }

        for (device, pause) in starts {
            console.say(&format!(
                "host {device} starts-again in={}s",
                pause.as_secs()
            ));
            let at = net
                .now()
                .saturating_add(u64::try_from(pause.as_nanos()).unwrap_or(u64::MAX));
            net.add_op(Op::start_device(device), Placement::StartOf(at))
                .map_err(|e| format!("starting a device again: {e}"))?;
        }
        for said in apps.dropped(start.elapsed()) {
            console.say(&said);
        }
        for line in outdated.clear(machine.cache_dir(), start.elapsed()) {
            console.say(&line);
        }
        for note in fabric.notes.take() {
            console.say(&note);
        }
        if !closing && let Some(overview) = view.changed() {
            console.overview(overview);
        }

        if now_stop || stopping.as_ref().is_some_and(|s| s.done(Instant::now())) {
            for line in stopping.iter().flat_map(Stopping::unsaved) {
                console.say(&line);
            }
            console.say(&stats.line(start.elapsed()));
            return broken.map_or(Ok(()), |words| Err(format!("the box stopped: {words}")));
        }

        let got = match net.next_event_time() {
            Some(at) if at <= elapsed() => inputs.try_recv().ok(),
            next => {
                let at = next.map(|at| start + Duration::from_nanos(at));
                match timer.receive(inputs, at, stopping.as_ref()) {
                    Received::Input(input) => Some(input),
                    Received::Due => {
                        stats.timer_wakes += 1;
                        None
                    }
                    Received::Quiet => None,
                    Received::Closed => Some(Input::Closed),
                }
            }
        };
        if let Some(input) = got {
            stats.input_wakes += 1;
            pending.push(input);
            pending.extend(inputs.try_iter());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_that_keeps_crashing_waits_longer_each_time_and_a_calm_one_does_not() {
        let secs = Duration::from_secs;
        let mut again = Again::default();
        let mut now = secs(0);
        let mut pauses = Vec::new();
        for _ in 0..9 {
            let pause = again.crashed("a", now);
            pauses.push(pause.as_secs());
            now += pause;
        }
        assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 64, 120, 120]);
        assert_eq!(again.crashed("b", now), secs(1), "each device by itself");
        assert_eq!(again.crashed("a", now + secs(60)), secs(1));
    }

    /// A stop waits for the devices that keep something, says what it did not wait for, and does not
    /// wait for one that crashed.
    #[test]
    fn a_stop_waits_for_what_is_kept() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut stop = Stopping::new(start, ["w0".to_owned(), "b0-c".to_owned()]);
        assert!(stop.closes(at(2_000)));
        assert!(!stop.done(at(5_000)));
        assert!(
            !stop.wait(at(5_000)).is_zero(),
            "it does not spin meanwhile"
        );
        let left = [("left".to_owned(), "70".to_owned())];
        stop.heard("w0", "home-saving", &left);
        stop.heard("n0", "home-saved", &[]);
        stop.heard("b0-c", "device-crashed", &[]);
        assert_eq!(stop.unsaved(), ["host stopped-unsaved device=w0 left=70"]);
        assert!(!stop.done(at(179_000)) && stop.done(at(180_000)));
        stop.heard("w0", "home-saved", &[]);
        assert!(stop.done(at(5_000)) && stop.unsaved().is_empty());
    }

    #[test]
    fn a_stop_leaves_then_closes_once_then_ends() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut stop = Stopping::new(start, []);
        assert!(!stop.closes(at(400)) && !stop.done(at(400)));
        stop.replied = Some(at(10));
        assert!(!stop.closes(at(509)) && !stop.done(at(509)));
        assert_eq!(stop.wait(at(505)), Duration::from_millis(5));
        assert!(stop.closes(at(510)), "500 ms after the answer");
        assert!(!stop.closes(at(511)), "told once");
        assert!(!stop.done(at(609)));
        assert!(stop.done(at(610)), "100 ms after it was told to close");
        // A node that never answers is told to close too, and the stop ends.
        let mut stop = Stopping::new(start, []);
        assert!(!stop.closes(at(1_999)));
        assert!(stop.closes(at(2_000)) && !stop.done(at(2_000)));
        assert!(stop.done(at(2_100)));
    }

    fn timer() -> (Receiver<Input>, Timer) {
        let (ticks, inputs) = std::sync::mpsc::channel();
        let asleep = None;
        (inputs, Timer { ticks, asleep })
    }

    /// An event that was put off while its thread slept does not end the wait: the wait ends when the
    /// event is due, and not before.
    #[test]
    fn a_wait_ends_when_its_event_is_due() {
        let (inputs, mut timer) = timer();
        let at = Instant::now() + Duration::from_millis(5);
        timer.arm(at);
        let later = at + Duration::from_millis(40);
        assert!(matches!(
            timer.receive(&inputs, Some(later), None),
            Received::Due
        ));
        assert!(Instant::now() >= later);
        // Due already: nothing is waited for.
        assert!(matches!(
            timer.receive(&inputs, Some(at), None),
            Received::Due
        ));
    }

    #[test]
    fn a_wait_ends_at_an_input_and_while_stopping_at_its_bound() {
        let (inputs, mut timer) = timer();
        let far = Instant::now() + Duration::from_hours(1);
        let ticks = timer.ticks.clone();
        ticks.send(Input::Tick(Instant::now())).unwrap();
        ticks.send(Input::Stray).unwrap();
        assert!(matches!(
            timer.receive(&inputs, Some(far), None),
            Received::Input(Input::Stray)
        ));
        let stopping = Stopping::new(Instant::now(), []);
        assert!(matches!(
            timer.receive(&inputs, None, Some(&stopping)),
            Received::Quiet
        ));
    }

    #[test]
    fn a_line_is_read_as_typed() {
        assert_eq!(typed("host quit"), "host quit");
        assert_eq!(typed("host quit \r"), "host quit");
        assert_eq!(typed("\u{feff}host quit"), "host quit");
        assert_eq!(typed("\u{feff}"), "");
        // Only a mark at the start is the shell's; one inside a line is the line's.
        assert_eq!(typed("put a \u{feff}b"), "put a \u{feff}b");
    }
}
