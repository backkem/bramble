# 0018. The first app, Pages: static pages served from the store, by two replicas, through any box

The app was first called `bramble-site`; it is now **Pages**, crate and component
`bramble-app-pages` in `apps/pages/`, config `app.bramble-app-pages.*`, `--test pages`
(decision 0019: "site" names a place, and apps live apart from the system by name and place).

Status: accepted for the "first app" rung (`PLAN.md`, "The store and app ladder"). Builds on 0013
and 0014 (the store over HTTP, content types), 0015 (the app network, the layer 7 router), 0016
(the reconciler) and 0017 (the app host). Amends 0017 where marked there. The app's rules are in
`apps/pages` (its crate docs); what a replica is told, and the router's new rule, are
in `docs/protocol.md` ("Apps", "On the node"; "Layer 7 router").

## Context

The general case of an app, as the owner put it: store-backed, stateless, at least two replicas.
Its first instance is a static site. Everything it needs was built on the rungs below; this rung
is the component that uses them, and what using them showed.

```text
 a visitor ──HTTP──▶ any box's layer 7 router ──▶ a live replica of "site" (its own device,
                                                   on some box's app segment)
                                                        │ GET or HEAD /web/<path>
                                                        ▼
                                              that box's node: the store interface (IPv6)
                                                        │ the object, from this box or a holder
                                                        ▼
                                              the mesh's store (two copies of every file)

 the owner:  puts the site's files into the bucket `web` (through any node), applies the app
```

## The owner's three steps

```text
1. put the files      PUT /web/index.html (Content-Type: text/html; charset=utf-8), … through any
                      node's store interface, waiting for safe
2. apply the app      app-apply <Deployment: image site:1, env app.bramble-app-pages.bucket=web>
3. visit              GET / with Host: site, through any box's layer 7 router
```

## Decisions

### The app: `apps/pages`

A WASI 0.3 component in wasmnet's app shape (it exports `wasi:cli/run`, imports `wasi:sockets`,
`wasi:clocks`, stdout and `wasi:config`), composed with wasmnet's netstack as
`node-bramble-app-pages.wasm` (`compositions/bramble-app-pages.wac`). The logic is sans-IO and tested
natively and inside wasmtime: `path.rs` (target to key), `site.rs` (the rules and the cache),
`http.rs` (heads); `component.rs` is the glue, one task polling the listener, the connections and
stdout. It uses only standard WASI 0.3 and `wasi:config`; nothing of wasmnet but the app shape.

**The rules.**

| Request | Answer |
|---|---|
| `GET` or `HEAD` of a path that names an object | `200`, the store's `Content-Type` and `ETag` (SHA-256), `Cache-Control: no-cache`, `X-Content-Type-Options: nosniff` |
| `/`, or a path ending in `/` | that folder's index document, `index.html` |
| a path that names nothing | the not-found document `404.html` with status `404`; a plain `404` if there is none, or it cannot be had |
| `If-None-Match` naming the current hash | `304` |
| the store names the object but cannot give it now (`503`), is busy, or cannot be reached | `503`, `Retry-After: 2`, `Cache-Control: no-store`; never another page |
| any other method | `405`, `Allow: GET, HEAD` |
| a body (`Content-Length` above 0, `Transfer-Encoding`) | `413` or `501`, closed |
| a bad path | `400`; over 2,048 bytes `414` |

