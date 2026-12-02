//! Readable examples of the gossip rules, one story each.

mod common;

use bramble_gossip::{
    Command, Config, Error, Event, Health, Input, Node, Output, Refusal, Reply, Time,
};
use bramble_membership::GrantSet;
use common::*;

#[test]
fn commands_are_refused_in_the_wrong_state() {
    let mut net = Net::new(2);
    assert_eq!(
        net.command(0, Command::Invite { token: [1; 16] }),
        Reply::Refused(Error::Unclaimed)
    );
    net.claim(0);
    assert_eq!(
        net.command(0, Command::Claim { nonce: [2; 32] }),
        Reply::Refused(Error::Claimed)
    );
    let invite = net.invite(0, [1; 16]);
    assert_eq!(
        net.command(0, Command::Join { invite }),
        Reply::Refused(Error::Claimed)
    );
}

#[test]
fn boot_checks_its_inputs() {
    let now = Time::from_millis(0);
    let bad = Config {
        heartbeat: 5_000,
        suspect: 5_000,
        down: 15_000,
    };
    assert_eq!(
        Node::boot(bad, None, [1; 32], now).err(),
        Some(Error::Config)
    );

    let (node, outputs) = Node::boot(Config::default(), None, [1; 32], now).unwrap();
    let [Output::Persist(blob)] = &outputs[..] else {
        panic!("{outputs:?}")
    };
    // The persisted state holds the secret key, and its debug form does not show it.
    assert_eq!(blob, &stored([1; 32], 1, None, None));
    assert!(!format!("{outputs:?}").contains("1, 1, 1"));
    assert!(!format!("{node:?}").contains("0101010101010101"));

    for cut in 0..blob.len() {
        assert_eq!(
            Node::boot(Config::default(), Some(&blob[..cut]), [1; 32], now).err(),
            Some(Error::Stored)
        );
    }
    let mut longer = blob.clone();
    longer.push(0);
    assert_eq!(
        Node::boot(Config::default(), Some(&longer), [1; 32], now).err(),
        Some(Error::Stored)
    );
    // A grant set the key is not a member of is not state this crate writes.
    let elsewhere = GrantSet::claim(&outsider(1), [1; 32]);
    let foreign = stored([1; 32], 1, Some(&elsewhere), None);
    assert_eq!(
        Node::boot(Config::default(), Some(&foreign), [1; 32], now).err(),
        Some(Error::Stored)
    );
    // Booting from stored state raises the incarnation and ignores the entropy.
    let (again, outputs) = Node::boot(Config::default(), Some(blob), [9; 32], now).unwrap();
    assert_eq!(again.node_id(), node.node_id());
    assert_eq!(outputs, [Output::Persist(stored([1; 32], 2, None, None))]);
}

/// A joiner restarted before it reaches any member keeps its invite and joins later.
#[test]
fn a_pending_invite_survives_a_restart() {
    let mut net = Net::new(2);
    net.claim(0);
    let invite = net.invite(0, [1; 16]);
    net.join(1, invite.clone());
    assert_eq!(
        net.slots[1].disk.last().unwrap(),
        &stored(entropy(1), 1, None, Some(&invite))
    );
    net.crash(1);
    net.restart(1, None);
    net.connect(0, 1);
    net.deliver_all();
    assert!(net.is_member(1));
    assert!(
        net.events(1)
            .iter()
            .any(|(_, e)| matches!(e, Event::Joined(m) if *m == invite.mesh()))
    );
    // Its stored state now holds the grant set and no invite.
    let set = net.node(1).grants().unwrap().clone();
    assert_eq!(
        net.slots[1].disk.last().unwrap(),
        &stored(entropy(1), 2, Some(&set), None)
    );
}

