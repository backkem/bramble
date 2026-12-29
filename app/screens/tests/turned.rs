//! The screens on whatever they are shown: a phone upright and on its side, a small tablet, a computer's window narrow and
//! low. All that is pressed can be reached there, and who turns it is where they were. The pictures are written to
//! `target/pictures/turned`, for the eye.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use look::tree::{Part, parts};
use masonry::accesskit::Action;
use masonry::core::TextEvent;
use masonry::kurbo::Rect;
use masonry::peniko::Blob;
use oxidroid_xilem::raster::Way;
use oxidroid_xilem::{App, Device, Fonts, Insets, Letters, Size, Touch, Ui};
use screens::made_up::computer;
use screens::{
    Browser, Devenv, Draws, Here, Invites, Key, Leaves, Made, Place, Runs, Scan, Screens, Seen,
    Standing, State, Step, WORKBENCH, Wish,
};

type Shown = Ui<Screens>;

/// What they are shown on: its size, and what reaches in from its edges.
#[derive(Clone, Copy)]
struct On {
    name: &'static str,
    size: (u32, u32),
    insets: Insets,
    /// Whether its letters are at their largest.
    large: bool,
}

const fn on(name: &'static str, size: (u32, u32), [left, top, right, bottom]: [f64; 4]) -> On {
    On {
        name,
        size,
        insets: Insets {
            left,
            top,
            right,
            bottom,
        },
        large: false,
    }
}

const UPRIGHT: On = on("upright", (412, 915), [0.0, 24.0, 0.0, 24.0]);
/// Its camera is at the left then, and its bar still below.
const SIDE: On = on("side", (915, 412), [44.0, 0.0, 0.0, 24.0]);
/// Turned the other way, with a bar of buttons, which stays where it is on the phone.
const OTHER: On = on("other-side", (915, 412), [48.0, 24.0, 44.0, 0.0]);
/// A smaller one.
const SMALL: On = on("small-side", (740, 360), [32.0, 0.0, 0.0, 24.0]);
const LARGE: On = On {
    name: "side-large",
    large: true,
    ..SIDE
};
const TABLET: On = on("tablet", (700, 1000), [0.0, 24.0, 0.0, 24.0]);
const TABLET_SIDE: On = on("tablet-side", (1280, 800), [0.0, 24.0, 0.0, 24.0]);
const NARROW: On = on("narrow", (420, 860), [0.0; 4]);
const LOW: On = on("low", (1100, 400), [0.0; 4]);

fn device(on: On, dark: bool) -> Device {
    Device {
        insets: on.insets,
        dark,
        letters: match on.large {
            true => Letters::of(|size| if size < 20.0 { 1.8 * size } else { 1.3 * size }),
            false => Letters::DRAWN,
        },
        still: true,
    }
}

fn shown(state: &State, on: On, dark: bool) -> Shown {
    let device = device(on, dark);
    let font = include_bytes!("fonts/Roboto-Regular.ttf");
    let fonts = Fonts::Only(Blob::new(Arc::new(font)));
    let way = |_: &Screens, _: Duration| Way {
        threads: 1,
        changed_only: false,
    };
    let mut app = Screens::begin(&[], &device);
    app.take(Arc::new(state.clone()));
    let mut ui = Ui::new(app, device, on.size, 1.0, fonts, way).expect("an interface");
    laid(&mut ui, on);
    ui
}

fn laid(ui: &mut Shown, on: On) {
    let (width, height) = on.size;
    let _ = ui.laid(Some(Size {
        width,
        height,
        scale: 1.0,
    }));
    ui.draw(Duration::ZERO).expect("a frame");
}

/// It is turned, or the window made another.
fn turn(ui: &mut Shown, to: On) {
    let _ = ui.device(device(to, false));
    let _ = ui.resize(to.size.0, to.size.1).expect("the size");
    laid(ui, to);
}

/// The first that is pressed and whose name has `name` in it; one that is called just that before all others.
fn find(ui: &mut Shown, name: &str) -> Option<Part> {
    let all: Vec<Part> = parts(ui).into_iter().filter(|part| part.pressed).collect();
    let just = all.iter().find(|part| part.name == name);
    just.or(all.iter().find(|part| part.name.contains(name)))
        .cloned()
}

fn press(ui: &mut Shown, name: &str) {
    let part = find(ui, name).unwrap_or_else(|| panic!("no {name:?} in {:#?}", names(ui)));
    let _ = ui.access(part.node, Action::ScrollIntoView);
    ui.draw(Duration::ZERO).expect("a frame");
    let at = find(ui, name).expect("it is there still").at.center();
    let _ = ui.touch(Touch::Down(at.x, at.y), Duration::ZERO);
    let _ = ui.touch(Touch::Up(at.x, at.y), Duration::ZERO);
    ui.draw(Duration::ZERO).expect("a frame");
}

