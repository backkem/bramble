# The WIT

`javascript.wit` is this place's own package, `bramble:javascript@0.1.0`: the worlds of `wasi/`, `app/` and `devenv/`, and
the `exchange` between the first and the other two.

## Copied interfaces (`deps/`)

Exact copies; do not edit them. They are copied because wit-bindgen reads WIT only from paths inside the crate that
invokes it.

| File | Package | Copied from | Origin | License |
|---|---|---|---|---|
| `deps/cli.wit`, `clocks.wit`, `filesystem.wit`, `http.wit`, `io.wit`, `random.wit`, `sockets.wit` | `wasi:*@0.2.12` | codelib's `wit/deps/` at `882f394` (unchanged at `b48c34f`) | WASI 0.2.12, [WebAssembly/WASI](https://github.com/WebAssembly/WASI) | Apache-2.0 WITH LLVM-exception |
| `deps/codelib.wit` | `codelib:runtime@0.1.0` | codelib's `wit/codelib.wit` at `882f394` (unchanged at `b48c34f`) | [codelib](https://github.com/backkem/codelib): the engine's world | MIT |
| `deps/config/` | `wasi:config@0.2.0-rc.1` | this tree's `wit/deps/config` | [WebAssembly/wasi-config](https://github.com/WebAssembly/wasi-config) | Apache-2.0 WITH LLVM-exception |

The engine component is built against codelib's copies, so these must stay the same text: a codelib revision that
changes them is a reason to copy them again.
