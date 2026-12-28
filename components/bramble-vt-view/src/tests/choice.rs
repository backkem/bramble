//! What is chosen, and stays chosen.

use crate::{By, Choice, Place, choice};
use bramble_vt::{Outside, Size, Terminal};

struct Nobody;
impl Outside for Nobody {
    fn answer(&mut self, _bytes: &[u8]) {}
}

fn terminal(text: &str) -> Terminal {
    let mut terminal = Terminal::new(
        Size {
            columns: 10,
            rows: 4,
        },
        100,
    );
    terminal.read(text.as_bytes(), &mut Nobody);
    terminal
}

fn at(row: i64, column: u16) -> Place {
    Place { row, column }
}

fn chosen(by: By, first: Place, last: Place, terminal: &Terminal) -> String {
    Choice { by, first, last }.text(terminal)
}

#[test]
fn cells_words_and_rows() {
    let terminal = terminal("one (two)\r\nhttp://a.example/b c");
    let text = |by, first, last| chosen(by, first, last, &terminal);
    assert_eq!(text(By::Cells, at(0, 1), at(0, 3)), "ne");
    assert_eq!(text(By::Cells, at(0, 3), at(0, 1)), "ne");
    assert_eq!(text(By::Cells, at(0, 5), at(0, 5)), "");
    // No spaces at a line's end; a row that goes on is no end of one.
    assert_eq!(text(By::Cells, at(0, 5), at(2, 4)), "two)\nhttp://a.examp");
    assert_eq!(text(By::Words, at(0, 6), at(0, 6)), "two");
    assert_eq!(text(By::Words, at(2, 1), at(2, 1)), "http://a.example/b");
    assert_eq!(text(By::Words, at(0, 3), at(0, 3)), "");
    assert_eq!(text(By::Rows, at(0, 6), at(0, 1)), "one (two)");
    assert_eq!(
        choice::link(&terminal, at(2, 0)).as_deref(),
        Some("http://a.example/b")
    );
    assert_eq!(choice::link(&terminal, at(0, 0)), None);
}

#[test]
fn it_stays_with_its_text() {
    let mut terminal = terminal("a\r\nb\r\nchosen\r\nd");
    let choice = Choice::new(By::Words, at(2, 0));
    assert_eq!(choice.seen(&terminal, 0), (20, 26));
    for _ in 0..5 {
        terminal.read(b"\r\nmore", &mut Nobody);
    }
    assert_eq!(choice.text(&terminal), "chosen");
    assert_eq!(choice.seen(&terminal, 0), (0, 0));
    assert_eq!(choice.seen(&terminal, 3), (0, 6));
    for _ in 0..200 {
        terminal.read(b"\r\nmore", &mut Nobody);
    }
    assert_eq!(choice.text(&terminal), "");
}

#[test]
fn what_is_seen_is_more_than_blanks() {
    assert!(!choice::is_seen(&terminal(
        "\x1b]0;a title\x07\x1b[2J \r\n "
    )));
    assert!(choice::is_seen(&terminal("\r\n$ ")));
}

#[test]
fn links_that_are_laid_under_a_text() {
    let terminal =
        terminal("\x1b]8;;https://a.example/\x1b\\here\x1b]8;;\x1b\\ no\r\nhttps://b.example.");
    let all = ["https://a.example/", "https://b.example"];
    assert_eq!(choice::links(&terminal, 0), all);
    assert_eq!(
        choice::rows(&terminal, 0, None),
        "here no\nhttps://b.\nexample.\n"
    );
}
