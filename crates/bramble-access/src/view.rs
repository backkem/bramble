//! The resolved view (`spec/records.md`, section 7, "What comes out"): what the evaluator reads.
//!
//! Resolution of a record set fills one; until it is built, this slice's tests fill one by hand.
//! A view holds only what is effective: a grant taken back is not in it. It is plain data in
//! ordered collections, with no bound of its own on how much it holds.
//!
//! A rooted mesh's view starts with what its seed states (`spec/model.md`, section 1): the owner
//! and its root authority, the scopes `system` and `default`, and the standing grants G1 to G7,
//! under the ids `spec/records.md` derives (section 4, "Ids the core derives").

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use sha2::{Digest as _, Sha256};

use crate::hook::{Millis, Via};
use crate::model::{
    Action, Conditions, Delegation, Grant, GrantTerms, Kind, MeshId, PrincipalId, PrincipalKind,
    PrincipalRef, RecordId, Resource, ResourceId, ScopeId, Subject, SystemKind, Target,
};

/// SHA-256 of a domain, a zero byte, and the parts.
fn derive(domain: &str, parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(domain.as_bytes());
    h.update([0]);
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

/// The owner's principal id: `SHA-256("bramble-access owner" 00 ‖ mesh id)`.
pub(crate) fn owner_id(mesh: MeshId) -> PrincipalId {
    PrincipalId(derive("bramble-access owner", &[&mesh.0]))
}

/// A node's principal id: `SHA-256("bramble-access node" 00 ‖ mesh id ‖ node key)`.
pub(crate) fn node_id(mesh: MeshId, node_key: &[u8; 32]) -> PrincipalId {
    PrincipalId(derive("bramble-access node", &[&mesh.0, node_key]))
}

/// The id of `system` or `default`: `SHA-256("bramble-access scope" 00 ‖ mesh id ‖ name)`.
pub(crate) fn scope_id(mesh: MeshId, name: &str) -> ScopeId {
    ScopeId(derive("bramble-access scope", &[&mesh.0, name.as_bytes()]))
}

/// A named service's id, the service a Deployment named `name` in `scope` runs as until rung W4
/// states services: `SHA-256("bramble-access named service" 00 ‖ mesh id ‖ scope id ‖ name)`.
pub(crate) fn named_service_id(mesh: MeshId, scope: ScopeId, name: &str) -> PrincipalId {
    PrincipalId(derive(
        "bramble-access named service",
        &[&mesh.0, &scope.0, name.as_bytes()],
    ))
}

/// Standing grant G`n`'s id: `SHA-256("bramble-access standing grant" 00 ‖ mesh id ‖ n)`.
pub(crate) fn standing_id(mesh: MeshId, n: u8) -> RecordId {
    RecordId(derive("bramble-access standing grant", &[&mesh.0, &[n]]))
}

/// A principal as the view knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) kind: PrincipalKind,
    pub(crate) scope: Option<ScopeId>,
    /// Its name, for lines; a name is never compared for access.
    pub(crate) name: Option<String>,
}

/// A secret the view knows: its name, and whether its value is made for the occasion (a lease).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SecretEntry {
    pub(crate) name: String,
    pub(crate) lease: bool,
}

/// A name's key: the kind's word, the scope (none for the kinds in no scope), the name.
pub(crate) type NameKey = (String, Option<ScopeId>, String);

/// What an effective key is a credential of, and until when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Credential {
    pub(crate) principal: PrincipalId,
    /// Its binding's `exp`, in seconds: it counts before that second only. None for a binding that
    /// states none, for the owner key and for a node's.
    pub(crate) until: Option<u64>,
}

impl Credential {
    /// When it ends, in milliseconds.
    pub(crate) fn ends(&self) -> Option<Millis> {
        self.until.map(|s| s.saturating_mul(1_000))
    }
}

/// Why a key is no credential at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoCredential {
    /// No effective record binds it, or two bind it to two principals.
    Unknown,
    /// Its binding has ended.
    Ended,
}

