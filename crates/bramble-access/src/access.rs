//! The core as a type (`spec/hook.md`, section 1): one box's records of one mesh, resolved, what
//! its node told it (local grants, the instances it runs), and asks answered over them.
//!
//! **Who asks** is the core's to say. An ask's evidence is read by its adapter's verifier
//! (`spec/adapters.md`); with none that proves anyone, the port its node started an instance at
//! names that instance; a context handed on, presented by the instance it was handed to, names
//! whom that instance acts for (`spec/credentials.md`). A credential that does not check is
//! refused with its own reason, and never stands for nobody.

use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::net::IpAddr;

use sha2::{Digest as _, Sha256};

use crate::eval::{Moment, Resolved, Tally, evaluate, incomplete, refused, resolve};
use crate::evidence::{Bad, Checking, Proved, verify_evidence};
use crate::hook::{
    Agree, Answer, Ask, Code, Fact, Millis, Named, NamedId, Point, Port, Refusal, Sign, Validity,
    Which, Why,
};
use crate::local::{
    Instance, InstanceCredential, InstanceName, LocalGrant, LocalGrants, LocalId, LocalSubject,
};
use crate::make::Issuer;
use crate::model::{
    Caller, Conditions, Context, Grant, GrantTerms, Kind, MeshId, PrincipalId, PrincipalKind,
    PrincipalRef, Rate, RecordId, Resource, ResourceId, ScopeId, Subject, SystemKind, Target,
};
use crate::once::{NotTaken, ONCE_AT_MOST, Once};
use crate::record::{Record, SubjectText, Unsealed};
use crate::sealed::{Outcome, Sealed, SecretValue, SecretVersion, ToSeal};
use crate::set::{Entered, Held, RecordSet, Refused};
use crate::text::Invite;
use crate::view::{Entry, NoCredential, View, named_service_id, node_id};

/// The domain of a node's signed incarnation (`docs/protocol.md`, "Signed incarnations"), as
/// `bramble-keys` signs one.
const INCARNATION: &[u8] = b"bramble-membership incarnation\0";
/// The domain of a node's word of leaving (`docs/protocol.md`, "Leaving"), as `bramble-keys`
/// signs one.
const LEAVING: &[u8] = b"bramble-membership leaving\0";

/// The box's own addresses (`docs/protocol.md`, "Who may ask"): its interfaces', its system
/// address, the one its replicas reach its store at. A request signed for an address that is none
/// of these is refused; one signed for a name is taken as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Addresses {
    ips: BTreeSet<IpAddr>,
}

impl Addresses {
    /// The box's addresses.
    pub fn new(ips: impl IntoIterator<Item = IpAddr>) -> Addresses {
        Addresses {
            ips: ips.into_iter().collect(),
        }
    }

    /// Whether `ip` is one of them.
    pub(crate) fn holds(&self, ip: &IpAddr) -> bool {
        self.ips.contains(ip)
    }
}

/// A record set's digest (`spec/records.md`, section 5): equal digests, equal sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest([u8; 32]);

impl Digest {
    /// Its 32 bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// A taking back that ended a key ([`Core::ended`]): its record and who issued it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub struct EndedBy {
    /// The taking back's record.
    pub record: RecordId,
    /// Its issuer.
    pub by: Taker,
}

/// Who issued a taking back ([`EndedBy`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Taker {
    /// The mesh's owner.
    Owner,
    /// A member node, by its node key: a member that removed what it admitted, or a box that
    /// left for good under its own key.
    Node([u8; 32]),
    /// Another principal (a user), by its principal id.
    Principal([u8; 32]),
}

/// A record the core took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Inserted {
    /// New to the set.
    New(RecordId),
    /// Held already, under these bytes or lower ones.
    Held(RecordId),
    /// Held already under higher bytes, now kept under these (one statement, two signatures:
    /// the lower complete bytes are kept, so that a merge is an exact union).
    Lower(RecordId),
}

/// Why a record was not taken (`spec/records.md`, section 8), or a join not answered with one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// Longer than a record may be (16,384 bytes).
    TooLarge,
    /// Not the profile's encoding (section 1).
    Encoding,
    /// A header of no profile, or a non-empty unprotected header (section 2).
    Header,
    /// A profile this box does not know: it is incomplete until it knows it.
    Profile,
    /// Claims that are not what their kind holds (sections 3 and 4).
    Claims,
    /// A signature that does not hold.
    Signature,
    /// A seed of another mesh.
    OtherMesh,
    /// A kind never in the set: an invite, a context, an instance statement.
    NotForTheSet,
    /// Parents the set does not hold yet (rule 2): ask for them.
    MissingParents,
    /// A parent that is an ancestor of another (rule 2).
    Parents,
    /// A record of the membership closure with a parent outside it (section 5).
    Closure,
    /// A key that is not a credential of the issuer (rule 3).
    NotIssuers,
    /// An issuer without the authority it used (rule 4).
    Authority,
    /// A membership grant under an invite whose token admitted another node in its past (rule 4):
    /// an invite admits one node.
    SpentToken,
    /// A join asked of a box whose node is no member: it admits nobody ([`Core::join`]).
    NotAMember,
    /// A value read back under a key that is not its record's id ([`Core::restore`]).
    NotItsKey,
    /// A key another record binds, or a sealing key another principal states (rule 6).
    SecondKey,
    /// A key a taking back ended, which nothing binds or admits again (rule 8): a returning box
    /// gets a new key.
    EndedKey,
    /// A secret version whose number is not one more than the highest of the secret's versions
    /// in its past (rule 4).
    Version,
}

impl Reason {
    /// Its word in a line.
    pub fn word(self) -> &'static str {
        match self {
            Reason::TooLarge => "too-large",
            Reason::Encoding => "encoding",
            Reason::Header => "header",
            Reason::Profile => "profile",
            Reason::Claims => "claims",
            Reason::Signature => "signature",
            Reason::OtherMesh => "other-mesh",
            Reason::NotForTheSet => "not-for-the-set",
            Reason::MissingParents => "missing-parents",
            Reason::Parents => "parents",
            Reason::Closure => "closure",
            Reason::NotIssuers => "not-issuers",
            Reason::Authority => "authority",
            Reason::SpentToken => "spent-token",
            Reason::NotAMember => "not-a-member",
            Reason::NotItsKey => "not-its-key",
            Reason::SecondKey => "second-key",
            Reason::EndedKey => "ended-key",
            Reason::Version => "version",
        }
    }
}

/// What a message of a reconciliation asks of the box (`spec/records.md`, section 5,
/// "Reconciling").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reconciled<'a> {
    /// The message to answer with, if anything is left to say.
    pub reply: Option<Vec<u8>>,
    /// The records to give the peer, as received, parents first.
    pub give: Vec<&'a [u8]>,
    /// The ids to ask the peer for.
    pub want: Vec<RecordId>,
}

/// A message of a reconciliation that is not one, or not in its canonical form: what is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed(pub &'static str);

impl fmt::Display for Malformed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a reconciliation message that is not one: {}", self.0)
    }
}

impl core::error::Error for Malformed {}

/// A record not taken, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotInserted {
    reason: Reason,
    missing: Vec<RecordId>,
    line: String,
}

impl NotInserted {
    /// Why.
    pub fn reason(&self) -> Reason {
        self.reason
    }

    /// The parents the set lacks, for [`Reason::MissingParents`]: what to ask gossip for.
    pub fn missing(&self) -> &[RecordId] {
        &self.missing
    }

    /// Its line in the node's journal: `access record no hash=<16> reason=<word>`; for a join,
    /// `access join no key=<16> reason=<word>`, the joining key's first 16 hex digits; for a node
    /// no member after its admission ([`Core::entered`]), `access enter no key=<16> reason=<word>`.
    pub fn line(&self) -> &str {
        &self.line
    }
}

impl fmt::Display for NotInserted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.line.trim_end())
    }
}

impl core::error::Error for NotInserted {}

impl NotInserted {
    /// A join from `key` refused for `reason`, with its line.
    fn join(key: &[u8; 32], reason: Reason) -> NotInserted {
        NotInserted::of_key("join", key, reason)
    }

