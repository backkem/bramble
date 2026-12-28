//! What a finger comes to.

use crate::{Does, Hand, Room, is_in, strip};

const MS: u64 = 1_000_000;

#[test]
fn a_tap_a_long_press_and_a_finger_that_moves() {
    let mut hand = Hand::default();
    hand.down(1, (10.0, 10.0), 1.0);
    hand.frame(0);
    // Not still, but near.
    assert_eq!(hand.moves(1, (13.0, 14.0)), Does::Nothing);
    assert_eq!(hand.frame(300 * MS), Does::Nothing);
    assert_eq!(hand.up(1, false), Does::Tap(10.0, 10.0));
    assert!(!hand.is_busy());

    hand.down(2, (10.0, 10.0), 1.0);
    hand.frame(1000 * MS);
    assert_eq!(hand.frame(1350 * MS), Does::Holds(10.0, 10.0));
    assert_eq!(hand.moves(2, (30.0, 40.0)), Does::Chooses(30.0, 40.0));
    // Another beside it is nothing.
    hand.down(3, (0.0, 0.0), 1.0);
    assert_eq!(hand.moves(3, (0.0, 90.0)), Does::Nothing);
    assert_eq!(hand.up(2, false), Does::Chose);

    hand.down(4, (10.0, 10.0), 1.0);
    assert_eq!(hand.up(4, true), Does::Nothing);
}

/// Dragged at a pixel a millisecond and let go: how far it went by itself, frame by frame.
fn glides(each: u64) -> Vec<f64> {
    let mut hand = Hand::default();
    hand.down(1, (0.0, 0.0), 1.0);
    let mut now = 0;
    for at in 1..=(160 / each) {
        now = at * each * MS;
        hand.moves(1, (0.0, (at * each) as f64));
        hand.frame(now);
    }
    assert_eq!(hand.up(1, false), Does::Nothing);
    let mut went = Vec::new();
    while hand.is_busy() {
        now += each * MS;
        if let Does::Drag(by) = hand.frame(now) {
            went.push(by);
        }
    }
    went
}

#[test]
fn it_glides_on_and_comes_to_rest() {
    for each in [16, 8] {
        let went = glides(each);
        assert!(went.is_sorted_by(|a, b| a > b), "{went:?}");
        let far: f64 = went.iter().sum();
        assert!((250.0..330.0).contains(&far), "{far} at {each} ms");
    }
    // Held still before it is let go, it stays.
    let mut hand = Hand::default();
    hand.down(1, (0.0, 0.0), 1.0);
    for at in 0..40 {
        hand.moves(1, (0.0, f64::from(at.min(20)) * 16.0));
        hand.frame(at as u64 * 16 * MS);
    }
    hand.up(1, false);
    assert!(!hand.is_busy());
    // One that came and went between two frames glides as well.
    let mut hand = Hand::default();
    hand.down(1, (0.0, 0.0), 1.0);
    hand.frame(0);
    hand.moves(1, (0.0, 20.0));
    assert_eq!(hand.moves(1, (0.0, 80.0)), Does::Drag(60.0));
    hand.up(1, false);
    assert!(matches!(hand.frame(50 * MS), Does::Drag(by) if by > 10.0));
    assert!(hand.is_busy());
}

#[test]
fn everything_has_its_place() {
    let mut room = Room {
        width: 1080,
        height: 2000,
        covered: [0, 80, 0, 130],
        scale: 2.625,
        strip: false,
    };
    assert!(!room.has_keyboard());
    assert_eq!(room.keys(), None);
    let without = room.lay((22, 50)).0;
    room.covered[3] = 900;
    room.strip = true;
    assert!(room.has_keyboard());
    let keys = room.keys().unwrap();
    assert_eq!(keys, [0, 1000, 1080, 100]);
    let (size, seen) = room.lay((22, 50));
    assert!(size.rows < without.rows);
    assert!(seen.top as u32 + u32::from(size.rows) * 50 <= keys[1]);
    let back = room.way_back();
    assert!(back[1] + back[3] < keys[1] && back[0] + back[2] < 1080);
    assert!(is_in(keys, (0.0, 1000.0)) && !is_in(keys, (0.0, 999.0)));
}

#[test]
fn the_row_of_keys() {
    let mut words = Vec::new();
    let is_bright = |key| key == strip::at(0.99, false) || key == strip::Extra::Control;
    strip::show(48, false, is_bright, &mut words);
    let words = String::from_utf8(words).unwrap();
    assert!(words.contains("\x1b[1;97m\x1b[20Gctrl"), "{words:?}");
    assert!(words.contains("\x1b[1;97m\x1b[45G\u{2192}"), "{words:?}");
    assert_eq!(strip::at(0.0, false), strip::Extra::Key("Escape", false));
    assert_eq!(
        strip::at(1.0, false),
        strip::Extra::Key("ArrowRight", false)
    );
    // A program that can hear has one more.
    assert_eq!(strip::at(1.0, true), strip::Extra::Speak);
    assert_eq!(
        strip::at(0.88, true),
        strip::Extra::Key("ArrowRight", false)
    );
}
