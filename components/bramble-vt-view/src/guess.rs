//! What is typed, shown before the program says it.
//!
//! A program far away or slow shows a letter late. So a plain letter at the end of a line is laid over the terminal at once, and
//! taken off again as soon as the program wrote it itself, or something else. The terminal is not touched: it holds what
//! the program said and nothing more.
//!
//! **Never where nothing is echoed.** What is typed after anything but a plain letter may be a password or a command of one key, so
//! nothing is shown until the program has echoed one of the letters since. That one also says in which style.

use bramble_vt::{Cell, Terminal, cell, glyph, style};

/// Two at the row's end are the program's: it may break the line there.
const EDGE: usize = 2;
/// The most letters ahead of the program.
const MOST: usize = 64;
/// An echo as quick as this needs no help, in nanoseconds. One is waited for three times as long as the last took and at
/// least so long; and if none is known, that long.
const QUICK: u64 = 30_000_000;
const LEAST: u64 = 600_000_000;
const FIRST: u64 = 3_000_000_000;
/// So many echoes are kept of how long each took. That is told after the first few, and then after so many new ones: who types
/// fast has several letters echoed in one picture, which count as one, and may never come to more than those few.
const KEPT: usize = 64;
const SOON: usize = 4;
const EACH: usize = 16;

/// What is laid over the terminal's cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Over {
    /// Where it begins: column and row.
    pub at: (u16, u16),
    cells: [Cell; MOST + 1],
    count: usize,
    /// By how many columns the terminal's own cursor is further.
    pub ahead: u16,
}

impl Over {
    /// The cells.
    #[must_use]
    pub fn cells(&self) -> &[Cell] {
        &self.cells[..self.count]
    }
}

/// The letters that were typed and are not echoed yet.
#[derive(Debug)]
pub struct Guess {
    /// Each with its time.
    letters: Vec<(u8, u64)>,
    /// The column where the first of them belongs, if that is known.
    column: Option<usize>,
    /// Letters were echoed since the last key that was none; in this style.
    is_trusted: bool,
    ink: u16,
    /// How long an echo takes; nought if that is not known.
    delay: u64,
    /// When something was typed last whose effect is not known.
    unknown: Option<u64>,
    /// How long the last echoes took, in milliseconds, and how many there were.
    took: [u16; KEPT],
    count: usize,
    is_new: bool,
}

impl Default for Guess {
    fn default() -> Self {
        Self {
            letters: Vec::with_capacity(MOST),
            column: None,
            is_trusted: false,
            ink: 0,
            delay: 0,
            unknown: None,
            took: [0; KEPT],
            count: 0,
            is_new: false,
        }
    }
}

impl Guess {
    /// This was typed, before the program had it.
    pub fn typed(&mut self, bytes: &[u8], terminal: &Terminal, now: u64) {
        if !bytes.iter().all(|byte| matches!(byte, b' '..=b'~')) || bytes.len() > MOST {
            self.forget(now);
            self.is_trusted = false;
            return;
        }
        let last = self.letters.last();
        let is_late = last.is_some_and(|(_, then)| now.saturating_sub(*then) > self.patience());
        // A space bar that is held may mean something else than spaces.
        let is_held = bytes == b" " && last.is_some_and(|(letter, _)| *letter == b' ');
        if is_late || is_held || self.letters.len() + bytes.len() > MOST {
            self.forget(now);
        }
        if self.letters.is_empty() {
            // All that was typed before has had its effect, by the time that takes here: so it belongs at the cursor.
            let while_ = (self.delay + self.delay / 2).max(100_000_000);
            let is_known = (self.unknown).is_none_or(|then| now.saturating_sub(then) > while_);
            self.column = is_known.then(|| terminal.cursor().0.into());
        }
        self.letters.extend(bytes.iter().map(|byte| (*byte, now)));
    }

    /// What was typed is no letter to be looked for any more.
    fn forget(&mut self, now: u64) {
        self.letters.clear();
        self.column = None;
        self.unknown = Some(now);
    }

    fn patience(&self) -> u64 {
        if self.delay == 0 {
            FIRST
        } else {
            (3 * self.delay).clamp(LEAST, FIRST)
        }
    }

