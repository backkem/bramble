//! The boxes of the mesh: one in a row, and what there is behind it.

use look::{Doing, Rolled, Theme, art, heading, icon, list, panel, row, status, two, words};
use masonry::core::ArcStr;
use masonry::layout::AsUnit;
use masonry::parley::{Alignment, FontWeight};
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSequence, FlexSpacer, flex_col, flex_row};

use crate::apps::{on_box, titled};
use crate::ids::{BESIDE, apart, grouped, told_apart};
use crate::parts::{COPY, Pressed, ill, page, plain, round, small};
use crate::state::{Health, Held, Member, Runs, State, Way, Wish};

/// A box as it is shown.
pub(crate) struct Seen {
    pub(crate) member: Member,
    /// What it is called: by its name, or by its id if it gives none.
    pub(crate) name: ArcStr,
    /// The beginning of its id where it is called by a name: no two alike.
    pub(crate) id: Option<ArcStr>,
}

/// The boxes, those with trouble first and those that are away last; this phone before the others that do as it
/// does, and those in the order of their ids.
pub(crate) fn seen(state: &State) -> Vec<Seen> {
    let mut members = state.members.clone();
    // The members are asked for apart from the rest: until they are known, this phone is one.
    if !members.iter().any(|member| member.this) {
        members.push(Member {
            id: state.id.clone().unwrap_or_else(|| "".into()),
            name: None,
            health: Health::Up,
            since: None,
            way: None,
            this: true,
        });
    }
    let ids: Vec<&str> = members.iter().map(|m| &*m.id).collect();
    let (names, short) = (told_apart(&ids), apart(&ids, BESIDE));
    let mut all: Vec<Seen> = members
        .iter()
        .zip(names.into_iter().zip(short))
        .map(|(member, (id, short))| Seen {
            member: member.clone(),
            id: (member.name.as_ref().filter(|_| !member.this)).map(|_| short.into()),
            name: match &member.name {
                _ if member.this => state.here.says("This phone", "This computer").into(),
                Some(name) => name.clone(),
                None => id.into(),
            },
        })
        .collect();
    let rank = |member: &Member| match (member.health, &state.runs) {
        (_, Runs::Stopped(_)) if member.this => 0,
        (_, Runs::Stopped(_)) => 1,
        (Health::Down, _) if !member.this => 1,
        (Health::Suspect, _) if !member.this => 2,
        (Health::Away, _) if !member.this => 4,
        _ => 3,
    };
    all.sort_by(|a, b| {
        let of = |seen: &Seen| {
            (
                rank(&seen.member),
                !seen.member.this,
                seen.member.id.clone(),
            )
        };
        of(a).cmp(&of(b))
    });
    all
}

/// How this phone reaches a box.
pub(crate) fn reached(way: Way) -> &'static str {
    match way {
        Way::Direct => "Direct",
        Way::Through => "Through another box",
        Way::Not => "Not reached from here",
    }
}

/// How a box does, in a word. Whatever was last heard of this phone, its box runs or does not.
pub(crate) fn how(member: &Member, state: &State) -> (&'static str, Doing) {
    match (&state.runs, member.health) {
        (Runs::Stopped(_), _) if member.this => ("Stopped", Doing::Ill),
        (Runs::Starting, _) if member.this => ("Starting", Doing::Nothing),
        // Only a box that runs knows how the others do.
        (Runs::Stopped(_), _) => ("Not known", Doing::Nothing),
        (_, Health::Up) => ("Up", Doing::Well),
        (_, Health::Suspect) => ("Not answering", Doing::Ill),
        (_, Health::Down) => ("Down", Doing::Ill),
        (_, Health::Away) => ("Away", Doing::Nothing),
    }
}

