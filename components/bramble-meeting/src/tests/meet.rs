//! Places of one key meet through the signaller's own relay core in memory (decision 0067,
//! stage b1). Laws: three places that come one after another meet in the door's room and in a
//! pair room, each is linked to each, and they exchange owner lines (the roster, the keeper's
//! contact); the same seeds and events give the same actions; no event panics.

use super::common::{Sim, T0};
use bramble_door::{Phase, Via};
use bramble_meeting::{Action, Answer, Config, Event, Millis, Place};
use proptest::prelude::*;
use siggy_admission::Policy;

const ROOT: [u8; 32] = [0x5e; 32];

/// Three places, each started 7 s after the last, run for at most `limit` ms.
fn three(seed: u8, limit: Millis) -> Sim {
    let mut sim = Sim::new(Policy::default());
    sim.start(ROOT, seed);
    sim.run_until(T0 + 7_000, |_| false);
    sim.start(ROOT, seed);
    sim.run_until(T0 + 14_000, |_| false);
    sim.start(ROOT, seed);
    sim.run_until(T0 + limit, every_pair_linked);
    sim
}

fn links(sim: &Sim, p: usize) -> Vec<(Via, Option<[u8; 4]>)> {
    sim.places[p]
        .as_ref()
        .and_then(Place::door)
        .map(|d| {
            d.open_links()
                .map(|(_, via, n)| (via, n.map(|n| n.0)))
                .collect()
        })
        .unwrap_or_default()
}

fn every_pair_linked(sim: &Sim) -> bool {
    sim.places.len() == 3 && (0..3).all(|p| links(sim, p).len() == 2)
}

#[test]
fn three_places_meet_at_the_door_and_in_a_pair_room() {
    let sim = three(1, 240_000);
    let took = sim.now - T0;
    for p in 0..3 {
        let l = links(&sim, p);
        assert_eq!(l.len(), 2, "place {p} links after {took} ms: {l:?}");
    }
    // The first keeps the door; the others called it in, then met each other in a pair room.
    let vias = |p| {
        let mut v: Vec<Via> = links(&sim, p).into_iter().map(|(v, _)| v).collect();
        v.sort_by_key(|v| format!("{v:?}"));
        v
    };
    assert_eq!(vias(0), vec![Via::Kept, Via::Kept]);
    assert_eq!(vias(1), vec![Via::Called, Via::Pair]);
    assert_eq!(vias(2), vec![Via::Called, Via::Pair]);
    let door = |p: usize| {
        sim.places[p]
            .as_ref()
            .and_then(Place::door)
            .map(|d| d.phase())
    };
    assert_eq!(door(0), Some(Phase::Keeping));
    assert_eq!(door(1), Some(Phase::In));
    assert_eq!(door(2), Some(Phase::In));
    // Owner lines went both ways, and those that called in were given the keeper's contact.
    for p in 0..3 {
        assert!(!sim.records[p].lines().is_empty(), "place {p} sent no line");
    }
    assert_eq!(sim.records[1].entered(), vec!["contact-0".to_owned()]);
    assert_eq!(sim.records[2].entered(), vec!["contact-0".to_owned()]);
    assert!(sim.records[0].entered().is_empty());
    println!("three places linked {took} ms after the first started");
}

/// An action with the bytes siggy's session seals with keys it draws itself left out: the
/// envelopes and the request proofs over them. Everything else must repeat.
fn shape(a: &Action) -> String {
    match a {
        Action::Request(r) => {
            let headers: Vec<_> = r
                .headers
                .iter()
                .map(|(k, v)| {
                    if k.eq_ignore_ascii_case("siggy-auth") {
                        k.clone()
                    } else {
                        format!("{k}={v}")
                    }
                })
                .collect();
            format!(
                "request {} {} {} {headers:?} {}",
                r.call,
                r.method,
                r.url,
                r.body.len()
            )
        }
        Action::OpenSocket { socket, url, .. } => format!("open {socket} {url}"),
        Action::SendSocket { socket, text, data } if *text => {
            format!("socket {socket} {}", String::from_utf8_lossy(data))
        }
        Action::SendSocket { socket, data, .. } => format!("socket {socket} {}", data.len()),
        Action::Send {
            peer,
            channel,
            text,
            data,
        } if *text => format!("send {peer} {channel} {}", String::from_utf8_lossy(data)),
        Action::Send {
            peer,
            channel,
            data,
            ..
        } => format!("send {peer} {channel} {}", data.len()),
        other => format!("{other:?}"),
    }
}

