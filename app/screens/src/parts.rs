//! What the screens are made of beside `look`.

use std::sync::Arc;

use look::art::{Art, Shape};
use look::{Theme, Tint, art, button, icon, panel, press, tile, two, words};
use masonry::core::ArcStr;
use masonry::layout::{AsUnit, Dim};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::flex_col;

use crate::nav::Tab;
use crate::state::{Here, Runs, State, Wish};

/// What is pressed on a screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pressed {
    /// It asks for this.
    Wish(Wish),
    /// To the settings of a phone that is in no mesh.
    Settings,
    /// To a place in the bar.
    Tab(Tab),
    /// To what there is behind the app of this name.
    App(Arc<str>),
    /// To what there is behind the box of this id.
    Box(Arc<str>),
    /// To what the box says.
    Says,
    /// Back from where it went.
    Back,
    /// Out of the mesh: to be asked whether to leave it.
    Leave,
    /// It is to be left: to be asked whether to delete what this phone holds.
    Delete,
    /// That is to be deleted, and the mesh is to be left.
    Gone,
    /// It is not to be left.
    Stay,
    /// To the way to add an app.
    Add,
    /// The app of this id away: to be asked whether to.
    Remove(Arc<str>),
    /// The app of this name out of the mesh: to be asked whether to.
    RemoveApp(Arc<str>),
    /// To what there is behind the workbench.
    Bench,
    /// The development environment of this name away: to be asked whether to.
    RemoveDevenv(Arc<str>),
    /// To the question whether what was worked on goes too, where its workbench is gone.
    Work,
    /// To the way to let another device in.
    Device,
    /// To where a computer is given another name.
    Rename,
    /// This is written there so far.
    Typed(String),
}

/// One thing twice.
pub(crate) const COPY: Art = Art::lines(&[
    Shape::Path("M9 7.6a2 2 0 0 1 2-2h6.4a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-6.4a2 2 0 0 1-2-2z"),
    Shape::Path("M5.6 9.4v9a2.2 2.2 0 0 0 2.2 2.2h7.4"),
]);

/// A key.
pub(crate) const KEY: Art = Art::lines(&[
    Shape::Path("M12.4 11.6a4.4 4.4 0 1 0-1.9 1.9l1.7 1.7h2v2h2v2h3.2v-3.2z"),
    Shape::Path("M7.6 9.2h.01"),
]);

/// A pen.
pub(crate) const PEN: Art = Art::lines(&[
    Shape::Path("M4.5 19.5l1-4.2L16.2 4.6a1.9 1.9 0 0 1 2.7 0l.5.5a1.9 1.9 0 0 1 0 2.7L8.7 18.5z"),
    Shape::Path("M14.2 6.6l3.2 3.2"),
]);

/// A number: what an id is.
pub(crate) const NUMBER: Art = Art::lines(&[Shape::Path(
    "M9.6 4.5l-1.9 15M16.3 4.5l-1.9 15M4.8 9.2h15M4.2 14.8h15",
)]);

/// What is held: two disks, one upon the other.
pub(crate) const HOLDS: Art = Art::lines(&[
    Shape::Box(3.5, 4.0, 17.0, 7.0, 2.4),
    Shape::Box(3.5, 13.0, 17.0, 7.0, 2.4),
    Shape::Path("M7.4 7.5v0M7.4 16.5v0M11.4 7.5h5.2M11.4 16.5h5.2"),
]);

/// A code in what one aims with.
pub(crate) const SCAN: Art = Art::lines(&[
    Shape::Path("M3.5 8.5v-2.5a2.5 2.5 0 0 1 2.5-2.5h2.5M15.5 3.5h2.5a2.5 2.5 0 0 1 2.5 2.5v2.5"),
    Shape::Path(
        "M20.5 15.5v2.5a2.5 2.5 0 0 1-2.5 2.5h-2.5M8.5 20.5h-2.5a2.5 2.5 0 0 1-2.5-2.5v-2.5",
    ),
    Shape::Box(8.2, 8.2, 7.6, 7.6, 1.4),
]);

/// Words of the box's as a person reads them: without the marks it sets about a command.
pub(crate) fn plain(text: &str) -> ArcStr {
    text.replace('`', "").into()
}

