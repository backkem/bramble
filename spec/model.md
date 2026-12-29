# The access model

Status: settled, on the owner's answers of 2026-12-14 (`README.md`). What may do what in a mesh,
as concepts: principals, scopes, resources, actions, grants, contexts, and how they are resolved
and evaluated. The bytes of every record are [records.md](records.md)'s; how a credential travels
on a request, [credentials.md](credentials.md)'s and [adapters.md](adapters.md)'s. Secrets under
this model are in [secrets.md](secrets.md); where it is asked, and by what, in
[enforcement.md](enforcement.md); what the tree gives up for it, in [moves.md](moves.md).

The whole model, in one line each:

```text
Principal  = who        a user or a service; an instance is a credential, not a principal
Scope      = where      flat; every service and resource is in exactly one
Resource   = what       mesh, scope, kind, id, subresource
Action     = operation  discover, connect, invoke, read, write, delete, manage, grant
Grant      = permission subject, actions, target, issuer, constraints; allow only
Context    = for whom   caller, on behalf of, delegation
```

Everything else is a configuration of these: private and public services, the members of a mesh,
an app's own storage, a secret used toward a provider, an agent acting for a person. There is one
evaluator, in one crate (the **access core**), and every other part of the stack asks it.

## 1. The mesh: the root of trust

