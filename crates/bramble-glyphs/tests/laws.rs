//! What holds at any size.

use bramble_glyphs::{Face, Pen};

const SIZES: [f32; 7] = [7.0, 11.0, 13.3, 16.0, 28.0, 42.0, 90.0];

/// The coverage of a character, as rows of a cell.
fn cell(pen: &mut Pen, c: char) -> Vec<Vec<u8>> {
    assert!(pen.draw(Face::Regular, &[c], 1), "{c}");
    let rows = pen.coverage().chunks(usize::from(pen.width()));
    rows.map(<[u8]>::to_vec).collect()
}

/// A cell's edges: to the left, to the right, at the top, at the foot.
fn edges(pen: &mut Pen, c: char) -> [Vec<u8>; 4] {
    let rows = cell(pen, c);
    let last = rows[0].len() - 1;
    [
        rows.iter().map(|row| row[0]).collect(),
        rows.iter().map(|row| row[last]).collect(),
        rows[0].clone(),
        rows[rows.len() - 1].clone(),
    ]
}

/// Lines meet from cell to cell: what reaches an edge is the same on either side of it, whatever it is that is joined.
#[test]
fn lines_join() {
    // To which edges each of these goes.
    let goes = [
        "01 01", "10 01", "01 10", "10 10", "01 11", "10 11", "11 01", "11 10", "11 11",
    ];
    for size in SIZES {
        let pen = &mut Pen::new(size);
        for (across, down, joined) in [
            ('─', '│', "┌┐└┘├┤┬┴┼"),
            ('━', '┃', "┏┓┗┛┣┫┳┻╋"),
            ('═', '║', "╔╗╚╝╠╣╦╩╬"),
            ('─', '│', "╭╮╰╯├┤┬┴┼"),
        ] {
            let [left, right, ..] = edges(pen, across);
            let [.., top, foot] = edges(pen, down);
            assert_eq!((&left, &top), (&right, &foot));
            for (c, goes) in joined.chars().zip(goes) {
                let goes = goes.bytes().filter(|byte| *byte != b' ');
                for ((there, goes), line) in edges(pen, c)
                    .iter()
                    .zip(goes)
                    .zip([&left, &left, &top, &top])
                {
                    let mut pixels = there.iter().zip(line);
                    let same = pixels.all(|(there, line)| {
                        if goes == b'1' {
                            there == line
                        } else {
                            *there == 0
                        }
                    });
                    assert!(same, "{c} at {size}: {there:?}, a line {line:?}");
                }
            }
        }
    }
}

/// Two halves are a whole, at any size.
#[test]
fn blocks_fill_the_cell() {
    for size in SIZES {
        let pen = &mut Pen::new(size);
        for (a, b) in [
            ('▀', '▄'),
            ('▌', '▐'),
            ('▛', '▗'),
            ('▜', '▖'),
            ('▙', '▝'),
            ('▟', '▘'),
            ('▞', '▚'),
        ] {
            let (a, b) = (cell(pen, a).concat(), cell(pen, b).concat());
            assert!(a.iter().zip(&b).all(|(a, b)| a ^ b == 255), "at {size}");
        }
        assert!(cell(pen, '█').concat().iter().all(|pixel| *pixel == 255));
    }
}

/// Letters stand on one row and end at another, both whole.
#[test]
fn letters_are_sharp_above_and_below() {
    for size in SIZES {
        let pen = &mut Pen::new(size);
        let foot = usize::from(pen.baseline());
        for c in ['x', 'z', 'H', 'E', 'l'] {
            let rows = cell(pen, c);
            let beneath = rows[foot..].concat();
            assert!(beneath.iter().all(|pixel| *pixel == 0), "{c} at {size}");
            let most = |row: &[u8]| row.iter().copied().max().unwrap_or(0);
            let first = rows.iter().position(|row| most(row) > 0).unwrap();
            assert!(
                most(&rows[first]) > 60,
                "{c} at {size} begins with a shadow"
            );
        }
    }
}

/// What the font has in one face alone is drawn in all, what it has not is an empty box, and nothing draws outside.
#[test]
fn every_character_is_something() {
    let pen = &mut Pen::new(16.0);
    assert!(!pen.draw(Face::Regular, &['漢'], 2));
    assert!(pen.coverage().iter().any(|pixel| *pixel > 0));
    assert!(pen.draw(Face::BoldItalic, &['→'], 1));
    assert!(pen.draw(Face::Regular, &['e', '\u{301}'], 1));
    for c in (0..=0xffff).filter_map(char::from_u32) {
        pen.draw(Face::Italic, &[c], 1);
        assert_eq!(
            pen.coverage().len(),
            usize::from(pen.width()) * usize::from(pen.height())
        );
    }
}

#[test]
fn a_mark_is_seen_over_its_letter() {
    let mut pen = Pen::new(28.0);
    for face in Face::ALL {
        for mark in "\u{300}\u{301}\u{303}\u{304}\u{308}\u{323}\u{327}".chars() {
            assert!(pen.draw(face, &['e'], 1));
            let alone = pen.coverage().to_vec();
            assert!(pen.draw(face, &['e', mark], 1));
            let more = pen
                .coverage()
                .iter()
                .zip(&alone)
                .filter(|(with, without)| with > without);
            assert!(more.count() > 5, "{mark:?} in {face:?}");
        }
    }
}
