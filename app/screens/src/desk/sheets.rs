//! What comes over a screen: letting a device in, adding an app, leaving the mesh.

use std::borrow::Cow;

use look::{Theme, Tint, art, field, icon, panel, words};
use masonry::core::ArcStr;
use masonry::layout::{AsUnit, Dim};
use masonry::parley::{Alignment, FontWeight};
use masonry::peniko::Color;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, flex_col, flex_row};

use super::parts::{column, small, small_in, titled, wide_button};
use crate::badge::Badge;
use crate::leaving::leaving;
use crate::nav::Asks;
use crate::parts::{Any, COPY, Pressed, full, ill, plain, soft};
use crate::state::{Adds, Comes, Devenv, Instead, Invites, State, WORKBENCH, Wish};

/// What is on it, drawn with [`Theme::raised`].
pub(crate) fn sheet<S: 'static>(
    asks: Asks,
    state: &State,
    typed: &str,
    removes: Option<&str>,
    t: &Theme,
) -> Any<S> {
    let id = removes.unwrap_or_default();
    match asks {
        Asks::Leave | Asks::Delete => leaving(asks, state, t).boxed(),
        Asks::Add => add(t),
        // It is gone in a moment.
        Asks::Replace => (state.comes.as_ref()).map_or_else(
            || column(Vec::new(), 16.0).boxed(),
            |comes| replace(comes, t),
        ),
        Asks::Remove => {
            let own = state.own.iter().find(|own| *own.id == *id);
            let to = Pressed::Wish(Wish::RemoveOwn(id.into()));
            let title = format!("Remove {}?", own.map_or("it", |own| &*own.name));
            if id != WORKBENCH {
                let says = "What it remembers goes with it. To have it again, add its file again.";
                return says_yes(title, says, "Remove", to, t);
            }
            let grave = Tint::new(t.chip, t.grave);
            let all = Pressed::Wish(Wish::RemoveWork);
            let all = wide_button(None, "Remove, and delete all that is in it", grave, all, t);
            let says = "What runs there ends. What you worked on stays: another workbench finds it, or you delete it later.";
            let parts = vec![
                small(says, t).boxed(),
                all.boxed(),
                or_back("Remove", to, t),
            ];
            asked(title, parts, t)
        }
        Asks::RemoveApp => {
            let mut apps = state.apps.iter().flatten();
            let app = apps.find(|app| *app.name == *id);
            let name = app.map_or_else(|| "it".to_owned(), crate::apps::titled);
            let says = "It stops on every box. What it has kept stays in your mesh, for an app of its name.";
            let to = Pressed::Wish(Wish::RemoveApp(id.into()));
            says_yes(format!("Remove {name}?"), says, "Remove", to, t)
        }
        Asks::RemoveDevenv => {
            let (title, says) = Devenv::leaves(id);
            let to = Pressed::Wish(Wish::RemoveDevenv(id.into()));
            says_yes(title, says, "Remove", to, t)
        }
        // Asked once, and so it says what goes and what does not.
        Asks::Work => {
            let says = "Your projects and files, the workbench's settings and environments and its sign-in go for good. No other device has a copy. What you put into your mesh from there stays.";
            let deletes = (None, "Delete", Pressed::Wish(Wish::RemoveWork));
            let both = both(("Back", Pressed::Stay), deletes, t.stop, t);
            asked(
                "Delete all you worked on?",
                vec![small(says, t).boxed(), both],
                t,
            )
        }
        Asks::Name => name(typed, t),
        Asks::Device => device(&state.invites, t),
    }
}

/// What is asked, and under it these.
fn asked<S: 'static>(title: impl Into<ArcStr>, parts: Vec<Any<S>>, t: &Theme) -> Any<S> {
    let title = titled(title, 28.0, t).boxed();
    column([title].into_iter().chain(parts).collect(), 16.0).boxed()
}

/// The same with a line about it, and a Yes in this word.
fn says_yes<S: 'static>(
    title: impl Into<ArcStr>,
    says: impl Into<ArcStr>,
    yes: &'static str,
    to: Pressed,
    t: &Theme,
) -> Any<S> {
    asked(title, vec![small(says, t).boxed(), or_back(yes, to, t)], t)
}

/// Two buttons beside each other, as wide as both can be, the other in this `tint`.
fn both<S: 'static>(
    (one, one_to): (&'static str, Pressed),
    (other_art, other, other_to): (Option<art::Art>, &'static str, Pressed),
    tint: Tint,
    t: &Theme,
) -> Any<S> {
    flex_row((
        wide_button(None, one, soft(t), one_to, t).flex(1.0),
        wide_button(other_art, other, tint, other_to, t).flex(1.0),
    ))
    .gap(10.px())
    .boxed()
}

/// This, or back.
fn or_back<S: 'static>(yes: &'static str, to: Pressed, t: &Theme) -> Any<S> {
    both(("Back", Pressed::Stay), (None, yes, to), full(t), t)
}

