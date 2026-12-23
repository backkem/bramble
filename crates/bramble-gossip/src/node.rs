//! The machine: one node's protocol state, driven by inputs, its records the core's.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use bramble_access::hook::{
    Core, Inserted, Invite, JoinCode, Joined, MeshId, Reason, RecordId, Said,
};
use bramble_keys::{NodeId, SecretKey};

use super::held::Held;
use super::message::{Beat, Statement};
use super::message::{MAX_MESSAGE, Message, is_older_hello, split_records, split_want};
use super::{Command, Event, Input, Output, Refused, Reply};
use crate::health::Seen;
use crate::time::{Moment, TOO_OLD};
use crate::{Config, Error, Health, Stamp, Time};

/// The most entries a heartbeat carries: what fits one message (36 bytes and 52 an entry).
const MAX_BEATS: usize = (MAX_MESSAGE - 36) / 52;

/// How many of its own beats a node remembers the first sending of: about a minute of heartbeats.
/// A peer's echo of an older one gives no [`Event::InStep`].
pub const BEATS_KEPT: usize = 64;

/// The most signed incarnations of nodes not yet counted members that a node keeps.
const MAX_PENDING: usize = 1024;

/// A reconciliation message that skips everything: the end of one (`spec/records.md`, section 5).
const DONE: &[u8] = &[1, 0, 0];

/// At most how many bytes of records a node holds that wait for a parent: 64 MiB, what a pace of
/// one records message a round trip brings in 1,024 rounds, some 200,000 records of the owner's
/// (a core holding them takes some 13 times as much memory). Past it a record is dropped, and given
/// again by the next reconciliation.
const WAITING: usize = 1_024 * 65_536;

/// At most how many new heads made here a node pushes at once; past it, the change is left to the
/// reconciliation and its pace.
const PUSH: usize = 16;

/// The state machine of one node in version 3: records carried for the core, health, joining.
/// See the module docs for the rules.
pub struct Node {
    config: Config,
    key: SecretKey,
    id: NodeId,
    incarnation: u64,
    counter: u64,
    now: Time,
    /// The caller's wall clock, as handed in with the latest call; never read.
    wall: Stamp,
    /// Its own beats, of each the first sending: incarnation, counter, the wall clock then (and
    /// its own time then, which only a mutation reads). The last [`BEATS_KEPT`].
    sent: VecDeque<(u64, u64, Stamp, Time)>,
    /// When the next heartbeat is due. `None` while not a member.
    next_beat: Option<Time>,
    /// Until when this node is leaving (decision 0063).
    quiet_until: Option<Time>,
    /// The mesh this node is in or joining.
    mesh: Option<MeshId>,
    /// The pending invite, while joining.
    invite: Option<Invite>,
    /// Whether the core counted this node a member at the last call.
    member: bool,
    /// The members the core counted at the last call, by key, this node among them.
    members: BTreeSet<[u8; 32]>,
    /// The core's digest at the last call.
    digest: Option<[u8; 32]>,
    /// Every member but this node, while this node is one.
    health: BTreeMap<[u8; 32], Seen>,
    /// Signed incarnations, checked by the core, of nodes not counted members yet.
    pending: BTreeMap<[u8; 32], (u64, [u8; 64])>,
    links: BTreeMap<NodeId, Link>,
    /// The peer whose open reconciliation is giving this node records: one at a time.
    feeder: Option<NodeId>,
    /// A reconciliation was given up or ended in this call by a rule of the machine's own (its
    /// time, or a member's first): what is held and owed is started at the end of the call.
    gave_up: bool,
    /// A reconciliation another peer started while one fed this node, answered once that ends.
    held: BTreeMap<NodeId, Vec<u8>>,
    /// Records given before a parent of theirs, by the parent they wait for: inserted once it is
    /// (a paced give comes in the ids' order, not parents first). At most [`WAITING`] bytes.
    waiting: BTreeMap<RecordId, Vec<Vec<u8>>>,
    /// The bytes `waiting` holds.
    waiting_bytes: usize,
    /// The core's heads at the last call: a new head not given by a peer was made here (by the
    /// box's owner, its console or this node), and is pushed.
    heads: BTreeSet<RecordId>,
    /// The records peers gave in this call.
    given: BTreeSet<RecordId>,
    /// Peers told of as speaking version 2, once per boot.
    older: BTreeSet<NodeId>,
    persisted: Vec<u8>,
}

/// What this node knows about one link.
#[derive(Clone, Default)]
struct Link {
    /// The mesh the peer named in its last hello; `None` until it sends one.
    hello: Option<Option<[u8; 32]>>,
    /// The peer's digest, as it last told it.
    digest: Option<[u8; 32]>,
    /// This node's own beat (incarnation, counter) as the peer last heard it, from the heartbeat
    /// that told [`Link::digest`]; none if a hello or a digest message told it.
    echo: Option<(u64, u64)>,
    /// A reconciliation with the peer is open: since when it last moved. One is open on a link at
    /// a time; it ends at a `ranges` that skips everything ([`DONE`]), sent or received, or is
    /// given up once it has not moved for the suspect interval, on every link, member or not.
    session: Option<Time>,
    /// The open reconciliation **feeds** this node: it gave a record new to the node, inserted or
    /// waiting for a parent (a record held already, or one not admissible, is no feed). When it
    /// first fed it, or last gave a record the core took; a feed that gives the core nothing for
    /// the suspect interval is given up, however it moves. `None` while it feeds nothing.
    fed: Option<Time>,
    /// The two digests (this node's, the peer's as it last told it) when the last reconciliation
    /// on the link ended: no other starts while both are what they were, until this node's next
    /// heartbeat to the peer. What the reconciliation gave each changes their digests, and the
    /// peer tells its own. None if this node's digest is not the one the reconciliation compared
    /// ([`Link::compared`]): what it took meanwhile, from another peer, starts the next at once.
    ended: Option<([u8; 32], Option<[u8; 32]>)>,
    /// This node's digest when it last sent the open reconciliation a `ranges`: what of its own the
    /// reconciliation compared. A [`DONE`] from the peer answers that, not a later digest.
    compared: Option<[u8; 32]>,
    join: Attempt,
    /// The digest this node last gave the peer.
    told: Option<[u8; 32]>,
    /// The incarnation of this node whose signed incarnation the peer was sent.
    told_own: Option<u64>,
    /// The signed incarnations of other nodes the peer was told or told this node, by node: not
    /// told it again (a node keeps what it is told, member or not, `pending` until it counts the
    /// node a member).
    told_of: BTreeMap<[u8; 32], u64>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Attempt {
    #[default]
    Untried,
    Sent,
    /// Refused while the peer's digest was this: tried again once it changes.
    Refused(Option<[u8; 32]>),
}

/// One call's outputs, gathered by kind and put in order at the end.
#[derive(Default)]
struct Out {
    persist: bool,
    keep: Vec<(RecordId, Vec<u8>)>,
    reply: Option<Reply>,
    sends: Vec<Output>,
    events: Vec<Event>,
}

impl Out {
    fn send(&mut self, peer: NodeId, message: &Message) {
        self.sends.push(Output::Send {
            peer,
            bytes: message.encode(),
        });
    }
}

impl Node {
    /// Boots a node from its `gossip/held` bytes, if any, with the core of its mesh, read back by
    /// the caller ([`Core::restore`]); `None` while the held bytes name no mesh.
    ///
    /// With `held`, the node is what it was, its incarnation raised by one; `entropy` is not used.
    /// Without, it is a new node of no mesh whose secret key is made from `entropy`, 32 random
    /// bytes. The first output is a `Persist`. Fails with [`Error::Config`] or [`Error::Stored`].
    pub fn boot(
        config: Config,
        held: Option<&[u8]>,
        entropy: [u8; 32],
        now: Time,
        core: Option<&mut Core>,
    ) -> Result<(Self, Vec<Output>), Error> {
        config.check()?;
        let (key, incarnation, mesh, invite) = match held {
            Some(bytes) => {
                let h = Held::decode(bytes)?;
                let incarnation = h.incarnation.checked_add(1).ok_or(Error::Stored)?;
                (h.key, incarnation, h.mesh, h.invite)
            }
            None => (SecretKey::from_bytes(&entropy), 1, None, None),
        };
        let mut node = Self {
            config,
            id: key.node_id(),
            key,
            incarnation,
            counter: 0,
            now,
            wall: Stamp::from_unix_millis(0),
            sent: VecDeque::new(),
            next_beat: None,
            quiet_until: None,
            mesh,
            invite,
            member: false,
            members: BTreeSet::new(),
            digest: None,
            health: BTreeMap::new(),
            pending: BTreeMap::new(),
            links: BTreeMap::new(),
            feeder: None,
            gave_up: false,
            held: BTreeMap::new(),
            waiting: BTreeMap::new(),
            waiting_bytes: 0,
            heads: BTreeSet::new(),
            given: BTreeSet::new(),
            older: BTreeSet::new(),
            persisted: Vec::new(),
        };
        let mut out = Out {
            persist: true,
            ..Out::default()
        };
        let mesh = node.mesh;
        node.refresh(core.as_deref().filter(|c| of(mesh, c)), false, &mut out);
        let outputs = node.finish(out);
        Ok((node, outputs))
    }

