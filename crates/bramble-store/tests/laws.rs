//! The laws of the store, as property tests on the in-test network of `common` (no delay on
//! links, any interleaving across them).

mod common;

use std::collections::{BTreeMap, BTreeSet};

use bramble_store::{
    ContentType, Health, IndexRecord, Input, List, Listed, ObjectHash, Output, Reply, Store,
};
use common::*;
use proptest::prelude::*;

/// One generated operation: a put (node, key, size seed), a delete (node, key), or a get.
#[derive(Clone, Debug)]
enum Op {
    Put(usize, u8, u16),
    Delete(usize, u8),
    Get(usize, u8),
}

fn op(n: usize) -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (0..n, 0..12u8, 1..3_000u16).prop_map(|(i, k, s)| Op::Put(i, k, s)),
        1 => (0..n, 0..12u8).prop_map(|(i, k)| Op::Delete(i, k)),
        2 => (0..n, 0..12u8).prop_map(|(i, k)| Op::Get(i, k)),
    ]
}

fn run(n: usize, ops: &[Op], noise: Vec<u32>) -> Net {
    let mut net = Net::new(n).with_noise(noise);
    net.connect_all();
    for (step, o) in ops.iter().enumerate() {
        match *o {
            Op::Put(i, k, s) => {
                let bytes = object(&format!("{k}/{s}"), usize::from(s));
                net.put(i, &format!("k{k}"), bytes);
            }
            Op::Delete(i, k) => {
                // A delete of a key its node does not know yet is refused: settle first, so
                // whether it is known does not depend on the order of delivery.
                net.settle();
                net.delete(i, &format!("k{k}"));
            }
            Op::Get(i, k) => {
                net.get(i, &format!("k{k}"));
            }
        }
        // Deliver a little between operations, so they overlap.
        for _ in 0..(step % 7) * 5 {
            net.step();
        }
    }
    net.settle();
    net.advance(net.config.grace + 1);
    net
}

