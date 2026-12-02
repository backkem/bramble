# 0021. Links on karyon_p2p: sessions, a transport that proves node ids, admission in the host

Status: accepted for the "links on karyon_p2p" rung, before "Direct or relayed" in `PLAN.md`'s
between-sites ladder. Replaces the stand-in link of 0008. Builds on 0004 and 0005 (karyon in a
component). The wire is in `docs/protocol.md` ("Links").

## Context

The node's links were a stand-in (0008): karyon's network layer (`karyon_net` framing and
`Transport`) over the fabric's sockets, with a challenge of our own by which a peer proved its
node id, and our own peer bookkeeping (connections, duplicate settlement, keepalive and
silence, accept limits). `PLAN.md` meant `karyon_p2p` (constraint 2, D7, D8, D11); it was blocked
because `karyon_p2p` fixed a C crypto provider (0004, 0005).

`karyon_p2p` 2.1.1 (with `karyon_core` 2.0.1 and `karyon_net` 2.5.1) builds for `wasm32-wasip2`
with `default-features = false, features = ["tokio"]`: no `ring`, no `aws-lc-rs`, no C. On wasm it
has no transports of its own; it dials and listens only through `Config::transport`, on a
`Runtime` the embedder supplies, uses the streams as given (no TLS), and checks a peer's claimed
`PeerID` against the certificate a stream returns (`ByteStream::peer_certificates`), if any. It
brings the handshake with protocol negotiation, one session per peer, `AccessControl`, a
`Discovery` trait, a `PING` keep-alive and peer events. The next rung ("Direct or relayed") leans
on exactly these, so the links move first.

## Decisions

### The node runs a karyon node under its own key

`components/bramble-node` runs a `karyon_p2p::Node` on `karyon-wasi`'s `LocalRuntime` and its
`WasiTcp`, wrapped in a new `karyon_wasi::auth::Authenticated`. Its `KeyPair` is made from the
node's secret key, so node id and `PeerID` are one (D3). It listens where the stand-in did (the
LAN address and, if the host gave one, the system address).

What karyon now does that the node did itself, and is gone from `bramble-node`: connections and
their states, the hello and proof exchange in the host, duplicate settlement (karyon keeps, at
both ends, the session dialed by the lower id, or of two dialed by one end the one with the lower
handshake key), keepalive and silence timers (karyon's `PING`), the accept limit (karyon's
slots, 64 each way), the boot id.

What stays in the host, because karyon has no equivalent: the **per-channel queues** with their
resets (karyon has one queue per session, 128 messages, first in first out), the **dialing
policy** (karyon dials `dial_peers` once and a discovered peer up to `max_connect_retries` times,
then never again), and the **admission rule** below.

### The link seam is unchanged; every consumer rides one karyon protocol

The protocol crates see what they saw (D7): link up, link down, a message from a peer, a send to
a peer. No protocol crate changed. The host's API is per peer now (`Host::link_up`,
`link_down`, `frame`, `sent`, `dialed`) instead of per connection.

All consumers' frames (channel byte and payload, as before) travel in **one** karyon protocol,
`bramble` 1.0.0, `REQUIRED`. Not one protocol per consumer: karyon hands each protocol's messages
to a task of its own, so frames of two protocols reach the host in an order the wire did not
give; the stand-in gave one order per link, and the consumers were built on it (a grant arrives
before the map entries of the member it admits; out of order, the map would drop them and wait
for repair). The control channel keeps only `reset`; the hello, proof and ping moved to the
transport and to karyon.

**Sessions and link-up.** Each karyon session runs one instance of the protocol, which tells the
glue when it starts and ends (`links.rs`). A session that starts while the peer has one is a
replacement: the host hears link-up again, never down. The link goes down when karyon removes the
peer from its pool (`PeerEvent::Removed`), which it does for a session that ended and not for one
that was replaced.

**Flow.** The host still hands the glue at most two frames per link. karyon's queue says nothing
of when a message is written, so the transport counts the bytes each connection's stream takes
(`auth::Written`), and a session reports a frame taken only once karyon's writer has passed it.
So karyon's queue holds about one frame of ours, and a frame of one channel never waits behind
many of another's.

### Admission (D8): karyon cannot say "this peer may only speak join"; the host does

karyon negotiates one set of protocols per connection, from one registry, before it knows who
the peer is; `AccessControl` answers yes or no for the whole session; and a peer's membership
changes in the middle of a session: a newcomer becomes a member over the very link it joined on,
and a member that joined during a partition is a non-member to the other side until its grant
arrives, over that link. A rule that refused a non-member offering more than join would refuse
the second case and never let the grant through. So:

- **`AccessControl`** (`links::Admission`) holds a peer's claimed id to the id the transport
  proved on the same connection (below). It allows every proven peer.
- **The host** keeps the members as gossip last told them and lets a peer that is not a member
  speak only gossip's channel, which for a non-member carries the join exchange and the mesh's
  grants and nothing else (`bramble-gossip`, "Peers that are not members"). Its frames on every
  other channel, resets included, are dropped before any consumer sees them and counted
  (`refused` in `stats`). The map's and the store's machines already dropped them; now nothing
  past the host sees them.

Not built, and still D8's: a removed node refused at its next connection (removal is parked).
`AccessControl` is where it goes.

### Peer identity: the transport proves the key, and hands karyon a certificate

On wasm `karyon_p2p` compiles out `tls_config.rs`: its certificate format and its rustls configs
are not there, and `Config::crypto_provider` feeds only the built-in TLS and QUIC. So the
transport rebuilds karyon's certificate format itself (`auth::certificate`, 329 bytes, by hand):

- Each end sends a **hello** (node id, a fresh nonce, two signatures) and answers the other's
  with a **link proof** over both ids and both nonces (`SecretKey::sign_link_proof`, as the
  stand-in's): an end that holds no key for the id it claims cannot answer.
- The two signatures are the end's **certificate** in karyon's shape: the certificate's key is
  the node key, karyon's extension holds the node id and the node's signature over the key info,
  and the node signs the certificate. The receiver rebuilds it from the id and the signatures
  (one encoding; nothing parsed), **checks both signatures**, and returns it from
  `peer_certificates`. karyon then refuses a version message that claims another id.
- karyon reads a stream whose certificate does not verify as one without a certificate, and then
  checks nothing. Hence the check of both signatures in the transport, and **`AccessControl`**
  holding the claim to the id proven on that connection (by remote endpoint), so the guarantee
  does not rest on karyon's certificate path alone (karyon also checks the certificate's
  validity against the wall clock, which a node does not trust: the certificate is valid from
  1970 to 9999).
- Accepted connections run the exchange in tasks of their own (3 s each, at most 64 at once), so a
  silent peer never holds back karyon's accept loop, which waits on `accept`.

The guarantee is the stand-in's, and no more: links are **not encrypted**, and nothing after the
exchange has integrity. Anyone on the path reads everything, can change or inject bytes after
the exchange, or can relay a whole exchange between two honest nodes and then speak on the link.
What it stops: a node that holds no key for a node id, and is not relaying the real holder,
cannot open a link as that id. Grants and invites stay signed themselves.

### Dialing (D11's shape)

The configured peers and the contact go to karyon's `dial_peers`, dialed once at its start. Every
later dial goes through the node's `Discovery` (`links::Dials`), which the host feeds: a member's
system address from the shared map (`Request::Reach`), and every address again after a failed
dial (200 ms doubling to 5 s, halved and jittered) or after its peer's link went down. karyon
retries nothing itself (`max_connect_retries = 1`). The transport reports how each dial ended
(the node proven there, this node itself, or a failure), which is what the host's policy needs.
Kademlia stays off.

### Timers

| What | Chosen | Why |
|---|---|---|
| `ping_interval` | 1 s | the shortest karyon takes (whole seconds) |
| `ping_timeout` | 1 s | likewise; three misses in a row (karyon's fixed `MAX_FAILURES`) end a session |
| a dead path noticed | 4 to 6 s after the last answer | `PLAN.md`'s next rung wants "well under 10 s"; the stand-in closed a silent link after 6 s |
| `handshake_timeout` | 3 s | the stand-in's dial timeout; a dial (connect and the exchange) and each step of karyon's handshake get it; a SYN into a tunnel that is not up yet waits it out |
| the exchange of an accepted connection | 3 s | the same |

### TCP_NODELAY: the node's one wasmnet-specific import

With karyon's ping on both ends every second, each side's pong sits unacknowledged for up to the
netstack's delayed ACK (10 ms, wasmnet's `docs/design/netstack.md`), and with Nagle's algorithm
on (the netstack's default, as POSIX's) the next small segment waits for that ACK: about 1% of
the time per link. *A megabyte lost just after stored* caught it: n0's capture shows its last
segment to every peer at 3,073.5 ms (a pong) unacknowledged at 3,075 ms, when the map's index
push for the new object was queued; the push waited past n0's loss at 3,077 ms, and every other
box answered 404 where the stand-in had at least one answer 503 (the outcome changed). The
stand-in pinged only idle links, one way, so the window was rarer, not absent.

