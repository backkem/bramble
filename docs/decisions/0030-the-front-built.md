# 0030. The front built: the LAN name in desired state, who holds the front, and what it costs

Status: accepted for rung O4 ("The opening-up ladder", `PLAN.md`): the build of decision 0023.
It settles what 0023 left open, records where the build departs from it, and what the scenarios
measured. Builds on 0023 (a front per site), 0026 (site labels, the `sites` harness), 0015 (the
layer 7 router), 0017 (devices a box creates through `wasmnet:infra`) and 0028 (notes written
with `PUT` to a key the writer chooses). The bytes are in `docs/protocol.md` ("Node facts",
"Apps: Desired state", "Visitors: the front").

## Context

0023 decided a front per site: a device on the site's LAN with the site's service address and
MAC, answering the apps' LAN names by mDNS and relaying each connection to its own box's layer 7
router, held by the first box of a ranking that is `up`. The owner's answers (2026-11-30) made an
app's LAN name a vanity name stated in its desired state, and left to the build what an app that
states none gets. 0023 also left open the fact that says a box may hold a front, the ranking's
bytes, how names reach the front, and listed assumptions it had not run.

```text
 home's LAN (lan0, 16 ports)
   v0 v1 v3 ── noticeboard.local? ─▶ 224.0.0.251 ◀─ f1 (held by n1): 10.0.0.250, 02:71:…, names
   v0 ── GET / (Host: noticeboard.local) ─▶ f1 ── the same bytes ─▶ n1's router 10.0.0.2:80
   n0 n1 (r0 r1)                                                   └─▶ a replica at either site
   m0 (holds noticeboard.local in front-cut) · gw0 · c0
```

## Decisions

### The LAN name is an annotation of the Deployment

An app states its LAN name with the annotation **`bramble/lan-name`** on its Deployment
(`metadata.annotations`): a DNS label, `noticeboard` for `noticeboard.local`. A value that is not
one is refused like any other problem of the desired state, the same on every box. The name is not
part of the template, so a new name restarts no replica. Kubernetes keeps tools' settings in
prefixed annotations; the subset already kept annotations and acted on none.

**An app that states no name gets its own name** (`metadata.name`): `bramble_apps::Deployment::lan_name`.
That was 0023's proposal; it is built, and is for the owner to confirm. Only an app whose first
port is TCP (an HTTP endpoint) gets a name. Two apps that state one name: the app whose name sorts
first has it, and the other has none on the LAN.

Not chosen: a field outside the Deployment subset (refused as unsupported), a label (label values
allow `.` and `_`, which a LAN name may not carry), the name derived from the image.

### The front fact, the service address, the MAC and the ranking

- **May hold a front**: node facts gain **tag 2, a field of no bytes** (`Facts::with_front`). A
  field and not flag bit 1, because a reader refuses a flag bit it does not know and keeps a field
  it does not know. A box states it when its config sets `front`, the address its front relays to
  (its layer 7 router as a device on its LAN reaches it, `10.0.0.1:80`); `front` needs `ingress`.
- **A site's service address**: the shared key `front/<site label>` (`front/` for the boxes that
  state no site), value `version 1 · IPv4 address · prefix length`, six bytes; an address no host
  on that LAN can have is refused. The owner sets it on any box: `front-set <site> <a.b.c.d/len>`,
  `front-delete <site>` (`-` names the unlabelled site).
- **The MAC**: `02` and the first 40 bits of `SHA-256("bramble-appnet front mac" 00 ‖ mesh id ‖
  len ‖ site)`.
- **The ranking**: boxes that state `intermittent` last, the others by `SHA-256("bramble-appnet
  front rank" 00 ‖ mesh id ‖ len ‖ site ‖ node id)`, lowest first. Golden vectors and a property
  (every box with the same view picks the same holder) in `bramble-appnet`.

### Who holds it, and when a box starts to decide

