# 0011. The store's first slice: whole objects, rendezvous placement, pulled copies

Status: accepted for the store-slice rung (`bramble-store`). The formats are in
`docs/protocol.md` ("Store").

## Context

The store is the centre of the design (PLAN, "After v0: the layers"): app data, component
binaries and desired state will live in it, and "pull the plug on a box and lose nothing" is
the claim people will test. The general app is a stateless component with at least two
replicas and its state here. This rung is the smallest honest version: **whole objects,
addressed by content, kept on at least two boxes, readable from any box.** It is a consumer
of the clustering basics, not one of them: members and health come from gossip (ADR 0006), the
index lives in the shared map (ADR 0009), and it has its own channel on the links (ADR 0008).
It follows D1 (sans-IO), D7 (the link seam) and D12 (encodings, as ADR 0003).

## Decisions

### One machine, `Store`, beside gossip and the replica

`Store::boot(config, id, held objects, now)`, `handle(now, input) -> outputs`,
`next_deadline()`. Inputs: members, the avoid set, health, link up and down, a message, index
records, the answers to its own index writes (`Indexed`) and disk reads (`Loaded`), and the
owner's put, get and delete, each with a caller's request id. Outputs, in a fixed order: keeps
and drops (the object disk), reads, index writes, replies, sends, events. A keep must be durable
before what follows it, as a state store must be before its sends.

The machine never holds the set of objects in memory: the host keeps, reads back (by range) and
drops bytes. It does hold, per object the index names, its hash, size and a few small facts
(the writer of its index entry, whether it is held, peers that said they hold it): about 150
bytes per object with its key, 15 MB at 100,000 objects. That is the index once more, as a
projection; the alternative, asking the host for the entry on every change, needs the old
value of a key to count references, which the map's change event does not carry.

Not chosen: embedding a replica of the shared map (two replicas of one map on a node, with two
sets of links and repair); a poll-style API.

### The index: one shared-map entry per object key

Under `store/` and the object key: a version byte, the hash and the size (37 bytes). *(Amended
by 0014: version 2 adds the content type, and room for later fields after it; 39 bytes and the
type.)* A delete is the map's tombstone. The map entry's writer is the node that stored the
object, which makes it a source of the bytes for free. Last writer wins: concurrent puts to one
key keep one version everywhere; the other object is no longer named and goes after the grace
period.

Not chosen: a writer id inside the value (32 bytes more per entry; the map's version already
names it); the size outside the value (a get must know how much to fetch and read).

### Two acknowledgements

`Stored` answers a put once its bytes are durable on this box and the shared map has taken the
index write durably (the host answers `Indexed` after the replica's reply, which the simulator
holds until its write is durable). `Safe` is an event once `copies` boxes, **this one counted**,
have confirmed a durable copy: with the default of two, this box and one more. A confirmation is
a message sent only after a copy is durable (it is held behind the keep), over a link that is
up; confirmations are forgotten when the link goes down. So `Safe` means the object survives
the loss of any one box (any `copies − 1`).

Departure from the brief's wording ("the wanted number of copies exist on other boxes"): the
writer's own copy counts, because a box that is not a holder keeps its copy until `copies`
holders have confirmed theirs. Counting only other boxes would make `copies = 2` mean three
copies for a while and two after, and `Safe` later than it needs to be.

The window between the two is the first cut's weakness. The simulator measures it (below), and
I14 checks that `Safe` is never early: at the event, the ground truth must hold `copies`
correct, durable copies.

### Placement: rendezvous hashing over the eligible members

Eligible: the members minus the **avoid set** (members that say they are not to be counted on,
from node facts, which the host passes in; in the simulator, an owned fact `intermittent`).
Each eligible node scores `SHA-256("bramble-store place" 00 ‖ hash ‖ node id)`; the first
`copies` by score are the object's **chosen** boxes. Every node computes the same ranking from
the same members; a new member takes over about `copies / n` of the objects and nothing else
moves.

