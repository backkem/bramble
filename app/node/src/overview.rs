//! What the box's host says of its mesh ([`Overview`], decision 0092), as the screens show it: the
//! apps, the boxes, what this one holds, and whether its browser can open the apps.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bramble_native_host::Overview;
use bramble_native_host::overview::{App, Browser, Peer, State, Way};
use screens::{Draws, Health, Held, Here, Member, MeshApp, Replica};

/// The mesh, as far as the screens' state is made of it.
pub(crate) struct Shows {
    pub(crate) members: Vec<Member>,
    pub(crate) held: Option<Held>,
    pub(crate) apps: Option<Vec<MeshApp>>,
    pub(crate) browser: screens::Browser,
}

impl Shows {
    /// What `overview` shows; `now` by the system's clock, the one on the wall being `east` seconds ahead of UTC.
    pub(crate) fn of(here: Here, overview: Option<&Overview>, now: SystemTime, east: i64) -> Shows {
        // Of a box that is in no mesh it says nothing of one.
        let Some(overview) = overview.filter(|overview| !overview.boxes.is_empty()) else {
            return Shows {
                members: Vec::new(),
                held: None,
                apps: None,
                browser: screens::Browser::Opening,
            };
        };
        let objects = overview.objects;
        Shows {
            members: overview
                .boxes
                .iter()
                .map(|b| member(b, now, east))
                .collect(),
            held: Some(Held {
                objects: objects.held,
                bytes: objects.bytes,
                only_here: objects.unsafe_here,
            }),
            apps: Some((overview.apps.iter()).map(|of| app(here, of)).collect()),
            browser: match &overview.browser {
                Browser::Open(_) => screens::Browser::Open,
                Browser::Refused(words) => screens::Browser::Shut(shut(here, words)),
                _ => screens::Browser::Opening,
            },
        }
    }
}

/// The apps `overview` told of, and not where they run.
pub(crate) fn apps_alone(here: Here, overview: &Overview) -> Vec<MeshApp> {
    let alone = |of: &App| MeshApp {
        replicas: Vec::new(),
        why: None,
        ..app(here, of)
    };
    overview.apps.iter().map(alone).collect()
}

/// Why nothing opens, from the host's words, and what to do about it where that is known. The box goes on asking
/// for the port.
fn shut(here: Here, words: &str) -> Arc<str> {
    match words.strip_suffix(" is in use by another program") {
        Some(port) => {
            let (app, this) = (here.says("app", "program"), here.word());
            format!("Another {app} on this {this} has {port}. Bramble keeps trying").into()
        }
        None => words.into(),
    }
}

/// How the apps stand, for the log: each by its name in the mesh, and how many boxes have it ready.
pub(crate) fn ready(overview: &Overview) -> String {
    let app = |app: &App| format!(" {}={}/{}", app.name, app.ready.len(), app.wanted);
    let apps: String = overview.apps.iter().map(app).collect();
    format!(
        "apps ready{}",
        if apps.is_empty() { " none" } else { &apps }
    )
}

fn member(peer: &Peer, now: SystemTime, east: i64) -> Member {
    Member {
        id: peer.node.as_str().into(),
        name: peer.name.as_deref().map(Arc::from),
        health: match peer.state {
            // It is asked, so it answers.
            _ if peer.own => Health::Up,
            State::Up => Health::Up,
            State::Suspect => Health::Suspect,
            _ if peer.reserve => Health::Away,
            _ => Health::Down,
        },
        since: (peer.since.filter(|_| !peer.own)).and_then(|since| clock(since, now, east)),
        way: match &peer.way {
            _ if peer.own => None,
            Some(Way::Direct) => Some(screens::Way::Direct),
            Some(Way::Through(_)) => Some(screens::Way::Through),
            Some(Way::None) => Some(screens::Way::Not),
            _ => None,
        },
        this: peer.own,
    }
}

fn app(here: Here, app: &App) -> MeshApp {
    let on = |node: &str, ready| Replica {
        on: node.into(),
        ready,
    };
    let ready = app.ready.iter().map(|node| on(node, true));
    let starting = app.starting().map(|node| on(node, false));
    MeshApp {
        name: app.name.as_str().into(),
        opens: app.host.as_deref().map(Arc::from),
        wanted: app.wanted.into(),
        replicas: ready.chain(starting).collect(),
        why: (app.failed.as_deref()).map(|words| why(here, words)),
        // The app says that itself, not the box.
        draws: Draws::No,
    }
}

/// Why this box does not run an app it is to run: the node's words, in ones for people where they are known.
fn why(here: Here, words: &str) -> Arc<str> {
    // An app that was applied by a name for which this box would have a file. No phone keeps the key by which one is added.
    if words.contains("no component `") {
        let from = "from its file";
        let from = here.says("where your mesh was started", from);
        return format!("it no longer comes with Bramble. Add it {from}").into();
    }
    match words.split_once(": ").unwrap_or((words, "")) {
        ("image-absent", _) => "its image is not here yet".into(),
        ("image-refused", why) if !why.is_empty() => format!("its image is refused, {why}").into(),
        ("not ready in time", _) => "it did not get ready in time".into(),
        _ => words.into(),
    }
}

const DAY: i64 = 24 * 60 * 60;

