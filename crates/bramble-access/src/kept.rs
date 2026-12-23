//! The resolution a record set keeps (`spec/records.md`, section 7), changed by each record that
//! enters rather than worked out again: the same function as [`crate::resolve`]'s whole resolve,
//! which the tests keep as its oracle.
//!
//! Resolution is two passes over the records (section 7): step 1 applies the takings back in their
//! order, step 2 decides every record. Both read one state, a function of the takings back applied
//! so far: for each record what took it (`taken0`: what ended it or what it is about; `taken`: that
//! and the keys ended under it), whether it is effective, and the keys ended. Each of those reads
//! only records in the record's past, and the keys ended, so a change is carried from where it
//! happens to what depends on it, in canonical order, by the set's reverse indexes (what relies on a
//! record, what is about it, what binds a key). What comes out (the view and the rest) is kept per
//! key: each effective record adds to it and a record that falls takes away.
//!
//! A record that enters is decided against this state. A taking back is also put in step 1's order:
//! the takings back step 1 visited from the first concurrent with it on are undone, the last first,
//! and visited again with it in order (made on every head, it is simply the last). Only a record
//! that ends a key works the state out again from nothing, as the first resolve does: one pass in
//! canonical order and the takings back in their order, each carried as above. The resolution of a
//! record's past, which admissibility reads, is this state less what is concurrent with the record:
//! its takings back, if they are the last step 1 visited, undone, its records taken away, and all
//! put back after; where a taking back of the past was visited after one of them, or one of them
//! ended a key, that past is worked out again alone.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::model::{
    MeshId, PrincipalId, PrincipalKind, PrincipalRef, RecordId, ResourceId, ScopeId, Subject,
    SystemKind, Target,
};
use crate::record::{CoseKey, RecordKind, SubjectText, open};
use crate::resolve::{
    Conflict, KeyOf, Resolution, bound_key, delegation_of, grant_of, latest_end, principal, ranks,
};
use crate::set::{Held, RecordSet};
use crate::view::{Credential, Entry, NameKey, SecretEntry, View, node_id, standing_id};

/// A grant in the view, by record id and part.
type GrantKey = (RecordId, u8);

/// The resolution a set keeps, and what it is kept by.
#[derive(Clone, Debug)]
pub(crate) struct Kept {
    pub(crate) res: Resolution,
    /// What took each record that something took: the takings back that ended it or what it is
    /// about (`taken0`), and those with the keys ended under it (`taken`). Absent: nothing.
    taken0: BTreeMap<RecordId, BTreeSet<RecordId>>,
    taken: BTreeMap<RecordId, BTreeSet<RecordId>>,
    /// Each key ended, with the takings back that ended it.
    k0: BTreeMap<[u8; 32], BTreeSet<RecordId>>,
    acc: Acc,
    /// Ranks and sealing keys to work out again before the state is read.
    ranks_dirty: bool,
    sealing_dirty: bool,
    /// Kept by the oracle (a test-only mutation was on): nothing but `res` holds.
    pub(crate) oracle: bool,
    /// The takings back in the order step 1 visited them.
    visited: Vec<RecordId>,
    /// Where each of them is in that order.
    visited_at: BTreeMap<RecordId, usize>,
}

/// What the view is made from, per key.
#[derive(Clone, Debug, Default)]
struct Acc {
    /// The effective records that bind each key, whose credential each makes it and until when.
    keys_seen: BTreeMap<[u8; 32], BTreeMap<RecordId, Credential>>,
    /// The effective records that give each name, and what each names.
    naming: BTreeMap<NameKey, BTreeMap<RecordId, [u8; 32]>>,
    /// The name each name gives its one thing, if it names one: the thing, and its giver's place.
    named: BTreeMap<NameKey, (PrincipalId, (u32, RecordId))>,
    /// The names given each principal, by their givers' place: the last is its name in lines.
    names_of: BTreeMap<PrincipalId, BTreeMap<(u32, RecordId), String>>,
    /// Each node's effective membership grants, in canonical order: the first is its own.
    membership: BTreeMap<PrincipalId, BTreeSet<(u32, RecordId)>>,
    /// Each invite token's nodes, with how many effective grants admit each.
    tokens: BTreeMap<(PrincipalId, Vec<u8>), BTreeMap<PrincipalId, u32>>,
    /// The effective sealing-key records, by the credential that signed each and their issuer.
    sealing: BTreeMap<[u8; 32], BTreeMap<PrincipalId, BTreeSet<RecordId>>>,
    /// The conflicts sealing keys made, as last worked out.
    sealing_conflicts: Vec<Conflict>,
    /// Each group: how many effective statements state it, and its members with how many
    /// effective records put each in it.
    groups: BTreeMap<[u8; 32], (u32, BTreeMap<PrincipalRef, u32>)>,
    /// The view's grants of this mesh's issuers, by issuer.
    issued: BTreeMap<PrincipalId, BTreeSet<GrantKey>>,
    /// The view's grants to one principal of this mesh, by that principal.
    to: BTreeMap<PrincipalId, BTreeSet<GrantKey>>,
    /// How many of the view's grants name each group, and each scope's services: a member or a
    /// service of one makes ranks worked out again.
    to_groups: BTreeMap<[u8; 32], u32>,
    to_services: BTreeMap<ScopeId, u32>,
    /// The conflict each key, name and token makes, as last worked out.
    key_conflict: BTreeMap<[u8; 32], Conflict>,
    name_conflict: BTreeMap<NameKey, Conflict>,
    token_conflict: BTreeMap<(PrincipalId, Vec<u8>), Conflict>,
}

/// Which records a resolution is of: all, or a record's past (closed under parents).
#[derive(Clone, Copy)]
pub(crate) enum Within<'a> {
    All,
    /// Every record but these, which are closed under children.
    AllBut(&'a BTreeSet<RecordId>),
}

impl Within<'_> {
    fn has(&self, id: &RecordId) -> bool {
        match self {
            Within::All => true,
            Within::AllBut(c) => !c.contains(id),
        }
    }
}

/// Records to decide again, in canonical order.
type Queue = BTreeSet<(u32, RecordId)>;

