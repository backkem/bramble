//! The box's wall clock kept up with the machine's (wasmnet's wall step, `docs/wasmnet-needs.md`,
//! ask 76).
//!
//! The pacer runs virtual time by `Instant`, which on Linux, Android and macOS does not count a
//! sleep: after one, every device's wall clock is behind by the sleep. At each step, before it hands
//! the devices anything, the pacer compares the machine's wall clock with the box's at the step's
//! instant, two absolute readings, and [`Watch::at`] says what to do:
//!
//! - **behind by more than [`THRESHOLD`]**: a wall step for the whole difference (wasmnet's
//!   `Op::WallStep`, at the instant after the network's now, so before the step's inputs and
//!   timers), said in one line;
//! - **ahead by more than the threshold** (the machine's clock was set back): nothing, since the
//!   box's clock never goes back; said in one line when it begins and when the difference moves by
//!   more than the threshold, and once when it ends;
//! - **unread** (the machine's clock is before the Unix epoch): nothing, said once until it is
//!   read again;
//! - **otherwise**: nothing.
//!
//! The differences are of absolute readings, never of the last step, so small ones do not add up:
//! the box's wall clock is never more than the threshold behind at the start of a step. Ahead, it
//! stays as far ahead as the machine's clock was set back, until a restart reads the epoch again.

use std::time::Duration;

/// The machine's wall clock, since the Unix epoch; `None` for one before it.
pub(crate) fn system() -> Option<Duration> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
}

/// How far the two clocks may be apart before a step is taken or the box says it is ahead.
pub(crate) const THRESHOLD: Duration = Duration::from_secs(2);

/// What the pacer remembers between steps: how far ahead it last said the box's clock was, and
/// whether it said that the machine's could not be read.
#[derive(Default)]
pub(crate) struct Watch {
    said_ahead: Option<Duration>,
    said_unread: bool,
}

/// What one comparison asks of the pacer.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Seen {
    /// A wall step to place before the step's inputs.
    pub(crate) step: Option<Duration>,
    /// A line for the console.
    pub(crate) line: Option<String>,
}