/// The law below's shortest failing input, found once by a merge's checks: the same key and bytes
/// put through boxes 1 and 3, box 3's own put keeping the bytes while its fetch from box 1 was
/// under way, after it had told box 1 it lacked them. Box 1 kept a copy it is not chosen for,
/// through any grace. This store's keeps are answered, so the same noise picks another order
/// here; `examples.rs` pins the order that failed
/// (`a_holder_that_said_it_lacked_an_object_says_it_holds_it_once_its_own_put_keeps_it`).
#[test]
fn the_same_bytes_put_through_two_boxes_end_on_their_chosen_boxes() {
    use Op::Put;
    let ops = [
        Put(0, 1, 1),
        Put(0, 0, 1),
        Put(0, 0, 1),
        Put(1, 6, 2693),
        Put(0, 0, 230),
        Put(0, 0, 167),
        Put(1, 4, 1379),
        Put(0, 0, 1),
        Put(3, 4, 1379),
    ];
    let noise: Vec<u32> = include_str!("cases/two-puts-noise.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .flat_map(str::split_whitespace)
        .map(|n| n.parse().unwrap())
        .collect();
    assert_eq!(noise.len(), 1_698);
    let net = run(4, &ops, noise);
    let expected: BTreeMap<ObjectHash, BTreeSet<usize>> = net
        .current_objects()
        .iter()
        .map(|h| (*h, net.chosen(h)))
        .collect();
    assert_eq!(net.placement(), expected);
}

/// A second failing input of the same law, found while fixing the first, with every pick of
/// delivery the first: box 0 puts the bytes and offers them to their holders, boxes 1 and 2, which
/// lack them and say so; the key is overwritten (the holders forget the object, and what they
/// told box 0 with it, while box 0 keeps its copy through the grace period), then put again with
/// the same bytes through box 1. Box 0 counted both holders as lacking it for ever.
#[test]
fn bytes_put_again_after_an_overwrite_end_on_their_chosen_boxes() {
    use Op::Put;
    let ops = [
        Put(1, 0, 1),
        Put(0, 0, 978),
        Put(0, 0, 1),
        Put(0, 0, 1),
        Put(0, 0, 1161),
        Put(0, 0, 3),
        Put(0, 0, 1),
        Put(0, 0, 153),
        Put(0, 0, 1),
        Put(0, 7, 98),
        Put(0, 0, 2),
        Put(0, 0, 28),
        Put(0, 0, 2266),
        Put(0, 0, 4),
        Put(0, 0, 710),
        Put(0, 0, 1),
        Put(0, 0, 1),
        Put(1, 0, 710),
    ];
    let net = run(4, &ops, Vec::new());
    let expected: BTreeMap<ObjectHash, BTreeSet<usize>> = net
        .current_objects()
        .iter()
        .map(|h| (*h, net.chosen(h)))
        .collect();
    assert_eq!(net.placement(), expected);
}

proptest! {
    #![proptest_config(config(48))]

    /// Whatever order messages arrive in, once everything is delivered and the grace period
    /// has passed, every current object is held by exactly its chosen boxes, the same ones
    /// for every order, and nothing else is held anywhere. (Index versions here follow the
    /// order the writes were made in, so both runs end with the same index.)
    #[test]
    fn any_delivery_order_gives_the_same_final_placement(
        ops in proptest::collection::vec(op(4), 1..25),
        a in proptest::collection::vec(any::<u32>(), 0..3_000),
        b in proptest::collection::vec(any::<u32>(), 0..3_000),
    ) {
        let x = run(4, &ops, a);
        let y = run(4, &ops, b);
        let current = x.current_objects();
        prop_assert_eq!(&current, &y.current_objects());
        let expected: BTreeMap<ObjectHash, BTreeSet<usize>> =
            current.iter().map(|h| (*h, x.chosen(h))).collect();
        prop_assert_eq!(&x.placement(), &expected);
        prop_assert_eq!(&y.placement(), &expected);
    }

    /// A get never returns bytes that do not hash to the index's entry: not even when disks
    /// change bytes without saying so, and whatever the order of delivery.
    #[test]
    fn a_get_never_returns_bytes_that_do_not_hash_to_the_index_entry(
        ops in proptest::collection::vec(op(3), 1..20),
        rot in proptest::collection::vec((0..3usize, any::<u16>()), 0..6),
        reads in proptest::collection::vec((0..3usize, 0..12u8), 1..12),
        noise in proptest::collection::vec(any::<u32>(), 0..2_000),
    ) {
        let mut net = run(3, &ops, noise);
        for (i, at) in rot {
            if let Some(bytes) = net.slots[i].disk.values_mut().next() {
                let at = usize::from(at) % bytes.len();
                bytes[at] ^= 0x40;
            }
        }
        for (i, k) in reads {
            let key = format!("k{k}");
            let named = net.current(i, &key);
            match net.read(i, &key) {
                Reply::Found { hash, bytes, .. } => {
                    prop_assert_eq!(Some(hash), named);
                    prop_assert_eq!(ObjectHash::from_bytes(sha256(&bytes)), hash);
                }
                Reply::NotFound => prop_assert_eq!(named, None),
                Reply::Unavailable(hash) => prop_assert_eq!(Some(hash), named),
                other => prop_assert!(false, "unexpected reply {other:?}"),
            }
        }
    }

    /// Arbitrary bytes from a member peer never panic, and bytes that do not decode change
    /// nothing: no output, and the store behaves afterwards exactly as one that never saw them.
    #[test]
    fn bad_bytes_change_nothing(
        ops in proptest::collection::vec(op(3), 0..10),
        junk in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..200), 1..20),
        flips in proptest::collection::vec((any::<u16>(), any::<u8>()), 1..20),
    ) {
        let mut net = run(3, &ops, Vec::new());
        let peer = net.slots[1].id;
        let hash = *net.placement().keys().next().unwrap_or(&ObjectHash::from_bytes([7; 32]));
        // Valid messages of every kind, to corrupt one byte at a time.
        let valid_ones = [
            offer(&[*hash.as_bytes()]),
            status(&[(*hash.as_bytes(), true)]),
            fetch(&[(*hash.as_bytes(), 0, 100)]),
            data(&[(*hash.as_bytes(), 0, Some(&[1, 2, 3]))]),
        ];
        let mut inputs: Vec<Vec<u8>> = junk;
        for (k, (at, x)) in flips.into_iter().enumerate() {
            let mut m = valid_ones[k % valid_ones.len()].clone();
            let at = usize::from(at) % m.len();
            m[at] ^= x.max(1);
            inputs.push(m);
        }
        for bytes in inputs {
            let before = net.slots[0].store.clone().unwrap();
            let out = net.slots[0].store.as_mut().unwrap().handle(
                bramble_state::Time::from_millis(net.now),
                Input::Message { peer, bytes: bytes.clone() },
            );
            if valid(&bytes) {
                continue;
            }
            prop_assert!(out.is_empty(), "{:?}", out);
            let after = net.slots[0].store.clone().unwrap();
            prop_assert_eq!(probe(before, &net), probe(after, &net));
        }
    }

    /// Decision 0063, the surplus copy. A box that is only `suspect` moves nothing, however
    /// long. A box reported `down` is covered at once: with no time passing, every current
    /// object has `copies` copies on the running boxes again, each made by at most one new copy
    /// (one fetch of the object), none of an object the box was not chosen for, and no object
    /// has fewer copies on running boxes at any step on the way than when the box went. When
    /// the box comes back with its disk, the surplus copies go, and placement is the chosen
    /// boxes again.
    #[test]
    fn a_box_reported_down_is_covered_at_once_and_its_surplus_goes_when_it_returns(
        ops in proptest::collection::vec(op(5), 1..20),
        victim in 0..5usize,
        suspect_for in 0..60_000u64,
        noise in proptest::collection::vec(any::<u32>(), 0..2_000),
    ) {
        let mut net = run(5, &ops, noise);
        let copies = usize::from(net.config.copies);
        let current = net.current_objects();
        let before = net.placement();
        let gone = net.slots[victim].id;
        let others: Vec<usize> = (0..5).filter(|&i| i != victim).collect();
        net.crash(victim);
        let tell = |net: &mut Net, health| {
            for &i in &others {
                net.apply(i, Input::Health { node: gone, health });
            }
        };
        tell(&mut net, Health::Suspect);
        net.advance(suspect_for);
        prop_assert_eq!(&net.placement(), &before, "a suspect box moved copies");

        let live = |net: &Net, h: &ObjectHash| -> BTreeSet<usize> {
            net.placement().get(h).map(|s| s.iter().copied().filter(|&i| i != victim).collect())
                .unwrap_or_default()
        };
        let at_report: BTreeMap<ObjectHash, usize> =
            current.iter().map(|h| (*h, live(&net, h).len())).collect();
        tell(&mut net, Health::Down);
        // Reports of one instant are taken together, once it has passed.
        net.now += 1;
        for &i in &others {
            net.apply(i, Input::Tick);
        }
        while net.step() {
            for h in &current {
                prop_assert!(live(&net, h).len() >= at_report[h], "{:?} lost a copy on the way", h);
            }
        }
        for h in &current {
            let was: BTreeSet<usize> = before.get(h).cloned().unwrap_or_default();
            let now = live(&net, h);
            prop_assert!(now.len() >= copies, "{:?} has {} copies on running boxes", h, now.len());
            let new = now.difference(&was).count();
            if was.contains(&victim) {
                prop_assert!(new <= 1, "{:?} was copied {} times", h, new);
            } else {
                prop_assert_eq!(new, 0, "{:?} was copied, though the box did not hold it", h);
            }
        }

        net.boot(victim);
        tell(&mut net, Health::Up);
        net.connect_all();
        net.settle();
        net.advance(net.config.grace + 1);
        let expected: BTreeMap<ObjectHash, BTreeSet<usize>> =
            current.iter().map(|h| (*h, net.chosen(h))).collect();
        prop_assert_eq!(&net.placement(), &expected);
    }

    /// Decision 0063: a box that hears every other member `down` at once (it slept, and its own
    /// view is what is stale), and later every one `up` again at once, copies nothing and sends
    /// no object bytes, whenever before the stand-in (which is decision 0029's, and unchanged)
    /// it hears them again.
    #[test]
    fn a_box_that_hears_every_member_down_at_once_copies_nothing(
        ops in proptest::collection::vec(op(5), 1..20),
        sleeper in 0..5usize,
        gap in 1..30_000u64,
        noise in proptest::collection::vec(any::<u32>(), 0..2_000),
    ) {
        let mut net = run(5, &ops, noise);
        let before = net.placement();
        let logged = net.log.len();
        let ids = net.ids();
        let tell = |net: &mut Net, health| {
            for (j, id) in ids.iter().enumerate() {
                if j != sleeper {
                    net.apply(sleeper, Input::Health { node: *id, health });
                }
            }
        };
        tell(&mut net, Health::Down);
        net.advance(gap);
        tell(&mut net, Health::Up);
        net.advance(net.config.grace + 1);
        prop_assert_eq!(&net.placement(), &before);
        let data = net.log[logged..].iter().filter(|(_, b)| b.get(1) == Some(&4)).count();
        prop_assert_eq!(data, 0, "object bytes moved");
    }
}

