//! The laws of membership, as property tests over generated histories: several keys, several
//! replicas that diverge and sync, and invite tokens used more than once.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use bramble_membership::{
    Error, Grant, GrantId, GrantKind, GrantSet, Invite, Issuer, MeshId, NodeId,
};
use common::{
    KEYS, OUTSIDER, OWNER, config, forge_add, forge_invite, forge_owner_add, forge_remove, history,
    node, run,
};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

fn merged(a: &GrantSet, b: &GrantSet) -> GrantSet {
    let mut out = a.clone();
    out.merge(b).unwrap();
    out
}

/// Inserts the grants of `set` into a fresh set, in a parents-first order chosen by `noise`.
fn rebuild(set: &GrantSet, noise: &[u32]) -> GrantSet {
    let grants: Vec<&Grant> = set.iter().collect();
    let mut out = GrantSet::from_seed(grants[0].clone()).unwrap();
    let mut pending: Vec<&Grant> = grants[1..].to_vec();
    let mut step = 0usize;
    while !pending.is_empty() {
        let ready: Vec<usize> = (0..pending.len())
            .filter(|&i| pending[i].parents().iter().all(|p| out.contains(p)))
            .collect();
        let pick = ready[noise.get(step).copied().unwrap_or(0) as usize % ready.len()];
        assert_eq!(out.insert(pending.remove(pick).clone()), Ok(true));
        step += 1;
    }
    out
}

fn ancestors(set: &GrantSet, id: GrantId) -> BTreeSet<GrantId> {
    let mut seen = BTreeSet::new();
    let mut stack: Vec<GrantId> = set.get(&id).unwrap().parents().to_vec();
    while let Some(next) = stack.pop() {
        if seen.insert(next) {
            stack.extend_from_slice(set.get(&next).unwrap().parents());
        }
    }
    seen
}

fn heads(set: &GrantSet) -> Vec<GrantId> {
    set.heads().copied().collect()
}

