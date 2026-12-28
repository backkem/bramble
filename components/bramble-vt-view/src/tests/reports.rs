//! A mouse as xterm says it.

use crate::{Act, Keys, Reports};
use bramble_vt::{Modes, Mouse};

/// What a press at a cell, a move within it, one to the next, the release, a move and the wheel are to a program.
fn said(mouse: Mouse, decimal_mouse: bool, keys: Keys) -> String {
    let mut modes = Modes::default();
    (modes.mouse, modes.decimal_mouse) = (mouse, decimal_mouse);
    let (mut reports, mut to) = (Reports::default(), Vec::new());
    for (act, cell) in [
        (Act::Press(2), (4, 0)),
        (Act::Move, (4, 0)),
        (Act::Move, (5, 0)),
        (Act::Release, (5, 0)),
        (Act::Release, (5, 0)),
        (Act::Move, (5, 1)),
        (Act::Wheel(true), (5, 1)),
        (Act::Wheel(false), (5, 1)),
    ] {
        reports.say(act, cell, &keys, &modes, &mut to);
    }
    String::from_utf8(to).unwrap().replace('\x1b', "")
}

#[test]
fn a_program_hears_what_it_asked_for() {
    let none = Keys::default();
    assert_eq!(said(Mouse::Off, true, none), "");
    assert_eq!(said(Mouse::Presses, false, none), "[M\"%!");
    assert_eq!(said(Mouse::Buttons, false, none), "[M\"%![M#&![M`&\"[Ma&\"");
    assert_eq!(
        said(Mouse::Buttons, true, none),
        "[<2;5;1M[<2;6;1m[<64;6;2M[<65;6;2M"
    );
    assert_eq!(
        said(Mouse::Drags, true, none),
        "[<2;5;1M[<34;6;1M[<2;6;1m[<64;6;2M[<65;6;2M"
    );
    let mut held = Keys::default();
    held.hold("ControlLeft", true);
    held.hold("AltLeft", true);
    assert_eq!(
        said(Mouse::Moves, true, held),
        "[<26;5;1M[<58;6;1M[<26;6;1m[<59;6;2M[<88;6;2M[<89;6;2M"
    );
}

#[test]
fn what_is_too_far_for_the_older_way_is_not_said() {
    let mut modes = Modes::default();
    modes.mouse = Mouse::Buttons;
    let (mut reports, mut to) = (Reports::default(), Vec::new());
    for (column, says) in [(222, 6), (223, 0)] {
        to.clear();
        reports.say(
            Act::Press(0),
            (column, 0),
            &Keys::default(),
            &modes,
            &mut to,
        );
        assert_eq!(to.len(), says);
    }
    modes.decimal_mouse = true;
    reports.say(Act::Press(0), (999, 0), &Keys::default(), &modes, &mut to);
    assert_eq!(to, b"\x1b[<0;1000;1M");
}
