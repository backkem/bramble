//! What the GPU holds of a terminal, and what it has to be told so that it holds what the terminal does.
//!
//! It has the terminal's cells at the same places, row for row, those above the screen among them: so scrolling tells it a number, not
//! cells. A cell names a glyph and a style; for a style it has the colours, for a glyph in a face the tile of its picture,
//! drawn when a cell first asks for it.

use crate::{Over, Theme};
use bramble_glyphs::{Face, Pen};
use bramble_vt::{Cell, Glyph, Glyphs, Shape, Styles, Terminal, glyph, style};

/// How many bytes [`Glass::setting`] is given.
pub const SETTING: usize = 96;
/// How many tiles there are beside each other.
pub const TILES: u16 = 64;
/// How many slots there are: one for each glyph in each face.
pub const SLOTS: usize = 4 << 16;

/// No tile yet.
const NONE: u16 = u16::MAX;
/// The tiles that are always there: of nothing, and of what found no place.
const EMPTY: u16 = 0;
const UNKNOWN: u16 = 1;

/// The GPU's side: each of these is written once it is said, and holds until it is said again.
pub trait Glass {
    /// Cells from place `at` on, four bytes each.
    fn cells(&mut self, at: usize, cells: &[u8]);
    /// Styles from number `at` on, sixteen bytes each: three colours, and lines.
    fn looks(&mut self, at: u16, looks: &[u8]);
    /// The tiles of two slots, the second of them one after `at`, which is even.
    fn slots(&mut self, at: usize, tiles: [u8; 4]);
    /// The picture of a tile: how much of each pixel is covered.
    fn tile(&mut self, tile: u16, coverage: &[u8]);
    /// What the shader needs beside: see `Setting` there.
    fn setting(&mut self, setting: &[u8; SETTING]);
}

/// What is to be seen of a terminal, beside what the terminal itself says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Seen {
    /// Where the first cell begins, in the picture's pixels: beyond its edge where rows are scrolled by a part.
    pub left: i32,
    /// The same from the top.
    pub top: i32,
    /// Nothing is drawn above this row of pixels.
    pub from: u32,
    /// How many rows above the screen it begins.
    pub up: usize,
    /// Whether what is typed goes here: the cursor is an outline otherwise.
    pub focused: bool,
    /// What is chosen, as places among the cells seen, the last not among them.
    pub chosen: (u32, u32),
}

/// What the GPU holds.
#[derive(Debug)]
pub struct Board {
    pen: Pen,
    theme: Theme,
    /// How many tiles there may be, and the next that is free.
    most: u16,
    next: u16,
    /// The tile of each glyph in each face.
    tiles: Vec<u16>,
    /// The face of each style.
    faces: Vec<u8>,
    /// Half of a wide character.
    half: Vec<u8>,
    /// How often the glyphs' numbers were taken back when the tiles were given.
    turn: u32,
    /// Tiles were given anew: cells that were told before may name slots that hold nothing now. So they are looked at
    /// when they come into sight.
    anew: bool,
    /// There was no tile left.
    is_full: bool,
    /// What lies over the terminal's cells, and over which of all rows.
    laid: Option<(usize, Over)>,
    /// The first row seen last, of all rows, and on which screen.
    seen: Option<(usize, bool)>,
    setting: [u8; SETTING],
}

impl Board {
    /// For letters of about `size` pixels.
    #[must_use]
    pub fn new(size: f32, theme: Theme) -> Self {
        let pen = Pen::new(size.min(100.0));
        // A texture is at most 8,192 pixels wide and high everywhere.
        let most = (8192 / pen.height()).min(32) * TILES;
        let mut tiles = vec![NONE; SLOTS];
        blanks(&mut tiles);
        Self {
            pen,
            theme,
            most,
            next: UNKNOWN,
            tiles,
            faces: vec![0; usize::from(Styles::MOST)],
            half: Vec::new(),
            turn: 0,
            anew: false,
            is_full: false,
            seen: None,
            laid: None,
            setting: [0; SETTING],
        }
    }

    /// The same with one row of tiles, for what holds a few words.
    #[must_use]
    pub const fn small(mut self) -> Self {
        self.most = TILES;
        self
    }

    /// What draws the letters: it knows how large a cell is.
    #[must_use]
    pub const fn pen(&self) -> &Pen {
        &self.pen
    }

