# Simulation

Built at both levels, and not published yet. See [README.md](README.md) for framing. The simulator and the scenario tests below are kept in the development tree while they still change; the [decision records](decisions/README.md) cite what they found and measured.

## Idea

Test the mesh deterministically instead of with boxes on a desk. Two levels:

| Level | Tool | Tests |
|---|---|---|
| Protocol | A seeded simulator of our own driving the protocol state machines | Bramble's own protocols: membership, gossip, the shared map, the store, the app reconciler. Thousands of seeded runs, with invariants checked from outside |
| System | [wasmnet](https://github.com/backkem/wasmnet): nodes as components on a virtual smoltcp network in one process | The node's component bytes on a real IP stack: whole-node behaviour, real frames, captures per link, disks with faults |

## Protocol level

Each protocol is a sans-IO state machine: `handle(now, input) -> outputs` and the next deadline, with no clock, no sockets, no randomness and no storage of its own. The caller supplies all of them, so the same code runs in the component and in the simulator, and the same seed gives the same bytes on 64-bit natively and 32-bit in wasm.

The [Commonware monorepo](https://github.com/commonwarexyz/monorepo) had the pattern this was taken from, and the testing infrastructure was the part to imitate, not the consensus (see [coordination.md](coordination.md)):

- **Runtime seam.** There, protocol code is written against runtime traits; here the state machines need no runtime at all, which is a stronger seam.
- **Simulated links.** Latency, drops, partitions and nodes that go offline and return, changeable mid-run and reproducible from a seed. *Built.*
- **Storage fault injection.** Partial writes, for power loss mid-write. *Built* at the system level, on wasmnet's disks.
- **A declarative plan**, a team that starts, crashes and restarts nodes, and property checks. *Built:* scripts as plain data, a matrix of scenarios over thousands of seeds, invariants checked after every step.

## System level: wasmnet as simulator

- Scripted partitions, loss and clock skew on the virtual network. *Built:* cuts, lost power, pulled cables, slow and lossy links, sites behind home routers.
- Same seed, same bytes: a failing run replays exactly, with a pcap per link. *Built.*
- Can host real software through a Linux personality. [wasmshim](https://github.com/backkem/wasmshim) is that personality as a standalone component: unmodified AArch64 Linux binaries, no kernel, deterministic. *Not used yet:* Bramble's own node needs none of it.

The same network also runs in a browser tab, paced to the wall clock: the [playground](https://backkem.github.io/bramble/) is the system level made visible.

## Joining the two

A wasmnet-backed implementation of the runtime's `Network` trait would let the same protocol code run in both simulators. *Built instead:* the protocol code needs no network trait, and a cross-level check plays the protocol simulator's scripts with the node's components on wasmnet and compares the outcomes.

## Scenarios

- Mesh sizes 2, 3, 5 and 9. *Run.*
- Nodes asleep 30% of the time. *Run*, as a laptop that sleeps and wakes.
- A split into two halves. *Run.*
- A node joining during a partition. *Run.*
- Permanent loss of a majority.
- Both halves changing the app list while split. *Run.*

Measures: availability of `cas`, time to admit a node, number of recovery steps that need a human. *Measured so far:* time to admit a node, how long a way in takes to move, what moving the map and objects costs on the fabric, an app's start; `cas` is not built.
