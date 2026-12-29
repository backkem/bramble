//! The rounds of Thicket that its rules' own test has, as a person's hands play them, and the files that
//! `cargo run -p xtask -- web` stages.

use bramble_screen_host::{Button, Deed, Input, Key, Pointer, Press, Tool};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The top of the tree, wherever in it this is compiled.
pub fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let top = here
        .ancestors()
        .find(|dir| dir.join("apps/thicket").is_dir());
    top.expect("the tree this is in").to_owned()
}

/// A file the page is made of, as `cargo run -p xtask -- web` stages it.
pub fn staged(name: &str) -> Vec<u8> {
    let path = root().join("web/inputs").join(name);
    std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "{}: {error}. Stage it with `cargo run -p xtask -- web`",
            path.display()
        )
    })
}

/// A key pressed or let go.
pub fn key(place: &str, down: bool) -> Input {
    Input::Key(Key {
        press: if down { Press::Down } else { Press::Up },
        place: place.to_owned(),
        text: None,
    })
}

/// What a finger does.
pub fn finger(deed: Deed, x: f64, y: f64) -> Input {
    Input::Pointer(Pointer {
        id: 1,
        tool: Tool::Finger,
        deed,
        x,
        y,
    })
}

/// A round of the game as a player's hands play it, of `apps/thicket/tests/vectors/rounds.json`.
pub struct Round {
    /// Its name there.
    pub by: String,
    /// The screen it is played on.
    pub size: (u32, u32),
    /// The frame it ends with.
    pub frames: u64,
    /// The words beside the picture at its end.
    pub words: String,
    pub(crate) acts: Vec<(u64, Input)>,
}

/// The seed of the rounds, and the rounds.
pub fn rounds() -> (u64, Vec<Round>) {
    let path = root().join("apps/thicket/tests/vectors/rounds.json");
    let all: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let inputs = |acts: &Value| {
        let mut from = (0.0, 0.0);
        let mut inputs = Vec::new();
        for act in acts.as_array().unwrap() {
            let mut says = |input| inputs.push((act[0].as_u64().unwrap(), input));
            let at = |index: usize| act[index].as_f64().unwrap();
            match act[1].as_str().unwrap() {
                "down" => says(key(act[2].as_str().unwrap(), true)),
                "up" => says(key(act[2].as_str().unwrap(), false)),
                "touch" => {
                    from = (at(2), at(3));
                    says(finger(Deed::Down(Button::Main), from.0, from.1));
                }
                // A stroke of its own, from where the finger was first put.
                _ => {
                    says(finger(Deed::Up(Button::Main), from.0, from.1));
                    says(finger(Deed::Down(Button::Main), from.0, from.1));
                    says(finger(Deed::Move, at(2), at(3)));
                }
            }
        }
        inputs
    };
    let round = |round: &Value| Round {
        by: round["by"].as_str().unwrap().to_owned(),
        size: (
            round["width"].as_u64().unwrap() as u32,
            round["height"].as_u64().unwrap() as u32,
        ),
        frames: round["frames"].as_u64().unwrap(),
        words: round["words"].as_str().unwrap().to_owned(),
        acts: inputs(&round["acts"]),
    };
    let rounds = all["rounds"].as_array().unwrap().iter().map(round);
    (all["seed"].as_u64().unwrap(), rounds.collect())
}

impl Round {
    /// What is done in it as steps of `bramble-window`'s remote control, each with the frame before which it is done.
    pub fn steps(&self) -> Vec<(u64, String)> {
        let step = |input: &Input| match input {
            Input::Key(key) => {
                let press = if key.press == Press::Down {
                    "down"
                } else {
                    "up"
                };
                format!("key {press} {}", key.place)
            }
            Input::Pointer(pointer) => {
                let deed = match pointer.deed {
                    Deed::Down(_) => "down",
                    Deed::Up(_) => "up",
                    _ => "move",
                };
                format!("finger {} {deed} {} {}", pointer.id, pointer.x, pointer.y)
            }
            Input::Scroll(_) => unreachable!("no round scrolls"),
        };
        let acts = self.acts.iter();
        acts.map(|(at, input)| (*at, step(input))).collect()
    }
}
