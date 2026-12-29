//! What goes on when a finger lets it go: how fast the finger was, and how far that carries.
//!
//! Both are Android's own, so that a list here stops where one of Android's would: the speed is
//! `VelocityTracker`'s (its `LSQ2`, the default for a finger), the way of it `OverScroller`'s.
//!
//! This file is a rewriting in Rust, changed, of parts of the Android Open Source Project's
//! `libs/input/VelocityTracker.cpp` in `frameworks/native` (Copyright 2012 The Android Open Source
//! Project; `core/java/android/view/VelocityTracker.java` in `frameworks/base`, 2006, is its way in from
//! Java) and `core/java/android/widget/OverScroller.java` in `frameworks/base` (Copyright 2010 The
//! Android Open Source Project), both under the Apache License, Version 2.0
//! (<http://www.apache.org/licenses/LICENSE-2.0>). Changed: in logical pixels and `f64`, with no clock and
//! no state of a scroller; the fall solved where Android reads it off a table of a hundred places; one
//! line of places a tracker.

use core::time::Duration;

use crate::math::pow;
use crate::moving::Progress;

/// A finger that was still for so long before it was lifted had stopped.
const STOPPED: Duration = Duration::from_millis(40);
/// What is older than this says nothing of how fast a finger is.
const LATELY: Duration = Duration::from_millis(100);
/// How many places are kept.
const MOST: usize = 20;

/// Where a finger was lately, along one line, and from it how fast it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Track {
    /// The first `len` are the places, the latest last.
    places: [(Duration, f64); MOST],
    len: usize,
}

impl Track {
    /// Nowhere yet.
    pub const fn new() -> Self {
        Track {
            places: [(Duration::ZERO, 0.0); MOST],
            len: 0,
        }
    }

    /// The finger was at `place`, `at` by any clock that does not go back.
    pub fn add(&mut self, at: Duration, place: f64) {
        let known = &self.places[..self.len];
        let gone = match known.last() {
            Some((last, _)) if at.saturating_sub(*last) > STOPPED => self.len,
            _ => {
                let old = known
                    .iter()
                    .take_while(|(then, _)| at.saturating_sub(*then) > LATELY)
                    .count();
                old.max((self.len + 1).saturating_sub(MOST))
            }
        };
        self.places.copy_within(gone..self.len, 0);
        self.len -= gone;
        self.places[self.len] = (at, place);
        self.len += 1;
    }

    /// How fast it is when it is lifted, `at` by the same clock: places a second, none if it had
    /// stopped before.
    pub fn speed(&self, at: Duration) -> f64 {
        let known = &self.places[..self.len];
        let Some(&(last, here)) = known.last() else {
            return 0.0;
        };
        if at.saturating_sub(last) > STOPPED {
            return 0.0;
        }
        // The parabola nearest to the places, as x its time before the last, as y its distance from
        // there; the speed is its slope at the last.
        let n = known.len() as f64;
        let (mut x1, mut x2, mut x3, mut x4) = (0.0, 0.0, 0.0, 0.0);
        let (mut y, mut xy, mut x2y) = (0.0, 0.0, 0.0);
        for (then, place) in known {
            let x = -last.saturating_sub(*then).as_secs_f64();
            let off = place - here;
            x1 += x;
            x2 += x * x;
            x3 += x * x * x;
            x4 += x * x * x * x;
            y += off;
            xy += x * off;
            x2y += x * x * off;
        }
        let sxx = x2 - x1 * x1 / n;
        let sxy = xy - x1 * y / n;
        let sxx2 = x3 - x1 * x2 / n;
        let sx2y = x2y - x2 * y / n;
        let sx2x2 = x4 - x2 * x2 / n;
        let bend = sxx * sx2x2 - sxx2 * sxx2;
        if sxx <= 0.0 {
            // All at one time.
            0.0
        } else if bend <= 1e-9 * sxx * sx2x2 {
            // At two times: a line.
            sxy / sxx
        } else {
            (sxy * sx2x2 - sx2y * sxx2) / bend
        }
    }
}

/// What rolls on by itself after a finger let it go, slower and slower, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fling {
    /// How far it goes in all; below zero, the other way.
    way: f64,
    lasts: Duration,
    after: Duration,
}

impl Fling {
    /// A finger slower than this, in logical pixels a second, puts a thing down.
    pub const LEAST: f64 = 50.0;
    /// However fast the finger, it goes no faster than this.
    pub const MOST: f64 = 8000.0;

    /// Let go at `speed`, in logical pixels a second.
    pub fn new(speed: f64) -> Self {
        /// Gravity, in logical pixels (160 to an inch) for each second squared, times how the
        /// ground holds it, and a factor for the feel of it: `OverScroller`'s numbers.
        const HOLD: f64 = 9.80665 * 39.37 * 160.0 * 0.84 * 0.015;
        const INFLEXION: f64 = 0.35;
        /// ln 0.78 / ln 0.9.
        const RATE: f64 = 2.358_201_815_880_045;
        let fast = speed.abs().min(Self::MOST);
        if speed.is_nan() || fast < Self::LEAST {
            return Fling {
                way: 0.0,
                lasts: Duration::ZERO,
                after: Duration::ZERO,
            };
        }
        let pull = INFLEXION * fast / HOLD;
        Fling {
            way: (HOLD * pow(pull, RATE / (RATE - 1.0))).copysign(speed),
            lasts: Duration::from_secs_f64(pow(pull, 1.0 / (RATE - 1.0))),
            after: Duration::ZERO,
        }
    }

    /// Lets time go by. It is at rest when what is left of its way is not seen, which is some time
    /// before the whole of it is over.
    pub fn step(&mut self, by: Duration) -> Progress {
        self.after = self.after.saturating_add(by);
        self.progress()
    }

    /// Whether it still goes on.
    pub fn progress(&self) -> Progress {
        const SEEN: f64 = 0.2;
        if (self.way - self.gone()).abs() > SEEN {
            Progress::Moving
        } else {
            Progress::Rest
        }
    }

    /// How far it has gone from where it was let go.
    pub fn gone(&self) -> f64 {
        if self.after >= self.lasts {
            return self.way;
        }
        let t = self.after.as_secs_f64() / self.lasts.as_secs_f64();
        self.way * part(t)
    }

    /// How far it goes in all.
    pub fn way(&self) -> f64 {
        self.way
    }

    /// How long it goes in all.
    pub fn lasts(&self) -> Duration {
        self.lasts
    }
}

/// Which part of its way is gone when the part `t` of its time is, both from 0 to 1.
fn part(t: f64) -> f64 {
    // A curve through (0, 0) and (1, 1) by two points between, one way for the time and one for the
    // place. Android keeps a hundred places of it and goes straight between them.
    let curve = |x: f64, a: f64, b: f64| 3.0 * x * (1.0 - x) * ((1.0 - x) * a + x * b) + x * x * x;
    let (mut low, mut high) = (0.0, 1.0);
    // Forty halvings: past what any screen shows.
    for _ in 0..40 {
        let x = 0.5 * (low + high);
        if curve(x, 0.175, 0.35) > t {
            high = x;
        } else {
            low = x;
        }
    }
    curve(0.5 * (low + high), 0.5, 1.0)
}
