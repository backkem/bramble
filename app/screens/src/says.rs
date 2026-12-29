//! What the box says: its last lines, the newest first, to read or to share.

use look::{Rolled, Theme, art, list, panel, scroll, title, words};
use masonry::layout::AsUnit;
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use crate::parts::{Pressed, back, round};
use crate::state::{State, Wish};

/// The page, its content `free` of what lies about it.
pub(crate) fn says<S: 'static>(
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let lines: Vec<_> = state
        .lines
        .iter()
        .rev()
        .map(|line| {
            let (weight, ink) = match line.told {
                true => (FontWeight::SEMI_BOLD, t.ink),
                false => (FontWeight::NORMAL, t.quiet),
            };
            panel(words(line.text.clone(), 14.0, weight, t).color(ink))
                .pad(Padding::from_vh(10.px(), 18.px()))
        })
        .collect();
    let share = Pressed::Wish(Wish::ShareLines);
    let head = flex_row((
        back(t),
        title("What the box says", t).color(t.ink).flex(1.0),
        round(art::EXPORT, "Share what the box says", share, t.card, t),
    ))
    .gap(t.space.m);
    let column = flex_col((
        panel(head).pad(Padding::vertical(4.px())),
        FlexSpacer::Fixed(14.px()),
        (!lines.is_empty()).then(|| list(lines, t)),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .gap(0.px());
    scroll(panel(column).pad(free)).from(rolled)
}