WASI 0.3 sockets have no `TCP_NODELAY`; wasmnet's netstack serves it as
`wasmnet:sockets-ext/tcp.set-no-delay`. `karyon-wasi`'s `WasiTcp` sets it on every socket it
dials and on its listening sockets (inherited by what they accept); a failure is reported once on
stderr and the link works without it. The node's world (`wit/node.wit`) and the probe's import
`wasmnet:sockets-ext/tcp@0.1.0`, composed from the same netstack that serves their sockets. The
fabric is wasmnet on every host, so the node's sockets always come from its netstack; and a link
that carries small frames wants no delay on any host. Not chosen: passing the call through
`bramble:node/fabric` (a socket resource routed through another component for nothing gained);
leaving Nagle on (an outcome changed).

### karyon-probe moves with it

`components/karyon-probe` stays, on the new karyon versions: its scenario is the smallest check
of `karyon-wasi`'s runtime and transport on wasmnet, without the node. It does not use
`karyon_p2p`. A clean close now reads as `Error::ConnectionClosed` (`karyon_net` 2.5.1, our item 5
of 0005).

## Consequences

- `karyon_core` 2.0.1, `karyon_net` 2.5.1 (with `tls`, only for `peer_certificates`),
  `karyon_p2p` 2.1.1 from crates.io at exact versions. `rustls`, `rustls-webpki`, `x509-parser`,
  `rcgen`, `chrono` and `time` come into the wasm tree with `karyon_p2p`, all pure Rust; nothing
  with a C build step. `async-trait` is a direct dependency of the node now.
- **Determinism.** karyon draws its handshake and ping nonces from `wasi:random` (`getrandom`),
  its hash maps' seeds from the host's `wasi:random` interfaces, and reads the wall clock (certificate validity,
  its monitor's timestamps) from `wasi:clocks`: all the fabric's, seeded and virtual. Every
  scenario replays byte for byte at both seeds, and the cross-level checks agree.
- **The receive bound is karyon's now.** The host still takes at most four frames of a session at
  a time, but karyon's queue before it holds up to 128 messages of up to 4 MiB (karyon's frame
  limit; ours, 65,537 bytes, ends the session only once such a frame is taken): a peer can make a
  box hold far more than the stand-in's 256 KiB per connection. Listed for karyon's maintainer.
- **A peer that restarts** reconnects when its stale session at the other end is gone: karyon
  keeps the old session over a new one by direction or key, not by the peer's boot; the old one
  ends when the restarted box's netstack resets it (8 ms in *unplugged box*), or, for a box
  that stays off, by the keep-alive.
- **The component is larger**: see Measures.
- New tests: two karyon nodes link natively and a third that proves one key and claims another id
  in karyon's handshake is refused (`links/tests.rs`); the access control refuses an unproven
  claim; a non-member's frames reach no consumer (`host/tests.rs`); the transport refuses a copied
  hello, forged certificate signatures, itself and garbage (`karyon-wasi`, `auth/tests.rs`); the
  certificate parses as karyon parses it. New scenario on wasmnet: *dead link*
  (`scenarios/tests/node.rs`).

## Measures

Before: `bc259fa` (the stand-in); after: this rung. Virtual time, RNG seeds 1 and 2.

| What | Before | After |
|---|---|---|
| *a newcomer joins across the tunnel*: joined | 2,484 ms, 2,463 ms | 2,529 ms, 2,468 ms |
| the same: the newcomer's boot to a converged map | 746 ms, 725 ms | 1,673 ms, 614 ms |
| *a contact that answers no one yet*: joined; map converged | 8,829 / 9,127 ms; 9,983 / 10,281 ms | 9,186 / 9,560 ms; 10,330 / 10,704 ms |
| *second box*, 3 and 5 boxes: first link up (boot at 0, dial at 1 ms) | 18 to 40 ms | 7 ms on every box |
| the same: joins given at 300 ms end in `joined` | 310, 320 ms | 308 ms |
| *unplugged box*: the others see n2 `suspect`, `down` (its last beat rose at 4.31 s) | 9,311 ms, 19,311 ms | 9,309 ms, 19,309 ms |
| the same: n2 restarted at 30 s links again; every box sees it `up` by | 30,024 / 30,035 ms; 30,135 / 30,096 ms | 30,008 / 30,008 ms; 30,011 / 30,309 ms |
| *dead link* (new): the cut noticed (`link-down`) after | (the stand-in closed a silent link after 6 s) | 5,015 and 5,016 ms at each end, both seeds |
| *objects in bulk*: all safe by | 3,142 ms, 3,132 ms | 3,126 ms, 3,120 ms |
| fuel per box over *second box 3* (n0, n1, n2; seed 1) | 78.3 M, 76.1 M, 65.6 M | 125.3 M, 123.2 M, 122.1 M |
| fuel per box over *second box 5* (n0 to n4; seed 1) | 158.5 M, 193.0 M, 131.3 M, 132.1 M, 131.1 M | 262.9 M, 250.2 M, 249.8 M, 251.3 M, 251.1 M |
| fuel per box in the first 20 ms of *second box 3* (boot, four link handshakes per box) | not measured | 59.1 to 59.8 M |
| the composed box, `node-bramble-node.wasm` | 4,935,736 bytes | 6,840,648 bytes (+1,904,912: `karyon_p2p` and its tree: rustls without a provider, x509-parser, rcgen, chrono, time, bincode) |
| `cargo test --workspace` | 352 passed, 7 ignored | 359 passed, 7 ignored |