Health decides only **standing in**: a node that has seen a chosen box `down` for `stand_in`
(30 s) also counts the next boxes in placement order that it has not seen down that long (the
**active** boxes). Holders are chosen plus active. Different health views give different
stand-ins, which costs an extra copy for a while but never fewer: a stand-in lets its copy go
by the same rule as any box that is not a holder.

Not chosen: placement by health (copies would move whenever a laptop sleeps; the mutation
check shows I18 catching exactly that); consistent hashing on a ring (rendezvous needs no
virtual nodes at this scale and moves the minimum); placing on the intermittent boxes when too
few others exist (an object then simply waits, unsafe, and says so).

### Replication is pulled; who has what is learned by asking, not stored

A holder that lacks a current object fetches it: from peers that said they hold it, the other
holders, the index entry's writer, then any linked member. A box holding an object it is not a
holder of (its own put; a copy from before the members changed) **offers** it to the holders;
each answers a **status** per object, and one that lacks an object it should hold takes the
offering box as a source. A holder that takes a copy tells the boxes it heard of so. That is all
the "who has what" there is: it lives per link in memory and is not written anywhere, so the
index is not doubled. Offers are made on a change (a copy kept, a put, a link up, members or the
avoid set changed) and again if unanswered for the patience; a still store sends nothing.

A box that is not a holder lets its copy go once `copies` holders have confirmed theirs over
links that are up. A holder never lets go of an object the index names.

Found by the simulator: an offer sent to a box that did not yet count itself a member (a new
box, a moment after the others admit it) was dropped, never answered, and never sent again; the
old copy stayed for good (I17, `a-new-box`, every seed). Offers unanswered for the patience are
now made again.

### Reads from anywhere, always checked

A get reads the box's own copy (checked against the hash; a copy that does not match is
dropped and fetched again) or fetches the object as a transfer does, and returns bytes only once
they match. `Unavailable` (the index names the object, no linked box can give it) is not
`NotFound` (the index names nothing). A read on a holder that lacks its copy keeps what it
fetched.

### Transfer: pieces in fetches that fit one message, two per link

A fetch lists pieces (hash, offset, up to 32 KiB) whose answer fits one 64 KiB message, so many
small objects travel in one round trip and a large one in about `size / 64 KiB`. A node keeps at
most two fetches unanswered per link and serves at most two per link at a time, so a link
carries at most about 128 KiB of store data in each direction at once. A transfer keeps its
bytes from the start; data that continues them is taken from any source (content addressed), so
a dropped link or a source that lacks the object resumes from where it got to. A transfer this
box owes keeps its bytes while no source is reachable. At the end the bytes are checked; a
mismatch starts again from another source. Objects are capped at `max_object` (1 MiB by
default, 16 MiB at most); larger objects need chunking, later.

Found while testing: the first version dropped a transfer when its only source went away, so a
1 MiB object restarted from zero after a dropped link (the crate example
`a_large_object_moves_in_pieces_and_resumes_after_a_dropped_link`); and per-link answer ids
restarted at zero with a new link, so a disk read for the old link filled an answer on the new
one with the wrong bytes (caught by the hash, but costly). Both are fixed.

### Deletes and the grace period

Bytes no index entry names are dropped after `grace` (30 s) of being unnamed in this node's
index. Answering "held" to an offer restarts it, since the entry naming the object may be on its
way. A non-member drops nothing. Found by the simulator: the first version marked a named
object's grace clock when it answered an offer, so a later overwrite dropped it at once (I16,
`objects-in-rough-weather`, 6 of 10 seeds).

### Nothing to boot from but the disk and the index

`boot` takes the list of objects on disk. Everything else follows from the index and the
members as they are handed in: what to hold, what to fetch, what to offer, what to drop. No
journal.

### Encoding

As ADR 0003: message version 1, kinds offer, status, fetch, data; an index value version 1
*(amended by 0014: version 2)*.
Golden vectors for each message kind and the index value, and a long run pinned by one hash
that runs natively and as 32-bit wasm, are in `crates/bramble-store/tests/vectors/`.

