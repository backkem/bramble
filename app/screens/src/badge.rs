//! The marks of the phone's own apps: the one that came with this app has its own, one that was added has one made of
//! the SHA-256 of its first file, so that two that are called the same can be told apart.

use std::borrow::Cow;

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, LayoutCtx, MeasureCtx, NoAction, PaintCtx, PropertiesRef, RegisterCtx,
    Widget,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Axis, BezPath, Size};
use masonry::layout::{LenReq, Length};
use masonry::peniko::Color;
use xilem_masonry::core::{MessageCtx, MessageResult, Mut, View, ViewMarker};
use xilem_masonry::{Pod, ViewCtx};

use crate::state::WORKBENCH;

/// A drawing in one colour, on a square.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Badge {
    /// The square's side.
    pub(crate) side: f64,
    /// An SVG path.
    pub(crate) path: Cow<'static, str>,
    pub(crate) colour: u32,
}

/// The mark of the app of this id that came with this one, if it has one, and what it lies on.
pub(crate) fn badge(id: &str) -> Option<(Badge, Color)> {
    match id {
        "thicket" => Some((TWIGS, rgb(0x0015_161A))),
        WORKBENCH => Some((PROMPT, rgb(0x0011_1111))),
        _ => None,
    }
}

/// A stem with two twigs, in the game's green: the mark of Thicket as an app alone (`../../game/res`).
const TWIGS: Badge = Badge {
    side: 108.0,
    path: Cow::Borrowed(
        "M51,78 L51,30 L57,30 L57,78 Z M57,60 L74,43 L78,47 L57,68 Z M51,50 L36,35 L32,39 L51,58 Z",
    ),
    colour: 0x007F_B48F,
};

/// Where one types to a computer: a prompt and the line after it.
const PROMPT: Badge = Badge {
    side: 40.0,
    path: Cow::Borrowed(
        "M10,12.4 L12.4,10 L22.4,20 L12.4,30 L10,27.6 L17.6,20 Z M21,26.6 h10 v3.4 h-10 z",
    ),
    colour: 0x00FF_FFFF,
};

/// The mark of one that was added, made of this SHA-256: five by five fields, the same on both sides, and the one in the
/// middle always filled.
pub(crate) fn made_of(sha256: &str) -> Badge {
    const FIELD: usize = 6;
    let bits = sha256.get(..4).unwrap_or_default();
    let bits = u32::from_str_radix(bits, 16).unwrap_or(0);
    let mut path = String::new();
    for row in 0..5 {
        for column in 0..5 {
            // Those on the right are those on the left.
            let bit = row * 3 + usize::min(column, 4 - column);
            if bits >> bit & 1 == 1 || (row, column) == (2, 2) {
                let (x, y) = (5 + column * FIELD, 5 + row * FIELD);
                path += &format!("M{x},{y} h{FIELD} v{FIELD} h-{FIELD} z ");
            }
        }
    }
    Badge {
        side: 40.0,
        path: path.into(),
        colour: 0x00FF_FFFF,
    }
}

const fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

impl ViewMarker for Badge {}
impl<State: 'static, Action: 'static> View<State, Action, ViewCtx> for Badge {
    type Element = Pod<Drawn>;
    type ViewState = ();

    fn build(&self, ctx: &mut ViewCtx, _: &mut State) -> (Self::Element, ()) {
        let badge = self.clone();
        (ctx.create_pod(Drawn { badge }), ())
    }

    fn rebuild(
        &self,
        prev: &Self,
        (): &mut (),
        _: &mut ViewCtx,
        mut element: Mut<'_, Self::Element>,
        _: &mut State,
    ) {
        if self != prev {
            element.widget.badge = self.clone();
            element.ctx.request_paint_only();
        }
    }

    fn teardown(&self, (): &mut (), _: &mut ViewCtx, _: Mut<'_, Self::Element>) {}

    fn message(
        &self,
        (): &mut (),
        _: &mut MessageCtx,
        _: Mut<'_, Self::Element>,
        _: &mut State,
    ) -> MessageResult<Action> {
        MessageResult::Stale
    }
}

/// The widget of a [`Badge`], as large as the room it is given.
pub(crate) struct Drawn {
    badge: Badge,
}

impl Widget for Drawn {
    type Action = NoAction;

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        _: Axis,
        len_req: LenReq,
        _: Option<Length>,
    ) -> Length {
        match len_req {
            LenReq::FitContent(room) => room,
            _ => Length::ZERO,
        }
    }

    fn layout(&mut self, _: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, _: Size) {}

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        let room = ctx.content_box();
        let place = Affine::translate(room.origin().to_vec2())
            * Affine::scale(room.width().min(room.height()) / self.badge.side);
        // What cannot be read is not drawn: the test below tells.
        let path = BezPath::from_svg(&self.badge.path).unwrap_or_default();
        let colour = rgb(self.badge.colour);
        painter.fill(&path, colour).transform(place).draw();
    }

    // A picture says nothing by itself.
    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_path_can_be_read() {
        let hash = |first: &str| first.repeat(16);
        for badge in [
            TWIGS,
            made_of(&hash("0000")),
            made_of(&hash("ffff")),
            made_of(&hash("5b8e")),
            made_of("no hash"),
        ] {
            let path = BezPath::from_svg(&badge.path);
            assert!(path.is_ok_and(|path| !path.is_empty()), "{badge:?}");
        }
        assert_ne!(made_of(&hash("5b8e")), made_of(&hash("5b8f")));
    }
}
