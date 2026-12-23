//! The interfaces of the box's layer 7 way out, `wasi:http/client` 0.3 (with its
//! `wasi:http/types`), `bramble:http/websocket` and `bramble:http/tunnel` (decision 0091),
//! exported from a component over connections the component opens: the one implementation behind
//! `bramble-http-out`, `bramble-http-client` and `bramble-http-fetch` (decision 0067, sections 13.2
//! and 13.4).
//!
//! A component says how its requests leave with a `Way`: where each connection goes, and
//! whether a request names its target in absolute form (to a forward proxy) or in origin form (to
//! the server itself). TLS, when a way has it, sits behind a `Seal`: bytes in and bytes out,
//! so the I/O stays here. The bytes of requests, answers and WebSocket frames are
//! `bramble-http-wire`'s. A component exports the three interfaces with
//!
//! ```text
//! type Component = bramble_http_exports::Exports<MyWay>;
//! bramble_http_exports::bindings::export!(Component with_types_in bramble_http_exports::bindings);
//! ```
//!
//! Compiled for wasm only; a native build of this crate is empty.

#![no_std]

extern crate alloc;
// The generated bindings' runtime support.
#[cfg(target_arch = "wasm32")]
extern crate std;

#[cfg(target_arch = "wasm32")]
mod glue;
// Natively only its tests use it.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod wait;

/// An answer as a [`Way`] reads it, whole: `bramble-http-wire`'s.
#[cfg(target_arch = "wasm32")]
pub use bramble_http_wire::Answer;
#[cfg(target_arch = "wasm32")]
pub use glue::{
    Conn, ErrorCode, Exports, HostSocket, Later, OpenError, Seal, Way, Whole, bindings, error_code,
    socket_error, to_wit,
};
/// The exports' resources, named by their traits' associated types: nothing to call directly.
#[cfg(target_arch = "wasm32")]
pub use glue::{OurConnection, OurFields, OurOptions, OurRequest, OurResponse, OurTunnel};
