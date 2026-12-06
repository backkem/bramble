# Mesh S3

Potential direction, partly built. See [README.md](README.md) for framing. *Built* marks what exists today (`bramble-store`, and the node's HTTP interface); the rest is intent.

## Idea

The object store is the centre of the architecture. It holds app data, component binaries and desired state ("these apps are installed, with these settings"). Each node reads desired state and decides locally what to run. *Built:* the store holds app data. Desired state, and the store's own index, live in a small replicated map beside it, which every node reads to decide what to run; component binaries are not in the store yet.

S3 semantics suit a mesh because they are weak: whole-object writes, last writer wins, no renames, no directory atomicity.

## Design rules

- **No striping or erasure coding across nodes.** Each node holds whole objects on independent disks and stays readable alone. *Built.*
- **Buckets carry a placement rule.** Copy count and location constraints. *Built:* one rule for every object, two copies chosen by rendezvous hashing and spread over the places the boxes state; a rule per bucket is intent.
- **Writes land locally first** and replicate in the background. *Built:* a write is answered `stored` once it is on the box that took it, and `safe`, when asked for, once two boxes hold it.
- **Two write tiers:**
  - Plain writes always succeed locally. *Built.*
  - Conditional writes (`If-Match`, `If-None-Match`) need agreement and fail on the minority side of a partition (see [coordination.md](coordination.md)). *Intent.*

## Prior art: Garage

[Garage](https://garagehq.deuxfleurs.fr/) is an S3-compatible store for mismatched self-hosted nodes. It has no Raft-style consensus: CRDT metadata plus per-object read/write quorums.

Where it does not fit as-is:

- Writes need a quorum of replicas, so an isolated node cannot write by default.
- Membership changes are an operator action (edit and apply a cluster layout).
- It assumes mostly-on servers. A phone or browser tab cannot be a storage member.
- Conditional write support is unconfirmed and should be checked.
- AGPL: fine as a sidecar process, not for linking in.

Possible path: Garage as a sidecar behind Bramble's own store interface, then decide to adopt, fork or build. *Chosen instead:* a small store of our own, for these reasons; its first slice is built.

## User-facing

- **Buckets** are the share equivalent. *Built:* `PUT`, `GET`, `HEAD`, `DELETE` and listing on `/<bucket>/<key>` over HTTP, with content types; a write through it needs the owner's signature (an app's key, in its own bucket), and reads are open to the LAN. The signature guards that interface only: a member box writes the store directly (the [README](../README.md#what-is-not-there-yet) says who else can). A signature holds for 15 minutes of the box's clock, so the owner's device needs a clock within that of the box's; `bramble-access` says what that window allows.
- **Files:** WebDAV and a web file browser over buckets. Desktop file managers mount WebDAV, not S3. *Intent.*

## Open

- Apps that do not fit "stateless component plus synced state", such as SQLite files and large media libraries.
- Placement when a storage member is rarely online. *Partly built:* a box may say it is low power or ephemeral; it then holds copies only when its place has no other box up.
