//! An app of the device's own: its card below the mesh's apps, and the bar beside it while it is on the screen.

use look::{Theme, Tint, art, button, letter, panel, press, scroll, two, words};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::{Alignment, FontWeight, LineHeight};
use masonry::properties::types::MainAxisAlignment;
use masonry::properties::{LineBreaking, Padding};
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use crate::apps::coloured;
use crate::badge::{badge, made_of};
use crate::desk::{self, framed, whole};
use crate::layout::{Beside, Room};
use crate::parts::{Any, CORNERS, POP, Pressed, calm, col, full, ill, pill, plain, round, rounded};
use crate::state::{From, Here, Own, Place, State, WORKBENCH, Wish};

/// How high the bar beside it is, in logical pixels, below the system's own.
pub const BAR: f64 = 64.0;

/// Its card, and over it why it is not on the screen, where that was not the owner's doing. The workbench's `leads` to what
/// there is behind it.
pub(crate) fn card<S: 'static>(
    own: &Own,
    state: &State,
    leads: bool,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let on = state.here;
    let bench = *own.id == *WORKBENCH && state.devenvs.is_some();
    let name = words(own.name.clone(), 28.0, FontWeight::EXTRA_BOLD, t)
        .letter_spacing(-0.8)
        .line_height(LineHeight::FontSizeRelative(1.1))
        .color(t.ink);
    let mark = badged(own, 56.px(), t);
    let top = flex_row((name.flex(1.0), (!t.letters.large()).then_some(mark))).gap(14.px());
    let coming = own.coming().filter(|_| own.parts.is_some());
    let devenv = || state.devenv_comes().filter(|_| bench && leads);
    let about = coming.or_else(devenv);
    let about = about.map_or_else(|| own.about.clone(), Into::into);
    let label = format!("{}. {about}", own.name);
    let about =
        (!about.is_empty()).then(|| words(about, 15.0, FontWeight::NORMAL, t).color(t.quiet));
    let here = |says: &str| words(says, 15.0, FontWeight::SEMI_BOLD, t).color(t.quiet);
    let here = match own.from {
        From::Offered => Either::A(here(OFFERED)),
        From::Build | From::Beside | From::Mesh => Either::A(here(here_on(on))),
        From::Coming if !own.goes() => Either::A(here(on.says(
            "Being made ready for this phone",
            "Being made ready for this computer",
        ))),
        From::Coming | From::File => {
            let id = own.id.clone();
            let remove = pill("Remove", t.quiet, Pressed::Remove(id), t);
            let remove = remove.label(format!("Remove {}", own.name));
            Either::B(flex_row((remove, FlexSpacer::Flex(1.0))).gap(0.px()))
        }
    };
    let opens = own.from != From::Coming;
    let (does, wish) = does(own);
    let wish = Pressed::Wish(wish);
    let turned = Tint::new(t.ink, t.card);
    let spoken = format!("{does} {}", own.name);
    let foot = if t.letters.large() {
        let open = button(None, does, turned, move |_: &mut S| wish.clone(), t)
            .label(spoken)
            .round(t.round.full);
        Either::A(col(12.0, (here, opens.then_some(open))))
    } else {
        let word = words(does, 16.0, FontWeight::BOLD, t).color(turned.ink);
        let pad = Padding::from_vh(14.px(), 22.px());
        let open = rounded(word, turned, pad, wish, t).label(spoken);
        Either::B(flex_row((here.flex(1.0), opens.then_some(open))).gap(12.px()))
    };
    let whole = col(18.0, (top, about, foot)).dims((Dim::Stretch, Dim::MaxContent));
    let whole = match leads && bench {
        true => Either::A(
            press(whole, t.touch(t.ink), |_: &mut S| Pressed::Bench)
                .label(label)
                .pad(Padding::all(20.px()))
                .round(t.round.card)
                .ground(t.card)
                .moves(t.motion.quick),
        ),
        false => Either::B(
            panel(whole)
                .pad(Padding::all(20.px()))
                .round(t.round.card)
                .ground(t.card),
        ),
    };
    let tells = own
        .unopened
        .as_ref()
        .map(|why| (ill(plain(why), t), FlexSpacer::Fixed(12.px())));
    col(0.0, (tells, whole))
}

/// Where one of these is.
pub(crate) fn here_on(here: Here) -> &'static str {
    here.says("On this phone", "On this computer")
}

/// Of one that is no app of the device's own, but can be one of the mesh's.
pub(crate) const OFFERED: &str = "Runs on the boxes of your mesh";

/// What its first button does, in a word.
pub(crate) fn does(own: &Own) -> (&'static str, Wish) {
    match own.from {
        From::Offered => ("Add", Wish::AddOffered(own.id.clone())),
        _ => ("Open", Wish::OpenOwn(own.id.clone())),
    }
}

/// Its mark on a square of this side.
pub(crate) fn badged<S: 'static>(
    own: &Own,
    side: Length,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let drawn = match own.from == From::Build || own.mark.is_empty() {
        true => badge(&own.id),
        // Its hash begins with its colour, too.
        false => Some((made_of(&own.mark), coloured(&own.mark, t).ground)),
    };
    match drawn {
        Some((badge, ground)) => {
            Either::A(panel(badge.dims(side)).round(t.round.chip).ground(ground))
        }
        None => {
            let tint = coloured(&own.name, t);
            let letter = letter(&own.name, side, tint.ink, t);
            Either::B(panel(letter).round(t.round.chip).ground(tint.ground))
        }
    }
}

