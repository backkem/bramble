//! The ways to a target.

use core::time::Duration;

use crate::lerp::Delta;
use crate::math::{decay, sin_cos, sqrt};

/// How a value goes to its target.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Motion {
    /// It is there at once: motion switched off.
    Still,
    /// As a weight on a spring: for what is touched, since it can be sent elsewhere at any time.
    Spring(Spring),
    /// In a set time, without ever passing the target: for a colour.
    Ease(Ease),
}

/// A spring: how fast it answers, and how much it overshoots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    response: Duration,
    bounce: f32,
}

impl Spring {
    /// A spring that is most of the way there after about half of `response`. `bounce` is 0 for
    /// none, and up to 0.9 for a spring that swings many times (what is outside is brought in).
    pub const fn new(response: Duration, bounce: f32) -> Self {
        // Not `clamp`, which passes NaN on: anything that is not above zero is no bounce.
        let bounce = if bounce > 0.9 {
            0.9
        } else if bounce > 0.0 {
            bounce
        } else {
            0.0
        };
        Spring { response, bounce }
    }
}

/// A set time from standing to standing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ease {
    time: Duration,
}

impl Ease {
    /// There after `time`: slowly off, and slowly in. Sent out with a velocity, it starts at that
    /// velocity.
    pub const fn new(time: Duration) -> Self {
        Ease { time }
    }
}

/// Where a journey is: how far still to go (away from the target) and how fast, or arrived.
pub(crate) enum Leg<D> {
    Under { off: D, speed: D },
    Arrived,
}

impl Motion {
    /// The journey that set out `off` from its target at `speed`, `after` that. It has arrived when
    /// it is, and stays, less than `near` from the target.
    pub(crate) fn leg<D: Delta>(self, off: D, speed: D, after: Duration, near: f64) -> Leg<D> {
        match self {
            Motion::Still => Leg::Arrived,
            Motion::Spring(spring) => spring.leg(off, speed, after.as_secs_f64(), near),
            Motion::Ease(ease) => ease.leg(off, speed, after),
        }
    }
}

impl Spring {
    fn leg<D: Delta>(self, off: D, speed: D, t: f64, near: f64) -> Leg<D> {
        let response = self.response.as_secs_f64();
        if response <= 0.0 {
            return Leg::Arrived;
        }
        // The spring's own pulse, and how much of it damping takes (1: it only just does not swing).
        let pulse = core::f64::consts::TAU / response;
        let damping = 1.0 - f64::from(self.bounce);
        let fall = damping * pulse;
        // `speed + fall * off`: what both forms below are written with.
        let push = speed.mix(1.0, off, fall);
        // Under a hundredth of a bounce the swing takes longer than the fall: no bounce at all.
        if self.bounce < 0.01 {
            // off(t) = (off + push t) e^(-pulse t), with damping 1.
            let push = speed.mix(1.0, off, pulse);
            let fallen = decay(-pulse * t);
            // It may first go further off (by push / (e pulse) at most, at 1 / pulse), then only
            // comes nearer: that bound first, and after it what is left.
            let most = off.size() + push.size() / (core::f64::consts::E * pulse);
            let left = (off.size() + push.size() * t) * fallen;
            if most < near || (t * pulse >= 1.0 && left < near) {
                return Leg::Arrived;
            }
            return Leg::Under {
                off: off.mix(fallen, push, t * fallen),
                speed: speed.mix(fallen, push, -pulse * t * fallen),
            };
        }
        let swing = pulse * sqrt(1.0 - damping * damping);
        let fallen = decay(-fall * t);
        // The swing's reach only shrinks, so what has arrived would never have left again.
        if (off.size() + push.size() / swing) * fallen < near {
            return Leg::Arrived;
        }
        let (sin, cos) = sin_cos(swing * t);
        let back = off.mix(pulse * pulse / swing, speed, fall / swing);
        Leg::Under {
            off: off.mix(fallen * cos, push, fallen * sin / swing),
            speed: speed.mix(fallen * cos, back, -fallen * sin),
        }
    }
}

impl Ease {
    fn leg<D: Delta>(self, off: D, speed: D, after: Duration) -> Leg<D> {
        if after >= self.time {
            return Leg::Arrived;
        }
        // The cubic that starts at `off` with `speed` and ends at nothing with none.
        let time = self.time.as_secs_f64();
        let s = after.as_secs_f64() / time;
        let (s2, s3) = (s * s, s * s * s);
        Leg::Under {
            off: off.mix(2.0 * s3 - 3.0 * s2 + 1.0, speed, (s3 - 2.0 * s2 + s) * time),
            speed: off.mix((6.0 * s2 - 6.0 * s) / time, speed, 3.0 * s2 - 4.0 * s + 1.0),
        }
    }
}