    /// How many tiles there may be.
    #[must_use]
    pub const fn tiles(&self) -> u16 {
        self.most
    }

    /// The colours.
    #[must_use]
    pub const fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Begins anew, for a GPU that holds nothing. The terminal has to be told so too ([`Terminal::refresh`]).
    pub fn refresh(&mut self) {
        self.clear();
        self.next = UNKNOWN;
        self.laid = None;
        self.setting = [0; SETTING];
    }

    fn clear(&mut self) {
        self.tiles.fill(NONE);
        blanks(&mut self.tiles);
        // The tile of what is unknown stays.
        self.next = self.next.min(UNKNOWN + 1);
        self.is_full = false;
        (self.anew, self.seen) = (true, None);
    }

    /// Tells the GPU what it needs to show the terminal as it is now. Whether there was anything to tell.
    pub fn tell(&mut self, terminal: &mut Terminal, seen: &Seen, glass: &mut impl Glass) -> bool {
        self.tell_with(terminal, seen, None, glass)
    }

    /// The same with something laid over the terminal, which is taken off again when it is told without.
    pub fn tell_with(
        &mut self,
        terminal: &mut Terminal,
        seen: &Seen,
        over: Option<&Over>,
        glass: &mut impl Glass,
    ) -> bool {
        let laid = over.map(|over| (terminal.row_of(over.at.1.into()), *over));
        let is_as_before = laid == self.laid;
        if !is_as_before && let Some((row, _)) = self.laid.take() {
            terminal.refresh_row(row);
        }
        if self.next == UNKNOWN {
            self.pen.draw(Face::Regular, &[char::MAX], 1);
            glass.tile(UNKNOWN, self.pen.coverage());
            self.next = UNKNOWN + 1;
        }
        let mut told = self.tell_looks(terminal, glass);
        if self.turn != terminal.glyphs().turn() {
            self.turn = terminal.glyphs().turn();
            self.clear();
        }
        // A row more, of which a part is seen when rows are scrolled by one.
        let rows = usize::from(terminal.size().rows) + 1;
        terminal.take_changes(seen.up, rows, |glyphs, at, cells| {
            told = true;
            glass.cells(at, cells.as_flattened());
            self.place(glyphs, cells, glass);
        });
        let first = (terminal.row(seen.up), terminal.is_other());
        if self.anew && self.seen != Some(first) || self.is_full {
            self.place_all(terminal, seen.up, glass);
            if self.is_full {
                // Only what is in sight, then; and if that is too much, the rest is unknown.
                self.clear();
                self.place_all(terminal, seen.up, glass);
            }
            told = true;
        }
        self.seen = Some(first);
        let ahead = over.map_or(0, |over| over.ahead);
        let setting = self.set(terminal, seen, ahead);
        if self.setting != setting {
            self.setting = setting;
            glass.setting(&setting);
            told = true;
        }
        if let Some((row, over)) = &laid
            && (told || !is_as_before)
        {
            let columns = usize::from(terminal.size().columns);
            glass.cells(
                row * columns + usize::from(over.at.0),
                over.cells().as_flattened(),
            );
            self.place(terminal.glyphs(), over.cells(), glass);
            told = true;
        }
        self.laid = laid;
        told
    }

    fn tell_looks(&mut self, terminal: &mut Terminal, glass: &mut impl Glass) -> bool {
        const PART: u16 = 256;
        let fresh = terminal.take_styles();
        let mut looks = [[0; 16]; PART as usize];
        for from in fresh.clone().step_by(usize::from(PART)) {
            let count = PART.min(fresh.end - from);
            for (number, look) in (from..).zip(&mut looks[..usize::from(count)]) {
                let style = terminal.styles().get(number);
                *look = self.theme.look(&style);
                self.faces[usize::from(number)] = Theme::face(&style);
            }
            glass.looks(from, looks[..usize::from(count)].as_flattened());
        }
        !fresh.is_empty()
    }

    fn place_all(&mut self, terminal: &Terminal, up: usize, glass: &mut impl Glass) {
        for y in 0..usize::from(terminal.size().rows) + usize::from(up > 0) {
            self.place(terminal.glyphs(), terminal.line(up, y), glass);
        }
    }

