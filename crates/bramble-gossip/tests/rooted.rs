//! The laws of a mesh rooted in an owner key (decision 0059) that gossip carries, as property
//! tests on the in-test network of `common`: an admission makes a member alone (law 7), and
//! groups admitted by one owner key converge on contact (law 8).

mod common;

use std::collections::BTreeSet;

use bramble_gossip::{Command, Error, Reply};
use bramble_membership::{GrantSet, NodeId, OwnerSecret};
use common::*;
use proptest::prelude::*;

/// How many groups a run's nodes are dealt into, at most.
const GROUPS: u32 = 3;

proptest! {
    #![proptest_config(config(24))]

    /// Law 7: a node given `enter` with an admission naming it is a member at once, holding
    /// exactly the admission's grants, with no peer and no input but the command. Given one
    /// that names another node, it refuses, and nothing changes.
    #[test]
    fn an_admission_makes_a_member_alone(
        n in 2..6usize,
        who in any::<usize>(),
        owner in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
    ) {
        let owner = OwnerSecret::from_bytes(&owner);
        let mut net = Net::new(n);
        let (i, j) = (who % n, (who + 1) % n);
        let Ok(admission) = GrantSet::admission(&owner, nonce, net.id(i)) else {
            // The owner key is node i's key: never in practice, and refused.
            return Ok(());
        };
        prop_assert_eq!(
            net.command(j, Command::Enter { grants: admission.clone() }),
            Reply::Refused(Error::NotAdmitted)
        );
        prop_assert!(!net.is_member(j));
        prop_assert_eq!(
            net.command(i, Command::Enter { grants: admission.clone() }),
            Reply::Entered(admission.mesh())
        );
        prop_assert_eq!(net.node(i).grants(), Some(&admission));
        let members: BTreeSet<NodeId> = admission.resolve().iter().copied().collect();
        prop_assert_eq!(members, BTreeSet::from([net.id(i)]));
    }

    /// Law 8: nodes admitted by one owner key in groups that never met (each group's first node
    /// by the owner, every other node by the owner or by an invite of a member of its own
    /// group), grown apart over the links inside their groups, reach one digest and count each
    /// other members once the links between the groups come up, in any order of delivery.
    #[test]
    fn groups_of_one_owner_converge_on_contact(
        (n, edges, noise, picks) in shape(),
        owner in any::<[u8; 32]>(),
        deal in proptest::collection::vec(any::<u32>(), 9),
    ) {
        let net = groups_meet(n, &edges, noise, &picks, owner, &deal);
        if let Err(why) = one_mesh(&net) {
            prop_assert!(false, "{}", why);
        }
    }
}

/// Deals `n` nodes into groups by `deal`, links each group over the `edges` inside it, admits
/// each group's first node by the owner key and every other node by the owner or by an invite
/// of a member of its group (by `picks`), then brings up the `edges` across the groups.
fn groups_meet(
    n: usize,
    edges: &[(usize, usize)],
    noise: Vec<u32>,
    picks: &[u32],
    owner: [u8; 32],
    deal: &[u32],
) -> Net {
    let owner = OwnerSecret::from_bytes(&owner);
    let nonce = [0x6e; 32];
    let mut net = Net::new(n).with_noise(noise);
    let group: Vec<u32> = (0..n).map(|i| deal[i % deal.len()] % GROUPS).collect();
    let (inside, across): (Vec<_>, Vec<_>) =
        edges.iter().partition(|&&(a, b)| group[a] == group[b]);
    for &(a, b) in &inside {
        net.connect(a, b);
    }
    for i in 0..n {
        let first = (0..i).all(|k| group[k] != group[i]);
        let pick = picks[i % picks.len()];
        let inviter = (0..i)
            .filter(|&k| group[k] == group[i] && net.is_member(k))
            .nth(pick as usize % n.max(1));
        match inviter {
            Some(k) if !first && pick % 2 == 1 => {
                let invite = net.invite(k, [u8::try_from(i).unwrap(); 16]);
                net.join(i, invite);
            }
            _ => {
                // An owner key equal to a node's key is refused; the node then stays out, and
                // `one_mesh` says so. Never drawn in practice.
                if let Ok(admission) = GrantSet::admission(&owner, nonce, net.id(i)) {
                    let reply = net.command(i, Command::Enter { grants: admission });
                    assert!(matches!(reply, Reply::Entered(_)), "{reply:?}");
                }
            }
        }
        net.deliver_some(pick as usize % 5);
    }
    net.deliver_all();
    // Contact.
    for &(a, b) in &across {
        net.connect(a, b);
    }
    net.deliver_all();
    net.advance(2 * HB);
    net
}

