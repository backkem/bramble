//! The way into a mesh, the mark beside it.

use look::{Rolled, Theme, Tint, art, panel, scroll, words};
use masonry::layout::{AsUnit, Dim, Length, UnitPoint};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::{CrossAxisAlignment, MainAxisAlignment};
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{ZStackExt, flex_col, flex_row, zstack};

use super::parts::{between, column, plain_in, round, titled, wide_button};
use crate::join::{ALLOW, NEARBY, told, way_in, ways_in};
use crate::layout::{JOIN, Room};
use crate::parts::{Any, Pressed, calm, full, plain, said, soft, stopped};
use crate::sprig::mark;
use crate::state::{Runs, Standing, State, Step, Wish};

/// The screen.
pub(crate) fn join<S: 'static>(
    state: &State,
    room: Room,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let parts = match &state.mesh {
        Standing::Unknown => Vec::new(),
        Standing::Joining(step) => way(step.seen(state.here), t),
        mesh => at_rest(state, mesh, t),
    };
    let words = panel(column(parts, 12.0)).dims((Length::px(JOIN), Dim::MaxContent));
    // What does not fit is scrolled to; what fits is in the middle.
    let words = flex_col(panel(words).pad(Padding::vertical(16.px())))
        .main_axis_alignment(MainAxisAlignment::Center)
        .cross_axis_alignment(CrossAxisAlignment::Stretch);
    let words = panel(scroll(words).from(rolled)).dims((Length::px(JOIN), Dim::Stretch));
    let (sprig, gap) = room.mark();
    let sprig = panel(mark(t.night)).dims((Length::px(sprig), Length::px(0.96 * sprig)));
    let both = flex_row((sprig, words))
        .main_axis_alignment(MainAxisAlignment::Center)
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .gap(Length::px(gap));
    let at_rest = !matches!(state.mesh, Standing::Unknown | Standing::Joining(_));
    let settings = at_rest.then(|| {
        let settings = round(art::SLIDERS, "Settings", Pressed::Settings, t);
        panel(settings)
            .pad(Padding::all(16.px()))
            .alignment(UnitPoint::TOP_RIGHT)
    });
    panel(zstack((both, settings)).dims(Dim::Stretch))
        .pad(room.edges(0.0))
        .dims(Dim::Stretch)
}

fn at_rest<S: 'static>(state: &State, mesh: &Standing, t: &Theme) -> Vec<Any<S>> {
    let about = words(way_in(state.here), 15.0, FontWeight::NORMAL, t).color(t.quiet);
    let mut parts: Vec<Any<S>> = vec![
        titled("Join your mesh", 48.0, t).boxed(),
        about.boxed(),
        between(2.0),
    ];
    if let Some(stopped) = stopped(state, t) {
        parts.push(stopped.boxed());
        return parts;
    }
    let waits = match mesh {
        Standing::Entering(None) => Some(("Going in", calm(t))),
        _ if state.runs == Runs::Starting => Some(("The box is starting", calm(t))),
        _ => None,
    };
    if let Some((text, tint)) = told(state, t).or(waits) {
        parts.push(said(plain(text), tint, t).boxed());
    }
    let go = |word, tint, wish| wide_button(None, word, tint, Pressed::Wish(wish), t).boxed();
    if *mesh == Standing::NoCamera {
        parts.push(go(ALLOW, calm(t), Wish::Allow));
    }
    let tints = [full(t), soft(t), Tint::new(t.ground, t.ink)];
    let ways = ways_in(state.here).iter().zip(tints);
    parts.extend(ways.map(|((word, wish), tint)| go(word, tint, wish.clone())));
    parts
}

/// How far it is on the way by a code.
fn way<S: 'static>(step: &Step, t: &Theme) -> Vec<Any<S>> {
    let says = match step {
        Step::Asks => NEARBY,
        Step::Ready => "Getting ready",
        Step::Calls => "Calling the other screen",
        Step::Check(_) => "Check that the other screen shows the same, and press Add there.",
        Step::Enters => "Going in",
    };
    let mut parts: Vec<Any<S>> = vec![titled("Joining your mesh", 40.0, t).boxed()];
    if let Step::Check(code) = step {
        parts.push(
            words(code.clone(), 38.0, FontWeight::NORMAL, t)
                .color(t.ink)
                .boxed(),
        );
    }
    parts.push(plain_in(says, t.quiet, t).boxed());
    parts.push(between(2.0));
    parts.push(wide_button(None, "Stop", soft(t), Pressed::Back, t).boxed());
    parts
}
