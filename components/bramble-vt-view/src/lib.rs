//! A terminal as a view: what a program writes, drawn, and what is typed to it.
//!
//! The terminal itself is `bramble-vt`, its letters are `bramble-glyphs`. [`Board`] knows what the GPU holds and gives it no more
//! than what differs; [`Keys`] says a key as a program expects it. The component's face and the GPU are in `view`, compiled
//! for wasm only.

mod board;
pub mod choice;
mod clip;
mod colour;
mod guess;
mod hand;
mod keys;
mod line;
mod reports;
mod room;
pub mod strip;
#[cfg(test)]
mod tests;
#[cfg(all(target_arch = "wasm32", not(test)))]
mod view;
pub mod voice;

pub use board::{Board, Glass, SETTING, SLOTS, Seen, TILES};
pub use choice::{By, Choice, Place};
pub use clip::copied;
pub use colour::Theme;
pub use guess::{Guess, Over};
pub use hand::{Does, Hand};
pub use keys::Keys;
pub use line::{Line, PADDING, paste};
pub use reports::{Act, Reports};
pub use room::{HISTORY, Room, is_in};
