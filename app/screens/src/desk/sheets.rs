//! What comes over a screen: letting a device in, adding an app, leaving the mesh.

use std::borrow::Cow;

use look::{Theme, Tint, art, field, icon, panel, words};
use masonry::layout::{AsUnit, Dim};
use masonry::parley::{Alignment, FontWeight};
use masonry::peniko::Color;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, flex_col, flex_row};

use super::parts::{Any, column, ink, small, small_in, soft, titled, wide_button};
use crate::badge::Badge;
use crate::leaving::leaving;
use crate::nav::Asks;
use crate::parts::{COPY, Pressed, plain, said};
use crate::state::{Adds, Comes, Devenv, Instead, Invites, MeshApp, Own, State, WORKBENCH, Wish};

/// What is on it, drawn with [`Theme::raised`].
pub(crate) fn sheet<S: 'static>(
    asks: Asks,
    state: &State,
    typed: &str,
    removes: Option<&str>,
    t: &Theme,
) -> Any<S> {
    match asks {
        Asks::Leave | Asks::Delete => leaving(asks, state, t).boxed(),
        Asks::Add => add(t).boxed(),
        Asks::Replace => replace(state.comes.as_ref(), t).boxed(),
        Asks::Remove => {
            let mut own = state.own.iter();
            remove(own.find(|own| Some(&*own.id) == removes), t).boxed()
        }
        Asks::RemoveApp => {
            let mut apps = state.apps.iter().flatten();
            remove_app(apps.find(|app| Some(&*app.name) == removes), t).boxed()
        }
        Asks::RemoveDevenv => remove_devenv(removes, t).boxed(),
        Asks::Work => work(t).boxed(),
        Asks::Name => name(typed, t).boxed(),
        Asks::Device => device(&state.invites, t).boxed(),
    }
}

/// Two buttons beside each other, as wide as both can be.
fn both<S: 'static>(
    (one, one_to): (&'static str, Pressed),
    (other_art, other, other_to): (Option<art::Art>, &'static str, Pressed),
    t: &Theme,
) -> Any<S> {
    flex_row((
        wide_button(None, one, soft(t), one_to, t).flex(1.0),
        wide_button(other_art, other, ink(t), other_to, t).flex(1.0),
    ))
    .gap(10.px())
    .boxed()
}

fn add<S: 'static>(t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let drop = flex_col((
        icon(art::FILE, t.quiet).size(34.px()),
        words(
            "Drop a .wasm file anywhere in this window",
            15.0,
            FontWeight::MEDIUM,
            t,
        )
        .text_alignment(Alignment::Center)
        .color(t.ink),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Center)
    .gap(12.px());
    let drop = panel(drop)
        .pad(Padding::from_vh(38.px(), 20.px()))
        .round(24.px())
        .edge(t.quiet)
        .dims((Dim::Stretch, Dim::MaxContent));
    column(
        vec![
            titled("Add an app", 28.0, t).boxed(),
            drop.boxed(),
            both(
                ("Back", Pressed::Stay),
                (None, "Choose a file", Pressed::Wish(Wish::AddOwn)),
                t,
            ),
        ],
        16.0,
    )
}

fn replace<S: 'static>(comes: Option<&Comes>, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    // It is gone in a moment.
    let Some(comes) = comes else {
        return column(Vec::new(), 16.0);
    };
    let (says, tight) = comes.says();
    let adds = |adds| Pressed::Wish(Wish::Adds(adds));
    let another = wide_button(None, "Add as another", soft(t), adds(Adds::Another), t);
    let mut parts = vec![
        titled(comes.asks(), 28.0, t).boxed(),
        small(says, t).boxed(),
    ];
    parts.extend(tight.map(|why| small_in(why, t.warn, t).boxed()));
    parts.extend((comes.instead == Instead::Own).then(|| another.boxed()));
    parts.push(both(
        ("Back", Pressed::Stay),
        (None, comes.yes(), adds(Adds::Instead)),
        t,
    ));
    column(parts, 16.0)
}

/// Whether a development environment of the workbench is to go.
fn remove_devenv<S: 'static>(
    name: Option<&str>,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let name = name.unwrap_or_default();
    let (asks, says) = Devenv::leaves(name);
    let to = Pressed::Wish(Wish::RemoveDevenv(name.into()));
    column(
        vec![
            titled(asks, 28.0, t).boxed(),
            small(says, t).boxed(),
            both(("Back", Pressed::Stay), (None, "Remove", to), t),
        ],
        16.0,
    )
}

