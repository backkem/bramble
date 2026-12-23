# What Bramble needs from wasmnet

One ranked list, drawn from the gaps recorded in `docs/decisions/` while building on the public
library. Written 2026-11-22 against wasmnet at revision `f9040d8`.

**Status, 2026-11-25.** wasmnet answered this list at revision `16b98ce`, which this tree now
depends on. wasmnet reports all of it served except items 26, 34 and 35; item 15
(pause and resume) is an operator event only, not a verb of `wasmnet:infra`. Tunnels (3b) can
be keyed and run over either outer family. What Bramble has checked itself is that it builds
and that every scenario passes at that revision; it does not use the new features yet, so
the "Today" columns below still describe this tree. New asks, from the move:

- **A disk for a device, served by the library on both backends.** A box's keyed store and
  object disk are host extensions here (`scenarios/src/disk.rs`), and host extensions are not
  served in a page, so a node cannot run in a tab without a second implementation of its disks.
- **Fuel, or another cost measure, in a page.** A page meters nothing, so a runaway replica is
  bounded by its memory limit only.

**2026-11-26, decision 0020: the disk ask is met.** This tree depends on wasmnet at `29a0b49`,
and a box's two disks are wasmnet's (`wasmnet-disk`), served to the node by a component of ours
(`components/bramble-disk`) that keeps the node's own storage contracts. `scenarios/src/disk.rs`
serves nothing any more: no host extension of Bramble's own remains. The move also meets item 19
for disks (a wipe or a rot is an operator event at its instant) and item 28 (`wasmnet-host`
re-exports wasmtime, so this tree pins none), and gives the first crash inside a disk call
(item 18, for disks; `DeviceOptions::crash_alone` contains it). The SYN past a full backlog is
dropped now (item 34) and captures name what a link's ports carry (item 35); no scenario's
numbers moved. What was awkward or missing (0020, gaps 37 to 40):

- **A disk fault by device name**: `Op::extension_at` takes a `DeviceId` where the other device
  ops take a name.
- **Disarming a fault, and a crash at a device's next write to any disk**: an armed `crash-at`
  cannot be taken back, and it is armed on one disk, while `bramble-sim`'s crash during a write
  is at the next write of any kind.
- **`disk.md` on `crash_alone`**: a `crash-at` on a device the embedder made fails the whole
  network unless the device crashes alone; only `DeviceOptions`' docs say so.
- **Choosing the quota total natively**: the default total (1 GiB over every disk) is below one
  box of two ordinary disks, and the refusal comes when the device is made. A line in the docs.

Still open from the last list: fuel, or another cost measure, in a page.

