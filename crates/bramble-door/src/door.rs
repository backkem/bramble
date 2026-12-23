//! The door's rules as a state machine: when a place calls in, keeps the door, checks it, meets
//! in pair rooms, and what it says over each link (`docs/protocol.md`, "The door's rules"). The
//! page's `web/src/door.ts` is the other implementation of the same rules, but for the checks of a
//! keeper alone after its first two (decision 0089), which it does not make yet.
//!
//! Sans-IO: the caller makes the meetings ([`Output::Meet`]) through the signaller, reports what
//! becomes of them ([`Input`]), sends the lines it is given, and calls [`Door::handle`] with
//! [`Input::Tick`] at [`Door::poll_timeout`]. Time is the caller's, in milliseconds; the random
//! moments of the checks come from the seed it gives.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::lines::{Line, MAX_ROSTER, Name};

/// The application every room of the door is derived under (siggy's passkey-keys §4).
pub const APP: &str = "bramble-tabs";

/// The door: the application's home room `door`.
pub const DOOR_LABEL: &str = "bramble-tabs/home/door";

/// How long a place that starts calls at the door before it takes nobody to keep it.
pub const FIND_MS: u64 = 5_000;
/// How many times a keeper alone checks the door, in this span after it took it (and after a link's
/// closing left it alone), each call this long.
const CHECKS: usize = 2;
const CHECK_SPAN_MS: (u64, u64) = (2_000, 16_000);
const CHECK_MS: u64 = 4_000;
/// A keeper alone after those checks goes on checking: the first this long after the last, each
/// next twice as long, at most [`AGAIN_MAX_MS`], each moment drawn between half and one and a half
/// times it. A split (two places that each kept a door while apart) is mended by them (decision 0089).
const AGAIN_MS: u64 = 30_000;
/// The longest a keeper alone waits between two checks.
const AGAIN_MAX_MS: u64 = 300_000;
/// A call that was answered but gave no link within this is made again.
const ANSWERED_MS: u64 = 75_000;
/// A pair meeting that gave no link within this is given up until the next roster.
const PAIR_MS: u64 = 90_000;

/// A meeting the door asked for; the link it gives, if any, keeps its id.
pub type MeetingId = u64;

/// How a link was met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Via {
    /// This place called at the door.
    Called,
    /// This place kept the door and was called.
    Kept,
    /// In a pair room.
    Pair,
}

/// What this place does at the door.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Phase {
    /// Calling in, to find a keeper.
    Calling,
    /// Keeping the door.
    Keeping,
    /// Keeping the door alone, and calling in for a moment to find another keeper.
    Checking,
    /// Linked to the keeper it called.
    In,
}

/// Whose mesh this place's boxes are in, as the door decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mesh {
    /// It kept the door first: the mesh is its own until it meets another keeper.
    Founder,
    /// It called a keeper in: it joins that keeper's mesh.
    Joined,
}

/// What happened, for the door to hear.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Input {
    /// Time passed: the door's timers.
    Tick,
    /// A meeting made first contact with the other peer (the signaller's contact).
    Answered(MeetingId),
    /// A meeting's link is open: its channels are.
    Opened(MeetingId),
    /// A meeting ended without a link, or its link closed.
    Closed(MeetingId),
    /// A line came over a link.
    Line(MeetingId, Line),
    /// This place's reachable box's contact, for the keeper's answers; again when it changes.
    Contact(String),
}

/// What the door asks of its caller.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Output {
    /// Meet in the room labelled `label`, as its initiator or responder, ringing at most `rings`
    /// times per attempt.
    Meet {
        /// The meeting's id: its link, if it gives one, is known by it.
        id: MeetingId,
        /// The room's label (siggy's passkey convention, under [`APP`]).
        label: String,
        /// The initiator's role (`true`) or the responder's.
        initiator: bool,
        /// Rings per attempt on the doorbell.
        rings: u8,
    },
    /// Stop a meeting that has not given a link. A link, once open, is never stopped by the door.
    Stop(MeetingId),
    /// Send a line over a link.
    Say(MeetingId, Line),
    /// Give this place's reachable box the keeper's contact (a box: `contact <text>`).
    Enter(String),
    /// The door decided whose mesh this place is in (again after a demotion).
    Decided(Mesh),
}

