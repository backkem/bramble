# 0054. Found on the LAN: a discovery provider on Multicast DNS, and native hosts that find each other

Status: built for rung R3 ("Found on the LAN", the real-boxes ladder in `PLAN.md`), 2026-12-05:
the simulation (part 1) and `brambled` processes (part 2). The owner's five questions, at the
end, are built as recommended and relayed to the owner as assumptions; question 1 is among the
key questions settled in one sitting, so what a box says is kept in one place, easy to change
(section 1). Amended 2026-12-06 by section 6 (found after merging: a claim heard as
unclaimed, and its fix). Builds on D11 in `PLAN.md`, 0021 (links on karyon),
0030 (the front, which already answers names by mDNS), 0051 (the frame tunnel) and 0053
(`brambled`). Its words are the glossary's: **advert**, **heard**, **discovery provider**,
**hello** (of a native host).

## Context

A box joins a mesh today only when it is given an address: config `peers` in the simulator,
`--dial 10.0.0.M:7000` and `--peer 127.0.0.1:P` on `brambled`. `PLAN.md`'s D11 said how this
should go: discovery is a WIT import of the node, `bramble:node/discovery`, served by providers,
one of which is an mDNS component (`_bramble._tcp.local`, node id and `unclaimed` or the mesh id
in TXT), the same bytes on every host because the fabric is wasmnet everywhere. R3 asks for a
new box that finds an unclaimed box and a claimed mesh on its LAN, first in simulation, then
between two `brambled` processes, whose hosts must first find each other for the frame tunnel
without learning the protocol.

What was there to build on: wasmnet's `wasmnet-app-kit` now has a sans-IO DNS-SD browser
(`mdns::Browser`, at the revision already pinned; `docs/wasmnet-needs.md`, item 36), the
netstack offers multicast as `wasmnet:sockets-ext/multicast`, and `bramble-front` (0030) already
answers names by mDNS on a site's LAN.

## The answer in brief

- **A provider component, `bramble-mdns`, composed into the box**, serves
  `bramble:node/discovery` to the node over the netstack's sockets and multicast. The node
  imports nothing wasmnet-specific for it, and does not know which provider it has.
- **A box says its node id, its links' port, and its mesh id or `unclaimed`**, as one DNS-SD
  instance of `_bramble._tcp.local` with an A record. A stranger on the LAN learns those, and
  nothing a stranger could not learn by opening a link to the box today.
- **The node shows every box it hears** (`lan-found`, `lan-gone`) **and dials only those it has a
  reason to**: while joining, the boxes that say the invite's mesh; as a member, members of its
  mesh it holds no link to. An unclaimed box is never dialed.
- **Off unless the config says `discovery=mdns`**: every scenario and the page run as before.
- **Native hosts find each other by a hello** on a UDP multicast group, sent from the tunnel's
  socket, that says nothing but "a frame tunnel is here"; each hello from a new address takes a
  free edge port. The node's mDNS then runs over the tunnel unchanged. About 150 lines in the
  host; on Windows it works on the loopback interface with no firewall change. Any process that
  can send to the group becomes a peer, so the hello stays on loopback, like the tunnel, until R5.

## 1. What is said, and to whom

Each box with discovery on holds four records, all with a TTL of 120 s (`bramble-mdns`'s crate
docs give the rules):

| owner | type | data |
|---|---|---|
| `_bramble._tcp.local` | PTR | `bramble-<16 hex>._bramble._tcp.local` |
| `bramble-<16 hex>._bramble._tcp.local` | SRV | `0 0 7000 bramble-<16 hex>.local` |
| `bramble-<16 hex>._bramble._tcp.local` | TXT | `v=1`, `node=<64 hex>`, then `mesh=<64 hex>` or `unclaimed` |
| `bramble-<16 hex>.local` | A | the box's IPv4 address |

`<16 hex>` is the start of the node id: an instance name must be a label of at most 63 bytes, and
a node id in hexadecimal is 64. The whole id is in the TXT record. A TXT record that does not say
`v=1`, a well-formed `node=`, and exactly one of a well-formed `mesh=` or `unclaimed` is not heard.

