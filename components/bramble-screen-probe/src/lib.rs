//! A view that says all it hears and goes wrong when it is told to: the stand-in by which a host of
//! `bramble:screen` (`wit/screen/screen.wit`, decision 0098) is checked.
//!
//! It draws a dark blue ground and an orange triangle whose corners are at the middle of the top edge
//! and the two corners of the bottom one, and draws only when it is asked. It takes every key and all
//! scrolling, and says each thing it hears as its line of words. Keys make it a view that keeps
//! something, that takes text, sounds or hears, one with a fault, or one with somewhere to go back from:
//!
//! - `KeyM` opens a menu that is not drawn: the next `back` closes it, and only the one after leads out.
//! - `KeyK` counts in the store a view is given (decision 0107) how often it was pressed, and says so;
//!   `KeyO` asks for another store and for more room than there is.
//! - `KeyT` has the person write in a field of one line, `KeyG` of several, `KeyJ` a password (decision 0112);
//!   it says each word it hears and what then stands there. `KeyU` puts it in capitals by itself, `KeyY` copies it,
//!   `KeyV` pastes, `KeyE` leaves it.
//! - `KeyS` begins a sound whose every sample says which it is, a tenth of a second long, and leaves it open;
//!   `KeyZ` gives it a second tenth and its end. `KeyR` hears half a second of the microphone and says what it was.
//!   `KeyQ` hears until the microphone is closed for it.
//! - `KeyL` loses its device. It asks for another, as a view should.
//! - `KeyH` hangs in an endless loop; `KeyX` traps.
//! - `KeyP` gives the GPU a bind group layout whose buffer is bound with a least size of nought, which
//!   the standard allows and some host may not bear.

#[cfg(target_arch = "wasm32")]
mod component;
