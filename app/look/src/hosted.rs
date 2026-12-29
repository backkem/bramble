//! What an app's host has to know of this look: [`Drawn`], for `oxidroid_xilem::App::Look`.

use std::time::Duration;

use masonry::core::{DefaultProperties, ErasedAction, Widget, WidgetMut, WidgetRef};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::FontWeight;
use masonry::properties::types::CrossAxisAlignment;
use masonry::properties::{LineBreaking, Padding};
use masonry::theme::default_property_set;
use masonry::widgets;
use motion::Track;
use oxidroid_xilem::{Device, Look, Scroll};
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, flex_col, flex_row};

use crate::scroll::Scrolled;
use crate::{Pressed, Theme, Tint, panel, press, words};

/// This look, for the host of an app.
#[derive(Clone, Copy, Debug)]
pub struct Drawn;

impl Look for Drawn {
    type Theme = Theme;
    type Scroll = Scrolls;

    fn theme(device: &Device) -> Theme {
        let theme = if device.dark {
            Theme::DARK
        } else {
            Theme::LIGHT
        };
        theme.letters(device.letters)
    }

    fn light(theme: &Theme) -> bool {
        // Black and white are read alike on this luminance (WCAG 2.2, "contrast ratio").
        theme.ground.split().0.relative_luminance() > 0.179
    }

    /// Masonry's own, and text that wraps, which Masonry's does not unless told.
    fn defaults() -> DefaultProperties {
        let mut all = default_property_set();
        all.insert::<widgets::Label, _>(LineBreaking::WordWrap);
        all
    }

    fn pressed(action: &ErasedAction) -> bool {
        action.is::<Pressed>()
    }

    fn ended<S: 'static>(
        line: &str,
        top: f64,
        t: &Theme,
        share: fn(&mut S),
        close: fn(&mut S),
    ) -> impl WidgetView<S> + use<S> {
        let turned = Tint {
            ground: t.ask.ink,
            ink: t.ask.ground,
        };
        let ways = flex_row((
            way("Share", turned, t, share).flex(1.0),
            way("Close", t.ask, t, close).flex(1.0),
        ))
        .gap(t.space.s);
        let said = words(line, 15.0, FontWeight::SEMI_BOLD, t).color(t.ask.ink);
        let card = panel(
            flex_col((said, ways))
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .gap(t.space.m),
        )
        .pad(Padding::all(16.px()))
        .round(t.round.chip)
        .ground(t.ask.ground)
        .dims((Dim::Stretch, Dim::MaxContent));
        panel(card).pad(Padding {
            top: Length::px(top + 8.0),
            ..Padding::horizontal(12.px())
        })
    }
}

/// One of the card's two ways.
fn way<S: 'static>(
    word: &'static str,
    tint: Tint,
    t: &Theme,
    then: fn(&mut S),
) -> impl WidgetView<S> + use<S> {
    press(
        words(word, 15.0, FontWeight::BOLD, t).color(tint.ink),
        t.touch(tint.ink),
        then,
    )
    .pad(Padding::from_vh(10.px(), 16.px()))
    .round(t.round.full)
    .ground(tint.ground)
    .moves(t.motion.quick)
}

/// How a [`scroll`](crate::scroll()) is held, and let go: it goes on as a phone's own lists do.
#[derive(Clone, Copy, Debug)]
pub struct Scrolls;

impl Scroll for Scrolls {
    /// Only what has more in it than its room.
    fn scrolls(widget: &WidgetRef<'_, dyn Widget>) -> bool {
        widget
            .downcast::<Scrolled>()
            .is_some_and(|scroll| scroll.beyond() > 0.0)
    }

    fn hold(mut scroll: WidgetMut<'_, dyn Widget>) -> bool {
        scroll
            .try_downcast::<Scrolled>()
            .is_some_and(|mut scroll| Scrolled::hold(&mut scroll))
    }

    fn let_go(
        mut scroll: WidgetMut<'_, dyn Widget>,
        went: &[(Duration, f64)],
        now: Duration,
    ) -> f64 {
        let mut track = Track::new();
        went.iter().for_each(|(at, y)| track.add(*at, *y));
        let speed = track.speed(now);
        if let Some(mut scroll) = scroll.try_downcast::<Scrolled>() {
            // Down, its beginning comes nearer.
            Scrolled::fling(&mut scroll, -speed);
        }
        speed
    }
}
