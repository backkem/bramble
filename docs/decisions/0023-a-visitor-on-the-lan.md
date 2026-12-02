# 0023. A visitor on the LAN: a front per site, with one address and one name, held by a live box

Status: accepted on 2026-11-30 for rung O4 ("The opening-up ladder", `PLAN.md`). Built on
2026-12-01: decision 0030 records the build, what it settled that this record left open (the LAN
name as an annotation of the Deployment, the front fact, the ranking's bytes, a box that has just
become a member waiting to hear its site), its measures and its findings.
The build follows O3, since both change what a box puts on its site's LAN and how a request
finds a replica. Builds on 0015 (the app network, the layer 7 router), 0017 (the app host,
devices a box creates through `wasmnet:infra`), 0018 (Pages and how it is reached), 0019 (sites,
system addresses) and 0022 (the playground; "the visitor is on a LAN").

## Context

**How a client reaches Pages today.** In `scenarios/tests/pages.rs` the visitor `c1` is a
client device on the LAN switch. It is configured with one box's IPv4 address and the layer 7
router's port (`ingress_addr(r[3])`, `10.0.0.4:80`) and names the app in `Host` (`host=site`).
That box's layer 7 router sends the request to a live replica on any box, retries another
replica when one does not answer within 300 ms, and hands on a replica's `503` (0015, 0018). So
the replicas behind the router fail over; **the box the visitor talks to does not.** If it is
unplugged, every later request from that visitor fails until someone gives it another address.
No name is resolved anywhere: no box answers a name, and the client device dials literal
addresses.

**What the target promises.** `docs/target/README.md`: "A visitor on the home LAN reaches the
site by name, and still does when the box that answered is gone" (not designed). The mock-up's
address bar says `http://noticeboard/`; its script keeps one box as the visitor's "entry" and,
when that box does not answer, simply tries the next. A browser does not do that by itself.

**The visitor.** A laptop or phone on the home LAN with a browser, nothing installed and nothing
configured. It got its address and its DNS server from the home router's DHCP. It resolves names
through its operating system: `.local` names by Multicast DNS on macOS, iOS, Windows 10 and
later, recent Android, and Linux desktops with nss-mdns; other names through the home
router's DNS. Its browser keeps a resolved name for about a minute and keeps idle connections
open for reuse. Those are common behaviours, assumed here, not measured.

**Constraints.** The mesh's part is components on the fabric, the same on every host
(constraint 1); what a real LAN must do is a need on the real-host wiring, listed below. No box
may be the one that answers. Serving the internet is out of scope (0022), and so are TLS
certificates for the name: nothing below needs them. Every device is a member like any other;
labels in its node facts may inform placement.

## Options weighed

### A. A name in mDNS answered by every box that can serve

**How.** Every box at a site runs a responder for `noticeboard.local`. Either each answers with
its own address, or each answers with the addresses of every box it sees `up`. The visitor's
system gets several addresses and the browser tries them.

**What the client must do.** Try the next address when one fails, and forget a dead one. A
browser tries the next address of a list only after the current attempt fails. A dead box on the
same LAN sends no reset: the attempt fails when the visitor's system gives up on resolving its
link-layer address (seconds) or, while that entry is still valid, after the SYN retries (a
minute or more). The browser's cache keeps the dead address in the list for about a minute, and
a request on an idle connection to the dead box hangs until TCP gives up.

**Failover time.** Not a bound Bramble can state: seconds to minutes, set by the visitor's
system and browser.

**From wasmnet.** wasmnet's `mdns-responder` claims one name with its own netstack's addresses;
several boxes answering one name with different data is a conflict to it (RFC 6762 §9), and each
renames itself `-2`, `-3`. A responder with a shared set, re-announced as health changes (§8.4,
not done in it), would be new. In the simulator the client device would have to be written to
try the next address, which makes the client part of the design.

**Real host.** Multicast across the host's edge. No second MAC, no privilege beyond port 5353.

**Two sites, a split.** mDNS is link-local, so each site's boxes answer for their own LAN; in a
split each side answers with what it sees. Good, and the same in every option below.

