//! The screens in a computer's window, with no window: every one at the three widths, by day and by night, and what is
//! pressed there. The pictures are written to `target/pictures/desk`, for the eye.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use look::tree::{Part, parts};
use masonry::accesskit::Action;
use masonry::peniko::Blob;
use oxidroid_xilem::raster::Way;
use oxidroid_xilem::{App, Device, Fonts, Insets, Letters, Size, Touch, Ui};
use screens::made_up::computer;
use screens::{
    Adds, Arrives, Comes, Devenv, Draws, From, Instead, Invites, Key, Made, Place, Runs, Screens,
    Standing, State, Step, WORKBENCH, Wish,
};

type Shown = Ui<Screens>;

const WIDE: (u32, u32) = (1280, 860);
const MID: (u32, u32) = (820, 860);
const SLIM: (u32, u32) = (420, 860);

fn shown_so(state: &State, (width, height): (u32, u32), dark: bool) -> Shown {
    let device = Device {
        insets: Insets::default(),
        dark,
        letters: Letters::DRAWN,
        still: true,
    };
    let fonts = match std::env::var_os("SCREENS_FONTS") {
        Some(_) => Fonts::System,
        None => {
            let font = include_bytes!("fonts/Roboto-Regular.ttf");
            Fonts::Only(Blob::new(Arc::new(font)))
        }
    };
    let way = |_: &Screens, _: Duration| Way {
        threads: 1,
        changed_only: false,
    };
    let mut app = Screens::begin(&[], &device);
    app.take(Arc::new(state.clone()));
    let mut ui = Ui::new(app, device, (width, height), 1.0, fonts, way).expect("an interface");
    let _ = ui.laid(Some(Size {
        width,
        height,
        scale: 1.0,
    }));
    ui.draw(Duration::ZERO).expect("a frame");
    ui
}

fn named(ui: &mut Shown, name: &str) -> Part {
    let all = parts(ui);
    let part = all.iter().find(|part| part.pressed && part.name == name);
    part.unwrap_or_else(|| {
        let names: Vec<&str> = all.iter().map(|part| &*part.name).collect();
        panic!("no {name:?} in {names:#?}")
    })
    .clone()
}

fn press(ui: &mut Shown, name: &str) {
    let part = named(ui, name);
    let _ = ui.access(part.node, Action::ScrollIntoView);
    ui.draw(Duration::ZERO).expect("a frame");
    let at = named(ui, name).at.center();
    let _ = ui.touch(Touch::Down(at.x, at.y), Duration::ZERO);
    let _ = ui.touch(Touch::Up(at.x, at.y), Duration::ZERO);
    ui.draw(Duration::ZERO).expect("a frame");
}

/// The same with one whose name begins so.
fn press_begun(ui: &mut Shown, begins: &str) {
    let all = parts(ui);
    let part = (all.into_iter()).find(|part| part.pressed && part.name.starts_with(begins));
    press(ui, &part.expect("one that begins so").name);
}

fn wishes(ui: &mut Shown) -> Vec<Wish> {
    ui.take(Screens::wishes)
}

fn keep(ui: &Shown, name: &str) {
    let (w, h) = ui.window();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pictures/desk");
    std::fs::create_dir_all(&path).expect("the directory");
    let file = std::fs::File::create(path.join(format!("{name}.png"))).expect("the file");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("a header");
    let rows: Vec<u8> = (0..h).flat_map(|y| ui.pixels().row(y).to_vec()).collect();
    writer.write_image_data(&rows).expect("the pixels");
}

/// The same with an app of its own there.
fn with_own(place: Place) -> State {
    let mut state = computer();
    state.own[0].shows = Some("Reach for the edge".into());
    state.own[0].place = place;
    state
}

fn code() -> Invites {
    Invites::Code("BRAMBLE-JOIN-7K2M-QX4P-0123456789ABCDEFGHJKMNPQRSTVWXYZ".into())
}

