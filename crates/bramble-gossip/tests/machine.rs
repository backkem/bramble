//! Version 3's machine (decision 0081, section 2): nodes that carry the access core's records,
//! each with the core of its mesh, on a network of in-memory links. Laws over drawn orders of
//! delivery, and readable examples of entering, joining, removal, leaving and the older version.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bramble_access::hook::{
    Addresses, Admission, Core, Issuer, JoinCode, MeshId, RecordId, Sign, seed,
};
use bramble_gossip::{Command, Event, Input, Node, Output, Reply};
use bramble_gossip::{Config, Health, Stamp, Time};
use bramble_keys::{NodeId, OwnerSecret, SecretKey};
use proptest::prelude::*;

/// Where every core starts, by the boxes' clock.
const START: u64 = 1_767_225_600_000;
const HB: u64 = 1_000;

struct NodeSigner(SecretKey);

impl Sign for NodeSigner {
    fn public(&self) -> [u8; 32] {
        *self.0.node_id().as_bytes()
    }
    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign_record(to_be_signed)
    }
}

struct OwnerSigner(OwnerSecret);

impl Sign for OwnerSigner {
    fn public(&self) -> [u8; 32] {
        *self.0.owner_key().as_bytes()
    }
    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign_record(to_be_signed)
    }
}

/// One box: its machine, the core of its mesh, what it kept.
struct Bx {
    node: Node,
    core: Option<Core>,
    mesh: Option<MeshId>,
    held: Vec<u8>,
    kept: BTreeMap<RecordId, Vec<u8>>,
    events: Vec<Event>,
    replies: Vec<Reply>,
}

/// A network: boxes, the links up, the messages in flight, and the kinds sent.
struct Net {
    boxes: Vec<Bx>,
    owner: OwnerSigner,
    mesh: MeshId,
    seed: Vec<u8>,
    now: u64,
    links: BTreeSet<(usize, usize)>,
    queue: VecDeque<(usize, usize, Vec<u8>)>,
    /// (from, to, version, kind) of every message sent.
    sent: Vec<(usize, usize, u8, u8, Vec<u8>)>,
}

impl Net {
    fn new(n: usize) -> Net {
        let owner = OwnerSigner(OwnerSecret::from_bytes(&[0x0e; 32]));
        let (mesh, seed) = seed(&owner, [0x5e; 32]);
        let mut boxes = Vec::new();
        for i in 0..n {
            let mut entropy = [0u8; 32];
            entropy[0] = u8::try_from(i + 1).unwrap();
            let (node, outputs) =
                Node::boot(Config::default(), None, entropy, Time::from_millis(0), None).unwrap();
            let mut b = Bx {
                node,
                core: None,
                mesh: None,
                held: Vec::new(),
                kept: BTreeMap::new(),
                events: Vec::new(),
                replies: Vec::new(),
            };
            take(&mut b, outputs);
            boxes.push(b);
        }
        Net {
            boxes,
            owner,
            mesh,
            seed,
            now: 0,
            links: BTreeSet::new(),
            queue: VecDeque::new(),
            sent: Vec::new(),
        }
    }

    fn id(&self, i: usize) -> NodeId {
        self.boxes[i].node.node_id()
    }

    fn index(&self, id: NodeId) -> usize {
        self.boxes
            .iter()
            .position(|b| b.node.node_id() == id)
            .unwrap()
    }

    /// The owner's admission of box `i`: the seed and a membership grant naming its key.
    fn admission(&self, i: usize) -> Admission {
        let grant = Issuer::owner(self.mesh, &self.owner).membership(
            *self.id(i).as_bytes(),
            None,
            &[RecordId::from_bytes(*self.mesh.as_bytes())],
        );
        Admission::new(vec![self.seed.clone(), grant]).unwrap()
    }

    /// Makes box `i` a core of `mesh` if it holds none of it.
    fn core_for(&mut self, i: usize, mesh: MeshId) {
        let b = &mut self.boxes[i];
        if b.mesh != Some(mesh) {
            let signer = NodeSigner(b.node.secret_key().clone());
            b.core = Some(Core::new(
                mesh,
                Box::new(signer),
                Addresses::default(),
                START,
            ));
            b.mesh = Some(mesh);
        }
    }

    fn input(&mut self, i: usize, input: Input) {
        let now = Time::from_millis(self.now);
        let b = &mut self.boxes[i];
        let outputs = b.node.handle(
            now,
            Stamp::from_unix_millis(now.as_millis()),
            b.core.as_mut(),
            input,
        );
        self.carry(i, outputs);
    }

    fn carry(&mut self, i: usize, outputs: Vec<Output>) {
        for output in outputs {
            match output {
                Output::Send { peer, bytes } => {
                    let to = self.index(peer);
                    if self.links.contains(&(i, to)) {
                        self.sent.push((i, to, bytes[0], bytes[1], bytes.clone()));
                        self.queue.push_back((i, to, bytes));
                    }
                }
                Output::Close(peer) => {
                    // After what was sent before it: an empty message closes.
                    let to = self.index(peer);
                    if self.links.contains(&(i, to)) {
                        self.queue.push_back((i, to, Vec::new()));
                    }
                }
                other => take(&mut self.boxes[i], vec![other]),
            }
        }
    }

    fn command(&mut self, i: usize, command: Command) {
        self.input(i, Input::Command(command));
        self.deliver_all();
    }

