//! A few readable examples of the reconciler, which double as documentation.

mod common;

use bramble_apps::{
    Config, Deployment, Error, Event, Input, Output, Reconciler, Record, Reply, desired_key,
};
use bramble_state::Time;
use common::{World, deployment, id};

fn pass_all(w: &mut World, until: u64) {
    w.pass(until, |_| 0);
}

#[test]
fn a_deployment_outside_the_subset_is_refused_by_name() {
    let text = deployment("web", 2, "img:1")
        .replacen(
            r#""spec":{"#,
            r#""spec":{"strategy":{"type":"RollingUpdate"},"#,
            1,
        )
        .replacen(
            r#""image":"img:1""#,
            r#""image":"img:1","resources":{"limits":{"cpu":"1"}}"#,
            1,
        );
    let err = Deployment::parse(text.as_bytes()).unwrap_err();
    assert_eq!(
        err.unsupported(),
        [
            "spec.strategy".to_string(),
            "spec.template.spec.containers[0].resources".to_string()
        ]
    );
    assert_eq!(
        err.to_string(),
        "not supported: spec.strategy, spec.template.spec.containers[0].resources"
    );

    let bad = deployment("Web", 99, "img 1");
    let err = Deployment::parse(bad.as_bytes()).unwrap_err();
    assert_eq!(
        err.problems(),
        [
            "metadata.name must be 1 to 63 of a-z 0-9 -, a letter or digit at each end",
            "spec.replicas must be an integer from 0 to 16",
            "spec.template.spec.containers[0].image must be 1 to 255 bytes of printable ASCII \
             without spaces"
        ]
    );
}

#[test]
fn an_app_states_its_lan_name_or_is_known_by_its_own() {
    // No annotation: the app's own name (decision 0030).
    let plain = Deployment::parse(deployment("board", 2, "img:1").as_bytes()).unwrap();
    assert_eq!(plain.lan_name(), "board");
    // The annotation `bramble/lan-name` states a vanity name; the template is the same, so a
    // new name restarts nothing.
    let named = deployment("board", 2, "img:1").replacen(
        r#""metadata":{"#,
        r#""metadata":{"annotations":{"bramble/lan-name":"noticeboard"},"#,
        1,
    );
    let named = Deployment::parse(named.as_bytes()).unwrap();
    assert_eq!(named.lan_name(), "noticeboard");
    assert_eq!(named.template().id(), plain.template().id());
    // A name that is not a DNS label is refused, like any other problem.
    let bad = deployment("board", 2, "img:1").replacen(
        r#""metadata":{"#,
        r#""metadata":{"annotations":{"bramble/lan-name":"Notice.board"},"#,
        1,
    );
    let err = Deployment::parse(bad.as_bytes()).unwrap_err();
    assert_eq!(
        err.problems(),
        [
            "metadata.annotations.bramble/lan-name must be 1 to 63 of a-z 0-9 -, a letter or digit \
          at each end"
        ]
    );
}

#[test]
fn labels_are_kept_and_a_made_app_names_its_maker() {
    // Labels, the selector and annotations change nothing a replica runs, and are kept as written
    // so that a node can hold a made app's Deployment to its shape (decision 0077).
    let plain = Deployment::parse(deployment("board", 2, "img:1").as_bytes()).unwrap();
    assert_eq!(plain.made_by(), None);
    let made = deployment("board", 2, "img:1").replacen(
        r#""metadata":{"#,
        r#""metadata":{"labels":{"app":"board","tier":"x"},"annotations":{"bramble/made-by":"agent"},"#,
        1,
    );
    let made = Deployment::parse(made.as_bytes()).unwrap();
    assert_eq!(made.made_by(), Some("agent"));
    assert_eq!(made.template().id(), plain.template().id());
    let l = made.labels();
    assert_eq!(l.labels.get("tier").map(String::as_str), Some("x"));
    assert_eq!(l.annotations.len(), 1);
    assert_eq!(l.selector, plain.labels().selector);
    assert_eq!(l.template, plain.labels().template);
    assert!(!l.selector.is_empty() && !l.template.is_empty());
}

