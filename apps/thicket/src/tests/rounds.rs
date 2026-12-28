//! Rounds as a player's hands play them, `tests/vectors/rounds.json`: what is done at which frame, by keys
//! and by a finger, and the words that must stand beside the picture at the end. The page's check plays
//! them on the page (`web/test/game.mjs`); here they are held to the rules. One is on a canvas of another
//! size and shape; the last is long.
//!
//! `{"seed", "rounds": [{"by", "width", "height", "frames", "words", "acts": [[frame, what, ...]]}]}`
//!
//! A finger's `drag` is a stroke of its own: lifted, down again where it was first put, `touch`, and there in one go.
//! For a finger steers by the way it goes, and what is told is where to.

use super::player;
use crate::{Canvas, Phase, Play, Point, Pointer, Touch};
use serde_json::Value;
use std::fmt::Write as _;

const ROUNDS: &str = include_str!("../../tests/vectors/rounds.json");

fn canvas(width: f32, height: f32) -> Canvas {
    Canvas {
        width,
        height,
        scale: 1.0,
        covered: [0.0; 4],
    }
}

/// A finger that is down goes from `from` to `to`, and stays there.
fn stroke(play: &mut Play, from: Point, to: Point) {
    play.pointer(finger(Touch::Up, from));
    play.pointer(finger(Touch::Down, from));
    play.pointer(finger(Touch::Move, to));
}

fn finger(touch: Touch, at: Point) -> Pointer {
    Pointer {
        id: 1,
        finger: true,
        touch,
        at,
    }
}

#[test]
fn the_pages_rounds_end_as_they_say() {
    let all: Value = serde_json::from_str(ROUNDS).unwrap();
    let seed = all["seed"].as_u64().unwrap();
    for round in all["rounds"].as_array().unwrap() {
        let number = |of: &Value| of.as_f64().unwrap() as f32;
        let mut play = Play::new(
            canvas(number(&round["width"]), number(&round["height"])),
            seed,
        );
        let mut acts = round["acts"].as_array().unwrap().iter().peekable();
        let mut from = Point::default();
        let frames = round["frames"].as_u64().unwrap();
        for frame in 0..frames {
            assert!(
                !matches!(play.round().phase(), Phase::Over { .. }),
                "{} ends at {frame}, not at {frames}",
                round["by"]
            );
            while let Some(act) = acts.next_if(|act| act[0].as_u64() == Some(frame)) {
                match act[1].as_str().unwrap() {
                    "down" => assert!(play.key(act[2].as_str().unwrap(), true)),
                    "up" => assert!(play.key(act[2].as_str().unwrap(), false)),
                    "touch" => {
                        from = Point::new(number(&act[2]), number(&act[3]));
                        play.pointer(finger(Touch::Down, from));
                    }
                    _ => {
                        let to = Point::new(number(&act[2]), number(&act[3]));
                        stroke(&mut play, from, to);
                    }
                }
            }
            play.advance(frame as f64 / 60.0);
        }
        assert_eq!(play.words(), round["words"].as_str().unwrap());
    }
}

fn by_keys(play: &mut Play, acts: &mut String, berries: u32) -> u32 {
    let mut held = [false; 4];
    let (frames, _) = player::play_a_round(play, berries, 8, |play, frame, way| {
        let wanted = super::arrows(way);
        // Pressed before let go, as fingers do.
        for down in [true, false] {
            for (index, (code, wanted)) in wanted.into_iter().enumerate() {
                if wanted == down && held[index] != down {
                    held[index] = down;
                    play.key(code, down);
                    let what = if down { "down" } else { "up" };
                    let _ = write!(acts, "[{frame},\"{what}\",\"{code}\"],");
                }
            }
        }
    });
    frames
}

fn by_finger(play: &mut Play, acts: &mut String, berries: u32) -> u32 {
    let from = Point::new(130.0, 300.0);
    let mut last = None;
    let (frames, _) = player::play_a_round(play, berries, 16, |play, frame, way| {
        let mut says = |what, at: Point| {
            let _ = write!(acts, "[{frame},\"{what}\",{},{}],", at.x, at.y);
        };
        if last.is_none() {
            play.pointer(finger(Touch::Down, from));
            says("touch", from);
        }
        // Whole pixels: what a page is told.
        let at = from + way * 32.0;
        let at = Point::new(at.x.round(), at.y.round());
        if last != Some(at) {
            last = Some(at);
            stroke(play, from, at);
            says("drag", at);
        }
    });
    frames
}

/// One who plays a round: returns the frames it took.
type Hands = fn(&mut Play, &mut String, u32) -> u32;

/// Plays the rounds anew and prints the file, for when the rules have changed:
/// `cargo test -p bramble-app-thicket -- --ignored --nocapture write_the_rounds`.
#[test]
#[ignore = "prints the vector file"]
fn write_the_rounds() {
    const SEED: u64 = 7;
    const CARD: (f32, f32) = (360.0, 420.0);
    let rounds: [(&str, Hands, u32, (f32, f32)); 4] = [
        ("keys", by_keys, 3, CARD),
        ("finger", by_finger, 3, (260.0, 400.0)),
        ("phone", by_finger, 3, CARD),
        ("long", by_keys, 25, CARD),
    ];
    let rounds = rounds.map(|(by, hands, berries, (width, height))| {
        let (mut play, mut acts) = (Play::new(canvas(width, height), SEED), String::new());
        let frames = hands(&mut play, &mut acts, berries);
        let (words, acts) = (play.words(), acts.trim_end_matches(','));
        format!(
            "{{\"by\":\"{by}\",\"width\":{width},\"height\":{height},\"frames\":{frames},\
             \"words\":\"{words}\",\"acts\":[{acts}]}}"
        )
    });
    println!(
        "{{\"seed\":{SEED},\"rounds\":[\n{}\n]}}",
        rounds.join(",\n")
    );
}
