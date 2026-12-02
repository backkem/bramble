# 0032. The page gets the noticeboard and the way in

Status: accepted for rung O8b ("The opening-up ladder", `PLAN.md`). Builds on 0029 (the page's
controls and packets), 0027 (the page reads a real run), 0028 (the noticeboard) and 0030 (the
front built, after 0023). Decides no protocol and changes no component.

## Context

After O8 the page ran two places with Pages: a visitor at each place asked one box by its
address, and the page said so when that box was gone. The target (`docs/target/`) has a shared
noticeboard at `http://noticeboard.local/`: write a note and add it, pull the plug on a box that
serves it, see that it is still there; cut the places apart, add a note on each side, join them
again. Both halves are built in simulation: the noticeboard (0028) and the front, a visitor's way
in by name that moves to a live box (0030). 0030 leaned on things a tab had not run: mDNS on the
LAN, a MAC that two devices take over in turn, `ip-name-lookup` in the client, and a box's fabric
making a device on its place's LAN.

## Decision

### The front works in a tab

It does, unchanged. The page stages `bramble-front` and `bramble-app-noticeboard` (`xtask web`,
six components; Pages is no longer staged), gives every box the front scenarios' config, and the
owner types `front-set <site> 10.0.0.250/24` on box 0 beside `app-apply`. In the first run in a
tab the holder's front probed, announced and answered the visitor's one-shot query; the visitor,
configured with nothing but an IPv4 address, resolved `noticeboard.local`, connected to
`10.0.0.250:80`, and the front relayed it to its box's layer 7 router (Measures).

### The world

`web/src/world.ts` follows `scenarios/src/sites.rs` with `fronts` on and the front scenarios'
Deployment:

