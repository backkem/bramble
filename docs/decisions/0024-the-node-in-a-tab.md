# 0024. The node in a tab: the scenarios' component bytes run in a page, and three boxes serve a page within two seconds

Status: accepted for rung O1 ("The opening-up ladder", `PLAN.md`), a spike. It answers M5's
item 1 and the note "What stands between the node and a tab". Builds on 0017 and 0018 (the app
host, Pages), 0020 (disks from wasmnet) and 0022 (the playground is the target). wasmnet is
pinned at `29a0b49`, as for 0020.

The owner accepted the recommendation on 2026-11-30: the public page opens on a live run.

## The question

Do the component bytes the scenarios use (the composed box: node, disk adapter, fabric and
wasmnet's netstack; wasmnet's switch and router; `bramble-app-pages`; the client device) run in
a browser page on wasmnet's browser simulator, and what does it cost to start three boxes there?

**Yes.** A headless Chromium run boots three composed boxes from those bytes. One box claims and
two join. A client device puts Pages' four files through a box's store interface, each `safe`.
The Deployment is applied, two replicas start as devices the boxes create through
`wasmnet:infra`, and a second client device is served the index page by a replica through a
third box's layer 7 router. No component was changed. From the moment the Worker has the
compiled modules, the first page is served after 0.5 to 2.0 s of wall time. At rest the mesh
runs 7 to 23 times faster than real time.

## What was built

```text
 host (any machine the workspace builds on)        a Linux environment with Node 24 and Chromium
 cargo run -p xtask -- web                         web/: npm ci, npm run build, npm test
   components (xtask build)                          tsc; the kit's browser modules;
   wasmnet-disk-page for wasm32-unknown-unknown      each component transpiled with the kit
   (the page simulator with wasmnet's disks)         (core modules stored once by content)
   wasmnet's binding (network.ts, codec.ts)          dist/: 13.2 MB, 3.1 MB gzipped
   and host kit, from the pinned checkout            test/run.mjs: headless Chromium
   staged into web/ (ignored paths)
```

- `xtask web` builds as `build` does, then builds `wasmnet-disk-page` in the pinned wasmnet
  checkout, as it already builds wasmnet's components, and stages five components by the key
  the page uses: `switch`, `router`, `bramble-node` (`node-bramble-node.wasm`),
  `bramble-client` and `bramble-app-pages`. It also stages their import names, so the simulator
  refuses an ungranted `wasmnet:infra` importer before instantiating it, as natively.
- `web/src/worker.ts` builds the network `scenarios/src/script.rs` builds for the pages
  scenarios (`run_with`, with the app network and the store on IPv6). It uses the same device
  names, addresses, MACs, `app.bramble-node.*` and `app.bramble-fabric.*` config, the image
  `pages:1`, and a catalog of `router` and `bramble-app-pages` for what the boxes create.
- The owner is reactive. As the harness's owner does, it types a line on a box's stdin once
  what that line waits for has been printed: `claim`, then two `invite`s once n0 is a member,
  then `join <invite>` with the text n0 printed. Each step goes in at the first 50 ms boundary
  after its condition holds.
- `web/test/run.mjs` runs four times, each in a fresh Worker on one page:
  - seed 1 with 30 s of virtual time at rest and a visit a second;
  - seed 1 again;
  - seed 2;
  - seed 1 with the captures of the page's own links off.

  It checks every step of every run, that one seed gives one journal (SHA-256 of the whole
  journal), and that another seed gives another.

## Measures

One machine: a Linux environment with 24 threads (AMD Ryzen 9 5900X), 16 GB, Chromium 154,
headless. The page is served from localhost, so download time is not in these numbers. Wall
times are from `performance.now()` in the Worker, from the moment it has the compiled modules.

Three full runs of `npm test`, eleven runs of the network, one page per `npm test`. The first
column is one `npm test` (four runs) with every mark. The second is the range over all eleven.
The last `npm test`, a clean checkout of this rung, served the first page at 768, 508, 516 and
511 ms and ran 30 s at rest in 1,404, 1,300 and 1,298 ms.

