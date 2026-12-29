//! The screens drawn on the build machine by the renderer the app uses, in a window of 824 by 1848 pixels at
//! scale 2 (narrow ones 640 by 1280), with one font: their pictures, where one can go, and what is asked for.
//!
//! The pictures are written to `target/pictures/phone`, for the eye; with `SCREENS_LIKE` naming a directory of earlier
//! ones they are held against those instead.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use look::Letters;
use masonry::accesskit::{Node, Role, Toggled};
use masonry::kurbo::Rect;
use masonry::peniko::Blob;
use oxidroid_xilem::Touch;
use oxidroid_xilem::raster::Way;
use oxidroid_xilem::{App, Device, Fonts, Insets, Led, Ui, WayBack};
use screens::{
    BAR, Browser, Devenv, Draws, From, Health, Held, Leaves, Line, Made, Member, MeshApp, Own,
    Place, Relay, Replica, Runs, Scan, Screens, Seen, Standing, State, Step, WORKBENCH,
    Way as Reached, Wish, grouped,
};

const SIZE: (u32, u32) = (824, 1848);
const NARROW: (u32, u32) = (640, 1280);
/// No phone of the owner's: made up.
const THIS: &str = "7be0d4419ac25f63e18b07cda5923f4e60d8b1f72c93a45e0671bd28f39c4a15";
const MESH: &str = "3ac9517ee204b86d5f1192c0a7de4833bb60791f24ec85d7069ab13c5ed8f240";
const PRESSED: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

thread_local! {
    /// The one all is drawn with; another where that is said, for pictures to be looked at.
    static FONT: Blob<u8> = match std::env::var_os("SCREENS_FONT") {
        Some(path) => Blob::new(Arc::new(std::fs::read(path).expect("the font"))),
        None => Blob::new(Arc::new(include_bytes!("fonts/Roboto-Regular.ttf"))),
    };
}

type Shown = Ui<Screens>;

fn device(dark: bool) -> Device {
    Device {
        insets: Insets {
            top: 24.0,
            ..Insets::default()
        },
        dark,
        letters: Letters::DRAWN,
        still: true,
    }
}

/// As a phone has its letters at its largest setting.
fn largest() -> Letters {
    const SP: [(f32, f32); 9] = [
        (8.0, 16.0),
        (10.0, 20.0),
        (12.0, 24.0),
        (14.0, 26.0),
        (18.0, 30.0),
        (20.0, 34.0),
        (24.0, 36.0),
        (30.0, 38.0),
        (100.0, 100.0),
    ];
    Letters::of(|size| {
        let after = SP.iter().position(|(sp, _)| *sp >= size).unwrap_or(8);
        let ((a, from), (b, to)) = (SP[after.max(1) - 1], SP[after.max(1)]);
        from + (to - from) * (size - a) / (b - a)
    })
}

fn shown_by(state: &State, kept: &[u8], device: Device, size: (u32, u32)) -> Shown {
    let fonts = Fonts::Only(FONT.with(Blob::clone));
    let way = |_: &Screens, _: Duration| Way {
        threads: 1,
        changed_only: false,
    };
    let mut app = Screens::begin(kept, &device);
    app.take(Arc::new(state.clone()));
    let mut ui = Ui::new(app, device, size, 2.0, fonts, way).expect("an interface");
    ui.draw(Duration::ZERO).expect("a frame");
    ui
}

fn shown(state: &State) -> Shown {
    shown_by(state, &[], device(false), SIZE)
}

/// The box says something new.
fn news(ui: &mut Shown, state: &State) {
    let _ = ui.change(|app| app.take(Arc::new(state.clone())));
    ui.draw(Duration::ZERO).expect("a frame");
}

fn out() -> State {
    State {
        runs: Runs::Running,
        id: Some(THIS.into()),
        name: Some("Pixel 9".into()),
        mesh: Standing::Out,
        ..State::default()
    }
}

/// An id that begins so.
fn whole(id: &str) -> Arc<str> {
    format!("{id}{}", &PRESSED[id.len()..]).into()
}

fn member(id: &str, health: Health, way: Reached) -> Member {
    Member {
        id: whole(id),
        // What they call themselves; one of them does not.
        name: match id {
            "4f2a91c077be02d5" | "4f2a91c077be02d5aaaa" | "4f2a91c077be02d5bbbb" => {
                Some("Chrome on Windows".into())
            }
            DOWN => Some("attic".into()),
            "a6157bd20c98e3f4" => Some("The old laptop under the stairs..".into()),
            _ => None,
        },
        health,
        since: None,
        way: Some(way),
        this: false,
    }
}

fn this() -> Member {
    Member {
        this: true,
        ..member(THIS, Health::Up, Reached::Direct)
    }
}

/// What this phone holds.
fn held(objects: u64, bytes: u64, only_here: u64) -> Option<Held> {
    Some(Held {
        objects,
        bytes,
        only_here,
    })
}

/// This phone alone.
fn alone() -> State {
    let line = |text: &str| Line {
        text: text.into(),
        told: false,
    };
    State {
        mesh: Standing::In(MESH.into()),
        members: vec![this()],
        held: held(0, 0, 0),
        apps: Some(Vec::new()),
        browser: Browser::Open,
        keeps: true,
        relay: Some(Relay {
            host: "relay.example".into(),
            says: "Waiting for others".into(),
            well: true,
        }),
        lines: vec![
            line("bramble-node: entered the mesh 3ac9517ee204b86d"),
            line("bramble-node: up"),
        ],
        ..out()
    }
}

/// The box of these that is down.
const DOWN: &str = "c2a790e15b33f804";

/// An app of this name: on so many boxes wanted, and where it is, ready or not.
fn app(name: &str, wanted: usize, on: &[(&str, bool)]) -> MeshApp {
    let replica = |&(on, ready): &(&str, bool)| Replica {
        on: whole(on),
        ready,
    };
    MeshApp {
        name: name.into(),
        opens: Some(format!("{name}.localhost").into()),
        wanted,
        replicas: on.iter().map(replica).collect(),
        why: None,
        draws: Draws::No,
    }
}

/// Where one is at the page of a box, gone into from the mesh.
fn at_box(id: &str) -> Vec<u8> {
    format!("mesh\nbox/{}", whole(id)).into_bytes()
}

/// What the owner sees at first: the page's mesh, its two boxes and this phone, and its one app.
fn first() -> State {
    let mut state = alone();
    state.held = held(4, 61_000, 0);
    state.members.extend(
        ["4f2a91c077be02d5", "8d31f07ac9e25b60"].map(|id| member(id, Health::Up, Reached::Direct)),
    );
    let on = [("4f2a91c077be02d5", true), ("8d31f07ac9e25b60", true)];
    state.apps = Some(vec![app("noticeboard", 2, &on)]);
    state.relay = Some(Relay {
        host: "relay.example".into(),
        says: "Linked to one place".into(),
        well: true,
    });
    state
}

/// One of its two boxes is down.
fn one_down() -> State {
    let mut state = first();
    state.members[2].health = Health::Down;
    state.members[2].way = Some(Reached::Not);
    state.members[2].since = Some("14:02".into());
    state.held = held(4, 61_000, 3);
    let on = [("4f2a91c077be02d5", true)];
    state.apps = Some(vec![app("noticeboard", 2, &on)]);
    state
}

/// One app of the mesh that draws, and the page beside it.
fn draws(draws: Draws) -> State {
    let mut state = first();
    let sparks = MeshApp {
        draws,
        ..app("sparks", 1, &[("4f2a91c077be02d5", true)])
    };
    state
        .apps
        .iter_mut()
        .for_each(|apps| apps.push(sparks.clone()));
    state
}

