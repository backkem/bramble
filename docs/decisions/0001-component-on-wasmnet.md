# 0001. A component of ours on wasmnet

Spike A of M0 (`PLAN.md`), answered by the `plumbing` subject. Status: accepted.

## Context

The node is a WASI 0.3 component that must run in the simulator, in a browser tab and under a
thin native host. The simulator is the public wasmnet library, a dependency of this repository,
and no one had built wasmnet's components from a repository that depends on it. The question:
can we build a component here, compose it with wasmnet's netstack, and run it on
`wasmnet-host`, with byte-identical reruns?

## Answer

**Yes.** `components/bramble-node` (a placeholder body: a TCP echo and a multicast beacon) is
built here, composed with wasmnet's netstack by `compositions/bramble-node.wac`, and run by the
scenario tests in `scenarios/`: a TCP echo between two nodes and a beacon among three, each at
RNG seeds 1 and 2, each seed run twice. Both runs give the same journal and the same pcap-ng
bytes on every link. Different seeds give different TCP captures (initial sequence numbers),
so the seed reaches the wire; the beacon's captures are the same at both seeds, since nothing
random goes into a UDP beacon.

## How the build reaches wasmnet's components

1. `wasmnet-host` is a git dependency at one revision in the root `Cargo.toml`. That `rev` is
   the only place the wasmnet version is chosen.
2. `cargo run -p xtask -- build` runs `cargo metadata`, takes the `manifest_path` of
   `wasmnet-host`, and walks up to the nearest `Cargo.toml` with a `[workspace]`: the root of
   the repository cargo checked out (under `$CARGO_HOME/git/checkouts/`). It is the whole
   wasmnet tree, with its `Cargo.lock`, `third_party/smoltcp` and `components/`. A local
   override (a `[patch]` in an uncommitted `.cargo/config.toml`) is followed the same way.
3. There it runs `cargo build --release --locked --target wasm32-wasip2 -p wasmnet-netstack
   -p wasmnet-switch --target-dir <our target>/wasmnet`, as wasmnet's own workspace: its
   `[patch.crates-io]` and its lockfile apply, nothing is written into the checkout, and the
   netstack is the same build wasmnet tests. Cold, this step takes about 18 s here.
4. Our component is built in our workspace; `wac compose` joins it to the netstack (a
   `--deps-dir` with `wasmnet/netstack.wasm` and `bramble/node.wasm`); `wasm-tools validate`
   checks all four outputs in `target/components/`.

Not chosen: **building the netstack as a dependency inside our workspace.** Tried in a scratch
crate depending on `wasmnet-netstack` at the same revision. Without help, resolution fails:
the netstack asks for smoltcp `=0.14.0` with the feature `snapshot`, which exists only in
wasmnet's patched copy, and a `[patch.crates-io]` in a dependency's workspace does not apply
to a dependent one. Adding `[patch.crates-io] smoltcp = { git = <wasmnet>, rev = <same> }` to
our own root resolves it (cargo finds `third_party/smoltcp` in the repository) and the netstack
compiles for `wasm32-wasip2`. But cargo builds a dependency only as an rlib, never as its
`cdylib`, so this route also needs a wrapper crate of ours that invokes
`netstack::export_netstack!`; it mirrors wasmnet's patch list by hand; and it builds the
netstack against our lockfile, not the one wasmnet tests with. Building in the checkout needs
none of that. **Prebuilt artifacts:** wasmnet publishes none.

## Pins, and why

| What | Pin | Why |
|---|---|---|
| Rust | 1.98.1 (`rust-toolchain.toml`) | wasmnet's own; the netstack is built with it from the checkout |
| `wasmtime` | `=50.0.1`, wasmnet's feature set | the host's runtime; the same features so cargo builds one wasmtime |
| `wit-bindgen` | `=0.61.1` | guest and host must agree on the component-model async ABI |
| `wasip3` | `=0.8.0` | the WASI 0.3 bindings wasmnet's apps use with that wit-bindgen |
| `wac`, `wasm-tools` | 0.12.0, 1.261.0 | what wasmnet builds with; `xtask` warns on another version |
| `wasmnet-host` | git `rev` | everything else follows from it, including the WIT copies |

## The node's contract

The component imports `wasi:sockets`, `wasi:clocks`, `wasi:cli` (stdout; Rust's standard
library adds the WASI 0.2 `cli` and `io` imports), `wasi:config/store` for its config, and
`wasmnet:sockets-ext/multicast`. It reports events as lines on stdout (D14), which the host
journals with their virtual time (`DeviceOptions::journal_stdio`); it does not import the
wasmnet-only `wasmnet:link/log`, so a native or browser host need not serve it.

## Gaps and friction in the public library

Each is concrete enough for an issue upstream.

1. **WIT is not consumable from outside the tree.** `wasmnet_app_kit::app_bindings!` expands to
   `wit_bindgen::generate!` with paths `../../../wit/...` relative to the *calling* crate, so
   it works only for crates in `components/apps/`. wit-bindgen reads WIT only from paths
   inside the invoking crate, and wasmnet publishes its WIT in no package. We copy four
   packages into `wit/deps/` and `xtask` fails when they drift from the pinned revision. Ask:
   ship the WIT in a crate whose build script exports its path, or publish the packages to a
   WIT registry, and make the macro usable from any crate.
2. **The netstack does not build as a plain dependency**, because of the smoltcp patch (see
   above): a dependent must copy the patch and write a wrapper cdylib, and there are no
   published component artifacts. Ask: release assets per revision
   (`netstack.wasm`, `switch.wasm`, with hashes), or upstream the two smoltcp patches.
3. **wasmnet's `xtask build` cannot be reused.** It builds every component and composition of
   wasmnet into wasmnet's own target directory, with no way to pick components or an output
   directory. Our `xtask` repeats its logic and hard-codes wasmnet's package names
   (`wasmnet-netstack`, `wasmnet-switch`) and artifact names. Ask: `build --only <names>
   --out-dir <dir>`, or a documented list of component packages.
4. **`wasmnet-host` does not re-export wasmtime.** `Host::load` returns
   `wasmtime::component::Component`, so an embedder must depend on wasmtime itself with the
   exact version and feature set, by hand. Ask: `pub use wasmtime;`.
5. **`docs/design/writing-an-app.md` assumes an app inside the repository** (the member glob,
   `app_bindings!`, `cargo xtask build`). Ask: a section for an app in another repository:
   which WIT to vendor, how to build the netstack, how to compose.
6. **The tool versions are prose only.** The versions (`wac`, `wasm-tools`,
   `wasmtime-cli`) live in wasmnet's README and CONTRIBUTING only; an embedder copies them.
   Ask: one machine-readable place (for example in the xtask crate).

## Consequences

- `cargo test --workspace` includes the scenarios, which need `target/components/`; without it
  they fail with a message that says to run `cargo run -p xtask -- build`.
- After changing a component, build again: the scenarios load what is on disk.
- Bumping wasmnet is one `rev`, then `cargo run -p xtask -- wit` and the checks.
