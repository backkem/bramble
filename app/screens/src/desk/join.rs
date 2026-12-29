//! The way into a mesh, for a computer: a code from the clipboard, the owner's key from a file, or a mesh of its own.

use look::{Theme, Tint, panel, words};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::FontWeight;
use masonry::properties::types::{CrossAxisAlignment, MainAxisAlignment};
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{flex_col, flex_row};

use super::parts::{Any, between, column, ink, plain_in, titled, wide_button};
use crate::layout::{JOIN, Kind, Room};
use crate::parts::{Pressed, said, stopped};
use crate::sprig::mark;
use crate::state::{Runs, Standing, State, Step, Wish};

/// The screen.
pub(crate) fn join<S: 'static>(
    state: &State,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let known = state.mesh != Standing::Unknown;
    let parts = known.then(|| match &state.mesh {
        Standing::Joining(step) => way(step, t),
        mesh => at_rest(state, mesh, t),
    });
    let words = panel(column(parts.unwrap_or_default(), 12.0)).dims((
        Length::px(JOIN.min(room.width - 32.0).max(1.0)),
        Dim::MaxContent,
    ));
    let (wide, high) = (250.px(), 240.px());
    let sprig = panel(mark(t.night)).dims((wide, high));
    let both = match room.kind() {
        Kind::Slim => flex_col((sprig, words))
            .main_axis_alignment(MainAxisAlignment::Center)
            .gap(24.px())
            .boxed(),
        _ => flex_row((sprig, words))
            .main_axis_alignment(MainAxisAlignment::Center)
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .gap(72.px())
            .boxed(),
    };
    panel(both).ground(t.ground).dims(Dim::Stretch)
}

fn at_rest<S: 'static>(state: &State, mesh: &Standing, t: &Theme) -> Vec<Any<S>> {
    let calm = Tint {
        ground: t.card,
        ink: t.ink,
    };
    let quiet = |text: &'static str| words(text, 15.0, FontWeight::NORMAL, t).color(t.quiet);
    let mut parts: Vec<Any<S>> = vec![
        titled("Join your mesh", 48.0, t).boxed(),
        quiet("On a screen that is in it, choose Add a device and copy the code.").boxed(),
        between(2.0),
    ];
    if let Some(stopped) = stopped(state, t) {
        parts.push(stopped.boxed());
        return parts;
    }
    let told = match mesh {
        Standing::Refused(why) => Some((&**why, t.ask)),
        Standing::Entering(Some(how)) => Some((&**how, calm)),
        Standing::Entering(None) => Some(("Going in", calm)),
        _ if state.runs == Runs::Starting => Some(("The box is starting", calm)),
        _ => None,
    };
    if let Some((text, tint)) = told {
        parts.push(said(crate::parts::plain(text), tint, t).boxed());
    }
    let go = |word, tint, wish| wide_button(None, word, tint, Pressed::Wish(wish), t).boxed();
    let bare = Tint {
        ground: t.ground,
        ink: t.ink,
    };
    parts.extend([
        go("Enter from clipboard", ink(t), Wish::Enter),
        go("Open my key file", super::parts::soft(t), Wish::OpenKey),
        go("Start a new mesh", bare, Wish::NewMesh),
    ]);
    parts
}

/// How far it is on the way by a code.
fn way<S: 'static>(step: &Step, t: &Theme) -> Vec<Any<S>> {
    let says = match step {
        Step::Asks | Step::Ready => "Getting ready",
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
    let stop = Pressed::Wish(Wish::Leave);
    parts.push(between(2.0));
    parts.push(wide_button(None, "Stop", super::parts::soft(t), stop, t).boxed());
    parts
}
