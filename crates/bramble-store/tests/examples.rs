//! Readable cases that double as documentation, on the in-test network of `common`.

mod common;

use std::collections::BTreeSet;

use bramble_keys::NodeId;
use bramble_state::Time;
use bramble_store::{
    Config, ContentType, Event, IndexRecord, Input, List, Listed, ObjectHash, Output, Reply,
    Shortage, Store, index_key,
};
use common::*;

fn safe_keys(net: &Net) -> usize {
    net.events
        .iter()
        .filter(|(_, e)| matches!(e, Event::Safe { .. }))
        .count()
}

/// How many objects put through box `i` are not safe, and how many it owes a copy of.
fn owing(net: &Net, i: usize) -> (usize, usize) {
    let store = net.slots[i].store.as_ref().unwrap();
    (store.unconfirmed(), store.owed())
}

#[test]
fn a_put_is_stored_then_safe_and_settles_on_its_chosen_boxes() {
    let mut net = Net::new(5);
    net.connect_all();
    let bytes = object("photo", 5_000);
    let hash = ObjectHash::of(&bytes);
    let request = net.put(0, "photo", bytes.clone());
    net.settle();
    assert_eq!(net.reply(request), Some(&Reply::Stored(hash)));
    assert!(net.safe().contains(&hash));
    // The writer lets its copy go if it is not one of the chosen boxes.
    assert_eq!(net.placement()[&hash], net.chosen(&hash));
    for i in 0..5 {
        assert_eq!(
            net.read(i, "photo"),
            Reply::Found {
                hash,
                content_type: ContentType::default(),
                bytes: bytes.clone(),
            }
        );
    }
}

#[test]
fn safe_waits_for_a_second_box() {
    // Alone, a box stores but is never safe: there is no second copy.
    let mut net = Net::new(2);
    let request = net.put(0, "a", object("a", 100));
    net.settle();
    assert!(matches!(net.reply(request), Some(Reply::Stored(_))));
    assert_eq!(safe_keys(&net), 0);
    assert_eq!(owing(&net, 0), (1, 0));
    // Once the other box is linked, it takes a copy and the object is safe.
    net.connect(0, 1);
    net.settle();
    assert_eq!(safe_keys(&net), 1);
    assert_eq!(net.placement().values().next().unwrap().len(), 2);
    assert_eq!(owing(&net, 0), (0, 0));
    assert_eq!(owing(&net, 1), (0, 0));
}

/// The keys box `i` said are short, and of what.
fn short(net: &Net, i: usize) -> Vec<(String, Shortage)> {
    net.events
        .iter()
        .filter_map(|(at, e)| match e {
            Event::Short { key, of, .. } if *at == i => {
                Some((String::from_utf8(key.clone()).unwrap(), *of))
            }
            _ => None,
        })
        .collect()
}

/// In a mesh of one box a put is short of members at once, each put once, the same bytes under
/// another key too. A member that is merely not reached is no shortage; one that joins takes its
/// copies, and the puts are safe after all.
#[test]
fn a_mesh_of_one_box_says_a_put_is_short_of_members_until_another_joins() {
    let mut net = Net::new(2);
    let ids = net.ids();
    net.apply(0, Input::Members(vec![ids[0]]));
    net.put(0, "a", object("a", 100));
    net.put(0, "b", object("a", 100));
    net.settle();
    let members = |keys: &[&str]| -> Vec<(String, Shortage)> {
        keys.iter()
            .map(|k| ((*k).to_owned(), Shortage::Members))
            .collect()
    };
    assert_eq!(short(&net, 0), members(&["a", "b"]));
    assert_eq!(safe_keys(&net), 0);
    // A second member, not reached yet: a put waits for it.
    net.apply(0, Input::Members(ids.clone()));
    net.put(0, "c", object("c", 100));
    net.settle();
    assert_eq!(short(&net, 0), members(&["a", "b"]));
    assert_eq!(safe_keys(&net), 0);
    net.connect(0, 1);
    net.settle();
    // Of the two said to be short the last is named, and the one that waited.
    let safe: Vec<&[u8]> = net
        .events
        .iter()
        .filter_map(|(_, event)| match event {
            Event::Safe { key, .. } => Some(key.as_slice()),
            _ => None,
        })
        .collect();
    assert!(safe.contains(&&b"c"[..]), "{safe:?}");
    assert!(net.placement().values().all(|boxes| boxes.len() == 2));
}

