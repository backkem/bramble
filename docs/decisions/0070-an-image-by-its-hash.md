# 0070. An image by its hash: an app's component as objects in the store

Status: accepted, 2026-12-11, for step 1b of the route to a first agent (`PLAN.md`) and rung S10
of the self-building ladder ("An image by its hash"), part A (the node, its fabric, the store
interface, the scenario). Written before the code, so that its choices were checked first; what
is built and shown is at the end. Builds on 0012
and 0013 (the store, its 1 MiB object bound, its interface), 0016 and 0017 (the reconciler, the app
host, "What taking an image from the store would need", gap 26), 0026 and 0031 (sites, reserve),
0052 (who may write), 0057 (a box's images), 0068 (the app directory it replaces) and 0069 (the
compile cache). New words, in the glossary: **image reference**, **image manifest**, **runs
images** (a node fact).

Section 2's manifest and parts are a stopgap, by the owner's word of 2026-12-11 ("should fix,
at least logically, preferably no limit"): they go when the store takes an object of any size
(decision 0072, step 1c), and an image is then one object at `_images/<hex>`.

Amended by 0072, part B (2026-12-12): done. An image is one object `_images/<hex>`, which the
store takes only with the bytes whose SHA-256 is `<hex>`; the manifest, its parts, `MAX_IMAGE_SIZE`
and `image-malformed` are gone, and no constant of ours bounds an image (a node refuses in words
one it cannot hold). "Where the owner's key is" no longer holds: `ctl image` and `ctl put` sign
their one request themselves, and the box refuses `host visit owner`. Read the sections below on
the manifest, the parts and the key as history.

## Context

An image today is a name each box's embedder declares (`app.bramble-fabric.image.<name>`, 0017):
a box runs nothing its embedder did not put in its catalog, so an app outside the release needs
a file on a box's disk (0068's `--apps`, a stopgap) and a restart. The owner, 2026-12-11:
"Another potential way in: is being able to just write to the box's store, as a way to put app
artifacts into a node. The store would be where anything dynamic lives." So a release is the
fixed part and everything else is an object, and no box is special: an image put through one box
is every box's.

0017 listed what running an image from the store needs: objects over 1 MiB, a device made from
bytes, compiling once, and trust by the hash. The second and third now exist in the wasmnet
revision this tree pins (`ac5ac23`), unused by our fabric until now:

- `wasmnet:infra/components` (0.1.2): `supply(digest?, bytes) -> digest`, `release(digest)`,
  `list()`. A spec's `component` may then be `sha256:<64 hex>`, made from the caller's own bytes,
  never another controller's.
- The embedder grants it per device (`DeviceOptions::infra_supply(SupplyLimits)`: by default 16
  MiB a component, 8 components, 64 MiB in all) and judges every supplied component before
  anything keeps it (`Network::set_supply_admission`). `wasmnet_core::ImportPolicy::devices()` is
  such a judge: it admits what an ordinary device or composed node imports (WASI's clocks,
  random, CLI and I/O, `wasi:config/store`, `wasmnet:link`) and refuses anything else, naming the
  import.
- A supplied component is compiled once per digest through the host's runtime, which on
  `wasmnet-host` goes through the compile cache when the host has one (0069): the cache names
  compiled code by the SHA-256 of the bytes, which is the digest.
- It is journalled as `infra-supply {digest, size}`, `infra-release {digest}` and
  `component-dropped`; the bytes never are. A component that does not compile or link fails its
  device's creation, the device's message saying why.
- `release` of a digest the caller does not hold is `Ok(false)` and journals nothing; from a
  device without the grant every call is `denied`.
- The page's binding has the same calls; a tab can run a supplied component only if its page
  was built with that component translated (S10b). The page grants its node `infra` and not
  `supply` (`web/src/run.ts`).

`docs/wasmnet-needs.md`, row 4, still listed "a device from bytes" as open; it is corrected with
this record.

## Decisions

### 1. The name: `image: sha256:<64 lowercase hex>`