/// One mesh's resolved records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct View {
    pub(crate) mesh: MeshId,
    pub(crate) owner: PrincipalId,
    pub(crate) system: ScopeId,
    pub(crate) default: ScopeId,
    /// Every principal of this mesh the records state, by id.
    pub(crate) principals: BTreeMap<PrincipalId, Entry>,
    /// The nodes of effective membership grants.
    pub(crate) members: BTreeSet<PrincipalId>,
    /// Each name to what it names: one id, or several when name records that did not see each
    /// other moved it to several (a conflict: the name names nothing).
    pub(crate) names: BTreeMap<NameKey, Vec<[u8; 32]>>,
    /// Each group's members.
    pub(crate) groups: BTreeMap<[u8; 32], BTreeSet<PrincipalRef>>,
    /// The effective grants: standing, stated and local, by record id and part (a membership
    /// grant states two).
    pub(crate) grants: BTreeMap<(RecordId, u8), Grant>,
    /// Which of the grants are local grants of this box's node.
    pub(crate) local: BTreeSet<RecordId>,
    /// The effective delegations.
    pub(crate) delegations: BTreeMap<RecordId, Delegation>,
    /// The secrets, by scope and id.
    pub(crate) secrets: BTreeMap<(ScopeId, ResourceId), SecretEntry>,
    /// The effective credentials, by Ed25519 key. Resolution reads no time, so one past its end is
    /// here too: at an ask, a key is looked up by [`View::credential`].
    pub(crate) keys: BTreeMap<[u8; 32], Credential>,
    /// The effective sealing keys: by principal and the credential that signed each.
    pub(crate) sealing: BTreeMap<(PrincipalId, [u8; 32]), [u8; 32]>,
}

fn set<T: Ord, const N: usize>(items: [T; N]) -> BTreeSet<T> {
    items.into_iter().collect()
}

impl View {
    /// What `key` is a credential of at `now`: the one place a binding's end is read.
    pub(crate) fn credential(
        &self,
        key: &[u8; 32],
        now: Millis,
    ) -> Result<Credential, NoCredential> {
        let c = self.keys.get(key).ok_or(NoCredential::Unknown)?;
        match c.ends() {
            Some(end) if now >= end => Err(NoCredential::Ended),
            _ => Ok(*c),
        }
    }

    /// The view of a rooted mesh whose seed is all there is: the owner, `system` and `default`,
    /// and the standing grants G1 to G7.
    pub(crate) fn rooted(mesh: MeshId) -> View {
        let owner = owner_id(mesh);
        let (system, default) = (scope_id(mesh, "system"), scope_id(mesh, "default"));
        let mut view = View {
            mesh,
            owner,
            system,
            default,
            principals: BTreeMap::new(),
            members: BTreeSet::new(),
            names: BTreeMap::new(),
            groups: BTreeMap::new(),
            grants: BTreeMap::new(),
            local: BTreeSet::new(),
            delegations: BTreeMap::new(),
            secrets: BTreeMap::new(),
            keys: BTreeMap::new(),
            sealing: BTreeMap::new(),
        };
        view.principals.insert(
            owner,
            Entry {
                kind: PrincipalKind::User,
                scope: None,
                name: Some(String::from("owner")),
            },
        );
        view.name("user", None, "owner", owner.0);
        view.name("scope", None, "system", system.0);
        view.name("scope", None, "default", default.0);
        for n in 1..=7 {
            if let Some(g) = view.standing(n) {
                view.grants.insert((g.id, 0), g);
            }
        }
        view
    }

    /// Standing grant G`n` (`spec/model.md`, section 1), as this mesh holds it.
    pub(crate) fn standing(&self, n: u8) -> Option<Grant> {
        use SystemKind as K;
        let kind = |k| Kind::System(k);
        let (subject, actions, target, via) = match n {
            1 => (
                Subject::Members,
                set([Action::Manage]),
                Target::Kind(kind(K::Replica)),
                None,
            ),
            2 => (
                Subject::Members,
                set([Action::Read]),
                Target::Kind(kind(K::Image)),
                None,
            ),
            3 => (
                Subject::Members,
                set([Action::Connect]),
                Target::Kind(kind(K::Node)),
                None,
            ),
            4 => (
                Subject::Anyone,
                set([Action::Invoke]),
                Target::Kind(kind(K::Mesh)),
                None,
            ),
            5 => (
                Subject::Anyone,
                set([Action::Read]),
                Target::KindIn(self.default, kind(K::Bucket)),
                Some(set([Via::Lan])),
            ),
            6 => (
                Subject::Anyone,
                set([Action::Invoke]),
                Target::KindIn(self.default, kind(K::Service)),
                Some(set([Via::Lan, Via::Front, Via::Loopback])),
            ),
            7 => (
                Subject::ServicesOf(self.default),
                set([Action::Connect, Action::Invoke]),
                Target::KindIn(self.default, kind(K::Service)),
                None,
            ),
            _ => return None,
        };
        Some(Grant {
            id: standing_id(self.mesh, n),
            subject,
            actions,
            target,
            issuer: self.principal(self.owner),
            conditions: Conditions {
                via,
                ..Conditions::default()
            },
            terms: GrantTerms::default(),
        })
    }

    /// The reference of a principal of this mesh.
    pub(crate) fn principal(&self, id: PrincipalId) -> PrincipalRef {
        PrincipalRef {
            mesh: self.mesh,
            id,
        }
    }

