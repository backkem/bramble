//! The program by its remote control, with no window: what is on its screen is pressed by its name, and an app of this
//! computer's own is opened within the window, in a window of its own and on the whole screen. The pictures are written
//! to `target/pictures/desktop`, for the eye.
//!
//! The app is Thicket as the page has it, after `cargo run -p xtask -- web` in the tree's root.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.join("../..").canonicalize().expect("the tree's root")
}

/// Does these steps in a made-up mesh, all of which must go well, and says what each answered.
fn play(name: &str, options: &[&str], steps: &str) -> Vec<Value> {
    does(name, options, &["--made-up".into()], steps)
}

/// The same in one that is told of its box.
fn does(name: &str, options: &[&str], own_box: &[PathBuf], steps: &str) -> Vec<Value> {
    let own = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&own).expect("a directory");
    let file = own.join("steps");
    std::fs::write(&file, steps).expect("the steps");
    let game = root().join("web/inputs/views/thicket.wasm");
    assert!(game.exists(), "the page's inputs are not staged");
    let output = Command::new(env!("CARGO_BIN_EXE_bramble-desktop"))
        .env("LOCALAPPDATA", &own)
        .env("XDG_STATE_HOME", &own)
        .arg("play")
        .args(options)
        .args([&file, &game])
        .args(own_box)
        .output()
        .expect("the program");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let wrong = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{text}\n{wrong}");
    let read = |line| serde_json::from_str(line).expect("an answer");
    text.lines().map(read).collect()
}

fn picture(name: &str) -> String {
    let path = root().join("target/pictures/desktop");
    format!("picture {}\n", path.join(name).display())
}

/// What `tree` says there is.
fn names(answer: &Value) -> Vec<&str> {
    let tree = answer["tree"].as_array().expect("a tree");
    tree.iter()
        .filter_map(|part| part["name"].as_str())
        .collect()
}

#[test]
fn every_place_is_gone_to_by_its_name() {
    for (width, size) in [
        ("wide", "1280x860"),
        ("mid", "820x860"),
        ("slim", "420x860"),
    ] {
        for dark in [false, true] {
            let day = if dark { "-night" } else { "" };
            let see = |name: &str| {
                format!(
                    "wait still\n{}",
                    picture(&format!("{name}-{width}{day}.png"))
                )
            };
            let steps = [
                see("apps"),
                "press Add an app\n".into(),
                see("add"),
                // In a narrow window a sheet slides away, and there is nothing else to press until it has.
                "press Back\nwait still\npress Mesh\n".into(),
                see("mesh"),
                "press Add a device\n".into(),
                see("device"),
                "press Copy the code\npress Back\nwait still\npress Settings\npress Keep running\ntree\n"
                    .into(),
                see("settings"),
            ];
            let mut options = vec!["--size", size];
            options.extend(dark.then_some("--dark"));
            let answers = play(&format!("{width}{day}"), &options, &steps.concat());
            let tree = answers.iter().find(|answer| answer["step"] == "tree");
            let tree = tree.expect("the tree");
            // They are listed beside the rest, or a row leads to them.
            let says = |name: &&str| name.starts_with("What the box says");
            assert!(names(tree).iter().any(says), "{tree}");
            let parts = tree["tree"].as_array().expect("a tree");
            let keeps = |part: &&Value| {
                let name = part["name"].as_str();
                name.is_some_and(|name| name.starts_with("Keep running"))
            };
            assert_eq!(parts.iter().find(keeps).expect("the switch")["on"], false);
        }
    }
}

#[test]
fn an_app_is_within_the_window_beside_it_and_on_the_whole_screen() {
    let steps = [
        "press Open Thicket\nwait open\nwait still\n",
        &picture("within.png"),
        // A key is the app's, and Escape leads nowhere: it is no step back of it, and it is not on the whole screen.
        "key ArrowUp\nkey Escape\nwait 200ms\nwait 1 frames\n",
        "press Own window\nwindow own\nwait 200ms\n",
        &picture("own-window.png"),
        "key ArrowLeft\nwindow main\n",
        &picture("beside-it.png"),
        // One goes on in the first window, and finds it again.
        "press Mesh\ntree\npress Apps\npress Open Thicket\npress Bring it back\nwait 200ms\n",
        "press Whole screen\nwait 200ms\n",
        &picture("whole-and-said.png"),
        "wait 3s\n",
        &picture("whole.png"),
        "key Escape\nwait 200ms\n",
        &picture("within-again.png"),
        "key Escape 1s\nwait 200ms\ntree\n",
        "size 420 860\npress Open Thicket\nwait open\nwait still\n",
        &picture("within-slim.png"),
        "press Leave\nwait 200ms\n",
    ];
    let answers = play("thicket", &["--size", "1280x860"], &steps.concat());
    let after = |step: &str| {
        let all = answers.iter().filter(|answer| answer["step"] == step);
        all.collect::<Vec<_>>()
    };
    assert_eq!(after("press Whole screen")[0]["whole"], true);
    assert_eq!(
        after("window own")[0]["size"],
        serde_json::json!([900, 600, 1.0])
    );
    assert!(after("press Bring it back")[0]["own_window"].is_null());
    let trees = after("tree");
    assert!(names(trees[0]).contains(&"Boxes"));
    // Escape that is held leads out of the app.
    assert!(names(trees[1]).contains(&"Open Thicket"));
    assert_eq!(answers.last().expect("an answer")["is"], "closed");
    assert_eq!(answers.last().expect("an answer")["at"], "the apps");
}

