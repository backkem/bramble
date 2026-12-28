//! Keys, as programs in a terminal expect them.

use bramble_vt::Modes;

/// Which keys that change others are held.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Keys {
    shift: bool,
    alt: bool,
    control: bool,
    command: bool,
    /// The key for further letters: what is written with it is a letter, though Control seems to be held.
    letters: bool,
}

impl Keys {
    /// Notes a key that changes others, by its place (the W3C's name of it). Whether it was one.
    pub fn hold(&mut self, place: &str, is_down: bool) -> bool {
        let key = match place {
            "ShiftLeft" | "ShiftRight" => &mut self.shift,
            // The right one writes further letters on many keyboards, which come as text.
            "AltLeft" => &mut self.alt,
            "AltRight" => &mut self.letters,
            "CapsLock" | "NumLock" | "ScrollLock" => return true,
            "ControlLeft" | "ControlRight" => &mut self.control,
            "MetaLeft" | "MetaRight" => &mut self.command,
            _ => return false,
        };
        *key = is_down;
        true
    }

    /// All are let go.
    pub fn release(&mut self) {
        *self = Self::default();
    }

    /// Whether Control is held, and Shift with it.
    #[must_use]
    pub const fn is_control(&self) -> (bool, bool) {
        (self.control, self.control && self.shift)
    }

    /// Whether Shift is held.
    #[must_use]
    pub const fn is_shift(&self) -> bool {
        self.shift
    }

    /// What is held, as it is added to a button's number.
    #[must_use]
    pub fn beside_a_button(&self) -> u8 {
        4 * u8::from(self.shift) + 8 * u8::from(self.alt) + 16 * u8::from(self.control)
    }

    /// Appends what a letter is with Control held. Whether it was one letter.
    pub fn control(&self, text: &str, to: &mut Vec<u8>) -> bool {
        let is_one = text.chars().count() == 1;
        if is_one {
            let held = Self {
                control: true,
                ..*self
            };
            held.say("", Some(text), &Modes::default(), to);
        }
        is_one
    }

    /// Appends what a key says to a program: by its place, and what it writes, if anything.
    pub fn say(&self, place: &str, text: Option<&str>, modes: &Modes, to: &mut Vec<u8>) {
        if self.command {
            return;
        }
        // How xterm counts what is held.
        let held = 1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.control);
        if let Some((letter, number)) = special(place) {
            if number == 0 && held == 1 {
                let arrows = modes.arrows && matches!(letter, b'A'..=b'D' | b'F' | b'H');
                let between = if arrows || matches!(letter, b'P'..=b'S') {
                    b'O'
                } else {
                    b'['
                };
                to.extend([0x1b, between, letter]);
            } else {
                to.extend(b"\x1b[");
                let digits = if number == 0 { 1 } else { number };
                if digits > 9 {
                    to.push(b'0' + digits / 10);
                }
                to.push(b'0' + digits % 10);
                if held > 1 {
                    to.extend([b';', b'0' + held]);
                }
                to.push(letter);
            }
            return;
        }
        let one: Option<&[u8]> = match place {
            "Enter" | "NumpadEnter" => Some(if self.shift || self.alt {
                b"\x1b\r"
            } else {
                b"\r"
            }),
            "Tab" => Some(if self.shift { b"\x1b[Z" } else { b"\t" }),
            "Backspace" if self.control => Some(b"\x08"),
            "Backspace" => Some(b"\x7f"),
            "Escape" => Some(b"\x1b"),
            _ => None,
        };
        if let Some(one) = one {
            if self.alt && one.len() == 1 {
                to.push(0x1b);
            }
            to.extend(one);
            return;
        }
        if self.control && !(self.letters && text.is_some()) {
            // By what is printed on the key, if that is known: not every keyboard has its letters where the names say.
            let written = text
                .and_then(|text| text.bytes().next())
                .filter(u8::is_ascii);
            let key = written.or_else(|| place.strip_prefix("Key")?.bytes().next());
            let key = key.or(match place {
                "Space" | "Digit2" => Some(b'@'),
                "BracketLeft" | "Digit3" => Some(b'['),
                "Backslash" | "Digit4" => Some(b'\\'),
                "BracketRight" | "Digit5" => Some(b']'),
                "Digit6" => Some(b'^'),
                "Slash" | "Minus" | "Digit7" => Some(b'_'),
                "Digit8" => Some(b'?'),
                _ => None,
            });
            match key {
                Some(b' ') => to.push(0),
                Some(b'?') => to.push(0x7f),
                Some(key @ (b'@'..=b'_' | b'a'..=b'z')) => to.push(key & 0x1f),
                Some(key @ 0..0x20) => to.push(key),
                _ => {}
            }
            return;
        }
        if let Some(text) = text {
            if self.alt {
                to.push(0x1b);
            }
            to.extend(text.bytes());
        }
    }
}

/// How a key that writes nothing is said: the last byte, and the number before it, nought for none.
fn special(place: &str) -> Option<(u8, u8)> {
    Some(match place {
        "ArrowUp" => (b'A', 0),
        "ArrowDown" => (b'B', 0),
        "ArrowRight" => (b'C', 0),
        "ArrowLeft" => (b'D', 0),
        "Home" => (b'H', 0),
        "End" => (b'F', 0),
        "Insert" => (b'~', 2),
        "Delete" => (b'~', 3),
        "PageUp" => (b'~', 5),
        "PageDown" => (b'~', 6),
        "F1" => (b'P', 0),
        "F2" => (b'Q', 0),
        "F3" => (b'R', 0),
        "F4" => (b'S', 0),
        "F5" => (b'~', 15),
        "F6" => (b'~', 17),
        "F7" => (b'~', 18),
        "F8" => (b'~', 19),
        "F9" => (b'~', 20),
        "F10" => (b'~', 21),
        "F11" => (b'~', 23),
        "F12" => (b'~', 24),
        _ => return None,
    })
}