    fn enter(&mut self, i: usize) {
        let admission = self.admission(i);
        self.core_for(i, admission.mesh());
        self.command(i, Command::Enter { admission });
    }

    fn connect(&mut self, a: usize, b: usize) {
        self.links.insert((a, b));
        self.links.insert((b, a));
        let (ia, ib) = (self.id(a), self.id(b));
        self.input(a, Input::PeerUp(ib));
        self.input(b, Input::PeerUp(ia));
        self.deliver_all();
    }

    fn cut(&mut self, a: usize, b: usize) {
        if self.links.remove(&(a, b)) | self.links.remove(&(b, a)) {
            let (ia, ib) = (self.id(a), self.id(b));
            self.input(a, Input::PeerDown(ib));
            self.input(b, Input::PeerDown(ia));
        }
    }

    fn deliver_one(&mut self) -> bool {
        let Some((from, to, bytes)) = self.queue.pop_front() else {
            return false;
        };
        if bytes.is_empty() {
            self.cut(from, to);
        } else if self.links.contains(&(from, to)) {
            let peer = self.id(from);
            self.input(to, Input::Message { peer, bytes });
        }
        true
    }

    fn deliver_all(&mut self) {
        let mut n = 0;
        while self.deliver_one() {
            n += 1;
            assert!(n < 1_000_000, "messages never stop");
        }
    }

    /// Time passes by `ms`, a heartbeat at a time, every box ticked.
    fn advance(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            self.now = (self.now + HB).min(end);
            for i in 0..self.boxes.len() {
                self.input(i, Input::Tick);
            }
            self.deliver_all();
        }
    }

    fn digest(&self, i: usize) -> [u8; 32] {
        *self.boxes[i].core.as_ref().unwrap().digest().as_bytes()
    }

    /// The owner makes a record on box `i`'s core and the box takes it up at its next call.
    fn owner_record(&mut self, i: usize, make: impl Fn(&Issuer<'_>, &Core) -> Vec<u8>) {
        let issuer = Issuer::owner(self.mesh, &self.owner);
        let core = self.boxes[i].core.as_mut().unwrap();
        let bytes = make(&issuer, core);
        core.insert(&bytes).unwrap();
        self.input(i, Input::Tick);
        self.deliver_all();
    }
}

/// The node key of a box that is never on the network, the `n`th.
fn other_key(n: u32) -> [u8; 32] {
    let mut secret = [7u8; 32];
    secret[..4].copy_from_slice(&n.to_be_bytes());
    *SecretKey::from_bytes(&secret).node_id().as_bytes()
}

fn take(b: &mut Bx, outputs: Vec<Output>) {
    for output in outputs {
        match output {
            Output::Persist(bytes) => b.held = bytes,
            Output::Keep { id, bytes } => {
                b.kept.insert(id, bytes);
            }
            Output::Event(e) => b.events.push(e),
            Output::Reply(r) => b.replies.push(r),
            _ => {}
        }
    }
}

/// Three boxes entered by the owner, linked in a line.
fn three() -> Net {
    let mut net = Net::new(3);
    for i in 0..3 {
        net.enter(i);
    }
    net.connect(0, 1);
    net.connect(1, 2);
    net
}

#[test]
fn boxes_entered_by_the_owner_meet_and_hold_one_record_set() {
    let mut net = three();
    net.advance(3 * HB);
    assert_eq!(net.digest(0), net.digest(1));
    assert_eq!(net.digest(1), net.digest(2));
    for i in 0..3 {
        assert!(net.boxes[i].node.is_member());
        assert!(
            net.boxes[i]
                .replies
                .iter()
                .any(|r| matches!(r, Reply::Entered(_)))
        );
        assert_eq!(net.boxes[i].node.members().count(), 3);
        for j in 0..3 {
            assert_eq!(net.boxes[i].node.health(&net.id(j)), Some(Health::Up));
        }
    }
    // Every record came to each box as `records` and was kept, as the core holds it.
    for b in &net.boxes {
        let core = b.core.as_ref().unwrap();
        let ids: BTreeSet<RecordId> = core.ids().collect();
        assert_eq!(b.kept.keys().copied().collect::<BTreeSet<_>>(), ids);
    }
    // Each says it is in step with a member peer holding its record set.
    assert!(
        net.boxes
            .iter()
            .all(|b| (b.events.iter()).any(|e| matches!(e, Event::InStep { sent: Some(_), .. })))
    );
    // No byte of version 2 left any box.
    assert!(net.sent.iter().all(|s| s.2 == 3));
}

#[test]
fn a_box_joins_with_an_invite_through_the_closure() {
    let mut net = Net::new(2);
    net.enter(0);
    net.command(0, Command::Invite { token: [0x70; 16] });
    let Some(Reply::Invite(invite)) = net.boxes[0].replies.last().cloned() else {
        panic!("{:?}", net.boxes[0].replies);
    };
    net.core_for(1, invite.mesh());
    net.command(1, Command::Join { invite });
    assert_eq!(net.boxes[1].node.joining(), Some(net.mesh));
    net.connect(0, 1);
    net.advance(2 * HB);
    assert!(net.boxes[1].node.is_member());
    assert!(net.boxes[1].events.contains(&Event::Joined(net.mesh)));
    assert_eq!(net.boxes[1].node.joining(), None);
    assert_eq!(net.digest(0), net.digest(1));
    assert_eq!(net.boxes[0].node.health(&net.id(1)), Some(Health::Up));
    // A join (kind 6) went from box 1 to box 0, once.
    let joins = net.sent.iter().filter(|s| s.3 == 6).count();
    assert_eq!(joins, 1);
}