impl Kept {
    /// The resolution of nothing but the seed's statements.
    fn empty(mesh: MeshId) -> Kept {
        let view = View::rooted(mesh);
        let mut acc = Acc::default();
        for ((id, part), g) in &view.grants {
            acc.add_grant_index(&view, (*id, *part), g);
        }
        let effective = (1..=7).map(|n| standing_id(mesh, n)).collect();
        let mut rank = BTreeMap::new();
        rank.insert(view.owner, 0);
        Kept {
            res: Resolution {
                view,
                effective,
                ended: BTreeSet::new(),
                ended_by: BTreeMap::new(),
                applied: Vec::new(),
                ended_keys: BTreeSet::new(),
                keys: BTreeMap::new(),
                twice: BTreeSet::new(),
                sealing: BTreeMap::new(),
                membership: BTreeMap::new(),
                stated: BTreeMap::new(),
                tokens: BTreeMap::new(),
                rank,
                conflicts: BTreeSet::new(),
            },
            taken0: BTreeMap::new(),
            taken: BTreeMap::new(),
            k0: BTreeMap::new(),
            acc,
            ranks_dirty: true,
            sealing_dirty: false,
            oracle: false,
            visited: Vec::new(),
            visited_at: BTreeMap::new(),
        }
    }

    /// What the oracle resolved, kept as it is (a test-only mutation is on).
    #[cfg(feature = "mutation")]
    pub(crate) fn oracle(res: Resolution) -> Kept {
        let mut k = Kept::empty(res.view.mesh);
        k.res = res;
        k.oracle = true;
        k
    }

    /// Resolves `set` (or its records `within`) from nothing: every record decided in canonical
    /// order with no taking back applied, then the takings back in step 1's order, each carried to
    /// what depends on what it ends.
    pub(crate) fn fresh(set: &RecordSet, within: Within<'_>) -> Kept {
        let mut k = Kept::empty(set.mesh);
        let mut queue = Queue::new();
        for h in set.canonical().filter(|h| within.has(&h.record.id)) {
            queue.insert((h.depth, h.record.id));
        }
        k.decide(set, within, queue);
        // Step 1: each taking back once the takings back in its past are visited, the lowest
        // (rank, id) first.
        let mut frontier: BTreeMap<RecordId, Vec<RecordId>> = BTreeMap::new();
        let mut waiting: BTreeMap<RecordId, usize> = BTreeMap::new();
        let mut next: BTreeMap<RecordId, Vec<RecordId>> = BTreeMap::new();
        let mut ready: BTreeSet<(u32, RecordId)> = BTreeSet::new();
        for h in set.canonical().filter(|h| within.has(&h.record.id)) {
            let id = h.record.id;
            let mut f: Vec<RecordId> = h
                .record
                .claims
                .parents
                .iter()
                .flatten()
                .filter_map(|p| frontier.get(p))
                .flatten()
                .copied()
                .collect();
            f.sort_unstable();
            f.dedup();
            let f: Vec<RecordId> = f
                .iter()
                .filter(|a| !f.iter().any(|b| b != *a && set.in_past(b, a)))
                .copied()
                .collect();
            if h.record.kind == RecordKind::TakingBack {
                waiting.insert(id, f.len());
                if f.is_empty() {
                    ready.insert((h.rank, id));
                }
                for p in f {
                    next.entry(p).or_default().push(id);
                }
                frontier.insert(id, alloc::vec![id]);
            } else {
                frontier.insert(id, f);
            }
        }
        drop(frontier);
        while let Some((_, t)) = ready.pop_first() {
            k.step_one(set, within, t);
            for s in next.remove(&t).unwrap_or_default() {
                if let Some(w) = waiting.get_mut(&s) {
                    *w = w.saturating_sub(1);
                    if *w == 0
                        && let Some(h) = set.get(&s)
                    {
                        ready.insert((h.rank, s));
                    }
                }
            }
        }
        k.flush(set);
        k
    }

    /// Step 1 for the taking back `t`: applied if what it relied on is not gone for it.
    fn step_one(&mut self, set: &RecordSet, within: Within<'_>, t: RecordId) {
        let Some(h) = set.get(&t) else { return };
        self.visited_at.insert(t, self.visited.len());
        self.visited.push(t);
        if mutated!(TakingBackIgnored) {
            return;
        }
        // Its footing, judged with the takings back applied before it but those tied with it (its
        // rank, unseen). This state counts the tied ones too, and neither its yes nor its no is the
        // answer without them: one of them may have ended the footing, or be the only one that saw
        // a record the footing stands on ("seen stays") where another ended what is under it. So
        // with one tied it is judged again without them, unless nothing under it was ever taken.
        let holds =
            if !self.untouched(set, h) && crate::resolve::any_tied(set, &self.res.applied, h) {
                let records: Vec<&Held> = set
                    .canonical()
                    .filter(|r| within.has(&r.record.id))
                    .collect();
                crate::resolve::applies_apart(set, &records, &self.res.applied, h)
            } else {
                !h.deps.iter().any(|d| self.gone_for(set, *d, t))
            };
        if !holds {
            return;
        }
        self.res.applied.push(t);
        let ends: Vec<RecordId> = h.record.claims.ends.iter().flatten().copied().collect();
        for e in &ends {
            self.res.ended_by.entry(*e).or_default().push(t);
            self.res.ended.insert(*e);
        }
        self.carry(set, within, &ends);
    }

    /// The record `id`, admitted, has entered `set`: the kept resolution is changed by it, or
    /// worked out again where it could change step 1.
    pub(crate) fn enter(&mut self, set: &RecordSet, id: RecordId) {
        if self.oracle {
            *self = Kept::fresh(set, Within::All);
            return;
        }
        let Some(h) = set.get(&id) else { return };
        let ends_a_key = bound_key(h).is_some_and(|k| {
            let t0 = self.taken0_of(set, Within::All, h);
            !t0.is_empty() && self.k0.get(&k).is_none_or(|e| !t0.is_subset(e))
        });
        if ends_a_key {
            *self = Kept::fresh(set, Within::All);
            return;
        }
        let mut queue = Queue::new();
        queue.insert((h.depth, id));
        self.decide(set, Within::All, queue);
        if h.record.kind == RecordKind::TakingBack {
            // Step 1 visits it after every taking back in its past and before none of them: the
            // takings back it visited from the first that is not in its past on are undone and
            // visited again with it, in step 1's order. Made on every head, it is the last.
            let from = set
                .concurrent(&id)
                .filter_map(|c| self.visited_at.get(c))
                .min()
                .copied()
                .unwrap_or(self.visited.len());
            let n = self.visited.len().saturating_sub(from);
            let mut again = self.undo(set, n);
            again.push(id);
            self.visit(set, again);
        }
        self.flush(set);
    }