/// A member that does not yet know the invite's issuer refuses; the joiner keeps the invite
/// and is admitted once that member has learned more.
#[test]
fn an_unknown_inviter_is_a_retry_not_a_failure() {
    let mut net = Net::new(4);
    net.connect(0, 1);
    net.claim(0);
    let invite = net.invite(0, [1; 16]);
    net.join(1, invite);
    net.deliver_all();
    net.cut(0, 1);
    // Node 2 joins through node 0; node 1 does not hear of it.
    net.connect(0, 2);
    let invite = net.invite(0, [2; 16]);
    net.join(2, invite);
    net.deliver_all();
    // Node 2 invites node 3, which reaches only node 1.
    let invite = net.invite(2, [3; 16]);
    net.join(3, invite);
    net.connect(1, 3);
    net.deliver_all();
    assert!(!net.is_member(3));
    assert!(net.events(3).iter().any(|(_, e)| matches!(
        e,
        Event::JoinRefused { peer, reason: Refusal::InviterUnknown } if *peer == net.id(1)
    )));

    net.connect(0, 1);
    net.deliver_all();
    assert!(net.is_member(3));
    let digest = net.node(0).grants().unwrap().digest();
    for i in 0..4 {
        assert_eq!(net.node(i).grants().unwrap().digest(), digest);
        assert_eq!(net.node(i).grants().unwrap().resolve().len(), 4);
    }
}

/// One invite presented on both sides of a partition admits both nodes. Every node reports
/// the conflict, and every node keeps both.
#[test]
fn one_invite_used_twice_across_a_partition() {
    let mut net = Net::new(4);
    net.connect(0, 1);
    net.claim(0);
    let invite = net.invite(0, [1; 16]);
    net.join(1, invite);
    net.deliver_all();
    net.cut(0, 1);

    let shared = net.invite(0, [2; 16]);
    net.join(2, shared.clone());
    net.join(3, shared);
    net.connect(0, 2);
    net.connect(1, 3);
    net.deliver_all();
    assert!(net.is_member(2) && net.is_member(3));

    net.connect(0, 1);
    net.deliver_all();
    for i in 0..4 {
        let members = net.node(i).grants().unwrap().resolve();
        assert_eq!(members.len(), 4);
        let conflicts: Vec<_> = net
            .events(i)
            .into_iter()
            .filter_map(|(_, e)| match e {
                Event::TokenConflict(c) => Some(c),
                _ => None,
            })
            .collect();
        assert_eq!(conflicts.len(), 1, "node {i}: {conflicts:?}");
        assert_eq!(conflicts[0].token(), [2; 16]);
        assert_eq!(members.conflicts(), &conflicts[..]);
    }
}

/// A member closes a link to a node of another mesh, and gives it nothing.
#[test]
fn another_mesh_is_closed() {
    let mut net = Net::new(2);
    net.claim(0);
    net.claim(1);
    let before = net.node(0).grants().unwrap().digest();
    net.connect(0, 1);
    net.deliver_all();
    assert!(net.neighbours(0).is_empty());
    assert_eq!(net.node(0).grants().unwrap().digest(), before);
}

/// An unclaimed node without an invite only says hello.
#[test]
fn an_unclaimed_node_only_says_hello() {
    let mut net = Net::new(2);
    net.claim(0);
    net.connect(0, 1);
    net.deliver_all();
    assert_eq!(net.node(1).next_deadline(), None);
    let sent: Vec<_> = net.sent(1).into_iter().map(|(_, _, b)| b).collect();
    assert_eq!(sent, [hello(None, None)]);
    assert!(!net.is_member(1));
}

/// Messages that are well-formed except for one canonical-form rule are dropped.
#[test]
fn non_canonical_messages_are_dropped() {
    let mut net = Net::new(2);
    net.connect(0, 1);
    net.claim(0);
    let invite = net.invite(0, [1; 16]);
    net.join(1, invite);
    net.deliver_all();
    let peer = net.id(1);
    let set = net.node(0).grants().unwrap().clone();
    let mut asc: Vec<[u8; 32]> = set.iter().map(|g| *g.id().as_bytes()).collect();
    asc.sort();

    // The control: a canonical ids gets its grants reply.
    let reply = net.inject(0, peer, ids(&asc));
    assert!(matches!(&reply[..], [Output::Send { bytes, .. }] if kind(bytes) == GRANTS));

    let mut desc = asc.clone();
    desc.reverse();
    let mut duplicate = asc.clone();
    duplicate.push(*asc.last().unwrap());
    let mesh = *set.mesh().as_bytes();
    let mut flag_two = hello(Some(mesh), None);
    flag_two[2] = 2;
    for bytes in [
        ids(&desc),
        ids(&duplicate),
        hello(None, Some([1; 32])),
        flag_two,
        heartbeat([0; 32], &[([0; 32], 0, 0, 0)]),
        refused(0),
        refused(6),
        join(&[0; 145]),
    ] {
        assert!(net.inject(0, peer, bytes.clone()).is_empty(), "{bytes:?}");
    }
}

