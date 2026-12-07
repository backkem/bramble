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
   emulated Linux, no native-only core logic. One exception, the owner's (decision 0067):
   `bramble-carrier` is a WASI 0.2 component, because the TLS it needs to reach a relay exists
   for components only as 0.2's `wasi:tls`; it moves to 0.3 when TLS reaches 0.3.
2. **Node-to-node networking is karyon**, with rust-libp2p as the fallback.
3. **Dependencies on other repositories** are git dependencies at a fixed revision of a public
   repository. Local overrides go in `.cargo/config.toml`, which is ignored.

## The goal function

The owner's aim for every design, against which a choice is judged. Practice may be messier;
this is where it should go. Hard rule 1 is its first line made strict.

- Wire as little as possible outside the node: how parts connect is said once, in the
  composition.
- Keep a host's own code as small as possible: code of its own only where the platform leaves
  no choice.
- A host's functions are WebAssembly components, protocols included wherever that is possible.
- What belongs to an app is in app components.
- No component instantiates WebAssembly: what a node holds is linked into a composition (its
  fixed core only) or started through the fabric's hooks on the host's one engine, as a replica
  is.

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
- **No unsafe code**, but for what a system makes unavoidable: the components' generated
  bindings, and the host, where a system's own calls live (`brambled`'s `signals` module, the
  one module of hand-written unsafe code: two system calls declared by hand, each with its
  safety comment; its Unix half is checked by sending signals to a box, its Windows half by no
  test; decision 0063). Everything else stays `forbid`.
- **Tests state laws**, not examples only: property tests for algebraic laws and round trips,
  plus a few readable examples that double as documentation.
- **Dependencies:** a high-quality dependency is welcome where it carries real weight
  (cryptography, a runtime). For anything small, a little copying is better than a dependency.
  Every new dependency is named in the commit message with its reason.
- **Words:** use `docs/glossary.md`. If a thing needs a new name, add it there in the same commit.
- **Decisions** that a reader would otherwise have to rediscover get a short record in
  `docs/decisions/`: context, decision, what was not chosen.

## Checks

