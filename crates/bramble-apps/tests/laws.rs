//! Laws of the reconciler, as property tests: placement is the same everywhere and moves
//! little; desired state is read the same everywhere, whatever the bytes; and on a small world
//! with deliveries in any order, the boxes settle on the placed ones without protocol action
//! ever taking an app below its wanted number of ready replicas.

mod common;

use std::collections::BTreeSet;

use bramble_apps::{Config, Deployment, Event, Health, Input, Reconciler, Record, desired_key};
use bramble_keys::NodeId;
use bramble_state::Time;
use common::{World, deployment, id, ranked, ranked_reserve_last};
use proptest::prelude::*;

/// A delivery order from bytes: each pick takes the next byte.
fn picker(bytes: Vec<u8>) -> impl FnMut(&[usize]) -> usize {
    let mut k = 0usize;
    move |busy: &[usize]| {
        let b = bytes.get(k % bytes.len().max(1)).copied().unwrap_or(0);
        k += 1;
        usize::from(b) % busy.len()
    }
}

/// A permutation of `0..n` from a seed (a small LCG; any order will do).
fn order(n: usize, seed: u64) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    let mut s = seed | 1;
    for i in (1..n).rev() {
        s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let j = (s >> 33) as usize % (i + 1);
        v.swap(i, j);
    }
    v
}

fn record(name: &str, replicas: u16, image: &str) -> Record {
    Record {
        key: desired_key(name),
        value: Some(deployment(name, replicas, image).into_bytes()),
    }
}

