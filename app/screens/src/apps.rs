//! The mesh's apps, each on a card in its own colour, and what there is behind one.

use look::{
    Doing, Mark, Rolled, Theme, Tint, art, button, heading, icon, letter, list, panel, press,
    scroll, status, tile, title, two, words,
};
use masonry::core::ArcStr;
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::{FontWeight, LineHeight};
use masonry::peniko::Color;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::{Either, OneOf3};
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use crate::boxes::{more, seen};
use crate::mesh::stands;
use crate::nav::Tab;
use crate::own;
use crate::parts::{Pressed, back, plain, said, stopped};
use crate::state::{Browser, Draws, From, Health, MeshApp, Replica, Runs, State, Wish};

/// The place in the bar one is at first, its content `free` of what lies about it.
pub(crate) fn apps<S: 'static>(
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let head = flex_row((title("Apps", t).color(t.ink).flex(1.0), carrier(state, t)));
    let shown = state.apps.as_deref().map(|apps| match apps {
        [] => {
            let none = words("No apps in this mesh yet", 17.0, FontWeight::MEDIUM, t);
            let place = "Add them where your mesh was started";
            let place = words(place, 15.0, FontWeight::NORMAL, t).color(t.quiet);
            let none = flex_col((none.color(t.quiet), place))
                .cross_axis_alignment(CrossAxisAlignment::Start)
                .gap(6.px());
            OneOf3::A(panel(none).pad(Padding::from_vh(20.px(), 4.px())))
        }
        [one] if !t.letters.large() => OneOf3::B(alone(one, state, t)),
        apps => {
            let cards: Vec<_> = in_order(apps).map(|app| card(app, state, t)).collect();
            OneOf3::C(
                flex_col(cards)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .gap(12.px()),
            )
        }
    });
    let stopped = stopped(state, t).map(|says| (says, FlexSpacer::Fixed(12.px())));
    let tells = match (&state.runs, &state.browser) {
        (Runs::Stopped(_), _) => None,
        (_, Browser::Shut(why)) => Some(why),
        _ => state.unopened.as_ref(),
    };
    let tells = tells.map(|why| {
        let lies = Tint {
            ground: t.card,
            ink: t.warn,
        };
        (said(plain(why), lies, t), FlexSpacer::Fixed(12.px()))
    });
    let column = flex_col((
        panel(head).pad(Padding::from_vh(8.px(), 4.px())),
        FlexSpacer::Fixed(t.space.s),
        stopped,
        tells,
        shown,
        cards(state, t),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .gap(0.px());
    scroll(panel(column).pad(free)).from(rolled)
}

/// The cards of the phone's own, set apart from the mesh's.
fn cards<S: 'static>(state: &State, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let gap = |n| if n == 0 { 32.px() } else { t.space.s };
    let own: Vec<_> = state
        .own
        .iter()
        .filter(|own| own.from != From::Mesh)
        .collect();
    let last = own.len();
    let cards = own.into_iter().enumerate();
    let cards = cards.map(|(n, app)| {
        flex_col((FlexSpacer::Fixed(gap(n)), own::card(app, state, true, t)))
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .gap(0.px())
    });
    // Below none of its own it is as far from the mesh's as they would be.
    let more = (FlexSpacer::Fixed(gap(last)), own::adds(state.here, t));
    flex_col((cards.collect::<Vec<_>>(), more))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(0.px())
}

/// By their names, so that none changes its place because another does otherwise.
pub(crate) fn in_order(apps: &[MeshApp]) -> impl Iterator<Item = &MeshApp> + use<'_> {
    let mut all: Vec<&MeshApp> = apps.iter().collect();
    all.sort_by_key(|app| &app.name);
    all.into_iter()
}

