# 0057. A box with its app space: one description of a box, read by every host that makes one

Status: built for rung R2c ("A box with its app space", the real-boxes ladder in `PLAN.md`),
2026-12-05. The owner's five questions, at the end, are built as recommended and relayed to the
owner as assumptions. Builds on 0053 (`brambled`), 0054 (discovery), 0055 (living on it: its
section 1 and its step 1), 0051 (the host surface), 0015 to 0019 and 0026 (the app network,
the system network, sites), 0016 and 0017 (the reconciler, the app host) and 0030 (the front).
Its words are the glossary's; new: **box wiring**, **app space**.

## Context

0055 found that a `brambled` box runs the node alone: five config keys, no store interface, no
layer 7 router, no router, no replica. The owner answered it (2026-12-05), and that answer is
the reason for this record: a box is the same thing on every host, a node holding wasmnet's and
Bramble's fabric, which holds the host's components and the same app space as in the browser,
shared when the boxes are in one mesh.

Read here as: a box is a node in wasmnet's fabric, holding the host's components (its disks, its
discovery provider, its fabric adapter) and an **app space** (its app segment, its router, its
replicas, its store interface and its layer 7 router); the app spaces of a mesh's boxes are one,
joined by the app network (0015); and it is the same box in the page, in the scenarios and on
`brambled`. It was also read as meaning that the wiring is described once, not
written again in the host. Both readings are taken (question 1).

Before this record a box's wiring was written five times, each by hand:

| Writer | What it writes | Since |
|---|---|---|
| `scenarios/src/script.rs` (`run_with`: `appnet`, `apps`, `pages`, `http`, ...) | node keys, fabric keys, the app segment; **no system segment** | 0015 to 0018 |
| `scenarios/src/wan.rs` (`box_config`) | the box at a site: system segment, home router, no app space | 0019 |
| `scenarios/src/sites.rs` (`box_config`) | the box at a site with its app space, front and labels | 0026, 0030, 0031 |
| `web/src/world.ts` (`boxConfig`) and `run.ts` (`make`) | `sites.rs`'s box with fronts, in TypeScript ("the harness's `box_config`") | 0027, 0032 |
| `crates/brambled/src/fabric.rs` | `mac`, `ipv4`, `listen`, `peers`, `discovery` | 0053, 0054 |

Twenty-five keys of addresses derived from two numbers, copied with care; nothing checked that
the copies agree.

## The answer in brief

- **A box is described once, in a crate: `bramble-box`** (`crates/bramble-box`, sans-IO,
  `no_std`, no dependency; it builds for wasm32). `wiring(place, parts)` gives the box's devices
  (the node `n<i>`, its segments `a<i>` and `s<i>`, the router `r<i>` and front `f<i>` the node
  makes), the node's two cables, and the node device's whole config (netstack, node, fabric) from
  two numbers and the parts the box has. It also says which images the tree's apps are
  (`images`), which catalog names a box's config asks for (`catalog`) and which file in a
  components directory holds each (`component_file`).
- **Read by `brambled`, `sites.rs` and `wan.rs`**, with every file the scenarios write
  byte-identical to before (section 5). `script.rs`'s older app network keeps its own wiring
  (section 4.1); the page is to be checked against the crate's golden vectors (section 4.2).
- **A `brambled` box is now the box at a site, with its app space**: its node with the store
  interface and the layer 7 router, its system interface and segment, its app segment; its router
  and replicas made by the node through `bramble-fabric`. No front (R8), no home router.
- **Images are resolved from the box's own components directory**: the tree's images (`pages:1`,
  `pages-nocache:1`, `board:1`) and any `--image`, each component read when the box starts (so a
  later build changes nothing a running box starts) and compiled on first use.
- **Three boxes on this machine**: Pages applied through one box's console runs on two; one is
  killed and the third stands in 45 s later, all of it gossip's and the reconciler's bounds
  (section 5). A process at rest: 87 to 88 MB and 0.5 to 0.9 % of a core; a replica about 13 MB
  more.
- **The host wires what the description lists**: 114 lines more, the resolver and the
  devices the description lists; the twenty-five keys left it (section 6).
- **The controller component** that 0053, section 3 anticipated is the next step, not this one:
  it would run this crate's `wiring` inside the fabric, so that the page runs the same bytes too
  (section 4.2, question 2).

## 1. What a box is made of

