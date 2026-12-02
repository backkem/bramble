# 0037. The simulator's records bounded: rings of packets, no frame log

Status: accepted. Follows 0024 (gap 44), 0027 (the 2 GiB pause), 0029 (finding 6, gaps 48 and 49)
and the owner's decision 17 (`PLAN.md`). Changes no component's bytes; needs a wasmnet revision
with bounded records (below, "The pin"). Continued by 0041: the journal, the devices' output and
the operator events bounded too, the renderer's growth (finding 2) found in the host kit and
fixed, and the 2 GiB pause removed.

## Context

At the default pace the playground paused its run after five to six minutes: "This run has
filled its memory". 0029 measured the simulator growing by about 1 MiB per second of the boxes'
clock with three boxes and 1.7 with four, under a tenth of it the page's own cables, and
inferred, without proving it, that the rest was wasmnet's frame log and the whole-frame captures
of the links the boxes' fabric wires, which the page could not set. The owner asked for a fixed
ring.

## Where the memory went

Measured in a page (headless Chromium), the playground's world: the three boxes of the start, no
actions, seed 1, replayed unpaced to 600 s of the boxes' clock, each run in a fresh Worker, the
simulator's linear memory read every second of the boxes' clock. One variant per kind of record,
with the bounds below built into the simulator (they change no device's behaviour: the same
journal in every variant).

| Variant | At 600 s | Growth, 300 to 600 s |
|---|---|---|
| as before (page cables 160 bytes a frame, fabric links whole frames, frame log whole) | 492.9 MiB | 839.5 KiB/s |
| every link 160 bytes a frame, frame log whole | 482.9 MiB | 836.7 KiB/s |
| captures rings of 4,096 packets, frame log whole | 411.9 MiB | 679.0 KiB/s |
| captures 160 bytes a frame and whole, no frame log | 101.1 MiB | 181.3 KiB/s |
| captures rings of 4,096 packets, no frame log | 21.4 MiB | 6.8 KiB/s |

