//! What a keyboard makes of a text, as keys.

use crate::{Line, PADDING, copied};
use bramble_vt::Modes;

/// A program's line, as the simplest of them keeps one.
#[derive(Default)]
struct Program {
    line: Vec<char>,
    at: usize,
}

impl Program {
    fn takes(&mut self, keys: &[u8]) {
        let mut rest = std::str::from_utf8(keys).unwrap();
        while let Some(key) = rest.chars().next() {
            if let Some(after) = rest.strip_prefix("\x1b[D") {
                self.at = self.at.saturating_sub(1);
                rest = after;
            } else if let Some(after) = rest.strip_prefix("\x1b[C") {
                self.at = (self.at + 1).min(self.line.len());
                rest = after;
            } else {
                if key == '\x7f' {
                    if self.at > 0 {
                        self.at -= 1;
                        self.line.remove(self.at);
                    }
                } else {
                    self.line.insert(self.at, key);
                    self.at += 1;
                }
                rest = &rest[key.len_utf8()..];
            }
        }
    }
}

fn unseeded(seed: &mut u64) -> usize {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 33) as usize
}

/// Whatever is done to the text, the program's line is the same after it, and its cursor where the caret is.
#[test]
fn the_program_has_what_the_field_has() {
    let mut seed = 0x2545_f491_4f6c_dd1d;
    for _ in 0..400 {
        let (mut line, mut program) = (Line::default(), Program::default());
        let (mut text, mut keys): (Vec<char>, _) = (Vec::new(), Vec::new());
        line.begin("");
        for _ in 0..12 {
            let units = |text: &[char]| text.iter().map(|c| c.len_utf16() as u32).sum::<u32>();
            let from = unseeded(&mut seed) % (text.len() + 1);
            let to = from + unseeded(&mut seed) % (text.len() - from + 1);
            let long = unseeded(&mut seed) % 4;
            let fresh: String = (0..long)
                .map(|_| ['a', 'b', 'é', '😀'][unseeded(&mut seed) % 4])
                .collect();
            let replaced = units(&text[..from])..units(&text[..to]);
            text.splice(from..to, fresh.chars());
            let caret = unseeded(&mut seed) % (text.len() + 1);
            let chosen = units(&text[..caret]);
            line.change(&replaced, &fresh, &(chosen..chosen), false);
            // Not every change is said at once.
            if !unseeded(&mut seed).is_multiple_of(3) {
                keys.clear();
                line.say(&Modes::default(), &mut keys);
                program.takes(&keys);
                assert_eq!(program.line, text);
                assert_eq!(program.at, caret);
            }
        }
    }
}

fn said(line: &mut Line, modes: &Modes) -> String {
    let mut keys = Vec::new();
    line.say(modes, &mut keys);
    String::from_utf8(keys).unwrap()
}

#[test]
fn a_keyboard_on_the_screen_composes_corrects_and_deletes() {
    let modes = Modes::default();
    let mut line = Line::default();
    line.begin(PADDING);
    let from = PADDING.len() as u32;
    // It writes the whole word again with each letter: the program hears the letter alone.
    for (word, says) in [("h", "h"), ("he", "e"), ("hel", "l"), ("he", "\x7f")] {
        let before = line.end();
        let end = from + word.len() as u32;
        line.change(&(from..before), word, &(end..end), true);
        assert_eq!(said(&mut line, &modes), says);
    }
    line.change(&(from..from + 2), "the\n", &(from + 4..from + 4), false);
    assert_eq!(said(&mut line, &modes), "\x7f\x7fthe\r");
    assert!(line.is_worn());
    // Nothing was typed, and it deletes all the same.
    line.begin(PADDING);
    for at in (8..from).rev() {
        line.change(&(at..at + 1), "", &(at..at), false);
        assert_eq!(said(&mut line, &modes), "\x7f");
        assert!(!line.is_worn());
    }
    line.change(&(7..8), "", &(7..7), false);
    assert!(line.is_worn());
}

#[test]
fn what_has_lines_is_a_paste() {
    let mut modes = Modes::default();
    let mut line = Line::default();
    line.begin("");
    line.change(&(0..0), "one\ntwo\x1b[201~\n", &(14..14), false);
    modes.pastes = true;
    assert_eq!(said(&mut line, &modes), "\x1b[200~one\rtwo[201~\r\x1b[201~");
    line.begin("");
    line.change(&(0..0), "one\ntwo", &(7..7), false);
    modes.pastes = false;
    assert_eq!(said(&mut line, &modes), "one\rtwo");
}

#[test]
fn what_a_program_copies() {
    assert_eq!(copied(b"c;aMOpICEg").as_deref(), Some("h\u{e9} ! "));
    assert_eq!(copied(b"c;aGk=").as_deref(), Some("hi"));
    for nothing in [&b"c;?"[..], b"c;", b"aGk=", b"c;/w=="] {
        assert_eq!(copied(nothing), None);
    }
}
