//! This device: its id, what it holds and does in the mesh, and what its box says.

use look::{
    Rolled, Theme, Tint, art, heading, icon, knob, list, panel, row, scroll, title, two, words,
};
use masonry::core::ArcStr;
use masonry::layout::AsUnit;
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use crate::boxes::holds;
use crate::ids::{grouped, told_apart};
use crate::parts::{
    Any, COPY, HOLDS, KEY, NUMBER, PEN, POWER, Pressed, chip, col, page, pill, plain, round,
    screen, small,
};
use crate::state::{Leaves, Standing, State, Wish};

/// The settings of a device that is in no mesh: its id, for who would admit it by that, and what its box says.
pub(crate) fn outside<S: 'static>(
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let parts = (
        heading(state.here.says("This phone", "This computer"), t),
        list(who(state, t), t),
        heading("Its box", t),
        list(vec![to_says(state, t)], t),
    );
    page("Settings", (), parts, free, rolled, t)
}

/// The place in the bar, its content `free` of what lies about it.
pub(crate) fn settings<S: 'static>(
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let mesh = of_mesh(state).into_iter().map(|line| drawn(line, t));
    let mesh = mesh.chain([leave(state, t).boxed()]).collect();
    let does = does(state).into_iter().map(|line| drawn(line, t));
    let does = does.chain([to_says(state, t).boxed()]).collect();
    let column = (
        panel(title("Settings", t).color(t.ink)).pad(Padding::from_vh(9.px(), 4.px())),
        heading(state.here.says("This phone", "This computer"), t),
        list(who(state, t), t),
        FlexSpacer::Fixed(12.px()),
        list(does, t),
        heading("This mesh", t),
        list(mesh, t),
    );
    scroll(panel(col(0.0, column)).pad(free)).from(rolled)
}

/// What this device is called, to be changed, and its id, to be taken elsewhere.
fn who<S: 'static>(state: &State, t: &Theme) -> Vec<Any<S>> {
    let here = state.here.word();
    let name = state.name.as_ref().map(|name| {
        let word = words(name.clone(), 16.0, FontWeight::SEMI_BOLD, t).color(t.ink);
        let parts = (
            (!t.letters.large()).then(|| chip(screen(state.here), t)),
            two(word, Some(small(format!("This {here}'s name").into(), t))).flex(1.0),
            icon(PEN, t.quiet),
        );
        let to = |_: &mut S| Pressed::Rename;
        let name = row(parts, t.ink, to, t);
        name.label(format!("Change this {here}'s name")).boxed()
    });
    let id = state.id.as_ref().map(|id| {
        let copy = Wish::CopyId(id.clone());
        let id = words(told_apart(&[id]).remove(0), 16.0, FontWeight::SEMI_BOLD, t).color(t.ink);
        let round = |art, does, wish| {
            let spoken = format!("{does} this {here}'s id");
            round(art, spoken, Pressed::Wish(wish), t.chip, t)
        };
        let share = || round(art::EXPORT, "Share", Wish::ShareId);
        let parts = (
            (!t.letters.large()).then(|| chip(NUMBER, t)),
            two(id, Some(small(format!("This {here}'s id").into(), t))).flex(1.0),
            round(COPY, "Copy", copy),
            state.here.can().share.then(share),
        );
        let pad = Padding {
            left: 18.px(),
            ..Padding::from_vh(10.px(), 14.px())
        };
        panel(flex_row(parts).gap(t.space.m)).pad(pad).boxed()
    });
    [name, id].into_iter().flatten().collect()
}

/// One thing about this device, or its part in the mesh.
pub(crate) struct Line {
    pub(crate) art: art::Art,
    pub(crate) word: &'static str,
    /// What there is to say of it, line by line, and whether the last of them is well.
    pub(crate) says: Vec<ArcStr>,
    pub(crate) well: bool,
    pub(crate) does: Does,
}

/// What can be done to one.
pub(crate) enum Does {
    Nothing,
    /// It is a switch, and on or not; pressed, this.
    Switch(bool, Wish),
    /// The key is copied to a file.
    Copy,
}

