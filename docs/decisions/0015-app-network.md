# 0015. The app network: a segment and a subnet per box, routes from the map, a layer 7 router in every node

Status: accepted for the "app network" rung (`PLAN.md`, "The store and app ladder"). Builds on
0008 (the node, its consumers), 0010 (the shared map and node facts on the node), 0012 (notes
between consumers) and 0013 (the store over HTTP). The records and the router's rules are in
`docs/protocol.md` ("App network").

## Context

The owner decided (PLAN, "How apps run and communicate") that an app replica is its own device
on the fabric, that apps live on a virtual network of their own, and that the framework routes
for apps as it schedules them: at layer 3 for components with sockets, at layer 7 for
components that handle HTTP. The fabric carries the packets; Bramble's system components decide
the routes and program the fabric's devices from what the shared map says. Nothing may assume
that every box shares one LAN, although this rung's scenarios do. Replicas are placed by the
scenario here; starting them from desired state is the next rung (done in 0017, which also
changes the endpoint record, the router's liveness and who may reach the store: see the
amendments marked "0017" below).

```text
                 the home LAN (switch `sw`): nodes' links over IPv4, and the link between boxes
   ┌─────────────────────┬────────────────────────┬────────────────────────┬────────────┐
 n0 (node)   r0        n1 (node)   r1           n2 (node)   r2                       c0 (client)
 10.0.0.1     │ fd00:1a::1:1          │ fd00:1a::1:2           │ fd00:1a::1:3
 fd00:1a::1   │ port 0                │                        │
 :80 ingress  │ port 1                │                        │
          a0 (n0's segment)       a1: web-1                a2: web-2
          <n0's /96>::1           <n1's /96>::100          <n2's /96>::100
```