/// Two versions of a view that counts how often `KeyK` was pressed and keeps that: the second is the same with a few bytes more that nothing reads.
fn versions(dir: &Path) -> [PathBuf; 2] {
    let first =
        std::fs::read(root().join("web/inputs/test/bramble-screen-probe.wasm")).expect("the view");
    // A custom section of a component: its number, how long it is, how long its name is, and that.
    let second = [&first[..], &[0, 6, 5], b"again"].concat();
    [("one", first), ("two", second)].map(|(version, bytes)| {
        let file = dir.join(version).join("clover.wasm");
        std::fs::create_dir_all(dir.join(version)).expect("a directory");
        std::fs::write(&file, bytes).expect("a version");
        file
    })
}

/// Whether the switch whose name begins so is on.
fn on(tree: &Value, name: &str) -> bool {
    let parts = tree["tree"].as_array().expect("a tree").iter();
    let mut parts = parts.filter_map(|part| Some((part["name"].as_str()?, part["on"].as_bool()?)));
    let part = parts.find(|(is, _)| is.starts_with(name));
    part.expect("a switch").1
}

fn trees(answers: &[Value]) -> Vec<Vec<&str>> {
    let trees = answers.iter().filter(|answer| answer["step"] == "tree");
    trees.map(names).collect()
}

#[test]
fn an_app_is_added_replaced_and_removed() {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("own-apps");
    let _ = std::fs::remove_dir_all(&home);
    let [one, two] = versions(&home.join("from"));
    let (one, two) = (one.display(), two.display());
    let of_home = ["--made-up".into(), "--home".into(), home.clone()];
    let size = &["--size", "1280x860"];
    let keeps = home.join("keeps/added-1.keeps");
    let apps = home.join("made-up");
    let files = |ends: &str| {
        let all = std::fs::read_dir(&apps).expect("the apps");
        let all = all.map(|file| file.expect("a file").path());
        let all = all.filter(|file| file.to_string_lossy().ends_with(ends));
        all.collect::<Vec<_>>()
    };

    // By the dialog, by a drop, by the dialog again: the same file is one app.
    let steps = [
        format!("press Open Lanterns\ntree\npress Add an app\npress Choose a file\npick {one}\nwait for Open clover\n"),
        format!("press Add an app\ndrop {one}\nwait for clover is here already\n"),
        "press Open clover\nwait open\nkey down KeyK\nwait says kept: Ok(1)\nkey up KeyK\npress Back to Apps\nwait still\n".into(),
        picture("added.png"),
    ];
    let answers = does("file", size, &of_home, &steps.concat());
    assert!(trees(&answers)[0].contains(&"Its file is not here."));
    let mark = std::fs::read_to_string(&files(".app")[0]).expect("its place");
    let mark = mark.lines().nth(1).expect("its mark").to_owned();
    assert!(keeps.exists(), "by its place");

    // At the next start it is there. A later version has its place, unless the owner says it is another.
    let steps = [
        format!("wait for Open clover\ndrop {two}\nwait for Replace clover?\nwait still\n"),
        picture("replace.png"),
        format!("press Back\ntree\ndrop {two}\npress Add as another\nwait 200ms\ntree\n"),
        "press Remove clover\nwait still\n".into(),
        picture("remove.png"),
        "press Back\n".into(),
    ];
    let answers = does("file", size, &of_home, &steps.concat());
    let trees_ = trees(&answers);
    let count = |tree: &[&str]| tree.iter().filter(|name| **name == "Open clover").count();
    assert_eq!((count(&trees_[0]), count(&trees_[1])), (1, 2));
    assert_eq!((files(".app").len(), files(".wasm").len()), (2, 2));

    std::fs::remove_file(apps.join("added-2.app")).expect("the other taken away by hand");
    let steps = format!(
        "drop {two}\npress Replace\nwait 200ms\npress Open clover\nwait open\nkey down KeyK\nwait says kept: Ok(2)\nkey up KeyK\npress Back to Apps\n"
    );
    does("file", size, &of_home, &steps);
    let place = std::fs::read_to_string(apps.join("added-1.app")).expect("its place");
    assert_eq!(place.lines().nth(1), Some(&*mark), "it keeps its mark");
    assert_ne!(place.lines().next(), Some(&*mark), "it is another file");
    assert!(keeps.exists(), "and what it keeps");
    assert_eq!((files(".app").len(), files(".wasm").len()), (1, 1));

    let steps = format!(
        "press Remove clover\npress Remove\nwait 200ms\ntree\ndrop {one}\npress Open clover\nwait open\nkey down KeyK\nwait says kept: Ok(1)\nkey up KeyK\n\
         press Mesh\npress Apps\npress Remove clover\npress Remove\nwait 200ms\n"
    );
    let answers = does("file", size, &of_home, &steps);
    assert_eq!(count(&trees(&answers)[0]), 0);
    assert!(!keeps.exists());
    assert!(files("").is_empty());
}

