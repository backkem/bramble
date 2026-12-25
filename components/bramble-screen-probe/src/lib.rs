//! A view that says all it hears and goes wrong when it is told to: the stand-in by which a host of
//! `bramble:screen` (`wit/screen/screen.wit`, decision 0098) is checked.
//!
//! It draws a dark blue ground and an orange triangle whose corners are at the middle of the top edge
//! and the two corners of the bottom one, and draws only when it is asked. It takes every key and all
//! scrolling, and says each thing it hears as its line of words. Four keys make it a view with a fault,
//! or with somewhere to go back from:
//!
//! - `KeyM` opens a menu that is not drawn: the next `back` closes it, and only the one after leads out.
//! - `KeyL` loses its device. It asks for another, as a view should.
//! - `KeyH` hangs in an endless loop; `KeyX` traps.

#[cfg(target_arch = "wasm32")]
mod component;
