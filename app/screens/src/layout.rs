//! Every length of the screens in a computer's window. All follow the window's own width.

use masonry::layout::Length;
use masonry::properties::Padding;

/// What a window is by its width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// As narrow as a phone: the places are in a bar below.
    Slim,
    /// The places are in a rail at the left.
    Mid,
    /// They have their words beside them, and two things are shown beside each other.
    Wide,
}

/// From this width on a window is [`Kind::Wide`].
const WIDE: f64 = 1000.0;
/// And from this one [`Kind::Mid`].
const MID: f64 = 620.0;

/// The list of places at the left.
pub(crate) const SIDE: f64 = 248.0;
/// The same as a rail.
pub(crate) const RAIL: f64 = 96.0;
/// The bar below.
pub(crate) const FOOT: f64 = 84.0;
/// The bar over an app that draws within the window.
pub(crate) const APP_BAR: f64 = 70.0;
/// How far such an app is from the window's edges.
const EDGE: f64 = 16.0;

/// An app's card is at least so wide.
const CARD: f64 = 264.0;
/// How high one of the mesh's is, and one of the computer's own.
pub(crate) const MESH_CARD: f64 = 172.0;
pub(crate) const OWN_CARD: f64 = 156.0;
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
}

impl Room {
    pub(crate) fn kind(self) -> Kind {
        match self.width {
            w if w >= WIDE => Kind::Wide,
            w if w >= MID => Kind::Mid,
            _ => Kind::Slim,
        }
    }

    /// What a screen keeps clear about it.
    pub(crate) fn pad(self) -> Padding {
        let [top, right, bottom, left] = match self.kind() {
            Kind::Wide => [32.0, 40.0, 40.0, 40.0],
            Kind::Mid => [28.0, 28.0, 32.0, 12.0],
            Kind::Slim => [28.0, 16.0, 20.0, 16.0],
        };
        Padding {
            top: Length::px(top),
            right: Length::px(right),
            bottom: Length::px(bottom),
            left: Length::px(left),
        }
    }

    /// How wide a screen's content is.
    fn inner(self) -> f64 {
        let side = match self.kind() {
            Kind::Wide => SIDE,
            Kind::Mid => RAIL,
            Kind::Slim => 0.0,
        };
        let pad = self.pad();
        (self.width - side - pad.left.get() - pad.right.get()).max(1.0)
    }

    /// Between two cards.
    pub(crate) fn gap(self) -> f64 {
        match self.kind() {
            Kind::Slim => 12.0,
            _ => 16.0,
        }
    }

    /// How many cards are beside each other, and how wide each is.
    pub(crate) fn cards(self) -> (usize, f64) {
        let (inner, gap) = (self.inner(), self.gap());
        let count = ((inner + gap) / (CARD + gap)).floor().max(1.0);
        (count as usize, (inner - gap * (count - 1.0)) / count)
    }

    /// How wide each of two columns is, or the one there is.
    pub(crate) fn column(self) -> f64 {
        match self.kind() {
            Kind::Wide => (self.inner() - BETWEEN) / 2.0,
            _ => self.inner().min(COLUMN),
        }
    }

    /// Where an app draws that is within the window.
    pub(crate) fn spot(self) -> Spot {
        let (left, edge) = match self.kind() {
            Kind::Wide => (RAIL + EDGE, EDGE),
            Kind::Mid => (RAIL, EDGE),
            Kind::Slim => (0.0, 0.0),
        };
        Spot {
            x: left,
            y: APP_BAR,
            width: (self.width - left - edge).max(1.0),
            height: (self.height - APP_BAR - edge).max(1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fill_the_width_and_are_never_too_narrow() {
        for width in 320..2400 {
            let room = Room {
                width: f64::from(width),
                height: 700.0,
            };
            let (count, wide) = room.cards();
            let all = wide * count as f64 + room.gap() * (count - 1) as f64;
            assert!((all - room.inner()).abs() < 1e-6, "{width}");
            assert!(count == 1 || wide >= CARD, "{width}: {wide}");
            let spot = room.spot();
            assert!(spot.x + spot.width <= room.width && spot.y + spot.height <= room.height);
        }
    }
}
