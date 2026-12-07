//! The laws of gossip, as property tests over generated topologies and schedules, on the
//! in-test network of `common` (no delay on links, any interleaving across them).

mod common;

use std::collections::BTreeSet;

use bramble_gossip::{Command, Event, Health, Input, Node, Output, Reply, Time};
use bramble_membership::{GrantSet, Invite, NodeId};
use common::*;
use proptest::prelude::*;

const SIZES: [usize; 4] = [2, 3, 5, 9];

fn size() -> impl Strategy<Value = usize> {
    (0..SIZES.len()).prop_map(|i| SIZES[i])
}

/// A size, a connected topology on it, delivery noise and choices.
type Shape = (usize, Vec<(usize, usize)>, Vec<u32>, Vec<u32>);

/// Generates a [`Shape`].
fn shape() -> impl Strategy<Value = Shape> {
    size().prop_flat_map(|n| {
        (
            Just(n),
            proptest::collection::vec(any::<u32>(), n),
            proptest::collection::vec((any::<u32>(), any::<u32>()), 0..n),
            proptest::collection::vec(any::<u32>(), 1..64),
            proptest::collection::vec(any::<u32>(), 16),
        )
            .prop_map(|(n, parents, extra, noise, picks)| {
                (n, topology(n, &parents, &extra), noise, picks)
            })
    })
}

fn all_ids(net: &Net) -> BTreeSet<NodeId> {
    (0..net.len()).map(|i| net.id(i)).collect()
}

fn members_of(node: &Node) -> BTreeSet<NodeId> {
    node.grants().unwrap().resolve().iter().copied().collect()
}

/// Whether health through `h` hops is sure. A relay passes beats on at its own heartbeat, so
/// a beat ages by up to a heartbeat interval at each one, and here (links deliver at once) a
/// live member's latest beat is at most `h + 1` intervals old. Farther than this, a live
/// member may look `suspect` now and then.
fn near(h: u64) -> bool {
    (h + 1) * HB < SUSPECT
}

/// The law of `claims_and_joins_converge`, for one shape.
fn converges((n, edges, noise, picks): Shape) -> Result<(), TestCaseError> {
    let mut net = mesh(n, &edges, &picks, noise);
    let digest = net.node(0).grants().unwrap().digest();
    for i in 0..n {
        prop_assert!(net.is_member(i), "node {i} did not join");
        prop_assert_eq!(net.node(i).grants().unwrap().digest(), digest);
        prop_assert_eq!(members_of(net.node(i)), all_ids(&net));
        // And every member's signed incarnation, which its beats need (decision 0065).
        for j in (0..n).filter(|&j| j != i) {
            let own = net.node(j).signed_incarnation(&net.id(j));
            prop_assert_eq!(
                net.node(i).signed_incarnation(&net.id(j)),
                own,
                "{}'s signed incarnation on {}",
                j,
                i
            );
        }
    }
    net.advance(u64::try_from(n).unwrap() * HB + HB);
    for j in 0..n {
        for (i, h) in hops(n, &edges, j).into_iter().enumerate() {
            let health = net.node(i).health(&net.id(j));
            if near(h.unwrap()) {
                prop_assert_eq!(health, Some(Health::Up), "{} on {}", j, i);
            } else {
                prop_assert_ne!(health, Some(Health::Down), "{} on {}", j, i);
            }
        }
    }
    Ok(())
}

/// The smallest kind of mesh found that a node could leave without a member's signed
/// incarnation (decision 0065's addendum of 2026-12-07): five nodes, `0-1 0-2 1-3 2-3 2-4`,
/// every one invited by node 0 and joining at once, deliveries always from the same queue.
/// Node 4's one link is to node 2. Before the addendum, nodes 1 and 3 never held 4's signed
/// incarnation, took none of its beats, and saw it `down` for good, three and two hops away.
#[test]
fn five_members_converge() {
    let edges = vec![(0, 1), (0, 2), (1, 3), (2, 3), (2, 4)];
    converges((5, edges, vec![184], vec![0; 16])).unwrap();
}

/// A shape `claims_and_joins_converge` once drew and failed on: nine members, `6` seen `down`
/// on `7`, three hops away, where `up` was due.
#[test]
fn nine_members_converge() {
    let edges = vec![
        (0, 1),
        (0, 2),
        (0, 3),
        (0, 5),
        (1, 3),
        (1, 8),
        (2, 4),
        (2, 7),
        (3, 4),
        (4, 7),
        (5, 6),
        (5, 8),
        (7, 8),
    ];
    let noise = vec![
        3_532_615_715,
        1_353_014_848,
        2_783_526_468,
        507_320_372,
        233_599_401,
        1_274_552_610,
        2_418_441_533,
    ];
    let picks = vec![
        3_077_948_838,
        1_572_923_641,
        2_073_530_538,
        541_465_764,
        1_686_912_376,
        2_344_638_538,
        2_436_325_318,
        1_444_142_319,
        510_716_641,
        4_223_094_406,
        2_853_050_304,
        3_229_061_029,
        2_995_779_751,
        3_238_309_814,
        109_360_263,
        242_804_119,
    ];
    converges((9, edges, noise, picks)).unwrap();
}

