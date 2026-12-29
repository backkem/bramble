//! This phone: its id, what it holds and does in the mesh, and what its box says.

use look::{Rolled, Theme, art, heading, icon, knob, list, panel, row, scroll, title, two, words};
use masonry::core::ArcStr;
use masonry::layout::AsUnit;
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::{Either, OneOf4};
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use crate::boxes::holds;
use crate::ids::{grouped, told_apart};
use crate::parts::{COPY, HOLDS, NUMBER, PEN, Pressed, back, chip, plain, round, small};
use crate::state::{Here, Leaves, Relay, Standing, State, Wish};

/// The settings of a phone that is in no mesh: its id, for who would admit it by that, and what its box says.
pub(crate) fn outside<S: 'static>(
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let head = flex_row((back(t), title("Settings", t).color(t.ink).flex(1.0))).gap(t.space.m);
    let column = flex_col((
        panel(head).pad(Padding::vertical(4.px())),
        heading(state.here.says("This phone", "This computer"), t),
        list(who(state, t), t),
        heading("Its box", t),
        list(vec![to_says(t)], t),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .gap(0.px());
    scroll(panel(column).pad(free)).from(rolled)
}

/// The place in the bar, its content `free` of what lies about it.
pub(crate) fn settings<S: 'static>(
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let column = flex_col((
        panel(title("Settings", t).color(t.ink)).pad(Padding::from_vh(9.px(), 4.px())),
        heading(state.here.says("This phone", "This computer"), t),
        list(who(state, t), t),
        FlexSpacer::Fixed(12.px()),
        list(phone(state, t), t),
        heading("This mesh", t),
        list(
            vec![Either::A(which(state, t)), Either::B(leave(state, t))],
            t,
        ),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .gap(0.px());
    scroll(panel(column).pad(free)).from(rolled)
}

/// What this phone is called, to be changed, and its id, to be taken elsewhere.
fn who<S: 'static>(state: &State, t: &Theme) -> Vec<impl WidgetView<S, Pressed> + use<S>> {
    let here = state.here.word();
    let name = state.name.as_ref().map(|name| {
        let word = words(name.clone(), 16.0, FontWeight::SEMI_BOLD, t).color(t.ink);
        let parts = (
            (!t.letters.large()).then(|| chip(art::PHONE, t)),
            two(word, Some(small(format!("This {here}'s name").into(), t))).flex(1.0),
            icon(PEN, t.quiet),
        );
        let to = |_: &mut S| Pressed::Wish(Wish::Rename);
        row(parts, t.ink, to, t).label(format!("Change this {here}'s name"))
    });
    let id = state.id.as_ref().map(|id| its_id(id, state.here, t));
    let rows = [name.map(Either::A), id.map(Either::B)];
    rows.into_iter().flatten().collect()
}

fn its_id<S: 'static>(
    id: &std::sync::Arc<str>,
    here: Here,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let copy = Wish::CopyId(id.clone());
    let id = told_apart(&[id]).remove(0);
    let id = words(id, 16.0, FontWeight::SEMI_BOLD, t).color(t.ink);
    let round = |art, spoken, wish| round(art, spoken, Pressed::Wish(wish), t.chip, t);
    panel(
        flex_row((
            (!t.letters.large()).then(|| chip(NUMBER, t)),
            two(
                id,
                Some(small(
                    here.says("This phone's id", "This computer's id").into(),
                    t,
                )),
            )
            .flex(1.0),
            round(
                COPY,
                here.says("Copy this phone's id", "Copy this computer's id"),
                copy,
            ),
            round(
                art::EXPORT,
                here.says("Share this phone's id", "Share this computer's id"),
                Wish::ShareId,
            ),
        ))
        .gap(t.space.m),
    )
    .pad(Padding {
        left: 18.px(),
        ..Padding::from_vh(10.px(), 14.px())
    })
}