**2026-11-25, decision 0019.** Bramble now uses item 1 (routes by `routes-replace` through
`devices.control`), item 3 (tunnel ports, address translation and port forwards in the router)
and item 8 (`changes.wait-any` and `events.read` for the router's tunnel events), and item 12
(a second netstack port, the node's system interface). One gap was found and is not needed:

- **An address on a running netstack** (0019, gap 36): a netstack takes its addresses from its
  config when the device is created, and nothing composed with it can add one later. Not needed
  by Bramble after the address decision of 0019 (a box's system address is assigned by its host
  when the box is made); still absent.

**2026-11-30, decision 0023** (a design, read against `29a0b49`, nothing run). A site's front, a
device that holds a service address and a LAN name and moves between boxes, uses what is there:
the netstack's `mac` and one-shot mDNS for `.local` names, the switch's MAC moves, `mdns-responder`,
and `wasmnet:infra` devices cabled to the LAN. Item 36 is met upstream (`wasmnet-app-kit`'s
`mdns::Browser` and the `service-browse` app), not yet used here. Item 9 matters more: a front whose
node crashed alone keeps answering for the shared MAC (0023, gap 42). New (gaps 41 and 43):

- **A responder for several names**: `mdns-responder` claims one host name per instance, so a
  front for several apps needs a `hostnames` list, or a responder of Bramble's own.
- **A gratuitous ARP updating a neighbour entry**: smoltcp takes ARP only for its own addresses
  and keeps an entry 60 s unchecked. Not needed while the front's MAC moves with its address; needed
  to simulate a front with each box's own MAC.

The real-host list below gains a frame-level edge with a second MAC, and multicast across it.

**2026-12-01, decision 0027 finding 3** (read against `29a0b49`, reproduced natively and in a
page). The playground's clock stopped at 123 s because each box dialled its own address, a
mistake of Bramble's page, now fixed. What it exposed in the netstack (`components/netstack`)
is wasmnet's, on both backends:

- **A TCP orphan that cannot finish keeps the netstack awake every microsecond.** A connection
  to the netstack's own unicast address never leaves: there is no unicast loopback, and no one
  answers ARP for that address. When the socket is dropped it becomes an orphan; at
  `ORPHAN_LIMIT_NS` (120 s) `TcpSockets::after_poll` aborts it and keeps it, with its old
  `since`. The abort's RST waits for the same neighbour, so smoltcp keeps the socket's tuple,
  `finished` never holds, and `TcpSockets::next_deadline` stays at `since + ORPHAN_LIMIT_NS`,
  in the past. `Stack::next_wakeup` answers a past deadline with `now + STALE_GUARD_NS` (1 µs),
  and the driver arms that timer on every pass, for ever. Natively a lone box that dials its own
  address goes from 4,303 polls at 122.9 s to 34,318 at 123.01 s and 304,321 at 123.1 s (508
  at both without the dial); in a page the simulator moves about 1 µs per step and stops
  keeping time. Smallest reproduction: one netstack, a TCP `connect` to its own address, the
  socket dropped, run past 120 s. Asks, any of which ends it: when the limit passes, remove the
  smoltcp socket (count it aborted) instead of keeping it until the RST is out; or leave an
  aborted orphan out of `next_deadline`; and let `next_wakeup` back off, or count, when the
  same stale deadline comes back pass after pass, so a missed case shows as a counter rather
  than a stopped clock. Separately, deliver unicast to the netstack's own addresses by loopback,
  as an OS does, so a connection to oneself connects.

**2026-12-01, decision 0030** (the front built and run against `29a0b49`). Used as they are: the
netstack's `mac` and `ipv4` for a device of a controller's, its one-shot mDNS for `.local` names
(the visitor), `wasmnet:sockets-ext/multicast` and `wasmnet:link/log` through
`wasmnet-app-kit`, `wasmnet-wire`'s DNS codec, the switch moving a MAC between fronts that hold it
in turn, a cable to the first free port of a switch, `changes.wait-any` and `events.read` on the
front's events, and `mdns-responder` as a host that already holds a name. Gap 41 (several names)
is met on Bramble's side: the front has a responder of its own. Gap 42 stands; the scenarios stop
a box's front with it. New (0030, finding 4):

- **A netstack that takes a changed config while it runs** (`wasmnet:reconfigure`): the front's
  netstack has no such export, so a changed set of LAN names recreates the front device, cutting
  the connections it relays and taking its names away for about a second. Either the netstack
  takes changes of keys it does not own (the apps' `app.*` keys) in place and passes them to the
  apps composed with it, or an app composed with a netstack can export `reconfigure` itself.

**2026-12-01, decision 0032** (the front and the noticeboard in a tab, against `29a0b49`). The
browser binding ran all of 0030's pieces unchanged: a controller's front device on a page's LAN
switch, mDNS between a visitor's netstack and the front, the MAC moving between fronts, and
`ip-name-lookup` in the client. New, and small:

- **A device a controller makes while the operator holds its parent's cable out comes up
  cabled.** The page models a box's network cable as every link from the box's devices to its
  place's switch; a front the box makes while that cable is out gets a fresh live link, which the
  page can only take down at the end of the step it sees it in (50 ms of the boxes' time at most).
  The binding also cannot say whether a link is up (`links()` gives names only). Asks, either of
  which ends it: a link's state readable by the binding, and an operator "unplug" of a device
  that the devices it makes inherit (their cables made down until it is plugged back), as gap 42
  asks for stopping.
- **A stopped device's instance can still run in a page, and reach its next life** (0032,
  findings 7 and 8; found 2026-12-02 in its section "The restart fault found"). In a page, a box started again after a stop
  faulted in its first instant (`disk: wasmnet:keyvalue-ext/ordered@0.1.0#write: no bucket 0`),
  every time it started in the instant a line was typed to it. Mechanism, from the pinned source
  and a traced run: the binding's stdin read waits on a resolver kept by device index
  (`web/src/network.ts`, `stdinWaiters`), and `js_release` forgets the instance but not the
  resolver. The first line typed to the device before its new instance reads stdin wakes the
  stopped instance, which takes the line, handles it, and calls the device's current disk server
  by index with its own bucket handles (`runtime.rs` `import`, `import_drop`: no generation is
  checked, though `DeviceState` has one). Had the new instance opened its disks first, the write
  would land in its disk silently. Smallest reproduction: any device whose guest has a stdin read
  pending, stopped, started again, with a line typed to it in the start's instant and a disk call
  in its handling. Not on wasmtime (the store is dropped). Bramble today: the page types nothing
  to a box started again until it says `booted` (`web/src/run.ts`, `booting`). Ask: on release,
  drop the device's pending stdin read (and anything else kept by device index), and serve a
  device's imports, drops and output only from its current instance (the generation the registry
  already keeps), so a stopped instance can never reach the next one.
- **A free switch port is the operator's guess.** A front takes the first free port of its LAN
  switch, so a box the page adds later must find free ports by reading every link's name. A
  binding call that names a switch's free ports (or cables to the next free one, as the fabric's
  front does) would replace that.

Each item says what is missing, what Bramble does today instead, and what to ask for. The
"Source" column names the decision record and its gap number, where the detail and the evidence
are.

## The five that matter most

| # | Need | What it blocks |
|---|---|---|
| 1 | Change a router's routes while it runs | Every route change recreates the box's router today. Tunnels between sites will change routes far more often than boxes join. |
| 2 | `wasmnet:infra` usable in a multi-site network | The app network and the app host cannot be simulated across two sites at all. |
| 3 | An address-translation device, and a tunnel between two fabrics | Boxes at different sites: the next rung has nothing to stand on. |
| 4 | Create a device from component bytes, not only a catalog name | *Met at the pinned revision (decision 0070):* `wasmnet:infra/components`, used from S10 on. |
| 5 | Links with a rate, loss and jitter | Virtual time says nothing about moving real bytes, so the store cannot be judged for speed. |

## 1. Blocks the next rungs

| # | Need | Today | Ask | Source |
|---|---|---|---|---|
| 1 | **Router routes at run time.** The router reads its routes once and has no control interface. | The box's router is recreated through `wasmnet:infra` on every route change. Frames in flight are lost, neighbours forgotten, links renamed and captures split. | A control export on the router (`add-route`, `remove-route`), reachable as a `Control` op and as a `control` verb in `wasmnet:infra` on a device the caller owns. | 0015, gap 18 |
| 2 | **`wasmnet:infra` in multi-site networks.** Every mutation is denied once a network has a remote device. | Splits are simulated as a partition on one site. | Allow mutations of devices on the caller's own site. | 0015, gap 22; 0017, gap 31 |
| 3a | **An address-translation device.** There is none in the public library. | Not attempted. | A NAT device (or the router with a NAT mode), with the usual mapping and filtering behaviours selectable, so that hole punching can be tested against each. | 0015, "Toward other sites" |
| 3b | **A tunnel between two fabrics.** `wan-port` bridges two segments at layer 2, and site sync runs one network in lockstep; neither is a box-to-box tunnel over UDP or WebRTC. | Not attempted. | A carrier device for packets between two fabrics, whose outer traffic is ordinary UDP on the simulated network, so it can cross the NAT devices. | 0015, "Toward other sites" |
| 4 | **A device from bytes.** *Met at the pinned revision* (`ac5ac23`): `wasmnet:infra/components` (0.1.2) `supply`, `release` and `list`; a spec's `component` may be `sha256:<hex>`, made from the caller's own bytes; the grant `DeviceOptions::infra_supply(SupplyLimits)` (16 MiB a component, 8, 64 MiB by default); the embedder's judge `Network::set_supply_admission` (`ImportPolicy::devices()` admits what an ordinary device imports); compiled once per digest through the runtime, with its compile cache; journalled `infra-supply {digest, size}`, `infra-release {digest}`, `component-dropped`, never the bytes. | Images by reference from the store (decision 0070). | Left: a way for a controller to ask whether it is granted `supply` (the node asks by `release` of a digest nobody holds, which is `denied` without the grant); a tab ran a supplied component only if its page was built with it translated, met in the page by translating there (0071; asks 72 and 73). | 0017, gap 26; 0070 |
| 5a | **A rate on links.** A link has latency and an MTU; a frame of any size crosses in the same virtual time. | Virtual times count round trips only. Queue behaviour under load is tested on an in-memory network of our own. | Bandwidth per link: a serialisation delay per byte and a bounded transmit queue with drops. | 0010, gap 8 |
| 5b | **Seeded loss and jitter on links.** | The scenario harness drops frames in the transmit hook. | Loss and jitter per link, seeded. | `PLAN.md` |
| 6 | **Wire and unwire a cable, and change a running device, through `wasmnet:infra`.** Both are recreations. | Recreation. | `wire`, `unwire` and an in-place config change as verbs. | 0015, gap 23 |

## 2. Makes the platform honest for apps

| # | Need | Today | Ask | Source |
|---|---|---|---|---|
| 7 | **Arguments and environment for a device.** Every device's WASI context has neither. | A Deployment's `env` becomes `wasi:config` keys, with wasmnet's `app.<name>.` prefix showing through; `args` are refused. | `args` and `env` in a device spec and in `DeviceConfig`. | 0017, gap 25 |
| 8 | **A change feed that wakes a controller.** `watch` is a feed to poll. | The app host polls once a second while a box has replicas, so a crash is seen up to a second late. | A pollable or a stream that is ready when a device the caller owns changes phase. | 0017, gap 27 |
| 9 | **Owned devices stop with their owner.** A box that is stopped leaves its replicas running. | The app host removes leftovers at boot. | An option to stop or remove a controller's devices with it, as a power cut does. | 0017, gap 29; 0023, gap 42 |
| 10 | **Limits per controller and per device.** Fuel is the only quota. | The app host bounds itself (8 replicas); a replica that does not bound its memory is not stopped by anything. | A limit of devices per controller, and memory per device, in the spec. | 0017, gap 30; 0018, gap 33 |
| 11 | **A device's last lines, for its controller.** They are in the journal only. | `app-status` cannot show why a replica failed. | `logs` for a device the caller owns returning its recent stdio. | 0018, gap 34 |
| 12 | **More than one interface per netstack.** | A node cannot be on the LAN and on its own app segment; it reaches its apps through its router like any LAN host. | Several ports in the netstack (`port<N>.ipv6`, as the router has). | 0015, gap 19 |
| 13 | **Static routes in the netstack.** It has one default gateway per family. | A node cannot have the home router as its gateway and the app network behind its box router. | `routes` in the netstack's config, in the router's syntax. | 0015, gap 20 |
| 14 | **A packet filter in the router.** | Who may reach a node's store interface is enforced in the node, not in the fabric. | An allow list per port: source prefix, destination, port. | 0015, gap 21 |

## 3. Makes faults testable

| # | Need | Today | Ask | Source |
|---|---|---|---|---|
| 15 | **Pause and resume a device.** `StopDevice` drops its memory. | A sleeping laptop cannot be played on wasmnet; it is tested in our own simulator only. | `Op::PauseDevice` and `ResumeDevice`, with the clock jumped on resume. | 0008, gap 2 |
| 16 | **Reachability per pair on a switch.** A link's carrier cuts a box off from everyone. | Cuts between two boxes and partitions into groups are done in the transmit hook, by source MAC. | An op or switch config that blocks traffic between port sets, and latency per port pair. | 0008, gap 1 |
| 17 | **A device that is gone for good.** `StopDevice` keeps it startable, and extensions are not told. | A lost box is a device stopped for ever, with its disks wiped by the harness. | `Op::RemoveDevice`, or a `destroyed` flag on stop, that extensions hear in a hook. | 0012, gap 12 |
| 18 | **A crash at a chosen call, and a trap from outside.** A device cannot be stopped inside an import call, and no op makes a device trap. An extension's trap fails the whole network for a device the network created. | A crash during a disk write cannot be played; a replica crash is played as an operator stop and is reported `stopped`, not `crashed`. | Contain any device's trap as a crash, so an extension can crash it at a chosen call; and an operator op that makes a device trap. | 0008, gap 3; 0017, gap 28 |
| 19 | **An embedder action at an instant.** | Disks are wiped between two `run_until` calls, a nanosecond before the scripted instant. | An op that calls an embedder closure or a network extension at a `Placement`, ordered with the instant's other ops. | 0012, gap 13 |

## 4. Makes runs measurable

| # | Need | Today | Ask | Source |
|---|---|---|---|---|
| 20 | **Peak fuel per instant.** Fuel is added to a device's meter at its next poll, so the peak cannot be read from outside. | Bounds only, from sampling at every instant. Budgets are set by trial: boxes run with 80 times the default. | `DeviceCost::peak_fuel_per_instant` and its instant; a note in the docs on what cryptography costs. | 0008, gap 4; 0010, gap 9 |
| 21 | **Memory per device.** `DeviceCost` has none. | The node reports its own linear memory; the netstack's share is invisible. | Linear memory, current and peak, per device, summed over its instances. | 0010, gap 10 |
| 22 | **Traffic in a window.** `LinkStats` holds whole-run totals, and both NICs of a link record every frame. | Measurements parse captures, and compare the debug text of a direction whose type is not re-exported. | `LinkStats` at a point in time or per interval; re-export `wasmnet_wire::Direction` beside `wasmnet_host::pcap`. | 0010, gap 11 |
| 23 | **A cap on what captures keep.** Every byte of every frame is kept, twice, in memory. | Runs that move megabytes hold all of them; scenarios stay short. | A snap length per link, and a switch to turn recording off. | 0012, gap 14; `PLAN.md` |
| 24 | **Captures that follow a device across recreations.** A recreated device's links get new names. | A router's capture is split across files. | The link's device and port in each capture's header, or one capture per device port. | 0015, gap 24 |

## 5. Using wasmnet from another repository

| # | Need | Today | Ask | Source |
|---|---|---|---|---|
| 25 | **WIT that can be used from outside the tree.** `app_bindings!` expands to paths relative to wasmnet's own `components/apps/`, and the WIT is published in no package. | Five WIT packages are copied into this repository; the build fails if they drift. | Ship the WIT in a crate whose build script exports its path, or publish the packages; make the macro usable from any crate. | 0001, gap 1 |
| 26 | **The netstack as an artifact.** It does not build as a plain dependency, because of the smoltcp patch, and no `.wasm` is published. | Our build finds cargo's checkout of wasmnet and builds the netstack and switch there. | Release assets per revision with hashes, or upstream the two smoltcp patches. | 0001, gap 2 |
| 27 | **A reusable build.** wasmnet's `xtask build` cannot pick components or an output directory. | Our `xtask` repeats its logic and hard-codes its package and artifact names. | `build --only <names> --out-dir <dir>`, or a documented list of component packages. | 0001, gap 3 |
| 28 | **`wasmnet-host` re-exporting wasmtime.** | An embedder pins wasmtime's exact version and features by hand, just to name `Component`. | `pub use wasmtime;`. | 0001, gap 4 |
| 29 | **Tool versions a tool can read.** They are in prose only. | Copied into this repository's docs. | One machine-readable place. | 0001, gap 6 |
| 30 | **Starting a stopped device without a catalog.** | The embedder installs a resolver and names the component again, though the network already has it. | `StartDevice` reuses the component the device was made with. | 0008, gap 5 |

## 6. Documentation and small behaviours

| # | Need | Ask | Source |
|---|---|---|---|
| 31 | **An app in another repository.** `writing-an-app.md` assumes the app lives inside wasmnet. | A section on which WIT to vendor, how to build the netstack, how to compose. | 0001, gap 5 |
| 32 | **Examples for the extension points.** `NetworkExtension` and a `HostExtension` with `init_device` had none upstream. They worked as documented. | Met: `wasmnet-disk` is one, a portable extension; Bramble's own example of the two together is gone (0020). | 0008, gap 6; 0012, gap 15 |
| 33 | **Seeded random bytes.** WASI 0.3 says a deterministic environment must omit `get-random-bytes`; wasmnet serves it from the seed, which is what makes keys replay. | Say so in the docs, as a deliberate departure. | 0008, gap 7 |
| 34 | **A listen backlog of 8, and a reset past it.** Linux drops such a SYN, and the retransmission gets in. | Document it, or drop the SYN. | 0013, gap 16 |
| 35 | **What a port carries, in a capture.** | A comment per link naming its ports' protocols. Minor. | 0013, gap 17 |
| 36 | **mDNS service browsing.** Met upstream at `29a0b49`: `wasmnet-app-kit`'s `mdns::Browser`, the `service-browse` app. Used by `bramble-mdns` (decision 0054), unchanged. | Nothing. A responder for DNS-SD services whose records change while it runs would be the next thing to share: `bramble-mdns` writes its own (four records, answers, announcements), as `mdns-responder` fixes its services at composition. | `PLAN.md`; 0023 |

## Later: real hosts

Not needed until the simulation work is done, and listed so it is not forgotten (`PLAN.md`,
"What Bramble will need from the libraries"):

- a run paced by the wall clock (done around `run_until` by a native host, decision 0051; ask 55
  below);
- an edge that carries frames or packets between the fabric and a real network (a frame tunnel
  over UDP, decision 0051; asks 56 and 60);
- a carrier for links between two fabrics on real machines (the same frame tunnel);
- randomness from the operating system for a box that is not replayed (decision 0051, ask 54:
  met at `cdca59e`, `HostBuilder::system_random`, which `brambled` turns on; decision 0053);
- for a site's front (0023): a frame-level edge on which a box sends and receives with a second
  MAC (macvlan or promiscuous mode, on wired Ethernet), and multicast for mDNS across the edge.

## Not wasmnet's to fix

- Every IPv6 socket is v6-only, and a server listens on one address per socket. That is WASI's
  rule. It means a server that should take both families opens two listeners (0018, gap 32).

**From decision 0024 (2026-11-30), the node in a tab.** Four gaps, numbered 44 to 47 there:
the simulator's memory grows by about 0.34 MiB per virtual second in a page, which looks like
frame and capture records on the links the boxes wire themselves, and a page cannot turn those
off (44; met, decision 0037, below); a page run cannot be paced to the wall clock (45); the transmit hook that cuts by
MAC pair is a Rust closure, so a page has to cut with link state (46); and the TypeScript
binding and the host kit are not published as a package an outside page can depend on (47).

**From decision 0029 (2026-12-01), the page's controls and packets.** Two sites ran in a tab
unchanged: home routers translating and forwarding, the routers' tunnels, link state on any
link, devices added while the run goes on. Two gaps, numbered 48 and 49 there:

- **48. Reading frames as they come, in a page.** The browser binding hands out a link's whole
  capture (`Network.pcap`), so a page that shows the last frames copies and walks everything
  the link carried so far, every time it looks. The core already keeps the frame log with an
  index (`Network::frames_from`); the binding offers no way to it. A page needs the frames
  since a given index, for chosen links, with each record's link, ends, time, fate and bytes.
- **49. Capture options for the links a device makes** (met, decision 0037). A box's fabric wires its router's
  uplink and segments through `wasmnet:infra`; those links take the default capture (every
  frame whole) and the embedder cannot change it. The core has `Network::set_capture_defaults`;
  the page cannot reach it. This is the capture half of gap 44, met by exposing the defaults.

**2026-12-02, decision 0037: gaps 44 and 49 met, 48 open.** The simulator's growth in a page
was the frame log (about four fifths of it: a record per transmission on every Ethernet link,
whatever the link's capture keeps) and the captures (the rest, but for a hundredth). wasmnet now
bounds both, opt-in, on both backends: `CaptureOptions::keep` makes a capture a ring of its
newest packets (still one pcap-ng file; an Interface Statistics Block after the header counts
each interface's dropped packets), `Network::set_frame_log_keep` keeps the frame log's newest
records, and the page binding offers `setCaptureDefaults` (which reaches the links a device
wires through `wasmnet:infra`: gap 49) and `setFrameLogKeep`. The page sets both before it
makes any link. Gap 48 stays open: the binding still hands out a link's whole capture, now
bounded by its ring (the page copies a few MiB per read while the tail is on screen). Still
growing with the run, slowly (7 KiB per second of the boxes' clock with three boxes at rest, 12
with four and the visitor looking): the journal, which drops new records past `MAX_ENTRIES` (2^20), and each
device's output, refused past `CAPTURE_LIMIT` (16 MiB a stream), after which the page no
longer hears that device. Asks, for runs of a day: the same ring for the journal (a record keeps
its index, as the frame log's does) and for a device's output when its lines are journalled.

**2026-12-02, decision 0039 (the terminal spike, against `1e390cc`).** wasmshim's Linux node,
composed with the netstack and an image, ran as one more device with no change to wasmnet: its
`wasi:sockets` are the netstack's, its ping sockets `sockets-ext/icmp`, its shell's input the
device's `wasi:cli/stdin@0.3` stream, its arguments `DeviceOptions::args`, natively and in the
page. Two gaps:

- **50. A node's packets to its own addresses.** A connection from an app to its own node's
  address never connects (`nc 10.0.0.160 9000` with `nc -l -p 9000` running in the same node waits
  for good), where Linux loops it back. It also rules out a helper app answering the node's other
  apps at the node's address (a DNS stub for a Linux guest, below). Ask: deliver what a node sends
  to its own addresses, and to `127.0.0.0/8` and `::1`, to its own sockets.
- **51. A DNS answer at a stub address** (optional; wasmshim could do it instead, decision 0039).
  The netstack's resolver already asks `.local` names by one-shot mDNS behind
  `ip-name-lookup`, but a program that brings its own resolver (musl's, curl's, busybox's
  `nslookup`) sends DNS to the server in its `/etc/resolv.conf`. Ask: a config key naming a stub
  address (`systemd-resolved`'s `127.0.0.53`) at which the netstack answers DNS queries from its
  resolver, hosts table and mDNS included.

**2026-12-02, decision 0039, "The tab" (the page binding at `1e390cc`).** The Terminal tab makes
its laptops after the run began, from a component the page fetches only then. Two gaps in the
page binding (`web/src/network.ts`):

- **52. A component added after `Network.create`** (met, decision 0041). `NetworkOptions.components` is the only way
  to name a component an embedder instantiates by key, and `supply` admits only what a
  controller hands the simulator, by digest. The page sets the binding's private `sources[key]`
  (`web/src/run.ts`, the laptops). Ask: an extension point, `addComponent(key, source)`, that a
  `reset` keeps or drops as it does the components of `create` (say which). Who else: any page
  that loads a heavy device only when a visitor asks for it.
- **53. A device's output by offset, bounded** (met, decision 0041). `output(device)` answers everything the device
  wrote, copied each call, and the simulator keeps all of it (up to its 16 MiB a stream). The
  page calls it at each step's end while a laptop is busy or its screen is on display, and
  slices from the offset it has. Past 16 MiB a stream the page no longer hears the device: a
  laptop goes quiet after about 64 s of output at its line speed, summed over its life. Nor
  can the page journal the laptop's lines instead: `yes` interrupted after 1 MiB, journalled
  line by line, took the simulator from about 20 to 570 MiB, so a laptop's output is not
  journalled. The wasmnet recording work adds `Keep` in bytes per device with a dropped count;
  the page would switch to it: read from an offset, keep the newest few hundred KiB of a
  laptop's output, and say how much was dropped.

**2026-12-02, decision 0041: the pin at `5f75b11`; the journal and output rings, gaps 52 and 53
met, 48 still open.** wasmnet now keeps five kinds of record under one policy, `Keep` (`All`,
the newest `n`, or `Nothing`, each in its own unit): a link's capture (packets), the frame log
(records), the journal (entries), a device's output (bytes) and the history of operator events
(states). A ring keeps indices, so a reader that takes records as they come (`onJournal`,
`outputFrom(device, from)`) sees every one whatever is kept; a capture that dropped packets ends
with an Interface Statistics Block per interface. A device's output that keeps fewer than all
refuses no write, so the 16 MiB cap that made a device unheard is gone for such a device, and
the journal's ring never drops new entries. An applied operator event keeps only its state. The
page sets all five before it makes any device and reads a laptop's console by offset (gap 53),
and adds the terminal's component with `Network.addComponent(key, source)`, which a `reset` keeps
(gap 52, added to wasmnet for this). Gap 48 stays open: the binding still hands out a link's
whole capture, which a ring bounds (the page copies at most a ring per cable per read while the
tail or the packets are on screen). Not wasmnet's: the host kit, `codelib-web`, freed nothing
jco's runtime kept for each stream, future and copy (its 0.1.3 does, decision 0041).

**2026-12-05, decision 0051 (the fabric on a real box, against `5f75b11`).** A native host ran the
composed node in one process per box, paced by the wall clock, its edge a tunnel of frames over
UDP; two processes linked and converged with no change to wasmnet. Pacing is `run_until(now)`,
`next_event_time` and inputs as operator events; the edge is the transmit hook out and
`Op::inject` in. Eight asks, numbered 54 to 61 there, the first needed before a box runs anywhere
but a test:

- **54. Randomness for a box that is not replayed.** A device's `wasi:random/random` is
  xoshiro256** expanded by SplitMix64 from a 64-bit FNV hash of the network's 64-bit seed and the
  device's name (`DeviceEntropy`, `SimRng`). A node draws its key and karyon its nonces from it,
  so on a real box the key has at most 64 bits of entropy and an observer of a few nonces can
  compute the generator's state. A host extension may not shadow the interface. Ask: for a run
  that is not replayed, `wasi:random/random` from the operating system's generator (or from an
  embedder-supplied source of at least 256 bits through a cryptographic generator), the seeded
  streams kept for the simulator. **Met at `cdca59e`** (2026-12-05, decision 0053):
  `HostBuilder::system_random(true)` leaves a store's `wasi:random` (all three interfaces, p2
  and p3) to wasmtime-wasi's own context, seeded from the operating system; off by default, so a
  replayed run is unchanged (the tree's `--test node` journals and captures are byte-identical at
  `5f75b11` and `cdca59e`). `brambled` turns it on for every box.
- **55. A paced run.** Every native host and the page (gap 45) writes the same loop: run to the
  clock's now, place inputs at the current instant (`StartOf(max(now, network.now() + 1))`, since
  a placement at the instant just run is not documented), sleep until `next_event_time` or an
  input. Ask: a driver in the library that holds virtual time to a clock the embedder supplies,
  says when it next needs to wake, and takes inputs "now"; and the docs saying a paced run is a
  supported use.
- **56. An edge port.** A link end the embedder owns: frames sent to it handed to the embedder,
  frames put in by a call. Today a host makes an inert device (a one-port switch) for each edge
  port because a link needs two ends, takes frames with the transmit hook (whose docs ask it to
  be deterministic), and puts each received frame in as an operator event, which keeps an op state
  per frame (bounded with `set_op_states`).
- **57. Records for a long run.** A box running for days must turn off or bound five records
  one by one (journal, frame log, captures, device output, op states), and a record kind added
  later grows by default. Ask: one setting for a run that keeps only what it is told to.
- **58. Extensions with real input and output.** A gateway onto the host's sockets is a device
  (the netstack and a relay app) whose relay needs real sockets from the host. The rules for host
  extensions forbid it (deterministic, "No networking"). Ask: a named class of import a native
  host may grant to a device it chooses, as `wasmnet:wan` describes for a carrier, and documented
  behaviour for an import that waits on real input and output (the executor's waker is an atomic
  flag and works from another thread; `woken_outside` is described for a page only).
- **59. The netstack's delayed ACK.** smoltcp's default, 10 ms, with Nagle on: a 64 KiB answer
  from the node's store waits for it, 10.03 ms of the device's clock in one process. Free in
  virtual time, real once paced. Ask: a config key for the ACK delay (`0`: acknowledge at once).
- **60. A datagram carrier.** `wasmnet:wan` 0.1 is the reliable channel lockstep needs, and says
  an unreliable datagram channel for realtime mode will be an addition. That is the frame
  tunnel's carrier: with it the tunnel is a component over real `wasi:sockets` (the same bytes on
  every host), and a page's carrier is a WebRTC data channel.
- **61. A disk the host keeps in files without reading its format.** `wasmnet-disk` serves the
  keyed store from the host's memory; persisting it means reading it whole (`Disks::read`,
  `image::of`) in the host. Ask, for R2: each disk's changes as they apply (`Change` records), so
  a host appends them to a file it never parses; or the disk engine as a component over a host
  interface of plain files. **Met on Bramble's side** (decision 0053): `bramble-disk` owns the
  format and uses a disk as files only (get, set of one change, delete, the names in order, a
  range), so `brambled` keeps a disk as a directory and reads no byte of it. What is left for
  wasmnet: **a disk backend a host gives six file operations**, with `wasmnet-disk`'s adapter
  serving the interfaces in their value shapes. `brambled`'s file server is 287 lines, of which
  the file operations are 64 and the rest is serving `wasi:keyvalue` and
  `wasmnet:keyvalue-ext` value by value, which every host would write again.