proptest! {
    #![proptest_config(config(24))]

    /// After one claim and the joins, with the network connected and quiet, every node is a
    /// member with the same digest, the same members and every member's signed incarnation
    /// (whichever way the joins ran, and wherever a node first heard of another: a node that
    /// learns of more members tells its peers again). No timer is needed for this: with
    /// links that deliver at once, joins and sync finish at the instant of the last command.
    /// A few heartbeats later, every member is `up` on every node near enough ([`near`]), and
    /// not `down` on any.
    #[test]
    fn claims_and_joins_converge(shape in shape()) {
        converges(shape)?;
    }

    /// Nodes that start from different grant sets of one mesh end with the union, whatever
    /// the interleaving of deliveries across links: the same digest, members, stored bytes
    /// and conflicts on every node, for every interleaving.
    #[test]
    fn any_interleaving_gives_the_same_state(
        (n, edges, noise, picks) in shape(),
        other_noise in proptest::collection::vec(any::<u32>(), 1..64),
        uses in proptest::collection::vec((any::<u8>(), 0..3u8, any::<u8>()), 0..12),
    ) {
        let _ = picks;
        // A base mesh of all n nodes, then each node admits outsiders on its own copy, with
        // tokens from a small shared pool: concurrent uses of one token for different nodes.
        let mut base = GrantSet::claim(&key_of(0), [0x5e; 32]);
        for i in 1..n {
            let invite = base.invite(&key_of(0), [u8::try_from(i).unwrap(); 16]).unwrap();
            base.admit(&key_of(0), &invite, key_of(i).node_id()).unwrap();
        }
        let pool: Vec<Invite> =
            (0..3u8).map(|t| base.invite(&key_of(0), [0xa0 + t; 16]).unwrap()).collect();
        let mut sets = vec![base.clone(); n];
        for &(who, token, subject) in &uses {
            let i = usize::from(who) % n;
            let _ = sets[i].admit(&key_of(i), &pool[usize::from(token)], outsider(subject % 8).node_id());
        }
        let mut union = sets[0].clone();
        for set in &sets[1..] {
            union.merge(set).unwrap();
        }
        let disks: Vec<Option<Vec<u8>>> = (0..n)
            .map(|i| Some(stored(entropy(i), 1, Some(&sets[i]), None)))
            .collect();

        let run = |noise: Vec<u32>| {
            let mut net = Net::booted(disks.clone()).with_noise(noise);
            for &(a, b) in &edges {
                net.connect(a, b);
            }
            net.deliver_all();
            (0..n)
                .map(|i| {
                    let node = net.node(i);
                    let set = node.grants().unwrap();
                    (set.digest(), set.resolve(), net.slots[i].disk.last().cloned())
                })
                .collect::<Vec<_>>()
        };
        let first = run(noise);
        let second = run(other_noise);
        prop_assert_eq!(&first, &second);
        for (digest, members, _) in &first {
            prop_assert_eq!(*digest, union.digest());
            prop_assert_eq!(members, &union.resolve());
        }
    }

    /// A silenced node becomes `suspect`, then `down`, on every other node within the stated
    /// bounds, including nodes with no link to it (relays pass its beats on with their age, so
    /// with links that deliver at once it is `suspect` no later than on its neighbours, and
    /// `down` the `down` interval after its last beat reached the node); and `up` again soon
    /// after it returns. A node too far for health to be sure ([`near`]) may have seen it
    /// `suspect` now and then already, but is no later.
    #[test]
    fn silence_is_suspect_then_down_everywhere((n, edges, noise, picks) in shape()) {
        let mut net = mesh(n, &edges, &picks, noise);
        net.advance(u64::try_from(n).unwrap() * HB + HB);
        let victim = picks[0] as usize % n;
        let v = net.id(victim);
        let dist = hops(n, &edges, victim);

        let t = net.now;
        net.isolate(victim);
        net.advance(DOWN + u64::try_from(n).unwrap() * HB);
        for i in (0..n).filter(|&i| i != victim) {
            let h = dist[i].unwrap();
            let suspect = net.health_events(i, v, Health::Suspect, t);
            let down = net.health_events(i, v, Health::Down, t);
            prop_assert_eq!(down.len(), 1, "node {} down events {:?}", i, down);
            prop_assert!(suspect.iter().all(|&at| at <= t + SUSPECT),
                "node {} at {} hops: suspect at {:?} after silence at {}", i, h, suspect, t);
            // `down` is this node's own observation (decision 0065): `down` after its last beat
            // rose here. That beat rose at most a heartbeat before `t`, and reached this node at
            // most `h` heartbeats later.
            prop_assert!(down[0] >= t + DOWN - HB && down[0] <= t + DOWN + h * HB,
                "node {} at {} hops: down at {} after silence at {}", i, h, down[0], t);
            if near(h) {
                prop_assert_eq!(suspect.len(), 1, "node {} suspect events {:?}", i, suspect);
                prop_assert!(suspect[0] >= t + SUSPECT - HB,
                    "node {} at {} hops: suspect at {} after silence at {}", i, h, suspect[0], t);
            }
            prop_assert_eq!(net.node(i).health(&v), Some(Health::Down));
        }

        let r = net.now;
        for &(a, b) in &edges {
            if a == victim || b == victim {
                net.connect(a, b);
            }
        }
        net.deliver_all();
        net.advance(u64::try_from(n).unwrap() * HB);
        for i in (0..n).filter(|&i| i != victim && near(dist[i].unwrap())) {
            let h = dist[i].unwrap();
            let up = net.health_events(i, v, Health::Up, r);
            prop_assert!(!up.is_empty() && up[0] <= r + h * HB,
                "node {} at {} hops: up again at {:?} after return at {}", i, h, up, r);
        }
    }

    /// A member silent since `T` is never `up` on any node from `T + suspect` on, however links
    /// come and go and whoever restarts meanwhile: every reconnection hands over the member's
    /// last beats, but with their age, so none looks newer than it is (links here deliver at once,
    /// so the bound allows no delay at all). It is `down` on every node once that node has had
    /// the `down` interval of its own since its last beat reached it (decision 0065): a node that
    /// restarted, or heard the last beat late, says `suspect` until then.
    #[test]
    fn a_silent_member_is_never_up_after_suspect_whatever_reconnects(
        (n, edges, noise, picks) in shape(),
        churn in proptest::collection::vec((0..4u8, any::<u32>(), any::<u32>(), 0..2_500u64), 1..24),
    ) {
        let mut net = mesh(n, &edges, &picks, noise);
        net.advance(u64::try_from(n).unwrap() * HB + HB);
        let victim = picks[0] as usize % n;
        let v = net.id(victim);
        // Out of step with the heartbeats, so that the last beat is not on the second.
        net.advance(u64::from(picks[1] % 997));
        let t = net.now;
        net.crash(victim);

        let check = |net: &Net| -> Result<(), TestCaseError> {
            for i in (0..n).filter(|&i| i != victim) {
                let Some(health) = net.slots[i].node.as_ref().and_then(|node| node.health(&v)) else {
                    continue;
                };
                if net.now >= t + SUSPECT {
                    prop_assert_ne!(health, Health::Up, "node {} at {} ms, silent since {}", i, net.now, t);
                }

            }
            Ok(())
        };
        for (what, a, b, wait) in churn {
            let (a, b) = (a as usize % n, b as usize % n);
            if a != victim && b != victim {
                match what {
                    0 => net.cut(a, b),
                    1 | 2 => net.connect(a, b),
                    _ => {
                        net.crash(a);
                        net.restart(a, None);
                        for &(x, y) in &edges {
                            if (x == a || y == a) && x != victim && y != victim {
                                net.connect(x, y);
                            }
                        }
                    }
                }
                net.deliver_all();
            }
            check(&net)?;
            net.advance(wait);
            check(&net)?;
        }
        // `down` everywhere once every node has had the `down` interval of its own since the
        // last beat of it that could still reach it (decision 0065).
        net.advance(DOWN + u64::try_from(n).unwrap() * HB);
        check(&net)?;
        for i in (0..n).filter(|&i| i != victim) {
            if let Some(health) = net.slots[i].node.as_ref().and_then(|node| node.health(&v)) {
                prop_assert_eq!(health, Health::Down, "node {} at the end", i);
            }
            let late = net.health_events(i, v, Health::Up, t + SUSPECT);
            prop_assert!(late.is_empty(), "node {} saw the silent node up at {:?}, silent since {}", i, late, t);
        }
    }

    /// A node restarted from its stored state is a member again at once, without an invite,
    /// and is `up` on every node near enough ([`near`]) within the same bound as a fresh beat:
    /// its old counter, far ahead of its new one, does not hide it. This holds even if the
    /// stored state is from before its last boot, so that it reuses an incarnation.
    #[test]
    fn a_restarted_node_rejoins_and_is_not_its_old_self(
        (n, edges, noise, picks) in shape(),
        lost_write in any::<bool>(),
    ) {
        let mut net = mesh(n, &edges, &picks, noise);
        let victim = picks[0] as usize % n;
        let v = net.id(victim);
        let dist = hops(n, &edges, victim);
        let digest = net.node(0).grants().unwrap().digest();

        // One restart first, so that there is an older blob to lose a write to.
        net.crash(victim);
        net.restart(victim, None);
        for &(a, b) in &edges {
            net.connect(a, b);
        }
        net.deliver_all();
        // Long enough that the counter is far ahead of any new one.
        net.advance(60 * HB);

        let older = net.slots[victim]
            .disk
            .iter()
            .rev()
            .nth(1)
            .cloned()
            .filter(|_| lost_write);
        net.crash(victim);
        net.restart(victim, older);
        prop_assert_eq!(net.node(victim).grants().unwrap().digest(), digest);
        let r = net.now;
        for &(a, b) in &edges {
            if a == victim || b == victim {
                net.connect(a, b);
            }
        }
        net.deliver_all();
        net.advance(u64::try_from(n).unwrap() * HB + HB);
        for i in (0..n).filter(|&i| i != victim) {
            let h = dist[i].unwrap();
            if !near(h) {
                // Too far for health to be sure, but its new beats arrive: never `down`.
                prop_assert_ne!(net.node(i).health(&v), Some(Health::Down));
                continue;
            }
            prop_assert_eq!(net.node(i).health(&v), Some(Health::Up));
            // Up within the bound: either it never stopped being up, or it came back in time.
            let late = net.health_events(i, v, Health::Suspect, r + h * HB + 1);
            prop_assert!(late.is_empty(), "node {} suspected the restarted node at {:?}", i, late);
            if h == 1 {
                // A neighbour never even suspects it.
                prop_assert!(net.health_events(i, v, Health::Suspect, r).is_empty());
            }
        }
    }

    /// An unclaimed node sends its invite only to peers that have proven membership of the
    /// invite's mesh, whatever outside peers tell it: the mesh's own grants replayed by a
    /// non-member, the grants of another mesh it is a member of, or garbage.
    #[test]
    fn an_invite_goes_only_to_proven_members(
        script in proptest::collection::vec((0..8u8, any::<u8>()), 0..24),
        link_member_at in proptest::option::of(0..24usize),
    ) {
        // Nodes 0 and 1 are members of M; node 2 joins; node 3 founds M2.
        let mut net = Net::new(4);
        net.connect(0, 1);
        net.claim(0);
        let first = net.invite(0, [0x10; 16]);
        net.join(1, first);
        net.deliver_all();
        net.claim(3);
        let m_grants = net.node(0).grants().unwrap().clone();
        let m2_grants = net.node(3).grants().unwrap().clone();
        let invite = net.invite(1, [0x11; 16]);
        net.join(2, invite.clone());
        let truth: BTreeSet<NodeId> = [net.id(0), net.id(1)].into();
        // Outside peers: one replays M's grants, one is node 3's key acting for M2.
        let liar = outsider(1).node_id();
        let stranger = net.id(3);
        net.attach(2, liar);
        net.attach(2, stranger);

        let m = *m_grants.mesh().as_bytes();
        let m2 = *m2_grants.mesh().as_bytes();
        let all_m = grant_bytes(&m_grants);
        let all_m2 = grant_bytes(&m2_grants);
        for (step, &(what, arg)) in script.iter().enumerate() {
            if link_member_at == Some(step) {
                net.connect(2, 0);
                net.deliver_all();
            }
            let (peer, bytes) = match what {
                0 => (liar, hello(Some(m), Some(*m_grants.digest().as_bytes()))),
                1 => (liar, grants(&all_m.iter().map(Vec::as_slice).collect::<Vec<_>>())),
                2 => (stranger, hello(Some(m2), Some(*m2_grants.digest().as_bytes()))),
                3 => (stranger, grants(&all_m2.iter().map(Vec::as_slice).collect::<Vec<_>>())),
                4 => (stranger, hello(Some(m), Some([arg; 32]))),
                5 => (liar, digest([arg; 32])),
                6 => (liar, refused(1 + arg % 5)),
                _ => (liar, vec![arg; usize::from(arg % 40)]),
            };
            net.inject(2, peer, bytes);
            net.deliver_all();
        }
        for (_, peer, bytes) in net.sent(2) {
            if kind(&bytes) == JOIN {
                prop_assert!(truth.contains(&peer), "the invite went to {peer}");
            }
        }
        for (_, _, peer, bytes) in &net.outside {
            prop_assert!(kind(bytes) != JOIN, "the invite went to outside peer {peer}");
        }
        if link_member_at.is_some_and(|s| s < script.len()) {
            prop_assert!(net.is_member(2));
        }
    }

    /// A non-member's messages never change a member's grant set, health or stored state,
    /// except through a valid join, which adds exactly one `Add`: for the link's own node.
    #[test]
    fn a_non_member_changes_nothing_but_by_a_valid_join(
        script in proptest::collection::vec((0..12u8, any::<u8>()), 0..24),
    ) {
        let mut net = mesh(2, &[(0, 1)], &[], Vec::new());
        net.advance(2 * HB);
        let x = outsider(1);
        let xid = x.node_id();
        let before = net.node(0).grants().unwrap().clone();
        let m = *before.mesh().as_bytes();
        let fresh = net.invite(0, [0x22; 16]);
        let used = net.invite(0, [0x23; 16]);
        // Spend `used` on someone else.
        net.attach(0, outsider(2).node_id());
        net.inject(0, outsider(2).node_id(), hello(Some(m), None));
        net.inject(0, outsider(2).node_id(), join(used.as_bytes()));
        let before = net.node(0).grants().unwrap().clone();
        let elsewhere = GrantSet::claim(&x, [1; 32]);
        let foreign = elsewhere.invite(&x, [3; 16]).unwrap();
        let disk_before = net.slots[0].disk.len();
        let health_before = net.node(0).health(&net.id(1));
        let log_before = net.log.len();
        let other_member = net.id(1);

        net.attach(0, xid);
        let mut valid_join = false;
        let mut said_hello = false;
        // A member closes the link to a peer that names another mesh; nothing after counts.
        let mut closed = false;
        for &(what, arg) in &script {
            let bytes = match what {
                0 => { said_hello = true; hello(Some(m), Some([arg; 32])) }
                1 => { said_hello = false; hello(None, None) }
                2 => { closed = true; hello(Some(*elsewhere.mesh().as_bytes()), None) }
                3 => { valid_join |= said_hello && !closed; join(fresh.as_bytes()) }
                4 => join(used.as_bytes()),
                5 => join(foreign.as_bytes()),
                6 => grants(&grant_bytes(&elsewhere).iter().map(Vec::as_slice).collect::<Vec<_>>()),
                7 => grants(&grant_bytes(&before).iter().map(Vec::as_slice).collect::<Vec<_>>()),
                // Beats claiming the other member, and this member itself, far ahead.
                8 => heartbeat([arg; 32], &{
                    let mut b = vec![
                        (*net.id(0).as_bytes(), 1_000, 1_000, 0),
                        (*other_member.as_bytes(), 1_000, 1_000, 0),
                    ];
                    b.sort();
                    b
                }),
                9 => ids(&[]),
                10 => digest([arg; 32]),
                _ => vec![arg; usize::from(arg % 50)],
            };
            net.inject(0, xid, bytes);
            net.deliver_all();
        }
        let after = net.node(0).grants().unwrap();
        let gained: Vec<_> = after.iter().filter(|g| !before.contains(&g.id())).collect();
        if valid_join {
            prop_assert_eq!(gained.len(), 1);
            let admits_x = matches!(gained[0].kind(),
                bramble_membership::GrantKind::Add { subject, .. } if *subject == xid);
            prop_assert!(admits_x, "the new grant does not admit the joining peer");
        } else {
            // Still a non-member: nothing it said had any lasting effect.
            prop_assert!(gained.is_empty());
            prop_assert_eq!(net.slots[0].disk.len(), disk_before, "stored state changed");
            prop_assert_eq!(net.node(0).health(&net.id(1)), health_before);
            for record in &net.log[log_before..] {
                if record.node == 0 {
                    let health = matches!(&record.output, Output::Event(Event::Health { .. }));
                    prop_assert!(!health, "a non-member changed health");
                }
            }
        }
    }

    /// Arbitrary bytes as a message never panic and never change anything: no output, and
    /// the node behaves afterwards exactly as one that never saw them. The same for valid
    /// messages made invalid: truncated, extended, or with a wrong version or kind.
    #[test]
    fn bad_bytes_change_nothing(
        garbage in proptest::collection::vec(any::<u8>(), 0..300),
        cut in any::<usize>(),
        extra in any::<u8>(),
        bad in 10..=255u8,
        from_member in any::<bool>(),
    ) {
        let mut net = mesh(3, &[(0, 1), (1, 2)], &[], Vec::new());
        net.advance(2 * HB);
        let peer = if from_member { net.id(0) } else { outsider(3).node_id() };
        if !from_member {
            net.attach(1, peer);
        }
        // Real messages node 1 received, made invalid.
        let real: Vec<Vec<u8>> = net.sent(0).into_iter().map(|(_, _, b)| b).collect();
        let mut bad_inputs = vec![garbage];
        for bytes in real.iter().take(8) {
            bad_inputs.push(bytes[..cut % bytes.len()].to_vec());
            let mut longer = bytes.clone();
            longer.push(extra);
            bad_inputs.push(longer);
            let mut version = bytes.clone();
            version[0] = version[0].wrapping_add(1 + extra % 255);
            bad_inputs.push(version);
            let mut kind = bytes.clone();
            kind[1] = bad;
            bad_inputs.push(kind);
        }
        for bytes in bad_inputs {
            let clean = net.node(1).clone();
            let mut dirty = clean.clone();
            let now = Time::from_millis(net.now);
            let outputs = dirty.handle(now, Input::Message { peer, bytes: bytes.clone() });
            prop_assert!(outputs.is_empty(), "{:?} gave {:?}", bytes, outputs);
            let mut clean = clean;
            let later = Time::from_millis(net.now + 3 * HB);
            prop_assert_eq!(dirty.handle(later, Input::Tick), clean.handle(later, Input::Tick));
            prop_assert_eq!(dirty.next_deadline(), clean.next_deadline());
        }
    }

    /// The same inputs give identical outputs, byte for byte.
    #[test]
    fn the_same_inputs_give_the_same_outputs((n, edges, noise, picks) in shape()) {
        let run = || {
            let mut net = mesh(n, &edges, &picks, noise.clone());
            net.advance(3 * HB);
            net.isolate(0);
            net.advance(DOWN);
            net.log
        };
        prop_assert_eq!(run(), run());
    }

    /// Idle traffic is bounded: once a mesh is quiet, a member sends only heartbeats, one per
    /// member peer per interval, each at most `36 + 52·n` bytes.
    #[test]
    fn idle_traffic_is_bounded((n, edges, noise, picks) in shape()) {
        let mut net = mesh(n, &edges, &picks, noise);
        net.advance(u64::try_from(n).unwrap() * HB + HB);
        let start = net.log.len();
        let window = 10 * HB;
        net.advance(window);
        let n64 = u64::try_from(n).unwrap();
        for i in 0..n {
            let peers = u64::try_from(net.neighbours(i).len()).unwrap();
            let sent: Vec<&Vec<u8>> = net.log[start..]
                .iter()
                .filter(|r| r.node == i)
                .filter_map(|r| match &r.output {
                    Output::Send { bytes, .. } => Some(bytes),
                    _ => None,
                })
                .collect();
            for bytes in &sent {
                prop_assert_eq!(kind(bytes), HEARTBEAT);
                prop_assert!(u64::try_from(bytes.len()).unwrap() <= 36 + 52 * n64);
            }
            let count = u64::try_from(sent.len()).unwrap();
            prop_assert!(count <= peers * (window / HB + 1),
                "node {} sent {} messages to {} peers in {} ms", i, count, peers, window);
        }
    }
}

