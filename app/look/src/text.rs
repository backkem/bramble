//! Words.

use masonry::core::ArcStr;
use masonry::layout::Length;
use masonry::parley::{FontWeight, LineHeight};
use masonry::peniko::Color;
use masonry::properties::types::MainAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{Label, flex_col, label};

use crate::{Letters, Theme};

/// `text`, `size` high where the letters are as the system has them ([`Theme::letters`]), with the
/// room above and below each line that all text here has. Text wraps where its room ends; nothing
/// is cut short.
pub fn words(text: impl Into<ArcStr>, size: f32, weight: FontWeight, t: &Theme) -> Label {
    label(text)
        .text_size(t.letters.size(size))
        .weight(weight)
        .line_height(LineHeight::FontSizeRelative(1.3))
}

/// The name of a screen, at its top.
pub fn title(text: impl Into<ArcStr>, t: &Theme) -> Label {
    words(text, 42.0, FontWeight::BLACK, t)
        .letter_spacing(-1.5)
        .line_height(LineHeight::FontSizeRelative(1.0))
}

/// The first letter of `name` in the middle of a square of `side`, as large as a mark is there,
/// however the system has its letters.
pub fn letter<State: 'static, Action: 'static>(
    name: &str,
    side: Length,
    ink: Color,
    t: &Theme,
) -> impl WidgetView<State, Action> + use<State, Action> {
    let first = name.chars().find(|c| c.is_alphanumeric());
    let first: String = first.into_iter().flat_map(char::to_uppercase).collect();
    let high = side.get() as f32 * 0.5;
    let first = words(first, high, FontWeight::BLACK, &t.letters(Letters::DRAWN))
        .line_height(LineHeight::FontSizeRelative(1.0))
        .color(ink);
    flex_col(first)
        .main_axis_alignment(MainAxisAlignment::Center)
        .dims(side)
}
