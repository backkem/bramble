//! A state nobody's box has, to look at and to test with.

use std::sync::Arc;

use crate::state::{
    Browser, Draws, From, Health, Held, Here, Key, Leaves, Line, Member, MeshApp, Own, Place,
    Relay, Replica, Runs, Standing, State, Way,
};

const STUDY: &str = "7be0d4419ac25f630123456789abcdef";
const ATTIC: &str = "c2a790e15b33f8040123456789abcdef";
const PHONE: &str = "4f2a91c077be02d50123456789abcdef";

/// A computer called Study, one of three boxes, with two apps of its mesh and two of its own.
pub fn computer() -> State {
    let member = |id: &str, name: &str, this: bool| Member {
        id: id.into(),
        name: Some(name.into()),
        health: Health::Up,
        since: None,
        way: (!this).then_some(Way::Direct),
        this,
    };
    let app = |name: &str, on: &[&str]| MeshApp {
        name: name.into(),
        opens: Some(format!("{name}.localhost").into()),
        wanted: on.len(),
        replicas: on
            .iter()
            .map(|on| Replica {
                on: (*on).into(),
                ready: true,
            })
            .collect(),
        why: None,
        draws: Draws::No,
    };
    let own = |id: &str, name: &str, from| Own {
        id: id.into(),
        name: name.into(),
        about: "".into(),
        from,
        mark: "5b8e13f2".repeat(8).into(),
        shows: None,
        unopened: None,
        parts: None,
        hears: false,
        goes: "".into(),
        place: Place::Inside,
    };
    let line = |text: &str, told| Line {
        text: Arc::from(text),
        told,
    };
    State {
        here: Here::Computer,
        runs: Runs::Running,
        id: Some(STUDY.into()),
        name: Some("Study".into()),
        mesh: Standing::In("91d2c05e7f3ab864".into()),
        members: vec![
            member(STUDY, "Study", true),
            member(PHONE, "Phone", false),
            member(ATTIC, "Attic", false),
        ],
        held: Some(Held {
            objects: 12,
            bytes: 3_140_000,
            only_here: 0,
        }),
        apps: Some(vec![
            app("noticeboard", &[STUDY, PHONE, ATTIC]),
            app("pages", &[STUDY, ATTIC]),
        ]),
        browser: Browser::Open,
        own: vec![
            own("thicket", "Thicket", From::Build),
            own("lanterns", "Lanterns", From::File),
        ],
        leaves: Leaves::No,
        keeps: true,
        stays: Some("Stay up when this window is closed"),
        starts: Some(false),
        key: Key::Kept,
        relay: Some(Relay {
            host: "relay.example".into(),
            says: "linked to one place".into(),
            well: true,
        }),
        lines: vec![
            line("host started bramble-node", false),
            line("host meets relay.example", false),
            line("host member up 4f2a91c077be02d5", false),
            line("host member up c2a790e15b33f804", false),
            line("host app-ready pages", false),
            line("host app-ready noticeboard", false),
            line("All three boxes are up.", true),
        ],
        ..State::default()
    }
}
