//! The native host of a Bramble box as a library: wasmnet's fabric with the composed node in one
//! process, paced by the wall clock, the node's disks kept as files, its edge a tunnel of frames
//! to other hosts over UDP (decisions 0051 and 0053).
//!
//! One host, used by every program that runs a box natively: `brambled` is its program, and the
//! phone's app another (decision 0086). What a box is comes from `bramble-box`
//! (decision 0057); this crate builds it on wasmnet's fabric and runs it.
//!
//! **What a host is given.** The box's [`Settings`] (its directory, its number, what it is set to
//! do), and an [`Embedder`]: its [`Components`] (a directory, checked against its manifest), a
//! [`Compiler`] (how a component becomes machine code, with a compile cache in a directory the
//! embedder names, or none), its [`Edge`] if it has one, and its [`Console`]. [`Inputs::new`]
//! gives the run's inputs and a [`Handle`], which any thread clones to type a line, hand the
//! visitor bytes or stop the box.
//!
//! **What it gives back.** Every console line through [`Console::say`], as the node or the host
//! wrote it, what its apps write among them (decision 0101); [`Ready`] once the box is built, through
//! [`Console::ready`]; stats as lines
//! (`host stats` in, `host stats ...` out); how the mesh stands, its apps, its boxes and the port
//! this machine's browser opens them at, through [`Console::overview`] when asked for (decision
//! 0092); and from [`run`], once an orderly stop has ended
//! (decision 0063: `leave`, its reply, the grace), whether the box stopped in order.
//!
//! **Leaving.** [`Handle::leave_for_good`] takes the box's own membership back; once the node said
//! `removed` and the run ended, [`forget`] clears what the box kept, and the next run over the
//! directory is a new box that can join a mesh by a code (decision 0092).
//!
//! **What stays the program's.** Arguments, the environment, standard input, signals, the
//! process's exit, where the executable is, a per-user cache directory, the owner's tools and the
//! words that name the program's commands. None of them is read here. The errors are the console's
//! words as `String`s, as `brambled` prints them; a typed error waits for an embedder that needs
//! one.
//!
//! **The clock while the machine sleeps.** The network's virtual time follows
//! [`std::time::Instant`], and the devices' wall clock is the system's time read at the start plus
//! that virtual time (`fabric`, `pace`). `Instant` is `CLOCK_MONOTONIC` on Linux and Android, and
//! `CLOCK_UPTIME_RAW` on macOS (the standard library's documentation, Rust 1.98): neither counts
//! time the machine is suspended. So at each step, before the devices are handed anything, the
//! host compares the system's wall clock with the box's and moves the box's forward by wasmnet's
//! wall step when it is more than 2 s behind (`wall`): virtual time stays where the sleep left it,
//! and the wall clock is right again. It never goes back: a system clock set back leaves the box
//! ahead, said in a line, until a restart. On Windows `Instant` counts a sleep, and virtual time
//! jumps over it instead.
//!
//! The machine code a [`Compiler`] loads from its cache runs without a check of its own: its
//! directory is trusted as decision 0069 says; the one call that loads native code is wasmnet's. This crate holds no
//! unsafe code but two calls that ask Windows what is free ([`free`]).

mod app_lines;
mod compile;
pub mod components;
pub mod devenv;
pub mod edge;
mod fabric;
mod files;
mod forget;
pub mod free;
mod host;
mod making;
pub mod meet;
pub mod name;
mod networks;
mod outdated;
pub mod overview;
mod pace;
mod page_key;
#[cfg(feature = "probe")]
mod probe;
mod secrets;
mod system;
mod visit;
mod wall;
pub mod way_out;
mod zone;

pub use bramble_name::Name;
pub use compile::{Compiler, EngineSettings, Machine};
pub use components::Components;
pub use edge::Edge;
pub use forget::{WORK, forget, forget_workbench};
pub use host::{
    AppGrant, Beside, Console, Embedder, Handle, Inputs, Meet, Ready, Settings, Workbench, run,
};
pub use making::{Making, Step};
pub use overview::Overview;
pub use page_key::WorkbenchKey;
pub use system::Draw;

/// The runtime the host runs its components on, for an embedder's [`Machine`] and [`EngineSettings`].
pub use wasmnet_host::wasmtime;
