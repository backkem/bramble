# The seam: one core, many enforcement points

Status: settled, on the owner's answers of 2026-12-14 (`README.md`). Where the model of
[model.md](model.md) is asked, by what, and how a build keeps it in one place. The hook's bytes
(its Rust face, a line's exact text, a refusal on each protocol) are [hook.md](hook.md)'s, each
adapter's evidence [adapters.md](adapters.md)'s.

The rule, as the project's agent instructions hold it ("Access is decided in one place"):

- **One crate decides who may do what**: the **access core**, sans-IO. The model, every record's
  bytes, the checking of every credential, grant and delegation, their resolution and the one
  evaluator are there and nowhere else.
- **Every other part of the stack is an enforcement point, and holds no rule.** At its hook it
  says what arrived, gets the core's answer, and carries it out.

This document makes that exact.

## 1. The hook

An **enforcement point** is a place where a thing is asked for: a link opens, a request arrives,
a component is to be started, an app checks a note. At its **hook** it hands the core an
**ask** and gets back an **answer**. One shape for every layer.

### What a point hands in

```text
Ask
  evidence   at most one: { adapter, bytes }    what arrived that claims who is asking, as it
                                                arrived; the point reads none of it; two are
                                                refused, who asks never in doubt
  handed     optional opaque bytes              a context an earlier answer handed on (a request
                                                the layer 7 router forwarded, a call from its node)
  action     an action                          section 5 of the model, or an app's own
  resource   as the point names it              scope, kind, id or name, subresource: names as
                                                they arrived; the core resolves them
  facts      from a closed list                 what the point knows for certain (below)
```

The **facts** a point may state, each only when it knows it for certain:

| Fact | What it is | Stated by, for example |
|---|---|---|
| `point` | which enforcement point asks (a fixed name) | every point |
| `via` | the listener or network the thing arrived through: the system segment, the app segment, the LAN, a link, a console, the machine's loopback (a fact only: no record names it) | the out side; the store interface; the layer 7 router |
| `page` | what a request says of the page that made it: `Host`, `Origin` and the `Sec-Fetch-` fields, as they arrived | the layer 7 router, for a request through the machine's loopback |
| `shown` | what a request shows that a page of the box's own may open by: `Authorization`, `Cookie` and its target, as they arrived | the layer 7 router, for a request through the machine's loopback |
| `port` | the fabric port or the address on a segment its box binds to one device | the out side's system listener; the layer 7 router for a replica |
| `method` | the request's method | layer 7 points |
| `body-length` | the request body's length, when it is stated before the body | layer 7 points |
| `destination` | where a request out goes: scheme, host, port, path | the out side |
| `image` | an image's hash, and the imports it declares | the app host before a supply |
| `deployment` | the image and replicas a Deployment names | apply |
| `secret` | a secret's name the caller gave, if it gave one | the out side |
| `asking` | the outcome of asking a person ([secrets.md](secrets.md), section 4) | a console; the page's dialog |
| `hand-to` | that a yes is to be handed on: the node key of the box that runs the instance, its name, 16 random bytes ([credentials.md](credentials.md), section 3) | the layer 7 router forwarding to a replica |

The time is not a fact of the point's: the core is given its box's clock by the node that holds
it, once, for every ask.

### What a point gets back

```text
Answer
  verdict    yes | no
  terms      what to carry out the yes within: a wait, a body bound, a secret to put on and its
             field, the credential fields to drop, the names of a set to hand over
  handed     optional opaque bytes to hand to whatever is called next
  refusal    for a no: its code, its words, what was missing, its status on the point's protocol
  line       the journal line, whole, to be written as it is
  valid      once (this thing only), or until a time (a table programmed into a router)
  permit     what the point presents to carry the yes out (section 7)
```

- A point carries out the verdict and nothing else: lets the thing through within the terms, or
  refuses with the refusal's words and status, and writes the line.
- A point never asks again for the same thing with less (no context, its own authority) because a
  delegated ask was refused (model.md, section 7).
- A point keeps an answer no longer than `valid` says; a table programmed from answers is asked
  again when its earliest `until` passes.
- An answer never reveals that a resource exists to a caller that may not `discover` it: a name
  that resolves to nothing and a thing the caller may not see are refused alike.

## 2. Adapters

A protocol's own way of saying who asks (S3's signature, a token on a request, a key proven on a
link, a console line the owner signed) is read by an **adapter**: the part of an enforcement
point that finds those bytes in the protocol and hands them to the core as evidence, in the form
the wire documents fix for that adapter.

