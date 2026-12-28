# 0013. The store over HTTP: an S3-shaped interface on the node, and a client device

Status: accepted for the store-and-app ladder, between the store slice and the app host
(`PLAN.md`, "How apps run and communicate"). Builds on 0008 (the node, its consumers), 0011
(the store's machine, its two acknowledgements) and 0012 (the store on the node), and takes
0012's option 3 ("a protocol on the fabric") for how an app reaches the store. The requests and
answers are in `docs/protocol.md` ("Store interface").

## Context

The owner decided (PLAN, 2026-11-22) that an app replica is its own device on the fabric, with
its own address, and that it reaches the store by a protocol on the fabric: a small HTTP
interface in the shape of S3, which tools and browsers can later use too. Until now the store
had one way in, the owner's commands on the node's stdin, which an app cannot reach. This rung
gives the node that interface and adds a device that uses it, standing in for an app. Routing
between apps and services is a later rung: here the client is given the node's address.

```text
 a client device on the fabric                 the node (another device)
 ┌──────────────────────────┐                  ┌───────────────────────────────────────────┐
 │ bramble-client           │ ─ HTTP/1.1 ────▶ │ store interface   clients.rs  http.rs s3.rs│
 │ (wasi:sockets TCP)       │   port 8080      │        │ put / get / stat / delete, token   │
 └──────────────────────────┘                  │        ▼                                   │
                                               │ store consumer (objects.rs) ─ map ─ gossip │
                                               └───────────────────────────────────────────┘
```

## Decisions

### A way in to the store consumer, not a fourth protocol

The interface is a part of the node beside the commands on stdin: a request ends as a put,
get, stat or delete handed to the store consumer (`Objects::client`) under a **token**, and the
consumer's answer comes back to the host as `Request::Answer` with that token, where the
`reply` line of an owner's command would have been printed. Nodes never speak HTTP to each
other; nothing on the links changed. The host gained five inputs (`client_accepted`,
`client_bytes`, `client_written`, `client_eof`, and `client_gone` for a failed write) and four
effects (`ClientRead`, `ClientWrite`, `ClientClose`, `ClientDrop`), all carried out by the glue
over `wasi:sockets` TCP; everything that decides anything is sans-IO and tested natively
(`host/tests.rs`, on the in-memory network, beside the links' tests):

| module | does | no I/O |
|---|---|---|
| `http.rs` | finds the end of a request head, reads it with `httparse` within 8 KiB and 32 fields, writes a response | yes |
| `s3.rs` | what a head asks (method, object key, the wait, checksums, conditions) and the response that tells what the store answered | yes |
| `clients.rs` | each connection's phase, the reads it asks for, the bounds, the timeouts, keep-alive, the node stopping | yes |
| `objects.rs` | the store consumer: client requests by token, the wait for `safe` | yes |
| `component.rs` | the listener, one task per connection, a lingering close | the glue |

The interface is **off unless the config sets `http`** to a socket address. It has no
authentication, so it is not something a box should do by default.

`httparse` 1.10.1 carries the parsing of request lines and fields (and of responses in the
client): the parser wasmnet's HTTP apps use, at the version wasmnet's lockfile has, `no_std`
and without dependencies. Everything else (the end of a head, framing by `Content-Length`,
percent-decoding, base64, the XML of errors) is a few lines each and written here.

### Path-style requests; the bucket is the first segment of the object key

`PUT`, `GET`, `HEAD` and `DELETE` on `/<bucket>/<key>`. The object key in the store is
`<bucket>/<key>`, both percent-decoded. A bucket is named as S3 names them (3 to 63 of
`a-z 0-9 . -`, a letter or digit at each end, no `..`); the whole object key stays within the
store's 250 bytes. So the owner's `object-put photos/a` and a client's `PUT /photos/a` name the
same object, and an object key whose first segment is not a valid bucket name (`_system/…`, an
upper-case or two-letter first segment) cannot be reached over HTTP at all: a reserved space
for objects the node keeps for itself later, at no cost now. Nothing is stored about a bucket;
it exists while some key starts with it. *(Amended by 0014: listing a bucket no key names
answers an empty list.)*

Not chosen: a prefix of our own for HTTP keys (`s3/<bucket>/<key>`): it would hide the owner's
objects from the interface and protect nothing without authentication. Virtual-hosted style
(`<bucket>.<host>`): needs names for the node, which the fabric does not have yet.

S3's answers where S3 has one: `200` for a put, `204` for every delete (S3 answers a delete of
nothing the same way; `x-bramble-existed` tells them apart), `404 NoSuchKey`, `400
EntityTooLarge` for a body over the cap, `411 MissingContentLength`, `400
InvalidBucketName`, `KeyTooLongError`, `RequestHeaderSectionTooLarge`, `RequestTimeout`,
`503 SlowDown`, `501 NotImplemented` for what S3 has and this does not, `405
MethodNotAllowed`; errors with S3's XML body. Bodies are framed by `Content-Length` only:
`Transfer-Encoding` is `501` (S3 does the same without `x-amz-decoded-content-length`), so
`aws-chunked` uploads are out.

### The two acknowledgements, made visible

A `PUT` answers `200` with `x-bramble-ack: stored` once the store's `Stored` comes: the bytes
are durable on this box and the index names them. **Losing this box before `safe` can lose
the object** (0011, "What can lose data"); the answer says `stored`, not more.

A client that cannot afford that window asks `x-bramble-wait: safe` (and may give
`x-bramble-wait-ms`, 1 to 60,000 ms, 10,000 by default). The store consumer then holds the
answer until the machine reports the object's hash `Safe` (`200`, `x-bramble-ack: safe`), or
until the wait is over: `202 Accepted` with `x-bramble-ack: stored`. A `202` is honest about
both halves: the write happened and will not be undone (it stays in the index, and becomes safe
when a holder is reachable), and it is not yet safe. Where too few boxes could hold a copy the `202` comes at once (0072,
section 11, and its addendum of 2026-12-26). Not chosen: a `503` or `504` when the wait
runs out, which tells an S3 client to retry a write that succeeded; holding the index write
until `safe` (0011, "What stronger guarantees would need"), which needs the machine to change.
The waits are the consumer's own deadlines, bounded by the connections that can ask (one
request per connection).