    /// Undoes the last `n` takings back step 1 visited, the last first: them, in the order it
    /// visited them.
    fn undo(&mut self, set: &RecordSet, n: usize) -> Vec<RecordId> {
        let mut undone = Vec::new();
        for _ in 0..n {
            let Some(t) = self.visited.pop() else { break };
            self.visited_at.remove(&t);
            undone.push(t);
            if self.res.applied.last() != Some(&t) {
                continue;
            }
            self.res.applied.pop();
            let ends: Vec<RecordId> = set
                .get(&t)
                .map(|h| h.record.claims.ends.iter().flatten().copied().collect())
                .unwrap_or_default();
            for e in &ends {
                if let Some(by) = self.res.ended_by.get_mut(e) {
                    by.retain(|x| *x != t);
                    if by.is_empty() {
                        self.res.ended_by.remove(e);
                        self.res.ended.remove(e);
                    }
                }
            }
            self.carry(set, Within::All, &ends);
        }
        undone.reverse();
        undone
    }

    /// Visits `takings` (every taking back in the past of each is visited, or among them) in
    /// step 1's order: each once the others in its past are, the lowest (rank, id) first.
    fn visit(&mut self, set: &RecordSet, mut takings: Vec<RecordId>) {
        while !takings.is_empty() {
            let next = takings
                .iter()
                .enumerate()
                .filter(|(_, t)| !takings.iter().any(|o| o != *t && set.in_past(t, o)))
                .min_by_key(|(_, t)| (set.get(t).map_or(u32::MAX, |h| h.rank), **t))
                .map(|(i, _)| i);
            let Some(i) = next else { break };
            let t = takings.remove(i);
            self.step_one(set, Within::All, t);
        }
    }

    /// How many takings back of `concurrent` step 1 visited, if they are the last it visited;
    /// none, if taking `concurrent` away cannot leave the resolution of what remains (a taking
    /// back of the rest was visited after one of them, or one of them ended a key).
    pub(crate) fn can_take_away(
        &self,
        set: &RecordSet,
        concurrent: &BTreeSet<RecordId>,
    ) -> Option<usize> {
        if self.oracle {
            return None;
        }
        let takings = concurrent
            .iter()
            .filter(|c| {
                set.get(c)
                    .is_some_and(|h| h.record.kind == RecordKind::TakingBack)
            })
            .count();
        let last = self
            .visited
            .get(self.visited.len().checked_sub(takings)?..)?;
        let ends_a_key =
            |c: &RecordId| self.taken0.contains_key(c) && set.get(c).and_then(bound_key).is_some();
        (last.iter().all(|t| concurrent.contains(t)) && !concurrent.iter().any(ends_a_key))
            .then_some(takings)
    }

    /// Takes `concurrent` (closed under children) away: the resolution of the rest. Its
    /// `takings` takings back, the last step 1 visited, are undone first, the last first; what
    /// comes back is them, in the order step 1 visited them, for [`Kept::put_back`].
    pub(crate) fn take_away(
        &mut self,
        set: &RecordSet,
        concurrent: &BTreeSet<RecordId>,
        takings: usize,
    ) -> Vec<RecordId> {
        let undone = self.undo(set, takings);
        let mut gone: Vec<&Held> = concurrent.iter().filter_map(|c| set.get(c)).collect();
        gone.sort_unstable_by_key(|h| core::cmp::Reverse((h.depth, h.record.id)));
        for h in gone {
            let id = h.record.id;
            if self.res.effective.remove(&id) {
                self.unapply(set, h);
            }
            self.taken0.remove(&id);
            self.taken.remove(&id);
        }
        self.flush(set);
        undone
    }

    /// Puts back what [`Kept::take_away`] took: the records, then the takings back it undid,
    /// visited again in the order step 1 visited them.
    pub(crate) fn put_back(
        &mut self,
        set: &RecordSet,
        concurrent: &BTreeSet<RecordId>,
        undone: &[RecordId],
    ) {
        let mut queue = Queue::new();
        for h in concurrent.iter().filter_map(|c| set.get(c)) {
            queue.insert((h.depth, h.record.id));
        }
        self.decide(set, Within::All, queue);
        for t in undone {
            self.step_one(set, Within::All, *t);
        }
        self.flush(set);
    }

    // ---- Step 1's and step 2's state. ----

    /// What took `id`, as `taken0` says: for a standing grant, what ended it.
    fn t0(&self, id: &RecordId) -> Option<&BTreeSet<RecordId>> {
        self.taken0.get(id)
    }

    /// What took `id`, as `taken` says; for a standing grant, what ended it.
    fn taken_any(&self, set: &RecordSet, id: &RecordId, t: RecordId) -> bool {
        let saw = |by: &RecordId| set.in_past(by, &t);
        match self.taken.get(id) {
            Some(ts) => ts.iter().any(saw),
            None if set.get(id).is_none() => self
                .res
                .ended_by
                .get(id)
                .is_some_and(|ts| ts.iter().any(saw)),
            None => false,
        }
    }

    /// Whether no applied taking back took anything `h` stands on, at any depth: then all of it
    /// is effective, with these takings back or with fewer.
    fn untouched(&self, set: &RecordSet, h: &Held) -> bool {
        let mut under: Vec<RecordId> = h.deps.clone();
        let mut seen: BTreeSet<RecordId> = BTreeSet::new();
        while let Some(d) = under.pop() {
            if !seen.insert(d) {
                continue;
            }
            if self.taken.contains_key(&d) || self.res.ended_by.contains_key(&d) {
                return false;
            }
            if let Some(dh) = set.get(&d) {
                under.extend(dh.deps.iter().chain(&dh.about).copied());
            }
        }
        true
    }

    /// Whether `d` is gone for `r`: not effective, and not taken by a taking back that saw `r`.
    fn gone_for(&self, set: &RecordSet, d: RecordId, r: RecordId) -> bool {
        !self.res.effective.contains(&d) && (mutated!(SeenFalls) || !self.taken_any(set, &d, r))
    }

    /// `taken0` of `h` from its inputs: what ended it, and what took what it is about.
    fn taken0_of(&self, set: &RecordSet, within: Within<'_>, h: &Held) -> BTreeSet<RecordId> {
        let mut t: BTreeSet<RecordId> = self
            .res
            .ended_by
            .get(&h.record.id)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        for a in &h.about {
            if set.get(a).is_some() {
                if within.has(a) {
                    t.extend(self.t0(a).into_iter().flatten());
                }
            } else {
                t.extend(self.res.ended_by.get(a).into_iter().flatten());
            }
        }
        t
    }

