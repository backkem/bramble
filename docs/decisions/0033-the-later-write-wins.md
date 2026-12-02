# 0033. The later write wins: a hybrid logical clock in the shared map's versions

Status: accepted, 2026-12-01: the owner's decision 13 ("The opening-up ladder", `PLAN.md`).
Amends 0009 ("Last writer wins, by a logical clock"); settles 0016's finding on seed 849. The
rule is in `docs/protocol.md` ("State: the map") and the `bramble-state` crate docs ("Clocks").

## Context

The shared map settles two writes to one key by version: the greater counter wins, the writer
id breaking ties (0009). Until now a writer took its logical clock plus one, a Lamport clock: of
two concurrent writes, the one whose writer had seen more won, whatever the time.

0016's finding, seed 849 of `apps-in-rough-weather`: n0 was off while n5 applied `job:2` at
76.5 s; n0 booted at 89.7 s with no links, the owner deleted `job` there at 90 s, and n0 answered
`Deleted`. 88 ms later its first link came up, repair brought n5's apply, and the apply's greater
counter beat the tombstone on every box. An acknowledged delete, made 13.5 s after the apply,
was undone by the older write. The maps agreed; the owner's intent did not survive.

The owner decided (decision 13): versions carry the writer's wall clock as well as the counter,
so that the write made later in real time wins, and a box that is alone still takes its owner's
writes.

## Decision

### The counter is a hybrid logical clock

The caller hands every local write its wall clock, `Input::Write { changes, wall }`, with
`wall` a `Wall`: milliseconds since the Unix epoch. The first change of the write takes the
counter

```text
 max(clock + 1, wall × 2^16)
```

and each further change the next counter. `clock` is, as before, the greatest counter the node
has taken in or written, and moves to the last counter taken. The top 48 bits of a counter count
milliseconds, the low 16 the writes within one. A reading of 0 (`Wall::NONE`, for a caller with
no clock) or of 2^47 ms or more (`Wall::MAX`, in the year 6429) counts as no reading.

The machine still reads no clock: the node component reads `wasi:clocks/system-clock` at each
write (`Host::boot` takes the function), and the simulator gives each box the run's time plus an
offset of its own.

### The bytes did not change

The finding said this needs no change of bytes. Checked:

- The counter is the same `u64` in the same place of an entry, a summary and a stored record;
  nothing else in any message or record is touched. The golden vectors in
  `crates/bramble-state/tests/vectors/` pass unchanged (their runs pass no reading).
- Merge, repair and every reader compare `(counter, writer)` and read nothing into the counter.
  The rule a reader applies did not change; only the writer's choice did, and a writer that
  still takes `clock + 1` makes valid versions. So no version byte moves, and a node of before
  and a node of after can share a map. (None exists outside this tree.)
- Ranges. Readings now are about 1.77 × 10^12 ms, so counters are about 1.16 × 10^17, a 57-bit
  number; `u64` holds 1.8 × 10^19. A reading is used only below 2^47 ms, so readings alone keep
  counters below 2^63 and leave 2^63 counters to the logical part: `Error::Exhausted` cannot be
  reached by a clock, however far ahead.
- **Plain milliseconds would not have done.** The finding's rule, `max(clock + 1, ms)`, spends
  one millisecond of the counter per change. A write is a batch (0009: a store that takes in a
  directory writes its index at once, 20,000 keys in one call), so such a write would run the
  writer's counter 20 s ahead of its clock, and for 20 s after it every write on a box with a
  right clock would lose to it. With 16 bits below the millisecond a write of up to 65,536
  changes stays within its millisecond.

What a reader of journals sees differently: the node's `version=`, `first=` and `last=` fields
(the `changed` and `reply` lines) are now 17-digit numbers, `wall ms × 65,536 + n`, where they
were small counts.

### What the map assumes of clocks

Written as laws where they can be tested (`crates/bramble-state/tests/laws.rs`, examples in
`tests/examples.rs`):

