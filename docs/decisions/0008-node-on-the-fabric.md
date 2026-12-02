# 0008. The node on the fabric: a host loop, consumers on channels, a stand-in link

Status: accepted for the "node on the fabric" rung (`PLAN.md`, "The store and app ladder"),
part 1. Replaces the placeholder body of `components/bramble-node`. Its stand-in link (the handshake,
connections, liveness and dialing below) is replaced by 0021: `karyon_p2p` sessions over a
transport that proves node ids.

## Context

The machine (`bramble-gossip`, ADR 0006) and the seeded simulator (`bramble-sim`, ADR 0007)
exist; the node component was a placeholder (ADR 0001). This rung puts the machine in a WASI
0.3 component on wasmnet, so that simulated boxes claim, invite and join over real frames, and
checks the two simulators against each other. `karyon_p2p` does not build without a C
compiler (ADR 0005), so links are a stand-in on karyon's network layer, for the simulator
only. The node must be shaped as a framework that later consumers (a replicated map, a store)
register with.

## Decisions

### The node is a host loop plus consumers

```text
 bramble-node
 ┌────────────────────────────────────────────────────────────────────┐
 │ consumers   gossip; next a replicated map, a store  (gossip.rs)    │
 │ host loop   Host: inputs in, effects out, store writes in the call │
 │ links       (channel, bytes) on one connection per peer  (link.rs) │
 │ discovery   static peer addresses                   (config.rs)    │
 │ store       StateStore over bramble:node/state       (store.rs)    │
 └───┬────────────────┬────────────────┬──────────────────┬───────────┘
   karyon_net on    wasi:clocks      bramble:node/      stdin / stdout
   WasiTcp          wasi:random      state
```

- **`Host` does no I/O.** The glue (`component.rs`) hands it what happened (a connection
  accepted or connected, a frame, a close, a line on stdin, time) and carries out the
  `Effect`s it returns in order: dial, send a frame, close, print a line, stop. Everything but
  the glue is ordinary Rust, tested natively and inside wasmtime: the host loop is exercised by
  several hosts on an in-memory network (`host/tests.rs`), including duplicate dials, a box
  powered off and on from its store, and a split that heals.
- **Writes are not effects.** The host writes to the store through `StateStore` during the call
  that produced the `Persist`, and the interface is synchronous and durable on return. So a
  persist is durable before any send after it is even handed to the glue: the host contract's
  hardest rule holds by construction. If a write fails, the node stops (nothing more is sent)
  rather than speak from state a restart would not find.
- **Consumers.** A consumer has a channel on every link and a prefix in the store; it hears
  `link_up`, `link_down`, its channel's messages and `tick`, and answers with requests (send,
  close, persist, print) that the host carries out in order. Gossip is the first (`Channel 1`,
  prefix `gossip/`, one entry `gossip/stored`). Adding one is a value of a new type, a channel
  number and one more arm where the host routes; nothing else changes. The trait is crate-private
  until a second consumer shows what it must look like. *(Amended by 0010: the shared map is the
  second consumer; consumers now also own command words, and write and forget records by key.
  Amended by 0012: the object store is the third; consumers tell each other notes through the
  host, which delivers them in one fixed order.)*
- **Commands and events** (D14): `claim`, `invite`, `join <invite text>` on stdin; one line per
  event on stdout (`booted`, `reply`, `member-added`, `digest`, `health`, `joined`, `link-up`,
  `link-down`, ...; the table is in the crate docs). A command gets fresh random bytes from
  `wasi:random` (the nonce, the token id); so do the boot id and every link challenge.

### The link stand-in: karyon's framing, a handshake by link proofs, no TLS

One TCP connection per peer, framed by karyon's `LengthCodec` (frames of at most 65,537 bytes:
a channel byte and a gossip message at its largest), on `karyon-wasi`'s `LocalRuntime` and
`WasiTcp`, which moved out of the probe into a crate of their own so the probe and the node
share one copy.

