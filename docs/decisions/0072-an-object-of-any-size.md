# 0072. An object of any size: chunks the store cuts, one entry and a list by hash

Status: accepted, 2026-12-11 (section 11 added on acceptance), for step 1c of the route to a
first agent (`PLAN.md`). Written before the code, so that its choices are checked first. Builds
on 0011 and 0012 (the store, on the node), 0013 (its interface), 0020 (disks), 0026 and 0031 (sites, reserve), 0052 (who may
write), 0063 (covering) and 0070 (images by hash, whose parts this replaces). New words, in the
glossary with the code: **chunk**, **chunk list**, **root**.

## Context

The owner (2026-12-11), on step 1b's images cut into parts because the store takes whole objects
of at most 1 MiB: "should fix, at least logically, preferably no limit."

What bounds an object today, and where:

| where | what | bound |
|---|---|---|
| `bramble-store`, `Config::max_object` | an object; a decoded index entry naming a larger one is taken as no entry | 1 MiB by default, 16 MiB at most (`MAX_OBJECT`) |
| the index entry (version 2) | the size field | `u32` |
| the store's transfers | `Transfer.buf` holds the whole object; 64 transfers, 4 MiB of them in flight (one always allowed) | the object |
| a get | `Reply::Found` carries the whole object; 64 gets waiting | 64 objects |
| a put | `Input::Put` carries the whole object; `Output::Keep` hands it to the disk whole | the object |
| the store interface (`clients.rs`, `s3.rs`) | a `PUT`'s body is read whole before it is handed over; `400 EntityTooLarge` before reading past the store's cap; 4 requests holding object bytes, "so at most 6 MiB" | 1 MiB |
| the disk contract (`bramble:node/objects`) | `keep` writes a file whole; `read` is ranged | 16 MiB a call |
| `bramble-client` | `put … bytes=<n>` holds the body | 2 MiB |

0012 measured what that costs: a box that fetched a 1 MiB object ended at 3.9 MB of linear memory
against 1.8 MB for one that did not, about two copies of the object in flight; "with objects of
up to 16 MiB that is the first thing to watch". Memory grows with the object. That is what
changes: **the bound stops being what an object may be and becomes what a holder moves and keeps
in memory at once.**

## Decisions

### 1. An object is cut into chunks of 1 MiB, named by their own SHA-256

The store cuts an object's bytes into **chunks** of exactly `CHUNK` = 1 MiB (1,048,576 bytes),
the last one shorter. A chunk is named by the SHA-256 of its bytes and kept on the object disk as
a file under that name, as every object is today: the disk contract, `bramble-disk`'s format and
the store channel's `fetch` and `data` messages do not change. Fixed-size cutting, not
content-defined: the cut is a function of the size alone, so every box and every tool makes the
same chunks from the same bytes, and the encoding stays canonical.

An object of at most 1 MiB is one chunk, which **is** the object, exactly as today: same file,
same index entry (version 2), same messages, same outputs. Nothing about the objects that exist
now changes, which is also why `bramble-sim`'s pinned hash should not move (section 10).