Notes on what moved:

- **First link**: the stand-in jittered its first dials over 100 ms; karyon dials `dial_peers` at
  once, and the exchange and karyon's handshake take three round trips on 1 ms links.
- **The converged map at seed 1 (1,673 ms)**: the newcomer's router is recreated when it becomes
  a member (0019), and its contact tunnel is down for 46 ms. A frame of the shared map sent in
  that gap is answered by an ICMP net-unreachable and retransmitted by TCP about a second later;
  at seed 2 nothing was in flight then (614 ms, faster than before). With karyon's pings
  something in flight is likelier than before. Left as found; the gap is the router's recreation
  (0019), not the links'.
- **Fuel** rose by about 60% over these idle runs: karyon's ping every second on every session,
  both ways, and its encoding (bincode, an envelope per message) on every frame. Peak fuel in one
  instant stayed under 50 M per box, far inside the 4 G budget.
- **Health** is gossip's; its times moved by 2 ms with the earlier links. A restarted box links
  again within 8 ms (inferred: the others' stale sessions end on the resets its new netstack sends).

## The spike: TLS 1.3 with a pure-Rust provider, inside the component

Question: can the transport wrap its streams in TLS 1.3 with rustls and a pure-Rust provider,
inside the component, under wasmnet, with no `ring`, no `aws-lc-rs`, no C toolchain and no WASI
sysroot? Time-boxed; the code is on the branch `karyon-p2p-tls-spike`, not in this rung.

What was built: `rustls-rustcrypto` `=0.0.2-alpha` (RustCrypto's provider for rustls 0.23) beside
the rustls that `karyon_net` brings; the transport wraps each new connection in TLS 1.3 before the
exchange (the dialer is the client, the acceptor the server with the node's certificate above and
its Ed25519 key as PKCS#8; the client accepts any certificate, since the exchange inside proves
the id; no channel binding), using `karyon_net`'s `TlsLayer`.

| | Answer |
|---|---|
| builds for `wasm32-wasip2` | **yes**, with no C: no `ring`, `aws-lc-rs` or `cc` in the tree; it adds an import of `wasi:random/random@0.2.9` (its `getrandom` 0.2), which wasmnet serves |
| a handshake between two boxes on wasmnet | **yes**: *second box* 2, 3 and 5 pass with TLS under every link, replays byte-identical at both seeds, the cross-level check holds |
| size | the composed box grows from 6,840,648 to 8,190,930 bytes (**+1,350,282**) |
| virtual time | the first link up at 9 ms instead of 7 ms: **one round trip more** (TLS 1.3's 1-RTT handshake, 1 ms links) |
| fuel | the first 20 ms of *second box 3* (boot and four link handshakes per box, two as client and two as server): 96.0 to 96.8 M per box against 59.1 to 59.8 M without TLS: **about 9 M fuel per handshake end** (X25519, Ed25519, ChaCha20-Poly1305 in wasm); over the whole run 189.3 M against 125.3 M for n0 (every frame encrypted besides) |
| maturity | its README: "USE THIS AT YOUR OWN RISK! DO NOT USE THIS IN PRODUCTION", incomplete ("only few selected TLS suites implemented"), neither rustls nor the RustCrypto crates "formally verified and certified"; version `0.0.2-alpha`, depending on `rustls-webpki` 0.102 (a second copy beside karyon's 0.103) |

So TLS under the links is feasible today in pure Rust, at a cost one handshake and a megabyte and
a third can carry, but not with a provider that calls itself unfit for production. What adopting
it would still need: channel binding (sign the exchange over the TLS exporter, so a relay between
two honest nodes is caught), client authentication or the exchange as its equivalent, and a
provider with a maturity statement we can stand behind (see the options below).

## Where TLS crypto and material could come from later

None adopted; options for when links get encryption:

1. **Compiled into the component**: a pure-Rust rustls provider, as the spike above measures.
2. **Host primitives through an import**: the host's crypto (WebCrypto in a page, the OS's
   library on a native host) behind a small WIT interface, wrapped as a rustls `CryptoProvider`
   in the component. Smaller component; the primitives' trust moves to the host.
3. **A host-run TLS or QUIC transport**: the host terminates TLS or QUIC and hands the component
   a secured stream and the peer's certificate; the node supplies its certificate and a signing
   call, so its key never leaves the component. Fastest; the most host code, per host.

## For karyon's maintainer

What worked as documented:

- `karyon_p2p` 2.1.1 builds for `wasm32-wasip2` with `default-features = false, features =
  ["tokio"]`, no C, and runs on a user `Runtime` and `Transport` inside a WASI 0.3 component:
  handshake, sessions, `PING`, peer events, `AccessControl`, a custom `Discovery`, `dial_peers`.
- A user transport's `peer_certificates` binds the claimed `PeerID`, as the README says.
- Every timer and task went through the executor; no hidden thread, socket or global runtime;
  runs replay byte for byte on a seeded host.
- `Error::ConnectionClosed` on a clean close and `FramedWriter::close` (our 0005 items 5 and 6).

Awkward, missing, or worked around:

1. **The certificate and the rustls configs are not there on wasm.** `tls_config.rs` is compiled
   out, so a user transport that wants karyon's binding must rebuild karyon's certificate format
   itself (we did, by hand: `karyon_wasi::auth::certificate`), and one that wants TLS must build
   its own configs. Ask: expose the certificate (and its verification) and the two rustls configs
   on wasm too, built from the node's key pair and a `CryptoProvider` the caller passes.
2. **A certificate that does not verify is silently no certificate.** `peer_id_from_certs`
   returns `None` for a bad certificate, and the handshake then checks nothing. Ask: a stream
   that returns certificates and none verifies should fail the handshake.
3. **Validity against the wall clock.** `parse_cert` checks `not_before`/`not_after` against
   `ASN1Time::now()`. A self-signed certificate bound to a key gains nothing from it, and a box
   whose clock is wrong refuses everyone. Ask: drop it, or make it optional.
4. **No way to know when a message is written.** `PeerConn::send` returns once the message is in
   the session's queue (128 messages). A protocol cannot bound its own backlog, nor share the
   wire fairly with another. We count bytes in our stream instead. Ask: a send that completes when
   written, or a byte-bounded queue, or the queue's depth.
5. **Receive memory bound.** 128 messages per protocol of up to 4 MiB (`LengthCodec`'s default,
   `util::DECODE_LIMIT`) are read before a protocol sees them. Ask: a per-protocol (or
   per-session) maximum message size and a byte-bounded receive queue.
6. **`AccessControl` cannot narrow the protocols** of a session, and the set is fixed at the
   handshake. Ask, if it fits the design: `allow` returning the subset a peer may speak, and a
   way to change it during a session (or a hook per message).
7. **A restarted peer is refused until its stale session ends.** `new_conn_wins` keeps the old
   connection by direction or key. Ask: let a handshake carry a boot or incarnation, and let a
   newer one win.
8. **`PING` timing in whole seconds, `MAX_FAILURES` fixed at 3.** A dead path is noticed after
   4 to 6 s at best. Ask: `Duration`s, and the failure count in `Config`.
9. **The accept loop spins on a persistent error.** `listen_loop` logs and calls `accept` again
   at once; a listener whose socket failed returns errors forever without yielding. Our listener
   waits forever instead. Ask: back off, or stop, on repeated errors.
10. **`TransportListener::accept` sits on the accept loop** and `peer_certificates` is read right
    after it, so a transport that authenticates must finish its handshake inside `accept`. We run
    each in a task of our own and hand back finished ones. Worth a sentence in the docs.
11. **`dial_peers` are dialed once.** With `max_connect_retries` tries; a peer that comes up later
    is never dialed again unless a discovery yields it. Worth a sentence in the README; we feed
    retries through our `Discovery`.
12. **Small things**: `DialFailed(None)` and `HandshakeFailed(None)` for `dial_peers` do not say
    which endpoint failed (we learn it in our transport); `Node::dial` skips a known peer only when
    the discovery passes its id.
