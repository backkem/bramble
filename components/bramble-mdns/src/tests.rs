use std::net::{Ipv4Addr, SocketAddr};

use proptest::prelude::*;
use wasmnet_wire::dns::{MDNS_PORT, Message, rtype};

use crate::{
    Advert, Change, Dest, Found, Lan, Packet, TTL, attributes, hex, label, parse_id,
    read_attributes,
};

const SECOND: u64 = 1_000_000_000;

fn advert(n: u8, mesh: Option<u8>) -> Advert {
    Advert {
        node: [n; 32],
        port: 7000,
        mesh: mesh.map(|m| [m; 32]),
    }
}

fn ip(n: u8) -> Ipv4Addr {
    Ipv4Addr::new(10, 0, 0, n)
}

fn from(n: u8) -> SocketAddr {
    SocketAddr::from((ip(n), MDNS_PORT))
}

/// A LAN of boxes that hear every group message of every other box at once, and nothing else;
/// run in steps of 10 ms.
struct Wire {
    boxes: Vec<(u8, Lan)>,
    now: u64,
}

impl Wire {
    fn new(boxes: &[(u8, Option<Advert>)]) -> Self {
        let mut wire = Wire {
            boxes: Vec::new(),
            now: 0,
        };
        let mut queued = Vec::new();
        for (n, advert) in boxes {
            let mut lan = Lan::new(ip(*n), u64::from(*n));
            lan.browse(0);
            for m in lan.advertise(advert.clone()) {
                queued.push((
                    *n,
                    Packet {
                        to: Dest::Group,
                        message: m,
                    },
                ));
            }
            wire.boxes.push((*n, lan));
        }
        wire.deliver(queued);
        wire
    }

    fn deliver(&mut self, mut queued: Vec<(u8, Packet)>) {
        while let Some((sender, packet)) = queued.pop() {
            let bytes = packet.message.encode();
            for (n, lan) in &mut self.boxes {
                let to_me = match packet.to {
                    Dest::Group => *n != sender,
                    Dest::Unicast(a) => a == from(*n),
                };
                if to_me {
                    for p in lan.on_packet(self.now, from(sender), &bytes) {
                        queued.push((*n, p));
                    }
                }
            }
        }
    }

    fn run_to(&mut self, until: u64) {
        while self.now < until {
            self.now += 10_000_000;
            let mut queued = Vec::new();
            for (n, lan) in &mut self.boxes {
                if lan.next_deadline().is_some_and(|t| t <= self.now) {
                    for p in lan.tick(self.now) {
                        queued.push((*n, p));
                    }
                }
            }
            self.deliver(queued);
        }
    }

    fn lan(&mut self, n: u8) -> &mut Lan {
        &mut self
            .boxes
            .iter_mut()
            .find(|(m, _)| *m == n)
            .expect("a box of the wire")
            .1
    }
}

