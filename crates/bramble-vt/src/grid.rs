//! The cells: the screen and what scrolled out of it in one ring, and the other screen after it.

use crate::cell::{Cell, glyph, style};
use crate::glyph::Glyphs;
use crate::index::Live;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

/// Columns of a row that are not as they were when they were last taken: from the one to before the other.
/// Nothing where the first is not the smaller.
type Span = (u16, u16);
const SAME: Span = (u16::MAX, 0);

/// Two changed pieces with no more cells than this between them are told as one: a call costs more than the bytes.
const NEAR: usize = 128;

#[derive(Debug)]
pub(crate) struct Grid {
    pub(crate) columns: usize,
    pub(crate) rows: usize,
    /// Row after row: the ring's, then the other screen's.
    cells: Vec<Cell>,
    /// Of each row, whether it goes on where the one before it ended.
    pub(crate) wrapped: Vec<bool>,
    changed: Vec<Span>,
    /// How many rows the ring has.
    pub(crate) ring: usize,
    /// The row of the ring that is the screen's first.
    top: usize,
    /// How many rows above the screen are kept.
    pub(crate) history: usize,
    /// How many rows ever left the screen upwards.
    pub(crate) gone: u64,
    /// Whether the other screen is the one that is seen.
    pub(crate) other: bool,
}

impl Grid {
    pub(crate) fn new(columns: usize, rows: usize, history: usize) -> Self {
        let ring = rows + history;
        let all = ring + rows;
        Self {
            columns,
            rows,
            cells: vec![[0; 4]; all * columns],
            wrapped: vec![false; all],
            changed: vec![(0, columns as u16); all],
            ring,
            top: 0,
            history: 0,
            gone: 0,
            other: false,
        }
    }

    /// Where the screen's row `y` lies among the rows.
    pub(crate) fn at(&self, y: usize) -> usize {
        if self.other {
            return self.ring + y;
        }
        let row = self.top + y;
        if row < self.ring {
            row
        } else {
            row - self.ring
        }
    }

    /// Where the row lies that is this many above the screen's first.
    pub(crate) fn above(&self, up: usize) -> usize {
        (self.top + self.ring - up % self.ring) % self.ring
    }

    fn cells_of(&self, row: usize) -> Range<usize> {
        row * self.columns..(row + 1) * self.columns
    }

    /// The cells of a row, by where it lies.
    pub(crate) fn row(&self, row: usize) -> &[Cell] {
        &self.cells[self.cells_of(row)]
    }

    /// Cells of a row, which are changed by whoever asks.
    pub(crate) fn change(&mut self, row: usize, columns: Range<usize>) -> &mut [Cell] {
        let span = &mut self.changed[row];
        *span = (
            span.0.min(columns.start as u16),
            span.1.max(columns.end as u16),
        );
        let start = row * self.columns;
        &mut self.cells[start + columns.start..start + columns.end]
    }

    /// Empties a row that begins anew.
    pub(crate) fn clear(&mut self, row: usize, with: Cell) {
        self.wrapped[row] = false;
        self.change(row, 0..self.columns).fill(with);
    }

    /// Copies one row over another.
    fn copy(&mut self, from: usize, to: usize) {
        self.changed[to] = (0, self.columns as u16);
        self.wrapped[to] = self.wrapped[from];
        let from = self.cells_of(from);
        self.cells.copy_within(from, to * self.columns);
    }

    /// The first `last + 1` rows of the screen go up by one, the first out of it; the freed row is empty.
    pub(crate) fn push(&mut self, last: usize, with: Cell) {
        if self.other {
            self.up(0..last + 1, 1, with);
            return;
        }
        self.top = if self.top + 1 == self.ring {
            0
        } else {
            self.top + 1
        };
        self.history = (self.history + 1).min(self.ring - self.rows);
        self.gone += 1;
        // What stands below them stays where it was seen.
        for y in (last + 1..self.rows).rev() {
            self.copy(self.at(y - 1), self.at(y));
        }
        self.clear(self.at(last), with);
    }

