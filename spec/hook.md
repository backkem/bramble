# The hook

Status: settled in its shapes and visibility, its names W1's; on question 10's answer (the core in
system components: a crate in the node, enforcement.md, section 3); section 5 is the WIT the
hook would take as a component of its own. The hook of [enforcement.md](enforcement.md),
section 1, as the access core's Rust face, the one WIT that crosses a component boundary, a line's exact text, and a
refusal on each protocol. Rungs W1 (the face) and W3 (the points that ask) build from it.

What is taken: the information model of the OpenID Authorization API 1.0 (§5.1 to §5.5: subject,
action, resource, context in; a decision out) as the hook's shape, without its HTTP binding; the
words of XACML 3.0 (a point that enforces, one that decides); Problem Details (RFC 9457, §3 and
§3.1) for a refusal's body over HTTP. RFC 9457 was read for this document; the Authorization API
and XACML only as the survey reports them, so nothing of their bytes is taken.

A refusal over HTTP is `403`, never `401`: a `401` must carry a `WWW-Authenticate` challenge
(RFC 9110 §15.5.2), and no registered scheme names the signatures adapters.md takes.

## 1. The core's face

The access core is one crate. Its public face is the items below and nothing else; everything a
point could use to decide for itself (the record types, the resolved view, the evaluator) is
private to it. The names are W1's to settle; the shapes and the visibility are this document's.

```rust
/// One box's access core: its mesh's records, its local grants, the instances its node started.
pub struct Core { /* private */ }

impl Core {
    pub fn new(mesh: MeshId, node: Box<dyn Sign + Send>, addresses: Addresses, start: Millis) -> Core;
    pub fn awaiting(owner: [u8; 32], nonce: [u8; 32], node: Box<dyn Sign + Send>, addresses: Addresses,
        start: Millis) -> Core;                     // a crossing: the mesh of that seed
    pub fn mesh(&self) -> MeshId;                   // the mesh it was made for

    // Records (records.md): bytes in, a verdict out; gossip's needs.
    pub fn insert(&mut self, record: &[u8]) -> Result<Inserted, NotInserted>;
    pub fn restore<'a>(&mut self, kept: impl IntoIterator<Item = (&'a [u8], &'a [u8])>)
        -> Vec<String>;                             // at a start: (key, value), any order
    pub fn digest(&self) -> Digest;
    pub fn ids(&self) -> impl Iterator<Item = RecordId> + '_;
    pub fn records_for(&self, peer: &[u8; 32], known: &[RecordId]) -> Vec<&[u8]>;  // what `known` lacks
    pub fn members(&self) -> Vec<[u8; 32]>;      // the member nodes' keys: gossip's roster

    // The node's membership (decision 0081).
    pub fn is_member(&self, key: &[u8; 32]) -> bool;
    pub fn membership(&self, key: &[u8; 32]) -> Vec<RecordId>;  // the records that bind `key`
    pub fn ended(&self, key: &[u8; 32]) -> Vec<EndedBy>;        // who ended `key`, if anyone
    pub fn entered(&self, key: &[u8; 32]) -> Result<(), NotInserted>; // a member's, or why not
    pub fn heads(&self) -> Vec<RecordId>;                       // the set's
    pub fn owner_key(&self) -> Option<[u8; 32]>;                // the seed's `cnf`, until W3
    pub fn membership_heads(&self) -> Vec<RecordId>;            // the membership closure's
    pub fn invite(&self, token: [u8; 16]) -> Option<Invite>;    // while its node is a member
    pub fn join(&mut self, key: &[u8; 32], invite: &[u8]) -> Result<Joined, NotInserted>;
    pub fn said(&self, said: Said, node: &[u8; 32], incarnation: u64, signature: &[u8; 64]) -> bool;

    // What only the node knows, as values (no bytes on any wire).
    pub fn addresses(&mut self, addresses: Addresses);       // as they change (records.md, section 8)
    pub fn local_grants(&mut self, grants: LocalGrants);
    pub fn started(&mut self, instance: Instance, random: [u8; 32]) -> InstanceCredential;
    pub fn stopped(&mut self, instance: &InstanceName);
    pub fn statement(&mut self, now: Millis, instance: &InstanceName) -> Option<String>;  // kind 15
    pub fn in_step(&mut self, at: Millis);                 // kept: the latest given (freshness.md)
    pub fn last_in_step(&self) -> Option<Millis>;          // what a fresh grant is judged by

    // The hook.
    pub fn ask(&mut self, now: Millis, ask: &Ask<'_>) -> Answer;

    // Sealed values (delivery.md, section 4): kind 16, kept outside the record set, each named by
    // its version, kind 11, in it. `seal` makes both and inserts the version.
    pub fn seal(&mut self, now: Millis, writer: &dyn Sign, what: &ToSeal<'_>, random: [u8; 32])
        -> Outcome<Sealed>;
    pub fn open(&mut self, now: Millis, secret: Named<'_>, sealed: &[u8], holder: &dyn Agree)
        -> Outcome<SecretValue>;
    pub fn version(&mut self, secret: Named<'_>) -> Option<SecretVersion>;  // the current one
}

pub struct ToSeal<'a> { pub secret: Named<'a>, pub value: &'a SecretValue, pub to: &'a [[u8; 32]] }
pub struct Sealed {           // what a seal made
    pub number: u64,          // the version's number: one more than the highest the box held
    pub id: RecordId,         // the version's record id
    pub record: Vec<u8>,      // the version (kind 11), inserted: to keep and spread
    pub value_id: RecordId,   // the sealed value's record id, which the version names
    pub value: Vec<u8>,       // the sealed value (kind 16): to put in the store
}
pub struct SecretVersion { pub number: u64, pub id: RecordId, pub value_id: RecordId }
```

