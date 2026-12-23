# Delivery: secrets sealed and delivered

Status: settled, on the answers (2026-12-14) to questions 1 (trusted nodes) and 12 (using a secret is
`invoke`). How a secret's value is carried out once the core has answered
([secrets.md](secrets.md)): the three ways a value reaches its use, each as what its enforcement
point is handed in the answer's terms, and the bytes of a value sealed to its recipients. Delivery
decides nothing; every step below follows a yes and stops at a no.

What is taken: HPKE (RFC 9180) in base mode (§5.1.1), single-shot (§6.1), with
DHKEM(X25519, HKDF-SHA256) (KEM `0x0020`, §7.1), HKDF-SHA256 (KDF `0x0001`, §7.2) and
ChaCha20Poly1305 (AEAD `0x0003`, §7.3), and its key derivation (§7.1.3); the framing around it is
ours (section 4). JWT stays where an outside party demands one: a box's assertion to a provider
(RFC 7523, decision 0078) is made by delivery, never a record.

## 1. Put on a request at the way out

The caller never holds the value (secrets.md, section 3).

| Step | Who | What |
|---|---|---|
| 1 | the out side | asks `invoke` on the destination, with `Fact::Destination`, `Fact::Method`, the caller's port or signature, and, if the caller named one, `Fact::Secret` |
| 2 | the core | answers with the terms `secret: (name, field)` (or `lease: (name, field)`), `drop: [fields]`, `wait`, `body`, from the two grants it found (the destination's and the secret's `toward` it) |
| 3 | the out side | drops the caller's credential fields the terms name and every `bramble-*` field, and sends the edge the request with `bramble-secret: <name> <field>` (or `bramble-lease: <name> <field>`) and `bramble-wait: <ms>`, as decisions 0074, 0075 and 0078 have them |
| 4 | the HTTP edge device | reads the value from where it lives (section 3), puts it in the field, sends the request over `https` only, withholds an answer that echoes it; refuses in its words (`not-https`, `no-secret`, `echoed`, …), which the node maps as today |

The edge holds no rule: it acts only on its node's requests (`not-from-node` otherwise), and the
words it is handed are the core's terms. Today's out rule (`bramble-out-rules`) is the two grants
of step 2, read from a start-up argument until rung W7 makes them records.

## 2. Handed over at a start

