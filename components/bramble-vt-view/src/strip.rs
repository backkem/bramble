//! The keys that a keyboard on the screen lacks: one thin row of them above it.

/// A key of the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extra {
    /// This key, by its place, and whether with Shift.
    Key(&'static str, bool),
    /// Control, for whatever comes next.
    Control,
    /// The microphone: held or pressed, as the program takes it.
    Speak,
}

/// What stands on each, and what it is.
const KEYS: [(&str, Extra); 9] = [
    ("esc", Extra::Key("Escape", false)),
    ("tab", Extra::Key("Tab", false)),
    ("\u{21e7}tab", Extra::Key("Tab", true)),
    ("ctrl", Extra::Control),
    ("\u{2190}", Extra::Key("ArrowLeft", false)),
    ("\u{2191}", Extra::Key("ArrowUp", false)),
    ("\u{2193}", Extra::Key("ArrowDown", false)),
    ("\u{2192}", Extra::Key("ArrowRight", false)),
    // The last: not there where no program can hear.
    ("mic", Extra::Speak),
];

/// The row's height, at an ordinary sharpness.
pub const TALL: f64 = 38.0;

/// The keys there are.
fn keys(can_hear: bool) -> &'static [(&'static str, Extra)] {
    &KEYS[..KEYS.len() - usize::from(!can_hear)]
}

/// Whether pressing it once more while it is held is said again and again.
#[must_use]
pub fn repeats(extra: Extra) -> bool {
    match extra {
        Extra::Key(place, _) => place.starts_with("Arrow"),
        Extra::Speak => true,
        Extra::Control => false,
    }
}

/// The key at `across`, a part of the row's width.
#[must_use]
pub fn at(across: f64, can_hear: bool) -> Extra {
    let keys = keys(can_hear);
    keys[(across.clamp(0.0, 0.999) * keys.len() as f64) as usize].1
}

/// What a terminal of one row and so many columns is given to show it.
pub fn show(columns: u16, can_hear: bool, is_bright: impl Fn(Extra) -> bool, to: &mut Vec<u8>) {
    to.extend(b"\x1b[?25l\x1b[H\x1b[0m\x1b[2K");
    // Whole columns for each, or the keys would stand unevenly.
    let keys = keys(can_hear);
    let count = keys.len() as u16;
    let each = columns / count;
    let first = (columns - each * count) / 2;
    for (number, &(label, extra)) in (0..).zip(keys) {
        let long = label.chars().count() as u16;
        let column = first + number * each + each.saturating_sub(long) / 2 + 1;
        let look = if is_bright(extra) {
            "1;97"
        } else {
            "0;38;5;248"
        };
        to.extend(format!("\x1b[{look}m\x1b[{column}G{label}").bytes());
    }
}
