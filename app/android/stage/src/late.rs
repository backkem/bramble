//! When to begin a picture: as late as it may be and still go the way it would have gone from the start, so that what
//! a finger does until then is in it. A way is a deadline, by which the picture must be drawn, and the moment it is then
//! expected on the screen; Android says which there are. All in nanoseconds of the system's clock.

use std::fmt::Write as _;

/// What the GPU has yet to do when a picture is handed over, and what the wait itself may be out by. Neither is
/// measured here.
const MARGIN: u64 = 4_000_000;
/// How long before the next signal a picture is to be handed over.
const BEFORE: u64 = 1_000_000;

/// How long to wait from `now` before a picture is begun, and when it is then expected on the screen. It is for this
/// `signal`, takes the app so long to hand over (`takes`), and goes by the first of its `ways` that it can still go.
/// It is handed over before the next signal all the same: that one would have to be let go by, and there would be half
/// as many. None, if it can go none of them.
pub fn taken(signal: u64, now: u64, takes: u64, ways: &[(u64, u64)]) -> Option<(u64, u64)> {
    let ready = now + takes + MARGIN;
    let (deadline, shown) = ways.iter().find(|(deadline, _)| *deadline >= ready)?;
    let next = match ways {
        [first, second, ..] => signal + second.1.saturating_sub(first.1),
        // It is not said when that is.
        _ => 0,
    };
    let room = next.saturating_sub(now + takes + BEFORE);
    Some((room.min(deadline - ready), *shown))
}

/// How long pictures take, after one more that `took` so long: the longest, which is forgotten by and by. The first of
/// a view is not to be told of, which has all the GPU's programs made.
pub fn takes(before: u64, took: u64) -> u64 {
    took.max(before - before / 64)
}

/// A signal's ways in words: ms from it to the deadline and to the screen.
pub fn told(signal: u64, ways: &[(u64, u64)]) -> String {
    let mut text = String::from("a signal's ways, ms to be handed over by / to the screen:");
    let ms = |at: u64| at.wrapping_sub(signal).cast_signed() as f64 / 1e6;
    for (deadline, shown) in ways {
        let _ = write!(text, " {:.1}/{:.1}", ms(*deadline), ms(*shown));
    }
    if ways.is_empty() {
        text += " none said";
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    /// A display of 120 signals a second, as one phone might say it.
    const WAYS: [(u64, u64); 3] = [
        (105 * MS, 115 * MS),
        (113 * MS, 123 * MS),
        (121 * MS, 131 * MS),
    ];

    #[test]
    fn a_wait_makes_no_picture_later() {
        let taken = |now, takes| taken(100 * MS, now, takes, &WAYS);
        // Begun at 100, one of 2 ms has 4 for the GPU at 106: too late for the first way. By the second it could wait
        // 7, and waits 5, so that it is handed over before the next signal, at 108.
        assert_eq!(taken(100 * MS, 2 * MS), Some((5 * MS, 123 * MS)));
        assert_eq!(taken(100 * MS, MS), Some((0, 115 * MS)));
        assert_eq!(taken(120 * MS, 2 * MS), None);
        for now in (100 * MS..101 * MS).step_by(99_730) {
            for takes in [0, MS, 3 * MS, 9 * MS] {
                let (wait, shown) = taken(now, takes).unwrap();
                assert_eq!(taken(now + wait, takes), Some((0, shown)));
                assert!(wait == 0 || now + wait + takes < 108 * MS);
            }
        }
    }

    #[test]
    fn one_that_takes_longer_than_a_signal_is_begun_at_once() {
        for takes in [8 * MS, 15 * MS, 21 * MS - MARGIN] {
            assert_eq!(taken(100 * MS, 100 * MS, takes, &WAYS).unwrap().0, 0);
        }
        // And one that nobody says the next signal of.
        assert_eq!(
            taken(100 * MS, 100 * MS, 2 * MS, &WAYS[1..2]),
            Some((0, 123 * MS))
        );
    }

    #[test]
    fn a_slow_picture_is_reckoned_with_for_a_while() {
        assert_eq!(takes(0, 3 * MS), 3 * MS);
        let after = |n| (0..n).fold(9 * MS, |before, _| takes(before, 2 * MS));
        assert!(after(10) > 7 * MS);
        assert_eq!(after(200), 2 * MS);
    }

    #[test]
    fn the_ways_are_told() {
        assert_eq!(
            told(100 * MS, &WAYS[..2]),
            "a signal's ways, ms to be handed over by / to the screen: 5.0/15.0 13.0/23.0"
        );
        assert!(told(0, &[]).ends_with("none said"));
    }
}
