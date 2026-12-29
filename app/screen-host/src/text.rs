//! What a person writes for a view that draws its text itself (`bramble:text`, decision 0112).
//!
//! The keyboard is the caller's, who knows its system: [`Word::Write`](crate::Word::Write) says where the view takes
//! text, [`View::hear`](crate::View::hear) tells it what was done there, and [`Writing`] stands between a view that is
//! on a thread of its own and an editor that does not wait for it.

use crate::state::State;
use crate::view::Word;
use std::collections::VecDeque;
use std::time::Duration;
use wasmtime::Result;
use wasmtime::component::{Component, HasSelf, Instance, Linker};

pub(crate) mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    wasmtime::component::bindgen!({
        path: "../../wit/text",
        world: "writes",
        imports: { default: trappable },
        exports: { default: async | store },
    });
}
use bindings::Writes;
use bindings::bramble::text::host;
pub use bindings::bramble::text::types::{Edit, Enter, Field, Mode, Place, Range, Word as Written};

/// How long after a touch or a key a view may use the clipboard: the browsers' transient activation.
const ACTED: Duration = Duration::from_secs(5);

/// The export by which a view hears of its field.
const TYPING: &str = "bramble:text/typing@0.1.0";

/// The part of a view that hears of its text, if it has one.
pub(crate) fn typing(
    component: &Component,
    instance: &Instance,
    store: impl wasmtime::AsContextMut<Data = State>,
) -> Result<Option<Writes>> {
    match component.get_export_index(None, TYPING) {
        Some(_) => Writes::new(store, instance).map(Some),
        None => Ok(None),
    }
}

pub(crate) fn link(linker: &mut Linker<State>) -> Result<()> {
    host::add_to_linker::<_, HasSelf<State>>(linker, |state| state)
}

impl State {
    /// Whether the person did something here just now.
    fn acts(&self) -> bool {
        self.acted.is_some_and(|at| at.elapsed() < ACTED)
    }
}

impl host::Host for State {
    fn write(&mut self, field: Field) -> Result<()> {
        self.tell(Word::Write(field));
        Ok(())
    }

    fn leave(&mut self) -> Result<()> {
        self.tell(Word::Leave);
        Ok(())
    }

    fn copy(&mut self, text: String) -> Result<()> {
        if self.acts() {
            self.tell(Word::Copy(text));
        }
        Ok(())
    }

    fn paste(&mut self) -> Result<()> {
        if self.acts() {
            self.tell(Word::Paste);
        }
        Ok(())
    }
}

/// A field that a view takes text in, as it stands in the caller's editor: any part of a system in which a person
/// changes a text and that says what stands there after.
///
/// The editor is never behind and the view may be, so what the view says of its text is brought up to date here with
/// what was done since. Both end with the same.
#[derive(Clone, Debug)]
pub struct Writing {
    field: Field,
    text: Vec<u16>,
    selected: Range,
    composing: Option<Range>,
    count: u32,
    /// What the view has not said to have.
    open: VecDeque<Edit>,
}

impl Writing {
    /// The view takes text in this field from now on. The editor is to hold what [`Writing::stands`] says.
    pub fn new(field: Field) -> Self {
        let mut writing = Self {
            text: Vec::new(),
            selected: at(0),
            composing: None,
            count: field.taken,
            open: VecDeque::new(),
            field,
        };
        writing.settle();
        writing
    }

    /// The view says the same field again. The editor is to hold what [`Writing::stands`] says after it.
    pub fn write(&mut self, field: Field) {
        self.field = field;
        self.open.retain(|edit| edit.count > self.field.taken);
        let was = std::mem::take(&mut self.text);
        self.settle();
        if was != self.text {
            self.composing = None;
        }
    }

    /// The field as the view said it last.
    pub fn field(&self) -> &Field {
        &self.field
    }

    /// The text, and what is chosen of it.
    pub fn stands(&self) -> (String, Range) {
        (String::from_utf16_lossy(&self.text), self.selected)
    }

    /// This stands in the editor now. The edit that tells the view of it, if anything is another.
    pub fn holds(&mut self, text: &str, selected: Range, composing: Option<Range>) -> Option<Edit> {
        let now: Vec<u16> = text.encode_utf16().collect();
        let composing = composing.filter(|range| range.start < range.end);
        if now == self.text && same(selected, self.selected) && alike(composing, self.composing) {
            return None;
        }
        let (replaced, text) = match now == self.text {
            true => (at(selected.start), String::new()),
            false => between(&self.text, &now),
        };
        self.count = self.count.wrapping_add(1);
        let edit = Edit {
            count: self.count,
            replaced,
            text,
            selected,
            composing,
        };
        (self.text, self.selected, self.composing) = (now, selected, composing);
        self.open.push_back(edit.clone());
        Some(edit)
    }

