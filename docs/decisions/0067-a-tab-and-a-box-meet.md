# 0067. A tab and a box meet: the signaller root on the box, a carrier component, one door

Status: accepted for rung R11 ("A page's node and a box in one mesh", the real-boxes ladder in
`PLAN.md`), 2026-12-07. At the checkpoint the orchestrator accepted questions 3, 4, 7 and 8 as
written and named the flag for what it does (`--meet`, not `--tabs`: the same link meets another
`brambled` place as well as a tab); the owner answered questions 1, 2, 5 and 6 the same day, yes
to each as recommended (section 8). Each is kept easy to turn: the root's file behind one
function, the carrier's WASI version said in one place (hard rule 1's exception in `AGENTS.md`),
the patch's place one path in the manifest, the candidate filter one setting. Builds on 0051 (the native host and
its nine items), 0053 (`brambled`), 0056 (WebRTC as a component: str0m, the carrier, the seam),
0058 (two tabs, one mesh), 0060 (the signaller in the page), 0061 (the door, the roster, pair
rooms), 0062 (every place reachable; a linked tab is one place), 0063 (leaving), 0064 (one key:
the signaller root; the secret never reaches a box), 0065 (signed incarnations) and 0066
(releases). Its words are the glossary's; new: **owner channel**, **owner line**, **signaller
root text**, **carrier** (promoted from the spike's word to a component).

Revised the same day, in order: section 10 (the meeting a component of the box, by the goal
function), section 12 (the meeting a device; the place's two outsides; the router's uplink) and
section 13 (layer 4 and layer 7 out, both first class; a tab has no layer 4 way out). Where they
differ from sections 2, 4, 6, 7 and 9, the later section holds.

## Context

The goal the owner set on 2026-12-05: a `brambled` box on a local machine and this project's page
on GitHub Pages connect to each other. Asked again on 2026-12-07, reading the page's sentence that
a box and a tab cannot reach each other yet: "wait, why can't they reach each other?"

Where things stand. Tabs of one key find each other through the signaller's rooms, derived from
the key's signaller root, and link pairwise over WebRTC data channels that carry the fabric's
frames; each linked tab is one place, its box 0 reachable through its home router's forward.
`brambled` boxes link only to each other, by UDP on the loopback address. A box given the page's
key by `ctl enter` is of the same mesh by membership and exchanges no frame with any tab. R10's
spike showed a carrier component on str0m opening a channel with Chrome and between two boxes;
nothing of it is in `brambled`.

The owner's standing rules that bind here: the mesh is owned and depends on no one node or
place (a box must not become what everything hangs on: tabs must still find each other with no
box running, and no box is needed as keeper); hard rule 1 (core node software is components);
no dependency added to avoid a small audited `unsafe` in host code; nothing explanatory on the
page's first screen.

## The answer in brief

- **A box holds the signaller root, never the owner secret.** `brambled ctl <dir> enter <file>`
  makes the box's admission off the box (0064) and, beside it, writes the key's **signaller
  root** into the box's directory as one line of text, readable by the box's user only. With it a
  box derives every room the tabs of the key derive, so it meets them as one of them; it cannot
  compute the owner secret, admit a box or sign as the owner. It is not taken back before R7, and
  R7's removal will not take it back either: only a new key does (section 1).
- **The carrier is a component.** A WASI component, `bramble-carrier`, holds the WebRTC stack
  (str0m with the patched pure-Rust crypto), the signaller's client (siggy's sans-IO session,
  doorbell, request signing and proof of work, driven by a loop of ours), the door, and the
  owner channel. `brambled` runs it in its own process with wasmtime's WASI: UDP sockets, TCP to
  the relay's address, a clock, random bytes, its lines in and out, one directory. The host reads
  no frame, SDP, envelope or line of it (section 2).
- **A box is at the door as a tab is.** One protocol, the same rules: it calls in, keeps the door
  when nobody answers, checks while alone, is in the roster, meets in pair rooms, and keeps the
  door after its keeper by roster order. No preference for boxes: a box that stays will often be
  the keeper, and when it stops the door moves to a tab by the same rule. The lines on the
  `owner` channel are specified in `docs/protocol.md` with vectors in a new sans-IO crate,
  `bramble-door`, which the page's lines are checked against (section 3).
- **A box with the carrier is a place of its own**: its process adds a home router on its LAN,
  with an outer address on the key's shared Internet drawn at each start as a tab draws its
  ground, forwarding the tunnel port to the box's router; the box is reachable at it (0062). Its
  site is the unlabelled one. Other boxes on the same machine are the same place behind that home
  router (section 4).
- **Off by default.** `--meet <relay URL>` turns it on; `--stun <url>` adds STUN servers; no
  value compiled in. The README says what then leaves the machine and to whom (sections 5, 6).
- **Five stages**, each mergeable: (a) the owner channel specified, with vectors, the page checked
  against them; (b) a box and a headless page linked by the key through a loopback relay, every
  box `up`; (c) the owner's story with a box; (d) STUN, TLS to a real relay, the clock in words,
  releases and the README, and the owner's hand test; (e) more boxes of one machine as one place
  (section 7).

## 1. What a box holds to meet tabs

### What `ctl enter` hands the box

The owner's tool reads the key file, makes the box's admission off the box and types `enter`,
as built in 0064. New: it then writes the **signaller root** `R` of the same key (0064, section 2:
`HKDF-SHA256(salt = "bramble-owner-v1", IKM = S, info = "signaller root")`) to
`<dir>/carrier/signaller-root`, created readable by its owner only (mode `0600` on Unix; on
Windows the directory's access rules, the user's own by default), replaced whole if present
(written beside, then renamed). Its form is the **signaller root text**:

```text
BRAMBLE-SIGNALLER-ROOT:<base32 of body>                   one line
body  = 01 ‖ R (32 bytes) ‖ check (4 bytes)
check = SHA-256("bramble-owner signaller root text" ‖ 00 ‖ 01 ‖ R)[0..4]
```

base32 as the owner secret text's, canonical, refused for the same reasons in the same order;
in `bramble-owner` beside the owner secret text, with a vector. A prefix of its own so that a
person, a check and the node's refusal can tell it from the owner secret at a glance (the node
still refuses any line holding `BRAMBLE-OWNER-SECRET`; it does not need to refuse this one, which
is never typed to it).

The root never passes through the node: not typed, not in its journal, not in its disks. Only the
carrier reads the file (section 2). A box entered before R11 has no file; `ctl enter` run again
writes it and changes nothing else (a box already of that mesh answers the same).

### What holding it lets a box do, and not do

| With `R` a box can | It cannot |
|---|---|
| derive the door and every pair room of `bramble-tabs`, both roles, and mint capabilities for them (siggy's convention) | derive the owner secret `S` (HKDF is one-way), nor the owner key's private half |
| meet every tab and box of the key: call, keep the door, pair | admit a box, sign an owner add, sign as the owner anything 0052's addendum or R6 ask a signature of |
| once linked, put frames on the key's shared Internet and receive the frames sent to it and every broadcast | join the mesh without an admission made with `S` |

Said honestly, because it is the new exposure (section 5): until R5 encrypts node links, a party
that holds `R` and links to the key's places is on their shared Internet, and by sending frames
from another place's MAC it would be handed frames meant for that place (the page learns which
link leads to a MAC from the frames it brings). So **holding `R` is, until R5, being able to read
what crosses between the key's places**. The holders of `R` are the owner's tabs (which hold `S`
and can do everything anyway) and now the owner's boxes: the new risk is a box's directory copied
or stolen, which then reaches every tab and box of the key until the key is replaced.

### Where it lies, and in the clear

In the box's directory, in the clear, readable by the box's user only, as 0053 keeps every file
of a box and as 0064 says of key files: protected by the file system and nothing else. In the
box's directory, not beside it as `<dir>.ctl` is, so that a box moved by copying its directory
meets its tabs where it lands. The README says so in those words (section 5).

### Taken back

Not at all before R7, and R7 (removing a box from the mesh) will not take it back either: `R` is
a function of `S`, so every box that ever held it can meet the key's tabs for as long as the key
is used. What would take it back: a new key (a new mesh, today's only way), or a later change in
which rooms come from an **epoch** of the root (`HKDF(S, "signaller root" ‖ epoch)`) that the
owner's tool moves on and gives to the boxes still trusted. Not built: it changes the page's
derivation, and nothing asks for it before R7. Written in the parking lot.

### Weighed: a root per box, or something narrower

- **A root per box** (`HKDF(S, "signaller root" ‖ node id)`): a stolen box would reach only rooms
  tied to it. But a tab can only go to a box's rooms if it knows the box is there, which it learns
  from the mesh's map, which it has only after it met someone: the first meeting needs a room every
  place knows. And with no revocation (R7) a stolen per-box root still meets every tab that tries
  that box. It adds a derivation and a second protocol for no protection today. Not chosen.
- **The door's room key only**: a box could meet at the door but not in pair rooms, which are
  derived from the two names drawn at each start; so it would be linked only to the keeper, or a
  tab would have to mint pair-room bundles for it and send them over the owner channel, which
  fails when the keeper is a box. It narrows little: the door alone reaches every tab. Not chosen.
- **`R` typed or passed at each start**: nothing to steal from the disk, but a box that restarts
  unattended (a service) could not meet its tabs. Not chosen; a locked form (as 0064's locked owner
  secret) could come later.

## 2. Where the WebRTC stack and the signaller's client run

### Decided: a carrier component that `brambled` runs

`components/bramble-carrier`, a WASI 0.2 command, one per box that has `--meet`. In it:

| Part | From | Notes |
|---|---|---|
| ICE, DTLS, SCTP | str0m 0.26, pure-Rust crypto (patched, below) | sans-IO; SCTP's largest message raised to 256 KiB, the browser's |
| The link with its three channels | `crates/bramble-webrtc`, promoted from the spike's `webrtc-link` | `siggy-signaling` id 0 (ordered, reliable: siggy's), `owner` id 1 (ordered, reliable), `frames` id 2 (unordered, no retransmission), all negotiated, as the page makes them; trickled candidates; mDNS candidates left out (0056) |
| The rendezvous | siggy's `siggy-client` without its `driver` feature (the sans-IO `Session`, request signing, the proof-of-work solver), `siggy-doorbell`, `siggy-passkey` (the rooms from `R`) | at the revision `web/signaller.json` pins, as a git dependency; unchanged |
| The driver | ours, in the component | the loop siggy's tokio driver is for its native users: relay connections, sends, rings, timers, one session per meeting |
| HTTP/1.1 and WebSocket | ours, in the component, small | what the relay's HTTPS + WebSocket binding needs (Info, Admit, Send, Ring as requests; Connect and Listen as WebSockets); `http:` and `ws:` only to loopback, as siggy's rule |
| The door | `crates/bramble-door` (sans-IO) | section 3 |
| The bridges | the component | frames to and from the box's home router; lines to and from the node |

The host, `brambled`, gives it what a WASI command asks for and nothing protocol-shaped:

| # (0051) | Item | What `brambled` adds |
|---|---|---|
| 1 | A clock | WASI's monotonic and wall clocks |
| 2 | Random bytes | the operating system's, through WASI |
| 3 | The real network | UDP on addresses the host allows (not multicast; the machine's own addresses and the Internet, for ICE, and the loopback hop to the box); TCP to the relay's address only; name lookups (wasmtime cannot scope them by name: allowed while the carrier runs); TLS on a TCP stream through `wasi:tls` (stage d) |
| 4 | Bytes kept in files | one directory, `<dir>/carrier/`, preopened: the signaller root text |
| 5 | The components | one more component, loaded from the components directory and checked against the release's manifest (0066) |
| 8 | The console | the carrier's standard input gets every line the node writes; its standard output is typed to the node as a `ctl` client's lines are; its standard error comes out on the box's console as lines prefixed `carrier` |
| 6 | The box | the home router and its Internet edge (section 4) |

**The frames' hop** between the carrier and the box's home router is 0051's frame tunnel on the
loopback address: the box's edge for the home router's Internet port has the carrier's loopback
socket as its one peer, a frame a datagram. No new interface, and the box's edge code is the one
it has. **The lines** are routed whole: the host never reads a word of them (D14). The carrier
asks the node `id`, types `contact <text>` when the door says so, and reads `reply` lines and
the lines the page reads for the replication mark.

**Not chosen**:

- *The stack or the signaller's client in the host, native* (siggy's own tokio driver with
  `tokio-tungstenite`, `reqwest` and `ring`): fastest to write; WebRTC and the rendezvous become
  per-host native code, against hard rule 1 and 0056's reason for being. Not chosen.
- *A separate process* (`brambled carrier <dir>`, a `ctl` client with its own tunnel): it isolates
  a crash, but the box still needs the home router and an edge for it, and two processes to start
  and stop. The component in the box's process is one thing to run; a panic in it ends the
  carrier's thread and the box says so and runs on.
- *A WIT interface for frames and lines*: cleaner on paper; the frame tunnel and standard streams
  already carry both, with no new host code.

### WASI 0.2, against hard rule 1's version

The node is WASI 0.3; the carrier is WASI 0.2, as R10's was. The reason now is TLS: the relay is
HTTPS, and wasmtime 50 offers TLS to a component only as `wasi:tls`, a WASI 0.2 proposal over
0.2's streams; WASI 0.3 has none yet. The alternatives are TLS inside the component (rustls with a
pure-Rust provider that is not audited, or `ring`, which needs a C compiler for wasm and so a
change to how components are built) or TLS in the host behind an interface of our own. The stack
is sans-IO: moving the loop to WASI 0.3 changes the loop only (0056). **An owner question** (8.1).

### What of `spikes/webrtc` is promoted, and what is thrown away

- **Promoted**: `link` (as `crates/bramble-webrtc`: str0m's glue, its rule that every change
  drains the output, the mDNS filter; grown to three negotiated channels and trickled candidates);
  the carrier's loop and its socket and poll code (into `components/bramble-carrier`); the patch
  (to `patches/str0m-rust-crypto`).
- **Thrown away**: the spike's meeting seam and its `bwm1` envelope (siggy's sealed session takes
  its place), its hex lines on standard input, and `webrtc-host` (the box's host runs the
  component). The spike stays as it is, with its checks, until the orchestrator removes it.

### The patched crypto, and a release

The patch (str0m-rust-crypto 0.7.0 from crates.io, three changes, about 150 lines: its
certificate written in DER by hand and signed with RustCrypto's `p256`, so that dimpl's `rcgen`
and with it aws-lc-rs are not built; 0056, section 1) is the owner's and is not offered upstream.
It is carried **in this tree**, `patches/str0m-rust-crypto/` with its licence files, applied by
`[patch.crates-io]` in the root manifest, and exported with the public tree. So a release builds
from the public repository at a fixed revision with nothing fetched but crates.io's own versions,
which hard rule 3 asks; the crate is ours to keep in step by hand when str0m moves. `cargo tree -i
cc` for the carrier finds nothing (a check of stage b).

## 3. The door and the pair rooms for a box

### The same rules as a tab

A box with `--meet` and a signaller root is at the door exactly as 0061 and 0064 put a tab there:
it calls in at start for 5 s, keeps the door if nobody answers, checks twice while it keeps it
alone, keeps the roster while it keeps the door, meets every place of the roster in their pair
room, and when the keeper goes the first of the roster still there keeps the door. Its name is
8 random hex digits drawn at each start, as a tab's at each load.

**Not chosen: simpler rules for a place that stays** (a box always the keeper when present, or a
box never the keeper). Always the keeper makes the box what the tabs depend on to find each other
while it runs, and two kinds of member at the door double what must be specified and checked;
never the keeper leaves a box alone with no tab unable to wait for one (a box and a second box of
another machine would never meet). With one rule a box that stays will often keep the door,
because it came first and stays, and that costs nothing: when it stops, the door moves to the next
of the roster, a tab or another box, as when a tab closes. **Tabs find each other with no box
running** exactly as today.

**Two boxes and three tabs**: five places, each two linked directly (ten links), every frame over
the link to its destination's place only, as between tabs. Two boxes of two machines meet as two
tabs do: that is 0056's site to site, for free. Two boxes of one machine do not both run the
carrier: one place, one home router (section 4).

