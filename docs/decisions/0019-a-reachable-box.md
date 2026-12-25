# 0019. A reachable box: routes by command, tunnels on the box's router, system addresses, an entry tunnel for newcomers

Status: accepted for the "a reachable box" rung (`PLAN.md`, "The between-sites ladder"). Builds
on 0008 (the node and its links), 0015 (the app network, the box's router) and 0017 (the app
host, `bramble-fabric`). The records and rules are in `docs/protocol.md` ("App network",
"Tunnels", "System addresses").

A **site** is a place whose boxes share a LAN, behind its own router (`docs/glossary.md`).

## Context

Boxes at two sites must link. In simulation the link between two fabrics is a wasmnet tunnel
port on the box's own router: UDP between the two routers' outer addresses, found and kept open
by STUN checks, through the sites' address-translating routers. The router keeps the tunnel;
Bramble's system components decide which tunnels exist and where traffic goes. This rung has
one reachable box (its home router forwards the tunnel's UDP port to it) and one newcomer
behind a translating router, which joins the mesh across the tunnel.

```text
  site 0 (reachable)                          Internet                 site 1 (translated)
  n0 ─ lan0 ─ gw0 ══ 203.0.113.1 ═════════════ wan ═══════════ 203.0.113.2 ══ gw1 ─ lan1 ─ n1
  │    │ 10.0.0.0/24  udp 6081 forwarded                     masquerade           10.0.0.0/24 │
  └ s0 ┴ r0 (box router) to r0                               (EIM, APDF)    r1 (box router) ┴ s1 ┘
         tunnel `entry` (idle) ◀════════ Geneve and STUN in UDP ════════▶ tunnel `contact`
  n0's system address fd62:7261:6d00::1                     n1's system address fd62:7261:6d00::2
```

Both sites use the same LAN ranges on purpose (10.0.0.0/24 and fd00:1a::/64, with the same
addresses for the box at each).

## Decisions

### Routes change by command, not by recreating the router

Until now every route change recreated the box's router (0015, gap 18): wasmnet's router read
its routes once. wasmnet's router now takes commands (`wasmnet:control/commands`), and a
controller sends them with `wasmnet:infra/devices.control`. A tunnel lives on the router, so
recreating it would drop every tunnel.

`bramble-fabric`'s `program-router` applies the router's spec with its ports and their
addresses and **no routes**, which is the same spec for every table (a no-op once the router
exists), and then sends `routes-replace` with the whole static table through `devices.control`.
Both are queued at the caller's position, in that order, so the routes reach a router created in
the same call. The node still asks for the whole router; it does not compute a difference, and
the router's command is all or nothing. Only a new address on a port recreates the router. (When that
happens, and what it ends: the addendum of 2026-12-23.)

### A node's address across sites is assigned, not derived

Nodes on one LAN link over IPv4 addresses from `peers`. Two sites may use the same LAN ranges,
so across sites a node needs an address no other box has. As in ordinary infrastructure, such an
address is **assigned** (or drawn at random) and **looked up**, not computed from identity:

- **The system network.** A prefix reserved for it, apart from the app network:
  `fd62:7261:6d00::/48` (`bramble_appnet::system_prefix`), a fixed unique local /48 chosen for
  Bramble. Each box has one **system address** in it, a /128, and its node takes links there
  (config `system`, `[fd62:7261:6d00::1]:7000`).
- **Who assigns it.** The host, when it creates the box. In the simulator it is explicit
  configuration of the box device, so runs are deterministic. On a real host it will be drawn at
  random once, at install, and kept with the box's state; not built here.
- **Lookup by node id.** The node publishes its system address and link port in its network
  record (`net`, version 2, below), so every member finds every other member's by node id, and
  dials it as it dials a configured peer (`Request::Reach`). Two members publishing the same
  address are reported (`system-conflict owner=<id> address=<address>`) and nothing cleverer is
  done, as with an invite token used twice.
