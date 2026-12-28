//! What holds for any bytes, cut anywhere.

mod common;

use bramble_vt::{Cell, Size, glyph, style};
use common::{Heard, read, rows, screen, terminal};
use proptest::prelude::*;
use unicode_width::UnicodeWidthChar;

/// Bytes as programs write them, and bytes that no program would.
fn piece() -> impl Strategy<Value = Vec<u8>> {
    let text = proptest::string::string_regex("[ -~]{1,30}").unwrap();
    let wide = prop::sample::select(vec![
        "漢字",
        "é",
        "e\u{301}",
        "👍",
        "─│╭╯",
        "\u{200d}",
        "\u{85}",
    ]);
    let number = || prop_oneof![3 => 0..12_u32, 1 => 0..3000_u32, 1 => Just(u32::MAX)];
    let last = prop::sample::select(b"@ABCDEFGHIJKLMPSTXZ`abcdefghlmnrstu".to_vec());
    let control = (
        prop::sample::select(vec!["", "?", ">", "!", "$"]),
        prop::collection::vec((number(), prop::sample::select(vec![";", ":"])), 0..6),
        last,
    );
    let control = control.prop_map(|(private, numbers, last)| {
        let mut bytes = format!("\x1b[{private}").into_bytes();
        for (number, between) in numbers {
            bytes.extend(format!("{number}{between}").bytes());
        }
        bytes.push(last);
        bytes
    });
    let modes = prop::sample::select(vec![4, 6, 7, 25, 47, 1047, 1048, 1049, 2026]);
    let mode = (modes, any::<bool>()).prop_map(|(mode, on)| {
        let (private, on) = (if mode == 4 { "" } else { "?" }, if on { 'h' } else { 'l' });
        format!("\x1b[{private}{mode}{on}").into_bytes()
    });
    let rest = prop::sample::select(vec![
        "\r\n",
        "\n",
        "\r",
        "\t",
        "\x08",
        "\x07",
        "\x1b7",
        "\x1b8",
        "\x1bM",
        "\x1bD",
        "\x1bE",
        "\x1bc",
        "\x1b#8",
        "\x1b(0",
        "\x1b(B",
        "\x0e",
        "\x0f",
        "\x1b]0;a title\x07",
        "\x1b]8;;https://a.example\x1b\\",
        "\x1b]8;;\x1b\\",
        "\x1bP$q\"p\x1b\\",
        "\x1b[",
        "\x1b]",
        "\x18",
        "\x1b[38;2;1;2;3m",
        "\x1b[48:5:9m",
        "\x1b[2;5r",
        "\x1b[H",
        "\x1b[2J",
        "\x1b[3J",
    ]);
    prop_oneof![
        4 => text.prop_map(String::into_bytes),
        2 => wide.prop_map(|text| text.as_bytes().to_vec()),
        3 => control,
        1 => mode,
        4 => rest.prop_map(|text| text.as_bytes().to_vec()),
        1 => prop::collection::vec(any::<u8>(), 1..8),
    ]
}