| What | The page |
|---|---|
| the app | `board:1` on two replicas, the bucket `board`, the annotation `bramble/lan-name: noticeboard` |
| every box | the noticeboard's image, `app.bramble-node.front=<its LAN address>:80`, `app.bramble-fabric.front=f<i>`, `front-uplink=<its LAN switch>`; the catalog names `router`, `bramble-app-noticeboard`, `bramble-front` |
| the LAN switches | 16 ports, as the harness has them with fronts; a front takes the first free one |
| a visitor at each place | `v0` at home, `v1` at the cabin: `bramble-client` with a MAC and `10.0.0.150+k/24`, nothing else, on port `8+k` |
| the owner | no client of its own any more (Pages' files are gone): it types `claim`, `invite`, `join`, `app-apply` and `front-set` on the boxes |

Pages is not on the page any more. The target has one app; two would double the replicas and
what the tab runs, and the pane is the noticeboard's.

### The visitor comes in by name

The visitor where the person stands sends, one request at a time:

- a look at the board, `get <id> noticeboard.local:80 /notes body=65536 cache=60000 again=1
  timeout=10000`, every 2 s of the boxes' time (every 500 ms until the first answer);
- a note the person added, before its next look: `put <id> noticeboard.local:80 /notes/<note>
  body=<text> type=text/plain cache=60000 again=1 timeout=10000`. The note's id is the page's
  (32 lower-case hex digits from `crypto.randomUUID`), carried in the action, so a replay sends
  the same bytes. A note whose request ends without an answer from the app, or with a 5xx, is
  sent again under the same id, up to three times in all; the app answers a resend with what it
  stored (0028).

`cache=60000` keeps the resolved address a minute, as a browser does; `again=1` sends a request
once more on a fresh connection when the first could not be made or ended before any answer. The
visitor at the other place is idle. The page never picks a box: which box answers is the front's
and the layer 7 router's.

*Why every 2 s and one place.* Every look reads every note (0028), and a replica ran away under
two visitors looking every 250 ms with a place's boxes off (0030, finding 3).

### Pulling a plug, a cable

A plug pulled is the harness's `power`: the box's router's cable and its own cable down, then
the replicas it said are ready, its front (when its own lines say it holds it) and the box
stopped. wasmnet does not stop a device's children with it (0023, gap 42). O8 stopped only the
box, which was enough while its replicas sat behind its router; a front is on the place's LAN.

A network cable is every link from the box to its place's switch: its own, its router's and its
front's. A box whose cable is out still runs, hears no other box at its place and, if it may,
takes the place's front for itself: its fabric makes a front with a new, live cable. The run
takes such a cable down at the end of the step in which it appeared (50 ms of the boxes' time at
most). While it is up, the isolated front and the real one share a MAC on the switch (finding 2).

### How the page reads it

- **The board** is the JSON in the visitor's `body=` field, parsed and kept per place; nothing
  else is listed. Each note: its text, the place of its `site` label, its age from `at` (the
  boxes' wall clock is 2026-01-01T00:00Z at the run's start, so `at` less that is the run's own
  time), "saved here, not yet copied to a second box" exactly when the app said `copied: false`,
  and "added while the places were apart" when its time falls between a cut and its join as the
  run carried them out (the end of the step the run applied the person's `uplink` action at, when
  its `link-state` takes effect; not the click). The five newest are listed; the footer counts the
  rest and any the app counted `unavailable`.
- **When an action happened, and what counts after it**: the run tells the page an action after
  the lines of the step at whose end it carried it out, and the page dates the action at that
  step's deadline plus 1 ms. A visitor's request counts for anything that follows an action (the
  counts since it, an incident's answered requests, "served by its own place", "retried", the
  steps, what a board says about a cut and catching up, "cannot be reached") only if it was begun
  after the action, or after every box at its place was off: a response to a request begun before
  says nothing about it (finding 6).
- **The person's note**: "Sending…" until the visitor's answer; then the app's `ack`: `safe`
  ("Added, and copied to a second box") or `stored`.
- **The way in**: per place, the box the boxes there last named in `front-holder` (a box with its
  cable out is not listened to); its card shows a "way in" chip. The story says "The way in
  moved to Barn." from the `front-take` of a box at a place whose way in had another holder, with
  the time since the plug was pulled; "noticeboard.local answers at home, through Shed." from the
  first `front-named`.
- **The browser's wait**: a request begun before its place's way in moved and answered after it
  is told as such ("The visitor's browser waited 6.9 s, and got its answer through Barn"), from
  its `elapsed-us` and the `front-take`.
- **Unreachable**: a request that failed while every box at its place is off: "The noticeboard
  cannot be reached from the cabin: every box here is off. Home is not affected." when another
  place's way in is held by a box that is on.
- **Notes per box**: a card's notes chip counts the note objects the box holds: a hash a `stored`
  line named under `board/notes/<id>`, added by that box's `stored` and `replicated` lines and
  removed by its `dropped`. The empty marks (`board/copied/<id>`) are not counted.
- **What each side has, and catching up**: during a cut, a board that lacks a note added while
  apart that the other place's last board showed is told ("The cabin's board has 1 note, not the
  one added at home."); after the join, the first board at a place that lists every note seen on
  either side since the cut, among them one added at the other place while apart, is "The notes
  caught up.", and the pane's footer says so for a minute.
- **Steps**: 1 is done when a board shows a note the person added; 2 when a box that serves the
  visitor's place loses power (it holds the place's way in or runs the noticeboard); 3 after
  three answers since.

### The packet tail

A front's cable is drawn as part of its box's. `10.0.0.250` is named "the way in" and a
visitor's address "visitor"; a replica's app address is "<box>'s noticeboard". A request's
journey now begins at the visitor's connection to the way in; the front's relay (from
`10.0.0.250` to a box's `:80`, its SYN naming the box) gives the journey its entry, and from that
box's system address on it is O8's. A SYN sent again on the same connection and cable before any
SYN-ACK marks the one before unanswered: that is what a visitor's connection to the way in looks
like while no box holds it.

## Measures

One machine: a Linux environment with 24 threads, Chromium headless, the page served from
localhost, seed 1, the default pace (4×), the page's test from a clean copy (49 checks then, 50 since finding 6; all
passed, 96 s of wall time including `npm ci` and the build). Times are the boxes' clock unless said. Note ids are the
page's random choice, so two live runs differ where a note's id decides placement; a replay of a
run's seed and actions is the same run.

