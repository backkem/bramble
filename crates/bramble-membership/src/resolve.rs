//! Resolution: the one pure function from a grant set to its members.
//!
//! Admissibility (can a grant enter a set?) and effectiveness (does it count, given the whole
//! set?) both come from here. Admissibility resolves only a grant's causal past, which never
//! changes; effectiveness resolves everything the set holds.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use crate::{Grant, GrantId, GrantKind, GrantSet, NodeId};

/// An invite token: its issuer and token id.
pub(crate) type Token = (NodeId, [u8; 16]);

/// The full result of resolving a scope of a grant set.
pub(crate) struct Resolution {
    pub(crate) members: BTreeSet<NodeId>,
    pub(crate) effective: BTreeSet<GrantId>,
    /// For each token used in the scope, the nodes its `Add`s admitted.
    pub(crate) uses: BTreeMap<Token, BTreeSet<NodeId>>,
    pub(crate) conflicts: Vec<Conflict>,
}

/// Resolves the grants of `set` that are in `scope` (all of them for `None`).
///
/// `scope` must be closed under parents, as a grant's causal past and the whole set are.
pub(crate) fn resolve(set: &GrantSet, scope: Option<&BTreeSet<GrantId>>) -> Resolution {
    // Parents-first, by (depth, id).
    let grants: Vec<&Grant> = set
        .iter()
        .filter(|g| scope.is_none_or(|s| s.contains(&g.id())))
        .collect();

    // 1. Tokens. A token used for more than one node is a conflict. It is only reported:
    //    every `Add` that used it counts, and every node it admitted stays.
    let mut adds: BTreeMap<Token, BTreeMap<GrantId, NodeId>> = BTreeMap::new();
    for grant in &grants {
        if let GrantKind::Add { subject, invite } = grant.kind() {
            adds.entry((invite.issuer(), invite.token()))
                .or_default()
                .insert(grant.id(), *subject);
        }
    }
    let mut uses = BTreeMap::new();
    let mut conflicts = Vec::new();
    for (token, by_id) in adds {
        let nodes: BTreeSet<NodeId> = by_id.values().copied().collect();
        if nodes.len() > 1 {
            conflicts.push(Conflict {
                inviter: token.0,
                token: token.1,
                adds: by_id.keys().copied().collect(),
                nodes: nodes.iter().copied().collect(),
            });
        }
        uses.insert(token, nodes);
    }

    // 2. Causal pass. `after[g]` is who is a member once `g` is taken into account, counting
    //    only effective grants among `g` and its ancestors. Until removal exists every
    //    admissible grant is effective; the pass is where removal will cancel grants.
    let mut after: BTreeMap<GrantId, BTreeSet<NodeId>> = BTreeMap::new();
    let mut members = BTreeSet::new();
    let mut effective = BTreeSet::new();
    for grant in grants {
        let mut before = BTreeSet::new();
        for parent in grant.parents() {
            if let Some(m) = after.get(parent) {
                before.extend(m.iter().copied());
            }
        }
        // Whether the grant counts, and whom it admits.
        let (counts, admits) = match grant.kind() {
            GrantKind::Seed { .. } => (true, grant.issuer().node()),
            // The owner is no node: a rooted seed counts and admits nobody (decision 0059).
            GrantKind::Root { .. } => (true, None),
            // Admissible only by the seed's owner key, which nothing in the causal pass can
            // take away (removal by the owner is R7's).
            GrantKind::OwnerAdd { subject } => (true, Some(*subject)),
            GrantKind::Add { subject, invite } => {
                let counts = grant.issuer().node().is_some_and(|n| before.contains(&n))
                    && before.contains(&invite.issuer());
                (counts, counts.then_some(*subject))
            }
            // Rung 4: the removal rule goes here. A grant set refuses `Remove` for now, so
            // none reaches this point.
            GrantKind::Remove { .. } => (false, None),
        };
        if counts {
            effective.insert(grant.id());
        }
        if let Some(node) = admits {
            members.insert(node);
            before.insert(node);
        }
        after.insert(grant.id(), before);
    }

    Resolution {
        members,
        effective,
        uses,
        conflicts,
    }
}

/// Who is in the mesh, as resolved from a grant set by [`GrantSet::resolve`].
///
/// The issuer of a claimed mesh's seed is a member, and so is the subject of every effective
/// `Add` and owner add. A rooted seed admits nobody. Two nodes holding the same grants get equal
/// `Members`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Members {
    members: BTreeSet<NodeId>,
    effective: BTreeSet<GrantId>,
    conflicts: Vec<Conflict>,
}

impl Members {
    /// Whether `node` is a member.
    pub fn contains(&self, node: &NodeId) -> bool {
        self.members.contains(node)
    }

    /// The members, in ascending order of node id.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &NodeId> {
        self.members.iter()
    }

    /// How many members there are. In a claimed mesh never zero, since the seed's issuer is one;
    /// zero only for a rooted seed alone, which no member holds (it enters with its own
    /// admission).
    pub fn len(&self) -> usize {
        self.members.len()
    }

    /// Whether there are no members: a rooted seed alone (decision 0059).
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// Whether the grant with this id is effective: it is in the set and counts after the whole
    /// set is resolved.
    pub fn is_effective(&self, id: &GrantId) -> bool {
        self.effective.contains(id)
    }

    /// Tokens used for more than one node, in ascending order of token. A caller can raise an
    /// event for each.
    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }
}

impl From<Resolution> for Members {
    fn from(r: Resolution) -> Self {
        Self {
            members: r.members,
            effective: r.effective,
            conflicts: r.conflicts,
        }
    }
}

/// One invite token used to admit more than one node.
///
/// This is only a report. Every `Add` that used the token stays effective and every node it
/// admitted stays a member; the owner decides which one should not be there. Only `Add`s that
/// did not see each other can both use one token: a grant whose causal past already shows the
/// token admitting another node is refused with [`Error::TokenUsed`](crate::Error::TokenUsed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    inviter: NodeId,
    token: [u8; 16],
    adds: Vec<GrantId>,
    nodes: Vec<NodeId>,
}

impl Conflict {
    /// The issuer of the invite whose token was used more than once.
    pub fn inviter(&self) -> NodeId {
        self.inviter
    }

    /// The token id.
    pub fn token(&self) -> [u8; 16] {
        self.token
    }

    /// Every `Add` that used the token, in ascending order of grant id. At least two.
    pub fn adds(&self) -> &[GrantId] {
        &self.adds
    }

    /// The nodes those `Add`s admitted, in ascending order of node id. At least two.
    pub fn nodes(&self) -> &[NodeId] {
        &self.nodes
    }
}