fn remove<S: 'static>(own: Option<&Own>, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let (name, to) = match own {
        Some(own) => (&*own.name, Pressed::Wish(Wish::RemoveOwn(own.id.clone()))),
        None => ("it", Pressed::Stay),
    };
    let works = own.is_some_and(|own| *own.id == *WORKBENCH);
    let says = match works {
        true => {
            "What runs there ends. What you worked on stays: another workbench finds it, or you delete it later."
        }
        false => "What it remembers goes with it. To have it again, add its file again.",
    };
    let grave = Tint {
        ink: t.grave,
        ..soft(t)
    };
    let all = Pressed::Wish(Wish::RemoveWork);
    let all = wide_button(None, "Remove, and delete all that is in it", grave, all, t);
    let mut parts = vec![
        titled(format!("Remove {name}?"), 28.0, t).boxed(),
        small(says, t).boxed(),
    ];
    parts.extend(works.then(|| all.boxed()));
    parts.push(both(("Back", Pressed::Stay), (None, "Remove", to), t));
    column(parts, 16.0)
}

/// The same of one of the mesh's.
fn remove_app<S: 'static>(
    app: Option<&MeshApp>,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let (name, to) = match app {
        Some(app) => (
            crate::apps::titled(app),
            Pressed::Wish(Wish::RemoveApp(app.name.clone())),
        ),
        None => ("it".to_owned(), Pressed::Stay),
    };
    let says =
        "It stops on every box. What it has kept stays in your mesh, for an app of its name.";
    column(
        vec![
            titled(format!("Remove {name}?"), 28.0, t).boxed(),
            small(says, t).boxed(),
            both(("Back", Pressed::Stay), (None, "Remove", to), t),
        ],
        16.0,
    )
}

/// Asked once, and so it says what goes and what does not.
fn work<S: 'static>(t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let says = "Your projects and files, the workbench's settings and environments and its sign-in go for good. No other device has a copy. What you put into your mesh from there stays.";
    let delete = wide_button(None, "Delete", t.stop, Pressed::Wish(Wish::RemoveWork), t);
    let stay = wide_button(None, "Back", soft(t), Pressed::Stay, t);
    column(
        vec![
            titled("Delete all you worked on?", 28.0, t).boxed(),
            small(says, t).boxed(),
            flex_row((stay.flex(1.0), delete.flex(1.0)))
                .gap(10.px())
                .boxed(),
        ],
        16.0,
    )
}

/// By no name at all, it is called as its system calls it.
fn name<S: 'static>(typed: &str, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let named = |name: &str| Pressed::Wish(Wish::Name(name.trim().into()));
    column(
        vec![
            titled("Name this computer", 28.0, t).boxed(),
            small("Your other devices show it by this name.", t).boxed(),
            field(
                typed.to_owned(),
                |_: &mut S, typed| Pressed::Typed(typed),
                move |_: &mut S, typed| named(&typed),
                t,
            )
            .boxed(),
            both(("Back", Pressed::Stay), (None, "Save", named(typed)), t),
        ],
        16.0,
    )
}

fn device<S: 'static>(invites: &Invites, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let title = |word: &'static str| titled(word, 28.0, t).boxed();
    let back = || wide_button(None, "Back", soft(t), Pressed::Stay, t).boxed();
    let parts = match invites {
        Invites::No | Invites::Making => vec![
            title("Add a device"),
            small("Getting a code", t).boxed(),
            back(),
        ],
        Invites::Failed(why) => {
            let lies = Tint {
                ground: t.card,
                ink: t.warn,
            };
            vec![
                title("Add a device"),
                said(plain(why), lies, t).boxed(),
                back(),
            ]
        }
        Invites::NoKey => vec![
            title("Add a device"),
            small(
                "This needs your key, and that is not on this computer. Open its file to get a code.",
                t,
            )
            .boxed(),
            both(
                ("Back", Pressed::Stay),
                (None, "Open my key file", Pressed::Wish(Wish::OpenKey)),
                t,
            ),
        ],
        Invites::Code(code) => {
            let shown = panel(qr(code).dims(232.px()))
                .pad(Padding::all(18.px()))
                .round(24.px())
                .ground(Color::WHITE);
            let shown = flex_col(shown).cross_axis_alignment(CrossAxisAlignment::Center);
            vec![
                title("Add a device"),
                small(
                    "Scan it with Bramble on a phone, or copy it to a computer.",
                    t,
                )
                .boxed(),
                shown.boxed(),
                both(
                    ("Back", Pressed::Stay),
                    (Some(COPY), "Copy the code", Pressed::Wish(Wish::CopyCode)),
                    t,
                ),
            ]
        }
        Invites::Asks(shows) => vec![
            title("Add this device?"),
            words(shows.clone(), 38.0, FontWeight::NORMAL, t)
                .letter_spacing(0.76)
                .color(t.ink)
                .boxed(),
            small("Check that the other screen shows the same.", t).boxed(),
            both(
                ("No", Pressed::Wish(Wish::Admit(false))),
                (None, "Add", Pressed::Wish(Wish::Admit(true))),
                t,
            ),
        ],
    };
    column(parts, 16.0)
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
