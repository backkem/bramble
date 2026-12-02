# 0026. An app at two sites: site labels, placement spread over sites, app subnets over the paths

Status: accepted for rung O3 ("The opening-up ladder", `PLAN.md`), which is also the third rung
of "The between-sites ladder". Builds on 0025 (reach records, pair tunnels, paths), 0019 (system
addresses, the entry and contact tunnels), 0015 to 0018 (the app network, the reconciler, the app
host, Pages) and 0011 to 0013 (the store, its placement, `stored` and `safe`). The records and
rules are in `docs/protocol.md` ("Node facts", "Store: Placement", "Apps: Placement", "App
network: Pair tunnels and paths").

## Context

After 0025 the members at two sites link to each other over pair tunnels, directly or through a
reachable member, but only the nodes do: an app subnet is routed only on a box's own LAN (to the
network record's transit address), and a pair tunnel lets in only TCP to a link port. Placement
knows nothing of sites: with the scenarios' fixed keys, the ranking of the app `web` puts both of
Pages' replicas at the first site, so a site cut off from it has none until the stand-in
interval has passed, and an object's two copies can both be at one site.

The target page (decision 0022, `docs/target/README.md`) promises a web server and a copy of every
file at both places, and that with a place cut off both sides keep working, then agree. The owner
settled three points before this rung (`PLAN.md`): a box states its site in its node facts and
placement reads it; `safe` stays a plain count of copies wherever they are; every device is a
member like any other, and a label makes no second kind of member.

```text
  site 0 (home, reachable)                                    site 1 (cabin)
  n0 r0 ┐                                                         ┌ r2 n2
  n1 r1 ┼─ lan0 ── gw0 203.0.113.1 ══ wan ══ 203.0.113.2 gw1 ── lan1 ┼ r3 n3
  c0 ───┘          udp 6081 to r0                masquerade          └─── c1
  r<i> ═ p-<n> ═ r<j> for every pair at two sites; n0 and n1 (n2 and n3) reach each other on
  their LAN, system addresses and app subnets via each other's router.
```

## Decisions

### A site label in node facts

A box may state the site it is at: config `site` (`app.bramble-node.site`), a **site label**
(`bramble_facts::Site`): a DNS label, 1 to 63 bytes of `a-z`, `0-9` and `-`, not starting or
ending with `-`. It is written in the box's facts record under tag 1:

```text
 facts = version (u8, 1) · flags (u8) · count (u8) · field × count
 field = tag (u8) · length (u16, BE) · bytes        tag 1 = site label
```

Version 1 already kept room for fields, and a reader keeps a field it does not know as bytes, so
the record stays version 1: a reader from before this rung reads a labelled box's facts as before.
Canonical: a tag-1 field that is not a label is refused. Golden vectors in `bramble-facts`
(`[1, 0, 1, 1, 0, 4, h, o, m, e]` for `home`). Boxes that state the same label are at one site.
The label informs placement and means nothing else: no other code reads it.

Not chosen:

- **The site taken from the reach record** (one address, one site). It exists only for boxes
  between sites, takes two sites behind one carrier-grade NAT for one (0025), and could not name
  a site a phone or a tab is at. The owner wanted a label the box states.
- **A human name** (UTF-8, "Grandma's house"). A DNS label is canonical by construction and can
  appear in names later; a display name can be added as another field.
- **Version 2 of the facts record.** Nothing an old reader needs changed.

### Placement spreads over sites

The store and the reconciler each take a new input, `Input::Sites`: every member's site label
as bytes, from the facts. Placement keeps its ranking (rendezvous hashing, unchanged) and then
**spreads** it: the ranking is split into one queue per label, each in ranking order, the queues
in the order of their best box, and boxes are taken in rounds, the next box of each site in turn.
The first `copies` (or `replicas`) of that walk are chosen. Skipping (a box `down` for the
stand-in interval; for apps, also one without a ready replica) happens inside the walk: a
skipped box's place goes to the next box of **its own site** in the same round, so a stand-in
keeps the spread when a box of the site is left (`replicas_spread_over_sites_and_a_stand_in_keeps_the_spread`).
During a cut each side sees the other side's boxes skipped, and its own next box stands in.

Boxes that state no site share the queue of no label. Where no box states one there is one
queue, and the walk is exactly the ranking with skipped boxes left out: placement as before
(property tests `one_site_is_the_ranking` in both crates; every earlier scenario and the
simulator's pinned run unchanged). The walk is a few lines, copied into both crates as the
ranking already was.

`safe` is unchanged: [`Event::Safe`] counts confirmed copies wherever they are. With site 1 cut
off, a write at site 0 becomes safe once the stand-in at site 0 holds a copy. Apps do not learn
where copies or replicas are.

Not chosen:

- **Each box that states no site a site of its own.** It would spread over unlabelled boxes as
  if each were a place, and change placement in meshes where some boxes are labelled and others
  not yet; one shared "no label" site is what a reader expects.
- **A site term in the score** (a hash of site and object). It would move every object when a
  box states a label for the first time; the walk keeps the ranking and only reorders it.
- **Spreading only the chosen boxes, not the stand-ins.** A stand-in at the other site would put
  two replicas at one place after a single box failure.
- **Per-app spread rules in desired state** (Kubernetes' topology spread constraints). Not needed
  for one rule; refused by the Deployment subset as before.
- **A count per site for `safe`.** The owner decided against it: a mesh with a site cut off must
  still be able to call a write safe.

### App subnets over the same paths

A member's app subnet goes where its system address goes (0025: direct over the pair tunnel,
through a relay's pair tunnel, or nowhere), as a route over that tunnel in the router's one
`routes-replace` (`Tunnels::ways`). A box between sites routes on its LAN only to members **at its
place**: both have reach records that share an address (`Tunnels::same_place`). A member whose
place is not known yet gets neither route until its reach record arrives. To members at its place
it routes their app subnet and their **system address** via their router's transit address,
whatever their health (a link is how health is heard; a box that starts with every member `down`
must still reach them). A box not between sites routes as before.

A newcomer whose contact turns out to be at its own place (it joined through its own home router,
by hairpinning) retires its contact tunnel as soon as both reach records say so; the entry tunnel
is free for the next newcomer, and the contact is reached on the LAN.

Not chosen: **the transit-address test of 0019 alone** (a member whose transit equals this box's
is at another site). With several boxes per site the transit addresses of two sites repeat, and a
box would route another site's subnet to its own site-mate's router. The test stays as a guard.

### Pair tunnels let app traffic in

A pair tunnel's inbound rules gain `any to <the mesh's app prefix>` (the /48 every app subnet lies
in), beside TCP to the system prefix at link ports. A relay forwards app traffic for the members
it relays to by the same rule. `bramble:node/fabric`'s `tunnel.inbound` is now a list of
`allow`: `tcp-to { destination, port }` or `any-to(prefix)`; the fabric writes them as the
router's `tcp to … dport …` and `any to …` rules, changed in place as before.

Not chosen:

- **A rule per member subnet.** The app prefix holds only app subnets, and only those this box
  routes are reachable through it; per-subnet rules would change on every join and count against
  the router's 256 rules per port.
- **No filter on pair tunnels.** They stay closed to everything that is not the system network's
  links or the mesh's apps.

### The layer 7 router connects from the system address

A replica at another site answers whoever asked; a box's LAN address (`fd00:1a::1`) means a box
on the replica's own LAN there, since homes share address ranges. So a box with a system address
connects to a replica **from that address**, which every member routes back over its paths. The
node's netstack binds a socket only on the port that holds the address, so the host gives the
node a route for the unique local range through its router's system port (`fd00::/8 via fe80::1
port 1` in the scenarios: the system network and every app network; the LAN's own /64 is
narrower and stays on the LAN). Local replicas are reached the same way, through the box's own
router.

Not chosen: **address translation at the box's router** (wasmnet's router can masquerade, but
then every replica sees one address per box and the router keeps state per flow), **distinct LAN
ranges per site** (not ours to choose on a real LAN).

### The tunnel MTU

wasmnet's tunnels clamp TCP's MSS to the tunnel MTU by default (1464 over IPv4, keyless), so the
app traffic of this rung (HTTP over TCP) crosses without fragmentation. UDP app traffic larger
than the tunnel MTU would be refused by the router; no app sends it yet.

### Replicas may be given fuel

`bramble-fabric` takes `replica-fuel`: the fuel per virtual instant of every replica it starts
(`fuel_per_instant` in the device spec; wasmnet's default when unset, so every earlier scenario
is unchanged). The `sites` scenarios give replicas the boxes' fuel: with the default a Pages
replica serving a 600 KB file in one instant ran out and crashed (`sites-slow`, seed 2). 0018's
gap 33 said replicas had no fuel or memory of their own.

## What O4, O5 and O6 need from this

- **O4 (the front, decision 0023)** reads the site label for "the boxes of a site" and adds its
  fact that a box may hold a front as another facts field (tag 2 is free). Its ranking of a site's
  boxes is per site, as here. The front relays to its own box's layer 7 router, which reaches
  replicas at both sites from the system address as above; a front at site 1 keeps serving during
  a cut exactly as `c1` does here.
- **O5 (a device that comes and goes)** adds labels for low power and ephemeral devices, as flags
  or fields in the same record. Placement already takes the avoid set and the sites as separate
  inputs; a third (a weight, or "never chosen first") fits the same walk. A phone that states its
  site is spread like any box of that site.
- **O6 (the noticeboard)** writes through the store and waits for `safe`: during a cut `safe`
  comes at the writer's side once its stand-in holds the copy (44.4 s after the cut here: health
  `down` after about 14 s, then the 30 s stand-in interval), so a note written in a cut shows "not
  yet copied" for that long. Each note is its own key, so the two sides' notes merge without a
  conflict after the heal, as the index's entries did here.

## Scenarios on wasmnet

`scenarios/src/sites.rs`: two sites, two boxes each, the same LAN ranges at both, box 0 reachable
(its home router forwards UDP 6081) and every other box joining with box 0 as its contact (box 1
through its own home router, a hairpin); every box with the app network, the store over HTTP
(`[::]:8080`), the layer 7 router at port 80, the Pages images and a site label (`home`, `cabin`);
a client device on each site's LAN; Internet cables of 10 ms, with wasmnet's link impairments if
asked; a **cut** takes site 1's uplink (`gw1`'s cable to `wan`) down and back up with
`Op::SetLink`. At RNG seeds 1 and 2 (`scenarios/tests/sites.rs`):

| Scenario | What it shows |
|---|---|
| *through a cut* (`sites-cut`, run twice per seed: identical journals, captures, disks) | the replicas spread one per site (boxes 1 and 2); before the cut each client is served by both, across sites too; site 1's uplink down from 20.15 s to 80 s: every visit sent during the cut is answered by its own side; a stand-in at each side; the big file, whose copy had not reached site 1, is `503` there and `safe` at site 0; after the heal paths come back, the maps are one, the file is copied to site 1 and served there, the stand-ins step back |
| *without labels* (`sites-unlabelled`) | the same boxes stating no site: both replicas at site 0 (boxes 0 and 1), as the ranking says |
| *over a slow, lossy Internet* (`sites-slow`, twice per seed) | 10 Mbit/s and 1 % loss on each uplink, no cut: pages served at both sites, the big file safe and copied to site 1, no health change and no lost link after the joins |

Every earlier scenario passes unchanged in what it asserts; the `wan` scenarios' journals change
where a pair tunnel's rules are written (`any:<app prefix>`).

## Measures

Virtual time, RNG seeds 1 and 2. The cut at 20,150 ms, the heal at 80,000 ms; visits of `/` every
250 ms at each site, of `/big.bin` (600,000 bytes, put at 20,000 ms) every second.

| What | Seed 1 | Seed 2 |
|---|---|---|
| replicas ready (box 1 at site 0, box 2 at site 1) | 10,211; 10,232 ms | 10,211; 10,232 ms |
| `/` served by the other site's replica / by its own (medians, before the cut) | 108 / 24 ms | 108 / 24 ms |
| visits in flight across the cut and lost (site 1's, sent 50 ms before it) | 1 | 1 |
| each side alone: last visit slowed by a try of the other side's replica, after the cut (site 0; site 1) | +350 ms, 1 visit of 324 ms; +950 ms, 2 visits of up to 320 ms | the same |
| tries of the other side's replica during the cut, by site 0's / site 1's router | 2 / 17 | 2 / 17 |
| stand-in started after the cut (site 0; site 1) | +44,354; +44,977 ms | +44,388; +44,977 ms |
| the big file `safe` (two copies at site 0) after the cut | +44,435 ms | +44,469 ms |
| the big file `503` at site 1 during the cut | 60 of 60 visits | 60 of 60 |
| heal: paths `direct` again | +4,702 ms | +4,707 ms |
| heal: stand-ins stepped back (site 0; site 1) | +4,929; +4,956 ms | +4,929; +4,906 ms |
| heal: the big file copied to site 1; first served there | +5,590; +5,600 ms | +5,584; +5,600 ms |
| heal: last change of any map (the maps one from then) | +5,034 ms | +5,313 ms |
| what the spread costs in the map: each box's facts record | 10 bytes (`home`), 11 (`cabin`), against 3: one write per box | |
| `sites-slow`: `/` across sites / locally (medians) | 110 / 24 ms | 110 / 24 ms |
| `sites-slow`: the big file safe; copied to site 1 (after its put) | +2,502; +2,477 ms | +4,491; +4,466 ms |
| `sites-slow`: the big file read at site 1 (median) | 94 ms | 1,870 ms |
| the composed node, `node-bramble-node.wasm` | 7,216,054 bytes (0025: 7,075,986) | |
| the fabric adapter, `bramble-fabric.wasm` | 364,300 bytes (0025: 362,365) | |

Where the times go. The cut is seen by the pair tunnels in 1.5 s (0025's liveness) and by gossip
as `suspect` after about 4 s and `down` after about 14 s; the stand-in interval (30 s) then
runs. The heal is found only when a failed pair tunnel is added again (every 5 s, 0025), here
4.7 s after it; links, health, the stand-ins stepping back and the map follow within 0.6 s, and
the big file within 0.9 s more.

## Findings

- **A request in flight across the cut is lost.** One visit per run (site 1's, sent 50 ms before
  the cut to site 0's replica) never got its answer: the layer 7 router waits `ANSWER_TIME`
  (10 s) and answers `504`; the client gave up at 8 s. A replica's path going `none` could fail
  its requests in flight at once and, for an idempotent request, try the next replica. Parked.
- **0025's findings, as they showed here.** The heal waits for a pair tunnel's retry (4.7 s here,
  up to 5 s plus a round trip). The link lost when a path moves to the relay was not exercised:
  with two sites the only relay is cut off too. Neither made a request fail. The owner's position
  (accept both for now) holds for this rung.
- **A get at the cut side waits for the link.** The first visits of the big file at site 1 after
  the cut took up to 5.0 s to be `503`: the store asked a site 0 box over a link karyon had not
  yet ended. Once the links were down, `503` came in 26 ms.
- **A Pages replica needs more than wasmnet's default fuel to serve a 600 KB file** in one
  instant (above, `replica-fuel`). The default stays for the earlier scenarios; a real host has
  no fuel.
- **A relay at the box's own site is not used.** Paths through a relay go over the box's pair
  tunnel to the relay; a box has none to a member at its place. With boxes 0 and 1 at one site and
  box 1's direct tunnel to a site 1 box down, box 1 has no path, though box 0 (on its LAN) could
  relay. Not reached here (the routers punch through). Parked.
- **A site-mate of the reachable box joins through a hairpin.** Box 1 reaches box 0's entry
  tunnel through its own home router; wasmnet's routers hairpin by default, and many home routers
  do. One that does not would leave a box at the reachable box's site unable to join this way.
  Parked with the first real host wiring.
- **Rate and loss need no wasmnet work.** wasmnet's links already have a rate, a queue, seeded
  loss and jitter (`Impairments`); `sites-slow` uses them. At 1 % loss gossip saw no health change
  and karyon lost no link in 40 s.
