# 0010. Shared state on the node: a second consumer, a store sized for it, a queue per channel

Status: accepted for the "node on the fabric" rung, the shared map's part (`PLAN.md`, "The
store and app ladder"). Builds on 0008 (the node, its consumers and links) and 0009 (the
replica and what it needs from its host); amends 0008 where marked there.

## Context

`bramble-state`'s replica runs beside every gossip machine in `bramble-sim`. This rung puts it
in the node component, as the framework's second consumer, so that boxes on wasmnet share a map
over real frames, and measures what that costs on the fabric. The framework had a consumer seam
shaped by one consumer; the replica is heavier on every axis: 2^20 records against gossip's
one, bursts of frames against a heartbeat a second, a member set it must be handed, owned keys
that need node facts to mean anything.

## Decisions

### A consumer plugs in, now twice

```text
 bramble-node
 ┌────────────────────────────────────────────────────────────────────┐
 │ host loop (Host)                                                    │
 │   consumer: gossip  channel 1  gossip/  claim invite join           │
 │   consumer: state   channel 2  state/   put delete get map fill     │
 │        ▲ members, from gossip's grant set, at boot and on change    │
 │ links: one connection per peer; a queue per channel per connection  │
 │ state store: bramble:node/state (byte keys, batched writes, pages)  │
 └────────────────────────────────────────────────────────────────────┘
```

A consumer (`components/bramble-node/src/consumer.rs`) is a value with a **channel**, a
**store prefix** and **command words**. It hears `link_up`, `link_down`, its channel's messages,
its commands (already split into words) and `tick` at its deadline, and answers with
`Request`s: `Send`, `Close`, `Store { key, value }`, `Forget(key)`, `Print(line)`. The host
finds a consumer by channel (one array in `Host::consumer`) and by first word (`Host::line`).
Adding a third is a type, a channel, a prefix, its words and one more element of that array.

What the second consumer changed in the seam:

- **Records by key.** Gossip persisted one blob under a fixed name; the replica stores and
  forgets entries by their own keys. `Persist { key: &'static str }` became `Store` and `Forget`
  with byte keys under the consumer's prefix.
- **Commands belong to consumers.** Lines are routed by their first word, as 0008 suggested;
  an unknown word gets `command-error` naming every command.
- **What crosses between consumers goes through the host.** The replica must be told the
  members. The host compares the grant set's digest after every call it serves (the end of
  `serve`) and, when it changed or at boot, hands the shared map `Members(...)` before anything
  else happens: the same rule `bramble-sim` keeps. No consumer holds another. *(Amended by
  0012: the special case is gone; gossip tells the members as a note, and every exchange
  between consumers is a note the host delivers in a fixed order.)*
