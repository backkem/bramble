# Seams for later

Status: settled as reservations. None of these is designed or built. For each: what it is, why it
is not now, and the seam the present design leaves, so that adding it later changes no record
already written and no enforcement point's shape. What is reserved is listed again at the end
(section 7), with where each reservation lives.

The rule for every reservation: until the rung that builds it, a decoder refuses it as it refuses
anything unlisted, and it is never given another meaning.

## 1. A root credential that no one place holds whole

**What.** The owner key's secret split among the owner's devices, so that any `t` of `n` of them
sign together and no one device, lost or stolen, holds the root. FROST (RFC 9591) is such a scheme.

**Why not now.** Rung W5 first gives each of the owner's devices a credential of its own, which
keeps the root key off every device in daily use (question 18). A threshold adds a signing
exchange between devices (two rounds, RFC 9591 §5) that needs them to reach each other, for the
few records only the root signs.

**What was read.** RFC 9591, which is the CFRG's and, by its own §1, "not an IETF product and is
not a standard".

- §1: the Ed25519 and Ed448 ciphersuites "can be used to produce signatures that are compatible
  with ... Ed25519 and Ed448 as specified in [RFC8032], i.e., the signatures can be verified with
  a verifier that is compliant with [RFC8032]". The signatures are not deterministic.
- §6.1, FROST(Ed25519, SHA-512): the group is edwards25519, and H2(m) is SHA-512(m) reduced mod
  L: "Normally, H2 would also include a domain separator; however, for compatibility with
  [RFC8032], it is omitted." With §4.6's challenge,
  H2(R ‖ PK ‖ msg), it is RFC 8032 §5.1.6's `k = SHA512(dom2(F, C) ‖ R ‖ A ‖ PH(M))` for pure
  Ed25519, whose `dom2` is empty and `PH` the identity. Verification is RFC 8032 §5.1.7 with the
  cofactored equation `[8][z]B = [8]R + [8][c]PK`.
- §6.1's DeserializeElement refuses the identity and any point outside the prime-order subgroup,
  and SerializeScalar writes a scalar below L.
- Appendix C's `trusted_dealer_keygen` takes the group secret as an input, which a dealer then
  shares.

**What follows, derived and not yet tested.** The core verifies strictly and without the cofactor
(`docs/protocol.md`, "Signature verification": `s` below L, `R` canonical and not of small order,
the key not of small order, `[s]B − [k]A` encoding to `R`). An honestly aggregated FROST signature
meets each: `z` is a scalar below L, `R` and the group key are points of the prime-order subgroup,
so the equation holds exactly, without the cofactor. So a record signed by a threshold owner key
is the same bytes as one signed by a single owner key: the same `kid` (the group public key), the
same envelope, the same verifier. Only how the owner's tool signs changes. And since the dealer
takes the secret as an input, an existing owner key can be shared out (its RFC 8032 §5.1.5
scalar, reduced mod L, gives the same public key), so a mesh keeps its id. W1 adds a golden
vector to check the first claim: RFC 9591 Appendix E.1's group key, message and signature, which
the core's verifier must accept.

**What the design keeps true, so that this stays open:**

1. **Signing is one seam.** The core and every record maker take a signer that is given bytes and
   returns a signature (`Sign`, [hook.md](hook.md), section 1); no secret key is passed to them.
   A threshold signer is a signer whose call takes two rounds among devices.
2. **Nothing depends on a signature's bytes being reproducible.** A record's id is the hash of its
   `ToBeSigned`, not of its signature ([records.md](records.md), section 2), so two signings of
   one statement are one record, and a seed's id, and so the mesh id, does not change with who
   signed it.