    /// `what` of `key` refused for `reason`: `access <what> no key=<16> reason=<word>`.
    fn of_key(what: &str, key: &[u8; 32], reason: Reason) -> NotInserted {
        NotInserted {
            reason,
            missing: Vec::new(),
            line: format!(
                "access {what} no key={} reason={}\n",
                crate::model::hex16(key),
                reason.word()
            ),
        }
    }
}

/// A refused join as gossip's `refused` carries it: its reason byte (decision 0081, "Messages").
/// `1` the invite's token admitted another node (`spent-token`); `2` the invite is no invite of a
/// member of this mesh, or its issuer is no member (`authority`); `3` another mesh
/// (`other-mesh`); `4` the box asked is no member (`not-a-member`); `5` the joining key was taken
/// back (`ended-key`); `6` any other refusal, its word in the refusing box's line only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JoinCode(u8);

impl JoinCode {
    /// The code of a join refused for `reason`.
    pub fn of(reason: Reason) -> JoinCode {
        JoinCode(match reason {
            Reason::SpentToken => 1,
            Reason::Authority => 2,
            Reason::OtherMesh => 3,
            Reason::NotAMember => 4,
            Reason::EndedKey => 5,
            _ => 6,
        })
    }

    /// The code a `refused` carries: `None` for `0` and `7` to `255`, which name no refusal.
    pub fn from_byte(byte: u8) -> Option<JoinCode> {
        (1..=6).contains(&byte).then_some(JoinCode(byte))
    }

    /// Its byte.
    pub fn byte(self) -> u8 {
        self.0
    }

    /// Its word in the joining box's line: the reason's, or `other` for `6`.
    pub fn word(self) -> &'static str {
        match self.0 {
            1 => Reason::SpentToken.word(),
            2 => Reason::Authority.word(),
            3 => Reason::OtherMesh.word(),
            4 => Reason::NotAMember.word(),
            5 => Reason::EndedKey.word(),
            _ => "other",
        }
    }
}

/// What a member node says of its own incarnation, signed by its node key ([`Core::said`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Said {
    /// That it runs in it: a signed incarnation (decision 0065). No beat of a later one is taken.
    Runs,
    /// That it leaves it: a word of leaving (decision 0063).
    Leaves,
}

/// What a member's core made of a join ([`Core::join`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Joined {
    /// The membership grant its node made, inserted: to keep, and to spread as any record.
    Admitted {
        /// Its id.
        id: RecordId,
        /// Its bytes.
        record: Vec<u8>,
    },
    /// The key is a member's already: the joining box is given its grant by reconciling.
    Member,
}

pub(crate) fn reason(r: &Refused) -> Reason {
    match r {
        Refused::Unsealed(u) => match u {
            Unsealed::TooLarge => Reason::TooLarge,
            Unsealed::Encoding(_) => Reason::Encoding,
            Unsealed::Header => Reason::Header,
            Unsealed::Profile => Reason::Profile,
            Unsealed::Claims(_) => Reason::Claims,
            Unsealed::NoMesh => Reason::OtherMesh,
            Unsealed::Signature => Reason::Signature,
        },
        Refused::OtherMesh => Reason::OtherMesh,
        Refused::NotForTheSet => Reason::NotForTheSet,
        Refused::Missing(_) => Reason::MissingParents,
        Refused::Parents => Reason::Parents,
        Refused::Closure => Reason::Closure,
        Refused::NotIssuers => Reason::NotIssuers,
        Refused::Authority => Reason::Authority,
        Refused::SpentToken => Reason::SpentToken,
        Refused::SecondKey => Reason::SecondKey,
        Refused::EndedKey => Reason::EndedKey,
        Refused::Version => Reason::Version,
    }
}

/// The order a restore inserts in: by depth among what is held and what was read back, then by id;
/// a record whose depth cannot be known (an ancestor not read back) after the rest, by id, for
/// its insert to name what it lacks. Iterative, and finite on any bytes.
fn restore_order(set: &RecordSet, opened: &BTreeMap<RecordId, Record>) -> Vec<RecordId> {
    let mut depth: BTreeMap<RecordId, Option<u32>> = BTreeMap::new();
    let mut visiting: BTreeSet<RecordId> = BTreeSet::new();
    for start in opened.keys() {
        let mut stack = alloc::vec![(*start, false)];
        while let Some((id, expanded)) = stack.pop() {
            let Some(r) = opened.get(&id) else {
                continue;
            };
            let parents = r.claims.parents.iter().flatten();
            if !expanded {
                if depth.contains_key(&id) || !visiting.insert(id) {
                    continue;
                }
                stack.push((id, true));
                for p in parents {
                    if set.get(p).is_none() && !depth.contains_key(p) && !visiting.contains(p) {
                        stack.push((*p, false));
                    }
                }
                continue;
            }
            let mut d = Some(0u32);
            for p in parents {
                let of_parent = match set.get(p) {
                    Some(h) => Some(h.depth),
                    None => depth.get(p).copied().flatten(),
                };
                d = d.zip(of_parent).map(|(d, q)| d.max(q.saturating_add(1)));
            }
            depth.insert(id, d);
        }
    }
    let mut order: Vec<(u32, RecordId)> = depth
        .into_iter()
        .map(|(id, d)| (d.unwrap_or(u32::MAX), id))
        .collect();
    order.sort_unstable();
    order.into_iter().map(|(_, id)| id).collect()
}

/// An instance this core started, and its credential's secret.
struct Running {
    instance: Instance,
    secret: String,
}

/// One box's access core: its mesh's records, resolved; its node's local grants and running
/// instances; and what its asks remember (the yeses `rate` counts, the signatures taken once).
pub struct Core {
    mesh: MeshId,
    node: Box<dyn Sign + Send>,
    addresses: Addresses,
    set: RecordSet,
    /// Records given that the box could not check, of a profile the mesh states, by the SHA-256
    /// of their bytes.
    lacking: BTreeSet<[u8; 32]>,
    /// The keys of values read back at a start that did not enter (no record, not its key's, its
    /// parents not read back), each with why: the box lacks a record it held. A key ends here when
    /// the record whose id it is enters.
    unread: BTreeMap<Vec<u8>, Reason>,
    in_step: Option<Millis>,
    yeses: BTreeMap<RecordId, Vec<Millis>>,
    /// The second the core started: what is dated at or before it may have been taken before.
    start_s: u64,
    /// The same to the millisecond, as a ticket is dated: a box may be back within the second.
    start: Millis,
    once: Once,
    running: BTreeMap<InstanceName, Running>,
    local: LocalGrants,
    /// The view asks read: the records' view, the local grants and the running instances'
    /// services; made again when any of them changes.
    asking: Option<View>,
}

impl fmt::Debug for Core {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Core")
            .field("mesh", &self.mesh)
            .field("node", &crate::model::hex(&self.node.public()))
            .field("records", &self.set.len())
            .field("lacking", &self.lacking.len())
            .field("unread", &self.unread.len())
            .field("running", &self.running.len())
            .field("once", &self.once.len())
            .finish_non_exhaustive()
    }
}

/// A scope's id by its name in `view`.
fn scope_named(view: &View, name: &str) -> Option<ScopeId> {
    match view
        .names
        .get(&(String::from("scope"), None, name.to_owned()))
        .map(Vec::as_slice)
    {
        Some([id]) => Some(ScopeId(*id)),
        _ => None,
    }
}

/// The service `service` of scope `scope` in `view`: the one a statement states under that name,
/// or, while none does, the named service (`spec/records.md`, section 4, "Ids the core derives").
/// A name in conflict names none.
fn service_named(view: &View, scope: &str, service: &str) -> Option<(ScopeId, PrincipalId, bool)> {
    let scope = scope_named(view, scope)?;
    match view
        .names
        .get(&(String::from("service"), Some(scope), service.to_owned()))
        .map(Vec::as_slice)
    {
        Some([id]) => Some((scope, PrincipalId(*id), true)),
        Some(_) => None,
        None => Some((scope, named_service_id(view.mesh, scope, service), false)),
    }
}

/// The same, written into `view` as a service if no record states it.
fn ensure_service(view: &mut View, scope: &str, service: &str) -> Option<PrincipalRef> {
    let (scope, id, stated) = service_named(view, scope, service)?;
    if !stated {
        view.principals.entry(id).or_insert(Entry {
            kind: PrincipalKind::Service,
            scope: Some(scope),
            name: Some(service.to_owned()),
        });
        view.name("service", Some(scope), service, id.0);
    }
    Some(view.principal(id))
}

