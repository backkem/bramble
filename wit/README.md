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
