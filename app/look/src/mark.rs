//! How an app of the mesh is drawn ([`Mark`]).

use masonry::peniko::Color;

use crate::art::{self, Art};
use crate::{Theme, Tint};

/// How an app is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Notes on a board.
    Board,
    /// A page written on.
    Page,
}

impl Mark {
    /// Its drawing, and its colour.
    pub fn drawn(self, t: &Theme) -> (Art, Tint) {
        let of = |day: [u8; 3], night: [u8; 3], ink: Color| {
            let [r, g, b] = if t.night { night } else { day };
            Tint {
                ground: Color::from_rgb8(r, g, b),
                ink,
            }
        };
        let (dark, white) = (Color::from_rgb8(0x15, 0x16, 0x1A), Color::WHITE);
        match self {
            Mark::Board => (art::BOARD, of([0xF5, 0xB8, 0x4B], [0xD9, 0x98, 0x2A], dark)),
            Mark::Page => (art::PAGE, of([0x1B, 0x55, 0xBE], [0x1D, 0x4F, 0xA8], white)),
        }
    }
}