### B. One service address that a live box takes over

**How.** A site has one IPv4 address on its LAN for visitors. One box at a time holds it; when
that box is gone, another takes it. This is VRRP's and keepalived's shape. The address still
needs a name: an mDNS name answered by whichever box holds it, which never changes its answer.

**What the client must do.** Nothing it does not already do. Its name, address and cached
link-layer entry stay right; its TCP retransmits a SYN or a segment that got no answer, and the
first one after the takeover reaches the new holder. A request on an idle connection to the old
holder gets a reset from the new one, and browsers send an idempotent request again on a fresh
connection after that.

**How the address moves on the LAN.** Two ways.

- *A shared MAC*, as VRRP does (`00:00:5e:00:01:<id>` there): the address and its MAC both
  move. The visitor's link-layer cache stays right; only the LAN's switches must learn the MAC's
  new port, which they do from the new holder's first frame (a learning bridge moves a known MAC
  to the port it is seen on).
- *Each box's own MAC and a gratuitous ARP*, as keepalived does by default: the new holder
  announces that the address is at its MAC, and the visitor's system must update its entry.
  wasmnet's netstack (smoltcp) ignores a gratuitous ARP (it takes ARP only for its own
  addresses, `third_party/smoltcp/src/iface/interface/ipv4.rs`) and trusts an entry for 60 s
  without checking it, so a simulated visitor would follow the move only after up to 60 s.
  Linux, Windows and macOS update an existing entry from a gratuitous ARP.

**Failover time.** Detection plus one of the visitor's retransmissions. With gossip's `suspect`
(5 s) as the signal, about 5 to 7 s (below).

**From wasmnet.** Present at the pinned revision: a netstack takes `mac` and `ipv4` from its
config; `wasmnet:infra` creates a device cabled to the LAN switch (the box router is made so);
the switch moves a MAC to the port it is next seen on and flushes a port's entries when the port
goes down; `mdns-responder` answers a name with its netstack's addresses, and an identical
record from another responder is no conflict to it; the netstack resolves `.local` names by
one-shot mDNS. Missing: nothing for one app; a responder with several names for several apps.

**Real host.** A frame-level edge on which the box can send and receive with a second MAC
(promiscuous mode or a macvlan interface: administrator rights on the host), on wired Ethernet:
a Wi-Fi client cannot send from a MAC it did not associate with. Multicast for the name.

**Two sites, a split.** One service address and holder per site. A cut between sites moves
nothing. A split inside one LAN gives each side its own holder, which is right for each side's
visitors; after the heal two hold it until health converges (about a heartbeat).

### C. A name in the mesh's own DNS, handed out to the LAN

**How.** Every box runs a DNS server answering `noticeboard.home.arpa` (RFC 8375) with the
addresses of the boxes it sees `up` (or with a service address as in B), with a short TTL, and
forwarding every other name upstream. The LAN's DHCP must name the boxes as DNS servers: either
the owner changes the home router's settings, or the mesh runs the LAN's DHCP, which cannot
coexist with the home router's.

**What the client must do.** Ordinary DNS. With several addresses, the same as A. The visitor's
system and browser keep an answer for its TTL or a minute, whichever their rule is.

**Failover time.** As A, plus one more failure: a dead DNS server delays every name the visitor
looks up (1 to 5 s per try, by system) until it moves to the next server.

**From wasmnet.** `dns-server` serves static zones; the zone would have to follow health.
`dhcp-server` exists.

**Real host.** Port 53 (privileged on Linux), a change in the home router that many ISP routers
do not allow, and the mesh in the path of every name every device on the LAN looks up.

**Two sites, a split.** Per site, as A.

### D. Others

- **The home router's own DNS, from DHCP host names.** Many home routers answer a client's DHCP
  host name (`noticeboard`, `noticeboard.lan`, `noticeboard.fritz.box`). A service address taken
  by DHCP with a shared MAC and the host name `noticeboard` (the netstack sends option 12, its
  `hostname` key) would make the mock-up's `http://noticeboard/` work on those routers, with no
  setting changed. An addition to B, not a way to fail over; it depends on the home router.