A `GET` whose object the index names but no reachable box can give is `503 ObjectUnavailable`
with `x-bramble-unavailable: <hash>`; one the index does not name is `404 NoSuchKey`. `503`
tells an S3 client to retry, which is what it should do: a holder may come back. A `HEAD` is
answered from the index alone, with the new `Input::Stat` (below), so it says what is named,
not whether the bytes can be had now.

### The hash: `ETag` holds the SHA-256, and so does `x-amz-checksum-sha256`

Every answer that names an object carries its SHA-256 as the `ETag` (64 hex digits, in quotes)
and as `x-amz-checksum-sha256` (base64), which S3 clients know as the full-object checksum. S3
gives a simple upload an MD5 `ETag`, and some tools compare it with an MD5 they compute
(`s3cmd` warns, `rclone` takes a 32-digit `ETag` as an MD5): a 64-digit `ETag` is never
mistaken for one, and S3's own multipart `ETag`s are not MD5s either, so clients must already
live with `ETag`s they cannot check. An MD5 would need a second hash of every object, computed
at the put and kept in the index (a change to its encoding) or computed again on every `HEAD`
(reading the whole object): not worth it before an S3 tool needs it.

A `PUT` may send `x-amz-checksum-sha256` or a hex `x-amz-content-sha256`; the body is checked
against it (`400 BadDigest`, `400 XAmzContentSHA256Mismatch`). Integrity fields this interface
cannot check (`Content-MD5`, the CRC and SHA-1 checksums, trailers) are refused with `501`
rather than ignored: a client that sends one believes it is checked. `If-Match` and
`If-None-Match` on `GET` and `HEAD` compare the `ETag` (`412`, `304`); on `PUT` and `DELETE`
they are `501`: "only if nobody changed it" needs agreement, which this store does not have
(the `cas` of PLAN).

### Limits and behaviour under load

Every allocation a client drives is bounded, and every bound is stated in `clients.rs`:

| what | bound | past it |
|---|---|---|
| connections | 32 (and a listen backlog of 32) | `503 SlowDown`, closed |
| a request head | 8 KiB, 32 fields | `400 RequestHeaderSectionTooLarge`, closed |
| a body | the store's cap, 1 MiB | `400 EntityTooLarge` before the body is read (no `100 Continue`); closed |
| requests holding object bytes (**rooms**) | 4: a `PUT` from its head until its body is handed to the store, a `GET` from its ask until its answer is written | the request waits, its connection unread; after 10 s `503 SlowDown`, closed |
| an idle connection | 15 s | closed |
| a head, from its first byte | 10 s | `400 RequestTimeout`, closed |
| a body, from the end of its head | 30 s | `400 RequestTimeout`, closed |
| an answer being written | 30 s | dropped |

