//! The model's types (`spec/model.md`, sections 2 to 7): principals, scopes, resources and their
//! kinds, actions, grants with their subjects, targets and constraints, delegations, contexts.
//!
//! Private to the core: a point never holds one (`spec/hook.md`, section 1). Ids are given, 32
//! bytes each; how one is derived from a record's bytes is the records' (`spec/records.md`).

use alloc::collections::BTreeSet;
use alloc::string::String;

use crate::hook::Via;

macro_rules! id {
    ($(#[$doc:meta])* $vis:vis $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        $vis struct $name(pub(crate) [u8; 32]);
    };
}

id!(
    /// A mesh: its seed's id (`spec/records.md`, section 4).
    pub MeshId
);
id!(
    /// A principal, within its mesh: fixed when it is first stated, never reused.
    pub(crate) PrincipalId
);
id!(
    /// A scope.
    pub(crate) ScopeId
);
id!(
    /// A record: the SHA-256 of what its signature covers (`spec/records.md`, section 2).
    pub RecordId
);

impl MeshId {
    /// The mesh whose seed's record id is these 32 bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> MeshId {
        MeshId(bytes)
    }

    /// Its 32 bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl RecordId {
    /// A record id from its 32 bytes, as gossip names one.
    pub const fn from_bytes(bytes: [u8; 32]) -> RecordId {
        RecordId(bytes)
    }

    /// Its 32 bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// The first 16 hex digits of 32 bytes: how a line names an id (`spec/hook.md`, section 3).
pub(crate) fn hex16(bytes: &[u8; 32]) -> String {
    hex(bytes.get(..8).unwrap_or_default())
}

/// Lower-case hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for b in bytes {
        for nibble in [b >> 4, b & 0x0f] {
            if let Some(&d) = DIGITS.get(usize::from(nibble)) {
                out.push(char::from(d));
            }
        }
    }
    out
}

/// A principal's kind (`spec/model.md`, section 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum PrincipalKind {
    /// A person, an agent acting as one, automation acting as a user.
    User,
    /// An app, a system service, a node.
    Service,
}

/// A principal, wherever it is named: its mesh's id and its id there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct PrincipalRef {
    pub(crate) mesh: MeshId,
    pub(crate) id: PrincipalId,
}

/// A word (`spec/records.md`, section 3): 1 to 32 of `a-z 0-9 -`, a letter first.
pub(crate) fn is_word(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=32).contains(&b.len())
        && b.first().is_some_and(u8::is_ascii_lowercase)
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// Where a kind's resources are (`spec/model.md`, section 4, the column "Scope").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scoping {
    /// In no scope: `mesh`, `scope`, `user`, `group`.
    None,
    /// In exactly one scope.
    One,
    /// In `system` alone: `node`, `device`, `disk`.
    System,
}

/// A kind the system defines (`spec/model.md`, section 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum SystemKind {
    Mesh,
    Scope,
    User,
    Group,
    Service,
    Deployment,
    Replica,
    Node,
    Device,
    Disk,
    Bucket,
    Image,
    Secret,
    Set,
    Destination,
    /// The public addresses outside the mesh ([`crate::internet`]).
    Internet,
    /// A profile of the records' envelope the mesh uses (`spec/records.md`, section 2): stated
    /// so that a box that does not know it is incomplete, and not before.
    Profile,
}

impl SystemKind {
    pub(crate) const ALL: [SystemKind; 17] = [
        SystemKind::Mesh,
        SystemKind::Scope,
        SystemKind::User,
        SystemKind::Group,
        SystemKind::Service,
        SystemKind::Deployment,
        SystemKind::Replica,
        SystemKind::Node,
        SystemKind::Device,
        SystemKind::Disk,
        SystemKind::Bucket,
        SystemKind::Image,
        SystemKind::Secret,
        SystemKind::Set,
        SystemKind::Destination,
        SystemKind::Internet,
        SystemKind::Profile,
    ];