| What | The boxes' clock |
|---|---|
| download and compile everything, to the run's start | 97 ms of wall time; 6 components, 15.0 MB |
| every box a member | 650 ms (wall 620 ms) |
| each place's front takes its address; its name held (probes done) | home 1.70 s, the cabin 1.73 s; 2.68 s and 2.70 s |
| the visitor's first lookup of `noticeboard.local` and first board | asked at 2.20 s, before the name was held; answered on its second try, 3.21 s; the board 3.32 s (wall 1.2 s) |
| a note added at home | `201`, `ack=safe`, 104 to 224 ms; on home's board, copied, at the next look; at the cabin's at its first look after the move |
| the holder of home's way in (Shed, no replica) loses power; Barn takes the way in | +4.15 s to +5.0 s in eleven runs (0030: 4.1 to 4.3 s) |
| the request in flight across it | begun +1.0 s, its SYN unanswered, then answered through Barn at +8.1 s after 7,124 ms, at the same cached address, one try; the next look begun +8.2 s answered in 32 ms |
| requests begun 8 s or more after the pull | 15 to 19 of 15 to 19 answered, every run |
| Shed back: the way in moves back to it | 1.03 s after it started (one run read); no request lost to the move back in six runs (0030 saw one or two) |
| the cabin cut off: a note added at home | `201`, `ack=stored` in three runs of four, `safe` in one (finding 3); on home's board at once |
| a note added at the cabin, alone | `201`, `ack=stored` after the app's 3 s wait; shown "not yet copied" |
| the join: the cabin's note copied (its `safe`), the boards caught up | +1.1 to +5.9 s in six runs; the cabin's board lists all three, copied, about 6 s after the join |
| Barn's cable out (not holding the way in) | Barn takes home's way in for itself 4.4 s after (its front cut off at the end of that step); home's way in stays on Shed; no request at home lost |
| every box at the cabin off; the visitor moves there | its requests time out (`timeout`, the address cached); the pane says the noticeboard cannot be reached there; home's next look answered in 36 ms |
| a replay of the seed and the 21 actions | the same journal (3,932 entries); replayed to 305 s, the clock still moves (40 s of wall time, no slow step) |

**Memory at rest at 1×** (`SPEED=1 REST_S=600`, a clean copy, every check passed): ten minutes
kept pace (606 s of the boxes' time in 600 s), the last 30 requests answered; the page's heap
after a collection 4.44 MiB at the start, 4.74 MiB after the first minute and 5.76 MiB at the
end, its growth the memory reports it keeps until they reach their bound of 600 (at +480 s; 0.05 MiB in
the last minute); its DOM 1,954 to 1,820 nodes; every kept history at or under its bound
(story 91, requests 60, tail 60, journeys 22, lines 3,000, notes sent 3, cuts 1). The simulator
from 110.1 MiB (139 s) to 1,203.8 MiB (744 s), about 1.8 MiB per virtual second with four boxes
at two places (0029: 1.6 with Pages), so its 2 GiB pause would come about twenty minutes into a
rest at 1× (an extrapolation). Chromium's renderer from 0.76 to 2.06 GB.

**At the default pace** (4×), two rests. In a rest of 180 s the run kept pace (664 s of the
boxes' time, 3.7 per wall second) and the simulator grew from 144.0 to 1,260.4 MiB, 1.7 MiB per
virtual second, about 6.7 MiB per wall second: the 2 GiB pause would come about five minutes into
the rest (an extrapolation; 0029 saw the same with Pages). The busiest devices in each minute were
the two LAN switches and the two home routers (25,000 to 39,000 polls a minute each); no replica
or front was among the four busiest. In a rest of 420 s on the same build the run fell behind
(745 s of the boxes' time; 61 to 187 s per wall minute), so its one check (half the asked pace)
failed and the pause did not come (1,460.9 MiB at the end); every request in the last 30 was
answered and the page's own memory stayed flat (heap 4.60 to 6.12 MiB). In that same run the two
replays took 74 s and 62 s against 13 s and 40 s in the others. Inferred: the machine was busy
with other work, not the page; the page's run is one Worker and cannot go faster than its share
of a core. The default pace stays as the owner set it; 0029's finding 6 stands unchanged.

## Findings

1. **A note's place is the place of the box that took it**, not the visitor's: the layer 7 router
   hands a home visitor's `PUT` to either replica, and the cabin's replica writes `"site":"cabin"`.
   In two runs of four, the first note added at home was taken by Attic and is shown "Cabin". The
   page shows what the app served. If the target's "the place each was written at" should be the
   visitor's, the app would need it from the request (the front's relay hides the visitor's
   address, 0030 finding 5) or the layer 7 router would have to prefer a replica at the visitor's
   place. For the owner. **Settled 2026-12-01 (decision 0034):** the router prefers a replica at
   its own site, so a note added at home says "Home" while home has a replica up.
2. **A pulled cable and a front made behind it.** A box whose cable is out hears no other box at
   its place and, by its own view, takes the place's front: Barn printed `front-take` 4.4 s after
   its cable was pulled. Its fabric makes a front with a live cable; the page takes that cable
   down at the end of the step (50 ms at most), and while it is up two devices hold one MAC on the
   switch. Behind the downed cable Barn's front probed and held `noticeboard.local` (0.97 s after
   it was made: no other device answered its probes). When the cable was back, Barn heard Shed
   and let go in the same instant (`front-holder`, `front-release`; its front stopped and
   removed), so two fronts with one MAC shared the LAN for no measurable time. No request at home
   was lost in four runs. The page treats a cable as every link from the box's devices, which a
   real box with one network port has for free; wasmnet cannot say so
   (`docs/wasmnet-needs.md`, 2026-12-01). 0023's cable-pull case is played here, briefly; with a
   box at the place that does not hear the holder at once after the cable is back, it could last
   longer. **Since decision 0035** the two holders settle on the older claim (the box that held the
   front before the pull keeps it), played on the harness as `front-cable`.
3. **During a cut, a note added at the place with two boxes is usually only `stored`.** Home has
   Shed and Barn, but in three runs of four the note's second copy was placed at the cabin (the
   spread over sites, 0026), out of reach, so the store did not say `safe` within the app's wait
   and the note was "not yet copied" until the join. 0026 says `safe` is a count of copies
   wherever they are; here the count could have been met at home and was not, because placement
   chose the cabin's box. It is the store's, not the page's; a look at whether placement should
   fall back to a reachable box at the same site while a site is cut off is parked.