#[derive(Clone, Debug)]
struct Link {
    via: Via,
    other: Option<Name>,
    open: bool,
}

/// One place at the door.
#[derive(Debug)]
pub struct Door {
    me: Name,
    phase: Phase,
    keeper: Option<Name>,
    roster: Vec<Name>,
    mesh: Option<Mesh>,
    demoted: bool,
    /// Every meeting under way and every link, by id.
    links: BTreeMap<MeetingId, Link>,
    /// The meeting at the door (calling, checking or keeping), whether it was answered, and when
    /// its timer fires.
    door: Option<MeetingId>,
    answered: bool,
    door_at: Option<u64>,
    /// The door's timer, once an answered call gave no link yet, calls again rather than keeping.
    again: bool,
    /// Pair meetings by the other place's name, and when each is given up.
    pairs: BTreeMap<Name, (MeetingId, u64)>,
    checks_at: Vec<u64>,
    checks: u32,
    kept_once: bool,
    /// How long the next check of a keeper alone waits, after its first checks.
    again_ms: u64,
    /// A link of this place closed since it last kept the door alone.
    lost: bool,
    /// The keeper: links whose asks wait for this place's contact.
    asks: Vec<MeetingId>,
    contact: Option<String>,
    /// A place that joined: asked the keeper, and given its contact.
    asked: bool,
    given: bool,
    next_id: MeetingId,
    rng: u64,
    out: Vec<Output>,
}

impl Door {
    /// A place named `me` that starts at the door at `now`: it calls in. `seed` gives the random
    /// moments of its checks.
    pub fn new(me: Name, now: u64, seed: u64) -> (Door, Vec<Output>) {
        let mut door = Door {
            me,
            phase: Phase::Calling,
            keeper: None,
            roster: Vec::new(),
            mesh: None,
            demoted: false,
            links: BTreeMap::new(),
            door: None,
            answered: false,
            door_at: None,
            again: false,
            pairs: BTreeMap::new(),
            checks_at: Vec::new(),
            checks: 0,
            kept_once: false,
            again_ms: AGAIN_MS,
            lost: false,
            asks: Vec::new(),
            contact: None,
            asked: false,
            given: false,
            next_id: 1,
            rng: seed | 1,
            out: Vec::new(),
        };
        door.call(now, false);
        let out = core::mem::take(&mut door.out);
        (door, out)
    }

    /// This place's name.
    pub fn me(&self) -> Name {
        self.me
    }

    /// What it does at the door.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Who keeps the door, as this place knows.
    pub fn keeper(&self) -> Option<Name> {
        self.keeper
    }

    /// The roster it keeps or was sent.
    pub fn roster(&self) -> &[Name] {
        &self.roster
    }

    /// Whose mesh it is in; none before the door decided.
    pub fn mesh(&self) -> Option<Mesh> {
        self.mesh
    }

