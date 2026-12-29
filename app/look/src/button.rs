//! A button with its word on it ([`button`]).

use masonry::layout::AsUnit;
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::MainAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::flex_row;

use crate::art::Art;
use crate::{Press, Theme, Tint, icon, press, words};

/// `word` in the middle of a button on `tint`, `art` before it if there is one. As wide as it is
/// told: two beside each other are each a [`flex`](xilem_masonry::view::FlexExt::flex) of a row.
pub fn button<State: 'static, Action: 'static, F>(
    art: Option<Art>,
    word: &str,
    tint: Tint,
    on_press: F,
    t: &Theme,
) -> Press<impl WidgetView<State, Action> + use<State, Action, F>, F, State, Action>
where
    F: Fn(&mut State) -> Action + Send + Sync + 'static,
{
    let art = art.map(|art| icon(art, tint.ink).size(20.px()));
    let word = words(word, 16.0, FontWeight::SEMI_BOLD, t).color(tint.ink);
    press(
        flex_row((art, word))
            .main_axis_alignment(MainAxisAlignment::Center)
            .gap(t.space.s),
        t.touch(tint.ink),
        on_press,
    )
    .pad(Padding::from_vh(18.px(), 12.px()))
    .round(t.round.bar)
    .ground(tint.ground)
    .moves(t.motion.quick)
}
