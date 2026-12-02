# 0007. Simulator: one schedule, a host that keeps the contract, invariants from outside

Status: accepted for rung 3 (`bramble-sim`). Amended when beats came to carry their age: the
stale-beat finding is fixed, I4 checks the exact bound, `unplugged-in-churn` and M9 are new.

## Context

Rung 3 runs many `bramble-gossip` machines under faults and checks that the mesh behaves
(PLAN M1.4 and M2). The machines are sans-IO, so the simulator is their host: it supplies time,
random bytes and stored state, and carries out their outputs. It must be deterministic (a run
is a pure function of the scenario and one RNG seed), fast enough for thousands of seeds, and
honest about the host contract `bramble-gossip` states, or what it finds is about the
simulator, not the protocol.

## Decisions

### A scenario is plain data

`Scenario`: a node count, a `Topology` (mesh, line, star, or listed pairs), a `Network`
(per-link latency, jitter, handshake time, how late each end learns of a drop, disk write
time), random `Faults`, a script of timed `Action`s and the `Expect`ations for the end. Nodes
are numbers and invites are names the script gives them. Nothing names the engine, so the same
script can later drive real components on the wasmnet simulator.

The owner's commands wait for their preconditions as an owner would: an invite is asked of a
node once it is a member, a join is given once the invite exists, and a command to a node that
is off is given again when it is on. A command whose reply was lost in a crash is given again.

### One schedule, virtual time, one thread

A run is a queue of happenings ordered by (virtual ms, sequence number): deliveries, link
changes, ticks, commands, write completions, power changes, random faults and periodic checks.
Every random choice comes from one SplitMix64 stream seeded by the RNG seed, with integer
arithmetic only (no floating point, so every platform draws the same numbers). Collections are
ordered. The runner spreads runs over threads, never one run.

The trace hash is SHA-256 over every input, output and fault in order, with message bytes.

### The host contract, kept

- **Links.** Each possible link has a latency drawn once and per-message jitter; a message is
  never delivered before an earlier one on the same link. A link comes up after a handshake
  delay once both ends may link (topology, cuts, partitions, power); both ends get `PeerUp` at
  that instant, in a random order. When a link drops, messages in flight are lost and each end
  gets `PeerDown` after its own delay. A sleeper's dead links are reported when it wakes.
  A node's `Close` drops the link and keeps it down for 5 s (as admission control would).
- **Persist before send.** A `Persist` is a write that takes 1 to 10 ms; the host holds the
  call's reply, sends and closes, and any further input, until the write is durable.
- **Ticks.** Each node is ticked at its `next_deadline`.
- **Random bytes.** Keys, nonces and token ids come from the RNG stream.

### Faults

| Fault | What it does | What it does not capture |
|---|---|---|
| Link flap | a link drops for a while, at random | partial loss on a live link (the transport is reliable) |
| Cut, heal | a scripted link drop | |
| Partition | scripted groups, or random two-way splits | asymmetric reachability (A hears B, B not A) |
| Latency change | a link gets a new latency | bandwidth; a message's size does not slow it |
| Sleep | the node is frozen, its links drop, it wakes to a later clock | a write interrupted by sleep (it completes) |
| Crash, restart | memory lost; a write in progress is lost with what waited on it | a write torn half way (writes are atomic) |
| Crash during a write | the next write is lost, with its reply and sends | |
| Broken disk (off by default) | on restart the disk returns garbage or nothing | partial corruption that still decodes |

A node whose disk returns garbage or nothing cannot boot from it (`Error::Stored`, or no
state). The simulator's host then boots it as a new node: **its key is lost, and with it its
identity, its grants and its membership.** The old node id stays a member in every view,
`down` for good (until removal, rung 4). The box is a stranger: the owner must invite it
again, and it joins as a new member. The `wiped-box` and `garbage-disk` scenarios do exactly
that and pass.

## Invariants and their bounds

Ground truth is taken from outside the machines: the links and power the simulator controls,
the invites the owner handed out, and the union of all grants any node holds. Bounds use the
gossip intervals (heartbeat `hb` 1 s, suspect 5 s, down 15 s), `L` = the slowest link latency
plus jitter, `W` = the slowest write, `hop = hb + L + W`, `n` nodes, and a margin of 100 ms.