/// Whichever key is the lower, the inviter's or the joiner's: the grant the inviter makes changes
/// its digest, and of the two the lower key starts the reconciliation that brings it across (the
/// higher told its digest already, and does not tell it again unchanged). The case the simulator
/// found, the inviter the lower, ended with the joiner never a member.
#[test]
fn a_join_ends_in_step_whichever_key_is_lower() {
    for inviter_lower in [true, false] {
        let mut net = Net::new(2);
        let lower = usize::from(net.id(1).as_bytes() < net.id(0).as_bytes());
        let (a, b) = if inviter_lower {
            (lower, 1 - lower)
        } else {
            (1 - lower, lower)
        };
        net.enter(a);
        net.command(a, Command::Invite { token: [0x71; 16] });
        let Some(Reply::Invite(invite)) = net.boxes[a].replies.last().cloned() else {
            panic!("{:?}", net.boxes[a].replies);
        };
        net.core_for(b, invite.mesh());
        net.command(b, Command::Join { invite });
        net.connect(a, b);
        // No tick: the messages alone must bring it in.
        assert!(
            net.boxes[b].node.is_member(),
            "inviter lower: {inviter_lower}"
        );
        assert_eq!(
            net.digest(a),
            net.digest(b),
            "inviter lower: {inviter_lower}"
        );
    }
}

#[test]
fn a_spent_invite_is_refused_with_the_cores_code() {
    let mut net = Net::new(3);
    net.enter(0);
    net.command(0, Command::Invite { token: [0x70; 16] });
    let Some(Reply::Invite(invite)) = net.boxes[0].replies.last().cloned() else {
        panic!();
    };
    for i in [1, 2] {
        net.core_for(i, invite.mesh());
        net.command(
            i,
            Command::Join {
                invite: invite.clone(),
            },
        );
    }
    net.connect(0, 1);
    net.advance(HB);
    net.connect(0, 2);
    net.advance(HB);
    assert!(net.boxes[1].node.is_member());
    assert!(!net.boxes[2].node.is_member());
    let refused = net.boxes[2].events.iter().find_map(|e| match e {
        Event::JoinRefused { code, .. } => Some(*code),
        _ => None,
    });
    assert_eq!(refused.map(JoinCode::word), Some("spent-token"));
    assert!(
        net.boxes[0]
            .events
            .iter()
            .any(|e| matches!(e, Event::Line(l) if l.contains("spent-token")))
    );
}

#[test]
fn records_beyond_one_message_go_in_several_in_canonical_order() {
    let mut net = Net::new(2);
    net.enter(0);
    net.enter(1);
    // The owner admits 400 more keys on box 0 alone: some 100 KB of records.
    for k in 0..400u32 {
        let key = other_key(k);
        let issuer = Issuer::owner(net.mesh, &net.owner);
        let core = net.boxes[0].core.as_mut().unwrap();
        let grant = issuer.membership(key, None, &core.membership_heads());
        core.insert(&grant).unwrap();
    }
    net.input(0, Input::Tick);
    net.connect(0, 1);
    net.advance(2 * HB);
    assert_eq!(net.digest(0), net.digest(1));
    let records = net.sent.iter().filter(|s| s.0 == 0 && s.3 == 4).count();
    assert!(records > 1, "{records} records messages");
    assert_eq!(net.boxes[1].core.as_ref().unwrap().ids().count(), 403);
}

/// A large give is paced, a records message a round trip (decision 0081, "Its pace"), and a link
/// cut in the middle of it ends in step once it is back: what came before its parents waits for
/// them, and the next reconciliation takes up the rest.
#[test]
fn a_link_cut_in_a_paced_reconciliation_ends_in_step() {
    let mut net = Net::new(2);
    net.enter(0);
    net.enter(1);
    for k in 0..1_200u32 {
        let key = other_key(k);
        let issuer = Issuer::owner(net.mesh, &net.owner);
        let core = net.boxes[0].core.as_mut().unwrap();
        let grant = issuer.membership(key, None, &core.membership_heads());
        core.insert(&grant).unwrap();
    }
    net.input(0, Input::Tick);
    // Linked by hand: a few rounds, then the cable is pulled.
    net.links.insert((0, 1));
    net.links.insert((1, 0));
    let (a, b) = (net.id(0), net.id(1));
    net.input(0, Input::PeerUp(b));
    net.input(1, Input::PeerUp(a));
    let mut records = 0;
    while records < 3 && net.deliver_one() {
        records = net.sent.iter().filter(|s| s.0 == 0 && s.3 == 4).count();
    }
    // No answer gives more than one records message.
    assert!(
        net.sent
            .iter()
            .filter(|s| s.0 == 0 && s.3 == 4)
            .all(|s| s.4.len() <= 65_536)
    );
    let held = net.boxes[1].core.as_ref().unwrap().ids().count();
    assert!(held < 1_203, "{held} held before the cut");
    net.cut(0, 1);
    net.advance(2 * HB);
    net.connect(0, 1);
    net.advance(4 * HB);
    assert_eq!(net.digest(0), net.digest(1));
    assert_eq!(net.boxes[1].core.as_ref().unwrap().ids().count(), 1_203);
}

