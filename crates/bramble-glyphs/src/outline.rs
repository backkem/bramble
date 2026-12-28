//! The font's outlines, as `build.rs` packed them.

use crate::Face;
use crate::fill::Fill;

static FACES: [&[u8]; 4] = [
    include_bytes!(concat!(env!("OUT_DIR"), "/Regular")),
    include_bytes!(concat!(env!("OUT_DIR"), "/Bold")),
    include_bytes!(concat!(env!("OUT_DIR"), "/Italic")),
    include_bytes!(concat!(env!("OUT_DIR"), "/BoldItalic")),
];

pub(crate) struct Outline(&'static [u8]);

/// The outline of a character in a face, or in the upright one if that alone has it.
pub(crate) fn find(face: Face, character: char) -> Option<Outline> {
    let character = u16::try_from(u32::from(character)).ok()?;
    let within = |face: &'static [u8]| {
        let (count, rest) = face.split_first_chunk::<2>()?;
        let count = usize::from(u16::from_le_bytes(*count));
        let (characters, _) = rest.get(..2 * count)?.as_chunks::<2>();
        let at = characters.binary_search_by_key(&character, |c| u16::from_le_bytes(*c));
        let starts = rest.get(2 * count..)?;
        let start = starts.get(4 * at.ok()?..)?.first_chunk::<4>()?;
        let start = u32::from_le_bytes(*start) as usize;
        starts.get(4 * count + start..).map(Outline)
    };
    within(FACES[face as usize]).or_else(|| within(FACES[Face::Regular as usize]))
}

type Point = (f32, f32);

/// A contour as it is walked. Between two points off the curve lies one on it, in their middle.
#[derive(Default)]
struct Contour {
    first: Option<Point>,
    last: Point,
    /// The point off the curve that was passed.
    over: Option<Point>,
    /// The point it began with, if that was off the curve: it comes last.
    begins: Option<Point>,
}

impl Contour {
    fn on(&mut self, fill: &mut Fill, point: Point) {
        match (self.first, self.over.take()) {
            (None, _) => self.first = Some(point),
            (_, Some(over)) => fill.curve(self.last, over, point),
            (_, None) => fill.line(self.last, point),
        }
        self.last = point;
    }

    fn off(&mut self, fill: &mut Fill, point: Point) {
        if let Some(over) = self.over {
            self.on(fill, ((over.0 + point.0) / 2.0, (over.1 + point.1) / 2.0));
        } else if self.first.is_none() {
            self.begins = Some(point);
        }
        self.over = Some(point);
    }

    fn end(mut self, fill: &mut Fill) {
        if let Some(point) = self.begins {
            self.off(fill, point);
        }
        if let Some(point) = self.first {
            self.on(fill, point);
        }
    }
}

impl Outline {
    fn number(&mut self) -> u32 {
        let (mut number, mut bits) = (0, 0);
        while let Some((byte, rest)) = self.0.split_first() {
            self.0 = rest;
            number |= u32::from(byte & 0x7f) << bits;
            bits += 7;
            if *byte < 0x80 {
                break;
            }
        }
        number
    }

    /// Gives the outline's edges to `fill`, each point where `place` puts it.
    pub(crate) fn each(mut self, place: impl Fn(f32, f32) -> Point, fill: &mut Fill) {
        let signed = |n: u32| {
            let step = (n >> 1) as f32;
            if n & 1 == 0 { step } else { -step }
        };
        let (mut x, mut y) = (0.0, 0.0);
        for _ in 0..self.number() {
            let mut contour = Contour::default();
            for _ in 0..self.number() {
                let across = self.number();
                x += signed(across >> 1);
                y += signed(self.number());
                if across & 1 == 1 {
                    contour.on(fill, place(x, y));
                } else {
                    contour.off(fill, place(x, y));
                }
            }
            contour.end(fill);
        }
    }
}