#[test]
fn a_new_box_hears_a_mesh_and_an_unclaimed_box() {
    // Box 1 is a member of mesh 9, box 2 is unclaimed, box 3 is new and says it is unclaimed.
    let mut wire = Wire::new(&[
        (1, Some(advert(1, Some(9)))),
        (2, Some(advert(2, None))),
        (3, Some(advert(3, None))),
    ]);
    wire.run_to(2 * SECOND);
    let changes = wire.lan(3).take_changes();
    let found: Vec<&Found> = changes
        .iter()
        .filter_map(|c| match c {
            Change::Found(f) => Some(f),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 2, "{changes:?}");
    assert!(found.contains(&&Found {
        node: [1; 32],
        mesh: Some([9; 32]),
        address: SocketAddr::from((ip(1), 7000)),
    }));
    assert!(found.contains(&&Found {
        node: [2; 32],
        mesh: None,
        address: SocketAddr::from((ip(2), 7000)),
    }));
}

#[test]
fn a_box_that_is_claimed_is_heard_again_with_its_mesh() {
    let mut wire = Wire::new(&[(1, Some(advert(1, None))), (2, None)]);
    wire.run_to(2 * SECOND);
    assert!(matches!(
        wire.lan(2).take_changes().as_slice(),
        [Change::Found(Found { mesh: None, .. })]
    ));
    let messages = wire.lan(1).advertise(Some(advert(1, Some(5))));
    assert_eq!(
        messages.len(),
        1,
        "a new TXT, no goodbye: the same instance"
    );
    let queued = messages
        .into_iter()
        .map(|m| {
            (
                1,
                Packet {
                    to: Dest::Group,
                    message: m,
                },
            )
        })
        .collect();
    wire.deliver(queued);
    // The old TXT goes a second after the cache-flush; the browser then reports the new one.
    wire.run_to(4 * SECOND);
    let changes = wire.lan(2).take_changes();
    assert_eq!(
        changes.last(),
        Some(&Change::Found(Found {
            node: [1; 32],
            mesh: Some([5; 32]),
            address: SocketAddr::from((ip(1), 7000)),
        })),
        "{changes:?}"
    );
}

#[test]
fn a_box_that_goes_quiet_is_gone_after_its_ttl() {
    let mut wire = Wire::new(&[(1, Some(advert(1, Some(9)))), (2, None)]);
    wire.run_to(2 * SECOND);
    assert_eq!(wire.lan(2).take_changes().len(), 1);
    // Box 1 is unplugged: it hears and says nothing more.
    wire.boxes.retain(|(n, _)| *n == 2);
    wire.run_to(u64::from(TTL) * SECOND + 3 * SECOND);
    assert_eq!(wire.lan(2).take_changes(), vec![Change::Gone([1; 32])]);
    assert!(wire.lan(2).heard().is_empty());
}

#[test]
fn a_goodbye_is_gone_within_a_second() {
    let mut wire = Wire::new(&[(1, Some(advert(1, None))), (2, None)]);
    wire.run_to(2 * SECOND);
    wire.lan(2).take_changes();
    let queued = wire
        .lan(1)
        .advertise(None)
        .into_iter()
        .map(|m| {
            (
                1,
                Packet {
                    to: Dest::Group,
                    message: m,
                },
            )
        })
        .collect();
    wire.deliver(queued);
    let at = wire.now;
    wire.run_to(at + 2 * SECOND);
    assert_eq!(wire.lan(2).take_changes(), vec![Change::Gone([1; 32])]);
}

#[test]
fn a_box_says_nothing_without_an_advert_and_answers_nobody() {
    let lan = Lan::new(ip(1), 1);
    assert_eq!(lan.next_deadline(), None);
    let mut lan = lan;
    let query = Message::query(0, "_bramble._tcp.local", rtype::PTR).encode();
    assert!(lan.on_packet(0, from(2), &query).is_empty());
    assert!(lan.tick(SECOND).is_empty());
}

#[test]
fn a_one_shot_querier_is_answered_by_unicast_with_short_ttls() {
    let mut lan = Lan::new(ip(1), 1);
    lan.advertise(Some(advert(1, None)));
    let mut query = Message::query(77, "_bramble._tcp.local", rtype::PTR);
    query.flags = 0;
    let querier = SocketAddr::from((ip(2), 40_000));
    let answers = lan.on_packet(0, querier, &query.encode());
    let [Packet { to, message }] = answers.as_slice() else {
        panic!("{answers:?}")
    };
    assert_eq!(*to, Dest::Unicast(querier));
    assert_eq!(message.id, 77);
    assert!(
        message
            .answers
            .iter()
            .chain(&message.additionals)
            .all(|r| r.ttl == crate::LEGACY_TTL && !r.cache_flush())
    );
}

#[test]
fn a_known_answer_is_not_repeated() {
    let mut lan = Lan::new(ip(1), 1);
    let announced = lan.advertise(Some(advert(1, None)));
    let mut query = Message::query(0, "_bramble._tcp.local", rtype::PTR);
    query.flags = 0;
    query.answers = vec![announced[0].answers[0].clone()];
    assert!(lan.on_packet(0, from(2), &query.encode()).is_empty());
    query.answers[0].ttl = TTL / 2 - 1;
    assert_eq!(lan.on_packet(0, from(2), &query.encode()).len(), 1);
}

#[test]
fn examples_of_what_a_box_says() {
    let a = advert(0xab, Some(0x01));
    assert_eq!(label(&a.node), "bramble-abababababababab");
    let txt = wasmnet_wire::dns::txt_strings(&attributes(&a));
    assert_eq!(txt[0], b"v=1");
    assert_eq!(txt[1], format!("node={}", hex(&[0xab; 32])).as_bytes());
    assert_eq!(txt[2], format!("mesh={}", hex(&[0x01; 32])).as_bytes());
    let u = advert(0xab, None);
    assert_eq!(
        wasmnet_wire::dns::txt_strings(&attributes(&u))[2],
        b"unclaimed"
    );
}

#[test]
fn only_well_formed_attributes_are_heard() {
    let node = format!("node={}", hex(&[1; 32])).into_bytes();
    let mesh = format!("mesh={}", hex(&[2; 32])).into_bytes();
    let ok = |strings: &[&[u8]]| {
        read_attributes(&strings.iter().map(|s| s.to_vec()).collect::<Vec<_>>())
    };
    assert_eq!(ok(&[b"v=1", &node, b"unclaimed"]), Some(([1; 32], None)));
    assert_eq!(ok(&[b"v=1", &node, &mesh]), Some(([1; 32], Some([2; 32]))));
    assert_eq!(ok(&[b"v=2", &node, b"unclaimed"]), None, "another version");
    assert_eq!(ok(&[&node, b"unclaimed"]), None, "no version");
    assert_eq!(ok(&[b"v=1", &node]), None, "neither a mesh nor unclaimed");
    assert_eq!(ok(&[b"v=1", &node, &mesh, b"unclaimed"]), None, "both");
    assert_eq!(
        ok(&[b"v=1", b"node=AB", b"unclaimed"]),
        None,
        "a short node id"
    );
    let upper = format!("node={}", hex(&[0xab; 32]).to_uppercase()).into_bytes();
    assert_eq!(ok(&[b"v=1", &upper, b"unclaimed"]), None, "upper case");
}

/// Found after merging (decision 0054): a box answers a query with what it says (unclaimed) and
/// claims in the same instant; the listener takes the claim's announcement and the old answer
/// together, and the second announcement exactly a second later. RFC 6762's one-second rule
/// (§10.2) then flushes neither copy of the TXT record, and the browser reports the first in
/// byte order, `unclaimed`, until a refresh at 80 to 95 % of the TTL. The claim must be heard
/// within 2 s of the first announcement whatever the order.
#[test]
fn a_claim_that_crosses_an_old_answer_is_heard_within_two_seconds() {
    const MS: u64 = 1_000_000;
    for old_last in [true, false] {
        let mut claimer = Lan::new(ip(1), 1);
        let mut listener = Lan::new(ip(2), 2);
        listener.browse(0);
        // The listener hears the claimer unclaimed first.
        for m in claimer.advertise(Some(advert(1, None))) {
            listener.on_packet(0, from(1), &m.encode());
        }
        // At 500 ms the listener asks afresh, and the claimer answers with what it says now...
        let t = 500 * MS;
        let mut query = Message::query(0, "_bramble._tcp.local", rtype::PTR);
        query.flags = 0;
        let old = claimer.on_packet(t, from(2), &query.encode());
        assert_eq!(old.len(), 1, "an answer");
        // ...and claims in the same instant: both reach the listener in that instant.
        let claimed = claimer.advertise(Some(advert(1, Some(9))));
        let mut arriving: Vec<Message> = claimed.clone();
        if old_last {
            arriving.extend(old.iter().map(|p| p.message.clone()));
        } else {
            arriving.splice(0..0, old.iter().map(|p| p.message.clone()));
        }
        for m in &arriving {
            listener.on_packet(t, from(1), &m.encode());
        }
        // The second announcement, exactly a second later.
        let again = claimer.announcement().expect("an advert");
        listener.on_packet(t + SECOND, from(1), &again.encode());
        // The listener's timers, for two seconds after the claim.
        let mut now = t;
        while now < t + 2 * SECOND {
            now += 10 * MS;
            if listener.next_deadline().is_some_and(|d| d <= now) {
                listener.tick(now);
            }
        }
        let heard = listener.heard();
        assert_eq!(
            heard.get(&[1; 32]).map(|f| f.mesh),
            Some(Some([9; 32])),
            "old answer {}: the listener still hears the claimer as {:?}",
            if old_last { "last" } else { "first" },
            heard.get(&[1; 32])
        );
    }
}

/// An announcement says goodbye only to records the box said before and says no more: never to
/// one it still says, whatever changed in its advert.
#[test]
fn a_goodbye_names_only_what_is_no_longer_said() {
    let changes = [
        (advert(1, None), advert(1, Some(9))),
        (advert(1, Some(9)), advert(1, Some(8))),
        (
            advert(1, Some(9)),
            Advert {
                port: 7001,
                ..advert(1, Some(9))
            },
        ),
    ];
    for (before, after) in changes {
        let mut lan = Lan::new(ip(1), 1);
        lan.advertise(Some(before.clone()));
        let first = lan.advertise(Some(after.clone()));
        let again = lan.announcement().expect("an advert");
        for m in first.iter().chain([&again]) {
            let live: Vec<_> = m.answers.iter().filter(|r| r.ttl > 0).collect();
            let gone: Vec<_> = m.answers.iter().filter(|r| r.ttl == 0).collect();
            assert_eq!(gone.len(), 1, "{before:?} to {after:?}: one record changed");
            for g in gone {
                assert!(
                    !live.iter().any(|l| l.rtype == g.rtype && l.data == g.data),
                    "a goodbye of a record still said: {g:?}"
                );
            }
        }
    }
}

proptest! {
    #[test]
    fn ids_round_trip(bytes in any::<[u8; 32]>()) {
        prop_assert_eq!(parse_id(hex(&bytes).as_bytes()), Some(bytes));
    }

    #[test]
    fn adverts_round_trip_through_their_attributes(
        node in any::<[u8; 32]>(),
        mesh in proptest::option::of(any::<[u8; 32]>()),
    ) {
        let a = Advert { node, port: 1, mesh };
        let txt = wasmnet_wire::dns::txt_strings(&attributes(&a));
        prop_assert_eq!(read_attributes(&txt), Some((node, mesh)));
    }

    #[test]
    fn any_datagram_is_taken_without_panic(bytes in proptest::collection::vec(any::<u8>(), 0..600)) {
        let mut lan = Lan::new(ip(1), 1);
        lan.advertise(Some(advert(1, None)));
        lan.browse(0);
        let _ = lan.on_packet(1, from(2), &bytes);
        let _ = lan.tick(2 * SECOND);
    }

    #[test]
    fn any_attributes_are_read_without_panic(
        strings in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..80), 0..6),
    ) {
        let _ = read_attributes(&strings);
    }
}