fn names(ui: &mut Shown) -> Vec<String> {
    parts(ui).into_iter().map(|part| part.name).collect()
}

fn says(ui: &mut Shown, what: &str) -> bool {
    names(ui).iter().any(|name| name.contains(what))
}

fn wishes(ui: &mut Shown) -> Vec<Wish> {
    ui.take(Screens::wishes)
}

fn keep(ui: &Shown, name: &str) {
    let (w, h) = ui.window();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pictures/turned");
    std::fs::create_dir_all(&path).expect("the directory");
    let file = std::fs::File::create(path.join(format!("{name}.png"))).expect("the file");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("a header");
    let rows: Vec<u8> = (0..h).flat_map(|y| ui.pixels().row(y).to_vec()).collect();
    writer.write_image_data(&rows).expect("the pixels");
}

/// The same, on a phone or a computer.
fn of(here: Here) -> State {
    let mut state = State { here, ..computer() };
    if here == Here::Phone {
        (state.stays, state.starts, state.key) = (None, None, Key::Unknown);
    }
    state
}

/// With a workbench, its environments, and more than a line to say.
fn worked(here: Here) -> State {
    let mut state = of(here);
    let own = &mut state.own[0];
    (own.id, own.name, own.mark) = (WORKBENCH.into(), "Lines".into(), "".into());
    own.about = "Workbench, 7".into();
    own.goes = "What you say to Lines goes to its maker, who writes it down.".into();
    let devenv = |name: &str, made| Devenv {
        name: name.into(),
        version: "0.6.3".into(),
        made,
    };
    state.memory = Some(640);
    state.devenvs = Some(vec![
        devenv("blood", Made::Comes(7, 26)),
        devenv("javascript", Made::Here),
    ]);
    state
}

fn opened(mut state: State, hears: bool) -> State {
    let own = &mut state.own[0];
    own.shows = Some("Reach for the edge, and mind the thorns on your way".into());
    (own.hears, own.place) = (hears, Place::Inside);
    state
}

fn standing(here: Here, mesh: Standing) -> State {
    State { mesh, ..of(here) }
}

/// A camera's picture: light at its left, and dark at its right.
fn seen() -> Seen {
    let grey: Vec<u8> = (0..480 * 640)
        .map(|at| 220 - (at % 480 / 3) as u8)
        .collect();
    Seen::new(480, &grey).expect("a picture")
}

/// Every place there is: what it is called, the state, and what is pressed on the way there.
fn places(here: Here) -> Vec<(&'static str, State, Vec<&'static str>)> {
    let mut troubled = of(here);
    troubled.browser = Browser::Shut("Another app has port 47080. Bramble keeps trying".into());
    troubled.leaves = Leaves::Failed("The box does not answer.".into());
    if let Some(held) = &mut troubled.held {
        held.only_here = 3;
    }
    for app in troubled.apps.iter_mut().flatten() {
        app.draws = Draws::Here;
        let why = "its image is not here yet, and the box that has it does not answer. It is asked again in a \
                   minute, and in every minute after that, until it does or another has it";
        app.why = Some(why.into());
    }
    let stopped = State {
        runs: Runs::Stopped(Some("Its port is another program's.".into())),
        ..of(here)
    };
    let refused = "The clipboard holds no Bramble code. Copy the code again, then come back.";
    let scan = Scan {
        seen: Some(seen()),
        other: true,
    };
    let check = Step::Check("7K2M QX4P".into());
    let mut all = vec![
        ("apps", of(here), vec![]),
        ("apps-troubled", troubled.clone(), vec![]),
        ("apps-stopped", stopped, vec![]),
        ("app", troubled.clone(), vec!["Noticeboard. "]),
        ("mesh", troubled.clone(), vec!["Mesh"]),
        ("box", of(here), vec!["Mesh", "Attic"]),
        ("settings", troubled, vec!["Settings"]),
        ("says", of(here), vec!["Settings", "What the box says"]),
        ("leave", of(here), vec!["Settings", "Leave this mesh"]),
        (
            "delete",
            of(here),
            vec!["Settings", "Leave this mesh", "Leave"],
        ),
        ("bench", worked(here), vec!["Lines. "]),
        ("own", opened(of(here), false), vec![]),
        ("own-hears", opened(of(here), true), vec![]),
        ("own-bench", opened(worked(here), false), vec![]),
        ("join", standing(here, Standing::Out), vec![]),
        (
            "join-settings",
            standing(here, Standing::Out),
            vec!["Settings"],
        ),
        (
            "join-says",
            standing(here, Standing::Out),
            vec!["Settings", "What the box says"],
        ),
        (
            "join-refused",
            standing(here, Standing::Refused(refused.into())),
            vec![],
        ),
        (
            "join-check",
            standing(here, Standing::Joining(check)),
            vec![],
        ),
    ];
    match here {
        Here::Phone => {
            all.push(("no-camera", standing(here, Standing::NoCamera), vec![]));
            all.push(("scan", standing(here, Standing::Scanning(scan)), vec![]));
        }
        Here::Computer => {
            all.push(("add", of(here), vec!["Add an app"]));
            let code = "BRAMBLE-JOIN-7K2M-QX4P-0123456789ABCDEFGHJKMNPQRSTVWXYZ";
            for (name, invites) in [
                ("device", Invites::Making),
                ("device-code", Invites::Code(code.into())),
                ("device-asks", Invites::Asks("7K2M QX4P".into())),
            ] {
                let state = State {
                    invites,
                    ..of(here)
                };
                all.push((name, state, vec!["Mesh", "Add a device"]));
            }
            all.push((
                "name",
                of(here),
                vec!["Settings", "Rename|Change this computer's name"],
            ));
        }
    }
    all
}