/// Delivers every message in flight but those from `from` to `to`, which it holds aside, in order.
fn deliver_holding(net: &mut Net, from: usize, to: usize, held: &mut Vec<Vec<u8>>) {
    while let Some((f, t, bytes)) = net.queue.pop_front() {
        if (f, t) == (from, to) {
            held.push(bytes);
        } else if bytes.is_empty() {
            net.cut(f, t);
        } else if net.links.contains(&(f, t)) {
            let peer = net.id(f);
            net.input(t, Input::Message { peer, bytes });
        }
    }
}

/// A reconciliation's end covers what it compared, and no more (found by the simulator's sweep,
/// `unplugged-box-line` seed 7882; decision 0081, "Its pace"). On a line a, m, c, m holds the
/// lowest key and starts reconciliations with both. The owner makes a record on m, which starts
/// one with a; while a's answer is on its way, the owner makes a record on c, which m takes from c.
/// Then a's last answer arrives, "nothing more needed" for what m held when it asked: m starts the
/// next at once, and the three are in step with no heartbeat. Before, m stamped the end with the
/// digest it held after c's record, and started none for that pair until its next heartbeat and
/// a's next digest: about two heartbeats, past I1's bound on a line of five.
#[test]
fn a_record_taken_while_a_reconciliation_is_open_starts_the_next_at_once() {
    let mut net = Net::new(3);
    let mut by_key: Vec<usize> = (0..3).collect();
    by_key.sort_by_key(|i| *net.id(*i).as_bytes());
    let (m, c, a) = (by_key[0], by_key[1], by_key[2]);
    for i in 0..3 {
        net.enter(i);
    }
    net.connect(a, m);
    net.connect(m, c);
    net.advance(3 * HB);
    assert_eq!(net.digest(a), net.digest(m));
    assert_eq!(net.digest(m), net.digest(c));
    let record = |net: &mut Net, at: usize, k: u32| {
        let issuer = Issuer::owner(net.mesh, &net.owner);
        let core = net.boxes[at].core.as_mut().unwrap();
        let grant = issuer.membership(other_key(k), None, &core.membership_heads());
        core.insert(&grant).unwrap();
    };
    // The owner's record on m: m starts a reconciliation with a. What a says to m waits.
    let mut held = Vec::new();
    record(&mut net, m, 0);
    net.input(m, Input::Tick);
    deliver_holding(&mut net, a, m, &mut held);
    assert!(!held.is_empty(), "a answered m");
    // The owner's record on c, taken by m from c, while a's answer is still on its way.
    let before = net.digest(m);
    record(&mut net, c, 1);
    net.input(c, Input::Tick);
    deliver_holding(&mut net, a, m, &mut held);
    assert_ne!(net.digest(m), before, "m took c's record");
    assert_eq!(net.digest(m), net.digest(c));
    // a's answer arrives; no tick, no heartbeat.
    for bytes in held {
        net.queue.push_back((a, m, bytes));
    }
    net.deliver_all();
    assert_eq!(net.digest(a), net.digest(m), "a and m in step at once");
    // The seed, three admissions and the two records.
    assert_eq!(net.boxes[a].core.as_ref().unwrap().ids().count(), 6);
}

// ---- A peer that is not a member (decision 0081, slice 4h). ----

/// What an outsider, box `o`, says to box `to` as a peer that names the mesh: its words are made
/// by hand, and nothing sent to it is ever answered (its own machine hears nothing).
struct Outsider {
    o: usize,
    to: usize,
}

impl Outsider {
    fn say(&self, net: &mut Net, bytes: Vec<u8>) {
        let peer = net.id(self.o);
        net.input(self.to, Input::Message { peer, bytes });
        self.mute(net);
    }

    fn mute(&self, net: &mut Net) {
        let o = self.o;
        net.queue.retain(|(_, to, _)| *to != o);
    }

    /// A hello naming the mesh, and the start of a reconciliation that differs from anything.
    fn open(&self, net: &mut Net) {
        let mut hello = vec![3, 1, 1];
        hello.extend_from_slice(net.mesh.as_bytes());
        hello.push(0);
        self.say(net, hello);
        self.ranges(net);
    }

    /// A `ranges` of one fingerprint to the end: always answered with more ranges.
    fn ranges(&self, net: &mut Net) {
        let mut ranges = vec![3, 3, 1, 0, 1];
        ranges.extend_from_slice(&[0xff; 16]);
        self.say(net, ranges);
    }

    /// A `records` message of one record.
    fn give(&self, net: &mut Net, record: &[u8]) {
        let len = u16::try_from(record.len()).unwrap();
        let mut bytes = vec![3, 4, 0, 1];
        bytes.extend_from_slice(&len.to_be_bytes());
        bytes.extend_from_slice(record);
        self.say(net, bytes);
    }

    /// Time passes by `ms`, a heartbeat at a time, what is sent to the outsider dropped.
    fn wait(&self, net: &mut Net, ms: u64) {
        for _ in 0..ms / HB {
            net.advance(HB);
            self.mute(net);
        }
    }
}

/// The owner's membership grants of `n` keys no box holds, made on box `at`'s core and inserted
/// there; their bytes, in order.
fn grants_on(net: &mut Net, at: usize, n: u32) -> Vec<Vec<u8>> {
    let mut made = Vec::new();
    for k in 0..n {
        let issuer = Issuer::owner(net.mesh, &net.owner);
        let core = net.boxes[at].core.as_mut().unwrap();
        let grant = issuer.membership(other_key(1_000 + k), None, &core.membership_heads());
        core.insert(&grant).unwrap();
        made.push(grant);
    }
    net.input(at, Input::Tick);
    net.deliver_all();
    made
}

