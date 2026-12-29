//! What a window is by the room in it, and every length of the screens where there is room at the side. It is the room that
//! decides, never what device it is.

use masonry::layout::Length;
use masonry::properties::Padding;
use oxidroid_xilem::{Device, Insets};

use crate::own::BAR;

/// What a window is by its width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// As narrow as a phone that is held upright: the places are in a bar below.
    Slim,
    /// The places are in a rail at the left.
    Mid,
    /// They have their words beside them, and two things are shown beside each other.
    Wide,
}

/// Where the bar is of an app that draws in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Beside {
    /// Above it, and the rest is the app's.
    Above,
    /// At its left: a window so low has no height to give.
    Left,
    /// Above it, and the places are at its left: it is in a frame, whose corners are round.
    Framed,
}

/// From this width on a window is [`Kind::Wide`].
const WIDE: f64 = 1000.0;
/// And from this one [`Kind::Mid`].
const MID: f64 = 620.0;
/// One less high than this is as low as a phone on its side.
const LOW: f64 = 480.0;

/// The list of places at the left.
pub(crate) const SIDE: f64 = 248.0;
/// The same as a rail.
pub(crate) const RAIL: f64 = 96.0;
/// The bar over an app that draws in a frame.
pub(crate) const APP_BAR: f64 = 70.0;
/// How far such an app is from the window's edges.
const EDGE: f64 = 16.0;

/// An app's card is at least so wide.
const CARD: f64 = 264.0;
/// How high one of the mesh's is, and one of the device's own.
pub(crate) const MESH_CARD: f64 = 172.0;
pub(crate) const OWN_CARD: f64 = 156.0;
/// Between two cards.
pub(crate) const GAP: f64 = 16.0;
/// Two columns are so far apart; one alone is at most so wide.
pub(crate) const BETWEEN: f64 = 24.0;
const COLUMN: f64 = 680.0;
/// A dialog's width.
pub(crate) const DIALOG: f64 = 420.0;
/// What is written on the way into a mesh is so wide.
pub(crate) const JOIN: f64 = 380.0;

/// A part of the window, in its logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// From the left.
    pub x: f64,
    /// From the top.
    pub y: f64,
    /// Its size.
    pub width: f64,
    /// Its size.
    pub height: f64,
}

/// A window, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    pub(crate) width: f64,
    pub(crate) height: f64,
    /// What reaches in from its edges: a camera, the system's bars. Never a keyboard: who writes is told of that alone.
    pub(crate) free: Insets,
    /// Letters so large leave the room of a narrow window in any other.
    large: bool,
    /// An app that draws here can have a window of its own.
    pub(crate) windows: bool,
}

impl Room {
    pub(crate) fn new((width, height): (f64, f64), device: &Device, windows: bool) -> Self {
        Room {
            width,
            height,
            free: device.insets,
            large: device.letters.large(),
            windows,
        }
    }

    /// What is between what reaches in from the sides.
    fn across(self) -> f64 {
        self.width - self.free.left - self.free.right
    }

    pub(crate) fn kind(self) -> Kind {
        match self.across() {
            _ if self.large => Kind::Slim,
            w if w >= WIDE => Kind::Wide,
            w if w >= MID => Kind::Mid,
            _ => Kind::Slim,
        }
    }

    pub(crate) fn low(self) -> bool {
        self.height < LOW && self.width > self.height
    }

    pub(crate) fn beside(self) -> Beside {
        match self.kind() {
            _ if self.low() => Beside::Left,
            Kind::Mid | Kind::Wide if self.windows => Beside::Framed,
            _ => Beside::Above,
        }
    }

    /// What reaches in from each side, and `more` of it.
    pub(crate) fn edges(self, more: f64) -> Padding {
        Padding {
            left: Length::px(self.free.left + more),
            top: Length::px(self.free.top + more),
            right: Length::px(self.free.right + more),
            bottom: Length::px(self.free.bottom + more),
        }
    }

    /// What a screen keeps clear about it, beside the places.
    pub(crate) fn pad(self) -> Padding {
        let [top, right, bottom, left] = match self.kind() {
            Kind::Wide => [32.0, 40.0, 40.0, 40.0],
            _ => [28.0, 28.0, 32.0, 12.0],
        };
        let (top, bottom) = if self.low() {
            (12.0, 16.0)
        } else {
            (top, bottom)
        };
        Padding {
            top: Length::px(top),
            right: Length::px(right),
            bottom: Length::px(bottom + self.free.bottom),
            left: Length::px(left),
        }
    }