A change is done when these pass. The `ci` workflow runs them on every push to `main` and on
pull requests (the page's checks it does not run are named below).

The component build needs `wac` and `wasm-tools` on `PATH`, and `wasmtime` for the tests run as
wasm, at the versions the wasmnet revision uses:
`cargo install --locked wasmtime-cli@50.0.1 wasm-tools@1.261.0 wac-cli@0.12.0`.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
# Each component, for its own target:
for p in bramble-node bramble-client bramble-fabric bramble-front bramble-mdns bramble-disk \
         bramble-meeting bramble-http-out bramble-http-edge bramble-meeting-probe bramble-meeting-relay \
         bramble-http-exports bramble-http-client bramble-http-fetch bramble-way-out-probe bramble-peers \
         bramble-app-pages bramble-app-noticeboard bramble-terminal karyon-wasi; do
  cargo clippy --target wasm32-wasip2 -p $p --all-targets -- -D warnings
done
# wasmnet's netstack, switch and router, built from the pinned wasmnet revision; our
# components; the composed nodes (compositions/*.wac); all validated. The terminal's root
# filesystem is packed by wasmshim's packer from its recipe, its two programs downloaded over
# https once (toybox from landley.net, curl from github.com) and checked by SHA-256. Writes
# target/components/. The first run builds wasmnet's components (a few minutes).
cargo run -p xtask -- build
# Includes `brambled`'s checks (`crates/brambled`, decision 0053), which start native processes
# on the loopback address with the composed node from target/components/: boxes that claim and
# join, one refused, one killed and seen `down`, one stopped with `host quit` and seen `down` at
# once with its copy taken (decision 0063), one back from its files, one moved by a copy of
# its directory, files damaged on purpose, `ctl` (a box entering a mesh rooted at an owner key
# through it, decision 0059; two boxes entering one mesh from one key file by `ctl enter`, the
# key in nothing they wrote, decision 0064), and three boxes given no address that find each
# other by a hello on loopback multicast and by mDNS (decision 0054), and three boxes each with
# its app space (decision 0057): Pages applied through one box's console runs on two, one is
# killed and the third stands in (about 2.5 min); what a release relies on (decision 0066:
# `key new`, `--version`, components checked against their manifest, a changed one refused);
# boxes that meet (decision 0067: `--meet` at a relay on the loopback address over TLS with a
# made-up authority: two boxes of one key entered by `ctl enter` link over the host's UDP and
# read across a value put on one; with `--stun` one offers the address a STUN responder on the
# loopback address saw, one whose server never answers links all the same and says so; a box of
# another key never meets them; a box that cannot make
# one of its own devices stops, saying which; every check fails at a box's first `infra-failed`);
# a box's way out (decision 0067: `--way-out loopback`, a TLS responder on the loopback address
# with a made-up authority added by `--roots`, a request and a WebSocket through the node's one
# rule, one no rule names refused, a UDP echo and the uplink's STUN answer from one socket; an
# empty grant that lets nothing leave; `502` without a way out; with the cargo feature `probe`,
# which a release does not build: the two commands after this);
# `bramble-box`'s laws and vectors; and `bramble-disk`'s laws.
cargo test --workspace
cargo clippy -p brambled --features probe --all-targets -- -D warnings
cargo test -p brambled --features probe --test way_out
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
# The protocol crates and the components also run their tests as wasm, inside wasmtime:
for p in bramble-membership bramble-owner bramble-door bramble-access bramble-gossip bramble-state bramble-store bramble-apps \
         bramble-facts bramble-appnet bramble-fabric bramble-front bramble-mdns bramble-disk \
         bramble-http-wire bramble-meeting bramble-http-out bramble-http-edge \
         bramble-meeting-probe bramble-meeting-relay bramble-http-client bramble-way-out-probe \
         bramble-peers bramble-webrtc bramble-node bramble-client bramble-app-pages bramble-app-noticeboard \
         bramble-terminal karyon-wasi; do
  CARGO_TARGET_WASM32_WASIP2_RUNNER=wasmtime cargo test --target wasm32-wasip2 -p $p
done
```

The page (`web/`) when it or a component it runs changes, with Node 24, pnpm (the version
`web/package.json` names; `corepack enable` provides it) and a Chromium
(`web/README.md`):

```sh
cargo run -p xtask -- web     # the components, wasmnet's page simulator, staged in web/
cd web && node scripts/signaller.mjs   # the signaller's package, packed from the revision web/signaller.json pins
pnpm install --frozen-lockfile && pnpm run build && pnpm test
# Two tabs, one mesh (decision 0058), its own command: two pages linked in one browser, then two
# browser contexts met by hand. Chrome binds its ICE sockets to every interface, so run it in a
# sandbox or a CI runner, not on a machine whose network you care about.
pnpm run test:tabs
# Two tabs through the signaller (decision 0060), its own command and its own build: the
# signaller's standalone relay built from the same pin (cargo), the page built with a loopback
# relay, which the check starts there. Nothing beyond loopback. Build again without BRAMBLE_RELAY
# afterwards.
node scripts/signaller.mjs --relay && BRAMBLE_RELAY=http://127.0.0.1:47843 pnpm run build && pnpm run test:signaller
# "Expand mesh" (decision 0064), its own command, on the same build: a key copied, imported and
# downloaded, and from a passkey (Chrome's virtual authenticator); one mesh per key, the note
# kept as tabs close (decision 0062); the key never shown on the page; the confirmation while a
# tab holds objects nowhere else. Nothing beyond loopback. Screenshots at a phone's width in shots/.
pnpm run test:passkey
# A tab that meets through its own node (decision 0067, section 13.4), its own command and its
# own build, behind the switch: its meeting device and HTTP edge device started by its node, the
# page serving their fetch, WebSocket and peers; two tabs of one key through the loopback relay:
# one mesh, notes both ways, the replication mark and the close rules, a wrong clock said in words.
# The published page is this build (pages.yml): on it run as well pnpm test, test:tabs and
# test:passkey. Build again without the two variables afterwards.
BRAMBLE_MEETING=device BRAMBLE_RELAY=http://127.0.0.1:47843 pnpm run build \
  && pnpm run test:meeting && pnpm test && pnpm run test:tabs && pnpm run test:passkey
# A tab and a brambled box of one key, one mesh (decision 0067), on the same build, after
# `cargo build -p brambled` and `cargo run -p xtask -- build`: the box started beside the
# loopback relay (a TLS front for it), entered by `ctl enter`, a tab importing the key; one mesh,
# a note and a value across, the replication mark, the box keeping both for a second tab, the box
# stopped and the tab starved; a box of another key never linked; the other order (a tab makes
# and downloads its key and keeps the door, a box started with `--way-out any,loopback` and
# entered with that file calls); a box granted a LAN that is not this machine's says why it
# cannot link and runs on.
pnpm run test:meeting-box
```

The `ci` workflow runs all of these but `test:tabs`, `test:signaller` and `test:passkey`, which
are run by hand when the page's link or its key change; `test:passkey` holds the check that the
key is never shown on the page. The `pages` workflow, which publishes the page, runs `pnpm test`
only before it does.

`brambled`'s releases (decision 0066), when `crates/brambled`, `crates/brambled/release/`, the
installers (`install.sh`, `install.ps1`) or `.github/workflows/release.yml` change. The `release`
workflow does it all on a tag, for five targets each on its own platform, and on a manual run,
which releases nothing: run it by hand from the Actions tab before tagging. Locally, in a Linux
environment with `musl-tools` (for `musl-gcc`), `python3` and `dash`, and `wasm-tools` and `wac`
as above:

```sh
# Builds with `xtask build --without-image` (no terminal image, nothing fetched but crates),
# prints the manifest's SHA-256; with a full build's directory as a second argument it builds
# nothing, and gives the same manifest.
sh crates/brambled/release/pack.sh components dist/components
for t in v0.0.1-test.1 v0.0.1-test.2; do
  sh crates/brambled/release/pack.sh archive $t x86_64-unknown-linux-musl dist/components dist/out
done
# The first five minutes against an archive, unpacked: three boxes, one mesh, a value read across.
(mkdir -p dist/five && cd dist/five && tar -xzf ../out/brambled-v0.0.1-test.1-x86_64-unknown-linux-musl.tar.gz \
  && sh ../../crates/brambled/release/first-five.sh brambled-v0.0.1-test.1-x86_64-unknown-linux-musl run)
# install.sh against the two releases served on loopback: installed through a pipe, updated, a
# wrong checksum, an archive of another shape, an unknown platform and an unreadable API refused
# in words, half the script doing nothing.
sh crates/brambled/release/check-install.sh install.sh dist/out v0.0.1-test.1 v0.0.1-test.2 dist/inst
shellcheck install.sh crates/brambled/release/*.sh
```

On Windows, `install.ps1` against two archives laid out as local files (a `.zip` of
`brambled-<tag>-x86_64-pc-windows-msvc/` with `brambled.exe` built with the release's three
variables, `components/` and its manifest, and a `.sha256` beside it), into a directory of its own
(nothing installed elsewhere, no `Path` changed):
`powershell -ExecutionPolicy Bypass -File crates\brambled\release\check-install.ps1 -Script install.ps1 -Archives <dir> -One <tag 1> -Two <tag 2> -Work <dir>`.

The seeded simulator, the scenario tests on wasmnet and the measures that the decision records
cite are kept in the development tree and are not part of these checks yet
(`docs/decisions/README.md`).