#[test]
fn what_kubectl_writes_for_nothing_is_taken() {
    // `kubectl create deployment --dry-run=client -o json` writes empty fields like these.
    let text = deployment("web", 2, "img:1")
        .replacen(
            r#""metadata":{"#,
            r#""metadata":{"creationTimestamp":null,"#,
            1,
        )
        .replacen(r#""spec":{"#, r#""spec":{"strategy":{},"#, 1)
        .replacen(r#""image":"img:1""#, r#""image":"img:1","resources":{}"#, 1)
        .replacen(
            r#""kind":"Deployment","#,
            r#""kind":"Deployment","status":{},"#,
            1,
        );
    let d = Deployment::parse(text.as_bytes()).unwrap();
    assert_eq!((d.name(), d.replicas()), ("web", 2));
    assert_eq!(d.template().image(), "img:1");
}

#[test]
fn an_apply_is_written_as_given_and_answered_once_durable() {
    let me = id(1);
    let mut r = Reconciler::boot(Config::default(), me, 1, Time::from_millis(0)).unwrap();
    let t = Time::from_millis(0);
    r.handle(t, Input::Members(vec![me]));
    let text = deployment("web", 1, "img:1").into_bytes();
    let out = r.handle(
        t,
        Input::Apply {
            request: 7,
            text: text.clone(),
        },
    );
    let [Output::Write { request: 7, change }] = out.as_slice() else {
        panic!("{out:?}");
    };
    assert_eq!(change.key(), b"apps/web");
    assert_eq!(change.value(), Some(text.as_slice()));
    let out = r.handle(
        t,
        Input::Written {
            request: 7,
            written: true,
        },
    );
    assert_eq!(
        out,
        [Output::Reply {
            request: 7,
            reply: Reply::Applied
        }]
    );

    // Refused text writes nothing.
    let out = r.handle(
        t,
        Input::Apply {
            request: 8,
            text: b"{}".to_vec(),
        },
    );
    assert!(matches!(
        out.as_slice(),
        [Output::Reply {
            request: 8,
            reply: Reply::Refused(Error::Invalid(_))
        }]
    ));
}

#[test]
fn scale_up_and_down() {
    let mut w = World::new(5);
    w.give(
        0,
        Input::Apply {
            request: 1,
            text: deployment("web", 2, "img:1").into_bytes(),
        },
    );
    pass_all(&mut w, 1_000);
    let two = w.ready_on("web");
    assert_eq!(two.len(), 2);

    w.give(
        3,
        Input::Apply {
            request: 2,
            text: deployment("web", 3, "img:1").into_bytes(),
        },
    );
    pass_all(&mut w, 2_000);
    let three = w.ready_on("web");
    assert_eq!(three.len(), 3);
    assert!(two.is_subset(&three), "scaling up moves nothing");

    w.give(
        4,
        Input::Apply {
            request: 3,
            text: deployment("web", 1, "img:1").into_bytes(),
        },
    );
    pass_all(&mut w, 3_000);
    let one = w.ready_on("web");
    assert_eq!(one.len(), 1);
    assert!(
        one.is_subset(&two),
        "the first-ranked box keeps its replica"
    );
    assert!(w.stops.iter().all(|s| s.left >= 1));
    assert_eq!(w.endpoints.len(), 1);
}

#[test]
fn a_deleted_app_stops_everywhere() {
    let mut w = World::new(4);
    w.give(
        0,
        Input::Apply {
            request: 1,
            text: deployment("web", 3, "img:1").into_bytes(),
        },
    );
    pass_all(&mut w, 1_000);
    assert_eq!(w.ready_on("web").len(), 3);
    w.give(
        2,
        Input::Delete {
            request: 2,
            name: "web".into(),
        },
    );
    pass_all(&mut w, 2_000);
    assert_eq!(w.replicas_of("web"), 0);
    assert!(w.endpoints.is_empty());
    assert_eq!(w.map.get(&desired_key("web")), Some(&None));
}

#[test]
fn a_box_that_cannot_run_it_says_so_and_another_stands_in() {
    let mut w = World::new(4);
    // Find the first chosen box, and make its starts fail before the app exists.
    w.give(
        0,
        Input::Apply {
            request: 1,
            text: deployment("web", 1, "img:1").into_bytes(),
        },
    );
    let chosen = {
        let mut probe = World::new(4);
        probe.give(
            0,
            Input::Apply {
                request: 1,
                text: deployment("web", 1, "img:1").into_bytes(),
            },
        );
        pass_all(&mut probe, 1_000);
        *probe.ready_on("web").iter().next().unwrap()
    };
    w.failing.insert(chosen);
    pass_all(&mut w, 10_000);
    assert!(w.ready_on("web").is_empty());
    assert!(
        w.events
            .iter()
            .any(|(b, e)| *b == chosen && matches!(e, Event::CannotRun { .. }))
    );
    // Nobody stands in before the box has gone without a ready replica for the interval.
    pass_all(&mut w, 40_000);
    let on = w.ready_on("web");
    assert_eq!(on.len(), 1);
    assert!(!on.contains(&chosen));
    // The box can run it again: it does, and the stand-in steps back.
    w.failing.clear();
    pass_all(&mut w, 80_000);
    assert_eq!(w.ready_on("web"), [chosen].into());
    assert!(w.stops.iter().all(|s| s.left >= 1));
}

#[test]
fn a_restarted_box_withdraws_what_it_published_before() {
    let mut w = World::new(3);
    w.give(
        0,
        Input::Apply {
            request: 1,
            text: deployment("web", 3, "img:1").into_bytes(),
        },
    );
    pass_all(&mut w, 1_000);
    assert_eq!(w.endpoints.len(), 3);
    // Box 2 restarts at once: its replica is gone, its endpoint is still in the map.
    w.running.retain(|(b, _), _| *b != 2);
    w.restore(2);
    // It is handed the members, the reserve set, the desired state (it starts a replica), the
    // others' incarnations and the endpoints, its own stale one among them, which it
    // withdraws. The others take the stale record as from an earlier boot meanwhile.
    for _ in 0..6 {
        w.deliver(2);
    }
    assert!(!w.endpoints.contains_key(&(2, "web".to_string())));
    // Once its new replica is ready it publishes again.
    pass_all(&mut w, 2_000);
    assert_eq!(w.ready_on("web").len(), 3);
    assert_eq!(w.endpoints.len(), 3);
}

#[test]
fn desired_state_another_tool_wrote_wrong_is_not_run() {
    let me = id(1);
    let mut r = Reconciler::boot(Config::default(), me, 1, Time::from_millis(0)).unwrap();
    let t = Time::from_millis(0);
    r.handle(t, Input::Members(vec![me]));
    let out = r.handle(
        t,
        Input::Desired(vec![Record {
            key: desired_key("web"),
            value: Some(deployment("other", 1, "img:1").into_bytes()),
        }]),
    );
    assert_eq!(
        out,
        [Output::Event(Event::Refused {
            app: "web".into(),
            why: "its metadata.name is \"other\"".into()
        })]
    );
    assert!(r.status("web").is_none());
}

#[test]
fn replicas_spread_over_sites_and_a_stand_in_keeps_the_spread() {
    let mut w = World::new(4);
    // Boxes 0 and 1 at site `a`, 2 and 3 at site `b`.
    let site = |i: usize| if i < 2 { b"a".to_vec() } else { b"b".to_vec() };
    let sites: Vec<_> = (0..4).map(|i| (w.ids[i], site(i))).collect();
    for i in 0..4 {
        w.give(i, Input::Sites(sites.clone()));
    }
    w.give(
        0,
        Input::Apply {
            request: 1,
            text: deployment("web", 2, "img:1").into_bytes(),
        },
    );
    pass_all(&mut w, 1_000);
    let on = w.ready_on("web");
    assert_eq!(on.len(), 2);
    let at: std::collections::BTreeSet<Vec<u8>> = on.iter().map(|i| site(*i)).collect();
    assert_eq!(at.len(), 2, "one replica at each site: {on:?}");
    // The box at site `b` is lost: the other box at `b` stands in, not a second one at `a`.
    let lost = *on.iter().find(|i| **i >= 2).unwrap();
    let spare = 5 - lost;
    w.lose(lost);
    pass_all(&mut w, 40_000);
    let on = w.ready_on("web");
    assert_eq!(on.len(), 2);
    assert!(
        on.contains(&spare),
        "the stand-in is at the lost box's site: {on:?}"
    );
    assert!(
        w.events
            .iter()
            .any(|(b, e)| *b == spare && *e == Event::StandIn { app: "web".into() })
    );
}

#[test]
fn an_app_by_reference_runs_only_where_images_run() {
    // Decision 0070: boxes 0 to 2 state that they run images by reference; box 3 (a tab, say)
    // does not, and is never asked to run an app by reference, however placement ranks it.
    let image = bramble_apps::ImageRef::of(b"a component").to_string();
    let mut w = World::new(4);
    let runs: Vec<_> = (0..3).map(|i| w.ids[i]).collect();
    for i in 0..4 {
        w.give(i, Input::RunsImages(runs.clone()));
    }
    w.give(
        0,
        Input::Apply {
            request: 1,
            text: deployment("web", 3, &image).into_bytes(),
        },
    );
    // A catalog app beside it is placed over all four, as before.
    w.give(
        0,
        Input::Apply {
            request: 2,
            text: deployment("old", 4, "img:1").into_bytes(),
        },
    );
    pass_all(&mut w, 1_000);
    assert_eq!(w.ready_on("web"), [0, 1, 2].into());
    assert_eq!(w.ready_on("old"), [0, 1, 2, 3].into());
    // One of them is lost: nobody stands in, since box 3 runs no images by reference.
    w.lose(1);
    pass_all(&mut w, 40_000);
    assert_eq!(w.ready_on("web"), [0, 2].into());
    assert!(
        !w.events
            .iter()
            .any(|(b, e)| *b == 3 && matches!(e, Event::StandIn { app } if app == "web"))
    );
}

#[test]
fn an_app_by_reference_with_no_member_that_runs_images_is_placed_nowhere_and_says_so() {
    let image = bramble_apps::ImageRef::of(b"a component").to_string();
    let mut w = World::new(2);
    w.give(
        0,
        Input::Apply {
            request: 1,
            text: deployment("web", 2, &image).into_bytes(),
        },
    );
    pass_all(&mut w, 1_000);
    assert!(w.ready_on("web").is_empty());
    let said = |w: &World, b: usize| {
        w.events
            .iter()
            .filter(|(at, e)| *at == b && matches!(e, Event::Unplaced { app, .. } if app == "web"))
            .count()
    };
    assert_eq!((said(&w, 0), said(&w, 1)), (1, 1), "once on each box");
    // A malformed reference is refused at apply, by path.
    let mut r = Reconciler::boot(Config::default(), id(1), 1, Time::from_millis(0)).unwrap();
    r.handle(Time::from_millis(0), Input::Members(vec![id(1)]));
    let bad = deployment("web", 1, "sha256:abc");
    let out = r.handle(
        Time::from_millis(0),
        Input::Apply {
            request: 9,
            text: bad.into_bytes(),
        },
    );
    assert!(out.iter().any(|o| matches!(
        o,
        Output::Reply { reply: Reply::Refused(Error::Invalid(why)), .. } if why.to_string().contains("sha256:")
    )), "{out:?}");
    // Once a member runs images, it is placed there.
    let runs = vec![w.ids[1]];
    for i in 0..2 {
        w.give(i, Input::RunsImages(runs.clone()));
    }
    pass_all(&mut w, 2_000);
    assert_eq!(w.ready_on("web"), [1].into());
}
