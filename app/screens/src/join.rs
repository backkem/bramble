//! The way into a mesh in a narrow window: what another screen shows scanned or taken from the clipboard, or the owner's key
//! from a file, or a mesh of its own.

use look::{Doing, Rolled, Theme, Tint, art, button, panel, scroll, status, words};
use masonry::core::ArcStr;
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::{FontWeight, LineHeight};
use masonry::properties::Padding;
use masonry::properties::types::MainAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::{Either, OneOf3};
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_row, zstack};

use crate::parts::{Pressed, SCAN, calm, col, full, plain, round, said, soft, stopped};
use crate::room::room;
use crate::sprig::sprig;
use crate::state::{Here, Runs, Standing, State, Step, Wish};

/// The screen, its content `free` of what lies about it. Until it is known whether the box is in a mesh, it
/// asks for nothing.
pub(crate) fn join<S: 'static>(
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let head = {
        let (word, doing) = match (&state.mesh, &state.runs) {
            // The box starts again on the way, which is part of it.
            (Standing::Joining(_), _) => ("Joining", Doing::Nothing),
            (_, Runs::Starting) => ("Starting", Doing::Nothing),
            (_, Runs::Running) => ("Running", Doing::Well),
            (_, Runs::Stopped(_)) => ("Stopped", Doing::Ill),
        };
        let at_rest = !matches!(state.mesh, Standing::Unknown | Standing::Joining(_));
        head(word, doing, at_rest, t)
    };

    let known = state.mesh != Standing::Unknown;
    let text = known.then(|| match &state.mesh {
        Standing::Joining(step) => Either::A(way(step.seen(state.here), t)),
        _ => Either::B(large("Join\nyour mesh".into(), way_in(state.here), t)),
    });
    let room = |px: Length| FlexSpacer::Fixed(px);
    // What is new is in sight: where there is no room for all, what is above goes out of
    // it (`Rolled::to_end`).
    let told = told(state, t).map(|(text, tint)| said(plain(text), tint, t));
    let allow = (state.mesh == Standing::NoCamera).then(|| {
        let allow = |_: &mut S| Pressed::Wish(Wish::Allow);
        button(None, ALLOW, calm(t), allow, t)
    });
    let gap = known.then(|| room(28.px()));
    let stopped = stopped(state, t).filter(|_| !matches!(state.mesh, Standing::Joining(_)));
    let near = col(12.0, (stopped, told, allow));
    let middle = col(0.0, (sprig(t.night).flex(1.0), text, gap, near));

    // Always there, whatever is scrolled.
    let foot = known.then(|| foot(state, t));
    let gap = room(12.px());
    let middle = scroll(middle).from(rolled).flex(1.0);
    panel(col(0.0, (head, middle, gap, foot))).pad(free)
}

/// What came of the last way in that was taken, and the colours it is said in.
pub(crate) fn told<'a>(state: &'a State, t: &Theme) -> Option<(&'a str, Tint)> {
    match (&state.runs, &state.mesh) {
        (Runs::Stopped(_), _) => None,
        (_, Standing::Refused(why)) => Some((why, t.ask)),
        (_, Standing::NoCamera) => Some((NO_CAMERA, t.ask)),
        (_, Standing::Entering(Some(how))) => Some((how, calm(t))),
        _ => None,
    }
}

/// What lets one in, and where it is had.
pub(crate) fn way_in(here: Here) -> &'static str {
    match here.can().scan {
        true => "On your computer choose Add a device, then scan the code it shows.",
        false => "On a screen that is in it, choose Add a device and copy the code.",
    }
}

/// What there is to press for it, the first first.
pub(crate) fn ways_in(here: Here) -> &'static [(&'static str, Wish)] {
    match here.can().scan {
        true => &[
            ("Scan a code", Wish::Scan),
            ("Enter from clipboard", Wish::Enter),
        ],
        false => &[
            ("Enter from clipboard", Wish::Enter),
            ("Open my key file", Wish::OpenKey),
            ("Start a new mesh", Wish::NewMesh),
        ],
    }
}

