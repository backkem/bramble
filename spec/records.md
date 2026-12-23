# Records

Status: settled, but for what W1 and W2 may still correct: the golden vectors' bytes (section 9)
and the bounds (sections 1 and 5). The bytes of every statement of the model
([model.md](model.md)), how a record's id is made, how a mesh's records are kept, spread and
resolved. Rung W1 builds the access core from this document; its golden vectors are W1's to make
(section 9), and this document gains their bytes when W1 lands.

The questions of `README.md` this document rests on (all answered on 2026-12-14), and the
sections each touches:

| Question | Sections it touches |
|---|---|
| 7, a membership grant is a grant | 4 (kind 2), 6 (rule 4), 7 |
| 9, the envelope | 2 only; 10 says what B and C would be |
| 11, claimed meshes | 4 (the seed) |
| 13 and 22, taking back | 7 |
| 14, who takes back | 6 (rule 4, *taking back*) |
| 15, members admit by invite | 4 (kind 2, kind 13), 6 (rule 4) |
| 21, local grants | 4 ("Ids the core derives") |
| 24, today's bytes | 10 |
| 25, what a joining box is given | 5 |

What is taken from standards, and what is ours:

| Taken | From | What exactly |
|---|---|---|
| the envelope | COSE_Sign1, RFC 9052 §4.2; its signing, §4.4; external data, §4.3 | bytes and the signing structure, as written (section 2) |
| the encoding | deterministically encoded CBOR, RFC 8949 §4.2.1, narrowed (section 1) | bytes |
| the algorithm | Ed25519, COSE algorithm value −19, RFC 9864 §2.2 and §4.2.1 | the value |
| a key in a record | COSE_Key of key type OKP, RFC 9053 §7.2 (`kty` 1, `crv` −1, `x` −2; Ed25519 curve 6, X25519 curve 4); the confirmation claim `cnf`, RFC 8747 §3.1 (CWT claim key 8, its `COSE_Key` member 1) | bytes |
| the claims | the CWT claim keys of RFC 8392 §3.1 and §4 (`iss` 1, `sub` 2, `aud` 3, `exp` 4, `nbf` 5, `iat` 6, `cti` 7) | keys and meanings; the private claims use the private range of §9.1.1 |
| the names of acting for another | `act` and `may_act`, RFC 8693 §4.1 and §4.4 | names only (section 4) |
| the chain's law | SPKI's 5-tuple reduction, RFC 2693 §6.3 | the rule, no bytes (section 6) |
| a grant's shape | Kubernetes RBAC's subjects, verbs, resources and resource names | names and the additive rule only (section 4, "Grant") |
| taking back | none fits; the rule is the model's, compared in section 7 with Matrix's state resolution and p2panda's "strong removal" | words |

Every section number above was read in the RFC's own text.

## 1. The encoding

A record is CBOR (RFC 8949) in the **profile** below: RFC 8949 §4.2.1's core deterministic
encoding, narrowed further. An encoder writes only this; a decoder refuses everything else.

- **Major types.** 0 (unsigned integer), 1 (negative integer), 2 (byte string), 3 (text string),
  4 (array) and 5 (map); of major type 7, only `false` (`f4`) and `true` (`f5`). No floating
  point, no `null`, no `undefined`, no other simple value, and **no tag** (major type 6): neither
  COSE's tag 18 nor CWT's tag 61 is written; what a record is, is known from where it is
  (RFC 9052 §2, the first method; RFC 8949 §4.2.2: a tag is either required or absent).
- **Lengths and integers** as §4.2.1 says: definite lengths only, and every argument in its
  shortest form (`01`, never `18 01`).
- **Maps** have their keys in the bytewise order of their encodings (§4.2.1), each key once
  (RFC 9052 §9 forbids duplicates; the order forbids them as well). Every map of this document is
  **closed**: a key it does not list is refused, so an unknown claim is never ignored.
- **Arrays** that this document calls *ascending* hold their elements in the bytewise order of
  their encodings, each once.
- **Text** is UTF-8; where this document gives a text's characters, only those.
- **Times** are whole seconds since 1970-01-01T00:00:00Z as unsigned integers (CWT's NumericDate
  without its floating point), at most 2^40, so that adding a duration in milliseconds never
  overflows a `u64`.
- **Depth** at most 8 nested arrays and maps, so that a decoder's recursion is bounded; no
  trailing bytes after the item.
- **Bounds**, which a decoder needs to be safe on bytes from outside, and only those:
  - a **record** at most 16,384 bytes: a decoder holds one whole record, gossip carries each
    record behind a `u16` length in a message of its own bound (section 5), and the largest
    record a household makes (a grant naming many images, a record naming a few hundred
    parents) is far below it;
  - a **length** (of a byte string, a text, an array or a map) never more than the bytes left in
    the record, checked before anything is allocated: a length claims nothing the record does
    not hold, so no count needs a number of its own;
  - a **text** at most 1,024 bytes, S3's own bound on an object key, so that a subresource can
    name any key a store may hold.

  These bound one record. Nothing in this document bounds how many records, principals, grants,
  scopes or names a mesh holds: section 5 says what a box does when its memory or disk cannot
  hold more.

Hashes are SHA-256. Signatures are Ed25519 (RFC 8032, pure, no context) verified strictly as
`docs/protocol.md`, "Signature verification", says, and a key is valid only under
`docs/protocol.md`, "Keys".

## 2. The envelope

Every record is a COSE_Sign1 (RFC 9052 §4.2), untagged:

```text
record      = [ protected: bstr, unprotected: {}, payload: bstr, signature: bstr .size 64 ]
protected   = bstr wrapping { 1: -19, 4: kid }          alg Ed25519 (RFC 9864), kid (below)
payload     = bstr wrapping the claims (section 3)
```

- **The protected header** is exactly the map `{1: -19, 4: h'<32 bytes>'}`, in bytes
  `a2 01 32 04 58 20 <32>`; wrapped, `58 25 a2 01 32 04 58 20 <32>`. Any other header (another
  algorithm, `crit`, `typ`, a content type, another order) is refused.
- **`kid`** is the 32 bytes of the Ed25519 public key that signed: the issuer's credential. RFC
  9052 §3.1 calls `kid` a hint; here it is in the protected bucket, so it is signed, and the core
  verifies under that key only and then checks the key is the issuer's (section 6, rule 3).
- **The unprotected header** is the empty map, `a0`; anything else is refused (RFC 9052 §3 leaves
  it unsigned, so the profile leaves it empty).
- **External data** (RFC 9052 §4.3) is not carried. It is
  `"bramble-access record v1" 00 ‖ mesh id`, the mesh id being 32 bytes, absent for a seed (which
  has none yet). So a record signed for one mesh is no record of another, without the mesh id in
  its bytes.
- **The signature** is Ed25519 over `ToBeSigned`, the encoding of
  `Sig_structure = ["Signature1", protected, external_aad, payload]` (RFC 9052 §4.4), which this
  profile's encoder writes as `84 6a "Signature1" <protected> <external_aad as bstr> <payload>`.
- **The record id** is `SHA-256(ToBeSigned)`. It covers the protected header (so the key), the
  mesh and the claims, and not the signature, as a grant id does today. Two records with one id
  and two signatures are the same statement; a box that holds one and receives the other keeps
  the one whose complete bytes are lower bytewise, so that a merge is an exact set union.
- **Stored and forwarded as received.** A record is kept, sent and handed on as the bytes it
  arrived as. Nothing re-encodes it: the decoder is strict, so the bytes it accepts are the only
  bytes of that record, and the signature covers them as carried (RFC 9052 §4.4 rebuilds
  `Sig_structure` from the byte strings as carried).

This section is the whole of the envelope. Under question 9's other answers it alone is replaced
(section 10).

**One profile, numbered.** This is profile 1: one algorithm, one protected header, one form of
key. A second algorithm or key type is a profile 2, which lists its own exact protected headers
and keys beside profile 1's and changes the external data's text to `"bramble-access record v2"`;
nothing in a record negotiates. A box refuses a record of a profile it does not know. It is
incomplete for it (section 5) only once it holds a statement of that profile (kind `profile`, its
name `v2`; section 4), and until it knows it ([later.md](later.md), section 2); before the
statement, such a record is refused and not kept, as bytes of no profile are.

## 3. The claims

The payload is a map of claims: CWT's where one exists (RFC 8392 §3.1), and private ones in the
range RFC 8392 §9.1.1 marks for private use (integer keys below −65536), which no registration
can take.

| Key | Name | Value | Meaning |
|---|---|---|---|
| 1 | `iss` | principal text | the issuer (absent only in a seed) |
| 2 | `sub` | subject text | who the record is about or to |
| 3 | `aud` | principal text | the box a context is for (contexts only) |
| 4 | `exp` | time | until: the record counts before this second only |
| 5 | `nbf` | time | not before |
| 6 | `iat` | time | when the issuer says it signed; informational, never used to order or to decide |
| 7 | `cti` | bytes, 16 or 32 | a nonce: the seed's; an invite's token; any record's, to make it distinct |
| 8 | `cnf` | `{1: COSE_Key}` | the key a record binds (RFC 8747 §3.1) |
| −65537 | `kind` | unsigned | the record's kind (section 4) |
| −65538 | `parents` | ascending array of record ids, at least 1 | the heads its issuer held (section 5) |
| −65539 | `actions` | ascending array of action words | what a grant or delegation lets |
| −65540 | `target` | target map | on what |
| −65541 | `conditions` | conditions map | section 4, "Grant" |
| −65542 | `terms` | terms map | section 4, "Grant" |
| −65543 | `ends` | ascending array of record ids | what a taking back ends |
| −65544 | `stated` | statement map | what a statement states |
| −65545 | `invite` | bytes | an invite, itself a record of kind 13, as its bytes |
| −65546 | `act` | `{2: principal text, ? 1: instance text}` | the caller a context names (RFC 8693 §4.1's name) |
| −65547 | `may_act` | principal text | a delegation's audience (RFC 8693 §4.4's name) |
| −65548 | `under` | record id | the delegation a context or a passed-on delegation is under |
| −65549 | `seal` | array | a sealed value's recipients and ciphertext ([delivery.md](delivery.md), section 4) |
| −65551 | `version` | `[number: uint, value: bstr .size 32]` | a secret version's number (from 1) and the record id of the sealed value it names |

A key in negative major type is encoded `3a 00 01 00 00` (−65537) to `3a 00 01 00 0e` (−65551), so
the private claims sort after the CWT claims and in the order of this table (−65550 is reserved:
"Reserved, not built", below).

### Texts

```text
hex        = 64 of [0-9a-f]                       a 32-byte id, lower case: one spelling
principal  = hex                                  a principal of this mesh
           / hex "/" hex                          another mesh's principal: its mesh id, its id
subject    = principal
           / "group/" hex                         every principal a group holds
           / "scope/" hex "/services"             every service of a scope
           / "members" / "authenticated" / "anyone"
word       = 1 to 32 of [a-z0-9-], a letter first
instance   = 1 to 64 of [a-z0-9.-]
```

A principal text holds no `:`, so it is a valid StringOrURI (RFC 7519 §2), which RFC 8392's `iss`
and `sub` are. A mesh id or principal id is never written in upper case.

### A key

```text
COSE_Key (Ed25519)  = {1: 1, -1: 6, -2: bstr .size 32}     a3 01 01 20 06 21 58 20 <32>
COSE_Key (X25519)   = {1: 1, -1: 4, -2: bstr .size 32}     a3 01 01 20 04 21 58 20 <32>
```

### A target

```text
target = { ? 1: scope id (bstr .size 32),
           ? 2: kind,                     a system kind's word, or [service id, word]
           ? 3: id,                       bstr .size 32 (stated, or named by a hash or key)
                                          / text (named: a bucket, a destination's origin, …)
           ? 4: text }                    a subresource: exactly it, or every one under it when
                                          it ends in "/"
```

| Present | Matches (model.md, section 6, "Targets") |
|---|---|
| 2 | every resource of that kind, in every scope (for `mesh`: the mesh) |
| 1, 2 | every resource of that kind in that scope |
| 1 | every resource in that scope |
| 2, 3; or 1, 2, 3 | that resource (a kind that is in no scope has no 1) |
| as above, and 4 | that subresource, or under it |

Other combinations are refused. Ids compare by equality and subresources by equality or as a path
under one that ends in `/`; nothing compares a prefix of a name (model.md, section 3).

