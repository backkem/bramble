# 0056. WebRTC as a component: str0m on WASI, a carrier of the fabric's frames

Status: accepted for the spike of rung R10 ("A page linked to a box", `PLAN.md`), 2026-12-05.
Builds on 0051 (the native host, the frame tunnel, its nine items) and 0053 (`brambled`), and
answers part of the parking lot's "A transport to the browser". Its words are the glossary's:
**carrier**, **meeting point**, **data channel**, with 0051's **edge** and **frame tunnel**.

## Context

The owner wants a good transport between a browser and a box, of an agreed shape: WebRTC, its
stack sans-IO and compiled to WebAssembly, so that no host carries it in native code; the data
channel carries the fabric's frames as 0051's frame tunnel carries them in UDP datagrams, and the
node's bytes do not change. Three things the owner added while the spike ran:

- the carrier is also **native box to native box**, for site to site, and later other
  protocols may take its place (QUIC over ICE, a transport of karyon's): the seam between the
  fabric and the carrier must let one replace another;
- **reuse an existing stack**: adapting one (a feature, a crypto provider swapped, a small
  patch, glue) is fine; writing ICE, DTLS or SCTP is not;
- whether the sans-IO stack could be **an extension to karyon** instead (section 8).

The goal this steps toward: a `brambled` box on a local machine and this project's page on
GitHub Pages connected to each other; a box the same thing on every host (the fabric holding the
host components and the same app space as in the page).

`spikes/webrtc` is the evidence, a workspace of its own: `link` (the stack's glue and the
meeting seam, sans-IO), `carrier` (a WASI 0.2 component holding them), `host` (its native host
and the checks), `patches/str0m-rust-crypto` (the one patch). Measured on an AMD Ryzen 9 5900X
(12 cores, 24 threads), 32 GB, Windows 11, Chrome 158 headless (158.0.8127.108), with other
pairs building on the same machine; the numbers move with that load.

## The answer in brief

- **Yes: str0m builds and runs as a WASI component**, after one patch of about 150 lines to its
  pure-Rust crypto backend, which despite its name builds aws-lc-rs (C and assembly) to make one
  self-signed certificate. Nothing in str0m itself changed. The carrier is 4.9 MB (3.9 MB with
  its custom sections stripped, 1.3 MB gzipped).
- **Two carriers open a data channel with each other and carry frames** (stage A, a check), and
  **so do the carrier and a headless Chrome page** on loopback, host candidates only, no flag
  (stage B): the page offers its host candidate as an mDNS name, the carrier leaves it out, and
  learns the page's address from the page's own connectivity checks (peer-reflexive).
- **Two `brambled` boxes join one mesh through a data channel**: each box's one tunnel peer is a
  carrier on loopback, unchanged `brambled`, unchanged node (stage C's native half). The page's
  half was not built: this machine has no Node.js to build `web/`, and wasmnet's browser binding
  has no way for a frame to leave the page's fabric (ask 62: ask 56 for the page).
- **The host is plain WASI**: UDP sockets scoped to the addresses it allows, a clock, random
  bytes, standard input and output. 92 lines of wasmtime; no item of 0051's nine but the
  socket and the runtime, and nothing WebRTC.
- **The cost**: a channel opens in about 25 ms on loopback (the answering side, from the offer to
  open; the page saw about 170 ms from its first call, gathering included); a ping goes and comes
  back in 0.16 ms between carriers (0.2 to 0.3 ms with Chrome); between two carriers 19 to 24
  MB/s one way at 35 to 57 ms of a core per MiB on each side, with Chrome 11 to 24 MB/s at 43 to
  74 ms for the carrier; against 0051's virtual stack at about 30 ms per MiB per side and its UDP
  tunnel at nothing measurable. The component's linear memory stays under 2 MB; the process
  (about 180 to 195 MB) is mostly wasmtime.

## 1. The stack: str0m, and what had to change

### The candidates, from their sources (2026-12-05)

| Stack | Shape | ICE / DTLS / SCTP | Cryptography | For wasm32-wasip2 |
|---|---|---|---|---|
| **str0m 0.26.0** (crates.io, `algesten/str0m`) | sans-IO: `handle_input(now, datagram)`, `poll_output()`; no threads, no sockets | its own `is` 0.12 / `dimpl` 0.9 (DTLS 1.2 and 1.3, sans-IO) / `sctp-proto` 0.10 | providers: `aws-lc-rs` (default), `rust-crypto`, `openssl`, `wincrypto`, `apple-crypto` | **builds after one patch** (below) |
| **rtc 0.21.2** (`webrtc-rs/rtc`, the sans-IO rewrite) | sans-IO | `rtc-ice`, `rtc-dtls` (on rustls), `rtc-sctp` | features `crypto-ring` (default) or `crypto-aws-lc-rs`; `rtc-crypto`, `rtc-dtls`, `rtc-stun`, `rtc-srtp`, `rtc-turn`, rustls and rcgen all take one of the two | **does not build**: `ring` 0.17's build script needs clang for wasm (tried: `failed to find tool "clang"`); no pure-Rust option |
| `webrtc` (`webrtc-rs/webrtc`) | async, on tokio | its own | ring | not sans-IO; not tried |

### What stood in the way, and the patch

`str0m`'s `rust-crypto` feature selects `str0m-rust-crypto` 0.7.0, "Pure Rust crypto backend for
str0m WebRTC". It depends on `dimpl` with the features `rust-crypto` **and `rcgen`**, and dimpl's
manifest says `rcgen = ["dep:rcgen", "aws-lc-rs"]` ("If you enable rcgen, you are implicitly also
compiling aws-lc-rs"), used only to make the DTLS certificate and its SHA-256 fingerprint.
`aws-lc-sys` then needs a C compiler for wasm: the build stops there. The same holds on
upstream's main of both repositories as read on 2026-12-05.

The patch (`spikes/webrtc/patches/str0m-rust-crypto`, the crates.io source with three changes,
applied by `[patch.crates-io]`):

- dimpl with `rust-crypto` only;
- `src/cert.rs` (133 lines): a self-signed X.509 v3 certificate written in DER by hand,
  P-256, a random 16-byte serial, a year's validity, signed with RustCrypto's `p256` (its `ecdsa`
  feature), the key as PKCS#8, which dimpl's RustCrypto signer reads;
- `getrandom` 0.3 for the key and the serial.

With it the whole tree of `str0m` builds for wasm32-wasip2 with no C compiler (`cargo tree -i cc`
finds nothing), and the link's tests (two links opening a channel in memory, DTLS and SCTP
included) pass natively and as wasm under wasmtime. **The smallest fix upstream**: make
`str0m-rust-crypto` generate its certificate with RustCrypto and depend on dimpl without `rcgen`
(or give dimpl a certificate generator for its `rust-crypto` feature); the patch is that change.
Offering it is the owner's decision; until then the spike's copy stands, and a promotion out of
`spikes/` would take it as a fork at a fixed public revision (hard rule 3).

### What else was needed: nothing in the stack

- Time and randomness: str0m takes `Instant` from its caller; `std::time::Instant` and
  `getrandom` work on wasm32-wasip2 through `wasi:clocks` and `wasi:random`.
- The carrier keeps str0m's one rule (after every change, drain `poll_output` to its timeout)
  inside `webrtc_link::Link`, so its callers cannot break it.
- str0m does no candidate gathering, STUN or TURN of its own ("this part is outside the scope of
  what str0m does", its README): the caller adds candidates (`Candidate::host`,
  `server_reflexive`, `relayed`). On loopback one host candidate is all there is.

## 2. Where the datagrams and the frames meet the host

### The options

| Option | The stack's UDP | The fabric's frames | The host adds | Fits the goal |
|---|---|---|---|---|
| **A carrier component on real sockets** (built) | `wasi:sockets` UDP, granted by the host and scoped to addresses it allows | messages of the data channel, one frame each, to and from the fabric's edge | the grant; on `brambled`, an edge port to the carrier (ask 56) | yes: the same component on every native host; in a page the browser's own stack takes its place |
| The stack on the fabric behind a gateway | the virtual network's sockets, translated out by a gateway device onto the host's (ask 58) | the same | a gateway first | later: lets the simulator run it against wasmnet's translating routers; ICE then sees the virtual address and needs a STUN-like answer for the outside one |
| The stack in the host, native | the host's | the host's | WebRTC, per host | no: against "the host is a thin wrapper" |
| A page | the browser's `RTCPeerConnection` | the page's fabric through an edge port (ask 62) | the page's glue | yes, and it is the page's only way |

**Chosen for the spike: a carrier component on real sockets**, run by a host of its own
(`webrtc-host`) beside the boxes. It reaches `brambled` without touching it: the carrier binds a
second loopback socket and is the box's one tunnel peer (`--tunnel PEER --tunnel-bind ADDR`),
each message out as one datagram to the box, each datagram from it as one message. On a box
for real the carrier would be loaded by `brambled` itself, its frames through an edge port
(ask 56) rather than a loopback hop, its UDP through real `wasi:sockets` granted to it alone
(ask 60's class of carrier, with ask 63; section 7).

### The host surface, against 0051's nine items

What `webrtc-host` (`spikes/webrtc/host/src/main.rs`, 92 lines without comments and blank lines)
gives the carrier, and what of 0051's nine it touches:

| # (0051) | Item | The carrier's host |
|---|---|---|
| 1 | A clock | WASI's monotonic and wall clocks, as wasmtime-wasi serves them; no pacing (the carrier is not in a simulation: it waits on `wasi:io/poll` for its socket, its input and its next deadline at once) |
| 2 | Random bytes | wasmtime-wasi's, from the operating system: the DTLS keys and ICE credentials |
| 3 | The real network | UDP only, every address checked by one rule (`is_loopback()` here; a box would allow its LAN and the Internet), no TCP, no name lookups |
| 5 | The components | one `Component::from_file` and `Command::instantiate_async`; 0.5 s to compile |
| 8 | The console and the process | standard input and output inherited: the signalling lines |
| 4, 6, 7, 9 | files, the box, records, measures | none |

Nothing in the host reads a datagram, an SDP or a frame; it adds no item to the nine. The
carrier imports `wasi:sockets` UDP, `wasi:io`, `wasi:clocks`, `wasi:random` and `wasi:cli`, and
exports `wasi:cli/run` (WASI 0.2.9). It is a WASI 0.2 command; the node is WASI 0.3 (hard rule
1). The stack is sans-IO, so moving the carrier's loop (650 lines with its test protocol)
to WASI 0.3's async sockets changes the loop only.

## 3. What it costs

`cargo test --release -p webrtc-host --test two_carriers -- --ignored --nocapture measure` (two
carriers, each its own process) and `--test browser -- --ignored --nocapture` (the carrier and a
page). Processor time is each process's (`GetProcessTimes`) over the transfer alone; messages of
1,200 and 1,500 bytes (1,500: about a full frame); 16 MiB each way between carriers, 8 MiB with
the page. Ranges over the tester's three runs of each and the builder's last (release build, no
debug information); the runs are in "Runs".

| | Two carriers | The carrier and Chrome | 0051's frame tunnel |
|---|---|---|---|
| Component size | 4.9 MB (3.9 stripped, 1.3 gzipped) | the same | the node, 7.4 MB |
| Load (compile) | 0.50 to 0.53 s | 0.36 s | 1.4 s for the node |
| Open, answering side, offer to channel | 23 to 40 ms | 36 to 37 ms | (no handshake) |
| Open, as the page sees it | | 167 to 174 ms from its first call, gathering 130 to 135 ms of it | |
| Ping, there and back, p50 / p90 | 0.16 / 0.18 to 0.21 ms | 0.2 to 0.3 / 0.3 to 0.5 ms | 0.8 ms for a TCP `HEAD` |
| One way, 1,200-byte messages | 19.1 to 20.3 MB/s | page to box 11.1 to 16.8, box to page 14.0 to 24.4 MB/s | 17 to 22 MB/s for a 1 MiB read |
| One way, 1,500-byte messages | 22.4 to 23.7 MB/s | | |
| A core per MiB, sending side | 35 to 57 ms | 43 to 63 ms (the carrier) | about 30 ms (the virtual stack) |
| A core per MiB, receiving side | 43 to 54 ms | 49 to 74 ms (the carrier) | about 30 ms |
| Frames lost (unordered, never retransmitted) | 0 | 0 | 0 |
| Component's linear memory, peak | 1.5 MB | 1.8 MB | 27 MB, the node after 31 MiB |
| Process working set, peak | 176 to 195 MB | 187 MB | not measured |

- **The channel costs more processor than the virtual stack it would carry**: 35 to 74 ms of a
  core per MiB per side against about 30. A frame through it is encrypted (DTLS, its cipher in
  software in wasm), wrapped in SCTP and sent as one host call per datagram, and the carrier's
  loop makes its pollables again on every turn. Where the time goes was not profiled. A box
  carrying a page's traffic pays both: the virtual stack and the channel.
- **Larger messages are cheaper**: 1,500 bytes moves about 15 % more per second than 1,200, for
  less processor; a frame is the unit, so a box's links' MTU sets it.
- **The page's own end is not measured** (Chrome is many processes); its sending side moved 8 MiB
  at 11.1 to 16.8 MB/s with the carrier receiving; which end set that pace was not found. The
  slowest run (11.1 and 14.0 MB/s) is the one where the carrier took the most processor per MiB
  (74 and 63 ms): inferred, the machine's load from the other pairs.
- A first run with debug information in the component (65 MB) had a working set of about 240 MB.
- **The channel is encrypted and has integrity**, which 0051's UDP tunnel has not (0053, "It is
  not authenticated"). Who is at the other end rests on the signalling: each side's certificate
  fingerprint travels in its SDP, so a meeting point that seals and authenticates envelopes for
  the room binds the channel to the room's keys.
  That is R5's question for the tunnel, answered for this carrier by the fingerprint.

## 4. Stage B: the page, and what Chrome needs

- Chrome without media permission offers **one host candidate, as an mDNS name**
  (`<uuid>.local`), which a box does not resolve. `webrtc_link::without_mdns_candidates` leaves
  it out of the offer before str0m reads it.
- The carrier answers with its one host candidate (`127.0.0.1:<port>`). Chrome, the controlling
  side, sends its checks to it; the carrier learns Chrome's address from them as a peer-reflexive
  candidate and answers. ICE picks that pair: Chrome's statistics show its local candidate as
  `prflx` and the carrier's as `host`.
- **No flag was needed** (no `--allow-loopback-in-peer-connection`, mDNS left on), on Windows,
  with the carrier allowed loopback addresses only. Inferred, not tried: on a LAN the same holds
  as long as the box's host candidate is reachable from the browser, and a box behind a translator
  needs a server-reflexive candidate (section 5).
- What real use means: the box answers and the page offers, so the page's mDNS name never needs
  resolving; a box that offered to a page would need the page's address another way. The
  harness was the meeting point; the page posts its offer every second until answered, as the
  seam asks (section 7).
- **Chrome binds its ICE socket to every interface** (`netstat`: `UDP 0.0.0.0:<port>`, the port of
  its candidate), which is how a check from loopback reaches it, and registers its mDNS name,
  which may send multicast DNS on the LAN (inferred; not captured). No flag restricts it to
  loopback. Every socket the spike's own code bound was on loopback; Chrome's was not.

## 5. Stage A as site to site: two native boxes

Two carriers on loopback show the stack, not the Internet. Two boxes at two sites, each behind a
home router that translates addresses, need what loopback does not show:

- **Candidates beyond the host's**: each box learns its outside address and port from a STUN-like
  answer (a member with a public address can give it, or a STUN server; str0m has STUN's
  messages and takes `Candidate::server_reflexive`, but asks nothing itself). With one side's
  translator endpoint-independent, the two connect directly; with both symmetric, they do not.
- **When neither side is reachable**: a relay. `PLAN.md`'s between-sites ladder and decision
  0025 already give "relayed through a member" for boxes; as ICE sees it, a member that relays is
  a TURN-like server (`Candidate::relayed`), and its traffic is the frames, sealed by DTLS end to
  end, so the relay reads nothing.
- **The meeting point** for two boxes is the same seam as for a page: two peers per room; a box
  waits for ever and answers every offer.
- **Its MTU**: a 1,514-byte frame is one data channel message; SCTP splits it into chunks under
  its path MTU (str0m's `DATAGRAM_MTU_TARGET`, 1,150 bytes of datagram), so a frame takes two
  datagrams (inferred from that size; not counted), and with
  no retransmission the loss of either loses the frame. A box's links would take an MTU that fits
  one chunk (about 1,100 bytes) where loss is common; on loopback nothing was lost.

`tests/boxes.rs` runs the site-to-site case on one machine: two `brambled` boxes, unchanged, each
tunnelled to its carrier, the carriers linked by a data channel. Box 1 claims, box 2 joins with
box 1's invite, each sees the other `up`, and a key box 1 writes is read on box 2. The channel
opened 1.6 s after the carriers started (both compiling at once); claimed, joined and each `up`
1.0 s after the claim.

## 6. Stage C: a page's node in a box's mesh

Attempted; the native half runs (section 5), the page's half was not built. What it takes, in
order:

1. **A way out of the page's fabric for frames.** wasmnet's browser binding (at `5f75b11`) puts a
   frame in with an operator event (`inject`) but has no transmit hook and no edge port: a frame
   leaves a page's device only into the simulator. Ask 62 (ask 56 for the browser binding): a
   link end the page owns, frames out to a callback, frames in by a call.
2. **The page's glue**: an `RTCPeerConnection` and channel (the spike's `page.js`,
   167 lines with its test protocol), each message into the edge port, each frame out as a
   message; the meeting point the signaller.
3. **A page node that joins** instead of a playground of its own: one box, its address on the
   boxes' virtual LAN (`10.0.0.<N>`, `brambled`'s plan, 0053 section 3), `join <invite>` typed
   with an invite from the `brambled` box, `--dial` to its address.
4. **Building `web/`**, which needs Node.js 24 and its packages; this machine has none, and the
   spike installed nothing.

## 7. The seams

### The meeting point

`webrtc_link::meet`: a room of exactly two peers that carries opaque envelopes and keeps none.

```text
trait Meeting { fn post(&mut self, envelope: &[u8]); fn take(&mut self) -> Option<Vec<u8>>; }
envelope v1 = "bwm1" | kind (1 offer, 2 answer) | session (8 random bytes) | length u32 | SDP
```

- **Lost when the other is away, so the users resend**: the offerer posts its offer at once and
  every second until an answer for its session comes; the answerer answers every offer, the same
  answer to an offer heard before and a new link for a new session. A meeting point that buffers
  nothing fits; one that seals and signs fits inside `post` and `take`.
- **Candidates ride in the SDP**: the offerer waits for its gathering (135 ms in Chrome), so an
  offer and an answer are the whole exchange; no trickle, so the meeting point carries two
  envelopes per attempt, and the peers can leave it as soon as the channel is up.
- In the checks the harness is the meeting point (the carrier's `meet <hex>` lines; the page's
  `T.post()` and `T.take()`), and loses the first two offers in stage A.

### A carrier of frames between two fabrics

The owner's point: the data channel is the first carrier, others may follow, and neither the
fabric nor the node should notice which. What such a seam states:

| It states | The data channel | 0051's UDP tunnel | QUIC datagrams over ICE | A reliable stream (karyon's, TCP) |
|---|---|---|---|---|
| Ordered | no | no | no | yes |
| Reliable | no (no retransmission) | no | no | yes |
| Largest frame | 1,514 and more (SCTP splits; 256 KiB a message in Chrome) | one datagram: 1,514 on loopback, 1,458 on a LAN of 1,500 | one datagram | any |
| Per frame on the wire | DTLS record and SCTP chunk headers, about 50 bytes; a frame over the chunk size is two datagrams | UDP's 8 | QUIC's short header and tag | the stream's framing |
| Privacy and integrity | yes (DTLS) | no | yes | per transport |
| Opening | a meeting, then ICE and DTLS (about 25 ms on loopback) | none (static peers) | a meeting, then ICE and QUIC | per transport |

The fabric needs frames: unordered and unreliable is what a cable gives, and the node's TCP
inside recovers; a carrier that is ordered and reliable underneath would put a second
reliability under the node's own (head-of-line blocking on loss). So the seam is **a datagram
carrier**: `send(frame) -> taken or dropped`, `receive() -> frame`, its terms (largest frame,
overhead) readable, and its opening behind the meeting seam rather than an address.

**Ask 60 is that seam, with two changes (ask 63).** `wasmnet:wan` 0.1's `carrier` is reliable
and ordered (lockstep's), and its `open(local, peer)` takes addresses in the carrier's syntax. A
carrier of frames for real hosts needs: the unreliable channel ask 60 already plans; **terms**
(largest frame, overhead) so the box sets its links' MTU; and **an opening that is not an
address**: either the channel is opened by the carrier's embedder and handed over, or `open`
takes a meeting (an imported interface of post and take of opaque envelopes, as above). Sketch,
not built:

```wit
interface frame-carrier {
    record terms { largest-frame: u32, overhead: u32 }
    resource link {
        terms: func() -> terms;
        /// One frame; false when it was dropped (full, or larger than the largest frame).
        send: func(frame: list<u8>) -> bool;
        receive: async func() -> result<list<u8>, error>;
    }
    /// Opens a link with the room's other peer, meeting through `meeting`.
    open: async func(meeting: borrow<meeting>, role: role) -> result<link, error>;
}
```

## 8. The data channel as karyon's transport instead

The owner asked whether the sans-IO stack could be an extension to karyon. Read from this tree
and karyon's sources (`karyon_net` 2.5.1): karyon dials and listens through its `Transport` trait
(`supports(endpoint)`, `dial(endpoint) -> ByteStream`, `listen(endpoint) -> TransportListener`
with `accept() -> ByteStream`), a `ByteStream` is `AsyncRead + AsyncWrite + Send + Sync + Unpin`
with its endpoints, and `Endpoint::Custom { scheme, addr }` exists for a transport karyon has no
built-in for. `components/karyon-wasi/src/transport.rs` supplies `Transport` over `wasi:sockets`
TCP with an in-memory pipe and a pump task per connection, and `karyon-wasi`'s `auth` wraps any
transport for the proof of node ids (0021).

### What each placement carries

| | Under the fabric (built here) | As karyon's transport |
|---|---|---|
| Carries | every frame: node links, the app network between sites, multicast DNS, anything on the virtual LAN | node links only: gossip, the shared map, objects |
| The node's bytes | unchanged | unchanged above karyon; a transport added beside TCP |
| Reliability | the node's TCP inside an unreliable channel (one layer) | SCTP's reliable, ordered stream instead of TCP (one layer: no TCP inside) |
| Addresses | each box its own on a shared virtual LAN; mDNS crosses | none of the virtual LAN's: a peer is a room, not an address |
| The app network, the front, a visitor | yes, as on a cable | no: they are not karyon's |

The goal (a page's node and a `brambled` box in one mesh, later the same app space) needs the
app space: replicas and routers talk over the virtual network, not over karyon. Under the fabric
gives that; as karyon's transport gives node links alone, and a page's apps would still need a
fabric link to the box.

### Whether they exclude each other

No. One peer connection holds several channels: one unordered and never retransmitted for frames,
one reliable and ordered handed to karyon. The cost: a second SCTP stream (no second handshake,
DTLS and ICE are shared), and a second way for the same two nodes to reach each other, so the node
would see the peer twice (once on the virtual LAN, once as a karyon transport) and must prefer
one. **Not worth it now**: under the fabric already carries the node's links, unchanged; a
karyon transport earns its place where there is no fabric link to carry (two nodes that share no
virtual LAN) or where a layer of TCP inside costs too much, neither shown yet.

### Where the stack sits, for karyon's use

A page has no UDP sockets, so in a tab the stream comes from the browser's own
`RTCPeerConnection`; on a native box from this carrier. So the node would **import "a stream to a
peer"**, not hold the stack: an interface of dial (a peer, by room), listen and accept, each
stream with the peer's proven identity. That is the right seam for karyon: it keeps the stack
per host (the browser's own, or the component) and the node the same bytes. What karyon's
`Transport` needs from it: `dial(endpoint)` for custom endpoints of a `webrtc` scheme that name
a room, a listener whose `accept` yields each incoming stream, and the peer's identity, which
0021 proves
over TCP by a handshake in `auth`; here the DTLS fingerprints bound to node keys in the signalling
would give a channel binding that TCP lacks (R5's missing piece).

### Upstream, and what is ours

A data channel transport could be offered to `karyon_net` as a transport over a `Custom`
endpoint, with the stack (str0m) and the socket behind a trait the embedder fills; karyon's own
runtimes (tokio, smol) would drive str0m with real UDP. Ours alone: the meeting point and the
envelope, the room's keys, the node-id binding, and the WASI glue (as `karyon-wasi` is ours).

**Not tried in the spike**: karyon runs in the node's WASI 0.3 component on `karyon-wasi`'s
runtime, and the carrier is a WASI 0.2 command with a loop of its own; handing a channel to
karyon means the stack inside an async component task beside karyon (a pump per stream, as
`karyon-wasi`'s TCP has), more than the hour the question allowed. Steps: (1) the carrier's loop
as a WASI 0.3 task (`wasip3` UDP); (2) a reliable, ordered second channel per link; (3) a
`ByteStream` over it through a pipe and a pump; (4) `Transport` for a custom scheme naming a room;
(5) `auth`'s proof over it, then the fingerprint binding.

## Not chosen

- **webrtc-rs's `rtc`**: sans-IO too, but every crypto path is `ring` or `aws-lc-rs`, both C or
  assembly for wasm; making it build means replacing its crypto crate, rustls' provider and rcgen.
- **Writing any of ICE, DTLS or SCTP** (the owner: reuse an existing stack).
- **The stack in the native host**: per-host protocol code (0051's owner's point).
- **Trickle ICE through the meeting point**: more envelopes to a point that keeps nothing; the
  offerer waits for its gathering instead.
- **A reliable, ordered channel for frames**: a second reliability under the node's TCP.
- **A test flag in Chrome** (`--allow-loopback-in-peer-connection`, mDNS off): not needed.

## Runs

All on 2026-12-05, release builds, the machine shared with other pairs' builds.

| Run | What | Result |
|---|---|---|
| tester 1 to 3 | `two_carriers` measure, 1,200-byte messages, push / pull | 19.58 / 19.09, 19.63 / 19.84, 20.27 / 19.35 MB/s; 0 lost |
| tester 1 to 3 | the same, 1,500-byte messages | 23.06 / 22.38, 22.98 / 23.66, 23.36 / 22.79 MB/s; 0 lost |
| tester 1 to 3 | 200 pings, p50 / p90 / max | 160 / 208 / 384, 159 / 176 / 340, 158 / 190 / 351 µs |
| tester 1 to 3 | `browser`: page to box / box to page | 15.8 / 24.4, 16.8 / 24.4, 11.1 / 14.0 MB/s; processor 50.8 / 44.9, 48.8 / 43.0, 74.2 / 62.5 ms per MiB |
| builder | `browser`, with `netstat` | 16.7 / 21.9 MB/s, 50.8 / 52.7 ms per MiB; open in 167 ms (page), 35.7 ms (carrier) |
| tester | `boxes` | channel open 1.6 s after the carriers started (both carriers compiling); claimed, joined and each `up` 1.0 s after the claim; a key written on box 1 read on box 2 |
| tester, at hand-back | the spike's checks in `AGENTS.md`: fmt, clippy native and wasm, `cargo test --release` (`two_carriers` and `link`'s 7), `link`'s 7 as wasm, then `browser` and `boxes` | all pass; page to box 16.6, box to page 23.4 MB/s; open 177 ms (page), 36 ms (carrier); Chrome's socket on `0.0.0.0`; boxes each `up` 1.0 s after the claim |

## Findings

1. **`str0m`'s pure-Rust backend is not pure Rust**: `str0m-rust-crypto` builds aws-lc-rs through
   dimpl's `rcgen` feature, for one certificate. A 150-line patch removes it.
2. **A page needs no flag on Windows loopback**: an mDNS host candidate and peer-reflexive
   learning are enough when the box answers.
3. **The channel costs about 1.2 to 2.5 times the virtual stack's processor per MiB** on each
   side (35 to 74 ms against about 30); not profiled.
4. **wasmnet's browser binding has no frames-out**: stage C's page half waits on ask 62.
5. **A frame of 1,514 bytes is likely two datagrams** through the channel (inferred from SCTP's
   chunks under str0m's 1,150-byte path MTU; not counted): with no retransmission a lost datagram
   loses the frame.
6. **The process is mostly the runtime**: under 2 MB of linear memory, 176 to 195 MB of working
   set, most of it, inferred, wasmtime and Cranelift compiling the component; a compile cache
   (0051, finding 7) would cut the load and, inferred, the peak.
