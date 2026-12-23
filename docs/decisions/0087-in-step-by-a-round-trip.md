# 0087. In step by a round trip: the stamp is when our own beat left

Status: accepted for the in-step rung (before E2 links a phone to anything), 2026-12-22. Mends
`spec/freshness.md` ("In step"), which decision 0007 measured; builds on 0081 (the digest in
every heartbeat) and on wasmnet's wall step (`docs/wasmnet-needs.md`, 76).

## Question

A `fresh` grant lets an ask through only if the box was in step with a member at t − d or later.
Gossip said "in step" when a member peer's last digest equalled ours, and the node stamped its
core with the wall clock *at that moment*. But the digest is as old as the heartbeat that carried
it, and that heartbeat may have waited: on a slow link, in a socket buffer and the pacer's channel
of a host stopped by a laptop's lid or a debugger, or in a link's state compared again when our
own digest moved. Every one of those stamps "now" on a word from the past. How is the stamp made
true, on a box whose own clock stops while it sleeps?

## What the simulator showed first

I41, "in step is true" (decision 0007, "In step, checked"): a core stamped at t on peer p's word
holds the record set p held at t or later, read from p's own digest history. Before this mend:

- An ordinary mesh: 127 of 154 runs (two seeds of each scenario) stamp late, the latest of a run
  0 to 38 ms (about 20 ms typically): a link's delay, a peer whose digest moved while its
  heartbeat was on the way. Against the shortest bound worth stating, 10 s, that weighs little;
  it is the measure of the fault without a sleep.
- `in-step-on-a-slow-link`, 3 s each way: 2.1 s late (its first form, three boxes; a fourth near
  boxes 0 and 1 was added after, for the core's latest stamp).
- `a-frozen-box`, a box frozen for 60 s with its frames waiting and a taking back made meanwhile:
  at the thaw the waiting heartbeats stamp it in step with peers that moved on 50 s before, past
  the taking back it does not hold. A `fresh` grant of any bound under 50 s was let through.

## Decision

1. **The echo.** A heartbeat carries the beats it knows, the lowest node ids that fit and the
   sender's own; so it carries the recipient's own beat as the sender last heard it. That is the
   echo. A link keeps it beside the peer's digest, both from the same heartbeat. A hello or a
   `digest` message tells a digest and no echo: it clears the echo, and gives no stamp until the
   next heartbeat, at most a second later. Past what one heartbeat holds (about 1,260 nodes) each
   recipient's heartbeat is made to carry its own beat. No byte on the wire changes and gossip
   keeps its version.
2. **The ring.** Gossip remembers the first sending of each of its own last 64 beats (about a
   minute): incarnation, counter, and the caller's wall clock then, a `Stamp` it is handed with
   every call and never compares or computes with. A beat sent again (at a link's start) keeps
   its first time, the earlier and so the safe one.
3. **The stamp.** On equal digests with a member, gossip says `InStep { peer, sent }`, as
   before; `sent` is that beat's wall reading if the echo is of its current incarnation and in
   the ring, and none otherwise. The node hands a stamp to `Core::in_step(sent)`, and nothing
   for none; the simulator does the same. The evaluator is unchanged, and the core changes by a
   word: it keeps the latest stamp it was given, not the last. Until this mend every call's stamp
   rose, so the two were one; now a peer on a slow link echoes an older beat than a near one, and
   keeping the last would set a well linked box back by every slow echo (one near peer and one
   12 s away: a `fresh` of 10 s refused once a second). The box's wall clock does not go back
   while it runs, so the larger reading is the later moment (`bramble-access`'s
   `a_slow_peers_older_stamp_sets_nothing_back` and its law; `bramble-sim`'s
   `a_box_near_one_peer_and_far_from_another_is_as_fresh_as_the_near_one`). The fact
   without a time still counts where no time is read: a box that awaits its owner's crossing
   and is no member sends no beat, so it is never stamped, and says `crossing-left-out` on the
   same sets as before (decision 0081, section 4; `bramble-node`'s
   `boxes_of_version_2_cross_by_the_owners_records_at_one_box`, which a stamp alone failed).
4. **Why it holds.** The peer heard beat k after this box first sent it, at `sent`; the
   heartbeat that echoes k was sent after that, and its digest is what the peer held then. So
   the peer held this box's record set at a time not before `sent`, however late the heartbeat
   is handled: on a slow link, after a freeze, at a reconciliation's end, at a change of our own
   digest compared again with the stored one. `spec/freshness.md` says so: "holds all that a
   member held at a time not before t − d".
5. **What gives no stamp**: no echo, an echo of another incarnation, of a counter never sent or
   of one older than the ring. Never "now". A peer of an older release in a mesh past what one
   heartbeat holds may not echo this box at all, and then `fresh` refuses there: the safe side.

## Why not an age

The first proposal stamped `wall now − (now − first sending)`, the age by gossip's own clock. That
clock is the box's virtual time, which stops while the machine sleeps on Linux, Android and macOS:
a phone that sent beat k at 12:00:00, slept an hour, woke with its wall clock stepped to 13:00:00
and handled the waiting heartbeat a second later reads an age of one second and stamps 13:00:00.
The truth is 12:00:00; the hour is lost and `fresh` is let through as before. The simulator now
stops a frozen box's clock as those systems do (`FrozenClock::Stops`; `RunsOn` is Windows'), and
the age is kept as a deliberately wrong machine (`bramble-gossip`'s test-only `mutation`,
`StampByAge`): `bramble-sim`'s `tests/attacks.rs` holds that I41 catches it in `a-frozen-box` and
that it passes where the clock runs on, which is why the simulator had to stop the clock first.
A stamp is a reading of the wall clock, never a difference of virtual time.

## Consequences

- **The longest gap of a linked box** grows from about 1.0 s to about 2 s and a link's delay: a
  stamp is as old as our beat the peer last heard. Measured (`fresh`, three seeds): 2,006 to
  2,017 ms, where it was 988 to 1,002; the box cut off 4,500 s, 4,503 s. 10 s stays the shortest
  bound worth stating: it leaves a linked box about eight heartbeats lost before it refuses.
- **A wall clock stepped forward for another reason** (NTP, a clock set by hand): the stamps
  already kept look older by the step, and `fresh` refuses until the next round trip, a second
  or two later. Safe. A clock set back makes them look younger by as much, as any wall reading
  does: the price decision 0086 states for a clock set by mistake.
- **A lying member** can echo a real, old beat with its true digest (an older stamp: safe), or
  our latest with a digest it never held: that is `spec/freshness.md`'s item 3, a dishonest
  member, unchanged. An echo of a counter never sent or of another incarnation stamps nothing
  (`bramble-gossip`'s `an_in_step_is_as_old_as_the_beat_it_echoes_and_a_lie_stamps_nothing`, and
  the simulator's `a-liar-in-the-mesh`, whose forged heartbeats carry exactly those echoes, under
  I41).

## Ages in virtual time elsewhere, listed and not mended here

What else in the node measures an age by virtual time for a decision a wall clock bounds (read
2026-12-22; components read `wasi:clocks/monotonic-clock` as virtual time, the wall clock as
`system_clock`):

- **The out rules' cap an hour** (`components/bramble-node/src/forward.rs`, the request's and the
  tunnel's `Count::take(cap, cx.ms())`; `bramble-out-rules`' `rule.rs`, `HOUR_MS`), the sign-in
  device's tunnel rule (`cap=60`) among them: counted in virtual time, so the hour before a sleep
  and the hour after it are one window. Harmful the safe way: fewer let through than the bound,
  and a `retry-after` that overstates the wait. Decision 0074 means an hour of the wall clock.
