# 0081. The node's membership on the record set

Status: **accepted**, 2026-12-14 (proposed that day; the owner's answers in the evening, at the
end), for the move of the access ladder (`PLAN.md`, "The node's membership onto the record set").
Where it rests on something not checked in the tree, it says **(assumed)**.

## Context

**What decides membership today.** `crates/bramble-membership` holds a node's **grant set**: hand
written bytes (`docs/protocol.md`, "Membership"), a seed and the grants that admit nodes, resolved
to the members by its own `resolve`. There are two kinds of mesh:

- A **claimed mesh**: a box types `claim`, signs a seed (kind 1) with its node key and a random
  nonce, and is its first member. It has no owner key; each claim is a new mesh.
- A **rooted mesh** (decision 0059): a rooted seed (kind 4) names the **owner key**, and its nonce
  is derived from that key (`bramble-owner`, `mesh_nonce`), so one owner key gives exactly one
  mesh id. The owner's tool makes an **admission**, the seed and an owner add (kind 5) for one
  node key, and types it to the box's console (`enter`; `brambled ctl <dir> enter <key file>`,
  decision 0064). The page's tabs and the release's first five minutes (`first-five.sh`: `key
  new`, then `ctl boxN enter owner.key`) use this form only.
- In either, a member admits a newcomer by an **invite** (145 bytes, `BRAMBLE-INVITE:`), signing
  an add (kind 2) when the newcomer presents it.

`bramble-gossip` carries the grant set (its wire version 2: `hello`, `digest`, `ids`, `grants`,
`join`, `refused`, heartbeats, signed incarnations, words of leaving) and keeps it, with the node's
secret key and incarnation, in one blob, the state record `gossip/stored`. Removal does not exist:
a remove (kind 3) decodes and is refused (`Error::RemoveNotSupported`); the node's console takes
`claim`, `invite`, `join`, `enter`, `id` and `leave`, and nothing removes a box.

**What W1 and W2 built beside it.** The access core (`crates/bramble-access`) holds the model's
records (`spec/records.md`: COSE_Sign1 over deterministic CBOR), resolves them with taking back
(section 7: who may take back, seen stays, unseen falls, a key taken back is ended for good), and
since the groundwork keeps that resolution by changes (100,000 records: an insert 82 µs, a record
concurrent with the last 100 about 1.4 ms) and reconciles two record sets by ranges (section 5). In
the simulator every box holds a core beside its gossip machine, mirroring each grant into records
(rung W2a, invariant I25), and the simulator's attacks show the rule holding where M3's three did
not. No box holds a core: the node uses `bramble-access` only for today's store rule (`Who`,
`Reach`, `allows`, `AppGrant`).

**What does not happen until the move.** Taking a box back has no effect on a real box: gossip
never drops a removed node, since its grant set cannot hold a removal. A box that leaves for good
cannot say so. And `spec/` and the node disagree on the bytes of membership: `spec/README.md`'s
questions 7 and 24 answered "new bytes only, a new mesh id"; the node still speaks version 2.

**The measure of what moves**: the access rule's ledger (`xtask/tests/access_rule/ledger.txt`)
holds 40 entries marked `move`, every place outside the core that still reads or checks
membership's bytes: 24 in `bramble-gossip` (its messages, its node, its stored state, its
commands and events), 7 in the node (`admission_text`, `invite_text`, `gossip.rs`, `host.rs`'s
`with_clients`, `lines.rs`), 5 in `bramble-keys` (`verify_grant`, `verify_invite`,
`verify_leaving`, `verify_incarnation`, the owner key's `verify_grant`), 2 in `bramble-owner`
(`admission`, `mesh`), 1 in the scenarios' harness (`enter_line`) and the crate
`bramble-membership` itself. The move is done when they are gone, and when the page writes none of
membership's bytes: `web/src/owner.ts` writes the rooted seed, the owner add and the admission's
text itself in TypeScript, which the ledger cannot list, since its check reads Rust (section 4,
"The page").

## Decision in brief

1. **One membership: the core's.** The node holds one core, and its members are the core's
   `members()`. `bramble-gossip` carries records and asks the core about each; its grant set goes,
   and so does `bramble-membership`.
2. **The next wire version, gossip version 3** (section 2), carries records, the record set's
   digest and the reconciliation of `spec/records.md` section 5. Two boxes of versions 2 and 3 do
   not speak; the newer says so at the first message.
3. **A box keeps each record under a key of its own** in its state (section 3), beside a small
   blob of its key, incarnation and mesh. The old blob is read once, at the crossing, and never
   written again.
4. **A mesh crosses once** (section 4): the owner types one command on one box of the new release;
   every other box, on the new release, follows by itself from its old file. Objects, the shared
   map, desired state, secrets and leases are kept: none is bound to the mesh id. The app network's
   addresses change.
5. **`claim` is retired with the move** (section 5): every mesh is rooted, every box entered with
   an owner key, as the documented first five minutes already do.
6. **Removal and leaving for good become real** (section 6): the owner's `ctl remove`, a member's
   `remove` for what it admitted, `leave --for-good`; a removed box stops being a member at once
   and says why.
7. **Five slices** (section 7), numbered as first proposed: the second, the page alone, is folded
   into the fourth. The fourth is the first that changes the wire, and everything before it merges
   with no flag day.

## 2. The next wire version (to move into `docs/protocol.md`, "Gossip", when built)

Written as `docs/protocol.md` would carry it. Conventions as today: fixed-width big-endian
integers, a version byte first, one valid encoding per value, decoders that reject trailing bytes,
a presence byte `0` or `1`. Messages are not signed; the link authenticates the sender, and the
records carry their own signatures. The link's exchange (`docs/protocol.md`, "Links") does not
change: its proofs name node keys, never a mesh.

**Words.** A **record** is one record of `spec/records.md` (at most 16,384 bytes); the **record
set** a node holds for its mesh is its core's; the **mesh id** is the seed's record id; the
**digest** is the record set's (`spec/records.md`, section 5).

### Messages

Every message starts with version `3` and a kind byte. Other versions, and kinds `0` and
`11..=255`, are rejected; what a node does with a message of version `2` is in "Two versions",
below. A message is at most 65,536 bytes.

| Kind | Name | Fields after version and kind |
|---|---|---|
| `1` | hello | mesh: presence, `[32]`; digest: presence, `[32]`. A digest without a mesh is rejected. |
| `2` | digest | digest `[32]` |
| `3` | ranges | a reconciliation message (`spec/records.md`, section 5, "The bytes"), the rest of the message |
| `4` | records | count `u16`, then count × (`u16` length, record), in canonical order (parents first) |
| `5` | heartbeat | as version 2, its digest the record set's |
| `6` | join | `u16` length, then an invite record (kind 13), which must decode under the core's profile |
| `7` | refused | reason `u8` (below) |
| `8` | leaving | as version 2: node id `[32]`, incarnation `u64`, signature `[64]`, the signature over the new mesh id |
| `9` | incarnation | as version 2, the signature over the new mesh id |
| `10` | want | count `u16`, then count × record id `[32]`, strictly ascending |

Gone from version 2: `ids` (kind 3), which named every grant id held, and `grants` (kind 4), whose
place `records` takes. A message that does not decode is dropped, with no effect, as today.

The refusal's reasons are the core's (`bramble-access`, `Reason`), each written in a line in the
core's word: `1` the invite's token admitted another node (`spent-token`); `2` the invite's
issuer is no member (`authority`); `3` another mesh (`other-mesh`); `4` the receiver is no member
(`not-a-member`); `5` the joining key was taken back (`ended-key`); `6` any other refusal of the
core, its word in the receiver's line only. Slice 1 settled what this record first assumed: a
spent token is a reason of its own, and the table is `spec/records.md`, section 8. No join
produces `3` (an invite of another mesh does not verify under this mesh's id and is refused
`authority`). Slice 3 kept `3` for a hello that named another mesh: a member that closes such a
link sends `refused` `3` first, so that the peer can write why the link closed (`other-mesh`)
instead of seeing it close in silence; a node that is no member closes nothing and sends nothing.
A reserved byte would have left the one case a node can name without a word.

### Hello, sync and joining

The hello's rules are version 2's ("Hello, and the mesh of a peer"), with the record set in place
of the grant set. Sync is the reconciliation of `spec/records.md` section 5, over what each may
give the other: every record to a member, the membership closure to a peer that is not a member
but says hello with this mesh (it is joining), nothing to a peer of another mesh.

- **Its start.** A node tells every peer of its mesh its digest: in its hello, in a digest message
  when its set changes, and in every heartbeat. Of two whose digests differ, the one with the
  lower node key starts (a `ranges` message, `Core::reconcile_start`); the other answers an
  unequal digest with its own digest. **One reconciliation is open on a link at a time**: it ends
  at a `ranges` that skips everything (`01 00 00`), sent by either side, or once it has not moved
  for the suspect interval; a side whose answer would be that sends it, so that both know the link
  is free. When one ends, the lower key does not start again while both digests are what they were
  at its end, until its next heartbeat to that peer; unless its own digest moved after it last sent
  the reconciliation a `ranges` (a record taken from another peer meanwhile), which the end does
  not cover: then it starts the next at once (slice 4g).
- **One feed at a time.** A reconciliation that has given a node records *feeds* it. While one
  does, the node starts none on another link, keeps a `ranges` that starts one on another link
  unanswered until the feed ends (then answers it), and ends one on another link that gives it
  records too, answering it with `01 00 00`. A new box is so given what it lacks by one peer,
  not by each.
- **An answer** to `ranges` is up to three messages, in this order: `records` (what the asker's
  lists lack, as the core gives them), `want` (the ids of the lists it lacks), `ranges` (the
  ranges still differing); none when everything matched. `want` is answered by `records`.
- **Its pace.** An answer gives at most one `records` message (at least one record) and asks for
  at most 64 ids; what it did not reach it says as the fingerprint of the rest, which the next
  answer takes up (`spec/records.md`, section 5, "Its pace"); the answer to a `want` is at most one
  `records` message of the first 64 ids it names. So a link carries at most a records message and a
  ranges message of a reconciliation a round trip, and a heartbeat or a removal sent on it waits
  behind no more.
- **Receiving.** A node takes records only from a peer of its mesh, and inserts each into its
  core in order; one that is not admissible is dropped. A paced answer gives in the ids' order,
  not parents first, so a record whose parent is missing **waits** for it, held by the node (at
  most 64 MiB, beyond which it is dropped and given again), and is inserted after it; what still
  waits once no reconciliation is open is dropped, for the next to give again. It persists what
  it took before it sends anything that depends on it, as today.
- **Pushed.** A record made on the box (by the owner's tool, the console, or the node answering a
  join) that is a new head of its set, at most 16 at once, goes at once to every peer of the mesh
  in a `records` message, as much of it as each may be given (`Core::wanted`), before the digest
  that names it; a record a peer gave is not pushed on. A removal so reaches every linked box in
  one link's latency, ahead of any reconciliation; a box still being fed takes it once it holds
  its parents (it is not in step meanwhile, so a grant that must be fresh is refused there).

**Signed incarnations** (kind 9) are version 2's (`docs/protocol.md`, "Signed incarnations"), told
once a link: a node keeps, per link, the latest incarnation of each node it told the peer or the
peer told it, and tells the peer a signed incarnation only if it is later. It keeps one about a
node it does not count a member yet, member or not itself, until it does; and what it told a peer
of one mesh is forgotten when either names another.

**Joining.** As version 2's "Joining", with the core in place of the grant set:

- an **invite** is an invite record (kind 13) a member's core makes (`Issuer::invite`); its text is
  `BRAMBLE-INVITE:` and RFC 4648 base32 of the mesh id `[32]` and the record, so that the joining
  node knows the mesh before it holds any record;
- a joining node holds a core of the invite's mesh, empty but for what it is given (its
  **candidate**), says hello naming that mesh, and is given the membership closure;
