//! Fireflies: a meadow by a lake at dusk, and a swarm of lights over it. Left alone they wander; a pointer
//! that moves or a finger that stays draws them near, and a tap or a quick stroke scatters them.
//!
//! How they move is here, and knows no clock, no input device and no drawing: the caller hands in the time,
//! the hands and keys of a person, the size of what it draws on and a seed, and draws what it reads back.
//! [`Meadow`] is all of it. The picture and the component's face, a view of the world
//! `bramble:screen/graphical` (decision 0098), are in `view`, compiled for wasm only.

mod lure;
mod meadow;
mod point;
mod rng;
#[cfg(all(target_arch = "wasm32", not(test)))]
mod view;

#[cfg(test)]
mod tests;

pub use lure::{Hand, Touch};
pub use meadow::{Canvas, LIGHTS, Meadow, Seen, Tint, Way};
pub use point::Point;
