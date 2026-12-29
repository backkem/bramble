//! What comes up over a screen from below ([`sheet`]).

use masonry::layout::{AsUnit, Dim, Length, UnitPoint};
use masonry::peniko::Color;
use masonry::properties::Padding;
use xilem_masonry::WidgetView;
use xilem_masonry::style::Style;
use xilem_masonry::view::{ZStackExt, flex_row, zstack};

use crate::{Leaving, Motion, Side, Theme, Touch, leave, panel, press, scroll};

/// All of the window over a screen, to be pressed there.
fn veil<State: 'static, Action: 'static, F>(
    on_close: F,
    t: &Theme,
) -> impl WidgetView<State, Action> + use<State, Action, F>
where
    F: Fn(&mut State) -> Action + Send + Sync + 'static,
{
    // A step in the colour of all of the screen would be a flash.
    let still = Touch {
        veil: 0.0,
        hover: 0.0,
        give: 0.px(),
        down: Motion::Still,
        up: Motion::Still,
        fade: Motion::Still,
        ..t.touch(Color::TRANSPARENT)
    };
    press(flex_row(()), still, on_close)
        .label("Close")
        .dims(Dim::Stretch)
}

/// What a [`sheet`] is on a phone, for a window that is wider: `content` in its middle, at most `wide`, on a ground of its
/// own, `free` of the window's edges. It is there at once, and gone at once.
pub fn dialog<State: 'static, Action: 'static, V, F>(
    content: V,
    wide: Length,
    free: Padding,
    on_close: F,
    t: &Theme,
) -> impl WidgetView<State, Action> + use<State, Action, V, F>
where
    V: WidgetView<State, Action>,
    F: Fn(&mut State) -> Action + Send + Sync + 'static,
{
    let shade = t.shade;
    let t = t.raised();
    let raised = panel(scroll(panel(content).pad(Padding::all(28.px()))))
        .round(32.px())
        .ground(t.ground)
        .dialog()
        .free()
        .width(wide);
    let raised = panel(raised).pad(free).touched_through();
    let shade = panel(flex_row(()))
        .ground(shade)
        .touched_through()
        .dims(Dim::Stretch);
    zstack((shade, veil(on_close, &t), raised)).dims(Dim::Stretch)
}

/// `content` on a ground of its own along the window's lower edge, as high as it is; the screen
/// under it is in the shade, and pressed there `on_close` is called. Put it over the screen in a
/// `zstack` as large as the window.
///
/// Make `content` with [`Theme::raised`]: by night what lies above a screen is lighter.
/// `free` is what it keeps clear of: the window's edges beside and under it; and above, how much of
/// the screen is seen however high it is. What does not fit is scrolled to.
/// It comes up over the lower edge and leaves over it, as `leaving` says; out of sight, `on_gone` is
/// called.
pub fn sheet<State: 'static, Action: 'static, V, F, G>(
    content: V,
    free: Padding,
    leaving: Leaving,
    on_close: F,
    on_gone: G,
    t: &Theme,
) -> impl WidgetView<State, Action> + use<State, Action, V, F, G>
where
    V: WidgetView<State, Action>,
    F: Fn(&mut State) -> Action + Send + Sync + 'static,
    G: Fn(&mut State) -> Action + Send + Sync + 'static,
{
    let below = *t;
    let t = t.raised();
    let veil = veil(on_close, &t);
    let inside = Padding {
        top: 28.px(),
        ..free
    };
    let raised = panel(scroll(panel(content).pad(inside)))
        .round(t.round.card)
        .ground(t.ground)
        .dialog();
    let room = panel(raised).pad(Padding::top(free.top)).touched_through();
    let all = zstack((veil, room.alignment(UnitPoint::BOTTOM))).dims(Dim::Stretch);
    leave(all, Side::Down, leaving, on_gone, &below).over()
}