| | Invariant | When it is checked | Bound |
|---|---|---|---|
| I1 | Convergence: all live members hold one digest | every 100 ms, once the live members are connected (through nodes of the mesh) and nothing changed (links, power, grants, commands) | `hb + n·(5L + 2W) + margin` after the last change |
| I2 | Validity: an independent walk of every new grant set finds each grant admissible, each member a chain of effective grants to the claimed seed, no token reused for another node in one causal line, every `Add`'s invite given to its subject by the owner, and the same members as `resolve` | on every new digest | — |
| I3 | Growth: a grant set never shrinks; a call that changes it persists in the same call; a restart holds at least what was durable on its disk, with the same key | on every change, and every boot | — |
| I4 | Health, reachable: a member `x` reachable from `y` over member links since `t` (at most `h` hops) is not `down` at `y` | every 100 ms, and on every health event | `t + h·hop + 2L + W + margin` |
| I4 | Health, reachable and close: as above, `up` (and never reported `suspect`) when `h·hop + hb + margin < suspect` | same | same |
| I4 | Health, silence: a node sees `x` `up` only before `F + suspect`, whatever links and power did | on every health event (exact) and every 100 ms | `F + suspect` (`+ margin` every 100 ms) |
| I4 | Health, silence: `down` | every 100 ms | `F + down + margin` |
| I4 | Health, order: never `up` straight to `down` | on every health event | unless the node was frozen for over `down − suspect` |
| I5 | Traffic, always: per node | every 10 s window | `10·n + 20` messages/s and `2,048·n + 16,384` bytes/s |
| I5 | Traffic, quiet: only heartbeats, one per member peer per interval, each `≤ 36 + 52·n` bytes for the `n` members the sender holds | 10 s windows that start a convergence bound after the last change | as `bramble-gossip` states |
| I6 | Determinism: the same scenario and seed give the same trace hash | `--twice`, and in the tests | — |
| I7 | Invite secrecy: a join goes only to a member of the invite's mesh | every send | — |
| I8 | Key secrecy: no message holds the sender's secret key | every send | — |
| | Liveness: no machine panics (the runner reports it with its seed), no machine asks to be ticked again at an instant without its deadline moving | every tick | 1,000 ticks at one instant; 20 million happenings a run |

`F` is kept per node and member, from ground truth: the latest moment at which any beat of
`x` the node has been handed can have risen. A member sending a heartbeat at `m` puts its own
beat in at `m`; every heartbeat carries, from outside the machines, its sender's `F` for every
member, and the receiver raises its own to that plus the heartbeat's real delay (from the call
that made it, through any write it waited behind and the link, to the call that took it in).
A boot clears a node's `F`. Nothing reads the ages in the bytes: if the machine's moment is
ever later than `F`, the machine made a beat look younger than the delays allow. This is the
gossip crate's bound ("a member silent since `T` is not `up` after `T + suspect + D`") checked
exactly, with no allowance for links that come and go: partitions healing, nodes booting and
chains of reconnections all fall under it. The margin on the 100 ms check is for the node's own
timer, which may wait behind a write; the check on health events needs none.

(The first version of this check allowed for stale beats: when the listeners of `x` merged
again, each inherited a further `(n−1)·hop + suspect`. That allowance is gone with the finding
below fixed; see "Findings".)

Scenarios also state expectations for the end: who is a member everywhere, who is not, and
that a token conflict is held and was reported by every live member.

## Scenarios

`bramble_sim::matrix()`, 20 scenarios on the default network (1 to 20 ms per link, 5 ms of
jitter, 50 to 500 ms handshakes):