- **The meeting's timer** (`components/bramble-meeting/src/component.rs`, `wait`): a wall
  deadline (the capability's renewal, the relay's `expires_at`, the door's and the bell's) turned
  into a monotonic wait, so it fires late by a sleep unless another event wakes the loop. The
  capability itself ends by the wall clock; nothing is accepted past it, a renewal comes late.
  This is E2's first question (a rung of the Android app's plan). Mended by decision 0088: the wait is by
  the wall, a slice of 5 s at a time.
- **mDNS's cache** (`components/bramble-mdns`, the browser's 120 s): a box heard before a sleep
  counts as present for up to 120 s of waking time.
- **A tunnel's life and a socket's idle bound** (`forward.rs`, `TUNNEL_LIFE` 300 s,
  `SOCKET_IDLE` 120 s), **the sign-in device's wait for a code** (the device's own, decision 0091,
  10 min), **the native host's LAN peers** (`edge.rs`, `HEARD_FOR` 10 s) and **a stand-in's 30 s**
  (`bramble-apps`' reconciler): each runs on after a sleep as if none had passed; safe, a little late.
- Already on the wall clock: signed requests and their replay window (decision 0075, 15 min), the
  edge's leases and secrets, federation's and the sign-in lease's renewals, the meeting's place,
  session and capability, the relay's sessions, the state map's versions, certificates. The access
  core's evaluator compares `until`, `not-before`, `rate` and `fresh` on the `now` it is handed,
  unix milliseconds; no part of the node asks it with a time yet, and the caller that does must
  hand it the wall clock.

## Not chosen

- **The node keeps the ring**, gossip saying `InStep { peer, counter }`: two copies of the same
  bookkeeping, the node's and the simulator's. Gossip keeps the opaque reading instead, one piece
  of code for both.
- **A beat in `hello` and `digest`**: new bytes on the wire for a stamp the next heartbeat gives a
  second later.
- **A timestamp on the wire**: the peer's clock is not ours, and the stamp is about our own beat.