    /// Handles one input at `now` (and `wall`, the caller's wall clock, kept and never read:
    /// [`Stamp`]) with the core of [`Node::mesh`] (`None` while it names none)
    /// and returns what to do, in order. Timers that are due run first and again last; a change
    /// the caller made to the core is taken up first.
    ///
    /// A core of another mesh than [`Node::mesh`] ([`Core::mesh`]) is not this node's: the call
    /// goes as if none were handed, but for [`Command::Enter`] and [`Command::Join`], which take
    /// the core of their own mesh (and a member refuses another mesh).
    pub fn handle(
        &mut self,
        now: Time,
        wall: Stamp,
        mut core: Option<&mut Core>,
        input: Input,
    ) -> Vec<Output> {
        self.now = self.now.max(now);
        self.wall = wall;
        let mut out = Out::default();
        self.given.clear();
        let mesh = self.mesh;
        self.refresh(core.as_deref().filter(|c| of(mesh, c)), true, &mut out);
        self.run_timers(&mut out);
        match input {
            Input::Tick => {}
            Input::PeerUp(peer) => {
                self.peer_up(peer, core.as_deref().filter(|c| of(mesh, c)), &mut out);
            }
            Input::PeerDown(peer) => {
                self.peer_down(peer);
            }
            Input::Message { peer, bytes } => {
                let ours = core.as_deref_mut().filter(|c| of(mesh, c));
                self.message(peer, &bytes, ours, &mut out);
            }
            Input::Command(command) => self.command(command, core.as_deref_mut(), &mut out),
        }
        // A command may have taken up the mesh of the core it was handed.
        let mesh = self.mesh;
        let ours = core.as_deref().filter(|c| of(mesh, c));
        self.refresh(ours, true, &mut out);
        self.try_join(ours, &mut out);
        self.run_timers(&mut out);
        if let Some(core) = ours {
            self.after_feed(core, &mut out);
        }
        self.finish(out)
    }

    /// Once the reconciliation that fed this node has ended: the ones held are answered, and the
    /// node starts any it owes.
    fn after_feed(&mut self, core: &Core, out: &mut Out) {
        if let Some(f) = self.feeder
            && self.links.get(&f).is_some_and(|l| l.session.is_some())
        {
            return;
        }
        let was = self.feeder.take().is_some() | core::mem::take(&mut self.gave_up);
        if self.links.values().all(|l| l.session.is_none()) {
            // No reconciliation is open: what still waits for a parent is given again by the next.
            self.waiting.clear();
            self.waiting_bytes = 0;
        }
        let held = core::mem::take(&mut self.held);
        let any = was || !held.is_empty();
        for (peer, message) in held {
            if self.links.contains_key(&peer) {
                self.on_ranges(peer, &message, core, out);
            }
        }
        if any {
            let peers: Vec<NodeId> = self.links.keys().copied().collect();
            for peer in peers {
                self.consider_sync(peer, core, out);
            }
        }
    }