/// The top of the screens on the way in: whose they are, what is going on, and at rest the way to the
/// settings. It is as high without that, so that what is under it is where it was.
pub(crate) fn head<S: 'static>(
    word: &'static str,
    doing: Doing,
    at_rest: bool,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    flex_row((
        words("Bramble", 15.0, FontWeight::SEMI_BOLD, t)
            .color(t.quiet)
            .flex(1.0),
        status(word.into(), doing, t),
        match at_rest {
            true => Either::A(round(
                art::SLIDERS,
                "Settings",
                Pressed::Settings,
                t.card,
                t,
            )),
            false => Either::B(panel(flex_row(())).dims((0.px(), 50.px()))),
        },
    ))
    .gap(t.space.s)
}

/// What leads to where the camera is allowed.
pub(crate) const ALLOW: &str = "The system's settings";
const NO_CAMERA: &str = "Bramble can't use the camera. Allow it in the system's settings, or copy the code and \
                         enter it from the clipboard.";

/// What the screen is about, large, and what there is to say of it.
pub(crate) fn large<S: 'static>(
    title: ArcStr,
    about: &'static str,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let title = words(title, 54.0, FontWeight::BLACK, t)
        .letter_spacing(-2.4)
        .line_height(LineHeight::FontSizeRelative(1.0))
        .color(t.ink);
    let about = words(about, 18.0, FontWeight::NORMAL, t).color(t.quiet);
    col(14.0, (title, about))
}

/// What the large words and those under them are at a step of the way by a code.
fn at_step(step: &Step) -> (ArcStr, &'static str) {
    let (title, about) = match step {
        Step::Asks => ("Nearby\ndevices", NEARBY),
        Step::Ready => ("Getting\nready", "The code is good."),
        Step::Calls => ("Calling", "Keep the code open on the other screen."),
        Step::Check(code) => {
            let about = "Check that the other screen shows the same, then choose Add there.";
            return (code.to_string().into(), about);
        }
        Step::Enters => ("Joining", "The other screen said yes."),
    };
    (title.into(), about)
}

/// What is asked for on the way, where the system asks.
pub(crate) const NEARBY: &str = "Allow this so the phone can reach your computer over Wi-Fi.";

/// How far the way by a code is. The title's first line is where it is at every step, and so is what lies
/// above it: only the words change.
fn way<S: 'static>(step: &Step, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let words = |step: &Step| {
        let (title, about) = at_step(step);
        match step {
            Step::Check(_) => Either::A(check(title, about, t)),
            _ => Either::B(large(title, about, t)),
        }
    };
    // Characters of a usual width: a step's own may be wider, and then has its own room.
    let most = zstack((
        words(&Step::Asks),
        words(&Step::Ready),
        words(&Step::Calls),
        words(&Step::Check("0000 0000".into())),
        words(&Step::Enters),
    ));
    room(words(step), most)
}

/// The characters both screens show, to be read across a room.
fn check<S: 'static>(
    code: ArcStr,
    about: &'static str,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let code = words(code, 56.0, FontWeight::BLACK, t)
        .letter_spacing(1.0)
        // As high as a line of the title in its place.
        .line_height(LineHeight::FontSizeRelative(54.0 / 56.0))
        .color(t.ink);
    let about = words(about, 18.0, FontWeight::NORMAL, t).color(t.quiet);
    col(14.0, (code, about))
}

/// What there is to press, or that it was pressed and is waited for.
fn foot<S: 'static>(state: &State, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    match &state.mesh {
        Standing::Entering(_) => {
            let word = words("Entering", 16.0, FontWeight::SEMI_BOLD, t).color(t.ink);
            OneOf3::A(
                panel(flex_row(word).main_axis_alignment(MainAxisAlignment::Center))
                    .pad(Padding::from_vh(18.px(), 12.px()))
                    .round(t.round.bar)
                    .ground(t.chip)
                    .dims((Dim::Stretch, Dim::MaxContent)),
            )
        }
        Standing::Joining(_) => OneOf3::B(stop(t)),
        _ => {
            let ways = ways_in(state.here).iter().enumerate();
            let ways = ways.map(|(n, (word, wish))| {
                let scan = *wish == Wish::Scan && !t.letters.large();
                let lies = if n == 0 { full(t) } else { soft(t) };
                let to = |_: &mut S| Pressed::Wish(wish.clone());
                button(scan.then_some(SCAN), word, lies, to, t)
            });
            OneOf3::C(col(t.space.s.get(), ways.collect::<Vec<_>>()))
        }
    }
}

/// Leaves the way by a code.
pub(crate) fn stop<S: 'static>(t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    button(None, "Stop", soft(t), |_: &mut S| Pressed::Back, t)
}