    /// Moves `name` (of the kind `kind`, in `scope`) to `id`.
    pub(crate) fn name(&mut self, kind: &str, scope: Option<ScopeId>, name: &str, id: [u8; 32]) {
        self.names.insert(
            (String::from(kind), scope, String::from(name)),
            alloc::vec![id],
        );
    }

    /// `name` moved to several things by name records that did not see each other.
    pub(crate) fn conflicting_name(
        &mut self,
        kind: &str,
        scope: Option<ScopeId>,
        name: &str,
        ids: Vec<[u8; 32]>,
    ) {
        self.names
            .insert((String::from(kind), scope, String::from(name)), ids);
    }

    /// States a scope with its first name.
    pub(crate) fn scope(&mut self, id: ScopeId, name: &str) -> ScopeId {
        self.name("scope", None, name, id.0);
        id
    }

    /// States a user with its first name.
    pub(crate) fn user(&mut self, id: PrincipalId, name: &str) -> PrincipalRef {
        self.principals.insert(
            id,
            Entry {
                kind: PrincipalKind::User,
                scope: None,
                name: Some(String::from(name)),
            },
        );
        self.name("user", None, name, id.0);
        self.principal(id)
    }

    /// States a service in `scope` with its first name: a principal, and a resource of kind
    /// `service` under the same id.
    pub(crate) fn service(&mut self, id: PrincipalId, scope: ScopeId, name: &str) -> PrincipalRef {
        self.principals.insert(
            id,
            Entry {
                kind: PrincipalKind::Service,
                scope: Some(scope),
                name: Some(String::from(name)),
            },
        );
        self.name("service", Some(scope), name, id.0);
        self.principal(id)
    }

    /// An effective membership grant `record` for the node first admitted with `node_key`: a
    /// service of `system`, a member, with `connect` and `grant` on the mesh and `write` on its
    /// own `node` resource (`spec/model.md`, section 6, "Membership").
    pub(crate) fn member(
        &mut self,
        node_key: &[u8; 32],
        record: RecordId,
        name: &str,
    ) -> PrincipalRef {
        let id = node_id(self.mesh, node_key);
        self.principals.insert(
            id,
            Entry {
                kind: PrincipalKind::Service,
                scope: Some(self.system),
                name: Some(String::from(name)),
            },
        );
        self.members.insert(id);
        let node = self.principal(id);
        let issuer = self.principal(self.owner);
        let grant = |actions, target| Grant {
            id: record,
            subject: Subject::Principal(node),
            actions,
            target,
            issuer,
            conditions: Conditions::default(),
            terms: GrantTerms::default(),
        };
        self.grants.insert(
            (record, 0),
            grant(
                set([Action::Connect, Action::Grant]),
                Target::Kind(Kind::System(SystemKind::Mesh)),
            ),
        );
        self.grants.insert(
            (record, 1),
            grant(
                set([Action::Write]),
                Target::Resource(Resource {
                    scope: Some(self.system),
                    kind: Kind::System(SystemKind::Node),
                    id: ResourceId::Bytes(id.0),
                    sub: None,
                }),
            ),
        );
        node
    }

    /// States a group, with its members.
    pub(crate) fn group(&mut self, id: [u8; 32], name: &str, members: &[PrincipalRef]) {
        self.groups.insert(id, members.iter().copied().collect());
        self.name("group", None, name, id);
    }

    /// An effective grant.
    pub(crate) fn grant(&mut self, grant: Grant) {
        self.grants.insert((grant.id, 0), grant);
    }

    /// A local grant of this box's node (`spec/model.md`, section 1, "Local grants").
    pub(crate) fn local_grant(&mut self, grant: Grant) {
        self.local.insert(grant.id);
        self.grants.insert((grant.id, 0), grant);
    }

    /// An effective delegation.
    pub(crate) fn delegation(&mut self, delegation: Delegation) {
        self.delegations.insert(delegation.id, delegation);
    }

    /// A secret in `scope` under `id`, named `name`; `lease` if its value is made for the
    /// occasion. A secret stated by a record has its record id and its name moved to it.
    pub(crate) fn secret(&mut self, scope: ScopeId, id: ResourceId, name: &str, lease: bool) {
        if let ResourceId::Bytes(b) = id {
            self.name("secret", Some(scope), name, b);
        }
        self.secrets.insert(
            (scope, id),
            SecretEntry {
                name: String::from(name),
                lease,
            },
        );
    }

    /// Takes record `id` back: every grant and delegation it stated is no longer effective.
    pub(crate) fn take_back(&mut self, id: RecordId) {
        self.grants.retain(|(g, _), _| *g != id);
        self.local.remove(&id);
        self.delegations.remove(&id);
    }
}
