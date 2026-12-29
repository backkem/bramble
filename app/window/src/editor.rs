//! The text of a view's field, as a keyboard changes it. The view draws it (decision 0112); here is what a system's own
//! field would do: the caret, what is chosen, what is composed.

use crate::stage::Held;
use bramble_screen_host::text::{Edit, Field, Range, Writing};

/// What a key came to in a field.
#[derive(Debug)]
pub(crate) enum Typed {
    /// The text or the caret is another.
    Edit(Edit),
    /// This is to go on the clipboard, and with it the edit that cut it out.
    Copy(String, Option<Edit>),
    /// What is on the clipboard is to be [`Editor::insert`]ed.
    Paste,
    /// Enter, in a field of one line.
    Entered,
    /// It was the field's, and changed nothing.
    Nothing,
    /// It does nothing to this text: the view's or the host's.
    NotMine,
}

/// The field a person writes in.
#[derive(Debug)]
pub(crate) struct Editor {
    writing: Writing,
    text: Vec<char>,
    /// Where choosing began, and the caret. Counted in characters, as all here.
    from: usize,
    caret: usize,
    composing: Option<(usize, usize)>,
}

impl Editor {
    pub(crate) fn new(field: Field) -> Self {
        let mut editor = Self {
            writing: Writing::new(field),
            text: Vec::new(),
            from: 0,
            caret: 0,
            composing: None,
        };
        editor.stands();
        editor
    }

    /// The view says a field: this one again, or another.
    pub(crate) fn write(&mut self, field: Field) {
        if field.id != self.id() {
            *self = Self::new(field);
            return;
        }
        let was = std::mem::take(&mut self.text);
        self.writing.write(field);
        self.stands();
        if was != self.text {
            self.composing = None;
        }
    }

    pub(crate) fn id(&self) -> u32 {
        self.writing.field().id
    }

    pub(crate) fn field(&self) -> &Field {
        self.writing.field()
    }

    pub(crate) fn stood(&self) -> String {
        self.text.iter().collect()
    }

    /// Takes over what the field holds.
    fn stands(&mut self) {
        let (text, chosen) = self.writing.stands();
        self.text = text.chars().collect();
        let at = |unit: u32| {
            let mut units = 0;
            let before = self.text.iter().take_while(|one| {
                units += one.len_utf16();
                units <= unit as usize
            });
            before.count()
        };
        let chosen = (at(chosen.start), at(chosen.end));
        // Which end of it the caret is at, only this knows.
        if self.chosen() != chosen {
            (self.from, self.caret) = chosen;
        }
    }

    /// The edit that tells the view of what stands here now.
    fn told(&mut self) -> Option<Edit> {
        let units = |chars: usize| {
            let before = self.text[..chars].iter().map(|one| one.len_utf16());
            before.sum::<usize>() as u32
        };
        let range = |a: usize, b: usize| Range {
            start: units(a),
            end: units(b),
        };
        let (start, end) = self.chosen();
        let (chosen, composing) = (range(start, end), self.composing.map(|(a, b)| range(a, b)));
        let text = self.stood();
        self.writing.holds(&text, chosen, composing)
    }

    fn chosen(&self) -> (usize, usize) {
        (self.from.min(self.caret), self.from.max(self.caret))
    }

    /// Puts `text` in the place of these, and the caret behind it.
    fn put(&mut self, (start, end): (usize, usize), text: &str) -> usize {
        let one_line = !self.field().lines;
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = text
            .chars()
            .map(|one| if one_line && one == '\n' { ' ' } else { one });
        let before = self.text.len() - (end - start);
        self.text.splice(start..end, text);
        self.caret = start + self.text.len() - before;
        self.from = self.caret;
        self.caret
    }

    /// Writes this in the place of what is chosen, or of what was composed.
    pub(crate) fn insert(&mut self, text: &str) -> Option<Edit> {
        let place = self.composing.take().unwrap_or(self.chosen());
        self.put(place, text);
        self.told()
    }

    /// A keyboard composes this, which it may change yet.
    pub(crate) fn compose(&mut self, text: &str) -> Option<Edit> {
        let place = self.composing.take().unwrap_or(self.chosen());
        let end = self.put(place, text);
        self.composing = (place.0 < end).then_some((place.0, end));
        self.told()
    }