/// How the mesh is, in two or three words, and the way to it.
fn carrier<S: 'static>(state: &State, t: &Theme) -> Option<impl WidgetView<S, Pressed> + use<S>> {
    let stands = stands(state)?;
    let word = if stands.well {
        "Mesh up"
    } else {
        &stands.short
    };
    let doing = if stands.well { Doing::Well } else { Doing::Ill };
    let pill = press(
        status(word.into(), doing, t),
        t.touch(t.ink),
        |_: &mut S| Pressed::Tab(Tab::Mesh),
    );
    Some(
        pill.pad(Padding::from_vh(13.px(), 14.px()))
            .round(t.round.full)
            .ground(t.card)
            .moves(t.motion.quick),
    )
}

/// What people call an app: by the first word of where it opens, or by its name in the mesh.
pub(crate) fn titled(app: &MeshApp) -> String {
    let opens = app.opens.as_deref();
    let name = opens.and_then(|opens| opens.split('.').next());
    called(name.unwrap_or(&app.name))
}

/// A name in the mesh as people read it: `my-notes` is My notes.
pub(crate) fn called(name: &str) -> String {
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    let rest = letters.map(|c| if c == '-' { ' ' } else { c });
    first.chain(rest).collect()
}

/// Whether an app can be opened, and in a few words where it runs or why it cannot.
pub(crate) struct Stands {
    /// It can be: on this phone itself if it draws, or else in its browser.
    pub(crate) opens: bool,
    /// It can be in the browser.
    pub(crate) browses: bool,
    pub(crate) says: ArcStr,
}

/// How `app` stands.
pub(crate) fn runs(app: &MeshApp, state: &State) -> Stands {
    let ready = app.replicas.iter().filter(|r| r.ready).count();
    let alone = state.members.len() == 1;
    let boxes = match ready {
        1 if alone => format!("On this {}", state.here.word()),
        1 => "On 1 box".to_owned(),
        n => format!("On {n} boxes"),
    };
    // Those that are to run it and are there to do so.
    let starts = |r: &Replica| !r.ready && !away(r, state) && !fails(app, r, state);
    let starts = app.replicas.iter().any(starts);
    let here = state.here.word();
    let (can, says) = match (&state.runs, ready) {
        // Open starts it, or waits for it.
        _ if state.opening.as_ref() == Some(&app.name) => (true, "Opening".into()),
        (Runs::Stopped(None), _) => (true, format!("Starts this {here}'s box first")),
        (Runs::Stopped(Some(_)), _) => (false, format!("This {here}'s box has stopped")),
        (Runs::Starting, _) => (true, format!("This {here}'s box is starting")),
        (Runs::Running, 0) if app.replicas.is_empty() => (false, "Not running".into()),
        (Runs::Running, 0) if starts => (false, "Starting".into()),
        (Runs::Running, 0) if app.replicas.iter().any(|r| fails(app, r, state)) => {
            (false, "Not running".into())
        }
        (Runs::Running, 0) if app.replicas.len() == 1 => (false, "Its box is away".into()),
        (Runs::Running, 0) => (false, "Its boxes are away".into()),
        // More than there are is nothing to do about.
        (Runs::Running, _) if ready < app.wanted && app.wanted <= state.members.len() => {
            (true, format!("{boxes}, {} wanted", app.wanted))
        }
        (Runs::Running, _) => (true, boxes),
    };
    let port = state.runs != Runs::Running || state.browser == Browser::Open;
    let browses = app.opens.is_some() && can && port;
    // What is here opens as it is, whatever the mesh does.
    let answers = state.runs == Runs::Running && ready > 0;
    let (opens, says) = match app.draws {
        Draws::Here if !answers && state.opening.as_ref() != Some(&app.name) => {
            (true, "As last opened here".into())
        }
        Draws::Here => (true, says),
        _ => (browses, says),
    };
    Stands {
        opens,
        browses,
        says: says.into(),
    }
}

/// Whether it is this phone that is to run it, and it does not come to that.
pub(crate) fn fails(app: &MeshApp, replica: &Replica, state: &State) -> bool {
    let this = state.members.iter().find(|member| member.this);
    app.why.is_some() && !replica.ready && this.is_some_and(|this| this.id == replica.on)
}