/// The generator reaches the cases the laws are about: every size, and topologies in which
/// some node is three hops or more from node 0 (so health and joins must go through
/// intermediaries). Proptest draws differently at 32 and 64 bits, so this is checked on
/// counts that hold for both. The refused-and-retried join has its own example.
#[test]
fn generators_reach_the_interesting_cases() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;

    let mut runner = TestRunner::deterministic();
    let mut sizes = BTreeSet::new();
    let mut deep = 0;
    for _ in 0..60 {
        let (n, edges, _, _) = shape().new_tree(&mut runner).unwrap().current();
        sizes.insert(n);
        if hops(n, &edges, 0).iter().any(|h| h.unwrap() >= 3) {
            deep += 1;
        }
    }
    assert_eq!(sizes.len(), SIZES.len());
    assert!(deep > 5, "only {deep} topologies had a node 3 hops away");
}

/// The times at which node `i` reported `node` with `health`, in the log from `mark` on.
fn health_after(net: &Net, mark: usize, i: usize, node: NodeId, health: Health) -> Vec<u64> {
    net.log[mark..]
        .iter()
        .filter(|r| r.node == i)
        .filter_map(|r| match &r.output {
            Output::Event(Event::Health { node: n, health: h }) if *n == node && *h == health => {
                Some(r.at)
            }
            _ => None,
        })
        .collect()
}