    /// Moves rows of the screen up by `by` within `rows`; nothing is kept of what leaves.
    pub(crate) fn up(&mut self, rows: Range<usize>, by: usize, with: Cell) {
        let by = by.min(rows.len());
        for y in rows.start..rows.end - by {
            self.copy(self.at(y + by), self.at(y));
        }
        for y in rows.end - by..rows.end {
            self.clear(self.at(y), with);
        }
    }

    /// The same downwards.
    pub(crate) fn down(&mut self, rows: Range<usize>, by: usize, with: Cell) {
        let by = by.min(rows.len());
        for y in (rows.start + by..rows.end).rev() {
            self.copy(self.at(y - by), self.at(y));
        }
        for y in rows.start..rows.start + by {
            self.clear(self.at(y), with);
        }
    }

    /// Tells the changed cells of `rows` rows, the first of them `up` above the screen's, and takes them as told.
    /// Each piece comes with its place among all the cells.
    pub(crate) fn take(&mut self, up: usize, rows: usize, mut each: impl FnMut(usize, &[Cell])) {
        let mut piece = 0..0;
        let (first, rows) = if self.other {
            (self.ring, rows.min(self.rows))
        } else {
            (self.above(up), rows.min(self.ring))
        };
        for y in 0..rows {
            let row = if self.other {
                first + y
            } else {
                (first + y) % self.ring
            };
            let (from, to) = core::mem::replace(&mut self.changed[row], SAME);
            if from >= to {
                continue;
            }
            let start = row * self.columns;
            let next = start + usize::from(from)..start + usize::from(to);
            if !piece.is_empty() && next.start >= piece.end && next.start - piece.end <= NEAR {
                piece.end = next.end;
                continue;
            }
            if !piece.is_empty() {
                each(piece.start, &self.cells[piece.clone()]);
            }
            piece = next;
        }
        if !piece.is_empty() {
            each(piece.start, &self.cells[piece]);
        }
    }

    /// Has all cells be told again.
    pub(crate) fn refresh(&mut self) {
        self.changed.fill((0, self.columns as u16));
    }

    /// Marks what the cells hold: those of both screens in the first, with the newer half of what is above the
    /// screen in the second, and with the older half too in the third. In one walk, whichever is then used.
    pub(crate) fn live(&self, live: &mut [Live; 3], of: fn(Cell) -> u16) {
        let [screens, newer, all] = live;
        let mark = |live: &mut Live, row: usize| {
            let mut last = 0;
            for cell in self.row(row) {
                let number = of(*cell);
                if number != last {
                    live.mark(number);
                    last = number;
                }
            }
        };
        for live in [&mut *screens, &mut *newer, &mut *all] {
            live.clear();
            live.mark(0);
        }
        for y in 0..self.rows {
            mark(screens, self.ring + y);
            mark(screens, (self.top + y) % self.ring);
        }
        for up in 1..=self.history {
            let live = if up <= self.history / 2 {
                &mut *newer
            } else {
                &mut *all
            };
            mark(live, self.above(up));
        }
        newer.join(screens);
        all.join(newer);
    }

    /// Lets the older half of what is above the screen lose its colours, or all of it.
    pub(crate) fn fade(&mut self, all: bool) {
        let nearest = if all { 1 } else { self.history / 2 + 1 };
        for up in nearest..=self.history {
            let row = self.above(up);
            for cell in self.change(row, 0..self.columns) {
                *cell = [cell[0], cell[1], 0, 0];
            }
        }
    }

    /// Forgets the older half of what is above the screen, or all of it.
    pub(crate) fn forget(&mut self, all: bool) {
        self.history = if all { 0 } else { self.history / 2 };
    }

    /// How many columns of `row` there are without the blank and plain ones at its end.
    pub(crate) fn length(&self, row: usize) -> usize {
        let written = |cell: &Cell| glyph(*cell) != 0 || style(*cell) != 0;
        let last = self.row(row).iter().rposition(written);
        last.map_or(0, |last| last + 1)
    }

    /// Lets a wide character that `column` cuts in two be blank, both halves.
    pub(crate) fn part(&mut self, glyphs: &Glyphs, row: usize, column: usize, with: Cell) {
        if column == 0 || column >= self.columns {
            return;
        }
        if glyphs.is_right(glyph(self.cells[row * self.columns + column])) {
            self.change(row, column - 1..column + 1).fill(with);
        }
    }
}