/// Two members `a` and `b` in step, then cut apart while the owner makes `n` records on `b`.
fn two_apart(n: u32, a: usize, b: usize) -> (Net, Vec<Vec<u8>>) {
    let mut net = Net::new(3);
    net.enter(a);
    net.enter(b);
    net.connect(a, b);
    net.advance(3 * HB);
    assert_eq!(net.digest(a), net.digest(b));
    net.cut(a, b);
    let made = grants_on(&mut net, b, n);
    assert_ne!(net.digest(a), net.digest(b));
    (net, made)
}

/// The two orders of two members' keys: (the lower, the higher), then the other way round.
fn both_orders(net: &Net) -> [(usize, usize); 2] {
    let lower = usize::from(net.id(1).as_bytes() < net.id(0).as_bytes());
    [(lower, 1 - lower), (1 - lower, lower)]
}

/// A peer that is not a member says hello naming the mesh, opens a reconciliation, gives one
/// record new to box `a` and falls silent, its link up. Its reconciliation stops moving and is
/// given up after the suspect interval like any other; then `a` reconciles with a member peer
/// that holds what it lacks. Before, a session was given up only at a heartbeat to a member
/// peer: the outsider fed `a` for as long as its link stayed up, and `a` started no
/// reconciliation elsewhere and answered none.
#[test]
fn a_silent_outsider_does_not_stop_a_members_sync() {
    for (a, b) in both_orders(&Net::new(2)) {
        let (mut net, made) = two_apart(2, a, b);
        net.connect(a, 2);
        let outsider = Outsider { o: 2, to: a };
        outsider.open(&mut net);
        outsider.give(&mut net, &made[0]);
        net.connect(a, b);
        outsider.mute(&mut net);
        outsider.wait(&mut net, 5_000 + 3 * HB);
        assert_eq!(net.digest(a), net.digest(b), "a={a} b={b}");
        // The outsider's reconciliation was ended in words.
        let done = net
            .sent
            .iter()
            .any(|s| (s.0, s.1) == (a, 2) && s.4 == [3, 3, 1, 0, 0]);
        assert!(done, "a ended the outsider's reconciliation");
    }
}

/// A peer that is not a member keeps its reconciliation moving and gives box `a` one record new to
/// it every four seconds, just inside the suspect interval, out of 30 it relays. A member peer that
/// holds them all (and could hold a taking back) does not wait behind it: the outsider's feed is
/// ended as soon as the member's reconciliation would start or is started, whichever key is the
/// lower, and `a` is in step with the member within a few heartbeats.
#[test]
fn a_dripping_outsider_yields_to_a_member() {
    for (a, b) in both_orders(&Net::new(2)) {
        let (mut net, made) = two_apart(30, a, b);
        net.connect(a, 2);
        let outsider = Outsider { o: 2, to: a };
        outsider.open(&mut net);
        outsider.give(&mut net, &made[0]);
        net.connect(a, b);
        outsider.mute(&mut net);
        let mut in_step_at = None;
        for (i, record) in made.iter().enumerate().skip(1).take(10) {
            outsider.ranges(&mut net);
            outsider.give(&mut net, record);
            outsider.wait(&mut net, 4 * HB);
            if in_step_at.is_none() && net.digest(a) == net.digest(b) {
                in_step_at = Some(i);
            }
        }
        assert_eq!(
            in_step_at,
            Some(1),
            "a={a} b={b}: in step at the first drip's end"
        );
    }
}

/// A joining node's only feeder, a peer that names the mesh and gives it the seed, falls silent;
/// then a member links. The joiner counts no peer a member yet, so no member comes first: the
/// silent feed is given up after the suspect interval, and the member's closure brings it in.
/// Before, the joiner never beat, so nothing gave up the feed, and it never joined.
#[test]
fn a_joiner_whose_feeder_falls_silent_joins_through_another() {
    for (m, j) in both_orders(&Net::new(2)) {
        let mut net = Net::new(3);
        net.enter(m);
        net.command(m, Command::Invite { token: [0x72; 16] });
        let Some(Reply::Invite(invite)) = net.boxes[m].replies.last().cloned() else {
            panic!("{:?}", net.boxes[m].replies);
        };
        net.core_for(j, invite.mesh());
        net.command(j, Command::Join { invite });
        net.connect(j, 2);
        let outsider = Outsider { o: 2, to: j };
        outsider.open(&mut net);
        let seed = net.seed.clone();
        outsider.give(&mut net, &seed);
        net.connect(m, j);
        outsider.mute(&mut net);
        outsider.wait(&mut net, 5_000 + 3 * HB);
        assert!(net.boxes[j].node.is_member(), "member {m}, joiner {j}");
        assert_eq!(net.digest(m), net.digest(j));
    }
}
#[test]
fn a_box_taken_back_is_passed_over_at_once_and_stops_beating() {
    let mut net = three();
    net.advance(2 * HB);
    let two = *net.id(2).as_bytes();
    net.owner_record(0, |issuer, core| {
        issuer.taking_back(&core.membership(&two), &core.membership_heads())
    });
    net.advance(HB);
    assert!(!net.boxes[2].node.is_member());
    assert!(net.boxes[2].events.contains(&Event::Removed(net.mesh)));
    for i in [0, 1] {
        assert!(
            net.boxes[i]
                .events
                .contains(&Event::MemberRemoved(net.id(2)))
        );
        assert_eq!(net.boxes[i].node.health(&net.id(2)), None);
        assert_eq!(net.boxes[i].node.members().count(), 2);
    }
    assert_eq!(net.digest(0), net.digest(2));
    // From now on box 2 sends no heartbeat and is sent none.
    let before = net.sent.len();
    net.advance(3 * HB);
    assert!(
        net.sent[before..]
            .iter()
            .all(|s| s.3 != 5 || (s.0 != 2 && s.1 != 2))
    );
}

