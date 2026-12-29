//! A box whose device its owner leaves. A phone freezes an app soon after it goes out of sight, and a frozen box is one that
//! the mesh finds silent; one that left is known to have. So it **rests**: it is stopped in order, and what was
//! worked on at its workbench is saved. It **wakes** when the owner is back. Neither gets in the way of the other,
//! nor of who takes the box into a mesh or starts it again for its own reasons.
//!
//! What would be cut short by that is said here too ([`Node::busy`], [`Node::works`]), and whether a browser is at the box's
//! port ([`Node::at_port`]). What to do about it is the caller's, who alone knows what the system allows.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use screens::Standing;

use crate::node::{Node, STOPS, Shown, WORKBENCH_SAYS, field, lock, within};
use crate::workbench::{Next, Workbench};

/// How often it is looked whether the owner is back.
const LOOKS: Duration = Duration::from_millis(200);
/// How long a box may take to stop that saves what was worked on. Its host gives that three minutes.
const SAVES: Duration = Duration::from_secs(200);
/// What is computed for no longer than this is no work: a program that waits for its person ticks. One of them, asked for nothing,
/// was `at-work` for 6 to 12 s of every 13 to 19 s (2026-12-28), since what is counted is what ten seconds took.
const TICKS: Duration = Duration::from_secs(30);

/// The connections made at the box's port for a browser, as its router says them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtPort {
    /// How many are open now.
    pub open: u64,
    /// How many were made since the process began.
    pub made: u64,
}

impl AtPort {
    pub(crate) fn take(&mut self, line: &str) {
        if line.starts_with("host ") && line.contains(" uplink-forward-accepted ") {
            self.open += 1;
            self.made += 1;
        // Of the flows, one that was let in says where it was heard.
        } else if line.contains(" uplink-flow-closed ") && field(line, "listen").is_some() {
            self.open = self.open.saturating_sub(1);
        }
    }
}

/// Whether something goes on at the workbench.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Goes {
    /// Something does, nobody knows for how long.
    #[default]
    Works,
    /// Something does since then, and nothing did before.
    WorksSince(Instant),
    /// Nothing does.
    Rests,
}

/// What the workbench's device says of itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct AtWork {
    /// What it said last. One that has said nothing may be in the middle of something.
    goes: Goes,
    /// The box stops, and so many bytes of what was worked on are still to be saved.
    saving: Option<u64>,
}

impl AtWork {
    pub(crate) fn take(&mut self, line: &str) {
        let Some(says) = line.strip_prefix(WORKBENCH_SAYS) else {
            return;
        };
        match says.split(' ').next().unwrap_or_default() {
            "at-work" if self.goes == Goes::Rests => self.goes = Goes::WorksSince(Instant::now()),
            "at-rest" => self.goes = Goes::Rests,
            "home-saving" => {
                let left = field(says, "left").and_then(|left| left.parse().ok());
                self.saving = Some(left.unwrap_or(0));
            }
            "home-saved" | "home-not-saved" => self.saving = None,
            _ => {}
        }
    }

    /// Whether it is in the middle of something, `now`, that is more than a tick.
    fn works(&self, now: Instant) -> bool {
        match self.goes {
            Goes::Works => true,
            Goes::WorksSince(since) => now.saturating_duration_since(since) >= TICKS,
            Goes::Rests => false,
        }
    }
}

impl Shown {
    /// Whether what the owner asked for is a way into a mesh that is not over.
    fn on_the_way(&self) -> bool {
        use Standing::{Entering, Joining, Scanning};
        matches!(self.asked, Some(Scanning(_) | Joining(_) | Entering(_)))
    }

    /// Whether a workbench is made ready, or one that is there is in the middle of something.
    fn works(&self, now: Instant) -> bool {
        matches!(self.next, Some(Next::Comes(..)))
            || match self.workbench {
                Workbench::Comes(..) | Workbench::Changes => true,
                // What is made of an environment goes on only while the box runs.
                Workbench::Here(_) => self.makes_devenv() || self.at_work.works(now),
                Workbench::No | Workbench::Fails(_) => false,
            }
    }

    /// How many bytes of what was worked on are still to be saved, while the box stops.
    pub fn saving(&self) -> Option<u64> {
        self.at_work.saving
    }
}

impl Node {
    /// Whether the box is on its way into a mesh, or out of one for good.
    pub fn busy(&self) -> bool {
        let shown = lock(&self.shown);
        shown.on_the_way() || shown.leaving.is_some() || self.entering.try_lock().is_err()
    }

