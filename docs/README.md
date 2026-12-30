# Bramble design notes

Where Bramble is going. Much of it is built: [How it works](how-it-works.md) says what, and [decisions/](decisions/README.md) says how and why. The rest is intent, and each note marks which is which. Files are kept short and are expected to change.

## Framing

A mesh version of unRAID: the same forgiving, appliance-like experience, spread over several mismatched boxes, with an object store at the centre and networked Wasm components as the app platform.

| unRAID | Bramble |
|---|---|
| Mismatched disks, added one at a time | Mismatched nodes, added one at a time |
| Each disk has its own filesystem; a dead disk loses only its own data | No striping across nodes; every node holds whole objects and stays useful alone |
| Shares with include/exclude disks | Buckets with a placement rule ("3 copies, one in the barn"). *Built:* two copies of every object, spread over the places the boxes state; a rule per bucket is intent |
| Cache pool plus mover | Write lands locally, replicates in the background |
| Red X, replace the disk, rebuild | Node gone, mesh re-replicates |
| Community Applications templates | Component apps with a config form, no YAML. *Built:* an app is applied as a Kubernetes-shaped Deployment, in JSON, on any box; the form is intent |

## Working assumptions

- **Single owner at first.** Every enrolled node is fully trusted. Rights and multiple users come later.
- **Per-node keys from day one.** Membership is a list of node keys, admitted by signed grants. The one secret shared across devices is the owner's key, which may root a mesh and admit boxes; it is never a member, and a box is never given it. This keeps node removal and later rights possible without a redesign.
- **Hardware order.** Linux-class boxes first, then browsers and phones as nodes and GPU boxes. Microcontrollers are in scope but not a first target. *So far* it runs on Linux, macOS and Windows, in browser tabs and on Android phones.
- **Components only.** No container compatibility lane (see [apps.md](apps.md)).
- **No Kubernetes API to preserve.** K3s is a test workload, not the control plane. Desired state borrows the shape of a Deployment, not the API.

## Files

| File | Topic |
|---|---|
| [how-it-works.md](how-it-works.md) | What is built, by following one note |
| [make-an-app.md](make-an-app.md) | Writing an app, in JavaScript or one that draws |
| [how-an-app-travels.md](how-an-app-travels.md) | One file on every device: hosts, WASI and WIT, what an app is given, what it keeps where |
| [running-bramble.md](running-bramble.md) | Install, join, update, remove |
| [security.md](security.md) | Keys, and who can do what |
| [node.md](node.md) | What runs on a node, how nodes and browsers connect |
| [storage.md](storage.md) | Mesh S3 |
| [coordination.md](coordination.md) | Membership, gossip and where consensus is needed |
| [apps.md](apps.md) | App platform, supply chain, distribution |
| [simulation.md](simulation.md) | Deterministic testing at two levels |
| [roadmap.md](roadmap.md) | Stages, experiments, open questions |
| [protocol.md](protocol.md) | What is built: message formats and rules, exact enough to implement from |
| [glossary.md](glossary.md) | The words used in code, docs and messages |
| [decisions/](decisions/README.md) | Why the built parts are as they are, with what was measured |

## Related work

Standalone libraries, already open source, that cover pieces of this design. None of them is Bramble.

| Library | What it is | Where it shows up |
|---|---|---|
| [wasmnet](https://github.com/backkem/wasmnet) | Deterministic virtual IP network made of Wasm components, on virtual time | The fabric every node sits on, and an app network per box ([node.md](node.md)); system-level simulator ([simulation.md](simulation.md)) |
| [wasmshim](https://github.com/backkem/wasmshim) | Linux userspace personality on an emulated AArch64 CPU, as a Wasm component | Real Linux software inside the simulator ([simulation.md](simulation.md)); the workbench on a box |
| [codelib](https://github.com/backkem/codelib) | Sandboxed JavaScript on Wasm, with allowlisted egress and host-held credentials | Scripted apps as a pinned engine plus readable source ([apps.md](apps.md)); its web kit loads the components in the playground |
