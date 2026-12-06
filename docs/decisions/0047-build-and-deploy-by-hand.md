# 0047. Build and deploy, by hand: an app place per commit, a pointer the runner follows

Status: accepted for the spike of rung S4 ("The self-building ladder", `PLAN.md`). Builds on
0042 and 0046 (the script runtime, `script:1`, and an app read from the store), 0043 (the Git
server, the laptop with `git`), 0013 and 0014 (the store over HTTP), 0017 (the app host), 0033
(the later write wins) and 0039 (the terminal). Its words are the glossary's: **app place**,
**app script** and **script runtime** are 0046's; **runner**, **pointer**, **build** and
**deploy** are this record's. A *place* here is an app place; the playground's places are called
sites.

## Context

S3 put a repository on the mesh and S2 a script runtime that serves an app from the store. S4 is the two
steps between them, each a command typed on the laptop: **build** (one commit's files to the
store) and **deploy** (the app serves them). The owner's decisions shaped it: building and
deploying are two plain steps and Git triggers neither (a push only stores commits); the commands
are for an agent as much as for a person:
no question at a prompt, an exit status, one line that says what happened and where; and, after
the first question below, **desired state stays the owner's**: an agent changing desired state needs a concept that does
not exist yet, so for now the runner is started once and what it serves is changed in place,
reloaded by the server if need be, and the question is put off.

`spikes/deploy` is the evidence: the two commands (`image/commands/`), the template app with its
`CLAUDE.md` (`image/template/`), the laptop's image (`image/laptop-deploy.toml`) and its build.
The script runtime's side is in `spikes/script/http` (decision 0046's spike). The scenario is
`scenarios/tests/deploy.rs`. Measured on the machine of 0043 (AMD Ryzen 9 5900X, 32 GB, Windows
11; wasmtime 50.0.1 through `wasmnet-host`, the harness unoptimised), two other pairs building.

## The answer in brief

- **Build** copies one commit's files to an **app place**, `apps/<app>-<commit>/`, each file
  under its own key, each put waiting for `safe`, a manifest last; written once.
- **The runner** is spawned once by the owner: a Deployment of `script:1` naming the app's
  **pointer**, `apps/<app>.pointer`. It is not applied again to change the app.
- **Deploy** checks the app place is whole and overwrites the pointer (one `curl`); every replica
  reads the pointer every 2 s, and the replicas change to it one after the other, each by ending
  itself so that its box's app host starts a successor that loads the new app place. Going back is
  a deploy of an earlier commit.
- A deploy whose `server.js` does not load changes nothing a visitor sees, and says why; a page
  is never answered by another version's script.

## 1. How a laptop applies: it does not (the owner's decision)

What `apply` is today: only the owner's command line on a box, `app-apply <Deployment>`
(`components/bramble-node/src/apps.rs`), which writes `apps/<name>` in the shared map. The store
interface takes objects; a replica reaches nothing else; the router and the front route visitors
only. No program on the LAN can write desired state. The options considered, with sizes
**estimated from reading the code, not built**:

| | what | size (estimate) | cost |
|---|---|---|---|
| A | a route on the store interface, `PUT /_apps/<name>` (`_apps` is a first segment no bucket can have), parsed and checked as `app-apply`; `GET` as `app-status`, `DELETE` as `app-delete` | 150 to 250 lines in `bramble-node`, and tests | no authentication: anything that reaches a box's store interface could deploy any `env` (so any script) for a declared image |
| B | the node applies desired state it finds in the store (a reserved prefix, `deploy/<name>.json`) | about 300 lines (store reads from the apps consumer) | the same, and no synchronous answer: `deploy` could not report a refusal |
| C | the owner's command line over TCP on a box | larger | the most dangerous; not recommended |
| D | a deploy app that applies for the laptop | needs A or B | an app cannot write the map either |

Recommended at the time: A, off by default, in a rung of its own. **Not built, and postponed**,
for the owner's reason above: desired state stays the owner's; a concept for "children" changing
it is for later. What was built instead keeps the owner's one apply and edits the app in place.

## 2. The app place, the pointer and the records