#[test]
fn every_screen_at_every_width() {
    let out = State {
        mesh: Standing::Out,
        ..computer()
    };
    let asked = State {
        invites: Invites::Asks("7K2M QX4P".into()),
        ..computer()
    };
    let invited = State {
        invites: code(),
        ..computer()
    };
    let checks = State {
        mesh: Standing::Joining(Step::Check("7K2M QX4P".into())),
        ..computer()
    };
    let stopped = State {
        runs: Runs::Stopped(Some("Its port is another program's.".into())),
        ..computer()
    };
    // One that draws is opened within the window, and in the browser by what there is behind its card.
    let mut draws = computer();
    draws.unopened = Some("This app was made for a newer Bramble. Update this one first.".into());
    for app in draws.apps.iter_mut().flatten() {
        app.draws = Draws::Here;
    }
    let scenes: [(&str, &State, &[&str]); 16] = [
        ("draws", &draws, &[]),
        ("draws-app", &draws, &["Pages. On 2 boxes"]),
        ("apps", &computer(), &[]),
        ("apps-stopped", &stopped, &[]),
        ("app", &computer(), &["Noticeboard. On 3 boxes"]),
        ("mesh", &computer(), &["Mesh"]),
        (
            "mesh-box",
            &computer(),
            &["Mesh", "Attic Direct, runs 2 apps Up"],
        ),
        ("settings", &computer(), &["Settings"]),
        ("add", &computer(), &["Add an app"]),
        ("device", &invited, &["Mesh", "Add a device"]),
        ("device-asks", &asked, &["Mesh", "Add a device"]),
        ("leave", &computer(), &["Settings", "Leave this mesh"]),
        ("own", &with_own(Place::Inside), &[]),
        ("own-apart", &with_own(Place::Apart), &[]),
        ("join", &out, &[]),
        ("join-check", &checks, &[]),
    ];
    for (width, size) in [("wide", WIDE), ("mid", MID), ("slim", SLIM)] {
        for (name, state, presses) in &scenes {
            // In a narrow window the row of a box has its id too, and is spoken so.
            let slim = |name: &&str| size == SLIM && name.starts_with("Attic");
            for (day, dark) in [("", false), ("-night", true)] {
                let mut ui = shown_so(state, size, dark);
                for name in *presses {
                    match slim(name) {
                        true => press_begun(&mut ui, "Attic"),
                        false => press(&mut ui, name),
                    }
                }
                keep(&ui, &format!("{name}-{width}{day}"));
            }
        }
    }
}

/// The box says something new.
fn news(ui: &mut Shown, state: &State) {
    let _ = ui.change(|app| app.take(Arc::new(state.clone())));
    ui.draw(Duration::ZERO).expect("a frame");
}

fn names(ui: &mut Shown) -> Vec<String> {
    parts(ui).into_iter().map(|part| part.name).collect()
}

fn says(ui: &mut Shown, what: &str) -> bool {
    names(ui).iter().any(|name| name == what)
}

#[test]
fn a_device_is_let_in() {
    for size in [WIDE, MID, SLIM] {
        let mut ui = shown_so(&computer(), size, false);
        press(&mut ui, "Mesh");
        press(&mut ui, "Add a device");
        assert_eq!(wishes(&mut ui), [Wish::Invite]);
        assert!(says(&mut ui, "Getting a code"));
        assert!(!says(&mut ui, "Boxes"), "what is behind is out of reach");
        let mut state = computer();
        state.invites = code();
        news(&mut ui, &state);
        press(&mut ui, "Copy the code");
        state.invites = Invites::Asks("7K2M QX4P".into());
        news(&mut ui, &state);
        press(&mut ui, "Add");
        assert_eq!(wishes(&mut ui), [Wish::CopyCode, Wish::Admit(true)]);
        news(&mut ui, &computer());
        assert!(says(&mut ui, "Boxes"), "let in, the dialog goes");
    }
    let mut ui = shown_so(&computer(), WIDE, false);
    press(&mut ui, "Mesh");
    press(&mut ui, "Add a device");
    press(&mut ui, "Back");
    assert_eq!(wishes(&mut ui), [Wish::Invite, Wish::EndInvite]);
}