#[test]
fn the_same_events_give_the_same_actions() {
    let a = three(2, 120_000);
    let b = three(2, 120_000);
    for p in 0..3 {
        let sa: Vec<_> = a.records[p]
            .actions
            .iter()
            .map(|(t, x)| (*t, shape(x)))
            .collect();
        let sb: Vec<_> = b.records[p]
            .actions
            .iter()
            .map(|(t, x)| (*t, shape(x)))
            .collect();
        assert_eq!(sa.len(), sb.len(), "place {p}");
        for (x, y) in sa.iter().zip(&sb) {
            assert_eq!(x, y, "place {p}");
        }
    }
}

#[test]
fn a_frame_crosses_a_link_through_both_bridges() {
    let mut sim = three(3, 240_000);
    assert!(every_pair_linked(&sim));
    // A broadcast frame from place 0's port goes to both links, and out of both others' ports.
    let mut frame = vec![0xff; 6];
    frame.extend_from_slice(&[0x02, 0, 0, 0, 0, 0x01, 0x08, 0x00]);
    frame.extend_from_slice(b"hello");
    let before: Vec<usize> = (0..3).map(|p| sim.records[p].actions.len()).collect();
    sim.deliver(0, Event::PortFrame(frame.clone()));
    let now = sim.now;
    sim.run_until(now + 100, |_| false);
    for (p, from) in before.iter().enumerate().skip(1) {
        let out: Vec<_> = sim.records[p].actions[*from..]
            .iter()
            .filter(|(_, a)| matches!(a, Action::PortFrame(f) if *f == frame))
            .collect();
        assert_eq!(out.len(), 1, "place {p}");
    }
    // Split horizon: place 1 hands nothing it heard from a link to another link.
    let relayed = sim.records[1].actions[before[1]..]
        .iter()
        .any(|(_, a)| matches!(a, Action::Send { channel: 2, .. }));
    assert!(!relayed);
}

#[test]
fn a_place_that_stops_is_closed_at_the_others() {
    let mut sim = three(4, 240_000);
    assert!(every_pair_linked(&sim));
    sim.stop(0);
    let now = sim.now;
    sim.run_until(now + 60_000, |s| {
        (1..3).all(|p| {
            s.places[p]
                .as_ref()
                .and_then(Place::door)
                .is_some_and(|d| d.keeper() != Some(bramble_door::Name([4, 0x51, 0x7e, 0])))
        })
    });
    for p in 1..3 {
        let l = links(&sim, p);
        assert_eq!(l.len(), 1, "place {p} keeps its link to the other: {l:?}");
    }
}