A **mesh** is a trust domain: the boxes, principals, scopes and resources under one **seed**,
named by its **mesh id** (the seed's record id, 32 bytes; `docs/protocol.md`, "The records of
membership").

- A **rooted mesh** (decision 0059) has an owner. Its seed, the rooted seed, names the **owner
  key**. The seed states two things at once: the mesh, and its **owner**, a principal of kind
  user (section 2) whose root credential is the owner key.
- The owner holds **root authority**: every action, `grant` included, on every resource of the
  mesh, present and future. Root authority is not a grant: no record states it and none can take
  it back. It is where every chain of grants starts (section 6).
- A mesh needs no server. Every box holds the mesh's records, resolves them by one pure function
  and evaluates by one pure function; boxes that hold the same records at the same time give the
  same answers.

A **claimed mesh** (`claim`) had no owner key, and every member held root authority. It is retired
with the move of the node's membership onto the record set (question 11; decision 0081, section 5):
every mesh is rooted, and no owner key is made on a box. A box of an older release may still hold
one; it does not cross by itself (`crates/brambled/release/UPGRADING.md`). Everything below is
said of a rooted mesh.

### Standing grants

A rooted seed implies a short list of **standing grants**, the same in every mesh and fixed by
this document. They are records like any other for the evaluator (each has a fixed id derived
from the mesh id), so they are evaluated by the same code and the owner can take each back
(section 6). They are what "member" and "trusted node" mean (section 9), and what keeps
today's behaviour while the rest is stated.

| # | Subject | Actions | Target | Conditions | What it is today |
|---|---|---|---|---|---|
| G1 | `members` | `manage` | every replica, in every scope | | every box runs replicas and makes their keys (decisions 0017, 0052) |
| G2 | `members` | `read` | every image, in every scope | | a box reads an image from the store to supply it (decision 0070) |
| G3 | `members` | `connect` | every node | | links, and tunnels between sites to system addresses (decision 0025) |
| G4 | `anyone` | `invoke` | the mesh | | a box that is not a member presents an invite (D8: the join, gossip's channel only) |
| G5 | `anyone` | `read` | every bucket of `default` | `via` the LAN | unsigned reads from the LAN (decision 0052, "Reads") |
| G6 | `anyone` | `invoke` | every service of `default` | `via` the LAN or a front, or the box's own machine (`loopback`) | every app is open to its site's visitors through the layer 7 router (decisions 0023, 0030), and to the box's own person by a port of its machine's loopback (decision 0092) |
| G7 | the services of `default` | `connect`, `invoke` | every service of `default` | | every replica reaches every replica on the app network (decision 0015) |

Each member's own membership grant (section 6, "Membership") carries what is particular to one
node; the rest is G1 to G7.

**G5 to G7 are a transition** (question 8). They keep today's openness so that nothing breaks
when the model is first asked. The end state is a **closed mesh**: G1 to G4 are what membership
needs and stay; a new mesh states nothing else for anyone, and each app's Deployment (applied, and
so signed, by the owner or a principal within its grant) states the grants its service needs: who
may visit it, which services it calls, which buckets it reads. Each goes when what replaces it
exists:

| Goes | When these have landed | Replaced by |
|---|---|---|
| G5 (`anyone` reads `default`'s buckets from the LAN) | W6 (buckets stated in scopes) and the data ladder's B3 (reads from the LAN asked per bucket) | a grant per bucket the owner opens, `anyone` `read` `via` the LAN |
| G6 (`anyone` visits every service) | W4 (an app's Deployment states its grants, signed at apply) and W8's layer 7 point (the router asks `invoke` per service) | each app's own `anyone` `invoke` on its service, `via` the LAN or a front, as its Deployment states |
| G7 (every service of `default` calls every other) | W4, and W8's layer 7 between services and layers 3 and 4 between replicas (S9: deny by default) | the grants each Deployment states for the services it calls |

When the three have landed, the owner's tool founds every new mesh with G5 to G7 taken back in its
first records, and offers the same to an existing mesh once each of its apps states its own;
G5 to G7 then stay in this document only so that a taking back can name them. Build check 5 of
[enforcement.md](enforcement.md), section 7 (a mesh with root authority and nothing else refuses
every ask but the owner's), is then the end state's own check: the closed mesh is that mesh, with
G1 to G4 and what each Deployment states.

### Local grants

A node is the box. What the box's own fixed devices may do on that box (the meeting device's
request to its relay, the sign-in device's tunnel to its provider, the HTTP edge device serving
its node alone) is stated by the node itself from the box's own configuration, as **local
grants**: grants whose issuer is the node, whose subject is an instance running on that box, and
whose target is in scope `system`: one of that box's own resources, or a destination the box's
configuration names (its relay, its provider). A local grant is held by that node's
core alone, never spread and never accepted by another box. It is how a box's fixed core is told
what it is, and it is evaluated as every grant is (decisions 0067, 0091: "the node writes the rule
itself").

One local grant has no service for its subject (decision 0096): a node may open a service of scope
`system` that an instance of the box stands for to whoever is **at the box's machine**: `anyone`,
`invoke`, `via` the machine's loopback alone, and `opened` by what the box's key for that page makes (section 6; decision 0127), since
whoever is at the machine may be another user of it. It opens a page of the box's own, and nothing else: no other action, no other way in, no service of the mesh's.

## 2. Principals

A **principal** is who asks. There are exactly two kinds.

| Kind | Represents |
|---|---|
| **user** | a person; an autonomous agent acting as a person; automation acting as a user |
| **service** | an app; a system service; a node; a background worker; a gateway |

Both kinds authenticate, receive grants, issue records (within what they hold), and appear in a
context. A service is also a resource (kind `service`, section 4): it acts, and it is acted on.

```text
Principal
  mesh    MeshId                    the mesh that stated it; kept for a principal of another mesh
  id      PrincipalId (32 bytes)    fixed when it is first stated; never changes, never reused
  kind    user | service
  scope   ScopeId                   a service's: exactly one; a user has none, it belongs to the mesh
```

A principal is named in text as `user:<name>` or `service:<scope>/<name>`, and referred to
everywhere else by `(mesh, id)` (section 3, "References").

### What a principal's identity is independent of

A principal's id is fixed when it is first stated (by the record that states it; for a node, by
its first membership grant; for the owner, by the rooted seed) and does not depend on:

- **its keys**: credentials are bound to it and taken back from it, and its id stays;
- **its addresses**: an IP address is a routing identifier, never a credential; an address
  speaks for an instance only as a fact its own node knows for certain
  ([enforcement.md](enforcement.md), "Adapters");
- **its placement**: where its replicas run, how many, and on which boxes;
- **its image and software version**: a new image of an app is the same service;
- **its name**: a name is an alias, and a rename changes the alias only.

How an id is derived:

| Principal | Its id is derived from |
|---|---|
| the owner | the mesh id alone (the rooted seed states it) |
| a node | the mesh id and the node key it was first admitted with, so that two admissions of one key state one principal |
| any other user or service | the record that states it |
| a principal of another mesh | that mesh's id and its id there, both kept |

### Credentials

A **credential** is what proves that a request comes from a principal. It is not the principal.

```text
Credential binding
  principal  PrincipalId
  credential the credential's kind and what verifies it: a public key; for an instance key, its
             id; for a protocol that verifies by a shared value, the secret that holds the value
  issuer     who bound it (a principal able to manage the principal's credentials)
  until      optional: when it stops
```

- A credential is **added** by a record that binds it, signed by a principal that holds `manage`
  on the principal (section 5), and **taken back** alone by a taking back of that record. The
  principal, its grants and its other credentials are untouched.
- A credential acts as its principal, wholly. Something narrower than a principal is another
  principal, or a delegation (section 7), never a credential with limits of its own.
- A credential is bound to at most one principal. Two records that bind one credential to two
  principals, neither seeing the other, make it count for **neither** until one is taken back:
  who asks must never be in doubt.
- The **owner key** is the owner's **root credential**, bound by the seed. It cannot be taken
  back without founding another mesh. Other credentials of the owner (one per device of the
  owner's) are bound by records the owner signs, and each is taken back alone (question 18).
- A **node key** is its node's credential, bound by the node's membership grant.

Credentials of the model prove who asks *of the mesh*. What the mesh presents *to the world* (a
provider's API key, a box's federation key, a sign-in held by a sign-in device) are not
credentials of the model: they are secrets ([secrets.md](secrets.md)).

### Instances

A running **instance** (an app's replica, a box's meeting device, its HTTP edge device, its
sign-in device) is not a principal. It holds an **instance credential** that proves it stands for
a service.

- An instance credential is made by the node that starts the instance, for the service the
  instance runs, at the start, and ends when the instance stops. The node may make it because it
  holds `manage` on replicas (standing grant G1), or, for the box's own devices, by its local
  grants.
- It is known only to that node's core: it is never spread and no other box checks it. A request
  of the instance that leaves its box carries the context its node handed on (section 7), not the
  instance credential.
- Today's forms: an app's key (decision 0052), made per replica and held by its box; and a device
  of the box known by where it is plugged in (its address on the system segment), which the node
  knows for certain because it started the device there ([enforcement.md](enforcement.md),
  "Adapters").

### Where each actor falls

| Actor | In the model |
|---|---|
| the owner | user `owner`, root authority; root credential the owner key |
| one of the owner's devices (a tab holding the key, a laptop with a key file) | a credential of the owner. Today each holds the root credential itself (decision 0064); a device credential of its own, taken back alone, is the model's |
| a node | a service of scope `system`, one per node; credential its node key; admitted by its membership grant |
| an app (a Deployment) | a service of the Deployment's scope (`default` for every app today) |
| an app replica | an instance of its app's service; credential the key its box made for it |
| the HTTP edge device, the meeting device, the sign-in device | instances of system services (`service:system/http-edge`, `service:system/meeting`, `service:system/sign-in`), one instance per box; credential: the port they are plugged into, as their node knows it |
| the agent (decision 0076) | a service (its harness app). Acting for a person, it is the caller of a context whose `on_behalf_of` is that person (section 7). A user identity for its own activities, beside the service, is possible and not stated today |
| an app the agent made (decision 0077) | a service in the scope the agent manages (moves.md: the app grant) |
| a visitor on a site's LAN | no principal: an ask with no credential, matched only by grants to `anyone`. Signed in at a front, a user (rung W9) |
| the terminal's laptop | a visitor; holding the owner's key file, a device of the owner's |
| a principal of another mesh | a foreign principal: its own mesh's id and its id there (section 11) |

## 3. Scopes

A **scope** is a logical namespace, an administrative boundary and the default boundary of
isolation.

```text
Scope
  id    ScopeId (32 bytes)   fixed; never changes
  name  alias                unique in the mesh; may be changed
```

- **Flat.** No scope is in another.
- **Exactly one.** Every service and every resource of a scoped kind (section 4) is in exactly
  one scope, and **stays in it**: moving a thing to another scope is stating a new thing there,
  since grants over "every resource of a kind in a scope" would otherwise change under their
  holders.
- **Users are in none.** A user belongs to the mesh and may hold grants in many scopes.
- **No access between services of one scope** follows from sharing it. A grant whose subject is
  "the services of a scope" is how a scope is shared (section 8).
- `system` and `default` exist in every mesh, with ids derived from the mesh id, stated by no
  record. `system` holds the mesh's own: its nodes, its system services, the devices and disks of
  its boxes. `default` holds everything else that exists today: every app, bucket, image and
  secret (a Deployment must leave `metadata.namespace` as `default` today; that field is where a
  Deployment names its scope).
- Other scopes (`alice`, `family`, `home-automation`) are conventions, not types: each is stated
  by a record, by a principal that holds `manage` on the kind `scope`.
- `user`, `group`, `mesh` and `scope` are not names a scope may take (they are taken by references,
  below).

### Names and ids

An identifier may be compared for access only if it cannot be re-pointed.

- A thing that is **stated** (a scope, a user, a service, a group, a stated bucket, a secret, a
  set) has an id fixed by the record that states it, and a **name** that is an alias: a record
  may move the name to another thing. Records hold ids; a name is resolved to an id at the
  moment it is used, by the core, and never compared for access.
- A thing that is **named** by what it is (an object key within a bucket, an image by its hash, a
  destination by its origin, a node by the key it was first admitted with, a replica by its box
  and name, an app's own resource by the app's id for it) has that as its id. It cannot be
  re-pointed, so it may be compared, by the core, by equality, or as a subresource under a path
  that ends at a separator.
- No comparison of a prefix of a name decides access: that is the fault of today's rule, in which
  the key of an app `a` reaches the places of an app `a-b` (decision 0052's addendum).
- Until a rung states them, today's buckets and services are named by their names in `default`
  (they have no alias records yet, so a name cannot be re-pointed); each becomes stated as its
  rung moves it (moves.md).

### References

A resource's canonical reference, for people, lines and tools:

```text
bramble://<mesh>/<scope>/<kind>/<id or name>[/<subresource>]
bramble://<mesh>/user/<id or name>
bramble://<mesh>/group/<id or name>
bramble://<mesh>/scope/<id or name>
bramble://<mesh>/mesh
```

`<mesh>` is the mesh id in hex, or a local alias a person gave it on their own device (meshes
have no names of their own). A reference that holds names is read by resolving each name, in
order, at the moment of use; a record never holds one. Examples:

```text
bramble://<mesh>/default/bucket/board
bramble://<mesh>/default/bucket/board/notes/n1            an object, as a subresource
bramble://<mesh>/default/service/noticeboard
bramble://<mesh>/system/service/http-edge
bramble://<mesh>/default/secret/provider
bramble://<mesh>/default/destination/https:api.example:443/v1/messages
bramble://<mesh>/user/owner
```

*Leans*: RFC 3986 for the reference's syntax (the mesh id in lower case, since a URI's authority is
compared without case), with a destination's origin
escaped as one segment.

## 4. Resources

Everything that can be accessed or managed is a **resource**.

```text
Resource
  mesh         MeshId
  scope        ScopeId, or the mesh itself for a kind that is in no scope
  kind         Kind
  id           its id (stated) or its name (named), section 3
  subresource  optional: a path within it ("notes/n1"), segments separated by "/"
```

### The kinds the system defines

| Kind | Scope | Stated or named | What it is in today's tree |
|---|---|---|---|
| `mesh` | none | the mesh id | the mesh: who is a member, its links, its records |
| `scope` | none | stated | a scope (section 3) |
| `user` | none | stated (the owner: by the seed) | a user principal as a thing to manage: its name, its credentials |
| `group` | none | stated | a set of principals, by records; groups do not nest |
| `service` | one | stated (named, until rung W4) | a service principal as a thing to reach: an app, a system service, a node's service |
| `deployment` | the service's | the service's id | a service's desired state, `apps/<name>` in the shared map, and its status |
| `replica` | the service's | its box and name | an instance: an app replica, a box's own device as it runs |
| `node` | `system` | the node's first key | a member box: its facts (its owned keys in the shared map), its system address, its commands (`contact`, `id`) |
| `device` | `system` | its box and role | a device on a box's fabric as a slot: started, stopped, supplied an image, given disks (decision 0067) |
| `disk` | `system` | its box and name | a disk a device is served: `state`, `objects`, a device's own (`secrets`, `leases`, `meeting`, `sign-in`) |
| `bucket` | one | named (stated, from rung B1) | a bucket of the store; its objects are its subresources, by object key |
| `image` | one | its hash | an image by reference, `_images/<hex>` (decision 0070) |
| `secret` | one | stated | a secret ([secrets.md](secrets.md)); today a box's `<dir>/secrets/<name>` or a lease's text |
| `set` | one | stated | a set of secrets and plain values one consumer is given whole ([secrets.md](secrets.md)) |
| `destination` | one | its origin | a place outside the mesh a request may go: a scheme, host and port; its paths are its subresources (today: what an out rule's `to` names) |
| `internet` | `system` | an address and port (`8.8.8.8:443`, an IPv6 address in brackets) | the public addresses outside the mesh, and nothing of the network a box is on ("The Internet", below) |
| `profile` | none | stated | a profile of the records' envelope the mesh uses ([records.md](records.md), section 2); stated, it makes a box that does not know it incomplete when given one of its records |

**The Internet** (decision 0096). A grant on every resource of the kind `internet` says "the
Internet, not the LAN", so the kind holds public addresses alone: an ask for any other is refused,
whoever asks and whatever was granted, with the condition `address` and the kind of address in the
words. Left out are the special-purpose ranges of RFC 6890 (unspecified, private, shared, loopback,
link-local, multicast, documentation, benchmarking, reserved), for IPv6 all that is outside
`2000::/3` and its special parts, and the networks the machine is on, which the point states (the
fact `Networks`); where it does not, no IPv6 address is let, since a home's own look public. An IPv4
address inside an IPv6 one (mapped, compatible, 6to4 of RFC 3056, NAT64 of RFC 6052) is judged as the
IPv4 address it is. A name is no resource of the kind: whoever connects resolves it, asks about the
address, and connects to that one, each time. Only a node's local grants name the kind so far; a
record that does is refused, since a member of an earlier release could not read it.

The **shared map** is not a resource. Each of its parts is a part of the resource it describes:
a node's owned keys (its facts, network record, endpoints, front claim) are subresources of that
`node`; `apps/<name>` is a `deployment`; the store's index belongs to its `bucket`. What members
write into the map among themselves is not asked (section 9).

An **object** is a subresource of its bucket, and a **place** of a script app (decision 0046) is
an object of the bucket that holds it; the bucket `apps`, in which each app reaches the places
whose keys start with its name, is what the model replaces with buckets of each app's own
(moves.md).

### Kinds of an app's own

An app states kinds of its own within its authority: a note of the noticeboard, a conversation,
a document, an automation rule.

- An app's kind is named by its service and a word: `(service id, "note")`, written
  `noticeboard.note`. No two services' kinds can be the same kind.
- A resource of an app's kind is in the app's scope and is **named** by the app's own id for it,
  so the app states no record for each one.
- The app may name **actions of its own** for its kinds (`noticeboard.note: pin`) beside the
  vocabulary below; an action of its own means nothing on another kind.
- Nothing is implied: whoever applies the app grants its service what it needs on its own kinds
  (usually every action, with `grant`), as a record, and holds that much itself. The owner's tool
  does it at the first apply.

## 5. Actions

The vocabulary, closed for the system's kinds:

| Action | In one line |
|---|---|
| `discover` | know that a resource exists, and its name |
| `connect` | establish a network connection to it (layers 3 and 4; a link of mesh transport) |
| `invoke` | call it, or an operation on it (layer 7; a command) |
| `read` | obtain its content or state |
| `write` | change its content |
| `delete` | remove its content |
| `manage` | configure and operate it: state it, rename it, start and stop it, give it what it runs with |
| `grant` | issue grants of the other actions one holds on it (section 6) |

No action implies another. `write` gives no `read`; `invoke` gives no `connect`; and **`manage`
implies no use, no data and no delegation**: a principal that manages a bucket configures it and
reads none of its objects; one that manages a deployment applies it and invokes nothing of it;
neither can issue a grant.

### Each action on each kind

A cell says what the action means on that kind; "—" means the combination does not exist, and a
grant that names it is refused when it is made.

| Kind | discover | connect | invoke | read | write | delete | manage |
|---|---|---|---|---|---|---|---|
| `mesh` | hear its adverts, know its id | be a member node: hold links, take part in gossip, the map and the store | present an invite (the one thing a non-member does on a link) | its records and members | — | — | its mesh-wide settings |
| `scope` | know it and its name | — | — | list what it holds | — | — | rename it; remove it when empty |
| `user` | know it and its name | — | — | its name and the list of its credentials | — | — | bind and take back its credentials; rename it |
| `group` | know it | — | — | its members | — | — | add and remove members; rename it |
| `service` | find it (service discovery, a DNS or LAN name, the router's view) | open a connection to its endpoints (layers 3 and 4) | a request to it at layer 7 | its endpoints | — | — | state it, rename it, take it back, state its kinds |
| `deployment` | know it | — | — | its desired state and status (`app-status`) | — | — | apply, change and delete it (`app-apply`, `app-delete`) |
| `replica` | know its endpoint | its address, directly | — | its status | — | — | start, stop, make its instance credential |
| `node` | know it | link to it; reach its system address (tunnels between sites) | its commands (`contact`, `id`) | its facts | its own facts (the node itself) | — | its settings and labels |
| `device` | — | reach it on the fabric | — | — | — | — | start, stop, supply its image, give it disks |
| `disk` | — | — | — | its records | write them | remove them | open it for a device |
| `bucket` | know it | — | — | `GET`, `HEAD`, a listing (of a subresource, or under a path) | `PUT` | `DELETE` | state it, its copies and placement, remove it |
| `image` | know it | — | — | its bytes: be supplied it, run it | put it under its hash | remove it from the store | — |
| `secret` | know its name | — | have it put on a request toward a destination, never seeing it | its value, handed into the asker | replace its value | remove it | state it, rename it, name its source |
| `set` | know it | — | — | be handed it at a start (with `read` on each secret in it) | — | — | state it; change what it holds |
| `destination` | — | a connection out (layer 4, or a `CONNECT` tunnel) to its host and port | an HTTP request or WebSocket out (its path a subresource) | — | — | — | — (it is named by its origin) |
| `internet` | — | a connection out (a `CONNECT` tunnel) to that address and port | — | — | — | — | — |
| `profile` | know it | — | — | — | — | — | state it, take it back |

`grant` exists on every kind, and means issuing grants of what one holds there (section 6).

**Using a secret without reading it** is `invoke` on the secret: an operation of the system on
the asker's behalf, which puts the value on a request toward a destination the grant names (the
condition `toward`, section 6) and never hands the value back. `read` on a secret is the other
thing: the value given into the asker (handed over at a start). The model needs no ninth action
for it; question 12 asks whether one is wanted all the same.

## 6. Grants

A **grant** is the one permission record. Allow only: there are no denies, no roles and no policy
language in the core. Anything not let by an effective grant (or root authority) is refused.

```text
Grant
  subject      subject selector
  actions      a set of actions (section 5), "grant" among them or not
  target       target selector
  issuer       the principal that signed it (a service's: through the node that runs it)
  constraints  zero or more, each from the closed list below
```

Roles (viewer, editor, administrator) are bundles of grants a tool makes; the core knows none.

### Subjects

| Selector | Matches |
|---|---|
| a principal | that principal, of this mesh or another (its mesh id kept) |
| a group | every principal the group holds when the ask is evaluated |
| the services of a scope | every service of that scope |
| `members` | every node whose membership grant is effective |
| `authenticated` | any principal of this mesh whose credential the core checked for this ask |
| `anyone` | every ask, with a credential or without |

### Targets

| Selector | Matches |
|---|---|
| a resource | that resource; with a subresource, that subresource exactly, or every subresource under a path that ends in `/` |
| a kind in a scope | every resource of that kind in that scope, present and future |
| a scope | every resource in that scope, of every kind (app kinds among them), present and future |
| a kind in the mesh | every resource of that kind, in every scope |

Only a **plain path** is under another: one with no `%` or `\`, no segment `.` or `..`, and no
empty segment but the last. An ask for a subresource that is not plain is matched only by a
target that names it exactly, or names the resource whole. A destination's subresource is the
request's path without its leading `/` and its query (none for `/`), and is always plain: an ask
toward any other path is refused before any grant is read, since a server outside reads it.

### Constraints

A constraint is a **condition** (the grant counts only while it holds) or a **term** (the point
that carries out the answer does so within it). The list is closed; each reads only what the ask
carries, the core's view and the time the ask gives.

| Constraint | Kind | Reads | Today |
|---|---|---|---|
| `until` | condition | the ask's time | a lease's end; a yes from the owner (C7) |
| `not-before` | condition | the ask's time | |
| `fresh` (a bound) | condition | when the answering box was last in step with another member (section 10) | M3's freshness lease, not built |
| `rate` (n per period) | condition | the answering box's count of yeses under this grant | an out rule's cap (decision 0074) |
| `via` | condition | the network or listener the ask arrived through, as the point knows it | `Reach::Lan`; the out side's second listener (decision 0075) |
| `page` | condition of every grant, stated by none | what the request says of the page that made it, by its browser's word: `Sec-Fetch-Site` with its mode and destination (Fetch Metadata Request Headers), else `Origin` against `Host` (RFC 6454); an ask through the machine's loopback must state it ([enforcement.md](enforcement.md), section 2) | nothing: the layer 7 router let every page in (decision 0092) |
| `opened` (a key) | condition of the local grant to a page of the box's own (section 1), of no record | what the request shows (the fact `shown`): the key, as `Authorization: Bearer` (RFC 6750, section 2.1); or, in its target's query on a `GET`, `ticket=<ms>-<hex>`, the time it was made and HMAC-SHA-256 under the key of `bramble page ticket`, a zero byte and that time in 8 bytes, big-endian: taken once, for ten minutes, and not one from before the core's start; or the cookie `bramble-<8 hex digits>` (RFC 6265), whose value is HMAC-SHA-256 under the key of `bramble page cookie` and a zero byte. Compared in constant time. A yes to a target with a ticket carries the cookie to set and the target without it. The grant says who hands out what the key makes, an app or a command, and the refusal names that one | nothing: whoever reached the port was let in (decision 0127) |
| `address` | condition of the kind `internet`, stated by none | the address asked for, and the networks the machine is on | |
| `methods` | condition | the request's method | an out rule's methods |
| `toward` (a destination selector) | condition | the destination the request goes to | an out rule that names a secret |
| `invite` | condition of issuing | the invite the record carries: of this mesh, by a member (not always the record's issuer, as version 2's adds: decision 0059), its token used for no other node in the record's causal past (decision 0059's rules) | an `Add`'s invite |
| `image` (a set of hashes) | condition | the image a Deployment names | the app grant's image (decision 0077) |
| `replicas` (at most n) | condition | the replicas a Deployment asks | the app grant's replicas |
| `count` (at most n) | condition | how many resources of the target's kind exist in the core's view, the ask's included | the app grant's count |
| `field` | term | | the field a secret fills (an out rule's `header`) |
| `wait` | term | | an out rule's wait (decision 0075) |
| `body` | term (a condition when the ask states the body's length) | the request body's length | an out rule's body bound |

When several grants let an ask, the answer is yes and carries the widest terms among them (any of
them would let it), counted against that one grant's `rate`; between equals, the grant with the
lowest record id. Wider is the larger `body`, then the longer `wait`; a term a grant leaves out is
wider than any it states. When no grant lets an ask, the refusal is the nearest: a grant's first
condition that fails, in the order `via`, `page`, `opened`, `methods`, `toward`, `image`, `replicas`, `body`,
`not-before`, `until`, `fresh`, `count`, `rate` (what the ask is, then its time, then counts);
across grants, the one whose failing condition comes latest, between equals the lowest record id;
`not-granted` when no grant's subject, action and target match. A `count` is as exact as the
answering box's view: across a cut, each side
counts what it sees.

### Who may issue what

- **Issuing needs `grant`.** A principal may issue a grant of action `a` on a target only if it
  holds, by grants effective in the new grant's causal past, `a` together with `grant` on a
  target that covers it, under constraints no wider than the new grant's. A grant whose actions
  include `grant` may be passed on; one without it may not.
- **A grant never exceeds what its issuer could delegate**, checked when it is made: a grant that
  does is not admissible and enters no record set.
- **The chain back to the owner.** Every effective grant has at least one unbroken **chain**: the
  grants by which its issuer held what it gave, and theirs, back to root authority (or to a
  standing grant). A chain is what a line names when it says which record let an ask.
- **A service issues through its node.** A service's instance credential is known to one box
  only, so a record a service issues is signed by the node that runs the instance, naming the
  service as issuer and the node as the one that vouches. It is admissible only if that node held
  `manage` on the service's replicas, and the service held what it gives, in its causal past.
- **Membership.** A **membership grant** is a grant of the model: subject a node (its principal
  stated by the grant, its node key bound as its credential), actions `connect` and `grant`,
  target the mesh; with `write` on its own `node` resource beside. The owner's grant is an owner
  add (decision 0059). A member's is an `Add`: issued under the member's own `grant` on the mesh,
  with the condition `invite`. Removing a node is taking its membership grant back.

### Taking back

A **taking back** is a record that ends records: a grant, a credential binding, a delegation, a
principal (which ends its credentials, and the grants whose subject is it alone), a stated
resource.

- **Who.** A record may be taken back by its issuer, or by any principal on a chain above it
  (the issuer of a grant by which its issuer held what it gave, and so on up to the owner). The
  owner can take back anything but root authority. A node's membership grant made under an
  invite may also be taken back by the invite's issuer, and by any principal on a chain above
  that issuer: the member that invited a box need not be the one that answered its join
  (records.md, section 6, rule 4; the owner's answer of 2026-12-15).
- **Its own key, always.** A principal may end its own key: a taking back signed with a key,
  ending only records that bind that key (a node's membership grant, a credential binding), is
  admissible whoever issued them. It is how a box leaves for good: the node signs the taking back
  of its own membership, the key is ended as by any taking back, and the way back is a new key. It
  is the only taking back a principal may make of what was issued from above it, it ends nothing
  but records that bind the key that signs it, and no one makes it for another: it is signed by
  the key it ends, and nothing else counts. It is not the word of leaving (decision 0063), which
  says a box is gone for now and lets it come back under the same key.
- **It beats what it had not seen.** A taking back ends the records it names. A record that
  relied on what was ended keeps its effect if it is in the taking back's causal past (its taker
  saw it and left it; another taking back can end it), and loses it if it is not: issued
  concurrently, or later by an issuer that had not yet seen the taking back, or backdated. This
  is one rule for membership and for grants, and it is M3's invariant I8: after a heal, nothing a
  removed or taken-back issuer issued unseen by the taking back counts anywhere.
- **A key taken back is ended for good.** Taking back a record that binds a key (a node's
  membership grant, a credential binding, a sealing key), or the principal a credential binding is
  of, ends that key. Nothing binds or admits it again: a record that would, with the taking back in
  its past, is refused; one concurrent with it falls, whoever issued it, the owner included. The
  way back is a new key: for a box a new node, for a person a new credential of the same principal
  (PLAN D5: removal is permanent for a key). A grant, a name or a delegation taken back binds no
  key, and may be made again.
- **Two of one rank.** Two takings back that end each other's ground, neither having seen the
  other: the one nearer the owner applies and the other does not; of one rank, both apply, and
  both takers fall (question 22). Each taker's key is ended; the owner admits the honest one again
  under a new key. A taking back of the owner's before or beside theirs settles it first.
- **Nothing undoes a taking back.** No record ends one, and a key taken back is ended for good. A
  box taken back by mistake comes back as a new node, under a new key, admitted by the owner or by
  a remaining member's invite. So keep the owner key, or one other member: a mesh whose owner key
  is lost and whose members are all taken back cannot admit anyone again.
- **No deny.** A taking back names records, not permissions: a grant made concurrently by another
  issuer, not relying on what was ended, is untouched.
  An ended key is no deny: it is a credential revoked, and what a principal may do is still only
  what its grants give.

### Admissible and effective

As in membership today (`docs/glossary.md`, "admissible", "effective"):

- A record is **admissible** if it is well-formed, its signature holds for a credential bound to
  its issuer, and its issuer had the authority it uses, all judged against its causal past alone.
  Admissibility never changes, so the order records arrive in cannot matter.
- A record is **effective** if, once the whole record set is resolved, it is admissible, not
  ended by a taking back, and every record its chain passes through is effective or was ended by
  a taking back that had it in its causal past (the rule above). Effectiveness can change as the
  set grows; resolution is one pure function of the set.

### One record set

Every statement of the model is a **record**: immutable, signed by its issuer, naming as its
parents the heads its issuer held, identified by its hash. A mesh's records are one **record
set**, closed under parents and resolved by one pure function, which is version 2's grant set
grown (decision 0059; what is left of its bytes is `docs/protocol.md`'s "The old release's
stored blob"). Its kinds:

| Record | States | Today |
|---|---|---|
| seed | the mesh; for a rooted seed, its owner and root credential | the seed, the rooted seed |
| membership grant | a node principal, its node key, its grant on the mesh | owner add, `Add` |
| statement | a user or a service (in its scope), a scope, a group, a stated bucket, secret or set, with its first name | none |
| credential binding | a credential of a principal | none (an app's key and a device's port are instance credentials, never records) |
| name | a name moved to a stated thing | none |
| group member | a principal in a group | none |
| grant | section 6 | none (the app grant and the out rules are start-up arguments of each box) |
| delegation | section 7 | none |
| taking back | the records it ends | `Remove`, refused until rung R7 |
| sealing key | a principal's key for sealed values | none |

So the tree ends with one signed record structure, not two: a membership grant is a grant,
removing a node is a taking back, and the bytes, signing and resolution of all of them are the
access core's. The bytes are [records.md](records.md)'s.

*Taken* ([records.md](records.md)): Kubernetes RBAC's names for a grant's fields, in one record (a
RoleBinding's subjects with a Role's rules inline, and constraints RBAC lacks); SPKI's reduction
(RFC 2693 §6.3) as the law of a chain; COSE_Sign1 over deterministic CBOR as the envelope (question
9). UCAN and Biscuit are read for their rules, not their bytes.

## 7. Context and delegation

Every authenticated operation has a **context**:

```text
Context
  caller        PrincipalRef      who is acting
  instance      optional          which instance of the caller, when it is a service (for lines)
  on_behalf_of  optional UserRef  the user it acts for
  delegation    optional          the delegation that lets it
```

The context is made by the core from what arrived (evidence, the point's facts, a context an
earlier answer handed on), never supplied by application code as an identity of its choosing.

A **delegation** is a record made by a user for one principal, its **audience**: actions on a
target, with `until` always and other constraints as a grant's. It gives its audience nothing of
its own; it lets its audience act for its issuer.

- **The intersection.** An ask whose context names `on_behalf_of` U, caller S and delegation D is
  let only if all three let it: S's own grants, U's own grants, and D (its audience S, its
  actions and target covering the ask, its constraints holding, its end not passed).
- **No falling back.** The core never answers such an ask by S's authority alone. A service may
  act under its own authority (to keep its database), in a context of its own, and the line then
  names it alone; nothing turns one context into the other.
- **Audience-bound, attenuated, expirable, verifiable.** A delegation is for one audience; it may
  be passed on by its audience only if it carries `grant`, narrower and no longer; it always ends;
  it is a signed record checked as every record is.
- **Handed on.** An answer may hand a context to whatever is called next (the layer 7 router to a
  replica, a node to the box that runs the replica): the callee asks with that context, and
  cannot widen it.

A shared app does not need to give every user its storage. The photos app holds its bucket; it
asks the core, through its interface, whether the context's user may see one photo, a resource
of its own kind, and serves or refuses ([enforcement.md](enforcement.md), "An app's own
objects").

*Taken* ([credentials.md](credentials.md)): RFC 8693's names, `act` for who acts and `may_act` for a
delegation's audience (§4.1, §4.4), and its line between delegation and impersonation (§1.1); a
context handed on is a short-lived record a member node signs.

## 8. Visibility: configurations of grants

There is no visibility setting. Each row is grants.

| Visibility | The grants |
|---|---|
| User private | `user:alice` `invoke` `service:alice/notes`; the service `read`, `write`, `delete` on its bucket; nobody else anything |
| Shared | `group:family` `invoke` `service:family/photos` (or the same grant to each of several users) |
| Scope shared | the services of scope `home-automation` `invoke` `service:home-automation/devices` |
| Mesh local | `authenticated` `invoke` the service |
| Cross-mesh | a principal of another mesh (its mesh id kept) `invoke` the service, through a mesh link (section 11) |
| Public | `anyone` `invoke` the service, `via` a listener the owner exposed to the public (a front, a later ingress) |

A service can be in several rows at once: invoked by one user, several local services and a user
of another mesh. Placement and access are independent: a private service can run on every box of
the mesh.

At layers 3 and 4 a connection carries no user: an ordinary connection between services conveys
the calling service and nothing finer. A user's identity reaches a service only through layer 7
(a context handed on) or a connection bound to that user.

## 9. Trusted nodes, and who a private thing is private from

Every enrolled box is trusted. A member box holds the mesh's objects, map and secrets in the clear
and runs whatever it is asked to; it can read anything it holds and ignore any rule. The model
isolates users, services and the LAN from each other; it does not isolate them from a member box,
or from whoever holds one. What signed records still take from a stolen box: it can ignore the
rule, it cannot state one that other boxes accept beyond what its own grants let it issue.

What each actor can do to a user's private things (a service of scope `alice` and its bucket),
before the model and after it:

| Actor | Before (today) | After (this model) |
|---|---|---|
| the owner | everything | everything (root authority) |
| one of the owner's devices | everything: it holds the owner key itself (decision 0064) | what its credential gives: the owner's, until a device holds a credential of its own, taken back alone (rung W5) |
| a user | there are none but the owner | what its grants give: Alice everything she was given in `alice`; another user nothing |
| a service | its own bucket, and the places of every app whose name starts with its own and `-` (decision 0052) | what its grants give: no name reaches another's |
| another service on its box | as any other app: its own key only | nothing of the first's: it cannot present the first's instance credential, which its box made and holds |
| a member box | everything: it holds every object and writes the map | the same (trusted nodes): every object, every secret it can open; it states nothing others take beyond its own grants |
| a stolen box | as a member, for ever: removal is not built | as a member, until its membership grant is taken back; then its links are refused and what it issued unseen counts nowhere; a box cut off keeps trusting it for the length of the cut |
| a device on the LAN | reads every bucket unsigned; reads every request it sees in plain HTTP | what `anyone` `via` the LAN is granted (G5: reads of `default`, taken back per bucket); still sees plain HTTP on the LAN until a front has TLS (rung W9) |
| a capture of a cable between boxes | every byte | every byte, until links are private (rung R5, not this model's) |
| another mesh | nothing, but as a device on the LAN | what grants naming its principals give, through a mesh link |

### What members write among themselves is not asked

Under trusted nodes, members' traffic with each other is not an enforcement point: the shared map
(last writer wins, unsigned), the store's copies, gossip. A member writing desired state into the
map directly is not refused by anything. Desired state is guarded where it enters from outside
(the store interface, the console), as today; whether it becomes signed records is rung W2's
question (question 19).

## 10. Partitions

Immediate revocation everywhere and full use while cut off cannot both hold. The model has two
kinds of grant, and promises each a property, not a protocol (the protocol is the wire documents'
and the simulator's, rungs W2 and M3):

- A **durable grant** (no `fresh`) holds on a box for as long as that box's view holds it. A box
  cut off answers by it alone, and keeps doing so after the grant is taken back elsewhere, until
  the taking back reaches it: the **exposure** is the length of the cut, measured (M3, I9).
- A **fresh grant** (`fresh` d) lets an ask at time t on box B only if B was in step with another
  member at t − d or later: it held all that a member held at a time not before t − d
  ([freshness.md](freshness.md), "In step"). A box cut off for longer than d refuses by it, with
  the words that it could not check, and stays useful for everything durable.

What holds whatever the cut:

1. No box answers yes by a record that has no unbroken chain to the owner key (or a standing
   grant) in its own view.
2. After a heal, no record that relied on what a taking back ended, and that the taking back had
   not seen, counts on any box.
3. Two boxes with the same records, the same time and the same ask give the same answer.
4. A short life alone does not bound revocation: a credential renewed by a box cut off, under a
   grant taken back elsewhere, is renewed under stale records. What must stop when cut off is a
   fresh grant.

## 11. Mesh linking

A mesh is a trust domain; linking two meshes does not merge them.

- A **mesh link** is authenticated connectivity between two meshes and limited trust in the other
  mesh's statements of **its own** principals and their credentials, nothing else. It is stated
  on each side by records of that side.
- A **foreign principal** keeps its mesh id. A grant may name it as its subject; nothing of the
  model lets a foreign principal be a member, hold a grant it was not given, or issue a record
  the other mesh takes for its own resources.
- The **exporting** mesh grants which foreign principals may do what to which of its services;
  the **importing** mesh grants which of its own principals may use the link.
- Nothing is implicit: no membership, no copy of storage, no reach of the network beyond what is
  granted, no further mesh behind the linked one (no transitive federation).
- A service of another mesh appears in discovery as a local one does, with its identity kept.
- Public exposure is another listener, with its grants to `anyone` `via` it.

## 12. Laws of the evaluator

What the access core's tests state (rung W1), as properties over records drawn at random:

1. **No record, no.** With root authority and no other record, every ask but the owner's is
   refused.
2. **Local.** A grant whose subject does not match a principal changes none of that principal's
   answers.
3. **Monotone.** Adding a grant never turns a yes into a no; adding a taking back never turns a
   no into a yes. (`count` and `rate` read the view and the box's count, and are the only
   conditions whose answer can change with records that do not name the ask's principal.) One
   exception, by design: a second secret granted toward one destination makes a request out that
   names neither `ambiguous` ([secrets.md](secrets.md), section 3), so that a grant never picks
   for the caller which value goes out.
4. **No more than its issuer.** No admissible grant gives what its issuer could not delegate.
5. **The intersection.** A delegated ask is let only if the caller, the user and the delegation
   each let it; a no there is never answered again by the caller's own authority.
6. **Deterministic.** Same records, same ask (its time included), same answer, on every box and
   on 32-bit wasm.
7. **Seen stays, unseen falls.** Section 6's rule for taking back.

## Differences from the first design

This model began from a first design, "Bramble: unified identity and access model" (v0.1). Its
words and shapes stand; these are the places this document departs from it, each with its reason.

1. **No `bramble-sdk` crate.** What an app asks is a WIT interface a system component serves, and
   a module of the script runner ([enforcement.md](enforcement.md), "An app's own objects"): an
   app's functions are components, and a crate linked into every app would be a second copy of
   the hook.
2. **No `Endpoint` kind.** A TCP port or an HTTP interface of a service is reached by `connect`
   and `invoke` on the `service`; a separate kind would give one thing two names. `Compute`,
   `Storage` and the rest are not kinds either: they are groupings of the kinds in section 4.
3. **References name the mesh by its id.** `bramble://<mesh>/...` as the first design has it,
   but a mesh has no name of its own: `<mesh>` is its id, or an alias a person keeps on their
   own device.
4. **`device` means a device on a box's fabric.** That is the tree's meaning of the word; a disk
   is a kind of its own, and radios, GPUs and other hardware are kinds a later rung states.

Where the first design is silent, this document adds, each in its section: standing and local
grants (1), instances in the context for lines (7), how ids are derived (2), the rule that names
are never compared and named things may be (3), conditions and terms (6), "seen stays, unseen
falls" as the precise form of "revocation takes precedence" (6), who may take back (6), a
delegation as a record of its own (7), and what members write among themselves not being asked
(9).
