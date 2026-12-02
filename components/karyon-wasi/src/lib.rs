//! karyon's embedder hooks inside a WASI 0.3 component: its `Runtime` on the component's one
//! thread, its `Transport` over `wasi:sockets` TCP, and a transport wrapper that proves node ids.
//!
//! Three modules, shared by every component of this workspace that runs karyon:
//!
//! * [`runtime`]: [`LocalRuntime`](runtime::LocalRuntime), karyon's `Runtime` as a run queue and
//!   a timer table, drained by one future the component polls beside its work. Portable; tested
//!   natively with a fake clock.
//! * `transport` (wasm only): `WasiTcp`, karyon's `Transport` over `wasi:sockets` TCP. Each
//!   connection is an in-memory pipe that karyon owns one end of and a task of the component
//!   pumps.
//! * [`auth`]: [`Authenticated`](auth::Authenticated), any `Transport` with an exchange by which
//!   each end proves the key of its node id, and a certificate of that id handed to karyon so
//!   that `karyon_p2p`'s handshake holds the peer to it. Portable; tested natively. No TLS: no
//!   encryption, no integrity after the exchange.
//!
//! `docs/decisions/0005-karyon-on-wasi-validation.md` records what the first two were built to
//! answer, and why they look as they do; `0021-links-on-karyon-p2p.md` the third.

pub mod auth;
pub mod runtime;

#[cfg(target_arch = "wasm32")]
pub mod transport;

#[cfg(target_arch = "wasm32")]
mod bounds;
