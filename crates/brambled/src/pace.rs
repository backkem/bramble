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

use std::io::Write as _;
use std::sync::PoisonError;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use wasmnet_host::sim::{Op, Placement};
use wasmnet_host::{Nanos, Record, Stream};

use crate::ctl::Ctl;
use crate::edge::Edge;
use crate::fabric::Fabric;

/// Something for the loop: from the edge's thread, the console's or a timer's.
pub(crate) enum Input {
    /// A frame from the peer of edge port `.0`.
    Frame(usize, Vec<u8>),
    /// A line from the owner: a line for the node, or `host <command>`.
    Line(String),
    /// The owner's input ended: stop.
    Closed,
    /// A datagram from an address that is no peer, or a failed receive.
    Stray,
    /// The timer for the event at `.0` (virtual ns) ran out.
    Tick(Nanos),
    /// A line of the host's own for the console: a peer heard or forgotten (decision 0054).
    Say(String),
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

/// One line of the console: on stdout, and to every `ctl` client.
fn say(ctl: &Ctl, line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
    ctl.say(line);
}

/// Runs the box until the owner's input ends or says `host quit`. `ticks` is a sender into
/// `inputs`, for the timers.
pub(crate) fn run(
    fabric: &mut Fabric<'_>,
    edge: &Edge,
    ctl: &Ctl,
    inputs: &Receiver<Input>,
    ticks: &Sender<Input>,
) -> Result<(), String> {
    let start = Instant::now();
    let clock = || -> Nanos { u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX) };
    let mut armed: Option<Nanos> = None;
    let mut stats = Stats::default();
    let mut journal = 0usize;
    let mut pending: Vec<Input> = Vec::new();

    loop {
        let net = &mut fabric.network;
        let t = clock().max(net.now() + 1);
        let mut quit = false;
        for input in pending.drain(..) {
            match input {
                Input::Frame(k, bytes) => {
                    let Some(&from) = fabric.edges.get(k) else {
                        continue;
                    };
                    stats.frames_in += 1;
                    net.add_op(Op::inject(from, bytes), Placement::StartOf(t))
                        .map_err(|e| format!("injecting a frame: {e}"))?;
                }
                Input::Line(line) => match line.trim_end() {
                    "host quit" => quit = true,
                    "host stats" => say(ctl, &stats.line(start.elapsed())),
                    "" => {}
                    line => {
                        net.add_op(
                            Op::stdin_named(fabric.node.clone(), format!("{line}\n").into_bytes()),
                            Placement::StartOf(t),
                        )
                        .map_err(|e| format!("a line for the node: {e}"))?;
                    }
                },
                Input::Closed => quit = true,
                Input::Stray => stats.stray += 1,
                Input::Say(line) => say(ctl, &line),
                Input::Tick(due) => {
                    if armed == Some(due) {
                        armed = None;
                    }
                }
            }
        }

        net.run_until(t)
            .map_err(|e| format!("the network failed: {e}"))?;
        stats.steps += 1;

        let frames =
            std::mem::take(&mut *fabric.outbox.lock().unwrap_or_else(PoisonError::into_inner));
        for (k, frame) in frames {
            if edge.send(k, &frame) {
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
                } if e.device == fabric.node => say(ctl, line),
                Record::Event { kind, fields } => {
                    let fields: Vec<String> =
                        fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
                    say(
                        ctl,
                        &format!("host {} {kind} {}", e.device, fields.join(" ")),
                    );
                }
                _ => {}
            }
        }

        for note in fabric.notes.take() {
            say(ctl, &note);
        }

        if quit {
            say(ctl, &stats.line(start.elapsed()));
            return Ok(());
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
                match inputs.recv() {
                    Ok(Input::Tick(due)) => {
                        if armed == Some(due) {
                            armed = None;
                        }
                        if due >= at {
                            stats.timer_wakes += 1;
                        }
                        None
                    }
                    Ok(input) => Some(input),
                    Err(_) => Some(Input::Closed),
                }
            }
            None => Some(inputs.recv().unwrap_or(Input::Closed)),
        };
        if let Some(input) = got {
            stats.input_wakes += 1;
            pending.push(input);
            pending.extend(inputs.try_iter());
        }
    }
}
