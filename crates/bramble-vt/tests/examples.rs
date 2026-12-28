//! A few sequences and what they do, for reading.

mod common;

use bramble_vt::{Colour, Marks, Size, glyph, style};
use common::{Heard, read, screen, terminal};

#[test]
fn a_picture_begun_is_held_until_it_is_whole() {
    let mut terminal = terminal(20, 3, 10);
    let bytes = b"\x1b[?2026hhalf\x1b[?2026l\x1b[?2026hmore";
    let read = terminal.read(bytes, &mut Heard::default());
    // It stops where one was finished.
    assert_eq!(&bytes[read..], b"\x1b[?2026hmore");
    assert!(!terminal.is_held());
    terminal.read(&bytes[read..], &mut Heard::default());
    assert!(terminal.is_held());
}

#[test]
fn a_key_changes_one_cell() {
    let mut terminal = terminal(80, 24, 100);
    read(&mut terminal, b"prompt> ", &mut Heard::default());
    terminal.take_changes(0, 24, |_, _, _| {});
    read(&mut terminal, b"a", &mut Heard::default());
    let mut told = Vec::new();
    terminal.take_changes(0, 24, |_, at, cells| {
        told.push((at - terminal_row(at) * 80, cells.len()))
    });
    assert_eq!(told, [(8, 1)]);
}

const fn terminal_row(at: usize) -> usize {
    at / 80
}

#[test]
fn colours_with_semicolons_and_colons() {
    let mut terminal = terminal(20, 1, 0);
    read(
        &mut terminal,
        b"\x1b[38;2;1;2;3ma\x1b[38:2::4:5:6mb\x1b[38:5:9;1mc\x1b[4:3;58;5;7md\x1b[me",
        &mut Heard::default(),
    );
    let look = |x: usize| terminal.styles().get(style(terminal.line(0, 0)[x]));
    assert_eq!(look(0).ink, Colour::rgb([1, 2, 3]));
    assert_eq!(look(1).ink, Colour::rgb([4, 5, 6]));
    assert_eq!(
        (look(2).ink, look(2).marks),
        (Colour::palette(9), Marks::BOLD)
    );
    assert_eq!(
        (look(3).marks.underline(), look(3).line),
        (3, Colour::palette(7))
    );
    assert_eq!(look(4), Default::default());
}

#[test]
fn a_link_is_known_by_its_cells() {
    let mut terminal = terminal(20, 1, 0);
    read(
        &mut terminal,
        b"\x1b]8;id=1;https://a.example/?b;c\x1b\\x\x1b]8;;\x1b\\y",
        &mut Heard::default(),
    );
    let link = |x: usize| terminal.styles().get(style(terminal.line(0, 0)[x])).link;
    assert_eq!(terminal.link(link(0)), b"https://a.example/?b;c");
    assert_eq!(link(1), 0);
}

#[test]
fn questions_are_answered() {
    let mut heard = Heard::default();
    let mut terminal = terminal(80, 24, 0);
    read(
        &mut terminal,
        b"\x1b[3;12H\x1b[6n\x1b[?2026$p\x1b[?9999$p\x1b[18t",
        &mut heard,
    );
    assert_eq!(
        heard.answers,
        b"\x1b[3;12R\x1b[?2026;2$y\x1b[?9999;0$y\x1b[8;24;80t"
    );
}

#[test]
fn rows_that_leave_are_kept_and_the_cleared_screen_stays_when_resized() {
    let mut terminal = terminal(10, 3, 100);
    read(
        &mut terminal,
        b"1\r\n2\r\n3\r\n4\r\n5\x1b[2J\x1b[Htop",
        &mut Heard::default(),
    );
    assert_eq!(terminal.history(), 2);
    terminal.resize(Size {
        columns: 12,
        rows: 5,
    });
    assert_eq!(screen(&terminal)[0], "top");
    assert_eq!(terminal.cursor(), (3, 0));
    assert_eq!(
        glyph(terminal.line(terminal.history(), 0)[0]),
        u16::from(b'1')
    );
}
