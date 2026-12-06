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

## Addendum (2026-12-06): a look in flight when a cable is pulled

**What the check claimed.** The page's test (`web/test/run.mjs`, section 6) pulls the cable of a
home box that does not hold the way in, and asserted: from the pull on, every request at home is
answered, but for a `503` within a second of the cable's return (finding 1). It failed about one
run in ten (twice in some twenty runs on 2026-12-06):
`b00076 sent 150851 ms, answered 160851 ms: timeout`, with Barn's cable pulled.

**What was true.** Two things, measured on wasmnet (`front.rs`: the ignored exploration
`explore_cable_from_a_replicas_box`, 404 runs; then the check `a_cable_pulled_while_a_look_is_answered`)
and in the page (the check's new lines):

- **The check counted from the click, and the run pulls later.** The page's clock at the click
  lags the run: the pull is carried out at the end of a later step (550 ms later in the first
  run of the loop below). A look sent between the two was counted as sent "from the pull on"
  though it was sent before the pull. Section 5 already counted from the step its cut was carried
  out at (`cutDone`); section 6 did not.
- **A look in flight to a replica on the pulled box is lost.** The front's router sends the look
  to home's replica; if that replica is on the box whose cable is then pulled, its answer is
  behind the cable. The router waits 10 s for an answer head and answers `504` (decision 0015),
  and the visitor's patience is also 10 s from its send, so the visitor times out first. On
  wasmnet, with home's replica on the pulled box (seed 2, the page's case): a look sent at
  20,000 ms was lost with the pull at 20,020 ms and answered with the pull at 20,040 ms (it took
  42 ms); the router's `504`, naming the pulled box, came at 30,012 ms. In all 404 runs (pulls
  every 20 ms from 19,900 to 21,900 ms on each home box, seeds 1 and 2), **every look sent after
  the pull was answered**: 809 per sweep. With the replica on the pulled box the slowest took
  424 ms (a connect that timed out at 300 ms, then the cabin's replica). With no replica there
  the slowest took 5,024 ms: the replica's store waited its patience (about 5 s) for a copy held
  on the pulled box before another source (0063, finding 4); slow, not lost. Pulling the holder's
  own cable (the case this record leaves open) lost the look in flight the same way, through the
  front behind the cable, and the slowest after the pull took 7,120 ms (the front taken over
  after about 4.1 s).

So the README's limit ("a request in flight when a place is cut off is lost") holds for a box's
cable and power as well, and it now says so: "A request in flight when a place is cut off, or when
the box answering it loses its cable or power, is lost; the visitor's next one is answered."

**The law now checked.** In the page (section 6) and on wasmnet (`front-cable-replica`, seeds 1
and 2, twice each, identical): counted from the step the pull was carried out at, every request at
home sent after the pull is answered, but for a `503` within a second of the cable's return; a
request already sent and being answered by a replica on the pulled box may be lost, and is
counted, not failed. The page checks that each such loss has the router's `504` naming the pulled
box; wasmnet checks the same, and that the look in flight is lost exactly at the seed where the
pulled box runs home's replica.

**Bounds for a request sent after a pull**, measured on wasmnet (the 404 runs, seeds 1 and 2):
0.42 s when the pulled box ran home's replica (a connect that times out at 300 ms, then the
cabin's replica); about 5 s (5.02 s) when it only held a copy a look needed (the store's
patience); about 7.1 s (7.08 and 7.12 s) when it held the way in (the front taken over after
about 4.1 s). All inside the page's 10 s.

**In the page, and why one run in ten.** The new check ran in the guest in thirteen whole runs
in a row (and a fourteenth to its section 6 before the loop was stopped), all passing. In two of
the thirteen (and in the fourteenth) a look was in flight at the pull and lost, each with the
router's `504` naming Barn 10 s on: the very event that failed the old check. The losses are not
spread at random. Home's replica ran on Barn in every run; Barn's cable was the one pulled in 8
of the 14 (when Shed held the way in). The click follows the test's reading of a look's answer
(section 5 ends on home's board), and the run carries it out some 350 to 600 ms later, so the
pull fell 49 ms after a look was sent in six of those eight runs (1,999 ms after, just before
the next look, in the other two). Whether that look was still open depends on how long looks
took in that run: 38 to 50 ms in some runs, 80 to 90 ms in others (on wasmnet, 38 to 42 ms). Each
run that combined Barn's cable, 84 to 90 ms looks and a pull 49 ms after a send lost its look; no
other did. So the window the page meets is a look's whole duration, phase-locked to the pull, not
a 40 ms slice of a 2 s cadence. What made the slower looks (or the phase) more common in the last
days was not established; no change to the router or the front came with them (`ingress.rs` and
`net.rs` are unchanged since decision 0059's `contact`).

**Not chosen here.** Making the router try another replica when the replica's box stops being
`up` while a request waits (a loss bounded to about 5 s inside the visitor's 10 s): proposed in
decision 0015's addendum of the same date, a rung of its own after the next publication (the
owner's orchestrator). Loosening the check without saying what holds: not done; the check names
the one request it lets go, and why.