| What | One `npm test`: runs 1, 2, 3, 4 | All eleven runs |
|---|---|---|
| download and compile everything (13.0 MB of modules), to the page's `ready` | 435 ms (once per page) | 145 to 435 ms (two pages measured) |
| create the network and its 9 devices (3 boxes, 2 clients, 4 switches) | 332, 256, 255, 318 ms | 94 to 348 ms (seven runs measured) |
| n0 a member (virtual 150 ms) | 924, 846, 947, 968 ms | 267 to 968 ms (seven) |
| three members on every box (virtual 250 ms) | 1,105, 1,084, 1,255, 1,163 ms | 354 to 1,255 ms (seven) |
| the four files `safe` (virtual 300 ms) | 1,394, 1,260, 1,461, 1,438 ms | 424 to 1,461 ms (seven) |
| the first page served by a replica (virtual 850 ms) | 1,950, 1,702, 1,969, 1,778 ms | 508 to 1,969 ms |
| 30 s of virtual time at rest, a visit a second | 3,825, 3,243, -, 4,532 ms | 1,298 to 4,532 ms |

Wall times vary by a factor of four from run to run on one machine; inferred, JIT warm-up
and the host's load. The order of magnitude does not vary. At rest the tab runs 0.043 to 0.151 s
of wall time per virtual second.

The virtual times are the network's, not the owner's script: the native pages scenarios claim
at 100 ms and join at 300 ms by a fixed timeline, while here every step is taken as soon as it
can be. The visitor's first request took 22 ms of virtual time (28 ms at seed 2). Every visit
at rest was served: 31 of 31, each `200` with its bytes verified.

**Memory**, at the end of the 30 s run at seed 1:

| What | Size |
|---|---|
| a box (`n0`, `n1`, `n2`): linear memory of its component's core instances | 16.3, 15.8, 17.9 MiB |
| a Pages replica | 11.4, 11.5 MiB |
| a client device | 3.1, 2.4 MiB |
| a switch or a router | 1.1 MiB each (7 of them) |
| all 14 devices | 85.9 MiB (the peaks are the same) |
| the simulator module's own memory (journal, captures, disks, queues) | 13.2 MiB; 11.1 MiB with the captures of the page's own links off; 2.9 MiB in a run that stops at the first page, at 0.85 s |
| Chromium's largest renderer process, resident | 166 to 168 MB when ready, 293 to 343 MB peak during a run |
| every Chromium process, resident | 928 to 934 MB when ready, 1,089 to 1,147 MB peak |

Every run of seed 1 gave the same journal, in all three `npm test`s and with captures on or off: 409
entries, SHA-256 `b5af87d6786dc0d9…`. Seed 2 gave another (279 entries, to the first page).

## What changed against the native run

| | Natively (`scenarios/`) | In the tab |
|---|---|---|
| The simulator | `wasmnet-host` on wasmtime | `wasmnet-disk-page`, wasmnet's page module with `wasmnet_disk::Disks` installed by `wasmnet_web::install!`, used as wasmnet builds it. No page module of ours was needed |
| Disk quotas per box | `state` 256 MiB, `objects` 1 GiB, the network's total raised to cover every box (0020) | `state` 64 MiB, `objects` 256 MiB, inside wasmnet's default total of 1 GiB over every disk (960 MiB for three boxes). A page's disks live in the simulator's `wasm32` memory, which aborts near 4 GiB. A larger total needs a page module of our own that installs `Disks::default().total(...)`: a few lines after `wasmnet-disk-page` |
| Fuel | 4,000,000,000 per box per instant (`FUEL_PER_INSTANT`) | Not metered; the option is ignored. wasmnet's guard is 100,000 polls of one instant. No run came near it |
| Box keys | Fixed (`fixed_keys`): gossip's record written as the `state` disk's initial image, so placement is known | Drawn from the seed. Placement differs by seed: replicas on n0 and n2 at seed 1, on n1 and n2 at seed 2. The page can give a box an initial image (`disk.specs[].initial`) if a fixed placement is wanted |
| Cuts and partitions | The harness's transmit hook drops frames by MAC pair | Not available: a transmit hook is a Rust closure, and wasmnet's TypeScript binding reaches only operator events. A page pulls a cable with a `link-state` operator event, or installs a hook in a page module of its own |
| `wasmnet:infra` (routers and replicas created by the boxes, `list`, `stop`, `remove`) | wasmtime's binding | Served by the simulator through the binding, unchanged. The catalog is the page's keys |
| Captures | Written per link after a run | Kept in the simulator's memory for the whole run (below) |
| Journal | The reference | Repeatable in the tab. Not compared line by line with a native run (wasmnet: the order of work inside one instant may differ) |

## What is still missing

- **Not exercised here:**
  - the router's tunnels and two sites (decision 0019's WAN);
  - disk faults, and stopping or starting a box by operator event;
  - a cut cable, and the restored copy.

  wasmnet's own page test covers disk faults and device stops in a page. Our boxes have not
  met them there.
