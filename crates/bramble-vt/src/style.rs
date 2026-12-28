//! How a cell is drawn: colours, marks and the link beneath it, a number for each that was met.

use crate::index::{Index, Live};
use alloc::vec;
use alloc::vec::Vec;
use core::ops::{BitOr, BitOrAssign, Range};

/// A colour as a program says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Colour(u32);

/// A [`Colour`], taken apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    /// The terminal's own, for a letter or for what is behind it.
    Own,
    /// One of the 256 of the palette.
    Palette(u8),
    /// Red, green and blue.
    Rgb([u8; 3]),
}

impl Colour {
    /// The terminal's own.
    pub const OWN: Self = Self(0);

    /// One of the palette.
    #[must_use]
    pub const fn palette(number: u8) -> Self {
        Self(1 << 24 | number as u32)
    }

    /// Of red, green and blue.
    #[must_use]
    pub const fn rgb([red, green, blue]: [u8; 3]) -> Self {
        Self(2 << 24 | (red as u32) << 16 | (green as u32) << 8 | blue as u32)
    }

    /// What it is.
    #[must_use]
    pub const fn said(self) -> Said {
        let [blue, green, red, kind] = self.0.to_le_bytes();
        match kind {
            0 => Said::Own,
            1 => Said::Palette(blue),
            _ => Said::Rgb([red, green, blue]),
        }
    }
}

/// What a letter has beside its colours, as bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Marks(u16);

impl Marks {
    /// Bold.
    pub const BOLD: Self = Self(1);
    /// Italic.
    pub const ITALIC: Self = Self(2);
    /// Fainter than its colour.
    pub const DIM: Self = Self(4);
    /// Blinks.
    pub const BLINK: Self = Self(8);
    /// The colour of the letter and the one behind it turned about.
    pub const INVERSE: Self = Self(16);
    /// Not to be seen.
    pub const HIDDEN: Self = Self(32);
    /// A line through it.
    pub const STRUCK: Self = Self(64);
    /// A line above it.
    pub const OVERLINE: Self = Self(128);
    /// Three bits: which line is beneath it ([`Marks::underline`]).
    const UNDERLINE: u16 = 7 << 8;

    /// Whether it has all of `other`.
    #[must_use]
    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The line beneath: 0 none, 1 one, 2 two, 3 a wave, 4 dots, 5 dashes.
    #[must_use]
    pub const fn underline(self) -> u8 {
        (self.0 >> 8) as u8 & 7
    }

    /// The same with this line beneath.
    #[must_use]
    pub const fn underlined(self, line: u8) -> Self {
        Self(self.0 & !Self::UNDERLINE | (line as u16 & 7) << 8)
    }

    /// The same without `other`.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// As bits, in the order they are named here, the line beneath above them.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }
}

impl BitOr for Marks {
    type Output = Self;
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for Marks {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

/// How a cell is drawn, as programs say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Style {
    /// The letter's colour.
    pub ink: Colour,
    /// The colour behind it.
    pub ground: Colour,
    /// The colour of the line beneath it; `Colour::OWN` is the letter's.
    pub line: Colour,
    /// The rest.
    pub marks: Marks,
    /// The link it belongs to, by the number the terminal gave it; nought is none.
    pub link: u16,
}

impl Style {
    fn hash(&self) -> u32 {
        let turned = [
            self.ink.0,
            self.ground.0,
            self.line.0,
            u32::from(self.marks.0),
        ];
        turned.iter().fold(u32::from(self.link), |hash, part| {
            (hash.rotate_left(5) ^ part).wrapping_mul(0x9e37_79b1)
        })
    }
}

/// The styles met so far, each by its number. Nought is the plain one.
#[derive(Debug)]
pub struct Styles {
    all: Vec<Style>,
    index: Index,
    /// Those not taken yet by whoever draws.
    fresh: Range<u16>,
}

impl Styles {
    /// How many there are at most, and so how many a drawer needs room for.
    pub const MOST: u16 = u16::MAX;

    pub(crate) fn new() -> Self {
        Self {
            all: vec![Style::default(); usize::from(Self::MOST)],
            index: Index::new(1, Self::MOST),
            fresh: 0..1,
        }
    }

    /// The style of this number.
    #[must_use]
    pub fn get(&self, number: u16) -> Style {
        self.all
            .get(usize::from(number))
            .copied()
            .unwrap_or_default()
    }

    pub(crate) fn number(&mut self, style: Style) -> Option<u16> {
        if style == Style::default() {
            return Some(0);
        }
        let hash = style.hash();
        let all = &self.all;
        if let Some(number) = self.index.find(hash, |n| all[usize::from(n)] == style) {
            return Some(number);
        }
        let number = self.index.give(hash)?;
        self.all[usize::from(number)] = style;
        self.fresh = if self.fresh.is_empty() {
            number..number + 1
        } else {
            self.fresh.start.min(number)..self.fresh.end.max(number + 1)
        };
        Some(number)
    }

    pub(crate) fn sweep(&mut self, live: &Live) -> usize {
        let all = &self.all;
        self.index
            .sweep(|n| live.has(n), |n| all[usize::from(n)].hash())
    }

    /// The numbers that may stand for another style than when this was asked last.
    pub fn take_fresh(&mut self) -> Range<u16> {
        core::mem::take(&mut self.fresh)
    }

    pub(crate) fn is_half_full(&self) -> bool {
        self.index.given() > usize::from(Self::MOST) / 2
    }

    /// Lets no style lead to this link any more.
    pub(crate) fn unlink(&mut self, link: u16) {
        // One that is changed is not found by its new hash before the next sweep: the same style then has two
        // numbers for a while, which does no harm.
        let met = &mut self.all[..usize::from(self.index.end())];
        for style in met.iter_mut().filter(|style| style.link == link) {
            style.link = 0;
        }
    }

    /// Has every style met be told again, as when colours changed.
    pub fn refresh(&mut self) {
        self.fresh = 0..self.index.end();
    }
}