/// Another app has the phone's port.
fn shut() -> State {
    State {
        browser: Browser::Shut(
            "Another app on this phone has port 47080. Bramble keeps trying".into(),
        ),
        ..first()
    }
}

/// The same mesh, and the phone's own apps: the first with its line while it is on the screen, or why it is not.
fn own(shows: Option<&str>, unopened: Option<&str>) -> State {
    let own = |id: &str, name: &str| Own {
        id: id.into(),
        name: name.into(),
        about: "".into(),
        from: From::Build,
        mark: "".into(),
        shows: None,
        unopened: None,
        parts: None,
        hears: false,
        goes: "".into(),
        place: Place::Inside,
    };
    let spin = Own {
        from: From::File,
        mark: "5b8e".repeat(16).into(),
        ..own("added-1", "Spin")
    };
    let thicket = Own {
        shows: shows.map(Into::into),
        unopened: unopened.map(Into::into),
        ..own("thicket", "Thicket")
    };
    State {
        own: vec![thicket, spin],
        ..first()
    }
}

/// The same with the microphone open.
fn hears() -> State {
    let mut state = own(Some(LINE), None);
    state.own[0].hears = true;
    state
}

/// The line of the game's that is the longest.
const LINE: &str = "19 berries. Best: 19. Press a key or tap for another round.";

/// The owner stopped the box, which was not to keep running, with something that is on it alone.
fn stopped() -> State {
    State {
        runs: Runs::Stopped(None),
        keeps: false,
        held: held(4, 61_000, 3),
        ..first()
    }
}

/// The same in no mesh.
fn join_stopped() -> State {
    State {
        runs: Runs::Stopped(None),
        ..out()
    }
}

/// Its one app has not started.
fn starting() -> State {
    let mut state = first();
    let on = [("4f2a91c077be02d5", false)];
    state.apps = Some(vec![app("noticeboard", 2, &on)]);
    state
}

/// Six apps, one of them starting and one that cannot be.
fn six() -> State {
    let mut state = first();
    let (a, b) = (("4f2a91c077be02d5", true), ("8d31f07ac9e25b60", true));
    let starting = MeshApp {
        why: Some("its image is not here yet".into()),
        ..app("photos", 2, &[("4f2a91c077be02d5", false), (THIS, false)])
    };
    let not = MeshApp {
        ..app("wiki", 1, &[])
    };
    state.apps = Some(vec![
        app("noticeboard", 2, &[a, b]),
        app("pages", 2, &[a, b, (THIS, true)]),
        app("guest-book", 1, &[a]),
        starting,
        app("recipes", 2, &[b]),
        not,
    ]);
    state
}

fn many() -> State {
    let mut state = alone();
    let since = |when: &str| Some(when.into());
    state.held = held(12, 3_140_000, 0);
    state.members.extend([
        Member {
            since: since("14:02"),
            ..member(DOWN, Health::Down, Reached::Not)
        },
        Member {
            ..member("4f2a91c077be02d5aaaa", Health::Up, Reached::Direct)
        },
        member("4f2a91c077be02d5bbbb", Health::Suspect, Reached::Direct),
        Member {
            ..member("8d31f07ac9e25b60", Health::Up, Reached::Through)
        },
        member("a6157bd20c98e3f4", Health::Up, Reached::Not),
        Member {
            since: since("Monday"),
            ..member("e90b6d2f18c4a753", Health::Away, Reached::Not)
        },
    ]);
    state.apps = Some(vec![
        app("pages", 2, &[("8d31f07ac9e25b60", true), (THIS, true)]),
        app(
            "noticeboard",
            2,
            &[("4f2a91c077be02d5aaaa", true), (THIS, false)],
        ),
    ]);
    let relay = state.relay.as_mut().expect("a relay");
    relay.says = "Linked to 2".into();
    let line = |text: &str, told| Line {
        text: text.into(),
        told,
    };
    state.lines.extend([
        line("bramble-node: member 4f2a91c077be02d5 up", false),
        line("clock put right at 07:12 UTC, 8 h 03 min behind", true),
        line("bramble-node: member c2a790e15b33f804 down", false),
        line("bramble-node: replicated 12 objects", false),
    ]);
    state
}

fn refused() -> State {
    State {
        mesh: Standing::Refused(
            "The clipboard holds no Bramble code. Copy the code again, then come back.".into(),
        ),
        ..out()
    }
}

/// The camera not allowed.
fn no_camera() -> State {
    State {
        mesh: Standing::NoCamera,
        ..out()
    }
}

/// On the way in by a code, so far.
fn joining(step: Step) -> State {
    State {
        mesh: Standing::Joining(step),
        ..out()
    }
}

/// What a camera sees of a screen that shows a code, held not quite straight: the made-up join code of the
/// reader's tests.
fn seen() -> Seen {
    let rows: Vec<&str> = include_str!("code.txt")
        .lines()
        .filter(|line| line.len() == 37)
        .collect();
    assert_eq!(rows.len(), 37, "the code's rows");
    let dark = |x: f64, y: f64| {
        let (x, y) = (x.floor() as isize as usize, y.floor() as isize as usize);
        rows.get(y).and_then(|row| row.as_bytes().get(x)) == Some(&b'1')
    };
    let (sin, cos) = 0.08f64.sin_cos();
    let grey = |at: usize| {
        let (x, y) = ((at % 480) as f64 - 244.0, (at / 480) as f64 - 312.0);
        // Four looks a pixel, for soft edges.
        let light = [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)].map(|(a, b)| {
            let (x, y) = (x + a, y + b);
            let (x, y) = ((x * cos + y * sin) / 6.2, (y * cos - x * sin) / 6.2);
            match () {
                () if dark(x + 18.5, y + 18.5) => 34.0,
                () if x.abs().max(y.abs()) < 22.5 => 226.0,
                () if x.abs() < 33.0 && y.abs() < 43.0 => 178.0,
                () => 62.0,
            }
        });
        let light = light.iter().sum::<f64>() / 4.0 - (x + y) * 0.05;
        light as u8
    };
    let grey: Vec<u8> = (0..480 * 640).map(grey).collect();
    Seen::new(480, &grey).expect("a picture")
}

/// The camera looking for a code.
fn scanning(seen: Option<Seen>, other: bool) -> State {
    State {
        mesh: Standing::Scanning(Scan { seen, other }),
        ..out()
    }
}