*Amended 2026-12-01 by decision 0035: the holder is now the box of its site with the oldest live
front claim (a record in the shared map), else the first of the ranking, among those up and not in
reserve if any is; so the front no longer moves back when a box returns. Below is the rule as
built in 0030.*

As 0023: a box holds its site's front while it is the first of the ranking over its site's boxes
that may, that is `up` in its own view, itself counting as `up`. **New:** a box that has just
become a member (at boot, or when it joins) sees every other member `down` until it hears it, and
would take the front from a holder it has not heard yet. So it takes it only once it has seen
every other box of its site that may hold it `up` once since, or after 5 s (gossip's `suspect`,
the time in which a live holder is heard). A box first in the ranking that comes back takes the
front as soon as it hears the others, the moment the holder sees it `up` and lets go: 28 ms and
639 ms after its node started in the two seeds, the other letting go 3 ms after and 3 ms before.

### The front: a component of Bramble's with a responder for several names

`components/bramble-front`, a wasmnet app composed with the netstack
(`compositions/bramble-front.wac`), is the front device. It answers **several names** with one
responder of its own (0023's gap 41, met on Bramble's side): probing, announcing, the tiebreak
and the renaming of RFC 6762 as wasmnet's `mdns-responder` does them for one name, answering
one-shot queriers (as a netstack's resolver asks) by unicast and their `AAAA` with no records,
IPv4 only. It relays a connection by handing each side's receive stream to the other side's send:
the netstack moves the bytes, the front never reads them. It journals `front-named` (and
`front-renamed`, `front-conflict`, `front-answered`, `front-relay-failed`) through
`wasmnet:link/log`. It uses `wasmnet-app-kit` (the app world's bindings) and `wasmnet-wire` (the
DNS codec), both from the wasmnet revision already pinned.

`bramble:node/fabric` gains `set-front` (make or remove the box's front from its address, MAC,
relay and names) and `front-events` (follow the front's `front-named`, as tunnel events are
followed). `bramble-fabric` takes `front`, `front-uplink` and `front-component` from its config;
the front is cabled to the first free port of the LAN switch. A changed set of names is a new
spec, which **recreates the front** (the netstack takes no new config while it runs): connections
it relays are cut and its names are probed again (about a second). Names change when an app with
an HTTP endpoint is applied or deleted.

### Saying which name is held

The holder's node prints `front-named app=<app> name=<held>`, and its `app-status` shows
`lan-name=` the name its front holds (`noticeboard-2.local` after a conflict); on other boxes the
name the desired state gives. The layer 7 router takes a `Host` of one label and `.local` as a LAN
name, the renamed one included, and answers `404` for a LAN name no app has. `front` replies with
the site, its address, the holder in this box's view and the names held. `front-holder` says who
holds the site's front, on every box, when that changes: what the page reads to show the front
moving.

### The visitor in the scenarios

`bramble-client` takes `<name>:<port>` for an address, resolves it through
`wasi:sockets/ip-name-lookup` (the netstack's one-shot mDNS for `.local`) and sends the name as
`Host`; `cache=<ms>` keeps an address as a browser does, `again=<n>` sends a request again on a
fresh connection after one that could not be made or ended before any answer. A visitor device is
configured with an address and nothing else.

## What 0023 assumed, checked

- **Two devices share a MAC in turn**: held. The old front stops with its box (its link goes
  down), the new one is created with the same MAC and its first frames move the MAC on the switch;
  a visitor that resolved the name once reached the new front at the same address with nothing
  changed on it.
- **The netstack resets a segment for an unknown connection**: held by reading
  (`third_party/smoltcp/src/iface/interface/tcp.rs` answers an unmatched non-RST segment with a
  RST), not exercised: no visitor sent on a connection the new front did not know (finding 1).
- **How the unplugging must change**: power is the box's devices stopped (node, replicas, front)
  and its router's cable down, as before plus the front; the cut is site 1's uplink down
  (`Op::SetLink`). Nothing cuts by MAC pair. The cable-pull case of 0023 (two fronts with one MAC
  after the cable is back) was not played.

## Scenarios on wasmnet

`scenarios/tests/front.rs` on the `sites` harness with `fronts` on: four boxes, two per site, the
noticeboard (`board`, LAN name `noticeboard`) on two replicas, each site's service address
`10.0.0.250/24`, set at 9 s; visitors `v<k>` on each LAN with an IPv4 address and nothing more,
fetching `/` every 250 ms from 12 s. RNG seeds 1 and 2, twice each, identical journals, captures
and disks.

| Scenario | What it shows |
|---|---|
| *the front's box loses power* (`front-power`) | Home's holder loses power at 20 s; a visitor that resolves once (a browser), one that resolves before every fetch, and one adding 32 notes with `PUT` across the move; every fetch begun 8 s after the pull answered, to `10.0.0.250:80`; the box back at 40 s takes the front back; both cabin boxes off at 50 s: the cabin's visitor says `failed=resolve-…NameUnresolvable`, home loses nothing. Every note on the board once, the one sent 50 ms before the pull too. |
| *the sites cut apart, a name taken* (`front-cut`) | A host at home holds `noticeboard.local` from the start: home's front is renamed `noticeboard-2.local` (its event, its node's `front-named`, `app-status`); the cabin's keeps `noticeboard.local`; the taken name resolves to that host. With the cabin's uplink down from 20 s to 50 s each site's visitor is answered through its own front throughout; no front moves. |

## Measures

Virtual time. Seed 1 / seed 2.

| What | Seed 1 | Seed 2 |
|---|---|---|
| a lookup of `noticeboard.local` (one-shot mDNS on the LAN) | 4 ms the first (with ARP), 2 ms after | the same |
| takeover: the next box takes the front, after the pull | +4,252 ms | +4,103 ms |
| the first answer to any visitor after the pull | +4,528 ms | +4,406 ms |
| the name answered again (probing done) | +5,226 ms | +5,077 ms |
| fetches begun in the 8 s after the pull, resolving once | 0 of 32 lost | 0 of 32 lost |
| the same, resolving before every fetch | 12 of 32 lost, all begun by +2,750 ms (`NameUnresolvable`) | the same |
| the longest answered fetch begun in the gap (name resolved; its SYN retransmission after the takeover) | 7,152 ms | 7,152 ms |
| the box back: takes the front / the other lets go, after its node starts | +28 / +31 ms | +639 / +636 ms |
| fetches lost to the move back (begun in the 8 s after) | 1 (in flight, finding 1) | 2 |
| a note sent 50 ms before the pull | no answer (`timeout`); again at +10 s `200`; on the board once | no answer; again at +10 s `503` (its one copy on the box that was off); after the box was back `200`; once |
| notes sent across the move that needed sending again | 0 of 32 | 0 of 32 |
| the cut: fetches lost / fronts moved | 0 / 0 | 0 / 0 |
| a front at rest, ten seconds | 0 fuel, 0 polls, 0 frames | the same |
| a page view through the front (with the lookup) / straight to a router | 36 / 20 ms | 30 / 20 ms |
| a front over its life to 55 s (start, probes, three views) | 15.90 M fuel, 231 polls, 136 frames | 15.83 M, 226, 134 |
| `bramble-front.wasm` / `node-bramble-front.wasm` | 284,192 / 1,575,998 bytes | |
| `node-bramble-node.wasm` | 7,404,759 bytes (7,250,384 before) | |
| `bramble-fabric.wasm` / `node-bramble-client.wasm` | 379,612 (364,300) / 1,591,605 (1,564,502) bytes | |

Where the time goes after a pull: gossip's `suspect` at the next box (4.1 to 4.3 s); the front is
created in that instant and answers ARP and TCP at once; its name after its probes (0.25 s of
derived delay, three probes, 0.25 s to the first announcement). A visitor with the address cached
gets through at its next SYN retransmission (1, 3, 7 s after it began); one that resolves in the
gap gets nothing if its three one-second tries all fall before the name is held. The bound of 0023
(8 s) holds with 2.7 s to spare. The page view through the front includes the lookup and one more
TCP connection on the LAN; the two views may have gone to different replicas.

## Findings

1. **A request whose bytes all reached the old front waits for the visitor's own timeout.** It is
   not reset: the visitor sends nothing more on that connection, so nothing reaches the new front
   to be reset. Seen for the note sent 50 ms before the pull and for fetches in flight at the move
   back (the client's 20 s timeout). 0023 expected a reset and a browser's resend; that holds only
   for a visitor that sends again on the connection. The move back adds this cost to a planned
   move. For the owner: keep the holder after a box comes back (0023's "sticky holder", not
   chosen then), or hand over in order (the old front cuts its connections with resets before it
   goes, and the new one waits for that). A note is not lost or doubled either way: its key makes a
   resend safe (0028), and the board shows it once. **Settled 2026-12-01 (decision 0035):** the
   holder keeps the front until it fails (a box in reserve excepted); nothing moves when a box
   returns.
2. **A visitor that does not cache the name loses the first 2.75 s of the gap**, because the
   netstack's resolver gives up after three tries a second apart. Systems and browsers cache an
   answer (here a TTL of 10 s for a one-shot querier); `noticeboard.local` is re-asked only after.
3. **A noticeboard replica ran away**: 10,000 polls in one virtual instant
   (`a0-board-2-0`, 5 s after both cabin boxes lost power), while two visitors viewed a board of 33
   notes every 250 ms each and the board's store reads were late (`get:late`, `503`). Found in a
   first version of `front-power` (seed 1) that fetched `/notes`; the scenarios now fetch the page,
   `/`. Not the front's; parked for the noticeboard.
4. **A change of names recreates the front.** Connections through it are cut and its names are
   away for about a second. The netstack has no `wasmnet:reconfigure` export; asked of wasmnet
   (`docs/wasmnet-needs.md`), or the front could take names from its box while it runs.
5. **The apps no longer see the visitor's address.** The front's connection to the router comes
   from the service address; the router adds `x-forwarded-for` with that. The relay reads nothing,
   so it cannot add the visitor's. A PROXY-protocol line from the front would carry it, at the
   cost of the router reading one.
6. **0023's gap 42 stands**: a front whose node crashed alone would keep answering; the scenarios
   stop the front with its box.

## What the page needs

- **A visitor**: a client device on the site's LAN switch with an IPv4 address in the LAN's range
  and nothing else (`v<k>` in `scenarios/src/sites.rs`); its line `get <id> noticeboard.local:80 /
  cache=60000 again=1` is what a browser does.
- **The boxes**: config `app.bramble-node.front=<its LAN address>:80` and
  `app.bramble-fabric.front=f<i>`, `front-uplink=<the LAN switch>`; the catalog names
  `bramble-front` (`node-bramble-front.wasm`); the owner's `front-set <site> 10.0.0.250/24`.
- **Events**: `front-holder site= node=` (every box, when its view of the holder changes),
  `front-take`, `front-release` (the box that takes or lets go), `front-named app= name=`; on the
  front device, the journal events `front-listening`, `front-named`, `front-renamed`. A site with
  no holder prints `front-holder node=none`; that is the page's "the cabin is down".

## Not chosen

- **wasmnet's `mdns-responder` composed into the front**, one instance per name: its config is one
  name per device, and the set of names is not known when the composition is built.
- **Each box's own MAC with a gratuitous ARP**: as in 0023.
- **The name taken from the app's image or replicas**: the owner wanted a name the desired state
  states.
- **A front that reads the names from its box while it runs**: it would need a channel from the
  node to the front; a recreate on the rare change is simpler for now (finding 4).
