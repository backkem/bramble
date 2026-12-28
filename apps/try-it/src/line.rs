//! What stands in the line, and what a keyboard does to it.

use std::ops::Range;

/// One line of text. Places in it are counted in UTF-16 code units, as `bramble:text` does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    text: String,
    selected: Range<u32>,
    composing: Option<Range<u32>>,
    taken: u32,
}

fn units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

impl Line {
    /// What stands there.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// What is chosen of it, or where the caret is.
    #[must_use]
    pub fn selected(&self) -> Range<u32> {
        self.selected.clone()
    }

    /// What the keyboard may still change.
    #[must_use]
    pub fn composing(&self) -> Option<Range<u32>> {
        self.composing.clone()
    }

    /// The number of the last change that is in it.
    #[must_use]
    pub fn taken(&self) -> u32 {
        self.taken
    }

    /// A keyboard's change, of this number: `text` takes the place of `replaced`.
    pub fn change(
        &mut self,
        number: u32,
        replaced: Range<u32>,
        text: &str,
        selected: Range<u32>,
        composing: Option<Range<u32>>,
    ) {
        let (start, end) = (self.byte(replaced.start), self.byte(replaced.end));
        self.text.replace_range(start.min(end)..end, text);
        let most = units(&self.text);
        self.selected = selected.start.min(most)..selected.end.min(most);
        self.composing = composing
            .map(|range| range.start.min(most)..range.end.min(most))
            .filter(|range| !range.is_empty());
        self.taken = number;
    }

    /// The caret stands before the character of this number, or at the end.
    pub fn put_caret(&mut self, before: usize) {
        let at = units(&self.text.chars().take(before).collect::<String>());
        self.selected = at..at;
    }

    /// Nobody writes in it any more: the next field begins to count anew.
    pub fn leave(&mut self) {
        self.composing = None;
        self.taken = 0;
    }

    /// How many whole characters stand before this place.
    #[must_use]
    pub fn characters_before(&self, place: u32) -> usize {
        self.text[..self.byte(place)].chars().count()
    }

    /// Where this place is in the text's bytes: one inside a character is before it, one past the end is the end.
    fn byte(&self, place: u32) -> usize {
        let mut at = 0;
        for (byte, character) in self.text.char_indices() {
            at += character.len_utf16() as u32;
            if at > place {
                return byte;
            }
        }
        self.text.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_composed_put_right_and_left() {
        let mut line = Line::default();
        line.change(1, 0..0, "teh", 3..3, Some(0..3));
        assert_eq!((line.text(), line.composing()), ("teh", Some(0..3)));
        line.change(2, 0..3, "the ", 4..4, None);
        assert_eq!((line.text(), line.selected()), ("the ", 4..4));
        assert_eq!((line.composing(), line.taken()), (None, 2));
        line.leave();
        assert_eq!((line.text(), line.taken()), ("the ", 0));
    }

    #[test]
    fn places_count_as_the_keyboard_does_and_none_is_beyond_the_text() {
        let mut line = Line::default();
        line.change(1, 0..0, "a\u{1F986}é", 9..9, None);
        assert_eq!(line.selected(), 4..4);
        assert_eq!(line.characters_before(3), 2);
        assert_eq!(line.characters_before(2), 1);
        line.put_caret(2);
        assert_eq!(line.selected(), 3..3);
        line.change(2, 1..3, "", 1..1, None);
        assert_eq!(line.text(), "aé");
        line.change(3, 7..90, "!", 3..3, None);
        assert_eq!(line.text(), "aé!");
    }
}