/// Whether the box that is to run it does not answer.
fn away(replica: &Replica, state: &State) -> bool {
    let on = state.members.iter().find(|member| member.id == replica.on);
    on.is_some_and(|on| !on.this && matches!(on.health, Health::Down | Health::Away))
}

/// The colours of those that have none of their own, by day and by night.
const COLOURS: [[u32; 2]; 6] = [
    [0x0A6650, 0x095E4A],
    [0x5B4BC0, 0x4A3CA3],
    [0x9C3F1A, 0x8F3A18],
    [0x8A2F6B, 0x74275A],
    [0x0E6478, 0x0B5162],
    [0x4F5E19, 0x475517],
];

/// The mark of an app that has one of its own.
fn known(name: &str) -> Option<Mark> {
    match name {
        "noticeboard" | "board" => Some(Mark::Board),
        "pages" => Some(Mark::Page),
        _ => None,
    }
}

/// How an app of these is drawn: by its mark, or by its name's first letter in the colour that name gives it,
/// or the next that no other has.
fn drawn(name: &str, state: &State, t: &Theme) -> (Option<art::Art>, Tint) {
    if let Some((art, tint)) = known(name).map(|mark| mark.drawn(t)) {
        return (Some(art), tint);
    }

    let mut taken = [false; COLOURS.len()];
    let mut at = first(name);
    for app in in_order(state.apps.as_deref().unwrap_or_default()) {
        if known(&app.name).is_some() {
            continue;
        }
        if taken.iter().all(|taken| *taken) {
            taken = [false; COLOURS.len()];
        }
        let from = first(&app.name);
        let free = (from..from + COLOURS.len()).map(|i| i % COLOURS.len());
        let own = free.into_iter().find(|i| !taken[*i]).unwrap_or(from);
        taken[own] = true;
        if *app.name == *name {
            at = own;
            break;
        }
    }
    (None, tint(at, t))
}

/// The colour that a name gives, of those there are.
fn first(name: &str) -> usize {
    let letters = name.bytes();
    letters.fold(0_usize, |sum, b| (sum * 31 + usize::from(b)) % 65_521) % COLOURS.len()
}

fn tint(at: usize, t: &Theme) -> Tint {
    let [day, night] = COLOURS[at];
    let [_, r, g, b] = if t.night { night } else { day }.to_be_bytes();
    Tint {
        ground: Color::from_rgb8(r, g, b),
        ink: Color::WHITE,
    }
}

/// The colour of an app that is none of the mesh's, by its name alone.
pub(crate) fn coloured(name: &str, t: &Theme) -> Tint {
    tint(first(name), t)
}

/// An app's mark on a ground of `side`, which lies on `on` if the card has the app's own colour.
pub(crate) fn mark<S: 'static>(
    app: &MeshApp,
    side: Length,
    on: bool,
    state: &State,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let (art, tint) = drawn(&app.name, state, t);
    let ground = if on { tint.soft() } else { tint.ground };
    let lies = Tint { ground, ..tint };
    match art {
        Some(art) => Either::A(tile(art, lies, ((side.get() - 22.0) / 2.0).px(), t)),
        None => Either::B(
            panel(letter(&titled(app), side, tint.ink, t))
                .round(t.round.chip)
                .ground(ground),
        ),
    }
}

/// The colours of an app's card: its own while it can be opened, else those of any card; and those of what
/// matters less on it.
pub(crate) fn colours(app: &MeshApp, stands: &Stands, state: &State, t: &Theme) -> (Tint, Color) {
    match stands.opens {
        true => {
            let own = drawn(&app.name, state, t).1;
            (own, own.quiet())
        }
        false => {
            let ground = t.card;
            (Tint { ground, ink: t.ink }, t.quiet)
        }
    }
}

/// How it stands: in its ink where it can be opened, else as anything else does that waits.
fn standing<S: 'static>(
    stands: &Stands,
    tint: Tint,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let says = stands.says.clone();
    match stands.opens {
        true => Either::A(words(says, 15.0, FontWeight::SEMI_BOLD, t).color(tint.ink)),
        false => Either::B(status(says, Doing::Nothing, t)),
    }
}

