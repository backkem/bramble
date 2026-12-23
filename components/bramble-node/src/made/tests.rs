//! A made app's Deployment held to the grant (decision 0077): the one the program writes taken,
//! with the mark and the grant's image; every bound tried and refused in its words.

use std::collections::BTreeMap;

use bramble_access::AppGrant;
use bramble_apps::{Deployment, desired_key};

use super::{GRANTED, Refused, apply, change, maker};

const IMAGE: &str = "script:1";

fn grant() -> AppGrant {
    AppGrant::from_fields(&format!(
        "app=agent prefix=agent-made- count=2 replicas=2 image={IMAGE}"
    ))
    .unwrap()
}

/// A made app's Deployment as a program writes it, with `edit` applied to its text.
fn text(name: &str, edit: impl Fn(String) -> String) -> String {
    edit(format!(
        r#"{{"apiVersion": "apps/v1", "kind": "Deployment",
  "metadata": {{"name": "{name}", "labels": {{"app": "{name}"}}}},
  "spec": {{"replicas": 2, "selector": {{"matchLabels": {{"app": "{name}"}}}},
    "template": {{"metadata": {{"labels": {{"app": "{name}"}}}},
      "spec": {{"containers": [{{"name": "{name}", "image": "{GRANTED}",
        "env": [{{"name": "app.bramble-app-script.listen", "value": "[::]:8080"}},
                {{"name": "app.bramble-app-script.place", "value": "apps/{name}-0123456789ab/"}},
                {{"name": "app.bramble-app-script.data", "value": "{name}"}}],
        "ports": [{{"containerPort": 8080}}]}}]}}}}}}}}"#
    ))
}

fn same(s: String) -> String {
    s
}

