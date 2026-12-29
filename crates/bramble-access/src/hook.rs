//! The hook (`spec/hook.md`, section 1): what an enforcement point hands the access core, and
//! what it gets back.
//!
//! A point builds an [`Ask`] from what arrived and the facts it knows for certain, and carries
//! out the [`Answer`]: it lets the thing through within the answer's [`Terms`], or refuses in the
//! [`Refusal`]'s words and status, and writes the answer's line. [`Answer`], [`Permit`],
//! [`Spent`] and [`Refusal`] have no public constructor: a point cannot make a yes, and an
//! operation that takes a [`Spent`] cannot be reached without asking (`spec/enforcement.md`,
//! section 7, check 3).
//!
//! [`Core`] holds a box's records of its mesh (`spec/records.md`): it takes their bytes, checks
//! and resolves them, gives them to peers as it received them, and answers an [`Ask`] over what
//! they resolve to. It makes who asks from the ask's evidence (`spec/adapters.md`), the port
//! its node started an instance at, and a context an earlier answer handed on
//! (`spec/credentials.md`); a point never names a principal.

pub use crate::access::{
    Addresses, Core, Digest, EndedBy, Inserted, JoinCode, Joined, Malformed, NotInserted, Reason,
    Reconciled, Said, Taker,
};
/// What a program that starts a box with a workbench states for its owner, who said nothing else: passed on as it is.
pub use crate::grant::WORKBENCH_GRANT;
pub use crate::local::{
    BadLocalGrant, Instance, InstanceCredential, InstanceName, Limits, LocalGrants,
};
pub use crate::make::Issuer;
pub use crate::model::{MeshId, RecordId};
pub use crate::opened::{Entry, Opener, PageKey, Shown};
pub use crate::page::Page;
pub use crate::sealed::{Sealed, SecretVersion};
pub use crate::text::{Admission, BadText, Invite, JOIN_TAG, Records, join_tag};

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::net::IpAddr;

/// Milliseconds since 1970-01-01T00:00:00Z, by the box's clock, which its node gives the core.
pub type Millis = u64;

/// Which enforcement point asks (`spec/enforcement.md`, section 4). A line names it in kebab
/// case ([`Point::name`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Point {
    /// Link admission: a link between nodes, or a join.
    LinkAdmission,
    /// The tunnels' filters between sites.
    TunnelFilter,
    /// The box router, per device (layers 3 and 4).
    BoxRouter,
    /// The router's uplink (layer 4 out).
    Uplink,
    /// The layer 7 router, for a request in.
    Ingress,
    /// The layer 7 router, for a replica's request to another app.
    Between,
    /// The node's out side, for a request out.
    OutSide,
    /// The node's out side, for a `CONNECT`.
    ConnectOut,
    /// The app host before a supply.
    Supply,
    /// The fabric starting a box's device.
    StartDevice,
    /// A disk served to a device.
    Disk,
    /// The store interface.
    Store,
    /// Apply over HTTP.
    Apply,
    /// An image put.
    ImagePut,
    /// A box's console and `ctl`.
    Console,
    /// The secret manager.
    Secrets,
    /// A box's hardware.
    Hardware,
    /// An app's own objects, through the access interface.
    AppObjects,
}

impl Point {
    /// The point's name in a line: `link-admission`, `out-side`, `store`, ...
    pub fn name(self) -> &'static str {
        match self {
            Point::LinkAdmission => "link-admission",
            Point::TunnelFilter => "tunnel-filter",
            Point::BoxRouter => "box-router",
            Point::Uplink => "uplink",
            Point::Ingress => "ingress",
            Point::Between => "between",
            Point::OutSide => "out-side",
            Point::ConnectOut => "connect-out",
            Point::Supply => "supply",
            Point::StartDevice => "start-device",
            Point::Disk => "disk",
            Point::Store => "store",
            Point::Apply => "apply",
            Point::ImagePut => "image-put",
            Point::Console => "console",
            Point::Secrets => "secrets",
            Point::Hardware => "hardware",
            Point::AppObjects => "app-objects",
        }
    }
}

/// The listener or network a thing arrived through (the fact `via`, and the condition of that
/// name). Its words are `spec/records.md`'s, section 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Via {
    /// The LAN: a device of the household's network.
    Lan,
    /// A front on a site's LAN.
    Front,
    /// The box's system segment.
    System,
    /// The box's app segment.
    Apps,
    /// A link between nodes.
    Link,
    /// A box's console.
    Console,
    /// The loopback address of the machine the box runs on: its person's browser, and any other
    /// program there (decision 0092). A fact only: no record names it (`spec/records.md`, section 4).
    Loopback,
}

