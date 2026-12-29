//! How something is doing, in a word.

use masonry::core::ArcStr;
use masonry::layout::AsUnit;
use masonry::parley::FontWeight;
use masonry::peniko::Color;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::flex_row;

use crate::{Theme, panel, words};

/// How something is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    /// As it should.
    Well,
    /// Not as it should.
    Ill,
    /// Nothing, and that is as it should be.
    Nothing,
}

/// `word`, and a dot before it that says at a glance how it is: hollow for [`Doing::Nothing`].
pub fn status<State: 'static, Action: 'static>(
    word: ArcStr,
    doing: Doing,
    t: &Theme,
) -> impl WidgetView<State, Action> + use<State, Action> {
    let (ground, ink) = match doing {
        Doing::Well => (t.good, t.ink),
        Doing::Ill => (t.warn, t.warn),
        Doing::Nothing => (Color::TRANSPARENT, t.ink),
    };
    let dot = panel(flex_row(()))
        .size(10.px())
        .round(t.round.full)
        .ground(ground)
        .when(doing == Doing::Nothing, |dot| dot.edge(t.quiet));
    let word = words(word, 14.0, FontWeight::SEMI_BOLD, t).color(ink);
    flex_row((dot, word)).gap(t.space.s)
}
