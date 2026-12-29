//! The program driven from outside, with no window: the game's round by steps, twice the same, and a view with every
//! fault by a program that runs beside this one.

#[allow(dead_code)]
mod rounds;

use rounds::{Round, root, rounds, staged};
use serde_json::Value;
use std::io::Write as _;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// A directory of this test's own, which stands for the person's.
fn own(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn program(own: &Path) -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_bramble-window"));
    program.env("LOCALAPPDATA", own).env("XDG_STATE_HOME", own);
    program
}

fn answers(output: &Output) -> Vec<Value> {
    let text = String::from_utf8_lossy(&output.stdout);
    let read = |line| serde_json::from_str(line).unwrap_or_else(|_| panic!("no JSON: {line}"));
    text.lines().map(read).collect()
}

/// A round as steps, with a picture of its middle and one of its end.
fn steps(round: &Round, view: &str, pictures: &str) -> String {
    let mut steps = format!("open {view}\n");
    let mut at = 0;
    let mut until = |steps: &mut String, frame: u64| {
        if frame > at {
            *steps += &format!("wait {} frames\n", frame - at);
            at = frame;
        }
    };
    let (half, mut pictured) = (round.frames / 2, false);
    for (frame, step) in round.steps() {
        if frame > half && !pictured {
            until(&mut steps, half + 1);
            steps += &format!("picture {pictures}-middle.png\n");
            pictured = true;
        }
        until(&mut steps, frame);
        steps += &format!("{step}\n");
    }
    until(&mut steps, round.frames + 1);
    steps + &format!("picture {pictures}-end.png\n")
}

#[test]
fn a_round_is_played_by_steps_and_again_the_same() {
    let own = own("round");
    let view = own.join("thicket.wasm");
    std::fs::write(&view, staged("views/thicket.wasm")).unwrap();
    let (seed, rounds) = rounds();
    let pictures = root().join("target/pictures/window");
    for round in rounds.iter().filter(|round| round.by != "long") {
        let play = |name: &str| {
            let pictures = pictures.join(format!("remote-{}{name}", round.by));
            let file = own.join("steps");
            let steps = steps(
                round,
                &view.display().to_string(),
                &pictures.display().to_string(),
            );
            std::fs::write(&file, steps).unwrap();
            let (width, height) = round.size;
            let output = program(&own)
                .args(["play", "--stepped", "--seed", &seed.to_string()])
                .args(["--size", &format!("{width}x{height}")])
                .arg(&file)
                .output()
                .unwrap();
            let said = answers(&output);
            assert!(output.status.success(), "{:?}", said.last());
            assert_eq!(said.last().unwrap()["says"], round.words, "{}", round.by);
            ["middle", "end"]
                .map(|part| std::fs::read(format!("{}-{part}.png", pictures.display())).unwrap())
        };
        assert!(play("") == play("-again"), "{}: other pictures", round.by);
    }
}

/// A program that runs beside this, ended whatever comes of the test.
struct Beside(Child);

impl Drop for Beside {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_program_that_runs_is_driven_by_whoever_has_its_file() {
    let own = own("beside");
    let probe = own.join("probe.wasm");
    std::fs::write(&probe, staged("test/bramble-screen-probe.wasm")).unwrap();
    let run = || {
        let mut run = program(&own);
        run.args(["--unseen", "--size", "160x120", "--name", "test"]);
        run.stdout(Stdio::null());
        run
    };
    let mut beside = Beside(run().spawn().unwrap());
    let file = own.join("bramble-window/test.control");
    let since = Instant::now();
    while !file.exists() {
        assert!(
            since.elapsed() < Duration::from_secs(20),
            "it does not come"
        );
        sleep(Duration::from_millis(20));
    }
    let asks = |step: &str| {
        let mut asks = program(&own);
        let output = asks.args(["do", "--name", "test"]).arg(step).output();
        let output = output.unwrap();
        let answer = answers(&output).pop().expect("an answer");
        assert_eq!(output.status.success(), answer["ok"] == true, "{answer}");
        answer
    };
    let does = |step: &str| {
        let answer = asks(step);
        assert_eq!(answer["ok"], true, "{answer}");
        answer
    };
    assert!(
        asks("tap 1 1")["error"]
            .as_str()
            .unwrap()
            .contains("no view")
    );
    let opened = does(&format!("open {}", probe.display()));
    assert_eq!(
        (&opened["frames"], &opened["is"]),
        (&1.into(), &"on".into())
    );