    /// Records whose `taken0` may have changed are worked out again, then the keys they bind,
    /// then (in `then`) what to decide again.
    fn decide(&mut self, set: &RecordSet, within: Within<'_>, start: Queue) {
        let mut a = start.clone();
        let mut b = start;
        let mut keys: BTreeSet<[u8; 32]> = BTreeSet::new();
        while let Some((_, id)) = a.pop_first() {
            let Some(h) = set.get(&id) else { continue };
            let t0 = self.taken0_of(set, within, h);
            let old = self.taken0.get(&id);
            if old.map_or(t0.is_empty(), |o| *o == t0) {
                continue;
            }
            if t0.is_empty() {
                self.taken0.remove(&id);
            } else {
                self.taken0.insert(id, t0);
            }
            b.insert((h.depth, id));
            for x in set.about_it(&id).filter(|x| within.has(x)) {
                if let Some(xh) = set.get(x) {
                    a.insert((xh.depth, *x));
                }
            }
            if let Some(k) = bound_key(h) {
                keys.insert(k);
            }
        }
        for k in keys {
            let mut e: BTreeSet<RecordId> = BTreeSet::new();
            for x in set.binding(&k).filter(|x| within.has(x)) {
                e.extend(self.taken0.get(x).into_iter().flatten());
            }
            if self.k0.get(&k).map_or(e.is_empty(), |o| *o == e) {
                continue;
            }
            if mutated!(KeysNotEnded) || mutated!(AddWins) {
                continue;
            }
            if e.is_empty() {
                self.k0.remove(&k);
                self.res.ended_keys.remove(&k);
            } else {
                self.k0.insert(k, e);
                self.res.ended_keys.insert(k);
            }
            for x in set.binding(&k).filter(|x| within.has(x)) {
                if let Some(xh) = set.get(x) {
                    b.insert((xh.depth, *x));
                }
            }
        }
        while let Some((_, id)) = b.pop_first() {
            let Some(h) = set.get(&id) else { continue };
            let (taken, eff) = self.judge(set, within, h);
            let old_taken = self.taken.get(&id);
            let taken_changed = old_taken.map_or(!taken.is_empty(), |o| *o != taken);
            let was = self.res.effective.contains(&id);
            if taken_changed {
                if taken.is_empty() {
                    self.taken.remove(&id);
                } else {
                    self.taken.insert(id, taken);
                }
            }
            if eff != was {
                if eff {
                    self.res.effective.insert(id);
                    self.apply(set, h);
                } else {
                    self.res.effective.remove(&id);
                    self.unapply(set, h);
                }
            }
            if taken_changed || eff != was {
                for x in set.about_it(&id).chain(set.relying_on(&id)) {
                    if within.has(x)
                        && let Some(xh) = set.get(x)
                    {
                        b.insert((xh.depth, *x));
                    }
                }
            }
        }
    }

    /// Step 2's judgment of `h` from its inputs: what took it, and whether it is effective.
    fn judge(&self, set: &RecordSet, within: Within<'_>, h: &Held) -> (BTreeSet<RecordId>, bool) {
        let id = h.record.id;
        let mut taken = self.taken0.get(&id).cloned().unwrap_or_default();
        if self.res.ended_by.contains_key(&id) {
            return (taken, false);
        }
        let by = bound_key(h).and_then(|k| self.k0.get(&k));
        let falls = by.is_some_and(|b| !b.is_empty());
        taken.extend(by.into_iter().flatten());
        for a in &h.about {
            if set.get(a).is_some() {
                if within.has(a) {
                    taken.extend(self.taken.get(a).into_iter().flatten());
                }
            } else {
                taken.extend(self.res.ended_by.get(a).into_iter().flatten());
            }
        }
        if falls {
            return (taken, false);
        }
        let eff = h.about.iter().all(|a| self.res.effective.contains(a))
            && (mutated!(UnseenStays)
                || mutated!(AddWins)
                || h.deps.iter().all(|d| !self.gone_for(set, *d, id)));
        (taken, eff)
    }

    /// What ends `ends` is carried: those held are worked out again with what depends on them; a
    /// standing grant ended is no longer effective.
    fn carry(&mut self, set: &RecordSet, within: Within<'_>, ends: &[RecordId]) {
        let mut queue = Queue::new();
        for e in ends {
            if let Some(h) = set.get(e) {
                if within.has(e) {
                    queue.insert((h.depth, *e));
                }
            } else if self.res.ended_by.contains_key(e) {
                if self.res.effective.remove(e) {
                    self.res.view.take_back(*e);
                    self.acc.forget_grant(&self.res.view, (*e, 0));
                    self.ranks_dirty = true;
                }
            } else if self.res.effective.insert(*e) {
                // A standing grant no longer ended (a taking back undone): as the seed states it.
                let n = (1..=7u8).find(|n| standing_id(set.mesh, *n) == *e);
                if let Some(g) = n.and_then(|n| self.res.view.standing(n)) {
                    self.acc.add_grant_index(&self.res.view, (*e, 0), &g);
                    self.res.view.grants.insert((*e, 0), g);
                }
                self.ranks_dirty = true;
            }
            for x in set.about_it(e).chain(set.relying_on(e)) {
                if within.has(x)
                    && let Some(xh) = set.get(x)
                {
                    queue.insert((xh.depth, *x));
                }
            }
        }
        self.decide(set, within, queue);
    }

    // ---- What comes out. ----

