//! The game's laws, and the rounds the page's check plays.

mod player;
mod rounds;

use crate::{Canvas, End, Field, Phase, Play, Point, Pointer, Round, Steer, Touch, sizes};
use std::f32::consts::{PI, TAU};

const CARD: Canvas = Canvas {
    width: 360.0,
    height: 420.0,
    scale: 1.0,
    covered: [0.0; 4],
};

/// A steering that changes all the time, the same for the same seed.
fn wander(round: &mut Round, seed: u64, frame: u32) {
    if frame.is_multiple_of(11) {
        let turn = (seed as f32 * 1.7 + frame as f32 * 0.37).sin() * 3.0;
        round.steer(Steer::Along(Point::toward(turn)));
    }
}

#[test]
fn the_same_seed_and_steering_give_the_same_round() {
    let play = |seed| {
        let mut round = Round::new(Field::shaped(0.8), seed);
        for frame in 0..600 {
            wander(&mut round, seed, frame);
            round.advance(f64::from(frame) / 60.0);
        }
        format!("{round:?}")
    };
    assert_eq!(play(5), play(5));
    assert_ne!(play(5), play(6));
}

#[test]
fn a_round_does_not_depend_on_how_often_it_is_drawn() {
    // Steered at the same moments, drawn 30, 60 and 120 times a second.
    let play = |each: u32| {
        let mut round = Round::new(Field::shaped(1.3), 9);
        for tick in 0_u32..120 * 4 {
            if tick.is_multiple_of(24) {
                round.advance(f64::from(tick) / 120.0);
                wander(&mut round, 9, tick / 24 * 11);
            }
            if tick.is_multiple_of(each) {
                round.advance(f64::from(tick) / 120.0);
            }
        }
        round.advance(4.0);
        (round.tip(), round.eaten_in_all(), round.phase())
    };
    assert_eq!(play(1), play(2));
    assert_eq!(play(1), play(4));
}

#[test]
fn whatever_the_steering_the_rules_hold() {
    for seed in 0..60 {
        let field = Field::shaped([0.45, 0.8, 1.0, 1.6][seed as usize % 4]);
        assert!((field.width * field.height - sizes::AREA).abs() < 1.0);
        let mut round = Round::new(field, seed);
        for frame in 0..60 * 30 {
            wander(&mut round, seed, frame);
            round.advance(f64::from(frame) / 60.0);
            assert_eq!(round.berries().len(), sizes::BERRIES);
            for berry in round.berries() {
                assert!(field.room(berry.at) > sizes::BERRY, "a berry in the edge");
            }
            let wish = sizes::SPROUT + sizes::GROWTH * round.eaten_in_all() as f32;
            assert!(round.length() <= wish + 0.01);
            // The stem is whole: from the tip to its length, no gap, no step back.
            let vine: Vec<_> = round.vine().collect();
            let end = vine.last().expect("a tip at least").along;
            assert!((end - round.length()).abs() < 0.01, "{end}");
            for pair in vine.windows(2) {
                assert!(pair[1].along >= pair[0].along);
                assert!(pair[0].at.distance(pair[1].at) < 1.6, "a gap");
            }
            if round.phase() == Phase::Growing {
                assert!(field.room(round.tip().0) > 0.0, "grown out of the field");
            }
        }
        assert!(matches!(round.phase(), Phase::Over { .. }), "seed {seed}");
    }
}

#[test]
fn a_turn_back_does_not_bite_the_neck() {
    let mut round = Round::new(Field::shaped(1.0), 3);
    round.advance(0.0);
    round.steer(Steer::Along(Point::new(1.0, 0.0)));
    for frame in 1..240 {
        if frame % 40 == 0 {
            // Right, left, right: each a full turn on the spot.
            let way = if frame % 80 == 0 { 1.0 } else { -1.0 };
            round.steer(Steer::Along(Point::new(way, 0.0)));
        }
        round.advance(f64::from(frame) / 60.0);
        if round.length() < 36.0
            && matches!(
                round.phase(),
                Phase::Over {
                    end: End::Itself,
                    ..
                }
            )
        {
            panic!("bitten at {}", round.seconds());
        }
    }
}

