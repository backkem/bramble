//! Laws of the swarm.

use crate::{Canvas, Hand, LIGHTS, Meadow, Point, Seen, Touch, Way};

const WIDE: Canvas = Canvas {
    width: 1280.0,
    height: 720.0,
};
const TALL: Canvas = Canvas {
    width: 390.0,
    height: 844.0,
};

/// Goes on by a second, sixty pictures of it.
fn second(meadow: &mut Meadow, at: &mut f64) {
    for _ in 0..60 {
        *at += 1.0 / 60.0;
        meadow.advance(*at);
    }
}

fn hand(id: u32, finger: bool, touch: Touch, x: f32, y: f32) -> Hand {
    Hand {
        id,
        finger,
        touch,
        at: Point::new(x, y),
    }
}

fn seen(meadow: &Meadow) -> Vec<Seen> {
    meadow.lights().collect()
}

/// How many lights are within a part of the meadow's length of a place.
fn near(meadow: &Meadow, x: f32, y: f32, part: f32) -> usize {
    let within = part * meadow.canvas().unit();
    let is_near = |light: &Seen| (light.at - Point::new(x, y)).length() < within;
    meadow.lights().filter(is_near).count()
}

#[test]
fn every_light_stays_in_the_picture_whatever_the_hands_do() {
    for canvas in [
        WIDE,
        TALL,
        Canvas {
            width: 1.0,
            height: 1.0,
        },
        Canvas {
            width: 3000.0,
            height: 90.0,
        },
    ] {
        for seed in 0..4 {
            let mut meadow = Meadow::new(canvas, seed);
            let mut rng = crate::rng::Rng::new(seed);
            let mut at = 0.0;
            for _ in 0..900 {
                at += f64::from(rng.between(0.0, 0.05));
                let touch = [Touch::Down, Touch::Move, Touch::Up, Touch::Gone];
                let touch = touch[rng.bits() as usize % 4];
                let place = [
                    rng.between(-0.5, 1.5) * canvas.width,
                    rng.between(-0.5, 1.5) * canvas.height,
                ];
                let finger = rng.bits().is_multiple_of(2);
                meadow.hand(hand(rng.bits() % 14, finger, touch, place[0], place[1]));
                meadow.hand(hand(3, true, Touch::Down, f32::NAN, f32::INFINITY));
                match rng.bits() % 40 {
                    0 => meadow.startle(),
                    1 => meadow.arrow(Way::Up, true),
                    2 => meadow.arrow(Way::Up, false),
                    3 => meadow.calm(rng.bits().is_multiple_of(2)),
                    _ => {}
                }
                meadow.advance(at);
                assert_eq!(meadow.lights().len(), LIGHTS);
                for light in meadow.lights() {
                    assert!(
                        (0.0..canvas.width + 0.01).contains(&light.at.x),
                        "{light:?}"
                    );
                    assert!(
                        (0.0..canvas.height + 0.01).contains(&light.at.y),
                        "{light:?}"
                    );
                    assert!((0.0..2.0).contains(&light.bright), "{light:?}");
                }
            }
        }
    }
}

#[test]
fn the_same_seed_and_the_same_hands_are_the_same_meadow() {
    let played = |seed| {
        let mut meadow = Meadow::new(WIDE, seed);
        let mut at = 5.0;
        second(&mut meadow, &mut at);
        meadow.hand(hand(1, true, Touch::Down, 300.0, 200.0));
        second(&mut meadow, &mut at);
        meadow.startle();
        second(&mut meadow, &mut at);
        seen(&meadow)
    };
    assert_eq!(played(7), played(7));
    assert_ne!(played(7), played(8));
}

#[test]
fn a_finger_that_stays_draws_them_near_and_one_that_leaves_lets_them_go() {
    for canvas in [WIDE, TALL] {
        let (x, y) = (canvas.width * 0.5, canvas.height * 0.3);
        let mut meadow = Meadow::new(canvas, 1);
        let mut at = 0.0;
        second(&mut meadow, &mut at);
        let before = near(&meadow, x, y, 0.35);
        meadow.hand(hand(1, true, Touch::Down, x, y));
        (0..4).for_each(|_| second(&mut meadow, &mut at));
        let held = near(&meadow, x, y, 0.35);
        assert!(held > 90 && held > before + 40, "{before}, then {held}");
        meadow.hand(hand(1, true, Touch::Up, x, y));
        (0..12).for_each(|_| second(&mut meadow, &mut at));
        assert!(near(&meadow, x, y, 0.35) < before + 15);
    }
}

