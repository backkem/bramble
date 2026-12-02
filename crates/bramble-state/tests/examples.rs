//! Readable examples of the rules, with the numbers the docs quote.

mod common;

use bramble_state::{Change, Error, Input, MAX_KEY, MAX_VALUE, Output, Reply, Wall, owned_key};
use common::*;

fn bytes_sent(net: &Net, from: usize) -> usize {
    net.sent_since(from).iter().map(|(_, _, b)| b.len()).sum()
}

#[test]
fn concurrent_writes_are_settled_by_counter_then_writer() {
    let mut net = Net::new(3);
    // Apart: node 0 writes once, node 1 twice, node 2 twice.
    let a = net.put(0, b"mode", b"a");
    net.put(1, b"other", b"x");
    let b = net.put(1, b"mode", b"b");
    net.put(2, b"other", b"y");
    let c = net.put(2, b"mode", b"c");
    assert_eq!((a.counter(), b.counter(), c.counter()), (1, 2, 2));
    net.connect_all(&[(0, 1), (1, 2)]);
    net.settle();
    assert!(net.agree());
    // Equal counters: the greater writer id wins, on every node.
    let winner = if net.id(1) > net.id(2) { b"b" } else { b"c" };
    for i in 0..3 {
        assert_eq!(
            net.replica(i).get(b"mode").unwrap().value(),
            Some(&winner[..])
        );
    }
    // A node that has seen the winner writes later than it: its write wins.
    let d = net.put(0, b"mode", b"d");
    assert_eq!(d.counter(), 3);
    net.settle();
    for i in 0..3 {
        assert_eq!(
            net.replica(i).get(b"mode").unwrap().value(),
            Some(&b"d"[..])
        );
    }
}

/// 2026-01-01 12:00 UTC, in ms since the Unix epoch.
const NOON: u64 = 1_767_268_800_000;

fn reading(ms: u64) -> Wall {
    Wall::from_unix_millis(ms)
}

/// The case of decision 0033: a box that was off while another applied an app boots with no
/// links, and its owner deletes the app there. The delete is later by the wall clock, so it
/// stands once the two meet, though the other box had seen and written far more.
#[test]
fn a_box_that_booted_alone_takes_a_later_write() {
    let mut net = Net::new(2);
    net.crash(1);
    // Node 0 is busy while node 1 is off: its counter runs well ahead of a plain count.
    for k in 0..50u8 {
        net.write_at(
            0,
            vec![Change::put(vec![b'k', k], "x")],
            reading(NOON + u64::from(k)),
        );
    }
    let Reply::Written(apply) =
        net.write_at(0, vec![Change::put("app/job", "2")], reading(NOON + 76_500))
    else {
        panic!()
    };
    assert_eq!(apply[0].counter(), (NOON + 76_500) << 16);
    // Node 1 boots alone and takes the delete, 13.5 s later by its clock.
    net.restart(1);
    let Reply::Written(delete) =
        net.write_at(1, vec![Change::delete("app/job")], reading(NOON + 90_000))
    else {
        panic!()
    };
    assert_eq!(delete[0].counter(), (NOON + 90_000) << 16);
    net.connect(0, 1);
    net.settle();
    for i in 0..2 {
        assert_eq!(
            net.replica(i).get(b"app/job").unwrap().value(),
            None,
            "node {i}"
        );
    }
}

