//! Placement: which boxes hold an object, by rendezvous hashing.
//!
//! Every node ranks the same candidates the same way, so placement needs no agreement beyond
//! the member set: an object goes to the `copies` candidates whose score for it is highest.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;

use bramble_membership::NodeId;

use crate::ObjectHash;
use crate::codec::{PLACE, sha256};

/// The score of `node` for `hash`: SHA-256 over the placement prefix, the object hash and the
/// node id. Higher wins.
pub(crate) fn score(hash: &ObjectHash, node: &NodeId) -> [u8; 32] {
    sha256(&[PLACE, hash.as_bytes(), node.as_bytes()])
}

/// `candidates` in placement order for `hash`: the highest score first. Node ids are distinct,
/// so no two scores tie except by a SHA-256 collision, which is broken by the id.
pub(crate) fn rank<'a, I>(hash: &ObjectHash, candidates: I) -> Vec<NodeId>
where
    I: IntoIterator<Item = &'a NodeId>,
{
    let mut scored: Vec<([u8; 32], NodeId)> = candidates
        .into_iter()
        .map(|n| (score(hash, n), *n))
        .collect();
    scored.sort_unstable_by(|a, b| b.cmp(a));
    scored.into_iter().map(|(_, n)| n).collect()
}

/// A ranking with the boxes in reserve moved after the others (decision 0031), each part in
/// the order it had. With no box in reserve this is the ranking itself.
pub(crate) fn reserve_last(ranked: Vec<NodeId>, reserve: &BTreeSet<NodeId>) -> Vec<NodeId> {
    let (mut first, last): (Vec<NodeId>, Vec<NodeId>) =
        ranked.into_iter().partition(|n| !reserve.contains(n));
    first.extend(last);
    first
}

/// A ranking split by site (decision 0026): one queue per site label (a box that states none
/// is in the queue of the empty label), each in ranking order, the queues in the order of their
/// first box. The same rule as `bramble-apps`' placement, copied: it is a few lines.
pub(crate) fn by_site(
    ranked: &[NodeId],
    sites: &BTreeMap<NodeId, Vec<u8>>,
) -> Vec<VecDeque<NodeId>> {
    let mut order: Vec<&[u8]> = Vec::new();
    let mut queues: Vec<VecDeque<NodeId>> = Vec::new();
    for n in ranked {
        let site = sites.get(n).map_or(&[][..], Vec::as_slice);
        match order.iter().position(|s| *s == site) {
            Some(i) => {
                if let Some(q) = queues.get_mut(i) {
                    q.push_back(*n);
                }
            }
            None => {
                order.push(site);
                queues.push(VecDeque::from([*n]));
            }
        }
    }
    queues
}

