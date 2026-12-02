# 0005. karyon's embedder hooks inside a WASI 0.3 component

Status: accepted as evidence; spike B of M0 (`PLAN.md`), second half. Follows 0004. Measured on
2026-11-21 against `karyon_core` 2.0.0, `karyon_net` 2.2.0 and `karyon_p2p` 1.7.1 from
crates.io, read against karyon's master at `6780fbd`, with Rust 1.98.1, `wit-bindgen` 0.61.1,
`wasip3` 0.8.0 and wasmtime 50.0.1, on a machine without `clang`.

## Context

karyon now has the hooks we asked for (0004): a `Runtime` trait in `karyon_core`, a `Transport`
trait in `karyon_net`, selectable rustls providers, and a wasm build of core and net. Its CI runs
them under plain wasmtime with in-memory pipes. The question: do they work inside a WASI 0.3
component, with real `wasi:sockets`, on the simulator; and how far is `karyon_p2p`?

What we built: `components/karyon-probe`, a component with two adapters, each in its own module:
`runtime.rs` (`LocalRuntime`: karyon's `Runtime` as a run queue and a timer table, drained by
one future the component polls beside its work, waiting on `wasi:clocks`) and `transport.rs`
(`WasiTcp`: karyon's `Transport` over `wasi:sockets` TCP; each connection is a
`tokio::io::duplex` pipe that karyon owns one end of and a task of the component pumps). The
scenario `scenarios/tests/karyon_link.rs` runs two of them on wasmnet.

## Answers

| # | Question | Answer | How sure |
|---|---|---|---|
| 1 | core and net for `wasm32-wasip2` in our workspace | Yes | built and ran |
| 2 | a `Runtime` on the component's tasks and clocks | Yes; the bounds are met | built and ran |
| 3 | a `Transport` over `wasi:sockets` | Yes; the bounds are met | built and ran |
| 4 | two nodes exchange framed messages on wasmnet | Yes, byte-identical reruns | built and ran |
| 5 | `karyon_p2p` for `wasm32-wasip2` | No: stops at the crypto provider (C); then sockets and free timers | check, then read |
| 6 | TLS on our `ByteStream` | The layer builds with no provider, or a pure-Rust one; `karyon_p2p`'s TLS cannot | built only (no handshake), and read |

**1. Build.** `karyon_core` and `karyon_net` with `default-features = false`, features `tokio`
(core) and `tokio`, `framing` (net), build for `wasm32-wasip2` as dependencies of the probe and
link into a component that `wasm-tools` validates (`karyon-probe.wasm` 745,324 bytes, against
288,312 for the placeholder node; composed with the netstack 1,928,046). tokio 1.54.1 comes in
with `sync`, `io-util` (and its `bytes`), `rt` and `time`: the last two from `karyon_core`'s wasm
target table, for `global_executor`. Nothing conflicts with the component's own async: we use
tokio only for locks, I/O traits, the duplex pipe and channels, none of which needs a tokio
runtime, and nothing starts one. The conflict is latent, in karyon's free functions: `spawn`,
`sleep`, `timeout`, `Backoff::new`, `TaskGroup::new` and `global_executor` compile on wasm, but
the timers need a tokio runtime (read in tokio 1.54.1: a `Sleep` takes `Handle::current()`,
which panics outside one; a panic traps the component) and the global executor is a tokio
runtime that nothing drives. Pitfall seen: `cargo build --target
wasm32-wasip2 -p karyon_core -p karyon_net` from our root fails with tokio's "Only features
sync,macros,io-util,rt,time are supported on wasm", because naming a dependency with `-p`
unifies its features with the host side of the workspace (wasmtime-wasi enables tokio `net`).
Build wasm through our component packages, as `xtask` does.

**2. Runtime.** `LocalRuntime` implements `schedule` (push, wake the driver) and `sleep` (a
`Send` future that registers its deadline and waker), and `drive(wait_until)` runs one batch of
tasks, wakes due timers, then waits on one `monotonic-clock.wait-until` for the earliest
deadline. Its native tests (fake clock) cover spawn, sleep, drop, timeout and `TaskGroup`
cancel. **The bounds are met in safe code**, by the WASI types themselves: `TcpSocket`,
`StreamReader<u8>`, `StreamWriter<u8>`, `StreamReader<TcpSocket>`, `FutureReader<_>` and the
futures of `wait-for`, `wait-until`, stream `read` and `write_all` are all `Send + Sync`
(wit-bindgen declares its handles so with `unsafe impl`s, sound on one thread). One exception:
the future of an async import whose parameters are lowered into memory, such as
`tcp-socket.connect`, is `Send` but not `Sync` (`ParamsLower(*mut u8)` in the generated code);
enough for a future karyon awaits, not for a field of a `ByteStream`. `src/bounds.rs` keeps
these facts compiled. The workspace lints are unchanged: our code has no `unsafe`; the
generated bindings module is the only exception, as in `bramble-node`. A shorter adapter is
possible (`schedule` = `wit_bindgen::spawn_local(runnable.run())`, `sleep` = boxed
`wait_for`) but was not chosen: by reading wit-bindgen 0.61.1 (`rt/async_support/spawn.rs`),
its executor keeps polling while new tasks are spawned, so a karyon task that wakes itself would
never let the host deliver I/O; ours yields after each batch.

