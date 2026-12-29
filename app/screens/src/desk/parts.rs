//! What the screens in a window are made of.

use look::{Panel, Press, Theme, Tint, art, icon, panel, press, words};
use masonry::core::ArcStr;
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::{FontWeight, LineHeight};
use masonry::peniko::Color;
use masonry::properties::types::{CrossAxisAlignment, MainAxisAlignment};
use masonry::properties::{ContentColor, Padding};
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexSequence, FlexSpacer, Label, Prop, flex_col, flex_row};
use xilem_masonry::{AnyWidgetView, WidgetView};

use crate::parts::Pressed;

/// Any part of a screen.
pub(crate) type Any<S> = Box<AnyWidgetView<S, Pressed>>;

/// Words in their colour.
pub(crate) type Words<S> = Prop<ContentColor, Label, S, Pressed>;

/// A title of this height.
pub(crate) fn titled<S: 'static>(text: impl Into<ArcStr>, size: f32, t: &Theme) -> Words<S> {
    words(text, size, FontWeight::SEMI_BOLD, t)
        .letter_spacing(-0.035 * size)
        .line_height(LineHeight::FontSizeRelative(1.1))
        .color(t.ink)
}

/// The top of a screen: its name, and at its end what can be done there.
pub(crate) fn head<S: 'static>(
    before: Option<Any<S>>,
    name: ArcStr,
    after: Option<Any<S>>,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    use xilem_masonry::view::FlexExt as _;
    let row = flex_row((before, titled(name, 40.0, t).flex(1.0), after)).gap(12.px());
    // As high with a button in it as without.
    panel(row)
        .pad(Padding::bottom(24.px()))
        .dims((Dim::Stretch, 70.px()))
}

/// What is under it is about this.
pub(crate) fn heading<S: 'static>(
    word: &'static str,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    panel(words(word, 14.0, FontWeight::MEDIUM, t).color(t.quiet)).pad(Padding {
        bottom: 8.px(),
        ..Padding::horizontal(4.px())
    })
}

/// What is said first, in middling letters.
pub(crate) fn plain<S: 'static>(text: impl Into<ArcStr>, t: &Theme) -> Words<S> {
    plain_in(text, t.ink, t)
}

/// The same in another colour.
pub(crate) fn plain_in<S: 'static>(text: impl Into<ArcStr>, ink: Color, t: &Theme) -> Words<S> {
    words(text, 15.0, FontWeight::MEDIUM, t).color(ink)
}

/// What matters less.
pub(crate) fn small<S: 'static>(text: impl Into<ArcStr>, t: &Theme) -> Words<S> {
    small_in(text, t.quiet, t)
}

/// The same in another colour.
pub(crate) fn small_in<S: 'static>(text: impl Into<ArcStr>, ink: Color, t: &Theme) -> Words<S> {
    words(text, 14.0, FontWeight::NORMAL, t).color(ink)
}

/// What is offered beside others.
pub(crate) fn soft(t: &Theme) -> Tint {
    Tint {
        ground: t.chip,
        ink: t.ink,
    }
}

/// What is offered first.
pub(crate) fn ink(t: &Theme) -> Tint {
    Tint {
        ground: t.ink,
        ink: t.ground,
    }
}

/// A button as wide as its word, `art` before it.
pub(crate) fn button<S: 'static>(
    art: Option<art::Art>,
    word: &'static str,
    tint: Tint,
    to: Pressed,
    t: &Theme,
) -> Press<
    impl WidgetView<S, Pressed> + use<S>,
    impl Fn(&mut S) -> Pressed + Send + Sync + 'static + use<S>,
    S,
    Pressed,
> {
    let art = art.map(|art| icon(art, tint.ink).size(20.px()));
    let word = words(word, 15.0, FontWeight::MEDIUM, t).color(tint.ink);
    let row = flex_row((art, word))
        .main_axis_alignment(MainAxisAlignment::Center)
        .gap(9.px());
    press(
        panel(row).dims((Dim::MaxContent, 20.px())),
        t.touch(tint.ink),
        move |_: &mut S| to.clone(),
    )
    .pad(Padding::from_vh(13.px(), 20.px()))
    .round(t.round.full)
    .ground(tint.ground)
    .moves(t.motion.quick)
}