fn any_event() -> impl Strategy<Value = Event> {
    let id = prop_oneof![0u64..8, 65_530u64..65_560, any::<u64>()];
    let bytes = proptest::collection::vec(any::<u8>(), 0..64);
    prop_oneof![
        Just(Event::Tick),
        any::<[u8; 32]>().prop_map(Event::Expand),
        ".{0,12}".prop_map(Event::Contact),
        (
            id.clone(),
            any::<u16>(),
            bytes.clone(),
            proptest::option::of(".{0,24}")
        )
            .prop_map(|(call, status, body, date)| Event::Answered {
                call,
                answer: Some(Answer {
                    status,
                    headers: date.map(|d| ("date".to_owned(), d)).into_iter().collect(),
                    body,
                }),
            }),
        id.clone()
            .prop_map(|call| Event::Answered { call, answer: None }),
        id.clone().prop_map(Event::SocketOpen),
        (id.clone(), any::<bool>(), bytes.clone())
            .prop_map(|(socket, text, data)| Event::SocketMessage { socket, text, data }),
        (
            id.clone(),
            proptest::option::of(any::<u16>()),
            proptest::option::of(any::<u16>())
        )
            .prop_map(|(socket, code, status)| Event::SocketClosed {
                socket,
                code,
                status
            }),
        (id.clone(), ".{0,40}", any::<bool>()).prop_map(|(peer, sdp, offer)| Event::Description {
            peer,
            sdp,
            offer
        }),
        (id.clone(), ".{0,40}").prop_map(|(peer, candidate)| Event::Candidate { peer, candidate }),
        (id.clone(), 0u16..4).prop_map(|(peer, channel)| Event::ChannelOpen { peer, channel }),
        (id.clone(), 0u16..4, bytes.clone()).prop_map(|(peer, channel, data)| {
            Event::ChannelMessage {
                peer,
                channel,
                data,
            }
        }),
        id.prop_map(Event::PeerClosed),
        bytes.prop_map(Event::PortFrame),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Whatever its host tells it, a place answers with actions and never panics.
    #[test]
    fn no_event_panics(
        events in proptest::collection::vec((0u64..5_000, any_event()), 0..120),
        expand_first in any::<bool>(),
    ) {
        let mut place = Place::new(Config {
            relay: super::common::RELAY.into(),
            name: [1, 2, 3, 4],
            random: [9; 32],
        });
        let mut now = T0;
        if expand_first {
            let _ = place.handle(now, Event::Expand(ROOT));
        }
        for (dt, e) in events {
            now += dt;
            let _ = place.handle(now, e);
            if let Some(d) = place.deadline() && d <= now {
                let _ = place.handle(now, Event::Tick);
            }
        }
    }

    /// Any set of hashes round-trips; no text makes the reader panic.
    #[test]
    fn held_round_trips_and_no_text_panics(
        set in proptest::collection::btree_set(any::<[u8; 32]>(), 0..40),
        text in ".{0,200}",
    ) {
        let held: Vec<[u8; 32]> = set.into_iter().collect();
        let encoded = bramble_meeting::encode_held(&held).unwrap();
        prop_assert_eq!(bramble_meeting::decode_held(&encoded), Ok(held));
        let _ = bramble_meeting::decode_held(&text);
        let _ = bramble_meeting::decode_held(&format!("bramble-held/1\n{text}"));
    }

    /// A node's `GET /held` answer (section 11.12): the hashes it lists, in any order and
    /// repeated, read ascending and once each, a `held` line can carry them; no text panics, and
    /// a line that is not a hash refuses the whole.
    #[test]
    fn a_nodes_held_answer_reads_as_a_set_and_no_text_panics(
        list in proptest::collection::vec(any::<[u8; 32]>(), 0..40),
        text in ".{0,200}",
    ) {
        let body: String = list
            .iter()
            .chain(list.first())
            .map(|h| format!("{}\n", h.iter().map(|b| format!("{b:02x}")).collect::<String>()))
            .collect();
        let set: std::collections::BTreeSet<[u8; 32]> = list.iter().copied().collect();
        let read = bramble_meeting::decode_node_held(&body).unwrap();
        prop_assert_eq!(&read, &set.into_iter().collect::<Vec<_>>());
        prop_assert!(bramble_meeting::encode_held(&read).is_some());
        let _ = bramble_meeting::decode_node_held(&text);
        let upper = format!("{body}{}\n", "A".repeat(64));
        prop_assert!(bramble_meeting::decode_node_held(&upper).is_err());
    }
}

/// What place `p` heard the others hold, in order.
fn heard(sim: &Sim, p: usize) -> Vec<Vec<[u8; 32]>> {
    sim.records[p]
        .actions
        .iter()
        .filter_map(|(_, a)| match a {
            Action::Heard { held, .. } => Some(held.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn what_a_place_holds_goes_to_each_link_as_it_opens_and_when_it_changes() {
    let held = vec![[1u8; 32], [2u8; 32]];
    let mut sim = Sim::new(Policy::default());
    sim.start(ROOT, 5);
    sim.deliver(0, Event::Held(held.clone()));
    sim.run_until(T0 + 7_000, |_| false);
    // A place that comes later hears it as its link opens.
    sim.start(ROOT, 5);
    sim.run_until(T0 + 240_000, |s| heard(s, 1).len() == 1);
    assert_eq!(heard(&sim, 1), vec![held.clone()]);
    // Told the same again, the place says nothing more; told something else, it tells it.
    sim.deliver(0, Event::Held(held.clone()));
    let more = vec![[1u8; 32], [2u8; 32], [3u8; 32]];
    sim.deliver(0, Event::Held(more.clone()));
    let now = sim.now;
    sim.run_until(now + 5_000, |s| heard(s, 1).len() == 2);
    assert_eq!(heard(&sim, 1), vec![held, more]);
    // Place 0 heard nothing: place 1 was told nothing to say.
    assert!(heard(&sim, 0).is_empty());
}

/// What place `p` heard, by link: (link, open, held), in order.
fn heard_by_link(sim: &Sim, p: usize) -> Vec<(u64, bool, Vec<[u8; 32]>)> {
    sim.records[p]
        .actions
        .iter()
        .filter_map(|(_, a)| match a {
            Action::Heard {
                link, open, held, ..
            } => Some((*link, *open, held.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn what_two_places_hold_is_heard_per_link_and_a_closed_link_is_said_gone() {
    let mut sim = three(6, 240_000);
    assert!(every_pair_linked(&sim));
    sim.deliver(1, Event::Held(vec![[1u8; 32]]));
    sim.deliver(2, Event::Held(vec![[2u8; 32]]));
    let now = sim.now;
    sim.run_until(now + 5_000, |s| heard_by_link(s, 0).len() == 2);
    let both = heard_by_link(&sim, 0);
    assert_eq!(both.len(), 2, "{both:?}");
    assert_ne!(both[0].0, both[1].0, "two places, two links");
    // Place 1 stops: place 0 hears its link gone, and only that one.
    let one = both
        .iter()
        .find(|(_, _, h)| *h == vec![[1u8; 32]])
        .map(|(l, _, _)| *l)
        .unwrap();
    sim.stop(1);
    let now = sim.now;
    sim.run_until(now + 60_000, |s| heard_by_link(s, 0).len() == 3);
    let all = heard_by_link(&sim, 0);
    assert_eq!(all.get(2), Some(&(one, false, Vec::new())), "{all:?}");
}

#[test]
fn a_held_text_is_read_back_and_nothing_else_is() {
    let held = vec![[0u8; 32], [7u8; 32], [0xff; 32]];
    let text = bramble_meeting::encode_held(&held).unwrap();
    assert!(text.starts_with("bramble-held/1\n{\"held\":[\""));
    assert_eq!(bramble_meeting::decode_held(&text), Ok(held.clone()));
    assert!(bramble_meeting::decode_held(&text.replace("/1", "/2")).is_err());
    assert!(bramble_meeting::decode_held(&text["bramble-held/1\n".len()..]).is_err());
    assert_eq!(bramble_meeting::encode_held(&[[7u8; 32], [0u8; 32]]), None);
}

/// A place whose every listen and request is refused (a relay that will not have it, a clock that
/// is off) opens at most six doorbell listens in any minute, every meeting of it together.
#[test]
fn a_place_refused_for_good_opens_at_most_six_listens_a_minute() {
    let mut place = Place::new(Config {
        relay: super::common::RELAY.into(),
        name: [1, 2, 3, 4],
        random: [7; 32],
    });
    let mut now = T0;
    let mut opened: Vec<Millis> = Vec::new();
    let mut queue = place.handle(now, Event::Expand(ROOT));
    let end = T0 + 300_000;
    let mut rounds = 0u32;
    while now < end {
        rounds += 1;
        assert!(rounds < 200_000, "the place never settles");
        if queue.is_empty() {
            now = place.deadline().unwrap_or(now + 1_000).max(now + 1);
            queue = place.handle(now, Event::Tick);
            continue;
        }
        for a in std::mem::take(&mut queue) {
            match a {
                Action::OpenSocket { socket, url, .. } => {
                    if url.ends_with("/listen") {
                        opened.push(now);
                    }
                    queue.extend(place.handle(
                        now,
                        Event::SocketClosed {
                            socket,
                            code: None,
                            status: Some(401),
                        },
                    ));
                }
                Action::Request(r) => queue.extend(place.handle(
                    now,
                    Event::Answered {
                        call: r.call,
                        answer: None,
                    },
                )),
                _ => {}
            }
        }
    }
    assert!(opened.len() > 6, "it kept trying: {} listens", opened.len());
    for (i, t) in opened.iter().enumerate() {
        let in_minute = opened[i..].iter().take_while(|u| **u < t + 60_000).count();
        assert!(
            in_minute <= 6,
            "{in_minute} listens in the minute from {}",
            t - T0
        );
    }
}