```text
            the box's LAN (a site's switch; on brambled, the box's own switch)
  ───────────┬──────────────────────────────┬──────────────────────────── ...
             │ port 0                       │ port 0 (made by the node, through bramble-fabric)
  node n<i> ─┤ 10.0.0.<h>, fd00:1a::<h>      router r<i>  fd00:1a::1:<h> (transit)
             │ port 1: fd62:7261:6d00::<i+1>  │ port 1            │ port 2: fe80::1
             └──────── system segment s<i> ───┼───────────────────┘
                                              │
                           app segment a<i> ──┴── replicas a<i>-<name>, made by the node
```

The host makes four things: the node device, its two segments (switches of 16 and 2 ports) and
the node's two cables. The node makes the rest: its router once it knows its app subnet, its
replicas as its app host starts them, its front while it holds its site's. A box's parts,
`bramble_box::Parts`, decide which keys it has:

| Part | Keys | Who has it |
|---|---|---|
| always | `mac`, `ipv4`, `ipv6`, `ipv6-gateway`, `port1.mac`, `port1.ipv6`, `routes`; `listen`, `net-transit`, `system`; fabric `router`, `uplink`, `segment`, `system`, `mac`, `latency` | every box |
| `store` | `http` `[::]:8080` | sites, `brambled`; `wan`'s box 0 when asked |
| `apps` (the app space) | `apps-store`, `ingress`; fabric `replica-fuel`, `image.*`; `routes` widened to `fd00::/8` (decision 0026) | sites, the page, `brambled` |
| `home_router` | fabric `ipv4` `10.0.0.<200+h>/24`, `ipv4-gateway` `10.0.0.254` (the router's tunnels) | sites, `wan`, the page |
| `front` | `front` `10.0.0.<h>:80`; fabric `front`, `front-uplink` | sites with fronts, the page |
| `site`, `reach` | `site`; `outer` or `contact` | sites, `wan`, the page |
| `discovery`, `peers` | `discovery=mdns`; `peers` | `brambled` |

A host may add keys of the node's own after the description (the sites scenarios' per-box
`low-power`, decision 0031). `crates/bramble-box/tests/vectors/` holds two boxes as `key=value`
lines: `brambled --box 2`, and the second box at the home site with a front, as the page makes
it.

## 2. The address plan from `--box N`

