# 0027. The page reads a real run: the shelf, the visitor and the story from the boxes' own lines

Status: accepted for rung O7 ("The opening-up ladder", `PLAN.md`). Builds on 0022 (the
playground is the target) and 0024 (the node in a tab), whose spike it replaces. Decides no
protocol and changes no component. The run first stopped keeping time at 123 s of virtual
time; the cause was the page's own config (each box dialled itself) and a netstack behaviour
that it exposed (finding 3, found and fixed 2026-12-01). Since then the page stays open ten
minutes at rest (Measures).

## Context

0024 showed that the scenarios' component bytes run in a page, and the owner chose to open the
public page on a live run. The target (`docs/target/playground.html`) acts its boxes out with a
script. O7 makes the page that ships: the target's shelf, visitor's browser and plain-language
story, drawn from a live run of the node's components and from nothing else.

What is built decides what the page can show. One place: three boxes on one LAN, one switch,
the Pages app (decision 0018), a visitor's client device asking one box by its address. Two
places, routers between them, the noticeboard, a phone and decision 0023's front are other
rungs and are not on the page.

## Decision

### What runs

`web/src/run.ts`, in a Worker, builds the network of `web/src/world.ts` on wasmnet's browser
simulator and runs it until the page stops it:

```text
 world.ts  places, boxes (device, name, drawing), clients, the app, the visitor's box
    │       every address and config key derived here, as the harness derives them
    ▼
 run.ts (Worker)  the network; the owner; pacing; the person's actions
    │  every stdout line of the boxes and clients, every journal event, per step
    ▼
 reader.ts  folds them into the view and the story; decides nothing a box does
    ▼
 shelf.ts, main.ts  the target's drawing and wording, from the view
```

The **owner** in the run is the harness's owner: `claim`, `invite`, `join <invite>`, the
site's four files through the visitor's box's store interface with `wait=safe`, `app-apply`
with the Deployment of `scenarios/tests/pages.rs`, then a visit to `/` through the visitor's
box's layer 7 router a second, one at a time (`timeout=8000`). Every 2 s it asks each member
that is on for `map`, the shared map's digest, so the page can say whether the boxes hold one
view. The **person's actions** are three, sent from the page to the run:

| The page | The run |
|---|---|
| Publish a headline | the owner's client puts a new `index.html` with that headline through the visitor's box's store interface, `wait=safe` |
| Pull a plug | as the harness's `Unplug`: `stop-device` on the box, and `link-state` down on the box's cable and on its router's uplink. Its replicas, devices of their own, run on behind the cut; the box removes them when it boots |
| Plug it back in | `link-state` up on both, then `start-device`: the box boots on the disks it had |

### How the page reads the run

The run posts, after every step, every stdout line of the boxes and the clients
(`<kind> <key>=<value> ...`, read as the node writes them) and every event the simulator
journalled. `web/src/reader.ts` folds them; nothing else changes the view.

| The page shows | Read from |
|---|---|
| a box on or off | `device-stopped`, `device-started` (journal events) |
| starting, a member | `booted`; `member-added` with its own id, `joined` |
| serving visitors | `replica-ready` on that box, until `replica-stop`, `replica-failed` or a stop |
| a stand-in | `replica-start` during an incident on a box that was not among the first to serve; `app-stand-in` |
| which files a box holds | `stored` (key and hash, on the box that took the put) and `replicated` (hash) since, less `dropped`; the hash names the file through the box's `stored` line and the owner's put answer. A box's disk keeps them through a stop; `booted`'s `objects` gives the count it came back with |
| a file's current version | the owner's client's last `200` answer to a put of that path (its `hash`) |
| an off box as the others see it | their `health node=<its id> state=suspect/down` |
| one view | every box on, booted and a member; one membership `digest` and one `map` digest among them; and no box holds another as anything but `up` |
| what the visitor sees | the visitor client's `response` (status, `hash`, `verified`, `instance`: the replica's box); the retries from the visitor's box's `ingress-retry` lines since the last answer |