An adapter **may**:

- find the bytes where its protocol puts them, and hand them on as they arrived, with the parts
  of the request they cover (a method, a target, the fields, a body's hash the point computed
  itself);
- carry the answer's handed context where its protocol carries one, and drop the fields the
  answer says to drop (an identity field a visitor sent, a credential a device sent).

An adapter **may not**: verify a signature, a MAC, a token or a proof; look up or compare a key,
a key id, a name or an address; take an absence to mean anyone, or the owner; remember who
someone is from one request to the next; word a refusal; keep a list of anything allowed. The
core holds, for each adapter, the verifier of its evidence.

| Adapter | Protocol | Evidence | Points |
|---|---|---|---|
| `sigv4` | requests signed in S3's Signature Version 4 shape: the owner's by Ed25519 (`BRAMBLE1-ED25519`), an instance key's by HMAC (`AWS4-HMAC-SHA256`), decision 0052 | method, target, every field as it arrived, the body's SHA-256 | the store interface; apply; image put; the out side's second listener (decision 0075); the access interface |
| `http-sig` | HTTP Message Signatures (RFC 9421) with `Content-Digest` (RFC 9530), Ed25519: signed requests that are not S3's | method, target URI, every field as it arrived | a user's tool or device (rungs W5, W9, W10); a node's request of another box's endpoint |
| `bearer` | a token on an HTTP request (RFC 6750), over TLS only | the field's bytes | layer 7 in, once a user signs in at a front with TLS (rung W9) |
| `link-proof` | the authenticated transport's hellos and link proofs (`docs/protocol.md`, "Links") | both hellos, the challenges, the proof | links between nodes |
| `mesh-link` | a principal of another mesh, as its own mesh's records state it | that mesh's records about it | a mesh link (rung H1) |

Two ways of saying who asks are **no adapter**, because nothing arrives that claims anything: the
point knows it for certain and states it as a fact.

- **The port.** A device of a box is known by the port it is plugged into, or the address on a
  segment that its box binds to it and holds it to (the router keeps a device to its own source
  address). The node started it there, so the node's core holds which instance of which service
  it is (its instance credential), and maps `port` to it. An address never speaks for anything
  else.
- **The image.** The hash of the bytes the fabric was handed, which wasmnet's admission computes.

Each adapter's evidence, byte for byte, and its verifier are in [adapters.md](adapters.md). A console
line that changes what the mesh shares is no adapter's: it is a record, signed by the owner's tool,
which the core admits by its own signature (adapters.md, section 7). A refusal's body over HTTP is
Problem Details (RFC 9457; [hook.md](hook.md), section 4). WebAuthn for a user's credential at a
front, and a bearer token's form, are rung W9's.

## 3. Where the core runs

**The principle** (question 10). The core, and everything that decides who may do what, runs in
WebAssembly system components. A native host holds none of it, except where the platform leaves
no choice; there it carries out what a component decided, and this section says why it must be
native. It is the goal function applied to access: a host's own code as small as possible, its
functions components.

### Where the core is

**One core per box, linked into its node.** The access core is a crate. It is linked into the node
component, and into nothing else that answers an ask. The node is a system component, so no
decision of the model is native. The node's hook module holds the core's state (the resolved
records, the counts of `rate`, the local grants, the table of instances the node started) and is
the only caller of the evaluator. Every point reaches a decision through its box's node:

| Where the point is | How it reaches the core |
|---|---|
| in the node (the store interface, apply, the out side, the layer 7 router, the links, the app host, the console) | it calls the hook |
| a device that carries out what its node sends (the HTTP edge device, a box's sign-in device) | it acts only on requests from its node, known by port, with the answer's terms in them; it asks nothing itself |
| the fabric adapter and the host (a supply, a start, a disk served, a router programmed) | the node asks before it asks the fabric; the fabric and the host carry it out |
| an app replica asking about its own objects | through the access interface (section 5), served inside the app's image by a component that asks its node over the app network with the replica's instance credential, deciding nothing |
| another box | it asks its own core; a request that crosses boxes carries the context its first node handed on, over an authenticated link |
| a tab | the page runs the same node component, so the same core, per node |

Each node holds the mesh's records and decides for its own box; that is what "no node is
special" asks, and under trusted nodes a member's core is believed by the others for what it
forwards.

The owner's tools (`brambled ctl`, the page's owner key) **make** records: they use the core's
encoders and a signer (hook.md, section 1), and never its evaluator.

### A crate in the node, or a component of its own

Both keep the core in system components. Which reads "as much as possible in components" better
is a question of where the boundary falls:

| | A crate linked into the node (chosen) | A component of its own, composed beside the node |
|---|---|---|
| At the record boundary | nothing crosses: gossip hands the core a record's bytes by reference, and the node's state store writes the record set from bytes the core returns | every record crosses twice (in at insert; out to gossip and to the state store) and every ask's evidence once, each a copy (a record at most 16 KiB); the core's state is written through the node's state store, or the core imports a disk and is a second writer of the box's state |
| What the build check gets | the seam by Rust's visibility: no public constructor for an answer or a permit, and checks 1 to 4 (section 7) over the crate graph and the sources | the seam by construction: the node sees only the WIT (hook.md, section 5), a `permit` is a resource handle only the core makes, and checks 1 and 2 shrink to "only the node imports it" |
| Who could import it | the node | the parts composed with the node (its fabric adapter, `bramble-disk`); never a device started through the fabric's hooks, which is not composed with the node and could only link a copy (a second core) or be handed the import by its host (wiring the goal function forbids). A device reaches the core through its node over the network either way |
| Box and browser | one code path: the page runs the same composed node | the same |

**Chosen: the crate in the node.** Today the node is the only part of a box's composition that
asks, so a boundary around the core would separate the node from itself: it would add copies and
a second keeper of state, and reach no point the crate does not reach. What the boundary gives,
a seam no code can step around, the crate gives in Rust by types only the core can make, and
section 7's checks test the rest.

**What would move it**, each a change of the composition and of no record or ask (the crate stays,
wrapped in the WIT of hook.md, section 5):

1. **The node is split.** The first part of it that becomes a component of its own in the
   composition (the store interface, the layer 7 router, the out side) and asks, makes the core a
   component of its own in the same change, since that part then imports the hook.
2. **A decision is found outside the core** that checks 1 to 4 did not catch. A boundary by
   construction then earns its copies.
3. **A point inside the composition is written in another language than Rust**, for which the
   crate's types are no seam.

### What a host keeps, and why nothing else is possible

A native host (`brambled`; the page's host layer, in TypeScript; the scenarios' harness, which
plays both) gives a box what only a machine or a browser has: sockets, files, a clock, an engine,
the browser's own interfaces. Every place where one decides or carries out something about access
today or under the model:

