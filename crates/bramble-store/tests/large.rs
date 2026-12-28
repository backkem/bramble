//! Objects of more than one chunk (decision 0072), on the in-test network of `common`: put and
//! read whole across boxes, held as their files on `copies` boxes, a put cut off, a box that
//! cannot hold, and a mesh with no room. Laws over random interleavings close the file.

mod common;

use bramble_store::{CHUNK, Config, ContentType, Event, Input, ObjectHash, Reply, Shortage};
use common::*;
use proptest::prelude::*;

const MIB: usize = 1 << 20;

fn events(net: &Net, pick: impl Fn(&Event) -> bool) -> Vec<(usize, Event)> {
    net.events
        .iter()
        .filter(|(_, e)| pick(e))
        .cloned()
        .collect()
}

fn found(reply: &Reply) -> bool {
    matches!(reply, Reply::End | Reply::Found { .. })
}

#[test]
fn a_large_object_is_put_through_one_box_and_read_through_another() {
    let mut net = Net::new(4);
    net.connect_all();
    let bytes = object("film", 3 * MIB + 12_345);
    let hash = ObjectHash::of(&bytes);
    let request = net.put(0, "film", bytes.clone());
    net.settle();
    assert_eq!(net.reply(request), Some(&Reply::Stored(hash)));
    assert!(net.safe().contains(&hash));
    // Its files are on exactly its holders: the chosen boxes, by the object's whole hash.
    assert_eq!(net.whole_on(&bytes), net.chosen(&hash));
    let (files, root) = files_of(&bytes);
    assert_eq!(files.len(), 5, "four chunks and one list");
    assert!(root.is_some());
    for i in 0..4 {
        let (reply, got) = net.read_all(i, "film");
        assert_eq!(reply, Reply::End, "box {i}");
        assert_eq!(got, bytes, "box {i}");
    }
    // What the index names: the whole object's hash and size, read by the document's rules.
    assert_eq!(
        net.entries(0),
        vec![(
            b"film".to_vec(),
            hash,
            bytes.len() as u64,
            ContentType::DEFAULT.to_owned()
        )]
    );
}

#[test]
fn a_put_in_pieces_is_the_same_as_a_put_whole() {
    let mut net = Net::new(3);
    net.connect_all();
    let bytes = object("pieces", 2 * MIB + 7);
    let hash = ObjectHash::of(&bytes);
    net.apply(
        0,
        Input::PutStart {
            request: 900,
            key: b"pieces".to_vec(),
            size: bytes.len() as u64,
            content_type: ContentType::default(),
            hash,
        },
    );
    for piece in bytes.chunks(65_536 + 3) {
        net.apply(
            0,
            Input::PutBytes {
                request: 900,
                bytes: piece.to_vec(),
            },
        );
    }
    net.settle();
    assert_eq!(net.reply(900), Some(&Reply::Stored(hash)));
    assert!(net.safe().contains(&hash));
    assert_eq!(net.read_all(2, "pieces").1, bytes);
}

#[test]
fn objects_that_share_chunks_share_their_files_and_a_delete_keeps_the_other_whole() {
    let mut net = Net::new(2);
    net.connect_all();
    // Two versions of a file that differ only in their last chunk.
    let first = object("log", 3 * MIB);
    let mut second = first.clone();
    second.extend_from_slice(b"one more line");
    net.put(0, "v1", first.clone());
    net.put(0, "v2", second.clone());
    net.settle();
    let shared = files_of(&first)
        .0
        .keys()
        .filter(|f| files_of(&second).0.contains_key(f))
        .count();
    assert_eq!(shared, 3, "the three whole chunks");
    net.delete(0, "v1");
    net.advance(Config::default().grace + 1);
    for i in 0..2 {
        assert_eq!(net.read_all(i, "v2").1, second);
        assert!(net.whole_on(&second).contains(&i));
    }
    // Nothing of the first is left but what the second names.
    let (second_files, _) = files_of(&second);
    for slot in &net.slots {
        assert!(slot.disk.keys().all(|f| second_files.contains_key(f)));
    }
}