#[test]
fn a_hidden_page_is_a_pause() {
    let mut round = Round::new(Field::shaped(1.0), 1);
    round.advance(0.0);
    round.steer(Steer::Along(Point::new(0.0, -1.0)));
    round.advance(0.5 / 60.0);
    let before = round.tip().0;
    round.advance(3600.0);
    assert!(round.tip().0.distance(before) < 4.0);
    assert_eq!(round.phase(), Phase::Growing);
}

#[test]
fn a_round_out_of_sight_waits_for_its_player() {
    let mut play = Play::new(CARD, 11);
    play.advance(0.0);
    play.key("ArrowUp", true);
    for frame in 1..30 {
        play.advance(f64::from(frame) / 60.0);
    }
    let left = play.round().tip();
    play.hide();
    assert_eq!(play.words(), "0 berries. Steer to go on.");
    // Seen again, it is drawn as it was, and asks for no more pictures.
    for frame in 600..700 {
        play.advance(f64::from(frame) / 60.0);
    }
    assert_eq!(play.round().tip(), left);
    assert!(play.still());
    // Steered, it goes on from there by one frame, not by the time it was away.
    play.key("ArrowUp", true);
    assert!(!play.still());
    play.advance(700.0 / 60.0);
    assert!(play.round().tip().0.distance(left.0) < 0.5);
    assert_eq!(play.words(), "0 berries");
}

#[test]
fn a_sprout_that_stood_does_not_jump_when_it_is_steered() {
    let mut play = Play::new(CARD, 11);
    for frame in 0..120 {
        play.advance(f64::from(frame) / 60.0);
    }
    assert!(play.still());
    let stood = play.round().tip().0;
    play.key("ArrowUp", true);
    play.advance(60.0);
    let first = play.round().tip().0.distance(stood);
    assert!(first > 0.1 && first < 0.5, "{first}");
}

#[test]
fn another_shape_keeps_the_round_going() {
    for seed in 0..40 {
        let mut play = Play::new(CARD, seed);
        let turns = [
            (1080.0, 2400.0, 3.0),
            (2400.0, 1080.0, 3.0),
            (360.0, 420.0, 1.0),
        ];
        let mut frame = 0;
        let mut now = || {
            frame += 1;
            f64::from(frame) / 60.0
        };
        play.advance(now());
        for (width, height, scale) in turns {
            for _ in 0..30 {
                let at = now();
                if let Some(way) = player::best_way(&play, at, 8) {
                    let (x, y) = (way.x > 0.3, way.y > 0.3);
                    play.key("ArrowRight", x);
                    play.key("ArrowLeft", way.x < -0.3);
                    play.key("ArrowDown", y);
                    play.key("ArrowUp", way.y < -0.3);
                }
                play.advance(at);
            }
            if play.round().phase() != Phase::Growing {
                break;
            }
            let eaten = play.round().eaten_in_all();
            play.resize(Canvas {
                width,
                height,
                scale,
                covered: [0.0, 30.0 * scale, 0.0, 0.0],
            });
            for _ in 0..30 {
                play.advance(now());
            }
            assert_eq!(play.round().phase(), Phase::Growing, "seed {seed}");
            assert!(play.round().eaten_in_all() >= eaten);
            let (corner, unit) = play.placed();
            let field = play.round().field();
            assert!(corner.x >= 0.0 && corner.x + field.width * unit <= width + 0.1);
            assert!(corner.y >= 0.0 && corner.y + field.height * unit <= height + 0.1);
        }
    }
}

#[test]
fn a_round_by_keys_and_the_next_one() {
    let mut play = Play::new(CARD, 7);
    assert_eq!(
        play.words(),
        "Steer with the arrow keys, a finger or the mouse."
    );
    let (frames, end) = player::play_a_round(&mut play, 3, 8, |play, _, way| {
        for (code, down) in arrows(way) {
            assert!(play.key(code, down));
        }
    });
    assert_eq!(end, End::Edge);
    assert!(
        play.words().starts_with("3 berries. Best: 3."),
        "{}",
        play.words()
    );
    // A press that comes too soon is the last round's.
    play.key("Enter", true);
    play.key("Enter", false);
    assert!(matches!(play.round().phase(), Phase::Over { .. }));
    for frame in frames..frames + 60 {
        play.advance(f64::from(frame) / 60.0);
    }
    play.key("Enter", true);
    assert_eq!(play.round().phase(), Phase::Sprout);
    assert!(!play.key("Tab", true), "a key the page needs");
}