- a peer has **proven** membership when the candidate counts its key a member; the joining node
  sends its join to the proven peer with the lowest key it has not tried;
- a member that receives a join makes a membership grant naming the link's key, with the invite,
  on the membership closure's heads (`Issuer::node(..).membership`; a grant is a record of the
  closure, whose parents are records of the closure only, `spec/records.md`, section 5), and inserts
  it; its digest changes and the joiner is given the grant by sync. A refusal is a `refused` with
  the core's reason;
- **enter** takes an admission: a seed and one membership grant by the owner, its text
  `BRAMBLE-ADMISSION:` and base32 of a `records` body (count `u16`, then each record with its
  `u16` length), at most 4,096 characters.

### Two versions

A node of version 3 that receives, as a peer's first message, a hello of version `2` closes the
link and says once per peer and boot, in a line, that the peer speaks the older membership:
`gossip-older peer=<id> version=2`, with the words "this box speaks membership version 3; <peer>
speaks version 2 and is not a member of this mesh until it runs this release". It never answers
in version 2. A node of version 2 drops a version 3 hello (its rule today) and sees its links
close; it says nothing new, since its code is old. Boxes of the two versions also stop meeting on
the LAN: their multicast DNS adverts name different mesh ids (`bramble-mdns`, `mesh=`), and a box
dials only boxes of its own mesh.

### Budget

At rest a member sends what version 2 sends: one heartbeat per member peer per interval, at most
`36 + 52·n` bytes, its digest in it, and nothing else. The simulator's separate records channel and
its invariant I37 (one 65-byte digest per peer every 5 s) end with the mirror: the digest travels
in the heartbeat, as the grant set's does today. Under change, `records_reconciled` measured what
the reconciliation costs (`spec/records.md`, section 5: a change of two records 2.1 KB per box on a
mesh of 3 holding 1,000 records, 7.4 KB on 15; a new box given 10,000 records once by each of its
peers). Gossip's bound of 1,024 grants goes: a box holds every record of its mesh, as its memory
holds them (`measure_memory`: about 4.4 KB a record in a node's 32-bit memory, so a core alone
fills 1 GiB near 245,000 records). That a founding of 20 boxes or more exceeds the simulator's
traffic budget (I5) with no core in the run is gossip's own finding, older than this record and
outside it.

Measured on version 3 in slice 3c (decision 0007, "The core is the membership"): at rest the
records cost nothing but the digest in each heartbeat; a founding of the owner admitting every box
at once sent up to 1.8 times the messages and 2.2 times the bytes version 2 sent, past I5 at 15
boxes on a star and 20 on a mesh, a record reaching a box from many peers; and with the records
counted in I5, bringing a box in step with 1,000 records or more was past I5 at any size. That was
a defect of version 3, mended before it shipped (decision 0007, "Version 3's traffic, mended"): one
reconciliation open on a link, one feed at a time, a signed incarnation told once a link, new heads
pushed, and the pace above. A founding now costs less than version 2's at every size and shape the
simulator measures, in messages and in bytes, the busiest node's and all boxes' (all boxes': 0.19
to 0.83 times the messages, 0.48 to 0.93 times the bytes), and every founding of 3 to 30 boxes is
within I5. The reconciliation's own messages (`ranges`, `records`, `want`) are a class of their
own, as the shared map's sessions and the store's object bytes are: outside I5's rate, paced per
link as above, bounded in volume by the simulator's I40 (the records given at most twice what the
cores take new, and 200 more a box), and none in a window at rest. A new box is brought in step
with 10,004 records by 3.08 MB, the records given about once (6.07 MB before, given by each of its
two peers).