impl Via {
    /// Its word: `lan`, `front`, `system`, `apps`, `link`, `console`, `loopback`.
    pub fn word(self) -> &'static str {
        match self {
            Via::Lan => "lan",
            Via::Front => "front",
            Via::System => "system",
            Via::Apps => "apps",
            Via::Link => "link",
            Via::Console => "console",
            Via::Loopback => "loopback",
        }
    }

    /// The listener a record's word names: not `loopback`, which a box before decision 0092 would
    /// refuse, so that two boxes would hold different records.
    pub(crate) fn from_word(word: &str) -> Option<Via> {
        [
            Via::Lan,
            Via::Front,
            Via::System,
            Via::Apps,
            Via::Link,
            Via::Console,
        ]
        .into_iter()
        .find(|v| v.word() == word)
    }
}

/// A fabric port, or an address on a segment that its box binds to one device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Port {
    /// A port of the box's fabric.
    Fabric(u32),
    /// An address the box binds to one device and holds it to.
    Address(IpAddr),
}

/// The adapter whose evidence an ask carries (`spec/adapters.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Adapter {
    /// A request signed in S3's Signature Version 4 shape.
    Sigv4,
    /// HTTP Message Signatures (RFC 9421).
    HttpSig,
    /// A bearer token on an HTTP request (RFC 6750).
    Bearer,
    /// The authenticated transport's hellos and link proofs.
    LinkProof,
    /// A principal of another mesh, as its own mesh's records state it.
    MeshLink,
}

/// What arrived that claims who is asking, as it arrived: the point reads none of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence<'a> {
    /// The adapter that found it.
    pub adapter: Adapter,
    /// Its bytes, in the adapter's evidence form.
    pub bytes: &'a [u8],
}

/// The outcome of asking a person (`spec/secrets.md`, section 4): every way of not getting a yes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum AskingOutcome {
    /// The person said no.
    Refused,
    /// No answer within the bound.
    NoAnswer,
    /// An answer to another question.
    OtherAnswer,
    /// The asker went away.
    Gone,
}

impl AskingOutcome {
    fn word(self) -> &'static str {
        match self {
            AskingOutcome::Refused => "refused",
            AskingOutcome::NoAnswer => "no-answer",
            AskingOutcome::OtherAnswer => "other-answer",
            AskingOutcome::Gone => "gone",
        }
    }
}