A named resource's text id: a bucket, its name as `docs/protocol.md` allows one; a destination,
`<scheme>:<host>:<port>` in lower case with the port always written; a replica, a device and a
disk, `<node principal hex>/<name>`. An image's id is its 32-byte hash; a node's, its principal id;
a deployment's, its service's id (its service's name until rung W4 states services).

## 4. The kinds

| Kind | Name | In the record set | Signed by |
|---|---|---|---|
| 1 | seed | yes | the owner key |
| 2 | membership grant | yes | the owner (a credential of the owner), or a member node |
| 3 | statement | yes | a principal that holds `manage` on the kind stated |
| 4 | credential binding | yes | a principal that holds `manage` on the principal |
| 5 | name | yes | a principal that holds `manage` on the thing named |
| 6 | group member | yes | a principal that holds `manage` on the group |
| 7 | grant | yes | a principal that holds what it gives, with `grant` |
| 8 | delegation | yes | a user |
| 9 | taking back | yes | the issuer of what it ends, or a principal above it |
| 10 | sealing key | yes | the principal whose key it is |
| 11 | secret version | yes | a principal that holds `write` on the secret |
| 13 | invite | no: carried inside a membership grant | a member node |
| 14 | context | no: handed on with a request ([credentials.md](credentials.md)) | a member node |
| 15 | instance statement | no: handed on with an instance's request | a member node |
| 16 | sealed value | no: an object of the store ([delivery.md](delivery.md)) | a principal that holds `write` on the secret |

Kinds 0, 12 and 17 to 255 are refused. Every kind but the seed has `iss` and `parents`, and
its `kid` must be a credential of `iss` (section 6, rule 3). Beyond what its paragraph below
names, a record may carry `iat`, and `cti` to make it distinct; the seed and the taking back carry
nothing else, and a claim neither named nor allowed so is refused.

**Seed (1).** `cnf` the owner key; `cti` the mesh nonce (32 bytes, `bramble-owner`'s derivation:
`docs/protocol.md`, "Owner secret text"); nothing else. `kid` is the owner key. Its id is the
**mesh id**. It states the mesh, the owner (principal id below) and the owner key as the owner's
root credential. A claimed mesh has no seed in these bytes: it is retired with the move
(question 11; decision 0081, section 5).

**Membership grant (2).** `sub` the new node's principal id; `cnf` its node key; `invite` when its
issuer is a node, absent when its issuer is the owner. The kind fixes what it grants (model.md,
section 6, "Membership"): `connect` and `grant` on the mesh, with the condition that what the node
issues on the mesh carries an invite; `write` on its own `node` resource. So a membership grant
has no `actions` or `target`.

**Statement (3).** `stated = {1: kind word, ? 2: scope id, 3: first name (word), ? 5: true}`, the
kind one of `user`, `service`, `scope`, `group`, `bucket`, `secret`, `set`, `profile`; a scope id for the kinds
in a scope, and for no other. Key 5, written only as `true` and only for a `secret`, states a
**lease** ([secrets.md](secrets.md), section 2): a secret whose value is made for the occasion; a
secret without it is kept. A destination is named by its origin and never stated. The id of what a
statement states is the statement's record id. A statement of a `profile` names a profile of
section 2 by its first name, `v` and its number (`v2`), and says the mesh uses it.

**Credential binding (4).** `sub` the principal; `cnf` the key; `exp` when it is to stop. From
that second on, by the ask's clock, the key is no credential: what it signs to say who asks is
refused `bad-credential` (clock), and a sealing key it stated is not in use. The records it signed
stand, whenever it signed them, since admissibility reads no time (section 6): an `exp` stops a key
asking, and only a taking back stops it stating. A key is not bound again to go on (section 6,
rule 6: its binding is effective still); the principal is given another key. Of two bindings of
one key to one principal that did not see each other, the later end counts.

**Name (5).** `stated = {1: kind word, ? 2: scope id, 3: name (word), 4: the thing's id}`. It
moves the name, within its kind and scope, to the thing.

**Group member (6).** `sub` the principal; `target` the group (`{2: "group", 3: id}`).

**Grant (7).** `sub` the subject; `actions`; `target`; optionally `conditions`, `terms`, `exp`
(the model's `until`) and `nbf` (`not-before`). Kubernetes RBAC's names fit it this way:

| RBAC | Here | Where they differ |
|---|---|---|
| a RoleBinding's `subjects` | `sub`, one subject | one subject a record; several are several records, each taken back alone |
| a Role's `verbs` | `actions` | the model's eight words and an app's own, with `grant` in place of RBAC's `bind` and `escalate` |
| `resources`, `resourceNames`, a subresource | `target`'s 2, 3 and 4 | an id, never a name |
| `metadata.namespace` | `target`'s 1 | one target a record |
| none | `conditions`, `terms`, `exp`, `nbf` | RBAC has no constraint |
| the Role and the RoleBinding, two objects held by a server | one signed record | there is nothing to hold them: a grant must be one statement, signed, with its issuer, so that a box checks it alone; and a grant whose rules lived in another record could change under its holder |

Its conditions and terms, each key once, closed:

```text
conditions = { ? 1: fresh,      unsigned: milliseconds
               ? 2: rate,       [n, period seconds], both at least 1
               ? 3: via,        ascending array of words: "lan", "front", "system", "apps", "link", "console"
                                (not "loopback", which is a fact only)
               ? 4: methods,    ascending array of upper-case HTTP methods
               ? 5: toward,     a target (a destination, or a path under one)
               ? 7: image,      ascending array of 32-byte image hashes
               ? 8: replicas,   unsigned
               ? 9: count }     unsigned
terms      = { ? 1: field,      a lower-case HTTP field name
               ? 2: wait,       unsigned: milliseconds
               ? 3: body }      unsigned: bytes
```

(Key 6 of the conditions is the membership grant's `invite`, which the kind implies and no grant
writes.)

**Delegation (8).** `iss` a user; `may_act` the audience; `actions`; `target`; `exp`, required;
optionally `conditions`, `terms`, `nbf`. A delegation passed on by its audience (allowed only when
its actions hold `grant`) names the one it narrows in `under`, and is no wider and no longer.

**Taking back (9).** `ends`. Nothing else.

**Sealing key (10).** `cnf` an X25519 key, the principal's key for sealed values
([delivery.md](delivery.md)). `iss` is the principal itself; at most one is effective per
credential that signed one (its `kid`): a later one with the same `kid` (one that has the earlier
in its causal past) replaces it. A principal with several credentials (the owner's devices) has
one sealing key per device, and a value sealed to the principal is sealed to each.

**Secret version (11).** `target` the secret (`{1: scope, 2: "secret", 3: secret id}`, a secret a
statement states); `version` its number and the record id of the sealed value (kind 16) it names;
`iss` the writer, who signs the sealed value too. One for each value written: it is what names a
sealed value in the set, so that whether a value opens is the record set's to say
([delivery.md](delivery.md), section 4). Its number is one more than the highest of the secret's
versions in its past (section 6, rule 4); which version is current is section 7's.

**Invite (13).** `iss` a member node; `cti` its token, 16 bytes; `parents` its issuer's heads. An
invite's token is `(iss, cti)`. Never inserted into the record set: it is carried as bytes inside
the membership grant that uses it, and judged with it.

**Context (14)** and **instance statement (15)**: [credentials.md](credentials.md).

### Reserved, not built

Kept free for what [later.md](later.md) foresees, so that it adds records and changes none
already written. Until the rung that builds each, a decoder refuses it as it refuses anything
unlisted; it is never given another meaning.

| What | Where | For |
|---|---|---|
| claim −65550, `verifier`: `[type word, secret id]` in a credential binding, in place of `cnf` | section 3's table | a credential that is no key: a value a protocol verifies by, kept as a secret (later.md, section 6) |
| key 4 of a grant's terms, `seal`: a secret id | section 4, "Grant" | what is written under the grant is sealed under that secret (later.md, section 3) |
| key 10 of a membership grant's conditions | section 4, "Grant" | a member that is not trusted (later.md, section 4) |
| the `may_act` text `holder` | section 4, "Delegation" | a delegation whoever holds its bytes may use: a link (later.md, section 6) |
| the system kind word `share` | section 3, "A target" | a part of a bucket published under a name for a protocol (later.md, section 6) |
| kind 16's value larger than a record | [delivery.md](delivery.md), section 4 | a sealed value is not held to section 1's record bound |

### Ids the core derives

| What | Id |
|---|---|
| the owner | `SHA-256("bramble-access owner" 00 ‖ mesh id)` |
| a node | `SHA-256("bramble-access node" 00 ‖ mesh id ‖ node key)`: two admissions of one key are one principal |
| `system`, `default` | `SHA-256("bramble-access scope" 00 ‖ mesh id ‖ "system")`, and `"default"` |
| standing grant G*n* | `SHA-256("bramble-access standing grant" 00 ‖ mesh id ‖ n)`, `n` one byte, 1 to 7 |
| an app's service, until rung W4 states services; a box's own device's service in `system` | `SHA-256("bramble-access named service" 00 ‖ mesh id ‖ scope id ‖ name)`: the service a Deployment of that name in that scope runs as, or a device the node starts under that name (`meeting`, `edge`, `sign-in`); once W4 states it, its id is its statement's and this one names nothing |
| anything a statement states | the statement's record id |

Standing grants (model.md, section 1) have no bytes: the core holds them for every rooted mesh,
under these ids, so that a taking back can name one. Local grants and instance credentials have
no bytes either: the node gives them to its core as values (hook.md).

## 5. The record set, and how records spread

**The record set** of a mesh is a set of records closed under parents: the seed and every record
each record names as a parent. Merging two is a set union. It is gossip version 2's grant set
grown (`docs/protocol.md`, "The old release's stored blob"), and its rules of order and depth are
the same:

- **Depth.** The seed has depth 0; any other record, one more than its deepest parent.
- **Canonical order**: by depth, then by record id ascending. Parents come first.
- **Encoding** (a box's file): `[1, [+ record as bytes]]`, the records as byte strings in
  canonical order, each once. Decoding inserts each in order under section 6; a record out of
  order or twice refuses the whole.
- **Digest**: `SHA-256("bramble-access record set digest" 00 ‖ id₁ ‖ id₂ ‖ …)` over the ids in
  ascending order.
- **Parents** are the heads of the issuer's set when it signs (the records no other record there
  names as a parent), ascending, at least one, and none an ancestor of another.

**The membership closure** (question 25). The seed, the membership grants, the credential bindings whose `sub`
is the owner, and the takings back that end only records of these: their parents are records of
the closure only. Every other record may name any record as a parent. So the closure is a record
set of its own, enough to judge every membership grant.

**Spreading** is gossip's version 3 (`docs/protocol.md`, "Gossip"): version 2's grant sync with
records in place of grants and the record set's digest in place of the grant set's, and these
changes:

- To a peer that is **a member** (as the record set resolves), a node gives every record.
- To a peer that is **not a member** but says hello with this mesh (it is joining), it gives the
  membership closure only. A device that has heard a mesh's id learns its members, as today, and
  nothing of its users, scopes, names or grants.
- Records travel in gossip's `records` message, each as `u16` length and its bytes; the
  reconciliation below (`ranges`) takes the place of version 2's `ids`, and `want` asks for the
  records of ids a peer listed.
- Invites, contexts and instance statements never travel by gossip; local grants travel nowhere.

**Reconciling** is what gossip's version 3 carries in place of version 2's `ids` once two digests
differ: that answer named every id the box held, 32 bytes each (320 KB at 10,000 records, for one
change). It is range-based set reconciliation, as Meyer gives it ("Range-Based Set
Reconciliation", arXiv:2212.13567, section 3.1), over the record ids each side may give the
other: every id to a member, the membership closure's to a peer that is not one, as above.

- **Ranges.** The ids are 32 bytes, ordered as bytes. A message covers all of them in ranges that
  follow each other, each from the last one's bound (the first from nothing) to its own bound,
  exclusive, the last to the end. Each range says one of three things: nothing more is needed
  there (*skip*); the *fingerprint* of its sender's ids in it; or its sender's ids in it, the
  *list*.
- **The fingerprint** of a range is the first 16 bytes of `SHA-256("bramble-access record range"
  00 ‖ id₁ ‖ id₂ ‖ …)` over the ids in it, ascending: a hash of the concatenation, which an
  adversary that chooses ids cannot make collide (section 5.2 of the paper; its XOR and sums are
  weaker, and a box does not need the incremental form section 4.2 builds, since it computes a
  range's fingerprint in one pass over ids it holds sorted).
- **Its start.** Of two boxes whose digests differ, the one whose node key is lower, as bytes,
  starts; the other answers an unequal digest with its own, which makes the first start at once.
  The digest already said that the whole sets differ, so the first message is the starter's ids
  split as an answer splits them (below), not one fingerprint of the whole. One exchange is open
  between two boxes at a time; it ends at an answer that skips everything, which the side that would
  answer so sends, or once it has stopped moving for a while, which every box keeps, whether or not
  the peer is a member and whether or not the box itself is one yet. A box starts once for one pair
  of digests until its next offer to that peer, which starts again an exchange a cut link lost: a
  digest is offered on every change and every link that comes up, and each start that overlaps
  another gives the same records again (the simulator measured a new box given what it lacked five
  times over before this rule). The pair is the one the exchange compared: the box's own digest when
  it last sent the exchange a message, so a record it took from another peer while the exchange was
  open is not covered by its end, and the next exchange starts at once (decision 0081, slice 4g).
  That is all a box keeps per peer: the open exchange, when it last fed the box, its own digest when
  it last sent it, the two digests and when.
- **One feed at a time.** An exchange that has given a box records new to it *feeds* it (records
  it holds already, and records not admissible, are no feed). While one does, the box starts no
  other, answers another's start once it ends, and ends another that gives it records too. A box
  that lacks much is so given it by one peer, not by each of its peers at once. A feed whose
  records the box has taken none of for a while is ended, however it moves; and a feed from a peer
  the box does not count a member ends as soon as a peer it counts one would exchange with it, so
  that one who is not a member, which anyone who reaches the box and names its mesh can be, never
  holds back what a member gives, a taking back among it (decision 0081, slice 4h). A box not yet
  a member counts none of its peers one until what it is given names them; until then a peer that
  is silent feeds it for a while at most, and one that keeps giving only while it has records of
  the closure the box lacks.
- **An answer**, range by range. A skip is skipped. A fingerprint equal to the answerer's own for
  that range is skipped. One that differs is answered with the answerer's list if it holds at
  most 16 ids there (the paper's threshold *t*), and otherwise split into 16 ranges (its *b*) of
  as equal counts of the answerer's ids as can be, each with its fingerprint. A list ends its
  range: the answerer gives the records it may give that the list lacks, and asks for the ids of
  the list it does not hold (*want*, answered with those records, as `records` carries them). Each
  bound an answer makes is the shortest prefix of the id above it that is still above the id
  below it.
- **The end.** A side whose answer would skip everything sends none. Section 3.2.2 of the paper
  bounds it: at most `2 + 2⌈log_b n⌉ − ⌊log_b t⌋` messages for `n` ids on the smaller side, here
  `1 + 2⌈log₁₆ n⌉` (5 at 100 records, 9 at 10,000), and bytes in proportion to the ids that differ
  times their depth in the ranges, never much more than a list of all of them, and one more
  message each way for each paced answer (below). A new box with nothing lists nothing and is
  given everything, a paced answer at a time. Measured in the simulator (`records_reconciled`), a
  change of two records costs each box 2.2 KB on a mesh of 3 holding 1,000 records, 5.5 KB on 10,
  7.8 KB on 15, and 2.7 KB on 3 holding 10,000, where answering with every id cost 77 KB, 172 KB,
  214 KB and 749 KB; a third box brought in step with 1,000 and 10,000 records costs 369 KB and
  3.08 MB, the records given about once (614 KB and 6.07 MB before the pace and one feed at a
  time, given once by each of its two peers).
- **Its pace.** An answer gives at most 65,532 bytes of records, each counted with its two bytes
  of length (one gossip `records` message), and at least one record; and it asks for at most 64
  ids. Where a list's range holds more than that, the answer says the range up to the first id it
  did not take (the shortest bound above the last it took) as a skip, and the rest, from there, as
  one fingerprint, which the next answer takes up, as with the message bound below. A want is
  answered with at most as many bytes, of the first 64 ids it names; the asker's next exchange
  finds the rest. So an exchange moves at most one records message a round trip on a link, and
  anything sent behind it (a heartbeat, a record pushed) waits behind no more. It is a pace, not a
  rate, after the shared map's precedent (its sessions answer up to 64 KiB, one ask open) and the
  store's (two fetches open a link). A taking back
  does not wait behind it: the box where it is made pushes it to every linked peer at once
  (decision 0081, section 2, "Pushed").
- **The bytes**, of one message: `01` (the version), then each range as its bound and what it
  says. A bound is `00` for the end, or its length (1 to 32) and its bytes to the last that is not
  zero (the rest are zeros); a skip is `00`; a fingerprint `01` and its 16 bytes; a list `02`, the
  count as `u16`, big-endian, and the ids, ascending. Bounds ascend, the last is the end and only
  it, two skips never follow each other, every id of a list is in its range; anything else is
  refused (the core's `Malformed`), as is a byte after the end. An answer is at most 65,534 bytes,
  a gossip message's bound (65,536) less its version and kind, so that it travels as one `ranges`
  message (decision 0081): a range whose answer would pass that, with room left for the end, is
  not answered, and the answer ends in one fingerprint of the rest, which the next answer takes
  up. A list's records are given and its ids asked for only when its range is answered. A
  message of the bound whose every range is a fingerprint that differs is answered in at most the
  bound, and two sides of 100,000 ids, each lacking 2,000 of the other's, end in the union with
  every message within it (`reconcile.rs`'s tests).
- **What it gives** in one answer comes parents first, in canonical order; across paced answers it
  comes in the order of the ids, so a record may come before a parent. The box holds what came
  before its parents until they come (a bound of its own, decision 0081), and inserts it then; what
  it drops, or still holds when no exchange is open, the next reconciliation gives again, since
  what it gives is a difference of sets.
- **It decides nothing.** Which ids a peer may be given is the membership as the set resolves; a
  record given is admitted under section 6 as any other. A box that lists ids it does not hold
  only makes its peer ask; one that never ends is bounded by the link, as gossip is.

Not chosen, the heads and a walk back from them (Kleppmann and Howard, "Byzantine Eventual
Consistency and the Fundamental Limits of Peer-to-Peer Databases", arXiv:2012.00472, section 5):
its first algorithm (5.2) is exact but takes as many round trips as the longest chain of records
one side lacks; its second (5.3) sends a Bloom filter of what is new since the peers' last
reconciliation, which needs state kept per peer, is probabilistic and falls back to the first on
a false positive or (5.4) when the two histories have diverged, which is how a cut heals. Ranges
need no state per peer but the last start's two digests, and no structure of the records, and
the digest stays what a heartbeat carries at rest (decision 0081).

**How many.** A box holds every record of its mesh, as many as its memory and disk hold; this
document sets no number (version 2's grant set held at most 1,024 grants, a bound that went with
it). W2's simulator measures what resolution and gossip cost at ten thousand and at a million
records, so that a number no household meets can be set where a cost forces one.

**A box that cannot hold a record** it was given (its memory or its disk is full, or the record is
of a profile it does not know, section 2) never drops it silently and never answers as if it held
it, since the record it lacks may be a taking back:

- it keeps the records it holds and does not insert the one it cannot;
- it is **incomplete** until it holds every record it was given: it answers every ask with no,
  code `incomplete`, but the owner's and its own local grants' (hook.md, section 4), and says why
  in a line at once and at each start;
- its digest stays unequal to its peers', so it is never in step (freshness.md), and gossip keeps
  offering what it lacks.

Room made (a disk freed, a box upgraded) ends it at the next exchange.

**A record a box kept and cannot read back** at its start is the same case (decision 0081,
section 3: each record kept under its id, read back by `Core::restore`): a value that is no record,
one under a key that is not its id, or one whose parents were not read back makes the box
incomplete, and it says which key in a line at once and at each start
(`access restore no key=<16> reason=<word> incomplete=yes`). The record whose id that key is
ends it when it enters, as gossip gives it again; a key that is no id at all ends with the next
start that does not read it. A record read back that is not admissible is refused, as any other
is.

Its `retry-after` (hook.md, section 4) is 30 seconds, a few of gossip's exchanges. Only a record
the box cannot hold makes it incomplete: bytes that are no record (they do not decode, their
header is of no profile, their signature does not hold) and records that are not admissible are
refused and change nothing else, or anyone who reaches a box could stop it. A record of a profile
the box does not know cannot be checked, so once the mesh states the profile (section 2) a member
that sends one makes its peers incomplete until they know it, and before, it is refused as bytes
of no profile are. What a box lacks is held in memory: a restart with a core that knows the
profile ends it, and so does the statement taken back; only a member's link carries records (a box that is not a member
presents an invite and nothing else), and W2 says whether that needs more.

**Parents that do not fit.** An issuer names its heads as parents. If they do not fit in one
record, it names the records its authority rests on and then as many other heads as fit, lowest
ids first; what it leaves out is outside the record's past, which only narrows what the record
can do (a taking back that has not seen a record does not keep it, section 7). No household makes
that many concurrent records; W2 counts heads in its runs.

## 6. Admissible

A record is **admissible** if all of these hold, judged against its causal past `past(r)` (its
ancestors) and `resolve(past(r))` (section 7) alone. Since a record's past never changes, nor does
whether it is admissible, and the order records arrive in cannot matter. An inadmissible record
never enters the set.

1. **It decodes** under sections 1 to 4, and its signature verifies under `kid`.
2. **Its parents** are all in the set; none is an ancestor of another; a seed has none.
3. **Its key is its issuer's.** `kid` is a credential of `iss` effective in `resolve(past(r))`: the
   owner key for the owner; an owner's credential bound by an effective credential binding; for a
   node, the key of its effective membership grant. A key bound to two principals is no one's
   (rule 7).
4. **Its issuer had the authority**, in `resolve(past(r))`, by kind:
   - *membership grant*, by the owner: nothing more. By a node: the node is a member; `invite` is
     an invite of this mesh by a member, its token admitted no other node in `past(r)` (refused
     `spent-token` if it did, any other failure of this rule `authority`); `sub` is the id the
     core derives from `cnf`'s key; the key is valid, not the owner key, and bound to no principal.
     A node already a member is not admitted again.
   - *statement*, *name*, *group member*, *credential binding*: the issuer holds `manage` on what
     it states, names, fills or binds, by an effective grant or root authority (model.md,
     section 6, "Who may issue what"). A credential binding's key is bound to no principal in
     `past(r)` and is no node's key.
   - *grant*: the issuer holds root authority, or there is **one** effective grant (or standing
     grant) to the issuer whose actions hold every action of the new grant and `grant`, whose
     target covers the new target, and whose constraints are no wider than the new grant's: its
     `exp` no later (and present if its is), its `nbf` no earlier, `fresh` no longer, `rate` no
     more often (`n/period` no greater, the period no shorter), `via`, `methods` and `image` a
     subset, `toward` covered, `replicas` and `count` no greater, `field` the same, `wait` and
     `body` no greater. This is SPKI's reduction (RFC 2693 §6.3: the authorisation is the
     intersection, the validity the intersection, and delegation needs the flag), checked once,
     when the grant is made. A grant that names an action a kind does not have (model.md,
     section 5's "—") is refused.
   - *delegation*: the issuer is a user; with `under`, the issuer is the audience of that
     delegation, which is effective and holds `grant`, and the new one is no wider and ends no
     later.
   - *taking back*: for each record it ends, the issuer is that record's issuer, or holds root
     authority, or issued a record on the chain by which that record's issuer held what it used
     (the chain, below). **Its invite**: of a membership grant a node made under an invite, the
     invite's issuer may end it too, and so may the issuer of a record on the chain of the
     inviter's membership grant that the grant relied on (section 7, `deps(r)`): the member that
     invited a box, and those above that member, are above the box as its admitter and those above
     the admitter are (the owner's answer of 2026-12-15). Every record it ends but a standing
     grant is in its past. Standing grants are taken back by the owner only; a seed and a taking
     back, by no one. And **its own key**: a
     membership grant or credential binding whose `cnf` key is `kid` may be ended by any taking
     back signed under `kid`, whoever issued it (model.md, section 6: a box leaves for good).
     A taking back whose issuer is none of these for a record it ends, in its past, is refused
     whole (`authority`): a member cannot grow every box's set with takings back of what is not on
     its chain. One admitted ends nothing only where a taking back its past does not hold ends its
     footing first (section 7, step 1), which its past cannot decide.
   - *sealing key*: the issuer is a member node, or a principal with a credential.
   - *secret version*: its target is a secret stated in `past(r)`, and the issuer holds `write` on
     it, by an effective grant or root authority: whom the evaluator lets write the secret, by the
     model's own rule and none of the kind's own. Its number is one more than the highest of the
     secret's versions in `past(r)`, 1 if there is none (refused `version` if not, any other
     failure of this rule `authority`). It is about the secret's statement, and relies on its
     supporting grant, as a grant does.
5. **The chain.** The records by which a record's issuer held what it used (its supporting grant,
   and that grant's own chain, back to root authority or a standing grant) are its **chain**. A
   chain is what an answer's line names (hook.md).
   Where several grants would support a record, its chain is through the one of lowest record id;
   a membership grant by a node is supported by that node's own membership grant.
6. **No second key.** A credential binding whose key another effective record of `past(r)` binds is
   refused. So is a sealing key whose key another principal's sealing key in effect in
   `resolve(past(r))` states.
7. **Bound twice, unseen.** Two admissible bindings of one key to two principals, neither in the
   other's past, are both kept; the key counts for **neither** until one is ended. This is a
   conflict the core reports (section 7). Two sealing keys of one key stated by two principals,
   unseen, likewise: it is used for neither until one is ended or replaced.
8. **No ended key.** A membership grant, a credential binding or a sealing key whose key is ended
   in `resolve(past(r))` (section 7, "Ended keys") is refused: a key taken back is never bound or
   admitted again (model.md, section 6).

Admissibility reads no time. Holding what a grant gives, for rule 4, is its subject, actions and
target, and its constraints compared as rule 4 says; whether the grant is still in force (`exp`,
`nbf`, `fresh`, `rate`, `count`) is judged at an ask, never of a record made under it. A grant
made while its chain had a day left stays admissible after that day, and gives nothing then, its
`exp` being no later than its chain's; a statement, a name or a binding made so stays as made.

## 7. Resolution: effective, taken back, and the tie-breaks

`resolve(S)` is one pure function of a record set. It needs the mesh id and nothing else: **no
time**. Time enters only when an ask is answered (`exp`, `nbf`, `fresh`), so two boxes with the
same records resolve them the same, whatever their clocks. It is written to be implemented as a
pass over the canonical order with memory of what was decided; W1 implements it so, W2 measures it.

**Definitions.**

- `past(r)`: the ancestors of `r`. Two records are **concurrent** if neither is in the other's
  past.
- `deps(r)`: what `r`'s admissibility relied on: the record that states its issuer (the seed for
  the owner, the membership grant for a node, the statement for anyone else), the record that
  binds `kid`, and `r`'s chain (section 6, rule 5): for a taking back by a principal above what
  it ends, the record it issued on that chain and that record's own chain, or, above a
  membership grant by its invite (section 6, rule 4), the inviter's membership grant that grant
  relied on when the taker is the inviter, else the record on that grant's chain the taker
  issued, each with its own chain; for a membership grant by a node, the inviter's membership
  grant besides.
- `about(r)`: the statements of what `r` is about: the principal it binds, names, puts in a group,
  grants to alone or delegates to; the group it fills; the thing it names; the scope it states in.
  While one is not effective nor is `r`, seen or not: taking back a principal ends its credentials
  and the grants to it alone (model.md, section 6). A record that falls so is **taken** by the
  takings back that took what it is about; a record a taking back ends is taken by it.
- A record `d` is **gone for `r`** if `d` is not effective, unless `d` was taken by a taking back
  `T` that has `r` in its past (the taker saw `r` and left it: model.md, section 6, "seen stays").
- **Ended keys**: the keys that records taken by applied takings back bind (a membership grant's
  node key, a credential binding's key, a sealing key's key). A key is ended by the takings back
  that took a record binding it. Every record that binds an ended key is taken by those takings
  back, seen or not, whoever issued it: removal is permanent for a key (PLAN D5).
- **Rank** of a taking back (and of a secret version): the length of its issuer's shortest chain
  to root authority in `resolve(past(T))`; the owner's is 0. It is a fact of `T`, fixed when `T` is
  made. A principal's chain runs through its membership grant (a node), or a grant to it, its group
  or its scope's services; not through one to `members`, `authenticated` or `anyone`, which every
  principal holds. An inviter's taking back has its taker's rank as any other does: whether it is
  above what it ends by its invite or by the grant's own chain changes nothing of its rank.

**Step 1: the takings back, in order.** Take the admissible takings back of `S` in the
lexicographically smallest topological order (every taking back after those in its past) that, at
each step, picks the one of lowest rank, and among those the lowest record id. Visit them in that
order, keeping the set of takings back **applied** so far:

- `T` is **applied** if none of `deps(T)` is gone for `T`, judged with the takings back applied
  before it **but those tied with it**: of its rank, and concurrent with it. Then every record `T`
  ends is **ended**. So of two takings back of one rank that did not see each other, each ending
  what the other stands on, both are applied and both takers fall (**both fall**, the owner's
  answer of 2026-12-14, question 22): the lower record id no longer decides. The order still
  matters across ranks: one of a lower rank applied first is judged against, and a taking back of
  the owner (rank 0) settles any tie it comes before or beside. The owner admits the honest taker
  again afterwards, under a new key: nothing undoes a taking back, and each taker's key is ended.
  **The box that reads it** may be one of the two: once its core holds both takings back it counts
  itself no member, its key is ended, and it says so (it stops as a removed box does,
  `docs/decisions/0081`, section 6); until it holds the other's, it counts itself a member, and
  what it admits meanwhile falls with it unless the other's taking back had seen it.
- A taking back that is not applied ends nothing. A taking back is never itself ended: nothing
  undoes one (there is no record that ends a taking back).
- A taking back of its own key (section 6, rule 4) relies only on the records it ends, which state
  its issuer and bind `kid`. Where another taking back of them is applied first (the owner's,
  concurrent: rank 0), it is not applied, and the key is ended all the same; what its issuer
  admitted that the first had not seen falls by the first.

**Step 2: every other record.** In canonical order, a record `r` is **effective** if it is
admissible, not ended, binds no ended key, every record of `about(r)` is effective, and no record
of `deps(r)` is gone
for `r`. Since `deps(r)` and `about(r)` come before `r` in canonical order, one pass decides every
record.

**What comes out.** The members (the nodes of effective membership grants); each principal, its
kind and scope, and its effective credentials; the names, each to one id; the groups and who is in
them; the effective grants, by subject; the effective delegations; the effective sealing keys; and
the **conflicts**, which change nothing and are reported in the node's journal:

| Conflict | What the core does |
|---|---|
| an invite's token used for two nodes by membership grants that did not see each other | admits both, as version 2 did, and reports the token (the core's conflict line) |
| one key bound to two principals, unseen | the key counts for neither (section 6, rule 7) |
| one name moved to two things by name records neither of which saw the other | the name resolves to nothing: an ask that names it is refused `ambiguous`, naming both |
| two sealing keys of one credential, unseen | neither is used; values are sealed to the principal's other keys, or not at all |
| one sealing key stated by two principals, unseen | it is used for neither (section 6, rule 7); values are sealed to their other keys, or not at all |
| two versions of one secret that stand, neither in the other's past (two writers, each sealing one number unseen) | both open; the current one is the first by rank, then by record id; the next version, on both, ends the conflict |

A name record that has an earlier one for the same name in its past replaces it; a sealing key
likewise.

**Versions of a secret.** A version (kind 11) is effective as any record by step 2: one its
writer made before a taking back of its `write` or its key saw it stays (seen stays), and one made
beside it, on whatever parents its writer chose, falls (unseen falls). A secret's **current
version** is, of its versions that are effective, one no other effective version has in its past;
of several, the first by its issuer's rank, then by the lower record id. The rank orders two
honest writers (the owner's over a user's); a writer who tries many record ids (its parents, `iat`)
wins only against another of its own rank, both of whom hold `write`, and both values still open.
It is read by `Core::version` ([hook.md](hook.md), section 1) and changes nothing of the
resolution.

Each conflict is a line, its ids as their first 16 hex digits, its lists ascending:
`access conflict token=<inviter>/<token hex> nodes=<node>,…`, `access conflict key=<key>
principals=<principal>,…`, `access conflict name=<scope, or ->/<kind>/<name> things=<id>,…`,
`access conflict sealing-key=<principal>/<kid> records=<record>,…`, `access conflict sealing=<key>
principals=<principal>,…`, `access conflict version=<secret> records=<record>,… current=<record>`
(after the resolution's own).

**Why this rule, compared.** Three systems were read in their sources for it.

- *Matrix* (the specification, version 1.19, room version 2's "State resolution" and room version
  12's changes). Its "reverse topological power ordering" orders power events by the auth DAG,
  ties broken by the sender's greater power level, then the earlier `origin_server_ts`, then the
  lower event id; "iterative auth checks" then apply each event if it is allowed by the state built
  so far. Room version 12 gives room creators an infinitely high power level that cannot be
  lowered. Taken: the shape of step 1 (a topological order with a rank first, then each taking
  back judged against those applied before it), and the owner as the infinite rank. Not taken:
  the timestamp, which is the sender's own word.
- *p2panda-auth* (its README, "Concurrency Resolution for Conflicting Operations"). Its "strong
  removal" rules: (1) removing a manager invalidates that member's concurrent actions; (2) when
  two managers remove each other concurrently, both removals apply and their other concurrent
  actions are invalidated; (3) a re-added member's concurrent actions stay invalid; (4) whatever
  depended on an invalidated operation is invalidated in turn. Steps 1 and 2 give rules 1, 3 and
  4. Rule 2 is taken for takings back of one rank (both fall); between ranks, the lower rank's is
  judged first and the other, having lost what it relied on, does not apply. Two principals can
  each be above the other only by two chains each; the owner, above both, settles it with a taking
  back before or beside theirs, or admits the honest one again after.
- *Keyhive* (its notebook, entries 07 and 08). "When a revocation takes effect, everything
  downstream that depended on the certificate fades out, unless another route still backs it";
  "authority is a function of the set of certificates, not the order they arrived in". Both are
  step 2 and the one-supporting-grant rule of section 6. Its rule for a revoked party's concurrent
  operations was not found in what was read.

**M3's comparison** (PLAN, M3, item 4; W2c, W2e's tenth, and the tie of 2026-12-14). The same
twelve scenarios of the seeded simulator (`crates/bramble-sim/tests/attacks.rs`,
`m3s_rules_compared`), seeds 0 to 7, under four rules, each
a switch of the core kept for tests: this section's (a record is taken back by its issuer or one
above it, the lower rank first and of one rank both, a key taken back ended), PLAN D5's (any
member takes back any membership, the earlier admitted first), the owner key only, and add wins
(what a taking back did not see stays, no key is ended). This section's is none of M3's three:
removing is the owner's, and a member's for what it admitted or its invite brought in, and what
that admitted or brought in.

| | this section's | any member (D5) | the owner key only | add wins |
|---|---|---|---|---|
| a stolen box the owner admitted | removes only what it admitted or invited, and below; its taking back of the owner's admissions is refused (`a-stolen-box-removes-the-rest`) | removes every other box, and ends their keys (the run's expected members are out at the end) | removes nothing | as this section's |
| a removed box, cut off | admits boxes on its side until the heal; they fall then, and its admissions after it heard are refused | the same | the same | its admissions on its side stay after the heal (I30 fails: `a-removed-box-attacks`, `a-delegate-taken-back`, `a-member-takes-back-its-own`) |
| a removed key admitted again | refused once the taking back is in the past; falls where unseen | the same | the same | counts again (I29 fails: `a-removed-key-comes-back`) |
| an honest home, its owner away | a member removes a box it admitted or invited, and below; a box the owner admitted stays until the owner comes | any member removes a stolen box, which may remove the rest first | nothing is removed until the owner comes (I35 fails: `a-member-takes-back-its-own`, `takings-back-race`, `inviters-take-back`) | removals made apart do not stick |
| two takings back of one rank | both apply: each taker's key is ended, and what each admitted the other's had not seen falls; the owner admits the honest one again under a new key (`takings-back-tie`) | the earlier admitted first: one taker stays (I35 fails: `takings-back-tie`) | do not arise: a member's taking back is refused (I35 fails) | each ends only what it names, no key is ended, and both takers stay (I35 fails) |
| a box that leaves for good | its own taking back applied, its key ended; admitted again, refused (`a-box-leaves-for-good`) | as this section's | refused: it may not leave (I36 fails) | admitted again under its old key (I36 fails) |
| what it costs | one record per taking back, spread as any record | the same | the same | the same |

This section's rule is taken: it is the only one of the four under which a box the owner admitted
is removed by no other box that did not admit it too, removals stick across a heal (M3's I8), and
a home whose owner is away can still remove what one of its boxes admitted. Its price: a box the
owner admitted alone is removed only when the owner comes. A box admitted twice where neither
admission saw the other (the owner's and a member's, across a cut) is removed by either: the key
ends with the first taking back of it
(`tests::resolution::a_members_taking_back_ends_a_key_the_owner_also_admitted`). A tie of one
rank arises only where each taker is above what the other ends: for nodes, only where two boxes
each admitted the other, or invited the box that admitted the other, where the other's first
admission was not seen (`tests::resolution::two_members_of_one_rank_take_each_other_back`,
`an_inviter_and_an_admitter_of_one_rank_take_each_other_back`). An inviter above a box by its
invite adds no rule to step 1: its taking back stands on its own membership grant (its `deps`),
as an admitter's does, so a tie between an inviter and an admitter is judged by rank and then
both fall, as one between two admitters is; where each only removes the box the other admitted
on its invite, neither stands on what the other ends, and both removals stand
(`inviters-take-back`). Both fall (question 22, the
owner's answer): the rule before it, the lower record id first, let a taker who tries many record
ids (`iat`, its parents are its own choice) win most ties, and D5's earlier admitted, a fact of the
record set, lets the oldest box win. Both falling gives a dishonest taker nothing for its effort
but its own removal, and costs the honest one a new key, which the owner gives; the owner, rank 0,
settles a tie it sees coming (`tests::resolution::the_owner_settles_a_tie`). The test-only
mutation `LowerIdWins` is the rule before, and the simulator's scenario `takings-back-tie`
catches it.

The model's law 7 (model.md, section 12) is what the core's tests state of this section;
question 13 settled that "seen stays", and question 22 that the takings back first in order win
across ranks, and that of one rank both apply (p2panda's rule 2; the owner's answer of
2026-12-14).

## 8. What the core is given, and what it gives

**Given**, by its node, and nothing else:

| Input | When |
|---|---|
| the mesh id, and a signer for the node's own key (never the secret; hook.md, section 1) | once, at the start |
| records, as bytes | as they arrive: by gossip, from the console, from the owner's tools |
| the records it kept, each under its id | once, at a start, in any order (`Core::restore`) |
| the box's own addresses, its local grants, the instances it starts and stops | at the start and as they change ([hook.md](hook.md)) |
| the time, in milliseconds | with every ask; never used by resolution |
| when the box was last in step with another member | as gossip learns it ([freshness.md](freshness.md)) |
| random bytes | when it makes a context's nonce or an instance credential |

**Gives**: for each record inserted, taken or refused with its reason (one of rules 1 to 7 of
section 6, or a bound); the digest, the ids and the records' bytes for gossip, closure or whole by
peer (section 5); the conflicts as lines; and answers to asks ([hook.md](hook.md)).
For the node's membership (decision 0081): whether a key is a member's; the records that bind a
key, and the heads of the set and of the membership closure, on which a taking back of them is
made; and a join answered, by a membership grant its node makes and inserts, or by a refusal whose
reason gossip's `refused` carries as one byte (`JoinCode`):

| Byte | Word | When |
|---|---|---|
| `1` | `spent-token` | the invite's token admitted another node in the grant's past |
| `2` | `authority` | any other failure of rule 4: the invite is no invite of this mesh by a member (bytes that are none, an invite of another mesh, which does not verify under this mesh's id), or the joining key is bound already |
| `3` | `other-mesh` | a seed of another mesh; a join never meets it, since the grant is the receiver's own |
| `4` | `not-a-member` | the box asked is no member, and admits nobody |
| `5` | `ended-key` | the joining key was taken back (rule 8) |
| `6` | the reason's word, in the refusing box's line only | any other: the grant too large for its invite, and the rest |

A key already a member's is not refused: nothing is made, and reconciling gives the joining box its
grant.

**The texts** a person carries to a box (decision 0081, "Joining" and section 6), the core's
encodings (`Invite`, `Admission`, `Records`), each canonical: one value has one text, and reading
refuses any other.

```text
BRAMBLE-INVITE:<base32 of mesh id [32] ‖ invite record>
BRAMBLE-ADMISSION:<base32 of count u16 ‖ count × (length u16 ‖ record)>
BRAMBLE-RECORDS:<base32 of mesh id [32] ‖ count u16 ‖ count × (length u16 ‖ record)>
```

- **Base32** is RFC 4648's (section 6), upper case, without padding; the spare bits of the last
  character are zero, and a text that leaves five or more, or any not zero, is refused, as is any
  character outside the alphabet. Every character is in a QR code's alphanumeric mode. `u16`s are
  big-endian.
- **An invite's text** names its mesh, so that a box that holds nothing knows which mesh's
  candidate to hold. Its record must open as an invite (kind 13) of that mesh: an invite of
  another mesh does not verify under the id the text names. At most what a mesh id and a record of
  16,384 bytes take (26,281 characters); node a's of vector 9 is 454.
- **An admission** is a seed and records on it, in canonical order, each once, admissible as a
  record set (sections 5 and 6), its mesh its seed's id: what a box enters with. The owner's tool
  makes it of the seed and one membership grant by the owner naming the box (874 characters for
  vector 9's); whether the box is a member is its core's once it holds them. At most 4,096
  characters, as today's.
- **Records** are records of a mesh the owner's tool made off the box, for a box of that mesh to
  insert (`records <text>` on its console): the owner's taking back of a box, the grants of a
  crossing. One at least; each must open under the mesh the text names as a kind of the record set
  (an invite is none; a seed only the mesh's own), in the order to insert them. Whether each is
  admissible is the box's core's when it inserts it, each refused in its own line. At most 60,000
  characters, what a console line of 64 KiB holds beside its word.
- **Refused**, each in a word (`BadText`): `too-long`; `prefix`; `base32`; `shape` (a count, a
  length or bytes after the records); `kind` (a record of another kind than the text holds: an
  invite's, an invite; an admission's first, a seed; records', kinds of the record set); `order`
  (an admission's out of canonical order, or twice);
  `record` (a record that does not open or is not admissible, with its reason). No text is read
  past its bound, and nothing in one panics.
- The core makes an invite of its own node (`Core::invite`, a token of 16 random bytes the node
  gives, on the set's heads) only while that node is a member.

## 9. Golden vectors W1 must make

Checked into the core crate, each with its bytes in hex and a line that says what it is, and
copied here when W1 lands:

1. A seed, from a fixed owner secret (`bramble-owner`'s vectors): its bytes, its mesh id, the
   owner's principal id, the two scopes' ids, the seven standing grants' ids.
2. A membership grant by the owner, and one by a member with its invite; the node's principal id.
3. One record of every other kind (statement, credential binding, name, group member, grant with
   every condition and term, delegation and one passed on, taking back, sealing key, context,
   instance statement, sealed value with two recipients and its HPKE inputs).
   The sealed value is [delivery.md](delivery.md)'s, section 4, with its own file
   (`sealed.txt`) and the inputs of its HPKE.
4. The `ToBeSigned` and the record id of each.
5. A record set's encoding of all of them, and its digest; the membership closure of it.
6. Refusals, one per rule of sections 1, 2 and 6: a tag, a float, a non-shortest integer, an
   indefinite length, unsorted keys, a duplicate key, an unknown claim, a trailing byte, another
   protected header, a non-empty unprotected map, a `kid` that is not the issuer's, a grant wider
   than its supporting grant, a taking back by a principal not above, a node admitted again while a
   member (rule 4); an invite's token used for a second node (rule 4, `spent-token`); a key ended
   and admitted again (rule 8), with item 7's case g; a taking back
   of another's membership signed by a member (nobody leaves for another), with case h.
7. Resolution: a taking back that saw a grant and one that did not; two concurrent takings back of
   different rank; two of equal rank; a key bound twice; a name moved twice; a sealing key stated
   by two principals; each with its
   effective set; a key ended, and a member's admission of it that did not see the taking back (case
   g); a box that leaves for good, its admission of another seen and kept (case h).
. The texts (section 8): node a's invite, and the owner's admission of node a (the seed and its
   membership grant).
10. A join's refusal (section 8): each byte gossip's `refused` carries, with its word.

The vectors as W1 made them, `crates/bramble-access/tests/vectors/records.txt` byte for byte (its
test checks this copy). The core's strict verifier accepts vector 8's signature: a threshold key
signs as one Ed25519 key does.

```text
# The access core's golden vectors (spec/records.md, section 9). Each vector is a line
# `name hex` (or `name words`) after a line that says what it is. Every signature is
# Ed25519's, deterministic; every key's seed is the SHA-256 of a word, but the owner's.

# 1. The seed of bramble-owner's fixed owner secret (32 bytes of 0e), and what it gives.
seed 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f930501534803
# the mesh id: the seed's record id
mesh 3dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1
# the owner's principal id
owner f07d12a68c9eb71e8677a81cf1b2ed14a4be35b60d2335536c275dec25a2ec2b
# the scope system
system 1c48b8be9313bdb0f48ce689a768b6a58cc93186c93528c0663d9925962f676f
# the scope default
default a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa
g1 ca2c59977b8bc508d9c0c6e04a22479336cb6ad03646a4a40528a07271ab34b6
g2 d4e89512a6177e6c9a94672056b6a681e9d2947be51dc0f8fc6c12ddaf889709
g3 3e5f7df4444337ab7e680ff0a9275db4dab5da6c65c8e532cc2618fe9c00738f
g4 70a2c1de5c68b26c4da03d81c4475d229bcaba6f0cb66520df08507a91ff2cd7
g5 b5c4653723915d1f30e87a9f7823a5098e12d49971467f592d72f27bbe1b4deb
g6 b2011a97f5c4b26832274827da2b935786833dc910824766c738dd30aaf57d67
g7 b3ba3f54411221c5ef017efbde20fe58518c54791e60ba7f3f967eab7b474f91

# 2. The nodes' principal ids (node a, of the owner's grant; node b, of node a's).
node-a efd70e2f5f52ec4e27e6d73161ffeebb2785860b840ac68d869b7037f9acb7b9
node-b 489b21ab8c61e29fc23f099127905fac831954c4839db5788fe1235d347f59a1

# 2 to 4. One record of every kind, in the order made, each with its ToBeSigned and id.
# seed: the owner key of bramble-owner's fixed secret, the mesh nonce
record-0 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f930501534803
tbs-0 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58196272616d626c652d616363657373207265636f7264207631005855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a0001000001
id-0 3dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1
# membership grant by the owner: node a
record-1 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623908a101a3010120062158203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c703a00010000023a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158405a36958889f3cefabdc8a0241864f29ed17210b037aaf90cbc045ff4c1b8f8a04327f89172151291c48f28b0f3629cf111f7fcb7cdbd32f3caa63a4d698aa202
tbs-1 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623908a101a3010120062158203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c703a00010000023a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1
id-1 e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f
# membership grant by node a: node b, under node a's invite
record-2 845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05901d9a6017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390278403438396232316162386336316532396663323366303939313237393035666163383331393534633438333964623537383866653132333564333437663539613108a101a301012006215820abd4254c3a965c2ce60309d67ae644f8b23ec376b69f91d61bdcd689da5e55123a00010000023a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f3a0001000858f2845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05884a4017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390750a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a13a000100000d3a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f584063ead419674f4a7ce1129b6a58a6221d7015571c222eb9a8b3cf58473f99d359ea42952a0dd37aab4ddc34f7c7abe25cf979690d5d097e2488daa5d2fa41ba0858401b35f890fd2bd5297be96b3d6680d0b027b0f2256e5d00cc83612b655008d47b868fa60e73e20843bcf3c363149ef91c708bfccd5f01bd7b137b3638222bd102
tbs-2 846a5369676e6174757265315826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c7058396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e15901d9a6017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390278403438396232316162386336316532396663323366303939313237393035666163383331393534633438333964623537383866653132333564333437663539613108a101a301012006215820abd4254c3a965c2ce60309d67ae644f8b23ec376b69f91d61bdcd689da5e55123a00010000023a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f3a0001000858f2845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05884a4017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390750a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a13a000100000d3a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f584063ead419674f4a7ce1129b6a58a6221d7015571c222eb9a8b3cf58473f99d359ea42952a0dd37aab4ddc34f7c7abe25cf979690d5d097e2488daa5d2fa41ba08
id-2 1ee5e9ba42abf8914a9b7751a63c116144154986c0fbfda5772d55400c953482
# statement: user alice
record-3 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158201ee5e9ba42abf8914a9b7751a63c116144154986c0fbfda5772d55400c9534823a00010007a20164757365720365616c6963655840e666bb334376464a82cfb6f639337fae1d2ba3a2532c3d5a8cf7336b476d420327aad49714db0e5ab4217977cef3d3690de95b5a355443503c1585620baeb704
tbs-3 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e15885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158201ee5e9ba42abf8914a9b7751a63c116144154986c0fbfda5772d55400c9534823a00010007a20164757365720365616c696365
id-3 3966e5c3995981c73c9981170040ebdea9f7b697eb4554eb11b4d7eff0ee3c5d
# credential binding: alice's key to alice, until 2028
record-4 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e6a60178406630376431326136386339656237316538363737613831636631623265643134613462653335623630643233333535333663323735646563323561326563326202784033393636653563333939353938316337336339393831313730303430656264656139663762363937656234353534656231316234643765666630656533633564041a6d18200008a101a301012006215820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac43a00010000043a000100018158203966e5c3995981c73c9981170040ebdea9f7b697eb4554eb11b4d7eff0ee3c5d5840ae09be246182a679f000591d8f17089cd397d95c0242bc0c4d43dfe2ba99f3ff09e1e84f94177a46156a36c79683d975fea66db5564ac923e110e01cb632dc0a
tbs-4 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158e6a60178406630376431326136386339656237316538363737613831636631623265643134613462653335623630643233333535333663323735646563323561326563326202784033393636653563333939353938316337336339393831313730303430656264656139663762363937656234353534656231316234643765666630656533633564041a6d18200008a101a301012006215820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac43a00010000043a000100018158203966e5c3995981c73c9981170040ebdea9f7b697eb4554eb11b4d7eff0ee3c5d
id-4 5478e54ad7f146f464cddd2813d1dc8647ed7859896412455c4aa0446e586e8b
# statement: user bob
record-5 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05883a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158205478e54ad7f146f464cddd2813d1dc8647ed7859896412455c4aa0446e586e8b3a00010007a20164757365720363626f6258404c6d2f449dd73641a8ddc91658f70e03fe0e4cedaff3e4a6bc4b467f24776b60dd4a5290ff2249d05fdeb3a3f1b2f21b989478d649e813da8cd09f1a5b41bd0a
tbs-5 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e15883a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158205478e54ad7f146f464cddd2813d1dc8647ed7859896412455c4aa0446e586e8b3a00010007a20164757365720363626f62
id-5 2060916e397faa3c617aac59eb7e5b34c7dc2f16caeba6d215bbe5b6bef7518c
# credential binding: bob's key to bob
record-6 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278403230363039313665333937666161336336313761616335396562376535623334633764633266313663616562613664323135626265356236626566373531386308a101a301012006215820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256c3a00010000043a000100018158202060916e397faa3c617aac59eb7e5b34c7dc2f16caeba6d215bbe5b6bef7518c584049d7cfa05ba9fdd2d709458448387b7b95cf0babb29da8af1611e48cd57cfd124f28774b6d8713f2eb96746ce586e68f33a1974fabf2baa1097d4da688259e0e
tbs-6 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278403230363039313665333937666161336336313761616335396562376535623334633764633266313663616562613664323135626265356236626566373531386308a101a301012006215820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256c3a00010000043a000100018158202060916e397faa3c617aac59eb7e5b34c7dc2f16caeba6d215bbe5b6bef7518c
id-6 97ea92649567d07a362dea133aa77824a86cc7300d8eccea4fa25879ee315017
# statement: scope photos
record-7 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05887a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a0001000181582097ea92649567d07a362dea133aa77824a86cc7300d8eccea4fa25879ee3150173a00010007a2016573636f7065036670686f746f73584030461f4114044a9854d0eafa22b1809f3eb4706a648dc2e7bc49af073421daec0947fd6b6a07bd667fb7f32e78267601c9dda8c0ea9553320741e25b07115e00
tbs-7 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e15887a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a0001000181582097ea92649567d07a362dea133aa77824a86cc7300d8eccea4fa25879ee3150173a00010007a2016573636f7065036670686f746f73
id-7 01e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca92
# statement: group family
record-8 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05887a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a0001000181582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca923a00010007a2016567726f7570036666616d696c795840f6c1b1106a2e9044804954d19450b8ae7cf9cf8f0203dc25fb71b95ce3d3f895ac10bd8534eb2136ea00f3c05a40bd3683b676db17976e59455da8d9ea3e430a
tbs-8 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e15887a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a0001000181582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca923a00010007a2016567726f7570036666616d696c79
id-8 e8b8bbc5da93d967d927fa093c770c9cc7db2c42177f93e534c3793f8c479a61
# group member: alice in family
record-9 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e5a501784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a00010000063a00010001815820e8b8bbc5da93d967d927fa093c770c9cc7db2c42177f93e534c3793f8c479a613a00010003a2026567726f7570035820e8b8bbc5da93d967d927fa093c770c9cc7db2c42177f93e534c3793f8c479a61584071ef7538de40ac374e51c27643ceb9c947e2a9ab4a514e48c6d0fcee11c4a4faa4a2ff395cb12a61dd614c62b3f09d23a5f90ad669935548edd5fcd85e1bbc0d
tbs-9 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158e5a501784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a00010000063a00010001815820e8b8bbc5da93d967d927fa093c770c9cc7db2c42177f93e534c3793f8c479a613a00010003a2026567726f7570035820e8b8bbc5da93d967d927fa093c770c9cc7db2c42177f93e534c3793f8c479a61
id-9 ce339cbf896b485568eaf7663f6c3f7df0132ee8200039b298e50c1d4ed5904d
# name: user ally moved to alice
record-10 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058a7a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000053a00010001815820ce339cbf896b485568eaf7663f6c3f7df0132ee8200039b298e50c1d4ed5904d3a00010007a30164757365720364616c6c790458203966e5c3995981c73c9981170040ebdea9f7b697eb4554eb11b4d7eff0ee3c5d5840472c4ed18239d91e61918b77c565d275154be20432dbae6561995259aeff921748ed1aca6bc693691ff91aa51c10d8ffed2a8230f0ac07b72e11dd99bfdadf0b
tbs-10 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158a7a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000053a00010001815820ce339cbf896b485568eaf7663f6c3f7df0132ee8200039b298e50c1d4ed5904d3a00010007a30164757365720364616c6c790458203966e5c3995981c73c9981170040ebdea9f7b697eb4554eb11b4d7eff0ee3c5d
id-10 ecd3f90cb3426219e5e32959c45c61d836e468727c5ac40731407c6ea3f9dff0
# statement: secret anthropic in default, a lease
record-11 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058b0a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820ecd3f90cb3426219e5e32959c45c61d836e468727c5ac40731407c6ea3f9dff03a00010007a40166736563726574025820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa0369616e7468726f70696305f55840dd85819a2df48e840237fca949f254566fbfce34402f5cc292a5e85dd09fc149fb1b63576c5942977c5eb8e12fe485288f49f03477b7a3b94132e3dd5dd52601
tbs-11 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158b0a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820ecd3f90cb3426219e5e32959c45c61d836e468727c5ac40731407c6ea3f9dff03a00010007a40166736563726574025820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa0369616e7468726f70696305f5
id-11 9995d39c27f34f5d74d6a2c6d2d202f9a0c76e50c1d7a3fec10047e085f9c840
# statement: service pages in default
record-12 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058aba4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158209995d39c27f34f5d74d6a2c6d2d202f9a0c76e50c1d7a3fec10047e085f9c8403a00010007a3016773657276696365025820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa0365706167657358401b7819567d5356af5799ec7b2de13aad7239980eb57a2a47771225279fe8364ad7b8b08f37bf5f63d4ead49444e4f2bd8b1e85869a4c5817cb8cf70f6857ba0c
tbs-12 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158aba4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158209995d39c27f34f5d74d6a2c6d2d202f9a0c76e50c1d7a3fec10047e085f9c8403a00010007a3016773657276696365025820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa03657061676573
id-12 c3ccfdc210c214f17b4712e13140511c4877295f01ccb4f75c507ad791904874
# grant: the pages service may read the secret anthropic, every condition and term
record-13 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05901d6aa0178406630376431326136386339656237316538363737613831636631623265643134613462653335623630643233333535333663323735646563323561326563326202784063336363666463323130633231346631376234373132653133313430353131633438373732393566303163636234663735633530376164373931393034383734041a6b383e00051a6b36ec803a00010000073a00010001815820c3ccfdc210c214f17b4712e13140511c4877295f01ccb4f75c507ad7919048743a000100028164726561643a00010003a3015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa02667365637265740358209995d39c27f34f5d74d6a2c6d2d202f9a0c76e50c1d7a3fec10047e085f9c8403a00010004a80119ea60028203190e100382636c616e646c696e6b04826347455464504f535405a3015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa026b64657374696e6174696f6e037768747470733a2f2f6170692e6578616d706c652e636f6d078158201a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a080209053a00010005a30169782d6170692d6b6579021a0001d4c0031a00032000584004fcf67ecacb179e6ab68318d80fc738fde155f701f9caa14fc69c9d47aafecf6807f3000a781c7801428d63fbcff0e3707e5e76c98d556d8c1f0efda10aa908
tbs-13 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e15901d6aa0178406630376431326136386339656237316538363737613831636631623265643134613462653335623630643233333535333663323735646563323561326563326202784063336363666463323130633231346631376234373132653133313430353131633438373732393566303163636234663735633530376164373931393034383734041a6b383e00051a6b36ec803a00010000073a00010001815820c3ccfdc210c214f17b4712e13140511c4877295f01ccb4f75c507ad7919048743a000100028164726561643a00010003a3015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa02667365637265740358209995d39c27f34f5d74d6a2c6d2d202f9a0c76e50c1d7a3fec10047e085f9c8403a00010004a80119ea60028203190e100382636c616e646c696e6b04826347455464504f535405a3015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa026b64657374696e6174696f6e037768747470733a2f2f6170692e6578616d706c652e636f6d078158201a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a080209053a00010005a30169782d6170692d6b6579021a0001d4c0031a00032000
id-13 054bbe8799417bf4f64fec3f5cfd534deeca132e9aac49eb623395c389f8c9c6
# grant: alice may manage and grant the buckets of photos
record-14 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca0590104a601784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a00010000073a00010001815820054bbe8799417bf4f64fec3f5cfd534deeca132e9aac49eb623395c389f8c9c63a00010002846472656164656772616e74657772697465666d616e6167653a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b6574584022cda389e51062ad71bd4731a75b804de4f2085069600186ec13388aa2613a1bbac0ab18f06092d33dd4c5bb84ae36fbd5054f97809fa9ab40d80493eb23a50d
tbs-14 846a5369676e6174757265315826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1590104a601784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a00010000073a00010001815820054bbe8799417bf4f64fec3f5cfd534deeca132e9aac49eb623395c389f8c9c63a00010002846472656164656772616e74657772697465666d616e6167653a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b6574
id-14 a2fe51ae175a3a0a2d30e148bda758ecb2c85a603a318d7deabe932e406f9790
# grant by alice: family may read the buckets of photos, under alice's grant
record-15 845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a058f7a60178403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356402784667726f75702f653862386262633564613933643936376439323766613039336337373063396363376462326334323137376639336535333463333739336638633437396136313a00010000073a00010001815820a2fe51ae175a3a0a2d30e148bda758ecb2c85a603a318d7deabe932e406f97903a000100028164726561643a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b65745840a72cf1b399c0674a220063a1e3baf5c0936b9b322a6c7371f802dbb413ad813dc73c9803711b33441040af3dc4f36715866452ecf1274bba21e1ab0e1e334404
tbs-15 846a5369676e6174757265315826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac458396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158f7a60178403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356402784667726f75702f653862386262633564613933643936376439323766613039336337373063396363376462326334323137376639336535333463333739336638633437396136313a00010000073a00010001815820a2fe51ae175a3a0a2d30e148bda758ecb2c85a603a318d7deabe932e406f97903a000100028164726561643a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b6574
id-15 d65f5176bc8942796d9b6746ce723fd61b71d5c67ed5325b8b5cd63a68ad05e8
# delegation: alice to bob, read and grant on the buckets of photos, a day
record-16 845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a0590101a701784033393636653563333939353938316337336339393831313730303430656264656139663762363937656234353534656231316234643765666630656533633564041a6b383e003a00010000083a00010001815820d65f5176bc8942796d9b6746ce723fd61b71d5c67ed5325b8b5cd63a68ad05e83a00010002826472656164656772616e743a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b65743a0001000a7840323036303931366533393766616133633631376161633539656237653562333463376463326631366361656261366432313562626535623662656637353138635840599b45d1fe57c7b9ef76d82ae0f7bc0087e064a09614d294db4a5783e125ee6517e0143db1d59faa43057c4f7e6261331751bf3dd9395195475a3bd9480da500
tbs-16 846a5369676e6174757265315826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac458396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1590101a701784033393636653563333939353938316337336339393831313730303430656264656139663762363937656234353534656231316234643765666630656533633564041a6b383e003a00010000083a00010001815820d65f5176bc8942796d9b6746ce723fd61b71d5c67ed5325b8b5cd63a68ad05e83a00010002826472656164656772616e743a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b65743a0001000a784032303630393136653339376661613363363137616163353965623765356233346337646332663136636165626136643231356262653562366265663735313863
id-16 d5bc6b2c7f40eeefa2493325a8b16c943c71740aa95512553e9b84b90efaab1b
# delegation passed on: bob to alice, read on the buckets of photos, an hour, under it
record-17 845826a20132045820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256ca0590122a801784032303630393136653339376661613363363137616163353965623765356233346337646332663136636165626136643231356262653562366265663735313863041a6b36fa903a00010000083a00010001815820d5bc6b2c7f40eeefa2493325a8b16c943c71740aa95512553e9b84b90efaab1b3a000100028164726561643a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b65743a0001000a7840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a0001000b5820d5bc6b2c7f40eeefa2493325a8b16c943c71740aa95512553e9b84b90efaab1b58401febd4e5a993a956be857aaf020c62e343cf125763875f8fb42269363fdcad892fb30ae57d36cdc71e8302b12d5cf54ba03758647e8dff4a585d86df62bad204
tbs-17 846a5369676e6174757265315826a20132045820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256c58396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1590122a801784032303630393136653339376661613363363137616163353965623765356233346337646332663136636165626136643231356262653562366265663735313863041a6b36fa903a00010000083a00010001815820d5bc6b2c7f40eeefa2493325a8b16c943c71740aa95512553e9b84b90efaab1b3a000100028164726561643a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b65743a0001000a7840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a0001000b5820d5bc6b2c7f40eeefa2493325a8b16c943c71740aa95512553e9b84b90efaab1b
id-17 774bda5e14c9c000033b6c548213385ac5283208c2de86a35946373655322db0
# taking back: alice ends bob's delegation, being above it
record-18 845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a0589aa4017840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a00010000093a00010001815820774bda5e14c9c000033b6c548213385ac5283208c2de86a35946373655322db03a00010006815820774bda5e14c9c000033b6c548213385ac5283208c2de86a35946373655322db0584030d72b4dc93835fdf74a095d44860ec2fe33e8134a5aba0794f8730a37f7c9edc94c71209c749f0d89e1064763eb621d468193d5da9c0d570ce7d172194d340b
tbs-18 846a5369676e6174757265315826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac458396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1589aa4017840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a00010000093a00010001815820774bda5e14c9c000033b6c548213385ac5283208c2de86a35946373655322db03a00010006815820774bda5e14c9c000033b6c548213385ac5283208c2de86a35946373655322db0
id-18 35f09f0615f26e3575b890ab0542ba3669b32cd4644029f270fa72c5225b25e4
# sealing key: alice's X25519 key for her credential
record-19 845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a0589da40178403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356408a101a30101200421582058585858585858585858585858585858585858585858585858585858585858583a000100000a3a0001000181582035f09f0615f26e3575b890ab0542ba3669b32cd4644029f270fa72c5225b25e45840c07652320f4348a7de75f4d3b46d62d48e239bf11334cf97ec35f940d4dae2f3e20542c40ae7832bb8144c6d3bff70a5a4a51794dafe1f205d593647ffca180f
tbs-19 846a5369676e6174757265315826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac458396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1589da40178403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356408a101a30101200421582058585858585858585858585858585858585858585858585858585858585858583a000100000a3a0001000181582035f09f0615f26e3575b890ab0542ba3669b32cd4644029f270fa72c5225b25e4
id-19 1e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf9
# invite by node a, token a1 x 16
record-20 845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05884a4017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390750a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a13a000100000d3a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f584063ead419674f4a7ce1129b6a58a6221d7015571c222eb9a8b3cf58473f99d359ea42952a0dd37aab4ddc34f7c7abe25cf979690d5d097e2488daa5d2fa41ba08
tbs-20 846a5369676e6174757265315826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c7058396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e15884a4017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390750a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a13a000100000d3a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f
id-20 2c870ab16a234afff0515e4c68e4d800b2c96951d9abcc4b7bcfd05e3e94a329
# context by node a for node b: alice asks, handed to photos-1, 60 s
record-21 845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a0590169a9017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390278403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356403784034383962323161623863363165323966633233663039393132373930356661633833313935346334383339646235373838666531323335643334376635396131041a6b36ecbc061a6b36ec800750c7c7c7c7c7c7c7c7c7c7c7c7c7c7c7c73a000100000e3a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010009a2016870686f746f732d3102784033393636653563333939353938316337336339393831313730303430656264656139663762363937656234353534656231316234643765666630656533633564584092631435285512bee7e94b8985133c6617ce690817e24770da5f3b756ccfdabf28777433802392ef3c088df25d47a050686f11fca983fee66a5ff0644582930d
tbs-21 846a5369676e6174757265315826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c7058396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1590169a9017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390278403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356403784034383962323161623863363165323966633233663039393132373930356661633833313935346334383339646235373838666531323335643334376635396131041a6b36ecbc061a6b36ec800750c7c7c7c7c7c7c7c7c7c7c7c7c7c7c7c73a000100000e3a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010009a2016870686f746f732d3102784033393636653563333939353938316337336339393831313730303430656264656139663762363937656234353534656231316234643765666630656533633564
id-21 b4446c69b17bba1b7c5ffadaee789bac273d5e192836db1afd26ad020f57f122
# instance statement by node a: instance pages-1 of pages, 10 min
record-22 845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a059013ea80178406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623902784063336363666463323130633231346631376234373132653133313430353131633438373732393566303163636234663735633530376164373931393034383734041a6b36eed8061a6b36ec8008a101a301012006215820741209c0b19b36e26863c174073745ed9d71cf2af6b3eb8ed0fd7e707c9d537e3a000100000f3a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010009a2016770616765732d310278406333636366646332313063323134663137623437313265313331343035313163343837373239356630316363623466373563353037616437393139303438373458400122e4e84d58c79e4b83a9e72f36959bbe14e433df7ecb4d21537c65793f53728744f50cf7b4128104cea22d08110ed8f310702420413747448bbbb457fc5700
tbs-22 846a5369676e6174757265315826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c7058396272616d626c652d616363657373207265636f7264207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e159013ea80178406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623902784063336363666463323130633231346631376234373132653133313430353131633438373732393566303163636234663735633530376164373931393034383734041a6b36eed8061a6b36ec8008a101a301012006215820741209c0b19b36e26863c174073745ed9d71cf2af6b3eb8ed0fd7e707c9d537e3a000100000f3a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010009a2016770616765732d3102784063336363666463323130633231346631376234373132653133313430353131633438373732393566303163636234663735633530376164373931393034383734
id-22 06a40cd6c02fce40e540f375eb5702a177e869dbd3f0ae93eac45dd553852a0f

# 5. The record set of them (the file's encoding), its digest, its membership closure.
set 82019458c3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f93050153480359014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623908a101a3010120062158203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c703a00010000023a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158405a36958889f3cefabdc8a0241864f29ed17210b037aaf90cbc045ff4c1b8f8a04327f89172151291c48f28b0f3629cf111f7fcb7cdbd32f3caa63a4d698aa202590248845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05901d9a6017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390278403438396232316162386336316532396663323366303939313237393035666163383331393534633438333964623537383866653132333564333437663539613108a101a301012006215820abd4254c3a965c2ce60309d67ae644f8b23ec376b69f91d61bdcd689da5e55123a00010000023a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f3a0001000858f2845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05884a4017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390750a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a13a000100000d3a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f584063ead419674f4a7ce1129b6a58a6221d7015571c222eb9a8b3cf58473f99d359ea42952a0dd37aab4ddc34f7c7abe25cf979690d5d097e2488daa5d2fa41ba0858401b35f890fd2bd5297be96b3d6680d0b027b0f2256e5d00cc83612b655008d47b868fa60e73e20843bcf3c363149ef91c708bfccd5f01bd7b137b3638222bd10258f3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158201ee5e9ba42abf8914a9b7751a63c116144154986c0fbfda5772d55400c9534823a00010007a20164757365720365616c6963655840e666bb334376464a82cfb6f639337fae1d2ba3a2532c3d5a8cf7336b476d420327aad49714db0e5ab4217977cef3d3690de95b5a355443503c1585620baeb704590154845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e6a60178406630376431326136386339656237316538363737613831636631623265643134613462653335623630643233333535333663323735646563323561326563326202784033393636653563333939353938316337336339393831313730303430656264656139663762363937656234353534656231316234643765666630656533633564041a6d18200008a101a301012006215820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac43a00010000043a000100018158203966e5c3995981c73c9981170040ebdea9f7b697eb4554eb11b4d7eff0ee3c5d5840ae09be246182a679f000591d8f17089cd397d95c0242bc0c4d43dfe2ba99f3ff09e1e84f94177a46156a36c79683d975fea66db5564ac923e110e01cb632dc0a58f1845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05883a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158205478e54ad7f146f464cddd2813d1dc8647ed7859896412455c4aa0446e586e8b3a00010007a20164757365720363626f6258404c6d2f449dd73641a8ddc91658f70e03fe0e4cedaff3e4a6bc4b467f24776b60dd4a5290ff2249d05fdeb3a3f1b2f21b989478d649e813da8cd09f1a5b41bd0a59014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278403230363039313665333937666161336336313761616335396562376535623334633764633266313663616562613664323135626265356236626566373531386308a101a301012006215820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256c3a00010000043a000100018158202060916e397faa3c617aac59eb7e5b34c7dc2f16caeba6d215bbe5b6bef7518c584049d7cfa05ba9fdd2d709458448387b7b95cf0babb29da8af1611e48cd57cfd124f28774b6d8713f2eb96746ce586e68f33a1974fabf2baa1097d4da688259e0e58f5845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05887a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a0001000181582097ea92649567d07a362dea133aa77824a86cc7300d8eccea4fa25879ee3150173a00010007a2016573636f7065036670686f746f73584030461f4114044a9854d0eafa22b1809f3eb4706a648dc2e7bc49af073421daec0947fd6b6a07bd667fb7f32e78267601c9dda8c0ea9553320741e25b07115e0058f5845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05887a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a0001000181582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca923a00010007a2016567726f7570036666616d696c795840f6c1b1106a2e9044804954d19450b8ae7cf9cf8f0203dc25fb71b95ce3d3f895ac10bd8534eb2136ea00f3c05a40bd3683b676db17976e59455da8d9ea3e430a590153845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e5a501784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a00010000063a00010001815820e8b8bbc5da93d967d927fa093c770c9cc7db2c42177f93e534c3793f8c479a613a00010003a2026567726f7570035820e8b8bbc5da93d967d927fa093c770c9cc7db2c42177f93e534c3793f8c479a61584071ef7538de40ac374e51c27643ceb9c947e2a9ab4a514e48c6d0fcee11c4a4faa4a2ff395cb12a61dd614c62b3f09d23a5f90ad669935548edd5fcd85e1bbc0d590115845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058a7a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000053a00010001815820ce339cbf896b485568eaf7663f6c3f7df0132ee8200039b298e50c1d4ed5904d3a00010007a30164757365720364616c6c790458203966e5c3995981c73c9981170040ebdea9f7b697eb4554eb11b4d7eff0ee3c5d5840472c4ed18239d91e61918b77c565d275154be20432dbae6561995259aeff921748ed1aca6bc693691ff91aa51c10d8ffed2a8230f0ac07b72e11dd99bfdadf0b59011e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058b0a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820ecd3f90cb3426219e5e32959c45c61d836e468727c5ac40731407c6ea3f9dff03a00010007a40166736563726574025820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa0369616e7468726f70696305f55840dd85819a2df48e840237fca949f254566fbfce34402f5cc292a5e85dd09fc149fb1b63576c5942977c5eb8e12fe485288f49f03477b7a3b94132e3dd5dd52601590119845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058aba4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158209995d39c27f34f5d74d6a2c6d2d202f9a0c76e50c1d7a3fec10047e085f9c8403a00010007a3016773657276696365025820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa0365706167657358401b7819567d5356af5799ec7b2de13aad7239980eb57a2a47771225279fe8364ad7b8b08f37bf5f63d4ead49444e4f2bd8b1e85869a4c5817cb8cf70f6857ba0c590245845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05901d6aa0178406630376431326136386339656237316538363737613831636631623265643134613462653335623630643233333535333663323735646563323561326563326202784063336363666463323130633231346631376234373132653133313430353131633438373732393566303163636234663735633530376164373931393034383734041a6b383e00051a6b36ec803a00010000073a00010001815820c3ccfdc210c214f17b4712e13140511c4877295f01ccb4f75c507ad7919048743a000100028164726561643a00010003a3015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa02667365637265740358209995d39c27f34f5d74d6a2c6d2d202f9a0c76e50c1d7a3fec10047e085f9c8403a00010004a80119ea60028203190e100382636c616e646c696e6b04826347455464504f535405a3015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa026b64657374696e6174696f6e037768747470733a2f2f6170692e6578616d706c652e636f6d078158201a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a080209053a00010005a30169782d6170692d6b6579021a0001d4c0031a00032000584004fcf67ecacb179e6ab68318d80fc738fde155f701f9caa14fc69c9d47aafecf6807f3000a781c7801428d63fbcff0e3707e5e76c98d556d8c1f0efda10aa908590173845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca0590104a601784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a00010000073a00010001815820054bbe8799417bf4f64fec3f5cfd534deeca132e9aac49eb623395c389f8c9c63a00010002846472656164656772616e74657772697465666d616e6167653a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b6574584022cda389e51062ad71bd4731a75b804de4f2085069600186ec13388aa2613a1bbac0ab18f06092d33dd4c5bb84ae36fbd5054f97809fa9ab40d80493eb23a50d590165845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a058f7a60178403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356402784667726f75702f653862386262633564613933643936376439323766613039336337373063396363376462326334323137376639336535333463333739336638633437396136313a00010000073a00010001815820a2fe51ae175a3a0a2d30e148bda758ecb2c85a603a318d7deabe932e406f97903a000100028164726561643a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b65745840a72cf1b399c0674a220063a1e3baf5c0936b9b322a6c7371f802dbb413ad813dc73c9803711b33441040af3dc4f36715866452ecf1274bba21e1ab0e1e334404590170845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a0590101a701784033393636653563333939353938316337336339393831313730303430656264656139663762363937656234353534656231316234643765666630656533633564041a6b383e003a00010000083a00010001815820d65f5176bc8942796d9b6746ce723fd61b71d5c67ed5325b8b5cd63a68ad05e83a00010002826472656164656772616e743a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b65743a0001000a7840323036303931366533393766616133633631376161633539656237653562333463376463326631366361656261366432313562626535623662656637353138635840599b45d1fe57c7b9ef76d82ae0f7bc0087e064a09614d294db4a5783e125ee6517e0143db1d59faa43057c4f7e6261331751bf3dd9395195475a3bd9480da500590191845826a20132045820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256ca0590122a801784032303630393136653339376661613363363137616163353965623765356233346337646332663136636165626136643231356262653562366265663735313863041a6b36fa903a00010000083a00010001815820d5bc6b2c7f40eeefa2493325a8b16c943c71740aa95512553e9b84b90efaab1b3a000100028164726561643a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b65743a0001000a7840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a0001000b5820d5bc6b2c7f40eeefa2493325a8b16c943c71740aa95512553e9b84b90efaab1b58401febd4e5a993a956be857aaf020c62e343cf125763875f8fb42269363fdcad892fb30ae57d36cdc71e8302b12d5cf54ba03758647e8dff4a585d86df62bad204590108845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a0589aa4017840333936366535633339393539383163373363393938313137303034306562646561396637623639376562343535346562313162346437656666306565336335643a00010000093a00010001815820774bda5e14c9c000033b6c548213385ac5283208c2de86a35946373655322db03a00010006815820774bda5e14c9c000033b6c548213385ac5283208c2de86a35946373655322db0584030d72b4dc93835fdf74a095d44860ec2fe33e8134a5aba0794f8730a37f7c9edc94c71209c749f0d89e1064763eb621d468193d5da9c0d570ce7d172194d340b59010b845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a0589da40178403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356408a101a30101200421582058585858585858585858585858585858585858585858585858585858585858583a000100000a3a0001000181582035f09f0615f26e3575b890ab0542ba3669b32cd4644029f270fa72c5225b25e45840c07652320f4348a7de75f4d3b46d62d48e239bf11334cf97ec35f940d4dae2f3e20542c40ae7832bb8144c6d3bff70a5a4a51794dafe1f205d593647ffca180f
digest 86c3e69aedddd59711cd6462ac437356db6ce7400a1dfafe5c8acd314e224384
closure 3dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1,e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f,1ee5e9ba42abf8914a9b7751a63c116144154986c0fbfda5772d55400c953482

# 6. Refusals, one per rule of sections 1, 2 and 6, each on the set of 5.
# a tag (1) on the kind: refused, Unsealed(Claims(Tag))
refused-tag 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05886a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000c1033a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6c58402ae8039bf89ce43b92b8821273c0f188577efed7609f7d1a49e12a8e0e847be3a13871e86ec0300f65b21126c453490916e63c7c9a87b99e5709a056d9f7cf05
# a float (3.0, half precision) for the kind: refused, Unsealed(Claims(Float))
refused-float 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05887a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000f942003a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6c5840ef9158ee5086c5e56280c2989945c9afa61ecb5dc54b5d513ea90dffb35f3a28f17e15cf8fd8aa0c28de4f6038bdfc20d7c97034400922ed4cc1bdce12345c0e
# the kind 3 in two bytes: refused, Unsealed(Claims(NotShortest))
refused-not-shortest 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05886a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a0001000018033a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6c5840c4f11423c1e2a3e1d0c8de0e609e5eb12f92ecdbc630bf4d435e8200a34b3b3cd2789a792590c2b6219d07eca8a0734862db971379d9838ba3cebc55caa90d02
# the claims an indefinite-length map: refused, Unsealed(Claims(Indefinite))
refused-indefinite 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05886bf017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6cff584063df52068e49c56546cb8bd9d92f834ef371cd62b5c7a08a3589d57ac888e68b2989de89fd14a02437865ff496b4064bd47276ebc8bc23ba2b1fd67a49fa5309
# the kind's key before iss's: refused, Unsealed(Claims(Order))
refused-unsorted 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a43a0001000003017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6c5840262dda113b776c3d078a097ffee8d348af4649fd54f307191d68a48802596221350170a49100775dfbbf198119804a6de60dc3867190bcf6eb0e12eddc410109
# iss twice: refused, Unsealed(Claims(Order))
refused-duplicate 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058c8a501784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6c5840c7c17664aae993576d6158b80dcb65689deaecfc6a1e1e546436379defb83fa4b7bda27420c66b6f5cdb111c3f4ac85a3e0c5603e63237908ec13b89fd164308
# an unknown claim, key 9: refused, Unsealed(Claims(Unknown))
refused-unknown-claim 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05887a50178406630376431326136386339656237316538363737613831636631623265643134613462653335623630643233333535333663323735646563323561326563326209003a00010000033a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6c58405a3ea16cb63c5bb9d1fe5aea6a2048a0c606e6cd5855e1c65ade40f00c256ce7f6026f90ff1023b2e312f03b0417bbbbfe8eef27200aeeb1c8f6c974bfde9808
# a byte after the record: refused, Unsealed(Encoding(Trailing))
refused-trailing 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6c5840473f56a2dfa3b015f13a4ccda3962be9c0ec903441ed22d296c4634238d4091c7e91cae4c54adef8555e61d600f7aa88a839599279731f4258ca257b164ff70f00
# another profile's protected header (alg -8): incomplete once the profile is stated: refused, Unsealed(Profile)
refused-profile 845826a201270458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6c5840ae774b7a4bdd2d3a600560179780225f56875ec5787ece87f24d41a4ee7a33344f91642c2827d16a4cba17e3a190afb1744c6da3218bb0910c7d7ffbaa752304
# an unprotected header that is not empty ({4: kid}): refused, Unsealed(Header)
refused-unprotected 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca10458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc5885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6c5840473f56a2dfa3b015f13a4ccda3962be9c0ec903441ed22d296c4634238d4091c7e91cae4c54adef8555e61d600f7aa88a839599279731f4258ca257b164ff70f
# a statement of the owner signed with alice's key: refused, NotIssuers
refused-not-issuers 845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010007a201647573657203656361726f6c5840bf1606068bfefe57e04f8a7a473a274e57aaa248b151dada1b16ba8bc639e576030751194cd53bafde2046f5c16fda2ced018882d12687af7ec1c291a8a3d306
# a grant by alice of delete on the buckets of photos: wider than hers: refused, Authority
refused-wider 845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a058f9a60178403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356402784667726f75702f653862386262633564613933643936376439323766613039336337373063396363376462326334323137376639336535333463333739336638633437396136313a00010000073a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010002816664656c6574653a00010003a201582001e6c2299dde4cc89890f4e74b547d2add834dd9ded44ee4e43a7d20d45cca9202666275636b6574584044234f9585f5df93e4758b11bbda5790a052533f689a87dda8cff36a132e3068cf4cde1739bd714c5ddefe629ec8cf768a21b34a8ffa7923a391a327d2c84908
# a membership grant by the owner of node a, a member already: refused, Authority
refused-member-again 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623908a101a3010120062158203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c703a00010000023a000100018158201ee5e9ba42abf8914a9b7751a63c116144154986c0fbfda5772d55400c9534825840dd0f71f08ea5b734f848fb4604d4f89092f410d6e73e28ba922e32eb707e7fbe14497a2c482b66830cac328eebc2ea65252da344df433d68714278159e12f302
# a membership grant by node a of node c, under the invite that admitted node b: refused, SpentToken
refused-spent-token 845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05901d9a6017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390278403932313736663736333730613963326432353731363964373563646361393035346430373932343138333236363338666639646265316633323732343530633408a101a30101200621582066316e81e4525949423f023448bbb69ad47f2de627d8405a23ef58e6bed654303a00010000023a000100018158201ee5e9ba42abf8914a9b7751a63c116144154986c0fbfda5772d55400c9534823a0001000858f2845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05884a4017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390750a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a13a000100000d3a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f584063ead419674f4a7ce1129b6a58a6221d7015571c222eb9a8b3cf58473f99d359ea42952a0dd37aab4ddc34f7c7abe25cf979690d5d097e2488daa5d2fa41ba08584050c1cb3dfca76b2de91dde3f8d8af863104b2348c78584ccc96777cedc84e694629805a549c12c96e7d07e923633c745bceb50352f3a5a321b4b0b92ddc62104
# a taking back by bob of alice's grant to family: bob is not above it: refused, Authority
refused-not-above 845826a20132045820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256ca0589aa4017840323036303931366533393766616133633631376161633539656237653562333463376463326631366361656261366432313562626535623662656637353138633a00010000093a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010006815820d65f5176bc8942796d9b6746ce723fd61b71d5c67ed5325b8b5cd63a68ad05e858400e0b6a581e22f58677e56adbbc1b2010c73d2ac0a7b7fe15d46c4934d30a53c41edbc5e6e370432b6f0e7c70ed30827d6af3ca5e2950697b8a4b275501ac6707

# 7. Resolution: each case's set, and what each of its records is.
# the owner takes back alice's grant having seen her grant to bob, not her grant to carol
case-a-set 82018b58c3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f93050153480358f3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e13a00010007a20164757365720365616c6963655840a5f80677763ccb1e1d5b091c87390d5083c12b2b1346a0c19a365e7fb59e0aa144249efd92e27df0abaefa46f2235ec0a717c15e1845c1df73d59a8d4475440159014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406661343864353930313735666363316661396365313439643532386665633738646262663265656530336436366332316632656466643635653139303864346608a101a301012006215820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac43a00010000043a00010001815820fa48d590175fcc1fa9ce149d528fec78dbbf2eee03d66c21f2edfd65e1908d4f5840be714ec6aa11c2b94afd8afb953e96fb6487efa2d3877065df592f76c7693f2852050ffcc1128fd02a8292dcdeafb7cca5f55b73dde983ea86023d772fcc880558f1845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05883a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820fce51c4c2421ffa75ea97ed65553e967f67fdd7ee8dba138d26b0060e52337d43a00010007a20164757365720363626f625840b9a14775d4624458f55fcac4fe5a0a274f739b77619fb7bb52fe86114778b52fb274a691cf1187261c7cc5f398c2d864fddffd6cc36fa6e05d8f1d528647e40759014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406433393361383732616433346532356262646133303235353932623733323832616233303632643332303331623934633965303763353130626363326262303608a101a301012006215820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256c3a00010000043a00010001815820d393a872ad34e25bbda3025592b73282ab3062d32031b94c9e07c510bcc2bb065840001b298abaaedf1250c542eb77cfa75326ab26fbc1fde3460d702a397e5423b4ca9f04dbdb2733ac897dc80dcba9eaccdc76819d94c801a444056fdbd18b860358f3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820ccee394b84efd898afbf84b9f43b08a864de1029252fa7abdcf67b53bb9654e33a00010007a201647573657203656361726f6c58400bce0b343e84bfd1788105af59a0cb5adfc0c4e1d5b448435e3735655d0842dc602ca9dd1e8657e580bdd6ef9c1bb1ff6a24075a3eee65b0bc9bd2273b334c0c59014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406565363761653662376366623863623762653661386536666636353630626337373765623161393032656434373632326139646133633866386136336365653808a101a30101200621582026b1c72849b93ca53664ca8240643c514c471ca0a4a424e24cf2ccc80a39933e3a00010000043a00010001815820ee67ae6b7cfb8cb7be6a8e6ff6560bc777eb1a902ed47622a9da3c8f8a63cee85840140f0c9f94626816465789fb1da3f4db879c514b5a5b1d1fcfb49a4aee5f77715c7dd5171fba0d642932d317dcfe2d9d6da4c360d29c71e17dee7c753d0a340c590165845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058f7a601784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840666134386435393031373566636331666139636531343964353238666563373864626266326565653033643636633231663265646664363565313930386434663a00010000073a0001000181582078915003a030bd9ec0168b447d9fa1e40d5913b977e58f29d6cb1ff0346288163a00010002826472656164656772616e743a00010003a2015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa02666275636b6574584035a29fa058fe818237f46fdd1a679eca800eae9c35746296fa826f785302bf287dda71f0fd3c130b2da047f70132d8655228b1f9f0a8a13ec4af0e533c89890659015f845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a058f1a601784066613438643539303137356663633166613963653134396435323866656337386462626632656565303364363663323166326564666436356531393038643466027840643339336138373261643334653235626264613330323535393262373332383261623330363264333230333162393463396530376335313062636332626230363a00010000073a00010001815820886401492e043b00e01d3ba6f2a387c4c580adebd5af157db560f31d740e32fe3a000100028164726561643a00010003a2015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa02666275636b65745840982d774b7b0c190e3a8249a1f74a257b97a3e901516e1d5a31af5b906461afc4275c2d86e0873eb5d9f788f8ad5e5db6ff35c603a9a6e6f167714e85a158710e59015f845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a058f1a601784066613438643539303137356663633166613963653134396435323866656337386462626632656565303364363663323166326564666436356531393038643466027840656536376165366237636662386362376265366138653666663635363062633737376562316139303265643437363232613964613363386638613633636565383a00010000073a00010001815820024bcb90ef6cd9507041f60125db5d458e056aded152e4b64a4ea5a4ba4fb47a3a000100028164726561643a00010003a2015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa02666275636b65745840b86890970adaaa49756fced504527dc35187dfffb7b4cdd7e61332e1d87c22aaf98b4ea218ccf6050b198b96ac569f882d45512e6dc9ef6e1eb80b1eff8e510b590108845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca0589aa4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000093a00010001815820024bcb90ef6cd9507041f60125db5d458e056aded152e4b64a4ea5a4ba4fb47a3a00010006815820886401492e043b00e01d3ba6f2a387c4c580adebd5af157db560f31d740e32fe5840b03a965fe2e231247f86e746a545a7c461c9573e9e2ae4577efca45aea0e8e0e60b33ab9d100f2e405ef18b8bb273af5c22e999290478b8e7a01aabd8a9ad904
# grant: alice may read and grant the buckets of default
case-a 886401492e043b00e01d3ba6f2a387c4c580adebd5af157db560f31d740e32fe not-effective
# grant by alice: bob may read them
case-a 024bcb90ef6cd9507041f60125db5d458e056aded152e4b64a4ea5a4ba4fb47a effective
# taking back by the owner of alice's grant, on the grant to bob
case-a f37b69a64f748927baeab909eef0848189ad13f703b39acc1f6336dcc3acb5eb applied
# grant by alice: carol may read them, concurrent with the taking back
case-a c69ec7266de5bf252f3c07c0c1a2d6403bfcf0c8cd827d08195e1cebc480c830 not-effective
# the owner ends alice's key and alice ends bob's second key, neither seeing the other
case-b-set 82018a58c3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f93050153480358f3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e13a00010007a20164757365720365616c6963655840a5f80677763ccb1e1d5b091c87390d5083c12b2b1346a0c19a365e7fb59e0aa144249efd92e27df0abaefa46f2235ec0a717c15e1845c1df73d59a8d4475440158f1845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05883a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820fa48d590175fcc1fa9ce149d528fec78dbbf2eee03d66c21f2edfd65e1908d4f3a00010007a20164757365720363626f625840edb0cb2897e42f3199a8f7c9807e16c6d82cebc7adc3843b886f15ba8f766c0129752315007f966d26343652ff49fa7f588e8c2f542d49f695d4fe91684b250959013c845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058cea601784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840666134386435393031373566636331666139636531343964353238666563373864626266326565653033643636633231663265646664363565313930386434663a00010000073a0001000181582051af5cd9dc70bf074559f6bcc02e56f249189ad9a852a6ec8a32c522935d8c583a0001000281666d616e6167653a00010003a102647573657258405a7a5b052f8902037c1188c626d1a6882864f464f8f96b303bef3727c2dbca9aaac68347e7491829d28453af5d32e2b50b91d775c9948df5cec9234592526e0a59013c845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058cea601784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840353161663563643964633730626630373435353966366263633032653536663234393138396164396138353261366563386133326335323239333564386335383a00010000073a000100018158209620cbc9c479c3b4bd31a7670d6bf9623b7e9708c903f25873659f324ac0759d3a0001000281666d616e6167653a00010003a10264757365725840eb6a9938ae9a3ac1b25fe6ca4086483750c0726aaef5b14105f377d37abe8fdd2826b9e237a19689b72575bfc02102e0ef4a9e1e7a3e45e7982d3eed46babf0f59014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278403531616635636439646337306266303734353539663662636330326535366632343931383961643961383532613665633861333263353232393335643863353808a101a301012006215820b82827ed53cf93c3dcfba1aef9c3f62a52c71ee1b1117c1efc3f90c6576e89173a00010000043a000100018158205a43dcf9bbf548b6cff4f71416b77d51de157e26d25b9010e3d2ef91eabddfa05840c8a2858ce7572baa64e6991b91a312f96a88a6d1565bac53169d0d143c570facad3167d889c6e6cc8f52e3d29a4df29acc3fcd9760b60986ab37ab49013b3d0259014e845826a20132045820b82827ed53cf93c3dcfba1aef9c3f62a52c71ee1b1117c1efc3f90c6576e8917a058e0a5017840353161663563643964633730626630373435353966366263633032653536663234393138396164396138353261366563386133326335323239333564386335380278406661343864353930313735666363316661396365313439643532386665633738646262663265656530336436366332316632656466643635653139303864346608a101a30101200621582036d3ed1ddb08a5f47f4047777946d75a563fe24b5d8a58999d710842fe6400603a00010000043a0001000181582029a4794e61b956a5dd809eeb6985f4099d5dc686678342fdd4e3f2169f0daa52584026b41ea865405d2e15700256c0b79ac770bebb9df7b81b656cba9bfcf14f33d850360c4dc74beb9fe3835e5fe355039c0fc266bbf67480383560573df0364d0e59014e845826a2013204582036d3ed1ddb08a5f47f4047777946d75a563fe24b5d8a58999d710842fe640060a058e0a5017840666134386435393031373566636331666139636531343964353238666563373864626266326565653033643636633231663265646664363565313930386434660278403531616635636439646337306266303734353539663662636330326535366632343931383961643961383532613665633861333263353232393335643863353808a101a301012006215820835eb788ba0f93c594c73fd2d6684f0fde4c319e3db6e850986e27f390f420ba3a00010000043a00010001815820dabac87532e8a409c10add37b49ab1a291fff82de1a67e9086204ecc8233b42e5840b27e18eeac7e716540368271a2c451f944bcc012c886c34ba7e42b53bce62c606dbfc4af8477fa9ec2846ab8e548f7ed7915ace2444ea9c35a063970425da808590108845826a2013204582036d3ed1ddb08a5f47f4047777946d75a563fe24b5d8a58999d710842fe640060a0589aa4017840666134386435393031373566636331666139636531343964353238666563373864626266326565653033643636633231663265646664363565313930386434663a00010000093a000100018158206dcc495a17b551dbd7e74bcf5f58f209c7bf5ba0893210131bb9e47b13254c833a000100068158206dcc495a17b551dbd7e74bcf5f58f209c7bf5ba0893210131bb9e47b13254c835840539c02ac224f83d5729145595df6a50d8037186d26eaf019c2e6874058679b7ac18214393494d4bb84d7db984d88e839a99be7ccdfa79362d1649e889dc81400590108845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca0589aa4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000093a000100018158206dcc495a17b551dbd7e74bcf5f58f209c7bf5ba0893210131bb9e47b13254c833a00010006815820dabac87532e8a409c10add37b49ab1a291fff82de1a67e9086204ecc8233b42e58401c0e232540ca74acdd11f731237afc8626218b3b6e442502872f4e74fa33b4d587e55a91ad64c7e1647c0921db488f3b0d57d00078593356d96cb1f8152c510b
# grant: alice may manage users
case-b 9620cbc9c479c3b4bd31a7670d6bf9623b7e9708c903f25873659f324ac0759d effective
# grant: bob may manage users
case-b 5a43dcf9bbf548b6cff4f71416b77d51de157e26d25b9010e3d2ef91eabddfa0 effective
# binding by the owner: bob's first key
case-b 29a4794e61b956a5dd809eeb6985f4099d5dc686678342fdd4e3f2169f0daa52 effective
# binding by bob: alice's key
case-b dabac87532e8a409c10add37b49ab1a291fff82de1a67e9086204ecc8233b42e not-effective
# binding by alice: bob's second key
case-b 6dcc495a17b551dbd7e74bcf5f58f209c7bf5ba0893210131bb9e47b13254c83 effective
# taking back by the owner (rank 0) of alice's key
case-b 7d903c6a21e536749a476091b1a734912864b585387ac243650a4c8c939d9402 applied
# taking back by alice (rank 1) of bob's second key, concurrent
case-b 0c7b25d7600b7fec3af3310626828a6e8795d4876d54cc10e1ff28043de5afce not-applied
# alice and bob, of equal rank, each end the key the other signs with, unseen
case-c-set 82018a58c3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f93050153480358f3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e13a00010007a20164757365720365616c6963655840a5f80677763ccb1e1d5b091c87390d5083c12b2b1346a0c19a365e7fb59e0aa144249efd92e27df0abaefa46f2235ec0a717c15e1845c1df73d59a8d4475440158f1845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05883a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820fa48d590175fcc1fa9ce149d528fec78dbbf2eee03d66c21f2edfd65e1908d4f3a00010007a20164757365720363626f625840edb0cb2897e42f3199a8f7c9807e16c6d82cebc7adc3843b886f15ba8f766c0129752315007f966d26343652ff49fa7f588e8c2f542d49f695d4fe91684b250959013c845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058cea601784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840666134386435393031373566636331666139636531343964353238666563373864626266326565653033643636633231663265646664363565313930386434663a00010000073a0001000181582051af5cd9dc70bf074559f6bcc02e56f249189ad9a852a6ec8a32c522935d8c583a0001000281666d616e6167653a00010003a102647573657258405a7a5b052f8902037c1188c626d1a6882864f464f8f96b303bef3727c2dbca9aaac68347e7491829d28453af5d32e2b50b91d775c9948df5cec9234592526e0a59013c845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058cea601784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262027840353161663563643964633730626630373435353966366263633032653536663234393138396164396138353261366563386133326335323239333564386335383a00010000073a000100018158209620cbc9c479c3b4bd31a7670d6bf9623b7e9708c903f25873659f324ac0759d3a0001000281666d616e6167653a00010003a10264757365725840eb6a9938ae9a3ac1b25fe6ca4086483750c0726aaef5b14105f377d37abe8fdd2826b9e237a19689b72575bfc02102e0ef4a9e1e7a3e45e7982d3eed46babf0f59014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278403531616635636439646337306266303734353539663662636330326535366632343931383961643961383532613665633861333263353232393335643863353808a101a301012006215820c785e2c1ed2e4f7d8791d3944e1759af6f44f732880d16bb828253d3ccfbef4f3a00010000043a000100018158205a43dcf9bbf548b6cff4f71416b77d51de157e26d25b9010e3d2ef91eabddfa05840fde74f388b6422cc2d68f843aa7812e9d0798992ef399017a01694dc13ef93ab6d05c89cc672b94cba6036355755688d14733c73a91e9a92e66d3665be43490159014e845826a20132045820c785e2c1ed2e4f7d8791d3944e1759af6f44f732880d16bb828253d3ccfbef4fa058e0a5017840353161663563643964633730626630373435353966366263633032653536663234393138396164396138353261366563386133326335323239333564386335380278406661343864353930313735666363316661396365313439643532386665633738646262663265656530336436366332316632656466643635653139303864346608a101a301012006215820e70fc00ef143a857db0da2a52e8e24b321e36d157922dc63b9a6ccdf4752ec463a00010000043a000100018158202f4ee1cd3b477c53fc89a397b9408bb426d6c396d206a7c541fbe37e6fbfba6658400caea0725d26c94641add08efbe8a2f1a25dcb83684c9ca4b5bd87902e503edb266c307762e2cd5068696d7c655638a8d72221a91d6af5a39ff56034b6cd8d0259014e845826a20132045820e70fc00ef143a857db0da2a52e8e24b321e36d157922dc63b9a6ccdf4752ec46a058e0a5017840666134386435393031373566636331666139636531343964353238666563373864626266326565653033643636633231663265646664363565313930386434660278403531616635636439646337306266303734353539663662636330326535366632343931383961643961383532613665633861333263353232393335643863353808a101a301012006215820629eb6839a9057e2c6ea306506f01c46b583db569d850ba5786c8f4f7a50482d3a00010000043a00010001815820c264c8cf7f030f8545646237e1b60d8b9b781b6eb7a476388648accdab82eeba5840e27622e1416055ff2f942e60c6a7f6860820f362d58c62df1a4579e15831cd5d29ce299f37f1a38e582ed215bcfb09af264a4a5657b2d62ee379fda892cb040b590108845826a20132045820e70fc00ef143a857db0da2a52e8e24b321e36d157922dc63b9a6ccdf4752ec46a0589aa4017840666134386435393031373566636331666139636531343964353238666563373864626266326565653033643636633231663265646664363565313930386434663a00010000093a000100018158207d80a33846837e76ea2c4f7321e0d68faa41e258f229bed388879880723ed14e3a000100068158207d80a33846837e76ea2c4f7321e0d68faa41e258f229bed388879880723ed14e5840e942a2abea91cb11fbd6100c6c60eece9e665c5191170aadd0d25498ef7680982b45d9ff76c34d28cb21a760a6ebc238ee770a3924ed9c9faa6d50ff82ccb102590108845826a20132045820629eb6839a9057e2c6ea306506f01c46b583db569d850ba5786c8f4f7a50482da0589aa4017840353161663563643964633730626630373435353966366263633032653536663234393138396164396138353261366563386133326335323239333564386335383a00010000093a000100018158207d80a33846837e76ea2c4f7321e0d68faa41e258f229bed388879880723ed14e3a00010006815820c264c8cf7f030f8545646237e1b60d8b9b781b6eb7a476388648accdab82eeba58407145055656582f88fbaf8db9c7c1b0ffa760f873f07f3faf1d17df220629d16eaaaa9835d9803d87dc4412e7dbbc43cbd259054b6ed2676b6bfc9d3cc0de8f0b
# grant: alice may manage users
case-c 9620cbc9c479c3b4bd31a7670d6bf9623b7e9708c903f25873659f324ac0759d effective
# grant: bob may manage users
case-c 5a43dcf9bbf548b6cff4f71416b77d51de157e26d25b9010e3d2ef91eabddfa0 effective
# binding by the owner: bob's first key
case-c 2f4ee1cd3b477c53fc89a397b9408bb426d6c396d206a7c541fbe37e6fbfba66 effective
# binding by bob: alice's key
case-c c264c8cf7f030f8545646237e1b60d8b9b781b6eb7a476388648accdab82eeba not-effective
# binding by alice: bob's second key
case-c 7d80a33846837e76ea2c4f7321e0d68faa41e258f229bed388879880723ed14e not-effective
# taking back by alice (rank 1) of bob's second key
case-c e123eb0612f2414f225ce6ab51da8b68f64213fde9a52dc2378e827eb59342f9 applied
# taking back by bob (rank 1), signed with that key, of alice's key
case-c e270a5f1733883c451def3df14012bfd8733173976b6f616a4dac18d25fc8b76 applied
# one key bound to alice and to bob, unseen: it counts for neither
case-d-set 82018758c3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f93050153480358f3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e13a00010007a20164757365720365616c6963655840a5f80677763ccb1e1d5b091c87390d5083c12b2b1346a0c19a365e7fb59e0aa144249efd92e27df0abaefa46f2235ec0a717c15e1845c1df73d59a8d4475440159014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406661343864353930313735666363316661396365313439643532386665633738646262663265656530336436366332316632656466643635653139303864346608a101a301012006215820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac43a00010000043a00010001815820fa48d590175fcc1fa9ce149d528fec78dbbf2eee03d66c21f2edfd65e1908d4f5840be714ec6aa11c2b94afd8afb953e96fb6487efa2d3877065df592f76c7693f2852050ffcc1128fd02a8292dcdeafb7cca5f55b73dde983ea86023d772fcc880558f1845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05883a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820fce51c4c2421ffa75ea97ed65553e967f67fdd7ee8dba138d26b0060e52337d43a00010007a20164757365720363626f625840b9a14775d4624458f55fcac4fe5a0a274f739b77619fb7bb52fe86114778b52fb274a691cf1187261c7cc5f398c2d864fddffd6cc36fa6e05d8f1d528647e40759014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406433393361383732616433346532356262646133303235353932623733323832616233303632643332303331623934633965303763353130626363326262303608a101a301012006215820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256c3a00010000043a00010001815820d393a872ad34e25bbda3025592b73282ab3062d32031b94c9e07c510bcc2bb065840001b298abaaedf1250c542eb77cfa75326ab26fbc1fde3460d702a397e5423b4ca9f04dbdb2733ac897dc80dcba9eaccdc76819d94c801a444056fdbd18b860359014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406661343864353930313735666363316661396365313439643532386665633738646262663265656530336436366332316632656466643635653139303864346608a101a30101200621582004a43287312243b0ee2345e419c41ad92919ea14205746a6896290d760777c703a00010000043a00010001815820ccee394b84efd898afbf84b9f43b08a864de1029252fa7abdcf67b53bb9654e358407366506c9290e23ae87f11f30bb3819dafaf0771daeae5e90ad286dbd7f6fbc122536a56664b7297cfe180e69b747cfe2c8423e15fa6f343726dac706548480c59014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406433393361383732616433346532356262646133303235353932623733323832616233303632643332303331623934633965303763353130626363326262303608a101a30101200621582004a43287312243b0ee2345e419c41ad92919ea14205746a6896290d760777c703a00010000043a00010001815820ccee394b84efd898afbf84b9f43b08a864de1029252fa7abdcf67b53bb9654e35840d38fc549dca377e7d061d8510bd7513ec0ab0534608d0c3616f02d6561d574c304e86d92059087eb7bf3dc801cde3d728a89fdc1dbe547d38b39e51df1a8680d
# binding: the key to alice
case-d baab2b6ed1181d49a38d577807ecb1e5a29b26ccd1366b7efa271eb3752c300d effective
# binding: the same key to bob, concurrent
case-d d24e41a57ec100cd68f4fcbc07858d594d2fd6821cafddf6018a21efd8ad2a7a effective
case-d-line access conflict key=04a43287312243b0 principals=d393a872ad34e25b,fa48d590175fcc1f
# the name pal moved to alice and to bob, unseen: it names neither
case-e-set 82018758c3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f93050153480358f3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e13a00010007a20164757365720365616c6963655840a5f80677763ccb1e1d5b091c87390d5083c12b2b1346a0c19a365e7fb59e0aa144249efd92e27df0abaefa46f2235ec0a717c15e1845c1df73d59a8d4475440159014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406661343864353930313735666363316661396365313439643532386665633738646262663265656530336436366332316632656466643635653139303864346608a101a301012006215820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac43a00010000043a00010001815820fa48d590175fcc1fa9ce149d528fec78dbbf2eee03d66c21f2edfd65e1908d4f5840be714ec6aa11c2b94afd8afb953e96fb6487efa2d3877065df592f76c7693f2852050ffcc1128fd02a8292dcdeafb7cca5f55b73dde983ea86023d772fcc880558f1845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05883a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820fce51c4c2421ffa75ea97ed65553e967f67fdd7ee8dba138d26b0060e52337d43a00010007a20164757365720363626f625840b9a14775d4624458f55fcac4fe5a0a274f739b77619fb7bb52fe86114778b52fb274a691cf1187261c7cc5f398c2d864fddffd6cc36fa6e05d8f1d528647e40759014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406433393361383732616433346532356262646133303235353932623733323832616233303632643332303331623934633965303763353130626363326262303608a101a301012006215820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256c3a00010000043a00010001815820d393a872ad34e25bbda3025592b73282ab3062d32031b94c9e07c510bcc2bb065840001b298abaaedf1250c542eb77cfa75326ab26fbc1fde3460d702a397e5423b4ca9f04dbdb2733ac897dc80dcba9eaccdc76819d94c801a444056fdbd18b8603590114845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058a6a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000053a00010001815820ccee394b84efd898afbf84b9f43b08a864de1029252fa7abdcf67b53bb9654e33a00010007a3016475736572036370616c045820d393a872ad34e25bbda3025592b73282ab3062d32031b94c9e07c510bcc2bb065840bc1dd3ce6e11225c449a8623634453fb76063d1ef3148269258bc793ed8692e08c8d098fab9b82c9af126d6a92cbf7e924294248a772cad69fb877feaa33470e590114845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058a6a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000053a00010001815820ccee394b84efd898afbf84b9f43b08a864de1029252fa7abdcf67b53bb9654e33a00010007a3016475736572036370616c045820fa48d590175fcc1fa9ce149d528fec78dbbf2eee03d66c21f2edfd65e1908d4f58401d6a3ed3f4532dd2563cc12f46594fb5f4cead9e6cceb07738d36e5101ee84c31b73aae1317737c339f888c7d03874db8efe57c4457116c069623c07a17dea0a
# name: pal to alice
case-e ecf8a5c6ebecd48b1b7a257d4d24c2baa747552a89019881f751af3cec7c2389 effective
# name: pal to bob, concurrent
case-e 940134411290c68b9fbb1cf55525514d7e801ddfe37ab4ac4b108b6f89c07c44 effective
case-e-line access conflict name=-/user/pal things=d393a872ad34e25b,fa48d590175fcc1f
# one sealing key stated by alice and by bob, unseen: it is used for neither
case-f-set 82018758c3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f93050153480358f3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05885a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e13a00010007a20164757365720365616c6963655840a5f80677763ccb1e1d5b091c87390d5083c12b2b1346a0c19a365e7fb59e0aa144249efd92e27df0abaefa46f2235ec0a717c15e1845c1df73d59a8d4475440159014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406661343864353930313735666363316661396365313439643532386665633738646262663265656530336436366332316632656466643635653139303864346608a101a301012006215820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac43a00010000043a00010001815820fa48d590175fcc1fa9ce149d528fec78dbbf2eee03d66c21f2edfd65e1908d4f5840be714ec6aa11c2b94afd8afb953e96fb6487efa2d3877065df592f76c7693f2852050ffcc1128fd02a8292dcdeafb7cca5f55b73dde983ea86023d772fcc880558f1845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05883a4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820fce51c4c2421ffa75ea97ed65553e967f67fdd7ee8dba138d26b0060e52337d43a00010007a20164757365720363626f625840b9a14775d4624458f55fcac4fe5a0a274f739b77619fb7bb52fe86114778b52fb274a691cf1187261c7cc5f398c2d864fddffd6cc36fa6e05d8f1d528647e40759014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406433393361383732616433346532356262646133303235353932623733323832616233303632643332303331623934633965303763353130626363326262303608a101a301012006215820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256c3a00010000043a00010001815820d393a872ad34e25bbda3025592b73282ab3062d32031b94c9e07c510bcc2bb065840001b298abaaedf1250c542eb77cfa75326ab26fbc1fde3460d702a397e5423b4ca9f04dbdb2733ac897dc80dcba9eaccdc76819d94c801a444056fdbd18b860359010b845826a20132045820ecc1b58727f3f12b3194881a9ecb9de0b28ce7b207230d8e930fe1bce75e256ca0589da40178406433393361383732616433346532356262646133303235353932623733323832616233303632643332303331623934633965303763353130626363326262303608a101a3010120042158205e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e3a000100000a3a00010001815820ccee394b84efd898afbf84b9f43b08a864de1029252fa7abdcf67b53bb9654e3584020369f48241fa4058d1bcb33ce85180367f0d407e4094c5be431a0a0990a9a6188bbe6de7b93b25f390245522898c1ca9d4f2a515693799ac229eaa0ac52bf0759010b845826a20132045820d5bf4a3fcce717b0388bcc2749ebc148ad9969b23f45ee1b605fd58778576ac4a0589da40178406661343864353930313735666363316661396365313439643532386665633738646262663265656530336436366332316632656466643635653139303864346608a101a3010120042158205e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e3a000100000a3a00010001815820ccee394b84efd898afbf84b9f43b08a864de1029252fa7abdcf67b53bb9654e358401be7797db1a402c14a91d0ba5bf970a680929be3679c810f61a9c955bbc53177c0cd289571f0516f13cb3b4b0812fdbff7926f9db2b2aa3fbb2ee686fc00e90a
# sealing key: alice's
case-f b495f385500ffce7254e57a86605e8173947e215b6358f3b4bc9f208c226ef27 effective
# sealing key: the same key, bob's, concurrent
case-f 49f6b4191bb745df584723652b8d9af9e4e082c28901c218eaf89db474091a0c effective
case-f-line access conflict sealing=5e5e5e5e5e5e5e5e principals=d393a872ad34e25b,fa48d590175fcc1f
# the owner admits box x and takes it back; node a admits x's key, seeing neither
case-g-set 82018558c3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f93050153480359014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623908a101a3010120062158203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c703a00010000023a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158405a36958889f3cefabdc8a0241864f29ed17210b037aaf90cbc045ff4c1b8f8a04327f89172151291c48f28b0f3629cf111f7fcb7cdbd32f3caa63a4d698aa202590248845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05901d9a6017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390278403538303862363662626138333935386538353666643464376430633566316334653066363534613432346463303033313731393436333034376636346636316508a101a30101200621582022da9102cacc803322d09efa8b5022c0de8246ef905cf6c4a7c4a8a81f90d6c63a00010000023a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f3a0001000858f2845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05884a4017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390750e0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e03a000100000d3a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f5840277baaeeca67da8ded4641b54c0d1b6c1d1a766a02e3f120ba1c9345e5589ada0fd5ddf3c18ad341df68205b777733bbb9e16d157d2e7526530d9d85a5aa3f0c58409c521e983c7eb3f32a14e57e28ee594edbef852aec2b3b263edd416180655bc59190bd8bf22a89ac791b5a777bc89a2e2166acbc55e4646b0701482aff708b0559014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278403538303862363662626138333935386538353666643464376430633566316334653066363534613432346463303033313731393436333034376636346636316508a101a30101200621582022da9102cacc803322d09efa8b5022c0de8246ef905cf6c4a7c4a8a81f90d6c63a00010000023a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f5840baca15a4c4894a3176fa647ebd2a8a09a05de4947c66295c859c019c3a888f107c242ddbabf21d153930325873e50fb9af87f1d70d9021e7e4c76b65d03a1e0d590108845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca0589aa4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000093a00010001815820b60b40b72ad052758c4e515594e5c25200e1f96fb8743a4691e319ab8b85f5273a00010006815820b60b40b72ad052758c4e515594e5c25200e1f96fb8743a4691e319ab8b85f5275840612b86d4e8d63c25d963f75368a86d5b941a8f9b2a148832653a07c84454ec02b3c7fddf08e06546b3bdcc4ab7f2c3435452eef17b514f6ce1199e645d501f08
# membership grant by the owner: node a
case-g e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f effective
# membership grant by the owner: box x
case-g b60b40b72ad052758c4e515594e5c25200e1f96fb8743a4691e319ab8b85f527 not-effective
# taking back by the owner of box x's membership
case-g 6c21fc896458994f8d778b5696d49eb81290612f6c34c4500dc70cb94535a996 applied
# membership grant by node a: box x's key again, concurrent: its key is ended
case-g 8e9e62aad04b116f6bf8a7274b1cd2287a05517c62aef86af9e501f757252087 not-effective
# the owner admits box x's key again, the taking back in its past: refused, EndedKey
case-g-refused 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca0590102a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278403538303862363662626138333935386538353666643464376430633566316334653066363534613432346463303033313731393436333034376636346636316508a101a30101200621582022da9102cacc803322d09efa8b5022c0de8246ef905cf6c4a7c4a8a81f90d6c63a00010000023a000100018258206c21fc896458994f8d778b5696d49eb81290612f6c34c4500dc70cb94535a99658208e9e62aad04b116f6bf8a7274b1cd2287a05517c62aef86af9e501f75725208758409060e47491288d04e8594aad3a81b59c52299e9f53a2f049080ac1494753ca6033957301b9f8a1fd059d10d7c78803b9893a3b3b7a9263dd20693f89a3f09d07
# the owner admits node a, node a admits node b, node a takes back its own membership
case-h-set 82018458c3845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f93050153480359014e845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623908a101a3010120062158203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c703a00010000023a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158405a36958889f3cefabdc8a0241864f29ed17210b037aaf90cbc045ff4c1b8f8a04327f89172151291c48f28b0f3629cf111f7fcb7cdbd32f3caa63a4d698aa202590248845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05901d9a6017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390278403438396232316162386336316532396663323366303939313237393035666163383331393534633438333964623537383866653132333564333437663539613108a101a301012006215820abd4254c3a965c2ce60309d67ae644f8b23ec376b69f91d61bdcd689da5e55123a00010000023a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f3a0001000858f2845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a05884a4017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390750e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e13a000100000d3a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f584046e857d52355d92f6b974e3b448e7f162bcef3ee475c3e36591c51a10cd148d39c3040992d9aedc8c2a12fa7265d9b7a9899bba8393d1b9291fcc318dfd57104584099cbdbf0e62b43fd7e89ca74f377db3bcc9d55508849488eeca34e43eebe533f6f96927cd62f088dcce462c759815e160c6f607feda430f57826b389f1079c03590108845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a0589aa4017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762393a00010000093a0001000181582055139b0653871789271573715c00ac2fd97e895e4efb67a27e39f6e1b82cc8233a00010006815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f58407ac548932d3b8125431c321264b0413b6e18c0f543a458788061a02c1cfc7f29c17f4245b14dcd0f9648bbb351b5253d3482fb1009847f28357d009ff11afb04
# membership grant by the owner: node a
case-h e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f not-effective
# membership grant by node a: node b, seen by its leaving
case-h 55139b0653871789271573715c00ac2fd97e895e4efb67a27e39f6e1b82cc823 effective
# taking back by node a of its own membership, signed by its key
case-h 74a877b43b34925d8a1f0fbc91fae0f254a095d298b5c12e973e35384db65319 applied
# node b takes back node a's membership, which the owner issued: refused, Authority (nobody leaves for another)
case-h-refused 845826a20132045820abd4254c3a965c2ce60309d67ae644f8b23ec376b69f91d61bdcd689da5e5512a0589aa4017840343839623231616238633631653239666332336630393931323739303566616338333139353463343833396462353738386665313233356433343766353961313a00010000093a0001000181582074a877b43b34925d8a1f0fbc91fae0f254a095d298b5c12e973e35384db653193a00010006815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f584096074e72f0fe02b9eb21d640add049abcc9074e61f2e9d36f6326deb086bac4603b65e582c7a8e82ab42b4a4319e421b2fa683522e1f8f3adc78b20170df5600

# 8. RFC 9591, Appendix E.1: FROST(Ed25519, SHA-512)'s group key, message, signature.
frost-key 15d21ccd7ee42959562fc8aa63224c8851fb3ec85a3faf66040d380fb9738673
frost-message 74657374
frost-signature 36282629c383bb820a88b71cae937d41f2f2adfcc3d02e55507e2fb9e2dd3cbebd9d2b0844e49ae0f3fa935161e1419aab7b47d21a37ebeae1f17d4987b3160b
frost-verified yes

# 9. The texts (decision 0081): node a's invite, and the owner's admission of node a, the seed and its membership grant.
invite-text BRAMBLE-INVITE:HXG3CVU6NIY2EDMG2P6DZ5UVHAT6AK6ONRI7EWPD6V5UI7F3M7QYIWBGUIATEBCYEAYGQUQMWFR5LNTGIPOF5BKYPFWC6KXPXLDYKI3COCZQEAHX36OHBICYQSSAC6CAMVTGINZQMUZGMNLGGUZGKYZUMUZDOZJWMQ3TGMJWGFTGMZLFMJRDENZYGU4DMMDCHA2DAYLDGY4GIOBWHFRDOMBTG5TDSYLDMI3WEOIHKCQ2DINBUGQ2DINBUGQ2DINBUGQTUAABAAAA2OQAAEAADAKYEDRBOZGJBSVDBBZIMKR4NUE5B237DTBJTAD4NK564HWCBSZP74YC6WCAMPVNIGLHJ5FHZYISTNVFRJRCDVYBKVY4EIXLTKFTZ5MEOP4Z2NM6UQUVFIG5G6VLJXODJ56HVPRFZ6LZNEGV2CL6ESENVJOS7JA3UCA
admission-text BRAMBLE-ADMISSION:AABABQ4ELATKEAJSARMCAC7O6WU6M6PGUPQTJ7RHQN576MWHZNPV2RHKBG6LBZKCXLLKJQGMUBMFLIYHLAQLTARZFXC7NF2YTAL4QYKROBRVJVPWIUFQUJJPP6AAKOB5WITAENAIUEA2GAIBEADCCWBABPXPLKPGPHTKHYJU7YTYG677GLD4WX25ITVATPFQ4VBLVVVEYDGDUAABAAAACWCA5V7R7OF7P5XK56QMH25J6DC3SV6TTME5KOZEMBSE64XQANZYZWKX3GG6EL7BYJVMTKHTQ7PVHW4WMHSJSMTFCATZBO6J7EYFAFJUQAYBJ2CFQJVCAEZAIWBABPXPLKPGPHTKHYJU7YTYG677GLD4WX25ITVATPFQ4VBLVVVEYDGKAWHAUUAXQQDGGA3WIMJSME3DQYZZMVRDOMLFHA3DON3BHAYWGZRRMIZGKZBRGRQTIYTFGM2WENRQMQZDGMZVGUZTMYZSG42WIZLDGI2WCMTFMMZGEATYIBSWMZBXGBSTEZRVMY2TEZLDGRSTEN3FGZSDOMZRGYYWMZTFMVRGEMRXHA2TQNRQMI4DIMDBMM3DQZBYGY4WENZQGM3WMOLBMNRDOYRZBCQQDIYBAEQAMIKYEAYGQUQMWFR5LNTGIPOF5BKYPFWC6KXPXLDYKI3COCZQEAHX36OHAOQAAEAAAAR2AAAQAAMBLAQD3TNRK2PGUMNCBWDNH7B462KTQJ7AFPHGYUPSLHR7K62EPS5WPYKYIBNDNFMIRHZ456V5ZCQCIGDE6KPNC4QQWA32V6IMXQCF75GBXD4KAQZH7CIXEFISSHCI6KFQ6NRJZ4IR676LPTN5GLZ4VJR2JVUYVIQC

# 10. A join's refusal (decision 0081): each byte gossip's `refused` carries, its word.
join-1 spent-token
join-2 authority
join-3 other-mesh
join-4 not-a-member
join-5 ended-key
join-6 other
```

## 10. The old membership's bytes, and the envelope not chosen

### What of the old grants (question 7, its second half; question 24)

The grants of membership version 2 (`docs/protocol.md`, "The old release's stored blob") were
hand-written bytes: a rooted seed of 132 bytes, owner adds, adds with invites, a grant set file,
gossip's version 2. The mesh id is the rooted seed's id, so a new seed format is a **new mesh id**
for the same owner key. Two ways:

| | A reader for the old grant sets beside the new records | New bytes only |
|---|---|---|
| What the core holds | two decoders and two id schemes for the same statements: old grants are read as seeds and membership grants, their ids kept, and new records may name them as parents | one encoding, one id scheme |
| The mesh id | kept: today's meshes go on | changes: every rooted mesh gets a new id, derived from the same owner key |
| Cost | a second codec in the one crate where access is decided, kept until every old mesh is gone, with laws for the mix (an old grant as a parent of a new record; ids of two forms in one digest) | nothing carried: the previews' meshes start again |
| Who gains | a person with a preview mesh | every reader of the core |

**Taken: new bytes only** (question 24). The core is the one place access is decided; a second
codec there, for meshes that exist only as previews, is the kind of second copy the seam forbids.
How a mesh crosses is decision 0081's (accepted 2026-12-14), section 4, built in its slice 4c
(`brambled ctl <dir> cross`, `Core::awaiting`, `bramble_gossip::crossing`):

- A box of the new release waits on its old grant set, a member of nothing, saying in words that
  its mesh is of the older form and what to type; it writes nothing over the old files, so a
  rollback finds them as they were.
- On one box the owner types `brambled ctl <dir> cross <owner key file>`: the tool signs, in the new
  bytes, the seed (the same owner key and mesh nonce, a new mesh id) and a membership grant for each
  member of the old grant set (`--leave-out` for a box lost or stolen). Every other box of the new
  release follows by itself: it reads its old seed's owner key, takes only the seed of that key,
  and is given the membership closure by a crossed box. A box no old grant set counts, or one left
  out, is entered as decision 0064 enters one (`ctl enter`), and so is every box of a claimed mesh,
  which has no owner key to trust.
- **Nothing the owner put is lost**: objects, the shared map, desired state, secrets and leases are
  bound to names, hashes and node keys, not to the mesh id, and are kept. What changes is the app
  network's prefix and subnets, and a front's address; replicas start again. (This section assumed
  before that the site and the apps would be put again; decision 0081 checked it in the tree.)
- The page's tabs cross at their next load: a tab's mesh is a function of its owner key, made with
  the core's makers in the page's own component.

### The envelope not chosen (question 9)

Section 2 is the only part that changes under another answer to question 9.

- **B, JWS (RFC 7515) compact serialisation**, with `alg` `Ed25519` (RFC 9864) and JWT's claim
  names. Gains: the form every OAuth tool and provider speaks, and the tree already writes one
  (decision 0078's assertion). Costs: a JSON parser and writer in `no_std`, base64url, and no one
  encoding per value unless JCS (RFC 8785) is required and checked at decode; nested records are
  base64 inside base64; a record is about a third larger. The id would be the hash of the JWS
  Signing Input (RFC 7515 §5.1), which, carried untouched, still meets "signatures cover the
  exact bytes carried".
- **C, the tree's own hand-written bytes**, as membership version 2's were (`docs/protocol.md`): fixed
  fields, a version byte, length prefixes, domain-prefixed signatures. Gains: nothing new to write,
  the smallest records, the old grants readable as they were (so the mesh id could be kept).
  Costs: a layout of our own for every kind, which a stranger reads only from this document; no
  standard's tools can show one.

**JWT stays wherever an outside party demands it.** A box's assertion to a provider's token
endpoint is a JWT (RFC 7523, decision 0078), whatever question 9's answer; it is delivery's
([delivery.md](delivery.md)), never a record of the mesh.
