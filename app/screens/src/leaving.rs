//! Leaving the mesh, asked twice: whether to, and whether what this phone holds is to be deleted.

use look::{Theme, Tint, button, words};
use masonry::core::ArcStr;
use masonry::layout::{AsUnit, Length};
use masonry::parley::{FontWeight, LineHeight};
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_row};

use crate::boxes::holds;
use crate::nav::Asks;
use crate::parts::{Pressed, col, soft};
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
    let stay = button(None, "Stay", soft(t), |_: &mut S| Pressed::Stay, t);
    let first = asks == Asks::Leave;
    let tint = if first {
        Tint::new(t.chip, t.grave)
    } else {
        t.stop
    };
    let yes = button(None, yes, tint, move |_: &mut S| to.clone(), t);
    // The second time they stand the other way about: who presses twice in one place stays.
    let both = match first {
        true => Either::A(pair(stay, yes, t)),
        false => Either::B(pair(yes, stay, t)),
    };
    let space = |px| FlexSpacer::Fixed(Length::px(px));
    col(0.0, (asked, space(8.0), lost, space(24.0), both))
}

/// Beside each other, or with large letters under each other.
fn pair<S: 'static, A, B>(a: A, b: B, t: &Theme) -> impl WidgetView<S, Pressed> + use<S, A, B>
where
    A: WidgetView<S, Pressed>,
    B: WidgetView<S, Pressed>,
{
    match t.letters.large() {
        true => Either::A(col(10.0, (a, b))),
        false => Either::B(flex_row((a.flex(1.0), b.flex(1.0))).gap(10.px())),
    }
}
