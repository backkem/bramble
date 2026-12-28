//! How many cells there is room for, and what else has a place in the picture.

use crate::{Seen, strip};
use bramble_vt::Size;

/// Rows kept of what leaves the screen.
pub const HISTORY: u16 = 5000;

/// What covers so much from below, at an ordinary sharpness, is a keyboard, and not a bar of the system's.
const KEYBOARD: f64 = 120.0;

/// The picture a terminal is drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// Its size in pixels.
    pub width: u32,
    /// The same, down.
    pub height: u32,
    /// How many of them are beneath something else: at the left, the top, the right and at the bottom.
    pub covered: [u32; 4],
    /// How many are as wide as one of a screen of ordinary sharpness.
    pub scale: f64,
    /// Whether the row of keys has its place above the keyboard.
    pub strip: bool,
}

impl Room {
    /// How large letters are here, in pixels.
    #[must_use]
    pub fn letters(&self) -> f32 {
        14.0 * self.scale as f32
    }

    /// Whether a keyboard is on the screen.
    #[must_use]
    pub fn has_keyboard(&self) -> bool {
        f64::from(self.covered[3]) > KEYBOARD * self.scale
    }

    fn pixels(&self, ordinary: f64) -> u32 {
        (ordinary * self.scale).round() as u32
    }

    /// Where nothing covers it.
    fn free(&self) -> [u32; 4] {
        let [left, top, right, bottom] = self.covered;
        let long = |whole: u32, covered: u32| whole.saturating_sub(covered).max(1);
        [
            left.min(self.width - 1),
            top.min(self.height - 1),
            long(self.width, left + right),
            long(self.height, top + bottom),
        ]
    }

    /// Where the row of keys is, if it is there: left, top, width and height.
    #[must_use]
    pub fn keys(&self) -> Option<[u32; 4]> {
        let [left, top, width, height] = self.free();
        let tall = self.pixels(strip::TALL).min(height);
        self.strip
            .then_some([left, top + height - tall, width, tall])
    }

    /// Where the way back down is, while rows before the last are looked at.
    #[must_use]
    pub fn way_back(&self) -> [u32; 4] {
        let [left, top, width, height] = self.free();
        let height = height - self.keys().map_or(0, |keys| keys[3]);
        let (wide, tall) = (self.pixels(44.0).min(width), self.pixels(36.0).min(height));
        let away = self.pixels(10.0);
        let from = |start: u32, long: u32, part: u32| start + (long - part).saturating_sub(away);
        [from(left, width, wide), from(top, height, tall), wide, tall]
    }

    /// How many cells of this size fit, with a little room around them, and where the first begins.
    #[must_use]
    pub fn lay(&self, (width, height): (u16, u16)) -> (Size, Seen) {
        let room = self.pixels(4.0);
        let [left, top, right, bottom] = self.covered;
        let keys = self.keys().map_or(0, |keys| keys[3]);
        let fit = |whole: u32, covered: u32, cell: u16| {
            let cells = whole.saturating_sub(covered + 2 * room) / u32::from(cell);
            cells.clamp(2, 1000) as u16
        };
        let size = Size {
            columns: fit(self.width, left + right, width),
            rows: fit(self.height, top + bottom + keys, height),
        };
        let seen = Seen {
            left: (left + room) as i32,
            top: (top + room) as i32,
            from: top + room,
            ..Seen::default()
        };
        (size, seen)
    }
}

/// Whether this place lies in this part of the picture.
#[must_use]
pub fn is_in([left, top, width, height]: [u32; 4], (x, y): (f64, f64)) -> bool {
    (f64::from(left)..f64::from(left + width)).contains(&x)
        && (f64::from(top)..f64::from(top + height)).contains(&y)
}
