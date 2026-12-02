# 0006. Gossip: pull sync, beats with incarnations, and proven members only

Status: accepted for rung 2 (`bramble-gossip`). The formats are in `docs/protocol.md`
("Gossip").

## Context

Rung 2 is the state machine that runs on every node: it spreads grants, tracks who is alive
and runs the join exchange (PLAN D1, D6 to D10, D13, D14). It sits on the link seam of D7:
authenticated peers, reliable and ordered messages per link, links that come and go, and
nothing else. It must be deterministic, bounded against outside bytes, and simple enough at
home scale (tens of grants, a handful of nodes) to be obviously right.

## Decisions

### One machine, `Node`, with outputs in a fixed order

`Node::boot(config, stored, entropy, now)` and `Node::handle(now, input) -> Vec<Output>`, plus
`next_deadline()`. One call's outputs are: at most one persist, the reply, sends and closes,
events. The persist comes first so a host that carries outputs out in order writes state before
it speaks. Persist is emitted only when the blob's bytes change. Commands are inputs and get
exactly one `Reply`; the random bytes they need (nonce, token id) are fields of the command.

Not chosen: a poll-style API (`handle` then `poll_output` until empty). It adds a state the
caller can get wrong and buys nothing when the outputs of a call are small.

### Sync by pull: digest, then ids, then grants

Every peer of the mesh learns a node's digest (hello, a digest message on every change, every
heartbeat). A node that sees a differing digest sends **all** its grant ids; the peer answers
with **one** grants message holding what the list lacks, parents first, cut to fit 64 KiB. One
question is open per link; the asker asks again only if the answer taught it something or the
peer's digest moved meanwhile. Each side fetches its own gaps; nobody pushes.

- At home scale the id list is a few hundred bytes. Sending all of it means one round trip
  finds every gap, with no reconciliation protocol to get wrong.
- "Exactly one answer per question" lets a node keep one open question per link, which bounds
  what a chatty peer can make it send, and the reply size cap makes paging fall out of the
  same rule.
- A digest change is announced at once, so a join or a sync finishes at the speed of the
  links, not the heartbeat; the digest in heartbeats is the safety net D10 asked for.

Not chosen: pushing new grants to every peer (needs parents-first buffering at the receiver
and duplicates traffic); exchanging heads and walking back (fewer bytes, more round trips and
more state); set reconciliation sketches (clever, unneeded at tens of grants).

A node holds at most 1,024 grants per mesh, which keeps an ids message at 32 KiB and a
heartbeat for every member under 64 KiB. Past it the node takes no more grants. That is a v0
limit, far above home scale.

### Health from beats: (incarnation, counter), merged by maximum

As PLAN D9: a counter bumped every interval and a vector merged by maximum per node, so health
reaches nodes with no link to the member. Ordering beats by (incarnation, counter) with the
incarnation raised at every boot and persisted makes a restart a rise, not silence (a lower
counter) and not the past.

Two additions to D9, both to keep stale beats from looking alive:

- **Every beat carries its age** (amended; see "Amendment: beats carry their age" below).
  The first version instead relayed only the beats of members the relay believed `up`.
- **A node learns its own beat back.** If a node restarts from state older than its last boot
  (a lost or torn write), it reuses an incarnation and its counter is behind what others hold,
  so it would look silent until the counter caught up. A node that receives its own beat later
  than its current one moves its incarnation past it. A host should still make a persist
  durable before sending; this is the backstop. (The first version put the receiver's beat in
  each heartbeat for this; now every held beat is in it.)

A member not heard from since this node booted or learned of it starts `down` (and is not
reported until it changes). Health is never persisted and never changes membership.

Not chosen: health from link state only (direct peers only, as D9 says); wall-clock
timestamps in beats (the machine has no wall clock, and clocks disagree); SWIM-style probing
(more message kinds, and the vector already gives indirect liveness).

### Joining: prove membership first, one peer at a time, retry on change

The joiner names the invite's mesh in its hello, syncs that mesh's grants into a **candidate**
set from any peer of the mesh, and shows the invite only to a peer whose authenticated node id
is a member of the candidate, which must be rooted at the seed whose id is the invite's mesh
id. A peer cannot fake this: grants verify themselves, so membership in the candidate is
membership in the mesh (until removal exists). The member admits the link's node id, never
one named in a message.

- The invite goes to one peer at a time, lowest node id first. Sending it to every proven peer
  at once would work (the same node admitted twice with one token is not a conflict) but makes
  redundant grants for no gain.
- A refusal is an event; the invite is kept. The joiner tries a refusing peer again only once
  that peer's digest changes. That one rule covers "inviter unknown" (the member learns the
  inviter's `Add`, its digest changes, the joiner retries) without timers or a retry budget.
- There is no explicit "you are in" message: the new `Add` changes the member's digest, the
  joiner syncs it, and finds itself a member of its candidate.

### What peers that are not members may do