/// Walks a ranking split by site in rounds, each round offering the next box of every site in
/// turn to `counts`, and returns the first `want` boxes it counted. A box it does not count is
/// passed over and its site offers its next one in the same round. With one site this is the
/// ranking itself, skipping what is not counted.
pub(crate) fn walk<F>(mut queues: Vec<VecDeque<NodeId>>, want: usize, mut counts: F) -> Vec<NodeId>
where
    F: FnMut(&NodeId) -> bool,
{
    let mut out = Vec::new();
    while out.len() < want && queues.iter().any(|q| !q.is_empty()) {
        for q in &mut queues {
            while let Some(b) = q.pop_front() {
                if counts(&b) {
                    out.push(b);
                    break;
                }
            }
            if out.len() >= want {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use alloc::vec;
    use bramble_membership::SecretKey;
    use proptest::prelude::*;

    fn ids(n: u8) -> Vec<NodeId> {
        (1..=n)
            .map(|k| SecretKey::from_bytes(&[k; 32]).node_id())
            .collect()
    }

    proptest! {
        /// Where no box states a site, the walk is the ranking with what is not counted left
        /// out: placement as before sites.
        #[test]
        fn one_site_is_the_ranking(
            n in 1u8..10,
            want in 0usize..12,
            skip in proptest::collection::btree_set(0usize..10, 0..5),
            hash in any::<[u8; 32]>(),
        ) {
            let ranked = rank(&ObjectHash::from_bytes(hash), &ids(n));
            let counted = |m: &NodeId| !skip.iter().any(|i| ranked.get(*i) == Some(m));
            let got = walk(by_site(&ranked, &BTreeMap::new()), want, counted);
            let expected: Vec<NodeId> =
                ranked.iter().filter(|m| counted(m)).take(want).copied().collect();
            prop_assert_eq!(got, expected);
        }

        /// The first copies cover as many sites as there are, up to the count.
        #[test]
        fn copies_spread_over_sites(
            n in 1u8..12,
            want in 1usize..5,
            labels in proptest::collection::vec(0u8..3, 12),
            hash in any::<[u8; 32]>(),
        ) {
            let all = ids(n);
            let ranked = rank(&ObjectHash::from_bytes(hash), &all);
            let sites: BTreeMap<NodeId, Vec<u8>> =
                all.iter().zip(&labels).map(|(m, l)| (*m, vec![*l])).collect();
            let got = walk(by_site(&ranked, &sites), want, |_| true);
            let present: BTreeSet<&Vec<u8>> = sites.values().collect();
            let covered: BTreeSet<&Vec<u8>> = got.iter().filter_map(|m| sites.get(m)).collect();
            prop_assert_eq!(got.len(), want.min(all.len()));
            prop_assert_eq!(covered.len(), present.len().min(got.len()));
        }

        /// With no box in reserve, placement is the spread ranking as before (decision 0031).
        #[test]
        fn no_reserve_changes_nothing(
            n in 1u8..10,
            want in 0usize..12,
            labels in proptest::collection::vec(0u8..3, 10),
            hash in any::<[u8; 32]>(),
        ) {
            let all = ids(n);
            let ranked = rank(&ObjectHash::from_bytes(hash), &all);
            let sites: BTreeMap<NodeId, Vec<u8>> =
                all.iter().zip(&labels).map(|(m, l)| (*m, vec![*l])).collect();
            let before = walk(by_site(&ranked, &sites), want, |_| true);
            let after = walk(
                by_site(&reserve_last(ranked.clone(), &BTreeSet::new()), &sites),
                want,
                |_| true,
            );
            prop_assert_eq!(before, after);
        }

        /// A box in reserve is taken only once every counted box of its site that is not in
        /// reserve has been; boxes in reserve still fill what the others cannot; and the
        /// copies still cover as many sites as have a counted box.
        #[test]
        fn reserve_is_taken_last_at_its_site(
            n in 1u8..12,
            want in 0usize..14,
            labels in proptest::collection::vec(0u8..3, 12),
            reserved in proptest::collection::vec(any::<bool>(), 12),
            skipped in proptest::collection::vec(proptest::bool::weighted(0.2), 12),
            hash in any::<[u8; 32]>(),
        ) {
            let all = ids(n);
            let ranked = rank(&ObjectHash::from_bytes(hash), &all);
            let sites: BTreeMap<NodeId, Vec<u8>> =
                all.iter().zip(&labels).map(|(m, l)| (*m, vec![*l])).collect();
            let reserve: BTreeSet<NodeId> =
                all.iter().zip(&reserved).filter(|(_, r)| **r).map(|(m, _)| *m).collect();
            let skip: BTreeSet<NodeId> =
                all.iter().zip(&skipped).filter(|(_, s)| **s).map(|(m, _)| *m).collect();
            let counted = |m: &NodeId| !skip.contains(m);
            let got = walk(by_site(&reserve_last(ranked, &reserve), &sites), want, counted);
            let eligible: Vec<&NodeId> = all.iter().filter(|m| counted(m)).collect();
            prop_assert_eq!(got.len(), want.min(eligible.len()));
            for r in got.iter().filter(|m| reserve.contains(*m)) {
                for m in &eligible {
                    if !reserve.contains(*m) && sites.get(*m) == sites.get(r) {
                        prop_assert!(got.contains(*m), "a box in reserve taken before its site-mate");
                    }
                }
            }
            let present: BTreeSet<&Vec<u8>> = eligible.iter().filter_map(|m| sites.get(*m)).collect();
            let covered: BTreeSet<&Vec<u8>> = got.iter().filter_map(|m| sites.get(m)).collect();
            prop_assert_eq!(covered.len(), present.len().min(got.len()));
        }
    }

    #[test]
    fn a_phone_at_the_cabin_stands_in_only_for_its_site_mate() {
        // Two boxes at home, a box and a phone (in reserve) at the cabin; two copies.
        let all = ids(4);
        let (home, cabin) = (b"home".to_vec(), b"cabin".to_vec());
        let sites: BTreeMap<NodeId, Vec<u8>> = [
            (all[0], home.clone()),
            (all[1], home),
            (all[2], cabin.clone()),
            (all[3], cabin),
        ]
        .into_iter()
        .collect();
        let reserve = BTreeSet::from([all[3]]);
        for h in 0u8..32 {
            let ranked = reserve_last(rank(&ObjectHash::from_bytes([h; 32]), &all), &reserve);
            // Everything up: one copy at home, the other on the cabin's box, never the phone.
            let chosen = walk(by_site(&ranked, &sites), 2, |_| true);
            assert!(chosen.contains(&all[2]) && !chosen.contains(&all[3]));
            // The cabin's box gone: the phone stands in for it, not a second box at home.
            let active = walk(by_site(&ranked, &sites), 2, |m| *m != all[2]);
            assert!(active.contains(&all[3]));
            // A home box gone: the other home box stands in; the phone is still not used.
            let at_home = chosen.iter().find(|m| **m != all[2]).copied().unwrap();
            let active = walk(by_site(&ranked, &sites), 2, |m| *m != at_home);
            assert!(!active.contains(&all[3]));
        }
    }
}
