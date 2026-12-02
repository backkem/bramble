# 0031. A device that comes and goes: labels in node facts, a box in reserve, a member like any other

Status: accepted for rung O5 ("The opening-up ladder", `PLAN.md`). Builds on 0011 and 0012 (the
store's placement and stand-ins), 0016 (the reconciler's placement), 0026 (site labels and the
spread over sites), 0030 (the front fact and the front's ranking) and 0028 (the noticeboard). The
bytes are in `docs/protocol.md` ("Node facts"); the rules in "Store: Placement", "Apps:
Placement" and "Visitors: the front".

## Context

Since 0010 a box could say in its node facts that it is *intermittent*: flag bit 0 of the facts
record, from the node's config `intermittent`. Placement then left it out altogether (the store's
and the reconciler's `Input::Avoid`): it never held a copy as a holder and never ran a replica,
and the front's ranking put it last. That is the "leaf that is never relied on" of the
"Intermittent members" bullet in `PLAN.md`.

The owner's second decision for the opening-up ladder (2026-11-30), in the owner's words: "All
devices created equally in theory. We may add low power/ephemeral labels that can inform
placement." Every device is a member like any other; a label informs placement and makes no
second kind of member. The target page (0022) adds a phone or a browser tab at the cabin: it joins
by invite, takes a copy of a file when one is needed, and may stand in as a server.

## Decisions

### Two labels, low power and ephemeral, in place of `intermittent`

A box may state two **labels** in its facts, each a field of no bytes:

```text
 facts = version (u8, 2) · count (u8) · field × count
 field = tag (u8) · length (u16, BE) · bytes
 tag 1 = site label   tag 2 = front   tag 3 = low power   tag 4 = ephemeral
```

- **Low power** (tag 3, config `low-power`): the box runs on a battery or is otherwise short of
  power, so work placed on it costs more than on a box on mains. A phone.
- **Ephemeral** (tag 4, config `ephemeral`): the box comes and goes, and may come back without
  what it held. A browser tab, whose page can be closed and its storage cleared.

They are two because they are two different things a device can say of itself, and the rules
that come later read them differently: a low power box should beat rarely and not be woken (the
"Intermittent members" bullet); a copy on an ephemeral box may not survive it (the question for
the owner below). A phone states low power, a tab ephemeral, a tab in a phone's browser both. In
v0 placement, the front and health read them alike: a box that states **either** is **in
reserve** (`Facts::reserve`).

**`intermittent` is replaced, and the record goes to version 2.** Version 1 kept the flag in bit 0
of a flags byte, and its meaning was "never chosen", which is what the owner's decision moves
away from. Giving bit 0 a new meaning in version 1 would change what existing bytes mean without
saying so; keeping it beside the labels would keep a second kind of member. Version 2 drops the
flags byte (every yes-or-no fact is a field, as 0030 already did for the front) and reads only
version 2: a version 1 record is refused like any other version, so its box is read as stating
nothing (no site, no front, no label) until it writes version 2. No box outside this tree's runs
ever wrote one. Golden vectors in `bramble-facts`: `02 00` (nothing), `02 01 03 00 00` (low
power), `02 01 04 00 00` (ephemeral), `02 02 01 00 05 'cabin' 03 00 00` (a phone at the cabin).

Not chosen:

- **One label** ("comes and goes"). The owner named two, and the two differ in what later rules
  need (power against loss); one label would have to be split later, a version change.
- **Keeping `intermittent` beside the labels** as "never chosen". It is the leaf the owner moved
  away from, and nothing needs it: a box in reserve is not chosen while there is a choice.
- **Version 1 with bit 0 refused or reused.** Either changes what version 1 bytes mean.
- **A weight per label** (a low power box before an ephemeral one, or both labels after one).
  No rule in v0 needs the difference; it can be added without changing a byte.

### Placement takes a box in reserve last

The store and the reconciler each replace `Input::Avoid` (members left out) by
**`Input::Reserve`** (members in reserve, from their facts). Placement keeps its ranking
(rendezvous hashing, unchanged), moves the boxes in reserve after the others with each part in
its order (`place::reserve_last`), and then spreads that ranking over sites exactly as 0026 does:
one queue per site in ranking order, the queues in the order of their best box, boxes taken in
rounds. Skipping (a box `down` for the stand-in interval; for apps, also one without a ready
replica) happens inside the walk as before, so a skipped box's place goes to the next box of its
own site, and a box in reserve is that next box only when its site has no other. So:

- **No box in reserve is chosen while a box of its site that is not in reserve, eligible, is
  passed over** (the law; property tests `reserve_is_taken_last_at_its_site` in both crates, with
  sites, skipping and reserve drawn at random).
- **A box in reserve fills what the others cannot**: the only box at a site, the only box of its
  site left (a stand-in), or the only box left. The walk always returns `min(wanted, eligible)`
  boxes.
- **The spread comes first.** A site whose only boxes are in reserve still gets its one copy or
  replica in the first round, after every site that has a box not in reserve. A phone alone at a
  third site holds that site's copy.
- **With no box in reserve, placement is exactly as before** (`no_reserve_changes_nothing`; the
  simulator's pinned run unchanged; on wasmnet every earlier scenario passes as before, its
  journals changed where the facts record is written, one byte shorter, and where the store asks
  again after a view change, finding 1).

A box in reserve is otherwise a box like any other: it holds the copies it is a holder of, runs
the replicas placement gives it, fetches, serves, and its grants count like anyone's.

Not chosen:

- **Reserve per site only** (each site's queue reordered, the queues in the order of their best
  box of any kind). It gives a site with only a phone the first pick over a site with a box when
  there are fewer copies than sites; taking reserve last everywhere is one rule and one line.
- **Reserve after the spread** (the spread over the boxes not in reserve, then the rest). A phone
  alone at the cabin would then never hold the cabin's copy while two boxes at home could, and a
  cut-off cabin would have nothing to serve from.
- **A score term or a weight.** It would move objects between boxes not in reserve when a phone
  joins; moving reserve last moves nothing among the others.

### The front: reserve last, and only if the box says it may hold one

The front's ranking (0030) put `intermittent` boxes last; it now puts boxes in reserve last, by
the same rule (`bramble_appnet::Candidate::reserve`). Who may hold a front is unchanged: a box
whose config sets `front` (a phone on the LAN may; a tab, which has no edge on a LAN of its own,
does not). With a box not in reserve up at its site, a phone never holds the front; with none
up, the phone does, and gives it back when one returns.

### Health: the same detector, the same stand-in interval, `away` said

Gossip's failure detector is the same for every member: a box in reserve is `up`, `suspect`
and `down` by the same timings. What differs is what the node says: its `health` event carries
**`away=yes`** when a member in reserve becomes `suspect` or `down`. A box that said it comes and
goes going quiet is normal; a reader (the page, a dashboard to come) shows it as away, not as a
fault. Nothing else in the node raises an alarm: the consequences that would (an object
`unavailable`, `app-stand-in`, a front taken over) follow only if the box held something no other
box holds, which with a box not in reserve at its site it does not.

**Stand-ins start after the same interval.** Sooner would move copies to and from a phone that
naps, on its battery; later would leave an object with fewer copies longer when the phone was the
copy. Neither is a case for a different interval in v0.

Not chosen: a fourth health state in gossip (`away`). Gossip does not read facts, and a member's
health would then depend on what it says of itself; the word belongs to the reader.

### What a copy on a box in reserve counts for

`safe` stays a plain count of confirmed copies (the owner's decision for 0026). A copy on a phone
standing in counts like any other. The case where that matters is in the questions below.

## Finding 1: a confirmation is a promise to keep (the store)

The first runs of `phones-in-rough-weather` (below) failed I14, store safety, in 80 of 400 seeds:
two boxes each let a copy go counting on the other, and one copy was left. Every case was a box
taking a label (or rebooting with an old view of who has one) while it held copies. A non-holder
lets its copy go once `copies` holders have confirmed theirs, and three kinds of "confirmation"
were not promises to keep:

- **An offer counted as one.** A box that receives an offer recorded the offering box as holding
  the object, though a box offers precisely what it holds and will let go.
- **"Held" from a box about to let go.** A box answered an offer "held" for a copy it held but was
  no longer a holder of in its own view (it had just taken a label; the asker had not heard yet).
- **A confirmation from before the view changed.** A box that was a holder confirmed; it later
  stepped back (a stand-in whose box returned) and let its copy go, counting on this box; then this
  box left placement and counted the stale confirmation.

The store now (`bramble-store`, "Replication is pulled"): an offer confirms nothing; a box says
"held" only of a copy it is a holder of in its own view, and sends a status when it becomes one;
and a box forgets every confirmation and unanswered offer when its view of placement changes
(members, the reserve set, sites, a member `down` for the stand-in interval) and offers again. With
the three, 0 of 8,000 seeds of `phones-in-rough-weather` fail. The same race was possible before
this rung whenever placement changed under a non-holder (a box joining, a stand-in stepping back);
it had not shown in the matrix. Why the three suffice, informally: a box lets a copy go only on
`copies` promises given by boxes that were holders in their own view when they gave them, after
this box's view last changed; a box that gave one breaks it only by letting go itself, which needs
`copies` fresh promises of its own, so a promise broken is always replaced. A cost the other way:
a box whose view lags keeps a copy it could let go until its view catches up (the store example
`a_phone_in_reserve_holds_copies_only_when_no_other_box_can` shows it for a box given no reserve
set after a reboot).

## In the simulator

`bramble-sim` states the labels as owned facts `low-power` and `ephemeral` (any value), feeds the
reserve set to every store and reconciler, and its document placement takes boxes in reserve
last. The simulator has no sites, so the law is checked over one site, the whole mesh:

| | Invariant | When it is checked |
|---|---|---|
| I22 | **Reserve last** (replaces "intermittent boxes"): once still, a box in reserve runs a ready replica of an app only where every running member not in reserve that can run it runs one, and holds a copy of an object only where every running member not in reserve holds one. Stated without the ranking, so it checks the document placement too | every 100 ms once still; the end |
| I17, I20, I24 | as before, against the document placement with boxes in reserve last | as before |

I24 also changed: a box that placement comes to count on only when a box ahead of it takes a label
may already have been gone, and seen `down`, for a while; its away time now starts when it went,
and a return shorter than the state bound (a box back for a moment before a split, never seen)
does not end it. Both were I24 failures in `phones-in-rough-weather` of a correct reconciler.

New scenarios (the matrix has 46): `a-phone-stands-in` (four boxes, one a phone; its app's two
chosen boxes unplugged for 80 s: the phone stands in for copies and the app and steps back; then
the phone off for 40 s: nothing moves) and `phones-in-rough-weather` (seven boxes, two in reserve,
one dropping its label at 100 s and another taking one at 120 s, objects and two apps, one with
more replicas than boxes not in reserve, under flaps, splits and crashes). `a-sleeping-laptop`,
`a-laptop-runs-nothing` and `facts-follow-the-box` state `low-power` where they stated
`intermittent`; with four boxes not in reserve beside it the laptop is still never used.

## Scenario on wasmnet

`scenarios/tests/labels.rs` (`labels-phone`), on the `sites` harness (decision 0026): the
noticeboard (two replicas, `noticeboard.local`) on three boxes, n0 and n1 at home and n2 at the
cabin, every box allowed to hold its site's front; a visitor at the cabin fetches
`noticeboard.local` every 250 ms from 12 s to 218 s; the owner puts three files (3,000 to 5,000
bytes) through n0 at 12 s. A fourth box, n3, is added at the cabin at 14 s and joins by invite,
stating `low-power` and `front`. The same scenario without n3 (`labels-none`) is played beside it
for the comparison.

- **All up** (to 40 s): the boxes running the replicas and what each of n0, n1, n2 holds are the
  same as in `labels-none`; n3 holds 0 objects, runs nothing, takes no front, and prints no line
  that moves anything.
- **The cabin's box unplugged** (40 s to 110 s): n3 takes the cabin's front, then stands in for
  n2: a replica of the board and a copy of every object n2 held (n3's disk then holds what n2's
  did). Every fetch outside the 8 s after each change is answered.
- **The box back** (110 s): the front goes back to n2, n3 steps back and lets its copies go; at
  139 s n3 holds nothing and n2 what it held before.
- **The phone away** (140 s to 200 s, longer than the stand-in interval): n0, n1 and n2 print no
  stand-in, step-back, replica start or stop, front take or release, copy taken or dropped, or
  `unavailable`; every fetch is answered; each of the three prints `health … state=down away=yes`
  for n3, and no health line about n2 ever says `away`.

Seeds 1 and 2, each played twice with identical journals, captures and disks.

The harness gained per-box node config, and each box's front now has a LAN port of its own
(`11 + h`): a box added after a front existed found its node's port taken by the front, and came
up with no cable at all (wasmnet added the device and left the cables out without an error: in the
parking lot).

## Measures

Virtual time; the cabin's box unplugged at 40,000 ms and back at 110,000 ms; the phone off at
140,000 ms and back at 200,000 ms.

| What | Seed 1 | Seed 2 |
|---|---|---|
| the phone a member (`joined`) | 14,480 ms | 14,447 ms |
| with all boxes up: objects held by the phone; on the cabin's box | 0; 3 (12,000 bytes) | the same |
| the phone takes the cabin's front, after the unplug | +4,457 ms | +4,517 ms |
| the phone stands in for the board (`app-stand-in`); its replica ready | +44,457; +44,665 ms | +44,517; +44,725 ms |
| the phone has a copy of every object the cabin's box held | 3 copies by +44,505 ms | 3 by +44,565 ms |
| fetches begun in the 8 s after the unplug and lost | 0 | 0 |
| the box back: front back; the phone lets go of it | +28; +31 ms | +28; +31 ms |
| the box back: the phone steps back; its last copy dropped | +211; +79 ms | +211; +79 ms |
| fetches begun in the 8 s after the box returned and lost | 1 (begun at +0 ms: timed out at 20 s) | 1 (the same) |
| the phone off: `suspect, away` / `down, away` at n0 | +4,504 / +14,504 ms | +4,471 / +14,471 ms |
| the phone off for 60 s: lines that move anything on the other boxes | 0 | 0 |
| the phone back: `up` at n0 | +281 ms | +360 ms |
| the phone's facts record (`cabin`, front, low power) | 16 bytes; the cabin's box (`cabin`, front) 13, which was 14 in version 1 | |
| simulator: `phones-in-rough-weather` | 8,000 of 8,000 seeds pass | |
| simulator: `a-phone-stands-in` | 3,000 of 3,000 seeds pass | |

The stand-in comes 44.5 s after the unplug, as for any box (decision 0026: `down` after about
14 s, then the 30 s stand-in interval); the phone's copies arrive 48 ms after it becomes a holder.
The one fetch lost when the box returns was sent in the instant its front moved back: 0030's
parking-lot case of a request whose bytes reached the old front.

## What the page needs to draw a phone or a browser tab

A phone or a tab is a box like the page's other boxes, the same components, added and invited as
the fourth box is today (decision 0029). What differs is its config and three things the page
reads:

- **Config.** A phone: `app.bramble-node.low-power = yes`, its place's `site`, and `front` if the
  page gives it an edge on the LAN (the scenario's phone has one). A tab: `ephemeral = yes` and its
  `site`, no `front` (a tab has no LAN of its own to answer on). A phone's browser tab states both.
- **Its health.** Every box's `health` line about it carries `away=yes` while it is `suspect` or
  `down`: the page draws it switched off (a phone) or closed (a tab), not failed, as the mock-up's
  words already say.
- **What it holds and runs.** Unchanged events: `replicated` and `dropped` for copies,
  `app-stand-in`, `replica-ready`, `app-step-back` for a server it runs, `front-take` and
  `front-release` for the front. With the other box at its place up these do not occur; the page
  should not expect it to "take a copy of a file" on joining, only when its place's box is gone.

The mock-up restores a lost copy to the phone first (`playground.html`, the restore target sorted
phone first). The real run does the opposite: the phone is the last box its place uses. The page
built on the run (O7, O8) will show that without a change; the mock-up's sentence is the only
thing that disagrees.

## Questions for the owner

1. **Does a copy on an ephemeral device count toward `safe`?** Built: yes, `safe` stays a plain
   count (the owner's decision for 0026). The case that shows the difference: the cabin's box is
   unplugged and a browser tab at the cabin stands in; a note written at the cabin is copied to
   the home box and the tab, and the noticeboard marks it copied (`safe`). The tab is closed and
   its storage cleared before the cabin's box returns: the note is on one box, though it was
   shown as copied. With a low power phone instead, the copy survives the phone going away, and
   counting it is right. Proposal: keep the plain count for v0 (the case needs a box out and a
   tab closed while it is the only other copy); revisit when tabs join meshes outside the
   playground, by not counting a copy on a box that states `ephemeral` toward `safe`, or by
   counting it only once the object also has a copy on a box that does not.
2. **A site whose only box is in reserve gets that site's copy** (the spread comes before the
   label). The case: a phone alone at a third place holds that place's copy, where without the
   spread a second box at home could. Proposal: keep it: a place cut off with only a phone can
   then still serve what the phone holds, which is what the spread is for.

