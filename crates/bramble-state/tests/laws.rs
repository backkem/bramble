//! The laws of the replicated map, as property tests on the in-test network of `common` (no
//! delay on links, any interleaving across them).

mod common;

use std::collections::BTreeMap;

use bramble_state::{Change, Input, Output, Replica, Reply, Time, Wall};
use common::*;
use proptest::prelude::*;

/// A version and value as the model compares them: (counter, writer bytes), then the value
/// (a tombstone least).
type Model = BTreeMap<Vec<u8>, ((u64, [u8; 32]), Option<Vec<u8>>)>;

fn model_put(
    model: &mut Model,
    key: Vec<u8>,
    counter: u64,
    writer: [u8; 32],
    value: Option<Vec<u8>>,
) {
    let new = ((counter, writer), value);
    match model.get(&key) {
        Some(held) if *held >= new => {}
        _ => {
            model.insert(key, new);
        }
    }
}

fn as_model(replica: &Replica) -> Model {
    replica
        .entries()
        .map(|e| {
            (
                e.key().to_vec(),
                (
                    (e.version().counter(), *e.version().writer().as_bytes()),
                    e.value().map(<[u8]>::to_vec),
                ),
            )
        })
        .collect()
}

/// A key from a small pool, so that writes collide: shared keys, and owned keys of the three
/// writers.
fn key(k: u8, writer: usize) -> Vec<u8> {
    if k % 4 == 3 {
        owned(&id_of(writer), &[k])
    } else {
        vec![b'k', k % 8]
    }
}

/// One generated entry: key choice, counter, writer, value.
type Gen = (u8, u64, usize, Option<Vec<u8>>);

fn gen_entry() -> impl Strategy<Value = Gen> {
    (
        any::<u8>(),
        0..6u64,
        1..4usize,
        proptest::option::of(proptest::collection::vec(any::<u8>(), 0..3)),
    )
}

/// A generated entry's bytes, key, counter, writer bytes and value.
type Encoded = (Vec<u8>, Vec<u8>, u64, [u8; 32], Option<Vec<u8>>);

fn encode(g: &Gen) -> Encoded {
    let (k, counter, writer, value) = g;
    let key = key(*k, *writer);
    let w = *id_of(*writer).as_bytes();
    (
        entry(&key, *counter, &w, value.as_deref()),
        key,
        *counter,
        w,
        value.clone(),
    )
}

/// A replica of node 0 with peers 1 to 3, all members, linked.
fn lone() -> Replica {
    let now = Time::from_millis(0);
    let (mut r, _) = Replica::boot(intervals(), id_of(0), Vec::new(), now).unwrap();
    r.handle(now, Input::Members((0..4).map(id_of).collect()));
    for p in 1..4 {
        r.handle(now, Input::PeerUp(id_of(p)));
    }
    r
}

fn feed(r: &mut Replica, from: usize, entries: &[Vec<u8>]) -> Vec<Output> {
    r.handle(
        Time::from_millis(0),
        Input::Message {
            peer: id_of(from),
            bytes: push(entries),
        },
    )
}

