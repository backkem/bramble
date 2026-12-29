//! Content higher than its room, moved by a finger ([`scroll`]).

use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use masonry::accesskit::{self, Node, Role};
use masonry::core::{
    AccessCtx, AccessEvent, ChildrenIds, ComposeCtx, EventCtx, LayoutCtx, MeasureCtx, NoAction,
    PaintCtx, PointerEvent, PropertiesMut, PropertiesRef, RegisterCtx, Update, UpdateCtx, Widget,
    WidgetMut, WidgetPod,
};
use masonry::dpi::PhysicalPosition;
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Size, Vec2};
use masonry::layout::{LayoutSize, LenDef, LenReq, Length, SizeDef};
use motion::{Fling, Progress};
use xilem_masonry::core::{MessageCtx, MessageResult, Mut, View, ViewMarker};
use xilem_masonry::{Pod, ViewCtx, WidgetView};

/// How far something is scrolled, kept by the app for when it is shown again: what is gone from the
/// screen knows nothing of it any more. Clones are one place.
#[derive(Clone, Debug, Default)]
pub struct Rolled(Arc<AtomicU64>);

impl Rolled {
    /// At the top.
    pub fn new() -> Self {
        Rolled::default()
    }

    /// Back to the top. A [`scroll`] that is shown goes there when its view is made again.
    pub fn to_top(&self) {
        self.set(0.0);
    }

    /// To its end, where what was said last is. As [`Rolled::to_top`]: when its view is made again.
    pub fn to_end(&self) {
        self.set(f64::INFINITY);
    }

    fn set(&self, at: f64) {
        self.0.store(at.to_bits(), Ordering::Relaxed);
    }

    fn get(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }
}

/// `content` as wide as its room and as high as it wants to be, but no less than the room; what does
/// not fit is reached by scrolling.
///
/// It moves by Masonry's scroll events, a wheel's, and under a finger as a host says with
/// [`drag`](crate::drag). There is no bar: Masonry's own `Portal` has one, which takes the touches at
/// its side.
pub fn scroll<State: 'static, Action: 'static, V: WidgetView<State, Action>>(
    content: V,
) -> Scroll<V, State, Action> {
    Scroll {
        content,
        rolled: None,
        phantom: PhantomData,
    }
}

/// The view [`scroll`] makes.
#[must_use = "View values do nothing unless provided to Xilem."]
pub struct Scroll<V, State, Action> {
    content: V,
    rolled: Option<Rolled>,
    phantom: PhantomData<fn() -> (State, Action)>,
}

impl<V, State, Action> Scroll<V, State, Action> {
    /// It begins where `rolled` says, and tells it wherever it goes; without this, at the top.
    pub fn from(mut self, rolled: &Rolled) -> Self {
        self.rolled = Some(rolled.clone());
        self
    }
}

impl<V, State, Action> ViewMarker for Scroll<V, State, Action> {}
impl<V, State, Action> View<State, Action, ViewCtx> for Scroll<V, State, Action>
where
    State: 'static,
    Action: 'static,
    V: WidgetView<State, Action>,
{
    type Element = Pod<Scrolled>;
    type ViewState = V::ViewState;

    fn build(&self, ctx: &mut ViewCtx, state: &mut State) -> (Self::Element, Self::ViewState) {
        let (content, content_state) = self.content.build(ctx, state);
        let pod = ctx.create_pod(Scrolled {
            content: content.new_widget.erased().to_pod(),
            high: 0.0,
            room: 0.0,
            at: 0.0,
            kept: self.rolled.as_ref().map_or(0.0, Rolled::get),
            rolled: self.rolled.clone(),
            fling: None,
        });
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
        // Another thing may be scrolled here now, or the app has sent this one to an end.
        let widget = &mut *element.widget;
        widget.rolled.clone_from(&self.rolled);
        let kept = self.rolled.as_ref().map_or(widget.kept, Rolled::get);
        if kept != widget.kept {
            widget.fling = None;
            // Within the content as it will be: the layout brings it there.
            widget.kept = kept;
            element.ctx.request_layout();
            element.ctx.request_compose();
            element.ctx.request_accessibility_update();
        }
        let mut content = Scrolled::content_mut(&mut element);
        self.content
            .rebuild(&prev.content, view_state, ctx, content.downcast(), state);
    }

    fn teardown(
        &self,
        view_state: &mut Self::ViewState,
        ctx: &mut ViewCtx,
        mut element: Mut<'_, Self::Element>,
    ) {
        let mut content = Scrolled::content_mut(&mut element);
        self.content.teardown(view_state, ctx, content.downcast());
    }

    fn message(
        &self,
        view_state: &mut Self::ViewState,
        message: &mut MessageCtx,
        mut element: Mut<'_, Self::Element>,
        state: &mut State,
    ) -> MessageResult<Action> {
        let mut content = Scrolled::content_mut(&mut element);
        self.content
            .message(view_state, message, content.downcast(), state)
    }
}

/// How far one step of a wheel, or of who cannot see the screen, goes.
const STEP: f64 = 120.0;

/// The widget of [`Scroll`].
#[doc(hidden)]
#[allow(missing_debug_implementations)]
pub struct Scrolled {
    content: WidgetPod<dyn Widget>,
    /// The content's height, and its room's.
    high: f64,
    room: f64,
    /// How much of the content is above the room.
    at: f64,
    /// The same as it was last moved, which may be more than there is now: with less room it is there again.
    kept: f64,
    /// That, for the app to keep.
    rolled: Option<Rolled>,
    /// It goes on by itself, from here.
    fling: Option<(f64, Fling)>,
}