| Scenario | Nodes | What happens |
|---|---|---|
| `second-box-2`, `-3`, `-5`, `-9` | 2, 3, 5, 9 (mesh) | claim, invite, join, all joins at once |
| `second-box-line-5`, `second-box-star-9` | 5 (line), 9 (star) | the same; joins and health through intermediaries |
| `unplugged-box`, `unplugged-box-line` | 5 (mesh, line) | a member crashes for 25 s and comes back without an invite |
| `unplugged-in-churn` | 6 | a member is unplugged just as a partition heals; three others restart in turn, the mesh splits and heals again, links flap throughout; it comes back at 30 s |
| `unplugged-mid-write` | 5 | a member crashes during the write a new member's `Add` causes, losing it and the sends behind it |
| `unplugged-mid-join` | 5 | a new box crashes during the write that makes it a member, and boots again still joining |
| `wiped-box`, `garbage-disk` | 4 | a member's disk returns nothing, or garbage; it comes back as a stranger and is invited again |
| `sleeping-laptop`, `sleeping-laptop-line` | 5 (mesh, line) | every node asleep 30% of the time (measured 29.9%), a late join |
| `split-house` | 8 | the mesh splits in halves; each half issues and uses an invite; heal |
| `join-during-split` | 8 | a box joins one half with an invite from the other; another with an invite from a member admitted on the other side during the split (refused, inviter unknown, until the heal) |
| `one-token-two-boxes` | 7 | one invite used on both sides of a split: both stay, every member reports the conflict; a third box with the token is refused |
| `rough-weather-5`, `-9` | 5, 9 | flaps, random partitions, random crashes, a slow link, a cut link, two late joins |

## Measures

Over 10,000 RNG seeds spread over the matrix (500 per scenario), as p50 / p90 / p99 /
max. "Admit" is the owner's join command to the node's `Joined`; "detect" is a node crashing or
falling asleep to each live member reporting it `down`; "idle" is bytes per second one member
sends in a quiet ten-second window.

| Scenario | Admit (ms) | Detect down (ms) | Idle (B/s/node) |
|---|---|---|---|
| second-box-2 | 135 / 229 / 301 / 345 | | 140 |
| second-box-3 | 127 / 216 / 277 / 330 | | 384 |
| second-box-5 | 120 / 186 / 245 / 283 | | 1,184 |
| second-box-9 | 108 / 152 / 200 / 255 | | 4,032 |
| second-box-line-5 | 295 / 493 / 632 / 778 | | 592 |
| second-box-star-9 | 125 / 246 / 317 / 360 | | 504 (leaf), 4,032 (hub) |
| unplugged-box | 120 / 186 / 247 / 310 | 14,434 / 14,501 / 14,563 / 14,592 | 1,184 |
| unplugged-box-line | 300 / 493 / 641 / 777 | 14,578 / 14,687 / 14,775 / 14,843 | 296 to 592 |
| unplugged-in-churn | 115 / 171 / 228 / 277 | 14,440 / 14,505 / 14,694 / 14,978 | 1,740 |
| unplugged-mid-write | 118 / 202 / 283 / 336 | | 1,184 |
| unplugged-mid-join | 108 / 184 / 257 / 312 | | 1,184 |
| wiped-box | 109 / 182 / 244 / 295 | | 888 |
| garbage-disk | 114 / 189 / 261 / 305 | | 888 |
| sleeping-laptop | 112 / 193 / 277 / 16,051 | 14,179 / 14,944 / 18,052 / 19,946 | 1,184 |
| sleeping-laptop-line | 217 / 443 / 16,855 / 28,477 | 10,556 / 14,836 / 17,836 / 19,727 | 592 |
| split-house | 105 / 160 / 218 / 266 | | 3,164 |
| join-during-split | 116 / 17,040 / 17,125 / 17,211 | | 3,164 |
| one-token-two-boxes | 111 / 180 / 255 / 312 | | 1,740 |
| rough-weather-5 | 110 / 202 / 1,678 / 23,416 | 14,468 / 14,901 / 14,997 / 15,128 | 1,184 |
| rough-weather-9 | 104 / 163 / 228 / 24,066 | 14,491 / 14,905 / 14,992 / 15,013 | 4,032 |

Detect down before beats carried their age (the first matrix, 19 scenarios, with 10,000 RNG
seeds spread over it), where it changed:

| Scenario | Detect down (ms), before | After |
|---|---|---|
| unplugged-box-line | 14,644 / 15,479 / 15,610 / 15,677 | 14,578 / 14,687 / 14,775 / 14,843 |
| rough-weather-5 | 14,534 / 15,376 / 19,340 / 21,674 | 14,468 / 14,901 / 14,997 / 15,128 |
| rough-weather-9 | 14,576 / 15,754 / 20,181 / 24,537 | 14,491 / 14,905 / 14,992 / 15,013 |