#[test]
fn a_word_of_leaving_is_signed_over_the_new_mesh_and_checked_by_the_core() {
    let mut net = three();
    net.advance(2 * HB);
    net.command(2, Command::Leave);
    assert_eq!(net.boxes[2].replies.last(), Some(&Reply::Leaving));
    // Box 0 hears it through box 1, which passed it on once.
    assert_eq!(net.boxes[0].node.health(&net.id(2)), Some(Health::Down));
    let leavings = net.sent.iter().filter(|s| s.3 == 8).count();
    assert_eq!(leavings, 2);
}

#[test]
fn a_hello_of_version_2_closes_the_link_once_said() {
    let mut net = Net::new(2);
    net.enter(0);
    for _ in 0..2 {
        net.links.insert((0, 1));
        net.links.insert((1, 0));
        let one = net.id(1);
        net.input(0, Input::PeerUp(one));
        // Box 1 speaks version 2: its hello names no mesh.
        net.input(
            0,
            Input::Message {
                peer: one,
                bytes: vec![2, 1, 0, 0],
            },
        );
        net.deliver_all();
        assert!(!net.links.contains(&(0, 1)));
    }
    let said = net.boxes[0]
        .events
        .iter()
        .filter(|e| **e == Event::OlderPeer(net.id(1)))
        .count();
    assert_eq!(said, 1);
}

#[test]
fn a_member_closes_a_link_to_another_mesh_saying_why() {
    let mut net = Net::new(2);
    net.enter(0);
    // Box 1 is entered in a mesh of another owner.
    let other = OwnerSigner(OwnerSecret::from_bytes(&[0x0f; 32]));
    let (mesh, seed) = seed(&other, [1; 32]);
    let grant = Issuer::owner(mesh, &other).membership(
        *net.id(1).as_bytes(),
        None,
        &[RecordId::from_bytes(*mesh.as_bytes())],
    );
    let admission = Admission::new(vec![seed, grant]).unwrap();
    net.core_for(1, mesh);
    net.command(1, Command::Enter { admission });
    net.connect(0, 1);
    assert!(!net.links.contains(&(0, 1)));
    // Both close; the first close to arrive ends the link, so at least one hears why.
    assert!(
        net.boxes[1].events.contains(&Event::OtherMesh(net.id(0)))
            || net.boxes[0].events.contains(&Event::OtherMesh(net.id(1)))
    );
    assert!(net.sent.iter().any(|s| s.3 == 7));
}

#[test]
fn a_restart_reads_back_what_was_kept() {
    let mut net = three();
    net.advance(2 * HB);
    let b = &net.boxes[1];
    assert_eq!(bramble_gossip::mesh_of(&b.held).unwrap(), Some(net.mesh));
    assert!(bramble_gossip::mesh_of(&[1, 2, 3]).is_err());
    let mut core = Core::new(
        net.mesh,
        Box::new(NodeSigner(b.node.secret_key().clone())),
        Addresses::default(),
        START,
    );
    let lines = core.restore(
        b.kept
            .iter()
            .map(|(k, v)| (k.as_bytes().as_slice(), v.as_slice())),
    );
    assert!(lines.is_empty(), "{lines:?}");
    let (node, outputs) = Node::boot(
        Config::default(),
        Some(&b.held),
        [0; 32],
        Time::from_millis(net.now),
        Some(&mut core),
    )
    .unwrap();
    assert!(matches!(outputs.first(), Some(Output::Persist(_))));
    assert_eq!(node.node_id(), net.id(1));
    assert_eq!(node.mesh(), Some(net.mesh));
    assert!(node.is_member());
    assert_eq!(*core.digest().as_bytes(), net.digest(1));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Whatever the order messages are delivered in, and whichever box the owner's records are
    /// made on, the linked boxes end with one record set and every member counted.
    #[test]
    fn any_order_of_delivery_ends_in_one_record_set(
        picks in prop::collection::vec(any::<prop::sample::Index>(), 0..400),
        on in prop::collection::vec(0usize..4, 1..6),
    ) {
        let mut net = Net::new(4);
        for i in 0..4 {
            net.enter(i);
        }
        for (n, i) in on.iter().enumerate() {
            let key = other_key(1000 + u32::try_from(n).unwrap());
            let issuer = Issuer::owner(net.mesh, &net.owner);
            let core = net.boxes[*i].core.as_mut().unwrap();
            let grant = issuer.membership(key, None, &core.membership_heads());
            core.insert(&grant).unwrap();
        }
        for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
            net.links.insert((a, b));
            net.links.insert((b, a));
            let (ia, ib) = (net.id(a), net.id(b));
            net.input(a, Input::PeerUp(ib));
            net.input(b, Input::PeerUp(ia));
        }
        // Delivered out of order across links (in order on each), as drawn.
        for pick in picks {
            if net.queue.is_empty() {
                break;
            }
            let k = pick.index(net.queue.len());
            let (from, to, _) = net.queue[k];
            // The first in flight on the same link goes first.
            let first = net.queue.iter().position(|q| q.0 == from && q.1 == to).unwrap();
            let (from, to, bytes) = net.queue.remove(first).unwrap();
            let peer = net.id(from);
            net.input(to, Input::Message { peer, bytes });
        }
        net.advance(4 * HB);
        for i in 1..4 {
            prop_assert_eq!(net.digest(0), net.digest(i));
        }
        for b in &net.boxes {
            prop_assert_eq!(b.node.members().count(), 4 + on.len());
        }
    }
}