/// Whatever shape the camera's pictures have, they are shown as they are: a square mark at the upper left of the
/// place to aim at is there, a square still, and where the picture's own proportions put it.
#[test]
fn a_picture_keeps_its_proportions() {
    let room = SIZE;
    for (wide, high) in [
        (480usize, 640usize),
        (720, 1280),
        (1080, 1440),
        (640, 480),
        (600, 600),
    ] {
        let least = wide.min(high);
        let (side, from) = (least / 8, least / 5);
        let (left, top) = ((wide - least) / 2 + from, (high - least) / 2 + from);
        let light = |at: usize| {
            let (x, y) = (at % wide, at / wide);
            match (left..left + side).contains(&x) && (top..top + side).contains(&y) {
                true => 0xC7,
                false => 0x30,
            }
        };
        let grey: Vec<u8> = (0..wide * high).map(light).collect();
        let ui = shown(&scanning(Seen::new(wide as u32, &grey), false));
        // No other pixel of the screen is as light as the mark, and nine from another such.
        let lit = |x: usize, y: usize| {
            let row = ui.pixels().row(y as u32);
            row.get(x * 4..x * 4 + 3) == Some(&[0xC7; 3])
        };
        let all = (0..room.1 as usize).flat_map(|y| (0..room.0 as usize).map(move |x| (x, y)));
        let within = |x: usize, y: usize| lit(x, y) && lit(x + 9, y) && lit(x, y + 9);
        let marks: Vec<(usize, usize)> = all.filter(|&(x, y)| within(x, y)).collect();
        let x = marks.iter().map(|at| at.0);
        let y = marks.iter().map(|at| at.1);
        let (x0, x1) = (x.clone().min().unwrap(), x.max().unwrap());
        let (y0, y1) = (y.clone().min().unwrap(), y.max().unwrap());
        let (broad, tall) = (x1 - x0 + 10, y1 - y0 + 10);
        assert!(
            broad.abs_diff(tall) <= 2,
            "{wide} by {high}: {broad} by {tall}"
        );
        // From the middle of the window to the mark's left edge, as many marks as in the picture.
        let off = |middle: f64, edge: usize, broad: usize| (middle - edge as f64) / broad as f64;
        let drawn = off(f64::from(room.0) / 2.0, x0, broad);
        let taken = off(wide as f64 / 2.0, left, side);
        assert!(
            (drawn - taken).abs() < 0.1,
            "{wide} by {high}: {drawn}, not {taken}"
        );
    }
}

/// Made up.
fn check() -> State {
    joining(Step::Check("7K2M QX4P".into()))
}

/// The settings, at their end, and the way out of the mesh pressed.
fn asked(device: Device, size: (u32, u32)) -> Shown {
    let mut ui = shown_by(&first(), b"settings", device, size);
    to_end(&mut ui);
    // Under it are the three places in the bar.
    tap_last(&mut ui, 4);
    assert_eq!(ui.place().0, "asked whether to leave the mesh");
    ui
}

/// A finger pulls what is shown up until there is no more.
fn to_end(ui: &mut Shown) {
    let (x, y) = (
        f64::from(ui.window().0) / 2.0,
        f64::from(ui.window().1) / 2.0,
    );
    let mut now = Duration::from_secs(1);
    for _ in 0..16 {
        let _ = ui.touch(Touch::Down(x, y), now);
        for step in 1..=20_u32 {
            now += Duration::from_millis(16);
            let _ = ui.touch(Touch::Move(x, y - f64::from(step) * 20.0), now);
        }
        now += Duration::from_millis(400);
        let _ = ui.touch(Touch::Up(x, y - 400.0), now);
        ui.draw(now).expect("a frame");
        now += Duration::from_secs(1);
    }
}

/// Taps the last button but so many less one.
fn tap_last(ui: &mut Shown, back: usize) {
    let at = ui.buttons().len() - back;
    tap(ui, at);
}

/// A scene: what it is called, and what is drawn.
fn scenes() -> Vec<(String, Shown)> {
    let entering = State {
        mesh: Standing::Entering(Some(
            "Entered; the box starts again to meet at relay.example".into(),
        )),
        ..out()
    };
    let relay_ill = {
        let mut state = many();
        state.relay = Some(Relay {
            host: "relay.example".into(),
            says: "Refused: this phone's clock is 8 hours behind".into(),
            well: false,
        });
        state
    };
    let sees = scanning(Some(seen()), false);
    let other = scanning(Some(seen()), true);
    let (up, down) = (at_box("4f2a91c077be02d5"), at_box("8d31f07ac9e25b60"));
    let mut all = Vec::new();
    for (day, dark) in [("day", false), ("night", true)] {
        for (name, state, kept) in [
            ("join", out(), &b""[..]),
            ("entering", entering.clone(), b""),
            ("refused", refused(), b""),
            ("outside", out(), b"out\nsettings"),
            ("no-camera", no_camera(), b""),
            ("scan", sees.clone(), b""),
            ("scan-other", other.clone(), b""),
            ("scan-opens", scanning(None, false), b""),
            ("asks", joining(Step::Asks), b""),
            ("ready", joining(Step::Ready), b""),
            ("calls", joining(Step::Calls), b""),
            ("check", check(), b""),
            ("enters", joining(Step::Enters), b""),
            ("alone", alone(), b""),
            ("apps", first(), b""),
            ("apps-starting", starting(), b""),
            ("apps-six", six(), b""),
            ("apps-shut", shut(), b""),
            ("apps-stopped", stopped(), b""),
            ("own", own(None, None), b""),
            ("own-shown", own(Some(LINE), None), b""),
            ("own-hears", hears(), b""),
            ("bench-card", bench(), b""),
            ("bench", bench(), b"apps\nworkbench"),
            ("mesh-stopped", stopped(), b"mesh"),
            ("settings-stopped", stopped(), b"settings"),
            ("join-stopped", join_stopped(), b""),
            ("app", first(), b"apps\napp/noticeboard"),
            ("app-starting", six(), b"apps\napp/photos"),
            ("mesh", first(), b"mesh"),
            ("mesh-down", one_down(), b"mesh"),
            ("mesh-many", many(), b"mesh"),
            ("box", first(), &up),
            ("box-down", one_down(), &down),
            ("settings", first(), b"settings"),
            ("says", many(), b"settings\nsays"),
        ] {
            let ui = shown_by(&state, kept, device(dark), SIZE);
            all.push((format!("{name}-{day}"), ui));
        }
    }
    let large = Device {
        letters: largest(),
        ..device(false)
    };
    for (name, state, kept) in [
        ("join", out(), &b""[..]),
        ("refused", refused(), b""),
        ("outside", out(), b"out\nsettings"),
        ("scan", other, b""),
        ("asks", joining(Step::Asks), b""),
        ("check", check(), b""),
        ("alone", alone(), b""),
        ("apps", six(), b""),
        ("stopped", stopped(), b"mesh"),
        (
            "own",
            own(None, Some("The view gave no sign of life.")),
            b"",
        ),
        ("own-shown", own(Some(LINE), None), b""),
        ("bench", bench(), b"apps\nworkbench"),
        ("app", six(), b"apps\napp/photos"),
        ("mesh", many(), b"mesh"),
        ("box", one_down(), &down),
        ("settings", relay_ill, b"settings"),
        ("says", many(), b"settings\nsays"),
    ] {
        let ui = shown_by(&state, kept, device(false), NARROW);
        all.push((format!("{name}-narrow"), ui));
        let ui = shown_by(&state, kept, large, SIZE);
        all.push((format!("{name}-large"), ui));
        let ui = shown_by(&state, kept, large, NARROW);
        all.push((format!("{name}-narrow-large"), ui));
    }
    // Over a workbench, and an app that draws, at phones 360 and 412 points wide.
    for (width, narrow) in [("360", (720, 1600)), ("412", SIZE)] {
        for (letters, device) in [("", device(false)), ("-large", large)] {
            let behind = b"apps\napp/sparks";
            for (name, kept) in [("card", &b""[..]), ("app", behind)] {
                let ui = shown_by(&draws(Draws::Here), kept, device, narrow);
                all.push((format!("draws-{name}-{width}{letters}"), ui));
            }
            for (name, state) in [
                ("at", at_bench("", false)),
                (
                    "at-says",
                    at_bench("The home is nearly full: 950 of 1000 MB", false),
                ),
                ("at-long", at_bench(SILENT, false)),
                ("at-hears", at_bench("", true)),
                ("bench", bench()),
            ] {
                let kept = if name == "bench" {
                    &b"apps\nworkbench"[..]
                } else {
                    b""
                };
                let ui = shown_by(&state, kept, device, narrow);
                all.push((format!("workbench-{name}-{width}{letters}"), ui));
            }
        }
    }
    // A finger on a card, and on what opens it.
    for (name, button) in [("card", 1), ("open", 2)] {
        let mut ui = shown(&six());
        let at = ui.buttons()[button];
        let _ = ui.touch(Touch::Down(at.x0 + 40.0, at.y0 + 40.0), Duration::ZERO);
        // Held long enough to be no scroll.
        for ms in [200, 400] {
            let _ = ui.timers(Duration::from_millis(ms));
            ui.draw(Duration::from_millis(ms)).expect("a frame");
        }
        all.push((format!("apps-pressed-{name}"), ui));
    }
    // Asked whether to leave.
    for (name, device, size) in [
        ("day", device(false), SIZE),
        ("night", device(true), SIZE),
        ("narrow-large", large, NARROW),
    ] {
        let ui = asked(device, size);
        let mut twice = asked(device, size);
        tap_last(&mut twice, 1);
        all.push((format!("leave-{name}"), ui));
        all.push((format!("leave-delete-{name}"), twice));
    }
    // As it comes about.
    for (name, device, size) in [
        ("no-camera-narrow", device(false), NARROW),
        ("no-camera-large", large, SIZE),
        ("no-camera-narrow-large", large, NARROW),
    ] {
        let mut ui = shown_by(&scanning(None, false), b"", device, size);
        news(&mut ui, &no_camera());
        all.push((name.to_owned(), ui));
    }
    all
}

