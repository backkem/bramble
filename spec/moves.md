# What moves

Status: settled. What the tree gives up or renames for the model of [model.md](model.md): the
places that decide "who may" today, the crates that hold them, the words of the glossary that
clash, and every kind of request today's checks make, read in the model's words. The rungs that
move each are the access ladder's (W1 to W12); until a part is moved, its docs say so. A row
the move has done says **Moved**, with the rung or the slice that did it; the node's membership
moved by decision 0081's flag day, its slice 4 (parts 4a to 4h), which no rung's number names;
its slice 5 deleted what was left of the old membership (`bramble-membership`, gossip's version 2,
the checks of its signatures in `bramble-keys`), and only the crossing's reader of a version 2
box's stored blob stays, until the release after.

## 1. The places that decide today

| What is decided | Where today | What it becomes |
|---|---|---|
| A node is a member | `bramble-membership`'s `resolve`, from signed grants rooted at the owner key (decision 0059) | **Moved** (decision 0081's slice 4a: the node's one core; 4b: `brambled`; 4c: the crossing; 4d: the page): the core's resolution. A membership grant is a grant of the model (`connect` and `grant` on the mesh, to the node's principal); the owner's needs no invite, a member's is under the condition `invite`; removing a node is taking its grant back (rung W2, with R7), acting on a box since the flag day (4a; an invite's issuer, 4f). The old grants are read only by the crossing's reader of the stored blob (slice 5), until the release after |
| A write of the shared map | `bramble-state`: an owned key by its node, a shared key by any member | a local write asks the hook first (`write` on the node's own resource, `manage` on a deployment); what members send each other is not asked, under trusted nodes (model.md, section 9; the ledger's `kept`). No rung of the plan names the local write yet |
| A store request, an apply | `bramble-access`'s `allows`, compiled in: `Owner`, `App`, `Anyone`, from the LAN or the app network (decision 0052) | the store interface and apply ask the hook; Signature Version 4 is the adapter `sigv4`; the rule's three cases are root authority, a grant per app made at its first apply, and the standing grant G5; `Who`, `Reach`, `Act` and `allows` go (rung W3) |
| An app, or the workbench, applies apps of its own | `AppGrant`, each box's `--grant`, by hand (decision 0077), or the default of a box with a workbench (0104) | a grant from the owner to that service of `manage` on the deployments of a scope of its own, under `image`, `replicas` and `count`, `read` on the buckets there (decision 0104), and what the made apps need there with `grant`; a made app's mark is its record's issuer. `--grant` and `AppGrant` go (rung W4) |
| A request out, a tunnel out | `bramble-out-rules`, each box's `--allow` and config (decisions 0067, 0074, 0075, 0091) | `invoke` (or `connect`, for a tunnel) on a destination, with `methods`, `rate`, `wait`, `body`; signed once for the mesh, or a node's local grant for its own devices; `--allow` goes (rungs W7, W8 with V3) |
| A secret or a lease on that request | the HTTP edge device, by the rule that let the request out (decisions 0074, 0078) | `invoke` on the secret `toward` the destination; the edge carries out the answer's terms and decides nothing ([secrets.md](secrets.md); rung W7) |
| Layer 4 out | the router's uplink, the node's egress list, each box's `--way-out` (decision 0067) | `connect` on a destination, asked when the uplink is programmed; `--way-out` stays as the host's ceiling (enforcement.md, section 3; rung W8 with V3) |
| A device has a disk, is supplied an image | the host's wiring of a box, the fabric; each box's `--sign-in` (decisions 0070, 0091) | `manage` on the device under `image`, and `read` and `write` on its disk, asked by the node before it supplies; `--sign-in`'s hash becomes the owner's grant (rung W8) |
| A frame from another site | the tunnels' filters: TCP to system addresses, built in (decision 0025) | `connect` on a node (standing grant G3), the tunnel's peer a fact (rung W8) |