/// Desired state holding `apps`, each `(name, made by)`.
fn desired(apps: &[(&str, Option<&str>)]) -> BTreeMap<Vec<u8>, Vec<u8>> {
    apps.iter()
        .map(|(name, by)| {
            let t = match by {
                Some(by) => text(name, |s| {
                    s.replacen(
                        r#""labels": {"#,
                        &format!(r#""annotations": {{"bramble/made-by": "{by}"}}, "labels": {{"#),
                        1,
                    )
                }),
                None => text(name, |s| s.replace(GRANTED, IMAGE)),
            };
            (desired_key(name), t.into_bytes())
        })
        .collect()
}

fn refused(r: Result<(Vec<u8>, usize), Refused>) -> String {
    match r {
        Err(Refused::Bound(words)) => words,
        other => panic!("not refused by a bound: {other:?}"),
    }
}

#[test]
fn a_made_app_is_written_with_the_mark_and_the_grants_image() {
    let g = grant();
    let (written, made) = apply(
        &g,
        &desired(&[]),
        "agent-made-book",
        text("agent-made-book", same).as_bytes(),
    )
    .unwrap();
    assert_eq!(made, 1);
    let d = Deployment::parse(&written).unwrap();
    assert_eq!(d.made_by(), Some("agent"));
    assert_eq!(d.template().image(), IMAGE);
    assert_eq!(d.replicas(), 2);
    assert_eq!(d.template().env().len(), 3);
    // Desired state with it: the maker is read back; the same name again is a change, not new.
    let mut map = desired(&[]);
    map.insert(desired_key("agent-made-book"), written.clone());
    assert_eq!(
        maker(&map, "agent-made-book"),
        Some(Some("agent".to_owned()))
    );
    let (again, made) = apply(
        &g,
        &map,
        "agent-made-book",
        text("agent-made-book", same).as_bytes(),
    )
    .unwrap();
    assert_eq!((again, made), (written, 1));
    // The grant's hash named outright is taken too.
    let named = text("agent-made-two", |s| s.replace(GRANTED, IMAGE));
    assert_eq!(
        apply(&g, &map, "agent-made-two", named.as_bytes())
            .unwrap()
            .1,
        2
    );
}

#[test]
fn each_bound_is_refused_in_its_words() {
    let g = grant();
    let none = desired(&[]);
    let try_ = |name: &str, edit: &dyn Fn(String) -> String| {
        refused(apply(&g, &none, name, text(name, edit).as_bytes()))
    };
    assert_eq!(
        try_("other", &same),
        "a made app's name starts with agent-made-"
    );
    assert_eq!(
        try_("agent", &same),
        "a made app's name starts with agent-made-"
    );
    let r = |n: &'static str| {
        move |s: String| s.replacen(r#""replicas": 2"#, &format!(r#""replicas": {n}"#), 1)
    };
    assert_eq!(
        try_("agent-made-a", &r("3")),
        "a made app runs at most 2 replicas"
    );
    assert_eq!(
        try_("agent-made-a", &r("0")),
        "a made app runs at least one replica"
    );
    let hash = "sha256:".to_owned() + &"5".repeat(64);
    assert_eq!(
        try_("agent-made-a", &|s| s.replace(GRANTED, &hash)),
        "a made app runs script:1, the grant's image"
    );
    let env = |k: &str, v: &str| {
        let (k, v) = (k.to_owned(), v.to_owned());
        move |s: String| {
            s.replacen(
                r#""env": ["#,
                &format!(r#""env": [{{"name": "{k}", "value": "{v}"}}, "#),
                1,
            )
        }
    };
    assert_eq!(
        try_("agent-made-a", &env("app.bramble-app-script.steps", "on")),
        "a made app may not set app.bramble-app-script.steps"
    );
    assert_eq!(
        try_(
            "agent-made-a",
            &env("app.bramble-app-script.provider", "https://p.example/")
        ),
        "a made app may not set app.bramble-app-script.provider"
    );
    assert_eq!(
        try_("agent-made-a", &env("app.bramble-app-script.source", "x")),
        "a made app may not set app.bramble-app-script.source"
    );
    assert_eq!(
        try_("agent-made-a", &env("PATH", "/")),
        "a made app may not set PATH"
    );
    assert_eq!(
        try_("agent-made-a", &|s| s.replace(
            r#""value": "agent-made-a"}"#,
            r#""value": "agent"}"#
        )),
        "a made app's data is agent-made-a, its own bucket"
    );
    assert_eq!(
        try_(
            "agent-made-a",
            &env("app.bramble-app-script.pointer", "apps/agent.pointer")
        ),
        "a made app's pointer is apps/agent-made-a.pointer, its own pointer"
    );
    assert_eq!(
        try_("agent-made-a", &|s| s
            .replace("apps/agent-made-a-0123456789ab/", "apps/agent-x/")),
        "a made app's place is apps/agent-made-a-<12 hex>/, its own place"
    );
    assert_eq!(
        try_("agent-made-a", &|s| s.replace("[::]:8080", "[::]:9090")),
        "a made app's listen is [::]:8080, its one port"
    );
    // A setting given twice: `bramble-apps` refuses it already.
    let twice = text("agent-made-a", |s| {
        s.replacen(
            r#""env": ["#,
            r#""env": [{"name": "app.bramble-app-script.data", "value": "agent-made-a"}, "#,
            1,
        )
    });
    match apply(&g, &none, "agent-made-a", twice.as_bytes()) {
        Err(Refused::Invalid(words)) => assert!(words.contains("given twice"), "{words}"),
        other => panic!("{other:?}"),
    }
    let annotation = |k: &str| {
        let k = k.to_owned();
        move |s: String| {
            s.replacen(
                r#""labels": {"#,
                &format!(r#""annotations": {{"{k}": "x"}}, "labels": {{"#),
                1,
            )
        }
    };
    assert_eq!(
        try_("agent-made-a", &annotation("bramble/lan-name")),
        "a made app carries no annotation"
    );
    assert_eq!(
        try_("agent-made-a", &annotation("bramble/made-by")),
        "a made app carries no annotation"
    );
    let labels = "a made app's labels and selector are app: agent-made-a, and nothing else";
    assert_eq!(
        try_("agent-made-a", &|s| s.replace(
            r#""app": "agent-made-a""#,
            r#""app": "noticeboard""#
        )),
        labels
    );
    assert_eq!(
        try_("agent-made-a", &|s| s.replacen(
            r#""labels": {"app": "agent-made-a"}"#,
            r#""labels": {"app": "agent-made-a", "tier": "front"}"#,
            1
        )),
        labels
    );
    let container = "a made app's container is named agent-made-a and takes no args";
    assert_eq!(
        try_("agent-made-a", &|s| s.replacen(
            r#""name": "agent-made-a", "image""#,
            r#""name": "main", "image""#,
            1
        )),
        container
    );
    assert_eq!(
        try_("agent-made-a", &|s| s.replacen(
            r#""env": ["#,
            r#""args": ["--x"], "env": ["#,
            1
        )),
        container
    );
    let port = "a made app listens on one TCP port";
    assert_eq!(
        try_("agent-made-a", &|s| s.replace(
            r#"{"containerPort": 8080}"#,
            r#"{"containerPort": 8080}, {"containerPort": 9090}"#
        )),
        port
    );
    assert_eq!(
        try_("agent-made-a", &|s| s.replace(
            r#"{"containerPort": 8080}"#,
            r#"{"containerPort": 8080, "protocol": "UDP"}"#
        )),
        port
    );
    // A field outside the subset: `bramble-apps`' own words, `400`.
    let strategy = text("agent-made-a", |s| {
        s.replacen(
            r#""spec": {"replicas""#,
            r#""spec": {"strategy": {"type": "Recreate"}, "replicas""#,
            1,
        )
    });
    match apply(&g, &none, "agent-made-a", strategy.as_bytes()) {
        Err(Refused::Invalid(words)) => assert!(words.contains("spec.strategy"), "{words}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn names_that_nest_the_count_and_apps_it_did_not_make() {
    let g = grant();
    let map = desired(&[("agent-made-book", Some("agent")), ("noticeboard", None)]);
    let try_ = |name: &str| refused(apply(&g, &map, name, text(name, same).as_bytes()));
    assert_eq!(
        try_("agent-made-book-x"),
        "agent-made-book-x nests in agent-made-book, a made app's name"
    );
    let map2 = desired(&[("agent-made-book-x", Some("agent"))]);
    assert_eq!(
        refused(apply(
            &g,
            &map2,
            "agent-made-book",
            text("agent-made-book", same).as_bytes()
        )),
        "agent-made-book-x, a made app's name, nests in agent-made-book"
    );
    // An app under the prefix that nobody made, or another app made: not the agent's.
    let theirs = desired(&[("agent-made-own", None), ("agent-made-else", Some("other"))]);
    for name in ["agent-made-own", "agent-made-else"] {
        assert_eq!(
            refused(apply(&g, &theirs, name, text(name, same).as_bytes())),
            format!("{name} is not one agent made")
        );
        assert_eq!(
            change(&g, &theirs, name),
            Err(format!("{name} is not one agent made"))
        );
    }
    // A delete of the owner's app refused; of a made app, or of nothing, let through.
    assert_eq!(
        change(&g, &map, "noticeboard"),
        Err("noticeboard is not one agent made".to_owned())
    );
    assert_eq!(change(&g, &map, "agent-made-book"), Ok(()));
    assert_eq!(change(&g, &map, "agent-made-gone"), Ok(()));
    // The count: two made, a third refused, a change of one of the two taken.
    let full = desired(&[
        ("agent-made-a", Some("agent")),
        ("agent-made-b", Some("agent")),
    ]);
    assert_eq!(
        refused(apply(
            &g,
            &full,
            "agent-made-c",
            text("agent-made-c", same).as_bytes()
        )),
        "agent has made 2 apps, its grant's count"
    );
    assert_eq!(
        apply(
            &g,
            &full,
            "agent-made-a",
            text("agent-made-a", same).as_bytes()
        )
        .unwrap()
        .1,
        2
    );
}
