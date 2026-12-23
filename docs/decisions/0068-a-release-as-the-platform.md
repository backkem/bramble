# 0068. A release as the platform: an app laid over it, built against its kit

Status: built for step 1 of the route to a first agent (`PLAN.md`, the prebuilt ladder),
2026-12-11. Amended the same day: the app directory (`--apps`) went when decision 0070 brought an
image through the store (see the end). Builds on 0057 (a box with its app space, its
images), 0066 (releases, the components manifest) and 0055 (the forward, not built). New words,
in the glossary: **app kit**, **app directory** (gone; it points to the image reference now),
**host visit**.

## Context

The owner (2026-12-11): someone iterating on an app should take `brambled` and its components in
release form, start boxes from that, and compile only their app; the layers are "the core host
node, then a stripped down bramble runtime (host + core system / infra-style app components)",
then the app. Not build caches: measured first on this tree, warm, a change to Pages took 11 to
15 s to build and the system's own build 4 s when nothing changed, and a box's start about 1 s
(most of it compiling the node), but each figure assumes the whole system's source and its first
build (170 s cold, wasmnet's and our components, on a 12-core machine).

What a release gave before this record: an archive (0066) of `brambled` and `components/` under a
manifest whose hash is compiled in; a box reads no component its manifest does not list. So a box
of a release could run only the release's two apps, and an app's image could not be built
without the tree: its composition takes wasmnet's netstack, which the archive does not carry, and
its bindings the tree's `wit/`.

## Decision

**Three layers, as files.**

| Layer | Files | Named | Checked |
|---|---|---|---|
| The host and core, and the runtime | `brambled` and `components/` (node, switch, routers, edge client, meeting image; Pages and the noticeboard ride along) | `brambled-<tag>-<target>.{tar.gz,zip}` | its `.sha256`; `components/SHA256SUMS`, whose hash the binary holds (0066) |
| The app kit | `wit/`, `netstack.wasm`, the apps' recipes (`compositions/bramble-app-*.wac`), the visitor (`node-bramble-client.wasm`), `README.md`, `RELEASE` | `bramble-app-kit-<tag>.tar.gz` | its `.sha256`; its `SHA256SUMS`; `RELEASE` names the release's components manifest, which `brambled --version` prints |
| An app | the person's images, composed from their component and the kit's netstack | `node-<component>.wasm` in an **app directory** | that directory's own `SHA256SUMS`, if it has one |

The runtime is not a file of its own today: what a box needs for apps to run (the node's app
host, the layer 7 router, the routers) is all in the release's components. An app that is a
script (the next step) needs one more piece, its runner, which is laid over as an app's image is.

**An app's image is laid over a release, the core's check untouched, for now from a
directory.** `brambled --apps <dir>` names an app directory. It is a stopgap, and goes when S10
lands: a file on one box's disk is host code's business and makes that box's disk special, while
the way in chosen by the owner (2026-12-11) is the store, where anything dynamic lives: a
Deployment names an image by its hash, the app host takes its bytes from the store (S10). The
directory is here so that the loop below can be shown on a release today. A component is read from it only when the components directory does not
hold that name: a release's own (its manifest's lines) are never shadowed, and the node and the
switch are never read from it at all. A component taken from the app directory is checked against
that directory's `SHA256SUMS` if there is one, as the release's are, and read unchecked if there
is none (as a build tree's are, 0057). `host ready` says `apps-manifest=<64 hex>|none` before
`manifest=`. The image gets a name of the person's (`--image mine:1=bramble-app-mine ...`); a
changed Pages is `pages-dev:1`, its file `node-bramble-app-pages-dev.wasm`, its config keys still
Pages's (they follow the export's name, which the recipe keeps).

**The kit is packed with the release** (`pack.sh kit <tag> <built dir> <components dir> <out>`),
from the same build: the script checks that the release's components are the built directory's
bytes, so the netstack and the WIT are those the node was built with.