/// The same, as wide as it is told.
pub(crate) fn wide_button<S: 'static>(
    art: Option<art::Art>,
    word: &'static str,
    tint: Tint,
    to: Pressed,
    t: &Theme,
) -> Press<
    impl WidgetView<S, Pressed> + use<S>,
    impl Fn(&mut S) -> Pressed + Send + Sync + 'static + use<S>,
    S,
    Pressed,
> {
    look::button(art, word, tint, move |_: &mut S| to.clone(), t)
        .pad(Padding::from_vh(13.px(), 12.px()))
        .round(t.round.full)
}

/// A drawing alone, to press.
pub(crate) fn round<S: 'static>(
    art: art::Art,
    spoken: &'static str,
    to: Pressed,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    press(
        icon(art, t.ink).size(22.px()),
        t.touch(t.ink),
        move |_: &mut S| to.clone(),
    )
    .label(spoken)
    .pad(Padding::all(12.px()))
    .round(t.round.full)
    .ground(t.chip)
    .moves(t.motion.quick)
}

/// A drawing at the head of a row, on `ground`.
pub(crate) fn tile<S: 'static>(art: art::Art, tint: Tint) -> impl WidgetView<S, Pressed> + use<S> {
    panel(icon(art, tint.ink).size(22.px()))
        .pad(Padding::all(9.px()))
        .round(13.px())
        .ground(tint.ground)
}

/// The room about what is in a row.
pub(crate) const ROW: Padding = Padding {
    top: Length::const_px(13.0),
    bottom: Length::const_px(13.0),
    left: Length::const_px(20.0),
    right: Length::const_px(20.0),
};

/// A row that is not pressed.
pub(crate) fn row<S: 'static, P: FlexSequence<S, Pressed> + 'static>(
    parts: P,
) -> Panel<impl WidgetView<S, Pressed> + use<S, P>, S, Pressed> {
    panel(flex_row(parts).gap(14.px())).pad(ROW)
}

/// How a row is that is pressed.
#[derive(Clone, Copy)]
pub(crate) enum Pressing {
    /// It leads somewhere, or does something.
    Plain,
    /// It is a switch, and so.
    Switch(bool),
    /// It is one of several, and chosen or not.
    Of(bool),
}

/// So far from the edge of its card is the ground of a row that is pressed: its corners are round in themselves, and are
/// nowhere beside the card's.
const INSET: f64 = 6.0;

/// One that is.
pub(crate) fn pressed_row<S: 'static, P: FlexSequence<S, Pressed> + 'static>(
    parts: P,
    to: Pressed,
    how: Pressing,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S, P> {
    let row = press(
        flex_row(parts).gap(14.px()),
        t.touch(t.ink),
        move |_: &mut S| to.clone(),
    )
    .pad(Padding::from_vh(
        Length::px(ROW.top.get() - INSET),
        Length::px(ROW.left.get() - INSET),
    ))
    .round(Length::px(t.round.card.get() - INSET))
    .moves(t.motion.quick);
    let row = match how {
        Pressing::Plain => row,
        Pressing::Switch(on) => row.on(on),
        Pressing::Of(on) => row.on(on).when(on, |row| row.ground(t.chip)),
    };
    panel(row).pad(Padding::all(Length::px(INSET)))
}

/// Parts of a screen under each other, `gap` apart.
pub(crate) fn column<S: 'static>(
    parts: Vec<Any<S>>,
    gap: f64,
) -> impl WidgetView<S, Pressed> + use<S> {
    flex_col(parts)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(Length::px(gap))
        .height(Dim::MaxContent)
}

/// `cards` in rows of so many.
pub(crate) fn grid<S: 'static>(
    cards: Vec<Any<S>>,
    beside: usize,
    gap: f64,
) -> impl WidgetView<S, Pressed> + use<S> {
    let mut rows = Vec::new();
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let mut row: Vec<_> = cards.by_ref().take(beside).collect();
        row.shrink_to_fit();
        rows.push(flex_row((row, FlexSpacer::Flex(1.0))).gap(Length::px(gap)));
    }
    flex_col(rows)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(Length::px(gap))
}

/// Room between two parts of a column.
pub(crate) fn between<S: 'static>(high: f64) -> Any<S> {
    panel(flex_row(()))
        .dims((Length::ZERO, Length::px(high)))
        .boxed()
}
