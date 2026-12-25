# 0063. A place is followed at once: a surplus copy at `down`, and a signed word of leaving

Status: accepted and built for rung T4c (the tabs ladder in `PLAN.md`), 2026-12-06: in the
simulator, the store and gossip (branch `t5c-faster-handover`), then in the node and `brambled`
and on wasmnet (section 7, "As built" and "On wasmnet"). The page's part, `leave` on `pagehide`
and the replication mark's words, is decision 0064's. Builds on 0006 (gossip's health), 0012 and 0026
(the store's placement, sites), 0029 (the stand-in interval), 0031 (confirmations), 0059
("Generations"). New words, in the glossary: **missing**, **covering** (boxes), **surplus copy**,
**leaving** (and a node that is **quiet**).

## Context

On decision 0059's generations, the owner asked on 2026-12-06 for a place's copies to follow
faster than the 44 s measured there, and, for the short term, for a small mark on the page
warning that replication is starved. The mark is the page's. This record is the first: after a place is
gone, how soon is everything it held at the store's rule again among the places left (a new
place included), without paying for it on every brief outage?

**The rule stays the rule.** Settled by the owner the same day: replication to two tabs is
enough, and the warning covers the rest. Objects are on `copies` boxes (two), spread over sites as far as
two copies go (0026). A copy at every place is not wanted. What changes here is only how soon the
rule is met again.

**Where the time went** (read in `bramble-store`, which 0059's account had slightly wrong). A
box's holders were its chosen boxes (the ranking split by site, the first `copies`) and its
active ones (the same walk, skipping members `down` for the stand-in interval, 30 s). In 0059's
generations, place one is gone 8 s before place three's contact; place three never heard place
one, and a member a store learns of without hearing it is `down` in that store from that moment.
So place three counted place one `down` from its contact, and the **stand-in** held it back: an
object whose ranking put site "one" before site "three" stayed chosen on the gone site and on
site "two" for 30 s after the contact, and place two leaving before then took the last live copy.
The 14 s to be seen `down` (0059's "14 s plus 30 s") is how long place *two* took to see place
one gone; it did not hold place three back. 0059 now carries this as a dated correction.

## 1. A surplus copy at `down`: the covering boxes

A store now has a third set of holders. A member is **missing** in a store's view when gossip
has reported it `down`, or when the store has not heard of it for `unheard` (a new field of
`Config`, 15 s, gossip's `down` interval) since it learned of it. The **covering** boxes of an
object are the first `copies` boxes of the walk (the same ranking, by site) that are not missing.
The holders are now the chosen, the active and the covering boxes. So when a chosen box is
`down`, the next box (of the next site first) becomes a holder at once and fetches a copy: a
**surplus copy**. If the box comes back, the covering box is no holder any more and lets its copy
go by the existing rule (once `copies` holders have confirmed theirs over links that are up,
0031). If the box stays `down` for the stand-in, it is long down, the active boxes are the
covering ones, and the surplus copy is the active copy; nothing more moves.

Two refinements, each from a finding of the build (section 6):

- **Only while in touch.** A store covers only while some other member is not `down` in its
  view. A box that sees every other member `down` (it slept, it is cut off alone, it has just
  booted) covers for nobody: its own view is what is stale.
- **An instant at a time.** Health reports of one instant are taken together, at the next
  instant (a store's `next_deadline` names it). Gossip reports a box that wakes as every member
  `down` in one call and every member `up` in a later one; taken one report at a time, the view
  in between had the box covering for everybody.

And one in gossip: the first time a node hears of a member it now reports its health even when
that is `down` still (a beat that arrives already old), so that a store can tell a member heard
of and `down` (missing at once) from one never heard of (missing after `unheard`).

*Changed (2026-12-06, decision 0065).* What others say of a beat's age no longer makes a member
`down`: a first-heard member whose last beat is already old is `suspect`, and `down` the `down`
interval after the node learned of it, so a place that vanished without its word of leaving is
followed by a newcomer about 15 s after it learned of it, not at once (0065's measures: the
generations' vanish handover from 17 s rooted, 18 s claimed, where this record had 7 s and 8 s).
A place that says it is leaving is followed at once, as here.

Nothing new goes on the wire for this: the covering boxes fetch with the store's existing
messages.

**Law (`bramble-store`, property tests).** A box that is only `suspect` moves nothing, however
long. A box reported `down` is covered once the instant has passed: every current object has
`copies` copies on the running boxes again, each made by at most one new copy, none of an object
the box was not chosen for, and no object has fewer copies at any step on the way than when the
box went. When the box comes back with its disk, the surplus copies go and placement is the
chosen boxes again (`a_box_reported_down_is_covered_at_once_and_its_surplus_goes_when_it_returns`).
A box that hears every member `down` at once, and every one `up` again before the stand-in,
copies nothing and sends no object bytes
(`a_box_that_hears_every_member_down_at_once_copies_nothing`).

## 2. A place that leaves says so: a signed word, relayed once

`Command::Leave` (the node's `leave`): the node signs, with its node key, a **word of leaving**
and sends it on every link to a member. A new gossip message:

| Kind | Name | Fields after version (`02`) and kind (`08`) |
|---|---|---|
| `8` | leaving | node id `[32]`, incarnation `u64`, signature `[64]`: 106 bytes in all |

The signature is Ed25519 under a new membership domain, `bramble-membership leaving` `00`
(`SecretKey::sign_leaving`, `NodeId::verify_leaving`), over the mesh id `[32]`, the node id
`[32]` and the incarnation (72 bytes). Golden vector:
`crates/bramble-gossip/tests/vectors/leaving.hex`.

- **Who may say it:** only the member itself; anyone may pass it on. A member takes a word only
  from a peer that is a member in its view, about another member, newer than any word it holds
  of that member and not older than the beat it holds, and only if it verifies. It then sees
  the member `down` while its beat is of that incarnation or older, and sends the same bytes on
  every other link to a member, once. So a word crosses each link at most once each way and
  reaches every member that is linked at all, however far.
- **New links hear it.** A member keeps the words it took (64 bytes of signature each) and sends
  them on every new link to a member while their members are `down` since. A place that comes
  after another left knows it at once, instead of waiting for the gone boxes' last beats to age
  to `down` (which in the generations is 7 s after the contact).
- **What it is not:** removal (R7). The box stays a member; it is `down`, as if it had vanished,
  only sooner.
- **The leaver is quiet.** After `leave` the node raises its incarnation (persisted), sends no
  heartbeat for the `down` interval, and reports no member `down` by a word of leaving while it
  is quiet (it passes such words on). So a box that leaves and stops is not seen `up` again by a
  last heartbeat, and its own store takes no copy for boxes that leave with it. A node that goes
  on running (a page restored from the browser's cache) beats after the interval with its new
  incarnation and is `up` again; one that boots again is `up` at its first beat. A word replayed
  after that is not news and is dropped.
- **A lie costs only the liar.** A box that says it leaves and stays is `down` for the interval:
  the others take surplus copies of what it was chosen for, and stand in for its replicas after
  their own interval (the apps' reconciler is given the same `down`).

**Laws (`bramble-gossip`, property tests).** The word reaches every member at once, with one
`down` each, and crosses each link at most once each way; the leaver stays `down` while it is
silent (`a_word_of_leaving_reaches_every_member_at_once`). A group that leaves together is
`down` at once on every member that stays, even one whose only path to some of them runs
through others that leave, and the leavers report none of each other
(`a_group_that_leaves_together_is_down_everywhere_at_once`). A member that was away when another
left sees it `down` on its first link to one that heard the word
(`a_member_away_when_another_left_hears_it_on_its_first_link`). A leaver that goes on is `down`
for the interval, then `up` again, and the old word then changes nothing
(`a_member_that_said_it_leaves_and_goes_on_is_up_again`). A word it did not sign (another key,
damaged, another mesh, an older incarnation, an outsider's, or from a peer that is not a member)
changes nothing and goes nowhere (`a_word_of_leaving_it_did_not_sign_changes_nothing`).

### Signed and relayed, against unsigned and unrelayed (asked at the checkpoint)

The checkpoint proposed an unsigned word (10 bytes: the incarnation) sent to link peers only,
never relayed, because a relayed unsigned word would let any member make another look gone. The
orchestrator asked to weigh a signed word that anyone may relay and nobody can forge, with
numbers. Measured in the simulator (`leaving_through_one_link`: generations, rooted, a handover
of 20 s, no flaps; a second before place two is gone, place three keeps a link to only one of its
boxes, `n3`; 5 seeds each):

| Place two... | Place three sees its boxes `down` | Every object at its copies again |
|---|---|---|
| vanishes | 13.0 to 14.1 s after (27 late samples per run, places one and two) | 14.1 s after (8.5 to 14.2 s for place one's loss) |
| says it is leaving, word relayed (built) | before they are gone: no late sample for place two | 0 ms: whole before the boxes are gone, 200 ms after the word |
| says it is leaving, word not relayed (the relay switched off for the measure) | `n4` and `n5` 13.8 s after, by each of `n6`, `n7`, `n8` (6 late samples) | 13.9 s after |

With real places, boxes are not all linked to each other, and the word from a box with no link to
the newcomers reached them only by relay. So the signed, relayed form is built. Its costs: 96
bytes more per word than the unsigned one, one verification per receiver per word (none for a
word already held), and at most one word per link each way per leave, plus one per left member
on each new link while it is `down` since.

### What the links' lack of integrity means for it

Links prove their ends when they open and carry no integrity after (the public README's "links
are not encrypted"; decision 0021; R5 brings integrity). Someone on the path can inject bytes
that a peer then takes as from the link's authenticated end. For the unsigned word that would
have meant ten bytes saying any box is leaving. The signed word does not have this weakness: a
word altered or made up on the path does not verify, and one replayed after the member's next
beat is dropped. A replay of a fresh word before that is the member's own word, which it said.

## 3. A shorter stand-in for objects: not chosen

0029 set the stand-in at 30 s so that no replica is started at home before the cabin is
suspected. That reason is the apps' and does not bind copies, but a shorter stand-in would not
have helped: it drops the long-down box sooner and still copies only after it. The surplus copy
gives the speed (a copy at `down`, 15 s, or at once on a word) and keeps the stand-in for what it
does: making the surplus the active copy.

## 4. Measures

In `bramble-sim` on the development machine (Windows 11, 24 cores shared), release builds.

**Generations, places vanishing** (`generations_handover_sweep`, 20 seeds each, the matrix's
flaps and jitter; runs that kept every key and every object; every loss is I14 at the second
handover):

| Handover | rooted, before (0059) | rooted, now | claimed, before | claimed, now |
|---|---|---|---|---|
| 1 s | 2 of 20 | 2 of 20 | 1 of 20 | 1 of 20 |
| 2 s, 3 s | not run | 2 of 20 | not run | 1 of 20 |
| 5 s | 2 of 20 | 2 of 20 | 0 of 20 | 0 of 20 |
| 6 s | not run | 2 of 20 | not run | 2 of 20 |
| 7 s | not run | 18 of 20 | not run | 17 of 20 |
| 8 s | not run | 19 of 20 | not run | 19 of 20 |
| 10 s | not run | 20 of 20 | not run | 20 of 20 |
| 20 s, 30 s | 2 of 20 | 20 of 20 | 2 of 20 | 20 of 20 |
| 35 s | 2 of 20 | not run | 2 of 20 | not run |
| 40 s | 20 of 20 | 20 of 20 | 20 of 20 | 20 of 20 |

A place that vanishes loses nothing from a handover of 10 s (20 of 20), and 15 s and 20 s keep
everything at 300 seeds each. Why not lower: place one vanished 8 s before place three's contact,
and place three sees its boxes `down` only 15 s after their last beat (gossip's `down`), 7 s after
the contact; until then they still count, an object chosen on site "one" and site "two" has no
covering box at site "three", and place two vanishing then takes the last copy. The step at 7 s
is exactly that. In general a vanished place is followed `down` (15 s) after its last beat, plus
the transfer.

**Generations, places leaving** (each place's boxes say so, then are gone 200 ms later):

| Handover | rooted, 20 seeds | rooted, 300 seeds | claimed, 20 seeds | claimed, 300 seeds |
|---|---|---|---|---|
| 1 s | 20 of 20 | 299 of 300 | 20 of 20 | not run |
| 2 s | 20 of 20 | 300 of 300 | 19 of 20 | 296 of 300 |
| 3 s | 20 of 20 | 300 of 300 | 19 of 20 | 298 of 300 |
| 5 s | 20 of 20 | 300 of 300 | 20 of 20 | 296 of 300 |
| 6 s, 7 s | 20 of 20 | not run | 20 of 20 | not run |
| 8 s | 20 of 20 | not run | 20 of 20 | 299 of 300 |
| 10 s | 20 of 20 | not run | 20 of 20 | 300 of 300 |
| 20 s to 40 s | 20 of 20 | not run | 20 of 20 | not run |

Every loss in both tables is I14 (a box destroyed with the last correct copy of an object
reported safe); no run lost a key of the map.

A place that says it is leaving is followed at once: with no faults, every object is at its
copies again before the boxes are gone (`copies again` 0 ms in every calm run, both kinds, both
handovers). In a rooted mesh (the tabs' mesh: places enter by the owner's admissions) a handover
of 2 s loses nothing at 300 seeds; 1 s lost one of 300 (the newcomers had not had the map and the
copies yet). A claimed mesh needs 10 s: its newcomers join by invites, about 2 s, and a finding
(section 6, the last) keeps a newcomer waiting up to 5 s for a fetch.

**The matrix** now holds generations at a handover of 20 s when places vanish (`HANDOVER`, was
62 s) and two new scenarios, `generations-rooted-leaving` and `generations-claimed-leaving`, at
10 s (`LEAVING_HANDOVER`): 56 scenarios. 10,000 seeds spread over them: 0 failed.

**A place's loss to every object at its two copies again** (calm runs, 5 seeds each): vanishing,
8.5 s, 13.3 s or 14.1 to 14.6 s (0059: 8.5 s, or 44.2 s when a gone box was chosen); leaving, 0 ms.

**What an outage costs** (`what_an_outage_copies`: five boxes, forty small objects, about 92 KB;
box 2 sleeps for `d` and wakes; object bytes all boxes sent beyond the same run with no outage,
5 seeds):

| Outage | before (covering switched off) | now |
|---|---|---|
| 5 s, 10 s | 0 | 0 |
| 20 s, 40 s | 0 | 29,666 to 48,695 B |
| 60 s | 29,666 to 48,695 B | the same |

An outage shorter than `down` copies nothing, as before. One longer than `down` copies the
objects the box was chosen for once (here about a third of the store), the same bytes the
stand-in copied before after 45 s; nothing more for a longer one. So the cost moved from outages
over 45 s to outages over 15 s, and did not grow.

**Idle traffic**: unchanged. Per box, 1,740 B/s while places one and two were the members, 2,520
B/s with place three entered, 1,008 B/s with place three alone up, as 0059 measured. A word of
leaving adds 106 bytes per link each way, once.

**The pinned run** (`unplugged-box`, seed 2026) keeps its hash, `eeced55e…`: it stores no
objects, says no word of leaving, and meets no member first heard of as `down`. Gossip's own
pinned long run (`tests/vectors/run.txt`) moved, `bdd45b6f010ed209` to `cd393f8ba743ef84`: its
hash covers every output's time and node, events too, and the run now holds the first-heard
reports of section 1.

## 5. What was not chosen

- **An unsigned word, to link peers only** (the checkpoint's): measured above; it misses every
  member not linked to the leaver, and on links without integrity anyone on the path could make
  one.
- **A shorter stand-in for objects** (section 3).
- **The surplus at `suspect`** (5 s): it would copy on every brief outage, every flap past 5 s.
- **A word in the shared map** (a fact that the box left): not quick (the map's convergence, about
  0.3 s rooted and seconds more with faults, against one message), and the map is not liveness.
- **Covering only while a majority is up** (to keep a box cut off alone from covering): a new
  place that arrives after two places are gone sees six of eight members `down`, which is exactly
  the case this record is for. The in-touch rule and the instant rule do what was wanted.
- **A copy at every place**: the owner's decision above.

## 6. Findings of the build

1. **A box that wakes covered for everybody.** Gossip reports a box that slept as every member
   `down` (judging honestly by old beats), each report a separate store input; the store covered
   at the first and fetched what it lacked (28,506 bytes in one run of the outage measure,
   on top of the surplus copies). Fixed by the in-touch rule and the instant rule (section 1).
2. **A box that left came back.** At first `leave` raised the incarnation and went on beating: its
   next heartbeat, within a second, made it `up` again everywhere, so a box that left and stopped
   200 ms later was seen `down` only 15 s after. And leavers took each other's words, covered for
   each other and confirmed copies they were about to take away (losses at 30 s and 40 s in the
   first sweep). Fixed by the quiet interval.
3. **A word reached newcomers only as old beats.** A place that came after another left saw it
   `suspect` (beats 8 s old) for 7 s. Fixed by handing held words to new links.
4. **Open: a newcomer waits on a fetch that a member that is not one yet will never answer.** In
   a claimed mesh a box that has just admitted another may ask it for an object before the other
   knows it is a member; the other's store drops messages from peers it does not count, the fetch
   waits for the store's patience (5 s), and the object is not fetched from the box that holds it
   meanwhile. It is the claimed meshes' losses at 2 s to 8 s. Not changed here (the transfer
   machine is not this record's); in the parking lot. A rooted mesh's newcomers enter whole and do
   not meet it.

## 7. What the node, the scenarios and the page need

- **The node** (`bramble-node`): a command line `leave`, which hands gossip `Command::Leave` and
  answers `reply command=leave text=Leaving` (the node already prints a reply it has no word for
  that way); then the host may stop. It passes gossip's health events to the store and to the
  apps as now, each call's events in that call, at the same time, so that the store takes an
  instant's reports together. The store's `Config` gains `unheard` (default 15 s): nothing to
  set.
- **`brambled`**: on `host quit` (and on the signals it treats as a stop), send `leave`, give the
  sends a moment to leave (a few hundred milliseconds, or until the links' queues are empty),
  then stop.
- **The page**: on `pagehide` (the page's moment: it fires on closing, on navigating away and on
  going into the browser's cache), call `leave` on its node and send what it gives at once. A
  send there may not be flushed before the page is frozen or gone; a tab that fails to say it is
  simply a place that vanished, which the surplus copy covers 15 s later (section 4). On
  `pageshow` from the cache, do nothing: the node is quiet for 15 s and then `up` again with its
  next incarnation.
- **The scenarios on wasmnet**: a check that a box that says `leave` and stops is `down` at once on
  every box of the mesh, and that its copies are whole again before it is gone; and one of an
  outage past 15 s that copies once and lets go when the box is back.

### As built: the node and `brambled` (2026-12-06, branch `t4c-leave-on-stop`)

- **The node's `leave` line** hands gossip `Command::Leave`. Its answer is
  `reply command=leave incarnation=<n> quiet-ms=15000`: the incarnation it left (the node goes on
  with the next) and how long it is quiet. A node that is not a member answers
  `reply command=leave refused=...`. Lines after it are taken as usual: the store, the map and the
  apps go on (the store still serves copies, which is how the others take theirs), only gossip is
  quiet. A second `leave` says it again, for the incarnation the node is in by then. The command
  table is the node's crate docs; the bytes are `docs/protocol.md`, "Leaving".
- **`brambled`** stops in order on `host quit`, on the end of stdin, and on the signals it catches
  (`crates/brambled/src/signals.rs`): Ctrl-C and Ctrl-Break on Windows, SIGINT, SIGTERM and
  SIGHUP on Unix. It tells the node `leave`, prints `host leaving`, goes on until 500 ms after the
  node's reply (2 s at most if none comes), and exits; a second stop meanwhile exits at once.
  The bound: the word is in the outbox at the step of the reply and leaves at once (5 ms to every
  other box on loopback, below); the rest is room for the links' own acknowledgements and for a
  lost frame to go again, and a stop still takes about half a second. Not caught: a console
  closed on Windows, by this host's choice (the system ends the process once the handler
  returns, and a handler could hold the close for some seconds to say `leave`; this one does
  not), a kill that cannot be caught, a pulled plug. Each is a box that vanished, covered 15 s
  after its last beat.
- **The signals, caught by `brambled` itself.** `src/signals.rs` declares by hand what `std`
  already links: `signal(2)` on Unix (not `sigaction`, whose struct differs from system to
  system and would need a crate to declare), `SetConsoleCtrlHandler` from `kernel32` on Windows.
  Each handler only adds one to a static atomic (async-signal-safe: no allocation, no lock, no
  I/O); a thread of the host reads it every 20 ms and hands the loop a stop, because the loop may
  wait up to its next network event (about a second) before it looks at anything else. It is the
  tree's one module of unsafe code written by hand: `brambled` writes the workspace's lints out
  with `unsafe_code = "deny"`, that module allows it, and every other crate keeps `forbid` (the
  components' generated bindings aside). On Unix a check sends a box SIGTERM with the system's
  `kill`; on Windows a Ctrl-C cannot be sent to one child process without binding the system's
  calls in the check too, so on Windows the path is not checked by a test, and it was not tried
  by hand; its Windows half was built and linted on Windows, its Unix half type-checked for
  Linux. Not chosen: the `ctrlc` crate, built first; the owner judged a dependency taken only
  because the workspace forbids unsafe code not worth it. It brought `nix` and a third
  `windows-sys` into the lockfile to register two handlers.
- **Changed before publishing (2026-12-06).** The handlers are installed first thing in `run`,
  before the host starts any thread, since POSIX leaves `signal` unspecified in a process of
  several threads (the C libraries named implement it by `sigaction`, so it held as first built);
  a stop before the loop runs ends the process at once, as the default would. A signal the
  process was started with ignored stays ignored: as first built, `nohup brambled …` stopped on
  SIGHUP, since the handler replaced the ignore. `brambled`'s `leave` check sends SIGHUP to a box
  started under `nohup`, which stays, and to one started without, which leaves.
- **`ctl` needs no word of its own.** `leave` through `brambled ctl <dir>` is the node's line (the
  box says it is leaving and goes quiet, but keeps running, `up` again after 15 s); `host quit`
  through `ctl` is the orderly stop.
- **A box that left and starts again** is the same node, a member as before, with a later
  incarnation: `brambled`'s restart check now shows it (left incarnation 1, then 3: the
  incarnation is raised at the leave and again at the boot).

Checks, besides the node's unit tests:

- `brambled`, `leave`: three boxes; the one of the two holders of an object stopped with `host
  quit`. The other two saw it `down` 5 and 8 ms after `host quit` and held both copies 11 and
  18 ms after; the host exited 566 and 571 ms after (two runs on the development machine; the
  check asks for both within a second, against gossip's 15 s).
- On wasmnet (`--test objects`, seeds 1 and 2, twice each, identical, and in `bramble-sim`):
  `a_box_that_says_leave_is_down_at_once_and_its_copies_are_whole_before_it_goes` (five boxes;
  n0 holds twenty objects with the others, its link to n4 is cut, it says `leave` at 30 s and is
  gone 300 ms later: n1 to n4 see it `down` 1 to 2 ms after the word, n4 through the others; 8
  and 9 copies taken, all before it is gone; every object reads on every other box) and
  `an_outage_past_down_copies_once_and_the_surplus_goes` (n2 off from 30 s to 55 s: nothing
  copied before it is seen `down`, 14.3 s after; then each of the objects it held, 7 and 6, is
  copied once; every surplus copy is let go when it is back, and every object ends on exactly two
  boxes).

### The page's seam (for the pair working in `web/`)

- **On `pagehide`, type `leave` to every box of the tab**, each to its own node. A word is a node's
  own (signed by its key, about itself): one line to the tab's first box says that box leaves
  and no other. A box of the tab that is not told vanishes, and is covered 15 s after its last
  beat. Type them in one go, and send what the nodes give at once; a send there may not be
  flushed before the page is frozen or gone, and a tab that fails to say it is a place that
  vanished.
- **On `pageshow` with `persisted` (back from the browser's cache): type nothing.** As built, a
  node that said `leave` sends no heartbeat until 15 s of its run's time have passed since the
  word, and then beats with its next incarnation: the other boxes see it `up` at that first beat,
  and let go of the surplus copies they took. If the run's clock jumped forward while the page
  was frozen, those 15 s may already be over and the boxes beat at once. There is no line that
  ends the quiet early; a tab back from the cache is `down` to the others until then, which is
  what the replication indicator should show.

## On wasmnet (2026-12-06)

The node runs the changed store and gossip as they are (no `leave` yet), so the covering boxes
are on wasmnet already. Every scenario binary passes on this branch (`node`, `state`, `objects`,
`http`, `appnet`, `apps`, `pages`, `wan`, `sites`, `noticeboard`, `front`, `labels`, `terminal`,
`lan`) and so do `brambled`'s checks, with one scenario changed:

- **`noticeboard`, the plug pulled before a note is safe.** As first written, the cabin was cut
  off at 20 s and six notes were added through home at 40 s. The cabin was then `down`, so box 1
  covered for it and took every note at once: each was `safe` 3 ms after box 1's `replicated`
  (its durable copy) in the journal, and no note was left to lose. So covering makes notes safe
  sooner on the simulated network; `safe` still counts only copies that are there (a status
  "held" is sent only after the copy is kept, 0031, and that did not change). The scenario now
  cuts the cabin off at 35 s, so it is only `suspect` when box 0 loses power at 45 s: 3 of 6
  notes stored only (both seeds), and the board through box 1 shows the other 3 and counts those
  unavailable, as before. It passed on `t5-in-the-simulator` with the first setup.

Scenarios whose premise is "no copy yet" or "nothing until the stand-in", and what covering
changes in them:

- **`sites`, through a cut**: the big file put just before site 1 is cut off is `safe` (two copies
  at site 0) 14,442 and 14,476 ms after the cut (seeds 1, 2), where 0026 measured 44,435 and
  44,469 ms. Site 1 still has no copy and answers `503` 60 times of 60; the heal copies it in
  5.6 s as before. What it shows is unchanged; its number moved.
- **`objects`**: `pull-the-plug` (64 copies taken by the others after the loss) and the wiped box
  pass with their cross-level checks against `bramble-sim`, which models the covering boxes too.
  Copies are remade sooner after a loss; the checks are about what is read, not when.
- **`pages`, `apps`, `labels`, `front`, and `brambled`'s apps check**: their stand-ins are
  replicas', decided by the apps' reconciler with its own interval (0029), which this record does
  not change; they pass as before.
- **`http`, lost just after stored**: n0 is destroyed 1 ms after the client is told `stored`;
  nothing can cover in that time, and the check passes.

### `places`, decision 0062's scenario, with the covering boxes

After T4b merged (0062: every place reachable, one place per linked tab), `places` on this branch,
seeds 1 and 2, against 0062's section 3 (the same scenario without covering):

- **Where the copies are at each step.** The same as 0062's table at every step but one: when C
  reads with B up (110 s), the page's file is on n3 (B) and n8 (C), where 0062 had it on n3 and
  n5, both B's. A's boxes, switched off at 35 s, are `down` to C from its join, so C covers for
  the one of them that was chosen and takes the file at once; without covering C stood in only
  after its stand-in time. The object (n4, n7), Pages (n5, n8) and every other step are as in
  0062, and every read is answered at both seeds.
- **How long after C joined C holds a copy** (`measure_how_long_the_last_place_must_stay`, C
  added `gap` after A was switched off, B staying):

  | Gap | the object at C, 0062 / now | the page's file at C, 0062 / now |
  |---|---|---|
  | 2 s | 2.8 to 3.2 s / 2.9 and 3.2 s | 42.3 s / 12.3 s |
  | 20 s | 2.8 to 3.2 s / 0.9 and 1.3 s | 34.6 s / 0.7 and 1.3 s |
  | 50 s | 2.8 to 3.2 s / 0.9 and 1.3 s | 34.6 s / 0.7 and 1.3 s |

  At a gap of 2 s the 12.3 s is A's boxes' `down`: C sees them `down` at 49.3 s, 14.3 s after A
  was switched off (their beats aging to 15 s), and the file arrives then. A place that is
  switched off without saying so is followed 15 s after its last beat; one that says it is
  leaving (section 2), at once. The page's `leave` on `pagehide` is what turns the first into the
  second.
- **Two places per generation still lose the page's file**
  (`two_places_per_generation_lose_what_both_copies_held`): with both copies at B's two places,
  C gets none while B is up (both chosen boxes are up, so there is nothing to cover), and with B
  switched off at 145 s C's store interfaces answer `503` for it at 160 s, at both seeds, as in
  0062. Covering puts no third copy anywhere, which is the owner's rule.

## 8. What changed, crate by crate

- `bramble-membership`: the leaving domain; `SecretKey::sign_leaving`, `NodeId::verify_leaving`.
- `bramble-gossip`: message kind 8; `Command::Leave`, `Reply::Leaving`; a member's word held,
  passed on once, handed to new links; the quiet interval; the first-heard report. Five laws, a
  vector.
- `bramble-store`: missing, covering, `Config::unheard`; the in-touch and instant rules. Two laws.
- `bramble-sim`: `Action::Leave`; the checker allows a member that said so to be `down` at once;
  the repair budget counts a box off longer than `down`; generations that leave; the matrix at
  56; three measures (`generations_handover_sweep` both ways, `leaving_through_one_link`,
  `what_an_outage_copies`).

## Addendum (2026-12-23): a box that stops closes its links

**What went wrong.** A stopping box said `leave` and exited 500 ms later without ending its links.
The other boxes saw it `down` at once, but each kept its karyon session until the keepalive gave it
up, 4 to 6 s later. Started again within that time, as an owner does who presses Stop and opens the
app again, the box met its own old session there: karyon settles two sessions of one pair by who
dialed and by a key, not by which is alive, and when the dead one won, each new dial was closed
until it ended.

**Now** the host types a second line, `close`, when the time after `leave` is over. The node ends
every link, dials nobody and takes no link from then on, and the host exits 100 ms later: room for
one round trip, so that both ends of each connection are taken. A stop takes 0.1 s longer. It is
karyon's node that is shut down, its listener first, and not each session ended: the others dial
again within 200 ms of a link's end, and one that got in then would be left behind like the first.
The loop is the embedder's (`bramble-native-host`), so `brambled` and the Android app stop alike.

**`leave` itself still closes nothing.** After it the box serves the copies the others take, a tab
may come back from the browser's cache, and an owner may type it on a box that stays. Only the host
knows that the box really ends.

**Not covered:** a box that loses its power, is killed or is frozen says neither. The others hold its
session until their keepalive ends, as before.

**Measured**, development machine:

| | before | now |
|---|---|---|
| `brambled`, three boxes on loopback, one stopped (four runs): the others without a link to it after | not measured; until the keepalive, as a killed one's | 509 to 525 ms |
| the same: seen `down`, both copies held, the host gone after | 5 to 8, 11 to 18, 566 to 571 ms | 8, 13 to 14, 660 to 676 ms |
| one killed instead: link gone, seen `down` after | not measured | 5.6 to 6.0 s, 14.0 to 15.0 s |
| the Android app's node on a PC, stopped and started 3 s later, relay 15 ms away: the other box up after (twenty starts) | 1.17 to 2.90 s thirteen times, 4.53 to 5.48 s seven times | 1.12 to 1.38 s |

The app's own stop took 0.7 s each time. On a phone it has room for it: *Stop* on the notice keeps the
service in the foreground until the box has ended, up to 5 s; a box out of sight is stopped after 5 s,
and Android freezes the app after some ten. With a node that never answers (2 s) the sum is 7.1 s.
Not run on a phone yet.
