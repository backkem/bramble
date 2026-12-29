//! What never ends.

use core::time::Duration;

/// A turn that repeats for as long as it is given time: a voice's bars, a breathing mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cycle {
    period: Duration,
    /// Into this turn: less than the period, so that it is as exact after a day as at first.
    into: Duration,
}

impl Cycle {
    /// One turn every `period`, at its start. A period of nothing never turns.
    pub const fn new(period: Duration) -> Self {
        Cycle {
            period,
            into: Duration::ZERO,
        }
    }

    /// Lets time go by.
    pub fn step(&mut self, by: Duration) {
        let period = self.period.as_nanos();
        if let Some(into) = (self.into.as_nanos() + by.as_nanos()).checked_rem(period) {
            self.into = Duration::from_nanos_u128(into);
        }
    }

    /// How far into the turn, from 0 up to 1, for something that runs `offset` turns ahead.
    pub fn phase(&self, offset: f64) -> f64 {
        let period = self.period.as_secs_f64();
        let at = if period > 0.0 {
            self.into.as_secs_f64() / period + offset
        } else {
            offset
        };
        let part = at % 1.0;
        let part = if part < 0.0 { part + 1.0 } else { part };
        // A tiny negative part is rounded up to a whole turn: the start of the next.
        if part < 1.0 { part } else { 0.0 }
    }
}
