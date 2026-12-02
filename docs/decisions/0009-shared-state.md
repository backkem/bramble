# 0009. Shared state: last writer wins by a logical clock, owned keys, digest-tree repair

Status: accepted for the shared-state rung (`bramble-state`). The formats are in
`docs/protocol.md` ("State").

## Context

The second of the clustering basics, after membership and gossip (PLAN, "The store and app
ladder"): a small replicated map the members of a mesh share. Three consumers wait for it and
it must suit all three without knowing them: **node facts** (what each box says about itself),
**desired state** (written by the owner on any box, on either side of a split) and the
**store's index** (which content hash is current for each object key; on the order of 100,000
entries). It follows D1 (a sans-IO machine), D7 (the link seam: authenticated, ordered,
reliable per link), D12 (hand-written canonical encodings) and D13, which it departs from on
purpose (entry by entry, not one blob). It rides the links gossip uses, on a channel of its
own, and depends on `bramble-membership` for `NodeId` only.

## Decisions

### One machine, `Replica`, shaped like gossip's `Node`

`Replica::boot(config, id, records, now)`, `handle(now, input) -> outputs`,
`next_deadline()`. Inputs: members, peer-up, peer-down, a message, a local write (a batch of
puts and deletes, all or none, one reply), a tick. Outputs in a fixed order: stores and
forgets, the reply, sends, events (`Changed(key)` per key whose entry changed). Reads are
plain methods (`get`, `entries`, `digest`).

A local write is a batch because the index is written in batches (a store that takes in a
directory writes many keys at once) and because one write of 20,000 keys is one store call
for the host, not 20,000.

### Last writer wins, by a logical clock

*Amended 2026-12-01 by decision 0033: a writer's counter is now a hybrid logical clock, at least
its wall clock in ms times 2^16, so of two concurrent writes the later by the wall clock wins
when clocks agree. The order, the bytes and merge below are unchanged; "the writer that had seen
more" is what still decides when clocks do not help.*

As the brief set it. A version is (counter `u64`, writer id); the greater wins, the writer id
breaking ties on the counter. A node's clock moves past every counter it takes in, so a local
write beats everything the node has seen. Merge is a maximum per key: commutative,
associative and idempotent, so the map is a state-based CRDT and two nodes holding the same
entries hold the same map.

For equal versions with different values (two different writes under one version, which a
writer makes only if a host loses a write after sending it, see "Persistence") the greater
value wins, a tombstone being least. That keeps merge a total order whatever a host does.

**What it means for consumers**, stated in the crate docs: concurrent writes to one key (on
both sides of a split, or crossing on the wire) are settled arbitrarily but identically
everywhere, and the loser is gone. The winner is the write whose writer had seen more (the
greater counter), not the later one by any clock; on equal counters, the greater writer id.
So:

- **Node facts** cannot conflict: each box writes only its own owned keys.
- **Desired state** written on both sides of a split keeps one side's value per key. An owner
  who set `replicas = 2` on one side and `replicas = 3` on the other gets one of them on every
  node; which one is not chosen by them. A consumer that must not lose either keeps one key per
  writer (`app/site/replicas/<node>`) and resolves when reading, or keeps a list it merges.
- **The store's index** is fine as long as two writers do not put different hashes under one
  object key at once; when they do, one hash wins everywhere and the other object is
  unreferenced (the store's garbage, not lost data, as long as the store keeps objects until
  an index entry has been gone for a while).

### Owned keys: `0x00`, then the owner's id

A key whose first byte is `0x00` is the owner's: the next 32 bytes are its node id, the rest
a name. An entry for such a key is accepted only if its writer is that id, by every node, on
every path (local write, push, answer, boot). First bytes `0x01` to `0x1f` are reserved (a
key starting with one is rejected), so a later layout (keys owned by an app, say) can be added
without colliding with keys in use. Everything else is shared.

It is checkable from the bytes alone, it costs nothing for shared keys, and printable keys
(the common case) can never be owned or reserved by accident. Not chosen: a separate "owner"
field in the entry (two ways to say one thing); a textual prefix such as `node/<hex id>/`
(64 hex digits, and every shared key would have to be checked against the prefix).