/// A box may be alone for months while an app puts the same bytes again and again, under one key or
/// under new ones: each put is said to be short, and nothing is kept of it but the object and one
/// key, which is what a second box's joining says.
#[test]
fn a_box_alone_keeps_one_key_however_often_the_same_bytes_are_put() {
    let mut net = Net::new(2);
    let ids: Vec<_> = (0..2).map(|i| net.slots[i].id).collect();
    net.apply(0, Input::Members(vec![ids[0]]));
    let bytes = object("press", 100);
    for n in 0..1_000 {
        net.put(0, &format!("press/{}", n / 2), bytes.clone());
        net.settle();
    }
    let short = |net: &Net| {
        net.events
            .iter()
            .filter(|(_, e)| matches!(e, Event::Short { .. }))
            .count()
    };
    assert_eq!(short(&net), 1_000);
    assert_eq!(owing(&net, 0), (1, 0));
    net.apply(0, Input::Members(ids));
    net.connect(0, 1);
    net.settle();
    let safe: Vec<_> = net
        .events
        .iter()
        .filter(|(_, e)| matches!(e, Event::Safe { .. }))
        .collect();
    assert_eq!(
        safe,
        [&(
            0,
            Event::Safe {
                key: b"press/499".to_vec(),
                hash: ObjectHash::of(&bytes),
            }
        )]
    );
    assert_eq!(owing(&net, 0), (0, 0));
}

/// A member that is `down`, however long, may come back within a wait: no shortage. Once it is no
/// member any more there is nobody to wait for.
#[test]
fn a_put_waits_for_a_member_that_is_down_and_not_for_one_that_left_the_mesh() {
    let mut net = Net::new(2);
    net.connect_all();
    let ids = net.ids();
    net.crash(1);
    net.apply(
        0,
        Input::Health {
            node: ids[1],
            health: bramble_store::Health::Down,
        },
    );
    net.advance(Config::default().stand_in + 1);
    net.put(0, "a", object("a", 100));
    net.settle();
    assert_eq!(short(&net, 0), Vec::new());
    net.apply(0, Input::Members(vec![ids[0]]));
    net.settle();
    assert_eq!(short(&net, 0), vec![("a".to_owned(), Shortage::Members)]);
    assert_eq!(safe_keys(&net), 0);
}

/// Bytes the boxes already hold safely, put again under another key through a box that is not
/// one of their holders: the writer lets its new copy go at once, and the put is safe all the
/// same (the same manifest under two images' names, decision 0070).
#[test]
fn the_same_bytes_put_through_a_box_that_does_not_hold_them_are_safe() {
    let mut net = Net::new(3);
    net.connect_all();
    let bytes = object("same", 100);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "first", bytes.clone());
    net.settle();
    assert_eq!(safe_keys(&net), 1);
    let holders = net.chosen(&hash);
    let outsider = (0..3).find(|i| !holders.contains(i)).unwrap();
    let request = net.put(outsider, "second", bytes);
    net.settle();
    assert_eq!(net.reply(request), Some(&Reply::Stored(hash)));
    assert_eq!(safe_keys(&net), 2);
    assert_eq!(net.placement()[&hash], holders);
}

