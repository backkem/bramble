# 0110. A box at rest

Status: accepted, 2026-12-26. Builds on 0051 (the paced run), 0067 (the meeting), 0025 (pair tunnels), 0031 (labels) and
answers what 0106 left open: where the instructions of a box at rest go.

## Question

A box of the owner's mesh in which nothing happens computed some 800 million units of fuel a minute and woke its machine about
twenty times a second. On a phone that is the battery. What does it do, and what of it is needed?

## What was found

Two `brambled` boxes of one owner that met at a relay, after a minute, for a minute, with every step of the host's loop and every
frame of the fabric written down. The box that keeps the door, before:

| Why it woke | Wakes a minute | Fuel, millions |
|---|---|---|
| the pair tunnel's check, every 500 ms from either end, whatever else crossed it | 260 | 137 |
| gossip's beat, once a second each way | 120 | 159 |
| the links' ping, once a second (karyon's) | 60 | 156 |
| their acknowledgements | 60 | 72 |
| the meeting asking its node what it holds, every 2 s | 30 | 85 |
| the meeting device alone: the join room's keys twice a second, timers of deadlines since put off | 270 | 2 |
| the node alone | 177 | 27 |

Beside these the loop made some 1,700 steps that had nothing to do, each right behind another: what a device wakes of itself
while it runs was taken for a wake from outside. A box alone in its mesh, with no meeting, was at rest already: 60 wakes, 12
million.

## Decision

A box wakes for something that happened or is due, and for nothing else.

- **The host's loop** (`bramble-native-host`, `pace`). It waits by its input channel's own timeout, one wait and no thread a timer; an
  event that was put off wakes nobody. On Windows, where that timeout is up to 16 ms late, a thread sleeps the last 20 ms. A wake on the
  loop's own thread while the network runs is part of that run and makes no step.
- **What the box holds** is answered when it changes. The meeting sends the tag of the answer it has and lets its node wait up
  to a minute: `If-None-Match` (RFC 9110, section 13.1.2) with `Prefer: wait=60` (RFC 7240, section 4.3), `304` when it is
  still the same (`docs/protocol.md`). It asks no more often than every 2 s, so a box that takes many objects says so as it did.
  The store counts the changes of what it holds; its test harness holds that count to what is held after every input of every test.
- **A link's timer** (`bramble-peers`) goes when its deadline is put off by 20 ms or more. The slack is for a link in full use: a new
  timer for every datagram costs more than one wake too many.
- **The join room's two keys** are looked at once a second while no room is open, twice a second while one is. Not less often:
  the owner looks at an empty dialog meanwhile.
- **The tunnel's check** (wasmnet's router, `tunnel`): one is sent when for `keepalive` nothing came from the peer **or nothing
  went to it**. Packets both ways say what a check would, and hold a home router's mapping open; one way alone does not (RFC
  4787, REQ-6). [`PAIR_LIVENESS`](../../components/bramble-node/src/tunnels.rs) is as it was, 500 ms and 1,500 ms from the last
  thing heard, so a dead path is left as soon as before.
- **The uplink's driver** (wasmnet) keeps one timer, for the earliest deadline as it is now, and lets the router's go when the host has
  it. An old timer had also hidden a fault: after a reset, which calls for no answer, nothing told the driver to look at its flows
  again. The engine says now when a flow changed.
- **The low power label** (0031) can be stated by a host (`Settings::low_power`, `bramble_box::Parts::low_power`), and is not unless
  it does. Placement takes such a box last, for what the others are too few to hold or run. So the iPhone's app states it, whose box sleeps with its
  screen; **the Android app must not**: its box is often the only one that lasts beside a tab, and what the mesh keeps belongs on it.

## After

The same two boxes after a minute, for a minute, by the measure below; the wakes by the instruments of the first table, 20 s
times three. A wake is a step more than 1.5 ms after the one before it, so one the machine may have slept before.

| A minute of a box that met another | Before | After |
|---|---|---|
| steps of the host's loop | 3,300 | 1,000 to 1,200 |
| wakes | 1,170 | 710 to 730 |
| ... for the tunnel's check | 260 | about 45 |
| ... for the question what the node holds | 30 | 1, as its wait ends |
| ... of the meeting device alone | 270 | about 60 |
| fuel of the box that keeps the door, millions | 790 | 590 |
| fuel of the other, millions | 670 | 480 |
| a box alone: steps, fuel | 60, 12 | 61, 12 |

What is left is the protocols': the beat, the ping, their acknowledgements, SCTP's own, ICE's checks.

**The bound.** `crates/brambled/tests/at_rest.rs` holds each box of a met pair under 2,200 steps a minute, about twice what it makes,
counted for 20 s after 20 s (about 50 s with the meeting); its ignored measure prints the numbers above.

## Not chosen

- **Longer periods** of gossip, the failure detector, the pair tunnel or the relay's idle bound: how soon a lost box is seen is what they are.
- **karyon's ping every 5 s.** The next candidate, by its numbers: about 45 wakes and 125 million units a minute of the box
  before. A session whose other end is gone without a word would end after 15 to 18 s, not 4 to 6. It is left as it is:
  when a session ends touches what covers for it, and wants the long tests.
- **A tunnel that sends no check while it only hears**, which is a little less still: the peer would be known alive, and this end's
  mapping could lapse in the home router unseen.
- **A watch on the meeting's disk** in place of the look at its keys: `wasi:keyvalue` has one, no host of ours serves it, and it is
  sixty cheap wakes.

## Open

- What a phone's battery says. All numbers are a PC's, by count and fuel.
- A tab's meeting device still reads what its place holds from its disk every 2 s; a tab in the background is slowed by its browser.