/// Within one millisecond the low 16 bits count writes; a clock far ahead moves everyone up,
/// after which the writer that has seen more wins, as with a logical clock alone; a reading
/// past [`Wall::MAX`] counts as none.
#[test]
fn readings_far_ahead_and_past_the_ceiling() {
    let mut net = Net::new(2);
    net.connect(0, 1);
    let Reply::Written(v) = net.write_at(
        0,
        vec![Change::put("a", "1"), Change::put("b", "2")],
        reading(NOON),
    ) else {
        panic!()
    };
    assert_eq!(
        (v[0].counter(), v[1].counter()),
        (NOON << 16, (NOON << 16) + 1)
    );
    net.deliver_all();
    // Node 1's clock is a year ahead: node 0 hears its write and moves past it.
    let year = 365 * 24 * 3_600_000;
    let ahead = net.put(1, b"c", b"3");
    assert_eq!(
        ahead.counter(),
        (NOON << 16) + 2,
        "no reading: the logical clock alone"
    );
    let Reply::Written(v) = net.write_at(1, vec![Change::put("c", "4")], reading(NOON + year))
    else {
        panic!()
    };
    assert_eq!(v[0].counter(), (NOON + year) << 16);
    net.settle();
    let Reply::Written(v) = net.write_at(0, vec![Change::put("c", "5")], reading(NOON + 1_000))
    else {
        panic!()
    };
    assert_eq!(
        v[0].counter(),
        ((NOON + year) << 16) + 1,
        "after what it has seen"
    );
    // A reading at the ceiling or past it counts as none.
    let Reply::Written(v) = net.write_at(0, vec![Change::put("d", "6")], Wall::MAX) else {
        panic!()
    };
    assert_eq!(v[0].counter(), ((NOON + year) << 16) + 2);
    let Reply::Written(v) = net.write_at(0, vec![Change::put("d", "7")], reading(u64::MAX)) else {
        panic!()
    };
    assert_eq!(v[0].counter(), ((NOON + year) << 16) + 3);
}

#[test]
fn an_owned_key_is_its_owners_alone() {
    let mut net = Net::new(2);
    net.connect(0, 1);
    let mine = owned_key(&net.id(0), b"cpu").unwrap();
    let theirs = owned_key(&net.id(1), b"cpu").unwrap();
    assert_eq!(mine, owned(&net.id(0), b"cpu"));
    net.put(0, &mine, b"4");
    assert_eq!(
        net.write(0, vec![Change::put(theirs.clone(), "8")]),
        Reply::Refused(Error::NotOwner)
    );
    net.settle();
    assert_eq!(net.replica(1).get(&mine).unwrap().value(), Some(&b"4"[..]));

    // Node 0's entry for node 1's key, written by node 0, as a peer might relay it: the whole
    // message is dropped.
    let forged = entry(&theirs, 50, net.id(0).as_bytes(), Some(b"8"));
    let fine = entry(b"fine", 50, net.id(0).as_bytes(), Some(b"ok"));
    let outputs = net.inject(1, net.id(0), push(&[fine, forged]));
    assert!(outputs.is_empty(), "{outputs:?}");
    assert!(net.replica(1).get(&theirs).is_none());
    assert!(net.replica(1).get(b"fine").is_none());
}

#[test]
fn a_delete_is_a_tombstone_that_wins() {
    let mut net = Net::new(2);
    net.put(0, b"k", b"v");
    net.connect(0, 1);
    net.settle();
    let Reply::Written(v) = net.write(1, vec![Change::delete("k")]) else {
        panic!()
    };
    net.settle();
    for i in 0..2 {
        let e = net.replica(i).get(b"k").unwrap();
        assert_eq!((e.value(), e.version()), (None, v[0]));
    }
    // An older put that arrives late loses to the tombstone; a later put brings the key back.
    let old = entry(b"k", 1, net.id(0).as_bytes(), Some(b"v"));
    net.inject(1, net.id(0), push(&[old]));
    assert_eq!(net.replica(1).get(b"k").unwrap().value(), None);
    net.put(0, b"k", b"again");
    net.settle();
    assert_eq!(
        net.replica(1).get(b"k").unwrap().value(),
        Some(&b"again"[..])
    );
}

