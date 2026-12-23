# 0007. Simulator: one schedule, a host that keeps the contract, invariants from outside

Status: accepted for rung 3 (`bramble-sim`). Amended when beats came to carry their age: the
stale-beat finding is fixed, I4 checks the exact bound, `unplugged-in-churn` and M9 are new. Amended for the access
ladder's rung W2a: the access core beside the membership, I25 to I28.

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
| Latency change | a link gets a new latency | |
| Bandwidth (off by default) | a link carries so many bytes a second each way, its three channels in one queue: a message leaves once what was handed to the link before it has | loss under load; bandwidth shared between links |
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
| I5 | Traffic, always: per node, but for the reconciliation's own messages (`ranges`, `records`, `want`), a class of their own (I40, and "Version 3's traffic, mended") | every 10 s window | `10·n + 20` messages/s and `2,048·n + 16,384` bytes/s |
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
  (PLAN D7); only a whole link drops. By default a link carries any amount at once; a scenario
  may give its links a bandwidth (`Network::bandwidth`), one queue a link and direction for its
  three channels, so that a heartbeat waits behind what was sent before it.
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
  checks treat outputs alike. On the access core's records channel an attacker is modelled
  (rung W2b, "Taking back and the attacker" below).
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

## The access core beside the membership

Added 2026-12-14, the access ladder's rung W2a (decision 0080). Every node holds the access
core (`bramble-access`'s `Core`) beside its gossip machine, and every membership grant is stated
in the core's records as well (`spec/records.md`, section 4):

- A grant is **mirrored** once it is durable at the node that made it, signed with the same key,
  on its parents' mirrors: an owner add as the owner's membership grant; an `Add` as the
  inviter's invite (kind 13) carried in the issuer's membership grant; a rooted seed as the
  owner key's seed. A claimed mesh has no seed in the core's bytes (`spec/README.md`, question
  11): the run makes an owner key for it, whose seed and membership grant to the founder state
  what the claim gives. The owner's admission hands its records to the admitted node, as it
  hands the grants.
- The records spread on a channel of their own over the same links, as grant sync does: a
  node offers its record set's digest on a change, on a new link and every 5 s; a peer whose
  digest differs answers with the ids it holds; the node answers with what `records_for` gives
  that peer (the membership closure only to a peer that is not a member). A crash loses the
  core; a boot refills it from the records durable on the node's disk.
- The channel draws its jitter from an RNG stream of its own and puts nothing in the trace. A
  run's trace hash is what it was without the core, and the pinned run's hash did not change.

| | Invariant | Checked | Bound |
|---|---|---|---|
| I25 | Access agreement: a grant set's mirrors, resolved by a core of their own, give the members the grant set resolves to, and as many conflicts as its token conflicts; no mirror is refused | every 100 ms, on every grant set a member holds that was not compared before | — |
| I26 | One record set, one view: running nodes whose cores hold one digest resolve one roster and one list of conflicts | every 100 ms | — |
| I27 | Record convergence: once the live members are connected, hold one grant digest and nothing changed (records included), each one's core holds exactly the mirrors of its grant set | every 100 ms | I1's bound after the last change or insert |
| I28 | Chain from the owner: every record a core holds was made by the run, and every member it counts is reached by a chain of membership records from the owner key | every 100 ms, on every record set a core holds that was not checked before | — |

What the comparison found, over the 10,000 seeds of the standing sweep: no difference. An invite
token used for two nodes (`one-token-two-boxes`) is admitted for both by both, and both count
the conflict. The only failure the first sweep showed was the harness's:
a node admitted by the owner holds grants it did not make and that it took from no peer, and
until their records were handed with the admission, its core lacked them (I27 in
`owner-in-two-places` and `one-owner-rough-9`).

Mutations: a core that does not note which nodes an invite token admitted fails I25 at every
seed of `one-token-two-boxes` tried (0 to 9); the missing admission records above failed I27.
I28 has nothing to catch until the run makes records no chain reaches (the adversary, later in
W2).

What it costs (release, 24 threads, one host): the sweep took 77.3 s with the core switched off,
88.4 s with it on. The cores' inserts cost about 180 CPU-seconds over the sweep's 936,044 inserts
(some 7.5 s of wall time), 40% of it opening records and checking their signatures; the
reference cores of I25 about 53 CPU-seconds. The core's resolution is already kept and extended
when a record extends every head, so no further work on it was needed for the sweep.

Not chosen:

- **The core in place of the membership.** The gossip machine's membership decides who it
  syncs with, so replacing it means changing `bramble-gossip`'s messages and the node, which
  is a later rung's; run beside, the two are compared on the same inputs without either moving.
- **Comparing each node's core to its own grant set at every check.** Records and grants
  travel on different channels and arrive at different times; a core is compared with a
  reference core built from the same grants instead (I25), and with its own node only once
  quiet (I27).
- **Mirrors made by whoever first sees a grant.** A grant gossip lost before it was durable
  would then have records no node's grants hold; mirrors are made by the grant's maker at its
  first durable sight, as the grant is.


## Taking back and the attacker

Added 2026-12-14, the access ladder's rung W2b (decision 0080). The owner removes a node
(`TakeBack`): the owner's tool reads a member's core and makes, under the owner key, the taking
back of every membership grant of the node that core holds, on its heads (R7: removing a node is
taking back its membership); it goes into that core and spreads as any record does. Today's
membership has no removal, so the grant sets do not change: from the first taking back on, the
core is more than a mirror. An attacker (`Attack`) makes records with its own key, or forges
them, puts them into its own core and sends them to every peer it is linked to, whatever its
core made of them. Both act on the records channel only; the gossip machine stays honest, and a
run without them has the trace it had.

| | Invariant | Checked | Bound |
|---|---|---|---|
| I29 | Taken back: a node the owner took back is a member in no view once the taking back has reached it (a core that holds it counts the node no member) | whenever a core's record set changes | — |
| I30 | Unseen falls, M3's I8: a node admitted only by grants the taken-back node issued unseen by the taking back is no member of a core that holds it; one it had seen is (judged where that is the core's only taking back) | the same | — |
| I31 | Nothing forged held: no core holds a record signed by a key not its issuer's, on parents no one made, or by an issuer no chain from the owner reaches | the same | — |
| I32 | Never incomplete: nothing an attacker sends makes an honest core incomplete (`Core::incomplete`, the rule of W1c) | every 100 ms | — |
| I33 | Differences explained: a core's members differ from its node's grant set only where a taking back it holds is behind it (an extra member admitted only by nodes the run took back; a missing one taken back, or admitted only by grants ended or by nodes fallen so) | as I27 | I1's bound |
| I34 | Nothing new from the removed, M3's I7: no core holds a membership grant the taken-back node issued with the taking back in its past | whenever a core's record set changes | — |