On a line the relays' wait no longer counts as fresh (the p90 drops by 0.8 s), and under churn
the tail of stale beats revived by reconnections is gone: the worst case falls from 21.7 and
24.5 s to just over 15 s, the `down` interval after the last beat plus the delivery delay. In
the mesh (`unplugged-box`) nothing changed. In the sleeping scenarios the tail is the observer's
own sleep (a node asleep when another vanishes reports it on waking), as before.

In `unplugged-mid-join` the admission time is to the first `Joined`, whose write the crash then
loses; the box boots again still joining and finds its `Add` within about 200 ms of the restart.

Admission takes about one round of sync and a join exchange; the long tails are a joiner, or
every proven member near it, asleep or cut off (a line of sleepers), and in `join-during-split`
the box whose inviter is unknown on its side until the heal at 25 s. Detection sits just under
the 15 s `down` interval after the last beat, plus the hops. Idle traffic is exactly the
crate's bound, `p · (36 + 52·n)` bytes per second for `p` member peers and `n` members (in
`wiped-box` the old identity is a member too: 888 B/s, where it was 684 when only beats
believed `up` were relayed). The busiest node in any
window sent at most 21 messages and 6.9 kB per second (`second-box-9`, eight joins at once),
against a budget of 110 messages and 34 kB.

Speed (24 threads, release): a run takes 1.3 ms (`second-box-2`) to 92 ms (`rough-weather-9`,
150 s of nine nodes). 10,000 runs spread over the matrix take 8.6 s; the full matrix at seeds
0..1000 (20,000 runs) takes 17 s, so every scenario at all 10,000 seeds would take about three
minutes. Until a heartbeat's node ids were looked up among the known members instead of each
being checked as a curve point while decoding (only an id the node does not know is checked
now), that check was most of the time: 32 s and 64.5 s for the same two runs, 490 ms for a
`rough-weather-9` run.

## Mutation check

Each mutation was an uncommitted one-line edit, run over the matrix at seeds 0..100 (100 seeds
of each scenario; M1 to M8 on the first matrix of 19 scenarios, M9 on the 20), then reverted.
"First caught" is the first seed at which a scenario failed. Every mutation was caught at seed
0 somewhere.

| | Mutation | Caught by | Where | First caught |
|---|---|---|---|---|
| M1 | Grant sync broken: `consider_sync` never asks | expectation (the joiner is no member at the end) | all 19 scenarios, every seed | seed 0 |
| M2 | Suspect timer broken: `suspect` after one heartbeat interval instead of five | I4 (reported `suspect` while reachable over one hop) | all 19, every seed | seed 0 |
| M3 | Persist skipped when the grant set grows | I3 (a change without a persist) | all 19, every seed | seed 0, at the claim |
| M4 | Beats not relayed: a heartbeat carries only the sender's and the receiver's beat | I4 (reachable over two hops, still `down` or `suspect`) | the six with a line, a star, or partitions | seed 0 |
| M5 | Membership proof skipped: the invite goes to any peer that names the mesh | I7 (invite shown to a non-member) | 17 scenarios, 1,207 of 1,900 runs; not `second-box-2` (one joiner) or `second-box-star-9` (joiners linked only to the member hub) | seed 0 (seed 4 in `second-box-3`) |
| M6 | A new digest not announced to peers | expectation (a joiner never learns its `Add`), and I1 | the three line scenarios | seed 0 (seed 6 for I1 in `sleeping-laptop-line`) |
| M7 | `bramble-membership`: a member admits with a token already used for another node | I2 (an `Add` whose causal past shows the token admitting another node) | `one-token-two-boxes`, every seed | seed 0 |
| M8 | Beats compared by counter only, ignoring the incarnation | I4 (a restarted node reachable but `down` or `suspect`) | the crash scenarios: `unplugged-box`, `-line`, `-mid-write`, `rough-weather-5`, `-9` | seed 0 |
| M9 | Beat ages ignored: a receiver takes every beat as risen on arrival (`Moment::before(now, 0)`) | I4 (a node sees a member `up` after the latest beat that could reach it, plus its delays, plus `suspect`) | 12 scenarios, 1,199 of 2,000 runs; not the six `second-box` scenarios, `unplugged-box` or `unplugged-mid-join`, meshes where every beat that matters arrives first hand. Also the law `a_silent_member_is_never_up_after_suspect_whatever_reconnects` and the example `a_beat_counts_from_when_it_rose` | seed 0 |