/// What this device holds and does in the mesh.
pub(crate) fn does(state: &State) -> Vec<Line> {
    let line = |art, word, says, does| Line {
        art,
        word,
        says,
        well: true,
        does,
    };
    let held = state.held.map(|held| match held.objects {
        0 => "Nothing yet".into(),
        _ => holds(held).into(),
    });
    let held = held.map(|much| line(HOLDS, "What it holds", vec![much], Does::Nothing));
    let keeps = Does::Switch(state.keeps, Wish::KeepRunning(!state.keeps));
    let keeps =
        (state.stays()).map(|says| line(art::PULSE, "Keep running", vec![says.into()], keeps));
    let starts = state.starts.map(|on| {
        let says = "Your apps are there after a restart".into();
        let does = Does::Switch(on, Wish::StartWith(!on));
        line(POWER, "Start with the computer", vec![says], does)
    });
    let relay = state.relay.as_ref().map(|relay| {
        let says = Some(plain(&relay.says)).filter(|says| !says.is_empty());
        let says = [relay.host.clone()].into_iter().chain(says).collect();
        Line {
            well: relay.well,
            ..line(art::MAST, "Relay", says, Does::Nothing)
        }
    });
    [held, keeps, starts, relay].into_iter().flatten().collect()
}

/// The mesh it is in, and the owner's key to that if it is here.
pub(crate) fn of_mesh(state: &State) -> Vec<Line> {
    let id = match &state.mesh {
        Standing::In(id) => grouped(id, 16),
        _ => String::new(),
    };
    let line = |art, word, says, well, does| Line {
        art,
        word,
        says: vec![says],
        well,
        does,
    };
    let key = state.key_says();
    let key = key.map(|(says, well)| line(KEY, "Your key", says, well, Does::Copy));
    let id = line(art::MESH, "Its id", id.into(), true, Does::Nothing);
    [id].into_iter().chain(key).collect()
}

/// One of them.
fn drawn<S: 'static>(line: Line, t: &Theme) -> Any<S> {
    let last = line.says.len() - 1;
    let says = line.says.into_iter().enumerate().map(|(n, says)| {
        let ink = if n < last || line.well {
            t.quiet
        } else {
            t.warn
        };
        words(says, 14.0, FontWeight::NORMAL, t).color(ink)
    });
    let says = flex_col(says.collect::<Vec<_>>())
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .gap(0.px());
    let word = words(line.word, 16.0, FontWeight::MEDIUM, t).color(t.ink);
    let both = (chip(line.art, t), two(word, Some(says)).flex(1.0));
    let still = |both| panel(flex_row(both).gap(t.space.m)).pad(Padding::from_vh(10.px(), 18.px()));
    match line.does {
        Does::Nothing => still(both).boxed(),
        Does::Switch(on, wish) => {
            let to = move |_: &mut S| Pressed::Wish(wish.clone());
            row((both, knob(on, t)), t.ink, to, t).on(on).boxed()
        }
        Does::Copy => {
            let copies = pill("Save a copy", t.ink, Pressed::Wish(Wish::SaveKey), t);
            let copies = panel(flex_row((copies, FlexSpacer::Flex(1.0)))).pad(Padding {
                bottom: 14.px(),
                ..Padding::horizontal(18.px())
            });
            col(0.0, (still(both), copies)).boxed()
        }
    }
}

/// The way to what the box says.
fn to_says<S: 'static>(state: &State, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let name = words("What the box says", 16.0, FontWeight::MEDIUM, t).color(t.ink);
    let under = match state.here.can().share {
        true => "Its last lines, to read or share",
        false => "Its last lines",
    };
    let under = small(under.into(), t);
    let both = two(name, Some(under)).flex(1.0);
    let parts = (chip(art::PAGE, t), both, icon(art::MORE, t.quiet));
    row(parts, t.ink, |_: &mut S| Pressed::Says, t)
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
    let lies = Tint::new(t.chip, ink);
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
