//! What the box says: its last lines, the newest first, to read or to share.

use look::{Rolled, Theme, art, list, panel, words};
use masonry::layout::AsUnit;
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::FlexSpacer;

use crate::parts::{Pressed, page, round};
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
    let lines = (!lines.is_empty()).then(|| list(lines, t));
    let parts = (FlexSpacer::Fixed(14.px()), lines);
    page("What the box says", share(state, t), parts, free, rolled, t)
}

/// What gives them to another app, where the system can.
pub(crate) fn share<S: 'static>(
    state: &State,
    t: &Theme,
) -> Option<impl WidgetView<S, Pressed> + use<S>> {
    let share = Pressed::Wish(Wish::ShareLines);
    let share = || round(art::EXPORT, "Share what the box says", share, t.card, t);
    state.here.can().share.then(share)
}
