//! Health cannot be forged into `down` (decision 0065). A heartbeat's entries are unsigned and
//! taken from any member peer, and a link has no integrity after its exchange, so one member, or
//! anyone who can put bytes on a link, can say what it likes about another member's beats. Since
//! 0065 that can make a member `suspect`, never `down`: no beat of an incarnation the member has
//! not signed is taken, and `down` is a node's own observation. The examples are the reading's
//! (each one heartbeat injected into node 0 as if from node 1, naming node 2); the law is any
//! sequence of such entries, about any member, from any member peer.

mod common;

use bramble_gossip::{Health, Output};
use bramble_membership::NodeId;
use common::*;
use proptest::prelude::*;

/// Three nodes, every two linked, quiet and every one `up`.
fn three() -> Net {
    let mut net = mesh(3, &[(0, 1), (1, 2), (0, 2)], &[], Vec::new());
    net.advance(5 * HB);
    net
}

/// Node `i`'s own beat in the last heartbeat it sent: (incarnation, counter).
fn own_beat(net: &Net, i: usize) -> (u64, u64) {
    let me = *net.id(i).as_bytes();
    let (_, _, bytes) = net
        .sent(i)
        .into_iter()
        .rev()
        .find(|(_, _, b)| kind(b) == HEARTBEAT)
        .expect("a heartbeat");
    let count = usize::from(u16::from_be_bytes([bytes[34], bytes[35]]));
    for k in 0..count {
        let at = 36 + 52 * k;
        if bytes[at..at + 32] == me {
            let n = |from: usize| u64::from_be_bytes(bytes[from..from + 8].try_into().unwrap());
            return (n(at + 32), n(at + 40));
        }
    }
    panic!("no own beat")
}

/// A heartbeat as node `to`'s digest names it, holding one entry: `about` at (incarnation,
/// counter), risen `age` ms ago.
fn forged(
    net: &Net,
    to: usize,
    about: NodeId,
    incarnation: u64,
    counter: u64,
    age: u32,
) -> Vec<u8> {
    let digest = *net.node(to).grants().unwrap().digest().as_bytes();
    heartbeat(digest, &[(*about.as_bytes(), incarnation, counter, age)])
}

/// Injects `bytes` into node `to` as if from node `from`, and delivers what follows.
fn tell(net: &mut Net, to: usize, from: usize, bytes: Vec<u8>) {
    let from = net.id(from);
    let _: Vec<Output> = net.inject(to, from, bytes);
    net.deliver_all();
}

/// The times node `i` reported `node` `down` from `from` on.
fn downs(net: &Net, i: usize, node: NodeId, from: u64) -> Vec<u64> {
    net.health_events(i, node, Health::Down, from)
}

/// The maximum incarnation: not taken (node 2 never signed it), so node 2 is never `down`, and
/// its incarnation is its own.
#[test]
fn an_entry_at_the_maximum_incarnation_is_not_taken() {
    let mut net = three();
    let victim = net.id(2);
    let (before, _) = own_beat(&net, 2);
    let t = net.now;
    let bytes = forged(&net, 0, victim, u64::MAX, 0, 0);
    tell(&mut net, 0, 1, bytes);
    net.advance(DOWN + 60 * HB);
    for i in [0, 1] {
        assert_eq!(net.node(i).health(&victim), Some(Health::Up), "node {i}");
        assert!(downs(&net, i, victim, t).is_empty(), "node {i}");
    }
    assert_eq!(net.node(2).incarnation(&victim), Some(before));
}

/// An entry of a later incarnation, risen now or long ago: not taken. Node 2 is never `down`,
/// and does not move on.
#[test]
fn an_entry_a_little_ahead_is_not_taken() {
    let mut net = three();
    let victim = net.id(2);
    let (incarnation, _) = own_beat(&net, 2);
    let t = net.now;
    for age in [0, 20_000] {
        let bytes = forged(&net, 0, victim, incarnation + 1, 0, age);
        tell(&mut net, 0, 1, bytes);
        assert_eq!(net.node(0).health(&victim), Some(Health::Up));
    }
    net.advance(5 * HB);
    assert!(downs(&net, 0, victim, t).is_empty());
    assert_eq!(net.node(2).incarnation(&victim), Some(incarnation));
}

