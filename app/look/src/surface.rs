//! Content on a ground: still ([`panel`]) or to be pressed ([`press`]). Two views, one widget.

use std::marker::PhantomData;
use std::time::Duration;

use masonry::accesskit::{self, Node, Role, Toggled};
use masonry::core::keyboard::{Key, NamedKey};
use masonry::core::{
    AccessCtx, AccessEvent, ArcStr, ChildrenIds, CursorIcon, EventCtx, LayoutCtx, MeasureCtx,
    NewWidget, PaintCtx, PointerButton, PointerButtonEvent, PointerEvent, PointerType,
    PropertiesMut, PropertiesRef, QueryCtx, RegisterCtx, TextEvent, Update, UpdateCtx, Widget,
    WidgetMut, WidgetPod, WidgetRef, find_widget_under_pointer,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Axis, Point, Rect, Size, Stroke};
use masonry::layout::{LayoutSize, LenReq, Length, SizeDef};
use masonry::peniko::Color;
use masonry::properties::{Dimensions, Padding};
use motion::{Motion, Moving, Progress};
use xilem_masonry::core::{
    MessageCtx, MessageResult, Mut, View, ViewId, ViewMarker, ViewPathTracker,
};
use xilem_masonry::{Pod, ViewCtx, WidgetView};

use crate::Touch;
use crate::hue::{Hue, over};

/// `content` on a ground, filling it. A ground is given by [`Panel::ground`]; without one there is
/// none to see.
pub fn panel<State: 'static, Action: 'static, V: WidgetView<State, Action>>(
    content: V,
) -> Panel<V, State, Action> {
    Panel {
        content,
        look: Look::default(),
        phantom: PhantomData,
    }
}

/// `content` on a ground, in its middle, to be pressed. Under the finger its ground changes at once
/// and it gives way, as `touch` says, before the app hears of it; a tap too short to be seen is
/// shown all the same. `on_press` is called when the finger is lifted on it.
///
/// One in the content of another is pressed for itself, and that other is then not.
///
/// When the content is only a picture, say what it does by [`Press::label`].
pub fn press<State: 'static, Action: 'static, V: WidgetView<State, Action>, F>(
    content: V,
    touch: Touch,
    on_press: F,
) -> Press<V, F, State, Action>
where
    F: Fn(&mut State) -> Action + Send + Sync + 'static,
{
    Press {
        content,
        touch,
        on_press,
        look: Look::default(),
        label: None,
        on: None,
        phantom: PhantomData,
    }
}

/// The view [`panel`] makes.
#[must_use = "View values do nothing unless provided to Xilem."]
pub struct Panel<V, State, Action> {
    content: V,
    look: Look,
    phantom: PhantomData<fn() -> (State, Action)>,
}

/// The view [`press`] makes.
#[must_use = "View values do nothing unless provided to Xilem."]
pub struct Press<V, F, State, Action> {
    content: V,
    touch: Touch,
    on_press: F,
    look: Look,
    label: Option<ArcStr>,
    on: Option<bool>,
    phantom: PhantomData<fn() -> (State, Action)>,
}

/// What both views say of their ground.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    pad: Padding,
    size: Dimensions,
    round: Length,
    ground: Color,
    /// A line along the inside of the ground's edge.
    edge: Option<Color>,
    /// How much of it the ground covers; none, and it is all.
    face: Option<Size>,
    motion: Motion,
    /// It comes up from the window's lower edge, over what is then not to be used: only its upper
    /// corners are round, and it is spoken as a dialog.
    dialog: bool,
    /// Such a dialog stands free of the window's edges: all its corners are round.
    free: bool,
    /// Room alone, set when it is made and never changed: a finger beside its content reaches what
    /// lies under it.
    through: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            pad: Padding::ZERO,
            size: Dimensions::AUTO,
            round: Length::ZERO,
            ground: Color::TRANSPARENT,
            edge: None,
            face: None,
            motion: Motion::Still,
            dialog: false,
            free: false,
            through: false,
        }
    }
}