#[test]
fn refused_writes_change_nothing() {
    let mut net = Net::new(1);
    let long_key = vec![b'k'; MAX_KEY + 1];
    let cases = [
        (Change::put(Vec::new(), "v"), Error::Key),
        (Change::put(long_key, "v"), Error::Key),
        (Change::put(vec![0x05, b'k'], "v"), Error::Key),
        (Change::put(vec![0x00, 1, 2], "v"), Error::Key),
        (Change::put("k", vec![0; MAX_VALUE + 1]), Error::Value),
    ];
    for (change, error) in cases {
        // A good change first: all or nothing.
        let outputs = net.apply(
            0,
            Input::Write {
                changes: vec![Change::put("good", "g"), change],
                wall: Wall::NONE,
            },
        );
        assert_eq!(outputs, vec![Output::Reply(Reply::Refused(error))]);
    }
    assert!(net.replica(0).is_empty());
    assert!(
        net.put(0, &vec![b'k'; MAX_KEY], &vec![0; MAX_VALUE])
            .counter()
            == 1
    );
}

#[test]
fn a_restart_keeps_what_was_stored_and_heals_the_rest() {
    let mut net = Net::new(2);
    net.connect(0, 1);
    net.put(0, b"a", b"1");
    net.settle();
    // Node 1 writes, then crashes before that write is durable or sent: it is lost.
    net.cut(0, 1);
    let lost = net.put(1, b"b", b"lost");
    net.slots[1].disk.remove(b"b".as_slice());
    net.crash(1);
    net.restart(1);
    assert!(net.replica(1).get(b"b").is_none());
    assert_eq!(net.replica(1).get(b"a").unwrap().value(), Some(&b"1"[..]));
    // Its next write may reuse the lost version: nobody ever saw that one.
    let next = net.put(1, b"b", b"kept");
    assert_eq!(next, lost);
    net.connect(0, 1);
    net.settle();
    assert!(net.agree());
    assert_eq!(
        net.replica(0).get(b"b").unwrap().value(),
        Some(&b"kept"[..])
    );
}

/// `nodes` nodes, node 0 holding `n` entries of the store index's shape (a 12-byte key, a 32-byte
/// hash), no links; and the bytes of those entries.
fn loaded(nodes: usize, n: usize) -> (Net, usize) {
    let mut net = Net::new(nodes);
    let load: Vec<Change> = (0..n)
        .map(|i| Change::put(format!("index/{i:06}"), [7u8; 32]))
        .collect();
    net.write(0, load);
    let map = net
        .replica(0)
        .entries()
        .map(|e| 2 + e.key().len() + 8 + 32 + 1 + 2 + 32)
        .sum();
    (net, map)
}

/// Three nodes holding `n` entries split into nodes 0 and 1 against node 2; `k` keys change
/// on each side; then they heal. Returns the bytes sent to heal.
fn heal(n: usize, k: usize) -> usize {
    let (mut net, map) = loaded(3, n);
    net.connect_all(&[(0, 1), (0, 2), (1, 2)]);
    net.settle();
    net.cut(0, 2);
    net.cut(1, 2);
    let left: Vec<Change> = (0..k)
        .map(|i| Change::put(format!("index/{:06}", i * 13 % n), [1u8; 32]))
        .collect();
    let right: Vec<Change> = (0..k)
        .map(|i| Change::put(format!("index/{:06}", (i * 17 + 5) % n), [2u8; 32]))
        .collect();
    net.write(0, left);
    net.write(2, right);
    net.settle();
    let before = net.log.len();
    net.connect(0, 2);
    net.connect(1, 2);
    net.settle();
    assert!(net.agree());
    let mut kinds = [(0usize, 0usize); 5];
    for (_, _, b) in net.sent_since(before) {
        kinds[usize::from(kind(&b))].0 += 1;
        kinds[usize::from(kind(&b))].1 += b.len();
    }
    let repair: usize = kinds.iter().map(|k| k.1).sum();
    println!(
        "map of {n} entries ({map} bytes), heal after {k} changes on each side: {repair} bytes; \
         roots {:?}, asks {:?}, answers {:?} (messages, bytes)",
        kinds[1], kinds[3], kinds[4]
    );
    repair
}

