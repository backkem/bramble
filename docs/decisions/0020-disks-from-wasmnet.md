# 0020. Disks from wasmnet: the node's contracts kept, an adapter in front

Status: accepted for the "disks from wasmnet" rung (`PLAN.md`). Builds on 0008 (the node's keyed
store, `bramble:node/state`) and 0012 (the object disk, `bramble:node/objects`). wasmnet is
pinned at revision `29a0b49`, which ships disks for devices (`wasmnet-disk`, its
`docs/design/disk.md`).

## Context

Until now a box's two disks were Bramble's own: `scenarios/src/disk.rs` held a map per box in
the host process and served `bramble:node/state` and `bramble:node/objects` from it as two
**host extensions** of wasmtime. That worked natively and nowhere else: a page does not serve
host extensions, so a node could not run in a tab without a second implementation of its disks
(`docs/wasmnet-needs.md`, the disk ask of 2026-11-25). Those disks also could not lose, tear or
crash inside a write, which M2 and M4 ask for, and which `bramble-sim` has played since its
first rungs (`CrashDuringWrite`).

wasmnet now gives a device disks: named, ordered maps from string keys to byte values that
belong to the device and survive a stop, a crash and a start, served through
`wasi:keyvalue@0.2.0-draft2` and `wasmnet:keyvalue-ext@0.1.0` on both of its backends, with a
quota per disk, a durability per disk, faults as operator events, and canonical images.

## Decision

### The node keeps its contracts; a component maps them onto two disks

`bramble:node/state` and `bramble:node/objects` keep their shape, and `bramble-node` does not
change an import. A new system component, `components/bramble-disk`, exports both and imports
`wasi:keyvalue/store` and `wasmnet:keyvalue-ext/ordered` (world `bramble:node/disk-adapter`).
It is composed in front of the node in `compositions/bramble-node.wac`, beside `bramble-fabric`,
and is the only part of a box that names the disk interfaces, as `bramble-fabric` is for
`wasmnet:infra`.

```text
  node-bramble-node = netstack + bramble-disk + bramble-fabric + bramble-node
                                   │ exports bramble:node/state, bramble:node/objects
                                   │ imports wasi:keyvalue/store, wasmnet:keyvalue-ext/ordered
                                   ▼
          host: wasmnet_disk::DiskAdapter (wasmtime), Disks (the network's disks)
          disks of the box:  state (each-call, 256 MiB)   objects (each-call, 1 GiB)
```

One call each way, after the pattern of wasmnet's `components/store-adapter` (copied, not
depended on):

| The node's call | The disk's call |
|---|---|
| `state.get` | `bucket.get` on `state` |
| `state.write` | `ordered.write` on `state`: all or none |
| `state.scan` | `ordered.scan` on `state`, with values |
| `objects.keep` | `ordered.write` of one set on `objects`, for a typed `full` |
| `objects.read` | `ordered.get-range` on `objects` |
| `objects.remove` | `ordered.write` of one delete on `objects` |
| `objects.held` | `ordered.scan` on `objects`, without values |

The adapter imports only what it calls: not `batch` (it has no use for `get-many`), not
`durable` (below).

### Keys: Latin-1

The disks take string keys and sort them by their UTF-8 bytes; the node's keys are bytes. A byte
key becomes a string by **Latin-1**: each byte as the code point of the same number
(`bramble_disk::encode_key`). UTF-8 orders code points as their numbers and is a prefix code,
so the encoding keeps the order of keys and their prefixes (a property test says so): a scan of
a byte prefix is the scan of its encoding, and keys come back in byte order.
`decode_key` refuses any key with a code point above `U+00FF`.