    /// Makes the text from the view's and the edits that are not in it.
    fn settle(&mut self) {
        self.text = self.field.text.encode_utf16().collect();
        self.selected = self.field.selected;
        for edit in &self.open {
            let end = (edit.replaced.end as usize).min(self.text.len());
            let start = (edit.replaced.start as usize).min(end);
            self.text.splice(start..end, edit.text.encode_utf16());
            self.selected = edit.selected;
        }
        let most = self.text.len() as u32;
        self.selected.start = self.selected.start.min(most);
        self.selected.end = self.selected.end.min(most);
    }
}

fn at(place: u32) -> Range {
    Range {
        start: place,
        end: place,
    }
}

fn same(one: Range, other: Range) -> bool {
    (one.start, one.end) == (other.start, other.end)
}

fn alike(one: Option<Range>, other: Option<Range>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => same(one, other),
        (None, None) => true,
        _ => false,
    }
}

/// The least that makes `now` of `old`, never beginning or ending in the middle of a character.
fn between(old: &[u16], now: &[u16]) -> (Range, String) {
    let halves = |text: &[u16], at: usize| {
        let high = at > 0 && (0xD800..0xDC00).contains(&text[at - 1]);
        let low = text.get(at);
        high && low.is_some_and(|low| (0xDC00..0xE000).contains(low))
    };
    let mut start = old.iter().zip(now).take_while(|(a, b)| a == b).count();
    if halves(old, start) || halves(now, start) {
        start -= 1;
    }
    let ends = old[start..].iter().rev().zip(now[start..].iter().rev());
    let mut end = ends.take_while(|(a, b)| a == b).count();
    if halves(old, old.len() - end) || halves(now, now.len() - end) {
        end -= 1;
    }
    let replaced = Range {
        start: start as u32,
        end: (old.len() - end) as u32,
    };
    let text = String::from_utf16_lossy(&now[start..now.len() - end]);
    (replaced, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(text: &str, taken: u32) -> Field {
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
            selected: at(end),
            taken,
            place,
            caret: place,
            lines: false,
            secret: false,
            corrected: true,
            mode: Mode::Text,
            enter: Enter::Done,
        }
    }

    fn after(old: &str, edit: &Edit) -> String {
        let mut units: Vec<u16> = old.encode_utf16().collect();
        let (start, end) = (edit.replaced.start as usize, edit.replaced.end as usize);
        units.splice(start..end, edit.text.encode_utf16());
        String::from_utf16(&units).expect("whole characters")
    }

    #[test]
    fn an_edit_is_the_least_and_makes_the_new_text() {
        for (old, now, replaced, text) in [
            ("", "a", (0, 0), "a"),
            ("abc", "abXc", (2, 2), "X"),
            ("aaa", "aa", (2, 3), ""),
            ("teh dog", "the dog", (1, 3), "he"),
            // Two characters that share a half are not told by it.
            ("\u{1F600}", "\u{1F601}", (0, 2), "\u{1F601}"),
            ("a\u{1F600}", "a", (1, 3), ""),
        ] {
            let mut writing = Writing::new(field(old, 0));
            let end = now.encode_utf16().count() as u32;
            let edit = writing.holds(now, at(end), None).expect("it is another");
            assert_eq!((edit.replaced.start, edit.replaced.end), replaced);
            assert_eq!(edit.text, text);
            assert_eq!(after(old, &edit), now);
        }
    }

    #[test]
    fn a_view_that_is_behind_loses_nothing() {
        let mut writing = Writing::new(field("", 0));
        assert!(writing.holds("", at(0), None).is_none());
        let h = writing.holds("h", at(1), Some(Range { start: 0, end: 1 }));
        assert_eq!(h.expect("typed").count, 1);
        assert_eq!(writing.holds("hi", at(2), None).expect("typed").count, 2);
        // It says what it made of the first; the second is done again on that.
        writing.write(field("H", 1));
        assert_eq!(writing.stands().0, "Hi");
        // It has both.
        writing.write(field("Hi", 2));
        assert_eq!(writing.stands().0, "Hi");
        assert!(writing.holds("Hi", at(2), None).is_none());
        // It empties the field, and has not the last yet: that lies past the end and is done at the end.
        let third = writing.holds("Hi!", at(3), None).expect("typed");
        assert_eq!((third.replaced.start, third.replaced.end), (2, 2));
        writing.write(field("", 2));
        let (text, selected) = writing.stands();
        assert_eq!((&*text, selected.start), ("!", 1));
    }

    #[test]
    fn a_caret_and_what_is_composed_are_told_too() {
        let mut writing = Writing::new(field("one", 0));
        let moved = writing.holds("one", at(1), None).expect("the caret");
        assert_eq!(
            (moved.replaced.start, moved.text.as_str(), moved.count),
            (1, "", 1)
        );
        let composing = Some(Range { start: 0, end: 3 });
        assert!(writing.holds("one", at(1), composing).is_some());
        assert!(writing.holds("one", at(1), composing).is_none());
        let done = writing.holds("one", at(1), None).expect("composed");
        assert!(done.composing.is_none());
    }
}