/// The only app there is, on a card that is seen first.
fn alone<S: 'static>(
    app: &MeshApp,
    state: &State,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let stands = runs(app, state);
    let (tint, quiet) = colours(app, &stands, state, t);
    let can = stands.opens;
    let name = words(titled(app), 40.0, FontWeight::EXTRA_BOLD, t)
        .letter_spacing(-1.4)
        .line_height(LineHeight::FontSizeRelative(1.1))
        .color(tint.ink);
    let address = app.opens.as_deref().map(breaks);
    let address = address.map(|at| words(at, 16.0, FontWeight::NORMAL, t).color(quiet));
    let whole = flex_col((
        flex_row((
            mark(app, 64.px(), can, state, t),
            FlexSpacer::Flex(1.0),
            standing(&stands, tint, t),
        )),
        FlexSpacer::Fixed(48.px()),
        two(name, address),
        can.then(|| (FlexSpacer::Fixed(24.px()), open_wide(app, tint, t))),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .gap(0.px())
    .dims((Dim::Stretch, Dim::MaxContent));
    behind(whole, app, &stands, tint, t)
}

/// A card with what there is behind the app.
fn behind<S: 'static, V: WidgetView<S, Pressed>>(
    whole: V,
    app: &MeshApp,
    stands: &Stands,
    tint: Tint,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S, V> {
    let to = Pressed::App(app.name.clone());
    press(whole, t.touch(tint.ink), move |_: &mut S| to.clone())
        .label(format!("{}. {}", titled(app), stands.says))
        .pad(Padding::all(20.px()))
        .round(t.round.card)
        .ground(tint.ground)
        .moves(t.motion.quick)
}

/// An app: pressed, what there is behind it, but for Open, which opens it.
fn card<S: 'static>(
    app: &MeshApp,
    state: &State,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let large = t.letters.large();
    let stands = runs(app, state);
    let (tint, quiet) = colours(app, &stands, state, t);
    let word = words(titled(app), 28.0, FontWeight::EXTRA_BOLD, t)
        .letter_spacing(-0.8)
        .line_height(LineHeight::FontSizeRelative(1.1))
        .color(tint.ink);
    let address = app.opens.as_deref().map(breaks);
    let address = address.map(|at| words(at, 14.0, FontWeight::NORMAL, t).color(quiet));
    let top = flex_row((
        two(word, address).flex(1.0),
        (!large).then(|| mark(app, 56.px(), stands.opens, state, t)),
    ))
    .gap(14.px());
    let (can, says) = (stands.opens, standing(&stands, tint, t));
    let foot = match large {
        true => Either::A(
            flex_col((says, can.then(|| open_wide(app, tint, t))))
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .gap(12.px()),
        ),
        false => {
            let open = can.then(|| open(app, tint, t));
            Either::B(flex_row((says.flex(1.0), open)).gap(12.px()))
        }
    };
    let whole = flex_col((top, foot))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(18.px())
        .dims((Dim::Stretch, Dim::MaxContent));
    behind(whole, app, &stands, tint, t)
}

/// An address that may go on in the next line after each of its dots.
pub(crate) fn breaks(address: &str) -> ArcStr {
    address.replace('.', ".\u{200b}").into()
}

/// What is beside Open on an app that leads out of this one: into the browser.
pub(crate) fn out(app: &MeshApp) -> Option<art::Art> {
    (app.draws == Draws::No).then_some(art::OUT)
}

/// Open, as it is read out.
pub(crate) fn spoken(app: &MeshApp) -> String {
    match app.draws {
        Draws::No => browsed(app),
        _ => format!("Open {}", titled(app)),
    }
}

/// The same in the browser.
pub(crate) fn browsed(app: &MeshApp) -> String {
    format!("Open {} in your browser", titled(app))
}

