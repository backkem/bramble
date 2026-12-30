# Node and connectivity

Potential direction, partly built. See [README.md](README.md) for framing. *Built* marks what exists today; the rest is intent.

## What runs on a node

A set of WebAssembly components on WASI 0.3, the same bytes on every host, always on [wasmnet](https://github.com/backkem/wasmnet)'s virtual network, whose TCP/IP stack serves the node's sockets. What differs per host is only how that network is wired to real infrastructure: in tests and in a browser tab, not at all (everything is simulated); on a real box, by a small host program, one static binary on any existing Linux, which wires the fabric to the box's network and keeps its disks. *Built:* the components, on the simulated network; and a first host program, `brambled`, which runs them as a native process with the box's disks in files, so far between processes on one machine. *Intent:* that program on real machines, and a bootable image later. Rust is the language.

| Layer | Job | Possible source |
|---|---|---|
| Identity | Per-node key generated at first boot; signed member list | *Built:* an Ed25519 key per node and a set of signed records (`bramble-access`, the access core); a mesh rooted in an owner key, which admits boxes by admissions; any member may invite another box; the owner, or the box that admitted or invited one, takes a box out, and a box takes itself out for good (`bramble-owner` carries the owner's secret) |
| Links | Discovery, mutually authenticated links | *Built:* [karyon](https://github.com/karyontech/karyon)'s `karyon_p2p` over TCP, whose transport proves each end's node id; not encrypted yet; boxes on one LAN find each other and a box in no mesh by mDNS (`bramble-mdns`). *Intent:* encryption |
| Gossip | Membership, health, desired state | *Built:* `bramble-gossip` (records and health) and `bramble-state` (a replicated map for desired state), sans-IO state machines |
| Store | Independent disks, replicated objects, S3 API | *Built:* `bramble-store` and an S3-shaped HTTP interface, written to through it only with the owner's key or an app's key for its own bucket, and read by anyone on the LAN (the key guards that interface only: [Security](security.md) says who can still write); see [storage.md](storage.md) |
| Host | Wasmtime, one virtual network per app | wasmnet. *Built:* an app network with a segment and a subnet per box, which every app on the box shares, and a router per box |
| Reconciler | Runs whatever desired state assigns to this node | *Built:* `bramble-apps` and the node's app host, which runs each replica as a device of its own |
| Gateway | Serves the dashboard, routes HTTP to apps | *Built:* a layer 7 router in every node, and a front per place that answers apps' LAN names. *Intent:* the dashboard |

## Node to node

- **Same LAN:** mDNS finds peers, links connect them, the member list says which keys to accept. *Built:* all three, on the simulated network and between processes on one machine: a new box hears the mesh and joins with an invite and no address.
- **First node:** advertises that it is in no mesh; the first browser to reach it brings it in. *Built:* every mesh is rooted in the owner's key, not in a first box: a box enters with an admission the owner's tool signs (`brambled ctl <dir> enter <key file>`, or the playground for its own boxes); a browser brings one in by a code that both sides show.
- **Later nodes:** "add a node" in the dashboard produces an install one-liner or image carrying the mesh public key and a one-time join token. The box boots and joins without a ceremony. *Built:* the token (an invite from any member, presented to any member it can reach), and the owner's admission, which needs no member; the dashboard and the installer are intent.
- **Across sites:** *Built:* boxes at two places behind home routers reach each other over tunnels between those routers, directly where one side is reachable and otherwise through a member both can reach. NAT traversal through a signalling server later.

## Browser to mesh

A ladder, because LP2P and Local HTTPS are not in browsers yet.

1. **Plain `http://<app>.local`.** Served by whichever node holds the place's way in. *Built:* a front per place that answers each app's LAN name (`noticeboard.local`) by mDNS at an address that moves to a live box. Not a secure context: no passkeys, no service worker.
2. **PWA on a real HTTPS origin.** Connects to the local node over WebTransport with a pinned certificate hash. Gives passkeys and offline use after the first load. The PWA must be loaded once from the internet. Local network permission prompts and Safari support need testing.
3. **LP2P and Local HTTPS.** Free once browsers ship them. The Open Screen Protocol, once the plan for links between nodes, would be the browser-facing listener only: nodes speak karyon to each other.

## Later

- **Browser tab or phone as a node:** component host and network stack in a tab, a data channel or WebTransport as the link, a service worker mapping fetches onto mesh sockets. *Built:* the node's components run in a tab on wasmnet's network there (the [playground](https://backkem.github.io/bramble/)), and a box may say it is low power or ephemeral, so that it holds copies and serves only when its place has nothing else. Two tabs join their simulated networks over a WebRTC data channel, meeting through a signalling relay, and are one mesh. A tab, a phone and a `brambled` box of one key are members of one mesh.
- **Phone as witness:** a vote-only member for two-node meshes (see [coordination.md](coordination.md)).
- **Multi-hop overlay:** open whether identity-addressed streams are enough or an IP overlay with a routing protocol is needed. *Built so far:* an IP overlay of wasmnet's: system addresses for the boxes, app subnets routed between them, tunnels between places.
- **Passkey as the owner credential.** *Built, in the playground:* the owner's key comes from a passkey, an imported key or a random one, and tabs of one key are one mesh. A passkey for a real box, and keys narrower than the owner's, are intent.
