# Working in this repository

Rules for anyone changing this tree, AI coding agents included. The repository is public, so
everything in a commit, pull request or comment is public too. `README.md` says what Bramble is;
`docs/glossary.md` is the vocabulary; `docs/decisions/` records why things are as they are;
`spec/` is the access model and its seam, normative: where a part moved onto it and `spec/`
differ, a decision record says which is wrong.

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

## Access is decided in one place

The owner's rule, held as strictly as a hard rule. `spec/` says what the model is and where its
seam lies. A part built before the rule and not yet moved onto it says so in its docs. Nothing
new is built the old way.

- **One crate decides who may do what**: the access core, sans-IO. The model (principals,
  scopes, resources, actions, grants, contexts), every record's bytes, the checking of every
  credential, grant and delegation, their resolution, and the one evaluator are there and
  nowhere else. Secrets are under it as everything else is.
- **Every other part of the stack is an enforcement point, and holds no rule.** It offers a
  hook where a thing is asked for. At the hook it says what arrived (the bytes that claim who
  is asking, the action, the resource), gets the core's answer, and carries it out: lets the
  thing through, or refuses in the core's words and writes the core's line.
- **Never outside the core:** a comparison of a principal, a key, a name, a prefix, an address,
  a hash or a role that decides access; a permission type, an allow-list or a rule format of a
  part's own; reading or checking a credential, a token, a signature of the model or a grant; a
  default of a part's own ("no rule, so yes"); an answer kept longer than the answer says; the
  wording of a refusal.
- **A protocol's own way of saying who asks** (S3's signature, a token on a request, a key
  proven on a link, the port a device is plugged into) is an adapter: it hands the core what
  arrived, in the form `spec/` gives, and decides nothing.
- **A new thing to guard is a resource kind and an action stated to the core**, not a check in
  the part that holds the thing.
- **Take what exists.** Where a published standard fits (an IETF RFC, OAuth), the bytes and the
  exchange are the standard's and `spec/` names it with its section; a form of our own needs
  its reason there.
- **In review, a decision about access made outside the core is a defect**, whatever it saves,
  and so is a second copy of one made inside it.