fn rgb(ui: &Shown) -> Vec<u8> {
    (0..ui.window().1)
        .flat_map(|y| ui.pixels().row(y).as_chunks::<4>().0)
        .flat_map(|&[r, g, b, _]| [r, g, b])
        .collect()
}

#[test]
fn as_in_the_pictures() {
    let writes = std::env::var_os("SCREENS_LIKE").is_none();
    let dir =
        std::env::var_os("SCREENS_LIKE").unwrap_or_else(|| "../../target/pictures/phone".into());
    let dir = PathBuf::from(dir);
    let mut wrong = Vec::new();
    for (name, ui) in scenes() {
        let (drawn, (w, h)) = (rgb(&ui), ui.window());
        let path = dir.join(format!("{name}.png"));
        if writes {
            std::fs::create_dir_all(&dir).expect("the directory");
            let file = std::fs::File::create(&path).expect("the file");
            let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::High);
            let mut writer = encoder.write_header().expect("a header");
            writer.write_image_data(&drawn).expect("the pixels");
            continue;
        }
        let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        let reader = png::Decoder::new(std::io::BufReader::new(file)).read_info();
        let mut reader = reader.expect("a PNG");
        let mut expected = vec![0; reader.output_buffer_size().expect("a size")];
        let info = reader.next_frame(&mut expected).expect("a frame");
        if (info.width, info.height) != (w, h) || expected != drawn {
            wrong.push(name);
        }
    }
    assert!(wrong.is_empty(), "not as in their pictures: {wrong:?}");
}

/// Everything that is said on the screen to who does not see it.
fn spoken(ui: &mut Shown) -> Vec<Node> {
    ui.spoken().into_iter().map(|(_, node)| node).collect()
}

fn says(ui: &mut Shown) -> Vec<String> {
    let nodes = spoken(ui);
    let text = |node: &Node| node.label().or(node.value()).map(str::to_owned);
    nodes.iter().filter_map(text).collect()
}

fn tap(ui: &mut Shown, button: usize) {
    let at = ui.buttons()[button].center();
    let _ = ui.touch(Touch::Down(at.x, at.y), Duration::ZERO);
    let _ = ui.touch(Touch::Up(at.x, at.y), Duration::ZERO);
    ui.draw(Duration::ZERO).expect("a frame");
}

/// Taps a button at its upper left, beside another that lies on it.
fn tap_corner(ui: &mut Shown, button: usize) {
    let at = ui.buttons()[button];
    let (x, y) = (at.x0 + 60.0, at.y0 + 60.0);
    let _ = ui.touch(Touch::Down(x, y), Duration::ZERO);
    let _ = ui.touch(Touch::Up(x, y), Duration::ZERO);
    ui.draw(Duration::ZERO).expect("a frame");
}

fn wishes(ui: &mut Shown) -> Vec<Wish> {
    ui.take(Screens::wishes)
}

fn step_back(ui: &mut Shown) {
    assert!(ui.back().acted, "the host is told of a wish");
    ui.draw(Duration::ZERO).expect("a frame");
}

#[test]
fn what_is_pressed_is_wished() {
    let mut ui = shown(&out());
    assert_eq!(ui.buttons().len(), 3, "settings, scan, enter");
    (1..3).for_each(|button| tap(&mut ui, button));
    assert_eq!(wishes(&mut ui), [Wish::Scan, Wish::Enter]);
    // In the settings: back, the name, copy, share, and what the box says.
    tap(&mut ui, 0);
    assert_eq!(ui.place().0, "settings, in no mesh");
    assert_eq!(ui.buttons().len(), 5);
    (1..4).for_each(|button| tap(&mut ui, button));
    let its = [Wish::Rename, Wish::CopyId(THIS.into()), Wish::ShareId];
    assert_eq!(wishes(&mut ui), its);
    // Where the camera is not allowed there is the way to allow it.
    let mut ui = shown(&no_camera());
    assert_eq!(ui.place().0, "joining, the camera not allowed");
    tap(&mut ui, 1);
    assert_eq!(wishes(&mut ui), [Wish::Allow]);

    // This phone's part in a mesh: its name, its id, Keep running, what the box says, whose page has the way back and
    // Share, and the way out.
    let mut ui = shown_by(&alone(), b"settings", device(false), SIZE);
    assert_eq!(ui.buttons().len(), 6 + 3);
    (0..3).for_each(|button| tap(&mut ui, button));
    assert_eq!(wishes(&mut ui), its);
    tap(&mut ui, 3);
    assert_eq!(wishes(&mut ui), [Wish::KeepRunning(false)]);
    assert!(!ui.app().state().keeps, "shown at once");
    tap(&mut ui, 3);
    assert_eq!(wishes(&mut ui), [Wish::KeepRunning(true)]);
    tap(&mut ui, 4);
    assert_eq!(ui.place().0, "what the box says");
    tap(&mut ui, 1);
    assert_eq!(wishes(&mut ui), [Wish::ShareLines]);
    tap(&mut ui, 0);
    assert_eq!(ui.place().0, "settings");
}

