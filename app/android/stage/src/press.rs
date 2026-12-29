//! A finger that came down alone and stays where it did: a long press, once it has for long enough.

use std::time::Instant;

/// How far a finger may move and still be one that stays, in logical pixels: Android's own number.
pub const STAYS: f64 = 8.0;

/// The last finger that came down.
#[derive(Debug, Default)]
pub struct Press {
    /// Counts them, so that an earlier one is not taken for this.
    number: u64,
    /// Where, as long as it stays there and is alone.
    at: Option<(f64, f64)>,
    since: Option<Instant>,
}

impl Press {
    /// A finger came down at `at`. With another there already neither is a press.
    pub fn down(&mut self, alone: bool, at: (f64, f64), now: Instant) {
        self.number += 1;
        self.at = alone.then_some(at);
        self.since = Some(now);
    }

    /// It is at `to` now, and may be `far` from where it was.
    pub fn moves(&mut self, to: (f64, f64), far: f64) {
        self.at = self.at.filter(|at| (to.0 - at.0).hypot(to.1 - at.1) <= far);
    }

    /// It was lifted, or taken away.
    pub fn ends(&mut self) {
        self.at = None;
    }

    /// Its number and since when it is there, if it is `on` what is meant. Each press says so once.
    pub fn told(&mut self, on: impl FnOnce((f64, f64)) -> bool) -> Option<(u64, Instant)> {
        self.at.filter(|at| on(*at))?;
        self.since.take().map(|since| (self.number, since))
    }

    /// Whether the press of this number is still there.
    pub fn is(&self, number: u64) -> bool {
        self.number == number && self.at.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: (f64, f64) = (100.0, 200.0);

    fn pressed() -> (Press, u64) {
        let mut press = Press::default();
        press.down(true, HERE, Instant::now());
        let (number, _) = press.told(|at| at == HERE).unwrap();
        (press, number)
    }

    #[test]
    fn one_that_stays_is_a_press_told_once() {
        let (mut press, number) = pressed();
        press.moves((103.0, 204.0), 8.0);
        assert!(press.is(number));
        assert!(press.told(|_| true).is_none());
    }

    #[test]
    fn one_that_moves_is_none_even_if_it_comes_back() {
        let (mut press, number) = pressed();
        press.moves((100.0, 209.0), 8.0);
        press.moves(HERE, 8.0);
        assert!(!press.is(number));
    }

    #[test]
    fn a_second_finger_ends_it_and_is_none_itself() {
        let (mut press, number) = pressed();
        press.down(false, (300.0, 200.0), Instant::now());
        assert!(!press.is(number));
        assert!(press.told(|_| true).is_none());
    }

    #[test]
    fn the_next_is_another() {
        let (mut press, number) = pressed();
        press.ends();
        assert!(!press.is(number));
        press.down(true, HERE, Instant::now());
        assert!(!press.is(number));
        // Beside what is meant it is told of to nobody, and may be yet, once that lies there.
        assert!(press.told(|_| false).is_none());
        assert!(press.told(|_| true).is_some());
    }
}
