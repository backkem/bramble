//! Two of the program beside each other, with no window, each with a box of its own, on the loopback address alone and at
//! the relay of `brambled`'s checks: one begins a mesh and shows a code, which the other enters from its clipboard; both
//! show the same characters, and the first lets the other in. They are pressed by the remote control, as a person would.
//! The pictures go to `target/pictures/desktop`; the code in them was used, and is none any more.
//!
//! Needs `cargo run -p xtask -- build` in the tree's root (`BRAMBLE_COMPONENTS` names another directory).

#[path = "../../../crates/brambled/tests/relay/mod.rs"]
#[allow(dead_code)]
mod relay;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// How long two may take to meet.
const MEET: Duration = Duration::from_secs(90);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// One that runs, and is told what to do by its name.
struct One {
    dir: PathBuf,
    runs: Child,
}

impl One {
    fn start(name: &str, relay: &relay::Relay) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("two-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let components = std::env::var_os("BRAMBLE_COMPONENTS")
            .map_or_else(|| root().join("target/components"), PathBuf::from);
        let relay = format!("https://{}:{}", bramble_box::HOST_LOOPBACK, relay.port);
        let runs = Command::new(env!("CARGO_BIN_EXE_bramble-desktop"))
            .args(["--unseen", "--size", "1280x860"])
            .args(["--port", "0", "--stun", "none", "--way-out", "loopback"])
            .args(["--relay", &relay, "--roots"])
            .arg(relay::tls_file("ca.pem"))
            .arg("--home")
            .arg(&dir)
            .arg("--components")
            .arg(components)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut one = Self { dir, runs };
        let until = Instant::now() + MEET;
        while one.step("wait for Start a new mesh").is_err() {
            assert!(one.runs.try_wait().unwrap().is_none(), "it ended");
            assert!(Instant::now() < until, "it does not come");
            std::thread::sleep(Duration::from_millis(200));
        }
        one
    }

    fn step(&self, step: &str) -> Result<Value, String> {
        let mut does = Command::new(env!("CARGO_BIN_EXE_bramble-desktop"));
        let output = does.args(["do", "--home"]).arg(&self.dir);
        let output = output.arg(step).output();
        let output = output.unwrap();
        let answer = String::from_utf8_lossy(&output.stdout).into_owned();
        match output.status.success() {
            true => Ok(serde_json::from_str(&answer).unwrap()),
            false => Err(answer + &String::from_utf8_lossy(&output.stderr)),
        }
    }

    fn does(&self, steps: &[&str]) {
        for step in steps {
            self.step(step).unwrap_or_else(|why| panic!("{why}"));
        }
    }

    fn picture(&self, name: &str) {
        let path = root().join("target/pictures/desktop").join(name);
        self.does(&["wait still", &format!("picture {}", path.display())]);
    }

    /// The text of every part that is not pressed: what is only said.
    fn says(&self) -> Vec<String> {
        let tree = self.step("tree").unwrap();
        let parts = tree["tree"].as_array().unwrap();
        let names = parts.iter().filter_map(|part| part["name"].as_str());
        names.map(str::to_owned).collect()
    }
}

impl Drop for One {
    fn drop(&mut self) {
        let _ = self.step("quit");
        let until = Instant::now() + Duration::from_secs(10);
        while matches!(self.runs.try_wait(), Ok(None)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.runs.kill();
        let _ = self.runs.wait();
    }
}

#[test]
fn one_lets_the_other_in_by_a_code() {
    let relay = relay::Relay::start();
    let (one, two) = (One::start("one", &relay), One::start("two", &relay));
    // Let fall on the window, as from a folder.
    let components = std::env::var_os("BRAMBLE_COMPONENTS")
        .map_or_else(|| root().join("target/components"), PathBuf::from);
    let board = one.dir.join("Noticeboard.wasm");
    std::fs::copy(components.join("node-bramble-app-noticeboard.wasm"), &board).unwrap();
    one.does(&["press Start a new mesh", "wait for No apps yet"]);
    one.does(&[
        &format!("drop {}", board.display()),
        "wait for Open Noticeboard",
    ]);
    one.does(&["press Mesh", "press Add a device", "wait for Copy the code"]);
    let code = one.dir.join("code");
    let code = code.display();
    one.does(&["press Copy the code", &format!("clipboard to {code}")]);
    two.does(&[
        &format!("clipboard from {code}"),
        "press Enter from clipboard",
    ]);
    std::fs::remove_file(one.dir.join("code")).unwrap();
    two.does(&["wait for Check that the other screen"]);
    one.does(&["wait for Add this device?"]);
    // Both show it: the one text that is on both.
    let (here, there) = (one.says(), two.says());
    let same = here.iter().find(|text| there.contains(text));
    let same = same.unwrap_or_else(|| panic!("{here:?} and {there:?}"));
    assert_eq!(
        same.chars().filter(|c| c.is_alphanumeric()).count(),
        8,
        "{same}"
    );
    one.picture("add-this-device.png");
    two.picture("joining.png");
    one.does(&["press Add"]);
    two.does(&[
        "wait for Open Noticeboard",
        "press Mesh",
        "wait for 2 boxes",
    ]);
    one.does(&["wait for 2 boxes"]);
    two.picture("mesh-of-two.png");

    // Its window closed, the first goes on, and the other sees no difference; at its end the other hears of it at once.
    one.does(&["press Settings", "press Keep running", "close window"]);
    std::thread::sleep(Duration::from_secs(8));
    assert!(!two.says().iter().any(|text| text.contains("1 box down")));
    one.does(&["icon Quit"]);
    let ended = Instant::now();
    two.does(&["wait for 1 box down"]);
    let heard = ended.elapsed();
    assert!(heard < Duration::from_secs(5), "{heard:?}");
}