/// The way to one more of them.
pub(crate) fn adds<S: 'static>(on: Here, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let lies = calm(t);
    let wish = |_: &mut S| Pressed::Add;
    // On one line, which the largest letters leave no room for on a narrow phone.
    let word = match t.letters.large() {
        true => "Add an app",
        false => &format!("Add an app to this {}", on.word()),
    };
    button(None, word, lies, wish, t)
        .label("Add an app")
        .round(t.round.full)
}

/// All of the window while `own` is on the screen, but for what it draws itself: that lies at [`Room::spot`].
pub(crate) fn shown<S: 'static>(own: &Own, says: &str, room: Room, t: &Theme) -> Any<S> {
    match room.beside() {
        _ if own.place == Place::Whole => whole(own, t).boxed(),
        Beside::Framed => framed(own, says, room, t).boxed(),
        beside => bar(own, says, beside == Beside::Left, room, t).boxed(),
    }
}

/// Whether it draws in a window of its own while the person is elsewhere.
pub(crate) fn is_apart(own: &Own) -> bool {
    own.place == Place::Apart
}

/// Out of it, or where it has a window of its own, away from there.
pub(crate) fn leaves(own: &Own) -> Pressed {
    match is_apart(own) {
        true => Pressed::Stay,
        false => Pressed::Wish(Wish::LeaveOwn),
    }
}

/// In the place of what draws elsewhere, in the middle: where that is, in the ground of `lies`, and what brings it back.
pub(crate) fn elsewhere<S: 'static>(
    own: &Own,
    lies: Tint,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let says = is_apart(own).then(|| {
        let says = format!("{} has a window of its own", own.name);
        let back = Pressed::Wish(Wish::PlaceOwn(Place::Inside));
        let says = words(says, 15.0, FontWeight::MEDIUM, t).color(lies.ground);
        (says, desk::button(None, "Bring it back", lies, back, t))
    });
    flex_col(says)
        .main_axis_alignment(MainAxisAlignment::Center)
        .gap(16.px())
}

/// More than so many letters are more than a line beside the way out, on a narrow phone.
const LONG: usize = 44;

/// The bar beside it, above or at its `left`: the way out, and what it says of itself, or that it hears whoever is there, in
/// its place. The rest of the window is its own.
fn bar<S: 'static>(
    own: &Own,
    says: &str,
    left: bool,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let large = t.letters.large();
    let out = round(art::BACK, "Leave", leaves(own), t.card, t);
    // Beside letters as large as those there is room for a line alone, or for the name. At a workbench the name is enough, and
    // most that it says more is a line; what is longer, such as why it does not answer, is read whole, without the name.
    // So it is where a narrow window has more buttons beside it.
    let named = room.windows || *own.id == *WORKBENCH;
    let line = if room.windows { LONG / 3 * 2 } else { LONG };
    let long = named && !own.hears && says.chars().count() > line;
    let short = named && !long;
    let breaks = if !left && (large || short) {
        LineBreaking::Clip
    } else {
        LineBreaking::WordWrap
    };
    let small = if left { 13.0 } else { 16.0 };
    let along = if left {
        Alignment::Center
    } else {
        Alignment::Start
    };
    let name = words(own.name.clone(), small, FontWeight::BOLD, t);
    let name = name.text_alignment(along).color(t.ink);
    let hears = format!("{} hears you", own.name);
    let (says, weight, ink) = if own.hears {
        (&*hears, FontWeight::BOLD, t.warn)
    } else {
        (says, FontWeight::NORMAL, t.quiet)
    };
    let line = (!says.is_empty()).then(|| {
        words(says, 13.0, weight, t)
            .text_alignment(along)
            .color(ink)
            .line_break_mode(breaks)
    });
    let deaf = || pill("Stop", t.ink, Pressed::Wish(Wish::DeafOwn), t).label("Stop listening");
    let deaf = (room.windows && own.hears).then(deaf);
    let to = |art, spoken, to| round(art, spoken, Pressed::Wish(Wish::PlaceOwn(to)), t.card, t);
    let places = (room.windows && !is_apart(own)).then(|| {
        let apart = to(POP, "Own window", Place::Apart);
        (apart, to(CORNERS, "Whole screen", Place::Whole))
    });
    let lies = full(t);
    let stage = elsewhere(own, lies, t).flex(1.0);
    let all = if left {
        // Its name is no news beside that it hears one.
        let name = (!own.hears).then_some(name);
        let parts = (out, name, line, FlexSpacer::Flex(1.0), deaf, places);
        let strip = panel(flex_col(parts).gap(8.px())).pad(Padding::all(8.px()));
        let strip = panel(scroll(strip)).dims((Length::px(room.strip()), Dim::Stretch));
        Either::A(flex_row((strip, stage)).gap(0.px()))
    } else {
        let row = match line {
            Some(line) if large || long => Either::A(line),
            line => Either::B(two(name, line)),
        };
        let row = flex_row((out, row.flex(1.0), deaf, places)).gap(12.px());
        let row = panel(row)
            .pad(Padding {
                left: 10.px(),
                right: 16.px(),
                ..Padding::ZERO
            })
            .dims((Dim::Stretch, Length::px(BAR)));
        Either::B(col(0.0, (row, stage)))
    };
    panel(all)
        .pad(room.edges(0.0))
        .ground(t.ground)
        .dims(Dim::Stretch)
}
