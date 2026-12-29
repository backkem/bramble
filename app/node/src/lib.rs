//! A person's own box behind the app's screens (`screens`), on a phone or a computer: one Bramble box, run by
//! `bramble-native-host` on a thread of its own, the ways into a mesh and out of it, letting others in, and what there is
//! to show of all that.
//!
//! [`Node`] is the box and what it said; [`Home`] does what the screens wish ([`screens::Wish`]), each on a thread of
//! its own, so that nobody who draws waits for it. No system is known here: what is asked of one comes by [`Place`], by
//! [`join::Device`] and by what a caller hands over.
//!
//! **Secrets.** What a code is made of, the owner's key and the root it gives are in no line, in no error and in no
//! picture: a line that comes from outside is spoken of by its number.

#![forbid(unsafe_code)]

pub mod adding;
pub mod away;
pub mod bench;
pub mod devenv;
pub mod entry;
mod heard;
mod home;
mod invite;
pub mod join;
pub mod keys;
pub mod naming;
pub mod node;
mod overview;
pub mod views;
pub mod workbench;

pub use bench::Bench;
pub use home::Home;
pub use node::{Node, Place, Reach};
pub use views::{Opens, View};
pub use workbench::{Next, Workbench};