**3. Transport.** `WasiTcp` handles `tcp://<ip>:<port>`. `dial` and `listen` call
`wasi:sockets` directly (their futures are `Send`); every connection gets a pipe and a pump
(`wit_bindgen::spawn_local`) that copies both ways and carries FIN both ways. The `ByteStream`
is tokio-flavoured (`AsyncRead`/`AsyncWrite` from `tokio::io`, karyon's `tokio` feature) and
`Send + Sync + Unpin` because a `DuplexStream` is. Cost: one copy and a 64 KiB buffer each way.
A `ByteStream` that drives the WASI stream futures itself is possible now that we know they are
`Send + Sync`; not needed for the spike.

**4. On wasmnet.** `cargo test -p bramble-scenarios --test karyon_link`: listener at
10.0.0.1, dialer at 10.0.0.2, 100 µs links. Seed 1: dial at 1 ms, connected at 1.8 ms, three
`ping`/`pong` `FramedConn` round trips of 200 µs; `Executor::timeout(50 ms)` around a
`recv_msg` fires at 53.0 ms (`waited=50000000`, exactly 50 ms after the last pong); the dialer
drops the connection and the listener's karyon task sees the end of stream at 53.2 ms; both
`run`s return `ok`. `replay` gives identical journals and pcap-ng captures at seeds 1 and 2;
the two seeds' captures differ. Four runs take 0.26 s.

**5. `karyon_p2p`.** Added `karyon_p2p =1.7.1` to the probe, `cargo check --target
wasm32-wasip2`:

- features `tokio`: stops in `rcgen` 0.14.10 ("At least one of the 'ring' or 'aws_lc_rs'
  features must be activated when the 'crypto' feature is enabled"), before `karyon_p2p` is
  compiled; `karyon_p2p` itself has `compile_error!` without a provider (`tls_config.rs:34`).
- features `tokio`, `ring`: `ring` 0.17.14's build script fails: `cc` cannot find `clang`.
- features `tokio`, `aws-lc-rs`: `aws-lc-sys` 0.45.0's build script fails the same way; it also
  prints "No target-specific source found: wasi-wasm32", so it may not support the target even
  with `clang` (not verified).

No Rust errors from `karyon_p2p` itself can be reached here. By reading `p2p/src` at `6780fbd`,
what remains once a provider builds:

- **Free timers** (tokio timers, which panic on a user runtime): `connector.rs:151`
  `Backoff::new` and `:153` `timeout`; `listener.rs:62` `timeout` (TLS handshake; and `:594`,
  `:601` for QUIC); `handshake.rs:99`, `:114` `timeout`; `session/mod.rs:86` `timeout`;
  `protocols/ping.rs:91` `sleep`, `:101` `timeout`. No free `spawn`: every task goes through a
  `TaskGroup::with_executor`.
- **OS sockets** (karyon_net has no `tcp` module on wasm, but these are not `cfg`'d out):
  `connector.rs:13` (`use karyon_net::tcp`), `:195`, `:204` (`tcp::connect`); `listener.rs:17`,
  `:40`, `:41` (`TcpListener`), `:310`, `:317` (`TcpListener::bind`).
- **Provider-bound**: `tls_config.rs:20-31` imports `default_provider`, `X25519` and cipher
  suites from `aws_lc_rs` or `ring` by feature; `rcgen` with `crypto` generates the certificates.
- **A second `Transport` trait**: `karyon_p2p::transport::Transport` has the same shape as
  `karyon_net`'s but returns `karyon_p2p::Result`, so an embedder implements both.

**6. TLS.** With `karyon_net` features `tokio`, `framing`, `tls` and no provider, the check
passes on `wasm32-wasip2` without a C compiler (rustls 0.23.46, rustls-webpki, tokio-rustls,
`karyon_async_rustls`; no `ring`, no `aws-lc`). `TlsLayer` takes a whole `rustls` config, so it
can be stacked on our `ByteStream` with a config built by `builder_with_provider` from any
provider. A pure-Rust one exists: with `rustls-rustcrypto` `=0.0.2-alpha` (RustCrypto, not
audited, alpha) added beside it, the check still passes with no C (it brings a second
`rustls-webpki`, 0.102, and `getrandom` 0.2). No handshake was run. `karyon_p2p`'s TLS cannot
use one: its configs are built from
`aws_lc_rs`/`ring` items directly (`tls_config.rs`), and `rcgen` needs one of the two. With
`clang` (and a WASI sysroot, as in wasi-sdk) on `PATH`, `ring` is the likely route; not tried.

## Feedback for karyon's maintainer

1. **Free timers on a user runtime.** We ran karyon on `Executor::from(runtime)` in a WASI
   component: `Executor::{spawn, sleep, timeout}` work. The free `sleep`, `timeout`,
   `Backoff::new` and `TaskGroup::new` still compile there and use tokio's timer or the global
   executor, which panic or never run. `karyon_p2p` uses them at the lines listed in 5. Fix:
   route them through the `Executor` (`Backoff::with_executor`, `ex.timeout`), and on wasm leave
   the free functions and `global_executor` out of `karyon_core`, so misuse is a compile error
   (and tokio's `rt` and `time` are no longer needed there).
2. **`karyon_p2p` needs a provider even when the transport brings its own security.** With no
   provider, `rcgen` (`crypto`) and `tls_config.rs:34` stop the build; both providers need a C
   compiler for wasm. Fix: put TLS, QUIC, `rcgen` and `x509-parser` behind a `tls` feature, so
   p2p over a user `Transport` builds with none; or accept a user `CryptoProvider` instead of
   `default_provider()` and the provider-specific suites, which would also allow a pure-Rust one.
3. **Built-in TCP in `karyon_p2p` on wasm.** `connector.rs:195`, `:204` and
   `listener.rs:310`, `:317` call `tcp::connect` and `TcpListener::bind`, which `karyon_net`
   leaves out on wasm. Fix: `cfg(not(target_family = "wasm"))` on those arms (an
   `UnsupportedEndpoint` there), so that wasm nodes use only the user `Transport`.
4. **One `Transport` trait.** `karyon_net::transport::Transport` and
   `karyon_p2p::transport::Transport` differ only in the error type. Fix: p2p takes net's
   trait (its error converts with `From`), or a blanket impl from one to the other.
5. **A clean close reads as an abort.** When the peer closes at a frame boundary,
   `FramedReader::recv_msg` (`net/src/framed.rs:125`) returns
   `io::ErrorKind::ConnectionAborted` ("connection aborted"), the same as a real abort. Fix:
   return `Error::ConnectionClosed`, which exists, for EOF with an empty buffer.
6. **No way to close a `FramedConn` gracefully.** Only dropping it closes; there is no shutdown
   of the write half, so a side cannot send its FIN and then read the peer's last frames. Fix: a
   `FramedWriter::close()` that calls `poll_shutdown`.
7. **CI.** A `cargo check -p karyon_p2p --target wasm32-wasip2 --no-default-features --features
   tokio` job once 2 and 3 land. Our probe (two components on the wasmnet simulator, a
   deterministic capture) is offered as an example, as 0004 said.
8. **Docs.** That a `Runtime`'s `schedule` is called from wakers, and that `Runnable::run` must
   be called where the task's I/O can make progress (for WASI: inside the component's task).

## What remains before `karyon_p2p` runs in the node

1. Upstream 1 to 3 (or a fork we do not want). Until 2 lands, the node build needs `clang` with
   a WASI sysroot (for `ring`) on every machine and in CI.
2. Ours: implement `karyon_p2p`'s `Transport` over `WasiTcp` (a thin wrapper), run
   `Node` on `LocalRuntime`, and the test 0004 promised: two nodes complete a handshake, a third
   is refused by `AccessControl`, byte-identical reruns.
3. Peer authentication: without TLS the handshake has no certificate to check the peer id
   against. Either `TlsLayer` over our transport, returning `peer_certificates` (needs a
   provider), or our own authenticated stream.
4. Not blocking: the pump's copy, and `FramedReader` allocating 64 KiB per read.

## Consequences

- The probe and its scenario stay as the regression test for karyon on WASI. Wasm builds of
  anything that uses tokio go through component packages (`-p karyon-probe`), never `-p` on a
  dependency.
- Workspace feature unification: `bramble-node.wasm` grew from 288,312 to 297,576 bytes because
  `wit-bindgen`'s `async-spawn` (for the pumps) is now on for every component. Its behaviour and
  its scenarios are unchanged.
- No design change is forced by `Send + Sync`: the WASI binding types meet the bounds.
