//! The host of a view outside a browser: runs a component of the world `bramble:screen/graphical`
//! (`wit/screen/screen.wit`, decision 0098) in wasmtime and shows its pictures on a surface of the
//! caller's.
//!
//! [`Host`] is one per process: the engine, the GPU and what a view may import. [`Host::open`] starts a
//! view on a thread and in a store of its own and gives its [`View`], by which the caller tells it what
//! happens on its screen and brings it to its end. What the view wants of the caller comes as [`Word`]s.
//! No call of [`View`] waits for the view's own code, so a view that hangs holds nobody up.
//!
//! Which window that surface belongs to, where the input comes from and when a frame is due are the
//! caller's: this crate knows no system's windows, only a [`Window`]'s raw handle.
//! So are the keyboard ([`text`]), the speaker and the microphone ([`Audio`]): decision 0112.
//!
//! Between view and host there is `wasi:webgpu` as published, by `wasi-webgpu-wasmtime`, `bramble:screen`,
//! `bramble:text`, `bramble:speaker` and `bramble:microphone`,
//! and those parts of WASI that reach nothing outside the view: no files, no sockets. A terminal whose program is
//! elsewhere on this machine reaches that, and is opened by a host of its own ([`terminal`]).

mod about;
mod end;
#[cfg(feature = "trial")]
mod glass;
mod gpu;
mod host;
mod keep;
#[cfg(feature = "trial")]
mod lay;
mod picture;
#[cfg(feature = "trial")]
mod png;
mod senses;
mod sound;
mod state;
pub mod terminal;
pub mod text;
#[cfg(feature = "trial")]
mod trial;
mod view;

mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    wasmtime::component::bindgen!({
        path: "../../wit/screen",
        world: "graphical",
        with: { "wasi:webgpu/webgpu": wasi_webgpu_wasmtime::wasi::webgpu::webgpu },
        imports: { default: trappable },
        exports: { default: async | store },
    });
}

pub use about::{About, NoView, about, begins};
pub use bindings::bramble::screen::types::{
    Button, Deed, Edges, Input, Key, Keys, Pointer, Press, Scroll, Setting, Tool, Uses,
};
pub use end::{End, How};
#[cfg(feature = "trial")]
pub use glass::{Glass, Spot};
pub use gpu::Card;
pub use host::{Host, config};
#[cfg(feature = "trial")]
pub use lay::Pixels;
pub use picture::Window;
pub use sound::{Audio, Ear, Mouth, NoMicrophone, NoSpeaker};
#[cfg(feature = "trial")]
pub use trial::Trial;
pub use view::{Began, Drawn, Look, View, Word};
/// The engine's types that this crate's own speak of.
pub use wasmtime::{Config, Engine, Error, Result, component::Component};
