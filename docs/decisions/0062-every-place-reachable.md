# 0062. Every place reachable: no box is special, and a reachable box never relays

Status: accepted and built for rung T4b ("No tab is special", the tabs ladder in `PLAN.md`),
2026-12-06. Builds on 0019 (system addresses, the entry tunnel, the contact), 0025 (pair tunnels,
paths, the relay), 0057 (`bramble-box`), 0058 (two tabs, one mesh) and 0061 (a passkey finds the
tabs), whose limit it settles. Meets 0059 (admission by an owner key, T5) at the contact. Its
words are the glossary's: a **reachable box** is one with an outer address (0019); the
playground's **way in** is something else, a place's front (0032).

## Context

0061 ended on a limit: once the tab that ran the mesh closed, the tabs left kept their mesh and
new tabs linked, but no new tab's boxes could join. A box at another place joins through a
contact, a reachable box, and only the founding tab's box 0 was one. The owner found that wrong on
2026-12-06 and asked for a mesh that belongs to the owner and depends on no node; and, as the
acceptance of this rung, a mesh whose state replicates to each new tab and lives on after the tab that founded it, and
the one after, closes, checked in simulation as well as in the page.

T4's builder had tried the obvious step, a joined tab's box 0 given an outside address as well,
and joins then failed in two of three runs; it put the failure on the entry tunnel's route for the
whole system prefix. That attempt was not kept. Admission, the other half of "no box is special",
is 0059's.

## 1. The cause, reproduced on wasmnet

The scenario `places` (`scenarios/tests/places.rs`, on the sites harness: home routers that
translate, with the same LAN ranges), as first written (commit `2f744ef`), has three generations
of boxes, each shaped as a tab of the page was then: two places, two boxes at the first and one at
the second (six sites), the first box of the first place reachable. Generation A founds; B's
three boxes all have A's box 0 as their contact, as the page's joining tab had, and B's box 3 is
reachable itself.

Before this decision, at RNG seed 1: boxes 4 and 5 said `joined`, then heard no one; A and B were
never all `up`, and later C's third box the same with B's and C's reachable boxes. The journal:

```text
 6,480 n3 joined                                      (B's reachable box)
 8,525 n4 joined                                      (through n0's entry tunnel)
 8,799 n0 path peer=<n4> via=relay relay=<n3>         n0's route: <n4 system>/128 tunnel p-<n3>
       n3 path peer=<n4> via=relay relay=<n0>         n3's route: <n4 system>/128 tunnel p-<n0>
10,064 n0 tunnel name=entry change=roamed peer=203.0.113.4:6081   (n5 and n4, back and forth, for ever)
12,467 n0 tunnel name=p-<n5> change=failed
```

**The cause is a relay loop, not the entry's route.** 0025's relay is "the reachable member of
lowest node id whose pair tunnel is up", chosen by every box alone. With one reachable box that
is always right: everyone keeps a pair tunnel to it. With two, a newcomer that came in by n0's
entry tunnel and has no pair tunnel up yet has, at n0, no direct path, so n0 picks a relay: n3.
n3 has no tunnel to the newcomer either, and picks a relay: n0. The newcomer's packets go back and
forth between the two routers until their hop limit. Its link to n0 dies right after its join, it
never learns anyone's reach record, never adds a pair tunnel, keeps its contact tunnel, and it and
the next newcomer take n0's entry tunnel from each other every few hundred milliseconds. With a
single reachable box, n0's path to the newcomer is `none`, and the entry tunnel's route for the
system prefix carries n0's answers back to the newcomer: the entry's route was what worked, which
is why it looked guilty. T5's scenarios with one box per place (0059) cannot hit it: it needs a
newcomer at a third place, or one not placed yet, while two reachable boxes are members.

## 2. Decisions

### A reachable box never relays