4. **A box the person adds needs free switch ports.** A front takes the first free port of its
   LAN switch, which at the cabin was the port the harness gives a second box. The page now gives
   an added box the first two ports free when it is made. The harness adds its boxes before the
   fronts exist, so it never met this.
5. **A replica did not run away** with one visitor looking every 2 s at up to three notes (0030,
   finding 3), and nothing else of 0029 finding 7 (two replicas replaced at a cut) was seen.
6. **When an action happened, and what may be said after it.** The run carries an action out at
   the end of the step after it receives it, and the page reads the run's steps behind the run:
   the cut was carried out 0.6 to 2.3 s of the boxes' time after the page's clock at the click, in
   six runs (83,850 ms and 84,450 ms in one). Two faults followed, both found in merge runs:
   - *The test counted from the click.* Its check that home is served by home counted a request
     answered by the cabin's replica. That run did not print when its requests began; in twenty
     runs since, fifteen had a request begun between the click and the cut, two of them answered
     by Attic (observed), and none begun after the cut was answered by the cabin; in twenty-five
     more, ten had one, five answered by Attic, and again none after the cut.
   - *The page judged a step's lines under the action done at its end.* The run told the page the
     action before the step's lines, all of which happened before it, so in a merge run the story
     said "A visitor at home is served by home ... while the places are apart" for a response at
     92,443 ms, 7 ms before the cut took effect at 92,450 ms, for a request begun before it.
     Observed in that run's story. That line is told once, and the test waited for it after the
     cut, so the wait never ended.

   Now the run tells the page an action after the step's lines; the page dates it when the run
   carried it out and counts only requests begun after it (above). The test asserts on the
   requests themselves (five answered at home, begun after the step the cut was applied at, every
   one by a box at home) and, as a check of its own, that the story told it after the cut.

   Twenty runs in a row then found a third (observed, one run of twenty): which request the plug
   pull catches depends on where it falls between looks. In that run the request in flight had all
   its bytes at the old front and timed out after 10 s (0030, finding 1), so no request had a SYN
   sent again and the wait for a retried request never ended. A journey whose request got no
   answer now marks the visitor's request as unanswered ("no answer" on its chip), and the test
   follows whichever kind the pull caught. The test also waits two animation frames before it
   reads the drawn page, and for the pane to list what it checks, rather than reading the page
   the instant the view says so.
7. **The tab's network faulted when an added box was plugged back in**: observed once in 61 runs
   of the full test at the commits since finding 6. The run's error: "the network failed at
   168001000000 ns: device
   `n3` crashed at t=168001000000ns: disk: wasmnet:keyvalue-ext/ordered@0.1.0#write: no bucket
   0". Porch (`n3`, made by the page during the run) had been switched off at 151.45 s with Attic;
   Attic was started again at 167.95 s and booted, Porch at 168.00 s and faulted in that instant,
   and the simulator ends a run whose device faults. The test now ends at once on a run error and
   prints the seed and actions, so the next one can be replayed. **Found 2026-12-02** (below,
   "The restart fault found"): the stopped instance of the box took the owner's `map` line typed
   in the instant the box started again; wasmnet's page binding, not a collection's timing and
   not the node.