### Bounds

Every allocation a peer's bytes can drive is bounded: a message (64 KiB); peers remembered per
object (8) and for objects not yet in the index (4,096 objects); confirmations kept only for
objects the index names or this box holds; two answers being served per link; transfers this
box owes (64 at once, 4 MiB of objects); gets waiting (64).

## Departures from the brief

- **`Safe` counts the putting box's own copy** (above): `copies = 2` means this box and one
  more.
- **Health does not order sources.** The brief let health decide where to fetch from; a source
  must be linked to be asked at all, and a linked peer is reachable, so the order is by what is
  known instead (peers that said they hold it, holders, the writer, anyone). Health decides only
  standing in.
- **Events:** `Safe`, `Replicated`, `Dropped` and `Unavailable`. There is no separate "lost": a
  box cannot tell an object that is gone from one whose holders are all away, so it says
  `Unavailable` (should hold it, no linked member has it) and tries again on every change. The
  simulator tells them apart from ground truth.
- **The index write is answered.** `Stored` waits for `Indexed`, the host's word that the shared
  map took the write durably, rather than assuming it.
- **A delete of a key the node's index does not name** answers `NotFound` and writes nothing.
- **Types from `bramble-state`:** the store uses its `Time` and its `Change` (for index writes),
  so a host passes them straight through.

## In the simulator

`bramble-sim` runs a store beside every gossip machine and replica. The host hands it the
members the grant set resolves to, the same link changes, the health gossip reports, the
replica's index entries as they change (and all of them at boot), and the avoid set (owned facts
named `intermittent`, the stand-in until the node facts are defined); it carries each index
write to the replica and answers `Indexed` when the replica's reply comes, after its write is
durable. Objects go to an **object disk** per box: keeps and drops are one write per call, with
the call's later outputs held until it is durable, lost in a crash during it; the disk survives a
crash, is emptied by a wiped box and gone with a destroyed one. A sleeper finishes its write as
the lid closes; what the store's host owes it (reads, index writes) waits for the wake. Scenarios
gain `PutObject` (bytes made from the key, a version and the size), `GetObject` (with the reply
expected: found, not found, or anything that agrees with the index), `DeleteObject`, `Destroy`
and `Rot`; they stay plain data.

Inputs the host derives from what is already in the trace (members, health, links, the index,
reads) are left out of the trace hash; the store's sends, disk writes, replies and events, and
the owner's requests, are in it. Runs without objects keep their hashes, and the pinned run is
unchanged.

| | Invariant | When it is checked |
|---|---|---|
| I14 | Store safety: at a `Safe` event, `copies` boxes hold a correct durable copy; a box drops a copy its index names only while `copies` other boxes hold a correct one; when a box is destroyed, wiped or rots, every safe object the index names that it held has a correct copy elsewhere | every event, every drop, every loss |
| I15 | Reads: a get returns bytes that hash to an object its node's index named while the get was in flight, or not found / unavailable as that index said; and every get is answered | every reply; the end |
| I16 | Referred bytes kept: bytes no index entry names are dropped only once unnamed for the grace period | every drop |
| I17 | Placement: once still for `state bound + down + stand_in + 5 s`, every current object that exists anywhere is held by exactly the boxes placement names (chosen, and the next ones for boxes that are off), and after the grace period too nothing unnamed is held | every 100 ms; the end |
| I18 | Repair traffic: object data on the wire stays under `Σ objects × (copies + 2) × (1 + moves) + 2 × read bytes`, where moves counts what may legitimately move copies (members added, avoid changes, crashes, boxes off longer than `down + stand_in`, losses) | every data message |
| I5 | (added) A still window carries no store message at all | every 10 s window |
| I6 | Determinism covers the store | as before |

Ground truth comes from outside the stores: the bytes on every object disk, hashed by the
checks; which boxes are destroyed; each node's replica; the union of all grants; and placement
computed from the document, not from the crate.