    /// When to call [`handle`](Self::handle) with [`Input::Tick`] if nothing else happens.
    pub fn next_deadline(&self) -> Option<Time> {
        let mut next = self.next_beat;
        let suspect = self.config.suspect;
        for link in self.links.values() {
            for at in [link.session, link.fed].into_iter().flatten() {
                let at = at.plus(suspect);
                next = Some(next.map_or(at, |n| n.min(at)));
            }
        }
        for seen in self.health.values() {
            let at = match seen.health {
                Health::Up => seen.rose().map(|r| r.plus(self.config.suspect)),
                Health::Suspect => seen.rise.map(|r| r.plus(self.config.down)),
                Health::Down => None,
            };
            if let Some(at) = at {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
        }
        next
    }

    /// This node's id.
    pub fn node_id(&self) -> NodeId {
        self.id
    }

    /// This node's secret key, for the host's transport and for the signer it gives the core;
    /// never sent.
    pub fn secret_key(&self) -> &SecretKey {
        &self.key
    }

    /// The mesh this node is in or joining: the mesh of the core the caller hands each call.
    pub fn mesh(&self) -> Option<MeshId> {
        self.mesh
    }

    /// The mesh this node joins with an invite: `None` unless an invite is pending.
    pub fn joining(&self) -> Option<MeshId> {
        self.invite.as_ref().map(Invite::mesh)
    }

    /// Whether the core counted this node a member at the last call.
    pub fn is_member(&self) -> bool {
        self.member
    }

    /// The members the core counted at the last call, ascending, this node among them.
    pub fn members(&self) -> impl Iterator<Item = &[u8; 32]> {
        self.members.iter()
    }

    /// What this node believes about `node`'s health. `None` unless both are members.
    pub fn health(&self, node: &NodeId) -> Option<Health> {
        if !self.member {
            return None;
        }
        if *node == self.id {
            return Some(Health::Up);
        }
        self.health.get(node.as_bytes()).map(|s| s.health)
    }

    /// The incarnation of `node` as this node knows it (as version 2).
    pub fn incarnation(&self, node: &NodeId) -> Option<u64> {
        if !self.member {
            return None;
        }
        if *node == self.id {
            return Some(self.incarnation);
        }
        self.health
            .get(node.as_bytes())
            .and_then(|s| s.beat)
            .map(|((incarnation, _), _)| incarnation)
    }

    /// The latest incarnation `node` signed, as this node holds it (as version 2).
    pub fn signed_incarnation(&self, node: &NodeId) -> Option<u64> {
        if !self.member {
            return None;
        }
        if *node == self.id {
            return Some(self.incarnation);
        }
        self.health
            .get(node.as_bytes())
            .and_then(|s| s.signed)
            .map(|(incarnation, _)| incarnation)
    }

    // ---- Derived views. ----

    fn mesh_bytes(&self) -> Option<[u8; 32]> {
        self.mesh.map(|m| *m.as_bytes())
    }

    fn same_mesh(&self, peer: &NodeId) -> bool {
        let ours = self.mesh_bytes();
        ours.is_some() && self.links.get(peer).and_then(|l| l.hello) == Some(ours)
    }

    fn quiet(&self) -> bool {
        self.quiet_until.is_some_and(|t| self.now < t)
    }

    fn member_peer(&self, peer: &NodeId) -> bool {
        self.member && self.members.contains(peer.as_bytes()) && self.same_mesh(peer)
    }

    fn hello(&self, core: Option<&Core>) -> Message {
        let mesh = self.mesh_bytes();
        Message::Hello {
            mesh,
            digest: mesh.and(core.map(|c| *c.digest().as_bytes())),
        }
    }

    fn held(&self) -> Vec<u8> {
        Held::encode(&self.key, self.incarnation, self.mesh, self.invite.as_ref())
    }

    fn finish(&mut self, out: Out) -> Vec<Output> {
        let mut outputs = Vec::new();
        if out.persist {
            let bytes = self.held();
            if bytes != self.persisted {
                self.persisted.clone_from(&bytes);
                outputs.push(Output::Persist(bytes));
            }
        }
        outputs.extend(
            out.keep
                .into_iter()
                .map(|(id, bytes)| Output::Keep { id, bytes }),
        );
        outputs.extend(out.reply.map(Output::Reply));
        outputs.extend(out.sends);
        outputs.extend(out.events.into_iter().map(Output::Event));
        outputs
    }

    // ---- The core's state, taken up. ----

    /// Takes up what the core says now: its digest (told to every peer of the mesh) and its
    /// members (added and removed, this node among them). `announce` is false at boot, where
    /// a node that was a member is not told it joined.
    fn refresh(&mut self, core: Option<&Core>, announce: bool, out: &mut Out) {
        let (Some(core), Some(mesh)) = (core, self.mesh) else {
            return;
        };
        let digest = *core.digest().as_bytes();
        if self.digest == Some(digest) {
            return;
        }
        self.digest = Some(digest);
        out.events.push(Event::DigestChanged(digest));
        let ours = Some(Some(*mesh.as_bytes()));
        // Push before pull: a few new heads made here go to every peer of the mesh at once, as
        // much of them as each may be given, before the digest that names them.
        let heads: BTreeSet<RecordId> = core.heads().into_iter().collect();
        let made: Vec<RecordId> = heads
            .iter()
            .filter(|h| !self.heads.contains(h) && !self.given.contains(h))
            .copied()
            .collect();
        self.heads = heads;
        if announce && !made.is_empty() && made.len() <= PUSH {
            for (peer, link) in &self.links {
                if link.hello == ours {
                    for m in split_records(&core.wanted(peer.as_bytes(), &made)) {
                        out.send(*peer, &m);
                    }
                }
            }
        }
        for (peer, link) in &mut self.links {
            if link.hello == ours && link.told != Some(digest) {
                link.told = Some(digest);
                out.send(*peer, &Message::Digest(digest));
            }
        }
        // Of a pair whose digests now differ, the lower key starts the reconciliation: the other
        // has told its digest already, and tells it no more while it is unchanged.
        let mesh_peers: Vec<NodeId> = self
            .links
            .iter()
            .filter(|(_, l)| l.hello == ours)
            .map(|(p, _)| *p)
            .collect();
        for peer in mesh_peers {
            self.consider_sync(peer, core, out);
        }
        let now: BTreeSet<[u8; 32]> = core.members().into_iter().collect();
        let me = *self.id.as_bytes();
        let was = self.member;
        let is = now.contains(&me);
        let mut added = BTreeSet::new();
        let mut kept = Vec::new();
        for key in now.difference(&self.members) {
            let Ok(node) = NodeId::from_bytes(*key) else {
                continue;
            };
            added.insert(node);
            out.events.push(Event::MemberAdded(node));
            if *key != me {
                let mut seen = Seen::new(node);
                seen.signed = self.pending.remove(key);
                if let Some((incarnation, signature)) = seen.signed {
                    kept.push(Statement {
                        node: *key,
                        incarnation,
                        signature,
                    });
                }
                self.health.insert(*key, seen);
            }
        }
        for key in self.members.difference(&now) {
            if let Ok(node) = NodeId::from_bytes(*key) {
                out.events.push(Event::MemberRemoved(node));
            }
            self.health.remove(key);
        }
        self.members = now;
        if is && !was {
            self.member = true;
            self.next_beat = Some(self.now);
            if self.invite.take().is_some() {
                out.persist = true;
            }
            if announce {
                out.events.push(Event::Joined(mesh));
            }
        } else if was && !is {
            self.member = false;
            self.next_beat = None;
            self.health.clear();
            self.pending.clear();
            out.events.push(Event::Removed(mesh));
        }
        if !self.member {
            return;
        }
        // What this node passed on to no one while it did not count a member (version 2's
        // `grants_changed`): a peer it now counts hears everything it holds, every other member
        // peer the signed incarnations it kept of members it now counts.
        let peers: Vec<NodeId> = self
            .links
            .keys()
            .copied()
            .filter(|p| self.member_peer(p))
            .collect();
        for peer in peers {
            if added.contains(&peer) || (is && !was) {
                self.introduce(peer, out);
                continue;
            }
            for statement in kept.iter().filter(|s| s.node != *peer.as_bytes()) {
                self.tell_of(peer, *statement, out);
            }
        }
    }

    // ---- Timers. ----

    fn run_timers(&mut self, out: &mut Out) {
        let now = self.now;
        let config = self.config;
        let quiet = self.quiet();
        // A reconciliation that stopped moving, or a feed that stopped giving anything new, is
        // given up on every link, whoever the peer is and whether this node beats or not.
        let stale: Vec<NodeId> = self
            .links
            .iter()
            .filter(|(_, l)| {
                let late = |t: Option<Time>| t.is_some_and(|t| t.plus(config.suspect) <= now);
                late(l.session) || late(l.fed)
            })
            .map(|(p, _)| *p)
            .collect();
        for peer in stale {
            self.give_up(peer, out);
        }
        for seen in self.health.values_mut() {
            if quiet && seen.left.is_some() {
                continue;
            }
            let health = seen.judge(now, &config);
            if health != seen.health {
                seen.health = health;
                out.events.push(Event::Health {
                    node: seen.node,
                    health,
                });
            }
        }
        if let Some(due) = self.next_beat
            && due <= now
        {
            self.counter = self.counter.saturating_add(1);
            let next = due.plus(config.heartbeat);
            self.next_beat = Some(if next <= now {
                now.plus(config.heartbeat)
            } else {
                next
            });
            if let Some(message) = self.heartbeat(None) {
                self.note_sent();
                let bytes = message.encode();
                // Past what one heartbeat holds, each peer's is made to carry its own beat.
                let each = self.health.len() >= MAX_BEATS;
                let peers: Vec<NodeId> = self
                    .links
                    .keys()
                    .copied()
                    .filter(|p| self.member_peer(p))
                    .collect();
                for peer in peers {
                    self.tell_own(peer, out);
                    if let Some(link) = self.links.get_mut(&peer) {
                        // One may start again for the same digests (a record whose parents had
                        // not arrived is given again).
                        link.ended = None;
                    }
                    let bytes = match each.then(|| self.heartbeat(Some(&peer))).flatten() {
                        Some(own) => own.encode(),
                        None => bytes.clone(),
                    };
                    out.sends.push(Output::Send { peer, bytes });
                }
            }
        }
    }

    /// Ends the open reconciliation on `peer`'s link, saying so with [`DONE`]; what is held and
    /// owed starts at the end of the call ([`Node::after_feed`]).
    fn give_up(&mut self, peer: NodeId, out: &mut Out) {
        if let Some(link) = self.links.get_mut(&peer)
            && link.session.take().is_some()
        {
            link.fed = None;
            link.compared = None;
            self.gave_up = true;
            out.send(peer, &Message::Ranges(DONE.to_vec()));
        }
    }

    /// A member's reconciliation does not wait behind a feed from a peer the core does not count
    /// a member: that feed is ended, and `peer`'s goes on.
    fn yield_to(&mut self, peer: NodeId, core: &Core, out: &mut Out) {
        if let Some(f) = self.feeder
            && f != peer
            && core.is_member(peer.as_bytes())
            && !core.is_member(f.as_bytes())
        {
            self.feeder = None;
            self.give_up(f, out);
        }
    }

    /// Notes the first sending of this node's current beat: what a peer's echo of it stamps.
    fn note_sent(&mut self) {
        let beat = (self.incarnation, self.counter);
        if self.sent.iter().any(|&(i, c, _, _)| (i, c) == beat) {
            return;
        }
        self.sent.push_back((beat.0, beat.1, self.wall, self.now));
        while self.sent.len() > BEATS_KEPT {
            self.sent.pop_front();
        }
    }

    /// When this node first sent its beat `echo`, if it is of its current incarnation and one of
    /// its last [`BEATS_KEPT`]: the stamp of an in-step on it.
    fn sent_at(&self, echo: (u64, u64)) -> Option<Stamp> {
        if echo.0 != self.incarnation {
            return None;
        }
        let &(_, _, wall, at) = self.sent.iter().find(|&&(i, c, _, _)| (i, c) == echo)?;
        if mutated!(StampByAge) {
            // Deliberately wrong: the wall clock now, less the age by this machine's own clock.
            let age = self.now.as_millis().saturating_sub(at.as_millis());
            return Some(Stamp::from_unix_millis(
                self.wall.as_unix_millis().saturating_sub(age),
            ));
        }
        let _ = at;
        Some(wall)
    }

    /// A heartbeat; one for `to` carries `to`'s beat as this node last heard it, which is its
    /// echo ([`Event::InStep`]), however many nodes there are.
    fn heartbeat(&self, to: Option<&NodeId>) -> Option<Message> {
        if !self.member || self.quiet() {
            return None;
        }
        let digest = self.digest?;
        let beat = |seen: &Seen| seen.beat.map(|(b, rose)| (b, rose.age_at(self.now)));
        // The lowest node ids that fit one message, and this node's own beat always.
        let mut beats: BTreeMap<_, _> = (self.health.iter())
            .filter_map(|(node, seen)| beat(seen).map(|b| (*node, b)))
            .take(MAX_BEATS - 1)
            .collect();
        if let Some(to) = to
            && !beats.contains_key(to.as_bytes())
            && let Some(b) = self.health.get(to.as_bytes()).and_then(beat)
        {
            if beats.len() >= MAX_BEATS - 1
                && let Some(last) = beats.keys().next_back().copied()
            {
                beats.remove(&last);
            }
            beats.insert(*to.as_bytes(), b);
        }
        beats.insert(*self.id.as_bytes(), ((self.incarnation, self.counter), 0));
        Some(Message::Heartbeat {
            digest,
            beats: beats
                .into_iter()
                .map(|(node, ((incarnation, counter), age))| Beat {
                    node,
                    incarnation,
                    counter,
                    age,
                })
                .collect(),
        })
    }

    // ---- Links. ----

    fn peer_up(&mut self, peer: NodeId, core: Option<&Core>, out: &mut Out) {
        if peer == self.id {
            return;
        }
        let hello = self.hello(core);
        let told = match &hello {
            Message::Hello { digest, .. } => *digest,
            _ => None,
        };
        self.links.insert(
            peer,
            Link {
                told,
                ..Link::default()
            },
        );
        out.send(peer, &hello);
    }

    fn peer_down(&mut self, peer: NodeId) {
        self.links.remove(&peer);
    }

    /// A hello on every link, after this node's mesh changed. A member closes links to peers
    /// that named another mesh, saying so first.
    fn say_hello(&mut self, core: Option<&Core>, out: &mut Out) {
        let hello = self.hello(core);
        let told = match &hello {
            Message::Hello { digest, .. } => *digest,
            _ => None,
        };
        let ours = self.mesh_bytes();
        let member = self.member;
        for (peer, link) in &mut self.links {
            out.send(*peer, &hello);
            link.told = told;
            link.session = None;
            link.fed = None;
            link.ended = None;
            // A mesh of its own: what the peer was told of the last one is no help.
            link.told_own = None;
            link.told_of.clear();
            if member
                && let Some(Some(theirs)) = link.hello
                && Some(theirs) != ours
            {
                out.send(*peer, &Message::Refused(other_mesh()));
                out.sends.push(Output::Close(*peer));
            }
        }
    }

    // ---- Messages. ----

    fn message(&mut self, peer: NodeId, bytes: &[u8], core: Option<&mut Core>, out: &mut Out) {
        let Some(link) = self.links.get(&peer) else {
            return;
        };
        if link.hello.is_none() && is_older_hello(bytes) {
            out.sends.push(Output::Close(peer));
            if self.older.insert(peer) {
                out.events.push(Event::OlderPeer(peer));
            }
            return;
        }
        let Ok(message) = Message::decode(bytes) else {
            return;
        };
        if let Message::Heartbeat { beats, .. } = &message
            && !self.names_nodes(beats)
        {
            return;
        }
        if let Message::Hello { mesh, digest } = message {
            self.on_hello(peer, mesh, digest, core.as_deref(), out);
            return;
        }
        if link.hello.is_none() {
            return;
        }
        if let Message::Refused(code) = message {
            self.on_refused(peer, code, out);
            return;
        }
        if !self.same_mesh(&peer) {
            return;
        }
        let Some(core) = core else {
            return;
        };
        match message {
            Message::Digest(digest) => self.on_digest(peer, digest, None, core, out),
            Message::Ranges(m) => self.on_ranges(peer, &m, core, out),
            Message::Records(records) => {
                let (new, waits) = self.on_records(&records, core, out);
                if (new || waits) && self.links.get(&peer).is_some_and(|l| l.session.is_some()) {
                    self.yield_to(peer, core, out);
                    let now = self.now;
                    if let Some(link) = self.links.get_mut(&peer) {
                        // A record that waits for its parent feeds the node, and a feed keeps
                        // its time only by records it inserts.
                        if new || link.fed.is_none() {
                            link.fed = Some(now);
                        }
                    }
                    self.feeder.get_or_insert(peer);
                }
            }
            Message::Want(ids) => self.on_want(peer, &ids, core, out),
            Message::Heartbeat { digest, beats } => {
                // This node's own beat as the peer last heard it, beside the digest it told.
                let me = *self.id.as_bytes();
                let echo =
                    (beats.iter().find(|b| b.node == me)).map(|b| (b.incarnation, b.counter));
                self.on_beats(peer, &beats, core, out);
                self.on_digest(peer, digest, echo, core, out);
            }
            Message::Join(record) => self.on_join(peer, record, core, out),
            Message::Leaving(s) => self.on_leaving(peer, &s, bytes, core, out),
            Message::Incarnation(s) => self.on_incarnation(peer, &s, core, out),
            Message::Hello { .. } | Message::Refused(_) => {}
        }
    }

    /// Whether every entry of a heartbeat names a valid node id.
    fn names_nodes(&self, beats: &[Beat]) -> bool {
        beats.iter().all(|beat| {
            beat.node == *self.id.as_bytes()
                || self.health.contains_key(&beat.node)
                || NodeId::from_bytes(beat.node).is_ok()
        })
    }

    fn on_hello(
        &mut self,
        peer: NodeId,
        mesh: Option<[u8; 32]>,
        digest: Option<[u8; 32]>,
        core: Option<&Core>,
        out: &mut Out,
    ) {
        let ours = self.mesh_bytes();
        let member = self.member;
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        let again = link.hello.is_some();
        let told = link.told;
        if link.hello != Some(mesh) {
            link.join = Attempt::Untried;
            link.session = None;
            link.fed = None;
            link.ended = None;
            // The peer names another mesh: it kept nothing it was told of this node's.
            link.told_own = None;
            link.told_of.clear();
        }
        link.hello = Some(mesh);
        link.digest = digest;
        link.echo = None;
        if mesh.is_none() || mesh != ours {
            // A member has nothing for a node of another mesh, and says why.
            if member && mesh.is_some() {
                out.send(peer, &Message::Refused(other_mesh()));
                out.sends.push(Output::Close(peer));
            }
            return;
        }
        let Some(core) = core else {
            return;
        };
        let mine = *core.digest().as_bytes();
        if again || (told != Some(mine) && digest != Some(mine)) {
            if let Some(link) = self.links.get_mut(&peer) {
                link.told = Some(mine);
            }
            out.send(peer, &Message::Digest(mine));
        }
        self.introduce(peer, out);
        if self.member_peer(&peer)
            && let Some(message) = self.heartbeat(Some(&peer))
        {
            self.note_sent();
            out.send(peer, &message);
        }
        self.consider_sync(peer, core, out);
    }

    /// The peer's digest, and this node's beat as the peer last heard it if a heartbeat told both.
    fn on_digest(
        &mut self,
        peer: NodeId,
        digest: [u8; 32],
        echo: Option<(u64, u64)>,
        core: &Core,
        out: &mut Out,
    ) {
        let mut changed = false;
        if let Some(link) = self.links.get_mut(&peer) {
            changed = link.digest != Some(digest);
            link.digest = Some(digest);
            link.echo = echo;
        }
        if changed {
            self.introduce(peer, out);
        }
        self.consider_sync(peer, core, out);
    }

    /// Of two digests that differ, the lower key starts a reconciliation unless one is open on the
    /// link; the other tells its digest, once.
    fn consider_sync(&mut self, peer: NodeId, core: &Core, out: &mut Out) {
        if !self.same_mesh(&peer) {
            return;
        }
        let mine = *core.digest().as_bytes();
        let lower = self.id.as_bytes() < peer.as_bytes();
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        let Some(theirs) = link.digest else {
            return;
        };
        if theirs == mine {
            // In step with a member peer (`spec/freshness.md`), as of when this node sent the beat
            // the peer echoed beside this digest. No echo, one of another incarnation or one this
            // node did not send among its last: the same sets, and no stamp.
            let echo = link.echo;
            if core.is_member(peer.as_bytes()) {
                let sent = echo.and_then(|e| self.sent_at(e));
                out.events.push(Event::InStep { peer, sent });
            }
            return;
        }
        if lower {
            if link.session.is_some() || link.ended == Some((mine, Some(theirs))) {
                return;
            }
            // While another peer feeds this node, it starts none (one feed at a time), unless the
            // peer is a member and the feed is not.
            self.yield_to(peer, core, out);
            if self.feeder.is_some_and(|f| f != peer) {
                return;
            }
            if let Some(link) = self.links.get_mut(&peer) {
                link.session = Some(self.now);
                link.fed = None;
                link.compared = Some(mine);
                out.send(
                    peer,
                    &Message::Ranges(core.reconcile_start(peer.as_bytes())),
                );
            }
        } else if link.told != Some(mine) {
            link.told = Some(mine);
            out.send(peer, &Message::Digest(mine));
        }
    }

    /// A reconciliation's message: the records the peer lacks, the ids this node lacks, the next
    /// message, each as the core gives them.
    /// The end of a reconciliation is a message that answers it with nothing more is needed.
    fn on_ranges(&mut self, peer: NodeId, message: &[u8], core: &Core, out: &mut Out) {
        // One feed at a time: while another peer gives this node records, a reconciliation started
        // on another link waits, and one that gives it records as well is ended; but a member's
        // does not wait behind a feed from a peer that is not one.
        if message != DONE {
            self.yield_to(peer, core, out);
        }
        if message != DONE
            && let Some(f) = self.feeder
            && f != peer
            && let Some(link) = self.links.get_mut(&peer)
        {
            if link.session.is_none() {
                self.held.insert(peer, message.to_vec());
                return;
            }
            if link.fed.is_some() {
                link.session = None;
                link.fed = None;
                link.compared = None;
                out.send(peer, &Message::Ranges(DONE.to_vec()));
                return;
            }
        }
        let Ok(answer) = core.reconcile(peer.as_bytes(), message) else {
            return;
        };
        for m in split_records(&answer.give) {
            out.send(peer, &m);
        }
        let want: Vec<[u8; 32]> = answer.want.iter().map(|id| *id.as_bytes()).collect();
        for m in split_want(&want) {
            out.send(peer, &m);
        }
        let now = self.now;
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        match answer.reply {
            Some(reply) if !reply.is_empty() => {
                if link.session.is_none() {
                    link.fed = None;
                }
                link.session = Some(now);
                link.compared = Some(*core.digest().as_bytes());
                out.send(peer, &Message::Ranges(reply));
            }
            _ => {
                // Nothing more is needed: said, unless the peer said it; and the link is free. What
                // it compared of this node's: what it holds now, if this node found nothing more
                // needed; what it held when it last sent `ranges`, if the peer did. A record taken
                // since is not covered, and leaves no stamp.
                let mine = *core.digest().as_bytes();
                let compared = if message == DONE {
                    link.compared
                } else {
                    Some(mine)
                };
                link.ended = (compared == Some(mine)).then_some((mine, link.digest));
                link.compared = None;
                link.session = None;
                link.fed = None;
                // If this one fed the node, the next may start, and those held are answered, at the
                // end of this call (`after_feed`).
                if message != DONE {
                    out.send(peer, &Message::Ranges(DONE.to_vec()));
                }
                self.consider_sync(peer, core, out);
            }
        }
    }

    fn on_want(&mut self, peer: NodeId, ids: &[[u8; 32]], core: &Core, out: &mut Out) {
        let ids: Vec<RecordId> = ids.iter().map(|id| RecordId::from_bytes(*id)).collect();
        for m in split_records(&core.wanted(peer.as_bytes(), &ids)) {
            out.send(peer, &m);
        }
    }

    /// Records from a peer of the mesh, each inserted in order; each new one kept. One whose
    /// parent is missing waits for it, and is inserted after it. Whether any was new to the core,
    /// and whether any waits.
    fn on_records(&mut self, records: &[Vec<u8>], core: &mut Core, out: &mut Out) -> (bool, bool) {
        let mut new = false;
        let mut waits = false;
        let mut queue: alloc::collections::VecDeque<Vec<u8>> = records.iter().cloned().collect();
        while let Some(record) = queue.pop_front() {
            let id = match core.insert(&record) {
                Ok(Inserted::New(id) | Inserted::Lower(id)) => {
                    new = true;
                    self.given.insert(id);
                    out.keep.push((id, record));
                    id
                }
                Ok(Inserted::Held(id)) => id,
                Ok(_) => continue,
                Err(no) if no.reason() == Reason::MissingParents => {
                    if let Some(parent) = no.missing().first()
                        && self.waiting_bytes.saturating_add(record.len()) <= WAITING
                    {
                        self.waiting_bytes = self.waiting_bytes.saturating_add(record.len());
                        self.waiting.entry(*parent).or_default().push(record);
                        waits = true;
                    }
                    continue;
                }
                Err(no) => {
                    out.events.push(Event::Line(String::from(no.line())));
                    continue;
                }
            };
            for child in self.waiting.remove(&id).unwrap_or_default() {
                self.waiting_bytes = self.waiting_bytes.saturating_sub(child.len());
                queue.push_back(child);
            }
        }
        (new, waits)
    }

    // ---- Health. ----

    fn on_beats(&mut self, peer: NodeId, beats: &[Beat], _core: &Core, out: &mut Out) {
        let now = self.now;
        let config = self.config;
        if !self.member || !self.members.contains(peer.as_bytes()) {
            return;
        }
        let mut raise = None;
        for beat in beats {
            let value = (beat.incarnation, beat.counter);
            if beat.node == *self.id.as_bytes() {
                if beat.incarnation == self.incarnation && beat.counter > self.counter {
                    raise.get_or_insert(beat.incarnation);
                }
                continue;
            }
            let Some(seen) = self.health.get_mut(&beat.node) else {
                continue;
            };
            if beat.age == TOO_OLD || !seen.signed_for(beat.incarnation) {
                continue;
            }
            let heard = seen.heard();
            if seen.take(value, Moment::before(now, beat.age), now) {
                let health = seen.judge(now, &config);
                if health != seen.health || !heard {
                    seen.health = health;
                    out.events.push(Event::Health {
                        node: seen.node,
                        health,
                    });
                }
            }
        }
        if let Some(incarnation) = raise {
            self.raise_past(incarnation, out);
        }
    }

    /// A member's word that it leaves, from a member peer: news and said by that member (the
    /// core's check), it leaves the member `down` and goes on to every other member peer, once.
    fn on_leaving(
        &mut self,
        peer: NodeId,
        leaving: &Statement,
        bytes: &[u8],
        core: &Core,
        out: &mut Out,
    ) {
        let now = self.now;
        let config = self.config;
        let quiet = self.quiet();
        if !self.member_peer(&peer) {
            return;
        }
        let Some(seen) = self.health.get_mut(&leaving.node) else {
            return;
        };
        if !seen.leaves(leaving.incarnation)
            || !core.said(
                Said::Leaves,
                &leaving.node,
                leaving.incarnation,
                &leaving.signature,
            )
        {
            return;
        }
        let heard = seen.heard();
        seen.left = Some((leaving.incarnation, leaving.signature));
        let health = seen.judge(now, &config);
        if !quiet && (health != seen.health || !heard) {
            seen.health = health;
            out.events.push(Event::Health {
                node: seen.node,
                health,
            });
        }
        let node = seen.node;
        self.relay(peer, node, bytes, out);
    }

    /// Sends `bytes` to every member peer but `from` and `about`.
    fn relay(&self, from: NodeId, about: NodeId, bytes: &[u8], out: &mut Out) {
        for p in self.links.keys() {
            if *p != from && *p != about && self.member_peer(p) {
                out.sends.push(Output::Send {
                    peer: *p,
                    bytes: bytes.to_vec(),
                });
            }
        }
    }

    // ---- Signed incarnations. ----

    /// What a statement of this node's signs: the mesh id, its id and the incarnation.
    fn signed(&self, incarnation: u64) -> Option<[u8; 72]> {
        let mesh = self.mesh?;
        let mut signed = [0u8; 72];
        let (m, rest) = signed.split_at_mut(32);
        let (n, i) = rest.split_at_mut(32);
        m.copy_from_slice(mesh.as_bytes());
        n.copy_from_slice(self.id.as_bytes());
        i.copy_from_slice(&incarnation.to_be_bytes());
        Some(signed)
    }

    fn tell_own(&mut self, peer: NodeId, out: &mut Out) {
        let incarnation = self.incarnation;
        if self.quiet()
            || !self.member
            || self
                .links
                .get(&peer)
                .is_none_or(|l| l.told_own == Some(incarnation))
        {
            return;
        }
        let Some(signed) = self.signed(incarnation) else {
            return;
        };
        let statement = Statement {
            node: *self.id.as_bytes(),
            incarnation,
            signature: self.key.sign_incarnation(&signed),
        };
        if let Some(link) = self.links.get_mut(&peer) {
            link.told_own = Some(incarnation);
        }
        out.send(peer, &Message::Incarnation(statement));
    }

    /// What a peer of the mesh needs before beats: this node's signed incarnation, every other
    /// member's it holds, and the words of members `down` since they left.
    fn introduce(&mut self, peer: NodeId, out: &mut Out) {
        if !self.member || !self.same_mesh(&peer) {
            return;
        }
        self.tell_own(peer, out);
        let signed: Vec<Statement> = self
            .health
            .values()
            .filter(|seen| seen.node != peer)
            .filter_map(|seen| {
                seen.signed.map(|(incarnation, signature)| Statement {
                    node: *seen.node.as_bytes(),
                    incarnation,
                    signature,
                })
            })
            .collect();
        for statement in signed {
            self.tell_of(peer, statement, out);
        }
        for seen in self.health.values() {
            if seen.node == peer {
                continue;
            }
            if let Some((incarnation, signature)) = seen.left
                && seen.beat.is_none_or(|((held, _), _)| held <= incarnation)
            {
                out.send(
                    peer,
                    &Message::Leaving(Statement {
                        node: *seen.node.as_bytes(),
                        incarnation,
                        signature,
                    }),
                );
            }
        }
    }

    fn raise_past(&mut self, incarnation: u64, out: &mut Out) {
        match incarnation.checked_add(1) {
            Some(next) => {
                self.incarnation = next;
                self.counter = 0;
                out.persist = true;
            }
            None => out.events.push(Event::IncarnationSpent),
        }
    }

    /// A member's signed incarnation, from a peer of the mesh, checked by the core: held if it
    /// is later than the one held, and passed on once; one of a node not counted a member yet,
    /// kept for when it is; this node's own, later than its current one, moved past.
    fn on_incarnation(&mut self, peer: NodeId, statement: &Statement, core: &Core, out: &mut Out) {
        // The peer holds what it sends: it is not told it back.
        if let Some(link) = self.links.get_mut(&peer) {
            let told = link.told_of.entry(statement.node).or_default();
            *told = (*told).max(statement.incarnation);
        }
        let said = |s: &Statement| core.said(Said::Runs, &s.node, s.incarnation, &s.signature);
        if statement.node == *self.id.as_bytes() {
            if self.member && statement.incarnation > self.incarnation && said(statement) {
                self.raise_past(statement.incarnation, out);
            }
            return;
        }
        let Some(seen) = self.health.get_mut(&statement.node) else {
            if self
                .pending
                .get(&statement.node)
                .is_none_or(|(held, _)| statement.incarnation > *held)
                && (self.pending.len() < MAX_PENDING || self.pending.contains_key(&statement.node))
                && said(statement)
            {
                self.pending
                    .insert(statement.node, (statement.incarnation, statement.signature));
            }
            return;
        };
        if seen
            .signed
            .is_some_and(|(held, _)| statement.incarnation <= held)
            || !said(statement)
        {
            return;
        }
        seen.signed = Some((statement.incarnation, statement.signature));
        let node = seen.node;
        let statement = *statement;
        let peers: Vec<NodeId> = self
            .links
            .keys()
            .copied()
            .filter(|p| *p != peer && *p != node && self.member_peer(p))
            .collect();
        for p in peers {
            self.tell_of(p, statement, out);
        }
    }

    /// Tells `peer` another member's signed incarnation, unless it was told that one or a later
    /// one on this link, or told it this node.
    fn tell_of(&mut self, peer: NodeId, statement: Statement, out: &mut Out) {
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        if link
            .told_of
            .get(&statement.node)
            .is_some_and(|told| *told >= statement.incarnation)
        {
            return;
        }
        link.told_of.insert(statement.node, statement.incarnation);
        out.send(peer, &Message::Incarnation(statement));
    }

    // ---- Joining. ----

    /// A join from the link's peer: the core makes the grant, or refuses with its code.
    fn on_join(&mut self, peer: NodeId, record: Vec<u8>, core: &mut Core, out: &mut Out) {
        let Some(mesh) = self.mesh else {
            return;
        };
        if Invite::new(mesh, record.clone()).is_err() {
            // Not an invite of this mesh's profile: dropped as a message that does not decode.
            return;
        }
        match core.join(peer.as_bytes(), &record) {
            Ok(Joined::Admitted { id, record }) => out.keep.push((id, record)),
            Ok(_) => {
                let mine = *core.digest().as_bytes();
                if let Some(link) = self.links.get_mut(&peer) {
                    link.told = Some(mine);
                }
                out.send(peer, &Message::Digest(mine));
            }
            Err(no) => {
                out.events.push(Event::Line(String::from(no.line())));
                out.send(peer, &Message::Refused(JoinCode::of(no.reason()).byte()));
            }
        }
    }

    fn on_refused(&mut self, peer: NodeId, code: u8, out: &mut Out) {
        if code == other_mesh() {
            out.events.push(Event::OtherMesh(peer));
        }
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        if link.join != Attempt::Sent {
            return;
        }
        link.join = Attempt::Refused(link.digest);
        if let Some(code) = JoinCode::from_byte(code) {
            out.events.push(Event::JoinRefused { peer, code });
        }
    }

    /// Presents the pending invite to the first peer, in ascending order of key, that the
    /// candidate counts a member and that has not refused it since its digest last changed. One
    /// peer at a time.
    fn try_join(&mut self, core: Option<&Core>, out: &mut Out) {
        let (Some(invite), Some(core)) = (&self.invite, core) else {
            return;
        };
        if self.member || self.links.values().any(|l| l.join == Attempt::Sent) {
            return;
        }
        let mesh = Some(Some(*invite.mesh().as_bytes()));
        for (peer, link) in &mut self.links {
            if link.hello != mesh || !core.is_member(peer.as_bytes()) {
                continue;
            }
            let ready = match link.join {
                Attempt::Untried => true,
                Attempt::Sent => false,
                Attempt::Refused(at) => link.digest != at,
            };
            if ready {
                link.join = Attempt::Sent;
                out.send(*peer, &Message::Join(invite.record().to_vec()));
                return;
            }
        }
    }

    // ---- Commands. ----

    fn command(&mut self, command: Command, core: Option<&mut Core>, out: &mut Out) {
        let mesh = self.mesh;
        let reply = match command {
            Command::Enter { admission } => self.enter(&admission, core, out),
            Command::Invite { token } => {
                match core.filter(|c| of(mesh, c)).and_then(|c| c.invite(token)) {
                    Some(invite) if self.member => Reply::Invite(invite),
                    _ => Reply::Refused(Refused::NotAMember),
                }
            }
            Command::Join { invite } => self.join(invite, core.as_deref(), out),
            Command::Leave => self.leave(out),
        };
        out.reply = Some(reply);
    }

    /// Takes up a new mesh: what was known of the last one is dropped, and every link hears a
    /// hello.
    fn switch(&mut self, mesh: MeshId, core: Option<&Core>, out: &mut Out) {
        if self.mesh == Some(mesh) {
            return;
        }
        self.mesh = Some(mesh);
        self.member = false;
        self.members.clear();
        self.digest = None;
        self.health.clear();
        self.pending.clear();
        self.next_beat = None;
        for link in self.links.values_mut() {
            link.join = Attempt::Untried;
        }
        out.persist = true;
        self.say_hello(core, out);
    }

    fn enter(
        &mut self,
        admission: &bramble_access::hook::Admission,
        core: Option<&mut Core>,
        out: &mut Out,
    ) -> Reply {
        let mesh = admission.mesh();
        if self.member && self.mesh != Some(mesh) {
            return Reply::Refused(Refused::OtherMesh);
        }
        let Some(core) = core.filter(|c| c.mesh() == mesh) else {
            return Reply::Refused(Refused::NoCore);
        };
        let mut lines = Vec::new();
        for record in admission.records() {
            match core.insert(record) {
                Ok(Inserted::New(id) | Inserted::Lower(id)) => {
                    out.keep.push((id, record.to_vec()));
                }
                Ok(_) => {}
                Err(no) => lines.push(String::from(no.line())),
            }
        }
        if let Err(no) = core.entered(self.id.as_bytes()) {
            lines.push(String::from(no.line()));
            return Reply::Refused(Refused::NotAdmitted(lines));
        }
        if self.invite.take().is_some() {
            out.persist = true;
        }
        self.switch(mesh, Some(core), out);
        Reply::Entered(mesh)
    }

    fn join(&mut self, invite: Invite, core: Option<&Core>, out: &mut Out) -> Reply {
        let mesh = invite.mesh();
        if self.member {
            return if self.mesh == Some(mesh) {
                Reply::Entered(mesh)
            } else {
                Reply::Refused(Refused::OtherMesh)
            };
        }
        let Some(core) = core.filter(|c| c.mesh() == mesh) else {
            return Reply::Refused(Refused::NoCore);
        };
        self.invite = Some(invite);
        out.persist = true;
        for link in self.links.values_mut() {
            link.join = Attempt::Untried;
        }
        self.switch(mesh, Some(core), out);
        Reply::Joining(mesh)
    }

    /// `leave` (decision 0063), as version 2, signed over the mesh id.
    fn leave(&mut self, out: &mut Out) -> Reply {
        let incarnation = self.incarnation;
        let (true, Some(signed)) = (self.member, self.signed(incarnation)) else {
            return Reply::Refused(Refused::NotAMember);
        };
        let bytes = Message::Leaving(Statement {
            node: *self.id.as_bytes(),
            incarnation,
            signature: self.key.sign_leaving(&signed),
        })
        .encode();
        for peer in self.links.keys().filter(|p| self.member_peer(p)) {
            out.sends.push(Output::Send {
                peer: *peer,
                bytes: bytes.clone(),
            });
        }
        self.raise_past(incarnation, out);
        let until = self.now.plus(self.config.down);
        self.quiet_until = Some(until);
        self.next_beat = Some(until);
        Reply::Leaving
    }
}

impl fmt::Debug for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Node")
            .field("id", &self.id)
            .field("incarnation", &self.incarnation)
            .field("counter", &self.counter)
            .field("mesh", &self.mesh)
            .field("member", &self.member)
            .field("links", &self.links.len())
            .finish_non_exhaustive()
    }
}