    /// Whether its workbench is in the middle of something that ends if the box stops now, or is made ready, or an environment of it. What began less than half a
    /// minute ago is not told yet: a program that only ticks does that all the time, and would keep the box for ever.
    pub fn works(&self) -> bool {
        self.running() && lock(&self.shown).works(Instant::now())
    }

    /// Whether it has a workbench, or gets one.
    pub fn has_workbench(&self) -> bool {
        let shown = lock(&self.shown);
        let none = matches!(shown.workbench, Workbench::No | Workbench::Fails(_));
        !none || matches!(shown.next, Some(Next::Comes(..)))
    }

    /// The connections a browser on this device made at its port.
    pub fn at_port(&self) -> AtPort {
        lock(&self.shown).port
    }

    /// How long it may take to stop.
    pub(crate) fn stops_within(&self) -> Duration {
        if self.has_workbench() { SAVES } else { STOPS }
    }

    /// Whether it is on its way to its end.
    fn ends(&self) -> bool {
        lock(&self.run).as_ref().is_some_and(|run| run.ends)
    }

    /// Has the box run, by `start` if it does not. One that ends is waited for first; whoever stopped it only
    /// to start it again does that himself.
    pub fn wakes(&self, start: &dyn Fn()) {
        {
            // Either whoever stops it sees this, or this sees that it ends.
            let _run = lock(&self.run);
            self.woken.fetch_add(1, Ordering::SeqCst);
        }
        let again = || self.again.load(Ordering::SeqCst);
        let ended = || (again() || !self.ends()).then_some(());
        within(self.stops_within(), ended);
        if !again() {
            start();
        }
    }

    /// Stops the box for as long as nobody has it run ([`Node::wakes`]), if it `still` is to stop, for the reason
    /// `why`, waits for its end and tells how long that took. A way into a mesh is left first. The host
    /// gives the node half a second for its word to the others, or 2 s if it does not answer, and its workbench what it takes
    /// to save; one that still starts hears of it only when it has.
    pub fn rests(&self, why: &str, still: &dyn Fn() -> bool) {
        let (woken, asked) = (self.woken.load(Ordering::SeqCst), Instant::now());
        if !still() {
            return;
        }
        if lock(&self.shown).on_the_way() {
            self.leaves();
        }
        let _alone = self.alone();
        let long = self.stops_within();
        {
            let mut run = lock(&self.run);
            let woken = self.woken.load(Ordering::SeqCst) != woken;
            let Some(run) = run.as_mut().filter(|_| !woken) else {
                return;
            };
            run.stops();
        }
        let stopped = within(long, || (!self.ends()).then_some(())).is_some();
        let took = asked.elapsed().as_secs_f32();
        self.tell(&match stopped {
            true => format!("{why}: the box stopped within {took:.1} s"),
            false => format!("{why}: the box did not stop within {took:.0} s"),
        });
    }
}

/// The owner is elsewhere now: the box rests once they were for `long` with nothing in its middle, unless they are back
/// (`here`), or something else keeps the box running, which stops it then (`held`). What may be in its middle is a code
/// looked for, the system's own questions, a look at another screen. It is waited for on a thread beside.
pub fn begins(
    node: &Arc<Node>,
    long: Duration,
    here: impl Fn() -> bool + Send + 'static,
    held: impl Fn() -> bool + Send + 'static,
) {
    /// How often anybody has left.
    static TIMES: AtomicU64 = AtomicU64::new(0);
    let time = TIMES.fetch_add(1, Ordering::SeqCst) + 1;
    let away = move || time == TIMES.load(Ordering::SeqCst) && !here() && !held();
    let its = Arc::clone(node);
    let left = Instant::now();
    let waits = move || {
        let node = its;
        if node.running() && over(long, &away, &|| node.busy()) {
            let out = left.elapsed().as_secs_f32();
            node.rests(&format!("out of sight for {out:.1} s"), &away);
        }
    };
    let spawned = std::thread::Builder::new().name("left".into()).spawn(waits);
    if let Err(e) = spawned {
        node.tell(&format!("out of sight: no thread to stop the box on: {e}"));
    }
}

/// Waits until it was `away` for so long without being `busy`. Whether it still is.
pub fn over(long: Duration, away: &dyn Fn() -> bool, busy: &dyn Fn() -> bool) -> bool {
    let mut since = Instant::now();
    while away() {
        if busy() {
            since = Instant::now();
        } else if since.elapsed() >= long {
            return true;
        }
        std::thread::sleep(LOOKS.min(long / 4));
    }
    false
}

