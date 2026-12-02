# 0041. What a run keeps: five kinds of record bounded, and the kit's leak fixed

Status: accepted. Follows 0037 (the simulator's records bounded: rings of packets, no frame log)
and 0039 (the terminal: wasmnet gaps 52 and 53). Moves the pin to wasmnet `5f75b11` and the host
kit to `codelib-web` 0.1.3. Changes no component's bytes.

## Context

0037 bounded the captures and the frame log and left three things open. The journal and the
devices' output still grew with the run (7 to 12 KiB per second of the boxes' clock), and wasmnet
capped both: past 16 MiB of output a device was no longer heard, past 2^20 entries the journal
dropped new ones. Chromium's renderer grew about 70 MB a minute at rest while everything the page
measured stayed near flat (0037, finding 2), and the run's Worker was not measured. The 2 GiB
pause stayed as a last resort. Then the Terminal (0039) added a device whose output a person
reads: a laptop was unheard after about 64 s of output at its line speed, summed over its life,
and the page reached into the binding's private table to add the terminal's component.

## What grew, measured

**The run's Worker, the host kit's.** The page at its default pace for 12 minutes (four boxes, a
collection forced every 3 minutes, its Worker's heap read over the DevTools protocol), with
`codelib-web` 0.1.2: the Worker's heap after a collection was 104, 188, 266 and 341 MiB at 3, 6,
9 and 12 minutes, and the renderer's resident memory went from 486 to 759 MB. Heap snapshots put
all of it in jco 1.42.0's runtime, which the kit embeds in every transpiled component: it kept
every buffer of every stream and future copy in a registry nothing reads, every stream and future
in a global map nothing removes from, and an end the host held in its component's tables after
the host dropped it. The kit's 0.1.3 patches jco's output so that each is freed once done (its
`docs/jco-patches.md`, section F); the same run then held the Worker at 26, 26, 29 and 27 MiB and
the renderer at 407 to 414 MB. This was the renderer's growth of 0037's finding 2.

**The simulator, its operator events.** An unpaced replay of the page's world to two hours of the
boxes' clock, every record wasmnet then could bound bounded, the size of every collection the
simulator holds read each minute: all were flat but one, the operator events, 7,200 an hour,
each kept in full (what it did and its state) for the rest of the run. wasmnet now keeps an op in
full only until it applies, then only its state, in a history that is a fifth kind of record.

**The journal and the devices' output**, the growth 0037 left: wasmnet keeps both as rings now.

## Decision

### In wasmnet (`5f75b11`)

One policy, `Keep` (`All`, the newest `n`, or `Nothing`), for five kinds of record, each in its
own unit: a link's capture (packets; a capture that dropped some ends with an Interface Statistics
Block per interface), the frame log (records), the journal (entries), a device's output (bytes)
and the history of operator events (states). A ring keeps indices, so a reader that takes records
as they come sees every one whatever is kept: `run`'s `onJournal`, and `outputFrom(device, from)`
for a device's raw output. A device whose output keeps fewer than all is refused no write and is
heard however long it runs. The binding also gained `addComponent(key, source)` (gap 52, added for
this; a `reset` keeps it). Everything is opt-in: a network that sets nothing keeps what it kept.

### In the page: what a run keeps

Set by the run before it makes any device (`web/src/frames.ts`, `RECORDS`):

| Kind | Kept | Why this much |
|---|---|---|
| each capture | the first 160 bytes of its newest 4,096 packets | 0037: a read walks what came since the last; under 1 MiB a link |
| the frame log | nothing | the page never reads it (0037) |
| the journal | its newest 4,096 entries | the run reads its new entries after every step of 50 ms (a few dozen) and counts any the ring dropped first (`Memory.journalLost`): none in the long rest |
| the operator events' states | the newest 64 | the page reads none of them back |
| the output of the boxes, fronts, visitors and routers | nothing | the page reads their lines from the journal |
| a laptop's output | its newest 256 KiB | its screen keeps 1,000 lines of 96 columns and reads by offset; the guard reads at most about 13 KB a step |

The simulator held 30.3 MiB after the warm-up of the long rest below (four boxes, two laptops),
and 33.4 MiB once the machine room's Packets had it copy every cable's ring.