**Handshake.** Each end sends a hello at once: version, node id, boot (16 random bytes per
start of the node), nonce (32 random bytes per connection). On the other's hello it sends a
proof: `SecretKey::sign_link_proof` over (version, signer id, verifier id, verifier's nonce,
signer's nonce, signer's boot). An end that verifies the other's proof under the node id in its
hello has an authenticated link, and only then does any consumer hear of it or get a message
from it. A connection to the node itself (an address in its own config) is noticed in the hello
and never dialed again.

**What it does not protect, plainly:** there is **no encryption and no integrity** after the
handshake. Anyone on the path reads every frame and can change, drop or inject frames once the
proofs are exchanged, or relay a whole handshake between two honest nodes and then speak on
the link as either. The proof stops one thing: a node that holds no key for a node id, and is
not relaying its holder, cannot open a link as that id, so the machine's assumption of
authenticated peers holds against everyone who is not on the path. Grants and invites stay
safe from forgery (they are signed); hellos, digests and heartbeats do not. The invite itself
travels in clear text on the link, so an eavesdropper can use it first (the machine sends it
only to a proven member, which here means only "to the right node id, if no one is on the
path"). For the simulator only.

The proof is a membership-crate function with a domain prefix of its own
(`bramble-membership link proof\0`), so no link proof is ever a valid grant or invite
signature; the machine gives the host its key (`Node::secret_key`). Those are the only two
changes to the protocol crates, one commit each.

**Two connections to one peer** settle the same way at both ends, with nothing more on the
wire: if the peer's boot differs from the older connection's, the newer wins (the peer
restarted, the old connection is dead); otherwise the connection dialed by the lower node id
wins, and of two dialed by the same end, the newer. The loser is closed; consumers never hear
of it. A replacement is a second `PeerUp`, which the machine takes as "the link was replaced".
Not chosen: a tie-break message (a round trip and a state for a race the ids already settle);
"only the lower id dials" (a box whose config lists the other but not the reverse could never
link).

**Dialing and liveness.** Every configured address is dialed, first within 100 ms of boot at
random. A failed dial waits a backoff, 200 ms doubling to 5 s, drawn from the upper half at
random so boxes do not dial in step. An address is not dialed while a link to the node last
found there is up; when that link goes down it is dialed again within 200 ms. A link on which
nothing was sent for 2 s gets a ping; a connection on which nothing arrived for 6 s is closed
(a stopped box sends no FIN, and a cut path delivers nothing, so silence is how both show).
Dials give up after 3 s, handshakes after 5 s.

**Bounds** on what outside bytes drive: a frame of at most 65,537 bytes (the codec refuses a
longer length before reading it); 64 frames queued per connection, past which it is closed as
stuck *(amended by 0010: a queue of 1 MiB per channel per connection, served in turn; a full
consumer queue resets that channel on that link, and only a full control queue closes the
connection; amended by 0012: at most four frames per connection read and not yet handled)*; 64
accepted connections at once, past which new ones are closed; 64 configured peers;
command lines of 1,024 bytes; invite texts of 512 characters. A frame on an unknown channel is
dropped; anything but a hello, a proof (in that order, once each) or, later, a ping on the
control channel closes the connection. *(Amended by 0010: or a reset, on link version 2.)*

### The state interface: `bramble:node/state`, a small keyed store

*(Amended by 0010: byte keys, `get`, an all-or-none batched `write` and a paged `scan`, limits
per call instead of a 4,096-key store. The rest of this section still holds.)*

`get`, `set`, `delete` and `list` (keys by prefix, ascending), with `too-large` (key over 256
bytes, value over 1 MiB, more than 4,096 keys) and `failed(string)`. `set` and `delete` are
durable when they return. Not one blob (D13 said one): later consumers persist entry by entry,
and gossip's blob is simply one key. Synchronous functions, so that "durable before the next
send" is a matter of call order; an async variant can come with a real disk.

In the simulator the harness serves it through wasmnet's extension points, as they are meant
to be used together: a **network extension** (`Disks`) owns one disk per device name and hands
the device its disk in `device_setup`, the same one when a stopped device is started again; a
**host extension** (`StateDisk`) links the interface and moves the handle into the store in
`init_device`. The public embedder surface allows this without changes; this is, as far as the
repository says, the first `NetworkExtension` implementation anywhere.

### The invite as text

`BRAMBLE-INVITE:` and the invite's bytes in RFC 4648 base32, upper case, no padding: 247
characters for a 145-byte invite. Every character is in a QR code's alphanumeric mode, which is
the densest mode a phone camera reads from text; the invite's own bytes carry the version and
the issuer's signature, so a typo almost always fails to decode or to verify. Canonical: one
text per invite, nothing else accepted. Not chosen: hex (290 characters, and QR's byte mode is
less dense than alphanumeric for it); base64 (not in QR's alphanumeric set); a checksum of our
own (the signature is one).

### Scenarios: `bramble-sim`'s scripts, played on wasmnet

`scenarios/src/script.rs` plays a `bramble_sim::Scenario` on wasmnet: one box per node
(`n0`...) on one switch, links of 500 µs each way, static peers from the scenario's topology.

| Action | On wasmnet |
|---|---|
| `Claim`, `Invite`, `Join` | a line on the box's stdin (operator event `StdinNamed`); the owner waits for preconditions as `bramble-sim`'s does: an invite is asked of a member, a join waits for its invite's text in the inviter's journal, a command to a box that is off waits |
| `Cut`, `Heal`, `Partition`, `HealPartition` | the transmit hook drops what the switch hands from one side to the other; topologies other than a mesh are permanent cuts |
| `Crash`, `Restart` | `StopDevice`, `StartDevice` (memory gone, disk kept) |
| `Sleep`, `Wake` | not expressible: no way to freeze a device and wake it with its memory |
| `CrashDuringWrite` | not expressible: no way to stop a device at a given import call |
| `Latency` between two nodes | not expressible on one switch: an uplink's latency is every pair's |
| random `Faults` | not played |

The scenarios are the matrix's own: `second-box-2`, `-3`, `-5`, `unplugged-box`,
`split-house`. Each runs at RNG seeds 1 and 2, twice per seed, and both runs must give the same
journal, byte-identical captures and the same disks.

Every box's device gets 4,000 million units of fuel per virtual instant instead of wasmnet's
default 50 million: the first runs trapped with "all fuel consumed" in `curve25519-dalek`'s
field multiplication, at the instant a box met several peers and checked their link proofs and
grants. Virtual time does not pass while a device computes, so this is a budget, not a
measurement of speed; see "Gaps" 4.

| Scenario | What the journals show (seed 1) |
|---|---|
| `second-box-2`, `-3`, `-5` | Boxes boot at 0 and dial every peer within 100 ms; duplicate connections settle within the first 100 ms (`link-closed reason=duplicate` or `replaced`, one link per pair at both ends, and no `link-down`). The joins given at 300 ms end in `joined` at 310 to 320 ms. Every box ends with the same digest, `grants=n`, every box a member, every other `up`, and its disk holding exactly `gossip/stored`. |
| `unplugged-box` | `n2` stopped at 5 s. The other four print `health … state=suspect` at 9.311 s and `down` at 19.311 s (5 and 15 s after the last beat that rose at 4.311 s, as the machine's bound says), then close the silent link. Started at 30 s, `n2` prints `booted … stored=yes` with the same node id, links within 24 ms, and every other box sees it `up` by 30.135 s. No new invite, no `joined`. |
| `split-house` | Partition at 4 s: the 32 link ends between the halves close as `silent` from 8.0 to 9.3 s. Each half issues and uses its own invite; just before the heal each half holds one digest and the halves differ. Heal at 20 s: links come back from 20.03 to 22.9 s (dial backoff), and all eight boxes hold one digest from 20.07 s on. |

Reruns are identical: `script::replay` runs each scenario twice per seed and compares the
journals record by record, every capture byte by byte, and the disks; seeds 1 and 2 give
different captures. The whole file of six tests (twenty runs, up to eight boxes for 50 s of
virtual time) takes about 3 s of wall time. A journal is 22 kB for five boxes over 25 s
(`second-box-5`); the captures of `split-house` are 7 MB for eight links.

### The cross-level check

For `second-box-3` and `split-house`, at each seed, the same script runs in `bramble-sim` (with
its trace) and on wasmnet. Every node ends with the same members, by node index, in both, and
each simulator ends with one digest. The digests are not equal across the two and cannot be:
each draws keys and nonces from its own random source, and every grant id hashes a key.

**Result:** at seeds 1 and 2, `second-box-3` ends with members {0, 1, 2} on every node in both
simulators and `split-house` with {0, …, 7} on all eight, one digest per simulator each time;
`bramble-sim` also passes all its invariants on the same runs. What the check does not cover:
`bramble-sim` picks a link latency per pair (1 to 20 ms with jitter) and a handshake time per
link; wasmnet has 1 ms between any two boxes and a real TCP and link handshake. The scripts are
the same; the timings are each simulator's own. Of the matrix, `Sleep`, `CrashDuringWrite`,
per-pair `Latency` and random faults cannot be played on wasmnet (table above), which rules out
`sleeping-laptop*`, `unplugged-mid-*`, `unplugged-in-churn` and `rough-weather-*`;
`wiped-box` and `garbage-disk` need a disk that breaks, which the harness's disk does not do
yet.

## Gaps in public wasmnet

Each concrete enough for an issue upstream.

1. **No reachability per pair on a switch.** A link's carrier cuts a box off from everyone; a
   cut between two boxes, a partition into groups, or a line or star on one switch has no op.
   The harness drops frames in the transmit hook by source MAC and destination device, which
   works and replays, but every embedder would rewrite it. Ask: an op (or switch config) that
   blocks traffic between port sets, and latency per port pair on a switch.
2. **No pause.** `StopDevice` drops the store; there is no way to freeze a device with its
   memory and resume it later with its clock jumped (a sleeping laptop). Ask:
   `Op::PauseDevice` / `ResumeDevice`.
3. **No crash at a given call.** A device cannot be stopped in the middle of an import call
   (a crash during a disk write), and a trap from a host extension fails the whole network for
   a device the network created (only controller-made devices are contained). Ask: an option
   that contains a device's trap as a crash for any device, so an extension can crash it at a
   chosen call.
4. **Fuel per instant is the only time model of computation.** The default budget (50 million)
   traps a box doing a few Ed25519 checks at once on 32-bit wasm; the remedy is a raised
   `fuel_per_instant`, which also means a box's CPU time never shows in virtual time. Ask: a
   peak-fuel-per-instant figure in `DeviceCost`, to size budgets from measurements, and a note
   in the docs on what crypto costs.
5. **Starting a stopped device needs a catalog.** A device made with
   `device_with_options(component)` cannot be started again until the embedder installs a
   component resolver and names the device's component (`set_device_component`); the network
   already had the component. Ask: `StartDevice` reuses the component the device was made
   with.
6. **The extension points have no implementation upstream.** `NetworkExtension` and a
   `HostExtension` with `init_device` worked exactly as `runtime-and-extensions.md` describes,
   with no change, for the per-box disk. Offer: `scenarios/src/disk.rs` as the example the
   docs lack.
7. **Seeded `get-random-bytes`.** WASI 0.3 says a deterministic environment must omit
   `wasi:random/random.get-random-bytes`; wasmnet serves it from the seed, which is what makes
   keys and challenges replay. Ask: say so in the docs, as a deliberate departure.

The gaps of ADR 0001 (WIT not consumable from outside the tree, the netstack's build, no
`pub use wasmtime`) still hold.

## What remains

- **For the native box (`brambled`):** serve `bramble:node/state` from a directory (an atomic
  write per key, `fsync` before returning); feed stdin from `brambled ctl`; the wiring of the
  fabric to the real network (PLAN M6). The component bytes need nothing else.
- **For real link security:** TLS 1.3 under `karyon_p2p` (or karyon's `TlsLayer` over our
  transport) once a pure-Rust provider builds for the component, with the node id proven in the
  certificate (ADR 0005, "What remains"); then the link proof goes, and the channel byte rides
  inside TLS. Admission by member set (D8) belongs there too: today any node that proves an id
  gets a link, and the machine alone decides what a non-member may do.
- **Discovery by mDNS** (part 2 of this rung): `bramble:node/discovery` and a `bramble-mdns`
  component on the netstack's multicast sockets.