/// What a store does from here on with a fixed set of inputs: the same for two stores in the
/// same state.
fn probe(mut store: bramble_store::Store, net: &Net) -> Vec<Output> {
    let t = bramble_state::Time::from_millis(net.now);
    let mut out = Vec::new();
    for (i, slot) in net.slots.iter().enumerate().skip(1) {
        out.extend(store.handle(t, Input::PeerDown(slot.id)));
        out.extend(store.handle(t, Input::PeerUp(slot.id)));
        let hashes: Vec<[u8; 32]> = net.placement().keys().map(|h| *h.as_bytes()).collect();
        if !hashes.is_empty() {
            out.extend(store.handle(
                t,
                Input::Message {
                    peer: slot.id,
                    bytes: offer(&hashes),
                },
            ));
        }
        let _ = i;
    }
    for k in 0..12 {
        out.extend(store.handle(
            t,
            Input::Get {
                request: 1_000 + k,
                key: format!("k{k}").into_bytes(),
            },
        ));
    }
    out.extend(store.handle(
        bramble_state::Time::from_millis(net.now + 100_000),
        Input::Tick,
    ));
    out
}

/// The answer to a fetch never carries bytes the box does not hold, and the cost of an answer
/// never passes one message.
#[test]
fn a_fetch_beyond_the_object_is_answered_missing() {
    let mut net = Net::new(2);
    net.connect_all();
    let bytes = object("x", 1_000);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "x", bytes);
    net.settle();
    let peer = net.slots[1].id;
    let mut out = net.slots[0].store.as_mut().unwrap().handle(
        bramble_state::Time::from_millis(0),
        Input::Message {
            peer,
            bytes: fetch(&[(*hash.as_bytes(), 1_000, 10), ([9; 32], 0, 10)]),
        },
    );
    // No reads are needed: both pieces are missing.
    assert_eq!(out.len(), 1);
    let Output::Send { bytes, .. } = out.remove(0) else {
        panic!("expected a send");
    };
    assert_eq!(
        bytes,
        data(&[(*hash.as_bytes(), 1_000, None), ([9; 32], 0, None)])
    );
}

