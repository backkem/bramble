# 0046. An app from a place in the store: assets served, a script that reads by running again

Status: accepted for the spike of rung S2 ("The self-building ladder", `PLAN.md`: an app from a
place in the store). Builds on 0042 (codelib's engine as a replica), 0013 and 0014 (the store
over HTTP, its listing), 0017 and 0018 (the app host, Pages), 0026 (`replica-fuel`) and 0028
(the noticeboard: every write to its own key, `safe` before the answer).

## Context

0042 left a replica that runs a script given whole in its Deployment, and a finding: a script
cannot reach the network while it answers, because every call the engine makes is a synchronous
task and a synchronous task may not block. The owner wants an app to be "served assets and a JS
backend", built and deployed in plain steps: the files go under an app place in the store, and a
Deployment names the app place. This rung settles what the **script runtime** (the image
`script:1`: 0042's composed node, which reads an app place, serves its assets and runs its app
script) is given (an app place, and the bucket its app script may use), how the app script reads
and writes that bucket, and what bounds a replica. In this record "the script" is always the app
script, and "the runtime" the script runtime.

Revisions as 0042's: codelib `882f394`, wasmnet `5f75b11`. *Since: the spike pins codelib
`a68485c`, which carries the asks of 0042 that codelib could take (each request's resources
dropped, bodies written by the stream's budget). Measured on it, with the same scenarios: the
600 KB answer is served (79 million fuel, at most 47 million in one instant) where it ran out of
fuel; 300 KB costs 40 million where it cost 46; `wasi02`'s own memory stays at 1.1 MB where it
grew about 540 bytes a request; the replica's memory is unchanged (the engine's heap sizing,
which codelib's docs now describe). The tables below are the earlier engine's. Then `b48c34f`: the same sources, built in no environment (0117, section 5).* Measured on the same machine (AMD Ryzen
9 5900X, 32 GB, Windows 11), natively, with other builds running.

## First: can the script's own `fetch` reach the store? No

Time-boxed. The try was a third component (a mailbox) composed beside `wasi02` and `http`, and a
scenario that served a script reading its bucket with `fetch`; both were removed once it failed.

**Tried.** `wasi02`'s outgoing handler posts a request to `http://store/...` to a mailbox, a
component of its own that `wasi02` and the HTTP side both import (no cycle), and waits in the
host's WASI 0.2 clock a millisecond at a time, looking in the mailbox after each. A worker task
of the mailbox's, started once by `http` (an `async func`, so `http` does not wait for it), takes
the request, makes it over the netstack's sockets, and answers.

**Observed.** The worker started at 4.0 s. A visitor's request at 6.0 s made the script fetch;
`wasi02` slept in the host a millisecond at a time for 10 s (the device was polled 26,451 times in the run); the worker took the request
at 16.02 s, the instant the engine's call returned, after `wasi02` had given up at its 10 s
deadline and the script had thrown `NetworkError`. With `thread.yield` before every sleep: the
same, to the millisecond. And `http` cannot call the engine's handler without blocking itself:
wasm-tools refuses the `async` canonical option on a function type that is not `async` ("the
`async` canonical option requires an async function type").

**What stopped it, in one sentence:** in wasmtime 50, while a synchronous task waits in a host
import (WASI 0.2 `pollable.block` on the device's virtual clock), no other task of the same store
runs, so nothing in the composition can answer the engine until its call returns. That sentence
is the ask below.

## Decisions

### The model: a miss ends the run; reads between runs, writes after the last

The script reaches its bucket through `store`, a prelude every script gets, over codelib's
`host.callRaw`. `wasi02` serves those calls from what the HTTP side has read for this request:

1. `http` runs the handler. A `store.get`, `getMany` or `list` of something not read yet is a
   **store miss**: `wasi02` notes it and fails the call (code `miss`); the prelude throws
   `StoreMiss`, and the run ends (codelib answers it `500`; `http` drops that answer and the
   run's output).
2. `http` reads everything the run missed, at once, from its box's store interface over WASI 0.3
   (asynchronous, so it may wait), gives it to `wasi02`, and runs the handler again. At most 8
   runs; a request that needs more is answered `500`.
3. When a run misses nothing, its writes (`store.put`, kept by `wasi02`, and seen by later reads
   in the same run) are made by `http`, one by one, each a `PUT` with `x-bramble-wait: safe`;
   then the answer goes out, with `x-bramble-ack: safe` if every write was, else `stored`. A
   write the store refuses makes the answer `503`.
4. **One request at a time**, from its first run to its last write: what `wasi02` holds for a
   request (its reads, its misses, its writes) is that request's alone. A review found, and
   `overlapping_visitors_each_get_their_own_reads` showed, that without this two visitors on one
   replica shared the reads: eight reads sent 3 ms apart took 2 to 4 runs each where one alone
   takes 3, since a new request cleared reads an earlier one had not used yet, and with more
   overlap one would have reached the 8 runs and been answered `500`. With turns every read
   takes its 3. *Not chosen*: reads kept per request in `wasi02` (an id on every call of
   `exchange` and of the prelude): the engine answers one request at a time anyway, so turns
   cost a waiting visitor only the store reads of the one before.
5. `store.list` reads the listing page by page (0014), up to 10 pages (10,000 keys); a longer
   listing is never cut short: the request is answered `503`.

What it costs the person (or agent) writing an app: the handler **may run more than once for
one request, so it does nothing but read, compute, write through `store` and answer**; only the
last run's writes count, so a time or a random id taken before a miss is simply taken again.
Reads in a loop cost a run each; `getMany` reads a list in one. The guest book's `GET /entries`
is three runs (the listing missed, then the entries, then none); its signature is one.

**Not chosen:**
- **Declared reads** (the handler states what it reads before it runs): the author must know the
  keys before the request is read, and a listing's keys before the listing; every app would
  carry a second description of its reads, which drifts from the code.
- **0042's two-step call** (the script answers with the keys it needs, and is called again): the
  same as the model here, written by hand in every script. The prelude's miss makes it implicit.
- **Hosting the store calls in the embedder** (a host extension serving `host.call`, which may
  block): a change to every embedder, the tab's included, and the composition would no longer be
  the whole app.

### The layout of an app place

An **app place** is a bucket and a prefix (`apps/guestbook-v1/`), holding the app's files as its
repository has them: **`server.js` is the app script** (never served; an app place without one is a static
site), **every other object is an asset**. Assets are listed by the store's listing (0014, one
page: at most 1,000 keys; an app place with more is refused, and the replica does not start),
not by an index object (0017's item 4): an app place is written once and
never again (another version is another app place), so no reader can see half of an overwrite, and
the listing is what the store already keeps. The script runtime reads the whole app place when a replica
starts (at most 16 MiB of assets, each object at most the store's 1 MiB) and holds it in memory;
the replica listens, so is ready, only once it has. Assets are answered as Pages answers
(`GET`, `HEAD`; `/` and every directory to its `index.html`; `ETag` and `304`; `404.html` when
there is no script). Every other path goes to the script.

### What a Deployment says

The image is `script:1`, which every box declares (0017):
`app.bramble-fabric.image.script:1 = bramble-app-script app.bramble-app-script.listen=[::]:{port}
app.bramble-app-script.instance={replica}`. The Deployment's `env` names:

| Key | What |
|---|---|
| `app.bramble-app-script.place` | the app place: `<bucket>/<prefix>`, the prefix empty or ending in `/` |
| `app.bramble-app-script.data` | the bucket the script reads and writes; none: every read misses and is answered `500` |
| `app.bramble-app-script.max-requests` | optional; 1,000 (below); 1 to 1,000,000,000, and another value is refused (the replica does not start) |

`app.bramble-app-script.source` (0042's script in the Deployment) still works when no place is
named. Nothing watches Git or the store: to deploy is to put the files under a new place, wait
until every put is `safe`, and apply a Deployment naming it.

### Sealed

`fetch` reaches nothing (`wasi02` denies every request out); `store` reaches the `data` bucket and
nothing else (a key is not empty, has no line feed, no leading `/`, no `.` or `..` segment, at most
512 bytes; at most 64 writes of 1 MiB a run). The seal is the runtime's: the store interface's own
rule (0017) lets any replica of the box reach any bucket, so a component other than this runtime
is not sealed by it.

### Two replicas

The guest book writes every entry under a key of its own (`entries/<time>-<random>`), so the two
replicas never write the same key (0028), and answers a signature only once the store said
`safe`: the entry is on two boxes before the visitor is told it is signed.

### A script that does not return: its replica's fuel ends it

Nothing can interrupt the engine inside a call but wasmtime's fuel: the replica runs out of its
fuel per virtual instant (wasmnet's default, 50 million, in these scenarios), wasmnet ends the
device and says so (`device-crashed`, `all fuel consumed by WebAssembly`), and its box's app host
says `replica-failed` at its next poll and starts another after its backoff. **Departure from the
brief:** the replica is replaced, not kept: its successor answers the next requests (2.2 s later
here), and the router sends the requests in between to the other replica. The visitor of the
looping request gets nothing until its own timeout. A script that throws is answered `500` by
codelib, said in the journal (`script-stderr`), and the replica answers the next request.

### Memory: a replica ends itself after its requests

Until codelib keeps a warm instance flat (0042, finding 2: about 14.5 KB a request), a replica
ends itself after `max-requests` requests to its script (default 1,000: about 36 MB, against 21.6 MB at the start) plus
up to as many again, by its name (FNV-1a), and its box's app host starts another. Each end costs
that replica about 2 s out of service (the app host's poll, up to 1 s; its backoff, 1 s; the
start and reading the app place, 0.2 s); spread by name, two replicas rarely end together, and when
they did (an earlier spread, measured) the app had no replica for about 2 s. Said in the journal:
`script-recycle handled=<n> after=<n>`, then the app host's `replica-failed`.

### `replica-fuel`: not needed for assets

Assets are served from memory by `http`: a 600 KB asset cost 34.9 million fuel over its request,
at most 3.7 million in one instant (Pages crashed at 600 KB in 0026, reading it from the store in
one instant). Reading an app place with a 600 KB asset at the start: 25.8 million in one instant.

## Scenarios

`scenarios/tests/app_script.rs`, each seed twice, identical journals, captures and disks:

- *a guest book from a place* (`a_guest_book_from_a_place`): `index.html`, `style.css` and
  `server.js` put by hand under `apps/guestbook-v1/` (waiting for `safe`) at 3 s; a Deployment
  naming the app place and the bucket `guestbook` at 4 s; two replicas on two boxes, no component
  built for it. The visitor gets the page and the stylesheet (assets), `404` for `/server.js`,
  `[]` for `/entries`; signs at 7 s (`201`, `safe`); the box that answered is unplugged at 8 s;
  every one of the 22 visits from 8.5 s to 19 s is answered `200` by the other replica, with the
  entry.
- *a script that loops is stopped* (`a_script_that_loops_is_stopped`): a `GET /spin` that never
  returns. Its replica ran out of fuel in that instant (6.019 s); `replica-failed` at 7.0 s; its
  successor started at 8.0 s and was ready at 8.2 s; all 40 other visits answered `200`, by the
  other replica and the successor (the router retried the one sent to the dead replica).

## Measures

Seed 1 (`measure_place`); fuel of the whole replica device, from wasmnet's cost meter.

| What | Measured |
|---|---|
| start: reading the app place and `serve` | the guest book (3 objects, 1.9 KB): read 40 ms after the replica started; with a 600 KB asset beside it, 150 ms, 169 million fuel in the first second, peak in one instant 25.8 million. Ready 0.2 s after the start (the app host's probe) |
| a page (asset, from memory) | 0.85 million fuel; 22 ms at the visitor |
| `/entries`, no entries yet (two runs: the listing missed) | 7.9 million fuel; 8 ms of store reads; 26 ms at the visitor |
| `/entries`, one entry (three runs) | 10.3 to 11.0 million fuel, peak in one instant 3.4 million; 16 to 18 ms of store reads; 30 to 32 ms at the visitor |
| a signature (one run, one write waiting for `safe`) | 6.5 million fuel; 12 ms until `safe`; 26 ms at the visitor |
| a 600 KB asset | 34.9 million fuel, peak in one instant 3.7 million; 104 ms at the visitor |
| one run of the handler | about 2.7 million fuel (0042), so a request costs about that times its runs, plus reads |
| a replica after `max-requests` 20 (with the spread: 27) | `script-recycle` at 15.3 s, `replica-failed` 16.0 s, the next ready 17.2 s; 60 of 60 visits answered `200` meanwhile |

## Asks

- **Of wasmtime and the component model (through wasmnet, which embeds it):** while a synchronous
  task waits in a host import, let the store run its other tasks (the sentence above). With that,
  a script's `fetch` could be served inside the composition and the miss-and-run-again model
  would not be needed.
- **Of codelib:** an engine on WASI 0.3, whose `fetch` is an async import the composition can
  serve; and, from 0042, a warm instance whose memory stays flat.
- **Of wasmnet:** nothing for this rung.
- **Of our app host (a later rung):** start a replica's successor before it ends, so that a
  recycle costs no time out of service.

## For S4: an app place's layout, as a template repository's `CLAUDE.md` could say it

```markdown
## Deploying this app to Bramble

This repository is one app. Its files are copied, as they are in one commit, to a *place* in the
mesh's store, and a Deployment names the app place.

- `server.js` at the root is the backend: one `host.serve(async (request) => Response)` handler.
  It is never served. Without it, the app is a static site.
- Every other file is served as it is: `/` and every directory serve their `index.html`; a path
  no file answers goes to `server.js` (or `404.html` when there is no backend).
- The backend's only storage is `store` (its own bucket): `await store.get(key)`,
  `store.getMany(keys)`, `store.list(prefix)`, `store.put(key, text, type)`,
  `store.getJSON(key)`, `store.putJSON(key, value)`. `fetch` reaches nothing.
- The handler may run several times for one request (each first read of a key ends a run and
  the next run gets it): it only reads, computes, writes through `store` and returns. Writes are
  made after the last run, before the answer. Read many keys with `getMany`, not one by one.
- Two copies of the backend run at once: write every new thing under a key of its own (a time
  and a random id), never read-modify-write a shared key.
- Keep files at most 1 MiB each, 16 MiB together, at most 1,000 files: an app place with more
  does not start. `store.list` returns at most 10,000 keys; a longer listing answers `503`, so
  keep keys under one prefix fewer than that (or list narrower prefixes).
- An app place is never written twice. To deploy: copy the commit's files to
  `apps/<app>-<commit>/` (each put waiting for `safe`), then apply a Deployment of image
  `script:1` whose `env` sets `app.bramble-app-script.place` to `apps/<app>-<commit>/` and
  `app.bramble-app-script.data` to the app's bucket.
```

## Departures from the brief

- **A looping script's replica is replaced, not kept** (above).
- **The mailbox is gone from the spike**: what was observed with it, above, is all that is kept.
- **Changes outside the spike since 0042:** none to behaviour (0042's harness change serves here
  too). The export now leaves `spikes/` out (`xtask/src/bin/dev.rs`, a commit of its own).