M6 is only caught on lines: in the mesh scenarios every joiner still became a member and the
digests still agreed within the bound, so there the announcement only saves time (heartbeats
carry the digest too). M4 is only caught where some member is two hops from another. That
is what the line, star and fault scenarios are for; no mutation went uncaught. M9 also shows why
relaying every held beat needs the age: in `wiped-box` a box's old identity, gone for good, was
kept `up` indefinitely by its last beat passed back and forth, each copy taken as new.

## Not modelled

- **Loss, duplication or reordering inside a link.** The transport is reliable and ordered
  (PLAN D7); only a whole link drops. A link carries any amount at once: no bandwidth, no
  queueing, no head-of-line blocking from a large grants message.
- **Asymmetric reachability.** Links are up or down for both ends at once (each end may learn
  of a drop at a different moment).
- **Transport admission (D8).** Any two nodes the topology allows may link, members or not;
  the machine's own rules decide what a peer may do. A member's `Close` holds the link down
  for 5 s, standing in for karyon's `AccessControl`.
- **Torn writes and silent corruption.** A write is atomic; a crash loses at most the write in
  progress. The broken disk returns garbage that does not decode, or nothing. A blob that
  still decodes but says something else (an old incarnation, say) is not modelled here; the
  gossip crate's own tests cover a lost write after its sends went out.
- **Clocks.** Every node reads the same virtual clock; there is no drift. A sleeper's clock
  jumps by exactly the time it slept.
- **Owner mistakes beyond the script.** The owner gives each command to the right node; the
  token in two hands is the one mistake modelled.
- **Misbehaving nodes.** Every node runs the honest machine. Rung 4's adversary goes where
  `Engine::handle` calls `Node::handle`: the same inputs, outputs of its own making; the
  checks treat outputs alike.
- **Scale.** At most 64 nodes per scenario (a bit set per component); the matrix goes to 9.

## Findings about the protocol

No run of the matrix, over more than 50,000 runs at different seeds, found a bug in `bramble-gossip` or
`bramble-membership`. One behaviour was worth fixing, though it was within the gossip crate's
first stated bound, which assumed links that stay up:

- **Stale beats came back on reconnection (fixed: beats carry their age).** A node that newly
  met another one (a link came up between parts of a mesh, or it booted, or learned of a
  member) took any beat the other still believed `up` as risen at that moment. So a member
  that vanished could look `up` again for a further suspect interval to a node that reconnected
  shortly after, and a chain of such meetings extended it again: a box unplugged during churn
  could show as up past the `down` bound. The first I4 check allowed for it. Now every beat in
  a heartbeat carries its age, the receiver takes it as risen that long ago (message format
  version 2, ADR 0006 "Amendment"), and I4 checks the exact bound `F` above. With I4 tightened
  and the machine unchanged, the new `unplugged-in-churn` failed at every seed from seed 0
  (`n1 sees n5 Up` at 10,800 ms, when the latest beat of `n5` that could reach it had left
  at 5,610 ms), and nine other scenarios failed too, wherever a beat was relayed or a part of
  the mesh met another again; with ages, the whole matrix passes.

## Not chosen

- **Commonware's deterministic runtime** (PLAN, optional in M2). The machines are sans-IO, so
  a schedule of happenings is all a runtime would add, and ours runs on Windows.
- **Wall-clock or random-order event loops, or threads within a run.** Every source of order
  in a run is the schedule's (time, sequence) key and one RNG stream.
- **Floating-point distributions** (exponential gaps and the like). Uniform integer spans are
  enough and draw the same numbers on every platform.
- **Checking health against hop counts.** A bound of `h` hops times the slowest hop is loose on
  a good path and needs a rule for every way the hop count can change with churn; the real
  delay of each heartbeat is known to the host, so `F` uses it.
- **An end-only check.** Invariants are checked as the run goes, on every output, every send,
  every link change and every 100 ms, so a failing trace stops at the violation.
