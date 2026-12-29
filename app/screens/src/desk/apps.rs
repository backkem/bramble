//! The mesh's apps and this computer's own, each on a card.

use look::{Theme, Tint, art, icon, panel, press, status, two, words};
use masonry::layout::{AsUnit, Length};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use super::parts::{
    Any, Pressing, between, button, column, grid, head, heading, pressed_row, small, small_in, soft,
};
use crate::apps::{breaks, browsed, colours, in_order, mark, out, ready, runs, spoken, titled};
use crate::boxes::seen;
use crate::layout::{MESH_CARD, OWN_CARD, Room};
use crate::nav::{Nav, Page};
use crate::own::badged;
use crate::parts::{PLUS, Pressed, plain, said, stopped};
use crate::state::{Browser, Draws, From, MeshApp, Own, Runs, State, WORKBENCH, Wish};

/// The place, or the app gone into from there.
pub(crate) fn apps<S: 'static>(
    state: &State,
    nav: &Nav,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    if let Some(Page::App(name)) = nav.page().map(|at| &at.page) {
        return one(name, state, room, t).boxed();
    }
    if let Some(Page::Bench) = nav.page().map(|at| &at.page) {
        return super::devenvs::bench(state, room, t).boxed();
    }
    let (beside, wide) = room.cards();
    let add = button(Some(PLUS), "Add an app", soft(t), Pressed::Add, t).boxed();
    let mut parts: Vec<Any<S>> = vec![head(None, "Apps".into(), Some(add), t).boxed()];
    // As wide as all the cards beside each other.
    if let Some(tells) = tells(state, t) {
        parts.push(tells);
        parts.push(between(20.0));
    }
    let mut part = |name, cards: Vec<Any<S>>| {
        if !cards.is_empty() {
            let cards = grid(cards, beside, room.gap());
            let gap = if name == MESH { 28.0 } else { 0.0 };
            parts.push(
                flex_col((heading(name, t), cards, FlexSpacer::Fixed(Length::px(gap))))
                    .cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .gap(0.px())
                    .boxed(),
            );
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
    let left = state.left && state.own.iter().all(|own| *own.id != *WORKBENCH);
    let left = left.then(|| of_work(wide, t).boxed());
    part("On this computer", own.chain(left).collect());
    column(parts, 0.0).boxed()
}

const MESH: &str = "In your mesh";

/// What is not as it should be, above the cards.
fn tells<S: 'static>(state: &State, t: &Theme) -> Option<Any<S>> {
    let why = match (&state.runs, &state.browser) {
        (Runs::Stopped(_), _) => return stopped(state, t).map(|says| says.boxed()),
        (_, Browser::Shut(why)) => Some(why),
        _ => state.unopened.as_ref(),
    };
    let lies = Tint {
        ground: t.card,
        ink: t.warn,
    };
    why.map(|why| said(plain(why), lies, t).boxed())
}

/// The mesh has no app: whoever may add one is told how, and others where.
fn nothing<S: 'static>(
    state: &State,
    wide: f64,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let name = words("No apps yet", 20.0, FontWeight::MEDIUM, t)
        .letter_spacing(-0.2)
        .color(t.ink);
    let says = match state.key.is_here() {
        true => "Add one from its file, or drop the file here",
        false => "Add them where your mesh was started",
    };
    let whole = two(name, Some(small_in(says, t.quiet, t)));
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
    let address = app.opens.as_deref().map(breaks);
    let address = address.map(|at| small_in(at, quiet, t));
    let top = flex_row((
        two(name, address).flex(1.0),
        mark(app, 52.px(), can, state, t),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Start)
    .gap(12.px());
    let says = words(stands.says.clone(), 15.0, FontWeight::NORMAL, t).color(tint.ink);
    let foot = flex_row((says.flex(1.0), can.then(|| opens(app, tint, t)))).gap(12.px());
    let whole = flex_col((top, FlexSpacer::Flex(1.0), foot))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(0.px());
    let to = Pressed::App(app.name.clone());
    press(whole, t.touch(tint.ink), move |_: &mut S| to.clone())
        .label(format!("{}. {}", titled(app), stands.says))
        .pad(Padding::all(20.px()))
        .round(t.round.card)
        .ground(tint.ground)
        .moves(t.motion.quick)
        .dims((Length::px(wide), Length::px(MESH_CARD)))
}

/// What opens it, on its card of `tint`.
fn opens<S: 'static>(app: &MeshApp, tint: Tint, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let word = words("Open", 15.0, FontWeight::MEDIUM, t).color(tint.ground);
    let wish = Pressed::Wish(Wish::Open(app.name.clone()));
    press(
        flex_row((
            word,
            out(app).map(|out| icon(out, tint.ground).size(18.px())),
        ))
        .gap(9.px()),
        t.touch(tint.ground),
        move |_: &mut S| wish.clone(),
    )
    .label(spoken(app))
    .pad(Padding::from_vh(13.px(), 20.px()))
    .round(t.round.full)
    .ground(tint.ink)
    .moves(t.motion.quick)
}