/// What is said of a box under its name: while it is up how it is reached and which apps it runs, or of this
/// phone what it holds; and since when it is otherwise.
pub(crate) fn about(member: &Member, state: &State) -> Option<ArcStr> {
    if let (Runs::Stopped(why), true) = (&state.runs, member.this) {
        return why.as_deref().map(plain);
    }
    if let Runs::Stopped(_) = &state.runs {
        return None;
    }
    if member.health != Health::Up {
        let since = member.since.as_ref();
        return since.map(|since| format!("Since {since}").into());
    }
    if member.this {
        return state
            .held
            .map(|held| format!("Holds {}", holds(held)).into());
    }
    let apps = state.apps.iter().flatten();
    let mut ready = apps.filter(|app| app.replicas.iter().any(|r| r.ready && r.on == member.id));
    let runs = match (ready.next(), ready.count()) {
        (None, _) => None,
        (Some(app), 0) => Some(format!("runs {}", titled(app))),
        (Some(_), more) => Some(format!("runs {} apps", more + 1)),
    };
    let says = match (member.way.map(reached), runs) {
        (Some(way), Some(runs)) => format!("{way}, {runs}"),
        (Some(way), None) => way.to_owned(),
        // Begun as a sentence is.
        (None, Some(runs)) => runs.replacen('r', "R", 1),
        (None, None) => return None,
    };
    Some(says.into())
}

/// What is held, in words.
pub(crate) fn holds(held: Held) -> String {
    let much = match held.bytes {
        b @ 0..1_000 => format!("{b}\u{a0}B"),
        b @ 1_000..1_000_000 => tenths(b, 1_000, "kB"),
        b @ 1_000_000..1_000_000_000 => tenths(b, 1_000_000, "MB"),
        b @ 1_000_000_000..1_000_000_000_000 => tenths(b, 1_000_000_000, "GB"),
        b => tenths(b, 1_000_000_000_000, "TB"),
    };
    match held.objects {
        0 => "nothing".to_owned(),
        1 => format!("1 object, {much}"),
        n => format!("{n} objects, {much}"),
    }
}

/// `bytes` in units of `of`, to a tenth, and not more than there are.
fn tenths(bytes: u64, of: u64, unit: &str) -> String {
    let (whole, tenth) = (bytes / of, bytes % of / (of / 10));
    match tenth {
        0 => format!("{whole}\u{a0}{unit}"),
        _ => format!("{whole}.{tenth}\u{a0}{unit}"),
    }
}

/// A row with more behind it: `head` before its name, how it does at its end, or with large letters under it.
pub(crate) fn more<S: 'static, H>(
    head: Option<H>,
    name: ArcStr,
    about: Option<ArcStr>,
    does: Option<(&'static str, Doing)>,
    to: Pressed,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S, H>
where
    H: FlexSequence<S, Pressed> + 'static,
{
    let name = words(name, 16.0, FontWeight::SEMI_BOLD, t).color(t.ink);
    let does = does.map(|(word, doing)| status(word.into(), doing, t));
    let (under, beside) = match t.letters.large() {
        true => (does, None),
        false => (None, does),
    };
    let both = two(name, about.map(|about| small(about, t)));
    let both = flex_col((both, under))
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .gap(4.px())
        .height(masonry::layout::Dim::MaxContent);
    row(
        (head, both.flex(1.0), beside, icon(art::MORE, t.quiet)),
        t.ink,
        move |_: &mut S| to.clone(),
        t,
    )
    .pad(Padding::from_vh(14.px(), 18.px()))
}

/// What is said under a box's name, its id before it.
fn with(id: Option<&ArcStr>, about: Option<ArcStr>) -> Option<ArcStr> {
    match (id, about) {
        (Some(id), Some(about)) => Some(format!("{id} \u{b7} {about}").into()),
        (id, about) => about.or(id.cloned()),
    }
}

/// A box and how it does, the way to more of it.
pub(crate) fn one<S: 'static>(
    seen: &Seen,
    state: &State,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let Seen { member, name, id } = seen;
    let to = Pressed::Box(member.id.clone());
    let does = Some(how(member, state));
    more(
        None::<FlexSpacer>,
        name.clone(),
        with(id.as_ref(), about(member, state)),
        does,
        to,
        t,
    )
}