**The rule's own check** is a test, `cargo test -p xtask --test access_rule` (in `cargo test
--workspace`; `spec/enforcement.md`, section 7). It reads the crate graph and the sources and must
find exactly what its ledger, `xtask/tests/access_rule/ledger.txt`, lists: each place outside the
core that still decides, with the rung that moves it. A finding the ledger lacks is a new decision
outside the core: ask the core instead, never add a line to pass. A line the tree lacks is a place
that moved: delete it (or write the marks left) in the same commit. The ledger only shrinks. What
a scan of tokens cannot see (a decision in plain code over plain values) stays a reviewer's.

## Package quality

Every crate is written to be read by a stranger.

- **One subject per crate**, named for the subject (`bramble-gossip`, not `bramble-core`). A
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
- **Unsafe code is a tool, for a stated target.** It is right where a system leaves no other way,
  and where a measurement says that the safe form costs something that matters. Then: one small
  module with a safe surface, so that no caller can break it; the reason with its number beside
  it; a `SAFETY` comment on every block; a test that would catch the mistake, under Miri where Miri can run it. In
  doubt it is proven with [Anneal](https://github.com/google/anneal), a verifier for Rust (alpha at
  the end of 2026: good at finding what is wrong, not yet a judge of what is right). A dependency
  taken only to avoid a few unsafe lines is the worse choice. The workspace's lint stays `forbid`;
  a crate that has such a module says `deny` and lifts it for that module alone. So far: the
  components' generated bindings, and `brambled`'s `signals` (two system calls declared by hand;
  its Unix half is checked by sending signals to a box, its Windows half by no test; decision 0063),
  `bramble-native-host`'s `free` (three that ask Windows what is free and what this program takes, tests asking them; decisions 0117
  and 0124), `bramble-workbench-commands`' `first` (one, `waitpid`; decision 0104), and the phone's app
  (`app/android`): its machine code run where it lies in the library (`machine`, `in_place`), the
  entry from Java, and `stage`'s window and compiled views.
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
pull requests (none of the page's, which are run by hand: below).

The component build needs `wac` and `wasm-tools` on `PATH`, and `wasmtime` for the tests run as
wasm, at the versions the wasmnet revision uses:
`cargo install --locked wasmtime-cli@50.0.1 wasm-tools@1.261.0 wac-cli@0.12.0`.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
# Each component, for its own target:
for p in bramble-node bramble-client bramble-fabric bramble-front bramble-localhost bramble-mdns bramble-disk \
         bramble-meeting bramble-http-out bramble-http-edge bramble-meeting-probe bramble-meeting-relay \
         bramble-http-exports bramble-http-client bramble-http-fetch bramble-way-out-probe bramble-peers \
         bramble-app-pages bramble-app-noticeboard bramble-app-thicket bramble-app-fireflies bramble-app-try-it bramble-screen-probe wgpu-wasi \
         bramble-terminal bramble-tty-http bramble-vt-view bramble-workbench bramble-rootfs bramble-packed bramble-devenv bramble-tcp-out \
         bramble-folder bramble-http-serve bramble-replica karyon-wasi; do
  cargo clippy --target wasm32-wasip2 -p $p --all-targets -- -D warnings
done
# The admission component (decision 0081) and the QR component (decision 0090) are built for
# wasm32-unknown-unknown, where std imports nothing:
cargo clippy --target wasm32-unknown-unknown -p bramble-admission --lib -- -D warnings
cargo clippy --target wasm32-unknown-unknown -p bramble-qr-modules --lib -- -D warnings
# wasmnet's netstack, switch and router, built from the pinned wasmnet revision; our
# components; the composed nodes (compositions/*.wac); all validated. The terminal's root
# filesystem is packed by wasmshim's packer from its recipe, its two programs downloaded over
# https once (toybox from landley.net, curl from github.com) and checked by SHA-256. Writes
# target/components/. The first run builds wasmnet's components (a few minutes).
cargo run -p xtask -- build
# Includes `brambled`'s checks (`crates/brambled`, decision 0053), which start native processes
# on the loopback address with the composed node from target/components/: boxes entered by the
# owner's admission and joined, one refused, one killed and seen `down`, one stopped with `host quit` and seen `down` at
# once with its copy taken (decision 0063), one back from its files, one moved by a copy of
# its directory, files damaged on purpose, `ctl` (a box entering a mesh rooted at an owner key
# through it, decision 0059; two boxes entering one mesh from one key file by `ctl enter`, the
# key in nothing they wrote, decision 0064), a removal by the owner's `ctl remove` and a box's
# `ctl leave --for-good` (decision 0081, section 6), the crossing of four boxes of membership
# version 2 by one `ctl cross`, its failures, and their secret and lease used after it (decision
# 0081, section 4, `tests/cross.rs`, `tests/cross_used.rs`), and three boxes given no address
# that find each other by a hello on loopback multicast and by mDNS (decision 0054), and
# three boxes each with its app space (decision 0057): Pages applied through one box's console
# runs on two, one is killed and the third stands in (about 2.5 min); what a release relies on
# (decision 0066:
# `key new`, `--version`, components checked against their manifest, a changed one refused;
# the owner's image, decision 0070: `ctl image` putting Pages by its hash into two boxes' store
# and applying it, served through `host visit`; the same file again writing nothing; a wrong file
# under a stated name refused in words; the owner's put, decision 0073: `ctl put` of one file,
# and of ones of 1.5 and 40 MiB, safe, read back by a visitor, refused in words and by the store;
# both tools signing their one request themselves, the key in nothing a relay between tool and
# box carried, decision 0072);
# boxes that meet (decision 0067: `--meet` at a relay on the loopback address over TLS with a
# made-up authority: two boxes of one key entered by `ctl enter` link over the host's UDP and
# read across a value put on one; with `--stun` one offers the address a STUN responder on the
# loopback address saw, one whose server never answers links all the same and says so; a box of
# another key never meets them; a box that cannot make
# one of its own devices stops, saying which; a box with no key joins by a code, decision 0090:
# a box of the owner's key keeps the room as the page does, `ctl join` adds a box, and a box in a
# mesh, a used code, a closed room, a No, another owner's answer and two phones at one code are
# each refused in words; every check fails at a box's first `infra-failed`);
# a box's way out (decision 0067: `--way-out loopback`, a TLS responder on the loopback address
# with a made-up authority added by `--roots`, a request and a WebSocket through the node's one
# rule, one no rule names refused, a UDP echo and the uplink's STUN answer from one socket; an
# empty grant that lets nothing leave; `502` without a way out; with the cargo feature `probe`,
# which a release does not build: the two commands after this); one key at the way out (decision
# 0074, the same feature: a made-up key put by `ctl secret` from a file and from standard input,
# put on what `--allow` names by the edge device and on nothing else, changed while the box runs,
# removed, over the cap, under `--way-out none`; on Unix a key file and a secret others can read
# refused; no eight characters of a key in a line, a file, the compile cache or the command line);
# a box's own token (decision 0078, the same feature: its federation key made by `ctl lease`, the
# issuer given what `ctl jwks` prints, a token asked with its assertion at a stand-in of the
# provider's token endpoint over TLS on the loopback address and put on, a revoked one replaced by
# one resend, the lease removed and refused in words; no eight characters of the key or a token
# in a line or a file but the lease's); `--sign-in` refused without `--sign-in-host` (decision
# 0091: no host is assumed);
# the mesh's apps in this machine's browser (decision 0092, `--localhost`): the noticeboard at
# `noticeboard.localhost` with its replica on the other box, notes both ways, foreign hosts and
# another site's page refused, `::1` too, the other box killed, no flag no port, a port in use at `::1`
# said and opened once free, a box that left for good joining anew;
# a box's workbench (decision 0096, `tests/workbench.rs`, `--workbench`): the general device with the
# terminal's root filesystem: its page by its name, for who shows what the box's key makes (decision 0127: every path refused without,
# with a wrong one, an old ticket and a used one; `ctl workbench address`, the cookie, both after a kill; the key in no line and no other file), another site's requests and a
# stranger's name refused, a line typed and its answer on the screen, a hundred pages that come and go while it stands still, five kinds of address that are not
# the Internet's refused in the access core's words, and the box killed and back with the home kept;
# and two devices beside it (`--beside`): one it asks by its name, which reaches nobody itself, refused in
# the core's words, and keeps its files up to the bound its settings state, and one whose program ends;
# a box stopped the instant 50 MB were written and back with them; and a workbench its host ended, the box
# running on, its page saying what happened, and the home there at the next start;
# and an app put on the box from the workbench by requests with no key (decision 0104): opened by its name,
# its file by a link on the workbench's page (decision 0109),
# a version that is no component told why while the first answers, another's name and an object refused;
# the boxes' names (decision 0093, `--name`): each read by the other box, kept over a start without it,
# a text that is no name refused;
# two boxes that met and are left alone, the steps of their loops counted and held under a bound (decision 0110);
# `--grant` (decision 0077, a shortcut: `tests/grant.rs`): refused for a malformed field, given
# twice, or covering an app an `--allow` rule names, and a box started with one saying so; and
# `ctl made` (section 5) on two boxes given it: the names under its prefix listed with their
# state and bytes and removed by the tool's own signed requests, the owner's app and the agent's
# own place left, a covering prefix and (Unix) a key others can read refused, the key in nothing;
# a box started twice with one compile cache that compiles nothing the second time, one given a
# cache it cannot make that runs without and says so, and `--compile-cache off` (decision 0069);
# `bramble-box`'s laws and vectors; `bramble-disk`'s laws; and the access rule's own check against
# its ledger (`xtask/tests/access_rule`, section 7 of `spec/enforcement.md`). The checks' boxes
# keep what they compile in target/compile-cache/ (`BRAMBLE_COMPILE_CACHE` names another
# directory, or `off`).
cargo test --workspace
cargo clippy -p brambled --features probe --all-targets -- -D warnings
cargo test -p brambled --features probe --test way_out --test one_key --test lease --test cross_used
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
# The protocol crates and the components also run their tests as wasm, inside wasmtime:
for p in bramble-keys bramble-owner bramble-qr bramble-admission bramble-door bramble-name bramble-vt bramble-glyphs bramble-access bramble-sigv4 bramble-gossip bramble-state bramble-store bramble-apps \
         bramble-facts bramble-appnet bramble-fabric bramble-front bramble-localhost bramble-mdns bramble-disk \
         bramble-http-wire bramble-out-rules bramble-federation bramble-sign-in-lease bramble-provider-standin \
         bramble-meeting \
         bramble-http-out bramble-http-edge bramble-http-exports \
         bramble-meeting-probe bramble-meeting-relay bramble-http-client bramble-way-out-probe \
         bramble-peers bramble-webrtc bramble-node bramble-client bramble-app-pages bramble-app-noticeboard bramble-app-thicket bramble-app-fireflies bramble-app-try-it \
         bramble-terminal bramble-tty-http bramble-vt-view bramble-workbench bramble-rootfs bramble-packed bramble-devenv bramble-tcp-out \
         bramble-folder bramble-http-serve bramble-replica karyon-wasi; do
  CARGO_TARGET_WASM32_WASIP2_RUNNER=wasmtime cargo test --target wasm32-wasip2 -p $p
done
```