### Trust model: members only, unsigned entries

Only members take part: a node sends nothing on the state channel to a peer it does not count
a member, drops everything such a peer sends, and takes part at all only while it counts
itself a member. Entries are not signed. Every member is trusted, as in membership: any member
can write any shared key, and can relay any entry, including an owned key's entry under its
owner's id. The owned-key rule stops a consumer bug on one box from writing another box's
facts; it does not stop a member that lies.

What **signing entries** would add: the writer signs (key, version, value), every node checks
the signature against the writer id, and an owned key's facts become as trustworthy as the
owner's key; a relaying member could drop entries but not forge or alter them. The cost: 64
bytes per entry on the wire and on disk (doubling a 60-byte index entry), a verification per
entry taken in (about 50 µs, 5 s of CPU to take in 100,000 entries on a small box), and keys
in the replica. It does not stop a member that is trusted to write a shared key from writing
nonsense to it, and it does not stop the attack below on the digest. Worth it once there is a
member that is not fully trusted (a phone, a guest), which is also when removal (rung 4)
matters.

### Repair: a digest tree over key hashes, pulled, one session at a time

A flat list of ids cannot fit a message at 100,000 entries, so repair compares digests over
parts of the key space and exchanges only what differs:

- **Digests.** A key's place is its key hash (SHA-256 of the key). A branch is the key hashes
  that start with given nibbles; sixteen children per branch, down to a single key hash at
  depth 64. A branch's digest is the XOR of the entry hashes in it. XOR makes a digest
  independent of how the tree is cut, so any branch's digest can be computed from the entries
  under it, and the node keeps the top two levels (root, 16, 256) up to date in constant time
  per change and computes deeper ones from the ordered map on demand. No tree is stored.
- **Announce.** A node tells each member peer its map digest (a **root** message) when the
  link comes up or the peer becomes a member, and when its map changes, at most once per
  second (at once after a quiet second). An idle map sends nothing at all: no timer runs while
  nothing changes, because the links are reliable and every change, link-up and membership
  change is announced.
- **Sessions.** A node holding a peer's digest that differs from its own pulls from it. It asks
  about branches, starting with the root; for each it sends what it holds there: the short
  digests (8 bytes) of the children it holds entries in, or, if it holds at most one entry
  there, that entry's summary (key hash and version). The peer answers with the children that
  differ and in which it holds entries, or with the entries the asker lacks or holds older.
  One ask is open per session and every ask gets exactly one answer, cut to fit 64 KiB; what
  was cut is asked again. One session at a time per node, going round the peers.

Three rules came from measuring and from the simulator:

- **Leaves are single entries.** The first version listed up to eight summaries (72 bytes
  each) per leaf and sent all sixteen child digests in every split item. Repair of 300 changes
  on each side of a 20,000-entry map cost 903 kB, most of it summaries of entries that had not
  changed. Splitting until the asker holds at most one entry, and sending digests only for the
  children the asker holds entries in, brought it to 390 kB (see "Measures").
- **A whole session settles every peer with the same digest.** After a heal, every node on the
  other side announces the same digest. A session that followed every difference to the end,
  against a peer whose digest did not move, has brought this node everything that map holds,
  so the node does not run the same session against the peer's neighbours. Without this, a
  node pulled the same 300 entries (and walked the same tree) once per peer.
- **A root sent at link-up or on a new member asks for one back.** Found by the simulator
  (`new-box-catches-up`, seed 4): member sets change on each node in its own time, so a new
  box's peers sent their roots before it counted itself a member, and it dropped them; when it
  did count itself, it sent its own root, but the peers had no reason to send theirs again,
  and the box never learned that it lacked 10,000 entries. A flag in the root asks for the
  peer's root in reply; a reply never asks for one, so there is no ping-pong.

