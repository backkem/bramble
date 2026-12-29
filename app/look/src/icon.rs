//! A drawing in one colour.

use std::time::Duration;

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, LayoutCtx, MeasureCtx, NoAction, PaintCtx, PropertiesMut,
    PropertiesRef, RegisterCtx, UpdateCtx, Widget,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Axis, BezPath, Cap, Join, Size, Stroke};
use masonry::layout::{LenReq, Length};
use masonry::peniko::Color;
use motion::{Motion, Moving, Progress};
use xilem_masonry::core::{MessageCtx, MessageResult, Mut, View, ViewMarker};
use xilem_masonry::{Pod, ViewCtx};

use crate::art::Art;
use crate::hue::Hue;

/// `art`, in `color`, as large as it was drawn.
pub fn icon(art: Art, color: Color) -> Icon {
    Icon {
        art,
        color,
        size: Length::px(art.size),
        turn: 0.0,
        motion: Motion::Still,
    }
}

/// The view [`icon`] makes.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use = "View values do nothing unless provided to Xilem."]
pub struct Icon {
    art: Art,
    color: Color,
    size: Length,
    turn: f64,
    motion: Motion,
}

impl Icon {
    /// The side of its square.
    pub fn size(mut self, side: Length) -> Self {
        self.size = side;
        self
    }

    /// Turned about its middle, clockwise, by so many degrees.
    pub fn turn(mut self, degrees: f64) -> Self {
        self.turn = degrees.to_radians();
        self
    }

    /// `then`, if `on`.
    pub fn when(self, on: bool, then: impl FnOnce(Self) -> Self) -> Self {
        if on { then(self) } else { self }
    }

    /// How a changed colour or turn is travelled to; without this, at once.
    pub fn moves(mut self, how: Motion) -> Self {
        self.motion = how;
        self
    }
}

impl ViewMarker for Icon {}
impl<State: 'static, Action: 'static> View<State, Action, ViewCtx> for Icon {
    type Element = Pod<Drawing>;
    type ViewState = ();

    fn build(&self, ctx: &mut ViewCtx, _: &mut State) -> (Self::Element, ()) {
        let widget = Drawing {
            path: self.art.path(),
            art: self.art,
            size: self.size,
            color: Hue::at(self.color),
            turn: Moving::at(self.turn),
        };
        (ctx.create_pod(widget), ())
    }

    fn rebuild(
        &self,
        prev: &Self,
        (): &mut (),
        _: &mut ViewCtx,
        mut element: Mut<'_, Self::Element>,
        _: &mut State,
    ) {
        if self == prev {
            return;
        }
        let widget = &mut *element.widget;
        if self.art != prev.art {
            widget.art = self.art;
            widget.path = self.art.path();
        }
        widget.color.go(self.color, self.motion);
        widget.turn.go(self.turn, self.motion);
        let progress = widget.progress();
        if self.size != prev.size {
            widget.size = self.size;
            element.ctx.request_layout();
        }
        element.ctx.request_paint_only();
        if progress == Progress::Moving {
            element.ctx.request_anim_frame();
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

/// The widget of [`Icon`].
#[doc(hidden)]
#[allow(missing_debug_implementations)]
pub struct Drawing {
    art: Art,
    path: BezPath,
    size: Length,
    color: Hue,
    /// In radians.
    turn: Moving<f64>,
}

impl Drawing {
    fn progress(&self) -> Progress {
        match (self.color.progress(), self.turn.progress()) {
            (Progress::Rest, Progress::Rest) => Progress::Rest,
            _ => Progress::Moving,
        }
    }
}

impl Widget for Drawing {
    type Action = NoAction;

    fn on_anim_frame(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, interval: u64) {
        if self.progress() == Progress::Rest {
            return;
        }
        let by = Duration::from_nanos(interval);
        let _ = self.color.step(by);
        let _ = self.turn.step(by);
        ctx.request_paint_only();
        if self.progress() == Progress::Moving {
            ctx.request_anim_frame();
        }
    }

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        _: Axis,
        _: LenReq,
        _: Option<Length>,
    ) -> Length {
        self.size
    }

    fn layout(&mut self, _: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, _: Size) {}

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        // In the middle of the room it was given.
        let middle = ctx.content_box().center().to_vec2();
        let art = self.art;
        let half = art.side / 2.0;
        let place = Affine::translate(middle)
            * Affine::rotate(self.turn.value())
            * Affine::scale(self.size.get() / (art.side - 2.0 * art.less))
            * Affine::translate((-half, -half));
        let color = self.color.color();
        match self.art.line {
            Some(width) => {
                let line = Stroke::new(width)
                    .with_caps(Cap::Round)
                    .with_join(Join::Round);
                painter
                    .stroke(&self.path, &line, color)
                    .transform(place)
                    .draw();
            }
            None => painter.fill(&self.path, color).transform(place).draw(),
        }
    }

    // A picture says nothing by itself: what it stands for is the label of what holds it.
    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::new()
    }
}