/// Along these, where one is not there along the other of two names. What the box says is with the settings where there is
/// room, and nowhere to go to.
fn go(ui: &mut Shown, presses: &[&str]) {
    for names in presses {
        let name = names.split('|').find(|name| find(ui, name).is_some());
        match name {
            Some(name) => press(ui, name),
            None => assert_eq!(*names, "What the box says"),
        }
    }
}

/// Nothing lies over another thing, as they are when it is opened.
fn apart(ui: &mut Shown, on: On, place: &str) {
    let all: Vec<Part> = parts(ui).into_iter().filter(|part| part.seen).collect();
    // A dialog, and all that is behind it.
    let whole = |part: &Part| part.pressed && part.at.width() >= f64::from(on.size.0);
    if all.iter().any(whole) {
        return;
    }
    for (at, one) in all.iter().enumerate() {
        for other in &all[at + 1..] {
            let both = one.at.intersect(other.at);
            // What is pressed may hold others, and lines are close to each other.
            let holds = one.at.union(other.at) == one.at || one.at.union(other.at) == other.at;
            let over = both.width() > 4.0 && both.height() > 12.0 && !holds;
            let what = format!("{}: {place}: {:?} and {:?}", on.name, one.name, other.name);
            assert!(!over, "over each other, {what}");
        }
    }
}

/// What is pressed is all to be seen when it is gone to, clear of what reaches in from the edges, and as large as a finger
/// wants it where a finger presses.
fn reached(ui: &mut Shown, on: On, here: Here, place: &str) {
    let (width, height) = (f64::from(on.size.0), f64::from(on.size.1));
    let Insets {
        left,
        top,
        right,
        bottom,
    } = on.insets;
    let clear = Rect::new(left, top, width - right, height - bottom).inflate(0.5, 0.5);
    let whole = Rect::new(0.0, 0.0, width, height);
    for part in parts(ui).into_iter().filter(|part| part.pressed) {
        let _ = ui.access(part.node, Action::ScrollIntoView);
        ui.draw(Duration::ZERO).expect("a frame");
        let same = |ui: &mut Shown| {
            let now = parts(ui).into_iter().find(|now| now.node == part.node);
            now.unwrap_or_else(|| panic!("{}: {place}: {} is gone", on.name, part.name))
        };
        let mut now = same(ui);
        // What is rolled goes on under the bar below: there is as much more to roll.
        for _ in 0..20 {
            if now.at.y1 > clear.y1 {
                roll(ui, now.at.center().x, 24.0);
                now = same(ui);
            }
        }
        let at = now.at;
        let what = format!("{}: {place}: {:?} at {at}", on.name, part.name);
        // What lies behind a dialog closes it, and is all of the window.
        if at.width() >= whole.width() && at.height() >= whole.height() {
            continue;
        }
        assert!(now.seen, "not all seen, {what}");
        assert!(clear.union(at) == clear, "under an edge, {what}");
        if here == Here::Phone {
            assert!(at.height() >= 44.0 && at.width() >= 44.0, "small, {what}");
        }
    }
}

#[test]
fn nothing_is_out_of_reach() {
    for (here, all) in [
        (
            Here::Phone,
            vec![UPRIGHT, SIDE, OTHER, SMALL, LARGE, TABLET, TABLET_SIDE],
        ),
        (Here::Computer, vec![NARROW, LOW]),
    ] {
        for (place, state, presses) in places(here) {
            for on in &all {
                for (day, dark) in [("", false), ("-night", true)] {
                    let mut ui = shown(&state, *on, dark);
                    go(&mut ui, &presses);
                    let _ = wishes(&mut ui);
                    keep(&ui, &format!("{}-{place}{day}", on.name));
                    if !dark {
                        apart(&mut ui, *on, place);
                        reached(&mut ui, *on, here, place);
                    }
                }
            }
        }
    }
}

