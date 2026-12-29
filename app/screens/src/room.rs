//! A place that holds still while what it shows changes ([`room`]).

use std::marker::PhantomData;

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, LayoutCtx, MeasureCtx, NewWidget, PaintCtx, PropertiesRef, RegisterCtx,
    Widget, WidgetMut, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Size};
use masonry::layout::{LayoutSize, LenReq, Length};
use xilem_masonry::core::{
    MessageCtx, MessageResult, Mut, View, ViewId, ViewMarker, ViewPathTracker,
};
use xilem_masonry::{Pod, ViewCtx, WidgetView};

/// `shown` at the top of a room as high as it or `most` would be, whichever is higher. `most` is all that
/// may ever be shown there, in a stack: it is measured, and neither drawn nor said.
pub(crate) fn room<S: 'static, A: 'static, V, M>(shown: V, most: M) -> Room<V, M, S, A>
where
    V: WidgetView<S, A>,
    M: WidgetView<S, A>,
{
    Room {
        shown,
        most,
        phantom: PhantomData,
    }
}

/// The view [`room`] makes.
pub(crate) struct Room<V, M, S, A> {
    shown: V,
    most: M,
    phantom: PhantomData<fn() -> (S, A)>,
}

const SHOWN: ViewId = ViewId::new(0x726f_6f00);
const MOST: ViewId = ViewId::new(0x726f_6f01);

impl<V, M, S, A> ViewMarker for Room<V, M, S, A> {}
impl<V, M, S, A> View<S, A, ViewCtx> for Room<V, M, S, A>
where
    S: 'static,
    A: 'static,
    V: WidgetView<S, A>,
    M: WidgetView<S, A>,
{
    type Element = Pod<Holds>;
    type ViewState = (V::ViewState, M::ViewState);

    fn build(&self, ctx: &mut ViewCtx, state: &mut S) -> (Self::Element, Self::ViewState) {
        let (shown, a) = ctx.with_id(SHOWN, |ctx| self.shown.build(ctx, state));
        let (most, b) = ctx.with_id(MOST, |ctx| self.most.build(ctx, state));
        let holds = Holds::new(shown.new_widget, most.new_widget);
        (ctx.create_pod(holds), (a, b))
    }

    fn rebuild(
        &self,
        prev: &Self,
        (a, b): &mut Self::ViewState,
        ctx: &mut ViewCtx,
        mut element: Mut<'_, Self::Element>,
        state: &mut S,
    ) {
        ctx.with_id(SHOWN, |ctx| {
            let mut shown = Holds::shown(&mut element);
            self.shown
                .rebuild(&prev.shown, a, ctx, shown.downcast(), state);
        });
        ctx.with_id(MOST, |ctx| {
            let mut most = Holds::most(&mut element);
            self.most
                .rebuild(&prev.most, b, ctx, most.downcast(), state);
        });
    }

    fn teardown(
        &self,
        (a, b): &mut Self::ViewState,
        ctx: &mut ViewCtx,
        mut element: Mut<'_, Self::Element>,
    ) {
        ctx.with_id(SHOWN, |ctx| {
            let mut shown = Holds::shown(&mut element);
            self.shown.teardown(a, ctx, shown.downcast());
        });
        ctx.with_id(MOST, |ctx| {
            let mut most = Holds::most(&mut element);
            self.most.teardown(b, ctx, most.downcast());
        });
    }

    fn message(
        &self,
        (a, _): &mut Self::ViewState,
        message: &mut MessageCtx,
        mut element: Mut<'_, Self::Element>,
        state: &mut S,
    ) -> MessageResult<A> {
        match message.take_first() {
            Some(SHOWN) => {
                let mut shown = Holds::shown(&mut element);
                self.shown.message(a, message, shown.downcast(), state)
            }
            // What is not there is not pressed.
            _ => MessageResult::Stale,
        }
    }
}

/// The widget of [`Room`].
pub(crate) struct Holds {
    shown: WidgetPod<dyn Widget>,
    most: WidgetPod<dyn Widget>,
}

impl Holds {
    fn new(shown: NewWidget<impl Widget + ?Sized>, most: NewWidget<impl Widget + ?Sized>) -> Self {
        Holds {
            shown: shown.erased().to_pod(),
            most: most.erased().to_pod(),
        }
    }

    fn shown<'t>(this: &'t mut WidgetMut<'_, Self>) -> WidgetMut<'t, dyn Widget> {
        this.ctx.get_mut(&mut this.widget.shown)
    }

    fn most<'t>(this: &'t mut WidgetMut<'_, Self>) -> WidgetMut<'t, dyn Widget> {
        this.ctx.get_mut(&mut this.widget.most)
    }
}

impl Widget for Holds {
    type Action = masonry::core::NoAction;

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.shown);
        ctx.register_child(&mut self.most);
    }

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let context = LayoutSize::maybe(axis.cross(), cross_length);
        let mut most = Length::ZERO;
        for child in [&mut self.shown, &mut self.most] {
            let long = ctx.compute_length(child, len_req.into(), context, axis, cross_length);
            most = most.max(long);
        }
        most
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        ctx.set_stashed(&mut self.most, true);
        ctx.run_layout(&mut self.shown, size);
        ctx.place_child(&mut self.shown, Point::ORIGIN);
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.shown.id(), self.most.id()])
    }
}
