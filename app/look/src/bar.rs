//! The bar under an app's screens: its places, and which one is at ([`bar`]).

use masonry::layout::{AsUnit, Dim};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, flex_col, flex_row};

use crate::art::Art;
use crate::{Theme, icon, panel, press, words};

/// The way to each of `places`, a drawing with its word under it; one is at `here`, counted from none.
/// `on_choose` hears which was pressed, that one too. `free` is what the bar keeps clear of: the window's
/// edges beside and under it.
pub fn bar<State: 'static, Action: 'static, F>(
    places: &[(Art, &'static str)],
    here: usize,
    on_choose: F,
    free: Padding,
    t: &Theme,
) -> impl WidgetView<State, Action> + use<State, Action, F>
where
    F: Fn(&mut State, usize) -> Action + Clone + Send + Sync + 'static,
{
    let places = places.iter().enumerate().map(|(i, (art, name))| {
        let choose = on_choose.clone();
        place(
            *art,
            name,
            i == here,
            move |state: &mut State| choose(state, i),
            t,
        )
        .flex(1.0)
    });
    let ways = panel(flex_row(places.collect::<Vec<_>>()).gap(0.px())).pad(Padding {
        top: 14.px(),
        ..free
    });
    let line = panel(flex_row(()))
        .ground(t.chip)
        .dims((Dim::Stretch, 1.px()));
    flex_col((line, ways))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(0.px())
        .height(Dim::MaxContent)
}

/// The way to one place: a drawing with its word under it, dark where one is.
pub fn place<State: 'static, Action: 'static, F>(
    art: Art,
    name: &'static str,
    here: bool,
    on_press: F,
    t: &Theme,
) -> impl WidgetView<State, Action> + use<State, Action, F>
where
    F: Fn(&mut State) -> Action + Send + Sync + 'static,
{
    let ink = if here { t.ink } else { t.quiet };
    let mark = icon(art, if here { t.ground } else { ink }).size(22.px());
    let (wide, high) = (60.px(), 32.px());
    let mark = panel(mark).pad(Padding::from_vh(5.px(), 19.px()));
    let name = words(name, 13.0, FontWeight::SEMI_BOLD, t).color(ink);
    // Pressed, its ground goes towards what is written on it, which on the pill is the mark.
    let touch = t.touch(if here { t.ground } else { t.ink });
    press(flex_col((mark, name)).gap(4.px()), touch, on_press)
        .on(here)
        .face(wide, high)
        .round(t.round.full)
        .when(here, |p| p.ground(t.ink))
        .moves(t.motion.quick)
}
