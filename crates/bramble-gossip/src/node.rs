//! The machine: one node's protocol state, driven by inputs.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::fmt;

use bramble_membership::{
    Conflict, Digest, Error as MembershipError, Grant, GrantId, GrantSet, Invite, MeshId, NodeId,
    SecretKey,
};

use crate::message::{Beat, GRANTS_HEADER, MAX_MESSAGE, Message, Statement};
use crate::stored::Stored;
use crate::time::{Moment, TOO_OLD};
use crate::{Command, Config, Error, Event, Health, Input, Output, Refusal, Reply, Time};

/// The most grants a node holds for one mesh. Past this a node takes no more grants. It keeps
/// every message within [`MAX_MESSAGE`]: an `Ids` message of this many ids is 32 KiB, and a
/// `Heartbeat` naming this many members is 52 KiB.
pub(crate) const MAX_GRANTS: usize = 1024;

/// The state machine of one node: grant sync, health and joining.
///
/// It holds the node's key, its grant set (none while unclaimed), what it believes about
/// every member's health, and its links. It does no I/O, reads no clock and draws no
/// randomness: [`handle`](Self::handle) takes the current time and one input and returns
/// what to do, and [`next_deadline`](Self::next_deadline) says when to call again if nothing
/// else happens. See the crate docs for the rules.
#[derive(Clone)]
pub struct Node {
    config: Config,
    key: SecretKey,
    id: NodeId,
    /// Raised at every boot and persisted; orders this node's heartbeat counters.
    incarnation: u64,
    counter: u64,
    now: Time,
    /// When the next heartbeat is due. `None` while not a member.
    next_beat: Option<Time>,
    /// Until when this node is leaving (decision 0063): after `leave`, it sends no heartbeat
    /// and takes no word of leaving for the `down` interval.
    quiet_until: Option<Time>,
    mesh: Option<Mesh>,
    joining: Option<Joining>,
    links: BTreeMap<NodeId, Link>,
    /// The bytes last handed out to persist.
    persisted: Vec<u8>,
}

/// A member's state: its grant set and what it derives from it.
#[derive(Clone)]
struct Mesh {
    grants: GrantSet,
    members: BTreeSet<NodeId>,
    conflicts: Vec<Conflict>,
    /// The digest last reported; `None` before the first report.
    digest: Option<Digest>,
    /// Every member but this node, by the bytes of its id (as heartbeats name it).
    health: BTreeMap<[u8; 32], Seen>,
    /// Signed incarnations, verified, of nodes this node does not count members yet: taken up
    /// when they become members (a joiner's, heard before its grant). At most [`MAX_GRANTS`].
    pending: BTreeMap<[u8; 32], (u64, [u8; 64])>,
}

/// An unclaimed node's pending join.
#[derive(Clone)]
struct Joining {
    invite: Invite,
    /// The grants of the invite's mesh gathered so far, from any peer that names that mesh.
    candidate: Option<GrantSet>,
    /// The members of `candidate`: the peers that have proven membership.
    proven: BTreeSet<NodeId>,
    /// The peer the invite was last sent to, while its answer is awaited.
    target: Option<NodeId>,
}

impl Joining {
    fn new(invite: Invite) -> Self {
        Self {
            invite,
            candidate: None,
            proven: BTreeSet::new(),
            target: None,
        }
    }
}

/// What this node knows about one link.
#[derive(Clone, Default)]
struct Link {
    /// The mesh the peer named in its last `Hello`; `None` until it sends one.
    hello: Option<Option<MeshId>>,
    /// The peer's digest, as it last told us.
    digest: Option<Digest>,
    /// While an `Ids` is unanswered: the peer's digest when it was sent.
    asked: Option<Option<Digest>>,
    join: Attempt,
    /// The digest this node last gave the peer, in a `Hello` or a `Digest`.
    told: Option<Digest>,
    /// The incarnation of this node whose signed incarnation the peer was sent (decision 0065):
    /// sent again before the first heartbeat of a later one.
    told_own: Option<u64>,
}

/// Whether the pending invite was presented on a link.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Attempt {
    #[default]
    Untried,
    Sent,
    /// Refused while the peer's digest was this. Worth trying again once it changes.
    Refused(Option<Digest>),
}

/// What this node holds about another member's heartbeat.
#[derive(Clone, Copy)]
struct Seen {
    /// The member.
    node: NodeId,
    /// The highest beat (incarnation, counter) handed to this node, and the earliest moment
    /// it rose that any heartbeat claimed. `None` until one arrives.
    beat: Option<((u64, u64), Moment)>,
    /// The highest incarnation the member said it left, and its signature on that word
    /// (decision 0063): `down` while its beat is of that incarnation or older.
    left: Option<(u64, [u8; 64])>,
    /// The highest incarnation the member signed, and its signature (decision 0065): no beat
    /// of a later one is taken.
    signed: Option<(u64, [u8; 64])>,
    /// When, on this node's own clock, its beat last rose here: a later beat taken. `down`
    /// is judged from it alone (decision 0065): what others say of a beat's age can make the
    /// member `suspect`, never `down`.
    rise: Option<Moment>,
    health: Health,
}

impl Seen {
    const fn new(node: NodeId) -> Self {
        Self {
            node,
            beat: None,
            left: None,
            signed: None,
            rise: None,
            health: Health::Down,
        }
    }

    /// Whether a beat of `incarnation` may be taken: the member signed it, or a later one.
    fn signed_for(&self, incarnation: u64) -> bool {
        self.signed.is_some_and(|(s, _)| incarnation <= s)
    }

