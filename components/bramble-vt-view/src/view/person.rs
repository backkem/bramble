//! What the person does: keys, a mouse, a finger, the row of keys.

use super::View;
use super::bindings::bramble::screen::host;
use super::bindings::bramble::screen::types::{Button, Deed, Key, Pointer, Press, Tool};
use super::clock::monotonic_clock::now;
use super::text::host as text;
use super::tty::program;
use crate::choice::{self, By, Choice, Place};
use crate::{Act, Does, is_in, strip};

/// How long after a press another is one more of the same, and how long a key is held before it is said again, and again:
/// in nanoseconds.
const AGAIN: u64 = 400_000_000;
const REPEATS: u64 = 60_000_000;

/// A mouse's button that is held, or was a moment ago.
#[derive(Default)]
pub(super) struct Mouse {
    /// Where, while it is held.
    at: Option<(f64, f64)>,
    /// It moved since.
    moved: bool,
    /// Where it was pressed last, and how many times one soon after the other: `fresh` of them since the last frame, which
    /// says when.
    place: Place,
    since: Option<u64>,
    count: u32,
    fresh: u32,
}

/// A finger on the row of keys.
pub(super) struct Pressed {
    id: u32,
    extra: strip::Extra,
    /// When it is said again.
    next: Option<u64>,
}

impl View {
    /// Whether something here goes on by itself.
    pub(super) fn is_busy(&self) -> bool {
        let repeats = |pressed: &Pressed| strip::repeats(pressed.extra);
        self.hand.is_busy()
            || self.guess.is_waiting()
            || self.mouse.fresh > 0
            || self.mouse.at.is_some_and(|at| self.beyond(at) != 0.0)
            || self.pressed.as_ref().is_some_and(repeats)
    }

    // Keys.

    pub(super) fn key(&mut self, key: &Key) {
        let is_down = !matches!(key.press, Press::Up);
        if is_down {
            self.is_real = true;
            // From now on what a keyboard composes comes too; and with Control down already, what is pasted.
            if self.setting.focused && self.writes.is_none() {
                self.write(false);
            }
        }
        if self.keys.hold(&key.place, is_down) || !is_down {
            return;
        }
        let (is_control, is_shifted) = self.keys.is_control();
        match key.place.as_str() {
            "KeyC" if is_control && self.copy() => {}
            "KeyC" if is_shifted => {}
            "KeyV" if is_control => text::paste(),
            "Insert" if self.keys.is_shift() => text::paste(),
            "PageUp" if self.keys.is_shift() => self.scroll(self.page()),
            "PageDown" if self.keys.is_shift() => self.scroll(-self.page()),
            place => self.say(place, key.text.as_deref()),
        }
    }

    /// A key that the person has not, or that the host keeps to itself.
    pub(super) fn press(&mut self, place: &str, with_shift: bool) {
        if with_shift {
            self.keys.hold("ShiftLeft", true);
        }
        self.say(place, None);
        if with_shift {
            self.keys.hold("ShiftLeft", false);
        }
    }

    fn say(&mut self, place: &str, text: Option<&str>) {
        let modes = *self.terminal.modes();
        if self.is_control {
            self.keys.hold("ControlLeft", true);
        }
        let before = self.out.typed.len();
        self.keys.say(place, text, &modes, &mut self.out.typed);
        if self.is_control {
            self.keys.hold("ControlLeft", false);
        }
        if self.out.typed.len() > before {
            self.typed(before);
            // The program's line may be any now.
            self.begin();
        }
    }

    /// Something was typed, what goes to the program from `before` on: it goes, and what the program makes of it is to be
    /// seen. No picture is asked for but where one changes now: the answer would wait for the one after it.
    pub(super) fn typed(&mut self, before: usize) {
        let (typed, now) = (&self.out.typed[before..], now());
        self.guess.typed(typed, &self.terminal, now);
        if self.guess.is_waiting() {
            self.ask();
        }
        self.acts();
        self.out.wake();
        if self.choice.take().is_some() {
            self.ask();
        }
        if self.is_control {
            self.is_control = false;
            self.show_keys();
        }
        self.scroll(f64::MIN);
        self.quiet();
    }