**What a stranger on the LAN learns**: that a Bramble box is at an address and port, its node
id, and its mesh id or that it is unclaimed; for a mesh, which boxes are its members at that
site. It learns no more by mDNS than by opening a link: the transport proves node ids to any
caller (0021), and a non-member is sent the mesh's grants in the join exchange, which name the
mesh and every member. Until R5 makes links private and gives non-members less, the mesh id in
the clear costs nothing more. When R5 does, the mesh id in the advert should become a tag only
members can compute (a keyed hash of the mesh id); question 1.

**Changing what is said.** The advert's content is in one place on each side, so that a keyed tag
can replace the mesh id without touching anything else: `bramble_mdns::attributes` writes the
TXT strings and `bramble_mdns::read_attributes` reads them (with `v=1`: a tag would be `v=2` and
its own key, and a box hears only the version it knows); the node compares what it hears with its
own mesh and the invite's in one function, `lan::Lan::to_dial`. A tag the members can compute
and a stranger cannot would need a key every member holds (from the grants, or the owner's), and
a newcomer holding only an invite would need it too: the invite would carry the tag or its key.

**Unclaimed, and joining**: a box with no grant set says `unclaimed`, including while it is
joining; it says its mesh from the moment it is a member.

## 2. Where the provider lives

```text
 box (one composed component, node-bramble-node.wasm)
 ┌────────────────────────────────────────────────────────────────────┐
 │ bramble-node ── bramble:node/discovery ──▶ bramble-mdns             │
 │      │  advertise(advert), changes()            │ wasi:sockets UDP 5353 │
 │      │                                          │ wasmnet:sockets-ext/  │
 │      ▼ wasi:sockets TCP (links)                 ▼ multicast            │
 │ wasmnet's netstack ───────────────────────────────────────────────── │
 └────────────────────────────────────────────────────────────────────┘
```

**A component of its own, composed in front of the node**, as `bramble-disk` and
`bramble-fabric` are. The interface (`wit/node.wit`):

- `advertise: async func(advert: option<advert>)`: what the box says from now on (node id, port,
  mesh or none), announced at once and again a second later; `none` says goodbye.
- `changes: async func() -> list<change>`: waits until the boxes heard change and returns the
  changes since the last call (`found` with node id, mesh, address and port; `gone` with a node
  id).

**The provider works while it is called.** The node keeps one call of `changes` waiting at all
times; inside it the provider answers others' questions, asks its own and runs the browser's
timers, and it returns when what it hears changes. `advertise` runs beside it on the same
socket. Nothing is opened before the node's first call, so a box with discovery off sends no
frame and its journal and captures are what they were. Why not a background task of the
provider's own: a task woken from another task of the same component needs wit-bindgen's
`inter-task-wakeup` feature, and features of one dependency are unified across every component
built in xtask's one `cargo build`, so it would change every component's runtime.

**Why a component and not the node**: D11's seam. A phone has its own service discovery (Android's
network service discovery needs a multicast lock; iOS asks for an entitlement), a page has no
multicast at all, and a host may want static addresses or a signaller instead: each is another
provider of the same interface, composed in, with the node unchanged. And the node keeps its one
wasmnet-specific import (`TCP_NODELAY`).

The logic is sans-IO in `components/bramble-mdns/src/lib.rs` (`Lan`): the records, the answers
(known-answer suppression, one-shot queriers by unicast with short TTLs, the QU bit), and what is
heard, on `wasmnet_app_kit::mdns::Browser` (continuous querying 1 s, 2 s, 4 s ... apart up to an
hour, refreshes at 80 to 95 % of a TTL, goodbyes, cache flush). Not done: probing and conflicts
for the unique names, the 20 to 120 ms delay of a shared answer, IPv6.

## 3. What the node does with what it hears

Config `discovery` (`mdns` or `off`, default `off`). With it on, the node:

- **advertises** its node id, its listen port and its mesh, again whenever its mesh changes;
- **prints** `lan-found node= mesh= address=` for a box heard or saying something new, and
  `lan-gone node=` for one no longer heard (`components/bramble-node/src/lan.rs`);
