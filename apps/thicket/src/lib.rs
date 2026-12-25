//! Thicket, a small game, and the first app that draws: a bramble creeps on by itself, its player steers
//! it to berries, each berry makes it longer, and touching itself or the edge ends the round.
//!
//! The rules are here, and know no clock, no input device and no drawing: the caller hands in the time,
//! the player's keys and pointer, the size of what it draws on and a seed, and draws what it reads back.
//! [`Play`] is the whole game; [`Round`] is one round without a player's hands. The picture and the
//! component's face, a view of the world `bramble:screen/graphical` (decision 0098), are in `view`,
//! compiled for wasm only.

mod play;
mod point;
mod rng;
mod round;
#[cfg(all(target_arch = "wasm32", not(test)))]
mod view;

#[cfg(test)]
mod tests;

pub use play::{Canvas, Play, Pointer, Touch};
pub use point::Point;
pub use round::{Berry, Eaten, End, Field, Joint, Phase, Round, Steer, sizes};