#[test]
fn a_put_cut_off_leaves_nothing_named_and_its_chunks_go() {
    let mut net = Net::new(2);
    net.connect_all();
    let bytes = object("cut", 3 * MIB);
    let hash = ObjectHash::of(&bytes);
    let start = |request| Input::PutStart {
        request,
        key: b"cut".to_vec(),
        size: bytes.len() as u64,
        content_type: ContentType::default(),
        hash,
    };
    net.apply(0, start(7));
    net.apply(
        0,
        Input::PutBytes {
            request: 7,
            bytes: bytes[..2 * MIB + 5].to_vec(),
        },
    );
    net.settle();
    assert_eq!(net.slots[0].disk.len(), 2, "two chunks kept");
    // The client goes: what the put kept is let go at once.
    net.apply(0, Input::PutAbort { request: 7 });
    net.settle();
    assert!(net.slots[0].disk.is_empty());
    assert_eq!(net.reply(7), None, "an abort is not answered");
    assert_eq!(net.stat(1, "cut"), Reply::NotFound);

    // The box loses power half way: at boot its chunks are named by nothing, and go after the
    // grace period.
    net.apply(0, start(8));
    net.apply(
        0,
        Input::PutBytes {
            request: 8,
            bytes: bytes[..2 * MIB].to_vec(),
        },
    );
    net.settle();
    net.crash(0);
    net.boot(0);
    net.connect_all();
    net.settle();
    assert_eq!(net.slots[0].disk.len(), 2);
    net.advance(Config::default().grace + 1);
    assert!(net.slots[0].disk.is_empty());
    assert!(net.slots[1].disk.is_empty());
}

#[test]
fn a_box_that_restarts_reads_its_trees_back_and_holds_what_it_held() {
    let mut net = Net::new(3);
    net.connect_all();
    let bytes = object("kept", 2 * MIB + 1);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "kept", bytes.clone());
    net.settle();
    let holders = net.whole_on(&bytes);
    let h = *holders.iter().next().unwrap();
    net.events.clear();
    net.crash(h);
    net.boot(h);
    net.connect_all();
    net.advance(Config::default().grace + 1);
    assert!(net.store(h).holds(&hash));
    assert_eq!(net.whole_on(&bytes), holders);
    // Nothing was dropped or copied: the files read back were the object's.
    assert_eq!(
        events(&net, |e| matches!(
            e,
            Event::Dropped(_) | Event::Replicated(_)
        )),
        vec![]
    );
}

#[test]
fn a_holder_whose_disk_is_full_refuses_and_the_next_member_takes_the_copy() {
    let mut net = Net::new(4);
    let bytes = object("big", 3 * MIB);
    let hash = ObjectHash::of(&bytes);
    let ids = net.ids();
    let ranked = ranked(&hash, &ids);
    let index = |id| ids.iter().position(|i| *i == id).unwrap();
    // The first chosen box has room for one chunk only; the putter is the last in the ranking.
    let small = index(ranked[0]);
    let putter = index(ranked[3]);
    net.slots[small].quota = Some(CHUNK as u64 + 10);
    net.connect_all();
    let request = net.put(putter, "big", bytes.clone());
    net.settle();
    assert_eq!(net.reply(request), Some(&Reply::Stored(hash)));
    assert_eq!(
        events(&net, |e| matches!(e, Event::Refused(_))),
        vec![(small, Event::Refused(hash))],
        "refused once"
    );
    // The object reaches `copies` boxes that took it, and is safe; the small disk holds none of
    // it.
    let expected: std::collections::BTreeSet<usize> =
        [index(ranked[1]), index(ranked[2])].into_iter().collect();
    assert_eq!(net.whole_on(&bytes), expected);
    assert!(net.safe().contains(&hash));
    assert!(net.slots[small].disk.is_empty());
    assert!(events(&net, |e| matches!(e, Event::Short { .. })).is_empty());
    assert_eq!(net.read_all(small, "big").1, bytes, "it still reads it");
}

#[test]
fn a_mesh_where_no_member_but_the_putter_has_room_says_the_put_is_short() {
    let mut net = Net::new(3);
    for i in 1..3 {
        net.slots[i].quota = Some(MIB as u64 / 2);
    }
    net.connect_all();
    let bytes = object("huge", 2 * MIB + 3);
    let hash = ObjectHash::of(&bytes);
    let request = net.put(0, "huge", bytes.clone());
    net.settle();
    assert_eq!(net.reply(request), Some(&Reply::Stored(hash)));
    assert!(!net.safe().contains(&hash));
    assert_eq!(
        events(&net, |e| matches!(e, Event::Short { .. })),
        vec![(
            0,
            Event::Short {
                key: b"huge".to_vec(),
                hash,
                of: Shortage::Room,
            }
        )]
    );
    // The putter keeps its copy: it is the only one.
    assert_eq!(net.whole_on(&bytes), [0].into_iter().collect());
}