/// What a point knows for certain and states in an ask (`spec/enforcement.md`, section 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Fact<'a> {
    /// The listener or network it arrived through.
    Via(Via),
    /// The port, or an address its box binds to a device.
    Port(Port),
    /// The request's method, as sent.
    Method(&'a str),
    /// What a request says of the page that made it ([`Page`]).
    Page(Page<'a>),
    /// What a request shows that opens a page of the box's own ([`Shown`]).
    Shown(Shown<'a>),
    /// The request body's length, when it is stated before the body.
    BodyLength(u64),
    /// Where a request out goes.
    Destination {
        /// `http`, `https` or `tunnel`.
        scheme: &'a str,
        /// The host, in lower case; an IPv6 address in brackets.
        host: &'a str,
        /// The port, always.
        port: u16,
        /// The path from its `/`, without the query.
        path: &'a str,
    },
    /// An image's hash, and the imports it declares.
    Image {
        /// The SHA-256 of the image's bytes.
        hash: [u8; 32],
        /// The interfaces it imports.
        imports: &'a [&'a str],
    },
    /// The image and replicas a Deployment names.
    Deployment {
        /// The SHA-256 of the image it runs.
        image: [u8; 32],
        /// How many replicas it asks for.
        replicas: u32,
    },
    /// A secret's name the caller gave.
    Secret(&'a str),
    /// The outcome of asking a person.
    Asking(AskingOutcome),
    /// What is asked for goes on until the point ends it (a call, a session, a route): a yes is
    /// [`Validity::Until`], and the point asks again then. A point that starts something that
    /// lasts states it; whatever starts it takes the yes spent and its [`Spent::until`].
    Lasts,
    /// The networks the machine is on, each an address of it and the prefix's length: what the
    /// kind `internet` leaves out beside the addresses that are never public. Not stated: not
    /// known, and no IPv6 address is let.
    Networks(&'a [(IpAddr, u8)]),
    /// The instance a yes is forwarded to, which the answer hands a context
    /// (`spec/credentials.md`, section 3): the node key of the box that runs it, its name there,
    /// and 16 random bytes of the node's for the context's `cti`.
    HandTo {
        /// The node key of the box that runs the instance.
        node: [u8; 32],
        /// The instance's name on that box.
        instance: &'a str,
        /// 16 bytes from the node's random source.
        nonce: [u8; 16],
    },
}

/// A resource's id as a point names it: a text (a name, a bucket's name, a destination's origin)
/// or 32 bytes (an image's hash, a node's id). The core resolves a name of a stated thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NamedId<'a> {
    /// A text: a name the core resolves, or a named thing's text id.
    Text(&'a str),
    /// 32 bytes: an id, a hash or a key.
    Bytes([u8; 32]),
}

/// A resource as a point names it (`spec/model.md`, section 3): names as they arrived.
///
/// `scope` is a scope's name (`system`, `default`, or a stated one), absent for the kinds in no
/// scope (`mesh`, `scope`, `user`, `group`). `kind` is a system kind's word (`bucket`) or an
/// app's kind as `<service>.<word>` (`noticeboard.note`). `subresource` is a path within it,
/// without a leading `/` (`notes/n1`); for a destination, the request's path without its `/` and
/// its query, absent for the path `/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Named<'a> {
    /// The scope's name, if the kind is in one.
    pub scope: Option<&'a str>,
    /// The kind's word.
    pub kind: &'a str,
    /// Its id or name.
    pub id: NamedId<'a>,
    /// A path within it.
    pub subresource: Option<&'a str>,
}

/// What a point hands the core.
///
/// There is no field for a principal: who asks is what the core makes of the evidence, a context
/// handed on, and the point's facts.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    /// Which point asks.
    pub point: Point,
    /// What arrived that claims who is asking.
    pub evidence: &'a [Evidence<'a>],
    /// A context an earlier answer handed on, as it arrived: the value of the field
    /// `bramble-context`, as received.
    pub handed: Option<&'a [u8]>,
    /// A system action's word (`read`), or an app's own (`pin`).
    pub action: &'a str,
    /// What it is asked on, as the point names it.
    pub resource: Named<'a>,
    /// What the point knows for certain.
    pub facts: &'a [Fact<'a>],
}

/// A secret's or a lease's name, as its resource is named in its scope.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SecretName(pub(crate) String);

impl SecretName {
    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A field of a request, by its name in lower case.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Field(pub(crate) String);

impl Field {
    /// The field's name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A set's name (`spec/secrets.md`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SetName(pub(crate) String);

impl SetName {
    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a point carries a yes out within. Absent: the core sets no bound there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Terms {
    /// How long to wait for an answer from where the request goes, in milliseconds.
    pub wait: Option<Millis>,
    /// The largest request body, in bytes.
    pub body: Option<u64>,
    /// The body the point must hold the request to.
    pub content_sha256: Option<[u8; 32]>,
    /// A secret to put on the request, and the field it fills.
    pub secret: Option<(SecretName, Field)>,
    /// A lease to put on the request, and the field it fills.
    pub lease: Option<(SecretName, Field)>,
    /// The caller's own fields to drop: those a secret or a lease fills.
    pub drop: Vec<Field>,
    /// The names to hand over at a start.
    pub set: Option<SetName>,
    // Reserved, not built (`spec/later.md`, section 3): `seal`, the secret to seal what is
    // written under. The struct is `non_exhaustive` so that adding it breaks no point. It waits
    // for encryption at rest (a sealing component composed before a box's disks, and a key for
    // them at a start); a sealed value (kind 16, [`crate::hook::Core::seal`]) is not it.
}

/// How long an answer stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Validity {
    /// For this thing only.
    Once,
    /// Until this time: for an operation that lasts (a route, a tunnel, a session) and a table
    /// a point programs from answers; the point asks again then (`spec/hook.md`, section 1).
    Until(Millis),
}

/// Why a credential was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Why {
    /// The key is no credential the core knows.
    UnknownKey,
    /// The signature does not hold.
    Signature,
    /// It is dated too far from the box's clock.
    Clock,
    /// It was taken before.
    TakenOnce,
    /// It is dated at or before the box started.
    BeforeStart,
    /// It cannot be read.
    Malformed,
}

/// The condition that did not hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Which {
    /// The grant has ended.
    Until,
    /// The grant has not begun.
    NotBefore,
    /// The box was not in step with another member recently enough.
    Fresh,
    /// More yeses than the grant lets in its period.
    Rate,
    /// Not through a listener the grant names.
    Via,
    /// Another site's page made the request, by its browser's word ([`Page`]).
    Page,
    /// It shows nothing by which a page of the box's own opens ([`PageKey`]).
    Opened,
    /// Not with a method the grant names.
    Methods,
    /// Not toward a destination the grant names.
    Toward,
    /// A body larger than the grant lets.
    Body,
    /// Not with an image the grant names.
    Image,
    /// More replicas than the grant lets.
    Replicas,
    /// More resources of the kind than the grant lets.
    Count,
    /// Not a public address, where the Internet was asked for (the kind `internet`).
    Address,
    /// Outside what the host lets the box have at all.
    Ceiling,
}