- **dials** (as an address it dials with backoff, like a configured peer):
  - while **joining** with an invite, every box heard that says the invite's mesh, so a newcomer
    joins with the invite and nothing else. A `join` typed after the box was heard dials at once;
    a box heard after the `join`, when it is heard;
  - as a **member**, every box heard that says its mesh and is a member it holds no link to, so a
    box restarted without configured peers finds its mesh again;
  - **nobody else**. An unclaimed box is shown to the owner and never dialed; a box of another
    mesh likewise.

A box that says a mesh it is not a member of gains a dial and nothing else: admission is the
members' (0021, D8). A box that says another's node id cannot prove it.

The provider and the host stay apart from the protocol crates: `bramble-gossip` gained one
accessor (`Node::joining`, the invite's mesh while joining).

## 4. Native hosts that find each other (part 2)

The node's mDNS needs the boxes on one virtual LAN: the frame tunnel (0051) does that once each
host knows the others' tunnel addresses. Before R3 the owner typed them (`--peer`). On one LAN a
**hello** replaces that (`crates/brambled/src/edge.rs`):

- **What the host does.** It joins the group `239.255.98.114` (organisation-local scope, RFC
  2365) on the port `--hello` names (7099 by default; `--hello off` for none) on the interface
  `--lan`, and every 2 s, and at start, sends one datagram from its **tunnel's socket** to the
  group: the bytes `bramble-tunnel 1`. A datagram on the group's socket whose bytes are exactly
  that, from an address that is not its own tunnel and not yet a peer, makes that address a peer
  and is answered with a hello at once, so both hosts take each other within milliseconds. A peer
  heard by no hello for 10 s is forgotten. The host says so: `host peer-heard peer= port=`, `host
  peer-gone`, `host peer-refused` (no free port). That is all it reads: the hello's bytes
  compared, and its source address.
- **What the hello says**: that a frame tunnel listens at the source address. No node id, no
  mesh, no box number: who is behind it is the node's to say, over the tunnel, by mDNS.
- **Edge ports.** Ports are made when the box is built: one per `--peer`, then 16 for peers heard
  (each an inert device as in 0051). A peer heard takes the first free one. A frame towards a free
  port is dropped by the transmit hook and counted as `send-failed`. Nothing is added to the
  fabric while it runs.
- **The node** runs with `discovery=mdns` (one config line in `fabric.rs`), so `brambled` boxes
  say themselves and hear each other with nothing typed but `--box N`.
- **On loopback, on Windows.** Several hosts on one machine share the group's port with
  `SO_REUSEADDR`; on Windows the group's socket is bound to the interface's address, elsewhere to
  the group's (how Linux and macOS deliver a group's datagrams; not run here). Binding to
  loopback raised no firewall prompt, and nothing was changed on the machine.
- **Size.** `edge.rs` went from 52 to 175 lines of code (the group's socket, the hello's thread,
  the table of edge ports shared with the edge's thread); `main.rs` gained the two flags (about
  25 lines), `pace.rs` one input that prints a host line, `fabric.rs` the config line. That is
  more than the 60 lines this record first reckoned, most of it the table of ports that peers
  come and go from. One new dependency, `socket2` (already in the lockfile), for `SO_REUSEADDR`
  and the tunnel socket's multicast interface, which the standard library lacks.
- **What it does not change**: `--box N` still gives each box's address on the shared virtual
  LAN; two boxes on one LAN must not share a number until the address plan leaves the host
  (0053, section 3: the controller component's rung). Question 4.

**What the hello lets in.** Any process that can send a datagram to the group, on the interface
the host hears it on, becomes a peer: from then on it can put any frame on the box's switch (take
a MAC, reach the store interface, which has no authentication before R6, flood), as any peer of
the tunnel always could (0053, section 4). Nothing checks who sent a hello. Today that is bounded
by the interface: `--lan` takes the loopback address and refuses any other, as `--listen` and
`--peer` do, so only processes on the same machine can say hello or send frames. Before `--lan`
may take a LAN address, a host on a real LAN needs:

- **a key on the tunnel**: every frame sealed (and its sender proven) with a key the mesh's
  members share, or a pair key from the two node ids, so that a datagram from a stranger is
  dropped before it reaches the switch (R5's work; 0053, section 4);
- **a hello that proves something**: sealed with the same key, or a stranger could still take
  edge ports and fill them (16 ports, so a flood of hellos from new addresses locks out real
  peers); and a newcomer that holds only an invite needs a way in before it is a member (the
  invite carrying the key, or a port that admits only gossip's join exchange);
- **the MTU**: a full frame in a datagram is 1,542 bytes of IPv4 packet; the box's links must
  take an MTU of 1,458 on a LAN of 1,500 (0051);
- **the firewall**: listening on a LAN address asks once on Windows and macOS (0051).

Not chosen for the hosts:

- **The tunnel over the multicast group itself** (every frame to the group, every host a port of
  one hub): no peer table at all, but every frame reaches every host, and multicast on Wi-Fi goes
  at the lowest rate.
- **Hellos that carry the node id or the mesh**: the host would learn the protocol, and a host
  that knows meshes is one more thing written again per host.
- **The host answering mDNS for the node** on the real LAN: the same, and the node's mDNS would no
  longer be the simulator's.
- **Edge ports added while the fabric runs**: possible with wasmnet's dynamic topology, but a
  fixed set of ports needs nothing new of it.

## 5. The checks

### In simulation (part 1)

`scenarios/tests/lan.rs` on `scenarios/src/lan.rs`: four boxes on one switch, each with
`discovery=mdns`, empty `peers` and a fixed key. `m0` claims at 1 s; `m1` is given an invite at
1.5 s and nothing else; `u0` stays unclaimed; `n0` is plugged in at 5 s. RNG seeds 1 and 2, twice
each, identical journals, captures and disks.

| Check | What it shows |
|---|---|
| *a new box finds an unclaimed box and a mesh* (`lan-found`) | `n0` hears `u0` as `unclaimed` and `m0` and `m1` with the mesh's id, at their addresses; links to nobody; `u0` links to nobody; `m1` joined `m0`'s mesh with no address given |
| *a new box joins the mesh it found* (`lan-join`) | the same, then `n0` is given an invite at 7 s: it dials the boxes of that mesh it heard and joins; `m0` and `m1` add it; `u0` still alone |

Measured, virtual time (in the runs of `lan-found`, and `lan-join` for `n0`'s join):

| What | Seed 1 | Seed 2 |
|---|---|---|
| boxes booted together hear each other | 1 ms | 1 ms |
| a box plugged in hears all three (its first query goes out 20 to 120 ms after its start) | 118 ms | 36 ms |
| a claim heard by the other boxes (the old TXT went one second after the second announcement: RFC 6762 §10.2's one-second rule; since section 6's fix one second after the first, 1.001 s) | 2.0 s | 2.0 s |
| `m1` joined, after hearing `m0`'s mesh | 115 ms | 91 ms |
| `n0` joined, after its `join` | 28 ms | 57 ms |
| `bramble-mdns.wasm`; `node-bramble-node.wasm` | 323,964 bytes; 7,953,531 (7,550,071 before) | |

### On `brambled` (part 2)

`crates/brambled/tests/lan.rs`: three processes on this machine, none given `--peer` or
`--dial`, each with the hello on a port of the check's own (so that checks that run at once do
not meet; every other check of `brambled` runs with `--hello off`). Box 1 claims; box 2 stays
unclaimed; box 3 starts after the claim. Box 3's host hears two hellos; its node prints
`lan-found` for box 1 with the mesh's id at `10.0.0.1:7000` and for box 2 as `unclaimed` at
`10.0.0.2:7000`, and links to nobody. Given an invite, and nothing else, it joins; box 1 adds it.
Box 2 hears the mesh and links to nobody. About 4 s.

| What, wall time, three runs (debug build) | |
|---|---|
| the new box hears both boxes, after its host is ready | 10, 11, 11 ms |
| it joins, after its `join` | 79, 106, 129 ms |

**A box at rest** (`cargo test --release -p brambled --test lan -- --ignored --nocapture
measure_at_rest`): two boxes, one claimed and one joined, a minute at rest, each process's CPU
time from the operating system (`Get-Process`, 15.6 ms resolution). Found by the hello and mDNS,
against given each other's addresses with the hello and discovery off. Three runs while the
tester built another tree on the same machine, so the CPU time is noise-bound:

| Per box, per minute at rest | Found (hello, mDNS) | Given (`--peer`, `--dial`, discovery off) |
|---|---|---|
| CPU time | 422, 312; 141, 156; 594, 281 ms (0.23 to 0.99 % of a core) | 594, 328; 78, 62 ms (0.10 to 0.99 %) |
| loop steps | 932 to 1,004 | 994 to 1,032 |
| frames each way | 289 to 322 | 285 to 305 |

The difference is within the noise in CPU time, and a few percent in frames: the browser's
queries back off to an hour, refreshes come at 80 to 95 % of a 120 s TTL (about four queries
and answers a minute between two boxes), and the hello is a datagram every 2 s outside the
fabric. Decision 0051 measured 0.1 to 0.3 % of a core with the channel's timeout and 0.7 to
0.8 % with a sleeping thread per wait, which is what `brambled` does (0053); the runs here fall
in that range either way. A quiet machine would separate them better; not done.

### Nothing else changed

With discovery off, which is the node's default, the other scenarios run as before. Every file
the scenarios write (`cargo test --workspace`, journals, captures and disks under
`target/scenarios`) was hashed on main at `49382ab` and on this branch merged with main
(`d9ff0f7`); nothing merged into main since `49382ab` changes a component the scenarios run
(inferred from what those merges touch: records, a spike, the plan).

- 2,278 files on main, 2,298 on the branch. The 20 new ones are all under `lan-found/` and
  `lan-join/`. None is missing.
- Of the 2,278 in both, 2,263 are byte-identical, every capture among them.
- 15 differ, each a `journal.txt` (in `both-sides-of-a-split`, `facts-follow-the-box`,
  `http-pull-the-plug`, `http-put-and-read-everywhere`, `new-box-catches-up-2000`,
  `objects-in-bulk`, `pages-split`, `pull-the-plug`, `read-from-either`, `second-box-3`,
  `setting-on-both-sides`). Compared line by line against main's on an earlier run of the same
  node bytes, every differing line was a `memory bytes=` line, 46 in all: the node's linear
  memory, printed as a run ends, which moves in steps of 64 KiB because the node's code changed
  (at most 1.1 MB more, in one box of `http-pull-the-plug`). No line of the node's own, no frame
  and no disk record differs.
- The simulator's pinned trace hash is unchanged, and its 10,000 seeds end "0 failed".

## 6. Found after merging: a claim heard as unclaimed (2026-12-06)

**What was seen.** `brambled`'s `lan` check failed about one run in five on `main`: 3 of 20 at
`c92904e`, and 4 of 16 in R2c's runs. Each time box 2, which had heard box 1 as `unclaimed`
before the claim, never heard it as claimed within the check's 30 s. It did hear box 3 change
from `unclaimed` to the mesh, and box 3, started after the claim, heard box 1 with the mesh at
once.

**What was wrong.** A box announces a change twice, a second apart, and the changed record (the
TXT, `unclaimed` to `mesh=`) carries the cache-flush bit. RFC 6762 §10.2 lets that bit flush only
copies received **more than a second** before. `wasmnet-app-kit`'s browser follows the rule, and
with two TXT records cached `resolved()` reports the first in byte order, which is `unclaimed`
(its length byte, 9, sorts before `mesh=`'s, 69). So a listener that receives a copy of the old
record no more than a second before the second announcement keeps both, and reports the old one
until it refreshes at 80 to 95 % of the 120 s TTL. On a paced host that copy is box 1's answer
to box 2's first query, sent just before the claim (box 2 starts with box 1, and its first query
carries no known answers). The second announcement leaves box 1 one second (and a timer's
lateness) after the first. A few milliseconds more on the old answer's way than on the second
announcement's then put the old copy less than a second before it. In the simulator links have
fixed latencies and timers are exact: the old copy always arrives more than a second before the
second announcement, or in the same instant, and the claim was heard 2.0 s after it was typed.
That is the delay section 5 measured, never the stuck case.

**The fix** (`bramble-mdns`, `Lan::advertise`). When a box's instance stays and a record of it
changes, every announcement of the new records also says goodbye to each old one it replaces
(the same record with TTL 0, RFC 6762 §10.1). A goodbye removes exactly that data a second after
it is received, whenever the copy came, and every browser honours it. A goodbye never names a
record the box still says. The node and the hosts are unchanged.

**The bound.** A box already listening hears a claim within a second of receiving either
announcement (plus its own step), so within about 2 s of the claim if the first announcement is
lost, and **about 1 s** when it arrives (in the simulator 1.001 s, against 2.0 s before). An old
answer that crosses the first announcement is put right by the second's goodbye. Only when both
announcements are lost does the old record stay until the next refresh.

**Checks.**
- `bramble-mdns`'s `a_claim_that_crosses_an_old_answer_is_heard_within_two_seconds` plays the
  paced host's case: the old answer and the claim's first announcement in one instant, the second
  announcement exactly a second later. It fails before the fix (the listener still hears
  `unclaimed`) and passes after. `a_goodbye_names_only_what_is_no_longer_said` holds the rule
  that a goodbye never names a live record.
- `scenarios/tests/lan.rs`'s `a_claim_in_the_instant_of_an_old_answer_is_heard_within_a_second`
  finds the instants at which `m0` sends a response in its first 3 s, and claims exactly at each.
  Every listener must hear the claim within 1.1 s. Before the fix all 6 cases took 2.0 s and
  failed; after, 1.001 s. It cannot reach the stuck case, for the reason above.
- `brambled`'s `lan` check, 40 runs in a row (section 6).

Asked of wasmnet: ask 64 in `docs/wasmnet-needs.md` (of two copies of a unique record, report
the newest).

## Not chosen

- **mDNS inside the node**: one component fewer, but the node would import multicast, and no
  host could give it another provider.
- **The provider as a device of its own** (as the front is): another address on the LAN, and the
  node would reach it through the fabric's journal (as `front-events`), not an interface.
- **A provider with its own background task** (a second `run` export): needs a cross-task wake
  (above).
- **The netstack's one-shot resolver** (`ip-name-lookup`): it asks for names, it cannot browse.
- **wasmnet's `mdns-responder` composed in**: its services are fixed by its config at
  composition; a box's mesh changes while it runs.
- **Auto-dialing every box heard**, or adopting an unclaimed one: a stranger's box would get a
  link to every box on the LAN for the asking, and adopting needs a decision on trust (question 2).

## Questions for the owner (built as recommended; relayed to the owner as assumptions)

1. **What a stranger learns.** Assumed: node id, mesh id or `unclaimed`, address and port, in
   the clear, since a link already shows as much; revisit with R5 (a keyed tag for the mesh).
2. **What is done with a box heard.** Assumed: shown always; dialed only while joining that mesh
   or as a member missing a link; an unclaimed box never. Offering an invite to an unclaimed box
   from the owner's console ("adopt") is parked.
3. **Off by default in the node, on in `brambled`.** Assumed: `discovery=off` unless set, so every
   scenario and the page run unchanged; `brambled` sets `mdns` for every box.
4. **The hosts' hello.** Assumed: a fixed group and port, a hello every 2 s, a peer forgotten after
   10 s, 16 edge ports, loopback only until R5; `--box N` kept until the controller rung.
5. **The TTL.** Assumed: 120 s, so a box that vanishes is `lan-gone` two minutes later (a member's
   `down` comes from gossip far sooner); a box that stops cleanly could say goodbye at once if the
   host told the node it is stopping, which nothing does yet.