| What | Decides, or carries out | Why it is native | What the core hands it |
|---|---|---|---|
| `--way-out` and the operating system's limits: the box's **ceiling** | carries out; names no principal and only narrows (question 17) | the machine's sockets and files exist only in the host; a component has what the host grants it, so the grant is the host's | nothing: a flow the ceiling stops is refused in the core's form with `missing=ceiling` (the uplink journals `host-denied`) |
| wasmnet's **admission**, which hashes an image before it is compiled | carries out: it computes the fact `image` | only the host's engine compiles WebAssembly (no component instantiates it), and the bytes hashed must be the bytes compiled | the yes to supply or start, asked by the node under the image's hash; admission refuses bytes whose hash is not the one named |
| the same admission's list of the hashes that may import a disk (`--sign-in`, decision 0091) | **decides today** | — | **a move**: the image's imports become a fact of the ask the node makes before a supply (point "Wasm runtime", section 4), and the host carries out the node's answer |
| **serving a disk's files** (`brambled`'s `files`, wasmnet's disks in the simulator) | carries out; reads no byte it stores | files are the machine's | today which device is served which disk is the host's wiring (`bramble-box`'s device declarations): **a move**, to the node's start, which asks `read` and `write` on each disk (its local grants for its fixed devices) and names the disks; the host serves those |
| **the owner's tool** making and signing records and requests off the box (`brambled ctl`, `brambled key new`, the page's owner key) | neither: it states, and the core judges what it states | the owner's secret is on the owner's machine, read from a file, a terminal or a passkey, which only a host or a browser reaches | the core's encoders; the secret stays behind a signer (hook.md, section 1). **A move**: `brambled ctl` links the crate natively, and the page holds a second implementation of `bramble-owner`'s bytes in TypeScript (`web/src/owner.ts`); both are to run the same record makers as WebAssembly, keeping only the signer native (a file's key in the host; in the page, WebCrypto's non-extractable key) |
| a **key file's permissions** (the owner's key, a secret's, a lease's: `chmod 600`) | carries out a check of the machine, naming no principal | file modes are the operating system's; WASI's filesystem shows none | nothing |
| the page's **host layer**: a device's `fetch`, WebSocket and peers (decision 0067), the passkey, the tab's storage | carries out | they exist only as the browser's own interfaces | as `brambled`: the fabric's hooks after the node's yes; a passkey unlocks the owner's secret on that device, and proves nothing to the mesh by itself |
| the **scenarios' harness** | plays the hosts and nothing more; its stand-ins of the world (`px`, the provider's) are components | a test's machine | as for the hosts it plays |

**Host arguments that state policy go.** `brambled`'s `--allow` (an out rule: who may reach a
destination with which secret), `--grant` (an app's grant, decision 0077) and `--sign-in` (the
image a box runs as its sign-in device, and its disk) each name a principal or an image with what
it may do: a decision in the host, which the principle forbids. Each becomes records the owner
signs, which every box's core reads: `--allow` grants on destinations and secrets (W7, V3),
`--grant` a grant to the app's or the workbench's service (W4), `--sign-in` a grant of `manage` on the device under
the image's hash and `read` and `write` on its disk (W8, "what an image may import"). N3
(section 8) is their check. What stays a host argument is the ceiling and what only the machine
knows: its addresses, its directory, its relay's address (from which the node states its local
grants), its compile cache.

## 4. The enforcement points, layer by layer

