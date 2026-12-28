//! What a keyboard writes, for a program that takes it letter by letter.
//!
//! The host has a field and says what became of its text (`bramble:text`); a program has only keys. So the field's text is a
//! copy of what was typed since it was last begun anew, and what is another in it becomes the keys that make it so: back over
//! what differs, then the letters. A keyboard on the screen composes, corrects and deletes, and the program sees each step.

use bramble_vt::Modes;
use std::ops::Range;

/// Unseen before what is typed on a keyboard on the screen: it can delete only what stands in its field.
pub const PADDING: &str = "                                ";
/// Less of it than this, and it is put there again; more text than this, and it is begun anew.
const LITTLE: usize = 8;
const MUCH: usize = 1000;

/// The text of the field, and what of it the program was given. Places in it are UTF-16 code units, as the host counts.
#[derive(Debug, Default)]
pub struct Line {
    /// As the host has it, and its caret.
    stands: Vec<char>,
    caret: usize,
    /// As the program has it.
    given: Vec<char>,
    at: usize,
    /// How long the text was when it was begun.
    begun: usize,
    /// The keyboard was composing when the host said something last.
    composed: bool,
}

impl Line {
    /// The field stands like this from now on, and the program knows of nothing in it.
    pub fn begin(&mut self, text: &str) {
        self.stands.clear();
        self.stands.extend(text.chars());
        self.given.clone_from(&self.stands);
        self.begun = self.stands.len();
        (self.caret, self.at) = (self.begun, self.begun);
        self.composed = false;
    }

    /// How many units its text has: the caret is after the last.
    #[must_use]
    pub fn end(&self) -> u32 {
        self.stands.iter().map(|c| c.len_utf16() as u32).sum()
    }

    /// The host changed it: `text` stands where `replaced` was, and `selected` is chosen.
    pub fn change(
        &mut self,
        replaced: &Range<u32>,
        text: &str,
        selected: &Range<u32>,
        composing: bool,
    ) {
        let (from, to) = (self.place(replaced.start), self.place(replaced.end));
        self.stands.splice(from..to.max(from), text.chars());
        self.caret = self.place(selected.end);
        self.composed |= composing;
    }

    /// Where in the text so many units are.
    fn place(&self, units: u32) -> usize {
        let mut left = units;
        let before = self.stands.iter().take_while(|c| {
            let is_before = left > 0;
            left = left.saturating_sub(c.len_utf16() as u32);
            is_before
        });
        before.count()
    }

    /// Appends the keys that make of what the program has what stands there.
    pub fn say(&mut self, modes: &Modes, to: &mut Vec<u8>) {
        let least = self.stands.len().min(self.given.len());
        let same = |(a, b): &(&char, &char)| a == b;
        let first = (self.stands.iter().zip(&self.given))
            .take_while(same)
            .count()
            // What is typed goes in where the caret is, even between letters that are the same.
            .min(self.at.min(self.caret));
        let last = (self.stands.iter().rev().zip(self.given.iter().rev()))
            .take(least - first)
            .take_while(same)
            .count();
        let gone = first..self.given.len() - last;
        let fresh = first..self.stands.len() - last;
        if gone.start < gone.end || fresh.start < fresh.end {
            go(self.at, gone.end, modes, to);
            to.extend(gone.map(|_| 0x7f));
            write(&self.stands[fresh.clone()], self.composed, modes, to);
            self.at = fresh.end;
            self.given.clone_from(&self.stands);
        }
        go(self.at, self.caret, modes, to);
        self.at = self.caret;
        self.composed = false;
    }

    /// Whether it is time to begin anew: little is left to delete, a line was ended, or it grew long.
    #[must_use]
    pub fn is_worn(&self) -> bool {
        self.caret < LITTLE.min(self.begun)
            || self.stands.len() > MUCH
            || self.stands[self.begun.min(self.stands.len())..].contains(&'\n')
    }
}

/// The arrows from one place to another.
fn go(from: usize, to: usize, modes: &Modes, out: &mut Vec<u8>) {
    let letter = if to < from { b'D' } else { b'C' };
    let between = if modes.arrows { b'O' } else { b'[' };
    for _ in 0..from.abs_diff(to) {
        out.extend([0x1b, between, letter]);
    }
}

/// Letters are typed; what has lines in it, but for one at the end of a word that was being composed, is a paste.
fn write(text: &[char], composed: bool, modes: &Modes, to: &mut Vec<u8>) {
    let (words, enters) = match text {
        [words @ .., '\n'] if words.is_empty() || composed => (words, true),
        words => (words, false),
    };
    if words.contains(&'\n') {
        paste(words.iter().copied(), modes, to);
    } else {
        letters(words.iter().copied(), to);
    }
    if enters {
        to.push(b'\r');
    }
}

fn letters(text: impl Iterator<Item = char>, to: &mut Vec<u8>) {
    for letter in text {
        let letter = if letter == '\n' { '\r' } else { letter };
        // Nothing pasted is a sequence.
        if !letter.is_control() || matches!(letter, '\r' | '\t') {
            to.extend(letter.encode_utf8(&mut [0; 4]).bytes());
        }
    }
}

/// Appends a text that was pasted, said to be one if the program asked for that.
pub fn paste(text: impl Iterator<Item = char>, modes: &Modes, to: &mut Vec<u8>) {
    let (before, after): (&[u8], &[u8]) = if modes.pastes {
        (b"\x1b[200~", b"\x1b[201~")
    } else {
        (b"", b"")
    };
    to.extend(before);
    letters(text, to);
    to.extend(after);
}