`records_for` answers gossip's `ids` as `docs/protocol.md`'s grant sync does: `known` is the ids the
peer holds, and the answer the records it does not name, as received, parents first. `peer` is the
key the peer proved on its link; whether it is a member is the core's to say, so gossip names who
asks and not what it may have: to a member every record, to any other peer of the mesh the
membership closure only (records.md, section 5). `members` is the roster gossip keeps health of and
placement reads, in ascending order; whether a peer may link is asked (`connect` on the mesh).

**A start.** A box keeps each record it holds under its id (decision 0081, section 3) and, at
a start, hands every key and value back in one call to `restore`, in whatever order it read them.
The core opens each once and inserts them parents first, so that restoring in any order is
inserting in canonical order (its law, every kind and every case of resolution in any order), at
the cost of an insert (56 µs a record at 100,000, in the worst order). It returns a line for each
value that did not enter: a value that is no record, one under a key that is not its id
(`not-its-key`), or one whose parents were not read back leaves the core incomplete
(records.md, section 5), `incomplete=yes` in its line, until the record whose id that key is
enters; one that is not admissible is refused as `insert` refuses it.

**The node's membership.** `is_member` is how a node knows that a peer has proven membership and
that it is a member itself: never by comparing a key with `members`. `membership` and the two
heads are what a taking back of a box is made of: the owner's tool asks a box for them and signs
off the box (`Issuer::owner(..).taking_back(membership, membership_heads)`); a box leaving for good
signs the same of its own key. A record of the membership closure names parents in the closure
only (records.md, section 5), so a membership grant and a taking back of one are made on
`membership_heads`, any other record on `heads`. `join` is a member's answer to a join: the key the
joining peer proved on its link and the invite it presented, as received; the core's node makes the
membership grant on the closure's heads and inserts it, and returns `Joined::Admitted` with its
bytes to keep and spread, `Joined::Member` if the key is a member's already, or the refusal, whose
reason gossip's `refused` carries as one byte, `JoinCode::of(reason)` (records.md, section 8), its
line `access join no key=<16> reason=<word>`. The joining box writes the byte's word
(`JoinCode::from_byte(b)?.word()`).

`said` checks what a member says of its own incarnation on gossip's wire: that it runs in it
(`Said::Runs`, a signed incarnation, decision 0065) or that it leaves it (`Said::Leaves`, decision
0063), signed by the node's key over the mesh id, the key and the incarnation (72 bytes), each under
its own domain. Gossip hands it the bytes as received and acts on the answer; whether the node is a
member is `is_member`'s. It is decision 0081's slice 5 brought forward to slice 3: version 3 checks
no signature itself.

The texts a person carries to a box are the core's encodings (records.md, section 8), each read
only in its one canonical form and refused otherwise in a word (`BadText`):