#[test]
fn a_refusal_is_withdrawn_once_as_many_bytes_are_freed_and_the_copy_is_taken() {
    let mut net = Net::new(2);
    net.slots[1].quota = Some(3 * MIB as u64);
    net.connect_all();
    // An old object fills most of box 1.
    let old = object("old", 2 * MIB + MIB / 2);
    net.put(0, "old", old.clone());
    net.settle();
    assert_eq!(net.whole_on(&old).len(), 2);
    let bytes = object("new", 2 * MIB + 3);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "new", bytes.clone());
    net.settle();
    assert_eq!(
        events(&net, |e| matches!(
            e,
            Event::Refused(_) | Event::Short { .. }
        )),
        vec![
            (1, Event::Refused(hash)),
            (
                0,
                Event::Short {
                    key: b"new".to_vec(),
                    hash,
                    of: Shortage::Room,
                }
            )
        ]
    );
    // Deleting the old object frees more than box 1 was short by: it withdraws its refusal,
    // takes the copy, and the put is safe after all.
    net.delete(0, "old");
    net.advance(Config::default().grace + 1);
    assert!(net.safe().contains(&hash));
    assert_eq!(net.whole_on(&bytes).len(), 2);
}

#[test]
fn a_put_that_does_not_fit_the_box_that_takes_it_is_refused() {
    let mut net = Net::new(2);
    net.slots[0].quota = Some(MIB as u64);
    net.connect_all();
    let request = net.put(0, "x", object("x", 2 * MIB));
    net.settle();
    assert_eq!(
        net.reply(request),
        Some(&Reply::Refused(bramble_store::Error::Full))
    );
    assert!(net.slots[0].disk.is_empty(), "what it kept is let go");
    assert_eq!(net.stat(1, "x"), Reply::NotFound);
}

#[test]
fn a_get_reads_from_the_other_holder_when_one_is_gone() {
    let mut net = Net::new(3);
    net.connect_all();
    let bytes = object("two", 2 * MIB + 77);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "two", bytes.clone());
    net.settle();
    let holders: Vec<usize> = net.whole_on(&bytes).into_iter().collect();
    let reader = (0..3).find(|i| !holders.contains(i)).unwrap();
    net.crash(holders[0]);
    let (reply, got) = net.read_all(reader, "two");
    assert_eq!(reply, Reply::End);
    assert_eq!(ObjectHash::of(&got), hash);
    // With both holders gone, nothing can be had: unavailable before any byte.
    net.crash(holders[1]);
    let (reply, got) = net.read_all(reader, "two");
    assert_eq!(reply, Reply::Unavailable(hash));
    assert!(got.is_empty());
}

#[test]
fn a_get_cut_off_half_way_ends_short_and_never_hands_out_the_last_chunk() {
    let bytes = object("half", 3 * MIB);
    // A third box reads, asking for each part by hand; its source goes after the first.
    let mut net3 = Net::new(3);
    net3.connect_all();
    net3.put(0, "half", bytes.clone());
    net3.settle();
    let holders: Vec<usize> = net3.whole_on(&bytes).into_iter().collect();
    let reader = (0..3).find(|i| !holders.contains(i)).unwrap();
    let request = 4_242;
    net3.held_back.insert(request);
    net3.apply(
        reader,
        Input::Get {
            request,
            key: b"half".to_vec(),
        },
    );
    net3.settle();
    assert!(matches!(net3.reply(request), Some(Reply::Head(_))));
    assert_eq!(net3.parts[&request].len(), MIB);
    for h in &holders {
        net3.crash(*h);
    }
    net3.apply(reader, Input::GetMore { request });
    net3.settle();
    assert_eq!(net3.reply(request), Some(&Reply::Cut));
    assert!(net3.parts[&request].len() < bytes.len());
}