Bounds: a message is at most 64 KiB, a map at most 2^20 keys (past that a node takes no new
keys and refuses writes that add keys; a v0 limit, as gossip's 1,024 grants), a session's queue
at most 8,192 branches (more are dropped, and the session is run again), writer ids checked
outside the members at most 1,024 kept; an answer that makes no progress ends the session; an
ask unanswered for 5 s is given up. Every allocation a peer's bytes can drive is bounded by
one of these or by the map.

Not chosen:

- **A Merkle tree** (a branch's digest the hash of its children's). Secure against the attack
  below, but it fixes the tree's shape (a stored tree, rebalanced as entries come and go, or a
  fixed depth that is wrong at 10 entries and at 10^6). XOR digests need no stored tree.
- **Set reconciliation sketches** (invertible Bloom lookup tables). Fewer round trips, but a
  sketch must be sized for the difference, which is unknown after a split; a tree adapts.
- **Pushing every change on** (flooding). It makes a write reach far nodes at once, but costs a
  message per edge per write and still needs repair after a split; the root announcement and a
  session reach them a few round trips later.
- **Both directions in one session.** The responder sees the asker's summaries and could send
  back what it lacks. It halves sessions after a split but needs a third message kind and state
  on the responder. Each side pulling what it lacks is simpler to state and check.