/// A holder that told a peer it lacked an object, and then came to hold it by a put of its own
/// rather than by fetching it, tells that peer it holds it now. Else the peer counts one holder
/// short for ever and keeps a copy it is not chosen for (found by the law of any delivery order,
/// when the same bytes were put through two boxes at once).
#[test]
fn a_holder_that_said_it_lacked_an_object_says_it_holds_it_once_its_own_put_keeps_it() {
    let t = Time::from_millis(0);
    let ids: Vec<NodeId> = (0..3).map(id_of).collect();
    // Bytes box 0 is a holder of and box 1 is not.
    let (bytes, hash) = (0..)
        .map(|n| object(&format!("photo {n}"), 1_000))
        .map(|b| {
            let h = ObjectHash::of(&b);
            (b, h)
        })
        .find(|(_, h)| {
            let chosen = &ranked(h, &ids)[..2];
            chosen.contains(&ids[0]) && !chosen.contains(&ids[1])
        })
        .unwrap();
    let to_box_1 = |out: &[Output], message: Vec<u8>| {
        out.iter().any(
            |o| matches!(o, Output::Send { peer, bytes } if *peer == ids[1] && *bytes == message),
        )
    };
    let mut store = Store::boot(Config::default(), ids[0], Vec::new(), t).unwrap();
    store.handle(t, Input::Members(ids.clone()));
    store.handle(t, Input::PeerUp(ids[1]));
    store.handle(t, Input::PeerUp(ids[2]));
    // Box 1 took a put of the bytes: box 0 hears its entry, then its offer, before it has them.
    store.handle(
        t,
        Input::Index(vec![IndexRecord {
            key: index_key(b"photo").unwrap(),
            value: Some(index_value(hash.as_bytes(), 1_000, ContentType::DEFAULT)),
            writer: ids[1],
        }]),
    );
    let out = store.handle(
        t,
        Input::Message {
            peer: ids[1],
            bytes: offer(&[*hash.as_bytes()]),
        },
    );
    assert!(
        to_box_1(&out, status(&[(*hash.as_bytes(), false)])),
        "{out:?}"
    );
    // The same bytes put through box 0 itself, before its fetch from box 1 is answered.
    let mut out = store.handle(
        t,
        Input::Put {
            request: 1,
            key: b"photo".to_vec(),
            bytes,
            content_type: ContentType::default(),
        },
    );
    out.extend(store.handle(t, Input::Kept(hash)));
    out.extend(store.handle(
        t,
        Input::Indexed {
            request: 1,
            written: true,
        },
    ));
    assert!(store.holds(&hash));
    assert!(
        to_box_1(&out, status(&[(*hash.as_bytes(), true)])),
        "{out:?}"
    );
}

#[test]
fn not_found_is_not_unavailable() {
    let mut net = Net::new(3);
    net.connect_all();
    let bytes = object("doc", 2_000);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "doc", bytes);
    net.settle();
    assert_eq!(net.read(1, "nothing"), Reply::NotFound);
    // Cut a box that holds nothing off from the others: it still knows the index, but no box
    // it can reach has the bytes.
    let holders = net.chosen(&hash);
    let outsider = (0..3).find(|i| !holders.contains(i)).unwrap();
    for i in 0..3 {
        net.disconnect(outsider, i);
    }
    assert_eq!(net.read(outsider, "doc"), Reply::Unavailable(hash));
}

/// A stat answers from the index alone, at once: the same answer on a box cut off from every
/// copy, and no bytes move for it.
#[test]
fn a_stat_names_the_object_without_reading_it() {
    let mut net = Net::new(3);
    net.connect_all();
    let bytes = object("doc", 3_000);
    let hash = ObjectHash::of(&bytes);
    net.put_typed(0, "doc", bytes, "text/plain; charset=utf-8");
    net.settle();
    let holders = net.chosen(&hash);
    let outsider = (0..3).find(|i| !holders.contains(i)).unwrap();
    for i in 0..3 {
        net.disconnect(outsider, i);
    }
    for i in 0..3 {
        let Reply::Named(named) = net.stat(i, "doc") else {
            panic!("node {i}: not named");
        };
        assert_eq!(named.hash, hash);
        assert_eq!(named.size, 3_000);
        assert_eq!(named.content_type.as_str(), "text/plain; charset=utf-8");
    }
    assert_eq!(net.stat(1, "nothing"), Reply::NotFound);
    assert_eq!(
        net.stat(1, ""),
        Reply::Refused(bramble_store::Error::Key),
        "an empty key"
    );
    assert_eq!(net.read(outsider, "doc"), Reply::Unavailable(hash));
}

#[test]
fn a_rotten_copy_is_never_returned_and_is_replaced() {
    let mut net = Net::new(3);
    net.connect_all();
    let bytes = object("doc", 70_000);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "doc", bytes.clone());
    net.settle();
    let holders: Vec<usize> = net.chosen(&hash).into_iter().collect();
    // One holder's disk changes a byte without saying so.
    net.slots[holders[0]].disk.get_mut(&hash).unwrap()[100] ^= 1;
    let found = Reply::Found {
        hash,
        content_type: ContentType::default(),
        bytes: bytes.clone(),
    };
    for i in 0..3 {
        assert_eq!(net.read(i, "doc"), found);
    }
    // The holder that read its own bad copy dropped it and fetched a good one.
    assert_eq!(net.slots[holders[0]].disk[&hash], bytes);
}