// ---- The index entry and listing. ----

/// A store with no peers that has taken `records` (map key, value) as its index.
fn indexed(records: Vec<(Vec<u8>, Vec<u8>)>) -> Store {
    let id = id_of(0);
    let t = bramble_state::Time::from_millis(0);
    let mut store = Store::boot(bramble_store::Config::default(), id, Vec::new(), t).unwrap();
    let records = records
        .into_iter()
        .map(|(key, value)| IndexRecord {
            key,
            value: Some(value),
            writer: id,
        })
        .collect();
    store.handle(t, Input::Index(records));
    store
}

/// What `store` names under `key`: hash, size and content type.
fn stat(store: &mut Store, key: &[u8]) -> Option<([u8; 32], u64, String)> {
    let t = bramble_state::Time::from_millis(0);
    let out = store.handle(
        t,
        Input::Stat {
            request: 9,
            key: key.to_vec(),
        },
    );
    match out.as_slice() {
        [
            Output::Reply {
                reply: Reply::Named(n),
                ..
            },
        ] => Some((
            *n.hash.as_bytes(),
            n.size,
            n.content_type.as_str().to_owned(),
        )),
        [
            Output::Reply {
                reply: Reply::NotFound,
                ..
            },
        ] => None,
        other => panic!("{other:?}"),
    }
}

/// Content types the document allows, of many shapes.
fn content_type() -> impl Strategy<Value = String> {
    concat!(
        "[a-zA-Z0-9!#$%&'*+.^_`|~-]{1,12}/[a-zA-Z0-9!#$%&'*+.^_`|~-]{1,20}",
        "( {0,2}; {0,2}[a-z0-9-]{1,8}=([a-zA-Z0-9.-]{1,10}|\"[a-zA-Z0-9 ,;/=]{0,8}\")){0,3}"
    )
}

