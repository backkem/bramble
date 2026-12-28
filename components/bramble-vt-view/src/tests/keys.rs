//! Keys as xterm says them.

use crate::Keys;
use bramble_vt::Modes;

fn say(held: &[&str], place: &str, text: Option<&str>, arrows: bool) -> String {
    let mut keys = Keys::default();
    for key in held {
        assert!(keys.hold(key, true));
    }
    let mut modes = Modes::default();
    modes.arrows = arrows;
    let mut to = Vec::new();
    keys.say(place, text, &modes, &mut to);
    String::from_utf8(to).unwrap()
}

#[test]
fn as_xterm_says_them() {
    let none: &[&str] = &[];
    for (held, place, text, arrows, said) in [
        (none, "KeyA", Some("a"), false, "a"),
        (none, "KeyE", Some("é"), false, "é"),
        (none, "Enter", Some("\r"), false, "\r"),
        (none, "Backspace", None, false, "\x7f"),
        (none, "ArrowUp", None, false, "\x1b[A"),
        (none, "ArrowUp", None, true, "\x1bOA"),
        (none, "PageDown", None, false, "\x1b[6~"),
        (none, "F1", None, false, "\x1bOP"),
        (none, "F5", None, false, "\x1b[15~"),
        (none, "ShiftLeft", None, false, ""),
        (&["ShiftLeft"], "Tab", None, false, "\x1b[Z"),
        (&["ControlLeft"], "ArrowRight", None, true, "\x1b[1;5C"),
        (
            &["ShiftLeft", "AltLeft"],
            "Delete",
            None,
            false,
            "\x1b[3;4~",
        ),
        (&["ControlLeft"], "KeyC", None, false, "\x03"),
        (&["ControlRight"], "KeyC", Some("\x03"), false, "\x03"),
        (&["ControlLeft"], "KeyQ", Some("a"), false, "\x01"),
        (&["ControlLeft"], "Space", Some(" "), false, "\0"),
        (&["ControlLeft"], "BracketLeft", None, false, "\x1b"),
        (&["AltLeft"], "KeyB", Some("b"), false, "\x1bb"),
        // AltGr: Windows says Control before it.
        (&["ControlLeft", "AltRight"], "KeyQ", Some("@"), false, "@"),
        (&["MetaLeft"], "KeyC", Some("c"), false, ""),
    ] {
        assert_eq!(say(held, place, text, arrows), said, "{held:?} {place}");
    }
}