**A visitor, until a way in.** Nobody on the machine could reach an app a `brambled` box serves.
`host visit <line>` makes a device of `bramble-client` (the kit's) on the box's LAN and
hands it the line (`get g1 10.0.0.1:80 / host=web body=head`); its answers come back as `host
v<i> response ...`. It is a stopgap, the check's eyes and a person's: host code (about 80 lines) that
goes when 0055's forward is built. It is in a release's binary on purpose: behind the cargo
feature `probe`, as `host probe` is, a box of a release (which never builds that feature) could
not be visited, and the loop could not run on a release at all.

**A locally packed archive is a release in every respect a box can see.** `pack.sh archive
dev-<commit> <target>` builds it from a commit, once per change of the system; the binary checks
it as it checks a published one. What differs is who built it and from what: a published one is
built by the public repository's workflow from a tag and attached to its GitHub release; a local
one from a working tree, which may hold uncommitted changes. On Windows `pack.sh` zips with
Windows' own `tar.exe` when `7z` is not there (the workflow's runners have `7z`).

## Shown

`crates/brambled/release/app-loop.sh <archive> <kit> <tree> <work>` (decision 0068's check): the
archive and the kit unpacked into a directory of their own; Pages copied out of the tree into a
workspace whose WIT is the kit's, built and composed against the kit; three boxes started from the
archive with the app directory laid over; Pages applied as `pages-dev:1` and visited; then `LOOPS` times (2 by default):
Pages changed (its not-found page), built, composed, the boxes started again, the change visited.
It fails if cargo compiles a crate of the system's components or host in the first build, or
anything but `bramble-app-pages` in a change.

Taken at 85e3436 (rebased on the compile cache, decision 0069) on a quiet machine: Windows 11, a
12-core Ryzen 9 5900X, an NVMe disk; the archive packed locally (`dev-85e3436`,
`x86_64-pc-windows-msvc`); two runs of `LOOPS=5`, each in a directory of its own (its boxes'
compile cache made afresh there, shared by the three).

| What | Time |
|---|---|
| The first build of Pages against the kit (cargo, cold: Pages and the 50 or so crates it links, `bramble-access` and `bramble-membership` among them; no component, no `brambled`) | 14.1 s, 13.9 s |
| The archive and kit unpacked to three boxes of one mesh, each seeing two others `up` | 4.2 s, 3.8 s |
| A change to Pages served by the boxes: median of ten | **4.9 s** (4.92 to 5.07) |
| of which: built and composed (cargo compiled `bramble-app-pages` alone, every time) | 1.3 s |
| the three boxes stopped (`host quit`, each leaving) | 1.8 s |
| started again to `host ready` | 0.2 s |
| two replicas of the new image ready | 0.5 s |
| the visitor answered with the change (polling every 0.5 s) | 1.1 s |

What the restarted boxes compiled, every change: nothing before `host ready` (`compiled=0
cached=6` over the three: each box's node and switch from the cache; the visitor is compiled at
the first `host visit`); then the new image once, on the first box to start a replica of it (about
0.2 s), the second box taking it from the cache while it waits on the first's lock (about 0.4 s).
Before the cache (the same loop during another worktree's builds, so a smoke figure): 9.1 to
12.7 s a change, the boxes 2.7 to 4 s to `host ready`. In the Linux guest (the static musl
binary, in a container under WSL, `LOOPS=2`): 5.9 s to three boxes up and 4.3 to 4.5 s a change,
of which 0.7 s built and 0.1 s to `host ready`, the new image compiled in 0.7 to 1 s.

The restart is the price of the directory: a box reads its components when it starts. Step 2's
criterion, a box's `up-ms` unbroken through a change, is for script apps, whose change is a write
to the store; for a component app it waits for S10.

`crates/brambled/tests/release.rs` checks the overlay's rules: the release's file wins over the app
directory's of the same name, an app file changed after its manifest refuses the box, an app
directory that is not there refuses it, and `host visit` answers.

## Not chosen

- **One directory, the person's, holding everything.** `--components <dir>` already reads a
  directory of one's own unchecked; it gives up the release's check for the whole box.
- **An app directory that may replace a release's component.** A changed Pages could then keep
  the name `pages:1`; but a file in a directory of one's own would change what the release's
  manifest vouches for.
- **Images by hash from the store, now** (rung S10): the chosen way in, and the next rung; not
  built in this one, which shows the release as the platform first. Until it lands a component
  app's change needs the boxes started again; a box's `up-ms` unbroken through a change is step
  2's criterion, for script apps, not this one's.
- **The kit inside the archive.** Every person who runs boxes would download what only an app's
  builder needs, and the archive's layout, which the installers know, would change.
- **0055's forward now.** It is the way in a person wants (a browser on the machine), but needs a
  device with real sockets (wasmnet's ask, or a host extension); the visitor is a page of host
  code over a device that exists.

## An app in a workspace of its own

What the same loop needs for an app outside this tree (K7's harness, not built here):

- **Its library crates by git.** Pages links `bramble-access` (and `bramble-membership`), sans-IO
  crates of this tree; outside it they are git dependencies at a fixed revision of the public
  repository, which the export holds. They are compiled once, for `wasm32-wasip2`, as any
  dependency is; nothing of the node or of a component is.
- **Its WIT path.** Pages's bindings read `../../wit`; an app of its own names the kit's `wit/`.
- **Its world.** `node.wit` has a world per app (`app-pages`, `app-noticeboard`); a new app needs
  one there, or a general app world in `node.wit` that a next minor version adds.
- **Its recipe.** A copy of one of the kit's, its names changed; a recipe with the app's package
  as a parameter would save that.
- **The crates.io cache.** The check builds `--offline` from the tree's lockfile; a workspace of
  its own resolves its own.

What S10 (an image by its hash, from the store) would need, as seen from here, not built:

- **Objects larger than the store's bound.** Pages's image is 1.67 MB, the noticeboard's 1.71 MB;
  the store takes objects of at most 1 MiB by default (`bramble_store::Config::max_object`; 16 MiB
  at most). An image is either chunked or the bound is raised for images.
- **Bytes handed to the resolver.** `brambled`'s resolver reads a file per catalog name when the
  box starts and compiles it on first use; by hash, it would be handed bytes when a replica is to
  start, check their SHA-256 against the name, and compile them then. wasmnet's pinned revision
  has `wasmnet:infra`'s `components.supply` by digest for that, which the fabric does not use
  yet.
- **One name for compiled code.** wasmnet's compile cache keys by a component's SHA-256, as an
  image by hash is named: a box that has run an image once compiles it never again.
- **No restart.** A changed image applied by its hash is a new Deployment the app host starts
  replicas of: the boxes stay up, which the directory cannot give (a box reads it when it starts).

## Amended, 2026-12-11: the app directory went (decision 0070)

`--apps` and the app directory are gone, as this record said they would go when an image could
come from the store. Decision 0070 built that: a Deployment names an image `sha256:<hex>`, the
owner puts its bytes into the store (`brambled ctl <dir> image <key file> <file> --apply
<deployment>`), and the node of each box asked to run it reads it back, checks it against its
name and has it supplied to wasmnet. Why the directory went rather than stayed beside it: it was
host code and one box's disk (each box had to be given the file, and read it only when it
started, so a changed app meant every box restarted), and it was a second way in beside the
store, where anything dynamic lives. Nothing it gave is lost: an image the release does not hold
still runs, under its hash instead of a name of the person's; a changed one is a new hash
applied, with no box restarted.

What changed in the layers above: the app kit no longer carries the visitor; a release does
(`node-bramble-client.wasm` in `components/`, listed in `components.txt`), because the owner's
tool puts an image through it. `host ready` no longer says `apps-manifest=`. `release/app-loop.sh`
runs on the store path only; what it shows is in 0070.