    /// The open links, with the other place's name once it said it.
    pub fn open_links(&self) -> impl Iterator<Item = (MeetingId, Via, Option<Name>)> + '_ {
        self.links
            .iter()
            .filter(|(_, l)| l.open)
            .map(|(id, l)| (*id, l.via, l.other))
    }

    /// How many checks it made while keeping alone, and whether one found another keeper.
    pub fn checks(&self) -> (u32, bool) {
        (self.checks, self.demoted)
    }

    /// When the door next wants a [`Input::Tick`].
    pub fn poll_timeout(&self) -> Option<u64> {
        let pairs = self.pairs.values().map(|(_, at)| *at);
        self.door_at
            .into_iter()
            .chain(self.checks_at.iter().copied())
            .chain(pairs)
            .min()
    }

    /// Hears `input` at `now`, and says what to do.
    pub fn handle(&mut self, now: u64, input: Input) -> Vec<Output> {
        match input {
            Input::Tick => self.tick(now),
            Input::Answered(id) => {
                if self.door == Some(id) {
                    self.answered = true;
                }
            }
            Input::Opened(id) => self.opened(now, id),
            Input::Closed(id) => self.closed(now, id),
            Input::Line(id, line) => self.line(now, id, line),
            Input::Contact(contact) => {
                self.contact = Some(contact);
                self.pump();
            }
        }
        core::mem::take(&mut self.out)
    }

    fn id(&mut self) -> MeetingId {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        id
    }

    fn random(&mut self) -> u64 {
        // xorshift64: the caller's seed, never zero.
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn meet(&mut self, label: String, initiator: bool, rings: u8, via: Via) -> MeetingId {
        let id = self.id();
        self.links.insert(
            id,
            Link {
                via,
                other: None,
                open: false,
            },
        );
        self.out.push(Output::Meet {
            id,
            label,
            initiator,
            rings,
        });
        id
    }

    fn stop_door(&mut self) {
        if let Some(id) = self.door.take()
            && self.links.get(&id).is_some_and(|l| !l.open)
        {
            self.links.remove(&id);
            self.out.push(Output::Stop(id));
        }
        self.answered = false;
        self.door_at = None;
        self.again = false;
    }

    fn open_count(&self) -> usize {
        self.links.values().filter(|l| l.open).count()
    }

    fn linked(&self) -> BTreeSet<Name> {
        self.links
            .values()
            .filter(|l| l.open)
            .filter_map(|l| l.other)
            .collect()
    }

    /// Calls at the door: to find a keeper, or to check that no other keeps one too.
    fn call(&mut self, now: u64, check: bool) {
        self.stop_door();
        self.phase = if check {
            Phase::Checking
        } else {
            Phase::Calling
        };
        let rings = if check { 1 } else { 2 };
        let id = self.meet(String::from(DOOR_LABEL), true, rings, Via::Called);
        self.door = Some(id);
        self.door_at = Some(now.saturating_add(if check { CHECK_MS } else { FIND_MS }));
    }

    /// Keeps the door: its responder, waiting on the doorbell for the next place.
    fn keep(&mut self, now: u64) {
        self.stop_door();
        let first = !self.kept_once;
        self.kept_once = true;
        self.phase = Phase::Keeping;
        self.keeper = Some(self.me);
        if self.mesh.is_none() {
            self.decide(Mesh::Founder);
        }
        // The roster: this place first, then the places it is linked to, in the order they were in.
        let here = self.linked();
        let mut roster = Vec::from([self.me]);
        for n in self.roster.iter().chain(here.iter()) {
            if *n != self.me && here.contains(n) && !roster.contains(n) {
                roster.push(*n);
            }
        }
        self.roster = roster;
        self.wait_at_door();
        self.tell_roster();
        if self.open_count() == 0 {
            if first || self.lost {
                self.first_checks(now);
            } else if self.checks_at.is_empty() {
                // Alone still, its checks found no one: the next, later each time.
                let wait = self.again_ms;
                let at = now + wait / 2 + self.random() % wait.max(1);
                self.checks_at.push(at);
                self.again_ms = wait.saturating_mul(2).min(AGAIN_MAX_MS);
            }
        }
    }

    /// The first checks of a keeper alone: when it took the door, and again whenever a link of
    /// its left it alone (a split, or a place gone).
    fn first_checks(&mut self, now: u64) {
        self.lost = false;
        self.again_ms = AGAIN_MS;
        self.checks_at.clear();
        let (a, b) = CHECK_SPAN_MS;
        for _ in 0..CHECKS {
            let at = now + a + self.random() % (b - a);
            self.checks_at.push(at);
        }
    }

    fn wait_at_door(&mut self) {
        let id = self.meet(String::from(DOOR_LABEL), false, 0, Via::Kept);
        self.door = Some(id);
        self.answered = false;
        self.door_at = None;
    }

    fn decide(&mut self, mesh: Mesh) {
        self.mesh = Some(mesh);
        self.out.push(Output::Decided(mesh));
    }

    fn tick(&mut self, now: u64) {
        // Checks due.
        let (due, later): (Vec<u64>, Vec<u64>) =
            self.checks_at.iter().copied().partition(|at| *at <= now);
        self.checks_at = later;
        for _ in due {
            if self.phase == Phase::Keeping && self.open_count() == 0 && !self.answered {
                self.checks += 1;
                self.call(now, true);
            }
        }
        // Pair meetings given up.
        let gone: Vec<Name> = self
            .pairs
            .iter()
            .filter(|(_, (_, at))| *at <= now)
            .map(|(n, _)| *n)
            .collect();
        for n in gone {
            if let Some((id, _)) = self.pairs.remove(&n)
                && self.links.get(&id).is_some_and(|l| !l.open)
            {
                self.links.remove(&id);
                self.out.push(Output::Stop(id));
            }
        }
        // The door's timer.
        if self.door_at.is_some_and(|at| at <= now) {
            self.door_at = None;
            match self.phase {
                Phase::Calling | Phase::Checking if self.answered => {
                    // Someone keeps the door and answered: the link follows, or the call is made again.
                    self.door_at = Some(now.saturating_add(ANSWERED_MS));
                    self.answered = false;
                    // Marked so that the next firing calls again rather than keeping.
                    self.phase = Phase::Calling;
                    self.again = true;
                }
                Phase::Calling if self.again => {
                    self.again = false;
                    self.call(now, false);
                }
                Phase::Calling | Phase::Checking => self.keep(now),
                _ => {}
            }
        }
    }

    fn opened(&mut self, now: u64, id: MeetingId) {
        let Some(link) = self.links.get_mut(&id) else {
            return;
        };
        if link.open {
            return;
        }
        link.open = true;
        let via = link.via;
        let keeping = self.phase == Phase::Keeping;
        self.out.push(Output::Say(
            id,
            Line::Tab {
                id: self.me,
                keeper: keeping,
            },
        ));
        if keeping {
            self.out
                .push(Output::Say(id, Line::Roster(self.roster_line())));
        }
        match via {
            Via::Kept => {
                // A place came in: the door is kept for the next one, by a new meeting.
                if self.door == Some(id) {
                    self.door = None;
                    self.wait_at_door();
                }
            }
            Via::Called => {
                if self.door == Some(id) {
                    self.door = None;
                }
                self.door_at = None;
                self.answered = false;
                self.again = false;
                self.phase = Phase::In;
                self.checks_at.clear();
                // A place that ran its mesh alone, and found another keeper by checking, joins that one's.
                if self.mesh == Some(Mesh::Founder) && self.open_count() == 1 {
                    self.demoted = true;
                    self.mesh = None;
                }
                if self.mesh.is_none() {
                    self.decide(Mesh::Joined);
                }
                if self.links.get(&id).is_some_and(|l| l.other.is_some()) {
                    self.enter(id);
                }
            }
            Via::Pair => {}
        }
        let _ = now;
    }

    fn roster_line(&self) -> Vec<Name> {
        self.roster.iter().copied().take(MAX_ROSTER).collect()
    }

    fn tell_roster(&mut self) {
        let roster = self.roster_line();
        let open: Vec<MeetingId> = self
            .links
            .iter()
            .filter(|(_, l)| l.open)
            .map(|(id, _)| *id)
            .collect();
        for id in open {
            self.out.push(Output::Say(id, Line::Roster(roster.clone())));
        }
    }

    fn closed(&mut self, now: u64, id: MeetingId) {
        let Some(link) = self.links.remove(&id) else {
            return;
        };
        self.asks.retain(|a| *a != id);
        self.pairs.retain(|_, (m, _)| *m != id);
        if !link.open {
            // A meeting that gave no link: the keeper waits at the door again.
            if self.door == Some(id) {
                self.door = None;
                if self.phase == Phase::Keeping {
                    self.wait_at_door();
                }
            }
            return;
        }
        self.lost = true;
        if self.phase == Phase::Keeping && self.open_count() == 0 {
            self.first_checks(now);
        }
        let Some(gone) = link.other else {
            return;
        };
        if self.phase == Phase::Keeping {
            self.roster.retain(|n| *n != gone);
            self.tell_roster();
        } else if Some(gone) == self.keeper {
            // The keeper is gone: the first place of the roster still here keeps the door.
            let mut here = self.linked();
            here.insert(self.me);
            self.roster.retain(|n| *n != gone);
            if !self.roster.contains(&self.me) {
                self.roster.push(self.me);
            }
            let next = self
                .roster
                .iter()
                .copied()
                .find(|n| here.contains(n))
                .unwrap_or(self.me);
            self.keeper = Some(next);
            if next == self.me {
                self.keep(now);
            } else if self.mesh == Some(Mesh::Joined) && !self.given {
                // Still waiting for the contact: asked of the new keeper.
                self.asked = false;
                let to = self
                    .links
                    .iter()
                    .find(|(_, l)| l.open && l.other == Some(next))
                    .map(|(id, _)| *id);
                if let Some(to) = to {
                    self.enter(to);
                }
            }
        }
    }

    fn line(&mut self, now: u64, id: MeetingId, line: Line) {
        // A line can come before this end has seen its link open: the other end said it first.
        let Some(link) = self.links.get(&id) else {
            return;
        };
        let via = link.via;
        match line {
            Line::Tab { id: other, keeper } => {
                if let Some(l) = self.links.get_mut(&id) {
                    l.other = Some(other);
                }
                // Met by another way: its pair meeting is not needed.
                if let Some((m, _)) = self.pairs.remove(&other)
                    && m != id
                    && self.links.get(&m).is_some_and(|l| !l.open)
                {
                    self.links.remove(&m);
                    self.out.push(Output::Stop(m));
                }
                if keeper && self.phase != Phase::Keeping {
                    self.keeper = Some(other);
                }
                if self.phase == Phase::Keeping && !self.roster.contains(&other) {
                    self.roster.push(other);
                    self.tell_roster();
                }
                if via == Via::Called {
                    self.enter(id);
                }
            }
            Line::Roster(roster) if self.phase != Phase::Keeping => self.heard_roster(now, roster),
            Line::Want { .. } if self.phase == Phase::Keeping => {
                self.asks.push(id);
                self.pump();
            }
            Line::Mesh { contact, .. } if self.mesh == Some(Mesh::Joined) && !self.given => {
                self.given = true;
                self.out.push(Output::Enter(contact));
            }
            _ => {}
        }
    }

    /// The keeper's roster: every place in it that this one is not linked to is met in their pair
    /// room.
    fn heard_roster(&mut self, now: u64, roster: Vec<Name>) {
        self.roster = roster;
        let linked = self.linked();
        let todo: Vec<Name> = self
            .roster
            .iter()
            .copied()
            .filter(|n| *n != self.me && !linked.contains(n) && !self.pairs.contains_key(n))
            .collect();
        for other in todo {
            let (label, initiator) = pair_room(self.me, other);
            let id = self.meet(label, initiator, 1, Via::Pair);
            self.pairs.insert(other, (id, now.saturating_add(PAIR_MS)));
        }
    }

    /// A place that joined asks the keeper it called for its contact, once.
    fn enter(&mut self, id: MeetingId) {
        if self.mesh != Some(Mesh::Joined) || self.given || self.asked {
            return;
        }
        self.asked = true;
        self.out.push(Output::Say(id, Line::Want { boxes: 0 }));
    }

    /// The keeper answers every ask with its contact, once it knows it.
    fn pump(&mut self) {
        let Some(contact) = self.contact.clone() else {
            return;
        };
        for id in core::mem::take(&mut self.asks) {
            if self.links.get(&id).is_some_and(|l| l.open) {
                self.out.push(Output::Say(
                    id,
                    Line::Mesh {
                        contact: contact.clone(),
                        invites: Vec::new(),
                    },
                ));
            }
        }
    }
}

/// The pair room of `me` and `other` (siggy's `pair_room`): the label
/// `bramble-tabs/pair/<a>/<b>` of the two names in byte order, and whether `me` is its initiator
/// (its name sorts first).
pub fn pair_room(me: Name, other: Name) -> (String, bool) {
    let (a, b) = if me < other { (me, other) } else { (other, me) };
    (alloc::format!("{APP}/pair/{a}/{b}"), me < other)
}
