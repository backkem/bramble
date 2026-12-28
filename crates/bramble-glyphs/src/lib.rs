//! The characters of a terminal as coverage: how much of each pixel of a cell a character covers.
//!
//! Letters and signs are JetBrains Mono's, by its outlines (`font/`, under its own licence, `font/OFL.txt`): packed when
//! the crate is built, so no reader of font files comes with them. Lines, blocks, braille and a few signs the font lacks are drawn
//! to the cell itself, so that they join from one to the next at any size.
//!
//! ```
//! use bramble_glyphs::{Face, Pen};
//!
//! let mut pen = Pen::new(16.0);
//! let (width, height) = (pen.width(), pen.height());
//! assert!(pen.draw(Face::Bold, &['g'], 1));
//! assert_eq!(pen.coverage().len(), usize::from(width) * usize::from(height));
//! ```

#![forbid(unsafe_code)]

mod boxes;
mod fill;
mod outline;
mod signs;

use fill::Fill;

/// Which of the font's four faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// Upright.
    Regular,
    /// Upright and heavier.
    Bold,
    /// Slanted.
    Italic,
    /// Slanted and heavier.
    BoldItalic,
}

impl Face {
    /// All four, each at the place of its number.
    pub const ALL: [Self; 4] = [Self::Regular, Self::Bold, Self::Italic, Self::BoldItalic];
}

/// How wide the font's characters are, how far they reach up and down, and how high its small and large letters are, in
/// thousandths of its size.
const WIDTH: f32 = 600.0;
const SMALL: f32 = 550.0;
const LARGE: f32 = 730.0;

/// Draws characters into cells of one size. Takes its memory when it is made.
#[derive(Debug)]
pub struct Pen {
    width: u16,
    height: u16,
    /// Pixels to a thousandth of the font's size, to the right.
    scale: f32,
    /// The row that letters stand on, from the top; and how many pixels small and large letters are high: whole numbers, so
    /// that their edges are sharp.
    baseline: f32,
    small: f32,
    large: f32,
    /// How thick a light line is.
    line: u16,
    fill: Fill,
    coverage: Vec<u8>,
    across: u16,
}

impl Pen {
    /// A pen for a font of about `size` pixels: its cells are as wide as the nearest whole number of them, five at least.
    #[must_use]
    pub fn new(size: f32) -> Self {
        let width = (size * WIDTH / 1000.0).round().clamp(5.0, 200.0);
        let size = width * 1000.0 / WIDTH;
        let height = (size * 1.3).round();
        // As much room below the small letters as above, by eye: what stands above them is higher than what hangs.
        let baseline = (height * 0.5 + size * 0.34).round();
        let (width, height) = (width as u16, height as u16);
        let most = 2 * usize::from(width) * usize::from(height);
        Self {
            width,
            height,
            scale: size / 1000.0,
            baseline,
            small: (size * SMALL / 1000.0).round(),
            large: (size * LARGE / 1000.0).round(),
            line: (size * 0.075).round().max(1.0) as u16,
            fill: Fill::new(2 * usize::from(width), usize::from(height)),
            coverage: Vec::with_capacity(most),
            across: 0,
        }
    }

    /// How many pixels a cell is wide.
    #[must_use]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// How many pixels a cell is high.
    #[must_use]
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// How thick a light line is, in pixels: for whoever draws one beneath a text.
    #[must_use]
    pub const fn line(&self) -> u16 {
        self.line
    }

    /// The row that letters stand on, from the top of the cell.
    #[must_use]
    pub fn baseline(&self) -> u16 {
        self.baseline as u16
    }

    /// Draws a character and the marks on it, over so many cells, one or two. False if there is no picture of it: then it is
    /// an empty box.
    pub fn draw(&mut self, face: Face, characters: &[char], cells: u16) -> bool {
        self.across = self.width * cells.clamp(1, 2);
        let pixels = usize::from(self.across) * usize::from(self.height);
        self.coverage.clear();
        self.coverage.resize(pixels, 0);
        let Some((&first, marks)) = characters.split_first() else {
            return true;
        };
        if first.is_whitespace() || self.draw_box(first) {
            return true;
        }
        let known = self.outline(face, signs::alike(first)) || self.draw_sign(first);
        if known {
            for mark in marks {
                self.outline(face, *mark);
            }
        } else {
            self.unknown();
        }
        self.fill
            .cover(usize::from(self.across), &mut self.coverage);
        known
    }

    /// What was drawn last, row by row: how much of each pixel is covered.
    #[must_use]
    pub fn coverage(&self) -> &[u8] {
        &self.coverage
    }

    fn outline(&mut self, face: Face, character: char) -> bool {
        let Some(outline) = outline::find(face, character) else {
            return false;
        };
        let (small, large) = (self.small / SMALL, self.large / LARGE);
        // In the middle, if it has two cells.
        let left = (f32::from(self.across) - f32::from(self.width)) / 2.0;
        let (scale, baseline) = (self.scale, self.baseline);
        let place = |x: f32, y: f32| {
            // Small letters end at a whole pixel and so do large ones: what is between is stretched a little.
            let up = if y <= SMALL {
                y * small
            } else if y <= LARGE {
                SMALL * small + (y - SMALL) * (LARGE * large - SMALL * small) / (LARGE - SMALL)
            } else {
                y * large
            };
            (left + x * scale, baseline - up)
        };
        outline.each(place, &mut self.fill);
        true
    }

    /// An empty box, for what has no picture.
    fn unknown(&mut self) {
        let line = f32::from(self.line);
        let (left, right) = (line, f32::from(self.across) - line);
        let (top, foot) = (self.baseline - self.large, self.baseline);
        self.fill.rectangle(left, top, right, foot);
        let (left, right) = (left + line, right - line);
        // Around the other way, which takes it out.
        self.fill.rectangle(right, top + line, left, foot - line);
    }
}
