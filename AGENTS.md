# Working in this repository

Rules for anyone changing this tree, AI coding agents included. The repository is public, so
everything in a commit, pull request or comment is public too. `README.md` says what Bramble is;
`docs/glossary.md` is the vocabulary; `docs/decisions/` records why things are as they are.

## Commits and pull requests

- **No session identifiers.** Never put a session ID or session link in a commit message, a pull
  request title or description, a comment or a file. This covers trailers such as
  `Claude-Session:` and any `claude.ai/code/session_...` URL, and the equivalent from any other
  tool.
- **No "generated with" footers.** Do not add lines such as "Generated with Claude Code", tool
  badges or tool links to commits, pull requests or comments.
- A plain `Co-Authored-By:` trailer naming the model is fine.
- **No local paths, hosts or machine names** in any committed file or message.

If your tooling adds these lines by default, remove them before committing or opening a pull
request. Rewriting pushed history to remove them afterwards does not fully erase them from
GitHub.

## Hard rules

1. **The node is components.** Core node software is WebAssembly components on WASI 0.3. No
   emulated Linux, no native-only core logic.
2. **Node-to-node networking is karyon**, with rust-libp2p as the fallback.
3. **Dependencies on other repositories** are git dependencies at a fixed revision of a public
   repository. Local overrides go in `.cargo/config.toml`, which is ignored.

## Package quality

Every crate is written to be read by a stranger.

- **One subject per crate**, named for the subject (`bramble-membership`, not `bramble-core`). A
  crate's docs open with what it is for, in one sentence.
- **Apps apart from the system, by name and place.** System and core crates and components are
  `bramble-<subject>` under `crates/` and `components/`; an app is `bramble-app-<name>` under
  `apps/<name>/`, its config keys `app.bramble-app-<name>.*`.
- **Small public surface.** Every public item is documented. Public enums that may grow are
  `#[non_exhaustive]`. Nothing is `pub` for the convenience of tests.
- **Protocol crates are sans-IO**: `#![no_std]` with `alloc`, no clock, no randomness, no
  sockets, no filesystem. The caller supplies time, random bytes and stored state.
- **Deterministic by construction.** Ordered collections (`BTreeMap`, `BTreeSet`) wherever order
  can reach bytes, hashes or outputs. No `usize` in anything hashed, signed or sent.
- **Bytes are the contract.** Encodings are hand-written, versioned and canonical: one valid
  encoding per value, and decoding rejects the rest. Golden vectors are checked in.
- **Untrusted input never panics.** Decoders and message handlers return errors. No `unwrap`,
  `expect`, indexing or arithmetic that can overflow on bytes from outside.
- **Tests state laws**, not examples only: property tests for algebraic laws and round trips,
  plus a few readable examples that double as documentation.
- **Dependencies:** a high-quality dependency is welcome where it carries real weight
  (cryptography, a runtime). For anything small, a little copying is better than a dependency.
  Every new dependency is named in the commit message with its reason.
- **Words:** use `docs/glossary.md`. If a thing needs a new name, add it there in the same commit.
- **Decisions** that a reader would otherwise have to rediscover get a short record in
  `docs/decisions/`: context, decision, what was not chosen.

## Checks

A change is done when these pass. The `ci` workflow runs them on every push and pull request.

The component build needs `wac` and `wasm-tools` on `PATH`, and `wasmtime` for the tests run as
wasm, at the versions the wasmnet revision uses:
`cargo install --locked wasmtime-cli@50.0.1 wasm-tools@1.261.0 wac-cli@0.12.0`.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
# Each component, for its own target:
for p in bramble-node bramble-client bramble-fabric bramble-front bramble-disk \
         bramble-app-pages bramble-app-noticeboard bramble-terminal karyon-wasi; do
  cargo clippy --target wasm32-wasip2 -p $p --all-targets -- -D warnings
done
# wasmnet's netstack, switch and router, built from the pinned wasmnet revision; our
# components; the composed nodes (compositions/*.wac); all validated. The terminal's root
# filesystem is packed by wasmshim's packer from its recipe, its two programs downloaded over
# https once (toybox from landley.net, curl from github.com) and checked by SHA-256. Writes
# target/components/. The first run builds wasmnet's components (a few minutes).
cargo run -p xtask -- build
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
# The protocol crates and the components also run their tests as wasm, inside wasmtime:
for p in bramble-membership bramble-gossip bramble-state bramble-store bramble-apps \
         bramble-facts bramble-appnet bramble-fabric bramble-front bramble-disk bramble-node \
         bramble-client bramble-app-pages bramble-app-noticeboard bramble-terminal karyon-wasi; do
  CARGO_TARGET_WASM32_WASIP2_RUNNER=wasmtime cargo test --target wasm32-wasip2 -p $p
done
```

The page (`web/`) when it or a component it runs changes, with Node 24 and a Chromium
(`web/README.md`):

```sh
cargo run -p xtask -- web     # the components, wasmnet's page simulator, staged in web/
cd web && npm ci && npm run build && npm test
```

The seeded simulator, the scenario tests on wasmnet and the measures that the decision records
cite are kept in the development tree and are not part of these checks yet
(`docs/decisions/README.md`).