#[test]
fn a_large_object_moves_in_pieces_and_resumes_after_a_dropped_link() {
    let config = Config::default();
    let mut net = Net::with_config(2, config);
    net.connect(0, 1);
    let bytes = object("big", 1 << 20);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "big", bytes.clone());
    // Deliver a little, then drop the link mid-transfer and bring it back.
    for _ in 0..30 {
        net.step();
    }
    net.disconnect(0, 1);
    net.connect(0, 1);
    net.settle();
    assert_eq!(net.slots[1].disk.get(&hash), Some(&bytes));
    assert!(net.safe().contains(&hash));
    // Resumed, not restarted: the bytes sent are the object once and a little more.
    let fetches: Vec<String> = net
        .log
        .iter()
        .filter(|(_, b)| b[1] == 3)
        .map(|(i, b)| {
            let items: Vec<String> = b[4..]
                .chunks(40)
                .map(|c| {
                    let offset = u32::from_be_bytes(c[32..36].try_into().unwrap());
                    let len = u32::from_be_bytes(c[36..40].try_into().unwrap());
                    format!("{offset}+{len}")
                })
                .collect();
            format!("n{i}:{}", items.join(","))
        })
        .collect();
    assert!(
        net.sent < (1 << 20) + (1 << 20) / 4,
        "sent {} bytes; fetches {fetches:?}",
        net.sent
    );
}

#[test]
fn a_deleted_object_goes_after_the_grace_period() {
    let mut net = Net::new(3);
    net.connect_all();
    let bytes = object("old", 3_000);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "old", bytes);
    net.settle();
    // Time passes while the object is named: the grace period counts only from the delete.
    net.advance(net.config.grace);
    let request = net.delete(1, "old");
    net.settle();
    assert_eq!(net.reply(request), Some(&Reply::Deleted));
    assert_eq!(net.read(2, "old"), Reply::NotFound);
    // Still on disk within the grace period, gone after it.
    net.advance(net.config.grace - 1);
    assert!(net.placement().contains_key(&hash));
    net.advance(2);
    assert!(!net.placement().contains_key(&hash));
}

#[test]
fn an_overwrite_keeps_one_version_and_drops_the_other_after_the_grace_period() {
    let mut net = Net::new(4);
    net.connect_all();
    let (a, b) = (object("v1", 1_000), object("v2", 1_000));
    net.put(0, "k", a.clone());
    net.settle();
    net.put(3, "k", b.clone());
    net.settle();
    let hb = ObjectHash::of(&b);
    for i in 0..4 {
        assert_eq!(
            net.read(i, "k"),
            Reply::Found {
                hash: hb,
                content_type: ContentType::default(),
                bytes: b.clone(),
            }
        );
    }
    net.advance(net.config.grace + 1);
    assert!(!net.placement().contains_key(&ObjectHash::of(&a)));
    assert_eq!(net.placement()[&hb], net.chosen(&hb));
}

#[test]
fn a_phone_in_reserve_holds_copies_only_when_no_other_box_can() {
    // Two boxes and a phone, which states a label (decision 0031): it is in reserve.
    let mut net = Net::new(3);
    net.connect_all();
    let phone = net.slots[2].id;
    for i in 0..3 {
        net.apply(i, Input::Reserve(vec![phone]));
    }
    // The phone's own puts are taken by the others; it keeps none of them.
    for n in 0..20 {
        net.put(2, &format!("from-phone/{n}"), object(&format!("p{n}"), 500));
        net.put(0, &format!("from-desk/{n}"), object(&format!("d{n}"), 500));
    }
    net.settle();
    assert!(net.slots[2].disk.is_empty());
    for (hash, holders) in net.placement() {
        assert_eq!(holders, BTreeSet::from([0, 1]), "{hash:?}");
    }
    // And it reads everything.
    assert!(matches!(net.read(2, "from-desk/7"), Reply::Found { .. }));
    // Box 1 goes away for longer than the stand-in interval: the phone is the only box left
    // beside box 0, so it stands in and every object has two copies again.
    net.crash(1);
    let gone = net.slots[1].id;
    for i in [0, 2] {
        net.apply(
            i,
            Input::Health {
                node: gone,
                health: bramble_store::Health::Down,
            },
        );
    }
    net.advance(net.config.stand_in + 1);
    for (hash, holders) in net.placement() {
        assert!(holders.contains(&0) && holders.contains(&2), "{hash:?}");
    }
    // Box 1 comes back with its disk: the phone lets its copies go.
    net.boot(1);
    net.apply(1, Input::Reserve(vec![phone]));
    for i in [0, 2] {
        net.apply(
            i,
            Input::Health {
                node: gone,
                health: bramble_store::Health::Up,
            },
        );
    }
    net.connect_all();
    net.settle();
    assert!(net.slots[2].disk.is_empty());
}