**2026-12-05, decision 0056 (WebRTC as a component, against `5f75b11`).** A WebRTC stack (str0m)
runs as a WASI 0.2 component on real UDP and carries a box's frames over a data channel, to a
second such component or to a Chrome page; two `brambled` boxes joined one mesh through it with
no change to wasmnet. Two asks, the first in the way of a page joining a box's mesh:

- **62. An edge port in the browser binding.** A page's fabric takes a frame in by an operator
  event (`inject`) but gives none out: a device's `wasmnet:link/wire` transmit goes only into
  the simulator, and the page binding has no transmit hook. Ask 56 for the page: a link end the
  page owns, each frame sent to it handed to a callback, frames put in by a call; the page's
  data channel is then the other end. **Met at `bbb5f7f`** (2026-12-05, decision 0058):
  `Network.setEdge(port)` makes a port an edge, `RunOptions.onEdge` (or `edgeFrames()`) hands out
  every frame transmitted towards it with its instant, in transmit order, before virtual time
  moves on, and `inject` at the same port puts one in; a run with edges records what it records
  without them, and replays from the list of frames put in. The page's link between two tabs
  stands on it; the tree's scenario outputs are byte-identical at `cdca59e` and `bbb5f7f`. The
  page still makes a one-port switch for the far side, as ask 56 says a native host does.
