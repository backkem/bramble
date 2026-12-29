//! What only a box's node knows, given to its core as values (`spec/hook.md`, section 1): the
//! instances it started, and its local grants (`spec/model.md`, section 1, "Local grants").
//! None of it has bytes on any wire.

use alloc::borrow::ToOwned as _;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use sha2::{Digest as _, Sha256};

use crate::hook::{Millis, Named, NamedId, Opener, PageKey, Port, Via};
use crate::model::{Action, is_word};
use crate::opened::Opens;

/// An instance's name on its box: 1 to 64 of `a-z`, `0-9`, `.` and `-` (`spec/records.md`,
/// section 3, "Texts"). Today a replica's name, or a device's (`meeting`, `http-edge`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstanceName(pub(crate) String);

impl InstanceName {
    /// `name`, if it is one.
    pub fn new(name: &str) -> Option<InstanceName> {
        let ok = (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
        ok.then(|| InstanceName(name.to_owned()))
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An instance a node starts: its name, the service it stands for (a scope's name and the
/// service's name in it), where its box plugs it, and its own Ed25519 key if it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub(crate) name: InstanceName,
    pub(crate) scope: String,
    pub(crate) service: String,
    pub(crate) ports: BTreeSet<Port>,
    pub(crate) key: Option<[u8; 32]>,
}

impl Instance {
    /// Instance `name` of the service `service` of scope `scope`, both words (`system`,
    /// `meeting`; `default`, `pages`); `None` if either is not a word.
    pub fn new(name: InstanceName, scope: &str, service: &str) -> Option<Instance> {
        (is_word(scope) && is_word(service)).then(|| Instance {
            name,
            scope: scope.to_owned(),
            service: service.to_owned(),
            ports: BTreeSet::new(),
            key: None,
        })
    }

    /// The same, plugged in at `port` too: a port the core maps to it (`spec/adapters.md`,
    /// section 6).
    #[must_use]
    pub fn at(mut self, port: Port) -> Instance {
        self.ports.insert(port);
        self
    }

    /// The same, with its own Ed25519 public key, which an instance statement states
    /// (`spec/credentials.md`, section 4).
    #[must_use]
    pub fn with_key(mut self, key: [u8; 32]) -> Instance {
        self.key = Some(key);
        self
    }

    /// Its name.
    pub fn name(&self) -> &InstanceName {
        &self.name
    }
}

/// The credential a core makes for an instance at its start (decision 0052's app key): a key id
/// (the instance's name) and a secret of 32 random bytes in hex, for Signature Version 4's
/// HMAC. It stands for the instance's service on this box only, while the node says it runs.
#[derive(Clone, PartialEq, Eq)]
pub struct InstanceCredential {
    pub(crate) id: String,
    pub(crate) secret: String,
}

impl InstanceCredential {
    /// The key id: what `Credential=` names.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The secret, to hand to the instance and to no one else.
    pub fn secret(&self) -> &str {
        &self.secret
    }
}

impl fmt::Debug for InstanceCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InstanceCredential")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The bounds of a local grant: its conditions and its terms (`spec/records.md`, section 4,
/// "Grant"), each absent by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// The listeners it holds through.
    pub via: Vec<Via>,
    /// The HTTP methods it holds for, upper case.
    pub methods: Vec<String>,
    /// `rate`: at most `n` yeses in `period` seconds.
    pub rate: Option<(u32, u32)>,
    /// `until`: the end, in whole seconds since the Unix epoch.
    pub until: Option<u64>,
    /// `toward`: the destination (or a path under one) a secret may be put on toward.
    pub toward: Option<(String, Option<String>)>,
    /// The term `field`: the request field a secret fills.
    pub field: Option<String>,
    /// The term `wait`, in milliseconds.
    pub wait: Option<Millis>,
    /// The term `body`, in bytes.
    pub body: Option<u64>,
}

/// A local grant that cannot be stated, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadLocalGrant(&'static str);

impl fmt::Display for BadLocalGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl core::error::Error for BadLocalGrant {}

/// A local grant's resource id, as the node named it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LocalId {
    Text(String),
    Bytes([u8; 32]),
}

/// Whom a local grant is to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LocalSubject {
    /// A service an instance of the box stands for: its scope's name and its own.
    Service(String, String),
    /// Whoever is at the machine the box runs on: anyone, through its loopback alone.
    AtThisMachine,
}

/// One local grant, as the node stated it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LocalGrant {
    pub(crate) id: [u8; 32],
    pub(crate) subject: LocalSubject,
    pub(crate) actions: BTreeSet<Action>,
    pub(crate) kind: String,
    pub(crate) resource: Option<LocalId>,
    pub(crate) sub: Option<String>,
    pub(crate) limits: Limits,
    /// What opens the page it is to, if it is to one.
    pub(crate) opened: Option<Opens>,
}