The story above the shelf is written in the target's manner, one line per thing that happened,
each from one line of the run, which it names (`cause`, kept in the view; "Everything that
happened" lists them): the mesh forming, the files stored, the web server started, the site up,
the headline published, saved, safe and seen, the plug pulled, a request retried, a link lost,
`suspect` and `down` with the seconds they took, the stand-in starting and serving, each copy
restored and all of them two again, the box back with its disk, heard from again, the stand-in
stepping back, extra copies let go, and the boxes agreeing again.

The visitor's pane shows the page the visitor read. The client reports the SHA-256 of the body
it read, not the body; the page shows the headline of the text the owner put under that hash.
So what is shown is the bytes the visitor read, identified by their hash, and verified against
the store's ETag by the client. Finding 1 below proposes the body itself.

### Pacing (0024, gap 45)

Virtual time advances in **steps of 50 ms**. Before each step the run waits until the wall
clock has caught up: virtual = anchor + wall elapsed × speed. Paused, it waits. It never runs
more than 2 s behind; past that it moves its anchor on, so a slow machine runs slower than asked
rather than in bursts. The speed starts at **1×** (real time: "no word for five seconds" is five
seconds on the reader's clock); the page offers ½×, 1×, 2× and 4×, and `?speed=` sets the start.
The owner can change the default in `main.ts`.

The person's actions are queued and carried out at the end of the next step, and recorded with
that step. A run is therefore decided by its seed and its list of (step, action): `run.ts`
given that list and speed 0 replays it as fast as it can, and its journal digest (SHA-256 chained
over each step's entries) equals the live run's at the same step. The page does not offer replay
(0022: seeds and replay are wasmnet's to show); the test uses it.

### Memory (0024, gap 44)

The page's own links record no capture. The links the boxes' fabric wires keep wasmnet's
default, and wasmnet's frame log keeps a record per transmission; neither can be bounded from
the page. The page shows the simulator's memory on its run line, and at 2 GiB it pauses the
run and says to start over. It does not restart by itself: a restart is a new run, and the
story would begin again under the reader's eyes.

Measured over ten minutes at rest at 1× (below, after finding 3's fix): the simulator grows by
about 0.26 MiB per virtual second, as 0024 found, from 22.9 MiB to 178.5 MiB; the devices'
memory stays at 85.4 MiB. At that rate the 2 GiB pause comes after about two hours at 1×
(an extrapolation, not a measure). Memory is what ends a long run; gap 44 is what would bound
it.

### What is on the page, and what is not

| Section | Here |
|---|---|
| Header, steps, the shelf for one place, the visitor's browser, verdict, tape | live, from the run |
| The bigger idea; on this page; the two project cards; the footer | static, as in the target, wording adjusted to what runs ("Inside a box" is the components' list, without the target's picker) |
| Take it home | left out: the command (`brambled`, M6) does not exist |
| Every cable carries real packets (the tail, following a request) | left out: rung O8 |
| Cutting cables and uplinks, add and invite, a second place, the visitor moving | left out: O8, O3 to O6 |

The target's fonts come from a font service; the page loads nothing from another origin and
falls back to the stacks the stylesheet names.

## What O8 hooks into

- **Actions**: `protocol.ts`'s `Action` gains `cut` and `heal` (a `link-state` on a cable or an
  uplink, as `unplug` already does), `add` and `invite`. `run.ts`'s `carryOut` is the one place
  they become operator events; the reader needs nothing new to read them.
- **Packets**: the tail reads captures. Today the page's own links record none (above). O8
  turns them on for the links it shows, and needs gap 44 first.
- **A request's journey**: `Shelf.request` already animates a visit along the cables it
  crossed, from the visitor's box's `ingress-retry` lines and the answer's `instance`. O8's
  "follow it" can light the same cables from captured frames.
- **Places**: `world.ts`'s `sites` and the shelf's layout take more than one place as data; the
  run wires one switch per place and does not yet route between them.

## Findings

1. **The visitor's body.** `bramble-client` prints the hash of what it read, not the bytes. The
   page shows the text the owner put under that hash. Proposal: a `body=` option on `get`
   (`body=head`: the first 256 bytes, in the node's byte text) so the page can show what the
   replica sent, not what it knows the hash to stand for. Not needed for this rung.
2. **Which objects a box holds.** The node reports `stored` with the key and `replicated` and
   `dropped` with the hash only, and nothing at boot but a count. The page keeps a box's set
   across a stop, which is right because the disk keeps it, but cannot show what a box held
   before the page started reading. Proposal: `objects` (the command) lists the hashes, or
   `booted` is followed by one line per held object.
3. **The run stopped at 123 s because each box dialled itself. Found and fixed 2026-12-01.**
   As first seen: from 123.0 s of virtual time every box was polled without end (about 10,000
   polls per 2 s of wall time, no new calls) while the simulator advanced a few ms, at seeds 1,
   2, 3 and 7, with or without the person's actions, at any pace. The page detects a step still
   running after 6 s of wall time, stops the run and says so; that stays.

   *What was observed* (the page's binding and run instrumented in a copy, not committed;
   seed 1, the replay `bramble.replay('1', [], 3000)`):

   - From 123.000000 s each box arms a `wasi:clocks` `wait-until` exactly 1 µs ahead, once per
     simulator step, and the simulator steps 1 µs at a time: 28 s of wall time took it from
     123,005.6 ms to 123,043.1 ms. No frame moves meanwhile. The JavaScript stack of every such
     arm runs through the box's netstack (wasmnet's, composed into the box), in its
     `component::driver`.
   - The netstack's counters: between 2.95 s and 3.05 s each box gains one TCP orphan (n0 3 to
     4, n1 9 to 10, n2 6 to 7) and has one open socket fewer. 3.0 + 120 = 123.0, and 120 s is
     the netstack's `ORPHAN_LIMIT_NS`.
   - The page's `world.ts` listed each box's own address among its `peers`; the harness never
     does (`Topology::allows`), which is why no native scenario met it.
   - Natively (wasmtime), a lone box with its own address among its peers: 4,303 polls at
     122.9 s, 34,318 at 123.01 s, 304,321 at 123.1 s. The same box without it: 508 and 508.
     The playground's network as the harness builds it (no self in peers;
     `three_boxes_at_rest_past_two_minutes` in `scenarios/tests/pages.rs`, ignored by default)
     runs to 200 s with each box's polls flat per 20 s (n1: 2,440, 2,454, 2,375, 2,440, 2,384)
     and all 196 visits answered.
   - With `world.ts` fixed, the page runs past 123 s: a replay to 305 s (step 6,100) took
     12.3 s of wall time with no slow step, and the page at rest is measured below.

   *What follows from wasmnet's source* (`components/netstack` at `29a0b49`; read, not
   stepped through): the node dials its own listen address; the netstack has no unicast
   loopback, so the SYN waits for an ARP answer for the box's own address that never comes. The
   node gives up on that connection (at 3.0 s) and drops it; the netstack keeps it as an
   orphan, aborts it at 120 s and keeps it with its old start, and the RST waits for the same
   neighbour, so the orphan never finishes and its deadline stays in the past.
   `Stack::next_wakeup` answers a past deadline with now + 1 µs. So the trigger was the page's;
   the spin is the netstack's, on both backends (natively about three polls per virtual µs,
   which wasmtime runs about a thousand times faster than the tab). It is recorded as a need in
   `docs/wasmnet-needs.md` (2026-12-01).

   The fix here is one line of `world.ts`: a box's peers are the other boxes. The page's test
   gains a check that a replay of its run reaches 305 s. No component changed.