```rust
pub struct Invite { /* private */ }     // BRAMBLE-INVITE:
impl Invite {
    pub fn new(mesh: MeshId, record: Vec<u8>) -> Result<Invite, BadText>;
    pub fn from_text(text: &str) -> Result<Invite, BadText>;
    pub fn text(&self) -> String;
    pub fn mesh(&self) -> MeshId;        // the candidate's mesh, for a box that holds nothing
    pub fn record(&self) -> &[u8];       // what a join presents
}
pub struct Admission { /* private */ }  // BRAMBLE-ADMISSION:
impl Admission {
    pub fn new(records: Vec<Vec<u8>>) -> Result<Admission, BadText>;  // a seed first, canonical
    pub fn from_text(text: &str) -> Result<Admission, BadText>;
    pub fn text(&self) -> String;
    pub fn mesh(&self) -> MeshId;        // its seed's id: the core a box enters with
    pub fn records(&self) -> impl Iterator<Item = &[u8]>;
}
pub struct Records { /* private */ }    // BRAMBLE-RECORDS:
impl Records {
    pub fn new(mesh: MeshId, records: Vec<Vec<u8>>) -> Result<Records, BadText>;  // kinds of the set
    pub fn from_text(text: &str) -> Result<Records, BadText>;
    pub fn text(&self) -> String;
    pub fn mesh(&self) -> MeshId;
    pub fn records(&self) -> impl Iterator<Item = &[u8]>;  // in the order to insert them
}
```

A box that enters holds `Core::new(admission.mesh(), ..)` and inserts the records in turn; it is a
member when `is_member` counts its node's key. Records the owner's tool made off the box (its
taking back of a box, decision 0081, section 6) reach the box as `Records`, which it inserts in
turn as records made on the box. Nothing outside the core reads a record of a text.

`awaiting` is the core of a box that crosses from its old membership (decision 0081, section 4):
the box read the owner key and the mesh nonce from its old rooted seed, and its core is of the
mesh that seed founds, `seed_mesh(owner, nonce)` (`hook::seed_mesh`, the seed's record id, which
covers no signature, so anyone holding the owner key computes it). It takes that seed only, signed
by the owner, as any core takes only its own mesh's seed, and then what rests on it. Until the
owner's crossing reaches it the core counts nobody, and its node says that it waits; a box never
reached stays so. Its laws: the mesh is the seed's id for every signer of the key; another owner's
seed is refused; the crossing's records in any order of arrival give the same members and digest.

`mesh` is the mesh the core was made for: a machine handed a core checks it is of its own mesh
by it, and takes nothing from one of another (gossip's version 3 does so itself).

`ended` says who ended a key (records.md, section 7, "Ended keys"): each applied taking back that
took a record binding it (ended it, or ended what it is about), as `EndedBy { record, by }`, `by`
being `Taker::Owner`, `Taker::Node(key)` or `Taker::Principal(id)`, ascending by record id. It is
a function of the set, so the same in every order of arrival; when two takings back both ended
the key (concurrent, each applied), both are named. It is empty while the key is not ended: one
never bound, a member's, or one whose grant fell with what it relied on without being taken back
itself (that key may be admitted again). A removed box's `removed` line names them (decision
0081, section 6).

`entered` is `is_member` with its reason when not: `ended-key` for a key a taking back ended, else
`not-a-member`, in the line `access enter no key=<16> reason=<word>`. A node that enters by an
admission and is no member after says it: an admission made again for an ended key is the same
record, held already, so the insert alone has nothing to say.

`owner_key` is the owner key the mesh's seed states, once the box holds the seed: a fact of the
seed, not an answer. The store's path of the node checks the owner's signed requests by it until
rung W3 moves that path onto `ask`; it goes then.