/// Open opens, the card about it goes to what there is behind the app; from there to a box and to the app it
/// runs again, and back by as many steps as one sees.
#[test]
fn an_app_is_opened_and_looked_behind() {
    let mut ui = shown(&first());
    assert_eq!(ui.place().0, "the apps");
    // The mesh, the card, Open, an app added, and the bar.
    assert_eq!(ui.buttons().len(), 4 + 3);
    tap(&mut ui, 2);
    assert_eq!(wishes(&mut ui), [Wish::Open("noticeboard".into())]);
    assert_eq!(ui.place().0, "the apps", "Open does no more");
    tap_corner(&mut ui, 1);
    assert_eq!(ui.place().0, "an app");
    tap(&mut ui, 1);
    assert_eq!(wishes(&mut ui), [Wish::Open("noticeboard".into())]);
    tap(&mut ui, 2);
    assert_eq!(ui.place().0, "a box");
    assert!(says(&mut ui).iter().any(|s| s.starts_with("Chrome on")));
    // Its apps, and its id to be copied.
    tap(&mut ui, 2);
    assert_eq!(wishes(&mut ui), [Wish::CopyId(whole("4f2a91c077be02d5"))]);
    tap(&mut ui, 1);
    assert_eq!(ui.place().0, "an app", "the one one came through");
    step_back(&mut ui);
    assert_eq!(ui.place().0, "the apps");
    assert_eq!(ui.app().way_back(), WayBack::OutOfSight);
    // One that cannot be opened has no Open, and says why behind its card.
    let mut ui = shown(&six());
    assert_eq!(ui.buttons().len(), 1 + 6 + 4 + 1 + 3);
    let said = says(&mut ui);
    for word in [
        "Starting",
        "Not running",
        "On 1 box, 2 wanted",
        "Guest book",
    ] {
        assert!(said.iter().any(|s| s == word), "{word}: {said:?}");
    }
    let mut ui = shown_by(&six(), b"apps\napp/photos", device(false), SIZE);
    let why = "Not on this phone: its image is not here yet";
    assert!(says(&mut ui).iter().any(|s| s == why));
    assert_eq!(ui.buttons().len(), 1 + 2 + 3);
    // People call it by where it opens, whatever the mesh does.
    let mut state = first();
    state
        .apps
        .iter_mut()
        .flatten()
        .for_each(|app| app.name = "board".into());
    let mut ui = shown(&state);
    assert!(says(&mut ui).iter().any(|s| s == "Noticeboard"));
    tap(&mut ui, 2);
    assert_eq!(wishes(&mut ui), [Wish::Open("board".into())]);
    // Those that are to run it are away.
    let mut state = starting();
    state
        .members
        .iter_mut()
        .filter(|m| !m.this)
        .for_each(|m| m.health = Health::Down);
    assert!(
        says(&mut shown(&state))
            .iter()
            .any(|s| s == "Its box is away")
    );
    // The phone's port is another's: that is said, and nothing opens.
    let mut state = first();
    state.browser = Browser::Shut("Another app has the port".into());
    let mut ui = shown(&state);
    assert!(
        says(&mut ui)
            .iter()
            .any(|s| s == "Another app has the port")
    );
    assert_eq!(ui.buttons().len(), 3 + 3);
    // Nothing is opened through a box that cannot run: it can only be started again.
    let mut state = first();
    state.runs = Runs::Stopped(Some("no room left".into()));
    let mut ui = shown(&state);
    assert_eq!(ui.buttons().len(), 1 + 3 + 3);
    tap(&mut ui, 1);
    assert_eq!(wishes(&mut ui), [Wish::Start]);
}

/// One of the mesh's that draws is opened on the phone itself, and in the browser by what there is behind its card; what is
/// here of it opens when no box answers.
#[test]
fn an_app_that_draws() {
    let presses = |state: &State, kept: &[u8], name: &str| {
        let mut ui = shown_by(state, kept, device(false), SIZE);
        let at = called(&mut ui, name)?;
        tap(&mut ui, at);
        Some(wishes(&mut ui))
    };
    let (sparks, behind) = (|| "sparks".into(), b"apps\napp/sparks");
    let (open, browse) = ("Open Sparks", "Open Sparks in your browser");
    let mut state = draws(Draws::There);
    assert_eq!(presses(&state, b"", open), Some(vec![Wish::Open(sparks())]));
    assert_eq!(presses(&state, b"", browse), None);
    assert_eq!(
        presses(&state, behind, open),
        Some(vec![Wish::Open(sparks())])
    );
    assert_eq!(
        presses(&state, behind, browse),
        Some(vec![Wish::Browse(sparks())])
    );
    // Its box is away, or this phone's is stopped.
    for replica in state
        .apps
        .iter_mut()
        .flatten()
        .flat_map(|app| &mut app.replicas)
    {
        replica.ready = false;
    }
    assert_eq!(presses(&state, behind, open), None);
    for app in state
        .apps
        .iter_mut()
        .flatten()
        .filter(|app| *app.name == *"sparks")
    {
        app.draws = Draws::Here;
    }
    assert_eq!(presses(&state, b"", open), Some(vec![Wish::Open(sparks())]));
    assert_eq!(presses(&state, behind, browse), None);
    state.runs = Runs::Stopped(Some("no room left".into()));
    let mut ui = shown(&state);
    assert!(says(&mut ui).iter().any(|s| s == "As last opened here"));
    // While it is on the screen it has no second card.
    state.own.push(Own {
        id: "mesh-sparks".into(),
        name: "Sparks".into(),
        from: From::Mesh,
        ..own(None, None).own.remove(0)
    });
    assert_eq!(ui.buttons().len(), shown(&state).buttons().len());
}

/// An app of the phone's own is opened from its card, is all there is while it is shown, and is left by its bar. The way
/// back is offered to it, and leads to where one was.
#[test]
fn an_app_of_the_phones_own() {
    let mut ui = shown(&own(None, None));
    let before = ui.buttons().len();
    assert!(says(&mut ui).contains(&"On this phone".to_owned()));
    let spin: Arc<str> = "added-1".into();
    for (name, wish) in [
        ("Open Spin", Wish::OpenOwn(spin.clone())),
        ("Remove Spin", Wish::RemoveOwn(spin)),
        ("Add an app from a file", Wish::AddOwn),
        ("Open Thicket", Wish::OpenOwn("thicket".into())),
    ] {
        let button = called(&mut ui, name);
        tap(&mut ui, button.expect("a button for it"));
        assert_eq!(wishes(&mut ui), [wish]);
    }
    assert_eq!(
        called(&mut ui, "Remove Thicket"),
        None,
        "it came with the app"
    );

    let line = "Steer to go on.";
    news(&mut ui, &own(Some(line), None));
    assert_eq!(ui.buttons().len(), 1, "the way out alone");
    assert!(says(&mut ui).contains(&line.to_owned()));
    let out = ui.buttons()[0];
    let under = 2.0 * (device(false).insets.top + BAR);
    assert!(
        out.y1 <= under,
        "{out:?} above {under}, where the app begins"
    );
    assert_eq!(ui.app().way_back(), WayBack::Step);
    step_back(&mut ui);
    assert_eq!(wishes(&mut ui), [Wish::BackInOwn]);
    tap(&mut ui, 0);
    assert_eq!(wishes(&mut ui), [Wish::LeaveOwn]);

    news(&mut ui, &own(None, Some("It hung, and was ended.")));
    assert_eq!(ui.buttons().len(), before);
    assert!(says(&mut ui).contains(&"It hung, and was ended.".to_owned()));
}

/// Which of the buttons is called so.
fn called(ui: &mut Shown, name: &str) -> Option<usize> {
    spoken(ui)
        .iter()
        .filter(|node| node.role() == Role::Button)
        .position(|node| node.label() == Some(name))
}

/// One that is being added is seen, and can be neither opened nor removed yet.
#[test]
fn an_app_that_is_being_added() {
    let mut state = own(None, None);
    state.own[1].from = From::Coming;
    let mut ui = shown(&state);
    assert!(says(&mut ui).contains(&"Being made ready for this phone".to_owned()));
    assert_eq!(called(&mut ui, "Open Spin"), None);
    assert_eq!(called(&mut ui, "Remove Spin"), None);
    assert!(called(&mut ui, "Open Thicket").is_some());
}