/// One of the same name that lies beside the program is there while none is added, with no way to remove it.
#[test]
fn one_beside_the_program_gives_way_to_one_that_is_added() {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("beside");
    let _ = std::fs::remove_dir_all(&home);
    let [one, two] = versions(&home.join("from"));
    let steps = format!(
        "tree\ndrop {}\nwait 200ms\ntree\npress Remove clover\npress Remove\nwait 200ms\ntree\n",
        two.display()
    );
    let own = ["--made-up".into(), "--home".into(), home, one];
    let answers = does("beside", &[], &own, &steps);
    let has = |tree: &[&str]| ["Open clover", "Remove clover"].map(|name| tree.contains(&name));
    let trees = trees(&answers);
    assert_eq!(has(&trees[0]), [true, false]);
    assert_eq!(has(&trees[1]), [true, true]);
    assert_eq!(has(&trees[2]), [true, false]);
}

/// An option after the step is no part of it.
#[test]
fn an_option_comes_before_the_step() {
    let does = |words: &[&str]| {
        let nowhere = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nowhere");
        let mut does = Command::new(env!("CARGO_BIN_EXE_bramble-desktop"));
        let does = does.arg("do").arg("--home").arg(nowhere).args(words);
        let said = does.output().expect("the program").stderr;
        String::from_utf8_lossy(&said).into_owned()
    };
    let late = does(&["press", "Apps", "--home", "x"]);
    assert!(late.contains("--home stands after the step"), "{late}");
    let runs = does(&["type", "--home"]);
    assert!(runs.contains("no window of the name"), "{runs}");
}

/// The window is closed and the program goes on, or does not.
#[test]
fn it_goes_on_without_its_window() {
    let steps = [
        "press Open Thicket\nwait open\nclose window\nicon\nicon Open Bramble\nwait 200ms\n",
        // A second start has the first do this.
        "close window\nshow\n",
        "press Settings\npress Start with the computer\ntree\npress Keep running\ntree\nclose window\n",
    ];
    let answers = play("away", &["--size", "1280x860"], &steps.concat());
    let of = |step: &str| {
        let all = answers.iter().filter(|answer| answer["step"] == step);
        all.collect::<Vec<_>>()
    };
    let close = of("close window");
    assert_eq!(
        (&close[0]["ends"], &close[0]["hidden"]),
        (&false.into(), &true.into())
    );
    assert_eq!(close[0]["at"], "the apps", "its app went with the window");
    assert_eq!(of("icon")[0]["answer"], "Open Bramble, Quit");
    assert!(of("wait 200ms")[0]["hidden"].is_null());
    assert_eq!(
        (&close[1]["ends"], &of("show")[0]["hidden"]),
        (&false.into(), &Value::Null)
    );
    assert_eq!(close[2]["ends"], true);
    let trees = of("tree");
    assert!(on(trees[0], "Start with the computer"));
    assert!(on(trees[0], "Keep running"));
    assert!(!on(trees[1], "Keep running"));
}