    /// Whether anything was heard of the member: a beat, or its word that it left.
    fn heard(&self) -> bool {
        self.beat.is_some() || self.left.is_some()
    }

    /// Whether a word that the member leaves `incarnation` is news: later than any it said
    /// before, and not older than the beat held (a member that booted again since).
    fn leaves(&self, incarnation: u64) -> bool {
        self.left.is_none_or(|(l, _)| incarnation > l)
            && self.beat.is_none_or(|((held, _), _)| incarnation >= held)
    }

    fn rose(&self) -> Option<Moment> {
        self.beat.map(|(_, rose)| rose)
    }

    /// Takes in `beat`, which rose at `rose`, at `now`: the greater beat wins, and for the same
    /// beat the earlier moment. A maximum under one order, so the outcome does not depend on the
    /// order heartbeats arrive in. A greater beat is a **rise**, kept at `now` on this node's own
    /// clock. Returns whether anything changed.
    fn take(&mut self, beat: (u64, u64), rose: Moment, now: Time) -> bool {
        let (newer, risen) = match self.beat {
            None => (true, true),
            Some((held, at)) => (beat > held || (beat == held && rose < at), beat > held),
        };
        if newer {
            self.beat = Some((beat, rose));
        }
        if risen {
            self.rise = Some(Moment::before(now, 0));
        }
        newer
    }

    fn judge(&self, now: Time, config: &Config) -> Health {
        if let Some((left, _)) = self.left
            && self
                .beat
                .is_none_or(|((incarnation, _), _)| incarnation <= left)
        {
            return Health::Down;
        }
        match (self.rose(), self.rise) {
            (Some(rose), Some(rise)) => {
                if rose.elapsed(now) < config.suspect {
                    Health::Up
                } else if rise.elapsed(now) < config.down {
                    // Old by what others say, but not by this node's own observation.
                    Health::Suspect
                } else {
                    Health::Down
                }
            }
            _ => Health::Down,
        }
    }
}