/// A workbench says how far it is while it is made ready, and can be given up meanwhile; and what it is once it is there.
#[test]
fn a_workbench_is_made_ready() {
    let mut state = own(None, None);
    let bench = &mut state.own[1];
    (bench.from, bench.parts) = (From::Coming, Some((3, 20)));
    let mut ui = shown(&state);
    assert!(says(&mut ui).contains(&"Being made ready, 3 of 20".to_owned()));
    assert_eq!(called(&mut ui, "Open Spin"), None);
    assert!(called(&mut ui, "Remove Spin").is_some());
    let bench = &mut state.own[1];
    (bench.from, bench.parts) = (From::File, None);
    bench.about = "Workbench, 1.0".into();
    news(&mut ui, &state);
    assert!(says(&mut ui).contains(&"Workbench, 1.0".to_owned()));
    assert!(called(&mut ui, "Open Spin").is_some());
}

/// What one says of its microphone, about as long as such a sentence is.
const GOES: &str = "What you say to Lines goes to its maker, who writes it down. The microphone is open only while this \
    page says so.";

/// The same workbench, one sitting at it: nothing is said, it says this, or it hears.
fn at_bench(says: &str, hears: bool) -> State {
    let mut state = bench();
    (state.own[1].shows, state.own[1].hears) = (Some(says.into()), hears);
    state
}

/// What the node says of one that does not answer.
const SILENT: &str = "The workbench does not answer. If it stays so, it stopped by a fault: start the box again. What your \
    home holds is still on the box's disk.";

/// Over a workbench there is its name, and what more there is on one line; the rest is for its page. What is longer is read whole
/// in the place of the name.
#[test]
fn over_a_workbench_is_its_name() {
    let mut ui = shown(&at_bench("", false));
    let all = says(&mut ui);
    assert!(all.contains(&"Lines".to_owned()), "{all:?}");
    assert!(!all.concat().contains("goes to its maker"), "{all:?}");
    news(&mut ui, &at_bench(SILENT, false));
    let all = says(&mut ui);
    assert!(!all.contains(&"Lines".to_owned()), "{all:?}");
    assert!(all.concat().contains("on the box's disk."), "{all:?}");
    news(&mut ui, &at_bench("", true));
    assert!(says(&mut ui).contains(&"Lines hears you".to_owned()));
    let mut ui = shown_by(&bench(), b"apps\nworkbench", device(false), SIZE);
    // A text over several lines is said line by line.
    let all = says(&mut ui).concat();
    for line in ["Memory: 640 MB, Bramble and all that runs in it", GOES] {
        assert!(all.contains(line), "{line}: {all}");
    }
}

/// The same with a workbench that has environments.
fn bench() -> State {
    let mut state = own(None, None);
    let bench = &mut state.own[1];
    (bench.id, bench.name) = (WORKBENCH.into(), "Lines".into());
    bench.about = "Workbench, 1.0".into();
    bench.goes = GOES.into();
    state.memory = Some(640);
    let devenv = |name: &str, made| Devenv {
        name: name.into(),
        version: "0.6.3".into(),
        made,
    };
    state.devenvs = Some(vec![
        devenv("blood", Made::Comes(7, 26)),
        devenv("javascript", Made::Here),
    ]);
    state
}

/// What the workbench builds with is behind its card.
#[test]
fn a_workbench_has_environments() {
    let mut state = bench();
    let mut ui = shown(&state);
    let line = "Blood: being made ready, 7 of 26".to_owned();
    assert!(says(&mut ui).contains(&line));
    let more = called(&mut ui, &format!("Lines. {line}")).expect("its card");
    tap_corner(&mut ui, more);
    assert!(says(&mut ui).contains(&"Version 0.6.3".to_owned()));
    for name in [
        "Replace Blood",
        "Remove Blood",
        "Add a development environment",
    ] {
        let button = called(&mut ui, name).expect(name);
        tap(&mut ui, button);
    }
    let wished = [
        Wish::AddOwn,
        Wish::RemoveDevenv("blood".into()),
        Wish::AddOwn,
    ];
    assert_eq!(wishes(&mut ui), wished);
    assert_eq!(ui.app().kept(), b"apps\nworkbench");
    state.devenvs = None;
    news(&mut ui, &state);
    assert_eq!(called(&mut ui, "Lines. Workbench, 1.0"), None);
    assert_eq!(called(&mut ui, "Remove Blood"), None);
}

/// A phone has none at first, and shows nothing of one: the first is added as every other is.
#[test]
fn no_app_of_the_phones_own() {
    for state in [first(), alone()] {
        let mut ui = shown(&state);
        assert!(!says(&mut ui).contains(&"On this phone".to_owned()));
        assert!(says(&mut ui).contains(&"Add an app to this phone".to_owned()));
        let adds = called(&mut ui, "Add an app from a file").expect("a button for it");
        tap(&mut ui, adds);
        assert_eq!(wishes(&mut ui), [Wish::AddOwn]);
    }
}

/// A box that its owner stopped is started where one sees that, or by opening an app; that waits then, and
/// while the box starts.
#[test]
fn a_stopped_box_is_started_or_opened_through() {
    let mut ui = shown(&stopped());
    let said = says(&mut ui);
    assert!(said.iter().any(|s| s == "This phone's box is stopped"));
    tap(&mut ui, 1);
    assert_eq!(wishes(&mut ui), [Wish::Start]);
    tap(&mut ui, 3);
    assert_eq!(wishes(&mut ui), [Wish::Open("noticeboard".into())]);
    let starts = State {
        runs: Runs::Starting,
        browser: Browser::Opening,
        opening: Some("noticeboard".into()),
        ..first()
    };
    news(&mut ui, &starts);
    assert!(says(&mut ui).iter().any(|s| s == "Opening"));
    assert_eq!(ui.buttons().len(), 3 + 3, "nothing to start");
    for (state, kept) in [(stopped(), &b"mesh"[..]), (join_stopped(), b"")] {
        let ui = || shown_by(&state, kept, device(false), SIZE);
        let starts = |button: &usize| {
            let mut ui = ui();
            tap(&mut ui, *button);
            wishes(&mut ui) == [Wish::Start]
        };
        assert_eq!((0..ui().buttons().len()).filter(starts).count(), 1);
    }
}

/// Not until it was said that there is none.
#[test]
fn no_apps() {
    let none =
        |state: &State| says(&mut shown(state)).contains(&"No apps in this mesh yet".to_owned());
    let mut state = alone();
    assert!(none(&state));
    state.apps = None;
    assert!(!none(&state));
}

/// How the mesh is, in one line, as far as the box has said.
#[test]
fn how_the_mesh_is() {
    use Health::{Away, Down, Suspect, Up};
    let line = |others: &[Health]| {
        let mut state = alone();
        let ids = ["1a", "2b", "3c", "4d"];
        let others = others.iter().zip(ids);
        state
            .members
            .extend(others.map(|(health, id)| member(id, *health, Reached::Direct)));
        // After the title.
        says(&mut shown_by(&state, b"mesh", device(false), SIZE))[1].clone()
    };
    for (others, says) in [
        (&[][..], "Only this phone"),
        (&[Up, Up, Up], "All 4 boxes up"),
        (&[Up, Away], "2 boxes up, 1 away"),
        (&[Away], "Only this phone, 1 away"),
        (&[Down, Up], "1 box down"),
        (&[Suspect, Up], "1 box not answering"),
        (&[Down, Suspect, Up], "1 box down, 1 not answering"),
        (&[Down], "1 box down"),
        (&[Down, Suspect], "No other box answers"),
    ] {
        assert_eq!(line(others), says, "{others:?}");
    }
}