/// The core's code for a peer of another mesh, which a member sends before it closes the link.
fn other_mesh() -> u8 {
    JoinCode::of(Reason::OtherMesh).byte()
}

/// Whether `core` is the core of `mesh`, the node's: a machine handed the core of another mesh
/// takes nothing from it.
fn of(mesh: Option<MeshId>, core: &Core) -> bool {
    mesh == Some(core.mesh())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::Moment;

    /// In a mesh of more members than one heartbeat holds (1,259), the sender's own beat is in
    /// every heartbeat it sends, whatever its key: before, the lowest 1,259 keys were taken, and a
    /// member above them left out its own beat.
    #[test]
    fn a_heartbeat_always_carries_its_own_beat() {
        let secrets: Vec<[u8; 32]> = (0..1_400u32)
            .map(|n| {
                let mut s = [9u8; 32];
                s[..4].copy_from_slice(&n.to_be_bytes());
                s
            })
            .collect();
        let id = |s: &[u8; 32]| SecretKey::from_bytes(s).node_id();
        let top = *secrets.iter().max_by_key(|s| *id(s).as_bytes()).unwrap();
        let now = Time::from_millis(0);
        let (mut node, _) = Node::boot(Config::default(), None, top, now, None).unwrap();
        node.member = true;
        node.digest = Some([0; 32]);
        for s in secrets.iter().filter(|s| **s != top) {
            let mut seen = Seen::new(id(s));
            seen.beat = Some(((1, 1), Moment::before(now, 0)));
            node.health.insert(*id(s).as_bytes(), seen);
        }
        let Some(message) = node.heartbeat(None) else {
            panic!("a member beats");
        };
        let bytes = message.encode();
        assert!(bytes.len() <= MAX_MESSAGE);
        let Ok(Message::Heartbeat { beats, .. }) = Message::decode(&bytes) else {
            panic!("a heartbeat decodes");
        };
        assert_eq!(beats.len(), MAX_BEATS);
        let own = beats.last().unwrap();
        assert_eq!(own.node, *node.id.as_bytes());
        assert_eq!((own.incarnation, own.age), (1, 0));

        // The heartbeat for a peer of a high id, past the lowest that fit: it carries that peer's
        // beat as this node last heard it (its echo, decision 0087), this node's own, and no more
        // than one message holds.
        let to = (secrets.iter().filter(|s| **s != top))
            .map(id)
            .max_by_key(|n| *n.as_bytes())
            .unwrap();
        assert!(
            !beats.iter().any(|b| b.node == *to.as_bytes()),
            "not among the lowest"
        );
        node.health.get_mut(to.as_bytes()).unwrap().beat = Some(((1, 7), Moment::before(now, 0)));
        let Some(message) = node.heartbeat(Some(&to)) else {
            panic!("a member beats");
        };
        let bytes = message.encode();
        assert!(bytes.len() <= MAX_MESSAGE, "{} bytes", bytes.len());
        let Ok(Message::Heartbeat { beats, .. }) = Message::decode(&bytes) else {
            panic!("a heartbeat decodes");
        };
        assert!(beats.len() <= MAX_BEATS);
        let theirs = beats.iter().find(|b| b.node == *to.as_bytes()).unwrap();
        assert_eq!((theirs.incarnation, theirs.counter), (1, 7));
        let own = beats
            .iter()
            .find(|b| b.node == *node.id.as_bytes())
            .unwrap();
        assert_eq!((own.incarnation, own.age), (1, 0));
    }
}