    /// What was said to the person is over.
    fn quiet(&mut self) {
        if std::mem::take(&mut self.has_said) {
            host::say("");
        }
    }

    /// A line for the person, until they do something.
    pub(super) fn say_to_person(&mut self, line: &str) {
        host::say(line);
        self.has_said = true;
    }

    pub(super) fn press_space(&mut self) {
        self.say("Space", Some(" "));
    }

    fn page(&self) -> f64 {
        f64::from(self.board.pen().height()) * f64::from(self.terminal.size().rows - 1)
    }

    // Choosing.

    /// Copies what is chosen, which is chosen no more. Whether there was something.
    fn copy(&mut self) -> bool {
        let chosen = self.choice.take().map(|choice| choice.text(&self.terminal));
        self.ask();
        match chosen {
            Some(chosen) if !chosen.is_empty() => {
                text::copy(&chosen);
                self.begin();
                true
            }
            _ => false,
        }
    }

    /// The nearest place between two cells, or the cell itself for what is no choice of cells.
    fn place(&self, (x, y): (f64, f64), by: By) -> Place {
        let size = self.terminal.size();
        let cell = (self.board.pen().width(), self.board.pen().height());
        let half = if by == By::Cells { 0.5 } else { 0.0 };
        let column = (x - f64::from(self.seen.left)) / f64::from(cell.0) + half;
        let row = ((y - f64::from(self.seen.top)) / f64::from(cell.1)).floor();
        let row = row.clamp(
            0.0,
            f64::from(size.rows - 1) + f64::from(u8::from(self.seen.up > 0)),
        );
        Place {
            row: choice::top(&self.terminal) - self.seen.up as i64 + row as i64,
            column: column.clamp(0.0, size.columns.into()) as u16,
        }
    }

    fn choose(&mut self, by: By, at: (f64, f64)) {
        self.choice = Some(Choice::new(by, self.place(at, by)));
        self.ask();
    }

    fn choose_to(&mut self, at: (f64, f64)) {
        let by = self.choice.map_or(By::Cells, |choice| choice.by);
        let last = self.place(at, by);
        if let Some(choice) = &mut self.choice
            && choice.last != last
        {
            choice.last = last;
            self.ask();
        }
    }

    /// Opens the link that is there. Whether there is one.
    fn follow(&self, at: (f64, f64)) -> bool {
        let link = choice::link(&self.terminal, self.place(at, By::Words));
        if let Some(address) = &link {
            program::follow(address);
        }
        link.is_some()
    }

    /// How far above the rows this is, or below them, in pixels.
    fn beyond(&self, (_, y): (f64, f64)) -> f64 {
        let end =
            self.top + i32::from(self.terminal.size().rows) * i32::from(self.board.pen().height());
        (y - f64::from(self.top)).min(0.0) + (y - f64::from(end)).max(0.0)
    }

    // The program's mouse.

    /// Whether what the mouse does is for the program. With Shift, and scrolled up, it is the terminal's as ever.
    pub(super) fn hears_the_mouse(&self) -> bool {
        let is_wanted = self.terminal.modes().mouse != bramble_vt::Mouse::Off;
        is_wanted && self.scrolled == 0.0 && !self.keys.is_shift()
    }

    /// Tells the program of it, as far as it asked for that.
    pub(super) fn report(&mut self, act: Act, at: (f64, f64)) {
        let size = self.terminal.size();
        let Place { row, column } = self.place(at, By::Words);
        let row = (row - choice::top(&self.terminal)).max(0) as u16;
        let cell = (column.min(size.columns - 1), row.min(size.rows - 1));
        let modes = *self.terminal.modes();
        (self.reports).say(act, cell, &self.keys, &modes, &mut self.out.typed);
        self.out.wake();
    }