    /// The same about one column alone.
    pub(crate) fn pad_one(self) -> Padding {
        let pad = self.pad();
        let more = (self.inner() - COLUMN).max(0.0);
        Padding {
            right: Length::px(pad.right.get() + more),
            ..pad
        }
    }

    /// How far from its sides one column is that has the window alone.
    pub(crate) fn alone(self) -> f64 {
        ((self.across() - COLUMN) / 2.0).max(16.0)
    }

    /// How wide the mark is beside the way into a mesh, and how far from it.
    pub(crate) fn mark(self) -> (f64, f64) {
        let gap = if self.across() < 780.0 { 24.0 } else { 72.0 };
        // Where it is low the words go up to the edge above, and are clear of the way to the settings there.
        let sides = if self.low() { 156.0 } else { 32.0 };
        ((self.across() - JOIN - gap - sides).min(250.0), gap)
    }

    /// How wide a screen's content is.
    fn inner(self) -> f64 {
        let side = match self.kind() {
            Kind::Wide => SIDE,
            _ => RAIL,
        };
        let pad = self.pad();
        (self.across() - side - pad.left.get() - pad.right.get()).max(1.0)
    }

    /// How many cards are beside each other, and how wide each is.
    pub(crate) fn cards(self) -> (usize, f64) {
        let inner = self.inner();
        let count = ((inner + GAP) / (CARD + GAP)).floor().max(1.0);
        (count as usize, (inner - GAP * (count - 1.0)) / count)
    }

    /// How wide each of two columns is, or the one there is.
    pub(crate) fn column(self) -> f64 {
        match self.kind() {
            Kind::Wide => (self.inner() - BETWEEN) / 2.0,
            _ => self.inner().min(COLUMN),
        }
    }

    /// What is left beside one [`column`](Self::column). Words are broken in what is padded so, and so it is known how high they
    /// are; what is only made so wide is taken to be as high as its words in one line, and cannot be rolled to its end.
    pub(crate) fn beyond(self) -> Padding {
        Padding::right(Length::px(self.inner() - self.column()))
    }

    /// How wide the bar is that is at the left of an app.
    pub(crate) fn strip(self) -> f64 {
        if self.large { 1.5 * RAIL } else { RAIL }
    }

    /// Where an app draws that is within the window, clear of all that reaches in.
    pub(crate) fn spot(self) -> Spot {
        let (x, y, edge) = match self.beside() {
            Beside::Above => (0.0, BAR, 0.0),
            Beside::Left => (self.strip(), 0.0, 0.0),
            Beside::Framed if self.kind() == Kind::Wide => (RAIL + EDGE, APP_BAR, EDGE),
            Beside::Framed => (RAIL, APP_BAR, EDGE),
        };
        let down = self.height - self.free.top - self.free.bottom;
        Spot {
            x: self.free.left + x,
            y: self.free.top + y,
            width: (self.across() - x - edge).max(1.0),
            height: (down - y - edge).max(1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window this large, a camera at its left.
    fn room(width: f64, height: f64, windows: bool) -> Room {
        Room {
            width,
            height,
            free: Insets {
                left: 40.0,
                bottom: 20.0,
                ..Insets::default()
            },
            large: false,
            windows,
        }
    }

    #[test]
    fn cards_fill_the_width_and_are_never_too_narrow() {
        for width in 660..2400 {
            let room = room(f64::from(width), 700.0, true);
            let (count, wide) = room.cards();
            let all = wide * count as f64 + GAP * (count - 1) as f64;
            assert!((all - room.inner()).abs() < 1e-6, "{width}");
            assert!(count == 1 || wide >= CARD, "{width}: {wide}");
        }
    }

    #[test]
    fn an_app_has_what_is_left_and_no_camera_in_it() {
        for (width, height, windows, beside) in [
            (412.0, 915.0, false, Beside::Above),
            (915.0, 412.0, false, Beside::Left),
            (1280.0, 800.0, false, Beside::Above),
            (420.0, 860.0, true, Beside::Above),
            (820.0, 860.0, true, Beside::Framed),
            (1280.0, 860.0, true, Beside::Framed),
            (1280.0, 400.0, true, Beside::Left),
        ] {
            let room = room(width, height, windows);
            assert_eq!(room.beside(), beside, "{width} by {height}");
            let spot = room.spot();
            assert!(spot.x >= 40.0 && spot.x + spot.width <= width);
            assert!(spot.y + spot.height <= height - 20.0);
            let most = if beside == Beside::Left { 0.0 } else { 86.0 };
            assert!(spot.height >= height - 20.0 - most, "{width} by {height}");
        }
    }
}
