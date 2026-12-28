//! What follows an escape: read to its end, and done.

use crate::args::Args;
use crate::cell::cell;
use crate::modes::{Modes, Mouse, Shape};
use crate::style::{Colour, Marks, Style};
use crate::terminal::{Outside, Saved, State, Terminal};
use core::ops::Range;

/// What ends anything begun.
fn ends(byte: u8) -> bool {
    matches!(byte, 0x18 | 0x1a | 0x1b)
}

fn after(byte: u8) -> State {
    if byte == 0x1b {
        State::Escape
    } else {
        State::Ground
    }
}

impl Terminal {
    /// Reads on in what an escape began.
    pub(crate) fn sequence<'a>(&mut self, bytes: &'a [u8], outside: &mut impl Outside) -> &'a [u8] {
        match self.state {
            State::Escape => self.escape(bytes),
            State::Between(first) => self.between(first, bytes),
            State::Control => self.control_sequence(bytes, outside),
            State::Word => self.word(bytes, outside),
            State::Lost => self.leave_out(bytes, |byte| ends(byte) || matches!(byte, 0x40..=0x7e)),
            State::Skip => self.leave_out(bytes, ends),
            State::Ground | State::Character => bytes,
        }
    }

    fn leave_out<'a>(&mut self, bytes: &'a [u8], ends: impl Fn(u8) -> bool) -> &'a [u8] {
        let Some(at) = bytes.iter().position(|byte| ends(*byte)) else {
            return &[];
        };
        self.state = after(bytes[at]);
        &bytes[at + 1..]
    }

    fn escape<'a>(&mut self, bytes: &'a [u8]) -> &'a [u8] {
        let Some((&byte, rest)) = bytes.split_first() else {
            return bytes;
        };
        self.state = State::Ground;
        if byte != b'[' {
            self.printed = None;
        }
        match byte {
            b'[' => {
                self.args = Args::default();
                (self.private, self.between) = (0, 0);
                self.state = State::Control;
            }
            b']' => {
                self.word.clear();
                self.word_lost = false;
                self.state = State::Word;
            }
            b'P' | b'X' | b'^' | b'_' => self.state = State::Skip,
            0x20..=0x2f => self.state = State::Between(byte),
            b'7' => self.save(),
            b'8' => self.restore(),
            b'D' => {
                self.x = self.x.min(self.edge());
                self.feed(false);
            }
            b'E' => {
                self.x = 0;
                self.feed(false);
            }
            b'H' => self.stop(true),
            b'M' => {
                self.x = self.x.min(self.edge());
                self.reverse();
            }
            b'c' => self.reset(),
            b'=' => self.modes.keypad = true,
            b'>' => self.modes.keypad = false,
            0x1b => self.state = State::Escape,
            // It was no sequence, and what comes is a character.
            0x80.. => return bytes,
            _ => {}
        }
        rest
    }

    fn between<'a>(&mut self, first: u8, bytes: &'a [u8]) -> &'a [u8] {
        let Some((&byte, rest)) = bytes.split_first() else {
            return bytes;
        };
        self.state = State::Ground;
        match (first, byte) {
            (_, 0x20..=0x2f) => self.state = State::Between(0),
            (_, 0x1b) => self.state = State::Escape,
            (_, 0x80..) => return bytes,
            (b'(', _) => self.drawing[0] = byte == b'0',
            (b')', _) => self.drawing[1] = byte == b'0',
            (b'#', b'8') => {
                let pen = self.pen();
                for y in 0..self.grid.rows {
                    self.grid.clear(self.grid.at(y), cell(u16::from(b'E'), pen));
                }
                (self.x, self.y) = (0, 0);
            }
            _ => {}
        }
        rest
    }

    fn control_sequence<'a>(&mut self, bytes: &'a [u8], outside: &mut impl Outside) -> &'a [u8] {
        for (at, &byte) in bytes.iter().enumerate() {
            match byte {
                b'0'..=b'9' if self.between == 0 => self.args.digit(byte - b'0'),
                b';' if self.between == 0 => self.args.next(false),
                b':' if self.between == 0 => self.args.next(true),
                b'<'..=b'?' if self.private == 0 && self.args.len() == 0 && self.between == 0 => {
                    self.private = byte;
                }
                0x20..=0x2f if self.between == 0 => self.between = byte,
                0x20..=0x3f => {
                    self.state = State::Lost;
                    return &bytes[at + 1..];
                }
                0x40..=0x7e => {
                    self.state = State::Ground;
                    self.does(byte, outside);
                    self.printed = None;
                    return &bytes[at + 1..];
                }
                0x18 | 0x1a | 0x1b => {
                    self.state = after(byte);
                    return &bytes[at + 1..];
                }
                0..=0x1f => self.control(byte, outside),
                0x7f => {}
                0x80.. => {
                    self.state = State::Ground;
                    return &bytes[at..];
                }
            }
        }
        &[]
    }

    fn word<'a>(&mut self, bytes: &'a [u8], outside: &mut impl Outside) -> &'a [u8] {
        let end = bytes.iter().position(|byte| ends(*byte) || *byte == 0x07);
        let more = &bytes[..end.unwrap_or(bytes.len())];
        // Never more than the room that was taken for it.
        if self.word.len() + more.len() > self.word.capacity() {
            self.word_lost = true;
        } else {
            self.word.extend_from_slice(more);
        }
        let Some(end) = end else { return &[] };
        self.state = after(bytes[end]);
        if !self.word_lost && matches!(bytes[end], 0x07 | 0x1b) {
            self.told(outside);
        }
        &bytes[end + 1..]
    }

    /// Does what an `OSC` says, or tells it.
    fn told(&mut self, outside: &mut impl Outside) {
        let end = self.word.iter().position(|byte| *byte == b';');
        let end = end.unwrap_or(self.word.len());
        let number = self.word[..end].iter().try_fold(0_u16, |sum, byte| {
            let digit = byte.checked_sub(b'0').filter(|digit| *digit < 10)?;
            sum.checked_mul(10)?.checked_add(u16::from(digit))
        });
        let text = self.word.get(end + 1..).unwrap_or_default();
        match number {
            Some(8) => {
                // `8 ; params ; address`, and no address ends the link.
                let params = text.iter().position(|byte| *byte == b';');
                let start = params.map_or(self.word.len(), |params| end + params + 2);
                let link = self.link_to(start);
                self.pick(|pen| pen.link = link);
            }
            Some(number) if end > 0 => outside.told(number, text),
            _ => {}
        }
    }

    // Moving.

    fn edge(&self) -> usize {
        self.grid.columns - 1
    }

    /// A row up, scrolling down at the first that scrolls.
    fn reverse(&mut self) {
        if self.y == self.first {
            let blank = self.blank();
            self.grid.down(self.first..self.last + 1, 1, blank);
        } else {
            self.y = self.y.saturating_sub(1);
        }
        self.x = self.x.min(self.edge());
    }

    fn go(&mut self, x: usize, y: usize) {
        self.x = x.min(self.edge());
        self.y = if self.modes.origin {
            (self.first + y).min(self.last)
        } else {
            y.min(self.grid.rows - 1)
        };
    }

    fn go_up(&mut self, by: usize) {
        let least = if self.y >= self.first { self.first } else { 0 };
        self.y = self.y.saturating_sub(by).max(least);
        self.x = self.x.min(self.edge());
    }

    fn go_down(&mut self, by: usize) {
        let most = if self.y <= self.last {
            self.last
        } else {
            self.grid.rows - 1
        };
        self.y = (self.y + by).min(most);
        self.x = self.x.min(self.edge());
    }

    pub(crate) fn tab(&mut self, by: usize) {
        for _ in 0..by.min(self.grid.columns) {
            if self.x < self.grid.columns {
                let next = (self.x + 1..self.grid.columns).find(|x| self.tabs[*x]);
                self.x = next.unwrap_or(self.edge());
            }
        }
    }

    fn tab_back(&mut self, by: usize) {
        for _ in 0..by.min(self.grid.columns) {
            let before = (0..self.x).rev().find(|x| self.tabs[*x]);
            self.x = before.unwrap_or(0);
        }
    }

    fn stop(&mut self, is: bool) {
        if let Some(stop) = self.tabs.get_mut(self.x) {
            *stop = is;
        }
    }

    fn save(&mut self) {
        self.saved[usize::from(self.grid.other)] = Saved {
            x: self.x,
            y: self.y,
            pen: self.pen,
            drawing: self.drawing,
            shifted: self.shifted,
        };
    }

    fn restore(&mut self) {
        let saved = self.saved[usize::from(self.grid.other)];
        self.x = saved.x.min(self.grid.columns);
        self.y = saved.y.min(self.grid.rows - 1);
        (self.drawing, self.shifted) = (saved.drawing, saved.shifted);
        self.pick(|pen| {
            *pen = Style {
                link: pen.link,
                ..saved.pen
            }
        });
    }

    // Erasing.

    fn clear(&mut self, rows: Range<usize>) {
        let blank = self.blank();
        for y in rows {
            self.grid.clear(self.grid.at(y), blank);
        }
    }

    fn erase_screen(&mut self, which: u16) {
        let (columns, rows) = (self.grid.columns, self.grid.rows);
        match which {
            0 => {
                self.erase(self.y, self.x.min(columns)..columns, self.x == 0);
                self.clear(self.y + 1..rows);
            }
            1 => {
                self.erase(self.y, 0..(self.x + 1).min(columns), true);
                if self.x + 1 >= columns && self.y + 1 < rows {
                    let next = self.grid.at(self.y + 1);
                    self.grid.wrapped[next] = false;
                }
                self.clear(0..self.y);
            }
            2 => self.clear(0..rows),
            3 if !self.grid.other => self.grid.history = 0,
            _ => {}
        }
    }

    fn erase_line(&mut self, which: u16) {
        let columns = self.grid.columns;
        match which {
            0 => self.erase(self.y, self.x.min(columns)..columns, self.x == 0),
            1 => self.erase(self.y, 0..(self.x + 1).min(columns), false),
            2 => self.erase(self.y, 0..columns, true),
            _ => {}
        }
    }

    // Control sequences.

    fn does(&mut self, byte: u8, outside: &mut impl Outside) {
        let args = self.args;
        let first = args.get(0);
        match (self.private, self.between, byte) {
            (0, 0, _) => self.does_plain(byte, &args, outside),
            (b'?', 0, b'h' | b'l') => {
                (0..args.len()).for_each(|at| self.set(args.get(at), byte == b'h'));
            }
            (b'?', 0, b'J') => self.erase_screen(first),
            (b'?', 0, b'K') => self.erase_line(first),
            (b'?', 0, b'n') if first == 6 => {
                let (x, y) = self.place();
                say(outside, "\x1b[?", &[y, x], "R");
            }
            (b'?', b'$', b'p') => say(outside, "\x1b[?", &[first, self.is_set(first)], "$y"),
            (0, b'$', b'p') => {
                let is = match first {
                    4 => 2 - u16::from(self.modes.insert),
                    20 => 2 - u16::from(self.modes.newline),
                    _ => 0,
                };
                say(outside, "\x1b[", &[first, is], "$y");
            }
            (b'>', 0, b'c') if first == 0 => outside.answer(b"\x1b[>0;276;0c"),
            (0, b' ', b'q') => {
                self.modes.blinks = first == 0 || first % 2 == 1;
                self.modes.shape = match first {
                    3 | 4 => Shape::Underline,
                    5 | 6 => Shape::Bar,
                    _ => Shape::Block,
                };
            }
            (0, b'!', b'p') => self.soft_reset(),
            _ => {}
        }
    }

    fn does_plain(&mut self, byte: u8, args: &Args, outside: &mut impl Outside) {
        let many = args.many(0);
        let scrolling = self.first..self.last + 1;
        match byte {
            b'm' => self.colours(args),
            b'A' => self.go_up(many),
            b'B' => self.go_down(many),
            b'e' => {
                let last = if self.modes.origin {
                    self.last
                } else {
                    self.grid.rows - 1
                };
                self.y = (self.y + many).min(last);
                self.x = self.x.min(self.edge());
            }
            b'C' | b'a' => self.x = (self.x + many).min(self.edge()),
            b'D' => self.x = self.x.min(self.edge()).saturating_sub(many),
            b'E' => {
                self.go_down(many);
                self.x = 0;
            }
            b'F' => {
                self.go_up(many);
                self.x = 0;
            }
            b'G' | b'`' => self.x = (many - 1).min(self.edge()),
            b'H' | b'f' => self.go(args.many(1) - 1, many - 1),
            b'd' => self.go(self.x, many - 1),
            b'I' => self.tab(many),
            b'Z' => self.tab_back(many),
            b'J' => self.erase_screen(args.get(0)),
            b'K' => self.erase_line(args.get(0)),
            b'X' => {
                self.x = self.x.min(self.edge());
                let end = (self.x + many).min(self.grid.columns);
                self.erase(self.y, self.x..end, false);
            }
            b'@' => {
                let blank = self.blank();
                self.insert(many, blank);
            }
            b'P' => self.delete(many),
            b'L' | b'M' if scrolling.contains(&self.y) => {
                let blank = self.blank();
                let rows = self.y..scrolling.end;
                if byte == b'L' {
                    self.grid.down(rows, many, blank);
                } else {
                    self.grid.up(rows, many, blank);
                }
                self.x = 0;
            }
            b'S' => {
                let blank = self.blank();
                self.grid.up(scrolling, many, blank);
            }
            b'T' if args.len() < 2 => {
                let blank = self.blank();
                self.grid.down(scrolling, many, blank);
            }
            b'b' => {
                let most = self.grid.columns * self.grid.rows;
                if let Some(c) = self.printed {
                    (0..many.min(most)).for_each(|_| self.print(c));
                }
            }
            b'r' => {
                let rows = self.grid.rows;
                let last = match usize::from(args.get(1)) {
                    0 => rows,
                    last => last.min(rows),
                };
                if last > many {
                    (self.first, self.last) = (many - 1, last - 1);
                    self.go(0, 0);
                }
            }
            b's' => self.save(),
            b'u' => self.restore(),
            b'g' => match args.get(0) {
                0 => self.stop(false),
                3 => self.tabs.fill(false),
                _ => {}
            },
            b'h' | b'l' => {
                for at in 0..args.len() {
                    match args.get(at) {
                        4 => self.modes.insert = byte == b'h',
                        20 => self.modes.newline = byte == b'h',
                        _ => {}
                    }
                }
            }
            b'c' if args.get(0) == 0 => outside.answer(b"\x1b[?62;22c"),
            b'n' if args.get(0) == 5 => outside.answer(b"\x1b[0n"),
            b'n' if args.get(0) == 6 => {
                let (x, y) = self.place();
                say(outside, "\x1b[", &[y, x], "R");
            }
            b't' if args.get(0) == 18 => {
                let size = self.size();
                say(outside, "\x1b[8;", &[size.rows, size.columns], "t");
            }
            _ => {}
        }
    }

    /// The cursor as a program is told of it, from one.
    fn place(&self) -> (u16, u16) {
        let (x, y) = self.cursor();
        let above = if self.modes.origin {
            self.first as u16
        } else {
            0
        };
        (x + 1, y.saturating_sub(above) + 1)
    }

    fn colours(&mut self, args: &Args) {
        let link = self.pen.link;
        let none = Style {
            link,
            ..Style::default()
        };
        let mut pen = if args.len() == 0 { none } else { self.pen };
        let mut at = 0;
        while at < args.len() {
            let more = args.more(at);
            let mut took = 1 + more;
            let what = args.get(at);
            let palette = |from: u16| Colour::palette((what - from) as u8);
            match what {
                0 => pen = none,
                1 => pen.marks |= Marks::BOLD,
                2 => pen.marks |= Marks::DIM,
                3 => pen.marks |= Marks::ITALIC,
                4 if more > 0 => pen.marks = pen.marks.underlined(args.get(at + 1).min(5) as u8),
                4 => pen.marks = pen.marks.underlined(1),
                5 | 6 => pen.marks |= Marks::BLINK,
                7 => pen.marks |= Marks::INVERSE,
                8 => pen.marks |= Marks::HIDDEN,
                9 => pen.marks |= Marks::STRUCK,
                21 => pen.marks = pen.marks.underlined(2),
                22 => pen.marks = pen.marks.without(Marks::BOLD | Marks::DIM),
                23 => pen.marks = pen.marks.without(Marks::ITALIC),
                24 => pen.marks = pen.marks.underlined(0),
                25 => pen.marks = pen.marks.without(Marks::BLINK),
                27 => pen.marks = pen.marks.without(Marks::INVERSE),
                28 => pen.marks = pen.marks.without(Marks::HIDDEN),
                29 => pen.marks = pen.marks.without(Marks::STRUCK),
                30..=37 => pen.ink = palette(30),
                39 => pen.ink = Colour::OWN,
                40..=47 => pen.ground = palette(40),
                49 => pen.ground = Colour::OWN,
                53 => pen.marks |= Marks::OVERLINE,
                55 => pen.marks = pen.marks.without(Marks::OVERLINE),
                59 => pen.line = Colour::OWN,
                90..=97 => pen.ink = palette(90 - 8),
                100..=107 => pen.ground = palette(100 - 8),
                38 | 48 | 58 => {
                    let (colour, all) = colour(args, at, more);
                    took = all;
                    let place = match what {
                        38 => &mut pen.ink,
                        48 => &mut pen.ground,
                        _ => &mut pen.line,
                    };
                    *place = colour.unwrap_or(*place);
                }
                _ => {}
            }
            at += took;
        }
        self.pick(|it| *it = pen);
    }

    /// Which screen is seen. The cursor stays where it is.
    fn see(&mut self, other: bool) {
        if self.grid.other != other {
            self.grid.other = other;
            if other {
                self.clear(0..self.grid.rows);
            }
        }
    }

    fn set(&mut self, mode: u16, on: bool) {
        let modes = &mut self.modes;
        let mouse = |wanted| if on { wanted } else { Mouse::Off };
        match mode {
            1 => modes.arrows = on,
            5 => modes.reversed = on,
            6 => {
                modes.origin = on;
                self.go(0, 0);
            }
            7 => modes.wrap = on,
            9 => modes.mouse = mouse(Mouse::Presses),
            12 => modes.blinks = on,
            25 => modes.cursor = on,
            66 => modes.keypad = on,
            1000 => modes.mouse = mouse(Mouse::Buttons),
            1002 => modes.mouse = mouse(Mouse::Drags),
            1003 => modes.mouse = mouse(Mouse::Moves),
            1004 => modes.focus = on,
            1006 => modes.decimal_mouse = on,
            47 | 1047 => self.see(on),
            1048 if on => self.save(),
            1048 => self.restore(),
            1049 if on => {
                self.save();
                self.see(true);
            }
            1049 => {
                self.see(false);
                self.restore();
            }
            2004 => modes.pastes = on,
            2026 => self.held = on,
            7772 => modes.guesses = on,
            _ => {}
        }
    }

    /// As `DECRQM` is answered: 1 set, 2 not, 0 unknown.
    fn is_set(&self, mode: u16) -> u16 {
        let modes = &self.modes;
        let on = match mode {
            1 => modes.arrows,
            5 => modes.reversed,
            6 => modes.origin,
            7 => modes.wrap,
            9 => modes.mouse == Mouse::Presses,
            12 => modes.blinks,
            25 => modes.cursor,
            66 => modes.keypad,
            47 | 1047 | 1049 => self.grid.other,
            1000 => modes.mouse == Mouse::Buttons,
            1002 => modes.mouse == Mouse::Drags,
            1003 => modes.mouse == Mouse::Moves,
            1004 => modes.focus,
            1006 => modes.decimal_mouse,
            2004 => modes.pastes,
            2026 => self.held,
            7772 => modes.guesses,
            _ => return 0,
        };
        2 - u16::from(on)
    }

    fn soft_reset(&mut self) {
        (self.first, self.last) = (0, self.grid.rows - 1);
        self.pick(|pen| *pen = Style::default());
        self.modes = Modes {
            mouse: self.modes.mouse,
            decimal_mouse: self.modes.decimal_mouse,
            pastes: self.modes.pastes,
            focus: self.modes.focus,
            reversed: self.modes.reversed,
            ..Modes::default()
        };
        (self.drawing, self.shifted) = ([false; 2], false);
        self.saved[usize::from(self.grid.other)] = Saved::default();
    }

    /// As it was when it was made.
    fn reset(&mut self) {
        self.soft_reset();
        self.modes = Modes::default();
        self.held = false;
        self.saved = [Saved::default(); 2];
        for (at, stop) in self.tabs.iter_mut().enumerate() {
            *stop = at % 8 == 0;
        }
        for other in [true, false] {
            self.grid.other = other;
            self.clear(0..self.grid.rows);
        }
        self.grid.history = 0;
        (self.x, self.y) = (0, 0);
        self.printed = None;
    }
}