#[test]
fn a_new_box_moves_placement_without_going_below_two_copies() {
    let mut net = Net::new(4);
    // Three boxes first: node 3 is not a member yet.
    let three: Vec<_> = net.ids().into_iter().take(3).collect();
    for i in 0..4 {
        net.apply(i, Input::Members(three.clone()));
    }
    for a in 0..3 {
        for b in a + 1..3 {
            net.connect(a, b);
        }
    }
    for n in 0..40 {
        net.put(n % 3, &format!("o/{n}"), object(&format!("o{n}"), 800));
    }
    net.settle();
    // The fourth joins: placement moves to it for some objects.
    let all = net.ids();
    for i in 0..4 {
        net.apply(i, Input::Members(all.clone()));
    }
    for a in 0..3 {
        net.connect(a, 3);
    }
    // Step by step, never fewer than two copies of anything.
    while net.step() {
        for holders in net.placement().values() {
            assert!(holders.len() >= 2);
        }
    }
    for (hash, holders) in net.placement() {
        assert_eq!(holders, net.chosen(&hash));
    }
    assert!(!net.slots[3].disk.is_empty());
}

#[test]
fn a_box_down_too_long_is_stood_in_for_and_the_copy_returns_when_it_does() {
    let mut net = Net::new(4);
    net.connect_all();
    for n in 0..20 {
        net.put(0, &format!("o/{n}"), object(&format!("o{n}"), 600));
    }
    net.settle();
    // Box 2 goes away; the others see it down.
    net.crash(2);
    let gone = net.slots[2].id;
    for i in [0, 1, 3] {
        net.apply(
            i,
            Input::Health {
                node: gone,
                health: bramble_store::Health::Down,
            },
        );
    }
    net.advance(net.config.stand_in + 1);
    // Every object it held has two copies on the others again.
    for (hash, holders) in net.placement() {
        let live = holders.iter().filter(|&&i| i != 2).count();
        assert!(live >= 2, "{hash:?} has {live} live copies");
    }
    // It comes back with its disk: the stand-ins let their copies go.
    net.boot(2);
    for i in [0, 1, 3] {
        net.apply(
            i,
            Input::Health {
                node: gone,
                health: bramble_store::Health::Up,
            },
        );
    }
    net.connect_all();
    net.settle();
    for (hash, holders) in net.placement() {
        assert_eq!(holders, net.chosen(&hash));
    }
}

#[test]
fn a_box_rebuilds_what_it_owes_from_its_disk_and_the_index() {
    let mut net = Net::new(3);
    net.connect_all();
    for n in 0..10 {
        net.put(1, &format!("o/{n}"), object(&format!("o{n}"), 900));
    }
    net.settle();
    let before = net.placement();
    // Box 0 loses its object disk but keeps its index; it boots and fetches its share back.
    net.crash(0);
    net.slots[0].disk.clear();
    net.boot(0);
    let lost = before.values().filter(|on| on.contains(&0)).count();
    assert!(lost > 0);
    assert_eq!(owing(&net, 0), (0, lost), "it knows from the index alone");
    net.connect_all();
    net.settle();
    assert_eq!(net.placement(), before);
}

#[test]
fn a_store_that_never_heard_of_anything_sends_nothing() {
    let id = id_of(0);
    let mut store = Store::boot(Config::default(), id, Vec::new(), Time::from_millis(0)).unwrap();
    let out = store.handle(Time::from_millis(0), Input::Members(vec![id, id_of(1)]));
    assert!(out.is_empty());
    let out = store.handle(Time::from_millis(5), Input::PeerUp(id_of(1)));
    assert!(out.is_empty(), "{out:?}");
    // Unheard of for 15 s, the peer is passed over; down for 30 s, it is stood in for; each
    // taken in the instant after (decision 0063). There is nothing to hold.
    for at in [15_000, 15_001, 30_000, 30_001] {
        assert_eq!(store.next_deadline(), Some(Time::from_millis(at)));
        let out: Vec<Output> = store.handle(Time::from_millis(at), Input::Tick);
        assert!(out.is_empty());
    }
    assert_eq!(store.next_deadline(), None);
}

