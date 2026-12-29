//! Leaving the mesh, asked twice: whether to, and whether what this phone holds is to be deleted.

use look::{Theme, Tint, button, words};
use masonry::core::ArcStr;
use masonry::layout::AsUnit;
use masonry::parley::{FontWeight, LineHeight};
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, flex_row};

use crate::boxes::holds;
use crate::nav::Asks;
use crate::parts::Pressed;
use crate::state::State;

/// What is on the sheet, drawn with [`Theme::raised`].
pub(crate) fn leaving<S: 'static>(
    asks: Asks,
    state: &State,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let held = state.held.filter(|held| held.objects > 0);
    let (asked, lost, yes, to): (_, ArcStr, _, _) = match asks {
        Asks::Leave => (
            "Leave this mesh?",
            {
                let lost = state.here.says(
                    "This phone no longer opens its apps. To come back it needs a new code.",
                    "This computer no longer opens its apps. To come back it needs a new code or your key.",
                );
                match state.worked {
                    true => format!("{lost} Your workbench and what is in it stay here."),
                    false => lost.to_owned(),
                }
                .into()
            },
            "Leave",
            Pressed::Delete,
        ),
        _ => (
            state.here.says(
                "Delete what this phone holds?",
                "Delete what this computer holds?",
            ),
            match held {
                Some(held) => {
                    let lost = match held.only_here {
                        0 => "What has no other copy is".to_owned(),
                        1 => "1 of them is only here: it is".to_owned(),
                        n => format!("{n} of them are only here: they are"),
                    };
                    format!("{}. {lost} lost for good.", holds(held))
                }
                None => "What has no other copy is lost for good.".to_owned(),
            }
            .into(),
            "Delete and leave",
            Pressed::Gone,
        ),
    };
    let asked = words(asked, 27.0, FontWeight::EXTRA_BOLD, t)
        .letter_spacing(-0.8)
        .line_height(LineHeight::FontSizeRelative(1.15))
        .color(t.ink);
    let lost = words(lost, 16.0, FontWeight::NORMAL, t).color(t.quiet);
    let chip = Tint {
        ground: t.chip,
        ink: t.ink,
    };
    let stay = button(None, "Stay", chip, |_: &mut S| Pressed::Stay, t);
    let tint = if asks == Asks::Leave { chip } else { t.stop };
    let grave = Tint {
        ink: t.grave,
        ..tint
    };
    let tint = if asks == Asks::Leave { grave } else { tint };
    let yes = button(None, yes, tint, move |_: &mut S| to.clone(), t);
    // The second time they stand the other way about: who presses twice in one place stays.
    let first = asks == Asks::Leave;
    let both = match (t.letters.large(), first) {
        (false, true) => Either::A(Either::A(
            flex_row((stay.flex(1.0), yes.flex(1.0))).gap(10.px()),
        )),
        (false, false) => Either::A(Either::B(
            flex_row((yes.flex(1.0), stay.flex(1.0))).gap(10.px()),
        )),
        (true, true) => Either::B(Either::A(
            flex_col((stay, yes))
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .gap(10.px()),
        )),
        (true, false) => Either::B(Either::B(
            flex_col((yes, stay))
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .gap(10.px()),
        )),
    };
    flex_col((
        asked,
        FlexSpacer::Fixed(8.px()),
        lost,
        FlexSpacer::Fixed(24.px()),
        both,
    ))
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .gap(0.px())
}