proptest! {
    #![proptest_config(config())]

    /// Merge is set union: commutative, associative and idempotent, down to the bytes.
    #[test]
    fn merge_is_a_semilattice(ops in history()) {
        let r = run(&ops);
        let [a, b, c] = [&r.replicas[0], &r.replicas[1], &r.replicas[2]];
        prop_assert_eq!(merged(a, b), merged(b, a));
        prop_assert_eq!(merged(&merged(a, b), c), merged(a, &merged(b, c)));
        prop_assert_eq!(&merged(a, a), a);
        prop_assert_eq!(merged(a, b).to_bytes(), merged(b, a).to_bytes());
        prop_assert_eq!(merged(a, b).digest(), merged(b, a).digest());
    }

    /// Any parents-first insertion order gives the same set, digest and members.
    #[test]
    fn insertion_order_does_not_matter(ops in history(), noise in proptest::collection::vec(any::<u32>(), 64)) {
        let r = run(&ops);
        let rebuilt = rebuild(&r.union, &noise);
        prop_assert_eq!(rebuilt.digest(), r.union.digest());
        prop_assert_eq!(rebuilt.resolve(), r.union.resolve());
        prop_assert_eq!(&rebuilt, &r.union);
    }

    /// A grant whose parents are missing is refused with an error naming exactly those.
    #[test]
    fn missing_parents_are_named(ops in history()) {
        let r = run(&ops);
        let seed = r.union.iter().next().unwrap().clone();
        for grant in r.union.iter().skip(1) {
            let mut fresh = GrantSet::from_seed(seed.clone()).unwrap();
            let missing: Vec<GrantId> =
                grant.parents().iter().filter(|p| !fresh.contains(p)).copied().collect();
            let expected = if missing.is_empty() { Ok(true) } else { Err(Error::MissingParents(missing)) };
            prop_assert_eq!(fresh.insert(grant.clone()), expected);
        }
    }

    /// An inadmissible grant never enters, and a refused insert leaves the set unchanged.
    #[test]
    fn inadmissible_grants_never_enter(ops in history()) {
        let r = run(&ops);
        let set = &r.union;
        let mesh = set.mesh();
        let parents = heads(set);
        let refuse = |bytes: Vec<u8>, expected: Error| -> Result<(), TestCaseError> {
            let mut copy = set.clone();
            let grant = Grant::decode(&bytes).unwrap();
            prop_assert_eq!(copy.insert(grant), Err(expected));
            prop_assert_eq!(&copy, set);
            Ok(())
        };
        let elsewhere = MeshId::from_bytes([0x33; 32]);

        // The owner's grants: only the seed's owner key signs an owner add, never in a claimed
        // mesh, and never for the owner key itself (decision 0059).
        let no_owner = if set.owner().is_some() { Error::OwnerAsNode } else { Error::NotOwner };
        refuse(forge_owner_add(OUTSIDER, mesh, &parents, node(OUTSIDER)), Error::NotOwner)?;
        refuse(forge_owner_add(OWNER, mesh, &parents, node(OWNER)), no_owner)?;
        refuse(forge_owner_add(OWNER, elsewhere, &parents, node(OUTSIDER)), Error::WrongMesh)?;
        refuse(forge_add(OUTSIDER, mesh, &parents, node(OUTSIDER), &forge_invite(OUTSIDER, mesh, [0xaa; 16])), Error::IssuerNotMember)?;

        // A member signs what follows: the first key of the history that is one. A rooted mesh
        // the owner never admitted anyone to has none.
        let members = set.resolve();
        let Some(m) = (1..=KEYS).find(|&i| members.contains(&node(i))) else {
            prop_assert!(set.owner().is_some() && members.is_empty());
            return Ok(());
        };
        let fresh_invite = forge_invite(m, mesh, [0xaa; 16]);

        // The control: the hand encoder makes grants the set accepts.
        let mut copy = set.clone();
        let good = Grant::decode(&forge_add(m, mesh, &parents, node(OUTSIDER), &fresh_invite)).unwrap();
        prop_assert_eq!(copy.insert(good), Ok(true));

        refuse(forge_add(OUTSIDER, mesh, &parents, node(OUTSIDER), &fresh_invite), Error::IssuerNotMember)?;
        refuse(
            forge_add(m, mesh, &parents, node(OUTSIDER), &forge_invite(OUTSIDER, mesh, [0xab; 16])),
            Error::InviterNotMember,
        )?;
        refuse(
            forge_add(m, mesh, &parents, node(OUTSIDER), &forge_invite(m, elsewhere, [0xac; 16])),
            Error::WrongMesh,
        )?;
        refuse(forge_add(m, elsewhere, &parents, node(OUTSIDER), &fresh_invite), Error::WrongMesh)?;
        refuse(forge_remove(m, mesh, &parents, node(2)), Error::RemoveNotSupported)?;
        if set.owner().is_some() {
            refuse(forge_add(m, mesh, &parents, node(OWNER), &fresh_invite), Error::OwnerAsNode)?;
        }

        // Naming an ancestor of a head alongside the head.
        if !parents.contains(&mesh_seed(set)) {
            let mut redundant = parents.clone();
            redundant.push(mesh_seed(set));
            refuse(forge_add(m, mesh, &redundant, node(OUTSIDER), &fresh_invite), Error::RedundantParent)?;
        }

        // Reusing the token of an effective `Add` for another node, having seen it.
        let members = set.resolve();
        for grant in set.iter() {
            if let GrantKind::Add { invite, .. } = grant.kind()
                && members.is_effective(&grant.id())
            {
                refuse(
                    forge_add(m, mesh, &parents, node(OUTSIDER), invite.as_bytes()),
                    Error::TokenUsed,
                )?;
            }
        }
    }

    /// Decoding then taking the bytes back is the identity, for grants, invites and sets.
    #[test]
    fn round_trips(ops in history()) {
        let r = run(&ops);
        for grant in r.union.iter() {
            let again = Grant::decode(grant.as_bytes()).unwrap();
            prop_assert_eq!(again.as_bytes(), grant.as_bytes());
            prop_assert_eq!(&again, grant);
        }
        for invite in &r.invites {
            prop_assert_eq!(&Invite::decode(invite.as_bytes()).unwrap(), invite);
        }
        for set in r.replicas.iter().chain([&r.union]) {
            let bytes = set.to_bytes();
            let again = GrantSet::decode(&bytes).unwrap();
            prop_assert_eq!(again.to_bytes(), bytes);
            prop_assert_eq!(&again, set);
        }
    }

    /// Changing any one byte of a valid grant, invite or grant set makes it invalid: every
    /// byte is covered by a signature, a length, or the canonical order.
    #[test]
    fn every_byte_counts(ops in history(), at in any::<usize>(), flip in 1..=255u8) {
        let r = run(&ops);
        let corrupt = |bytes: &[u8]| {
            let mut bytes = bytes.to_vec();
            let i = at % bytes.len();
            bytes[i] ^= flip;
            bytes
        };
        for grant in r.union.iter() {
            prop_assert!(Grant::decode(&corrupt(grant.as_bytes())).is_err());
        }
        for invite in &r.invites {
            prop_assert!(Invite::decode(&corrupt(invite.as_bytes())).is_err());
        }
        prop_assert!(GrantSet::decode(&corrupt(&r.union.to_bytes())).is_err());
    }

    /// Truncating or extending a valid encoding makes it invalid.
    #[test]
    fn length_counts(ops in history(), cut in any::<usize>(), extra in 1..=255u8) {
        let r = run(&ops);
        let set = r.union.to_bytes();
        prop_assert!(GrantSet::decode(&set[..cut % set.len()]).is_err());
        let mut longer = set.clone();
        longer.push(extra);
        prop_assert_eq!(GrantSet::decode(&longer), Err(Error::TrailingBytes));
        for grant in r.union.iter() {
            let bytes = grant.as_bytes();
            prop_assert!(Grant::decode(&bytes[..cut % bytes.len()]).is_err());
        }
    }

    /// Arbitrary bytes never panic a decoder. If a set decodes, it is in canonical form.
    #[test]
    fn decoders_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..600)) {
        let _ = Grant::decode(&bytes);
        let _ = Invite::decode(&bytes);
        if let Ok(set) = GrantSet::decode(&bytes) {
            prop_assert_eq!(set.to_bytes(), bytes.clone());
        }
        if let Some(head) = bytes.first_chunk::<32>() {
            let _ = NodeId::from_bytes(*head);
        }
    }

    /// Every member has a chain of effective grants back to the seed: each member other than
    /// a claimed mesh's first node is admitted by an effective `Add` or owner add, and each
    /// effective `Add`'s issuer and inviter were admitted by effective grants among its
    /// ancestors. An owner add's issuer is the owner key the seed names, never a member.
    #[test]
    fn every_member_has_a_chain(ops in history()) {
        let r = run(&ops);
        let set = &r.union;
        let members = set.resolve();
        let seed = set.iter().next().unwrap();
        prop_assert!(members.is_effective(&seed.id()));
        let admitted_by = |node: &NodeId, scope: &BTreeSet<GrantId>| {
            seed.issuer().node().as_ref() == Some(node)
                || scope.iter().any(|id| {
                    members.is_effective(id)
                        && matches!(set.get(id).unwrap().kind(),
                            GrantKind::Add { subject, .. } | GrantKind::OwnerAdd { subject, .. } if subject == node)
                })
        };
        let all: BTreeSet<GrantId> = set.iter().map(Grant::id).collect();
        for member in members.iter() {
            prop_assert!(admitted_by(member, &all), "{member} has no effective grant");
        }
        for grant in set.iter() {
            if let GrantKind::OwnerAdd { .. } = grant.kind() {
                prop_assert_eq!(grant.issuer(), Issuer::Owner(set.owner().unwrap()));
            }
            if let GrantKind::Add { invite, .. } = grant.kind()
                && members.is_effective(&grant.id())
            {
                let past = ancestors(set, grant.id());
                prop_assert!(admitted_by(&grant.issuer().node().unwrap(), &past));
                prop_assert!(admitted_by(&invite.issuer(), &past));
            }
        }
    }

    /// Members never shrink: not under `merge`, and not under `insert`. Until removal exists,
    /// every admissible grant is effective.
    #[test]
    fn members_never_shrink(ops in history()) {
        let r = run(&ops);
        let contains_all = |big: &GrantSet, small: &GrantSet| {
            let big = big.resolve();
            small.resolve().iter().all(|m| big.contains(m))
        };
        for a in &r.replicas {
            for b in &r.replicas {
                prop_assert!(contains_all(&merged(a, b), a));
            }
            prop_assert!(contains_all(&r.union, a));
        }
        // Grant by grant, parents first: each insert keeps every member.
        let mut growing = GrantSet::from_seed(r.union.iter().next().unwrap().clone()).unwrap();
        for grant in r.union.iter().skip(1) {
            let before = growing.clone();
            growing.insert(grant.clone()).unwrap();
            prop_assert!(contains_all(&growing, &before));
        }
        let members = r.union.resolve();
        for grant in r.union.iter() {
            prop_assert!(members.is_effective(&grant.id()), "{} is not effective", grant.id());
        }
    }

    /// A token used for several nodes admits all of them, and is reported once, naming every
    /// `Add` that used it and every node they admitted. A token used for one node is not
    /// reported.
    #[test]
    fn a_token_used_for_two_nodes_admits_both_and_is_reported_once(ops in history()) {
        let r = run(&ops);
        let set = &r.union;
        let members = set.resolve();
        let mut uses: BTreeMap<(NodeId, [u8; 16]), BTreeMap<GrantId, NodeId>> = BTreeMap::new();
        for grant in set.iter() {
            if let GrantKind::Add { subject, invite, .. } = grant.kind() {
                uses.entry((invite.issuer(), invite.token()))
                    .or_default()
                    .insert(grant.id(), *subject);
            }
        }
        let mut expected = Vec::new();
        for ((inviter, token), adds) in &uses {
            let nodes: BTreeSet<NodeId> = adds.values().copied().collect();
            for node in &nodes {
                prop_assert!(members.contains(node));
            }
            if nodes.len() > 1 {
                expected.push((
                    *inviter,
                    *token,
                    adds.keys().copied().collect::<Vec<_>>(),
                    nodes.into_iter().collect::<Vec<_>>(),
                ));
            }
        }
        let reported: Vec<_> = members
            .conflicts()
            .iter()
            .map(|c| (c.inviter(), c.token(), c.adds().to_vec(), c.nodes().to_vec()))
            .collect();
        prop_assert_eq!(reported, expected);
    }
}