- **Where the node holds it.** wasmnet's netstack takes its addresses from its config, one
  global IPv6 address per port, and several ports. The box device has a second port, its
  **system interface** (`port1`): the system address as a /128, and one route, the whole system
  prefix via `fe80::1` on that port. It is cabled to a switch of the box's own, its **system
  segment** (`s<i>`), and the box's router has a third port there, its **system port** (port 2,
  link-local `fe80::1`, `bramble-fabric`'s `system`), with a route to the node's system address
  on it (`<address>/128 port 2`). So the node's LAN port and its addresses are unchanged, and
  the app segments never carry system traffic.
- **Same-LAN links are unchanged** in this rung: IPv4 peers from config. All node links could
  move to system addresses later, with the LAN path chosen by routes rather than by the dialer.
- **Later**: a name per node, resolved from the shared map (`PLAN.md`).

Not chosen: an address derived from the mesh and the node id. The netstack cannot take an
address after the device starts, and the mesh id is known only after `claim` or `join`
(wasmnet gap 36 below: not needed after this decision). Not chosen: each site's LAN prefix,
routed across tunnels: homes do share ranges (`fd00::/64` is a common default), as the scenario
shows.

### The network record, version 2

```text
 net = version (u8, 2) · subnet length (u8) · subnet (16) · transit (16)
       · system (u8: 0 none, 1 one follows) · [address (16) · port (u16, BE)]
```

35 bytes, or 53 with a system address, which must lie in the system prefix, not be the prefix's
own address, and have a port other than 0. Version 1 (34 bytes) is no longer read: disks start
empty in every scenario. Golden vectors in `bramble-appnet`.

### Tunnels on the box's router, through `bramble:node/fabric`

`bramble:node/fabric` gains:

- `add-tunnel(tunnel)`, `remove-tunnel(name)`, `add-tunnel-peer(name, endpoint)`: the router's
  `tunnel-add`, `tunnel-remove` and `tunnel-peer`, through `devices.control`. A tunnel carries
  its **routes** (`route-replace <prefix> tunnel <name>`, kept in every later `routes-replace`)
  and optionally an **inbound rule** (`allow-add <name> tcp to <address>/128 dport <port>`).
  Keyless: keys on tunnels need a key agreed per pair of boxes, later.
- `tunnel-events(since)`, **async**: waits with `wasmnet:infra/changes.wait-any`, following the
  router with the filter of the tunnel kinds it reads, and returns them as typed changes with
  the cursor to go on from and how many the router's ring dropped. No polling.
- `tunnels()`, **async**: the router's `tunnels` listing, through `devices.control` with a
  request id, `changes.wait` until the answer has come, and `devices.control-answer`. The node
  asks for it when the router's ring dropped events it had not read.
- The router's port 0 may have an IPv4 address and an IPv4 default route (`ipv4`,
  `ipv4-gateway`) for the tunnels' outer packets, and a system port (`system`).
- A router may be made before the box knows its subnet: a newcomer needs its tunnel before it is
  a member. When the subnet comes, the router is recreated once with its segment address, and
  `bramble-fabric` adds back the tunnels it added, with their rules, routes and peers.

The node imports nothing wasmnet-specific still. The parsing of events and answers is in
`bramble-fabric`'s `tunnel.rs`, tested natively and inside wasmtime against the router's own
formats and the lines of this rung's runs.

### How the reachable box accepts a first tunnel from a box it does not know

A wasmnet tunnel answers only checks that carry an id it has, so the reachable box must hold a
tunnel before the newcomer's first check arrives, without knowing who will come.

- **The entry tunnel.** A box that is told it is reachable (config `outer`: its outer address
  and port, which its owner set up as a port forward or a public address) keeps one tunnel,
  `entry`, on its router once it is a member: keyless, **idle** (no candidates), with id
  `SHA-256("bramble-appnet entry tunnel" 0x00 · its node id)`, 24 bits, never 0. An idle tunnel
  learns its peer from the first check it receives, answers it, and checks back: both ends come
  up within a round trip.
- **Return traffic.** The entry tunnel carries the whole system prefix (`fd62:7261:6d00::/48
  tunnel entry`): a newcomer, which the box does not know yet, is answered through it. The box's
  own system address is routed more narrowly, on its system port.