/// The setters of both views.
macro_rules! look_setters {
    () => {
        /// Room between its edge and the content.
        pub fn pad(mut self, by: impl Into<Padding>) -> Self {
            self.look.pad = by.into();
            self
        }

        /// Its width and its height; without this, as large as its content and the room about it.
        pub fn size(mut self, side: Length) -> Self {
            self.look.size = side.into();
            self
        }

        /// How round its corners are; at most half its shorter side.
        pub fn round(mut self, by: Length) -> Self {
            self.look.round = by;
            self
        }

        /// The colour under the content.
        pub fn ground(mut self, color: Color) -> Self {
            self.look.ground = color;
            self
        }

        /// A line in `color` along the ground's edge, for a ground that may lie on another of about
        /// its lightness.
        pub fn edge(mut self, color: Color) -> Self {
            self.look.edge = Some(color);
            self
        }

        /// `then`, if `on`.
        pub fn when(self, on: bool, then: impl FnOnce(Self) -> Self) -> Self {
            if on { then(self) } else { self }
        }
    };
}

impl<V, State, Action> Panel<V, State, Action> {
    look_setters!();

    /// See [`Look::dialog`].
    pub(crate) fn dialog(mut self) -> Self {
        self.look.dialog = true;
        self
    }

    /// See [`Look::free`].
    pub(crate) fn free(mut self) -> Self {
        self.look.free = true;
        self
    }

    /// See [`Look::through`].
    pub(crate) fn touched_through(mut self) -> Self {
        self.look.through = true;
        self
    }

    /// How a changed ground is travelled to; without this, at once.
    pub fn moves(mut self, how: Motion) -> Self {
        self.look.motion = how;
        self
    }
}

impl<V, F, State, Action> Press<V, F, State, Action> {
    look_setters!();

    /// How a changed ground is travelled to; without this, at once.
    pub fn moves(mut self, how: Motion) -> Self {
        self.look.motion = how;
        self
    }

    /// The ground is only so wide and so high, in the middle at the top: for a drawing with its word
    /// under it, pressed as one.
    pub fn face(mut self, wide: Length, high: Length) -> Self {
        self.look.face = Some(Size::new(wide.get(), high.get()));
        self
    }

    /// What is spoken for it, for who does not see it.
    pub fn label(mut self, spoken: impl Into<ArcStr>) -> Self {
        self.label = Some(spoken.into());
        self
    }

    /// Makes it a switch, and says whether it is on: it is then spoken as one. How that looks is
    /// said with [`when`](Self::when).
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }
}

impl<V, State, Action> ViewMarker for Panel<V, State, Action> {}
impl<V, State, Action> View<State, Action, ViewCtx> for Panel<V, State, Action>
where
    State: 'static,
    Action: 'static,
    V: WidgetView<State, Action>,
{
    type Element = Pod<Surface>;
    type ViewState = V::ViewState;

    fn build(&self, ctx: &mut ViewCtx, state: &mut State) -> (Self::Element, Self::ViewState) {
        let (content, content_state) = self.content.build(ctx, state);
        let pod = Surface::pod(ctx, content.new_widget, &self.look, None);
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
        Surface::set_look(&mut element, ctx, &self.look, &prev.look);
        let mut content = Surface::content_mut(&mut element);
        self.content
            .rebuild(&prev.content, view_state, ctx, content.downcast(), state);
    }

    fn teardown(
        &self,
        view_state: &mut Self::ViewState,
        ctx: &mut ViewCtx,
        mut element: Mut<'_, Self::Element>,
    ) {
        let mut content = Surface::content_mut(&mut element);
        self.content.teardown(view_state, ctx, content.downcast());
    }

    fn message(
        &self,
        view_state: &mut Self::ViewState,
        message: &mut MessageCtx,
        mut element: Mut<'_, Self::Element>,
        state: &mut State,
    ) -> MessageResult<Action> {
        let mut content = Surface::content_mut(&mut element);
        self.content
            .message(view_state, message, content.downcast(), state)
    }
}

/// The step of a view's path from a [`Press`] to its content; the press itself has none.
const CONTENT: ViewId = ViewId::new(0x7072_6573);