**The XOR digest's weakness.** A member can craft entries whose hashes XOR to a value of its
choice (Wagner's generalised birthday attack makes this cheap with many entries), and so hide
a difference between two maps: they would look equal and never be repaired. That is inside the
trust model (a member can already write any shared key), but it is a different harm
(divergence rather than nonsense), and signing does not stop it. A Merkle tree of a canonical
shape would. Recorded for when members are not all trusted.

### Persistence: entry by entry, in the node's keyed store

The machine emits `Store { key, bytes }` (one stored entry under its key, replacing) and
`Forget(key)`, and boots from the store's records in any order. Every record stands alone: a
subset of what was stored is a valid, consistent map, so no write needs to be atomic with
another, and a crash that loses writes loses whole entries, which peers send again. A record
that does not decode, or whose entry breaks a rule, is forgotten at boot.

**What it needs from the keyed store** (the node component's, defined by the node rung):

- put (replace) and delete one record by key; keys up to 256 bytes, values up to 16,686 bytes;
- iterate every record at boot, in any order;
- each put atomic per record (old or new value, never a mix; a torn record is tolerated but
  then forgotten);
- the records in a namespace of their own;
- puts applied in the order given, and durable before the host carries out the sends that
  follow them in the same call. That is the host contract that makes a write that reached any
  peer survive here, and keeps a writer from using one version twice. No batch atomicity.

The clock is not stored: it is the greatest counter among the stored entries. A crash that
loses the last write therefore reuses its version on the next write, which is harmless under
the contract (no peer saw it). A host that sent before the write was durable, and then lost
it, makes two entries with one version; peers settle them by value where both meet, but repair
compares versions only and may leave that key different on two nodes. The contract is kept by
the simulator and must be by the node component.

Not chosen: one blob for the whole map (D13's shape). At 100,000 entries every write would
rewrite megabytes.

### Deletes are tombstones, kept

A delete writes a tombstone, which wins like any version and spreads like any entry. Nothing
collects them: a map grows by one entry per key ever written (about 60 bytes for an index
key's tombstone on the wire and on disk). For the index, whose keys are object names, that is
the number of objects ever deleted.

What a later **tombstone collection** needs: a tombstone may be dropped only once every
member holds it (or anything later), or a member that missed the delete brings the old value
back. That needs to know every member's state: an acknowledgement per member per tombstone,
or a stable point (every member has announced a digest that includes it), and a rule for
members that are away for long (an intermittent member, a box in a drawer), which either
blocks collection or must be told, on return, to drop what it holds before it repairs. Not
v0.

### Encoding

As ADR 0003: versioned, fixed-width big-endian, one valid encoding, strict decoding, no
panics. Message version 1, kinds root, push, ask, answer; stored entry version 1. Golden
vectors for every message kind and form and for a stored entry are in
`crates/bramble-state/tests/vectors/`, with a long run pinned by one hash that runs natively
and as 32-bit wasm.

## Departures from the brief

- **A local write is a batch** of puts and deletes, applied all or none, with one reply and
  one version per change (above).
- **Equal versions are settled by the value**, so merge stays a total order even when a host
  breaks the contract.
- **Anti-entropy is driven by announcements, not a timer.** A node announces its digest on
  link-up, on a new member and on change (throttled to once a second); nothing runs while
  nothing changes. The links are reliable while up, and every way two maps can come to differ
  passes through one of those three, so a periodic exchange would only cost idle traffic. The
  simulator checks it: no state message in any quiet window, and I9 under every fault.
- **A root can ask for a reply**, and **an ask is given up after a patience** (5 s): both for
  member sets that change on each node in its own time, which make a peer drop messages from
  a node it does not count yet.
- **One session at a time per node**, so a node is sent a map once, not once per peer.
- **First bytes `0x01` to `0x1f` are reserved** for later key layouts.
- **Writers need not be members.** An entry's writer must be a valid node id, nothing more:
  checking it against the receiver's members would make acceptance depend on how far each
  node's grants had got, and break "any order gives the same map". Once removal exists, a
  removed node's entries stay until overwritten, and its links are refused, so it writes no
  more.
- **Limits:** 2^20 keys per map, 256-byte keys, 16 KiB values, 64 KiB messages.

## In the simulator

`bramble-sim` runs a replica beside every gossip machine: fed the members its grant set
resolves to (after every call that changes the grants, and at boot), the same link changes,
its own channel on each link (same latency, jitter and order, carried as a separate channel of
one link), and a keyed store on the same disk (a call's stores are one write, the sends held
behind it, lost in a crash during it; a broken disk returns nothing or garbage for the store
too). Scenarios gain `Put`, `Delete`, `Fill` (many keys in one write) and `Measure` actions and
`Agree` and `Value` expectations; they stay plain data.

| | Invariant | When it is checked |
|---|---|---|
| I9 | State convergence: all connected live members hold one map digest | every 100 ms, once nothing (links, power, grants, writes, maps) changed for `announce + patience + 20·(2L + W) + margin` plus gossip's convergence bound |
| I10 | Read your writes: a write's version is later than every version of its key its node held before it; after the write is acknowledged, the node reads that version or a later one, also after a restart | every write, every map change, every boot |
| I11 | Durability: every map change is stored in the same call; every acknowledged write is held (that version or later) by every connected live member at the end | every call; the end |
| I12 | Owned keys: no node holds an owned key's entry by another writer | every map change |
| I13 | Members only: state messages go from a member to a member; no map changes on a message from a non-member | every send; every map change |
| I5 | (added) A quiet window carries no state message at all | every 10 s window |
| I6 | Determinism covers the state channel, stores and events | as before |

Ground truth comes from outside the replicas: the writes the owner had acknowledged, the links
and power, and the union of all grants. Messages between honest nodes cannot test I13's
"from a non-member" half or I12's relay half; the crate's laws do (`non_members_change_nothing
_and_get_nothing`, `an_owned_key_is_its_owners_alone`, `bad_bytes_change_nothing`).

Scenarios, named for the owner's cases:

| Scenario | Nodes | What happens |
|---|---|---|
| `setting-on-both-sides` | 6 | both halves of a split write one setting (three times), keys of their own, one deletes a key the other rewrites; heal |
| `facts-follow-the-box` | 5 | each box writes its facts; one writes another's (refused); one restarts and rewrites; one crashes during the write of its facts, the owner gives it again after the restart |
| `new-box-catches-up` | 5 | four hold 10,000 entries; a fifth joins and is sent them |
| `index-at-size` | 5 | 20,000 entries; a split in which 300 keys change on each side, 50 of them on both; heal |
| `map-in-rough-weather` | 7 | 40 rounds of shared and owned writes and deletes from every node, a bulk write of 500, under flaps, random partitions, sleep and crashes |

## Measures

From the simulator (default network: 1 to 20 ms links, 5 ms jitter, writes of 1 to 10 ms),
40 RNG seeds per scenario, as p50 / p90 / p99 / max. "Bytes" and "messages" are everything every
node sent on the state channel from the measure's start until the members agreed; "ms" is from
the start to the last map change.

| Measure | Bytes | Messages | ms |
|---|---|---|---|
| `setting-on-both-sides`: heal after 4 writes and a delete on each side, 6 nodes | 4,814 / 5,267 / 5,488 / 5,630 | 82 / 89 / 95 / 99 | 252 / 321 / 376 / 407 |
| `new-box-catches-up`: a fifth box joins a map of 10,000 entries (940 kB of entries) | 961,463 / 964,703 / 966,258 / 966,650 | 175 / 199 / 209 / 215 | 541 / 808 / 894 / 961 |
| `index-at-size`: heal after 650 keys changed in a map of 20,000, 5 nodes | 722,732 / 832,360 / 889,888 / 986,757 | 214 / 254 / 288 / 323 | 544 / 720 / 908 / 911 |

- **Idle:** 0 bytes per second per node on the state channel, in every quiet window of every
  scenario (I5 checks it). Gossip's heartbeats are unchanged.
- **Catch-up** costs the map once (2% over the entries' own bytes), not once per peer: the box
  pulls from one peer at a time, and the whole session settles the others.
- **Repair** is bounded by what changed. In the crate's own example (three nodes, two on one
  side; `repair_costs_what_changed_and_a_new_node_gets_the_map_once`):

  | Map | Changed on each side | Repair bytes (whole mesh) | Asks / answers |
  |---|---|---|---|
  | 2,000 | 30 | 42,090 | 31 kB / 10 kB |
  | 2,000 | 300 | 265,815 | 180 kB / 85 kB |
  | 20,000 | 30 | 58,942 | 47 kB / 11 kB |
  | 20,000 | 300 | 390,453 | 297 kB / 93 kB |

  Ten times the changes cost about seven times the bytes; ten times the map, one more level of
  the tree (about 1.4 to 1.5 times). Per changed key and per pull that is about 200 to 300
  bytes: a summary (72), the entry (about 90 here), and the split items on the way down. In
  `index-at-size` five nodes each pull the other side's changes: 723 kB for 650 keys, against
  a map of 1.8 MB. The asks dominate: a node pulling also walks into branches where only it
  changed something, since it cannot tell those from the others by digest alone.
- **Memory** per entry, counted from the types: the entry (key and value on the heap, the
  version, 88 bytes), its cached entry hash (32), its key hash as the map key (32), and the
  B-tree's slack, about 220 bytes plus the key and value with the allocator's rounding: about
  300 bytes for an index entry, 30 MB for 100,000. Fixed per replica: 273 cached digests
  (11 kB). Not optimised: the entry could be kept as its encoding (one allocation) and the
  entry hash recomputed when it is replaced.
- **Speed:** a run of `index-at-size` (five nodes, 20,000 entries each) takes 1.9 s; 10,000
  RNG seeds spread over the 25 scenarios take 23 to 26 s on 24 threads (8.9 s for the 20 gossip
  scenarios before).

## Mutation check

As in ADR 0007: each mutation a one-line edit to `bramble-state`, run over the whole matrix (25
scenarios) at RNG seeds 0..100 each, then reverted. "First caught" is the first seed at which
a scenario failed.

| | Mutation | Caught by | Where | First caught |
|---|---|---|---|---|
| S1 | Merge order broken: an entry beats another if it is *less* | I9 (connected, quiet members hold different maps) | the four scenarios that write a key more than once: `setting-on-both-sides`, `facts-follow-the-box`, `index-at-size`, `map-in-rough-weather`; every seed | seed 0 |
| S2 | A changed entry is not stored | I11 (a change without a store in the same call) | all five state scenarios, every seed | seed 0, at the first write |
| S3 | Owned keys accepted from any writer (both checks: on receipt and on a local write) | I12 (`n1 holds n3's capacity written by n1`) | `facts-follow-the-box` (the box that writes another's facts), every seed | seed 0 |
| S4 | Repair never starts: no session | I9 | all five state scenarios, every seed | seed 0 |
| S5 | The logical clock does not move past what a node takes in | I10 (`n1 wrote w/3 at 3@…, no later than the 501@… it already held`) | the three scenarios in which a node writes a key another wrote first: `index-at-size` and `map-in-rough-weather` every seed, `setting-on-both-sides` 89 of 100. Also the law `a_write_is_read_back_or_later` | seed 0 |
| S6 | Pushes go to every linked peer, members or not | I13 (`n0 sent a push ×697 to n4, but n4 is no member`) | `new-box-catches-up` (the only scenario with a linked non-member during a write), every seed | seed 0 |
| S7 | A root that asks for a reply gets none | I9 (the new box holds nothing, 9 s after the members went quiet) | `new-box-catches-up`, 3 of 100 seeds | seed 4 |

S5 first went uncaught: with the clock frozen, a node's write could carry a lower version than
one it had already taken in, so it lost silently, everywhere at once; the maps still agreed and
every node still read back a version at least as late as the one it was acknowledged. Nothing
checked that a write is *later than what its writer had seen*, which is the rule that makes
last-writer-wins mean what consumers expect. I10 now checks it from outside on every write (the
host notes the versions the node holds for the keys before the call). S7 is the race found
earlier (`new-box-catches-up` seed 4); it needs a joining box's view of itself to lag its
peers' view of it, which three seeds in a hundred produce. S3 and S6 are caught by one scenario
each because honest nodes rarely do what they forbid; the crate's laws cover them directly
(`an_owned_key_is_its_owners_alone`, `non_members_change_nothing_and_get_nothing`).

## Findings

**`map-in-rough-weather` seed 7798: the simulator's host, not the map** (found once the matrix
grew to 46 scenarios and the 10,000-seed spread reached it; it failed on earlier revisions too).
I9 failed 9.5 s after the weather stopped: n0 and n1 each held 516 keys and differed on 15
owned `seen` keys, newer on n0 for some and on n1 for others. The trace shows why. n0 booted
after a crash at 85.9 s; its host handed the replica the members while the boot's gossip write
was still in progress, so the input waited in the node's queue; n0 went to sleep 1 ms later, and
going to sleep dropped every queued input except the store's and the map's writes. The host
still noted the members as handed over, so it never sent them again. A replica that does not
count itself a member takes no part (above), so n0 sent nothing on the state channel for the
rest of the run: no root at any link-up, no session, while every other node agreed on one
digest. No rule of the map was broken; the map met its bound everywhere it was told its members.

Fixed in the simulator: a sleeping box keeps the members it is owed, as it keeps writes. A check
beside I9 now says what was broken: every 100 ms, a running node whose host owes it nothing has
handed its replica the members its grant set resolves to. Without the fix it fails seed 7798 at
89.7 s, 70 ms after n0 wakes. The I9 message now names the first keys two maps differ on and what
each holds. The node component hands its replica the members in the same call that resolves
them, with no queue to lose them from. After the fix `map-in-rough-weather` passes seeds 0 to
20,000.

## What stronger guarantees would need

This is a first cut: a write is acknowledged when it is on the writer's disk, and spreads from
there. Two things it does not give, for later work:

- **A write acknowledged only when it is safe on several nodes.** Today a write acknowledged on
  a box that dies before any peer heard it is lost (I11 holds only for writes that were spread
  or whose writer survives). To acknowledge only when `k` members hold it, the writer would wait
  for `k − 1` of them to say so: an acknowledgement message per entry (or per batch), a
  timeout, and a reply that may be "not yet safe" when fewer than `k − 1` are reachable, which
  on a split is the normal case on the small side. The machine already knows which peers hold
  what (their digests), but not per entry; it would need a per-write acknowledgement. The
  store's "at least two copies" rung will need exactly this, for objects if not for the index.
- **Writes that need agreement.** Last writer wins cannot express "only if nobody else did"
  (a `cas` on the index, an app that must run on at most one box). That needs a value every
  member agrees on before it counts: a phased commit among a quorum of members, which a split
  can block, or a lease held by one node. It does not fit a map that must work on both sides of
  a split, so it would be a separate primitive (PLAN's `cas`) beside this one, not a mode of it.
