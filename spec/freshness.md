# Freshness

Status: settled by W2's measure (decision 0007, "Leaving, and the measures"); "In step" mended by
decision 0087. What a fresh grant (model.md, section 10) means, what tells the core a box is in
step, and what it costs. It adds no bytes: the signal rides on the heartbeat, its digest and the
beats it carries (records.md, section 5).

## The rule

- **The property.** A fresh grant (`fresh` d) lets an ask at time t on box B only if B was **in
  step** with another member at t − d or later. A box cut off for longer than d refuses by it,
  with `condition` `fresh` and words that say it could not check, and stays useful for everything
  durable. A box never in step since its core started refuses by it too.
- **In step at t**: B holds all that a member peer held at a time not before t: the peer, on a
  link that proved its key, sent a heartbeat whose digest is B's and which echoes B's own beat
  that B first sent at t, by B's wall clock (decision 0087). The peer heard that beat after t and
  held B's record set when it sent the heartbeat, after it. One member is enough. A digest that
  came in a hello or a `digest` message, an echo of another incarnation, of a beat B did not send
  or of one older than the last 64 it keeps: no stamp. So an ask at time t on B lets a `fresh` d
  grant through only if B holds all that a member held at a time not before t − d.
- **The record's field.** The condition `fresh`, key 1 of a grant's conditions, milliseconds
  ([records.md](records.md), section 4). Narrowing: a grant issued under a fresh grant is fresh
  with no longer a bound.
- **What the core is given.** `Core::in_step(at)` from its node's gossip, at each such heartbeat,
  `at` the wall clock's reading when the echoed beat was first sent ([hook.md](hook.md), section
  1), never a difference of the box's own time, which stops while it sleeps. A heartbeat with no
  such beat (an echo too old, of another incarnation, or none) gives nothing. The core keeps the
  latest, the larger reading, not the last it was given (a slow peer echoes an older beat than a
  near one; the box's wall clock does not go back while it runs); it reads no clock of its own.
- **What does not need it.** Resolution (records.md, section 7) never reads time or freshness:
  a fresh grant is effective or not like any other, and freshness is checked only when an ask is
  answered.
- **The shortest useful bound.** Every heartbeat carries the digest (decision 0081), one a second
  to every member peer and echoes the beat it last heard, so a box linked to a member is stamped
  at least that often, each stamp as old as its own beat the peer had heard (measured: never more
  than 2,017 ms old; 1,002 ms when the stamp was the moment a heartbeat was handled, before
  decision 0087, and 5,002 ms under the records channel before decision 0081). A bound of 10 s is still the shortest to state: it leaves a box several
  heartbeats lost on a link before it refuses, where it is not cut off. The core admits a grant
  with any bound and the evaluator honours it as written; a bound under 10 s is the issuer's
  mistake, which the owner's tool for grants (W4) should refuse to make.
- **What it costs.** Nothing beyond gossip at rest: the 32 bytes of the digest in each heartbeat,
  which a node sends its member peers whatever freshness asks (the simulator's I5 holds every run's
  quiet windows to heartbeats).

## What W2 measured

Five boxes, the last cut off from the other four for 75 minutes, three seeds, the same to within
0.2 s (`bramble-sim`'s `tests/measures.rs`, `fresh`):

| box | longest without being in step | refused by a fresh grant: d = 10 s | 1 min | 10 min | 1 h |
|---|---|---|---|---|---|
| each of the four linked | 2,006 to 2,017 ms (988 to 1,002 before decision 0087, 4,988 to 5,002 before 0081) | 0 | 0 | 0 | 0 |
| the one cut off 4,500 s | 4,503 s (4,501 before 0087, 4,505 before 0081) | 4,493 s | 4,443 s | 3,903 s | 903 s |

The box cut off refuses a fresh grant of bound d for the cut less d, and honours every durable
grant throughout. The evaluator's own test (`a_fresh_grant_is_refused_on_a_box_cut_off_past_its_bound`)
holds the rule exactly: in step at the bound, yes; a millisecond past it, or never, `fresh`.

## What it settles

1. *One member, a quorum or the owner's word.* One member. A box linked to any member is in step
   every heartbeat; a box cut off from all of them is not, whatever their number. A quorum would refuse
   on a box at a site with one other box, cut from the rest, which is as safe as a box at the
   larger site; the owner's signed word ahead (Token Status List's `exp` and `ttl`) would make a
   fresh grant need the owner's device on line, which "stays useful alone" rules out. Not chosen,
   both.
2. *What a cut costs.* A box cut off for a time c refuses a fresh grant of bound d for c − d, and
   nothing on the boxes still linked. Durable grants hold throughout, and what was taken back is
   honoured on the far side of a cut until the heal and one exchange after (decision 0007: 100 to
   480 ms after the heal, for 3 to 15 boxes).
3. *A stolen box.* It can say anything to its own core, in step included. Freshness bounds an
   honest box cut off, not a dishonest one: a grant whose holder must not act on a box the owner
   can no longer reach is fresh; a grant a stolen box must not use is taken back, and its node's
   key with it, which reaches every box it links to. That is enough for what fresh grants are for.
4. *Signed by the peer.* No. The signal is the box's own, about itself: a signature from the peer
   would not stop the box from lying to its own core (item 3), and against a third party the link
   already proves the peer's key; a digest from a peer that is not a member counts for nothing.

Not settled here: the interval of the digest offers is gossip's, and moves with its version 3
(records.md, section 5); the shortest useful bound moves with it.