    /// A mouse over a program that hears it. Whether it was.
    fn told(&mut self, deed: &Deed, at: (f64, f64)) -> bool {
        if self.mouse.at.is_some() || !(self.reports.is_held() || self.hears_the_mouse()) {
            return false;
        }
        let act = match deed {
            // With Control a link is opened, as elsewhere.
            Deed::Down(Button::Main) if self.keys.is_control().0 && self.follow(at) => return true,
            Deed::Down(button) => {
                self.quiet();
                if self.choice.take().is_some() {
                    self.begin();
                    self.ask();
                }
                Act::Press(match button {
                    Button::Main => 0,
                    Button::Middle => 1,
                    Button::Second => 2,
                })
            }
            Deed::Move => Act::Move,
            Deed::Up(_) | Deed::Gone => Act::Release,
        };
        self.report(act, at);
        true
    }

    // Pointers.

    pub(super) fn point(&mut self, pointer: &Pointer) {
        let at = (pointer.x, pointer.y);
        if pointer.tool == Tool::Mouse {
            return self.mouse(&pointer.deed, at);
        }
        match pointer.deed {
            Deed::Down(_) => {
                self.is_real = false;
                self.quiet();
                if let Some(keys) = &self.strip
                    && is_in(keys.part, at)
                {
                    let across = (at.0 - f64::from(keys.part[0])) / f64::from(keys.part[2]);
                    self.press_extra(pointer.id, strip::at(across, self.can_hear));
                } else {
                    self.hand.down(pointer.id, at, self.setting.scale);
                }
            }
            Deed::Move => {
                let does = self.hand.moves(pointer.id, at);
                self.does(does);
            }
            Deed::Up(_) | Deed::Gone => {
                if self.pressed.as_ref().is_some_and(|is| is.id == pointer.id) {
                    self.pressed = None;
                    self.show_keys();
                }
                let is_taken = matches!(pointer.deed, Deed::Gone);
                let does = self.hand.up(pointer.id, is_taken);
                self.does(does);
            }
        }
        if self.is_busy() {
            self.ask();
        }
    }

    pub(super) fn does(&mut self, does: Does) {
        match does {
            Does::Nothing => {}
            Does::Tap(x, y) => self.tap((x, y)),
            Does::Drag(by) => self.roll(by, self.hand.at()),
            Does::Holds(x, y) => {
                self.choose(By::Words, (x, y));
                let is_blank = |choice: &Choice| choice.text(&self.terminal).trim().is_empty();
                if self.choice.as_ref().is_some_and(is_blank) {
                    // Nothing to copy: the host may still offer to paste.
                    self.choice = None;
                    self.begin();
                }
                self.quote();
            }
            Does::Chooses(x, y) => self.choose_to((x, y)),
            Does::Chose => {
                if self.writes.is_some() {
                    // The host shows what can be done with it.
                    self.quote();
                } else if self.copy() {
                    self.has_said = true;
                    host::say("Copied.");
                }
            }
        }
    }

    fn tap(&mut self, at: (f64, f64)) {
        if self.returns(at) {
            return;
        }
        if self.choice.take().is_some() {
            self.begin();
            self.ask();
        } else if !self.follow(at) {
            if self.hears_the_mouse() {
                self.report(Act::Press(0), at);
                self.report(Act::Release, at);
            }
            self.write(true);
        }
    }

    /// Down again to what the program writes now, if the way there is what was touched.
    fn returns(&mut self, at: (f64, f64)) -> bool {
        let is = self.back.as_ref().is_some_and(|back| is_in(back.part, at));
        if is {
            self.scroll(f64::MIN);
        }
        is
    }