An **app place** is an app's files as copied from one commit, under a prefix of the store:
`apps/<app>-<commit>/` (the commit's first twelve hex digits). `server.js` is the script, every
other file an asset (0046), and `.place` its **manifest**, written last:

```text
bramble-place 1
app guestbook
commit 7ebdd039cc42
file <sha256> <size> <path>        one line a file
```

0046's rule "never written twice" now holds for app places, and not for the pointer.

The **pointer** is the one object edited in place, at a fixed key for the app, written by
`bramble-deploy`:

```text
bramble-pointer 1
place apps/guestbook-7ebdd039cc42/
deploy 1767225646-7ebdd039cc42          <seconds on the laptop>-<commit>: names this deploy
```

Beside it, records written by the replicas, each under a key of its own (the noticeboard's
pattern, 0028), in the pointer's bucket:

| key | written by | says |
|---|---|---|
| `apps/<app>.loaded/<deploy>/<replica>` | a replica that loaded the pointer's app place | loaded, for that deploy |
| `apps/<app>.trying/<deploy>/<replica>` | the first replica to change | changing; the others wait |
| `apps/<app>.good` | a replica that loaded the pointer's app place | the app place last loaded (where a replica goes back to) |
| `apps/<app>-<commit>.failed` | a replica that could not start that app place | why, one line |

The Deployment's `env` names the pointer: `app.bramble-app-script.pointer =
apps/guestbook.pointer` (and `.data`, the app's bucket, as in 0046). `place` (0046's) still
names one app place directly, and `source` a script, as before.

*Not chosen: overwriting the files under one prefix.* A replica reading while the laptop writes
would read half of one version and half of the other, and nothing would be left to go back to.
With the pointer one write is the moment of change, and every earlier app place stays whole.

## 3. Build: `bramble-build [<commit>]`

In the app's clone. Lists the commit's files (`git ls-tree`), refuses names outside
`A-Z a-z 0-9 . _ - /` and files over the store's 1 MiB, leaves out `CLAUDE.md` and names starting
with `.`, and puts each with its content type and `x-bramble-wait: safe` (again while the store
answers `202 stored`, at most five times); then the manifest. One line:
`built apps/guestbook-7ebdd039cc42/ commit 7ebdd039cc42 files 3 bytes 2124 in 3 s (puts made
again: 0)`, exit 0; or `build failed: <why>`, exit 1. Settings from the environment or `git
config` (`BRAMBLE_STORE`/`bramble.store`, default `[fd00:1a::1]:8080`; the app's name, default
the clone's directory; the bucket, default `apps`).

A file whose bytes are already in the app place the app serves now is put **without** waiting for
`safe` (finding 3).

## 4. Deploy: `bramble-deploy [<commit>]`

1. **The app place is whole**: its manifest is there, and every file it lists answers a `HEAD`
   with the SHA-256 it says (the store's `ETag`); there is a `server.js`; and no replica said
   before that it could not start it. Otherwise `not deployed: ... is not built` (or
   `incomplete: <path>`, or `did not start before: <why>`), exit 1, and nothing was written.
2. **The pointer**: what it was is kept; the new one is written (`x-bramble-wait: safe`).
3. **The wait**: every second, the replicas' records for this deploy are listed; when as many
   have loaded it as the runner has replicas (`BRAMBLE_REPLICAS`, default 2):
   `deployed apps/guestbook-a808e6340419/ commit a808e6340419: loaded by 2 replicas in 15 s`,
   exit 0. When a replica says it could not start it: the pointer is written back as it was, and
   `not deployed: apps/guestbook-2962cc7a2174/ did not start: server.js did not load:
   SyntaxError: missing } after function body (the pointer is back at
   apps/guestbook-a808e6340419/)`, exit 1. After `BRAMBLE_WAIT` (120 s) without either: `not
   deployed: ... loaded by <n> of 2 replicas in 120 s; the pointer names it`, exit 1.

**Going back** is `bramble-deploy <earlier commit>`: the earlier app place is still whole in the
store, so it is a pointer write like any other.

## 5. The script runtime: how a replica notices, and how it reloads

- **Notices**: a replica run from a pointer reads it every 2 s (`POINTER_EVERY`): one `GET` of
  about 80 bytes from its own box's store interface. When it names another app place, the replica
  also reads that app place's failure record and lists the deploy's `loaded` and `trying` records
  (two listings), every 2 s, until it changes. At rest, nothing else. (Its cost at rest,
  measured by `measure_follow`: 544,000 fuel a second a replica and 23.3 MB of memory.)
- **Reloads**: the engine holds one program per instance, so a new script is a new instance. A
  replica that is to change ends itself, as 0046's `max-requests` recycle does (it stops taking
  connections, finishes those it has, and its program returns); its box's app host says
  `replica-failed` at its next poll and starts a successor after its backoff (1 s); the successor
  reads the pointer, loads the app place, says `loaded`, and listens: 1.4 to 2.2 s from the end of
  one to its successor listening, here.
- **One after the other**: the first to change is the replica that has seen the new pointer for
  its own wait (1 to 6 s, spread by its name) when no other has said `trying`; it says `trying`
  and changes. Another changes only **4 s after** it first sees a `loaded` record of this deploy
  (`SETTLE`), so the first's successor is serving and known to the routers before the second
  goes. Without the settle (a first run), both were away at once and a request was answered
  `502`.
- **What a visitor sees meanwhile**: for a few seconds one replica serves the new app place and
  the other the old (here 5.4 s for v2: the cabin's changed at 115.6 s and served v2 from 117.4 s;
  the home one changed at 122.8 s and served v2 from 124.2 s). A visitor's router prefers its own
  place's replica (0034), so the home visitor saw v1 until 122 s, then v2 from the cabin's
  replica while its own changed, then v2 from its own. No answer was missing.
- **One replica never mixes versions**: it serves one app place for its whole life. And **a page
  is never answered by another version's script**: every answer says its app place
  (`x-version`); an HTML asset sets the cookie `bramble-place=<app place>`; a request to the
  script that carries another app place's cookie is answered `503` (`retry-after: 1`,
  `x-bramble-page-place`), so the router sends an idempotent request to the next replica, and
  when none of the page's app place is left, the page is told to load itself again (the template's
  `index.html` does `location.reload()`). Seen once in the first runs: a page of v1 whose
  `/entries` reached the only replica left, of v2: answered `503`, not v2's entries. Only pages
  set the cookie: a stylesheet an old page loads from a new replica does not move the page.
  Requests that change something should be `PUT` (idempotent, so retried on `503`; a `POST`
  answered `503` is relayed, 0018).
- **Before the first deploy** a replica run from a pointer waits for one, not listening. The app
  host gives it 30 s to be ready, then ends it and starts another (`replica-failed reason=not
  ready in time`, here at 39 s), and the reconciler may place a stand-in meanwhile: before the
  first deploy, four replicas came and went, and all four loaded v1 at 48 to 49 s. Harmless here;
  a replica with no pointer that listened and answered `503` would be calmer (not done).

## 6. A deploy that cannot work

- **Incomplete** (a file missing or other bytes than its manifest says, or no manifest): refused
  by `bramble-deploy` before it writes the pointer. A script runtime given one anyway (a pointer written
  by hand) tries for 25 s, then writes `<app place>.failed` and ends; its successor sees the
  failure and serves `apps/<app>.good` instead.
- **`server.js` does not load**: found only by a replica, since only the engine can load it (an
  engine on the laptop would be another program, another engine, and slow on the interpreter).
  Observed: the first to change (`a0-…-2-2`, home) ended at 185.6 s; its successor's `serve`
  failed at 187.2 s (`script-failed name=SyntaxError message=missing } after function body`),
  wrote `apps/guestbook-2962cc7a2174.failed`, and ended; its box's next successor, started after
  the app host's longer backoff (inferred: its second failure in a row), read the failure, served `apps/guestbook.good` (v2), and was
  ready at 193.3 s. The other replica (cabin) saw the failure record and never changed. Visitors
  were served v2 throughout, by the cabin's replica while the home one was away (7.7 s). The
  deploy read the failure at 188.9 s, wrote the pointer back, and said why: exit 1.
- **What can be checked before the pointer is written**: that the app place is whole (done), and
  that it did not fail before (done). Not that its script loads: that would need a replica of the
  app place that serves no one (a canary, which needs an apply), or the engine on the laptop.

## 7. Two sites cut apart, both deploying

The pointer is one key: after the heal, the later write wins (0033), and both sites' replicas
follow it. The app places themselves are separate keys and both survive. Recorded, not solved: a
deploy at one site during a cut can be undone by the heal, silently. (Two writers' pointers
under keys of their own, as 0043's refs, would show it; not built.)

## 8. No authentication

Anything that reaches a box's store interface can write the pointer, and so change what the app
runs (any script, sealed to the app's bucket as 0046 seals it), or write an app place. As for the
store (0013) and the Git server (0043). Met in R6 of the plan's real-boxes ladder.

## 9. When old app places are deleted: never, by these commands

An app place is a few files; this tree's guest book is 2 KB a version. Deleting one safely needs:
the set of app places in use (every app's pointer and `good` record, and every replica's
current app place, which only the replicas know), a grace period (a replica that starts reads the
pointer, then the app place: one deleted in between leaves it failing), and a delete of a prefix
(the store deletes key by key, and a listing is one page of 1,000). A later rung: a sweeper that
keeps the pointer's app place, `good`, the last N, and anything younger than a day. The replicas'
records (`loaded`, `trying`, `failed`) grow by two or three keys a deploy and need the same.

## 10. The laptop's image, and its shell

`image/laptop-deploy.toml` includes 0043's laptop (toybox 0.8.15, curl 8.11.0, Alpine's `git`
2.54.1 and its packages, pinned once, in 0043's recipe) and adds: more of toybox's commands
linked, 40 in all (`find`, `xargs`, `sed`, `cp`, `cut`, `stat`, `sha256sum`, `mktemp`,
`printenv`, `basename`, `sort`, `seq`, `wc`, ...); the two commands
at `/usr/bin`, mode 0755, added by the spike's packer extension (`[[command]]`, in
`spikes/git/pack`: the packer's `[[file]]` and `[[tree]]` are 0644, and the personality runs
nothing that is not executable); and the template at `/usr/share/bramble/template`. The image is
24,864,256 bytes (the same bytes since its pins were shared with 0043's recipe by `include`
and the template's `CLAUDE.md` renamed by `[[rename]]`: SHA-256 `0cf87d72...`).

The commands are written for this toybox (decision-worthy, since an agent will extend them):
**its `sh` has no `read` builtin and no `set --`; there is no `tr`, `env` or `expr`; `${1:-x}`
under `set -u` was taken for an unset variable; a `case` with the patterns `*[!a-z0-9-]* | ''`
matched `guestbook`; and a script started by its `#!` line was given its own path as `$1`.** So: loops
are `for` over words, sizes come from `stat -c %s`, headers from `curl -w '%header{...}'`, checks
from `grep -x`, and the first argument is dropped when it is the script's own path. (`toybox`
lists what it has: the scenario prints it at 5 s.)

