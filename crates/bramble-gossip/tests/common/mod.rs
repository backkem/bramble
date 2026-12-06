//! Shared test helpers: a small deterministic network of machines, and a hand encoder for
//! messages and stored state written from `docs/protocol.md`, independent of the crate.
#![allow(dead_code, reason = "each test binary uses a different part")]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bramble_gossip::{Command, Config, Event, Health, Input, Node, Output, Reply, Time};
use bramble_membership::{Grant, GrantSet, Invite, NodeId, SecretKey};
use proptest::test_runner::Config as ProptestConfig;

/// `cases` cases unless `PROPTEST_CASES` says otherwise. No failure files: the wasm runs have
/// no file system, and failing seeds are printed anyway.
pub(crate) fn config(cases: u32) -> ProptestConfig {
    let cases = match std::env::var("PROPTEST_CASES") {
        Ok(_) => ProptestConfig::default().cases,
        Err(_) => cases,
    };
    ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

/// The entropy node `i` of a network boots with; its key is made from these bytes.
pub(crate) fn entropy(i: usize) -> [u8; 32] {
    [u8::try_from(i + 1).unwrap(); 32]
}

pub(crate) fn key_of(i: usize) -> SecretKey {
    SecretKey::from_bytes(&entropy(i))
}

/// A key that is not any network node's.
pub(crate) fn outsider(i: u8) -> SecretKey {
    SecretKey::from_bytes(&[200u8.wrapping_add(i); 32])
}

pub(crate) const HB: u64 = 1_000;
pub(crate) const SUSPECT: u64 = 5_000;
pub(crate) const DOWN: u64 = 15_000;

pub(crate) fn intervals() -> Config {
    Config {
        heartbeat: HB,
        suspect: SUSPECT,
        down: DOWN,
    }
}

/// One slot of the network: a machine (or none while crashed) and its disk.
pub(crate) struct Slot {
    pub(crate) node: Option<Node>,
    pub(crate) id: NodeId,
    /// Every blob the node persisted, oldest first. The last is what is on disk.
    pub(crate) disk: Vec<Vec<u8>>,
}

/// One output, as the network saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) at: u64,
    pub(crate) node: usize,
    pub(crate) output: Output,
}

/// A network of machines with a controllable clock and links that can be cut.
///
/// Messages are delivered with no delay: each directed link is a queue, and the network
/// picks which non-empty queue delivers next using `noise`, so order is kept per link and
/// any interleaving across links can be produced. Peers outside the network ("outside"
/// peers) can be attached to a node; what the node sends them is collected in `outside`.
pub(crate) struct Net {
    pub(crate) now: u64,
    pub(crate) config: Config,
    pub(crate) slots: Vec<Slot>,
    up: BTreeSet<(usize, usize)>,
    queues: BTreeMap<(usize, usize), VecDeque<Vec<u8>>>,
    attached: BTreeSet<(usize, NodeId)>,
    pub(crate) outside: Vec<(u64, usize, NodeId, Vec<u8>)>,
    pub(crate) log: Vec<Record>,
    noise: Vec<u32>,
    cursor: usize,
}

impl Net {
    /// `n` new unclaimed nodes, booted at time 0.
    pub(crate) fn new(n: usize) -> Self {
        Self::booted((0..n).map(|_| None).collect())
    }

    /// Nodes booted from these disks (or as new nodes), at time 0.
    pub(crate) fn booted(disks: Vec<Option<Vec<u8>>>) -> Self {
        let mut net = Self {
            now: 0,
            config: intervals(),
            slots: Vec::new(),
            up: BTreeSet::new(),
            queues: BTreeMap::new(),
            attached: BTreeSet::new(),
            outside: Vec::new(),
            log: Vec::new(),
            noise: Vec::new(),
            cursor: 0,
        };
        for (i, disk) in disks.into_iter().enumerate() {
            let (node, outputs) = Node::boot(
                net.config,
                disk.as_deref(),
                entropy(i),
                Time::from_millis(0),
            )
            .unwrap();
            net.slots.push(Slot {
                id: node.node_id(),
                node: Some(node),
                disk: Vec::new(),
            });
            net.route(i, outputs);
        }
        net
    }