/// The numbers quoted in the docs: repair after a split costs what changed, not the size of
/// the map, and a new node is sent the map once, not once per peer.
#[test]
fn repair_costs_what_changed_and_a_new_node_gets_the_map_once() {
    let (big, small) = (heal(20_000, 300), heal(20_000, 30));
    let (_, smaller) = (heal(2_000, 300), heal(2_000, 30));
    // Bounded by what changed: under 1 kB per changed key for the whole mesh, ten times fewer
    // changes cost several times less, and a map ten times larger costs only a level more.
    assert!(big < 1_000 * 600, "{big}");
    assert!(small * 5 < big, "{small} against {big}");
    assert!(small < smaller * 2, "{small} against {smaller}");

    let n = 20_000;
    let (mut net, map) = loaded(4, n);
    // Node 3 is not linked yet.
    net.connect_all(&[(0, 1), (0, 2), (1, 2)]);
    net.settle();

    // A new node linked to three members at once.
    let before = net.log.len();
    net.connect(3, 0);
    net.connect(3, 1);
    net.connect(3, 2);
    net.settle();
    assert!(net.agree());
    let to_new: usize = net
        .sent_since(before)
        .iter()
        .filter(|(_, to, _)| *to == net.id(3))
        .map(|(_, _, b)| b.len())
        .sum();
    let from_new = bytes_sent(&net, before) - to_new;
    println!("catch-up of a new node: {to_new} bytes to it, {from_new} bytes from it");
    assert!(to_new < map + map / 4, "{to_new} bytes for a map of {map}");

    // Idle: nothing.
    let quiet = net.log.len();
    net.advance(60_000);
    assert_eq!(net.sent_since(quiet).len(), 0);
}

/// Member sets change on each node in its own time. A new member's root reaches nodes that do
/// not count it yet and is dropped; theirs reach it before it counts itself. When it does, its
/// root asks for theirs back, and it catches up.
#[test]
fn a_root_dropped_before_membership_is_asked_for_again() {
    let mut net = Net::new(3);
    net.connect_all(&[(0, 1)]);
    net.write(
        0,
        (0..50)
            .map(|i| Change::put(format!("k/{i}"), "v"))
            .collect(),
    );
    net.settle();
    // Node 2 does not count itself yet (it has not joined); the others count it already.
    net.apply(2, Input::Members(vec![net.id(0), net.id(1)]));
    net.connect(0, 2);
    net.connect(1, 2);
    net.settle();
    assert!(net.replica(2).is_empty());
    net.apply(2, Input::Members(vec![net.id(0), net.id(1), net.id(2)]));
    net.settle();
    assert!(net.agree());
    assert_eq!(net.replica(2).len(), 50);
}

#[test]
fn an_ask_left_unanswered_is_given_up_and_asked_again() {
    let mut net = Net::new(2);
    net.put(1, b"k", b"v");
    // Node 1 does not count node 0 as a member yet; node 0 counts both.
    net.apply(1, Input::Members(vec![net.id(1)]));
    net.connect(0, 1);
    let asks_by_0 = |net: &Net| {
        net.sent_since(0)
            .iter()
            .filter(|(from, _, b)| *from == 0 && kind(b) == ASK)
            .count()
    };
    // Node 1 says nothing; node 0 learns no root and asks nothing.
    net.deliver_all();
    assert_eq!(asks_by_0(&net), 0);
    // Node 1 now counts node 0, and tells its root; node 0 asks, but node 1 forgets it again
    // before the ask arrives.
    net.apply(1, Input::Members(vec![net.id(0), net.id(1)]));
    net.deliver_some(1);
    net.apply(1, Input::Members(vec![net.id(1)]));
    net.deliver_all();
    assert_eq!(asks_by_0(&net), 1);
    assert!(net.replica(0).get(b"k").is_none());
    net.advance(PATIENCE - 1);
    assert_eq!(asks_by_0(&net), 1);
    // Given up; asked again, still in vain.
    net.advance(1);
    assert_eq!(asks_by_0(&net), 2);
    // Node 1 counts node 0 again: the next ask is answered.
    net.apply(1, Input::Members(vec![net.id(0), net.id(1)]));
    net.settle();
    assert_eq!(net.replica(0).get(b"k").unwrap().value(), Some(&b"v"[..]));
}