proptest! {
    #![proptest_config(config(64))]

    /// Merge is a maximum per key: whatever the grouping into messages, their order, the peer
    /// they come from, and repeats, a replica ends with the greatest entry of each key, and so
    /// with one map and one digest.
    #[test]
    fn merge_is_a_maximum_in_any_grouping(
        gens in proptest::collection::vec(gen_entry(), 0..24),
        cuts in proptest::collection::vec(any::<u8>(), 0..6),
        order in any::<u64>(),
    ) {
        let encoded: Vec<_> = gens.iter().map(encode).collect();
        let mut model = Model::new();
        for (_, key, counter, writer, value) in &encoded {
            model_put(&mut model, key.clone(), *counter, *writer, value.clone());
        }
        let bytes: Vec<Vec<u8>> = encoded.iter().map(|e| e.0.clone()).collect();

        // All at once.
        let mut once = lone();
        feed(&mut once, 1, &bytes);
        prop_assert_eq!(as_model(&once), model.clone());
        prop_assert_eq!(*once.digest().as_bytes(), digest_of(model_entries(&model).iter()));

        // In groups cut at generated places, the groups in a shuffled order, from various
        // peers, and everything again.
        let mut groups: Vec<Vec<Vec<u8>>> = vec![Vec::new()];
        for (i, b) in bytes.iter().enumerate() {
            if cuts.iter().any(|c| usize::from(*c) % (bytes.len() + 1) == i) {
                groups.push(Vec::new());
            }
            groups.last_mut().unwrap().push(b.clone());
        }
        let mut shuffled = groups.clone();
        let mut x = order;
        for i in (1..shuffled.len()).rev() {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            shuffled.swap(i, (x >> 33) as usize % (i + 1));
        }
        let mut grouped = lone();
        for (n, g) in shuffled.iter().enumerate() {
            feed(&mut grouped, 1 + n % 3, g);
        }
        for g in &groups {
            feed(&mut grouped, 2, g);
        }
        prop_assert_eq!(as_model(&grouped), model);
        prop_assert_eq!(grouped.digest(), once.digest());
    }

    /// Nodes that wrote apart, on both sides of any split, end with one map once linked,
    /// whatever the topology and the interleaving of deliveries: the greatest entry of each
    /// key written anywhere, the same on every node, for every interleaving.
    #[test]
    fn any_delivery_order_gives_the_same_map(
        n in 2..6usize,
        parents in proptest::collection::vec(any::<u32>(), 5),
        extra in proptest::collection::vec((any::<u32>(), any::<u32>()), 0..4),
        writes in proptest::collection::vec((any::<u8>(), any::<u8>(), proptest::option::of(any::<u8>())), 1..30),
        noise in proptest::collection::vec(any::<u32>(), 1..64),
        other_noise in proptest::collection::vec(any::<u32>(), 1..64),
    ) {
        let edges = topology(n, &parents, &extra);
        let run = |noise: Vec<u32>| {
            let mut net = Net::new(n).with_noise(noise);
            let mut model = Model::new();
            for &(who, k, value) in &writes {
                let i = usize::from(who) % n;
                let key = if k % 5 == 4 { owned(&net.id(i), &[k]) } else { vec![b'k', k % 6] };
                let change = match value {
                    Some(v) => Change::put(key.clone(), vec![v]),
                    None => Change::delete(key.clone()),
                };
                let Reply::Written(versions) = net.write(i, vec![change]) else {
                    panic!("write refused")
                };
                let v = versions[0];
                model_put(&mut model, key, v.counter(), *v.writer().as_bytes(), value.map(|v| vec![v]));
            }
            net.connect_all(&edges);
            net.settle();
            (net, model)
        };
        let (first, model) = run(noise);
        let (second, _) = run(other_noise);
        for i in 0..n {
            prop_assert_eq!(as_model(first.replica(i)), model.clone(), "node {}", i);
            prop_assert_eq!(first.map_of(i), second.map_of(i));
        }
        prop_assert!(first.agree());
    }

    /// A member that was cut off while the others wrote catches up once linked again, and
    /// what the others lack of its own writes reaches them: one map everywhere. The map is
    /// large enough here that repair has to walk more than one level of the tree.
    #[test]
    fn a_member_cut_off_catches_up(
        n in 2..5usize,
        base in 0..300usize,
        changed in 1..120usize,
        own in 0..20usize,
        seed in any::<u32>(),
    ) {
        let mut net = Net::new(n);
        let all: Vec<(usize, usize)> = (0..n).flat_map(|a| (a + 1..n).map(move |b| (a, b))).collect();
        net.connect_all(&all);
        let base_changes: Vec<Change> =
            (0..base).map(|k| Change::put(format!("base/{k}"), vec![1])).collect();
        net.write(0, base_changes);
        net.settle();
        let victim = seed as usize % n;
        net.isolate(victim);
        let writer = (victim + 1) % n;
        let changes: Vec<Change> = (0..changed)
            .map(|k| Change::put(format!("base/{}", (k * 7 + seed as usize) % (base + changed)), vec![2]))
            .collect();
        net.write(writer, changes);
        if own > 0 {
            let mine: Vec<Change> = (0..own).map(|k| Change::put(format!("own/{k}"), vec![3])).collect();
            net.write(victim, mine);
        }
        net.settle();
        net.connect_all(&all);
        net.settle();
        prop_assert!(net.agree());
        prop_assert_eq!(net.replica(victim).len(), net.replica(writer).len());
    }

    /// Arbitrary bytes as a message never panic and never change anything: no output, and the
    /// replica behaves afterwards exactly as one that never saw them. The same for real
    /// messages made invalid: truncated, extended, or with a wrong version or kind.
    #[test]
    fn bad_bytes_change_nothing(
        garbage in proptest::collection::vec(any::<u8>(), 0..300),
        cut in any::<usize>(),
        extra in any::<u8>(),
        bad in 5..=255u8,
        from_member in any::<bool>(),
    ) {
        let mut net = Net::new(3);
        net.connect_all(&[(0, 1), (1, 2)]);
        for k in 0..40u8 {
            net.put(usize::from(k % 3), &[b'k', k], &[k]);
        }
        net.isolate(2);
        net.put(2, b"apart", b"x");
        net.connect(1, 2);
        net.settle();
        let peer = if from_member { net.id(0) } else { outsider(3) };
        if !from_member {
            net.attach(1, peer);
        }
        let real: Vec<Vec<u8>> = net.sent_since(0).into_iter().map(|(_, _, b)| b).collect();
        let mut kinds = [false; 5];
        let mut bad_inputs = vec![garbage];
        for bytes in &real {
            if std::mem::replace(&mut kinds[usize::from(kind(bytes))], true) {
                continue;
            }
            bad_inputs.push(bytes[..cut % bytes.len()].to_vec());
            let mut longer = bytes.clone();
            longer.push(extra);
            bad_inputs.push(longer);
            let mut version = bytes.clone();
            version[0] = version[0].wrapping_add(1 + extra % 255);
            bad_inputs.push(version);
            let mut wrong = bytes.clone();
            wrong[1] = bad;
            bad_inputs.push(wrong);
        }
        prop_assert!(kinds[1..].iter().all(|k| *k), "every kind was sent: {:?}", kinds);
        for bytes in bad_inputs {
            let clean = net.replica(1).clone();
            let mut dirty = clean.clone();
            let now = Time::from_millis(net.now);
            let outputs = dirty.handle(now, Input::Message { peer, bytes: bytes.clone() });
            prop_assert!(outputs.is_empty(), "{:?} gave {:?}", bytes, outputs);
            let mut clean = clean;
            prop_assert_eq!(dirty.digest(), clean.digest());
            prop_assert_eq!(dirty.next_deadline(), clean.next_deadline());
            let later = Time::from_millis(net.now + PATIENCE);
            let probe = Input::Write { changes: vec![Change::put("probe", "p")], wall: Wall::NONE };
            prop_assert_eq!(dirty.handle(later, probe.clone()), clean.handle(later, probe));
        }
    }

    /// A peer that is not a member changes nothing and is sent nothing, whatever it sends:
    /// valid pushes, roots, asks, garbage. A node that stops being a member is sent nothing
    /// more, and its entries are taken from no one.
    #[test]
    fn non_members_change_nothing_and_get_nothing(
        script in proptest::collection::vec((0..4u8, any::<u8>()), 1..20),
    ) {
        let mut net = Net::new(3);
        net.connect_all(&[(0, 1), (1, 2), (0, 2)]);
        net.put(0, b"k", b"v");
        net.settle();
        let stranger = outsider(1);
        net.attach(0, stranger);
        let digest = net.replica(0).digest();
        let log = net.log.len();
        for &(what, arg) in &script {
            let bytes = match what {
                0 => push(&[entry(&[b'x', arg], 99, stranger.as_bytes(), Some(&[arg]))]),
                1 => push(&[entry(b"k", 1_000, id_of(1).as_bytes(), Some(&[arg]))]),
                2 => root([arg; 32], 5, arg % 2 == 0),
                _ => vec![arg; usize::from(arg % 40)],
            };
            let outputs = net.inject(0, stranger, bytes);
            prop_assert!(outputs.is_empty(), "{:?}", outputs);
        }
        prop_assert_eq!(net.replica(0).digest(), digest);
        prop_assert!(net.outside.is_empty());

        // Node 2 is no longer a member, as nodes 0 and 1 see it; it still thinks it is.
        let shrunk = vec![net.id(0), net.id(1)];
        net.apply(0, Input::Members(shrunk.clone()));
        net.apply(1, Input::Members(shrunk));
        let log = log.max(net.log.len());
        for &(_, arg) in &script {
            net.put(0, &[b'n', arg], &[arg]);
            net.put(2, &[b'm', arg], &[arg]);
        }
        net.settle();
        let two = net.id(2);
        for (from, to, _) in net.sent_since(log) {
            prop_assert!(from == 2 || to != two, "node {} sent to the former member", from);
        }
        prop_assert!(net.replica(0).entries().all(|e| e.key()[0] != b'm'));
        prop_assert!(net.replica(1).entries().all(|e| e.key()[0] != b'm'));
    }

    /// A write's version is later than the one its node held for the key, whatever peers sent
    /// before; a value read after a successful write is that write's or a later version, never
    /// an older one, whatever peers send meanwhile; and every change is stored in the call that
    /// makes it.
    #[test]
    fn a_write_is_read_back_or_later(
        steps in proptest::collection::vec((any::<bool>(), gen_entry()), 1..40),
    ) {
        let mut r = lone();
        let mut written: BTreeMap<Vec<u8>, (u64, [u8; 32])> = BTreeMap::new();
        for (local, g) in &steps {
            let (bytes, key, ..) = encode(g);
            let outputs = if *local {
                let key = if key[0] == 0 { owned(&id_of(0), &key[33..]) } else { key };
                let held = r.get(&key).map(|e| e.version());
                let outputs = r.handle(Time::from_millis(0), Input::Write { changes: vec![Change::put(key.clone(), vec![1])], wall: Wall::NONE });
                let Some(Output::Reply(Reply::Written(v))) = outputs.iter().find(|o| matches!(o, Output::Reply(_))) else {
                    panic!("{outputs:?}")
                };
                // A write beats everything its node has seen.
                prop_assert!(held.is_none_or(|h| v[0] > h), "{:?} after {:?}", v[0], held);
                written.insert(key, (v[0].counter(), *v[0].writer().as_bytes()));
                outputs
            } else {
                feed(&mut r, 1, &[bytes])
            };
            for o in &outputs {
                if let Output::Event(bramble_state::Event::Changed(k)) = o {
                    let entry = r.get(k).unwrap();
                    let stored = stored(&entry_bytes(entry));
                    let store = Output::Store { key: k.clone(), bytes: stored };
                    prop_assert!(outputs.contains(&store), "no store for a change");
                }
            }
            for (key, v) in &written {
                let e = r.get(key).unwrap();
                prop_assert!((e.version().counter(), *e.version().writer().as_bytes()) >= *v);
            }
        }
    }

    /// A replica booted from its store holds what it held, in any order of records; records
    /// that do not decode, or break a rule, are forgotten and change nothing else.
    #[test]
    fn a_store_boots_to_the_same_map(
        gens in proptest::collection::vec(gen_entry(), 0..24),
        junk in proptest::collection::vec((any::<u8>(), proptest::collection::vec(any::<u8>(), 0..40)), 0..5),
    ) {
        let mut r = lone();
        let bytes: Vec<Vec<u8>> = gens.iter().map(|g| encode(g).0).collect();
        let outputs = feed(&mut r, 1, &bytes);
        let mut disk: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        for o in outputs {
            if let Output::Store { key, bytes } = o {
                disk.insert(key, bytes);
            }
        }
        let mut records: Vec<(Vec<u8>, Vec<u8>)> = disk.into_iter().collect();
        records.reverse();
        let mut bad = Vec::new();
        for (k, v) in &junk {
            let key = vec![b'j', *k];
            // Garbage, and a valid entry filed under another key.
            records.push((key.clone(), v.clone()));
            bad.push(key);
        }
        if let Some((_, first)) = records.first().cloned() {
            records.push((b"elsewhere".to_vec(), first));
            bad.push(b"elsewhere".to_vec());
        }
        let (booted, outputs) =
            Replica::boot(intervals(), id_of(0), records, Time::from_millis(0)).unwrap();
        prop_assert_eq!(booted.digest(), r.digest());
        prop_assert_eq!(as_model(&booted), as_model(&r));
        let forgotten: Vec<Vec<u8>> = outputs
            .into_iter()
            .map(|o| match o {
                Output::Forget(k) => k,
                other => panic!("{other:?}"),
            })
            .collect();
        prop_assert_eq!(forgotten.len(), bad.len());
    }

    /// Once quiet, a mesh sends nothing at all; and the same inputs give the same outputs,
    /// byte for byte.
    #[test]
    fn idle_is_silent_and_runs_repeat(
        n in 2..5usize,
        writes in proptest::collection::vec((any::<u8>(), any::<u8>()), 0..20),
        noise in proptest::collection::vec(any::<u32>(), 1..16),
    ) {
        let run = || {
            let mut net = Net::new(n).with_noise(noise.clone());
            let all: Vec<(usize, usize)> = (0..n).flat_map(|a| (a + 1..n).map(move |b| (a, b))).collect();
            for &(who, k) in &writes {
                net.put(usize::from(who) % n, &[b'k', k % 5], &[k]);
            }
            net.connect_all(&all);
            net.settle();
            let quiet = net.log.len();
            net.advance(60_000);
            (net.sent_since(quiet).len(), net.log)
        };
        let (idle, log) = run();
        prop_assert_eq!(idle, 0);
        prop_assert_eq!(run().1, log);
    }
}

