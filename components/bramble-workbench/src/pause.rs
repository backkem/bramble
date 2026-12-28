//! Whether what runs at the workbench could be stopped now without ending something in its middle.
//!
//! A box on a phone stops soon after its owner looks elsewhere, since its system would freeze it. A program that waits for
//! its person loses nothing by that: its home is saved. One that computes, or that is in the middle of a word with
//! somebody elsewhere, would lose that. What it does not tell apart is a connection that is held open for nothing.

/// Over how long what is computed is counted.
const OVER: u64 = 10_000;
/// So many instructions a second are no work: a prompt that blinks, a timer that looks at a file.
const LITTLE: u64 = 30_000_000;

/// How it was with it in the last seconds.
#[derive(Debug, Default)]
pub struct Pause {
    /// When it was looked at, in milliseconds, and how many instructions had been computed by then, the oldest first.
    seen: std::collections::VecDeque<(u64, u64)>,
    /// Whether it was in a pause, once that was known.
    was: Option<bool>,
}

impl Pause {
    /// It is `now`, `computed` instructions are, and there is a connection to somewhere else or not. Whether it is in a
    /// pause, if that is news.
    pub fn looks(&mut self, now: u64, computed: u64, connected: bool) -> Option<bool> {
        self.seen.push_back((now, computed));
        // The newest of those that are long enough ago is what is counted from.
        while (self.seen.get(1)).is_some_and(|(at, _)| now.saturating_sub(*at) >= OVER) {
            self.seen.pop_front();
        }
        let (since, had) = *self.seen.front()?;
        let time = now.saturating_sub(since);
        let count = computed.saturating_sub(had);
        let little = count <= LITTLE.saturating_mul(time) / 1000;
        // What has not been seen for long enough may have been at work.
        let pauses = time >= OVER && little && !connected;
        (self.was.replace(pauses) != Some(pauses)).then_some(pauses)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_pauses_once_it_has_done_little_for_long_enough() {
        let mut pause = Pause::default();
        let mut computed = 0;
        let mut told = Vec::new();
        for second in 0..60 {
            computed += match second {
                // It starts, waits, and then does something short.
                0..5 => 400_000_000,
                30 => 2_000_000_000,
                _ => 1_000_000,
            };
            if let Some(pauses) = pause.looks(second * 1000, computed, false) {
                told.push((second, pauses));
            }
        }
        assert_eq!(told, [(0, false), (14, true), (30, false), (40, true)]);
    }

    #[test]
    fn a_connection_keeps_it_from_that() {
        let mut pause = Pause::default();
        let mut looks = |second: u64, connected| pause.looks(second * 1000, 0, connected);
        assert_eq!(looks(0, true), Some(false));
        assert_eq!(looks(20, true), None);
        assert_eq!(looks(21, false), Some(true));
        assert_eq!(looks(22, true), Some(false));
    }

    #[test]
    fn a_look_after_a_long_time_counts_all_of_it() {
        let mut pause = Pause::default();
        pause.looks(0, 0, false);
        // The device was not run for an hour, or its look at the home took that long.
        assert_eq!(pause.looks(3_600_000, 5_000_000_000, false), Some(true));
        // Another machine began to count anew.
        assert_eq!(pause.looks(3_601_000, 0, false), None);
    }
}