#[test]
fn requests_out_of_range_are_refused() {
    let id = id_of(0);
    let mut store = Store::boot(Config::default(), id, Vec::new(), Time::from_millis(0)).unwrap();
    let t = Time::from_millis(0);
    let refused = |out: Vec<Output>, e| {
        assert_eq!(
            out,
            vec![Output::Reply {
                request: 1,
                reply: Reply::Refused(e)
            }]
        );
    };
    let put = |key: Vec<u8>, bytes: Vec<u8>| Input::Put {
        request: 1,
        key,
        bytes,
        content_type: ContentType::default(),
    };
    refused(
        store.handle(t, put(Vec::new(), vec![1])),
        bramble_store::Error::Key,
    );
    refused(
        store.handle(t, put(vec![b'k'; bramble_store::MAX_KEY + 1], vec![1])),
        bramble_store::Error::Key,
    );
    // A put that carries more than it stated, or other bytes than its hash.
    let start = |size: u64, bytes: &[u8]| Input::PutStart {
        request: 1,
        key: b"k".to_vec(),
        size,
        content_type: ContentType::default(),
        hash: ObjectHash::of(bytes),
    };
    let more = |bytes: &[u8]| Input::PutBytes {
        request: 1,
        bytes: bytes.to_vec(),
    };
    assert!(store.handle(t, start(3, b"abc")).is_empty());
    refused(store.handle(t, more(b"abcd")), bramble_store::Error::Length);
    assert!(store.handle(t, start(3, b"abc")).is_empty());
    refused(
        store.handle(t, more(b"abd")),
        bramble_store::Error::Mismatch,
    );
    assert!(
        store.handle(t, more(b"abc")).is_empty(),
        "an answered put takes no more"
    );
    assert!(
        Store::boot(
            Config {
                copies: 0,
                ..Config::default()
            },
            id,
            Vec::new(),
            t
        )
        .is_err()
    );
}

/// What every node's index names under `key`: hash and content type.
fn named(net: &mut Net, i: usize, key: &str) -> Option<(ObjectHash, String)> {
    match net.stat(i, key) {
        Reply::Named(n) => Some((n.hash, n.content_type.as_str().to_owned())),
        _ => None,
    }
}

/// The same bytes put again with another content type is a new version of the key: every
/// node names the new type, no object bytes move, and the grace period does not take the
/// bytes the new entry still names.
#[test]
fn a_type_changed_alone_moves_no_bytes() {
    let mut net = Net::new(4);
    net.connect_all();
    let bytes = object("style", 4_000);
    let hash = ObjectHash::of(&bytes);
    net.put_typed(0, "site/a.css", bytes.clone(), "text/plain");
    net.settle();
    let data = |net: &Net| net.log.iter().filter(|(_, b)| b[1] == 4).count();
    let before = data(&net);
    net.put_typed(3, "site/a.css", bytes.clone(), "text/css");
    net.settle();
    assert_eq!(data(&net), before, "no data messages for a change of type");
    net.advance(net.config.grace + 1);
    for i in 0..4 {
        assert_eq!(
            named(&mut net, i, "site/a.css"),
            Some((hash, "text/css".into()))
        );
        assert_eq!(
            net.read(i, "site/a.css"),
            Reply::Found {
                hash,
                content_type: ContentType::new("text/css").unwrap(),
                bytes: bytes.clone(),
            }
        );
    }
    assert_eq!(net.placement()[&hash], net.chosen(&hash));
}

