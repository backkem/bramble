# 0052. Who may write: the owner's key in the seed, a key per app, signed requests

Status: accepted and built for rung R6 ("The real-boxes ladder", `PLAN.md`), 2026-12-06. The
record was written with the owner's answers to the questions at the end still to come (its
assumptions are marked *(assumed; the owner's to confirm)*); the answers came on 2026-12-06 and,
with decision 0059, changed what was built, as the addendum at the end says.

**What is built, in brief** (added 2026-12-06, before the record was first published; the body
below is the record as written, its replaced passages marked where they stand):

- **The owner key roots the mesh.** It is the issuer of 0059's rooted seed and admits boxes by
  owner adds; a box enters with an admission (`enter`) that the owner's tool or page makes, and
  is never given the secret (0064). A mesh has an owner when it is rooted; a claimed mesh
  (`claim`) has none, and takes no write from the LAN. Replaced: this record's own seed (a first
  node's seed of kind `4` naming an owner), `claim owner=<key>`, "the owner key signs no grant and
  admits no box", and the page's playground owner key (addendum, section 1; 0059; 0064).
- **As written and built**: signed requests in Signature Version 4's shape (the owner's by
  Ed25519, an app's by HMAC), the 15-minute window, the replay memory and the refusal of
  signatures dated before a box started, a key per app from its box, unsigned reads from the LAN,
  desired state over HTTP the owner's only.
- **The rule** also gives an app's key, in the bucket `apps`, the keys that start with `<app>.`
  or `<app>-` (addendum, section 3), so the key of an app `a` reaches those of an app `a-b`.
- **Keys by hand**: the owner copies the key to the tool that needs it (addendum, section 2).

Builds on 0013 (the store over
HTTP, "Authentication: there is none"), 0016 and 0017 (the reconciler, the app host, "Who may
reach the store from the app network"), 0028 (the noticeboard), 0039 (the terminal's laptop),
0046 and 0047 (the store from an app place, apply kept the owner's). The bytes are in
`docs/protocol.md` ("Grant", "Store interface (HTTP)": "Who may ask", "Desired state").

## Context

Any device that reached a box's store interface could overwrite or delete every object of the
mesh (0013), and the terminal's laptop showed it: a stranger on the LAN deleted the board's
notes with `curl -X DELETE` (`PLAN.md`, parking lot). Inside a box, every replica reached all of
its box's store, every bucket (0017's reach rule is a rule of where, not of who). Desired state
had one way in, the owner's command line on a box; 0047 kept it so until "who may apply" had an
answer. R6 is that answer: the owner's credential, and a credential per app for its own bucket.

Three things bound the design. The owner is a person, not a box: the credential lives on the
owner's devices, and a stolen box must not carry it away. There is no central authority, and a
box must decide while cut off from every other box. And links are not private until R5, while
the LAN between a laptop and a box stays plain HTTP after R5 too (R5 is about the links between
boxes): whatever a request carries, a device on the LAN can read it.

## Decisions

### The owner key: an Ed25519 key on the owner's devices, named in the seed

*Replaced in part* (addendum, section 1; decision 0059): the seed below, of a first node naming
an owner, and `claim owner=<key>` were never merged; the owner key is the issuer of 0059's rooted
seed instead, and it does admit boxes. What this section says of where the key lives, of its
being part of the mesh id, and of every member checking it alone, holds.

The **owner key** is an Ed25519 key pair. Its secret half (`OwnerSecret`) is made on the owner's
device and stays on the owner's devices; one key, a copy on each of them, its loss accepted for
v0 *(assumed; the owner's to confirm: questions 1 to 3)*. Its public half (`OwnerKey`) is given
to the box at claim, `claim owner=<64 hex digits>`, and the box writes it into the **seed**: a
seed of kind `4` carries the nonce and then the owner key. So:

- the key is **part of the mesh id**: it cannot be swapped without founding another mesh, by a
  stolen box or by anyone;
- **every member holds it**, with the grant set it already keeps; a box that joins gets it with
  the seed, before anything else;
- a box **checks the owner's signature alone**, against its own copy, with no one to ask: cut
  off from every other box it decides as it would with all of them.

It sits beside the membership material, not inside it. Node keys are the boxes'; grants and
invites say which boxes are in. The owner key signs no grant and admits no box: today it signs
only requests to a box. It is where M3's proposal ("only an owner credential may remove, held
off the boxes and named in the seed") would start, so R7 builds on it instead of moving it.

A seed without an owner keeps kind `1` and its bytes (the golden vectors are unchanged): such a
mesh **has no owner**, and nothing writes through its boxes' interfaces from the LAN *(assumed;
question 6)*. The box's own console (stdin) is unchanged: whoever has a box's console has the box
(its key, its disks).

*Not chosen.* The key in the shared map: any member may write a shared key, and the later write
wins, so a stolen box could replace the owner. The key in each box's configuration: every box
told by hand, and a box that joins not told at all. A secret every box holds (HMAC, as Signature
Version 4 is): a stolen box would carry the owner's credential away. The box making the key at
claim and printing its secret: the secret would pass through a box. A bearer token: below.

### What a request carries: a signature over the request, in Signature Version 4's shape

A request is reduced to **Signature Version 4's canonical request** (method, path, query, the
signed fields, the body's SHA-256) and string to sign (algorithm, `x-amz-date`, scope, the
canonical request's hash), and signed. `bramble-access`, a new sans-IO crate, does both sides.

- **The owner** signs the string with the owner key, Ed25519, under the algorithm name
  `BRAMBLE1-ED25519`; the credential's id is the owner key in hex. A box takes it if the key is
  the one its seed names and the signature holds.
- **An app's key** signs as Signature Version 4 itself (`AWS4-HMAC-SHA256`), with a secret the
  box that issued the key also holds; an S3 client in an app signs as it always does. Checked
  against AWS's own published examples for S3, byte for byte.
- Every signature must cover **`host`, `x-amz-date` and `x-amz-content-sha256`**; a `PUT` must
  sign its body's hash (the interface already checks the body against it). A box takes a
  signature dated within **15 minutes** of its own wall clock (S3's window).
- A signature of a write, or of a change to desired state, is **taken once** by a box (below).

**What this costs against a device on the LAN.** It can read every request and its body (no
TLS). It cannot change one byte of what was signed, send it to another box (the `Host` is
signed), use it after 15 minutes, or make any other request; and since a box takes a write's
signature once, it cannot replay one the box has taken. A **bearer value** (a token in a
header) would give it the owner's power over everything, for as long as the token lives, from
one request seen: not chosen. **R5** changes nothing here (it hides the links between boxes, not
a laptop's HTTP to a box), and has nothing to undo; **TLS on the interface** (0013's item 4)
would hide the requests, and the signatures stay as they are under it.

One case the replay memory does not touch: a device that can **stand between** the owner's
device and the box (a compromised home router, a device that answers for the box's address) can
**hold a signed request back** and deliver it later, within the 15 minutes, and the owner sees a
failure (a timeout) for a request that is then carried out. The box has never seen the
signature, so it takes it; the replay memory changes nothing for this case. Only an answer bound
to the box (TLS, or a channel bound to the box's key as R5 does for links) would. It is left
there.

**What it costs the boxes and the owner's devices: clocks.** A box needs a wall clock within 15
minutes of the owner's device. The simulator's devices share one; a real box without a battery
clock and without NTP (offline at home) does not have one. That is R2's to answer for real boxes.

### A signature is taken once: the replay memory

Each box remembers the signatures of the writes and the desired-state requests it took
(`bramble_access::Seen`: the SHA-256 of the `Authorization` value, until the signature is 15
minutes old, when the box would refuse it anyway), and refuses one it took before (`403
AccessDenied`). Reads are not remembered: a read sent again changes nothing. Memory is bounded:
4,096 signatures at once, about 200 KB; past that the box refuses a new write (`503 SlowDown`)
rather than take it unremembered.

**After a restart** the memory is empty, so a box **refuses every signature dated at or before
the second it started**: whatever it took before the restart is dated before it. *Not chosen:*
keeping the memory in the state store (a write per request to the disk); refusing nothing (the
window open again for 15 minutes after every restart). What it costs: a request the owner's
device signed in the last moment before a box restarted, or in its first second, is refused and
must be signed again; and a device whose clock is behind the box's has its signatures refused
until its clock passes the box's start. In the simulator the memory is ordered collections and
the box's own clock: the same requests at the same times give the same answers.

The memory is per box, and needs to be no more: a signature names one box's address (`Host`,
signed), and a box takes a signed request only if its `Host` is one of the box's own addresses
(or a name, taken as it is), so no other box takes it at all. A request signed for a name that
several boxes answer to could be taken once by each: the owner's tools sign for an address.

### A key per app, from the box that runs the replica

When the app host starts a replica it makes a key for it: its id is the replica's name, its
secret 32 bytes from the box's random source, handed to the replica in its configuration beside
its facts (`app.bramble.access-key-id`, `app.bramble.secret-access-key`), and kept by the box
while the replica runs. The key names **the app's bucket, the bucket named as the app** (`board`
for the noticeboard `board`, `web` for Pages `web`), to read and write; nothing else *(assumed;
question 5)*. A replica reaches only its own box's interface (0017), so only the box that issued
a key ever checks it: no secret is in the map, none on another box. When the replica stops (the
app removed, its template changed, the box restarted) its key goes with it; its successor gets a
new one. The reconciler decides what runs, as before; it issues nothing.

*Not chosen.* Keys made by the reconciler and kept in the shared map (0013's sketch): every box,
and a stolen one, would hold every app's secret. Keys the owner signs for each app: the owner
would be needed at every start of a replica. A bucket named in the Deployment: B3's grants
("read, or read and add") are the place for buckets beyond the app's own.

**What breaks, and the smallest rule that would keep it.** The script spike's apps (0046, 0047,
`spikes/script`) read an **app place**, `apps/<app>-<commit>/` and the pointer
`apps/<app>.pointer`, in the bucket `apps`, and their replicas write records there
(`apps/<app>.loaded/…`, `.trying/…`, `.good`, `<app>-<commit>.failed`). The script host does not
sign at all yet, so today every store request of such a replica is refused (`403`), and once it
signs, every request outside the bucket named as the app still is. The smallest rule that keeps
0046's intent: an app's key also covers, **in the bucket `apps`, the keys that start with
`<app>-` or `<app>.`**: its own places, pointer and records, and no other app's. (*Built* after all: addendum, section 3.) Not built here:
it is a second prefix in `allows` and a few lines in the script host, and both belong to the
spike's promotion (S2, S9), with B3's grants beside it.

### Reads

- **From the LAN**, a request without a signature may read (`GET`, `HEAD`, a listing): what the
  terminal's laptop lists, it still lists *(assumed; question 4)*. A visitor's page view through
  the way in never reaches the store itself: the replica reads, with its key.
- **From the app network**, nothing is served unsigned: a replica reads its own bucket with its
  key, and no other bucket at all.

### Desired state over HTTP, the owner's only

`PUT /_apps/<name>` with the Deployment as its body, `DELETE /_apps/<name>`, `GET
/_apps/<name>` for its status: the store interface's way to `app-apply`, `app-delete` and
`app-status` (0047's option A; `_apps` is a first segment no bucket can have), taken only with
the owner's signature, and answered with the line the console would print. That keeps desired
state the owner's, as 0047 asked, and lets the owner apply from a device of their own.

### The rule

`bramble_access::allows`: the owner may do anything; an app's key reads and writes its own
bucket and nothing else; a request without a signature may read from the LAN and do nothing
else. (*Changed*: an app's key also covers its keys in the bucket `apps`; addendum, section 3.)

## What this does not cover

Named, not built: removing the owner or a key, and revoking anything (R7); several owners, or a
key per device of the owner's signed by the owner key (with R7); a browser's sign-in; buckets
that are private from the LAN, or public to the world (0013's item 3); TLS on the interface;
presigned URLs (refused, `501`); stock S3 tools for the owner (question 7); a stolen box, which
is still a member and can write the map directly (R7).

## The page

*Replaced* (addendum, section 1; decision 0064): there is no playground owner key. The page first
stayed a claimed mesh, and since 0064 every tab holds an owner key of its own and roots its mesh
in it. What follows is the record as written.

The playground (`web/`) claims its mesh naming the playground's owner key, the public half of a
key made from the bytes SHA-256(`bramble playground owner` `00`). The page never signs with it:
every owner's action there (`claim`, `invite`, `app-apply`, `front-set`) is typed on a box's
console, and a visitor's note goes through the way in to the noticeboard, whose replica signs
with its own key. The Terminal tab's sentence and its check changed: the laptop reads the
stores, and its delete is refused.

## Scenarios

At RNG seeds 1 and 2, twice per seed, with identical journals, captures and disks. Every run's
owner key is made from its RNG seed (`scenarios::owner`); every client device of a run holds it
(its first line), and every run claims its mesh naming it (*replaced*: every run that needs an owner roots its mesh in that key; addendum, section 1).

- *the laptop may not write and the owner may* (`terminal.rs`, `terminal-write`). The owner's
  device at home (`c0`) puts `board/hello`. The laptop at each place, with no key, types `curl -X
  DELETE` on it, `curl -X PUT` of its own, a `PUT` of a Deployment to `/_apps/board` and a
  `DELETE` of `/_apps/board`: all four `403 AccessDenied`; it still reads the object (`200`). The
  owner deletes it (`204`), applies the board's Deployment over HTTP (`200`, `applied=yes`) and
  reads its status (`200`, two replicas); the laptops then get `404` for the object.
- *its own bucket and no other* (`noticeboard.rs`, `noticeboard-bucket`). Beside `board`, a
  second noticeboard, `rogue`, is told to keep its board in the bucket `board`. Through `board` a
  note is added (`201`) and the board read (`200`, that note only). Through `rogue` neither
  (`503`), and every store exchange its replica reports is `403`.
- Every other scenario runs with replicas signing: Pages reads `web`, the noticeboard `board`.

Natively (`host/tests.rs`): unsigned `PUT` and `DELETE` from the LAN refused, a `GET` served; a
signature by another key (`InvalidAccessKeyId`), sixteen minutes off (`RequestTimeTooSkewed`),
for another box's address (`SignatureDoesNotMatch`); a mesh without an owner refusing a signed
write; a replica's key reading and writing its own bucket and nothing else, unsigned refused,
another replica's key unknown; the owner applying, reading the status and deleting over HTTP,
the same apply sent again refused, a Deployment whose name is not the path's refused.

`bramble-sim` (*replaced*: the simulator went back to claiming as before, and its hash to
`e5eb946e…`; addendum, section 1): the scripted owner claims with an owner key (from the run's random draws) and I2
holds every seed to it. The pinned run's trace hash moved (`e5eb946e…` to `78aae255…`): the seed's
bytes, so the mesh id and every grant id, changed, and one more draw is taken at the claim.

## Open questions for the owner

*Answered on 2026-12-06* (addendum): one owner key, which also roots the mesh (0059); keys by
hand for now (question 7); the other assumptions kept.

1. **Where the owner key lives, and what a new device of the owner's needs.** Assumed: one key,
   a copy on each of the owner's devices, shown once as text at claim to be kept offline; a key
   per device, signed by the owner key and revocable, with R7.
2. **Who makes it.** Assumed: the owner's device; the box only ever sees the public half.
3. **Losing it.** Nothing writes through the interfaces from a device until a new owner key can
   be named (R7's handover); a box's console still can. Assumed: accepted for v0.
4. **Unsigned reads from the LAN.** Assumed: open for now (the board is open to visitors on the
   LAN anyway); private buckets when an app needs one.
5. **An app's bucket is named as the app.** Assumed. The spikes' script apps need the second
   prefix above.
6. **A mesh claimed without an owner key** has no writes from the LAN at all. Assumed, over
   keeping such a mesh open as before.
7. **How the laptop's `curl` signs.** `curl` (`--aws-sigv4`), the AWS CLI and rclone sign only
   with HMAC, whose secret the checking box must hold, so they cannot sign as the owner. The
   spikes' `bramble-build` and `bramble-deploy` (0047) are `curl` on the laptop: their writes are
   now refused. Two ways, asked of the owner: a small signer of ours on the laptop holding the
   owner key; or a **device key** the owner key signs (an HMAC key id and secret, the secret in
   the shared map so every box can check it, revocable with R7), which a stolen box would carry
   away but which the owner can withdraw.

## Addendum (2026-12-06): on today's `main`, the owner key in a rooted seed, keys by hand

R6 was parked on 2026-12-05 because merging it refused the laptop's `curl` commands of three
spikes, and how those sign is a question of where the owner's key lives. The owner un-parked it on
2026-12-06 with two answers:

- **Keys other than the page's passkey are handled by hand, for now.** Whoever holds the owner key
  gives a copy to the tool that needs it. Keys narrower than the owner's, issued inside the mesh
  for other devices and tools, are an idea for later (`PLAN.md`, parking lot, "Keys, in one
  sitting"), not designed here.
- **Decision 0059 is accepted**, its first recommendation among them: one kind of seed with an
  owner. An owned mesh is a rooted mesh, and the owner key that roots it is the one that signs the
  owner's requests.

What that changed, on the branch brought onto today's `main` (`r6-on-main`, R6's commits merged
as built and changed after):

### 1. The seed: 0059's rooted seed now, R6's own seed never

R6's seed of kind `4` (a first node, its nonce and then an owner key, signed by the node) is gone
before it ever merged, and with it `claim owner=<key>`, `GrantSet::claim_owned`, the vector
`seed-owned.hex` and `GrantKind::Seed`'s `owner` field. In its place this rung builds the bytes of
0059 that R6 needs, so that T5 adds none and no byte is changed twice:

- the **rooted seed** (kind `4`): the owner key as issuer, no parents, a nonce, signed by the owner
  key; it admits nobody;
- the **owner add** (kind `5`): the owner key admits one node, with no invite; admissible only in a
  mesh whose rooted seed names that key;
- **`enter`**: a box given an **admission** (a rooted seed and one owner add naming it, as
  `BRAMBLE-ADMISSION:` text) is a member at once;
- `GrantSet::owner()` is the issuer of a rooted seed, and `None` for a claimed mesh.

Their vectors (`root.hex`, `owner-add.hex`, `admission.hex`), laws and the rules of admissibility
are 0059's, in `docs/protocol.md`. What T5 still builds: the simulator's owner (`Action::Admit`,
I2 and I8 over rooted meshes, the new scenarios), `contact`, and the dial rule of 0054.

Consequences for R6 as built:

- **A mesh has an owner when it is rooted.** The owner's device (in the checks, the harness) makes
  an admission for the first box, which types `enter`; the other boxes join with invites as
  before, or are admitted. A claimed mesh (`claim`) has no owner key, and nothing writes through
  its store interfaces from the LAN: the assumption of question 6, kept.
- **The simulator is back as it was.** R6 had the scripted owner claim with an owner key drawn from
  the run's stream, which moved the pinned run's hash; it claims as before now, and the hash is
  `e5eb946e…` again. Its I2 refuses a rooted seed or an owner add until T5 teaches it them.
- **Every scenario that needs an owner roots its mesh**: the run's owner key is made from its RNG
  seed (`scenarios::owner`), the harness signs box 0's admission with it, and the owner's devices
  hold it as before (with a nonce from the seed too). Runs with no owner's device claim as
  before: the node's scenarios played from `bramble-sim`'s scripts, whose meshes then hold the same
  grants as the simulator's for the cross-level checks, and `--test lan`, which writes nothing.
- **The page stays a claimed mesh** (0059: without a login the page is as it was). The playground
  owner key R6 named in the page's claim is dropped. The laptop's delete is refused all the same,
  since a claimed mesh takes no write from the LAN.
- **`brambled`** needs nothing in its config: the owner key reaches a box with the seed, through
  `enter` typed on `ctl` like any command, and `bramble-box`'s description of a box is unchanged.

### 2. Keys by hand for the spikes' tools (question 7, for now)

Neither of question 7's two ways: no device key, no key service. The owner's secret is copied by
hand to the one tool that writes:

- **The laptop's commands** (`bramble-build`, `bramble-deploy`; the agent's laptop of 0048 runs the
  same two) call **`bramble-sign`**, a small static program in the laptop's image
  (`spikes/git/sign`, beside the packer that packs it; built for AArch64 Linux, the laptop's
  machine, by `spikes/deploy/build.sh` and `spikes/prompt/build.sh`): `bramble-sign <key file>
  <method> <url> [<body file>]` prints the owner's three fields for `curl -H @<file>`. The key
  file holds the owner's secret in hex. The commands name it by `BRAMBLE_OWNER_KEY_FILE` (or
  `git config bramble.owner-key-file`), default `$HOME/.bramble/owner-key`. Each try is signed
  anew, since a box takes a write's signature once. Reads stay unsigned.
- **The agent's laptop** (0048) holds the owner's key the same way, because the agent runs
  `bramble-build`: whatever the agent can type, it can sign as the owner. That is the cost of keys
  by hand, and what a narrower key would remove (the parking lot's sitting).
- **The Git server** (`spikes/git`, a device that keeps repositories in the bucket `git`) takes
  `--owner-key <hex>` and signs its writes as the owner. A secret on a command line is the spike's
  shortcut: the device has no files to read one from.
- **In the checks**, the key is the run's made-up key, typed into the laptop's shell or given as the
  server's argument. In real use it is the owner's, put there by the owner.

This is by-hand management, not a design for where keys live: one secret, copied to each tool, and
taken back only by founding another mesh. It is what the parking lot's sitting replaces.

### 3. The script apps' second prefix, built

The rule of section "A key per app" is built now, since the script apps' replicas sign (their host,
`spikes/script`, signs every store request with its replica's key): an app's key also covers, in the
bucket **`apps`**, the keys that start with **`<app>.`** (its pointer and records) or **`<app>-`**
(its places, `<app>-<commit>/` or a name the owner chose, `guestbook-v1/`, and their `.failed`
records). `bramble_access::Act` carries the key for it. Left: since app names may hold `-`, the key
of an app `a` also covers the places and pointer of an app `a-b`; the owner names apps, and B3's
grants are where a finer rule belongs.