    /// An effective record adds what it states to the view.
    fn apply(&mut self, set: &RecordSet, h: &Held) {
        let mesh = set.mesh;
        let r = &h.record;
        let c = &r.claims;
        match r.kind {
            RecordKind::Seed => {
                if let Some(CoseKey::Ed25519(k)) = c.cnf {
                    let owner = self.res.view.owner;
                    self.seen_key(
                        set,
                        k,
                        r.id,
                        Some(Credential {
                            principal: owner,
                            until: None,
                        }),
                    );
                }
            }
            RecordKind::Membership => {
                let (Some(CoseKey::Ed25519(key)), Some(iss)) = (c.cnf, c.iss) else {
                    return;
                };
                let node = node_id(mesh, &key);
                self.res.view.member(&key, r.id, "");
                for part in 0..2u8 {
                    if let Some(g) = self.res.view.grants.get_mut(&(r.id, part)) {
                        g.issuer = principal(mesh, iss);
                    }
                }
                let ms = self.acc.membership.entry(node).or_default();
                ms.insert((h.depth, r.id));
                if let Some((_, first)) = ms.first() {
                    self.res.membership.insert(node, *first);
                }
                self.name_principal(set, node);
                for part in 0..2u8 {
                    if let Some(g) = self.res.view.grants.get(&(r.id, part)).cloned() {
                        self.acc.add_grant_index(&self.res.view, (r.id, part), &g);
                        self.relax(&g);
                    }
                }
                if self.acc.to_services.contains_key(&self.res.view.system) {
                    self.ranks_dirty = true;
                }
                self.seen_key(
                    set,
                    key,
                    r.id,
                    Some(Credential {
                        principal: node,
                        until: None,
                    }),
                );
                if let Some(t) = token(mesh, h) {
                    more(self.acc.tokens.entry(t.clone()).or_default(), node);
                    self.token(t);
                }
            }
            RecordKind::Statement => {
                let Some(s) = &c.stated else { return };
                let id = r.id.0;
                self.res.stated.insert(id, (s.kind, s.scope));
                let entry = |kind| Entry {
                    kind,
                    scope: s.scope,
                    name: Some(s.name.clone()),
                };
                match s.kind {
                    SystemKind::User => {
                        self.res
                            .view
                            .principals
                            .insert(PrincipalId(id), entry(PrincipalKind::User));
                        self.name_principal(set, PrincipalId(id));
                    }
                    SystemKind::Service => {
                        self.res
                            .view
                            .principals
                            .insert(PrincipalId(id), entry(PrincipalKind::Service));
                        self.name_principal(set, PrincipalId(id));
                        if s.scope
                            .is_some_and(|sc| self.acc.to_services.contains_key(&sc))
                        {
                            self.ranks_dirty = true;
                        }
                    }
                    SystemKind::Group => {
                        let g = self.acc.groups.entry(id).or_default();
                        g.0 = g.0.saturating_add(1);
                        self.group(id);
                    }
                    SystemKind::Secret => {
                        if let Some(scope) = s.scope {
                            self.res.view.secrets.insert(
                                (scope, ResourceId::Bytes(id)),
                                SecretEntry {
                                    name: s.name.clone(),
                                    lease: s.lease,
                                },
                            );
                        }
                    }
                    _ => {}
                }
                let key = (String::from(s.kind.word()), s.scope, s.name.clone());
                self.acc
                    .naming
                    .entry(key.clone())
                    .or_default()
                    .insert(r.id, id);
                self.name(set, key);
            }
            RecordKind::Binding => {
                if let (Some(CoseKey::Ed25519(k)), Some(SubjectText::Who(w))) = (c.cnf, c.sub) {
                    self.seen_key(
                        set,
                        k,
                        r.id,
                        Some(Credential {
                            principal: w.id,
                            until: c.exp,
                        }),
                    );
                }
            }
            RecordKind::Name => {
                if let Some(s) = &c.stated
                    && let Some(thing) = s.thing
                {
                    let key = (String::from(s.kind.word()), s.scope, s.name.clone());
                    self.acc
                        .naming
                        .entry(key.clone())
                        .or_default()
                        .insert(r.id, thing);
                    self.name(set, key);
                }
            }
            RecordKind::GroupMember => {
                if let (Some(SubjectText::Who(w)), Some(Target::Resource(g))) = (c.sub, &c.target)
                    && let ResourceId::Bytes(group) = g.id
                {
                    let m = self.acc.groups.entry(group).or_default();
                    more(&mut m.1, principal(mesh, w));
                    self.group(group);
                    if self.acc.to_groups.contains_key(&group) {
                        self.ranks_dirty = true;
                    }
                }
            }
            RecordKind::Grant => {
                if let Some(g) = grant_of(mesh, h) {
                    self.acc.add_grant_index(&self.res.view, (g.id, 0), &g);
                    self.relax(&g);
                    self.res.view.grants.insert((g.id, 0), g);
                }
            }
            RecordKind::Delegation => {
                if let Some(d) = delegation_of(mesh, h) {
                    self.res.view.delegations.insert(d.id, d);
                }
            }
            RecordKind::SealingKey => {
                if let Some(iss) = c.iss {
                    self.acc
                        .sealing
                        .entry(r.kid)
                        .or_default()
                        .entry(iss.id)
                        .or_default()
                        .insert(r.id);
                    self.sealing_dirty = true;
                }
            }
            _ => {}
        }
    }