## The scenario

`scenarios/tests/deploy.rs`, `build_and_deploy` (ignored: it needs `spikes/git`, `spikes/script`
and `spikes/deploy` built), in the front scenarios' world, the harness given `Sites::images` (a
commit of its own) so that every box declares `script:1`. The owner applies the runner at `n0`
at 9 s, once. On the laptop `t0`, typed: the template published to the Git server (10 s) and
cloned (25 s); built and deployed (40 s, v1); `index.html` and `server.js` changed with `sed`,
committed, pushed, built, deployed (100 s, v2); a `server.js` that does not load, committed,
pushed, built, deployed (170 s); the first commit deployed again (240 s). A visitor at each site
(`v0`, `v1`) loads the page and then its `/entries` with a cookie jar, every 1.8 s. At seed 1,
run twice with identical journals, captures and disks. Checked: three builds; three deploys taken
(v1, v2, v1 again) and the broken one refused naming `server.js did not load`; after the first
deploy every page answered `200`, every `/entries` answered by the page's own version or `503`
from a replica of another; v2 served by both replicas; v2 throughout the broken deploy; v1 after
going back.

## Measures

Seed 1; times in the run's clock (virtual), from the journal.

| what | measured |
|---|---|
| `bramble-build`, the guest book (3 files, 2.1 KB) | **3.6 s** for v1, 4.0 s for v2, about 3 s for the broken one (`time`: 3.625, 3.991 s); every put answered `safe` the first time |
| the same before finding 3 | 54 s for v2 and the broken build: five puts of bytes already safe answered `202` after the 10 s wait |
| `bramble-deploy`, first deploy (replicas waiting for a pointer) | 4.6 s in all; both replicas had loaded it within 1 s of the pointer, as the command counts |
| `bramble-deploy`, a change (v2; back to v1) | **18.7 s** and 18.6 s in all; the first replica serving the new app place **11.6 s** and 10.3 s after the command started (v2: 105.8 to 117.4 s; back: 240.0 to 250.3 s), the second 6.8 and 7.0 s later |
| a deploy whose script does not load | refused 13.5 s after it was typed (`time`), the pointer back; no visitor saw anything but v2 |
| a replica's change | its successor listening 1.4 to 2.2 s after it ended (the app host's poll and backoff) |
| following the pointer at rest (`measure_follow`: the replicas' fuel from 100 to 160 s of a run with one deploy and no visitors) | one `GET` a replica every 2 s: **544,000 fuel a second** a replica (about 1.1 million a look), against 23,000 to 114,000 in 5 to 10 s for 0042's replica at rest; 23.3 MB of memory |
| a run of the scenario (310 s of the run's clock) | 85.6 s of wall time |

The time to the first answer is mostly the waits chosen here: up to 2 s to see the pointer, 1 to
6 s for the first to change, 1 s of backoff; the second replica's 4 s settle and its own up to 2 s.
Each can be shorter; together they bound how long two versions answer side by side.

## Findings

1. **Edit in place works with one write as the moment of change.** The pointer is the only key
   rewritten; app places and records are written once each. The rule of 0046 is kept where it
   matters (what a replica reads at start) and the owner keeps the only apply.
2. **A replica that changes must not leave the app without a replica the routers know.** Its
   successor says `loaded` before it listens, and the routers learn of it later still; the
   second replica waits 4 s after that record (observed `502` without it).
3. **The store answers no new `safe` for bytes it already holds safe.** A put of `style.css`
   unchanged from the last version, waiting for `safe`, was answered `202 stored` after the full
   10 s (`n0`'s journal: `stored`, then no `safe` line, then `status=202`), five times in two
   builds. The node waits for an `Event::Safe` of the hash (`objects.rs`), and the store machine
   does not emit one for a hash already confirmed. Not changed here (an existing crate); the
   build puts such bytes without waiting. 0028's "follow" (writing the same note again until
   `safe`) may meet the same.
4. **A page and its script must come from one app place**, and the router alone cannot see to it;
   a cookie and a `503` do, with the page's help (`location.reload()`).
5. **The laptop's toybox is not a POSIX shell** (section 10): an agent writing scripts for it
   needs to be told, and the template's `CLAUDE.md` does not ask it to.

## Asks

Of wasmnet and wasmshim: none (toybox's gaps are toybox's; a fuller `sh`, or `bash` in the image,
would remove them). Of this tree: the owner's concept for children changing desired state
(section 1); a `safe` for re-put bytes (finding 3); a replica that waits for its pointer and is
ready meanwhile, or an app host that lets a replica wait; a sweeper for old app places and records.

## The template's `CLAUDE.md`

The text is `spikes/deploy/image/template/CLAUDE.md.template`; the image carries it as
`/usr/share/bramble/template/CLAUDE.md` (the recipe renames it, so that no agent working in
this tree loads it as its own).

## What a later rung must put in the laptop's image for Claude Code to run the two commands

Exactly what `image/laptop-deploy.toml` has beyond the terminal's image: Alpine's `git` and its
15 packages (pinned), toybox's `cut`, `sed`, `stat`, `sha256sum`, `mktemp`, `printenv`,
`basename`, `grep`, `head`, `date`, `sleep`, `cp`, `wc`, `cat` linked, `curl` 8.11 (for
`-w '%header{...}'`), `/etc/gitconfig` (who commits), the two commands at `/usr/bin` with mode
0755, and the template at `/usr/share/bramble/template`; and for the commands to reach the
store, the laptop on a site's LAN with an IPv6 address on the boxes' `/64` (the store listens on
IPv6 only, 0039). Claude Code itself, and what it runs on, is S6's.