fn pieces() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(piece(), 0..60).prop_map(|all| all.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(if cfg!(target_family = "wasm") { 100 } else { 600 }))]

    /// Where the bytes are cut makes no difference: to the grid, to the cursor, or to what is answered.
    #[test]
    fn any_cut_gives_the_same(bytes in pieces(), cuts in prop::collection::vec(1..20_usize, 1..200)) {
        let (mut whole, mut cut) = (terminal(23, 7, 9), terminal(23, 7, 9));
        let (mut heard, mut heard_cut) = (Heard::default(), Heard::default());
        read(&mut whole, &bytes, &mut heard);
        let mut rest = &bytes[..];
        for size in cuts.iter().cycle() {
            if rest.is_empty() { break; }
            let (now, later) = rest.split_at((*size).min(rest.len()));
            read(&mut cut, now, &mut heard_cut);
            rest = later;
        }
        prop_assert_eq!(rows(&whole), rows(&cut));
        prop_assert_eq!(whole.cursor(), cut.cursor());
        prop_assert_eq!(whole.modes(), cut.modes());
        prop_assert_eq!(heard, heard_cut);
    }

    /// Who takes the changes alone, whenever they like, has the same cells as the terminal: this is a GPU's copy.
    #[test]
    fn the_changes_are_all_there_is(
        all in prop::collection::vec((pieces(), 0..9_usize, any::<bool>()), 1..6),
    ) {
        let mut terminal = terminal(23, 7, 9);
        let mut copy: Vec<Cell> = vec![[9; 4]; terminal.cells()];
        for (bytes, up, tidy) in all {
            read(&mut terminal, &bytes, &mut Heard::default());
            if tidy { terminal.tidy(); }
            let up = up.min(terminal.history());
            terminal.take_changes(up, 7, |_, at, cells| copy[at..at + cells.len()].copy_from_slice(cells));
            for y in 0..7 {
                let row = terminal.row(up) + y;
                let row = if terminal.is_other() { row } else { row % terminal.ring() };
                prop_assert_eq!(&copy[row * 23..][..23], terminal.line(up, y));
            }
            // And a second time there is nothing.
            terminal.take_changes(up, 7, |_, _, cells| assert!(cells.is_empty()));
        }
    }

    /// A wide character is whole or not there.
    #[test]
    fn no_half_of_a_wide_character_stands_alone(bytes in pieces(), size in (2..40_u16, 1..12_u16)) {
        let mut terminal = terminal(23, 7, 9);
        read(&mut terminal, &bytes, &mut Heard::default());
        for resized in [false, true] {
            if resized { terminal.resize(Size { columns: size.0, rows: size.1 }); }
            let up = terminal.history();
            for y in 0..up + usize::from(terminal.size().rows) {
                use bramble_vt::Glyph;
                let mut left = None;
                for cell in terminal.line(up, y) {
                    let is = terminal.glyphs().get(glyph(*cell));
                    if let Glyph::Right(c) = is {
                        prop_assert_eq!(left, Some(c));
                    } else {
                        prop_assert_eq!(left, None);
                    }
                    left = match is {
                        Glyph::One(c) if c.width() == Some(2) => Some(c),
                        Glyph::Cluster([c, ..]) if c.width() == Some(2) => Some(*c),
                        _ => None,
                    };
                }
                prop_assert_eq!(left, None);
            }
        }
    }

    /// Another width and back loses no letter that was printed.
    #[test]
    fn a_resize_keeps_the_text(
        lines in prop::collection::vec("[a-z漢]{0,60}", 1..12), columns in 2..80_u16, rows in 1..12_u16,
    ) {
        let mut terminal = terminal(23, 7, 500);
        read(&mut terminal, lines.join("\r\n").as_bytes(), &mut Heard::default());
        let text = |t: &bramble_vt::Terminal| {
            let up = t.history();
            let mut all = String::new();
            for y in 0..up + usize::from(t.size().rows) {
                t.line(up, y).iter().for_each(|cell| t.text(*cell, |c| all.push(c)));
            }
            all.replace(' ', "")
        };
        terminal.resize(Size { columns, rows });
        prop_assert_eq!(text(&terminal), lines.concat());
        // The cursor still stands after the last letter.
        read(&mut terminal, b"!", &mut Heard::default());
        prop_assert_eq!(text(&terminal), lines.concat() + "!");
        terminal.resize(Size { columns: 23, rows: 7 });
        prop_assert_eq!(text(&terminal), lines.concat() + "!");
    }
}

/// More letters than there are numbers: what is seen is right, what scrolled out long ago is forgotten.
#[test]
fn more_glyphs_than_numbers() {
    let mut terminal = terminal(200, 50, 2000);
    let letters = || {
        (0x3400..0x4dc0)
            .chain(0x4e00..0xa000)
            .chain(0xac00..0xd7a4)
            .chain(0x2_0000..0x2_a6e0)
    };
    let all: String = letters().filter_map(char::from_u32).collect();
    assert!(all.chars().count() > usize::from(u16::MAX));
    read(&mut terminal, all.as_bytes(), &mut Heard::default());
    let last: String = all
        .chars()
        .rev()
        .take(100)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let seen = screen(&terminal).concat();
    assert!(seen.ends_with(&last));
    assert!(!seen.contains(char::REPLACEMENT_CHARACTER));
}

/// More of them on the screen itself than there are numbers: those without one are shown as unknown, and reading
/// goes on without a sweep for each.
#[test]
fn more_glyphs_on_the_screen_than_numbers() {
    let mut terminal = terminal(1000, 500, 0);
    let letters = || {
        (0x3400..0x4dc0)
            .chain(0x4e00..0xa000)
            .chain(0x2_0000..0x2_a6e0)
            .chain(0x3_0000..0x3_1340)
    };
    let all: String = letters().filter_map(char::from_u32).collect();
    read(&mut terminal, all.as_bytes(), &mut Heard::default());
    let seen = screen(&terminal).concat();
    assert!(seen.starts_with(&all.chars().take(1000).collect::<String>()));
    assert!(seen.contains(char::REPLACEMENT_CHARACTER));
}

/// The same with colours: the oldest above the screen lose theirs, then new ones find none.
#[test]
fn more_styles_than_numbers() {
    let mut out = Vec::new();
    for n in 0..200_000_u32 {
        let [r, g, b, _] = n.to_le_bytes();
        out.extend(format!("\x1b[38;2;{r};{g};{b}mx").bytes());
    }
    let mut terminal = terminal(200, 50, 2000);
    read(&mut terminal, &out, &mut Heard::default());
    let styles = |t: &bramble_vt::Terminal, up| {
        let cells = (0..50).flat_map(move |y| t.line(up, y).to_vec());
        cells
            .map(style)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    assert_eq!(
        styles(&terminal, 0),
        10_000,
        "each cell of the screen has its own"
    );
    assert_eq!(styles(&terminal, terminal.history()), 1);
    assert!(
        terminal
            .line(terminal.history(), 0)
            .iter()
            .all(|cell| glyph(*cell) == u16::from(b'x'))
    );
}