/// Needs `cargo run -p xtask -- build` in the tree's root besides. The box is in a directory of the check's, knows no
/// relay and reaches nothing.
#[test]
fn its_own_box_begins_a_mesh_and_is_there_at_the_next_start() {
    let own = Path::new(env!("CARGO_TARGET_TMPDIR")).join("own-box");
    let _ = std::fs::remove_dir_all(&own);
    let components = std::env::var_os("BRAMBLE_COMPONENTS")
        .map_or_else(|| root().join("target/components"), PathBuf::from);
    let own_box: Vec<PathBuf> = [
        "--home".into(),
        own.clone(),
        "--components".into(),
        components.clone(),
        "--relay".into(),
        "none".into(),
        "--port".into(),
        "0".into(),
    ]
    .into();
    let noticeboard = components.join("node-bramble-app-noticeboard.wasm");
    std::fs::create_dir_all(&own).expect("a directory");
    let copy = own.join("copy.key");
    // An app for the boxes that lies beside the program: it is offered, and not added by itself.
    let board = own.join("Noticeboard.wasm");
    std::fs::copy(&noticeboard, &board).expect("the noticeboard");
    let own_box = [&own_box[..], std::slice::from_ref(&board)].concat();
    let steps = [
        "wait for Start a new mesh\nwait still\n",
        &picture("join.png"),
        "press Start a new mesh\nwait for No apps yet\nwait for Add Noticeboard\nwait 2s\nwait for No apps yet\nwait still\n",
        &picture("no-apps-of-its-box.png"),
        "press Add Noticeboard\nwait for Noticeboard. On this computer\nwait still\n",
        &picture("apps-of-its-box.png"),
        "press Open Noticeboard\nwait 2s\npage\n",
        "press Settings\npress Rename\nkey Control KeyA\ntype Study\nwait still\n",
        &picture("rename.png"),
        "press Save\nwait for Study\npress Save a copy\n",
        &format!(
            "pick {}\nwait for Copied to copy.key\nwait still\n",
            copy.display()
        ),
        &picture("settings-of-its-box.png"),
        "press Keep running\npress Mesh\nwait still\n",
        &picture("mesh-of-its-box.png"),
        "press Add a device\nwait for This mesh has no relay\npress Back\n",
        // Added a second time it asks, and removed it is offered again.
        &format!(
            "press Apps\ndrop {}\nwait for Replace Noticeboard?\npress Replace\nwait 3s\nwait for Open Noticeboard\n",
            board.display()
        ),
        "press Noticeboard. On this computer\npress Remove Noticeboard\npress Remove\n",
        "wait for No apps yet\npress Add Noticeboard\nwait for Open Noticeboard\n",
    ];
    let answers = does(
        "own-box",
        &["--size", "1280x860"],
        &own_box,
        &steps.concat(),
    );
    let page = answers.iter().find(|answer| answer["step"] == "page");
    let page = page
        .and_then(|page| page["answer"].as_str())
        .expect("a page");
    assert!(page.starts_with("http://noticeboard.localhost:"), "{page}");
    let key = std::fs::read_to_string(&copy).expect("the copy");
    assert!(
        !answers
            .iter()
            .any(|answer| answer.to_string().contains(key.trim()))
    );

    // It is there again, in its mesh and by its name; it leaves the mesh, and comes into it by the key.
    let steps = format!(
        "wait for Open Noticeboard\nwait for Open thicket\npress Settings\nwait for Study\npress Start with the computer\ntree\npress Leave this mesh\nwait still\n{}\
         press Leave\nwait still\npress Delete and leave\nwait for Open my key file\n\
         press Open my key file\npick {}\nwait for Add an app\nwait still\n{}",
        picture("leave.png"),
        copy.display(),
        picture("back-by-the-key.png")
    );
    let answers = does("own-box", &["--size", "1280x860"], &own_box, &steps);
    let tree = answers.iter().find(|answer| answer["step"] == "tree");
    let tree = tree.expect("the tree");
    assert!(on(tree, "Keep running"), "as it was left");
}

// What it has for others is not all used here.
#[allow(dead_code)]
mod bench;