    pub(crate) fn with_noise(mut self, noise: Vec<u32>) -> Self {
        self.noise = noise;
        self
    }

    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }

    pub(crate) fn id(&self, i: usize) -> NodeId {
        self.slots[i].id
    }

    pub(crate) fn node(&self, i: usize) -> &Node {
        self.slots[i].node.as_ref().unwrap()
    }

    pub(crate) fn index_of(&self, id: &NodeId) -> Option<usize> {
        self.slots.iter().position(|s| s.id == *id)
    }

    /// Hands `input` to node `i` (if it is running) and carries out its outputs.
    pub(crate) fn apply(&mut self, i: usize, input: Input) -> Vec<Output> {
        let now = Time::from_millis(self.now);
        let Some(node) = self.slots[i].node.as_mut() else {
            return Vec::new();
        };
        let outputs = node.handle(now, input);
        self.route(i, outputs.clone());
        outputs
    }

    fn route(&mut self, i: usize, outputs: Vec<Output>) {
        for output in outputs {
            self.log.push(Record {
                at: self.now,
                node: i,
                output: output.clone(),
            });
            match output {
                Output::Send { peer, bytes } => {
                    if let Some(j) = self.index_of(&peer) {
                        if self.up.contains(&pair(i, j)) {
                            self.queues.entry((i, j)).or_default().push_back(bytes);
                        }
                    } else if self.attached.contains(&(i, peer)) {
                        self.outside.push((self.now, i, peer, bytes));
                    }
                }
                Output::Close(peer) => {
                    if let Some(j) = self.index_of(&peer) {
                        self.cut(i, j);
                    } else if self.attached.remove(&(i, peer)) {
                        self.apply(i, Input::PeerDown(peer));
                    }
                }
                Output::Persist(bytes) => self.slots[i].disk.push(bytes),
                Output::Event(_) | Output::Reply(_) => {}
                _ => unreachable!("an output this harness does not know"),
            }
        }
    }

    /// Brings the link between `a` and `b` up, if both run and it is down.
    pub(crate) fn connect(&mut self, a: usize, b: usize) {
        if a == b || self.up.contains(&pair(a, b)) {
            return;
        }
        if self.slots[a].node.is_none() || self.slots[b].node.is_none() {
            return;
        }
        self.up.insert(pair(a, b));
        let (ida, idb) = (self.id(a), self.id(b));
        self.apply(a, Input::PeerUp(idb));
        self.apply(b, Input::PeerUp(ida));
    }

    /// Takes the link between `a` and `b` down, dropping what is in flight on it.
    pub(crate) fn cut(&mut self, a: usize, b: usize) {
        if !self.up.remove(&pair(a, b)) {
            return;
        }
        self.queues.remove(&(a, b));
        self.queues.remove(&(b, a));
        let (ida, idb) = (self.id(a), self.id(b));
        self.apply(a, Input::PeerDown(idb));
        self.apply(b, Input::PeerDown(ida));
    }

    pub(crate) fn neighbours(&self, i: usize) -> Vec<usize> {
        self.up
            .iter()
            .filter_map(|&(a, b)| match (a == i, b == i) {
                (true, _) => Some(b),
                (_, true) => Some(a),
                _ => None,
            })
            .collect()
    }

    /// Cuts every link of `i`.
    pub(crate) fn isolate(&mut self, i: usize) {
        for j in self.neighbours(i) {
            self.cut(i, j);
        }
    }

    /// Stops node `i`: its links go down and its memory is gone. Its disk stays.
    pub(crate) fn crash(&mut self, i: usize) {
        self.isolate(i);
        self.attached.retain(|(a, _)| *a != i);
        self.slots[i].node = None;
    }

    /// Boots node `i` again from `disk` (the last blob it persisted, unless given another).
    pub(crate) fn restart(&mut self, i: usize, disk: Option<Vec<u8>>) {
        assert!(self.slots[i].node.is_none(), "crash before restarting");
        let disk = disk.or_else(|| self.slots[i].disk.last().cloned());
        let fresh = [0xee; 32];
        let (node, outputs) = Node::boot(
            self.config,
            disk.as_deref(),
            fresh,
            Time::from_millis(self.now),
        )
        .unwrap();
        assert_eq!(
            node.node_id(),
            self.slots[i].id,
            "a stored node keeps its key"
        );
        self.slots[i].node = Some(node);
        self.route(i, outputs);
    }

    /// Gives node `i` a command and returns its reply.
    pub(crate) fn command(&mut self, i: usize, command: Command) -> Reply {
        self.apply(i, Input::Command(command))
            .into_iter()
            .find_map(|o| match o {
                Output::Reply(r) => Some(r),
                _ => None,
            })
            .expect("every command gets a reply")
    }

    pub(crate) fn claim(&mut self, i: usize) {
        let reply = self.command(i, Command::Claim { nonce: [0x5e; 32] });
        assert!(matches!(reply, Reply::Claimed(_)), "{reply:?}");
    }

    pub(crate) fn invite(&mut self, i: usize, token: [u8; 16]) -> Invite {
        match self.command(i, Command::Invite { token }) {
            Reply::Invite(invite) => invite,
            other => panic!("node {i} could not invite: {other:?}"),
        }
    }

    pub(crate) fn join(&mut self, i: usize, invite: Invite) {
        let reply = self.command(i, Command::Join { invite });
        assert!(matches!(reply, Reply::Joining(_)), "{reply:?}");
    }

    /// Attaches an outside peer to node `i`: node `i` gets `PeerUp(peer)`.
    pub(crate) fn attach(&mut self, i: usize, peer: NodeId) {
        self.attached.insert((i, peer));
        self.apply(i, Input::PeerUp(peer));
    }

    /// Hands node `i` a message from an outside peer (or from any id at all).
    pub(crate) fn inject(&mut self, i: usize, peer: NodeId, bytes: Vec<u8>) -> Vec<Output> {
        self.apply(i, Input::Message { peer, bytes })
    }

    fn pick(&mut self, n: usize) -> usize {
        let choice = if self.noise.is_empty() {
            0
        } else {
            self.noise[self.cursor % self.noise.len()] as usize
        };
        self.cursor += 1;
        choice % n
    }

    /// Delivers one message from a queue chosen by the noise. Returns false if none waits.
    pub(crate) fn deliver_one(&mut self) -> bool {
        let ready: Vec<(usize, usize)> = self
            .queues
            .iter()
            .filter(|(_, q)| !q.is_empty())
            .map(|(k, _)| *k)
            .collect();
        if ready.is_empty() {
            return false;
        }
        let (from, to) = ready[self.pick(ready.len())];
        let bytes = self
            .queues
            .get_mut(&(from, to))
            .unwrap()
            .pop_front()
            .unwrap();
        let peer = self.id(from);
        self.apply(to, Input::Message { peer, bytes });
        true
    }

    pub(crate) fn deliver_some(&mut self, n: usize) {
        for _ in 0..n {
            if !self.deliver_one() {
                return;
            }
        }
    }

    /// Delivers until nothing is in flight.
    pub(crate) fn deliver_all(&mut self) {
        let mut steps = 0u32;
        while self.deliver_one() {
            steps += 1;
            assert!(steps < 1_000_000, "messages never stop");
        }
    }

    /// Moves the clock to `now + ms`, ticking every node at each of its deadlines on the way
    /// (in node order at equal times) and delivering everything after each.
    pub(crate) fn advance(&mut self, ms: u64) {
        let end = self.now + ms;
        let mut steps = 0u32;
        loop {
            let next = self
                .slots
                .iter()
                .filter_map(|s| s.node.as_ref()?.next_deadline())
                .map(Time::as_millis)
                .min();
            match next {
                Some(at) if at <= end => {
                    self.now = self.now.max(at);
                    for i in 0..self.len() {
                        let due = self.slots[i]
                            .node
                            .as_ref()
                            .and_then(Node::next_deadline)
                            .is_some_and(|t| t.as_millis() <= self.now);
                        if due {
                            self.apply(i, Input::Tick);
                        }
                    }
                    self.deliver_all();
                }
                _ => break,
            }
            steps += 1;
            assert!(steps < 1_000_000, "deadlines never move on");
        }
        self.now = end;
    }

    /// The events of node `i`, with their times.
    pub(crate) fn events(&self, i: usize) -> Vec<(u64, Event)> {
        self.log
            .iter()
            .filter(|r| r.node == i)
            .filter_map(|r| match &r.output {
                Output::Event(e) => Some((r.at, e.clone())),
                _ => None,
            })
            .collect()
    }

    /// The times at which node `i` reported `node` with `health`, at or after `from`.
    pub(crate) fn health_events(
        &self,
        i: usize,
        node: NodeId,
        health: Health,
        from: u64,
    ) -> Vec<u64> {
        self.events(i)
            .into_iter()
            .filter(|(at, e)| {
                *at >= from
                    && matches!(e, Event::Health { node: n, health: h } if *n == node && *h == health)
            })
            .map(|(at, _)| at)
            .collect()
    }

    /// The messages node `i` sent, with time and receiver.
    pub(crate) fn sent(&self, i: usize) -> Vec<(u64, NodeId, Vec<u8>)> {
        self.log
            .iter()
            .filter(|r| r.node == i)
            .filter_map(|r| match &r.output {
                Output::Send { peer, bytes } => Some((r.at, *peer, bytes.clone())),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn is_member(&self, i: usize) -> bool {
        self.slots[i]
            .node
            .as_ref()
            .is_some_and(|n| n.grants().is_some())
    }

    pub(crate) fn members(&self) -> Vec<usize> {
        (0..self.len()).filter(|&i| self.is_member(i)).collect()
    }
}

fn pair(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// A connected topology on `n` nodes: node `i > 0` links to `parents[i - 1] % i`, plus the
/// extra edges.
pub(crate) fn topology(n: usize, parents: &[u32], extra: &[(u32, u32)]) -> Vec<(usize, usize)> {
    let mut edges = BTreeSet::new();
    for i in 1..n {
        let parent = parents.get(i - 1).copied().unwrap_or(0) as usize % i;
        edges.insert(pair(i, parent));
    }
    for &(a, b) in extra {
        let (a, b) = (a as usize % n, b as usize % n);
        if a != b {
            edges.insert(pair(a, b));
        }
    }
    edges.into_iter().collect()
}

/// Hop distances from `from` over `edges`.
pub(crate) fn hops(n: usize, edges: &[(usize, usize)], from: usize) -> Vec<Option<u64>> {
    let mut dist = vec![None; n];
    dist[from] = Some(0);
    let mut queue = VecDeque::from([from]);
    while let Some(x) = queue.pop_front() {
        for &(a, b) in edges {
            let y = match (a == x, b == x) {
                (true, _) => b,
                (_, true) => a,
                _ => continue,
            };
            if dist[y].is_none() {
                dist[y] = Some(dist[x].unwrap() + 1);
                queue.push_back(y);
            }
        }
    }
    dist
}

/// A network of `n` nodes on `edges` in which node 0 claims and every other node joins with
/// an invite from a member chosen by `picks`, with some deliveries between joins.
pub(crate) fn mesh(n: usize, edges: &[(usize, usize)], picks: &[u32], noise: Vec<u32>) -> Net {
    let mut net = Net::new(n).with_noise(noise);
    for &(a, b) in edges {
        net.connect(a, b);
    }
    net.claim(0);
    for i in 1..n {
        let pick = picks.get(i).copied().unwrap_or(0) as usize;
        let members = net.members();
        let inviter = members[pick % members.len()];
        let invite = net.invite(inviter, [u8::try_from(i).unwrap(); 16]);
        net.join(i, invite);
        net.deliver_some(pick % 7);
    }
    net.deliver_all();
    net
}

// ---- The hand encoder. Written from docs/protocol.md, independent of the crate. ----

/// The message format version.
pub(crate) const V: u8 = 2;

pub(crate) const HELLO: u8 = 1;
pub(crate) const DIGEST: u8 = 2;
pub(crate) const IDS: u8 = 3;
pub(crate) const GRANTS: u8 = 4;
pub(crate) const HEARTBEAT: u8 = 5;
pub(crate) const JOIN: u8 = 6;
pub(crate) const REFUSED: u8 = 7;
pub(crate) const LEAVING: u8 = 8;
pub(crate) const INCARNATION: u8 = 9;

/// The kind byte of a message.
pub(crate) fn kind(bytes: &[u8]) -> u8 {
    bytes[1]
}

fn optional(out: &mut Vec<u8>, value: Option<[u8; 32]>) {
    match value {
        None => out.push(0),
        Some(v) => {
            out.push(1);
            out.extend_from_slice(&v);
        }
    }
}

pub(crate) fn hello(mesh: Option<[u8; 32]>, digest: Option<[u8; 32]>) -> Vec<u8> {
    let mut out = vec![V, HELLO];
    optional(&mut out, mesh);
    optional(&mut out, digest);
    out
}

pub(crate) fn digest(digest: [u8; 32]) -> Vec<u8> {
    let mut out = vec![V, DIGEST];
    out.extend_from_slice(&digest);
    out
}

/// Ids, written in the order given (the protocol wants them ascending).
pub(crate) fn ids(ids: &[[u8; 32]]) -> Vec<u8> {
    let mut out = vec![V, IDS];
    out.extend_from_slice(&u16::try_from(ids.len()).unwrap().to_be_bytes());
    for id in ids {
        out.extend_from_slice(id);
    }
    out
}

pub(crate) fn grants(grants: &[&[u8]]) -> Vec<u8> {
    let mut out = vec![V, GRANTS];
    out.extend_from_slice(&u16::try_from(grants.len()).unwrap().to_be_bytes());
    for grant in grants {
        out.extend_from_slice(&u16::try_from(grant.len()).unwrap().to_be_bytes());
        out.extend_from_slice(grant);
    }
    out
}

/// A heartbeat; beats are (node, incarnation, counter, age), written in the order given.
pub(crate) fn heartbeat(digest: [u8; 32], beats: &[([u8; 32], u64, u64, u32)]) -> Vec<u8> {
    let mut out = vec![V, HEARTBEAT];
    out.extend_from_slice(&digest);
    out.extend_from_slice(&u16::try_from(beats.len()).unwrap().to_be_bytes());
    for (node, incarnation, counter, age) in beats {
        out.extend_from_slice(node);
        out.extend_from_slice(&incarnation.to_be_bytes());
        out.extend_from_slice(&counter.to_be_bytes());
        out.extend_from_slice(&age.to_be_bytes());
    }
    out
}

pub(crate) fn join(invite: &[u8]) -> Vec<u8> {
    let mut out = vec![V, JOIN];
    out.extend_from_slice(&u16::try_from(invite.len()).unwrap().to_be_bytes());
    out.extend_from_slice(invite);
    out
}

pub(crate) fn refused(reason: u8) -> Vec<u8> {
    vec![V, REFUSED, reason]
}

/// A signed incarnation: the node id, the incarnation, and the node's signature under the
/// incarnation domain over the mesh id, the node id and the incarnation.
pub(crate) fn incarnation(key: &SecretKey, mesh: [u8; 32], incarnation: u64) -> Vec<u8> {
    let node = *key.node_id().as_bytes();
    let mut signed = mesh.to_vec();
    signed.extend_from_slice(&node);
    signed.extend_from_slice(&incarnation.to_be_bytes());
    let mut out = vec![V, INCARNATION];
    out.extend_from_slice(&node);
    out.extend_from_slice(&incarnation.to_be_bytes());
    out.extend_from_slice(&key.sign_incarnation(&signed));
    out
}

/// A word of leaving: the node id, the incarnation, and the node's signature under the leaving
/// domain over the mesh id, the node id and the incarnation.
pub(crate) fn leaving(key: &SecretKey, mesh: [u8; 32], incarnation: u64) -> Vec<u8> {
    let node = *key.node_id().as_bytes();
    let mut signed = mesh.to_vec();
    signed.extend_from_slice(&node);
    signed.extend_from_slice(&incarnation.to_be_bytes());
    let mut out = vec![V, LEAVING];
    out.extend_from_slice(&node);
    out.extend_from_slice(&incarnation.to_be_bytes());
    out.extend_from_slice(&key.sign_leaving(&signed));
    out
}

/// Stored state: version, key, incarnation, then the grant set and the invite, each behind a
/// presence byte.
pub(crate) fn stored(
    key: [u8; 32],
    incarnation: u64,
    grants: Option<&GrantSet>,
    invite: Option<&Invite>,
) -> Vec<u8> {
    let mut out = vec![1];
    out.extend_from_slice(&key);
    out.extend_from_slice(&incarnation.to_be_bytes());
    match grants {
        None => out.push(0),
        Some(set) => {
            let bytes = set.to_bytes();
            out.push(1);
            out.extend_from_slice(&u32::try_from(bytes.len()).unwrap().to_be_bytes());
            out.extend_from_slice(&bytes);
        }
    }
    match invite {
        None => out.push(0),
        Some(invite) => {
            out.push(1);
            out.extend_from_slice(
                &u16::try_from(invite.as_bytes().len())
                    .unwrap()
                    .to_be_bytes(),
            );
            out.extend_from_slice(invite.as_bytes());
        }
    }
    out
}

/// The grants of a set as byte slices, in canonical order.
pub(crate) fn grant_bytes(set: &GrantSet) -> Vec<Vec<u8>> {
    set.iter().map(|g: &Grant| g.as_bytes().to_vec()).collect()
}
