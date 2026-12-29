//! What leaves the screen, by itself or under the finger that goes back ([`leave()`]).

use std::marker::PhantomData;
use std::time::Duration;

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, ComposeCtx, LayoutCtx, MeasureCtx, NewWidget, PaintCtx, PropertiesMut,
    PropertiesRef, QueryCtx, RegisterCtx, UpdateCtx, Widget, WidgetMut, WidgetPod, WidgetRef,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Size, Vec2};
use masonry::layout::{Dim, LayoutSize, LenReq, Length};
use masonry::peniko::Color;
use masonry::properties::Dimensions;
use motion::{Motion, Moving, Progress};
use xilem_masonry::core::{
    MessageCtx, MessageResult, Mut, View, ViewId, ViewMarker, ViewPathTracker,
};
use xilem_masonry::{Pod, ViewCtx, WidgetView};

use crate::Theme;

/// Where something goes when it leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Over the lower edge.
    Down,
    /// Over the left edge.
    Left,
    /// Over the right edge.
    Right,
}

/// Whether something is on its way out of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Leaving {
    /// It is where it belongs; it goes back there if a finger that led it has given up.
    #[default]
    Stays,
    /// A finger leads it, and is so much of its way along, from 0 to 1. It follows a part of that.
    Led(f64),
    /// It goes. The number tells one that goes from another that goes right after it in its place.
    Goes(u32),
}