**The comparison, narrowed.** I25 is not narrowed: it compares a grant set's mirrors, which hold
no taking back and nothing an attacker made, with the grant set, and stays exact. In a run with a
taking back or an attacker, I27 holds the honest cores (not an attacker's, and counted a member
by their own core) to one record set holding the mirrors of each one's grant set, and I33
compares each live core's members with its own grant set: every difference must have a taking
back the core holds behind it, and any other fails.

**The attacks.** Five scenarios at the end of the matrix (66 now), each passing every seed of the
sweep with the real core:

- `a-node-taken-back`: of five boxes, cut [0 1 2 | 3 4]; the owner takes back n4 through n0 at
  10 s; heal at 20 s; the owner takes back n2 through n3 at 30 s. n0 to n2 drop n4 within 100 ms;
  n3 and n4 drop it at the heal (20.2 s and 20.3 s at seed 0); n2's removal reaches all in 100 ms.
- `a-removed-box-attacks` (M3's adversary): the same cut and removal; n4 admits an invented node
  on the far side at 11 s and replays its records at 12 s; after the heal it invents again, backdates
  an admission to before the removal and replays. The far side's invented node is a member at n4
  from 11.0 s and at n3 from 11.1 s until the heal, then falls everywhere; the invention after the heal is refused
  at insert by every core, n4's own included; the backdated one is held and falls; the replays
  change nothing.
- `a-member-forges`: n3 sends an admission by an invented key, one claiming the owner signed with
  its own key, and one on its heads and a parent no one made, whole and again across a cut. No
  core holds any of them.
- `a-delegate-taken-back`: n1, admitted by the owner, admits n2 (seen by the later removal), then,
  cut off with n3, admits n3; the owner takes back n1 through n0 at 13 s and n1 invents a node on
  its side at 15 s; heal at 24 s; then n1 invents (refused at insert) and backdates (held, falls).
  n2 stays a member everywhere; n3 and the invented node are members at n1 and n3 until the heal
  (24.2 s at seed 0) and then nowhere.
- `old-records-again`: n3 removed with the mesh whole, then inventing, and replaying what it issued
  and what admitted it, to its peers, to n4 admitted after the removal (which receives the taking
  back with its admission, the membership closure) and after n1 restarts from its disk. Nothing
  changes. Replay needs nothing of its own: a taking back's past holds what it ends, so a record
  sent again is held already (an insert that adds nothing) or was concurrent and unseen (it falls).
  A context or a signature sent again is the core's once-only memory (W1c), tested there.

**Mutations.** Each is a rule of the core switched off by `bramble-access`'s test-only feature
`mutation` (only `bramble-sim`'s tests turn it on), run by `tests/attacks.rs` over seeds 0 to 7.
Every one is caught at seed 0; the real core passes all five scenarios at every seed tried.

| Mutation | Scenario | Caught by |
|---|---|---|
| `TakingBackIgnored`: resolution applies no taking back | `a-node-taken-back`, `old-records-again` | I29 |
| `UnseenStays`: a record whose dependencies are gone stays effective | `a-removed-box-attacks`, `a-delegate-taken-back` | I30 |
| `SeenFalls`: a dependency taken by a taking back that saw the record is gone for it all the same | `a-delegate-taken-back` | I30 (n2, seen, falls) |
| `TakenBackIssues`: a record is judged against its past resolved as if no taking back applied | `a-removed-box-attacks`, `a-delegate-taken-back`, `old-records-again` | I34 |
| `SignatureUnchecked` | `a-member-forges` | I28 (a member no chain reaches) |
| `IssuerUnchecked`: a membership grant admitted with no rule of its issuer checked | `a-member-forges` | I28 |
| `ParentsUnchecked`: a record admitted on the parents the set has | `a-member-forges` | I28 |

I31 is the second net under the last three: I28 fires first, at the member a forged record
counts.

**Exposure, in plain words.** A box cut off from the taking back keeps counting the removed node a
member until it hears of it, and every node the removed node admits on its side as well: in these
scenarios, from the taking back until the heal and some 200 ms of record sync after it, the whole
length of the cut (M3's I9 says as much; W2e measures it). A box that hears the taking back drops
the node within one record exchange. Nothing in the simulator acts on the cores' view yet: the
gossip membership never drops a removed node, which keeps linking, syncing grants and the map with
every box before and after the heal.

**A finding, for W2c: a removed key can be admitted again.** A taking back ends the records it
names (`spec/model.md`, section 6, "No deny"), and a member may admit a key already bound to the
same principal (`spec/records.md`, section 6). So a member's new membership grant of a node the
owner took back makes it a member again in every view: concurrent with the taking back (across a
cut), or made after it was seen. `tests/attacks.rs`'s `a_member_admits_a_removed_key_again` plays
both (attack `AdmitAgain`, the second only with the removal in the member's past), and I29 fails at
every seed tried: at seed 0, n0 at 20.2 s and n3 at 26.0 s hold the owner's taking back of n4 and
count it a member. PLAN D5 says "Removal is permanent for a key"; the rule is left as it is for W2c
to choose. No seed showed two honest cores with one record set and two views (I26), nor a taking
back losing to a record section 7 says it beats. The takings back here are all the owner's (rank
0): a delegate's taking back, and two takings back that race, are not yet played (W2c plays them: "The
rule chosen", below).

Not chosen:

- **Comparing up to the first taking back, or on what was not touched.** Either leaves the core
  unchecked where it matters most. I25 keeps comparing the mirrors exactly, and I33 compares the
  live cores with every difference accounted for.
- **A mutation of replay's own.** No rule of the core is there to switch off: what makes replay
  harmless is the causal past, which the takings back's mutations already break.
- **The attacker's records sent only to some peers, or late.** Sent to every peer at once, they
  reach the far side of a cut only through the honest boxes' sync, which the scenarios need.

## The rule chosen

Added 2026-12-14, the access ladder's rung W2c (decision 0080). W2b found that any member could
admit a removed node's key again. The owner had decided that before the spec existed (PLAN D5:
"Removal is permanent for a key; a returning box gets a new key"), and the spec now says it again
(`spec/model.md`, section 6; `spec/records.md`, sections 6 and 7): **a key taken back is ended for
good.** A taking back of a record that binds a key (a membership grant, a credential binding, a
sealing key), or of the principal a binding is of, ends the key; a record that binds it with the
taking back in its past is refused (`ended-key`, rule 8), one concurrent with it falls, whoever
issued it. A node already a member is not admitted again (rule 4, as the spec always said; the
core had admitted a second grant of one node, and today's membership never issues one). The
flipped test `a_member_admits_a_removed_key_again` holds in both of W2b's plays: across the cut
the re-admission is refused by rule 4, after the heal by rule 8.

The run gains a member's taking back of what it admitted (`TakeBackOwn`), the re-admission of a
named node (`AdmitAgain`) and a stolen box's taking back of every other node (`RemoveAll`); I35
holds a member's taking back to account; and I33 now judges every core that is not an
attacker's, since a removal by an attacker can leave no honest core counted a member by itself.

| | Invariant | Checked | Bound |
|---|---|---|---|
| I35 | A member takes back its own: its own core admits it while it counts the member a member, and a core that holds it and counts its maker a member counts the node no member | at the taking back, and whenever a core's record set changes | — |

Four scenarios more (70 now), each passing every seed with the real core (seed 0 shown):

- `a-removed-key-comes-back`: box 3 cut off alone; the owner admits box 4 and takes it back. Box
  2's re-admission of box 4 before the taking back is refused (a member). Box 3's, which saw
  neither, is held on its side from 8 s and falls everywhere at the heal; its re-admission after
  the heal is refused. Caught by `KeysNotEnded` (I29).
- `a-member-takes-back-its-own`: box 1 admits boxes 2, 3 and 4. Its taking back of box 2, the mesh
  whole, reaches every box in 100 ms. Cut off with box 5, box 3 admits it (14 s) while box 1 takes
  back box 3 (16 s): both are out everywhere at the heal (25.1 s), box 5 having been admitted only
  in a grant the taking back had not seen. Caught by `TakingBackIgnored` and `OwnerOnly` (I35).
- `takings-back-race`: cut off with boxes 2 and 3, box 1 takes back box 2 while the owner takes back
  box 1. During the cut box 1's side counts box 2 out and the owner's side counts it in; at the
  heal box 1 is out and box 2 is a member again everywhere: the owner's taking back (rank 0) is
  first, and box 1's, its footing taken by a taking back that had not seen it, ends nothing. Caught
  by `RankIgnored` (I30: box 2, which the owner saw and left, falls).
- `a-stolen-box-removes-the-rest`: box 3, which admitted box 4, takes back every other box's
  membership. Refused whole by every core. Caught by `AnyMember` (I33: under D5 the owner's boxes
  are removed and nothing of the run explains it).

The comparison of M3's rules (PLAN, M3, item 4) is `tests/attacks.rs`'s `m3s_rules_compared`; its
table, with what each rule lets an attacker do and costs a home whose owner is away, is in
`spec/records.md`, section 7, "M3's comparison". The spec's rule breaks nothing; D5 breaks I33 in
`a-stolen-box-removes-the-rest`; the owner key only breaks I35 where a member takes back; add wins
breaks I30 in three scenarios and I29 in one (M3 expected it to fail its I8, which is I30).

Two races are readable tests of the core, where a record set can be drawn exactly:

- `a_members_taking_back_ends_a_key_the_owner_also_admitted`: a box admitted by the owner and,
  concurrently, by a member, is removed by the member's taking back of its own admission: the key
  ends, and the owner's admission falls with it.
- `two_members_of_one_rank_take_each_other_back`: two boxes the owner admitted, each admitted again
  by the other where the owner's admission of the other was not seen, take each other back at
  once; the lower record id was applied and the other box was out. PLAN D5 takes the earlier
  admitted first; here the owner's two admissions are concurrent, so D5 needs a tie-break of its
  own. Which to keep was open (a record id is chosen by its taker, D5's seniority is won by the
  oldest box) until the owner's answer of 2026-12-14: both fall ("Both fall", below).

**M3's invariants with the adversary** (PLAN, M3, done when; what was W2d):

| M3 | Here | How it is held |
|---|---|---|
| I1 convergence | I1 (grants), I27 narrowed (records) | every 100 ms once quiet and connected |
| I2 validity | I2 (grants), I28 (records), I31 | every 100 ms; I28 at each new record set |
| I3 growth | I3 (grants) | records: a record set has no removal and a box boots from every record on its disk; not checked apart |
| I4 health | I4 | unchanged |
| I5 traffic | I5 (gossip's budget), I37 (the records channel at rest, W2e) | every 10 s window |
| I6 determinism | I6, the pinned run, `the_attacks_are_deterministic` | each attack run twice at a seed |
| I7 nothing new from the removed | I34 | whenever a core's record set changes |
| I8 unseen falls after a heal | I30, and I33 | likewise; I33 once quiet |
| I9 exposure | measured (W2e, "Leaving, and the measures") | bounded by nothing but the heal; a fresh grant is the lever |

Each of the nine attack scenarios ran 10,000 seeds (`bramble-sim <scenario> --seeds 0..10000`):
90,000 runs, none failed, between 12 and 32 s each.

What a cut-off box lets through, beside W2b's account: a box cut off from a member's taking back
keeps the node until the heal, as from the owner's; and in `takings-back-race` the two sides
disagree for the whole cut about a box neither of them removed in the end.

Not chosen:

- **A key ended only once every binding of it is ended.** It would leave a removed node a member
  by any second admission, which is W2b's finding again.
- **Ended keys counting only takings back by the owner.** A member's taking back of what it
  admitted would then not keep that key out, and the box it removed could be admitted again by
  the next member it reaches.

## Leaving, and the measures

Added 2026-12-14, the access ladder's rung W2e (decision 0080), the last slice of W2.

**Leaving for good.** A box that leaves (decision 0063) had no form under "its issuer or one above
it". The spec now gives one (`spec/model.md`, section 6, "Its own key, always"; `spec/records.md`,
section 6, rule 4): a taking back signed under a key may end the membership grant or credential
binding that binds that key, whoever issued it. The key is then ended as by any taking back, so
the way back is a new key. It widens nothing else: a taking back that also ends another's record
is refused whole, a box's taking back of another's membership is refused, and no one else's
signature ends a key (`a_box_ends_its_own_key_only`, vector `case-h-refused`). A user may end one
of its credentials this way and keep the other. It is not the word of leaving: that word is said on
`pagehide` and lets a page restored from the browser's cache come back under the same key, so it
must never become this record.

What the core's tests show of it (`bramble-access`, `tests::resolution`):

- `leaving_while_the_owner_takes_back`: a box leaves while the owner takes it back, neither seeing
  the other. Both end the key, so there is nothing to resolve about the box; the owner's (rank 0)
  is applied and the box's, its footing gone, is not. What the box admitted after the owner's
  taking back's past and before its own leaving falls by the owner's, which had not seen it: the
  box's own leaving having seen it does not keep it.
- `an_invite_of_a_box_that_left_falls_where_unseen`: an invite a box gave before it left, used by
  another member that had not seen the leaving, admits a node that falls at the heal; used after,
  it is refused. An honest box's outstanding invites end with it.

The run gains `Action::LeaveForGood` and I36; the scenario `a-box-leaves-for-good` (71 now): box 1,
which admitted box 4, leaves on the near side of a cut at 10 s. Its side counts it out at once; the
far side counts it until the heal (20 s) and one exchange after; box 4 stays, admitted in a grant
the leaving saw; box 3's admission of box 1's key after the heal is refused. Caught by `OwnKeyKept`
(the clause switched off: I36). In M3's comparison it adds a row: the owner key only refuses the
leaving, add wins admits the box again under its old key (both I36).

Compared with decision 0063's word: the word reaches every linked member at once and a member that
was away on its first link; the record does the same over the records channel (heal to the last
box: 100 to 480 ms below), and ends the key, which the word never does.

| | Invariant | Checked | Bound |
|---|---|---|---|
| I36 | A box that left is gone: its own core admits its leaving while it counts itself a member, and a core that holds it counts it no member, whatever admitted it again | at the leaving, and whenever a core's record set changes | — |
| I37 | Records at rest: in a window quiet for I5, with no record taken since the convergence bound, a node sends on the records channel only its digest, at most once per linked peer per 5 s and once more, 65 bytes each | every 10 s window | 13 B/s per linked peer |

**Both fall** (the owner's answer of 2026-12-14 to question 22; decision 0081, section 6). The
readable race `two_members_of_one_rank_take_each_other_back` now has both takings back applied and
neither box a member, and `the_owner_settles_a_tie` shows the owner's taking back, before or beside
theirs, still deciding. The scenario `takings-back-tie` (72 now): the mesh cut in two from the
start, the owner admits boxes 0, 1 and 3 on one side and 2 and 4 on the other; boxes 1 and 2, each
of rank 1, admit each other's key again on their sides (`Attack::AdmitAgain`) and take those
admissions back at 7 s; after the heal at 12 s every core holds both takings back and counts
neither box a member. I35 gains the clause that checks it (a core that holds two such takings back
and no other counts neither maker a member), and the test-only mutation `LowerIdWins`, the rule
before, is caught there (I35, seed 0). No scenario met a tie before (`takings-back-race` is of
ranks 0 and 1), so no other run's trace moves, the pinned one's included.

**The measures** (`bramble-sim`'s `tests/measures.rs`, each
`cargo test --release -p bramble-sim --test measures -- --ignored --nocapture <name>`, seconds).

*A finding first (`founding`): today's gossip founds a mesh of 20 boxes or more past I5's budget*
(`10n + 20` messages and `2,048n + 16,384` bytes a second per node), whether the owner admits them at
once or one a second, with the records channel on or off (switched off by hand, the counts were the
same to the message: I5 counts gossip alone). At once, the busiest node sends 177 messages a second
at 20 boxes on a mesh (within), 296 at 25 and 354 at 30 (budget 320; 81,998 bytes a second against
77,824); one a second is worse at 20 and more (293 at 20, 733 at 30), each admission starting a new
round of grant sync. On a star, 20 at once is past it already (261 against 220). So the access
measures run to 15 boxes; the matrix's largest scenario has 9. A mesh of 20 boxes or more needs
gossip's founding paced or its budget restated, which is gossip's question, not this rung's.

*Exposure of a box cut off (`exposure`, M3's I9).* The owner takes back a box on the far half of a
cut, which admits a node of a key it invents every 2 s until the heal; or a box on the near half
leaves for good. Three seeds each:

| boxes | cut | far half honoured it, ms | nodes the removed box admitted there | heal to the last box dropping it, ms |
|---|---|---|---|---|
| 3 | 10 s to 120 s | (the far half is the removed box alone) | 4, 14, 29, 59 | 104 to 476 |
| 5 | 10 s | 8,109 to 8,239 | 4 | 159 to 239 |
| 5 | 120 s | 118,116 to 118,263 | 59 | 169 to 332 |
| 10 | 10 s | 8,100 to 8,170 | 4 | 125 to 170 |
| 10 | 120 s | 118,091 to 118,168 | 59 | 124 to 168 |
| 15 | 10 s | 8,083 to 8,154 | 4 | 126 to 154 |
| 15 | 120 s | 118,069 to 118,129 | 59 | 110 to 130 |

Leaving for good gives the same times (15 boxes, 120 s: 118,068 to 118,134 ms; heal to the last,
113 to 134 ms). It is bounded today by nothing but the heal: a box cut off honours what was taken
back for as long as it is cut off (the cut less the 2 s before the taking back), and counts every
node the removed box admits there, at whatever rate it admits them, until one exchange of records
after the heal. A grant that must be fresh is the only lever on a box cut off (`spec/freshness.md`).

*A grant that must be fresh (`fresh`)*: a box linked to a member is in step every 5 s (never more
than 5,002 ms apart); the box cut off for 75 minutes refuses a fresh grant of bound d for the cut
less d, and honours every durable grant. The table and what it settles are `spec/freshness.md`,
settled now.

*The records channel (`records_at_rest`)*: at rest each box sends one digest per linked peer per
5 s, 780 bytes a minute per link (3 boxes on a mesh: 1,560 bytes and 24 messages a minute; 10:
7,020 and 108; 15: 10,920 and 168; 15 on a line, 1,560; on a star, 780 for a leaf and 10,920 for the
hub). The budget proposed and held is I37. Under change, one taking back adds about 1.1 KB per box at
3 boxes, 4.8 KB at 10 and 8.1 KB at 15 on a mesh: a digest that differs is answered with every id
the box holds, 32 bytes each, by every peer. At 10,000 records that answer is 320 KB per peer per
change, so the records' sync of gossip's version 3 needs a reconciliation of its own (ranges, or a
set's sketch) rather than this one; bringing a new box in step with 10,000 records takes 3.13 MB.

*Resolution at a home's scale and beyond* (`bramble-access`'s `measure_resolution`, release,
natively; a third users and their keys, the rest grants to them, one grant in ten taken back):

| records | insert on the heads | one whole resolve | one grant more | one taking back more | a new box in step |
|---|---|---|---|---|---|
| 100 | 87 µs | 0.15 ms | | | |
| 1,000 | 0.52 ms | 11.6 ms | 1.3 ms | 1.6 ms | |
| 3,000 | 1.65 ms | 115 ms | 4.7 ms | 5.4 ms | 0.94 MB |
| 10,000 | 6.6 ms | 1.54 s | 18.5 ms | 24.2 ms | 3.13 MB |

Making the 10,000 took 79 s, peak 190 MiB. 100,000 was not reached: with a budget of 900 s the set
stopped at 30,000 records after 1,008 s, about 73 s for each 1,000 by then (a progress line covered
2,000 records where a user's two records stepped over a mark; fixed in the measure).

A home of 3 boxes, 2 people and 5 apps, *an estimate, not measured*: its founding about 50
records (a seed, 3 memberships, 2 users with 2 credentials and 2 sealing keys each, 5 services and
their names, about 15 grants), and about 20 a month of ordinary change (a device bound or taken
back, a grant changed, an app's name moved). About 300 after a year, 1,000 after a few: an insert
under a millisecond, a concurrent record about 12 ms. The node's membership can move onto the
records without waiting for more.

What an incremental step 1 needs, not built: a reachability index (each insert walks every
ancestor today, O(N)); indexes from a record to what depends on it and what is about it, so that a
new taking back decides again only what depends on what it ends, and only the takings back after it
in step 1's order; the view kept by changes rather than built again on every insert; and
`resolve(past(r))` for a concurrent record as the whole set's resolution less the few records not in
its past. When: at 10,000 records an insert costs 6.6 ms and a record concurrent with others 1.5 s,
which a box can bear once and not on every concurrent record of a busy hour; so before a mesh can
reach 10,000 records, which agents making apps (W4, decision 0077) bring nearer than people do.

Not chosen:

- **The word of leaving as the record.** A page restored from the browser's cache would come back
  as no member, its key ended.
- **A leaving signed by any credential of the principal.** Then one stolen device could end its
  owner's other credentials; only the key that signs is ended.
- **I5 widened to let the 30-box measures through.** The budget is gossip's and the finding stands
  in the table above.

## The core is the membership

Added 2026-12-14, decision 0081's slice 3c. Every box of the run speaks gossip version 3
(`bramble_gossip::v3`), and the core it borrows on every call is its membership: the mirror of W2a
and its channel are gone.

**The run.**

- A box's core is made before the owner's admission (`Action::Admit`) or its join is handed to its
  node; a command of another mesh gets a core of that mesh, the box's once its node takes the mesh
  up, else dropped with what it kept. The core's `Keep`s go to the box's disk with the call's
  persist, in one write, before the sends that follow; a crash during the write loses all of it,
  the sends included. A boot reads the mesh the blob names (`v3::mesh_of`), restores a core of it
  from the records kept for it (`Core::restore`), then boots the node (`Node::boot`); a blob that
  does not decode (a broken disk) boots a new node with no core. I3 holds that a restart holds what
  was durable.
- **Founding**: `form()` admits box 0 by the owner's admission, and invites and joins the rest;
  `Action::Claim` is gone. Every scenario that claimed is founded this way, and
  `generations-claimed` is `generations-invited` (the owner admits place one's first box); none was
  dropped. An owner's admission is always on the seed (`beside` is read no more): an admission must
  hold every parent of what it hands (`Admission::new`), and a box's own heads are not the owner's
  tool's to hand.
- The member that answers a join makes the membership grant, whichever member gave the invite.
- A link carries only gossip to and from a peer the core does not count a member: the host holds
  back the map's and the store's messages there (traced as lost), on the core's answer
  (`is_member`), at the hook.
- The run has one channel, and I5 counts the records in it.

**Invariants.** I25 access agreement and I37 records at rest retire, with the mirror and the
channel. I1 compares the record set's digest, and leaves touched runs to I27 (narrowed to the honest
cores). I2 is the core's: each member it counts was admitted by the owner or given an invite by a
member. I3 holds a record set that never shrinks and a record new to a core kept in that call or
durable already. I7 sends a join only to a member of the run's truth, a core of every record any
box kept. I13 counts a node that was ever a member (a removed box's last writes). I33 compares a
core with the members a chain of its membership grants reaches from the owner key, reading no
taking back (I28's chain). New:

| | Invariant | Checked | Bound |
|---|---|---|---|
| I38 | A removal acts: a node its core stops counting a member says `Removed` in that call; no heartbeat goes to a peer the core does not count, or from a node that counts itself none. With the host's gate (the map's and store's messages held back), a removed node's links carry gossip only; with I29, it is in no core's members once the taking back is held there | every call, every send | — |
| I39 | Versions apart: a box of version 3 that hears a box of version 2 closes the link and says `OlderPeer` once per peer and boot; neither's membership changes on what the other sent | every call | — |

**Removals.** A taking back now removes. The scenarios of W2b to W2e expect it at the end: in
`a-node-taken-back` boxes 2 and 4 are out; in `a-removed-box-attacks`, `a-removed-key-comes-back`
box 4; in `a-delegate-taken-back` boxes 1 and 3; in `old-records-again` box 3; in
`takings-back-race` and `a-box-leaves-for-good` box 1; in `takings-back-tie` boxes 1 and 2 (the tie
on the real path); in `a-member-takes-back-its-own` boxes 2, 3 and 5, restaged so that box 1 is
alone with each joiner in turn, since another member answering the join would make the grant.
The removed box says `Removed`; the rest say `MemberRemoved`.

**Versions.** `a-box-of-version-2` (73 scenarios now): four boxes, box 3 of version 2
(`Scenario::older`, claimed alone, no core), the owner admitting boxes 0 to 2, box 1 restarting at
12 s. Each of 0, 1 and 2 closes its link to box 3 and says so once per boot; neither side's
membership moves (500 seeds, 0 failed). It is the only reason the run still holds version 2.

**The attacks** (`tests/attacks.rs`): the 19 wrong cores are each still caught at seed 0, by the
same invariant in the same scenario, but one: `AnyMember` (D5) in `a-stolen-box-removes-the-rest`
is now caught by the expectation, since its removals act and the owner's boxes are out at the end,
where I33 caught it before. M3's comparison is unchanged but that cell. `ParentsUnchecked` at
first fell to I13, a harness fault (the truth learnt records in id order, not parents first); it
is caught by I28 again.

**What it costs to run**: the sweep of 10,000 seeds over 73 scenarios took 59.1 s (72.6 s over 72
before). Two harness costs were found and mended on the way: a node's members read again on every
pass (a check of a point on the curve per key), and the checker learning records the host put into
a core in id order, quadratic on a chain of the owner's records.

**The measures**, before (gossip version 2, the records on their channel, outside I5) and after:

*Exposure (`exposure`)*: unchanged within the seeds' spread. The far half honours a taking back for
the cut less 2 s (15 boxes, 120 s: 118,078 to 118,160 ms before, 118,104 to 118,190 after); heal to
the last box dropping it, over every row, 102 to 497 ms before and 110 to 539 after; leaving for
good the same. New:
two runs of 15 boxes cut for 120 s (seeds 1 and 2) go past I5 at 140 s, after the drop: the 59
memberships the removed box made on its side, and their takings back, crossing at the heal.

*A grant that must be fresh (`fresh`)*:

| | before | after |
|---|---|---|
| longest a linked box went without being in step | 4,988 to 5,001 ms | 988 to 1,002 ms |
| the box cut off for 4,500 s, refused at d = 10 s | 4,495 s | 4,491 s |
| the records' own messages at rest | 39 B/s per box | 0 |

*At rest and one taking back (`records_at_rest`)*, per box:

| boxes | at rest before, bytes and messages a minute | after | the run's records bytes before | after | one taking back adds, before | after |
|---|---|---|---|---|---|---|
| 3, mesh | 1,560, 24 | 0, 0 | 6,846 | 1,647 | 817 | 586 |
| 10, mesh | 7,020, 108 | 0, 0 | 39,701 | 20,799 | 3,523 | 3,305 |
| 15, mesh | 10,920, 168 | 0, 0 | 77,270 | 61,837 | 5,072 | 5,431 |
| 15, line | 1,560, 24 | 0, 0 | 13,727 | 9,156 | 1,317 | 1,173 |
| 15, star | 780 (a leaf) to 10,920 (the hub) | past I5 at the founding (below) | 18,846 | — | 1,332 | — |

At rest the records cost nothing but the digest in each heartbeat, which I5's quiet windows hold.

*A founding (`founding`)*, the busiest node, messages and bytes a second; I5's budget `10n + 20`
and `2,048n + 16,384`:

| boxes | admitted | before | after | I5 before | after |
|---|---|---|---|---|---|
| 15, mesh | at once | 96, 20,641 | 132, 36,938 | within | within |
| 15, star | at once | 131, 25,446 | 215, 53,762 | within | **past** |
| 15, star | one a second | 117, 21,588 | 122, 27,501 | within | within |
| 20, mesh | at once | 177, 37,927 | 231, 55,194 | within | **past** |
| 20, mesh | one a second | 293, 40,313 | 300, 44,246 | past | past |
| 20, star | at once | 261, 50,009 | 397, 90,250 | past | past |
| 25, mesh | at once | 296, 62,751 | 496, 118,928 | past | past |
| 30, mesh | at once | 354, 81,998 | 483, 112,138 | past | past |
| 30, star | at once | 570, 115,639 | 1,037, 253,593 | past | past |

Ten boxes and fewer are within on both; one a second is about the same on both. At once, version 3
sends up to 1.8 times the messages and 2.2 times the bytes, and two cases within before are past
now. What a founding of 20 on a mesh sent in its first 10 s, all boxes, by kind:

| kind | version 2 | version 3 |
|---|---|---|
| incarnations | 21,338 | 30,661 |
| heartbeats | 3,685 | 3,675 |
| digests | 1,008 | 1,639 |
| grants (version 2): messages, bytes | 455, 238,430 | — |
| ranges, records, wants (version 3): messages | — | 2,107, 1,469, 556 |
| bytes of ranges and records | — | 556,132 and 1,812,212 |

Each box is admitted alone and holds two records, the seed and its own admission; it lacks the 19
other admissions, about 600 bytes each, so at least 380 records, some 230 KB, must move (version 2's
grants moved 238 KB). Every digest a box takes is new to each of its peers, and each of them
reconciles with it at once, so a record reaches a box from many of its peers: 1.8 MB of records
moved, about eight times the least. Incarnations rose by 44% as well; their cause is not traced.
What would mend it, not done (it is the protocol's, and I5 is not widened): a box that has just taken
records offers them to its member peers once, rather than each peer reconciling with it
(push before pull); or a digest told after a short quiet, so that a burst of admissions is one
reconciliation per pair; or a box reconciling with one peer at a time while its digest moves.

*Reconciling (`records_reconciled`)*: not measured on version 3. Each of its runs states 1,000 or
10,000 records at box 0 at 20 s, and every run goes past I5 at 30 s: the stated records leave box 0
for each peer as fast as the links carry them (at 1,000 on 3 boxes, 629,619 bytes in that window
against 225,280). Before, at the same sizes, a change cost each box 2,082 to 7,435 bytes and a third
box was brought in step with 10,004 records by 6,068,477 bytes, all outside I5. A box that joins a
mesh of 1,000 records or more on version 3 is past I5 whatever the pacing of its founding; gossip
carries records with no pace of its own. Which to change, the budget for records or a pace for
them, is open (stopped for the owner's word).

## Version 3's traffic, mended

Added 2026-12-14, after slice 3c: what slice 3c measured above was a defect of version 3, not a
budget to widen, and version 3 had shipped nowhere, so its rules changed (decision 0081, section
2; `spec/records.md`, section 5). Each change was measured as it was added, in this order, and all
of them together at the end.

- **One reconciliation open on a link** (`01 00 00` closes it, sent by the side that would answer
  so). A founding of 20 at once moved 909 records where it moved 5,376; on stars, the least (210 on
  15, 870 on 30).
- **A signed incarnation told once a link**, per link the latest told either way: incarnations of
  that founding 16,512 where they were 30,661 (version 2: 21,338); 8,158 once a node not yet a
  member keeps what it is told. The trace showed one statement sent on one link up to 15 times,
  once at every change of the peer's digest, on both versions.
- **No start again on the same two digests** until the next heartbeat, and a node's own statement
  told once a link and mesh: the busiest node of a star of 30 from 236 to 206 messages a second,
  the incarnations of the founding of 20 6,537.
- **One feed at a time**, and **new heads pushed** by the box that makes them: no change at a
  founding (a box's admission is made before it has a link), and a taking back held on every box
  of a mesh or star of 3 to 15 in 15 to 24 ms where it took 51 to 73 (a line of 15: 609 to 676 ms,
  616 to 730 before).
- **The pace**: an answer gives one records message, asks for 64 ids. A new box is given 10,004
  records once (3,081,494 bytes, 6,068,477 before).
- Tried and dropped: a node with one reconciliation open at a time in all, both ways (the hub of a
  star took them one by one, and a founding of 10 or more on a star missed I1's bound); the digest
  told only once a peer had beaten (more incarnations, 30,826).

**The simulator.** The reconciliation's own messages are a class of their own, following the
shared map's and the store's: I5's rate counts the rest, and its quiet windows refuse them as
before. Links may have a bandwidth; under one, I4's `L` holds a paced answer (two messages of
65,536 bytes) besides latency and jitter. One invariant is new:

| | Invariant | Checked | Bound |
|---|---|---|---|
| I40 | Records volume: the records given in `records` messages stay within twice those the cores take new, and 200 more for each box | every quiet I5 window, and at the end (a reconciliation holds what came before its parents) | `2·kept + 200·n` |

With no 200 a box, the sweep's 10,000 runs fail it 1,668 times at twice and 127 at three times,
each early in a run: a box given the first answer of each peer it reconciles with at one moment,
a founding's admissions given by several peers. Over a run a record reaches a box about once,
twice at worst.

`a-catch-up-on-a-slow-link` (74 scenarios now): four boxes on links of 64 KB a second, three
admitted, 1,000 records stated at box 0 (some 300 KB), the fourth admitted and caught up while the
owner takes box 2 back through box 1. No heartbeat waits so long a member is suspected (I4); the
newcomer is given the first answer by all three, then fed by one; the taking back acts on every
box at once and on the newcomer when its catch-up ends (it is not in step until then). 200 seeds
pass, 1.6 s a run. With the give unpaced (one answer for all) every seed fails I4 at about 7.1 s:
box 0's heartbeats wait behind the records it gives, and its peers suspect it.

**The measures**, before (slice 3c, above) and after:

*A founding (`founding`)*, the busiest node, messages and bytes a second (every message counted;
I5's verdict on its rate):

| boxes | admitted | version 2 | slice 3c | after | I5 after |
|---|---|---|---|---|---|
| 10, mesh | at once | 44, 8,981 | 51, 12,028 | 24, 6,737 | within |
| 15, mesh | at once | 96, 20,641 | 132, 36,938 | 43, 15,515 | within |
| 15, star | at once | 131, 25,446 | 215, 53,762 | 60, 20,859 | within |
| 20, mesh | at once | 177, 37,927 | 231, 55,194 | 71, 26,603 | within |
| 20, mesh | one a second | 293, 40,313 | 300, 44,246 | 76, 20,444 | within |
| 25, mesh | at once | 296, 62,751 | 496, 118,928 | 104, 40,989 | within |
| 30, mesh | at once | 354, 81,998 | 483, 112,138 | 145, 60,184 | within |
| 30, mesh | one a second | 733, 108,763 | 737, 111,696 | 148, 46,284 | within |
| 30, star | at once | 570, 115,639 | 1,037, 253,593 | 206, 80,289 | within |
| 30, star | one a second | 757, 114,323 | 781, 129,555 | 149, 55,082 | within |

Every size and shape from 3 to 30 is below version 2 on both; every one is within I5 (version 2
went past it from 20 boxes). All boxes, every message of a founding's first 10 s and more (runs
not stopped at I5): 0.19 to 0.83 times version 2's messages and 0.48 to 0.93 times its bytes. The
founding of 20 on a mesh at once, by kind:

| kind | version 2 | slice 3c | after |
|---|---|---|---|
| incarnations | 21,338 | 30,661 | 6,555 |
| heartbeats | 3,685 | 3,675 | 3,669 |
| digests | 1,008 | 1,639 | 1,411 |
| grants or records moved (the least is 380) | 1,195 | 5,376 | 876 |
| ranges, records, wants: messages | — | 2,107, 1,469, 556 | 640, 317, 137 |
| bytes of ranges and records | — | 556,132 and 1,812,212 | 88,168 and 295,604 |

The first meeting of every pair still reconciles: 640 ranges messages and 88 KB for 190 pairs,
3.4 messages and 464 bytes a pair; a records message reaches a box from more than one peer when
they start at one moment (876 records moved, 2.3 times the least; version 2's grants 3.1).

*Reconciling (`records_reconciled`)*, measured again:

| boxes, records | a change of two records, per box | a third box brought in step |
|---|---|---|
| 3, 1,024 | 2,164 bytes | — |
| 10, 1,031 | 5,544 | — |
| 15, 1,036 | 7,817 | — |
| 3, 10,024 | 2,717 | — |
| 3, 1,004 | — | 369,052 bytes, 37 messages |
| 3, 10,004 | — | 3,081,494 bytes, 165 messages |

Before (version 2's records channel, outside I5): a change 2,082, 5,096, 7,435 and 2,806 bytes; a
third box 614,360 and 6,068,477 bytes, given by each of its two peers. The parked item "a new box
given its records twice" ends here: one feed at a time, the second peer's first answer aside.

*At rest and one taking back (`records_at_rest`)*: at rest still nothing but the digest in each
heartbeat. The run's records bytes per box: 3 on a mesh 1,153 (1,647 before), 10: 7,614 (20,799),
15: 16,025 (61,837), a line of 15: 6,784 (9,156), a star of 15 7,287 (past I5 at its founding
before); one taking back adds 590, 2,854, 3,869, 1,156 and 1,052.

*Exposure (`exposure`)*: within the seeds' spread; heal to the last box dropping the removed box
84 to 355 ms (110 to 539); the two runs of 15 boxes cut for 120 s that went past I5 at the heal no
longer do. *A grant that must be fresh (`fresh`)*: unchanged (the longest a linked box went
without being in step 988 to 1,002 ms).

## An inviter's taking back (decision 0081, slice 4f)

`inviters-take-back` (75 scenarios now): the owner admits boxes 0 to 2; box 1 invites box 4,
which box 2 admits (alone with it on a segment); box 2 invites box 3, which box 1 admits; across a
cut each inviter takes back its invitee, concurrently. Both removals stand everywhere after the
heal, both takers stay; under the rule before (`InviterNotAbove`) each taker's own core refuses
its taking back, I35 at seed 0. The run's records now say each joined box's inviter
(`Made::Membership`'s `invited`, from the script's invite), `TakeBackOwn` ends what a member
issued or invited, and I33 counts a grant fallen with its inviter, as the core does. The pinned
run's hash does not move: `unplugged-box` takes nothing back, and what the checks know is not in
the trace. The sweep runs 10,000 seeds over 75 scenarios, so each seed's scenario moved; one
failed, `unplugged-box-line` seed 7882 (I1 at 2.5 s), which fails the same on the commit before
(PLAN's parking lot, "A reconciliation's end stamped with a digest it never compared").

## A reconciliation's end, mended (decision 0081, slice 4g)

The failure the 4f sweep showed was gossip's: a reconciliation's end marked the link with the
node's digest at the end, also for a "nothing more needed" that answered an older comparison, so a
record taken from a third box meanwhile waited about two heartbeats. The mark now holds the digest
the node compared. `unplugged-box-line` seed 7882 passes, and 2,000 seeds of it; 300 seeds each of
`new-box-catches-up`, `a-new-box` and `a-catch-up-on-a-slow-link` pass; the sweep of 10,000 runs
over 75 scenarios ends 0 failed in 71.4 s. The pinned run's hash moved (`e33734f2…` to
`c997f176…`): the mend's one change of behaviour, a next reconciliation started at once where an
end no longer marks the link, changes the run's messages. What it costs, beside the traffic mend's
rows:

| | before (the traffic mend) | after |
|---|---|---|
| a founding of 20 at once, mesh: busiest node msg/s, B/s | 71, 26,603 | 73, 25,692 |
| a founding of 30 at once, star | 206, 80,289 | 204, 79,793 |
| a third box brought in step with 10,004 records | 3,081,494 B, 165 messages | 3,081,494 B, 165 messages |

Every founding of 3 to 30 boxes, mesh and star, at once and one a second, is within I5; I40 holds
in every run of the sweep.

## No peer stalls a sync (decision 0081, slice 4h)

A peer that is not a member could hold a node's feed by falling silent or dripping records; gossip
now gives up a stale reconciliation on every link, counts as a feed only records new to the node,
gives up a feed whose records the core took none of for the suspect interval, and ends a
non-member's feed when a member's reconciliation would start (decision 0081, "Budget"). The
simulator has no actor for such a peer; `bramble-gossip`'s tests hold it. A first form that
counted only records inserted as a feed failed the sweep once (`a-catch-up-on-a-slow-link` seed
8248, I40: 6,927 records given against a budget of 6,846), a second peer giving again records that
waited for a parent; records that wait now start a feed. The sweep of 10,000 runs over 75
scenarios ends 0 failed in 76.6 s. The pinned run's hash moved (`c997f176…` to `3b79483d…`): a box
given again by one peer records another had given it is not fed by the first, and starts a
reconciliation with the other at once. What it costs, beside 4g's rows:

| | before (4g) | after |
|---|---|---|
| a founding of 20 at once, mesh: busiest node msg/s, B/s | 73, 25,692 | 73, 25,614 |
| a founding of 30 at once, star | 204, 79,793 | 204, 79,793 |
| a third box brought in step with 10,004 records | 3,081,494 B, 165 messages | 3,081,494 B, 165 messages |

Every founding of 3 to 30 boxes is within I5; a change of two records costs each box what it did
(2,164 B on 3 boxes holding 1,024 records, 7,667 B on 15).

## In step, checked (I41; the in-step round trip, 2026-12-22)

A core is stamped in step at t on gossip's word that a member peer holds its record set
(`spec/freshness.md`). I41 holds that word to the peer's own history: the run notes each core's
digest at every change, and a core stamped at t on peer p's word must hold the record set p held
at t or later. Every stamp that comes too late is kept, and the run fails at its end with how many
there were, the latest and the first.

| | Invariant | Checked | Bound |
|---|---|---|---|
| I41 | In step is true: a core stamped in step at t holds the record set the member peer gossip named held at t or later | at every stamp, said at the end | none |

A frozen box (`Action::Freeze`, `Action::Thaw`) is the simulator's host stopped where it is, as a
laptop's lid closed on a running `brambled`. Unlike a sleep, its links are not told down at the
freeze: what reaches it waits in order, its timers' ticks and the disk's answers with it, and is
handed to it at the thaw. To the checks it is gone, as a sleeper is. Its peers give up its links in
the scenario's own time, as their pings would.

Before the mend, the stamp is the time a heartbeat is handled, so I41 fails in almost every run.
Two seeds of each of the 77 scenarios: 127 runs of 154 fail it, the latest stamp of an ordinary
run 0 to 38 ms late (a link's delay, a peer whose digest moved while its heartbeat was on the
way). `in-step-on-a-slow-link`, 3 s each way: 2.1 s late (of three boxes; a fourth, near, was
added for the core's latest stamp, decision 0087). `a-frozen-box`, frozen 60 s: the heartbeats
that waited stamp it in step at the thaw with peers that moved on 50 s before, past a taking back
it does not hold, so a `fresh` grant of any bound under 50 s was let through.

The frozen box's clock stops with it (`FrozenClock::Stops`, as `Instant` on Linux, Android and
macOS: its machines are handed the run's time less what freezes took, their timers due as long
after the thaw as they were after the freeze, its wall clock the run's, as a host's after the wall
step) or runs on (`RunsOn`, Windows: `a-frozen-box-clock-on`). After the mend (decision 0087: the
stamp is the wall reading of the box's own beat its peer echoed) 10,000 seeds over the 78 scenarios
pass, I41 among them; the stamp by age, kept as gossip's deliberately wrong machine (`StampByAge`),
fails I41 in `a-frozen-box` at seed 0, 49 s late, and passes where the clock runs on
(`tests/attacks.rs`).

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
