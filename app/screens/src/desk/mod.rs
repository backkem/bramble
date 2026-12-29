//! The screens where there is room at the side ([`crate::layout`]): the same places as in a narrow window, in a rail or a
//! list at the left, and what is there beside them.

mod apps;
mod devenvs;
mod join;
mod mesh;
mod own;
mod parts;
mod settings;
mod sheets;

use look::{Doing, Theme, Tint, art, icon, panel, place, press, scroll, status, words};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use crate::layout::{Kind, RAIL, Room, SIDE};
use crate::mesh::stands;
use crate::nav::{Nav, Page, Tab};
use crate::parts::{Any, PLACES, Pressed, col, full};
use crate::says::says;
use crate::sprig::mark;
use crate::state::State;

pub(crate) use join::join;
pub(crate) use own::{HIGH, SAYS_FROM, framed, says_over, whole};
pub(crate) use parts::button;
pub(crate) use sheets::sheet;

/// Where one is, in a mesh, over the whole window: the place `tab`, with the list of places.
pub(crate) fn within<S: 'static>(
    state: &State,
    nav: &Nav,
    tab: Tab,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let rolled = nav.page().map_or(&nav.tops[tab as usize], |at| &at.rolled);
    let main = match (nav.page().map(|at| &at.page), tab) {
        (Some(Page::Says), _) => says(state, room.pad_one(), rolled, t).boxed(),
        (page, tab) => {
            let main = match (page, tab) {
                (Some(Page::App(name)), _) => apps::one(name, state, nav, room, t).boxed(),
                (Some(Page::Bench), _) => devenvs::bench(state, nav, room, t).boxed(),
                (Some(Page::Box(_)), _) | (_, Tab::Mesh) => mesh::mesh(state, nav, room, t).boxed(),
                (_, Tab::Apps) => apps::apps(state, room, t).boxed(),
                (_, Tab::Settings) => settings::settings(state, room, t).boxed(),
            };
            scroll(panel(main).pad(room.pad())).from(rolled).boxed()
        }
    };
    let side = match room.kind() {
        Kind::Wide => Either::A(side(state, tab, room, t)),
        _ => Either::B(rail(tab, room, t)),
    };
    let both = flex_row((side, main.flex(1.0)))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(0.px());
    let edges = Padding {
        bottom: Length::ZERO,
        ..room.edges(0.0)
    };
    panel(both).pad(edges).dims(Dim::Stretch)
}

/// The way back from a page, spoken as where it leads.
fn back<S: 'static>(nav: &Nav, t: &Theme) -> Any<S> {
    let to = match (nav.tab(), nav.deep()) {
        (Some(Tab::Apps), 1) => "Back to Apps",
        (Some(Tab::Mesh), 1) => "Back to the mesh",
        _ => "Back",
    };
    parts::round(art::BACK, to, Pressed::Back, t).boxed()
}

/// The places with their words beside them, and how the mesh is.
fn side<S: 'static>(
    state: &State,
    here: Tab,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let name = words("Bramble", 18.0, FontWeight::SEMI_BOLD, t)
        .letter_spacing(-0.2)
        .color(t.ink);
    let head = panel(flex_row((panel(mark(t.night)).dims(36.px()), name)).gap(10.px()))
        .pad(Padding::from_vh(0.px(), 10.px()));
    let places = PLACES.iter().zip(Tab::ALL).map(|((art, word), tab)| {
        let on = tab == here;
        let lies = if on {
            full(t)
        } else {
            Tint::new(t.ground, t.quiet)
        };
        let word = words(*word, 15.0, FontWeight::MEDIUM, t).color(lies.ink);
        press(
            flex_row((icon(*art, lies.ink), word.flex(1.0))).gap(14.px()),
            t.touch(if on { t.ground } else { t.ink }),
            move |_: &mut S| Pressed::Tab(tab),
        )
        .on(on)
        .pad(Padding::from_vh(12.px(), 18.px()))
        .round(t.round.full)
        .ground(lies.ground)
        .moves(t.motion.quick)
    });
    let stands = stands(state).map(|stands| {
        let doing = if stands.well { Doing::Well } else { Doing::Ill };
        panel(status(stands.line.into(), doing, t)).pad(Padding::from_vh(0.px(), 18.px()))
    });
    let places = scroll(col(6.0, places.collect::<Vec<_>>())).flex(1.0);
    let column = col(6.0, (head, FlexSpacer::Fixed(18.px()), places, stands));
    panel(column)
        .pad(Padding {
            top: 24.px(),
            bottom: Length::px(20.0 + room.free.bottom),
            ..Padding::horizontal(16.px())
        })
        .dims((Length::px(SIDE), Dim::Stretch))
}

/// The same with their words under them.
fn rail<S: 'static>(here: Tab, room: Room, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let mark = panel(mark(t.night)).dims(36.px());
    let places = PLACES.iter().zip(Tab::ALL).map(|((art, word), tab)| {
        let go = move |_: &mut S| Pressed::Tab(tab);
        let place = place(*art, word, tab == here, go, t);
        panel(place).pad(Padding::vertical(6.px()))
    });
    let column = flex_col((
        mark,
        FlexSpacer::Fixed(12.px()),
        places.collect::<Vec<_>>(),
        FlexSpacer::Flex(1.0),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Center)
    .gap(6.px());
    let column = panel(column).pad(Padding {
        bottom: Length::px(20.0 + room.free.bottom),
        ..Padding::from_vh(20.px(), 8.px())
    });
    panel(scroll(column)).dims((Length::px(RAIL), Dim::Stretch))
}