// ---- Golden vectors. ----
//
// The scenario: the owner (secret key 32 bytes `0x0e`) founds the mesh with nonce 32 bytes `0x5e`;
// box 0 (node secret key `0x01` and 31 zeros) and box 3 (`0x04` …) are entered by the owner's
// admissions, box 3 also holding the owner's grant to a key no box has (secret `0x07` …, its first
// four bytes 0). Box 0 invites with token 16 bytes `0x70`; box 1 (`0x02` …) joins with it over a
// link to box 0, at time 0; one heartbeat passes. Box 2 (`0x03` …) presents the same invite to box
// 0 and is refused; box 3 is linked to box 0 (each lacks a record of the other's); box 1 leaves.
// Each file in `tests/vectors/` holds the first message of its kind that was sent, as hex (64
// digits per line); `held.hex` is box 0's `gossip/held` at the end, `held-joining.hex` box 1's
// while it joins. To change them on purpose, regenerate and review the diff:
//
// BRAMBLE_REGENERATE_VECTORS=1 cargo test -p bramble-gossip --test machine vectors

const FILES: [(&str, &str); 12] = [
    ("hello.hex", include_str!("vectors/hello.hex")),
    ("digest.hex", include_str!("vectors/digest.hex")),
    ("ranges.hex", include_str!("vectors/ranges.hex")),
    ("records.hex", include_str!("vectors/records.hex")),
    ("heartbeat.hex", include_str!("vectors/heartbeat.hex")),
    ("join.hex", include_str!("vectors/join.hex")),
    ("refused.hex", include_str!("vectors/refused.hex")),
    ("leaving.hex", include_str!("vectors/leaving.hex")),
    ("incarnation.hex", include_str!("vectors/incarnation.hex")),
    ("want.hex", include_str!("vectors/want.hex")),
    ("held.hex", include_str!("vectors/held.hex")),
    ("held-joining.hex", include_str!("vectors/held-joining.hex")),
];

fn to_hex(bytes: &[u8]) -> String {
    let digits: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let mut out = String::new();
    for line in digits.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(line).unwrap());
        out.push('\n');
    }
    out
}

/// Runs the scenario; the bytes of each vector, in the order of `FILES`.
fn build() -> (Net, Vec<Vec<u8>>) {
    let mut net = Net::new(4);
    net.enter(0);
    let extra = other_key(0);
    net.core_for(3, net.mesh);
    {
        let admission = net.admission(3);
        net.command(3, Command::Enter { admission });
        let issuer = Issuer::owner(net.mesh, &net.owner);
        let core = net.boxes[3].core.as_mut().unwrap();
        let grant = issuer.membership(extra, None, &core.membership_heads());
        core.insert(&grant).unwrap();
        net.input(3, Input::Tick);
    }
    net.command(0, Command::Invite { token: [0x70; 16] });
    let Some(Reply::Invite(invite)) = net.boxes[0].replies.last().cloned() else {
        panic!("no invite");
    };
    net.core_for(1, invite.mesh());
    net.command(
        1,
        Command::Join {
            invite: invite.clone(),
        },
    );
    let joining = net.boxes[1].held.clone();
    net.connect(0, 1);
    net.advance(HB);
    net.core_for(2, invite.mesh());
    net.command(2, Command::Join { invite });
    net.connect(0, 2);
    net.connect(0, 3);
    net.advance(HB);
    net.command(1, Command::Leave);
    let first = |k: u8| {
        net.sent
            .iter()
            .find(|s| s.3 == k)
            .map(|s| s.4.clone())
            .unwrap_or_else(|| panic!("no message of kind {k}"))
    };
    let mut vectors: Vec<Vec<u8>> = (1..=10).map(first).collect();
    vectors.push(net.boxes[0].held.clone());
    vectors.push(joining);
    (net, vectors)
}

#[test]
fn vectors_do_not_drift() {
    let (_, built) = build();
    if std::env::var_os("BRAMBLE_REGENERATE_VECTORS").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
        std::fs::create_dir_all(&dir).unwrap();
        for ((name, _), bytes) in FILES.iter().zip(&built) {
            std::fs::write(dir.join(name), to_hex(bytes)).unwrap();
        }
        return;
    }
    for ((name, checked_in), bytes) in FILES.iter().zip(&built) {
        assert_eq!(
            checked_in.replace("\r\n", "\n"),
            to_hex(bytes),
            "tests/vectors/{name} has drifted; see the vectors' notes to regenerate on purpose"
        );
    }
}