fn add<S: 'static>(t: &Theme) -> Any<S> {
    let says = "Drop a .wasm file anywhere in this window";
    let says = words(says, 15.0, FontWeight::MEDIUM, t)
        .text_alignment(Alignment::Center)
        .color(t.ink);
    let drop = flex_col((icon(art::FILE, t.quiet).size(34.px()), says))
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .gap(12.px());
    let drop = panel(drop)
        .pad(Padding::from_vh(38.px(), 20.px()))
        .round(24.px())
        .edge(t.quiet)
        .dims((Dim::Stretch, Dim::MaxContent));
    let choose = or_back("Choose a file", Pressed::Wish(Wish::AddOwn), t);
    asked("Add an app", vec![drop.boxed(), choose], t)
}

fn replace<S: 'static>(comes: &Comes, t: &Theme) -> Any<S> {
    let (says, tight) = comes.says();
    let adds = |adds| Pressed::Wish(Wish::Adds(adds));
    let another = wide_button(None, "Add as another", soft(t), adds(Adds::Another), t);
    let mut parts = vec![small(says, t).boxed()];
    parts.extend(tight.map(|why| small_in(why, t.warn, t).boxed()));
    parts.extend((comes.instead == Instead::Own).then(|| another.boxed()));
    parts.push(or_back(comes.yes(), adds(Adds::Instead), t));
    asked(comes.asks(), parts, t)
}

/// By no name at all, it is called as its system calls it.
fn name<S: 'static>(typed: &str, t: &Theme) -> Any<S> {
    let named = |name: &str| Pressed::Wish(Wish::Name(name.trim().into()));
    let field = field(
        typed.to_owned(),
        |_: &mut S, typed| Pressed::Typed(typed),
        move |_: &mut S, typed| named(&typed),
        t,
    );
    let says = small("Your other devices show it by this name.", t).boxed();
    let parts = vec![says, field.boxed(), or_back("Save", named(typed), t)];
    asked("Name this computer", parts, t)
}

fn device<S: 'static>(invites: &Invites, t: &Theme) -> Any<S> {
    let adds = |parts| asked("Add a device", parts, t);
    let back = || wide_button(None, "Back", soft(t), Pressed::Stay, t).boxed();
    match invites {
        Invites::No | Invites::Making => adds(vec![small("Getting a code", t).boxed(), back()]),
        Invites::Failed(why) => adds(vec![ill(plain(why), t).boxed(), back()]),
        Invites::NoKey => {
            let says = "This needs your key, and that is not on this computer. Open its file to get a code.";
            let opens = or_back("Open my key file", Pressed::Wish(Wish::OpenKey), t);
            adds(vec![small(says, t).boxed(), opens])
        }
        Invites::Code(code) => {
            let shown = panel(qr(code).dims(232.px()))
                .pad(Padding::all(18.px()))
                .round(24.px())
                .ground(Color::WHITE);
            let shown = flex_col(shown).cross_axis_alignment(CrossAxisAlignment::Center);
            let says = "Scan it with Bramble on a phone, or copy it to a computer.";
            let copies = (Some(COPY), "Copy the code", Pressed::Wish(Wish::CopyCode));
            let both = both(("Back", Pressed::Stay), copies, full(t), t);
            adds(vec![small(says, t).boxed(), shown.boxed(), both])
        }
        Invites::Asks(shows) => {
            let shows = words(shows.clone(), 38.0, FontWeight::NORMAL, t)
                .letter_spacing(0.76)
                .color(t.ink);
            let says = small("Check that the other screen shows the same.", t);
            let admits = |yes| Pressed::Wish(Wish::Admit(yes));
            let both = both(
                ("No", admits(false)),
                (None, "Add", admits(true)),
                full(t),
                t,
            );
            asked(
                "Add this device?",
                vec![shows.boxed(), says.boxed(), both],
                t,
            )
        }
    }
}

/// `text` as a QR code, black on nothing; nothing where it is too long for one.
fn qr(text: &str) -> Badge {
    let code = bramble_qr::encode(text).ok();
    let size = code.as_ref().map_or(1, |code| i32::from(code.size()));
    let mut path = String::new();
    for y in 0..size {
        let mut x = 0;
        while x < size {
            let dark = |x| x < size && code.as_ref().is_some_and(|code| code.dark(x, y));
            let from = x;
            while dark(x) {
                x += 1;
            }
            if x > from {
                path += &format!("M{from} {y}h{long}v1h-{long}z", long = x - from);
            }
            x += 1;
        }
    }
    Badge {
        side: f64::from(size),
        path: Cow::Owned(path),
        colour: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use masonry::kurbo::{BezPath, Shape as _};

    #[test]
    fn a_code_is_drawn_as_it_is() {
        let text = "BRAMBLE-JOIN-TEST";
        let (drawn, code) = (qr(text), bramble_qr::encode(text).unwrap());
        let dark = (0..i32::from(code.size()))
            .flat_map(|y| (0..i32::from(code.size())).map(move |x| (x, y)))
            .filter(|(x, y)| code.dark(*x, *y))
            .count();
        let path = BezPath::from_svg(&drawn.path).unwrap();
        assert_eq!(path.area().abs() as usize, dark);
    }
}