- **The filter.** Inner packets that arrive through the entry tunnel pass only as TCP to the
  node's system address and link port (`allow-add entry tcp to <system>/128 dport <port>`), and
  as answers of flows that left through it. Everything else is dropped by the router and
  journalled (`filter-drop`).
- **The contact.** A newcomer is given, beside its invite, a **contact**:

  ```text
  <node id>@[<system address>]:<link port> via <outer address>:<port>
  8a88e3dd…@[fd62:7261:6d00::1]:7000 via 203.0.113.1:6081   (the node id is 64 hex digits)
  ```

  It carries exactly what the newcomer cannot look up before it is in: the node id (from which
  the entry tunnel's id comes, and which the link handshake proves), the system address and
  port (the map holds them, but the map is reached only through a link) and the outer address
  (where the tunnel goes). One line, canonical (one text per contact). Not chosen: the outer
  address alone, with the system address looked up after the first link (there is no first
  link without it); a host name (no resolver in the path). The invite's bytes and
  `bramble-membership` are unchanged; folding the contact into the invite is a later decision.
- **Who adds which end, when.** The reachable box adds `entry` once it is a member, on the router
  it makes then, with its segment: that router is never made again, so a newcomer already
  connected never waits for a keepalive (the weak spot of the first part). The newcomer makes its
  router at boot without a segment, adds `contact` (the contact's entry id, the outer address as
  its one candidate, a route to the contact's system address) and dials the contact's system
  address. Its own router is recreated once, when it becomes a member; `bramble-fabric` adds
  `contact` again and the tunnel is up again within a round trip (46 ms in the scenario), with
  the link kept. A `contact` tunnel that fails (20 rounds of 100 ms without an answer) is removed
  and added again 5 s later.

**What an outsider who knows the contact can do before the handshake**, now that node links
cross the tunnel:

- bring the entry tunnel up and exchange checks and Geneve packets with the reachable box's
  router;
- through it, reach **only the node's link port** at its system address, where it can complete a
  link handshake under any key it holds and, if it knows the mesh id, learn the grant set (what a
  non-member on the LAN can already); it cannot join without an invite. Not the store interface,
  not the app segments, not other members: `wan-outsider` shows the router dropping a `GET` to
  the store interface on the same address (`filter-drop proto=tcp src=[…:99::2]:49152
  dst=[fd62:7261:6d00::1]:8080 port=entry`) while the link port answers;
- **occupy or flap the entry tunnel**: a keyless tunnel moves its peer to any endpoint that sends
  a check with its id (`tunnel-roamed`), so an outsider sending checks takes the entry tunnel
  from a newcomer, and two senders make it move back and forth. A newcomer cannot come in while
  that goes on, and a member still on the entry tunnel loses its path. A key on the entry
  tunnel does not help (an outsider would have it from the contact); several entry tunnels, or
  an entry id per invite, would;
- read and change everything that crosses a keyless tunnel, if on the path; the node's link
  handshake still authenticates node ids (0008, with its limits).

**Not in this rung: a tunnel per pair after joining.** The newcomer stays on the entry tunnel.
That is right for one newcomer; a second one takes the entry tunnel over (it roams) and the
first loses its path until it comes back. The tunnel per pair needs to know which members are at
other sites and where they are reached, which is the next rung's ("Direct or relayed": boxes
publish where they are reached in the shared map). Likewise app subnets are not routed across
sites yet: a member whose transit address equals this box's own (another site with the same
LAN) gets no route.

### Not chosen

- **Recreating the router with tunnels in its config**: every route change would take every
  tunnel down.
- **Polling the router's `tunnels` listing**: `changes.wait-any` wakes the follower in the instant
  of the event.
- **A tunnel id chosen by the newcomer**: the reachable box's router answers no id it does not
  have.
- **Pre-made tunnels per invite** on the reachable box: any member may issue an invite and the
  reachable box does not see it.
- **The system address on the node's LAN port or on its app segment**: a port has one global
  IPv6 address, and on the app segment every app replica would reach every node's link port.

## Scenarios on wasmnet

