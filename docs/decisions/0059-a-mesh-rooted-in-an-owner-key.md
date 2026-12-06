# 0059. A mesh rooted in an owner key: the seed signed by the owner, boxes admitted without a member

Status: **accepted** on 2026-12-06, for rung T5 ("A passkey is the mesh", the tabs ladder in
`PLAN.md`). The owner accepted the recommendations as written: one kind of seed with an owner key
(R6's own seed kind is dropped; the same owner key admits boxes and signs requests: questions 1
and 5); removal in a rooted mesh the owner's only, and permanent for a key (question 3, for R7);
a lost or replaced passkey means a new mesh, and a passkey must not be lost (question 4); the
first version's limits on a tab's boxes and the growth of grants as drafted (question 6); the
owner secret in the page's memory only (question 7). Questions 2, 8 and 9 were not answered on
their own; they are built as recommended. What R6 needed of it (kinds 4 and 5, their vectors and
laws, `enter`) was built with R6 on the same day (decision 0052, its addendum); the rest of
the simulator's half was built after it: see "As built", at the end, which also records where the
build differs (eight scenarios, generations among them, and the pinned run's hash, which moved
for a gossip fix) and what the page must hand the node. The owner's questions, as asked, are
before it. Builds on D4 to D6
and D8 in `PLAN.md`, 0002 and 0003 (grants, admissibility, bytes), 0006 (gossip, joining), 0007
(the simulator), 0019 and 0025 (contacts, tunnels between sites), 0054 (discovery on the LAN) and
0058 (two tabs, one mesh by invites). Meets 0052 (R6, which takes its owner key from here), M3 and
R7 (removal). New words, in the glossary: **owner key**, **rooted seed**, **rooted mesh** and
**claimed mesh**, **owner add**, **admission**.

## Context

The owner wants this on the public page: a person may log in with a passkey, and every tab logged
in with it is one mesh, with nothing passed between the tabs; and, later, the same for a
`brambled` box given the same passkey. For now the passkey is the page's way; boxes and every
other case keep keys handled by hand.

Today "merge" has no meaning in membership. A mesh is made by one node's `claim`: the node signs a
**seed** naming itself (its issuer is the first member) and a 32-byte nonce, and the mesh id is
the seed's id. Every other node joins by an invite some member signed, presented to any member,
which signs an `Add` (D6, 0006). Two nodes that each claimed hold two seeds, so two mesh ids, and
stay two meshes: a member closes a link whose peer names another mesh, and `GrantSet::merge`
refuses another mesh (`Error::WrongMesh`). 0058 made two tabs one mesh by having one tab claim and
send invites to the other over the link; a host tab that reloads is a new mesh, and the joining
tab must load again.

What the page will hold (T4's derivation, not this record's): an Ed25519 key pair that is the same
in every tab logged in with the same passkey, and a few more bytes derived the same way.

So the question is how a mesh can be named by a key that several places hold at once, and be
grown by any of them, without a first node and without any of them meeting the others first.

## The answer in brief

- **A rooted seed.** A new seed kind, signed by the **owner key** and naming no node: version,
  kind `4`, the owner key, no parents, a 32-byte nonce. Its id, the mesh id, is a function of
  the owner key and the nonce alone, so every tab logged in with one passkey computes the same
  mesh id, with no first node in it and no exchange. A rooted seed admits nobody.
- **An owner add.** A new grant kind, `5`, signed by the owner key: it admits one node, its
  subject, and carries no invite. It is admissible in a mesh whose seed names that owner key,
  whatever its parents, because the seed (and so the owner key) is in every grant's causal past.
  No lifetime and no counter: a grant is a permanent statement, and the protocol has no clock.
- **An admission** is the grant set holding a rooted seed and one owner add: 341 bytes, carried as
  text (`BRAMBLE-ADMISSION:` and base32). A box given one with a new command, **`enter`**, is a
  member at once, with no member reachable. An admission names its node, so it is not a secret.
- **One mesh by construction.** Two groups of boxes admitted by one owner key hold sets rooted at
  the same seed. On contact gossip syncs them, as it syncs any two members: merge is set union,
  and admissibility depends only on ancestors, so every grant of one group is admissible in the
  other's set. No new merge rule; one dial rule changes (0054: dial a box that says this mesh even
  if it is not yet known as a member).
- **Members may still admit** by invites, in a rooted mesh as in a claimed one. Losing the passkey
  then costs the owner's powers, not the mesh's growth.
- **Claimed meshes are unchanged**, to the byte: kinds 1 to 3, their rules, the vectors, the
  scenarios, `brambled` by hand. An owner add in a claimed mesh is refused.
- **The owner key is 0052's owner key**: one key admits boxes and signs the owner's requests. R6's
  seed of its own kind (a first node naming an owner) is dropped when R6 is rebased, recommended
  (question 1): an owned mesh is a rooted mesh.
- **Removal (R7) in a rooted mesh**, proposed and not built: only the owner removes another node,
  a node may remove itself, and removal is permanent for a key, so an owner add never brings a
  removed key back, whatever the order. This is M3's "someone has to outrank", for rooted meshes.
- **A box given the passkey holds no owner secret**: the page admits the box's own node key. That
  is the plan's "narrower key signed by the owner key", with no new bytes.
- **The simulator first**: five scenarios (two groups never introduced, a late group, rough
  weather, the owner in two places, a wiped box) and two checks extended. The pinned run does not
  move: no byte of a claimed mesh changes and the owner's key is not drawn from the run's stream.

## 1. What the mesh is

### The rooted seed

A grant's body and signature, as in `docs/protocol.md` ("Grant"), with a new kind:

| Field | Bytes | Value |
|---|---|---|
| version | `u8` | `1` |
| kind | `u8` | `4`: rooted seed |
| issuer | `[32]` | the **owner key**: valid as a node id is (canonical, not of small order) |
| parent count | `u16` | `0` |
| nonce | `[32]` | the same in every place that holds the owner key (below) |
| signature | `[64]` | Ed25519 by the owner key over the grant-signature prefix and the 68 bytes above |

132 bytes, the layout of a seed of kind 1 with the owner key where the first node's id stands. Its
id is `SHA-256("bramble-membership grant id" 00 ‖ body)`, and the mesh id is that id, as for every
seed. The body holds the owner key and the nonce and nothing else, so **the mesh id is a function
of (owner key, nonce)**: every tab computes the same one without asking anyone.

- **The signature** is the owner's, so that "a grant verifies against its issuer" stays true of
  every grant, and nothing that decodes can claim an owner it was not signed by. Ed25519 as RFC
  8032 has it is deterministic and WebCrypto's is that Ed25519, so tabs will normally produce the
  same bytes; nothing rests on it. The id covers the body only (0002), and of two signature bytes
  for one id a set keeps the lower: two tabs that sign differently still hold one seed and one
  mesh, and converge to the same bytes on merge.