fn model_entries(model: &Model) -> Vec<Vec<u8>> {
    model
        .iter()
        .map(|(k, ((c, w), v))| entry(k, *c, w, v.as_deref()))
        .collect()
}

fn entry_bytes(e: &bramble_state::Entry) -> Vec<u8> {
    entry(
        e.key(),
        e.version().counter(),
        e.version().writer().as_bytes(),
        e.value(),
    )
}

/// Where the clocks of the laws below start: 2026-01-01 in milliseconds since the Unix epoch.
const EPOCH: u64 = 1_767_225_600_000;

/// How wrong a clock may be in the laws below: every reading is the true time plus 0 to `SKEW`
/// ms, drawn afresh for each write, so two clocks differ by at most `SKEW` and a clock may step
/// back by as much.
const SKEW: u64 = 250;

proptest! {
    #![proptest_config(config(256))]

    /// **The later write wins.** Of two writes to one key, each acknowledged, the one made later
    /// by the wall clock stands on every node once both have spread, when the writers' clocks
    /// are within [`SKEW`] of each other (every reading any node gave was) and the writes were
    /// made more than `SKEW` ms apart. Whatever each node wrote and heard before, which links
    /// were up, which nodes restarted, and whether the second writer had heard the first write.
    #[test]
    fn the_later_write_by_the_wall_clock_wins(
        history in proptest::collection::vec((0..3usize, 0..8u8, 0..4u8, 0..400u64, 0..=SKEW), 0..40),
        (a, b) in (0..3usize, 0..3usize),
        (ja, jb) in (0..=SKEW, 0..=SKEW),
        apart in (SKEW + 1)..(SKEW + 3_000),
        heard in any::<bool>(),
    ) {
        let mut net = Net::new(3);
        let wall = |net: &Net, jitter: u64| Wall::from_unix_millis(EPOCH + net.now + jitter);
        for &(node, action, k, gap, jitter) in &history {
            net.advance(gap);
            let other = (node + 1) % 3;
            match action {
                0..=3 => {
                    let at = wall(&net, jitter);
                    net.write_at(node, vec![Change::put(vec![b'k', k], vec![action])], at);
                }
                4 => net.connect(node, other),
                5 => net.cut(node, other),
                6 => net.deliver_all(),
                _ => {
                    net.crash(node);
                    net.restart(node);
                }
            }
        }
        let at = wall(&net, ja);
        let first = net.write_at(a, vec![Change::put("doc", "first")], at);
        prop_assert!(matches!(first, Reply::Written(_)), "{first:?}");
        if heard {
            net.connect_all(&[(0, 1), (1, 2), (0, 2)]);
            net.deliver_all();
        }
        net.advance(apart);
        let at = wall(&net, jb);
        let second = net.write_at(b, vec![Change::put("doc", "second")], at);
        prop_assert!(matches!(second, Reply::Written(_)), "{second:?}");
        net.connect_all(&[(0, 1), (1, 2), (0, 2)]);
        net.settle();
        for i in 0..3 {
            let held = net.replica(i).get(b"doc").and_then(|e| e.value().map(<[u8]>::to_vec));
            prop_assert_eq!(held.as_deref(), Some(&b"second"[..]), "node {}", i);
        }
    }

    /// **A write takes its reading, and beats what its node has seen.** A local write's first
    /// counter is the least that is greater than every counter its node holds and at least the
    /// wall reading times 2^16; a reading of [`Wall::MAX`] or more counts as none. The changes of
    /// one write take consecutive counters.
    #[test]
    fn a_write_takes_its_reading_and_beats_what_was_seen(
        steps in proptest::collection::vec((any::<bool>(), gen_entry(), 0..4u8, any::<u64>()), 1..30),
    ) {
        let mut r = lone();
        for (local, g, n, reading) in &steps {
            if !*local {
                feed(&mut r, 1, &[encode(g).0]);
                continue;
            }
            let seen = r.entries().map(|e| e.version().counter()).max().unwrap_or(0);
            // Readings about the ceiling, about now, and anywhere.
            let reading = match reading % 3 {
                0 => Wall::MAX.as_unix_millis() - reading % 2_000 + 1_000,
                1 => EPOCH + reading % 100_000,
                _ => *reading,
            };
            let changes: Vec<Change> = (0..=*n).map(|i| Change::put(vec![b'w', i], "v")).collect();
            let outputs = r.handle(
                Time::from_millis(0),
                Input::Write { changes, wall: Wall::from_unix_millis(reading) },
            );
            let Some(Output::Reply(Reply::Written(versions))) =
                outputs.iter().find(|o| matches!(o, Output::Reply(_)))
            else {
                panic!("{outputs:?}")
            };
            let floor = if reading < Wall::MAX.as_unix_millis() { reading << 16 } else { 0 };
            let first = versions[0].counter();
            prop_assert_eq!(first, (seen + 1).max(floor), "reading {}", reading);
            for (i, v) in versions.iter().enumerate() {
                prop_assert_eq!(v.counter(), first + i as u64);
            }
        }
    }
}
