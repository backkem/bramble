# 0073. A script app on a release: the runner by its hash, the two commands on the host

Status: accepted, 2026-12-11, for step 2 of the route to a first agent (`PLAN.md`: "A mesh that
stays up while an app changes", K9 for script apps). A spike's record: what it built outside
`spikes/` is `brambled ctl put` (and its test). Builds on 0042 and 0046 (the script runtime), 0047
(build and deploy by hand: the app place, the pointer, the runner, its waits), 0052 (who may
write), 0064 (a key from a key file), 0068 (a release as the platform), 0069 (the compile cache)
and 0070 (an image by its hash, `ctl image`). New word, in the glossary: **runner's waits**.

## Context

Step 1b put an app's image into a release's boxes through the store and applied it by its hash,
with no box restarted (0070). Step 2 asks the same of a script app, whose change is not a new
image but new files: the script runner (`spikes/script`'s composition, which only the scenarios
had loaded) as an image put once into the boxes of a release; a script app's files from a
directory on the host to a new app place, and the pointer moved (0047's two steps, typed on the
host: no question, an exit status, one line); every write signed by the owner and the key kept
as 0064 says; a change served with every box's `up-ms` unbroken and nothing compiled by cargo.

Steps 4 to 6 (a request out from a script, the seed, an agent that changes itself) build on this
loop. So the record also says what each of the runner's waits buys, for them to choose, and what
they need that the loop lacks.

## The answer in brief

- **The runner is an image like any other**, after two changes to the spike's composition and
  one to its settings: its DWARF stripped (23.2 MB to 15.1 MB, under 0070's 16 MiB), its two root
  type imports given from WASI 0.2's (a box refuses any import outside its policy by name, types
  included), and a replica's name made from its box and its name on the box when the Deployment
  gives none (0070 fills no `{replica}`). Put by `brambled ctl <box> image` in 3.0 to 3.5 s;
  compiled once in a run, every later start loaded from the compile cache.
- **The two commands on the host**, `spikes/deploy/host/bramble-build` and `bramble-deploy`, are
  0047's, written for a box of a release: each write is `brambled ctl <box> put`, a new tool (one
  file at one key, as the owner, through the box's visitor, `wait=safe`, exit 0 only on safe); each
  read is a `host visit` line through the same console, unsigned.
- **A change served, median of ten** (Windows, other pairs building): with 0047's waits the
  build ends 1.7 s after the edit, a visitor is first answered by the new version at 10.7 s, and
  the deploy ends at 18.2 s; for 4.1 s both versions answer; no visit of 772 unanswered. With
  quick waits: 2.2, 8.8 and 13.9 s, both for 0.3 s, and once in ten changes 7 visits (about 2 s)
  answered `no such app`: the settle of 1 s did not cover it there. On Linux (two changes,
  nothing else running): 10.4 and 18.2 s with 0047's waits, 4.3 and 7.4 s with quick ones. No
  box restarted; the compile cache loaded the runner for every successor and nothing was
  compiled again.
- **What 0047 says of a deploy that cannot work holds on boxes**: a place with no manifest is
  refused before the pointer moves; a script that does not load is refused after one replica
  tried it, the pointer put back, the page before it answered throughout (9.4 s from
  the edit with 0047's waits, 4.3 to 30.2 s over all runs).
- **The owner's key is in no file** a box or a tool wrote: the work directory of every run is
  read for eight consecutive characters of it in its three forms.

## 1. The runner as an image

In the order the brief asked:

- **Size.** The spike's release profile keeps DWARF line tables: the composed node was
  23,179,462 bytes. `spikes/script/build.sh` now strips it with `wasm-tools strip` (the `name`
  sections stay, for backtraces): 15,081,752 bytes, then 15,083,674 with the waits below; 15
  parts. Headroom: 1.7 MB.
- **Imports.** The box supplied it and refused it: `image-refused why=denied: it imports
  `source``. The composition left two type imports at its root, `source` and `script-error`
  (`codelib:runtime/types`), which a box's policy (`ImportPolicy::devices()`) refuses by name, as
  it refuses any top-level name outside `wasi:clocks`, `wasi:random`, `wasi:cli`, `wasi:io`,
  `wasi:config/store` and `wasmnet:link`. `script.wac` now gives both from the WASI 0.2 adapter's
  instance, which exports the same types: the node imports nothing else.
- **Settings.** Only the Deployment's `env` (0070, section 7): `listen`, `pointer`, `data`, and
  now the waits (section 4). No `{port}` or `{replica}` is filled for an image by reference, so
  the replica's name, which keys its records under the pointer (`loaded`, `trying`) and must
  differ from box to box, is made from the facts every replica is given: the first eight hex
  digits of `app.bramble.node` and `app.bramble.replica` (`2aec1516-hello-1-0`).
- **Fuel and memory.** The app host's budget (4e9 fuel an instant) was enough for the engine's
  start and every request. A box with a replica grew from about 95 MB to about 217 MB of working
  set; a box without one by about 37 MB (Windows' figures, by hand).
- **Start.** From the put's first byte to two replicas ready: 6.6 s with the compile cache, 9.1 s
  without (by hand, the first runs). A box's `image-supplied after-ms` counts from its asking to
  the fabric's answer, the 15 parts read from the store included: 0.3 to 5.7 s over the runs,
  compiled or loaded alike, so the store's read is most of it; with the cache off, the compile
  alone took 3.3 s on one box. In every run the runner was compiled once, by the first box to run
  it, and loaded from the cache by every other start (`supplied-compiled`, `supplied-cached`). A
  replica was ready 0.2 to 1.7 s after its start.
- **One build, two hashes.** The runner built on Windows and on Linux differ (15,083,674 and
  15,083,774 bytes): the composition is not reproducible across hosts. Each release took its own
  build's hash; nothing needed them equal here, but an owner who builds on two machines puts two
  images.

## 2. The two commands on the host

0047's commands ran on the laptop's toybox and wrote with `curl` to an unauthenticated store. On a
release's boxes every write must be the owner's (0052), and the host has no route to a box's
store interface: only its console. So:

- **Reads** go through the box's visitor device (`host visit get|head|list`, unsigned, as any
  device on the LAN may read). One `brambled ctl <box>` connection per batch of lines, open until
  every answer arrived.
- **Writes** go through `brambled ctl <box> put <key file> <file> <bucket>/<key> [--type <type>]`:
  the tool reads the key from its file, as `ctl image` does, and hands the visitor the key, one
  `put` line, the file's bytes and `unsigned`. It prints the visitor's answer and exits 0 only if
  the store answered `200` with `ack=safe`. `ctl image`'s send and wait became a helper both use
  (a commit that changed nothing `image` does); `crates/brambled/tests/put.rs` holds the same
  proof as `tests/image.rs`.
- **A build of N files is N + 1 hand-overs of the key**, one a `ctl put` (the files, then the
  manifest); a deploy one more (the pointer), and one more when it puts the pointer back. The
  guest book is three files: four for a build, one or two for a deploy: five a change. Each
  hand-over is one loopback connection; the visitor holds the key from its first line to the
  `unsigned` that follows the file's bytes, while the one `PUT` is made (0.4 to 1 s a file here).
- **A put cut off** is not refused as an image is: no name states its bytes. The box makes up
  what the tool still owed with zeros (0070's rule for a cut connection, unchanged) and takes the
  key back; the object stored is not the file, its hash says so, and `bramble-deploy` refuses a
  place whose file's hash is not the manifest's (`tests/put.rs` shows the first half; the second
  is 0047's check).

The commands keep 0047's shape: no prompt, one line, an exit status. The place's name is no
longer a commit (the host directory may not be a repository): `<app>-<id>`, `<id>` the first
twelve hex digits of the SHA-256 of the manifest's file lines, so the same files give the same
place and a build of them writes nothing. A deploy names the place by a directory or by its id,
to go back.

## 3. The loop, measured

`spikes/deploy/host/script-loop.sh`, run against a release's archive and its kit (decision 0068):
three boxes started from the archive and left running, the runner put and applied by its hash,
the guest book (0047's template) built from a directory and deployed; then LOOPS changes of its
`server.js` (its not-found page's text), each built, deployed and served through every box's
layer 7 router; a half place and a script that does not load; back to the first place. A visitor
on box 3 asks for the page four times a second through each deploy and counts what went
unanswered. All of it twice: with 0047's waits, then with the same runner applied again by its
hash with quick waits. Last, every file of the run read for the key.

Each time is from the edit of `server.js`: **built** (the build's end), **first new** (the first
visit the watcher had answered by the new version), **mixed** (from then to the last visit the
version before answered), **deployed** (the deploy's end: both replicas loaded it) and **served**
(the new page seen through all three routers by the check's own visits, which take about a second
each, so this is the latest and least exact). Medians; the release `v0.0.1-test.1` packed from
this branch, the runner of this branch, wasmtime 50.0.1 in `brambled`, AMD Ryzen 9 5900X, 32 GB.

| run | waits | changes | built | first new | mixed | deployed | served | unanswered |
|---|---|---|---|---|---|---|---|---|
| Windows 11, other pairs building (a scenario test, clippy of the workspace and of a component; the CPU at 100 % at the run's middle) | 0047's | 10 | 1.7 s | 10.7 s | 4.1 s | 18.2 s | 21.7 s | 0 of 772 visits |
| the same run | quick | 10 | 2.2 s | 8.8 s | 0.3 s | 13.9 s | 18.9 s | 7 of 588, in one change |
| Linux (WSL 2 guest, its container), nothing else running | 0047's | 2 | 0.7 s | 10.4 s | 4.3 s | 18.2 s | 21.2 s | 0 of 169 |
| the same run | quick | 2 | 0.5 s | 4.3 s | 0.3 s | 7.4 s | 10.5 s | 0 of 84 |

Quick: `pointer-every-ms=250 first-wait-ms=250 first-spread-ms=1000 settle-ms=1000`. The deploy's
own line, from the pointer written to both replicas loaded: 12.2 to 18.5 s with 0047's waits and
5.2 to 11.2 s with the quick ones on Windows; 15.1 to 18.0 and 5.8 to 6.5 s on Linux. Builds
that took 5 to 18 s on Windows (three of the twenty) are the machine's other work.

The rest of the ten-change run on Windows (and the Linux run's, after the slash):

- From the release's archive to three boxes of one mesh: 4.8 s (5.5 s). The runner put through
  box 1 and applied: 3.8 s (3.4 s); its first app place deployed and served: 9.2 s (12.0 s).
- The compile cache: the runner compiled once in the run, by the first box to run it; every
  successor of every change, on either box that ran a replica, loaded it (`cached+1` a change a
  box); nothing compiled again, and no cargo ran after the archive was packed.
- A place with no manifest: refused before the pointer moved (`is not built (no manifest)`), in
  both passes.
- A script that does not load: refused 9.4 s after the edit with 0047's waits and 12.4 s with the
  quick ones (6.5 and 4.3 s), the pointer put back, and the page before it the only one the
  watcher saw, with none unanswered. Over all runs on Windows this took 9.4 to 30.2 s (section 4).
- Back to the first place by its id: 20.8 and 19.8 s (17.4 and 10.4 s).
- Every box's `up-ms` grew by at least the time between reads, and every process stayed up: no
  box restarted.
- The owner's key: in none of the work directory's files (about 490 a run: the boxes'
  directories and logs, the ctl files kept, the commands' and the watcher's lines, the compile
  cache), in any of its three forms.

On Linux the host's side is quicker (a build of four puts in 0.5 s, not 1.7 s: process starts and
pipes are cheaper than Git Bash's on Windows), and the replicas' restarts too; the waits are the
same, so with 0047's they are most of a change there.

## 4. What each wait buys

The runner's waits are settings of its Deployment's `env` (`app.bramble-app-script.<name>`),
0047's by default, each refused below its floor or above ten minutes:

| setting | default | floor | what it protects | its cost in a change |
|---|---|---|---|---|
| `pointer-every-ms` | 2,000 | 250 | the store: a `GET` of the pointer a replica each period, at rest (0047: 544,000 fuel a second a replica) | up to one period before a replica sees a deploy |
| `first-wait-ms` | 1,000 | 250 | a window in which another replica that saw the pointer first says `trying` | at least this before the first replica changes |
| `first-spread-ms` | 5,000 | 1,000 | two replicas that see the pointer in the same period not changing at once (both away: `502`, 0047's first run) | up to five sixths of it more, by the replica's name |
| `settle-ms` | 4,000 | 500 | the first replica's successor serving, and known to the routers, before the second goes | this, between the first successor's record and the second replica's end |

What the two passes showed (section 3's runs; one machine, so the routers learn of a successor
within a second):

- **A change takes two replica restarts, one after the other, and those are most of what is left
  with quick waits.** A replica changes by ending itself; its box's app host starts a successor
  after its backoff (1 s), the image is supplied again from the compile cache, the engine starts,
  the successor reads the app place and writes its record: 2 to 4 s a replica here. Over the ten
  changes on Windows, both replicas had loaded the pointer a median 7.1 s after the deploy wrote
  it with the quick waits (5.2 to 11.2 s) and 13.8 s with 0047's (12.2 to 18.5 s); on Linux 6.2
  and 16.6 s. The waits' share is the difference, about 7 s, less than their sum (up to
  2 + 6 + 4 s) because one replica's wait runs while the other restarts.
- **The settle sets how long both versions answer.** With 4 s, a visitor saw the old page and the
  new one alternately for 3.2 to 5.0 s (13 to 21 flips between them: box 3's router sends each
  request to either replica); with 1 s, for 0 to 0.9 s (1 to 5 flips). With 4 s no visit of 772
  in ten changes went unanswered; with 1 s, one change of ten left box 3's router with no replica
  it knew for about 2 s (7 visits answered `no such app`, then the new version), with the
  machine at full load from other builds. What it must cover is the time for a successor's
  endpoint to reach every router (gossip), which across sites or a slow link is longer; 0047's
  first run without a settle answered `502`.
- **The pointer's period and the first wait are latency only**: on a mesh of two replicas each
  costs its value once per change. The spread matters with more replicas that see the pointer in
  the same period; the `trying` record already keeps a second replica from going first once the
  first has said so, and the spread covers the store's time to copy that record.
- **What quick waits cost at rest**: four reads of the pointer a second a replica instead of half
  of one (8 times 0047's 544,000 fuel a second a replica, by its measure; not measured here).
- **A script that does not load** was refused 4.3 to 30.2 s after the edit over all runs, with
  either waits and on either system (9.4 and 12.4 s in the ten-change run): it depends on when
  the replica that tried it fails twice in a row and its app host's longer backoff, and on the
  deploy's polls. Not explained further: the
  replicas' own lines (`script-failed`) are not in a box's log, so the order is not visible from
  the host.

For steps 4 to 6: the defaults are right for a mesh across sites; a loop on one machine (an agent
changing itself) can take the quick waits, and gains most from a change that is not a restart
(a replica that loads the new place beside the old and swaps, which the engine's one program an
instance does not allow today).

## 5. What a `brambled` box needed that the scenarios did not

- **A size**: the scenarios load the runner from a file of any size; a box takes an image from
  its store, at most 16 MiB.
- **An import policy**: the scenarios' harness links what a component imports; a box admits an
  image's imports by name.
- **A replica's name**: the scenarios set `instance` per replica; a box fills nothing in an
  image's `env`.
- **A way to write as the owner from the host**: the scenarios' laptop wrote with `curl` to a store
  that asked nothing; a box's store asks the owner's signature (0052), and the host reaches it only
  through the console. Hence `ctl put`.
- **The visitor's text**: an answer's body is printed with every byte outside printable ASCII,
  the space included, as `\xNN`; the commands decode it (`body_of`).

## Not chosen

- **Signing on the host** (the tool signing each `PUT` with `bramble-access` and sending it
  through the visitor as bytes): the visitor would need a form that sends a request it did not
  build, and the host a way to the store's interface; 0070 puts both with step 1c and 0055's
  forward. `ctl put` moves with `ctl image` when they come.
- **One hand-over for a whole build** (a `ctl put` of many files, or of a tar): a second format
  for one stopgap. N + 1 short connections cost under a second each, and the key's place is
  the same.
- **An app key for the commands** (0052: an app's key covers `apps/<app>-*` and `<app>.pointer`):
  a box issues app keys to its replicas, not to the host; the owner's key is the one the host has.
- **The runner's records in the app's own bucket**: they stay in `apps` beside the pointer, as
  0047 put them.
- **A canary before the pointer moves** (0047, section 6): still an apply; not built.
- **Changing the defaults**: the waits are settings so that steps 4 to 6 can choose; the defaults
  stay 0047's, which its scenario measured.

## What steps 4 to 6 need that the loop lacks

- **A model call's grant at the way out**: step 3's (`route-3-one-key`, being built); the loop
  makes no request out at all.
- **A request out from a script** (step 4): the runner answers a script's `fetch` with nothing.
- **A place for a script's own state**: the guest book writes to its data bucket through `store`;
  an agent's runs need their state between runs, and a step that names the next, which the runner
  has no notion of.
- **What stops a script that rewrites itself badly**: 0047's going back answers a script that does
  not load (the first replica to try it says why, the deploy puts the pointer back, the replica
  that tried it serves the last good place). It does not answer a script that loads and answers
  wrongly, or that 0046's fuel stops on every request: those are served, and stay until a
  deploy. Nor can a script deploy itself today: its `store` reaches its data bucket alone
  (0046), so it can write neither a place nor the pointer, though the replica's own key could
  (0052 gives an app's key `apps/<app>-*` and `apps/<app>.pointer`). Step 6 must decide what a
  script may ask of its runner there, and a judge of "fails" beyond "does not load" (a check the
  new version must answer before the second replica changes, say).
- **A change in fewer seconds**: an agent that changes itself waits for each of its deploys. With
  quick waits a change was first answered 4.3 s after the edit on Linux (8.8 s on Windows) and
  the deploy ended at 7.4 s (13.9 s); two replica restarts, one after the other, are most of it
  (section 4). A replica that loads the new place beside the old and swaps would remove them;
  the engine's one program an instance does not allow it today.
- **The commands inside the agent's world**: here they are host scripts; the agent of steps 5 and
  6 runs as a script and needs them as calls of its own.