JavaScript's development environment (`devenvs/javascript`, decision 0117), a workspace of its own, when it, `xtask` or a crate it
is made with changes; after `xtask -- build`, with `rustup target add aarch64-unknown-linux-musl` once:

```sh
(cd devenvs/javascript && cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test \
  && cargo clippy --target wasm32-wasip2 -p bramble-js-wasi -p bramble-js-app -p bramble-js-devenv -- -D warnings)
# The file, and the plain shell to try it at (`crates/brambled/README.md`, "A workbench"); the first fetches xterm.js, toybox
# and 14 of Alpine's packages once, checked by SHA-256. The CI does not make that one: Alpine takes a package's old file away when a
# newer comes, and `xtask shell` then says what to do.
cargo run --release -p xtask -- shell target/shell.wasm
cargo run --release -p xtask -- javascript target/javascript.wasm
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
# one mesh, notes both ways, the replication mark and the close rules, a wrong clock said in words,
# against a relay that asks proof of work as the published one does.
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
# cannot link and runs on; given `BRAMBLED_V2` and `BRAMBLE_COMPONENTS_V2` (a release of
# membership version 2), a box of it links to a tab of its key, is never a member, and the
# tab's dialog says so (decision 0081).
pnpm run test:meeting-box
# A phone joins by a code (decision 0090), on the same build: boxes with no key started with
# `--meet` at the loopback relay's TLS front; the tab makes a code in "Add a device", a box takes it
# by `brambled ctl <dir> join -`, the tab asks with the short code alone and the box shows the same;
# added, entered, one mesh. Refused in words: the used code, a code whose dialog closed, a second
# caller, a No, a damaged code, a box in a mesh already; a tab and a box whose clock is 10 minutes
# off (the box's process alone, by a library `cc` compiles), a box with no way to the relay and a tab
# that goes Back before the link, each said as that. No byte of the owner secret or the root in
# the relay's traffic, a line or a file but the root's own. Screenshots at a phone's width.
pnpm run test:join
# A tab runs an app's image it was not built with (decision 0071), on the same build, after
# `cargo run -p xtask -- build` (Pages from target/components): the owner's image put through box
# 0, a Deployment by its hash, the node's supply translated in the tab, a replica serving a
# visitor; the translator missing, a replica failed in the node's words and the tab running on;
# wrong bytes under a name refused by the store; the tab's translation equal to the build's, byte
# for byte.
pnpm run test:images
# One box of the page stopped and started 50 times: it boots each time, and the WebAssembly memories
# alive in the run's Worker do not grow. On any build, half a minute.
pnpm run test:restarts
# The game's tab and the host of its view (decision 0098), on any build and Chromium's WebGPU in
# software: nothing of it fetched before the tab is opened; two rounds at a phone's width and a
# desktop's, by a finger and by keys; the whole screen and the ways out of it; a view that hangs left,
# ended and started again; the ranges of a mapped buffer; the line where there is no WebGPU. Half a minute.
pnpm run test:game
```

