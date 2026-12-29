# 0036. The public tree: what a stranger sees first, and how it is cut

Status: accepted for rungs O9 and O10 ("The opening-up ladder", `PLAN.md`). Builds on 0022 (the
runtime opens first). Decides no protocol and changes no component's bytes.

## Context

The owner has set the publish line (the wired page is built, and the public tree says it runs in
a browser tab and nothing else yet) and the shape of the publication: the public repository
keeps its history, and everything new lands on top of it as one commit, with workflows that
check the tree and publish the page to the repository's pages. 0022 drew the line between the
two trees roughly: the protocol crates, the components, the apps, `wit/` and the page are
public; the seeded simulator, the scenarios and the measures stay here while they still change.
This record settles the edges, reviews the layout as a stranger meets it, and makes the cut a
command that gives the same bytes every time, so that it can be cut again after more work lands.

The public repository today has a README that calls Bramble a hypothetical architecture with no
runtime, design notes of potential directions under `docs/`, brand assets, a short `AGENTS.md`
of commit rules, and a `.gitignore`.

## Decision

### What is public and what stays

| Part | Public tree | Why |
|---|---|---|
| `crates/`: membership, gossip, state, store, apps | as is | The protocols, with their unit, property, vector and wasm tests. |
| `crates/bramble-sim` | stays | 0022: the strongest evidence, the hardest to read, still changing. |
| `components/`: node, disk, fabric, front, facts, appnet, client, `karyon-wasi` | as is | The node needs `karyon-wasi`; the page runs `bramble-client` as the visitor's device. |
| `components/karyon-probe`, `compositions/karyon-probe.wac`, `wit/karyon-probe.wit` | stay | A spike, already decided to stay (`PLAN.md`); what it found is in 0005. |
| `apps/pages`, `apps/noticeboard` | as is | Pages is not on the page, but it is an app with its own tests and the general case of 0018. |
| `scenarios/` | stays | 0022. |
| `xtask`: `build`, `wit`, `web` | as is | What builds the components and stages the page. |
| `xtask/src/bin/dev.rs`: `scenarios`, `export` | stays | The development tree's own tasks. |
| `web/`, `wit/`, `compositions/` | as is | The page, the interfaces, the composed nodes. |
| `docs/decisions/`, `docs/protocol.md`, `docs/glossary.md`, `docs/wasmnet-needs.md` | as is | The design record. `docs/decisions/README.md` says which parts the records name are not published, so they still read sensibly. |
| `docs/target/` | stays | The page's mock-up, acted out by a script; the real page has replaced it, and its own README says to delete it then. Publishing it would show scripted behaviour beside the real thing. |
| `PLAN.md` | stays | A working plan: the owner's open questions, rungs, names of this tree. The public tree's plan in words is `docs/roadmap.md`. |
| `README.md`, `AGENTS.md`, `.gitignore` | replaced | By `public/README.md`, `public/AGENTS.md` (the public repository's commit rules merged with this tree's rules for code) and `public/.gitignore`. |
| the public repository's design notes | replaced | By `public/docs/`: the same files brought up to date (O10). |
| the public repository's `docs/assets/` | kept there | The banner and mark; the export does not carry them. |
| `Cargo.toml`, `Cargo.lock` | written by the export | Without the members and dependencies that stay. |

### What "done" is in the public tree

The checks of this tree that do not need the simulator or the scenarios: format; lints natively
and for `wasm32-wasip2` on every component; `cargo run -p xtask -- build`; `cargo test
--workspace` (the protocol crates', components' and apps' unit, property and vector tests);
`cargo doc` with warnings denied; the wasm runs of the same tests inside wasmtime; and the
page's build and its headless Chromium test. The public `AGENTS.md` lists them, and the `ci`
workflow runs them. What does not travel: the scenario tests, the simulator's 10,000 seeds and
its pinned trace hash, and the measures.

### The layout, reviewed

Changed here, without changing any component's bytes (the 21 components built before and after
are byte-identical):

- **Which components there are is said by their manifests.** A member with
  `[package.metadata.component] package = "bramble:<name>"` is built as a component and named so
  in compositions; a member may ask for apps of wasmnet's by name
  (`[package.metadata.wasmnet] apps`, which the scenarios do). `xtask` keeps no list of our
  components, so the public `xtask` is this tree's file as it is and builds what its workspace
  has.