    /// A record no longer effective takes back from the view what it stated.
    fn unapply(&mut self, set: &RecordSet, h: &Held) {
        let mesh = set.mesh;
        let r = &h.record;
        let c = &r.claims;
        match r.kind {
            RecordKind::Seed => {
                if let Some(CoseKey::Ed25519(k)) = c.cnf {
                    self.seen_key(set, k, r.id, None);
                }
            }
            RecordKind::Membership => {
                let Some(CoseKey::Ed25519(key)) = c.cnf else {
                    return;
                };
                if c.iss.is_none() {
                    return;
                }
                let node = node_id(mesh, &key);
                for part in 0..2u8 {
                    if let Some(g) = self.res.view.grants.remove(&(r.id, part)) {
                        self.acc.forget_grant_of(&self.res.view, (r.id, part), &g);
                        self.lower(&g);
                    }
                }
                let ms = self.acc.membership.entry(node).or_default();
                ms.remove(&(h.depth, r.id));
                match ms.first().copied() {
                    Some((_, first)) => {
                        self.res.membership.insert(node, first);
                    }
                    None => {
                        self.acc.membership.remove(&node);
                        self.res.membership.remove(&node);
                        self.res.view.principals.remove(&node);
                        self.res.view.members.remove(&node);
                    }
                }
                if self.acc.to_services.contains_key(&self.res.view.system) {
                    self.ranks_dirty = true;
                }
                self.seen_key(set, key, r.id, None);
                if let Some(t) = token(mesh, h) {
                    if let Some(nodes) = self.acc.tokens.get_mut(&t)
                        && let Some(n) = nodes.get_mut(&node)
                    {
                        *n = n.saturating_sub(1);
                        if *n == 0 {
                            nodes.remove(&node);
                        }
                    }
                    self.token(t);
                }
            }
            RecordKind::Statement => {
                let Some(s) = &c.stated else { return };
                let id = r.id.0;
                self.res.stated.remove(&id);
                match s.kind {
                    SystemKind::User => {
                        self.res.view.principals.remove(&PrincipalId(id));
                    }
                    SystemKind::Service => {
                        self.res.view.principals.remove(&PrincipalId(id));
                        if s.scope
                            .is_some_and(|sc| self.acc.to_services.contains_key(&sc))
                        {
                            self.ranks_dirty = true;
                        }
                    }
                    SystemKind::Group => {
                        if let Some(g) = self.acc.groups.get_mut(&id) {
                            g.0 = g.0.saturating_sub(1);
                        }
                        self.group(id);
                    }
                    SystemKind::Secret => {
                        if let Some(scope) = s.scope {
                            self.res
                                .view
                                .secrets
                                .remove(&(scope, ResourceId::Bytes(id)));
                        }
                    }
                    _ => {}
                }
                let key = (String::from(s.kind.word()), s.scope, s.name.clone());
                if let Some(n) = self.acc.naming.get_mut(&key) {
                    n.remove(&r.id);
                }
                self.name(set, key);
            }
            RecordKind::Binding => {
                if let (Some(CoseKey::Ed25519(k)), Some(SubjectText::Who(_))) = (c.cnf, c.sub) {
                    self.seen_key(set, k, r.id, None);
                }
            }
            RecordKind::Name => {
                if let Some(s) = &c.stated
                    && s.thing.is_some()
                {
                    let key = (String::from(s.kind.word()), s.scope, s.name.clone());
                    if let Some(n) = self.acc.naming.get_mut(&key) {
                        n.remove(&r.id);
                    }
                    self.name(set, key);
                }
            }
            RecordKind::GroupMember => {
                if let (Some(SubjectText::Who(w)), Some(Target::Resource(g))) = (c.sub, &c.target)
                    && let ResourceId::Bytes(group) = g.id
                {
                    if let Some(m) = self.acc.groups.get_mut(&group)
                        && let Some(n) = m.1.get_mut(&principal(mesh, w))
                    {
                        *n = n.saturating_sub(1);
                        if *n == 0 {
                            m.1.remove(&principal(mesh, w));
                        }
                    }
                    self.group(group);
                    if self.acc.to_groups.contains_key(&group) {
                        self.ranks_dirty = true;
                    }
                }
            }
            RecordKind::Grant => {
                if let Some(g) = self.res.view.grants.remove(&(r.id, 0)) {
                    self.acc.forget_grant_of(&self.res.view, (r.id, 0), &g);
                    self.lower(&g);
                }
            }
            RecordKind::Delegation => {
                self.res.view.delegations.remove(&r.id);
            }
            RecordKind::SealingKey => {
                if let Some(iss) = c.iss
                    && let Some(by) = self.acc.sealing.get_mut(&r.kid)
                {
                    if let Some(rs) = by.get_mut(&iss.id) {
                        rs.remove(&r.id);
                        if rs.is_empty() {
                            by.remove(&iss.id);
                        }
                    }
                    if by.is_empty() {
                        self.acc.sealing.remove(&r.kid);
                    }
                    self.sealing_dirty = true;
                }
            }
            _ => {}
        }
    }

    /// The record `record` binds `key` for `of` (`Some`), or no longer (`None`): the key's
    /// credential worked out again.
    fn seen_key(
        &mut self,
        set: &RecordSet,
        key: [u8; 32],
        record: RecordId,
        of: Option<Credential>,
    ) {
        let seen = self.acc.keys_seen.entry(key).or_default();
        match of {
            Some(p) => {
                seen.insert(record, p);
            }
            None => {
                seen.remove(&record);
            }
        }
        let before = self.res.view.keys.get(&key).copied();
        self.res.keys.remove(&key);
        self.res.view.keys.remove(&key);
        self.res.twice.remove(&key);
        if let Some(old) = self.acc.key_conflict.remove(&key) {
            self.res.conflicts.remove(&old);
        }
        let seen = self.acc.keys_seen.get(&key).cloned().unwrap_or_default();
        let principals: BTreeSet<PrincipalId> = seen.values().map(|c| c.principal).collect();
        match (principals.first(), seen.keys().next()) {
            (Some(p), Some(lowest)) if principals.len() == 1 => {
                let of = KeyOf {
                    principal: *p,
                    record: *lowest,
                    until: latest_end(seen.values().map(|c| c.until)),
                };
                self.res.keys.insert(key, of);
                self.res.view.keys.insert(key, of.credential());
            }
            (Some(_), _) => {
                self.res.twice.insert(key);
                let conflict = Conflict::Key { key, principals };
                self.res.conflicts.insert(conflict.clone());
                self.acc.key_conflict.insert(key, conflict);
            }
            _ => {
                self.acc.keys_seen.remove(&key);
            }
        }
        if before != self.res.view.keys.get(&key).copied() && self.acc.sealing.contains_key(&key) {
            self.sealing_dirty = true;
        }
        let _ = set;
    }

    /// A name worked out again: what it names, its conflict, the name it gives its one thing.
    fn name(&mut self, set: &RecordSet, key: NameKey) {
        if let Some((p, place)) = self.acc.named.remove(&key) {
            if let Some(n) = self.acc.names_of.get_mut(&p) {
                n.remove(&place);
                if n.is_empty() {
                    self.acc.names_of.remove(&p);
                }
            }
            self.name_principal(set, p);
        }
        if let Some(old) = self.acc.name_conflict.remove(&key) {
            self.res.conflicts.remove(&old);
        }
        let givers: Vec<(RecordId, [u8; 32])> = self
            .acc
            .naming
            .get(&key)
            .map(|g| g.iter().map(|(r, t)| (*r, *t)).collect())
            .unwrap_or_default();
        if givers.is_empty() {
            self.acc.naming.remove(&key);
            let base = View::rooted(set.mesh).names.get(&key).cloned();
            match base {
                Some(b) => {
                    self.res.view.names.insert(key, b);
                }
                None => {
                    self.res.view.names.remove(&key);
                }
            }
            return;
        }
        let latest: Vec<(RecordId, [u8; 32])> = if givers.len() > 1 {
            maximal(set, &givers)
        } else {
            givers
        };
        let things: BTreeSet<[u8; 32]> = latest.iter().map(|(_, t)| *t).collect();
        if things.len() > 1 {
            let conflict = Conflict::Name {
                kind: key.0.clone(),
                scope: key.1,
                name: key.2.clone(),
                things: things.clone(),
            };
            self.res.conflicts.insert(conflict.clone());
            self.acc.name_conflict.insert(key.clone(), conflict);
        }
        if let Some((by, thing)) = latest.first()
            && things.len() == 1
        {
            let place = (set.get(by).map_or(0, |h| h.depth), *by);
            let p = PrincipalId(*thing);
            self.acc
                .names_of
                .entry(p)
                .or_default()
                .insert(place, key.2.clone());
            self.acc.named.insert(key.clone(), (p, place));
            self.name_principal(set, p);
        }
        self.res
            .view
            .names
            .insert(key, things.into_iter().collect());
    }

