//! The mesh's apps and the device's own, each on a card.

use look::{Theme, art, icon, panel, press, status, two, words};
use masonry::core::ArcStr;
use masonry::layout::{AsUnit, Length};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_row};

use super::parts::{
    Pressing, Words, between, beyond, button, column, grid, head, heading, leads, pressed_row,
    small, small_in,
};
use crate::apps::{
    WORK, address, behind, browsed, colours, in_order, left, mark, open, ready, runs, titled,
};
use crate::boxes::seen;
use crate::layout::{GAP, MESH_CARD, OWN_CARD, Room};
use crate::nav::Nav;
use crate::own::{OFFERED, badged, does, here_on};
use crate::parts::{Any, PLUS, Pressed, col, full, ill, plain, soft, tells};
use crate::state::{Draws, From, MeshApp, Own, State, WORKBENCH, Wish};

/// The place.
pub(crate) fn apps<S: 'static>(
    state: &State,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let (beside, wide) = room.cards();
    let add = button(Some(PLUS), "Add an app", soft(t), Pressed::Add, t).boxed();
    let mut parts: Vec<Any<S>> = vec![head(None, "Apps".into(), Some(add), t).boxed()];
    // As wide as all the cards beside each other.
    if let Some(tells) = tells(state, t) {
        parts.push(tells.boxed());
        parts.push(between(20.0));
    }
    let mut part = |name, cards: Vec<Any<S>>| {
        if !cards.is_empty() {
            let cards = grid(cards, beside, GAP);
            let gap = if name == MESH { 28.0 } else { 0.0 };
            let under = FlexSpacer::Fixed(Length::px(gap));
            parts.push(col(0.0, (heading(name, t), cards, under)).boxed());
        }
    };
    let mesh = state.apps.as_deref().unwrap_or_default();
    let mesh = in_order(mesh).map(|app| of_mesh(app, state, wide, t).boxed());
    let none = state.apps.as_ref().is_some_and(Vec::is_empty);
    let none = none.then(|| nothing(state, wide, t).boxed());
    let mesh = none.into_iter().chain(mesh).collect();
    part(MESH, mesh);
    let own = state.own.iter().filter(|own| own.from != From::Mesh);
    let own = own.map(|own| of_own(own, state, true, wide, t).boxed());
    let left = left(state).then(|| of_work(wide, t).boxed());
    part(here_on(state.here), own.chain(left).collect());
    column(parts, 0.0)
}

const MESH: &str = "In your mesh";

/// The mesh has no app: whoever may add one is told how, and others where.
fn nothing<S: 'static>(
    state: &State,
    wide: f64,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let whole = two(named("No apps yet", t), Some(small(state.none_says(), t)));
    // As high as its words: an empty one takes no room from what is under it.
    panel(whole)
        .pad(Padding::all(20.px()))
        .round(t.round.card)
        .ground(t.card)
        .width(Length::px(wide))
}

/// What a card is called that has no colour of its own.
fn named<S: 'static>(name: impl Into<ArcStr>, t: &Theme) -> Words<S> {
    let name = words(name, 20.0, FontWeight::MEDIUM, t);
    name.letter_spacing(-0.2).color(t.ink)
}

/// A card that is not pressed.
fn card<S: 'static, V: WidgetView<S, Pressed>>(
    whole: V,
    wide: f64,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S, V> {
    panel(whole)
        .pad(Padding::all(20.px()))
        .round(t.round.card)
        .ground(t.card)
        .dims((Length::px(wide), Length::px(OWN_CARD)))
}

/// One of the mesh's, in its own colour while it can be opened: pressed, more of it, but for Open.
fn of_mesh<S: 'static>(
    app: &MeshApp,
    state: &State,
    wide: f64,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let stands = runs(app, state);
    let (tint, quiet) = colours(app, &stands, state, t);
    let can = stands.opens;
    let name = words(titled(app), 24.0, FontWeight::MEDIUM, t)
        .letter_spacing(-0.48)
        .color(tint.ink);
    let address = address(app, 14.0, quiet, t);
    let top = flex_row((
        two(name, address).flex(1.0),
        mark(app, 52.px(), can, state, t),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Start)
    .gap(12.px());
    let says = words(stands.says.clone(), 15.0, FontWeight::NORMAL, t).color(tint.ink);
    let of = (
        15.0,
        FontWeight::MEDIUM,
        Padding::from_vh(beyond(13.0, t), 20.px()),
    );
    let open = can.then(|| open(app, tint, of, t));
    let foot = flex_row((says.flex(1.0), open)).gap(12.px());
    let whole = col(0.0, (top, FlexSpacer::Flex(1.0), foot));
    let size = (Length::px(wide).into(), Length::px(MESH_CARD).into());
    behind(whole, app, &stands, (tint, size), t)
}