/// Health never touches membership: a member that is down is still a member.
#[test]
fn health_never_changes_membership() {
    let mut net = mesh(3, &[(0, 1), (1, 2)], &[], Vec::new());
    let members = net.node(0).grants().unwrap().resolve();
    net.isolate(2);
    net.advance(DOWN + 3 * HB);
    assert_eq!(
        net.node(0).health(&net.id(2)),
        Some(bramble_gossip::Health::Down)
    );
    assert_eq!(net.node(0).grants().unwrap().resolve(), members);
    // A time earlier than one already seen counts as the latest.
    let mut node = net.node(0).clone();
    let late = node.handle(Time::from_millis(0), Input::Tick);
    assert!(late.is_empty(), "{late:?}");
}

/// A relayed beat counts from when it rose, not from when it arrived: an old beat does not make
/// its member up, the same beat told younger changes nothing, told older moves its moment back,
/// and an age too old to tell is ignored.
#[test]
fn a_beat_counts_from_when_it_rose() {
    let mut net = mesh(3, &[(0, 1), (1, 2)], &[], Vec::new());
    net.advance(3 * HB);
    let gone = net.id(2);
    net.isolate(2);
    net.advance(DOWN + HB);
    assert_eq!(net.node(0).health(&gone), Some(Health::Down));

    let relay = net.id(1);
    let digest = *net.node(0).grants().unwrap().digest().as_bytes();
    let beat = |counter: u64, age: u32| heartbeat(digest, &[(*gone.as_bytes(), 9, counter, age)]);
    // A later beat than node 0 holds, but it rose 6 s ago: suspect, not up.
    net.inject(0, relay, beat(1, 6_000));
    assert_eq!(net.node(0).health(&gone), Some(Health::Suspect));
    // The same beat said to be younger changes nothing (an echo cannot freshen it) ...
    net.inject(0, relay, beat(1, 1_000));
    assert_eq!(net.node(0).health(&gone), Some(Health::Suspect));
    // ... and said to be older, its moment moves back: down 5 s from now, not 9 s.
    net.inject(0, relay, beat(1, 10_000));
    net.advance(5 * HB);
    assert_eq!(net.node(0).health(&gone), Some(Health::Down));
    // A beat too old to tell is ignored, however late it is; a fresh one makes it up.
    net.inject(0, relay, beat(2, u32::MAX));
    assert_eq!(net.node(0).health(&gone), Some(Health::Down));
    net.inject(0, relay, beat(2, 0));
    assert_eq!(net.node(0).health(&gone), Some(Health::Up));
}

/// A member that boots again shows, two hops away, as a higher incarnation: what consumers use
/// to tell what it said in an earlier boot from what it says now.
#[test]
fn a_reboot_shows_as_a_higher_incarnation() {
    let mut net = mesh(3, &[(0, 1), (1, 2)], &[], Vec::new());
    net.advance(3 * HB);
    let other = net.id(2);
    let before = net.node(0).incarnation(&other).unwrap();
    assert_eq!(
        net.node(2).incarnation(&other),
        Some(before),
        "a node knows its own"
    );
    net.crash(2);
    net.restart(2, None);
    net.connect(1, 2);
    net.deliver_all();
    net.advance(3 * HB);
    assert_eq!(net.node(0).incarnation(&other), Some(before + 1));
    assert_eq!(net.node(0).incarnation(&net.id(0)), Some(1));
}

/// A node that restarts does not take a long-down member for alive: its peers still relay
/// that member's last beat, but with its age.
#[test]
fn a_restart_does_not_revive_the_long_down() {
    let mut net = mesh(3, &[(0, 1), (1, 2)], &[], Vec::new());
    net.advance(3 * HB);
    let gone = net.id(2);
    net.isolate(2);
    net.advance(DOWN + 3 * HB);
    net.crash(0);
    net.restart(0, None);
    let back = net.now;
    net.connect(0, 1);
    net.deliver_all();
    net.advance(10 * HB);
    assert!(
        net.health_events(0, gone, bramble_gossip::Health::Up, back)
            .is_empty()
    );
    assert_eq!(
        net.node(0).health(&gone),
        Some(bramble_gossip::Health::Down)
    );
}