- **The nonce** is derived beside the owner key, from the same passkey, under a label of its own
  (T4's derivation names it); a tool that roots a mesh by hand draws 32 random bytes. It lets one
  owner key root more than one mesh (a new nonce, a new mesh) and keeps the seed's layout that of
  kind 1. It is not a secret: every member, and any peer that names the mesh (0006, "What peers
  that are not members may do"), receives the seed.
- **A rooted seed admits nobody.** The owner is a person, not a node: the owner key is never a
  member (section 2, "The owner is never a node"). A set holding only a rooted seed resolves to no
  members. `Members::len` loses "never zero" and gains `is_empty`; the only set with no members is
  a rooted seed alone, which a member never holds (it enters with its own admission) and a joining
  node may hold as its candidate.

### Beside a claimed mesh

A **claimed mesh** is one whose seed is of kind 1, signed by its first node, as today; a **rooted
mesh** is one whose seed is of kind 4. Both remain, side by side, forever:

| | claimed mesh | rooted mesh |
|---|---|---|
| seed | kind 1, by a node, which is the first member | kind 4, by the owner key, admits nobody |
| mesh id | unique per claim (the node and its random nonce) | the same for everyone holding (owner key, nonce) |
| admitted by | a member's `Add`, with an invite | the owner's add, or a member's `Add` with an invite |
| who made the first member | `claim` on that node | `enter` with an admission |
| owner adds | refused (`NotOwner`) | admissible |
| removal (R7) | D5 as written, or what R7 decides | owner only, and self (section 4), proposed |
| used by | every scenario, `brambled` by hand, the page without a login | the page logged in with a passkey; by hand with a tool that holds an owner key |

Nothing of a claimed mesh changes: kinds 1, 2 and 3 keep their bytes and rules, the golden
vectors stay, and a node that never sees kind 4 or 5 behaves as before.

### Beside 0052's owned seed

0052 (R6, not merged) put an owner key into the seed of a claimed mesh: a seed of its kind `4`
holds the first node, the nonce and then the owner key, signed by the node, so that every box can
check the owner's signature on store and apply requests. That seed names an owner but is still
signed by a node and unique per claim: two tabs could not compute it. Section 5 says what becomes
of it; the kind number `4` is taken here, and R6's branch must renumber or drop its seed either
way.

## 2. Who may admit

### The owner add

| Field | Bytes | Value |
|---|---|---|
| version | `u8` | `1` |
| kind | `u8` | `5`: owner add |
| mesh | `[32]` | the mesh id |
| issuer | `[32]` | the owner key |
| parent count | `u16` | at least `1` |
| parents | `[32]` × count | grant ids, strictly ascending |
| subject | `[32]` | the node admitted, a valid node id |
| signature | `[64]` | Ed25519 by the owner key over the grant-signature prefix and the body above |

`164 + 32·count` bytes: 196 with one parent. The layout is a `Remove`'s with another kind byte.
The issuer field repeats the owner key the seed names, so that `Grant::decode` can verify an
owner add on its own, as it verifies every grant before any set sees it.

**What it signs:** the mesh (it admits in this mesh only), the subject (it admits this node only),
the kind, and the parents (where it stands in causal order).

**What bounds it: nothing more**, on purpose.

- *No lifetime.* The protocol crates have no clock (D1), boxes may not have one (0052's 15 minutes
  are R2's to answer for real boxes), and D6 already refused time-based expiry for invites.
- *No counter or token.* A counter would order the owner's grants among themselves, which
  admission does not need: two owner adds never conflict (both admit; admitting a member again
  changes nothing). A replayed owner add is the same statement gossiped again. An owner add names
  its subject, so a copy of it, or of an admission, admits nobody else: unlike an invite, which a
  stranger can present, an admission is useless without the subject's secret key. It may travel in
  the clear, be shown in the machine room and be kept in a run's recorded actions.
- *What does bound the owner:* removal, when R7 builds it (section 4), and nothing else. The owner
  key can admit any node at any time; that is what the owner asked for.

**Parents.** As for every grant, an antichain of grants the signer holds. A signer that holds no
set names the seed alone, which every signer can compute. The page does that: it holds no grant
set of its own, only its boxes do, and it needs no `bramble-membership` in the page to make the
seed's id (one SHA-256) and an owner add with one parent. An owner add with the seed alone as
parent is concurrent with every other grant but the seed. The simulator signs both ways.

### Admissibility and D5's causal rule

D5: "a grant counts only if its issuer was a member in the grant's own causal past." The owner is
no node, so it is never a member. It is, though, in every causal past by its key: the seed names
it, and the seed is an ancestor of every grant but itself. Rule 5 of admissibility (`docs/protocol.md`)
becomes: **the issuer had authority in `past(g)`**: either a node that is a member of
`resolve(past(g))`, or, for an owner add, the owner key the set's seed names. So for an owner add
`g` in the set of mesh `M`:

1. `g` decodes: well-formed, signed by its issuer field's key.
2. `g.mesh = M`.
3. Its parents are in the set; 4. none is an ancestor of another (as for every grant).
5. Its issuer is the owner key named by the set's seed. A claimed mesh names none, so every owner
   add is refused there: `Error::NotOwner`.
6. Its subject is not the owner key: `Error::OwnerAsNode`.

Nothing else: no "member in the causal past", no invite, no token. The rules for kind 2 (`Add`)
are unchanged, with rule 6 added to them in a rooted mesh (a member cannot admit the owner key as
a node either). A kind 4 grant is never inserted: like a seed of kind 1 it has no mesh field, and
a second seed is another mesh (`WrongMesh`, as today).

**Resolution**, causal pass: a rooted seed is effective and admits nobody; an owner add is
effective and admits its subject. Until removal exists every admissible grant is effective and
members only grow, as before.

**How owner adds order against members' grants.** By their parents, like every grant: a grant
that has an owner add among its ancestors is after it; one that has not is concurrent with it.
Admission needs no more:

- an owner add's admissibility rests on the seed alone, which is in everyone's past, so it does
  not wait for anything a member did;
- a member admitted by an owner add issues grants that name its own admission as an ancestor (it
  holds it from the moment it entered, so its heads cover it), and D5's rule judges those grants
  as it judges any member's: the issuer is a member in their causal past, through the owner add;
- an owner add can only add, so it competes with no other grant. The one ordering question is
  removal's, in section 4.

**Admissibility is still a function of the ancestors alone**, so 0002's foundation holds: a grant
admissible in one set is admissible in every set that holds its ancestors, and merge cannot fail
within a mesh.

### May members still admit? Yes

In a rooted mesh a member may issue invites and sign `Add`s exactly as in a claimed mesh
(question 2). Reasons:

- it is what boxes by hand use: a `brambled` box joins a passkey mesh with an invite from any
  member, with no page and no owner key on hand;
- a mesh whose passkey is lost keeps growing (section 4);
- 0006's join exchange, the candidate and the proven peers work unchanged on a rooted mesh;
- it costs nothing to keep and something to take away (a rule in admissibility, and a refusal).

What it leaves: a stolen box can admit invented nodes until it is removed, as in a claimed mesh;
R7's cascade (a `Remove` beats everything the removed node issued that it had not seen) is the
answer there, in both kinds of mesh. Not chosen: owner-only admission in a rooted mesh. It would
stop a stolen box from admitting, which removal does anyway, at the price of the two reasons
above; it would be the choice if the owner decided a box must never vouch for another.

### The owner is never a node

No grant set of a rooted mesh may count the owner key as a member (rule 6). The owner key signs
grants and, under 0052, requests; it never holds links, beats, health, state or disks. That keeps
the secret off every box and out of every link proof, and keeps one key from being one node in
several tabs at once (section 8).

### How a box takes an admission: `enter`

- **An admission** is a grant set's canonical encoding (`docs/protocol.md`, "Grant set encoding")
  holding a rooted seed and one owner add naming the box: `01`, count `00000002`, then `00000084`
  and the 132-byte seed, then `000000c4` and the 196-byte owner add: **341 bytes**. As text, for a
  console: `BRAMBLE-ADMISSION:` and the bytes in base32, as an invite's text is (546 characters,
  564 with the prefix; the invite text's limit of 512 characters does not fit it, so it has its
  own). It is decoded with `GrantSet::decode`, which re-validates every grant.
- **`bramble-gossip`**: `Command::Enter { grants: GrantSet }`, answered by `Reply::Entered(MeshId)`.
  - Unclaimed, joining or not: if this node is a member of `grants`, it becomes a member holding
    them (a pending invite is dropped), raises `MemberAdded` for each member and `Joined(mesh)`,
    persists and says hello on every link, exactly as a join that completes does. Otherwise
    `Refused(Error::NotAdmitted)`, and nothing changes.
  - A member of the same mesh: the grants are merged (they are admissible there by the law
    above), `Entered`. A tab that admits its box again changes nothing.
  - A member of another mesh: `Refused(Error::Claimed)`, as `claim` and `join` are. A box does not
    move between meshes; a box for another mesh is a new key.
  - Nothing else in the stored state: it holds a grant set, which may be rooted.
- **`bramble-node`**: the line `enter BRAMBLE-ADMISSION:…`, the reply `reply command=enter
  mesh=<64 hex>`. On `brambled` it comes through `ctl` like every command.

`enter` is general: it takes any grant set in which this node is a member. Only a rooted mesh
yields one without the node taking part, because only the owner signs for a node it has never met.

## 3. One mesh by construction

**The claim.** Let the owner key be `O` with nonce `n`, and let groups A and B of boxes each have
been admitted by `O`, in two tabs that never met: every box of A holds a set rooted at `S(O, n)`,
as does every box of B. Then, once any box of A and any box of B hold a link and the links among
them carry gossip, every live box of both holds the same grant set and resolves the same members,
the union of A's and B's.

**Why, by the laws the grant set already has**, extended to the two new kinds:

1. Same seed, same mesh. `S(O, n)` has one id; both groups name it in their hellos, so each sees the
   other's boxes as "of this mesh" (0006): grants are synced with them, member or not.
2. Sync is pull by digest (0006): a box whose peer's digest differs sends its ids and receives what
   it lacks, parents first. Every grant B holds is admissible in A's set once its ancestors are
   there, because admissibility depends only on ancestors (0002) and an owner add's only on the
   seed (section 2). So nothing B sends is refused, and A ends holding the union.
3. Merge is set union: commutative, associative, idempotent, down to the bytes. Resolution is a
   pure function of the set. So every box holding the union resolves the same members.
4. Members only grow (no removal), so the members of the union are A's and B's together.
5. Once members, B's boxes are heard (heartbeats go to member peers only, 0006) and admitted by the
   transport to every channel (D8: the host checks membership per frame, so a peer becomes a
   member in the middle of a session).

No new merge rule is needed and no grant is overruled. Two groups that never met and were admitted
by one key are one mesh **before** they meet: what contact adds is that they learn it.

What "one mesh" does not include: the shared map, the store and the apps of each group are each
group's until they meet; then they reconcile as two halves of a split mesh do after a heal
(0009's map, 0033's later write wins, the reconciler). Two tabs that each applied the same app
apply it twice; the map keeps one.

### What contact needs

A box of A must reach a box of B. Membership says nothing about where.

- **On one LAN** (two `brambled` boxes, or a later page whose boxes share a LAN): 0054's discovery.
  Today a member dials a box it hears only if that box is one of its members (`lan::to_dial`):
  a box of the other group is not yet one, so neither would dial. **The rule changes**: a member
  dials a box heard saying its mesh, member or not, that it holds no link to. A box that links,
  syncs and is still no member (anyone may say any mesh id in an advert) is not dialed again until
  its advert changes. It gains a link on gossip's channel, which any non-member already gets.
- **Across tabs** (T2's link: the other tab's Internet attached at this one's, 0058 section 2):
  there is no multicast across it, so a box needs a **contact** (0019: a reachable box's node id,
  outer address and tunnel port), which today a box is given only in its config at boot. Each
  tab's box 0 is reachable from its own other place already. On the link's reliable channel
  (`owner`, 0058) each page sends one line, its box 0's contact, in place of 0058's ask for
  invites and answer. Then **one** of the two pages, the one whose box 0 has the higher node id,
  types the other's contact on its own box 0 with a new node command, **`contact <text>`**, which
  adds the contact tunnel and dials the contact at run time as the config's contact does at boot.
  One direction, so the two routers build one contact tunnel, not two. Once the two boxes link,
  their sets merge, the other group's members' reach records arrive in the shared map, and pair
  tunnels follow between every two members at different places (0025), as after any join across
  sites.
- **With the signaller (T3, T4)**, a tab may link to several: each link carries the same line; the
  rule of one direction is per pair.
- **In the simulator** links are the scenario's topology and partitions; "contact" is a link coming
  up between the groups, which is what is under test here. The node's dial rule and `contact` are
  checked in `bramble-node`'s own tests and the page's.

### A cost that grows: boxes that are not kept

A tab's boxes today get new keys at every load (0058, section 7: "its boxes are new boxes"). In a
claimed mesh joined by invites the old ones stay members, `down`; in a rooted mesh the same, and it
is now the normal way in, so every load of a tab with four boxes leaves four members `down` for
good, until R7 removes them. A node holds at most 1,024 grants per mesh (0006), so about 250 loads
of such a tab fill the mesh; long before that, each heartbeat carries 52 bytes per member, `down` or
not. The way out is T6's question ("do they come back as themselves?"): a tab's boxes keep their
keys across loads (question 6).

## 4. Removal and loss

Nothing here is built: a grant set refuses `Remove` (`Error::RemoveNotSupported`) and T5 does not
change that. What follows is what T5 asks of R7 for rooted meshes, so that R7 starts from it.

### What removing means when the owner can always admit again

**Removal is of a key, and permanent for it** (D5: "a returning box gets a new key"). Proposed law
for R7: once a set holds an admissible `Remove` of `x`, `x` is a member of no superset, whatever
owner adds of `x` it holds, before the remove, after it or concurrent with it. So the owner's power
to admit does not undo a removal: it can admit a *new* key, which is a new box. A removed box that
keeps its key and its disk is out for good; the stolen-box case is about the key, and the key is
what removal names.

Not chosen: an owner add that has the `Remove` in its causal past re-admits (the owner saw the
removal and changed its mind). It is sound, but it makes a removal undoable by anyone holding the
owner key, a stolen tab included, and a box that comes back has a new key anyway.

### Who may remove, in a rooted mesh

Proposed (question 3): **only the owner removes another node; any node may remove itself.** A
`Remove` signed by a member about another member is inadmissible in a rooted mesh. An owner remove
is a new kind (`6`, the owner add's layout), or kind 3 with the owner as issuer; R7 chooses.

This is M3's proposal ("only an owner credential may remove, held off the boxes and named in the
seed, and any node may remove itself"), and a rooted mesh has exactly that credential in its seed.
It dissolves M3's finding for rooted meshes: a stolen box cannot remove anyone, so there is no
mutual removal and no tiebreak to game.

### A member's `Remove` against an owner add, and the reverse

Under D5 as written (any member removes; remove wins, cascading), and under the proposal:

| Case | D5 as written | Proposed for rooted meshes |
|---|---|---|
| A member removes `x`, the owner admitted `x` (in either order, or concurrently) | `x` is out for good (permanent for a key); the cascade cancels `x`'s grants the `Remove` had not seen; the owner add stays in the set, not effective for `x` | the member's `Remove` is refused; `x` stays |
| The owner removes `x`, a member admitted `x` | as in D5 if the owner may remove: `x` out, cascade as above | `x` out for good; the member's `Add` of `x` stays in the set, not effective |
| The owner removes `x`, and an owner add of `x` exists before, after or concurrently (two tabs, or the same tab twice) | `x` out (permanent) | `x` out (permanent) |
| The owner removes `y`, whom a stolen box `x` admitted | as D5 | as D5, and the owner removes `x` too; the cascade cancels what `x` issued that the remove had not seen |
| Owner adds in a cascade | an owner add is never issued by a removed node, so no cascade touches it | the same |

One consequence for R7's page: the cascade is judged by what the `Remove` had seen, so an owner
remove that names the seed alone as parent cancels **everything** its subject ever issued. The
page signs owner adds with the seed alone (nothing depends on their parents), but it should sign
removes with the heads one of its boxes holds, so that what a removed box admitted before is kept
unless the owner says otherwise.

### A stolen tab

A tab logged in holds the owner secret in memory. Whoever takes it (the tab's memory, the passkey's
secret through another page of the same origin, T4's note on `github.io`) can do everything the
owner can: admit any key, remove any box once R7 exists, and sign store and apply requests (0052),
from anywhere, **with no end in time**: no lifetime, no counter, and no one outranks the owner key.
Two rules keep that to the passkey and the moments it is used:

- the page keeps the owner secret in memory only while logged in, never in browser storage: each
  login asks the passkey again (question 7);
- the secret never enters the run: the page signs and hands its boxes admissions, which are not
  secret. The run records typed lines as actions and replays them (0038, 0058); an admission there
  is harmless, a secret would not be.

### A lost or replaced passkey

The owner key is the mesh's name. A new passkey gives a new owner key, so a **new mesh**: its boxes
are admitted again, as new keys or by wiping, and nothing carries over but what the data ladder
later moves. A lost passkey leaves the mesh running: its members keep their membership, invite and
admit by invites (section 2), and lose only what needs the owner (admitting without a member,
removing others, 0052's requests).

Not decided here, and needed before T4's move of the page to a domain of its own (a passkey belongs
to one name; a new name is a new owner key): a **hand-over**, a grant signed by the old owner key
naming the new one, after which the new key has the owner's authority. It helps a planned change,
not a theft (a thief holding the old key hands over too, and no one outranks the old key), and it
needs an order among owner grants that this record avoids. Proposed: R7 designs it beside removal
(question 4).

### M3 and R7: what this answers, leaves, and makes harder

- **Answers, for rooted meshes:** who outranks (the owner key in the seed, held off the boxes);
  mutual removal and its tiebreak (gone: members do not remove each other); "a removed node that
  keeps its key and issues `Add`s": the cascade, unchanged, and the owner can always admit a
  replacement without a member.
- **Leaves:** the rule for claimed meshes (D5 as written, owner-only through a 0052-style key, or
  add-wins: M3's comparison, unchanged); I9's exposure window (a partitioned member trusts a removed
  node for the partition's length, rooted or not); the freshness lease (M3's mitigation); whether
  anything must hold against a box that is itself hostile.
- **Makes harder:** the owner key is a single point with no bound in time, and in the page it is as
  safe as the passkey and every page that may ask for it; admission without contact means a
  removal can meet grants made anywhere, by a stolen key, that it never saw (as a removed member's
  grants made in a partition, but from a key that cannot itself be removed); and a lost passkey has
  no recovery but a new mesh until a hand-over exists.

## 5. The owner key and 0052

**One key.** The owner key that roots a mesh and admits its boxes is 0052's owner key, which signs
the owner's store and apply requests. Separate keys would buy nothing: whoever can admit a box can
write the map and every bucket through it (0052, "a stolen box, which is still a member and can
write the map directly"). The two uses stay apart by their signature domains: grants under
`bramble-membership grant signature` `00`, requests under 0052's `bramble-membership owner request`
`00`, so no grant is a request and no request a grant.

**One grant kind, recommended (question 1).** An owned mesh is a rooted mesh: 0052's owner is
`GrantSet::owner()`, the issuer of the rooted seed. R6's own seed (a first node, its nonce and an
owner key, signed by the node) is dropped. What R6's branch changes when it is rebased onto T5:

- `KIND_SEED_OWNED`, `GrantSet::claim_owned`, the node's `claim owner=<hex>`, its vector
  `seed-owned.hex` and its `ids.txt` line go, and `GrantKind::Seed` keeps its one field (R6's
  `owner` field goes); `OwnerKey` and `OwnerSecret` come from T5 (T5 adds the types with grant
  signing; R6 adds `sign_request` and `verify_request` under its own domain, as on its branch);
- its runs that need an owner (`scenarios::owner`) root their mesh: the harness, which holds the
  run's owner secret, makes an admission for box 0 and types `enter` instead of `claim owner=`; its
  other boxes join by invites as before, or are admitted;
- `bramble-sim` claims as before, so the simulator change that moved the pinned hash on R6's branch
  (`e5eb946e…` to `78aae255…`, "one more draw is taken at the claim") is not needed;
- 0052's "a mesh without an owner has no writes from the LAN" reads "a claimed mesh";
- the playground's owner key (R6: the page claims naming a fixed key) is the page's choice: without
  a login the page stays a claimed mesh, as T4 and T5 promise a visitor.

What would make **two kinds** the choice instead (R6's seed beside the rooted seed, owner adds
admissible in both): the owner wanting to make an owned mesh on a box by typing only a public key,
with no tool that can sign at hand. One kind asks the owner's device to sign the seed and the first
admission; under 0052 the owner's device must already sign every request (0052's question 7), so the
signer exists anyway. Two kinds would keep two ways to name an owner, one of which two tabs cannot
compute; R6's kind would then take number `6` or later.

## 6. What a box holds

The plan's note: a box "given the same passkey" should hold a narrower key signed by the owner
key, not the owner's secret. **That narrower key is the box's own node key, and the owner add is
the owner's signature on it**: a box admitted by the owner holds its own secret only, can do what
a member does (sync, invite, admit by invites, write the map), and is taken back by an owner
remove (R7). No new bytes, and nothing for T5 to build beyond `enter`.

- **By hand now:** the person logged in on the page pastes a box's node id (a `brambled` box
  prints it), the page shows its admission text, and the person types `enter` on the box's `ctl`.
  The passkey never reaches the box. That is keys by hand, as the owner's scope asks.
- **A delegated admitter** (a key the owner signs that may sign owner adds itself, so that a box
  admits others with no tab open) is **not needed now**: a member box admits others with invites
  already. Room is left: it would be an owner-signed grant naming a key and what it may sign
  (admit; 0052's requests, which is 0052's question 7, a device key), taken back by an owner
  remove of that key, and its admissibility rule would read "the owner key, or a key the owner
  delegated to in `past(g)` and did not remove". Not designed further here.
- **A box that asks the system's passkey service**, or **the derived secret copied to a box**
  (the plan's two other ways): not chosen. The first is host code per operating system and needs a
  screen; the second puts the owner's whole power on a box's disk, which a stolen box carries away.

## 7. The simulator first

### What it gets

- **The scripted owner holds an owner key.** Its 32 secret bytes and the nonce come from
  `SHA-256("bramble-sim owner" 00 ‖ RNG seed as u64 big-endian)` and the same with `nonce`, **not
  from the run's random stream**, so every scenario that never uses them draws exactly what it drew
  before.
- `Action::Admit { node, beside: Option<usize> }`: the owner hands `node` an admission (`enter`)
  once it is running, signed with the seed alone as parent, or with the heads `beside`'s grant set
  holds (a tab that read its box's heads). Like every owner command it is given again if its reply
  was lost in a crash.
- **I2** (validity), from first principles: a rooted seed is the run's, signed by the run's owner
  key; every owner add is signed by it, names a subject the owner handed an admission to, and is
  not of the owner key; a member's `Add` in a rooted mesh is judged as today. **I8** (key secrecy)
  also holds for the owner secret: no message holds it. I1 needs no change: it already asks
  convergence only of live members connected through members' links, so two groups apart are not
  asked to agree, and must agree once linked and quiet.

### The scenarios

| Scenario | Nodes | What happens | Expected |
|---|---|---|---|
| `one-owner-two-groups` | 6 (mesh) | a partition `{0,1,2}` `{3,4,5}` from the start; the owner admits 0 to 2 and 3 to 5, each group from its own side, seed alone as parent; heal at 10 s | each group converges alone, then all six members everywhere within I1's bound of the heal |
| `one-owner-late-group` | 6 (pairs: each group a mesh, one cable between them, `2`–`3`) | group A (0 to 2) admitted at 0 s and running; the owner admits 3 and 4 at 30 s, the cable cut until 45 s; node 5 joins by an invite from 4, not by the owner, during the cut | B converges alone with its invited member; one cable heals into one mesh of six through one pair |
| `one-owner-rough-9` | 9 | three groups of three, admitted in three partitions; flaps, random crashes and restarts, 30% asleep, a box that crashes during the write its `enter` makes (`CrashDuringWrite`), random partitions, the groups healed at different times | all nine members everywhere at the end; I1 to I8 throughout |
| `owner-in-two-places` | 5 (mesh) | no partition; at one instant the owner admits node 3 twice (seed alone, and beside node 0) and nodes 1 and 2 beside two different nodes; an admission already held given again | one member each; the second owner add of 3 is a second grant and changes no member; the repeat is `Entered` and changes nothing |
| `rooted-wiped-box` | 4 | a member's disk returns nothing; it boots as a stranger with a new key; the owner admits the new key with no member asked | the new key a member everywhere; the old key a member, `down` (until R7) |

R7's, stated now and built with removal: `owner-add-races-remove` (one place removes `x` while the
other, partitioned, admits `x` again; after the heal `x` is out everywhere) and `stolen-box-in-a-
rooted-mesh` (M3's adversary; its removes refused, its unseen adds cancelled by the owner's remove).

Cheaper tiers carry the rest: two rooted meshes of two owner keys, or of one key and two nonces,
stay two (a gossip example test: links closed, `WrongMesh`); a claimed mesh refuses owner adds and
`enter` of another mesh (membership and gossip tests); the dial rule and `contact` (`bramble-node`
tests).

### The pinned run

`a_pinned_run_gives_its_pinned_hash` runs `unplugged-box` at RNG seed 2026, by name. **Its hash
stays `e5eb946e…`**, and the build must show it unchanged, natively and on 32-bit wasm:

- it claims; no byte of a kind 1, 2 or 3 grant, a message, or stored state changes;
- the trace hashes a command as its `Debug` text: `Claim`, `Invite` and `Join` keep theirs (the
  new command is a new variant, and `GrantKind::Seed` keeps its one field);
- the owner's key is derived beside the run's random stream, not drawn from it;
- gossip's timing and sync for a claimed mesh do not change.

If it moves, something of a claimed mesh changed, which is a fault of the build, not a reason to
re-pin. The matrix grows from 46 scenarios to 51, so `all --seeds 0..10000 --spread` runs about
196 seeds per scenario instead of 217, and must still end "0 failed" in under two minutes
(`AGENTS.md`'s "seed s runs scenario s mod 46" changes with it).

## 8. What was not chosen

- **A tab that looks for others before it claims, and joins by invite** (0058's way, kept for two
  tabs linked by hand without a login). Two tabs that cannot see each other yet both claim, and two
  claimed meshes never merge, so the race is permanent; a tab alone must wait or claim; one tab
  keeps the mesh, and when it reloads the mesh is new (0058's unhandled case). A rooted mesh has no
  host to lose.
- **Merging two claimed meshes.** It would need a grant that joins two seeds, signed by members of
  both, and a new identity for the result (the mesh id is one seed's id); the maps, stores and
  apps keyed under each mesh would have to become one; and any member could pull a foreign mesh in,
  which is admission without an invite. None of it is needed once two tabs root at one seed.
- **A first node derived from the passkey** (a seed of kind 1 signed by a node key every tab
  derives). The same node would run in every tab at once: 0053 saw a node started twice, where
  karyon keeps one session per peer and closes the other about twenty times a second, the second
  instance never sees a member `up`, and nothing tells the owner; health, incarnations and the
  shared map's owned keys would also be one node's from several places. And the owner's secret
  would be a node key, on a box's disk and in its link proofs.
- **The owner as a node of its own.** The same problem (one node in several tabs), the owner's
  secret in links and state, and under D5 as written a member could remove the owner.
- **A mesh id from the owner key with no seed grant.** Every set would need a root that is not a
  grant: a special case in decoding, ordering, the digest and the stored state. A seed grant keeps
  "a set is rooted at exactly one seed".
- **An owner add with a lifetime, a counter or a token** (section 2): no clock; nothing to order;
  nothing a copy could be used for.
- **Owner-only admission in a rooted mesh** (section 2).
- **Separate keys for admission and for requests** (section 5).
- **A delegated admitter now** (section 6).
- **The seed signed with an owner key of its own domain** (`bramble-membership owner grant`):
  the kind byte and the issuer field are in the signed body, so a grant signature cannot be read as
  another kind, and the request domain already separates 0052's use.

## 9. What it changes, crate by crate

Rough sizes for the rung's second half; the record changes no code.

| Where | What | About |
|---|---|---|
| `bramble-membership` | kinds 4 and 5 (`GrantKind::Root { nonce }`, `GrantKind::OwnerAdd { subject }`); `Grant::issuer` returns an `Issuer` (`Node(NodeId)` or `Owner(OwnerKey)`), `#[non_exhaustive]`; `OwnerKey`, `OwnerSecret` (0052's types, without requests); `GrantSet::root(owner, nonce)`, `GrantSet::owner()`, `GrantSet::admit_as_owner(owner, subject)` (heads as parents) and a way to sign with the seed alone; admissibility's owner arm; `Error::NotOwner`, `Error::OwnerAsNode`; `Members::is_empty`; vectors `root.hex`, `owner-add.hex`, `admission.hex` and their ids; the laws below; `docs/protocol.md` ("Grant", "Admissibility", "Resolution", "Properties") and the crate docs | 300 lines of code, 400 of tests and vectors |
| `bramble-gossip` | `Command::Enter`, `Reply::Entered`, `Error::NotAdmitted`; the candidate takes a rooted seed (already, through `GrantSet::from_seed`); tests: two groups over the test network's links, any interleaving, one digest; a claimed mesh refusing `enter` of another | 60 code, 200 tests |
| `bramble-sim` | the owner's key beside the stream, `Action::Admit`, I2 and I8 extended, five scenarios, the runner's budget checked | 350 |
| `bramble-node` | the `enter` line and admission text (as `invite_text`); the `contact` line at run time; `lan::to_dial` as section 3; tests | 250 |
| `web/` (with T4) | the owner key and nonce from T4's derivation, kept in memory; the rooted seed and owner adds made in the page (one SHA-256 and WebCrypto's Ed25519), checked against `bramble-membership`'s vectors as the box config is against `bramble-box`'s (0057, way (a)); `enter` typed on each box at its start; the contact line over `owner` and `contact` typed one way; 0058's invites over the link gone for logged-in tabs | the page's half; built in decision 0064 (differently: box 0 enters by the key, the others join by its invites) |
| `docs/glossary.md` | the new words (with this record); the rows **Issuer** ("the node or owner key that signed") and **Command** (`enter`, `contact`) when built | |
| `AGENTS.md`, `public/AGENTS.md` | the matrix's count (46 to 51) | one line |

## The laws

Each a statement a property test can hold; `O`, `O'` owner keys, `n`, `n'` nonces, `x` a node.

1. **Same key, same mesh.** `GrantSet::root(O, n).mesh()` depends only on `(O.owner_key(), n)`:
   two roots made anywhere from the same pair have the same mesh id and merge to one set; roots
   from different pairs have different mesh ids, and merging them fails with `WrongMesh`.
2. **A rooted seed admits nobody.** `GrantSet::root(O, n).resolve()` is empty, and no set of a
   rooted mesh ever counts `O` as a member.
3. **The owner admits anywhere in its mesh.** For every set `S` rooted at `S(O, n)`, every antichain
   `P` of `S`'s grants and every `x ≠ O`, the owner add of `x` by `O` with parents `P` is
   admissible in `S` and in every set holding its ancestors, and `x` is a member of `S` with it.
4. **Only the owner.** An owner add signed by any key but the seed's owner key is refused
   (`NotOwner`) in every set; in a claimed mesh every owner add is refused.
5. **One mesh by construction.** For sets `A` and `B` rooted at one seed and grown by any sequence
   of owner adds and member `Add`s (with invites), `A ∪ B` is a valid set, merge stays commutative,
   associative and idempotent down to the bytes, and `members(A ∪ B) = members(A) ∪ members(B)`.
6. **Order does not matter.** Any parents-first insertion order of a set holding kinds 4 and 5
   gives the same set, digest and members (0003's law, over the new kinds).
7. **An admission makes a member alone.** A gossip node given `enter` with an admission naming it
   is a member, holding exactly the admission's grants, with no input but the command; given one
   that does not name it, nothing changes.
8. **Groups converge on contact.** Gossip nodes admitted by one owner key in any number of groups,
   with any interleaving of messages, reach one digest once their links connect them and stay
   quiet (the test network's form of I1).
9. **Claimed meshes are unchanged.** The existing golden vectors decode and re-encode to the same
   bytes and ids; every existing law holds over sets with no kind 4 or 5; the pinned run's hash is
   unchanged.
10. **Bytes.** Kinds 4 and 5 decode then encode to the same bytes; any single byte changed in a valid
    encoding makes it invalid or another valid grant with another id; no input of arbitrary bytes
    panics.

For R7, stated and not built: (11) **permanent for a key**: once a set holds an admissible
`Remove` of `x`, `x` is a member of no superset, whatever owner adds of `x` it holds; (12) in a
rooted mesh a `Remove` of `y` by a node `x ≠ y` is inadmissible; (13) no cascade cancels an owner
grant.

## Questions for the owner

1. **One owned-seed kind or two?** Recommended: one. An owned mesh is a rooted mesh; R6's seed (a
   first node naming an owner key) is dropped when R6 is rebased, and R6's owner key is this one.
   Choose two if an owned mesh must be made on a box from a public key alone, with no signer.
2. **May members still admit by invites in a rooted mesh?** Recommended: yes, as today. A lost
   passkey then leaves a mesh that still grows, and `brambled` boxes by hand join as they do now.
3. **Removal in a rooted mesh, for R7: only the owner removes others, a node may remove itself,
   permanent for a key.** Recommended: yes; it is M3's proposal, with its credential already in the
   seed. Claimed meshes stay M3's open comparison.
4. **A lost or replaced passkey: a new mesh, for now.** Recommended: yes, and a hand-over signed by
   the old key designed with R7, before the page moves to a domain of its own (which changes every
   passkey, so every owner key).
5. **The owner key admits and signs requests: one key.** Recommended: yes; separate keys protect
   nothing that admission does not already give away.
6. **A tab's boxes keep their keys across loads (T6),** since in a rooted mesh every load otherwise
   leaves its boxes as members `down` for good, and a mesh holds 1,024 grants. Recommended: T5's
   page accepts it and says so; T6 keeps the keys; R7's removal clears what is left.
7. **The owner secret only in the page's memory while logged in, never in browser storage, never
   in the run.** Recommended: yes; each login asks the passkey again.
8. **One mesh per passkey**: the nonce derived beside the key under one label. Recommended: yes for
   now; a second mesh for one passkey is a second label, when someone needs it.
9. **The contact between tabs one way**, typed by the page whose box 0 has the higher node id, with
   a new `contact` command. Recommended: yes; the alternative, both ways, makes two contact tunnels
   between one pair of routers for no gain.

## As built (2026-12-06)

T5's simulator half is built, in two parts: the bytes and `enter` came in with R6 (decision 0052,
its addendum, branch `r6-on-main`, merged), and the rest on `t5-in-the-simulator`. Where the build
differs from the sections above, this section is the record.

### What was built where

| Where | What |
|---|---|
| `bramble-membership` | kinds 4 and 5, `Issuer`, `OwnerKey`/`OwnerSecret` grant signing, `GrantSet::root`, `admission`, `admit_as_owner`, `owner`; `NotOwner`, `OwnerAsNode`; vectors `root.hex`, `owner-add.hex`, `admission.hex`; laws 1 to 6 and 10 as property tests (`tests/rooted.rs`, and histories in `tests/laws.rs` that root half their meshes) |
| `bramble-gossip` | `Command::Enter`, `Reply::Entered`, `Error::NotAdmitted`; laws 7 and 8 as property tests (`tests/rooted.rs`); examples: an admission makes a member alone, two groups converge on contact, two rooted meshes of two keys (or one key and two nonces) stay two |
| `bramble-node` | `enter BRAMBLE-ADMISSION:…` (`admission_text`); `contact <text>` at run time (the app network's line); the LAN dial rule for a rooted mesh |
| `bramble-sim` | the owner's key and nonce beside the run's stream, `Action::Admit`, I2 and I8 over rooted meshes, sites in placement, six scenarios of rooted meshes and the two generations, the handover sweep |
| scenarios | runs with owner's devices root their mesh; `--test wan`: two places of one owner, each entered alone, meet by `contact` typed at run time (with box 1 reachable or not); `--test lan`: three boxes of one owner find each other by what they say on the LAN |

### Changes from the plan above

- **Eight scenarios, not five: the matrix grows from 46 to 54.** The sixth is
  `one-owner-after-a-tab-closes`, for decision 0061's limit (below); the seventh and eighth are
  the owner's generations, a rooted and a claimed mesh (below). `AGENTS.md`'s line reads "seed s
  runs scenario s mod 54"; the public `AGENTS.md` names no count (the simulator is not exported).
- **The simulator models sites now.** A member's owned key `site` reaches every store as
  `Input::Sites`, as the node hands its store the site its facts state, and the placement check
  walks the ranking by site (decision 0026). Runs that state no site take the same inputs as
  before.
- **The pinned run's hash moved, `e5eb946e…` to `eeced55e…`**, against "it stays" in section 7.
  Law 8's property test found a bug of gossip that is not the rooted mesh's: two nodes still
  joining, linked only to each other; one becomes a member through another link while their
  `Hello`s cross. Its `Hello` carried no digest, its digest changed before the other's `Hello`
  came, and a first `Hello` got no `Digest` back, so the other node, holding no grants, never
  asked, and waited for ever (a claimed mesh meets it as well; the simulator's flapping links
  had hidden it). A link now remembers the digest this node last gave the peer, and a first
  `Hello` from a peer of the mesh is answered with a `Digest` when that digest is stale and the
  peer's `Hello` does not show the current one (`docs/protocol.md`, "Hello, and the mesh of a
  peer"). The pinned run meets that case while its boxes join and now sends those digests, so
  its trace changed. Checked: with that change alone reverted, the rest of the build gives
  `e5eb946e…`, so no byte of a claimed mesh changed otherwise. The case is kept as a regression
  example (`a_joiner_hears_a_peer_that_became_a_member_while_hellos_crossed`). It may be what the
  tabs ladder saw after T2 (a box that joined late stayed unheard by some members); that is not
  shown.
- **`Admit` is given again until the box is a member**, every 5 s, also after a crash that lost
  the write `enter` made: a step that has given its admission once ends when the box is a member
  of the rooted mesh. A box that is a member already is given it once more (`owner-in-two-places`
  gives node 0 its admission again: `Entered`, nothing changes).
- **The dial rule applies to a rooted mesh only.** A claimed mesh dials as decision 0054 says:
  there a box that says the mesh and is no member is a joiner, which says nothing (a joining box
  advertises no mesh), or a box that lies.
- **`contact`** is the app network's line (`net.rs`), answered `reply command=contact
  contact=<node id>`; the same contact again changes nothing, another is refused while the first
  is tried, a box with no system address takes none.

### What the page hands the node, for a tab to enter

The page's half (with T4 in `web/`; built in decision 0064) needs this seam, and nothing else of the node:

1. **The owner secret**: the PRF output of the second input, `bramble/v1/owner`, in the login's
   ceremony (decision 0061, section 1), through its own derivation (HKDF, salt `bramble-owner-v1`)
   to 32 bytes: the RFC 8032 private key. In the tab's memory only, never stored, never in the
   run's recorded actions.
2. **The nonce**: 32 bytes the same in every tab of the passkey, not secret. Proposed:
   `SHA-256("bramble-page mesh nonce" 00 ‖ owner key)`, so one passkey roots one mesh (question 8).
3. **For each of the tab's boxes, once it has printed `booted node=<64 hex>`** and before any other
   line is typed to it (a logged-in tab types no `claim` and no `join`), the admission:
   - the rooted seed: `01 04 ‖ owner key ‖ 0000 ‖ nonce` (68 bytes), then the Ed25519 signature by
     the owner secret over `"bramble-membership grant signature" 00 ‖` those 68 bytes; its id,
     the mesh id, is `SHA-256("bramble-membership grant id" 00 ‖` the 68 bytes`)`;
   - the owner add: `01 05 ‖ mesh id ‖ owner key ‖ 0001 ‖ mesh id ‖ node id` (132 bytes), then its
     signature the same way;
   - the grant set encoding: `01 ‖ 00000002 ‖ 00000084 ‖ seed (132 bytes) ‖ 000000c4 ‖ owner add
     (196 bytes)`: 341 bytes;
   - typed as `enter BRAMBLE-ADMISSION:<the 341 bytes in RFC 4648 base32, upper case, no padding>`
     (564 characters). The box answers `reply command=enter mesh=<64 hex>`, the same mesh in
     every tab of the passkey; a box that was entered already answers the same and changes
     nothing.
   The page checks its encoder against `bramble-membership`'s vectors (`root.hex`,
   `owner-add.hex`, `admission.hex`, `ids.txt`: owner secret `0e`×32, nonce `5e`×32, the subject
   the node id of the key `02`×32) as it checks its box config against `bramble-box`'s (0057).
4. **Contact across the link**: once both tabs' box 0 have answered `enter`, each tab sends the
   other its box 0's contact (`<node id>@[<system address>]:7000 via <outer address>`) over the
   link's reliable channel, and the tab whose box 0 has the higher node id types
   `contact <the other's text>` on its own box 0 (question 9). Nothing else is passed: no invite.
   The `--test wan` scenarios are that step between two places, each box entered alone; the two
   count each other about 0.4 s after the line.
5. **A box restarted from its disk** is a member already; **a box with a new key** (a tab loaded
   again) needs a new admission, and the old key stays a member, `down` (section 3, "A cost that
   grows").

### Decision 0061's limit: no way in after the mesh's tab closes

Half of it is gone, half is not.

- **Membership: gone.** A tab's boxes need no member to admit them, so a tab that logs in after the
  first tab closed is in the mesh by construction, and on contact with what is left it is one
  mesh with it. Shown in the simulator by `one-owner-after-a-tab-closes` (boxes 0 and 1 of the
  first tab and 2 and 3 of the second form one mesh; the first tab's boxes are destroyed at 15 s;
  boxes 4 and 5, admitted at 25 s and never introduced, meet 2 and 3 at 30 s: all of 2 to 5 count
  each other at the end, at 400 seeds of its own and in the 10,000).
- **Reachability: still the page's to wire.** A box at another place is reached through a box
  that keeps an entry tunnel at an outer address (decision 0019); 0061 found that only the first
  tab's box 0 had one, and that giving a joined tab's box 0 both an entry and a contact broke its
  joins in a tab of four boxes. With rooted meshes no tab joins: every logged-in tab's box 0 can be
  wired as a first tab's (an outer address and an entry tunnel), and `contact` is typed at run
  time by one side only. `two_reachable_places_of_one_owner_meet_by_a_contact` shows a box that
  keeps an entry tunnel and is given a contact meeting the other, with one box per place; with a
  tab of four boxes it is not shown here, and is the page's pair's to check.

### What `contact` needs from the routing (for T4b, "every place is a way in")

On 0061's limit, the owner asked on 2026-12-06 for a way in that belongs to the mesh and depends
on no node. Admission is that already (above); the way in is T4b's, in the tunnels and routes. What a box given
`contact <X>` relies on, and nothing more:

- **X keeps an entry tunnel** reachable at the outer address the text names (decision 0019: its
  router's tunnel port, forwarded by its home router). `contact` adds nothing at X.
- **On the box given it, the route to X's system address (`/128`) goes through the contact tunnel**
  while that tunnel is there, whatever other tunnels the box keeps: in particular over its own
  entry tunnel's route for the whole system prefix, if it keeps one (longest prefix). The two wan
  scenarios hold this with one box per place; 0061's failure, with an entry beside a contact in a
  tab of four boxes, is not reproduced here and is T4b's to settle.
- **After the link to X**, the pair tunnels of decision 0025 carry everything else, and the contact
  tunnel is removed once the pair tunnel to X is up, as for a configured contact.
- **One contact at a time.** The node tries the contact it was given (its tunnel added again 5 s
  after it fails) and refuses another while it is tried; it does not choose among places. Any
  place that keeps an entry and is up serves: which one, and trying the next when one is gone, is
  the page's (or T4b's, if it wants the node to take several: a change to `contact` to agree
  first).

`contact` adds `Tunnels::set_contact` in `tunnels.rs` (a contact kept from then on as a configured
one is); nothing else of the tunnels or routes changed.

### Generations: the mesh outliving the places that founded it

The owner's acceptance scenario for the tabs ladder (2026-12-06): one tab, a second one that
connects and gets the state, the first closed, a third that gets the state again, "showing that
the mesh basically survives even if the original source ... is gone". In `bramble-sim`, at the
protocol level, as **generations**: places of boxes that come, take over, and are gone for good.

- `generations-rooted` and `generations-claimed` (in the matrix, which now has 54 scenarios):
  three places of three boxes, each stating its site (decision 0026). Place one founds (by the
  owner's admissions, or a claim and invites) and writes six keys and six objects; place two comes
  (admissions, or invites from place one) and meets it; place one is destroyed (gone for good,
  not crashed); place two splits and heals, and writes four keys and four objects; place three
  comes through place two only (admissions, or invites from place two); place two is destroyed.
  Links flap (every 15 to 40 s, down 0.3 to 3 s) and jitter 20 ms throughout. Expected and checked
  at the end: place three's boxes are the members it counts besides the gone ones, they agree on
  one map holding every key with its value, every object is read from each of them, and
  throughout the matrix's invariants hold, I14 among them (no box that is destroyed takes the last
  correct copy of an object reported safe with it).
- **The law, and its bound.** No key and no object acknowledged is lost across a generation when
  the place before stays until the next one has had the simulator's own bound for copies to be in
  place after a change: I13's `store_bound`, the map's bound (about 11 s for nine boxes on these
  links) plus `down` (15 s), the stand-in interval (30 s) and 5 s, about 61 s; the matrix gives
  62 s (`HANDOVER`). Held at 200 seeds of each kind, 30 more in a test of its own, and its share of
  the 10,000.
- **When a place leaves earlier** (`generations_handover_sweep`, 20 seeds each, with the faults):

  | Handover (place before gone, after the next one's contact) | rooted: runs that kept everything | claimed |
  |---|---|---|
  | 1 s | 2 of 20 | 1 of 20 |
  | 5 s | 2 of 20 | 0 of 20 |
  | 20 s, 30 s, 35 s | 2 of 20 | 2 of 20 |
  | 40 s, 50 s, 62 s | 20 of 20 | 20 of 20 |

  Every loss is I14 at the **second** handover (place two destroyed with the last live copy of an
  object); the first handover lost nothing even at 1 s, and no run lost a key of the map, which is
  on every box. **The finding:** a place that is gone keeps its share of placement until its boxes
  have been `down` for the stand-in interval. Placement ranks every member, the gone ones too, and
  spreads copies one per site in the order of the sites' best boxes; a gone box is passed over
  only once it has been down for `stand_in` (decision 0026's rule, unchanged). So for about 44 s
  after place one left (14 s to be seen `down`, then 30 s), an object whose ranking puts site
  "one" before site "three" keeps its copies at site "two" and the gone site "one": place three
  gets none, and place two leaving then takes the last live copy. In the first handover all sites
  are alive and copies spread at once. What would change it, for the owner: a gone member counted
  out of placement sooner (removal, R7; or a shorter stand-in), or a copy at every place (below).
  *Correction (2026-12-06, decision 0063).* The 14 s is how long place two took to see place one
  `down`; it did not hold place three back. Place three never heard place one, and a store counts
  a member it learns of without hearing it `down` from that moment: place three counted place one
  `down` from its contact, and the 30 s stand-in is what held it back. Decision 0063 adds a
  surplus copy at `down` and a signed word of leaving; with them a vanished place is followed
  from a handover of 10 s, and one that says it is leaving at once (the matrix's handovers are
  now 20 s and 10 s).
- **Measured** (calm runs: no flaps, jitter 5 ms; 5 seeds each):

  | | rooted | claimed |
  |---|---|---|
  | contact to one map (place one meets place two) | 216 to 338 ms, 9 to 12 KB, 88 to 129 messages | about 2,030 ms (the joins), 15 to 16 KB, about 210 messages |
  | contact to one map (place three meets place two) | 284 to 549 ms, 13 to 18 KB | about 2,030 ms, about 19 KB |
  | a place's loss to every object at its two copies again | 8.5 s, or 44.2 s when a gone box was chosen | 8.6 to 13.3 s, or 44.5 s |

  Copies to the new place after a contact are not a separate measure: they follow the map at once
  while every site is alive (the first handover, even at 1 s), and wait for the stand-in while a
  gone site still ranks (above).
- **What the gone boxes cost.** They stay members, seen `down` (removal is R7's). Gossip sends them
  nothing: no box links to them, and a heartbeat goes to linked members only. Each heartbeat
  still lists every member, gone ones too (52 bytes each, section 3, "A cost that grows"): idle
  traffic per box was 1,740 B/s while places one and two were the members, 2,520 B/s once place
  three had entered (nine members, six up), and 1,008 B/s with place three alone up (six gone).
  Placement: as found above, a gone box is chosen until it has been down for the stand-in
  interval, and stood in for after; nothing stalls past that.
- **"Replicate the state to each place"**, as built: the shared map is on every box, so at every
  place. Objects are on two boxes (`copies = 2`), spread one per site as far as two copies go, so
  with three places up an object is at two of them, never three. A copy at every place would be a
  change to the store's placement (not made: the owner's to decide, as a rule, or as a setting
  such as `copies` per mesh). The scenario shows what the current rule costs: the place that
  comes third gets copies only as the gone place drops out of placement.
  *Decided (2026-12-06):* the owner judged replication to two tabs enough, with a warning on the
  page for the rest. Two copies spread over places is the rule, and stays it; a copy at every place is not
  wanted. How soon the rule is met again after a place is gone is decision 0063's.

### Left

- The page's half (with T4's pair): the seam above, and its checks. *Done* in decision 0064
  (T5p): every tab's box 0 enters by the admission the page makes with the tab's key.
- R7's laws (11 to 13) and scenarios (`owner-add-races-remove`, `stolen-box-in-a-rooted-mesh`).