/// The outputs of one call, gathered by kind and put in the documented order at the end.
#[derive(Default)]
struct Out {
    persist: bool,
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
    /// Boots a node from its stored state, if any.
    ///
    /// With `stored`, the node is what it was, with its heartbeat incarnation raised by one;
    /// `entropy` is not used. Without, it is a new unclaimed node whose secret key is made from
    /// `entropy`, which must be 32 random bytes. Either way the first output is a `Persist`
    /// of the new state. `now` is the current time.
    ///
    /// Fails with [`Error::Config`] for an invalid configuration and [`Error::Stored`] if
    /// `stored` does not decode.
    pub fn boot(
        config: Config,
        stored: Option<&[u8]>,
        entropy: [u8; 32],
        now: Time,
    ) -> Result<(Self, Vec<Output>), Error> {
        config.check()?;
        let (key, incarnation, grants, invite) = match stored {
            Some(bytes) => {
                let s = Stored::decode(bytes)?;
                let incarnation = s.incarnation.checked_add(1).ok_or(Error::Stored)?;
                (s.key, incarnation, s.grants, s.invite)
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
            next_beat: None,
            quiet_until: None,
            mesh: None,
            joining: invite.map(Joining::new),
            links: BTreeMap::new(),
            persisted: Vec::new(),
        };
        let mut out = Out {
            persist: true,
            ..Out::default()
        };
        if let Some(set) = grants {
            node.enter(set, &mut out);
        }
        let outputs = node.finish(out);
        Ok((node, outputs))
    }

    /// Handles one input at time `now` and returns what to do, in order.
    ///
    /// Timers that are due run first and again last, so a caller that is late loses no
    /// transition. `now` earlier than a time already seen counts as that time.
    pub fn handle(&mut self, now: Time, input: Input) -> Vec<Output> {
        self.now = self.now.max(now);
        let mut out = Out::default();
        self.run_timers(&mut out);
        match input {
            Input::Tick => {}
            Input::PeerUp(peer) => self.peer_up(peer, &mut out),
            Input::PeerDown(peer) => self.peer_down(peer, &mut out),
            Input::Message { peer, bytes } => self.message(peer, &bytes, &mut out),
            Input::Command(command) => self.command(command, &mut out),
        }
        self.run_timers(&mut out);
        self.finish(out)
    }

    /// When to call [`handle`](Self::handle) with [`Input::Tick`] if nothing else happens
    /// first: the next heartbeat, or the next moment a member turns `suspect` or `down`.
    /// `None` while unclaimed: nothing is timed then.
    pub fn next_deadline(&self) -> Option<Time> {
        let mut next = self.next_beat;
        if let Some(mesh) = &self.mesh {
            for seen in mesh.health.values() {
                // `suspect` by the beat's age; `down` by this node's own observation of its rise.
                let at = match seen.health {
                    Health::Up => seen.rose().map(|r| r.plus(self.config.suspect)),
                    Health::Suspect => seen.rise.map(|r| r.plus(self.config.down)),
                    Health::Down => None,
                };
                if let Some(at) = at {
                    next = Some(next.map_or(at, |n| n.min(at)));
                }
            }
        }
        next
    }

    /// This node's id.
    pub fn node_id(&self) -> NodeId {
        self.id
    }

    /// This node's secret key, for the host's transport: links are authenticated by the node's
    /// own key (`SecretKey::sign_link_proof`), and the machine is where that key lives. The
    /// machine never sends it; a host must not either.
    pub fn secret_key(&self) -> &SecretKey {
        &self.key
    }

    /// This node's grant set. `None` while unclaimed, including while joining.
    pub fn grants(&self) -> Option<&GrantSet> {
        self.mesh.as_ref().map(|m| &m.grants)
    }

    /// The mesh this node is joining with an invite: `None` unless it is unclaimed and has a
    /// pending join.
    pub fn joining(&self) -> Option<MeshId> {
        self.joining.as_ref().map(|j| j.invite.mesh())
    }

    /// What this node believes about `node`'s health, as of the last call. `None` unless both
    /// this node and `node` are members; this node itself is always `up`.
    pub fn health(&self, node: &NodeId) -> Option<Health> {
        let mesh = self.mesh.as_ref()?;
        if *node == self.id {
            return Some(Health::Up);
        }
        mesh.health.get(node.as_bytes()).map(|s| s.health)
    }

    /// The incarnation of `node` as this node knows it: its own, or that of the highest beat of
    /// `node` it has been handed. `None` unless both this node and `node` are members and,
    /// for another node, a beat of it has arrived. A higher incarnation than before means
    /// `node` booted again; consumers use it to tell what `node` said in an earlier boot from
    /// what it says now.
    pub fn incarnation(&self, node: &NodeId) -> Option<u64> {
        let mesh = self.mesh.as_ref()?;
        if *node == self.id {
            return Some(self.incarnation);
        }
        mesh.health
            .get(node.as_bytes())
            .and_then(|s| s.beat)
            .map(|((incarnation, _), _)| incarnation)
    }

    /// The latest incarnation of `node` that `node` signed, as this node holds it (decision
    /// 0065): no beat of a later one is taken. `None` unless both this node and `node` are
    /// members and one is held; for this node itself, its current incarnation.
    pub fn signed_incarnation(&self, node: &NodeId) -> Option<u64> {
        let mesh = self.mesh.as_ref()?;
        if *node == self.id {
            return Some(self.incarnation);
        }
        mesh.health
            .get(node.as_bytes())
            .and_then(|s| s.signed)
            .map(|(incarnation, _)| incarnation)
    }

    // ---- Derived views. ----

    /// The mesh this node is in, or is joining.
    fn mesh_id(&self) -> Option<MeshId> {
        match (&self.mesh, &self.joining) {
            (Some(mesh), _) => Some(mesh.grants.mesh()),
            (None, Some(joining)) => Some(joining.invite.mesh()),
            (None, None) => None,
        }
    }

    /// The grants this node holds for its mesh: its grant set, or what it has gathered while
    /// joining.
    fn held(&self) -> Option<&GrantSet> {
        match (&self.mesh, &self.joining) {
            (Some(mesh), _) => Some(&mesh.grants),
            (None, Some(joining)) => joining.candidate.as_ref(),
            (None, None) => None,
        }
    }

    fn held_digest(&self) -> Option<Digest> {
        match &self.mesh {
            Some(mesh) => Some(mesh.digest.unwrap_or_else(|| mesh.grants.digest())),
            None => self.held().map(GrantSet::digest),
        }
    }

    /// Whether `peer` named this node's mesh in its last `Hello`.
    fn same_mesh(&self, peer: &NodeId) -> bool {
        let ours = self.mesh_id();
        ours.is_some() && self.links.get(peer).and_then(|l| l.hello) == Some(ours)
    }

    /// Whether this node and `peer` are both members, as this node sees it.
    /// Whether this node said it is leaving less than the `down` interval ago.
    fn quiet(&self) -> bool {
        self.quiet_until.is_some_and(|t| self.now < t)
    }

    fn member_peer(&self, peer: &NodeId) -> bool {
        self.mesh.as_ref().is_some_and(|m| m.members.contains(peer)) && self.same_mesh(peer)
    }

    fn hello(&self) -> Message {
        Message::Hello {
            mesh: self.mesh_id(),
            digest: self.held_digest(),
        }
    }

    fn stored(&self) -> Vec<u8> {
        Stored::encode(
            &self.key,
            self.incarnation,
            self.grants(),
            self.joining.as_ref().map(|j| &j.invite),
        )
    }

    /// Puts one call's outputs in order: the persist (only if the state changed), the reply,
    /// sends and closes, events.
    fn finish(&mut self, out: Out) -> Vec<Output> {
        let mut outputs = Vec::new();
        if out.persist {
            let bytes = self.stored();
            if bytes != self.persisted {
                self.persisted.clone_from(&bytes);
                outputs.push(Output::Persist(bytes));
            }
        }
        outputs.extend(out.reply.map(Output::Reply));
        outputs.extend(out.sends);
        outputs.extend(out.events.into_iter().map(Output::Event));
        outputs
    }

    // ---- Timers. ----

    fn run_timers(&mut self, out: &mut Out) {
        let now = self.now;
        let config = self.config;
        let quiet = self.quiet();
        if let Some(mesh) = &mut self.mesh {
            for seen in mesh.health.values_mut() {
                if quiet && seen.left.is_some() {
                    // Reported once this node has done leaving itself.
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
            if let Some(message) = self.heartbeat() {
                let bytes = message.encode();
                let peers: Vec<NodeId> = self
                    .links
                    .keys()
                    .copied()
                    .filter(|p| self.member_peer(p))
                    .collect();
                for peer in peers {
                    self.tell_own(peer, out);
                    out.sends.push(Output::Send {
                        peer,
                        bytes: bytes.clone(),
                    });
                }
            }
        }
    }

    /// This node's heartbeat: its digest and its vector, holding its own beat (age 0) and every
    /// beat it holds, each with its age now. A peer that restarted from older state finds its
    /// old incarnation in it.
    fn heartbeat(&self) -> Option<Message> {
        let mesh = self.mesh.as_ref()?;
        let mut beats = BTreeMap::new();
        beats.insert(*self.id.as_bytes(), ((self.incarnation, self.counter), 0));
        for (node, seen) in &mesh.health {
            if let Some((beat, rose)) = seen.beat {
                beats.insert(*node, (beat, rose.age_at(self.now)));
            }
        }
        Some(Message::Heartbeat {
            digest: mesh.digest.unwrap_or_else(|| mesh.grants.digest()),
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

    fn peer_up(&mut self, peer: NodeId, out: &mut Out) {
        if peer == self.id {
            return;
        }
        self.links.insert(
            peer,
            Link {
                told: self.held_digest(),
                ..Link::default()
            },
        );
        if let Some(joining) = &mut self.joining
            && joining.target == Some(peer)
        {
            joining.target = None;
        }
        out.send(peer, &self.hello());
    }

    fn peer_down(&mut self, peer: NodeId, out: &mut Out) {
        if self.links.remove(&peer).is_none() {
            return;
        }
        if let Some(joining) = &mut self.joining
            && joining.target == Some(peer)
        {
            joining.target = None;
            self.try_join(out);
        }
    }

    /// Sends `Hello` on every link, after this node's mesh changed. A member closes links to
    /// peers that named another mesh.
    fn say_hello(&mut self, out: &mut Out) {
        let hello = self.hello();
        let ours = self.mesh_id();
        let held = self.held_digest();
        for (peer, link) in &mut self.links {
            out.send(*peer, &hello);
            link.told = held;
            if self.mesh.is_some()
                && let Some(Some(theirs)) = link.hello
                && Some(theirs) != ours
            {
                out.sends.push(Output::Close(*peer));
            }
        }
    }

    // ---- Messages. ----

    fn message(&mut self, peer: NodeId, bytes: &[u8], out: &mut Out) {
        let Some(link) = self.links.get(&peer) else {
            return;
        };
        let Ok(message) = Message::decode(bytes) else {
            return;
        };
        if let Message::Heartbeat { beats, .. } = &message
            && !self.names_nodes(beats)
        {
            // Not a valid heartbeat; dropped as if it did not decode.
            return;
        }
        if let Message::Hello { mesh, digest } = message {
            self.on_hello(peer, mesh, digest, out);
            return;
        }
        if link.hello.is_none() {
            // Every link starts with a `Hello`.
            return;
        }
        let same = self.same_mesh(&peer);
        match message {
            // Every `Ids` gets exactly one `Grants` in reply, empty unless the peer named this
            // node's mesh, so that the asker never waits forever.
            Message::Ids(ids) => {
                let grants = if same { self.lacking(&ids) } else { Vec::new() };
                out.send(peer, &Message::Grants(grants));
            }
            // Peers that name another mesh, or none, get nothing else.
            _ if !same => {}
            Message::Digest(digest) => self.on_digest(peer, digest, out),
            Message::Grants(grants) => self.on_grants(peer, grants, out),
            Message::Heartbeat { digest, beats } => {
                self.on_beats(peer, &beats, out);
                self.on_digest(peer, digest, out);
            }
            Message::Join(invite) => self.on_join(peer, &invite, out),
            Message::Refused(reason) => self.on_refused(peer, reason, out),
            Message::Leaving(leaving) => self.on_leaving(peer, &leaving, bytes, out),
            Message::Incarnation(statement) => self.on_incarnation(peer, &statement, bytes, out),
            Message::Hello { .. } => {}
        }
    }

    /// Whether every entry of a heartbeat names a valid node id, as the format requires. This
    /// node's id and its members' are valid by construction, so only other bytes are checked
    /// as a curve point: in a settled mesh, none. (Checking every id while decoding was most of
    /// the cost of a heartbeat.)
    fn names_nodes(&self, beats: &[Beat]) -> bool {
        beats.iter().all(|beat| {
            beat.node == *self.id.as_bytes()
                || self
                    .mesh
                    .as_ref()
                    .is_some_and(|m| m.health.contains_key(&beat.node))
                || NodeId::from_bytes(beat.node).is_ok()
        })
    }

    fn on_hello(
        &mut self,
        peer: NodeId,
        mesh: Option<MeshId>,
        digest: Option<Digest>,
        out: &mut Out,
    ) {
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        let again = link.hello.is_some();
        let told = link.told;
        let digest_of_peer = digest;
        if link.hello != Some(mesh) {
            link.join = Attempt::Untried;
        }
        link.hello = Some(mesh);
        link.digest = digest;
        let ours = self.mesh_id();
        if mesh.is_none() || mesh != ours {
            // A member has nothing for a node of another mesh.
            if self.mesh.is_some() && mesh.is_some() {
                out.sends.push(Output::Close(peer));
            }
            return;
        }
        // The peer's mesh changed to ours, or ours changed since our `Hello` left (a joining node
        // that became a member while the peer's `Hello` was on its way): it has not had our
        // digest yet, and a peer that holds no grants would never ask for it. Not when its `Hello`
        // shows it holds what this node holds.
        if let Some(digest) = self.held_digest()
            && (again || (told != Some(digest) && digest_of_peer != Some(digest)))
        {
            if let Some(link) = self.links.get_mut(&peer) {
                link.told = Some(digest);
            }
            out.send(peer, &Message::Digest(digest));
        }
        // The signed incarnations and words it holds come before the first heartbeat.
        self.introduce(peer, out);
        if self.member_peer(&peer)
            && !self.quiet()
            && let Some(message) = self.heartbeat()
        {
            out.send(peer, &message);
        }
        self.consider_sync(peer, out);
        self.try_join(out);
    }

    fn on_digest(&mut self, peer: NodeId, digest: Digest, out: &mut Out) {
        let mut changed = false;
        if let Some(link) = self.links.get_mut(&peer) {
            changed = link.digest != Some(digest);
            link.digest = Some(digest);
        }
        // The peer's grant set changed: it may know members now whose signed incarnations it
        // dropped before, not knowing them (decision 0065). It hears them again.
        if changed {
            self.introduce(peer, out);
        }
        self.consider_sync(peer, out);
        self.try_join(out);
    }

    /// Asks `peer` for what this node lacks, if its digest differs and no question is open.
    fn consider_sync(&mut self, peer: NodeId, out: &mut Out) {
        if !self.same_mesh(&peer) {
            return;
        }
        let mine = self.held_digest();
        let Some(link) = self.links.get(&peer) else {
            return;
        };
        let Some(theirs) = link.digest else {
            return;
        };
        if link.asked.is_some() || Some(theirs) == mine {
            return;
        }
        let ids: Vec<GrantId> = self
            .held()
            .map(|set| {
                let mut ids: Vec<GrantId> = set.iter().map(Grant::id).collect();
                ids.sort();
                ids
            })
            .unwrap_or_default();
        if let Some(link) = self.links.get_mut(&peer) {
            link.asked = Some(link.digest);
        }
        out.send(peer, &Message::Ids(ids));
    }

    /// The grants this node holds and `ids` (ascending) does not name, parents first, as
    /// many as fit in one message.
    fn lacking(&self, ids: &[GrantId]) -> Vec<Grant> {
        let Some(set) = self.held() else {
            return Vec::new();
        };
        let mut size = GRANTS_HEADER;
        let mut grants = Vec::new();
        for grant in set.iter() {
            if ids.binary_search(&grant.id()).is_ok() {
                continue;
            }
            let len = grant.as_bytes().len();
            let Some(next) = size.checked_add(2).and_then(|s| s.checked_add(len)) else {
                break;
            };
            if len > usize::from(u16::MAX)
                || next > MAX_MESSAGE
                || grants.len() >= usize::from(u16::MAX)
            {
                break;
            }
            size = next;
            grants.push(grant.clone());
        }
        grants
    }

    fn on_grants(&mut self, peer: NodeId, grants: Vec<Grant>, out: &mut Out) {
        let asked = self.links.get_mut(&peer).and_then(|l| l.asked.take());
        let gained = self.absorb(grants, out);
        if let Some(asked_at) = asked {
            // Ask again if this reply taught us something (it may have been cut to fit), or
            // if the peer has moved on since we asked.
            let moved = self.links.get(&peer).is_some_and(|l| l.digest != asked_at);
            if gained || moved {
                self.consider_sync(peer, out);
            }
        }
    }

    /// Inserts admissible grants into the grant set, or into the joining candidate. Returns
    /// whether anything new went in.
    fn absorb(&mut self, grants: Vec<Grant>, out: &mut Out) -> bool {
        if let Some(mesh) = &mut self.mesh {
            let (mut gained, mut replaced) = (false, false);
            for grant in grants {
                if mesh
                    .grants
                    .get(&grant.id())
                    .is_some_and(|held| grant.as_bytes() < held.as_bytes())
                {
                    // Same statement, lower signature bytes: the set keeps these.
                    replaced = true;
                }
                if mesh.grants.len() < MAX_GRANTS && mesh.grants.insert(grant) == Ok(true) {
                    gained = true;
                }
            }
            if gained {
                self.grants_changed(out);
            } else if replaced {
                out.persist = true;
            }
            return gained;
        }
        let Some(joining) = &mut self.joining else {
            return false;
        };
        let mut gained = false;
        for grant in grants {
            match &mut joining.candidate {
                Some(set) => {
                    if set.len() < MAX_GRANTS && set.insert(grant) == Ok(true) {
                        gained = true;
                    }
                }
                None => {
                    if let Ok(set) = GrantSet::from_seed(grant)
                        && set.mesh() == joining.invite.mesh()
                    {
                        joining.candidate = Some(set);
                        gained = true;
                    }
                }
            }
        }
        if gained {
            self.candidate_changed(out);
        }
        gained
    }

    /// After a joining node's candidate grew: either this node is now a member, or it may now
    /// trust more peers with its invite.
    fn candidate_changed(&mut self, out: &mut Out) {
        let Some(joining) = &mut self.joining else {
            return;
        };
        let Some(set) = &joining.candidate else {
            return;
        };
        let members = set.resolve();
        if members.contains(&self.id) {
            let set = set.clone();
            let mesh = set.mesh();
            self.joining = None;
            self.enter(set, out);
            out.events.push(Event::Joined(mesh));
            return;
        }
        joining.proven = members.iter().copied().collect();
        let digest = set.digest();
        let mesh = set.mesh();
        for (peer, link) in &mut self.links {
            if link.hello == Some(Some(mesh)) {
                link.told = Some(digest);
                out.send(*peer, &Message::Digest(digest));
            }
        }
        self.try_join(out);
    }

    /// Becomes a member holding `set`.
    fn enter(&mut self, set: GrantSet, out: &mut Out) {
        self.mesh = Some(Mesh {
            grants: set,
            members: BTreeSet::new(),
            conflicts: Vec::new(),
            digest: None,
            health: BTreeMap::new(),
            pending: BTreeMap::new(),
        });
        self.next_beat = Some(self.now);
        self.grants_changed(out);
    }

    /// After the grant set grew: report new members, conflicts and the digest, tell every
    /// peer of the mesh the new digest, and persist.
    fn grants_changed(&mut self, out: &mut Out) {
        let Some(mesh) = &mut self.mesh else {
            return;
        };
        let resolved = mesh.grants.resolve();
        let mut added = BTreeSet::new();
        let mut kept = Vec::new();
        for member in resolved.iter() {
            if mesh.members.insert(*member) {
                added.insert(*member);
                out.events.push(Event::MemberAdded(*member));
                if *member != self.id {
                    let mut seen = Seen::new(*member);
                    seen.signed = mesh.pending.remove(member.as_bytes());
                    if let Some((incarnation, signature)) = seen.signed {
                        kept.push(Statement {
                            node: *member.as_bytes(),
                            incarnation,
                            signature,
                        });
                    }
                    mesh.health.insert(*member.as_bytes(), seen);
                }
            }
        }
        for conflict in resolved.conflicts() {
            if !mesh.conflicts.contains(conflict) {
                out.events.push(Event::TokenConflict(conflict.clone()));
            }
        }
        mesh.conflicts = resolved.conflicts().to_vec();
        let digest = mesh.grants.digest();
        if mesh.digest != Some(digest) {
            mesh.digest = Some(digest);
            out.events.push(Event::DigestChanged(digest));
            let ours = Some(Some(mesh.grants.mesh()));
            for (peer, link) in &mut self.links {
                if link.hello == ours {
                    link.told = Some(digest);
                    out.send(*peer, &Message::Digest(digest));
                }
            }
        }
        out.persist = true;
        // What this node passed on to no one while it did not count a member (decision 0065's
        // addendum of 2026-12-07): a peer it now counts hears everything it holds, which it was
        // not sent as it came; every other member peer hears the signed incarnations this node
        // kept of members it now counts, which it took and did not pass on. Otherwise a member
        // whose paths all run through such nodes is never signed for on the far side, and stays
        // `down` there.
        let peers: Vec<NodeId> = self
            .links
            .keys()
            .copied()
            .filter(|p| self.member_peer(p))
            .collect();
        for peer in peers {
            if added.contains(&peer) {
                self.introduce(peer, out);
                continue;
            }
            for statement in kept.iter().filter(|s| s.node != *peer.as_bytes()) {
                out.send(peer, &Message::Incarnation(*statement));
            }
        }
    }

    // ---- Health. ----

    fn on_beats(&mut self, peer: NodeId, beats: &[Beat], out: &mut Out) {
        let now = self.now;
        let config = self.config;
        let Some(mesh) = &mut self.mesh else {
            return;
        };
        if !mesh.members.contains(&peer) {
            return;
        }
        let mut raise = None;
        for beat in beats {
            let value = (beat.incarnation, beat.counter);
            if beat.node == *self.id.as_bytes() {
                // A later counter of ours in this incarnation: a beat said for us (decision 0065),
                // or this node restarted from state older than its last boot. Move on to the next
                // incarnation, which only this node can sign. A later incarnation of ours comes as
                // our own signed incarnation (`on_incarnation`), never by a beat alone.
                if beat.incarnation == self.incarnation && beat.counter > self.counter {
                    raise.get_or_insert(beat.incarnation);
                }
                continue;
            }
            let Some(seen) = mesh.health.get_mut(&beat.node) else {
                continue;
            };
            if beat.age == TOO_OLD || !seen.signed_for(beat.incarnation) {
                // No beat of an incarnation the member has not signed (decision 0065).
                continue;
            }
            // It rose `age` ms before now, by the sender's clock; the time it then spent on
            // the link is not counted, so it may look younger by that much, never more.
            let heard = seen.heard();
            if seen.take(value, Moment::before(now, beat.age), now) {
                let health = seen.judge(now, &config);
                // The first word of a member is told even when it leaves it `suspect` (a beat
                // already old), so that the store can tell it from one never heard of (decision
                // 0063); since decision 0065 a beat others hand over never makes it `down`.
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

    /// A member's word that it is leaving (decision 0063), from a member peer: news, and
    /// signed by the member that leaves, it leaves that member `down` until a beat of a later
    /// incarnation, and goes on to every other member peer, once. Anything else is dropped.
    fn on_leaving(&mut self, peer: NodeId, leaving: &Statement, bytes: &[u8], out: &mut Out) {
        let now = self.now;
        let config = self.config;
        // A node that is leaving itself passes the word on, but reports nothing until it has
        // done leaving: its store must not take copies it is about to take away.
        let quiet = self.quiet();
        if !self.member_peer(&peer) {
            return;
        }
        let Some(mesh) = &mut self.mesh else {
            return;
        };
        let id = mesh.grants.mesh();
        let Some(seen) = mesh.health.get_mut(&leaving.node) else {
            return;
        };
        if !seen.leaves(leaving.incarnation) {
            return;
        }
        let signed = Statement::signed(&id, &leaving.node, leaving.incarnation);
        if seen
            .node
            .verify_leaving(&signed, &leaving.signature)
            .is_err()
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
        for p in self.links.keys() {
            if *p != peer && *p != node && self.member_peer(p) {
                out.sends.push(Output::Send {
                    peer: *p,
                    bytes: bytes.to_vec(),
                });
            }
        }
    }

    // ---- Signed incarnations (decision 0065). ----

    /// This node's signed incarnation, while it is a member.
    fn own_statement(&self) -> Option<Statement> {
        let mesh = self.mesh.as_ref()?;
        let node = *self.id.as_bytes();
        let signed = Statement::signed(&mesh.grants.mesh(), &node, self.incarnation);
        Some(Statement {
            node,
            incarnation: self.incarnation,
            signature: self.key.sign_incarnation(&signed),
        })
    }

    /// Sends `peer` this node's signed incarnation, unless it has it already. Not while quiet:
    /// a node that left beats again, and says its next incarnation, after the quiet time.
    fn tell_own(&mut self, peer: NodeId, out: &mut Out) {
        let incarnation = self.incarnation;
        if self.quiet()
            || self
                .links
                .get(&peer)
                .is_none_or(|l| l.told_own == Some(incarnation))
        {
            return;
        }
        let Some(statement) = self.own_statement() else {
            return;
        };
        if let Some(link) = self.links.get_mut(&peer) {
            link.told_own = Some(incarnation);
        }
        out.send(peer, &Message::Incarnation(statement));
    }

    /// Sends `peer`, of this mesh, what it needs before beats: this node's signed incarnation,
    /// every other member's it holds, and the words of members that left and are `down` since
    /// (decision 0063: a place that comes after another left knows it at once).
    fn introduce(&mut self, peer: NodeId, out: &mut Out) {
        if self.mesh.is_none() || !self.same_mesh(&peer) {
            return;
        }
        if let Some(link) = self.links.get_mut(&peer) {
            link.told_own = None;
        }
        self.tell_own(peer, out);
        let Some(mesh) = &self.mesh else {
            return;
        };
        for seen in mesh.health.values() {
            if seen.node == peer {
                continue;
            }
            if let Some((incarnation, signature)) = seen.signed {
                out.send(
                    peer,
                    &Message::Incarnation(Statement {
                        node: *seen.node.as_bytes(),
                        incarnation,
                        signature,
                    }),
                );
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

    /// Moves this node past `incarnation`: to the next, from counter 0, persisted. At the
    /// maximum there is no next: reported, and the node stays where it is (decision 0065).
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

    /// A member's signed incarnation (decision 0065), from a peer of this mesh: held if it is
    /// later than the one held and verifies, and passed on once to every other member peer.
    /// About this node itself: a later one it signed before booting from older state; it moves
    /// past it. Anything else is dropped. One about a node this node does not count a member yet
    /// is kept, verified, and passed on once it counts that node (`grants_changed`).
    fn on_incarnation(&mut self, peer: NodeId, statement: &Statement, bytes: &[u8], out: &mut Out) {
        let Some(mesh) = &mut self.mesh else {
            return;
        };
        let id = mesh.grants.mesh();
        let signed = Statement::signed(&id, &statement.node, statement.incarnation);
        if statement.node == *self.id.as_bytes() {
            if statement.incarnation > self.incarnation
                && self
                    .id
                    .verify_incarnation(&signed, &statement.signature)
                    .is_ok()
            {
                self.raise_past(statement.incarnation, out);
            }
            return;
        }
        let Some(seen) = mesh.health.get_mut(&statement.node) else {
            // Not a member yet in this node's view: kept, verified, for when it is.
            if let Ok(node) = NodeId::from_bytes(statement.node)
                && mesh
                    .pending
                    .get(&statement.node)
                    .is_none_or(|(held, _)| statement.incarnation > *held)
                && (mesh.pending.len() < MAX_GRANTS || mesh.pending.contains_key(&statement.node))
                && node
                    .verify_incarnation(&signed, &statement.signature)
                    .is_ok()
            {
                mesh.pending
                    .insert(statement.node, (statement.incarnation, statement.signature));
            }
            return;
        };
        if seen
            .signed
            .is_some_and(|(held, _)| statement.incarnation <= held)
            || seen
                .node
                .verify_incarnation(&signed, &statement.signature)
                .is_err()
        {
            return;
        }
        seen.signed = Some((statement.incarnation, statement.signature));
        let node = seen.node;
        for p in self.links.keys() {
            if *p != peer && *p != node && self.member_peer(p) {
                out.sends.push(Output::Send {
                    peer: *p,
                    bytes: bytes.to_vec(),
                });
            }
        }
    }

    // ---- Joining. ----

    /// A member admits the link's authenticated peer with `invite`.
    fn on_join(&mut self, peer: NodeId, invite: &Invite, out: &mut Out) {
        let Some(mesh) = &mut self.mesh else {
            out.send(peer, &Message::Refused(Refusal::NotMember));
            return;
        };
        if mesh.grants.len() >= MAX_GRANTS {
            out.send(peer, &Message::Refused(Refusal::Other));
            return;
        }
        let reason = match mesh.grants.admit(&self.key, invite, peer) {
            Ok(_) => {
                self.grants_changed(out);
                return;
            }
            Err(MembershipError::AlreadyMember) => {
                // Admitted before; sync will bring the joiner its `Add`.
                let digest = mesh.digest.unwrap_or_else(|| mesh.grants.digest());
                if let Some(link) = self.links.get_mut(&peer) {
                    link.told = Some(digest);
                }
                out.send(peer, &Message::Digest(digest));
                return;
            }
            Err(MembershipError::TokenUsed) => Refusal::TokenUsed,
            Err(MembershipError::InviterNotMember) => Refusal::InviterUnknown,
            Err(MembershipError::WrongMesh) => Refusal::WrongMesh,
            Err(_) => Refusal::Other,
        };
        out.send(peer, &Message::Refused(reason));
    }

    fn on_refused(&mut self, peer: NodeId, reason: Refusal, out: &mut Out) {
        let Some(joining) = &mut self.joining else {
            return;
        };
        if joining.target != Some(peer) {
            return;
        }
        joining.target = None;
        if let Some(link) = self.links.get_mut(&peer) {
            link.join = Attempt::Refused(link.digest);
        }
        out.events.push(Event::JoinRefused { peer, reason });
        self.try_join(out);
    }

    /// Presents the pending invite to the first peer, in ascending order of node id, that has
    /// proven membership of the invite's mesh and has not refused it since its grants last
    /// changed. One peer at a time.
    fn try_join(&mut self, out: &mut Out) {
        let Some(joining) = &mut self.joining else {
            return;
        };
        if joining.target.is_some() {
            return;
        }
        let mesh = Some(Some(joining.invite.mesh()));
        for (peer, link) in &mut self.links {
            if link.hello != mesh || !joining.proven.contains(peer) {
                continue;
            }
            let ready = match link.join {
                Attempt::Untried => true,
                Attempt::Sent => false,
                Attempt::Refused(at) => link.digest != at,
            };
            if ready {
                link.join = Attempt::Sent;
                joining.target = Some(*peer);
                out.send(*peer, &Message::Join(joining.invite.clone()));
                return;
            }
        }
    }

    // ---- Commands. ----

    fn command(&mut self, command: Command, out: &mut Out) {
        let reply = match command {
            Command::Claim { nonce } => {
                if self.mesh.is_some() {
                    Reply::Refused(Error::Claimed)
                } else {
                    self.joining = None;
                    let set = GrantSet::claim(&self.key, nonce);
                    let mesh = set.mesh();
                    self.enter(set, out);
                    self.say_hello(out);
                    Reply::Claimed(mesh)
                }
            }
            Command::Invite { token } => match &self.mesh {
                None => Reply::Refused(Error::Unclaimed),
                Some(mesh) => match mesh.grants.invite(&self.key, token) {
                    Ok(invite) => Reply::Invite(invite),
                    Err(e) => Reply::Refused(Error::Membership(e)),
                },
            },
            Command::Join { invite } => {
                if self.mesh.is_some() {
                    Reply::Refused(Error::Claimed)
                } else {
                    let mesh = invite.mesh();
                    let same = self.mesh_id() == Some(mesh);
                    match &mut self.joining {
                        Some(joining) if same => {
                            joining.invite = invite;
                            joining.target = None;
                        }
                        _ => self.joining = Some(Joining::new(invite)),
                    }
                    for link in self.links.values_mut() {
                        link.join = Attempt::Untried;
                    }
                    out.persist = true;
                    if !same {
                        self.say_hello(out);
                    }
                    self.try_join(out);
                    Reply::Joining(mesh)
                }
            }
            Command::Enter { grants } => self.enter_command(grants, out),
            Command::Leave => self.leave(out),
        };
        out.reply = Some(reply);
    }

    /// `leave` (decision 0063): sign the word that this node leaves its incarnation, send it to
    /// every linked member, and go on with the next incarnation.
    fn leave(&mut self, out: &mut Out) -> Reply {
        let Some(mesh) = &self.mesh else {
            return Reply::Refused(Error::Unclaimed);
        };
        let node = *self.id.as_bytes();
        let incarnation = self.incarnation;
        let signed = Statement::signed(&mesh.grants.mesh(), &node, incarnation);
        let bytes = Message::Leaving(Statement {
            node,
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
        // Silent for the `down` interval: a node that goes on is `down` that long, as if it had
        // vanished, and then beats with its next incarnation.
        let until = self.now.plus(self.config.down);
        self.quiet_until = Some(until);
        self.next_beat = Some(until);
        Reply::Leaving
    }

    /// `enter` (decision 0059): become a member holding `grants`, if they count this node one;
    /// on a member of the same mesh, merge them.
    fn enter_command(&mut self, grants: GrantSet, out: &mut Out) -> Reply {
        let mesh = grants.mesh();
        if let Some(own) = &mut self.mesh {
            if own.grants.mesh() != mesh {
                return Reply::Refused(Error::Claimed);
            }
            // Parents first, as sync inserts them, within the same bound.
            let mut gained = false;
            for grant in grants.iter() {
                if own.grants.len() < MAX_GRANTS && own.grants.insert(grant.clone()) == Ok(true) {
                    gained = true;
                }
            }
            if gained {
                self.grants_changed(out);
            }
            return Reply::Entered(mesh);
        }
        if grants.len() > MAX_GRANTS {
            return Reply::Refused(Error::Membership(bramble_membership::Error::TooLarge));
        }
        if !grants.resolve().contains(&self.id) {
            return Reply::Refused(Error::NotAdmitted);
        }
        self.joining = None;
        self.enter(grants, out);
        out.events.push(Event::Joined(mesh));
        self.say_hello(out);
        Reply::Entered(mesh)
    }
}

impl fmt::Debug for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Node")
            .field("id", &self.id)
            .field("incarnation", &self.incarnation)
            .field("counter", &self.counter)
            .field("mesh", &self.mesh.as_ref().map(|m| m.grants.mesh()))
            .field("joining", &self.joining.as_ref().map(|j| j.invite.mesh()))
            .field("links", &self.links.len())
            .finish_non_exhaustive()
    }
}