#[test]
fn an_app_of_its_own_is_opened_and_left() {
    let mut ui = shown_so(&computer(), WIDE, false);
    press(&mut ui, "Open Thicket");
    assert_eq!(wishes(&mut ui), [Wish::OpenOwn("thicket".into())]);
    assert!(ui.app().spot().is_none());
    news(&mut ui, &with_own(Place::Inside));
    let spot = ui.app().spot().expect("room for it");
    assert_eq!((spot.x, spot.y), (112.0, 70.0));
    assert_eq!((spot.width, spot.height), (1152.0, 774.0));
    press(&mut ui, "Whole screen");
    press(&mut ui, "Own window");
    let places = [Place::Whole, Place::Apart].map(Wish::PlaceOwn);
    assert_eq!(wishes(&mut ui), places);
    // In a window of its own, one goes on here without leaving it.
    news(&mut ui, &with_own(Place::Apart));
    assert!(says(&mut ui, "Thicket has a window of its own"));
    press(&mut ui, "Mesh");
    assert!(says(&mut ui, "Boxes"));
    press(&mut ui, "Apps");
    press(&mut ui, "Open Thicket");
    assert_eq!(wishes(&mut ui), [Wish::OpenOwn("thicket".into())]);
    press(&mut ui, "Bring it back");
    assert_eq!(wishes(&mut ui), [Wish::PlaceOwn(Place::Inside)]);
    // Inside, one leaves it.
    news(&mut ui, &with_own(Place::Inside));
    press(&mut ui, "Mesh");
    assert_eq!(wishes(&mut ui), [Wish::LeaveOwn]);
}

#[test]
fn the_window_is_made_narrower_and_wider() {
    let mut ui = shown_so(&computer(), WIDE, false);
    press(&mut ui, "Mesh");
    press(&mut ui, "Attic Direct, runs 2 apps Up");
    assert!(says(&mut ui, "Boxes") && says(&mut ui, "Reached"));
    for ((width, height), beside) in [(SLIM, false), (MID, false), (WIDE, true)] {
        let _ = ui.resize(width, height).expect("the size");
        let _ = ui.laid(Some(Size {
            width,
            height,
            scale: 1.0,
        }));
        ui.draw(Duration::ZERO).expect("a frame");
        assert!(says(&mut ui, "Reached"), "{width}: the box is still there");
        assert_eq!(says(&mut ui, "Boxes"), beside, "{width}");
    }
}

/// There is one workbench, and what was worked on at it goes when its owner says so of just that.
#[test]
fn a_workbench_is_replaced_and_removed() {
    let mut state = computer();
    let own = &mut state.own[0];
    (own.id, own.name) = (WORKBENCH.into(), "Lines".into());
    (own.from, own.mark) = (From::File, "".into());
    own.about = "Workbench, 7".into();
    let mut ui = shown_so(&state, WIDE, false);
    assert!(says(&mut ui, "Workbench, 7"));
    keep(&ui, "apps-workbench");

    // While its code is made ready it cannot be opened, and can be given up; one that is there is worked at till another is ready.
    let mut comes = state.clone();
    comes.own[0].from = From::Coming;
    news(&mut ui, &comes);
    assert!(says(&mut ui, "Being made ready"));
    assert!(!says(&mut ui, "Remove Lines"));
    comes.own[0].parts = Some((3, 17));
    news(&mut ui, &comes);
    keep(&ui, "workbench-comes");
    assert!(says(&mut ui, "Being made ready, 3 of 17"));
    assert!(says(&mut ui, "Remove Lines") && !says(&mut ui, "Open Lines"));
    comes.own[0].from = From::File;
    news(&mut ui, &comes);
    keep(&ui, "workbench-another-comes");
    assert!(says(&mut ui, "The next one, 3 of 17 ready"));
    assert!(says(&mut ui, "Open Lines"));
    news(&mut ui, &state);
    let another = State {
        comes: Some(Comes {
            name: "Lines".into(),
            instead: Instead::Workbench,
        }),
        ..state.clone()
    };
    news(&mut ui, &another);
    keep(&ui, "workbench-replaced");
    assert!(names(&mut ui).iter().all(|name| name != "Add as another"));
    press(&mut ui, "Replace");
    assert_eq!(wishes(&mut ui), [Wish::Adds(Adds::Instead)]);
    news(&mut ui, &state);

    press(&mut ui, "Remove Lines");
    keep(&ui, "workbench-removed");
    press(&mut ui, "Remove");
    press(&mut ui, "Remove Lines");
    press(&mut ui, "Remove, and delete all that is in it");
    let wished = [Wish::RemoveOwn(WORKBENCH.into()), Wish::RemoveWork];
    assert_eq!(wishes(&mut ui), wished);

    // The workbench is gone and what was worked on is not: it is deleted by one Yes, and by none that was asked before one came.
    let mut left = computer();
    (left.worked, left.left) = (true, true);
    news(&mut ui, &left);
    keep(&ui, "work-left");
    assert!(says(&mut ui, "Kept from the workbench you removed"));
    press(&mut ui, "Delete your work");
    keep(&ui, "work-deleted");
    press(&mut ui, "Back");
    press(&mut ui, "Delete your work");
    news(&mut ui, &state);
    assert!(!says(&mut ui, "Delete") && !says(&mut ui, "Delete your work"));
    news(&mut ui, &left);
    assert!(!says(&mut ui, "Delete"));
    press(&mut ui, "Delete your work");
    press(&mut ui, "Delete");
    assert_eq!(wishes(&mut ui), [Wish::RemoveWork]);
    news(&mut ui, &computer());
    assert!(!says(&mut ui, "Delete your work"));

    let stays = "Your workbench and what is in it stay here.";
    for (worked, name) in [(false, "leave"), (true, "leave-worked")] {
        let of = State {
            worked,
            ..computer()
        };
        let mut ui = shown_so(&of, WIDE, false);
        press(&mut ui, "Settings");
        press(&mut ui, "Leave this mesh");
        keep(&ui, name);
        // Each line of it has a name of its own.
        assert_eq!(names(&mut ui).concat().contains(stays), worked);
    }
}