So the interface holds at most 4 MiB of object bytes, plus 32 heads of 8 KiB. A connection is
read only when the interface asks for bytes, never while its request is with the store or its
answer is being written: a client that sends faster than it is served fills TCP's window, not
the node's memory. `HEAD` and `DELETE` need no room and are served while slow clients hold all
four. The store's own bounds stay (64 gets waiting, 1,024 requests).

**Slow clients cannot stop the links.** The host loop is one task; a client's bytes are handled
in chunks of at most 64 KiB, like a link's frames, and heartbeats go out between them. In *limits*
(below) four clients dribble bodies at 1 KB/s and one trickles a head a byte every 2 s while
another client puts through the same box: every box stays `up` on every other throughout.

**Keep-alive** is HTTP/1.1's default, and cheap here: after an answer is written the connection
goes back to reading a head; pipelined requests wait in its buffer. `Connection: close`,
HTTP/1.0, and any answer given before a body was read end it. The client device itself closes
after each request; the native tests show several requests and pipelining on one connection.

**A close lingers.** The node sends its FIN once everything is written, then reads and drops
what still comes for up to 2 s: a client still sending a body we refused would otherwise meet
a reset before it read the answer.

**Requests open when the node stops.** When the node stops itself (a disk failed), every
request not yet answered is answered `503 ServiceUnavailable` and every connection closed; the
glue waits up to 1 s for those answers to be written before it returns
(`a_stopping_node_answers_open_requests`). A box that is switched off or destroyed says
nothing: its clients see their requests time out (*lost before safe*: the client's own 8 s
timeout fires on a put that was waiting for `safe` when its box was destroyed). A client cannot
tell that from a slow node, and must not take it for a refusal: the put may or may not have
been stored.

### `Input::Stat`: the one change to the protocol crates

`bramble-store` gains `Input::Stat { request, key }`, answered at once with `Reply::Named { hash,
size }` or `NotFound` from the node's index, reading and fetching nothing. Without it a `HEAD`
would fetch a whole object from another box to report its size. Additive (both enums were
`#[non_exhaustive]`), its own commit, with an example test; `bramble-sim` never asks it, so its
traces and the pinned run are unchanged.

### The client device

`components/bramble-client`: a component composed with wasmnet's netstack as its own device
(`compositions/bramble-client.wac`), with its own MAC and address beside the nodes on the
switch. It reads commands on stdin (`put`, `get`, `head`, `delete`, `raw`; `wait=safe`,
`wait-ms=`, `timeout=`, pacing with `chunk=` and `every=` for slow clients, `pad=` for raw
bodies) and prints one `response` line per answer: the status, the `ack`, the `ETag`, the S3
error code, the SHA-256 of what it sent or read and whether it equals the `ETag`, the bytes each
way, and the time from request to answer on its own clock. Every command runs at once, on a
connection of its own, so one device can be many clients. A put sends the bytes `object-make`
makes for the object key, so hashes compare across the client, the node and `bramble-sim`.

The scenario driver gained `Extras` (`script::run_with`, `replay_with`): the store interface on
every box, and client devices with their stdin lines; cuts and partitions never touch a client.

### Scenarios on wasmnet

`scenarios/tests/http.rs`: boxes on one switch as in 0012, each serving its interface at port
8080, and client devices (`c0`, `c1`) on the same switch. Each runs at RNG seeds 1 and 2, twice
per seed, with identical journals, captures, keyed stores and object disks (`replay_with`). The
whole file (five tests, twenty-two runs) takes about 15 s of wall time with the harness built
for debugging. The earlier files (`node`, `state`, `objects`) are unchanged and green.

