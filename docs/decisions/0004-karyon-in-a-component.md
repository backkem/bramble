# 0004. karyon inside a component

Status: open. Records where things stand on 2026-11-17; nothing here is built or verified by a
compile yet. Spike B of M0 (`PLAN.md`) settles it.

## Context

Node-to-node links are karyon (`karyon_p2p`), and the node is a WASI 0.3 component. karyon does
not build as one today (read from its source at `70bc1af`, `karyon_p2p` 1.1.6):

- the async runtime is tokio or smol, chosen by a feature flag at compile time; there is no
  runtime trait;
- `karyon_p2p` creates its TCP, TLS and QUIC transports itself, so an embedder cannot hand it
  connections made on other sockets;
- the rustls crypto provider is fixed (`aws-lc-rs` in `karyon_p2p`, `ring` for QUIC in
  `karyon_net`).

We asked karyon's maintainer whether he would take one of: (1) a pluggable transport plus a
small trait for spawn and timers, (2) a third compiled-in backend, `wasi`, (3) sans-IO
boundaries for the handshake, peer pool and discovery; and (4) a selectable rustls provider.

## The maintainer's answer

Summarised from private correspondence, 2026-11-17. He is open to all of it.

| Asked | Answer |
|---|---|
| 1. Pluggable transport | Half there. `karyon_net` already has the `ByteStream` trait and layers that compose over it. `karyon_p2p` still builds its transports internally; he needs to expose that so an embedder supplies dial and listen. |
| 1. Trait for spawn and timers | Does not exist, because the runtime is selected at compile time. |
| 2. A `wasi` backend | Interested, and offered to write it. He had been considering glommio as a third backend and could do `wasi` first. |
| 3. Sans-IO boundaries | Not easy; needs thought. He began decoupling layers in the p2p crate this month and will keep this in mind. |
| 4. Selectable rustls provider | Yes, as a feature flag. |

Also in progress on his side: dynamic protocols and wasm protocols, so that a protocol written
in Rust or as wasm can be attached to a running node. That is karyon hosting wasm; our need is
the reverse, karyon running inside wasm. It does not replace anything here.

## What we need, and what we prefer

Three things are required whichever shape is chosen:

1. **`karyon_p2p` takes dial and listen from the embedder** (the missing half of 1). Inside a
   component the only sockets are `wasi:sockets`, served by the simulator's netstack or by a
   real host. karyon should not need to know them: we supply connections as `ByteStream`s.
2. **A rustls provider that builds for `wasm32-wasip2`** (4).
3. **Spawn and timers that work on one thread without an OS poller** (2, or the other half of 1).

Preference for the third, in order:

- **A backend whose spawn and sleep come from the embedder.** It keeps his design (the runtime
  is still chosen at compile time, nothing generic is threaded through the p2p crate) and
  karyon gains no WASI dependency. WASI 0.3 guest bindings are young and tied to the host
  version: this tree pins `wit-bindgen` and `wasip3` exactly, to match wasmtime. A backend
  that carries its own copy of those bindings would pin them for every user of karyon. The
  same backend would serve any other single-threaded runtime.
- **A `wasi` backend limited to spawn and timers**, with sockets still coming from us through
  the pluggable transport. Good for us too, provided the binding version stays ours to choose.
- A `wasi` backend that also owns the sockets is the least useful to us: it couples karyon to
  one WASI binding version and still needs the pluggable transport for anything else.

Not needed: sans-IO boundaries inside karyon (3). Bramble's own protocol is already sans-IO
above the link seam (`PLAN.md` D7); karyon only has to run.

## How we contribute

1. **A blocker list from a real build.** Compile `karyon_p2p` for `wasm32-wasip2` on a local
   clone and report exactly what fails, grouped by cause. This is the first half of spike B and
   turns the reading above into evidence.
2. **The WASI side, which is ours to write and test:** a transport over `wasi:sockets` that
   returns `ByteStream`s, and spawn and timers on the component's async tasks and
   `wasi:clocks`.
3. **A deterministic test for karyon:** two karyon nodes completing a handshake on the wasmnet
   simulator, with a third refused by `AccessControl`, repeatable byte for byte, with a capture.
   Offered upstream as an example, together with a `cargo check --target wasm32-wasip2` job so
   the target does not regress.
4. **The rustls provider flag**, as a pull request, if he would rather not write it.
5. **Stay out of the p2p decoupling he has in progress.** We build against his branch and
   review, instead of sending changes that collide with it.

## Update, 2026-11-21: what karyon has shipped

Read from karyon's master at `6780fbd` and its changelog; published as `karyon_core` 2.0.0,
`karyon_net` 2.2.0 and `karyon_p2p` 1.7.1. What building and running it showed is in decision 0005.

| Need | State upstream |
|---|---|
| Dial and listen from the embedder | Done. `karyon_net::transport::Transport` (`supports`, `dial`, `listen`) and `TransportListener` (`accept`). `karyon_p2p` takes its own `Transport` trait of the same shape through `Config::transport`; the two differ only in the error type. The streams are used as given: no TLS is added. A transport that authenticates the peer returns the certificate from `ByteStream::peer_certificates`, and the handshake checks the peer id against it. |
| Selectable rustls provider | Done. Features `aws-lc-rs` and `ring` on net, p2p and the other crates. |
| Spawn and timers from the embedder | Done in `karyon_core`: a `Runtime` trait (`schedule` a task, `sleep`), passed as `Executor::from(runtime)`. This is the shape we preferred: karyon gains no WASI dependency. `karyon_p2p` does not run on it yet; the maintainer says that part is nearly done. |
| A wasm build | `karyon_core` and `karyon_net` build for `wasm32-wasip2` with the `tokio` feature (used for locks and I/O traits; the OS transports are left out), and his CI runs their tests under wasmtime. `karyon_p2p` is not in that job yet. |

Also changed: Kademlia moved to its own crate, `karyon_kademlia`, and the `Discovery` trait
was simplified.

Found on our side:

- **Both rustls providers need a C compiler that targets wasm.** `ring` fails to build for
  `wasm32-wasip2` on a machine without `clang` (checked on the Windows host). The TLS layer and
  all of `karyon_p2p` are behind that, so building the node will need `clang` as a tool, or a
  pure-Rust provider upstream.

## Decision, 2026-11-21: pure Rust only

The node is built with a pure-Rust TLS provider. We do not add `clang` and a WASI sysroot to
the build to get `ring`. So `karyon_p2p` in the node waits until karyon accepts a provider from
the embedder (or builds without one); decision 0005 lists what that takes. Nothing in the
protocol rungs depends on it.

## Open

- Whether karyon's `Send + Sync` bounds (on `Protocol`, `Discovery`, `ByteStream` and spawned
  futures) are met by WASI binding types. A component has one thread, but the bounds are in
  the types.
- Which rustls provider builds for `wasm32-wasip2`, and what a TLS handshake costs in the
  simulator's fuel.
- Nothing in rungs 2 to 4 (gossip, simulator, removal) depends on this. If karyon is not ready
  when the node component needs links, the fallbacks in `PLAN.md` apply behind the same seam.