- **Memory that grows with a run.** The simulator's memory went from 2.9 MiB at 0.85 s to
  13.2 MiB at 30.85 s, about 0.34 MiB per virtual second. The journal is not the cause: 409
  entries. Turning off the captures of the five links the page wires took 2.1 MiB of that
  away (11.1 MiB).

  The rest is the links the boxes' fabric wires (routers to the LAN and to the segments,
  replicas), which the page cannot configure. With them comes wasmnet's frame log, which keeps
  one record per transmission even with recording off. That is inferred from wasmnet's known
  issues; it was not measured apart.

  At this rate an hour at rest is about 1 GiB inside the simulator's `wasm32` memory, beside
  the disks. A live page needs wasmnet to bound it (gap 44).
- **Pacing.** The run goes as fast as it can. A live page has to step virtual time against the
  wall clock: run to `deadline = start + (performance.now() - t0)`. At rest that costs about 4
  to 15% of one core on this machine (0.043 to 0.151 s of wall per virtual second, measured
  without pacing). A phone is slower; it has not been measured.
- **Download.** 13.2 MB on disk, 3.1 MB gzipped, of which the box is 6.9 MB of component and
  most of the core modules. Not measured over a network.
- **Browsers without JSPI** (non-Chromium) cannot run it at all (M5, item 3).
- **The page itself.** This is a harness. The playground's views (O7) and controls (O8) are
  not started.

## Recommendation: open on a live run

The public page should open on a live run in Chromium, started on load. The boxes need no
recorded run to hide their start: from compiled modules to a page served takes under two
seconds of wall time, and the steady state uses a small share of one core. A recorded run is
still needed for browsers without JSPI, and only for them.

Not chosen: **a recorded run that goes live on first touch.** It adds a player and a second
model of the page for nothing the live run cannot do. A touch would still need the live state,
which the tab can only get by running the network; replaying the same seed fast up to that
instant (30 s of virtual time in 1.3 to 4.5 s) is the same work as running it live from the
start. If a first frame must appear before the modules are downloaded and compiled, show the
page's static picture until the run's first events arrive. That is a loading state, not a
recorded run.

What the live page needs that this spike does not have: pacing to the wall clock, bounded
captures and journal, and a picture for browsers without JSPI.

## Gaps in public wasmnet

Numbered on from 43 (0023). For `docs/wasmnet-needs.md`.

44. **Bounded memory for a long run in a page.** Captures are held in memory for the whole run,
    and a link a controller wires (`wasmnet:infra` `wire`, the router's ports) takes the
    default capture options, which the embedder cannot set. The frame log keeps one record per
    transmission even with recording off. A page meant to stay open needs a network-wide
    default (record off, or a ring of the last N frames per link) that also covers controllers'
    links, and a bound on the frame log and the journal.
45. **A live mode in the binding.** `Network.run` goes as fast as it can, to quiescence or a
    deadline. A page that shows the network live wants a run paced to the wall clock, stepping
    to `now` and sleeping until the next event is due, with a speed factor. Every embedder
    will write the same loop.
46. **Cutting frames from TypeScript.** The native harness cuts boxes apart with a transmit
    hook, a Rust closure that drops frames by MAC pair. The page can only reach operator
    events, so a cut is a `link-state` on a cable. An operator event that drops frames between
    two MACs, or a hook a page module can install from a small rule, would let a page play the
    scenarios' partitions as they are.
47. **The binding and the kit as a package.** `network.ts`, `codec.ts` and
    `codelib-web-0.1.2.tgz` are copied from the pinned checkout. A published package at a
    version, or the same files in wasmnet's artifacts manifest (`wasmnet-artifacts`), would give
    another repository a pinned way to depend on them.

## For other rungs

- **O7 and O8** can build on `web/`: the Worker's network is the playground's, less the second
  site. The owner's commands are what the controls send.
- **O3 and O5**: a page cuts a site off with `link-state` on the cable or the uplink, not with
  the harness's hook. Scenarios that the page must also play should prefer cables to MAC-pair
  drops.
- **O9**: the page depends on wasmnet's TypeScript binding and its vendored host kit, copied
  from the pinned checkout by `xtask web`. The public tree needs a stated way to get them: a
  published package from wasmnet, or the same copy step.

## What to keep from the spike

Keep:

- `xtask web` (the staging);
- `web/scripts/build.mjs` and `serve.mjs`, which follow wasmnet's;
- the test's shape.

Throw away `web/src/worker.ts`'s hand-copied topology. The native harness and the page should
read one description of the network: device names, addresses and config. Otherwise the page and
the scenarios drift apart.