`ask` takes `&mut self` because `rate` counts and a signature taken once is remembered; it does
no I/O, reads no clock and draws no random bytes (the node gives `now`, and the random bytes for
an instance credential and a context's nonce). `start` is when the box started: a signature taken
once and dated at or before it is refused, so the once-only memory is never kept across a
restart (adapters.md, section 1, rule 7).

The core signs (a context, a node's own records) through what it was given, and never holds a
secret key; the record makers of the owner's tools take the same seam
([later.md](later.md), section 1):

```rust
pub trait Sign {
    fn public(&self) -> [u8; 32];                 // the Ed25519 key that verifies
    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64];
}
```

The makers a node and the owner's tools need for membership, and for removing a node (R7: the
taking back of its membership grants), are public, each record on the
parents its caller names (records.md, section 5: the heads of the issuer's set); whether what
they make is admissible is `insert`'s to judge:

```rust
pub fn seed(owner: &dyn Sign, nonce: [u8; 32]) -> (MeshId, Vec<u8>);  // kind 1; its id the mesh id
pub fn seed_mesh(owner: [u8; 32], nonce: [u8; 32]) -> MeshId;     // that seed's id, with no signature
pub fn record_id(mesh: MeshId, record: &[u8]) -> Option<RecordId>;  // a record's id, to name it a parent
pub struct Issuer<'a> { /* private */ }
impl Issuer<'_> {
    pub fn owner(mesh: MeshId, key: &dyn Sign) -> Issuer<'_>;  // the owner key, or one bound to the owner
    pub fn node(mesh: MeshId, key: &dyn Sign) -> Issuer<'_>;   // a member node's key
    pub fn membership(&self, key: [u8; 32], invite: Option<Vec<u8>>, parents: &[RecordId]) -> Vec<u8>;
    pub fn invite(&self, token: [u8; 16], parents: &[RecordId]) -> Vec<u8>;  // kind 13
    pub fn taking_back(&self, ends: &[RecordId], parents: &[RecordId]) -> Vec<u8>;  // kind 9
}
```

Opening a sealed value needs the X25519 agreement of a sealing key, and the core holds no secret
for that either. Its second seam gives the Diffie-Hellman result for one encapsulated key and
nothing else; HPKE's key schedule stays the core's:

```rust
pub trait Agree {
    fn public(&self) -> [u8; 32];                     // the X25519 sealing key (records.md, kind 10)
    fn agree(&self, enc: &[u8; 32]) -> Option<[u8; 32]>;  // X25519(private key, enc); None: it will not
}
```

The cut falls at the Diffie-Hellman result, not at the whole decapsulation, because that is what
a holder that is not a secret in memory gives: a platform keystore's or a token's key agreement, a
key in hardware, or `t` of `n` devices each holding a share of the key, each giving its share
times `enc` and the shares combining to the one result ([later.md](later.md), section 1). A result
is of one fresh `enc`: it opens one value and says nothing of the key or of another value. A
sealing key need not be derived (delivery.md, section 4); the crate's `DerivedSealingKey`, the
one copy of delivery's derivation, is a holder a node or a device keeps, never the core.

What a seal or an open came to is an `Outcome`: the lines of the asks it made (the writer's
`write`, each recipient's `read`; the opener's `read`, and the writer's refused `write` where the
value's version does not stand), to be written as they are, and what the seal made or the value,
or the refusal. An open of a value whose version the box does not hold yet is refused
`incomplete`: the opener asks again once the record set has changed. A `SecretValue` (at most
1 MiB) has no `Debug` and no `Display`, and is wiped when dropped; no line or refusal holds it.

### The ask

```rust
pub struct Ask<'a> {
    pub point: Point,
    pub evidence: &'a [Evidence<'a>],
    pub handed: Option<&'a [u8]>,    // a context an earlier answer handed on, as it arrived
    pub action: &'a str,             // a system action's word, or an app's own
    pub resource: Named<'a>,         // as the point names it: scope, kind, id or name, subresource
    pub facts: &'a [Fact<'a>],
}

pub struct Evidence<'a> { pub adapter: Adapter, pub bytes: &'a [u8] }   // adapters.md

#[non_exhaustive]
pub enum Point {
    LinkAdmission, TunnelFilter, BoxRouter, Uplink, Ingress, Between, OutSide, ConnectOut,
    Supply, StartDevice, Disk, Store, Apply, ImagePut, Console, Secrets, Hardware, AppObjects,
}

#[non_exhaustive]
pub enum Fact<'a> {
    Via(Via),                          // the listener or network it arrived through
    Port(Port),                        // a fabric port, or an address its box binds to a device
    Method(&'a str),
    BodyLength(u64),
    Destination { scheme: &'a str, host: &'a str, port: u16, path: &'a str },
    Image { hash: [u8; 32], imports: &'a [&'a str] },
    Deployment { image: [u8; 32], replicas: u32 },
    Secret(&'a str),                   // the name a caller gave
    Asking(AskingOutcome),             // secrets.md, section 4
    Lasts,                             // what is asked for goes on until the point ends it (below)
    Networks(&'a [(IpAddr, u8)]),      // the networks the machine is on: what `internet` leaves out
    HandTo { node: [u8; 32], instance: &'a str, nonce: [u8; 16] },  // hand a context on: credentials.md, section 3
}
```

A point builds an `Ask` from what arrived and states only facts it knows for certain. It never
puts a principal in an ask: there is no field for one.

An image is always a hash in a fact. A Deployment that names its image by a catalog name (Pages by
name, beside Pages by reference: decision 0070) is stated with the hash of the component the box's
release ships under that name, which the box checked against its manifest (decision 0066): the
point reads the name before it asks, so `image` (model.md, section 6) compares hashes only, and a
grant that lists an image's hash lets that image by either spelling. A name the release does not
ship gives no fact, and a grant with an `image` condition does not let it.

### The answer, and the permit

```rust
pub struct Answer { /* private: made only by Core::ask */ }

impl Answer {
    pub fn allowed(&self) -> bool;
    pub fn terms(&self) -> &Terms;
    pub fn handed(&self) -> Option<&[u8]>;    // a context to pass to whatever is called next
    pub fn refusal(&self) -> Option<&Refusal>;
    pub fn line(&self) -> Option<&str>;        // None when the flood rule holds it back (section 3)
    pub fn valid(&self) -> Validity;           // Once, or Until(Millis)
    pub fn principal(&self) -> Option<&Principal>;  // whom a yes was given to, to show
    pub fn permit(self) -> Result<Permit, Refusal>;
}

pub struct Permit { /* private; not Clone, not Copy, no Default, no public constructor */ }

impl Permit {
    /// Spends the permit on the one operation it was given for. Fails if `action` or `resource`
    /// is not the ask's, or `now` is past its validity.
    pub fn spend(self, action: &str, resource: &Named<'_>, now: Millis) -> Result<Spent, Refusal>;
}

pub struct Spent { /* private */ }   // what a guarded operation takes, by value

impl Spent {
    pub fn action(&self) -> &str;
    pub fn until(&self) -> Option<Millis>;     // when to ask again; None for a yes given once
}

pub struct Principal { /* private */ }      // as a line names it (section 3), in parts

impl Principal {
    pub fn kind(&self) -> &str;                // user, service, node; foreign, principal
    pub fn scope(&self) -> Option<&str>;       // a service's scope, by its name
    pub fn name(&self) -> Option<&str>;        // the name the records give it now
    pub fn id(&self) -> &str;                  // the first 16 hex digits of its id
}

#[non_exhaustive]
pub struct Terms {
    pub wait: Option<Millis>,
    pub body: Option<u64>,
    pub content_sha256: Option<[u8; 32]>,  // the body the point must hold the request to
    pub secret: Option<(SecretName, Field)>,
    pub lease: Option<(SecretName, Field)>,
    pub drop: Vec<Field>,                  // the caller's own credential fields
    pub set: Option<SetName>,              // the names to hand over at a start
    // Reserved, not built (later.md, section 3): `seal`, the secret to seal what is written under.
}

pub struct Refusal { /* private */ }

impl Refusal {
    pub fn code(&self) -> Code;
    pub fn words(&self) -> &str;
    pub fn missing(&self) -> &str;
    pub fn status(&self) -> u16;
    pub fn problem(&self) -> &[u8];         // the RFC 9457 body, section 4
    pub fn retry_after(&self) -> Option<u32>;
}

#[non_exhaustive]
pub enum Code {
    NoCredential, BadCredential(Why), NotGranted, Condition(Which), Ambiguous, Asked(AskingOutcome),
    NoSuchAction, Incomplete,
}
```

**Visibility is the seam.** `Answer`, `Permit`, `Spent` and `Refusal` have no public constructor
and no public field. A point cannot make a yes, and an operation the node guards takes a `Spent`
by value, so code that did not ask does not compile (enforcement.md, section 7, check 3). A
`Permit` is spent once; a table a point programs from answers (the box router, the uplink) is
asked again at the earliest `Until`.

**Whom a yes was given to.** `principal` is for showing: who calls, whose note this is. It is what
the line says, never what a caller says of itself, and a point compares nothing with it. It is
absent for anyone, and on a no, whose refusal and line say all there is to say.

**A yes carried out over time.** An operation that lasts (a route programmed, a tunnel, a
session of a protocol that authenticates once, a stream of two hours, an open file) is let by an
answer whose `valid` is `Until`, never `Once`, and the core chooses that time: no later than the
earliest end of a record the yes rests on, and soon enough that a taking back is carried out
within a bound W2 measures and W3 fixes. At that time the point asks again with the same evidence
or the context it holds; on a no it ends the operation (closes the session, the stream, the
handle; removes the route) and writes the line. A point never stretches a yes it holds past its
`Until`, and never holds one it cannot end.

A point says that a thing lasts by the fact `Lasts`; without it an answer is `Once`. With it, a
yes is `Until` the earliest of: 10 s from now; the end of any grant or delegation it rests on; the
end of the context, the instance statement or the credential that says who asks. **The 10 s are
provisional** (decision 0084, for a call): rung W3 fixes the bound. Forgetting `Lasts` must not be silent: what
starts an operation that lasts takes the yes spent, and refuses one whose `Spent::until` is
`None`.

**Open, for rung W3's builder** (found with the first thing that lasts, decision 0084; questions,
not rules):

1. "The same evidence" cannot be asked about again where it is taken once (adapters.md, section 1,
   rule 7, and every `http-sig`): the second ask is refused as a signature taken already. What
   does a point that let a signed request hold, to ask again with?
2. Asking again is another ask: a yes to it counts against the grant's `rate` as a new call would.
   Should it?
3. A context handed on ends after at most 60 s (credentials.md, section 3), and what rests on it with
   it. How does a box go on with what a caller of another box started, for longer?

**What the node holds.** One `Core` per mesh, in its hook module, the only module that calls
`ask`. Every point in the node calls that module; the module calls the core.

## 2. What crosses a component boundary

Under question 10's answer, the core and every point that asks it are in the node component, and
**nothing of the hook crosses a component boundary but the access interface** an app imports
([access-interface.md](access-interface.md)). What crosses to devices is not the hook but the
carrying out of answers, in the words each device already reads:

| To | What it is handed | Where it is said |
|---|---|---|
| the HTTP edge device | the answer's terms: `bramble-secret: <name> <field>`, `bramble-lease: <name> <field>`, `bramble-wait: <ms>`, `bramble-tunnel: <host>:<port>`, the caller's fields already dropped | decisions 0074, 0075, 0078, 0091; [delivery.md](delivery.md) |
| the fabric and the host | a supply, a start, a disk served, a route programmed, each only after a yes | decision 0067 |
| a replica | the context the core handed on, as the field `bramble-context` | [credentials.md](credentials.md) |

## 3. A line

Every answer a point carries out has one line in the node's journal, in this text, the fields in
this order, separated by one space, ended by a line feed:

```text
access <yes|no> point=<point> principal=<who> [instance=<instance>] [for=<user>] [under=<id>]
  action=<action> resource=<reference> [by=<id>] [code=<code> missing=<what>] [repeated=<n>]
```

(One line; it is broken here to fit.)

- `<point>` is the point's name in kebab case (`link-admission`, `out-side`, `store`, …).
- `<who>` is `anyone`, or `<kind>:<name>#<id>`: the principal's kind (`user`, `service`, `node`),
  its name in the core's view at the moment of the answer (a service as `<scope>/<name>`), and the
  first 16 hex digits of its id. A name is for the reader; the id is what counts. A principal
  with no name in the view is named `-`; one of another mesh is `foreign:<mesh>#<id>`, each the
  first 16 hex digits; one the view does not hold at all is `principal:-#<id>`.
- `<reference>` is the resource as model.md, section 3, writes one, without `bramble://<mesh>`
  (the journal is one mesh's).
- `<id>` is the first 16 hex digits of a record id: `by` the record that let a yes (the grant, the
  standing grant, `root`, or `local`), `under` the delegation.
- `<code>` and `<what>` are a refusal's (enforcement.md, section 6). `<what>` is `credential`
  (`no-credential`, `bad-credential`), `grant` (`not-granted`; `for-grant` when the user of a
  delegated ask lacks it, `delegation` when the delegation does not cover it or none is named),
  the condition's word (`condition`), `one-name` (`ambiguous`), the asking's outcome (`asked`),
  `action` (`no-such-action`) or `records` (`incomplete`).
- **Escaping.** A value holds printable ASCII but space, `%` and `=`; every other byte is written
  `%XX`, upper-case hex. A line is at most 1,024 bytes; a longer resource is cut at a whole
  character and ends `%E2%80%A6` (an ellipsis), and the line gains `cut=yes` before `repeated`.
- **Never in a line**: a secret's value, a credential's bytes, a signature, a token, a request's
  query or body, any field's value.

**A flood.** The core writes the first line of each `(point, principal, action, resource, code)`
in a window of 60 s of its clock, holds back the rest, and at the window's end writes the first
line again with `repeated=<n>`, the number held back, if any were. A yes and a no are counted
apart. Whether 60 s is right for a visitor's page views is W3's to measure.

## 4. A refusal on each protocol

The words and the line are the core's; each point carries the refusal in its protocol's shape.

| Code | HTTP status | S3 error code (the store interface, apply, an image put) |
|---|---|---|
| `no-credential` | `403` | `AccessDenied` (`403`, as S3 answers it) |
| `bad-credential`: unknown key | `403` | `InvalidAccessKeyId` |
| `bad-credential`: signature | `403` | `SignatureDoesNotMatch` |
| `bad-credential`: clock | `403` | `RequestTimeTooSkewed` |
| `bad-credential`: taken once, before the box started, malformed | `403`; malformed `400` | `AccessDenied`; malformed: `AuthorizationHeaderMalformed` (`400`) |
| `not-granted`, `ambiguous`, `asked`, `no-such-action` | `403` | `AccessDenied` |
| `condition`: `body` | `413` | `EntityTooLarge` (`400`) |
| `condition`: `rate` | `429`, `retry-after` | `SlowDown` (`503`) |
| `condition`: any other | `403` | `AccessDenied` |
| `incomplete` (the box lacks records it was given, records.md, section 5) | `503`, `retry-after` | `ServiceUnavailable` (`503`) |

- **HTTP** (layer 7 in and between services, the out side, the meeting device's endpoints): the
  status above, `content-type: application/problem+json`, and the body below. The out side also
  keeps today's field `bramble-refused: <words>` for one rung, since devices read it now; it then
  goes.
- **S3**: S3's XML body as today (`docs/protocol.md`, "Answers"), the `Message` the core's words;
  no body on a `HEAD`.
- **A link**: link admission takes no frame of a non-member beyond the join, as today; a join
  refused is gossip's `refused` (`docs/protocol.md`, "Messages"), its reason byte the core's
  (records.md, section 8: `JoinCode`, `1` to `6`).
- **A supply or a start**: the replica or device is not started; the app host's status line says
  `failed=refused code=<code> words=<words>` (`%XX` as a line).
- **The console**: `refused=yes code=<code> words=<words>`.
- **The access interface**: its `refusal` record ([access-interface.md](access-interface.md)).

**The problem body** (RFC 9457, §3.1's members and two extension members, §3.2), in exactly this
text: the members in this order, no white space, strings of printable ASCII escaped as JSON
requires and nothing else escaped:

```text
{"type":"bramble:refusal/<code>","title":"<code's fixed title>","status":<n>,
 "detail":"<the core's words>","missing":"<what>","principal":"<who>"}
```

`type` is a URI in the scheme `bramble` that model.md's references use, which RFC 9457 §3.1.1
allows (a type need not be resolvable); question 23 asks whether the scheme is to be registered.
A title per code is fixed by W3 and never changes with the occurrence (§3.1.3).

## 5. If the core becomes a component of its own

When the core is a component of its own composed beside the node (enforcement.md, section 3, says
what would make it one), the hook crosses that boundary,
and this is its WIT; the Rust face above becomes the component's bindings, and the visibility
rule becomes a resource type the importer cannot make:

```wit
package bramble:access-core@0.1.0;

interface hook {
  record evidence { adapter: string, bytes: list<u8> }
  record ask {
    point: string, evidence: list<evidence>, handed: option<list<u8>>,
    action: string, resource: string, facts: list<tuple<string, list<u8>>>,
  }
  resource permit { spend: func(action: string, resource: string, now-ms: u64) -> result<_, list<u8>>; }
  record answer {
    allowed: bool, terms: list<tuple<string, list<u8>>>, handed: option<list<u8>>,
    refusal: option<list<u8>>, line: option<string>, valid-until-ms: option<u64>,
  }
  ask: func(now-ms: u64, ask: ask) -> tuple<answer, option<permit>>;
  insert: func(record: list<u8>) -> result<_, string>;
}
```

The `permit` resource is the boundary's form of "only the core makes one": a handle the importer
holds and spends and cannot forge.
