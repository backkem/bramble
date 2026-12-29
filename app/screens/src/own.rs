//! An app of the phone's own: its card below the mesh's apps, and the bar beside it while it is on the screen.

use look::{Theme, Tint, art, button, letter, panel, press, two, words};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::{FontWeight, LineHeight};
use masonry::properties::types::CrossAxisAlignment;
use masonry::properties::{LineBreaking, Padding};
use oxidroid_xilem::Insets;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use crate::apps::coloured;
use crate::badge::{badge, made_of};
use crate::parts::{Pressed, plain, round, said};
use crate::state::{From, Here, Own, State, WORKBENCH, Wish};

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
    let ink = t.ink;
    let name = words(own.name.clone(), 28.0, FontWeight::EXTRA_BOLD, t)
        .letter_spacing(-0.8)
        .line_height(LineHeight::FontSizeRelative(1.1))
        .color(ink);
    let side = 56.px();
    let mark = badged(own, side, t);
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
        From::Build | From::Beside | From::Offered | From::Mesh => {
            Either::A(here(on.says("On this phone", "On this computer")))
        }
        From::Coming if !own.goes() => Either::A(here(on.says(
            "Being made ready for this phone",
            "Being made ready for this computer",
        ))),
        From::Coming | From::File => {
            let id = own.id.clone();
            let wish = move |_: &mut S| Pressed::Wish(Wish::RemoveOwn(id.clone()));
            let word = words("Remove", 15.0, FontWeight::SEMI_BOLD, t).color(t.quiet);
            let remove = press(word, t.touch(t.quiet), wish)
                .label(format!("Remove {}", own.name))
                .pad(Padding::from_vh(14.px(), 18.px()))
                .round(t.round.full)
                .ground(t.chip)
                .moves(t.motion.quick);
            Either::B(flex_row((remove, FlexSpacer::Flex(1.0))).gap(0.px()))
        }
    };
    let opens = !matches!(own.from, From::Coming | From::Offered);
    let id = own.id.clone();
    let wish = move |_: &mut S| Pressed::Wish(Wish::OpenOwn(id.clone()));
    let turned = Tint {
        ground: ink,
        ink: t.card,
    };
    let spoken = format!("Open {}", own.name);
    let foot = if t.letters.large() {
        let open = button(None, "Open", turned, wish, t)
            .label(spoken)
            .round(t.round.full);
        Either::A(
            flex_col((here, opens.then_some(open)))
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .gap(12.px()),
        )
    } else {
        let word = words("Open", 16.0, FontWeight::BOLD, t).color(turned.ink);
        let open = press(word, t.touch(turned.ink), wish)
            .label(spoken)
            .pad(Padding::from_vh(14.px(), 22.px()))
            .round(t.round.full)
            .ground(turned.ground)
            .moves(t.motion.quick);
        Either::B(flex_row((here.flex(1.0), opens.then_some(open))).gap(12.px()))
    };
    let whole = flex_col((top, about, foot))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(18.px())
        .dims((Dim::Stretch, Dim::MaxContent));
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
    let tells = own.unopened.as_ref().map(|why| {
        let lies = Tint {
            ground: t.card,
            ink: t.warn,
        };
        (said(plain(why), lies, t), FlexSpacer::Fixed(12.px()))
    });
    flex_col((tells, whole))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(0.px())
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
    let lies = Tint {
        ground: t.card,
        ink: t.ink,
    };
    let wish = |_: &mut S| Pressed::Wish(Wish::AddOwn);
    // On one line, which the largest letters leave no room for on a narrow phone.
    let word = match t.letters.large() {
        true => "Add an app",
        false => &format!("Add an app to this {}", on.word()),
    };
    button(None, word, lies, wish, t)
        .label("Add an app from a file")
        .round(t.round.full)
}

/// More than so many letters are more than a line beside the way out, on a narrow phone.
const LONG: usize = 44;

/// The bar beside it: the way out, and what it says of itself, or that it hears whoever is there, in its place. The rest of the window is its own.
pub(crate) fn bar<S: 'static>(
    own: &Own,
    says: &str,
    insets: Insets,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let out = round(art::BACK, "Leave", Pressed::Wish(Wish::LeaveOwn), t.card, t);
    // Beside letters as large as those there is room for a line alone, or for the name. At a workbench the name is enough, and
    // most that it says more is a line; what is longer, such as why it does not answer, is read whole, without the name.
    let long = *own.id == *WORKBENCH && !own.hears && says.chars().count() > LONG;
    let breaks = if t.letters.large() || (*own.id == *WORKBENCH && !long) {
        LineBreaking::Clip
    } else {
        LineBreaking::WordWrap
    };
    let name = words(own.name.clone(), 16.0, FontWeight::BOLD, t).color(t.ink);
    let hears = format!("{} hears you", own.name);
    let (says, weight, ink) = if own.hears {
        (&*hears, FontWeight::BOLD, t.warn)
    } else {
        (says, FontWeight::NORMAL, t.quiet)
    };
    let line = (!says.is_empty()).then(|| {
        words(says, 13.0, weight, t)
            .color(ink)
            .line_break_mode(breaks)
    });
    let row = match line {
        Some(line) if t.letters.large() || long => Either::A(line),
        line => Either::B(two(name, line)),
    };
    let row = flex_row((out, row.flex(1.0))).gap(12.px());
    let row = panel(row)
        .pad(Padding {
            top: Length::ZERO,
            left: Length::px(insets.left + 10.0),
            right: Length::px(insets.right + 16.0),
            bottom: Length::ZERO,
        })
        .dims((Dim::Stretch, Length::px(BAR)));
    panel(flex_col((row, FlexSpacer::Flex(1.0))).gap(0.px()))
        .pad(Padding::top(Length::px(insets.top)))
        .ground(t.ground)
        .dims(Dim::Stretch)
}