/// A workbench is sat at as an app is opened: what is typed, pasted, pointed at and scrolled reaches it; its notice, its links and that it
/// listens are the program's; and it goes on without the window. It is made up, and so are the microphone and the browser. Needs
/// `cargo run -p xtask -- build` in the tree's root.
#[test]
fn a_workbench_is_sat_at() {
    let bench = bench::Bench::new(true);
    bench.writes(b"$ ");
    let many: String = (1..=200).map(|line| format!("line {line}\r\n")).collect();
    bench.when("many", many.as_bytes());
    bench.when("notice", b"\x1b]7770;The home is nearly full\x07$ ");
    bench.when(
        "link",
        b"\x1b[2J\x1b[H\x1b]8;;http://lab.localhost:47/\x07the page\x1b]8;;\x07\r\n$ ",
    );
    bench.when("listen", b"\x1b]7771;1\x07");
    bench.when("deaf", b"\x1b]7771;\x07$ ");
    let own = Path::new(env!("CARGO_TARGET_TMPDIR")).join("workbench");
    let _ = std::fs::remove_dir_all(&own);
    std::fs::create_dir_all(&own).expect("a directory");
    let clip = own.join("clip");
    std::fs::write(&clip, "two\nlines").expect("what is pasted");
    let components = std::env::var_os("BRAMBLE_COMPONENTS")
        .map_or_else(|| root().join("target/components"), PathBuf::from);
    let its = [
        "--made-up".into(),
        "--home".into(),
        own.join("home"),
        "--components".into(),
        components,
        "--workbench".into(),
        own.join("box"),
    ];
    bench.says_in(&own.join("box"));
    let steps = [
        "wait for Open Workbench\nwait still\n",
        &picture("apps-with-workbench.png"),
        "press Settings\npress Keep running\npress Apps\n",
        "press Open Workbench\nwait open\nwait text $\ntype echo one\nwait text $ echo one\n",
        &format!(
            "clipboard from {}\nkey Control KeyV\nwait text lines\nkey Enter\nkey Control KeyC\nwait still\n",
            clip.display()
        ),
        &picture("workbench.png"),
        // What was written long ago is had again by the wheel.
        "type many\nkey Enter\nwait text line 200\nscroll 700 500 -100000\nwait 300ms\nwait text line 1\nscroll 700 500 100000\nwait 300ms\n",
        "type notice\nkey Enter\nwait for The home is nearly full\ntype link\nkey Enter\nwait text the page\ntext\n",
        "WHERE\npage\n",
        // The microphone is open from a press until it is closed, by whoever sits there too.
        "type listen\nkey Enter\nwait for Workbench hears you\nwait for Stop listening\nwait still\n",
        &picture("workbench-hears.png"),
        "press Stop listening\nwait 300ms\ntree\n",
        // A window of its own, and the whole screen, where Escape is the program's.
        "press Own window\nwindow own\nwait text the page\nclick 400 300\ntype apart\nwait text apart\nwait still\n",
        &picture("workbench-apart.png"),
        "window main\npress Bring it back\nwait 200ms\npress Whole screen\nwait 200ms\nkey Escape\ntype whole\nwait text whole\nwait 4s\n",
        &picture("workbench-whole.png"),
        // The window goes; the workbench does not, and one sits down there again.
        "close window\nshow\nwait for Open Workbench\npress Open Workbench\nwait open\nwait text whole\n",
        "size 420 860\nwait still\n",
        &picture("workbench-slim.png"),
        "press Leave\n",
    ];
    let steps = steps.concat().replace("WHERE", "click 130 83");
    let answers = does("workbench", &["--size", "1280x860"], &its, &steps);
    let after = |step: &str| {
        let is = |answer: &&Value| answer["step"] == step;
        answers.iter().find(is).expect(step)
    };
    let given = bench.given();
    let typed = String::from_utf8_lossy(&given.typed);
    assert!(
        typed.starts_with("echo onetwo\rlines\r\x03many\r"),
        "{typed:?}"
    );
    assert!(typed.contains("apart\x1bwhole"), "{typed:?}");
    assert!(given.origins.is_empty(), "{given:?}");
    assert_eq!(after("page")["answer"], "http://lab.localhost:47/");
    assert_eq!(after("text")["links"][0], "http://lab.localhost:47/");
    assert_eq!(after("wait for Stop listening")["microphone"], true);
    let tree = after("tree");
    assert!(tree["microphone"].is_null(), "{tree}");
    assert!(!names(tree).contains(&"Stop listening"));
    assert_eq!(
        given.sounds.first().map(|first| (first.0, first.1.len())),
        Some((1, 0))
    );
    assert!(
        given.sounds.iter().any(|(_, sound)| !sound.is_empty()),
        "nothing was heard"
    );
    assert_eq!(given.over, [1]);
    assert_eq!(after("key Escape")["whole"], true);
    assert_eq!(after("close window")["ends"], false);
    assert_eq!(given.joins, 2);
}

#[path = "../../node/tests/shell/mod.rs"]
mod shell;

/// A development environment is let fall on the window as an app is: its owner is asked, the workbench reaches it, and its page
/// says how it is; it is replaced and removed there. Without a workbench it is refused in words.
#[test]
fn a_workbench_is_given_an_environment() {
    let own = Path::new(env!("CARGO_TARGET_TMPDIR")).join("environments");
    let _ = std::fs::remove_dir_all(&own);
    std::fs::create_dir_all(own.join("from")).expect("a directory");
    let components = std::env::var_os("BRAMBLE_COMPONENTS")
        .map_or_else(|| root().join("target/components"), PathBuf::from);
    let bench = shell::file(&components, &own.join("from"), 7);
    let [first, second] =
        [1, 2].map(|version| shell::devenv(&components, &own.join("from"), version));
    let home = own.join("home");
    let its = [
        "--home".into(),
        home.clone(),
        "--components".into(),
        components,
    ];
    let its = [
        &its[..],
        &["--relay", "none", "--port", "0"].map(PathBuf::from),
    ]
    .concat();
    let asks = |version| {
        format!(
            "wait for Open lines\npress Open lines\nwait open\nwait text $\n\
             type until curl -sS -m 9 http://lab:8080/; do sleep 1; done\nkey Enter\nwait text lab {version} here\n\
             press Back to Apps\n"
        )
    };
    let steps = [
        "wait for Start a new mesh\npress Start a new mesh\nwait for No apps yet\n",
        &format!("drop {}\nwait 300ms\ntree\n", first.display()),
        &format!("drop {}\nwait for Open lines\n", bench.display()),
        &format!(
            "drop {}\nwait for Add Lab to the workbench?\nwait still\n",
            first.display()
        ),
        &picture("environment-asks.png"),
        "press Back\nwait 200ms\npress lines. Workbench, 7\nwait for Add a development environment\n",
        &format!(
            "drop {}\nwait for Add Lab to the workbench?\npress Add\nwait for Version 1\nwait still\n",
            first.display()
        ),
        &picture("environments.png"),
        "press Back to Apps\n",
        &asks(1),
        "press lines. Workbench, 7\n",
        &format!(
            "drop {}\nwait for Replace Lab?\npress Replace\nwait for Version 2\npress Back to Apps\n",
            second.display()
        ),
        &asks(2),
        "press lines. Workbench, 7\npress Remove Lab\nwait for Remove Lab?\npress Remove\nwait 300ms\nwait for Open lines\ntree\n",
    ];
    let answers = does(
        "environments",
        &["--size", "1280x860"],
        &its,
        &steps.concat(),
    );
    let trees = trees(&answers);
    let why = trees[0]
        .iter()
        .find(|name| name.contains("for a workbench"));
    assert!(why.is_some(), "{:?}", trees[0]);
    assert!(!trees[1].contains(&"Remove Lab"), "{:?}", trees[1]);
    let left = std::fs::read_dir(home.join("box/devenvs")).expect("their folder");
    assert_eq!(left.count(), 0);
}

