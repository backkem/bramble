//! A value on its way.

use core::time::Duration;

use crate::lerp::{Delta, Lerp};
use crate::motion::{Leg, Motion};

/// Whether a value is still on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "a value at rest needs no further frame"]
pub enum Progress {
    /// It moves: another step is wanted.
    Moving,
    /// It is at its target, and stays.
    Rest,
}

/// A value, how fast it changes, and where it is going.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moving<T: Lerp> {
    target: T,
    /// The journey under way: how it goes, where it set out from the target and how fast, and how
    /// long ago. None at rest.
    journey: Option<Journey<T::Delta>>,
    /// Where it is, and how fast.
    value: T,
    velocity: T::Delta,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Journey<D> {
    motion: Motion,
    off: D,
    speed: D,
    after: Duration,
}

impl<T: Lerp> Moving<T> {
    /// How near a target counts as there, in the value's own units. A value is best kept at about
    /// one (a part of its size, a colour's channel): a thousandth of it is not seen.
    pub const REST: f64 = 1.0 / 1024.0;

    /// A value at rest.
    pub fn at(value: T) -> Self {
        Moving {
            target: value,
            journey: None,
            value,
            velocity: T::Delta::ZERO,
        }
    }

    /// Sends it to `target`, from where it is and as fast as it is going. Sent [`Motion::Still`],
    /// it is there.
    pub fn go(&mut self, target: T, motion: Motion) {
        self.target = target;
        self.journey = Some(Journey {
            motion,
            off: self.value.since(target),
            speed: self.velocity,
            after: Duration::ZERO,
        });
        let _ = self.step(Duration::ZERO);
    }

    /// Lets time go by.
    pub fn step(&mut self, by: Duration) -> Progress {
        let Some(journey) = &mut self.journey else {
            return Progress::Rest;
        };
        journey.after = journey.after.saturating_add(by);
        match journey
            .motion
            .leg(journey.off, journey.speed, journey.after, Self::REST)
        {
            Leg::Arrived => {
                self.finish();
                Progress::Rest
            }
            Leg::Under { off, speed } => {
                self.value = self.target.moved(off);
                self.velocity = speed;
                Progress::Moving
            }
        }
    }

    /// Where it is.
    pub fn value(&self) -> T {
        self.value
    }

    /// How fast it changes: the difference a second would make.
    pub fn velocity(&self) -> T::Delta {
        self.velocity
    }

    /// Where it is going, or is.
    pub fn target(&self) -> T {
        self.target
    }

    /// Whether it is on its way.
    pub fn progress(&self) -> Progress {
        match self.journey {
            Some(_) => Progress::Moving,
            None => Progress::Rest,
        }
    }

    /// Puts it at its target, at rest.
    pub fn finish(&mut self) {
        *self = Moving::at(self.target);
    }
}
