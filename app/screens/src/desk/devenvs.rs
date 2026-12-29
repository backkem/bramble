//! What there is behind the workbench: its development environments, each with how far it is.

use look::{Theme, art, two};
use masonry::layout::{AsUnit, Length};
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use super::apps::of_own;
use super::parts::{
    Any, between, button, column, head, heading, plain, round, row, small_in, soft,
};
use crate::apps::called;
use crate::devenvs::{NONE, WHAT, of_it};
use crate::layout::{Kind, Room};
use crate::parts::{PLUS, Pressed};
use crate::state::{Devenv, Made, State, WORKBENCH, Wish};

/// The page.
pub(super) fn bench<S: 'static>(
    state: &State,
    room: Room,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let own = state.own.iter().find(|own| *own.id == *WORKBENCH);
    let word = own.map_or_else(|| "Workbench".into(), |own| own.name.clone());
    let back = round(art::BACK, "Back to Apps", Pressed::Stay, t).boxed();
    let mut parts: Vec<Any<S>> = vec![head(Some(back), word, None, t).boxed()];
    parts.extend(own.map(|own| of_own(own, state, false, room.column(), t).boxed()));
    let says = own.map_or_else(Vec::new, |own| of_it(own, state));
    for line in says {
        parts.push(between(10.0));
        parts.push(small_in(line, t.quiet, t).boxed());
    }
    parts.push(between(28.0));
    parts.push(heading(WHAT, t).boxed());
    let slim = room.kind() == Kind::Slim;
    let mut rows: Vec<Any<S>> = (state.devenvs.iter().flatten())
        .map(|devenv| of_one(devenv, slim, t))
        .collect();
    if rows.is_empty() {
        rows.push(row(small_in(NONE, t.quiet, t).flex(1.0)).boxed());
    }
    parts.push(look::list(rows, t).boxed());
    parts.push(between(16.0));
    let add = button(Some(PLUS), "Add", soft(t), Pressed::Wish(Wish::AddOwn), t);
    let add = add.label("Add a development environment");
    parts.push(flex_row((FlexSpacer::Flex(1.0), add)).boxed());
    let whole = column(parts, 0.0);
    let size = (Length::px(room.column()), masonry::layout::Dim::MaxContent);
    flex_col(look::panel(whole).dims(size)).cross_axis_alignment(CrossAxisAlignment::Start)
}

fn of_one<S: 'static>(devenv: &Devenv, slim: bool, t: &Theme) -> Any<S> {
    let ink = match devenv.made {
        Made::Failed(_) => t.warn,
        _ => t.quiet,
    };
    let name = called(&devenv.name);
    let says = small_in(crate::parts::plain(&devenv.says()), ink, t);
    let both = two(plain(name.clone(), t), Some(says));
    let does = |word, to| button(None, word, soft(t), to, t).label(format!("{word} {name}"));
    let replaces = does("Replace", Pressed::Wish(Wish::AddOwn));
    let removes = does("Remove", Pressed::RemoveDevenv(devenv.name.clone()));
    match slim {
        true => {
            let foot = flex_row((FlexSpacer::Flex(1.0), replaces, removes)).gap(10.px());
            let whole = flex_col((both, foot))
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .gap(12.px());
            row(whole.flex(1.0)).boxed()
        }
        false => row((both.flex(1.0), replaces, removes)).boxed(),
    }
}
