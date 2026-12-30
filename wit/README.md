# WIT

`node.wit` is Bramble's own package, `bramble:node@0.1.0` (decision 0036: a change that breaks an
interface or a world takes the next minor version while it is `0.x`).

## Copied interfaces (`deps/`)

Exact copies of interfaces from the wasmnet revision this workspace depends on (the `rev` of
`wasmnet-host` in the root `Cargo.toml`). Do not edit them. `cargo run -p xtask -- wit`
copies them again from that revision; `cargo run -p xtask -- build` fails if they differ.

| Directory | Package | Copied from (wasmnet tree) | Origin | License |
|---|---|---|---|---|
| `deps/clocks` | `wasi:clocks@0.3.0` | `wit/deps/clocks` | WASI 0.3.0, as `wasmtime-wasi` 50.0.1 ships it | Apache-2.0 WITH LLVM-exception |
| `deps/sockets` | `wasi:sockets@0.3.0` | `wit/deps/sockets` | WASI 0.3.0, as `wasmtime-wasi` 50.0.1 ships it | Apache-2.0 WITH LLVM-exception |
| `deps/config` | `wasi:config@0.2.0-rc.1` | `wit/deps/config` | [WebAssembly/wasi-config](https://github.com/WebAssembly/wasi-config) | Apache-2.0 WITH LLVM-exception |
| `deps/sockets-ext` | `wasmnet:sockets-ext@0.1.0` | `wit/sockets-ext` | [wasmnet](https://github.com/backkem/wasmnet) | MIT OR Apache-2.0 |
| `deps/infra` | `wasmnet:infra@0.1.2` | `wit/infra` | [wasmnet](https://github.com/backkem/wasmnet) | MIT OR Apache-2.0 |
| `deps/keyvalue` | `wasi:keyvalue@0.2.0-draft2` | `wit/deps/keyvalue` | [WebAssembly/wasi-keyvalue](https://github.com/WebAssembly/wasi-keyvalue) at `aa972c8`, unchanged, as wasmnet vendors it | Apache-2.0 WITH LLVM-exception |
| `deps/keyvalue-ext` | `wasmnet:keyvalue-ext@0.1.0` | `wit/keyvalue-ext` | [wasmnet](https://github.com/backkem/wasmnet) | MIT OR Apache-2.0 |

Only `components/bramble-fabric` imports `wasmnet:infra`; the node imports `bramble:node/fabric`
from it (decision 0015). The node's one wasmnet-specific import is `wasmnet:sockets-ext/tcp`, taken
by `components/karyon-wasi`'s transport for `TCP_NODELAY` on link sockets and served by the
box's netstack, as `wasi:sockets` is (decision 0021). Likewise only
`components/bramble-disk` imports the disk interfaces (`wasi:keyvalue/store` and
`wasmnet:keyvalue-ext/ordered`); the node imports `bramble:node/state` and `bramble:node/objects`
from it (decision 0020).
Only `components/bramble-mdns` imports `wasmnet:sockets-ext/multicast`, to join the mDNS group;
the node imports `bramble:node/discovery` from it, and calls it only with config `discovery` on
(decision 0054).

They are copied because wit-bindgen reads WIT only from paths inside the crate that invokes
it, and wasmnet publishes its WIT nowhere else (see `docs/decisions/0001-component-on-wasmnet.md`).

## `http/`: `bramble:http@0.1.0`

`http/websocket.wit` is Bramble's WebSocket client interface (decision 0067, section 13.2), for a
component that needs a long connection over HTTP and imports no socket. It uses `wasi:http`
0.3.0's `error-code`, which is not copied here: each component that binds it keeps its own
`wit/deps/` with an exact copy of this file (`websocket.wit`), of `wasi:http` 0.3.0 and its
WASI 0.3 packages as the `wasip3` 0.8.0 crate ships them (`cli`, `clocks`, `filesystem`, `http`,
`random`, `sockets`), and of what its world needs from `deps/` here: `components/bramble-http-out`
(which serves it) and `components/bramble-meeting` (which imports it, with `keyvalue` and
wasmnet's `link`). Change this file and those copies together. It sits in a directory of its own
so that the node's package above does not take it in.

## `screen/`: `bramble:screen@0.1.0`

`screen/screen.wit` is what a view, a component that draws, and its host say to each other beside the GPU
(decision 0098). `screen/deps/wasi-webgpu-0.3.0-rc.2` is `wasi:webgpu` as published
([WebAssembly/wasi-webgpu](https://github.com/WebAssembly/wasi-webgpu) at `6a776bada0b6`, Apache-2.0 WITH
LLVM-exception, its licence beside it), never edited. A view binds this directory
(`apps/thicket`, `apps/fireflies`, `components/bramble-screen-probe`); `components/wgpu-wasi` binds the copy of `wasi:webgpu`
alone. A directory of its own, as `http/` is.

## `text/`, `speaker/`, `microphone/`: `bramble:text`, `bramble:speaker`, `bramble:microphone`, each `@0.1.0`

What a view may take beside its screen (decision 0112): what the person writes, sound, and the microphone. Each is a package
that knows neither the others nor `bramble:screen`, with a world to include; a view that imports none of one has none of it.
`components/bramble-screen-probe` binds all three.

## `tty/`: `bramble:tty@0.1.0`

A program at a terminal, as bytes in and out and a size (decision 0116). `components/bramble-vt-view` draws one: its host has the
program, or a composition.
Beside the bytes the program tells its number and text for the system around the terminal, and is told which link the person follows.
`seen`, which the view exports, is what stands on the screen, as text.
`hearing`, exported beside `program`, is for a program that may hear the person: whether it can, when it wants to, and what they say.
`around` is for who reaches a program at the other end of a connection: where that is, from the host, and what there is to say of it. `components/bramble-tty-http`
is one, for a workbench's HTTP; composed with the view it is a terminal for a host outside a browser (decision 0120).