/// The four arrows, held or let go, for one of eight ways.
fn arrows(way: Point) -> [(&'static str, bool); 4] {
    [
        ("ArrowRight", way.x > 0.3),
        ("ArrowLeft", way.x < -0.3),
        ("ArrowDown", way.y > 0.3),
        ("ArrowUp", way.y < -0.3),
    ]
}

#[test]
fn a_round_by_a_finger() {
    let mut play = Play::new(CARD, 11);
    let from = Point::new(180.0, 300.0);
    let mut down = false;
    let (_, end) = player::play_a_round(&mut play, 4, 16, |play, _, way| {
        let mut word = |touch, at| play.pointer(pointer(true, touch, at));
        // A stroke of its own each time: a finger steers by the way it goes.
        if down {
            word(Touch::Up, from);
        }
        down = true;
        word(Touch::Down, from);
        word(Touch::Move, from + way * 30.0);
    });
    assert_eq!((end, play.round().eaten_in_all()), (End::Edge, 4));
}

/// How far a finger goes, and how many pictures are made, from its turning by `by` until the bud points
/// more than an eighth of a turn away from where it did. It goes 600 pixels a second, 120 words of it and 120 pictures.
fn after_a_turn(by: f32) -> (f32, u32) {
    let mut play = Play::new(CARD, 11);
    let mut at = Point::new(40.0, 200.0);
    play.pointer(pointer(true, Touch::Down, at));
    let looks = |play: &Play| play.round().tip().1.angle() + play.round().lean();
    let mut now = 0.0;
    let mut goes = |play: &mut Play, at| {
        play.pointer(pointer(true, Touch::Move, at));
        now += 1.0 / 120.0;
        play.advance(now);
    };
    for _ in 0..80 {
        at.x += 5.0;
        goes(&mut play, at);
    }
    let before = looks(&play);
    assert!(before.abs() < 0.01, "it goes to the right by now");
    for picture in 1..=120 {
        at = at + Point::toward(by) * 5.0;
        goes(&mut play, at);
        if (looks(&play) - before).abs() > TAU / 8.0 {
            return (picture as f32 * 5.0, picture);
        }
    }
    panic!("the finger was not heard");
}

/// The way from a finger to the picture, the game's own part of it.
#[test]
fn a_finger_that_turns_is_followed_soon() {
    for (what, by) in [("round", PI), ("aside", TAU / 4.0)] {
        let (far, pictures) = after_a_turn(by);
        println!("turned {what}: seen after {far} pixels, the {pictures}. picture");
        assert!(pictures <= 4, "turned {what}: {far} pixels, {pictures}");
    }
}

/// A thumb that rests: it is within a pixel and a half of its place, wherever, at every word.
fn trembles(play: &mut Play, place: Point, words: u32) {
    for word in 0..words {
        let off = Point::toward(word as f32 * 2.4) * 1.5;
        play.pointer(pointer(true, Touch::Move, place + off));
    }
}

#[test]
fn a_thumb_that_rests_steers_nothing() {
    let mut play = Play::new(CARD, 11);
    let place = Point::new(200.0, 300.0);
    play.pointer(pointer(true, Touch::Down, place));
    trembles(&mut play, place, 200);
    assert_eq!(play.round().phase(), Phase::Sprout);
}

#[test]
fn a_thumb_that_rests_after_a_turn_keeps_the_way() {
    for by in [PI, TAU / 4.0, TAU / 8.0, -TAU / 3.0] {
        let mut play = Play::new(CARD, 11);
        let mut at = Point::new(60.0, 300.0);
        let mut now = 0.0;
        play.pointer(pointer(true, Touch::Down, at));
        for way in [0.0, by] {
            for _ in 0..8 {
                at = at + Point::toward(way) * 3.0;
                play.pointer(pointer(true, Touch::Move, at));
                now += 1.0 / 120.0;
                play.advance(now);
            }
        }
        let told = |play: &Play| {
            let round = play.round();
            let off = round.tip().1.angle() + round.wanted().expect("it is steered") - by;
            (off + PI).rem_euclid(TAU) - PI
        };
        assert!(told(&play).abs() < 0.2, "{by}: {}", told(&play));
        for _ in 0..60 {
            trembles(&mut play, at, 2);
            now += 1.0 / 120.0;
            play.advance(now);
            assert!(told(&play).abs() < 0.4, "{by}: {}", told(&play));
        }
    }
}

/// A thumb swipes to the right and then rolls a little aside, as it does when it slows or lifts.
#[test]
fn a_thumb_that_rolls_as_it_lifts_keeps_its_way() {
    for side in [1.0, -1.0] {
        let mut play = Play::new(CARD, 11);
        let mut at = Point::new(60.0, 300.0);
        play.pointer(pointer(true, Touch::Down, at));
        for _ in 0..12 {
            at.x += 5.0;
            play.pointer(pointer(true, Touch::Move, at));
        }
        for _ in 0..7 {
            at.y += side * 5.0 / 7.0;
            play.pointer(pointer(true, Touch::Move, at));
        }
        play.advance(0.0);
        let told = play.round().tip().1.angle() + play.round().wanted().expect("it is steered");
        assert!(told.abs() < 0.15, "{side}: {told}");
    }
}

/// How far the way that the vine is told swings about the finger's own, which is straight, in degrees: half of the time
/// at most so far, and the farthest. The finger goes at `speed` pixels a second, is heard `words` times a second, and
/// each word is off by `noise` pixels, as a screen's own readings are before a system smooths them.
fn swings(words: u32, speed: f32, noise: f32) -> (f32, f32) {
    let mut chance = 0x2545_F491_u32;
    let mut off = || {
        // Of three throws of a die, so that most are small: `noise` is what is usual, not the most.
        let mut sum = 0.0;
        for _ in 0..3 {
            chance ^= chance << 13;
            chance ^= chance >> 17;
            chance ^= chance << 5;
            sum += (chance >> 8) as f32 / (1 << 23) as f32 - 1.0;
        }
        sum * noise
    };
    let mut all = Vec::new();
    for way in 0..12 {
        let way = way as f32 * TAU / 12.0;
        let mut play = Play::new(CARD, 11);
        let from = Point::new(200.0, 300.0) + Point::toward(way) * -(speed * 0.5).min(150.0);
        play.pointer(pointer(true, Touch::Down, from));
        let long = (speed * 1.0).min(300.0);
        let mut gone = 0.0;
        let mut heard = 0;
        while gone < long {
            gone += speed / words as f32;
            heard += 1;
            let at = from + Point::toward(way) * gone + Point::new(off(), off());
            play.pointer(pointer(true, Touch::Move, at));
            // Not before it has gone as far as says where it goes; and once a picture.
            if gone > 25.0 && heard % (words / 60).max(1) == 0 {
                let round = play.round();
                let told = round.tip().1.angle() + round.wanted().expect("it is steered") - way;
                let told = (told + PI).rem_euclid(TAU) - PI;
                all.push(told.abs().to_degrees());
            }
        }
    }
    all.sort_by(f32::total_cmp);
    (all[all.len() / 2], all[all.len() - 1])
}

/// Android smooths a finger's readings where it gives them once a picture, and gives them as they are where it is asked
/// for each at once: there may be four to a picture then, and rougher.
#[test]
fn a_finger_that_is_heard_as_it_is_read_keeps_its_way() {
    for speed in [60.0, 150.0, 400.0, 900.0] {
        let smooth = swings(120, speed, 0.35);
        let raw = swings(240, speed, 0.7);
        println!("{speed} pixels a second: smoothed {smooth:.1?}, as read {raw:.1?} degrees");
        assert!(raw.0 < 3.0 && raw.1 < 10.0, "{speed}: {raw:?}");
    }
}

#[test]
fn a_finger_that_trembles_keeps_its_way() {
    let mut play = Play::new(CARD, 11);
    let mut at = Point::new(60.0, 200.0);
    play.pointer(pointer(true, Touch::Down, at));
    let heard = |play: &Play| play.round().tip().1.angle() + play.round().lean();
    for step in 0..90_u32 {
        // Slowly to the right, a pixel up and down at every word, and then held.
        at.x += if step < 40 { 2.0 } else { 0.0 };
        let off = if step.is_multiple_of(2) { 0.45 } else { -0.45 };
        play.pointer(pointer(true, Touch::Move, at + Point::new(0.0, off)));
        play.advance(f64::from(step) / 120.0);
        if step > 60 {
            assert!(heard(&play).abs() < 0.15, "{step}: {}", heard(&play));
        }
    }
}

#[test]
fn the_vine_follows_the_mouse() {
    let mut play = Play::new(CARD, 11);
    let (corner, unit) = play.placed();
    let berry = play.round().berries()[0].at;
    let place = corner + berry * unit;
    play.pointer(pointer(false, Touch::Move, place));
    assert_eq!(play.round().phase(), Phase::Sprout, "a mouse passing by");
    play.pointer(pointer(false, Touch::Down, place));
    for frame in 0..600 {
        play.advance(f64::from(frame) / 60.0);
        if play
            .round()
            .eaten()
            .iter()
            .any(|eaten| eaten.berry.at == berry)
        {
            return;
        }
    }
    panic!("the berry is still there");
}

#[test]
fn a_tap_sends_the_vine_and_the_tap_that_plants_does_not() {
    let mut play = Play::new(CARD, 11);
    let tap = |play: &mut Play, at| {
        play.pointer(pointer(true, Touch::Down, at));
        play.pointer(pointer(true, Touch::Up, at));
    };
    // No frame between the finger's coming and its going.
    tap(&mut play, Point::new(40.0, 60.0));
    assert_eq!(play.round().phase(), Phase::Growing);
    let mut now = 0.0;
    while !matches!(play.round().phase(), Phase::Over { .. }) {
        now += 1.0 / 60.0;
        play.advance(now);
        assert!(now < 60.0, "the round goes on for ever");
    }
    for _ in 0..180 {
        now += 1.0 / 60.0;
        play.advance(now);
    }
    tap(&mut play, Point::new(40.0, 60.0));
    assert_eq!(play.round().phase(), Phase::Sprout);
}

#[test]
fn what_is_taken_away_is_void() {
    let mut play = Play::new(CARD, 11);
    let at = Point::new(40.0, 60.0);
    play.pointer(pointer(true, Touch::Down, at));
    play.pointer(pointer(true, Touch::Gone, at));
    assert_eq!(play.round().phase(), Phase::Sprout, "a finger taken away");
    // Up held when the focus goes: pressed again it is a new press, not one still held.
    play.key("ArrowUp", true);
    play.release();
    play.key("ArrowRight", true);
    let mut other = Play::new(CARD, 11);
    other.key("ArrowRight", true);
    for frame in 0..60 {
        play.advance(f64::from(frame) / 60.0);
        other.advance(f64::from(frame) / 60.0);
    }
    assert_eq!(play.round().tip(), other.round().tip());
}

#[test]
fn the_field_keeps_out_from_under_what_covers_it() {
    let canvas = Canvas {
        covered: [10.0, 60.0, 0.0, 20.0],
        ..CARD
    };
    let play = Play::new(canvas, 3);
    let (corner, unit) = play.placed();
    let field = play.round().field();
    assert!(corner.x >= 10.0 && corner.y >= 60.0);
    assert!(corner.x + field.width * unit <= canvas.width);
    assert!(corner.y + field.height * unit <= canvas.height - 20.0);
}

fn pointer(finger: bool, touch: Touch, at: Point) -> Pointer {
    Pointer {
        id: 1,
        finger,
        touch,
        at,
    }
}

#[test]
fn a_still_game_asks_for_nothing() {
    let mut play = Play::new(CARD, 1);
    play.advance(0.0);
    assert!(!play.still());
    for frame in 1..90 {
        play.advance(f64::from(frame) / 60.0);
    }
    assert!(play.still());
    play.key("ArrowLeft", true);
    assert!(!play.still());
}