/// Fields after the content type: tags strictly ascending, any bytes.
fn fields() -> impl Strategy<Value = Vec<(u8, Vec<u8>)>> {
    proptest::collection::btree_map(
        any::<u8>(),
        proptest::collection::vec(any::<u8>(), 0..20),
        0..4,
    )
    .prop_map(|m| m.into_iter().collect())
}

/// Keys from a small alphabet with `/`, so that delimiters group them.
fn keys() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set("[ab/]{1,6}", 0..40)
}

/// The kind of the `n`th key of a test index.
fn kind_of(n: usize) -> &'static str {
    if n.is_multiple_of(2) {
        "text/plain"
    } else {
        "image/png"
    }
}

/// A listing as the document defines it: the keys under `prefix`, each rolled up at the first
/// `delimiter` after the prefix, in byte order, each once.
fn model(keys: &BTreeSet<String>, prefix: &str, delimiter: Option<&str>) -> Vec<Vec<u8>> {
    let mut out: BTreeSet<Vec<u8>> = BTreeSet::new();
    for k in keys.iter().filter(|k| k.starts_with(prefix)) {
        let rest = &k[prefix.len()..];
        match delimiter.and_then(|d| rest.find(d).map(|i| i + d.len())) {
            Some(end) => out.insert(k.as_bytes()[..prefix.len() + end].to_vec()),
            None => out.insert(k.as_bytes().to_vec()),
        };
    }
    out.into_iter().collect()
}