/// The colour after a 38, 48 or 58 at `at`, and how many numbers it took with that one. `more` follow it with colons.
fn colour(args: &Args, at: usize, more: usize) -> (Option<Colour>, usize) {
    let part = |at| args.get(at).min(255) as u8;
    let rgb = |at| Some(Colour::rgb([part(at), part(at + 1), part(at + 2)]));
    let palette = Some(Colour::palette(part(at + 2)));
    match (args.get(at + 1), more) {
        (5, 0) => (palette, 3),
        (2, 0) => (rgb(at + 2), 5),
        (_, 0) => (None, 2),
        (5, _) => (palette, 1 + more),
        // A colour space may stand before the three.
        (2, 5..) => (rgb(at + 3), 1 + more),
        (2, _) => (rgb(at + 2), 1 + more),
        _ => (None, 1 + more),
    }
}

/// Answers with numbers between two texts, without taking memory.
fn say(outside: &mut impl Outside, before: &str, numbers: &[u16], after: &str) {
    let mut text = [0_u8; 32];
    let mut length = 0;
    let mut put = |byte: u8| {
        if let Some(place) = text.get_mut(length) {
            *place = byte;
            length += 1;
        }
    };
    before.bytes().for_each(&mut put);
    for (at, number) in numbers.iter().enumerate() {
        if at > 0 {
            put(b';');
        }
        let digits = [10_000, 1000, 100, 10, 1];
        let skip = digits[..4]
            .iter()
            .take_while(|unit| *number < **unit)
            .count();
        for unit in &digits[skip..] {
            put(b'0' + (number / unit % 10) as u8);
        }
    }
    after.bytes().for_each(&mut put);
    outside.answer(&text[..length]);
}
