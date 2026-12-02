# 0029. The page's controls and packets: two places, the person's actions, the packet tail

Status: accepted for rung O8 ("The opening-up ladder", `PLAN.md`). Builds on 0027 (the page
reads a real run), 0026 (an app at two sites), 0025 (direct or relayed), 0024 (the node in a
tab) and 0022 (the playground is the target). Decides no protocol and changes no component.

## Context

After O7 the page ran one place: three boxes on one LAN, Pages, a visitor asking one box, and
the person could publish, pull a plug and plug it back in. The target (`docs/target/`) has two
places joined over the internet, a visitor who stands at either, uplinks and cables to cut, a
device to add and invite, and below the fold the tail of every cable with one request followed
hop by hop. 0024 listed the routers' tunnels and two sites as not yet exercised in a tab. The
owner settled the default pace (four to one, decision 8) and that a long run prunes its history
rather than pausing (decision 9).

## Decision

### Two places run in a tab

They do, with nothing changed in a component or in wasmnet. `web/src/world.ts` is now the
`sites` scenarios' network (`scenarios/src/sites.rs`): a LAN switch and a home router per place
(`gw<s>`, masquerading, `gw0` forwarding the tunnel port to box 0's router), the routers on a
switch that stands for the Internet (10 ms a cable), each box with its system segment, its
system address, the app network, the store over HTTP, the layer 7 router and its site label;
box 0 reachable at `203.0.113.1:6081` and every other box joining with box 0 as its contact.
Shed and Barn are at home, Attic at the cabin; a fourth place on the shelf, at the cabin, is for
the box the person adds. Pages' two replicas spread one to each place (Shed and Attic at seed 1).

Where the page differs from the harness:

| The harness | The page | Why |
|---|---|---|
| fixed keys, written to each box's state disk before it starts, so a contact can name box 0's id | the boxes make their own keys; box 0 is made first, and the others once its `booted` line has named its id and it is a member | the stored key is the gossip crate's own encoding, which the page cannot write without a copy of it; reading the id is what a person would do |
| boxes added at fixed times by operator events | made by the page between two steps (`Network.device`), at the step after the line they wait for | the same instant in a replay, so the journal is the same |
| one client per place, doing the owner's puts and the visits | the owner's client at home, and a visitor's client at each place; visits go from the place the visitor stands at | the visitor moves |
| replicas given the boxes' fuel | nothing is metered in a page | as 0024 |

### What the person does

Every control is an action the run carries out at the end of the next step and records with
it (0027); a replay of the seed and the actions gives the same journal.

| The page | The run |
|---|---|
| Publish a headline | the owner's client puts a new `index.html` through Shed's store interface, `wait=safe` |
| Pull a plug, plug it back in | `stop-device`, and `link-state` down on the box's cable and its router's uplink; back: up, then `start-device` |
| Pull a network cable (click it), put it back | `link-state` on the same two links; the box keeps power and runs on alone |
| Cut a place off (click its link to the internet), join it again | `link-state` on the home router's cable to the Internet switch |
| Stand at home or at the cabin | the next visits go from that place's client to that place's box (Barn at home, Attic at the cabin), by its address; nothing tells the boxes |
| Add a box at the cabin | the page makes `n3` (Porch): its segments, the composed node, its disks and cables, box 0 as its contact; it boots and is not a member |
| Invite it | `invite` on Shed; the text it prints is given to Porch as `join <invite>` |

The visitor asks a box at its own place because decision 0023's front is not built. When that
box is off or its cable is out, the visitor's requests fail, and the page says so; it does not
act a failover out.

The added device's kind is data (`Box.added.kind`, today only `box`) and is drawn plainly (a
`plain` drawing, the name Porch). Labels for a phone or a tab, and what placement does with them,
are rung O5's.