Sync (only if they name this mesh) and the join exchange, nothing else. Their heartbeats are
ignored entirely, so a non-member cannot move a member's health or, through the own-beat rule
above, its incarnation. A member closes a link whose peer names another mesh; it keeps links to
unclaimed peers, which may later be given an invite. Grants a non-member relays are accepted:
they verify themselves, and a joining node relaying grants it gathered is useful. A message
that does not decode is dropped without closing the link, so that bad bytes have no effect at
all (the transport's admission control, D8, is where unwanted peers are refused).

### One stored blob

Version, secret key, incarnation, then the grant set or the pending invite (never both). The
key is made from the caller's 32 bytes as they are, only when nothing is stored. A stored grant
set the key is not a member of is rejected, as is anything else this crate does not write;
the caller may then boot with nothing, which makes a new unclaimed node.

### Amendment: beats carry their age

Found by the simulator (ADR 0007, "Findings"). A receiver took a higher beat as risen at the
moment it arrived, even when the relay had seen it rise seconds before. So whenever two parts
of a mesh met again, or a node booted, a member that had vanished looked `up` for one more
suspect interval, and a chain of such meetings extended it again: a box unplugged while links
churned could show as up past the `down` bound. Message format version 2 fixes it.

- **Each entry of a heartbeat carries its age**: how long ago, on the sender's clock, its beat
  rose there (`0` for the sender's own). The receiver takes the beat as risen that long before
  now. Ages are durations, so no clock agreement is needed, and they add up along a chain of
  relays. The time on the link is not in the age (it cannot be measured without clocks), so a
  beat looks younger by its delivery delay at each hop, and by nothing else. Health follows
  from the moment: a beat that arrives older than `suspect` makes its member `suspect`, not
  `up`.
- **`u32` milliseconds, saturating.** Four bytes per entry, millisecond resolution like `Time`,
  and about 49.7 days of range, far beyond `down`. An age at or past the top (`2^32 − 1`) means
  "too old to tell", and the receiver ignores that entry rather than guess a moment, so a
  saturated age can never make a beat look younger than it is, whatever `down` is configured to.
  Not chosen: `u16` seconds (too coarse for a 1 s heartbeat), `u64` (four more bytes per member
  per heartbeat for no gain).
- **Equal beats: the earliest moment wins.** A node keeps, per member, the greatest beat it was
  handed and, for that beat, the earliest moment it rose. That is a maximum under one total
  order, so the state is the same whatever order heartbeats arrive in across links. Taking the
  latest moment instead would let a node's own estimate come back to it younger by a round
  trip's link time (relayed, then relayed back), and keep a dead member `up` a little longer
  at every echo, without bound in the number of hops. Ignoring equal beats (the first version's rule)
  would make the moment depend on which copy arrived first. A higher beat replaces the held one
  with its own moment, earlier or not: it was sent later, so it is the better evidence.
- **Every held beat is relayed.** The first version relayed only beats of members the sender
  believed `up`, so that a long-dead member's last beat could not look fresh to a node that
  restarted. Its age now does that, exactly, so the rule no longer earns its place: the
  vector is simply the sender's own beat and every beat it holds. That is simpler to state and
  to check (no dependence on the sender's derived health, no special entry for the receiver),
  and it is tighter for health: a node that meets the mesh learns a `suspect` member's true
  moment instead of starting it at `down` with no moment at all. The cost is bytes: a member
  that is `down` (a box whose disk was wiped, until removal in rung 4) keeps its entry, so a
  heartbeat is `36 + 52·n` bytes for `n` members whether they are up or not.
- **Bounds without "links that stay up".** If a member falls silent at `T`, no node sees it
  `up` from `T + suspect + D` on, where `D` is the delivery delay its last beats actually met
  on the way to that node, whatever reconnects; `down` likewise from `T + down + D`
  (`docs/protocol.md`, "Health").
- **The cost: health has a reach.** A relay passes beats on at its own heartbeat, so a beat
  ages by up to one interval at each relay. Over `h` hops a live member's latest beat may be
  `(h + 1)` intervals old (plus link time) when it arrives, so beyond `suspect / heartbeat − 1`
  hops (three, with the defaults) a live member may look `suspect` now and then. That is the
  truth about what the node knows; the first version hid it by restarting the clock at every
  hop, which is the very fault this amendment removes. Homes are a hop or two deep (a mesh, or
  a hub); a deeper mesh raises `suspect`. Not chosen: relaying a beat as soon as it rises (a
  push on every change, which breaks the idle traffic bound of one heartbeat per peer per
  interval).

Not chosen: timestamps (needs agreeing clocks); dropping beats older than `suspect` from the
vector (a rule to state and check, for bytes the home scale does not miss); adding a fixed
allowance for link time to every age (a guess that is wrong on every link; the bound states
the real delay instead).

## Departures from the brief

- **Beat ages, and the own-beat rule** (above): additions to D9, not in the brief.
- **Corrupt stored state is an error**, not silently a new node: a host may want to keep the
  bytes, and a new key is not something to do by accident. A host that cannot recover passes
  `None`.
- **Events** have no `peer-up`/`peer-down`: the host sees links itself. `MemberAdded` is
  raised for every member a node's view gains, including at boot and on joining, so an event
  stream alone tells who is in. A `TokenConflict` is raised again if more `Add`s use the token.
- **Close** is used only for a peer that names another mesh. Garbage and non-member chatter are
  dropped, not answered with a close.

## Consequences for later rungs

- **Simulator (rung 3)** drives `Node` directly: it supplies time, entropy and the disk, and
  carries out outputs. The in-test network in `crates/bramble-gossip/tests/common` is a small
  model of it: zero-delay links, per-link order, any interleaving.
- **Removal (rung 4)**: proven membership, health tracking and heartbeat acceptance all read
  the resolved members, so a `Remove` takes effect in them without new code here; what to do
  with the links and health entries of a removed node, and whether a removed node's grants are
  still synced, are rung 4's questions.
- **Node component (rung 5)**: the host must give each link's authenticated node id, keep
  per-link order, and persist before sending. The member set for karyon's `AccessControl`
  (D8) comes from `Node::grants`.
