# 0017. The app host: the reconciler on the node, replicas as devices, endpoints the router trusts

Status: accepted for the "app host" rung (`PLAN.md`, "The store and app ladder"). Builds on 0012
(consumers composed by notes), 0013 (the store over HTTP), 0015 (the app network) and 0016 (the
reconciler). The records and rules are in `docs/protocol.md` ("Apps", "App network").

## Context

0016 left a sans-IO reconciler tested in the seeded simulator; 0015 left an app network that
routes to endpoints a scenario publishes by hand, and `bramble-fabric`, which turns a route table
into `wasmnet:infra` calls. This rung joins them: an owner applies a Deployment on any box, every
box decides whether it runs a replica, the box's **app host** starts the replica as a device of
its own on the box's app segment, the endpoint is published, and the layer 7 routers send
requests to it, and all of it keeps true when a box is lost.

```text
 owner: app-apply <Deployment>          (any box; stdin)
        │ written to the shared map (`apps/site`); every box reads it
        ▼
 bramble-node                                              bramble-fabric        wasmnet
 ┌─────────────────────────────────────────────────┐      ┌───────────────┐
 │ apps consumer (channel 5): the reconciler        │      │ images        │
 │   ▲ members, health, incarnations (gossip)       │      │ (declared by  │
 │   ▲ desired state, facts, endpoints (the map)    │      │  the embedder)│
 │   │ start / stop ──▶ app host ──ReplicaStart────────────▶ start-replica ──▶ infra.apply
 │   │ ◀─ started · ready · failed ── probe (TCP) ◀────── a replica device on segment a<i>
 │   │                     poll every 1 s ─────────────────▶ replicas ──────▶ infra.list
 │   ▼ publish ep/<app>/managed (map write)          │      └───────────────┘
 │ net consumer + layer 7 router: rules 1 to 4      │
 └─────────────────────────────────────────────────┘
```

## Decisions

### The reconciler is the fifth consumer, fed only by notes

`components/bramble-node/src/apps.rs`, channel 5 (which carries nothing), prefix `apps/` (it
keeps nothing), words `app-apply`, `app-delete`, `app-status`. Every point of 0016's "what the
machine needs from its host" arrives through the existing seam:

| The machine needs | From |
|---|---|
| members, health | gossip's notes, as every consumer hears them |
| every member's incarnation, its own included | **a new note, `Incarnation(node, n)`**, told by gossip when a member's incarnation is first known or rises, *before* any health change of the same call (so a box seen `up` again is never judged by its earlier boot's endpoint) |
| desired state, endpoints, the avoid set | the map's `Entries` note (all of them at boot): `apps/…`, `ep/<app>/managed`, and each box's facts (`intermittent`) |
| its writes answered once durable | `Note::Write` / `Note::Written`, as the store's index writes are |
| what became of a replica | **a new note, `Replica { replica, event }`**, told by the host for its app host |
| ticks at its deadline | `Consumer::next_deadline`, as every consumer |

The machine boots when gossip first tells this box's own incarnation (the box is a member);
what was heard before is handed over at once. Two new requests, `StartReplica` and
`StopReplica`, go to the host's app host, as `Program` goes to the fabric. Nothing else in the
seam changed: no consumer holds another, and the order of notes is the host's.

### The app host: replicas as devices, through `bramble-fabric`

`apphost.rs` in the node, sans-IO, behind three effects (`ReplicaStart`, `ReplicaStop`,
`ReplicaPoll`) that the glue carries to `bramble:node/fabric`, which `bramble-fabric` serves over
`wasmnet:infra`. The node imports nothing wasmnet-specific; natively, the host's tests carry the
effects with a fake fabric.

- **Start.** A replica is a device `<segment>-<app>-<incarnation>-<n>` (`a1-site-2-0`) on the
  box's app segment, cabled to it, labelled `bramble=replica` and `bramble-segment=<segment>`,
  with an address of the box's subnet that no replica of the box holds: hosts `0x1_0000` to
  `0x1_ffff` (`fd..:..:1:0` up), handed out in turn, so an address is not given again until the
  range comes round; its gateway is the router, host 1; its MAC is `02:42` and the low 32 bits of
  its address. The incarnation in the name makes names unique across the box's boots.
- **Stop.** `stop` with a grace of 1 s, then `remove`: requests a router sent before it saw the
  withdrawal are still answered. A replica that failed is removed at once.
- **Ready** means **a TCP connection to the template's first port is accepted**, from the node,
  through the box's router: probed every 200 ms, each connect given 300 ms. Not ready within
  30 s: `failed`. A first port that is UDP cannot be probed: ready once the fabric says it runs.
  A template without ports is refused (nothing tells it serves). Not chosen: an HTTP `GET` of a
  health path (Kubernetes' readiness probe): the template has no field for it in our subset, and
  wasmnet's `http-server` health route is opt-in; a TCP accept is what every server does.
- **Failed** is: the fabric refused the start (an unknown image, arguments, a reserved key), the
  replica not ready in 30 s, or the fabric no longer running it: it trapped (`crashed`), its
  program returned (`apps` non-empty), it was stopped from outside, or it is gone. The fabric is
  asked every **1 s** while the box has replicas (`wasmnet:infra`'s `list`; its calls never
  yield and there is no push).
- **At boot** the app host asks the fabric what it runs before it starts anything, and removes
  all of it at once: replicas left from before a crash of the box (a box's device stopping does
  not stop the devices it created) are gone, as 0016 assumes.
- **Bounds.** 8 replicas per box at once (a start past it fails); 65,536 addresses; a document of
  16 KiB (the map's value cap), on a command line of at most 64 KiB (every byte `%XX`).

### An image is a name the fabric resolves from what the embedder declares

`bramble-fabric`'s config declares the images a box may run:
`app.bramble-fabric.image.<image> = <catalog name> <key>=<value> ...`: a component of the
fabric's catalog (the embedder's `set_component_resolver`, and `set_infra_catalog` if it limits
it) and the settings it starts with. The scenarios declare `static-site:1` to `:3`, each wasmnet's
public `http-server` with `listen=[::]:{port}`, `instance={replica}`, `version=<n>`. Nothing is
fetched; a box runs no image its embedder did not declare.

**Mapping a template onto a wasmnet device.** wasmnet's devices take their settings from
`wasi:config` and get **no environment variables and no arguments** (wasmnet-host builds every
device's WASI context with no args and no env). So a replica's config is the image's settings
(placeholders `{replica}`, `{port}`, `{address}` filled), then the template's `env`, each entry a
config key and its value (later wins), then `mac`, `ipv6`, `ipv6-gateway`, which the environment
may not set. *0018: the node's app host adds the replica's facts (`app.bramble.*`) after the
environment, which may not set them either.* A template with `args` is refused, every time, on every box: the app cannot run, and
the reconciler says `app-cannot-run`.

**What taking an image from the store would need.** The store holds whole objects of at most
1 MiB by content address and serves them to any box; a component is a few hundred KiB to a few
MiB. To run one from the store:

1. a chunked object (or a manifest of objects) for components over 1 MiB;
2. `wasmnet:infra` to create a device from bytes, not only from a catalog name: a `component`
   given as bytes or a digest the caller supplies (wasmnet resolves names through its embedder's
   resolver only, and an in-world controller cannot add to the catalog);
3. compiling it: wasmtime compiles a component on load (seconds for a large one, on a phone
   more), so a cache of compiled artifacts per box, keyed by the component's hash, belongs to
   the host, not the store;
4. trust: an image named by its hash in the Deployment (`image: sha256:…`), so a box runs only
   the bytes the owner meant, whatever the store returns.

None is faked here.

### The endpoint record, version 2

`ep/<app>/<replica>`, under the owner's owned keys:

```text
 version (u8, 2) · kind (u8: 1 http, 2 socket) · address (16) · port (u16)
   · incarnation (u64): the publisher's, when it wrote the record
   · template (u8: 0 none, 1 one follows) · [template id (32)]
```

29 bytes, or 61 with a template. The reconciler publishes **one record per box and app**, under
the replica name `managed` (`ep/site/managed`), with its template; replicas placed by hand
(`endpoint-put`) use any other name and carry no template. Version 1 is no longer read (nothing
kept one: the scenarios start from empty disks). Not chosen: a key without a replica name for the
reconciler (`ep/site`): it would change the key grammar the router and the scenarios read, for no
gain over one reserved name.

### The layer 7 router's rules

An endpoint is live while

1. its owner is a member seen `up` (or is this box), whose `net` record's subnet holds the
   address and overlaps no other's (0015);
2. **its incarnation is the one this box's gossip holds for the owner now** (a record from an
   earlier boot names a replica gone with that boot; one whose incarnation is not known yet is not
   trusted either);
3. it has not failed a request here in the last 5 s (0015); *0018: a `503` answer is not a
   failure: the request goes on to the next live replica, and the replica stays in;*
4. **if it names a template**: the app is wanted here (the map holds a valid Deployment of it),
   and either it names the Deployment's template, or no endpoint of the app naming that template
   is live by rules 1 to 3.

So **during a new version** the old replicas take every request until the first replica of the
new template is ready, and from then on none: through any one box, a client sees the old version,
then the new, never both in turn; and an update that never becomes ready leaves the old version
serving. Two boxes may switch a few milliseconds apart (each when its map has the first new
endpoint). **A deleted app** has no live endpoint at once on every box whose map holds the
tombstone, whatever records are left, and is answered `404`. Not chosen: mixing versions in turn
during the update (what rules 1 to 3 alone give): a client would see versions alternate.

### Who may reach the store from the app network

The store interface answers a client whose address lies in the mesh's prefix (the app network)
**only if it lies in this box's own subnet**: its own replicas. Others are `403 AccessDenied` and
closed. LAN clients (IPv4, or IPv6 outside the mesh prefix) are served as before.

- *It protects against*: a replica on one box reading or writing through another box's store
  interface (a compromised or buggy app reaching every box), and an app reaching a store it was
  not placed beside.
- *It does not protect against*: anything on the LAN (no authentication, as in 0013); a replica
  of another app on the same box (every replica of a box reaches its store, all of it); a forged
  source address (wasmnet's router does no source check, gap 21: a replica that forges an address
  of another box's subnet gets its SYN through, but the answer is routed to that subnet, so a TCP
  connection cannot be completed blind; UDP is not served). It is a reach rule, not
  authentication: credentials per app are the next step (0013, "Authentication").

### Owner commands and events

`app-apply <document>`, `app-delete <name>`, `app-status <name>` on stdin; `delete` was the map's
word already. **A multi-line document arrives on one line in the node's text form** (`text.rs`):
every byte outside printable ASCII, and `%`, `"`, `\`, `@`, as `%XX`, so line ends are `%0A`
and spaces `%20`. It is lossless (the map keeps the text as written, 0016) and needs no quoting.
Not chosen: the rest of the line taken raw (a minified document only, and line ends lost), or a
here-document protocol on stdin (a second framing for one command). Replies: `reply command=app-
apply app=site applied=yes`, `deleted=yes`, `found=no`, `refused=<why, by path>`, and for status
`replicas`, `template`, `placed`, `ready`, `older`. Events: `app-ready`, `app-failed`,
`app-cannot-run`, `app-stand-in`, `app-step-back`, `app-refused`, `app-publish`, `app-withdraw`,
and the app host's `replica-start`, `replica-ready` (with `after-ms`), `replica-failed`,
`replica-stop`, `replica-orphan`.

## Scenarios on wasmnet

`scenarios/tests/apps.rs`. Four boxes with the app network (0015), each declaring the images
`static-site:1` to `:3`; one client device on the LAN asking for `site` through the box ranked
last (it never runs a replica), with `Host: site`. The boxes' keys are fixed
(`script::fixed_keys`), so placement is known before a run (n2 and n0 are chosen, n1 is next,
n3 last); the RNG seeds still drive everything else. Each runs at RNG seeds 1 and 2, twice per
seed, with identical journals, captures and disks. The whole file takes about 25 s of wall time.
Seeds 1 and 2 gave the same numbers below.

| Scenario | What it shows |
|---|---|
| *an app on two boxes* | Applied on n0 at 3 s. Only n2 and n0 start a replica; both ready 211 ms after the apply; the first request answered 250 ms after it (requests go every 50 ms; the five before were `404`, the app having no endpoint yet). Then 435 requests, all `200`, 213 and 212 to the two replicas. |
| *its box is unplugged* | n2 (ranked first) unplugged at 10 s (device stopped, cable cut) for 60 s. Every one of 1,130 requests (one per 100 ms, 6 to 119 s) answered; 2 were retried on the other replica (sent to n2's in the first instants after the cut), 2 slower than 50 ms. n1 saw n2 `down` at 24.3 s, stood in at 54.3 s (30 s later), was ready at 54.5 s and answered from 54.6 s. n2 came back at 70 s, removed its replica left from before, ran a new one ready at 70.21 s; n1 stepped back at 70.21 s. From n1's ready replica to the end, at least two ready replicas at every 100 ms. At the end: n2 and n0. |
| *scale up and down* | 2, then 3 (applied on n2 at 15 s), then 1 (on n3 at 30 s): ready on {n2, n0}, then {n2, n0, n1}, then {n2}; 365 requests, all `200`, shared 35/35, 33/34/33, then 95 to one. |
| *a new version* | `static-site:1`, then `static-site:2` applied at 15 s. 540 requests, all `200`, none retried; every answer says its version: `1` until 15.25 s, then only `2` (the first replica of version 2 ready 250 ms after the apply). |
| *the app is deleted* | Deleted at 15 s from n3, which runs none. The client is answered `404` from the request sent at 15 s on; nothing runs, and every box's map holds the desired state's tombstone and no live endpoint of the app. |
| *both sides of a split* | {n2, n1} and {n0, n3} apart from 10 s to 75 s; a client on each side. Each side stood in for the chosen box it lost: at 74 s four replicas were ready, and each side's client was answered by its own two (50/50). Every request on both sides answered. After the heal: n2 and n0 again. |
| *a replica crashes* | n2's replica stopped from outside at 12 s; n2 saw it at its next poll (12.0 s), withdrew its endpoint, and had a new one ready at 13.2 s (the 1 s backoff, then 210 ms). 440 requests, all `200`; meanwhile all 24 went to n0's. |
| the earlier scenarios | green, with endpoints of version 2 (the appnet scenarios place replicas by hand with `endpoint-put`). |

**The cross-level check** (`the_cross_level_check`): `bramble-sim`'s own `an-app-on-two-boxes`
and `its-box-is-unplugged` (five boxes each), played through the driver on wasmnet at seed 1, and
in `bramble-sim` with the same keys (`Simulator::with_keys`). Both chose n0 and n2; in the second
both stood in with n1; both ended with endpoints on n0 and n2. In the simulator a start takes
0.5 to 3 s; on wasmnet 210 ms.

Natively (`host/tests.rs`, `net.rs`, `bramble-fabric`): three boxes with a fake fabric apply an
app, run it on two, route to both through the third, see a replica vanish and start it again,
refuse a store client from another box's subnet and serve one from its own, delete the app
(`404`); an image that does not resolve fails three times and says it cannot run; the router's
incarnation and template rules; the replica's device spec (image settings, placeholders, env,
reserved keys, arguments refused).

## Measurements

From the scenarios above and `measure_apps` (`--ignored --nocapture`), seeds 1 and 2 (equal).
Links have 500 µs latency each way and no rate (0010 gap 8), so times are round trips and
waits, not bandwidth.

| What | Measured |
|---|---|
| `apply` to the first request answered | 250 ms (client asking every 50 ms) |
| `apply` to both replicas ready | 211 ms: the write and the map's spreading (a few ms), the fabric's start (at once), one probe cycle (the first probe goes 200 ms after the start) |
| a box lost to the stand-in serving | 44.6 s: 14.3 s until `down` (15 s after the last beat), the 30 s stand-in interval, 210 ms to ready, 80 ms to the next request |
| the box back to the stand-in stepping back | 210 ms (its new replica ready), then 1 ms |
| requests failed during each transition | 0 in every scenario; retried on another replica: 2 when the box was unplugged, 0 otherwise |
| fuel for a start (3 to 5 s around the apply) | the replica 0.42 M; its box's node 8.3 to 9.6 M against 7.9 M for a box without one (the node's share of the start, the probes and the map writes: about 0.4 to 1.7 M); the box's router 4.9 M against 0.13 M (probes and their neighbour discovery); its segment switch 0.03 M |
| what one app adds to the map | 3 entries, 637 bytes of keys and values: the Deployment (419 bytes with its key, as written here over several lines) and one endpoint per ready replica (48 bytes of key, 61 of value) |
| what one app adds to idle traffic | **nothing**: 440 frames and 84,720 bytes on all links in a quiet 10 s (25 to 35 s) with the app running and without it. The reconciler sends nothing; the app host polls the fabric (a call, no frames) and probes only until ready; the replicas are asked nothing |

- *Why 210 ms to ready*: the probe interval. A replica of `http-server` listens within the
  instant it starts; a probe at once would find it ready in a few ms, and a refused connect costs
  a round trip. Not tuned: a real component compiled at start takes far longer than 200 ms.
- *Polling*: a box with replicas calls the fabric once a second; it costs fuel in the node and
  nothing on the wire (gap 27).

## Gaps in public wasmnet

Numbered after 0015's; the earlier lists still hold.

25. **No environment and no arguments for a device.** wasmnet-host builds every device's WASI
    context with no arguments and no environment; settings are `wasi:config` keys only. A
    Kubernetes template's `env` maps onto config keys, but `args` cannot be given. Ask: `args`
    and `env` in a device spec (`wasmnet:infra`) and in `DeviceConfig`.
26. **A device is created from a catalog name only.** An in-world controller cannot hand
    `wasmnet:infra` the bytes (or a digest) of a component it fetched; the embedder's resolver
    must already know it. So an image cannot come from the store. Ask: a spec `component` given
    as a content digest the controller supplies bytes for, checked by the host, compiled once
    and cached per digest.
27. **No change feed that wakes a controller.** `wasmnet:infra`'s calls never yield; `watch` is a
    pollable feed. The app host asks every second while the box has replicas, so a crash is seen
    up to a second late, and a box with replicas polls forever. Ask: a pollable (a `wasi:io`
    pollable, or a stream) that is ready when a device the caller owns changes phase.
28. **A device cannot be made to trap from outside.** A replica crash is played as an operator
    stop (`Op::StopDevice`); the fabric reports it `stopped`, not `crashed`. Ask: an operator op
    that makes a device trap, to test the `crashed` path.
29. **Owned devices outlive their owner.** A box (its node device) stopped and started again finds
    its replicas still running, under its own name as owner: the app host removes them at boot,
    which wasmnet could do itself. Ask: an option to stop (or remove) a controller's devices
    with it, as a power cut does.
30. **No resource limits but fuel.** `wasmnet:infra` has no quota of devices, memory or CPU per
    controller; the app host bounds itself (8 replicas, 65,536 addresses). Ask: a limit of
    devices per controller, and memory per device, in the spec.
31. **Still: `wasmnet:infra` is off in multi-site networks** (gap 22): replicas could not be
    started in a split simulated across two sites. The split here is a partition on one site.

## What the first real app needs next

A static site served from the store by two replicas, behind the layer 7 router. *0018: built
(`apps/pages`); items 1 to 3 and 5 are done as marked, 4, 6 and 7 still hold.*

1. **A site server component** (ours, `components/`): an HTTP handler that answers `GET` and
   `HEAD` of a path from objects in the store, `Content-Type` from the index (0014), `ETag` from
   the object hash, `304` for `If-None-Match`; `/` and directories map to `index.html`.
   *0018: done, with a not-found document and `503` when the store cannot give a page.*
2. **What config a replica is given**: its bucket and prefix (`env`: `app.site.bucket=photos`,
   `app.site.prefix=public/`), and its store's address, which the app host must supply, not the
   owner: a placeholder (`{store}`) the fabric fills with this box's store interface address
   (the node's IPv6 on the LAN, port of `http`), so a replica always talks to **its own box's
   store**: the reach rule above lets it, and the store reads whole objects from any box.
   *0018: not a placeholder: the node's app host adds the replica's facts after its `env`
   (`app.bramble.store`, from the node's config `apps-store`, and `app.bramble.app`,
   `.replica`, `.node`); the env keys are `app.bramble-app-pages.bucket` and `.prefix`.*
3. **The store interface on IPv6** on every box with apps (`http` = `[::]:8080`), which today
   the scenarios leave off for apps. *0018: done in the site scenarios (`AppNet::store`).*
4. **An index document**: the site's file list is the store's listing (`?list-type=2`, 0014); no
   separate index object is needed for a static site, but a site that wants atomic publishes
   needs one (a manifest object naming each path's hash, swapped in one write), or two
   versions of a page can be served across one update.
5. **Caching**: a replica keeps small objects in memory by hash (content-addressed, so never
   stale), bounded; answers carry `ETag` and `Cache-Control` for the browser. The node's store
   already reads an object from a box that holds it when its own does not. *0018: done; a
   cached object is served only after a store `HEAD` names its hash, since a key's hash does
   change.*
6. **Images from the store** (gap 26 and "What taking an image from the store would need"),
   or the site server declared as an image of every box's fabric meanwhile.
7. **Keep-alive to replicas** in the layer 7 router (0015's open question) once real pages with
   many assets flow.

## Not chosen

- **The app host as a consumer** (a sixth, with its own channel): it speaks to the fabric and to
  replicas, not to other nodes; like the layer 7 router it is a part of the host beside the
  consumers, reached by requests and answering by notes.
- **Readiness by the fabric's phase alone** (`running`): wasmnet runs a device before its program
  listens; the first requests would be refused.
- **An HTTP readiness probe** (`GET /healthz`): see "Ready" above.
- **Starting replicas with wasmnet's `replicas` controller app**: it reconciles a count of one
  device spec on one switch from its own config; our placement is the reconciler's, per box.
- **Stopping replicas by `stop` and leaving them** (to start again faster): a stopped device
  keeps its address and name, and a new template needs a new spec anyway.

## At least, not at most: shown, not avoided

*both sides of a split* runs four replicas while the halves are apart (each side its wanted
two); *its box is unplugged* runs three for the moment between the returning box's replica
being ready and the stand-in stepping back; *a new version* runs up to four while each box
replaces its own. 0016's guarantee holds on wasmnet as in the simulator: at least the wanted
number once quiet, on the placed boxes.

## Departures from the brief

- **Commands are `app-apply`, `app-delete`, `app-status`**: `delete` was already the shared
  map's word.
- **Unplugging is power and cable**: the box's device is stopped and its frames (node and
  router) dropped, as 0015 cut a cable; its replicas, devices of their own, keep running behind
  the cut (wasmnet does not stop a controller's devices with it, gap 29) and are removed by the
  box when it boots.
- **A crash is an outside stop** (gap 28); the fabric reports `stopped`, which the app host
  treats as failed like `crashed`.
- **Fixed keys in the scenarios** (box `i`'s key is `[i + 1; 32]`, put on its disk as gossip's
  stored state before it boots): placement is a function of node ids, and the tests and the
  cross-level check need to know it. `bramble-sim` gained one builder method,
  `Simulator::with_keys`, for the check; nothing else in it changed.
- **No change to the protocol crates.** `bramble-apps`, `bramble-gossip` and `bramble-state` are
  used through their public surfaces (`Node::incarnation`, from 0016, is what gossip's new note
  reads).

## Open questions

- **Readiness beyond accept.** A TCP accept says the server listens, not that it can serve
  (its store reachable, its cache warm). A readiness path in the Deployment (Kubernetes'
  `readinessProbe.httpGet`, outside the subset today) is the next step when an app needs it.
- **The stand-in interval** (30 s, after 15 s to `down`): an app is short a replica for about 45
  s after a box is lost. Shorter costs replicas moved on every nap of a box.
- **Polling the fabric** (gap 27): once a second per box with replicas, forever. Fine at home
  scale; a pollable from wasmnet would make it free.
- **Who may reach the store** is a reach rule, not authentication: per-app credentials are
  needed before two apps that must not read each other's objects share a box.