/// The one word that opens an app, on its card of `tint`.
fn open<S: 'static>(app: &MeshApp, tint: Tint, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let word = words("Open", 16.0, FontWeight::BOLD, t).color(tint.ground);
    let wish = Pressed::Wish(Wish::Open(app.name.clone()));
    press(
        flex_row((word, out(app).map(|out| icon(out, tint.ground)))).gap(t.space.s),
        t.touch(tint.ground),
        move |_: &mut S| wish.clone(),
    )
    .label(spoken(app))
    .pad(Padding::from_vh(14.px(), 22.px()))
    .round(t.round.full)
    .ground(tint.ink)
    .moves(t.motion.quick)
}

/// The same, as wide as the card.
fn open_wide<S: 'static>(
    app: &MeshApp,
    tint: Tint,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let turned = Tint {
        ground: tint.ink,
        ink: tint.ground,
    };
    let wish = Pressed::Wish(Wish::Open(app.name.clone()));
    button(out(app), "Open", turned, move |_: &mut S| wish.clone(), t)
        .label(spoken(app))
        .round(t.round.full)
}

/// What there is behind an app: Open once more, on which boxes it runs, and why it does not.
pub(crate) fn app<S: 'static>(
    name: &str,
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let app = state.apps.iter().flatten().find(|app| *app.name == *name);
    let word = app.map_or_else(|| name.to_owned(), titled);
    let head = flex_row((back(t), title(word, t).color(t.ink).flex(1.0))).gap(t.space.m);
    let known = app.map(|app| {
        let why = app.why.as_ref().map(|why| {
            let lies = Tint {
                ground: t.card,
                ink: t.warn,
            };
            let why = plain(&format!("Not on this {}: {why}", state.here.word()));
            (FlexSpacer::Fixed(12.px()), said(why, lies, t))
        });
        let on = on(app, state, t);
        let on = (!on.is_empty()).then(|| (heading("Boxes", t), list(on, t)));
        (whole(app, state, t), why, on)
    });
    let column = flex_col((
        panel(head).pad(Padding::vertical(4.px())),
        FlexSpacer::Fixed(14.px()),
        known,
    ))
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .gap(0.px());
    scroll(panel(column).pad(free)).from(rolled)
}

/// Where it opens and how it stands, on its colour while it can be opened.
fn whole<S: 'static>(
    app: &MeshApp,
    state: &State,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let stands = runs(app, state);
    let can = stands.opens;
    let (tint, quiet) = colours(app, &stands, state, t);
    let says = words(stands.says.clone(), 17.0, FontWeight::SEMI_BOLD, t).color(tint.ink);
    let address = app.opens.as_deref().map(breaks);
    let address = address.map(|at| words(at, 14.0, FontWeight::NORMAL, t).color(quiet));
    let top = flex_row((
        (!t.letters.large()).then(|| mark(app, 48.px(), can, state, t)),
        two(says, address).flex(1.0),
    ))
    .gap(14.px());
    let open = can.then(|| open_wide(app, tint, t));
    // One that draws has its page all the same.
    let browse = (stands.browses && app.draws != Draws::No).then(|| {
        let lies = Tint {
            ground: tint.soft(),
            ink: tint.ink,
        };
        let wish = Pressed::Wish(Wish::Browse(app.name.clone()));
        button(
            Some(art::OUT),
            "In the browser",
            lies,
            move |_: &mut S| wish.clone(),
            t,
        )
        .label(browsed(app))
        .round(t.round.full)
    });
    let column = flex_col((top, open, browse))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(18.px());
    panel(column)
        .pad(Padding::all(20.px()))
        .round(t.round.card)
        .ground(tint.ground)
}

/// The boxes it runs on, or is about to, each the way to that box.
fn on<S: 'static>(
    app: &MeshApp,
    state: &State,
    t: &Theme,
) -> Vec<impl WidgetView<S, Pressed> + use<S>> {
    let boxes = seen(state);
    let mut rows: Vec<(usize, _)> = app
        .replicas
        .iter()
        .map(|replica| {
            let at = boxes.iter().position(|b| b.member.id == replica.on);
            let (name, id) = match at {
                Some(at) => (boxes[at].name.clone(), boxes[at].id.clone()),
                None => (
                    crate::ids::told_apart(&[&replica.on]).remove(0).into(),
                    None,
                ),
            };
            let (word, doing) = ready(app, replica, state);
            let to = Pressed::Box(replica.on.clone());
            let row = more(None::<FlexSpacer>, name, id, Some((word, doing)), to, t);
            (at.unwrap_or(usize::MAX), row)
        })
        .collect();
    rows.sort_by_key(|(at, _)| *at);
    rows.into_iter().map(|(_, row)| row).collect()
}

