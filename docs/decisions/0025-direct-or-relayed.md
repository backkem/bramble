# 0025. Direct or relayed: reach records, a tunnel per pair of boxes, a relay each node chooses

Status: accepted for the "direct or relayed" rung (`PLAN.md`, "The between-sites ladder").
Builds on 0019 (system addresses, tunnels on the box's router, the entry and contact tunnels)
and 0021 (links on `karyon_p2p`), and on 0015 (the box's router, its routes from the map). The
record and the rules are in `docs/protocol.md` ("App network": "Records", "Pair tunnels and
paths").

## Context

After 0019 a newcomer at another site reaches the mesh through one tunnel: its contact tunnel to
the reachable box's entry tunnel. Every newcomer uses that one entry tunnel, so a second newcomer
takes it over and the first loses its path; and two newcomers at two other sites have no way to
each other at all. This rung settles which tunnels exist between sites and which way traffic
goes: directly between two boxes where their home routers let a hole be punched, through a
reachable member where they do not, switched as tunnels come up and go down.

```text
          site 0 (reachable)                         site 1                    site 2
  n0 ─ r0 ── gw0 203.0.113.1 ═══╗           gw1 203.0.113.2 ── r1 ─ n1  gw2 203.0.113.3 ── r2 ─ n2
     udp 6081 forwarded         ║  wan        masquerade                 masquerade
                                ╚═══════════════════╩═════════════════════════╝
  r0: p-<n1> ◀══════════════════════════════▶ r1: p-<n0>
  r0: p-<n2> ◀═════════════════════════════════════════════════════════▶ r2: p-<n0>
                                             r1: p-<n2> ◀═════════════▶ r2: p-<n1>  (if punched)
  n1 → n2: over p-<n2> while it is up (direct), else over p-<n0>, which r0 forwards over p-<n2>
```

The simulated home routers follow RFC 4787: with endpoint-independent mapping (wasmnet's
default) two boxes that check each other at once punch through; with address-and-port-dependent
mapping ("symmetric") they never do. By decision (`PLAN.md`) these two cases cover the
controller's paths; no matrix of translation behaviours is built here.

## Decisions

### Where a box can be reached: its reach record

A box at a site of its own (it has a system address and an outer address or a contact)
publishes, once it is a member, a **reach record** under its owned key `reach`
(`bramble_appnet::Reach`): one to four endpoints of its router as seen from outside its site,
each **given** (config `outer`: a port forward or a public address, which anyone reaches) or
**reflexive** (as another box's router saw it answering a check: the `tunnel-reflexive` events of
its tunnels, the entry tunnel's aside). A box with a given endpoint is **reachable** and may
relay. The record is written again whenever what the box would write differs.

```text
 reach = version (u8, 1) · count (u8, 1 to 4)
         · count × (kind (u8: 1 given, 2 reflexive) · family (u8: 4 or 6) · address (4 or 16) · port (u16, BE))
```

Canonical (strictly ascending, no port 0, no unspecified, loopback, multicast, broadcast or
IPv4-mapped address); golden vectors and round trips in `bramble-appnet`.

Not chosen:

- **The network record, version 3**, with the endpoints in it. The network record is fixed for a
  box's membership and every box reads it for the app routes; a reflexive endpoint moves with
  the home router's mappings. Apart, a box that is not between sites writes nothing new, and the
  network record's bytes (and every other scenario's) are unchanged.
- **Candidates exchanged per pair over links**, as ICE's signalling does. The shared map already
  reaches every member, and a box's outer endpoints are the same whoever asks (under
  endpoint-independent mapping; under the other kind no published endpoint helps, and the relay
  does).

### At one place, or at another

Two members are **at one place** when their reach records share an address: one router in front
of both. Such a pair gets no tunnel (they share a LAN and link over it, as before 0019). A member
that published no reach record gets a pair tunnel only from a reachable box, which waits for it
to check in.

Not chosen: comparing LAN prefixes or transit addresses, which homes share (0019). Known
limit: two sites behind one carrier-grade NAT show one address and are taken for one place.

### A tunnel per pair of boxes

Every member at a site of its own keeps one **pair tunnel** per other member at another place,
on its router:

- name `p-` and the first 15 bytes of the other's node id in hex (32 characters, the router's
  longest name); id from SHA-256 over a domain and both node ids, lower first, 24 bits, the same
  at both ends (`bramble_appnet::pair_tunnel_id`); its own transit address per tunnel;
- as candidates, the other's reach endpoints; new ones are given to it as they are published
  (`tunnel-peer`);
- **both ends check each other at once**, so under endpoint-independent mapping each end's
  checks open its own home router for the other's: a hole punched with no signalling beyond the
  map;
- liveness `keepalive` 500 ms, `dead` 1.5 s (the router's defaults are 25 s and 80 s): see
  "Who notices";
- inbound, only TCP to a system address at a member's link port (`tcp to fd62:7261:6d00::/48
  dport <port>`, one rule per link port among the members, changed in place when a member with a
  new one comes), and answers: a box's own node and the nodes it relays to, nothing else;
- a pair tunnel that fails is removed and added again with every place it was given: after 5 s,
  and while it has never been up, after a wait that doubles each time up to 60 s;
- the newcomer's **contact tunnel is removed for good** once its pair tunnel to its contact is
  up. The entry tunnel is then free for the next newcomer (which takes it over, as before, but
  now harmlessly: the scenarios show the second newcomer roaming it 1.1 s after the first left
  it).

Not chosen:

- **A tunnel added only by the lower id** (or only by the reachable end): both ends must send
  for a hole to open through two filtering home routers.
- **Reusing the entry tunnel for members**: it is keyless and any newcomer, or outsider, moves
  it (0019).
- **Keys on pair tunnels**: they need a key agreed per pair of boxes; still later (`PLAN.md`).

### Who notices that a path died: the router's tunnel

A pair tunnel notices a silent peer after `dead` (1.5 s, checks every 500 ms, karyon's pings
in between keep it fed too) and reports `tunnel-down`; the node moves the route at once. karyon's
keep-alive notices a dead *session* after 4 to 6 s (0021), but cannot tell a dead path from a
dead peer and never notices that a path came back. The router knows both. The cost is a STUN
check each way every 500 ms per pair tunnel that is up.

### Paths, chosen by each node from what its router says

For each member with a pair tunnel, a node routes the member's system address (a /128):

- over the pair tunnel while it is up: **direct**;
- else over the pair tunnel to the **relay**: the reachable member of lowest node id whose pair
  tunnel is up (a deterministic choice every node makes alone);
- else not at all: **none**.

Each change is a `path` line. The routes over tunnels go with the router (`tunnel-routes` in
`bramble:node/fabric`'s `router`), after the tunnels' own routes, in one `routes-replace`: a route
moves from one tunnel to another in one command, and a path that changed is programmed at once,
without the 500 ms gap that map changes wait. **A relay does nothing of its own**: its router
forwards at layer 3 between its pair tunnels by the routes its node already keeps for every
member. When a member's path opens (it had none, or a new tunnel), the node dials it again soon,
its backoff started over: a dial that failed while there was no way waits no longer.

Not chosen:

- **Relaying outer datagrams** (TURN): wasmnet's router has none, and layer 3 over the relay's
  own tunnels needs nothing new. The relay sees the inner packets (they are keyless anyway).
- **A relay agreed per pair**, or chosen by the relay: each end chooses from its own view; with
  one reachable member they agree, and with several they may choose different relays, which
  still works (each relay forwards by its own routes).
- **Multi-hop routing** through members that are not reachable: not needed while a mesh with no
  reachable member is out of this ladder (`PLAN.md`).

### What changed in `bramble:node/fabric`

- `router.tunnel-routes: list<tunnel-route>` (destination, tunnel name).
- `tunnel.inbound` is a list of `tcp-to { destination: prefix, port }` (was one address and
  port); the same tunnel added again with other rules has them changed in place
  (`allow-remove`, `allow-add`).
- `tunnel.liveness: option<liveness>` (`keepalive-ms`, `dead-ms`).

The node still imports nothing wasmnet-specific beyond 0021's `TCP_NODELAY`.

### What the next rung (app subnets across sites) needs from this

- **The same paths for app subnets**: each member's app subnet routed like its system address
  (direct, relay, none), instead of the network record's transit address, which is skipped today
  for a member whose transit equals this box's own (0019). The routes are computed in one place
  (`Tunnels::routes`) and go with the router already.
- **Filters that let app traffic through** pair tunnels: today only TCP to system addresses at
  link ports passes. The app network's flows (layer 3 between replicas, the layer 7 router's
  requests) need rules by app subnet; a relay needs them for the members it relays to.
- **The tunnel MTU** (1464 over IPv4, less with keys) for app packets, which are larger than
  link frames; MSS clamping covers TCP.
- Keys on tunnels before app data crosses the Internet in the clear (wasmnet has them: ESP with a
  key per tunnel; the pair needs a key agreement).

## Scenarios on wasmnet

`scenarios/src/wan.rs` gains a third site (`third_at`: box 2 behind `gw2` at 203.0.113.3, the
same LAN ranges again, box 0 as its contact, its own invite), symmetric home routers for sites
1 and 2 (`symmetric`: `nat.mapping = address-and-port-dependent`), and a cut of the path between
sites 1 and 2 (`cut`: allow rules on `gw1`, added and removed by the router's commands between
runs, pass UDP only to and from site 0). Internet cables 10 ms each way. Box 1 is added at 2 s,
box 2 at 4 s. Each at RNG seeds 1 and 2, twice per seed, with identical journals, captures and
disks (`scenarios/tests/wan.rs`):

| Scenario | What it shows |
|---|---|
| *three sites that punch through talk directly* (`wan-direct`) | both newcomers join through box 0; each retires its contact tunnel once its pair tunnel to box 0 is up; boxes 1 and 2 first reach each other through box 0, then their own pair tunnel comes up and both go `direct`; UDP flows between 203.0.113.2 and 203.0.113.3; the three maps are one, with three reach records (box 0's given, the others' reflexive) |
| *symmetric routers fall back to the relay* (`wan-relay`) | the pair tunnel between boxes 1 and 2 fails at both ends and never comes up; both route through box 0 (`via=relay relay=<n0>`); their link comes up through it; the maps are one |
| *a cut moves traffic to the relay and a heal moves it back* (`wan-cut`) | direct before the cut at 12 s; `relay` once the pair tunnel goes down; `direct` again after the heal at 22 s |

The four scenarios of 0019 still pass; their journals change where a newcomer becomes a member
(its reach record, its pair tunnel to box 0, the contact tunnel removed: `wan-join` now holds 6
map entries, and `wan-contact-retry` adds the contact tunnel once more by the retry's
remove-and-add).

## Measures

Virtual time, RNG seeds 1 and 2, Internet cables 10 ms each way.

| What | Seed 1 | Seed 2 |
|---|---|---|
| box 1: joined; its pair tunnel to box 0 up and its contact tunnel removed | 2,529 ms; 2,968 ms | 2,468 ms; 2,658 ms |
| box 2 (added at 4 s): joined; its pair tunnel to box 0 up | 4,454 ms; 4,644 ms | 4,514 ms; 4,952 ms |
| *wan-direct*: box 1's first path to box 2 (relay), then direct at box 1 / box 2 | 4,924; 4,968 / 5,014 ms | 4,908; 4,972 / 4,972 ms |
| *wan-direct*: link between boxes 1 and 2 up | 5,135 ms | 5,100 ms |
| *wan-direct*: the three maps equal from (after box 2 was added) | 4,924 ms (924 ms) | 4,908 ms (908 ms) |
| *wan-relay*: through box 0 from; link between boxes 1 and 2 up | 4,924 ms; 5,267 ms | 4,908 ms; 5,188 ms |
| *wan-relay*: datagrams between sites 1 and 2 in 14 s (checks that failed, retried at 5, 10 s) | 320 | 320 |
| *wan-cut*: the cut at 12 s seen (`tunnel-down`), path `relay`, at box 1 / box 2 | +1,086 / +1,490 ms | +1,494 / +1,516 ms |
| *wan-cut*: the link between boxes 1 and 2 lost (`link-down`); up again through box 0 | +3,423 ms; +3,843 ms | +3,388 ms; +3,820 ms |
| *wan-cut*: the heal at 22 s: path `direct` again at box 1 / box 2 | +372 / +34 ms | +138 / +60 ms |
| the composed node, `node-bramble-node.wasm` | 7,075,986 bytes (+225,925 against 6,850,061 before) | |
| the fabric adapter, `bramble-fabric.wasm` | 362,365 bytes (+14,382) | |
| fuel | not measured; no budget changed | |

How long a heal takes depends on where the pair tunnel's retry falls: a tunnel that went down
probes for 2 s, fails, and is added again 5 s later for 2 s more. The heal at 22 s fell in that
window at both seeds (the re-added tunnels probed from 20.1 and 20.5 s), so the path came back in
34 to 372 ms. A heal just after a window closes waits for the next: up to 5 s plus a round trip.
At seed 1, box 1's tunnel had failed again at 22,086 ms and came up at 22,372 ms on box 2's
checks: a failed tunnel answers a check from a place it knows, and the other end's answer
brings it up.

With the router's liveness at 1 s and 3 s (tried first), the cut was seen 2.6 to 3.0 s after it,
and the link was lost at +4.4 s all the same; the heal came back in 34 to 130 ms.

## Findings

- **The link does not survive a path change.** The route moves to the relay 1.1 to 1.5 s after
  the cut, but the link's TCP connection is in retransmission backoff by then, and karyon's
  keep-alive (three pings of 1 s) ends the session about 3.4 s after the cut; the nodes dial
  again through the relay and link 0.4 s later. Faster liveness moved the switch earlier but not
  the loss. What would keep the session: a switch before TCP's first retransmission, a
  retransmission prompted by the route change (the netstack does not do that), or karyon's
  keep-alive tuned per link (its item 8 in 0021). Parked.
- **A path first goes through the relay** until the pair tunnel between two newcomers comes up:
  20 to 370 ms here. The later newcomer knows the earlier one's reach record as it joins and
  adds its end at once; the earlier one adds its end only when the later one's record reaches
  it (at box 1, 394 to 470 ms after box 2 joined), and the punch needs both. Harmless;
  the routes move in one command.
- **The entry tunnel is free again** once a newcomer's pair tunnel to its contact is up: box 1
  left it at 2,968 ms and box 2's first check roamed it at 4,064 ms (seed 1). Two newcomers that
  arrive closer together than that still share it for a while, as in 0019.
- **A relay whose own pair tunnel to the destination is down** sends relayed packets by its
  remaining route, the entry tunnel's whole system prefix, to whoever is on the entry tunnel.
  The filter at the far end drops what is not TCP to a link port, and the link handshake proves
  node ids, but the packets go astray. Not reached in these scenarios. Parked.
- **Place by address** takes two sites behind one carrier-grade NAT for one; their boxes then
  get no tunnel and no path to each other. Parked with the first real host wiring.
- **Pair tunnel ids are 24 bits** and a router refuses a second tunnel with an id it has; with
  `n` peers the chance of a clash on one router is about n²/2²⁵. The fabric sends commands
  without reading their answers, so a clash would show only as a tunnel that never comes up.
  Parked.