- **A script in the page that knows every box.** Works only after a first load, and every box's
  address is another origin to a browser (storage, cookies). Not a way for a first visit.
- **DNS-SD browsing (`_http._tcp`).** Browsers do not browse.
- **The visitor configured with several boxes.** A client changed by hand; what the target rules
  out.

### Side by side

| | A: every box in mDNS | B: a service address | C: the mesh's DNS |
|---|---|---|---|
| Name | `noticeboard.local` | `noticeboard.local` | `noticeboard.home.arpa` |
| Answered by | every box that can serve | the box holding the address | every box that is a DNS server |
| What the visitor does | try another address, forget the dead one | nothing new: its TCP retransmits | as A, and change DNS server |
| Failover one can state | none | detection and one retransmission, 5 to 7 s | none |
| Owner sets up | nothing | an address per site, or nothing with DHCP | the home router's DHCP |
| wasmnet lacks | a responder for a shared set | nothing for one app | dynamic zones |
| Real host needs | multicast | a second MAC on wired Ethernet, multicast | port 53, the home router |

## Decision

**B, with the name from A: a front per site.** Each site has one **front**: a device on that
site's LAN with the site's **service address** (an IPv4 address and a MAC, the same whichever box
holds it), answering the site's **LAN names** (`<app>.local`) by mDNS, and passing each connection
to its own box's layer 7 router. One box at the site holds the front at a time; every box decides
alone, from what the mesh already shares, whether it is that box. It is the only option whose
failover is the mesh's to bound, and the visitor does nothing a browser does not already do.

```text
 the site's LAN (switch)
   ├── visitor ── noticeboard.local? ──▶ mDNS (224.0.0.251:5353)
   │      ◀── 10.0.0.250 ──────────────── front f1 (held by n1): service address 10.0.0.250,
   │                                         service MAC 02:…, mdns-responder, relay
   ├── GET / (Host: noticeboard.local) ──▶ f1 ── relay ──▶ n1's layer 7 router (10.0.0.2:80)
   │                                                          └──▶ a live replica, any box
   ├── n0 (ranked first, unplugged)    ── its front stopped with it
   ├── n1 (next up): creates f1 when it sees n0 `suspect`
   └── n2
```

### Who holds the front

- **Who may.** A member whose node facts say it can hold its site's front: its host puts it on
  the LAN with a frame-level edge, and its layer 7 router is on. A phone or a tab says no.
  Its site is the label O3 adds to node facts; where no box states a site, the mesh is one site,
  as for placement today. A box whose facts say it is intermittent ranks after the others.
- **The ranking.** By SHA-256 over a fixed prefix, the mesh id, the site and the node id, lowest
  first: a rendezvous ranking like the store's placement, the same on every box.
- **The rule.** A box holds its site's front while it is, in its own view, the first box of that
  ranking that is `up` (itself counting as `up`). It creates the front through
  `bramble:node/fabric` when that becomes true and removes it when it stops being true. Nothing is
  elected and no message is added: the inputs are members, gossip's health and node facts.
- **When a better box comes back**, the front moves back to it. A sticky holder would save that
  move, but it needs a record of who holds the front and a rule for two such records after a
  split; the move costs a visitor at most one retransmission, so the first build does not.

### The service address

- **The address** is the site's, in its LAN's IPv4 prefix: desired state in the shared map, one
  shared key per site, written by an owner's command, so every box of the site agrees on it
  without configuration. In simulation it is chosen by the scenario (`10.0.0.250/24`). On a real
  LAN it must not be in the home router's DHCP pool, or it is taken by DHCP (open point 2).
- **The MAC** is derived from the mesh id and the site: locally administered, unicast, 40 bits of
  SHA-256. It never changes, so neither the visitor's cached entry nor a DHCP lease keyed on it
  does.
- **IPv4 only** at first: every home LAN has it, and a visitor's system prefers an IPv6 answer
  where it has one (RFC 6724), which would add a second address to keep right.

