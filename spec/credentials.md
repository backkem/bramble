# Credentials on a request

Status: settled, on the answers (2026-12-14) to questions 1 (trusted nodes), 10 (the core in system components) and 18
(the owner's root credential). How each kind of asker proves who it is ([model.md](model.md),
section 2), how a request carries a delegation (section 7 of the model), and the bytes of the
context a box hands on.

What is taken: the names `act` and `may_act` of RFC 8693 (§4.1, §4.4) and its distinction of
delegation from impersonation (§1.1): a context always names both who acts and for whom; the
confirmation claim `cnf` (RFC 7800 §3.1, RFC 8747 §3.1) for a key an instance holds; the shape of
WIMSE's Workload Identity Token (an instance key in `cnf`, the service in `sub`, a short life,
issued by the host) and of OAuth's Transaction Tokens (a short-lived signed context that travels
with a call) as the survey reports them, expressed as records of [records.md](records.md) and
not as a second format. The WIMSE and Transaction Tokens drafts were not read for this document;
nothing of their bytes is taken.

## 1. Who proves what, and how

| Asker | Its credential | Proves it by | At |
|---|---|---|---|
| the owner | the owner key, the root credential | `sigv4` with `BRAMBLE1-ED25519` (the owner's tools, decisions 0064 and 0072); a record it signs | the store, apply, an image put; the console (records) |
| a device of the owner's (rung W5) | its own Ed25519 key, bound to the owner by a credential binding | the same, under its key; from W9, `http-sig` | the same |
| another user (W5, W9) | an Ed25519 key bound by a credential binding; at a front, a key a passkey made (W9) | `http-sig`; `bearer` over TLS only | layer 7 in, the store, apply |
| an app's replica | its instance credential: a key id and an HMAC secret its node made at its start (decision 0052) | `sigv4` with `AWS4-HMAC-SHA256` | the store (its bucket), the out side's second listener, the access interface |
| a box's own device (meeting, edge, sign-in) | none of its own: its port | the fact `Port`, which its node knows because it started it there | the out side, the node's endpoints |
| a node | its node key, bound by its membership grant | `link-proof` on a link; a context it signs (section 3) | link admission; a context handed to another box |
| a visitor | none | nothing: an ask without credential, let only by grants to `anyone` | layer 7 in, store reads on the LAN |

A box never takes a credential's word for a principal it did not check: an app key's id names an
instance only on the box that made it; an address names a device only on the box whose node
started it.

## 2. A delegation carried with a request

A service that acts for a user (model.md, section 7) asks with its own credential and names the
delegation that lets it:

- **The field.** `bramble-under: <record id hex>`: the delegation's id, 64 lower-case hex digits.
  The delegation itself is in the record set, so nothing else need travel. On a `sigv4` request
  the field is among `SignedHeaders`; on an `http-sig` request it is covered by adding
  `"bramble-under"` after `"content-digest"`; uncovered, it is refused.
- **What the core does.** The context's caller is the request's signer; `on_behalf_of` is the
  delegation's issuer; the ask is let only if all three let it (the intersection); a no is never
  asked again without the field (model.md, section 7).
- **From a replica's request** that the layer 7 router handed a context to: the replica hands
  that context back (section 3), and the delegation is the one it names, if any.

## 3. The handed context

When an answer hands a context on (the layer 7 router to a replica, possibly on another box), the
context travels as a **context record**, kind 14 of [records.md](records.md), signed by the node
whose core made it:

| Claim | Value |
|---|---|
| `iss` (1) | the node that made it |
| `sub` (2) | the principal the operation is for: `on_behalf_of` when there is one, else the caller; absent for `anyone` |
| `aud` (3) | the node whose box runs the instance it is handed to |
| `exp` (4) | at most 60 s after `iat` |
| `iat` (6) | the making node's clock |
| `cti` (7) | 16 random bytes from the node |
| `act` (−65546) | `{2: the caller, 1: the instance it is handed to}`; for `anyone`, key 2 absent, and the record has no `sub` and no `under` |
| `under` (−65548) | the delegation, when there is one |
| `parents` (−65538) | the making node's heads, so the receiving box knows what records it was made under |

- **Asked for** by the point that forwards: it states `Fact::HandTo` (the node `aud` names, the
  instance, 16 random bytes for `cti`), and a yes carries the field's value (`Answer::handed`).
  A no hands nothing on.
- **Carried** as the HTTP field `bramble-context: <base64url of the record's bytes, no padding>`
  on the request the layer 7 router forwards. The router drops any `bramble-*` field a visitor
  sent, as the out side does, so a visitor cannot bring one.
- **Taken** only by the box `aud` names, only from the instance `act` names (by its port or its
  instance credential), and only before `exp`. So a context seen on the cable is useless to the
  device that saw it: it is not that instance's port, and it does not hold its key. Its signer
  must be a member; the receiving core checks its record set holds the context's parents, or
  answers `bad-credential` until gossip brings them. Its refusals: bytes that are no context,
  (malformed); a signer that is no member, or parents not held, (unknown key); another box's
  `aud` or another instance than `act` names, (signature); past `exp`, (clock).
- **Judged as** its caller (`act` key 2, or `anyone`), for `sub` when that is another, under
  `under`: the instance that presents it adds nothing, and the node that made it nothing either.
- **Narrow, never wider.** A callee asks with the context and gets an answer for what it asks; it
  cannot widen a context (it cannot sign one), and a context is not a permission: its caller's
  and its user's grants still decide.
- **Under trusted nodes** a box believes a member's context (model.md, section 9). A stolen box
  can make contexts naming any user until its membership is taken back; that is the exposure the
  model states.

This is Transaction Tokens' shape (a short-lived signed context made at the edge of the domain,
checked by each workload with the issuer's key, here a member's node key) with RFC 8693's names:
`sub` for whom, `act` who acts.