/// How an app does on one box, in a word.
pub(crate) fn ready(app: &MeshApp, replica: &Replica, state: &State) -> (&'static str, Doing) {
    match () {
        () if matches!(state.runs, Runs::Stopped(_)) => ("Not known", Doing::Nothing),
        () if replica.ready => ("Ready", Doing::Well),
        () if fails(app, replica, state) => ("Not running", Doing::Ill),
        () if away(replica, state) => ("Away", Doing::Nothing),
        () => ("Starting", Doing::Nothing),
    }
}

/// The apps that run on the box of this id, or are about to, each the way to that app.
pub(crate) fn on_box<S: 'static>(
    id: &str,
    state: &State,
    t: &Theme,
) -> Vec<impl WidgetView<S, Pressed> + use<S>> {
    let apps = in_order(state.apps.as_deref().unwrap_or_default());
    apps.filter_map(|app| {
        let replica = app.replicas.iter().find(|r| *r.on == *id)?;
        let to = Pressed::App(app.name.clone());
        let name = titled(app).into();
        let tile = mark(app, 40.px(), false, state, t);
        Some(more(
            Some(tile),
            name,
            None,
            Some(ready(app, replica, state)),
            to,
            t,
        ))
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contrast ratio of the Web's accessibility guidelines (WCAG 2.2).
    fn contrast(a: Color, b: Color) -> f32 {
        let light = |c: Color| c.split().0.relative_luminance();
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// `veil` of `over` on `under`.
    fn mixed(over: Color, under: Color, veil: f32) -> Color {
        let of = |i: usize| over.components[i] * veil + under.components[i] * (1.0 - veil);
        Color::new([of(0), of(1), of(2), 1.0])
    }

    #[test]
    fn what_is_on_a_card_is_read_and_a_press_is_seen_without_colour() {
        for t in [Theme::LIGHT, Theme::DARK] {
            let mut state = State {
                apps: Some(Vec::new()),
                ..State::default()
            };
            for name in ["noticeboard", "pages", "a", "b", "c", "d", "e", "f", "g"] {
                state.apps.iter_mut().for_each(|apps| {
                    apps.push(MeshApp {
                        name: name.into(),
                        opens: None,
                        wanted: 1,
                        replicas: Vec::new(),
                        why: None,
                        draws: Draws::No,
                    });
                });
            }
            let mut grounds = Vec::new();
            for app in state.apps.iter().flatten() {
                let tint = drawn(&app.name, &state, &t).1;
                let quiet = mixed(tint.ink, tint.ground, tint.quiet().components[3]);
                for ink in [tint.ink, quiet] {
                    let read = contrast(tint.ground, ink);
                    assert!(read >= 4.5, "{}: {read:.2}", app.name);
                }
                // The card, and Open on it, whose colours are the card's turned about.
                for (ground, ink) in [(tint.ground, tint.ink), (tint.ink, tint.ground)] {
                    let pressed = mixed(ink, ground, t.touch(ink).veil);
                    let (step, read) = (contrast(ground, pressed), contrast(pressed, ink));
                    assert!(step >= 1.25, "{}, pressed: {step:.2}", app.name);
                    assert!(read >= 3.0, "{}, pressed: {read:.2}", app.name);
                }
                grounds.push(tint.ground.to_rgba8().to_u32());
            }
            // As many colours as there are, before one comes again.
            grounds.truncate(2 + COLOURS.len());
            grounds.sort_unstable();
            grounds.dedup();
            assert_eq!(grounds.len(), 2 + COLOURS.len());
        }
    }
}
