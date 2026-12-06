# 0042. A script as an app replica: codelib's engine composed as one more device

Status: accepted for the spike of rung S1 ("The self-building ladder", `PLAN.md`: a script for a
backend). The spike answers whether codelib's JavaScript engine runs as an app replica on the
fabric, and what it costs. Builds on 0015 (the app network), 0017 (the app host: replicas as
devices, images declared to a box's fabric), 0018 (the first app), 0026 (`replica-fuel`) and
0039 (a foreign component composed as one more device).

## Context

codelib (`github.com/backkem/codelib`) runs JavaScript in a sandbox: its engine is a prebuilt
component of 13,059,444 bytes (StarlingMonkey, SpiderMonkey compiled to WebAssembly, with
codelib's wrapper), `crates/codelib-guest/codelib-guest.wasm`, pinned by SHA-256. Its world
(`wit/codelib.wit`, `codelib:runtime/script`) imports codelib's `host` and WASI 0.2.12, and
exports `run`, `serve` (after which the instance stays warm) and `wasi:http/incoming-handler`. A
Bramble app replica is a device on wasmnet whose sockets are WASI 0.3, from wasmnet's netstack
composed with it. The question was what stands between the two, and whether a request reaches a
script through the layer 7 router at a cost a device can carry.

Revisions: codelib `882f394` (public `main`, engine SHA-256 `9c896322…fad593`), wasmnet
`5f75b11` (this tree's pin). Measured on one Windows 11 workstation (AMD Ryzen 9 5900X, 12 cores,
24 threads, 32 GB), natively: wasmtime 50.0.1 through `wasmnet-host`, the harness built as
`cargo test` builds it (itself unoptimised, its dependencies optimised). Two other builds ran on
the machine at the same time. In a browser tab: not measured (it needs a change in `web/`).

## The answer

**It fits as a device, with no change to wasmnet, to codelib or to any component of ours.** The
composed node, `node-bramble-app-script.wasm` (21,045,933 bytes), is wasmnet's netstack, codelib's
engine as it is published, and two components of the spike's own between them. It is declared to
a box's fabric as any image is (`app.bramble-fabric.image.script:1 = bramble-app-script
app.bramble-app-script.listen=[::]:{port} app.bramble-app-script.instance={replica}`); the script
itself travels in the Deployment's `env` (`app.bramble-app-script.source`). The app host starts
it, probes it and publishes it as any replica; the router sends it visitors.

```text
 visitor ─▶ layer 7 router ─▶ netstack ─ wasi:sockets 0.3 ─▶ http ──serve / handle──▶ engine
                                                              │                         │
                                                              └── exchange ──▶ wasi02 ◀─┘
                                       wasi:io, monotonic clock, stdio, filesystem, http, host
```

### What stands between them

- **`http`** (`spikes/script/http`, about 800 lines with its glue and tests): an app on the netstack's
  sockets, in Pages' shape (0018). It reads its settings, calls the engine's `serve` once with the
  script and `host.input` (the box's facts, `app.bramble.*`, and its own device name), listens,
  reads each request whole (head, and a body of at most 64 KiB), hands it to the engine and
  writes the answer with `content-length` and `x-instance`.
- **`wasi02`** (`spikes/script/wasi02`, about 1,050 lines, most of it the shape of `wasi:http` and
  `wasi:filesystem`): it serves the engine's WASI 0.2 imports that a wasmnet device does not get,
  or gets in a form the engine cannot be handed:
  - `wasi:io` (errors, pollables, streams), **because a body is a `wasi:io` stream and only the
    owner of the stream type can make one** whose bytes come from a socket or go to one. With it
    go every interface whose types are `wasi:io`'s: the monotonic clock (its pollables), stdin,
    stdout and stderr (its streams; kept and printed by `http` as `script-stdout` lines);
  - `wasi:filesystem`, which wasmnet links for no device: no preopens, so no descriptor exists;
  - `wasi:http/types` (requests handed in through `exchange`, answers kept for `http`) and
    `outgoing-handler` (every request out is denied: `HTTP-request-denied`);
  - codelib's `host` (`call` answers `unknown-method`; `emit` is printed).
- **The host** serves the rest of the engine's imports, as it serves every device: the wall clock,
  random and the terminal interfaces (WASI 0.2.12 imports, matched by wasmtime to its 0.2 host
  definitions); and the WASI 0.2.9 clock and `poll` that `wasi02` uses to wait for a timer
  (below).

Two components are needed, not one: the component that owns the stream and request types must
be instantiated before the engine (the engine imports them), and the one that calls the engine
after it; a component model composition has no cycles.

`http`'s Rust std imports WASI 0.2.9 stdio, and the component's own tooling merges
semver-compatible imports, so its `wasi:io@0.2.9` became the same import as the `wasi:io@0.2.12`
its `exchange` types need; `script.wac` therefore wires its 0.2.9 stdio to `wasi02` too. Nothing
else in the composition needed care: it composed and validated on the first build, and ran on
the first run.

### The rule that shapes it: a synchronous task may not block

Every call the engine makes is a WASI 0.2 call, so a synchronous task; and **a synchronous task
may not block before it returns** (the component model's rule, enforced by wasmtime 50). Observed:
`wasi02`'s first `poll` waited for a timer with WASI 0.3's `wait-until` under
`wit_bindgen::block_on`, and a script that called `setTimeout(…, 50)` crashed its replica with
`wasm trap: cannot block a synchronous task before returning`. A host import may block: waiting
in the host's WASI 0.2 `subscribe-instant(…).block()` instead, the same request was answered 50 ms
later (virtual time), and the replica lived on.

So inside a call of the engine's, **only the host can make it wait**. What follows:

1. **One request at a time per replica, and a wait holds every visitor.** `http`'s call into the
   engine is synchronous, so the whole device waits for it; a script that waits 50 ms makes every
   other visitor of that replica wait too.
2. **No network from the script while it answers.** A `fetch` would have to wait for the
   netstack, a component in the same composition, which no synchronous task may do; the host
   cannot either, since the netstack is not the host's. `wasi02` denies every request out. What a
   script needs from the store must be read by `http` (asynchronous, WASI 0.3) before or between
   calls into the engine.
3. Timers are served by the host's virtual clock, so a run with one replays like any other.

## Measures

Seeds 1 and 2 gave the same numbers everywhere (the placement is the fixed keys', 0017). Fuel is
wasm fuel of the whole replica device (netstack, `http`, `wasi02`, engine), from wasmnet's cost
meter, deterministic; wall time is not.

| What | Measured |
|---|---|
| **The start** | the device made and the script's `serve` run in the same virtual instant (4.001 s); that instant's fuel, the replica's peak until visitors come: **10.4 to 10.5 million**, a fifth of wasmnet's default 50 million per instant. Ready 210 ms after its start (the app host's probe interval, as for `http-server` in 0017). The Deployment applied to the first answer: 300 ms (visits every 100 ms; 0017's `http-server`: 250 ms with visits every 50 ms) |
| **A request alone** (a line of 6 to 43 bytes) | **2.7 to 3.2 million** fuel in the window around it (the first a replica answers is the dearest), peak in one instant 2.4 to 2.9 million; 14 to 22 ms at the visitor (links of 0.5 ms each way; the first of a replica is the slowest) |
| a request with `setTimeout(…, 50)` | 2.9 million fuel; answered 50 ms later |
| an answer of 1 KB / 100 KB / 300 KB | 2.8 / 16.3 / 45.6 million fuel; peak in one instant 2.5 / 11.7 / 30.5 million. **About 140 fuel per byte of answer** (135 from 1 to 100 KB, 147 from 100 to 300 KB) |
| an answer of 600 KB | **`all fuel consumed`**: the replica crashed at wasmnet's default 50 million per instant, the visitor got `504`, and the app host started a new one 2 s later. As Pages' 600 KB in 0026; `replica-fuel` (0026) is the remedy, or an answer spread over instants |
| requests under load (50 a second through one router, two replicas) | per request per replica: **4.8 million** fuel over the first 200, **7.6 million** later; wasmnet's `http-server` in the same run: 2.4, then 5.3 million (so the script's own share is about 2.3 million). Peak in one instant: 18.6 million (script), 2.9 million (`http-server`) |
| **wall time of a request**, through the whole path (visitor, the box's layer 7 router, the routers, the replica), natively | **3.5 to 5.2 ms** with `script:1` against 2.9 to 4.4 ms with `http-server` in the same session: the engine adds **0.5 to 0.8 ms** (the difference of runs with 400 visits and with none, fastest of three each, over 400; two sessions, the machine shared with other builds) |
| a whole 22 s run of four boxes and two script replicas, 120 visits | 0.47 to 0.51 s of wall time once the components are loaded |
| **compiling the node** (`wasmtime compile`, fastest of three) | **1.44 s** for `node-bramble-app-script.wasm` (40.7 MB compiled), against 0.19 s for Pages' node (3.9 MB). A box compiles it once per process, before its first replica; the first run of a test binary took 4.8 to 6.0 s against 0.4 to 0.9 s after, for all its components |
| **memory per replica** (linear memory, all its instances) | **21.6 MB** at start (the engine's own memory starts at 145 pages, 9.5 MB: its pre-initialised heap); then 50.1 MB after 200 requests, 63.3 after 575, 76.3 after 1,325, **98.1 MB after 2,825: about 14.5 KB a request, with no plateau**. `http-server`'s replica: 29.8, then 36.6 MB, flat. Of the growth, `wasi02` holds 1.06 MB at start and 2.42 MB after 2,500 requests (about 540 bytes a request: request and header resources the engine never drops); `http` stays at 1.06 MB; the rest is the engine's (inferred: the device's total less the parts that report themselves) |
| a replica at rest | 23,000 to 114,000 fuel in 5 to 10 s |
| **replay** | `a_script_answers_a_visitor`, seeds 1 and 2, each run twice: identical journals, captures and disks (the harness's `replay_with`) |
| in a browser tab | not measured |

## Findings

1. **The engine fits a device's fuel for small answers, not for large ones.** A start costs a
   fifth of the default instant; a request a twentieth. The answer's size dominates: about 140
   fuel per byte, through the wrapper's 4 KiB `blocking-write-and-flush` slices, each crossing
   the component boundary into `wasi02`. A replica that serves more than about 300 KB in one
   answer needs `replica-fuel`.
2. **The warm instance's memory grows without bound.** About 14.5 KB a request, and the
   resources the engine was handed are not dropped: inferred, the engine's garbage collector does
   not run, or does not finalise, in the `serve` path. A replica would need restarting after some
   hundreds of thousands of requests (4 GiB of wasm32 memory at 14.5 KB a request is about 290,000;
   a box's memory runs out sooner).
3. **A script cannot wait for the network while it answers** (above): the store must be read by
   the HTTP side. Timers work, served by the host.
4. **A request at a time.** Concurrency per replica is one; more replicas is the way to more.
5. **Replay holds.** The engine's clock, random and timers are the device's, so a run with a
   script in it replays byte for byte.

## Not chosen

- **Hosting the engine beside the fabric, by the embedder** (codelib's own host kit,
  `codelib-sandbox` with WASI 0.2 `wasi:http` from `wasmtime-wasi-http`): the engine would run in
  the embedder's wasmtime, outside the network, as a host extension. It would give the engine
  real WASI 0.2 `wasi:http` and blocking waits for free, and the script its `fetch`. It would
  cost a host extension in every embedder (natively, and in the tab through `codelib-web`, whose
  engine runs under jco with no fuel or memory limit), a new kind of endpoint the app host and
  the router know (a replica that is not a device on the app segment), and the scenarios'
  guarantees: its time and work would not be the network's virtual time and fuel, so a run would
  not replay. Not built: the device fits.
- **A smaller engine** (QuickJS, as Javy builds it, about a megabyte; not measured here): likely a smaller start and memory,
  and perhaps less fuel per byte; but it is a WASI 0.1 module (an adapter to 0.2, and the same
  synchronous rule), and scripts would be written against a different API than codelib's
  (`host.serve`, `Request`, `Response`, `fetch`). Not built.
- **`wasi02` waiting with WASI 0.3** (`block_on` of `wait-until`): traps, above.
- **The script in the image's settings** (`app.bramble-fabric.image.<image>`): those are words
  separated by spaces; the Deployment's `env` carries any text, and the app is its Deployment.

## Asked of codelib (described, not made)

1. **Memory in a warm `serve` instance** (finding 2): collect garbage between requests, or drop
   the request, its headers and its body resources as soon as the handler is done, so a replica
   that answers for days stays flat.
2. **Fewer crossings per byte of answer** (finding 1): write an answer's body in larger slices
   (`write` after `check-write`, which `wasi02` answers with 64 KiB), or whole when it is whole.
3. **An engine on WASI 0.3**, when StarlingMonkey has one: async exports and imports would let a
   script wait for the netstack (a `fetch` to the store) inside the composition.

## Asked of wasmnet

Nothing for this rung. The device host served everything the composition left to it.

## What S2 ("an app from a place in the store") can take from this

- **Settled:** the runtime is one image every box declares (`bramble-app-script`), and an app is
  its Deployment; `host.input` already carries the box's facts, `app.bramble.store` among them
  when the box has a store interface (0018); a replica starts in one instant at a fifth of the
  default fuel and replays.
- **Shaped by finding 3:** the HTTP side reads the store, not the script. At start, `http` reads
  the bucket and prefix (the script, and its assets' index) from the store over WASI 0.3, then
  calls `serve`; per request, it answers asset paths itself (Pages' logic, 0018) and hands the
  script only the rest. A script that must read the store per request needs either a two-step
  answer (the script names what it needs; `http` reads it and calls again) or the host to serve
  `host.call` (an embedder change).
- **Shaped by findings 1 and 2:** `replica-fuel` in the scenarios that serve assets over 300 KB
  through the script (or assets served by `http` itself, at Pages' cost); and a bound on a
  replica's memory, or codelib's ask 1, before a replica runs for long.

## Departures from the brief

- **One change outside the spike's directory and scenario file:** the scenarios' harness
  (`scenarios/src/script.rs`) loads the component an image names when it is not in its fixed list
  (`node-<name>.wasm`). Every existing image names one in the list, so no existing run changed.
- **The scenario is ignored** in the tree's checks, as the terminal spike's was (0039): the tree's
  build does not build the spike. `spikes/script/README.md` says how to run it.