    /// A principal's name in lines: the name given it last, or the one it was stated with.
    fn name_principal(&mut self, set: &RecordSet, p: PrincipalId) {
        let given = self
            .acc
            .names_of
            .get(&p)
            .and_then(|n| n.last_key_value())
            .map(|(_, name)| name.clone());
        let Some(e) = self.res.view.principals.get_mut(&p) else {
            return;
        };
        e.name = given.or_else(|| {
            if p == self.res.view.owner {
                Some(String::from("owner"))
            } else if self.acc.membership.contains_key(&p) {
                None
            } else {
                set.get(&RecordId(p.0))
                    .and_then(|h| h.record.claims.stated.as_ref())
                    .map(|s| s.name.clone())
            }
        });
    }

    /// A group worked out again: stated, or with a member.
    fn group(&mut self, id: [u8; 32]) {
        match self.acc.groups.get(&id) {
            Some((stated, members)) if *stated > 0 || !members.is_empty() => {
                let members: BTreeSet<PrincipalRef> = members.keys().copied().collect();
                self.res.view.groups.insert(id, members);
            }
            _ => {
                self.acc.groups.remove(&id);
                self.res.view.groups.remove(&id);
            }
        }
    }

    /// An invite token worked out again: the nodes admitted with it, and its conflict.
    fn token(&mut self, t: (PrincipalId, Vec<u8>)) {
        if let Some(old) = self.acc.token_conflict.remove(&t) {
            self.res.conflicts.remove(&old);
        }
        let nodes: BTreeSet<PrincipalId> = self
            .acc
            .tokens
            .get(&t)
            .map(|n| n.keys().copied().collect())
            .unwrap_or_default();
        if nodes.is_empty() {
            self.acc.tokens.remove(&t);
            self.res.tokens.remove(&t);
            return;
        }
        if nodes.len() > 1 {
            let conflict = Conflict::Token {
                inviter: t.0,
                token: t.1.clone(),
                nodes: nodes.clone(),
            };
            self.res.conflicts.insert(conflict.clone());
            self.acc.token_conflict.insert(t.clone(), conflict);
        }
        self.res.tokens.insert(t, nodes);
    }

    /// Sealing keys worked out again, all of them: one per credential in use, two unseen
    /// neither, one stated by two principals unseen used for neither.
    fn sealing(&mut self, set: &RecordSet) {
        for c in core::mem::take(&mut self.acc.sealing_conflicts) {
            self.res.conflicts.remove(&c);
        }
        self.res.view.sealing.clear();
        let mut stating: BTreeMap<[u8; 32], BTreeSet<PrincipalId>> = BTreeMap::new();
        let x25519 = |record: &RecordId| match set.get(record).map(|h| h.record.claims.cnf) {
            Some(Some(CoseKey::X25519(x))) => Some(x),
            _ => None,
        };
        let mut conflicts = Vec::new();
        for (kid, by) in &self.acc.sealing {
            for (p, records) in by {
                if self.res.view.keys.get(kid).map(|c| c.principal) != Some(*p) {
                    continue;
                }
                let pairs: Vec<(RecordId, [u8; 32])> = records.iter().map(|r| (*r, r.0)).collect();
                let latest = if pairs.len() > 1 {
                    maximal(set, &pairs)
                } else {
                    pairs
                };
                for x in latest.iter().filter_map(|(r, _)| x25519(r)) {
                    stating.entry(x).or_default().insert(*p);
                }
                match latest.as_slice() {
                    [(record, _)] => {
                        if let Some(x) = x25519(record) {
                            self.res.view.sealing.insert((*p, *kid), x);
                        }
                    }
                    _ => conflicts.push(Conflict::SealingKey {
                        principal: *p,
                        kid: *kid,
                        records: latest.iter().map(|(r, _)| *r).collect(),
                    }),
                }
            }
        }
        for (x, principals) in &stating {
            if principals.len() > 1 {
                self.res.view.sealing.retain(|_, used| used != x);
                conflicts.push(Conflict::Sealing {
                    key: *x,
                    principals: principals.clone(),
                });
            }
        }
        for c in &conflicts {
            self.res.conflicts.insert(c.clone());
        }
        self.acc.sealing_conflicts = conflicts;
        self.res.sealing = stating;
    }

    // ---- Ranks. ----

    /// A grant entered the view: a principal it names may now be nearer the owner.
    fn relax(&mut self, g: &crate::model::Grant) {
        if self.ranks_dirty {
            return;
        }
        let mesh = self.res.view.mesh;
        let Subject::Principal(p) = g.subject else {
            if self.names_any(g) {
                self.ranks_dirty = true;
            }
            return;
        };
        if g.issuer.mesh != mesh || p.mesh != mesh {
            return;
        }
        let Some(ri) = self.res.rank.get(&g.issuer.id).copied() else {
            return;
        };
        let mut frontier = alloc::vec![(p.id, ri.saturating_add(1))];
        while let Some((q, r)) = frontier.pop() {
            if self.res.rank.get(&q).is_some_and(|old| *old <= r) {
                continue;
            }
            self.res.rank.insert(q, r);
            for key in self.acc.issued.get(&q).into_iter().flatten() {
                let Some(g) = self.res.view.grants.get(key) else {
                    continue;
                };
                match g.subject {
                    Subject::Principal(n) if n.mesh == mesh => {
                        frontier.push((n.id, r.saturating_add(1)));
                    }
                    Subject::Group(_) | Subject::ServicesOf(_) if self.names_any(g) => {
                        self.ranks_dirty = true;
                        return;
                    }
                    _ => {}
                }
            }
        }
    }

