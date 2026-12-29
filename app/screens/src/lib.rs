//! The screens of a phone that is a box of its owner's mesh: joining it, its apps, its boxes, and settings.
//!
//! What they show is one plain value, [`State`], and what they ask for is another, [`Wish`]. Whoever has the
//! box fills the one ([`Screens::take`]) and does the other ([`Screens::wishes`]): no box and no system is known
//! here, and the same state draws the same picture anywhere. [`Screens`] is the app (`oxidroid_xilem::App`).
//!
//! One is at the way into a mesh until the box is in one, whatever else; then at three places beside each
//! other, the apps first. An app, a box and what the box says are a step in, and each place keeps where one was
//! in it. The way back is that step, then to the apps, and from there out of the app: out of sight and not
//! ended while the box is to keep running, else as the system does it.
//!
//! The apps of the phone's own ([`Own`]) have their cards below the mesh's. One that is opened draws on the screen itself, over the whole window but a bar, wherever one was.
//! Whoever shows it has the touches on it; the way back is offered to it first.

mod app;
mod apps;
mod badge;
mod boxes;
mod desk;
mod devenvs;
mod finder;
mod ids;
mod join;
mod layout;
mod leaving;
#[cfg(feature = "made-up")]
pub mod made_up;
mod mesh;
mod nav;
mod own;
mod parts;
mod room;
mod says;
mod scan;
mod settings;
mod sprig;
mod state;

pub use app::Screens;
pub use ids::{grouped, told_apart};
pub use layout::Spot;
pub use own::BAR;
pub use sprig::icon;
pub use state::{
    Adds, Arrives, Browser, Comes, Devenv, Draws, From, Health, Held, Here, Instead, Invites, Key,
    Leaves, Line, Made, Member, MeshApp, Own, Place, Relay, Replica, Runs, Scan, Seen, Standing,
    State, Step, WORKBENCH, Way, Wish,
};