## 4. An instance's own key, stated by its box

Today an instance's credential is a secret only its own box knows, and nothing it does leaves the
box but through its node. When a rung needs an instance's request checked on another box (an
instance of one box speaking straight to another box's endpoint), its box states the instance's
key in an **instance statement**, kind 15 of [records.md](records.md), the shape of WIMSE's
Workload Identity Token:

| Claim | Value |
|---|---|
| `iss` | the node that started the instance |
| `sub` | the instance's service |
| `cnf` | the instance's own Ed25519 key (RFC 8747 §3.1's `COSE_Key` member), made at its start |
| `act` | `{2: the service, 1: the instance's name}` |
| `exp` | at most 600 s after `iat`; renewed by its box while the instance runs |
| `parents` | the node's heads |

The instance then signs its requests as `http-sig` under that key and sends the statement as
`bramble-instance: <base64url>`. The receiving core takes it as the caller only while it is
unexpired and its issuer is a member that holds `manage` on the service's replicas. A short life
is no revocation (model.md, section 10, property 4): an instance stopped is unknown to its box at
once, and another box stops believing its statement at `exp`. The core makes the statement
(`Core::statement`, for an instance started with its key, hook.md) and takes it in
`bramble-instance` beside an `http-sig` signature; no point uses either before such a rung. Its
refusals: a signature under another key than `cnf`, (signature); past `exp`, (clock); an issuer
that is no member or does not hold `manage` on the replicas, (unknown key).

## 5. The owner's root credential

The owner key is bound by the seed and cannot be taken back. Every device that holds the owner
secret today holds the root credential (decision 0064). From rung W5, the owner's devices are
given credentials of their own (a credential binding each, signed by the root), each taken back
alone, and the root key can stay off the devices in daily use (question 18). The bytes do not
change: a device's key signs as the owner key does, under its own `kid`.

## 6. Golden vectors

A context made at one box and taken at another, and an instance statement in use:
`crates/bramble-access/tests/vectors/contexts.txt`, made by the access core's tests and checked
here. The mesh is [records.md](records.md)'s, section 9.