impl Which {
    /// Its word, as a line's `missing` writes it.
    pub fn word(self) -> &'static str {
        match self {
            Which::Until => "until",
            Which::NotBefore => "not-before",
            Which::Fresh => "fresh",
            Which::Rate => "rate",
            Which::Via => "via",
            Which::Page => "page",
            Which::Opened => "opened",
            Which::Methods => "methods",
            Which::Toward => "toward",
            Which::Body => "body",
            Which::Image => "image",
            Which::Replicas => "replicas",
            Which::Count => "count",
            Which::Address => "address",
            Which::Ceiling => "ceiling",
        }
    }
}

/// A refusal's code (`spec/enforcement.md`, section 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Code {
    /// No credential, where one is needed.
    NoCredential,
    /// A credential that was not taken, and why.
    BadCredential(Why),
    /// No grant lets it.
    NotGranted,
    /// A grant would let it, but a condition of it does not hold.
    Condition(Which),
    /// A name names more than one thing, or more than one secret could go on the request.
    Ambiguous,
    /// A person was asked and did not say yes.
    Asked(AskingOutcome),
    /// The action does not exist on the resource's kind.
    NoSuchAction,
    /// The box lacks records it was given, or holds one of a profile it does not know: it
    /// answers no to all but the owner and its own local grants (`spec/records.md`, section 5).
    Incomplete,
}

impl Code {
    /// Its word in a line: `not-granted`, `condition`, ...
    pub fn word(self) -> &'static str {
        match self {
            Code::NoCredential => "no-credential",
            Code::BadCredential(_) => "bad-credential",
            Code::NotGranted => "not-granted",
            Code::Condition(_) => "condition",
            Code::Ambiguous => "ambiguous",
            Code::Asked(_) => "asked",
            Code::NoSuchAction => "no-such-action",
            Code::Incomplete => "incomplete",
        }
    }

    /// The HTTP status a point answers with (`spec/hook.md`, section 4).
    pub fn status(self) -> u16 {
        match self {
            Code::BadCredential(Why::Malformed) => 400,
            Code::Condition(Which::Body) => 413,
            Code::Condition(Which::Rate) => 429,
            Code::Incomplete => 503,
            _ => 403,
        }
    }

    /// The S3 error code and status the store interface, apply and an image put answer with
    /// (`spec/hook.md`, section 4).
    pub fn s3(self) -> (&'static str, u16) {
        match self {
            Code::BadCredential(Why::UnknownKey) => ("InvalidAccessKeyId", 403),
            Code::BadCredential(Why::Signature) => ("SignatureDoesNotMatch", 403),
            Code::BadCredential(Why::Clock) => ("RequestTimeTooSkewed", 403),
            Code::BadCredential(Why::Malformed) => ("AuthorizationHeaderMalformed", 400),
            Code::Condition(Which::Body) => ("EntityTooLarge", 400),
            Code::Condition(Which::Rate) => ("SlowDown", 503),
            Code::Incomplete => ("ServiceUnavailable", 503),
            _ => ("AccessDenied", 403),
        }
    }

    /// What a line's `missing` says for this code, where the code alone says it.
    pub(crate) fn missing(self) -> &'static str {
        match self {
            Code::NoCredential | Code::BadCredential(_) => "credential",
            Code::NotGranted => "grant",
            Code::Condition(which) => which.word(),
            Code::Ambiguous => "one-name",
            Code::Asked(outcome) => outcome.word(),
            Code::NoSuchAction => "action",
            Code::Incomplete => "records",
        }
    }
}

/// A no, in the core's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub(crate) code: Code,
    pub(crate) words: String,
    pub(crate) missing: String,
    pub(crate) retry_after: Option<u32>,
}

impl Refusal {
    /// Its code.
    pub fn code(&self) -> Code {
        self.code
    }

