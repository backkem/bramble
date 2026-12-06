# 0051. The fabric on a real box: a native host, paced by the wall clock, a frame tunnel edge

Status: accepted for the spike of rung R1 ("The real-boxes ladder", `PLAN.md`), which answers
M0's spike C. Builds on 0020 (disks), 0021 (links) and 0023 ("What it needs from a real host").
Its words are the glossary's: **native host** and **edge**, with the edge's three kinds (**frame
tunnel**, **gateway**, **bridge**), are this record's.

## Context

Every run so far was the simulator: virtual time as fast as the processor allows, every box in
one process, nothing outside. A box at home is one process per machine, on the wall clock, with
other machines on the network. `PLAN.md` drew it ("the wiring, which is all a host adds") and left
three things unsettled: what the edge is, how fast the virtual stack moves real traffic, and what
public wasmnet lacks. The owner added, on starting the ladder (2026-12-05), that the host is the
part written again for each operating system, phone and browser, so it is a thin, plain wrapper,
and whatever can be a component is one.

`spikes/host` is the evidence: a native host of about 570 lines of Rust on `wasmnet-host` and
`wasmnet-disk` at the tree's wasmnet revision (`5f75b11`), nothing else. It runs the composed
node the scenarios run (`node-bramble-node.wasm`, 7.4 MB, from `target/components/`), unchanged.
No component, no WIT and no wasmnet code changed. Measured on an AMD Ryzen 9 5900X (12 cores,
24 threads), 32 GB, Windows 11, with another pair building on the same machine; the numbers move
with that load, and the runs below say how much.

## The answer in brief

- **The edge, first: a frame tunnel.** Each of a box's peers is one port of the box's switch; a
  frame the switch sends out of that port leaves as one UDP datagram to the peer's native host,
  and a datagram from it enters at that port. The host reads no byte of a frame. It needs no
  privilege on any operating system, works on a phone, and has a browser counterpart (a WebRTC
  data channel). The two nodes are on one virtual LAN, each at its own address; mDNS between
  boxes works unchanged. Then, for visitors who are not boxes, a **gateway** (a component, not the
  host); a **bridge** only where a box must hold a front on a wired LAN (0023).
- **Pacing** is the embedder surface wasmnet already has: `run_until(now)`, `next_event_time()`,
  and inputs as operator events at the start of the current instant. The host adds a loop of about
  60 lines that sleeps until the next event or the next input.
- **Two processes link and converge** (`tests/two_boxes.rs`): boot, link, claim, invite, join
  and each sees the other `up`, about 1 s after both are loaded; loading takes 1.4 s.
- **The virtual stack costs about 30 ms of a core per MiB on each side** (the serving node with
  its netstack; the receiving client with its own): one 1 MiB read runs at 17 to 22 MB/s, several
  at once at 19 to 28 MB/s. The tunnel adds nothing measurable; a round trip through it is under
  a millisecond.
- **At rest a box costs a fraction of a percent of one core**; on Windows the channel's timeout
  wakes up to 16 ms late, a sleeping thread under 1 ms.
- **The host surface** is nine items in about 490 lines; the one protocol-shaped part in the host
  process is wasmnet's disk engine, which serves `wasi:keyvalue` from the host's memory. And the
  devices' randomness is the simulator's seeded generator, which a real box cannot keep
  (finding 1, the first ask of wasmnet).

## 1. What the edge is

### The three kinds

| Kind | What crosses | The node's address | mDNS to other boxes | A visitor's browser | Privileges |
|---|---|---|---|---|---|
| **Frame tunnel** (built) | Ethernet frames, one per UDP datagram, to other native hosts | its own, on a virtual LAN the boxes share | yes, the boxes' frames cross | no: a visitor is not on the virtual LAN | none |
| **Gateway** | the node's TCP and UDP flows, ended in the fabric and opened again on the host's sockets | the host's (outbound); inbound only on forwarded ports | no: multicast does not cross a socket gateway, unless the gateway relays it | yes, at a forwarded port on the host's address | none for ports above 1023 |
| **Bridge** | Ethernet frames onto the LAN itself | its own, on the home LAN | yes, directly, and to every other device on the LAN | yes, directly | administrator, and a driver on Windows and macOS |