fn mesh_seed(set: &GrantSet) -> GrantId {
    set.iter().next().unwrap().id()
}

/// The generator reaches the cases the laws are about: concurrent branches, and one token used
/// for two nodes, including by members that were admitted with a token that was reused.
#[test]
fn histories_reach_conflicts() {
    let mut runner = TestRunner::deterministic();
    let (mut branches, mut conflicts, mut built_on) = (0, 0, 0);
    for _ in 0..300 {
        let ops = history().new_tree(&mut runner).unwrap().current();
        let r = run(&ops);
        let members = r.union.resolve();
        if r.union.heads().count() > 1 {
            branches += 1;
        }
        if !members.conflicts().is_empty() {
            conflicts += 1;
        }
        let disputed: BTreeSet<NodeId> = members
            .conflicts()
            .iter()
            .flat_map(|c| c.nodes().iter().copied())
            .collect();
        if r.union
            .iter()
            .any(|g| g.issuer().node().is_some_and(|n| disputed.contains(&n)))
        {
            built_on += 1;
        }
    }
    assert!(
        branches > 30,
        "only {branches} histories ended with concurrent heads"
    );
    assert!(
        conflicts > 10,
        "only {conflicts} histories used a token twice"
    );
    assert!(
        built_on > 0,
        "no history had a grant issued by a node a reused token admitted"
    );
}
