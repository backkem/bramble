//! Values that move: a [`Moving`] value goes to a target by a [`Motion`], and can be sent elsewhere
//! half way without a jump; a [`Cycle`] is for what never ends; a [`Fling`] is what goes on when a finger
//! lets it go, as fast as its [`Track`] says.
//!
//! There is no clock and nothing is drawn here: the caller says how much time went by.
//!
//! ```
//! use core::time::Duration;
//! use motion::{Motion, Moving, Progress, Spring};
//!
//! let quick = Motion::Spring(Spring::new(Duration::from_millis(300), 0.2));
//! let mut size = Moving::at(1.0);
//! size.go(0.9, quick);
//! while size.step(Duration::from_millis(16)) == Progress::Moving { /* draw size.value() */ }
//! assert_eq!(size.value(), 0.9);
//! ```
//!
//! # The law
//!
//! A value's place is worked out from where and how fast it set out and the whole time since, never
//! summed frame by frame. So `step(a)` then `step(b)` leaves exactly what `step(a + b)` leaves, to
//! the last bit, of a fling as of the others: a frame that is missed changes what is seen, and never where or when a value
//! arrives.

#![no_std]
#![forbid(unsafe_code)]

mod cycle;
mod fling;
mod lerp;
mod math;
mod motion;
mod moving;

pub use cycle::Cycle;
pub use fling::{Fling, Track};
pub use lerp::{Delta, Lerp};
pub use motion::{Ease, Motion, Spring};
pub use moving::{Moving, Progress};