/// One of the device's own. The workbench's `leads` to what there is behind it.
pub(super) fn of_own<S: 'static>(
    own: &Own,
    state: &State,
    leads: bool,
    wide: f64,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let leads = leads && *own.id == *WORKBENCH && state.devenvs.is_some();
    let devenv = || state.devenv_comes().filter(|_| leads);
    let why = match (&own.unopened, own.coming().or_else(devenv)) {
        (Some(why), _) => Some((plain(why), t.warn)),
        (None, Some(coming)) => Some((coming.into(), t.quiet)),
        (None, None) if own.from == From::Offered => Some((OFFERED.into(), t.quiet)),
        (None, None) => (!own.about.is_empty()).then(|| (own.about.clone(), t.quiet)),
    };
    let label = why.as_ref().map_or_else(
        || own.name.to_string(),
        |(why, _)| format!("{}. {why}", own.name),
    );
    let why = why.map(|(why, ink)| small_in(why, ink, t));
    let more = leads.then(|| icon(art::MORE, t.quiet));
    let top = flex_row((
        badged(own, 52.px(), t),
        two(named(own.name.clone(), t), why).flex(1.0),
        more,
    ))
    .gap(14.px());
    let removes = own.goes().then(|| {
        let asks = Pressed::Remove(own.id.clone());
        button(None, "Remove", soft(t), asks, t).label(format!("Remove {}", own.name))
    });
    let (does, wish) = does(own);
    let opens = (own.from != From::Coming).then(|| {
        let label = format!("{does} {}", own.name);
        button(None, does, full(t), Pressed::Wish(wish), t).label(label)
    });
    let foot = flex_row((FlexSpacer::Flex(1.0), removes, opens)).gap(10.px());
    let whole = col(0.0, (top, FlexSpacer::Flex(1.0), foot));
    match leads {
        true => Either::A(
            press(whole, t.touch(t.ink), |_: &mut S| Pressed::Bench)
                .label(label)
                .pad(Padding::all(20.px()))
                .round(t.round.card)
                .ground(t.card)
                .moves(t.motion.quick)
                .dims((Length::px(wide), Length::px(OWN_CARD))),
        ),
        false => Either::B(card(whole, wide, t)),
    }
}

/// What was worked on at a workbench that is gone. It is found by the next one, or deleted here.
fn of_work<S: 'static>(wide: f64, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let deletes = button(None, "Delete", soft(t), Pressed::Work, t).label("Delete your work");
    let foot = flex_row((FlexSpacer::Flex(1.0), deletes)).gap(10.px());
    let says = two(named(WORK.0, t), Some(small(WORK.1, t)));
    card(col(0.0, (says, FlexSpacer::Flex(1.0), foot)), wide, t)
}

/// What there is behind one of the mesh's: Open once more, on which boxes it runs, and why it does not.
pub(super) fn one<S: 'static>(
    name: &str,
    state: &State,
    nav: &Nav,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let app = state.apps.iter().flatten().find(|app| *app.name == *name);
    let word = app.map_or_else(|| name.to_owned(), titled);
    let mut parts: Vec<Any<S>> =
        vec![head(Some(super::back(nav, t)), word.into(), None, t).boxed()];
    if let Some(app) = app {
        parts.push(of_mesh(app, state, room.column(), t).boxed());
        parts.push(between(20.0));
        // One that draws has its page all the same.
        if app.draws != Draws::No && runs(app, state).browses {
            let wish = Pressed::Wish(Wish::Browse(app.name.clone()));
            let browse = button(Some(art::OUT), "In the browser", soft(t), wish, t);
            let browse = browse.label(browsed(app));
            parts.push(flex_row((browse, FlexSpacer::Flex(1.0))).boxed());
            parts.push(between(20.0));
        }
        if let Some(why) = &app.why {
            let why = plain(&format!("Not on this {}: {why}", state.here.word()));
            parts.push(ill(why, t).boxed());
            parts.push(between(20.0));
        }
        let boxes = seen(state);
        let on = boxes.iter().filter_map(|seen| {
            let replica = app.replicas.iter().find(|r| r.on == seen.member.id)?;
            let (word, doing) = ready(app, replica, state);
            let to = Pressed::Box(seen.member.id.clone());
            Some(pressed_row(
                (
                    super::parts::plain(seen.name.clone(), t).flex(1.0),
                    status(word.into(), doing, t),
                    leads(t),
                ),
                to,
                Pressing::Plain,
                t,
            ))
        });
        let on: Vec<_> = on.collect();
        if !on.is_empty() {
            parts.push(heading("Runs on", t).boxed());
            parts.push(look::list(on, t).boxed());
        }
        // Whoever has no key could ask for nothing with it.
        if state.key.is_here() {
            let asks = Pressed::RemoveApp(app.name.clone());
            let removes = button(None, "Remove", soft(t), asks, t);
            parts.push(between(20.0));
            parts.push(
                flex_row((
                    FlexSpacer::Flex(1.0),
                    removes.label(format!("Remove {}", titled(app))),
                ))
                .boxed(),
            );
        }
    }
    panel(column(parts, 0.0)).pad(room.beyond())
}