| Layer | Point (today's part) | Asks | Says who by | On a no | Today's rule |
|---|---|---|---|---|---|
| Mesh transport | link admission (`bramble-node`'s links, karyon's access control) | `connect` on the mesh; for a peer that is not a member, `invoke` on the mesh (to join) | `link-proof` | the peer speaks only the join, or the link closes | D8: a member speaks every channel, a non-member gossip's |
| Mesh transport | a record arriving by gossip | nothing: the core checks every record as it enters (admissible or not) | the record's own signature | the record is not taken | `GrantSet::insert` |
| Between sites | the tunnels' filters (`bramble-fabric`) | `connect` on a node, at its system address | the tunnel and outer address, as facts | the frame is dropped; one line per peer and interval | 0025: TCP to system addresses, built in |
| Layers 3 and 4 | the box router, per device (`bramble-node` programs it through `bramble-fabric`) | `connect` on a service or replica | `port` | no route or no filter for it; the table is programmed from answers and asked again at their `until` | 0015: every replica reaches every replica |
| Layer 4 out | the router's uplink (`router-uplink`; the node's `UPLINK_RULES`) | `connect` on a destination | `port` | dropped; `host-denied` | the node's egress list and the host's ceiling |
| Layer 7 in | the layer 7 router (`ingress.rs`); the front relays bytes and decides nothing | `invoke` on the service a request names | none today (`anyone`, `via` the LAN or the machine's loopback, with the fact `page`: decision 0092); `bearer` later | `403`, in the core's form; the replica is handed the context the core made, any identity field the visitor sent dropped | every app open to the LAN; the loopback's requests are asked, the LAN's not yet (W8) |
| Layer 7 between services | the layer 7 router, for a replica's request to another app | `invoke` on the service | `port`, and the context handed on | `403` | none |
| Layer 7 out | the node's out side (`forward`) | `invoke` on a destination; with a secret, `invoke` on the secret `toward` it | `port` (system segment); `sigv4` (its second listener) | `403`, `413`, `429` | out rules (decisions 0067, 0074, 0075, 0078) |
| Layer 7 out | the out side, for a `CONNECT` | `connect` on a destination | `port` | `403`, `429` | tunnel rules (decision 0091) |
| Layer 7 out | the out side, for a `CONNECT` of the box's workbench (decision 0096) | `connect` on the kind `internet`, for the address it goes to, with the facts `lasts` and `networks`; again at its `until` | `port` | `403`; a tunnel that is open ends | asked: the node's local grant |
| Layer 7 out | the out side, for a `CONNECT` of the workbench to a device beside it (decision 0096, section 5) | `connect` on the service `system/service/beside-<name>`, one port, with the fact `lasts`; again at its `until` | `port` | `403`; a tunnel that is open ends | asked: the node's local grant. The switch carries no frame between such a device and any but the node; that is wiring, the same for each, and decides nothing about who may |
| Layer 7 in | the layer 7 router, for the workbench's page | `invoke` on the service `system/service/workbench` | none (`anyone`, `via` the machine's loopback, with the facts `page` and `shown`) | `403`, in the core's form; a yes that carries a cookie is answered by the router, with a page that leads on; `Authorization` and `Cookie` go no further | asked: the node's local grant, `opened` by the box's key (decision 0127) |
| System interface | whatever else the workbench, or a device beside it, opens to its node (the store, the visitors' listeners, the out side's requests) | `connect` on the service it opened, or the destination it named | `port` | `403`, before a byte of it is read further | asked: no grant names it |
| Layer 7 out | the HTTP edge device | nothing: it carries out the terms its node's request carries (the secret or lease, its field, the fields dropped, the wait) | `port`: its node | it refuses what does not come from its node | it serves its node alone; its lease source holds a lease to its host |
| Wasm runtime | the app host before a supply, and wasmnet's admission in the host | `manage` on the replica or device, under `image`; for each import that reaches a resource (a disk, `wasi:keyvalue`), `read` and `write` on it | `image` | `image-refused`, in the core's words; never started | `--sign-in`'s one hash may import a disk (decision 0091) |
| Wasm runtime | the fabric starting a box's device (`start-device`) | `manage` on the device | the node | not started; `host failed` | the device declarations of `bramble-box` |
| Wasm runtime | a disk served to a device (`brambled`'s `files`) | `read`, `write` on the disk | `port` | not served | a device opens the disks it declared |
| System interface | the store interface (`bramble-node`'s `clients.rs`, `s3.rs`) | `read`, `write`, `delete` on a bucket, its object a subresource | `sigv4`; none for `anyone` | S3's status and code, the core's words | `bramble_access::allows`; and who made an app gets and lists in that app's bucket (`AppGrant::reads`, decision 0104), as long as the app is there with its mark |
| System interface | apply over HTTP (`/_apps/`) | `manage` on the deployment (with `image`, `replicas`, `count`); `read` for its status and its file (decision 0109) | `sigv4` | `403`, the core's words | the owner only; `AppGrant` (decision 0077) |
| System interface | an image put (`_images/`) | `write` on the image | `sigv4` | `403` | the owner only (decision 0070) |
| System interface | a box's console and `ctl` | what the line does: `manage` on a deployment, `write` on a secret, `manage` on a user | a record's own signature for a record; `sigv4` for a request the owner's tool signed; a line of the node's own (`id`, `leave`, `contact` from its meeting device) asks `invoke` on the node | the console's refusal line, the core's words | the console takes every command |
| System interface | the secret manager (rung C3) | `read` on a set | `port` | the consumer is not started; the set refused whole | none |
| System interface | a box's hardware (rung P3) | `connect`, `read`, `write` on a device or disk | `port` | refused | none |
| An app's own objects | the access interface (section 5) | an app's own action on its own kind; `discover`, `connect`, `invoke` on a service | the context handed to the replica | the interface's refusal, for the app to carry out | none: an app decides alone |

Not enforcement points, and said so (model.md, section 9): what members write to each other
(the shared map, the store's copies, gossip), under trusted nodes; and a box's adverts on its LAN
(multicast DNS), which any device there hears by the LAN's nature.

Not moved yet, and to be: the meeting device's door, which admits a place of the key by its
rooms (a holder of the signaller root, decision 0064); it becomes an adapter of the owner's
credential.

## 5. An app's own objects: the access interface

What the first design called `bramble-sdk` is, under the goal function, a WIT interface,
`bramble:access`, which a system component serves inside an app's image (as `bramble-http-out`
is linked into an image for layer 7 out), and a module of the script runner for a script app. It
is the hook and nothing beside it:

| Call | What it is |
|---|---|
| `identity.context.from-field(value)` | the context the layer 7 router handed this request, from its `bramble-context` field (opaque to the app, but for the names it may show) |
| `access.check(context, action, resource)` | an ask; the answer's verdict and refusal |
| `access.require(context, action, resource)` | the same, and on a no the request is answered with the core's refusal, in the one form |
| `access.delegate(context, audience, actions, target, until)` | asks the context's user to sign a delegation; the core makes none for them (access-interface.md) |
| `services.resolve(reference)` | `discover` on a service, and its endpoints |
| `services.connect(reference)` | `connect` (or `invoke`) on a service, through the box's router |

- The context is the host's, never the app's: an app cannot make one, and passes back only what it
  was handed or its own.
- An app's own kinds and actions are stated by its desired state (model.md, section 4;
  access-interface.md, section 1); a note is a resource of kind `noticeboard.note`, and the
  board's check is `access.check(ctx, read, note)`.
- The component that serves it (`bramble-access-ask`) asks its node, signing as `sigv4` with the
  replica's instance key, and decides nothing ([access-interface.md](access-interface.md)).

## 6. The one form of a refusal and of its line

Every refusal, at every layer, has the same parts, and every answer the same line. Each point
carries the refusal in its protocol's shape (an HTTP status and body, a closed link, a dropped
frame, an image refused); the words and the line are the core's.