impl Scrolled {
    fn content_mut<'t>(this: &'t mut WidgetMut<'_, Self>) -> WidgetMut<'t, dyn Widget> {
        this.ctx.get_mut(&mut this.widget.content)
    }

    /// How much of the content does not fit into the room.
    pub(crate) fn beyond(&self) -> f64 {
        (self.high - self.room).max(0.0)
    }

    /// Goes to where `to` of the content is above the room, as far as there is any.
    fn to(&mut self, to: f64) {
        self.at = to.clamp(0.0, self.beyond());
        self.kept = self.at;
        if let Some(rolled) = &self.rolled {
            rolled.set(self.at);
        }
    }

    /// Moved by an event, `by` further down the content; it takes the event if it can move at all.
    fn event(&mut self, ctx: &mut EventCtx<'_>, by: f64) {
        self.fling = None;
        self.to(self.at + by);
        ctx.request_compose();
        ctx.request_accessibility_update();
        if self.beyond() > 0.0 {
            ctx.set_handled();
        }
    }

    /// Stops it where it is; whether it was going.
    pub(crate) fn hold(this: &mut WidgetMut<'_, Self>) -> bool {
        this.widget.fling.take().is_some()
    }

    pub(crate) fn fling(this: &mut WidgetMut<'_, Self>, speed: f64) {
        let fling = Fling::new(speed);
        if fling.progress() == Progress::Moving {
            this.widget.fling = Some((this.widget.at, fling));
            this.ctx.request_anim_frame();
        }
    }
}

impl Widget for Scrolled {
    type Action = NoAction;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        let PointerEvent::Scroll(scroll) = event else {
            return;
        };
        let scale = ctx.scale_factor();
        let both = |v: f64| PhysicalPosition::new(v * scale, v * scale);
        let page = ctx.content_box().height();
        let by = scroll.delta.to_pixel_delta(both(STEP), both(page)).y / scale;
        self.event(ctx, -by);
    }

    fn on_anim_frame(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, interval: u64) {
        let Some((from, mut fling)) = self.fling else {
            return;
        };
        let progress = fling.step(Duration::from_nanos(interval));
        self.to(from + fling.gone());
        ctx.request_compose();
        // At an end there is nothing to go on into.
        let ends = self.at != from + fling.gone();
        self.fling = (progress == Progress::Moving && !ends).then_some((from, fling));
        if self.fling.is_some() {
            ctx.request_anim_frame();
        } else {
            ctx.request_accessibility_update();
        }
    }

    fn on_access_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &AccessEvent,
    ) {
        let by = match event.action {
            accesskit::Action::ScrollUp => -STEP,
            accesskit::Action::ScrollDown => STEP,
            _ => return,
        };
        self.event(ctx, by);
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        // What has the focus, or is to be seen, is brought into the room.
        if let Update::RequestPanToChild(target) = event {
            self.fling = None;
            self.to(self.at.min(target.y0).max(target.y1 - self.room));
            ctx.request_compose();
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
        match len_req {
            LenReq::FitContent(room) if axis == Axis::Horizontal => room,
            // As high as its content, and not higher than there is room.
            LenReq::FitContent(room) => {
                let high = LenDef::MaxContent;
                let cross = LayoutSize::maybe(axis.cross(), cross_length);
                ctx.compute_length(&mut self.content, high, cross, axis, cross_length)
                    .min(room)
            }
            LenReq::MinContent if axis == Axis::Vertical => Length::ZERO,
            _ => ctx.compute_length(
                &mut self.content,
                len_req.into(),
                LayoutSize::maybe(axis.cross(), cross_length),
                axis,
                cross_length,
            ),
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        let wide = LenDef::Fixed(Length::px(size.width));
        let auto = SizeDef::new(wide, LenDef::MaxContent);
        let high = ctx
            .compute_size(&mut self.content, auto, size.into())
            .height
            .max(size.height);
        ctx.run_layout(&mut self.content, Size::new(size.width, high));
        ctx.place_child(&mut self.content, Point::ORIGIN);
        ctx.set_clip_path(size.to_rect());
        (self.high, self.room) = (high, size.height);
        // The end is where it is now.
        match self.kept.is_finite() {
            true => self.at = self.kept.clamp(0.0, self.beyond()),
            false => self.to(self.kept),
        }
    }

    fn compose(&mut self, ctx: &mut ComposeCtx<'_>) {
        // On the display's own pixels, so that letters stay sharp. Masonry's rounding is to logical
        // ones, whole steps of two or three pixels: a list that slows down would be seen to jerk.
        let scale = ctx.scale_factor();
        let at = (self.at * scale).round() / scale;
        ctx.set_animated_child_scroll_translation(&mut self.content, Vec2::new(0.0, -at));
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accessibility_role(&self) -> Role {
        Role::ScrollView
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        node.set_clips_children();
        let beyond = self.beyond();
        node.set_scroll_y_min(0.0);
        node.set_scroll_y_max(beyond);
        node.set_scroll_y(self.at);
        if self.at > 0.0 {
            node.add_action(accesskit::Action::ScrollUp);
        }
        if self.at < beyond {
            node.add_action(accesskit::Action::ScrollDown);
        }
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.content.id()])
    }
}