### The name

- **`<app>.local`**, from the app's name, which is already the first label of `Host` that the
  layer 7 router routes by (0015). `http://noticeboard.local/` reaches the noticeboard's replicas
  through any site's front. Not `http://noticeboard/`: a single label goes to the home router's
  DNS, which the mesh does not control (D above; open point 1).
- **Answered by the front only**, with the service address: wasmnet's `mdns-responder`, composed
  into the front, answers with its netstack's addresses. The name resolves exactly while the site
  has a front; a new holder probes for 0.25 to 1 s (RFC 6762 §8.1; its delay is derived from the
  name) and then answers. A record identical to its own is no conflict, so an old and a new front
  briefly at once do not rename each other.
- A name another device on the LAN already holds: open point 3.

### What the front does with a connection

It relays the bytes, unread, to its own box's layer 7 router at the node's LAN address. It does
not parse HTTP and holds no state of the mesh; `Host` reaches the router as the visitor sent it.
It is a small component of Bramble's composed with wasmnet's netstack and `mdns-responder`, and
declared in the embedder's catalog like the router. It costs one more TCP connection per request
inside the box: about 4 ms more per page view on the simulated LAN (a handshake and an exchange
over 1 ms, as 0015 measured for the client's own). A front whose box's node is gone cannot serve;
it must go with its box (gap 42 below).

### When the box that holds it is gone

Say the holder loses power at `T`.

1. Its front stops with it, its link goes down, and the LAN switch forgets the service MAC, so
   frames for it are flooded until a front sends a frame.
2. Every other box at the site sees the holder `suspect` from no earlier than `T + 4 s` and no
   later than `T + 5 s + D` (gossip's bound, `suspect` = 5 s, `D` the beat's delay: milliseconds
   on a LAN). The next box in the ranking creates the front in that instant (one
   `wasmnet:infra` apply, at the caller's position).
3. The new front answers ARP and TCP at once and the name within 1 s.
4. The visitor: a fetch begun after the takeover succeeds at its first try. One begun in the gap,
   with the name already resolved, gets through at its first SYN retransmission after the
   takeover (1, 3, 7 s after it began, for a client that follows RFC 6298 as smoltcp does). One
   that resolves the name in the gap gets an answer at its next mDNS try (1 s apart, three tries).

So **every fetch begun 8 s after the plug is pulled succeeds, and the first answer after the pull
comes by `T + 8 s`**: 5 s of `suspect`, 1 s for the name, 2 s of margin for the client's
retransmission and the beats' delays. Expected about 5 to 6 s; the scenario records it.

A cable pulled instead of the plug: the same, except that the cut-off box still holds its front
behind the cut (it sees no one else `up`). When the cable is back, two fronts with one MAC are on
the LAN until health converges, about one heartbeat (gossip's reach bound: `R + heartbeat + L`);
then the box that is not first in the ranking removes its own. A connection that meets the other
front in that second is reset; an idempotent request is sent again by the browser.

`suspect` and not `down` (15 s): a box that is only slow loses the front for a while, which costs
a visitor one retransmission; waiting for `down` would leave every visitor without a site for
15 s. A shorter timer of the front's own: open point 5.

### Two sites, and a split

- **A visitor at the second site** uses the same URL. mDNS stays on its LAN, so it is answered by
  that site's front, with that site's service address, which relays to a box at that site; its
  layer 7 router balances over every live replica, its own site's first once O3 adds locality.
- **The sites cut apart.** Each site's front is held at that site, so nothing moves. Behind it,
  the layer 7 router stops choosing replicas at the other site when their boxes are no longer
  `up` (5 s); until then a connection to one fails within 300 ms and goes to a local replica
  (0015). A site with no live replica answers `503` until O3's stand-in starts.
- **A site with no box that may hold a front** (only a phone at the cabin, say) has no way in for
  its visitors, even while the other site serves. The front must be on the visitor's LAN; nothing
  at another site can stand in (open point 4).
- **A visitor carried from one site to the other** keeps the old site's address until its system
  forgets it: at the change of network on most systems, otherwise when its browser's cache ends
  (about a minute).

### Why this is not a master

No box is configured, elected or needed for the role. Any box that may hold a front can, and each
decides from members, health and facts, which every box of the site shares; two boxes with the
same view decide the same. It is the reconciler's way of placing a replica, with one replica.
What it does concentrate: a site's visitors pass through one box's layer 7 router, which balances
over every box's replicas, and a holder that is up but cannot serve (its router broken, its node
alive) keeps the front while it heartbeats. The first is fine at home scale; the second is open.

## Not chosen

- **A: every box answering the name.** No single holder, no second MAC, works on Wi-Fi; but its
  failover belongs to the visitor's system and browser and has no bound the mesh can state, and an
  idle connection to a dead box hangs.
- **C: the mesh's DNS for the LAN.** It needs the owner to change the home router, puts the mesh in
  the path of every name the household looks up, and fails over no better than A.
- **B with each box's own MAC and gratuitous ARP.** Fine for real systems, but a simulated visitor
  (smoltcp) ignores it and keeps the old entry up to 60 s. Kept as the way for a box on Wi-Fi on a
  real host, if that is ever wanted.
- **The address on the node's own netstack.** A running netstack takes no new address (0019,
  gap 36) and the node's MAC is its own. A device of its own, created and removed with the role,
  needs nothing new from wasmnet.
- **The layer 7 router moved into the front.** It needs the shared map and health; the relay needs
  nothing.
- **A sticky holder** (above): one move fewer after a box comes back, for a record and a merge
  rule.
- **`down` as the signal**: 15 s without a site.

## The scenario that would prove it

A row in the shape of the ladder's:

| Rung | What it settles | Done when |
|---|---|---|
| A visitor on the LAN | A front per site: its service address and LAN name, held by the first live box of a ranking, moving when that box goes. | A client on the home LAN, configured with nothing, resolves the app's LAN name (`<app>.local`) once and fetches the site by it every 250 ms; the box holding the front loses power, and every fetch begun 8 s after succeeds, to the same address, with nothing changed on the client. A client at the second site is served by its own site's front throughout, with the sites joined and cut apart. Byte-identical reruns. |

What the scenario file plays (RNG seeds 1 and 2, twice each; it needs O3's sites and the client
device resolving a name through `wasi:sockets/ip-name-lookup`):

| Scenario | What it shows |
|---|---|
| *the front's box loses power* | One visitor resolves once and keeps the address (a browser's cache); a second resolves before every fetch. The holder's devices are all stopped at `T` (`Op::StopDevice`, node, router, front and replicas at once). Both visitors: every fetch begun from `T + 8 s` answered right; the takeover instant, the first answer and the fetches lost in between are recorded. |
| *the front's cable is pulled and put back* | Its links' carrier down (`Op::LinkState`), not the transmit hook by MAC: two fronts share a MAC. The same bound after the pull; after the put back, two fronts for at most 2 s, and every fetch begun 2 s after it answered. |
| *a visitor at each site, the sites cut apart* | Each visitor resolves the same name to its own site's address and is answered throughout the cut and the heal; no front moves. |
| *the name is asked before any front* | The lookup fails as "no such name" within the resolver's three tries, then succeeds once the mesh has a front. |

