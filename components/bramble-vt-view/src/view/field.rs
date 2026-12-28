//! Where the person writes: a field of the host's (`bramble:text`) that is nothing but the way in for a keyboard.
//!
//! Nothing is ever drawn of it. With a real keyboard its text is empty whenever the program has what was typed, so that every
//! key which only does something to a text is a key as before, Backspace and the arrows too. A keyboard on the screen says
//! nothing but what becomes of the text, so for one there are unseen spaces before it.

use super::View;
use super::text::host as text;
use super::text::types::{Edit, Enter, Field, Mode, Place, Range, Word};
use crate::{Line, PADDING};

/// The field that is written in.
pub(super) struct Writes {
    id: u32,
    /// The last edit that is in the line.
    taken: u32,
    line: Line,
    /// It is for a keyboard on the screen.
    pub(super) is_soft: bool,
    /// What stands in it is what was chosen of the terminal, for the host to copy.
    pub(super) quotes: bool,
}

impl View {
    /// Has the person write here, on a keyboard on the screen or a real one.
    pub(super) fn write(&mut self, is_soft: bool) {
        if self.writes.as_ref().is_some_and(|w| w.is_soft == is_soft) {
            return;
        }
        self.fields += 1;
        self.writes = Some(Writes {
            id: self.fields,
            taken: 0,
            line: Line::default(),
            is_soft,
            quotes: false,
        });
        self.begin();
        // The row of keys comes or goes with a keyboard on the screen, and nothing else is another for it.
        if is_soft || self.strip.is_some() {
            self.arrange(false);
        }
    }

    /// What was typed is the program's: the field begins anew.
    pub(super) fn begin(&mut self) {
        let Some(writes) = &mut self.writes else {
            return;
        };
        let stands = if writes.is_soft { PADDING } else { "" };
        writes.line.begin(stands);
        writes.quotes = false;
        self.say_field(stands.to_owned());
    }

    /// Lays what is chosen into the field, where the host can copy it.
    pub(super) fn quote(&mut self) {
        let Some(choice) = &self.choice else { return };
        let chosen = choice.text(&self.terminal);
        if let Some(writes) = &mut self.writes
            && !chosen.is_empty()
        {
            writes.quotes = true;
            writes.line.begin(&chosen);
            self.say_field(chosen);
        }
    }

    fn say_field(&self, stands: String) {
        let Some(writes) = &self.writes else { return };
        let (width, height) = (self.board.pen().width(), self.board.pen().height());
        let (width, height) = (f64::from(width), f64::from(height));
        let end = writes.line.end();
        let size = self.terminal.size();
        // The caret, or what is chosen: beside it the host shows its guesses, and what can be done.
        let (start, (x, y), wide) = match &self.choice {
            Some(choice) if writes.quotes => {
                let (first, last) = choice.seen(&self.terminal, self.seen.up);
                let columns = u32::from(size.columns);
                let at = (first % columns, first / columns);
                (0, at, (last - first).min(columns - at.0))
            }
            _ => {
                let (x, y) = self.terminal.cursor();
                (end, (x.into(), u32::from(y) + self.seen.up as u32), 1)
            }
        };
        let (left, top) = (f64::from(self.seen.left), f64::from(self.seen.top));
        let place = Place {
            x: left,
            y: top,
            width: width * f64::from(size.columns),
            height: height * f64::from(size.rows),
        };
        let y = y.min(u32::from(size.rows) - 1);
        text::write(&Field {
            id: writes.id,
            label: "Terminal".to_owned(),
            text: stands,
            selected: Range { start, end },
            taken: writes.taken,
            place,
            caret: Place {
                x: f64::from(x).mul_add(width, left),
                y: f64::from(y).mul_add(height, top),
                width: width * f64::from(wide),
                height,
            },
            // Its Enter is a key, and what is pasted keeps its lines.
            lines: true,
            secret: false,
            corrected: false,
            mode: Mode::Text,
            enter: Enter::Enter,
        });
    }

    pub(super) fn hear(&mut self, field: u32, word: &Word) {
        if self.writes.as_ref().is_none_or(|writes| writes.id != field) {
            return;
        }
        match word {
            Word::Edit(edit) => self.edit(edit),
            Word::Entered => {}
            Word::Left => self.left(),
        }
    }

    fn edit(&mut self, edit: &Edit) {
        let Some(writes) = &mut self.writes else {
            return;
        };
        writes.taken = edit.count;
        let is_same = edit.text.is_empty() && edit.replaced.start == edit.replaced.end;
        if writes.quotes {
            // Another part of it is chosen, or it is left.
            if is_same && edit.selected.start != edit.selected.end {
                return;
            }
            self.choice = None;
            // What is typed or pasted in its place is for the program; the rest was never there.
            writes.line.begin("");
            let end = edit.text.encode_utf16().count() as u32;
            writes.line.change(&(0..0), &edit.text, &(end..end), false);
        } else {
            let part = |range: &Range| range.start..range.end;
            let (replaced, selected) = (part(&edit.replaced), part(&edit.selected));
            let composes = edit.composing.is_some();
            writes
                .line
                .change(&replaced, &edit.text, &selected, composes);
            // What a real keyboard composes is one letter in the end, and no steps to it.
            if composes && !writes.is_soft {
                return;
            }
        }
        let modes = *self.terminal.modes();
        let typed = &mut self.out.typed;
        let before = typed.len();
        let is_key = if edit.text == "\n" {
            self.keys.say("Enter", None, &modes, typed);
            true
        } else {
            self.is_control && self.keys.control(&edit.text, typed)
        };
        if !is_key {
            writes.line.say(&modes, typed);
        }
        let is_typed = typed.len() > before;
        let is_over = !writes.is_soft
            || is_key
            || writes.quotes
            || (writes.line.is_worn() && edit.composing.is_none());
        if is_typed {
            self.typed(before);
        }
        if is_over {
            self.begin();
        }
    }

    /// The host has the field no more.
    fn left(&mut self) {
        let was_soft = self.writes.take().is_none_or(|writes| writes.is_soft);
        if !was_soft && self.setting.focused {
            // The window was not left, and no keyboard put away: that was Escape.
            self.press("Escape", false);
            self.write(false);
        }
        self.arrange(false);
    }
}