impl<V, F, State, Action> ViewMarker for Press<V, F, State, Action> {}
impl<V, F, State, Action> View<State, Action, ViewCtx> for Press<V, F, State, Action>
where
    State: 'static,
    Action: 'static,
    V: WidgetView<State, Action>,
    F: Fn(&mut State) -> Action + Send + Sync + 'static,
{
    type Element = Pod<Surface>;
    type ViewState = V::ViewState;

    fn build(&self, ctx: &mut ViewCtx, state: &mut State) -> (Self::Element, Self::ViewState) {
        let (content, content_state) = ctx.with_id(CONTENT, |ctx| self.content.build(ctx, state));
        let pressing = Pressing {
            label: self.label.clone(),
            on: self.on,
            touch: self.touch,
            depth: Moving::at(0.0),
            veil: Moving::at(0.0),
            finger: false,
            hover: false,
            keys: None,
            lifted: false,
            left: Duration::ZERO,
            frames: 0,
        };
        let pod = ctx.with_action_widget(|ctx| {
            Surface::pod(ctx, content.new_widget, &self.look, Some(pressing))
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
        Surface::set_look(&mut element, ctx, &self.look, &prev.look);
        if self.touch != prev.touch {
            Surface::set_touch(&mut element, self.touch);
        }
        if (&self.label, self.on) != (&prev.label, prev.on) {
            Surface::set_spoken(&mut element, self.label.clone(), self.on);
        }
        ctx.with_id(CONTENT, |ctx| {
            let mut content = Surface::content_mut(&mut element);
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
            let mut content = Surface::content_mut(&mut element);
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
                let mut content = Surface::content_mut(&mut element);
                self.content
                    .message(view_state, message, content.downcast(), state)
            }
            Some(_) => MessageResult::Stale,
            None => match message.take_message::<Pressed>() {
                Some(_) => MessageResult::Action((self.on_press)(state)),
                None => MessageResult::Stale,
            },
        }
    }
}

/// What is sent among Masonry's actions when something is pressed, before its `on_press` is called:
/// what draws the interface knows by it when to make a tick under the finger.
#[derive(Debug)]
pub struct Pressed;

/// How wide the line along an edge is.
const LINE: f64 = 2.0;
/// And that along the edge of what the keys come to.
const RING: f64 = 3.0;
/// However small it is, it does not become smaller under a finger than this part of itself.
const LEAST: f64 = 0.85;

/// The widget of both views.
#[doc(hidden)]
#[allow(missing_debug_implementations)]
pub struct Surface {
    content: WidgetPod<dyn Widget>,
    round: Length,
    ground: Hue,
    edge: Option<Color>,
    face: Option<Size>,
    motion: Motion,
    dialog: bool,
    free: bool,
    through: bool,
    /// None for a panel.
    pressing: Option<Pressing>,
}

struct Pressing {
    label: Option<ArcStr>,
    /// None when it is no switch.
    on: Option<bool>,
    touch: Touch,
    /// How far its edges have given way, in logical pixels.
    depth: Moving<f64>,
    /// How much of the pressed ground is seen, from 0 to 1.
    veil: Moving<f64>,
    /// Whether a finger is on it.
    finger: bool,
    /// Whether a mouse is over it.
    hover: bool,
    /// Whether the keys come to it, and that is to be seen: not where a finger or a mouse has just pressed it.
    keys: Option<bool>,
    /// Whether the finger that goes now was lifted on it: a tap, and not taken away.
    lifted: bool,
    /// How much longer it looks pressed at the least.
    left: Duration,
    /// The frames since the finger came, as far as two: one has then been drawn.
    frames: u8,
}

impl Pressing {
    /// A finger came, or went.
    fn finger(&mut self, on: bool) {
        if on == self.finger {
            return;
        }
        self.finger = on;
        if on {
            self.veil.go(1.0, Motion::Still);
            self.depth.go(self.touch.give.get(), self.touch.down);
            self.left = self.touch.hold;
            self.frames = 0;
        } else {
            if !self.lifted {
                self.left = Duration::ZERO;
            }
            self.let_go();
        }
        self.lifted = false;
    }

    /// Whether it looks pressed for longer than the finger was on it.
    fn holds(&self) -> bool {
        self.veil.target() > 0.0 && !self.left.is_zero()
    }

    /// Springs back, if nothing keeps it.
    fn let_go(&mut self) {
        if !self.finger && self.veil.target() > 0.0 && !self.holds() {
            self.veil.go(0.0, self.touch.fade);
            self.depth.go(0.0, self.touch.up);
        }
    }

    fn step(&mut self, by: Duration) {
        let _ = (self.depth.step(by), self.veil.step(by));
        self.frames = (self.frames + 1).min(2);
        // However long the frame took, one was drawn with it pressed.
        if self.frames == 2 {
            self.left = self.left.saturating_sub(by);
        }
        self.let_go();
    }

    fn progress(&self) -> Progress {
        let still =
            self.depth.progress() == Progress::Rest && self.veil.progress() == Progress::Rest;
        if still && !self.holds() {
            Progress::Rest
        } else {
            Progress::Moving
        }
    }
}

impl Surface {
    fn pod(
        ctx: &mut ViewCtx,
        content: NewWidget<impl Widget + ?Sized>,
        look: &Look,
        pressing: Option<Pressing>,
    ) -> Pod<Surface> {
        let mut pod = ctx.create_pod(Surface {
            content: content.erased().to_pod(),
            round: look.round,
            ground: Hue::at(look.ground),
            edge: look.edge,
            face: look.face,
            motion: look.motion,
            dialog: look.dialog,
            free: look.free,
            through: look.through,
            pressing,
        });
        // The padding and the size every widget of Masonry's has, and lays itself out by.
        pod.new_widget.properties.insert(look.pad);
        pod.new_widget.properties.insert(look.size);
        pod
    }

    fn content_mut<'t>(this: &'t mut WidgetMut<'_, Self>) -> WidgetMut<'t, dyn Widget> {
        this.ctx.get_mut(&mut this.widget.content)
    }

    fn set_spoken(this: &mut WidgetMut<'_, Self>, label: Option<ArcStr>, on: Option<bool>) {
        if let Some(pressing) = &mut this.widget.pressing {
            pressing.label = label;
            pressing.on = on;
            this.ctx.request_accessibility_update();
        }
    }

    fn set_touch(this: &mut WidgetMut<'_, Self>, touch: Touch) {
        let size = this.ctx.border_box().size();
        let widget = &mut *this.widget;
        let Some(pressing) = &mut widget.pressing else {
            return;
        };
        pressing.touch = touch;
        if touch.hold.is_zero() {
            pressing.left = Duration::ZERO;
            pressing.let_go();
        }
        for (moving, how) in [
            (&mut pressing.depth, touch.up),
            (&mut pressing.veil, touch.fade),
        ] {
            if how == Motion::Still {
                moving.finish();
            }
        }
        this.ctx.set_transform(widget.place(size));
        this.ctx.request_paint_only();
    }

    fn set_look(this: &mut WidgetMut<'_, Self>, ctx: &mut ViewCtx, look: &Look, prev: &Look) {
        if look == prev {
            return;
        }
        // Marked as changed, so that Xilem's own setters about this view are held against them again.
        let id = this.ctx.widget_id();
        if look.pad != prev.pad {
            this.insert_prop(look.pad);
            ctx.mark_prop_changed::<Padding>(id);
        }
        if look.size != prev.size {
            this.insert_prop(look.size);
            ctx.mark_prop_changed::<Dimensions>(id);
        }
        let widget = &mut *this.widget;
        widget.edge = look.edge;
        widget.face = look.face;
        widget.round = look.round;
        widget.motion = look.motion;
        widget.ground.go(look.ground, look.motion);
        this.ctx.request_paint_only();
        if widget.progress() == Progress::Moving {
            this.ctx.request_anim_frame();
        }
    }

    fn progress(&self) -> Progress {
        let pressing = self.pressing.as_ref().map(Pressing::progress);
        match (self.ground.progress(), pressing) {
            (Progress::Rest, None | Some(Progress::Rest)) => Progress::Rest,
            _ => Progress::Moving,
        }
    }

    /// It gives way towards its middle, by a distance: a share would not be seen of a small one, and
    /// be too much of a large one.
    fn place(&self, size: Size) -> Affine {
        let depth = self.pressing.as_ref().map_or(0.0, |p| p.depth.value());
        let half = size.max_side() / 2.0;
        if depth == 0.0 || half <= 0.0 {
            return Affine::IDENTITY;
        }
        let part = (1.0 - depth / half).max(LEAST);
        Affine::scale_about(part, (size.to_vec2() / 2.0).to_point())
    }

    /// The colour under the content: the ground, and a step towards the ink while it is pressed.
    fn color(&self) -> Color {
        let ground = self.ground.color();
        let Some(p) = &self.pressing else {
            return ground;
        };
        let hover = if p.hover { p.touch.hover } else { 0.0 };
        match hover.max(p.touch.veil * p.veil.value() as f32) {
            veil if veil > 0.0 => over(p.touch.ink.multiply_alpha(veil), ground),
            _ => ground,
        }
    }

    /// The finger came, went, or slid off or on again.
    fn fingered(&mut self, ctx: &mut UpdateCtx<'_>) {
        let size = ctx.border_box().size();
        let Some(pressing) = &mut self.pressing else {
            return;
        };
        pressing.finger(ctx.is_active() && ctx.is_hovered());
        ctx.set_transform(self.place(size));
        ctx.request_paint_only();
        if self.progress() == Progress::Moving {
            ctx.request_anim_frame();
        }
    }
}

impl Widget for Surface {
    type Action = Pressed;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        if self.pressing.is_none() {
            return;
        }
        match event {
            PointerEvent::Move(moved) => {
                let mouse = moved.pointer.pointer_type == PointerType::Mouse;
                if let Some(pressing) = &mut self.pressing
                    && mouse != pressing.hover
                    && ctx.is_hovered()
                {
                    pressing.hover = mouse;
                    ctx.request_paint_only();
                }
            }
            PointerEvent::Down(PointerButtonEvent {
                button: None | Some(PointerButton::Primary),
                ..
            }) => {
                if let Some(pressing) = &mut self.pressing {
                    pressing.keys = Some(false);
                }
                ctx.request_focus();
                ctx.capture_pointer();
                ctx.set_handled();
            }
            PointerEvent::Up(PointerButtonEvent {
                button: None | Some(PointerButton::Primary),
                ..
            }) => {
                if ctx.is_active() && ctx.is_hovered() {
                    if let Some(pressing) = &mut self.pressing {
                        pressing.lifted = true;
                    }
                    ctx.submit_action::<Pressed>(Pressed);
                }
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        if self.pressing.is_none() {
            return;
        }
        let presses = |key: &Key| {
            *key == Key::Named(NamedKey::Enter) || matches!(key, Key::Character(c) if c == " ")
        };
        // Whoever presses it with a key sees where the keys go from now on.
        if let TextEvent::Keyboard(key) = event
            && key.state.is_down()
            && let Some(pressing) = &mut self.pressing
            && pressing.keys == Some(false)
        {
            pressing.keys = Some(true);
            ctx.request_paint_only();
        }
        if let TextEvent::Keyboard(key) = event
            && key.state.is_up()
            && presses(&key.key)
        {
            ctx.submit_action::<Pressed>(Pressed);
            ctx.set_handled();
        }
    }

    fn on_access_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &AccessEvent,
    ) {
        if self.pressing.is_some() && event.action == accesskit::Action::Click {
            ctx.submit_action::<Pressed>(Pressed);
        }
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        if matches!(event, Update::ActiveChanged(_) | Update::HoveredChanged(_)) {
            self.fingered(ctx);
        }
        let Some(pressing) = &mut self.pressing else {
            return;
        };
        match event {
            Update::HoveredChanged(false) => pressing.hover = false,
            Update::FocusChanged(on) => {
                pressing.keys = on.then(|| pressing.keys.unwrap_or(true));
                ctx.request_paint_only();
            }
            _ => {}
        }
    }

    fn on_anim_frame(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, interval: u64) {
        let by = Duration::from_nanos(interval);
        if self.ground.progress() == Progress::Moving {
            let _ = self.ground.step(by);
            ctx.request_paint_only();
        }
        if let Some(pressing) = &mut self.pressing
            && pressing.progress() == Progress::Moving
        {
            pressing.step(by);
            let size = ctx.border_box().size();
            ctx.set_transform(self.place(size));
            ctx.request_paint_only();
        }
        if self.progress() == Progress::Moving {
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
        let inner = if self.pressing.is_some() {
            ctx.compute_size(&mut self.content, SizeDef::fit(size), size.into())
        } else {
            size
        };
        ctx.run_layout(&mut self.content, inner);
        let corner = ((size - inner).to_vec2() * 0.5).to_point();
        ctx.place_child(&mut self.content, corner);
        ctx.derive_baselines(&self.content);
    }

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        let color = self.color();
        let room = match self.face {
            Some(face) => {
                let room = ctx.content_box();
                let corner = (room.center().x - face.width / 2.0, room.y0);
                Rect::from_origin_size(corner, face)
            }
            None => ctx.border_box(),
        };
        let round = self.round.get().min(room.size().min_side() / 2.0);
        if color.components[3] <= 0.0 {
            // Nothing under the content.
        } else if self.dialog && !self.free {
            let upper = room.to_rounded_rect((round, round, 0.0, 0.0));
            painter.fill(upper, color).draw();
        } else if round > 0.0 {
            painter.fill(room.to_rounded_rect(round), color).draw();
        } else {
            painter.fill_rect(room, color);
        }
        if let Some(edge) = self.edge {
            let line = room.inset(-LINE / 2.0);
            let line = line.to_rounded_rect((round - LINE / 2.0).max(0.0));
            painter.stroke(line, &Stroke::new(LINE), edge).draw();
        }
        if let Some(pressing) = &self.pressing
            && pressing.keys == Some(true)
        {
            let line = room.inset(-RING / 2.0);
            let line = line.to_rounded_rect((round - RING / 2.0).max(0.0));
            let focus = pressing.touch.focus;
            painter.stroke(line, &Stroke::new(RING), focus).draw();
        }
    }

    fn accessibility_role(&self) -> Role {
        match self.pressing {
            Some(_) => Role::Button,
            None if self.dialog => Role::Dialog,
            None => Role::GenericContainer,
        }
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        if self.dialog {
            node.set_modal();
        }
        if let Some(pressing) = &self.pressing {
            node.add_action(accesskit::Action::Click);
            if let Some(label) = &pressing.label {
                node.set_label(&**label);
            }
            if let Some(on) = pressing.on {
                node.set_toggled(Toggled::from(on));
            }
        }
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.content.id()])
    }

    fn propagates_pointer_interaction(&self) -> bool {
        self.pressing.is_none()
    }

    /// Nothing in it is under the finger but another that is pressed for itself.
    fn find_widget_under_pointer<'c>(
        &'c self,
        ctx: QueryCtx<'c>,
        pos: Point,
    ) -> Option<WidgetRef<'c, dyn Widget>> {
        if self.pressing.is_some() && ctx.bounding_box().contains(pos) {
            let content = ctx.get(self.content.id());
            let found = content.find_widget_under_pointer(pos);
            let presses = |found: &WidgetRef<'_, dyn Widget>| {
                let surface = found.downcast::<Surface>();
                surface.is_some_and(|surface| surface.inner().pressing.is_some())
            };
            if let Some(found) = found.filter(presses) {
                return Some(found);
            }
        }
        find_widget_under_pointer(self, ctx, pos)
    }

    fn accepts_pointer_interaction(&self) -> bool {
        !self.through
    }

    fn accepts_focus(&self) -> bool {
        self.pressing.is_some()
    }

    fn get_cursor(&self, _: &QueryCtx<'_>, _: Point) -> CursorIcon {
        match self.pressing {
            Some(_) => CursorIcon::Pointer,
            None => CursorIcon::Default,
        }
    }
}
