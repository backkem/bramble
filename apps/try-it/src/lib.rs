//! Try it: a line to write in, a button that sounds, and one that records three seconds and plays them back.
//!
//! What it is for is to hear and see that a host gives a view its keyboard, its speaker and its microphone
//! (decision 0112), and to show how little a view does for them. What stands in the line is [`Line`]'s, the letters
//! are [`letters`], the sound is [`bell`]; the picture and the component's face are in `view`, compiled for wasm only.

pub mod bell;
pub mod letters;
mod line;
#[cfg(all(target_arch = "wasm32", not(test)))]
mod view;

pub use line::Line;