/// The whole way with a real environment: let fall on the window, a project of its kind checked, tested, built and put on this
/// box by what is typed at a workbench, and the app opened from its card. By hand, with these two files said:
/// `ENVIRONMENT`, of JavaScript by `xtask javascript`, and `COMMANDS`, the workbench's, by `xtask program`.
#[test]
#[ignore = "needs an environment and the workbench's commands: see the README"]
fn a_project_becomes_an_app() {
    let said = |name| PathBuf::from(std::env::var_os(name).expect(name));
    let (environment, commands) = (said("ENVIRONMENT"), said("COMMANDS"));
    let own = Path::new(env!("CARGO_TARGET_TMPDIR")).join("project");
    let _ = std::fs::remove_dir_all(&own);
    std::fs::create_dir_all(own.join("from")).expect("a directory");
    let components = std::env::var_os("BRAMBLE_COMPONENTS")
        .map_or_else(|| root().join("target/components"), PathBuf::from);
    let project = root().join("devenvs/javascript/notes");
    let read = |name: &str| std::fs::read(project.join(name)).expect(name);
    let mut more = vec![(
        "bin/bramble-bench",
        true,
        std::fs::read(commands).expect("the commands"),
    )];
    let names = [
        ("notes/app.json", "app.json"),
        ("notes/notes.test.js", "notes.test.js"),
        ("notes/server.js", "server.js"),
        ("notes/public/index.html", "public/index.html"),
    ];
    more.extend(names.map(|(to, from)| (to, false, read(from))));
    let bench = shell::with(&components, &own.join("from"), 7, &more);
    let its = [
        "--home".into(),
        own.join("home"),
        "--components".into(),
        components,
    ];
    let its = [
        &its[..],
        &["--relay", "none", "--port", "0"].map(PathBuf::from),
    ]
    .concat();
    let types = |line: &str, says: &str| format!("type {line}\nkey Enter\nwait text {says}\n");
    let steps = [
        "wait for Start a new mesh\npress Start a new mesh\nwait for No apps yet\n",
        &format!("drop {}\nwait for Open lines\n", bench.display()),
        "press lines. Workbench, 7\nwait for Add a development environment\n",
        &format!("drop {}\nwait for Back\npress Add\n", environment.display()),
        "wait for Version 1\nwait still\n",
        &picture("a-real-environment.png"),
        "press Open lines\nwait open\nwait text $\n",
        &types(
            "toybox mkdir -p /tmp/bin /tmp/home /tmp/notes; cd /tmp/notes; toybox cp -r /notes/* .; echo la\"\"id",
            "laid",
        ),
        &types(
            "for a in tar base64 sha256sum mkdir ln; do toybox ln -sf /bin/toybox /tmp/bin/$a; done; echo too\"\"ls",
            "tools",
        ),
        &types(
            "for a in dev deploy apps; do toybox ln -sf /bin/bramble-bench /tmp/bin/$a; done; echo com\"\"mands",
            "commands",
        ),
        &types(
            "export HOME=/tmp/home PATH=/tmp/bin:/bin; dev which",
            "javascript notes",
        ),
        &types("clear; dev check && echo che\"\"cked", "checked"),
        &types("clear; dev test && echo tes\"\"ted", "tested"),
        &types("clear; dev build && echo bui\"\"lt", "built"),
        &types("clear; deploy && echo depl\"\"oyed", "deployed"),
        "wait still\n",
        &picture("deployed.png"),
        "press Back to Apps\npress Back to Apps\nwait for Open Lab notes\ntree\n",
        "press Open Lab notes\nwait 500ms\npage\n",
    ];
    let answers = does("project", &["--size", "1280x860"], &its, &steps.concat());
    for answer in &answers {
        println!("{} ms: {}", answer["ms"], answer["step"]);
    }
    let page = answers.last().expect("its page");
    println!("{page}");
}