- **`xtask` finds wasmnet through `wasmnet-det-cbor`**, a dependency of a public component,
  instead of `wasmnet-host`, which only the scenarios use.
- **The development tree's tasks are a binary of their own**, `xtask/src/bin/dev.rs`:
  `cargo run -p xtask --bin dev -- scenarios` replaces `cargo run -p xtask -- scenarios`.
  Since 2026-12-23 also `test` and `page`, which run the test programs and the page's checks
  several at a time; the public tree's checks stay the plain commands.
- **The karyon spike's world is a file of its own**, `wit/karyon-probe.wit`, so the node's
  package reads whole without it.
- **The root manifest ends with what only the development tree uses** (`wasmnet-host`,
  `wasmnet-disk`, `bramble-disk` as a library), under one comment line from which the export
  cuts.
- **Descriptions brought up to date**: the node's manifest (it named the node of 0012), the
  page's `package.json` (it still said "a spike"), and `web/README.md` (it pointed at the plan's
  rungs and the mock-up).

Reviewed and kept, with the reason:

- **Names.** Crates and components are `bramble-<subject>`, apps `bramble-app-<name>`, each
  crate's docs open with its purpose in one sentence, and every public item is documented (the
  workspace lints `missing_docs` and `unreachable_pub`, denied by the checks). `karyon-wasi`
  keeps its name: it is karyon's embedder hooks for WASI 0.3 and nothing of Bramble's but the
  proof of node ids; it is the part that could go upstream.
- **Public surfaces.** No public function of a protocol crate is used only by the simulator or
  the scenarios: each `pub fn`'s name was looked for outside its own crate, and the one found
  only there (`Template::container`) is an ordinary accessor.
  `bramble-disk` is also an `rlib` so that the scenarios read disks back through its key
  encoding; the encoding is the crate's subject, so that is kept.
- **`#[non_exhaustive]`.** Every public enum of the protocol crates that may grow has it. The
  three `Health` enums (gossip, store, apps) do not: up, suspect and down are D9's whole set, and
  each machine matches on them. The enums of the components are public only inside a `cdylib`,
  which nothing depends on.
- **Licences.** `MIT OR Apache-2.0` on every manifest, from the workspace; `LICENSE-MIT` and
  `LICENSE-APACHE` at the root; the WIT copies keep theirs (`wit/README.md`).
- **Pins.** The toolchain is `1.98.1` with both wasm targets (`rust-toolchain.toml`); every
  wasmnet dependency is the public repository at one revision; nothing names a local path; the
  exported lockfile names only crates.io and that revision, and the export refuses any other
  source.

For later, each a change of its own (not cheap, or in files another pair is changing):

1. **`bramble-facts` and `bramble-appnet` are libraries in `components/`.** Both are `no_std`
   records with their bytes, like the protocol crates. Proposal: move them to `crates/` once the
   work on `bramble-appnet` has landed.
2. **`bramble:node` has no version.** Proposal: `bramble:node@0.1.0` before anyone outside
   builds against it. It changes the import names in the components' bytes, so it is a change
   of the components, with the page's import list. **Done 2026-12-01**: see "The node's package
   is versioned" below.
3. **`Health` three times.** Each protocol crate has its own, to stay independent of gossip.
   Proposal: keep, and say so in each crate's docs.

### The export

`cargo run -p xtask --bin dev -- export <dir>` writes the public tree into an empty directory
from the committed tree (it refuses uncommitted changes unless told `--allow-dirty`):

1. every tracked file but those that stay (the list `PRIVATE` in `dev.rs`), as it is;
2. the files of `public/` at the root (the README, `AGENTS.md`, `.gitignore`, the design notes in
   `docs/` and the workflows in `.github/workflows/`); one that would replace a file exported as
   it is is an error;
3. `Cargo.toml` without the members that stay and without its development-only end; each line it
   drops must be found once, so a change of the manifest that the export does not know of stops
   it;
4. `Cargo.lock`: this tree's, pruned by `cargo metadata --offline` in the export, so no version
   moves; any source other than crates.io and the public wasmnet is an error;
