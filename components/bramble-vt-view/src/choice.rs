//! What is chosen of a terminal's text, and its words.
//!
//! A row is counted from the first there ever was, so what is chosen stays with its text while the program writes on.

use crate::Over;
use bramble_vt::{Cell, Terminal, glyph, style};

/// A place between two cells: the row, and how many cells are before it there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Place {
    /// Of all rows; below nought when more were asked for than there ever were.
    pub row: i64,
    /// Cells before it.
    pub column: u16,
}

/// By what a choice grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// Cells.
    Cells,
    /// Words.
    Words,
    /// Rows.
    Rows,
}

/// From where to where the person chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    /// By what.
    pub by: By,
    /// Where it was begun.
    pub first: Place,
    /// Where it is now, before or after that.
    pub last: Place,
}

/// The number of the screen's first row.
#[must_use]
pub fn top(terminal: &Terminal) -> i64 {
    terminal.gone().cast_signed()
}

/// The cells of this row, if it is still there.
fn row(terminal: &Terminal, row: i64) -> Option<&[Cell]> {
    let (up, y) = lies(terminal, row)?;
    Some(terminal.line(up, y))
}

fn lies(terminal: &Terminal, row: i64) -> Option<(usize, usize)> {
    let y = row - top(terminal);
    let up = usize::try_from(-y.min(0)).ok()?;
    let y = usize::try_from(y.max(0)).ok()?;
    (up <= terminal.history() && y < terminal.size().rows.into()).then_some((up, y))
}

fn goes_on(terminal: &Terminal, row: i64) -> bool {
    lies(terminal, row).is_some_and(|(up, y)| terminal.goes_on(up, y))
}

/// Whether a cell is a part of a word: an address and a file's name are one.
fn is_word(terminal: &Terminal, cell: Cell) -> bool {
    let mut is = true;
    terminal.text(cell, |c| {
        is &= !c.is_whitespace() && c != '\0' && !"()[]{}<>'\"`,;|".contains(c) && !is_box(c);
    });
    is
}

fn is_box(c: char) -> bool {
    ('\u{2500}'..'\u{25a0}').contains(&c)
}

/// The word around the cell after `at`, over the ends of rows that go on; the cell alone if it is in none.
fn word(terminal: &Terminal, at: Place) -> (Place, Place) {
    let columns = terminal.size().columns;
    let is = |at: Place| {
        let cells = row(terminal, at.row);
        cells.is_some_and(|cells| is_word(terminal, cells[usize::from(at.column)]))
    };
    let at = Place {
        column: at.column.min(columns - 1),
        ..at
    };
    let after = |at: Place| Place {
        column: at.column + 1,
        ..at
    };
    if !is(at) {
        return (at, after(at));
    }
    let (mut first, mut last) = (at, at);
    loop {
        let before = match first.column {
            0 if goes_on(terminal, first.row) => Place {
                row: first.row - 1,
                column: columns - 1,
            },
            0 => break,
            column => Place {
                column: column - 1,
                ..first
            },
        };
        if !is(before) {
            break;
        }
        first = before;
    }
    loop {
        let next = if last.column + 1 < columns {
            after(last)
        } else if goes_on(terminal, last.row + 1) {
            Place {
                row: last.row + 1,
                column: 0,
            }
        } else {
            break;
        };
        if !is(next) {
            break;
        }
        last = next;
    }
    (first, after(last))
}

impl Choice {
    /// Begins at `at`.
    #[must_use]
    pub const fn new(by: By, at: Place) -> Self {
        Self {
            by,
            first: at,
            last: at,
        }
    }

    /// From where to where it is, whichever way it was made. Empty if both are the same.
    #[must_use]
    pub fn whole(&self, terminal: &Terminal) -> (Place, Place) {
        let (first, last) = (self.first.min(self.last), self.first.max(self.last));
        match self.by {
            By::Cells => (first, last),
            By::Words => (word(terminal, first).0, word(terminal, last).1),
            By::Rows => (
                Place { column: 0, ..first },
                Place {
                    column: terminal.size().columns,
                    ..last
                },
            ),
        }
    }