3. **Nothing is derived from the owner secret that a threshold could not make.** Today's
   derivations (`bramble-owner`, and the page's copy in `web/src/owner.ts`):

   | Derived | From | Under a threshold |
   |---|---|---|
   | the owner key | the secret (RFC 8032 §5.1.5) | the group key; no secret exists whole |
   | the mesh nonce, the rooted seed, the mesh id | the public owner key | unchanged |
   | an admission, an owner's request (`BRAMBLE1-ED25519`, decision 0072) | a signature | through the seam; daily requests are better signed by a device's own credential (W5) than by two rounds each |
   | the **signaller root** (`HKDF(secret, "signaller root")`, decision 0064) | the secret | **cannot be made**: it becomes a secret of its own, drawn at random once and sealed to the owner's devices (a sealed value, [delivery.md](delivery.md), section 4); the tabs' rooms change once |
   | the owner secret from a **passkey's PRF** output | the passkey | a passkey gives a share, or better a device credential (W5), never the whole secret |
   | a principal's **sealing key** from its credential's secret ([delivery.md](delivery.md), section 4) | the secret | a sealing key drawn at random and stated in the same record (kind 10), which delivery.md already allows |

**A node's key, and a user's.** A node is one box, so a threshold means nothing for it; a key in
hardware (a TPM, a phone's keystore) does, and needs the same two things: the core given a signer
(hook.md), and a sealing key that is not derived from a secret it cannot read. The link proof
(`docs/protocol.md`, "Links") signs in the transport, outside the core; its crate takes a signer
when such a key comes (rung R5). A user's credential is one per device (W5) and, at a front, a
passkey's (W9), which signs a WebAuthn assertion, never raw bytes: that is W9's form, and the
signer seam does not reach it.

## 2. Another algorithm, or another kind of key

**What is fixed.** Profile 1 ([records.md](records.md), section 2): one protected header, exactly
`a2 01 32 04 58 20 <32>` (Ed25519, its public key as `kid`); one form of key to verify (COSE_Key
OKP Ed25519) and one to seal to (X25519); one HPKE suite (delivery.md); SHA-256. A decoder
compares a header with that one byte string.

**The path.** A second algorithm (a post-quantum signature, once COSE registers one) is a
profile 2: its own exact protected header or headers, its key form, its `kid` rule (the key
itself, or its SHA-256 if the key is large), and the external data's text
`"bramble-access record v2"`. A profile lists closed byte strings, so a header names one
algorithm and one profile, and nothing negotiates. Profile 1 records stay valid as they are; no
record is signed again, and the core keeps profile 1's verifier while the set holds one. A box
that does not know profile 2 refuses its records and is incomplete (records.md, section 5), so
boxes are upgraded before the first profile 2 record is made, and the owner then states profile 2
(a statement of kind `profile`, `v2`). Only that statement makes a box incomplete for profile 2:
before it, a record of it is refused and not kept, so that no one who can send bytes to a box,
member or not, makes it incomplete with a record of a profile no one uses. The cost: one record
before the first of profile 2, which must follow it (a record that comes first is refused, and
gossip offers it again). A sealed value's `info` text
(`"bramble-access seal v1"`) moves the same way for another HPKE suite.

**What it does not reach.** The owner key is the seed's, and cannot be taken back (question 18):
a root of another algorithm is a new mesh, unless the old root binds the new one as a credential
of the owner (which profile 2 allows) and is kept unused.

## 3. Encryption at rest

**What.** A box's state and objects encrypted on its disks, so that a disk taken without its box
reveals nothing (model.md, section 9, and secrets.md, section 5, say what is not promised now).

**Why not now.** Under trusted nodes (question 1) a box's disk is its own. The hard part is where
the key comes from at a start, which no present rung has (below).

**The seam in storage.** The node reaches its disks only through its own contracts,
`bramble:node/state` and `bramble:node/objects` (`wit/node.wit`), served by `bramble-disk`
(decision 0053), composed in front of the node over a disk that stores files by name
(`wasi:keyvalue/store`, `wasmnet:keyvalue-ext/ordered`). A sealing component composed between
`bramble-disk` and the disk (files in, files out), or between the node and `bramble-disk` (values
in, values out), is a change of the composition and none of the node's. Reserved in the formats:

- `bramble-disk`'s state files are `magic | version | body | SHA-256`, version 1; **version 2 is
  kept for a sealed body**.
- An object's file is its bytes, named by their SHA-256; **a sealed object is a file of another
  form under a name of another form**, so that a plain object's name and bytes never change
  meaning. (Named by the plaintext's hash, a sealed disk would show which objects it holds to
  anyone who knows an object's hash; the name a sealed object takes is not decided.)

**The seam in the model.** A key for a box's disks is a **secret** (records.md's statement of
kind `secret`), in scope `system`; who may `read` it, or be handed it at a start, is a grant; and
an answer's terms are how a point is told to seal or open. Reserved: the term **`seal`**, a
secret's id, as key 4 of a grant's terms (records.md, section 4, "Reserved, not built") and as a
field of `Terms` ([hook.md](hook.md), section 1): what a point writes under that grant it seals
under that secret's value, and what it reads it opens.

**Deliberately not decided.** Where a box's key comes from at its start: the box's records are on
the sealed disk, so not from the record set alone; a platform's keystore, the owner's device
unlocking the box, or its peers sending it sealed to its node's sealing key are each possible and
each has a cost. The cipher and its framing (chunks, for ranged reads of an object). Whether the
shared map is sealed. How a key is changed.

**One seam, three uses.** Question 1's other answer (what a box holds sealed to the principals
that may read it) and the households ladder's H2 (a copy sealed before it leaves for a second
home) want the same three parts: a `seal` term on a bucket's grants, the sealed object form, and
the bucket's key as a secret sealed to whoever may open it. Encryption at rest is the first of
the three to use them, with one key per box; the others use one key per bucket.

