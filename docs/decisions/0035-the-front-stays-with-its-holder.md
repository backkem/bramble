# 0035. The front stays with its holder: claims in the map

Status: accepted, 2026-12-01: the owner's decision 16 ("The opening-up ladder", `PLAN.md`), with
the exception the owner added for boxes in reserve. Amends 0030 ("Who holds it"); settles 0030's
finding 1 and 0032's finding 2. The bytes and the rule are in `docs/protocol.md` ("Visitors: the
front"); the code in `components/bramble-appnet` (`front.rs`: `FrontClaim`, `front_holder`) and
`components/bramble-node` (`front.rs`).

## Context

Since 0030 a site's front was held by the first box of a ranking that the deciding box saw `up`.
When the box ranked first came back after a failure, the front moved back to it, and a request
whose bytes had all reached the old front waited for the visitor's own timeout (0030, finding 1;
measured again in 0031 and 0032: in `front-power` seed 2, two fetches begun after the return were
lost). A box whose cable is pulled hears no site-mate and takes the front for itself (0032,
finding 2); with the cable back the ranking decided which of the two kept it, so the front could
move off the box the visitors had been using all along.

The owner decided: the box that holds the front keeps it until it fails. One exception: a box in
reserve (low power or ephemeral, 0031) that holds it hands it back as soon as a box of its place
that is not in reserve is up again; the cost of that one move is accepted there.

The constraint: every box still decides alone, with no election and no new message. A box must
be able to tell, from what it already hears, who holds the front now; the ranking alone cannot say
it.

## Decision

### A claim in the map

The holder says so in the shared map, under its own owned key `front`: a **claim**, nine bytes,
version `1` and its incarnation. A box writes its claim when it asks its fabric for the front and
holds no live claim of its own, and deletes its claim when it holds no front and the claim is dead
or another box's beats it. A claim is **live** while it names its owner's incarnation as gossip
knows it now: a box that crashed holding the front comes back in a new incarnation, and its old
claim counts for nothing (it deletes it once it has decided). No message is added; the map
carries the claims like any other entry, and its order of versions (a hybrid logical clock, 0033)
says which claim is older.

### One rule on every box

Of the candidates of the site that are `up` in the deciding box's view (itself counting as `up`):

1. the **tier** is those not in reserve, if any is up; else those in reserve;
2. in the tier, the one with the **oldest live claim** holds the front (on equal counters, the
   first in the ranking);
3. if no box in the tier has a live claim, the **first in the ranking** holds it.

So:

- **A holder keeps the front while it is up.** A box that returns finds the holder's live claim
  and leaves the front where it is. Nothing moves when a box comes back, so nothing is lost then.
- **Two holders after a split inside a site settle on the older claim**, the moment each hears
  the other: the box that took the front first keeps it, the other lets go and deletes its claim.
  After a cable pulled from a box that did not hold the front, that is the box the visitors were
  using all along: nothing moves for them.
- **A box in reserve hands the front back** because a box not in reserve being up changes the
  tier, whatever the claims say. Its claim no longer counts once a box not in reserve is up, and
  it deletes the claim as it releases. The box that takes over writes its own claim, which counts
  in the tier; the reserve box's claim is gone.