    /// The same as places among the cells seen from `up` rows above the screen on.
    #[must_use]
    pub fn seen(&self, terminal: &Terminal, up: usize) -> (u32, u32) {
        let columns = i64::from(terminal.size().columns);
        let top = top(terminal) - up as i64;
        let place = |at: Place| {
            let place = (at.row - top) * columns + i64::from(at.column);
            place.clamp(0, i64::from(u32::MAX)) as u32
        };
        let (first, last) = self.whole(terminal);
        (place(first), place(last))
    }

    /// Its text: a line for each row, but where one goes on, and no spaces at a line's end.
    #[must_use]
    pub fn text(&self, terminal: &Terminal) -> String {
        let (first, last) = self.whole(terminal);
        // Rows that are gone are not counted through.
        let least = top(terminal) - terminal.history() as i64;
        let mut all = String::new();
        for at in first.row.max(least)..=last.row {
            let Some(cells) = row(terminal, at) else {
                break;
            };
            if !all.is_empty() && !goes_on(terminal, at) {
                all.truncate(all.trim_end_matches(' ').len());
                all.push('\n');
            }
            let from = if at == first.row { first.column } else { 0 };
            let to = if at == last.row {
                last.column.into()
            } else {
                cells.len()
            };
            for cell in &cells[usize::from(from).min(to)..to] {
                terminal.text(*cell, |c| all.push(if c == '\0' { ' ' } else { c }));
            }
        }
        all.truncate(all.trim_end_matches(' ').len());
        all
    }
}

/// The address that the program laid under the cell after `at`, or the one that is written there.
#[must_use]
pub fn link(terminal: &Terminal, at: Place) -> Option<String> {
    let cell = *row(terminal, at.row)?.get(usize::from(at.column))?;
    let laid = terminal.link(terminal.styles().get(style(cell)).link);
    if !laid.is_empty() {
        return Some(String::from_utf8_lossy(laid).into_owned());
    }
    if glyph(cell) == 0 {
        return None;
    }
    let word = Choice::new(By::Words, at).text(terminal);
    let from = word.find("https://").or_else(|| word.find("http://"))?;
    let address = word[from..].trim_end_matches(['.', ':', '!', '?']);
    Some(address.to_owned())
}

/// Whether anything is on the screen but blanks.
#[must_use]
pub fn is_seen(terminal: &Terminal) -> bool {
    !rows(terminal, 0, None).trim().is_empty()
}

/// The rows seen from `up` rows above the screen on, a line for each, with what is laid over them.
#[must_use]
pub fn rows(terminal: &Terminal, up: usize, over: Option<&Over>) -> String {
    let mut all = String::new();
    for y in 0..usize::from(terminal.size().rows) {
        let over = over.filter(|over| usize::from(over.at.1) + up == y);
        for (x, cell) in terminal.line(up, y).iter().enumerate() {
            let laid = over.and_then(|over| over.cells().get(x.checked_sub(over.at.0.into())?));
            let cell = laid.unwrap_or(cell);
            terminal.text(*cell, |c| all.push(if c == '\0' { ' ' } else { c }));
        }
        all.truncate(all.trim_end_matches(' ').len());
        all.push('\n');
    }
    all.pop();
    all
}

/// The addresses that these rows link to, each once.
#[must_use]
pub fn links(terminal: &Terminal, up: usize) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let top = top(terminal) - up as i64;
    for row in top..top + i64::from(terminal.size().rows) {
        let mut before = None;
        for column in 0..terminal.size().columns {
            let at = Place { row, column };
            let found = link(terminal, at);
            if found != before
                && let Some(address) = &found
                && !all.contains(address)
            {
                all.push(address.clone());
            }
            before = found;
        }
    }
    all
}