Measures (`--ignored`): the takeover time, the front's cost at rest (frames and fuel over ten
quiet seconds; expected none after its announcements), the extra hop's frames and time per page
view.

## What it needs from wasmnet

Read at the pinned revision (`29a0b49`), not run: the netstack's config, resolver and vendored
smoltcp; the switch; `mdns-responder`; `wasmnet:infra`'s operator events. Numbered after 0020's.

41. **A responder for several names.** `mdns-responder` claims one host name per instance and its
    config keys are per app, so one front for several apps needs several names in one responder
    (`hostnames`, a list) or a responder of Bramble's own. One app needs nothing.
42. **Owned devices stop with their owner** (item 9 in `docs/wasmnet-needs.md`, 0017 gap 29)
    matters more here: a front whose node device crashed alone keeps answering ARP for the service
    address with the shared MAC, and competes with the new front until the node boots and removes
    it. Until wasmnet has it, the scenarios stop a box's every device together, and the front's
    relay should stop answering when it cannot reach its own box's router.
43. **A gratuitous ARP updating a neighbour entry.** smoltcp takes ARP only for its own addresses
    and keeps an entry 60 s unchecked. Not needed with a shared MAC; needed to simulate the
    own-MAC variant.

Already there and used for the first time: the netstack's `mac` and one-shot mDNS for `.local`
names, the switch's MAC moves, `mdns-responder`. Also there and not used: mDNS browsing
(`wasmnet-app-kit`'s `mdns::Browser`, the `service-browse` app), which `docs/wasmnet-needs.md`
still lists as missing (item 36).

## What it needs from a real host

For the next ladder's `brambled`, not for this rung:

- **A frame-level edge** to the LAN on which the fabric sends and receives with the service MAC as
  well as the box's own: a macvlan interface or promiscuous mode, which need administrator rights;
  on wired Ethernet. A gateway onto the host's sockets cannot hold a front: the host's address is
  the host's.
- **Multicast across the edge**: 224.0.0.251:5353 both ways, and the front's IGMP membership
  reports reaching the LAN, for switches that snoop.
- **On Wi-Fi**, the own-MAC variant: the host's own address alias and a gratuitous ARP, through the
  host's network settings (privileged), and the name published by the host's mDNS responder, which
  holds port 5353. Only if Wi-Fi boxes should hold a front.

## The owner's answers (2026-11-30)

The five open points below were put to the owner, who took each proposal, with one change to
the first.

1. **The name.** `.local`, as proposed. **The name is a vanity name stated in the app's desired
   state**, in its manifest, and not derived from anything. Where this record writes
   `<app>.local`, read "the name the app's desired state gives". What an app that states no name
   gets is left to the build; the proposal is its own name.
2. **A site's service address.** As proposed.
3. **Which apps get a name, and a name already taken.** As proposed, with the name coming from
   the desired state as in 1.
4. **A site where no box may hold a front.** Accepted. A visitor is served by a box at their own
   site or not at all, and the page says so.
5. **Moving on `suspect`.** As proposed: 5 s, with the 8 s bound.

## The open points as they were put

1. **The name is `noticeboard.local`, not `noticeboard`.** Proposed: yes, and the mock-up's address
   bar changes. The single label can come later, where a home router answers DHCP host names (D).
2. **Where a site's service address comes from.** Proposed: set by the owner per site in the
   shared map in simulation and the first build; on real hosts, by default, a DHCP lease taken with
   the service MAC (the same address for every holder, nothing to choose), the owner's address as
   an override.
3. **Which apps get a LAN name, and a name already taken on the LAN.** Proposed: every app with an
   HTTP endpoint, at every site's front; on a conflict the front renames as mDNS does
   (`noticeboard-2.local`) and the owner's app status shows the name it holds.
4. **A site where no box may hold a front.** Proposed: accept it and say so; the playground's
   cabin keeps one box that may (attic), and the page shows the cabin's site down when attic is
   off, rather than the visitor reaching home's boxes as the mock-up does now.
5. **Moving on `suspect` (5 s).** Proposed: yes for v0, bound 8 s. A shorter timer of the front's
   own (VRRP takes 3 to 4 s) would move the front on a box that is only slow more often.

## For other rungs

- **O6, the noticeboard.** A note posted while the front moves may be stored and its answer lost;
  the browser does not send a `POST` again. Writing each note with `PUT` to a key the page chooses
  makes sending it again safe, and the layer 7 router already retries a `PUT` that was not sent.
- **O3.** The front reads the site label O3 puts in node facts, and a fact saying the box may hold
  a front.
- **The target.** `docs/target/README.md`'s row on reaching the site by name becomes "designed
  (0023), not built"; the mock-up's visitor waits for the front instead of trying the next box.