/// The bytes decision 0081, section 2 gives, written by hand, are the machine's.
#[test]
fn vectors_are_the_decisions_bytes() {
    let (net, built) = build();
    let mesh = *net.mesh.as_bytes();
    let statement = |kind: u8, secret: u8, incarnation: u64| {
        let mut s = [0u8; 32];
        s[0] = secret;
        let key = SecretKey::from_bytes(&s);
        let node = *key.node_id().as_bytes();
        let mut signed = mesh.to_vec();
        signed.extend_from_slice(&node);
        signed.extend_from_slice(&incarnation.to_be_bytes());
        let signature = if kind == 8 {
            key.sign_leaving(&signed)
        } else {
            key.sign_incarnation(&signed)
        };
        let mut out = vec![3, kind];
        out.extend_from_slice(&node);
        out.extend_from_slice(&incarnation.to_be_bytes());
        out.extend_from_slice(&signature);
        out
    };
    // The first hello is box 0's to box 1, naming the mesh and box 0's digest then.
    assert_eq!(&built[0][..4], &[3, 1, 1, mesh[0]]);
    assert_eq!(&built[0][3..35], &mesh);
    assert_eq!(built[0][35], 1);
    assert_eq!(built[0].len(), 68);
    assert_eq!(built[6], vec![3, 7, 1]);
    // Box 1 leaves in its first incarnation; the first signed incarnation sent is box 0's own.
    assert_eq!(built[7], statement(8, 2, 1));
    assert_eq!(built[8], statement(9, 1, 1));
    // The join carries the invite record, as its text holds it.
    let invite = net.boxes[0]
        .replies
        .iter()
        .find_map(|r| match r {
            Reply::Invite(i) => Some(i.clone()),
            _ => None,
        })
        .unwrap();
    let mut join = vec![3, 6];
    join.extend_from_slice(&u16::try_from(invite.record().len()).unwrap().to_be_bytes());
    join.extend_from_slice(invite.record());
    assert_eq!(built[5], join);
    // Box 0's held blob: version 1, its secret, incarnation 1, the mesh, no invite.
    let mut held = vec![1, 1];
    held.extend_from_slice(&[0; 31]);
    held.extend_from_slice(&1u64.to_be_bytes());
    held.push(1);
    held.extend_from_slice(&mesh);
    held.push(0);
    assert_eq!(built[10], held);
    // Box 1's while it joins: the invite's text after the mesh.
    let text = invite.text();
    let mut joining = vec![1, 2];
    joining.extend_from_slice(&[0; 31]);
    joining.extend_from_slice(&1u64.to_be_bytes());
    joining.push(1);
    joining.extend_from_slice(&mesh);
    joining.push(1);
    joining.extend_from_slice(&u16::try_from(text.len()).unwrap().to_be_bytes());
    joining.extend_from_slice(text.as_bytes());
    assert_eq!(built[11], joining);
}

/// An in-step is stamped with the wall clock's reading when the box first sent the beat its peer
/// echoed beside the equal digest (`spec/freshness.md`, "In step"), and nothing else stamps one:
/// a digest message, an echo older than the beats kept, one of another incarnation, one of a
/// counter never sent.
#[test]
fn an_in_step_is_as_old_as_the_beat_it_echoes_and_a_lie_stamps_nothing() {
    let mut net = three();
    net.advance(3 * HB);
    let stamps = |net: &mut Net| -> Vec<u64> {
        let events = std::mem::take(&mut net.boxes[0].events);
        (events.iter())
            .filter_map(|e| match e {
                Event::InStep { sent, .. } => sent.map(|s| s.as_unix_millis()),
                _ => None,
            })
            .collect()
    };
    stamps(&mut net);
    // Each heartbeat of box 1 echoes the beat box 0 sent at most a heartbeat before.
    net.advance(5 * HB);
    let seen = stamps(&mut net);
    assert!(!seen.is_empty());
    assert!(
        seen.iter().all(|&s| s < net.now && net.now - s <= 6 * HB),
        "{seen:?}"
    );

    let (me, peer) = (net.id(0), net.id(1));
    let lie = |net: &mut Net, incarnation: u64, counter: u64| {
        let mut bytes = vec![3, 5];
        bytes.extend_from_slice(&net.digest(0));
        bytes.extend_from_slice(&1u16.to_be_bytes());
        bytes.extend_from_slice(me.as_bytes());
        bytes.extend_from_slice(&incarnation.to_be_bytes());
        bytes.extend_from_slice(&counter.to_be_bytes());
        bytes.extend_from_slice(&0u32.to_be_bytes());
        net.input(0, Input::Message { peer, bytes });
    };
    // A digest message tells the digest and no beat.
    let mut digest = vec![3, 2];
    digest.extend_from_slice(&net.digest(0));
    net.input(
        0,
        Input::Message {
            peer,
            bytes: digest,
        },
    );
    assert_eq!(stamps(&mut net), Vec::<u64>::new());
    // A beat sent past the last kept: 70 heartbeats on, the echo of the first of the run.
    let incarnation = net.boxes[0].node.incarnation(&me).unwrap();
    net.advance(70 * HB);
    stamps(&mut net);
    lie(&mut net, incarnation, 1);
    assert_eq!(stamps(&mut net), Vec::<u64>::new());
    // Another incarnation, and a counter of its own never sent.
    lie(&mut net, incarnation + 1, 2);
    assert_eq!(stamps(&mut net), Vec::<u64>::new());
    lie(&mut net, incarnation, u64::MAX);
    assert_eq!(stamps(&mut net), Vec::<u64>::new());
}