/// A computer with a workbench that has these environments.
fn with_devenvs(devenvs: Vec<Devenv>) -> State {
    let mut state = computer();
    let own = &mut state.own[0];
    (own.id, own.name) = (WORKBENCH.into(), "Lines".into());
    (own.from, own.mark) = (From::File, "".into());
    own.about = "Workbench, 7".into();
    own.goes = "What you say to Lines goes to its maker, who writes it down.".into();
    state.memory = Some(640);
    state.devenvs = Some(devenvs);
    state
}

fn devenv(name: &str, made: Made) -> Devenv {
    Devenv {
        name: name.into(),
        version: "0.6.3".into(),
        made,
    }
}

/// What the workbench builds with is behind its card: each is seen on its way, replaced and removed there, and its owner is
/// asked first what that means for what runs.
#[test]
fn a_workbench_has_environments() {
    for (at, size) in [("wide", WIDE), ("mid", MID), ("slim", SLIM)] {
        let mut ui = shown_so(&with_devenvs(Vec::new()), size, false);
        press(&mut ui, "Lines. Workbench, 7");
        keep(&ui, &format!("bench-none-{at}"));
        press(&mut ui, "Add a development environment");
        assert_eq!(wishes(&mut ui), [Wish::AddOwn]);

        let arrives = Arrives {
            again: false,
            anew: true,
            works: true,
            tight: Some(
                "Blood may not fit here: it takes about 98 MB of memory, where 60 MB are free."
                    .into(),
            ),
        };
        let mut state = with_devenvs(Vec::new());
        state.comes = Some(Comes {
            name: "blood".into(),
            instead: Instead::Devenv(arrives.clone()),
        });
        news(&mut ui, &state);
        keep(&ui, &format!("bench-asks-{at}"));
        assert!(says(&mut ui, "Add Blood to the workbench?"));
        let all = names(&mut ui).concat();
        for says in [
            "Something is running there now.",
            "starts anew",
            "60 MB are free",
        ] {
            assert!(all.contains(says), "{says}: {all}");
        }
        press(&mut ui, "Add");
        assert_eq!(wishes(&mut ui), [Wish::Adds(Adds::Instead)]);

        let failed = "Its code is not in the form.";
        let mut state = with_devenvs(vec![
            devenv("blood", Made::Comes(7, 26)),
            devenv("javascript", Made::Here),
            devenv("other", Made::Failed(failed.into())),
        ]);
        news(&mut ui, &state);
        keep(&ui, &format!("bench-{at}"));
        let memory = "Memory: 640 MB, Bramble and all that runs in it";
        let goes = "What you say to Lines goes to its maker, who writes it down.";
        // Each line that is broken has two names.
        let all = names(&mut ui).join(" ").replace("  ", " ");
        for line in [
            "Being made ready, 7 of 26",
            "Version 0.6.3",
            failed,
            memory,
            goes,
        ] {
            assert!(all.contains(line), "{line}");
        }
        press(&mut ui, if size == SLIM { "Back" } else { "Back to Apps" });
        press(&mut ui, "Lines. Blood: being made ready, 7 of 26");
        press(&mut ui, "Replace Blood");
        press(&mut ui, "Remove Blood");
        keep(&ui, &format!("bench-removes-{at}"));
        press(&mut ui, "Remove");
        assert_eq!(
            wishes(&mut ui),
            [Wish::AddOwn, Wish::RemoveDevenv("blood".into())]
        );

        // Another version, which nothing is in the way of.
        state.comes = Some(Comes {
            name: "blood".into(),
            instead: Instead::Devenv(Arrives {
                again: true,
                ..Arrives::default()
            }),
        });
        news(&mut ui, &state);
        assert!(says(&mut ui, "Replace Blood?"));
        press(&mut ui, "Back");
        assert_eq!(wishes(&mut ui), [Wish::Adds(Adds::Not)]);
        // Its workbench is gone, and one is back at the apps.
        news(&mut ui, &computer());
        assert!(says(&mut ui, "On this computer"));
        assert!(!says(&mut ui, "Lines. Workbench, 7"));
    }
}