/// `then` as a clock on the wall has it, `east` seconds ahead of UTC: with its day of the week unless it is
/// today's. None for one of another week, and for one that is not yet.
fn clock(then: SystemTime, now: SystemTime, east: i64) -> Option<Arc<str>> {
    let ago = now.duration_since(then).ok()?;
    if ago > Duration::from_secs(6 * 24 * 60 * 60) {
        return None;
    }
    let local = |time: SystemTime| {
        let utc = time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs();
        i64::try_from(utc).ok()?.checked_add(east)
    };
    let (then, now) = (local(then)?, local(now)?);
    let (hour, minute) = (then.rem_euclid(DAY) / 3600, then.rem_euclid(3600) / 60);
    let time = format!("{hour:02}:{minute:02}");
    let day = then.div_euclid(DAY);
    if day == now.div_euclid(DAY) {
        return Some(time.into());
    }
    // The first day of the epoch was a Thursday.
    let days = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    let name = usize::try_from(day.rem_euclid(7))
        .ok()
        .and_then(|day| days.get(day))?;
    Some(format!("{name} {time}").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    /// 2026-12-23, a Wednesday, 13:05 UTC.
    const NOW: u64 = 1_798_031_100;

    #[test]
    fn a_time_is_as_the_wall_has_it() {
        let says = |then: u64, east| clock(at(then), at(NOW), east);
        assert_eq!(says(NOW - 180, 3600).as_deref(), Some("14:02"));
        assert_eq!(says(NOW - 180, -9 * 3600).as_deref(), Some("04:02"));
        assert_eq!(says(NOW - 86_400, 0).as_deref(), Some("Tuesday 13:05"));
        // Yesterday there, and today here.
        assert_eq!(says(NOW - 13 * 3600, 0).as_deref(), Some("00:05"));
        assert_eq!(
            says(NOW - 13 * 3600, -3600).as_deref(),
            Some("Tuesday 23:05")
        );
        assert_eq!(says(NOW - 7 * 86_400, 0), None);
        assert_eq!(says(NOW + 60, 0), None);
    }

    fn peer(node: &str, state: State) -> Peer {
        let mut peer = Peer::default();
        (peer.node, peer.state) = (node.into(), state);
        peer
    }

    #[test]
    fn a_mesh_is_shown_as_its_overview_says() {
        let shows = |overview: &Overview| Shows::of(Here::Phone, Some(overview), at(NOW), 0);
        let mut overview = Overview::default();
        // In no mesh nothing is claimed of one.
        assert_eq!(shows(&overview).apps, None);
        assert!(shows(&overview).members.is_empty());
        let mut this = peer("aa", State::Down);
        this.own = true;
        let mut other = peer("bb", State::Down);
        other.name = Some("attic".into());
        other.since = Some(at(NOW));
        other.way = Some(Way::Through("cc".into()));
        let mut tab = peer("cc", State::Down);
        tab.reserve = true;
        overview.boxes = vec![this, other, tab];
        let mut board = App::default();
        board.name = "board".into();
        board.host = Some("noticeboard.localhost".into());
        board.wanted = 2;
        board.ready = vec!["bb".into()];
        board.placed = vec!["aa".into(), "bb".into()];
        board.failed = Some("image-refused: not a component".into());
        overview.apps = vec![board];
        overview.objects.unsafe_here = 3;
        let seen = shows(&overview);
        let members: Vec<_> = (seen.members.iter())
            .map(|m| (&*m.id, m.health, m.since.as_deref(), m.way, m.this))
            .collect();
        assert_eq!(
            members,
            [
                ("aa", Health::Up, None, None, true),
                (
                    "bb",
                    Health::Down,
                    Some("13:05"),
                    Some(screens::Way::Through),
                    false
                ),
                ("cc", Health::Away, None, None, false),
            ]
        );
        let names: Vec<_> = seen.members.iter().map(|m| m.name.as_deref()).collect();
        assert_eq!(names, [None, Some("attic"), None]);
        assert_eq!(seen.held.map(|held| held.only_here), Some(3));
        let app = &seen.apps.expect("apps")[0];
        let on: Vec<_> = app.replicas.iter().map(|r| (&*r.on, r.ready)).collect();
        assert_eq!(on, [("bb", true), ("aa", false)]);
        assert_eq!(
            app.why.as_deref(),
            Some("its image is refused, not a component")
        );
        assert_eq!(seen.browser, screens::Browser::Opening);
        overview.browser = Browser::Open(([127, 0, 0, 1], 47080).into());
        assert_eq!(shows(&overview).browser, screens::Browser::Open);
        let mut why = |here| {
            overview.apps[0].failed = Some("refused: no component `board` on this box".into());
            let seen = Shows::of(here, Some(&overview), at(NOW), 0);
            seen.apps.expect("apps")[0].why.clone().expect("why")
        };
        assert!(why(Here::Phone).ends_with("Add it where your mesh was started"));
        assert!(why(Here::Computer).ends_with("Add it from its file"));
        overview.browser = Browser::Refused("port 47080 is in use by another program".into());
        assert!(
            matches!(shows(&overview).browser, screens::Browser::Shut(why) if why.starts_with("Another app on this phone has port 47080."))
        );
    }
}