/// `content`, as large as its room, which leaves over `side` as `leaving` says; when it is out of
/// sight, `on_gone` is called. What is behind it is in the shade, less and less.
///
/// Put it in a `zstack` over what is to be seen behind it. While it goes it takes no touch.
pub fn leave<State: 'static, Action: 'static, V, F>(
    content: V,
    side: Side,
    leaving: Leaving,
    on_gone: F,
    t: &Theme,
) -> Leave<V, F, State, Action>
where
    V: WidgetView<State, Action>,
    F: Fn(&mut State) -> Action + Send + Sync + 'static,
{
    Leave {
        content,
        on_gone,
        how: How {
            side,
            leaving,
            shade: t.shade,
            motion: t.motion.leave,
            over: false,
        },
        phantom: PhantomData,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct How {
    side: Side,
    leaving: Leaving,
    shade: Color,
    motion: Motion,
    /// It lies over what is behind it and does not cover it: the shade is always there, and it comes
    /// the way it leaves.
    over: bool,
}

/// The view [`leave()`] makes.
#[must_use = "View values do nothing unless provided to Xilem."]
pub struct Leave<V, F, State, Action> {
    content: V,
    on_gone: F,
    how: How,
    phantom: PhantomData<fn() -> (State, Action)>,
}

impl<V, F, State, Action> Leave<V, F, State, Action> {
    pub(crate) fn over(mut self) -> Self {
        self.how.over = true;
        self
    }
}

/// The step of a view's path to its content.
const CONTENT: ViewId = ViewId::new(0x6c65_6176);

impl<V, F, State, Action> ViewMarker for Leave<V, F, State, Action> {}
impl<V, F, State, Action> View<State, Action, ViewCtx> for Leave<V, F, State, Action>
where
    State: 'static,
    Action: 'static,
    V: WidgetView<State, Action>,
    F: Fn(&mut State) -> Action + Send + Sync + 'static,
{
    type Element = Pod<Leaves>;
    type ViewState = V::ViewState;

    fn build(&self, ctx: &mut ViewCtx, state: &mut State) -> (Self::Element, Self::ViewState) {
        let (content, content_state) = ctx.with_id(CONTENT, |ctx| self.content.build(ctx, state));
        let pod = ctx.with_action_widget(|ctx| Leaves::pod(ctx, content.new_widget, self.how));
        (pod, content_state)
    }

    fn rebuild(
        &self,
        prev: &Self,
        view_state: &mut Self::ViewState,
        ctx: &mut ViewCtx,
        mut element: Mut<'_, Self::Element>,
        state: &mut State,
    ) {
        if self.how != prev.how {
            Leaves::set(&mut element, self.how);
        }
        ctx.with_id(CONTENT, |ctx| {
            let mut content = Leaves::content_mut(&mut element);
            self.content
                .rebuild(&prev.content, view_state, ctx, content.downcast(), state);
        });
    }

    fn teardown(
        &self,
        view_state: &mut Self::ViewState,
        ctx: &mut ViewCtx,
        mut element: Mut<'_, Self::Element>,
    ) {
        ctx.with_id(CONTENT, |ctx| {
            let mut content = Leaves::content_mut(&mut element);
            self.content.teardown(view_state, ctx, content.downcast());
        });
        ctx.teardown_action_source(element);
    }

    fn message(
        &self,
        view_state: &mut Self::ViewState,
        message: &mut MessageCtx,
        mut element: Mut<'_, Self::Element>,
        state: &mut State,
    ) -> MessageResult<Action> {
        match message.take_first() {
            Some(CONTENT) => {
                let mut content = Leaves::content_mut(&mut element);
                self.content
                    .message(view_state, message, content.downcast(), state)
            }
            Some(_) => MessageResult::Stale,
            None => match message.take_message::<Gone>() {
                // Something else may have come into its place since.
                Some(gone) if self.how.leaving == Leaving::Goes(gone.0) => {
                    MessageResult::Action((self.on_gone)(state))
                }
                _ => MessageResult::Stale,
            },
        }
    }
}

/// It is out of sight: the one with this number.
#[derive(Debug)]
#[doc(hidden)]
pub struct Gone(u32);

/// How much of its size it follows a finger that is all of its way along.
const FOLLOWS: f64 = 0.25;

/// The widget of [`Leave`].
#[doc(hidden)]
#[allow(missing_debug_implementations)]
pub struct Leaves {
    content: WidgetPod<dyn Widget>,
    how: How,
    /// How much of its way it is, from 0 to 1.
    gone: Moving<f64>,
}

impl Leaves {
    fn pod(ctx: &mut ViewCtx, content: NewWidget<impl Widget + ?Sized>, how: How) -> Pod<Leaves> {
        let mut leaves = Leaves {
            content: content.erased().to_pod(),
            how,
            gone: Moving::at(if how.over { 1.0 } else { 0.0 }),
        };
        leaves.sets_out();
        let mut pod = ctx.create_pod(leaves);
        let size: Dimensions = Dim::Stretch.into();
        pod.new_widget.properties.insert(size);
        pod
    }

    fn content_mut<'t>(this: &'t mut WidgetMut<'_, Self>) -> WidgetMut<'t, dyn Widget> {
        this.ctx.get_mut(&mut this.widget.content)
    }

    fn set(this: &mut WidgetMut<'_, Self>, how: How) {
        let was = std::mem::replace(&mut this.widget.how, how);
        if was.leaving != how.leaving {
            // What went is gone, and what is there now is another.
            if matches!(was.leaving, Leaving::Goes(_)) {
                this.widget.gone = Moving::at(0.0);
            }
            this.widget.sets_out();
        }
        this.ctx.request_compose();
        this.ctx.request_paint_only();
        this.ctx.request_anim_frame();
    }

    /// To where it is said to be now.
    fn sets_out(&mut self) {
        let (to, motion) = match self.how.leaving {
            Leaving::Stays => (0.0, self.how.motion),
            Leaving::Led(by) => (by.clamp(0.0, 1.0) * FOLLOWS, Motion::Still),
            Leaving::Goes(_) => (1.0, self.how.motion),
        };
        self.gone.go(to, motion);
    }

    fn goes(&self) -> Option<u32> {
        match self.how.leaving {
            Leaving::Goes(n) => Some(n),
            _ => None,
        }
    }
}

impl Widget for Leaves {
    type Action = Gone;

    fn on_anim_frame(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, interval: u64) {
        let moved = self.gone.progress() == Progress::Moving;
        if moved {
            let _ = self.gone.step(Duration::from_nanos(interval));
            ctx.request_compose();
            ctx.request_paint_only();
        }
        if self.gone.progress() == Progress::Moving {
            ctx.request_anim_frame();
        } else if let Some(n) = self.goes() {
            // Heard once: with it the view is made without what is gone.
            ctx.submit_action::<Gone>(Gone(n));
        }
    }

    fn update(
        &mut self,
        ctx: &mut UpdateCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &masonry::core::Update,
    ) {
        if matches!(event, masonry::core::Update::WidgetAdded) {
            ctx.request_anim_frame();
        }
    }

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.content);
    }

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        ctx.compute_length(
            &mut self.content,
            len_req.into(),
            LayoutSize::maybe(axis.cross(), cross_length),
            axis,
            cross_length,
        )
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        ctx.run_layout(&mut self.content, size);
        ctx.place_child(&mut self.content, Point::ORIGIN);
    }

    fn compose(&mut self, ctx: &mut ComposeCtx<'_>) {
        let (size, gone) = (ctx.border_box().size(), self.gone.value());
        let by = match self.how.side {
            Side::Down => Vec2::new(0.0, size.height * gone),
            Side::Left => Vec2::new(-size.width * gone, 0.0),
            Side::Right => Vec2::new(size.width * gone, 0.0),
        };
        // On the display's own pixels, so that letters stay sharp.
        let scale = ctx.scale_factor();
        let by = Vec2::new(
            (by.x * scale).round() / scale,
            (by.y * scale).round() / scale,
        );
        ctx.set_animated_child_scroll_translation(&mut self.content, by);
    }

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        let gone = self.gone.value().clamp(0.0, 1.0);
        // Where it covers all behind it, there is nothing to be in the shade.
        if self.how.over || gone > 0.0 {
            let shade = self.how.shade.multiply_alpha(1.0 - gone as f32);
            painter.fill_rect(ctx.border_box(), shade);
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.content.id()])
    }

    /// Itself it is nothing to touch, and what goes is not to be touched any more.
    fn accepts_pointer_interaction(&self) -> bool {
        false
    }

    fn find_widget_under_pointer<'c>(
        &'c self,
        ctx: QueryCtx<'c>,
        pos: Point,
    ) -> Option<WidgetRef<'c, dyn Widget>> {
        if self.goes().is_some() {
            return None;
        }
        masonry::core::find_widget_under_pointer(self, ctx, pos)
    }
}