| Scenario | What it shows (seeds 1 and 2 alike) |
|---|---|
| `http-put-and-read-everywhere` (5 boxes) | `c0` puts eleven objects (ten of 2,000 bytes, one of 64 KiB) through n0 at once at 3 s: all `200 stored`, 18 to 20 ms each, `ETag` equal to the SHA-256 the client sent; n0 reports all eleven `safe`. At 6 s it reads each through n1, n2, n3 and n4: 44 `200`s, every body hashing to its `ETag`. `HEAD` on n2: `200`, size 65,536. `DELETE` on n3: `204`; a `GET` on n4 after it: `404 NoSuchKey`; the delete again: `204`, `x-bramble-existed: no`. The client's capture (`c0.0-sw.5.pcapng`) holds the request lines (`PUT /photos/00 HTTP/1.1`) and status lines (`HTTP/1.1 200 OK`, `x-bramble-ack: stored`) as plain text on TCP port 8080. No box leaves `up`. |
| `http-pull-the-plug` (5) | `c0` puts twenty objects of 3,000 bytes and one of 1 MiB through n0, all at once, each waiting for `safe`: 21 `200 safe`, the last at 3.124 s. n0 is destroyed with its disks at 15 s. At 20 s (before any copy is remade) and at 70 s (after the stand-ins) `c0` reads every object through n1 to n4: 168 `200`s, every one verified against its hash. |
| `http-lost-before-safe` (5) | n0 is cut off from the others at 2.5 s. At 3 s a put waiting 2 s is answered `202`, `x-bramble-ack: stored` at 5.008 s; a put without the wait `200 stored`; a third, waiting 20 s, is still open when n0 is destroyed at 6 s, and ends in the client's own 8 s timeout (`failed=timeout` at 11 s). After the heal, n1 to n4 answer `404` for both keys: the index never left n0. |
| `http-lost-just-after-stored` (5) | `c0` puts 1 MiB through n0 without waiting, told `200 stored` at 3.062 s; n0 is destroyed one millisecond later (the moment taken from a first run, which the replays repeat exactly up to it). At 10 s all four other boxes answer `503 ObjectUnavailable`, naming the object's hash: the index reached them, the bytes did not. `HEAD` answers `200` from the index. No answer carries other bytes. |
| `http-limits` (3 boxes, 2 clients) | A put of 1,048,577 bytes: `400 EntityTooLarge`, answered while the body was still being sent. `HELLO` as a request: `400 InvalidRequest`. `GET /photos` and `POST /a/b?uploads`: `501 NotImplemented`. At 4 s `c1` starts four `PUT`s whose bodies arrive at 1 KB/s and a head that arrives a byte every 2 s: the four hold all of n0's rooms and are answered `400 RequestTimeout` at 34.006 s (30 s after their heads), the head at 14.006 s. Meanwhile a `GET` through n0 at 5 s waits for room and is told `503 SlowDown` at 15.004 s; a `HEAD` through n0 is served at once; a put through n1 is `safe`. At 40 s the `GET` through n0 is served. No box sees another other than `up`, no link goes down; n0's memory at the end is 2.1 MB. |

Natively (`host/tests.rs`, on the in-memory network, with the test acting as client): a put
through one box read through four, `HEAD`, `DELETE` and `404`; the two acknowledgements (`200
stored`, `202` after exactly the wait on a box alone, `200 safe` with a second box);
`ObjectUnavailable` from a box cut off from both copies while `HEAD` still answers; a body over
the cap refused without `100 Continue`, a head over 8 KiB, a malformed head, a head that
trickles (answered at 10 s), an idle connection (closed at 15 s), the 33rd connection; four
rooms, the fifth `PUT` unread until one frees, a request refused after waiting 10 s, bodies cut
off at 30 s, a reader that reads nothing dropped at 30 s, and no health change throughout;
keep-alive with a pipelined pair, `Expect: 100-continue`, a wrong checksum refused with the
connection kept; and a node that stops answering its open requests `503`. `s3.rs` has the
request and answer tables, and `http.rs` and `s3.rs` property tests that no bytes make them
panic.

## Authentication: there is none

**Any device that can reach a node's store interface can read, overwrite and delete every
object whose key starts with a valid bucket name, on every box of the mesh**: the interface
writes to the shared index, so a delete through one box deletes everywhere. On the simulator's
fabric every device on the switch reaches every node. `Authorization` headers are ignored:
signed and unsigned requests are served alike. Nothing in this rung should be exposed beyond a
fabric where every device is trusted, and that is why the interface is off by default.

What would add it, roughly in the order the app rungs will want it:

1. **Who may reach the port** (no change to HTTP): the app network of PLAN, on which only the
   box's own app devices can reach its interface, with the node's links on another network.
   This bounds the damage to the apps of one mesh, not to one app.
2. **Per-app credentials**, issued by the reconciler when it starts a replica, scoped to bucket
   prefixes, checked by the interface: S3's own Signature V4 (HMAC-SHA256 over the request,
   with a key id and a secret) is what every S3 client and browser SDK already speaks, so tools
   would work unchanged. The secrets would live in the shared map, readable only by members.
3. **Read-only public buckets** for things like a static site's files, served to anyone,
   alongside authenticated writes.
4. **TLS** on the interface when it is reachable from beyond the fabric (a browser, another
   home); until then the fabric is the only path.