    // What is done there reaches the view, and what it says comes back.
    does("key down KeyA");
    does("key up KeyA");
    assert!(does("lines")["lines"].to_string().contains("KeyA"));
    let tapped = does("tap 20 30");
    assert!(tapped["says"].as_str().unwrap().contains("Up"), "{tapped}");
    does("key KeyT");
    assert_eq!(does("type t\u{e9} ")["writes"], "one t\u{e9} ");
    does("key Backspace");
    does("key Shift Home");
    does("key Control KeyX");
    does("key Control KeyV");
    assert_eq!(does("key Control KeyV")["writes"], "one t\u{e9}one t\u{e9}");
    // Escape leaves the text before all else.
    assert_eq!(does("key Escape")["writes"], Value::Null);
    does("key KeyS");
    does("wait 300ms");
    let wav = own.join("heard.wav");
    let heard = does(&format!("sound {}", wav.display()));
    assert!(heard["sounded_ms"].as_u64().unwrap() >= 90);
    let wav = std::fs::read(wav).unwrap();
    let samples = wav[44..].as_chunks::<2>().0;
    let loudest = samples
        .iter()
        .map(|one| i16::from_le_bytes(*one).unsigned_abs());
    let loudest = f64::from(loudest.max().unwrap()) / 32767.0;
    assert!((loudest - heard["loudest"].as_f64().unwrap()).abs() < 0.001);
    let pace = does("pace");
    assert!(pace["pictures"].as_u64() <= pace["frames"].as_u64() && pace["pictures"] != 0);
    assert!(pace["total_ms"]["most"].as_f64() >= pace["own_ms"]["most"].as_f64());

    assert_eq!(
        does("size 300 200 1.5")["size"],
        serde_json::json!([300, 200, 1.5])
    );
    let picture = own.join("a directory/of 300.png");
    does(&format!("picture {}", picture.display()));
    let png = std::fs::read(picture).unwrap();
    assert_eq!(png[16..24], [0, 0, 1, 44, 0, 0, 0, 200]);
    does("wait still");
    assert_eq!(does("hide")["hidden"], true);
    does("show");

    // One that hangs is told of, and a held Escape leads out of it.
    assert_eq!(does("key down KeyH")["busy"], true);
    let error = asks("picture nowhere.png")["error"].to_string();
    assert!(error.contains("no sign of life"), "{error}");
    does("key Escape 900ms");
    does("wait 1.2s");
    assert_eq!(does("lines")["is"], "closed");
    // Its place is the next one's, and one that goes wrong says how.
    does(&format!("open {}", probe.display()));
    does("key down KeyX");
    let after = asks("tap 1 1");
    assert_eq!(after["is"], "stopped", "{after}");
    assert!(
        after["why"].as_str().unwrap().contains("unreachable"),
        "{after}"
    );
    let no_view = asks(&format!("open {}", file.display()));
    assert!(
        no_view["error"].as_str().unwrap().contains("no app"),
        "{no_view}"
    );

    // Nobody else, and no other of that name.
    let said = std::fs::read_to_string(&file).unwrap();
    let mut other = TcpStream::connect(said.lines().nth(1).unwrap()).unwrap();
    other.write_all(b"0123\nquit\n").unwrap();
    assert_eq!(
        std::io::read_to_string(&other).unwrap_or_default(),
        "refused\n"
    );
    assert_eq!(run().output().unwrap().status.code(), Some(2));

    does("quit");
    let since = Instant::now();
    while beside.0.try_wait().unwrap().is_none() {
        assert!(since.elapsed() < Duration::from_secs(5), "it does not end");
        sleep(Duration::from_millis(10));
    }
    assert!(beside.0.wait().unwrap().success());
    assert!(!file.exists(), "its file is there still");
}