Two numbers make every address (the crate's docs): the box's **index** `i` (names, MACs and the
system address, from `i + 1`) and its **host number** `h` on its LAN. All `brambled` boxes are
on one virtual LAN (the frame tunnels and the hello make it one), so `--box N` gives index
`N - 1` and host `N`:

| `--box N` | |
|---|---|
| node | `n<N-1>`, MAC `02:00:00:00:00:<N>`, `10.0.0.<N>/24`, `fd00:1a::<N>/64`, gateway `fd00:1a::1:<N>` |
| system interface | MAC `02:00:00:00:01:<N>`, `fd62:7261:6d00::<N>/128`, the unique local range through `fe80::1` |
| router (the node makes it) | `r<N-1>`, base MAC `02:00:00:02:<N>:00`, transit `fd00:1a::1:<N>/64`, on the box switch's port 1 |
| segments | `a<N-1>` (16 ports), `s<N-1>` (2 ports) |
| store interface, layer 7 router | `[::]:8080`, `0.0.0.0:80`; replicas told `[fd00:1a::<N>]:8080` |
| replicas | `a<N-1>-<replica>`, addresses in the box's app subnet (from the mesh id and the node id, 0015) |

The box's own switch `sw` gains a port: the node on 0, the router on 1, the edge ports from 2.
Two boxes on one LAN must still not share a number (0053, question 4), and the system address is
still derived from it, not drawn at install as the glossary says a real host's should be: both
leave the host with the controller (question 2).

## 3. Images, resolved from the box's own components

A replica's image names a component of the fabric's catalog (`bramble-fabric`): the scenarios
fill the catalog in memory; `brambled` had none. Now (`crates/brambled/src/fabric.rs`):

- **Which names**: those the box's config asks for, `bramble_box::catalog(config)`: the router
  (`app.bramble-fabric.component`, `router` by default), the front's if the box may hold one,
  and the first word of every image. Any other name is refused.
- **Which file**: `bramble_box::component_file(name)`: `router` and `switch` are wasmnet's
  (`router.wasm`, `switch.wasm`), any other name a composed node, `node-<name>.wasm`, as `cargo
  run -p xtask -- build` writes them. A name is 1 to 64 of `a`-`z`, `0`-`9`, `-`, so it never
  leaves the directory.
- **When**: every file is read when the box starts, and the host says what it read (`host ready
  ... components=router=757783,bramble-app-noticeboard=1671749,bramble-app-pages=1626155`; `none`
  for a file not there). It is compiled when a device first needs it, and kept: the router 114 ms,
  Pages 206 ms on this machine (`host compiled component=... ms=...`). So a build that rewrites
  `target/components/` later changes nothing a running box starts (0055, section 4); a restarted
  box reads the directory again.
- **Checked how**: by the name rule; by wasmtime, which validates a component when it compiles
  it; and by the linker, which refuses a component whose imports the box does not serve. A failure
  refuses that one device's start (the node says `replica-failed`), never the box. Not checked:
  which bytes they are. A digest per image is S10's (images by hash); until then the sizes are
  said, and the directory is the owner's.
- **Which images**: the tree's apps (`bramble_box::images`: `pages:1`, `pages-nocache:1`,
  `board:1`), the same the scenarios declare, and any number of `--image <image>=<value>` (a
  spike's script runtime, `script:1`, 0047).

The node's disks are now served to the node device only. Before, every device of the network was
given them, which with only the node and inert devices did not matter; a replica that imported a
disk now fails to start instead of reaching the box's state.

## 4. Who reads the description

- **`brambled`** (`fabric.rs`): `wiring` for `--box N`, the tree's images and `--image`.
- **`scenarios/src/sites.rs` and `wan.rs`**: their `box_config` is `wiring` plus the few keys
  of their own (`sites`: the per-box node keys); `wan::system_address` and `script.rs`'s image
  lists come from the crate.

### 4.1 What `script.rs`'s app network keeps of its own

`script.rs` (`run_with`) builds the boxes of most scenarios: `node`, `state`, `objects` and
`http` (a node with at most a store interface), and with `Extras::appnet` the app network's
(`appnet`, `apps`, `pages`, `fabric`'s measures). It still writes, for box `i`: `mac`, `ipv4`
`10.0.0.<i+1>`, `listen`, `peers` (from the scenario's topology); `http` on IPv4 or IPv6; and
with the app network `ipv6` `fd00:1a::<i+1>`, `ipv6-gateway`, `ingress`, `net-transit`,
`apps-store`, the fabric's `router`, `uplink` (`sw`, first free port), `segment`, `mac`,
`latency` and images, and makes the app segment `a<i>` itself. Those boxes are older than the
system network (0019): **no system interface, no system segment, no `system` key, no `routes`,
no replica fuel, no router IPv4**; index and host number are the same. `lan.rs`'s boxes (0054)
are a bare node with discovery.

Moving them onto the description takes a rung of the scenarios' own:

- a choice for the boxes without an app network (`node`, `state`, `objects`, `http`, `lan`):
  either a bare shape in the crate (no fabric keys, no `net-transit`), or every scenario box made
  a full box, which adds a router and two switches to each and changes every capture;
- the app network's boxes made full boxes: the node gains its system interface and its routes,
  and links to members' system addresses (seen on `brambled`), so the frames of every app
  scenario change; each changed journal and capture compared and the differences explained, as
  0053 and 0054 did; the `apps` scenarios' cross-level check against `bramble-sim` re-read, and
  the `pages` checks that name the cables a page view crosses re-read;
- nothing in the node changes. Not done here: it changes the frames of scenarios this rung has no
  finding about.

### 4.2 The page

A Rust crate cannot be read by TypeScript. Three ways, in order of cost:

- **(a) Golden vectors.** The page's checks compare `boxConfig` with
  `crates/bramble-box/tests/vectors/site-home-host-2.txt`, which is the page's box (the page
  declares `board:1` only and cables its front to the LAN without a port; a vector for exactly its
  parts is one more entry in `tests/vectors.rs`). Drift is caught; the page still writes the keys.
- **(b) The crate built to wasm32**, called from the page through a small export. It has no
  dependency and no I/O, so it builds; but it needs its own glue and a build step, and the page
  would still make the devices itself.
- **(c) The controller component** (0053, section 3): a component that makes the node and wires it
  through `wasmnet:infra`, as `bramble-fabric` makes the router and replicas, calling this crate's
  `wiring`. The host makes the controller and its edge ports only. The page runs it as it runs
  every component: the same bytes on every host, the address plan out of every host.

**Recommended: (a) now, by the pair that next works in `web/`; (c) as the end state, a rung of its
own after R4** (question 2). (b) is not recommended: work that (c) replaces. Nothing here is
thrown away by (c): the controller would call `wiring`. (c) is not done now because it changes how
every scenario builds a box (devices made by an in-world controller instead of the harness: other
journal records, another device order), the disks' options would travel through infra specs, and
the address plan's source (a number drawn at install, or found on the LAN) is a question of its
own.

## 5. The checks

`cargo test -p bramble-box`: the laws (two boxes of different indexes and host numbers share no
name, MAC or address; every key belongs to the netstack, the node or its fabric, and a part a box
lacks leaves no key of it; a component's file never leaves its directory), a few examples, and the
golden vectors.

**Three `brambled` boxes with their app space** (`crates/brambled/tests/apps.rs`, `cargo test -p
brambled --test apps`, about 50 s): three processes, each tunnelled to the other two; box 1
claims, boxes 2 and 3 join. The owner's `app-apply` of Pages (two replicas of `pages:1`) through
box 1's console; two boxes say `replica-ready` 0.75 to 1.0 s after the apply (the first replica
on a box compiling Pages). One of them is killed, and the third stands in:

| After the kill (one run) | | Whose bound |
|---|---|---|
| the third box says the killed box `down` | 15.0 s | gossip's: `down` 15 s after a member was last heard of (`bramble-gossip`'s `Config::down`; heartbeats every second) |
| it says `app-stand-in` | 45.2 s | the reconciler's: a placed box seen `down` for the stand-in interval, 30 s (`bramble_apps::Config::stand_in`), the same in every scenario |
| its replica is `replica-ready` | 45.2 s | the app host's: the replica made and answering (`after-ms=200`), Pages compiled for the first time on that box, 206 ms |

None of the 45 s is the host's: the paced loop runs the node's timers on the wall clock, and the
only host cost in the path is the first compile of Pages on that box, a fifth of a second. The
same sequence in the `apps` scenarios takes the same bounds in virtual time.

Seen on the way, and harmless: a node dials a member's system address before its router has a
route to it, and is told `net-unreachable` by its own router until the route comes (a fraction of
a second after the member's network record).

**The scenarios read the description and run as before.** `cargo test -p bramble-scenarios` (73
passed, 29 ignored, the same counts as on `main`) with `target/scenarios` emptied first, on
`main` at `2914b4d` and on this branch at `d6e3f7c`: 2,298 files each, every one byte-identical by
SHA-256, journals and captures alike. The harness was not changed after `d6e3f7c`. The sites and
wan boxes' configs are the same keys and values as before; the description changed no frame.

**A box at rest** (`cargo test --release -p brambled --test apps -- --ignored --nocapture
measure_at_rest`, about 2.5 min): the three boxes of the check, a minute at rest with nothing
applied, then a minute with Pages applied; each process's working set and processor time from the
operating system (`Get-Process`, 15.6 ms resolution). One run; no other build of this pair's ran
meanwhile (other pairs' work on the machine was not looked at):

| Per box, a minute at rest | working set | processor | share of a core |
|---|---|---|---|
| nothing applied (boxes 1, 2, 3) | 88, 87, 87 MB | 297, 344, 516 ms | 0.5 to 0.9 % |
| Pages applied: the box without a replica | 88 MB | 641 ms | 1.1 % |
| Pages applied: a box with one replica (two boxes) | 101, 101 MB | 531, 828 ms | 0.9 to 1.4 % |

- **Memory.** A Pages replica adds about 13 MB to its process (0042 measured a script replica at
  21.6 MB in the simulator; Pages holds no engine). 0051 and 0053 gave the node's own memory (6
  MB), not a process's working set (wasmtime, the compiled node, router and Pages, the three
  components' bytes read at start, about 4 MB); there is no figure on `main` to set beside 88 MB.
- **Processor, against 0051's 0.1 to 0.3 %.** 0051 measured two ways of waiting: 0.1 to 0.3 % of a
  core with the channel's own timeout, and 0.7 to 0.8 % with a sleeping thread per wait, which is
  what `brambled` does since 0053 (a timer accurate to about a millisecond instead of up to 16 ms
  late on Windows). 0054 measured `brambled` boxes at 0.23 to 0.99 %. The boxes here, 0.5 to 0.9
  % with nothing applied, are in the sleeping thread's range: **that choice explains the
  difference from 0.1 to 0.3 %**. The boxes do more than 0051's: three boxes, each with two
  peers; a router, two segments and discovery per box; replicas' readiness checks. The loop's
  steps show it (about 34 a second over the two minutes, against about 13 in 0051 and 16 in
  0054), but this one run at this resolution does not separate what those steps cost from the
  sleeping thread's.
- Each process's `host stats` after the two minutes: about 4,600 loop steps, 1,450 frames each
  way, `send-failed=0`.

**Parking note.** `brambled`'s `lan` check (decision 0054) fails now and then on `main` too,
waiting for an unclaimed box to hear a claimed box's new advert; it is R3's, and was handed to it
with its diagnosis.

## 6. The host, counted

Lines of Rust without comments, blank lines and tests, as 0053 counted them (`crates/brambled/src`):
947 in 0053, 1,141 on `main` at `2914b4d` (R3's hello and flags), **1,255** now. By 0051's nine
items, against 0053's table:

| # | Item | In 0053 | Now | What changed |
|---|---|---|---|---|
| 1 | A clock | about 70 | about 70 | nothing |
| 2 | Random bytes | 4 | 4 | nothing |
| 3 | The real network | about 95 | about 220 | R3's hello (0054), not this rung |
| 4 | Bytes kept in files | 287 | 291 | the disks served to the node device only |
| 5 | The components | 20 | about 70 | the resolver: the names the config asks for, files read at start, compiled on first use, refused otherwise |
| 6 | The box | about 45 | about 90 | the config keys left the host (they are `bramble-box`'s); it makes what `wiring` lists: two segments, the node's cables, a port for the router |
| 7 | Records bounded | 11 | 11 | nothing |
| 8 | The owner's console and the process | about 290 | about 330 | R3's `--hello` and `--lan` (about 25); here `--image`, the components read said on `host ready`, the resolver's lines on the console (about 15) |
| 9 | Measures | about 25 | about 25 | nothing |

0053's rows add up to about 850 of its 947 lines; the rest is plumbing it gave no row, and so
here. This rung's share is the 114 lines between `main` and now: items 4, 5, 6 and 8.

The host reads no byte of a frame or a file and no word of a line it routes, as before; it now
also writes no address or name of the box: those are the crate's. The host names only its own
switch (`sw`) and edge ports. Items 5 and 6 are what the controller component (4.2, (c)) would
take out of the host: it would load and wire the box inside the fabric, leaving the host its
edge ports and the files a component asks for.

## Not chosen

- **The controller component now**: the honest end state, but it changes every scenario's
  construction and the page's at once (section 4.2).
- **`brambled` writing the sites' keys itself** (0055's step 1 as first proposed, "about as many
  lines as 0053 section 3's 15"): a fifth copy of the same twenty-five keys.
- **A data file of templates** (`10.0.0.{h}`, read by every host): a small template language,
  interpreted by each host; the arithmetic would still be each host's.
- **Every `script.rs` scenario on the full box now**: frames change in every app scenario for no
  finding of this rung (section 4.1).
- **Compiling every image's component at start**: more time to start and the memory of components
  no replica runs; compiled on first use instead, read at start.
- **Loading from the directory at each replica's start**: a build would change what a running box
  starts next.

## The owner's questions (built as recommended; relayed to the owner as assumptions)

1. **The reading.** Assumed: both the owner's (the same box on every host, its app space shared in
   a mesh) and the orchestrator's (the wiring described once).
2. **The crate now, the controller later.** Assumed: `bramble-box` now, read by `brambled` and
   the sites and wan harnesses; the controller component as its own rung, after R4, running the
   same crate inside the fabric and bringing the page and the address plan with it.
3. **A `brambled` box is the box at a site** (system segment, app space; no home router, no front
   until R8). Assumed: it is the page's box less what a LAN of one machine lacks.
4. **Images**: assumed: the tree's three on every box, `--image` for more, read from
   `--components` at start, compiled on first use, no digest until S10.
5. **The page**: assumed: the pair that next works in `web/` checks `boxConfig` against the
   golden vectors (way (a)); the orchestrator schedules it.