    fn mouse(&mut self, deed: &Deed, at: (f64, f64)) {
        self.is_real = true;
        if self.setting.focused && self.writes.as_ref().is_none_or(|writes| writes.is_soft) {
            self.write(false);
        }
        if self.told(deed, at) {
            return;
        }
        match deed {
            Deed::Down(Button::Main) if !self.returns(at) => {
                self.quiet();
                if self.writes.as_ref().is_some_and(|writes| writes.quotes) {
                    self.begin();
                }
                let place = self.place(at, By::Words);
                if self.mouse.place != place {
                    (self.mouse.count, self.mouse.fresh) = (0, 0);
                }
                (self.mouse.place, self.mouse.at) = (place, Some(at));
                self.mouse.fresh += 1;
                self.mouse.moved = false;
                self.choose(By::Cells, at);
            }
            Deed::Down(Button::Second) => self.quote(),
            Deed::Move if self.mouse.at.is_some() => {
                self.mouse.at = Some(at);
                self.mouse.moved = true;
                self.choose_to(at);
                if self.is_busy() {
                    self.ask();
                }
            }
            Deed::Up(Button::Main) | Deed::Gone => {
                let was = self.mouse.at.take();
                let is_empty = (self.choice)
                    .is_none_or(|choice| choice.by == By::Cells && choice.first == choice.last);
                if was.is_some() && is_empty {
                    self.choice = None;
                    if !self.mouse.moved && matches!(deed, Deed::Up(_)) {
                        self.follow(at);
                    }
                }
            }
            _ => {}
        }
    }

    /// What goes on by itself, at each frame.
    pub(super) fn goes_on(&mut self, now: u64) {
        let does = self.hand.frame(now);
        self.does(does);
        let fresh = std::mem::take(&mut self.mouse.fresh);
        if fresh > 0 {
            let is_soon = (self.mouse.since).is_some_and(|since| now - since < AGAIN);
            let before = if is_soon { self.mouse.count } else { 0 };
            self.mouse.since = Some(now);
            self.mouse.count = before + fresh;
            // Twice is a word, and three times a row.
            let by = match self.mouse.count % 3 {
                1 => None,
                2 => Some(By::Words),
                _ => Some(By::Rows),
            };
            if let Some(by) = by {
                self.choice = Some(Choice::new(by, self.mouse.place));
            }
        }
        if let Some(at) = self.mouse.at {
            let beyond = self.beyond(at);
            if beyond != 0.0 {
                self.scroll(-beyond / 4.0);
                self.choose_to(at);
            }
        }
        let due = |pressed: &mut Pressed| {
            let next = *pressed.next.get_or_insert(now + AGAIN);
            (strip::repeats(pressed.extra) && now >= next).then(|| {
                pressed.next = Some(now + REPEATS);
                pressed.extra
            })
        };
        match self.pressed.as_mut().and_then(due) {
            Some(strip::Extra::Key(place, with_shift)) => self.press(place, with_shift),
            Some(strip::Extra::Speak) => self.press_space(),
            _ => {}
        }
    }

    // The row of keys.

    fn press_extra(&mut self, id: u32, extra: strip::Extra) {
        self.pressed = Some(Pressed {
            id,
            extra,
            next: None,
        });
        match extra {
            strip::Extra::Control => self.is_control = !self.is_control,
            strip::Extra::Key(place, with_shift) => self.press(place, with_shift),
            strip::Extra::Speak => self.speak(),
        }
        self.show_keys();
    }

    pub(super) fn show_keys(&mut self) {
        let is_heard = self.is_heard();
        if let Some(keys) = &mut self.strip {
            let mut words = Vec::new();
            let pressed = self.pressed.as_ref().map(|pressed| pressed.extra);
            let is_bright = |key| match key {
                strip::Extra::Control if self.is_control => true,
                strip::Extra::Speak if is_heard => true,
                _ => pressed == Some(key),
            };
            strip::show(keys.columns(), self.can_hear, is_bright, &mut words);
            keys.show(&words);
            self.ask();
        }
    }
}