A box is its node device (the netstack, `bramble-fabric` and `bramble-node`, composed), its
router `r<i>` (wasmnet's public router, which the node creates and programs), its app segment
`a<i>` (a switch) and the app replicas on it. The routers' port 0 and the nodes share the
switch that stands for the home LAN; the app segments hang off the routers.

## Decisions

### Addresses: derived, IPv6, no coordination

The app network is IPv6, in `fd00::/8`. A mesh's prefix is `fd` and 40 bits of SHA-256 over
the mesh id (a /48, RFC 4193's global id); a box's app subnet is that prefix and 48 bits of
SHA-256 over the mesh id and the node id (a /96); the 32 bits left are the box's to hand out
(its router is host 1). Every box derives its own subnet, and anyone can derive any box's, so
no box asks another for anything (`bramble-appnet`, `mesh_prefix`, `box_subnet`).

- *Collisions.* Two boxes of a mesh share 48 bits with a probability of about n²/2⁴⁹ (2·10⁻¹¹
  for a hundred boxes). They are seen, never mis-routed: a box that reads two members' network
  records with overlapping subnets routes to neither, leaves their endpoints out, and prints
  `appnet-conflict`. Settling one (the box with the higher id takes the next draw, a counter in
  the hash) is a few lines when it is ever needed; not built.
- *Why /96 and not RFC 4193's /64 per subnet.* A 16-bit subnet id makes collisions likely
  (n²/2¹⁷: 7% at a hundred boxes) and would need settling through the map in every split. /64
  matters for SLAAC, which nothing here uses: wasmnet's netstack takes its address from its
  config, and the box gives every device it starts its address.
- *Why not IPv4.* Private IPv4 space (24 bits at most) cannot be drawn without coordination.
  wasmnet's router and netstack do IPv6 fully (static addresses, gateways, NDP, routes with
  any prefix length), so nothing was lost.

### What a box publishes, and where the bytes are

One crate beside `bramble-facts`, `components/bramble-appnet` (`no_std`, golden vectors,
property tests), holds both records and their keys, under the owner's owned keys:

- `net`: the box's network: its subnet and its **transit address**, its router's address on the
  link between boxes (34 bytes).
- `ep/<app>/<replica>`: one app replica: HTTP or socket, address, port (20 bytes). *0017:*
  version 2 adds the publisher's incarnation and, for the reconciler's (`ep/<app>/managed`), the
  template id (29 or 61 bytes); version 1 is no longer read.

The app reconciler (a sans-IO crate built in parallel) publishes endpoints with
`endpoint_key(owner, app, replica)` and `Endpoint::new(kind, address, port).encode()`, and needs
nothing else of the network. **Departure:** the network is an owned key of its own, not a field
of the facts record (0010 said facts grow by tags). The facts record is written by the map
consumer when the box first counts itself a member, from config alone; the network depends on
the mesh id and is written by another consumer, and readers of facts (the store) need not parse
it. It is still the box's node facts in the glossary's sense: what a box says about itself
under its owned keys.

### Routes at layer 3: decided by the node, forwarded by wasmnet's router

The node gains a fourth consumer, the app network (`net.rs`, channel 4, which carries nothing on
links). It hears the mesh (a new note gossip tells once, before the members that hold it), the
members, their health and the map's entries. Once it is a member and knows the mesh it:

1. writes its network record, if the map does not hold exactly it;
2. programs its router: port 0 at its transit address (config `net-transit`), port 1 at host 1
   of its subnet, and one route per other member whose network record it holds, whose health is
   not `down`, and whose subnet overlaps no other's: that subnet via that box's transit
   address.

So a new box becomes reachable when its record reaches the others (*a new box*: 10 to 28 ms after
it joined), a box that leaves stops being routed to once it is `down` (15 s), and each side of a
split routes to its own side.

**Programming a router that cannot be programmed.** wasmnet's router reads its static routes
from its config once, when it is created; its config never changes while it runs, and it has no
control interface. The one way to change its table from inside the network is `wasmnet:infra`:
a device granted it may `apply` a device spec (catalog name, config, cables), and applying a new
spec to a device it created **recreates** it, removed and added again in one change, its cables
plugged back at once. So `bramble-fabric` makes the router's spec from the node's table and
applies it; an unchanged table is the same spec, which changes nothing. The node asks at most
once every 500 ms. The cost, honestly: frames in flight on the router's two links are lost, it
resolves its neighbours again, and each recreation gives its links new names (`r0.0-sw.4-2`,
`-3`), so a router's capture is split across links. In *unplugged*, n0's router was recreated
at 34.3 s and at 40.9 s (seed 1; 40.2 s at seed 2) while a request went through it every 20 ms; no request took more
than 50 ms then. What wasmnet would need is in "Gaps" (18).

**The split is kept.** The node decides; `bramble-fabric`, a component composed into every box
beside the netstack and the node, turns `bramble:node/fabric`'s `program-router` into
`wasmnet:infra/devices.apply`. The node imports nothing wasmnet-specific; every box is granted
`wasmnet:infra` (`DeviceOptions::infra`), which the earlier scenarios now do too. Not chosen: a
router of our own (a stepped device in Rust); the brief prefers the fabric's router, and the
recreation costs little at home scale.

**How the node reaches the app network.** wasmnet's netstack has one interface, so the node
cannot sit on both the LAN and its segment. It has an IPv6 address on the LAN beside its IPv4
one (`fd00:1a::<i+1>/64`, the home network's, given by the host wiring as its IPv4 address is),
and its router's transit address as its IPv6 gateway. The routers' transit addresses are on the
same /64, so a route's next hop is on-link. The nodes' links stay on IPv4, which no router
carries: app replicas reach no node's link port.

### Layer 7: a router in every node

`ingress.rs`, on with config `ingress` (port 80 in the scenarios). A part of the node beside the
store interface, sharing its glue: client connections and connections to replicas are the same
byte pipes, told apart by a bit in their ids.

- **Naming.** *(2026-12-21: under a few endings only, see the addendum.)* The app is the first
  label of `Host` (`web`, `web.home.arpa`, `web:80`). Not a path
  prefix: rewriting paths breaks an app's absolute links, and `Host` is how a browser names a
  site. A name the map has no endpoint for is `404`.
- **Liveness.** An endpoint is live while its owner is this node, or a member this node sees `up`
  by gossip's health; its owner's network record holds its address (a box cannot publish
  another box's address); and it has not failed a request here in the last 5 s. No probes:
  gossip already says which boxes are up, and a failed connection says the rest (passive).
  *2026-12-23:* also this box's router was programmed with the way there (the addendum below).
  *0017:* also its incarnation must be its owner's current one, and a reconciler's endpoint
  counts only while its app is wanted, and not once a replica of the wanted template is live
  if it names another.
- **Balancing.** *(0034: of the replicas at this box's site while one is live.)* Round robin per app on each box, over the live endpoints in key order (owner's
  node id, then replica name). Deterministic, so runs replay, and the shares are exact: equal
  within one request on every box. Not chosen: random (wasmnet's `http-lb` has it, from seeded
  random, so it would replay too, but shares are then only probable); locality first (send to a
  replica on this box when there is one), which saves a hop but would leave the other replicas
  idle; it is a one-line change of order when the app host wants it.
- **Failure mid-way.** A replica not connected within 300 ms, or closing before an answer, is
  left out for 5 s and the request goes to the next, up to three replicas *(the last one is given
  3 s: addendum of 2026-12-28)*: nothing was sent, or
  (for `GET`, `HEAD`, `PUT`, `DELETE`, `OPTIONS`) sending it again is safe. `POST` and others
  are `502`. No answer head within 10 s is `504`, not retried (the replica may be alive and
  slow). A replica that fails after its answer head was relayed cuts the client short: the
  client sees fewer bytes than the answer said.
- **Limits** (a way in from untrusted clients; `ingress.rs` and `docs/protocol.md`): 64 client
  connections, one request each; heads of 8 KiB and 32 fields; bodies of 1 MiB, framed by
  `Content-Length` (`Transfer-Encoding`, `Upgrade` and `CONNECT` are `501`); 10 s for a head, 30 s
  for a body, 300 ms to connect to a replica, 10 s for its answer head, 30 s without progress
  while relaying. The router holds at most a request and a read of 64 KiB per connection; an
  answer flows one read at a time, the next asked when the last is written to the client.

**Not wasmnet's `http-lb`.** It balances one pool per instance (no routing by name: one device
per app per box, each on its own port), judges liveness only by its own `GET` probes every second,
answers a failed backend with `502` without retrying, and is told its backends over an admin
API: the node would program N devices per box over HTTP to say what the map and gossip already
say. Inside the node, the router reads the map and health directly and costs no device.

### Measurements

`scenarios/tests/fabric.rs`, `a_request_through_the_router` (`--ignored --nocapture`): three
boxes, `web-1` on n1 and `web-2` on n2, links of 500 µs each way (1 ms between two devices on a
switch), a client on the LAN asks n0 for `web` at 10 s (the first request through the routers)
and at 12 s. Frames and bytes per link are counted once, where sent, from the captures, over the
window from the request to the client's answer; fuel per device over the same window (the run
sampled at every instant; its journal equal to a plain run's). RNG seeds 1 and 2 gave the same
numbers on mirrored links.

| per request, through n0 to a replica on another box | first request | second request |
|---|---|---|
| time on the client's clock | 26 ms | 22 ms |
| client's link (`c0`–`sw`) | 14 frames, 1,129 B | 11 frames, 923 B |
| n0's link (client to n0, n0 to its router) | 20 frames, 1,863 B | 16 frames, 1,571 B |
| n0's router's port 0 (to the other box's router) | 14 frames, 1,260 B | 11 frames, 1,028 B |
| the replica's box's router, port 0 | 11 frames, 1,098 B | 9 frames, 952 B |
| its port 1, and the replica's link | 9 frames, 952 B each | 9 frames, 952 B each |
| fuel: n0 (the layer 7 router) | 1.75 M | 1.58 M |
| fuel: n0's router; the replica's box's router | 1.2 M; 1.8 M | 3.2 M; 1.8 M (see below) |
| fuel: the replica; the client; a switch | 0.40 M; 0.28 M; 0.02 to 0.06 M | the same |

- *Time is round trips* (0010 gap 8: links have no rate). The client's request is a TCP
  handshake and an exchange over 1 ms (4 ms); n0's to the replica crosses six cables each way
  (two switches, two routers), so its handshake and exchange are about 12 ms; the closes and
  acks make up the rest. The first request also resolves neighbours on both routers (NDP), 4 ms
  more. Measured, the split inferred from the hop count.
- *Bytes*: a request of 20 bytes and an answer of 117 bytes through the router cost about 950
  bytes on each hop beyond the client's (TCP and IPv6 headers, the handshake and the closes):
  the router opens a connection per request. Keeping connections to replicas alive is the first
  saving when it matters.
- *Fuel* is each device's whole window, not this request's alone. In the first window the two
  routers on the path spent 1.2 and 1.8 M and the router off the path 0.2 M. In the second, the
  routers spent 1.8 to 4.5 M, the most on a router off the path; not explained here (wasmnet
  adds a device's fuel at its next poll, so a window can hold work of the instant before, 0010
  gap 9). n0 spends 1.6 to 1.75 M per request: two TCP connections through its netstack, a head
  parsed twice, the relay. Measured; the split inferred from totals.

**The idle cost** (same mesh, ten quiet seconds, 20 to 30 s, with the app network and two
replicas, and without it): 220 frames and 36,120 bytes on all links either way. The routers send
nothing unasked (no router advertisements; neighbours are resolved on demand) and the layer 7
router probes nothing, so **the app network adds no traffic when idle**. It adds to the shared
map a network record per box and an endpoint per replica: 5 entries, 340 bytes of keys and
values for three boxes and two replicas (70 per box, 65 per replica), each written once. Each
box programmed its router 2 to 3 times while the mesh formed (8 in all).

## Scenarios on wasmnet

`scenarios/tests/appnet.rs`, with the harness's app network extra (`script::AppNet`). Each runs
at RNG seeds 1 and 2, twice per seed: identical journals, captures and disks. The client device
names the app with `host=web` and reports the answering replica (`X-Instance`). The whole file
takes about 47 s of wall time (*unplugged*, 2,400 requests per run, is 36 s of it).

| Scenario | What it shows (seeds 1 and 2) |
|---|---|
| *a client balanced across two replicas* (3 boxes) | `web-1` on n1, `web-2` on n2. 200 requests to n0, then 100 to n1 and 100 to n2, one every 10 ms: no failure; exactly 100/100, 50/50 and 50/50. Every box routes to the two others. |
| *a replica's box is unplugged* (3) | A request to n0 every 20 ms from 10 s to 58 s; n2's cable pulled at 20 s (its node and its router cut off from the LAN), back at 40 s. None of the 2,400 failed. The 8 requests sent to `web-2` in the first 300 ms after the pull waited for the connection timeout and were answered by `web-1` (314 ms each); from then on, every request to `web-1` (n2 is left out for 5 s, then is `suspect`); n0 removed its route to n2 at 34.3 s (n2 `down`) and added it back at 40.9 / 40.2 s (seeds 1 / 2); `web-2` answered again from 41.0 / 40.2 s. Shares over the run: 1,704 to 1,724 for `web-1`, 676 to 696 for `web-2`. |
| *reach at layer 3* (3) | A UDP echo server on n0's segment and one on n2's; a client on n2's segment sends five datagrams to n0's by address, and one on n0's to n2's: both exit `ok`, every datagram echoed. |
| *a new box* (4) | n3 joins at 12.1 s with `web-3`. n0, n1 and n2 add a route to n3's subnet 10 to 28 ms after the join, with nothing done to them; before it, 10 requests through each go to `web-1` and `web-2` only, after it 30 requests through each go 10, 10, 10. |
| *both sides of a split* (4) | `web-1` on n1, `web-3` on n3; {n0, n1} and {n2, n3} apart from 10 s to 40 s, and `web-2` placed and published on n2 at 25 s. Apart, n0 is answered by `web-1` only, n2 by `web-2` and `web-3`, and every box routes to the one box on its side; after the heal every box routes to three and both reach all three replicas. |
| *a capture of a request crossing* | in *balanced*, one request alone at 15 s is found in the captures of `c0`–`sw` (client to n0), `n0`–`sw` (n0 to its router), `r0`–`sw` and `r1`–`sw` (router to router across the LAN), `r1`–`a1` and `web-1`–`a1` (into the segment, to the replica). |
| the earlier scenarios | green, on boxes now composed with `bramble-fabric` and granted `wasmnet:infra`. |

Natively (`host/tests.rs`, `net.rs`): routes and their gap, liveness and the turn, ejection and
its expiry, endpoints outside their owner's subnet, the commands' checks, and three boxes with
layer 7 routers and fake replicas: replicas in turn through two boxes, `404` and `400`, a
replica that stops answering retried once and left out, a box unplugged and its route removed,
`503` with no live replica.

## Who can reach the store interface now

0013's interface has no authentication. The app network changes reach as follows. The interface
listens on whatever `http` names; in these scenarios it is off. On IPv4 (`0.0.0.0:8080`, as in
0013) **no app replica can reach it**: the routers carry IPv6 only, and the app segments have no
IPv4. On IPv6 (`[::]:8080`) every app replica on every box reaches every node's interface: the
routers route the LAN's /64 back to every segment. The app host rung needs replicas to reach
their box's store, so it must say who may: the cheapest step is the node answering on its IPv6
address only requests whose source lies in its own subnet (its own replicas), before credentials
(0013, "Authentication"). Nothing in this rung makes the interface reachable by more devices than
before. *0017:* done: a client in the mesh's prefix outside the box's own subnet is `403`.

## What `wasmnet:infra` allows for the app host rung

Read from wasmnet's `docs/design/topology-and-infra.md`, `wit/infra` and `wasmnet-core`'s
`infra.rs`; the router part was used.

| The app host needs to | `wasmnet:infra` |
|---|---|
| start a replica as a device on the box's segment | yes: `apply(name, labels, spec)`, spec = catalog name, config (text values, nested maps flattened with `.`), `stdio`, `fuel_per_instant`, cables to existing devices (`to: "a0"`: the first free port when it applies). Cabling to a switch the controller did not create works (the router does it). Applies at the caller's instant, deterministically. |
| give it an address and its config | yes, in its config (`ipv6`, `ipv6-gateway`, the app's keys); no DHCP or SLAAC needed. Only at creation: a running device's config never changes. |
| stop it, start it again, remove it | yes: `stop` (with a grace period), `start`, `remove`; idempotent by name and by request id. |
| see what runs and what happened | `get`, `list` by label, `watch` (a change feed from a resource version), `logs` (if the spec asks `stdio: journal`), `apps` (each app's exit). A replica made by a controller that traps crashes alone (`crashed`, its links down) instead of failing the network. |
| change a running replica (a new config, a new version) | only by `apply` with a new spec: recreated, same uid, generation + 1. No in-place change, no rolling restart by itself. |
| be limited | only to the network's catalog (`set_infra_catalog`), to devices it created (others are `conflict` or `denied`), never itself, never granting `infra`. No quota of devices, memory or CPU besides `fuel_per_instant`. |
| work in a split (multi-site) simulation | **no**: every mutation answers `denied` once a remote device exists (wasmnet `sites.md`). |
| rewire a cable, or move a replica between segments | no `wire`/`unwire` verb: only by recreating the device with other cables. |

## Gaps in public wasmnet

Numbered after 0013's; the earlier lists still hold.

18. **The router's routes cannot change while it runs.** Its config is read once; it has no
    control interface and no routing protocol. Changing a route means recreating it through
    `wasmnet:infra` (frames in flight lost, neighbours forgotten, links renamed, captures split).
    Ask: a control export on the router (`add-route`, `remove-route`, as `wasmnet:link/counters`
    is an export), reachable as a `Control` op and from `wasmnet:infra` (a `control` verb on a
    device the caller owns).
19. **One interface per netstack.** A node cannot be on the LAN and on its own segment, so it
    reaches the app network through its router like any LAN host, and its IPv6 gateway must be
    that router. Ask: more than one port in the netstack (`port<N>.ipv6`, like the router's).
20. **No routes in the netstack beyond a default gateway** (per family). A node with a LAN
    gateway of its own (the home router) and the app network behind its box router cannot have
    both. Ask: static routes in the netstack's config (`routes`, the router's syntax).
21. **No packet filter in the router.** Who may reach a node's store interface from the app
    segments cannot be said in the fabric (see "Who can reach the store interface"). Ask: an
    allow list per port (source prefix, destination, port) in the router.
22. **`wasmnet:infra` is off in multi-site networks**, so the app network as built cannot be
    simulated across two sites. Ask: mutations of devices on the caller's own site.
23. **`wasmnet:infra` has no verb to wire or unwire a cable**, nor to change a running device;
    both are recreations.
24. **A recreated device's links get new names** (`-2`, `-3`): right for unique pcap files, but
    a tool that follows one router across a run must join its captures by device. Ask: the
    link's device and port in each capture's header, or a capture per device port across
    recreations.

## Toward other sites

What holds when boxes do not share a LAN, and what must be added. A list for later work, all to
be simulated on wasmnet first, not a design.

What holds:

- Addresses: every subnet is derived from the mesh and the node id, so a box at another site has
  its subnet without asking, and no two sites' boxes collide (in practice; collisions are seen).
- Routes as a function of the map and of reachability: a route's next hop is "how to reach that
  box's transit address", which is the only thing that changes across sites.
- The layer 7 rule: live endpoints by gossip's health, round robin, retries, independent of
  where a replica is.
- The records: a box may publish more than one transit address later (a version 2 of `net`).

What must be added:

1. **Tunnels between fabrics**: a carrier for frames or packets between two sites' fabrics
   (wasmnet has a VXLAN-style `wan-port` for layer 2 between two segments, and the site-sync
   protocol for lockstep simulation; a box-to-box tunnel over UDP or WebRTC is neither yet).
2. **A transit network that is not the LAN**: a /64 of the mesh prefix for routers' tunnel ends,
   derived like subnets, so transit addresses do not depend on each home's LAN prefix (two
   homes may both use `fd00:1a::/64`).
3. **Routes over tunnels**: next hop by reachability: on-link when the other box's transit
   address is on this box's LAN, else via the tunnel to that box's site (or to a relay).
4. **Address translation on both sides**: the tunnel's outer addresses are each home's, behind
   NATs; hole punching (ICE), and WebRTC data channels for browsers.
5. **A relay** for two sites that cannot reach each other directly, chosen among members.
6. **Liveness per path**: gossip says a box is up, not that this site reaches it; a route needs
   its tunnel's own health.
7. **Locality in the layer 7 rule**: prefer replicas at this site (done: decision 0034), then by measured round trip.
8. **Router programming that is not recreation** (gap 18), since tunnels come and go more often
   than boxes.
9. **`wasmnet:infra` in split simulations** (gap 22), or the router programmed some other way, to
   simulate two sites with this design.

## Departures from the brief

- **The network record is a separate owned key** (`net`), not a field of the facts record
  (above).
- **The node's address on the app network is on the LAN** (one interface per netstack, gap 19),
  given by the host wiring like its IPv4 address; the router's transit address is in the node's
  config (`net-transit`), and where the router goes on the fabric (device names, MAC) in
  `bramble-fabric`'s (`app.bramble-fabric.*`).
- **Unplugging a box is cutting its cable**: its node and router are cut off from the LAN by the
  harness (the transmit hook, by MAC), while the box and its replica keep running, as a pulled
  cable does; wasmnet has no carrier per pair on a switch (0008 gap 1).
- **The router is recreated to change a route** (gap 18).
- **No change to the protocol crates.** `bramble-state`, `bramble-gossip` and `bramble-store` are
  used through their public surfaces; `bramble-sim` is unchanged.

## Open questions

- **Keep-alive to replicas.** A connection per request costs about 950 bytes and a round trip per
  hop; a small pool per replica would halve both. Worth it once a real app's traffic shows.
- **Who may reach a node's store from the app segments** (above): the source-subnet check
  (*0017:* done), and then credentials.
- **Health for routes.** Routes follow `down` (15 s), the layer 7 router `up` (5 s) and failures
  (at once). A route to a box that is only suspect stays, which keeps layer 3 apps working
  through a short hiccup; a box that is truly gone is routed to for 15 s, its packets lost.

## Proposed addendum (2026-12-06, not built): a replica whose box stops being `up`

Status: proposed; to be built as a rung of its own after the next publication (`PLAN.md`,
parking lot, "A request in flight to a box that goes silent").

**The gap.** Once a request has been sent to a replica, the router waits up to 10 s for the
answer head and then answers `504`; it never tries another replica, because the replica may be
alive and slow ("Failure mid-way", above). When the replica's box loses its cable or its power
while it answers, the answer is behind the cable and the request waits the whole 10 s. A visitor
whose patience is 10 s (the page's) gives up first, so the request is lost. Decision 0035's
addendum of the same date measured it on wasmnet (`front-cable-replica`): a look sent 20 ms
before the cable of the box running home's replica was pulled ended in the visitor's timeout
10 s later, and the router's `504`, naming that box, came 12 ms after that.

**The proposal.** While a request waits for its answer head, the router also watches the
replica's owner. Once gossip no longer sees it `up` (rule 1 of `Net`'s liveness: `suspect` comes
4 to 5 s after a box goes silent), the replica is treated as one that closed before any answer.
An idempotent request (`GET`, `HEAD`, `PUT`, `DELETE`, `OPTIONS`) is left out for 5 s and tried at
the next live replica, within the same three tries; any other request is answered `502` at once
instead of `504` 10 s later. A replica whose box is still `up` keeps its 10 s, so a slow replica
is not asked twice.

**What it changes for a visitor.** A request in flight to a box that goes silent is answered
about 5 s late instead of lost: inside a 10 s patience, with about 5 s to spare. A request that
is not idempotent learns at once that it may not have been carried out. Nothing changes while
the boxes are up, and nothing new is sent: the router reads the health it already reads.

**Its size.** In `ingress.rs`, the tick's check of connections waiting for an answer head gains
a second condition (the owner no longer `up`), handled as a close before any answer with the
request sent; `Net` gains one question (whether an owner is `up` now). About 20 lines, a unit
test among the router's, and the in-flight case of `front-cable-replica` turned from "lost" to
"answered within about 6 s"; the page's check of its section 6 and the README's limit then say
the same.

**Not chosen, for now.** A shorter answer timeout for every request: a slow replica would be
asked twice, and a request that is not idempotent cannot be. A retry after a fixed bound below
the visitor's patience: it guesses that patience, and repeats work a slow replica is still doing.

## Addendum (2026-12-21): the router takes the names it knows, and no other

Status: accepted; the owner's decision. It replaces "The app is the first label of `Host`" above.

**The gap.** Any host was taken by its first label, so `web.evil.example` was the app `web`. A web
site can have a name of its own resolved to a box's address (DNS rebinding). Its page, open in a
visitor's browser, then reached the app through that browser as a page of the site's own origin,
and could read every answer: whatever the visitor's LAN can reach, the site could.

**The rule.** Case, port and the root's dot make no difference.

| `Host` | answer |
|---|---|
| `web`, `web.localhost`, `web.home.arpa` | the app `web` |
| `board.local`, a LAN name (0030) | the app that has it, or `404` |
| one of those whose label is no app name (`not_a_name`) | `400` |
| any other host, an IP address too | `421` (RFC 9110, section 15.5.20) |
| none, or several | `400` |

A site cannot have any of the four resolved to a box: `localhost` is the device's own (RFC 6761,
section 6.3), `local` is Multicast DNS's (RFC 6762), `home.arpa` is a home's (RFC 8375), and a
single label is no name of the public DNS a site could hold. The names are the list `NAMES` in
`ingress.rs`; reading them is `bramble-http-wire`'s, shared with `bramble-localhost` (0085).

**What changes for a visitor.** `board.local.`, with the root's dot, is now the LAN name it says,
where it was the app `board`. A box asked by its address alone answers `421`, where it was `404`
or `400`. Nothing in the tree asked by another host.

**What it is not.** It says where a request goes, not who may ask. A client that is no browser
sends the `Host` it likes, and a web site can still make a browser send a request to
`http://web.local/` without reading the answer.

**Not chosen.** A domain of the owner's own (`web.example.org`): a setting of the node's, when
someone needs it; it adds an ending to the list. An IP address, for a mesh of one app: a site's
name cannot be told from it once the address is what the visitor typed, and no address names an
app.

## Addendum (2026-12-23): a replica of another box is live once there is a way to it

**What went wrong.** Just after `host app ... ready=1`, an app whose one replica was on the other
box answered `502` ("no replica could be reached"), and `503` for the 5 s after. The other box's
records had arrived, so its replica was said live at once; this box's router was programmed with
the way there up to 500 ms later, since programs are spaced by that much (`PROGRAM_GAP`). A request
in between failed at once with `net-unreachable`, and the failure left the only replica out for 5 s.

**Now** an endpoint of another box is live once this box's router was programmed with a route to
its owner's subnet, on the LAN or over a tunnel. Until then its `endpoint-live` line, if one is said,
is `live=no reason=no-route`, and `live=yes` is said in the instant the program goes out. A node
given no address between boxes programs no route; the rule does not hold there.

**The only replica is asked again.** Leaving a replica out after a failure sends the next request to
a better one. With no other live, it only turned one failure into 5 s of `503`. So a request sent to
no replica yet may go to one left out, while none is live otherwise. A retry never does: a request
that failed at one replica is not sent on to one that failed before. `endpoint-live` still says
`live=no reason=failed-here` for the 5 s. The cost: a request to an only replica that is really gone
waits for its own failure (the connection timeout, 300 ms) where it was refused at once.

## Addendum (2026-12-28): a visitor who left is known by the end of what it sends

**What went wrong.** 40 `GET /screen` on a workbench (0096), each opened and dropped: from the 32nd on every request at the
machine's loopback was answered `503`, the page's and its keys' too, and four minutes later still. The router read a
request and then no more of its visitor, so it could learn that one had left only by writing. A screen that stands still
is one byte every ten seconds, and even that told nothing: the visitor's connection ends at the box's uplink, which hands
its end on inside, and when a write to it fails later the uplink stops taking bytes and does not end its inside
connection. The router's bytes went into that connection's buffer, 64 KiB, and each one that found room counted as an answer that
moves ([`RELAY_IDLE`](../../components/bramble-node/src/ingress.rs)). The place came back once that buffer was full and
30 s had passed: for a still screen, never. The apps share those 32 places, so theirs were gone as well.

**Now** the router goes on reading from the visitor from the end of its request to the end of its answer, drops what it
reads, and at the visitor's end lets go of it and of the replica's connection in the same instant. It holds at both
listeners and for every app's answers.

**What it asks of a visitor**: to keep its side open until it has the answer. One that ends its sending half first (`nc -N`, a
socket shut down for writing) is taken for gone. nginx before a server behind it and Go's HTTP server do the same; no browser ends its half first, and
nothing in this tree did towards this router. An answer that is whole already is still written to its end.

**Not chosen**: a shorter time without a byte, which would end what is only quiet; more places, which would run out later; signs of
life by each app, which every app would have to know about, and which did not help here. The uplink is wasmnet's: that
it ends the inside connection when the host's fails is worth mending there too, for programs behind it that only write.

## Addendum (2026-12-28): the last replica is waited for

**What went wrong.** On a phone a browser starts beside the box, and for a moment the box has little of the processor. An app that ran answered `502`
("no replica could be reached"). For the workbench, which is sent to as an app's one replica is, the lines said why: `connect timed out` after 571 and 593 ms.
Its device was there and slow, and 300 ms is little. A box alone, which most phones are, has one replica of each app.

**Now** a replica is given 300 ms to connect while another is left to try, as before, and the last one 3 s
([`LAST_CONNECT_TIME`](../../components/bramble-node/src/ingress.rs)). Whether another is left is decided when the 300 ms are over, by the same rule that would pick it. So a
request costs at most 300 ms for each of two silent replicas and 3 s for the third. One that refuses the connection is still told at once.

**A slow connection no longer counts as a failure** of the only replica: it is not left out, and the box's own list of apps does not call it gone for 5 s. One that
was not reached in 3 s is left out as before, which keeps no request from it while no other is live (above).

**The cost**: a request whose last replica is really gone is told after 3 s and not after 0.3, and holds one of the router's places as long.

**Not chosen**: more than 300 ms for each replica, which every request to a box just gone would pay; a second connection after 300 ms, which asks more of
a device that has too much to do; going back to one of those that were silent when the last is too, which would need its connection kept beside the other's.