So about four fifths was the frame log (some 660 KiB/s: a record per transmission on every
Ethernet link, its bytes, and its tag, whatever the link's capture keeps; the system segments'
cables, which record nothing, still added records), about a fifth the captures (some 170 KiB/s,
their bytes reach 68 MB at 600 s, a page cable's packet kept twice, once per end), and under a
hundredth the rest. The rest is the journal (3,147 entries at 600 s) and the devices' output
(373 KB at 600 s, of which the visitor 122 KB and each box 41 to 93 KB), both capped by wasmnet.

What moved since wasmnet `29a0b49`, the old pin, besides the bounds: nothing the page uses
changed shape (the binding gained per-device clocks, suspending exports, networks in sequence,
fuel spans; the host kit is the same `codelib-web` 0.1.2; no WIT the components use changed).

## Decision

### In wasmnet

Two bounds, opt-in, so that a network that sets neither records what it always did
(wasmnet's `docs/design/links.md`, "What a link records"):

- **A capture's `keep`** (`CaptureOptions::keep`): the capture keeps its newest `keep` packets
  and drops the oldest. It stays one valid pcap-ng file: its header, then one Interface Statistics
  Block per interface that dropped packets, whose `isb_osdrop` is the count (Wireshark shows the
  interface's dropped packets), then the packets kept, byte for byte as the whole capture has
  them. Without drops the bytes are the whole capture's.
- **The frame log's bound** (`Network::set_frame_log_keep`): the frame log keeps its newest
  records; each keeps its index, so a reader sees how many went (`frames_dropped`).

Both are set for links not yet made by the network's defaults, which reach the links a device
wires through `wasmnet:infra` (gap 49). The page binding offers both: `setCaptureDefaults` and
`setFrameLogKeep`. A split network refuses them, since site sync merges whole records.

### In the page

Before the run makes any link it sets (`web/src/frames.ts`, `RECORDS`): every link keeps the
first 160 bytes of its newest 4,096 packets, and the frame log keeps nothing (the page never reads
it). The tail reads a capture that dropped its head by counting packets from the sum of the
statistics blocks' counts instead of keeping a byte offset. A simulator that lacks the settings
is run as before, so the page builds and runs on the old pin unchanged.

4,096 packets a link: a read walks what came since the last one, a wall second apart while the
tail is on screen (4 s of the boxes' clock at four to one), and a visit is followed for at most
12 s. The drawn cables carried 33 packets a second each on average (180,058 packets on nine
cables in 600 s), so a ring holds about two minutes of an average cable, and over thirty seconds
of one three times as busy. Every link at 4,096 packets of at most 160 bytes holds under 1 MiB;
the 31 links of the three boxes held 9.9 MB at 600 s.

The 2 GiB pause stays, as the last resort it was meant to be: the journal and the devices'
output still grow, by 7 to 12 KiB per second of the boxes' clock (Measures). Before they reach it,
wasmnet's own caps end a long run another way: past 16 MiB of output a device is no longer heard
(the visitor first, after about 23 hours of the boxes' clock, six at four to one), and past 2^20
records the journal drops new ones. Both are asked of wasmnet (`docs/wasmnet-needs.md`).

### The pin

Moved on 2026-12-02 to wasmnet `1e390cc`, which has the bounds: from then the page sets them and
the frame records no longer fill the tab. Before, at `29a0b49`, the page found no bounds and ran
as it had, pause included.

Found while moving it: `xtask` built wasmnet's own crates into one directory whatever their
source, and cargo took the page simulator built from one wasmnet source as fresh for another, so
a tree whose source had changed staged the old simulator without a word. The directory now
carries the wasmnet commit (`target/wasmnet-<commit>`).

## Measures

In headless Chromium in a Linux guest, from the page's test (`web/test/run.mjs`), the bounds as
committed, against the wasmnet branch with them.

**Before**, the old pin, `REST_S=600` at four to one after the test (four boxes): the simulator
went from 121.6 MiB (the boxes' clock at 155 s) to 491.1, 880.4, 1,252.7, 1,649.9 and 2,003.6 MiB a
minute apart, then 2,049.4 MiB: the run paused within 360 s of the rest, the boxes' clock at
1,340 s, and the rest's check that the clock kept moving failed, as recorded in 0029.

**After**, `REST_S=1800` at four to one after the test (four boxes, the visitor looking every 2 s):
every check passed. The boxes' clock moved 6,920 s in the 1,800 s (from 163 s to 7,082 s); every
visit was answered (60 of the last 60 each minute); the page's heap stayed at 4.1 to 5.6 MiB. The
simulator went from 24.4 MiB at the start of the rest to 40.5 MiB at 5 minutes, 66.2 at 15, 86.4
at 21, and 106.4 MiB at 28 to 30 minutes: 66 MiB in 1.6 hours of the boxes' clock after the
warm-up, about 12 KiB a second of the boxes' clock, which is the journal and the devices' output,
against 1.7 MiB a second before. At the end the tail, back on screen, showed new frames, and a
request begun after the rest was followed to its journey (27 frames, `visitor → the way in → barn
→ the way in → visitor · 200`).

**What still grows**, an unpaced replay of the three boxes of the start to 7,200 s, the bounds as
committed: the captures held 9.9 MB at 600 s and 9.9 MB at 7,200 s (all 31 rings full); the
simulator went from 21.4 MiB at 600 s to 41.4 at 3,600 s and 66.3 MiB at 7,200 s, 7.1 KiB a second
of the boxes' clock between the last two, with 30,658 journal entries and 4.2 MB of the devices'
output (the visitor 1.46 MB, each box 0.40 to 1.03 MB) at the end.

**The test**: the default run passed every check (56, with the new "a replay that keeps every
frame's record gives the same journal": 3,981 entries, the same digest as the live run). The
simulator was at 25 MiB at the end of the test, against about 130 MiB before.

## Findings

1. **The frame log, not the captures, was most of it.** 0029 inferred the captures of the links
   the fabric wires; the frame log was about four fifths, and it grew on links that record no
   bytes at all.
2. **Chromium's renderer still grows at rest.** In the 30-minute rest it went from 0.71 GB to
   2.8 to 3.0 GB while the simulator stayed near 100 MiB, the devices' memories at 176.4 MiB and
   the page's heap at 5.6 MiB. Not investigated: it is outside the simulator's and the page's
   measured memories (the run's Worker's own heap is not measured). Before, in the same rest on
   the old pin, it grew about 430 MB a minute with the simulator (1.29 GB at one minute, 3.08 GB
   at five); now about 70 MB a minute, and not flat. A run of several hours may meet the tab's
   own limit before the 2 GiB pause; the next look is a heap profile of the run's Worker.

## What was not chosen

- **A bound in bytes.** A ring of packets is what a reader of the tail reasons in, and with a snap
  length it bounds the bytes too (at most `keep` times the snap length and 44 bytes a packet).
- **One bound for both records.** A capture is per link and read by tools that want packets; the
  frame log is the network's and read by code that wants records. A page that reads only
  captures keeps no frame log at all.
- **Recording nothing on the links the page does not draw.** The defaults cannot tell a router's
  uplink (drawn) from its segment ports (not drawn); with rings, those cost under 1 MiB each.
- **Reading frames from an index** (gap 48). It would make each read cost what is new rather than
  what a ring holds; with rings a read is bounded (a few MiB), so it stays open.
- **A lower default pace.** It only postponed the pause.