No workflow runs these: they are run by hand before a push that changes the page or a component it runs.
`test:tabs`, `test:signaller`, `test:passkey`, `test:images` and `test:restarts` only when the page's link, its key or
what runs an image changes (`test:images` needs the components' build); `test:passkey` holds the check that the
key is never shown on the page. The `pages` workflow builds the page and publishes it.

`brambled`'s releases (decision 0066), when `crates/brambled`, `crates/brambled/release/`, the
installers (`install.sh`, `install.ps1`) or `.github/workflows/release.yml` change. The `release`
workflow does it all on a tag, for five targets each on its own platform and for an Android phone, and on a manual run,
which releases nothing: run it by hand from the Actions tab before tagging. Locally, in a Linux
environment with `musl-tools` (for `musl-gcc`), `wasm-tools` and `wac` as above:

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
# The app kit of the same build (decision 0068).
sh crates/brambled/release/pack.sh kit v0.0.1-test.1 target/components dist/components dist/out
shellcheck install.sh crates/brambled/release/*.sh
# The licences of what others wrote and an archive holds, as `pack.sh` puts them in: when a crate comes or goes. It fails at one whose licence is on no
# list or whose text is nowhere, and says which: `xtask/licences/by-hand.txt` is where to say it. Seconds:
cargo run -p xtask -- licences target/licences.txt brambled x86_64-unknown-linux-musl
cargo run -p xtask -- licences target/licences.txt android
# What the page serves; `xtask web` makes the same, and the page's build adds its npm packages (`web/scripts/licences.mjs`):
cargo run -p xtask -- licences target/licences.txt page
```

`cargo test --release -p bramble-access --lib -- --ignored --nocapture measure_resolution`
measures what inserting and resolving the access core's records costs at 1,000, 10,000 and
100,000 records (an insert and a taking back on the heads and concurrent with the last 100, and
the whole resolve from nothing), and the bytes that bring a new box in step, not a check (about
20 s; `BRAMBLE_MEASURE_N=<n>` measures one size alone, to read its memory, and
`BRAMBLE_MEASURE_SECS=<s>` stops making a set after that long, 900 by default, and says where; the
same under wasmtime with the runner above).

Bramble's app (`app/`, decisions 0114 and 0115) is a workspace of its own on a newer Rust, which rustup fetches, and its part for an Android phone
(`app/android/README.md`) one more. No workflow lints or tests them; `release` builds the APK. After `cargo run -p xtask -- build --without-image`, and `-- web`, on a machine with a GPU:

```sh
# Every screen drawn at a computer's three widths and a phone's, by day and by night, and pressed; every place at ten sizes, a phone on its side
# and a tablet among them: nothing out of reach, and the same picture after a turn there and back; boxes that meet by a code on the
# loopback address; and the window on a computer and its program by their remote control, with nothing shown or sounded (Windows alone: on Linux those two do not
# build yet, so there `-p bramble-screens -p bramble-home-node` in the place of `--workspace`). Pictures in target/pictures/.
(cd app && cargo fmt --all --check && cargo clippy --workspace --all-targets --features bramble-screens/made-up -- -D warnings \
  && cargo test --workspace --features bramble-screens/made-up)
# app/android: the app for a phone, a workspace of its own whose Wasmtime is patched (its README.md): what cargo wants there first, then its lints for this machine
# and for a phone, and its tests, which start no Android. About 5 minutes cold, seconds warm:
cargo run -p xtask -- android ready
(cd app/android && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings \
  && cargo clippy --target aarch64-linux-android -p bramble-android -p bramble-android-stage -p bramble-code-reader -- -D warnings \
  && cargo test --workspace)
# Its APK, signed with a key of this machine, after `cargo run -p xtask -- build --without-image`. The `release` workflow builds the published one
# and signs it in a job of its own, the only one that has the key:
cargo run --release -p xtask -- android target/bramble.apk
# The licences of what is in the program for a computer, whoever gives one to somebody:
cargo run -p xtask -- licences target/licences.txt desktop
```

The seeded simulator, the scenario tests on wasmnet and the measures that the decision records
cite are kept in the development tree and are not part of these checks yet
(`docs/decisions/README.md`).