`scenarios/src/wan.rs` builds two sites on one simulated network (not wasmnet's "sites"
feature): per site a LAN switch `lan<i>`, a home router `gw<i>` (wasmnet's router: `10.0.0.254`
on the LAN, `203.0.113.<i+1>` on the Internet switch `wan`, `masquerade` with wasmnet's default
mapping and filtering; `gw0` also forwards UDP 6081 to box 0's router), a box `n<i>` with its
router `r<i>`, app segment `a<i>` and system segment `s<i>`. Cables inside a site 500 µs one
way; each Internet cable 10 ms. Box keys are fixed, so box 1's contact names box 0's node id.
Box 0 is claimed at 100 ms; box 1 is added at 2 s. Each runs at RNG seeds 1 and 2, twice per
seed, with identical journals, captures and disks (`scenarios/tests/wan.rs`):

| Scenario | What it shows |
|---|---|
| *a tunnel through two home routers* | `entry` is added on the router n0 made as a member (never without its segment); `contact` at 2 s; up at n1 at 2,088 ms, at n0 at 2,110 ms, each with the other's outer address as its peer; between the sites only UDP between the two outer addresses on 6081 |
| *a newcomer joins across the tunnel* | n0 invites at 200 ms; n1 is given the invite at 2.1 s, dials `[fd62:7261:6d00::1]:7000` through the tunnel, joins at 2,484 ms (2,463 at seed 2); both hold the same grants and the same map (4 entries: each box's facts and network record, each record naming its system address); n0 dials n1's system address from the map, and the duplicate link settles |
| *a contact that answers no one yet* | n1 at 0, n0 claimed at 4 s: n1's contact fails at 2.0 s, is added again at 7.0 s, up at 7,046 ms; n1 joins at 8,829 ms (9,127 at seed 2) |
| *an outsider at the entry tunnel* | a router at 203.0.113.3 with a tunnel of the entry id; its client's `GET` to n0's store interface at the system address times out, dropped at `r0` by the entry tunnel's filter; its `GET` to the link port reaches the node (an answer the client calls malformed: the node's hello) |

## Measures

| What | Measured (RNG seeds 1 and 2) |
|---|---|
| a route change while a request crosses the router every 20 ms (*a replica's box is unplugged*, n0's changes at 34.3 s and 40.9 / 40.2 s): slowest request sent in the next 300 ms | recreation: 14 ms and 20 ms; by command: 14 ms and 14 ms |
| captures of n0's router over that run | recreation: 8 files; by command: 2 |
| contact tunnel added to up, through both home routers, 10 ms each way | 88 ms at the newcomer; 110 ms to the reachable end's `tunnel-up` |
| **the newcomer's boot to a converged map across the two sites** | **746 ms** (seed 1), 725 ms (seed 2): tunnel up at +88 ms, link and join by +484 / +463 ms, the last map change at +746 / +725 ms |
| the same when the contact is first unreachable | the map converged at 9,983 / 10,281 ms, 2.8 / 3.1 s after the tunnel came up (dial backoff, up to 5 s, then the join) |
| the newcomer's router recreated when it becomes a member | contact tunnel up again 46 ms later; the link was not lost |
| fuel | not measured; no budget changed |

Every earlier scenario passes. Their journals change where a router was programmed (an
`infra-control` and the router's route lines in place of a recreation) and in the network
records' bytes (version 2); the routers' captures are no longer split.

## Gaps in public wasmnet

Numbered on from 36.

36. **A running netstack cannot take an address**, and no component composed with it can add one
    (no `reconfigure` export, no SLAAC, no address interface in `wasmnet:sockets-ext`). Not
    needed by Bramble after this decision (system addresses are assigned when a box is
    created); still absent.

## Addendum (2026-12-23): one router per start

**What went wrong.** A node with an HTTP edge device or a meeting device asked for its router at its
start, without the segment's address, since a box in no mesh needs its way out too (decision 0090).
500 ms later it asked for the router a member has, with that address. An address on a port recreates
the router, and every connection through the first one ended without a word to either end. At a start
those were the meeting's connections to the relay. With a relay on the same machine they were done
by then; with one 15 ms away they were not, and the door waited out its own bounds (5 s, then 2 to
16 s) before it called again. A page asked for in that half second was lost the same way.

**Now** the node asks for its router once gossip has said who the members are. Gossip says that
within the boot, from the node's own files, also when there are none. So a member's first router
has everything, and a box in no mesh gets the one without the segment in the same instant. There is
no wait in place of the second program.

**When a box becomes a member while it runs, or stops being one**, its router is still replaced, once.
That program no longer waits for the gap between programs (500 ms), so it goes out in the instant of
the entering, before the meeting is handed the signaller root and opens its own connections to the
door (read from the lines of a box that joins). Route changes keep the gap: they end nothing.

**Measured** with the Android app's node on a PC, the other box a `brambled`, over a relay on the
loopback address and the same relay 15 ms away each way. "Up" is the first `health ... state=up` of
the other box after the start.

| Ten starts each | before, 0 ms | now, 0 ms | before, 15 ms | now, 15 ms |
|---|---|---|---|---|
| the other box up after | 1.12 to 1.20 s | 1.13 to 1.58 s | 8.69 to 18.03 s | 1.21 to 2.52 s, once 4.26 s |
| a page asked from the first moment answers `200` after | 10.56 to 10.68 s | 0.26 to 0.51 s | 10.55 to 10.57 s (eight starts) | 0.25 to 0.26 s |

Before, that page's first `503` was followed by a request that hung for 10 s. In the eighth of
those starts at 15 ms the other box was not up within 120 s, and the measure ended there. Now the
page is answered `503` or `200` each time, never left hanging.

**What a start still waits for** (corrected: this first said that a tunnel that comes up could make
its box's dial due at once. The node does that already, by `Request::Reach` when the tunnel's route
is new). From the lines of the 42 starts measured of this build:

- *The first question.* The home router asks by ARP for the other place's router before the meeting
  has linked the two, and then only once a second. So the tunnel is up 1.05 to 1.6 s after the
  start, and three times of the 42 at 2.1 to 2.3 s. The meeting device's bridge drops a broadcast
  it has no link for; holding the last one and sending it on the first link that opens would be a
  few lines there (`components/bramble-meeting/src/bridge.rs`). Not built.
- *Once, 2 s more.* In the start of 4.26 s the tunnel was up at 2.1 s and the link came at 4.2 s,
  where the others took 5 to 660 ms. Suspected, not shown: a dial already under way when the way
  opened, which the node leaves alone (`Host::add_target`) until karyon gives it up. It ends by
  itself, and was not followed further.

**A box started again at once.** A box that is stopped and started again within about 6 s
meets its own old session at the other box, which holds it until its keepalive gives up. karyon
settles the two as it settles any duplicate, by who dialed and by a key both ends know, not by
which is alive; when the dead one is kept, each new dial is closed until it ends. Of twenty starts
3 s after a stop, at 15 ms, thirteen were up in 1.17 to 2.90 s, seven in 4.53 to 5.48 s.
The measures above leave 8 s between a stop and a start. A box stopped in order closes its
links since, so the others let go of them at once (decision 0063, addendum of 2026-12-23): then
twenty of twenty in 1.12 to 1.38 s. One that lost its power still meets its old session.

**Gap 62: a SYN on a connection still held gets no answer.** A router's replacement also explains
connections that hung instead of failing. The new router's port translation starts at the same port
again (49152), so its first connection to a node can carry the same two addresses and ports as one
the node still holds from the old router. RFC 9293, section 3.10.7.4, answers such a SYN with a
challenge ACK, upon which the caller resets the old connection and its next SYN connects; in
TIME-WAIT it may be taken as a new connection. wasmnet's netstack answers nothing: smoltcp's
`process` (`third_party/smoltcp/src/socket/tcp.rs`, "expecting an ACK") drops every segment without
an ACK once a connection is past its first SYN. Tried in the netstack's own simulator: with the old
connection in TIME-WAIT the new one connected after 15 s, with one never closed it did not connect
at all, and the uplink gives up after 10 s. With one router per start it no longer happens at a
start; it still can when a box enters or leaves a mesh. The mend, the challenge ACK, is wasmnet's;
Bramble has it once its pinned revision does.