- **63. A carrier of frames, opened by a meeting.** Ask 60's datagram channel, with two things
  `wasmnet:wan` 0.1's `open(local, peer)` lacks for a carrier like WebRTC: an opening that is
  not an address (the carrier meets its peer through an imported interface that posts and takes
  opaque envelopes, or its embedder opens it and hands it over), and its terms readable (the
  largest frame it carries whole, its overhead per frame), so a box can set its links' MTU. The
  sketch is in 0056, section 7.

**2026-12-06, decision 0054, found after merging.** `brambled`'s `lan` check failed about one run
in five: a box that claimed was heard by another as still unclaimed for a minute and a half. One
ask of `wasmnet-app-kit`'s `mdns::Browser`, worked around in `bramble-mdns`:

- **64. A changed record that replaces the old one, whatever the timing.** When a responder
  changes a unique record (a TXT record whose data changes), the browser keeps both copies if the
  old one was received less than a second before the cache-flush copy (RFC 6762 §10.2's rule),
  and `resolved()` then reports the first in byte order, not the newest: the old data stays until
  a refresh at 80 % of the TTL. On a paced host an answer with the old record can cross the first
  announcement of the new one and be received less than a second before the second, with a few
  milliseconds of jitter. Asked: of two copies of a unique record, report the one received last
  (a cache-flush copy received after the other supersedes it at once for reporting, even inside
  the second); and say in the docs which copy `resolved()` reports. `bramble-mdns` now says
  goodbye (TTL 0) to the records it no longer says in each announcement of the new ones, which
  any browser honours a second later.

**2026-12-07, decision 0067 (a tab and a box meet; trials against `bbb5f7f`, section 12.1
there).** A node that meets starts a meeting device through the fabric's hooks; its requests to
the relay (through its node's layer 7 way out) and its peer connections need real input and
output. In the page the binding already serves them (`deviceImports`, an import answered by the
Worker or the main thread: no change needed, ask 69 names it). Natively, the asks below; the
owner directed the first two's shape. R11 patches nothing in wasmnet: 65 is built there by
another pair, 66 is in a pull request.

- **65. The router's uplink to the host's sockets** (the owner: "host socket - fabric - router -
  anything in the fabric, host or app"; "if this means the router needs NAT, then it needs NAT").
  A new image, `router-uplink`: the unchanged router composed with a new `uplink` component behind
  a port of a new kind (`port<N>.uplink = component`). The uplink (smoltcp, as the netstack uses
  it, with a driver task) translates transparently: TCP flows routed to it for any destination
  are accepted and opened again on host TCP sockets to the original destination, bytes both ways
  with back-pressure; UDP flows mapped one host socket each, endpoint-independent mapping and
  filtering, an idle timeout; STUN Binding requests to its inside address answered with the host
  socket's address; DNS on the router's address answered with the host's lookup (A and AAAA, a
  short cache); no ICMP out; nothing unsolicited in but to a mapped flow; an egress allow-list
  the node writes by the router's commands, empty by default. The native host grants p3
  `wasi:sockets` to devices of that image alone, with an allow-list, and the deterministic linker
  keeps refusing them to every other device (wasmtime-wasi's sockets want tokio's context inside
  that actor's poll). The plain `router` image is not changed: a network without an uplink is byte
  for byte and step for step what it is today. No tab mode (decided 2026-12-07, replacing a
  proxying uplink in the page): a browser gives no TCP or UDP, so a tab has no layer 4 way out
  and says so; HTTP and WebSocket out are layer 7's, ask 69. The transparent accept (once ask 68)
  is the uplink's own and not a feature asked of the netstack. **Met at `ac5ac23`** (2026-12-07;
  this tree's pin since): `router-uplink` with TCP, UDP, DNS and STUN, `HostBuilder::host_sockets`
  and a deny-by-default `HostSockets` grant. `brambled --way-out` runs it: the grant reaches the
  router the node makes in-world through a `NetworkExtension` of `brambled`'s that inserts it into
  that device's context by its name (`device_setup`), which wasmnet's public surface allows; see
  71. Kept for the record, the ask as it stood: smallest failing trial
  today: an app whose `wasi:sockets/types@0.3.0` is left to the host does not instantiate ("a
  matching implementation was not found in the linker"); the trial to pass, `uplink_reaches_loopback`:
  a component in the fabric opens TCP to a loopback responder outside the fabric through the
  router, exchanges UDP with a loopback echo, and gets the STUN answer. Until it lands, `brambled`
  may serve the router's sockets from a host extension of its own (host code for now).
- **66. A wake hook.** A device's actor woken from outside a run (an import's future completed
  on another thread) sets its flag, but nothing tells the embedder, whose paced loop sleeps
  until the network's next event: the answer is served at that event, or never if none is due.
  Ask: the embedder gives the network a `Waker` (`Network::set_outside_waker`) that every
  actor's wake from outside a run also wakes, so a paced host sleeps until the next event or that
  wake, then runs (`woken_outside` is already there for the page). Smallest failing trial: an
  import completed by a thread with the loop not told: each answer waited up to the loop's 1 s
  cap (4.00 s for the trial, against 2.30 s when the extension wakes the loop itself). **Patch
  written** (`Network::set_outside_waker`, every actor's wake flag also waking the embedder's
  waker, a unit test): with it the loop woken only by that waker ended the trial in 1.30 s.
  **Met at `ac5ac23`** (2026-12-07): `brambled`'s paced loop wakes on it when the box has a way
  out (`way_out::Woken`, one wake queued at a time).
- **67. Recorded imports** (narrowed: with 65, real input enters a box only through the router's
  uplink, and in a tab through the node's layer 7 imports and the meeting's peer connections;
  those are what to record). Later: not needed for R11, whose linked runs say they do not replay. An import class whose answers the network keeps as inputs (the
  function, the call's index, the instant the answer is served at, its value) and serves from that
  list in a replay, on both backends, as a run with injected frames replays from what was put in.
  Without it a run whose device takes a real answer is not replayable past the first one; the
  page could keep the list itself (answering through the device descriptor's timer at the next
  instant), which every embedder would write again.
- **68. A transparent accept** (folded into 65). A smoltcp interface that accepts a TCP flow to
  any destination address and port, as a transparent proxy does. Needed only inside the uplink,
  which owns it; not asked of the netstack.
- **69. A page's layer 7 edge** (decision 0067, section 13; the owner: layer 4 and layer 7 both
  first class). In a tab a box's only way out is HTTP and WebSocket, which the page serves today
  as per-device glue (`deviceImports`). Ask: the browser binding names it, as `setEdge` names a
  frame edge: `Network.create`'s option naming the devices whose imports of `wasi:http/client`
  (0.3) and a WebSocket client interface the binding serves with the Worker's `fetch` and
  `WebSocket`, a hook by which the embedder refuses a request, and the answers kept as inputs
  once 67 lands. In Bramble one device per box would use it (the HTTP edge device, behind the
  node's layer 7 router, which is the box's one HTTP edge), so it is small; it also lets the binding serve `wasi:http` 0.3's
  resources with stream bodies once, for every embedder. Natively nothing is asked for layer 7:
  the client is a component over the uplink (65).
- **70. A disk staged for a device that does not exist yet** (decision 0067, section 11.6; not
  blocking). A device a node starts through `wasmnet:infra` declares its own disks in its spec
  (`disk.specs`, served today), and its host fills them with `Disks::load` once it exists: the
  meeting device `m<i>` keeps its signaller root so, out of the node's config and off every
  segment. Today `Disks::load(device, disk, image)` is refused for a device not yet set up ("a
  disk the device does not have"), so a host that restarts a box must watch for the node to
  re-create `m<i>` before it can put its root back. Ask, the smallest change: `load` for a device
  name the network does not have yet keeps the image, and the first `device_setup` of that name
  that declares that disk takes it as the disk's contents (its own `initial` ignored), journalled
  as `disk-loaded` then; a staged image no device declares is never journalled and goes with the
  network. The trial that fails today: a network with `Disks`, `load("m0", "meeting", image)`
  before an `apply` of `m0` whose spec says `disk.specs: [{name: meeting}]`; then `read` of
  `m0`'s `meeting` should give the image, and today the `load` is refused. Until then the
  scenarios load the root once `m0` is there (`scenarios/src/meet.rs`), and the meeting re-reads
  its disk each second until it holds a root.
- **71. A device's component in its setup** (small; 2026-12-07, from `brambled --way-out`). A
  grant of the host's sockets lives in a device's `DeviceOptions::ext`, which only the embedder
  writes; a device an in-world controller makes (the box's router, made by the node through
  `wasmnet:infra`) is given one by an embedder's `NetworkExtension` that inserts the grant in
  `device_setup`, and `DeviceSetup` names the device but not its component. So the grant goes by
  name: a node that made another device under the router's name, of another image, would be
  granted the sockets too (the node is the box's own, and its fabric names the router, so this is
  not a hole today). Ask: `DeviceSetup` says which component (its catalog name, or the resolved
  component's identity) the device is made from, so that an embedder grants "the device named
  `r0` of `router-uplink`" and nothing else.

**2026-12-11, decision 0071 (a tab runs an image it was not built with; the page binding at the
pinned revision).** The page grants its boxes' nodes `infraSupply`, sets the supply admission to
`ImportPolicy::devices()`'s patterns (copied: the binding has no name for them), and passes
`NetworkOptions.supply`, which translates in the tab. Nothing in the binding had to change. Two
asks, small:

- **72. A supplied component's source let go with it.** The binding keeps what `supply` answered
  under its digest for the page's life (`this.sources[digest]` is never deleted), so the compiled
  core modules outlive `components.release` and `component-dropped`, and the page cannot tell
  when to revoke the glue's `blob:` URL but by reading the journal: it counts the controllers that
  journalled `infra-supply` of a digest and revokes when the last `component-dropped` of it comes.
  Ask: drop the source when the simulator drops the component, and tell the embedder (an optional
  `NetworkOptions.released(digest)`).
- **73. The supply hook in wasmnet's own page test.** Its page test covers a controller's supply
  reaching `js_compile` answered from a source the page translated at build time under that
  digest, not through `NetworkOptions.supply`. Bramble's `web/test/images.mjs` is the first check
  of the hook. Ask: a step of the page test that answers through the hook, so it is covered where
  it is defined.

**2026-12-22, the pin moves to `e3b9a1f`** (from `ac5ac23`, nothing asked of it by name): the
uplink's ways in (`uplink.forwards`), `http-get` reading chunked bodies, and three TCP mends met
behind the Android app's names (decision 0085's router on a phone): the uplink acknowledges a
flow's last segment before the flow goes, a `send` closed with bytes never acknowledged fails, and
an established connection with bytes or its FIN unacknowledged that hears nothing for 5 minutes is
aborted (RFC 9293's user timeout; smoltcp patch 8). No WIT changed; every component composed with
the netstack or the uplink has new bytes.

**2026-12-22, the native host as a library (`bramble-native-host`, rung E1 of the phone's app).**
Two asks, for a host that is given its components' machine code and may not compile:

- **74. Supply asks the embedder for the component.** What a node supplies (an app's image from
  the store, decision 0070) wasmnet compiles itself, through the compile cache the host was given
  (`Host::with_compile_cache`), while every component the host reads is compiled by the embedder's
  own `Machine`. So the library hands wasmnet a cache directory beside its `Machine`, a stopgap with
  two ways to machine code; on a phone that loads precompiled code only, a supplied image fails
  to compile, which stops that device and not the box. Ask: a supply hook on the native host as
  the page binding has one (`NetworkOptions.supply`): the embedder turns the supplied bytes into a
  `Component`, or refuses in words that reach the node.
- **75. Cranelift a feature of `wasmnet-host`.** Its workspace turns on wasmtime's `cranelift`
  whatever its embedder wants, so an app that only loads precompiled code carries the compiler:
  the Android app's library is 19.5 MB with it, 7.1 MB loading only (wasmapp's two builds). Ask: a
  default feature that a loading-only embedder turns off.
- **76. The wall clock moved forward at run time** (rung E1, 2026-12-22, from the box on a phone;
  met at `7429d5e`, on wasmnet's `main`).
  `bramble-native-host` paces virtual time by `Instant` and set the wall epoch once, at the start
  (decision 0051). `Instant` does not count a sleep on Linux, Android and macOS
  (`CLOCK_MONOTONIC`, `CLOCK_UPTIME_RAW`), so after one every `brambled` there, a laptop's as
  much as the phone's, kept its wall clock behind by the sleep: a `fresh` grant honoured when it
  should lapse, an `until` honoured late, the meeting's requests signed with an old time. On
  Windows `Instant` (`QueryPerformanceCounter`) counts the sleep, so the wall clock stayed right
  and virtual time jumped instead: the first step after a wake ran the whole sleep's virtual time
  in one `run_until`, every timer due in it firing in order at its own instant, every device doing
  the sleep's work at once (heartbeats, retries, idle bounds), and that is as before. Met by
  `Op::WallStep { by }` (wasmnet's `docs/design/wall-step.md`): the epoch moved forward,
  journalled, never back, refused past the year 2554, queued on every site of a split network.
  The host's half is `bramble-native-host`'s `wall`: at each step, before the devices get
  anything, the machine's wall clock against the box's, a step placed at the instant after now
  when the box is more than 2 s behind (`host clock-stepped by-ms=<ms> wall-ms=<ms>`), and a line
  when it is more than 2 s ahead (`host clock-ahead ...`, once per change; `host clock-in-step`
  at its end). The page has the same fault: `performance.now()` stops in a sleep on every
  platform but Windows (MDN, "Ticking during sleep"), so its half, `Date.now()` against the
  binding's `wall_now_ns` and the same op, is a small piece for later.
- **77. Ways in of the uplink held to a bound of their own** (rung E2a, 2026-12-23; decision 0092).
  **Met** (2026-12-23, wasmnet's `docs/design/uplink.md`, "Ways in").
  `brambled --localhost` and the phone's app open a port of the loopback as an `uplink.forwards`, for
  the machine's own browser, so every program of that machine can connect to it. Its flows count
  against the one `uplink.max-flows` (256) that the box's way out uses, and none ends for being
  idle: a program that connects and neither reads nor closes keeps its flow even after the device
  inside dropped its side, since the host's write to it waits for ever. 256 of them stop everything
  that goes through the uplink. Ask: a most of flows per forward, and an idle bound on a flow whose
  inside has closed (a time after which the host socket is closed whatever it still owes). Small.
  Also seen, both in the uplink's listen (`listen_job`, `listen_error`):
  - A port that another program has is refused with `error=error-code`: the word is made from the
    debug form of the error, which prints its type alone. Ask: the error's own word
    (`address-in-use`). Bramble's host learns it by asking the system for the port once itself.
  - A refused listen is never tried again ("nothing is retried"), so the port stays shut until the
    box starts anew. Ask: try again after 2 s, doubling to 60 s, and say
    `uplink-forward-listening` when it works; the refusal journalled once, or when its word
    changes. From outside the uplink there is no good way: the router stopped and started loses the
    routes and tunnels its node gave it and cuts the box's links, and a box started anew cuts its
    replicas too. About 20 lines and a test.
  Built as asked: `uplink.max-forwarded`, which `bramble-fabric` sets to 64; a forwarded flow whose
  inside has closed ends 30 s after its last byte (`idle`); every refused listen asked for again,
  one the system denies too, since its word cannot be told from the grant's.

## What worked without change

Worth saying, since this list is all asks. The embedder surface carried everything Bramble
built: a per-box keyed store and an object disk through `NetworkExtension` and `HostExtension`
(until wasmnet served disks itself, decision 0020),
operator events for commands, `wasmnet:infra` for routers and app replicas, and the transmit
hook for cuts. Every scenario replays byte for byte at every seed tried, and the two simulators
agree wherever they were compared.