/// Out of the mesh is asked twice, and who presses twice in one place stays.
#[test]
fn the_mesh_is_left_when_said_twice() {
    let mut ui = asked(device(false), SIZE);
    let _ = wishes(&mut ui);
    tap_last(&mut ui, 1);
    assert_eq!(ui.place().0, "asked whether to delete what is held");
    tap_last(&mut ui, 1);
    assert_eq!(ui.place().0, "settings", "stayed");
    assert_eq!(wishes(&mut ui), [], "nothing was wished");
    for stays in [asked(device(false), SIZE), asked(device(false), SIZE)] {
        let mut ui = stays;
        tap_last(&mut ui, 1);
        step_back(&mut ui);
        assert_eq!(ui.place().0, "settings");
    }
    let mut ui = asked(device(false), SIZE);
    let _ = wishes(&mut ui);
    tap_last(&mut ui, 1);
    tap_last(&mut ui, 2);
    assert_eq!(wishes(&mut ui), [Wish::LeaveMesh]);
    assert_eq!(ui.place().0, "settings");
    assert!(says(&mut ui).iter().any(|s| s == "Leaving"));
    assert_eq!(ui.buttons().len(), 5 + 3, "not left twice");
    let failed = State {
        leaves: Leaves::Failed("the disk is full".into()),
        ..first()
    };
    news(&mut ui, &failed);
    assert!(says(&mut ui).iter().any(|s| s == "the disk is full"));
    news(&mut ui, &out());
    assert_eq!(ui.place().0, "joining");
    assert_eq!(ui.app().kept(), b"out");
}

#[test]
fn a_switch_says_that_it_is_on() {
    let on = |ui: &mut Shown| {
        let nodes = spoken(ui);
        nodes.iter().find_map(|node| node.toggled())
    };
    let mut ui = shown_by(&alone(), b"settings", device(false), SIZE);
    assert_eq!(on(&mut ui), Some(Toggled::True));
    tap(&mut ui, 3);
    assert_eq!(on(&mut ui), Some(Toggled::False));
}

#[test]
fn from_the_way_in_to_the_mesh() {
    let mut ui = shown(&State::default());
    assert_eq!(ui.place().0, "before the box has said where it is");
    assert!(ui.buttons().is_empty(), "nothing to ask of it yet");
    news(&mut ui, &out());
    assert_eq!(ui.place().0, "joining");
    let entering = State {
        mesh: Standing::Entering(None),
        ..out()
    };
    news(&mut ui, &entering);
    assert_eq!(ui.place().0, "joining, waiting");
    assert_eq!(ui.buttons().len(), 1, "not entered twice");
    news(&mut ui, &refused());
    assert_eq!(ui.place().0, "joining, refused");
    assert_eq!(ui.buttons().len(), 3, "it can be tried again");
    let _ = wishes(&mut ui);
    news(&mut ui, &alone());
    assert_eq!(ui.place().0, "the apps");
    assert_eq!(wishes(&mut ui), []);
    tap_last(&mut ui, 2);
    assert_eq!(ui.place().0, "the mesh");
    news(&mut ui, &many());
    assert_eq!(wishes(&mut ui), [], "not on every news");
}

#[test]
fn the_way_back() {
    let mut ui = shown(&many());
    assert_eq!(ui.app().way_back(), WayBack::OutOfSight, "it keeps running");
    tap_last(&mut ui, 1);
    tap(&mut ui, 4);
    assert_eq!(ui.app().way_back(), WayBack::Step);
    assert_eq!(ui.app().kept(), b"settings\nsays");
    // A place is come back to where it was left, and goes to its top from itself.
    tap_last(&mut ui, 2);
    assert_eq!(ui.place().0, "the mesh");
    tap_last(&mut ui, 1);
    assert_eq!(ui.place().0, "what the box says");
    step_back(&mut ui);
    assert_eq!(ui.place().0, "settings");
    // From any other place to the apps, not through those one came by, and from there out.
    step_back(&mut ui);
    assert_eq!(ui.place().0, "the apps");
    assert_eq!(ui.app().kept(), b"apps");
    let mut state = many();
    state.keeps = false;
    news(&mut ui, &state);
    assert_eq!(ui.app().way_back(), WayBack::default());
    // The same before there is a mesh.
    assert_eq!(shown(&out()).app().way_back(), WayBack::default());
}

/// The list of boxes is come back to where it was, and a box that is no member any more is not stayed at.
#[test]
fn back_to_where_the_list_was() {
    let mut state = many();
    let more = (0..30).map(|i| member(&format!("5{i:03x}"), Health::Up, Reached::Direct));
    state.members.extend(more);
    let mut ui = shown_by(&state, b"mesh", device(false), SIZE);
    to_end(&mut ui);
    let list = rgb(&ui);
    // The one above the bar's three.
    tap_last(&mut ui, 4);
    assert_eq!(ui.place().0, "a box");
    step_back(&mut ui);
    assert_eq!(ui.place().0, "the mesh");
    assert!(rgb(&ui) == list, "where it was");
    let mut ui = shown_by(&state, &at_box(DOWN), device(false), SIZE);
    assert_eq!(ui.place().0, "a box");
    state.members.retain(|member| member.id != whole(DOWN));
    news(&mut ui, &state);
    assert_eq!(ui.place().0, "the mesh");
}

/// From the way in to the settings, to what the box says, and back by each step; and a box that comes to be in
/// a mesh leaves the settings behind.
#[test]
fn the_settings_are_one_step_in() {
    let mut ui = shown(&out());
    tap(&mut ui, 0);
    tap(&mut ui, 4);
    assert_eq!(ui.place().0, "what the box says");
    assert_eq!(ui.app().kept(), b"out\nsettings\nsays");
    // Made again there.
    let mut ui = shown_by(&out(), b"out\nsettings\nsays", device(false), SIZE);
    assert_eq!(ui.place().0, "what the box says");
    assert_eq!(ui.app().way_back(), WayBack::Step);
    step_back(&mut ui);
    assert_eq!(ui.place().0, "settings, in no mesh");
    news(&mut ui, &refused());
    assert_eq!(
        ui.place().0,
        "settings, in no mesh",
        "news does not take one from it"
    );
    tap(&mut ui, 0);
    assert_eq!(ui.place().0, "joining, refused");
    assert_eq!(ui.app().way_back(), WayBack::default());
    tap(&mut ui, 0);
    news(&mut ui, &alone());
    assert_eq!(ui.place().0, "the apps");
    assert_eq!(ui.app().kept(), b"apps");
}

/// The camera looks: each picture is shown, nothing moves for a code that is another's, and Back or the one
/// button ends it at once.
#[test]
fn the_camera_can_be_left() {
    let mut ui = shown(&scanning(None, false));
    assert_eq!(ui.place().0, "looking for a code");
    assert_eq!(ui.app().way_back(), WayBack::Step);
    let (dark, stop) = (rgb(&ui), ui.buttons()[0]);
    news(&mut ui, &scanning(Some(seen()), false));
    let sees = rgb(&ui);
    assert_ne!(sees, dark);
    news(&mut ui, &scanning(Some(seen()), true));
    assert_ne!(rgb(&ui), sees, "it says so");
    assert_eq!(ui.buttons(), [stop]);
    tap(&mut ui, 0);
    assert_eq!(ui.place().0, "joining");
    assert_eq!(wishes(&mut ui), [Wish::Leave]);
    news(&mut ui, &scanning(None, false));
    step_back(&mut ui);
    assert_eq!(wishes(&mut ui), [Wish::Leave]);
}