**What a box does instead of starting its run again**: a tab's door decides whether its run
founds the mesh or joins the keeper's, and a demoted tab starts its run again. A box's node runs
from its own state: a box that joins the keeper's mesh asks for its contact (`want`, 0 invites)
and types `contact <the keeper's contact>` to its node, which in a rooted mesh is all two groups of
one key need to merge (0059, T5's contact). A box that keeps the door answers asks with its own
contact. Nothing restarts.

### One protocol, written down

What the tabs say over the `owner` channel lives today in `web/src/door.ts` as JSON lines. It
becomes a protocol of its own, the **owner channel**, specified in `docs/protocol.md` ("Places of
one key: the door and the owner channel"), with its codec in `crates/bramble-door` (sans-IO,
`#![no_std]`) and vectors in `crates/bramble-door/tests/vectors/` (`lines.txt`, each line and what
it says; `refused.txt`, lines refused and why). The page's encoder and decoder move into
`web/src/lines.ts` and a check in `pnpm test` (`test/door.mjs`) holds them to the vectors, as
`test/owner.mjs` holds the page's key to `bramble-owner`'s.

- **The bytes stay those the published page sends**, so a page published before R11 and a box
  speak: each **owner line** is one JSON object in one channel message, exactly as
  `JSON.stringify` writes it for its shape (keys in a fixed order, no white space, no escapes),
  and decoding refuses any other text, so one value has one encoding. Five shapes: `tab` (a place's
  name and whether it keeps the door), `roster`, `want` (an ask for the keeper's contact, with a
  number of invites), `mesh` (the keeper's contact and invites), `held` (the objects a place's
  boxes hold, decision 0062). Bounds: 16 names in a roster, 8 invites, 1,000 hashes in `held`
  (67,010 bytes, under the 256 KiB a message both ends take).
- **Versioned by its channel**: `owner`, negotiated id 1, is version 1. A version 2 would take
  another id and label, and a place speaks every version it knows; nothing in a line changes.
- **What a place does with an unknown or refused line**: ignores it (as the page does today); a
  line never ends a link.
- **The door's rules** (timers, rings, roles, labels) are specified beside the lines, and
  `bramble-door` holds them as a sans-IO state machine (stage b), the page's `door.ts` their other
  implementation. Not chosen: the page running the crate as wasm (the page's door drives the
  browser's own objects; the shared part is the lines and the rules, and vectors and the checks
  across the two keep them one).

## 4. The box as a place

- **Its ground.** With `--meet` the box's process makes, beside its switch, a **home router**
  (wasmnet's router, as the page's and the scenarios' places have): port 0 on the box's LAN at
  `10.0.0.254/24`, port 1 the place's Internet port, translating, with an **outer address** in
  `198.18.0.0/15` (the tabs' shared Internet, 0058) and a MAC, both drawn at each start from the
  operating system's random bytes as a tab draws its ground; it forwards UDP 6081 to the box's
  router (`10.0.0.<200 + N>`). Port 1 is cabled to an edge whose peer is the carrier.
- **The box is reachable** (0062): its config gains `outer` (that address, port 6081) and its
  router takes `10.0.0.<200 + N>` with the home router as its gateway (`bramble-box`'s
  `home_router`, so `--box` at most 54 with `--meet`). Its contact, which it gives the tabs as
  keeper, is `<node id>@[<system address>]:7000 via <outer>:6081`. A new outer address at each
  start is a new reach record, as a reloaded tab's is.
- **Its system address** stays `brambled`'s `fd62:7261:6d00::<N>`, whose middle groups are zero;
  a tab's are drawn with no zero group, so they never collide. (Two `brambled` homes each a
  `--box 1` did collide, so the owner steps below never linked; since decision 0089 a new box draws
  its own, as a tab does, and keeps it in its directory.)
- **Its site** is the unlabelled one: `brambled` boxes state no label, the tabs state
  `home-<4 hex>` each. The store's rule (two copies at two sites) then keeps a note's copies in a
  tab and in the box, or in two tabs. Two machines each with `brambled` would be one unlabelled
  site: a limit, written down; `--site <label>` is the way out when it matters (parking lot).
- **Three boxes on one machine** are one place: one LAN (the loopback tunnel, as today), one home
  router in the process of the box started with `--meet`, which carries the link to the tabs.
  The others are started with `--home-router` (new): their routers take `10.0.0.<200 + N>` and
  the home router as gateway, so they reach other places by pair tunnels through its translation
  and through the reachable box, as a tab's boxes 1 and 2 do; they are not reachable themselves.
  If the box with `--meet` stops, the machine loses its link to the tabs and its boxes their way
  to other places; the boxes on the LAN keep their mesh, and the tabs theirs. Stage (e).

## 5. What crosses the machine's edge for the first time

`brambled` has talked over the loopback address only, because neither its tunnel nor its hello is
authenticated (0053, 0054). `--meet` changes that for the carrier alone; the tunnel and the hello
stay on loopback.

| To whom | What | Protected by |
|---|---|---|
| The relay named by `--meet` | HTTPS and a WebSocket from the machine's address: when the box is on, the room's identifier (the door's is the same at every start, so the operator can link a key's sessions across days and places, as 0061, section 4, says of tabs), proof of work, request proofs, sealed envelopes | TLS; the envelopes are sealed end to end with keys only holders of `R` derive: the relay reads none of the offer, the answer or the candidates |
| A STUN server, when `--stun` names one (stage d) | binding requests: the machine's public address and port | nothing; they carry nothing else |
| A tab or box of the key | the box's candidates (its LAN address, its public address with STUN), then ICE checks, DTLS and SCTP on one UDP port; the fabric's frames on the place's Internet port | the candidates and the DTLS fingerprints travel sealed, so only a holder of `R` can be at the other end; ICE answers only checks that carry the credentials exchanged in the sealed signalling; DTLS gives the channel privacy and integrity |
| Anyone who sends to the carrier's UDP port | ICE drops what does not carry the session's credentials | str0m's ICE |

**What a linked place can do to a box that nothing could before.** Put frames on the box's home
router's Internet port. What passes the router: answers to flows the box's place opened, and UDP
6081 to the box's router (Geneve and STUN checks for its tunnels). Through the entry tunnel only
TCP to the node's link port passes (0019), where a link proves its ends' ids (0021) and a node
that is not a member gets nothing but a refusal without an admission made with `S`. Health
cannot be forged since 0065. What remains is R5's: node links carry no encryption or integrity
after their exchange, so a linked holder of `R` that takes another place's MAC can read and
change what crosses between that place and the box. The holders of `R` are the owner's own tabs
and boxes; the new risk is a box's directory in other hands (section 1). Until R5 this is the
line the README draws.

**What the README must now say** (stage d): that `--meet` sends the box's addresses and its
presence to the relay it names (and to a STUN server if named), that the file
`<dir>/carrier/signaller-root` lets whoever copies it link to every tab and box of the key, put
frames on their shared network and, until links are encrypted, read what crosses it, but not
admit a box or act as the owner; that it is not taken back but by a new key; and how to run
without it (leave `--meet` out, delete the file).

**A flag, off by default: agreed.** A box that never meets a tab sends nothing beyond loopback,
as before.

## 6. Relay and STUN for a box

- `--meet <relay URL>`: the relay the box meets its tabs through; must be the one the tabs use.
  With it the box tells the key's places its LAN address (its host candidate), sealed, so to
  holders of the signaller root only.
  `https:`, or `http:` to a loopback address only (siggy's binding, section 1). Its proof of work
  is solved at the difficulty the relay's `Info` names.
- **Named for what it does**: `--meet`, since the same link meets the key's tabs and its other
  `brambled` places. **What the box prints when it is on**, at start and before anything leaves
  the machine, one console line: `host meet relay=<URL> stun=<URL,…|none>: this box talks beyond
  this machine, to that relay and to the places of its key`; and while it has no signaller root,
  `carrier waiting for a signaller root: brambled ctl <dir> enter <key file>`.
- `--stun <stun:host:port>`, repeatable (stage d): STUN servers for the box's public candidate.
  None by default; with none, the box offers its host candidates only, which reach a tab on the
  same machine or LAN.
- **No value compiled in.** The README names the public page's (`pages.yml`: the relay
  `https://siggy.backkem.me`, STUN `stun:stun.cloudflare.com:3478`) as what the published page
  uses, for the owner to type. A default compiled in would send every box's presence to the
  owner's deployment unasked.
- **The clock.** The relay refuses a request dated more than its window from its own clock
  (`clock_skew`). The carrier reads the relay's `Date` (from `Info`, siggy's binding, section 8)
  and says it in words on the console: `carrier: this machine's clock is 7 minutes behind the
  relay's, and the relay refuses its requests: set the clock right`, then tries again after a
  minute. It never adjusts its own time (the binding forbids it). The development machine's clock
  is minutes slow: stage (d) checks the words against a loopback relay and a clock offset given
  by a test-only setting, nothing sent elsewhere.

## 7. Stages

| Stage | What | Done when |
|---|---|---|
| **(a) The owner channel** | `docs/protocol.md`'s section; `crates/bramble-door` with the lines' codec, vectors and laws (round trip, one encoding, every refused line refused for its reason, no panic on any bytes); `web/src/lines.ts` used by `door.ts`; `web/test/door.mjs` in `pnpm test`; the signaller root text in `bramble-owner` with its vector | the crate's tests native and as wasm; `node test/door.mjs` all pass; `pnpm test` and `test:passkey` as before |
| **(b) A box and a page linked by the key** | `crates/bramble-webrtc`, `components/bramble-carrier`, the door's state machine in `bramble-door`, `brambled --meet` (home router, edge, carrier, the root file by `ctl enter`) | in the guest, a `brambled` box built there and a headless page that hold one key find each other through a loopback relay with nothing typed but the key, link over a data channel, and see each other's boxes `up`; the time from the box's start to `up`; twice; `brambled`'s checks and the page's as before |
| **(b2) The page on the shared code** (added 2026-12-07, the owner's rule in section 9) | a component of `bramble-door`, `bramble-owner` and `bramble-membership` with a WIT world (the `Door` as a resource, events in and outputs out; the owner lines; the owner secret text, the derivations and admissions), built by `xtask` and transpiled by the page's kit as the node's components are; `door.ts` left with the browser's wiring only; `lines.ts` and `owner.ts`'s cryptography deleted in the same change | `pnpm test`, `test:tabs`, `test:signaller` and `test:passkey` pass as before; the login to the link and the link to every box `up`, before and after |
| **(c) The owner's story with a box** | the box's `held` line and its replication; the check | a note written in the page is held by the box and shown by a second tab opened after the first closed; its times; and the rule that no place is special, as checks: tabs of the key with no box running behave as `test:passkey` shows today, a box that keeps the door stopped with `host quit` (so it says it is leaving) hands the door to a tab, and a box started while a tab keeps the door calls in and does not take the door over; the page's checks as before |
| **(d) Out of the machine** | STUN (server-reflexive candidates), `wasi:tls` to an `https:` relay, the clock in words, the carrier in the release's manifest, the README and `public/AGENTS.md`; the README's list beside the flag says, in those words, that a holder of the signaller root can, until links are private, take another place's MAC and read what crosses between places | the clock's words against a loopback relay; an `https:` loopback relay with a made-up certificate reached through `wasi:tls`; the release's build lists the carrier; then by hand, once, by the owner: the page on GitHub Pages and a box on their machine |
| **(e) One place of several boxes** | `--home-router` | three boxes on one machine, one with `--meet`, and a page: every box `up` everywhere |

## 9. What runs where: one implementation of what is ours

The owner, 2026-12-07, after stage (a): "Make sure to minimize the amount of duplicate code
paths. Unless absolutely needed brambled and the browser should be running the same code.." So
everything that is Bramble's own is written once, in Rust, and run in both places; TypeScript is
left only as the glue to what a browser alone offers (the DOM, `RTCPeerConnection`, the clipboard,
WebAuthn). Vectors stay, as the checks that the bytes are the contract; they no longer stand in
for one implementation. Stage (a) gave the door a second implementation for a while (the page's
`door.ts` and `lines.ts` beside `bramble-door`), and 0064 the key (`owner.ts` beside
`bramble-owner`); stage (b2) removes both.

| The same code in both | Different by necessity (why) | Different for now (what would unite it, its size) |
|---|---|---|
| The door's rules and roster (`bramble-door::Door`), the owner lines (`bramble-door`), the owner secret text and the signaller root text, the derivations and admissions (`bramble-owner`, `bramble-membership`): in the carrier now, in the page from stage (b2) | The WebRTC stack: the browser's own `RTCPeerConnection` in a tab, str0m (`bramble-webrtc`) in the carrier, because a tab has no sockets and a box has no browser | The signaller's session and doorbell: the page runs siggy's TypeScript SDK (its own implementation on `@noble`, not the Rust core in WebAssembly), the carrier runs siggy's Rust sans-IO core (`siggy-client`'s `Session`, `siggy-doorbell`) under a driver of ours. To unite: the page runs the Rust core as WebAssembly with the browser's `fetch`, `WebSocket` and `RTCPeerConnection` behind siggy's own transport and peer seams, or siggy publishes its TypeScript SDK as that core. Either is the signaller's work, in the owner's repository: written as an ask, not done here (about the size of siggy's TypeScript driver) |
| The node and its components (already: the page runs the same component bytes) | The relay's transport: the browser's `fetch` and `WebSocket` in a tab, the carrier's own HTTP/1.1 and WebSocket over `wasi:sockets` (and `wasi:tls`) in a box, because a component has no `fetch` | The driver of the session and doorbell in the carrier (`meeting.rs`, about 600 lines) beside siggy's own Rust driver (`siggy-client`'s `driver`, behind its `driver` feature): siggy's is written on tokio (`select!`, timers, `spawn_blocking` for the proof of work, its transports on `tokio-tungstenite` and `reqwest` with `ring`), none of which a WASI 0.2 component has, so the carrier repeats its glue around the same `Session` and `Doorbell` machines. Necessary only while siggy's driver is tokio's: what would let the signaller ship one a component can use is a driver over its own seams with no runtime of its own (an executor-free poll loop, or futures over a small timer and socket trait the embedder fills), its transports behind the seams it already has. The same ask as the TypeScript SDK's, in the owner's repository; the carrier's then shrinks to the sockets |
| | The WebAuthn ceremony for a passkey's PRF output: the browser's alone (a box's is R12's, host code) | |

## 8. The owner's questions

Answered on 2026-12-07: 3, 4, 7 and 8 by the orchestrator at the checkpoint, as written; 1, 2, 5
and 6 by the owner, yes to each as recommended. With them: hard rule 1 names the carrier's
exception in its own place (`AGENTS.md` and the public copy), with what removes it; the README
says in plain words what a holder of the root's file can do until links are private, and that
only a new key takes it back (stage d); nothing of the patch is offered upstream; and where the
flag is described, that the box tells the key's places its LAN address, sealed, to holders of the
root only.

1. **The carrier is a WASI 0.2 component beside the 0.3 node**, until TLS reaches WASI 0.3
   (section 2). Recommended: yes, as an exception to hard rule 1's version written in the rule's
   place, removed when the loop moves.
2. **The box keeps the signaller root in the clear in its directory** (`0600`), written by `ctl
   enter`, so that a box restarted unattended meets its tabs; not taken back but by a new key.
   Recommended: yes. The alternatives: typed at each start, or a locked form (later).
3. **A box is at the door by the tabs' rules**, and so may keep it. Recommended: yes (section 3).
4. **`--meet` off by default; relay and STUN as flags, the public values in the README only.**
   Recommended: yes.
5. **The patched crate carried in this tree under `patches/`** and exported with it.
   Recommended: yes; the alternative is a fork repository of the owner's at a fixed revision.
6. **A box tells the key's places its LAN address** (in sealed candidates), where Chrome hides its
   own behind an mDNS name that a box could not resolve. Recommended: yes; holders of `R` only.
7. **The box's place states no site label** (the unlabelled site), with `--site` later.
   Recommended: yes for R11.
8. **The owner-channel bytes stay the published page's JSON**, made canonical and versioned by
   the channel, rather than a new binary encoding that would part the published page from boxes.
   Recommended: yes.

## 10. Revised (proposed, 2026-12-07): the meeting is a component of the box, by the goal function

Two questions of the owner's, the same day, reshape sections 2, 4, 7 and 9. The first, on being
told that the page would load the shared code beside its door: "But should it not be 'part of
the node'?" The second sets the goal function the design is judged by (now in `AGENTS.md`):
minimal wiring outside the node; minimal host code; a host's functions are Wasm components,
protocols included where possible; app things in app components; practice may be messier, but
this is the aim. Where sections 2 and 9 put WebRTC and the relay's transport in a carrier process
and a host's executor, and where section 4 and stage (e) put the place in a process of its own,
this section replaces them once agreed.

### 10.1 What the host instantiates, and what it gives

**On `brambled`, one composed thing is the box**, as the node already is: the node and its
adapters, discovery (`bramble-mdns`), and with `--meet` three more components composed in:

| Component | What it is | It imports | It exports |
|---|---|---|---|
| `bramble-meeting` | the door's rules and roster, the owner lines, the rooms from the signaller root, the signaller's session and doorbell (siggy's Rust sans-IO core), their one driver, proof of work; its sans-IO core kept as a library for its tests, driven by the component's own small loop | `wasi:http/client` and `bramble:http/websocket` for the relay (section 13; `bramble:meeting/relay` is withdrawn), `bramble:meeting/peers` (peer connections with their three negotiated channels, and the binding of a link's frames to the place's network), `bramble:node/console`-like lines to its box (`id`, `contact`), a clock, random bytes, its own directory (the root's file) | nothing the node needs; it runs |
| `bramble-http-out` (section 13; replaces `bramble-relay-transport`) | the requests and WebSockets of the device it is linked into, carried over the netstack's TCP to the node's layer 7 router as forward-proxy requests; no TLS, no name lookup | `wasi:sockets` (the netstack's), its config (where the node's router listens) | `wasi:http/client`, `bramble:http/websocket` |
| `bramble-peers` | str0m (`bramble-webrtc`) with its UDP sockets, and the frames' binding to an edge port of the box's fabric | `wasi:sockets`, a clock, random bytes, an edge of the fabric (the same seam the node's links use, `wasmnet`'s) | `bramble:meeting/peers` |

The host gives what it already gives: sockets, a clock, random bytes, a directory; it gains the
flag `--meet <relay>` and one more preopened directory (`<dir>/meeting/`, the meeting component's
own state: the signaller root text, written by `ctl enter`). **No carrier, no second process, no
executor in the host.** How the parts connect is said once, in the composition (`bramble-box` and
the `.wac`), as the node's are.

**The signaller root is the meeting component's state, never the node's**: in its own directory,
read by it alone; the node component's disks, journal and console never hold it. 0064's and
section 1's statements about what the node holds stay true as written; what changes is that the
box's directory holds a second component's file (as section 1 already said), read by that
component rather than by a carrier.

**Async imports.** The meeting component calls its imports as it needs them (WASI 0.3's async
functions, which the node already uses on wasmtime 50); its sans-IO core sits behind its own
small loop. Whether the page's kit lets a component await an import served by JavaScript is the
first thing (b1) tries; where it cannot, that one interface falls back to events in and actions
out, and the table says so with the reason.

### 10.2 The page is a simulation of nodes (revised again, 2026-12-07, after the trials)

The first form of this section had the tab host the meeting at its real edge, beside its boxes.
The owner's words overturn it: a **node** is a minimal host, its host components and the box's
own network (its switch, router, segments, replicas and, when it meets, its way out); the
**page** is wasmnet's simulated fabric with n nodes on it, standing in for the minimal hosts and
the wires and for nothing else. Everything is devices of one flat fabric on one engine: in
`brambled` the host's, in a tab the page's. **No component instantiates WebAssembly**: what a node
holds is linked into a composition or started through the fabric's hooks on the host's one
engine (the owner, 2026-12-07; the rule beside the goal function in `AGENTS.md`).

So the meeting runs **inside a node in the tab, as in `brambled`**: a device started through the
hooks by the node that meets (12.2). The page's binding serves that one device what a real host
gives it: `bramble:meeting/peers` by messages to the main thread, which alone has
`RTCPeerConnection`, and the real wall clock (`Network.create`'s `deviceImports`, per device).
Its requests to the relay do not leave it as an import: they go over the fabric to its node's
layer 7 router, whose own outgoing imports the binding serves with the Worker's `fetch` and
`WebSocket` (section 13). The exception shrinks to those two transports, rows of necessity in 10.5. The trial (12.1) ran exactly this with no change
to wasmnet or the kit.

The three objections of the first form are requirements the binding meets: the device's waits
stay on the run's paced virtual clock (slower when the tab is hidden, as every device's); its
wall clock is the real one, by `deviceImports`; and the Worker serves imports whose answers come
from the main thread. What it does not give yet is replay: an answer lands at whatever instant
the paced loop is at, and nothing keeps it, so **a linked run is not replayable past its first
real answer** (as a linked run without `&keep=1` already is), and the page says so where it says
a run replays. Ask 67 (recorded imports) would remove that.

### 10.3 TLS as a component

rustls inside `bramble-http-client`, the client the node's layer 7 router uses in `brambled`
(section 13; it was to be in `bramble-relay-transport`, which is gone), its cryptography from `ring` built for `wasm32-wasip2`
with clang (in the guest: Debian clang 19; on the release runners, the platform's): `aws-lc-rs`
is the heavier C build (R10 stopped at it), and the pure-Rust providers for rustls are young and
not audited. Whether `ring` builds for the target is untried. The roots:
`webpki-roots` (Mozilla's, compiled in) by default, the box's own file of roots as an option. Its
size and whether `ring` builds for the target are measured in (b3). If `ring` does not build, a
pure-Rust provider for rustls is tried next (the road R10 took for str0m), and the record says
which was tried with what error; **only if neither can be a component yet is TLS alone host code
for now**, through `wasi:tls` (wasmtime's, the host's rustls), and the table says what removes it.

### 10.4 No place process

One `brambled` process is one node: its meeting device and home router (12.2), when it meets,
are devices of its own fabric. Several boxes of one LAN are one place behind the meeting node's
home router (12.2), the same drawing as a tab's three nodes; handing the way out to another node
of the place when the meeting node stops is later work (a role of the front's kind, 0030), for
homes and tabs alike. Stage (e) as written in section 7 is dropped.

### 10.5 What runs where

| | The same code in both | Different by necessity | Host code, `brambled` | Host code, the page |
|---|---|---|---|---|
| The door, roster, owner lines, rooms | `bramble-door`, `bramble-meeting` | | 0 | 0 |
| The signaller's session and doorbell, their driver, proof of work | siggy's Rust core in `bramble-meeting` | | 0 | 0 |
| The key's texts, derivations, admissions | `bramble-owner`, `bramble-membership`, through `bramble-meeting` | the WebAuthn ceremony (a browser's) | 0 (`ctl enter` is the owner's tool, not the host) | the ceremony, about 40 |
| Requests and WebSockets to the relay (layer 7 out, section 13) | the meeting imports `wasi:http/client` and `bramble:http/websocket`, served in its image by `bramble-http-out`, which carries them to the node's layer 7 router; the router's rules and journal (`bramble-node`); the exports' code, `bramble-http-exports`, shared by `bramble-http-out` and `bramble-http-client` | what serves the HTTP edge device's two imports (13.4): `bramble-http-client` (HTTP/1.1, WebSocket, TLS) over the fabric's TCP and the router's uplink in `brambled`; the Worker's `fetch` and `WebSocket` in a tab | 0 for the requests (a component); `--roots`' reading of a PEM file into the client's setting, about 25 lines (11.7) | the edge device's two imports served by the binding, to measure in (b1.5) |
| TCP and UDP out (layer 4 out) | `wasi:sockets` from the netstack, in every device | the router's uplink in `brambled` (`router-uplink`, wasmnet `ac5ac23`); **none in a tab**: a browser gives no TCP or UDP, and the page says so | the grant: `--way-out`'s value made a `HostSockets` and given to the router by its name, about 110 lines (11.7); `--stun`'s server added to it, about 30 (11.10) | 0 |
| Peer connections | | str0m in `bramble-peers` (UDP through the uplink, its STUN servers asked through it, a name looked up through the netstack) in `brambled`; the browser's `RTCPeerConnection` (main thread) in a tab: the meeting image's two compositions | the console's words without `--stun`, about 20; the box's own devices' lines on the console, about 7 (11.10) | the leaf calls in `deviceImports` and their messages to the main thread, to measure in (b2) |
| A real answer reaching a paced run | | | the outside waker (wasmnet `ac5ac23`) into the loop's channel, about 30 lines (11.7) | 0: the binding's step loop already serves it |
| The place's ground, its root's file, the meeting device's own disk | `bramble_box::Ground` (draw, text, check) | where they are kept: a box's directory; a tab draws anew at each start | `meet.rs`, `files.rs`' disk specs, `main.rs`, `ctl.rs`: about 150 lines (11.9) | the ground in `web/src/ground.ts` (before this rung) |
| A box's own device that cannot be made | wasmnet's `infra-failed`, journalled on the node | | `OwnDevices` and the stop: about 75 lines; the costs in `host stats`: about 15 (11.9) | 0: not built |
| The frames' binding | the meeting device's port 1: every link's frames enter and leave there, split horizon inside the device (12.2) | | 0 (no edge port) | 0 (no edge port; `edge.ts` deleted) |
| Where the meeting runs | a device started through the hooks by the node that meets, described in `bramble-box` (12.2) | | 0 (the fabric's hooks) | 0 (the fabric's hooks) |
| The meeting's wall clock | | the page's runs keep simulated time from 2026-01-01 | 0 (the box's wall epoch is real) | one function in `deviceImports` |
| The signaller's own driver | | siggy's is tokio's, which no component has: an ask of the signaller (a driver with no runtime of its own) | | |

The fourth and fifth columns are the measure: each stage's hand-back gives their lines.

### 10.6 Stages, again

| Stage | What | Done when |
|---|---|---|
| (a) | as merged | |
| **Record** (2026-12-07, third builder) | this record brought to the layer 4 and layer 7 ways out (12.2a trimmed; section 13), the glossary, `docs/wasmnet-needs.md` | the orchestrator's checkpoint on section 13 |
| **(b1) The meeting device** | `components/bramble-meeting`: its WIT (`peers` imported; the relay through `wasi:http/client` and `bramble:http/websocket`, section 13; port 1 its link side, a sans-IO MAC-learning bridge in the core, 12.2); its core (the door, siggy's core, the key's texts) with tests of two places through siggy's relay core in memory; the trials (done: 12.1) | two places meet in the door's and a pair room and exchange owner lines with no network; no event panics; the same events give the same actions; its image built as a device, and its size; a session's proof of work at 16 and 10 bits as WebAssembly, in wasmtime and in Chromium |
| **(b1.5) The place's way out as devices** | `bramble-box` describes `m<i>` and `h<i>` for the node that meets; `bramble-fabric` starts them through the hooks; the node's two endpoints for its meeting device (`docs/protocol.md`, refused off the system segment, with a test); the node's layer 7 way out (section 13: `bramble-http-out`, the router's forward-proxy side, its rules and lines, the node's two outgoing imports) with the page serving those imports; the page's world loses `gw` and `wan`, and `edge.ts` | the scenarios and the page's checks as before, with the way out inside box 0; a request from a device on the system segment answered through the node's imports, one from the LAN refused |
| **(b2) The page runs it** | box 0 of a tab meets; `deviceImports` serves the meeting's peers and wall clock; `door.ts`, `lines.ts`, `edge.ts`, `signaller.ts`'s meetings and `owner.ts`'s cryptography deleted in the same change | the page's four checks as before; login to link and link to `up`, before and after; the page's host code in lines |
| **(b3) `brambled` runs it** | `bramble-peers` linked into the meeting image and `bramble-http-client` into the HTTP edge device's (13.4), reaching the relay and peers through the box router's uplink (ask 65; until it lands a host extension serving the router's sockets) and the outside waker (ask 66); `--meet`; the root by `ctl enter` into the meeting device's directory; `bramble-carrier` deleted and hard rule 1's exception withdrawn in that commit | a box and a headless page of one key link through a loopback relay with nothing typed but the key, every box `up` both ways, twice; the time from the box's start to `up`; `brambled`'s host code added, in lines |
| (c), (d) | as in section 7 | |

What of stage (b) survives: `bramble-webrtc` (in `bramble-peers`), the carrier's `http.rs` (its
HTTP/1.1 and WebSocket codec, in `bramble-http-out` and `bramble-http-client`), `relay.rs`'s
request building and `meeting.rs`'s driving (in `bramble-meeting`), the patch. The carrier's loop
and its frame hop do not.

## 12. The trials of (b1), and the design they decided (2026-12-07, accepted at the checkpoint)

### 12.1 The trials

One small component, `bramble-trial`, an app importing
`bramble:trial/real { now: func() -> u64; fetch: async func(url: string) -> result<tuple<u16, u32>, string>; ask-main: async func(question: string) -> string }`,
composed with wasmnet's netstack as a device (`node-trial-node.wasm`, 1,451,191 bytes): it prints
the real clock (`now`) and the device's simulated wall clock on every line, fetches twice, asks
once, waits one simulated second, asks again, tries a TCP connection through `wasi:sockets`, and
exits. A second composition, `node-trial-real.wasm`, leaves its `wasi:sockets` to the host. Run
in the guest at this tree's wasmnet pin (`bbb5f7f`). The trial's code stays out of the tree; to
run it again: the component as above (`wit_bindgen::generate!` inline, `wasip3::cli::command::export!`),
the two compositions as `compositions/*.wac` with `"wasi:sockets/types@0.3.0": net[...]` or `...`,
staged for the page as a `WEB_COMPONENTS` key, and the harnesses below.

- **In the page** (a Worker running wasmnet's binding through the kit, headless Chromium; the
  device made with `net.device`, its imports given by `Network.create`'s `deviceImports` for that
  device only; paced by hand, a run to the real time elapsed every 10 ms): **works, with no
  change to wasmnet or the kit.** `fetch` (the Worker's own) answered 200 with 57,369 bytes,
  twice; `ask-main` (a message to the main thread, answered there after a real 300 ms) answered
  twice; the simulated wait of one second; `app-exit status=ok` after 1.68 s real. `now` read
  real milliseconds beside the device's simulated clock (2026-01-01). The answers landed at the
  instants the loop was at (0, 33.2 ms, 344.6 ms, 1,650.6 ms of virtual time), kept nowhere: the
  replay limit of 10.2. Edge ports made at run time (one-port switches linked to free ports of a
  switch 1 s into the run, `setEdge`): a frame put in at one was handed out at the other.
- **Natively** (wasmnet-host; a `HostExtension` serving `bramble:trial/real` with
  `func_wrap_concurrent`, each future completed by an OS thread; the loop paced to real time,
  sleeping until the network's next event):
  - with the thread also waking the loop, which calls `Network::woken_outside` and runs: every
    answer served within 1 ms real; done in 2.30 s;
  - without (`nowake`): each answer waited for the loop's next wake, up to its 1 s cap (with no
    event due, for ever); done in 4.00 s. The host can wake itself only when the I/O is its own
    code: ask 66;
  - `node-trial-real.wasm` does not instantiate: "component imports instance
    `wasi:sockets/types@0.3.0`, but a matching implementation was not found in the linker":
    ask 65;
  - edge ports made between runs (devices and links added, the transmit hook reading a shared
    list): a frame put in at one was seen leaving towards the other.

### 12.2 The place's two outsides, one picture for a tab and a home

A place has two outsides: **the key's shared Internet** (the links to the key's other places,
198.18.0.0/15), reached through the meeting device's links; and **the real network**, reached
through the **uplink of the meeting node's box router** (the owner, 2026-12-07: "host socket -
fabric - router - anything in the fabric"; "if this means the router needs NAT, then it needs
NAT"). No device but that router is given the host's sockets.

```text
 the real network (host sockets)                 the key's shared Internet (the links)
   │ the uplink: in brambled the host's sockets;    │ WebRTC data channels: str0m in brambled
   │ in a tab none: layer 7 instead (section 13)    │ (its UDP through the uplink), the
   │                                                │ browser's own in a tab
 r0 / rA  box router of the node that meets      m0 / mA  meeting device, port 1 = every link
   │ default route: the uplink; its egress rule:    │       (split horizon inside it)
   │ only the meeting device, by default            │
   │                                              h0 / hA  home router: outer 198.18.x.y,
   │                                                │      LAN 10.0.0.254, UDP 6081 forwarded
   │                                                │      to the meeting node's router
 LAN 10.0.0.0/24 ───────────────────────────────────┘
   box 0 / box A (meets: starts m and h through the hooks; its router holds the uplink)
   box 1, box 2 / box B, box C: the key's Internet through h
```

- **Addresses.** The box router holds the real network's side (natively the host's addresses,
  through its sockets; in a tab whatever the browser reaches). `h<i>` holds the place's outer
  address on the key's shared Internet and `10.0.0.254` on the LAN. `m<i>` holds an address on
  its node's system segment (port 0) and none on port 1, a bridge port.
- **In a home** each `brambled` process could give its own router an uplink; by default only the
  meeting node's router has one, so the drawing is a tab's.

Every link's frames enter and leave at `m<i>` port 1; inside the device a frame from one link
goes only to port 1, and a frame from port 1 goes to the link its destination MAC was learned on,
or to every link: split horizon by construction, no edge port in either host. The place's other
nodes take `h<i>` as their gateway: they reach other places through its translation and are not
reachable themselves, as a tab's boxes 1 and 2 are today. One place, one site, one way in:
decision 0062's rules hold as they are. **Pulling the meeting node's plug cuts the place off
from the others until it is back**; the page says so and shows it. Handing the way out to another
node of the place is later work, for homes and tabs alike. In the page, the outer `gw` and `wan`
devices and `edge.ts` go.

The node and its meeting device talk over the fabric, on the box's system segment: two endpoints
of the node's, giving the node's contact and taking a `contact <text>`, refused from anywhere but
the box's own devices (`docs/protocol.md`, stage b1.5). The host carries no line between them.

### 12.2a The router's uplink: layer 4 out (asks 65 and 66 of wasmnet)

wasmnet's router (at `bbb5f7f`) is a stepped device with packet-level NAT44 and no TCP stack, so
it cannot end a TCP flow by itself. The plan, accepted on 2026-12-07:

- **A new image, `router-uplink`**: the unchanged router component composed with a new
  component, `uplink`, behind a port of a new kind (`port<N>.uplink = component`): frames routed
  out of that port go to the uplink inside the device, and the uplink's frames come back in by
  it. The plain `router` image is not changed: a network whose routers have no uplink is byte for
  byte and step for step what it is today (the tree's scenarios replay unchanged, which the patch
  shows), and the plain router refuses the new key.
- **The uplink**: smoltcp, as the netstack uses it, with a driver task (the netstack's wake
  rules). **TCP, transparently** (the owner: anything in the fabric, host or app, a stock `curl`
  on a laptop included, opens an ordinary socket to a real address): the uplink accepts a flow
  routed to it for any destination (smoltcp's interface told to accept any address, its listening
  sockets made per new flow's destination as a SYN arrives) and opens a host TCP socket to that
  original destination and port, carrying bytes both ways with back-pressure (smoltcp's window).
  The transparent accept (the earlier ask 68) is the uplink's own, not a public feature of the
  netstack. **Names**: the uplink answers DNS on the router's address as a home router does:
  names outside the mesh's own resolved with the host's lookup, A and AAAA only, a short cache;
  the node's own stub keeps answering `.local` and the mesh's names, and forwards what is not its
  own to the router. UDP: one host socket per inside flow,
  endpoint-independent mapping and filtering (what ICE needs), an idle timeout; STUN Binding
  requests to its inside address answered with the host socket's own address, so `str0m` finds a
  candidate without an outside STUN server. No ICMP out; nothing unsolicited in but to a mapped
  flow. Egress: an allow-list the node writes through the router's commands, empty by default;
  the meeting device to the relay, a STUN server and its peers is the rung's default; the policy
  is S9's.
- **The host's part**: wasmnet's native host grants `wasi:sockets` (p3) to devices of that image
  alone, by name, with an allow-list; the deterministic linker keeps refusing them to every other
  device; and the outside waker (ask 66) wakes the paced loop when a socket answers. Until the
  uplink lands, `brambled` may serve the router's sockets from a host extension: host code for
  now, named in 10.5.
- **In a tab there is no layer 4 way out** (decided 2026-12-07, after the second builder's
  checkpoint 4; it replaces this section's first form, a proxying uplink in the tab). A browser
  gives a page no TCP and no UDP, so a tab's routers have no uplink and the page says so where it
  shows the way out. What a tab can reach outside is what a browser offers: HTTP and WebSocket,
  which are layer 7's way out (section 13), and peer connections, which stay the browser's.
  `bramble-relay-transport` and its two behaviours are withdrawn with it.
- **Replay**: real input enters only through the uplink's sockets (in `brambled`), the node's
  layer 7 imports (in a tab) and, in a tab, the meeting's peers; ask 67 narrows to recording
  those.

**Where it stands (2026-12-07, third builder).** Ask 65 is being built in wasmnet by another pair,
in the shape above but for the tab; the transparent accept (once ask 68) is inside the uplink and
is not asked of the netstack. Ask 66 is in a pull request on wasmnet, landed by the orchestrator;
this tree's pin moves when both are in. Nothing of this rung patches wasmnet.

**Ask 66, the outside waker, written and tried.** A patch against wasmnet at `bbb5f7f` (one
commit: `Network::set_outside_waker`; every actor's wake flag also wakes the embedder's waker; a
unit test that a wake from another thread reaches it), with this tree pinned to it locally (every
wasmnet crate, `.cargo/config.toml`, not committed): the native trial of 12.1 in a third mode,
the loop woken only by that waker: `wasmnet-core`'s tests 11 passed, its clippy clean; the trial
ended in 1.30 s (`hook`), against 4.00 s (`nowake`) and 2.30 s (`wake`, the extension waking the
loop itself). (The trial's own loopback responder answers before reading a whole request, so its
`fetch` sometimes saw a reset: the harness's, not wasmnet's.)

### 12.3 Through the hooks or linked

| Component | How it runs | Why |
|---|---|---|
| `bramble-meeting` | a device of its own, started through the fabric's hooks by the node that meets (a `bramble-box` key that `--meet` sets in `brambled` and the page sets for box 0), as the front is | optional and coming and going: not the node's fixed core |
| `bramble-http-out` | linked into the meeting image's own composition, the same bytes in both hosts (an image is a composition, as every app's is with the netstack) | an adapter of the device that makes requests: it turns `wasi:http` calls into a standard protocol (a forward-proxy request) to the node's layer 7 router, so the boundary it crosses is HTTP, not a protocol of ours |
| `bramble-http-client` | linked into the HTTP edge device's image in `brambled` (13.4), serving its two imports; in the page the same image without it, those imports served by the binding | the node's means of making a real request, by necessity different per host; the box's real way out for HTTP, started only on a box that has one |
| `bramble-peers` | linked into the meeting image's own composition in `brambled`; in the page the same image without it, its interface served by `deviceImports` | the meeting's peer connections, living and dying with it; a device boundary would make its typed calls a network protocol of our own, and in the page it has no device form |

### 12.4 What the hook path lacks (written down, not built)

- **Naming and checking in a release.** `bramble-meeting` is an image name; `bramble-box` maps it
  to `node-bramble-meeting.wasm` in the components directory, and the resolver already checks
  every catalog file against the release's manifest (decision 0066), as for `router.wasm` and the
  front. Images from the mesh's store, later, are named by content hash, which is their check: the
  manifest's rule stays "the node's core and the release's own images", and does not close that
  door.
- **The page translates components when it is built** (the kit's transpiler), so a device started
  through the hooks in a tab must be known at build time: the meeting image is staged and
  translated as `bramble-front` is. An image fetched from the store at run time in a tab needs
  the transpiler in the browser, or a binding that instantiates a component without translating
  it first: an ask of the kit or wasmnet, later.

## 13. Two levels out, both first class: layer 4 and layer 7 (2026-12-07, third builder; checkpoint)

The owner, 2026-12-07: "aside from TCP/UDP ... treat L7 (HTTP) separately. It could also be a way
to get things out to FETCH in the browser. And it would allow components to just implement
wasi:http instead of socket", and later the same day: "we do want to treat L3/4 and L7 as first
class citizens wherever possible." The second builder's checkpoint 4 put the layer 7 way out in
this shape and the orchestrator accepted it; this section writes it down with its other
direction, and replaces `bramble-relay-transport` and the tab's proxying uplink (12.2a).

### 13.1 The two levels side by side

| | Layer 3 and 4 | Layer 7 |
|---|---|---|
| A component's interface, out | `wasi:sockets` 0.3, from the netstack it is composed with | `wasi:http/client` 0.3 (`send`); for long connections `bramble:http/websocket` (13.2) |
| A component's interface, in | `wasi:sockets` listeners (every replica today) | the component exports `wasi:http/handler` 0.3 (13.3) |
| The box's edge, out | the router's uplink (12.2a, ask 65): host TCP and UDP sockets, DNS, STUN | the node's layer 7 router: a forward proxy for the box's own devices, through the HTTP edge device (13.4), which makes the real request through its two imports |
| The box's edge, in | the router's forwards and the entry tunnel (0019); the front (0030) | the layer 7 router (0015), by `Host`; the front passes visitors to it (0030) |
| Its rules | the uplink's egress allow-list, by inside address, destination and port, written by the node through the router's commands; empty by default (S9 decides the policy) | the node's allow-list, by requesting device, scheme, host and port, path prefix; empty by default but for 13.5's one rule (S9 decides the policy) |
| What it journals | the router's counters; the uplink's flows (ask 65's to say) | the node's lines, 13.5 |
| `brambled` | the uplink holds the host's sockets | `bramble-http-client` in the HTTP edge device, over the fabric's TCP and so through the uplink |
| A tab | **none**: a browser gives a page no TCP or UDP; the page says so | the Worker's `fetch` and `WebSocket`, serving the HTTP edge device's two imports |

So on `brambled` layer 7 rides on layer 4 (the node's client opens TCP through the uplink) and a
request passes both rule sets; in a tab layer 7 is the only way out. Neither level is a
workaround for the other: a component that wants HTTP imports `wasi:http` and no socket, and is
the same bytes on both hosts; a component that wants TCP or UDP imports sockets and runs where a
host has an uplink.

### 13.2 Out: the interfaces a requesting component imports

- **`wasi:http/client`** of `wasi:http@0.3.0`, as `wasip3` 0.8 and wasmtime 50 have it:
  `send: async func(request) -> result<response, error-code>`. Ordinary requests: the signaller's
  Info, Send, Ring and Admit. A refusal by the box's rules is an answer, `403`, with the reason in
  a `bramble-refused` header, so a component tells "the relay said no" from "the box said no".
  The node strips `bramble-refused` from every answer it passes back from outside, so the header
  can only be the box's own and a real answer cannot forge a refusal (tested with the out side).
- **`bramble:http/websocket`**, ours, because WASI has no WebSocket interface and a `wasi:http`
  response cannot carry a switch of protocols. Its shape, for the checkpoint:

  ```wit
  package bramble:http@0.1.0;

  interface websocket {
      use wasi:http/types@0.3.0.{error-code};

      variant message { text(string), binary(list<u8>) }

      variant open-error {
          /// The server answered the upgrade with this status and did not switch.
          refused(u16),
          /// The box's rules do not let this device open it (13.5).
          forbidden(string),
          /// It did not reach a server, or broke on the way: as `wasi:http`'s.
          failed(error-code),
      }

      resource connection {
          /// The subprotocol the server chose, if any.
          protocol: func() -> option<string>;
          send: async func(message: message) -> result<_, error-code>;
          /// The next message, whole; none once the connection has closed.
          receive: async func() -> option<message>;
          /// The close code and reason, once closed by either end.
          closed: func() -> option<tuple<u16, string>>;
          close: async func(code: u16, reason: string);
      }

      /// `ws:` or `wss:`; headers and subprotocols as the opening handshake carries them.
      open: async func(url: string, headers: list<tuple<string, list<u8>>>,
                       subprotocols: list<string>) -> result<connection, open-error>;
  }
  ```

  Incoming messages come by `receive`, not a `stream<message>`: the page's kit served async
  functions from JavaScript in the trial (12.1); streams of records across that boundary are
  untried, and a pull keeps the back-pressure where the requester is. The signaller's Connect and
  Listen use it; the signaller is not changed: a browser already reaches it with these two calls.
- **`bramble-http-out`**, the adapter linked into the requesting device's image (as `spikes/script`
  links its `http` and `wasi02`): it exports the two interfaces and imports the netstack's
  sockets. Each request goes over TCP to the node's layer 7 router as a standard forward-proxy
  request (RFC 9112's absolute form, `GET http://relay.example/info HTTP/1.1`, also for an
  `https:` URL: the scheme says what the node is to speak outside); a WebSocket as an absolute-form
  `GET` with `Upgrade: websocket`, after which the adapter and the node speak RFC 6455's frames on
  that connection. The adapter does no TLS and no name lookup; its one setting is where the
  node's router listens for its own devices (the device's config, from `bramble-box`). It is the
  same bytes in both hosts, and holds no fallback.
- **TLS ends at the box's HTTP edge device.** Between the requesting device and that device (through the node) the request is
  in the clear, on the box's system segment, between devices of one box: in `brambled` inside one
  process's memory, in a tab inside the page's. Whoever can read that segment (the host itself, a
  capture of a scenario) reads the request, its headers (the signaller's request proofs) and its
  body (the signaller's envelopes are sealed end to end, 5). It is the same trust a process gives
  its own TLS library's buffers; it is not the same as a component that holds its own TLS, and
  this record says so here and in 10.5.

### 13.3 In: a component that exports `wasi:http/handler`

Today every replica listens on the netstack's sockets and speaks HTTP/1.1 itself (Pages, the
noticeboard), and the layer 7 router reaches it over the app segment. The first-class form: an
app or host component **exports `wasi:http/handler`** and imports no socket; its image links an
adapter, `bramble-http-in`, that listens on the netstack's TCP and hands each request to
`handler.handle`, so the layer 7 router reaches it as it reaches any replica, unchanged, and
replicas that listen themselves keep working. `spikes/script` shows the form for `wasi:http`
0.2: its `http` adapter reads requests from the netstack's sockets and calls codelib's engine's
`incoming-handler`, and the engine imports no socket (decision 0042). `wasi:http` 0.3 says a
`client.send` import may be linked straight to a `handler.handle` export: a composition may join a
requester to a server inside one image with no network between, and the device boundary (where
the rules and the journal are) is then not crossed; between devices the node is always crossed.
Not built in R11; proposed as a rung (13.7).

### 13.4 The edge on each host

The node's **layer 7 router is the box's one HTTP edge, both ways** (0015's router gains an out
side). Out:

- It listens for its own devices on its system address, port `3128`, with the conditions of the
  node's two endpoints for the meeting device (12.2; `docs/protocol.md`): from the box's own
  system segment only, refused from the LAN and from other places by the box's router, shown by a
  test; unsigned, as R6's rule allows for a box's own devices.
- It takes one absolute-form request per connection, applies 13.5's rules, strips any
  `bramble-refused` from what comes back, and forwards an allowed request, still in absolute
  form, to the box's **HTTP edge device** (below), or answers `502` itself when the box has none.
  The answer goes back as it comes; a WebSocket's messages are relayed both ways one at a time,
  each read only once the last is written.
- **Bounds**, from the signaller's own (its largest request body is 49,235 bytes: an envelope of
  49,152 bytes of ciphertext and its header; its largest WebSocket message the same envelope):

  | what | bound | past it |
  |---|---|---|
  | requests out at once, WebSockets included | 16 | `503`, closed |
  | a request head (absolute form) | 8 KiB, 64 fields | `400`, closed |
  | a request's body, framed by `Content-Length` | 64 KiB | `413` before it is read |
  | an answer's head | 8 KiB, 64 fields | `502` |
  | an answer's body | 1 MiB, read whole before it is passed back | `502`; the outside request dropped |
  | a WebSocket message, either way | 64 KiB | the WebSocket closed both ways with `1009` |
  | a request head from its first byte; an answer from the request's end | 10 s; 30 s | `408`; `504` |
  | a WebSocket with nothing either way (the doorbell's keepalive is to be checked against it in (b1.5)) | 120 s | closed both ways with `1001` |

  The answer is read whole because the meeting's answers are small and a whole answer is what the
  page's `fetch` gives most simply; an app's needs (streamed answers, larger bodies) come with the
  two-levels ladder (V2), not here.
- **The HTTP edge device** (`x<i>`, image `bramble-http-edge`; decided 2026-12-07 on the
  orchestrator's first point, against the first form, which plugged the client into the node).
  A device on the box's system segment, started through the fabric's hooks only on a box that has
  a way out (today: the node that meets), as the meeting device is. Its image is a forward proxy
  of ours over the netstack's TCP that takes the node's absolute-form requests and makes each
  through `wasi:http/client` and `bramble:http/websocket`, the same bytes on every host; only what
  serves those two imports differs. In `brambled` `bramble-http-client` is plugged into them in
  the image's composition: HTTP/1.1 and WebSocket over the netstack's TCP (the carrier's `http.rs`,
  promoted), TLS by rustls with a provider that builds for `wasm32-wasip2` (10.3) and Mozilla's
  roots compiled in (`webpki-roots`), names through the netstack's lookup (the node's stub, then
  the uplink's DNS, 12.2a); it leaves through the router's uplink, so until ask 65 lands `brambled`
  serves the router's sockets from a host extension (host code for now, 10.5). In a tab the page's
  binding serves the two imports with the Worker's `fetch` and `WebSocket` (`deviceImports` for
  that device, as the meeting's `peers`); if the kit cannot serve `wasi:http` 0.3's resources from
  JavaScript, the tab's image plugs a small component that implements `wasi:http/client` over a
  whole-body call the binding serves (tried first in (b1.5)).
  **Why a device and not a plug into the node**: the node's bytes are then the same on every host
  with no plug and carry no TLS stack on a box with no way out (the owner's rule: only the fixed
  core is linked, what is optional starts through the hooks); HTTP between the node and the edge
  is ordinary forward-proxy HTTP, not a protocol of ours; and a box with no way out (a scenario's,
  or a `brambled` box that does not meet) starts nothing and answers `502` itself. Its cost: one
  more hop on the system segment and one more device per box that has a way out. It holds less
  host-specific wiring than the plug, which needed two node images. The node keeps the rules,
  the lines and the bounds; the edge device holds none of its own.
- **A scenario** (wasmnet, deterministic): no box has a way out, so none starts an edge device and
  a request out is answered `502` by the node. Scenarios replay unchanged.

### 13.5 Its rules and its lines

- **Rules.** An allow-list the node holds, each entry a requesting device (by its system address),
  a scheme, a host and port, and a path prefix. Empty by default: every request out is refused
  `403` with `bramble-refused: not allowed`. R11's one rule, written by the node when it starts its
  meeting device: that device to the relay `--meet` names (scheme, host, port; every path). The
  policy beyond that (who writes the list, by what desired state) is S9's; the hook is this list.
- **Lines.** One per request out, on the node's journal: `http-out <device> <method>
  <scheme>://<host>:<port> status=<n> bytes=<in>/<out> ms=<n>`, and `http-out <device> refused
  <scheme>://<host>:<port> reason=<words>`; for a WebSocket `ws-out <device> open
  <scheme>://<host>:<port> status=<n>` and `ws-out <device> closed code=<n> messages=<in>/<out>`.
  No path, no query, no header, no body: the signaller's paths carry room identifiers, its headers
  request proofs.

### 13.6 What belongs to wasmnet, and what to Bramble

Bramble's: the interfaces' use, `bramble:http/websocket`, both adapters, the node's out side, its
rules and lines, the HTTP edge device's image, `bramble-http-client`. wasmnet's, written as an ask and not patched here
(`docs/wasmnet-needs.md`, 69): **a page's layer 7 edge as a named thing of the binding** rather
than per-device glue in every embedder: `Network.create`'s option naming which devices' imports of
`wasi:http/client` and a WebSocket interface the binding serves with the Worker's `fetch` and
`WebSocket`, with a hook to refuse, the answers kept as inputs when ask 67 lands. Natively wasmnet
needs nothing new for layer 7: the client is a component over the uplink. A native `wasi:http`
granted by the host to a device (wasmtime's own) is what this design does not use: it would be a
second way out beside the router's, which the owner ruled out ("host socket - fabric - router").

### 13.7 What R11 builds, and what becomes rungs

R11 builds the out direction only, for its meeting: `bramble:http/websocket`, `bramble-http-out`,
the node's out side with 13.5's one rule and its lines, the HTTP edge device (`bramble-http-edge`) with the page's serving (b1.5),
and `bramble-http-client` in its image (b3). Proposed to the plan, not built here:

- **Layer 7 in**: an app or host component that exports `wasi:http/handler`, `bramble-http-in`, a
  replica of it served by the layer 7 router; the first app moved to it as the example.
- **Layer 7 rules** under S9: who writes the allow-list, from the owner's signed desired state;
  what a refused request journals for the owner to read.
- **Layer 7 out for apps**: an app replica that imports `wasi:http/client` (an app script's own
  `fetch`, which decision 0046 left reaching nothing), through the same adapter and edge.
- **A tab's layer 7 edge in wasmnet** (ask 69), and the page moved onto it.

## 11. Handover, 2026-12-07 (the first builder of R11 stops here)

**Committed on `r11-a-tab-and-a-box` and passing.** Stage (a) (accepted; the orchestrator's merge
run was under way:
`bramble-owner`'s signaller root text, `bramble-door` with the owner lines and the `Door`, the
page's `lines.ts` and `test/door.mjs`), this record, the goal function in `AGENTS.md`, and stage
(b1)'s first piece: `crates/bramble-webrtc` (str0m with the three negotiated channels; its test
opens all three between two peers in memory and carries a message on each), `patches/str0m-rust-crypto`
with `[patch.crates-io]`, and `components/bramble-meeting`'s library core: `Place` (the door and
its meetings; `Event` in, `Action` out), `session.rs` (siggy's session and doorbell driven by
actions, cut from the carrier's driver), `relay.rs` (requests, answers, refusals, the clock's
offset). It builds and passes clippy, native and for `wasm32-wasip2`, and its docs build. **It has
no tests yet**, and it has run against nothing: it is untried code.

**In the working tree, not committed (held, as the orchestrator asked).**
`components/bramble-carrier` (not a workspace member any more): the WASI 0.2 command of the first
shape (section 2). It built for `wasm32-wasip2` with siggy's Rust client and str0m, three dead
code warnings left. Its parts are the sources for the new components: `wasi.rs` (UDP, TCP,
stdin through `wasip2`) and `http.rs` (HTTP/1.1 and WebSocket codec, with tests) for
`bramble-relay-transport`; its loop for nothing. Delete it in (b3).

**The trials of section 10, so far.** Edge ports: wasmnet's page binding takes several edges by
its API (`Network.setEdge` per port, `EdgeFrame` naming its port, its own `edge` scenario with
two), read from its source at `bbb5f7f`; not run. The native host (`wasmnet-host`): not looked
at. A component awaiting an import served by JavaScript in the page's kit: not tried. Neither the
component's size nor the proof of work's time is measured.

**The next three steps.**
1. Tests of `bramble-meeting`'s core: two `Place`s through siggy's relay core in memory
   (`siggy-relay-core` at the pinned revision as a dev-dependency; its `tests/` show how to drive
   it), each `Action` done by a small test host (requests and sockets to the in-memory relay,
   peer connections by `bramble-webrtc` in memory as its test does); laws: two places meet in the
   door's room and in a pair room and exchange lines; no event panics; the same events give the
   same actions. Fix what they find in `session.rs`.
2. The component: `bramble:meeting` WIT with the relay and peers imported (section 10.1), its
   small loop over the core, built by `xtask` (`[package.metadata.component]`); then the two
   trials: an import awaited from JavaScript through the page's kit, and edge ports (one per link,
   split horizon) in the page binding and in `wasmnet-host`. Measure the component's size and the
   proof of work at 16 and 10 bits as wasm.
3. (b2) the page as its first host, per section 10.6.

**The guest** (a scratch folder of its own): `src/` is the tree as last unpacked (from `src4.tar`, with
`target/` built: components, the page, `brambled`, the relay at `web/vendor/siggy-target`);
`stage.sh` (unpack `src.tar`, build components and the page, `box.mjs`, `owner.mjs`), `checks.sh`
(`relay`, `signaller`, `passkey`, `plain`, `test`, `tabs`; the loopback relay on port 47903),
`a.sh` and `a2.sh` (stage (a)'s checks), `b.sh` (the carrier), `b1.sh` (`bramble-meeting` and
`bramble-webrtc`: build, tests, clippy native and wasm, fmt, docs), `head.sh` (the committed head from a `git archive` in `src5/`, locked: tests, clippy, fmt; passed at `f8ff802`); a new tree goes in as a tar of
`git ls-files -co --exclude-standard` written to `src<N>.tar` there and unpacked by the
script; summaries in `summary-*.txt`, logs in `logs/`. The tester's own scripts are the `t-*.sh`
there.

### 11.2 Handover of the second builder (2026-12-07)

**Committed on `r11-b`** (from `r11-a-tab-and-a-box`, `origin/main` merged): the port fix of
`brambled`'s checks (`free_port`: ports below every ephemeral range, each reserved by a TCP
listener on the same number; five guest runs of `cargo test -p brambled -- --test-threads 8`,
26 passed each); this record's sections 10.2, 10.4, 10.5, 10.6 and 12; the glossary (Node, Page,
Meeting device, Way out, Uplink); the no-engine rule beside the goal function in both
`AGENTS.md`; wasmnet asks 65 to 67.

**Accepted at three checkpoints and not yet built**: the meeting as a device through the hooks
(12.3); the place's two outsides (12.2); the router's uplink with transparent TCP, DNS, UDP and
STUN (12.2a); the tab's proxying uplink; and the node's two endpoints for its meeting device. The
endpoints carry conditions to write into `docs/protocol.md`: the system segment only, refused by
the box's router from the LAN and from other places, shown by a test; no power beyond `contact`
and the node's contact line; R6's rule, callable by the box's own devices and unsigned.

**Ask 66's patch is written**: one commit on a scratch clone of wasmnet at `bbb5f7f`
(`crates/wasmnet-core/src/exec.rs`, `network.rs`), tried with this tree pinned locally. The pin
patches every wasmnet crate in `.cargo/config.toml`; pinning only `wasmnet-core` fails with two
copies of `wasmnet-wire`. The orchestrator lands it in wasmnet; then the pin moves.

**The next steps, in the accepted order.**
1. (b1), the meeting core's tests: two `Place`s through siggy's `siggy-relay-core` in memory, at
   the pinned revision. The relay is
   `Relay::new(Config::default(), vec![Box::new(PkScheme)], Policy::default(), StaticChannelKey::new(..), clock, publisher, NoLimits).with_doorbell(..)`.
   A test host maps each `Action::Request` and `OpenSocket` through
   `siggy_binding::wspost::{parse_path, decode_auth, connect_auth}` to `connect`, `send`,
   `listen` and `ring`, delivers publications to the subscribed sockets, and answers peers with
   fake SDP, opening the three channels once both ends have both descriptions, as siggy's own
   `testkit.rs` does. Laws: two places meet in the door's room and in a pair room and exchange
   owner lines; no event panics; the same events give the same actions.
   Then the meeting's WIT: `bramble:meeting/peers` imported; the relay reached through the
   fabric's sockets, so no relay import; `BindFrames` replaced by port 1's bridge, a sans-IO
   MAC-learning `Bridge` in the core. Then its image, its size, and the proof of work at 16 and 10
   bits.
2. The uplink patches against wasmnet (ask 65): first the router's port kind and the `uplink`
   component with TCP and DNS, with the `uplink_reaches_loopback` trial; then UDP and the STUN
   answer; then the page binding's serving. The plain router's image is hashed before and after.
3. (b1.5), (b2) and (b3), as in 10.6.

**The trial's code** is not in the tree, as agreed. It is described in 12.1. The guest's
The guest's scratch tree holds it uncommitted: `components/bramble-trial`, `compositions/trial-*.wac`,
`crates/brambled/examples/trial.rs` and `web/trial/`. It is run by `trial.sh` there (`build`,
`page`, `native`) and by `wake.sh` (ask 66, with the local pin; `again` keeps the
unpacked wasmnet). A fresh tar of this branch leaves it out.


### 11.3 Handover of the third builder (2026-12-07)

**Committed on `r11-c`** (from `r11-b`'s `3fa01f0`, `main` merged): the record stage (section 13,
12.2a trimmed, 10.1 to 10.6 and 12.3 brought to it, the glossary, `docs/wasmnet-needs.md` asks 65
to 69), accepted by the orchestrator, with its two corrections (a refusal no answer can forge;
the out side's bounds); and the first half of (b1):

- **The meeting core's tests** (`components/bramble-meeting/tests/`). A test host runs siggy's
  own relay core in memory at the pinned revision (with its doorbell; `Relay::new(...)
  .with_doorbell(DoorbellConfig::default())`), maps each request and socket through
  `siggy_binding::wspost` as siggy's standalone host does, publishes to the sockets on each
  channel, ends sockets at their expiry, and fakes peer connections (descriptions that name their
  end, a candidate, the three channels opened once both ends have both descriptions). Laws, each
  passing natively and as wasm in wasmtime: three places of one key, each 7 s after the last, meet
  in the door's room and in a pair room, each linked to each (the first `Kept` twice, the others
  `Called` and `Pair`), owner lines both ways, the keeper's contact given to the two that called
  in (the third was linked 243 ms of virtual time after its start, the relay 20 ms away); a frame
  from one place's port crosses both links and leaves the other two ports, and no place relays a
  frame link to link; a place that stops is closed at the others, which keep their own link; the
  same seeds and events give the same actions; no event panics (proptest, 64 cases); places meet
  through a relay that asks 10 bits of proof of work for every Connect and Send.
- **The place's randomness is its host's**: `Config::random` (32 bytes; SHA-256 in counter
  mode), from which the door's seed, the capability nonce, the doorbell's seed and every request's
  nonce (through siggy's `request::build`) are drawn. **One exception, siggy's**: its session
  draws its ephemeral keys from the system (`siggy-e2e`'s `OsRng`), so the sealed envelopes and
  the request proofs over them differ from run to run; the determinism law compares everything
  else. Ask of the signaller (with 10.5's driver ask): a session that takes its random bytes from
  its caller. Until then a meeting's bytes cannot be replayed, whatever ask 67 gives.
- **Port 1's bridge**, sans-IO in the core (`bridge::Bridge`): learning by source MAC on links,
  split horizon by construction (`from_link` answers only whether the frame goes to the port),
  ageing at 300 s, at most 1,024 MACs, a closed link forgotten; its laws in `tests/bridge.rs`.
  `Action::BindFrames` is gone; frames are `Event::PortFrame`, `Action::PortFrame` and the frames
  channel's messages.
- **The WIT, parsed** (`wasm-tools component wit`, with `wasi:http` 0.3.0 and its deps from the
  `wasip3` 0.8.0 crate, the tree's `wasi:keyvalue` and `wasi:config`, wasmnet's `link`):
  `wit/http/websocket.wit` (`bramble:http/websocket@0.1.0`, section 13.2) and
  `components/bramble-meeting/wit/meeting.wit` (`bramble:meeting/peers`, a pull of events per
  peer as the WebSocket's `receive`; the world `meeting`). Port 1 is the meeting's own: its world
  imports the netstack's `wasmnet:link/device` and exports the same interface, passing port 0
  through and taking port 1 (a world may import and export one interface, as `wasi:http`'s
  middleware does). Its root is in its own disk (`wasi:keyvalue`, key `signaller-root`), never
  the node's.
- **Measures**, one solution of siggy's proof of work over 64 request proofs (a Ryzen 9 5900X in
  the guest, release builds): natively 0.05 ms mean (0.18 ms most) at 10 bits and 2.51 ms
  (11.34 ms) at 16 bits; as wasm in wasmtime 50, 0.21 ms (0.72 ms) and 10.16 ms (45.51 ms).
  **Not yet measured: in Chromium** (needs the component staged for the page) and the image's
  size (not built yet).

**Found, for the next steps.**

1. **A device's host gives no `wasi:http/types`.** `wasi:http/client.send` takes a `request` of
   `wasi:http/types`, whose resources someone must implement: neither wasmnet's device linker nor
   the page serves them. So `bramble-http-out` exports `wasi:http/types` too (an in-memory
   implementation of fields, requests, responses and their bodies, whole, as `spikes/script`'s
   `wasi02` does for `wasi:http` 0.2), and so does whatever serves the node's own imports. Size it
   before writing: the 0.3 `types` interface is larger than 0.2's (bodies are a `stream<u8>` and a
   trailers `future`).
2. **Fuel in a tab.** A 16-bit solution is about 10 ms of CPU as wasm, most 45 ms. In a tab the
   meeting is a device inside the run's paced loop with a budget per instant: check in (b1.5)
   whether a solution fits it, or whether the meeting's device needs its own budget; the
   published relay's difficulty is what decides.
3. **The orchestrator's first point** (13.4): decided, written in 13.4: the HTTP client is in an
   edge device (`x<i>`, `bramble-http-edge`) started through the hooks on a box with a way out,
   not plugged into the node. (b1.5) builds it: its image (a forward proxy over the netstack, the
   same bytes on both hosts), `bramble-box`'s description, the node forwarding to it.

**The next steps, in order.**

1. The meeting component (`components/bramble-meeting`, `[package.metadata.component]`, a
   `src/component.rs` beside the core as `bramble-node` has): `wit_bindgen::generate!` on
   `wit/meeting.wit` with `wasip3`'s `with` for `wasi:http` and the clocks; its loop: read the
   root from the disk, `Place::new` with 32 bytes of `wasi:random`, then await together the
   place's deadline, each open request, each WebSocket's `receive`, each peer's `next` and port 1's
   frames, and do each action; the device export passing port 0 to the netstack. Its `.wac`
   (`compositions/bramble-meeting.wac`: netstack, `bramble-http-out`, the meeting; `peers` left
   to the host). Build it with `xtask` and give its size.
2. `bramble-http-out` (`components/bramble-http-out`): the two exports and `wasi:http/types`
   (finding 1), HTTP/1.1 in absolute form and RFC 6455's client framing over the netstack's TCP
   (the carrier's `http.rs`, in the first builder's guest scratch tree, uncommitted, has
   both codecs with tests), its one config key.
3. The proof of work in Chromium: the meeting's image staged for the page (`WEB_COMPONENTS`, as
   the trial of 12.1 was) and a measure page beside the trial's harness, or a tiny component
   exporting one `measure(bits)` translated by the kit.
4. Then (b1.5) as in 10.6, starting with the orchestrator's first point.

### 11.4 The second half of (b1), as built (fourth builder, 2026-12-07)

**Built** (branch `r11-d`, from `r11-c`'s `0c2118f`):

- **`bramble-http-out`** (`components/bramble-http-out`): exports `wasi:http/types` and
  `wasi:http/client` 0.3.0 and `bramble:http/websocket`; imports `wasi:sockets` (the netstack's,
  in the image), the monotonic clock, `wasi:random` (WebSocket keys and masks) and `wasi:config`
  for its one setting, `app.bramble-http-out.proxy` (`address:port`; the netstack refuses keys it
  does not know, so a device's own settings live under `app.<name>.`). Each request goes on a
  connection of its own as `METHOD scheme://authority/path HTTP/1.1` with `Host` and
  `Connection: close`; a WebSocket as `GET https://authority/path` (its `ws:`/`wss:` URL in the
  `http:`/`https:` form RFC 6455 gives it) with `Upgrade: websocket`, its `101` checked
  (`Sec-WebSocket-Accept`, no extension, a subprotocol only one offered), then client frames
  masked and server frames read into whole messages; pings answered, a close echoed, a breach
  closed with 1002, 1007 or 1009. A `403` carrying `bramble-refused` opens nothing and is
  `open-error::forbidden(reason)`. The codec is `src/lib.rs`, sans-IO and `no_std` with `alloc`,
  held to 13.4's bounds, with SHA-1 for the accept written there (forty lines) rather than taken
  as a dependency; nothing of Bramble in it but its name and the WebSocket interface.
- **Finding 1, sized and answered.** Of `wasi:http/types` 0.3.0: **implemented**: `fields` whole
  (from-list, get, has, set, delete, get-and-delete, append, copy-all, clone; names checked as
  tokens, values without CR, LF or NUL; the handles a request or response gives out immutable);
  `request` and `response` with every accessor; bodies whole: a request's `stream<u8>` read to its
  end (at most 64 KiB) before anything is sent, an answer read whole (at most 1 MiB) before `send`
  returns and written into the response's stream, as it is read, by a task of `send`'s that
  outlives its return; `consume-body` once. **Refused**: `request-options` (every setter answers
  `not-supported`: the proxy's bounds apply), trailers on a request (an internal error), trailers
  of an answer (dropped: its future gives none), schemes but `http` and `https`, `CONNECT`, and
  fields this client writes itself or that belong to one connection (`Host`, `Content-Length`,
  `Transfer-Encoding`, `Connection`, `Upgrade`, `TE`, ...). Not served: `wasi:http/handler`
  (13.3's later rung).
- **The meeting component** (`components/bramble-meeting/src/component.rs`): its `wasi:cli/run`
  reads `app.bramble-meeting.relay` and the root text from the disk `meeting` (key
  `signaller-root`, decoded by `bramble-owner`), makes the place with 4 and 32 bytes of
  `wasi:random`, and awaits together the place's deadline, every request, every WebSocket's next
  message and every peer's next event. Port 1 is handled inside the device's `receive` (the
  bridge, then the peers' `send`, which is not async), so frames need no wake of the loop;
  anything else such a frame asks for waits for the loop's next turn. `Enter` and `Say` are
  journalled (`meeting-enter`, `meeting-say`) until (b1.5) gives the node its two endpoints. The
  core's tests moved from `tests/` to `src/tests/` as unit tests (`extern crate self as
  bramble_meeting` keeps their paths): the component crates' pattern, because an integration test
  binary links the component's glue and its imports, which no test runner gives.
- **The image**, `compositions/bramble-meeting.wac`: the netstack, `bramble-http-out` on its
  sockets, the meeting; `peers` left to the host. **Sizes** (release builds, bytes, gzip -9 in
  brackets): `node-bramble-meeting.wasm` 2,569,944 (741,913); of it the netstack 1,287,662
  (354,562), the meeting 918,785 (283,747: the door, siggy's client, doorbell and proof of work,
  the owner's texts), `bramble-http-out` 357,886 (105,062). Its imports beyond its world:
  `wasi:random` 0.2.9 (siggy's `OsRng`, through `getrandom`) and the `wasi:cli` and `wasi:io`
  0.2.9 interfaces Rust's `std` for `wasm32-wasip2` links; a host serves them (wasmnet's device
  linker does; the page's, to check in (b2)).
- **The trial** (`scenarios --test meeting`): the meeting image, its `peers` plugged by
  `bramble-meeting-probe`'s (which connect nothing; `compositions/bramble-meeting-trial.wac`), at
  10.0.0.1 with a root on its disk, beside the probe at 10.0.0.2 as its box's forward proxy
  (a `GET` answered `200` with a body no relay sends; other requests refused `403` with
  `bramble-refused: not allowed`; the first upgrade refused, later ones accepted with two text
  messages and a close). Seen at seed 1, in the first 22 ms of virtual time: `GET
  https://relay.example/v1/r/pk/listen` (the doorbell's, refused: `meeting-socket refused=not
  allowed`), `GET https://relay.example/v1/info` (`200`; the body not an Info, so the session
  takes an empty policy and connects), `POST https://relay.example/v1/r/pk/ring` (`403`), `GET
  https://relay.example/v1/r/pk/connect` upgraded, its two messages heard and its close (1000);
  then the doorbell and the session reconnecting as their backoffs say, and at 5 s the door
  deciding `Founder`. Every request in absolute form; two runs per seed give the same journal
  and the same captures, the sealed bytes included: in wasmnet `wasi:random` 0.2 is seeded too,
  so siggy's `OsRng` replays there (11.3's exception holds for `brambled` and the page). Four
  runs of 60 s of virtual time take 0.7 s.
- **Finding 2, answered with what is known**: the page's binding meters no fuel (wasmnet's
  `web/src/codec.ts`: `fuelPerInstant` is kept "for the same options"), so in a tab a solution
  costs wall time inside the paced loop, not a budget; `brambled` and the scenarios give each
  device 4,000,000,000 fuel per instant (`crates/brambled/src/fabric.rs`,
  `scenarios/src/script.rs`; wasmnet's default is 50,000,000). Not measured: the fuel of one
  16-bit solution (to set against those numbers), and its time in Chromium.

**Open, in order** (the next builder starts here):

1. **The proof of work in Chromium** (the brief's item 3, not done): stage
   `node-bramble-meeting.wasm`'s meeting component for the page's kit (`WEB_COMPONENTS`, as
   12.1's trial was) or a tiny component exporting `measure(bits)`, and a headless page beside
   12.1's harness, in the guest only (pnpm, never npm); the numbers beside 11.3's wasmtime ones.
   With it, the fuel of one solution: `wasmtime run -W fuel=<n>` over the measure, or wasmnet's
   `costs()` of a device that solves once.
2. **(b1.5)** as 10.6 says, starting from what the trial shows: the node's layer 7 router's out
   side answering on its system address, port 3128, as the probe answers (absolute form in,
   `bramble-refused` on a refusal, a WebSocket relayed); `bramble-box` describing `m<i>` with
   `app.bramble-meeting.relay`, `app.bramble-http-out.proxy` set to that address, and its disk
   `meeting`; the node's two endpoints in place of `meeting-enter`.
3. **For (b1.5) and (b2), to decide**: the meeting passes a WebSocket both the session's headers
   and the same proof as subprotocols (the core gives both); whether the relay takes both at once
   is untried. `bramble-http-out` keeps one `receive` at a time (a second, concurrent one is
   answered `none`, as if closed).

### 11.5 Stage (b1.5), first slice: the out side, the endpoints, the edge device (fifth builder, 2026-12-07)

**Built** (branch `r11-e`, from `main` at `fce6ef9`):

- **`bramble-http-wire`** (`crates/bramble-http-wire`): the one codec of the layer 7 way out, moved
  out of `bramble-http-out` (whose `src/lib.rs`, `sha1.rs` and tests it now is) and given the
  server's half: a request head read (`request`: absolute or origin form, 8 KiB and 64 fields,
  `400`; a body past 64 KiB, `413`; `CONNECT` or a transfer coding, `501`), an answer and a `101`
  written (`answer_head`, `switch_head`), a server's frames (`server::*`), a client's masked frames
  read (`Receiver::from_client`), the end-to-end fields of a request, a target's host and port.
  `no_std` with `alloc`, sans-IO; `bramble-http-out`, the node, the edge device and the probe all
  use it, and nothing else parses HTTP for the way out. The probe's copy of SHA-1 by `#[path]` is
  gone with it.
- **The node's out side** (`components/bramble-node/src/forward.rs`; 13.4 and 13.5 as written,
  `docs/protocol.md`, "Layer 7 out"). Config `http-out` (where it listens), `http-edge` (the edge
  device) and `meeting` (`<device> <relay URL>`: the one rule). Its lines: `http-out`, `ws-out`,
  `node-contact`, never a path. Bounds as 13.4's table; WebSockets opened hop by hop (the node's
  own key towards the edge, the device's `101` for its key), messages one at a time each way.
- **"The system address", decided**: the out side listens on the node's address on its **system
  segment**, `169.254.1.1:3128`, in an IPv4 link-local range (`169.254.1.0/24`, the node `.1`, the
  meeting device `.2`, the edge `.3`) that the box's router does not carry (its system port has
  only `fe80::1`) and that no router forwards; not on the IPv6 system address, which the router
  does route from the LAN and over tunnels. So "refused from the LAN and from other places" holds
  by construction, and the node refuses a source outside `169.254.0.0/16` besides. Not chosen:
  listening on the IPv6 system address with the router's per-port allow rules, which would have
  had to enumerate everything else the router forwards from its LAN port and its tunnels.
- **The two endpoints** (12.2, and 11.2's conditions), on the same listener: `GET /contact` (the
  node's contact from its id, system and outer address; `404` without one) and `POST /contact`
  (the node's `contact` command, `202`; `400` for a text that is not a contact). Nothing else.
  The meeting device reads the contact at its start (config `app.bramble-meeting.node`, retried
  every 500 ms up to 20 times while the node boots) and gives `contact <text>` on `Enter`; with no
  `node` set it journals `meeting-enter` as before. Its `meeting-request` lines carry `refused`
  when an answer has `bramble-refused`.
- **`bramble-http-edge`** (`components/bramble-http-edge`) and its two images:
  `node-bramble-http-edge.wasm` (its imports left to the host: the page's binding) and
  `node-bramble-http-edge-trial.wasm` (`bramble-http-out` plugged into them, towards a stand-in).
  Started by the node at its boot through a new `bramble:node/fabric` function, `start-device
  <role>`, which `bramble-fabric` serves from the embedder's declaration (`device.<role>`: the
  device's name, component and whole config); `bramble-box` declares `device.edge` for a box whose
  `Parts::out` has an edge, and `SYSTEM_PORTS` is 8.
- **The scenario** (`scenarios --test meeting`, on `wan`'s two-site network with an outsider):
  box 0 with the out side, the rule and the edge device; the meeting image `m0`, the probe `px` as
  the world (forging `bramble-refused` on every answer), a client `q0` on the system segment that
  no rule names, a client `l0` on the LAN, the outsider `c0` behind its tunnel. The trial of (b1)
  moved onto the real node: its requests in absolute form, the Info answered, a WebSocket opened,
  now through the node. The second test is the same box without an edge device: `502`.

**What the next slices start from:**

1. **The place's devices `m<i>` and `h<i>` through the hooks.** `start-device` takes a role the
   embedder declared; the meeting device needs a disk (`meeting`, the signaller root), which a
   device spec of `wasmnet:infra` does not carry today: either the embedder declares the disk with
   the device (a wasmnet ask) or the host makes `m<i>` itself until then. The node writes the
   meeting's rule from config `meeting` already; when it starts `m<i>` itself the rule comes from
   `--meet`.
2. **`bramble-http-client`** in an image of the edge device for `brambled` (TLS by rustls over the
   netstack's TCP and the router's uplink, 13.4), declared by `brambled`'s box as `device.edge`
   with `Parts::out`. The node and the edge device do not change.
3. **The page**: its system segment switch has 2 ports (`web/src/world.ts`, `SYSTEM_PORTS`) and
   must follow `bramble-box`'s 8; its binding serves the edge image's two imports with `fetch` and
   `WebSocket` (`deviceImports`), and box 0 is wired with `Parts::out`.
4. Open from this slice: the edge device journals only failures (`edge-failed`, `edge-refused`);
   the doorbell's keepalive against the 120 s idle bound is not yet checked; `bramble-http-out`
   still keeps one `receive` at a time.

### 11.6 Stage (b1.5), second slice: the place's devices through the hooks, two places at a relay (sixth builder, 2026-12-07)

**Built** (branch `r11-f`, from `main` at `91c0ab7`):

- **Device declarations carry cables and disks** (`bramble-fabric`'s `device.<role>`): besides
  `<key>=<value>` config, a word `@<port>=<device>[:<port>]` is a cable from that port (port 0's
  goes to the system segment unless one is named) and `@disk=<name>` a disk of the device's own,
  passed to `wasmnet:infra` as wasmnet's own `disk.specs`; values are `%XX`-escaped (a home
  router's `nat.forwards` has spaces). One description, no new mechanism: `start-device` is still
  the one hook.
- **The node that meets** (config `meet=on`, which needs `meeting` and `outer`): at its boot it
  starts `meeting`, then `home`. **`bramble-box`'s `Meet`** (the meeting image and its settings,
  the place's outer address in `198.18.0.0/15` and the home router's MAC, both the embedder's to
  draw, section 4) declares `m<i>` (port 0 at `169.254.1.2` on the system segment, its relay, its
  node's out side as its node and its proxy, `@disk=meeting`) and `h<i>` (wasmnet's router:
  `bramble_box::home_router`, port 0 at `10.0.0.254` on the LAN, port 1 `@1=m<i>:1` at the outer
  address, translating, 6081 forwarded to the box's router), sets the node's `outer` to that
  address and refuses a box without a relay, without a home router, or with an outer address of
  its own. The place's other boxes take `h<i>` as their gateway (`home_router`), as before. In
  `brambled`, `--meet` sets `Meet` (the other pair's).
- **The disk question, decided: no wasmnet change needed.** A spec of `wasmnet:infra` already
  carries `disk.specs`, so `m<i>` declares its own disk when its node starts it; the root never
  passes through the node's config, its memory or any segment. Its **host fills that disk**
  (`Disks::load`, journalled as `disk-loaded` with a digest, never the bytes) once the device
  exists, and the meeting device **waits for its root**, reading its disk again each second
  (`meeting-say "no signaller root yet: waiting for one"`, then `"a signaller root: meeting"`),
  which is also what a root handed over after the box started needs (`ctl enter`). Not chosen:
  the root as the spec's `initial` image (it would pass through the node's fabric config), or a
  device declared by the embedder beside the hooks. What is asked, not blocking: a disk image
  staged for a device not yet there (`docs/wasmnet-needs.md`, ask 70), so a host that restarts a
  box need not watch for the node to re-create `m<i>`.
- **`bramble-meeting-relay`** (test-only, `components/bramble-meeting-relay`): the signaller's
  relay core at the meeting's pin, as the meeting core's in-memory tests drive it, behind
  HTTP/1.1 and WebSocket on TCP 3128 (Info, Send, Ring by the binding's paths; Connect and Listen
  as WebSockets with their `subscribed` frames; publications to every socket on their channel; a
  Listen's text ping answered; a session closed `session_expired` at its expiry), and
  `bramble:meeting/peers` as **pipes**: a peer's description is `stand-in <token>`; once it has
  both, it opens a WebSocket to `<relay>/stand-in/pipe/<mine>/<theirs>`, which the relay pairs
  with its mirror, and carries the three channels as binary messages (channel, text flag, data).
  Images: `node-bramble-meeting-relay.wasm` (the relay device) and `node-bramble-meeting-piped.wasm`
  (the meeting with these peers in place of a host's).
- **The scenario** (`scenarios/src/meet.rs`, `--test meeting`'s
  `two_places_meet_at_a_relay_through_their_boxes`): two places 7 s apart, each one box whose node
  meets, every name and address `bramble-box`'s; the relay on `net`, a stand-in for the real
  network, reached by each edge device's port 1 (a cable and an address given through the edge's
  settings: in `brambled` the router's uplink, 12.2a); each meeting device's root loaded on its
  disk once its node started it; each box entered into the run's rooted mesh by its own admission.
  As observed (seed 1; seed 2 alike, each twice, identical; about 5 s of wall time a run of 180
  virtual seconds): `m0` loaded at 1 s, read its root at 2 s, rang and subscribed at the relay
  through `n0` and `x0`, and founded at 7 s; `m1` read its root at 9 s, rang, both described
  their peers, the two pipes opened at 9.27 s and 9.32 s, `m1` linked (`Called`) at 9.40 s and
  `m0` (`Kept`) at 9.40 s, and `m1` gave `n1` the keeper's contact at 9.49 s (`POST /contact`,
  `202`; `n1`'s `node-contact asked=write status=202`). A second test, three places 7 s apart
  for 60 s (it cost nothing more): the first keeps the door with two `Kept` links, the second and
  third each have a `Called` link and a `Pair` link (their pair room), and each gave its node the
  keeper's contact: the core's in-memory law, now over the fabric.
- **A bug the real relay core found**: the meeting sent a WebSocket's credential twice, as the
  `Siggy-Auth` field and as the auth subprotocol, which the binding refuses (`connect_auth`:
  `DuplicateAuth`, `401`); the in-memory test host had read the field only. The meeting now sends
  the subprotocols only, as a browser must, and the test host reads both as the binding does.
- **The idle bound, checked**: the out side closes a WebSocket idle for 120 s; the doorbell's
  keepalive (siggy-doorbell's default, a text ping 30 s after the Listen last heard anything) and
  the relay's Connect age (60 s at most, then a new session) keep every socket of the meeting
  below it. In the scenario's virtual time the keeper's Listen lives from 9.4 s to the run's end
  at 180 s, no socket is closed `1001`, and the keeper's Connect sessions are closed by the place
  each 60 s and opened again (a place that joined closes its doorbell: it listens no more): the
  bound and the keepalive agree, and neither changed.
- **The scenarios' home routers sit on the same description**: `wan`'s and `sites'` (and so
  `places'`) `gw<i>` take their config from `bramble_box::home_router`, with the same keys and
  values as before.

**What this scenario does not show**, because peer connections are pipes: no ICE, no DTLS, no
SCTP, no hole punched between two home routers; a link's channels cross the relay over each
box's layer 7 way out (and its bounds: 64 KiB a message, one message at a time), where the real
ones would cross the places' UDP through the meeting node's router uplink; a pipe opens as soon as
both descriptions are set, so the timing of a link's open is the relay's round trips, not a
peer connection's. Nor does it show `brambled`'s or the page's side: `--meet`, the host filling
the disk, the page's binding.

**What the next slices start from:**

1. **`bramble-peers`** (str0m over the fabric's UDP through the router's uplink) in place of the
   pipes: the scenario's image becomes the real meeting image with `bramble-peers` linked, and
   the relay stays (its pipes unused). The uplink (ask 65) must be in the pin first.
2. **`brambled --meet`**: `Parts::meet` from the flag, the outer address and MAC drawn at start,
   and the root put on `m<i>`'s disk from the key file (`Disks::load` once the device is there, or
   ask 70 once it lands).
3. **The page**: box 0 with `Parts::meet` (its `h0` and `m0` started through the hooks, the
   page's `gw` and `wan` devices gone), the root on `m0`'s disk from the tab's key.

### 11.7 Stage (b1.5), third slice: `brambled`'s real way out, at both levels (seventh builder, 2026-12-07)

**Built** (branch `r11-g`, from `main` at `91c0ab7`, merged with `main` at `975d12d`, 11.6):

- **The pin at wasmnet `ac5ac23`** (asks 65 and 66 met: `router-uplink`, `HostSockets`,
  `Network::set_outside_waker`). `xtask` builds wasmnet's `uplink` and `uplink-port` as parts and
  composes wasmnet's own `compositions/router-uplink.wac` into `router-uplink.wasm` (1,545,482
  bytes). Every scenario replays as before: the 2,861 files the scenarios write (captures,
  journals) hash the same at `bbb5f7f` and at `ac5ac23` (85 passed, 0 failed, 32 ignored, both),
  and `netstack.wasm`, `switch.wasm` and `router.wasm` are the same bytes. Thirteen of our
  components' bytes changed (those that link wasmnet's crates), not what they do.
- **The layer 4 way out in `bramble-box`** (`Parts::uplink`, `Uplink { host_loopback }`): the
  router is `router-uplink`, its port 3 the uplink's (`10.255.255.1/30`, the uplink at
  `10.255.255.2`, the IPv4 default route); the system port takes `169.254.1.254/32` and routes
  only the meeting device's and the edge device's `/32`s, so the node's own address on the
  segment is never routed; ports 0 and 1 forward IPv6 only (`any to ::/0`), so nothing from the
  LAN or the app segment reaches the segment's IPv4 range through the router. The uplink's
  egress rules are three (`bramble_box::UPLINK_RULES`): the edge device asks names and opens
  TCP, the meeting device sends UDP. The fabric adds them by `uplink-allow-add` when it makes the
  router (`way-out.*` keys; they are not in the spec). The edge device gets the router as its
  gateway and the uplink as its name service. `host_loopback` maps `198.18.0.1` to the host's
  `127.0.0.1` (`uplink.host-loopback`).
- **`brambled --way-out <destinations>`** (off by default): a host with sockets, the grant given
  to the router `r<i>` alone by a `NetworkExtension` that inserts it into that device's context by
  name (the node makes the router in-world; wasmnet ask 71 would let the grant name its image
  too). The value: `any` (every public address: IPv4 but for RFC 6890's non-global ranges,
  computed as their complement, and IPv6's `2000::/3`; with names), `loopback` (127.0.0.1 and ::1,
  only by name; with names), an address and a length, or `none` (nothing, not even names).
  `--relay <URL>` writes the node's one layer 7 rule; `--roots <PEM file>` gives the edge
  device's client certificate authorities besides Mozilla's (for a private relay, or a check: a
  person points it at their relay's authority's PEM file). The loop sleeps until its next event,
  an input or the outside waker (`way_out::Woken`, one wake queued at a time, set only with a
  way out). `host probe <key>=<value> ...` makes the way-out probe (below), for checks.
- **`bramble-http-exports`**: the two interfaces' exports (`wasi:http/types` and `client`,
  `bramble:http/websocket`), moved out of `bramble-http-out` and made generic over a `Way` (where
  a request's connection goes, and the request's form) and a `Seal` (TLS as bytes in and bytes
  out), so the client of the edge device is the same code as the meeting's adapter.
  `bramble-http-out` is now its `Proxy` way (about 30 lines); `bramble-http-wire` gains the origin
  form (`Form`, `request_head_as`, `upgrade_head_as`).
- **`bramble-http-client`**: the `Direct` way (names through the netstack's lookup, so the
  uplink's DNS; each address in turn; origin form) and its TLS: rustls 0.23.46 with
  `rustls-rustcrypto` 0.1.0-pre.0 (pure Rust: 10.3's order, ring building C was not tried, the
  brief excludes C) and `webpki-roots` 1.0.12, extra roots from `app.bramble-http-client.roots`.
  A certificate's validity is read from the device's wall clock, which `brambled` sets to the
  machine's clock when the box starts (`wall_epoch`) and which then follows the paced virtual
  time. New crates in `Cargo.lock`: `rustls-rustcrypto`, `rsa` 0.10.0, `pkcs1`, `crypto-primes`,
  `webpki-roots`, `paste` (the rest of the provider's RustCrypto crates were already there).
  The edge image for a box with a way out, `node-bramble-http-edge-client.wasm`, 3,953,408 bytes:
  the netstack 1,287,662, the edge 343,779, the client 2,317,025 (rustls, the provider, Mozilla's
  roots and the exports; not measured apart); the edge image without the client is 1,638,161.
  RSA here only verifies (the Marvin advisory, RUSTSEC-2023-0071, is about decryption).
- **`bramble-way-out-probe`** (`node-bramble-way-out-probe.wasm`, 1,977,436 bytes; not in a
  release): at the meeting device's address, it fetches, opens a WebSocket (through its own
  `bramble-http-out`, so the node's rule), and from one UDP socket asks the uplink's STUN and
  sends to an echo.
- **The check** (`crates/brambled/tests/way_out.rs`, three boxes, about 40 s): with `--way-out
  loopback --relay https://198.18.0.1:<p> --roots <the made-up CA>`, the probe's request is
  answered `200` by a rustls responder on 127.0.0.1 holding the made-up certificate (it saw
  `GET /hello HTTP/1.1`, the origin form), a request to another port is refused `403` by the node
  and reaches nothing, a WebSocket carries `one` and `two` and closes `1000`, and the STUN answer
  names the one host socket the echo saw; with `--way-out none` the edge's connect is refused by
  the grant (`uplink-refused reason=host-denied`), the probe gets `502` and nothing reaches the
  responder; without `--way-out`, `502`. The made-up certificates are
  `components/bramble-http-client/tests/tls` (the server's key in DER: the export's scan for PEM
  key blocks is for real secrets, and the README says this one is published on purpose).
- **Host code added to `brambled`** (lines of code, comments, blanks and tests left out): 157 in
  `way_out.rs` (the grant's value and the public ranges, about 110; `--roots`' PEM, about 25; the
  waker, about 20) and about 140 in `fabric.rs`, `main.rs` and `pace.rs`, of which about 75 are
  `host probe`, for checks. 10.5's table has the rows.

**What the next slices start from:**

1. **`bramble-peers`** (str0m, the WebRTC stack of `spikes/webrtc`) linked into the meeting image,
   its UDP through the uplink: the meeting device's address already has the one UDP rule, the
   STUN answer is the host socket's own address (`uplink.stun-address` unset; with a grant that
   does not allow `192.0.2.1` it names loopback, as here), endpoint-independent mapping shown.
2. **`--meet <relay>`**: implies `--way-out any` and `--relay <relay>`, and sets `Parts::meet`
   (11.6) in place of `host probe`. **A choice it has to make first**: since the merge with 11.6,
   `bramble-box` refuses a box with both `uplink` and `home_router`
   (`Refused::UplinkWithHomeRouter`: both are the box router's IPv4 default route), and `meet`
   requires `home_router`. In 11.6 the meeting device's peers leave by its port 1 through the
   place's home router `h<i>`, and the edge device by the stand-in for the real network; so the
   uplink belongs either on `h<i>` (its outside port the uplink's, the box router keeping the home
   router as its gateway and the edge device's TCP going out by it too) or on the box's router
   with `h<i>`'s outside behind it. The first keeps one way out per place and puts the grant on
   `h<i>` (`ToRouter` by that name); this slice does not decide it.
3. Open: the router's IPv6-only rule on ports 0 and 1 and the `/32`s are checked by the fabric's
   unit test and the run above, not by a check that sends from the LAN to the segment; the grant
   goes by the router's name (ask 71); `any` reaches whatever public address the machine reaches.

### 11.8 Stage (b1.5), fourth slice: the real peer connections of a box (eighth builder, 2026-12-07)

**Built** (branch `r11-h`, from `main` at `f8281ee`):

- **`bramble-peers`** (`components/bramble-peers`): a WASI 0.3 component that exports
  `bramble:meeting/peers` and imports only the netstack's UDP sockets, the clocks, random bytes
  and `wasi:config`; no host import, no runtime beyond `wit-bindgen`'s and `wasip3`'s. Its logic
  (`src/lib.rs`) is a `Link` per peer connection: `bramble-webrtc`'s peer, a STUN Binding (RFC
  8489, our own client, about 100 lines with its laws) and the events as the interface says them;
  its glue (`src/component.rs`) gives each peer a socket bound at the device's address (the
  netstack's `ipv4`) and drives it from the peer's own `next`, which the meeting always has
  pending: the next datagram, the link's deadline, its datagrams one at a time. A description
  carries no candidates; each is trickled after it and an empty one ends them, as a browser does.
  Candidates: the socket's own address when ICE takes it, and the server-reflexive address from
  the STUN server `app.bramble-peers.stun` (four tries, at 0, 0.5, 1.5 and 3.5 s). Tested
  natively and as wasm in wasmtime: two links behind two translations that map independently of
  the endpoint and filter by address and port, a STUN server between them, the meeting's part
  played by hand (descriptions and candidates across, the three channels, a 1,514-byte frame one
  way and an owner line the other); host candidates alone; a silent STUN server given up after
  four tries; any datagram, from anyone, taken without a panic or an end. No new dependency.
- **A link-local socket in `bramble-webrtc`.** str0m refuses a host candidate at a link-local
  address, and a box's meeting device is at `169.254.1.2`. Decided: such a socket offers no host
  candidate; str0m knows it by the IPv4 dummy address (RFC 7600, `192.0.0.8`) at the socket's port,
  stripped from every description, and its candidates are the reflexive ones its caller adds
  (`Peer::add_reflexive`). Not chosen: offering the link-local address (two boxes' meeting devices
  have the same one, so each would send checks to itself), or giving the reflexive address to str0m
  as a host candidate (it would be offered as `typ host`, and a second reflexive address, the
  uplink's and a server's on the Internet, would have no single base).
- **A stranger's DTLS does not end a link** (mended 2026-12-21, found by decision 0083's voice).
  str0m takes a DTLS record from any address, so one datagram from anyone who knew a socket's
  address ended a handshake on its way: no link, for as long as it was sent. Now, until the
  connection is up, `Peer::receive` drops whatever is no connectivity check from an address the peer
  has sent nothing to. A true check is answered, so an end known only by its checks (a browser's mDNS
  name, a translation's address) is heard; the loopback's inside address is what this peer both
  sends to and hears from. Once up nothing is dropped by its address: each record proves itself, and
  a peer whose home router gives it a new mapping is heard before its first check from there. Not
  covered: whoever sees the setting up and can add to it.
- **The meeting image for a box**, `compositions/bramble-meeting-box.wac`
  (`node-bramble-meeting-box.wasm`): the netstack, `bramble-http-out`, `bramble-peers` and the
  meeting. It is 7,543,996 bytes: the page's image (`node-bramble-meeting.wasm`, the same three
  parts without peers: the netstack 1,287,662, `bramble-http-out` 363,562, the meeting 935,436) is
  2,592,271 bytes, and `bramble-peers` alone 4,951,230 (str0m with ICE,
  dimpl's DTLS, sctp-proto and the RustCrypto primitives; not broken down further). The piped
  image is gone (no test used it); `bramble-meeting-relay` keeps the relay core, loses its pipes,
  and its image no longer links `bramble-http-out` (1,708,893 bytes, from 2,137,412).
- **Randomness and time.** What str0m and its cryptography draw for themselves: `fastrand` in
  str0m-proto (ICE credentials, STUN transaction ids), seeded from std's hash keys and the
  monotonic clock; `rand`'s thread generator in dimpl and sctp-proto and `getrandom` in the
  patched certificate (the DTLS key and serial, DTLS and SCTP randoms); and `time`'s
  `now_utc` for the certificate's validity. In a component every one is an import of the device:
  the box image imports `wasi:random/random`, `wasi:random/insecure-seed`, `wasi:clocks/wall-clock`
  and `wasi:clocks/monotonic-clock` at 0.2.12 (std's, for these crates) beside the 0.3 ones, and
  wasmnet serves all of them from the device's seed and virtual clock. Nothing draws from a
  system, so nothing had to be passed in but the STUN transaction id (the device's random bytes,
  given to the `Link`); the runs replay, twice per seed, identical journals and captures. On
  `brambled` the same imports are the host's real ones, as a DTLS key needs.
- **Fuel.** wasmnet's default fuel per instant (50 M) is too little for a peer connection: the
  meeting device trapped (`all fuel consumed`) the instant it made its first peer. Each meeting
  device's busiest instant costs 355 to 358 M, at the making of a peer and its first flight (the
  P-256 key and signature of the DTLS certificate on 32-bit wasm are the likely bulk; not
  separated). `brambled` gives every device 4 G per instant (its `fabric.rs`), and the scenario now
  does the same.

**The scenario** (`scenarios/src/meet.rs`, `--test meeting`): the places and relay of 11.6, the
meeting image a box runs, and each meeting device's UDP leaving through `g<i>`, a router the
harness places with port 0 on the system segment (`169.254.1.4`, the meeting's gateway by its
image's settings) and port 1 on the stand-in network, translating as `wan`'s home routers do
(wasmnet's defaults: mapping independent of the endpoint, filtering by address and port); on that
network `stun`, wasmnet's router answering Binding requests (`stun-server`). As observed, twice
per seed, identical (seeds 1 and 2 alike):

- Two places: `m1` learned `192.0.2.21:49152` at 9.25 s, `m0` `192.0.2.20:49152` at 9.37 s; the
  first channels opened at 9.87 s (`m0`, 581 ms after it made the peer) and 9.89 s (`m1`, 731
  ms): ICE through both translations (by their rules a side's checks pass the other's filter only once
  the other side's own checks went out; not traced here), DTLS, SCTP, the three channels. Each side sent 8 datagrams (1,149 to 1,166
  bytes) and received 8 (1,118 to 1,163 bytes) by then, its STUN Binding included. Then the owner
  lines, the keeper's contact to `n1` (`202`), frames of each place's home router leaving the
  other's meeting port, the keeper's doorbell past the 120 s bound, none closed idle. Fuel over the
  180 s: `m0` 1.33 G, `m1` 1.16 G.
- Three places, 7 s apart, 60 s: each opened two peer connections (373 to 632 ms each, 7 or 8
  datagrams each way), the door's links as before (`Kept, Kept`; `Called, Pair` twice), and no
  frame relayed link to link (a frame of place i that leaves place j's port is addressed to j, and
  leaves it no more often than it left i's). Fuel per meeting device 1.19 to 1.35 G; what a link
  costs over a run is not separated from the meeting's own work (the peak instant above is the
  measure per link).

**What the translations need.** Two translations that map independently of the endpoint link
without a relay server, whatever they filter: each side's checks to the other's reflexive address
open its own filter for the answers. A translation that maps by endpoint (symmetric) gives the
peer a different port than the STUN server saw; one such end still links if the other maps
independently and filters by address only, two such ends need a relay server (TURN), which this
slice does not add. On `brambled` the uplink maps and filters independently (12.2a), so a box's
own translation never stands in the way; the home's router is what decides.

**What it does not show yet**: the uplink's real sockets (`g<i>` stands where a box's router's
uplink and the home's router are; the uplink is in the pin since 11.7, which answers Binding
requests itself, but this scenario does not use it); `brambled --meet`; the page
(unchanged: its peers are the browser's); and a box linked to a tab (str0m at one end, a browser
at the other).

**What the next slices start from:**

1. **`brambled --meet`** runs `bramble-meeting-box` (not the page's `bramble-meeting`). The
   meeting device needs an IPv4 gateway that reaches the uplink and a STUN server: the box
   router's system port has only IPv6 (`fe80::1`) today, so the router needs an IPv4 address on
   the system segment range (for example `169.254.1.4`), the meeting's `ipv4-gateway` and
   `app.bramble-peers.stun` pointing at it, and its egress rule letting the meeting's UDP out.
   `bramble-box` today refuses `uplink` together with a home router (both give an IPv4 default
   route); with an uplink, the home router `h<i>` should carry only the route to the key's shared
   Internet.
2. **A box and a tab linked**: the box's `bramble-peers` against a browser's peer connection over
   the signaller (the str0m candidate line carries `ufrag`, which browsers take; untried here).
3. **TURN**, only if a home's router maps by endpoint at both ends of a link.

### 11.9 Stage (b1.5), fifth slice: `brambled --meet` (ninth and tenth builders, 2026-12-07)

**Built** (branch `r11-i`, from `main` at `4f5d863`, merged with `main` at `59a530d`, 11.8):

- **The uplink beside a home router** (11.7's open point): `bramble-fabric` gains
  `ipv4-gateway-to` (a prefix): with it the router's route through `ipv4-gateway` covers that
  prefix only, and it may stand beside a way out; with the host's loopback inside the prefix the
  router also routes `198.18.0.1/32` to the uplink. `bramble-box` no longer refuses `uplink` with
  `home_router` (`Refused::UplinkWithHomeRouter` is gone): the uplink stays the default route and
  the home router carries `198.18.0.0/15`. Without an uplink nothing changes (vectors unchanged).
  With an uplink the meeting device takes the router (`169.254.1.254`, already the system port's
  `/32`) as its gateway and the uplink's STUN (`10.255.255.2:3478`) as `app.bramble-peers.stun`.
  A grant of the loopback alone sets the fabric's new `way-out.stun-address` (wasmnet's
  `uplink.stun-address`) to `198.18.0.1`, so STUN names the address peers on the machine reach.
- **A box's ground** (`bramble_box::Ground`, `<dir>/ground`): the outer address and the home
  router's MAC, drawn once from eight random bytes and kept as a canonical three-line text;
  laws (any bytes give an allowed ground that reads back; any other text is refused) and a vector
  (`tests/vectors/brambled-box-1-meets.txt`). Why kept: the box's contact names its outer address,
  and the other places' home routers cache outer address to MAC; a box that drew anew at each
  start would be a new reach record each time (as a tab is), and correct, but churn both.
  `MEETING_IMAGE` is `bramble-meeting-box`.
- **`brambled --meet <URL>`**: `--relay <URL>` and, unless `--way-out` is given, `--way-out any`.
  The node starts `m<i>` and `h<i>` through its fabric (`bramble-box`); the switch gets one port
  more for `h<i>`. The host's part (`src/meet.rs`, `src/files.rs`): the ground; the console's
  words before anything leaves (`host meet relay=... stun=none: this box talks beyond this
  machine, ...`) and, without a root, `host meet waiting for a signaller root: brambled ctl <dir>
  enter <key file>`; and the meeting device's own disk served from `<dir>/meeting/` by `Files`,
  which now takes wasmnet's `disk.specs` option (names only) and serves a device the disks it
  declared and no other, the node every disk but `meeting`. **No `Disks::load` and no ask 70**: the
  disk is the directory, the root its file, so a root written while the box runs or before it
  starts is read the same way (the device rereads each second). `ctl enter` writes
  `<dir>/meeting/signaller-root` (section 1 said `<dir>/carrier/`; the carrier became the meeting
  device) once the box entered, beside then renamed, mode 0600. `host probe` is behind the cargo
  feature `probe`, which `pack.sh` does not build; `way_out.rs` requires it. A release carries
  `node-bramble-meeting-box.wasm` (`components.txt`, the unit test against `bramble-box`).
- **Host code added**: about 150 lines (`meet.rs` 66; `files.rs` about 40; `main.rs` about 25;
  `ctl.rs` about 12; `fabric.rs` and `way_out.rs` about 8); `probe.rs` (73) is last slice's code
  moved behind the feature.
- **The check** (`crates/brambled/tests/meet.rs`): the relay core's `Hall` (`bramble-meeting-relay`,
  now also an `rlib`) served natively over TLS with the made-up authority of
  `components/bramble-http-client/tests/tls` (plain `http:` cannot be used: the meeting allows it
  only to a loopback address, which inside a box is the device's own); boxes with `--meet
  https://198.18.0.1:<p> --way-out loopback --roots <ca>`.

**Where the ninth builder stopped.** The meet check failed: box 1 kept a door, box 2's every
request came back `502` after 10 s (`edge-failed reason=ErrorCode::ConnectionTimeout` for each
connect to the host's loopback), and the relay heard nothing from either box.

**Finished** (tenth builder, branch `r11-j`, from `r11-i` at `3ccf4ab`):

- **The cause, by its line.** Box 1's console, after `ctl enter`, said
  `host n0 infra-failed verb=apply name=r0 message=`r0` was added, but: port sw:1 is already
  wired`. The node starts its home router `h<i>` at its boot, declared `@0=sw` (the first free
  port of the box's switch); `brambled` names port 1 of that switch for the box router `r<i>`
  (`router_port: Some(1)`), which the node makes later, when it enters a mesh. So `h<i>` took
  port 1, and wasmnet added `r<i>` without its cables: its only port up was 3, the uplink's; it
  was on neither the system segment nor the LAN, and the edge device's SYN reached no router. Not
  the routes (they were installed as written), not the uplink, not the grant. `way_out.rs` passed
  because a box without a home router leaves port 1 free. The suspects of the handover (a refused
  table, the `/15` route, a rule that does not match) were each ruled out by the same lines.
- **The fix**: `bramble_box::Place::home_port`, the port of the LAN switch the home router takes
  (`None`: the first free one, as the scenarios still do, where their order is fixed).
  `brambled` gives it the switch's last port, which it already added for it; a host that names
  `router_port` names this too. The meeting vector says `@0=sw:2`.
- **A box that cannot make its own device stops** (the orchestrator's addition: the failure sat
  in a log line while the box ran on as if well). When wasmnet journals `infra-failed` on the node
  for one of the box's **own devices** (its router, its HTTP edge device, its meeting device, its
  home router: `brambled`'s `OwnDevices`; not a replica, whose failure is its app's and which the
  app host already sees), `brambled` says `host failed device=<d> verb=<v> message=<m>: the box
  cannot work without it. If the components directory was changed by hand, install it again;
  otherwise this is brambled's fault, and worth a report with these lines`, leaves its mesh as at
  `host quit`, and exits with an error (`brambled: the box stopped: ...`, code 1). Not chosen:
  saying so and keeping the console. A box whose router is not cabled is counted `up` by its mesh
  and answers its console, but reaches no tunnel, no app segment and no way out: it only looks
  well, and a person (or a supervisor that restarts it) learns more from a box that stops with
  the reason than from one that runs half. A refused control of the router (a routes table) stops
  the box by the same rule (its table would be wrong; no check provokes one). And every `brambled`
  check now fails at the first `infra-failed` line a box prints (`tests/common`'s `Host::keep`,
  every check, unless a check expects one); the whole of `brambled`'s checks pass under it, so
  none of them had a refusal hidden in its lines.
- **The host's loopback moved out of the key's Internet**: `bramble_box::HOST_LOOPBACK` is
  `198.51.100.1` (TEST-NET-2, RFC 5737), not `198.18.0.1`. Inside `198.18.0.0/15` it needed a
  `/32` through the uplink beside the home router's `/15` (the fabric's special case, now
  deleted: the default route, the uplink's, takes it), and it was an address a place could draw:
  a tab's ground (`web/src/ground.ts`) can draw `198.18.0.1`, which a box granting its loopback
  would then never reach. A documentation range is routed nowhere and collides with nothing here
  (the scenarios' stand-in Internet is `192.0.2.0/24`, the home routers' outsides
  `203.0.113.0/24`). A box's ground may now be `198.18.0.1` (`Ground::draw` over `1 ..= 2^17 - 2`;
  the vector's outer address is `198.18.4.7`); grounds written before stay valid. The made-up
  certificate authority and server certificate of `components/bramble-http-client/tests/tls` were
  made again for the new address (the old authority's key was not kept). Not chosen: keeping
  `198.18.0.1` with its `/32` (it worked once the router was cabled, and the meeting device holds
  no address on the shared Internet, so it would not have misrouted there; but the special route
  and the drawn collision were the price of an arbitrary choice).
- **`host stats`** also says `host cost device=<d> fuel=<n> peak=<n> per-instant=<n>` for the node
  and the box's own devices (wasmnet's meters), so the fuel a real box spends can be read.
- **`way_out.rs`** had failed on `r11-i` too: its STUN assertion predated `way-out.stun-address`.
  With the loopback all the host grants, the uplink's STUN answer names the inside address of the
  loopback at the port of the host socket the echo saw; the check says so now.

**The link on real sockets** (`cargo test -p brambled --test meet`, two boxes and a third of
another key, one machine, about 47 s for the test binary):

- Both boxes reach the relay through node, edge device, `bramble-http-client` (TLS with the
  made-up authority) and their routers' uplinks to the host's loopback; box 1 keeps the door,
  box 2 calls (`door keeping ... links=?:Kept`, `door in ... links=?:Called`); the relay saw 50 to
  61 lines (Info, rings and sends `202`, sessions and doorbells as WebSockets `101`). The
  peer connection: STUN answered by each uplink itself, naming `198.51.100.1` at the port of its
  host socket; ICE between the two uplinks' host sockets on `127.0.0.1`; DTLS; the three channels.
  The keeper's contact reaches box 2's node (`202`); each counts the other `up`; `put hello
  across` on box 1 is read on box 2. A box of another key at the same relay keeps its own door
  and links with neither, and restarted reads the root it holds without waiting.
- Wall clock, from box 2's `ctl enter` (the keeper already at the door): linked in 1.04 s, the
  value put on box 1 read on box 2 in 1.75 s (one run; the read polls every 500 ms).
- **Fuel** (`host stats` once the value is read across): the meeting devices' busiest instant
  cost 356,226,637 and 356,228,666 (box 1, two runs) and 357,836,321 and 357,836,258 (box 2),
  against `brambled`'s 4,000,000,000 per instant: about 9 % of it (11.8's scenario: 355 to
  358 M). Over the run until then, 503 to 504 M and 440 to 441 M.
- **What differs from the scenario** (11.8): there a STUN server on the stand-in network answered
  behind each place's translating router `g<i>`; here the uplink answers itself, with the address
  `uplink.stun-address` names (`198.51.100.1`, set because the grant is the loopback alone), and
  the uplink's mapping and filtering are independent of the endpoint, so no translation stands
  between the two boxes. In the scenario the home router took the first free port of its LAN
  and nothing collided; `brambled` names its router's port, which is how the two met.

**What `--meet` grants** (`crates/brambled/README.md`, "Meeting your other boxes"): `--relay
<URL>` (the node's one layer 7 rule) and, unless `--way-out` is given, `--way-out any`: the host's
sockets, given to the router alone, may reach every public address (IPv4 but for RFC 6890's
non-global ranges; IPv6's `2000::/3`) and the host's name lookup. Inside, the uplink's three rules
let out only the edge device's name lookups and TCP, and the meeting device's UDP, to any address
and port the grant allows: the peers are at addresses nobody knows before the meeting, and what
answers is held to DTLS with the fingerprint that came sealed through the relay. Refused unless
named: the machine's loopback, private, link-local, shared and benchmarking ranges, multicast. A
box offers its peers what its uplink's STUN answer names: `198.51.100.1` with the loopback alone,
otherwise the address the machine's route leaves from, which for a box behind a home router is a
LAN address that a box at another home cannot reach and that a grant of `any` refuses. So today
two boxes link where the check shows it, on one machine; across homes they need a STUN server of
the Internet (`--stun`, not built) and, behind routers that map by endpoint at both ends, TURN.

**Host code** (`brambled`, this slice's second half): about 90 lines, 72 without comments and
blank lines: the box's own devices and the stop (`fabric.rs` about 55, `pace.rs` about 20), the
costs in `host stats` (`pace.rs` about 15). The ninth builder's 150 (above) stand. 10.5 has the
rows.

**The hand-back tier** (at `9131694`, in a Linux guest): fmt; clippy of the workspace, of
`brambled` with `probe`, and of thirteen components for `wasm32-wasip2`; `xtask build`; `cargo test
--workspace --no-fail-fast`: 750 passed, 0 failed, 40 ignored (`main`: 740; this slice and the
ninth builder's add 10); `way_out.rs` with `probe`, 3 passed; rustdoc with warnings denied; the
fabric's and the HTTP client's tests as wasm; `pack.sh components` built and from a full build,
equal manifests (`3b0de2b3...`), an archive, first-five (three boxes, one mesh, a value read
across), shellcheck. **The scenarios replay as before**: the 2,993 files they write (captures,
journals) hash the same at this head and at `main` (`84be0cc`; 87 passed, 0 failed, 32 ignored
there): no scenario sets `home_port` or grants the host's loopback, so the routes and declarations
they make are unchanged.

**What is open**: a box linked to a tab (str0m at one end, a browser at the other, over the
signaller); `--stun` and TURN for boxes at two homes; a check across two machines.

### 11.10 What a box offers beyond one machine: `--stun`, and the grant for peers (twelfth builder, 2026-12-07)

**Context.** After 11.9 two boxes link on one machine only. A box offers its peers what its
uplink's STUN answer names: behind a home router, the machine's LAN address, which a box at another
home cannot reach and which the default grant (`any`: public addresses) refuses anyway. The owner's
test will be a box at home and a tab on a public page, so a box must offer an address the other
side reaches, and the record must say what works where.

**Decided.**

- **`brambled --stun <host>:<port>`** (only with `--meet`): an IPv4 address or a name, and a port;
  a `stun:` URL is taken too (section 6 wrote `stun:host:port`; the page's settings write it so).
  Not repeatable: one server of the Internet is what a box needs, and the uplink's answer is
  always the second. `bramble_box::Stun` parses it (one parser for the host and the wiring), and
  `Uplink::stun` carries it: the meeting device's `app.bramble-peers.stun` becomes
  `<server>,10.255.255.2:3478`, an address on the machine's loopback written at `198.51.100.1`.
  The server is asked through the uplink as an ordinary UDP flow from the peer's own socket, so
  the address it sees is the uplink's host socket as the home's router maps it, the address every
  peer's datagrams reach (one host socket per inside endpoint, wasmnet's `uplink.md`).
- **A name is looked up through the uplink's DNS**: `bramble-peers` imports the netstack's
  `wasi:sockets/ip-name-lookup` (the meeting image's composition wires it), and only when the
  server is a name does the box write the meeting device's `dns=10.255.255.2` and the uplink rule
  `dns from 169.254.1.2/32` (`MEETING_NAMES_RULE`). With an address, the rules stay the three of
  `UPLINK_RULES`.
- **The host's grant for it, no wider than that server**: at an address, `allow_ports(<address>/32,
  <port>..=<port>)` beside what `--way-out` grants (a server on the loopback also turns on the
  uplink's host loopback, `Grant::host_loopback`). By name, nothing is added: the host cannot know
  the address before the lookup, so the rest of the grant decides (with `any`, a public address).
- **Both asked at once, each distinct answer a candidate.** The brief said the uplink's answer
  stays the fallback; it stays, but as a second candidate offered from the start rather than one
  offered after the server failed. Why: a box and a phone on one home network are an ordinary
  case, and there the uplink's answer (the LAN address) is the pair that works when the home's
  router does not hairpin; asked in turn, that box would offer only its public address. And a
  silent server then delays nothing but the end of the candidates (four tries, 7.5 s), never the
  link. A link takes a list of servers, and `await_server` and `server_known` for a name being
  looked up (the candidates do not end before it is known). Not chosen: the fallback in turn
  (simpler, and the box at home with a phone on its LAN would depend on hairpinning); a second STUN
  server of the Internet (nothing to gain over the first, and a second outside party).
- **The grant for peers.** Peers are at addresses nobody knows in advance, so their UDP goes
  wherever the grant reaches, and the grant also decides whom the box hears. `--meet` grants
  public addresses (`any`); the box's own LAN only when the person names its prefix, as
  `--way-out any,192.168.1.0/24` (the existing syntax; a word `lan` would need the machine's
  interfaces, which the standard library does not list, so a dependency or unsafe code); the
  loopback only by `loopback`. A box therefore offers: with `loopback` alone, `198.51.100.1` at its
  host socket's port; otherwise its LAN address (the uplink's answer) and, with `--stun`, its
  public address. It accepts and reaches only candidates inside its grant: a peer's LAN address
  is refused unless the LAN is named, the loopback unless `loopback` is. `brambled`'s README has
  the table of cases (two boxes on one machine; on one LAN; at two homes with endpoint-independent
  routers; a home whose router maps per destination) and what the person sees in each.
- **What the person sees.** Without `--stun`, at start: `host meet no STUN server: this box offers
  its peers only the address its own router sees, ... Boxes and tabs at other homes do not reach
  it: give --stun <host>:<port>, a STUN server of the Internet`. The meeting device's own stdout
  lines now reach the console (`host <device> <line>`, for the box's own devices: about 8 lines of
  `pace.rs`), so its peers say per server `peers-gathered server=<s> mapped=<address>
  candidate=<line|same>` or `peers-ungathered server=<s> tries=4: no answer; the link does without
  it` (`lookup=failed` for a name that found nothing), and a link that ends without a channel says
  `peers-unlinked offered=<addresses> heard=<addresses>: no pair of these candidates worked ...`,
  with why (routers that give every destination a port of their own, at both ends, need TURN, which
  a box does not have; an address the grant does not name is neither reached nor heard). str0m's
  ICE gives a link up (`Disconnected`, "no possible pairs") once every pair failed, so this line
  comes by itself; a link that never heard a candidate stays checking and says nothing (open).

**The checks** (loopback only; no real STUN server).

- `crates/brambled/tests/meet.rs`: a STUN responder of the test's own on `127.0.0.1` answers as a
  server on the boxes' shared network would, with the port it saw and the loopback named as the
  boxes reach it (`198.51.100.1`); box 1 is given `--stun 127.0.0.1:<its port>`, box 2 a silent
  responder's, box 3 none. As observed (one run): box 1 said `host m0 peers-gathered
  server=198.51.100.1:40843 mapped=198.51.100.1:57874 candidate=same`, and the responder had seen
  `127.0.0.1:57874`: the server saw the uplink's host socket, and the uplink's own answer, which
  came first, had named the same port (`candidate=same`: one candidate), so one host socket served
  both destinations. Box 2 linked 0.98 s after its root, by the uplink's answer alone, and said
  `host m1 peers-ungathered server=198.51.100.1:41851 tries=4: no answer; the link does without
  it`; the silent responder heard 4 requests. Box 3 said `host meet no STUN server: ...`. Then as
  in 11.9: the keeper's contact, each `up`, a value read across. A second run: `mapped=` port
  52209, the same `candidate=same`, box 2 linked in 1.03 s, the value read across in 1.77 s
  (11.9: 1.04 s and 1.75 s). The check takes about 52 s.
- `bramble-peers` (natively and as wasm): several servers asked at once and each answer a candidate,
  a silent one given up after four tries and holding only the end; the same address from two
  servers one candidate; a server being looked up holding the end; two links that never reach
  each other ending without a channel, each knowing what it offered and heard (ICE gave up 18.75
  s after the offer, in the test's time);
  any candidate line taken without harm.
- `bramble-box`: the server before the uplink's, the loopback at its inside address, a name alone
  adding the name service and its rule; what `Stun::parse` takes and refuses; the law that what it
  reads says itself as text that reads back, with no space, comma or `=`.
- `brambled`'s `way_out` unit test, the grant case by case: `any` reaches public addresses and not
  the LAN or the loopback; `any,192.168.1.0/24` that prefix and no other private one; `loopback`
  the loopback only; a STUN server at an address that address and port alone (on the loopback or
  the LAN); by name nothing added.

**Untried, and how a person tries it.** Nothing here crossed a real router, a real STUN server, a
name given to `--stun`, or two machines.

1. Two homes: on each machine `brambled --dir <dir> --box 1 --meet <relay URL> --stun <a STUN server
   of the Internet>:3478`, then `brambled ctl <dir> enter <key file>` with one key file; each
   console should say `peers-gathered server=<the server's address> mapped=<its public address>`,
   then `door keeping` on one and `door ... links=` on the other, the other box `up` in `health`;
   `put x y` on one, `get x` on the other.
2. One LAN, two machines: the same with `--way-out any,<the LAN's prefix>` on both; the uplink's
   answer names each LAN address and the pair over the LAN should open.
3. A router that maps per destination: the same as 1 behind it; expected `peers-unlinked ...` on
   both after ICE gives up (if the other end maps independently and filters by address only, a
   link may still open).

**Host code** (`brambled`, without tests, comments and blank lines): about 60 lines added and 10
removed. `--stun` and its grant about 30 (`way_out.rs` about 20: the grant's `allow_ports`,
`host_loopback`, the parse's words; `main.rs` about 10), the console's words about 20 (`meet.rs`),
the box's own devices' lines on the console about 7 (`pace.rs`), `fabric.rs` 2. The parse and
the setting are `bramble-box`'s; the asking, the lookup and the words of a failed link are
`bramble-peers`', a component. 10.5 has the rows.

**The hand-back tier** (code at `448d87a`, in a Linux guest): fmt; clippy of the workspace, of
`brambled` with `probe`, of `bramble-peers` for `wasm32-wasip2`; `xtask build`; rustdoc with
warnings denied; `way_out.rs` with `probe`, 3 passed; `bramble-peers`' tests as wasm; `pack.sh
components` built and from a full build, equal manifests (`34eefa8c...`), two archives,
first-five, `check-install.sh`, shellcheck; `--test meeting`, 4 passed. `cargo test --workspace
--no-fail-fast` (`main`: 750 passed, 0 failed, 40 ignored) ran three times, 759 tests each, and
each run had failures that are not this branch's: the first, started under `nohup`, failed
`leave.rs`' SIGHUP check (its box 1 inherited SIGHUP ignored; in the foreground the binary
passes, 3 of 3); the second ran after `pack.sh`'s `--without-image` build had replaced
`target/components` (`--test terminal`: its image missing); the third, after a full build, 758
passed, 1 failed, 40 ignored: `bramble-gossip`'s property `claims_and_joins_converge` (untouched
here) failed once on a drawn input (`laws.rs:76`, `6 on 7` seen `Down` where `Up` was due;
minimal input: nine members, edges 0-1 0-2 0-3 0-5 1-3 1-8 2-4 2-7 3-4 4-7 5-6 5-8 7-8, noise
`[3532615715, 1353014848, 2783526468, 507320372, 233599401, 1274552610, 2418441533]`, picks
`[3077948838, 1572923641, 2073530538, 541465764, 1686912376, 2344638538, 2436325318, 1444142319,
510716641, 4223094406, 2853050304, 3229061029, 2995779751, 3238309814, 109360263, 242804119]`),
passed in the two runs before and three times alone since; open, for the gossip's owner. Every
test of this branch passed in every run.

**What is open**: TURN; a box linked to a tab (a browser hides its host address behind an mDNS
name, which `bramble-webrtc` drops, so on one LAN the browser must reach the box's LAN address);
a link that hears no candidate at all says nothing and waits (the meeting's to bound); a check
across two machines; the scenario's servers are still one (`--test meeting` gives one server,
the stand-in Internet's).

### 11.11 Stage (b2), the page's node meets (eleventh and thirteenth builders, 2026-12-07)

Branch `r11-m` (from `r11-k`, from `main` at `53a224a`). Behind the build's switch
`BRAMBLE_MEETING=device`, a tab that expands meets through its own node, as `brambled --meet`
does (11.9): its box 0's node starts its HTTP edge device `x0`, its meeting device `m0` and its
home router `h0` through its fabric, and the page serves only what a browser alone has. Off by
default: the page's own door (`door.ts`, `passkey.ts`) is still what ships.

**Built.**

- **`bramble-http-fetch`, the tab's edge adapter.** The kit serves `wasi:http` 0.2 only, and
  serving 0.3's resources from JavaScript would be a second implementation of them. So the edge
  image plugs a component that exports `wasi:http/types`, `wasi:http/client` and
  `bramble:http/websocket` (`bramble-http-exports`' code) and imports two calls with no `wasi:http`
  type in them: `bramble:http-fetch/fetch` (a request whole, its answer whole within the node's
  bounds) and `bramble:http-fetch/socket` (WebSockets by number, a message at a time).
  `bramble-http-exports`' `Way` gained `socket()` for a host that carries a WebSocket's messages
  itself (`HostSocket`). The first form left `bramble:http/websocket` to the host; that interface
  uses `wasi:http/types`' `error-code`, so the image imported `wasi:http/types` from the page and
  every request died with "unexpectedly undefined instance import 'Request'".
- **The node takes a plain `http:` relay at a loopback host** (`localhost`, `127.0.0.0/8`,
  `[::1]`), as the meeting and the page's build already did: the checks' relay. `https` stays the
  rule elsewhere. Before, the node refused the rule and stopped.
- **The page's glue**: `web/src/meet.ts` (287 lines; the Worker: `fetch`, `WebSocket`, the peers
  by messages, the real wall clock and random bytes, the meeting disk's images), `web/src/peers.ts`
  (96; the main thread's `RTCPeerConnection` with the three negotiated channels),
  `web/src/mark.ts` (110; the replication mark from the meeting's lines, and the mark's words,
  moved from `passkey.ts`). For 10.5's table: 493 lines of TypeScript glue on this path, against
  `door.ts` (592), `signaller.ts` (342) and `passkey.ts` (225) it replaces once (c) is done.
- **The replication mark, a stopgap** (the orchestrator's decision, 2026-12-07). The node cannot
  say whether an object has a copy at another place that is up: `bramble-store` knows which boxes
  should hold an object (placement), not which copies arrived. `Link::holds` is filled only by a
  `status` answering this box's own offer, and a box offers only what it holds and is not a holder
  of, or a put still waiting for `safe` (`crates/bramble-store/src/store.rs`, the `(!mine ||
  waiting)` test in the confirmation pass); `changed_view` clears it on every change of members or
  health (decision 0031, finding 1). So a chosen holder never learns that the other holders hold
  their copies. Instead, as the page's own door did: the page writes what its boxes hold under the
  key `held` of `m0`'s disk (`bramble-held/1`, then the door's canonical `held` line, at most
  `MAX_HELD` hashes; `bramble_meeting::encode_held`), beside the root, with `wn_disk_export` and
  `wn_disk_load` between steps; the meeting rereads it every 2 s, tells each open link when it
  changed and each link as it opens, and journals what each linked place said
  (`meeting-held link=... open=yes|no name=... count=... hashes=...`), **per link** (two places the
  door has not named are both `?`: merged by name, a tab would count copies of a place that left),
  a closed link said gone. `mark.ts` weighs the mark from those lines with `door.ts`' rules (alone,
  closed within 20 s, moving), and `main.ts` draws it, guards `beforeunload` while starved and asks
  before ending the run. A text the meeting cannot read is said once and not told.
  - **Its limit.** A place that writes nothing counts as holding nothing, the safe undercount: on
    `brambled` nothing writes the key in this slice, so a box sends no `held`, and a tab whose only
    other place is a box shows the mark starved and asks on close.
  - **How it ends.** For a one-box place, the meeting asking its own node what it holds (a later
    slice decides). For good, **the store's holders confirm each other**: a chosen holder offers
    (or asks for a status of) each object it holds to the other chosen holders after each change of
    view, so that `Link::holds` says which copies arrived; then the node itself answers "held at
    another site that is up" (members, sites and health it has), a box's console can warn and
    confirm a close as the page does, and the page reads the node's line instead of the meeting's.
    Its costs: an offer and a status per object per holder pair after each view change, and every
    scenario's journals change. Written so that it can be a rung.

**Verified** (Linux guest, the tester's runs):

- At `0644ab0`, the default path: `pnpm test` 186 passed, `test:tabs` 23, `test:signaller` 34,
  `test:passkey` 45 (baseline at `4027f34`: the same).
- `cargo test -p bramble-meeting` 13 passed, 1 ignored; `cargo test -p bramble-node --lib` 137;
  wasm clippy of node, meeting, fetch, edge, exports, out: clean.
- `test/meeting.mjs` at `0644ab0`, 13 passed, 2 failed (31 s after the pages loaded), on the new
  path: tab a's `m0` reads its root; a request (`GET` Info `200`) and a WebSocket (`101`) of the
  meeting device through `n0`'s out side, `x0` and the page's `fetch` and `WebSocket`; tab a keeps
  the door; tab b (a context that shares nothing) imports the key, calls and links (the browsers'
  own peer connections, three channels); tab a keeps a link to b; b's meeting gives its node the
  keeper's contact (`200`); every box of each tab lists and sees up every box of the other (6
  members); one map; a note written in each tab is read in the other; both marks say replicated
  (`mine 3, only 0`); tab a, replicated, closes without being asked. The two failures (tab b's
  starved mark, and its close not asked) were the check closing tab b before the mark and its
  guard were drawn (each second); the check now waits for the drawn mark, and the held sets are
  per link (`622338f`): **not yet rerun**.
- **Measures** (one run): from tab a's key copied to its door kept 5,822 ms; tab b's key imported
  to linked 1,265 ms, to one mesh 2,125 ms (the page's own door: 0.15 to 0.55 s to linked); what
  the page fetched on expanding: 37 files, 2,812,355 bytes. Not measured: the proof of work at 10
  and 16 bits (the check's relay runs without `--public`), each image raw and compressed apart,
  the page's total against the baseline's 49,128,112 bytes.

**Open.**

- The rerun of the meeting check at `622338f` and of the default path's four; `cargo test
  --workspace`, the workspace clippy and rustdoc at this head.
- **Session sockets closed idle.** Two of tab a's relay WebSockets were closed `1001` with one
  message in and none out (`ws-out ... closed=1001 messages=1/0`): the node's out side closes a
  WebSocket with nothing either way for 120 s with `1001` (`forward.rs`, `SOCKET_IDLE`). Not
  confirmed by the lines' instants. The meeting sends its text ping (`{"type":"ping"}`) only on the
  doorbell (`session.rs`, `Bell::Keepalive`), not on a session (`Connect`) socket; if the binding
  asks for it there too (every 15 s at most), the meeting should send it and the bound then counts
  it. The meeting reopened and went on.
- `test:passkey`'s own assertions on this path (its helpers read `door.ts`' state shape;
  `window.bramble.door()` gives `phase`, `keeper`, `links`, `mesh`, `replication` on this path,
  not the rest).
- (c): the switch removed and `door.ts`, `signaller.ts`, `passkey.ts`' door, `lines.ts` and
  `owner.ts`' root text deleted. Waiting for the owner: the paths of decision 0058
  (BroadcastChannel and by hand: `tabs.ts`, `edge.ts`, 766 lines) have no relay and do not fit the
  meeting device; they stay as they are.
- The signaller root's text made by the Rust code (`bramble_owner::encode_root` as wasm) in place
  of `owner.ts`' copy: not started.

### 11.12 A tab and a box of one key, one mesh (fourteenth builder, 2026-12-07)

Branch `r11-n`, from `main` at `6925427`. The rung's goal, shown on one machine: a `brambled`
box and a browser tab of the same owner key meet at a relay, link, and are one mesh.

**What the two stacks needed of each other** (trials first, one box and one headless Chromium tab
of the page built with the switch, one key, no STUN server, no browser flag):

- **Descriptions and DTLS: nothing.** With `main`'s code the tab offered (one `m=application`,
  mid `0`), str0m answered (`a=setup:passive`, `a=mid:0`, `a=sctp-port:5000`,
  `a=max-message-size:262144`) and Chromium took the answer without an error; once ICE had a pair,
  DTLS (str0m's pure-Rust crypto through dimpl against the browser's), SCTP and the three negotiated
  channels opened at the first try. The box's trickled lines (`... typ srflx raddr 0.0.0.0 rport 0
  ufrag ...`) and the empty end of candidates are taken by Chromium as they are.
- **The `sdpMid`.** When the box offers (it calls a tab that keeps the door), str0m names its one
  mid at random; the page added every candidate with `sdpMid: '0'`, which Chromium would refuse
  for such an offer. `peers.ts` now adds a candidate by `sdpMLineIndex: 0` alone: the one m-line
  there is, whoever offered. Not observed failing; the check's links are all the tab calling.
- **The address, and nothing else.** With `main`'s code Chromium went `checking`, then
  `disconnected`, `failed`: the box offered `198.51.100.1:<port>` (its uplink's STUN answer with
  the loopback granted alone), an address no browser reaches. With that one address rewritten to
  `127.0.0.1` (by the page, in the trial only) the tab linked 1.26 s after the import and was one
  mesh of four 1.89 s after it; Chromium's chosen pair was `local prflx / remote srflx
  127.0.0.1:<port>`.

**Built.**

- **The loopback alias, in one place** (`bramble-peers`, `Link::loopback_at`). A box whose host
  grants the machine's loopback is described with `app.bramble-peers.loopback=198.51.100.1`
  (`bramble-box`, only when `Uplink::host_loopback`). Its links offer a candidate at that address as
  `127.0.0.1`, and take a candidate heard at `127.0.0.1` as `198.51.100.1`; str0m sees only the
  inside view, and the console's `peers-gathered mapped=` keeps it (what the server saw). Two boxes
  on one machine now offer each other `127.0.0.1` and translate it back: `--test meet` passes as
  before. Without the setting nothing is rewritten. Its other face, said in the README: a peer of
  the key can make the box send ICE checks (STUN requests, nothing else) to ports of the machine's
  loopback, and only where the person granted the loopback by name. Not chosen: rewriting in the
  page (a second place that knows a box's inside view, and wrong for a box-to-box link); setting
  the uplink's `stun-address` to `127.0.0.1` (the box's other peers on the machine, boxes, reach
  the loopback only through the alias, so the translation would still be needed on receipt).
- **The tab's address**: the tab offers one host candidate, an mDNS name, which `bramble-webrtc`
  drops; the box learns the tab's address from the tab's first check (peer-reflexive) through the
  uplink, whose loopback grant lets it in. Nothing to build.
- **What a box holds** (the short road of 11.11, a stopgap): the node's out side answers `GET
  /held` to its own devices (the system segment only; refused `403` from anywhere else before a
  byte is read), the hashes its store holds on disk, one per line, ascending, at most 1,000, not
  journalled. A meeting device given `app.bramble-meeting.held=node` (`brambled` sets it: a box that
  meets is a place of one box) reads that every 2 s (since 0110, waits there until it changes) instead of its disk's `held` key and tells its
  links as a tab's meeting does. A tab whose only other place is a box then says replicated once the
  box holds a copy of everything it holds. It ends as 11.11 says: when the store's holders confirm
  each other.
- **One relay for both, in the check**: the page's relay (the standalone relay of the pin, plain
  `http:` on loopback, as the page is built for it) and, in the check's own Node process, a TLS
  front on another loopback port with the made-up authority of
  `components/bramble-http-client/tests/tls`, piping bytes to the relay. The box reaches it as
  `https://198.51.100.1:<port>` with `--way-out loopback --roots ca.pem`. Not chosen: TLS in the
  relay (not ours), or `meet.rs`' own relay for the page (a second relay to keep in step).
- **The check**, `web/test/meeting-box.mjs` (`pnpm run test:meeting-box`): box A and box O (another
  key) from `brambled key new`, each entered by `ctl enter`; tab a imports A's key, links, one mesh
  of four (the tab's three boxes and A, each seeing the others up), one shared map (A's `map` digest
  equal to the tab's), the note written in the tab in A's store (`object-get`, its hash the tab's
  `stored` hash, A's copy taken), a value put on A read on the tab's box 0; the tab's mark
  replicated, its close unasked; A alone keeps both; tab b, opened afterwards, imports the key, links
  to A, gets the note and the value back, replicated; A stopped, tab b starved (`alone`), asks on
  close and stays; O never linked. The check stops what it starts (`children.mjs`).
- **Host code**: `brambled` 7 lines (`fabric.rs`: the meeting device's one setting); TypeScript:
  one call changed in `peers.ts`, and the check. The rewrite is `bramble-peers`' (a component), the
  setting `bramble-box`'s, the endpoint the node's.

**Measured** (one run, `b4-check.log`, 25 passed, 0 failed, 45 s): from tab a's key imported to
linked to the box 1,355 ms, to one mesh of four 2,005 ms (two tabs, 11.11: 1,467 and 2,334 ms on the
baseline run); tab b's key imported to the note shown, got from the box, 3,029 ms.

**Untried, and the exact steps a person would take.**

1. **A box and a browser on two machines of one LAN.** On the box's machine: `brambled --dir box
   --box 1 --meet <relay URL> --way-out any,<LAN prefix>` (the prefix from `ip addr` or `ipconfig`,
   the host part zeroed, as `192.168.1.0/24`), then `brambled key new my.key` (or a key file
   downloaded from a tab) and `brambled ctl box enter my.key`. On the other machine open the page
   (built for that relay) and import the key in "Expand mesh". Expected: the box says
   `host m0 peers-gathered server=10.255.255.2:3478 mapped=<its LAN address>:<port>`, the tab's
   door `in ... Called`, the box `door keeping ... links=?:Kept`, then the tab's boxes and the box
   `up` in each other's health; `put x y` on the box, `get x` typed to a box of the tab. If the
   link never opens, the box says nothing (it never heard a usable candidate, 11.10's open point);
   the tab's address the box should learn from its checks, which the LAN grant must allow.
2. **A box at home against the public page.** `brambled --dir box --box 1 --meet
   https://siggy.example --stun <a STUN server of the Internet>:3478`, the key entered as above; the
   public page, at a phone on mobile data, imports the key. Expected: `peers-gathered` for both
   servers, the second naming the home's public address; the phone's browser offers its own
   server-reflexive address only if the page gives it a STUN server (it does not today: then the
   box learns the phone's address from its checks, which reach the box only if the home's router
   maps independently of the endpoint and the phone's checks pass its filter after the box's own
   went out).
3. **A hard router** (one that maps per destination) at the box's end: as 2; expected `host m0
   peers-unlinked offered=<...> heard=<...>: no pair of these candidates worked ...` after ICE gives
   up, and no link: TURN, which neither end has.

**What is open.** The three above; the box offering (a tab keeping the door, a box calling) is
covered by the `sdpMLineIndex` change but no check makes the box call a tab; the page given a STUN
server for its own reflexive address; the stopgap's end (the store's holders confirming each
other); a box at another site label than `brambled`'s unlabelled one (section 4).

**Seen once, not explained: a 429 in `test:signaller`'s host page.** In the hand-back tier at
`6d95d37` (the default build, relay port 47943), `test:signaller` had 33 passed and 1 failed:
`[FAIL] no page errors in the host page Failed to load resource: the server responded with a status
of 429 (Too Many Requests)`. Ten runs since, at `59a3f87` (`main` merged), 34 of 34 each: once in
eleven runs. On `main`'s tree it was not run ten times (no tree of `main` built with a loopback
relay was at hand). What is known: the relay in that check runs, for its last part, with
`--public`; it counts rings per room and role (six a minute) and refuses the rest with `429`
(`rate_limited`), and every page of the check reaches it from the one loopback address, so any
limit it keeps per address is shared by all of them. The check itself provokes 429s in its step
"two pages open the invitation at once", and expects them there for the two joining pages
(`join-x`, `join-y`), not for the host page that waits for them. Which request of the host page was
refused, and in which step, is not known: the line names neither. Nothing of this slice runs on
that path (`peers.ts` is loaded only on a page built with the switch; the node's out side, where
`GET /held` lives, exists only on a node with a meeting device). The check now keeps each page
error with the resource it names, the time, and the check made before it, so the next occurrence
says which request it was.

### 11.13 A box calls a tab; the line a visitor types; `--meet` on Windows (fifteenth builder, 2026-12-07)

Branch `r11-q`, from `main` at `7c507ca`. What a visitor will do: open the page, make a key there
and download it, then install `brambled`, start a box that meets and give it that file.

**A box calls a tab, checked** (`test:meeting-box` part 6). Tab c makes its key and downloads it
("Expand mesh"), so it keeps the door; box C is started afterwards and entered with the file; the
box calls, so str0m offers (its mid named at random, which 11.12's `sdpMLineIndex` change covers)
and Chromium answers. One mesh, a note into the box's store, a value from the box read in the tab,
the tab's mark replicated. Measured (Brief 15, two runs): from `ctl enter` to linked 952 and
744 ms, to one mesh 1,800 and 1,804 ms (one earlier run 5,383 ms to linked, before the timing line
below existed: not explained).

**The downloaded file.** A browser saves it readable by others (mode 644 on Linux), and `ctl
enter` refuses it, naming the file and `chmod 600 <file>` (the rule of 11.9, kept). The check
asserts the refusal's words, then does what the visitor is told. On Windows there is no mode check
(the file's access is its folder's); a downloaded file is taken as it is, with a CRLF ending.

**The line a visitor types**, for a browser on the same machine and a relay on the Internet:
`brambled --dir box --box 1 --meet <relay URL> --way-out any,loopback`. Before this slice it did
not link: with the loopback and anything else granted, the uplink's STUN answer named the
machine's LAN address (`10.89.7.2` in the guest), the box offered that, the browser's checks came
from it, and `any` refuses private ranges, so the box never heard them (Brief 10). Decided: the
uplink names the loopback's alias whenever the grant names the loopback and none of the machine's
own networks (`Grant::peers_at_loopback`, `bramble_box::Uplink::peers_at_loopback`, which was
`loopback_only`). With a LAN prefix named as well, the LAN address, which a browser on this
machine reaches too, and the LAN grant lets its checks in. Not chosen: offering both the alias and
the LAN address (the uplink's host socket is bound to `0.0.0.0`, so the alias at the same port
would reach it, but with no LAN named the LAN candidate is useless, and with one named it serves
both). The unit tests: which grants put the peers at the loopback; `any,loopback` reaches public
addresses, names and the loopback, not the LAN; its wiring has the relay's rule, the alias as
`way-out.loopback` and `stun-address`, `app.bramble-peers.loopback` and `held=node`. The check runs
box C with exactly that grant (the relay on the loopback, no STUN server). The orchestrator's run
against the real relay with `main`'s code reached it, its name looked up and TLS with Mozilla's
roots, and kept the door; its sockets were then refused `401` because that machine's clock was 4
minutes behind (the box said so).

**A crash, found and fixed.** In the first trial of part 6 the box's meeting device trapped:
`device-crashed message=wasm trap: cannot block a synchronous task before returning`, and the box
ran on without it, silent. The meeting, giving up a link, drops its peer; the peer's resource drop
is a synchronous call, and dropping the socket's receive still in flight there cancels it, which
waits for the netstack: the component model traps. Then a dropped peer's calls in flight were kept
and dropped by the next peer's `next`, an asynchronous call (`bramble-peers`' glue); since 11.16 the task
that drives the link drops them. Shown on the
path that trapped (the door giving calls up, the relay refusing sockets `429`): six peers dropped
in one trial, three runs, no trap. And `brambled` now treats `device-crashed` of one of its own
devices as it treats one it cannot make: it says `host failed device=<d> crashed message=...` and
stops.

**A link that never opens says so.** Whether a link ends by itself or its meeting gives it up
first, it says `peers-unlinked offered=<...> heard=<...>: <why>` once (a dropped link's words are
said by the task that drove it, or by the next peer's `next`, since writing may wait). With nothing heard, the words say what to
grant: a browser offers only an mDNS name and is learnt from its checks, which reach the box only
from an address its grant names. `bramble-peers` also gives a link up 30 s after its making
(`GIVE_UP`): measured, an offering end that hears nothing ends by str0m's DTLS handshake timeout
(25 to 28 s, by its random retransmissions) and one that hears a candidate never answered by ICE
(18.75 s), but an answering end that hears nothing never ends by itself (run with the bound at
3,000 s: it ran to 3,000 s). The test states the law: over no later than the bound. Checked in
`test:meeting-box` part 7: box D, granted a LAN that is not the machine's (`any,loopback,
192.168.77.0/24`), says `peers-unlinked offered=10.89.7.2:<port> heard=none`, keeps its meeting
device, runs on, and the tab never links.

**Seen, for the meeting's owners** (not changed here): in every run box C's socket 4, opened first
at the door, is refused `429`, and the call goes on and links; by its number and the meeting's
code it is the doorbell's listen subscription, which the relay refuses while the tab holds the
room's (not confirmed by a line naming it). In the failing trials the box opened four or more
further sockets, each refused `429`, as its door retried. A visitor's box meets the public
relay's limits the same way. Tab b's time from its key to the note got back from the box varied
from 2.6 to 7.3 s between runs; the logs do not break it down.

**`--meet` on Windows** (the owner's machine: the host, Rust only, components copied from the
Linux build, as wasm they are the same): `cargo build -p brambled`; `cargo test -p brambled --test
meet` 2 passed (57 s); `cargo test -p brambled --features probe --test way_out` 3 passed. Not
exercised there: `meet.rs`' key file mode (`cfg(unix)`), and `ctl enter`'s mode check, which has
no Windows half. No test depended on the wall clock (`meet.rs`' relay runs on the same clock).

**Host code**: `brambled` about 25 lines (`way_out.rs`: the prefix test and `own_network`, about
15; `fabric.rs`: the crash words, about 8). `bramble-box`: a renamed field.

**Open.** The other order with the public relay and a real browser at another machine (untried,
11.12's steps); a box whose LAN is named and a browser on the same machine (reasoned, not run);
TURN; the meeting's `429`s above; tab b's varying time.

### 11.14 The public page on the shared code, and "Take it home" (sixteenth builder, 2026-12-07)

Branch `r11-p`, from `main` at `7c507ca`. The owner: publish R11 so that a visitor can try a tab
and a box: install `brambled`, run a box that meets, import the key in the public page, one mesh.

**The published page is the switch's.** `public/.github/workflows/pages.yml` builds with
`BRAMBLE_MEETING=device` beside its relay and STUN server, and the public CI's `page` job builds
exactly that page (the same three settings) and runs `pnpm test` on it, which expands no tab and so
contacts neither. A local build without the variables is the page as before (the page's own door);
the switch and that door stay in the tree until a later slice removes them, and whether decision
0058's relay-free paths stay is the owner's open decision. Both builds keep every check of the page
(below).

**What `test:passkey` asked of the new path** (it had never run on the switch build; at `7c507ca`
17 passed, 5 failed, then it crashed waiting for the control):

- facts the page's own door gives and the new path did not: the tab's mesh mark (`fingerprint`),
  its name at the door (`tab`, from the meeting's `at the door as <name>`), each link's other end;
  `window.bramble.door()` now gives them, and gives the state as last drawn, not fresher than the
  mark on screen (the check had read `replicated` in the facts while the mark still said starved);
- what the new path did not do, the close rules (decisions 0063 and 0064): a hidden tab's boxes now
  say `leave` on the new path too (`pagehide`), and a link whose other tab closed is heard at once:
  a data channel that closes ends the peer (`peers.ts`), where the browser says `failed` only many
  seconds later, so the remaining tab's mark turns starved and its close asks.

**Sockets closed idle: found, not fixed (open).** In the page's meeting check a tab keeping the door
alone has some of its WebSockets closed by its node's out side at the 120 s idle bound (`1001`, one
message in, none or one out); the meeting opens new ones, and a tab that calls after 135 s still
links. The meeting now names each socket's end (`the doorbell's listen (socket N) ended: ...`,
`a session's connect (socket N) ended: ...`), and the check prints them (a `[note]`, not a check).
What the lines showed (tab a alone 135 s, the standalone relay on loopback): three of five were
the **doorbell's listens**, whose keepalive (the binding's text ping) should go out every 30 s
and did not, and two were **session connects**. Tried and taken out, each shown not to help by the
same run: a 30 s ping on every open Connect (a connect still closed with `1/0` and one with `1/1`),
and closing sockets the place let go while they opened (every closed socket turned out to be one the
meeting still knew). A scenario of a second place 150 s after the first passed without either (its
sockets never sat idle), so it showed nothing and was dropped. Both kinds failing to send on time
points at the meeting's timers on the page (its deadlines are wall-clock milliseconds, its waits
the run's paced virtual clock), not yet confirmed. What it costs a visitor today: a keeper's
doorbell is down for a moment while it is reopened, and a caller that rings in that moment rings
again; nothing seen lost. The next step: print each timer's due instant and when it fired.

**A clock the relay refuses, said where the visitor looks.** The meeting already measures its offset
from the relay's `Date` (exposed to browsers by the relay) and says it in its own words; the page now
shows those words (`This machine's clock is N minutes behind the relay's ...: set the clock right.`)
in the Expand mesh dialog's line and sets the control's dot to trouble, until a link opens. The run
signs by the page's clock (`Init.wall`), not the Worker's, so a tab has one clock. The meeting check
opens a tab 10 minutes ahead and one 10 minutes behind. Not built (the owner's to decide, as it
touches the signaller's protocol): signing by the relay's time instead, which would not fail at all;
it would give up the relay's freshness check as a check of this machine's clock, and let a relay set
the clocks of the places that meet through it.

**"Take it home"** (the owner: "slim down the prose ... straight to the point: do this to set up a
node and connect"). One line of words and three steps in the card: install (per system, as before);
on a page built with a relay, start a box that meets at that relay
(`brambled --dir box --box 1 --meet <the page's relay> --way-out 'any,loopback'`), and enter it with
the key file the tab's Download key saves (`chmod 600 bramble-owner-<mark>.key && brambled ctl box
enter bramble-owner-<mark>.key` on macOS and Linux, since `brambled` refuses a key file others can
read; without `chmod` on Windows). `home.ts` fills in the page's relay and the tab's key mark; the
lines are the public README's ("A box and your tab, one mesh"), which `test/home.mjs` compares them
with. The preview, loopback-only, not-encrypted and "cannot reach each other yet" words are gone
from the page (the README keeps its cautions). The way-out is quoted because PowerShell may split
an unquoted comma.

**Not done.** The signaller root's text from the Rust code: not small. The page has no wasm build
of `bramble-owner`, and the text alone would not remove the copy: `owner.ts` also derives the root
(HKDF of the owner secret), so the text and the derivation move together, with a page artifact of
their own (xtask, `build.mjs`), in a slice of their own.

### 11.15 The doorbell's admission (seventeenth builder, 2026-12-07)

Branch `r11-r`, from `main` at `b4e0422`. Against the published relay every box's doorbell listen
was refused `402` (`the doorbell's listen (socket 4) ended: AdmissionRequired`, sixteen times in
about ten seconds on one box), and a box calling a tab linked in 6 s against under one on the
loopback relay.

**The relay's policy.** The published relay's Info (read once, by hand) asks proof of work of a
Connect (16 bits) and of a Send (10 bits), no Admit and no grants. siggy's client admits a Listen
as a Connect and a Ring as a Send (`PowProvider`: `Op::Connect | Op::Listen` take the connect bits,
`Op::Send | Op::Ring` the send bits). The meeting built its Listen and its Ring with no offers, so
on a relay that asks proof of work of a Connect the doorbell never listened.

**Reproduced without the published relay.** The page's meeting check now starts its loopback relay
with `--public` (proof of work for every Connect, Listen, Send and Ring, 18 and 10 bits), and asks
that no socket of either tab be refused for its admission. At `0232b05` (the check, without the
fix) tab b never linked to tab a within 120 s, and 24 listens of the run ended `AdmissionRequired`.

**Fixed** (`77cb45f`): a Listen takes the policy's connect offers and a Ring its send offers; a
Listen asked for before the policy is known waits for the relay's Info, as a Connect does; a Ring
refused for its admission is made again once with the refusal's offers, as a Send is; a Listen
refused for it asks the policy again, once a meeting (a refused upgrade carries no offers, to a
browser least of all), and the doorbell's own backoff decides when it tries again. With it, at the
same check: no socket of either tab refused for its admission, tab b linked 1,468 ms after its key
(1,265 ms in 11.11, against a relay that asked nothing), one mesh 2,353 ms after it.

**A refused listen does not hammer.** Each meeting's doorbell backs off (siggy's: 1 s, doubling,
each 0.8 to 1.2 times, to 60 s), but the door makes a meeting for every call and check, each with a
fresh doorbell: a calling tab whose listens are refused for good (its clock ten minutes ahead) had
14 end in its first minute at `0232b05`, and 13 with the admission fixed. The place now counts the
listens of all its meetings and holds back the seventh in a minute, refused to its meeting as the
relay would (`429`), so that meeting's doorbell backs off; it says `a doorbell's listen held back`.
The check counts the listens that reached the relay in the skewed tab's first minute: six reached
it and were refused, fourteen were held back (`1e258ce`); a law of the meeting says the same of a
place whose every request and listen is refused, over five minutes. The place still *asks* for
twenty listens a minute while it cannot meet: its door calls at the door, hears nobody (its call is
refused), and calls again in a new meeting, each with a doorbell that subscribes at once, about
every three seconds. A door that cannot reach the relay should space its calls out as the doorbell
spaces its listens, and its meetings should share one doorbell rather than one each; not changed
in this slice (the door is `bramble-door`'s), and written here so that it can be a rung.

**The caller's `429`** (seen in `test:meeting-box`): a caller listens too, by the doorbell's design
(each side rings the other, `doorbell.md` §6.2: a doorbell listens while it wants contact, whatever
its role). Its listen in the door's room is refused `RateLimited` when the place's meetings have
subscribed too often for that room and role: the door opens a new meeting, and so a new listen, for
every call and check. What it loses: that meeting's doorbell, until its backoff; the call goes on
by its Connect and links. The place's bound above keeps the place inside the relay's limit.

**The cost of the proof of work.** In a tab, from the key copied to the door kept: 5,786 and 5,802
ms with `--public` (18 bits for the Connect and for the Listen), 5,822 ms in 11.11 against a relay
that asked nothing: what a proof costs at each listen is below what that measure resolves, and the
logs give no finer time. In a box: not measured (`test:meeting-box`'s relay asks nothing).

**The idle closes of 11.14: not explained by this.** The listens closed idle there had been
admitted (the loopback relay asked nothing); their keepalive still did not go out. In the hand-back
run the 135 s note named four closed sockets, all doorbell listens and no session connect, where
11.14's runs had two connects among five; one run cannot say whether this slice changed that. The
cause stays open, as 11.14 says.

**Verified** (the guest, at `1e258ce` with its fmt, and `1b0a35a` for the meeting's tests): fmt;
clippy native and wasm; `cargo test -p bramble-meeting` 16 passed, 1 ignored, natively and as wasm;
`--test meeting` 4 passed; switch build: `test:meeting` 23/0 (`aKeyToDoorMs 5802`, `bKeyToLinkedMs
1469`, `bKeyToOneMeshMs 2145`), `test:meeting-box` 40/0, `test:passkey` 45/0, `pnpm test` 193/0;
default build: `pnpm test` 187/0, `test:signaller` 34/0; a plain build last.

### 11.16 One task drives a link (2026-12-28)

A file of 1.7 MB put on one of two native boxes ended the box that took it over their link; with
that mended, a series of files ended a box all the same. No check had carried anything large over
such a link. Two faults, both in `bramble-peers`' glue, where each `next` moved the link: it polled
the receive, the send and the timer that an earlier `next` had begun.

**The link was borrowed across calls that wait.** Dropping a timer in flight cancels it, which may
wait; the device was given its frames meanwhile, and they asked for the link too: `RefCell already
borrowed`, the meeting device ended, and the box with it. At the first file, in 3 of 3 runs. With
`641b2633` alone taken back (since it a link's timer is dropped as its deadline moves), none of 3
runs met this fault.

**A call in flight changed tasks.** Each `next` is a task of the component model, and one that
returned stays while calls it began are in flight. The following `next` took them over; if one had
just been answered, the older task was already woken for an answer that was gone, and wasmtime
50.0.1 ends the device over that (`BUG: delivering non-present event`). 51.0.2 lets such a task wait
on; the newest 50, 50.0.5, does not. Seen with a wasmtime that printed who took what, on one machine
and in no tree: the older `next` woken, its call taken by the new one, the end. Three runs of a
release build ended after 84, 144 and 156 MB, in files of 6 MiB one after another.

**Now one task drives a link** (`drive`, `bramble-peers`' `drive.rs`). The first `next` begins it,
it goes on after that `next` returned, and it ends with the link or as the meeting gives the peer
up. What it has in flight never leaves it, the link is borrowed for one step at a time and never
across a call, and a `next` waits for an event and nothing else. 11.13's list of what dropped peers
had in flight is gone: the task drops it, where a cancelling may wait.

**Its tests** play a device natively and as wasm (`drive/tests.rs`: every task polled only once
woken, every call in flight counted): each call polled by one task alone; what is asked while a
cancelling waits done, in order; a peer given up with a receive, a send and a timer in flight and a
`next` waiting, and a link that ends by itself: the task ended, every call and the socket let go,
the words said once. `brambled`'s `meet` puts a file of 6 MiB on one box, has it safe on both and
reads it on the other; by hand, `BRAMBLE_MEET_FILES=60` puts as many, one after another: 360 MB in
61 s, both boxes up (release build; one run, and two of a first form of the same). On the engine
itself: `brambled`'s `join`, whose keeper gives up open links one after another (none ended by
itself, the device ran on and opened the next), and a scenario cut off just before its link opens
(`meeting-cut-early`): each end says why once, and another link opens after the return.

**At rest** (0110's measure, a minute of a box that met another, on one machine one after the
other):

| | Before | One task |
|---|---|---|
| steps of the host's loop, the keeper and the other | 1,135 and 994 | 1,155 and 1,020 |
| fuel, millions | 567 and 470 | 584 and 483 |
| ... of the meeting device alone | 233 and 210 | 242 and 216 |

About 3 % more, one run of each; probably the task that is woken beside a `next`. 0110's gain stands
(3,300 steps, 790 and 670 before it).

**Not chosen**: wasmtime 51, or its change taken into a copy of 50. A component that hands a call in
flight from one of its export's calls to the next can still meet this; by reading, `bramble-peers`
was the only one of ours that did. The others keep theirs in the one task of their `run`.
