//! The terminal: what each character does to the grid. What a sequence does is in `sequence`.

use crate::args::Args;
use crate::cell::{Cell, cell, glyph, style};
use crate::glyph::{Glyph, Glyphs, Takes};
use crate::grid::Grid;
use crate::index::Live;
use crate::modes::Modes;
use crate::style::{Style, Styles};
use crate::utf8::{Read, plain, read};
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

/// Columns and rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// Cells in a row.
    pub columns: u16,
    /// Rows on the screen.
    pub rows: u16,
}

impl Size {
    /// The largest screen a terminal can have.
    pub const MOST: Self = Self {
        columns: 1000,
        rows: 500,
    };

    /// The nearest a terminal can have.
    fn fit(self) -> Self {
        Self {
            columns: self.columns.clamp(2, Self::MOST.columns),
            rows: self.rows.clamp(1, Self::MOST.rows),
        }
    }
}

/// What a terminal says to whoever holds it while it reads. Nothing here is kept: a word is good for the call.
pub trait Outside {
    /// Bytes for the program: the answer to something it asked.
    fn answer(&mut self, bytes: &[u8]);
    /// The bell rang.
    fn bell(&mut self) {}
    /// A sequence for the system around (`OSC`): its number and what follows, a title or a clipboard's text.
    fn told(&mut self, number: u16, text: &[u8]) {
        let _ = (number, text);
    }
}

/// What the next byte belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    Ground,
    /// A character whose bytes are not all there.
    Character,
    Escape,
    /// After `ESC` and this byte.
    Between(u8),
    Control,
    /// A control sequence that makes no sense, to its end.
    Lost,
    /// `OSC`, kept to its end.
    Word,
    /// `DCS`, `SOS`, `PM` or `APC`: left out to its end.
    Skip,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Saved {
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) pen: Style,
    pub(crate) drawing: [bool; 2],
    pub(crate) shifted: bool,
}

/// The longest `OSC` that is told; a longer one is left out.
const WORD: usize = 128 * 1024;
/// How many links are known at a time, and how long one may be.
const LINKS: usize = 256;
const LINK: usize = 2048;
/// The most cells kept: at four bytes each what WebGPU lets a shader read of one buffer on every device,
/// 128 MiB.
const CELLS: usize = 32 << 20;
/// A sweep is to find so many numbers free. After one that did not, as many things are met before the next.
const FEW: usize = 4096;
const KNOWN: usize = 64;

/// A terminal: a grid, and what bytes do to it.
#[derive(Debug)]
pub struct Terminal {
    pub(crate) grid: Grid,
    glyphs: Glyphs,
    pub(crate) styles: Styles,
    live: [Live; 3],
    /// Characters that take one cell and their numbers, each where its last bits say.
    known: [(char, u16); KNOWN],
    /// How many things find no number before a sweep is tried again: of the glyphs and of the styles.
    rests: [usize; 2],
    history: usize,
    /// The cursor. `x` may be one past the last column: the next character begins a row.
    pub(crate) x: usize,
    pub(crate) y: usize,
    /// The rows that scroll: from the first to the last.
    pub(crate) first: usize,
    pub(crate) last: usize,
    pub(crate) pen: Style,
    /// The number of the pen's style, and what is left where something is erased, once asked for.
    pen_number: Option<u16>,
    blank: Option<Cell>,
    /// Of the screen, and of the other one.
    pub(crate) saved: [Saved; 2],
    /// Which of the two character sets draw lines, and whether the second is in use.
    pub(crate) drawing: [bool; 2],
    pub(crate) shifted: bool,
    pub(crate) tabs: Vec<bool>,
    pub(crate) modes: Modes,
    pub(crate) held: bool,
    pub(crate) state: State,
    pub(crate) args: Args,
    /// The `?`, `>`, `<` or `=` of a control sequence, and the byte before its last.
    pub(crate) private: u8,
    pub(crate) between: u8,
    part: [u8; 4],
    parts: usize,
    pub(crate) word: Vec<u8>,
    pub(crate) word_lost: bool,
    /// The character just printed, with nothing after it: it can be asked for again.
    pub(crate) printed: Option<char>,
    links: Vec<Vec<u8>>,
    next_link: usize,
}