Why Latin-1 and not hex, which wasmnet measured beside it: hex doubles every key, Latin-1 leaves
ASCII as it is and doubles only bytes from `0x80`. Bramble's keys are mostly ASCII prefixes
(`gossip/stored`, `state/...`) with node ids and hashes in them; a 32-byte object hash takes 64
bytes in hex and 48 on average in Latin-1, and the quota counts key bytes. ASCII keys also read
as themselves in a disk's image. wasmnet's measurement puts the extra cost of Latin-1 at about
100 ns per key, nothing beside a call. Not chosen: an escaping text encoding (`%XX`, as the
node's byte text): it does not keep order.

The longest key (1,024 bytes) encodes to at most 2,048, inside the disk's 4,096. A scan's
`after`, which the node's contract does not bound, is cut to its first 1,024 bytes before it is
encoded (`scan_after`): no stored key is longer, so the keys after the cut are exactly the keys
after `after` (a property test).

**One home for the encoding.** The scenario harness reads the boxes' disks back to check what a
run left (`Run::disks`, `Run::objects`, the maps booted from them), so it decodes keys as the
adapter encodes them. Both use `bramble-disk`'s library: the crate is a `cdylib` for the
component and an `rlib` for the harness, and its glue (`component.rs`, `wit-bindgen`) is
compiled for wasm only.

### Limits

The node's per-call limits (`wit/node.wit`) are all below the disk's (key 4,096 bytes, value
16 MiB, a write of 4,096 changes and 32 MiB, a scan of 4,096 entries and 8 MiB), so the adapter
checks them itself before it calls (`check_write` and the others, tested natively and inside
wasmtime) and answers `too-large` as before. A scan page is at most 8 MiB by the disk's count of
encoded keys and values, so at most 8 MiB by the node's.

**Records per disk became a byte quota.** The old disk refused a write past 2^21 records and
counted no bytes on the keyed store, and refused a keep past 1 GiB of objects. A wasmnet disk has
one quota in bytes: key and value bytes plus 64 per record. The harness declares `state` with
256 MiB (about the old record bound at a hundred bytes a record) and `objects` with 1 GiB (the
old bound), and sets the network's total to cover every box's two (wasmnet's default total,
1 GiB over all disks, is less than one box's). `wit/node.wit` now says that how much a store
holds is a quota of bytes and that there is no limit on records as such; its per-call limits are
unchanged (its text now also names the scan prefix, which the old disk refused past 1,024 bytes
without saying so).

### Durability

Both disks are `each-call`: a call that returned `ok` is durable, which is what "durable when it
returns" means in both contracts. The adapter never calls `durable.sync`. An `on-sync` disk in
front of this adapter is a disk that breaks the contract (the exploration below uses one on
purpose).

### Our host extensions are gone

`scenarios/src/disk.rs` no longer serves anything. It declares a box's two disks
(`box_disks`), puts what a box comes with (its fixed key's gossip record) on `state` as the
disk's initial image, and turns the script's disk faults into wasmnet's operator events, timed at
the box and journalled on it:

| The script | wasmnet | Its record |
|---|---|---|
| `Destroy`, and a restart on a wiped disk (`BrokenDisk::Nothing`) | `disk.lose` on both disks | `disk-lost {disk, records, bytes}` |
| `Rot` | `disk.corrupt` of every object, `flip-first-byte` (the old rot, exactly) | `disk-corrupted {disk, prefix, how, values}` |
| `CrashDuringWrite` (new on wasmnet) | `disk.crash-at` the next write to `state`, keeping none | `disk-armed`, then `disk-crash {disk, write, kept, of}` and `device-crashed` |

A wipe and a rot now happen at the start of the scripted instant, ordered with its other
operator events, not between two runs of the network a nanosecond before it
(`docs/wasmnet-needs.md`, item 19, met for disks). A box that crashes inside a disk call is
counted off by the owner from its `device-crashed` record and started again by `Restart`; boxes of a run with such a fault crash
alone (`DeviceOptions::crash_alone`), and in every other run a fault of a box still fails the
run. The host has `DiskAdapter` as its only extension, and the harness no longer depends on
wasmtime directly: `wasmnet-host` re-exports it (item 28, met).

`bramble-sim`'s crash during a write is a crash at the node's next write of any kind; on wasmnet
it is armed on `state` only, since wasmnet arms a fault on one disk and cannot disarm it. The
three scripts that use it write a record first.

## Consequences

- A box needs nothing from its host that wasmnet does not serve on both backends. What still
  stands between the node and a tab is in `PLAN.md` (M5).
- One new scenario on wasmnet: *unplugged mid-write* (`scenarios/tests/node.rs`), `bramble-sim`'s
  script. At both seeds n1 crashes at about 6.1 s inside the write of the fifth box's grant
  (`disk-crash write=7 kept=0 of=1`), boots at 12 s under its own id with the grant set it had
  before (the same digest, 4 grants), learns the fifth grant again 57 ms later (56 at seed 2)
  and is in the mesh without an invite; the cross-level check holds. `facts-follow-the-box` is
  still played without its crash, as before, so its outcome is unchanged.
- The wipe and rot scenarios show wasmnet's records: *a wiped box comes back*
  `disk-lost disk=state records=46 bytes=8131` and `disk-lost disk=objects records=16
  bytes=36212` on n3 at 14 s; *read from either*
  `disk-corrupted disk=objects prefix= how=flip-first-byte values=10`
  on n2 at 8 s (seed 1).
- Every journal has two `disk-created` records per box at 0. Nothing in the scenarios pinned a
  journal's bytes, and no number, hash or time moved: the disk calls take no virtual time, as
  the old ones did not.
- Durability now has faults to test it with. The exploration below found what the node does
  when a disk breaks its promise; nothing is fixed in this rung.

### What the store does when the disk breaks its promise

`cargo test -p bramble-scenarios --test state -- --ignored --nocapture` runs
`exploration_torn_and_lost_writes` on *a new box catches up* (2,000 entries filled at n0 at 2 s,
a fifth box joining at 14.1 s), at seeds 1 and 2. It asserts nothing; it prints.

| Case | What the disk did | What the node did |
|---|---|---|
| a torn own write | n0's fill, one write of 2,000 changes, torn by a crash inside it: `kept=226 of=2000` (252 at seed 2) | The fill was never answered (the crash came before the reply). n0 boots with 230 entries, under its own id, and **serves them**: the 226 entries of a command that was never acknowledged spread to every box, which end with one map of 231 entries. The other 1,774 are gone everywhere. Nothing is reported. |
| a torn catch-up | n4's write of entries it was sent, torn: `kept=216 of=696` (143 of 549 at seed 2) | n4 boots with 217 entries (1,536 at seed 2), and repair fills the rest: every box ends with all 2,005. Nothing is reported; nothing is wrong at the end. |
| a power loss keeping a prefix, `on-sync` and never synced | n2 at 10 s keeps 2 of its 10 writes since it was made (5 at seed 2), the next not torn | Seed 1: n2 boots under its own id with its key and an empty map, and prints `joined` again at 13,063 ms with no command from the owner (inferred: what it kept still held its pending join). Seed 2: it boots with 2 map entries and is a member again without a `joined` line. Both catch up: one map, every box a member. Nothing is reported. |
| a power loss keeping nothing | n2 loses all 10 writes, its key among them | n2 boots as a **new node** (a new id, `stored=no`), unclaimed and empty. Its old id stays a member on every other box, down for good, as a destroyed box's does. Nothing is reported. |

In short: the node never detects a torn or lost write; it does not crash on one; it serves what
survived. Where other members hold what was lost, repair restores it (a write received). Where
the lost write was the box's own and not yet sent, the mesh converges on what survived, which
for a torn write is part of a command, against the contract's "all or none". A box that loses
its key comes back as a stranger. Recorded in `PLAN.md` (M4) as input for the durability work.

## Not chosen

- **Changing the node's imports to `wasi:keyvalue`**: the node's contracts are smaller, typed and
  stated in bytes, and a real host can serve them from files without wasmnet. The adapter costs
  one component and one more boundary per call (wasmnet's measurement: 2.6 µs against 1.5 µs for a
  64-byte write).
- **Depending on wasmnet's `store-adapter`**: it is a test fixture for a test contract
  (`wasmnet-test:bytes-store`), not Bramble's WIT; the mapping is a hundred lines.
- **Calling `sync` after every write on an `on-sync` disk**: it would keep the contract on either
  mode, but the host decides durability when it declares the disk, and `each-call` already says
  it.

## Measures

Before: `13aee1b` (decision 0019's numbers, 344 tests); after: this rung. Virtual time, RNG seeds
1 and 2.

| What | Before | After |
|---|---|---|
| the newcomer's boot to a converged map across two sites (*a newcomer joins across the tunnel*) | 746 ms, 725 ms | 746 ms, 725 ms |
| the newcomer joined (same scenario) | 2,484 ms, 2,463 ms | 2,484 ms, 2,463 ms |
| the same with the contact first unreachable: map converged | 9,983 ms, 10,281 ms | 9,983 ms, 10,281 ms |
| slowest request in the 300 ms after a route change by command (*a replica's box is unplugged*) | 14 ms, 14 ms | 14 ms, 14 ms |
| the composed box, `node-bramble-node.wasm` | 4,810,395 bytes | 4,935,736 bytes (+125,341: `bramble-disk.wasm` is 123,724; 1,016 of the rest came with the pin, in `bramble-fabric`) |
| `cargo test --workspace` | 344 passed, 6 ignored | 352 passed (the adapter's 7 unit tests, the new scenario), 7 ignored (the exploration) |

The moved pin alone (`29a0b49` with the old disks) passed all 344 with the same numbers: wasmnet's
200 ms least retransmission timeout and its dropping of a SYN past a full backlog changed nothing
any scenario pins.

## Gaps in public wasmnet

Numbered on from 36 (0019). For `docs/wasmnet-needs.md`.

37. **A disk fault by device name.** `Op::extension_at` takes a `DeviceId`, while the other device
    ops (`stop_device`, `start_device`, `stdin_named`) take a name; a harness that keeps names
    keeps ids beside them.
38. **Disarming a fault, and a crash at the next write to any disk.** An armed `crash-at` stays
    until it fires (a `call` of 0 is refused), and it is armed on one disk. `bramble-sim`'s
    crash during a write is a crash at the next write of any kind; on wasmnet it can be played
    only for one disk.
39. **What a crash-at needs of an embedder's device.** `disk.md` says the call "faults the device";
    only `DeviceOptions::crash_alone`'s docs say that without it the fault of a device the embedder
    made fails the whole network. One sentence in `disk.md` would save the search.
40. **The quota total versus a box's disks.** The default total (1 GiB over every disk) is below
    one box of two ordinary disks; `check_options` refuses a quota above it when the device is
    made. Not a bug; a line in the docs on choosing the total natively would help.
