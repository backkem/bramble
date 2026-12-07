//! A `wasi:http` client in a component whose host makes each request whole: the HTTP edge device
//! of a tab plugs it in, and the page serves its one import with the Worker's `fetch` (decision
//! 0067, section 13.4).
//!
//! The exports are `bramble-http-exports`', the same code `bramble-http-out` and
//! `bramble-http-client` export with; this crate says only how a request leaves
//! (`component.rs`, compiled for wasm only): whole, through `bramble:http-fetch/fetch`, its answer
//! held to the bound of an answer read whole. It opens no connection: each WebSocket goes to the
//! host whole too, a message at a time, through `bramble:http-fetch/socket`.

#![no_std]

// The artifacts (the component, and the cdylib a native build makes) link `std` for their
// allocator and panic handler.
extern crate alloc;
extern crate std;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
