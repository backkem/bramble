# Stages and experiments

Potential direction, partly done. See [README.md](README.md) for framing. The first three stages need no consensus.

## Where it stands

A box runs in a browser tab (the [playground](https://backkem.github.io/bramble/)), as a process on Linux, macOS and Windows (`brambled`), in an app on an Android phone, and in a program with a window. All are the same components. A mesh is rooted in its owner's key; tabs, phones and boxes join it by a code or by that key, meet through a relay and link directly. Apps are added as files, made at a box's own workbench, or drawn on the device's GPU. Next: encryption of the node's own links, and keys narrower than the owner's.

## Stages

1. **Two daemons find each other.** Claim, join, gossip. Done when killing one shows up on the other, and the same scenario passes in the deterministic simulator. *Done*: a box killed is seen `down` by the others, and comes back from its files.
2. **Dashboard.** Nodes, disks, capacity, health, "unclaimed node found". Any node renders the whole mesh from gossip. Done when a second node can be claimed from a browser. *Built as an app:* on a phone and on a computer, with the boxes, what runs and what it takes; and in the playground, for its own mesh.
3. **Buckets and Files.** Done when pulling the plug on a node loses nothing. *Buckets done:* every object on two boxes, restored when a box is lost, served over an S3-shaped HTTP interface where only the owner (or an app, in its own bucket) may write and anyone on the LAN may read. Files (WebDAV, a file browser) not started.
4. **Apps.** Component host, manifests, per-node reconciler, hostile-app test. Done when an app moves to another node on its own. *Done, but for the hostile-app test:* a reconciler on every box, an app host that runs replicas as devices, two apps of ours (static pages, and a noticeboard that writes), any app as a file, and a workbench to make one at, and a stand-in when a replica's box is gone.
5. **Secure ingress and remote access.** PWA, passkey as owner credential, signalling server. *Started:* tabs of one owner key meet through a signalling relay ([siggy](https://github.com/backkem/siggy)) and link directly; in the playground the key may come from a passkey. Remote access to a box, and a passkey for one, are not built. A visitor on the LAN reaches an app by its name over plain HTTP; places are joined by tunnels between their routers.
6. **Bootable image, phone as witness, GPU apps.** *Partly:* an app draws on the GPU of the device in front of you.

The `cas` primitive lands between stages 4 and 5, when the first at-most-one app needs it.

## Experiments

| Experiment | Question |
|---|---|
| Mesh-in-a-box simulator | Can every later experiment be tested deterministically? *Yes, so far:* every built part is tested at the protocol level and on wasmnet, seeded |
| Membership without a master | What does a partitioned node accept after an unseen revocation? *Built:* the owner removes a box; one that is cut off honours it when it hears of it |
| Garage under mesh conditions | Adopt, fork or build the store? *Built our own*, small: whole objects, rendezvous placement, copies pulled |
| Control plane in the bucket | Do nodes converge when both halves of a split change desired state? *Yes, in simulation:* desired state is in the shared map, and both halves' edits converge after the heal |
| `cas` backends compared | Raft vs CASPaxos-style vs BFT baseline at home scale |
| K3s without quorum | What breaks, and which workload guarantee classes fall out? |
| Component app on the store | Can a stateless component plus a bucket move between nodes with a browser connected? *Yes, in simulation:* Pages and the noticeboard |
| Hostile-app test | Does the platform contain malicious components? |
| Browser tab as a node | Is ingress simply "the browser joins the overlay"? *Partly:* a tab, a phone and a process are members of one mesh, linked over WebRTC |
| Multi-hop overlay | Identity-addressed streams or an IP overlay? *An IP overlay so far*, of wasmnet's |
| Capability-aware placement | Does one portable binary hold up for accelerators? |
| zkVM compilation proof | Proving cost per kilobyte of source for a small compiler |

## Open questions

- Offline first contact from a stock browser.
- Revocation under partition.
- State for apps that are not "component plus bucket".
- Which first-party apps make the platform useful without a catalogue.
- One implementation language, or a defined seam between Go and Rust. *Settled:* Rust, with the node as WebAssembly components.