/// Rolled some way, if there is any: it moves with a finger.
fn roll(ui: &mut Shown, x: f64, by: f64) {
    let y = f64::from(ui.window().1) * 0.45;
    let _ = ui.touch(Touch::Down(x, y), Duration::ZERO);
    for step in 1..=10_u32 {
        let now = Duration::from_millis(16 * u64::from(step));
        let _ = ui.touch(Touch::Move(x, y - by * f64::from(step) / 10.0), now);
    }
    // It lay still before it was let go, and so does not go on.
    let _ = ui.touch(Touch::Up(x, y - by), Duration::from_secs(1));
    ui.draw(Duration::from_secs(1)).expect("a frame");
}

fn pixels(ui: &Shown) -> Vec<u8> {
    let high = ui.window().1;
    (0..high)
        .flat_map(|y| ui.pixels().row(y).to_vec())
        .collect()
}

/// Turned in the middle of any place, one is there still, nothing was asked for, and turned back all is as it was, to the pixel.
#[test]
fn who_turns_it_is_where_they_were() {
    for (here, from, to) in [
        (Here::Phone, UPRIGHT, SIDE),
        (Here::Phone, SIDE, UPRIGHT),
        (Here::Phone, UPRIGHT, OTHER),
        (Here::Phone, TABLET, TABLET_SIDE),
        (Here::Computer, NARROW, LOW),
    ] {
        for (place, state, presses) in places(here) {
            let what = format!("{place}, from {} to {}", from.name, to.name);
            let mut ui = shown(&state, from, false);
            go(&mut ui, &presses);
            roll(&mut ui, f64::from(from.size.0) * 0.6, 120.0);
            let _ = wishes(&mut ui);
            let (at, before) = (ui.place(), pixels(&ui));
            turn(&mut ui, to);
            assert_eq!(ui.place(), at, "{what}");
            if place == "own" {
                let spot = ui.app().spot().expect("room for it");
                let (left, right) = (to.insets.left, to.insets.right);
                assert!(spot.x >= left && spot.x + spot.width <= f64::from(to.size.0) - right);
                let low = to.size.1 < 480;
                let high = f64::from(to.size.1) - to.insets.top - to.insets.bottom;
                assert_eq!(spot.height == high, low, "{what}: the bar costs no height");
            }
            turn(&mut ui, from);
            assert_eq!(ui.place(), at, "{what}, and back");
            assert!(pixels(&ui) == before, "another picture: {what}, and back");
            assert_eq!(wishes(&mut ui), [], "{what}");
        }
    }
}

/// What is written is there still, and a page gone into from a list that is beside it is left to the list.
#[test]
fn what_was_begun_goes_on() {
    let mut ui = shown(&of(Here::Computer), NARROW, false);
    press(&mut ui, "Settings");
    press(&mut ui, "Change this computer's name");
    let line = parts(&mut ui).into_iter().find(|part| part.text.is_some());
    let _ = ui.access(line.expect("a line to write in").node, Action::Focus);
    let _ = ui.text(TextEvent::ClipboardPaste("New ".into()));
    ui.draw(Duration::ZERO).expect("a frame");
    for on in [NARROW, LOW, NARROW] {
        turn(&mut ui, on);
    }
    press(&mut ui, "Save");
    assert_eq!(wishes(&mut ui), [Wish::Name("New Study".into())]);

    // From an app to one of its boxes, and back by each way.
    let mut ui = shown(&of(Here::Phone), UPRIGHT, false);
    press(&mut ui, "Noticeboard. On 3 boxes");
    press(&mut ui, "Attic");
    turn(&mut ui, TABLET_SIDE);
    assert!(says(&mut ui, "Attic") && !says(&mut ui, "Boxes"));
    press(&mut ui, "Back");
    assert_eq!(ui.place().0, "an app");
    turn(&mut ui, SIDE);
    press(&mut ui, "Back to Apps");
    assert_eq!(ui.place().0, "the apps");

    // Beside the list another is chosen in the first one's place, and one step back is the list.
    press(&mut ui, "Mesh");
    turn(&mut ui, TABLET_SIDE);
    press(&mut ui, "Attic");
    press(&mut ui, "Phone");
    turn(&mut ui, UPRIGHT);
    assert_eq!(ui.place().0, "a box");
    press(&mut ui, "Back");
    assert_eq!(ui.place().0, "the mesh");
}