| Scenario | Nodes | What happens |
|---|---|---|
| `pull-the-plug` | 5 | 30 small objects and two of 300 KiB and 1 MiB put on one box and reported safe; the box is destroyed at 15 s; every object read from every other box at 20 s and again at 90 s |
| `pull-the-plug-too-early` | 5 | 20 objects put on one box 15 ms apart; the box is destroyed at 200 ms, mid-way; reads on the others agree with their index |
| `read-from-either` | 5 | 21 objects (one of 700 KiB) put on one box; another holder's disk rots; every object read on every box |
| `both-sides-of-a-split` | 6 | each half puts its own version of one key and eight keys of its own; heal at 25 s; everything read everywhere; the loser's bytes gone after the grace period |
| `a-new-box` | 5 | four boxes hold 60 objects; a fifth joins; copies move, never below two |
| `a-wiped-box-comes-back` | 5 | a box's disks come back empty: it is a new node, invited again; its old identity is down for good and stood in for |
| `a-sleeping-laptop` | 5 | one box says not to count on it; every box naps 16 to 28 s at a time (36% of the time); 40 objects put and read throughout |
| `objects-in-rough-weather` | 7 | 40 puts (some 200 KiB), overwrites, deletes and reads under flaps, random partitions and crashes |

## Measures

From the simulator (default network: 1 to 20 ms links, 5 ms jitter, writes of 1 to 10 ms;
default store configuration), 500 RNG seeds per scenario, as p50 / p90 / p99 / max.
"Stored to safe" is from a put's `Stored` reply to its `Safe` event at the same box. "Repair"
is from the loss of a box (destroyed, wiped, rotten) to the moment every current object that
still exists has `copies` correct copies on running boxes. "Wire" is every byte on the store
channel per byte of objects stored, in thousandths, not counting the objects that reads fetched
from other boxes (shown apart).

| Scenario | Stored to safe (ms) | Repair (ms) | Wire ‰ | Reads ‰ |
|---|---|---|---|---|
| `pull-the-plug` | 90 / 130 / 316 / 490 | 44,300 / 44,500 / 44,600 / 44,700 | 2,034 / 2,036 / 2,036 / 2,081 | 4,236 / 4,966 / 4,976 / 4,980 |
| `pull-the-plug-too-early` | 87 / 120 / 147 / 166 | 45,000 (all) | 1,477 / 1,698 / 1,895 / 1,967 | 2,599 / 3,271 / 3,688 / 3,757 |
| `read-from-either` | 122 / 174 / 253 / 342 | 2,300 / 2,400 / 2,400 / 2,500 | 2,021 / 2,705 / 2,785 / 2,831 | 3,000 (all) |
| `both-sides-of-a-split` | 99 / 18,775 / 19,322 / 19,572 | | 1,845 / 2,024 / 2,149 / 2,246 | 3,510 / 3,592 / 3,592 / 3,592 |
| `a-new-box` | 128 / 183 / 231 / 317 | | 2,109 / 2,252 / 2,365 / 2,410 | 211 / 258 / 298 / 317 |
| `a-wiped-box-comes-back` | 117 / 162 / 197 / 250 | 46,300 / 46,300 / 46,400 / 46,400 | 2,455 / 2,638 / 2,760 / 2,870 | 764 (all) |
| `a-sleeping-laptop` | 92 / 10,561 / 32,419 / 66,234 | | 1,855 / 1,999 / 2,133 / 2,260 | 1,838 / 1,982 / 2,129 / 2,193 |
| `objects-in-rough-weather` | 83 / 2,320 / 12,442 / 28,661 | | 1,779 / 2,010 / 2,025 / 2,160 | 739 / 969 / 983 / 988 |

- **The window.** With every holder reachable, `Safe` follows `Stored` in about 90 to 130 ms
  (p50): the index push, a fetch round trip and the holder's write. The tails are a holder that
  is asleep or on the other side of a split: `Safe` then waits for it (19 s in
  `both-sides-of-a-split`, where the heal is at 25 s; up to a minute for a sleeping box).