/// One of this computer's own. The workbench's `leads` to what there is behind it.
pub(super) fn of_own<S: 'static>(
    own: &Own,
    state: &State,
    leads: bool,
    wide: f64,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let leads = leads && *own.id == *WORKBENCH && state.devenvs.is_some();
    let name = words(own.name.clone(), 20.0, FontWeight::MEDIUM, t)
        .letter_spacing(-0.2)
        .color(t.ink);
    let devenv = || state.devenv_comes().filter(|_| leads);
    let why = match (&own.unopened, own.coming().or_else(devenv)) {
        (Some(why), _) => Some((plain(why), t.warn)),
        (None, Some(coming)) => Some((coming.into(), t.quiet)),
        (None, None) if own.from == From::Offered => {
            Some(("Runs on the boxes of your mesh".into(), t.quiet))
        }
        (None, None) => (!own.about.is_empty()).then(|| (own.about.clone(), t.quiet)),
    };
    let label = why.as_ref().map_or_else(
        || own.name.to_string(),
        |(why, _)| format!("{}. {why}", own.name),
    );
    let why = why.map(|(why, ink)| small_in(why, ink, t));
    let more = leads.then(|| icon(art::MORE, t.quiet));
    let top = flex_row((badged(own, 52.px(), t), two(name, why).flex(1.0), more)).gap(14.px());
    let removes = own.goes().then(|| {
        let asks = Pressed::Remove(own.id.clone());
        button(None, "Remove", soft(t), asks, t).label(format!("Remove {}", own.name))
    });
    let (does, wish) = match own.from {
        From::Offered => ("Add", Wish::AddOffered(own.id.clone())),
        _ => ("Open", Wish::OpenOwn(own.id.clone())),
    };
    let opens = (own.from != From::Coming).then(|| {
        let label = format!("{does} {}", own.name);
        button(None, does, super::parts::ink(t), Pressed::Wish(wish), t).label(label)
    });
    let foot = flex_row((FlexSpacer::Flex(1.0), removes, opens)).gap(10.px());
    let whole = flex_col((top, FlexSpacer::Flex(1.0), foot))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(0.px());
    let size = (Length::px(wide), Length::px(OWN_CARD));
    match leads {
        true => Either::A(
            press(whole, t.touch(t.ink), |_: &mut S| Pressed::Bench)
                .label(label)
                .pad(Padding::all(20.px()))
                .round(t.round.card)
                .ground(t.card)
                .moves(t.motion.quick)
                .dims(size),
        ),
        false => Either::B(
            panel(whole)
                .pad(Padding::all(20.px()))
                .round(t.round.card)
                .ground(t.card)
                .dims(size),
        ),
    }
}

/// What was worked on at a workbench that is gone. It is found by the next one, or deleted here.
fn of_work<S: 'static>(wide: f64, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let name = words("Your work", 20.0, FontWeight::MEDIUM, t)
        .letter_spacing(-0.2)
        .color(t.ink);
    let says = "Kept from the workbench you removed";
    let deletes = button(None, "Delete", soft(t), Pressed::Work, t).label("Delete your work");
    let foot = flex_row((FlexSpacer::Flex(1.0), deletes)).gap(10.px());
    let whole = flex_col((two(name, Some(small(says, t))), FlexSpacer::Flex(1.0), foot))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(0.px());
    panel(whole)
        .pad(Padding::all(20.px()))
        .round(t.round.card)
        .ground(t.card)
        .dims((Length::px(wide), Length::px(OWN_CARD)))
}

/// What there is behind one of the mesh's: Open once more, on which boxes it runs, and why it does not.
fn one<S: 'static>(
    name: &str,
    state: &State,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let app = state.apps.iter().flatten().find(|app| *app.name == *name);
    let word = app.map_or_else(|| name.to_owned(), titled);
    let back = super::parts::round(art::BACK, "Back to Apps", Pressed::Stay, t).boxed();
    let mut parts: Vec<Any<S>> = vec![head(Some(back), word.into(), None, t).boxed()];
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
            let lies = Tint {
                ground: t.card,
                ink: t.warn,
            };
            let why = plain(&format!("Not on this computer: {why}"));
            parts.push(said(why, lies, t).boxed());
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
                    icon(art::MORE, t.quiet),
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
    let whole = column(parts, 0.0);
    flex_col(panel(whole).dims((Length::px(room.column()), masonry::layout::Dim::MaxContent)))
        .cross_axis_alignment(CrossAxisAlignment::Start)
}