The reader reads the new things from the run: a place cut off and joined from the action and the
boxes' `path ... via=none` and `via=direct` lines, a cable from the action and the others'
`health` lines, the new box from its `booted`, `joined` and every box's `member-added`. An
incident is now a power loss, a cable or a place; it ends when every box there is agrees again.

### How the page reads frames

The page wires the cables it draws (the visitors' cables, each box's own cable, each home
router's two cables) with capture on and the first 160 bytes of each frame kept: room for
Geneve, the inner IPv6 and TCP headers and an HTTP request line. A box's router's uplink, which
the shelf draws as part of the box's cable, is wired by the box's fabric and keeps wasmnet's
default (whole frames, gap 49).

The browser binding gives a link's whole capture so far as pcap-ng and nothing smaller. Reading
therefore costs what the captures have grown to, and the run (`web/src/frames.ts`) reads only
while the tail is on the person's screen (an `IntersectionObserver`), at most once per second of
virtual time and once per wall second, and once more when a visit is followed. Each read walks
the blocks it has not walked before, keeps each frame once (its sender's outbound record), and
decodes only those of the last 3 s and of the visits it still remembers.

What it decodes, and nothing more: Ethernet; ARP; IPv4 and IPv6; ICMPv6's neighbour discovery
and echo; TCP's ports, flags and payload length, and an HTTP request or status line when the
payload begins with one; UDP's ports; Geneve on the tunnel port (its tunnel id) and the IP packet
inside it, decoded the same way. Addresses are named by what the world says is at them, on the
cable's own place (both places use the same ranges): a box, a router, a home router, a client, a
system address's box, and an app address by the box whose replica printed it.

Not decoded, and shown as what it is: a link between nodes (TCP to port 7000, `link`, with its
flags and length; karyon's frames are not taken apart), a tunnel packet whose payload is not IP
(the routers' liveness and hole punching, `tunnel <id>, <n> bytes`), and UDP between the routers'
port 1024s (shown by ports and length).

### How a request is followed

When the run sends a visit, the reader opens it; until its answer is in, a frame belongs to it
if it is TCP to or from the visitor's client at its place's port 80, TCP between the asked box's
system address and an app address (its layer 7 router and a replica), or TCP between such a
replica and a store's port. Once the answer is in and read past, the visit's **journey** is its
frames in time order, the drawn cables they crossed in the order first crossed, and the app
addresses the box sent to that sent nothing back during the visit, whose frames are marked
"no answer". The tail lists the last visits, and keeps the last retried or failed ones longer, as
buttons; one clicked is pinned, its chain written as a line (`visitor → barn → shed’s web server ✕
→ barn → attic’s web server → attic → attic’s web server → barn → visitor · 200`), and "Watch it on
the shelf" lights its cables and runs a pulse along them.

### What is bounded, and to what

Everything the page keeps (the owner's decision 9):

| What | Bound |
|---|---|
| the story; "Everything that happened" | 200 lines |
| the visits (the tapes, the verdict) | 60 |
| the tail | 60 frames; 40 per read |
| the journeys | the last 20, and the last 6 retried or failed besides |
| a journey's frames; the visits waiting to be read | 160; 40 |
| a file's version hashes (and the texts and paths they name) | 8 |
| the run's lines kept for tests and the curious; memory reports | 3,000; 600 |
| names by address; replica addresses | 512 each |

The simulator's own growth is not the page's to bound: the frame log, the captures and the
journal are wasmnet's (gap 44, and 48 and 49 below). The pause at 2 GiB stays as the last resort.

### The pace

Four seconds of the boxes' clock per wall second by default (the owner's decision 8), with ½×,
1×, 2× and 4× offered and `?speed=` for any other.

### The description of the network

The page keeps its own copy, `world.ts`; another pair was changing `scenarios/`. Generating it
from a data file now would not have been cheap: the derivations (addresses by host number,
config keys, the contact) are most of the file. The shared form should be a small data file in
the tree (TOML or JSON): places (LAN, home router, site label, the page's name), boxes (device,
name, drawing, place, added), clients (role, place), the app (image, replicas, files), the box a
visitor at each place asks, and the latencies; with the derivations written once in Rust
(`scenarios/src/sites.rs` reads it at build time) and once in TypeScript, and a test on each side
that its derivations give the addresses and config of a golden vector checked in beside the file.

## Measures

One machine: a Linux environment with 24 threads, Chromium headless, the page served from
localhost, seed 1, the default pace (4×), the page's test from a clean copy.

| What | Wall | The boxes' clock |
|---|---|---|
| download and compile everything, to the run's start | 104 ms | |
| every box a member (Shed claims; Barn and Attic made once Shed is, and joined) | 652 ms | 650 ms |
| the first page served to the visitor at home (by Attic, across the internet) | 1.2 s | 2.4 s |
| Shed's plug pulled; the first visit after it, retried on Attic | | 4.65 s; 6.9 s (408 ms) |
| suspected; marked down; Barn stands in | | +4.5 s; +14.5 s; +44.5 s |
| Shed plugged back in; the three agree again | | 51.4 s; 54.0 s |
| the cabin cut off; the first visit at home after it, retried on Shed | | 87.65 s; +1.2 s (324 ms) |
| Attic has no path to Shed; Attic suspected; marked down (by Shed) | | +1.2 s; +4.0 s; +14.0 s |
| Barn stands in at home, and Shed takes a copy of each file | | +44.0 s |
| the visitor moves to the cabin; served by Attic | | 132.4 s; +0.1 s |
| the cabin joined again: paths direct; Barn steps back; one view | | 137.5 s; +0.45 s; +0.8 s; +2.5 s |
| Shed's cable out: marked down; back in: one view | | 140.95 s: +14.4 s; 156.4 s: +0.7 s |
| Porch added; invited; joined and listed by every box | | 158.7 s; 159.95 s; +0.24 s |

Every visit was answered: 45 of 45 after the plug, 45 of 45 at home during the cut, 5 of 5 at
the cabin. No visit was in flight across the cut in this run; in one run during development one
was, and was lost (decision 0026's finding). A replay of seed 1 and the eleven actions gave the
same journal digest (4,153 entries); replayed unpaced to 305 s, the boxes' clock kept moving
(29.0 s of wall time, no slow step).

**Reading frames**, with the tail on screen throughout: 24 MiB of captures read in 12 reads by
50 s of the boxes' clock, 229 MiB in 40 reads by 160 s, the last read about 11 MiB. That is the
cost gap 48 would remove; with the tail off screen nothing is read.

**The page's own memory**, at rest at 4× for ten minutes after the test, the shelf on screen:
its main thread's heap after a collection 4.23 MiB at the start, 4.79 to 5.22 MiB from the first
minute to the last; 1,740 DOM nodes at the start, 1,715 at the end; every history at or under its
bound (story 72, visits 60, tail 60, journeys 22, lines 3,000, memory reports 600).

**The simulator's memory** is what ends the run (finding 6):

| At rest, from | The boxes' clock | Simulator |
|---|---|---|
| start | 162 s | 128.9 MiB |
| +60 s | 403 s | 525.7 MiB |
| +120 s | 644 s | 941.3 MiB |
| +180 s | 884 s | 1,442.2 MiB |
| +240 s | 1,125 s | 1,806.4 MiB |
| +300 s | 1,275 s | 2,048.1 MiB: the page pauses the run and says so |

About 1.7 MiB per virtual second with four boxes. On the final commit (the system segments'
cables recording nothing) the same rest went from 122.3 MiB at 161 s to 1,947.3 MiB at 1,302 s
and paused within 360 s of the rest, the boxes' clock at 1,386 s; every check of the page's own
state passed, and the page answered every visit until the pause. An unpaced run of the three boxes of the start,
no actions, to 600 s: 635.5 MiB with the page's cables recording 160 bytes a frame, 586.0 MiB with
them recording nothing, 605.6 MiB as committed (the system segments' cables recording nothing):
about 1 MiB per virtual second, of which the page's own recording is under a tenth. Chromium's
renderer went from 0.76 GB to 2.6 GB with it.

At 1× (`SPEED=1 REST_S=600`, a clean copy, every check passed): ten minutes at rest kept pace
(602 s of the boxes' time in 600 s), every visit answered (60 of the last 60 each minute), the
page's heap 4.25 to 5.16 MiB and its DOM 1,818 to 1,712 nodes, the simulator from 118.3 MiB
(153 s) to 1,081.2 MiB (755 s), about 1.6 MiB per virtual second with four boxes; Chromium's
renderer from 0.74 to 1.76 GB. At that rate the 2 GiB pause would come after about twenty
minutes at 1× (an extrapolation).

## Findings

1. **O7's plug never took a cable down.** Link names are `<device>.<port>-<device>.<port>` (with
   `-<n>` for a second link between the same ports); O7 split them on `:`, matched nothing, and so
   only stopped the box. Its replicas, running on, stayed reachable. `world.ts`'s `linkEnds`
   reads them now, and pulling a plug takes the box's cable and its router's uplink down as the
   harness's `Unplug` does.
2. **The page's first message to the run had no effect.** Observed: with the tail on screen from
   the start, the run read no capture in the whole test (0 reads); the run registered
   its message handler only after building the network. Inferred: the kit drops messages that
   arrive before a handler; O7 sent nothing that early. The run now registers at once, keeps early
   messages, and acts on them when it starts stepping.
3. **A frame to a box that is gone crosses every cable of its place.** With a box's cable down,
   its switch forgets the port and floods frames for it, so an unanswered attempt is seen on the
   other boxes', the clients' and the home router's cables too. The journey shows them as crossed:
   they were.
4. **Reading frames costs what the captures have grown to** (gap 48): about 11 MiB copied and
   walked per read at 160 s of the boxes' clock, growing with the run. The page reads only while
   the tail is seen. With gap 48 met, a read would cost what was new.
5. **A visit in flight across a cut is lost** (decision 0026's finding, the owner's decision 6):
   seen in one run of the test during development, not in others, depending on where the cut
   falls between visits. The test counts the visits sent after the cut and prints the lost ones.
6. **At the default pace the simulator reaches the 2 GiB pause after about five minutes.** Two
   places make about four times the traffic records of one (1 MiB per virtual second with three
   boxes, 1.7 with four, against 0.26 for O7's one place), and at four to one that is 4 to 7 MiB
   a wall second. The page's own memory stays flat; the simulator's is the frame log and the
   captures of the links the boxes' fabric wires, which keep every frame whole and which the page
   cannot set (gaps 44 and 49). So the rung's "ten minutes at rest at the default pace" is not met:
   the run pauses, as the owner's decision 9 allows as the last resort, after 300 s of the rest
   (1,275 s of the boxes' clock). What could meet it: gap 49 (the page sets what the fabric's links
   keep, as it does for its own cables; how much that saves depends on how much of the growth is
   frame bytes and how much the frame log's records, which this rung did not separate), gap 44 (a
   bound on the frame log), or, for the owner, a lower default pace until then. At 1× the page
   ran its ten minutes (Measures).

   *Followed up 2026-12-02* (decision 0037): measured, about four fifths was the frame log and a
   fifth the captures. Both are rings now, and the simulator stays flat at rest.
7. **Within seconds of a cut, a box can replace its own replica twice, and its site-mate's layer 7
   router answers 502 and 503 meanwhile.** Seen once in the test, then replayed exactly (seed 1;
   publish at step 77, unplug Shed at 123, plug it at 1,080, cut the cabin at 1,759; replay to step
   1,950). Observed: after Shed had been unplugged and plugged back in, and 3.35 s after the cut,
   Shed printed `replica-start` for `web-1-5` (91,001 ms), and 3 s later for `web-2-6` (94,001 ms);
   Barn's router tried Shed's replica, `connect timed out`, and answered `502`
   `no-replica-could-be-reached` (92,804 ms, one try), then `503` `no-live-replica` (93,504 ms),
   then 200 from `web-2-6` (94,530 ms). Four visits at home went unanswered in that run, none in
   others. Not explained here: why Shed's app host started new replicas while Attic was not yet
   suspected. It is the node's (the reconciler and the app host), not the page's; a scenario
   could pin it with the same history (a box unplugged and back, then its site cut off). The test
   prints such visits and requires every answer to come from home and the last ten to be answered.

   *Followed up 2026-12-01 (the owner's decision 18): not reproduced natively.* The history is a
   scenario of its own, `a_box_back_then_its_site_cut_off` in `scenarios/tests/sites.rs`
   (`sites-replaced-*`): three boxes as the page has them, Pages applied at 10 s, a home box
   unplugged 2.3 s later and plugged back in after 47.85 s, the cabin cut off 34 s after that,
   the page's offsets kept. Tried, each at seeds 1 to 16 (64 runs), with nothing started at home
   before the cabin's box was suspected (4.4 to 4.5 s after the cut) and every visit at home
   answered:
   - Shed (box 0) unplugged, and Barn (box 1) unplugged. With the harness's fixed keys the home
     replica is on Barn, so only the second puts a replica on the box that goes; it stands in on
     Shed at about 57 s and steps back at 60 s, as it should.
   - The box's replicas stopped with it (the harness's unplug), and left running behind its dead
     uplink until the box boots and removes them (the page's unplug,
     `Sites::unplug_keeps_replicas`).

   What the page's names say, read now: a replica is named `<app>-<incarnation>-<id>`, with the
   node's gossip incarnation and an id that the reconciler counts from 0 at each boot. `web-1-5`
   and then `web-2-6`, three seconds apart on Shed, mean that Shed's reconciler had started five
   replicas since its boot, and that Shed's incarnation rose from 1 to 2 without a boot. A first
   boot is incarnation 1, so after being plugged back in Shed should have been at 2. Only one rule
   raises an incarnation within a boot: gossip's "a beat of its own later than its own", which
   fires when a node booted from state older than its last boot. Inferred, not shown: in that run
   Shed's restart did not see its last stored gossip state (the page's disks or its stop and
   start), it reused incarnation 1, its endpoints and replicas looked like those of its earlier
   boot to the others, and the jump to 2 at 94 s retired them all at once. The harness's boxes
   always boot from what they last stored.

   Recorded for next time: the node now prints `incarnation-raised from=<a> to=<b>` when its own
   incarnation rises within a boot (`components/bramble-node/src/gossip.rs`). When the page meets
   this again, keep from that run: each box's `booted` and `incarnation-raised` lines, every
   `replica-start`, `replica-stop`, `replica-failed` and `app-withdraw` on the box from its boot to
   the cut, its `health` lines, and the disk events (`disk-lost`) around its unplug and plug.

## What was not chosen

- **The harness's fixed keys**, preloaded on each box's state disk. It needs the gossip crate's
  stored state, which only Rust writes; `xtask web` could stage it, but reading box 0's id from its
  own line is shorter and is what the page shows anyway.
- **Reading every capture every step.** It is the simplest, and at four to one after a few
  minutes it would copy tens of MiB many times a second.
- **Decoding the links between nodes.** karyon's framing and the node's channels could be taken
  apart, but the page would then own a second copy of both; the tail says "between nodes".
- **The journey from the run's lines alone** (`ingress-retry` and the answer's `instance`), as O7
  animated it. It says which boxes were asked, not which cables carried what; the frames do.
- **A failover for the visitor** when the box it asks is gone. Decision 0023's front does that; it
  is not built, so the page shows the failure.
