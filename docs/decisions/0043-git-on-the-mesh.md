# 0043. Git on the mesh: stock `git`, packs in the store, a ref record per writer

Status: accepted for the spike of rung S3 ("The self-building ladder", `PLAN.md`). The spike
answers its questions and says what a build would be (`bramble-app-git`, a later rung). Builds on
0011 to 0014 (the store, over HTTP, listing), 0018 (Pages), 0028 (the noticeboard: every write
its own key), 0033 (the later write wins) and 0039 (the terminal).

## Context

A Git repository whose objects are in the store, used with stock `git`: the first thing the
mesh would hold that its owner already works with every day, and the way a later rung (S4)
copies a commit's files into a place in the store. The store keeps whole objects by key (at most
1 MiB by default, 16 MiB at most), has an S3-shaped interface on each box and no
authentication; the shared map under it is last-writer-wins and has no conditional write. A Git
server needs exactly one thing those do not give: a ref, read, changed and written back.

`spikes/git` is the evidence, its own Cargo workspace (not built by the tree's checks):

- `git-spike-core` (`no_std`, sans-IO): pkt-lines, packs (scanned, inflated, deltas resolved,
  a thin pack's bases taken from stored packs), pack indexes v2, **pack pieces** (below), the push
  protocol (`git-receive-pack`, protocol v0, `report-status`, `ofs-delta`, no side band) and
  **ref records**; and `repo`, a repository over a `Store` trait (get, put, list), the one part
  that reads and writes, written as `async` functions.
- `git-spike-server`: HTTP framing (Git sends a push larger than 1 MiB chunked, after a probe of
  a flush alone), routing, a store in memory with the 1 MiB cap, a store over a box's store
  interface, and `component.rs`: a device on a site's LAN that serves Git over HTTP and reaches
  its site's boxes' store interfaces in order (the next when one cannot be reached within 1 s).
- `image/laptop-git.toml`: the terminal's image (decision 0039) with Alpine 3.24's `git` 2.54.1.
- `scenarios/tests/git.rs`: the server and the laptop in the front scenarios' world.

Measured on one Windows 11 workstation: AMD Ryzen 9 5900X (12 cores, 24 threads), 32 GB, rustc
1.98.1, wasmtime 50.0.1 through `wasmnet-host` (wasmnet `5f75b11`, wasmshim `a3a8908`), the
scenario harness unoptimised as `cargo test` builds it, the host's `git` 2.52.0.windows.1 for the
native runs (release build, a store in memory). Two other pairs were building on the machine.

## The answer in five lines

1. The server keeps each push as **pack pieces**: packs of at most one store object, each with its
   index, each under a key named by its checksum; objects one per key would cost the shared map
   an entry per object (3,219 for this tree) and lose Git's deltas (12.8 MiB loose against 2.2 MB).
2. Clone and fetch are Git's **dumb HTTP** over what is stored; the server serves packs and
   indexes as files and makes `info/refs` and `objects/info/packs` from listings when asked.
3. Only push needs Git's formats: pack parsing, zlib, SHA-1, delta resolution, thin packs, the
   index. zlib (`miniz_oxide`) and SHA-1 (`sha1`) carry weight; the rest is by hand, 1,600 lines
   with tests.
4. Each writer writes the head it took under a key only it writes, with the records it
   superseded; two heads that are not ancestors of each other are shown, both, as a **diverged**
   branch until a merge is pushed. A clone, a push and a power loss and a split all ran on wasmnet.
5. Stock `git` runs on the laptop (Alpine's, dynamically linked; no static AArch64 `git` was
   found to pin): small pushes and clones take 1.3 to 2.5 s of the run's time, 6 MB takes minutes.

## 1. The server

### Pack pieces, not objects one per key

A push's pack is read whole, its deltas resolved, and written again as **pack pieces**: packs of at
most `max_object` bytes (the store's cap; the index beside it also within it), each
self-contained so that a dumb client can read any one alone. A delta is kept as it came (its
zlib stream copied, its base given as an offset) only when its base is in the same pack piece; any
other (its base in an earlier pack piece, or a thin pack's base the push did not carry) is written as
its object, whole. Entries are taken by **delta family**, an object and every delta resting on it, so
a family stays in one pack piece when it fits in one. Keys, each written once by one writer:

| key | what |
|---|---|
| `<repo>/objects/pack/pack-<hex>.pack` | a pack piece, named by its SHA-1 checksum (the same bytes from two writers are the same key and the same value) |
| `<repo>/objects/pack/pack-<hex>.idx` | its index, written after the pack, so a listed index has its pack |
| `<repo>/refs/<writer>/<refname>` | the writer's ref record of a branch (section 5) |

The noticeboard's pattern (0028): two sides of a split both add and nothing is merged. A pack
is never rewritten; a pack piece the push brought again (an object already stored) is left out.

Cutting in the client's order kept few deltas: Git writes commits, then trees, then blobs, so a
delta's base is often far behind it. This tree's history, a 2,199,329-byte pack from `git`, was
stored as 5 pack pieces of 4,816,591 bytes in all (2.2 times) with 1,351 of its 1,893 deltas; by
family, as 3 pack pieces of 2,197,782 bytes with every delta kept.

*Not chosen: Git objects one per key* (`objects/xx/yyyy`, which a dumb client also reads). The
server would still parse packs and resolve deltas to get the objects (the same code, and more);
every object would be an entry of the shared map, which every box holds whole (about 150 bytes a
key in the store's projection, 0011): 3,219 keys for this tree against 6, and every key moved by
gossip; a clone would be one request per object (3,219 round trips through the server); and the
objects lose Git's deltas: this tree's working repository holds 3,285 loose objects in 12.8 MiB,
its pack 2.2 MB.

*Not chosen: one pack under one key, of any size.* Over 1 MiB it needs the store's large objects
(chunking, 0011), which do not exist; pack pieces need nothing new and stay readable alone.

### What it must understand, and what carries it

| part | why | how |
|---|---|---|
| pkt-lines, the push request and report | push | by hand, 200 lines |
| pack entries: headers, offsets, ids | find the entries (nothing says where a zlib stream ends but the stream) | by hand |
| zlib inflate | every entry; also deflate for objects written whole | `miniz_oxide` 0.9.1 (pure Rust, `no_std` + `alloc`) |
| SHA-1 | object ids, the pack's and the index's checksums | `sha1` 0.11.0 (RustCrypto, the family of the tree's `sha2`) |
| delta resolution | a delta's object id is the id of what it makes | by hand, 90 lines |
| thin packs | `git push` sends them by default: deltas on objects the server already has | bases read from stored pack pieces through their indexes |
| the index (v2) | a dumb client needs one per pack; the server reads them to find objects | by hand, with a CRC-32 table |
| commits' parents | is the new head a descendant of every head? | the `parent` lines |

`git-spike-core` is 2,100 lines with its tests (the formats 1,600, `repo` 490),
`git-spike-server` 600 and the component's glue 365. The ids are SHA-1 without collision detection; Git uses SHA-1DC, which a
build should use too (`sha1-checked`, or the collision-detecting variant), since a server that
takes pushes from anyone takes their objects.

## 2. Clone and fetch: Git's dumb HTTP

Yes. `git clone http://…/app.git` asks `info/refs?service=git-upload-pack`; an answer that is not
the smart protocol's content type makes it fall back to dumb HTTP: `info/refs`, `HEAD`, a loose
object (404), `objects/info/alternates` (404), `objects/info/packs`, every index, then the packs
that hold what it still lacks. The packs and indexes are store objects served as they are, as
Pages serves files (0018). Two texts are not files, and the server makes them when asked:

- `objects/info/packs` from a listing of `<repo>/objects/pack/` (the `.idx` keys);
- `info/refs` and `HEAD` from the ref records (section 5): a listing of `<repo>/refs/`, a get of
  each, and, when more than one head remains, a walk of commits.

So only push needs a server that understands packs; a Pages-like server would need these two
derived routes (the first a listing, the second a small read of records and, rarely, commits).
`info/refs` could not be a stored file: two writers would both write it, and the later write
alone would be shown.

A clone downloads every index and then whole pack pieces; a repository pushed in many small pushes is
many small pack pieces (one per push), each an index of at least 1,100 bytes. Repacking into fewer
pack pieces (a new pack piece holding several, the old ones deleted after a grace period, since a clone may
have listed them) is the build's to do.

## 3. Sizes

| repository | git's pack | pack pieces (1 MiB) | indexes | push | clone (store requests) |
|---|---|---|---|---|---|
| a small app: `apps/noticeboard`'s sources, 31 commits, 132 objects | 51,409 B | 1 (51,409 B, 59 deltas kept) | 4,768 B | 86 ms | 155 ms (4 gets, 56,221 B; 5 listings) |
| this tree's history: 319 commits, 3,219 objects, 1,893 deltas | 2,199,329 B | 3 (2,197,782 B, every delta kept) | 93,348 B | 154 ms | 497 ms (8 gets, 2,291,174 B; 5 listings) |
| one commit on top of it (a thin pack: 3 objects, one delta on a stored base) | 277 B | 1 (921 B: the delta written whole) | 1,156 B | 82 ms | |
| 3 MiB that does not compress, one commit | 3,147,336 B | 4 (787,230 + 3 × 786,734 B) | 4,708 B | | |

Natively, against the host's `git`, a store in memory (`host_git.rs`, `measure`). With the store
at 16 MiB this tree would be one pack piece. **A single object whose compressed form is over the cap
cannot be stored at all**: the push is refused with `remote unpack failed: too large: an object
larger than one store object (it needs chunking)` (on the laptop: `libcrypto.so.3`, several
megabytes and over 1 MiB compressed). That is decision 0011's "Large objects": a pack piece could then
hold a chunked object, or an object could be its own chunked store object. Until then the cap
is the largest file a repository may hold, compressed.

## 4. The client: stock `git` on the laptop

No static AArch64 `git` was found published to pin (a short search: the static builds found are
x86-64). wasmshim runs
dynamically linked programs, so the laptop's image (`image/laptop-git.toml`) is the terminal's
toybox and curl plus Alpine 3.24's `git` 2.54.1 and its 15 packages (musl, libcurl, OpenSSL,
pcre2, zlib, expat, ...), each pinned by URL and SHA-256: 16 packages of 9.4 MB, installed 20.4
MB; the image 24,827,392 bytes; the composed laptop `node-git-laptop.wasm` 32,202,324 bytes (the
terminal's is 11,650,131); wasmshim's image provider with it built in 27,576,303. `git` needed no
change and nothing of the laptop's config but an `/etc/gitconfig` (who commits; one thread for
packing and the index; no pager). `git clone`, `push`, `fetch`, `pull`, `merge`, `log` and
`ls-remote` all ran, with `git-remote-http` (libcurl) as `git` runs it on Linux.

On the interpreter (80 ns an instruction, decision 0039), in the run's time:

| what | run's time | |
|---|---|---|
| push of a first commit (one file, 211 B pack) | 1.29 s | of which the server 0.24 s |
| clone of two commits | 1.40 s | |
| push of a commit from the clone | 1.47 s | |
| clone after `n0` lost power | 2.55 s | the first store request 1.05 s (1 s to give up on `n0`) |
| `git add` and commit of 7 files, 5.9 MB (shared libraries) | 65.6 s | zlib on the interpreter |
| push of that commit (2,542,798 B pack, 4 pack pieces) | 138.2 s | git's compression about 134 s; the upload, chunked, after a probe |
| clone of it | 41.6 s | the 4 pack pieces arrive within 28 s; index-pack and checkout |
| push of `libcrypto.so.3` | 75.5 s, refused | the object does not fit a pack piece |

The scenario of a clone, a push and a power loss (240 s of the run) took 10.3 s of wall time per
run; the measure (1,010 s of the run) 126.8 s. The laptop's device spent 1.45 × 10¹² fuel in the
measure and peaked at 116 MiB of memory; the server 7.5 × 10⁹ and 33 MiB. So `git` on the
laptop is right for small repositories (a page, a configuration, the S4 copy of one commit's
files) and slow for megabytes: the cost is `git`'s own zlib and hashing on the interpreter, not
the server or the store.

## 5. Refs

The proposal held, with one addition. Each writer (a box's server; in the spike `--writer g0`)
writes the head it took for a branch under `<repo>/refs/<writer>/refs/heads/<branch>`, a key only
it writes, as a **ref record**: the head, and the `(writer, head)` records it read and
**superseded** when it took the push (each an ancestor of the new head: the push was refused
otherwise), carried forward from the records it read.

```text
record = version (u8, 1) · head (20 bytes) · n (u8, 0 to 64)
         · n × ( writer length (u8, 1 to 63) · writer · head (20 bytes) )   sorted, none twice
```

A branch's **heads** are the distinct heads of its records that no record supersedes, less any
that is an ancestor of another (a walk of commits, only when more than one remains). The
superseded pairs are the addition: without them every reader would walk from every head to
every stale record of every writer that ever pushed (a box that took one push a year ago), on
every `info/refs`. With them a reader walks only after a split or a race.

*Owned keys of the shared map* (`0x00`, node id) would be the build's place for records: the
map refuses a write to another node's owned key, where a store key is only kept apart by
convention. A replica has no way to write the map today (only the store interface); the build
needs the box to write a record for its replica, or a store key the store checks against the
writer (section "Asks").

**What each sees** with one head: an ordinary repository. In the **diverged** state (two places
each took a push during a cut, or two boxes took one at the same moment):

- `git ls-remote`, a clone and a fetch see `main` at one of the heads (the first by id, the same
  at every box) and every head beside it as `main@<writer>`: `main@g0`, `main@g1`. A clone checks
  out `main`; `origin/main@g1` is there to merge. Nothing is hidden and nothing was overwritten.
- A push to `main` that does not have every head as an ancestor is refused: by the client itself
  (`! [rejected] main -> main (fetch first)`) when `main` is shown at the other head, and by the
  server (`! [remote rejected] main -> main (diverged: merge main@g1 first)`) when it is shown at
  the pusher's own. The scenario saw the first; `host_git.rs` the second.
- A **merge push** (fetch, `git merge origin/main@g1`, push) has every head as an ancestor: it is
  taken, its record supersedes both, and every reader sees one head again; a clone or pull at
  the other place fast-forwards to the merge.

A push refused for divergence still stored its pack pieces (they are written before the refs are
read): harmless (the objects are content-addressed; the merge push that follows was thin against
them), and garbage to collect if never referenced. Deletes and non-fast-forward pushes (`+`) are
refused: a forced push would need a rule for which writer may supersede which head without
having it as an ancestor.

**Races without a split.** Two boxes taking a push to the same branch within the map's
propagation time both succeed and diverge: the same state as a split, shown the same way. One
box serialises its own pushes.

## 6. A script on codelib instead

The read side (listing packs, reading records, answering `info/refs`, serving files) is small
text and key work that a JavaScript script on a codelib runtime could do as readily as Rust, with
the walk of commits as the one part that needs pack reading. The push side is byte work: inflate
every entry of a pack of megabytes, apply deltas, SHA-1 every object, deflate and write pack pieces.
In a JavaScript engine that itself runs as WebAssembly that is likely ten to a hundred times
slower than this component unless the runtime gives the script zlib and SHA-1 as host functions
(`CompressionStream` and `DecompressionStream`, Web Crypto's SHA-1), and Git's entries need
inflating with the number of bytes consumed known, which `DecompressionStream` does not say. My
judgement: a script for the read side and for policy (who may push, hooks) is reasonable; the
pack work belongs in a component (this one, or `git-spike-core` given to the script as a
library), not in script.

## The scenario: what was reached

`scenarios/tests/git.rs` (ignored: it needs `spikes/git/build.sh`), the front scenarios' world:
four boxes, two at home and two at the cabin; a Git server `g<s>` at `10.0.0.170` on each site's
LAN given its site's two store interfaces; the laptop `t<s>` with `git` at `10.0.0.160`. At RNG
seed 1, each run twice with identical journals, captures and disks (`sites::replay`); 10.3 s and
9.7 s of wall time a run.

1. **Reached: a clone, a commit and a push against a server, objects in the store**
   (`a_clone_a_commit_and_a_push`). An empty repository pushed to, cloned, a commit pushed from
   the clone; `n0`'s store listing shows two packs, two indexes and `app/refs/g0/refs/heads/main`.
2. **Reached: a clone after the box that took the push lost power.** `n0` loses power at 155 s;
   at 170 s a clone through the server (its first store gone, reading through `n1`) has both
   commits (`git log`: `14ab6c8 second`, `54e6fc8 first`).
3. **Reached: two places cut apart pushing to one branch, and the state after the heal**
   (`two_places_cut_apart_push_to_one_branch`). A push at home, a clone at the cabin; the cabin cut
   off from 70 s to 160 s; a push at each place, each taken by its own server (each request
   took 20.0 s at the server: from the time, two of its three puts ran out their 10 s wait for
   `safe`, answered `stored`; the answers were not logged); after the heal both places' `ls-remote` shows `main`, `main@g0` and `main@g1`; a
   push that does not merge is refused; a merge pushed at home is taken; the cabin's
   `ls-remote` shows one `main` and its `pull --ff-only` brings the merge.

Not reached: the server as an app replica on a box (it is a device on the LAN beside the boxes,
given their store interfaces; declaring an image for it would have meant changing the harness);
`git` through the layer 7 router or a LAN name (the laptop dials `10.0.0.170`).

## Findings

1. **Stock `git` needs nothing of the mesh but HTTP and the store's interface.** The dumb
   protocol for reading and one POST for writing; no change to the store, the node or wasmnet.
2. **The cap is the largest file, not the largest repository.** Pack pieces cut any pack; only a
   single object over the cap is refused.
3. **The order of a cut matters more than the cut.** Cutting Git's pack in its own order doubled
   this tree's size; cutting by family cost nothing.
4. **A dead store is slow to find.** With `n0` off, each store request first waited for a
   connection that never came: 15 s a request at first, and a clone did not finish. A 1 s
   connect limit and asking first the store that answered last fixed it. An app replica asks
   its own box's store, so the build meets this only through the layer 7 router.
5. **Divergence needs no new primitive.** Records under keys of their own, each saying what it
   superseded, show every head and lose none; the merge is the person's, with `git`.
6. **Wait for `safe` per object is slow in a cut.** Each of the push's puts waits up to 10 s; in
   the cut a push took 20 s at the server, which the waits account for. The build should write pack pieces without waiting and wait once,
   for the last (or answer the push at `stored` and follow, as the noticeboard does).
7. **`git` on the interpreter is fine for small and slow for large.** Its zlib and SHA-1 run as
   emulated AArch64 at 80 ns an instruction: a 6 MB commit takes a minute to make and two to push.

## Asks

Of wasmnet and wasmshim: none; nothing was changed in either, and nothing failed in them. For the
build, of this tree: a way for an app replica to write a record only it may write (an owned key
of the shared map written by its box, or a store key checked against the writer), and, for files
over the cap, large objects (0011).

## What the build would be: `bramble-app-git`

In order, each a commit with its check:

1. `bramble-app-git` in `apps/git/` (config `app.bramble-app-git.*`), the spike's two crates
   folded into one app crate with a protocol module, `#![no_std]` for the formats; `repo` made a
   sans-IO machine (its store requests as outputs, answers as inputs) instead of `async` over a
   trait. About 3,000 lines with tests; the component about 400 KB stripped (the spike's is
   5.4 MB with line tables; the app's of Pages and the noticeboard are 330 and 380 KB).
2. Its image declared like Pages' and the noticeboard's; replicas reach their own box's store;
   the writer is the box; served through the layer 7 router and a LAN name (`git.local`).
3. Refs as owned records (above); SHA-1 with collision detection; one wait for `safe` per push;
   golden vectors for the ref record and a pack piece; property tests (any pack it writes reads back
   to the same objects; a record decodes to exactly its bytes).
4. Repacking of small pack pieces, and a grace period for deleting them; garbage of refused pushes.
5. The scenario of this spike as a check, with the server as an app; then the page.

Not first: authentication (none, like the store: anyone who reaches a box can push), forced
pushes and deletes, tags (refs other than branches are refused), protocol v2, smart fetch.

## For S4

S4 copies one commit's files from a clone into a place in the store with a shell script over
`git` and `curl` on the laptop. What it can count on from here:

- The laptop image with `git` and `curl` (`image/laptop-git.toml`, `node-git-laptop.wasm` from
  `spikes/git/build.sh`), `git clone http://10.0.0.170/<repo>.git` against the spike's server,
  and `git -C <clone> ls-tree -r --name-only HEAD` and `git show HEAD:<path>` to read a commit's
  files; `curl -T <file> 'http://[fd00:1a::1]:8080/<bucket>/<key>'` to put each.
- No `find`, `xargs`, `sed` or `cp` is linked in this image; toybox has them (`toybox sed`
  runs today, a `[[symlink]]` each makes them plain commands). `git` is slow beyond a few
  megabytes (section 4).
- Each file is one store object: a file over 1 MiB needs the store's cap raised or chunking.

## After review, before the merge

A review of the spike's code found three things, changed here (the measures above were taken
before, and these changes do not touch the paths they time):

- **What a push expands to was not bounded.** `max_total` counted a pack's entries as sent, and a
  delta of a few bytes can make an object of up to `max_inflated` (16 MiB): a pack of kilobytes
  could make the server hold gigabytes. Now everything a push makes the server hold at once
  counts against `max_total` (256 MiB): its entries inflated, the thin pack's bases read for it,
  and every object resolved. A pack of 41 entries, under 4 KB, that would make 2.6 MB is refused
  under a bound of 1 MiB (`many_small_deltas_over_the_bound_are_refused`, and through a whole
  push, `a_pack_of_many_small_deltas_over_the_bound_is_refused_cleanly`: the report says
  `unpack too large: a pack's objects, resolved` and nothing is stored). Found while changing it:
  resolving went over every unresolved entry until none changed, so a chain of deltas each on a
  *later* entry took a pass per link (quadratic in the entries, up to a million); each entry is
  now resolved once, after its base.
- **Encoders cut short what they could not encode.** A ref record kept its first 64 superseded
  pairs and wrote a writer's length with `as u8`; a pkt-line longer than 65,520 bytes was
  truncated. Now each refuses: `Record::encode`, `pkt::push`, and the advertisement and the
  status report built on it, return an error, which the server answers `503` or `500`. A
  pkt-line's length is read in lower-case hex only, the one form written.
- **Only `git` on the host tested the packs, the pack pieces and the repository.** The core now
  has tests of its own (29, no `git` needed): packs and deltas written by hand and read back,
  thin packs, pack pieces read back alone through their indexes, a push taken, a fast-forward and
  a push behind the branch, two writers apart that diverge and a merge that joins them, and golden
  vectors for the ref record and the status report.

The words changed with them: a **pack piece** (the glossary's "piece" is the store's) and a
**delta family**. Still open: the server keeps every repository it is asked for, and each keeps
every pack it read (for a thin pack's bases, or a fetch's ancestry), for its life; a sweep or a
bound on both is the app's (step 1 above).

## Not chosen

- **Smart HTTP for fetch (`git-upload-pack`).** It would compute a pack per fetch; dumb HTTP
  serves what is stored, needs no pack writing on the read path, and costs a clone a few more
  round trips and whole pack pieces.
- **Pushing over the store interface directly (dumb push, over WebDAV).** It needs WebDAV's
  locks, and the client writes `info/refs`, the one shared value, itself.
- **One key for the ref, last writer wins.** The later write would hide the other place's commits.
- **A branch per writer only (`main@g0`, no `main`).** A clone would check out nothing; `main`
  at one head, with every head beside it, keeps `git clone` and `git pull` working.