/// Every node a member, all with one digest, each counting every node a member.
fn one_mesh(net: &Net) -> Result<(), String> {
    let all: BTreeSet<NodeId> = (0..net.len()).map(|i| net.id(i)).collect();
    let digest = net.node(0).grants().map(GrantSet::digest);
    for i in 0..net.len() {
        let Some(set) = net.node(i).grants() else {
            return Err(format!("node {i} is no member"));
        };
        if Some(set.digest()) != digest {
            return Err(format!("node {i} holds another digest"));
        }
        let members: BTreeSet<NodeId> = set.resolve().iter().copied().collect();
        if members != all {
            return Err(format!(
                "node {i} counts {} members of {}",
                members.len(),
                all.len()
            ));
        }
    }
    Ok(())
}

/// Found by law 8: two nodes still joining linked to each other only; one became a member
/// through another link while their `Hello`s crossed, and the other, holding no grants, never
/// asked it for any, and the member never told it its digest, so it waited for ever. A member
/// now tells a peer its digest when its own has changed since its `Hello` left.
#[test]
fn a_joiner_hears_a_peer_that_became_a_member_while_hellos_crossed() {
    let owner = [
        0, 2, 190, 144, 131, 42, 80, 129, 248, 68, 238, 56, 217, 85, 44, 92, 98, 162, 179, 46, 250,
        23, 35, 75, 39, 237, 37, 10, 118, 159, 10, 6,
    ];
    let edges = [
        (0, 1),
        (0, 2),
        (0, 3),
        (1, 6),
        (2, 5),
        (3, 4),
        (3, 7),
        (4, 7),
        (6, 8),
    ];
    let noise = vec![516_518_296, 174_216_312, 1_066_431_978, 156_258_650];
    let picks = [
        0,
        0,
        0,
        10_706_320,
        30_053_404,
        2,
        2_368_667_845,
        404_671_602,
        4_053_526_731,
    ];
    let deal = [
        1_673_024_211,
        2_136_589_978,
        2_456_703_386,
        1_648_456_214,
        4_208_161_848,
        1_548_339_140,
        3_867_973_542,
        491_125_712,
        715_109_069,
    ];
    let net = groups_meet(9, &edges, noise, &picks, owner, &deal);
    assert_eq!(one_mesh(&net), Ok(()));
}

/// A size, a connected topology on it, delivery noise and choices, as the gossip laws draw them.
type Shape = (usize, Vec<(usize, usize)>, Vec<u32>, Vec<u32>);

fn shape() -> impl Strategy<Value = Shape> {
    (0..4usize).prop_flat_map(|s| {
        let n = [2, 3, 5, 9][s];
        (
            Just(n),
            proptest::collection::vec(any::<u32>(), n),
            proptest::collection::vec((any::<u32>(), any::<u32>()), 0..n),
            proptest::collection::vec(any::<u32>(), 1..64),
            proptest::collection::vec(any::<u32>(), 16),
        )
            .prop_map(|(n, parents, extra, noise, picks)| {
                (n, topology(n, &parents, &extra), noise, picks)
            })
    })
}
