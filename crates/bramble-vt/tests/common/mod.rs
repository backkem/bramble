//! What the tests share: a terminal read whole, as text.
#![allow(dead_code)]

use bramble_vt::{Outside, Said, Size, Terminal, style};
use std::fmt::Write;

/// Keeps what a terminal answers and tells.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Heard {
    pub(crate) answers: Vec<u8>,
    pub(crate) told: Vec<(u16, Vec<u8>)>,
    pub(crate) bells: u32,
}

impl Outside for Heard {
    fn answer(&mut self, bytes: &[u8]) {
        self.answers.extend_from_slice(bytes);
    }
    fn bell(&mut self) {
        self.bells += 1;
    }
    fn told(&mut self, number: u16, text: &[u8]) {
        self.told.push((number, text.to_vec()));
    }
}

/// Reads all of it, stopping nowhere.
pub(crate) fn read(terminal: &mut Terminal, mut bytes: &[u8], heard: &mut Heard) {
    while !bytes.is_empty() {
        let read = terminal.read(bytes, heard);
        bytes = &bytes[read..];
    }
}

pub(crate) fn terminal(columns: u16, rows: u16, history: u16) -> Terminal {
    Terminal::new(Size { columns, rows }, history)
}

fn colour(said: Said) -> String {
    match said {
        Said::Own => "-".to_owned(),
        Said::Palette(number) => number.to_string(),
        Said::Rgb([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
    }
}

/// Every row there is, the ones above the screen first: its text, then each run of cells that look alike and not
/// plain, as `from-to ink ground marks`. The form that `oracle.mjs` writes of xterm.js.
pub(crate) fn rows(terminal: &Terminal) -> Vec<String> {
    let up = terminal.history();
    let rows = up + usize::from(terminal.size().rows);
    (0..rows)
        .map(|y| {
            let line = terminal.line(up, y);
            let mut text = String::new();
            for cell in line {
                terminal.text(*cell, |c| text.push(c));
            }
            let mut row = text.trim_end_matches(' ').to_owned();
            let look = |cell: &[u8; 4]| {
                let style = terminal.styles().get(style(*cell));
                // Which line is beneath is not said by xterm.js, only that there is one.
                let marks = style.marks;
                let line = u16::from(marks.underline() > 0) << 8;
                let (ink, ground) = (colour(style.ink.said()), colour(style.ground.said()));
                let look = format!("{ink} {ground} {:x}", marks.underlined(0).bits() | line);
                (look != "- - 0").then_some(look)
            };
            let mut at = 0;
            while at < line.len() {
                let looks = look(&line[at]);
                let same = line[at..].iter().take_while(|cell| look(cell) == looks);
                let end = at + same.count();
                if let Some(looks) = looks {
                    write!(row, "\u{1f}{at}-{end} {looks}").unwrap();
                }
                at = end;
            }
            row
        })
        .collect()
}

/// The text of the screen, each row without the blanks at its end.
pub(crate) fn screen(terminal: &Terminal) -> Vec<String> {
    let rows = 0..usize::from(terminal.size().rows);
    rows.map(|y| {
        let mut text = String::new();
        for cell in terminal.line(0, y) {
            terminal.text(*cell, |c| text.push(c));
        }
        text.trim_end().to_owned()
    })
    .collect()
}
