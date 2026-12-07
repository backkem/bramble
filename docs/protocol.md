# Protocol

Message formats and rules, kept current with the code. Words are as in `docs/glossary.md`.

## Membership

Implemented by `crates/bramble-membership`. This section is exact enough to implement from;
the golden vectors in `crates/bramble-membership/tests/vectors/` are the check.

### Conventions

- Integers are unsigned, fixed-width and big-endian: `u8`, `u16`, `u32`. Nothing depends on
  the platform's word size.
- `[n]` is a fixed run of `n` bytes.
- Every encoding starts with a version byte. This document describes version `1`. A decoder
  rejects any other version, and any other grant kind, as an error.
- A decoder rejects trailing bytes. There is exactly one valid encoding of each value.
- Signatures are Ed25519 (RFC 8032, pure, no context) over a domain prefix followed by the
  exact signed bytes. Hashes are SHA-256.
- Domain prefixes are ASCII strings followed by one zero byte, so none is a prefix of another:

  | Use | Prefix |
  |---|---|
  | Grant signature | `bramble-membership grant signature` `00` |
  | Grant id | `bramble-membership grant id` `00` |
  | Invite signature | `bramble-membership invite signature` `00` |
  | Grant set digest | `bramble-membership grant set digest` `00` |
  | Owner's request (the store interface, below) | `bramble-membership owner request` `00` |
  | A node's word that it is leaving (gossip, below) | `bramble-membership leaving` `00` |
  | A node's signed incarnation (gossip, below) | `bramble-membership incarnation` `00` |

### Keys