| Step | Who | What |
|---|---|---|
| 1 | the point that starts the consumer (the app host for a replica, the node for a box's device) | asks `read` on the set the consumer's desired state names |
| 2 | the core | answers yes only if the set and every secret in it are let; the term `set` names them |
| 3 | the secret manager (rung C3, `service:system/secrets`, one instance per box) | given the answer's set, opens each value (section 4) and hands the names and values to the starting point |
| 4 | the starting point | puts them in the consumer's configuration at its start (`app.<consumer>.<name>`), as the app host puts an app's key today, and forgets them |

A value handed over stays in that process until it ends; a grant taken back stops the next start
(secrets.md, section 3). Kubernetes' lesson, which the survey reports from its documentation,
holds here too: whoever may start a consumer may give it what it is handed, so `manage` on a
deployment that names a set is a grant to weigh as `read` on the set.

## 3. Made for the occasion: a lease

A lease is used as any secret, by `invoke` toward its provider (secrets.md, section 3); step 2's
term is `lease: (name, field)`. What makes its value is delivery's, by kind, as decisions 0078
and 0091 built them:

| Kind | Made by | From | What the edge is handed |
|---|---|---|---|
| `federation` | the edge's lease source | the box's federation key: an ES256 JWT assertion (RFC 7523) exchanged at the provider's token endpoint | `bramble-lease: <name> <field>` |
| `sign-in` | the box's sign-in device, asked by the edge | the provider's sign-in, which the device holds on its own disk | the same |

The making is let by grants stated with the lease (secrets.md, section 3): the edge's `invoke`
on the token endpoint, or on `service:system/sign-in` of its own box, a local grant. The caller
gains neither.

## 4. A value sealed to its recipients

Where a value lives is its **source**: a file of one box (today: `<dir>/secrets/<name>` on the
edge's disk), a lease's source, or a **sealed value** in the mesh, which any box that holds one of
its recipients' keys can open. A sealed value is how a value reaches every box that may carry a
request, without being typed on each (rung C2).

**Keys.** A recipient is a principal with an effective **sealing key** (kind 10 of
[records.md](records.md)): an X25519 key it states itself. A node derives its sealing key from its
node key's secret, so it stores nothing new:

```text
ikm  = HKDF-SHA256(salt = "bramble-access seal key v1", IKM = node secret key (32 bytes), info = "", L = 32)
(sk, pk) = DeriveKeyPair(ikm)          RFC 9180 §7.1.3, for DHKEM(X25519, HKDF-SHA256)
```

A user's device states one of its own the same way from its credential's secret. No conversion
of an Ed25519 key into an X25519 key is used: RFC 9180 does not define one, and a key used for two
algorithms is avoided. The derivation is a convenience, not a rule: a principal whose signing key
is held where no secret can be read from it (a threshold key, a key in hardware) states a sealing
key drawn at random and kept beside it, in the same record ([later.md](later.md), section 1).

**Bytes.** A sealed value is a record of the envelope of [records.md](records.md), section 2,
signed by its writer, **kept outside the record set** (it is replaced, not accumulated), as an
object of the store under `_secrets/<secret id hex>/<sealed value's record id hex>`. What names
it in the set is its **version** (kind 11, below). It is not held to the record
set's bound of 16,384 bytes: its own is its value's (at most 1 MiB, which no credential a
household holds comes near) and 119 bytes a recipient (three byte strings of 32, 32 and 48
bytes in an array), and a decoder checks every length against
the bytes left as records.md, section 1, says:

```text
payload claims:
  iss (1)       the writer, who holds `write` on the secret
  sub (2)       the secret's id, as hex
  iat (6)       the writer's clock; informational
  kind          16 (a sealed value)
  parents       the writer's heads
  -65549 seal = [ version: uint,                         its version's number (kind 11); from 1
                  recipients: [+ [key: bstr .size 32,    a recipient's sealing key (its x)
                                  enc: bstr .size 32,    HPKE's encapsulated key
                                  wrapped: bstr .size 48]], ascending by key
                  ciphertext: bstr ]                     the value and its tag; the value at most 1 MiB
```

**Sealing.** The writer draws a content key `K` (32 bytes) and a fresh pair per recipient:

```text
info_r     = "bramble-access seal v1" 00 ‖ mesh id ‖ secret id ‖ version (u64, big-endian) ‖ key_r
enc, wrapped = SealBase(pk_r, info_r, aad = "", pt = K)         RFC 9180 §6.1, the suite above
ciphertext = ChaCha20Poly1305(K, nonce = 12 zero bytes, aad = info_0, the value)
```

where `info_0` is `info_r` with `key_r` left out. Each `K` seals one value once, so the zero nonce
is never repeated under a key. The binding goes in HPKE's `info` and nothing in `aad`, as RFC 9180
§8.1 asks of single-shot use. HPKE's base mode does not say who sealed; the record's signature
does.

The core draws `K` and each recipient's `ikmE` (the input of RFC 9180 §7.1.3's `DeriveKeyPair`
for the ephemeral key) from 32 random bytes its caller gives, so that it draws nothing itself:
`prk = HKDF-Extract(salt = "bramble-access seal draw v1", random)`,
`K = HKDF-Expand(prk, "content", 32)`, `ikmE_r = HKDF-Expand(prk, "recipient" ‖ key_r, 32)`. An
opener needs neither; they are said so that the vectors below can be made again.

**Each version named in the record set** (the owner's answer, 2026-12-14, night). Every sealed
value has a **version**: a record of kind 11 of [records.md](records.md), in the record set,
signed by the same writer on its heads, that names the secret, the version's number and the sealed
value's record id (claim `version`, −65551). Its writer is whom the evaluator lets `write` the
secret, by the model's own rule: the record set admits a version only from an issuer that holds
`write` on the secret in the version's past, as it admits a statement only from one that holds
`manage` (records.md, section 6, rule 4), and its number must be one more than the highest of the
secret's versions in its past. A version is then a record as any other: it stands while it is
effective (section 7 of records.md), and a taking back of its writer's `write` or key ends it as
it ends a grant the writer made, by its past:

- a version the taking back saw (in the taking back's past) stands: seen stays;
- one made after the taking back (the taking back in its past) is not admitted: its writer no
  longer holds `write` there;
- one made beside it, on any parents (one its writer chose old, or one on records the taking back
  had not seen), is admitted on its past and does not stand once the taking back is held:
  concurrent, the model's own choice, unseen falls.

A version's past is fixed by its parents, as any record's; but unlike a sealed value's, a
version's place among the others is fixed too, since it is in the set: a box that holds the taking
back holds what it saw. So a value its writer's stolen key seals after the taking back, on parents
as old as it likes, does not open wherever the taking back is held, before the secret is written
again or after (`bramble-access`'s law
`a_version_the_taking_back_saw_opens_and_no_other_by_that_key`, in every order of arrival). The
answer depends on the records a box holds and not on the order they came in.

**Opening.** The secret manager of a box finds its own key among the recipients, opens `K`, then
the value. Kind 16 is a kind of [records.md](records.md)'s table not in the record set; kind 11
is in it. The core opens (`Core::open`, [hook.md](hook.md), section 1) only where both hold:

- the principal that states the opener's sealing key is asked `read` on the secret, so that a
  taking back the box has seen stops the next opening (one line, the reader's);
- the value's version is held and stands: a record of kind 11 of the secret that names the value's
  record id, by the value's writer and key and of the value's number. Where none is held the
  opening is refused `incomplete` (the box lacks a record: hook.md, section 4), in words that say to
  ask again once the record set holds it: the opener waits for the record. Where one is held and
  none stands, the refusal is the writer's `write` (`not-granted`), in words that say the version
  does not stand.

Any version that stands opens, an older one too: what was sealed to a box stays its to open until
its own `read` is taken back. Which one a box should use is the next paragraph's.

**Which version.** `Core::version` names a secret's **current version**: of the versions that
stand, those no other that stands has in its past; of several (two writers who did not see each
other, each sealing the same number), the first by the issuer's rank (its shortest chain to root
authority in the version's past, records.md, section 7), then by record id. Both stand and both
open; a box that holds both writes the conflict in its line (`access conflict version=<secret>
records=<a>,<b> current=<c>`, records.md, section 7), which is what the writer whose
version lost is told when its box hears the other. The next seal, made on both, is one more than
either, and current. Nothing is lost: each sealed value keeps its own name in the store.

**Sealing makes both.** `Core::seal` asks the writer `write` and each recipient `read`, numbers the
version (one more than the highest of the secret's versions the box holds), makes the sealed value
and its version on the box's heads, and inserts the version into its own record set; it returns
both, the version to keep and spread as any record and the sealed value to put in the store. A
version made under a grant whose time has passed is admissible as any record is (records.md,
section 6, reads no time); `Core::seal` refuses it at its ask.

**A value and its record apart.** The version is pushed with the records, to every box at once;
the sealed value is fetched where it is wanted. So a box may hold either first:

- a version without its value: `Core::version` names it, and the secret manager fetches its value
  by the name it gives (`_secrets/<secret>/<value id>`) and opens it when it comes;
- a value without its version: refused `incomplete`, asked again when the record set changes; a
  value whose version never comes (its writer's version refused, or never made) never opens.

The window that stays: a box that has not yet heard of a taking back opens what it held before it,
as it would let any grant's use; the taking back closes it on its arrival.

The private key stays with its holder, which gives the core one X25519 result for one `enc`
(`Agree`, hook.md, section 1); HPKE's key schedule is the core's.

**Who is a recipient.** Whom the evaluator lets `read` the secret: each principal that states a
key the writer seals to is asked `read` on it, and a key no principal holds in use (unknown, or
taken back with its record or its credential) is refused. Under trusted nodes (question 1), every
member node that may carry a request for the secret is meant to be one: none of the standing grants
lets a member `read` a secret, so the owner states with the secret a grant of `read` on it to
`members`; the users who hold `read` on it are the others. Sealing
protects a value from a captured cable, a disk taken without its box's key, and a box that is not
a member; not from a member (model.md, section 9). A member removed is told as the list of every
secret it could open (secrets.md, section 6, C10): rewriting each, sealed to the members left, is
what takes it back.

**Not chosen.** COSE_Encrypt with COSE-HPKE (the container that fits the envelope), which is a
draft on this date; when it is an RFC, moving is a re-wrap of the same keys. The age format, which
is a file a person can open by hand but has no single encoding (its stanzas' order is free) and
no `no_std` crate.

**Not chosen** for versions. The sealed value carrying its version (so that an opener never
waits): the version names the value's record id, so the value cannot hold it, and a fourth way into
the set (beside gossip, the admission and the join) would still leave the opener waiting for the
version's parents. A rule of the versions' own (a chain: a version stands only where it sees the
one before it), which ended a backdated value only once a rewrite had seen the taking back and
left it open before; the record set's own rule ends it from the taking back on. A version's number
given by its writer: two writers who did not see each other may give one number, and the model
orders them, so the core numbers it.

**Vectors.** `crates/bramble-access/tests/vectors/sealed.txt`, byte for byte (its test checks
this copy): a mesh of two nodes, each node's sealing key derived from its secret and stated, the
secret `api-key` and the grant of `read` on it to `members`, a value sealed by the owner to both
with every input of its HPKE, its version (kind 11) and two versions refused (a number not due, a
writer without `write`), and its opening by each. The crate's HPKE also passes RFC 9180's own
vector A.2.1 (this suite, base mode), taken from the RFC's text.

```text
# The sealed values' golden vectors (spec/delivery.md, section 4). Each vector is a
# line `name hex` after a line that says what it is. The mesh is bramble-owner's fixed
# owner secret's, as in records.txt; its records go in in the order given.
# the seed
record 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05855a3075820b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db226023408a101a3010120062158200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc3a00010000015840ed7f1fb8bf7f6eaefa0c3eba9f0c5b957d39b09d53b2460644f72f003738cd957d98de22fe1c26ac9a8f387df53db9661e4993265102790bbc9f930501534803
# the mesh id: the seed's record id
mesh 3dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e1
# node a's secret key (the SHA-256 of "node a"), its sealing key's IKM, private and public keys
node-a-secret 4b1c42f33ed7f5ab0fccdfdba63b90b992410467cdd5b3a33f9c1d703f3ef38c
node-a-seal-ikm d6515d4cd112baf87adb30755dd18c83851ce452801ef8a3e0b56e5bc1ceb748
node-a-seal-sk 9875ff536b6152053f39e365e9bb82bf7f39aa4a8eb5667072eb1753fd3f60e2
node-a-seal-pk 48d6d9bebcf0d8263ba8b9d340c70b3031a91531b442672d34e409022ce40d2b
# membership grant by the owner: node a
record 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623908a101a3010120062158203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c703a00010000023a000100018158203dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e158405a36958889f3cefabdc8a0241864f29ed17210b037aaf90cbc045ff4c1b8f8a04327f89172151291c48f28b0f3629cf111f7fcb7cdbd32f3caa63a4d698aa202
# node b's secret key (the SHA-256 of "node b"), its sealing key's IKM, private and public keys
node-b-secret 7a3206c24b6aae62dd2ae856a4a8d2bcd034a6faebf19678a1809c42952360d6
node-b-seal-ikm d4d449dccc88c87920e85bac0ef6abb8edf2cc70eb8abbc074036a8106e158b8
node-b-seal-sk d0ea713bdec4ecc70fbb3c3d20f2ca965459c2aec47d5a2b8dafd8d3ec9ec551
node-b-seal-pk d6f6eb57937627d4ad4838f9475b7277f5cc39de88012eaf3a974336fae1802f
# membership grant by the owner: node b
record 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058e0a5017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332620278403438396232316162386336316532396663323366303939313237393035666163383331393534633438333964623537383866653132333564333437663539613108a101a301012006215820abd4254c3a965c2ce60309d67ae644f8b23ec376b69f91d61bdcd689da5e55123a00010000023a00010001815820e21764c90caa30872862a3c6d09d0eb7f1cc299807c6abbee1ec20cb2fff302f58401357bc05547586396f5cd2a8e9204fc0b8f79a0a1a15ae763066fd96b4de8b31a840ccc0d8ff94e0510672064e7169c8e6ff240badac29acf18bb5f9d3602e0d
# sealing key: node a's, for its node key
record 845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a0589da40178406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623908a101a30101200421582048d6d9bebcf0d8263ba8b9d340c70b3031a91531b442672d34e409022ce40d2b3a000100000a3a000100018158207198838ff51b923581ba5120ebd7cb23d076e107d396f9b02e9e16a7efac51e5584018fb78214e1aba6c7451e16a6d5a12dbbb8aad2b5ab0d32adecf1eb74abe6c6bc74dafd475191494a8041b6b46a4a33e880378c12e4908f5cffdc237ba9add01
# sealing key: node b's, for its node key
record 845826a20132045820abd4254c3a965c2ce60309d67ae644f8b23ec376b69f91d61bdcd689da5e5512a0589da40178403438396232316162386336316532396663323366303939313237393035666163383331393534633438333964623537383866653132333564333437663539613108a101a301012004215820d6f6eb57937627d4ad4838f9475b7277f5cc39de88012eaf3a974336fae1802f3a000100000a3a0001000181582005c81bb41b25b1be3dce97c2bc0337bf3efea779adec6d47031ac0323cc2605c5840aeaf67010c4bb1b1c565f584370692dc8b068dea894fdb4be89dbb75dfc5b3892a628cfcbccabd119c1980f656e6fc41c5818ace3d6386763c2346028f585a08
# statement: secret api-key in default
record 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058aca4017840663037643132613638633965623731653836373761383163663162326564313461346265333562363064323333353533366332373564656332356132656332623a00010000033a00010001815820aad65cd145589525842a378ba7a1d3d9e45a045741faf1852b5aacaf2ad1b6703a00010007a30166736563726574025820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa03676170692d6b6579584039ec08c47a68dcf8242017317c0d47c2d4a3a03ed442ead33f7767493225d7b005919af8154c777bf7f55e8141925f68944b410054d4501307359075011d5209
# grant: members may read the secret api-key
record 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058daa60178406630376431326136386339656237316538363737613831636631623265643134613462653335623630643233333535333663323735646563323561326563326202676d656d626572733a00010000073a000100018158201fd8ccfbc03f4717886ed73ad8ed642c95d1ef376fc2f5486ee00ae699eddce13a000100028164726561643a00010003a3015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa02667365637265740358201fd8ccfbc03f4717886ed73ad8ed642c95d1ef376fc2f5486ee00ae699eddce15840255cb0fed99a5e490f0eff7bb7273daf59f3c9988a5488cdf81ce0ad38e520709e5f495f09679ebedcf79782c6a8ed70f5d980ca6183dd734f636796bf645e0b
# the value sealed, version 1, by the owner at 2027-01-01, to both nodes: the value
value 736b2d6d6164652d75702d30313233343536373839616263646566
# the 32 random bytes the writer drew, and the content key drawn from them
random 5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e
content-key 7ea2eeae156dcb8faa397ca2207dcf017d552eae6da41e1fadc00135c30cb558
# info_0: "bramble-access seal v1" 00, mesh id, secret id, version
info-0 6272616d626c652d616363657373207365616c207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e11fd8ccfbc03f4717886ed73ad8ed642c95d1ef376fc2f5486ee00ae699eddce10000000000000001
# recipient 1, ascending by key: its key, ikmE drawn, info, HPKE's enc and the content key wrapped
recipient-1-key 48d6d9bebcf0d8263ba8b9d340c70b3031a91531b442672d34e409022ce40d2b
recipient-1-ikme df6b8e76be106a6fcc8c81afdbf938512eca38ab969c9129f7ccd682dcfa1672
recipient-1-info 6272616d626c652d616363657373207365616c207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e11fd8ccfbc03f4717886ed73ad8ed642c95d1ef376fc2f5486ee00ae699eddce1000000000000000148d6d9bebcf0d8263ba8b9d340c70b3031a91531b442672d34e409022ce40d2b
recipient-1-enc 260b48fa1c7c208e9c84df658ca21675ff4c008801a5b1136eb4e7c5c3c38c18
recipient-1-wrapped d828b1755c577e817c7121fbe82bc72265f50494e747ef0a96d8305f53897bb49fce29c0131bf18724821c8a8e8b8ae6
# recipient 2, ascending by key: its key, ikmE drawn, info, HPKE's enc and the content key wrapped
recipient-2-key d6f6eb57937627d4ad4838f9475b7277f5cc39de88012eaf3a974336fae1802f
recipient-2-ikme 0758e8f4da6c0be156f28e094d83feb1b882cc6018f4a19544b243f3002fc732
recipient-2-info 6272616d626c652d616363657373207365616c207631003dcdb1569e6a31a20d86d3fc3cf6953827e02bce6c51f259e3f57b447cbb67e11fd8ccfbc03f4717886ed73ad8ed642c95d1ef376fc2f5486ee00ae699eddce10000000000000001d6f6eb57937627d4ad4838f9475b7277f5cc39de88012eaf3a974336fae1802f
recipient-2-enc 96d0ff09370386313488eaf5a3d9362941fdc01901f3635eea067e70d76e4c29
recipient-2-wrapped 6c24c2f19f420abe82e44f868969f77f88f99e143dfb2711e6e8a2c98d4536067ea99cb018db85cbd9fed2f52420b5ef
# the value's ciphertext and tag: ChaCha20Poly1305 under the content key, zero nonce, aad info_0
ciphertext 9678a440d0115126ccb9817f311d5b3c98eeaf4ffe5e64744c2dec0920aba932a37c80049941480182869a
# the sealed value, kind 16, and its record id
sealed 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca05901dea60178406630376431326136386339656237316538363737613831636631623265643134613462653335623630643233333535333663323735646563323561326563326202784031666438636366626330336634373137383836656437336164386564363432633935643165663337366663326635343836656530306165363939656464636531061a6b36ec803a00010000103a0001000181582037ecedebed241a39d229455cc8b53c4713507b4e7854b9504f2aefde295bf5b43a0001000c83018283582048d6d9bebcf0d8263ba8b9d340c70b3031a91531b442672d34e409022ce40d2b5820260b48fa1c7c208e9c84df658ca21675ff4c008801a5b1136eb4e7c5c3c38c185830d828b1755c577e817c7121fbe82bc72265f50494e747ef0a96d8305f53897bb49fce29c0131bf18724821c8a8e8b8ae6835820d6f6eb57937627d4ad4838f9475b7277f5cc39de88012eaf3a974336fae1802f582096d0ff09370386313488eaf5a3d9362941fdc01901f3635eea067e70d76e4c2958306c24c2f19f420abe82e44f868969f77f88f99e143dfb2711e6e8a2c98d4536067ea99cb018db85cbd9fed2f52420b5ef582b9678a440d0115126ccb9817f311d5b3c98eeaf4ffe5e64744c2dec0920aba932a37c80049941480182869a5840bd8dd7e461fdc7595cf5e5e035b0d60e2b5e8e8bb82fd5aed804917161a318d8221923072cdd9336a9f12ac97d23c79676f8b20e9286fe374d4170683d65d900
sealed-id fd123242b3c68bc6c8855184b76f7e14a8a64d8c36ef8c0052c061ca150b6817
# its version, kind 11, by the owner on the same heads: version 1 of api-key, naming the sealed value; and its record id
version 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058f5a601784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262061a6b36ec803a000100000b3a0001000181582037ecedebed241a39d229455cc8b53c4713507b4e7854b9504f2aefde295bf5b43a00010003a3015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa02667365637265740358201fd8ccfbc03f4717886ed73ad8ed642c95d1ef376fc2f5486ee00ae699eddce13a0001000e82015820fd123242b3c68bc6c8855184b76f7e14a8a64d8c36ef8c0052c061ca150b6817584039cd12dc0933ed17788f3766ddf434c69f5654e12d14e03099786afe3a159ed622c6e70de0a5021a31aa7af594cc67efacfebc742d8e81dc566f86f10227a70a
version-id a5b991b9683c03c89cfa2b4c7f26a73faec8053d60b4cd18ecbf22d8bc3946f3
# version 2 of api-key where 1 is due: refused, Version
refused-version-number 845826a201320458200beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cca058f5a601784066303764313261363863396562373165383637376138316366316232656431346134626533356236306432333335353336633237356465633235613265633262061a6b36ec803a000100000b3a0001000181582037ecedebed241a39d229455cc8b53c4713507b4e7854b9504f2aefde295bf5b43a00010003a3015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa02667365637265740358201fd8ccfbc03f4717886ed73ad8ed642c95d1ef376fc2f5486ee00ae699eddce13a0001000e82025820fd123242b3c68bc6c8855184b76f7e14a8a64d8c36ef8c0052c061ca150b68175840d643aa09ecc3e4410c495c05c18d4784b0ab219e6a349a2a492939d5f14320273dbcd8675603078e700acb13cc84a2945d2d9231dfcd34f31dd25d47b3646f0d
# version 1 of api-key by node a, which may read it and not write it: refused, Authority
refused-version-writer 845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a058f5a601784065666437306532663566353265633465323765366437333136316666656562623237383538363062383430616336386438363962373033376639616362376239061a6b36ec803a000100000b3a0001000181582037ecedebed241a39d229455cc8b53c4713507b4e7854b9504f2aefde295bf5b43a00010003a3015820a88a498757c9a23f48ec11301e0008fea0a265aa3e876dd4ebad1db1901965aa02667365637265740358201fd8ccfbc03f4717886ed73ad8ed642c95d1ef376fc2f5486ee00ae699eddce13a0001000e82015820fd123242b3c68bc6c8855184b76f7e14a8a64d8c36ef8c0052c061ca150b68175840b641a946a0595f47b1943730cc61b12e7cd3bfb0221684ba8420e681d3f50bac518af14cf69b6433fa51b979f52bfda28960f11e95622e0ccba6e575fa87c103
# opened by node a: X25519(its private key, its enc), the value
open-a-dh 3808080e704808cc1f029ea2f57f7cb62eb0dc345c08aecc93b16b4769d02569
open-a-value 736b2d6d6164652d75702d30313233343536373839616263646566
# opened by node b: X25519(its private key, its enc), the value
open-b-dh 2640e434e0dd212759924f437a6e6289ce87b3592912792f2c064cae1203f927
open-b-value 736b2d6d6164652d75702d30313233343536373839616263646566
```