proptest! {
    #![proptest_config(config(256))]

    /// A content type is taken exactly when the document's grammar allows it, and kept as given.
    #[test]
    fn a_content_type_is_taken_exactly_when_the_document_allows_it(
        text in prop_oneof![content_type(), "[ -~]{0,40}", "\\PC{0,20}"],
    ) {
        let taken = ContentType::new(&text);
        prop_assert_eq!(taken.is_ok(), valid_content_type(text.as_bytes()), "{:?}", text);
        if let Ok(kind) = taken {
            prop_assert_eq!(kind.as_str(), text.as_str());
        }
    }

    /// Round trip: a value with any hash, size, content type and fields is read back as its
    /// hash, size and type; and a put writes exactly the document's value, which another store
    /// reads back.
    #[test]
    fn an_index_entry_round_trips(
        hash in any::<[u8; 32]>(),
        size in 0..=(1u32 << 20),
        big in (1u64 << 20) + 1..=u64::MAX,
        root in any::<[u8; 32]>(),
        kind in content_type(),
        fields in fields(),
        bytes in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let refs: Vec<(u8, &[u8])> = fields.iter().map(|(t, b)| (*t, b.as_slice())).collect();
        let value = index_value_with(&hash, size, &kind, &refs);
        let mut store = indexed(vec![(b"store/k".to_vec(), value)]);
        prop_assert_eq!(stat(&mut store, b"k"), Some((hash, u64::from(size), kind.clone())));
        let value = index_value_v3(&hash, big, &root, &kind);
        let mut store = indexed(vec![(b"store/k".to_vec(), value)]);
        prop_assert_eq!(stat(&mut store, b"k"), Some((hash, big, kind.clone())));

        let mut net = Net::new(1);
        net.put_typed(0, "k", bytes.clone(), &kind);
        net.settle();
        let written = net.slots[0].map.values().next().unwrap().1.clone().unwrap();
        let h = sha256(&bytes);
        prop_assert_eq!(&written, &index_value(&h, bytes.len() as u32, &kind));
        let mut other = indexed(vec![(b"store/k".to_vec(), written)]);
        prop_assert_eq!(stat(&mut other, b"k"), Some((h, bytes.len() as u64, kind)));
    }

    /// Strict decoding: any bytes, and any change, cut or extension of a valid value, are read
    /// as exactly what the document's reader makes of them, or as no entry; never a panic.
    #[test]
    fn an_index_entry_is_read_as_the_document_reads_it(
        hash in any::<[u8; 32]>(),
        kind in content_type(),
        fields in fields(),
        flip in (any::<u16>(), 1..=255u8),
        cut in any::<u16>(),
        junk in proptest::collection::vec(any::<u8>(), 0..120),
        chunked in any::<bool>(),
    ) {
        let refs: Vec<(u8, &[u8])> = fields.iter().map(|(t, b)| (*t, b.as_slice())).collect();
        let valid = if chunked {
            index_value_v3(&hash, (1 << 20) + 100, &hash, &kind)
        } else {
            index_value_with(&hash, 100, &kind, &refs)
        };
        let mut flipped = valid.clone();
        let at = usize::from(flip.0) % flipped.len();
        flipped[at] ^= flip.1;
        let short = valid[..usize::from(cut) % valid.len()].to_vec();
        let mut long = valid.clone();
        long.push(0);
        for value in [valid, flipped, short, long, junk] {
            let expected = read_index_value(&value);
            let mut store = indexed(vec![(b"store/k".to_vec(), value)]);
            prop_assert_eq!(stat(&mut store, b"k"), expected);
        }
    }

    /// Pages cover every key under the prefix exactly once, in order, whatever the page size;
    /// a delimiter rolls keys up as S3 does; every object carries its entry's hash, size and
    /// content type; and the last page, and only it, says there is no more.
    #[test]
    fn pages_cover_every_key_once_in_order(
        keys in keys(),
        prefix in "[ab/]{0,2}",
        delimiter in proptest::option::of(prop_oneof![Just("/"), Just("a"), Just("b/")]),
        limit in 1..8u16,
    ) {
        let records = keys
            .iter()
            .enumerate()
            .map(|(n, k)| {
                let value = index_value(&sha256(k.as_bytes()), n as u32, kind_of(n));
                ([b"store/".as_slice(), k.as_bytes()].concat(), value)
            })
            .collect();
        let mut store = indexed(records);
        let mut list = List {
            prefix: prefix.as_bytes().to_vec(),
            delimiter: delimiter.map(|d| d.as_bytes().to_vec()),
            from: Vec::new(),
            limit,
        };
        let mut seen = Vec::new();
        let mut pages = 0;
        loop {
            pages += 1;
            prop_assert!(pages <= keys.len() + 1, "no progress");
            let page = store.list(&list).unwrap();
            prop_assert!(page.entries.len() <= usize::from(limit));
            for entry in &page.entries {
                if let Listed::Object { key, named } = entry {
                    let n = keys.iter().position(|k| k.as_bytes() == key.as_slice()).unwrap();
                    prop_assert_eq!(named.hash.as_bytes(), &sha256(key));
                    prop_assert_eq!(named.size, n as u64);
                    prop_assert_eq!(named.content_type.as_str(), kind_of(n));
                }
                seen.push(entry.key().to_vec());
            }
            match page.next {
                Some(next) => {
                    prop_assert_eq!(page.entries.len(), usize::from(limit));
                    list.from = next;
                }
                None => break,
            }
        }
        prop_assert_eq!(seen, model(&keys, &prefix, delimiter));
        // The same page through the machine's input.
        let first = List { from: Vec::new(), ..list };
        let expected = store.list(&first).unwrap();
        let out = store.handle(
            bramble_state::Time::from_millis(0),
            Input::List { request: 1, list: first },
        );
        prop_assert_eq!(
            out,
            vec![Output::Reply { request: 1, reply: Reply::Listed(expected) }]
        );
    }

    /// Any listing request, in range or not, is answered at once, within its page size, and
    /// never panics.
    #[test]
    fn any_listing_is_answered(
        keys in keys(),
        prefix in proptest::collection::vec(any::<u8>(), 0..300),
        delimiter in proptest::option::of(proptest::collection::vec(any::<u8>(), 0..40)),
        from in proptest::collection::vec(any::<u8>(), 0..300),
        limit in any::<u16>(),
    ) {
        let records = keys
            .iter()
            .map(|k| {
                let value = index_value(&[1; 32], 1, "a/b");
                ([b"store/".as_slice(), k.as_bytes()].concat(), value)
            })
            .collect();
        let mut store = indexed(records);
        let list = List { prefix, delimiter, from, limit };
        let out = store.handle(
            bramble_state::Time::from_millis(0),
            Input::List { request: 1, list: list.clone() },
        );
        prop_assert_eq!(out.len(), 1);
        match store.list(&list) {
            Ok(page) => prop_assert!(page.entries.len() <= usize::from(limit)),
            Err(e) => prop_assert_eq!(e, bramble_store::Error::List),
        }
    }
}