A Deployment's container `image` is either a catalog name, as before, or an **image reference**:
`sha256:` and the SHA-256 of the component's bytes in 64 lower-case hex digits, the form wasmnet
takes. A name that starts with `sha256:` and is not that is refused at apply, by path. Desired
state's encoding does not change: the Deployment is kept as the JSON text it was written as
(0016), the image is one of its strings, and the template id already covers it. A changed image
is a new template: the reconciler's update (new replicas beside the old, the old stopped once the
new are ready) carries it to every box with no restart of any box. Images by catalog name keep
working, unchanged.

### 2. The bytes: parts of at most 1 MiB and a manifest, under `_images/`

An image's bytes are objects in the store, written and copied as any object is, under keys made
from its reference, in the store interface's reserved first segment `_images` (as `_apps` is
desired state's, 0052):

```text
 _images/<hex>      the image manifest:
                    version (u8, 1) · size (u64, big-endian) · part (u32, big-endian)
 _images/<hex>/<i>  part i, for i = 0 .. ceil(size / part) - 1 (decimal, no leading zeros):
                    bytes [i * part, min((i + 1) * part, size)) of the component
```

The manifest is 13 bytes, canonical (one encoding per value, decoding refuses the rest): version
1, a size of 1 to 16 MiB (wasmnet's largest supplied component), a part size of 1 byte to 1 MiB
(the store's bound) that cuts the image into at most 1,024 parts (added in part B, so that a
manifest cannot ask a box for sixteen million reads of one byte; bounded by the number of parts
rather than a smallest part, because a box's console line carries 16 KiB, which still reaches
16 MiB in 1,024 parts). The owner's tool writes the parts first and the manifest last,
each part at most 1 MiB, so the store's bound, its transfer and its memory are what they are
for every object.
Pages' image (1,671,467 bytes) is two parts and a manifest; the noticeboard's (1,707,125) the
same; the composed node (8,359,749) nine. The manifest's format lives in `bramble-apps`, beside
the image reference, with golden vectors.

**What it costs.** Per image, `ceil(size / 1 MiB) + 1` index entries in the shared map, each on
every member: about 120 bytes each (a key of about 80 bytes, a hash, a size and a type), so 360
bytes for Pages, against the map's 16 KiB value cap per entry and no cap on entries. On the
links, the bytes move as every object's do, in 32 KiB pieces in messages of at most 64 KiB, two
copies by default: putting Pages moves 1.67 MB to the box that takes the upload and 1.67 MB more
to make the second copy, whichever way it is cut. In a tab's memory, a transfer holds at most one
part (1 MiB), as for any object today; a tab holds copies like any member (in reserve: last) and
never puts the parts together, because it runs no image by reference (decision 5). A box that runs
the image holds it whole in its node's memory while it hands it over (1.67 MB), and the host
keeps a copy while a device names it.

**Who may put one and apply one: the owner.** `_images` is no app's bucket (an app's key reaches
the bucket named as its app, and no app's name starts with `_`), so under 0052's rule only the
owner's signature writes there; reads are as for every bucket (the owner, unsigned from the LAN).
Desired state was the owner's already. An image is never written by a box on its own.

**How many copies, and where:** the store's rules, part by part: `copies` (two) boxes per part,
by rendezvous over the part's hash, spread over sites, members in reserve last. The parts of one
image may sit on different boxes; a box that runs it reads each part from wherever it is (the
store reads from any box). Nothing deletes an image that no Deployment names: the owner deletes
its parts and manifest, as any object. *(Not chosen: collecting images no Deployment names: it
needs to know every Deployment of the mesh at once, which a split does not give.)*

### 3. Taken from the store, checked, handed to the fabric

On a box asked to start a replica whose image is a reference, the node's app host:

1. if the fabric holds the image already (this box supplied it and has not released it), starts
   the replica from it;
2. else reads the manifest through the node's own store (as the store interface's requests are
   read: from this box's disk or from any box that has the object), then each part in order,
   putting them together (each part's length checked against the manifest);
3. checks the whole against the reference: SHA-256 over the bytes put together must be the hex
   of the name, whatever the store's index said of each part;
4. hands the bytes to the fabric, which supplies them (`components.supply` with the digest
   stated) and starts the replica with the reference as its spec's `component`. Its settings are
   the Deployment's environment only, taken as written: an image by reference has no settings of
   the box's config, so there are no placeholders (`{port}`) to fill. The facts under
   `app.bramble.` and the app key (0018, 0052) are added as for any replica.

`bramble-fabric` grows by what it hands over (`supply-image`, `release-image`, and the question
of decision 5) in `bramble:node/fabric`; the node fetches nothing itself but through its store,
and the host fetches nothing at all. The host's engine compiles, once per digest, through the
compile cache where the host has one.

### 4. What a box says

Every step is an event on the node's console, and every failure is the replica's failure, so the
reconciler's backoff, its `app-cannot-run` after three failures in a row, and the others standing
in after the stand-in interval apply as to any replica that does not start:

| When | The node says | Then |
|---|---|---|
| reading it | `image-fetch image=sha256:… parts=n` | |
| supplied | `image-supplied image=… size=… after-ms=…` | the replica starts |
| the manifest is not in the store (yet) | `replica-failed … reason=image-absent` | tried again by the backoff: an image put after the Deployment is applied is run once it arrives |
| a part or the manifest named and not readable from any linked box | `replica-failed … reason=image-unavailable` | tried again |
| a manifest that does not decode | `replica-failed … reason=image-malformed` | tried again |
| bytes that do not match the name | `replica-failed … reason=image-mismatch` | tried again: the owner may put the right bytes under the name, and nothing else ever matches it |
| the host refuses or cannot compile or link it | `replica-failed … reason=image-refused why="<the host's words>"` | tried again; `app-cannot-run` names it |

**What an image may import, now.** The host admits a supplied image by an import policy, the
same on every box: what an ordinary device or composed node imports
(`ImportPolicy::devices()`), so an app image gets no `wasmnet:infra`, no host extension (a host's
sockets, a disk) and nothing the box's own devices are granted by name. An image that imports
more is refused at supply, its import named. That is a rule of what links, not yet of what an app
may touch once it runs (its own bucket and no other, its time, the system segment): that is S9's.

### 5. A place that cannot run an image by reference is not asked to

A box whose host does not grant its node `supply` (a tab today, until S10b) cannot run an image
by reference. Today's placement would ask it anyway when it falls to it (a member in reserve is
taken where there is no other, 0031): its start would fail three times in about 3 s (a backoff of
1 s, then 2 s), it would say `app-cannot-run`, and the others would stand in only after the
stand-in interval (30 s) without a ready replica from it. So:

- **The node asks its fabric once, at boot, whether it may supply** (`bramble-fabric` asks wasmnet
  `components.release` of a digest nobody holds: `Ok(false)` from a node granted `supply`, which
  journals nothing, `denied` from one that is not), and **states it in its facts**: a new field,
  tag 5, **runs images** (no bytes), which a box without it does not write. Readers from before
  the tag keep it as bytes (the facts' rule).
- **The reconciler places an app whose image is a reference only on members that state it**: the
  others are left out of that app's ranking, as if they were not members, before reserve and
  sites. Apps by catalog name are placed as before. An app by reference with no member able to
  run it is placed nowhere, and every box says so once
  (`app-cannot-run reason=no-member-runs-images`).
- A tab says, in its facts, nothing: that is the honest statement of a place that cannot.

The fact is a hint for placement, not a promise: a member that states it and cannot run the image
(a lie or a fault) fails as any replica does and the others stand in, so the fact steers placement
and is not trusted for more (0065's frame).

*(Not chosen: a label a tab states, "runs only what it was built with": the page would have to say
it, and a box from before the label would be taken as able. Not chosen: leaving it to fail and be
stood in for: slow, and it asks a place to do what it cannot.)* The probe by `release` stands in
for a question wasmnet does not have; the ask is in `docs/wasmnet-needs.md`.

### 6. When a box lets go

- **The bytes in the store**: by the store's rules (a holder keeps its copy while the index
  names it; the owner's delete and the grace period end it).
- **The bytes the fabric holds**: the app host releases an image when the last replica of this
  box made from it is removed; wasmnet drops them once no device names them
  (`component-dropped`). At boot, as it removes every replica left from before (0017), the app
  host releases every image the fabric still holds for it.
- **The compiled code**: wasmnet's runtime keeps it while it keeps the bytes; a host with a
  compile cache keeps the file by the same SHA-256, so a box that runs the image again (or after a
  restart) compiles nothing. What prunes the cache is 0069's open question, unchanged.

### 7. What a Deployment now states that a box's config gave

A catalog image's settings came from the box's config (`app.bramble-fabric.image.<name>`, with
placeholders the fabric filled). An image by reference has none, so its Deployment's `env` must
state whatever the app needs that a box's config used to give. Pages, as the tree's catalog
declares it (`bramble_box::images`):

| `pages:1` gave | by reference |
|---|---|
| `app.bramble-app-pages.listen=[::]:{port}` | `app.bramble-app-pages.listen=[::]:8080` in `env`, the port the template lists: Pages has no default |
| `app.bramble-app-pages.instance={replica}`, the device's name (`a0-web-2-0`, its segment first) | nothing: Pages names itself by `app.bramble.replica` (`web-2-0`), which is unique on its box only, so two boxes' replicas may answer with the same `X-Instance` |
| `app.bramble-app-pages.bucket` | in `env` already, as before |

Everything the host tells every replica (its facts, its key) is told to one by reference alike.

### 8. Owner-only, and the route's later steps

Putting an image and applying it stay the owner's (0052), and that does not block what the route
does next: a script app changes by a write to its own bucket, which its key reaches, and a
component image is the owner's to put, as a release is the owner's to install.

## Scenario (S10's done-when), on wasmnet's simulator

`scenarios/tests/images.rs` (as planned; what it showed is under "What is built and shown"): boxes
whose fabric config declares Pages by catalog name only, granted `supply` with the import policy
above, one box not granted it (standing for a tab: it holds copies of the parts and is never asked
to run the app), and the owner's device holding the run's owner key.

- Pages' image (`node-bramble-app-pages.wasm`, which no box's config names) is put through box 1
  as two parts and a manifest; a Deployment naming its reference, two replicas, is applied; two
  replicas on two boxes serve, a visitor reads a page through each.
- Box 1 loses power; where its replica ran, a stand-in starts from another box's copy and serves.
- A manifest and parts whose bytes are not those of their name are put and applied: every box
  that is asked says `image-mismatch` and then `app-cannot-run`; nothing serves it.
- An image that imports what an app may not (a component importing a host extension) is put and
  applied: `image-refused`, the import named.
- An app by catalog name in the same run is unchanged, and serves the same page as Pages by
  reference does from its own bucket.
- A mesh whose members all lack `supply`: `app-cannot-run reason=no-member-runs-images`.
- Twice per seed, identical journals.

The cross-level check against `bramble-sim` is unchanged: its app scenarios use catalog names,
and the reconciler's new input is given every member there.

## Not chosen

- **A bound of its own for images in the store** (a prefix whose objects may be up to 16 MiB):
  the store's transfer keeps an object's bytes in memory until it is whole, at most 64 transfers
  at once, so a member holding a copy (a tab among them) would hold up to 16 MiB per image in
  flight instead of 1 MiB, and the store would learn a key prefix. A put and a get would carry
  the whole image in one request.
- **Raising the store's bound for every object**: the same cost on every object of every app.
- **A bucket named `images`** (or keys in `apps`): an app named `images` (or `sha256`) would
  be given its keys by 0052's rule. `_images` is no app's.
- **The host fetching the image** (`brambled`, or the page): host code, and a second way into the
  store beside the node's. The node has the store; the fabric only hands over.
- **Checking the name where the image is put**: the box that takes the upload would have to put
  the parts together. The name is checked where the bytes are run, which is where trust matters
  (0017, item 4), whatever the store returns.
- **Fetching on apply, on every box**: every box would read every image whether it runs it or
  not; a box reads one when it is asked to start a replica of it.
- **One object per image with no manifest** (parts found by listing `_images/<hex>/`): a listing
  is this box's view of the index, so a part not yet indexed here would read as bytes that do not
  match, not as an image that is not there yet.

## What is built and shown

Part A, on the branch of step 1b:

- `crates/bramble-apps`: the image reference and manifest (`image.rs`) with their vectors and
  laws; a Deployment's `sha256:` image refused unless well formed; the reconciler's input
  `RunsImages`, the ranking of an app by reference over the members that run images, and the
  event `Unplaced`, said once.
- `components/bramble-facts`: tag 5, runs images, with its vectors.
- `wit/node.wit` and `components/bramble-fabric`: `may-supply` (the probe by `release`, in one
  function with the ask beside it), `supply-image`, `release-image`, `images`; a replica by
  reference has the digest as its component and its environment as its settings.
- `components/bramble-node`: the app host reads, checks and hands over an image (decision 3),
  says what decision 4 says, releases an image no replica names; at boot the node asks
  `may-supply` when it has an app network, lets go of what the fabric kept, and states the fact;
  the apps consumer gives the reconciler the members that state it; the store interface reaches
  `_images`.
- `components/bramble-client`: `put <id> <addr> <path> bytes=<n>`, the `n` raw bytes after the
  line, at most 2 MiB (the device's cap); a line stating more is refused before anything is read
  and its bytes skipped unkept.
- `crates/bramble-sim`: every simulated node is given as running images.
- `scenarios/tests/images.rs`, three scenarios at seeds 1 and 2, each run twice with identical
  journals. *Pages by reference*: four boxes, three granted `supply` and the import policy of an
  ordinary device, the fourth not (the box ranked first for the app, standing for a tab). The
  owner's device puts Pages (1,671,467 bytes) as two parts and a manifest through the box that
  will run the first replica, and the same site into the buckets `web` and `cat`; `web` is
  applied by reference, `cat` by `pages:1`. Both serve the same index page to a visitor through
  the box that cannot run images. `web` runs on the two supply boxes ranked next: the one that
  holds both parts read and supplied it in the same instant, the other in 62 ms; both replicas
  were ready 210 and 272 ms after they were asked for. The box without `supply` never reads or
  supplies the image, runs a replica of `cat`, and holds copies of all three of the image's
  objects. The box that took the upload loses power at 30 s; the third supply box stands in at
  74.1 s (the stand-in interval), reads the image in 2 ms from its own copies, and is sent the
  visitor's first `GET /` at 74.5 s; no answer was wrong after the first right one. *Images
  that cannot run*: `bramble-disk`'s component, refused at supply (`denied: it imports
  wasi:keyvalue/store.2.0-draft2, which this network does not allow`), its bytes under
  another name (`image-mismatch`), and a name never put (`image-absent`): every box asked fails
  its replica, three times in a row and more, says `app-cannot-run`, and nothing is ready.
  *No member runs images*: two boxes without `supply` start nothing and each says
  `app-cannot-run … reason=no-member-runs-images` once, while `pages:1` runs.
- `components/bramble-node`'s host tests show the same laws against a fake fabric: one read
  per box, release when the app goes, each failure's reason, the placement filter.

Part B, the box and the loop:

- `crates/bramble-apps`: a manifest names at most 1,024 parts (`MAX_PARTS`), a part size that
  makes more refused (`ManifestError::Parts`); one valid encoding per value still holds, the
  vectors unchanged.
- `components/bramble-client`: `image <id> <addr> sha256:<hex> bytes=<n>` (n up to 16 MiB), the
  only place outside the node and `bramble-apps` that knows of parts. It cuts the bytes at 1 MiB
  as they arrive, holds at most one part, hashes as it goes, puts each part `wait=safe` and the
  manifest last, only if the whole matches its name; on a mismatch it deletes the parts it put,
  so the image is absent, never wrong. A `HEAD` of the manifest first: an image already there is
  `present=yes` and nothing is written. One `response` line says the parts put, the store's
  answer (`ack=safe`, or `ack=stored` when the wait ran out first) or why it failed (with the S3
  code), and whether the bytes were the name's.
- `crates/brambled`: the node granted `supply` within wasmnet's default bounds and the import
  policy of an ordinary device; `host stats` counts what it compiled of supplied components.
  `brambled ctl <dir> image <key file> <file> [--name sha256:<hex>] [--apply <deployment>]` is a
  pipe that knows nothing of parts: it reads the key as `ctl enter` does, names the file by its
  SHA-256, and hands the box's visitor the owner key, the `image` line and the bytes (`host
  visit-bytes`); it prints the device's line, fails unless the image is in the store, says a
  wrong file in words, and with `--apply` types `app-apply` with `{image}` replaced. The visitor
  is a release's component now, with an address on the LAN's IPv6 range, where the store
  interface listens. `--apps` went (0068, amended). `tests/image.rs` puts Pages into two boxes
  of one key and applies it, serves it, puts the same file again (nothing written) and is
  refused a wrong file under a stated name.
- `crates/bramble-store`: a put of bytes other boxes already hold safely, through a box that is
  not one of their holders, was answered `stored` when its wait ran out, never `safe` (the box
  let its new copy go before the index entry was written, and then never counted the holders).
  Images of one size share their manifest's bytes, so the loop met it. Fixed, with an example.
- `release/app-loop.sh`, on a release archive and its kit, the store path only: three boxes up;
  Pages built against the kit, put and applied by its hash through the owner's tool; two replicas
  serve; Pages changed, put and applied again (LOOPS times), each change served, every box's
  `up-ms` read after each step and never broken; the box that took the last upload stopped, a
  stand-in reading the image from the copies left and serving; a wrong file under the current
  name refused in words, the app still served. It prints each step's time, the medians over the
  changes, and per box what wasmtime compiled and took from the compile cache.

Measured with `LOOPS=10` on a quiet machine (a 12-core desktop, the release built for
`x86_64-unknown-linux-musl` and run in a Linux guest), 2026-12-11: from the archive to three
boxes up, 6.2 s; Pages put (1,658,644 bytes, two parts and a manifest, `ack=safe`) and applied
in 2.1 s, and served 3.4 s after the put began. The medians of ten changes: built and composed
against the kit 0.71 s, put and applied 1.21 s (one of the ten 0.36 s), and from the edit to the
changed page served through a box's visitor 2.95 s. Each change was compiled once: on one of the
two replica boxes, the other taking it from the compile cache the boxes share on that machine.
The box that took the last upload stopped, a stand-in was ready 30.3 s later, its image read
from its own copies in 0 ms.

**Where the owner's key is, and for how long.** `ctl enter`'s key never reaches the box (0064);
`ctl image`'s does, and only these places hold it:

- the tool's memory, from reading the key file until its first line is sent (its copies there
  overwritten after, best effort);
- the loopback connection to the box's ctl port, as one line, `host visit owner <hex>`;
- the visitor device's memory, in the box's process, until `host visit unsigned`, which the tool
  sends after the image's bytes. If the connection ends first (a tool killed in the middle), the
  box makes up the bytes it still owed with zeros, so that the image is refused as not its name
  and its parts removed, and sends `unsigned` itself: the visitor holds no key past the
  connection that gave it.

It is written nowhere. The host neither prints a console's input nor journals a device's stdin
(only its stdout and stderr), and the visitor answers `owner` with nothing. `tests/image.rs`
holds this: after a put with `--apply`, a put of a file already there, two refused puts and a
tool cut off mid-image, no line either box, any tool or a second console attached through the
puts printed, and no file of either box's directory, the run's ctl files or what the compile
cache gained in the run, holds eight consecutive characters of the key in any form (the key
file's text, its hex in either case, its bytes); a put through the visitor after the cut-off is
anonymous, refused `403`.

This is a stopgap. With step 1c an image is one object, so the tool can sign that one `PUT`
itself and the key need not reach the box at all; the box would be handed a request already
signed. In the way of that, besides 1c itself: the visitor builds and signs its requests, so it
would need a form that sends a request the tool built (the signing is `bramble-access`'s, sans-IO,
which the native tool can link as it links `bramble-owner` now), and the store interface must
take a 16 MiB body in one `PUT`. With 0055's forward the tool would speak to the store's interface
as any client does, with no visitor.

`ctl put` (decision 0073: one file at one key, `wait=safe`) is the same stopgap through the same
visitor, and moves with `image` when step 1c lets the tool sign itself; `tests/put.rs` holds the
same proof for it. One difference: a put cut off is not refused as an image is, for no name
states its bytes; the object stored holds zeros for what the tool still owed, and only a reader
that checks it by its hash (0047's deploy) knows it for what it is.

## Open

- The page (S10b): a tab that runs a supplied component, and the placement rule above then lets
  it be asked.
- A new version of the runtime itself as an image (S10's first use in the plan): the node and
  the switch are the embedder's, not an app's; not this record.
- An image no Deployment names is kept until the owner deletes it.
