//! The camera looking for the code that lets this phone into a mesh.

use look::{Doing, Theme, panel, scroll, words};
use masonry::layout::{AsUnit, Dim, Length};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_row, zstack};

use crate::finder::finder;
use crate::join::{head, large, stop};
use crate::layout::JOIN;
use crate::parts::{Pressed, col};
use crate::room::room;
use crate::state::Scan;

/// The screen: what the camera sees over its whole width, or with room at the side over its whole height, with where to aim;
/// the rest `free` of what lies about it.
pub(crate) fn scan<S: 'static>(
    scan: &Scan,
    beside: bool,
    free: Padding,
    t: &Theme,
) -> impl WidgetView<S, Pressed> + use<S> {
    let says = |other: bool| {
        let about = match other {
            false => "Point the phone at the code on the other screen.",
            true => "That isn't a Bramble code. Still looking.",
        };
        // Large letters leave the camera's picture the room of the title, which says no more than is seen.
        match t.letters.large() {
            true => Either::A(words(about, 18.0, FontWeight::NORMAL, t).color(t.ink)),
            false => Either::B(large("Scan\nthe code".into(), about, t)),
        }
    };
    let head = panel(head("Scanning", Doing::Nothing, false, t)).pad(Padding {
        bottom: 12.px(),
        ..free
    });
    let text = panel(room(says(scan.other), zstack((says(false), says(true)))));
    let sees = finder(scan.seen.clone()).flex(1.0);
    let sides = Padding {
        top: Length::ZERO,
        ..free
    };
    if beside {
        let text = scroll(panel(text).pad(Padding {
            bottom: 12.px(),
            ..sides
        }))
        .flex(1.0);
        let rest = panel(col(0.0, (head, text, panel(stop(t)).pad(sides))));
        let rest = rest.dims((Length::px(JOIN), Dim::Stretch));
        let both = flex_row((sees, rest)).cross_axis_alignment(CrossAxisAlignment::Stretch);
        return Either::A(both.gap(0.px()));
    }
    let foot = panel(col(0.0, (text, FlexSpacer::Fixed(40.px()), stop(t)))).pad(Padding {
        top: 24.px(),
        ..free
    });
    Either::B(col(0.0, (head, sees, foot)))
}