/// How a box does, and what else is known of it: what each thing is, and how that is.
pub(crate) fn facts(
    member: &Member,
    state: &State,
) -> ((ArcStr, Doing), Vec<(&'static str, String)>) {
    let (word, doing) = how(member, state);
    let knows = !matches!(state.runs, Runs::Stopped(_));
    let word = match &member.since {
        Some(since) if knows => format!("{word} since {since}").into(),
        _ => word.into(),
    };
    let way = match (member.this, member.way) {
        (true, _) => Some(HERE),
        (_, Some(Way::Not)) => Some("Not from here"),
        (_, way) => way.map(reached),
    };
    let way = way.filter(|_| knows).map(|way| ("Reached", way.to_owned()));
    let held = state.held.filter(|_| member.this);
    let held = held.map(|held| ("Holds", holds(held)));
    ((word, doing), way.into_iter().chain(held).collect())
}

/// How this device is reached from itself.
const HERE: &str = "Here";

/// The page of the box of this `id`.
pub(crate) fn one_whole<S: 'static>(
    id: &str,
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let boxes = seen(state);
    let seen = boxes.into_iter().find(|seen| *seen.member.id == *id);
    let name = match &seen {
        Some(seen) if seen.member.this || seen.member.name.is_some() => seen.name.to_string(),
        _ => grouped(id, 8),
    };
    let known = seen.map(|seen| {
        let member = &seen.member;
        let why = match &state.runs {
            Runs::Stopped(Some(why)) if member.this => Some(plain(why)),
            _ => None,
        };
        let why = why.map(|why| (FlexSpacer::Fixed(12.px()), ill(why, t)));
        let ((word, doing), more) = facts(member, state);
        let stands = fact("State", Either::A(status(word, doing, t)), t);
        let more = more.into_iter().filter(|(_, value)| *value != HERE);
        let more = more.map(|(what, value)| fact(what, Either::B(worth(value, t)), t));
        (list([stands].into_iter().chain(more).collect(), t), why)
    });
    let apps = on_box(id, state, t);
    let apps = (!apps.is_empty()).then(|| (heading("Apps", t), list(apps, t)));
    let whole = (!id.is_empty()).then(|| (heading("Id", t), whole(id, t)));
    let parts = (FlexSpacer::Fixed(14.px()), known, apps, whole);
    page(name, (), parts, free, rolled, t)
}

/// What is known of one thing, beside what it is; under it with large letters.
fn fact<S: 'static, V: WidgetView<S, Pressed>>(
    what: &'static str,
    value: V,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S, V> {
    let what = small(what.into(), t);
    let both = match t.letters.large() {
        true => Either::A(two(what, Some(value))),
        false => Either::B(flex_row((what.flex(1.0), value)).gap(t.space.m)),
    };
    panel(both).pad(Padding::from_vh(14.px(), 18.px()))
}

fn worth<S: 'static>(value: String, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    words(value, 15.0, FontWeight::SEMI_BOLD, t)
        .text_alignment(Alignment::End)
        .color(t.ink)
}

/// A whole id, in lines of four groups, to be read and to be copied.
pub(crate) fn whole<S: 'static>(id: &str, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let digits: Vec<char> = id.chars().collect();
    let lines = digits
        .chunks(16)
        .map(|line| grouped(&line.iter().collect::<String>(), 16));
    let lines = lines.collect::<Vec<_>>().join("\n");
    let copy = Pressed::Wish(Wish::CopyId(id.into()));
    panel(
        flex_row((
            words(lines, 16.0, FontWeight::MEDIUM, t)
                .color(t.ink)
                .flex(1.0),
            round(COPY, "Copy the id", copy, t.chip, t),
        ))
        .gap(t.space.m),
    )
    .pad(Padding::from_vh(14.px(), 18.px()))
    .round(t.round.card)
    .ground(t.card)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_held_is_said_in_words() {
        let says = |objects, bytes| {
            holds(Held {
                objects,
                bytes,
                only_here: 0,
            })
            .replace('\u{a0}', " ")
        };
        assert_eq!(says(0, 0), "nothing");
        assert_eq!(says(1, 999), "1 object, 999 B");
        assert_eq!(says(12, 3_199_999), "12 objects, 3.1 MB");
        assert_eq!(says(2, 1_000), "2 objects, 1 kB");
        assert_eq!(says(9, 5_000_000_000_000), "9 objects, 5 TB");
        assert!(says(u64::MAX, u64::MAX).ends_with(" TB"));
    }
}
