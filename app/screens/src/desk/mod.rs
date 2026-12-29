//! The screens in a computer's window: the same places as on a phone, laid out by the window's own width
//! ([`crate::layout`]).

mod apps;
mod devenvs;
mod join;
mod mesh;
mod own;
mod parts;
mod settings;
mod sheets;

use look::{
    Doing, Rolled, Theme, Tint, art, bar, icon, panel, place, press, scroll, status, words,
};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::{Either, OneOf3};
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use crate::layout::{FOOT, Kind, RAIL, Room, SIDE};
use crate::mesh::stands;
use crate::nav::{Nav, Tab};
use crate::parts::{APPS, Pressed};
use crate::sprig::mark;
use crate::state::{Own, State};

pub(crate) use join::join;
pub(crate) use own::{HIGH, SAYS_FROM, own, says_over};
pub(crate) use sheets::sheet;

const PLACES: [(art::Art, &str); 3] = [
    (APPS, "Apps"),
    (art::MESH, "Mesh"),
    (art::SLIDERS, "Settings"),
];

/// Where one is, in a mesh, over the whole window: the place `tab`, with the list of places.
pub(crate) fn within<S: 'static>(
    state: &State,
    nav: &Nav,
    tab: Tab,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let main = match tab {
        Tab::Apps => OneOf3::A(apps::apps(state, nav, room, t)),
        Tab::Mesh => OneOf3::B(mesh::mesh(state, nav, room, t)),
        Tab::Settings => OneOf3::C(settings::settings(state, room, t)),
    };
    let rolled = nav.page().map_or(&nav.tops[tab as usize], |at| &at.rolled);
    beside(state, tab, main, rolled, room, t)
}

fn beside<S: 'static, V: WidgetView<S, Pressed>>(
    state: &State,
    tab: Tab,
    main: V,
    rolled: &Rolled,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S, V> {
    let main = scroll(panel(main).pad(room.pad())).from(rolled).flex(1.0);
    match room.kind() {
        Kind::Slim => {
            let go = |_: &mut S, i: usize| Pressed::Tab(Tab::ALL[i]);
            let foot = bar(&PLACES, tab as usize, go, Padding::bottom(12.px()), t);
            let foot = panel(foot).dims((Dim::Stretch, Length::px(FOOT)));
            Either::A(
                flex_col((main, foot))
                    .cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .gap(0.px()),
            )
        }
        kind => {
            let side = match kind {
                Kind::Wide => Either::A(side(state, tab, t)),
                _ => Either::B(rail(tab, t)),
            };
            Either::B(
                flex_row((side, main))
                    .cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .gap(0.px()),
            )
        }
    }
}

/// The places with their words beside them, and how the mesh is.
fn side<S: 'static>(state: &State, here: Tab, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let name = words("Bramble", 18.0, FontWeight::SEMI_BOLD, t)
        .letter_spacing(-0.2)
        .color(t.ink);
    let head = panel(flex_row((panel(mark(t.night)).dims(36.px()), name)).gap(10.px()))
        .pad(Padding::from_vh(0.px(), 10.px()));
    let places = PLACES.iter().zip(Tab::ALL).map(|((art, word), tab)| {
        let on = tab == here;
        let lies = if on {
            Tint {
                ground: t.ink,
                ink: t.ground,
            }
        } else {
            Tint {
                ground: t.ground,
                ink: t.quiet,
            }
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
    let column = flex_col((
        head,
        FlexSpacer::Fixed(18.px()),
        places.collect::<Vec<_>>(),
        FlexSpacer::Flex(1.0),
        stands,
    ))
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .gap(6.px());
    panel(column)
        .pad(Padding {
            top: 24.px(),
            bottom: 20.px(),
            ..Padding::horizontal(16.px())
        })
        .dims((Length::px(SIDE), Dim::Stretch))
}

/// The same with their words under them.
fn rail<S: 'static>(here: Tab, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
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
    panel(column)
        .pad(Padding::from_vh(20.px(), 8.px()))
        .dims((Length::px(RAIL), Dim::Stretch))
}

/// Whether the apps' place is that of `own`, which draws in a window of its own while the person is elsewhere.
pub(crate) fn is_apart(own: &Own) -> bool {
    own.place == crate::state::Place::Apart
}
