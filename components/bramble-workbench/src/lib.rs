//! A box's workbench: a Linux system in a device of the box, its terminal one page on the box's
//! own machine, its home kept on the device's disk (decision 0096).
//!
//! The device is what a box's owner brings: this component, and beside it the files it runs from
//! ([`settings`]), its root filesystem image among them. It runs one program on a console, whose
//! output every page that is open shows and which every page types into ([`screen`], [`page`]).
//! What the program keeps under the paths the settings name is on the device's own disk within
//! about a second of being written ([`home`]), so that the next start, of this version or of
//! another over the same disk, finds it. It reaches what its node's access core lets it reach:
//! its sockets are `bramble-tcp-out`'s in the composition, each connect a tunnel through the node.
//!
//! A device beside a workbench (decision 0096, section 5) is the same component with no page: its box
//! gives it no `listen`, and what its program serves is on the program's own port.
//!
//! wasmshim's node is embedded as a library ([`wasmshim`]). What runs in it is the owner's.
//!
//! [`wasmshim`]: https://github.com/backkem/wasmshim

pub mod home;
pub mod page;
pub mod pause;
pub mod screen;
pub mod settings;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

/// The disk what lasts is on, unless the box names another (`disk`).
pub const DISK: &str = "workbench";
/// The disk of the files the workbench came with, which nothing writes, unless the box names another
/// (`app.bramble.files`).
pub const FILES: &str = "workbench-files";
/// The settings' name among those files.
pub const SETTINGS: &str = "settings";
/// What the device's own settings from its node start with (`wasi:config`): `listen`, where its page
/// is served, `store`, where the node answers for the apps deployed from here, `roots`, the owner's
/// certificate authorities, `disk`, its disk's name,
/// `hosts`, further lines of the guest's `/etc/hosts`, a comma between, and `zone`, the machine's time zone
/// (`settings::Zone`).
pub const CONFIG: &str = "app.bramble-workbench.";