**A refusal**:

| Part | What it says |
|---|---|
| `code` | one of a closed list: `no-credential`, `bad-credential` (with why: malformed, unknown key, signature, clock, taken once, before the box started), `not-granted`, `condition` (with which: `until`, `not-before`, `fresh`, `rate`, `via`, `page`, `opened`, `methods`, `toward`, `body`, `image`, `replicas`, `count`, `address`, `ceiling`), `ambiguous`, `asked` (with the asking's outcome), `no-such-action`, `incomplete` (the box lacks records it was given; records.md, section 5) |
| `principal` | who asked, as the core made it (or `anyone`) |
| `action`, `resource` | what was asked, the resource as a reference |
| `missing` | what would have let it: a credential; a grant of that action on that resource; the condition that failed; and, where a person could give it, who |
| `status` | for a protocol that has one: `403`, `413` for `body`, `429` for `rate` with when to try again ([hook.md](hook.md), section 4) |
| `words` | the core's sentence for a person, saying what to change and where |

**A line**, one per answer that a point carries out (yes or no), never a value and never a
credential's bytes:

```text
access <yes|no> point=<point> principal=<who> [instance=<instance>] [for=<user>] [under=<id>]
  action=<action> resource=<reference> [by=<id>] [code=<code> missing=<what>] [repeated=<n>]
```

`by` names the record that let a yes (the grant, or root authority); `missing` names what a no
lacked. The exact text, its escaping and the rule for a flood of the same answer are in
[hook.md](hook.md), section 3.

## 7. How the rule is checked by a build

A decision outside the core must fail a check, not wait for a reader. Checks 1 to 4 and 6 are one
test in `cargo test --workspace`, built before any part moved so that every later rung is measured
by it: `xtask/tests/access_rule/` (`cargo test -p xtask --test access_rule`; no tool or
dependency of its own: `cargo metadata` and a scan of tokens). Its findings must equal, line for
line, a **ledger of what has not moved** checked in beside it (`ledger.txt`): one line per item
that still decides, with its check, its marks, the rung that moves it and the place of the plan's
table of nine. A finding the ledger lacks fails the test (a new decision outside the core), and so
does a line the tree lacks (a place that moved: the rung that moves it deletes the line in the
same commit, or writes the marks still left). The ledger only shrinks; a line is added only where
this document says why a part keeps a decision for now, and the one kind so added today is
`kept`: the shared map's owned keys, written between members, which are not a point (model.md,
section 9). `-- --ignored --nocapture print` prints the tree's findings in the ledger's form.

