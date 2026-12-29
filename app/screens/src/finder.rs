//! What the camera sees, and where to aim in it ([`finder`]).

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, LayoutCtx, MeasureCtx, NoAction, PaintCtx, PropertiesRef, RegisterCtx,
    Widget,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Axis, BezPath, Cap, Join, Rect, Size, Stroke};
use masonry::layout::{LenReq, Length};
use masonry::peniko::{Color, ImageBrush};
use xilem_masonry::core::{MessageCtx, MessageResult, Mut, View, ViewMarker};
use xilem_masonry::{Pod, ViewCtx};

use crate::state::Seen;

/// Before there is a picture, and about it: a camera's dark, by day as by night.
const DARK: Color = Color::from_rgb8(0x14, 0x12, 0x1A);
/// The corners one aims with, and what sets them off from a light picture.
const CORNERS: [(f64, Color); 2] = [(7.0, Color::from_rgba8(0, 0, 0, 0x60)), (4.0, Color::WHITE)];
/// How much of the shorter side the place to aim at takes.
const AIM: f64 = 0.68;
/// How long and how round a corner is.
const CORNER: (f64, f64) = (34.0, 20.0);

/// `seen` over the whole of its room, cut at two sides where its shape is another, with corners about where
/// the code is best.
pub(crate) fn finder(seen: Option<Seen>) -> Finder {
    Finder(seen)
}

/// The view [`finder`] makes.
#[derive(Clone, PartialEq)]
pub(crate) struct Finder(Option<Seen>);

impl ViewMarker for Finder {}
impl<State: 'static, Action: 'static> View<State, Action, ViewCtx> for Finder {
    type Element = Pod<Finds>;
    type ViewState = ();

    fn build(&self, ctx: &mut ViewCtx, _: &mut State) -> (Self::Element, ()) {
        (ctx.create_pod(Finds(self.0.clone())), ())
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
            element.widget.0.clone_from(&self.0);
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

/// The widget of [`Finder`].
pub(crate) struct Finds(Option<Seen>);

/// The place to aim at in a `room`.
fn aim(room: Rect) -> Rect {
    let side = room.width().min(room.height()) * AIM;
    Rect::from_center_size(room.center(), Size::new(side, side))
}

/// The four corners of `at`, each a line round its bend.
fn corners(at: Rect) -> BezPath {
    let (long, bend) = CORNER;
    let (long, bend) = (long.min(at.width() / 3.0), bend.min(at.width() / 4.0));
    let mut path = BezPath::new();
    for (x, y, right, down) in [
        (at.x0, at.y0, 1.0, 1.0),
        (at.x1, at.y0, -1.0, 1.0),
        (at.x1, at.y1, -1.0, -1.0),
        (at.x0, at.y1, 1.0, -1.0),
    ] {
        path.move_to((x, y + down * long));
        path.line_to((x, y + down * bend));
        path.quad_to((x, y), (x + right * bend, y));
        path.line_to((x + right * long, y));
    }
    path
}

impl Widget for Finds {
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
        painter.fill_rect(room, DARK);
        if let Some(Seen(image)) = &self.0 {
            let (wide, high) = (f64::from(image.width), f64::from(image.height));
            let scale = (room.width() / wide).max(room.height() / high);
            let place = Affine::translate(room.center().to_vec2())
                * Affine::scale(scale)
                * Affine::translate((-wide / 2.0, -high / 2.0));
            let brush = ImageBrush::new(image.clone());
            painter.with_fill_clip(room, |painter| {
                painter.draw_image(&brush, place);
            });
        }
        let path = corners(aim(room));
        for (wide, color) in CORNERS {
            let line = Stroke::new(wide)
                .with_caps(Cap::Round)
                .with_join(Join::Round);
            painter.stroke(&path, &line, color).draw();
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::Image
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        node.set_label("What the camera sees");
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::new()
    }
}