/// A box's local grants: what its node says its own instances may do on that box
/// (`spec/model.md`, section 1). Each is a grant whose subject is a service an instance of the
/// box stands for, or, for a page of the box's own, whoever is at its machine
/// ([`LocalGrants::at_this_machine`]), and whose target is in scope `system`; the core evaluates
/// it as every grant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalGrants {
    pub(crate) grants: Vec<LocalGrant>,
}

impl LocalGrants {
    /// No local grants.
    pub fn new() -> LocalGrants {
        LocalGrants::default()
    }

    /// Adds a grant to the service `service` of scope `scope` of `actions` on `resource`, which
    /// is in scope `system`, within `limits`. `resource`'s id `*` names every resource of its
    /// kind.
    pub fn grant(
        &mut self,
        scope: &str,
        service: &str,
        actions: &[&str],
        resource: &Named<'_>,
        limits: Limits,
    ) -> Result<&mut LocalGrants, BadLocalGrant> {
        if !is_word(scope) || !is_word(service) {
            return Err(BadLocalGrant("the scope and the service are words"));
        }
        if resource.scope != Some("system") {
            return Err(BadLocalGrant("a local grant's target is in scope system"));
        }
        let actions: BTreeSet<Action> = actions
            .iter()
            .map(|a| Action::parse(a).ok_or(BadLocalGrant("an action that is no action")))
            .collect::<Result<_, _>>()?;
        if actions.is_empty() || actions.contains(&Action::Grant) {
            return Err(BadLocalGrant(
                "a local grant lets at least one action, and never grant",
            ));
        }
        if limits.rate.is_some_and(|(n, period)| n == 0 || period == 0) {
            return Err(BadLocalGrant(
                "a rate is at least one yes in at least one second",
            ));
        }
        let method = |m: &String| !m.is_empty() && m.bytes().all(|b| b.is_ascii_uppercase());
        if !limits.methods.iter().all(method) {
            return Err(BadLocalGrant("a method is upper case, as HTTP names it"));
        }
        let id = match resource.id {
            NamedId::Text("*") => None,
            NamedId::Text(t) => Some(LocalId::Text(t.to_owned())),
            NamedId::Bytes(b) => Some(LocalId::Bytes(b)),
        };
        // The grant's id, under which its yeses are counted: held in memory by this core only,
        // never written or sent, so it needs to be distinct, not canonical.
        let mut h = Sha256::new();
        h.update(b"bramble-access local grant\0");
        h.update(
            u32::try_from(self.grants.len())
                .unwrap_or(u32::MAX)
                .to_be_bytes(),
        );
        for part in [scope, service, resource.kind] {
            h.update(part.as_bytes());
            h.update([0]);
        }
        h.update(alloc::format!("{actions:?}").as_bytes());
        h.update(alloc::format!("{id:?}").as_bytes());
        h.update([0]);
        h.update(resource.subresource.unwrap_or("").as_bytes());
        h.update(alloc::format!("{limits:?}").as_bytes());
        self.grants.push(LocalGrant {
            id: h.finalize().into(),
            subject: LocalSubject::Service(scope.to_owned(), service.to_owned()),
            actions,
            kind: resource.kind.to_owned(),
            resource: id,
            sub: resource.subresource.map(str::to_owned),
            limits,
            opened: None,
        });
        Ok(self)
    }

    /// Opens the service `service` of scope `system`, which an instance of this box stands for,
    /// at the machine the box runs on to whoever its owner opens it for: `anyone`, `invoke`, `via` its loopback alone
    /// (decision 0096), and with what `key` makes (decision 0127), handed out `by` one of two, which a refusal
    /// names. The one local grant whose subject is no service: a page of the box's own,
    /// opened there as G6 opens every app's (decision 0092).
    pub fn at_this_machine(
        &mut self,
        service: &str,
        key: PageKey,
        by: Opener,
    ) -> Result<&mut LocalGrants, BadLocalGrant> {
        if !is_word(service) {
            return Err(BadLocalGrant("the scope and the service are words"));
        }
        let mut h = Sha256::new();
        h.update(b"bramble-access local grant at this machine\0");
        h.update(service.as_bytes());
        let mut limits = Limits::default();
        limits.via.push(Via::Loopback);
        self.grants.push(LocalGrant {
            id: h.finalize().into(),
            subject: LocalSubject::AtThisMachine,
            actions: BTreeSet::from([Action::Invoke]),
            kind: "service".to_owned(),
            resource: Some(LocalId::Text(service.to_owned())),
            sub: None,
            limits,
            opened: Some(Opens { key, by }),
        });
        Ok(self)
    }
}
