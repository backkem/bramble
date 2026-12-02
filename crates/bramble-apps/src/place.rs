//! Placement: which boxes run an app, by rendezvous hashing over the eligible members, spread
//! over the sites the members state (decision 0026).

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;

use bramble_membership::NodeId;

use crate::codec::{PLACE, sha256};

/// The score of `node` for the app `name`: SHA-256 over the placement prefix, the name's
/// length (one byte, at most 63) and bytes, and the node id. Higher ranks first.
pub(crate) fn score(name: &str, node: &NodeId) -> [u8; 32] {
    let len = [u8::try_from(name.len()).unwrap_or(u8::MAX)];
    sha256(&[PLACE, &len, name.as_bytes(), node.as_bytes()])
}

/// `candidates` in placement order for the app `name`, the highest score first. Node ids are
/// distinct, so scores tie only by a SHA-256 collision, broken by the id.
pub(crate) fn rank<'a, I>(name: &str, candidates: I) -> Vec<NodeId>
where
    I: IntoIterator<Item = &'a NodeId>,
{
    let mut scored: Vec<([u8; 32], NodeId)> = candidates
        .into_iter()
        .map(|n| (score(name, n), *n))
        .collect();
    scored.sort_unstable_by(|a, b| b.cmp(a));
    scored.dedup_by(|a, b| a.1 == b.1);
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

/// A ranking split by site: one queue per site label (a box that states none is in the queue
/// of the empty label), each in ranking order, the queues in the order of their first box.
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
/// turn to `counts`, and returns the first `want` boxes it counted, in the order counted. A box
/// it does not count is passed over and its site offers its next one in the same round. With
/// one site this is the ranking itself, skipping what is not counted.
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

    #[test]
    fn two_sites_get_one_each_first() {
        let all = ids(4);
        let ranked = rank("web", &all);
        // The two best boxes at one site, the others at another.
        let sites: BTreeMap<NodeId, Vec<u8>> = ranked
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, if i < 2 { b"a".to_vec() } else { b"b".to_vec() }))
            .collect();
        let order = walk(by_site(&ranked, &sites), 4, |_| true);
        assert_eq!(order, vec![ranked[0], ranked[2], ranked[1], ranked[3]]);
        // The best box of site b is down: its site's next one takes its place.
        let placed = walk(by_site(&ranked, &sites), 2, |n| *n != ranked[2]);
        assert_eq!(placed, vec![ranked[0], ranked[3]]);
    }

    proptest! {
        /// Where no box states a site (or every box states the same one), the walk is the
        /// ranking with what is not counted left out: placement as before sites.
        #[test]
        fn one_site_is_the_ranking(
            n in 1u8..10,
            want in 0usize..12,
            skip in proptest::collection::btree_set(0usize..10, 0..5),
            label in proptest::option::of(proptest::collection::vec(any::<u8>(), 1..4)),
        ) {
            let ranked = rank("web", &ids(n));
            let sites: BTreeMap<NodeId, Vec<u8>> = match &label {
                Some(l) => ranked.iter().map(|m| (*m, l.clone())).collect(),
                None => BTreeMap::new(),
            };
            let counted = |m: &NodeId| !skip.iter().any(|i| ranked.get(*i) == Some(m));
            let got = walk(by_site(&ranked, &sites), want, counted);
            let expected: Vec<NodeId> =
                ranked.iter().filter(|m| counted(m)).take(want).copied().collect();
            prop_assert_eq!(got, expected);
        }

        /// The first boxes of the walk cover as many sites as there are, up to `want`; no box
        /// comes twice; and every box counted is among them once `want` allows.
        #[test]
        fn the_walk_spreads(
            n in 1u8..12,
            want in 0usize..14,
            labels in proptest::collection::vec(0u8..4, 12),
        ) {
            let all = ids(n);
            let ranked = rank("web", &all);
            let sites: BTreeMap<NodeId, Vec<u8>> = all
                .iter()
                .zip(&labels)
                .map(|(m, l)| (*m, vec![*l]))
                .collect();
            let got = walk(by_site(&ranked, &sites), want, |_| true);
            prop_assert_eq!(got.len(), want.min(ranked.len()));
            prop_assert_eq!(got.iter().collect::<BTreeSet<_>>().len(), got.len());
            let present: BTreeSet<&Vec<u8>> = sites.values().collect();
            let covered: BTreeSet<&Vec<u8>> =
                got.iter().filter_map(|m| sites.get(m)).collect();
            prop_assert_eq!(covered.len(), present.len().min(got.len()));
            // Within a site, the ranking's order holds.
            for site in &present {
                let mine: Vec<&NodeId> = got.iter().filter(|m| sites.get(m) == Some(site)).collect();
                let in_rank: Vec<&NodeId> = ranked
                    .iter()
                    .filter(|m| sites.get(m) == Some(site))
                    .take(mine.len())
                    .collect();
                prop_assert_eq!(mine, in_rank);
            }
        }

        /// With no box in reserve, placement is the spread ranking as before (decision 0031).
        #[test]
        fn no_reserve_changes_nothing(
            n in 1u8..10,
            want in 0usize..12,
            labels in proptest::collection::vec(0u8..3, 10),
        ) {
            let all = ids(n);
            let ranked = rank("web", &all);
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
        /// replicas still cover as many sites as have a counted box.
        #[test]
        fn reserve_is_taken_last_at_its_site(
            n in 1u8..12,
            want in 0usize..14,
            labels in proptest::collection::vec(0u8..3, 12),
            reserved in proptest::collection::vec(any::<bool>(), 12),
            skipped in proptest::collection::vec(proptest::bool::weighted(0.2), 12),
        ) {
            let all = ids(n);
            let ranked = rank("web", &all);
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
    fn a_phone_runs_a_replica_only_where_its_site_has_no_other() {
        // Two boxes at home, a box and a phone (in reserve) at the cabin; two replicas.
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
        let ranked = reserve_last(rank("web", &all), &reserve);
        assert_eq!(ranked.last(), Some(&all[3]));
        let placed = walk(by_site(&ranked, &sites), 2, |_| true);
        assert!(placed.contains(&all[2]) && !placed.contains(&all[3]));
        // The cabin's box skipped: the phone takes its place.
        let placed = walk(by_site(&ranked, &sites), 2, |m| *m != all[2]);
        assert!(placed.contains(&all[3]));
        // Alone, the phone runs it.
        let alone = walk(by_site(&ranked, &sites), 2, |m| *m == all[3]);
        assert_eq!(alone, vec![all[3]]);
    }
}