/// The words of leaving node `i` sent.
fn leavings(net: &Net, i: usize) -> Vec<(u64, NodeId, Vec<u8>)> {
    net.sent(i)
        .into_iter()
        .filter(|(_, _, b)| kind(b) == LEAVING)
        .collect()
}

proptest! {
    #![proptest_config(config(24))]

    /// A member that says it is leaving is `down` on every other member at once, however far,
    /// with one `down` event each: every member passes the word on to its other member peers,
    /// once, so it crosses each link at most once each way. It stays `down` while it is silent.
    #[test]
    fn a_word_of_leaving_reaches_every_member_at_once((n, edges, noise, picks) in shape()) {
        let mut net = mesh(n, &edges, &picks, noise);
        net.advance(u64::try_from(n).unwrap() * HB + HB);
        let leaver = picks[0] as usize % n;
        let v = net.id(leaver);
        let t = net.now;
        let mark = net.log.len();
        let reply = net.command(leaver, Command::Leave);
        prop_assert_eq!(reply, Reply::Leaving);
        net.deliver_all();
        net.isolate(leaver);
        for i in (0..n).filter(|&i| i != leaver) {
            prop_assert_eq!(net.node(i).health(&v), Some(Health::Down), "node {}", i);
            prop_assert_eq!(health_after(&net, mark, i, v, Health::Down), vec![t], "node {}", i);
            let relayed = leavings(&net, i);
            prop_assert!(relayed.len() <= net.neighbours(i).len(),
                "node {} sent the word {} times to {} neighbours", i, relayed.len(),
                net.neighbours(i).len());
            let to: BTreeSet<NodeId> = relayed.iter().map(|(_, p, _)| *p).collect();
            prop_assert_eq!(to.len(), relayed.len(), "node {} sent it twice on a link", i);
        }
        let total: usize = (0..n).map(|i| leavings(&net, i).len()).sum();
        prop_assert!(total <= 2 * edges.len(), "{} words on {} links", total, edges.len());
        net.advance(DOWN + u64::try_from(n).unwrap() * HB);
        for i in (0..n).filter(|&i| i != leaver) {
            prop_assert_eq!(net.node(i).health(&v), Some(Health::Down));
            prop_assert_eq!(health_after(&net, mark, i, v, Health::Down), vec![t], "node {}", i);
            prop_assert!(health_after(&net, mark, i, v, Health::Up).is_empty());
            prop_assert!(health_after(&net, mark, i, v, Health::Suspect).is_empty());
        }
    }

    /// A group that leaves together (a place whose boxes all go) is `down` at once on every
    /// member that stays, even one whose only path to some of them runs through others that
    /// leave: a node that is leaving passes the words of others on. It reports none of them
    /// itself while it is leaving, so its store takes no copy for them.
    #[test]
    fn a_group_that_leaves_together_is_down_everywhere_at_once(
        (n, edges, noise, picks) in shape(),
        group in proptest::collection::vec(any::<bool>(), 9),
    ) {
        let mut net = mesh(n, &edges, &picks, noise);
        net.advance(u64::try_from(n).unwrap() * HB + HB);
        let mut leavers: Vec<usize> = (0..n).filter(|&i| group[i]).collect();
        if leavers.len() == n {
            leavers.pop();
        }
        let t = net.now;
        let mark = net.log.len();
        for &l in &leavers {
            prop_assert_eq!(net.command(l, Command::Leave), Reply::Leaving);
        }
        net.deliver_all();
        for &l in &leavers {
            net.isolate(l);
        }
        for i in 0..n {
            for &l in &leavers {
                if i == l {
                    continue;
                }
                let v = net.id(l);
                let down = health_after(&net, mark, i, v, Health::Down);
                if leavers.contains(&i) {
                    prop_assert!(down.is_empty(), "leaving node {} reported {} down", i, l);
                } else {
                    prop_assert_eq!(net.node(i).health(&v), Some(Health::Down), "node {} of {}", i, l);
                    prop_assert_eq!(down, vec![t], "node {} of {}", i, l);
                }
            }
        }
    }

    /// A member that was cut off when another left sees it `down` as soon as it links again to
    /// one that heard the word: every new link to a member hears the words of the members that
    /// left and are `down` since, so a place that comes after another left does not wait for
    /// their beats to age.
    #[test]
    fn a_member_away_when_another_left_hears_it_on_its_first_link(
        (n, edges, noise, picks) in shape(),
    ) {
        prop_assume!(n >= 3);
        let mut net = mesh(n, &edges, &picks, noise);
        net.advance(u64::try_from(n).unwrap() * HB + HB);
        let leaver = picks[0] as usize % n;
        let away = (leaver + 1 + picks[1] as usize % (n - 1)) % n;
        let v = net.id(leaver);
        net.isolate(away);
        net.command(leaver, Command::Leave);
        net.deliver_all();
        net.isolate(leaver);
        // Back within the suspect interval: its beats alone would not make it `down` yet.
        net.advance(SUSPECT - HB);
        let back = net.now;
        let mark = net.log.len();
        // Those that heard the word (the leaver may have had no link but to `away`).
        let knew: Vec<usize> = (0..n)
            .filter(|&j| j != away && j != leaver)
            .filter(|&j| net.node(j).health(&v) == Some(Health::Down))
            .collect();
        for &(a, b) in &edges {
            if (a == away || b == away) && a != leaver && b != leaver {
                net.connect(a, b);
            }
        }
        net.deliver_all();
        if net.neighbours(away).iter().any(|j| knew.contains(j)) {
            prop_assert_eq!(net.node(away).health(&v), Some(Health::Down));
            prop_assert_eq!(health_after(&net, mark, away, v, Health::Down), vec![back]);
        }
    }

    /// A member that said it was leaving and goes on running (a page restored from the
    /// browser's cache) is silent for the `down` interval, as if it had vanished, and `down`
    /// everywhere meanwhile; then it beats with its next incarnation and is `up` again on every
    /// member near enough ([`near`]) as soon as a fresh beat would make it so. The old word,
    /// replayed by anyone, then changes nothing.
    #[test]
    fn a_member_that_said_it_leaves_and_goes_on_is_up_again((n, edges, noise, picks) in shape()) {
        let mut net = mesh(n, &edges, &picks, noise);
        net.advance(u64::try_from(n).unwrap() * HB + HB);
        let leaver = picks[0] as usize % n;
        let v = net.id(leaver);
        let dist = hops(n, &edges, leaver);
        let t = net.now;
        let mark = net.log.len();
        net.command(leaver, Command::Leave);
        net.deliver_all();
        let word = leavings(&net, leaver)[0].2.clone();
        net.advance(DOWN + u64::try_from(n).unwrap() * HB + HB);
        for i in (0..n).filter(|&i| i != leaver) {
            let h = dist[i].unwrap();
            let up = health_after(&net, mark, i, v, Health::Up);
            prop_assert!(up.iter().all(|&at| at >= t + DOWN),
                "node {} saw the leaver up at {:?}, before {}", i, up, t + DOWN);
            if near(h) {
                prop_assert!(!up.is_empty() && up[0] <= t + DOWN + h * HB,
                    "node {} at {} hops: up again at {:?} after a word at {}", i, h, up, t);
            }
        }
        for i in (0..n).filter(|&i| i != leaver) {
            for peer in net.neighbours(i) {
                let from = net.id(peer);
                let outputs = net.inject(i, from, word.clone());
                prop_assert!(outputs.is_empty(), "node {} took the old word again: {:?}", i, outputs);
            }
        }
    }

    /// A word of leaving that its member did not sign for this mesh and this incarnation
    /// changes nothing and goes nowhere: signed by another key, damaged, for another mesh, for
    /// an incarnation older than the beat held, about a node that is not a member, or from a
    /// peer that is not one.
    #[test]
    fn a_word_of_leaving_it_did_not_sign_changes_nothing(
        flip in 0..64usize,
        bit in 0..8u8,
        from_member in any::<bool>(),
    ) {
        let mut net = mesh(3, &[(0, 1), (1, 2)], &[], Vec::new());
        net.advance(2 * HB);
        let mesh_id = *net.node(0).grants().unwrap().mesh().as_bytes();
        let v = key_of(2);
        let mut words = Vec::new();
        // Another key's signature over what node 2 would sign.
        let mut other = leaving(&v, mesh_id, 1);
        other[42..].copy_from_slice(&leaving(&outsider(3), mesh_id, 1)[42..]);
        words.push(other);
        // Node 2's own word, damaged.
        let mut damaged = leaving(&v, mesh_id, 1);
        damaged[42 + flip] ^= 1 << bit;
        words.push(damaged);
        // Node 2's word for another mesh.
        words.push(leaving(&v, [0x77; 32], 1));
        // Node 2's word for an incarnation before the one it beats with.
        words.push(leaving(&v, mesh_id, 0));
        // An outsider's own word.
        words.push(leaving(&outsider(3), mesh_id, 1));
        let peer = if from_member { net.id(0) } else { outsider(4).node_id() };
        if !from_member {
            net.attach(1, peer);
            net.deliver_all();
            // From a peer that is not a member, even node 2's true word changes nothing.
            words.push(leaving(&v, mesh_id, 1));
        }
        for bytes in words {
            let clean = net.node(1).clone();
            let mut dirty = clean.clone();
            let now = Time::from_millis(net.now);
            let outputs = dirty.handle(now, Input::Message { peer, bytes: bytes.clone() });
            prop_assert!(outputs.is_empty(), "{:?} gave {:?}", bytes, outputs);
            prop_assert_eq!(dirty.health(&v.node_id()), Some(Health::Up));
            let mut clean = clean;
            let later = Time::from_millis(net.now + 3 * HB);
            prop_assert_eq!(dirty.handle(later, Input::Tick), clean.handle(later, Input::Tick));
        }
    }
}