/// A local grant as the evaluator reads it, if what it names resolves in `view`.
fn local_grant(
    view: &View,
    g: &crate::local::LocalGrant,
    subject: Subject,
    issuer: PrincipalRef,
) -> Option<Grant> {
    use crate::eval::{Resolved, resolve};
    use crate::hook::{Named, NamedId};
    let kind = SystemKind::from_word(&g.kind)?;
    let target = match &g.resource {
        None => Target::KindIn(view.system, Kind::System(kind)),
        Some(id) => {
            let named = Named {
                scope: Some("system"),
                kind: &g.kind,
                id: match id {
                    LocalId::Text(t) => NamedId::Text(t),
                    LocalId::Bytes(b) => NamedId::Bytes(*b),
                },
                subresource: g.sub.as_deref(),
            };
            match resolve(view, &named) {
                Resolved::One(r) => Target::Resource(r),
                _ => return None,
            }
        }
    };
    let l = &g.limits;
    let toward = match &l.toward {
        None => None,
        Some((origin, path)) => {
            let named = Named {
                scope: Some("system"),
                kind: "destination",
                id: NamedId::Text(origin),
                subresource: path.as_deref(),
            };
            match resolve(view, &named) {
                Resolved::One(r) => Some(Target::Resource(r)),
                _ => return None,
            }
        }
    };
    let conditions = Conditions {
        until: l.until,
        via: (!l.via.is_empty()).then(|| l.via.iter().copied().collect()),
        methods: (!l.methods.is_empty()).then(|| l.methods.iter().cloned().collect()),
        rate: l.rate.map(|(n, period_s)| Rate { n, period_s }),
        toward,
        opened: g.opened.clone(),
        ..Conditions::default()
    };
    Some(Grant {
        id: RecordId(g.id),
        subject,
        actions: g.actions.clone(),
        target,
        issuer,
        conditions,
        terms: GrantTerms {
            field: l.field.clone(),
            wait: l.wait,
            body: l.body,
        },
    })
}

impl Core {
    /// The core of a box that awaits the seed of the owner key `owner` and the mesh nonce `nonce`
    /// (a crossing, decision 0081, section 4: the box read them from its old membership): of the
    /// mesh that seed founds ([`seed_mesh`](crate::hook::seed_mesh)), so it takes that seed only,
    /// signed by `owner`, and then what rests on it, as [`Core::new`]'s does. Until it holds
    /// them it counts nobody a member, and its node says that it waits.
    pub fn awaiting(
        owner: [u8; 32],
        nonce: [u8; 32],
        node: Box<dyn Sign + Send>,
        addresses: Addresses,
        start: Millis,
    ) -> Core {
        Core::new(crate::make::seed_mesh(owner, nonce), node, addresses, start)
    }

    /// The core of a box of mesh `mesh`, signing as its node through `node` (never its secret),
    /// at `addresses`, started at `start` by the box's clock. It holds no record yet: its first is
    /// the mesh's seed.
    pub fn new(
        mesh: MeshId,
        node: Box<dyn Sign + Send>,
        addresses: Addresses,
        start: Millis,
    ) -> Core {
        Core {
            mesh,
            node,
            addresses,
            set: RecordSet::new(mesh),
            lacking: BTreeSet::new(),
            unread: BTreeMap::new(),
            in_step: None,
            yeses: BTreeMap::new(),
            start_s: start / 1_000,
            start,
            once: Once::new(ONCE_AT_MOST),
            running: BTreeMap::new(),
            local: LocalGrants::new(),
            asking: None,
        }
    }

    /// Takes a record's bytes, as gossip, the console or the owner's tools give them, if it is
    /// admissible (`spec/records.md`, section 6).
    pub fn insert(&mut self, record: &[u8]) -> Result<Inserted, NotInserted> {
        match self.set.insert(record) {
            Ok(Entered::New(id)) => {
                self.asking = None;
                self.unread.remove(id.0.as_slice());
                Ok(Inserted::New(id))
            }
            Ok(Entered::Held(id)) => Ok(Inserted::Held(id)),
            Ok(Entered::Lower(id)) => Ok(Inserted::Lower(id)),
            Err(refused) => {
                let reason = reason(&refused);
                let hash: [u8; 32] = Sha256::digest(record).into();
                // A record of a profile this core does not know makes the box incomplete only
                // once the mesh states that it uses such a profile; before, it is bytes that do
                // not check (`spec/records.md`, section 5).
                if reason == Reason::Profile && self.profile_stated() {
                    self.lacking.insert(hash);
                }
                let missing = match refused {
                    Refused::Missing(m) => m,
                    _ => Vec::new(),
                };
                let line = format!(
                    "access record no hash={} reason={}\n",
                    crate::model::hex16(&hash),
                    reason.word()
                );
                Err(NotInserted {
                    reason,
                    missing,
                    line,
                })
            }
        }
    }

    /// Whether the mesh states a profile of the envelope this core does not know: any but `v1`.
    fn profile_stated(&self) -> bool {
        self.set.resolved().is_some_and(|r| {
            r.view
                .names
                .keys()
                .any(|(kind, scope, name)| kind == "profile" && scope.is_none() && name != "v1")
        })
    }

    /// The record set's digest.
    pub fn digest(&self) -> Digest {
        Digest(self.set.digest())
    }