#[test]
fn each_of_two_fingers_has_a_swarm() {
    let mut meadow = Meadow::new(WIDE, 2);
    let mut at = 0.0;
    second(&mut meadow, &mut at);
    meadow.hand(hand(1, true, Touch::Down, 250.0, 300.0));
    meadow.hand(hand(2, true, Touch::Down, 1050.0, 300.0));
    (0..4).for_each(|_| second(&mut meadow, &mut at));
    for x in [250.0, 1050.0] {
        assert!(near(&meadow, x, 300.0, 0.35) > 40);
    }
}

#[test]
fn a_tap_a_click_and_a_quick_stroke_scatter_them() {
    let mut gathered = Meadow::new(WIDE, 3);
    let mut at = 0.0;
    gathered.advance(at);
    let middle = (640.0, 300.0);
    gathered.hand(hand(1, false, Touch::Move, middle.0, middle.1));
    (0..3).for_each(|_| second(&mut gathered, &mut at));
    let before = near(&gathered, middle.0, middle.1, 0.2);
    let away = |meadow: &Meadow| {
        let from = Point::new(middle.0, middle.1);
        let far = |light: Seen| (light.at - from).length();
        meadow.lights().map(far).sum::<f32>() / LIGHTS as f32
    };
    type Deed = fn(&mut Meadow);
    let deeds: [(&str, Deed); 3] = [
        ("a click", |meadow| {
            meadow.hand(hand(1, false, Touch::Down, 640.0, 300.0));
            meadow.hand(hand(1, false, Touch::Up, 641.0, 300.0));
        }),
        ("a tap", |meadow| {
            meadow.hand(hand(2, true, Touch::Down, 640.0, 300.0));
            meadow.hand(hand(2, true, Touch::Up, 640.0, 300.0));
        }),
        ("the space bar", Meadow::startle),
    ];
    for (name, deed) in deeds {
        let mut meadow = gathered.clone();
        deed(&mut meadow);
        let mut later = at;
        (0..30).for_each(|_| {
            later += 1.0 / 60.0;
            meadow.advance(later);
        });
        let after = near(&meadow, middle.0, middle.1, 0.2);
        assert!(after * 3 < before, "{name}: {before}, then {after}");
        assert!(away(&meadow) > 1.25 * away(&gathered), "{name}");
    }
    // Across the picture in a tenth of a second, and at a walk.
    for (pictures, startles) in [(6, true), (120, false)] {
        let mut meadow = gathered.clone();
        let mut later = at;
        let mut bright = 0.0_f32;
        for picture in 0..=pictures {
            let x = 640.0 - 500.0 * picture as f32 / pictures as f32;
            meadow.hand(hand(1, false, Touch::Move, x, 300.0));
            later += 1.0 / 60.0;
            meadow.advance(later);
            bright = meadow
                .lights()
                .map(|light| light.bright)
                .fold(bright, f32::max);
        }
        assert_eq!(bright > 1.05, startles, "{pictures}: {bright}");
    }
}

#[test]
fn the_arrow_keys_move_what_draws_them() {
    let mut meadow = Meadow::new(TALL, 4);
    let mut at = 0.0;
    meadow.advance(at);
    meadow.arrow(Way::Right, true);
    meadow.arrow(Way::Up, true);
    (0..3).for_each(|_| second(&mut meadow, &mut at));
    let (place, pull) = meadow.lures().next().expect("the keys' lure");
    assert!(place.x > 385.0 && place.y < 5.0 && pull > 0.9, "{place:?}");
    meadow.arrow(Way::Right, false);
    meadow.arrow(Way::Up, false);
    (0..8).for_each(|_| second(&mut meadow, &mut at));
    assert!(meadow.lures().all(|(_, pull)| pull < 0.05));
}

#[test]
fn a_pause_and_another_size_leave_them_where_they_were() {
    let mut meadow = Meadow::new(WIDE, 5);
    let mut at = 0.0;
    second(&mut meadow, &mut at);
    let before = seen(&meadow);
    meadow.advance(at + 3600.0);
    for (was, is) in before.iter().zip(seen(&meadow)) {
        assert!((is.at - was.at).length() < 0.1 * WIDE.height);
    }
    let before = seen(&meadow);
    meadow.resize(TALL);
    for (was, is) in before.iter().zip(seen(&meadow)) {
        assert!((is.at.x / TALL.width - was.at.x / WIDE.width).abs() < 0.02);
        assert!((is.at.y / TALL.height - was.at.y / WIDE.height).abs() < 0.02);
    }
}