    /// A grant left the view: a principal it named may now be farther from the owner.
    fn lower(&mut self, g: &crate::model::Grant) {
        if self.ranks_dirty {
            return;
        }
        let mesh = self.res.view.mesh;
        let Subject::Principal(p) = g.subject else {
            if self.names_any(g) {
                self.ranks_dirty = true;
            }
            return;
        };
        if g.issuer.mesh != mesh || p.mesh != mesh {
            return;
        }
        let (Some(ri), Some(rp)) = (
            self.res.rank.get(&g.issuer.id).copied(),
            self.res.rank.get(&p.id).copied(),
        ) else {
            return;
        };
        if rp != ri.saturating_add(1) {
            return;
        }
        // Another grant to it from as near: nothing changes.
        let rank_of = |k: &GrantKey| {
            self.res
                .view
                .grants
                .get(k)
                .filter(|o| o.issuer.mesh == mesh)
                .and_then(|o| self.res.rank.get(&o.issuer.id).copied())
        };
        let mut ranks = self
            .acc
            .to
            .get(&p.id)
            .into_iter()
            .flatten()
            .filter_map(rank_of);
        if ranks.any(|r| r == ri) {
            return;
        }
        let nearest = self
            .acc
            .to
            .get(&p.id)
            .into_iter()
            .flatten()
            .filter_map(rank_of)
            .min();
        // One that issues nothing and is in no group nor a service: its rank is its own.
        let in_granted_group = self
            .acc
            .to_groups
            .keys()
            .any(|gr| self.res.view.groups.get(gr).is_some_and(|m| m.contains(&p)));
        let granted_service = self
            .res
            .view
            .principals
            .get(&p.id)
            .filter(|e| e.kind == PrincipalKind::Service)
            .and_then(|e| e.scope)
            .is_some_and(|sc| self.acc.to_services.contains_key(&sc));
        let alone = self.acc.issued.get(&p.id).is_none_or(BTreeSet::is_empty)
            && !in_granted_group
            && !granted_service;
        if alone && p.id != self.res.view.owner {
            match nearest {
                Some(n) => {
                    self.res.rank.insert(p.id, n.saturating_add(1));
                }
                None => {
                    self.res.rank.remove(&p.id);
                }
            }
            return;
        }
        self.ranks_dirty = true;
    }

    /// Whether a grant to a group or a scope's services names anyone now: a member of the group,
    /// or a service of the scope.
    fn names_any(&self, g: &crate::model::Grant) -> bool {
        match g.subject {
            Subject::Group(gr) => self.res.view.groups.get(&gr).is_some_and(|m| !m.is_empty()),
            Subject::ServicesOf(s) => self
                .res
                .view
                .principals
                .values()
                .any(|e| e.kind == PrincipalKind::Service && e.scope == Some(s)),
            _ => false,
        }
    }

    /// What was left to work out again before the state is read: ranks and sealing keys.
    fn flush(&mut self, set: &RecordSet) {
        if self.sealing_dirty {
            self.sealing(set);
            self.sealing_dirty = false;
        }
        if self.ranks_dirty {
            self.res.rank = ranks(&self.res.view, &self.res.membership, set);
            self.ranks_dirty = false;
        }
    }
}

impl Acc {
    /// Indexes a grant of the view by issuer and by the one principal it names.
    fn add_grant_index(&mut self, view: &View, key: GrantKey, g: &crate::model::Grant) {
        if g.issuer.mesh == view.mesh {
            self.issued.entry(g.issuer.id).or_default().insert(key);
        }
        match g.subject {
            Subject::Principal(p) if p.mesh == view.mesh => {
                self.to.entry(p.id).or_default().insert(key);
            }
            Subject::Group(g) => more(&mut self.to_groups, g),
            Subject::ServicesOf(s) => more(&mut self.to_services, s),
            _ => {}
        }
    }

    /// Forgets a grant the view no longer holds.
    fn forget_grant_of(&mut self, view: &View, key: GrantKey, g: &crate::model::Grant) {
        if let Some(s) = self.issued.get_mut(&g.issuer.id) {
            s.remove(&key);
            if s.is_empty() {
                self.issued.remove(&g.issuer.id);
            }
        }
        match g.subject {
            Subject::Principal(p) if p.mesh == view.mesh => {
                if let Some(s) = self.to.get_mut(&p.id) {
                    s.remove(&key);
                    if s.is_empty() {
                        self.to.remove(&p.id);
                    }
                }
            }
            Subject::Group(g) => less(&mut self.to_groups, g),
            Subject::ServicesOf(s) => less(&mut self.to_services, s),
            _ => {}
        }
    }

    /// Forgets a standing grant ended: as the rooted view states it.
    fn forget_grant(&mut self, view: &View, key: GrantKey) {
        let n = (1..=7u8).find(|n| standing_id(view.mesh, *n) == key.0);
        if let Some(g) = n.and_then(|n| view.standing(n)) {
            self.forget_grant_of(view, key, &g);
        }
    }
}

/// One more of `key`.
fn more<K: Ord>(counts: &mut BTreeMap<K, u32>, key: K) {
    let n = counts.entry(key).or_default();
    *n = n.saturating_add(1);
}

/// One fewer of `key`; none, and it is gone.
fn less<K: Ord>(counts: &mut BTreeMap<K, u32>, key: K) {
    if let Some(n) = counts.get_mut(&key) {
        *n = n.saturating_sub(1);
        if *n == 0 {
            counts.remove(&key);
        }
    }
}

/// An effective membership grant's invite token: its inviter and `cti`.
fn token(mesh: MeshId, h: &Held) -> Option<(PrincipalId, Vec<u8>)> {
    let invite = h
        .record
        .claims
        .invite
        .as_deref()
        .and_then(|b| open(b, Some(mesh)).ok())?;
    let (inviter, cti) = (invite.claims.iss?, invite.claims.cti?);
    Some((inviter.id, cti))
}

/// Of records naming one thing each, those no other one has in its past, by record id.
fn maximal(set: &RecordSet, givers: &[(RecordId, [u8; 32])]) -> Vec<(RecordId, [u8; 32])> {
    let mut out: Vec<(RecordId, [u8; 32])> = givers
        .iter()
        .filter(|(r, _)| !givers.iter().any(|(o, _)| o != r && set.in_past(o, r)))
        .copied()
        .collect();
    out.sort();
    out
}