/// What a row says that is not pressed.
fn still<S: 'static, V: WidgetView<S, Pressed>>(
    art: art::Art,
    word: &'static str,
    under: V,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S, V> {
    let word = words(word, 16.0, FontWeight::MEDIUM, t).color(t.ink);
    panel(flex_row((chip(art, t), two(word, Some(under)).flex(1.0))).gap(t.space.m))
        .pad(Padding::from_vh(10.px(), 18.px()))
}

/// What this phone holds and does in the mesh, and more of it.
fn phone<S: 'static>(state: &State, t: &Theme) -> Vec<impl WidgetView<S, Pressed> + use<S>> {
    let held = state.held.map(|held| {
        let mut much = holds(held);
        if held.objects == 0 {
            much = "Nothing yet".to_owned();
        }
        still(HOLDS, "What it holds", small(much.into(), t), t)
    });
    let keeps = state.keeps;
    let how = match keeps {
        true => "Stay up in the background",
        false => "Off: Bramble stops when you leave the app",
    };
    let keep = row(
        (
            chip(art::PULSE, t),
            two(
                words("Keep running", 16.0, FontWeight::MEDIUM, t).color(t.ink),
                Some(small(how.into(), t)),
            )
            .flex(1.0),
            knob(keeps, t),
        ),
        t.ink,
        move |_: &mut S| Pressed::Wish(Wish::KeepRunning(!keeps)),
        t,
    )
    .on(keeps);
    let relay = state.relay.as_ref();
    let relay = relay.map(|relay| still(art::MAST, "Relay", place(relay, t), t));
    let rows = [
        held.map(OneOf4::A),
        Some(OneOf4::B(keep)),
        relay.map(OneOf4::C),
        Some(OneOf4::D(to_says(t))),
    ];
    rows.into_iter().flatten().collect()
}

/// The relay's host, and how it stands there.
fn place<S: 'static>(relay: &Relay, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let ink = if relay.well { t.quiet } else { t.warn };
    let says = words(plain(&relay.says), 14.0, FontWeight::NORMAL, t).color(ink);
    flex_col((
        small(relay.host.clone(), t),
        (!relay.says.is_empty()).then_some(says),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Start)
    .gap(0.px())
}

/// The way to what the box says.
fn to_says<S: 'static>(t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let name = words("What the box says", 16.0, FontWeight::MEDIUM, t).color(t.ink);
    let under = small("Its last lines, to read or share".into(), t);
    row(
        (
            chip(art::PAGE, t),
            two(name, Some(under)).flex(1.0),
            icon(art::MORE, t.quiet),
        ),
        t.ink,
        |_: &mut S| Pressed::Says,
        t,
    )
}

/// Which mesh it is.
fn which<S: 'static>(state: &State, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let id = match &state.mesh {
        Standing::In(id) => grouped(id, 16),
        _ => String::new(),
    };
    still(art::MESH, "Its id", small(id.into(), t), t)
}

/// Out of the mesh; nothing to press while that is under way.
fn leave<S: 'static>(state: &State, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let ink = t.grave;
    let (word, under): (_, Option<ArcStr>) = match &state.leaves {
        Leaves::No => ("Leave this mesh", None),
        Leaves::Now => ("Leaving", None),
        Leaves::Failed(why) => ("Leave this mesh", Some(plain(why))),
    };
    let goes = state.leaves == Leaves::Now;
    let ink = if goes { t.quiet } else { ink };
    let lies = look::Tint {
        ground: t.chip,
        ink,
    };
    let parts = flex_row((
        look::tile(art::LEAVE, lies, 9.px(), t),
        two(
            words(word, 16.0, FontWeight::MEDIUM, t).color(ink),
            under.map(|why| words(why, 14.0, FontWeight::NORMAL, t).color(t.warn)),
        )
        .flex(1.0),
    ))
    .gap(t.space.m);
    match goes {
        true => Either::A(panel(parts).pad(Padding::from_vh(10.px(), 18.px()))),
        false => Either::B(row(parts.flex(1.0), ink, |_: &mut S| Pressed::Leave, t)),
    }
}