    /// Sees that what these cells hold has its tiles.
    fn place(&mut self, glyphs: &Glyphs, cells: &[Cell], glass: &mut impl Glass) {
        for cell in cells {
            let face = self.faces[usize::from(style(*cell))];
            let slot = usize::from(glyph(*cell)) * 4 + usize::from(face);
            if self.tiles[slot] == NONE {
                self.draw(glyphs, glyph(*cell), face, slot, glass);
            }
        }
    }

    #[cold]
    fn draw(
        &mut self,
        glyphs: &Glyphs,
        number: u16,
        face: u8,
        slot: usize,
        glass: &mut impl Glass,
    ) {
        let tile = if self.next < self.most {
            self.next += 1;
            self.next - 1
        } else {
            self.is_full = true;
            UNKNOWN
        };
        self.tiles[slot] = tile;
        if tile != UNKNOWN {
            let face = Face::ALL[usize::from(face)];
            let cells = if glyphs.is_wide(number) { 2 } else { 1 };
            let (cells, is_right) = match glyphs.get(number) {
                Glyph::Blank => (1, false),
                Glyph::One(c) => {
                    self.pen.draw(face, &[c], cells);
                    (cells, false)
                }
                Glyph::Cluster(all) => {
                    self.pen.draw(face, all, cells);
                    (cells, false)
                }
                Glyph::Right(c) => {
                    self.pen.draw(face, &[c], 2);
                    (2, true)
                }
            };
            if cells == 1 {
                glass.tile(tile, self.pen.coverage());
            } else {
                let width = usize::from(self.pen.width());
                self.half.clear();
                for row in self.pen.coverage().chunks(2 * width) {
                    let (first, second) = row.split_at(width);
                    self.half
                        .extend_from_slice(if is_right { second } else { first });
                }
                glass.tile(tile, &self.half);
            }
        }
        // Two slots are one word; what has no tile yet is seen by nobody.
        let even = slot & !1;
        let word = |at: usize| match self.tiles[at] {
            NONE => EMPTY.to_le_bytes(),
            tile => tile.to_le_bytes(),
        };
        let ([a, b], [c, d]) = (word(even), word(even + 1));
        glass.slots(even, [a, b, c, d]);
    }

    fn set(&self, terminal: &Terminal, seen: &Seen, ahead: u16) -> [u8; SETTING] {
        let (size, modes) = (terminal.size(), terminal.modes());
        let (x, y) = terminal.cursor();
        let (x, y) = (x + ahead, usize::from(y) + seen.up);
        let is_seen = modes.cursor && y <= usize::from(size.rows);
        let shape = match (is_seen, seen.focused, modes.shape) {
            (false, ..) => 0,
            (_, false, _) => 4,
            (_, _, Shape::Block) => 1,
            (_, _, Shape::Bar) => 2,
            (_, _, Shape::Underline) => 3,
        };
        let there = if is_seen {
            terminal.line(seen.up, y)[usize::from(x)]
        } else {
            [0; 4]
        };
        let colour = |[r, g, b]: [u8; 3]| u32::from_le_bytes([r, g, b, 255]);
        let numbers = [
            seen.left as u32,
            seen.top as u32,
            self.pen.width().into(),
            self.pen.height().into(),
            size.columns.into(),
            u32::from(size.rows) + u32::from(seen.up > 0),
            terminal.row(seen.up) as u32,
            // The other screen's rows do not go round.
            if terminal.is_other() {
                0
            } else {
                terminal.ring() as u32
            },
            x.into(),
            y as u32,
            shape,
            if terminal.glyphs().is_wide(glyph(there)) {
                2
            } else {
                1
            },
            self.pen.line().into(),
            self.pen.baseline().into(),
            TILES.into(),
            modes.reversed.into(),
            seen.chosen.0,
            seen.chosen.1,
            colour(self.theme.ground),
            colour(self.theme.ink),
            colour(self.theme.chosen),
            seen.from,
            0,
            0,
        ];
        let mut setting = [0; SETTING];
        for (bytes, number) in setting.as_chunks_mut::<4>().0.iter_mut().zip(numbers) {
            *bytes = number.to_le_bytes();
        }
        setting
    }
}

/// What is never drawn: a cell nobody wrote to, and spaces.
fn blanks(tiles: &mut [u16]) {
    for blank in ['\0', ' ', '\u{a0}'] {
        tiles[4 * blank as usize..][..4].fill(EMPTY);
    }
}