## Following decisions 0034 and 0035 (2026-12-01)

The node changed under the page: the way in stays with the box that took it over when the old
holder comes back, and a place's first way in waits about 2 s for claims (0035); a visitor is
answered by a replica at their own place while one runs there (0034); versions in `changed` and
`reply` lines are 17 digits (0033); the node's WIT package is `bramble:node@0.1.0`, and the staged
`imports.json` names no `bramble:` package (checked: none), so the page's loading is unchanged.
Against it the page's test failed one run in two: the boot story lacked home's way in when the
check looked.

**Why.** The story told "noticeboard.local answers at home" from the node's `front-named` line. A
front answers a one-shot query for its name as soon as it is made, before its probes end; with the
claim wait, the visitor's second query fell in that window. Observed in one boot (seed 1): home's
front was made at 2,373 ms, answered the visitor at 3,202 ms (`front-answered`), the visitor's
first board came at 3,239 ms, and the front and its node said `front-named` at 3,347 ms. So "The
noticeboard is up" came before the line about home's way in, and the check could look between.

**What the page changed.**

- The line about a place's way in is told from the front device's own events, `front-answered`
  or `front-named`, whichever the run reports first (the node's `front-named` still counts).
- After a plug-back, the returning box's `front-holder` names the box that took over: the story
  says "Barn keeps the way in." once for that return, and tells no move (none is printed). The
  takeover's line ("The way in moved to Barn.") is unchanged. A box in reserve is not shown, so
  its hand-back is not either.
- `front-claim` and `front-unclaim` are not told: they are how the boxes agree, not something the
  visitor meets. `incarnation-raised` is not told either, but the view keeps the last 16 and the
  test prints them, in a failure and at the end (what decision 0029's finding 7 needs).
- The "way in" chips and the steps read as before: the chip follows `front-holder`, so after a
  plug-back it stays on the box that took over.

**What the test checks now, and why.**

| Check | Before | Now |
|---|---|---|
| the boot story | looked once the shelf showed a holder at each place | waits for the boot lines (told with no time to be after, so the wait cannot miss them), then checks both places' ways in are told and that "up" comes no earlier than home's |
| a note's place | not checked | a note added at home was taken at home (0034) |
| where requests are answered | not checked | every request begun once each place ran the noticeboard was answered at the visitor's own place (0034) |
| after the plug-back | "one view", and at most one request lost to the move back | the way in stays with the box that took over, the story says so once and tells no move, and every request begun after the box came back is answered (0035) |
| after the cable pull | the way in stays where it was; requests not answered only printed | also with the cable back the way in is where it was, and any request not answered is a `503` within a second of the cable's return (0035, finding 1) |
| on failure | the last lines | also the incarnations raised |

The retried request in the tail still crosses only the visitor's place now (0034); its check never
asked for the internet.

**Measures** (twenty runs of the full test at the default pace, two fresh copies; one rest at 1×):

| What | Before (this decision's first measures) | Now |
|---|---|---|
| the board first served | 3.32 s | 3.24 s, every run (home's front made at 2.37 s, after the claim wait; it answered the visitor at 3.20 s) |
| the way in moved after its box lost power | 4.15 to 5.0 s | 4.00 to 4.70 s |
| the request in flight across it | waited 7.1 s, answered at the same address | waited 7.04 to 7.08 s, the same |
| after the plug-back | the way in moved back about 1 s after the box started; at most one request lost, none seen in six runs | no move in nineteen of nineteen runs that got there; no request lost |
| after a cable pulled and put back | no request lost | no request lost, no `503` seen (0035's finding 1 not met in twenty runs) |
| incarnations raised | (not printed) | none in nineteen runs |
| the full test | 50 checks | 54 checks: nineteen runs passed all; one (H03) ended on finding 8 |
| ten minutes at rest at 1× | kept pace; heap 4.44 to 5.76 MiB; simulator 110.1 to 1,203.8 MiB | kept pace (601 s in 600 s), the last 30 answered; heap 4.09 to 5.38 MiB, DOM 1,807 to 1,908 nodes; simulator 108.9 to 1,078.5 MiB (141 to 742 s), about 1.6 MiB per virtual second |

**Finding 8: the restart fault, reproduced.** On this tree a run of the test faulted again, the
cabin's Attic plugged back in at step 3,000 (`device n2 crashed at t=150001000000ns: disk:
wasmnet:keyvalue-ext/ordered@0.1.0#write: no bucket 0`). A replay of its seed and actions faults
the same way every time, and so does a replay of two actions alone. Observed, seed 1, the page's
world, `bramble.replay('1', script, until)`:

| Script (steps of 50 ms; an action at step `n` is carried out at `n` × 50 ms + 1 ms) | Outcome |
|---|---|
| Barn off at step 200, on at step 520 (26.001 s) | `n1` faults at 26.001 s |
| Attic off at 200, on at 240 (12.001 s) or 520 (26.001 s); off at 1,000, on at 1,320 (66.001 s) | `n2` faults at that instant |
| Attic off at 2,684 (also 2,683, 2,700, 2,900), on at 2,800, 2,960, 3,000, 3,200 or 3,600 (140, 148, 150, 160, 180 s, each + 1 ms) | faults at that instant |
| Attic off at 2,684, on at 2,900, 2,940, 2,980, 2,999, 3,001, 3,020 or 3,100 (145, 147, 149, 149.95, 150.05, 151, 155 s) | no fault |
| Attic off at 200, 1,000 or 1,500, on 316 steps later (25.8, 65.8, 90.8 s) | no fault |
| Shed off at 200, on at 520 (26.001 s) or 1,040 (52.001 s); off at 2,684, on at 3,000 | no fault |

So Barn, Attic or the added Porch, started 1 ms after a whole even second of the boxes' clock, at
any time in the run, faults on its disk in its first instant; Shed never did. The two runs of the
test that faulted started a box at 158.001 s and 168.001 s, and the coordinator's at 150.001 s.
Shed differs from the others in two ways the page knows of: it is made before the run's first
step (the others between steps, once Shed's node id is known), and it runs no replica. With the
page's unplug changed (in a scratch copy only) to leave the box's replicas running, Barn still
faulted at 26.001 s and Attic did not at 12.001 s, so the replicas are not the whole of it.
**Found 2026-12-02** (below, "The restart fault found"). The smallest reproduction is the first row: seed 1, the page
at this commit, `bramble.replay('1', [{ step: 200, action: { kind: 'unplug', box: 1 } }, { step:
520, action: { kind: 'plug', box: 1 } }], 530)`, two seconds of wall time. In the test a plug
lands on such an instant about once in forty (each plug of Attic and of Porch).

**Finding 9: a front answers its name before its probes end** (observed above: answered at 3,202
ms, named at 3,347 ms). It shortens a visitor's wait; inferred, it would also answer for a name
another device on the LAN holds, until its probes find that out. Whether that is meant is the
front's to say (0030).

## The restart fault found (2026-12-02)

Findings 7 and 8 settled. **The cause:** in wasmnet's page binding (`web/src/network.ts` at
`29a0b49`, staged into `web/src/network.ts` here), a guest's stdin read that finds nothing queued
waits on a promise whose resolver is kept in a map by the device's index (`stdinWaiters`), and
`js_release`, when the device is stopped, forgets the instance but not that resolver. The node
always has a stdin read waiting, so a stopped box leaves one behind. When the box is started
again and a line is typed to it before its new instance's first stdin read has replaced that
resolver, `js_stdin_ready` wakes the stopped instance: it takes the line, handles it, and its
calls reach the device's current disk server by index, with its own bucket handles. In the page
the owner types `map` to every member that is on every 2 s, at whole even seconds plus 1 ms, the
same instant as a plug carried out at such a step; that is why only those instants fault.

**The evidence** (observed; seed 1, a scratch copy of the page with the staged binding traced: each
instance numbered as a life, every stdin wake and every disk call with the life whose imports made
it):

| Replay | What the trace shows at 26.001 s |
|---|---|
| Barn off at step 200, on at 520 | Barn's waiter from its first life is woken (`stdin wake dev 13 waiter of life 14, current life 26`); the line is `map`; the first disk call after it is a `write handle 0` from the first life's imports (made at 0.15 s), before the new life's `open state`; the device faults (`no bucket 0`) |
| the same, with the owner's `map` to Barn held in the plug's step (scratch only) | no stale wake; the new life opens `state` and `objects`, boots, and runs on to step 560 |
| Shed off at 200, on at 520 | Shed's waiter from its first life is woken and takes `map` too, but that life made no disk call afterwards, so nothing faults |

So "never Shed" was not about Shed: its stopped life also takes the line, and in the runs seen
its handling of `map` happened to write nothing. Not checked: what Barn's stopped life wrote.
Inferred from wasmnet's `server.rs`: had the new life opened its disks first (handles 0 and 1 are
`state` and `objects` in every life), the stopped life's write would have landed in the new
life's disk with no fault at all; and its stdout reaches the device's current capture by index,
so anything it prints reads as the new life's.

**Natively it does not happen** (observed): the sites harness, three boxes and Pages, `map`
typed to every box every 2 s at whole even seconds plus 1 ms, and a box's start followed in the
same instant by a `map` typed to it (a scratch hook in `power`): Barn started again at 26.001 s
(replicas stopped, and left running), Attic at 12.001 s and 26.001 s, and Shed at 26.001 s each
ran to the end, booted at the instant it started, and answered that `map` in that instant. On
wasmtime a stopped instance's store is dropped, so nothing of it can run. The node is not at
fault: a line typed in the instant a box starts is handled.

**The workaround (in `web/src/run.ts`)**: the page types nothing to a box started again until it
says `booted`; what was typed meanwhile is typed at the end of that step. By then the new life's
stdin read has replaced the stopped one's, so the stopped instance is never woken. It hides no
fault a real box could have: a real box that is switched off is not running, and the native run
above shows the node takes a line in its first instant. It is marked to be removed once wasmnet
drops a released instance's stdin read (`docs/wasmnet-needs.md`). What it costs: the owner's
lines to a returning box wait for its boot, at most one `map` in the runs seen; the page's
`map` replies of that box start one look later.

**The check.** The page's test now ends with a replay that starts a box again at each instant one
faulted at, eleven in one run of 181 s: Attic at 12, 66, 140, 148, 150, 158, 160, 168 and 180 s,
Barn at 26 s, and the added Porch at 104 s (each + 1 ms), and checks the run reaches its last
step and each box says `booted` within 5 s of each start. `bramble.replay` now also answers when
each box said `booted`. Observed, seed 1: before the workaround, each of the eleven starts
replayed alone faulted at its instant (`no bucket 0`, `n2`, `n1` or `n3`), and the replay of all
eleven faulted at the first, 12.001 s; after it, all twelve replays ran to their last step (the
eleven in one: 3,620 steps, 19.4 s of wall time), and so did Barn at 26.001 s and Shed at 26.001 s.
With the trace on the workaround's build, the replay of all eleven left a stopped instance's
stdin read pending at each of its eleven stops, and none of the 398 stdin wakes reached a
stopped instance: each new life's own read had replaced it before the first line was typed.
The full test, now 55 checks, passed twenty runs in a row at the default pace; in each, the
replay of the eleven starts reached step 3,620 with every box booted at the instant it was
started (19.3 to 20.1 s of wall time).

Open: that replay gave 5,705 journal entries on the page's build and 5,364 on the traced scratch
build (both ran to the end without a fault); whether the trace's console output changes the run,
or the replay of that script is not deterministic, was not settled in this spike. The test's own
replay check (the live run's actions, replayed to the same digest) passed in every run.

## What was not chosen

- **Pages beside the noticeboard.** Two apps, four replicas, and a second pane; the target has one.
- **Both visitors looking at the board.** The board at the other place would be known all the
  time, but every look reads every note, and two visitors looking was where a replica ran away
  (0030, finding 3). The page asks where the person stands; moving asks at once.
- **Showing a note the person sent before the board lists it.** The pane lists only what the app
  served; the person's note has its own line under the form until the board shows it.
- **"Apart" from the boxes' `path ... via=none` lines.** They say when a box noticed, a second
  or more after the cut; the cut itself is the run's operator event at the person's action.
- **The page choosing a box for the visitor** when the way in is gone: the front does that, or
  nothing does, and the page says so.
- **Patching the staged binding** so that `js_release` forgets the device's stdin read (the
  fix itself, three lines): it would edit wasmnet's file as `xtask web` stages it, which the
  pinned revision no longer describes. The page's driver waiting for `booted` is ours, and says
  what it works around.
- **Holding only the `map` typed in the step a box starts.** It ended the fault in the trace, but
  only because the new life happened to read stdin before the next `map`; waiting for `booted`
  does not lean on that timing.
