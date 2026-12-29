//! This computer's part in the mesh, and what its box says.

use look::{Theme, Tint, art, knob, list, panel, two, words};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, flex_row};

use super::parts::{
    Any, Pressing, button, column, head, heading, plain, plain_in, pressed_row, row, small,
    small_in, soft, tile,
};
use crate::boxes::holds;
use crate::ids::{grouped, shortened};
use crate::layout::{BETWEEN, Room};
use crate::parts::{HOLDS, KEY, POWER, Pressed, SCREEN};
use crate::state::{Key, Leaves, Standing, State, Wish};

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
        crate::layout::Kind::Wide => flex_row(columns.into_iter().collect::<Vec<_>>())
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .gap(Length::px(BETWEEN))
            .boxed(),
        _ => column(columns.into_iter().collect(), 24.0).boxed(),
    };
    column(
        vec![head(None, "Settings".into(), None, t).boxed(), both],
        0.0,
    )
}

/// A drawing, what it is about, and how that is.
fn line<S: 'static>(
    art: art::Art,
    word: &'static str,
    says: String,
    ink: masonry::peniko::Color,
    after: Option<Any<S>>,
    t: &Theme,
) -> Any<S> {
    let says = small_in(says, ink, t);
    let both = two(plain(word, t), Some(says)).flex(1.0);
    row((tile(art, soft(t)), both, after)).boxed()
}

fn this<S: 'static>(state: &State, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let mut rows: Vec<Any<S>> = Vec::new();
    if let Some(name) = &state.name {
        let rename = button(None, "Rename", soft(t), Pressed::Rename, t);
        let both = two(
            plain(name.clone(), t),
            Some(small("Its name in the mesh", t)),
        );
        rows.push(row((tile(SCREEN, soft(t)), both.flex(1.0), rename)).boxed());
    }
    if let Some(held) = state.held {
        let much = holds(held);
        rows.push(line(HOLDS, "What it holds", much, t.quiet, None, t));
    }
    let switch = |art, word, says, on: bool, wish| {
        let both = two(plain(word, t), Some(small(says, t))).flex(1.0);
        let parts = (tile(art, soft(t)), both, knob(on, t));
        pressed_row(parts, Pressed::Wish(wish), Pressing::Switch(on), t).boxed()
    };
    if let Some(says) = state.stays {
        rows.push(switch(
            art::PULSE,
            "Keep running",
            says,
            state.keeps,
            Wish::KeepRunning(!state.keeps),
        ));
    }
    if let Some(starts) = state.starts {
        rows.push(switch(
            POWER,
            "Start with the computer",
            "Your apps are there after a restart",
            starts,
            Wish::StartWith(!starts),
        ));
    }
    if let Some(relay) = &state.relay {
        let says = format!("{}, {}", relay.host, crate::parts::plain(&relay.says));
        let ink = if relay.well { t.quiet } else { t.warn };
        rows.push(line(art::MAST, "Relay", says, ink, None, t));
    }
    let rows = list(rows, t).boxed();
    column(vec![heading("This computer", t).boxed(), rows], 0.0)
}

fn mesh<S: 'static>(state: &State, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let id = match &state.mesh {
        Standing::In(id) => grouped(id, 16),
        _ => String::new(),
    };
    let id = line(art::MESH, "Its id", id, t.quiet, None, t);
    let grave = Tint {
        ground: t.chip,
        ink: t.grave,
    };
    let leave = match &state.leaves {
        Leaves::Now => row((tile(art::LEAVE, soft(t)), plain("Leaving", t).flex(1.0))).boxed(),
        leaves => {
            let why = match leaves {
                Leaves::Failed(why) => Some(small_in(crate::parts::plain(why), t.warn, t)),
                _ => None,
            };
            let word = two(plain_in("Leave this mesh", t.grave, t), why).flex(1.0);
            pressed_row(
                (tile(art::LEAVE, grave), word),
                Pressed::Leave,
                Pressing::Plain,
                t,
            )
            .boxed()
        }
    };
    let key = match &state.key {
        Key::Unknown => None,
        Key::Kept => Some((
            "Lets devices in. Save a copy somewhere safe".into(),
            t.quiet,
        )),
        Key::Copied(Ok(file)) => Some((format!("Copied to {file}"), t.quiet)),
        Key::Copied(Err(why)) => Some((crate::parts::plain(why).to_string(), t.warn)),
    };
    let key = key.map(|(says, ink)| {
        let save = button(
            None,
            "Save a copy",
            soft(t),
            Pressed::Wish(Wish::SaveKey),
            t,
        );
        line(KEY, "Your key", says, ink, Some(save.boxed()), t)
    });
    let rows = [Some(id), key, Some(leave)].into_iter().flatten().collect();
    let rows = list(rows, t).boxed();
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