1. **The dependency graph.** The test reads the workspace's graph (`cargo metadata`, normal and
   build dependencies; a `[dev-dependencies]` edge is test code). The core crate may be a dependency
   only of: the node (the one decider); gossip, which carries records in the node; the owner's tools
   that make records (`bramble-owner`, and `brambled` for its `ctl`); the simulator and the
   scenarios. Any other dependent is a finding until this list names it. Each crate that is the old
   rule whole (`bramble-out-rules`) is a finding while it exists, and so is every crate that depends
   on it. (The old membership, `bramble-membership`, was such a crate until decision 0081's slice 5
   deleted it.)
2. **The hook alone.** Wherever a crate names the core, by a `use` tree, an alias or a path, it
   may name only the hook: `bramble_access::hook` and what is under it, and the sealed value's
   types the hook's `seal` and `open` take (`SecretValue`, `ToSeal`, `Outcome`,
   `DerivedSealingKey`). Any other item of the core is a finding.
3. **Types only the core can make.** Read from the core's `hook.rs`: `Answer`, `Permit`, `Spent`
   and the hook's `Refusal` have no public field, no derived or written `Default` or `From`, no
   `Deserialize`, and no public function in their own `impl` that makes one without taking one;
   `Permit` and `Spent` are neither `Clone` nor `Copy`. That a point cannot forge a yes is then
   the compiler's. What the scan cannot say yet is the other half: that each guarded operation in
   the node (a request handed to the store, an apply written into the map, a request sent to the
   HTTP edge device, a supply, a router programmed) takes a `Spent` for its action and resource,
   so that a point that does not ask does not compile. No operation takes one before W3; W3 adds
   the guarded operations, by name, to the check as each moves. A permit with a `valid` time is
   checked against the clock where it is spent.
4. **The old forms gone.** Outside the core, the simulator and the old crates themselves, the
   test finds: the core's retired items (`allows`, `Who`, `Reach`, `Act`, `PLACES`, `AppGrant` and
   its bounds, `signer`, its `Request`, `Signer`, `Seen`, `SKEW`, the old `Refusal`); any item of
   `bramble-out-rules` (`Rule`, `Requester`, the edge's secret and lease texts and kinds); and the
   names and literals of the scan's `MARKS`, each with what it is: the uplink's list
   (`UPLINK_RULES`), a tunnel's filter (`TcpTo`, `AnyTo`), what an image may import (`ImportPolicy`,
   `set_supply_admission`), the shared map's owned key (`NotOwner`), a signature of the model
   checked (`verify_grant`, `verify_invite`, `verify_link_proof`, `verify_request`,
   `verify_leaving`, `verify_incarnation`, `verify_strict`, `verify_es256`), a host argument that
   states policy in `brambled` (`--allow`, `--grant`, `--sign-in`, `--way-out`), a configuration key
   that does in the node, the fabric or the wiring (`app-grant`, `sign-in`, `way-out.allow`), and a
   credential field (`authorization`, `x-amz-date`, `x-amz-content-sha256`, `x-amz-security-token`).
   Credential fields and signature checks are not findings in N2's exempt list (`scan.rs`,
   `EXEMPT_FROM_CREDENTIALS`): a client that signs (`bramble-sigv4`, `bramble-client`), the world's
   TLS servers (`bramble-http-client`), and the world's stand-ins (`bramble-meeting-probe`,
   `bramble-provider-standin`, `bramble-way-out-probe`, the scenarios). A public `use` of a watched
   item is a finding where it is made.