impl Terminal {
    /// An empty screen, with at most so many rows kept of what leaves it. Takes all the memory it will ever have,
    /// but for another size.
    #[must_use]
    pub fn new(size: Size, history: u16) -> Self {
        let size = size.fit();
        let (columns, rows) = (usize::from(size.columns), usize::from(size.rows));
        let history = usize::from(history);
        let mut links = Vec::with_capacity(LINKS);
        links.resize_with(LINKS, || Vec::with_capacity(LINK));
        Self {
            grid: grid(columns, rows, history),
            glyphs: Glyphs::new(),
            styles: Styles::new(),
            live: [Live::new(), Live::new(), Live::new()],
            known: [('\0', 0); KNOWN],
            rests: [0; 2],
            history,
            x: 0,
            y: 0,
            first: 0,
            last: rows - 1,
            pen: Style::default(),
            pen_number: Some(0),
            blank: Some([0; 4]),
            saved: [Saved::default(); 2],
            drawing: [false; 2],
            shifted: false,
            tabs: stops(columns),
            modes: Modes::default(),
            held: false,
            state: State::Ground,
            args: Args::default(),
            private: 0,
            between: 0,
            part: [0; 4],
            parts: 0,
            word: Vec::with_capacity(WORD),
            word_lost: false,
            printed: None,
            links,
            next_link: 0,
        }
    }

    /// Its size.
    #[must_use]
    pub fn size(&self) -> Size {
        Size {
            columns: self.grid.columns as u16,
            rows: self.grid.rows as u16,
        }
    }

    /// How many cells there are in all, and so how many a drawer that mirrors them needs room for.
    #[must_use]
    pub fn cells(&self) -> usize {
        (self.grid.ring + self.grid.rows) * self.grid.columns
    }

    /// The rows that go round, those of the screen among them; the other screen's lie after them.
    #[must_use]
    pub fn ring(&self) -> usize {
        self.grid.ring
    }

    /// Among all rows, the one that is `up` above the screen's first.
    #[must_use]
    pub fn row(&self, up: usize) -> usize {
        if self.grid.other {
            self.grid.ring
        } else {
            self.grid.above(up.min(self.grid.history))
        }
    }

    /// How many rows there are above the screen.
    #[must_use]
    pub fn history(&self) -> usize {
        if self.grid.other {
            0
        } else {
            self.grid.history
        }
    }

    /// How many rows ever left the screen upwards: so what is looked at up there can be stayed with.
    #[must_use]
    pub fn gone(&self) -> u64 {
        self.grid.gone
    }

    /// Whether the other screen is seen, which keeps nothing of what leaves it.
    #[must_use]
    pub fn is_other(&self) -> bool {
        self.grid.other
    }

    /// The cells of row `y`, counted down from the one `up` above the screen's first.
    #[must_use]
    pub fn line(&self, up: usize, y: usize) -> &[Cell] {
        if self.grid.other {
            return self.grid.row(self.grid.ring + y.min(self.grid.rows - 1));
        }
        self.grid.row((self.row(up) + y) % self.grid.ring)
    }

    /// Whether that row goes on where the one before it ended.
    #[must_use]
    pub fn goes_on(&self, up: usize, y: usize) -> bool {
        let row = if self.grid.other {
            self.grid.ring + y.min(self.grid.rows - 1)
        } else {
            (self.row(up) + y) % self.grid.ring
        };
        self.grid.wrapped[row]
    }

    /// Where the cursor is, column and row, whether it is seen or not.
    #[must_use]
    pub fn cursor(&self) -> (u16, u16) {
        (self.x.min(self.grid.columns - 1) as u16, self.y as u16)
    }

    /// What the program asked for.
    #[must_use]
    pub fn modes(&self) -> &Modes {
        &self.modes
    }

    /// Whether the program is in the middle of a picture and said so (mode 2026): what is seen should stay.
    #[must_use]
    pub fn is_held(&self) -> bool {
        self.held
    }

    /// Lets go of a picture that was begun and is not ended.
    pub fn release(&mut self) {
        self.held = false;
    }

    /// What the cells' glyph numbers stand for.
    #[must_use]
    pub fn glyphs(&self) -> &Glyphs {
        &self.glyphs
    }

