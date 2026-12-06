# 0065. A member's health is its own: signed incarnations, and `down` by a node's own observation

Status: accepted at the checkpoint (rules 1 to 3 as proposed) and built in `bramble-gossip`,
`bramble-membership` and `bramble-sim`, 2026-12-06, branch `gossip-incarnation`. The node and the
scenarios on wasmnet come after. Found by a reading of the tree before it
is published. Builds on 0006 (gossip's health), 0063 (a member seen `down` has its copies taken
at once; the signed word of leaving) and 0021 (links prove their ends and carry no integrity
after). New words: **signed incarnation**, and a member's **rise** as a node observed
it.

## Context: the reading, confirmed

`docs/protocol.md` says of the word of leaving: "Only the member itself can make its word, so no
member can make another look gone". True of the word; not of health. A heartbeat's entries are
unsigned and taken from any member peer, and a link has no integrity after its exchange, so
anyone who can put bytes on a link can do the same. Shown in `bramble-gossip`
(`tests/forgery.rs`, three nodes every two linked, one heartbeat injected into node 0 as if from
node 1, naming node 2) and in `bramble-sim` (`what_a_liar_does`, five boxes holding forty
objects, `Action::Forge`, 5 seeds):

- **An entry at the maximum incarnation** leaves the member `down` for good, everywhere the
  entry spreads: node 2 cannot move past it (`checked_add(1)` overflows, and the node does
  nothing). In the simulator its copies get surplus copies at once, and the stores keep them for
  good: I17 fails at every seed once the boxes are still (a box holds a copy placement does not
  give it), and after the stand-in the member is passed over for good. A reboot does not help: a
  boot raises the stored incarnation by one, far below the maximum.
- **An entry a little ahead**, risen now: node 2 sees a later beat of itself, moves to the next
  incarnation, and is never `down`. The same entry said to be 20 s old makes it `down` at once
  (the entry is a later beat, and its age says it rose 20 s ago), until node 2's next beat.