    pub(crate) fn word(self) -> &'static str {
        match self {
            SystemKind::Mesh => "mesh",
            SystemKind::Scope => "scope",
            SystemKind::User => "user",
            SystemKind::Group => "group",
            SystemKind::Service => "service",
            SystemKind::Deployment => "deployment",
            SystemKind::Replica => "replica",
            SystemKind::Node => "node",
            SystemKind::Device => "device",
            SystemKind::Disk => "disk",
            SystemKind::Bucket => "bucket",
            SystemKind::Image => "image",
            SystemKind::Secret => "secret",
            SystemKind::Set => "set",
            SystemKind::Destination => "destination",
            SystemKind::Internet => "internet",
            SystemKind::Profile => "profile",
        }
    }

    pub(crate) fn from_word(word: &str) -> Option<SystemKind> {
        SystemKind::ALL.into_iter().find(|k| k.word() == word)
    }

    /// The kind a record's word names. `internet` is none yet: only a node's local grants are on
    /// it, and a member of an earlier release could not read a record that names it.
    pub(crate) fn in_record(word: &str) -> Option<SystemKind> {
        SystemKind::from_word(word).filter(|k| *k != SystemKind::Internet)
    }

    pub(crate) fn scoping(self) -> Scoping {
        match self {
            SystemKind::Mesh
            | SystemKind::Scope
            | SystemKind::User
            | SystemKind::Group
            | SystemKind::Profile => Scoping::None,
            SystemKind::Node | SystemKind::Device | SystemKind::Disk | SystemKind::Internet => {
                Scoping::System
            }
            _ => Scoping::One,
        }
    }

    /// Whether `action` exists on this kind (`spec/model.md`, section 5, "Each action on each
    /// kind"); `grant` exists on every kind, an app's own action on none of the system's.
    pub(crate) fn has(self, action: &Action) -> bool {
        use Action::*;
        use SystemKind as K;
        match action {
            Grant => true,
            Own(_) => false,
            Discover => !matches!(self, K::Device | K::Disk | K::Destination | K::Internet),
            Connect => matches!(
                self,
                K::Mesh
                    | K::Service
                    | K::Replica
                    | K::Node
                    | K::Device
                    | K::Destination
                    | K::Internet
            ),
            Invoke => matches!(
                self,
                K::Mesh | K::Service | K::Node | K::Secret | K::Destination
            ),
            Read => !matches!(self, K::Device | K::Destination | K::Internet),
            Write => matches!(self, K::Node | K::Disk | K::Bucket | K::Image | K::Secret),
            Delete => matches!(self, K::Disk | K::Bucket | K::Image | K::Secret),
            Manage => !matches!(self, K::Image | K::Destination | K::Internet),
        }
    }
}

/// A resource's kind: the system's, or an app's own, named by its service and a word.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Kind {
    System(SystemKind),
    App { service: PrincipalId, word: String },
}

impl Kind {
    /// Whether `action` exists on this kind. On an app's kind every action of the vocabulary
    /// does, and any word of the app's own (`spec/model.md`, section 4, "Kinds of an app's own").
    pub(crate) fn has(&self, action: &Action) -> bool {
        match self {
            Kind::System(k) => k.has(action),
            Kind::App { .. } => true,
        }
    }

    pub(crate) fn scoping(&self) -> Scoping {
        match self {
            Kind::System(k) => k.scoping(),
            Kind::App { .. } => Scoping::One,
        }
    }
}

/// An action (`spec/model.md`, section 5), or an app's own word.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Action {
    Discover,
    Connect,
    Invoke,
    Read,
    Write,
    Delete,
    Manage,
    Grant,
    Own(String),
}

impl Action {
    /// The action a word names, if it is one: the vocabulary's, or any other word.
    pub(crate) fn parse(word: &str) -> Option<Action> {
        Some(match word {
            "discover" => Action::Discover,
            "connect" => Action::Connect,
            "invoke" => Action::Invoke,
            "read" => Action::Read,
            "write" => Action::Write,
            "delete" => Action::Delete,
            "manage" => Action::Manage,
            "grant" => Action::Grant,
            w if is_word(w) => Action::Own(String::from(w)),
            _ => return None,
        })
    }
}

/// A resource's id: 32 bytes (stated, or named by a hash or a key) or a text (named: a bucket, a
/// destination's origin, a replica).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ResourceId {
    Bytes([u8; 32]),
    Text(String),
}

/// A resource (`spec/model.md`, section 4), within the view's mesh.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Resource {
    pub(crate) scope: Option<ScopeId>,
    pub(crate) kind: Kind,
    pub(crate) id: ResourceId,
    pub(crate) sub: Option<String>,
}

/// Whether `path` is a plain path: no `%` and no `\`, no `.` or `..` segment, no empty segment
/// but a last one. Only a plain subresource is matched under a target's path, and a
/// destination's subresource is asked only if it is plain (`spec/model.md`, section 4).
pub(crate) fn plain(path: &str) -> bool {
    if path.contains('%') || path.contains('\\') {
        return false;
    }
    let mut segments = path.split('/').peekable();
    while let Some(s) = segments.next() {
        let last = segments.peek().is_none();
        if s == "." || s == ".." || (s.is_empty() && !last) {
            return false;
        }
    }
    true
}

/// Whether a target's subresource covers a resource's: none covers every one; one that ends in
/// `/` every plain one under it; any other that one exactly.
fn sub_covers(target: Option<&str>, sub: Option<&str>) -> bool {
    match (target, sub) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(t), Some(s)) if t.ends_with('/') => s.starts_with(t) && plain(s),
        (Some(t), Some(s)) => t == s,
    }
}

/// Who a grant is to (`spec/model.md`, section 6, "Subjects").
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Subject {
    Principal(PrincipalRef),
    Group([u8; 32]),
    ServicesOf(ScopeId),
    Members,
    Authenticated,
    Anyone,
}

/// What a grant is on (`spec/model.md`, section 6, "Targets").
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Target {
    /// That resource; with a subresource, that one exactly or every one under a path that ends
    /// in `/`; without, the resource and every subresource of it.
    Resource(Resource),
    /// Every resource of that kind in that scope.
    KindIn(ScopeId, Kind),
    /// Every resource in that scope, of every kind.
    Scope(ScopeId),
    /// Every resource of that kind, in every scope.
    Kind(Kind),
}

