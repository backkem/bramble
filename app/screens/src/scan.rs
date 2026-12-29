//! The camera looking for the code that lets this phone into a mesh.

use look::{Doing, Theme, panel, words};
use masonry::layout::{AsUnit, Length};
use masonry::parley::FontWeight;
use masonry::properties::Padding;
use masonry::properties::types::CrossAxisAlignment;
use xilem_masonry::WidgetView;
use xilem_masonry::core::one_of::Either;
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, FlexSpacer, flex_col, zstack};

use crate::finder::finder;
use crate::join::{head, large, stop};
use crate::parts::Pressed;
use crate::room::room;
use crate::state::Scan;

/// The screen: what the camera sees over its whole width, with where to aim, the rest `free` of what lies
/// about it.
pub(crate) fn scan<S: 'static>(
    scan: &Scan,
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
    let none = Length::ZERO;
    let head = panel(head("Scanning", Doing::Nothing, false, t)).pad(Padding {
        bottom: 12.px(),
        ..free
    });
    let text = panel(room(says(scan.other), zstack((says(false), says(true)))));
    let foot = flex_col((text, FlexSpacer::Fixed(40.px()), stop(t)))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(none);
    let foot = panel(foot).pad(Padding {
        top: 24.px(),
        ..free
    });
    flex_col((head, finder(scan.seen.clone()).flex(1.0), foot))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .gap(none)
}