impl Watch {
    /// Compares the machine's wall clock (`real`) with the box's at the step's instant (`boxes`),
    /// both since the Unix epoch. A machine's clock that cannot be read (`None`: before the epoch)
    /// is said once, until it can be read again, and moves nothing.
    pub(crate) fn at(&mut self, real: Option<Duration>, boxes: Duration) -> Seen {
        let Some(real) = real else {
            let first = !std::mem::replace(&mut self.said_unread, true);
            return Seen {
                step: None,
                line: first.then(|| {
                    "host clock-unread reason=\"the machine's wall clock is before the Unix epoch: \
                     no step is taken\""
                        .to_owned()
                }),
            };
        };
        self.said_unread = false;
        if let Some(by) = real.checked_sub(boxes).filter(|by| *by > THRESHOLD) {
            self.said_ahead = None;
            return Seen {
                step: Some(by),
                line: Some(format!(
                    "host clock-stepped by-ms={} wall-ms={}",
                    by.as_millis(),
                    real.as_millis()
                )),
            };
        }
        match boxes.checked_sub(real).filter(|by| *by > THRESHOLD) {
            Some(ahead) => {
                let moved = self
                    .said_ahead
                    .is_none_or(|said| said.abs_diff(ahead) > THRESHOLD);
                if !moved {
                    return Seen::default();
                }
                self.said_ahead = Some(ahead);
                Seen {
                    step: None,
                    line: Some(format!(
                        "host clock-ahead by-ms={} reason=\"the machine's clock is behind the box's, \
                         which never goes back: a restart reads it again\"",
                        ahead.as_millis()
                    )),
                }
            }
            None => Seen {
                step: None,
                line: self
                    .said_ahead
                    .take()
                    .map(|_| "host clock-in-step".to_owned()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    /// A machine's clocks played step by step: the box's wall clock moves by what virtual time
    /// moves plus every step taken, the machine's by what it reads.
    #[test]
    fn a_sleep_is_stepped_over_and_a_clock_set_back_is_said_once() {
        let epoch = Duration::from_secs(1_800_000_000);
        let mut watch = Watch::default();
        let mut boxes = epoch;
        let mut real = epoch;
        let mut steps = Vec::new();
        let mut lines = Vec::new();
        // (virtual time moves, the machine's clock moves): a second at a time, then an hour's
        // sleep virtual time does not see, small drifts, a clock set back a day and run on.
        let mut play = |dv: Duration, dr: Duration, real_back: Duration| {
            boxes += dv;
            real = real + dr - real_back;
            let seen = watch.at(Some(real), boxes);
            if let Some(by) = seen.step {
                boxes += by;
                steps.push(by.as_millis());
            }
            lines.extend(seen.line);
        };
        play(S, S, Duration::ZERO);
        play(S, S, Duration::ZERO);
        // The sleep: the machine's clock on by an hour, virtual time by a second.
        play(S, 3601 * S, Duration::ZERO);
        // The machine's clock running 0.6 s a step faster: 0.6, 1.2 and 1.8 s behind are no step,
        // and at 2.4 s one step takes all of it, measured from the two clocks and not from the
        // last step.
        for _ in 0..4 {
            play(S, S + Duration::from_millis(600), Duration::ZERO);
        }
        play(S, S, Duration::ZERO);
        // The machine's clock set back a day, and running on: said once, not at every step.
        play(S, S, 86_400 * S);
        play(S, S, Duration::ZERO);
        play(S, S, Duration::ZERO);
        // Set back 3 s more: the difference moved past the threshold, said again.
        play(S, S, 3 * S);
        // Set forward again to the box's clock: the end said once.
        play(S, S + 86_403 * S, Duration::ZERO);
        play(S, S, Duration::ZERO);
        assert_eq!(steps, [3_600_000, 2_400]);
        assert_eq!(
            lines,
            [
                format!(
                    "host clock-stepped by-ms=3600000 wall-ms={}",
                    (epoch + 3603 * S).as_millis()
                ),
                format!(
                    "host clock-stepped by-ms=2400 wall-ms={}",
                    (epoch + 3609 * S + Duration::from_millis(400)).as_millis()
                ),
                "host clock-ahead by-ms=86400000 reason=\"the machine's clock is behind the \
                 box's, which never goes back: a restart reads it again\""
                    .to_owned(),
                "host clock-ahead by-ms=86403000 reason=\"the machine's clock is behind the \
                 box's, which never goes back: a restart reads it again\""
                    .to_owned(),
                "host clock-in-step".to_owned(),
            ]
        );
    }

    /// A machine's clock before the epoch is said once and moves nothing, however far the box's
    /// clock is from anything; read again, the comparison goes on as before.
    #[test]
    fn a_clock_that_cannot_be_read_is_said_once_and_never_a_step() {
        let t = Duration::from_secs(1_800_000_000);
        let mut watch = Watch::default();
        let first = watch.at(None, t);
        assert_eq!(first.step, None);
        assert!(
            first
                .line
                .is_some_and(|l| l.starts_with("host clock-unread "))
        );
        assert_eq!(watch.at(None, t + S), Seen::default());
        assert_eq!(watch.at(None, Duration::ZERO), Seen::default());
        // Read again: in step, nothing said; then a sleep, stepped as ever.
        assert_eq!(watch.at(Some(t + 2 * S), t + 2 * S), Seen::default());
        assert_eq!(watch.at(Some(t + 100 * S), t + 3 * S).step, Some(97 * S));
        // Unread again: said again, once.
        assert!(watch.at(None, t + 100 * S).line.is_some());
        assert_eq!(watch.at(None, t + 101 * S), Seen::default());
    }

    #[test]
    fn at_the_threshold_nothing_is_done() {
        let t = Duration::from_secs(1_800_000_000);
        let mut watch = Watch::default();
        assert_eq!(watch.at(Some(t + THRESHOLD), t), Seen::default());
        assert_eq!(watch.at(Some(t), t + THRESHOLD), Seen::default());
        assert_eq!(
            watch
                .at(Some(t + THRESHOLD + Duration::from_millis(1)), t)
                .step,
            Some(THRESHOLD + Duration::from_millis(1))
        );
    }
}