## Measurements: one object through the interface

`scenarios/tests/fabric.rs`, `objects_over_http` (`cargo test -p bramble-scenarios --test
fabric -- --ignored --nocapture`). A fresh mesh of five boxes formed as in 0012 (links of 500 µs
each way, so 1 ms between two devices), and one client device on the same switch. At 3 s the
client puts one object of 64 KiB or 1 MiB through n0's interface, once without waiting and once
waiting for `safe`, at RNG seeds 1 and 2. Measured: the client's time from its request to the
answer (its own clock); n0's `stored` and `safe` lines; frames and bytes on every link in the
window (from the request to the last store event or the answer, whichever is later), each
counted once where it was sent, and on the client's own link both ways; fuel per box in the
window (`script::Watched`, the same method as 0012, the journal checked equal to a plain run);
each box's linear memory at the end. Components built for release, the harness for debugging.

| | 64 KiB, seed 1 / 2 | 1 MiB, seed 1 / 2 | 0012, without HTTP: 64 KiB; 1 MiB |
|---|---|---|---|
| client: request to `200 stored` | 20 / 20 ms | 62 / 62 ms | |
| client: request to `200 safe` (waiting) | 38 / 38 ms | 124 / 122 ms | |
| node: `stored` to `safe` | 18 / 18 ms | 62 / 60 ms | 32 / 18 ms; 62 / 48 ms |
| wire per byte stored, every link | 2.19 / 2.19 | 3.19 / 3.19 | 2.20 / 1.12; 2.13 / 1.06 |
| of it, the client's link, both ways | 1.07 / 1.07 | 1.06 / 1.06 | |
| HTTP request; answer | 65,624 B (65,646 waiting); 223 B | 1,048,666 B (1,048,688); 223 B | |
| fuel in the window: n0 | 19.4 / 18.9 M | 345 / 343 M (349 / 347 waiting) | 7.1 / 3.5 M; 104 / 52 M |
| fuel: a holder that fetched; the others | 17.0 / 16.7 M; 1.8 M | 232 / 233 M; 2.2 M | 15.3 M, 1.4 M; 206 M, 1.4 M |
| fuel: the client device | 1.2 M | 20.0 M | |
| one box in one instant (bounds) | 4.3 to 9.0 M | 41 to 82 M | 3.5 to 7.1 M; 40.7 to 81.4 M |
| linear memory at the end: n0; a holder that fetched; the others | 1.8 to 1.9 MB; 1.9 to 2.0 MB; 1.7 to 1.9 MB | 2.8 MB; 3.9 MB; 1.8 to 1.9 MB | 1.7 to 2.0 MB; 1.8 MB, 3.9 MB |
| wall time of the 20 s run | 0.1 to 0.7 s | 0.3 s | 0.1 to 0.5 s |

The runs with and without the wait are the same up to the answer: waiting changes when the
client hears, not what the store does.

**What was measured and what is inferred.**

- *The HTTP hop costs about what a copy costs.* 1 MiB reached n0 over the client's TCP
  connection in 61 ms, the time a holder takes to fetch it over a link (62 ms in 0012): both
  are round trips over the netstack's TCP window on 1 ms links, not bandwidth (0010 gap 8).
  Receiving it cost n0 about 240 million units more than 0012's put (345 against 104 M at seed
  1, where the same two other boxes fetched), about 230 per byte, close to the 196 per byte of a
  holder fetching a copy. Inferred from the totals: the netstack's TCP receive and the copies
  into the interface's buffer dominate; parsing a head is a few thousand units. Measured.
- *Bytes: the object once more, plus 6 to 7%.* The client's link carries the body and the
  answer, both ways, at 1.06 to 1.07 per byte stored: the request head is about 90 bytes and
  the answer 223, and the rest is Ethernet, IP and TCP headers and acks. The store's own traffic
  is placement, as in 0012: at these seeds the 1 MiB object's two holders were both other boxes
  (2.0, so 3.19 in all), the 64 KiB object's included n0 (1.0, so 2.19). Node ids come from the
  run's random draws, so a seed does not give 0012's placements.
- *`safe` comes as soon over HTTP as without it.* Stored to safe is 18 ms and 60 to 62 ms, as in
  0012; a client that waits hears 1 ms after the node's `safe` (one hop back). The price of the
  wait is the copy's round trips: 18 ms for 64 KiB, about 60 ms for 1 MiB, on this fabric.
