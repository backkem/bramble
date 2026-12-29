//! What there is behind the workbench: its development environments, each with how far it is.

use look::{Theme, two};
use xilem_masonry::WidgetView;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_row};

use super::apps::of_own;
use super::parts::{between, button, column, head, heading, plain, row, small_in};
use crate::apps::called;
use crate::devenvs::{NONE, WHAT, ink, of_it};
use crate::layout::Room;
use crate::nav::Nav;
use crate::parts::{Any, PLUS, Pressed, soft};
use crate::state::{Devenv, State, WORKBENCH, Wish};

/// The page.
pub(super) fn bench<S: 'static>(
    state: &State,
    nav: &Nav,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let own = state.own.iter().find(|own| *own.id == *WORKBENCH);
    let word = own.map_or_else(|| "Workbench".into(), |own| own.name.clone());
    let mut parts: Vec<Any<S>> = vec![head(Some(super::back(nav, t)), word, None, t).boxed()];
    parts.extend(own.map(|own| of_own(own, state, false, room.column(), t).boxed()));
    let says = own.map_or_else(Vec::new, |own| of_it(own, state));
    for line in says {
        parts.push(between(10.0));
        parts.push(small_in(line, t.quiet, t).boxed());
    }
    parts.push(between(28.0));
    parts.push(heading(WHAT, t).boxed());
    let mut rows: Vec<Any<S>> = (state.devenvs.iter().flatten())
        .map(|devenv| of_one(devenv, t).boxed())
        .collect();
    if rows.is_empty() {
        rows.push(row(small_in(NONE, t.quiet, t).flex(1.0)).boxed());
    }
    parts.push(look::list(rows, t).boxed());
    parts.push(between(16.0));
    let add = button(Some(PLUS), "Add", soft(t), Pressed::Wish(Wish::AddOwn), t);
    let add = add.label("Add a development environment");
    parts.push(flex_row((FlexSpacer::Flex(1.0), add)).boxed());
    look::panel(column(parts, 0.0)).pad(room.beyond())
}

fn of_one<S: 'static>(devenv: &Devenv, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let name = called(&devenv.name);
    let says = small_in(crate::parts::plain(&devenv.says()), ink(devenv, t), t);
    let both = two(plain(name.clone(), t), Some(says));
    let does = |word, to| button(None, word, soft(t), to, t).label(format!("{word} {name}"));
    let replaces = does("Replace", Pressed::Wish(Wish::AddOwn));
    let removes = does("Remove", Pressed::RemoveDevenv(devenv.name.clone()));
    row((both.flex(1.0), replaces, removes))
}