### Why a frame tunnel first

- **Nothing is ended in the host.** A gateway must end the node's TCP somewhere: a TCP/IP stack
  on the host's side of the edge, as QEMU's user networking (slirp), passt and gvisor-tap-vsock
  do. In the native host that would be protocol code written again per host. A frame tunnel moves
  bytes it never reads; the TCP stays end to end, between two of wasmnet's netstacks.
- **The boxes see each other as the simulator shows them**: each its own address, each port
  dialable, multicast across. The node's link layer, its admission and mDNS (R3) need nothing new.
  With a gateway, every box would share its host's address and dial the others at forwarded
  ports, and nothing that the simulator checks about addresses would hold.
- **It is the one edge every host can offer.** A phone has ordinary UDP sockets with no
  permission beyond the network's; a browser tab has none, but a WebRTC data channel in its
  unreliable, unordered mode is the same seam (a frame per message) to another fabric.
- **What it does not give**: a device that is not a box (a visitor's phone on the home Wi-Fi)
  cannot reach a node. That needs a gateway or a bridge, and only for the visitors' path (R8).

### What a gateway would be, here

wasmnet's own netstack already ends TCP for its apps. A gateway is a device in the box's fabric:
the netstack composed with a small relay app that accepts in the fabric and connects on the
host's sockets, and listens on the host's sockets and connects in the fabric. The host serves the
relay one import, real sockets, scoped by the host to the addresses it allows: the shape
`wasmnet:wan` already describes for a carrier ("the host grants real `wasi:sockets` ... to the
carrier component it was told to load ... never to a simulated device"). The relay cannot take
the host's sockets as `wasi:sockets` while it takes the netstack's under the same name, so the
host's would come under an interface of its own. wasmnet's rule for host extensions ("No
networking. Packets still only cross the network as Ethernet frames on its links"; deterministic)
forbids exactly this today (ask 58).

### What each needs from the operating system

From each system's documentation; nothing was installed.

- **Frame tunnel.** A UDP socket on all three. On Windows the firewall asks once when a program
  first listens on a non-loopback address; macOS's application firewall asks for incoming
  connections; Linux asks nothing. Over a real LAN, a 1,514-byte frame in a datagram is 1,542
  bytes of IPv4 packet, over the usual 1,500: the box's links take an MTU of 1,458 (1,500 less
  IPv4 20, UDP 8 and Ethernet 14), or the host fragments. The tunnel is not authenticated: anyone
  who reaches the port can send frames into the box (R5's work covers the links; the tunnel
  needs a key too before a box leaves loopback).
- **Gateway.** Ordinary sockets. Ports under 1024 need root on Linux (or
  `net.ipv4.ip_unprivileged_port_start`) and nothing on Windows or recent macOS. mDNS on port
  5353 is shared with the system's responder (Avahi, mDNSResponder, Windows' DNS client), with
  `SO_REUSEADDR`/`SO_REUSEPORT`; on Android a `WifiManager.MulticastLock`, on iOS the multicast
  networking entitlement.
- **Bridge.**
  - *Linux*: a TAP device (`/dev/net/tun`, `CAP_NET_ADMIN` to create, or one made beforehand by
    root and owned by the user) joined to a bridge with the wired interface, which moves the
    host's own address onto the bridge; or `macvtap`/`macvlan` (a second MAC on the NIC,
    `CAP_NET_ADMIN`; the host cannot reach its own macvtap in the default mode); or an
    `AF_PACKET` socket (`CAP_NET_RAW`) with the NIC in promiscuous mode.
  - *Windows*: no TAP of its own. Npcap (installed by an administrator) sends and receives raw
    frames on an adapter; TAP-Windows6 is a driver; Wintun carries IP packets only, not frames;
    a Hyper-V external switch needs Hyper-V and an administrator.
  - *macOS*: no TAP without a kernel extension. `vmnet.framework` in bridged mode needs root or
    Apple's `com.apple.vm.networking` entitlement; BPF devices (`/dev/bpf*`) are root's unless
    their permissions were changed (Wireshark's ChmodBPF does).
  - *Any*: on Wi-Fi a client sends only from the MAC it associated with, so a bridge there needs
    MAC address translation (as VirtualBox's bridged mode over Wi-Fi does), and cannot hold a
    second MAC for a front (0023).
- **A phone** can offer a frame tunnel and a gateway, not a bridge. Android's `VpnService` and
  iOS's packet tunnel provider give a device IP packets (layer 3), with the user's consent and one
  VPN at a time, never frames onto the Wi-Fi LAN; neither needs root.
- **A browser tab** can offer neither a bridge nor a gateway onto a LAN: no raw sockets, no UDP,
  no listening socket, no mDNS. It has WebRTC data channels (frames to another fabric, after
  signalling), WebSocket and WebTransport (to a server that relays), and `fetch`.

## 2. Pacing

### What wasmnet offers, and what the host adds

wasmnet runs virtual time as fast as it can. A box must not, and the embedder surface is enough
to hold it to the wall clock (`spikes/host/src/pace.rs`):

```text
loop:
  t := max(now since start, network.now() + 1)
  every input that came: a frame from a peer  -> Op::inject(edge port, bytes) at StartOf(t)
                         an owner's line       -> Op::stdin_named(device, line) at StartOf(t)
  network.run_until(t)
  send what the transmit hook put in the outbox; print the journal since last time
  sleep until network.next_event_time(), or until an input comes, whichever is first
```

- Used as it is: `Network::with_config` with `SimConfig::wall_epoch` (the devices' wall clock
  is the host's), `run_until`, `next_event_time`, `add_op` with `Op::inject` and
  `Op::stdin_named`, `set_transmit_hook`, `journal_from` and `journal_first`, the five record
  policies (`set_journal`, `set_frame_log`, `set_op_states`, `set_capture_defaults`,
  `set_output_defaults`), and `costs` with `set_wall_clock` for the measures.
- Added around it: the loop above (about 60 lines; 95 with the precise timer), a channel that
  the edge's thread and the owner's thread feed, and one inert device per edge port (a one-port
  switch) because a link needs two ends and `Op::inject` needs a port to send from.
- Inputs enter at the wall time they arrived, give or take the loop's step. Virtual time never
  runs ahead of the wall clock; while the devices compute it falls behind (a device's clock does
  not move during its own computation, as in the simulator) and catches up at the next step. So
  a device's own `elapsed` is not wall time under load: a 1 MiB read inside one process takes
  10.1 ms of the client's clock and 60 to 70 ms of the wall's.
- Every record the simulator keeps for a replay is bounded or off before anything is made: the
  journal to its newest 65,536 entries (read after every step), the frame log and captures off,
  each device's output to 64 KiB, the operator events' states to 64 (every frame in is one).

### Idle CPU and timer accuracy

Two processes, converged (claimed, joined, each `up`), left alone for a minute after 5 s;
CPU time from the operating system (`Get-Process`, whose resolution is 15.6 ms), the rest from
the loop's own counts. Release build, four runs of each variant (two by the tester, two by the
builder after the precise timer was reworked).

```sh
cd spikes/host
cargo test --release --test measure -- --ignored --nocapture --test-threads 1 at_rest
```

| Per box, per minute at rest | Channel timeout (default) | A sleeping thread per wait (`--precise-timers`) |
|---|---|---|
| CPU time | 63 to 172 ms (0.1 to 0.3 % of one core) | 406 to 484 ms (0.7 to 0.8 %) |
| Loop steps; of which woken by a timer, by an input | about 800; 240; 280 | about 900; 240; 260 |
| Time inside `run_until` | about 100 ms | about 85 ms |
| Frames each way | about 280 (about 36 kB) | the same |
| Timer lateness p50 / p90 / p99 / max | 5.7 / 13 / 15.6 / 16 to 22 ms | 0.45 / 0.72 / 0.97 / 1.2 ms |

- **Idle cost is small, and most of it is the devices' own**: about 13 steps a second, 4 woken
  by a timer and 5 by a frame (karyon's ping each second, gossip's rounds, the netstack's timers),
  each step about 0.13 ms inside `run_until`; that is 100 ms of the 63 to 172 ms a minute (the
  operating system's count is coarse). Fuel off changes nothing measurable at rest (78 to 203 ms
  per minute over its runs, one reading of 0 ms aside).
- **The channel's timeout is as coarse as the system's timer**: on Windows at its default
  resolution (15.6 ms) a wait ends up to 16 ms late, half the time more than 5.7 ms. A thread
  that sleeps (Rust's `thread::sleep`, a high-resolution waitable timer on Windows) ends within
  about 1 ms, at four to six times the CPU at rest, observed; inferred, mostly from starting a
  thread for each wait (about 300 a minute), which a single timer thread would avoid. Linux's and
  macOS's timed waits are far finer by default; not measured here.
- A first attempt, waiting on the channel until 2 ms before the event and sleeping the rest, did
  no better than the channel alone (the channel's wait already overshot the 2 ms), and is gone.

## 3. What the netstack costs for real traffic

A client device (`bramble-client`, the tree's) reads objects from box 1's store interface
(`GET /obj/...` at `10.0.0.1:8080`, decision 0013): in box 1's own process (the client on the
same switch: the virtual stack alone), and from box 2's process (two fabrics and the tunnel).
Objects of 64 KiB and 1 MiB made by `object-make`; requests one after another (20 of 64 KiB, 10
of 1 MiB), then 4 and 16 at once, each on a connection of its own; `HEAD` for the round trip.
*Device* is the client's own `elapsed-us` (its virtual clock); *wall* is from the line sent to
the host to the answer read back, which includes the pipes. Release build, two runs; the
other pair was building (one-shot CPU load readings between 0 and 20 %).

```sh
cd spikes/host
cargo test --release --test measure -- --ignored --nocapture --test-threads 1 store_over_the_edge
```

| Fuel on (run 1; run 2 in brackets where it differs) | Same process | Over the edge |
|---|---|---|
| `HEAD`, device, median | 8 µs | 810 µs |
| `HEAD`, wall, median | 0.84 ms | 1.14 ms |
| `GET` 64 KiB, device, median | 10.03 ms | 15.3 ms |
| `GET` 64 KiB, wall, median | 15.9 ms (4.1 MB/s) | 15.9 ms (4.1 MB/s) |
| `GET` 1 MiB one at a time, wall, median | 63.6 ms (16.5 MB/s) | 60.0 ms (17.5 MB/s) [59.1 ms device: 17.7] |
| 4 × 1 MiB at once | 19.1 MB/s | 25.4 MB/s |
| 16 × 1 MiB at once | 14.9 MB/s | 18.6 MB/s |

With fuel off, over the edge: 1 MiB one at a time 21.8 MB/s (wall; device 23.7 MB/s in both
runs), 4 at once 28.8 MB/s, 16 at once 27.8 MB/s; in one process 16.8, 23.0 and 19.6 MB/s.

Where the time goes (`host costs`, wall time inside each device's polls over the whole run of
about 31 MiB): in one process, with fuel, the node 815 ms, the client 924 ms and the switch
200 ms, the loop busy 1,974 ms of 2,324; over the edge, box 1's node 914 ms and switch 159 ms,
box 2's client 1,027 ms and switch 159 ms. Without fuel the node and client take about a fifth
less (648 and 722 ms in one process).

- **The virtual stack is CPU-bound at about 30 ms of a core per MiB on each side**: 26 to 29 ms
  per MiB served by the node (its netstack, the node's HTTP and store, the disk adapter), 30 to
  33 ms per MiB received by the client (its netstack and the SHA-256 it checks), 5 to 6 ms per
  MiB through each in-box switch. A box serves its store at a few tens of MB/s per core, and one
  transfer at 17 to 22 MB/s.
- **The tunnel costs nothing measurable.** The same transfer is as fast between two processes as
  in one; a little faster, because the two ends then run on two cores. 34 MB crossed as 22,804
  datagrams with no loss on loopback (`send-failed=0`, no retransmission needed).
- **A round trip through the tunnel is about 0.8 ms** on the device's clock for a `HEAD` (a TCP
  handshake, the request, the answer: two round trips, four crossings), against 8 µs in one
  process, where virtual time does not pass during computation. About 0.2 ms per crossing:
  the sender's step ends, a datagram on loopback, the receiver's thread and loop wake, an
  operator event, a step.
- **A 64 KiB object takes 10 ms however fast the path**: the netstack's delayed ACK (smoltcp's
  default, 10 ms; the object fills the 64 KiB window, so the last segment waits for the ACK). In
  the simulator it is virtual; on a box, real, and the channel's coarse timer adds up to 6 ms
  more on Windows (ask 59; finding 3).
- **Fuel metering costs the devices about a fifth more CPU under load** (up to a quarter of the
  throughput) and nothing measurable at rest.
- On the client's clock a 1 MiB read inside one process takes 10.1 ms, against 60 ms of wall:
  a device's clock stands still while devices compute (section 2).

## 4. The host surface, item by item

What `spikes/host` provides, in lines of Rust without comments and blank lines (counted by
region; the files are `src/main.rs`, `src/fabric.rs`, `src/pace.rs` and `src/edge.rs`, 566 lines
in all), and whether each could move into a component.

| # | Item | What the host does | Lines | Could it be a component? |
|---|---|---|---|---|
| 1 | **A clock** | reads its monotonic clock; runs the network to now; sleeps until the next event or input; gives the devices' wall clock its epoch (`SimConfig::wall_epoch`); with `--precise-timers`, a sleeping thread per wait | 95 | No: waiting on the operating system's timer is the host's. The loop could move into wasmnet (ask 55), leaving the host "now" and "sleep until". |
| 2 | **Random bytes** | 64 bits from the operating system as the network's root seed | 3 | It must stay the host's, and 64 bits is not enough: the devices' generator is not cryptographic (finding 1, ask 54). |
| 3 | **The real network** | one UDP socket and a thread that reads it; one edge port per peer (an inert device, a link, the transmit hook taking frames towards it); frames in as `Op::inject` | 100 | The socket is the host's. The tunnel's logic (which datagram goes where) could be a carrier component over real `wasi:sockets` (ask 60); the edge port's glue would go with ask 56. |
| 4 | **Bytes kept in files** | none in the spike: wasmnet's disk engine holds both disks in the host's memory (`Disks`, `DiskAdapter`, two `DiskSpec`s) | 10 | The engine already runs in the host process, as a library: section 6. |
| 5 | **The components** | reads the component files and has wasmtime compile them (`Host::load`, 1.4 s for the node); the host with the disk adapter, fuel on or off | 23 | No: the runtime is the host. |
| 6 | **The box** | the network, its switch with split horizon between edge ports, the node device with its MAC, address, `listen`, `peers` and `http`, its fuel, its `infra` grant and its disks' quotas, the links | 55 | Yes. A controller component could make the node and wire it through `wasmnet:infra` (as `bramble-fabric` already makes a box's router and replicas); the host would make that controller and the edge ports only, and the address plan would leave the host. |
| 7 | **Records bounded** | the journal, frame log, captures, output and op states set before anything is made | 11 | Into wasmnet as one setting (ask 57). |
| 8 | **The owner's console and the process** | the command line; `<device> <line>` to a device's stdin and its stdout lines back, read from the journal after each step; `host quit` and the end of stdin stop it | 130 | Partly: it is `ctl`'s pipe. The words are the node's; the host only routes lines by device name. |
| 9 | **Measures** (the spike's only) | `host stats` (steps, wakes, frames, timer lateness) and `host costs` (`Network::costs`) | 58 | Not needed by `brambled` beyond a line of health. |

**Protocol-shaped parts in the host.** The host reads no byte of a frame and no word of a line
it routes. Three things are not plain plumbing: the node's config keys and the box's address plan
(item 6: Bramble's names, and the MACs and IPv4 addresses of the virtual LAN), which a controller
component could own; the split horizon between edge ports (switch config, in the fabric, not in
the host); and the key-value engine behind the node's storage imports (item 4), which is
wasmnet's code running in the host process, with quotas, durability modes and faults. That last
is a finding against the owner's second point (section 6).

## 5. What public wasmnet lacks

Added to `docs/wasmnet-needs.md` ("2026-12-05, decision 0051"), in order of weight:

54. **Randomness for a box that is not replayed** (needed before R2). A device's
    `wasi:random/random` is xoshiro256**, expanded by SplitMix64 from a 64-bit FNV hash of the
    network's 64-bit seed and the device's name. The node draws its key from it, karyon its
    nonces: on a real box the key has at most 64 bits of entropy, and the generator's state can
    be computed from a few of its outputs. A host extension may not shadow the interface.
55. **A paced run** in the library: a driver that holds virtual time to a clock the embedder
    supplies, says when it next needs waking, and takes inputs at the current instant.
56. **An edge port**: a link end the embedder owns, frames out to the embedder and in by a call,
    instead of an inert device, the transmit hook and an operator event (with its op state) per
    received frame.
57. **Records for a long run**: one setting that keeps only what the embedder asks for.
58. **Extensions with real input and output**: a class of import a native host may grant a chosen
    device (a gateway's relay), as `wasmnet:wan` describes for a carrier, and documented
    behaviour for an import that waits on real input and output.
59. **The netstack's delayed ACK**: a config key (smoltcp's 10 ms costs real time once paced).
60. **A datagram carrier** in `wasmnet:wan`, which its WIT already plans for realtime mode: the
    tunnel as a component, and its WebRTC counterpart in a page.
61. **A disk the host keeps in files without reading its format**: its changes as they apply,
    or the engine as a component over plain files.

## 6. Files: what bears on R2

The spike serves the node's two storage imports as the scenarios do: `bramble-disk` (a component,
in the node's composition) maps `bramble:node/state` and `bramble:node/objects` onto two of
wasmnet's disks, `state` and `objects`, which `wasmnet-disk` serves from the host's memory as
`wasi:keyvalue` and `wasmnet:keyvalue-ext` (decision 0020). Nothing survives the process. What
this shows for R2, which designs the files:

- **The format is already split in two, and the wrong half is in the host.** The node's
  contracts (keys, objects by hash) are `bramble-disk`'s, a component's. Below it, the keyed
  store with its order, quotas, durability modes and atomic writes is wasmnet's engine, a Rust
  library linked into the host. A host that keeps those disks in files has to persist that
  engine: read it whole (`Disks::read`, the `wasmnet-disk/1` image) or follow its changes, in the
  host, in every host. That is the second reader of a format the owner's second point rules out.
- **The thinnest seam is files as bytes.** The host stores named files and returns their bytes:
  read a file, write a file whole (to a temporary name, then renamed), append to a file, list, and
  sync. The keyed store's engine and the format of its files would be a component's (the engine
  composed in front of `bramble-disk`, or `bramble-disk` grown to hold it), the same bytes on every
  host, and a phone or a page would serve the same few calls over its own storage. Ask 61 puts
  the question to wasmnet; R2 can also do it on its side.
- **What a host must not do**: put a path, a host name or a device name inside a file (the
  owner's third point); the spike's disks are named only `state` and `objects`, which is what a
  box's two files could be called, beside the box's own config.
- **Recovery** stays where the node already has it: `bramble-disk` and the node keep their
  contracts over a disk that loses, tears or corrupts (0020, "What the store does when the disk
  breaks its promise"); a file format with a checksum per record and a rule "the longest valid
  prefix" would carry those faults to real files. R2 decides.

## Not chosen

- **A gateway first.** It reaches what is not a box (a visitor, the Internet), but every box
  would share its host's address, multicast would not cross, and the TCP of every link would be
  ended and opened again on the way. In the host, that is a TCP/IP stack written again per host
  (as slirp, passt and gvisor-tap-vsock are); as a component it needs ask 58. It is the second
  edge, for visitors (R8).
- **A bridge first.** Administrator rights everywhere, a driver on Windows (Npcap, TAP-Windows6)
  and an entitlement or root on macOS, none on a phone or in a page, and no second MAC on Wi-Fi.
  Only where a box must hold a front on a wired LAN (0023).
- **wasmnet's multi-site runs** (`wasmnet-sites`, `run_before`, `take_outbox`, `receive_remote`).
  They carry frames between processes, but in lockstep: each site runs only up to what the
  other promised, in virtual time, so that the split run equals the whole one. A box that stops
  would stop the others, and nothing moves at the wall clock's pace. A placeholder from
  `remote_device` was not used for the edge port either: it makes the network split, and an
  `Op::inject` from its port is counted but not queued.
- **A gateway in the host on a native TCP stack** (smoltcp on the host's side of the edge):
  protocol code in the host, the thing the owner's first point rules out.
- **Fuel off.** Fuel costs about a fifth of the devices' CPU under load (section 3) and keeps
  the guard against a runaway replica; the spike keeps it on and measures both.
- **The client device in the host's own code** (an HTTP client on the host's sockets for the
  measures): the measures use the tree's own client component, so they measure what a replica on
  another box would see.

## Findings

1. **A box's key is not safe on a native host built on public wasmnet today.** The devices'
   `wasi:random/random` is the simulator's seeded xoshiro256** (from a 64-bit seed through
   SplitMix64), not the operating system's generator, and a host extension may not replace it.
   The node's key and karyon's nonces come from it. Fine for R1 on loopback; R2 needs ask 54 met
   (or a wasmnet change of its own) before a box keeps a key.
2. **Virtual time stands still while the devices compute.** Paced, a device's clock lags the
   wall's by whatever the step computed, then jumps. Timers that fall in the jump fire together.
   For the node's own bounds (karyon's ping every second, a link down after three missed; gossip's
   `suspect` at 5 s) the lag is milliseconds and errs towards leniency; a box that computes for
   seconds in one step (an app's start, a large map) would see its peers' timers and its own fire
   late, never early.
3. **Timers on Windows wake up to 16 ms late** through the channel's timeout (the system timer's
   default resolution, 15.6 ms). It does not matter for the protocol's timers (seconds), but it
   lengthens every short timer the stacks use, the delayed ACK first.
4. **The in-box switch costs a sixth of a box's CPU under load** (about 160 to 200 ms of a run in
   which the node took 815 to 914 ms). A box with one tunnel peer could wire its node to the edge
   port directly; with several peers the switch's MAC learning and split horizon are what keep
   the host from reading frames.
5. **On Windows a datagram to a port no one listens on yet comes back as an error** on the next
   receive (`WSAECONNRESET` from the ICMP port unreachable). The edge counts it as stray and goes
   on; every run of box 2 shows one, sent before box 1 was listening.
6. **Nothing in the host grows with the run** once the five records are bounded (the lateness
   samples, a measure, stop at a million). The devices' memory is theirs: 27 MB for the node
   after 31 MiB served, 6 MB at rest.
7. **Loading the node takes 1.4 s** (wasmtime compiling 7.4 MB, both processes at once); the
   box is built in 1 ms. wasmnet-host has a compile cache (`Host::with_cache_dir`), not used.
8. **No component and no WIT changed**, and no wasmnet change was needed for R1. The node's
   bytes are the scenarios'.