A reachable box's path to a member is `direct` (its pair tunnel, while up) or `none`. With `none`,
its entry tunnel's route for the whole system prefix carries the member's packets: to the newcomer
that came in by that entry tunnel, which is the one member a reachable box has no pair tunnel to
for a while. Only a box that is not reachable relays, through the reachable member of lowest node
id whose pair tunnel is up, as in 0025. So a relay never relays again: from any box to any other a
packet's path ends at the destination, at a reachable box's entry route, or at the box it started
from, within two hops, and never returns to a box it left. One rule in `Tunnels::path`
(`components/bramble-node/src/tunnels.rs`).

What it costs: nothing a reachable box needed. Every member adds a pair tunnel to every reachable
box (its given endpoint is reached whatever the member's own home router does), and a reachable
box waits for every member to check in, so a reachable box's direct paths come up within a round
trip of a member learning its reach record. A reachable box whose pair tunnel to some member
cannot come up (its forward broken) has no path to it, where it used to have one through another
reachable box: accepted, and said as a known limit below.

Laws, in `tunnels/tests.rs`: `paths_never_loop`, a property test over up to six boxes, each
reachable or not, each having said where it is or not (a newcomer known only through an entry), and
any set of pair tunnels up, following each box's path from every box to every other; seed 1's case
by name (`two_reachable_boxes_do_not_hand_a_newcomer_back_and_forth`); and a relay that goes
silent giving way to the next reachable box at once, with no route left on it. The first two fail
on the rule before this decision.

### Entry and contact when every place may be both

- **Reachable** stays a fact a box is told, not one it finds: config `outer`, which its host sets
  when it forwards the tunnel port (or has a public address). The node cannot know whether a forward
  exists. So it is a setting, made by default where the host makes the forward: the page sets it on
  every tab's box 0 (each tab's home router forwards to it, as 0058 already did), the scenarios on
  the boxes `Sites::reachable` names. `brambled` makes none: its boxes are on one LAN
  (`Reach::Lan`, 0053 and 0057), with no tunnels between sites, as before.
- **A box may be both**: config `outer` and `contact` together (the node always took both;
  `bramble-box` says so with `Reach::Both`). It joins through its contact and, once a member, keeps
  its own entry tunnel beside its pair tunnels. At most one reachable box per place (its home
  router forwards one port to one router).
- **A contact is any reachable box that is up.** A newcomer needs one contact text: the node id,
  system address and link port, and outer address of a reachable box. Every member can write it for
  every reachable member from the map (its network record has the system address; its reach record
  the given endpoint). The node tries one contact at a time (0059); which one is the host's
  choice. On the page it is the keeper's box 0.
- **A place with no outside address at all** (no forward, no public address) is a place like 0058's
  joining tab was: its boxes reach the others by the pair tunnels they punch through their home
  router where it lets them, and through a reachable box where it does not. It can never be a
  contact, and its boxes join only through a reachable box elsewhere.

### Bytes and config

None change. No record, no message, no config key: the reach record already says which boxes are
reachable. `bramble-box` gains `Reach::Both` and the vector `joined-place-reachable.txt` (the page's
box 0 of a tab that joins); no existing vector changes. `docs/protocol.md` ("Paths") states the
rule.

### The page: every tab wired alike

Every tab's box 0 is reachable; in a tab that joins, it is given the keeper's contact as well and
joins with the first invite; the tab's other boxes join through their own box 0, as the founding
tab's do, with the invites the keeper gave. The keeper answers an ask for invites with its own box
0's contact whether its tab founded the mesh or joined it (`web/src/door.ts`, `run.ts`,
`world.ts`). Nothing else separates the founding tab from the others but that it claimed.

### A linked tab is one place

The owner asked on 2026-12-06 for every new tab that joins the mesh to be a place of its own, so
that the state is replicated to each place without more. As first built here a linked
tab was two places (home and cabin, each with its own site label, 0058), and the store keeps an
object's two copies at two places while it can (0026). So both copies of a note could sit inside
one tab: in the page's check the note's copies were on the founding tab's barn and attic, the
founding tab closed, and the second tab's board was served with no notes (about one object in six
with two tabs of two places; more with more tabs). Placement itself is right: it was the tab
that was two places.