/// A type changed on one side of a split while the bytes change on the other: last-writer-wins
/// keeps one of the two writes whole, the same everywhere, never the type of one with the bytes
/// of the other; and the bytes the winner names survive the grace period.
#[test]
fn a_split_settles_the_type_with_its_bytes() {
    let mut net = Net::new(4);
    net.connect_all();
    let (a, b) = (object("a", 2_000), object("b", 2_000));
    let (ha, hb) = (ObjectHash::of(&a), ObjectHash::of(&b));
    net.put_typed(0, "doc", a.clone(), "text/plain");
    net.settle();
    for x in [0, 1] {
        for y in [2, 3] {
            net.disconnect(x, y);
        }
    }
    net.put_typed(0, "doc", a, "text/markdown");
    net.put_typed(2, "doc", b, "text/plain");
    net.settle();
    assert_eq!(
        named(&mut net, 1, "doc"),
        Some((ha, "text/markdown".into()))
    );
    assert_eq!(named(&mut net, 3, "doc"), Some((hb, "text/plain".into())));
    net.connect_all();
    net.settle();
    let winner = named(&mut net, 0, "doc").unwrap();
    assert!(
        winner == (ha, "text/markdown".into()) || winner == (hb, "text/plain".into()),
        "{winner:?} mixes the two writes"
    );
    for i in 1..4 {
        assert_eq!(named(&mut net, i, "doc").as_ref(), Some(&winner));
    }
    net.advance(net.config.grace + 1);
    assert_eq!(net.placement()[&winner.0], net.chosen(&winner.0));
    assert_eq!(net.placement().len(), 1, "the loser's bytes are gone");
}

/// A listing of a small site: by pages of two, rolled up into folders at `/`.
#[test]
fn a_listing_pages_in_key_order_and_rolls_up_folders() {
    let mut net = Net::new(2);
    net.connect_all();
    for (key, kind) in [
        ("site/index.html", "text/html"),
        ("site/robots.txt", "text/plain"),
        ("site/css/a.css", "text/css"),
        ("site/css/b.css", "text/css"),
        ("site/img/logo.png", "image/png"),
        ("other/x", "text/plain"),
    ] {
        net.put_typed(0, key, object(key, 100), kind);
    }
    net.settle();
    let mut list = List {
        prefix: b"site/".to_vec(),
        delimiter: Some(b"/".to_vec()),
        from: Vec::new(),
        limit: 2,
    };
    let page = |net: &mut Net, list: &List| match net.list(1, list.clone()) {
        Reply::Listed(listing) => listing,
        other => panic!("{other:?}"),
    };
    let first = page(&mut net, &list);
    assert_eq!(
        first.entries,
        vec![
            Listed::Prefix(b"site/css/".to_vec()),
            Listed::Prefix(b"site/img/".to_vec())
        ]
    );
    assert_eq!(first.next.as_deref(), Some(&b"site/index.html"[..]));
    list.from = first.next.unwrap();
    let second = page(&mut net, &list);
    let keys: Vec<&[u8]> = second.entries.iter().map(Listed::key).collect();
    assert_eq!(keys, [&b"site/index.html"[..], b"site/robots.txt"]);
    let Listed::Object { named, .. } = &second.entries[0] else {
        panic!("an object");
    };
    assert_eq!(named.content_type.as_str(), "text/html");
    assert_eq!(named.size, 100);
    assert_eq!(second.next, None);
    // Without a delimiter, every key under the prefix.
    let all = page(
        &mut net,
        &List {
            prefix: b"site/css/".to_vec(),
            limit: 1_000,
            ..List::default()
        },
    );
    assert_eq!(all.entries.len(), 2);
    for bad in [
        List {
            limit: 1_001,
            ..List::default()
        },
        List {
            delimiter: Some(Vec::new()),
            ..List::default()
        },
        List {
            prefix: vec![b'k'; bramble_store::MAX_KEY + 1],
            ..List::default()
        },
    ] {
        assert_eq!(net.list(0, bad), Reply::Refused(bramble_store::Error::List));
    }
}

/// A listing is this node's view: a node cut off from a put does not list it until it has
/// caught up, as a get would not find it.
#[test]
fn a_listing_is_this_nodes_view() {
    let mut net = Net::new(3);
    net.connect_all();
    net.disconnect(0, 2);
    net.disconnect(1, 2);
    net.put(0, "notes/a", object("a", 10));
    net.settle();
    let count = |net: &mut Net, i: usize| match net.list(
        i,
        List {
            prefix: b"notes/".to_vec(),
            limit: 10,
            ..List::default()
        },
    ) {
        Reply::Listed(l) => l.entries.len(),
        other => panic!("{other:?}"),
    };
    assert_eq!((count(&mut net, 1), count(&mut net, 2)), (1, 0));
    net.connect_all();
    net.settle();
    assert_eq!(count(&mut net, 2), 1);
}