## The shared description of the network (0024)

The harness (`scenarios/src/script.rs`) and the page should read one description of the network.
This rung moved the page's copy into one file of data and derivations (`world.ts`) and left the
harness alone (another pair is changing `scenarios/`). Proposed for a later rung: the
description as a small data file in the tree (names, places, addresses by index, the config keys
and the images) that `script.rs` reads at build time and `world.ts` imports, with a test on the
Rust side that the scenarios' networks equal it.

## For the public tree (0024, gap 47)

The page depends on wasmnet's TypeScript binding (`network.ts`, `codec.ts`) and the host kit
(`codelib-web-*.tgz`), copied from the pinned wasmnet checkout by `xtask web`. The public tree
needs a stated way to get them: a published package, the same files in wasmnet's artifacts
manifest, or the copy step as it is. Not decided here; O9 decides it.

## Measures

One machine: a Linux environment with 24 threads, Chromium headless, the page served from
localhost; the hand-back run, from a clean copy (`npm ci`, `npm run build`, `npm test`), at the
test's speed of 4×, seed 1.

| What | Wall | The boxes' clock |
|---|---|---|
| download and compile everything (13.5 MB), to the run's start | 99 ms | |
| three members on every box | 521 ms | 250 ms |
| the first page served to the visitor | 824 ms | 831 ms |
| the published headline seen by the visitor | 1.3 s | 3.1 s (published at 2.1 s) |
| the plug pulled on Attic, which held a copy of all four files | | 4.0 s |
| suspected; marked down (by Shed) | | 8.2 s; 18.2 s |
| the stand-in (Barn) started, and all four second copies restored (on Shed) | 12.6 s | 48.2 s |
| Attic plugged back in (it booted with the 5 objects on its disk); the three agree again | 12.6 s; 13.0 s | 49.1 s; 50.1 s |
| 30 s after: pace | 3.98 virtual s per wall s, asked 4 | 81 s |

