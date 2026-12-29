//! The mesh's boxes, and beside them, or in their place, what there is to one.

use look::{Doing, Theme, Tint, art, icon, list, panel, status, two, words};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, flex_row};

use super::parts::{
    Any, Pressing, between, button, column, head, heading, ink, pressed_row, round, row, small,
    tile,
};
use crate::apps::{in_order, mark, ready, titled};
use crate::boxes::{Seen, about, holds, how, reached, seen};
use crate::ids::grouped;
use crate::layout::{BETWEEN, Kind, Room};
use crate::mesh::stands;
use crate::nav::{Nav, Page};
use crate::parts::{COPY, HOLDS, Pressed, SCREEN};
use crate::state::{Here, Member, Runs, State, Way, Wish};

/// The place.
pub(crate) fn mesh<S: 'static>(
    state: &State,
    nav: &Nav,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let boxes = seen(state);
    let picked = nav.page().and_then(|at| match &at.page {
        Page::Box(id) => boxes.iter().find(|seen| seen.member.id == *id),
        _ => None,
    });
    let wide = room.kind() == Kind::Wide;
    // The first is shown beside them until another is chosen.
    let shown = match wide {
        true => picked.or_else(|| boxes.iter().find(|seen| seen.member.this)),
        false => picked,
    };
    let alone = !wide && shown.is_some();
    let head = match shown.filter(|_| alone) {
        Some(shown) => {
            let back = round(art::BACK, "Back to the mesh", Pressed::Stay, t).boxed();
            head(Some(back), shown.name.clone(), None, t)
        }
        None => {
            let add = button(Some(art::PHONE), "Add a device", ink(t), Pressed::Device, t);
            head(None, "Mesh".into(), Some(add.boxed()), t)
        }
    };
    let mut columns: Vec<Any<S>> = Vec::new();
    if !alone {
        let mut parts: Vec<Any<S>> = Vec::new();
        if let Some(stands) = stands(state).filter(|_| !wide) {
            let (art, ground) = match stands.well {
                true => (art::TICK, t.start.ground),
                false => (art::BELL, t.ask.ground),
            };
            let mark = panel(icon(art, t.start.ink).size(22.px()))
                .pad(Padding::all(11.px()))
                .round(t.round.full)
                .ground(ground);
            let line = words(stands.line, 20.0, FontWeight::MEDIUM, t).color(t.ink);
            let card = row((mark, line.flex(1.0)))
                .round(t.round.card)
                .ground(t.card);
            parts.extend([card.boxed(), between(24.0)]);
        }
        let rows = boxes.iter().map(|seen| {
            let on = wide && shown.is_some_and(|shown| shown.member.id == seen.member.id);
            one(seen, on, state, t)
        });
        parts.push(heading("Boxes", t).boxed());
        parts.push(list(rows.collect(), t).boxed());
        columns.push(column(parts, 0.0).boxed());
    }
    if let Some(shown) = shown {
        columns.push(whole(shown, alone, state, t).boxed());
    }
    let width = Length::px(room.column());
    let columns: Vec<_> = columns
        .into_iter()
        .map(|column| panel(column).dims((width, Dim::MaxContent)))
        .collect();
    let columns = flex_row(columns)
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .gap(Length::px(BETWEEN));
    column(vec![head.boxed(), columns.boxed()], 0.0)
}

/// What a box is, as far as one knows: this one a computer or a phone, another a box.
fn drawn(member: &Member, state: &State) -> art::Art {
    match (member.this, state.here) {
        (true, Here::Computer) => SCREEN,
        (true, Here::Phone) => art::PHONE,
        _ => HOLDS,
    }
}

/// A box in the list.
fn one<S: 'static>(
    seen: &Seen,
    on: bool,
    state: &State,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let ground = if on { t.card } else { t.chip };
    let tile = tile(drawn(&seen.member, state), Tint { ground, ink: t.ink });
    let (word, doing) = how(&seen.member, state);
    let about = about(&seen.member, state).map(|about| small(about, t));
    pressed_row(
        (
            tile,
            two(super::parts::plain(seen.name.clone(), t), about).flex(1.0),
            status(word.into(), doing, t),
            icon(art::MORE, t.quiet).size(18.px()),
        ),
        Pressed::Box(seen.member.id.clone()),
        Pressing::Of(on),
        t,
    )
}

/// All there is to one; its name is on it unless it is above it already.
fn whole<S: 'static>(
    seen: &Seen,
    named: bool,
    state: &State,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let member = &seen.member;
    let fact = |what: &'static str, value: Any<S>| {
        row((small(what, t).flex(1.0), value))
            .dims((Dim::Stretch, 66.px()))
            .boxed()
    };
    let says = |value: String| super::parts::plain(value, t).boxed();
    let mut facts: Vec<Any<S>> = Vec::new();
    if !named {
        let name = words(seen.name.clone(), 24.0, FontWeight::MEDIUM, t)
            .letter_spacing(-0.48)
            .color(t.ink);
        facts.push(row(name.flex(1.0)).boxed());
    }
    let (word, doing) = how(member, state);
    let word = match &member.since {
        Some(since) => format!("{word} since {since}"),
        None => word.to_owned(),
    };
    facts.push(fact("State", status(word.into(), doing, t).boxed()));
    let knows = !matches!(state.runs, Runs::Stopped(_));
    let way = match (member.this, member.way) {
        (true, _) => Some("Here"),
        (_, Some(Way::Not)) => Some("Not from here"),
        (_, way) => way.map(reached),
    };
    if let Some(way) = way.filter(|_| knows) {
        facts.push(fact("Reached", says(way.to_owned())));
    }
    if let Some(held) = state.held.filter(|_| member.this) {
        facts.push(fact("Holds", says(holds(held))));
    }
    let mut parts = vec![list(facts, t).boxed()];
    let apps = in_order(state.apps.as_deref().unwrap_or_default());
    let apps: Vec<_> = apps
        .filter_map(|app| {
            let replica = app.replicas.iter().find(|r| r.on == member.id)?;
            let (word, doing): (_, Doing) = ready(app, replica, state);
            let name = super::parts::plain(titled(app), t);
            Some(pressed_row(
                (
                    mark(app, 40.px(), false, state, t),
                    name.flex(1.0),
                    status(word.into(), doing, t),
                ),
                Pressed::App(app.name.clone()),
                Pressing::Plain,
                t,
            ))
        })
        .collect();
    if !apps.is_empty() {
        let apps = vec![heading("Runs", t).boxed(), list(apps, t).boxed()];
        parts.push(column(apps, 0.0).boxed());
    }
    if !member.id.is_empty() {
        let id = its_id(&member.id, t);
        parts.push(column(vec![heading("Id", t).boxed(), id.boxed()], 0.0).boxed());
    }
    column(parts, 24.0)
}

/// An id, whole, to be read and to be copied.
fn its_id<S: 'static>(id: &std::sync::Arc<str>, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let copy = Pressed::Wish(Wish::CopyId(id.clone()));
    let whole = super::parts::plain(grouped(id, usize::MAX), t);
    let copy = round(COPY, "Copy the id", copy, t);
    row((whole.flex(1.0), copy))
        .round(t.round.card)
        .ground(t.card)
}