- *Paths* are percent-decoded first and checked after, so `%2F` is a `/` and `%2e%2e` a `..`.
  Refused: `.` and `..` segments, empty segments (`//`), control bytes, `\`, bytes that are not
  UTF-8, a fragment, a target that is not origin-form. The query is dropped (`?v=3` cache-busting
  works). A key too long for the store (250 bytes with the bucket) is missing, without asking.
  The key goes to the store percent-encoded, every byte but `A-Z a-z 0-9 - . _ ~ /`, so the store
  decodes exactly it (a property test). *Not chosen*: normalising `..` (RFC 3986's
  remove_dot_segments): browsers already do, so a request that still has one is crafted, and a
  cache in front could resolve it differently; redirecting `/docs` to `/docs/` (S3 website
  hosting does): an extra store ask on every `404`.
- *Missing pages* never loop: the not-found document itself missing is a plain `404`, and
  `If-None-Match` never turns a `404` into a `304`.

**Caching: hold recently used objects, and serve one only after the store's index names its
hash.** A `GET` whose key the cache does not hold, from a visitor that names no `ETag`, is one
store `GET`. Otherwise the store is asked a `HEAD` first, which it answers from its index alone
(it reads and fetches no bytes; 0013): the visitor's `ETag` matching gives `304`, the cache
holding that hash's bytes serves them, anything else is then a store `GET`. The cache is by key
and hash, least recently used first out, 4 MiB by default (`cache-bytes`; `0` holds nothing), an
object over a quarter of it not kept.

- *The bound.* A changed file is served changed as soon as the replica's box's index names the
  new hash: the time the change takes to reach that box's shared map, and nothing of the cache's
  own. Measured below: on a quiet mesh no visitor got the old page once the owner had been told
  the change was safe.
- *Never a mix.* Bytes of a hash never change (the store names objects by SHA-256), so an answer
  is either one store answer, or one `HEAD` and the cached bytes of exactly the hash it named.
  The scenarios check every body against its `ETag` (the visitor hashes what it got); a property
  test plays random changes, deletes and unavailable objects between requests and finds every
  answer's body to be the bytes of the version its `ETag` names, and that version current.
- *What it buys* (measured below): the bytes of a page do not cross the replica's link twice,
  and the node reads no object for a page view. *What it does not*: the round trip to the
  store, which every view still makes. A cached page is served even when the store cannot give
  its bytes now (the index names its hash, the cache holds exactly those bytes): an availability
  gain the scenarios show.
- *Not chosen*: a time to live (a stale page for up to that long); trusting the cache without
  asking (stale forever after a change); a conditional store `GET` (`If-None-Match`): the node
  answers it only after reading the whole object (`s3.rs`, `found`), so it would cost the node
  what the `HEAD` saves. Answering a conditional `GET` from the index is a platform job (below).
- *For browsers*: `Cache-Control: no-cache` and the `ETag`: a browser keeps the page and asks
  each time, and is answered `304` while it is current. Not chosen: a `max-age`, which would let
  a browser show an old page after a change, past any bound the site can state.

**Failure answers let the router try another replica.** A replica whose store cannot give the page
answers `503` with `Retry-After`. The layer 7 router, for a `GET`, `HEAD`, `PUT`, `DELETE` or
`OPTIONS` answered `503`, sends the request on to the next live replica in turn (within its three
tries), and relays the last `503` when none is left; it does not leave the replica out, since a
`503` may concern one object. This is the one change to the router (`ingress.rs`,
`elsewhere`), the way `proxy_next_upstream http_503` works in nginx. *Not chosen*: closing the
connection without an answer (the router already retries that, but it also leaves the replica out
for 5 s, for one object); a header the router must know (`x-bramble-retry`): any app's `503` means
the same.

**Bounds.** Every allocation a visitor drives is bounded (`limits` in the crate):

| What | Bound | Past it |
|---|---|---|
| visitor connections | 64 (listen backlog 64) | closed at once (the router tries another replica) |
| a request head | 8 KiB, 32 fields | `431`, closed |
| a head, from its first byte | 10 s | `408`, closed |
| a connection waiting for its next request | 15 s | closed |
| requests on one connection | 100 | the last says `Connection: close` |
| connecting to the store | 500 ms | unreachable: `503`, and for 1 s every request is `503` at once |
| one store exchange | 5 s | `503` |
| store `GET`s at once (a `HEAD` holds no object) | 8 | `503` at once |
| a store answer | 1 MiB and a head | `503` |
| writing an answer | 30 s | dropped |
| the cache | 4 MiB (at most 64 MiB) | least recently used out |

So a replica holds at most 8 store answers of 1 MiB, 64 heads of 8 KiB and its cache: about
13 MiB. Every limit is under the router's: its answer wait (10 s) is longer than the site's
store exchange (5 s), so a slow store is a `503` the router can act on, not a `504`.

### What a replica is told, and by whom

wasmnet's devices get no environment and no arguments (0017, gap 25); a replica's settings are
its `wasi:config` keys. They come from three places, in this order, later winning:

1. **the image** the embedder declared: `site:1` is `bramble-app-pages
   app.bramble-app-pages.listen=[::]:{port} app.bramble-app-pages.instance={replica}`;
2. **the Deployment's `env`**: `app.bramble-app-pages.bucket=web`;
3. **the box's app host**, the replica's facts, as Kubernetes tells a pod its name, its IP and
   its node through the downward API:

| Key | Value |
|---|---|
| `app.bramble.app` | the app's name |
| `app.bramble.replica` | the replica's name on its box (`site-2-0`) |
| `app.bramble.node` | the box's node id |
| `app.bramble.store` | where it reaches its own box's store interface: `[fd00:1a::1]:8080`, from the node's new config key `apps-store` |

A template whose `env` sets a key under `app.bramble.` fails to start on every box (the facts are
the host's to tell); an app ignores facts it does not know, so more can be added. *Not chosen*:
a `{store}` placeholder in the image's settings (0017's sketch): the fabric would have to know the
store's address, which is the node's; and every image would have to spell the key.

**A replica talks to its own box's node.** 0017's reach rule lets a node's store interface answer
only its own box's replicas, and the store reads an object from any box that holds it, so a
replica never needs another box's interface. The store interface is on the LAN's IPv6
(`http = [::]:8080`: every IPv6 socket in WASI is v6-only, so it is IPv6 only on these boxes,
and the owner's client gets an IPv6 address on the LAN too).

**When that node is down while the replica runs.** A box's node device can stop while its
replicas keep running (wasmnet does not stop a controller's devices with it, 0017 gap 29). Then
the replica cannot reach its store: its connect fails within 500 ms and it answers `503`, and for
the next second every request at once, so the router sends visitors to another replica. Meanwhile
the routers stop choosing it as soon as its box is not `up` (rule 1), and its box removes it when
it boots. If the node is down but the box's router still runs, the replica stays reachable and
honest: `503`s, never a page.

### The image

Declared in the embedder's catalog under a name, as 0017 requires: the scenarios' boxes declare
`site:1` and `site-nocache:1` (`cache-bytes=0`), both naming the catalog component
`bramble-app-pages`. **The component's bytes do not come from the store yet**: wasmnet creates a device
from a catalog name only (0017, gap 26), and the store holds whole objects of at most 1 MiB while
`node-bramble-app-pages.wasm`, the site composed with the netstack, is 1,513,531 bytes.

## Scenarios on wasmnet

`scenarios/tests/pages.rs`. Four boxes with the app network; every box serves its store interface
on the LAN's IPv6 and tells its replicas where (`AppNet::store`). The owner's client `c0` puts four
files through one node with `wait=safe`: `index.html` and `404.html` (`text/html; charset=utf-8`,
real HTML), `css/site.css` (`text/css`), `img/logo.png` (`image/png`, 3,000 made bytes). A visitor
`c1` asks through the box ranked last, which never runs a replica, cycling `/`, `/css/site.css`,
`/img/logo.png`, `/missing.html`, `/index.html?v=2` and `/img/`, and checks every answer: status,
type, and the SHA-256 of the body against both the `ETag` and the bytes the owner put. Each runs at
RNG seeds 1 and 2, twice per seed, with identical journals, captures and disks. The file takes
about 23 s of wall time. Placement with the fixed keys: replicas on n2 and n0, n1 stands in, n3
runs none and is the visitor's way in. Seeds 1 and 2 gave the same numbers except where shown.

| Scenario | What it shows |
|---|---|
| *a site on two boxes* | Files put through n1, all safe at 3.045 s; applied on n0 at 4 s; both replicas ready at 4.21 s. 120 visits from 6 s, one every 100 ms: every one right (status, type, the body's SHA-256 equal to its `ETag` and to the bytes the owner put), from both replicas; `/missing.html` and `/img/` get the bucket's `404.html` with `404`. A page view takes 22 ms on the visitor's clock (30 ms for the first, which resolves neighbours). |
| *the capture of one page view* | One `GET /` alone at 20 s, answered by n0's replica. `GET / HTTP/1.1` is plain text in the captures of the visitor's link, n3's link (the layer 7 router), n3's and n0's routers' links and the replica's own link; the replica's ask of its store, `… /web/index.html HTTP/1.1`, on its link, n0's router's links and n0's link; `HTTP/1.1 200 OK` back on the visitor's link. |
| *pull the plug on a replica's box* | n2 unplugged from 15 s to 75 s; 1,000 visits through n3 from 8 s to 108 s, every one right. 2 were sent to n2's replica in the first second and retried on n0's after the 300 ms connect timeout (330 and 322 ms); the rest took 22 to 30 ms. n1 stood in and first answered at 59.6 s (44.6 s after the plug, as 0017 measured); from 100 s on, n2 and n0 again. |
| *pull the plug on the box that took the upload* | n1, through which the files were put, destroyed with its disks at 10 s (the files were safe at 3.045 s). The replicas run `site-nocache:1`, so every view reads the store: 290 visits after it, every one right. |
| *the site changes* | `index.html` overwritten through n0 at 15 s, the put answered `safe` at 15.010 s. The last old page was asked at 14.95 s, the first new at 15.00 s: the bound, on a quiet mesh, is under one visit (50 ms). Both replicas served the new page; no replica started again. |
| *the files are not there yet* | Applied at 3 s, visits from 5 s, files put at 10 s. 50 visits before: every one a plain `404` from a replica (no `ETag`: no object), never a page. All safe at 10.045 s; the 89 visits after, all right. |
| *both sides of a split* | {n2, n1} and {n0, n3} apart from 10 s to 75 s, a visitor on each side, one every 200 ms; `index.html` changed through n2 (side a) at 30 s. Side b served everything it was asked, the old index throughout the split. Side a had no copy of the old index: 33 visits of it got `503` (the first few waited 2.1 to 4.9 s, while the store first tried a holder across the split; then 10 ms), until the change at 30 s gave side a a new index, served from then on; 3 more `503`s came while those slow `GET`s held every slot. Never a wrong page on either side. After the heal side b served the new index from 76.5 s (seed 1) and 75.3 s (seed 2), and both sides served every page. |
| the earlier scenarios | green: the replica facts and the router's `503` rule change nothing they play. |

Found by the split while writing it: at first every store exchange counted against the 8 slots,
so the slow `GET`s of the missing index held them all and the replica answered `503` even for
pages its cache held (40 `503`s). Only a `GET` holds object bytes, so only `GET`s count now; a
cached page needs a `HEAD`, which is served.

Natively (`bramble-app-pages`, 24 tests, also inside wasmtime): the settings and their errors; paths
(what is refused, a property test that no target panics and that every key round-trips through
the store's path); heads and store answers (bounds, no bytes panic); the rules against a fake
store (index and not-found documents, `304`, `HEAD`, the cache serving only the hash the index
names, a type changed alone, `503`, the unreachable store's backoff, what is refused before the
store is asked); the cache's bound and order; and the law above (random changes, deletes and
unavailable objects between requests: every body is the bytes of the version its `ETag` names,
that version current). In the node (`host/tests.rs`): every replica started is told its facts;
an `env` that sets one is refused; a replica answering `503` hands the request on and is not left
out, and with no other the `503` is relayed with its `Retry-After`.

## Measurements

`measure_pages` (`cargo test -p bramble-scenarios --test pages -- --ignored --nocapture`): the
mesh above, the files put at 3 s, the app applied at 4 s, then single `GET`s through n3, 1 s
apart, so that the router's turn gives each replica its first view and then the first replica its
second: `/` (177 bytes) at 10, 11 and 12 s, `/img/logo.png` (3,000 bytes) at 14, 15 and 16 s.
Frames and bytes are counted where sent, per link, from each request to 200 ms after; fuel per
device over the same window (`script::Watched`, the journal checked equal to a plain run's).
Links have 500 µs latency each way and no rate (0010 gap 8). Images `site:1` (cache) and
`site-nocache:1`; seeds 1 and 2 gave the same frames, bytes and times.

| One page view | `/`, cold | `/` again, cache | `/` again, no cache | logo, cold | logo again, cache | logo again, no cache |
|---|---|---|---|---|---|---|
| visitor's time | 30 ms | 22 ms | 22 ms | 22 ms | 22 ms | 22 ms |
| the site's store exchange | `GET`, 8 ms | `HEAD`, 8 ms | `GET`, 8 ms | `GET`, 8 ms | `HEAD`, 8 ms | `GET`, 8 ms |
| visitor's link | 15 frames, 1,488 B | 10, 1,110 B | 10, 1,110 B | 11, 3,979 B | 11, 3,979 B | 11, 3,979 B |
| the router's box (n3's link) | 26, 3,076 B | 19, 2,526 B | 19, 2,526 B | 23, 8,438 B | 23, 8,438 B | 23, 8,438 B |
| the replica's link | 16, 2,238 B | 16, 2,062 B | 16, 2,238 B | 20, 8,166 B | 19, 5,093 B | 20, 8,166 B |
| the replica's box's node | 19, 2,592 B * | 15, 2,098 B * | 15, 2,274 B * | 12, 4,433 B | 11, 1,360 B | 12, 4,433 B |
| fuel: the replica | 1.49 M | 1.57 M | 1.57 M | 1.86 M | 1.71 M | 1.90 M |
| fuel: its box's node (the store) | 2.61 M * | 2.08 M * | 2.10 M * | 2.09 M | 1.82 M | 2.10 M |
| fuel: n3 (the layer 7 router) | 3.44 M | 2.82 M | 2.82 M | 3.49 M | 3.60 M | 3.60 M |
| fuel: the visitor | 0.33 M | 0.31 M | 0.31 M | 0.67 M | 0.67 M | 0.67 M |

\* n0's link carries 6 frames, 1,089 B of the mesh's own traffic in any 200 ms (n2's: 2, 363 B),
and its fuel includes that work. The routers on the path spend 3 to 31 M in these windows,
growing from window to window and as much on a router off the path: wasmnet adds a device's fuel
at its next poll (0010 gap 9), so it is not attributed here.

- *A page view is three HTTP exchanges*, visitor to router, router to replica, replica to store,
  each on its own TCP connection: 22 ms is about eleven round trips of 1 ms between neighbours,
  on six to eight cables each way. The site's own part is its store exchange, 8 ms. Measured;
  the split inferred from the hop count, as in 0015.
- *What the cache saves*: the object's bytes once on the replica's link and once on its node's
  (176 B of 2,238 for the page, 3,073 B of 8,166 for the image), and the node's read of the
  object (0.28 M fuel for the image; nothing measurable for 177 bytes). *What it does not*: the
  time (22 ms either way: a `HEAD` and a `GET` are the same round trips) or the replica's own
  work (a connection to the store either way). It is worth more as files grow, and nothing more
  as visits grow, until the round trip itself goes (a keep-alive connection to the store).
- *A replica on a box without a copy*: the second cold view of the image, by n0's replica, took
  26 ms; n0 fetched the object from n2, which sent 3,798 B more on its link.
- *A replica at rest* costs nothing: 0 fuel and 0 frames on its link over 10 quiet seconds (30 to
  40 s), with the cache and without. The app adds to the map only what 0017 measured (the
  Deployment and an endpoint per replica).
- *How long a visitor waits when a replica's box is lost*: from *pull the plug*: the requests
  sent to the lost replica in the instant after (2 of 10 in the first second) took 322 and 330
  ms, the router's 300 ms connect timeout and a retry; none failed; after that the replica is
  left out (5 s) and then its box is not `up`, so no visitor waits. Standing in (44.6 s) is the
  app's capacity coming back, not a visitor's wait.
- *An object whose copies are across a fresh split*: the first visitors wait up to 5 s (the
  site's store exchange; the store answered `503` itself at about 4.9 s), then get `503`; from
  then on 10 ms.

## What this first app showed about the platform

What was awkward for an app author, as concrete items; each is a platform job.

1. **There is no store client to import.** The site speaks S3-shaped HTTP to its store by hand:
   a socket per exchange, a request head, a response reader with its bounds, timeouts, the
   unreachable case. About 150 of its lines are that, and every app will write them again. PLAN
   says apps import standard interfaces (blob store, key-value); a `wasi:blobstore`-shaped
   interface served by the node (or a small crate of ours over HTTP meanwhile) is the job.
2. **Config keys carry wasmnet's prefix into the Deployment.** The owner writes
   `app.bramble-app-pages.bucket`, not `BUCKET`: `env` entries are config keys, and wasmnet's apps read
   only keys under `app.<their name>.` (0017, gap 25). A mapping (`env` names under a prefix the
   host chooses, or real environment variables) would let one Deployment run anywhere.
3. **The image is the embedder's, not the author's.** An author cannot ship a component: every
   box's embedder must declare `site:1` (0017, gap 26). Images from the store are the job.
4. **A conditional `GET` costs the node a whole read.** The store answers `If-None-Match` only
   after reading (or fetching) the object, so the site revalidates with `HEAD` and then `GET`s,
   two round trips on a change. The store interface answering a conditional `GET` from its index
   would make revalidation one round trip in every case.
5. **One connection per store request.** Each page view opens a TCP connection to the store
   (`Connection: close`), as the router does to replicas: about a round trip and a few hundred
   bytes per hop each time (measured above). Keep-alive pools, in the app and in the router, are
   cheap wins once traffic matters.
6. **Ready is not able to serve.** The app host calls a replica ready when it accepts a TCP
   connection; the site accepts before it has reached its store once. A readiness path
   (Kubernetes' `readinessProbe.httpGet`, outside the subset) would let it say "not yet".
7. **A replica cannot say "I am unwell" except per request.** A replica whose store is
   unreachable answers `503` to every request; the router hands each on, at a hop's cost, and
   since the turn moves on with every pick, a request meets that replica first every time. A way
   for a replica to step out (a readiness that can turn false, or an endpoint it can withdraw)
   is missing.
8. **The store interface is on one family.** `http` takes one socket address and a WASI IPv6
   socket is v6-only, so a box serves its store either to its app replicas (IPv6) or to IPv4
   tools on the LAN, not both; the scenarios gave the owner's client an IPv6 address. `http`
   should take a list.
9. **No credential, so every replica can write.** The site only reads, but its store interface
   would take its `PUT`s and `DELETE`s, and any other replica on the box can read and write the
   site's bucket (0017, "Who may reach the store"). Per-app credentials scoped to buckets are
   needed before a second app shares a box with it.
10. **An app's own errors stay in the journal.** A replica whose settings are wrong prints why
    and returns; the owner's `app-status` says only that its program returned. The app host
    could keep the last lines of a failed replica (the fabric already journals its stdio) and
    report them.
11. **No atomic publish.** The files of a site change one key at a time; a visitor can get a new
    page with an old stylesheet between two puts. A manifest object (paths to hashes), swapped in
    one write, would make a publish one step; it needs nothing new from the store.
12. **`x-bramble-replica` says `managed`** for every reconciler endpoint: the router names the
    replica by its endpoint name, which tells a visitor or an operator nothing. The site names
    itself (`x-instance`, from the `{replica}` placeholder); the router could say the box.

## What the next apps need that this one did not

The site reads one bucket and holds nothing. The next cases in PLAN (a drop box with one key per
upload, the store as a backup target, a copy kept by a second home) need:

1. **Writes from an app**, through its box's store interface: a body through the router (it
   takes 1 MiB today), `x-bramble-wait: safe` before telling a user "saved", and the honest `202`
   when safe does not come in time. A write is safe to send again only if it is to its own key
   (PLAN: one key per upload); the router already sends a `PUT` again only before it was sent.
2. **A per-app credential for the store**: issued by the box's app host when it starts a
   replica (one more fact, `app.bramble.credential`, and its secret in the map, readable only by
   members), scoped to bucket prefixes and to read or write, checked by the interface. S3's
   Signature V4 is the shape every client already speaks (0013, "Authentication").
3. **A way to list**: a drop box shows what was uploaded. The interface lists already (0014),
   from the replica's box's index, which lags on the small side of a split; an app must say so,
   or wait for "caught up", which the mesh does not define.
4. **Large files**: objects over 1 MiB need chunked objects or a manifest (0011, "Large
   objects"), multipart uploads, and ranges (`206`) for media; the site's answers and the
   router's bodies are both bounded at 1 MiB now.
5. **At most one**: a scheduler, a single writer of a shared index, anything that reads, changes
   and writes back one object, needs either a conditional write (`If-Match` on `PUT`, which is
   `501` today) or a lease, both of which need agreement (`cas`); on the small side of a split it
   must stop. The site is safe with any number of replicas because it never writes.
6. **Talking to another app**: by name through the layer 7 router works today for HTTP; a
   replica has no name for it to dial except a box's router address, which it is not told. One
   more fact (`app.bramble.router`) would do.

## Gaps and friction in public wasmnet

Numbered after 0017's; the earlier lists still hold. Nothing here was worked around.

32. **Every IPv6 socket is v6-only, and a server listens on one address per socket.** Right as
    WASI defines it; it means a server that should take both families opens two listeners, and a
    config that names one address (the node's `http`) chooses a family. Not wasmnet's to fix;
    noted because it shaped the scenarios.
33. **No device-level fuel or memory for replicas started through `wasmnet:infra`.** A spec has
    `fuel_per_instant`, but no memory limit (0017, gap 30): the site bounds itself (about 13 MiB),
    and nothing stops a replica that does not.
34. **A program's own last words are only in the journal.** When a replica's `run` returns an
    error, `wasmnet:infra`'s `apps` says `bramble-app-pages error`; the line it printed before is in
    the journal (`stdio: journal`) but not reachable from the controller. Ask: `logs` for a
    device the caller owns returning its last lines (the WIT has `logs`; it needs the device's
    stdio kept for the controller as well as journalled).

## Departures from the brief

- **One change to the layer 7 router**: a `503` from a replica is handed on (above). Without it,
  "an answer that lets the router try another replica" had no honest form.
- **One new node config key** (`apps-store`) and the replica facts in the app host: what a
  replica is told had to come from the node, which alone knows where its store is.
- **The client device gained `put … body=`**, so the site's pages are real HTML and the capture
  reads as a page.
- **The store interface is IPv6 only on the site scenarios' boxes** (above); the earlier
  scenarios keep it on IPv4.
- **The upload box is destroyed, not unplugged**, in *pull the plug on the box that took the
  upload*: its disks are wiped too, the stronger claim; and its replicas keep no cache there, so
  that every view after it is read from the store.
- **No change to the protocol crates.** `bramble-store`, `bramble-apps` and `bramble-state` are
  used through their public surfaces; `bramble-sim` is unchanged.

## Open questions

- **How a replica says it is unwell** (awkward item 7): a readiness probe the app host keeps
  asking after ready, or a fact the replica can write (its own endpoint withdrawn). The first is
  Kubernetes' shape and needs `readinessProbe` in the subset.
- **Whether the cache is worth its code** at home scale: it saves the node's reads and the
  bytes on the replica's link, not the round trip (measured above). It matters for larger files
  and busier sites; a store `GET` answered `304` from the index would make most of it unneeded.
- **Where an owner's tools reach the store from.** The scenarios' owner is a device on the LAN
  speaking IPv6 to one node; with `http` taking a list, a box could serve both families.
- **Atomic publishes** (awkward item 11): a manifest object is the cheap answer; whether the
  site should read one by default, or only when the bucket has one.
