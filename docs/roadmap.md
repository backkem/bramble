# Stages and experiments

Potential direction, partly done. See [README.md](README.md) for framing. The first three stages need no consensus.

## Where it stands

Everything built runs on a simulated network: in tests, and in a browser tab (the [playground](https://backkem.github.io/bramble/)). A first host program, `brambled`, runs the same node as a native process per box, with its state in files and discovery on the LAN; its checks run several boxes on one machine, and nothing has run across real machines. A mesh can be rooted in an owner's key, which admits boxes with no member inviting them; tabs of the playground that hold one key (copied, imported or from one passkey) are one mesh, meeting through a signalling relay, and a `brambled` box enters it from the same key file. Writes through the store's HTTP interface need the owner's key (an app's, for its own bucket); reads stay open to the LAN, and members, a box's console and the links are not asked for the key (the [README](../README.md#what-is-not-there-yet) says what that leaves open). Next, before anyone can run a mesh at home: encrypted links, keys narrower than the owner's, and removing a member.

## Stages

1. **Two daemons find each other.** Claim, join, gossip. Done when killing one shows up on the other, and the same scenario passes in the deterministic simulator. *Done in simulation*, at both levels, and as native processes on one machine (`brambled`): a box killed is seen `down` by the others, and comes back from its files.
2. **Dashboard.** Nodes, disks, capacity, health, "unclaimed node found". Any node renders the whole mesh from gossip. Done when a second node can be claimed from a browser. *Not started.* The playground shows boxes, health and copies, but it is a page about a simulated mesh, not a dashboard of a real one.
3. **Buckets and Files.** Done when pulling the plug on a node loses nothing. *Buckets done in simulation:* every object on two boxes, restored when a box is lost, served over an S3-shaped HTTP interface where only the owner (or an app, in its own bucket) may write and anyone on the LAN may read. Files (WebDAV, a file browser) not started.
4. **Apps.** Component host, manifests, per-node reconciler, hostile-app test. Done when an app moves to another node on its own. *Done in simulation, but for the hostile-app test:* a reconciler on every box, an app host that runs replicas as devices, two apps (static pages, and a noticeboard that writes), and a stand-in when a replica's box is gone.
5. **Secure ingress and remote access.** PWA, passkey as owner credential, signalling server. *Started:* tabs of one owner key meet through a signalling relay ([siggy](https://github.com/backkem/siggy)) and link directly; in the playground the key may come from a passkey. Remote access to a box, and a passkey for one, are not built. A visitor on the LAN reaches an app by its name over plain HTTP; places are joined by tunnels between their routers.
6. **Bootable image, phone as witness, GPU apps.** *Not started.*

The `cas` primitive lands between stages 4 and 5, when the first at-most-one app needs it.

## Experiments

| Experiment | Question |
|---|---|
| Mesh-in-a-box simulator | Can every later experiment be tested deterministically? *Yes, so far:* every built part is tested at the protocol level and on wasmnet, seeded |
| Membership without a master | What does a partitioned node accept after an unseen revocation? *Open:* removal is not built |
| Garage under mesh conditions | Adopt, fork or build the store? *Built our own*, small: whole objects, rendezvous placement, copies pulled |
| Control plane in the bucket | Do nodes converge when both halves of a split change desired state? *Yes, in simulation:* desired state is in the shared map, and both halves' edits converge after the heal |
| `cas` backends compared | Raft vs CASPaxos-style vs BFT baseline at home scale |
| K3s without quorum | What breaks, and which workload guarantee classes fall out? |
| Component app on the store | Can a stateless component plus a bucket move between nodes with a browser connected? *Yes, in simulation:* Pages and the noticeboard |
| Hostile-app test | Does the platform contain malicious components? |
| Browser tab as a node | Is ingress simply "the browser joins the overlay"? *Partly:* the node's components run in a tab, on a simulated network there, and two tabs join their networks over a WebRTC data channel |
| Multi-hop overlay | Identity-addressed streams or an IP overlay? *An IP overlay so far*, of wasmnet's |
| Capability-aware placement | Does one portable binary hold up for accelerators? |
| zkVM compilation proof | Proving cost per kilobyte of source for a small compiler |

## Open questions

- Offline first contact from a stock browser.
- Revocation under partition.
- State for apps that are not "component plus bucket".
- Which first-party apps make the platform useful without a catalogue.
- One implementation language, or a defined seam between Go and Rust. *Settled:* Rust, with the node as WebAssembly components.
