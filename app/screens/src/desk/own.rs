//! An app of this computer's own that is on the screen: the bar over it, and what is in its place while it has a
//! window of its own. The rest it draws itself.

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

use super::parts::{button, plain_in, round, small, soft};
use super::rail;
use crate::layout::{APP_BAR, Kind, Room};
use crate::nav::Tab;
use crate::parts::{CORNERS, POP, Pressed};
use crate::state::{Own, Place, Wish};

/// What an app draws on, before it does.
const DARK: Color = Color::from_rgb8(0x0E, 0x15, 0x11);

/// The window about `own`, which `says` this of itself.
pub(crate) fn own<S: 'static>(
    own: &Own,
    says: &str,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    if own.place == Place::Whole {
        // Seen for a moment in the middle at the top, over what the app draws.
        let light = Tint {
            ground: Color::BLACK,
            ink: Color::WHITE,
        };
        let (says, wide) = says_over(own);
        let says = words(says, 14.0, FontWeight::MEDIUM, t).color(light.ink);
        let says = panel(
            flex_row(says)
                .main_axis_alignment(MainAxisAlignment::Center)
                .cross_axis_alignment(CrossAxisAlignment::Center),
        )
        .ground(light.ground)
        .dims((Length::px(wide), Length::px(HIGH)));
        let column = flex_col((says, FlexSpacer::Flex(1.0)))
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .gap(0.px());
        return panel(column)
            .pad(Padding::top(Length::px(SAYS_FROM)))
            .ground(DARK)
            .dims(Dim::Stretch)
            .boxed();
    }
    let slim = room.kind() == Kind::Slim;
    let apart = own.place == Place::Apart;
    let to = |place| Pressed::Wish(Wish::PlaceOwn(place));
    let name = words(own.name.clone(), 20.0, FontWeight::MEDIUM, t)
        .letter_spacing(-0.2)
        .color(t.ink);
    let leave = match apart {
        true => Pressed::Stay,
        false => Pressed::Wish(Wish::LeaveOwn),
    };
    let says = match own.hears {
        true => Some(Either::A(status(
            format!("{} hears you", own.name).into(),
            Doing::Ill,
            t,
        ))),
        false => (!says.is_empty()).then(|| Either::B(small(says.to_owned(), t))),
    };
    let deaf = own.hears.then(|| {
        button(
            None,
            "Stop listening",
            soft(t),
            Pressed::Wish(Wish::DeafOwn),
            t,
        )
    });
    let pop =
        (!slim && !apart).then(|| button(Some(POP), "Own window", soft(t), to(Place::Apart), t));
    let whole = (!apart).then(|| match slim {
        // The window is as narrow as a phone: the drawing alone.
        true => Either::A(round(CORNERS, "Whole screen", to(Place::Whole), t)),
        false => Either::B(button(
            Some(CORNERS),
            "Whole screen",
            soft(t),
            to(Place::Whole),
            t,
        )),
    });
    let bar = flex_row((
        round(art::BACK, "Back to Apps", leave, t),
        name,
        says.map(|says| panel(says).flex(1.0)),
        FlexSpacer::Flex(0.01),
        deaf,
        pop,
        whole,
    ))
    .gap(12.px());
    let bar = panel(bar)
        .pad(Padding::from_vh(12.px(), 16.px()))
        .dims((Dim::Stretch, Length::px(APP_BAR)));
    let stage = apart.then(|| {
        let says = plain_in(
            format!("{} has a window of its own", own.name),
            Color::WHITE,
            t,
        );
        let back = Tint {
            ground: Color::WHITE,
            ink: DARK,
        };
        let back = button(None, "Bring it back", back, to(Place::Inside), t);
        (says, back)
    });
    let stage = flex_col(stage)
        .main_axis_alignment(MainAxisAlignment::Center)
        .gap(16.px());
    let spot = room.spot();
    let stage = panel(stage)
        .round(if slim {
            0.px()
        } else {
            Length::px(own.round())
        })
        .ground(DARK)
        .dims((Length::px(spot.width), Length::px(spot.height)));
    let main = flex_col((bar, stage))
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .gap(0.px());
    let side = (!slim).then(|| rail(Tab::Apps, t));
    let left = if room.kind() == Kind::Wide { 16.0 } else { 0.0 };
    let main = panel(main).pad(Padding::left(Length::px(left)));
    panel(
        flex_row((side, main.flex(1.0)))
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .gap(0.px()),
    )
    .ground(t.ground)
    .dims(Dim::Stretch)
    .boxed()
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