/// Its current beat said to be old, at every beat: `suspect` at most, never `down`; `up` again at
/// its next beat, and for good once nothing more is said.
#[test]
fn its_current_beat_said_to_be_old_makes_a_member_suspect_at_most() {
    let mut net = three();
    let victim = net.id(2);
    let t = net.now;
    for _ in 0..30 {
        let (incarnation, counter) = own_beat(&net, 2);
        let bytes = forged(&net, 0, victim, incarnation, counter, 20_000);
        tell(&mut net, 0, 1, bytes);
        assert_ne!(net.node(0).health(&victim), Some(Health::Down));
        net.advance(HB);
    }
    assert!(downs(&net, 0, victim, t).is_empty());
    assert!(downs(&net, 1, victim, t).is_empty());
    net.advance(2 * HB);
    assert_eq!(net.node(0).health(&victim), Some(Health::Up));
}

/// A later counter of its current incarnation, said to be old: a rise, so `suspect` at most;
/// node 2, handed a later beat of itself, moves to its next incarnation, which only it can sign,
/// and is `up` again within a few beats. Never `down`.
#[test]
fn a_later_counter_moves_the_member_on_and_never_makes_it_down() {
    let mut net = three();
    let victim = net.id(2);
    let (incarnation, _) = own_beat(&net, 2);
    let t = net.now;
    let bytes = forged(&net, 0, victim, incarnation, u64::MAX, 20_000);
    tell(&mut net, 0, 1, bytes);
    assert_eq!(net.node(0).health(&victim), Some(Health::Suspect));
    net.advance(5 * HB);
    assert_eq!(net.node(2).incarnation(&victim), Some(incarnation + 1));
    assert_eq!(net.node(0).health(&victim), Some(Health::Up));
    net.advance(DOWN);
    for i in [0, 1] {
        assert!(downs(&net, i, victim, t).is_empty(), "node {i}");
    }
}

proptest! {
    #![proptest_config(config(24))]

    /// No entry, from any member peer, about any member, in any sequence, makes a member `down`
    /// at a node while every member is beating and every node is linked: `suspect` at most. And
    /// once the lies stop, every member is `up` on every node near enough ([`near`]).
    #[test]
    fn no_lie_makes_a_beating_member_down(
        (n, edges, noise, picks) in (2usize..6).prop_flat_map(|n| (
            Just(n),
            proptest::collection::vec(any::<u32>(), n),
            proptest::collection::vec(any::<u32>(), 1..64),
            proptest::collection::vec(any::<u32>(), 16),
        ).prop_map(|(n, parents, noise, picks)| (n, topology(n, &parents, &[]), noise, picks))),
        lies in proptest::collection::vec(
            (any::<u32>(), any::<u32>(), any::<u32>(), 0..3u8, 0..1_000u64, any::<u32>(), 0..1_500u64),
            1..40,
        ),
    ) {
        let mut net = mesh(n, &edges, &picks, noise);
        net.advance(u64::try_from(n).unwrap() * HB + HB);
        let t = net.now;
        for (to, from, about, which, ahead, age, wait) in lies {
            let to = to as usize % n;
            let neighbours = net.neighbours(to);
            if !neighbours.is_empty() {
                let from = neighbours[from as usize % neighbours.len()];
                let about = net.id(about as usize % n);
                let (incarnation, counter) = own_beat(&net, about_index(&net, about));
                let (incarnation, counter) = match which {
                    0 => (incarnation, counter.saturating_add(ahead)),
                    1 => (incarnation.saturating_add(ahead.max(1)), 0),
                    _ => (u64::MAX, ahead),
                };
                let bytes = forged(&net, to, about, incarnation, counter, age);
                tell(&mut net, to, from, bytes);
            }
            net.advance(wait);
        }
        let quiet = net.now;
        net.advance(u64::try_from(n).unwrap() * HB + 5 * HB);
        for i in 0..n {
            for j in (0..n).filter(|&j| j != i) {
                let v = net.id(j);
                prop_assert!(downs(&net, i, v, t).is_empty(), "node {} saw {} down", i, j);
                let h = hops(n, &edges, j)[i].unwrap();
                if near(h) {
                    prop_assert_eq!(net.node(i).health(&v), Some(Health::Up),
                        "node {} sees {} after the lies stopped at {}", i, j, quiet);
                }
            }
        }
    }
}

/// Whether a node `h` hops from a member sees it `up` throughout while it beats (as in `laws.rs`).
fn near(h: u64) -> bool {
    (h + 1) * HB < SUSPECT
}

/// The index of the node whose id is `id`.
fn about_index(net: &Net, id: NodeId) -> usize {
    (0..net.len()).find(|&i| net.id(i) == id).unwrap()
}