    /// What the cells' style numbers stand for.
    #[must_use]
    pub fn styles(&self) -> &Styles {
        &self.styles
    }

    /// The styles that may have changed since this was asked last.
    pub fn take_styles(&mut self) -> Range<u16> {
        self.styles.take_fresh()
    }

    /// The address of a link, by the number a style has.
    #[must_use]
    pub fn link(&self, number: u16) -> &[u8] {
        let at = usize::from(number).checked_sub(1);
        at.and_then(|at| self.links.get(at))
            .map_or(&[], Vec::as_slice)
    }

    /// Tells the changed cells of `rows` rows from the one `up` above the screen's first, and takes them as told:
    /// each piece with its place among all the cells, and the glyphs that its numbers stand for.
    pub fn take_changes(
        &mut self,
        up: usize,
        rows: usize,
        mut each: impl FnMut(&Glyphs, usize, &[Cell]),
    ) {
        let (up, glyphs) = (up.min(self.grid.history), &self.glyphs);
        self.grid
            .take(up, rows, |at, cells| each(glyphs, at, cells));
    }

    /// Among all rows, the screen's row `y`.
    #[must_use]
    pub fn row_of(&self, y: usize) -> usize {
        let y = y.min(self.grid.rows - 1);
        if self.grid.other {
            self.grid.ring + y
        } else {
            (self.row(0) + y) % self.grid.ring
        }
    }

    /// Has one of all rows be told again: something was laid over it.
    pub fn refresh_row(&mut self, row: usize) {
        if row < self.grid.ring + self.grid.rows {
            self.grid.change(row, 0..self.grid.columns);
        }
    }

    /// Has everything be told again, to a drawer that begins anew.
    pub fn refresh(&mut self) {
        self.grid.refresh();
        self.styles.refresh();
    }

    /// What stands in a cell, as text: nothing for the right half of a wide character.
    pub fn text(&self, cell: Cell, mut each: impl FnMut(char)) {
        match self.glyphs.get(glyph(cell)) {
            Glyph::Blank => each(' '),
            Glyph::One(c) => each(c),
            Glyph::Right(_) => {}
            Glyph::Cluster(all) => all.iter().for_each(|c| each(*c)),
        }
    }

    /// Does while nothing comes what it would otherwise have to do once its tables are full: finds the numbers
    /// that no cell holds any more. Looks at every cell, if at all.
    pub fn tidy(&mut self) {
        if self.glyphs.is_half_full() {
            self.sweep_glyphs();
        }
        if self.styles.is_half_full() {
            self.sweep_styles();
        }
    }

    /// Reads bytes, cut anywhere. How many it read: all, or fewer where a picture was just finished
    /// (mode 2026 let go), so that it can be looked at before the next is begun.
    pub fn read(&mut self, bytes: &[u8], outside: &mut impl Outside) -> usize {
        let mut rest = bytes;
        while !rest.is_empty() {
            let held = self.held;
            rest = match self.state {
                State::Ground => self.ground(rest, outside),
                State::Character => self.character(rest),
                _ => self.sequence(rest, outside),
            };
            if held && !self.held {
                break;
            }
        }
        bytes.len() - rest.len()
    }