/// Where a node with these inputs, given in this order, places each app: its status's
/// `placed`, at time 0 (so no box is skipped).
fn placements(me: NodeId, inputs: Vec<Input>, apps: &[String]) -> Vec<Option<Vec<NodeId>>> {
    let mut r = Reconciler::boot(Config::default(), me, 1, Time::from_millis(0)).unwrap();
    for input in inputs {
        r.handle(Time::from_millis(0), input);
    }
    apps.iter().map(|a| r.status(a).map(|s| s.placed)).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every node computes the same placement from the same members, reserve set and desired
    /// state, in any order of arrival; and it is the document's: the first `replicas` of the
    /// members ranked by score, those in reserve after the others (decision 0031).
    #[test]
    fn every_node_places_alike_whatever_the_order(
        n in 2usize..9,
        reserve_bits in any::<u16>(),
        apps in prop::collection::vec((0u16..7, 0u8..4), 1..5),
        seeds in prop::collection::vec(any::<u64>(), 9),
    ) {
        let ids: Vec<NodeId> = (1..=n as u8).map(id).collect();
        let reserve: BTreeSet<NodeId> =
            (0..n).filter(|i| reserve_bits & (1 << i) != 0).map(|i| ids[i]).collect();
        let names: Vec<String> = apps.iter().enumerate().map(|(k, _)| format!("app-{k}")).collect();
        let mut inputs = vec![
            Input::Members(ids.clone()),
            Input::Reserve(reserve.iter().copied().collect()),
        ];
        for (k, (replicas, image)) in apps.iter().enumerate() {
            inputs.push(Input::Desired(vec![record(&names[k], *replicas, &format!("img:{image}"))]));
        }
        let members: BTreeSet<NodeId> = ids.iter().copied().collect();
        let want: Vec<Option<Vec<NodeId>>> = apps
            .iter()
            .enumerate()
            .map(|(k, (r, _))| {
                Some(
                    ranked_reserve_last(&names[k], &members, &reserve)
                        .into_iter()
                        .take(*r as usize)
                        .collect(),
                )
            })
            .collect();
        for (i, me) in ids.iter().enumerate() {
            let shuffled: Vec<Input> =
                order(inputs.len(), seeds[i]).into_iter().map(|k| inputs[k].clone()).collect();
            prop_assert_eq!(placements(*me, shuffled, &names), want.clone());
        }
    }

    /// A box more or less moves at most one replica of an app: one box in, one box out, and
    /// nothing at all if the box is not among the chosen.
    #[test]
    fn one_box_more_or_less_moves_at_most_one_replica(
        n in 1usize..12,
        replicas in 0usize..6,
        name in "[a-z][a-z0-9]{0,8}",
    ) {
        let all: Vec<NodeId> = (1..=(n + 1) as u8).map(id).collect();
        let before: BTreeSet<NodeId> = all[..n].iter().copied().collect();
        let after: BTreeSet<NodeId> = all.iter().copied().collect();
        let x = all[n];
        let chosen = |set: &BTreeSet<NodeId>| -> BTreeSet<NodeId> {
            ranked(&name, set).into_iter().take(replicas).collect()
        };
        let (b, a) = (chosen(&before), chosen(&after));
        prop_assert!(b.difference(&a).count() <= 1);
        prop_assert!(a.difference(&b).count() <= 1);
        if !a.contains(&x) {
            prop_assert_eq!(&a, &b);
        }
        // The crate places as the document does (checked above for many sets).
        let got = placements(all[0], vec![
            Input::Members(all.clone()),
            Input::Desired(vec![record(&name, replicas as u16, "i")]),
        ], std::slice::from_ref(&name));
        prop_assert_eq!(got, vec![Some(ranked(&name, &after).into_iter().take(replicas).collect())]);
    }

    /// Any bytes as desired state: no panic, and every node reads them the same way, accepted
    /// with the same template or refused with the same words.
    #[test]
    fn any_bytes_as_desired_state_read_alike(
        bytes in prop::collection::vec(any::<u8>(), 0..600),
        flips in prop::collection::vec((any::<u16>(), any::<u8>()), 0..4),
        from_valid in any::<bool>(),
    ) {
        let text = if from_valid {
            let mut t = deployment("web", 2, "img:1").into_bytes();
            for (at, b) in &flips {
                let at = *at as usize % t.len();
                t[at] = *b;
            }
            t
        } else {
            bytes
        };
        let once = Deployment::parse(&text);
        prop_assert_eq!(&once, &Deployment::parse(&text));
        let ids = [id(1), id(2)];
        let mut seen = Vec::new();
        for me in ids {
            let mut r = Reconciler::boot(Config::default(), me, 1, Time::from_millis(0)).unwrap();
            r.handle(Time::from_millis(0), Input::Members(ids.to_vec()));
            let out = r.handle(Time::from_millis(0), Input::Desired(vec![Record {
                key: desired_key("web"),
                value: Some(text.clone()),
            }]));
            let refused: Vec<String> = out
                .into_iter()
                .filter_map(|o| match o {
                    bramble_apps::Output::Event(Event::Refused { why, .. }) => Some(why),
                    _ => None,
                })
                .collect();
            seen.push((r.status("web").map(|s| (s.replicas, s.template)), refused));
        }
        prop_assert_eq!(&seen[0], &seen[1]);
        match once {
            Ok(d) if d.name() == "web" => {
                prop_assert_eq!(seen[0].0, Some((d.replicas(), d.template().id())));
            }
            // A manifest that reads well but names another app than its key (a flip in
            // `metadata.name`) is refused, and the refusal says the name it found.
            Ok(d) => {
                prop_assert_eq!(seen[0].0, None);
                prop_assert_eq!(&seen[0].1, &vec![format!("its metadata.name is {:?}", d.name())]);
            }
            Err(_) => prop_assert_eq!(seen[0].0, None),
        }
    }

    /// A field outside the subset is refused by its path when it asks for something, and
    /// ignored when it is null, {} or [].
    #[test]
    fn the_subset_names_what_it_refuses(
        place in 0usize..4,
        field in "[a-z][a-zA-Z]{0,10}",
        empty in 0u8..4,
    ) {
        let (anchor, path) = [
            (r#""kind":"Deployment","#, ""),
            (r#""metadata":{"#, "metadata."),
            (r#""spec":{"#, "spec."),
            (r#""containers":[{"#, "spec.template.spec.containers[0]."),
        ][place];
        let known = ["apiVersion", "kind", "metadata", "spec", "name", "namespace", "labels",
            "annotations", "replicas", "selector", "template", "image", "args", "env", "ports"];
        prop_assume!(!known.contains(&field.as_str()));
        let value = ["null", "{}", "[]", r#"{"maxSurge":1}"#][empty as usize];
        let base = deployment("web", 2, "img:1");
        let text = base.replacen(anchor, &format!("{anchor}\"{field}\":{value},"), 1);
        prop_assert_ne!(&text, &base);
        let got = Deployment::parse(text.as_bytes());
        if empty < 3 {
            let want = Deployment::parse(base.as_bytes()).unwrap();
            prop_assert_eq!(got.unwrap().template().id(), want.template().id());
        } else {
            let err = got.unwrap_err();
            prop_assert_eq!(err.unsupported(), &[format!("{path}{field}")][..]);
        }
    }

    /// On a small world, with deliveries in any order, a run of applies, new images, new counts
    /// and deletes settles on exactly the placed boxes: one ready replica each of the current
    /// template, published, and nothing anywhere else. A box in reserve runs one only where
    /// every box not in reserve does.
    #[test]
    fn the_world_settles_on_the_chosen_boxes(
        n in 2usize..6,
        reserve_bits in any::<u8>(),
        ops in prop::collection::vec((0usize..6, 0u8..4, 0u16..5, 0u8..3), 1..8),
        delivery in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let mut w = World::new(n);
        let reserve: BTreeSet<usize> = (0..n).filter(|i| reserve_bits & (1 << i) != 0).collect();
        w.set_reserve(reserve.clone());
        let mut pick = picker(delivery);
        for (at, what, replicas, app) in ops {
            let at = at % n;
            let name = format!("a{app}");
            // A delete given to a box that has not heard of the app yet is answered "not found"
            // and changes nothing; what is wanted is read from the map at the end.
            let input = match what {
                0 => Input::Delete { request: 1, name },
                _ => Input::Apply {
                    request: 1,
                    text: deployment(&name, replicas, &format!("img:{what}")).into_bytes(),
                },
            };
            w.give(at, input);
            // Some of it gets through before the next change.
            for _ in 0..(at * 7) {
                let busy: Vec<usize> = (0..n).filter(|&i| !w.inbox[i].is_empty()).collect();
                if busy.is_empty() { break; }
                let i = busy[pick(&busy) % busy.len()];
                if let Some(Input::Replica { replica, event: bramble_apps::ReplicaEvent::Ready { .. } }) = w.inbox[i].front()
                    && let Some(run) = w.running.get_mut(&(i, *replica)) {
                    run.ready = true;
                }
                w.deliver(i);
            }
        }
        w.pass(1_000, &mut pick);
        let members: BTreeSet<NodeId> = w.ids.iter().copied().collect();
        let in_reserve: BTreeSet<NodeId> = reserve.iter().map(|&i| w.ids[i]).collect();
        let wanted: std::collections::BTreeMap<String, Option<Deployment>> = w
            .map
            .iter()
            .map(|(k, v)| {
                let name = String::from_utf8(k[b"apps/".len()..].to_vec()).unwrap();
                (name, v.as_ref().map(|v| Deployment::parse(v).unwrap()))
            })
            .collect();
        for (name, want) in &wanted {
            let on = w.ready_on(name);
            match want {
                None => {
                    prop_assert!(on.is_empty() && w.replicas_of(name) == 0);
                    prop_assert!(!w.endpoints.keys().any(|(_, a)| a == name));
                }
                Some(d) => {
                    let chosen: BTreeSet<usize> = ranked_reserve_last(name, &members, &in_reserve)
                        .into_iter()
                        .take(d.replicas() as usize)
                        .map(|id| w.ids.iter().position(|x| *x == id).unwrap())
                        .collect();
                    prop_assert_eq!(&on, &chosen, "{} ready on the wrong boxes", name);
                    prop_assert_eq!(w.replicas_of(name), chosen.len());
                    let template = d.template().id();
                    let published: BTreeSet<usize> = w
                        .endpoints
                        .iter()
                        .filter(|((_, a), t)| a == name && t.0 == template)
                        .map(|((b, _), _)| *b)
                        .collect();
                    prop_assert_eq!(&published, &chosen);
                    prop_assert!(w.running.values().all(|run| run.app != *name || run.template == template));
                    // A box in reserve runs one only where every box not in reserve does.
                    if !chosen.is_disjoint(&reserve) {
                        prop_assert!((0..n).filter(|i| !reserve.contains(i)).all(|i| chosen.contains(&i)));
                    }
                }
            }
        }
        prop_assert!(w.endpoints.keys().all(|(_, a)| wanted.get(a).is_some_and(Option::is_some)));
    }

    /// A new image, delivered in any order and changed again mid-way: no box stops a ready
    /// replica while fewer than the wanted number of others are ready.
    #[test]
    fn an_update_never_takes_an_app_below_its_count(
        n in 2usize..6,
        replicas in 1u16..4,
        images in prop::collection::vec(0u8..9, 1..4),
        delivery in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let mut w = World::new(n);
        let mut pick = picker(delivery);
        w.give(0, Input::Apply { request: 1, text: deployment("web", replicas, "img:start").into_bytes() });
        w.pass(1_000, &mut pick);
        let want = usize::from(replicas).min(n);
        prop_assert_eq!(w.ready_on("web").len(), want);
        for (k, image) in images.iter().enumerate() {
            let at = k % n;
            w.give(at, Input::Apply { request: 2, text: deployment("web", replicas, &format!("img:{image}")).into_bytes() });
            for _ in 0..k * 5 {
                let busy: Vec<usize> = (0..n).filter(|&i| !w.inbox[i].is_empty()).collect();
                if busy.is_empty() { break; }
                let i = busy[pick(&busy) % busy.len()];
                if let Some(Input::Replica { replica, event: bramble_apps::ReplicaEvent::Ready { .. } }) = w.inbox[i].front()
                    && let Some(run) = w.running.get_mut(&(i, *replica)) {
                    run.ready = true;
                }
                w.deliver(i);
            }
        }
        w.pass(2_000, &mut pick);
        for s in &w.stops {
            prop_assert!(s.left >= want, "{:?} left {} ready, {} wanted", s, s.left, want);
        }
        prop_assert_eq!(w.ready_on("web").len(), want);
        prop_assert_eq!(w.replicas_of("web"), want);
    }

    /// A chosen box is lost: after the stand-in interval another box stands in; the box comes
    /// back with nothing running, and the stand-in steps back only once the box is ready again.
    /// No stop leaves fewer than the wanted number ready.
    #[test]
    fn a_stand_in_steps_back_only_once_the_box_is_ready(
        n in 3usize..7,
        replicas in 1u16..3,
        delivery in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let mut w = World::new(n);
        let mut pick = picker(delivery);
        w.give(0, Input::Apply { request: 1, text: deployment("web", replicas, "img:1").into_bytes() });
        w.pass(1_000, &mut pick);
        let first: BTreeSet<usize> = w.ready_on("web");
        let lost = *first.iter().next().unwrap();
        w.lose(lost);
        let stand_in = Config::default().stand_in;
        w.pass(1_000 + stand_in + 1_000, &mut pick);
        let during = w.ready_on("web");
        prop_assert_eq!(during.len(), usize::from(replicas));
        prop_assert!(!during.contains(&lost));
        let stood: Vec<usize> = during.difference(&first).copied().collect();
        prop_assert_eq!(stood.len(), 1);
        let stood_in = w.events.iter().any(|(b, e)| *b == stood[0] && matches!(e, Event::StandIn { .. }));
        prop_assert!(stood_in);
        w.stops.clear();
        w.restore(lost);
        w.pass(w.now + 2_000, &mut pick);
        for s in &w.stops {
            prop_assert!(s.left >= usize::from(replicas), "{:?}", s);
        }
        prop_assert_eq!(w.ready_on("web"), first.clone());
        let stepped = w.events.iter().any(|(b, e)| *b == stood[0] && matches!(e, Event::StepBack { .. }));
        prop_assert!(stepped);
        prop_assert!(w.endpoints.keys().all(|(b, _)| first.contains(b)));
    }
}

#[test]
fn health_never_moves_the_chosen_boxes() {
    let ids: Vec<NodeId> = (1..=5u8).map(id).collect();
    let mut r = Reconciler::boot(Config::default(), ids[0], 1, Time::from_millis(0)).unwrap();
    r.handle(Time::from_millis(0), Input::Members(ids.clone()));
    r.handle(
        Time::from_millis(0),
        Input::Desired(vec![record("web", 2, "i")]),
    );
    let chosen: Vec<NodeId> = ranked("web", &ids.iter().copied().collect())
        .into_iter()
        .take(2)
        .collect();
    // Every other box up, then down for less than the stand-in interval, then up again: the
    // placement is the chosen boxes throughout.
    for &n in &ids[1..] {
        r.handle(
            Time::from_millis(0),
            Input::Health {
                node: n,
                health: Health::Up,
            },
        );
        r.handle(
            Time::from_millis(0),
            Input::Incarnation {
                node: n,
                incarnation: 1,
            },
        );
    }
    let publish = |r: &mut Reconciler, at: u64| {
        let endpoints = ids[1..]
            .iter()
            .map(|n| bramble_apps::Endpoint {
                node: *n,
                app: "web".into(),
                template: r.status("web").map(|s| s.template),
                incarnation: 1,
            })
            .collect();
        r.handle(Time::from_millis(at), Input::Endpoints(endpoints));
    };
    publish(&mut r, 0);
    assert_eq!(r.status("web").unwrap().placed, chosen);
    for &n in &ids[1..] {
        r.handle(
            Time::from_millis(10),
            Input::Health {
                node: n,
                health: Health::Down,
            },
        );
        assert_eq!(r.status("web").unwrap().placed, chosen);
    }
    r.handle(Time::from_millis(29_000), Input::Tick);
    assert_eq!(r.status("web").unwrap().placed, chosen);
    for &n in &ids[1..] {
        r.handle(
            Time::from_millis(29_500),
            Input::Health {
                node: n,
                health: Health::Up,
            },
        );
    }
    r.handle(Time::from_millis(90_000), Input::Tick);
    assert_eq!(r.status("web").unwrap().placed, chosen);
}

proptest! {
    /// An image's one object key (decision 0072): the key of any digest names that digest's
    /// reference back, and any bytes name a reference only if they are exactly its key, never a
    /// panic.
    #[test]
    fn an_image_key_names_its_reference_and_nothing_else(
        digest in any::<[u8; 32]>(),
        noise in proptest::collection::vec(any::<u8>(), 0..90),
    ) {
        let image = bramble_apps::ImageRef::of_digest(&digest);
        prop_assert_eq!(bramble_apps::ImageRef::from_key(&image.key()), Some(image.clone()));
        let mut longer = image.key();
        longer.push(b'0');
        prop_assert_eq!(bramble_apps::ImageRef::from_key(&longer), None);
        if let Some(r) = bramble_apps::ImageRef::from_key(&noise) {
            prop_assert_eq!(r.key(), noise);
        }
    }
}