/// What joins send: a measure, not a check (decision 0065's addendum of 2026-12-07). Over 300
/// drawn shapes of nine nodes, and a star, a line and a ring of nine: the messages and bytes sent
/// while all join at once (until nothing is in flight), and while the last joins a settled mesh
/// of the other eight; of each, the signed incarnations among them.
/// `cargo test --release -p bramble-gossip --test laws -- --ignored --nocapture measure`
#[test]
#[ignore = "a measure, not a check"]
fn measure_what_joins_send() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;

    /// Messages, bytes, signed incarnations and their bytes sent from `from` on.
    fn sum(net: &Net, from: usize) -> [u64; 4] {
        let mut out = [0u64; 4];
        for r in &net.log[from..] {
            if let Output::Send { bytes, .. } = &r.output {
                let len = u64::try_from(bytes.len()).unwrap();
                out[0] += 1;
                out[1] += len;
                if kind(bytes) == INCARNATION {
                    out[2] += 1;
                    out[3] += len;
                }
            }
        }
        out
    }
    /// All join at once; then, apart, the last joins a settled mesh of the others.
    fn both((n, edges, noise, picks): Shape) -> [[u64; 4]; 2] {
        let all = sum(&mesh(n, &edges, &picks, noise.clone()), 0);
        let mut net = Net::new(n).with_noise(noise);
        for &(a, b) in &edges {
            net.connect(a, b);
        }
        net.claim(0);
        for i in 1..n - 1 {
            let invite = net.invite(0, [u8::try_from(i).unwrap(); 16]);
            net.join(i, invite);
        }
        net.deliver_all();
        net.advance(5 * HB);
        let mark = net.log.len();
        let members = net.members();
        let pick = picks[1] as usize % members.len();
        let invite = net.invite(members[pick], [0xee; 16]);
        net.join(n - 1, invite);
        net.deliver_all();
        [all, sum(&net, mark)]
    }
    fn print(name: &str, rows: &[[[u64; 4]; 2]]) {
        for (k, when) in ["all at once", "one late"].iter().enumerate() {
            let col = |c: usize| {
                let v: Vec<u64> = rows.iter().map(|r| r[k][c]).collect();
                let mean = v.iter().sum::<u64>() / u64::try_from(v.len()).unwrap();
                format!("{mean} (max {})", v.iter().max().unwrap())
            };
            println!(
                "{name}, {when}: messages {} bytes {} | signed incarnations {} bytes {}",
                col(0),
                col(1),
                col(2),
                col(3)
            );
        }
    }

    let mut runner = TestRunner::deterministic();
    let mut drawn = Vec::new();
    while drawn.len() < 300 {
        let shape = shape().new_tree(&mut runner).unwrap().current();
        if shape.0 == 9 {
            drawn.push(both(shape));
        }
    }
    print("300 drawn shapes of nine", &drawn);
    let noise: Vec<u32> = (0..32u32)
        .map(|i| i.wrapping_mul(2_654_435_761) >> 7)
        .collect();
    let picks: Vec<u32> = (0..16).map(|i| i * 7 + 3).collect();
    let star: Vec<(usize, usize)> = (1..9).map(|i| (0, i)).collect();
    let line: Vec<(usize, usize)> = (1..9).map(|i| (i - 1, i)).collect();
    let mut ring = line.clone();
    ring.push((0, 8));
    for (name, edges) in [("a star", star), ("a line", line), ("a ring", ring)] {
        print(name, &[both((9, edges, noise.clone(), picks.clone()))]);
    }
}