- **Lost too early.** In `pull-the-plug-too-early`, 2,101 of 6,167 objects stored (34.0%) were
  lost: those put in the last ~100 ms before their box was destroyed. Every get of them on
  the other boxes answered `Unavailable` (or `NotFound` where the index write itself had not
  left the box), never wrong bytes.
- **Repair** after a box is lost for good takes `down` (15 s) plus `stand_in` (30 s) plus the
  transfers (under a second here): 44 to 46 s. A rotten copy is replaced as soon as it is read
  (`read-from-either`: the reads 2 s after the rot).
- **Bytes on the wire per byte stored: about 2.** With two copies, a put on a box that is not a
  chosen holder (three times in five with five boxes) is fetched by both holders; one made on a
  holder, by the other only. Offers, statuses and fetches add 1 to 3%. Repair adds what had to
  move: the destroyed box's share in `pull-the-plug`, the old identity's in
  `a-wiped-box-comes-back`. Reads of objects a box does not hold cost the object once each.
- **Idle:** 0 bytes per second on the store channel in every still window (I5 checks it, in every
  scenario; windows count as still only `bound + grace` after the last change, which few
  scenarios reach before their end).
- **Speed:** a store scenario run takes 26 ms (`pull-the-plug-too-early`) to 301 ms
  (`read-from-either`, 105 gets of objects up to 700 KiB). 10,000 RNG seeds spread over the 33
  scenarios take 30.1 s on 24 threads (38 s wall), against 29.2 s for the 25 before.

## Mutation check

As in ADR 0007: each mutation a small edit to `bramble-store`, run over the eight store
scenarios at RNG seeds 0..100 each, then reverted. "First caught" is the first seed at which a
scenario failed.

| | Mutation | Caught by | Where | First caught |
|---|---|---|---|---|
| S1 | `Safe` reported one copy early (`confirmed + 2 >= copies`) | I14 (`n0 reported photos/00 safe, but only n0 hold a correct durable copy`) | all eight, every seed | seed 0, at the first put |
| S2 | Unnamed bytes dropped without the grace period | I16 (`n0 dropped 9c730733 0 ms after it was kept or its index stopped naming it`) | all eight, every seed | seed 0, at the first put |
| S3 | Bytes returned without checking the hash (a get's own copy, and a transfer's end) | I15 (`n2 returned 32192 bytes for site/page-12 that do not hash to bce15163`) | `read-from-either` (the only scenario with a rotten disk), every seed | seed 0 |
| S4 | Placement depends on health: members this node sees `down` are not ranked | I17 (`n4 holds 06000a14, which placement does not give it`) | `a-new-box` every seed; `both-sides-of-a-split` and `objects-in-rough-weather` 5 of 100 each | seed 0 (seeds 14 and 33 elsewhere) |
| S5 | Copies never remade after a box is lost: no stand-ins | I17 (`n2 lacks 28dd327b, which placement gives it (correct copies on n1)`) | `pull-the-plug` and `a-wiped-box-comes-back`, every seed | seed 0 |
| S6 | A box that is not a holder drops its copy without waiting for confirmations | I14 (`n0 dropped 9c730733, which its index names, leaving correct copies only on no box`) | all eight, every seed | seed 0 |
| S7 | Confirmations sent before the copy is durable (sends put before keeps in the outputs) | I14 at `Safe` (the writer counted a copy still being written) | all eight, every seed | seed 0 |

S2 first went unnoticed by I16 and was caught only by the scripted reads (`Unavailable` where
the object must be found): a put's copy was dropped in the same call that wrote it, before the
write was durable, and I16 skipped drops of copies not on disk. I16 now counts a copy being
written as held, with its grace period from the moment it was kept.