```text
# A context handed on, and an instance statement, in use (spec/credentials.md, section 6).
# The mesh, its keys and its records are tests/vectors/records.txt's; both cores were
# started at 1798758000000 ms, at the address fd00::1; asked at 1798761600000 ms.

# 3. A context: alice's GET at node a, handed to pages-1 on node b, nonce c1...c1.
# alice's request at node a (sigv4 evidence), with Fact::HandTo node b, pages-1
context-asked 850143474554462f7061676573848244686f73744e5b666430303a3a315d3a383038308254782d616d7a2d636f6e74656e742d736861323536584065336230633434323938666331633134396166626634633839393666623932343237616534316534363439623933346361343935393931623738353262383535824a782d616d7a2d64617465503230323730313031543030303030305a824d617574686f72697a6174696f6e59013d4252414d424c45312d454432353531392043726564656e7469616c3d643562663461336663636537313762303338386263633237343965626331343861643939363962323366343565653162363035666435383737383537366163342f32303237303130312f6272616d626c652f73332f617773345f726571756573742c205369676e6564486561646572733d686f73743b782d616d7a2d636f6e74656e742d7368613235363b782d616d7a2d646174652c205369676e61747572653d38326238386539303566336538363236653366646534623035376433306330333432313530373366643165316566346562383134393762623833653036643361373739393932356362626432333932613735633733353462313461316333396462353330666632396436306534386434613437626530643662303065616230306468747470
answer-context-asked yes user:ally#3966e5c3995981c7
context-field hFgmogEyBFggMGhSDLFj1bZmQ9xehVh5bC8q77rHhSNicLMCAPffnHCgWQFoqQF4QGVmZDcwZTJmNWY1MmVjNGUyN2U2ZDczMTYxZmZlZWJiMjc4NTg2MGI4NDBhYzY4ZDg2OWI3MDM3ZjlhY2I3YjkCeEAzOTY2ZTVjMzk5NTk4MWM3M2M5OTgxMTcwMDQwZWJkZWE5ZjdiNjk3ZWI0NTU0ZWIxMWI0ZDdlZmYwZWUzYzVkA3hANDg5YjIxYWI4YzYxZTI5ZmMyM2YwOTkxMjc5MDVmYWM4MzE5NTRjNDgzOWRiNTc4OGZlMTIzNWQzNDdmNTlhMQQaazbsvAYaazbsgAdQwcHBwcHBwcHBwcHBwcHBwToAAQAADjoAAQABgVggHh8hwSBf3D7vY3T3VGS7QcLyMpqCq-GAZGbkkB6u6vk6AAEACaIBZ3BhZ2VzLTECeEAzOTY2ZTVjMzk5NTk4MWM3M2M5OTgxMTcwMDQwZWJkZWE5ZjdiNjk3ZWI0NTU0ZWIxMWI0ZDdlZmYwZWUzYzVkWEAv648lgVVPOp3uW8qi_VPt47IUPpA9NfyApfzojU5SZdlcnzhIxITCWCV6G8b4gDQ-KI0mvaeSHNenqV6-2v0C
# the context record the field carries (kind 14)
context-record 845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a0590168a9017840656664373065326635663532656334653237653664373331363166666565626232373835383630623834306163363864383639623730333766396163623762390278403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356403784034383962323161623863363165323966633233663039393132373930356661633833313935346334383339646235373838666531323335643334376635396131041a6b36ecbc061a6b36ec800750c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c13a000100000e3a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010009a2016770616765732d310278403339363665356333393935393831633733633939383131373030343065626465613966376236393765623435353465623131623464376566663065653363356458402feb8f2581554f3a9dee5bcaa2fd53ede3b2143e903d35fc80a5fce88d4e5265d95c9f3848c484c258257a1bc6f880343e288d26bda7921cd7a7a95ebedafd02
# node b, the field from pages-1's port, reading photos/bucket/album 
answer-context-taken yes user:ally#3966e5c3995981c7
# the same from pages-2's port
answer-context-other-instance no bad-credential signature anyone
# the same 60 s after it was made
answer-context-expired no bad-credential clock anyone

# 4. An instance statement: pages-1 on node a, its own key the seed SHA-256("pages-1's own key").
statement-field hFgmogEyBFggMGhSDLFj1bZmQ9xehVh5bC8q77rHhSNicLMCAPffnHCgWQE-qAF4QGVmZDcwZTJmNWY1MmVjNGUyN2U2ZDczMTYxZmZlZWJiMjc4NTg2MGI4NDBhYzY4ZDg2OWI3MDM3ZjlhY2I3YjkCeEBjM2NjZmRjMjEwYzIxNGYxN2I0NzEyZTEzMTQwNTExYzQ4NzcyOTVmMDFjY2I0Zjc1YzUwN2FkNzkxOTA0ODc0BBprNu7YBhprNuyACKEBowEBIAYhWCBGqFsfUo0jOUlUHRKdfGGuRmcxpCIf33lsYisHqDntfjoAAQAADzoAAQABgVggHh8hwSBf3D7vY3T3VGS7QcLyMpqCq-GAZGbkkB6u6vk6AAEACaIBZ3BhZ2VzLTECeEBjM2NjZmRjMjEwYzIxNGYxN2I0NzEyZTEzMTQwNTExYzQ4NzcyOTVmMDFjY2I0Zjc1YzUwN2FkNzkxOTA0ODc0WEAAQ1f994D3OQ6dtgwoRCWQVdTlULbOxiAGe55p1rlXRT-gREnBOmvl9PK43aJGRN0gpXpv_MVkSoq1WaM3ySsI
# the instance statement the field carries (kind 15)
statement-record 845826a201320458203068520cb163d5b66643dc5e8558796c2f2aefbac785236270b30200f7df9c70a059013ea80178406566643730653266356635326563346532376536643733313631666665656262323738353836306238343061633638643836396237303337663961636237623902784063336363666463323130633231346631376234373132653133313430353131633438373732393566303163636234663735633530376164373931393034383734041a6b36eed8061a6b36ec8008a101a30101200621582046a85b1f528d233949541d129d7c61ae466731a4221fdf796c622b07a839ed7e3a000100000f3a000100018158201e1f21c1205fdc3eef6374f75464bb41c2f2329a82abe1806466e4901eaeeaf93a00010009a2016770616765732d31027840633363636664633231306332313466313762343731326531333134303531316334383737323935663031636362346637356335303761643739313930343837345840004357fdf780f7390e9db60c2844259055d4e550b6cec620067b9e69d6b957453fa04449c13a6be5f4f2b8dda24644dd20a57a6ffcc5644a8ab559a337c92b08
# pages-1's GET at node b, signed with its own key (http-sig evidence)
statement-asked 8402434745545768747470733a2f2f5b666430303a3a315d2f626f61726484824e636f6e74656e742d64696765737458367368612d3235363d3a3437444551706a38484253612b2f54496d572b354a4365755165526b6d354e4d704a575a473368537546553d3a824f7369676e61747572652d696e70757458f06272616d626c653d2822406d6574686f64222022407461726765742d757269222022636f6e74656e742d64696765737422293b637265617465643d313739383736313630303b657870697265733d313739383736313636303b6e6f6e63653d226161303030303030303030303030303030303030303030303030303030303031223b6b657969643d2234366138356231663532386432333339343935343164313239643763363161653436363733316134323231666466373936633632326230376138333965643765223b616c673d2265643235353139223b7461673d226272616d626c652d6163636573732d76312282497369676e617475726558626272616d626c653d3a7058763150724f732f313847492b36364563506d4b306f337a5436454466676a4749487a4e73483637663936367630555761676e727a46416354552f3679733770476c646f756773546632745a384556517a697842773d3d3a82506272616d626c652d696e7374616e636559023c6846676d6f674579424667674d476853444c466a31625a6d5139786568566835624338713737724868534e69634c4d43415066666e4843675751452d714146345147566d5a4463775a544a6d4e5759314d6d566a4e4755794e3255325a44637a4d5459785a6d5a6c5a574a694d6a63344e5467324d4749344e444268597a59345a4467324f5749334d444d335a6a6c6859324933596a6b436545426a4d324e6a5a6d526a4d6a4577597a49784e4759784e3249304e7a45795a54457a4d5451774e544578597a51344e7a63794f54566d4d44466a593249305a6a6331597a55774e32466b4e7a6b784f5441304f446330424270724e753759426870724e757941434b45426f774542494159685743424771467366556f306a4f556c5548524b6466474775526d63787043496633336c735969734871446e74666a6f4141514141447a6f414151414267566767486838687753426633443776593354335647533751634c794d707143712d47415a47626b6b42367536766b3641414541436149425a3342685a32567a4c5445436545426a4d324e6a5a6d526a4d6a4577597a49784e4759784e3249304e7a45795a54457a4d5451774e544578597a51344e7a63794f54566d4d44466a593249305a6a6331597a55774e32466b4e7a6b784f5441304f4463305745414151316639393444334f5136647467776f524357515664546c554c624f786941476535357031726c5852542d6752456e424f6d766c39504b3433614a47524e3067705870765f4d566b536f713157614d3379537349
answer-statement-asked no condition via service:default/pages#c3ccfdc210c214f1
```

## 7. A join code's owner tag

A join code (decision 0090) names the owner whose admission a phone may take, without naming the
owner's key:

```text
tag = SHA-256("bramble-access join owner tag" ‖ 00 ‖ secret ‖ owner public key)[0..10]
```

`secret` is the code's one-time 32 bytes, which also derive its room. The owner's side computes the
tag when it draws the code (`bramble_access::hook::join_tag`). The phone, given an admission over
the room's link, has its host ask the core whether the admission's seed is rooted in an owner key with that
tag (`Admission::of_tagged_owner`), and takes it only if so. The phone holds no rule of its own,
and the comparison is made nowhere but here.

- **What the tag proves.** An admission whose seed is signed by the key the owner's side meant.
  The seed's signature is checked when the admission is read (`Admission::from_text`).
- **What a photograph gives.** No key, because the secret salts the tag. A holder of the code can
  test a key it already knows, which needs no code.
- **What it does not do.** It decides nothing about who is a member: the admission's grant does,
  judged as every admission is.
- **Its strength.** 80 bits against a search for another key whose tag matches, in the minutes the
  room lasts.
