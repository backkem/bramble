//! When a microphone may be open, and what it heard before the program wanted it.
//!
//! No program opens one by itself: only somebody who pressed a key just now is heard. The key for speaking means nothing
//! else, so with it the microphone is open from the press on, and the first words are there when the program comes for them;
//! after any other key it opens when the program wants it.

/// How many samples a second a program is given.
pub const RATE: u32 = 16_000;
/// How long after a key a program may begin to hear, in nanoseconds.
pub const PATIENCE: u64 = 5_000_000_000;
/// How long after the key for speaking, while the microphone is open and seen to be: a slow machine starts several
/// programs first.
pub const SPOKEN: u64 = 15_000_000_000;

/// Whether somebody is heard.
#[derive(Debug, Default)]
pub struct Voice {
    /// When a key was pressed last, and when the microphone was opened, if it is open or about to be.
    pressed: Option<u64>,
    open: Option<u64>,
    is_wanted: bool,
    /// What was heard and not given to the program.
    heard: Vec<i16>,
}

impl Voice {
    /// A key was pressed.
    pub fn press(&mut self, now: u64) {
        self.pressed = Some(now);
    }

    /// The key for speaking was. Whether the microphone is to be opened.
    #[must_use]
    pub fn speak(&mut self, now: u64) -> bool {
        self.press(now);
        self.open.is_none() && self.open.replace(now).is_none()
    }

    /// The program wants to hear. Whether it is given what is heard, and whether the microphone is to be opened for that.
    #[must_use]
    pub fn want(&mut self, now: u64) -> (bool, bool) {
        let is_let = self.open.is_some()
            || (self.pressed).is_some_and(|then| now.saturating_sub(then) <= PATIENCE);
        self.is_wanted |= is_let;
        (
            is_let,
            is_let && self.open.is_none() && self.open.replace(now).is_none(),
        )
    }

    /// This was heard, each sample from -1 to 1. Whether the microphone stays open: not for a program that does not come.
    #[must_use]
    pub fn hear(&mut self, sound: &[f32], now: u64) -> bool {
        let sample = |sample: &f32| (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        self.heard.extend(sound.iter().map(sample));
        let since = self.open.unwrap_or(now);
        self.is_wanted || now.saturating_sub(since) <= SPOKEN
    }

    /// What was heard, for the program; nothing before it wants it.
    pub fn take(&mut self, to: &mut Vec<i16>) {
        if self.is_wanted {
            to.append(&mut self.heard);
        }
    }

    /// Whether the microphone is open, or about to be.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The program wants no more, or the microphone is closed.
    pub fn end(&mut self) {
        (self.open, self.is_wanted) = (None, false);
        self.heard = Vec::new();
    }
}
