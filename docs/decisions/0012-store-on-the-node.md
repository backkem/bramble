# 0012. The store on the node: a third consumer, notes between consumers, an object disk

Status: accepted for the "node on the fabric" rung, the store's part (`PLAN.md`, "The store
and app ladder"). Builds on 0008 (the node, its consumers and links), 0010 (shared state on the
node) and 0011 (the store's machine and what it needs from its host); amends 0008 and 0010
where marked there.

## Context

`bramble-store`'s machine runs beside every gossip machine and replica in `bramble-sim`
(0011). This rung puts it in the node component, as the framework's third consumer, so that
boxes on wasmnet keep objects on two boxes, read them from any box and survive a box being
lost, over real frames. It is the first consumer that depends on the other two: its members
and health come from gossip, its index and the avoid set from the shared map, and its index
writes go to the map and must be answered once durable. Until now the host handed one thing
across consumers itself (the members, from gossip to the map), by a special case in its loop.

## Decisions

### Consumers tell each other notes; the host delivers them in one order

```text
 bramble-node
 ┌────────────────────────────────────────────────────────────────────────┐
 │ host loop (Host): every note to every other consumer, in channel order │
 │   consumer: gossip   channel 1   gossip/   tells Members, Health       │
 │   consumer: state    channel 2   state/    tells Entries, Written      │
 │   consumer: store    channel 3   store/    tells Write                 │
 │ links: one connection per peer, a queue per channel, 4 frames received │
 │ state store: bramble:node/state       object disk: bramble:node/objects│
 └────────────────────────────────────────────────────────────────────────┘
```

A consumer asks the host to **tell** a note (`Request::Tell`); the host hands it to every
*other* consumer (`Consumer::hear`), which takes what it understands and ignores the rest. The
vocabulary is closed and small (`consumer.rs`):

| note | told by | means | heard by |
|---|---|---|---|
| `Members(ids)` | gossip | the members its grant set resolves to; at boot and after every call that changed the set | state, store |
| `Health(id, health)` | gossip | a member's health changed | store |
| `Entries(entries)` | state | entries of the shared map that changed in one call (every entry, once, at boot) | store |
| `Write { asker, request, change }` | any (the store) | write this change to the shared map | state |
| `Written { asker, request, written }` | state | the answer, told behind the write's records | the asker |

No consumer holds or names another; the store asks "the shared map" to write, not the state
consumer. The members, which the host used to compute and hand the map itself (0010), are now
gossip's note like any other: the special case is gone, and adding the third consumer needed no
arm in the host but one more element of its list of consumers. A consumer whose own disk fails
asks the node to stop (`Request::Fail`), as the host does when the state store fails.

**The order of one call's cross-consumer effects** (`host.rs`, "Cross-consumer effects"):

1. The call's requests are served first to last. Stores and forgets in a row are written
   together, durably, before the next request that is not a write; so a note told after a
   write, like a send, is delivered only once the write is durable.
2. A note goes to every other consumer in channel order (gossip, state, store) when the queue
   reaches it; what each hearer returns is appended to the end of the queue. Delivery is
   breadth first: a note is never delivered inside another consumer's call.
3. When the queue is empty the next link notice (a link down, a channel reset) is delivered,
   and its requests served the same way.

Within gossip's own requests the members come before the health changes of the same call, so
a member added and seen `up` at once is a member before its health is heard (the store
ignores health for nodes it does not count as members, and would otherwise see the new member
`down` until its next change).

A put, as the test `a_puts_effects_across_consumers_come_in_one_order_on_every_run` pins it:
the store keeps the bytes on its disk (in its own call, before returning) and tells `Write`;
the map writes `state/store/<key>`, durably, then tells `Written` and `Entries`; the store
hears `Written` (`Indexed`: its `stored` line joins the queue) and then `Entries` (its index
names the object, and it offers it to the holders); `stored` is printed after both. The same test runs the whole three-box exchange twice and
requires the same lines from every box.

Not chosen: consumers holding handles to each other (the map would be called from inside the
store's call, and the order of effects would depend on the call stack); a host that knows each
pairing (one arm per pair of consumers, which grows with every consumer); depth-first delivery
(a hearer's notes would overtake the requests of the call that told them).

### The object disk: `bramble:node/objects`, synchronous

A second interface beside `bramble:node/state` (`wit/node.wit`), because object bytes do not
belong in a store of small records (0010, "What the store will need next"):

| function | does | limits per call |
|---|---|---|
| `keep(hash, bytes)` | writes the object, replacing it; durable on return, whole or not at all | hash 32 bytes, object ≤ 16 MiB |
| `read(hash, offset, len)` | up to `len` bytes from `offset`; `none` if not held | len ≤ 16 MiB |
| `remove(hash)` | drops the object; dropping one not held is no error | |
| `held(after, limit)` | objects after `after` in hash order, with sizes; empty at the end | 1 to 4,096 |

Errors: `too-large`, `full` (nothing changed), `failed(string)`. The disk checks nothing: the
machine names objects by SHA-256 and checks every byte it reads. `drop` is spelled `remove` in
the interface because a method called `drop` reads as Rust's `Drop` on both sides of the
bindings.

**Synchronous**, as the state store: "a keep is durable before anything after it" is then a
matter of call order. The store consumer carries out keeps and drops inside its own call,
before it returns any request, and answers the machine's reads at once (`Loaded` in the same
call). The machine's read and answer are already separate (`Output::Read`, `Input::Loaded`), so
an asynchronous read needs no change to the machine; an asynchronous keep would need the
consumer to hold the call's later outputs until the keep is done, which the machine's output
order already allows. On a real box with a slow disk that is the change to make, and it is
the consumer's alone. A keep that fails (`full`) stops the node: the machine has no input
for it, and carrying on would send confirmations of a copy that is not there. A failed read is
"not held" (the machine fetches elsewhere); a failed drop is printed as an `error` line.

In the simulator the harness serves it as it serves the state store (`scenarios/src/disk.rs`):
the `Disks` network extension keeps both disks of a box under one handle, the same across a
stop and a start; a second host extension, `ObjectDisk`, links the interface. A box holds at
most 1 GiB of objects (`full` past it). `Disks::wipe` empties both disks of a box (a box lost
for good, or one that comes back empty) and `Disks::rot` changes a byte of every object; the
script driver uses them for `Destroy`, a restart under `BrokenDisk::Nothing`, and `Rot`.

### The store as a consumer

`components/bramble-node/src/objects.rs`: channel 3, the prefix `store/` in the state store
(unused: the index is in the map, the bytes on the object disk, and the machine keeps nothing
else, as 0011 decided). What 0011 says the machine needs from its host, and where it comes from:

| the machine needs | the node gives it |
|---|---|
| members | gossip's `Members` note |
| health, as gossip reports it | gossip's `Health` notes |
| the index: every changed `store/` entry, all at boot | the map's `Entries` notes (all entries once at boot), filtered to `store/` |
| the avoid set | the same notes: every `facts` record (`bramble-facts`) whose intermittent flag is set |
| index writes carried to the map, answered once durable | `Write` notes, answered by `Written` behind the map's records |
| link up and down, messages, ticks at its deadline | the host, as for every consumer |
| keeps durable before what follows; reads answered | its own object disk, inside its call |
| the objects held, at boot | `held`, page by page |

A node that does not count itself a member refuses object commands (`refused=not a member`).

### The receive side, bounded

0010 left the receive side unbounded. Now each connection's reader takes a ticket before it
reads the next frame, and the frame carries the ticket to the host loop, which drops it once
`Host::frame` has handled the frame (`inbound.rs`, a semaphore of four). While a connection's
four frames are unhandled its reader does not read: the connection's 64 KiB pipe fills, the
pump stops reading the socket, the netstack's receive buffer fills and TCP's window closes on
the sender. What waits for the host loop is at most 4 × 65,541 bytes per connection, with at
most 64 accepted connections and one per configured peer. The glue counts how often a reader
had to wait (`memory … receive-waits=`). The bound is tested natively (the reader waits once
four frames are out, and goes on when one is handled), and it engages on wasmnet too: in
*objects in bulk* every box's readers waited 7 to 13 times in the run. The reader task drains
what its pipe holds faster than the host loop is scheduled, so a burst of more than four frames
(a handshake and the first heartbeats, a megabyte of data answers) meets the bound, and the
runs stay byte-identical with it.

### Commands and events

| command | answer |
|---|---|
| `object-put <key> <bytes>` | `stored key=… hash=… size=…`, later `safe key=… hash=…`; or `reply command=object-put key=… refused=…` |
| `object-make <key> <size> <version>` | the same, for an object of `size` bytes (≤ 1 MiB): a SHA-256 stream over the key, the version (`u32`) and the size (`u64`), the bytes `bramble-sim` makes for `PutObject` |
| `object-get <key>` | `reply command=object-get key=… hash=… size=…`, or `absent=yes`, or `unavailable=<hash>` |
| `object-delete <key>` | `reply command=object-delete key=… deleted=yes`, or `absent=yes` |
| `objects` | `reply command=objects held=<n> bytes=<n>` |

Events: `replicated hash=…`, `dropped hash=…`, `unavailable hash=…`. Keys are byte text
(0010), the same form as the map's values: an object key is bytes, so it has no owned form. A
get prints the hash and size, never the bytes. `booted` gains `objects=<n>`; `stats` a fourth
line, `channel=store`.

### Scenarios on wasmnet

`scenarios/tests/objects.rs` plays `bramble-sim`'s store scripts with the driver of 0008 and
0010, which now plays `PutObject` (`object-make`, the same bytes), `GetObject`,
`DeleteObject`, `Destroy` (stop the device for good and wipe both disks, at the start of the
instant), `Rot`, and restarts under `BrokenDisk::Nothing` (wipe both disks, then start). Each
scenario runs at RNG seeds 1 and 2, twice per seed: identical journals, captures, keyed stores
and object disks. The whole file (five scenarios, twenty runs, up to 150 s of virtual time and
six boxes) takes about 29 s of wall time with the host harness built for debugging.

| Scenario | What it shows (seeds 1 and 2) |
|---|---|
| `pull-the-plug` (5 boxes) | n0 puts 30 small objects and two of 300 KiB and 1 MiB from 3.0 to 3.8 s: all `stored`, all `safe` by 3.86 / 3.85 s. n0 is destroyed at 15 s. Every one of the 32 objects reads correctly (hash and size) on n1 to n4 at 20 s, before any copy is remade, and again at 90 s. At the end n0's disks are empty and every object is on exactly two of the other four, intact: the stand-ins took n0's share (64 `replicated` lines on n1 to n4 in all). |
| `read-from-either` (5) | n1 puts 21 objects (one of 700 KiB), all `safe` before n2's object disk rots at 8 s. At 10 s every box reads every object correctly, n2 too, whose copies had rotted, and boxes that hold no copy: every object ends on two or three boxes. |
| `both-sides-of-a-split` (6) | Both halves store their own `notes/shared` while apart. After the heal at 25 s all six boxes read the same version at 40 s (`ed636205…`, at both seeds: the map's last writer wins the same way), and the halves' own keys read everywhere. At 140 s the losing version is on no disk (the grace period) and the winner on exactly two. |
| `a-wiped-box-comes-back` (5) | n3 crashes at 10 s and restarts at 14 s on wiped disks: `booted … stored=no objects=0` with a new node id. Invited again at 30 s it joins; it takes 32 / 27 copies. Every box reads the ten objects asked for at 100 s; every one of the 40 objects ends on two boxes or more. |
| `objects-in-bulk` (5, this file's own) | n0 puts four objects of 1 MiB and twenty of 64 KiB in one instant at 3 s: all `safe` by 3.138 / 3.126 s. No `channel-reset` and no `link-down` anywhere, and no box prints a health other than `up` after 3 s. The store channel's deepest queue is one frame (65,537 bytes) on the boxes that served data, about 100 bytes on the others: two fetches in flight per link never come near the 1 MiB queue. Every box's readers met the receive bound (7 to 13 waits). |
| the node and map scenarios of 0008 and 0010 | unchanged and green |

Natively (`host/tests.rs`, on the in-memory network): a put stored, safe and read from four
boxes (one holding no copy) and deleted; a box that is no member refusing object commands; the
order of one put's effects pinned and equal over two runs; four 1 MiB objects on a network of
100 bytes per ms (a megabyte takes ten seconds) moving with no channel reset, no health change
and the store's deepest queue under 256 KiB; and a box lost for good with its disks, whose six
objects read from the three others before and after the stand-ins remake their copies.

### The cross-level check

*Pull the plug* and *read from either* run in both simulators at each seed. `bramble-sim` must
pass the run (I14 to I18, and every scripted get `Found`), and from its trace the test takes the
keys reported `safe` before the loss (15 s; the rot at 8 s) and, per node, the objects its gets
returned (the hash's first four bytes, as the trace prints them, and the size). wasmnet must
give the same keys safe on the putting box before the loss, and per node the same set of
objects read. The objects are the same bytes in both (`object-make` makes what `bramble-sim`'s
`object_bytes` makes), so the hashes are comparable, unlike digests and node ids.

**Result:** at seeds 1 and 2, *pull the plug*: the same 32 keys safe before 15 s and on all five
nodes the same objects read, by hash and size; *read from either*: the same 21 keys safe before
8 s and the same objects read on all five nodes. What it does not compare: which boxes hold
which copies (placement ranks node ids, which differ between the two simulators) and timings
(`bramble-sim` has 1 to 20 ms links and write delays; wasmnet 1 ms between boxes and instant
disks).

## Measurements: object bytes on the fabric

`scenarios/tests/fabric.rs`, `objects_on_the_fabric` (`cargo test -p bramble-scenarios --test
fabric -- --ignored --nocapture`). Each case is a fresh mesh of five boxes, formed as the
store scenarios form it, with links of 500 µs each way (1 ms between two boxes); at 3 s n0 puts,
in one instant, one object of 64 KiB, one of 1 MiB, or 100 of 16 KiB. RNG seeds 1 and 2. The
components are built for release (`xtask build`); the host harness is a debug build (this rung
built nothing else for release), so wall times are not comparable with 0010's.

**Method**, as 0010's: the script is played once plainly; the **window** runs from the put to
the last `safe`, `replicated` or `dropped` line any box printed, after which the store sends
nothing more. It is played again sampling every device's fuel at the end of every virtual
instant in the window, and the journal must equal the plain run's (it did). Measured:
*stored to safe* (each object's `safe` minus its `stored`, on n0); *wire* (Ethernet frames and
bytes the boxes transmitted in the window, from the captures, each frame once, all traffic);
*store channel* (frames and bytes all boxes sent on channel 3, from their `stats`); *fuel* (per
box in the window, and bounds on one box's most in one instant, gap 9 of 0010); *memory* (each
box's own linear memory at the end); *wall* (the plain run).

| | one of 64 KiB, seed 1 / 2 | one of 1 MiB, seed 1 / 2 | 100 of 16 KiB, seed 1 / 2 |
|---|---|---|---|
| stored to safe, wasmnet (min / median / max) | 32 / 18 ms | 62 / 48 ms | 4 / 40 / 82 and 4 / 40 / 77 ms |
| stored to safe, `bramble-sim` (1–20 ms links) | 71 / 105 ms | 339 / 339 ms | 126 / 733 / 1,195 and 149 / 681 / 1,177 ms |
| window (to the last store event) | 32 / 18 ms | 62 / 48 ms | 86 / 82 ms |
| wire per byte stored (all traffic) | 2.20 / 1.12 | 2.13 / 1.06 | 1.75 / 1.73 |
| store channel per byte stored, wasmnet | 2.02 / 1.01 | 2.01 / 1.00 | 1.62 / 1.61 |
| store channel per byte stored, `bramble-sim` | 1.01 / 2.02 | 2.01 / 2.01 | 1.68 / 1.68 |
| frames on the wire; on the store channel | 184 / 105; 22 / 7 | 2,228 / 1,127; 82 / 37 | 2,913 / 2,884; 637 / 610 |
| fuel in the window: a fetching holder; n0; the others | 15.3 M; 7.1 / 3.5 M; 1.4 M | 206 M; 104 / 52 M; 1.4 M | 142 to 194 M per box, n0 161 to 163 M |
| one box in one instant (bounds) | 3.5 to 7.1 M | 40.7 to 81.4 M | 13.7 to 27.3 M |
| linear memory at the end, per box | 1.7 to 2.0 MB | 1.8 MB; 3.9 MB on a holder that fetched | 2.0 to 2.8 MB |
| wall time of the whole 20 s run | 0.5 / 0.1 s | 0.2 / 0.2 s | 0.3 / 0.3 s |

**What was measured and what is inferred.**

- *Bytes per byte stored are placement, plus 6 to 11% of headers on the wire.* With two copies, an object
  whose chosen boxes do not include n0 is fetched by both holders (2.0 on the store channel),
  one that does by the other alone (1.0): seed 1 placed both large objects away from n0, seed 2
  on it. The node ids differ between the simulators, so the same seed gives other placements
  there (`bramble-sim`'s 64 KiB object at seed 1 is the 1.0 case). A hundred objects average 1.6,
  as 40% of objects being on n0 predicts. Offers, statuses and fetches add 0.2 to 1% on the
  store channel; Ethernet, IP and TCP headers, acks and the heartbeats in the window add 5 to
  12% on the wire. Measured.
- *Virtual time is round trips, not bandwidth* (0010 gap 8). wasmnet links have no rate: 1 MiB
  reached two holders in 62 ms, about 16 data answers of 64 KiB each per holder, two in flight,
  so about 8 ms per round of two answers at a 2 ms round trip. Inferred: what bounds it is the
  netstack's TCP window and the store's two fetches per link, not anything a home network would
  show. `bramble-sim`'s 339 ms for the same object reflects its 1 to 20 ms links and write
  delays. The 100 small objects travel in few fetches (many pieces fit one answer), so their
  median `safe` is 40 ms on wasmnet against 700 ms in `bramble-sim`, whose writes take 1 to
  10 ms each.
- *Fuel per byte.* A holder that fetched 1 MiB spent about 206 million units in the window,
  about 196 per byte it took in: its netstack's TCP receive, the frame decode, the copy into the
  transfer, SHA-256 over the object, the keep across the component boundary. n0 spent 52 million
  (seed 2, one fetcher) to 104 million (seed 1, two) for making, hashing, keeping and serving
  it: about 50 million per copy served. Inferred from the totals, not profiled. The peak in one
  instant for a 1 MiB object, 41 to 81 million, is over wasmnet's default budget of 50 million;
  the boxes run with 4,000 million (0008), so this did not trap.
- *Memory.* A box that fetched a 1 MiB object ends at 3.9 MB of linear memory against 1.8 MB
  for one that did not: the transfer's buffer and the bytes handed to `keep`, at their peak (wasm
  memory does not shrink). About two copies of the largest object in flight; with objects of up
  to 16 MiB that is the first thing to watch. Measured at the end, inferred as the peak.
- *Wall time is small.* A 20 s run of five boxes moving 1 MiB took 0.2 s.
- *The map's traffic did not change.* 0010's catch-up measurement, run again on this build,
  gives the same virtual times, frames and bytes as 0010's table (68 / 49 and 170 / 151 ms;
  265 / 236 and 1,203 / 1,187 frames): the notes that replaced the host's members feed changed
  nothing on the wire.

## Gaps in public wasmnet

Each concrete enough for an issue upstream; the lists of 0008 and 0010 still hold (no rate on
links, gap 8, is what makes every virtual time above a count of round trips).

12. **No device that is gone for good.** A box lost with its disks is a device stopped and
    never started, and its disks wiped by the harness. `StopDevice` keeps it startable and in
    the topology, and nothing tells an extension that a device is gone. Ask: `Op::RemoveDevice`
    (or a `destroyed` flag on stop) that extensions hear in a hook, so they drop the device's
    state.
13. **No way to act at an instant from the embedder.** Wiping or rotting a disk is done between
    two `run_until` calls, at the nanosecond before the instant the script names, and is safe
    only because the device's stop is the first thing at that instant. An embedder that needs a
    change at a precise virtual time inside a run has only the transmit hook. Ask: an op that
    calls an embedder closure (or a network extension) at a `Placement`, ordered with the other
    ops of that instant.
14. **Captures hold every byte of every object, twice.** Both NICs of a link record each frame
    whole; a run that moves objects of megabytes keeps all of them in memory in its pcaps, and
    the harness copies every capture to compare replays. Ask (sharpening PLAN's "a cap or
    switch for frame recording"): a snap length per link, so headers are kept and payloads cut.
15. **Two host extensions share one device's state by convention.** `ObjectDisk` and
    `StateDisk` both put the same handle into the store in `init_device`; each checks whether
    the other did already. It works; the docs say nothing of extensions that cooperate on one
    device. Ask: a sentence in `runtime-and-extensions.md`, and an example.

The rest of the embedder surface carried a second interface with no change: a second host
extension, the same network extension, and `extension_mut` between runs.

## What an app will need

An app is another component (PLAN, "After v0: the layers"); it cannot call the store's
machine, which lives inside the node's component. Ways it could reach the store, with their
costs; none is designed here.

1. **An interface the node exports, composed into the same device.** The node exports a
   `bramble:store` interface (put, get, delete; the put returning `stored` and a future for
   `safe`), and an app is composed with it by `wac`, as the netstack is today. Costs: the app
   lives in the node's device, shares its fuel budget and fails with it; compositions are fixed
   at build time, so installing an app means building a device; the node's single loop must
   take calls from async exports (a channel from the export into the host loop, and the reply
   back), which is new glue but no new protocol.
2. **A standard interface over that seam.** The same, with the app importing `wasi:blobstore`
   or `wasi:keyvalue` and a small adapter component translating to `bramble:store`. Costs: the
   proposals are drafts and their semantics are not ours (containers, streaming writes of any
   size, no second acknowledgement, no last-writer-wins); the adapter must say what it cannot
   do (objects over 1 MiB, `safe`). Gains: apps written for wasmCloud-style hosts run as they
   are.
3. **A protocol on the fabric.** The app is its own device (PLAN: an app replica is a device
   on the fabric) and talks to its box's node over a socket on the virtual network: an HTTP
   subset (S3-like GET/PUT on keys) or a framed protocol of our own. Costs: a listener, a
   protocol and its encoding, and authorisation (which app may touch which keys) in the node;
   bytes cross the netstack twice more. Gains: apps start, stop and move independently of the
   node, and the same protocol reaches the store from another box or a browser tab.
4. **The embedding host relays.** A host extension serves an interface to app devices and
   passes requests to the node device. Costs: logic in the host, which `PLAN.md` keeps free of
   protocol logic; one relay per host (simulator, browser, `brambled`). Not recommended; listed
   because it is the shortest path in the simulator.

The first two share the seam and differ only in which interface the app sees; the third is
what the fabric's design points to. All of them need the store to say more than it does to an
owner on stdin: per-request completion (`stored`, `safe` or a timeout), and limits stated up
front (the 1 MiB cap, `full`).

## Open questions

- **`bramble-sim`'s object bytes depend on the word size.** Its `object_bytes` hashes the size
  as a `usize`, so eight bytes on a 64-bit host and four on 32-bit wasm. `object-make` uses a
  `u64`, which matches every native run and is what makes the cross-level hashes equal. A
  one-line change in `bramble-sim` (`u64::from(size)`) would make that true on every platform;
  not made here (`bramble-sim` was out of this rung's scope).
- **The avoid set has two sources.** The node reads it from every box's facts record
  (`bramble-facts`, the intermittent flag set from the box's config); `bramble-sim` from an
  owned key named `intermittent`. The scripts that use it (`a-sleeping-laptop`) cannot be played
  on wasmnet anyway (sleep), but the simulator should move to the facts record.
- **A keep that fails stops the node.** The machine has no input for "the disk is full". A
  `KeepFailed` input (the object is not held; tell no one) would let a full box go on serving
  reads and refuse puts.
- **The map's entries at boot are copied once.** The store learns the index by one note with
  every entry of the map; for a map near its bound of 2^20 keys that briefly doubles the map in
  memory. A consumer could instead declare the prefixes it hears (`store/`, the facts keys), and
  the map tell only those.

## Departures from the brief

- **`remove`, not `drop`,** in the interface (above).
- **Commands are `object-…`**: `put`, `get` and `delete` belong to the map already, and the
  host routes by the first word. A put of typed bytes (`object-put`) is limited by the
  1,024-byte command line; `object-make` makes objects up to 1 MiB for volume.
- **A box lost for good is a device stopped for ever with its disks wiped** (gap 12).
- **`objects-in-bulk`** is the scenario that shows the links under object traffic; it is
  defined in the test, not in `bramble-sim`'s matrix. The same is also shown natively on a slow
  network, where wasmnet (no rate) cannot show it.
- **Measurements with a debug host.** The components are release builds, as `xtask build`
  makes them; the host harness is not, because this rung built nothing else for release. Fuel,
  bytes and virtual times do not depend on it; wall times do.
- **No change to the protocol crates.** `bramble-store`, `bramble-state` and `bramble-gossip`
  are used through their public surfaces; `bramble-sim` is unchanged.