    /// The ids of every record held, ascending.
    pub fn ids(&self) -> impl Iterator<Item = RecordId> + '_ {
        self.set.ids()
    }

    /// The records' bytes, as received, to give the peer whose link proved `peer`'s key: those
    /// `known` does not name, in canonical order (parents first). To a member every record; to
    /// any other peer (one joining), of the membership closure only (`spec/records.md`,
    /// section 5, "Spreading").
    pub fn records_for(&self, peer: &[u8; 32], known: &[RecordId]) -> Vec<&[u8]> {
        let known: BTreeSet<&RecordId> = known.iter().collect();
        let all: Vec<_> = if self.is_member(peer) {
            self.set.canonical().collect()
        } else {
            self.set.closure().collect()
        };
        all.into_iter()
            .filter(|h| !known.contains(&h.record.id))
            .map(|h| h.record.bytes.as_slice())
            .collect()
    }

    /// The ids the peer whose link proved `peer`'s key is reconciled over, ascending: every id
    /// to a member, the membership closure's to any other peer (`spec/records.md`, section 5).
    fn ids_for(&self, peer: &[u8; 32]) -> Vec<RecordId> {
        if self.is_member(peer) {
            self.set.ids().collect()
        } else {
            let mut ids: Vec<RecordId> = self.set.closure().map(|h| h.record.id).collect();
            ids.sort_unstable();
            ids
        }
    }

    /// The first message of a reconciliation with the peer whose link proved `peer`'s key, once
    /// its digest differs from this set's (`spec/records.md`, section 5, "Reconciling").
    pub fn reconcile_start(&self, peer: &[u8; 32]) -> Vec<u8> {
        crate::reconcile::start(&self.ids_for(peer))
    }

    /// A message of a reconciliation from the peer whose link proved `peer`'s key: the answer to
    /// send it, if any; the records to give it, those it lacks of what it may be given, in
    /// canonical order; and the ids it listed that this set lacks, to ask it for. What it gives
    /// is at most one `records` message of gossip (at least one record), and it asks for at most
    /// 64 ids; the rest is taken up by the next answer (`spec/records.md`, section 5, "Its
    /// pace").
    pub fn reconcile(&self, peer: &[u8; 32], message: &[u8]) -> Result<Reconciled<'_>, Malformed> {
        let size = |id: &RecordId| self.set.get(id).map_or(0, |h| h.record.bytes.len());
        let answer = crate::reconcile::answer(&self.ids_for(peer), message, size)
            .map_err(|m| Malformed(m.0))?;
        Ok(Reconciled {
            reply: answer.reply,
            give: self.canonical_bytes(&answer.give),
            // What it holds and may not give is not asked for again.
            want: answer
                .want
                .into_iter()
                .filter(|id| self.set.get(id).is_none())
                .collect(),
        })
    }

    /// The records of those named that the peer whose link proved `peer`'s key may be given (to
    /// a member any; to another peer, the closure's), in canonical order: its answer to a want.
    /// Of the first 64 ids named, as many as one `records` message of gossip holds (at least
    /// one); what it still lacks, the peer's next reconciliation finds.
    pub fn wanted(&self, peer: &[u8; 32], ids: &[RecordId]) -> Vec<&[u8]> {
        let member = self.is_member(peer);
        let ids: Vec<RecordId> = ids
            .iter()
            .take(crate::reconcile::MAX_WANTS)
            .filter(|id| self.set.get(id).is_some_and(|h| member || h.closure))
            .copied()
            .collect();
        let mut given = 0usize;
        self.canonical_bytes(&ids)
            .into_iter()
            .take_while(|bytes| {
                let first = given == 0;
                given = given.saturating_add(bytes.len()).saturating_add(2);
                first || given <= crate::reconcile::GIVE
            })
            .collect()
    }

    /// The bytes of the records `ids` names that the set holds, parents first.
    fn canonical_bytes(&self, ids: &[RecordId]) -> Vec<&[u8]> {
        let mut held: Vec<_> = ids.iter().filter_map(|id| self.set.get(id)).collect();
        held.sort_unstable_by_key(|h| (h.depth, h.record.id));
        held.dedup_by_key(|h| h.record.id);
        held.into_iter()
            .map(|h| h.record.bytes.as_slice())
            .collect()
    }

    /// The member nodes' keys, ascending: the roster gossip keeps health of and placement reads.
    /// Whether a node may link is asked of the hook (`connect` on the mesh), not read here.
    pub fn members(&self) -> Vec<[u8; 32]> {
        self.set
            .resolved()
            .map(|r| {
                r.keys
                    .iter()
                    .filter(|(_, of)| r.view.members.contains(&of.principal))
                    .map(|(key, _)| *key)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether `key` is the effective key of a member node: whether a peer whose link proved it
    /// has proven membership, and whether this box is a member by its own node's key.
    pub fn is_member(&self, key: &[u8; 32]) -> bool {
        self.set.resolved().is_some_and(|r| {
            r.keys
                .get(key)
                .is_some_and(|of| r.view.members.contains(&of.principal))
        })
    }

    /// Whether `key` is a member's, and if not, why, in the core's words: `ended-key` when a
    /// taking back ended it (an admission of it, held before or made again, binds it for nothing),
    /// else `not-a-member`. For a box that entered by an admission and is no member after, its
    /// line is `access enter no key=<16> reason=<word>`.
    pub fn entered(&self, key: &[u8; 32]) -> Result<(), NotInserted> {
        if self.is_member(key) {
            return Ok(());
        }
        let ended = self
            .set
            .resolved()
            .is_some_and(|r| r.ended_keys.contains(key));
        Err(NotInserted::of_key(
            "enter",
            key,
            if ended {
                Reason::EndedKey
            } else {
                Reason::NotAMember
            },
        ))
    }

    /// The records that bind `key` (a membership grant's node key, a credential binding's key, a
    /// sealing key), effective or not, ascending: what a taking back of it ends, the owner's
    /// removal of a box or a box's leaving for good (decision 0081, section 6).
    pub fn membership(&self, key: &[u8; 32]) -> Vec<RecordId> {
        let mut ids: Vec<RecordId> = self.set.binding(key).copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Whether the node of `node`'s key signed `said` of its `incarnation`, with `signature`, over
    /// this mesh (gossip's `incarnation` and `leaving`, decisions 0063 and 0065; decision 0081,
    /// "Messages"): the signature over the mesh id, the node's key and the incarnation (72 bytes),
    /// each kind under its own domain. Whether the node is a member is [`Core::is_member`]'s.
    pub fn said(
        &self,
        said: Said,
        node: &[u8; 32],
        incarnation: u64,
        signature: &[u8; 64],
    ) -> bool {
        let domain = match said {
            Said::Runs => INCARNATION,
            Said::Leaves => LEAVING,
        };
        let signed = [
            domain,
            self.mesh.as_bytes(),
            node,
            &incarnation.to_be_bytes(),
        ]
        .concat();
        crate::record::verify(node, &signed, signature)
    }

    /// The mesh this core holds the records of, as it was made with ([`Core::new`]): what a
    /// machine handed a core checks it is of its own mesh by.
    pub const fn mesh(&self) -> MeshId {
        self.mesh
    }

    /// Who ended `key` (`spec/records.md`, section 7, "Ended keys"): each applied taking back that
    /// took a record binding it (ended it, or ended what it is about), with its issuer, ascending
    /// by record id. Empty while the key is not ended: a key never bound, one still a member's, or
    /// one whose grant fell with what it relied on but was never taken back itself (that key may
    /// be admitted again). A function of the set, so the same in every order of arrival; two
    /// takings back that both ended it (concurrent, each applied) are both named.
    pub fn ended(&self, key: &[u8; 32]) -> Vec<EndedBy> {
        let Some(res) = self.set.resolved() else {
            return Vec::new();
        };
        if !res.ended_keys.contains(key) {
            return Vec::new();
        }
        // What took each record binding the key: what ended it, and what ended what it is about.
        let mut takings: BTreeSet<RecordId> = BTreeSet::new();
        let mut seen: BTreeSet<RecordId> = BTreeSet::new();
        let mut stack: Vec<RecordId> = self.set.binding(key).copied().collect();
        while let Some(x) = stack.pop() {
            if !seen.insert(x) {
                continue;
            }
            takings.extend(res.ended_by.get(&x).into_iter().flatten().copied());
            stack.extend(
                self.set
                    .get(&x)
                    .into_iter()
                    .flat_map(|h| h.about.iter().copied()),
            );
        }
        takings
            .into_iter()
            .filter_map(|t| {
                let held = self.set.get(&t)?;
                let iss = held.record.claims.iss?.id;
                let by = if iss == res.view.owner {
                    Taker::Owner
                } else if iss == node_id(self.mesh, &held.record.kid) {
                    Taker::Node(held.record.kid)
                } else {
                    Taker::Principal(iss.0)
                };
                Some(EndedBy { record: t, by })
            })
            .collect()
    }

    /// The owner key the mesh's seed states, once the box holds the seed: what the store's path
    /// checks the owner's signed requests by until rung W3 asks this core instead (`spec/hook.md`,
    /// section 1). A fact of the seed, not an answer.
    pub fn owner_key(&self) -> Option<[u8; 32]> {
        let seed = self.set.get(&RecordId(self.mesh.0))?;
        match seed.record.claims.cnf {
            Some(crate::record::CoseKey::Ed25519(key)) => Some(key),
            _ => None,
        }
    }

    /// The record set's heads, ascending: the records no other record names as a parent, which
    /// a record made now names as its parents (`spec/records.md`, section 5).
    pub fn heads(&self) -> Vec<RecordId> {
        self.set.heads()
    }

    /// The membership closure's heads, ascending: the parents of a record of the closure made
    /// now (a membership grant, a taking back of membership grants), whose parents are in the
    /// closure only (`spec/records.md`, section 5).
    pub fn membership_heads(&self) -> Vec<RecordId> {
        self.set.closure_heads()
    }

    /// An invite of this core's node, its token `token` (16 bytes of the node's random source),
    /// on the set's heads (`spec/records.md`, section 4, kind 13): `None` unless the node is a
    /// member, since only a member's invite admits.
    pub fn invite(&self, token: [u8; 16]) -> Option<Invite> {
        if !self.is_member(&self.node.public()) {
            return None;
        }
        let record = Issuer::node(self.mesh, &*self.node).invite(token, &self.set.heads());
        Invite::new(self.mesh, record).ok()
    }

    /// A join from the peer whose link proved `key`, with the invite it presented, as received
    /// (decision 0081, "Joining"): this core's node admits the key by a membership grant under
    /// that invite, on the membership closure's heads, and inserts it; whether the grant is
    /// admissible is `insert`'s rule 4 (`spec/records.md`, section 6). A refusal's reason is what
    /// [`JoinCode::of`] carries back, and its line names the key.
    pub fn join(&mut self, key: &[u8; 32], invite: &[u8]) -> Result<Joined, NotInserted> {
        if !self.is_member(&self.node.public()) {
            return Err(NotInserted::join(key, Reason::NotAMember));
        }
        if self.is_member(key) {
            return Ok(Joined::Member);
        }
        let grant = Issuer::node(self.mesh, &*self.node).membership(
            *key,
            Some(invite.to_vec()),
            &self.set.closure_heads(),
        );
        match self.insert(&grant) {
            Ok(Inserted::New(id)) => Ok(Joined::Admitted { id, record: grant }),
            // The same grant, made before and held, that does not count the key: it is ended.
            Ok(_) => Err(NotInserted::join(key, Reason::EndedKey)),
            Err(no) => Err(NotInserted::join(key, no.reason())),
        }
    }

    /// The box was in step with another member as of `at`, its own wall clock's reading
    /// (`spec/freshness.md`). The core keeps the latest it was given, not the last: a peer on a
    /// slow link echoes an older beat than a near one, and its word sets nothing back. The box's
    /// wall clock does not go back while it runs (`bramble-native-host` steps it only forward),
    /// so the larger reading is the later moment.
    pub fn in_step(&mut self, at: Millis) {
        self.in_step = Some(self.in_step.map_or(at, |t| t.max(at)));
    }

    /// As of when the box was last in step with another member, as [`Core::in_step`] keeps it:
    /// what a fresh grant is judged by. `None`: never since its start.
    pub fn last_in_step(&self) -> Option<Millis> {
        self.in_step
    }

    /// Whether the box is incomplete: it was given a record of a profile the mesh states and it
    /// does not know (a core that knows the profile, after a restart with a newer one, holds it;
    /// a taking back of the statement ends it too); or a value it read back at its start did not
    /// enter, until the record whose id its key is does ([`Core::restore`]).
    pub fn incomplete(&self) -> bool {
        !self.unread.is_empty() || (!self.lacking.is_empty() && self.profile_stated())
    }

    /// The records a box kept, read back at its start (decision 0081, section 3): each value as
    /// it was kept, under its key's bytes after the node's prefix (the record's id), in any order
    /// and in one call. It inserts them parents first, so that restoring in any order is
    /// inserting in canonical order, and opens each once. A line for each value that did not
    /// enter, to write at once: `access restore no key=<16> reason=<word>`, with ` incomplete=yes`
    /// for a value that is no record, not its key's (`not-its-key`), or whose parents were not
    /// read back: the box lacks a record it held, which may be a taking back, so it is incomplete
    /// until that record enters (a key that is no id, until the next start). A record that is not
    /// admissible is refused as `insert` refuses it, and changes nothing else.
    pub fn restore<'a>(
        &mut self,
        kept: impl IntoIterator<Item = (&'a [u8], &'a [u8])>,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        let mut opened: BTreeMap<RecordId, Record> = BTreeMap::new();
        for (key, value) in kept {
            let read = match <[u8; 32]>::try_from(key) {
                Err(_) => Err(Reason::NotItsKey),
                Ok(id) => match crate::record::open(value, Some(self.mesh)) {
                    Ok(r) if r.id.0 == id => Ok(r),
                    Ok(_) => Err(Reason::NotItsKey),
                    Err(u) => Err(reason(&Refused::Unsealed(u))),
                },
            };
            match read {
                Ok(r) => {
                    opened.insert(r.id, r);
                }
                Err(why) => lines.push(self.unread(key, why)),
            }
        }
        for id in restore_order(&self.set, &opened) {
            let Some(record) = opened.remove(&id) else {
                continue;
            };
            match self.set.insert_opened(record) {
                Ok(_) => {
                    self.unread.remove(id.0.as_slice());
                }
                Err(Refused::Missing(_)) => {
                    lines.push(self.unread(&id.0, Reason::MissingParents));
                }
                Err(refused) => lines.push(format!(
                    "access restore no key={} reason={}
",
                    crate::model::hex16(&id.0),
                    reason(&refused).word()
                )),
            }
        }
        self.asking = None;
        lines
    }

    /// A value read back that did not enter, kept until its record does; its line.
    fn unread(&mut self, key: &[u8], why: Reason) -> String {
        self.unread.insert(key.to_vec(), why);
        format!(
            "access restore no key={} reason={} incomplete=yes
",
            crate::model::hex(key.get(..8).unwrap_or(key)),
            why.word()
        )
    }

    /// The conflicts its records hold, one line each (`spec/records.md`, section 7): those of
    /// resolution, then each secret whose versions that stand did not see each other,
    /// `access conflict version=<secret> records=<id>,… current=<id>`.
    pub fn conflicts(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .set
            .resolved()
            .map(|r| r.conflicts.iter().map(|c| c.line()).collect())
            .unwrap_or_default();
        for secret in self.set.versioned() {
            let latest = self.latest_versions(secret);
            if let ([_, _, ..], Some(current)) = (latest.as_slice(), latest.first()) {
                let mut ids: Vec<[u8; 32]> = latest.iter().map(|h| h.record.id.0).collect();
                ids.sort_unstable();
                let ids: Vec<String> = ids.iter().map(crate::model::hex16).collect();
                lines.push(format!(
                    "access conflict version={} records={} current={}\n",
                    crate::model::hex16(secret),
                    ids.join(","),
                    crate::model::hex16(&current.record.id.0)
                ));
            }
        }
        lines
    }

    /// The versions of `secret` that stand (are effective) and that no other that stands has in
    /// its past, first the current one: by the issuer's rank, then by record id (`spec/records.md`,
    /// section 7, "Versions of a secret").
    fn latest_versions(&self, secret: &[u8; 32]) -> Vec<&Held> {
        let Some(res) = self.set.resolved() else {
            return Vec::new();
        };
        let standing: Vec<&Held> = self
            .set
            .versions_of(secret)
            .filter(|id| res.effective.contains(id))
            .filter_map(|id| self.set.get(id))
            .collect();
        let mut latest: Vec<&Held> = standing
            .iter()
            .filter(|h| {
                !standing.iter().any(|o| {
                    o.record.id != h.record.id && self.set.in_past(&o.record.id, &h.record.id)
                })
            })
            .copied()
            .collect();
        latest.sort_unstable_by_key(|h| (h.rank, h.record.id));
        latest
    }

    /// The current version of the secret `secret` names (`spec/delivery.md`, section 4, "Which
    /// version"): what the box should fetch and open. `None` while no version of it stands.
    pub fn version(&mut self, secret: Named<'_>) -> Option<SecretVersion> {
        let view = self.view();
        let found = secret_of(&view, &secret).and_then(|(_, id)| {
            let latest = self.latest_versions(&id);
            let h = latest.first()?;
            let v = h.record.claims.version?;
            Some(SecretVersion {
                number: v.number,
                id: h.record.id,
                value_id: v.value,
            })
        });
        self.asking = Some(view);
        found
    }

    /// The box's own addresses, in place of those it had (an address its network gave it
    /// changed): a signed `Host` must name one of them (`spec/adapters.md`, section 1, rule 5).
    pub fn addresses(&mut self, addresses: Addresses) {
        self.addresses = addresses;
    }

    /// Its record set, for a test to compare two cores by.
    #[cfg(test)]
    pub(crate) fn set(&self) -> &RecordSet {
        &self.set
    }

    /// A once-only memory that holds at most `n`, to see it full.
    #[cfg(test)]
    pub(crate) fn once_at_most(&mut self, n: usize) {
        self.once.at_most = n;
    }

    /// The node's local grants, in place of those it gave before.
    pub fn local_grants(&mut self, grants: LocalGrants) {
        self.local = grants;
        self.asking = None;
    }

    /// The node started `instance`: its credential, made of 32 bytes of the node's random
    /// source, stands for its service on this box until [`Core::stopped`]. A port it is plugged
    /// in at is its alone: an instance started there before no longer is.
    pub fn started(&mut self, instance: Instance, random: [u8; 32]) -> InstanceCredential {
        for r in self.running.values_mut() {
            r.instance.ports.retain(|p| !instance.ports.contains(p));
        }
        let secret = crate::model::hex(&random);
        let id = instance.name.0.clone();
        self.running.insert(
            instance.name.clone(),
            Running {
                instance,
                secret: secret.clone(),
            },
        );
        self.asking = None;
        InstanceCredential { id, secret }
    }

    /// Whether the node said that `instance` runs, and not since that it stopped.
    pub fn runs(&self, instance: &InstanceName) -> bool {
        self.running.contains_key(instance)
    }

    /// The node stopped `instance`: its credential and its ports stand for nothing from now.
    pub fn stopped(&mut self, instance: &InstanceName) {
        self.running.remove(instance);
        self.asking = None;
    }

    /// An instance statement for `instance` at `now` (`spec/credentials.md`, section 4), as the
    /// field `bramble-instance` carries it: kind 15, signed by the node, for 600 s. `None` if
    /// the instance does not run or has no key of its own.
    pub fn statement(&mut self, now: Millis, instance: &InstanceName) -> Option<String> {
        let view = self.view();
        let r = self.running.get(instance)?;
        let key = r.instance.key?;
        let (_, service, _) = service_named(&view, &r.instance.scope, &r.instance.service)?;
        let iat = now / 1_000;
        let bytes = Issuer::node(self.mesh, &*self.node).instance(
            service,
            key,
            instance.as_str(),
            iat,
            iat.saturating_add(crate::handed::STATEMENT_LIFE),
            &self.set.heads(),
        );
        self.asking = Some(view);
        Some(crate::b64::encode_url(&bytes))
    }

    /// The view asks read, made if it is not.
    fn view(&mut self) -> View {
        match self.asking.take() {
            Some(v) => v,
            None => self.asking_view(),
        }
    }

    fn asking_view(&self) -> View {
        self.view_of(self.set.resolved())
    }

    /// The view of a resolution, with the instances running here and the node's local grants.
    fn view_of(&self, resolved: Option<&crate::resolve::Resolution>) -> View {
        // Before its seed, a box holds no authority of the mesh at all, not even the standing
        // grants; its node's local grants stand.
        let mut v = match resolved {
            Some(r) => r.view.clone(),
            None => {
                let mut v = View::rooted(self.mesh);
                v.grants.clear();
                v
            }
        };
        for r in self.running.values() {
            let _ = ensure_service(&mut v, &r.instance.scope, &r.instance.service);
        }
        let node = v.principal(node_id(self.mesh, &self.node.public()));
        for g in &self.local.grants {
            let subject = match &g.subject {
                LocalSubject::Service(scope, service) => {
                    match ensure_service(&mut v, scope, service) {
                        Some(service) => Subject::Principal(service),
                        None => continue,
                    }
                }
                LocalSubject::AtThisMachine => Subject::Anyone,
            };
            if let Some(grant) = local_grant(&v, g, subject, node) {
                v.local_grant(grant);
            }
        }
        v
    }

    /// Answers an ask at `now`: who asks from its evidence, its port and a context handed on,
    /// then the grants.
    pub fn ask(&mut self, now: Millis, ask: &Ask<'_>) -> Answer {
        let view = self.view();
        let answer = self.answer(&view, now, ask);
        self.asking = Some(view);
        answer
    }

    /// The running instance plugged in at the ask's port, if any.
    fn at_port(&self, ask: &Ask<'_>) -> Option<&Running> {
        let port: Port = ask.facts.iter().find_map(|f| match *f {
            Fact::Port(p) => Some(p),
            _ => None,
        })?;
        self.running
            .values()
            .find(|r| r.instance.ports.contains(&port))
    }

    fn answer(&mut self, view: &View, now: Millis, ask: &Ask<'_>) -> Answer {
        let nobody = Context::of(Caller::Anyone);
        let refuse = |why: Why, words: &str| {
            refused(
                view,
                &nobody,
                ask,
                Code::BadCredential(why),
                words.to_owned(),
                None,
            )
        };
        let verified = match ask.evidence {
            [] => None,
            [e] => {
                let running = &self.running;
                let secret = |id: &str| {
                    InstanceName::new(id)
                        .and_then(|n| running.get(&n))
                        .map(|r| r.secret.clone())
                };
                let checking = Checking {
                    view,
                    now,
                    point: ask.point,
                    node: self.node.public(),
                    addresses: &self.addresses,
                    secret: &secret,
                };
                match verify_evidence(e, &checking) {
                    Ok(v) => Some(v),
                    Err(Bad { why, words }) => return refuse(why, &words),
                }
            }
            _ => {
                return refuse(
                    Why::Malformed,
                    "an ask carries one evidence at most: who asks must never be in doubt",
                );
            }
        };
        let of = |r: &Running| -> (Caller, Option<String>) {
            let caller = service_named(view, &r.instance.scope, &r.instance.service)
                .map_or(Caller::Anyone, |(_, id, _)| {
                    Caller::Principal(view.principal(id))
                });
            (caller, Some(r.instance.name.0.clone()))
        };
        // Who presents the ask, and the instance of this box it is, if it is one.
        let (caller, instance, here) = match verified.as_ref().map(|v| &v.proved) {
            Some(Proved::Principal(p)) => (Caller::Principal(*p), None, None),
            Some(Proved::Instance(name)) => {
                match InstanceName::new(name).and_then(|n| self.running.get(&n)) {
                    Some(r) => {
                        let (c, i) = of(r);
                        (c, i.clone(), i)
                    }
                    None => return refuse(Why::UnknownKey, "the instance no longer runs"),
                }
            }
            Some(Proved::Stated(service, name)) => {
                (Caller::Principal(*service), Some(name.clone()), None)
            }
            Some(Proved::Nobody) | None => match self.at_port(ask) {
                Some(r) => {
                    let (c, i) = of(r);
                    (c, i.clone(), i)
                }
                None => (Caller::Anyone, None, None),
            },
        };
        // The earliest end of what says who asks: what lasts is asked about again by then.
        let mut ends = verified.as_ref().and_then(|v| v.ends);
        let ctx = match ask.handed {
            Some(field) => match crate::handed::take(
                field,
                view,
                &self.set,
                &self.node.public(),
                here.as_deref(),
                now,
            ) {
                Ok((c, end)) => {
                    ends = Some(ends.map_or(end, |e| e.min(end)));
                    c
                }
                Err(b) => return refuse(b.why, &b.words),
            },
            None => {
                let under = verified.as_ref().and_then(|v| v.under);
                Context {
                    caller,
                    instance,
                    on_behalf_of: under
                        .and_then(|d| view.delegations.get(&d))
                        .map(|d| d.issuer),
                    delegation: under,
                }
            }
        };
        if let Some((hash, until, dated)) = verified.as_ref().and_then(|v| v.once) {
            if dated <= self.start_s {
                return refuse(
                    Why::BeforeStart,
                    "the signature is dated at or before this box started: sign it again",
                );
            }
            match self.once.take(hash, until, now) {
                Ok(()) => {}
                Err(NotTaken::Again) => {
                    return refuse(Why::TakenOnce, "this signature was taken already");
                }
                Err(NotTaken::Full(free)) => {
                    let s = free.saturating_sub(now).div_ceil(1_000).max(1);
                    let s = u32::try_from(s).unwrap_or(u32::MAX);
                    return refused(
                        view,
                        &nobody,
                        ask,
                        Code::Condition(Which::Rate),
                        format!(
                            "this box remembers as many signatures as it can hold; try again in {s} s"
                        ),
                        Some(s),
                    );
                }
            }
        }
        let mut answer = self.judge(view, &ctx, now, ask);
        if let (Validity::Until(until), Some(end)) = (answer.valid, ends) {
            answer.valid = Validity::Until(until.min(end));
        }
        if answer.allowed()
            && let Some(opens) = self.opens(&ask.resource)
            && let Some(opened) = crate::opened::opened(&opens.key, ask.facts, now)
        {
            let words = opens.by.words();
            // The ticket goes once, now that nothing else is in its way.
            if let Some((made, until)) = opened.ticket {
                let again = |why| refuse(why, words);
                if made < self.start {
                    return again(Why::BeforeStart);
                }
                let mut hash = Sha256::new();
                hash.update(b"bramble-access page ticket\0");
                hash.update(made.to_be_bytes());
                if self.once.take(hash.finalize().into(), until, now).is_err() {
                    return again(Why::TakenOnce);
                }
            }
            answer.entry = opened.entry;
        }
        if answer.allowed() {
            answer.terms.content_sha256 = verified.as_ref().and_then(|v| v.content_sha256);
            let hand_to = ask.facts.iter().find_map(|f| match *f {
                Fact::HandTo {
                    node,
                    instance,
                    nonce,
                } => Some((node, instance, nonce)),
                _ => None,
            });
            if let Some((node, instance, nonce)) = hand_to {
                let issuer = Issuer::node(self.mesh, &*self.node);
                answer.handed = Some(crate::handed::make(
                    &issuer,
                    &ctx,
                    &node,
                    instance,
                    now,
                    nonce,
                    &self.set.heads(),
                ));
            }
        }
        answer
    }

    /// What opens this page of the box's own, if it is one.
    fn opens(&self, asked: &Named<'_>) -> Option<&crate::opened::Opens> {
        let (Some("system"), "service", NamedId::Text(id), None) =
            (asked.scope, asked.kind, asked.id, asked.subresource)
        else {
            return None;
        };
        let its = |g: &&LocalGrant| matches!(&g.resource, Some(LocalId::Text(t)) if t == id);
        self.local
            .grants
            .iter()
            .filter(its)
            .find_map(|g| g.opened.as_ref())
    }

    /// Answers an ask whose context is made already (the tests judge contexts directly).
    #[cfg(test)]
    pub(crate) fn ask_as(&mut self, ctx: &Context, now: Millis, ask: &Ask<'_>) -> Answer {
        let view = self.view();
        let answer = self.judge(&view, ctx, now, ask);
        self.asking = Some(view);
        answer
    }

    /// Seals a secret's value to its recipients (`spec/delivery.md`, section 4), in one call: a
    /// sealed value, kind 16, signed by `writer`, to be kept outside the record set; and the
    /// secret's next version, kind 11, signed by `writer` on the set's heads and naming the sealed
    /// value, inserted into this core (to keep and spread as any record). The writer is asked
    /// `write` on the secret; each principal that states a key of `to` is asked `read` on it, and
    /// a key no principal holds in use (unknown, or taken back) is refused. `random` is 32 bytes
    /// the caller draws, from which the content key and each recipient's ephemeral key come.
    pub fn seal(
        &mut self,
        now: Millis,
        writer: &dyn Sign,
        what: &ToSeal<'_>,
        random: [u8; 32],
    ) -> Outcome<Sealed> {
        let view = self.view();
        let outcome = self.sealing(&view, now, writer, what, &random);
        // A version inserted is a record new to the set: the view is made again at the next ask.
        if outcome.result.is_err() {
            self.asking = Some(view);
        }
        outcome
    }

    fn sealing(
        &mut self,
        view: &View,
        now: Millis,
        writer: &dyn Sign,
        what: &ToSeal<'_>,
        random: &[u8; 32],
    ) -> Outcome<Sealed> {
        let mut lines = Vec::new();
        let write = secret_ask("write", what.secret);
        let nobody = Context::of(Caller::Anyone);
        let p = match view.credential(&writer.public(), now) {
            Ok(of) => of.principal,
            Err(NoCredential::Unknown) => {
                let words = "the writer's key is no credential this box knows";
                return refuse(&mut lines, view, &nobody, &write, Why::UnknownKey, words);
            }
            Err(NoCredential::Ended) => {
                let words = "the writer's credential has ended: its binding stated until when it \
                             counts";
                return refuse(&mut lines, view, &nobody, &write, Why::Clock, words);
            }
        };
        let ctx = Context::of(Caller::Principal(view.principal(p)));
        let answer = self.judge(view, &ctx, now, &write);
        if let Some(out) = said(&mut lines, answer) {
            return out;
        }
        let Some((scope, secret)) = secret_of(view, &what.secret) else {
            let words = "a value is sealed to a stated secret, named by its id or its name";
            return refuse(&mut lines, view, &ctx, &write, Why::Malformed, words);
        };
        if what.to.is_empty() {
            let words = "a sealed value has one recipient at least";
            return refuse(&mut lines, view, &ctx, &write, Why::Malformed, words);
        }
        let keys: BTreeSet<[u8; 32]> = what.to.iter().copied().collect();
        let keys: Vec<[u8; 32]> = keys.into_iter().collect();
        let read = secret_ask("read", what.secret);
        for key in &keys {
            let holders = match sealing_holders(view, key, now) {
                Ok(holders) => holders,
                Err(NoCredential::Unknown) => {
                    let words = format!(
                        "sealing key {} is not one in use: unknown, or taken back",
                        crate::model::hex16(key)
                    );
                    return refuse(&mut lines, view, &ctx, &write, Why::UnknownKey, &words);
                }
                Err(NoCredential::Ended) => {
                    let words = format!(
                        "sealing key {} is not one in use: the credential that states it has ended",
                        crate::model::hex16(key)
                    );
                    return refuse(&mut lines, view, &ctx, &write, Why::Clock, &words);
                }
            };
            for holder in holders {
                let theirs = Context::of(Caller::Principal(view.principal(holder)));
                if let Some(out) = said(&mut lines, self.consult(view, &theirs, now, &read)) {
                    return out;
                }
            }
        }
        // One more than the highest version of the secret the box holds: the version's past is
        // every record held, since it is made on the set's heads.
        let number = self
            .set
            .versions_of(&secret)
            .filter_map(|id| self.set.get(id)?.record.claims.version)
            .map(|v| v.number)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let Some(seal) = crate::sealed::seal(self.mesh, &secret, number, what.value, &keys, random)
        else {
            let words = "a recipient's sealing key is of small order: nothing can be sealed to it";
            return refuse(&mut lines, view, &ctx, &write, Why::Malformed, words);
        };
        let issuer = Issuer {
            mesh: self.mesh,
            id: p,
            key: writer,
        };
        let heads = self.set.heads();
        let iat = now / 1_000;
        let value = issuer.sealed(secret, seal, iat, &heads);
        let value_id = match crate::record::open_sealed(&value, self.mesh) {
            Ok(r) => r.id,
            Err(_) => {
                let words = "the writer's signer gave no signature that holds";
                return refuse(&mut lines, view, &ctx, &write, Why::Signature, words);
            }
        };
        let record = issuer.secret_version(scope, secret, number, value_id, iat, &heads);
        let id = match self.insert(&record) {
            Ok(Inserted::New(id) | Inserted::Held(id) | Inserted::Lower(id)) => id,
            Err(no) => {
                let words = format!("the secret's version was not taken: {}", no.reason().word());
                return refuse(&mut lines, view, &ctx, &write, Why::Malformed, &words);
            }
        };
        Outcome {
            lines,
            result: Ok(Sealed {
                number,
                id,
                record,
                value_id,
                value,
            }),
        }
    }

    /// Opens a sealed value (kind 16) of the secret `secret` for the holder of one of its
    /// recipients' sealing keys (`spec/delivery.md`, section 4). The principal that states the
    /// holder's key is asked `read` on the secret, and a taking back this box has seen stops the
    /// next opening. The value opens only where its version (kind 11) is held and stands: its
    /// writer could write it by the model's own rule, a taking back that saw the version leaving it
    /// standing (seen stays) and one beside it or before it not.
    pub fn open(
        &mut self,
        now: Millis,
        secret: Named<'_>,
        sealed: &[u8],
        holder: &dyn Agree,
    ) -> Outcome<SecretValue> {
        let view = self.view();
        let outcome = self.opening(&view, now, secret, sealed, holder);
        self.asking = Some(view);
        outcome
    }

    fn opening(
        &mut self,
        view: &View,
        now: Millis,
        named: Named<'_>,
        sealed: &[u8],
        holder: &dyn Agree,
    ) -> Outcome<SecretValue> {
        let mut lines = Vec::new();
        let read = secret_ask("read", named);
        let nobody = Context::of(Caller::Anyone);
        let key = holder.public();
        let holders = sealing_holders(view, &key, now);
        let (why, words) = match holders.as_deref() {
            Ok([_]) => (Why::UnknownKey, ""),
            Ok(_) => (
                Why::UnknownKey,
                "this sealing key is stated by more than one principal: it opens nothing",
            ),
            Err(NoCredential::Unknown) => (
                Why::UnknownKey,
                "this sealing key is not one in use: unknown, or taken back",
            ),
            Err(NoCredential::Ended) => (
                Why::Clock,
                "this sealing key is not one in use: the credential that states it has ended",
            ),
        };
        let Ok([p]) = holders.as_deref() else {
            return refuse(&mut lines, view, &nobody, &read, why, words);
        };
        let ctx = Context::of(Caller::Principal(view.principal(*p)));
        let answer = self.judge(view, &ctx, now, &read);
        if let Some(out) = said(&mut lines, answer) {
            return out;
        }
        let record = match crate::record::open_sealed(sealed, self.mesh) {
            Ok(r) => r,
            Err(e) => {
                let (why, words) = match e {
                    Unsealed::Signature => {
                        (Why::Signature, "the sealed value's signature does not hold")
                    }
                    _ => (Why::Malformed, "the sealed value cannot be read"),
                };
                return refuse(&mut lines, view, &ctx, &read, why, words);
            }
        };
        let of_this = secret_of(view, &named).map(|(_, id)| id).filter(|id| {
            matches!(record.claims.sub, Some(SubjectText::Who(w)) if w.mesh.is_none() && w.id.0 == *id)
        });
        let (Some(secret), Some(seal)) = (of_this, record.claims.seal.as_ref()) else {
            let words = "the sealed value is not of this secret";
            return refuse(&mut lines, view, &ctx, &read, Why::Malformed, words);
        };
        // Its version: the records of kind 11 that name it, by its own writer and number.
        let named_it: Vec<&Held> = self
            .set
            .versions_of(&secret)
            .filter_map(|id| self.set.get(id))
            .filter(|h| {
                h.record
                    .claims
                    .version
                    .is_some_and(|v| v.value == record.id)
            })
            .collect();
        if named_it.is_empty() {
            let words = "the sealed value's version is not held here yet: ask again once the \
                         record set holds it";
            return refuse_as(&mut lines, view, &ctx, &read, Code::Incomplete, words);
        }
        let versions: Vec<&Held> = named_it
            .into_iter()
            .filter(|h| {
                h.record.kid == record.kid
                    && h.record.claims.iss == record.claims.iss
                    && h.record
                        .claims
                        .version
                        .is_some_and(|v| v.number == seal.version)
            })
            .collect();
        if versions.is_empty() {
            let words = "the sealed value is not the one its version names: another writer or \
                         another number";
            return refuse(&mut lines, view, &ctx, &read, Why::Malformed, words);
        }
        let stands = self
            .set
            .resolved()
            .is_some_and(|r| versions.iter().any(|h| r.effective.contains(&h.record.id)));
        if !stands {
            // Its writer could not write it, by the model's own rule: in the words of a refused
            // `write`, the writer's.
            let write = secret_ask("write", named);
            let writer = record
                .claims
                .iss
                .map_or(Caller::Anyone, |w| Caller::Principal(view.principal(w.id)));
            let words = format!(
                "version {} of the secret does not stand here: its writer's `write` on it, or its \
                 key, was taken back before it was written or beside it",
                seal.version
            );
            let writer = Context::of(writer);
            return refuse_as(&mut lines, view, &writer, &write, Code::NotGranted, &words);
        }
        match crate::sealed::open(self.mesh, &secret, seal, holder) {
            Ok(value) => Outcome {
                lines,
                result: Ok(value),
            },
            Err(_) => {
                let words = "the sealed value does not open with this sealing key";
                refuse(&mut lines, view, &ctx, &read, Why::Malformed, words)
            }
        }
    }

    /// The grants' answer for `ctx`, on a box that may be incomplete; a yes counted.
    fn judge(&mut self, view: &View, ctx: &Context, now: Millis, ask: &Ask<'_>) -> Answer {
        let answer = self.consult(view, ctx, now, ask);
        if answer.allowed() {
            for id in &answer.counted {
                self.yeses.entry(*id).or_default().push(now);
            }
        }
        answer
    }

    /// The same, a yes not counted: what is asked of a principal that does not ask itself (a
    /// recipient sealed to).
    fn consult(&self, view: &View, ctx: &Context, now: Millis, ask: &Ask<'_>) -> Answer {
        let none = BTreeMap::new();
        let stated = self.set.resolved().map_or(&none, |r| &r.stated);
        let tally = Counted {
            yeses: &self.yeses,
            stated,
        };
        let moment = Moment {
            now,
            in_step: self.in_step,
            tally: &tally,
        };
        let mut answer = evaluate(view, ctx, ask, &moment);
        if self.incomplete() {
            answer = incomplete(
                view,
                ctx,
                ask,
                answer,
                "a record of a profile the mesh states and this box does not know",
            );
        }
        answer
    }
}

/// An ask of the secret manager on a secret.
fn secret_ask<'a>(action: &'a str, secret: Named<'a>) -> Ask<'a> {
    Ask {
        point: Point::Secrets,
        evidence: &[],
        handed: None,
        action,
        resource: secret,
        facts: &[],
    }
}

/// The scope and the id of the stated secret `named` names, if it names one.
fn secret_of(view: &View, named: &Named<'_>) -> Option<(ScopeId, [u8; 32])> {
    match resolve(view, named) {
        Resolved::One(Resource {
            kind: Kind::System(SystemKind::Secret),
            id: ResourceId::Bytes(id),
            sub: None,
            ..
        }) => view
            .secrets
            .keys()
            .find(|(_, s)| *s == ResourceId::Bytes(id))
            .map(|(scope, _)| (*scope, id)),
        _ => None,
    }
}

/// The principals that state `key` as a sealing key in use at `now`: under a credential that has
/// not ended.
fn sealing_holders(
    view: &View,
    key: &[u8; 32],
    now: Millis,
) -> Result<Vec<PrincipalId>, NoCredential> {
    let mut held = BTreeSet::new();
    let mut none = NoCredential::Unknown;
    for ((p, kid), _) in view.sealing.iter().filter(|(_, x)| *x == key) {
        match view.credential(kid, now) {
            Ok(_) => {
                held.insert(*p);
            }
            Err(why) => none = why,
        }
    }
    if held.is_empty() {
        return Err(none);
    }
    Ok(held.into_iter().collect())
}

/// Keeps `answer`'s line; for a no, the outcome that ends there.
fn said<T>(lines: &mut Vec<String>, answer: Answer) -> Option<Outcome<T>> {
    if let Some(line) = &answer.line {
        lines.push(line.clone());
    }
    let refusal = answer.refusal?;
    Some(Outcome {
        lines: core::mem::take(lines),
        result: Err(refusal),
    })
}

/// A refusal of the core's own, as a credential that does not check is refused.
fn refuse<T>(
    lines: &mut Vec<String>,
    view: &View,
    ctx: &Context,
    ask: &Ask<'_>,
    why: Why,
    words: &str,
) -> Outcome<T> {
    refuse_as(lines, view, ctx, ask, Code::BadCredential(why), words)
}

/// The same, of any code.
fn refuse_as<T>(
    lines: &mut Vec<String>,
    view: &View,
    ctx: &Context,
    ask: &Ask<'_>,
    code: Code,
    words: &str,
) -> Outcome<T> {
    let answer = refused(view, ctx, ask, code, words.to_owned(), None);
    lines.extend(answer.line);
    let refusal = answer.refusal.unwrap_or(Refusal {
        code,
        words: words.to_owned(),
        missing: String::from(code.missing()),
        retry_after: None,
    });
    Outcome {
        lines: core::mem::take(lines),
        result: Err(refusal),
    }
}

/// The counts of a box: the yeses under each grant, and the stated things of each kind.
struct Counted<'a> {
    yeses: &'a BTreeMap<RecordId, Vec<Millis>>,
    stated: &'a BTreeMap<[u8; 32], (crate::model::SystemKind, Option<crate::model::ScopeId>)>,
}

impl Tally for Counted<'_> {
    fn yeses(&self, grant: RecordId, since: Millis) -> (u32, Option<Millis>) {
        let held: Vec<Millis> = self
            .yeses
            .get(&grant)
            .map(|t| t.iter().copied().filter(|&t| t >= since).collect())
            .unwrap_or_default();
        (
            u32::try_from(held.len()).unwrap_or(u32::MAX),
            held.iter().copied().min(),
        )
    }

    /// The stated things of the resource's kind in its scope, the one asked included. What is
    /// not stated by a record (a deployment, until rung W4) the core does not count: the asked
    /// one alone.
    fn count(&self, resource: &Resource) -> u32 {
        let crate::model::Kind::System(kind) = resource.kind else {
            return 1;
        };
        let held = self
            .stated
            .values()
            .filter(|(k, s)| *k == kind && *s == resource.scope)
            .count();
        let asked_is_held =
            matches!(resource.id, ResourceId::Bytes(b) if self.stated.contains_key(&b));
        let n = if asked_is_held {
            held
        } else {
            held.saturating_add(1)
        };
        u32::try_from(n).unwrap_or(u32::MAX)
    }
}
