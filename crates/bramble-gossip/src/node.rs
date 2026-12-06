//! The machine: one node's protocol state, driven by inputs.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::fmt;

use bramble_membership::{
    Conflict, Digest, Error as MembershipError, Grant, GrantId, GrantSet, Invite, MeshId, NodeId,
    SecretKey,
};

use crate::message::{Beat, GRANTS_HEADER, MAX_MESSAGE, Message};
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
    health: Health,
}

impl Seen {
    const fn new(node: NodeId) -> Self {
        Self {
            node,
            beat: None,
            health: Health::Down,
        }
    }

    fn rose(&self) -> Option<Moment> {
        self.beat.map(|(_, rose)| rose)
    }

    /// Takes in `beat`, which rose at `rose`: the greater beat wins, and for the same beat the
    /// earlier moment. A maximum under one order, so the outcome does not depend on the order
    /// heartbeats arrive in. Returns whether anything changed.
    fn take(&mut self, beat: (u64, u64), rose: Moment) -> bool {
        let newer = match self.beat {
            None => true,
            Some((held, at)) => beat > held || (beat == held && rose < at),
        };
        if newer {
            self.beat = Some((beat, rose));
        }
        newer
    }

    fn judge(&self, now: Time, config: &Config) -> Health {
        match self.rose() {
            None => Health::Down,
            Some(rose) => {
                let silent = rose.elapsed(now);
                if silent < config.suspect {
                    Health::Up
                } else if silent < config.down {
                    Health::Suspect
                } else {
                    Health::Down
                }
            }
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
                let after = match seen.health {
                    Health::Up => self.config.suspect,
                    Health::Suspect => self.config.down,
                    Health::Down => continue,
                };
                if let Some(rose) = seen.rose() {
                    let at = rose.plus(after);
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
        if let Some(mesh) = &mut self.mesh {
            for seen in mesh.health.values_mut() {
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
                for peer in self.links.keys().filter(|p| self.member_peer(p)) {
                    out.sends.push(Output::Send {
                        peer: *peer,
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
        self.links.insert(peer, Link::default());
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
    fn say_hello(&self, out: &mut Out) {
        let hello = self.hello();
        let ours = self.mesh_id();
        for (peer, link) in &self.links {
            out.send(*peer, &hello);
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
        if again && let Some(digest) = self.held_digest() {
            // The peer's mesh changed to ours: it has not had our digest yet.
            out.send(peer, &Message::Digest(digest));
        }
        if self.member_peer(&peer)
            && let Some(message) = self.heartbeat()
        {
            out.send(peer, &message);
        }
        self.consider_sync(peer, out);
        self.try_join(out);
    }

    fn on_digest(&mut self, peer: NodeId, digest: Digest, out: &mut Out) {
        if let Some(link) = self.links.get_mut(&peer) {
            link.digest = Some(digest);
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
        for (peer, link) in &self.links {
            if link.hello == Some(Some(mesh)) {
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
        for member in resolved.iter() {
            if mesh.members.insert(*member) {
                out.events.push(Event::MemberAdded(*member));
                if *member != self.id {
                    mesh.health.insert(*member.as_bytes(), Seen::new(*member));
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
            for (peer, link) in &self.links {
                if link.hello == ours {
                    out.send(*peer, &Message::Digest(digest));
                }
            }
        }
        out.persist = true;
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
        for beat in beats {
            let value = (beat.incarnation, beat.counter);
            if beat.node == *self.id.as_bytes() {
                // Someone holds a later beat of ours than we do: this node restarted from
                // state older than its last boot. Move past it.
                if value > (self.incarnation, self.counter)
                    && let Some(next) = beat.incarnation.checked_add(1)
                {
                    self.incarnation = next;
                    self.counter = 0;
                    out.persist = true;
                }
                continue;
            }
            let Some(seen) = mesh.health.get_mut(&beat.node) else {
                continue;
            };
            if beat.age == TOO_OLD {
                continue;
            }
            // It rose `age` ms before now, by the sender's clock; the time it then spent on
            // the link is not counted, so it may look younger by that much, never more.
            if seen.take(value, Moment::before(now, beat.age)) {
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
        };
        out.reply = Some(reply);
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