5. **No default of a part's own.** A scenario runs a mesh with root authority and no other record
   (the standing grants taken back): every point at every layer refuses every ask but the
   owner's, each in the one form. It is also the closed mesh's own check, the end state of the
   standing grants (model.md, section 1). Not built: it needs the points moved (W3 on), and stays
   a reviewer's until then.
6. **The check checks.** Each of 1 to 4 has a planted fault the scanner must flag and a form it
   must not, as source texts in the test (a crate that depends on the core and one listed; a part of
   the core that is not the hook and the hook's ask; a permit with a public field, one that is
   `Clone`, an answer that derives `Default`, a spent permit with a public `new`, and the real
   `hook.rs`; the retired rule through a `use` and through the crate's alias, an out rule, the
   uplink's list, a credential field, a configuration key and a host argument, against comments,
   test modules, a method that only shares a name, and a client's credential field), and the
   ledger's comparison fails both ways on a planted ledger.

What a scan of tokens misses, and review must catch:

- a decision in plain code over plain values, which no name marks as access: an `if` on an
  address, a size, a string or a node id. One stands in the tree today and is not in the ledger:
  `bramble-node`'s `Host::frame`, which lets a non-member speak only gossip's channel by
  `self.members.contains(&peer)` (D8; W8, "a node on a link"). The scan cannot tell it from the
  same comparison deciding where a replica runs;
- a watched item reached another way: re-exported by a crate the scan does not watch, renamed by
  a type alias, or generated by a macro;
- code outside the workspace: spikes, the page's TypeScript (`web/src/owner.ts`, a second maker
  of the owner's records), and a host's native code that is not a member;
- test code, which the scan does not read (a crate's `tests/`, `benches/`, `examples/`, a file
  named `tests.rs`, an item under `#[cfg(test)]`);
- a point that asks the wrong action or resource, or asks and ignores the answer;
- a refusal a point makes for a reason that is not access (a body too large for its memory) but
  reads as one.

Check 5 and section 8's statements N3 (beyond the arguments and keys check 4 names), N5, N6 and N8
are a reviewer's; N1, N2 and N7 are check 4's as far as its names reach, and N4 is check 5.

## 8. Never outside the core, as statements a test can check

| # | Statement | Checked by |
|---|---|---|
| N1 | No crate but the core defines a type of a principal, a scope, a resource, an action, a grant, a context, a delegation or a credential. | a scan for those types outside the core (check 4) |
| N2 | No crate but the core verifies a proof of who asks of the mesh: a signature, a MAC, a token, a link proof. Verifications of other things (the world's TLS servers in `bramble-http-client`, object and image hashes) are listed as exempt by name. | a scan for verification calls outside the core and the exempt list |
| N3 | No part holds a list or a rule of what is allowed: no configuration key and no start-up argument names a principal (or a requester, a device by address, an app by name) with what it may do. | a test over the node's configuration keys and `brambled`'s arguments |
| N4 | No part has a default of its own: with root authority only, every ask but the owner's is refused at every point. | check 5 |
| N5 | No answer is used longer than it says: a permit is consumed by one operation, or carries its `until`, and a table programmed from answers is asked again when it passes. | the permit's type; a scenario in which a grant taken back stops a programmed route by its `until` |
| N6 | No refusal is worded outside the core: every refusal any point sends, and its line, are the core's. | a scenario reading every refused exchange and line of a run for the one form |
| N7 | A new thing to guard is a kind or an action stated to the core: the system's kinds and actions are listed once, in the core, and an app's are stated through the access interface. | the core's kind table is the only one (check 4) |
| N8 | No decision is copied: an answer is made once, by the core of the box that asks, and handed on, never made again by the callee from its own reading. | review, and the handed context's form (the callee cannot widen it) |