    /// A key was pressed: which by its place, and what it types.
    pub(crate) fn key(&mut self, place: &str, text: Option<&str>, held: Held) -> Typed {
        let long = self.text.len();
        let (start, end) = self.chosen();
        let commands = held.control && !held.alt;
        // Where Alt alone writes further letters.
        let writes = cfg!(target_os = "macos");
        match place {
            "ArrowLeft" if start < end && !held.shift => self.go(start, held),
            "ArrowRight" if start < end && !held.shift => self.go(end, held),
            "ArrowLeft" => self.go(self.caret.saturating_sub(1), held),
            "ArrowRight" => self.go((self.caret + 1).min(long), held),
            "Home" => {
                let line = self.text[..self.caret].iter().rposition(|one| *one == '\n');
                self.go(line.map_or(0, |at| at + 1), held)
            }
            "End" => {
                let line = self.text[self.caret..].iter().position(|one| *one == '\n');
                self.go(line.map_or(long, |at| self.caret + at), held)
            }
            "Backspace" if start < end => self.did(|it| it.put((start, end), "")),
            "Backspace" => self.did(|it| it.put((start.saturating_sub(1), start), "")),
            "Delete" if start < end => self.did(|it| it.put((start, end), "")),
            "Delete" => self.did(|it| it.put((start, (start + 1).min(long)), "")),
            "Enter" | "NumpadEnter" if self.field().lines => {
                self.did(|it| it.put((start, end), "\n"))
            }
            "Enter" | "NumpadEnter" => Typed::Entered,
            "KeyA" if commands => self.did(|it| {
                (it.from, it.caret) = (0, long);
                long
            }),
            "KeyV" if commands => Typed::Paste,
            // Nothing of a password goes where others read it.
            "KeyC" | "KeyX" if commands && self.field().secret => Typed::Nothing,
            "KeyC" | "KeyX" if commands && start < end => {
                let text = self.text[start..end].iter().collect();
                let cut = place == "KeyX";
                Typed::Copy(text, cut.then(|| self.insert("")).flatten())
            }
            _ if held.command || commands || held.alt && !held.control && !writes => Typed::NotMine,
            _ => match text.filter(|text| !text.chars().any(char::is_control)) {
                Some(text) => self.insert(text).map_or(Typed::Nothing, Typed::Edit),
                None => Typed::NotMine,
            },
        }
    }

    fn go(&mut self, to: usize, held: Held) -> Typed {
        self.did(|it| {
            it.caret = to;
            if !held.shift {
                it.from = to;
            }
            to
        })
    }

    fn did(&mut self, does: impl FnOnce(&mut Self) -> usize) -> Typed {
        does(self);
        // What has nothing to do here, as Backspace in an empty text, is a key.
        self.told().map_or(Typed::NotMine, Typed::Edit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bramble_screen_host::text::{Enter, Mode, Place};

    fn field(text: &str, lines: bool, taken: u32) -> Field {
        let end = text.encode_utf16().count() as u32;
        let place = Place {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        };
        Field {
            id: 1,
            label: String::new(),
            text: text.into(),
            selected: Range { start: end, end },
            taken,
            place,
            caret: place,
            lines,
            secret: false,
            corrected: false,
            mode: Mode::Text,
            enter: Enter::Done,
        }
    }

    #[test]
    fn keys_do_what_they_do_in_any_field() {
        let mut it = Editor::new(field("one \u{1F600}", false, 0));
        let none = Held::default();
        let shift = Held {
            shift: true,
            ..none
        };
        let control = Held {
            control: true,
            ..none
        };
        // A character of two units goes whole.
        let Typed::Edit(edit) = it.key("Backspace", None, none) else {
            panic!("an edit")
        };
        assert_eq!((edit.replaced.start, edit.replaced.end), (4, 6));
        for (place, text, held, after) in [
            ("KeyT", Some("t"), none, "one t"),
            ("ArrowLeft", None, shift, "one t"),
            ("KeyW", Some("w"), none, "one w"),
            ("Home", None, none, "one w"),
            ("Delete", None, none, "ne w"),
            ("End", None, shift, "ne w"),
            ("Digit2", Some("2"), none, "2"),
            ("KeyA", Some("\u{1}"), control, "2"),
        ] {
            it.key(place, text, held);
            assert_eq!(it.stood(), after, "{place}");
        }
        assert!(matches!(it.key("KeyX", None, control), Typed::Copy(text, Some(_)) if text == "2"));
        assert_eq!(it.stood(), "");
        for place in ["Backspace", "ArrowLeft", "End", "KeyC", "KeyA"] {
            let held = if place.starts_with("Key") {
                control
            } else {
                none
            };
            assert!(
                matches!(it.key(place, None, held), Typed::NotMine),
                "{place}"
            );
        }
        assert!(matches!(it.key("Enter", None, none), Typed::Entered));
        assert!(matches!(it.key("ArrowUp", None, none), Typed::NotMine));
        // The key right of Alt types what it types.
        let right = Held {
            control: true,
            alt: true,
            ..none
        };
        it.key("KeyE", Some("\u{20AC}"), right);
        assert_eq!(it.stood(), "\u{20AC}");
    }

    #[test]
    fn what_is_composed_is_taken_back_and_put_right() {
        let mut it = Editor::new(field("a", true, 0));
        assert!(it.compose("k").unwrap().composing.is_some());
        it.compose("\u{304B}");
        assert_eq!(it.stood(), "a\u{304B}");
        assert!(it.insert("\u{52A0}").unwrap().composing.is_none());
        it.key("Enter", None, Held::default());
        assert_eq!(it.stood(), "a\u{52A0}\n");
        // The view has all of it and makes it another.
        it.write(field("B", true, 4));
        assert_eq!(it.stood(), "B");
    }
}