- **Its current beat said to be old**: for the same beat the earlier moment wins (decision 0006:
  so that a node's own estimate handed back does not drift younger), so node 2 is `down` on
  node 0 at once, though it is linked to node 0 and beating, until its next beat rises. Repeated
  at every beat, it flaps.
- **By one member, and by a path attacker**: the same. A member sends the entry in its own
  heartbeat; anyone on the path between two boxes can put the same bytes on the link (links are
  not encrypted and have no integrity, R5).
- **What it does to the store since 0063**: a member seen `down` is missing at the next instant
  and its copies get surplus copies; seen `up` again, they are let go. One liar flapping a member
  once a second for 20 s made the boxes send 593 to 835 KB of object bytes beyond the honest run
  (the whole store is 90 KB, n2's share about 36 KB: that share copied and let go at about each of the 20 flaps), and at one seed
  more than I18's repair budget. When the liar stops, the member is `up` at its next beat and the
  surplus goes (every invariant held at the end, 4 seeds of 5). With the maximum incarnation it
  does not end. The member's own copies are not taken from it (it stays chosen), so no share is
  lost from it; what it loses is to be counted: surplus copies elsewhere for good, its replicas
  stood in for after the apps' interval.

## The rule

Two rules, and a fix that stands on its own.

1. **An incarnation is the member's own to raise, and is signed.** A member signs (with its node
   key, under a new membership domain, `bramble-membership incarnation` `00`) the mesh id, its
   node id and its incarnation, when it boots and whenever it moves to a later one, and sends
   this **signed incarnation** on every link to a member before its first heartbeat of it. A
   member takes one from a member peer if it verifies and is later than the one it holds of that
   member, holds the latest, passes it on once to its other member peers, and hands the ones it
   holds to every new link to a member: as the word of leaving is (0063). A heartbeat entry of
   an incarnation later than the signed one held for that member is ignored. Others can relay a
   member's incarnation, never mint one. Bytes: a new message kind, 9, `incarnation`: node id
   `[32]`, incarnation `u64`, signature `[64]`, 106 bytes, the same shape as `leaving`.
2. **`down` is a node's own observation.** What others say of a member (its beats and their ages)
   can make it `up` or `suspect`, never `down`. A node sees a member `down` only when it has
   itself had no **rise** of the member (a later beat taken, from any peer) for the `down`
   interval by its own clock, or when it holds the member's own signed word of leaving. The
   current beat said to be old makes the member `suspect` at most, which moves no copy (the store
   counts `suspect` as `up`); a forged later counter is a rise, after which the member, seeing a
   later beat of itself, moves to its next (signed) incarnation within a beat or two, and is never
   `down`.
3. **An incarnation at the maximum is an error, never a state.** A node whose stored incarnation
   is at the maximum refuses to boot (`Error::Stored`, as for a stored state that does not
   decode); a node handed a later beat of its own at the maximum reports it (an event) and does
   not sit in it. With rule 1 only the member can sign a later incarnation of itself, so this
   happens only to a node restored from a copy older than its own signed later incarnation, at
   2^64 boots.

### What it costs

- **Bytes**: one message kind (106 bytes). Heartbeats are unchanged (52 bytes an entry).
- **Idle traffic**: unchanged (1,740 / 2,520 / 1,008 B/s per box in 0059's generations): signed
  incarnations move only at a boot, a raise, and a new link (one per member a node holds: for
  nine members, under 1 KB a link).
- **How fast a real loss is seen through others**: unchanged where beats arrive as they rise
  (`down` at `T + D + down`: the last rise arrives at `T + D`). Slower where a node learns of a
  silent member late, through a reconnection or a newcomer's first heartbeats: `down` the
  `down` interval (15 s) after it learned, where an old beat's age made it `down` at once. That is
  0063's first-heard shortcut, lost; measured below. A place that says it is leaving is followed
  at once, as before (the word is signed and handed to new links).
- **The checker**: I4 now asks a node to see a member `down` by when it took the member's last
  beat plus `down` (it counts only beats the node takes: from a member, of a member whose signed
  incarnation it holds); the pinned hash moved, `eeced55e…` to `952c5f55…` (a new message on
  every link at the start). Gossip's own pinned long run moved too (`tests/vectors/run.txt`).

### What a path attacker and a hostile member can do

| | Today (before this) | After this | After private links (R5) |
|---|---|---|---|
| **Path attacker** (bytes on a link between two boxes) | make any member `down` everywhere, for good (an entry at the maximum incarnation), or flapping (old ages): its copies taken again and again, the stores' placement off for good | make a member `suspect` (no copy moves); force it to its next incarnation (a signature, 106 bytes a link) once per forged later counter; keep a dead member looking alive by forged later counters, so that no one covers for it | nothing: a link's bytes are its two ends' |
| **Hostile member** (R7's) | the same as a path attacker | the same as a path attacker after this, from inside, and whatever else a member can do (lie in the map, hold copies back) | the same: it is a member |

What a hostile member can do is R7's (removing a member), not this record's; signing every beat
would close "keep a dead member looking alive" at 64 bytes more an entry of every heartbeat (idle
traffic more than doubles), and is not done.

### Not chosen

- **A bound on how far ahead an entry may be** (of the highest seen, or seen signed): it stops
  the maximum when a beat is held, not an entry planted for a member a node has not heard yet,
  and it does nothing about the current beat said to be old.
- **Signed incarnations alone**: they stop the maximum and minted incarnations, not ages: the
  current beat said to be old, or a later counter said to be old, still makes a member `down`.
- **`down` by own observation alone**: it stops ages, not the maximum incarnation (a member that
  cannot move past it never rises again, and is `down` by every node's own observation).

- **A witness's signed statement that it saw a member go `down`** (asked at the checkpoint, to
  keep 0063's first-heard shortcut: a newcomer would take `down` at once from a witness it has a
  link to). The statement: mesh, the member, its incarnation, the witness, the witness's
  signature: 32 + 8 + 32 + 64 bytes and the kind, 138 bytes. When a member vanishes, every other
  member sees it `down` within about a heartbeat of each other, so every one of them is a
  witness: `n − 1` statements, each relayed once over every link, `(n − 1)·links·138` bytes per
  loss (nine boxes fully linked: 8 × 72 × 138, about 80 KB), unless capped (say the first two per
  member and incarnation a node holds, relayed; then about 20 KB), and every one dropped at the
  member's next signed incarnation, and handed to new links meanwhile (another `k·138` bytes per
  link per member down). What it leaves open: a hostile member (R7's) can witness a false `down`
  for any member, at once and everywhere, which is the very thing this record closes for path
  attackers; asking for `k` witnesses only raises the number of hostile members needed. What it
  buys: a newcomer follows a vanished place at once, not 15 s after it learned of it (below), in
  the case where the place vanished without its `leave` (a tab whose `pagehide` send was lost,
  a box unplugged). **Not chosen for now**: it is not clearly cheap, it reopens to members what
  rule 2 closes, and the case it serves is already covered by a `leave` that arrives. The owner
  can ask for it; the sizes are above.

## As built

- **`bramble-membership`**: the domain `bramble-membership incarnation\0`,
  `SecretKey::sign_incarnation`, `NodeId::verify_incarnation`.
- **`bramble-gossip`**: message kind 9 (`incarnation`), the same 106-byte shape as `leaving`
  (one `Statement` type for both). A member sends its signed incarnation on a link before its
  first heartbeat of that incarnation there (`told_own` per link), so after a raise (a later
  counter of its own, a later signed incarnation of its own, a `leave`) the next heartbeat on
  each link is preceded by it. A node hands every signed incarnation and word it holds to a peer
  when its `hello` names this mesh and again when its digest changes (it may count members now
  that it dropped before), and keeps verified ones of nodes it does not count members yet (at
  most `MAX_GRANTS`), for when it does. No beat of an incarnation later than the one signed is
  taken. A rise is a later beat taken, noted on this node's clock; `down` is the `down` interval
  after the last rise, or the member's word of leaving. A later counter of its own moves a node
  to its next incarnation; a later incarnation of its own only by its own signed incarnation.
  `checked_add` at the maximum reports `Event::IncarnationSpent` (a boot at the maximum already
  failed, `Error::Stored`). New public: `Node::signed_incarnation`.
- **`bramble-sim`**: `Action::Forge` (a lie: one entry about a member, from a member, to its
  linked peers; the checker lets a member lied about look `suspect` or `up`, never `down` while
  reachable), a matrix scenario `a-liar-in-the-mesh` (n1 lies about n2 and n3 every 700 ms for
  60 s in the three forms, links flapping; 57 scenarios now), and the measure `what_a_liar_does`.
  I4 as above.

**Laws** (property tests and examples): `tests/forgery.rs`'s
`no_lie_makes_a_beating_member_down` (any sequence of entries, about any member, from any member
peer, of its own incarnation with any counter, a later one, or the maximum, with any age: no
member is ever `down` at any node, and every member is `up` again on every node near enough
once the lies stop); the reading's four cases as examples (the maximum and a later incarnation
not taken; its current beat said to be old: `suspect` at most; a later counter: the member moves
on and is never `down`). Each rule checked against its absence: with `down` by age again, or with
unsigned incarnations taken, three of the five fail. `tests/laws.rs`' silence laws restated: a
silent member is `down` on a node the `down` interval after its last beat reached it, and never
`up` from `T + suspect` on. Vector: `tests/vectors/incarnation.hex` (and the hand encoder).

## Measures, before and after

In `bramble-sim`, release, the development machine.

**The liar** (`what_a_liar_does`, 5 seeds):

| | before | after |
|---|---|---|
| n2 flapped once a second for 20 s: object bytes beyond the honest run | 593 to 835 KB (I18 at 1 seed of 5) | 0 |
| n0 saw n2 `down` | 20 times (18 at one seed) | never |
| n2 at the maximum incarnation | `down` for good, I17 at every seed | not taken; every invariant held |

**Generations** (`generations_handover_sweep`, 20 seeds each, with the matrix's faults): a place
that vanishes is followed from a handover of 17 s in a rooted mesh (18 of 20 kept everything at
16 s, 20 of 20 from 17 s) and 18 s in a claimed one, where 0063 had 7 s and 8 s: the place before
vanished 8 s before the next one's contact, the newcomers never heard it beat, and they see it
`down` the `down` interval after they learned of it (15 s), plus the transfer. A place that says
it is leaving is followed as before: from 1 s rooted (20 of 20) and 2 s claimed. The matrix's
handovers (20 s vanishing, 10 s leaving) are unchanged and hold at the 10,000 seeds. On wasmnet,
in 0062's `places` (C joining after A was switched off without a word): C takes A's share about
20 s after it joined, where 0063 gave about 1 s (below); with A's `leave` heard, at once.

**Idle traffic**: unchanged, 1,740 B/s per box with places one and two, 1,008 B/s with place three
alone up. **An outage's cost** (`what_an_outage_copies`): unchanged, 0 up to 10 s, 29,666 B (seed
0) past `down`. **Calm generations**: contact to one map and copies again after a loss as in 0063
(copies again 8.5 s or 14.1 to 14.6 s vanishing, 0 ms leaving).

**On wasmnet** (every scenario binary and `brambled`'s checks pass on the merged branch). 0062's
`places`, `measure_how_long_the_last_place_must_stay` (C added `gap` after A was switched off
without a word, B staying; seeds 1 and 2):

| Gap | C saw A `down`, after C was added | first copy of the page's file at C: 0062 / 0063 / now | of the object: 0062 / 0063 / now |
|---|---|---|---|
| 2 s | 15.7 and 16.1 s | 42.3 s / 12.3 s / 19.8 s | 2.8 to 3.2 s / 2.9 and 3.2 s / 3.0 and 3.1 s |
| 20 s | 15.8 and 16.1 s | 34.6 s / 0.7 and 1.3 s / 19.8 s | 2.8 to 3.2 s / 0.9 and 1.3 s / 2.9 and 3.1 s |
| 50 s | 15.8 and 16.0 s | 34.6 s / 0.7 and 1.3 s / 19.8 s | 2.8 to 3.2 s / 0.9 and 1.3 s / 2.9 and 3.3 s |

C now sees A `down` the `down` interval after it took A's last beat, whenever A went, and takes
A's share about 4 s after that (the store takes the report in at the next instant, then the map
and the transfer): about 20 s after it joined, where 0063 gave about 1 s once A had been gone
long enough and 0062 35 s. With A's `leave` heard (the page's `pagehide`), at once. In the
scenario's own steps the page's file is at C (n8) beside B (n3) by 110 s, as with 0063, and
nothing is lost; two places per generation still lose the page's file (C's store interfaces
answer `503` at 160 s), as in 0062 and 0063. Unchanged by this record: the leave checks' boxes
(n1 to n4 see n0 `down` 1 to 2 ms after its word, n4 with no link to it, through the others),
the outage check (n2 seen `down` 14.3 s after it went off), `sites` (the big file safe 14.4 s
after the cut), the noticeboard's plug (3 of 6 notes stored only) and `brambled`'s leave (seen
`down` 5 ms after `host quit`, both copies held 10 ms after).

**10,000 seeds** over the 57 scenarios: 0 failed.