5. a scan of every text file for local paths, this repository's name, session identifiers, tool
   footers and the shapes of secrets (key blocks, token prefixes). Local names that must not be
   written in a committed file (machines, tools) are given at run time in `EXPORT_FORBID`. Any
   finding fails the export.

Two runs from one commit give the same bytes. The result is laid over a clone of the public
repository and committed there as one commit; the files only the public repository has (its
brand assets) stay as they are. The export deletes nothing in the public repository: a later
cut that drops a file must say so in its commit.

### The workflows

`public/.github/workflows/`:

- **`ci.yml`**, on every push to `main` and every pull request: format, lints (native and
  `wasm32-wasip2`), the component build, the native tests, the docs, the wasm runs, and in a
  second job the page: `xtask web`, `npm ci`, the build, Chromium for the test, `npm test`.
- **`pages.yml`**, on a push to `main` (or by hand): the page built and tested as in `ci.yml`,
  then uploaded and deployed to GitHub Pages.

Actions are pinned by commit, with the release in a comment: `actions/checkout` v7.0.1,
`actions-rust-lang/setup-rust-toolchain` v2.0.1 (it reads `rust-toolchain.toml` and caches
`~/.cargo` and `target/` with `Swatinem/rust-cache`; its own `-D warnings` defaults are turned
off, since they would also apply to wasmnet's build), `cargo-bins/cargo-binstall` v1.29.0 (for
`wasmtime-cli` 50.0.1, `wasm-tools` 1.261.0 and `wac-cli` 0.12.0, the versions `AGENTS.md`
names), `actions/setup-node` v7.1.0 (Node 24, with npm's cache), `actions/configure-pages`
v6.0.0, `actions/upload-pages-artifact` v5.0.0 and `actions/deploy-pages` v5.0.1. Chromium for
the test is Playwright's headless shell at the version `playwright-core` pins
(`npx playwright-core install --with-deps chromium-headless-shell`), as wasmnet's page workflow
has it.

### The page from a project subpath

The page is served from `https://<owner>.github.io/<repository>/`. Every URL it loads is
relative to the page (`assets.json`, `main.js`, the Worker by `new URL('run.js',
import.meta.url)`, the components by `document.baseURI`), and its test already serves it under a
subpath (`/bramble/`), so the path is not a question.

Headers: GitHub Pages cannot set them, and the page needs none. It uses a Worker, WebAssembly and
JSPI; none of them needs cross-origin isolation. Neither the page's sources, wasmnet's binding
nor the host kit use `SharedArrayBuffer` or `Atomics.wait`, and the test's server sends no
`Cross-Origin-Opener-Policy` or `Cross-Origin-Embedder-Policy` header. GitHub Pages serves
`.wasm` as `application/wasm`, which `WebAssembly.compileStreaming` needs (seen on wasmnet's
own page, which runs the same kit). Were isolation ever needed, the only way on GitHub Pages
would be a service worker that adds the headers to its own responses; nothing here needs it.

Browsers without JSPI (all but Chromium's family today) are told so by the page, which does not
start the boxes.

### How an outside tree gets wasmnet's binding and kit (0024, gap 47)

By the same copy step as here: `cargo run -p xtask -- web` copies `network.ts`, `codec.ts` and
the host kit's tarball from the wasmnet checkout cargo fetched at the pinned revision. A
stranger needs nothing but the network once.

### The node's package is versioned (2026-12-01)

The owner decided to version the node's WIT package before the first public commit: it is
`bramble:node@0.1.0` (`wit/node.wit`).

- **What the version covers**: the whole package, every interface (`state`, `objects`,
  `fabric`) and every world in it (`node`, `fabric-adapter`, `disk-adapter`, `app-pages`,
  `app-noticeboard`). A package has one version, so the karyon spike's world in
  `wit/karyon-probe.wit`, which belongs to the same package, carries it too; it needs no version
  of its own, and the export leaves the file out as before.
- **From now on**: a change that breaks an interface or a world of the package (a function,
  record, variant case or resource changed or removed, a world's imports or exports changed so
  an existing component no longer fits) takes the next minor version while the package is `0.x`
  (`0.2.0`); a change that only adds what nothing has to use may stay. The version is named in
  `wit/node.wit` and in each component's `wit_bindgen` world (`"bramble:node/<world>@0.1.0"`),
  and the compositions wire imports by their versioned names
  (`"bramble:node/state@0.1.0"`).
- **What changed in bytes**: the import and export names inside the node, the disk adapter, the
  fabric adapter and the apps (`bramble:node/state@0.1.0` and so on) and the worlds recorded in
  their component types. The composed components (`node-*.wasm`) wire those inside; what they
  import from the host and export is unchanged, so the page's staged import list
  (`inputs/imports.json`, made by `cargo run -p xtask -- web` from the composed components) is the
  same. Nothing in the protocol crates' bytes, on the wire or at rest, changed: they know nothing
  of WIT. Nothing in the tree pins a hash of a component's bytes.
- **Not versioned**: `bramble:node` as the name a composition gives the node component
  (`new bramble:node { ... }` in `compositions/bramble-node.wac`, from
  `[package.metadata.component] package` in its manifest) and the composed packages
  (`bramble:node-bramble-node` and the like). They name components for `wac`, not the WIT
  package, and nothing outside this tree resolves them.

## The dry run (2026-12-01)

The export of this tree's commit `bcfdfbb` was laid over a local clone of the public repository
and committed there as one commit on top of its history (`232ebe3`): 262 files written, 3.4 MB,
of which 10 replace the public repository's (its README, `AGENTS.md`, `.gitignore` and design
notes) and the rest are new; its brand assets are untouched. The lockfile went from 317 packages
to 233 and resolves with `--locked`. Two exports of one commit were byte-identical.

From that clone, on Windows: `cargo metadata --locked`, format, lints natively and for
`wasm32-wasip2` on the eight components, `xtask build` (wasmnet's netstack, switch and router,
our seven components, five composed nodes: 15 validated), `cargo test --workspace` (381 passed,
0 failed), `cargo doc` with warnings denied, the wasm runs inside wasmtime (382 passed over the 15
packages, 0 failed), `xtask web`; `git status` clean after all of it.

On Linux, every step of both `ci` jobs as written, in order, with the toolchain installed from
`rust-toolchain.toml` and the tools by `cargo-binstall` 1.29.0 from prebuilt binaries: the same
results (381 and 382 passed), then `npm ci`, the page's build (6 components, 15.0 MB),
Playwright's Chromium (Chrome for Testing 156) installed by `npx playwright-core install
chromium` and named to the test as `CHROMIUM`, and `npm test`: 50 checks passed, among them the
replay's identical journal, with the page served under `/bramble/` by a server that sets no
special header. About 15 minutes from empty caches, on 24 threads.

Not run here: the actions themselves (checkout, the toolchain action and its cache, the
binstall action, `setup-node`, the Pages upload and deploy), `--with-deps` (no root in the
Linux environment used), the runner's own machine, and GitHub Pages serving this page.

## What was not chosen

- **Pushing this tree's history.** The owner chose one commit on top of the public history; this
  tree's history names rungs, agents' branches and the plan.
- **Marking private lines inside files** (comments the export strips). Every file is exported
  whole or not at all, but for the root manifest, whose development-only part is one tail.
- **A second, hand-written public manifest.** It would drift from this one; the export derives it
  and stops when the derivation no longer fits.
- **Publishing `karyon-probe`.** It costs nothing to keep and adds a spike to a stranger's first
  view.
- **Publishing the mock-up** as the design target. It shows behaviour a script acts out.

## What this leaves open

For the owner: the README and the design notes in `public/` (O10), to read and change before
anything is published; whether to keep Pages in the public tree; and the version of `bramble:node`
(later, 2).

## Addendum, 2026-12-29: no browser on GitHub

The owner: "we should probably disable ui tests on GitHub for now". `ci.yml` has no `page` job any more, and `pages.yml`
builds the page and publishes it without opening it in Chromium. Two pushes had each run the page's checks twice, on a machine
slower than those they were written on. They are run by hand instead, all of them, on the export and before a push that changes
the page or a component it runs (`AGENTS.md`). What is given up: a pull request from outside is not told that it breaks the
page, and a push made without the checks publishes what it breaks.
