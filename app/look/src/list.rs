//! What stands in rows: a card of them ([`list`]), a row to press ([`row`]), two lines in it
//! ([`two`]), what is at its head and its end ([`tile`], [`knob`]), and one of several to choose
//! ([`tabs`]).

use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::FontWeight;
use masonry::peniko::Color;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSequence, FlexSpacer, flex_col, flex_row};

use crate::art::Art;
use crate::{Panel, Press, Theme, Tint, icon, panel, press, words};

/// `rows` under each other on a card, a line between two.
pub fn list<State: 'static, Action: 'static, V: WidgetView<State, Action>>(
    rows: Vec<V>,
    t: &Theme,
) -> Panel<impl WidgetView<State, Action> + use<State, Action, V>, State, Action> {
    let line = t.line;
    let rows: Vec<_> = rows
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let line = (i > 0).then(|| {
                panel(flex_row(()))
                    .ground(line)
                    .dims((Dim::Stretch, 1.px()))
            });
            (line, row)
        })
        .collect();
    let column = flex_col(rows)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(0.px());
    panel(column).round(t.round.card).ground(t.card)
}

/// A row to press, `parts` from side to side of it. One of them takes the room the others leave
/// ([`FlexExt::flex`]); the row is as high as the highest. `ink` is what is written on it.
pub fn row<State: 'static, Action: 'static, Parts, F>(
    parts: Parts,
    ink: Color,
    on_press: F,
    t: &Theme,
) -> Press<impl WidgetView<State, Action> + use<State, Action, Parts, F>, F, State, Action>
where
    Parts: FlexSequence<State, Action> + 'static,
    F: Fn(&mut State) -> Action + Send + Sync + 'static,
{
    press(flex_row(parts).gap(t.space.m), t.touch(ink), on_press)
        .pad(Padding::from_vh(10.px(), 18.px()))
        .round(t.round.card)
        .moves(t.motion.quick)
}

/// A title and what is under it, as high as they are: put into a row they lie in its middle. (A
/// column of Masonry's takes all the height it is offered, and lays its parts at the top.)
pub fn two<State: 'static, Action: 'static>(
    title: impl WidgetView<State, Action>,
    under: Option<impl WidgetView<State, Action>>,
) -> impl WidgetView<State, Action> {
    flex_col((title, under))
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .gap(2.px())
        .height(Dim::MaxContent)
}

/// One of `names` to choose, `chosen` counted from none. `on_choose` hears which was pressed.
pub fn tabs<State: 'static, Action: 'static, F>(
    names: &[&'static str],
    chosen: usize,
    on_choose: F,
    t: &Theme,
) -> Panel<impl WidgetView<State, Action> + use<State, Action, F>, State, Action>
where
    F: Fn(&mut State, usize) -> Action + Clone + Send + Sync + 'static,
{
    let tabs: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let (on, choose) = (i == chosen, on_choose.clone());
            let ink = if on { t.pick.ink } else { t.quiet };
            let name = words(*name, 15.0, FontWeight::SEMI_BOLD, t).color(ink);
            press(name, t.touch(t.ink), move |state: &mut State| {
                choose(state, i)
            })
            .on(on)
            .pad(Padding::vertical(12.px()))
            .round(t.round.chip)
            .when(on, |p| p.ground(t.pick.ground))
            .moves(t.motion.quick)
            .flex(1.0)
        })
        .collect();
    panel(flex_row(tabs).gap(4.px()))
        .pad(Padding::all(4.px()))
        .round(t.round.bar)
        .ground(t.chip)
}

/// What the rows under it are about.
pub fn heading<State: 'static, Action: 'static>(
    word: &'static str,
    t: &Theme,
) -> impl WidgetView<State, Action> + use<State, Action> {
    panel(words(word, 14.0, FontWeight::SEMI_BOLD, t).color(t.quiet)).pad(Padding {
        top: 20.px(),
        bottom: 8.px(),
        ..Padding::horizontal(4.px())
    })
}

/// A drawing at the head of a row, with `room` about it.
pub fn tile<State: 'static, Action: 'static>(
    art: Art,
    lies: Tint,
    room: Length,
    t: &Theme,
) -> Panel<impl WidgetView<State, Action> + use<State, Action>, State, Action> {
    panel(icon(art, lies.ink).size(22.px()))
        .pad(Padding::all(room))
        .round(t.round.chip)
        .ground(lies.ground)
}

/// A switch, on or off. The row it is in is what is pressed.
pub fn knob<State: 'static, Action: 'static>(
    on: bool,
    t: &Theme,
) -> impl WidgetView<State, Action> + use<State, Action> {
    let knob = panel(flex_row(()))
        .size(24.px())
        .round(t.round.full)
        .ground(t.card);
    let side = on.then_some(FlexSpacer::Fixed(22.px()));
    panel(flex_row((side, knob)).gap(0.px()))
        .pad(Padding::all(3.px()))
        .round(t.round.full)
        .ground(if on { t.good } else { t.quiet })
        .moves(t.motion.fade)
        .dims((52.px(), 30.px()))
}
