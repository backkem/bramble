//! A thin layer on Xilem for the screens of Bramble's app: what they are coloured and spaced by, a surface
//! that can be pressed, and the drawings.
//!
//! - [`Theme`]: the tokens, light and dark, and the one switch for motion. A view function takes it
//!   as an argument.
//! - [`panel`] and [`press`]: content on a ground, still or to be pressed. What is pressed answers
//!   the finger by itself, as its [`Touch`] says.
//! - [`list`], [`row`], [`two`] and [`tabs`]: what stands in rows, and what is chosen of several.
//! - [`heading`], [`tile`] and [`knob`]: what is over the rows, at the head of one, and at its end.
//! - [`bar`]: an app's places, under its screens.
//! - [`Mark`]: how an app of the mesh is drawn.
//! - [`button`]: a word to press.
//! - [`sheet`] and [`dialog`]: what comes over a screen, on a phone and in a wide window.
//! - [`leave()`]: what leaves the screen, by itself or led by the finger that goes back.
//! - [`scroll`]: content higher than its room, moved by a finger.
//! - [`words`] and [`title`]: text, as large as the system has its letters.
//! - [`icon`], with the drawings in [`art`].
//! - [`Drawn`]: this look to the host of an app (`oxidroid_xilem::App::Look`).
//!
//! All of them are Xilem views and mix with its own; state and layout are plain Xilem. A
//! setter returns the type it was called on, so a style under a condition is a `when`:
//!
//! ```
//! use look::{Theme, art, icon, press};
//! use xilem_masonry::WidgetView;
//!
//! struct Lamp { on: bool }
//!
//! fn switch(lamp: &Lamp, t: &Theme) -> impl WidgetView<Lamp> + use<> {
//!     let ink = if lamp.on { t.lit.ink } else { t.ink };
//!     press(icon(art::MOON, ink), t.touch(ink), |lamp: &mut Lamp| lamp.on = !lamp.on)
//!         .label("Lamp")
//!         .pad(t.space.l)
//!         .round(t.round.full)
//!         .ground(t.chip)
//!         .when(lamp.on, |b| b.ground(t.lit.ground))
//!         .moves(t.motion.quick)
//! }
//! ```
//!
//! Motion is said in a view and run in its widget: a view gives a target and a [`Motion`], and the
//! widget asks for frames only until it is there. No view is made again for a frame.

#![forbid(unsafe_code)]

pub mod art;
mod bar;
mod button;
mod field;
mod hosted;
mod hue;
mod icon;
mod leave;
mod list;
mod mark;
mod scroll;
mod sheet;
mod status;
mod surface;
mod text;
mod theme;
pub mod tree;

pub use bar::{bar, place};
pub use button::button;
pub use field::field;
pub use hosted::{Drawn, Scrolls};
pub use icon::{Icon, icon};
pub use leave::{Leave, Leaving, Side, leave};
pub use list::{heading, knob, list, row, tabs, tile, two};
pub use mark::Mark;
pub use motion::Motion;
pub use oxidroid_xilem::Letters;
pub use scroll::{Rolled, Scroll, scroll};
pub use sheet::{dialog, sheet};
pub use status::{Doing, status};
pub use surface::{Panel, Press, Pressed, panel, press};
pub use text::{letter, title, words};
pub use theme::{Corners, Motions, Raised, Space, Theme, Tint, Touch};