- **Stores are batched, then sends.** Consecutive `Store` and `Forget` requests are written
  together (in writes of at most the store's per-call limits) before the first request that is
  not a write. Both machines put their stores first in a call's outputs, so every store is
  durable before any send of the same call: the contract of 0009 ("Persistence") holds by
  construction, as gossip's did.

**Who takes part.** The replica is booted at every start from the store's `state/` records, and
told the members like any input. A node that does not count itself a member has a replica that
ignores every peer (the replica's own rule) and a consumer that refuses writes (`refused=not a
member`); nothing can be written into it, so its map is empty. Its first `Members` that holds
itself makes it a member: it writes its facts and takes part.

### The state store, sized for the map

`bramble:node/state` (`wit/node.wit`) is now:

| function | does | limits per call |
|---|---|---|
| `get(key)` | one value | key ≤ 1,024 bytes |
| `write(changes)` | `set(entry)` and `delete(key)` in order, **all or none**, durable on return | ≤ 4,096 changes, ≤ 8 MiB of keys and values; key ≤ 1,024, value ≤ 1 MiB |
| `scan(prefix, after, limit)` | records under `prefix` after `after`, ascending | ≤ `limit` (1 to 4,096) records and ≤ 8 MiB, at least one if any remain; an empty page ends it |

Errors: `too-large` (this call is over a limit), `full` (the host has no room; nothing
changed), `failed(string)`. How many records a store holds is the host's to say; the
simulator's disk holds 2^21 (gossip's record and a map at its bound of 2^20 keys, with room).
Keys are bytes, not strings: the map's keys are bytes, owned keys begin with `0x00`, and the
store's objects will be named by hashes. A box serving it from a directory encodes keys into
file names itself, or keeps a database file.

Booting 100,000 records is 25 pages; gossip's record is `gossip/stored` as before, read with
`get` and written with a one-change `write`.

**A batch write: needed, but not for the replica's sake.** The replica needs no atomicity across
records: each record stands alone, and a call's sends wait for all its stores. Against a crash
in the middle of a large write (a `fill` of 10,000 keys is three store calls): the records
written so far survive, the rest do not, and no peer saw any of them (the sends had not gone
out). After the restart the clock is the greatest stored counter, so the lost tail's versions
are used again, harmlessly, and the surviving head spreads as ordinary entries. The owner never
got a reply, so the write is not acknowledged; the map holds part of an unacknowledged write,
which the owner repeats. That is exactly 0009's contract: "No batch atomicity". The replica's
"all or none" for `Input::Write` therefore means what the node answers, not what survives a
crash across store calls.

The batch is there for two other reasons. **Cost on a real disk:** one `fsync` per call, not per
record; 10,000 single writes at a millisecond each would be ten seconds. **Small writes become
whole:** every write of up to 4,096 records (every `put`, `delete`, a facts record, an answer of
at most 64 KiB of entries) is all or none across a crash too. Not chosen: unbounded atomic
batches (a 2^20-key write would need a store that stages gigabytes), and single-record `set`
kept beside `write` (two ways to say one thing).

### A queue per channel, and what a full queue means

Before, each connection had one queue of 64 frames in the glue, and a full queue closed the
connection: a consumer that sent a burst (a write of 50,000 keys is 75 frames of 64 KiB to every
peer) took the link down for every consumer. Now (`host.rs`, "Queues"):

- **One queue per channel per connection, at most 1 MiB each** (a frame always fits an empty
  queue). The host keeps them, not the glue, so the scheduling is tested natively.
- **A window of two frames.** The host hands the glue at most two frames of a connection that the
  glue has not reported written (`Host::sent`, from the writer task after each `send_msg`).
  When there is room it takes the control channel's next frame, otherwise the next consumer
  channel in turn, one frame each. A consumer that queued a megabyte delays another's frame by
  at most one frame of its own (64 KiB) plus the two in the window.
- **A full queue resets that channel on that link.** The frame that does not fit is dropped; the
  consumer hears `link_down` at once; the host appends a `reset` control message (`0x04`,
  channel) to that channel's queue, behind everything already in it, and drops whatever else
  the consumer sends that peer meanwhile. When the reset message is handed over, the consumer
  hears `link_up`. The far end, on receiving it, gives its consumer `link_down` and `link_up`.
  Both machines already handle a link that went down and came back: the replica announces its
  root (asking for one back) and repairs what the dropped pushes carried; gossip re-hellos. The
  connection stays up and other channels never notice. A full control queue (a peer that reads
  nothing while pings pile up) closes the connection, as before.
- The `reset` message is new on the wire, so the link version is now 2 (`link.rs`).

What a consumer is told, plainly: **nothing about queues.** Sends never block and never fail;
a consumer sees a link go down and come up, which is a situation every machine must handle
anyway. Not chosen: telling the consumer "dropped" (the replica would need a new input and a
rule for every message kind, and a dropped root would leave two maps apart until the next
change); pacing inside the consumer (each would keep its own backlog, a queue by another name);
an unbounded queue (a peer that reads slowly would make this node hold any amount).

The receive side is not bounded in code. Each connection's reader task hands frames to the host
loop through an unbounded channel; both run on the component's one thread, and the loop takes
everything queued before it yields, so what can wait is what readers read while the loop was
parked: in practice what the sockets and their 64 KiB pipes held. A bounded channel per
connection, with the reader waiting on it (and TCP pushing back), is the fix; open. *(Amended
by 0012: done, four frames per connection.)*

**Shown natively** (`host/tests.rs`, `a_full_queue_resets_only_its_channel_and_heartbeats_flow`):
three boxes on a network of 100 bytes per ms (1 MiB takes 10 s to cross), one writes 30,000 keys
(2.9 MB to each peer). Its two state queues reset; both peers see the remote reset; no box
prints a single health change, no link goes down, and the maps end equal at 30,003 keys. With
the round-robin replaced by "state first" (a one-line mutation) the same test fails: box 1's
health changes, because heartbeats wait behind ten seconds of state.

### Commands, events and the text of keys and values

| command | reply |
|---|---|
| `put <key> <value>` | `reply command=put version=<n> writer=<id>`, or `refused=<why>` |
| `delete <key>` | `reply command=delete version=… writer=…` |
| `fill <prefix> <from> <count> <value>` | `reply command=fill keys=<count> first=<n> last=<n>`: `count` keys, the prefix and six-digit numbers, in one write (as `bramble-sim`'s `Fill`) |
| `get <key>` | `reply command=get key=… version=… writer=… value=…`, or `deleted=yes`, or `absent=yes` |
| `map` | `reply command=map digest=<hex> count=<n> member=<yes/no>` |
| `stats` (host), `memory` (glue) | per-channel counters; the component's linear memory |

Every key whose entry changes prints `changed key=… version=… writer=…` (and `deleted=yes`),
once per key, local writes and peers' alike. A node's facts write prints `reply
command=facts …`. Queue resets print `channel-reset peer=… channel=… side=local|remote`.

**Byte text** (`text.rs`) is one form for keys and values: bytes `!` to `~` as themselves except
`%`, `"`, `\` and `@`; every other byte `%XX` (upper-case hex); the empty string `""`. An owned
key is `@`, the owner's id in 64 lower-case hex digits, `/`, and the name: `@3b…c1/facts`.
Canonical: one text per byte string, and only that text parses, so a key printed can be pasted
back and a key typed twice is one key. It never holds a space or a backslash, so event lines
carry it unescaped. Not chosen: hex everywhere (unreadable and twice as long for the common
printable key), base64 (unreadable; `/` and `+` collide with keys that are paths), quoting
(event lines already escape with `\x`, and quotes would need spaces inside one word).

### Node facts, and where their encoding lives

Each box writes one record under its owned key `facts` (`0x00`, its node id, `facts`), the
first use of owned keys:

```text
 facts = version (u8, 1) · flags (u8; bit 0 intermittent, others zero) · count (u8) · field × count
 field = tag (u8, strictly ascending) · length (u16, big-endian) · bytes
```

Version 1 defines no field; tags are kept for capacity and labels. A reader keeps fields it
does not know, as bytes, so a box written by a later version is still read. Canonical, at most
4 KiB, golden vectors in the crate. The encoding lives in **`components/bramble-facts`**, a
`no_std` crate the node uses to write it and the store and reconciler components will use to
read every box's (`Facts::decode`, `owner_of(key)`). Not in `bramble-state`: the map does not
know its consumers (0009). Not separate owned keys per fact (`capacity`, `labels`, as the
simulator's script writes them): one record is one version, read whole, and grows by tags.

`intermittent` comes from the node's config (`app.bramble-node.intermittent`, `yes` or `no`,
default `no`). The node writes its facts when it first counts itself a member, if the map does
not already hold exactly those bytes: a box that restarts with the same config writes nothing,
so its facts survive from its disk, which *facts follow the box* shows.

### Scenarios on wasmnet

`script.rs` now plays `Put`, `Delete` and `Fill` as command lines (an owned key waits for its
owner's node id), `Measure` as a mark and a `stats` on every box, and asks every box that is on
for `stats` and `memory` a millisecond before the end. `Run::maps` reads each box's map back
from its disk by booting a `Replica` on the records, so the checks use the crate's own reading.
Each scenario runs at RNG seeds 1 and 2, twice per seed: identical journals, captures, disks.

| Scenario | What it shows (seeds 1 and 2) |
|---|---|
| `setting-on-both-sides` (6 boxes) | Before the heal the right half has never printed `left/only`; after it, every box's disk holds the same map: six facts records and four shared keys, `site/mode=turbo`, `site/replicas=3`, `left/only=l`, `right/only=r` |
| `facts-follow-the-box` (5) | 16 keys on every box: five facts records (each decodes, one per box id) and the script's `capacity`/`labels`/`intermittent` keys under their owners' prefixes; n1's write of n3's capacity is refused; n1, stopped at 5 s and started at 8 s, boots with `stored=yes entries=15` and writes no facts again. The script's crash during a write is dropped (wasmnet cannot stop a device at a call, 0008 gap 3) |
| `new-box-catches-up-2000` (5) | the fifth box ends holding all 2,005 keys, 80 ms (seed 1) and 63 ms (seed 2) of virtual time after the join |
| the node scenarios of 0008 | unchanged and green; each disk now also holds the map, which holds exactly every box's facts, the same on every box |

### The cross-level check for the map

`setting-on-both-sides` is played in both simulators. Its shared keys and values on wasmnet are
added to the scenario as `Value` expectations, and `bramble-sim` must pass the run with them:
every node there reads the same value for every key. The keys `bramble-sim`'s trace shows
changing must be exactly wasmnet's shared keys. **Result:** at seeds 1 and 2, the same four
shared keys with the same values on all six nodes in both simulators. The winners do not depend
on node ids here: the facts written at join raise every counter by one on wasmnet, so the
counters differ from `bramble-sim`'s by a constant and order the same way. Node facts are the
component's own and are not compared; digests cannot be (node ids differ).

## Measurements: a new box catches up, on the fabric

`scenarios/tests/fabric.rs` (`cargo test -p bramble-scenarios --test fabric -- --ignored
--nocapture`), on `bramble-sim`'s `new-box-catches-up` with the fill set to 1,000 and 10,000
entries: four boxes hold the map, a fifth joins at 14.1 s. Five boxes on one switch, 500 µs per
link each way (so 1 ms between two boxes, 2 ms round trip), the components built for release,
the host test built for release. RNG seeds 1 and 2.

**Method.** The script is played once plainly. The **window** runs from the owner's join (the
script's `Measure`) to the last `changed` line any box printed. The run is then played again
stopping at the end of every virtual instant in the window to read each device's fuel
(`run_stoppable`); its journal must equal the plain run's, and did. Measured:

- *virtual ms*: the window's length;
- *wire*: Ethernet frames and bytes the boxes transmitted in the window, from the pcap captures:
  outbound frames at each box's own NIC, so each once (all traffic: state, gossip, TCP acks);
- *state*: frames and bytes of the state channel, the sum over boxes of the node's own
  `stats` counters between the `stats` at the join and the one at the end (the map sends
  nothing once it agrees); `bramble-sim` measures the same quantity;
- *fuel*: per box in the window, from wasmnet's meter; the peak of one box in one instant only
  as bounds (gap 9);
- *memory*: each box's own linear memory at the end (`memory.size`, from inside), not the
  netstack's;
- *wall*: the plain run, the whole 45 s scenario of five boxes, on the development machine.

| | 1,000 entries, seed 1 / 2 | 10,000 entries, seed 1 / 2 |
|---|---|---|
| virtual time to catch up (wasmnet) | 68 / 49 ms | 170 / 151 ms |
| virtual time (`bramble-sim`, 1–20 ms links) | 181 / 211 ms | 498 / 852 ms |
| state frames, bytes (wasmnet) | 127 / 107 frames; 103,086 / 101,561 B | 213 / 205; 967,187 / 966,354 B |
| state messages, bytes (`bramble-sim`) | 56 / 54; 97,818 / 97,635 B | 170 / 183; 961,458 / 962,322 B |
| on the wire, all traffic | 265 / 236 frames; 127,078 / 123,159 B | 1,203 / 1,187; 1,043,927 / 1,041,548 B |
| fuel of the new box in the window | 157 / 143 million | 818 / 815 million |
| fuel of each other box in the window | 11 to 19 million | 14 to 60 million |
| one box in one instant (bounds) | 28 to 56 million | 28 to 56 million |
| fuel per box, whole 45 s run | 225 to 265 million | 861 to 980 million |
| linear memory: the new box; the filler; the others | 2.3; 3.1; 2.3 MB | 5.0; 13.9; 4.6 to 4.9 MB |
| wall time of the whole run | 0.4 / 0.2 s | 0.6 / 0.6 s |

**What was measured and what is inferred.**

- *Bytes are the replica's, not the fabric's.* The state channel carried 0.4% (10,000) to 5%
  (1,000) more than `bramble-sim` counts for the same script, all of it inferred to be the node
  facts (the new box writes its own, pushes it, and every box announces its changed root),
  which `bramble-sim`'s nodes do not write. That also explains about forty more messages. The
  wire carried 8% more than the state channel at 10,000 entries (Ethernet, IP and TCP headers,
  acks, heartbeats and the join itself), 23% at 1,000.
- *Virtual time is round trips, not bytes* (gap 8). wasmnet links have no rate, and computing
  takes no virtual time. 967 kB crossed in 151 to 170 ms: about 6 MB/s of virtual time, or
  about 11 ms per 64 KiB answer, five to six round trips each. Inferred, not measured: that is
  the netstack's TCP window at a 2 ms round trip, not anything a home network would show. The
  catch-up is faster than in `bramble-sim` only because wasmnet's latency is 1 ms between boxes
  against 1 to 20 ms there.
- *Fuel per entry.* The new box spent about 74,000 units of fuel per entry it took in
  (marginal, from 1,000 to 10,000): decoding, two SHA-256 hashes, a store record, a `changed`
  line, and the TCP and framing under it. The peak in one instant is bounded by one answer of
  64 KiB (about 700 entries at 74,000 is 52 million, inside the measured 28 to 56 million) and
  does not grow with the map. That is about wasmnet's default budget of 50 million: the node
  needs the raised budget (0008) for this as well as for signatures. Not measured: the filler's
  instant, which writes 10,000 entries at once and lies outside the window; its whole-run fuel
  is 70 to 120 million above the others'.
- *Memory.* About 260 bytes of linear memory per entry held (2.3 MB at 1,000, 4.6 MB at
  10,000), as 0009 estimated from the types. The filler's 13.9 MB is the peak of building one
  write of 10,000 entries and all its outputs at once; wasm memory does not shrink.
- *Wall time is the real cost of the simulator.* The whole run, five boxes for 45 s of virtual
  time with a 10,000-entry map, took 0.6 s.

**What it suggests for moving object bytes.** At this fabric's speed in virtual time (about
6 MB/s per stream at a 2 ms round trip, by inference) a 100 MB object is some seventeen seconds
of virtual time per copy; the real figure on a home network depends on what gap 8 would let us
model. In computation, the replica's cost is per entry and per message, not per byte: fuel per
64 KiB frame of entries is about 50 million, so for object bytes, which need no hashing per
entry, the cost per frame will be the TCP and framing alone, to be measured with the store. The
per-instant budget is the first limit: a consumer that handles more than a few frames in one
instant needs the budget raised, or must spread its work over instants, as the replica's
one-ask-at-a-time sessions already do.

## Gaps in public wasmnet

Each concrete enough for an issue upstream; 0008's list still holds (gap 4 is sharpened here).

8. **Links have no rate.** A link has latency and an MTU, nothing else: a frame of any size
   crosses in the same virtual time, and a TCP stream moves as fast as its windows and round
   trips allow. So virtual time cannot show what a large transfer costs on a home network, and
   the queues above could not be tested on wasmnet (their test runs on the host's own
   in-memory network, which has a rate). Ask: a bandwidth per link (a serialisation delay per
   byte, and a transmit queue with a bound and drops), as `bramble-sim` has latency and
   jitter.
9. **Fuel is counted a poll late, so no peak per instant can be read from outside.** A device's
   fuel is added to its meter at its next poll, which may be at the next instant; sampling
   `costs()` at every instant boundary (with `run_stoppable`, which works and keeps runs
   byte-identical) therefore gives only bounds on the most a device spent in one instant (half
   the largest sample, and the largest two consecutive samples). Ask (sharpening 0008 gap 4):
   `DeviceCost::peak_fuel_per_instant`, and the instant of that peak.
10. **No memory figure.** `DeviceCost` has fuel, calls and polls but not a device's memory; the
    node reports its own linear memory (`memory`, from `memory.size`), but the netstack's
    instance in the same composed device is invisible. Ask: linear memory (current and peak)
    per device, summed over its instances, in `DeviceCost`.
11. **A pcap per link records each frame twice.** Both NICs of a link record what they saw, each
    with a direction flag. That is right for Wireshark, but counting bytes on the wire needs the
    flag and the sender's MAC; `LinkStats` has per-direction totals but only for the whole
    run. Ask: `LinkStats` at a point in time (or per interval), so a window's traffic needs no
    capture parsing; and re-export `wasmnet_wire::Direction` beside `wasmnet_host::pcap`,
    whose `Packet::direction` has that type (the measurement compares its debug text).

## What the store will need next

The store slice moves objects: whole files by content address, at least two copies. What this
rung shows it will need: *(Amended by 0012, which took (b), chunks the store paces itself:
two fetches in flight per link, so its queue holds one frame at most; and a separate place
for object bytes, `bramble:node/objects`, simpler than proposed here: whole objects of at most
16 MiB kept in one call, read by range, no streamed writes and no records committed with
them. Priorities between channels and pacing that sees the link are not needed yet.)*

**From links.**

- **Streams, or chunking, for objects larger than a frame.** A frame carries at most 64 KiB, and
  a channel's queue holds 1 MiB; an object of 100 MB is 1,600 frames. Sent as messages on a
  channel it would reset the channel sixteen times over, and every reset costs a repair. Two
  ways: (a) a **stream per transfer**, opened by a consumer to one peer, with its own flow
  control (the glue's window per stream, the host reporting progress) and no queue bound
  beyond the window, as `PLAN.md` lists under "What the framework lacks"; or (b) **chunks the
  store paces itself**: request a range, get one frame, ask for the next, so at most a few
  chunks are in flight per peer and the queue never fills. (b) works on today's links and
  keeps one queue per consumer; (a) is what karyon's links will offer once they are real, and
  what a browser tab (WebTransport) offers too. Recommendation: (b) for the store slice, with
  the chunk request carrying an offset, so it maps onto (a) later.
- **Pacing that sees the link.** The window of two frames is the only signal of a slow peer. A
  store that moves bytes wants to know how fast a link drains (bytes written per second, from
  `sent`), to choose which replica to fetch from and how many chunks to keep in flight. The
  host can expose that per peer without the consumer seeing frames.
- **A priority between consumers.** Turns are equal today: a heartbeat waits behind at most one
  64 KiB frame. With object chunks on the same link, gossip and the map should go first, then
  the store; a weight per channel in the round is enough.
- **Bandwidth in the simulator** (gap 8), or the store's measures in virtual time will say
  nothing about a home network.

**From the state store.**

- **Large values elsewhere.** `bramble:node/state` is a store of small records (1 MiB values,
  8 MiB per call, a page read whole into memory). Object bytes do not belong in it: a 100 MB
  object would be a hundred records, and a scan of the store's prefix would page through
  them. The store needs **a separate place for object bytes**: an interface for blobs by
  content hash with streamed reads and writes (`open`, `read(offset, len)`, `write` that
  appends and `commit` that names the blob by its hash, `delete`), served from a directory on a
  real box and from memory in the simulator, with its own capacity (`full`). The index (object
  key to hash) stays in the shared map, and the record of which blobs a box holds stays in the
  state store.
- **Writes that survive together, sized for the index.** The batched `write` is all or none up
  to 4,096 records; the index's bulk updates (a directory taken in) are larger. Since every
  index record stands alone, that is enough (see "A batch write"), but the store's own records
  (a blob is held, a blob's refcount) will want a write that covers the blob's commit and its
  record at once: a blob interface whose `commit` takes the records to write with it.
- **Room and limits stated by the host.** `full` is the only signal today. The store will place
  copies by capacity, which is a node fact; the state store and the blob store should say how
  much room they have (`stat`), so the node can write it into its facts.

## Departures from the brief

- **Commands also include `fill`** (one write of many keys, as `bramble-sim`'s `Fill`), `stats`
  (the host's counters) and `memory` (answered by the glue, which alone sees the component's
  memory). The digest and count are `map`.
- **The queues are in the host, not the glue.** The brief put the queue in the link; the host
  keeps it so the scheduling and the resets are tested natively, and the glue only holds the
  window of two frames.
- **The facts scenario drops its crash during a write** (wasmnet cannot stop a device at a
  call). The catch-up scenario that is replayed holds 2,000 entries; 1,000 and 10,000 are
  measured.
- **No change to the protocol crates.** `bramble-state` and `bramble-gossip` are unchanged;
  the node uses their public surfaces.
