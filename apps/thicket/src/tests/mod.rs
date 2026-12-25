//! The game's laws, and the rounds the page's check plays.

mod player;
mod rounds;

use crate::{Canvas, End, Field, Phase, Play, Point, Pointer, Round, Steer, Touch, sizes};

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
        if !down {
            word(Touch::Down, from);
            down = true;
        }
        word(Touch::Move, from + way * 30.0);
    });
    assert_eq!((end, play.round().eaten_in_all()), (End::Edge, 4));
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