impl Target {
    /// Whether it covers `r`.
    pub(crate) fn covers(&self, r: &Resource) -> bool {
        match self {
            Target::Resource(t) => {
                t.scope == r.scope
                    && t.kind == r.kind
                    && t.id == r.id
                    && sub_covers(t.sub.as_deref(), r.sub.as_deref())
            }
            Target::KindIn(scope, kind) => r.scope == Some(*scope) && r.kind == *kind,
            Target::Scope(scope) => r.scope == Some(*scope),
            Target::Kind(kind) => r.kind == *kind,
        }
    }

    /// Whether it covers every resource `inner` covers.
    pub(crate) fn covers_target(&self, inner: &Target) -> bool {
        match (self, inner) {
            (Target::Resource(_), Target::Resource(r)) => self.covers(r),
            (Target::Resource(_), _) => false,
            (Target::KindIn(s, k), Target::Resource(r)) => r.scope == Some(*s) && r.kind == *k,
            (Target::KindIn(s, k), Target::KindIn(s2, k2)) => s == s2 && k == k2,
            (Target::KindIn(..), _) => false,
            (Target::Scope(s), Target::Resource(r)) => r.scope == Some(*s),
            (Target::Scope(s), Target::KindIn(s2, _) | Target::Scope(s2)) => s == s2,
            (Target::Scope(_), Target::Kind(_)) => false,
            (Target::Kind(k), Target::Resource(r)) => r.kind == *k,
            (Target::Kind(k), Target::KindIn(_, k2) | Target::Kind(k2)) => k == k2,
            (Target::Kind(_), Target::Scope(_)) => false,
        }
    }

    /// The kind every resource it covers is of, if one.
    pub(crate) fn kind(&self) -> Option<&Kind> {
        match self {
            Target::Resource(r) => Some(&r.kind),
            Target::KindIn(_, k) | Target::Kind(k) => Some(k),
            Target::Scope(_) => None,
        }
    }
}

/// `n` per `period_s` seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Rate {
    pub(crate) n: u32,
    pub(crate) period_s: u32,
}

/// A grant's conditions (`spec/model.md`, section 6, "Constraints"); `until` and `not-before`
/// are a record's `exp` and `nbf`, in whole seconds. `invite` is a condition of issuing, judged
/// when a membership grant is admitted, never at an ask.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Conditions {
    pub(crate) until: Option<u64>,
    pub(crate) not_before: Option<u64>,
    pub(crate) fresh: Option<u64>,
    pub(crate) rate: Option<Rate>,
    pub(crate) via: Option<BTreeSet<Via>>,
    /// A local grant's alone: no record has it, and none could keep it to itself.
    pub(crate) opened: Option<crate::opened::Opens>,
    pub(crate) methods: Option<BTreeSet<String>>,
    pub(crate) toward: Option<Target>,
    pub(crate) image: Option<BTreeSet<[u8; 32]>>,
    pub(crate) replicas: Option<u32>,
    pub(crate) count: Option<u32>,
}

/// A grant's terms: `field`, and `wait` in milliseconds and `body` in bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct GrantTerms {
    pub(crate) field: Option<String>,
    pub(crate) wait: Option<u64>,
    pub(crate) body: Option<u64>,
}

/// A grant (`spec/model.md`, section 6).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Grant {
    pub(crate) id: RecordId,
    pub(crate) subject: Subject,
    pub(crate) actions: BTreeSet<Action>,
    pub(crate) target: Target,
    pub(crate) issuer: PrincipalRef,
    pub(crate) conditions: Conditions,
    pub(crate) terms: GrantTerms,
}

/// A delegation (`spec/model.md`, section 7): made by a user for one audience; `until` always.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Delegation {
    pub(crate) id: RecordId,
    pub(crate) issuer: PrincipalRef,
    pub(crate) audience: PrincipalRef,
    pub(crate) actions: BTreeSet<Action>,
    pub(crate) target: Target,
    pub(crate) until: u64,
    pub(crate) conditions: Conditions,
    pub(crate) terms: GrantTerms,
    /// The delegation this one narrows, when its audience passed one on.
    pub(crate) under: Option<RecordId>,
}

/// Who acts: a principal the core made from what arrived, or nobody known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Caller {
    Anyone,
    Principal(PrincipalRef),
}

/// Who an ask is for (`spec/model.md`, section 7). Made by the core, never by a point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Context {
    pub(crate) caller: Caller,
    pub(crate) instance: Option<String>,
    pub(crate) on_behalf_of: Option<PrincipalRef>,
    pub(crate) delegation: Option<RecordId>,
}

impl Context {
    /// A caller acting under its own authority.
    pub(crate) fn of(caller: Caller) -> Context {
        Context {
            caller,
            instance: None,
            on_behalf_of: None,
            delegation: None,
        }
    }
}