#[cfg(test)]
mod tests {
    use screens::{Here, Scan, Step};

    use super::*;
    use crate::workbench::{Parts, Says};

    #[test]
    fn the_time_begins_when_nothing_waits_any_more() {
        let long = Duration::from_millis(80);
        let begun = Instant::now();
        let busy = || begun.elapsed() < Duration::from_millis(200);
        assert!(over(long, &|| true, &busy));
        assert!(begun.elapsed() >= Duration::from_millis(280) - LOOKS.min(long / 4));
    }

    #[test]
    fn who_is_back_in_time_finds_the_box_running() {
        let begun = Instant::now();
        let away = || begun.elapsed() < Duration::from_millis(50);
        assert!(!over(Duration::from_millis(500), &away, &|| false));
        assert!(begun.elapsed() < Duration::from_millis(450));
    }

    /// The box waits for a way into a mesh, and not for what is said of one that is over.
    #[test]
    fn it_is_busy_while_it_is_on_the_way_into_a_mesh() {
        let node = Node::new(Here::Phone, Box::new(|| {}), Box::new(|_| {}));
        assert!(!node.busy());
        let turn = node.begins(Standing::Joining(Step::Ready));
        assert!(node.busy());
        node.goes(turn, Some(Standing::Refused("no".into())));
        assert!(!node.busy());
        node.begins(Standing::Scanning(Scan::default()));
        assert!(node.busy());
        node.leaves();
        assert!(!node.busy());
        let _alone = node.alone();
        assert!(node.busy(), "another takes it in, or out");
    }

    #[test]
    fn the_connections_at_the_port_are_counted() {
        let mut port = AtPort::default();
        let mut after = |line| {
            port.take(line);
            (port.open, port.made)
        };
        let made =
            "host r0 uplink-forward-accepted from=127.0.0.1:5000 listen=127.0.0.1:47080 to=x";
        assert_eq!(after(made), (1, 1));
        // One on its way out is none of them.
        let out = "host r0 uplink-flow-closed proto=tcp from=a to=b reason=closed";
        assert_eq!(after(out), (1, 1));
        let closed =
            "host r0 uplink-flow-closed proto=tcp from=a listen=127.0.0.1:47080 reason=closed";
        assert_eq!(after(closed), (0, 1));
        assert_eq!(after(closed), (0, 1));
    }

    #[test]
    fn a_workbench_works_until_it_says_that_it_does_not() {
        let says = Arc::new(Says {
            name: "lines".into(),
            about: "A shell".into(),
            version: "1".into(),
        });
        let mut shown = Shown::default();
        let now = Instant::now();
        assert!(!shown.works(now), "there is none");
        shown.workbench = Workbench::Comes(Arc::clone(&says), Parts::default());
        assert!(shown.works(now), "it is made ready");
        shown.workbench = Workbench::Here(Arc::clone(&says));
        assert!(shown.works(now), "it has not said");
        let mut after = |line: &str| {
            shown.at_work.take(line);
            (shown.works(now), shown.saving())
        };
        assert_eq!(after("host w0 at-work"), (true, None), "as it began");
        assert_eq!(after("host w0 at-rest"), (false, None));
        assert_eq!(after("host d0 at-work"), (false, None), "another device");
        assert_eq!(after("host w0 at-work"), (false, None), "it may tick");
        assert_eq!(after("host w0 home-saving left=9000"), (false, Some(9000)));
        assert_eq!(after("host w0 home-saved"), (false, None));
        assert_eq!(after("host w0 at-rest"), (false, None));
        shown.next = Some(Next::Comes(says, Parts::default()));
        assert!(shown.works(now), "another is made ready");
    }

    /// Else a phone would keep the box for a program that waits for its person.
    #[test]
    fn a_tick_is_no_work_and_what_lasts_is() {
        let mut at_work = AtWork::default();
        for _ in 0..3 {
            at_work.take("host w0 at-rest");
            at_work.take("host w0 at-work");
        }
        let soon = Instant::now() + TICKS / 2;
        assert!(!at_work.works(soon));
        // It says so once, and goes on.
        at_work.take("host w0 at-work");
        assert!(at_work.works(Instant::now() + TICKS));
        at_work.take("host w0 at-rest");
        assert!(!at_work.works(Instant::now() + TICKS));
    }
}