    /// Whether something is shown that is to be taken back if its echo does not come.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        self.is_seen() && !self.letters.is_empty()
    }

    /// Whether letters are shown before their echo: they were echoed, and too late.
    fn is_seen(&self) -> bool {
        self.is_trusted && self.delay >= QUICK
    }

    /// Compares with what the terminal shows now, and gives what is to be laid over it.
    pub fn look(&mut self, terminal: &Terminal, now: u64) -> Option<Over> {
        let (oldest, last) = (self.letters.first()?.1, self.letters.last()?.1);
        let (x, y) = terminal.cursor();
        let (x, row) = (usize::from(x), terminal.line(0, y.into()));
        let count = self.echoed(x, row).or_else(|| self.found(x, row));
        if let Some(count) = count.filter(|count| *count > 0) {
            // A space is seen by nobody: that it was echoed says nothing.
            let letter = (0..count).rev().find(|at| self.letters[*at].0 != b' ');
            if let Some(at) = letter {
                self.is_trusted = true;
                self.ink = style(row[x - count + at]);
                let took = now.saturating_sub(self.letters[at].1).max(1);
                self.delay = if self.delay == 0 {
                    took
                } else {
                    (3 * self.delay + took) / 4
                };
                self.counts(took);
            }
            (self.column, self.unknown) = (Some(x), None);
            self.letters.drain(..count);
        } else if now.saturating_sub(oldest) > self.patience() {
            // It is not echoed, whatever is typed; or it takes longer than it did.
            self.forget(last);
            (self.is_trusted, self.delay) = (false, 0);
        }
        // While something else is there than the letters say, nothing is shown.
        count?;
        if !self.is_seen() {
            return None;
        }
        self.over((x, y), row, terminal.modes().cursor)
    }

    fn counts(&mut self, took: u64) {
        self.took[self.count % KEPT] = u16::try_from(took / 1_000_000).unwrap_or(u16::MAX);
        self.count += 1;
        self.is_new = self.count == SOON || self.count.is_multiple_of(EACH);
    }

    /// From a letter that was typed to the picture with its echo, in milliseconds, in the middle of the last ones and at the
    /// longest: after the first few, and once after every so many.
    pub fn echoes(&mut self) -> Option<(u16, u16)> {
        if !std::mem::take(&mut self.is_new) {
            return None;
        }
        let mut took = self.took;
        let took = &mut took[..self.count.min(KEPT)];
        took.sort_unstable();
        Some((*took.get(took.len() / 2)?, *took.last()?))
    }

    /// How many of the letters stand where they belong, the cursor after them; none if something else is there.
    fn echoed(&self, x: usize, row: &[Cell]) -> Option<usize> {
        let column = self.column?;
        let count = x.checked_sub(column)?;
        (count <= self.letters.len() && self.are(count, x, row)).then_some(count)
    }

    /// How many of the letters stand before the cursor, where it is not known where they belong. Two that differ are
    /// asked for: one may have been there before.
    fn found(&self, x: usize, row: &[Cell]) -> Option<usize> {
        let differ = |count: usize| {
            let mut seen = self.letters[..count]
                .iter()
                .filter(|(letter, _)| *letter != b' ');
            let first = seen.next();
            seen.any(|(letter, _)| Some(*letter) != first.map(|(letter, _)| *letter))
        };
        (2..=self.letters.len().min(x))
            .rev()
            .find(|count| differ(*count) && self.are(*count, x, row))
    }

    /// Whether the first of the letters end at column `x`, and the row there.
    fn are(&self, count: usize, x: usize, row: &[Cell]) -> bool {
        let is_same = |(cell, (letter, _)): (&Cell, &(u8, u64))| {
            glyph(*cell) == u16::from(*letter) || is_blank(*cell) && *letter == b' '
        };
        let mut there = row[x - count..x].iter().zip(&self.letters);
        there.all(is_same) && row[x..].iter().all(|cell| is_blank(*cell))
    }

    fn over(&self, (x, y): (usize, u16), row: &[Cell], has_cursor: bool) -> Option<Over> {
        let count = self.letters.len();
        if count == 0 || x + count + EDGE >= row.len() {
            return None;
        }
        let mut over = Over {
            at: (x as u16, y),
            cells: [[0; 4]; MOST + 1],
            count,
            ahead: if has_cursor { count as u16 } else { 0 },
        };
        for (cell_, (letter, _)) in over.cells.iter_mut().zip(&self.letters) {
            *cell_ = cell(u16::from(*letter), self.ink);
        }
        // A program that draws a cursor of its own has it where the next letter goes: it goes along.
        if !has_cursor && style(row[x]) != style(row[x + 1]) {
            over.cells[count] = row[x];
            over.count += 1;
        }
        Some(over)
    }
}

/// Whether nothing stands there, or a space.
fn is_blank(cell: Cell) -> bool {
    matches!(glyph(cell), 0 | 0x20)
}