    fn ground<'a>(&mut self, bytes: &'a [u8], outside: &mut impl Outside) -> &'a [u8] {
        let run = plain(bytes);
        if run > 0 {
            let (run, rest) = bytes.split_at(run);
            if self.drawing[usize::from(self.shifted)] || self.modes.insert {
                for byte in run {
                    self.print(self.drawn(*byte));
                }
            } else {
                self.print_run(run);
            }
            return rest;
        }
        let Some((&first, rest)) = bytes.split_first() else {
            return bytes;
        };
        match first {
            0x1b => {
                self.state = State::Escape;
                rest
            }
            0..0x80 => {
                self.control(first, outside);
                rest
            }
            _ => match read(bytes) {
                Read::One(c, took) => {
                    if !self.print_known(c) {
                        self.print(c);
                    }
                    &bytes[took..]
                }
                Read::Bad(took) => {
                    self.print(char::REPLACEMENT_CHARACTER);
                    &bytes[took..]
                }
                Read::Cut => {
                    self.parts = bytes.len().min(3);
                    self.part[..self.parts].copy_from_slice(&bytes[..self.parts]);
                    self.state = State::Character;
                    &[]
                }
            },
        }
    }

    /// The next byte of a character that was cut. At most three are kept: with a fourth it is whole or none.
    fn character<'a>(&mut self, bytes: &'a [u8]) -> &'a [u8] {
        let Some((&next, rest)) = bytes.split_first() else {
            return bytes;
        };
        self.part[self.parts] = next;
        match read(&self.part[..=self.parts]) {
            Read::Cut => {
                self.parts += 1;
                rest
            }
            Read::One(c, _) => {
                self.state = State::Ground;
                self.print(c);
                rest
            }
            // The byte that came now did not fit: it is read again by itself.
            Read::Bad(_) => {
                self.state = State::Ground;
                self.print(char::REPLACEMENT_CHARACTER);
                bytes
            }
        }
    }

    pub(crate) fn control(&mut self, byte: u8, outside: &mut impl Outside) {
        let edge = self.grid.columns - 1;
        self.printed = None;
        match byte {
            0x07 => outside.bell(),
            0x08 => self.x = self.x.min(edge).saturating_sub(1),
            b'\t' => self.tab(1),
            b'\n' | 0x0b | 0x0c => {
                if self.modes.newline {
                    self.x = 0;
                }
                self.feed(false);
                self.x = self.x.min(edge);
            }
            b'\r' => self.x = 0,
            0x0e => self.shifted = true,
            0x0f => self.shifted = false,
            _ => {}
        }
    }

    /// The number of the link whose address stands in the word from `start`.
    pub(crate) fn link_to(&mut self, start: usize) -> u16 {
        let address = self.word.get(start..).unwrap_or_default();
        if address.is_empty() || address.len() > LINK {
            return 0;
        }
        if let Some(at) = self.links.iter().position(|link| link == address) {
            return at as u16 + 1;
        }
        let at = self.next_link;
        self.next_link = (at + 1) % LINKS;
        // The oldest gives its place, and the cells that had it lead nowhere, not to another's address.
        self.styles.unlink(at as u16 + 1);
        self.links[at].clear();
        self.links[at].extend_from_slice(address);
        at as u16 + 1
    }

    // Numbers.

    pub(crate) fn pen(&mut self) -> u16 {
        if let Some(number) = self.pen_number {
            return number;
        }
        let number = self.number(self.pen);
        self.pen_number = Some(number);
        number
    }

    /// What is left where something is erased: nothing, on the pen's ground.
    pub(crate) fn blank(&mut self) -> Cell {
        if let Some(blank) = self.blank {
            return blank;
        }
        let number = self.number(Style {
            ground: self.pen.ground,
            ..Style::default()
        });
        let blank = cell(0, number);
        self.blank = Some(blank);
        blank
    }

    pub(crate) fn pick(&mut self, change: impl FnOnce(&mut Style)) {
        let ground = self.pen.ground;
        change(&mut self.pen);
        self.pen_number = None;
        if self.pen.ground != ground {
            self.blank = None;
        }
    }

    fn number(&mut self, wanted: Style) -> u16 {
        if let Some(number) = self.styles.number(wanted) {
            return number;
        }
        if self.rests[1] > 0 {
            self.rests[1] -= 1;
            return 0;
        }
        self.sweep_styles();
        self.styles.number(wanted).unwrap_or(0)
    }

    /// Takes back the styles that nobody has; if those are few, the colours of what scrolled out longest ago.
    fn sweep_styles(&mut self) {
        self.grid.live(&mut self.live, style);
        for live in &mut self.live {
            live.mark(self.pen_number.unwrap_or(0));
            live.mark(self.blank.map_or(0, style));
        }
        let enough = |live: &Live| live.count() + FEW <= usize::from(Styles::MOST);
        let [screens, newer, all] = &self.live;
        let live = if enough(all) {
            all
        } else {
            let older = enough(newer);
            self.grid.fade(!older);
            if older { newer } else { screens }
        };
        if self.styles.sweep(live) < FEW {
            // The screen itself has nearly as many as there can be.
            self.rests[1] = FEW;
        }
    }

    fn glyph(&mut self, c: char) -> (u16, Takes) {
        if let Some(found) = self.glyphs.number(c) {
            return found;
        }
        self.make_room();
        let found = self.glyphs.number(c);
        found.unwrap_or((Glyphs::UNKNOWN, Takes::One))
    }

    /// Sweeps the glyphs, unless that was of no use a moment ago.
    fn make_room(&mut self) {
        if self.rests[0] > 0 {
            self.rests[0] -= 1;
        } else {
            self.sweep_glyphs();
        }
    }

    /// Takes back the glyphs that no cell holds; if those are few, forgets what scrolled out longest ago.
    fn sweep_glyphs(&mut self) {
        self.known = [('\0', 0); KNOWN];
        self.grid.live(&mut self.live, glyph);
        let enough = |live: &Live| live.count() + FEW <= usize::from(Glyphs::MOST);
        let [screens, newer, all] = &self.live;
        let forgets = if enough(all) {
            0
        } else {
            1 + usize::from(!enough(newer))
        };
        if forgets > 0 {
            self.grid.forget(forgets == 2);
        }
        let live = [all, newer, screens][forgets];
        if self.glyphs.sweep(live) < FEW {
            self.rests[0] = FEW;
        }
    }

    // Printing.

    /// A run of plain characters, each its own number.
    fn print_run(&mut self, mut run: &[u8]) {
        let pen = self.pen();
        let [low, high] = pen.to_le_bytes();
        let columns = self.grid.columns;
        self.printed = run.last().map(|last| char::from(*last));
        while !run.is_empty() {
            if self.x >= columns {
                if self.modes.wrap {
                    self.x = 0;
                    self.feed(true);
                } else {
                    // Each takes the last column; the last of them stays.
                    self.x = columns - 1;
                    run = &run[run.len() - 1..];
                }
            }
            let (now, later) = run.split_at(run.len().min(columns - self.x));
            let row = self.grid.at(self.y);
            let end = self.x + now.len();
            self.grid.part(&self.glyphs, row, self.x, cell(0, pen));
            self.grid.part(&self.glyphs, row, end, cell(0, pen));
            for (cell, byte) in self.grid.change(row, self.x..end).iter_mut().zip(now) {
                *cell = [*byte, 0, low, high];
            }
            self.x = end;
            run = later;
        }
    }

    /// A character in the set that is in use.
    fn drawn(&self, byte: u8) -> char {
        const LINES: [char; 31] = [
            '◆', '▒', '␉', '␌', '␍', '␊', '°', '±', '␤', '␋', '┘', '┐', '┌', '└', '┼', '⎺', '⎻',
            '─', '⎼', '⎽', '├', '┤', '┴', '┬', '│', '≤', '≥', 'π', '≠', '£', '·',
        ];
        let line = byte.checked_sub(0x60).map(usize::from);
        match line.and_then(|at| LINES.get(at)) {
            Some(line) if self.drawing[usize::from(self.shifted)] => *line,
            _ => char::from(byte),
        }
    }

    /// The short way for a character that is known to take one cell: lines and frames are made of a few of them.
    /// False if it is not that simple.
    fn print_known(&mut self, c: char) -> bool {
        let (known, number) = self.known[c as usize % KNOWN];
        let (true, false, Some(pen)) = (known == c, self.modes.insert, self.pen_number) else {
            return false;
        };
        if self.x >= self.grid.columns {
            return false;
        }
        let row = self.grid.at(self.y);
        self.grid.part(&self.glyphs, row, self.x, cell(0, pen));
        self.grid.part(&self.glyphs, row, self.x + 1, cell(0, pen));
        self.grid.change(row, self.x..self.x + 1)[0] = cell(number, pen);
        self.printed = Some(c);
        self.x += 1;
        true
    }

    pub(crate) fn print(&mut self, c: char) {
        // A control character of eight bits means nothing here.
        if matches!(c, '\u{80}'..='\u{9f}') {
            return;
        }
        let (number, takes) = self.glyph(c);
        let wide = match takes {
            Takes::None => return self.mark(c),
            Takes::One => {
                self.known[c as usize % KNOWN] = (c, number);
                1
            }
            Takes::Two(_) => 2,
        };
        self.printed = Some(c);
        let columns = self.grid.columns;
        if self.x + wide > columns {
            if self.modes.wrap {
                if self.x < columns {
                    // A wide one that does not fit leaves the last cell in its looks.
                    let pen = self.pen();
                    let row = self.grid.at(self.y);
                    self.grid.change(row, self.x..columns).fill(cell(0, pen));
                }
                self.x = 0;
                self.feed(true);
            } else {
                self.x = columns - 1;
                if wide == 2 {
                    return;
                }
            }
        }
        if self.modes.insert {
            let blank = self.blank();
            self.insert(wide, blank);
        }
        let pen = self.pen();
        let row = self.grid.at(self.y);
        let end = self.x + wide;
        self.grid.part(&self.glyphs, row, self.x, cell(0, pen));
        self.grid.part(&self.glyphs, row, end, cell(0, pen));
        let cells = self.grid.change(row, self.x..end);
        cells[0] = cell(number, pen);
        if let (Takes::Two(right), Some(second)) = (takes, cells.get_mut(1)) {
            *second = cell(right, pen);
        }
        self.x = end;
    }

    /// Puts what takes no room onto the character before the cursor.
    fn mark(&mut self, c: char) {
        let row = self.grid.at(self.y);
        let Some(mut x) = self.x.checked_sub(1) else {
            return;
        };
        if x > 0 && self.glyphs.is_right(glyph(self.grid.row(row)[x])) {
            x -= 1;
        }
        let there = self.grid.row(row)[x];
        let mut with = self.glyphs.with(glyph(there), c);
        if with.is_none() {
            self.make_room();
            with = self.glyphs.with(glyph(there), c);
        }
        if let Some(number) = with.filter(|number| *number != glyph(there)) {
            self.grid.change(row, x..x + 1)[0] = cell(number, style(there));
        }
    }

    /// A row down, scrolling at the last that scrolls. `wraps`: what is printed goes on there.
    pub(crate) fn feed(&mut self, wraps: bool) {
        if self.y == self.last {
            let blank = self.blank();
            if self.first == 0 {
                self.grid.push(self.last, blank);
            } else {
                self.grid.up(self.first..self.last + 1, 1, blank);
            }
        } else {
            self.y = (self.y + 1).min(self.grid.rows - 1);
        }
        let row = self.grid.at(self.y);
        self.grid.wrapped[row] = wraps;
    }

    pub(crate) fn erase(&mut self, y: usize, columns: Range<usize>, begins: bool) {
        if columns.is_empty() {
            return;
        }
        let blank = self.blank();
        let row = self.grid.at(y);
        self.grid.part(&self.glyphs, row, columns.start, blank);
        self.grid.part(&self.glyphs, row, columns.end, blank);
        self.grid.change(row, columns).fill(blank);
        if begins {
            self.grid.wrapped[row] = false;
        }
    }

    /// Makes room for `count` cells at the cursor.
    pub(crate) fn insert(&mut self, count: usize, blank: Cell) {
        let columns = self.grid.columns;
        self.x = self.x.min(columns - 1);
        let row = self.grid.at(self.y);
        self.grid.part(&self.glyphs, row, self.x, blank);
        let cells = self.grid.change(row, self.x..columns);
        let count = count.min(cells.len());
        cells.copy_within(..cells.len() - count, count);
        cells[..count].fill(blank);
        if let Some(last) = cells.last_mut()
            && self.glyphs.is_wide(glyph(*last))
        {
            *last = blank;
        }
    }

    pub(crate) fn delete(&mut self, count: usize) {
        let columns = self.grid.columns;
        self.x = self.x.min(columns - 1);
        let blank = self.blank();
        let row = self.grid.at(self.y);
        let count = count.min(columns - self.x);
        self.grid.part(&self.glyphs, row, self.x, blank);
        self.grid.part(&self.glyphs, row, self.x + count, blank);
        let cells = self.grid.change(row, self.x..columns);
        cells.copy_within(count.., 0);
        let left = cells.len() - count;
        cells[left..].fill(blank);
    }

    /// Another size. What was printed is laid anew to its width; the other screen is cut or widened, as its program
    /// draws it again. Takes memory.
    pub fn resize(&mut self, size: Size) {
        let size = size.fit();
        if size == self.size() {
            return;
        }
        let (columns, rows) = (usize::from(size.columns), usize::from(size.rows));
        let mut new = grid(columns, rows, self.history);
        for y in 0..rows.min(self.grid.rows) {
            let from = self.grid.row(self.grid.ring + y);
            let wide = columns.min(from.len());
            let to = new.change(new.ring + y, 0..wide);
            to.copy_from_slice(&from[..wide]);
            if let Some(last) = to.last_mut()
                && self.glyphs.is_wide(glyph(*last))
            {
                *last = [0; 4];
            }
        }
        // The screen's own cursor: the one in use, or the one it was left with.
        if self.grid.other {
            let saved = (self.saved[0].x, self.saved[0].y.min(self.grid.rows - 1));
            (self.saved[0].x, self.saved[0].y) = self.lay(&mut new, saved);
            (self.x, self.y) = (self.x.min(columns), self.y.min(rows - 1));
            new.other = true;
        } else {
            (self.x, self.y) = self.lay(&mut new, (self.x, self.y));
        }
        new.gone += self.grid.gone;
        self.grid = new;
        (self.first, self.last) = (0, rows - 1);
        self.tabs = stops(columns);
        self.held = false;
    }

    /// Lays the rows of the ring into another, and says where the cursor is there.
    fn lay(&self, to: &mut Grid, (x, y): (usize, usize)) -> (usize, usize) {
        let from = &self.grid;
        let start = from.above(from.history);
        let lies = |at: usize| (start + at) % from.ring;
        // Nothing beneath the last written row and the cursor.
        let written = |y: &usize| from.length(lies(from.history + y)) > 0;
        let end = (0..from.rows).rev().find(written).unwrap_or(0).max(y);
        let all = from.history + end + 1;
        // Where it writes there; how many rows it made, and which of them were the screen's first and the cursor's.
        let (mut column, mut row, mut made) = (0, 0, 0);
        let (mut first, mut cursor) = (0, (0, 0));
        let mut next = |to: &mut Grid, row: &mut usize, wraps: bool| {
            if *row + 1 == to.rows {
                to.push(to.rows - 1, [0; 4]);
            } else {
                *row += 1;
            }
            let lies = to.at(*row);
            to.wrapped[lies] = wraps;
            made += 1;
            made
        };
        let mut now = 0;
        for at in 0..all {
            let old = lies(at);
            if at > 0 && !from.wrapped[old] {
                now = next(to, &mut row, false);
                column = 0;
            }
            if at == from.history {
                first = now;
            }
            let goes_on = at + 1 < all && from.wrapped[lies(at + 1)];
            let here = at == from.history + y;
            // A row that goes on is full, but for a wide character that found no room at its end.
            let mut length = from.length(old);
            if goes_on && length + 1 < from.columns {
                length = from.columns;
            }
            let shown = if here { length.max(x) } else { length };
            if here && x == 0 {
                cursor = (column, now);
            }
            for (at, cell) in from.row(old).iter().take(shown).enumerate() {
                let wide = 1 + usize::from(self.glyphs.is_wide(glyph(*cell)));
                if column + wide > to.columns {
                    now = next(to, &mut row, true);
                    column = 0;
                }
                let lies = to.at(row);
                to.change(lies, column..column + 1)[0] = *cell;
                column += 1;
                if here && at + 1 == x {
                    cursor = (column, now);
                }
            }
        }
        // The screen keeps its first row where what is on it leaves room beneath.
        if end + 1 < from.rows {
            let down = (row + first).saturating_sub(now).min(row);
            for _ in 0..down {
                to.push(to.rows - 1, [0; 4]);
            }
            row -= down;
        }
        (cursor.0, (row + cursor.1).saturating_sub(now))
    }
}

/// A grid of this size, with as much history as there may be cells.
fn grid(columns: usize, rows: usize, history: usize) -> Grid {
    Grid::new(columns, rows, history.min(CELLS / columns - 2 * rows))
}

/// A stop at every eighth column.
fn stops(columns: usize) -> Vec<bool> {
    let mut tabs = vec![false; columns];
    tabs.iter_mut().step_by(8).for_each(|stop| *stop = true);
    tabs
}