/// An app of the mesh that draws is opened as one of its own is: fetched when it is opened, its next version with what the
/// first kept, one that lies refused in words; its page by what there is behind its card; and all of it gone with the app.
/// By hand, with a component that is the page of an app that draws, said by `PAGE`.
#[test]
#[ignore = "needs the page around a view: see the README"]
fn an_app_of_the_mesh_that_draws_is_opened_here() {
    let own = Path::new(env!("CARGO_TARGET_TMPDIR")).join("of-mesh");
    let _ = std::fs::remove_dir_all(&own);
    let page = std::fs::read(std::env::var_os("PAGE").expect("PAGE")).expect("the page");
    let page = bramble_folder::fill(&page, "site", b"\n").expect("a place for its files");
    let around = |version: &str, view: &[u8]| {
        let file = own.join("from").join(version).join("clover.wasm");
        std::fs::create_dir_all(file.parent().expect("its folder")).expect("a directory");
        let app = bramble_folder::fill(&page, "view", view).expect("a place for the view");
        std::fs::write(&file, app).expect("the app");
        file.display().to_string()
    };
    let [one, two] = versions(&own.join("views")).map(|file| std::fs::read(file).expect("a view"));
    let (first, second) = (around("one", &one), around("two", &two));
    let not = around("not", &page);
    let home = own.join("home");
    let components = std::env::var_os("BRAMBLE_COMPONENTS")
        .map_or_else(|| root().join("target/components"), PathBuf::from);
    let pages = own.join("from/pages/clover.wasm");
    std::fs::create_dir_all(pages.parent().expect("its folder")).expect("a directory");
    let noticeboard = components.join("node-bramble-app-noticeboard.wasm");
    std::fs::copy(noticeboard, &pages).expect("the noticeboard");
    let pages = pages.display().to_string();
    let its = [
        "--home".into(),
        home.clone(),
        "--components".into(),
        components,
    ];
    let its = [
        &its[..],
        &["--relay", "none", "--port", "0"].map(PathBuf::from),
    ]
    .concat();
    let size = &["--size", "1280x860"];
    let sits = |kept: u32| {
        format!(
            "press Open Clover\nwait for Whole screen\nwait open\nkey down KeyK\nwait says kept: Ok({kept})\nkey up KeyK\npress Back to Apps\nwait still\n"
        )
    };
    let replaces =
        |file: &str| format!("drop {file}\nwait for Replace Clover?\npress Replace\nwait 8s\n");
    let there = || {
        let files = |of: &str| {
            std::fs::read_dir(home.join(of))
                .into_iter()
                .flatten()
                .count()
        };
        (files("box/views"), files("keeps"))
    };
    let steps = [
        "wait for Start a new mesh\npress Start a new mesh\nwait for No apps yet\n",
        &format!("drop {first}\nwait for Open Clover\nwait 1s\ntree\nwait still\n"),
        &picture("of-mesh.png"),
        &sits(1),
        &replaces(&second),
        &sits(2),
        &replaces(&not),
        "press Open Clover\nwait for no app that draws\nwait still\n",
        &picture("of-mesh-refused.png"),
        "press Clover. On this computer\nwait still\n",
        &picture("of-mesh-behind.png"),
        "press Open Clover in your browser\nwait 1s\npage\npress Back to Apps\n",
        &replaces(&second),
        &sits(3),
        // It is pages for a while, which it says itself; what the view kept is there when it draws again.
        &replaces(&pages),
        "press Open Clover\nwait for Open Clover in your browser\nwait 1s\ntree\npage\n",
        &replaces(&second),
        &sits(4),
    ];
    let answers = does("of-mesh", size, &its, &steps.concat());
    for answer in &answers {
        println!("{} ms: {}", answer["ms"], answer["step"]);
    }
    assert!(!trees(&answers)[0].contains(&"Open Clover in your browser"));
    let page = answers.iter().find(|answer| answer["step"] == "page");
    let page = page.expect("a page")["answer"].as_str().expect("a page");
    assert!(page.starts_with("http://clover.localhost:"), "{page}");
    assert_eq!(
        answers
            .iter()
            .filter(|answer| answer["step"] == "page")
            .count(),
        2
    );
    assert_eq!(there(), (1, 1), "one version of it, and what it keeps");

    // It is known at the next start; removed, nothing of it is left. Nor when the mesh is left.
    let removes = "press Clover. On this computer\npress Remove Clover\npress Remove\nwait for No apps yet\nwait 1s\n";
    does(
        "of-mesh",
        size,
        &its,
        &[
            &*sits(5).replacen("press", "wait for Open Clover\npress", 1),
            removes,
        ]
        .concat(),
    );
    assert_eq!(there(), (0, 0));
    let leaves = "press Settings\npress Leave this mesh\npress Leave\npress Delete and leave\nwait for Start a new mesh\nwait 1s\n";
    let steps = format!(
        "wait for No apps yet\ndrop {first}\nwait for Open Clover\n{}{leaves}",
        sits(1)
    );
    does("of-mesh", size, &its, &steps);
    assert_eq!(there(), (0, 0));
}