Mended again in slice 4g, a defect of the same rules: a reconciliation's end marked the link with
the node's digest at the end, also when the peer's "nothing more needed" answered an older
comparison, so a record the node took from a third box while the reconciliation was open was not
reconciled with that peer until the node's next heartbeat and the peer's next digest, about two
heartbeats (the sweep's `unplugged-box-line` seed 7882, I1 at 2.5 s on a line of five). The mark
now holds the digest the node had when it last sent the reconciliation a `ranges`, and none if
that moved, so the next starts at once (`bramble-gossip`'s test
`a_record_taken_while_a_reconciliation_is_open_starts_the_next_at_once`). The founding, a change
and a new box cost what they did (decision 0007, "A reconciliation's end, mended").

Mended in slice 4h, a hole in the same rules: a peer that is not a member could stall a member's
sync. Anyone who reaches a box's link port and names its mesh (its id is in the LAN advert) is
such a peer. Opening a reconciliation, giving one record and falling silent with the link up, it
held the box's feed: the give-up of a stale reconciliation ran only at a heartbeat to a member
peer, so the box started none with its members and held their starts unanswered, a taking back
that did not arrive by a push among what it held back. Dripping records forever did the same.
Now:

- a reconciliation that has not moved for the suspect interval is given up on every link,
  whether or not the peer is a member and whether or not the node beats (a joining node, one that
  awaits its crossing), with `01 00 00`, and what it held and owes is answered and started in the
  same call;
- a feed is a reconciliation that gave records new to the node, inserted or waiting for a parent;
  records it holds already, or not admissible, are no feed, and a feed whose records the core has
  taken none of for the suspect interval is given up, however it moves (records that wait start a
  feed and do not keep it: a first form that counted only records inserted let a second peer give
  again what waited, past I40 in the sweep's `a-catch-up-on-a-slow-link` seed 8248);
- a feed from a peer the core does not count a member is ended, with `01 00 00`, as soon as a
  reconciliation with a peer it counts one would start, starts, or gives it records. That is the
  simplest rule that holds: a member's sync never waits behind a non-member's, whatever the
  non-member sends.

A joining or crossing node counts no peer a member until the closure it is given names them, so none
of its feeds yields; it still gets its closure, because a silent feeder is given up after the
suspect interval and the next peer feeds it, and a feeder that keeps the session moving can do so
only by giving it records of the closure it lacks, which only a member's chain makes admissible: it
can delay the closure by at most the interval per record, and the node counts an honest peer a
member as soon as it holds that peer's grant, and then yields to it. What a **member** that drips
can still do: hold a node's feed, one record new to it within each suspect interval, while another
member's reconciliation waits. A liar among members is decision 0065's subject, not this one's.
Records waiting for a parent (at most 64 MiB) are one buffer for every feed, dropped only once no
reconciliation is open. `bramble-gossip`'s tests `a_silent_outsider_does_not_stop_a_members_sync`,
`a_dripping_outsider_yields_to_a_member` and
`a_joiner_whose_feeder_falls_silent_joins_through_another` failed before the mend. The simulator
holds no peer that is not a member at the wire's level (its attacker is a member or a removed box
that sends records; a peer that opens a reconciliation and falls silent or drips needs a new kind of
actor in the engine), so it has no scenario of this.

In the same slice a heartbeat carries its sender's own beat always: of a mesh above 1,259
members, the lowest 1,258 others' and its own, so that every member's peers hear it (the test
`a_heartbeat_always_carries_its_own_beat`; before, a member above the 1,259 lowest ids sent none of
its own and its peers suspected it).

## 3. What a box keeps

The node's state is `bramble-disk`'s `state` disk: records under byte keys, written atomically and
scanned by prefix, kept by that component in its own files (`log-`, `run-`, `snap-`, each with a
header and a SHA-256) that no reader of a key sees (decision 0053). The move adds two prefixes and
stops writing one key:

| Key | Value | Written |
|---|---|---|
| `gossip/held` | version `u8` `1`; secret key `[32]`; incarnation `u64`; mesh: presence, `[32]`; invite: presence, `u16` length, the invite's text bytes | when any of them changes, as `gossip/stored` is today |
| `access/r/` ‖ record id `[32]` | the record, as received | once, when the core first holds it; a write holds every record one message brought (at most 4,096 changes and 8 MiB, `bramble-disk`'s bounds) |
| `gossip/stored` | today's blob | never again: read once at the crossing (section 4), left as it was for a rollback |

One key per record, not one blob of the set: a value is at most 1 MiB (`MAX_VALUE`), about 3,300
records, and a blob rewritten whole at each record would cost the set's size per insert. Each
value is the record's bytes as received, so the key is checked on read: a record whose id is not
its key's is not taken.

**A restart** reads `gossip/held`, then scans `access/r/` (in pages of at most 4,096) and hands
every record to the core, which inserts them parents first whatever order they come in (a face
`Core::restore`, slice 1). A value that is no record, or not its key's, leaves the core
**incomplete** (`spec/records.md`, section 5): the box answers no to every ask but the owner's and
its own local grants', and says which key in a line at once and at each start, as for any record it
cannot hold. The box is a member when its core counts its key one; nothing else is stored about
membership.

## 4. The crossing

A mesh of version 2 crosses to version 3 once. Its mesh id changes: the new seed is a record of
`spec/records.md` (kind 1, `cnf` the owner key, `cti` the same mesh nonce), whose id is the SHA-256
of its `ToBeSigned`, not of today's body. That id does not cover the signature and the seed holds
nothing but the owner key and its nonce, so **anyone who holds the owner's public key computes the
new mesh id**, as anyone does today.

### What is bound to the old mesh id, and what is not

Checked in the tree:

| What a box holds | Keyed by | At the crossing |
|---|---|---|
| objects and their chunks (`bramble-store`, `bramble-disk`'s `objects`) | the hash of their bytes | kept |
| object keys, buckets, the index (`store/` in the map), placement (`place.rs`'s `score`) | names; the hash and the node key | kept |
| the shared map (`bramble-state`): entries, versions, owned keys | names; node keys; no signature | kept: members sync it, and the members keep their node keys |
| desired state (`apps/<name>`), replica placement, an app's key (decision 0052) | names; made per replica at each start | kept |
| the owner's signed requests (`sigv4`, decision 0052) | the owner key | kept |
| secrets, leases, the sign-in device's disk (decisions 0074, 0078, 0079) | names; the lease's key | kept |
| the signaller's rooms and the door (decisions 0064, 0067) | the owner secret's signaller root | kept |
| the node key and the incarnation (`gossip/stored`) | the box | kept: read into `gossip/held` |
| the grant set, invites, signed incarnations and words of leaving | the old mesh id | gone: version 3 signs over the new id |
| the app network's prefix and each box's subnet (`bramble-appnet`, `mesh_prefix`, `box_subnet`); the front's address and rank (`front_mac`, `front_rank`) | the mesh id | changed: the node publishes its new subnet when it learns its mesh (`net.rs`), the front its new address |
| the page's storage | only `bramble.key-source` (`expand.ts`) | kept |

So `spec/records.md` section 10's assumption, that the owner puts the site and the apps again, is
answered: **nothing the owner put is lost**. What changes is the app network's addresses. A
replica started before the crossing keeps an address outside its box's new subnet until it is
started again (**assumed**, from `apphost.rs` taking addresses at a start), and the store's check
of where a request comes from (`host.rs`, `reach`) would read such an address as the LAN's
(**assumed**). So the node starts its replicas again when its mesh changes, which the crossing's
slice builds and checks. (Slice 4c: not needed for the crossing. Every box is restarted to be
updated, boots a member of nothing and starts its replicas only once crossed, at the new subnet;
see "What building the crossing showed".) Visitors on the LAN meet the front at a new link-layer
address and find it again as a front moves today (**assumed**: within their neighbour caches'
timeouts).

### The owner's steps (recommended)

1. **Update one box** to the release that carries version 3. It starts, reads `gossip/stored`,
   keeps its key and incarnation, and waits, a member of nothing. The node says `crossing-awaiting
   mesh=<new> from=<old> members=<n>`, and `brambled` says it in the owner's words: "this box was
   a member of mesh <old mark> in membership version 2 (<n> members) and waits for its owner to
   cross it to mesh <new mark>; at this box or another of the mesh, type: `brambled ctl <box dir>
   cross <owner key file>`". It serves no member traffic meanwhile; its disk is as it was.
2. **`brambled ctl <dir> cross <owner key file>`** on that box. The tool asks the box for the old
   mesh's members with a console line, `old-members`. The answer is the old mesh, its owner key,
   the mesh the box awaits, and the node keys its old grant set counts. It does not say when each
   was last seen up (slice 4c): the box that answers runs version 3, and version 2 kept health in
   memory only. The tool signs, in the new bytes, the seed and one membership grant per old member,
   the seed alone as parent (as the page signs owner adds today). It types them to the box
   (`records <text>`), which becomes a member of the new mesh holding every old member's grant, and
   prints the keys it admitted. `--leave-out <node id>` leaves a member out (a box lost or stolen).
   The tool compares no key (slice 4c). A key file that is not the old seed's owner's signs a seed
   of another mesh, which the box refuses in the node's words ("records of another mesh"); the
   tool then says which mesh each side names.
3. **Update every other box.** Each starts, reads its old file, finds the old rooted seed's owner
   key, and hands it to its core as the mesh it awaits (`Core::awaiting(owner key, mesh nonce,
   …)`, which slice 1 left out as the crossing's alone: the core is of the mesh of that seed's
   record id, `hook::seed_mesh`, and so takes only a seed of that key, signed by it). It says
   hello naming the new mesh, is given the membership closure by a crossed box, finds its own key
   admitted, and is a member: `crossed mesh=<new> from=<old>`. A box that was never a member of
   the old set stays waiting and says so at each start. A box left out says so once it is in step
   with a member that does not count it (`crossing-left-out`, and what its owner types to enter
   it).
4. **The page** crosses at its next load with nothing typed: a tab's mesh is a function of its
   owner key, and from the release of slice 4 the page makes its mesh id, its seed, its owner's
   membership grants and their admission's text with the core's makers, in a component it runs
   beside `owner.ts`, signing with WebCrypto as it does today ("The page", below). The page and
   the boxes change version together: a tab of version 3 and a box of version 2 do not link.

A box crosses by itself only from its own old file and the owner's signature: its old file says
which owner key to trust, which today's grant set already proves (the rooted seed is signed by
that key and its id checked), and the core then decides everything else. Reading the old file is
the crossing's adapter in the node: it hands the core what arrived and decides nothing. It stays
until the release after the move, with a ledger entry of its own saying so. (Slice 4c: no entry
is needed while version 2's code stays. The reader, `bramble_gossip::crossing`, reads the old
rule only through what the ledger lists already, `Stored::decode` and the old crate's
resolution. It gains its own entry at slice 5, when those go.)

**A claimed mesh does not cross by itself**: it has no owner key to trust. Its owner makes one
(`brambled key new`) and enters each box (`ctl <dir> enter`), which makes a new mesh whose members
are those boxes, their objects and map kept as above.

**Lost and kept.** Kept: the boxes' keys, everything in the table's "kept" rows, and who is a
member. Lost: how each member was admitted (every old member is now the owner's admission, rank 1,
so a member no longer outranks one it invited); invites not yet used; the old conflicts' reports;
a box's own `leave` words and incarnations of the old mesh (each box beats anew).

### The page

Two rules of the owner meet here: the page and `brambled` run the same Rust, TypeScript being the
browser's glue only, so no CBOR, COSE or record id is written in TypeScript; and the owner secret
never reaches the run, the DOM, the console, `window.bramble` or storage (decision 0064).

**What `web/src/owner.ts` makes today**, checked in the tree. Every tab holds an `Owner` from its
load (`main.ts`, `Owner.random`), replaced by an import (`expand.ts`, `Owner.fromText`) or a
passkey (`passkey.ts`, `Owner.fromPasskey`):

| What | How | Membership's bytes? | After the move |
|---|---|---|---|
| the owner secret, 32 bytes | random; or decoded from its text; or HKDF of a passkey's PRF output (`owner secret`) | no | unchanged |
| the signing key and the owner key | the secret imported as PKCS #8, non-extractable for signing; the public half read once through an extractable import's JWK | no | unchanged |
| the secret's text and its decoder (seven refusals) | `bramble-owner`'s text, written again in TypeScript | no | unchanged |
| the signaller root and its text | HKDF of the secret (`signaller root`); the root's text as `bramble_owner::encode_root` writes it | no | unchanged |
| the mesh nonce | SHA-256 of `bramble-owner mesh nonce` 00 and the owner key | the seed's input | made in the component |
| the rooted seed | its 68-byte body (kind 4, the owner key, the nonce) and a signature by WebCrypto over `GRANT_SIGNATURE` and the body | yes | a seed of `spec/records.md`, made in the component, signed by WebCrypto |
| the mesh id, its hex and its mark | SHA-256 of `GRANT_ID` and the seed's body; the first four bytes in hex | yes: a grant id | the seed's record id, from the component |
| the owner add of a box | its body (kind 5: the mesh, the owner key, one parent, the node id) and a WebCrypto signature, each time a box asks to enter (`main.ts`, the run's `node` message) | yes | a membership grant of the owner, made in the component, signed by WebCrypto |
| the admission's text | a grant set of the two (version byte, `u32` count and lengths), base32, `BRAMBLE-ADMISSION:` | yes | the core's `Admission`, from the component |

The other callers read only the mark, the mesh's hex (`expand.ts` compares two keys by it and
names the downloaded file by the mark; `passkey.ts` gives the mark to the door as the passkey's
fingerprint) and the signaller root. What leaves `owner.ts` with the move: `GRANT_SIGNATURE`,
`GRANT_ID`, `NONCE`, `u32`, the seed's, the add's and the set's layouts, and the hash of the mesh.

**After the move.** The Rust the page asks is not `bramble-client`: that is a visitor's device in
the run, a program of lines on stdin and stdout, and the owner's work done there would be done in
the run. It is a library component of its own under `components/`, `bramble-admission` (slice
4d), built by `xtask build`, translated at the page's build by the host kit as every component
the page loads is, and instantiated by the page's main thread beside `owner.ts`; never handed to
the run. It holds no key and imports nothing (checked by its build and its test; how, in "What
building the page showed" below). Its Rust is the core's makers through `bramble-owner`, the functions
`ctl` calls too: the mesh of an owner key (the seed's record id, which covers no signature; the
core's face gains it with the crossing's `Core::awaiting`, which computes the same id), and the
admission of a node (`hook::seed` with the mesh nonce, `Issuer::owner(mesh, owner)
.membership(node, None, &[seed])`, `Admission::new`).

At a tab's load the page asks it once for the mesh of its owner key (`mesh`: the mesh id, whose
first four bytes are the mark). For each box that asks to enter, since the core's `Sign` is
synchronous and WebCrypto's signing a promise, the seam is two calls, not a callback:

1. **`to-sign(owner key, node id)`**: out of the page, two public keys; back, the mesh id and the
   two `ToBeSigned` (the seed's, the membership grant's). The component runs the makers with a
   signer that writes down what it is asked to sign and answers 64 zero bytes, and drops what they
   made.
2. **`admission(owner key, node id, two signatures)`**: in, the two signatures the page made with
   `crypto.subtle.sign('Ed25519', key, toBeSigned)`; back, the admission's text, or the core's
   refusal word (`BadText`). The component runs the makers again with a signer that answers each
   `ToBeSigned` it handed out with the signature given for it, and zeros to anything else.
   `Admission::new` opens every record under the core's strict verifier, so a wrong signature is
   refused there, in the core's words, and no text is written.

The two runs make the same records: no maker reads a clock or random bytes (the seed's `cti` is
the mesh nonce, a membership grant carries no time), and Ed25519 signs deterministically. What
crosses is public: two keys, the `ToBeSigned`, the signatures and the text, all of which the run
can read from the `enter` line today. Never the secret, the signing key (non-extractable) or a
passkey's PRF output.

**WebCrypto's signature and the strict verifier.** WebCrypto's Ed25519 is RFC 8032's pure
Ed25519, which has one signature for a key and a message, so the signature WebCrypto gives a
`ToBeSigned` is byte for byte the one `ed25519-dalek` gives the core's signer. The core verifies
with `verify_strict`, under a key that must be canonical and not of small order: an RFC 8032 key
(a clamped scalar times the base point) is of prime order, and an RFC 8032 signature has its `S`
reduced and its `R` of prime order, so every signature WebCrypto gives passes. Today's evidence:
the page's check holds Node's WebCrypto to `bramble-owner`'s admission vector byte for byte; a
browser's WebCrypto is held to it only end to end, by boxes whose grant sets take the page's
admissions in every check of the page (byte equality in Chromium follows from RFC 8032,
**assumed**, not compared).

**The page's vectors.** `test/owner.mjs` (in `pnpm test`, under Node) holds the page today to
`bramble-owner`'s vectors, staged by `xtask web`: the secret's text, the owner key, the mesh id and
mark, the signaller root and its text, the admission of the node of `02`×32 byte for byte, the text
read back, the passkey's owner secret, every refused text, random keys and the credentials' forms.
At slice 4 `bramble-owner`'s vectors are made again with the core's bytes (the mesh id, the mark
and `admission-text` new; the nonce, the keys, the texts and the root as they were), with two lines
more: each `ToBeSigned` and its signature, in hex. The check then holds the component's mesh and
mark, its `ToBeSigned`, WebCrypto's signature of each (the signer pinned), and the text assembled
to them, and a signature with one bit flipped refused in the core's word, no text written; the rest
as today. `test:meeting-box` is where the two holders of the key meet: a tab and a box entered by
`ctl enter` from one key, one mesh.

**A passkey, an imported key, a random key.** One path from the secret on: `fromPasskey` derives
the secret, `fromText` decodes it, and both call `Owner.of` as `random` does; the signing key, the
owner key and both calls follow from the secret alone. The seam has no branch by source.

**`ctl` on a box.** `brambled ctl <dir> enter` (and `cross`, `remove`) makes an admission through
the same functions of `bramble-owner`, its signer a `Sign` over the key it read from the owner's key
file, held in the tool's memory for the one command: one way of making an admission, two holders
of the key, the tab's non-extractable WebCrypto key in two calls and the key file in one.

**Not built on today's bytes.** The seam cannot come before slice 4 without work thrown away and
the access rule broken: version 2's makers take the secret (`GrantSet::root` and
`GrantSet::admission` sign inside), so a `ToBeSigned` of a version 2 grant is new Rust that writes
membership's bytes outside the core, a finding the ledger lacks, deleted at slice 4. Moving the
mesh alone (slice 2 as first proposed) would leave the seed, the add and the text in TypeScript,
and its "same mesh mark" holds only until slice 4 changes the mark. So the page's part is slice
4's (section 7). The component needs only slice 1's face and may be built first among slice 4's
commits; the page loads it from slice 4's release.

### Not chosen for the crossing

`brambled ctl <dir> enter <owner key file>` on every box, the way of decision 0064, which needs
nothing new: it asks for a console on each box (each machine, or each tab), keeps nothing of who
was a member, and a box joined by an invite must be entered like any other. It stays the way for a
claimed mesh and for a box that does not follow.

## 5. `claim`

Question 11 answered: claimed meshes are retired once W4 lands, and until then their members all
hold root authority. The move brings that forward, or must build a claimed mesh in the core.

| | Retire it now (recommended) | Give a claimed mesh a seed |
|---|---|---|
| what it is | every mesh rooted. A box with no mesh waits and says what to type; nothing makes an owner key on a box | a seed whose `cnf` is the first node's key, with the rule "every member holds root authority" in the core's resolution and evaluator |
| a new user with one box and no passkey | `brambled key new owner.key`, start the box, `brambled ctl <dir> enter owner.key`: what the public README and `first-five.sh` say today, one command more than `claim` | `claim` as today |
| `brambled`'s checks | the twelve test files that type `claim` (`apps`, `ctl`, `damage`, `lan`, `leave`, `lease`, `mesh`, `moved`, `one_key`, `restart`, `running_copy`, `way_out`) enter with a run's owner key, as six already do | unchanged |
| scenarios and the simulator | the ten scenario tests that claim (`scenarios/src/script.rs` maps `Claim` to `claim` unless rooted) and `lan`'s runs that are not rooted and the simulator's `form()` (43 call sites) enter or admit with the run's owner key; the simulator's pinned hash moves | unchanged |
| the page | nothing: it never claims (decision 0064); `claim` leaves `OWNER_COMMANDS` | nothing |
| the core | one seed form | a second seed form and a second root rule, with their laws, built to be deleted at W4 |

The variant the plan named, **an unclaimed box making an owner key of its own at first start**,
kept until the owner takes it, gives one box a working mesh with nothing typed. It is not chosen: it
puts the owner's whole power on a box's disk, which decision 0059 (section 6) refused because a
stolen box carries it away, and "takes it" needs a handing-over flow of its own.

How it could still wait: only by the claimed seed in the core (the right column), or by keeping
claimed meshes on today's membership beside the core (section 9, not chosen).

## 6. Removal and leaving, made real

What `spec/records.md` sections 6 and 7 state, on real boxes:

- **The owner removes a box**: `brambled ctl <dir> remove <node id> <owner key file>`. The tool asks
  the box for the records that bind that key and its heads (a console line `membership <node id>`),
  signs a taking back of them as the owner, on those heads, and types it (`records <text>`). The
  owner may remove any box: every chain starts at the owner.
- **A member removes what it admitted**: the console line `remove <node id>`; its node signs the
  taking back. The core refuses it in its words (`authority`) unless the member is on the chain
  above what it ends (a box it invited, or one that one invited).
- **What a removed box sees**: its core no longer counts it, at the first record set that holds the
  taking back. It says `removed record=<id> by=<owner|node id>`, with the words "this box's key was
  taken back; it can never be a member again; to use this machine, start it with a new directory
  and enter it". It stops beating, its links to members carry only the join exchange (the link
  admission rule today), its apps stop, and the other boxes cover its copies as for a box `down`
  (**assumed**: placement reads a box that is no member as gone, as it reads one `down`).
- **What the others see**: the box leaves the members at once (`members` from the core); gossip
  drops it from heartbeats and closes its links but channel 1. A box it admitted unseen falls with
  it (unseen falls); one it admitted that the taking back had seen stays.
- **The word of leaving** (decision 0063: the console's `leave`, every orderly stop) is unchanged:
  `down` sooner, the same key after.
- **Leaving for good**: `brambled ctl <dir> leave --for-good` (the console's `leave for-good`). The
  node signs a taking back of the records that bind its own key, sends it, and is then as a removed
  box. Its outstanding invites end with it. It is never sent on an orderly stop.

Two questions, with the owner since W2c (`PLAN.md`), now with an effect on real boxes (answered:
both fall, and the rule kept; "The owner's answers", at the end):

- **Two takers of one rank** (two boxes that each admitted the other unseen take each other back at
  once). `spec/` today: the lower record id wins, which a taker can search for. The other answer:
  both fall, and the owner, whose rank settles any tie, admits the honest one again. Recommended:
  both fall.
- **A box taken back by mistake**: nothing undoes a taking back; the box returns with a new key,
  admitted by the owner or by a remaining member's invite. The other answer: an owner admission that
  has the taking back in its past admits the key again (decision 0059 refused it: anyone holding the
  owner key could undo a removal). Recommended: keep the rule, and say it where the owner reads:
  keep the owner key, or one other member.

## 7. The order of work

Five slices, each merged on its own, one heavy run at a time, numbered as first proposed: the second
is folded into the fourth (section 4, "The page", says why).

| # | Slice | Done when | Checks | Ledger entries it deletes |
|---|---|---|---|---|
| 1 | **The core's face for the node's membership.** `Core::restore` (`Core::awaiting(owner key)` left to slice 4, being the crossing's alone); `Core::join` and the join's refusal codes; `membership(key)` (the records binding a key) and `heads()`; the invite and admission texts as the core's encodings; the reconciliation's cap at the message's bound less its two bytes | its laws (restore in any order is insert in order; texts round trip and refuse the rest) and vectors | `bramble-access` natively and under wasmtime | none |
| 2 | *Folded into slice 4.* It was the page's mesh from the release's Rust, on today's bytes; that is new Rust writing version 2's grants outside the core, and it leaves the seed, the add and the text in TypeScript | | | |
| 3 | **Gossip version 3 beside version 2** in `bramble-gossip`, and the simulator on it: the mirror of W2a and I25 retire, a removal acts (a new invariant: a removed node is no member anywhere once its taking back has spread, its links carry channel 1 only) | its vectors (the ten kinds) and laws; the sweep 0 failed; the pinned run re-pinned, native and 32-bit wasm the same | `bramble-gossip`, `bramble-sim` natively and under wasmtime; the pinned run; the sweep | none |
| 4 | **The node and `brambled` on version 3: the first change of the wire, the flag day.** The records keys and `gossip/held`; the crossing's reader; the console's `records`, `membership`, `old-members`, `remove`, `leave for-good`; `claim` retired; replicas started again when the mesh changes; `ctl enter`, `cross`, `remove`, `leave --for-good`; the harness's `enter_line` from the core; **the page**: the component of the core's makers, `bramble-owner`'s `mesh` and `admission` on them (its vectors made again), the core's mesh of an owner key, `owner.ts` writing no byte of membership (section 4, "The page") | every scenario twice per seed, identical; `test/owner.mjs` holding the page's mesh, its `ToBeSigned`, WebCrypto's signatures and the admission to the vectors, a wrong signature refused in the core's word; `brambled`'s checks with a new one: three boxes from a version 2 directory each, crossed by one `ctl cross`, a site and a note read across before and after, one removed and one leaving for good; the web checks | the whole list of `AGENTS.md`, "Checks", and the web checks; the release's `first-five.sh` and `app-loop.sh` | the node's 7, `bramble-owner`'s 2, the harness's 1 |
| 5 | **Retire the old**: version 2's machine leaves `bramble-gossip`; `bramble-membership` is deleted (`MeshId` and the node's types move to `bramble-keys`, **assumed** their home); the leaving word's and incarnation's checks move into the core's face (done in slice 3, `Core::said`: version 3 checks no signature itself) | the workspace builds without the crate; the ledger holds no `move` entry but the crossing reader's | the workspace's checks; the sweep; the web checks | `bramble-gossip`'s 24, `bramble-keys`' 5, the crate's 1 |
| 6 | **The docs**: `docs/protocol.md`'s "Membership" and "Gossip" from section 2 of this record; `docs/glossary.md`; `spec/records.md` section 10 (its assumption answered, section 4 here); `spec/moves.md`'s rows marked moved; the public README's first minutes, and its words on `claim`, without it | the export's scan; `cargo doc` | the export and `RUSTDOCFLAGS="-D warnings" cargo doc` | none |

Slices 1 and 3 change no byte any release sends: the node keeps linking version 2 until slice 4.
Slice 4 is one release for `brambled` and the page together. The crossing reader's ledger entry
goes in the release after slice 4.

**The web checks** are the page's: `pnpm test` (`test/owner.mjs` among them), `test:tabs`,
`test:passkey`, `test:meeting` on its own build and `test:meeting-box`, and the page's other
checks that start boxes (`test:signaller`, `test:images`), since every run's boxes enter by the
page's admissions. They run in the Linux guest only, with Node 24, pnpm and a Chromium; never on
the Windows host, never with npm.

## 8. What it costs and risks

**Size (an estimate).** Rewritten: `bramble-gossip`'s machine (about 2,500 lines today, its ten
vectors new); the node's `gossip.rs`, `lines.rs`, `admission_text.rs`, `invite_text.rs` (about 860
lines) and a crossing module; `brambled`'s `ctl.rs` (about 860 lines; four commands new or changed)
and its twelve claiming tests; the simulator's access mirror and `form()`; the scenarios' harness.
Touched for a type: the eleven manifests that name `bramble-membership` (`bramble-appnet`,
`bramble-apps`, `bramble-client`, `bramble-facts`, `bramble-state`, `bramble-store`, `karyon-wasi`,
`bramble-node`, `bramble-owner`, `brambled`, `scenarios`; and `spikes/git`'s two, which keep their own
rule). Deleted: `bramble-membership` (about 1,550 lines). Re-pinned: the simulator's pinned hash. The
scenarios on wasmnet compare two runs of a seed rather than a stored hash (**assumed** from
`AGENTS.md`), so they re-run rather than re-pin; every one must, since every one carries gossip's
bytes. The page (slice 4): `owner.ts` loses the seed's, the add's and the set's writing and the
mesh's hash (about 25 lines) for the component's two calls; the component new (**assumed** about
100 lines and an interface of three functions); `bramble-owner`'s `mesh` and `admission` on the
core's makers, its vectors made again; `test/owner.mjs`'s admission lines; the page's build and
`xtask web` staging one component more.

**On the page.**

- The page loads one component more before its first run, since its owner's mesh comes from it. A
  page that cannot load it says so and runs nothing, as one whose browser has no Ed25519 does.
- WebCrypto's signatures are held to the vectors byte for byte under Node only; in a browser only
  end to end, by boxes taking the page's admissions.
- Its checks run in the Linux guest only (never Node on the Windows host): slice 4's hand-back
  needs every web check there, one heavy run at a time, after the rest of the list.

**On the owner's own boxes.**

- Between a box's update and its crossing it serves nothing to members. With the recommended path
  that is one start and one sync; a box whose follower fails waits and says so, and is entered by
  hand.
- A box updated while the others are not is alone until they follow: a flag day per mesh, not per
  box. The page must change with the boxes.
- The app network's addresses change once; replicas start again.
- A box lost before the crossing is admitted again by `cross` unless left out, and then must be
  removed, which now works.

**A rollback** once a mesh has crossed: the previous release reads `gossip/stored`, left as it
was, so each box is back in the old mesh with the old members, with every object and map entry
written since (neither is bound to the mesh). Lost by a rollback: every removal and leaving for
good made since (the old membership cannot hold one), and every box entered fresh since (its key
is in no old grant set). After slice 5, a rollback is to a release that still holds version 2: the
published one before the flag day ("Retiring the old", below).

## 9. Not chosen

- **Two memberships side by side in the node**, the grant set kept and mirrored into records as
  the simulator did in W2a. It would keep today's bytes and mesh ids, and decide membership twice:
  a removal stated in the core could not act in the grant set, which is the state this record
  ends. It is the second copy the access rule calls a defect.
- **A wire version that speaks both**, a node of version 3 answering version 2 peers in their
  bytes. It would spare a flag day, and it needs the old decoder and the old resolution in the node
  for as long as any old mesh lives, two resolutions of one mesh's membership while it is mixed,
  and laws for the mix: the second codec question 24 answered against, for meshes that exist only
  as previews.
- **A transitional root for W3 without the move**: the store's path handed today's owner key
  (`GrantSet::owner()`) as a local grant of a core, so that W3 (the store and apply on the hook)
  builds before the owner's word. It would let W3 and W4 start now. It is a credential read outside
  the core and handed in as a fact (the defect the rule names), built to be thrown away at the
  move, and it holds no removal. Worth building only if the move waits for months; this record
  proposes that it does not.

## What building the node showed (slice 4a)

The node on version 3 holds the core of its mesh, keeps the records under `access/r/` and its blob
under `gossip/held` as section 3 says (gossip's keys are whole: it has no prefix of its own), and
writes no `gossip/stored`. Where the building differs from sections 2 to 6, this is what holds:

- **A machine is handed the core of its own mesh.** Version 3 counts its own membership by the
  core it is handed at each call, so a member handed a core made for another mesh's `enter` or
  `join` counts itself none, and takes the other mesh up. The node makes a fresh core for `enter`
  and `join` only while it is no member; a member's machine, handed its own core, refuses the other
  mesh (`a member of another mesh`) and keeps nothing of it. The simulator's glue makes a fresh
  core by the mesh alone; its scripts never type another mesh to a member, so no run changes. The
  machine cannot check this itself while the core's face names no mesh: carried to slice 4c, for
  the machine or the glue. (Done in slice 4b: `Core::mesh`, and the machine's own check.)
- **The faces gained**, none of them a decision: the core's `Records`
  (`BRAMBLE-RECORDS:`, the mesh id and records, `spec/records.md`, section 8), the text of
  `records <text>`; `Core::owner_key`, the seed's owner key, which the store's path checks the
  owner's signed requests by until rung W3; version 3's `key_of`, the node key from `gossip/held`,
  so that the core is made before the machine boots; and `Core::new` takes `Box<dyn Sign + Send>`,
  since the node's host moves between tasks.
- **`remove` and `leave for-good`** make their taking back on the box and take the one path of a
  record made there (inserted, kept, then the machine called, which pushes it). A taking back the
  core does not admit (the owner's grant, by a node) is refused at insert in its line and word, and
  nothing is kept or sent. One it admits is answered with its `record` and `member=yes|no`, as the
  core counts the key after. (Wrong as first written, "a taking back by a box that issued nothing
  on the key's chain is held and ends nothing": section 6's rule 4 refuses it at admission, see
  slice 4b.)
- **`removed`** says `removed mesh=<id> words=<the words above>`. `record=` and `by=` need a
  question the face does not have (which taking back ended this node's key, and by whom): open,
  for slice 4c. (Done in slice 4b: `Core::ended`.)
- **`digest`** says `records=<n>`, how many records the box holds, in place of `grants=`.

## What building `brambled` showed (slice 4b)

`brambled ctl enter` types the core's admission (`bramble_owner::admission`, the seed of the owner
key and its nonce and the owner's membership grant, by the core's makers); `ctl <dir> remove
<node id> <key file>` asks the box `membership <node id>`, signs the taking back off the box and
types it as `records`; `ctl <dir> remove <node id>` without a key file is the box's console's
`remove`, the box's own act; `ctl <dir> leave --for-good`. `claim` is gone from `brambled`: a new
box says `host new-box` and what its owner types (`key new`, then `ctl enter`), as the release's
first five minutes do. The first removal outside the simulator is `brambled`'s check
`tests/remove.rs`, on three boxes with app spaces on the loopback address. What it showed:

- **Removal does not wait for health.** The owner's removal of a box that ran a replica of Pages
  and held copies: the removed box said `removed` with the record and `by=owner` within 54 ms of
  the tool's start (the tool's own start, ask and sign included), stopped its replica at once,
  refused puts and reads (`not a member`); the box that ran nothing started a replica in its place
  200 ms later, and both remaining boxes held every object 234 ms after the tool's start. The
  others take the removal as a change of membership, not of health: nothing waits for gossip's
  `down` (15 s) or the reconciler's stand-in interval. The simulator's scenarios removed boxes
  but never measured this.
- **An admission made again is the same record.** Ed25519 signs deterministically, so the owner's
  tool typing `ctl enter` again to a removed box made, byte for byte, the admission the box
  already held: the insert had nothing to say, and the machine refused with no word of the
  core's. `Core::entered(key)` now says why a key is no member (`ended-key`, else `not-a-member`;
  `access enter no key=<16> reason=<word>`), and version 3's `enter` adds that line last. The
  simulator's scripts never entered a removed box again.
- **The admitter is the member that took the join**, not the issuer of the invite: a joiner hands
  the invite to whichever member answers first, and that member signs its membership grant. So
  the inviter can take the box back only when it is above that member on its chain, though the
  box falls with the inviter (`deps`, section 7). The check had box 3 join through box 2 on box
  1's invite, and box 2's `remove` of it was taken. `brambled --help` says it; whether the
  invite's issuer should count for rule 4 too is the owner's question (below).
- **A taking back off the chain was already refused.** Slice 4a's note that one is held and ends
  nothing was wrong: section 6's rule 4 refuses it at admission (`authority`, a test of the core's
  now). The one taking back admitted that ends nothing is the concurrent case (its footing ended
  by one its past does not hold), which its past cannot decide. Still admitted: a member's taking
  back, made again, of what it issued and is ended already; each is a new record that changes
  nothing. Its past could refuse it, but the earlier one may fall later, and then the second is
  what ends the record. Left; said here.
- **The removed box's line names the record and its issuer** (`Core::ended`: every applied taking
  back that took a record binding the key, ascending; for a tie, both), at once and at every
  start. A box whose admission fell with its admitter, its own key not ended, is told so in other
  words and may be admitted again.
