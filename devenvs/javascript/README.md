# JavaScript's development environment

One file, `javascript.wasm`, that a box with a workbench installs. Then an app in JavaScript is written, tested and put on the
box there: a page, and a small server that keeps what must last. Nothing is compiled, and there is no Linux, no Node.js
and no npm in it: a folder is put, as it is, into a component that holds an engine.
[Decision 0117](../../docs/decisions/0117-a-development-environment-is-one-file.md) says why it is as it is.

## Make it and use it

Rust, `wasm-tools` and `wac` as [`AGENTS.md`](../../AGENTS.md) says, and once `rustup target add aarch64-unknown-linux-musl`. In
the tree's root:

```sh
cargo run -p xtask -- build                                        # the network's part comes from here
cargo run --release -p xtask -- javascript javascript.wasm         # some 31 MB
brambled ctl <box directory> devenv add javascript.wasm            # it counts from the box's next start
```

At the box's workbench (`brambled --workbench`):

```sh
dev guide          # how an app is written, with the whole of a small one: notes/
dev check          # in a folder with an app.json: is it right
dev test           # its *.test.js, on the engine the app will run on
deploy             # builds it, puts it on the box, and says where it opens
```

The same tree at the same place gives the same bytes. In another folder some of them differ: cargo names the crates of ours that lie outside this
workspace by where they are, and their order in the code follows from that. No path is in the file.

## What is here

| Path | What |
|---|---|
| `app/` | The app without its folder, the **template**: HTTP on the device's own sockets, the files in `public/` as they are, everything else answered by `server.js` on the engine. `store` in the script is the app's own bucket |
| `devenv/` | The environment: what a workbench sends is checked and tested on the engine (`src/kit.js`) and put into the template. `src/guide.txt` is what `dev guide` says |
| `wasi/` | The WASI 0.2 that the engine imports and a device on the fabric does not get, all in memory. No request goes out of a script |
| `engine/` | Writes codelib's engine where the compositions take it, after checking its SHA-256 |
| `app.wac`, `devenv.wac` | The two compositions, with wasmnet's netstack in each |
| `notes/` | The small app of the guide |
| `description.txt` | What the file says of itself |
| `wit/` | The worlds of the three components, and copies of what they use |

What another app or environment may use too is under `crates/`: `bramble-folder` (files as data in a component),
`bramble-http-serve` (HTTP served by a component) and `bramble-replica` (an app's side of its box).

A script that asks its store for what was not fetched yet ends there; it is fetched, and the script runs again. So a handler reads,
computes, writes and answers, and does nothing else that must happen once
([0042](../../docs/decisions/0042-a-script-as-an-app-replica.md) and
[0046](../../docs/decisions/0046-an-app-from-a-place-in-the-store.md) say how that came about). The engine keeps some 15 KB of
each request for good, so an app ends itself after 4,000 of them, when nobody asks, and its box starts it anew.

## What the file contains, and by which licence

`javascript.wasm`, and every app it makes, holds these. Whoever passes such a file on passes them on too:

| Part | Where from | Licence |
|---|---|---|
| Our components, and `app-source` | this tree | MIT or Apache-2.0 |
| The netstack | [wasmnet](https://github.com/backkem/wasmnet), with [smoltcp](https://github.com/smoltcp-rs/smoltcp) in it | MIT or Apache-2.0; smoltcp 0BSD |
| The engine, a prebuilt component | [codelib](https://github.com/backkem/codelib), at the revision `engine/Cargo.toml` names | MIT |
| in it: StarlingMonkey, which makes a WASI component of a JavaScript engine | [bytecodealliance/StarlingMonkey](https://github.com/bytecodealliance/StarlingMonkey) | Apache-2.0 with LLVM's exception |
| in it: SpiderMonkey, the JavaScript engine | [Mozilla](https://spidermonkey.dev/) | MPL-2.0; its source is Mozilla's, and StarlingMonkey names the version |
| in it: ICU, OpenSSL, {fmt} | with the two above | Unicode License, Apache-2.0, MIT |
| in it, and in our parts: crates of Rust's | [crates.io](https://crates.io), the versions in `Cargo.lock` for ours | MIT or Apache-2.0, nearly all; `cargo metadata` says each |
| Rust's own library, and in `app-source` musl | the toolchain | MIT or Apache-2.0; musl MIT |

What is in the engine was read from the names it holds, not from a list of its maker's. The WIT copied here has a list of its own
([`wit/README.md`](wit/README.md)).