/// The box runs a workbench that was let fall on the window: a shell. Another version takes its place, what was worked on
/// stays, and what runs there goes on while there is no window. Needs `cargo run -p xtask -- build` with the terminal's image.
#[test]
fn a_box_has_a_workbench_that_goes_on_without_the_window() {
    let own = Path::new(env!("CARGO_TARGET_TMPDIR")).join("own-workbench");
    let _ = std::fs::remove_dir_all(&own);
    std::fs::create_dir_all(own.join("from")).expect("a directory");
    let components = std::env::var_os("BRAMBLE_COMPONENTS")
        .map_or_else(|| root().join("target/components"), PathBuf::from);
    let [first, second] =
        [7, 8].map(|version| shell::file(&components, &own.join("from"), version));
    let home = own.join("home");
    let its = [
        "--home".into(),
        home.clone(),
        "--components".into(),
        components,
    ];
    let its = [
        &its[..],
        &["--relay", "none", "--port", "0"].map(PathBuf::from),
    ]
    .concat();
    let size = &["--size", "1280x860"];
    let files = || {
        let files = std::fs::read_dir(home.join("workbench")).expect("its files");
        let mut files: Vec<_> = files
            .map(|file| {
                file.expect("a file")
                    .file_name()
                    .into_string()
                    .expect("a name")
            })
            .collect();
        files.sort();
        files
    };
    let steps = [
        "wait for Start a new mesh\npress Start a new mesh\nwait for No apps yet\n",
        &format!(
            "drop {}\nwait for Open lines\nwait still\n",
            first.display()
        ),
        &picture("apps-with-its-workbench.png"),
        "press Open lines\nwait open\nwait text $\n",
        "type mkdir -p /var/me; echo ke\"\"pt > /var/me/note; echo do\"\"ne\nkey Enter\nwait text done\n",
        "type n=0; while sleep 1; do n=$((n+1)); echo so far $n; done\nkey Enter\nwait text so far 2\nwait still\n",
        &picture("its-workbench.png"),
        "close window\nwait 8s\nshow\nwait for Open lines\npress Open lines\nwait open\nwait text so far 9\nkey Control KeyC\n",
        "wait 5s\npress Back to Apps\n",
        &format!(
            "drop {}\nwait for Replace the workbench?\nwait still\n",
            second.display()
        ),
        &picture("replace-workbench.png"),
        "press Replace\nwait for Workbench, 8\npress Open lines\nwait open\nwait text $\ntype cat /var/me/note\nkey Enter\nwait text kept\nwait 5s\npress Back to Apps\n",
    ];
    let answers = does("own-workbench", size, &its, &steps.concat());
    let close = answers
        .iter()
        .find(|answer| answer["step"] == "close window");
    let close = close.expect("the window closed");
    assert_eq!(
        (&close["ends"], &close["hidden"]),
        (&false.into(), &true.into())
    );
    assert_eq!(files(), ["2.wasm", "is"], "one of them is kept");

    // At the next start it is there, by what is kept here. Taken away, what was worked on is found by the next one; and goes
    // when its owner says so of just that.
    std::fs::remove_file(first).expect("where it came from");
    let read = "wait for Open lines\npress Open lines\nwait open\nwait text $\ntype cat /var/me/note\nkey Enter\nwait text kept\n\
        press Back to Apps\npress Remove lines\n";
    let steps = [
        read,
        "press Remove\nwait 1s\nwait for No apps yet\ntree\n",
        &format!("drop {}\n", second.display()),
        read,
        "press Remove\nwait for Delete your work\nwait still\n",
        &picture("work-left.png"),
        "press Delete your work\nwait still\n",
        &picture("delete-work.png"),
        "press Delete\nwait 200ms\ntree\n",
        &format!("drop {}\n", second.display()),
        "wait for Open lines\npress Open lines\nwait open\nwait text $\ntype cat /var/me/note\nkey Enter\nwait text No such file\n",
        "press Back to Apps\npress Remove lines\npress Remove, and delete all that is in it\nwait 1s\nwait for No apps yet\nwait 5s\ntree\n",
    ];
    let answers = does("own-workbench", size, &its, &steps.concat());
    let left = [true, false, false];
    for (tree, left) in trees(&answers).iter().zip(left) {
        assert!(!tree.contains(&"Open lines"), "{tree:?}");
        assert_eq!(tree.contains(&"Delete your work"), left, "{tree:?}");
    }
    assert_eq!(files(), Vec::<String>::new());
    let work = home.join("box").join(bramble_native_host::WORK);
    assert!(!work.exists());
}