Every visit was answered: 45 of 45 while Attic was off (5 of them after a retry, the slowest in
532 ms), 30 of 30 after it came back. A replay of seed 1 and the three actions, unpaced in a
Worker of its own, gave the same journal digest at step 1,639 (891 entries) in 10.6 s of wall
time. Before the boxes start, the first frame is the page's static picture with "Starting three
boxes…"; the run's first lines arrive within a second.

Memory: the simulator's own memory was 2 MiB at 1 s, 15 MiB at 49 s and 25 MiB at 81 s of the
boxes' clock; at rest at 1× it went from 24.4 MiB (82 s) to 35.6 MiB (113 s) and 37.4 MiB
(123 s), about 0.35 MiB per virtual second. The 14 to 15 devices' linear memory was 88 to
91 MiB. Chromium's processes, resident: 990 MB when the page was ready, 1.28 to 1.44 GB
during the run, its largest renderer 0.45 to 0.68 GB (the most with a replay's Worker beside
the live one). At 123.0 s the run stopped keeping time (finding 3); the page stopped it six
seconds later and said so, and Chromium went back to 1.0 GB.

After finding 3's fix (2026-12-01, same machine, a clean copy, `REST_S=600 npm test`): every
check passed, the new one too (the run replayed unpaced to 305 s in 11.5 s of wall time, no
slow step; that replay's simulator at 82.2 MiB). Then ten minutes at rest at 1×:

| Wall at rest | The boxes' clock | Simulator | Devices | Chromium, resident (largest renderer) |
|---|---|---|---|---|
| start | 81 s | 22.9 MiB | 85.4 MiB | 1,343 MB (539 MB) |
| +150 s | 231 s | 61.4 MiB | 85.4 MiB | 1,259 MB (455 MB) |
| +300 s | 381 s | 101.8 MiB | 85.4 MiB | 1,332 MB (528 MB) |
| +450 s | 531 s | 145.5 MiB | 85.4 MiB | 1,417 MB (613 MB) |
| +600 s | 682 s | 178.5 MiB | 85.4 MiB | 1,480 MB (676 MB) |

600 s of the boxes' time in 600 s; every visit answered in each 30 s window (60 of the last
60), the last at 681 s; no run errors; the page still draws frames.

At 1×, a step costs well under its 50 ms; 0024 measured 0.043 to 0.151 s of wall time per
virtual second at rest, unpaced, on this machine, so about 4 to 15% of one core.

## What was not chosen

- **Reading the run in the Worker** and posting a finished view. The reader is pure and small,
  and in the page it can be tested and read beside what it draws; the run stays the network
  and the owner.
- **Free-running virtual time, slowed by sleeps.** Steps of a fixed grain make the person's
  actions land on a step boundary, which is what makes a replay of the same actions exact.
- **Showing the visitor's page by fetching it again** from the page. The page would then ask
  something the run did not; what the visitor saw is what the client reported.
- **Faster than real time by default.** The target ran at 3×. At 1× the times the story states
  are the reader's own, and the simulator's memory grows a third as fast.
