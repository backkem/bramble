# Membership and coordination

Potential direction, partly built. See [README.md](README.md) for framing. *Built* marks what exists today; the rest is intent.

## Idea

Shrink the part that needs consensus instead of picking a different consensus protocol. Joining the mesh should never be a visible cluster operation.

| Tier | State | Mechanism |
|---|---|---|
| 1 | Membership, health, desired state, most data | Gossip plus CRDTs. No consensus. *Built:* membership as a set of signed grants, health by heartbeats (incarnations signed, and `down` by each node's own observation: decision 0065), desired state and the store's index in a replicated map (last writer wins by a logical clock), objects copied by the store |
| 2 | Conditional writes, at-most-one leases | Single-key consensus over that key's replica set (CASPaxos-style). No leader, no log. Maps onto `If-Match`. *Intent:* nothing of tier 2 is built |

One interface for tier 2: `cas(key, expected, new)`.

Two-node meshes: a phone or browser tab as a vote-only witness.

## Why not a replicated log

**Raft:**

- Membership is consensus state. Adding a node needs the existing majority.
- Two nodes tolerate zero failures. Home meshes are often one to three nodes.
- Losing a majority needs manual recovery.
- Everything is ordered through one leader, and most state needs no ordering.

**Avalanche (Snow family):** built for thousands of staked validators. Sampling degenerates to polling everyone at home scale, and it tolerates fewer offline nodes than Raft.

**BFT (for example Commonware simplex):** needs `2f+1` of `3f+1`, so four nodes to survive one failure, against faults a single owner does not have. Membership is still a fixed set changed through the log.

"Permissionless" in those systems rests on stake. A home mesh has no stake, so the member set is known once auth is a separate layer.

## Membership

- Signed add and remove grants in a CRDT. *Built:* a set of signed records, each naming the records its issuer had seen, which every member resolves to the same member set; a grant counts only if its issuer could make it in its own past. Adding and removing are built: a removal is a taking back, by the owner, by the member that admitted or invited the box (or one above it), or by the box itself, for good.
- Open: what a partitioned node accepts after a revocation it has not seen. The intended rule: a removal beats everything the removed node issued that the removal had not seen, and is permanent for a key.
- Settled: pairing with one node vouches for the whole mesh. An invite from any member admits a node to the mesh, and the inviter need not be online when it is used; a member that has seen a token used refuses it for another node.
- Settled: a mesh can be rooted in the owner's key instead of in a first box. Its seed is signed by the owner key and admits nobody; the owner admits each box with a signed admission, with no member online, and two groups of boxes admitted by one key are one mesh when they meet. *Built:* the playground's tabs (the key from a passkey, an imported key or a random one) and `brambled` boxes enter meshes this way.
- Changing a key's replica set is still a reconfiguration, only smaller and lazier.

## Workload guarantees

One guarantee does not fit all apps. Candidate classes:

- May duplicate under partition. *Built:* the only class so far. Every box works out the same placement from the shared map; when a replica's box is gone, a stand-in starts elsewhere, and both sides of a split run what they can reach.
- At most one; freezes on the minority side.
- Pinned to a device.

## Where BFT could fit later

- Federation between households that do not trust each other.
- Independent rebuild attestation (see [apps.md](apps.md)).