- **The later write wins** (`the_later_write_by_the_wall_clock_wins`): if the readings of the
  writers' clocks are within `S` ms of each other, two writes to one key made more than `S` ms
  apart are settled for the later one on every node, whatever each writer had written, heard or
  restarted from before, and whether the second had heard the first. The law draws every reading
  afresh as true time plus 0 to 250 ms (so clocks also step back by up to 250 ms) and spaces the
  writes 251 ms to 3.25 s apart. It fails without the rule (proptest's smallest case: no history,
  nodes 2 then 0 write 251 ms apart, both take counter 1, and node 2's greater id wins) and
  passes with it. The proof is short: the first write's counter is below (greatest reading so
  far + 1) × 2^16 while fewer than 65,536 counters are taken in one millisecond, and the second's
  is at least its own reading × 2^16, which is greater.
- **A box that is alone takes its owner's writes**, as before: nothing waits for a peer
  (`a_box_that_booted_alone_takes_a_later_write`, the seed-849 case).
- **Causality holds whatever the clocks** (`a_write_takes_its_reading_and_beats_what_was_seen`):
  a write is greater than everything its node holds, so an edit made after reading a value beats
  that value even if the editor's clock is behind.
- **A clock ahead by `D`** wins every race it runs within `D`, and every node that hears one of
  its writes moves its clock up to that counter. Until real time passes the reading, those
  nodes' writes are ordered by the logical part alone: the writer that has seen more wins, as
  before this decision. That is the bound: never worse than the Lamport rule, and only for `D`.
  A reading past `Wall::MAX` is ignored, so a clock in the far future does not drag counters
  toward exhaustion (`readings_far_ahead_and_past_the_ceiling`).
- **A clock that steps back** keeps its node's counter where its highest reading put it: its
  writes are dated no earlier than that until its clock passes it again (the same as a clock
  that was ahead, for as long as it was ahead). **A clock that is behind** loses races by as much
  as it is behind. A box with no clock (`Wall::NONE`, or a clock at 1970) loses every race to a
  box with one, unless it has seen that box's write.

Not bounded: how far a box's clock may be ahead. The map cannot refuse a peer's counter without
breaking either causality (a later edit must beat what it read) or convergence (some nodes would
hold an entry others refuse). The damage is limited to `D` of plain Lamport order, above.

### Where clocks come from

- **The node**: the system clock of its host. On wasmnet (scenarios and the page) every device
  reads one virtual wall clock (the network's epoch plus virtual time), so scenario boxes agree
  exactly, and runs stay byte-identical. On a real box it is whatever keeps the host's clock
  (NTP, or not); a box with no clock source should be set right before it writes.
- **The simulator**: the run's time from 2026-01-01, plus an offset per box of 0 to 100 ms
  (`CLOCK_SKEW`), drawn from the seed apart from the run's own draws. The owner's writes to one
  key in its scenarios are seconds apart, so the law covers them.

## What was not chosen

- **Refusing the owner's writes until the map has heard from a peer since boot** (0016's other
  way out). It would have settled seed 849 too, but a box that boots alone during a split or with
  its uplink down could not take its owner's writes at all, against "a box that is alone still
  takes its owner's writes"; and it would not help two boxes on two sides of a long split, whose
  writes are concurrent however long the box has been up.
- **Plain milliseconds in the counter**, as the finding wrote it: see "The bytes did not change"
  (a batch would run the clock ahead by one millisecond per change).
- **A wall clock beside the counter, in new bytes** (a version of `(ms, counter, writer)`): the
  same order, at the price of a new entry and summary encoding, a version byte and new vectors,
  for nothing the packed `u64` cannot carry.
- **Refusing or holding back entries from clocks too far ahead** (the bound some databases keep):
  it breaks convergence while the clock is ahead, and causality if a node then writes; see the
  last assumption above.
- **Merging both writes** (keeping concurrent values side by side for the consumer): the owner's
  intent here is "the later one", and consumers that cannot lose a write already keep one key per
  writer (0009).

## Measures

`apps-in-rough-weather` seed 849 passes (the delete stands; trace hash
`81f4f795…5b83b604`, 18,184 happenings, was a failure at 18,025). The simulator's pinned run
(`unplugged-box`, seed 2026) writes nothing to the map and keeps its hash.
