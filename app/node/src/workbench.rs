//! The box's workbench (Bramble's decisions 0096 and 0119): a device in one file that its owner brings to work at, in a
//! terminal. The file stays whoever's brought it ([`Place::workbench`](crate::Place::workbench)); what was worked on is the
//! box's, so another file finds it. What the workbench may do is not said here: that is the node's access core's.

use std::path::Path;
use std::sync::Arc;

pub use bramble_native_host::devenv::Workbench as Says;

use crate::join::sentence;

/// The way out of a box that has one for its workbench alone: public addresses.
pub(crate) const REACH: &str = "any";

/// What its host calls the device ([`Making::device`](bramble_native_host::Making)).
pub(crate) const DEVICE: &str = "workbench";

/// What there is to show of it. Its terminal answers at [`Shown::browser_at`](crate::node::Shown::browser_at) by the name
/// `workbench.localhost`, once the box runs and is in a mesh.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Workbench {
    /// None.
    #[default]
    No,
    /// This one, by what its file says of itself, once it is ready. The box runs already.
    Comes(Arc<Says>, Parts),
    /// This one, by what its file says of itself.
    Here(Arc<Says>),
    /// The box is about to stop and to start again with another, or with none.
    Changes,
    /// The box runs without it, and why.
    Fails(Arc<str>),
}

/// Another workbench, that the box makes ready while it goes on with the one it has, or with none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// This one. With all its parts there, the box stops for it and starts again.
    Comes(Arc<Says>, Parts),
    /// It cannot be had, and why. The box stays with what it has, at its next start too.
    Fails(Arc<str>),
}

/// How many parts of a workbench's code are ready, of all. What is not known yet is none of none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// Those that are.
    pub done: usize,
    /// All of them.
    pub all: usize,
}

impl Parts {
    /// Whether that is all.
    pub(crate) fn ready(self) -> bool {
        self.all > 0 && self.done == self.all
    }
}

/// What this file says of itself, if it is a workbench's; why not, in a sentence.
///
/// # Errors
/// It cannot be read, or is something else.
pub fn read(file: &Path) -> Result<Arc<Says>, String> {
    let says = bramble_native_host::devenv::workbench(file).map(Arc::new);
    says.map_err(|why| {
        // Whoever chose the file knows where it is.
        let path = format!("{}: ", file.display());
        sentence(why.strip_prefix(&path).unwrap_or(&why))
    })
}