/// By a code: each step says itself, and Back or the one button leaves it at once.
#[test]
fn a_code_on_its_way_can_be_left() {
    let mut ui = shown(&joining(Step::Calls));
    assert_eq!(ui.place().0, "joining by a code, calling");
    news(&mut ui, &check());
    assert_eq!(ui.place().0, "joining by a code, comparing");
    assert!(says(&mut ui).iter().any(|s| s == "7K2M QX4P"));
    assert_eq!(ui.app().way_back(), WayBack::Step);
    step_back(&mut ui);
    assert_eq!(ui.place().0, "joining");
    assert_eq!(wishes(&mut ui), [Wish::Leave]);
    news(&mut ui, &joining(Step::Ready));
    assert_eq!(ui.buttons().len(), 1);
    tap(&mut ui, 0);
    assert_eq!(wishes(&mut ui), [Wish::Leave]);
    assert_eq!(ui.app().way_back(), WayBack::default());
}

/// Made again where it was, though the box says only later that it is in a mesh; and out of the mesh there is
/// no page to go back from.
#[test]
fn made_again_where_it_was() {
    let mut ui = shown_by(&State::default(), b"settings\nsays", device(false), SIZE);
    assert_eq!(ui.app().way_back(), WayBack::default());
    news(&mut ui, &many());
    assert_eq!(ui.place().0, "what the box says");
    news(&mut ui, &out());
    assert_eq!(ui.place().0, "joining");
    news(&mut ui, &many());
    assert_eq!(ui.place().0, "the apps");
}

/// The page follows a finger that leads it, goes back when that gives up, and leaves when it does not.
#[test]
fn the_page_leaves() {
    let moves = Device {
        still: false,
        ..device(false)
    };
    let mut ui = shown_by(&many(), b"settings\nsays", moves, SIZE);
    let page = rgb(&ui);
    let at = |ms: u64| Duration::from_millis(ms);
    let _ = ui.change(|app| {
        app.led(Some(Led {
            by: 0.6,
            right: false,
        }));
    });
    ui.draw(at(16)).expect("a frame");
    ui.draw(at(400)).expect("a frame");
    assert!(rgb(&ui) != page, "led");
    let _ = ui.change(|app| app.led(None));
    let settle = |ui: &mut Shown, from: u64| {
        for frame in 0..200 {
            ui.draw(at(from + frame * 16)).expect("a frame");
        }
    };
    settle(&mut ui, 500);
    assert!(rgb(&ui) == page, "given up: where it was");
    assert!(ui.back().acted, "the host is told of a wish");
    settle(&mut ui, 5_000);
    assert_eq!(ui.buttons().len(), 6 + 3, "only the settings are left");
    let there = shown_by(&many(), b"settings", device(false), SIZE);
    assert!(rgb(&ui) == rgb(&there), "as if one had never gone");
}

/// Hundreds of boxes: each is there, each by a name of its own, and the last can be reached.
#[test]
fn boxes_in_any_number() {
    let mut state = many();
    let same = "4f2a91c077be02d5";
    let more = (0..400).map(|i| member(&format!("{same}{i:04x}"), Health::Up, Reached::Direct));
    state.members.extend(more);
    let mut ui = shown_by(&state, b"mesh", device(false), SIZE);
    let said = says(&mut ui);
    let mut names: Vec<&String> = said.iter().filter(|s| s.starts_with("4f2a 91c0")).collect();
    assert_eq!(names.len(), 402);
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 402, "two are written alike");
    let nodes = spoken(&mut ui);
    let scroll = nodes.iter().find(|node| node.role() == Role::ScrollView);
    let beyond = scroll.and_then(Node::scroll_y_max).expect("a scroll");
    assert!(beyond > 400.0 * 40.0, "{beyond}: all of them have room");
}

/// Those with trouble first, those that are away last; this phone before the others that do as it does, and
/// those in the order of their ids however they are told.
#[test]
fn trouble_first() {
    let order = |state: &State| {
        let said = says(&mut shown_by(state, b"mesh", device(false), SIZE));
        let names = said.into_iter().filter(|s| {
            ["This phone", "attic", "The old laptop under the stairs.."].contains(&&**s)
                || s.starts_with("4f2a 91c0 77be 02d5 ")
                || (s.len() > 18 && s.chars().all(|c| c == ' ' || c.is_ascii_hexdigit()))
        });
        names.collect::<Vec<_>>()
    };
    let mut state = many();
    let first = order(&state);
    let short = |id: &str| grouped(id, 16);
    assert_eq!(
        first,
        [
            // By a name, two of which are the same: those by their ids.
            "attic".into(),
            "4f2a 91c0 77be 02d5 bbbb".into(),
            "This phone".into(),
            "4f2a 91c0 77be 02d5 aaaa \u{b7} Direct, runs ".into(),
            short("8d31f07ac9e25b60"),
            "The old laptop under the stairs..".into(),
            short("e90b6d2f18c4a753"),
        ]
    );
    state.members.reverse();
    assert_eq!(order(&state), first);
}

/// The members not asked for yet, this phone is in the mesh all the same; and once.
#[test]
fn this_phone_is_always_there_once() {
    let mut state = alone();
    let count = |state: &State, what: &str| {
        let said = says(&mut shown_by(state, b"mesh", device(false), SIZE));
        said.iter().filter(|s| *s == what).count()
    };
    assert_eq!(count(&state, "This phone"), 1);
    assert_eq!(count(&state, "Holds nothing"), 1);
    state.members.clear();
    state.held = None;
    assert_eq!(count(&state, "This phone"), 1);
    assert_eq!(
        count(&state, "Holds nothing"),
        0,
        "not said yet: nothing is claimed"
    );
}

/// The marks the box sets about a command are not for a person; its lines are shown as they came.
#[test]
fn no_marks_about_a_command() {
    let mut state = refused();
    let marked = |state: &State, kept: &[u8]| {
        let said = says(&mut shown_by(state, kept, device(false), SIZE));
        said.iter().any(|s| s.contains('`'))
    };
    assert!(!marked(&state, b""));
    state = many();
    state.lines.push(Line {
        text: "refused: no `enter` line".into(),
        told: false,
    });
    assert!(marked(&state, b"settings\nsays"));
}

/// A box that has stopped says why, in the mesh and before it.
#[test]
fn stopped_and_why() {
    for state in [out(), alone()] {
        let state = State {
            runs: Runs::Stopped(Some("no room left".into())),
            ..state
        };
        let said = says(&mut shown_by(&state, b"mesh", device(false), SIZE));
        assert!(said.iter().any(|s| s == "no room left"), "{said:?}");
        assert!(said.iter().any(|s| s == "Stopped"), "{said:?}");
    }
}

/// With the largest letters and in a narrow window: the button that enters is there whole, and what is new is
/// in sight, down to its end.
#[test]
fn the_way_in_is_never_pushed_out() {
    let large = Device {
        letters: largest(),
        ..device(false)
    };
    for size in [SIZE, NARROW] {
        let window = Rect::new(0.0, 0.0, f64::from(size.0), f64::from(size.1));
        let mut ui = shown_by(&out(), &[], large, size);
        for state in [out(), refused()] {
            news(&mut ui, &state);
            let buttons = ui.buttons();
            for button in &buttons[1..] {
                assert_eq!(window.union(*button), window, "{button:?} in {size:?}");
            }
        }
    }
}
