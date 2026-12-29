//! A line to write in.

use masonry::layout::{AsUnit, Dim};
use masonry::parley::FontWeight;
use masonry::properties::{Padding, SelectionColor};
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::text_input;

use crate::Theme;

/// One line of `text` to be changed. `typed` hears all of it after every change, and is to have it here again at the next
/// view, as it is or made what it may be; `done` hears it when Enter is pressed.
pub fn field<State: 'static, Action: 'static>(
    text: String,
    typed: impl Fn(&mut State, String) -> Action + Send + Sync + 'static,
    done: impl Fn(&mut State, String) -> Action + Send + Sync + 'static,
    t: &Theme,
) -> impl WidgetView<State, Action> {
    text_input(text, typed)
        .on_enter(done)
        .text_size(t.letters.size(17.0))
        .weight(FontWeight::MEDIUM)
        .text_color(t.ink)
        .caret_color(t.ink)
        .prop(SelectionColor {
            color: t.ink.with_alpha(0.2),
        })
        .background_color(t.chip)
        .border(t.line, 1.px())
        .corner_radius(16.px())
        .padding(Padding::from_vh(14.px(), 18.px()))
        .width(Dim::Stretch)
}
