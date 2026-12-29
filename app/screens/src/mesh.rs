//! The mesh as this phone knows it: how it is, and its boxes.

use look::art::Shape;
use look::{Rolled, Theme, art, button, heading, icon, list, panel, scroll, title, two, words};
use masonry::layout::AsUnit;
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_row};

use crate::boxes::{one, seen};
use crate::parts::{Pressed, calm, col, start};
use crate::state::{Health, Runs, State};

/// How the mesh is.
pub(crate) struct Stands {
    /// In a line.
    pub(crate) line: String,
    /// In two or three words, where it is not well.
    pub(crate) short: String,
    pub(crate) well: bool,
}

/// How the mesh is, as far as the box has said.
pub(crate) fn stands(state: &State) -> Option<Stands> {
    let ill = |line: String, short: &str| Stands {
        line,
        short: short.to_owned(),
        well: false,
    };
    let here = state.here.word();
    match state.runs {
        Runs::Stopped(_) => {
            return Some(ill(format!("This {here}'s box has stopped"), "Stopped"));
        }
        Runs::Starting => return None,
        Runs::Running => {}
    }
    if state.members.is_empty() {
        return None;
    }
    let others = |health| {
        let all = state.members.iter().filter(|m| !m.this);
        all.filter(|m| m.health == health).count()
    };
    let (up, away) = (others(Health::Up), others(Health::Away));
    let (down, silent) = (others(Health::Down), others(Health::Suspect));
    let boxes = |n: usize| match n {
        1 => "1 box".to_owned(),
        n => format!("{n} boxes"),
    };
    Some(match (down, silent) {
        (0, 0) => Stands {
            line: match (up, away) {
                (0, 0) => format!("Only this {here}"),
                (0, away) => format!("Only this {here}, {away} away"),
                (up, 0) => format!("All {} up", boxes(up + 1)),
                (up, away) => format!("{} up, {away} away", boxes(up + 1)),
            },
            short: String::new(),
            well: true,
        },
        _ if up == 0 && down + silent > 1 => ill("No other box answers".into(), "No box answers"),
        (0, silent) => {
            let s = format!("{} not answering", boxes(silent));
            ill(s, "Not answering")
        }
        (down, 0) => ill(format!("{} down", boxes(down)), &format!("{down} down")),
        (down, silent) => {
            let line = format!("{} down, {silent} not answering", boxes(down));
            ill(line, &format!("{down} down"))
        }
    })
}

/// It is not as it should be.
const MIND: art::Art = art::Art::on(24.0, Some(2.6), &[Shape::Path("M12 5v8.6M12 18.6v0")]);

/// The screen, its content `free` of what lies about it.
pub(crate) fn mesh<S: 'static>(
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let boxes: Vec<_> = seen(state).iter().map(|seen| one(seen, state, t)).collect();
    let starts = matches!(state.runs, Runs::Stopped(_))
        .then(|| (FlexSpacer::Fixed(12.px()), start(state.here, t)));
    let adds = state.here.can().admits.then(|| {
        let adds = button(
            None,
            "Add a device",
            calm(t),
            |_: &mut S| Pressed::Device,
            t,
        );
        (FlexSpacer::Fixed(20.px()), adds.round(t.round.full))
    });
    let column = (
        panel(title("Mesh", t).color(t.ink)).pad(Padding::from_vh(9.px(), 4.px())),
        stands(state).map(|stands| (FlexSpacer::Fixed(8.px()), is(&stands, state, t))),
        starts,
        heading("Boxes", t),
        list(boxes, t),
        adds,
    );
    scroll(panel(col(0.0, column)).pad(free)).from(rolled)
}

/// What is on this device alone.
pub(crate) fn only<S: 'static>(
    state: &State,
    t: &Theme,
) -> Option<impl WidgetView<S, Pressed> + use<S>> {
    let only = state.held.map_or(0, |held| held.only_here);
    let here = state.here.word();
    let says = match only {
        0 => return None,
        1 => format!("1 object is only on this {here}"),
        n => format!("{n} objects are only on this {here}"),
    };
    Some(words(says, 14.0, FontWeight::NORMAL, t).color(t.warn))
}

/// How it is, told apart by its drawing as well as by its colour; and under it what is on this
/// phone alone.
fn is<S: 'static>(
    stands: &Stands,
    state: &State,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let (art, ground) = match stands.well {
        true => (art::TICK, t.good),
        false => (MIND, t.warn),
    };
    let mark = panel(icon(art, t.card).size(22.px()))
        .pad(Padding::all(11.px()))
        .round(t.round.full)
        .ground(ground);
    let line = words(stands.line.clone(), 20.0, FontWeight::BOLD, t).color(t.ink);
    panel(flex_row((mark, two(line, only(state, t)).flex(1.0))).gap(14.px()))
        .pad(Padding::from_vh(16.px(), 18.px()))
        .round(t.round.card)
        .ground(t.card)
}
