//! This device's part in the mesh, and what its box says.

use look::{Theme, Tint, art, knob, list, panel, two, words};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, flex_row};

use super::parts::{
    Pressing, button, column, head, heading, plain, plain_in, pressed_row, row, small, small_in,
    tile,
};
use crate::ids::shortened;
use crate::layout::{BETWEEN, Kind, Room};
use crate::parts::{Any, Pressed, screen, soft};
use crate::says::share;
use crate::settings::{Does, Line, does, of_mesh};
use crate::state::{Leaves, State, Wish};

/// The place.
pub(crate) fn settings<S: 'static>(
    state: &State,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let left = vec![this(state, t).boxed(), mesh(state, t).boxed()];
    let columns = [column(left, 24.0).boxed(), says(state, t).boxed()];
    let width = Length::px(room.column());
    let columns = columns.map(|column| panel(column).dims((width, Dim::MaxContent)).boxed());
    let both = match room.kind() {
        Kind::Wide => flex_row(columns.into_iter().collect::<Vec<_>>())
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .gap(Length::px(BETWEEN))
            .boxed(),
        _ => column(columns.into_iter().collect(), 24.0).boxed(),
    };
    let share = share(state, t).map(|share| share.boxed());
    let head = head(None, "Settings".into(), share, t).boxed();
    column(vec![head, both], 0.0)
}

/// A drawing, what it is about, and how that is.
fn drawn<S: 'static>(line: Line, t: &Theme) -> Any<S> {
    let ink = if line.well { t.quiet } else { t.warn };
    let says = small_in(line.says.join(", "), ink, t);
    let both = (
        tile(line.art, soft(t)),
        two(plain(line.word, t), Some(says)).flex(1.0),
    );
    match line.does {
        Does::Nothing => row(both).boxed(),
        Does::Switch(on, wish) => {
            let to = Pressed::Wish(wish);
            pressed_row((both, knob(on, t)), to, Pressing::Switch(on), t).boxed()
        }
        Does::Copy => {
            let save = Pressed::Wish(Wish::SaveKey);
            row((both, button(None, "Save a copy", soft(t), save, t))).boxed()
        }
    }
}

fn this<S: 'static>(state: &State, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let name = state.name.as_ref().map(|name| {
        let rename = button(None, "Rename", soft(t), Pressed::Rename, t);
        let both = two(
            plain(name.clone(), t),
            Some(small("Its name in the mesh", t)),
        );
        row((tile(screen(state.here), soft(t)), both.flex(1.0), rename)).boxed()
    });
    let does = does(state).into_iter().map(|line| drawn(line, t));
    let rows = list(name.into_iter().chain(does).collect(), t).boxed();
    let name = state.here.says("This phone", "This computer");
    column(vec![heading(name, t).boxed(), rows], 0.0)
}

fn mesh<S: 'static>(state: &State, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let leave = match &state.leaves {
        Leaves::Now => row((tile(art::LEAVE, soft(t)), plain("Leaving", t).flex(1.0))).boxed(),
        leaves => {
            let why = match leaves {
                Leaves::Failed(why) => Some(small_in(crate::parts::plain(why), t.warn, t)),
                _ => None,
            };
            let word = two(plain_in("Leave this mesh", t.grave, t), why).flex(1.0);
            let both = (tile(art::LEAVE, Tint::new(t.chip, t.grave)), word);
            pressed_row(both, Pressed::Leave, Pressing::Plain, t).boxed()
        }
    };
    let rows = of_mesh(state).into_iter().map(|line| drawn(line, t));
    let rows = list(rows.chain([leave]).collect(), t).boxed();
    column(vec![heading("This mesh", t).boxed(), rows], 0.0)
}

/// Its last lines, the newest first.
fn says<S: 'static>(state: &State, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let lines = state.lines.iter().rev().map(|line| {
        let (weight, ink) = match line.told {
            true => (FontWeight::MEDIUM, t.ink),
            false => (FontWeight::NORMAL, t.quiet),
        };
        panel(words(shortened(&line.text), 14.0, weight, t).color(ink))
            .pad(Padding::from_vh(11.px(), 20.px()))
    });
    let lines = list(lines.collect(), t).boxed();
    column(vec![heading("What the box says", t).boxed(), lines], 0.0)
}