#[test]
fn a_box_holds_no_more_object_bytes_than_its_bound() {
    // Every call, on every box, while a 6 MiB object is put, copied and read three times over.
    let mut net = Net::new(3);
    net.connect_all();
    let bytes = object("bound", 6 * MIB);
    net.put(0, "bound", bytes.clone());
    let mut most = 0;
    while net.step() {
        for i in 0..3 {
            most = most.max(net.store(i).buffered());
        }
    }
    for i in 0..3 {
        let request = net.get(i, "bound");
        while net.step() {
            for j in 0..3 {
                most = most.max(net.store(j).buffered());
            }
        }
        assert_eq!(net.parts[&request], bytes);
    }
    // One chunk of a put, one file fetched per copy: far under the object.
    assert!(most <= 2 * CHUNK as u64, "{most} bytes buffered");
}

proptest! {
    #![proptest_config(config(12))]

    /// Whatever the order of delivery, a large object put on any box ends whole on its chosen
    /// boxes, safe, read back byte for byte on every box, and no box keeps a file of it beyond
    /// its holders.
    #[test]
    fn a_large_object_settles_on_its_holders_in_any_order(
        size in (MIB + 1)..(2 * MIB + 4_000),
        putter in 0usize..3,
        noise in proptest::collection::vec(any::<u32>(), 0..3_000),
    ) {
        let mut net = Net::new(3).with_noise(noise);
        net.connect_all();
        let bytes = object("law", size);
        let hash = ObjectHash::of(&bytes);
        net.put(putter, "law", bytes.clone());
        net.settle();
        prop_assert!(net.safe().contains(&hash));
        prop_assert_eq!(net.whole_on(&bytes), net.chosen(&hash));
        let (files, _) = files_of(&bytes);
        for (i, slot) in net.slots.iter().enumerate() {
            let has_any = slot.disk.keys().any(|f| files.contains_key(f));
            prop_assert_eq!(has_any, net.chosen(&hash).contains(&i));
        }
        for i in 0..3 {
            let (reply, got) = net.read_all(i, "law");
            prop_assert!(found(&reply));
            prop_assert_eq!(&got, &bytes);
        }
    }

    /// A box that loses power at any point of a large put or of its copies holds, after boot and
    /// the grace period, the object whole or nothing of it beyond what its holders keep.
    #[test]
    fn a_power_loss_leaves_an_object_whole_or_gone(
        steps in 0usize..400,
        victim in 0usize..3,
        noise in proptest::collection::vec(any::<u32>(), 0..1_000),
    ) {
        let mut net = Net::new(3).with_noise(noise);
        net.keep_later = true;
        net.connect_all();
        let bytes = object("loss", 2 * MIB + 9);
        let hash = ObjectHash::of(&bytes);
        let request = net.put(0, "loss", bytes.clone());
        for _ in 0..steps {
            if !net.step() {
                break;
            }
        }
        net.crash(victim);
        net.boot(victim);
        net.connect_all();
        net.advance(Config::default().grace + 1);
        net.advance(Config::default().grace + 1);
        let named = net.current(0, "loss").is_some() || net.current(1, "loss").is_some();
        let (files, _) = files_of(&bytes);
        if named {
            // Stored somewhere: it ends on its holders, every one of them whole.
            prop_assert_eq!(net.whole_on(&bytes), net.chosen(&hash));
        } else {
            prop_assert!(matches!(net.reply(request), None | Some(Reply::Refused(_))));
            for slot in &net.slots {
                prop_assert!(slot.disk.keys().all(|f| !files.contains_key(f)));
            }
        }
    }
}

/// A copy with no source yet (the box linked first to one that lacks the object) waits, and
/// goes on once a holder links: a fill that stalled is taken up again, as a copy of one chunk is.
#[test]
fn a_copy_that_found_no_source_goes_on_when_a_holder_links() {
    let mut net = Net::new(3);
    net.connect_all();
    let bytes = object("wait", 3 * MIB + 5);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "wait", bytes.clone());
    net.settle();
    let holders: Vec<usize> = net.whole_on(&bytes).into_iter().collect();
    let other = (0..3).find(|i| !holders.contains(i)).unwrap();
    let (lost, kept) = (holders[0], holders[1]);
    net.crash(lost);
    net.slots[lost].disk.clear();
    net.boot(lost);
    net.events.clear();
    net.connect(lost, other);
    net.settle();
    assert!(
        events(&net, |e| *e == Event::Unavailable(hash))
            .iter()
            .any(|(i, _)| *i == lost),
        "no source at first"
    );
    assert!(!net.whole_on(&bytes).contains(&lost));
    net.connect(lost, kept);
    net.settle();
    assert_eq!(net.whole_on(&bytes), holders.into_iter().collect());
}
