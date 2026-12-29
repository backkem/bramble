//! The drawings: icons on a square of 24. Each has one colour, given where it is used
//! ([`icon`](crate::icon())). An app makes those only it needs as these are made ([`Art::lines`]).
//!
//! They are our own, made here from the look's boxes, bars and discs, and from no set of icons.

use masonry::kurbo::{Affine, BezPath, Circle, Point, Rect, Shape as _};

/// A drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Art {
    /// The side of the square its shapes are given on.
    pub(crate) side: f64,
    /// How much of that square is left out at each edge.
    pub(crate) less: f64,
    /// The side it is drawn at, unless it is told another.
    pub(crate) size: f64,
    /// How wide its lines are, or none: its shapes are filled.
    pub(crate) line: Option<f64>,
    shapes: &'static [Shape],
}

/// What a drawing is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// An SVG path.
    Path(&'static str),
    /// The same, turned about the square's middle by so many degrees, clockwise.
    Turned(f64, &'static str),
    /// Left, top, width, height, corner.
    Box(f64, f64, f64, f64, f64),
    /// Middle and radius.
    Circle(f64, f64, f64),
}

impl Art {
    /// Lines as wide as the others' here, on a square of 24.
    pub const fn lines(shapes: &'static [Shape]) -> Art {
        Art {
            size: 24.0,
            ..Art::on(24.0, Some(1.8), shapes)
        }
    }

    /// On a square of `side`: its shapes drawn in lines so wide, or filled.
    pub const fn on(side: f64, line: Option<f64>, shapes: &'static [Shape]) -> Art {
        Art {
            side,
            less: 0.0,
            size: side,
            line,
            shapes,
        }
    }

    /// The same, drawn so large where it is not told otherwise.
    pub const fn sized(self, size: f64) -> Art {
        Art { size, ..self }
    }

    /// The same without so much of its square at each edge.
    pub const fn cut(self, less: f64) -> Art {
        Art { less, ..self }
    }

    /// Whether every path of it can be read and it stays on its square: for a test of who draws it.
    pub fn is_sound(&self) -> bool {
        let read = self.shapes.iter().all(|shape| match shape {
            Shape::Path(svg) | Shape::Turned(_, svg) => BezPath::from_svg(svg).is_ok(),
            _ => true,
        });
        let half = self.line.unwrap_or(0.0) / 2.0;
        let b = self.path().bounding_box().inflate(half, half);
        read && b.x0 >= 0.0 && b.y0 >= 0.0 && b.x1 <= self.side && b.y1 <= self.side
    }

    /// The shapes as one path.
    pub(crate) fn path(&self) -> BezPath {
        const TOLERANCE: f64 = 0.01;
        let mut all = BezPath::new();
        for shape in self.shapes {
            match *shape {
                // What cannot be read is not drawn: `is_sound` tells.
                Shape::Path(svg) => all.extend(BezPath::from_svg(svg).unwrap_or_default()),
                Shape::Turned(by, svg) => {
                    let middle = Point::new(self.side / 2.0, self.side / 2.0);
                    let path = BezPath::from_svg(svg).unwrap_or_default();
                    all.extend(Affine::rotate_about(by.to_radians(), middle) * path);
                }
                Shape::Box(x, y, w, h, r) => all.extend(
                    Rect::new(x, y, x + w, y + h)
                        .to_rounded_rect(r)
                        .path_elements(TOLERANCE),
                ),
                Shape::Circle(x, y, r) => {
                    all.extend(Circle::new((x, y), r).path_elements(TOLERANCE));
                }
            }
        }
        all
    }
}

/// A phone.
pub const PHONE: Art = Art::lines(&[
    Shape::Box(7.0, 2.5, 10.0, 19.0, 2.5),
    Shape::Path("M10.5 5.5h3"),
]);

/// A closed lock.
pub const LOCK: Art = Art {
    less: 0.0,
    side: 24.0,
    size: 24.0,
    line: Some(2.0),
    shapes: &[
        Shape::Box(4.5, 10.5, 15.0, 10.0, 3.0),
        Shape::Path("M8.3 10.5V7.4a3.7 3.7 0 0 1 7.4 0v3.1M12 14.6v1.8"),
    ],
};

/// Two sliders.
pub const SLIDERS: Art = Art::lines(&[
    Shape::Path("M3.5 8h10M17.1 8h3.4M3.5 16h3.4M10.5 16h10"),
    Shape::Box(13.5, 4.8, 3.6, 6.4, 1.8),
    Shape::Box(6.9, 12.8, 3.6, 6.4, 1.8),
]);

/// A key: what is asked for, and signed.
pub const KEY: Art = Art::lines(&[
    Shape::Box(2.8, 7.5, 9.0, 9.0, 3.2),
    Shape::Path("M11.8 12h9.4v3.8M16.8 12v3M7.3 12v0"),
]);

/// There is more behind it.
pub const MORE: Art = Art {
    size: 18.0,
    line: Some(2.0),
    ..Art::lines(&[Shape::Path("M9 6l6 6-6 6")])
};

/// Back to where one came from.
pub const BACK: Art = Art {
    size: 22.0,
    line: Some(2.2),
    ..Art::lines(&[Shape::Path("M19 12H5M11 6l-6 6 6 6")])
};

/// It is so.
pub const TICK: Art = Art {
    size: 20.0,
    line: Some(2.0),
    ..Art::lines(&[Shape::Path("M5 12.5l4.5 4.5L19 7.5")])
};

/// A bell.
pub const BELL: Art = Art::lines(&[Shape::Path(
    "M5.6 16.8v-5.2a6.4 6.4 0 0 1 12.8 0v5.2M3.4 16.8h17.2M12 5.2V3M10.4 20.6h3.2",
)]);

/// The moon, a disc less a smaller one, and a star.
pub const MOON: Art = Art::lines(&[Shape::Path(
    "M11.16 3.54A8.5 8.5 0 1 0 20.24 14.12A7 7 0 0 1 11.16 3.54zM18 5.4v0",
)]);

/// A pulse, on and off: what stays alive.
pub const PULSE: Art = Art::lines(&[Shape::Path("M2.8 16.5h4.2v-9h5v9h5v-9h4.2")]);

/// A battery that is low.
pub const BATTERY: Art = Art::lines(&[
    Shape::Box(2.5, 8.0, 16.0, 8.0, 1.5),
    Shape::Path("M21.5 11v2M6 11v2"),
]);

/// A mast, and what it sends as bars.
pub const MAST: Art = Art::lines(&[
    Shape::Circle(12.0, 8.0, 1.8),
    Shape::Path("M12 9.8V21M7 5.6v4.8M2.8 3.4v9.2M17 5.6v4.8M21.2 3.4v9.2"),
]);

/// Something handed out.
pub const EXPORT: Art = Art::lines(&[Shape::Path(
    "M12 15.8V3.6M7.4 8.2L12 3.6l4.6 4.6M4.6 20.2h14.8",
)]);

/// A code to be scanned.
pub const CODE: Art = Art::lines(&[
    Shape::Box(3.5, 3.5, 7.0, 7.0, 2.0),
    Shape::Box(13.5, 3.5, 7.0, 7.0, 2.0),
    Shape::Box(3.5, 13.5, 7.0, 7.0, 2.0),
    Shape::Path("M7 7v0M17 7v0M7 17v0M14.4 14.4v0M19.6 14.4v0M17 17v0M14.4 19.6v0M19.6 19.6v0"),
]);

/// A door, and the way out beside it.
pub const LEAVE: Art = Art::lines(&[Shape::Path(
    "M4.4 20.5V6a2.5 2.5 0 0 1 2.5-2.5h3A2.5 2.5 0 0 1 12.4 6v14.5M2.6 20.5h11.6M9.4 12.4v0 \
     M15.6 12h5.6M18.4 9.2l2.8 2.8-2.8 2.8",
)]);

/// Notes on a board.
pub const BOARD: Art = Art::lines(&[
    Shape::Box(3.0, 4.0, 18.0, 16.0, 3.0),
    Shape::Box(6.8, 7.8, 4.4, 4.4, 0.8),
    Shape::Path("M14.4 8.4h2.9M14.4 11.8h2.9M6.8 16h10.5"),
]);

/// A page written on.
pub const PAGE: Art = Art::lines(&[
    Shape::Box(5.0, 3.0, 14.0, 18.0, 3.0),
    Shape::Path("M9 8.4h6M9 12h6M9 15.6h2.6"),
]);

/// A file: a sheet with a corner off.
pub const FILE: Art = Art::lines(&[Shape::Path(
    "M8 3h5.4L19 8.6V18a3 3 0 0 1-3 3H8a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3zM9.4 16h5.2",
)]);

/// A board to write on with a clip at its top: what was copied.
pub const COPIED: Art = Art::lines(&[
    Shape::Path(
        "M8.4 5H7.5a3 3 0 0 0-3 3v10a3 3 0 0 0 3 3h9a3 3 0 0 0 3-3V8a3 3 0 0 0-3-3h-.9M8.6 12h6.8M8.6 16h4",
    ),
    Shape::Box(8.4, 2.8, 7.2, 4.4, 2.2),
]);

/// Out of the app, to something else.
pub const OUT: Art = Art {
    size: 20.0,
    ..Art::lines(&[Shape::Path("M6 18L18 6M8.6 6H18v9.4")])
};

/// Bramble's: a berry.
pub const BERRY: Art = Art {
    line: None,
    size: 18.0,
    ..Art::lines(&[
        Shape::Circle(8.5, 8.5, 4.5),
        Shape::Circle(16.5, 10.0, 4.5),
        Shape::Circle(12.0, 16.5, 4.5),
    ])
};

/// Boxes that are linked.
pub const MESH: Art = Art::lines(&[
    Shape::Circle(6.0, 6.0, 2.5),
    Shape::Circle(18.0, 8.0, 2.5),
    Shape::Circle(11.0, 18.0, 2.5),
    Shape::Path("M8.4 6.5l7.1 1.1M7 8.3l3 7.4M16.6 10.1l-4.2 5.8"),
]);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_path_reads_and_stays_on_its_square() {
        for art in [
            PHONE, LOCK, SLIDERS, KEY, MORE, BACK, TICK, BELL, MOON, PULSE, BATTERY, MAST, EXPORT,
            CODE, LEAVE, MESH, BOARD, PAGE, FILE, COPIED, OUT, BERRY,
        ] {
            assert!(art.is_sound(), "{art:?}");
        }
    }
}