The rungs not yet built that would each have added one more, and what each becomes:

| Rung | Would have added | Becomes |
|---|---|---|
| C1, C2 | "one rule engine for every kind of thing asked for" | the access core; C2 keeps the sealing and the carrying |
| V3 | who writes the lists of both levels | grants on destinations, signed by the owner |
| S9 | what an app may touch | deny by default, and the grants of each service |
| B3 | a bucket given to read | `read` on a bucket, to a service |
| P3 | that device and no more | grants on a device or a disk |
| H1 | an offer between meshes | a grant naming a principal of another mesh |
| R7 | removal | taking back, one resolution with every other: **moved** (rung W2 in the simulator; on a box by decision 0081's flag day, 4a and 4b) |

## 2. The crates

| Crate | What becomes of it |
|---|---|
| `bramble-access` | becomes the access core: the model's types, every record's bytes (membership's among them), the verifiers of every adapter's evidence (its `Seen`, a signature taken once, among them), resolution, the evaluator, the hook. Its rule (`Who`, `Reach`, `Act`, `allows`, `PLACES`) and `AppGrant` go (rungs W3 and W4); membership's records **moved** in (decision 0081's flag day). Its signing of requests in S3's shape, which clients need without the core, moves to a crate of that protocol alone (`bramble-sigv4`, since W2a), which the core uses to rebuild what a signature covers |
| `bramble-membership` | **deleted** (decision 0081's slice 5): its records and resolution moved into the core at the flag day, its keys (`NodeId`, `SecretKey`, `OwnerKey`, `OwnerSecret`) and the making of signatures into a crate of their own (`bramble-keys`, since W2a), since many crates name a node id for other ends (placement, subnets). Its checks of the old grants' and invites' signatures went with it, and the checks of a leaving and an incarnation are the core's own (`said`); the crossing reads a version 2 box's stored blob without it (`bramble_gossip::crossing`), and the access rule's ledger has no line of rung `move` left |
| `bramble-owner` | unchanged in its subject (the owner secret's text, its derivations); an admission is made with the core's encoders (**moved** in decision 0081's slice 4b: its seed, mesh and admission are the core's, and it depends on `bramble-keys`). The page's `web/src/owner.ts` writes no membership byte: it asks the admission component (`components/bramble-admission`) for what to sign and for the text, signing with WebCrypto (**moved** in slice 4d) |
| `bramble-out-rules` | its rules, their matching and the cap's count go into the core (grants, conditions, `rate`; rung W7). What stays is delivery's: the words between the node and its edge (`bramble-secret`, `bramble-lease`, `bramble-wait`, `bramble-tunnel`), the credential fields dropped, the secret and lease texts, the lease kinds' seam; renamed for that subject (proposed: `bramble-delivery`) |
| `bramble-federation`, `bramble-sign-in-lease` | delivery: how a lease's value is made. Unchanged |
| `karyon-wasi` | its authenticated transport hands the hellos and link proofs to the core (adapter `link-proof`) instead of checking them (rung W8) |
| `bramble-gossip` | carries records, in its wire version 3 (records, the digest, the reconciliation of [records.md](records.md), section 5); asks the core whether each is admissible and who is a member: **moved** (decision 0081's slice 4a, mended in 4g). Its version 2 machine **went** in slice 5, and version 3 is the crate's root; its crossing's reader of a version 2 box's stored blob stays until the release after |
| `bramble-apps` | a Deployment's `metadata.namespace` names its scope (today it must be `default`) and its `metadata.name` its service (rungs W4 and W6) |
| `bramble-node` | holds the box's one core (**moved** for membership in decision 0081's slice 4a: the members, link admission's member set, refusals and removal in the core's words); every other point in it asks the hook (rungs W3, W4, W7 and W8) |
| `brambled` | `--allow`, `--grant` and `--sign-in`'s hash become records the owner's tool makes and signs (rungs W7, W4 and W8); `--way-out` stays, as the machine's ceiling. Its membership **moved** in decision 0081's slices 4b and 4c: `ctl enter` types the core's admission, `ctl remove` signs the owner's taking back, `leave --for-good` and a box's own `remove` are records its node makes, `ctl cross` crosses a version 2 mesh, `claim` is gone |

The bucket `apps` of the script apps' places, in which an app's key reaches the keys that start
with its name and `.` or `-` (decision 0052's addendum), cannot be said in the model, since it is
a comparison of a prefix of a name. Its places move to a bucket of each app's own (rungs W6 and
B1); until then the spikes that use it keep today's rule, and say so.

One more request reads differently once the rule is the model's: an app's key, from the LAN,
reading a bucket of `default` not its own. `allows` refuses it, since an app reaches only its
own; in the model G5 lets it, since `anyone` matches every ask, a key's among them (model.md,
section 6, "Subjects"), and anyone may read those buckets from the LAN. Nothing is opened that a
visitor without the key could not read; it ends with G5 (model.md, section 1).

## 3. The glossary's words that clash

Kept with a narrower meaning, renamed, or made a case of the model's word. The model's words
stand; the glossary's entries are renamed when their rung lands, not before. The words of
membership were renamed when it moved (decision 0081's flag day), each marked **done**; the
glossary keeps the old ones only as the old release's, which the crossing reads.

| Word today | Meaning today | What happens to it |
|---|---|---|
| **grant** | a signed statement about membership (`Grant`, `GrantKind`) | the model's word. The old grant became a **record** of the record set; its `Add` and owner add are grants of the model (membership grants), its seeds are not grants, and its `Remove` is a taking back. `Grant` → record, `GrantSet` → record set, `GrantId` → record id: **done** (the flag day) |
| **grant set** | the grants a node holds for one mesh | the **record set**, the same structure grown: **done** |
| **record** | one value under one key in the state store | kept there; in `spec/` "record" is always the model's signed statement, and the glossary names it "record (of the model)" |
| **subject** | the node a grant is about | the model's word: who a grant is to. A membership grant's subject is its node: **done** |
| **issuer** | the key that signed a grant or an invite | a principal that issued a record; the key is its credential: **done** |
| **owner** | the person a mesh belongs to | kept: the user whose root authority the seed states |
| **owner key** | the Ed25519 key pair of the owner | kept: the owner's root credential |
| **app grant** | the owner's start-up statement that one app may apply apps (decision 0077) | a case of the model's grant (`manage` on a scope's deployments, with conditions); the word goes with `--grant` |
| **grant** (of the host's sockets) | what `--way-out` lets the box's router reach | renamed: the host's **ceiling**; not a grant of the model (it names no principal) |
| **who** (`Who`) | owner, app or anyone, after a signature | the context's caller, made by the core |
| **reach** (`Reach`) | the LAN or the app network | the fact `via`, read by the condition `via` |
| **the rule** (access) | `bramble_access::allows` | gone: the evaluator |
| **out rule** | one entry of the out side's allow-list | gone: a grant on a destination (and one on a secret) |
| **requester** | a device by its address, or an app by its replica's key | the caller: an instance of a service, known by its port or its instance credential |
| **cap** | requests an hour per out rule | the condition `rate` |
| **secret** (of a box) | a value an out rule names, a file of one box | the model's resource `secret`; the file is where its value lives today |
| **lease** | a credential made for the occasion | kept: a secret whose value is made, used by `invoke` |
| **app key** | a key id and secret a box gives a replica | an **instance credential** of the app's service |
| **owner's signature** | the owner's request signed in S3's shape | evidence of the adapter `sigv4`, under the owner's root credential |
| **admission** (`BRAMBLE-ADMISSION:`) | a rooted seed and an owner add, as text | kept: the text of a seed and one membership grant: **done** |
| **claim** | founding a mesh by a box's own seed, with no owner key | retired with the move (decision 0081; question 11 had it after W4): every mesh is rooted, every box entered with an owner key: **done** (slice 4b) |
| **admission** (`links::Admission`) | who may speak on a link | renamed: **link admission**, the enforcement point of `connect` on the mesh (rung W8; the core's `Point::LinkAdmission` names it already) |
| **invite** | a one-time token signed by a member | kept: what the condition `invite` reads; an invite record (kind 13): **done** |
| **refusal** | why a member did not admit a joining node | renamed: **join refusal**; "refusal" is the model's (enforcement.md, section 6): **done**, its codes the core's |
| **scope** | Signature Version 4's credential scope | renamed where it stands: **credential scope**; "scope" is the model's |
| **service** | Kubernetes' word, in no shape desired state uses yet | the model's: a principal and a resource |
| **namespace** | Kubernetes' `metadata.namespace`, which must be `default` | where a Deployment names its scope |
| **device** | a device on a box's fabric | kept: the model's kind `device` means the same; a device's running code is an instance |
| **token** | what makes an invite one-time | kept with its qualifier, **invite token**; a token on a request is a **bearer token** |
| **made app** | an app applied under an app grant | kept: an app whose deployment a service applied, its record naming that service as issuer |
| **keys by hand** | the owner's secret copied to a tool | ends when a device holds a credential of its own (rung W5) |

## 4. Today's requests, in the model's words

What a stranger can read from `spec/` alone: who asks, for what, on what, and which record lets
it, for every kind of request today's checks make. Where no record lets it today, the record it
will be.

| Request (where checked) | Caller | Action | Resource | Let by |
|---|---|---|---|---|
| a link between two member boxes (every scenario) | the node | `connect` | the mesh | its membership grant |
| a newcomer presents an invite (`--test node`, `--test lan`) | anyone | `invoke` | the mesh | G4; the membership grant then made under the member's `grant` and `invite` (the core's `join`, since the flag day) |
| a box entered by an admission (`ctl enter`) | the owner | `connect`, `grant` (issued) | the mesh | root authority: the owner's membership grant (since the flag day) |
| a box removed (`ctl remove`), or leaving for good (`ctl leave --for-good`) | the owner; its admitter or inviter, or one above; the box itself | a taking back | its membership grant | root authority; the chain or the invite (records.md, section 6); its own key (since the flag day) |
| a frame between sites to a system address (`--test wan`) | the node | `connect` | the other node | G3 |
| a visitor's page view of Pages (`--test pages`, `--test front`) | anyone, `via` the LAN | `invoke` | `default/service/<Pages' name>` | G6 |
| the noticeboard in the browser of a box's own machine (`brambled --test localhost`, the page's `test:meeting-box`) | anyone, `via` the loopback, its page the app's own or a link followed | `invoke` | `default/service/board` | G6 |
| the same, asked by another site's page | anyone, `via` the loopback | `invoke` | `default/service/board` | none: refused `condition`, `page` |
| Pages' replica reads its bucket | Pages' service (its instance key, `sigv4`) | `read` | `default/bucket/<its name>` | the grant made at its first apply |
| the noticeboard's replica adds a note (`--test noticeboard`) | the noticeboard's service | `write` | `default/bucket/board`, `notes/<id>` | the grant made at its first apply |
| a second noticeboard writes the first's bucket (`--test noticeboard`) | the second's service | `write` | `default/bucket/board` | none: refused `not-granted` |
| the laptop lists a box's store (`--test terminal`) | anyone, `via` the LAN | `read` | `default/bucket/<name>` | G5 |
| the laptop deletes, puts, applies (`--test terminal`) | anyone, `via` the LAN | `delete`, `write`, `manage` | the bucket; `default/deployment/board` | none: refused `not-granted` |
| the owner's device puts and deletes (`--test terminal`, `ctl put`) | the owner (`sigv4`) | `write`, `delete` | `default/bucket/board` | root authority |
| the owner applies (`--test pages`, `ctl image`) | the owner | `manage` | `default/deployment/<name>` | root authority |
| the owner puts an image (`--test images`) | the owner | `write` | `default/image/<hash>` | root authority |
| a box supplies an image (`--test images`) | the node | `read`; then `manage` | the image; the replica | G2; G1 |
| a replica of Pages reaches another app at layer 7 | Pages' service | `invoke` | the other's service | G7 |
| the meeting device asks its relay (`--test meeting`) | `service:system/meeting` (its port) | `invoke` | `system/destination/<the relay's origin>` | a local grant of its node, from `--meet` |
| the meeting device hands its node a contact (`--test meeting`) | `service:system/meeting` | `invoke` | the node (its command `contact`) | a local grant |
| a device asks the provider with the owner's key (`--test one_key`) | the device's service (its port) | `invoke`; `invoke` `toward` it | `default/destination/https:api.example:443/v1/messages`; `default/secret/provider` | today an out rule; then two grants signed by the owner |
| an app asks out (`--test one_key`, the probe as a replica) | the app's service (`sigv4` on the second listener) | `invoke`; `invoke` `toward` it | as above | the same, `wait` and `body` as terms |
| a box's own token (`--test federation`) | the requester; then `service:system/http-edge` | `invoke` `toward` the provider; `invoke` | the lease; the token endpoint | grants stated with the lease |
| the sign-in device's tunnel (`--test sign_in`) | `service:system/sign-in` | `connect` | `system/destination/tunnel:api.example:443` | a local grant of its node |
| the workbench connects to a public address (decision 0096) | `service:system/workbench` (its port) | `connect` | `system/internet/8.8.8.8:443` | a local grant of its node on the kind, from `--workbench` |
| the workbench connects to an address of the LAN, of the machine, or by a name; asks the store | `service:system/workbench` | `connect` | `system/internet/192.168.1.1:80`; `system/service/store` | refused `condition` (`address`); `not-granted` |
| the workbench connects to the device beside it (decision 0096, `--test beside`) | `service:system/workbench` | `connect` | `system/service/beside-builder` | a local grant of its node, from `--beside` |
| that device, or another beside it, connects to anything through the node | `service:system/beside-builder` (its port) | `connect` | the Internet, a service, that device itself | none: refused `not-granted` |
| the machine's browser opens the workbench's page | anyone, `via` the loopback, with `page` | `invoke` | `system/service/workbench` | a local grant of its node, to whoever is at the machine |
| the edge asks the sign-in device for its token (`--test sign_in`) | `service:system/http-edge` | `invoke` | `service:system/sign-in` on that box | a local grant |
| the sign-in device's image opens a disk (`--test sign_in`) | the node | `manage` under `image`; the instance `read`, `write` | the device `sign-in`; its disk `sign-in` | today `--sign-in sha256:<hex>`; then the owner's grant |
| another app's image that opens a disk (`--test sign_in`) | the node | `manage` under `image` | the replica | none: refused `condition` `image` |
| the agent applies an app of its own (`spikes/seed`) | the agent's service | `manage` | a deployment in the scope the owner gave it | today `--grant`; then the owner's grant, under `image`, `replicas`, `count` |
| the workbench deploys an app of its own (decision 0104) | the workbench's service, by its port | `manage` | a deployment in the scope it was given | today the app grant a box with a workbench has; then the owner's grant, as above |
| the agent's made app reaches the agent's bucket (`spikes/seed`) | the made app's service | `read` | `default/bucket/agent` | none: refused `not-granted` |
| who made an app reads what it keeps (decision 0104) | the service that made it | `read` | the made app's bucket | the grant on that scope; `write` and `delete` there refused `not-granted` |
| `ctl made --remove` (the owner's tool) | the owner | `manage`; `delete` | the made apps' deployments; their buckets | root authority |