S4 was expected to be caught in `a-sleeping-laptop` by I18 (copies moving whenever a box naps),
and was not: the repair budget, `copies + 2` per object per move, is loose enough to absorb
the moves of 5 to 8 naps per box. It is caught instead where health and membership change
together: a new member is `down` in every view until it is first heard from, so under the
mutation copies are placed around it and stay behind. A tighter traffic invariant would need the
ideal moves computed from ground truth per event; recorded as later work.

## What can lose data in this cut

Plainly:

1. **The window between `Stored` and `Safe`.** The object is on one box. If that box is lost
   for good in the window (a disk that dies, a box that is stolen), the object is gone; the
   index still names it, and every get says `Unavailable` for good. In
   `pull-the-plug-too-early` that was about a third of the objects put in the 200 ms before the
   box went. An app that cannot afford this must wait for `Safe` before it tells its user the
   write is done; nothing in this cut makes it.
2. **Concurrent writes to one key.** Two puts that did not see each other keep one version, the
   same everywhere; the other's bytes are dropped after the grace period. Nothing is corrupted,
   but a write is lost by design (ADR 0009).
3. **Two losses before repair.** `copies = 2` survives the loss of any one box. A second box
   holding the other copy lost before repair completes (about `down + stand_in` = 45 s, plus
   the transfer) loses the object.
4. **A confirmation that outlives its copy.** A box that is not a holder drops its copy once two
   holders have confirmed theirs over live links. If a holder's disk dies in the moment between
   its confirmation and the drop (before its link is seen to go down), one copy is left until
   repair. The window is a link's detection time.
5. **Silent corruption on two boxes.** A copy is checked only when it is read or served. Two
   holders whose copies rot unnoticed lose the object; there is no scrubbing yet.
6. **A split longer than the grace period, with an unusual race.** Bytes unnamed on one side are
   dropped after 30 s. A put on the other side that names the same bytes carries its own copy, so
   this loses nothing in the cases found; but the guarantee rests on every put carrying its
   bytes, not on the grace period.
7. **The host breaking its contract.** A keep reported durable that is not, or a disk that
   returns bytes for an object it no longer has (which a get catches by the hash, but an offer
   does not).

## What stronger guarantees would need

- **A put acknowledged only when safe.** The machine already reports `Safe`; making it the
  acknowledgement is a matter of the host (or the app interface) waiting for it, with a
  timeout and a reply that says "stored, not yet safe" when too few holders are reachable, which
  on the small side of a split is normal. The index write would then wait too, so that no other
  box names an object before it is safe: the index entry written at `Safe`, not at `Stored`.
- **Writes that need agreement.** "Only if nobody else changed it" (an app that reads, changes
  and writes back one object) cannot be built on last-writer-wins. It needs the `cas` primitive
  (PLAN): a value a quorum of members agrees on before it counts, which a split can block, or a
  lease held by one node. The index entry would carry the version a writer read, and a write
  would fail if it moved.
- **Large objects.** Objects over the cap need chunking: an object becomes a list of chunks
  (each content addressed, each placed on its own), with a small manifest object naming them;
  reads fetch chunks from several boxes at once. Transfer already moves pieces and resumes; what
  is missing is the manifest, placement per chunk, and garbage collection that knows a chunk
  may be shared.
- **Placement rules per bucket.** Today every object gets `copies` boxes from all eligible
  members. Per-bucket rules (three copies for photos, one for a cache, "one copy in each
  house", "never on the phone") need the rule in the index or in desired state, read by every
  node identically, and placement that filters by node facts (labels, capacity) before ranking.
  Rendezvous hashing extends to that directly: rank within the boxes a rule allows.
- **Scrubbing and capacity.** Reading every held object now and then to find rot before it is
  needed; and placement that knows a box is full.

## Not chosen

- **Erasure coding and striping.** The design notes rule them out: each box holds whole objects
  and stays readable alone, which is what makes "pull the plug" and "read from either" simple
  to state and to check.
- **A journal of placements or holders.** Everything is recomputed from the disk listing, the
  index and the members.
- **Pushing objects to holders.** The writer would have to track who took what and retry; a
  holder that pulls knows what it lacks.