So a tab that is linked (by `?tabs=`, an invitation or a login) is one place: its boxes all behind
one home router, one site label (`home-<4 hex>`, its own), one visitor; the page that is not
linked keeps its two places. The store's rule is unchanged and now keeps an object's two copies in
two tabs. On a linked tab the choice of place is hidden and the noticeboard's heading says that in
a linked mesh the places are the tabs; nothing else of the page's controls needed changing (the
cut of a place's Internet is drawn only between two places of one tab). The `places` scenario has
each generation one place too, and keeps the two-places shape as an ignored example of what it
costs (section 3).

Not chosen (the options put to the owner at the second checkpoint): spreading copies over a group
of site labels (a rule of the store's, and a label convention it would parse); a `copies` setting
of three for linked tabs (a third copy everywhere); only telling the person when to close (with a
tab of two places a copy never leaves it while it is up, so the line would never say yes).

### When a tab may close: the replication indicator

Two copies at two places is the rule, with three or more tabs open too: the owner, on 2026-12-06,
judged replication to two tabs enough, with a warning for the rest. No copy at every place.

The window is real: a copy reaches a new tab only some seconds after a note is put or the tab
joins, and up to about 44 s later when a tab that held copies has just closed (section 3; since
decision 0063, at once after a tab that says it is leaving and about 15 s after one that
vanished). The owner asked for that to be faster, and for the short term for a small mark on the
page that warns of replication starved. So a linked tab shows one
small mark beside its passkey line (`#replication`), with the detail in its title and in the line:

- `replicated`: every object this tab's boxes hold has a copy at another place that is up, an open
  tab: the rule, met from this tab's side;
- `replication starved: N objects only in this tab`, and why: no other tab is open; a tab that held
  copies closed in the last 45 s (its share moves only after the stand-in time); or the copies are
  on their way;
- nothing, when the tab holds nothing.

It reads only what the boxes already print and what the tabs already exchange: each box's
`stored`, `replicated` and `dropped` lines give the objects it holds (every object, a note or not,
whichever tab wrote it), and each linked tab tells the tabs it is linked to which objects its boxes
hold (a `held` line over the links every 2 s, at most 1,000 hashes). Nothing changes in the store,
its rule or the stand-in time; making the handover faster is the T4c pair's, and the indicator
stays true whatever they change. `test:passkey` closes a tab only when its indicator says
`replicated` (or nothing), asserts that a tab left alone with what it holds says `replication
starved` (no other tab open), and records how long the starvation lasted at each handover.

### Not chosen

- **Taking the entry's route for the whole system prefix away**, or narrowing it: it is how a
  reachable box answers a newcomer it does not know yet (0019), and it was never the fault.
- **A route back through the tunnel a packet came in by** (source routing at the box's router):
  wasmnet's router routes by destination; it would be new router work for a case one rule covers.
- **A relay chosen among relays known to reach the destination**: a box does not know another's
  tunnels; publishing them would be new bytes in the map for what the rule above makes needless.
- **Every box reachable by default**: a box cannot know that its home router forwards to it.
- **Several contacts in `contact`**, tried in turn: 0059's seam, one contact at a time; the page
  gives the one that is up.

## 3. What the scenario shows, step by step (the state replicated to each place, as the owner asked)

`places`, RNG seeds 1 and 2, each twice with identical journals, captures and disks. Each
generation is one place of three boxes (sites 0, 1, 2), its first box reachable. Internet cables
10 ms each way. The owner puts a key in the map on box 0, an object (`/keep/first`) through box
0's store interface (waiting for `safe`) and Pages' page (`/web/index.html`), and applies Pages
with two replicas. Each step reads the key on each box of the generation, the object and the
page's file from each box's store interface, and the page through each box's layer 7 router; all
answered at every step at both seeds. Before each switch-off the test asserts that the generation
that stays holds a copy of both objects (what the page's replication indicator says).

| Step (ms) | Seed 1 | Seed 2 |
|---|---|---|
| B's boxes joined (added at 6, 8, 10 s) | 6,480; 8,525; 10,443 | 6,447; 8,467; 10,450 |
| every box of A and B `up` from | 11,103 | 10,925 |
| B reads (30 s): the object's copies; the page's file; Pages | n1 (A), n4 (B); n2 (A), n3 (B); n1 (A), n5 (B) | the same |
| A switched off (35 s); B reads alone (50 s) | the object on n4, the page's file on n3; Pages on n5 | the same |
| copies restored (80 s) | the object n4, n5; the page's file n3, n5; both at B | the same |
| C's boxes joined (added at 85, 87, 89 s) | 85,459; 87,465; 89,534 | 85,539; 87,475; 89,506 |
| every box of B and C `up` from | 90,296 | 90,194 |
| C reads (110 s) | the object n4 (B), n7 (C); the page's file n3, n5 (both B); Pages n5, n8 | the same |
| B switched off (145 s); C reads alone (160 s) | the object on n7, the page's file on n8; Pages on n8 | the same |
| copies restored (195 s) | the object n7, n8; the page's file n6, n8 | the same |
| a box that is not reachable, its relay switched off: its paths moved after | 1,216 ms (n8) | 1,172 ms |

**How long the last place must stay** (`measure_how_long_the_last_place_must_stay`, C added at
`gap` after A was switched off, B staying): the object reached C 2.8 to 3.2 s after C's first box
was added, at every gap; the page's file only 34.6 s after (gap 20 s and 50 s) and 42.3 s after
(gap 2 s). A placement C computes for itself: it stands in for A's boxes only once it has seen them
`down` for the stand-in time (30 s) itself, and it has seen them `down` from its own join (or from
when it heard of their fall, 14 s after A was switched off). So a place that joins holds a copy of
everything about 35 s after it joined, and up to about 44 s after a place went away, as the T5
pair's simulator found; until then the place before it must stay. In the first run of this
scenario B was switched off 30 s after C joined, and took the page's last copies with it (C's
store interfaces answered `503` for it; Pages at C still served it from its replica's cache).

**What two places in one tab cost** (`two_places_per_generation_lose_what_both_copies_held`, the
same with each generation two places, as a tab was before this decision): the page's file was on
n3 and n5, both B's (its two places), and never reached C while B was up; with B switched off at
145 s, C's store interfaces answered `503` for it at 160 s at both seeds. That is the loss the page
met (section 4), and why a linked tab is one place now.

What this says about replicating the state to each place, for the owner to decide on:

- **The shared map is on every box.** The key was read on every box at every step, at once.
- **An object is on two boxes, at two places, not at every place**, and that is the rule (the owner,
  2026-12-06). With three places up an object is at two of them; with A gone and C joined, the
  object moved to C at once and the page's file only after C's stand-in time.
- **`safe` before the copies are at two places.** The store answered `safe` at 14,065 ms with both
  copies at A (boxes 0 and 1, one place), and a copy reached B at 14,125 ms, 60 ms later (box 0
  then let its own go). A place that lost all its boxes in that window would have lost the object
  though its writer was told `safe`. The window is the time to move the object to the second
  place: 60 ms for this 26-byte object over 10 ms links, longer for a large one (0026's big file
  took seconds). 0026 already says `safe` counts copies wherever they are; this is the case of the
  owner's scenario (tab 1 closing soon after tab 2 joined), which the page's replication
  indicator shows. Not changed here.
- **A gone place keeps its share** until the stand-in time has passed in the view of the box that
  would take it (above). Not changed here: making it faster is the T4c pair's. *(2026-12-06: done
  in decision 0063, with this scenario's numbers before and after.)*
- **Replicas** spread the same way: one per place where two places are up, both at the place that
  is left when one goes, a stand-in after the stand-in time.

### The member set at the end, and what dead members cost

Removal is not built: every box of A and B stays a member, seen `down` by C (n6's view at the
end: n3, n4, n5 `down`, n7, n8 `up`; A's boxes `down` since before C joined). What they cost, as
the scenario shows it:

- **Tunnels.** Every live box keeps a pair tunnel to every dead member at another place, added
  again after each failure with the wait doubling up to 60 s: a probe of 20 rounds of 100 ms (2 s
  of checks to one candidate) per dead member per minute at worst. Harmless at six dead boxes; it
  grows with every tab that ever closed.
- **Paths.** A box that is not reachable keeps a relay route for each dead member (through the
  reachable box of lowest id), and its node dials dead members' system addresses on its backoff:
  packets that go nowhere, answered at once by the router's `net-unreachable` where the route is
  `none` (seen at C's reachable box for A's addresses).
- **Placement.** Dead boxes stay in the ranking: the chosen boxes of an object can be dead ones,
  so a new copy waits for the stand-in time (30 s) after they are seen `down` before going to a
  live box. Reads were answered at every step all the same.
- **Gossip and the page's view**: the dead boxes are listed with their health; nothing slowed that
  the checks saw.

Removing members is R7's (`PLAN.md`).

## 4. The page

`test:passkey` in the sandbox guest (headless Chromium, Chrome's virtual authenticator, a loopback
relay), every tab a frame of one page. Part 2: tab 1 founds, tab 2 logs in and joins, a note is
written in tab 1 and shown to tab 2's visitor; part 3: a third tab links and closes again; part 4:
tab 1 closes once its indicator says `replicated`, tab 2 says `replication starved` (alone) and
still shows the note, a fourth tab logs in, is given invites and tab 2's box 0's contact by tab 2
(the keeper now, a tab that joined), its boxes join, it shows the note; tab 2 closes once it says
`replicated`, and tab 4, alone, still shows the note and says `replication starved`.

Five runs of the final checks (branch head `8078d98`, after `main` with T5's simulator half was
merged in), wall ms of the check, each run in a column:

| What | Run 1 | Run 2 | Run 3 | Run 4 | Run 5 |
|---|---|---|---|---|---|
| tab 2 linked after its login (its own clock) | 161 | 174 | 150 | 194 | 193 |
| every box of tabs 1 and 2 `up` after tab 2's login | 2,075 | 1,665 | 2,083 | 1,897 | 2,583 |
| the note shown to tab 2's visitor after it was added | 800 | 1,000 | 1,125 | 1,410 | 1,295 |
| tab 1's mark says `replicated` after the note was added | 2,244 | 2,631 | 2,155 | 2,437 | 1,754 |
| every box of three tabs `up` after tab 3's login (a note) | 2,786 | 2,222 | 2,460 | 3,124 | 4,087 |
| the door moved after tab 1 closed | 232 | 226 | 240 | 232 | 266 |
| **tab 4, after tab 1 closed: linked after its login** | 2,316 | 146 | 179 | 165 | 3,770 |
| **tab 4: every box of tabs 2 and 4 `up` after its login** | 4,483 | 1,683 | 2,124 | 1,685 | 6,366 |
| tab 4 shown the note after its login | 6,589 | 2,505 | 3,173 | 2,928 | 8,070 |
| tab 2's mark `replicated` again after tab 4's login | 14,265 | 10,246 | 3,181 | 4,159 | 16,353 |
| **tab 2 starved**: from tab 1 closing to `replicated` (tab 2 alone, then tab 4 joining) | 22,566 | 18,016 | 11,441 | 12,563 | 24,872 |
| the door moved after tab 2 closed | 32 | 20 | 23 | 20 | 34 |

Every run: tab 2, alone once tab 1 closed, said `replication starved: N objects only in this tab`
(no other tab open); tab 4, alone at the end, said the same; tab 4 was shown the note after tab 2
closed. The page's other checks (`test` 136, `test:tabs` 23, `test:signaller` 33) passed on the
same build. Starvation at the handover to tab 4 lasted 3 to 16 s after tab 4 logged in, shorter
than the scenario's 35 s: here tab 1 had been gone for longer than the stand-in time before most
of the copies had to move, as the scenario's `gap` of 50 s.

Two failures on the way, each fixed and kept as a law of the check: a tab that held copies of notes
written in another tab counted none (the page knew a note's hash only from its own `stored` line)
and said it held nothing, so the check closed it and took the note's last copy (in one of the
runs during development); and a tab closed while its link still looked open to the others counted,
27 ms later, as holding copies (in the third run of the check in the final checks, on `f8ace3c`): what a tab says it holds now counts
for 5 s only, and the check waits for the tabs left to see a closed tab's link closed.

Two things the page met on the way, besides the routing:

- **Two copies inside one tab.** Before a linked tab was one place, the note's two copies sat on the
  founding tab's two places in one run, and were lost with it (section 2, "A linked tab is one
  place").
- **Three tabs in one renderer.** The check's tabs are frames of one page, so their runs share one
  renderer process. With three tabs running, new WebAssembly instances failed there ("Out of
  memory: Cannot allocate Wasm memory for new instance", Chromium in the guest): the third tab's
  replicas and fronts never started and its visitor's name never resolved; turning V8's trap
  handler off did not help. A person's tabs are processes of their own. The check closes the third
  tab after its measures, so at most two tabs run at once; how many a real browser holds is untried.

## 5. A third linked tab's box that never got its contact tunnel (0061, section 7)

0061 saw, in three of eleven runs of three tabs, one or two boxes of the third tab ask for their
contact tunnel and their router never report it added, and that tab's run stop advancing. Not the
relay loop of section 1 (in 0061 only the founding box was reachable, so no loop could form; and a
loop does not stop a router adding a tunnel). Two things found since may be it, neither shown to
be: the limit above (a tunnel is added on a router, a WebAssembly instance the fabric makes, and
with three tabs in one renderer new instances failed), and the T5 pair's gossip stall (a joining
node that never gets a digest; merged into this branch for its last five runs). In this rung's 27
runs of the check (the third tab always closed again before a fourth opened), the third tab's
boxes were all `up` within 1.7 to 9.6 s of its login every time (a `[note]` of the check), the
last five with the gossip fix in. Not shown gone, since 0061 saw it in three of eleven and nothing
here aimed at it; left in the parking lot with what is above.

## 6. A harness fix found on the way

The scenarios' `power` took down the first cable named for the box's router's port 0, which for a
box made with a contact is the cable of the router it made before it was a member, removed when
the router was made again (0019). The router of now kept its uplink and kept answering its
tunnels' checks: boxes at other places kept their pair tunnels to an unplugged box up. The `places`
scenario found it (B switched off, C's tunnels to it never went down). Removed cables are passed
over now; every scenario that pulls plugs still passes.

## Known limits

- A reachable box whose pair tunnel to a member cannot come up has no path to it (it used to have
  one through another reachable box). Not seen: a member reaches a reachable box's given endpoint
  whatever its own home router does.
- A relay's own pair tunnel to the destination down: the relay sends by its entry route to whoever
  is on its entry tunnel (0025's finding, unchanged).
- The page: a tab that asked a keeper which closed before answering does not ask the next keeper
  (the door's `enter` asks once). Not seen in the checks.

## The owner's questions

Answered on 2026-12-06, through the orchestrator: the rule as proposed at the first checkpoint (a
reachable box never relays); a linked tab is one place, rather than a change to the store's rule, a
third copy or only a warning; two copies at two places is the rule, with three or more tabs too;
and for the handover's window, a small mark on the page for now, making it faster being the T4c
pair's (done: decision 0063).