- **A core of another mesh** is refused by version 3 itself (`Core::mesh`), so the simulator's glue
  (which keeps a mesh of its own beside each core) is right by the machine's check, unchanged.
- Not checked yet: what the removed box keeps at rest (its copies and its map, on its disk, until
  its directory is removed) and whether it keeps links to the members. It holds no admission any
  member accepts; its links carry nothing but gossip's refusals. Both are for the owner's word on
  what a removed box must erase.

**What changing the admitter would touch**, if the owner answers that the invite's issuer counts
too (the coordinator's recommendation): the grant already carries the invite it rests on, whole,
so no byte changes. Rule 4 for a taking back (`set.rs`, the taking back's arm; `spec/records.md`,
section 6) gains a branch: for a membership grant by a node under an invite, the invite's issuer,
or a principal on its chain, may end it, the record found pushed to the taking back's `deps` as a
chain record is (section 7's `deps(r)` says so). Rank is unchanged: it is the taker's own chain.
A test in `bramble-access` (the inviter takes back a box another member admitted; a member of
neither chain still refused), a mutation for the table (`InviterNotAbove`, the rule before) and
an attack scenario in the simulator (the inviter and the admitting member each taking back the
other's box concurrently), M3's comparison unchanged.

## What building the crossing showed (slice 4c)

The core's face grew by two items (`spec/hook.md`):
- `Core::awaiting(owner, nonce, signer, addresses, start)`, a core of the mesh of that seed;
- `hook::seed_mesh(owner, nonce)`, the seed's record id computed without a signature.

`bramble_owner::mesh_of` gives the mesh from the public key alone. Their laws: the mesh is the id
of the seed every signer of the key makes; another owner's seed is refused; a core that never hears
counts nobody and says `not-a-member`; and the crossing's records give the same members and digest
in any order of arrival.

The crossing's reader is `bramble_gossip::crossing::Crossing`. The node gained the lines
`crossing-awaiting`, `crossing-claimed`, `crossing-left-out` and `crossed`, and the console line
`old-members`. `brambled` gained `ctl cross` and the owner's words after each line (`host crossing
…`, `host crossed`).

The fixture is four boxes as `brambled` built from `main` at 570819b wrote them (`tests/cross/v2`,
394 KiB). It holds two boxes entered by `ctl enter` and two joined by invites, two map values, two
objects, Pages with two replicas, and a secret and a lease on box 1. Its owner is `bramble-owner`'s
vectors' made-up secret, `0e`×32, not the other checks' `0f`×32: the fixture is exported, boxes 1
and 2 hold the signaller root `ctl enter` wrote from the key, and the export's scan lets through
the root of that published made-up key alone. What it showed, on this host, over the loopback
address (two runs):

- **One command, every box within 400 ms.** `ctl cross` at box 2 took 54 ms in one run and 365 ms
  in another, the tool's own start included. All four boxes said `crossed` within 90 ms and 365 ms
  of it.
  - Every object, read on every box, had the hash and size it had.
  - Both map values were the same on every box.
  - Pages' replicas were ready on two boxes 466 ms and 787 ms after the command.
  - After the crossing, box 1's secret went on a post through its node's rule, and a token asked
    with its lease's key went on another (`cross_used.rs`). Only the lease's token URL was set
    again, for the responder's new port.
- **What changed, printed by the check.**
  - The mesh id, from `9294e91b` to the key's `3dcdb156`.
  - Each box's app-network subnet: version 2's `fd03:8118:98a5::/48` became `fd5f:87a9:abc7::/48`.
    The transit address did not change.
  - The map's digest. Its count stayed at 15: each box's facts and each replica's endpoint were
    written again, under new versions, the endpoints at their new addresses.
  - Nothing else: node keys, objects, values, the secret and the lease are as they were.
  - The signaller root is the owner key's, so the same key gives the same root: `ctl cross` writes
    none, the file `ctl enter` wrote on boxes 1 and 2 is byte for byte as it was, and boxes 3 and 4,
    joined by invites, still have none. The check prints a line for each.
- **Replicas need no restart of their own at the crossing.** Every box is restarted to be updated.
  It boots a member of nothing, so its app host starts nothing, and it starts its replicas once
  crossed, as a box that joins does. Section 7's "replicas started again when the mesh changes" is
  not needed for the crossing and was not built. A running member that changes mesh without a
  restart (`enter` of another mesh's admission) would still need it.
- **The order of a following box's writes**, and why each prefix is one it crosses from:
  1. `gossip/held`, alone: the boot's first write, flushed before the boot's first line. Before
     it, the box boots from the old blob as if it never had, and it has sent nothing.
  2. Then the records of each message it is given, one write per message.

  A part of the records is read back by the core in any order, and the rest comes by gossip. The
  node's test starts a box from each prefix (none; `gossip/held` alone; `gossip/held` with each one
  record) and each crosses. `brambled`'s check stops a box hard right after its first write and
  starts it after the crossing, and it crosses. The box where the owner types the crossing writes
  every record typed in one write, before it sends any. The old blob is never written or removed.
- **Records typed together are inserted together.** At first `records` inserted each record and
  called the machine after each, so peers were pushed the seed and the grants one at a time. A box
  that held the seed and another's grant, but not yet its own, said it was left out for a moment.
  `records` now inserts everything typed, then calls the machine once.
- **A box cannot tell at a start that it was left out.** What it holds may be a part of what it is
  given, cut off by power between two writes. So at a start it says it awaits, and it says
  `crossing-left-out` only once it is in step with a member that does not count it.
- **`old-members` has no "last seen"** and the tool compares no key (section 4's steps, corrected
  above).
- **The ledger did not grow.** The reader reads the old rule only through what the ledger already
  lists, `Stored::decode` and the old crate's resolution (`GrantSet::owner`, `GrantSet::resolve`),
  called on the decoded blob without naming the old types. The token scan therefore finds nothing
  new. A reviewer should know the calls are there, and slice 5 gives the reader its own entry when
  those items go.
- **The signaller root is not written by `ctl cross`.** Boxes keep the one version 2's `ctl enter`
  wrote. In the fixture, the two boxes that joined by invite have none, as before the crossing.
- **Rollback was not run.** The previous release should boot from `gossip/stored`, which is left
  as it was, beside keys it does not read. No check starts a crossed directory with `main`'s
  `brambled`.

**Why 4c's check missed the boxes found on the LAN (slice 4e).** `cross.rs` started every box with
every other's address (`--peer` and `--dial`), which links boxes whatever they say of their mesh.
The release's first minutes give no address: boxes find each other only on the LAN, and a node
dials a box it hears only with a reason (decision 0054). An awaiting box is in no mesh, so it
dialed nobody, and the crossed box does not dial boxes that say they are in none: on the upgrade
from v0.1.0-preview.3 only the box typed at crossed. A box awaiting its crossing now dials the boxes
that say they are of the mesh it awaits, as a box joining with an invite dials those of the
invite's mesh (`lan.rs`; the mesh is the one its core was made of, and who is a member stays the
core's). `cross.rs` checks it as the release starts boxes:
`boxes_found_only_on_the_lan_cross_by_one_command`.

**What a tab needs of the core for its crossing (slice 4d).** A tab keeps no membership on its
disk (`bramble.key-source` only), so it has nothing to cross. It loads into the key's new mesh, a
function of the owner key. It needs the component of "The page" above, with three calls:
- `mesh(owner key)`: `bramble_owner::mesh_of`, whose core item is `hook::seed_mesh` with the mesh
  nonce.
- `to-sign(owner key, node id)`: the mesh id and the two `ToBeSigned`, from `hook::seed` and
  `Issuer::owner(mesh, signer).membership(node, None, &[seed id])`, run with a signer that writes
  down what it is asked to sign and answers zeros.
- `admission(owner key, node id, two signatures)`: the same makers run with a signer that answers
  each `ToBeSigned` with its signature, then `Admission::new`. Its refusal word is the core's
  (`BadText`).

`Core::awaiting` is not the tab's: a tab never awaits. If a tab is to cross version 2 boxes as the
owner's tool does (a box that awaits and a tab of version 3 do link), the two calls take a list:
`to-sign(owner key, node ids)` gives back the seed's `ToBeSigned` and one per grant, and
`records(owner key, node ids, signatures)` gives back the `Records` text that `ctl cross` types.
That is the owner's choice for 4d; the box's crossing does not need it.

**What the release needs (slice 4e).** The release notes give the owner's steps (section 4): update
the boxes, type one `ctl cross`, and for a claimed mesh, `key new` and `ctl enter` on each box.
`first-five.sh` and `app-loop.sh` already enter their boxes by `ctl enter`; neither was run on this
branch. A crossing from the previous
release's archive could reuse `cross.rs`'s fixture form: directories made once by that release,
checked in, started by the new one.

## What building the page showed (slice 4d)

**The component.** `components/bramble-admission`, interface `bramble:admission/owner`, three
calls as above; the record `to-sign` gives back is named `signing`, as WIT will not have a type
and a function of one name. Its refusals are words: `length` and `bad-key` (the bytes given are no
key), `owner-as-node`, and the core's `BadText` words (`record` for a wrong signature).
- **It imports nothing, by its build.** A component built for `wasm32-wasip2` imports
  `wasi:cli`'s interfaces as soon as `std` is linked, and the workspace's one `wasm32-wasip2` build
  compiles `getrandom`, `rand_core`, `subtle` and `serde` with `std` for the other components. So a
  manifest saying `imports = "none"` under `[package.metadata.component]` has `xtask build` build
  that crate in a cargo run of its own for `wasm32-unknown-unknown`, where `std` imports nothing,
  make it a component with `wasm-tools component new`, and refuse it if `wasm-tools component wit`
  lists one `import`. Its test reads its WIT: one export, three functions, parameters the owner
  key, the node, two signatures, no `import`.
- **1.5 MB** (`bramble-admission.wasm`, 1,499,869 bytes, its core 1.34 MB): the core's makers,
  CBOR, COSE and Ed25519's verifier. Not shrunk: the page loads it once, at its start.
- **The core's seed maker named its mesh by verifying its own signature.** `make::seed` opened
  the bytes it had just signed to read their id; a signer that answers zeros got no mesh, so
  `to-sign` had nothing to make the grant's parent of. It now takes the id from `seed_mesh`, which
  covers no signature (decision 0081's slice 4c), and `bramble-owner` takes the grant's parent as
  the mesh id. The records made are byte for byte as before: the vectors' admission text did not
  change, and `bramble-owner`'s `derived.txt` gained only `seed-to-sign`, `seed-signature`,
  `grant-to-sign` and `grant-signature`.
- **One path in Rust.** `bramble_owner::admission` (the secret's, `ctl`'s) now runs the same
  makers as `to_sign` and `admission_signed`, its signer the secret's. A law holds that the two
  calls with signatures made elsewhere give the secret's admission, byte for byte; another that a
  bit flipped in either signature is refused `record`.

**The page.** `web/src/owner.ts` writes no byte of membership: the table's last five rows are the
component's. The page compiles the component's core modules with the run's at load, instantiates
it on its main thread with nothing imported (`useAdmission`), and asks it the mesh when an `Owner`
is made and `to-sign` and `admission` for each box that asks to enter; WebCrypto signs the two
`ToBeSigned` with the non-extractable key between them. A refusal arrives as jco's error with the
word as its payload and is thrown as `AdmissionRefused`. The machine room lists the component with
its SHA-256 among the page's files (`test/run.mjs` holds it to the staged bytes). `test/owner.mjs`
loads it from the build as the page does and holds, under Node, the mesh and the two `ToBeSigned`
to the vectors, WebCrypto's signatures to `seed-signature` and `grant-signature`, the admission to
`admission-text`, and a flipped bit of each signature to `record`.

**`claim` in the page.** 4a took it out of the owner's commands; the reader still read it to name
the box that founded. It names now only the box the tab's key entered; a tab whose boxes join
another tab's says that they joined by invites.

**A box or tab of version 2.** Before this slice a tab said nothing, by its code: the reader
skipped the node's `gossip-older` line, the boxes linked and never became one mesh, and the dialog's line counted the
link. The reader now keeps the peers it names (at most 16), and the dialog's line, in both its
forms (the meeting device's and the door's), ends with one sentence: "A box or tab of this key runs
an older release (membership version 2): it cannot join this mesh until it is updated." Nothing on
the main page changes. `test:meeting-box` gains a step for it, run when it is given a `brambled`
and components of 570819b (`BRAMBLED_V2`, `BRAMBLE_COMPONENTS_V2`): a tab at a phone's width keeps
the door, a version 2 box entered with the tab's downloaded key links, the tab hears it speak
version 2 and counts it no member, the dialog says so; a screenshot, `web/shots/phone-5-older.png`.

**A tab keeps nothing across loads** but its key source (`bramble.key-source`), as 4c found; no
tab has anything to cross.

**The crossing's checks on Linux.** 4c ran `cross.rs` and `cross_used.rs` on Windows only. In the
Linux guest every box of them refused to start: a checkout gives the fixture's secret and lease
git's mode, `644`, and a box refuses a secret others can read. The fixture's copy now makes them
`600` (their folders `700`), as the box that wrote them had them. `cross.rs` also looks, after
`ctl cross`, for the key in every line a box or the tool printed, every file of the run but its
own and every box's command line and environment (on Linux, `/proc`), as `remove.rs` does after
`ctl remove`.

## What the release showed (slice 4e)

**The upgrade from what is released.** `crates/brambled/release/upgrade.sh` puts three boxes of
v0.1.0-preview.3 (the published archive, checked against its `.sha256`) through this release, as
the owner will: the old release's first five minutes, a value and an object put, each box stopped,
the new release started on the same directories. Rooted (the README's form): each box says it
awaits, one `ctl <dir> cross owner.key` at box 2, every box says `host crossed` within about a
second, and the value and the object are read back on each, under a new mesh id. Claimed: each box
says its mesh was claimed and does not cross by itself; `key new` and `ctl enter` on each make one
new mesh, the value and the object kept. Both pass on Linux (in a guest) and the rooted form on
Windows. What the owner reads is in `crates/brambled/release/UPGRADING.md`, which every archive now
carries beside its README.

**What it found.** Only the box typed at crossed: boxes found only on the LAN did not reach the
crossed box (4c's section, "Why 4c's check missed the boxes found on the LAN"). Fixed in the node's
LAN dialing; `cross.rs` checks it as the release starts boxes.

**Rolling back.** Once, asserting nothing: the old release started on the directories of three
crossed boxes answers `id` with the old mesh, the value and the object as they were. The old
release reads `gossip/stored`, which the crossing never writes or removes, and ignores the new keys
beside it. No rule says what a box that rolled back owes the boxes that did not, and a rolled-back box
beside a crossed one was not tried.

**A box that awaits and is stopped.** The host's orderly stop types `leave` (decision 0063); a box
that is no member answers `reply command=leave refused=not a member of the mesh` after `host
leaving`, and exits 500 ms later as any box does. A box never entered says the same. It is a line
of the box's own output, not the owner's tool's; it was left as it is.

**`test:meeting-box`'s version 2 step in the public CI.** Not added. The CI runs `pnpm test` alone;
`test:meeting-box` needs `brambled`, the components' build, the relay and a Chromium, a job of its
own and not a few lines. Its version 2 inputs are at hand: a published archive of v0.1.0-preview.3
unpacked holds `brambled` and `components/`, which are `BRAMBLED_V2` and `BRAMBLE_COMPONENTS_V2`
(tried in this slice's last run: box V of v0.1.0-preview.3 links, is heard speaking version 2,
counted no member, and the tab's dialog says so).

**The other checks nobody had run on this branch** (slice 4e, on the Windows host): the spikes'
scenario checks `app_script` (4), `git` (2), `deploy` (`build_and`) and `agent` (8), the host loops
`script-loop.sh` and `agent-rehearse.sh` (its default form) on this release's `.zip`, and
`spikes/webrtc`'s `boxes`: all pass, none needed a change. `prompt` was not run: its image's parts
(about 430 MB) are not on this machine. `spikes/host` stays parked.

**The version.** Nothing names a version that must move with the wire: `brambled --version` is the
tag given at packing; gossip's version byte (`v3/message.rs`, 3) is the wire's. `docs/protocol.md`'s
"Gossip" still describes version 2's wire, now said at its head, until slice 5 replaces it.

## An invite's issuer takes back what its invite brought in (slice 4f)

The owner's answer of 2026-12-15 to slice 4b's question: the member whose invite a box joined on
may take that box back, as the member that answered its join and signed its membership grant may.
`spec/records.md`, section 6, rule 4 ("Its invite"), and `spec/model.md`, section 6, "Who", say it.

- **The rule.** Of a membership grant a node made under an invite, the invite's issuer is above it,
  and so is the issuer of a record on the chain of the inviter's membership grant that the grant
  relied on (its admission put that grant among its `deps`). The record found goes into the
  taking back's `deps` with its own chain, as a record found on the grant's own chain does: the
  inviter's membership grant when the taker is the inviter, else the record on its chain the taker
  issued (`set.rs`, `above_by_invite`). Rank is the taker's own, unchanged. The inviter is above the
  box and nothing the box admits in turn: a chain stays a line of admitters, and the invite adds
  one branch at the grant it is in.
- **No byte changes.** The grant carries its invite whole; the golden vectors pass untouched.
- **A tie adds no rule.** An inviter's taking back stands on its own membership grant, as an
  admitter's does, so step 1 of section 7 judges it as it judges any: the lower rank first, of one
  rank both fall. Where an inviter and an admitter each end the key the other signs with (each
  admitted twice, the other's first admission unseen), both are applied and both fall
  (`an_inviter_and_an_admitter_of_one_rank_take_each_other_back`). Where each only removes the box
  the other admitted on its invite, neither stands on what the other ends: both removals stand,
  both takers stay (the simulator's `inviters-take-back`).
- **A tied taking back is set apart whole** (mended 2026-12-23; the rule unchanged). The kept
  resolution judged a taking back again without those tied with it only where it had said no with
  them, taking a yes with them for a yes without. It is not: a tied one may be the only one that saw
  a box ("seen stays") whose inviter another took back, and then the lower record id decided again
  whether that box's own taking back was applied. The law above drew the case
  (`takings_back_by_inviters_in_every_order`); `a_tied_taking_back_props_up_nothing` states it. Now
  it judges apart wherever one is tied and anything under the footing was ever taken.
- **What checks it.** In `bramble-access`: the inviter takes back a box another member admitted, a
  member of neither chain is still refused `authority`, the admitter still may, one above the
  inviter may, the tie above, and a law: drawn sets of nodes, admissions and takings back by any
  node (inviters' among them) give one set, digest and resolution in every order of arrival, the
  kept resolution the whole resolve's. The test-only mutation `InviterNotAbove` is the rule
  before; the simulator's scenario `inviters-take-back` (box 1 invites box 4, which box 2 admits;
  box 2 invites box 3, which box 1 admits; across a cut each inviter takes back its invitee) catches
  it at I35, each taker's own core refusing its taking back. M3's comparison gains that row; the
  eleven before are unchanged. The simulator's run now knows each joined box's inviter
  (`Made::Membership`'s `invited`), `TakeBackOwn` takes back what a member issued or invited, and
  I33 counts a grant fallen with its inviter as the core does.
- **`brambled`.** `ctl remove <node id>` without a key file removes a box the box admitted or
  invited, or one admitted or invited by a box it admitted, and so on down (`--help`). The member
  case of `tests/remove.rs` is turned round: box 3 joins on box 2's invite while box 2 is stopped,
  so box 1 admits it; box 3's `remove` of box 2 is refused `authority`, box 2's of box 3 is taken
  and the removed box names box 2. `UPGRADING.md` changes no word: a crossed mesh's boxes are all
  the owner's admissions.
- **Not chosen.** Only the signer, the rule before: the member that answers a join is whichever
  answers first, which neither the owner nor the inviter chooses, so the box that vouched for a
  newcomer could not take it back. The inviter above what its invitee admits in turn: a second
  kind of chain, for no case the owner named.
- **The sweep.** With the 75th scenario every seed's scenario moved, and one of 10,000 failed:
  `unplugged-box-line` seed 7882, I1 at 2.5 s, the same on the commit before this slice, a timing
  of gossip's reconciliation on a line, not of taking back (PLAN's parking lot, "A
  reconciliation's end stamped with a digest it never compared"). Not mended here.

## Retiring the old (slices 5 and 6)

What was built, in one branch:

- **The crossing's reader parses the blob itself.** `bramble_gossip::crossing` reads version 2's
  `gossip/stored` with no old crate under it: every version, length, kind and order of
  `docs/protocol.md`'s "The old release's stored blob", and no byte after the last; a damaged file
  is refused, never a panic (laws over the vectors damaged, cut and drawn at random). It checks no
  signature and resolves nothing, and needs neither: the blob is the box's own, beside its own
  secret key, and version 2 kept in it only grants it had checked, each admissible on its past and
  none taking anyone back (a remove was refused), so every admission in it counted. The members
  are then a claimed seed's issuer and the subjects of the adds and owner adds, the owner key a
  rooted seed's issuer, the old mesh the seed's id (SHA-256 under the grant id's domain;
  `bramble-gossip` gained the workspace's `sha2` for it). That this equals version 2's resolution
  was shown before the old crate went, by a test not kept: 3,000 drawn sets of the old crate's own
  making (claimed and rooted, owner adds, adds whose invites reuse a token, two copies diverged and
  merged), each read by both and found the same. Its vectors are blobs version 2 wrote, since
  nothing writes one any more: the published release's four boxes (from `brambled`'s
  `tests/cross/v2/`), a claimed mesh with a node admitted by invite (version 2's golden
  `stored.hex`), and a node that held only an invite; their readings, in `expected.txt`, were
  written by the old crate's own decode and resolution. What the reader yields still decides
  nothing: the owner key goes to the core (`Core::awaiting`), the members to the owner's tool,
  which signs them or leaves them out.
- **The ledger needed no entry for it.** Section 4 foresaw one when the old items went; the reader
  names no item and no mark of the old rule, reads no signature and resolves nothing, so the scan
  finds nothing in it, and it is the adapter section 4 says it is. Every line of rung `move` went:
  gossip's version 2 (24), `bramble-keys`' checks (5) and the old crate (1), and the rung with them;
  check 1 keeps `bramble-out-rules` as its one old crate, and check 4 no longer watches the old
  grant set's items by a crate that cannot be in the graph (`spec/enforcement.md`, section 7).
- **Version 2's machine left `bramble-gossip`**, with its messages, its stored blob, its tests and
  vectors. `Config`, `Health`, `Time`, the codec and the beat and statement stayed, and version 3
  became the crate's root (`bramble_gossip::Node`), its wire version still the byte `3`, the crate
  docs written for one machine. No byte of version 3 changed: the pinned run's trace hash is the
  same (`3b79483d…`).
- **The simulator's box of version 2** is a stand-in: it says version 2's hello on each link and
  drops what it hears; I39 holds as before (`a-box-of-version-2`).
- **`bramble-membership` is deleted.** Every part takes `NodeId`, `SecretKey`, `OwnerKey` and
  `OwnerSecret` from `bramble-keys`, as `spikes/git`'s server and signing tool do. The mesh id's
  home, **assumed** `bramble-keys` in section 7, is the core's `hook::MeshId`, which the node
  already held, so the node has one type where it had two; the app network, which must not depend
  on the core (check 1), takes the id's 32 bytes. `bramble-keys` lost what only version 2 used
  (the grant's and the invite's signatures and checks) and its checks of a word of leaving and a
  signed incarnation: `Core::said` checks those itself, as it checks a link proof and an owner's
  request, under the same domains. The keys crate makes signatures and checks only a link proof
  and an owner's request; every domain's bytes are unchanged, still beginning `bramble-membership`.
- **Slice 6, the docs**: `docs/protocol.md`'s old release cut to the blob the reader parses;
  the glossary's old words naming the reader; `spec/moves.md`, `spec/enforcement.md`,
  `spec/records.md` and `spec/model.md` pointing where things are; the READMEs, `AGENTS.md`,
  `public/AGENTS.md` and the public CI without the crate (the CI's wasm list gaining
  `bramble-keys`, which it lacked); one line in decisions 0002 and 0003, which built the crate.

**The rollback**, since slice 5: this tree holds no version 2, so a rollback is to the published
release before the flag day (`v0.1.0-preview.3`), which reads `gossip/stored` as each box left it;
no release since writes that key. What it loses is what section 8 says.

**What stays for the release after**, and goes with it: the reader (`bramble_gossip::crossing`,
its vectors, `docs/protocol.md`'s "The old release's stored blob" and gossip's `sha2`); `ctl cross`
and its check (`tests/cross.rs`, `tests/cross/v2/`, `tests/cross_used.rs`); the console's
`old-members` and the crossing's lines; the `gossip-older` line and the simulator's stand-in with
I39; `upgrade.sh`; and `test:meeting-box`'s step with a box of version 2.

**Checked**, once, when whole: `cargo fmt`; `cargo clippy --workspace --all-targets`, and for
wasm the node, the client and `karyon-wasi`, whose manifests changed; the access rule's check;
the tests of `bramble-keys`, `bramble-gossip`, `bramble-access`, `bramble-owner` and
`bramble-sim` (241, none failed), the node's under wasmtime (168), gossip's and the keys' under
wasmtime, the pinned run as 32-bit wasm (its hash unmoved), `brambled`'s `cross` (4); rustdoc of
the workspace; the export's scan (clean); the sweep, 10,000 seeds over 75 scenarios, 0 failed.
`spikes/git` builds and lints on the keys crate. The workspace's suite is the merge's.

## What changed in `spec/` when it was accepted

- `spec/records.md` section 10: the crossing as section 4 states it, and its assumption that the
  site and apps are put again answered (they are kept). Done with the answers.
- `spec/README.md`, answer 11: claimed meshes retired with the move rather than after W4; and
  `spec/model.md`'s paragraph on a claimed mesh. Done with the answers, as are answer 22 and
  section 7 of `spec/records.md` (both fall) and `spec/model.md`'s words on a taking back made by
  mistake.
- `spec/moves.md`: the rows on membership, `bramble-membership` and `bramble-gossip` marked moved
  by slice, as each lands; `claim` gone (brought in line in this record's branch).
- `docs/protocol.md`'s "Membership" and "Gossip": section 2 here, as built (before slice 5); the old
  release cut to the blob the crossing reads (slice 6).

## The owner's answers

2026-12-15, to slice 4b's question whether the invite's issuer may take back the box its invite
brought in: yes, as recommended; built in slice 4f. And: a removed box keeps what it held on its disk,
as it is (`UPGRADING.md` says so; no code).

"ok, sounds good. go" (2026-12-14, evening), to the nine questions below, each as recommended:

1. The move is accepted: new bytes, gossip version 3, one flag day per mesh, five slices.
2. `claim` is retired with the move; no owner key is made on a box.
3. A mesh crosses by one `ctl cross` on one box, the rest following from their own old files;
   `ctl enter` per box stays for a claimed mesh and any box that does not follow.
4. `cross` admits every old member, with `--leave-out` for a box lost or stolen.
5. Two takers of one rank: both fall (`spec/records.md`, section 7; built in slice 3's first part,
   the test-only mutation `LowerIdWins` keeping the rule before).
6. A box taken back by mistake: nothing undoes a taking back; said where the owner reads
   (`spec/model.md`, section 6, "Taking back"): keep the owner key, or one other member.
7. `brambled` and the page change version in one release.
8. No transitional root: W3 follows the move.
9. The page's other copies of `bramble-owner`'s formats move into the page's component after the
   move, as a step of its own.

The questions as they were put:

1. Is the move as proposed accepted (new bytes, gossip version 3, one flag day per mesh, slices 1 to
   6)? Recommended: yes.
2. Is `claim` retired with the move, with no owner key made on a box? Recommended: yes.
3. Does a mesh cross by one `ctl cross` on one box, the rest following from their own old files?
   Recommended: yes, with `ctl enter` per box kept for a claimed mesh and any box that does not
   follow.
4. Does `cross` admit every old member, with `--leave-out` for a box lost or stolen? Recommended:
   yes.
5. Two takers of one rank: both fall, or the lower record id? Recommended: both fall.
6. A box taken back by mistake: keep "nothing undoes a taking back", said where the owner reads?
   Recommended: yes.
7. Do `brambled` and the page change version in one release? Recommended: yes.
8. Is the transitional root for W3 built? Recommended: no; W3 follows the move.
9. The page keeps a second writer of `bramble-owner`'s own formats after the move: the secret's
   text, the passkey's derivation, the signaller root and its text (section 4, "The page"). They
   are no membership and the move leaves them. Do they move into the page's component after it? The
   secret would then pass into that component's memory in the page's main thread for a call, never
   the run; today it is bytes in `owner.ts`'s closure for the same derivations. Recommended: yes,
   as a step of its own after the move.