- **Two boxes not in reserve never trade the front back and forth.** The holder changes only when
  it is no longer `up` in a box's view, or (for a holder in reserve) when a box not in reserve
  comes up. A box that is not holding never writes a claim, and a claim written later is newer
  (a box that heard the holder's claim writes past it; one that did not writes with its wall
  clock, within 0033's bound), so no claim older than the holder's appears while the holder is up. A property test states this over any sequence of boxes
  coming and going (`the_front_moves_only_when_its_holder_fails_or_is_in_reserve`, in
  `bramble-appnet`).

### Waiting for a claim to arrive

A returning box learns the holder is `up` from gossip and learns the holder's claim from the map's
repair. Both start when the links come up, and gossip may be first. So a box that does not hold
the front does not take it until every candidate of its site that is `up` in its view, in its tier
or a better one, has been `up` for **2 s** (`CLAIM_WAIT_MS`). On a LAN repair brings a small
difference in a few round trips. A box in reserve does not make a box that is not in reserve wait
(its claim cannot count against it), so the hand-back from a phone stays as fast as before.

The cost: a site whose boxes all start together takes its first front 2 s later than before. When
the holder fails there is no wait: the others have been up a long time.

### When the wait is not enough

If a claim takes longer than 2 s to arrive (a large map after a long absence, a slow link between
sites), the returning box may take the front for the time it takes the claim to arrive. Two fronts
with one address and MAC are then on the LAN. The rule settles it as soon as the claim arrives: the
returning box's claim is newer, and it lets go. This is the same as a cable pulled from a box that
did not hold the front.

### What it does not settle: a cable pulled from the holder

If the holder's own cable is pulled, the other box sees it fail and takes the front after
`suspect` (4 to 5 s, as when a box loses power). Behind its cable the old holder keeps its front
and its claim, which is older. With the cable back, the older claim wins: the front moves back to
the box that was cut off, and a request whose bytes had all reached the stand-in can wait for the
visitor's timeout, as in 0030's finding 1. Neither box can tell from what it hears whether it or
the other was the one cut off. The node does not see its own link state (`docs/wasmnet-needs.md`).
Accepted for now; the case played on the harness and the page is the one 0032 met (the cable of
the box that did not hold the front).

## What was not chosen

- **The newest claim wins.** It handles a cable pulled from the holder, but turns 0032's finding 2
  (the cable of the box that did not hold the front) into a move away from the box the visitors
  were using. That case is the one met.
- **An isolated box takes no front.** A box that hears no member at all would not take a front.
  But a single-box site with its uplink down (the cabin during a cut) hears nobody and must keep
  its front, and a site whose other box is off while the Internet is down would have no front.
- **The longest-up box holds it**, from gossip's view of beats. That is no rule for a split inside
  a site: both boxes were up throughout.
- **A hand-over in order** (the holder told to let go, the next told to take). It needs a message
  and an agreement, and the owner asked for no move at all.
- **Waiting for the map to be "in touch" with every site-mate** in place of the 2 s. It needs a
  new event from `bramble-state` (a repair session with a peer followed to its end). That is a
  protocol change for a case the wait covers on a LAN; it is the next step if the wait proves
  short.
- **No exception for boxes in reserve.** The owner chose the exception: a phone should not keep a
  site's front once a box is back.

## Scenarios

- `front-power` (`scenarios/tests/front.rs`): the holder loses power at 20 s and is back at 40 s.
  Now no box at home takes or releases the front after 40 s, the returning box's `front-holder`
  names the stand-in, and every fetch begun from the return until the cabin goes off is answered
  (it allowed losses in the 8 s after the return).
- `front-cable` (new): the cable of the home box that does not hold the front is out from 20 s
  to 35 s (the harness takes the node's, the router's and the front's cables down, and the cable
  of a front made behind it within 50 ms). The holder takes the front once, before, and never lets
  go. The spare takes the front behind its cable, claims it, lets go within a second of the cable's
  return and deletes its claim. Every fetch at home is answered.
- `labels-phone` (`scenarios/tests/labels.rs`): unchanged, as the owner's exception asks: the
  phone hands the cabin's front back when the cabin's box returns.
- Unit tests in the node (`front/tests.rs`): a returning box leaves the front with the holder;
  a box back before the holder's claim reached it waits for the claim; two holders settle on the
  older claim; a box in reserve hands the front back and the box that takes over does not wait
  for the phone's claim.

## Measures

Seeds 1 and 2. "Before" is the same suites on this tree before this decision (task 2's run).

| | before | after |
|---|---|---|
| `front-power`, the box back at 40 s | front back to it at +28 ms (seed 1) and +639 ms (seed 2); 0 and 2 fetches lost in the 8 s after | no move; 80 fetches begun from the return to 50 s, none lost (both seeds) |
| `front-power`, takeover after the plug pulled | +4252 / +4103 ms | the same |
| `front-cable`, the spare takes the front behind its cable | (not played) | +4252 / +4103 ms after the pull |
| `front-cable`, the spare lets go after its cable is back | (not played) | +257 / +604 ms |
| `front-cable`, fetches at home (248 each run) | (not played) | all answered: none `503` (seed 1), 6 `503` (seed 2, below) |
| `labels-phone`, the cabin's box back | the phone let go at +31 ms, the box took the front at +28 ms | the same |

## Findings

1. **A cable put back brings its box's front back with it.** In `front-cable` seed 2, from the
   cable's return until the spare let go (604 ms, the time for gossip to see the holder `up` again
   over the re-dialled links), the spare's front was on the LAN beside the holder's, with the same
   address and MAC. Six fetches reached it, and its router, which had heard no one yet, answered
   `503 no-live-replica` (`n1` `ingress ... reason=no-live-replica` at 35,010 to 35,506 ms;
   observed in the journal). In seed 1 the release took 257 ms and no fetch reached the spare.
   This is not a move of the front (the holder never let go), and a real box with one network
   port does the same. The test counts such answers inside that window and requires every other
   fetch to be answered. It would go if the node could see its own link state, or if a box took
   the front only while its router has a live replica of an app the front names. Parked.
2. **The first front of a site comes 2 s later** after all its boxes start together: the claim
   wait. Not measured separately; every scenario's visitors start after it.
