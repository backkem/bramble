//! What colours a program's words for them are.

use bramble_vt::{Colour, Marks, Said, Style};

/// Red, green, blue.
type Rgb = [u8; 3];

/// The colours of a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// Of letters that ask for none.
    pub ink: Rgb,
    /// Behind them.
    pub ground: Rgb,
    /// Behind what is chosen.
    pub chosen: Rgb,
    /// The first sixteen of the palette. The others are the same everywhere.
    pub sixteen: [Rgb; 16],
}

impl Theme {
    /// Light on dark, in the colours programs are drawn for.
    pub const DARK: Self = Self {
        ink: [0xe6, 0xe6, 0xe6],
        ground: [0x11, 0x11, 0x11],
        chosen: [0x2f, 0x4f, 0x7a],
        sixteen: [
            [0x2e, 0x34, 0x36],
            [0xcc, 0x00, 0x00],
            [0x4e, 0x9a, 0x06],
            [0xc4, 0xa0, 0x00],
            [0x34, 0x65, 0xa4],
            [0x75, 0x50, 0x7b],
            [0x06, 0x98, 0x9a],
            [0xd3, 0xd7, 0xcf],
            [0x55, 0x57, 0x53],
            [0xef, 0x29, 0x29],
            [0x8a, 0xe2, 0x34],
            [0xfc, 0xe9, 0x4f],
            [0x72, 0x9f, 0xcf],
            [0xad, 0x7f, 0xa8],
            [0x34, 0xe2, 0xe2],
            [0xee, 0xee, 0xec],
        ],
    };

    fn palette(&self, number: u8) -> Rgb {
        match number {
            0..16 => self.sixteen[usize::from(number)],
            // A cube of six steps each way, then greys.
            16..232 => {
                let step = |n: u8| if n == 0 { 0 } else { 55 + 40 * n };
                let n = number - 16;
                [step(n / 36), step(n / 6 % 6), step(n % 6)]
            }
            232.. => [8 + 10 * (number - 232); 3],
        }
    }

    fn rgb(&self, colour: Colour, own: Rgb) -> Rgb {
        match colour.said() {
            Said::Own => own,
            Said::Palette(number) => self.palette(number),
            Said::Rgb(rgb) => rgb,
        }
    }

    /// How cells of a style are drawn, as the shader reads it: the colours of the letter, of what is behind it and of the line
    /// beneath, and then the lines: in the lowest three bits which one is beneath, then whether one goes through and one
    /// above; and in the next byte the face.
    pub(crate) fn look(&self, style: &Style) -> [u8; 16] {
        let marks = style.marks;
        // Bold in one of the first eight is the brighter one of it, as in xterm.
        let ink = match style.ink.said() {
            Said::Palette(number @ 0..8) if marks.has(Marks::BOLD) => self.palette(number + 8),
            _ => self.rgb(style.ink, self.ink),
        };
        let ground = self.rgb(style.ground, self.ground);
        let (mut ink, ground) = if marks.has(Marks::INVERSE) {
            (ground, ink)
        } else {
            (ink, ground)
        };
        if marks.has(Marks::DIM) {
            ink = std::array::from_fn(|n| ink[n].midpoint(ground[n]));
        }
        if marks.has(Marks::HIDDEN) {
            ink = ground;
        }
        let line = self.rgb(style.line, ink);
        let beneath = match marks.underline() {
            // A link shows that it is one.
            0 if style.link != 0 => 5,
            line => line,
        };
        let bit = |mark: Marks, bit: u8| u8::from(marks.has(mark)) << bit;
        let lines = beneath | bit(Marks::STRUCK, 3) | bit(Marks::OVERLINE, 4);
        let ([a, b, c], [d, e, f], [g, h, i]) = (ink, ground, line);
        [
            a,
            b,
            c,
            255,
            d,
            e,
            f,
            255,
            g,
            h,
            i,
            255,
            lines,
            Self::face(style),
            0,
            0,
        ]
    }

    /// Which of the four faces a style is written in.
    pub(crate) fn face(style: &Style) -> u8 {
        u8::from(style.marks.has(Marks::BOLD)) | u8::from(style.marks.has(Marks::ITALIC)) << 1
    }
}
