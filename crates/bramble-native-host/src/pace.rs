//! Pacing: the network's virtual time follows the host's monotonic clock (decision 0051).
//!
//! The loop runs the network up to *now* (nanoseconds since the host started), sends what the
//! transmit hook put in the outbox, prints what the node said, and then waits for the network's
//! next event or the next input, whichever comes first. Inputs (a frame from a peer, a line from
//! the owner) are placed at the start of the instant the loop wakes at. Virtual time never runs
//! ahead of the wall clock; while the devices compute it falls behind, and catches up at the next
//! step.
//!
//! A timer is a thread that sleeps until the event and then sends a tick naming it: a channel's
//! own timeout is as coarse as the system's timer (up to 16 ms late on Windows), a sleeping
//! thread about a millisecond (0051, section 2). A new sleeper is started only when none is
//! armed at or before the event; a tick for an earlier event only wakes the loop once more.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, PoisonError};
use std::task::Waker;
use std::time::{Duration, Instant, SystemTime};

use wasmnet_host::sim::{Op, Placement};
use wasmnet_host::{Nanos, Record, Stream};

use crate::edge::Edge;
use crate::fabric::Fabric;
use crate::host::Console;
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
    /// The timer for the event at `.0` (virtual ns) ran out.
    Tick(Nanos),
    /// A line of the host's own for the console: a peer heard or forgotten (decision 0054).
    Say(String),
    /// The network's outside waker: a device's socket answered on another thread (decision
    /// 0067, `way_out::Woken`).
    Woken,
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

/// An orderly stop under way (decision 0063): since when, when the node answered `leave`, and when
/// it was told `close`.
struct Stopping {
    since: Instant,
    replied: Option<Instant>,
    closed: Option<Instant>,
}

impl Stopping {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            replied: None,
            closed: None,
        }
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
        self.closed.is_some() && now >= self.next()
    }

    /// How long the loop may wait for an input before it looks again.
    fn wait(&self, now: Instant) -> Duration {
        let left = self.next().saturating_duration_since(now);
        left.min(Duration::from_millis(20))
    }
}

/// What waiting for the next input gave.
enum Received {
    Input(Input),
    /// Nothing, in the time a stop under way waits at most.
    Quiet,
    /// Every sender is gone.
    Closed,
}

/// The next input; while a stop is under way, waiting no longer than it allows.
fn receive(inputs: &Receiver<Input>, stopping: Option<&Stopping>) -> Received {
    match stopping {
        None => inputs.recv().map_or(Received::Closed, Received::Input),
        Some(s) => match inputs.recv_timeout(s.wait(Instant::now())) {
            Ok(input) => Received::Input(input),
            Err(RecvTimeoutError::Timeout) => Received::Quiet,
            Err(RecvTimeoutError::Disconnected) => Received::Closed,
        },
    }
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
/// [`CLOSE_GRACE`] later. A second stop meanwhile exits at once. `ticks` is a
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
    let clock = || -> Nanos { u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX) };
    let mut armed: Option<Nanos> = None;
    let mut stats = Stats::default();
    let mut journal = 0usize;
    let mut pending: Vec<Input> = Vec::new();
    let mut stopping: Option<Stopping> = None;
    // What the fabric could not do for one of the box's own devices: the box stops, and says so
    // (decision 0067, section 11.9).
    let mut broken: Option<String> = None;
    // The box's wall clock kept up with the machine's (`wall`).
    let mut watch = Watch::default();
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
        let t = clock().max(net.now() + 1);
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
                Input::Tick(due) => {
                    if armed == Some(due) {
                        armed = None;
                    }
                }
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
                console.say("host leaving");
                stopping = Some(Stopping::new(Instant::now()));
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
        net.run_until(t)
            .map_err(|e| format!("the network failed: {e}"))?;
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
                Record::Event { kind, fields } => {
                    if e.device == fabric.router {
                        view.router(kind, fields);
                    }
                    let said: Vec<String> =
                        fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
                    console.say(&format!("host {} {kind} {}", e.device, said.join(" ")));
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

        for note in fabric.notes.take() {
            console.say(&note);
        }
        if !closing && let Some(overview) = view.changed() {
            console.overview(overview);
        }

        if now_stop || stopping.as_ref().is_some_and(|s| s.done(Instant::now())) {
            console.say(&stats.line(start.elapsed()));
            return broken.map_or(Ok(()), |words| Err(format!("the box stopped: {words}")));
        }

        let got = match net.next_event_time() {
            Some(at) if at <= clock() => inputs.try_recv().ok(),
            Some(at) => {
                if armed.is_none_or(|a| a > at) {
                    armed = Some(at);
                    let ticks = ticks.clone();
                    let sleep = Duration::from_nanos(at.saturating_sub(clock()));
                    std::thread::spawn(move || {
                        std::thread::sleep(sleep);
                        let _ = ticks.send(Input::Tick(at));
                    });
                }
                match receive(inputs, stopping.as_ref()) {
                    Received::Input(Input::Tick(due)) => {
                        if armed == Some(due) {
                            armed = None;
                        }
                        if due >= at {
                            stats.timer_wakes += 1;
                        }
                        None
                    }
                    Received::Input(input) => Some(input),
                    Received::Quiet => None,
                    Received::Closed => Some(Input::Closed),
                }
            }
            None => match receive(inputs, stopping.as_ref()) {
                Received::Input(input) => Some(input),
                Received::Quiet => None,
                Received::Closed => Some(Input::Closed),
            },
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
    fn a_stop_leaves_then_closes_once_then_ends() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut stop = Stopping::new(start);
        assert!(!stop.closes(at(400)) && !stop.done(at(400)));
        stop.replied = Some(at(10));
        assert!(!stop.closes(at(509)) && !stop.done(at(509)));
        assert_eq!(stop.wait(at(505)), Duration::from_millis(5));
        assert!(stop.closes(at(510)), "500 ms after the answer");
        assert!(!stop.closes(at(511)), "told once");
        assert!(!stop.done(at(609)));
        assert!(stop.done(at(610)), "100 ms after it was told to close");
        // A node that never answers is told to close too, and the stop ends.
        let mut stop = Stopping::new(start);
        assert!(!stop.closes(at(1_999)));
        assert!(stop.closes(at(2_000)) && !stop.done(at(2_000)));
        assert!(stop.done(at(2_100)));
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