A secret key is 32 bytes, the RFC 8032 private key, supplied by the caller. A node id is the
32-byte Ed25519 public key. An **owner key** (decisions 0052 and 0059) is an Ed25519 public key
too, held to the same rules as a node id; its secret half is held by the owner's devices and
tools and never given to a box (no box's process or files hold it), and it is never a node.

A node id is valid only if all of these hold:

1. its y coordinate (the low 255 bits, little-endian) is less than p = 2^255 − 19;
2. it decompresses to a curve point;
3. that point is not of small order.

### Signature verification

Verification is strict: the signature's `s` must be less than the group order L, its `R` must be
a canonical encoding of a point not of small order, the public key must not be of small order,
and the encoding of `[s]B − [k]A` must equal the `R` bytes, where `k = SHA-512(R ‖ A ‖ M)`.
These are the rules of `verify_strict` in `ed25519-dalek`. Under them a third party cannot turn
one valid signature into another; only the key holder can make a second signature over the same
message.

### Invite

| Field | Bytes | Notes |
|---|---|---|
| version | `u8` | `1` |
| mesh | `[32]` | the mesh id |
| issuer | `[32]` | a valid node id |
| token | `[16]` | chosen by the issuer, normally random |
| signature | `[64]` | by `issuer`, over the invite-signature prefix and the 81 bytes above |

An invite is 145 bytes. The **token** it carries is identified by `(issuer, token)`.

### Grant

A grant is a **body** followed by a 64-byte **signature** by the issuer over the
grant-signature prefix and the body.

Body:

| Field | Bytes | Notes |
|---|---|---|
| version | `u8` | `1` |
| kind | `u8` | `1` seed, `2` add, `3` remove, `4` rooted seed, `5` owner add; `0` and `6..=255` are rejected |
| mesh | `[32]` | the mesh id. **Absent in a seed** (kinds `1` and `4`). |
| issuer | `[32]` | a valid node id; for kinds `4` and `5`, the owner key (valid as a node id is) |
| parent count | `u16` | `0` for a seed; at least `1` for every other kind |
| parents | `[32]` × count | grant ids, strictly ascending (so no duplicates) |
| payload | | by kind, below |

Payload:

| Kind | Fields |
|---|---|
| seed | nonce `[32]`, chosen by the caller, normally random |
| add | subject `[32]` (a valid node id), invite length `u16`, invite (an encoded invite, exactly that many bytes, which must itself decode and verify) |
| remove | subject `[32]` (a valid node id) |
| rooted seed | nonce `[32]`: the same wherever the owner key roots the same mesh |
| owner add | subject `[32]` (a valid node id) |

The **grant id** is `SHA-256(grant-id prefix ‖ body)`. It does not cover the signature. The
**mesh id** is the id of the mesh's seed.

Kinds `1` and `4` are both **seeds**: everything said of a seed holds for either (no parents, no
mesh field, its id the mesh id). A seed of kind `1` founds a **claimed mesh**: its issuer is a
node, the first member. A **rooted seed** (kind `4`, decision 0059) founds a **rooted mesh**: its
issuer is the mesh's **owner key**, and it admits nobody. Its body holds the owner key and the
nonce and nothing else, so the mesh id is a function of the two: whoever holds both makes the same
seed id, with no exchange. A rooted seed is 132 bytes, an owner add with one parent 196.

An **admission** is a grant set encoding (below) holding a rooted seed and one owner add whose
parent is the seed: 341 bytes. As text, for a console's `enter`: `BRAMBLE-ADMISSION:` and the
bytes in RFC 4648 base32, upper case, without padding, canonical as an invite's text is; at most
4,096 characters. It names its node, so it is not a secret.

### Owner secret text

The owner secret as a person carries it (decision 0064, `bramble-owner`): whoever holds it owns
the mesh. It is never typed to a box: the owner's tool (the page, `brambled ctl <dir> enter
<file>`) makes each box's admission from it and types that.

```text
BRAMBLE-OWNER-SECRET:<base32 of body>                     81 characters, one line
body  = 01 ‖ S (32 bytes) ‖ check (4 bytes)                37 bytes
check = SHA-256("bramble-owner secret text" ‖ 00 ‖ 01 ‖ S)[0..4]
```

Base32 as an admission's text. Canonical: any other string is refused (too long, locked, not the
prefix, characters or spare bits, version, length, check, in that order). From `S`, with HKDF as
RFC 5869 with SHA-256 and the salt `bramble-owner-v1`:

| What | Bytes |
|---|---|
| owner key `O` | the RFC 8032 public key of `S` |
| mesh nonce | `SHA-256("bramble-owner mesh nonce" ‖ 00 ‖ O)` |
| the mesh | the rooted seed of `O` and that nonce; its admissions have the seed alone as parent |
| signaller root | `HKDF(IKM = S, info = "signaller root")`, 32 bytes: the root of the signaller's rooms |
| from a passkey | `S = HKDF(IKM = P, info = "owner secret")`, `P` the PRF output of the input `bramble/v1/owner` |

A text locked by a passphrase begins `BRAMBLE-OWNER-SECRET-LOCKED:`; its form is in decision 0064
and not built. Vectors: `crates/bramble-owner/tests/vectors/`.

A grant is stored and forwarded as the bytes it arrived as; it is never re-encoded.

### Grant set encoding

The persisted form of one node's grants for one mesh:

| Field | Bytes | Notes |
|---|---|---|
| version | `u8` | `1` |
| count | `u32` | at least `1` |
| grants | count × (`u32` length, grant) | in canonical order |

Canonical order sorts grants by **depth**, then by grant id ascending. The seed has depth 0;
any other grant has depth one more than the greatest depth among its parents. So the seed
comes first and every grant comes after its parents.

Decoding re-validates everything: each grant is decoded, then inserted under the rules below.
The encoding is rejected if a grant appears twice or out of canonical order.

### Grant set digest

`SHA-256(grant-set-digest prefix ‖ id₁ ‖ id₂ ‖ …)` over the set's grant ids in ascending order.
Two sets with equal digests hold the same grant ids, and so the same statements and the same
members. Signature bytes are not covered.

### Admissibility

A node accepts a grant into its grant set only if the grant is **admissible**. Admissibility is
judged only from the grant's causal past (its ancestors), which never changes; so it is a
permanent fact about a grant, and the order grants arrive in does not matter.

A grant set starts from one seed: any well-formed, correctly signed seed founds its own mesh.
Every other grant `g` is admissible in the set of mesh `M` if:

1. `g` decodes: well-formed, and correctly signed by its issuer.
2. `g.mesh = M`. (A second seed is another mesh.)
3. All of `g`'s parents are in the set. A node that lacks some answers with their ids.
4. No parent of `g` is an ancestor of another parent of `g`.
5. `g`'s issuer had authority in `past(g)`, the set of all ancestors of `g` (itself a valid grant
   set): a node issuer is a member of `resolve(past(g))`; an owner key issuer (an owner add) is
   the owner key the set's rooted seed names. In a claimed mesh every owner add is refused.
6. By kind:
   - **add:** the invite's mesh is `M`; the invite's issuer is a member of `resolve(past(g))`;
     and in `resolve(past(g))` the invite's token has admitted no node other than `g`'s
     subject (see "Tokens" below).
   - **owner add:** nothing more: no invite, no member asked.
   - **add** and **owner add**, in a rooted mesh: the subject is not the owner key. The owner is
     never a node.
   - **remove:** not accepted yet. Its rule comes with the removal rung.

If a node already holds a grant with `g`'s id but other signature bytes, it keeps whichever of
the two complete grant encodings is lexicographically lower. This keeps merge an exact set
union.

### Resolution

`resolve(S)` maps a grant set (or any subset closed under parents) to its **members**, its
**effective** grants and its **conflicts**.

**Tokens.** Group the adds in `S` by the token of their invite, `(invite issuer, token)`. A
group whose adds admit two or more different nodes is reported as a **conflict**: the token,
every add in the group (ascending by grant id) and the nodes they admit (ascending by node id).
A conflict is only a report: it changes no member and no effective grant. Several adds for the
same node with the same token are not a conflict. Since a member refuses an add whose causal
past already shows the token admitting another node (rule 6 above), only adds that did not see
each other can both use one token.

**Causal pass.** Visit `S` in canonical order. For each grant `g`, let `before(g)` be the
nodes admitted by effective grants among `g`'s ancestors. Then:

- a seed of a claimed mesh is effective and admits its issuer; a rooted seed is effective and
  admits nobody;
- an owner add is effective and admits its subject;
- an add is effective if its issuer is in `before(g)` and its invite's issuer is in
  `before(g)`; it admits its subject;
- a remove is not effective (none are accepted yet).

The **members** are the nodes admitted by effective grants: a claimed mesh's first node and the
subjects of effective adds and owner adds. A rooted seed alone has no members. Admitting an
existing member again changes nothing. Until removal exists, every admissible grant is effective,
so a set's members only grow as the set grows.

Effectiveness depends on the whole set and can change as the set grows (once removal exists);
admissibility does not. A grant that is admissible but not effective stays in the set: it is
still a fact that it was signed, and it is needed as a parent.

### Properties

These hold for every grant set and are tested as laws:

- merge is set union: commutative, associative and idempotent, down to the encoded bytes;
- any parents-first insertion order gives the same set, digest and members;
- an inadmissible grant never enters a set;
- decoding then re-encoding is the identity, and changing any single byte of a valid encoding
  makes it invalid;
- members never shrink under merge or insert;
- a token used concurrently for several nodes admits all of them and is reported as one
  conflict;
- every member has a chain of effective grants back to the seed.

## Links

Implemented by `components/karyon-wasi` (`auth.rs`, the transport's exchange) and
`components/bramble-node` (`link.rs`, `links.rs`: frames and the karyon protocol) on
`karyon_p2p` 2.1.1 (decision 0021). A link is a karyon session over TCP. **There is no
encryption and no integrity after the exchange**: anyone on the path reads every byte, can
change, drop or inject bytes after it, or can relay a whole exchange between two honest nodes.
What it stops: a node that holds no key for a node id, and is not relaying the real holder,
cannot open a link as that id.

### The exchange

Before karyon reads a byte of a new connection, each end sends a hello at once, reads the
other's, answers it with a proof, and reads the other's proof:

```text
 hello = 0x01 · version (u8, 3) · node id (32) · nonce (32)
         · key signature (64) · certificate signature (64)                     194 bytes
 proof = 0x02 · link proof (64)                                                 65 bytes
```

- The nonce is fresh per connection, from `wasi:random`.
- The link proof is `SecretKey::sign_link_proof` (the link-proof domain of membership) over
  `version (u8, 3) · signer's node id · verifier's node id · verifier's nonce · signer's nonce`
  (129 bytes). The verifier checks it under the node id in the signer's hello.
- The two signatures in the hello are the signer's **certificate**: plain Ed25519 (no domain)
  by the node's key, over the certificate's key info and over its signed part (below).
- An end refuses, and closes: a hello of another version or kind, a node id that is not a valid
  key (membership's rules), its own node id, a certificate whose signatures do not verify, a
  proof that does not verify. An accepted connection gets 3 s for the exchange.

### The certificate

An X.509 certificate in karyon's shape (`karyon_p2p`'s `peer_cert.rs`), rebuilt by the receiver
from the node id and the two signatures (329 bytes, one encoding, nothing parsed):

| Part | Value |
|---|---|
| version, serial | v3, 1 |
| signature algorithm | Ed25519 (`1.3.101.112`) |
| issuer, subject | `CN=bramble` |
| validity | `700101000000Z` to `99991231235959Z` (karyon checks it against the wall clock) |
| key | the node's own key (`SubjectPublicKeyInfo`, 44 bytes) |
| extension `0.0.0.0` (not critical) | `SEQUENCE { OCTET STRING node id, OCTET STRING key signature }`: the key signature is over the 44 bytes of the key info |
| signature | the certificate signature, over the signed part |

The transport returns it from `ByteStream::peer_certificates`; karyon's handshake then refuses a
version message that claims another `PeerID`. karyon's access control also refuses a claimed
id that differs from the one the transport proved on the same connection (by remote endpoint).

### Sessions

karyon's own wire follows (length-prefixed bincode: its version messages with the protocols each
side speaks, `PING` and the node's protocol). A node speaks one protocol besides `PING`:
`bramble` `1.0.0`, required, one karyon message per frame:

```text
 frame   = channel (u8) · payload (0 to 65,536 bytes)
 channel 0, control:  reset = 0x01 · channel (u8, not 0)
 channel 1, gossip;  2, state;  3, store;  4, net and 5, apps (nothing sent yet)
```

- A frame longer than 65,537 bytes, an empty frame, or a control message other than a reset
  ends the session.
- **Admission.** A peer that is not a member of the receiver's mesh (as its gossip resolves the
  members now) may speak only channel 1, which for a non-member carries the join exchange
  (below, "Peers that are not members"). Its frames on other channels, resets of them included,
  are dropped and counted.
- **Reset.** A sender whose queue for a channel overflowed drops what did not fit and sends
  `reset` for that channel in that channel's order; both ends' consumers of that channel hear
  the link go down and come up again.
- **Liveness.** karyon pings every 1 s and waits 1 s for each answer; three misses in a row end
  the session. A dial (connect and the exchange) and each step of karyon's handshake get 3 s.
- **One session per peer.** Of two sessions with one peer, karyon keeps, at both ends, the one
  dialed by the lower id if they were dialed by opposite ends, or the one with the lower key
  from karyon's handshake. A session that replaces another is a second link-up.

## Gossip

Implemented by `crates/bramble-gossip`: one sans-IO state machine per node that spreads grants,
tracks health and runs the join exchange. The golden vectors in
`crates/bramble-gossip/tests/vectors/` are the check. Conventions are as for membership:
fixed-width big-endian integers, a version byte first, exactly one valid encoding per value,
and decoders that reject trailing bytes. A presence byte is `0` (absent) or `1` (present);
any other value is rejected. Messages are not signed: the link authenticates the sender, and
the grants inside carry their own signatures.

### Links

The transport authenticates both ends, so a peer is named by its node id. Messages on one
link are reliable and ordered. Nothing is assumed across links: no order, any delay, and a
message may be seen again after a reconnect. A link that comes up again for a peer that
already has one replaces it: the node forgets what it knew about the old one.

A message is at most 65,536 bytes. A node holds at most 1,024 grants for one mesh and takes
no more after that, which keeps every message it sends below the limit.

### Messages

Every message starts with version `2` and a kind byte. Other versions, and kinds `0` and
`10..=255`, are rejected. (Version `1` was the same but for heartbeats, whose beats carried no
age.)

| Kind | Name | Fields after version and kind |
|---|---|---|
| `1` | hello | mesh: presence, `[32]`; digest: presence, `[32]`. A digest without a mesh is rejected. |
| `2` | digest | digest `[32]` |
| `3` | ids | count `u16`, then count × grant id `[32]`, strictly ascending |
| `4` | grants | count `u16`, then count × (`u16` length, grant); every grant must decode and verify |
| `5` | heartbeat | digest `[32]`, count `u16`, then count × (node id `[32]`, incarnation `u64`, counter `u64`, age `u32`), strictly ascending by node id; every node id must be valid |
| `6` | join | `u16` length, then an invite, which must decode and verify |
| `7` | refused | reason `u8`: `1` token used, `2` inviter unknown, `3` wrong mesh, `4` not a member, `5` other; other values are rejected |
| `8` | leaving | node id `[32]`, incarnation `u64`, signature `[64]` (106 bytes in all); see "Leaving" |
| `9` | incarnation | node id `[32]`, incarnation `u64`, signature `[64]` (106 bytes in all); see "Signed incarnations" |

A message that does not decode is dropped, with no effect at all.

### Hello, and the mesh of a peer

Each side's first message on a link is a hello. Its mesh is the mesh the sender is a member
of, or the mesh of the invite it holds, or absent. Its digest is the grant set digest of the
grants the sender holds for that mesh (its grant set, or what it has gathered while joining),
or absent if it holds none. A node says hello on every link again when its mesh changes: after
a claim, an `enter` (decision 0059), or a join command for a different mesh.

A peer is **of this mesh** if its last hello named this node's mesh. Anything but a hello that
arrives before the peer's first hello is dropped. On a hello:

- If it names another mesh, a member closes the link. If it names another mesh or none,
  nothing else happens.
- If it names this node's mesh and is not the peer's first hello, the node sends a digest
  message, since the peer has not had it. It does the same on a first hello when its own digest
  is not the one it last gave that peer (in its hello or a digest message) and the peer's hello
  does not carry it: the node's grants changed while the hellos crossed, as when a node that was
  joining became a member through another link, and a peer that holds no grants would never ask.
- If both are members, as this node sees it, the node sends the peer a heartbeat at once.
- Then the sync and join rules below apply.

### Grant sync

A node tells every peer of its mesh its digest: in its hello, in a digest message each time
its grants change, and in every heartbeat. It records each such peer's last digest.

- **Asking.** When a node holds a peer's digest that differs from its own, and no ids it sent
  that peer is unanswered, it sends ids: every grant id it holds (none, if it holds none). It
  remembers the peer's digest at that moment.
- **Answering.** A node answers every ids with exactly one grants message. If the asker is of
  its mesh, the grants are those it holds that the list does not name, in canonical
  (parents-first) order, as many as fit in one message; otherwise the message is empty.
- **Receiving.** A node accepts grants only from a peer of its mesh. It inserts them in order
  into its grant set, or while joining into its candidate (below); a grant that is not
  admissible, or whose parents are missing, is skipped. If the message answered its ids, the
  node asks again if it gained a grant (the reply may have been cut to fit) or the peer's
  digest changed since it asked, and the digests still differ.

A node never pushes grants unasked. With links up and no new grants issued, two linked peers
of one mesh end with equal grant sets: each asks the other for what it lacks whenever it sees
a differing digest, and every change of digest is announced.

### Health

A member has a **beat**: (incarnation `u64`, counter `u64`), ordered lexicographically. The
incarnation is raised by one at every boot and persisted; the counter starts at 0 at boot and
is raised by one every heartbeat interval, the first time as soon as the node is a member.

For every other member a node holds at most one beat and the moment it **rose**: when, on
this node's own clock, that beat was first sent by its member, as best this node knows.

At every raise a member sends a **heartbeat** to every peer of its mesh that is a member, as
it sees it. The vector holds the sender's own beat and every beat it holds. Each entry carries
its **age**: how many milliseconds before the heartbeat was made its beat rose, by the
sender's clock; `0` for the sender's own beat. An age is a `u32`; an age of `2^32 − 1` ms
(about 49.7 days) or more is sent as `2^32 − 1`, which means "too old to tell". Ages are
durations, so nodes need not agree on the time, and along a chain of relays they add up: a
beat relayed is as old as it was, plus the time it spent on the way.

A member takes a heartbeat's vector only from a peer that is a member in its view (the digest
in it counts from any peer of the mesh). For each entry:

- an entry for a node that is not a member, in the receiver's view, is ignored;
- an entry for the receiver itself of its current incarnation and a later counter (one said for
  it, or from its own earlier life when it booted from older state) moves it to its next
  incarnation, counter 0, persisted, whatever the entry's age; an entry of a later incarnation
  of its own is ignored (a later incarnation of its own comes only as its own signed
  incarnation, below);
- an entry whose age is `2^32 − 1` is ignored, and so is an entry of an incarnation later than
  the signed incarnation the receiver holds of that member, or of a member whose signed
  incarnation it holds none of (decision 0065);
- otherwise the entry's beat rose `age` ms before now. If its beat is later than the one held
  for that node (or none is held), the node holds the beat and that moment, and notes now, on its
  own clock, as the member's **rise**. If it is the same
  beat and that moment is earlier than the one held, the node keeps the earlier moment. A
  lower beat, or the same beat with a later moment, changes nothing.

So a node holds, per member, the greatest beat it has been handed with the earliest moment it
rose: a maximum, whatever order the heartbeats arrive in across links. The time a heartbeat
spends between its sender and its receiver is not in the age (the receiver cannot measure it
without agreeing clocks), so each hop makes a beat look younger by that much and no more: that
is the delay in the bounds below. Because the earliest moment is kept, a node's own estimate
handed back to it by a peer, a little younger for the trip, changes nothing.

The health of each other member, with intervals `heartbeat`, `suspect` and `down` (defaults
1,000, 5,000 and 15,000 ms; they must satisfy `0 < heartbeat < suspect < down`):

| The member's beat | Health |
|---|---|
| rose less than `suspect` ago | `up` |
| rose at least `suspect` ago, and its last rise here less than `down` ago | `suspect` |
| its last rise here at least `down` ago, or no beat since this node booted or learned of the member, or it said it left (below) | `down` |

`down` is a node's own observation (decision 0065): what others say of a beat's age can make a
member `suspect`, never `down`. One member, or anyone who can put bytes on a link (a link has no
integrity after its exchange), can say what it likes about another's beats; it can make it
`suspect`, which moves no copy, never `down`, which does (decision 0063).

A node's own health is always `up`. Health is derived: it is never persisted, and it never
changes membership.

A beat that arrives already older than `suspect` makes its member `suspect`, not `up`.

Bounds. A heartbeat's **delay** on one hop is the time from the moment its sender made it to
the moment its receiver took it in (both on the hosts' clocks), and a beat's delay to a node is
the sum along the chain of heartbeats that brought it. If member `x` falls silent at `T` (sends
nothing after `T`), then no node sees `x` `up` from `T + suspect + D` on, where `D` is the greatest
delay of any beat of `x` the node was handed, and a node sees it `down` from `A + down` on,
where `A` is when it took the last beat of `x` (`A ≤ T + D` where beats reach it as they rise;
later for a node that learned of `x`, or restarted, since). This holds whatever links come and
go and whoever restarts meanwhile: a reconnection hands over old beats, but at their age. With hops of at most `L` ms and a chain of
at most `h` hops, `D ≤ h·L`.

Reach. A relay passes beats on at its own heartbeat, so a beat ages by up to a heartbeat
interval at each relay: over `h` hops of at most `L` ms that stay up, a live member's latest
beat is at most `(h + 1)·heartbeat + h·L` old where it arrives. While that is less than
`suspect` (with the defaults and fast links, up to three hops), node `y` sees a live member `x`
`up` throughout; if `x` falls silent at `T`, `y` sees it `suspect` no earlier than
`T + suspect − heartbeat`; and if `x` is reachable again at `R`, also after a restart, `y` sees
it `up` by `R + h·(heartbeat + L)`. Farther away, a live member may look `suspect` now and
then, because its beats are that old when they arrive; it is not `down` while
`(h + 1)·heartbeat + h·L < down`.

The first time a node hears of a member (a beat, or a word that it is leaving), it reports the
member's health even when it is unchanged, so that its caller can tell a member heard of from
one never heard of (decision 0063).

### Signed incarnations

A member signs (decision 0065), with its node key under the incarnation domain, the mesh id
`[32]`, its node id `[32]` and its incarnation `u64` (72 bytes), and sends this **signed
incarnation** (kind 9) on each link to a member before its first heartbeat of that incarnation
on it. A node takes one from a peer whose `hello` named this mesh, about a member other than
itself, if it is later than the one it holds of that member and verifies; it holds the latest,
and sends the same bytes on to every other link to a member but the member's own, once. One
about a node that is not a member in its view yet is kept, verified, until it is one (at most
as many as the grant set's bound). A node sends every signed incarnation it holds, and the
words of leaving it holds, to a peer when that peer's `hello` names this mesh, and again when
that peer's digest changes (it may count members now that it did not before). When its own
grant set gains members, it sends what it passed on to no one while it did not count them
(decision 0065's addendum of 2026-12-07): everything it holds to each peer it now counts a
member, and the signed incarnations it kept of the members it now counts to every other member
peer. So what one end of a link holds reaches the other, whichever end learns of a member last.

About itself, a signed incarnation later than its own means the node booted from state older
than its last boot: it moves past it, to the next incarnation, counter 0, persisted. An
incarnation at the maximum is never moved past: the node reports it (`IncarnationSpent`), and a
stored incarnation at the maximum refuses to boot.

Others can relay a member's incarnation, never mint one, so no entry can raise a member's
incarnation beyond what it signed, nor leave it unable to move past one.

### Leaving

A member about to stop (a box shutting down, a page being hidden) may say so (decision 0063).
Its word is a leaving message: its node id, its current incarnation, and its signature, by its
node key under the leaving domain, over the mesh id `[32]`, the node id `[32]` and the
incarnation `u64` (72 bytes). It sends the word on every link to a member, raises its
incarnation by one and persists, and is then **quiet** for the `down` interval: it sends no
heartbeat, and reports no member `down` by a word of leaving (it still passes such words on,
below). After that it beats with its new incarnation.
A node does it on its console line `leave`, and answers `reply command=leave incarnation=<n>
quiet-ms=<down>`, `n` the incarnation it left; `brambled` does it on every orderly stop.

A member takes a leaving message only from a peer that is a member in its view, about a member
other than itself, with an incarnation later than any word it holds of that member and not
earlier than the incarnation of the beat it holds, and only if the signature verifies. Anything
else is dropped, with no effect. Taking it, the node holds the word and sees the member `down`
while its beat is of that incarnation or earlier (a later beat, from the member's next boot or
the end of its quiet, makes it `up` again by the rules above), and sends the same bytes on to
every other link to a member but the member's own: once per node, so a word crosses each link
at most once each way. On a new link to a member (its `hello` naming this mesh, from a
member), when the peer's digest changes, and when this node first counts the peer a member (as
signed incarnations, above), a node sends the words it holds of members whose beat is still of that incarnation
or earlier.

Only the member itself can make its word, so no member can make a word of another's leaving; a
word replayed after the member's next beat is dropped. Health is protected since decision 0065
("Health" and "Signed incarnations", above): a heartbeat entry is still not signed and is taken
from any member peer, but no entry raises a member's incarnation beyond what it signed, and no
entry makes a member `down`. What a member, or anyone on the path of a link, can still do with
entries is make another member `suspect` (which moves no copy), make it move to its next
incarnation (once per forged later counter), and keep a member that has stopped looking alive
(by forging later beats of it), so that no box covers for its copies; the last is open to path
attackers until links have integrity (R5), and to members that lie until a member can be
removed (R7). Links carry no integrity after their exchange
(the links are not encrypted, decision 0021), but the signature does: a word altered or made up
on the path does not verify. Leaving changes no membership: the member is `down`, as if it had
vanished, only sooner.

### Joining

- **Claim** (unclaimed node): founds a mesh with a seed grant from a caller-supplied nonce, drops
  any pending invite, persists, says hello again.
- **Enter** (decision 0059): given a grant set, typically an admission. On a node in no mesh, if
  the set counts it a member, it becomes a member holding the set (a pending invite is dropped),
  raises its members and `joined`, persists and says hello again; otherwise it is refused and
  nothing changes. On a member of the same mesh the grants are inserted, parents first, within
  the bound on grants; on a member of another mesh it is refused.
- **Invite** (member): signs an invite with a caller-supplied token id and returns it.
- **Join** (unclaimed node): stores the invite as pending, replacing any other, persists, and
  says hello again if the mesh changed. Every link's join state is reset.

A joining node gathers the grants of its invite's mesh into a **candidate** set, by sync with
any peer of that mesh. The first grant it takes must be the seed whose id is the invite's mesh
id; later grants are inserted as usual. A peer has **proven** membership when its node id is a
member of the candidate.

The joining node sends a join with its invite to one peer at a time: the proven peer of the
mesh with the lowest node id that it has not tried, or that refused while that peer's digest
was other than it is now. It sends no other join until that peer refuses or its link goes
down.

A member that receives a join from a peer of its mesh admits the link's authenticated node id
with the invite (`GrantSet::admit`). On success its grants change, so its digest reaches the
joiner, which fetches the new `Add` by sync. If the peer is already a member, the member sends
its digest. Otherwise it answers refused, with the reason. A node that is not a member answers
refused, not a member.

When a joining node finds itself a member of its candidate, the candidate becomes its grant
set, the invite is dropped, the state is persisted and heartbeats start. A refusal is reported
as an event; the invite is kept and the next proven peer is tried.

### Peers that are not members

A peer that is not a member, as a node sees it, gets only sync (if it is of the mesh) and the
join exchange. Its heartbeat vectors are ignored, and it is sent none.

### Stored state

| Field | Bytes | Notes |
|---|---|---|
| version | `u8` | `1` |
| secret key | `[32]` | |
| incarnation | `u64` | of the boot that wrote it |
| grant set | presence; if present, `u32` length and the grant set encoding | |
| invite | presence; if present, `u16` length and the invite | the pending invite |

A grant set and an invite are never both present, and a stored grant set must have the key's
node id among its members; anything else is rejected. A node boots from stored state with its
incarnation raised by one or, with none, as a new unclaimed node whose secret key is the 32
caller-supplied bytes. It emits the blob whenever it changes, and so always at boot.

### Outputs and traffic

One call's outputs come in this order: at most one persist, the reply to a command, sends and
closes in the order made, events in the order they happened. Links are visited in ascending
order of node id. The caller should make a persist durable before carrying out the sends after
it.

An idle member with `p` member peers in a mesh of `n` members sends `p` heartbeats per
interval, each at most `36 + 52·n` bytes, and nothing else.
A member sends its signed incarnation (106 bytes) once per link and incarnation, and each other
member passes a new one on at most once per link (one it kept until it counted its member, when
it counts it); a new link, a peer whose digest changed, and a peer just counted a member are
sent one per member held (decision 0065). In a settled mesh none of these happen.
A member that leaves sends one leaving message (106 bytes) per link to a member, and each
other member passes it on at most once per link; a new link to a member carries one per member
that left and is `down` since.

## State

Implemented by `crates/bramble-state`: one sans-IO replica per node of a small map that the
members share. The golden vectors in `crates/bramble-state/tests/vectors/` are the check.
Conventions are as for membership and gossip: fixed-width big-endian integers, a version byte
first, exactly one valid encoding per value, decoders that reject trailing bytes, and a
presence byte that is `0` or `1`. Nothing here is signed. The decisions are in
`docs/decisions/0009-shared-state.md`.

### The map

A **key** is 1 to 256 bytes; a **value** is 0 to 16,384 bytes. An **entry** is a key with a
value or a **tombstone** (the key was deleted), and a **version**: a counter `u64` and the
writer's node id. A node holds at most one entry per key, and at most 1,048,576 keys.

The first byte of a key says who may write it:

| First byte | Key | Who may write it |
|---|---|---|
| `0x00` | **owned**: then the owner's node id `[32]`, then a name (so at least 33 bytes) | only the owner |
| `0x01` to `0x1f` | reserved; such a key is rejected | nobody |
| anything else | **shared** | any member |

An entry for an owned key whose writer is not the owner is rejected wherever it appears, and
a node refuses a local write of another node's owned key.

**Versions and merge.** Versions are ordered by counter, then by the writer's id bytes. Of two
entries for one key, the one with the greater version stands; for equal versions (which a
host that keeps the contract below never lets a writer make) the one with the greater value,
a tombstone being least and values compared as byte strings. Merge is this maximum per key:
commutative, associative and idempotent. A node's **clock** is the greatest counter of any
entry it has taken in or stored. Concurrent writes to one key are settled by that order,
identically everywhere, and the losing write is gone.

**How a writer picks its counter** (since decision 0033: a hybrid logical clock). The caller
hands each local write the writer's wall clock `w`, in milliseconds since the Unix epoch. The
write's first change takes `max(clock + 1, w × 2^16)`, and each further change of the same write
the next counter; `w` of 0, or of 2^47 or more, counts as no reading (`w × 2^16` taken as 0). So a
write beats every version its node has seen, and otherwise carries its wall time in the top 48
bits; of two writes to one key on boxes whose clocks agree to within `S` ms, the one made more
than `S` ms later wins. **No byte changed, and no version byte moved**: the counter is the same
`u64` in the same place, and merge, repair and every reader compare it as before and read
nothing into it. Only the writer's choice changed, and an old writer's `clock + 1` is still a
valid choice. Before 0033 a write took `clock + 1` alone (a Lamport clock), so the writer that had
seen more won, not the later one. What is assumed of clocks is in the `bramble-state` crate docs
("Clocks") and 0033.

**Hashes.** The **key hash** is `SHA-256("bramble-state key" 00 ‖ key)`; it places a key in the
tree below and names it in summaries. The **entry hash** is `SHA-256("bramble-state entry" 00
‖ entry)`, over the entry's encoding. The **map digest** is the XOR of the entry hashes of all
the entries a node holds (32 zero bytes for an empty map).

### Entry

| Field | Bytes | Notes |
|---|---|---|
| key length | `u16` | 1 to 256 |
| key | | |
| counter | `u64` | |
| writer | `[32]` | a valid node id |
| value | presence; if present, `u16` length (at most 16,384) and the value | absent for a tombstone |

A **stored entry** is the version byte `1` followed by one entry.

### The tree

A **branch** is the set of key hashes that start with given nibbles (half-bytes, high half
first): the root has none, each branch has sixteen children (child `n` adds nibble `n`), and a
branch of depth 64 is one key hash. A branch is encoded as its depth `u8` (0 to 64) and its
first `ceil(depth / 2)` bytes, the low nibble of the last byte zero for an odd depth. A
branch's digest is the XOR of the entry hashes of the entries in it; its **short digest** is
the first 8 bytes of that.

### Messages

Every message starts with version `1` and a kind byte; other versions, and kinds `0` and
`5..=255`, are rejected. A message is at most 65,536 bytes.

| Kind | Name | Fields after version and kind |
|---|---|---|
| `1` | root | map digest `[32]`, entry count `u64`, reply (presence-style: `1` if the sender wants the receiver's root back) |
| `2` | push | count `u16`, then count × entry |
| `3` | ask | count `u16`, then count × item |
| `4` | answer | the sender's map digest `[32]` and entry count `u64`, count `u16`, then count × part |

An **item** is a branch and a form byte:

- `1`, **split** (not at depth 64): a bitmap `u16`, bit `n` (value `2^n`) set for each child the
  asker holds entries in, then the short digest `[8]` of each such child, in ascending order.
- `2`, **leaf**: count `u16`, then count × summary: key hash `[32]`, counter `u64`, writer
  `[32]`; strictly ascending by key hash.

A **part** is a form byte:

- `1`, **split**: a bitmap `u16`, bit `n` set for each child that differs and in which the
  sender holds entries.
- `2`, **leaf**: complete (presence-style: `1` if every entry due was sent), count `u16`, then
  count × entry.

Every entry in a message must be well formed under the rules above (key length and first
byte, an owned key's writer, value length) and name a valid node id as its writer; a message
with one entry that is not is dropped whole. A message that does not decode is dropped with no
effect.

### Who takes part

The host tells the replica the members, as its grant set resolves them. A node takes part only
while it is one of them. It sends nothing to a peer that is not a member, and drops everything
such a peer sends.

### Spreading and repair

- **Push.** A local write is sent at once to every linked member peer, in push messages (a
  write of many keys in as many as it takes). A node takes every entry of a push in by merge.
- **Root.** A node sends a member peer its map digest and count when the link comes up or the
  peer becomes a member, asking for a reply; it answers such a root with its own, asking for
  none. (Member sets change on each node in its own time, so a root may reach a node that does
  not yet count its sender and be dropped; the reply makes up for it once both count each
  other.) It also sends its root when its map changes: at once if it has not announced for an
  announce interval (1 s by default), else at the end of that interval, and not to a peer it
  last told the same digest.
- **Sessions.** A node that holds a peer's digest that differs from its own runs a **session**
  with it, one session at a time per node. A session keeps a queue of branches, starting with
  the root, and one open ask. For each branch it asks about, the asker sends a leaf item with
  the summary of its entry there if it holds at most one (or the branch is at depth 64),
  otherwise a split item; as many items as fit in one message.
- **Answering.** A node answers every ask from a member peer with exactly one answer, its parts
  in the order of the items, for as many items as fit. For a split item: the children in which
  it holds entries and whose short digest differs from the asker's (or the asker holds none
  there). For a leaf item: every entry it holds in the branch for which the asker's summary is
  missing or names a lower version, ascending by key hash; if the next one does not fit, the
  part is marked incomplete and the answer ends with it.
- **Asking again.** The asker takes in every entry of the answer by merge, queues the children
  each split part names, and queues again each item that was not answered or was answered
  incomplete. An answer that settles no item and brings no entry ends the session. An ask not
  answered within the patience (5 s by default) is given up. The queue holds at most 8,192
  branches; past that, branches are dropped.
- **Ending.** When the queue is empty, the session ends. The peer is worth another session if
  its digest still differs and the session gained an entry, or the peer's digest moved during
  it, or branches were dropped. If no branch was dropped and the peer's digest did not move,
  the node now holds everything that map holds, so no peer that announced that same digest is
  worth a session either. The next session goes to the next worthwhile peer in ascending order
  of node id after the last one.

With links up and no writes, two linked members end with equal maps, and a connected mesh with
one map digest.

### What is stored

The replica stores entry by entry in the node's keyed store: an entry that wins is stored
under its key, replacing what is there, as a stored entry. At boot it takes all the records
back, in any order. A record whose value does not decode, whose key is not its entry's key, or
whose entry breaks a rule above is forgotten; so are records past the limit on keys. One call's
outputs come in this order: stores and forgets, the reply to a write, sends, events. The host
should make the stores durable before the sends after them go out; then a version that reached
any peer is on this node's disk too, and no writer makes two entries with one version.

### Costs

An idle map sends nothing. A local write of `w` entries sends those `w` entries to each member
peer. A session costs, per branch where the two maps differ, a split item of a few bytes plus
8 per child the asker holds entries in, and a 3-byte part in reply; per differing key, a
summary of 72 bytes and the entry itself. After a split in which `k` keys changed, repair costs
`O(k log n)` bytes for a map of `n` entries, not `O(n)`.

## Node facts

Implemented by `components/bramble-facts`: what a box says about itself, one record under its
owned key `0x00 · node id · "facts"`, written when it first counts itself a member and again when
what it would write differs.

```text
 facts = version (u8, 2) · count (u8) · field × count
 field = tag (u8) · length (u16, BE) · bytes
 tag 1 = site label (decision 0026): 1 to 63 bytes of a-z, 0-9 and -, no - at either end
 tag 2 = front (decision 0030): no bytes; the box may hold its site's front
 tag 3 = low power (decision 0031): no bytes; the box runs on a battery or is short of power
 tag 4 = ephemeral (decision 0031): no bytes; the box comes and goes, and may come back without
         what it held
```

Tags strictly ascending, nothing after the last field, at most 4096 bytes; a reader keeps a
field whose tag it does not know, as bytes, and writes it back unchanged. A site field that is not
a label, and a front, low power or ephemeral field with bytes, are refused; so is any version but
2. A box states its site label by config `site`, the front field by config `front` (Visitors:
the front) and the two labels by config `low-power` and `ephemeral` (`yes`); boxes that state the
same site label are at one site, and placement spreads over sites (Store: Placement; Apps:
Placement). A box that states either label is **in reserve**: placement takes it after the boxes
of its site that are not, the front's ranking puts it last, and its health line says `away`
(decision 0031). Golden vectors: `02 00` (nothing), `02 01 01 00 04 'home'`, `02 01 02 00 00`
(front), `02 02 01 00 05 'cabin' 02 00 00` (a site and the front field), `02 01 03 00 00` (low
power), `02 01 04 00 00` (ephemeral), `02 02 01 00 05 'cabin' 03 00 00` (a phone at the cabin).

Version 1 (decisions 0010 to 0030) had a flags byte after the version, whose bit 0 said the box
was *intermittent* and placement left it out altogether; decision 0031 replaced it by the labels.

## Store

Implemented by `crates/bramble-store`: one sans-IO machine per node that keeps whole objects,
addressed by content, on a fixed number of boxes, and reads them from any box. The golden
vectors in `crates/bramble-store/tests/vectors/` are the check. Conventions are as for the
sections above: fixed-width big-endian integers, a version byte first, one valid encoding per
value, decoders that reject trailing bytes, a presence byte that is `0` or `1`. Nothing is
signed: the link authenticates the sender, and every object is checked against its hash. The
decisions are in `docs/decisions/0011-store.md`, and for the content type and listing in
`docs/decisions/0014-content-types-and-listing.md`.

### Objects

An **object** is 0 to `max_object` bytes (1,048,576 by default; at most 16,777,216). Its
**hash** is `SHA-256(bytes)`, with no prefix, so any tool can check one. An **object key** is 1
to 250 bytes.

### The index

The index is part of the shared map ("State"): an object key `k` is held under the map key
`store/` ‖ `k` (a shared key), and its value is:

| Field | Bytes | Notes |
|---|---|---|
| version | `u8` | `2` |
| hash | `[32]` | the object that is current under the key |
| size | `u32` | its length in bytes |
| type length | `u8` | 1 to 255 |
| content type | | a content type, as below |
| field count | `u8` | `0` as written by this version |
| fields | | each: tag `u8`, length `u16`, that many bytes; tags strictly ascending |

A **content type** is 1 to 255 bytes of printable ASCII (`0x20` to `0x7e`) in the shape
`type "/" subtype *( *SP ";" *SP name "=" value )`, where `type`, `subtype` and `name` are HTTP
tokens (RFC 9110 `tchar`: letters, digits and ``!#$%&'*+-.^_`|~``) and `value` is a token or a
quoted string (`"` ... `"`, in which `\` escapes the next character). It is kept exactly as
given; case is not folded. A put that names none has `application/octet-stream`.

The **fields** are room for what an entry may carry later (user metadata, a modification
time). A reader skips the fields it does not know, after checking their shape, so a later
writer can add one without making its entries unreadable to an earlier reader; a change a
reader must understand to serve the object correctly takes a new version instead. This version
knows no field and writes none.

A delete writes the map's tombstone. A value that does not decode (another version, a content
type outside the shape above, fields out of order or running past the end, trailing bytes), or
that names an object larger than `max_object`, is taken as no entry. The writer of the map
entry (its version's node id) is the node that stored the object, and is a source of its bytes.

Last writer wins, as in the map: two puts to one key that did not see each other keep one,
the same one everywhere. The content type is part of the value, so it is settled with the hash
it was written with: the same bytes put again with another type is a new version of the key
(and moves no bytes: the object, named by its hash, is already where placement wants it), and
two writes that did not see each other, one changing the type and the other the bytes, keep one
of them whole, never the type of one with the bytes of the other. Bytes are referred to by hash,
so a change of type alone never starts a grace period.

### Listing

A node lists the current objects whose keys start with a **prefix** (0 to 250 bytes), from its
own index, in byte order of the key, a **page** of at most `limit` entries (0 to 1,000) at a
time. With a **delimiter** (1 to 32 bytes), each key that holds it after the prefix is rolled up
into a **common prefix**: the key up to and including the first delimiter after the prefix,
listed once, in the place of the first key it rolls up (a common prefix sorts before every key
that starts with it, and no other key falls between). Each object and each common prefix is one
entry. An object's entry carries its key, hash, size and content type.

A page starts at the first key not less than **from** (0 to 251 bytes; empty for the first
page) and not less than the prefix. It ends with **next**, the key of the first entry it did not
hold, or nothing if the listing is complete; the next page starts from there. After a common
prefix the page goes on from the least byte string greater than every string that starts with
it (the prefix without its trailing `0xff` bytes, its last byte raised by one), so a common
prefix costs one search of the index however many keys it rolls up, and a page at most `limit +
1` searches.

A listing is this node's view: on a node that has not yet taken in a write, it lags, as a get
does. Pages are not a snapshot: a key that is current from the first page to the last is listed
exactly once, in order; one written or deleted meanwhile may or may not be.

### Placement

Every member is **eligible**. For an object with hash `h`, each member `n` scores
`SHA-256("bramble-store place" 00 ‖ h ‖ n)`; the scores are compared as byte strings, highest
first, and the members **in reserve** (their facts state a label, decision 0031) are then moved
after the others, each part keeping its order. The first `copies` (2 by default) are the
object's **chosen** boxes. Placement depends on the members, the reserve set and the sites
only, never on health.

A node that has seen a chosen box `down` for `stand_in` (30 s by default) counts the first
`copies` eligible boxes that it has not seen down that long: the **active** boxes. A member is
**missing** to a node once gossip has reported it `down` (a word of leaving included), or once
the node has not heard of it for `unheard` (15 s by default) since it learned of it; reports of
one instant are taken together, once it has passed. While some other member is not `down` in its
view, a node counts the first `copies` eligible boxes that are not missing (or long down): the
**covering** boxes (decision 0063). A covering box that is neither chosen nor active takes a
**surplus copy** at once, and lets it go by the rule below when the chosen box confirms its own
again. An object's **holders**, as a node sees them, are its chosen, active and covering boxes. A
box that is a holder in its own view should keep a copy.

**Sites** (decision 0026). Members may state a site label in their node facts. The ranking is
then split into one queue per label, each in ranking order, the queues ordered by their best
box; members that state none share the queue of no label. Chosen, active and covering boxes are
taken from the queues in rounds, the next box of each queue in turn, a skipped box giving its place to the
next of its own queue in the same round. Where no member states a site there is one queue, and
placement is the ranking. `safe` counts confirmed copies wherever they are, on a box in reserve
too. So no box in reserve is chosen or active while a box of its site that is not, and not
skipped, is passed over; and with no box in reserve, placement is as before decision 0031.

### Messages

Every message starts with version `1`, a kind byte and a `u16` count of at least one item.
Other versions, kinds `0` and `5..=255`, and a count of zero are rejected. A message is at most
65,536 bytes.

| Kind | Name | Items |
|---|---|---|
| `1` | offer | hash `[32]`; strictly ascending |
| `2` | status | hash `[32]`, held (presence-style: `1` if the sender holds it); strictly ascending by hash |
| `3` | fetch | hash `[32]`, offset `u32`, length `u32` (1 to 32,768) |
| `4` | data | hash `[32]`, offset `u32`, present (presence-style), and if present a length `u32` (1 to 32,768) and that many bytes |

A fetch is rejected unless `4 + Σ (length + 41)` over its items is at most 65,536, so that its
answer fits one message. A message that does not decode, or comes from a peer that is not a
linked member, is dropped with no effect.

- **Offer**: the sender holds these objects durably, and asks which the receiver holds. The
  receiver answers with one status for the same hashes. It remembers the sender as a source of
  each it lacks.
- **Status**: for each object, whether the sender holds it durably. Also sent unasked by a
  holder that took a copy, to the boxes it learned held one (by an offer or a status), to the
  writer of its index entry, and to the box it fetched it from.
- **Fetch**: pieces asked for. The receiver answers each fetch with exactly one data message,
  its items in the order asked: the bytes it holds from that offset (fewer if the object ends
  first), or none.
- **Data**: the answer to one fetch.

### Replication

- **Pulled by holders.** A holder that lacks a current object fetches it. Sources, in order:
  boxes that said they hold it, the other holders in placement order, the writer of its index
  entry, then every other linked member in order of node id. A source that answers "none" is
  not asked again until the members, the reserve set or the link to it change, or it says it
  holds the object.
- **Offered by others.** A box that holds an object it is not a holder of (a put made there, a
  copy from before the members changed) offers it to each linked holder that has not answered
  for it on the current link.
- **Confirmations.** A node keeps, per link, the objects the peer said it holds in a status,
  and forgets them when the link goes down or its own view (members, reserve set, sites, a
  member `down` for `stand_in`) changes; it then offers again. An offer is not a confirmation.
  A box answers an offer "held" only for a copy it is a holder of in its own view; a copy it will
  let go is "not held", and once it becomes a holder of such a copy it sends that peer a status
  saying so (decision 0031, finding 1).
- **Letting a copy go.** A box that is not a holder drops its copy once `copies` holders have
  confirmed theirs over links that are up. A holder never drops a current object.

### Transfer

A transfer has one source at a time, and keeps the bytes it has from the start of the object.
Each fetch asks the current source for the next pieces, up to 32,768 bytes each, as many as
fit the answer; many small objects go in one fetch. A node keeps at most two fetches
unanswered per link, and serves at most two per link at once (more are dropped). Data is taken
where it continues the bytes held, from any source; when a source has none, its link goes down,
or a fetch to it is unanswered for `patience` (5 s), the transfer goes on from where it got to
with the next source. When every byte is in, the object is checked against its hash; if it does
not match, the transfer starts again from the next source. A transfer with no source left keeps
its bytes, if this box owes a copy, and waits for one.

### The two acknowledgements

- **Stored**: the reply to a put, once the bytes are durable on this box and the index write is
  durable in the shared map.
- **Safe**: an event, once `copies` boxes, this one counted, have confirmed a durable copy
  (this box's own, and statuses or offers from holders over links that are up). Losing this box
  between the two can lose the object.

### Reads

A get looks the key up in the node's index: no entry is **not found**. If the box holds the
object, it reads it from disk and checks it against the hash; a copy that does not match is
dropped, and the object fetched. Otherwise it is fetched as above. Bytes are returned only once
they match the hash. An object that no linked member can give is **unavailable**.

### Deletes and the grace period

A held object that no index entry names is dropped once it has been unnamed for `grace` (30 s
by default), as this node's index sees it. Answering "held" to an offer starts its grace
period again. A node that is not a member drops nothing.

### What is on disk

The object disk holds whole objects by hash, and nothing else. At boot the machine is given
the list of held objects (hash and size); the index and the members follow as inputs. One call's
outputs come in this order: keeps and drops, reads, index writes, replies, sends, events. A keep
must be durable before what follows it.

### Costs

A still store sends nothing. A put costs, per holder, an offer (36 bytes) and a status (37) and,
for each holder that fetches, the object once plus 41 bytes per piece in data and 40 per piece in fetches.
Repair after a change moves each object at most once per box that newly holds it.

## Store interface (HTTP)

Implemented by `components/bramble-node` (`http.rs`, `s3.rs`, `clients.rs`): a node's store,
served to clients over HTTP/1.1 in the shape of S3, when its config sets `http` to a socket
address. It is not a protocol among nodes: a request is handed to the node's own store consumer,
as an owner's command is. The decisions are in `docs/decisions/0013-store-over-http.md`, and for
`Content-Type` and listing in `docs/decisions/0014-content-types-and-listing.md`.

**Who may ask** is in "Who may ask", below (decision 0052): the owner anything, an app's
replica its own bucket, anyone else a read from the LAN. One rule of reach holds before it
(decision 0017): a client whose address lies in the mesh's app prefix ("App network") is served
only if it lies in this box's own subnet (its own replicas); any other is answered
`403 AccessDenied` and closed.

### Who may ask

Implemented by `crates/bramble-access` (signing, checking, the rule, the replay memory) and
`clients.rs`. Decision 0052.

**A signed request** carries three fields, in the shape of S3's Signature Version 4:

| Field | Value |
|---|---|
| `x-amz-date` | the signer's clock, `YYYYMMDDTHHMMSSZ` (UTC, 1970 to 9999, exactly that form) |
| `x-amz-content-sha256` | the body's SHA-256 in lower-case hex, or `UNSIGNED-PAYLOAD` (not on a `PUT`) |
| `Authorization` | `<algorithm> Credential=<id>/<day>/<region>/s3/aws4_request, SignedHeaders=<names>, Signature=<hex>` |

The **canonical request** and the **string to sign** are Signature Version 4's: the method;
the path percent-decoded and encoded again (every byte but `A-Z a-z 0-9 - _ . ~ /` as `%XX`,
upper-case); the query's parameters decoded, encoded again the same way (`/` too), sorted by
name and then value, each `name=value`, joined by `&`; each signed field as `name:value` (the
values of fields of one name joined by `,`, each trimmed and its runs of spaces made one); the
signed names joined by `;`; the `x-amz-content-sha256` value. The string to sign is the
algorithm, the `x-amz-date`, the scope (`<day>/<region>/s3/aws4_request`) and the lower-case
hex SHA-256 of the canonical request, joined by line feeds. `SignedHeaders` must hold `host`,
`x-amz-content-sha256` and `x-amz-date`, in lower case, ascending, each once; `<day>` must be
`x-amz-date`'s first eight digits; any region is taken. A signed request whose `Host` is an
address (with or without a port) must name one of the box's own addresses: its interfaces',
its system address, the one its replicas reach its store at; a name is taken as it is.

| Algorithm | Who | Signature |
|---|---|---|
| `BRAMBLE1-ED25519` | the owner; `<id>` is the owner key the rooted seed names, in hex | 128 hex digits: Ed25519 over the owner-request prefix (`bramble-membership owner request` `00`) and the string to sign |
| `AWS4-HMAC-SHA256` | an app's replica; `<id>` is its key's id | 64 hex digits: Signature Version 4's HMAC-SHA256 chain (`AWS4` and the secret, the day, the region, `s3`, `aws4_request`) over the string to sign |

A box takes a signature whose `x-amz-date` is within **15 minutes** of its own wall clock. A
`PUT` or `DELETE` signature, and one for desired state, is taken **once**: the box remembers
each (its `Authorization` value's SHA-256) until it is 15 minutes old, at most 4,096 at once,
and refuses one dated at or before the second the box started. A presigned URL (`X-Amz-Algorithm`
or `X-Amz-Signature` in the query) is `501 NotImplemented`.

**App keys.** The app host gives each replica it starts a key, in its configuration:
`app.bramble.access-key-id` (the replica's name) and `app.bramble.secret-access-key` (32 bytes of
the box's random source, 64 lower-case hex digits). The box holds it while the replica runs and
no other box ever does. It is for the **bucket named as the app**, and, in the bucket `apps` (app
places, decisions 0046 and 0047), for the keys that start with `<app>.` or `<app>-`: its places,
pointer and records (decision 0052, its addendum).

**The rule** (`bramble_access::allows`):

| Who | Reads (`GET`, `HEAD`, listing) | Writes (`PUT`, `DELETE`) | Desired state (`/_apps/…`) |
|---|---|---|---|
| the owner | every bucket | every bucket | yes |
| an app's key | its bucket; its keys in `apps` | its bucket; its keys in `apps` | no |
| unsigned, from the LAN | every bucket | no | no |
| unsigned, from the app network | no | no | no |

Refusals: `400 AuthorizationHeaderMalformed` (the `Authorization` field or what it covers cannot
be read); `403 AccessDenied` (no `x-amz-date`, a `PUT` without its body's hash, not allowed by the
rule, a signature taken before or dated before the box started); `403 InvalidAccessKeyId` (not
the rooted seed's owner key, nor a key this box issued); `403 SignatureDoesNotMatch`; `403
RequestTimeTooSkewed`; `503 SlowDown` (the box remembers as many signatures as it may).

### Desired state

`PUT /_apps/<name>` with the Deployment's JSON as its body (at most 16 KiB; its
`metadata.name` must be `<name>`), `DELETE /_apps/<name>` and `GET /_apps/<name>` are the
console's `app-apply`, `app-delete` and `app-status`, taken only with the owner's signature.
`_apps` is a first segment no bucket can have. The answer's body is the `reply` line the console
would print (`text/plain`): `200` (`applied=yes`, `deleted=yes`, or the status), `404` (the map
holds no such app), `400` (the Deployment refused, by path, or a name that is not the path's),
`503` (the box cannot write desired state).

### Requests

Path-style: `PUT`, `GET`, `HEAD` and `DELETE` on `/<bucket>/<key>`. The object key is
`<bucket>/<key>`, both percent-decoded; the bucket is 3 to 63 of `a-z 0-9 . -` with a letter or
digit at each end and no `..`; the whole key is at most 250 bytes. On an object, a query is
allowed only as `x-id=…`; on a bucket, only a listing's ("Listing", below). Bodies are framed by
`Content-Length` only, at most the store's cap (1,048,576 bytes). Heads are at most 8 KiB and 32
fields. `Expect: 100-continue` is honoured. Keep-alive is HTTP/1.1's default; one request at a
time per connection.

| Field | On | Meaning |
|---|---|---|
| `x-bramble-wait: safe` | `PUT` | answer once the object is safe, or once the wait is over |
| `x-bramble-wait-ms: <n>` | `PUT`, with the above | the wait, 1 to 60,000 ms; 10,000 if absent |
| `x-amz-checksum-sha256: <base64>` | `PUT` | checked against the body: `400 BadDigest` |
| `x-amz-content-sha256: <hex>` | `PUT` | checked against the body: `400 XAmzContentSHA256Mismatch`; `UNSIGNED-PAYLOAD` is taken; streaming values are `501` |
| `If-Match`, `If-None-Match` | `GET`, `HEAD` | against the `ETag`: `412`, `304`; on `PUT` or `DELETE`: `501` |
| `Content-Type` | `PUT` | stored with the object, as the index's content type (see "The index"); `application/octet-stream` if absent; one outside that shape is `400 InvalidArgument` |

### Answers

| Answer | Status | Fields |
|---|---|---|
| put stored | `200` | `x-bramble-ack: stored`, `ETag`, `x-amz-checksum-sha256` |
| put safe within the wait | `200` | `x-bramble-ack: safe`, the same |
| put stored, wait over before safe | `202` | `x-bramble-ack: stored`, the same |
| get found | `200` | the bytes, `Content-Type` as stored, `ETag`, `x-amz-checksum-sha256` |
| head found | `200` | as a get, `Content-Length` the size, no body; from the index alone |
| the index names nothing | `404 NoSuchKey` | |
| named, no reachable box has the bytes | `503 ObjectUnavailable` | `x-bramble-unavailable: <hash>` |
| delete | `204` | `x-bramble-existed: yes` or `no` |
| listing | `200` | `Content-Type: application/xml`, a `ListBucketResult` (below) |

`ETag` is the object's SHA-256 in 64 lower-case hex digits, in quotes; `x-amz-checksum-sha256` is
the same hash in base64. Errors carry S3's XML body,
`<Error><Code>…</Code><Message>…</Message></Error>`, except on `HEAD`. Other errors: `400`
`EntityTooLarge`, `InvalidRequest`, `InvalidArgument`, `InvalidURI`, `InvalidBucketName`,
`KeyTooLongError`, `RequestHeaderSectionTooLarge`, `RequestTimeout`; `405 MethodNotAllowed`;
`411 MissingContentLength`; `501 NotImplemented` (bucket operations other than the listing,
`POST`, other query parameters, `Transfer-Encoding`, `Content-MD5` and the CRC and SHA-1
checksums, conditional writes); `503 SlowDown` (too many connections, or no room) and `503
ServiceUnavailable` (not a member, the map refused the index write, the node stopping). An
answer given before a body was read closes the connection.

### Listing

`GET /<bucket>?list-type=2` (or `/<bucket>/?list-type=2`) lists the bucket's objects, as S3's
`ListObjectsV2` does, from the node's index ("Listing", under "Store"): the store's prefix is
`<bucket>/` and the `prefix` parameter. A **bucket** is a name, not a thing: nothing creates or
stores one, and listing a bucket that no key names answers an empty list, not `404
NoSuchBucket`.

| Parameter | Meaning |
|---|---|
| `prefix` | only keys that start with it (after the bucket); the whole prefix within 250 bytes, or `400 InvalidArgument` |
| `delimiter` | roll keys up at it into `CommonPrefixes`: 1 to 32 bytes, or `400 InvalidArgument`; an empty one is none |
| `max-keys` | entries per page: 1,000 if absent, and at most 1,000 (more is taken as 1,000); objects and common prefixes count alike |
| `continuation-token` | the `NextContinuationToken` of the page before; one this node could not have given is `400 InvalidArgument` |
| `start-after` | start after this key (after the bucket); ignored when a token is given |
| `encoding-type=url` | percent-encode keys, prefixes, the delimiter and `start-after` in the answer: every byte but `A-Z a-z 0-9 - . _ ~ /` as `%XX` |
| `fetch-owner`, `x-id` | taken and ignored (there are no owners) |

Any other parameter is `501 NotImplemented`, a parameter given twice is `400 InvalidArgument`.
Parameters are percent-decoded; `+` is itself, not a space.

The answer is S3's `ListBucketResult` (namespace `http://s3.amazonaws.com/doc/2006-03-01/`):
`Name`, `Prefix`, `Delimiter` (if given), `MaxKeys`, `EncodingType` (if given), `KeyCount` (the
entries in the page), `IsTruncated`, `ContinuationToken` (if given), `NextContinuationToken`
(if there is more), `StartAfter` (if given); then one `Contents` per object (`Key`, `ETag` as for
a `GET`, `Size`, `StorageClass` `STANDARD`) and one `CommonPrefixes` per common prefix
(`Prefix`), each in key order. There is no `LastModified` (no modification time is kept) and no
`Owner`. The continuation token is the lower-case hex of the object key (bucket included) that
the next page starts at.

Without `encoding-type=url`, keys are written as XML text, with `&`, `<`, `>`, `"` and `'`
escaped. A key that XML 1.0 cannot carry as it is (not UTF-8, or holding a control character,
`U+FFFE` or `U+FFFF`; tabs and line ends among them, which a parser would change) makes the
whole page `400 InvalidArgument`, naming `encoding-type=url`, which every key can be listed with.

### Bounds

32 connections; four requests holding object bytes at once (a `PUT` until its body is handed to
the store, a `GET` or a listing until its answer is written; a request without room waits
unread up to 10 s); a connection idle 15 s is closed; a head must arrive within 10 s of its
first byte, a body within 30 s of its head; an answer not written within 30 s is dropped. A
listing page is at most 1,000 entries, about 1.5 MiB of XML at the longest keys, and costs at
most 1,001 searches of the index.

## Apps

Implemented by `crates/bramble-apps`: one sans-IO reconciler per node that reads desired state
from the shared map ("State") and decides, on every box alone, which app replicas that box runs.
It sends no messages of its own: boxes coordinate through the map and through what gossip says
about members, health and incarnations. The golden vectors in `crates/bramble-apps/tests/vectors/`
are the check for the template encoding and placement. The decisions are in
`docs/decisions/0016-app-reconciler.md`.

### Desired state

An app is desired state under the shared key `apps/` ‖ *name*. Its value is the JSON text of a
Kubernetes `apps/v1` Deployment, exactly as the owner gave it, at most 16,384 bytes (the map's
value cap). A tombstone deletes the app.

The text must be one JSON value (RFC 8259) and is read strictly, so every node reads it the
same: UTF-8 only, no byte-order mark, no text after the value, no member name twice in one
object, no lone surrogate in an escape, nesting at most 16 deep. The value must be an object in
this subset:

| Field | Rule |
|---|---|
| `apiVersion` | `"apps/v1"` |
| `kind` | `"Deployment"` |
| `metadata.name` | required; a DNS label: 1 to 63 of `a-z 0-9 -`, a letter or digit at each end; equal to the *name* in the key |
| `metadata.namespace` | `"default"`, or absent |
| `metadata.labels`, `metadata.annotations` | objects of strings, at most 32 entries each; kept, not acted on. A label value is at most 63 of letters, digits, `- _ .`, a letter or digit at each end. The annotation `bramble/lan-name` is the app's LAN name (decision 0030): a DNS label like `metadata.name`, refused otherwise; not part of the template |
| `spec.replicas` | an integer 0 to 16, written plainly (no fraction or exponent); 1 if absent |
| `spec.selector.matchLabels` | required, not empty; every label in it must be on the template with the same value |
| `spec.template.metadata.labels` | required, not empty |
| `spec.template.spec.containers` | exactly one container |
| `…containers[0].name` | required; a DNS label |
| `…containers[0].image` | required; 1 to 255 bytes of printable ASCII (`0x21` to `0x7e`) |
| `…containers[0].args` | strings, at most 64 |
| `…containers[0].env[]` | at most 64; `name` required (letters, digits, `- . _`, not a digit first, given once), `value` a string, `""` if absent |
| `…containers[0].ports[]` | at most 16; `containerPort` 1 to 65535, required; `protocol` `"TCP"` (default) or `"UDP"`; `name` a DNS label of at most 15; a port and protocol given once |

A member set to `null` counts as absent. **Any other member is refused, named by its path**
(`spec.strategy`, `spec.template.spec.containers[0].resources`), unless its value asks for
nothing: `null`, `{}` or `[]` (which `kubectl` writes for empty fields). A refusal lists every
unsupported path and every other problem, in the order of the text, and is the same on every
node. A value in the map that is refused is **not run anywhere**: the app counts as not wanted,
as if deleted, and every node reports why.

### The template and its id

What a replica runs is the **template**: the container's name, image, arguments, environment and
ports. Its canonical encoding, version `1`, with lengths as `u16` (every string is bounded by
the 16 KiB text):

| Field | Bytes |
|---|---|
| version | `u8` `1` |
| container name | `u16` length, bytes |
| image | `u16` length, bytes |
| args | `u16` count, then each as `u16` length, bytes |
| env | `u16` count, then each name and value as `u16` length, bytes, in the order written |
| ports | `u16` count, then each: number `u16`, protocol `u8` (`1` TCP, `2` UDP), name presence `u8` and if `1` a `u16` length and bytes |

The **template id** is `SHA-256("bramble-apps template" 00 ‖ encoding)`. Two Deployments with
the same template id run the same replicas: a change to the count, the labels, the
annotations, the selector or the text's layout replaces nothing.

### Placement

Every member is **eligible**. For an app named *name* each member *n* scores
`SHA-256("bramble-apps place" 00 ‖ len ‖ name ‖ n)`, where `len` is the name's length as one
byte; scores compare as byte strings, highest first, and the members **in reserve** (their facts
state a label, decision 0031) are then moved after the others, each part keeping its order. The
first `replicas` are the app's **chosen** boxes. Placement depends on the members, the reserve
set and the sites only, never on health, and every node computes the same ranking from the same
members.

A node **skips** a box (other than itself) that it has seen `down` for `stand_in` (30 s by
default), or that it has counted on to run the app and seen without a valid endpoint for it
(below) for `stand_in`. The **placed** boxes, in a node's view, are the first `replicas` boxes
of the ranking that it does not skip. A node **owes** a replica of the app if it is placed in
its own view; a placed box that is not chosen is a **stand-in**.

With site labels in node facts (decision 0026), chosen and placed boxes are taken from the
ranking split by site in rounds, as for the store's placement: one replica to each site first, as
far as `replicas` allows, and a skipped box's place goes first to the next box of its own site.
Where no member states a site, placement is the ranking.

### What a box runs

- **Owed.** A box that owes a replica runs one of the current template: it starts one if it has
  none, unless it is waiting out a backoff. A replica of an older template is stopped once the
  box's replica of the current template is ready, or at once if it is not ready itself.
- **Not owed.** A replica that is not ready is stopped at once. A ready one is stopped (its
  endpoint withdrawn first) once every placed box, in this node's view, has a valid endpoint
  naming the current template and is not `down` in its view.
- **Not wanted** (deleted, refused, or this node is not a member): everything stops at once.
- **Failures.** A replica that fails to start or stops by itself is started again after a
  backoff: `backoff` (1 s) doubled at each failure in a row of the current template, at most
  `backoff_max` (30 s). The count resets when a replica of that template is ready. At `give_up`
  (3) failures in a row the box reports that it cannot run the app, and keeps trying.

### Endpoints

A box publishes, under its own owned key for the app, one endpoint per app it runs a ready
replica of: the current template's if that one is ready, else its older ready one. It
withdraws the endpoint (a tombstone) when it has none ready. **What the record must carry**, for
the reconciler: the app's name (in the key), the template id, and the publishing box's
**incarnation** (gossip's, raised at every boot and persisted); for a router, the address the
host gave, as opaque bytes. A record is **valid** for a node if its incarnation is the one that
node's gossip holds for the box now; a record from an earlier boot names a replica that is gone
with that boot, and counts as no endpoint. A box that boots withdraws its own records from
before at first sight. A box that is off cannot withdraw its records: a reader must combine them
with health.

On the node the record is the app network's endpoint, version 2 ("App network", "Records"),
under the box's owned key `ep/<app>/managed`. `bramble-sim` keeps a stand-in record of its own
(key `0x00` ‖ node id ‖ `endpoint/` ‖ *name*; value version `1`, template id `[32]`, incarnation
`u64`, address length `u16`, address): what the machine reads of either is the same.

### Outputs and the host

One call's outputs come in this order: endpoint writes (publish, withdraw), desired-state
writes, stops, starts, replies, events. A host:

- boots the reconciler with the box's incarnation, and hands it the members, the reserve set, the
  health of every member, every member's incarnation when it changes (its own included), the
  desired-state records and decoded endpoint records whenever the map changes (all of them
  after a boot), and what becomes of each replica it started (started, ready with an address,
  failed);
- carries out publish and withdraw as writes of the box's own key in the map, and a
  desired-state write as a map write answered once durable;
- starts a replica by resolving its image to component bytes, reports it ready only when it
  serves, reports it failed when it does not start or stops by itself, and stops it when told
  (no answer is needed);
- holds nothing for the reconciler on disk: replicas are gone with the box.

### On the node

`components/bramble-node` (`apps.rs`, `apphost.rs`) is such a host (decision 0017):

- **Commands** on stdin: `app-apply <document>`, the Deployment's JSON in the node's text form
  (every byte outside printable ASCII, and `%` `"` `\` `@`, as `%XX`: a document of many lines
  is one word, kept byte for byte); `app-delete <name>`; `app-status <name>`. A line is at most
  64 KiB. Replies are `reply command=… app=…` with `applied=yes`, `deleted=yes`, `found=no`,
  `refused=<why>`, or for a status `replicas`, `template`, `placed`, `ready`, `older` (node ids,
  separated by commas) and `lan-name` (decision 0030: the name this box's front holds for the app,
  else the LAN name its desired state gives, with `.local`; for an app with an HTTP endpoint).
- **A replica** is a device `<segment>-<app>-<incarnation>-<n>` on the box's app segment, at an
  address of the box's subnet from host `0x1_0000` to `0x1_ffff`, handed out in turn; at most 8
  at once. Its image names a component and its settings that the box's fabric declares; its
  `env` entries become its config keys; a template with `args` fails to start.
- **Its facts** (decision 0018): after the `env` entries the host adds `app.bramble.app` (the
  app's name), `app.bramble.replica` (the replica's name on its box), `app.bramble.node` (the
  box's node id, 64 hex digits) and, when the node's config sets `apps-store`,
  `app.bramble.store` (the socket address at which the replica reaches its own box's store
  interface, `[fd00:1a::1]:8080`), and when the box states a site label, `app.bramble.site`
  (the label, `cabin`; decision 0028), and its app key, `app.bramble.access-key-id` and
  `app.bramble.secret-access-key` ("Who may ask", decision 0052). A template whose `env` sets any key under `app.bramble.`
  fails to start. A replica ignores facts it does not know, so more may be added.
- **Ready**: a TCP connection to the template's first port is accepted (probed every 200 ms,
  300 ms each); not ready within 30 s is failed. A first port over UDP is ready once the device
  runs. A template without ports fails to start.
- **Failed**: the fabric refused the start, or no longer runs the device (it trapped, its program
  returned, it was stopped, it is gone), asked every second while the box has replicas.
- **Stopped**: after a grace of 1 s, then removed. At boot every replica device the fabric holds
  for the box is removed before anything starts.

### Costs

A still mesh writes nothing: a reconciler writes the map only when a replica becomes ready or
stops (a publish or a withdraw of one key, about 120 bytes with the stand-in record) and when
the owner applies or deletes. It sends no messages and has no timer while no app is wanted.

## The noticeboard

The second app, `apps/noticeboard` (decision 0028): what it stores, and what it answers. It is
an app, not part of the node; it speaks to its box's store interface like any client.

### Keys

In its bucket (`app.bramble-app-noticeboard.bucket`, `board` by default):

| Key | Object |
|---|---|
| `notes/<id>` | a note (below), content type `application/vnd.bramble.note` |
| `copied/<id>` | empty: the note's **mark**, written only after the store answered `safe` to a write of that note |

`<id>` is 8 to 64 bytes of `a-z`, `0-9` and `-`, not starting or ending with `-`, chosen by
whoever adds the note.

### A note

```text
 note = version (u8, 1)
      · at (u64, big-endian): ms since the Unix epoch, the clock of the replica that took it
      · site length (u8, 0 to 63) · site: the site label of that replica's box, or nothing
      · text length (u16, big-endian, 1 to 500) · text: UTF-8
```

Canonical: no trailing bytes; the site a site label (decision 0026) or empty; the text without a
control character other than the line feed and without white space at either end. Any other
bytes are not a note. Golden vector: the note "Milk\nbread" written at 1,767,225,600,123 ms at
`cabin` is `01 0000019b76daa87b 05 "cabin" 000a "Milk\nbread"`.

### Requests

| Request | Answer |
|---|---|
| `GET /` | the page, `text/html; charset=utf-8` |
| `GET /notes` | `200`, `application/json`: `{"board":1,"site":<the serving box's label or null>,"notes":[{"id","text","site","at","copied"}…],"unavailable":n,"unread":n,"invalid":n,"more":bool}`, notes by `at` then id, at most 400; `503` with `Retry-After: 2` if the store cannot list |
| `PUT /notes/<id>`, the text as `text/plain` (UTF-8), at most 500 bytes once trimmed | `201`, the note as JSON, `x-bramble-ack: safe` (copied) or `stored` (saved on one box); the same text again `200`; another text `409`; `503` if the store did not take it |

A note is shown only if the store gives its bytes now: one the index names that no reachable box
can give is counted in `unavailable`, one not given in time in `unread`. `copied` is whether its
mark is listed. A write answered `stored` is **followed**: written again, waiting up to 30 s for
`safe`, until the store says it, then marked; a view follows a note left without its mark for
over 60 s.

## App network

Implemented by `components/bramble-appnet` (addresses and the records' bytes), the app network
consumer and the layer 7 router of `components/bramble-node` (`net.rs`, `ingress.rs`), and
`components/bramble-fabric` (the router device). The decisions are in
`docs/decisions/0015-app-network.md`. Nothing here travels on links between nodes: the records
are entries of the shared map, and the router's requests are HTTP on the app network.

### Addresses

Every app subnet of a mesh lies in its prefix, a /48 inside `fd00::/8`; every box's subnet is a
/96 under it; a device on a box's app segment has an address in that box's subnet, chosen by
the box (its router is host 1).

```text
 mesh prefix = fd · SHA-256("bramble-appnet mesh" 0x00 · mesh id)[0..5]               /48
 box subnet  = mesh prefix[0..6] · SHA-256("bramble-appnet box" 0x00 · mesh id · node id)[0..6]   /96
```

For mesh id `07…07` and node id `09…09` (32 bytes each): `fd44:4174:2d57::/48` and
`fd44:4174:2d57:3046:d057:82f5::/96`.

### Records

Both are owned keys of the box they describe (`0x00`, its node id, then the name), so only that
box writes them.

| Name | Value |
|---|---|
| `net` | version `u8` = 2 · subnet length `u8` · subnet `[16]` (host bits zero) · transit `[16]` · system marker `u8` (0 none, 1 one follows) · [system address `[16]` · link port `u16`] (35 or 53 bytes) |
| `ep/<app>/<replica>` | version `u8` = 2 · kind `u8` (1 HTTP, 2 socket) · address `[16]` · port `u16` · incarnation `u64` · template marker `u8` (0 none, 1 one follows) · [template id `[32]`] (29 or 61 bytes) |
| `reach` | version `u8` = 1 · count `u8` (1 to 4) · count × (kind `u8` (1 given, 2 reflexive) · family `u8` (4 or 6) · address `[4]` or `[16]` · port `u16`) (decision 0025) |

`transit` is the box's router's address on the link between boxes: not unspecified, not
multicast, not inside the subnet. An endpoint's address is not unspecified, loopback or
multicast, and its port is not 0; its incarnation is the publishing box's (gossip's) when it
wrote the record. `<app>` and `<replica>` are DNS labels in lower case: 1 to 63 of `a-z 0-9 -`,
no `-` at either end. The reconciler's record for an app on a box is `ep/<app>/managed`, with its
template; a record placed by hand (`endpoint-put`, any other replica name) has none. A decoder
takes exactly these lengths and refuses any other version, kind or marker (version 1, 20 bytes
without incarnation or template, is no longer read; nor is `net` version 1, 34 bytes without the
system marker). A system address lies in the system prefix, is not its own address, and has a
port other than 0. A `reach` record's endpoints are strictly ascending by kind, family, address
bytes and port; none has port 0 or an unspecified, loopback, multicast or broadcast address,
and none is an IPv4-mapped IPv6 address. Golden vectors are in `bramble-appnet`.

### Routes

A box routes another box's subnet via that box's transit address while the other box is a
member, has a `net` record, is not `down` in this box's health, and its subnet overlaps no
other member's (a box that reads two overlapping subnets routes to neither, and prints
`appnet-conflict`). Its own router has its transit address on port 0 and host 1 of its subnet
on port 1. It is programmed through `bramble:node/fabric` at most once every 500 ms: its ports
by its device spec, which holds no routes, and its static routes in place by the router's
command `routes-replace` with the whole table (decision 0019; before, every new table recreated
the router).

A box between sites (decision 0026) routes on its LAN only to members **at its place** (below):
their subnets as above, and their system addresses (a /128 via their transit address) whatever
their health. A member whose place is not known yet gets no LAN route. A box not between sites
routes as above.

### System addresses (decision 0019)

- The **system network** is `fd62:7261:6d00::/48`. The host gives each box one **system
  address** in it (config `system`, `[<address>]:<link port>`), which its node holds on its
  system interface as a /128, with the whole prefix routed via `fe80::1`, the box router's
  system port. The node takes links there too, beside `listen`.
- The node publishes it in its `net` record (version 2). Every member dials every other
  member's system address it reads there (once per address). Two members naming the same
  address: `system-conflict owner=<node id> address=<address>`, once each, and nothing more.
- The box's router routes the node's system address on its system port (`<address>/128 port 2`).

### Tunnels (decision 0019)

Nothing here travels on links between nodes either; what crosses between sites is wasmnet's
tunnel format (Geneve data and STUN checks on UDP 6081), between the routers, and node links
inside it.

- A box with an outer address (config `outer`) keeps the **entry tunnel** on its router once it
  is a member: name `entry`, keyless, no candidates, id
  `entry tunnel id = SHA-256("bramble-appnet entry tunnel" 0x00 · node id)[0..3]` as a
  big-endian 24-bit number, 1 if it is 0. For node `09…09` (32 bytes): `0x5168bb`, 5335227. It
  carries the whole system prefix (`fd62:7261:6d00::/48 tunnel entry`), and inner packets that
  arrive through it pass only as TCP to the node's system address and link port
  (`allow-add entry tcp to <address>/128 dport <port>`) or as answers of flows that left
  through it.
- A box given a contact (config `contact`,
  `<node id in lower-case hex>@[<system address>]:<link port> via <outer address>`, canonical)
  adds the **contact tunnel**: name `contact`, keyless, the contact's entry tunnel id, the
  contact's outer address as its one candidate, a route to the contact's system address
  (`<address>/128 tunnel contact`); and dials the contact's system address. If the tunnel fails
  (no answer for the router's 20 rounds of 100 ms), it is removed and added again 5 s later.
  A contact may also be given at run time, with the line `contact <the same text>` (decision
  0059): kept from then on as a configured one, the tunnel added at once if the router is
  programmed, then the dial. Answered `reply command=contact contact=<node id>`, or `refused=`
  for a text that is not canonical, a box with no system address, or another contact still
  being tried.
- Transit addresses of tunnel ends: `fd`, the first 14 bytes of the box's node id, and 1
  (`entry`) or 2 (`contact`), a /128. They name the tunnel's end only.
- A box with a contact has a router before it is a member: without port 1's address and without
  routes, until it knows its subnet; then the router is recreated once with it, and the tunnels
  are added to it again with their rules, routes and peers. A box's router port 0 may also have
  an IPv4 address and the home router as its IPv4 default route (`bramble-fabric`'s `ipv4`,
  `ipv4-gateway`), for the tunnels' outer packets.
- A member whose network record names this box's own transit address (another site with the
  same LAN) gets no route to its app subnet.
- The node follows the router's tunnel events without polling and prints each as `tunnel
  name=<tunnel> change=<added|removed|up|roamed|down|failed|reflexive|candidate>`, with `peer=`
  (up, roamed) or `endpoint=` (reflexive, candidate); `tunnel-add` when it asks for one, with
  its `routes` and `inbound` rules; `tunnel-remove` when it removes one.

### Pair tunnels and paths (decision 0025)

- A member with a system address and an outer address or a contact publishes its **reach
  record** (`reach`, above): its outer address as `given`, and the last outer endpoint another
  box's router saw for it (a `tunnel-reflexive` of any of its tunnels but `entry`) as
  `reflexive` when it differs. It writes it again when that changes; `reach outer=<kind>:<ip:port>,…`
  once written.
- Such a member keeps one **pair tunnel** per other member with a system address that is at
  another place: name `p-` and the first 15 bytes of the other's node id in hex; id
  `pair tunnel id = SHA-256("bramble-appnet pair tunnel" 0x00 · lower node id · higher node id)[0..3]`,
  big-endian, 1 if 0 (for `01…01` and `02…02`: `0x085568`); transit address `fd`, 7 bytes of
  its own node id, 8 of the other's, a /128; the other's reach endpoints as candidates;
  `keepalive 500ms dead 1500ms`; inbound rules `tcp to fd62:7261:6d00::/48 dport <port>` for
  each link port among the members' system addresses (changed in place when one is added), and
  `any to <the mesh's prefix>` once the box knows its mesh (decision 0026: app traffic), so both
  a box's own node and subnet and those it relays to are reached through it, and nothing else.
  Another member is **at this place** when its reach record shares an address with this box's
  (one router in front of both); a member without a reach record gets a pair tunnel only from a
  box with an outer address, with no candidates (it waits to be checked).
- A pair tunnel that fails is removed and added again with every place it was given, after 5 s;
  while it has never been up, the wait doubles each time, up to 60 s.
- Once the pair tunnel to its contact is up, a newcomer removes its contact tunnel, for good.
- A newcomer whose contact is at its place (both reach records share an address: it reached the
  contact through its own home router) removes its contact tunnel, for good, once it is a member
  (decision 0026).
- **Paths.** Each member with a pair tunnel is routed (its system address as a /128) over that
  tunnel while it is up (`direct`), else, by a box with no outer address, over the pair tunnel
  to the **relay**: the member of lowest node id that has a `given` endpoint and whose pair
  tunnel is up (`relay`), else not at all (`none`). A box with an outer address never relays
  (decision 0062): its path is `direct` or `none`, and with `none` the entry tunnel's route for
  the system prefix carries the member's packets (to the newcomer that came in by it). So a
  packet's path ends within two hops and never returns to a box it left. A box may have both an
  outer address and a contact: it joins through the contact and keeps its own entry tunnel once a
  member. These routes go with the router (`tunnel-routes` of `bramble:node/fabric`'s
  `router`, after the tunnels' own in the same `routes-replace`), programmed at once when a path
  changes, without the 500 ms gap. Each change: `path peer=<node id> via=direct tunnel=<name>`,
  `via=relay relay=<node id> tunnel=<name>` or `via=none`. A member whose path opened is dialed
  again soon, its backoff started over.
- **App subnets** (decision 0026). Each member's app subnet goes over the same tunnel as its system
  address, in the same table; with no path, nowhere.
- A relay does nothing of its own: its router forwards between its pair tunnels by their routes.

### Layer 7 router

On the node's `ingress` address, HTTP/1.1, one request per connection.

- The app is the first label of `Host` (before any `.` or `:`), which must be an app name;
  `400` otherwise. A `Host` of one label and `.local` is a **LAN name** (decision 0030): the app
  whose LAN name it is, or whose name this box's front holds for it after a conflict
  (`noticeboard-2.local`); `404` if no app has it. No endpoint of that app in the map (counting a
  reconciler's endpoint only while the app is wanted): `404`. None live: `503`.
- The replica is the next, in turn, of the app's live HTTP endpoints, in key order (owner's node
  id, then replica name), counted per app on each box. Live:
  1. its owner is this node, or a member this node sees `up`; its owner's `net` record holds its
     address;
  2. its incarnation is the one this node's gossip holds for its owner now;
  3. it has not failed here in the last 5 s;
  4. if it names a template: this node's map holds a valid Deployment of the app, and the
     endpoint names its template, or no endpoint of the app that names it is live by 1 to 3.
- Sent on: the request line as received (`HTTP/1.1`), the fields without `connection`,
  `keep-alive`, `proxy-connection`, `te`, `trailer`, `upgrade`, `expect` and
  `x-forwarded-for`, then `x-forwarded-for: <client address>` and `connection: close`, then the
  body (`Content-Length` only, at most 1 MiB; `Transfer-Encoding` and `Upgrade` are `501`).
- Answered: the replica's status line (as `HTTP/1.1`) and fields without the hop-by-hop ones,
  then `x-bramble-replica: <replica>` and `connection: close`, then its bytes until it closes.
- A box with a system address connects to a replica from it (decision 0026): every member routes
  it back over its paths, where a LAN address would name a box on the replica's own LAN. The
  host routes the unique local range (`fd00::/8`) through the box router's system port.
- A replica not connected within 300 ms, or closing before an answer, is left out for 5 s and
  the next is tried, up to 3 replicas; once a request was sent, only `GET`, `HEAD`, `PUT`,
  `DELETE` and `OPTIONS` are sent again (`502` otherwise). No answer head within 10 s: `504`.
- A replica that answers `503` to one of those methods is not left out, but the request goes to
  the next live replica in turn, within the same 3; when none is left, the last `503` is relayed
  as it came (decision 0018: a replica whose store cannot give the page now says so with `503`
  and `Retry-After`).
- Limits: 64 client connections (`503` past it), heads of 8 KiB and 32 fields, 10 s for a head,
  30 s for a body, 30 s without progress while an answer is relayed.

### Layer 7 out: the router's out side (decision 0067, stage b1.5)

The node's forward proxy for the box's own devices (`bramble-node`'s `forward`, config
`http-out`). Requests and answers are HTTP/1.1 as `bramble-http-wire` reads and writes them, the
one codec of the requesting device's adapter (`bramble-http-out`), the out side and the HTTP edge
device.

**Who may ask.** The out side listens on the node's address on its **system segment**,
`169.254.1.1:3128`, and nowhere else. The segment's IPv4 range, `169.254.1.0/24`, is link-local
(RFC 3927): no router forwards it, and the box's router has no IPv4 address on its system port,
so a packet from the box's LAN or from another place cannot reach it: in the scenario a LAN
host routed through the box's router gets `RemoteUnreachable` from the router. On the node's
system address (`fd62:7261:6d00::<i+1>`), which the box's router does route, nothing listens on
3128: in the scenario a LAN host's connection there is never answered (it times out), and from
another place the box's router drops it at its tunnel's filter before it reaches the node. A connection whose source is
not in `169.254.0.0/16` is answered `403` with `bramble-refused: not on the system segment`. Its
requests are unsigned: R6's rule, callable by the box's own devices only. `scenarios --test
meeting` shows a request from the LAN and one from another place not answered, and the drop at
the box's router.

**A request out.** One per connection, in absolute form (`GET https://relay.example/v1/info
HTTP/1.1`, also for an `https:` URL), or a WebSocket's handshake in absolute form (`Upgrade:
websocket`, version 13, a key of 16 bytes). The rules are an allow-list of entries, each a
requesting device (its address on the segment), a scheme, a host and port, and a path prefix;
empty by default. Config `meeting` (`169.254.1.2 https://relay.example`) gives the one rule of
R11: the meeting device to its relay, every path. A request no rule names is answered `403` with
`bramble-refused: not allowed`. An allowed one goes to the box's HTTP edge device (config
`http-edge`, `169.254.1.3:3128`), still in absolute form, with `Host`, `Content-Length`,
`Transfer-Encoding`, `Connection` and what it names, `Keep-Alive`, `Proxy-Connection`,
`Proxy-Authorization`, `TE`, `Trailer`, `Upgrade` and `Expect` left out; a box with no edge device
answers `502`. The answer is read whole and written back with its own `Content-Length` and
`Connection: close`, without its framing fields, the fields of its connection, and **every
`bramble-refused`**: a device hears that field only from its own box.

**A WebSocket** is opened hop by hop: the handshake goes on with a key of the node's and the
device's subprotocols, the edge's `101` is checked against that key, and the device gets a `101`
for its own key with the subprotocol chosen. A handshake the edge does not accept is answered as
a request's. Then messages go both ways one at a time, each read only once the last is written;
the device's frames are masked, the node's to the edge masked anew; a ping is answered on its
hop; a close from either end is sent to both, with its code, and ends the WebSocket.

| what | bound | past it |
|---|---|---|
| exchanges at once, WebSockets included | 16 | `503`, closed |
| a request head | 8 KiB, 64 fields | `400`, closed |
| a request body (`Content-Length`; a transfer coding or `CONNECT` is `501`) | 64 KiB | `413` before it is read |
| an answer's head; its body, read whole | 8 KiB, 64 fields; 1 MiB | `502` |
| a WebSocket message, either way | 64 KiB | closed both ways with `1009` |
| a request from its first byte; an answer from the request's end | 10 s; 30 s | `408`; `504` |
| a WebSocket with nothing either way | 120 s | closed both ways with `1001` |

**Lines.** On the node's journal, one per request out, never a path, a query, a field or a body:
`http-out device=<a> method=<m> target=<scheme>://<host>:<port> status=<n> bytes=<in>/<out>
ms=<n>`, or `refused=<words>`, or `status=<n> reason=<words>` for an answer of the out side's own;
`ws-out device=<a> target=... status=<n>` when a handshake is answered, and `ws-out device=<a>
target=... closed=<code> messages=<in>/<out>` when it ends.

**The meeting device's endpoints** (decision 0067, sections 12.2 and 11.12). A request for the
out side itself, in origin form or with `169.254.1.1:3128` as its authority, under the same
conditions as a request out (from the system segment only; from anywhere else the connection is
refused `403` before a byte is read):

- `GET /contact`: `200`, `text/plain`, the node's contact as config `contact` writes one
  (`<node id>@[<system address>]:<port> via <outer address>`), or `404` if the box has no system
  and outer address.
- `POST /contact` with a contact's text as its body (at most 512 bytes): the node's `contact
  <text>` command, as typed by the owner (decision 0059), answered `202`; `400` for a body that
  is not a contact's canonical text.
- `GET /held` (**a stopgap**, section 11.12): `200`, `text/plain`, the objects this box holds on
  its disk, one hash of 64 lower-case hex digits per line, ascending, at most 1,000 (the first of
  them: a box that holds more says fewer, an undercount); empty when it holds none. Not
  journalled: the meeting asks every 2 s. It lets a box that is a place of one box (`brambled`,
  whose meeting device is given `app.bramble-meeting.held=node`) say in its `held` line what its
  place holds, as a tab's page writes it to the meeting's disk. It ends when the store's holders
  confirm each other and the node says itself whether a copy is held at another place (section
  11.11).
- Anything else: `404`. These are all the power the endpoints give: the node's contact line, the
  one command, and the list of what the box holds. The first two are journalled `node-contact
  device=<a> asked=<read|write> status=<n>`, never the text.

**The HTTP edge device** (`bramble-http-edge`, `x<i>`) is started by the node at its boot through
`bramble:node/fabric`'s `start-device edge`, as the box's embedder declared it (fabric config
`device.edge`, written by `bramble-box`), only on a box with `http-edge`. It listens on
`app.bramble-http-edge.listen`, reads each request with the same codec, makes it through its two
imports (`wasi:http/client`, `bramble:http/websocket`), and writes the answer back whole; an
import's `forbidden` (a refusal by whoever serves it) is `403` with `bramble-refused`, which the
node strips; a failure is `502`. It holds no rules, lines or bounds of its own.

**The place's two devices** (stage b1.5, second slice): a node with `meet=on` starts, at its boot,
`start-device meeting` and then `start-device home`, as its embedder declared them (`bramble-box`'s
`Meet`): the meeting device `m<i>` at `169.254.1.2` with its own disk `meeting` (key
`signaller-root`, the root's text, put there by its host; the node never sees it), and the home
router `h<i>` (port 0 `10.0.0.254/24` on the LAN, port 1 cabled to `m<i>`'s port 1 at the place's
outer address in `198.18.0.0/15`, translating, UDP 6081 forwarded to the box's router). A
declaration's words: `<key>=<value>` (the value `%XX`-escaped), `@<port>=<device>[:<port>]` (a
cable), `@disk=<name>` (a disk). The meeting device reads its disk again each second until it
holds a root. Nothing of this crosses a wire of its own: what the place says to other places is
the link's, below.

**On `brambled`** (`--meet`, stage b1.5, fifth slice): the box's router has the uplink and the
home router both. Its IPv4 routes are then `198.18.0.0/15 via 10.0.0.254` (the fabric's
`ipv4-gateway-to`), `default via 10.255.255.2` (the uplink, which also takes the host's loopback
at its inside address `198.51.100.1` when the grant names it), and the system segment's `/32`s;
the meeting device's gateway is the router (`169.254.1.254`). The box's switch takes the node on
port 0, the router on port 1, the peer hosts' edges after, and the home router on its last port
(`bramble_box::Place::home_port`). The place's outer address and the home router's MAC are
the box's **ground**, a file `<dir>/ground` of three lines, each ended by a line feed:

```text
bramble-ground 1
outer=<a.b.c.d>          in 198.18.0.0/15, not 198.18.0.0, not 198.19.255.255
mac=02:xx:xx:xx:xx:00    lower-case hex
```

one text per ground (`bramble_box::Ground::from_text` refuses any other), drawn once from eight
random bytes (`Ground::draw`: the outer address from the first four, the MAC's middle four from
the rest) and kept.

## Visitors: the front

How a device on a site's LAN that is not a member reaches the apps (decisions 0023 and 0030).
The records and the ranking are implemented by `components/bramble-appnet` (`front.rs`), the
rule by the node's app network (`components/bramble-node`, `front.rs`), the device by
`components/bramble-front`. Golden vectors in `bramble-appnet`.

### Records and derived values

```text
 key      "front/" · site label (0 to 63 bytes; empty: the boxes that state no site)   shared
 address  = version (u8, 1) · IPv4 address (4 bytes) · prefix length (u8, 1 to 32)
 MAC      = 02 · the first 5 bytes of SHA-256("bramble-appnet front mac" 00 ‖ mesh id ‖ len ‖ site)
 rank     = SHA-256("bramble-appnet front rank" 00 ‖ mesh id ‖ len ‖ site ‖ node id)
```

`len` is the site label's length as one byte. The address record is exactly six bytes; an address
that is unspecified, loopback, multicast or broadcast, or with a prefix of 30 or shorter the LAN's
first or last address, is refused. Golden vectors: `01 0a 00 00 fa 18` (`10.0.0.250/24`); with
mesh id `07 × 32`, the MAC of `home` is `02:ce:0c:1f:90:9b` and node `[1; 32]`'s rank there starts
`f3 5f b8 71`. The owner writes the record on any box: `front-set <site> <a.b.c.d/len>`,
`front-delete <site>` (`-` for the unlabelled site), answered `reply command=front-set site=…
written=yes`.

### Who holds a site's front

The **candidates** of a site are the members whose facts state that site (or none, for the
unlabelled site) and carry the front field; a box counts itself by its own config. The
**ranking** puts candidates in reserve (their facts state a label, decision 0031) after the
others, each part by rank, lowest first.

A **front claim** (decision 0035) is a box's own record that it holds its site's front:

```text
 key    0x00 · owner's node id · "front"                                              owned
 claim  = version (u8, 1) · the owner's incarnation (u64, big-endian)
```

Exactly nine bytes; anything else is refused. Golden vector: `01 01 02 03 04 05 06 07 08`
(incarnation `0x0102030405060708`). A claim is **live** while its incarnation is the one gossip
knows its owner to be in now. Claims are compared by the counter of their entry's version in the
map (decision 0033), lower being older.

The **holder** in a box's view: of the candidates that are `up` in its view (itself `up`), the
**tier** is those not in reserve if any is, else those in reserve; in the tier, the one with the
oldest live claim (ties to the first in the ranking), or with no live claim in the tier the first
in the ranking. Every box computes this alone from what it holds; nothing is elected.

A box **holds** its site's front while it is the holder in its own view, the site has a service
address, and the box is **settled**: it has seen every other candidate of its site `up` since it
last became a member, or 5 s (gossip's `suspect`) have passed since. A box that does not hold the
front yet also waits until every other candidate of its site that is `up` in its view (in its
tier or a better one) has been `up` for 2 s, for that candidate's claim to arrive by repair. It
asks its fabric for the front when that becomes true (`set-front`) and removes it when it stops
being true; its first ask after a boot is a removal. Holding a front and no live claim of its
own, it writes its claim; holding none, it deletes a claim of its own that is dead or that another
box's beats. No message is added: claims ride the shared map.

So a holder keeps the front while it is `up`; a box that comes back (a new incarnation, its old
claim dead) finds the holder's live claim and does not take it back; two holders that could not
hear each other (a cable pulled inside a site) settle on the older claim as soon as they hear each
other; a box in reserve gives way to a box that is not as soon as one is `up`, its claim deleted.

The front it asks for: the service address and its prefix length, the MAC, the box's relay target
(config `front`), and the LAN names, in ascending order, of every app the map wants whose first
port is TCP: the annotation `bramble/lan-name`, else the app's name; of two apps with one name,
the one whose name sorts first has it.

### The front device

A device on the site's LAN with the service address and MAC (`ipv4`, `mac`), config
`app.bramble-front.relay` (`ip:port`), `app.bramble-front.names` (labels, separated by commas) and
`app.bramble-front.listen` (default 80).

- **mDNS** (RFC 6762), IPv4, `224.0.0.251:5353`, each name claimed on its own: three probes
  (type `ANY`, the first with the QU bit, an `A` record in the authority section) 250 ms apart,
  after 0 to 249 ms derived from the name (FNV-1a of `<name>.local`, modulo 250); two
  announcements 1 s apart, from 250 ms after the last probe; TTL 120 s. Answers from the end of the
  probes. A response holding an `A` or `AAAA` record for a claimed name other than the front's own
  `A` record is a conflict: the name becomes `<name>-2`, `-3`, …, probed at once. A query while
  probing with records for the name in its authority section is settled by §8.2's order; equal
  records go on. A question for a held name, class `IN` or `ANY`: from a port other than 5353, a
  unicast answer with the query's id and question, TTL at most 10 s, an `AAAA` question answered
  with no records; with the QU bit, unicast to port 5353; otherwise multicast. A known answer
  with at least half its TTL left is not repeated.
- **Relay**: each TCP connection accepted on the listen port is connected to the relay target
  (3 s to connect, closed otherwise) and the bytes of each side are handed to the other as they
  come, unread, until both sides have ended. At most 256 at once.
- **Events** (its journal): `front-listening`, `front-probing`, `front-named {asked, name,
  address}`, `front-conflict`, `front-renamed {asked, from, to}`, `front-probe-lost`,
  `front-answered`, `front-relay-failed`, `front-error`.

The node follows `front-named` through `front-events` and prints `front-named app=… name=…`;
`app-status` shows `lan-name=`, the name its front holds or the one the desired state gives;
`front` replies with `site`, `address`, `holder`, `mine` and `names` (`app:name`). Events:
`front-holder site= node=` (or `node=none`), `front-take` and `front-change` (`site`, `address`,
`mac`, `names`), `front-release` (`site`, `holder`), `front-failed`, `front-claim` and
`front-unclaim` (`written=yes|no`: the map took this box's claim, or its deletion; decision
0035).

## Places of one key: the door and the owner channel

Nothing here travels on links between nodes. These are the words between **places** of one
owner key, each a linked tab of the page or a `brambled` box started with `--meet`, which find
each other through the signaller and link over WebRTC (decisions 0061, 0064 and 0067). A page
and a box speak them alike: the page in `web/src/door.ts` and `web/src/lines.ts`, the box in
`bramble-door` and `bramble-carrier`.

### Rooms

Every room is the signaller's `pk` room derived from the key's **signaller root** (above, "Owner
secret text"; siggy's `specs/passkey-keys.md`), under the application `bramble-tabs`, generation
0:

| Room | Label | Roles |
|---|---|---|
| the **door** | `bramble-tabs/home/door` (siggy's `homeLabel`) | the **keeper** waits there as responder, on the relay's doorbell; every other place calls in as initiator |
| a **pair room** | `bramble-tabs/pair/<a>/<b>` (siggy's `pairRoom` of the two names) | the name first in byte order is the initiator |

A place's **name** is 4 random bytes drawn when it starts (a tab at each load, a box at each
start), written as 8 lower-case hex digits. A box holds the root as a **signaller root text**
(`BRAMBLE-SIGNALLER-ROOT:`, the owner secret text's shape under its own prefix and check domain
`"bramble-owner signaller root text"`; vectors in `crates/bramble-owner/tests/vectors/root.txt`),
written by the owner's tool (`brambled ctl <dir> enter`) to `<dir>/meeting/signaller-root`, one line
and a line feed, readable by its owner only, once the box entered; never typed to a node. That
file is the key `signaller-root` of the meeting device's disk `meeting`, which `brambled` serves
from `<dir>/meeting/` to that device alone.

### The door's rules

- A place that starts **calls in** at the door for 5 s, ringing up to twice. Answered, it waits for
  the link (and calls again if none came within 75 s); heard by nobody, it **keeps the door**.
- The keeper never rings. After each link through the door it waits at the door again at once.
- A keeper with no link **checks** the door twice, at random moments 2 to 16 s after it took it:
  it leaves the door for a call of 4 s. Answered by another keeper, it becomes that keeper's
  caller (it joins the other's mesh: a tab starts its run again, a box types `contact`).
- The keeper keeps the **roster**: its own name, then each place in the order it came in, at most
  16; it sends the roster over every link whenever it changes.
- A place that hears a roster meets every place of it it is not linked to in their pair room; a
  meeting that gives no link within 90 s is given up until the next roster.
- When the keeper's link closes, the first place of the roster still there (the place itself, or
  one it is linked to) keeps the door at once; the others do nothing.
- Capabilities are minted for each meeting from the room's key, valid an hour.

### The link

One connection per meeting, made by the signaller's session, with three negotiated channels:

| Channel | Id | Label | Kind |
|---|---|---|---|
| the signaller's | 0 | `siggy-signaling` | ordered, reliable (siggy's spec, §14) |
| the **owner channel** | 1 | `owner` | ordered, reliable: the owner lines, one a message |
| frames | 2 | `frames` | unordered, never retransmitted: one Ethernet frame a message, as on a cable |

Each place's network has one edge at its Internet (0058): a frame handed out there goes over the
link that leads to its destination MAC (learnt from the source MACs of the frames each link
brought), and a broadcast or an unknown destination over every link. A frame that came in over a
link goes to the place's own network only, never to another link. Both ends take messages of up
to 256 KiB.

**A box's end** (`bramble-peers`, decision 0067, section 11.8) is standard WebRTC over UDP: one
socket per link at the meeting device's address, ICE, DTLS, SCTP. Its description carries no
candidates; each is trickled after it, and an empty one ends them, as a browser does. Its
candidates are the socket's own address when ICE takes it (never the link-local address of a
box's system segment) and its server-reflexive addresses: to each server `app.bramble-peers.stun`
names (comma-separated, `<address>:<port>` or `<name>:<port>`, a name looked up through the
device's netstack), all at once, one STUN Binding request (RFC 8489, a bare header with a random
transaction id, no attributes, the same id for every server of the link) sent at 0, 0.5, 1.5 and
3.5 s until a success from that server's address answers it with an XOR-MAPPED-ADDRESS (or a
MAPPED-ADDRESS); after the fourth unanswered try the link does without that server. Each distinct
address answered is one candidate, trickled as it comes; the candidates end once every server
answered or was given up. On `brambled` the servers are the one `--stun` names, if any, and the
box router's uplink, which answers Binding requests itself (12.2a; decision 0067, section
11.10).

**The machine's loopback** (section 11.12). A box whose host grants the machine's loopback reaches
it at the inside address `198.51.100.1`, and its meeting device is given
`app.bramble-peers.loopback=198.51.100.1`. Then a candidate it offers at that address is written
`127.0.0.1` (where a browser or another box on the machine sends), and a candidate it hears at
`127.0.0.1` is taken as `198.51.100.1`; nothing else is rewritten, and without the setting nothing
is. A browser's own host candidate is an mDNS name, which a box drops: the box learns the
browser's address from its first check (peer-reflexive).

### Owner lines

One JSON object per message, in exactly the text the page's `JSON.stringify` writes for it: keys
in the order below, no white space, no escapes. Strings hold printable ASCII only (`0x20` to
`0x7e`), without `"` and `\`. A text that is not exactly the text of some line is refused, and a
place ignores a line it refuses; a line never ends a link. The channel is the version: these are
version 1 of channel id 1.

| Line | Text | Bounds | Sent |
|---|---|---|---|
| tab | `{"tab":{"id":"<name>","keeper":<true\|false>}}` | | first, by both ends of every link |
| roster | `{"roster":["<name>",…]}` | 1 to 16 names, none twice | by the keeper |
| want | `{"want":"invites","boxes":<n>}` | `n` 0 to 8, decimal, no leading zero | by a place that joined, once, to the keeper it called |
| mesh | `{"mesh":{"contact":"<contact>","invites":["<invite>",…]}}` | a contact of 1 to 256 characters (config `contact`'s text), 0 to 8 invites of 1 to 4,096, none twice | by the keeper, in answer to `want`: its reachable box's contact |
| held | `{"held":["<hash>",…]}` | 0 to 1,000 hashes of 64 lower-case hex digits, strictly ascending | by every place every 2 s: the objects its boxes that are on and members hold (decision 0062) |

The longest line is a full `held`, 67,010 bytes. A place that gets `mesh` gives its reachable box
the contact (a tab as config when its run starts, a box by `contact <text>` at run time); since
decision 0064 every place's boxes are entered by the key and ask for no invites (`boxes` 0).

Vectors: `crates/bramble-door/tests/vectors/` (`lines.txt`, each line after a name; `refused.txt`,
each refused text after its reason), which the page's lines are checked against
(`web/test/door.mjs`).
