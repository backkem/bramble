//! A `wasi:http` client and a WebSocket client in a component that does no TLS and no name lookup:
//! it carries every request to one forward proxy, the node's out side, over the sockets it
//! imports, in absolute form (decision 0067, section 13.2).
//!
//! The exports are `bramble-http-exports`', the same code `bramble-http-client` exports with, over
//! `bramble-http-wire`'s bytes; this crate says only where a request's connection goes
//! (`component.rs`, compiled for wasm only): to the proxy at `app.bramble-http-out.proxy`. It
//! imports only `wasi:sockets`, a clock, randomness and that setting.

#![no_std]

// The artifacts (the component, and the cdylib a native build makes) link `std` for their
// allocator and panic handler.
extern crate alloc;
extern crate std;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
