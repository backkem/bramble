//! An app of the device's own in a frame, the places beside it, or on the whole screen. What it draws is its own.

use look::{Doing, Theme, Tint, art, panel, status, words};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::FontWeight;
use masonry::peniko::Color;
use masonry::properties::Padding;
use masonry::properties::types::{CrossAxisAlignment, MainAxisAlignment};
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use super::parts::{button, round, small};
use super::rail;
use crate::layout::{APP_BAR, Kind, Room};
use crate::nav::Tab;
use crate::own::{elsewhere, is_apart, leaves};
use crate::parts::{CORNERS, POP, Pressed, soft};
use crate::state::{Own, Place, Wish};

/// What an app draws on, before it does.
const DARK: Color = Color::from_rgb8(0x0E, 0x15, 0x11);

/// How to leave the whole screen, seen for a moment in the middle at the top, over what the app draws.
pub(crate) fn whole<S: 'static>(own: &Own, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let (says, wide) = says_over(own);
    let says = words(says, 14.0, FontWeight::MEDIUM, t).color(Color::WHITE);
    let says = panel(
        flex_row(says)
            .main_axis_alignment(MainAxisAlignment::Center)
            .cross_axis_alignment(CrossAxisAlignment::Center),
    )
    .ground(Color::BLACK)
    .dims((Length::px(wide), Length::px(HIGH)));
    let column = flex_col((says, FlexSpacer::Flex(1.0)))
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .gap(0.px());
    panel(column)
        .pad(Padding::top(Length::px(SAYS_FROM)))
        .ground(DARK)
        .dims(Dim::Stretch)
}

/// The window about `own`, which `says` this of itself.
pub(crate) fn framed<S: 'static>(
    own: &Own,
    says: &str,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let name = words(own.name.clone(), 20.0, FontWeight::MEDIUM, t)
        .letter_spacing(-0.2)
        .color(t.ink);
    let says = match own.hears {
        true => Some(Either::A(status(
            format!("{} hears you", own.name).into(),
            Doing::Ill,
            t,
        ))),
        false => (!says.is_empty()).then(|| Either::B(small(says.to_owned(), t))),
    };
    let does = |art, word, wish| button(art, word, soft(t), Pressed::Wish(wish), t);
    let deaf = (own.hears).then(|| does(None, "Stop listening", Wish::DeafOwn));
    let places = (!is_apart(own)).then(|| {
        let to = |art, word, place| does(Some(art), word, Wish::PlaceOwn(place));
        let apart = to(POP, "Own window", Place::Apart);
        (apart, to(CORNERS, "Whole screen", Place::Whole))
    });
    let bar = flex_row((
        round(art::BACK, "Back to Apps", leaves(own), t),
        name,
        says.map(|says| panel(says).flex(1.0)),
        FlexSpacer::Flex(0.01),
        deaf,
        places,
    ))
    .gap(12.px());
    let bar = panel(bar)
        .pad(Padding::from_vh(12.px(), 16.px()))
        .dims((Dim::Stretch, Length::px(APP_BAR)));
    let lies = Tint::new(Color::WHITE, DARK);
    let spot = room.spot();
    let stage = panel(elsewhere(own, lies, t))
        .round(Length::px(own.round()))
        .ground(DARK)
        .dims((Length::px(spot.width), Length::px(spot.height)));
    let main = flex_col((bar, stage))
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .gap(0.px());
    let left = if room.kind() == Kind::Wide { 16.0 } else { 0.0 };
    let main = panel(main).pad(Padding::left(Length::px(left)));
    let both = flex_row((rail(Tab::Apps, room, t), main.flex(1.0)))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(0.px());
    panel(both)
        .pad(room.edges(0.0))
        .ground(t.ground)
        .dims(Dim::Stretch)
}

/// What is said over an app on the whole screen, and how wide that is: how to leave, or for as long as it hears whoever is there, that.
pub(crate) fn says_over(own: &Own) -> (String, f64) {
    match own.hears {
        true => (format!("{} hears you", own.name), 240.0),
        false => ("Hold Esc to leave".to_owned(), 170.0),
    }
}

/// How high that is, and how far from the top.
pub(crate) const HIGH: f64 = 40.0;
pub(crate) const SAYS_FROM: f64 = 20.0;