### In the page: the terminal

A laptop's screen and the run's guard read its console by offset (`outputFrom`), each step, and
the run chains what it read into a SHA-256, so a replay is compared with everything a laptop
printed, not only with what the simulator still keeps. A laptop started again goes on at the
offset where it was. The terminal's check prints 17.1 MiB over a laptop's life, in lines under
the guard's 1 MiB, and reads the next line. The terminal's component is added with
`Network.addComponent` when its tab is first opened, no longer through the binding's table.

### The 2 GiB pause goes

With every record bounded, what the simulator's memory holds beyond them is the disks, and
wasmnet's page disks hold 1 GiB in all over every disk. Nothing the page runs reaches 2 GiB, so
the pause and its story line ("This run has filled its memory") are removed rather than kept as a
guard of nothing.

### The rest check

The page test's rest, from 64 MiB an hour for the simulator alone, now holds four things to a
ceiling after its first five minutes, each set from the long rest below at about twice the measure
or more: the simulator within 6 MiB (it grew 3.1 MiB, in one step), the devices' memories within
4 MiB (0.2), the run Worker's heap after a collection within 8 MiB (0.9, slowly), and no journal
entry lost. It prints the renderer's resident memory beside them. With the machine room open it
opens the Terminal and uses it once first.

### The pin

wasmnet `5f75b11` (from `1e390cc`): no WIT, toolchain or ABI pin changed. `xtask web` stages only
the kit wasmnet vendors, removing a tarball of an earlier pin, and fails when `web/package.json`
installs another.

## Measures

**The long rest.** `REST_S=1800` after the page test, in headless Chromium in a Linux guest: four
boxes, the default pace (four to one), the machine room open on Wiring and from the fifteenth
minute on Packets, the Terminal opened and `ping` typed once before the rest.

- The boxes' clock went from 179 s to 7,399 s (7,220 s in 1,800 s); the last 30 visits were all
  answered; no journal entry was lost.
- The simulator: 26.2 MiB at the start, 30.3 MiB from the first minute to the fourteenth, 32.2
  and 33.4 MiB at 15 and 16 minutes (Packets: the run copies every cable's ring), 33.4 MiB to the
  end. In 0037's rest it went from 24.4 to 106.4 MiB.
- The devices' memories: 195.6 MiB, then 195.8 MiB throughout.
- The run's Worker, its heap after a collection: 28.1 MiB at the start, 31.7 MiB at 5 minutes,
  32.6 MiB at 30 minutes.
- The page's heap after a collection: 5.1 to 6.8 MiB; its DOM 6,685 to 6,905 nodes.
- The renderer's resident memory: 685 to 689 MB on Wiring, 705 to 722 MB on Packets, 713 MB at the
  end. In 0037's rest it went from 0.71 to 2.8 to 3.0 GB.
- The captures read for Packets: 6,962 MiB in 942 reads (gap 48: a read copies a cable's whole
  ring).

**The kit's fix in the page** (above): the Worker's heap after a collection 104 to 341 MiB over 12
minutes with 0.1.2, 26 to 29 MiB with 0.1.3.

**The tests**: the page test and the terminal check (`npm test`), 134 checks, passed in twenty runs
in a row (4.5 to 5.6 minutes each); among them a replay that keeps every record giving the same
journal (4,332 entries), and a laptop still heard after 17.1 MiB. The long rest added 98 checks
of its run, all passing.

## What was not chosen

- **Keeping the 2 GiB pause** as a guard: what it guarded is bounded, and a pause nothing reaches
  is a branch no test exercises.
- **Journalling a laptop's lines** to keep them: 1 MiB of `yes` journalled line by line took the
  simulator from 20 to 570 MiB (0039).
- **Keeping all of a laptop's output for a replay to compare.** Keeping all of a device's output
  still refuses its writes past 16 MiB, which changes what the device does; the digest compares
  everything with nothing kept.
- **A smaller journal.** 4,096 entries cost under a mebibyte and leave the run a margin of two
  orders of magnitude over a step's entries.
- **Reading frames from an index** (gap 48). It would make a read cost what is new; with rings a
  read is bounded, so it stays open.
