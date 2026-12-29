//! What there is behind the workbench in a narrow window: its development environments, each with how far it is.

use look::{Rolled, Theme, button, heading, list, panel, two, words};
use masonry::core::ArcStr;
use masonry::layout::AsUnit;
use masonry::parley::FontWeight;
use masonry::peniko::Color;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexSpacer, flex_col, flex_row};

use crate::apps::called;
use crate::own;
use crate::parts::{Pressed, calm, col, page, pill, plain};
use crate::state::{Devenv, Made, Own, State, WORKBENCH, Wish};

/// What they are called where they are listed.
pub(crate) const WHAT: &str = "Development environments";
/// There is none, and what one is.
pub(crate) const NONE: &str = "None yet: one is a file, and builds apps here";

/// What more there is to say of it, line by line: the memory it takes, and where the words go that are said to it.
pub(crate) fn of_it(own: &Own, state: &State) -> Vec<ArcStr> {
    let goes = (!own.goes.is_empty()).then(|| own.goes.clone());
    let memory = state.takes().map(Into::into);
    memory.into_iter().chain(goes).collect()
}

/// What is said of one is written in this.
pub(crate) fn ink(devenv: &Devenv, t: &Theme) -> Color {
    match devenv.made {
        Made::Failed(_) => t.warn,
        _ => t.quiet,
    }
}

/// The page.
pub(crate) fn bench<S: 'static>(
    state: &State,
    free: Padding,
    rolled: &Rolled,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let own = state.own.iter().find(|own| *own.id == *WORKBENCH);
    let word = own.map_or_else(|| "Workbench".to_owned(), |own| own.name.to_string());
    let rows: Vec<_> = (state.devenvs.iter().flatten())
        .map(|devenv| row(devenv, t).boxed())
        .collect();
    let none = rows.is_empty().then(|| {
        let none = words(NONE, 15.0, FontWeight::NORMAL, t).color(t.quiet);
        panel(none).pad(Padding::from_vh(16.px(), 18.px())).boxed()
    });
    let rows = rows.into_iter().chain(none).collect();
    let says = own.map_or_else(Vec::new, |own| of_it(own, state));
    let says = says.into_iter();
    let says = says.map(|line| words(line, 14.0, FontWeight::NORMAL, t).color(t.quiet));
    let says = says.collect::<Vec<_>>();
    let says = (!says.is_empty()).then(|| {
        let says = flex_col(says).cross_axis_alignment(CrossAxisAlignment::Start);
        panel(says.gap(6.px())).pad(Padding::from_vh(14.px(), 8.px()))
    });
    let add = |_: &mut S| Pressed::Wish(Wish::AddOwn);
    let adds = button(None, "Add", calm(t), add, t)
        .label("Add a development environment")
        .round(t.round.full);
    let parts = (
        FlexSpacer::Fixed(14.px()),
        own.map(|own| own::card(own, state, false, t)),
        says,
        heading(WHAT, t),
        list(rows, t),
        FlexSpacer::Fixed(t.space.s),
        adds,
    );
    page(word, (), parts, free, rolled, t)
}

/// One of them, with what can be done to it under it.
fn row<S: 'static>(devenv: &Devenv, t: &Theme) -> impl WidgetView<S, Pressed> + use<S> {
    let called = called(&devenv.name);
    let name = words(called.clone(), 16.0, FontWeight::SEMI_BOLD, t).color(t.ink);
    let says = words(plain(&devenv.says()), 14.0, FontWeight::NORMAL, t).color(ink(devenv, t));
    let does = |word, to| pill(word, t.ink, to, t).label(format!("{word} {called}"));
    let replaces = does("Replace", Pressed::Wish(Wish::AddOwn));
    let removes = does("Remove", Pressed::RemoveDevenv(devenv.name.clone()));
    let foot = flex_row((replaces, removes, FlexSpacer::Flex(1.0))).gap(10.px());
    panel(col(12.0, (two(name, Some(says)), foot))).pad(Padding::from_vh(16.px(), 18.px()))
}