    /// The core's sentence for a person: what was refused, and what would change it.
    pub fn words(&self) -> &str {
        &self.words
    }

    /// What would have let it, as a line writes it: `grant`, a condition's word, `credential`,
    /// `one-name`, `action`, or for a delegated ask `for-grant` or `delegation`.
    pub fn missing(&self) -> &str {
        &self.missing
    }

    /// The HTTP status.
    pub fn status(&self) -> u16 {
        self.code.status()
    }

    /// For a refusal for `rate`, whole seconds until one more may go.
    pub fn retry_after(&self) -> Option<u32> {
        self.retry_after
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words)
    }
}

impl core::error::Error for Refusal {}

/// A resource as it was asked, kept by an answer and its permit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    scope: Option<String>,
    kind: String,
    id: AskedId,
    subresource: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AskedId {
    Text(String),
    Bytes([u8; 32]),
}

impl Asked {
    pub(crate) fn of(named: &Named<'_>) -> Asked {
        Asked {
            scope: named.scope.map(String::from),
            kind: String::from(named.kind),
            id: match named.id {
                NamedId::Text(t) => AskedId::Text(String::from(t)),
                NamedId::Bytes(b) => AskedId::Bytes(b),
            },
            subresource: named.subresource.map(String::from),
        }
    }

    fn is(&self, named: &Named<'_>) -> bool {
        *self == Asked::of(named)
    }
}

/// Whom the core answered for, as a line names it (`spec/hook.md`, section 3): to show, never to
/// compare. Its name is the one the records give it now, and is no one's to state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Principal {
    pub(crate) kind: &'static str,
    pub(crate) scope: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) id: String,
}

impl Principal {
    /// `user`, `service` or `node`; `foreign` for one of another mesh, `principal` for one this
    /// box's records do not hold.
    pub fn kind(&self) -> &str {
        self.kind
    }

    /// The name of a service's scope.
    pub fn scope(&self) -> Option<&str> {
        self.scope.as_deref()
    }

    /// Its name, if the records give it one.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The first 16 hex digits of its id.
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// The core's answer to one ask: made only by the core.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub(crate) terms: Terms,
    pub(crate) refusal: Option<Refusal>,
    pub(crate) line: Option<String>,
    pub(crate) principal: Option<Principal>,
    pub(crate) valid: Validity,
    pub(crate) action: String,
    pub(crate) asked: Asked,
    /// The grants and delegations whose `rate` this yes counts against.
    pub(crate) counted: Vec<crate::model::RecordId>,
    /// A yes by root authority or a local grant: what a box that is incomplete still gives.
    /// A context to hand on, as the field `bramble-context` carries it.
    pub(crate) handed: Option<String>,
    pub(crate) root_or_local: bool,
    /// What a browser with a ticket is answered in the page's place.
    pub(crate) entry: Option<Entry>,
}

impl Answer {
    /// Whether it is a yes.
    pub fn allowed(&self) -> bool {
        self.refusal.is_none()
    }

    /// What to carry a yes out within (empty for a no).
    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    /// A context to pass to whatever is called next: the value of the field `bramble-context`
    /// (base64url of a context record, `spec/credentials.md`, section 3), made at a yes whose ask
    /// states [`Fact::HandTo`].
    pub fn handed(&self) -> Option<&[u8]> {
        self.handed.as_deref().map(str::as_bytes)
    }

    /// For a yes to a browser that came with a ticket ([`PageKey::address`]): what it is answered, in the place of what it asked for.
    pub fn entry(&self) -> Option<&Entry> {
        self.entry.as_ref()
    }

    /// For a no, the refusal.
    pub fn refusal(&self) -> Option<&Refusal> {
        self.refusal.as_ref()
    }

    /// The journal line, whole, to be written as it is (`spec/hook.md`, section 3).
    pub fn line(&self) -> Option<&str> {
        self.line.as_deref()
    }

    /// Whom a yes was given to: the principal that acts, for showing (who calls). `None` for
    /// anyone, and for a no, which its refusal and its line say.
    pub fn principal(&self) -> Option<&Principal> {
        self.principal.as_ref()
    }

    /// How long the answer stands.
    pub fn valid(&self) -> Validity {
        self.valid
    }

    /// The permit a yes gives, to carry out the one operation it was asked for; a no's refusal.
    pub fn permit(self) -> Result<Permit, Refusal> {
        match self.refusal {
            Some(refusal) => Err(refusal),
            None => Ok(Permit {
                action: self.action,
                asked: self.asked,
                valid: self.valid,
            }),
        }
    }
}