- *Memory.* n0 ends at 2.8 MB after a 1 MiB put against 1.8 MB without HTTP: the body held by
  the interface until it is whole, and the copy handed to the disk, at their peak (wasm memory
  does not shrink). Four rooms bound that at about 4 MiB more for the interface (above).
- *The client device* spends 1.2 and 20 million units for the two sizes: making the bytes and
  sending them through its own netstack.

## What real S3 tools would need beyond this

For later; none is designed here.

1. **Request signing** (Signature V4), and with it per-app credentials (above).
2. **Listing**: `ListObjectsV2` (`GET /<bucket>?list-type=2&prefix=…`). The index is in the
   shared map; listing is a scan of the map under `store/<bucket>/`, which the map does not
   expose to the store consumer yet, and paging with continuation tokens. *(Done by 0014, from
   the store consumer's own index, which it already held.)*
3. **Multipart upload** (`POST ?uploads`, `PUT ?partNumber&uploadId`, `POST ?uploadId`), which
   every tool uses above a few MiB: needs the chunked objects of 0011 ("Large objects") first.
4. **MD5 `ETag`s** for simple uploads, and `Content-MD5` checks: a second hash per object.
5. **The CRC32 and CRC32C checksums** and `aws-chunked` bodies with trailers, which current SDKs
   send by default on every upload.
6. **Bucket operations**: `CreateBucket`, `HeadBucket`, `DeleteBucket`, `ListBuckets`
   (`GET /`). Tools call `HeadBucket` before anything else.
7. **Metadata**: `Content-Type` and `x-amz-meta-*` stored with the object and returned (a static
   site served from the store needs `Content-Type`). Today they are dropped, and every `GET`
   says `application/octet-stream`. *(Amended by 0014: `Content-Type` is stored and returned;
   `x-amz-meta-*` is still dropped.)*
8. **Ranges** (`Range: bytes=…`, `206`), which media players and resumable downloads use: the
   store's reads already take an offset and a length.
9. **Virtual-hosted-style** addresses, `Date`, request ids, and S3's other response fields.
10. **Objects over 1 MiB**: the store's cap, which no tool expects.

## Gaps and friction in public wasmnet

Numbered after 0012's; the earlier lists still hold.

16. **A listen backlog of 8, and a reset past it.** The netstack's default backlog is 8 (as
    WASI's hint), and a SYN that finds every LISTEN socket taken is answered with a reset, so
    the ninth of a burst of connections fails at once with `connection-refused`. Linux drops
    such a SYN and the client's retransmission gets in a moment later. Found when one client
    device opened eleven connections in one instant. The interface now asks for a backlog of 32
    (`set-listen-backlog-size`, which the netstack honours up to 64); the node's link listener
    (karyon-wasi) keeps the default, enough for its peers so far. Ask: say so in the netstack's
    docs, or drop the SYN as Linux does.
17. **No dissector hint in captures.** The interface listens on 8080 so that Wireshark decodes
    it as HTTP by default; on another port the capture must be told (`Decode As`). Not wasmnet's
    to fix, but a capture could carry a comment per link naming what its ports are.

## Departures from the brief

- **`HEAD` from the index**, by a small addition to `bramble-store` (above), rather than a get
  whose bytes are thrown away.
- **`DELETE` answers `204` whether or not the key named anything**, as S3 does; a header says
  which.
- **A wait that runs out is `202`, not an error** (above).
- **The interface is off by default** (config `http`), since it has no authentication.
- **The client device opens a connection per request** (`Connection: close`); keep-alive and
  pipelining are shown by the native tests, not on the fabric.
- **Not opened in Wireshark here**: no Wireshark on the machine this was built on. *Put and
  read everywhere* checks that the client's capture holds the request lines and status lines
  as plain text on TCP port 8080, which Wireshark decodes as HTTP without being told.

## Open questions

- **What an app will want from the interface**: listing (a drop box shows its files), metadata
  (a static site needs `Content-Type`), ranges (media), and credentials scoped to its buckets;
  and which box it talks to: its own box's node, or any, through the routing rung. *(Listing
  and `Content-Type`: 0014.)*
- **Whether a replica should wait for `safe` by default.** An app that tells its user "saved"
  should; the interface leaves it to the request, since `stored` is about 20 to 60 ms sooner
  on the fabric.
- **What the client device becomes**: a test device for the app rungs (load, slow clients,
  checks of a static site's answers) and perhaps the CLI's way in (`brambled ctl s3 …`); it may
  want keep-alive and a request file instead of stdin lines.