/// What matters less, in small letters.
pub(crate) fn small<S: 'static>(text: ArcStr, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    words(text, 14.0, FontWeight::NORMAL, t).color(t.quiet)
}

/// A drawing at the head of a row, on the ground of what can be pressed.
pub(crate) fn chip<S: 'static>(art: Art, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let lies = Tint {
        ground: t.chip,
        ink: t.ink,
    };
    tile(art, lies, 9.px(), t)
}

/// A drawing to press on a round `ground`, `spoken` for who does not see it.
pub(crate) fn round<S: 'static>(
    art: Art,
    spoken: &'static str,
    pressed: Pressed,
    ground: masonry::peniko::Color,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    press(icon(art, t.ink), t.touch(t.ink), move |_: &mut S| {
        pressed.clone()
    })
    .label(spoken)
    .pad(Padding::all(13.px()))
    .round(t.round.full)
    .ground(ground)
    .moves(t.motion.quick)
}

/// Words said to the owner, on a card of their own.
pub(crate) fn said<S: 'static>(
    text: ArcStr,
    tint: Tint,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    panel(words(text, 15.0, FontWeight::SEMI_BOLD, t).color(tint.ink))
        .pad(Padding::all(16.px()))
        .round(t.round.chip)
        .ground(tint.ground)
        .dims((Dim::Stretch, Dim::MaxContent))
}

/// That the box does not run, with why if it was not to stop, and what starts it.
pub(crate) fn stopped<S: 'static>(
    state: &State,
    t: &Theme,
) -> Option<impl WidgetView<S, Pressed> + use<S>> {
    let Runs::Stopped(why) = &state.runs else {
        return None;
    };
    let says = state.here.says(
        "This phone's box is stopped",
        "This computer's box is stopped",
    );
    let says = words(says, 17.0, FontWeight::BOLD, t).color(t.ink);
    let why = why.as_ref().map(|why| {
        let why = words(plain(why), 15.0, FontWeight::SEMI_BOLD, t);
        why.color(t.warn)
    });
    let column = flex_col((two(says, why), start(state.here, t)))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(14.px());
    let card = panel(column).pad(Padding::all(16.px()));
    Some(card.round(t.round.card).ground(t.card))
}

/// What starts the box.
pub(crate) fn start<S: 'static>(here: Here, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let lies = Tint {
        ground: t.chip,
        ink: t.ink,
    };
    button(
        None,
        "Start",
        lies,
        |_: &mut S| Pressed::Wish(Wish::Start),
        t,
    )
    .label(here.says("Start this phone's box", "Start this computer's box"))
}

/// The way back, at the top of a page.
pub(crate) fn back<S: 'static>(t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    round(art::BACK, "Back", Pressed::Back, t.card, t)
}

/// Four apps beside each other.
pub(crate) const APPS: Art = Art::lines(&[
    Shape::Box(3.8, 3.8, 6.8, 6.8, 2.0),
    Shape::Box(13.4, 3.8, 6.8, 6.8, 2.0),
    Shape::Box(3.8, 13.4, 6.8, 6.8, 2.0),
    Shape::Box(13.4, 13.4, 6.8, 6.8, 2.0),
]);

/// One more.
pub(crate) const PLUS: Art = Art::lines(&[Shape::Path("M12 5v14M5 12h14")]);

/// A computer's screen.
pub(crate) const SCREEN: Art = Art::lines(&[
    Shape::Box(3.0, 4.0, 18.0, 12.5, 2.5),
    Shape::Path("M9 20.5h6M12 16.5v4"),
]);

/// What a computer is switched on with.
pub(crate) const POWER: Art = Art::lines(&[Shape::Path("M12 3.5v8M7 6.3a8 8 0 1 0 10 0")]);

/// Out of one window, into another.
pub(crate) const POP: Art = Art::lines(&[Shape::Path(
    "M10 5H7a3 3 0 0 0-3 3v9a3 3 0 0 0 3 3h9a3 3 0 0 0 3-3v-3M14 4h6v6M20 4l-8 8",
)]);

/// The corners of a screen.
pub(crate) const CORNERS: Art =
    Art::lines(&[Shape::Path("M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5")]);