/// What a yes gives a point to carry out one guarded operation: not `Clone`, not `Copy`, made
/// only by the core.
#[derive(Debug, PartialEq, Eq)]
pub struct Permit {
    action: String,
    asked: Asked,
    valid: Validity,
}

impl Permit {
    /// Spends the permit on the one operation it was given for. Fails if `action` or `resource`
    /// is not the ask's, or `now` is past its validity.
    pub fn spend(self, action: &str, resource: &Named<'_>, now: Millis) -> Result<Spent, Refusal> {
        let late = matches!(self.valid, Validity::Until(until) if now >= until);
        if self.action != action || !self.asked.is(resource) || late {
            let words = if late {
                "this permit has passed its time: ask again"
            } else {
                "this permit is for another action or resource"
            };
            return Err(Refusal {
                code: Code::NotGranted,
                words: String::from(words),
                missing: String::from("grant"),
                retry_after: None,
            });
        }
        Ok(Spent {
            action: self.action,
            until: match self.valid {
                Validity::Once => None,
                Validity::Until(at) => Some(at),
            },
        })
    }
}

/// A permit spent: what a guarded operation takes, by value.
#[derive(Debug, PartialEq, Eq)]
pub struct Spent {
    action: String,
    until: Option<Millis>,
}

impl Spent {
    /// The action it was spent on.
    pub fn action(&self) -> &str {
        &self.action
    }

    /// For what lasts ([`Fact::Lasts`]): when the point asks again, and ends it at a no. `None`
    /// for a yes given once, which starts nothing that lasts: it would never be asked about again.
    pub fn until(&self) -> Option<Millis> {
        self.until
    }
}

/// The seed of the mesh whose owner key `owner` signs with, its `cti` the mesh nonce (kind 1,
/// `spec/records.md`): the mesh id, which is the seed's record id, and the seed's bytes.
pub fn seed(owner: &dyn Sign, nonce: [u8; 32]) -> (MeshId, Vec<u8>) {
    let seed = crate::make::seed(owner, nonce);
    (seed.mesh, seed.bytes)
}

/// The mesh the seed of the owner key `owner` and the mesh nonce `nonce` founds: that seed's
/// record id, computed without its signature (`spec/records.md`, section 2), equal to [`seed`]'s
/// for every signer of `owner`. What a box awaits at a crossing ([`Core::awaiting`]), and what a
/// tool holding only the owner key names the mesh by.
pub fn seed_mesh(owner: [u8; 32], nonce: [u8; 32]) -> MeshId {
    crate::make::seed_mesh(owner, nonce)
}

/// The id of a record of mesh `mesh`, from its bytes (`spec/records.md`, section 2): what a maker's
/// caller names it by as a parent. `None` for bytes that are no record of this profile, or whose
/// signature does not hold.
pub fn record_id(mesh: MeshId, record: &[u8]) -> Option<RecordId> {
    crate::record::open(record, Some(mesh)).ok().map(|r| r.id)
}

/// What signs for the core and for the owner's tools (`spec/hook.md`, section 1): a signer, never
/// a secret. The core is given one for its node's key, and never holds the key itself.
pub trait Sign {
    /// The Ed25519 key that verifies what it signs.
    fn public(&self) -> [u8; 32];
    /// Signs `to_be_signed` (a record's `ToBeSigned`) with Ed25519, pure, no context.
    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64];
}

/// What agrees a key for opening a sealed value (`spec/hook.md`, section 1): the holder of a
/// sealing key's private half, never the half itself. The core asks it for one X25519
/// Diffie-Hellman result, with the encapsulated key of one recipient of one sealed value, and
/// runs HPKE's key schedule itself (`spec/delivery.md`, section 4).
///
/// The cut falls at the Diffie-Hellman result because that is what a holder that is not a
/// secret in memory gives: a platform keystore's or a token's key agreement, a key in hardware,
/// or `t` of `n` devices each holding a share of the key (each gives its share times `enc`, and
/// the shares combine to the one result). Each result is of one fresh `enc`, so it opens that one
/// value and tells nothing of the key or of another value; HPKE's labels and suite stay the
/// core's, said once.
pub trait Agree {
    /// The X25519 public key it holds the private half of: a sealing key (kind 10).
    fn public(&self) -> [u8; 32];
    /// X25519(private key, `enc`) (RFC 7748, section 5), or `None` if the holder will not.
    fn agree(&self, enc: &[u8; 32]) -> Option<[u8; 32]>;
}