/// An app that runs on the mesh's boxes is added from what is offered or from its file, and taken out again, by whoever has
/// the mesh's key; others are told where that is.
#[test]
fn an_app_of_the_mesh_is_added_replaced_and_removed() {
    let mut empty = computer();
    empty.apps = Some(Vec::new());
    let own = &mut empty.own[1];
    (own.id, own.name, own.from) = ("board".into(), "Noticeboard".into(), From::Offered);
    let mut ui = shown_so(&empty, WIDE, false);
    keep(&ui, "apps-none");
    assert!(says(&mut ui, "No apps yet") && says(&mut ui, "Runs on the boxes of your mesh"));
    assert!(!says(&mut ui, "Open Noticeboard") && !says(&mut ui, "Remove Noticeboard"));
    press(&mut ui, "Add Noticeboard");
    assert_eq!(wishes(&mut ui), [Wish::AddOffered("board".into())]);
    empty.key = Key::Unknown;
    news(&mut ui, &empty);
    assert!(says(&mut ui, "Add them where your mesh was started"));

    let mut state = computer();
    let comes = Comes {
        name: "noticeboard".into(),
        instead: Instead::OfMesh,
    };
    news(&mut ui, &state);
    assert!(!says(&mut ui, "No apps yet"));
    state.comes = Some(comes);
    news(&mut ui, &state);
    keep(&ui, "app-replaced");
    assert!(!says(&mut ui, "Add as another"));
    press(&mut ui, "Replace");
    assert_eq!(wishes(&mut ui), [Wish::Adds(Adds::Instead)]);

    state = computer();
    news(&mut ui, &state);
    press(&mut ui, "Noticeboard. On 3 boxes");
    keep(&ui, "app-to-remove");
    press(&mut ui, "Remove Noticeboard");
    keep(&ui, "app-removed");
    press(&mut ui, "Back");
    press(&mut ui, "Remove Noticeboard");
    press(&mut ui, "Remove");
    assert_eq!(wishes(&mut ui), [Wish::RemoveApp("noticeboard".into())]);
    // With the app its page is gone.
    state.apps.as_mut().expect("apps").remove(0);
    news(&mut ui, &state);
    assert!(says(&mut ui, "In your mesh"));
    press(&mut ui, "Pages. On 2 boxes");
    state.key = Key::Unknown;
    news(&mut ui, &state);
    assert!(!says(&mut ui, "Remove Pages"));
}