Why 1 MiB: it is today's default object bound, so every object a box holds today is a valid
single chunk; it keeps a transfer's buffer and a put's buffer at 1 MiB (section 4); and it makes
the list small (32 bytes per MiB, 0.003 % of the data). Not chosen: 256 KiB (lists four times
larger, and every object of 256 KiB to 1 MiB, which exist today, would become a chunked one: a
format change for objects that have none now); 4 MiB (four times the memory a transfer holds, and
an object of 1 to 4 MiB would be one chunk larger than today's bound).

### 2. The index holds one entry: the object's SHA-256, its size, and the root of its chunk list

For an object of more than one chunk, the store writes a **chunk list**: the chunks' hashes, 32
bytes each, in order. A list of more than 1 MiB (an object over 32 GiB: 32,768 chunks) is itself
cut into chunks, and so on: a tree whose leaves are the data chunks and whose every inner node is
a list of at most 32,768 hashes. Its top hash is the object's **root**. For a size of `u64`, the
tree has at most three list levels above the data: 2^64 bytes are 2^44 chunks, whose hashes are
2^49 bytes of list (2^29 list chunks), whose hashes are 2^34 bytes (2^14 chunks), whose hashes
are 2^19 bytes, one chunk; the root is its hash. Lists are kept on the disk as files by their
hashes, as chunks are.

The index entry for such an object is **version 3**:

```text
 version u8 = 3 · hash [32] · size u64 (> 1 MiB) · root [32] · type length u8 (1..=255) · type
 · field count u8 · fields: tag u8 (strictly ascending), length u16, bytes
```

- `hash` is the SHA-256 of the **whole** object, as today: what an S3 `ETag` and
  `x-amz-checksum-sha256` carry (0013), what an image's name `sha256:<hex>` is (0070), what any
  tool can check with `sha256sum`, without trusting the store.
- `root` is how the store finds the chunks.
- An object of at most 1 MiB is written as version 2, unchanged (`size` a `u32` of at most 1 MiB,
  no root: the hash is the one file). A version 3 entry with a size of 1 MiB or less is refused,
  as a version 2 entry with a larger size is: one valid encoding per value.

What every member pays (the shared map is on every member, tabs included): a version 2 entry is
39 bytes and the content type; version 3 is 75 bytes and the content type, **whatever the size**.
A 64 MiB object costs every member 36 bytes more than a 1 MiB one. Not chosen:

- *The list inside the entry*: 32 bytes per MiB on every member (2 KiB for 64 MiB, 32 KiB for
  1 GiB), past the map's value bound of 16 KiB at 512 MiB: an object size bound by another name.
- *An entry per chunk*: 64 entries for a 64 MiB object on every member, each about 110 bytes with
  its key, and the map's 1,048,576 keys would bound all the mesh's data at about 1 TiB.
- *The object's hash defined as the tree's root* (as BLAKE3 or a Merkle root): one hash fewer in
  the entry, but `sha256:<hex>` would no longer be what `sha256sum` says, and 0070's names, 0013's
  `ETag` and a person's check would all change.

### 3. Placement, copies and safety are per object

An object's chunks and lists go where the object goes: the holders ranked by the object's `hash`,
as today. A box holds an object when it holds every chunk and list of it, durably, and only then
says so (`status`), confirms it, or offers it; `Event::Replicated` and `Event::Dropped` name the
object. A box holding part of an object (a transfer cut off) says it does not hold it.

Per object rather than per chunk because only a holder needs to know the chunks: a member that
is not a holder of an object never reads its list, never fetches a chunk of it, and keeps no
state for it beyond today's. With chunks placed by their own hashes, every member would have to
read every list to know which chunks are its own (a tab too), and keep state per chunk of the
whole mesh. What per object costs: a holder needs room for the whole object (an object can be no
larger than a holder's free disk), and an object's bytes come from its `copies` holders only, not
from the whole mesh in parallel.

**Two objects with the same bytes** have the same hash, the same chunks and one copy on a box, as
today. **Two objects that share some chunks** share their files on a box that holds both: a
chunk is a file under its own hash, and it is kept while any object this box holds names it,
through its list. **A delete** writes the index's tombstone, as today; the object is then named
by no key and dropped after the grace period, and with it each of its chunks and lists that no
other object this box holds names. What a box knows of chunks is what the lists of the objects it
holds or fetches say: it reads them from its own disk (at boot too).

**Safe** keeps its meaning: `Reply::Stored` once every chunk and list is durable on this box and
the index names the object; `Event::Safe` once `copies` holders, this box counted, have confirmed
the whole object. The index entry is written last, after the last chunk and the root are durable
on the box that took the put. The putter is told as today: the interface answers a `PUT` after its
last byte is stored, and with `x-bramble-wait: safe` (0013) when it is safe or the wait is over.

### 4. What a holder keeps in memory: a stated bound, whatever the object's size

| what | bound on one box | today |
|---|---|---|
| a transfer (a holder fetching a copy, or a get fetching) | the chunk it is fetching (≤ 1 MiB) and a window of the list's hashes it reads from its disk (64 hashes, 2 KiB) | the whole object |
| transfers at once | 64, of at most 4 MiB of chunk buffers in all, one always allowed | the same, of whole objects |
| serving a peer's fetches | 2 per link, an answer of at most 64 KiB each | the same |
| a put | the chunk being filled (≤ 1 MiB), and each list level's open chunk (32 bytes per MiB put so far, at most 1 MiB per level, at most three levels past 32 GiB) | the whole object |
| puts at once | 4; more wait, unread | no bound of their own (the interface's 4) |
| a get | one chunk being handed out (≤ 1 MiB); the next is fetched or read when the consumer asks for it | the whole object |
| gets handing out bytes at once | 4; up to 64 more wait, holding no bytes | 64 whole objects |
| the interface | 4 requests holding object bytes, each one read buffer of 64 KiB on top of the store's above | 4 whole bodies, "at most 6 MiB" |

So the store machine holds at most **4 MiB of transfers + 4 × 2 MiB of puts (to 32 GiB; 4 × 4 MiB
past it) + 4 MiB of gets ≈ 16 MiB** of object bytes, and the interface 256 KiB more, whatever
size its objects are. 0012's single 1 MiB object took the node to 3.9 MB; a 64 MiB object should
take it to the same order, not to 128 MB. **A tab** runs the same node and has the same bound;
its disk is section 11's.

Measured in part A two ways: the machine counts the object bytes it holds (a documented
`Store::buffered`, for a host's stats) and a law holds it under the bound in every step; and on
wasmnet, the 64 MiB scenario gives the node devices a memory limit (wasmnet's per-device limit)
of their linear memory with no large object plus the bound, so a node that went over would trap,
and reports each node's linear memory at the end (0012's `memory`), beside 0012's 3.9 MB.

### 5. A put that stops half way, and a read of what is not all there

**A put cut off** (the client goes, the box is unplugged): the chunks it kept are durable files
that no index entry names, so they are dropped after the grace period like any bytes no entry
names, by the box that kept them (it learns them at boot from its disk, as today). Nothing reached
another box: chunks are offered only for an object the index names. No other box knows the put
began. A put whose body does not match its declared `x-amz-content-sha256` (which every write
the store takes carries: 0052) is refused at its end, `400 XAmzContentSHA256Mismatch`, and its
chunks go the same way.

**A read while chunks are still arriving**: the index names the new object only once its last
chunk is durable on the box that took the put, so a get before that is answered from the version
before (or `NotFound`), never from a part. On a holder still fetching a copy, a get takes the
chunks from another box that has them (the transfer's sources, as today).

**A read of an object some of whose chunks no linked box holds** (its holders gone, a copy cut
off): a get is answered `Unavailable` before any byte if the first chunk cannot be had, as today.
Past the first chunk, a chunk no source can give ends the get with an error after bytes have gone
out. Over HTTP the answer's `Content-Length` is the object's size, sent first, and the connection
is closed short of it: a client sees a body that ended early (`curl`: "transfer closed with N bytes
remaining"), which HTTP/1.1 defines as incomplete, never a shorter object. And every chunk is
checked against its list, the list against the root, and the whole against `hash` as it streams:
the last chunk is held back until the whole matches, so a reader never gets the last byte of
bytes that are not the object's.

### 6. The interface: streamed both ways

- `PUT` with a body of any length, **`Content-Length` still required** (`411
  MissingContentLength` without it, as today; a transfer coding stays refused). Required because
  S3's simple upload requires it, because the box can then refuse at once what will not fit its
  disk (and B1's quota later), and because a body that ends early is then known to be short.
  Read 64 KiB at a time and handed to the store as it comes; the store cuts it.
- `GET` streamed, `Content-Length` the size, as in section 5. `HEAD` and listings give the size
  as a `u64` from the index, reading nothing (as `Stat` does now).
- `Range` on `GET` would come cheaply (chunk `offset / 1 MiB`, each chunk checked against its
  list, only the whole-object check lost): not in this rung, named in "Open".
- The body's time bound (`BODY_TIME`, 30 s from the end of the head) becomes a bound on silence:
  30 s with no byte of the body ends it. A total bound would be a size bound by another name.
- `400 EntityTooLarge` goes for objects (it stays for a Deployment, at most 16 KiB). A disk
  that is full during a put refuses it (`507 InsufficientStorage`, the store's own code: S3 has
  none for it), and what it kept of the put is dropped after the grace period. Today a keep that
  fails stops the node (0012): with objects of any size a full disk is ordinary, so it no longer
  does. A copy that does not fit on a holder is refused for room, and the next member in the
  ranking takes it (section 11).

### 7. What limit is left, and why

- **The size field** is a `u64`: 16 EiB. Not a limit anyone meets; it is what makes the
  encoding fixed-width.
- **The tree's depth**, at most three list levels, follows from the `u64`; nothing to configure.
- **What a box can hold**: its free disk. An object larger than the free disk of the box that
  takes the put cannot be stored, and the put says so (`507`); one that fits there but on fewer
  than `copies` members is stored and said to be short, with the reason (section 11). A quota per bucket is B1's, not this
  record's, and this record adds nothing a quota would have to undo.
- **Bounds that are not sizes**: requests, transfers, puts and gets at once (section 4), and 30 s
  of silence in a body. They bound memory and time, not what an object may be.
- **`Config::max_object` and `MAX_OBJECT` go.** Today a box decoding an entry larger than its
  own `max_object` takes it as no entry, so two boxes configured differently would disagree on
  what exists; with no object bound there is nothing to configure. The disk contract keeps its
  16 MiB per call: a call carries a chunk or a list, at most 1 MiB.

### 8. What changes on the wire and on disk, and old members beside new

- **The index**: version 3 for objects over 1 MiB, version 2 unchanged for the rest (section 2).
  Golden vectors for version 3 beside version 2's, and a chunk list's (three chunks; a list over
  1 MiB is covered by a law, not a vector).
- **The store channel**: message version 1 stays. `fetch` and `data` name a file (a chunk, a
  list, or a whole small object) and an offset within it (`u32`, within 1 MiB); `offer` and
  `status` name an object, held whole. One kind is added, `refusals` (section 11); a member that
  does not know it fails to decode it and ignores it, as it ignores any message it cannot read.
- **The disk**: no change. Files under their hashes, each at most 1 MiB now. A disk written by
  today's `bramble-disk` holds whole objects of at most 1 MiB, which are single chunks: it is read
  as it is.
- **An old member beside new ones** (nothing published depends on it): a version 3 entry does not
  decode there, so an old member takes it as no entry. It answers `NotFound` for a large object,
  never fetches or holds one, and ignores offers of it (as early offers it cannot place, bounded
  as today). Where placement chooses an old member for a large object, that copy is never made;
  the box that took the put keeps its own until `copies` holders confirm, so the object has its
  copies elsewhere or stays where it was put. Small objects behave as today on both.

### 9. The store's inputs and outputs

A put of more than one chunk, and a get of one, become streams in the sans-IO machine:
`Input::PutStart` (request, key, size, content type, the declared hash), `Input::PutBytes`
(request, up to 64 KiB), `Input::PutAbort`; a get answered with its head (hash, size, content
type) and then `Output::Part`s, one chunk at a time, each after `Input::GetMore`, ending in
`Reply::End` or `Reply::Cut` (an error after bytes). `Input::Put` and `Reply::Found` stay for
objects of one chunk, so the simulator's scripts and every consumer that puts small objects are
unchanged. A failed keep is an input (`Input::KeepFailed`) instead of a stop, and the machine says
`Event::Refused` and `Event::Short` (section 11). The node's glue
(`objects.rs`, `clients.rs`, `s3.rs`) carries the streams; `bramble-client`'s `put … bytes=<n>`
streams its body and its 2 MiB cap goes, and its `get` streams with a body form that hashes or
counts the bytes rather than holding them.

### 10. What the simulator models

`bramble-sim` drives the same machine with its own host and checks its invariants from the bytes
on every disk (I14 to I18). Its scripts put objects of at most 1 MiB, which stay single chunks
with version 2 entries and the same outputs in the same order, so **the pinned run's hash should
not change**; if it does, part A says which output moved and why that is right. It gains: the
checker's reading of version 3 entries and chunk trees (an object is on a disk when its tree is
whole there), and scenarios with objects of 3 to 5 chunks (a put cut off, a holder lost half way
through a copy, a get from a box that holds none of it, two objects sharing a chunk and one
deleted). The sizes stay small so that 10,000 seeds stay under two minutes; 64 MiB is wasmnet's
scenario, not the simulator's.

### 11. A holder that cannot hold

**A tab's disk.** The page runs a box's node in the tab. Its object disk is
`wasmnet-disk-page`'s, kept in the memory of the page's wasm32 instance and not persisted: 256 MiB
for objects and 64 MiB for state per box, and 1 GiB over every disk of the page
(`web/src/world.ts`). A tab's boxes state no label today (nothing in `web/` sets one), so
placement ranks them as it ranks any member. Made a holder of a 64 MiB object, a tab fetches it a
chunk at a time within section 4's bound and then holds 64 MiB of page memory until it lets the
copy go. Made a holder of a 4 GiB object, its disk says `full` at its quota (after about 256 chunks,
or sooner if the page's other disks have taken the 1 GiB), and the tab refuses the object for room
like any box (below). What bounds a tab's memory is its disk's quota plus section 4's bound. No
rule is a tab's own.

**A refusal for room.** A holder whose keep of a chunk or list fails (`full`, or any other fault
its disk reports) stops fetching that object. It drops what it kept of it that no other object it
holds names, and **refuses** the object:

- It journals the refusal: `refused hash=<hex> why=<the disk's words>` (`Event::Refused`), once
  each time it tries the object. This is the node's journal line for a keep that failed, and the
  first place a disk's fault is an answer and not a stop: the node runs on, and it never confirms
  a copy it did not keep, so `safe` stays true.
- It tells every member it is linked to, by the store channel's new kind `refusals`: items of a
  hash and a flag (refused, or withdrawn), the shape of `status`. It sends its whole list again
  to a member when a link to it comes up.
- **Every member that hears it takes the refuser, for that object only, as a holder that is
  down**: placement's walk passes over it, as covering passes over a missing member (0063). The
  next member in the ranking is then a holder in every view that heard. It fetches the copy, and
  it is offered the object and counted toward `safe`. Nothing else of placement changes: the
  same members in the same order, the same sites and reserve. A refusal takes one member out of
  one object's walk.
- **`safe` waits on holders that took the object**, because it counts the confirmations of the
  walk's holders and a refuser is not one.
- A refuser keeps each refusal while it is up, with the bytes it was short by (the object's
  size less what it had kept when the disk said no). It sums the bytes it frees (a copy dropped,
  an object let go). When a refusal could now fit, it withdraws it, says so, is a holder again,
  and fetches. At boot it refuses nothing, so a restarted box tries each object once more. There
  is no timer.
- A member forgets what a peer refused when the link to it goes down; the next link brings it
  again. Refusals are held only for objects the index names, as a link's `holds` and `lacks` are,
  and are bounded the same way.

**When nobody has room.** In the view of the box that took the put, the walk with its refusers
passed over can have fewer than `copies` members, every one of them holding the object (this box
counted). That box then says `Event::Short { key, hash }` once per object (journalled `short
key=… hash=… why=room`). A put waiting for `safe` is answered at once: `stored`, not safe, with
the reason (`x-bramble-short: room`). The box keeps its own copy: fewer than `copies` holders have
confirmed it, so nothing lets it go. If room is freed later, the refusal is withdrawn and the
object reaches its copies; `Event::Safe` is said then, and the put's answer, already sent, is not
changed. A put that does not fit on the box that takes it is answered `507` (section 6).

**A box in reserve, and the low power label (0031).** A low power box is always in reserve.
Reserve already decides when such a box holds anything: last at its site, when the boxes of its
site that are not in reserve cannot hold the copy. A refusal makes them unable for that object,
so the next member may be a box in reserve, which is the case 0031 already allows ("a box in
reserve fills what the others cannot"). A large object is no different from a small one here:
`copies` is the owner's stated wish, and a copy on a phone beats one copy fewer. No new policy.
What a large copy costs a battery is 0031's open question of a low power box's work.

**What this does not need.** No new fact, and no change to placement's inputs in `bramble-apps`
or `bramble-facts`: members, reserve, sites and health are as they were. A refusal is
`bramble-store`'s own state for one object, carried on its own channel; the reconciler's
placement of replicas is untouched. Cost: one `refusals` message to each linked member when a
box refuses or withdraws, and on each member 32 bytes per object a peer refuses. An old member
ignores the new kind and keeps counting the refuser as a holder: it keeps its own copies longer,
never fewer.

**In the simulator**, a scenario gives one box's object disk a quota smaller than an object
(`a-small-disk`), and one gives every box but the putter such a quota (`no-room`). The checker
gains a law: once nothing changes, an object a member refused is held by `copies` members that
did not refuse it whenever there are that many.

## What the rung shows (part A)

On wasmnet, twice per seed, identical journals: an object of 64 MiB put through one box and read
through another, byte for byte (its SHA-256 and its length; the reader's device hashes as it
reads), with each node under the memory limit of section 4 and its linear memory reported; a box
unplugged half way through a put (the put fails; its chunks are dropped after the grace period;
nothing else changed) and half way through a read (the read ends short, the client sees an
incomplete body); a large object one of whose holders is gone, read whole from the other; a
member with a small disk among a large object's holders, which refuses it for room while the
object still reaches `copies` holders and `safe`; a mesh where no member but the one that took
the put has room, the put answered `stored` with the reason; the existing store scenarios
unchanged, or their changes explained. A measure, not a check: what a
64 MiB put costs on the fabric (time to stored and to safe, bytes on the wire per byte stored,
fuel per byte), beside 0012's table.

## Then (part B)

An image is one object at `_images/<hex>`: 0070's manifest and parts go (`bramble-apps`'
`ImageManifest`, the node's part fetch, the client's cutting), 0070 amended. `MAX_IMAGE_SIZE`
goes from `bramble-apps`: what bounds an image is what the fabric will take, wasmnet's
`SupplyLimits` (16 MiB a component, 8 at once, 64 MiB in all by default), which the embedder sets
(`brambled` gives the default); the node reads no more than that before it supplies, and says an
image larger as `image-refused … too large` before reading it. The owner's tool signs the one
`PUT` itself (its `x-amz-content-sha256` is the image's name) and hands the box's visitor a
request to send as it is: the key never reaches the box (0064 restored), `ctl`'s taking back and
the `owner` line through the visitor go, and `tests/image.rs` shows the key never crossed the ctl
connection. `ctl image`'s arguments and what it prints do not change.

## Addendum: part A as built (2026-12-11)

What the build settled that the sections above leave open, or changed:

- **Keeps are answered both ways.** The host answers every `Output::Keep` with `Input::Kept` once it
  is durable, or `Input::KeepFailed` (section 9 named only the second). What depends on a keep (an
  index write, a status saying held, a copy counted for `safe`, a refusal's bytes) waits for
  `Kept`, so a host may keep in the background. The store's `run.txt` vector moved with it (the
  answers add calls); `bramble-sim`'s pinned run kept its hash, as section 10 expected.
- **A put cut off** (`Input::PutAbort`, which the node sends when the client goes or its body is
  silent for 30 s): the box that took it drops the chunks it kept at once; after a restart, which
  forgets the put, they go after the grace period as section 5 says.
- **Further inputs and outputs**: `Input::GetAbort` (the client of a get in parts went), the
  get's head as `Reply::Head` before its parts, `Store::refuses` (whether a member refuses an
  object, for a host's or a checker's view) and `Store::buffered` (the object bytes the machine
  holds, section 4).
- **The interface.** A `PUT` of more than a chunk is refused before its body if it names no
  SHA-256 (`400 InvalidRequest`); a signed write always names one, so in practice this is the
  owner's or an app's signature at work. `x-amz-checksum-sha256`, if sent too, must agree.
  `bramble-client` (the scenarios' client device) sends made bytes past 2 MiB as it makes them,
  after hashing them a MiB at a time with a pause of 1 ms after each (no one instant may take a
  64 MiB hash: wasmnet bounds the fuel of one), and `put … bytes=<n>` past 2 MiB names its hash on
  the line (`sha256=`). A `GET` it reads is hashed as it comes; one whose body ends short after
  its head is `failed=cut`. `bramble-access` gained `sign_hash_as_owner` and `sign_hash_with_key`,
  which sign with the body's hash given, so a body too large to hold can be signed; a law says they
  sign as the body does. Part B's owner tool signs its one `PUT` with them.
- **What a visitor sees of a read cut off.** When the box a client reads through loses power or
  its cable half way, it sends nothing more: no close, no reset (it comes back with no memory of
  the connection; in the scenarios nothing reaches the client after it is back). The client
  sees its own timeout (30 s for the scenarios' device), having read part of the body, not a
  short body. The short body of section 5 is what a client sees when the box it reads through
  stays up and the object's source goes: that box closes the connection short of its
  `Content-Length`.
- **No limit of one call on `object-make`.** The owner's `object-make` hashed its whole object in
  one call, which past about 25 MiB took more fuel than wasmnet gives a device in one instant. It
  now hashes and then puts a MiB at a time, one MiB each millisecond, as the client device does;
  `--test large` makes one of 32 MiB.
- **The scenarios' changes, explained.** `--test http`'s limits: the put of a chunk and a byte, refused
  `EntityTooLarge` before, is now stored; its slow bodies pause 31 s after their first thousand bytes
  instead of trickling a thousand bytes a second, since the bound is now on silence. The scripts of
  `--test objects` and `--test node` are unchanged and pass unchanged. A box's object disk takes the
  size `Scenario::object_disks` gives it on wasmnet as in `bramble-sim`, and a run may bound every
  box's linear memory (`Extras::memory`). The new `--test large` is section "What the rung shows".

## Addendum: what part B needs that "Then" leaves open (2026-12-12)

Written before part B's code, as the record was, for the owner to check first. "Then (part B)"
stands; these are the choices it does not make. Accepted 2026-12-12, with item 2 moved from the
interface to the node's one put path, and items 7 and 8. Items 4 and 5 then followed the owner's
answer on the two 16 MiB bounds they first kept: "No limit. Please do at least 5TB if you need an
actual number."

1. **The request the tool hands the visitor.** The tool signs `PUT /_images/<hex>` with
   `bramble-access`'s `sign_hash_as_owner`: the host is the store interface's address as the ctl
   file names it (`[fd00:1a::<N>]:8080`, which the visitor sends as `Host`), the body's hash the
   image's name, the date the tool's clock. It hands the visitor one line and the bytes:
   `image <id> <ip:port> sha256:<hex> bytes=<n> date=<x-amz-date> auth=<Authorization, in byte
   text>`. With `date=` and `auth=` the visitor signs nothing: it sends `Host`, `Content-Length`,
   `x-bramble-wait: safe`, `x-amz-date` and `Authorization` as given and `x-amz-content-sha256`
   as the name, then the bytes as they come, hashing them. It first asks `HEAD /_images/<hex>`, as
   0070's device asked of its manifest: an image already there is not sent again (`present=yes
   put=0`), its bytes still read and checked. Its one answer line keeps `method=IMAGE`, `status`,
   `ack`, `failed`, `code`, `hash`, `verified` and `present`; `put` is 0 or 1; `parts` and
   `removed` go with the parts. So `ctl image` prints what it printed, and `app-loop.sh`'s
   `method=IMAGE .* status=200 ack=safe` still holds. `put` takes the same two options, with
   `sha256=` named at any size when they are given, for `ctl put`. Without them the device signs
   with the key of an `owner` or `key` line as before: the scenarios' owner's device (a device of
   the owner's, not a box) keeps doing so.
2. **An image is never wrong.** Under `_images/` the node takes one kind of key, `_images/<hex>`
   (64 lower-case hex digits), and there only the bytes whose SHA-256 is `<hex>`. The rule is the
   node's, on its one put path (`Objects::ask`), so it holds on every way in: a client's `PUT`
   through the interface, the owner's `object-put`, and item 6's `object-put-start`. A put of
   whole bytes is hashed and refused if they are not the name's; a put in parts must state the
   name as its hash or is refused before its first byte, and its bytes are then checked against
   it as every stated hash is (nothing stored on a mismatch). The interface answers either
   refusal `400 XAmzContentSHA256Mismatch`, the owner's commands `refused=` in words. So 0070's
   "absent, never wrong" holds for one object as it held for the manifest written last: a wrong
   file under a stated name is refused by the box, which the tool's `failed=mismatch` and its words
   report, unchanged. A tool cut off half way leaves nothing (item 4: its put is given up), and so
   does a cut `ctl put` (0070 stored it with zeros).
3. **No key through the visitor in `brambled`.** The tool sends no `owner` line, and the host
   refuses one: `host visit owner …` is not handed to the visitor (`host visit-failed`, in words
   that name the tools that sign themselves). `ctl`'s taking back goes.
4. **No bound in the tools, and a hand-over that can end.** `ctl image` and `ctl put` send a file of
   any size, read twice in pieces of 1 MiB (hashed, then sent), never whole in the tool or in
   `brambled`. The one `host visit-bytes`, whose bound (16 MiB) and whose zeros for a cut connection
   would not scale, gives way to frames:
   - the tool adds `framed taken=<n>` to its `image` or `put` line, and the visitor reads the body
     as frames, each a line with its length and that many bytes; an empty line where a frame's
     length should be means the sender stopped, and the device gives its request up (it drops the
     connection, so the node lets the put go at once) and reads lines again. An empty line among
     lines is nothing, as before;
   - `host visit-frame <k>` (through `ctl`) hands the `k` bytes that follow on the connection to the
     visitor as one frame, and `host visit-frame 0` the empty line. A connection that ends inside a
     frame has the rest of that frame made up with zeros (at most one frame, which the tool keeps
     to 1 MiB) and an empty line after; one that ends after a frame, an empty line;
   - the visitor says `taken id=<id> bytes=<n>` each time it has passed on another `taken=` bytes
     of the body to the node (the tool asks every 16 MiB), and the tool sends no more than twice
     that ahead of the last it was told: what `brambled` holds of a hand-over, in its channel and in
     the visitor's stdin, is at most 32 MiB whatever the file;
   - an answer that comes before the last frame (a refusal) stops the tool, which sends the empty
     line; the visitor skips frames until it.
   The visitor's request is given a timeout that grows with the size (10 min and a second per MiB).
5. **An image has no constant of ours.** What limits one is what a box can hold to load it, refused
   in words, never a trap:
   - *The node* reads it through its store as a client reads in parts, its size first, hashing it a
     part at a time (no one instant hashes it all), and gathers it whole in its linear memory to hand
     it over, reserving its size before the first part (`try_reserve`, not an abort). A size it
     cannot take, more than a 32-bit address space holds or more than the box's memory limit lets it
     grow, is `image-refused why="<size> bytes: more than this node can hold"` before any part is
     read, and the node runs on. A linear memory does not shrink: a box that ran an image of 60 MiB
     keeps its node about that much larger.
     wasmnet faults a device whose memory would grow past its limit (its limiter answers with an
     error, which wasmtime turns into a trap), so `try_reserve` sees the address space and the
     allocator, never the limit. An embedder that sets a limit therefore tells the node as well,
     config `memory` (bytes), and the node refuses an image whose size and 4 MiB of headroom do not
     fit beside its linear memory now. The scenarios give it whenever they limit a box; `brambled`
     limits none. The limit is said twice, to the fabric and to the node, where the goal function
     asks once. Not made: wasmnet's limiter answering `Ok(false)`, so that `memory.grow` gives −1
     and `try_reserve` alone sees the limit, with no key; a change to wasmnet's host.
   - *The fabric's supply*: `brambled` gives its fabric 5 TiB a component and 5 TiB in all
     (`fabric.rs`), the scenarios the same (`scenarios/src/script.rs`): no bound of ours below S3's own
     for one object. The host keeps the bytes whole while a device names them; the page keeps what its
     binding gives (16 MiB by default).
   - *The engine* compiles from the bytes whole, and keeps their compiled code.
   For the node not to hold an image, wasmnet's `supply` would take a stream instead of `list<u8>`:
   a resource begun with the digest and the size, written a piece at a time, finished, refused in
   words on any piece, the host keeping the bytes in a file and compiling from it. The node would then
   hand each part on as the store gives it. A change to wasmnet's infra interface and its host, not
   made here.
   The images scenario's forged image (0070's parts written by hand) cannot be made any more: the
   store refuses the bytes. It puts them by hand and is refused (`400`), and the app named by them
   reads `image-absent`; `image-mismatch` (a store that returned other bytes) stays the node's own
   test.
   **Sizes on the path**, all `u64`, none bounded by a constant: the index entry's size (version 3),
   the chunk lists (lists of lists, any depth), the interface's `Content-Length`, `PutStart`'s size,
   the visitor's `bytes=` (19 digits) and frames, item 6's `object-put-start` size (and the page's,
   a JavaScript number, exact to 2^53). Two generators of test bytes keep a `u32` size, since it is
   in their bytes: the owner's `object-make` and the visitor's `put <size> <version>`; neither is a
   path for an object's own bytes.
6. **How the page's owner puts an image** (`test:images`). The page types the owner's commands to
   box 0's node, a line of at most 64 KiB, so an object of more than about 16 KiB is not one
   `object-put`; 0070's 16 KiB parts were how the page put an image. Two new owner commands of
   the node, the owner's form of a client's put past a chunk: `object-put-start <key> <size>
   <sha256 hex> [<content type>]` begins it (the store's `PutStart`), and `object-put-more
   <bytes>` gives its next bytes (`PutBytes`, at most 16 KiB a line from the page); once `size`
   bytes came the store answers as for `object-put` (`stored key=… hash=… size=…`, or `reply
   command=object-put … refused=…`).
   One at a time on a node; another start while one runs is refused; one left without bytes for
   30 s is given up (`PutAbort`), as a client's is. The page's `put` action takes an object of any
   size and types it so. Not chosen: signing in the page (a second implementation of
   `bramble-access` in TypeScript), the owner key in the tab's visitor (0064: the secret never
   reaches the run), a longer console line. `ctl` does not use these: the record chose the
   store interface and the tool's signature, which a way in from the machine (0055's forward)
   will carry unchanged. Both commands are in the glossary and the node's console help; a test
   shows the give-up: a start with no bytes for 30 s leaves nothing stored, and the next start is
   taken.
7. **Who typed `host visit owner`.** Only `ctl image` and `ctl put`, and the cut-off cases of
   `tests/image.rs` and `tests/put.rs`. The release's scripts, `spikes/deploy/host`'s commands and
   the page's box checks type unsigned `host visit get` and `head` lines (reads are open from the
   LAN) and write through `ctl put` and `ctl image`. Nothing is left that the host's refusal breaks.
8. **How the checks show the key never entered a box's process.** `tests/image.rs` and
   `tests/put.rs` point the ctl file a tool reads at a relay of the test's own, which passes every
   byte between the tool and the box and keeps them; the tool reaches the box by nothing else. No
   eight consecutive characters of the key in any form are in those bytes, in a line the test typed
   into a box, in a box's command line or environment, in a line printed or in a file written.

## Addendum: a mesh with too few members (2026-12-26)

A box alone in its mesh, as a phone or a workshop is, answered every put that waits for `safe` when its
wait was over: a press of a button took the 3 s that the app had asked for, though no second box could come
within them. Section 11 already ends a wait that waiting cannot help; now the other case of the same law does too.

- **The law**: a put is short once fewer than `copies` members could hold the object and each of them does.
  Members refuse it for room (`Shortage::Room`, as before), or there are not `copies` members
  (`Shortage::Members`: `short … why=members`, `x-bramble-short: members`). The put is answered at once `202`,
  `stored`, never `safe`.
- **A member that is `down`, cut off or not linked yet is a member**: it may come back within the wait, which stays as it
  was. The members are the mesh's, never this box's view of their health. So a phone whose other box is switched off still
  waits; once that box is taken back or left for good, no longer.
- **Nothing is given up**: the object still waits for its copies. A member that joins takes them, and `Event::Safe` is
  said then, as when room is freed. A put that waits for a box that is off is answered `safe` if another joins meanwhile.
- **Said once per put, no longer once per object**: the same bytes put again under another key while the object is
  short are answered at once too. Before, only the first put was, and the next ones waited their time out.
- **What is remembered is bounded** (mended the same day). The store kept the key of every put until its object was
  safe, for the event's text alone, and on a box alone nothing becomes safe: 46,080 puts of one note's bytes,
  as many as the noticeboard makes in a day with 16 notes to follow, left 3.8 MB (measured, 64-bit, keys of 42
  bytes). A put said to be short is now forgotten but for the object and the last such key, so `Event::Safe` names
  one key for them all, and the same day leaves nothing; a put still waited for keeps its own key, once however
  often it is put.
- **An app that writes again until it hears `safe`** must wait itself after an answer that says it is short: it comes
  without the wait that spaced the writes. The noticeboard did not and would have written without a pause; it now
  waits as long as it had asked the store to. A box that joins meanwhile is given the note by the store at once; the
  board says so when that wait is over, up to 30 s later, where a put still waiting was answered as the copy arrived.

Not chosen: an answer given at once because the others are `down`, which turns a box's short sleep into puts that
nobody waited for; `200` for a mesh of one box, which would call a single copy as good as the owner's stated number.

## Not chosen

- **Chunks placed by their own hashes** (section 3): spreads one object's bytes and load over the
  mesh, but every member reads every list and keeps state per chunk; a tab would know every chunk
  of the mesh.
- **Content-defined chunking** (cut points from a rolling hash): shares chunks between versions of
  a file that changed in the middle; costs a rolling hash over every byte, chunk sizes that vary
  (a bound per chunk, not a size), and a cut that is no longer a function of the size alone.
  Worth it for backups of changing files, later, as a version of the list.
- **Multipart upload as S3 has it**: the client cuts and the store keeps parts; that is 0070's
  stopgap moved into the interface, and S3's multipart `ETag` is not the object's SHA-256.
- **A bigger `max_object`** (16 MiB, the disk's bound): what 0070 would have needed, and what the
  owner asked not to do.
- **A capacity protocol** (members stating their free room in their facts, placement ranking by
  it): a fact that changes with every write, gossiped to every member, and a ranking that moves
  copies whenever a disk fills. A refusal said once per object to the members that need it does
  the same work for the objects that meet a full disk, and costs nothing for the rest
  (section 11).
- **Refusals tried again on a timer**: a holder that refused a 4 GiB object would fetch it again
  every period to fail at the same byte. Tried again when room was freed instead (section 11).
- **Not chosen yet: `Range` reads** (section 6). They come cheaply once a client needs them.
- **Streaming at the disk** (a `keep` in pieces): the contract would need an open write that
  survives a crash half way; chunks give the same with whole-file writes.

## Open

- A member not linked to a refuser does not hear its refusal (section 11): it keeps its own
  copies longer, never fewer, and if it is the next in the ranking it does not take the copy. In
  every mesh built so far the store's members that are up are linked to each other; if a mesh
  comes where they are not, refusals would be relayed.
- A low power member holding a large object because the others are full (section 11): what that
  costs a battery is 0031's open question of a low power box's work, not this record's.
- A full disk refuses a put; how much each bucket may take is B1's quota.
- A holder's memory per held chunk (one entry in the store's set of files, about 50 bytes, so
  about 50 MB per TiB held): today's cost per file, now per MiB. A box holding many terabytes would
  want that on disk.
- Content-defined chunking, if backups of changing files come.
