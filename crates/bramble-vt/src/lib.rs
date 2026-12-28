//! What a terminal's bytes make of its screen: text and escape sequences in, cut anywhere, and a grid of cells
//! out, for whoever draws it.
//!
//! A [`Cell`] is four bytes: a number for what stands in it and a number for how it looks ([`Glyphs`], [`Styles`]),
//! so that the grid's own bytes can go to a GPU as they are. The screen and what scrolled out of it are one ring:
//! scrolling moves its beginning and copies nothing. What changed is known by the piece ([`Terminal::take_changes`]).
//!
//! ```
//! use bramble_vt::{Outside, Size, Terminal};
//!
//! struct Nobody;
//! impl Outside for Nobody {
//!     fn answer(&mut self, _bytes: &[u8]) {}
//! }
//!
//! let mut terminal = Terminal::new(Size { columns: 20, rows: 4 }, 100);
//! terminal.read(b"one\r\n\x1b[31mtwo", &mut Nobody);
//! let mut row = String::new();
//! for cell in terminal.line(0, 1) {
//!     terminal.text(*cell, |c| row.push(c));
//! }
//! assert_eq!(row.trim_end(), "two");
//! assert_eq!(terminal.cursor(), (3, 1));
//! ```
//!
//! What sequences mean is as in xterm, and where that leaves a choice as in xterm.js, against which it is checked. How
//! wide a character is, is Unicode's word (`unicode-width`), one character at a time.
//!
//! The crate is sans-IO: no clock and no randomness, and it takes memory when a terminal is made or resized, never
//! while it reads.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(test)]
extern crate std;

mod args;
mod cell;
mod glyph;
mod grid;
mod index;
mod modes;
mod sequence;
mod style;
mod terminal;
mod utf8;

pub use cell::{Cell, cell, glyph, style};
pub use glyph::{Glyph, Glyphs};
pub use modes::{Modes, Mouse, Shape};
pub use style::{Colour, Marks, Said, Style, Styles};
pub use terminal::{Outside, Size, Terminal};