## 4. A box that is not trusted

**What.** A member box that holds only what is sealed (a friend's machine, a rented one): question
1's other answer for one box. **Why not now**: trusted nodes. **Reserved**: key 10 of a
membership grant's conditions (records.md, section 4, "Reserved, not built"), for "this member is
not trusted"; what it means for G1 to G3, for placement and for sealing is not designed. Such a
box needs section 3's sealed forms for what it holds, and is never a recipient of a sealed value.

## 5. A second owner

**What.** Two people who own one mesh equally. **Not reserved**, on purpose: a seed of two owner
keys would be a new seed form and a new mesh id, and both needs are met without one. A second
person given every action with `grant` on the mesh, by a grant, holds what the owner holds but
may be taken back by the owner; two equal holders of the root are a threshold owner key
(section 1), 2 of 2 or more.

## 6. The ordinary things of a home NAS

Later, Bramble serves what a home NAS does: SMB shares (virtual, over the store; perhaps a
filesystem shared among apps) and simple video streaming (no transcoding), all under the same
model. Nothing of it is designed here. What it will ask of the model, and whether the present
documents carry it:

### 6.1 A protocol that proves who asks in its own way

What was read: [MS-SMB2] §3.3.5.5 ("Receiving an SMB2 SESSION_SETUP Request") and §3.3.5.5.3
("Handling GSS-API Authentication"); [MS-NLMP] §3.3.2 ("NTLM v2 Authentication"). Not read, and
cited only as those sections cite them: [MS-SPNG], [MS-KILE] §3.1.1.2, [MS-NLMP] §3.1.5.1.

- An SMB 2 and 3 server authenticates a session by GSS-API: it passes the client's token to
  `GSS_Accept_sec_context` (RFC 2743) until the exchange ends, and takes the user's name from
  `GSS_Inquire_context`'s `src_name`. A session may be **anonymous** (`anon_state`) or a
  **guest** (a guest user of the implementation's). The session key comes from the mechanism
  (NTLM's `ExportedSessionKey`, or Kerberos'), and SMB 3 derives its signing and encryption keys
  from it. The session's expiry is the GSS subsystem's, "infinity" if it gives none.
- NTLMv2's response is keyed by `NTOWFv2 = HMAC_MD5(MD4(UNICODE(Passwd)),
  UNICODE(Uppercase(User) ‖ UserDom))`, and a server whose accounts are its own "calculates the
  expected ... value of the response using the NTOWF ... stored locally". So a box that verifies
  NTLMv2 holds the MD4 of each user's password: a value that answers any challenge as that user.
  Kerberos needs a key distribution centre holding each user's long-term key, which a home does
  not run.

What must hold, and does:

- The SMB server is a point with an **adapter**: it finds the exchange's messages and hands them
  to the core as evidence, and verifies nothing. The core runs NTLMv2's check, and an answer gives
  the point the session key it needs, in a term added then (`Terms` is `#[non_exhaustive]`).
- A **credential binding** names a credential that is no key. records.md's binding carries a
  COSE_Key in `cnf`, which leaves no room for it, so claim −65550, `verifier` (`[type word, secret
  id]`, in place of `cnf`), is **reserved now** (records.md, section 4, "Reserved, not built").
  model.md, section 2, now says a credential's verifying part may be "the secret that holds the
  value" (it said "public part", which would have forbidden it).
- The NTOWF value is a **secret** under the model, which the core of every box that serves SMB
  reads. Under trusted nodes that means plainly: every such box holds a password-equivalent for
  every SMB user, and a box stolen gives the thief those users' SMB access and their passwords'
  MD4 to attack offline. That is the cost of a protocol that verifies by a shared value; a user
  who does not want it uses no SMB password.
- Guest and anonymous sessions are `anyone`, and grants say what `anyone` may do there.

### 6.2 A client that can only open a URL

A television or a media player fetching a video signs nothing. Today the store refuses a
presigned URL (`501 NotImplemented`, `docs/protocol.md`, "Store interface"). What must hold: a
link carries its own narrow grant, as an adapter. **Reserved now**: the adapter `url-grant`, 6
([adapters.md](adapters.md)), whose evidence is a delegation (records.md, kind 8) carried in the
URL's query; and the `may_act` text `holder` (records.md, "Reserved, not built"), a delegation any
holder of its bytes may use. Its issuer is a user who may read the object; its target one object,
its action `read`, its end minutes away.

**Open, and the same wall as W9's.** Such a URL is a bearer token. Question 26's answer takes one
only over TLS or from inside the box; a player on a home LAN fetches over plain HTTP, and anyone
on that LAN who sees the request can use the URL until it ends. Narrowness bounds what it gives,
not who. A `.local` name has no certificate a television trusts, which is W9's question for a
browser too. Whether a link is taken over plain HTTP on the LAN, as an exception the owner states
per link or not at all, is decided when it is built, with what W9 finds.

### 6.3 A part of a storage resource

**Already carried.** A target's subresource ending in `/` matches every subresource under it
(records.md, section 3, "A target"; model.md, section 6): "the bucket `home`, the objects under
`alice/`" is a target today, per user. It compares a path inside one resource at a separator, and
is not the prefix of a name that model.md, section 3, forbids. The SMB point maps its paths
(case and `\`) to object keys before it asks; the core compares bytes.

### 6.4 One storage resource, several services

**Already carried**: a bucket is a resource of a scope, and several services may hold grants on
it apart from any one app (rung B1 states buckets). **Reserved now**: the system kind word
`share` (records.md, "Reserved, not built"), for a part of a bucket published under a name for a
protocol, if a share must be a resource of its own rather than a target. A share's name on a LAN
is advertised as a box's names are (not an enforcement point, model.md, section 9); a share
listing inside a session is one, `discover` on each share.

### 6.5 Answers that last

An open file, a session or a stream of two hours is one yes carried out for a long time.
[hook.md](hook.md), section 1, said it for a programmed table only; it now says it for any
operation that lasts (**said now**): the answer is valid `Until` a time the core chooses, no later
than the earliest end of what it rests on and soon enough that a taking back is felt within a
bound W2 measures; at that time the point asks again and, on a no, ends the operation. An SMB
point sets a session's expiry no later than that time, and a stream asks again at it.

### 6.6 The points they would be

- **An SMB server**: a system component on the fabric, a device, at layer 4 for its sessions
  (TCP 445) and a layer 7 of its own for each operation; it asks at a session's setup and at each
  tree connect and open (`read`, `write`, `delete` on a bucket's subresource). A row of
  [enforcement.md](enforcement.md), section 4, at layer 7.
- **Ranged reads of an object** (a video): the store interface's `GET` with a range, at layer 7,
  the same ask as a whole read, carried out over time under section 6.5.
- **A stream from an app**: layer 7 in, through the layer 7 router, as any visit.

## 7. What is reserved, and where

| Reservation | Lives in | For |
|---|---|---|
| a signer, never a secret, for the core and the record makers | hook.md, section 1 (`Sign`) | section 1 |
| a sealing key not derived from a credential's secret | delivery.md, section 4 | section 1 |
| a FROST(Ed25519, SHA-512) signature as a golden vector | records.md, section 9 (W1 adds it) | section 1 |
| profiles, numbered; a box incomplete on a profile it does not know | records.md, sections 2 and 5 | section 2 |
| version 2 of `bramble-disk`'s state files; a sealed object's own file form | this document (`bramble-disk`'s docs when built) | section 3 |
| the term `seal` | records.md, section 4 (grant terms key 4); hook.md, section 1 (`Terms`) | sections 3 and 4, H2 |
| key 10 of a membership grant's conditions | records.md, section 4 | section 4 |
| claim −65550, `verifier` | records.md, section 4 | section 6.1 |
| the adapter `url-grant` (6); the `may_act` text `holder` | adapters.md; records.md, section 4 | section 6.2 |
| the system kind word `share` | records.md, section 4 | section 6.4 |
| a yes over time asked again at its `Until` | hook.md, section 1 | section 6.5 |
