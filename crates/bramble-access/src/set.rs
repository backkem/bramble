//! The record set (`spec/records.md`, section 5) and admissibility (section 6).
//!
//! A record enters only if it is admissible, judged against its causal past and the resolution
//! of that past alone; what it relied on (its `deps`, its chain) and a taking back's rank are
//! facts of it, fixed when it enters, which resolution reads.

use core::cell::Cell;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use sha2::{Digest as _, Sha256};

use crate::cbor::{Bad, Dec, encoded};
use crate::eval::could_issue;
use crate::kept::{Kept, Within};
use crate::model::{
    Action, Kind, MeshId, PrincipalId, PrincipalKind, RecordId, Resource, ResourceId, Scoping,
    SystemKind, Target,
};
use crate::record::{CoseKey, Record, RecordKind, SubjectText, Unsealed, open, valid_key};
#[cfg(feature = "mutation")]
use crate::resolve::resolve;
use crate::resolve::{Resolution, bound_key, delegation_of, grant_of, holds, principal_resource};
use crate::view::{node_id, standing_id};

/// A record the set holds, with what its admission found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) record: Record,
    /// The seed 0; any other record one more than its deepest parent.
    pub(crate) depth: u32,
    /// What its admissibility relied on (`spec/records.md`, section 7, `deps`): the record that
    /// states its issuer, the one that binds its key, and its chain.
    pub(crate) deps: Vec<RecordId>,
    /// The statements of what it is about (`spec/records.md`, section 7, `about`): the
    /// principal it binds, names, puts in a group, grants to or delegates to; the group it fills;
    /// the thing it names; the scope it states in. While one is not effective, nor is it, seen or
    /// not: ending a principal ends its credentials and the grants to it alone.
    pub(crate) about: Vec<RecordId>,
    /// The first link of its chain: the grant (or standing grant, or delegation) by which its
    /// issuer held what it used; none under root authority.
    pub(crate) support: Option<RecordId>,
    /// A taking back's or a secret version's rank: its issuer's shortest chain to root authority,
    /// in the resolution of its past.
    pub(crate) rank: u32,
    /// Whether it is in the membership closure.
    pub(crate) closure: bool,
}

/// Why a record did not enter (`spec/records.md`, section 8: one of rules 1 to 7, or a bound).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Rule 1: it does not decode, or its signature does not hold.
    Unsealed(Unsealed),
    /// A seed of another mesh, or a second seed.
    OtherMesh,
    /// A kind that is never in the set: an invite, a context, an instance statement.
    NotForTheSet,
    /// Rule 2: these parents are not in the set.
    Missing(Vec<RecordId>),
    /// Rule 2: a parent is an ancestor of another.
    Parents,
    /// Section 5: a record of the membership closure names a parent outside it.
    Closure,
    /// Rule 3: its key is not a credential of its issuer.
    NotIssuers,
    /// Rule 4: its issuer had not the authority it used.
    Authority,
    /// Rule 4: a membership grant under an invite whose token admitted another node in its past.
    SpentToken,
    /// Rule 6: a key another record binds, or a sealing key another principal states.
    SecondKey,
    /// Rule 8: a key a taking back ended, bound or admitted again.
    EndedKey,
    /// Rule 4: a secret version whose number is not one more than the highest of the secret's
    /// versions in its past.
    Version,
}

/// What inserting bytes did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entered {
    /// A record new to the set.
    New(RecordId),
    /// A record the set held, the same bytes or higher ones.
    Held(RecordId),
    /// A record the set held under higher bytes, now kept under these.
    Lower(RecordId),
}

/// A mesh's record set.
#[derive(Clone, Debug)]
pub(crate) struct RecordSet {
    pub(crate) mesh: MeshId,
    held: BTreeMap<RecordId, Held>,
    order: BTreeSet<(u32, RecordId)>,
    /// The records no other names as a parent.
    heads: BTreeSet<RecordId>,
    /// The records of the membership closure no other record of it names as a parent: those a
    /// record of the closure is made on, since its parents are in the closure only.
    closure_heads: BTreeSet<RecordId>,
    /// The reachability index: each record's place in the order this box took them, and the
    /// records it held then that are not in the record's past (none, for one made on every head).
    /// A record is in another's past just when it came first and is not among those.
    taken_at: BTreeMap<RecordId, u64>,
    concurrent: BTreeMap<RecordId, BTreeSet<RecordId>>,
    /// The reverse indexes: the records whose `about` names a record, whose `deps` name it, and
    /// that bind a key.
    about_it: BTreeMap<RecordId, Vec<RecordId>>,
    relying: BTreeMap<RecordId, Vec<RecordId>>,
    binding: BTreeMap<[u8; 32], Vec<RecordId>>,
    /// Each secret's versions (kind 11), by the secret's id.
    versions: BTreeMap<[u8; 32], Vec<RecordId>>,
    /// The whole set's resolution, kept up to date.
    whole: Option<Kept>,
    /// The digest, once asked for, until a record enters: asked for on every offer and every
    /// message, it would otherwise hash every id each time.
    digest: Cell<Option<[u8; 32]>>,
}

/// Up to how many records the tests check every insert against the oracle: the kept resolution
/// and that of each past against the whole resolve, the reachability index against the ancestors.
#[cfg(test)]
const ORACLE_UP_TO: usize = 120;

/// The fields in which two resolutions differ, each as kept and as the oracle has it.
#[cfg(test)]
fn differ(a: &Resolution, b: &Resolution) -> alloc::string::String {
    let mut out = alloc::string::String::new();
    macro_rules! field {
        ($($f:ident).+) => {
            if a.$($f).+ != b.$($f).+ {
                out.push_str(&alloc::format!(
                    "\n{}: kept {:?}\n  oracle {:?}",
                    stringify!($($f).+),
                    a.$($f).+,
                    b.$($f).+
                ));
            }
        };
    }
    field!(view.principals);
    field!(view.members);
    field!(view.names);
    field!(view.groups);
    field!(view.grants);
    field!(view.delegations);
    field!(view.secrets);
    field!(view.keys);
    field!(view.sealing);
    field!(effective);
    field!(ended);
    field!(ended_by);
    field!(applied);
    field!(ended_keys);
    field!(keys);
    field!(twice);
    field!(sealing);
    field!(membership);
    field!(stated);
    field!(tokens);
    field!(rank);
    field!(conflicts);
    out
}

/// The record-set digest's domain.
const DIGEST: &[u8] = b"bramble-access record set digest\0";

impl RecordSet {
    /// An empty set of mesh `mesh`: its first record must be the seed whose id `mesh` is.
    pub(crate) fn new(mesh: MeshId) -> RecordSet {
        RecordSet {
            mesh,
            held: BTreeMap::new(),
            order: BTreeSet::new(),
            heads: BTreeSet::new(),
            closure_heads: BTreeSet::new(),
            taken_at: BTreeMap::new(),
            concurrent: BTreeMap::new(),
            about_it: BTreeMap::new(),
            relying: BTreeMap::new(),
            binding: BTreeMap::new(),
            versions: BTreeMap::new(),
            whole: None,
            digest: Cell::new(None),
        }
    }

    /// Whether `r` is in the past of `t` (an ancestor of it), both held.
    pub(crate) fn in_past(&self, t: &RecordId, r: &RecordId) -> bool {
        match (self.taken_at.get(t), self.taken_at.get(r)) {
            (Some(at_t), Some(at_r)) => {
                at_r < at_t && !self.concurrent.get(t).is_some_and(|c| c.contains(r))
            }
            _ => false,
        }
    }

    /// The records held when `id` was taken that are not in its past.
    pub(crate) fn concurrent(&self, id: &RecordId) -> impl Iterator<Item = &RecordId> {
        self.concurrent.get(id).into_iter().flatten()
    }

    /// The records whose `about` names `id`.
    pub(crate) fn about_it(&self, id: &RecordId) -> impl Iterator<Item = &RecordId> {
        self.about_it.get(id).into_iter().flatten()
    }

    /// The records whose `deps` name `id`.
    pub(crate) fn relying_on(&self, id: &RecordId) -> impl Iterator<Item = &RecordId> {
        self.relying.get(id).into_iter().flatten()
    }

    /// The records that bind `key`.
    pub(crate) fn binding(&self, key: &[u8; 32]) -> impl Iterator<Item = &RecordId> {
        self.binding.get(key).into_iter().flatten()
    }

    /// The secrets the set holds a version of.
    pub(crate) fn versioned(&self) -> impl Iterator<Item = &[u8; 32]> {
        self.versions.keys()
    }

    /// The versions (kind 11) of the secret `secret`, held, effective or not.
    pub(crate) fn versions_of(&self, secret: &[u8; 32]) -> impl Iterator<Item = &RecordId> {
        self.versions.get(secret).into_iter().flatten()
    }

    /// The records held that are not in the past of a record on `parents` (all held): walked
    /// down from the heads, deepest first, a record reached from a parent is in that past and one
    /// reached only from elsewhere is not; the walk ends when no record of the second kind is
    /// left to visit, so its cost is what is concurrent and what lies beside it, not the set.
    fn not_in_past_of(&self, parents: &[RecordId]) -> BTreeSet<RecordId> {
        let mut out = BTreeSet::new();
        let on: BTreeSet<RecordId> = parents.iter().copied().collect();
        if on == self.heads {
            return out;
        }
        let mut queue: BTreeMap<(u32, RecordId), bool> = BTreeMap::new();
        let mut others: usize = 0;
        let push = |queue: &mut BTreeMap<(u32, RecordId), bool>,
                    others: &mut usize,
                    id: RecordId,
                    past: bool| {
            let Some(h) = self.held.get(&id) else { return };
            match queue.get_mut(&(h.depth, id)) {
                Some(seen) => {
                    if past && !*seen {
                        *seen = true;
                        *others = others.saturating_sub(1);
                    }
                }
                None => {
                    queue.insert((h.depth, id), past);
                    if !past {
                        *others = others.saturating_add(1);
                    }
                }
            }
        };
        for h in &self.heads {
            push(&mut queue, &mut others, *h, on.contains(h));
        }
        for p in parents {
            push(&mut queue, &mut others, *p, true);
        }
        while others > 0 {
            let Some(((_, id), past)) = queue.pop_last() else {
                break;
            };
            if !past {
                others = others.saturating_sub(1);
                out.insert(id);
            }
            let Some(h) = self.held.get(&id) else {
                continue;
            };
            for p in h.record.claims.parents.iter().flatten() {
                push(&mut queue, &mut others, *p, past);
            }
        }
        out
    }

    pub(crate) fn get(&self, id: &RecordId) -> Option<&Held> {
        self.held.get(id)
    }

    pub(crate) fn len(&self) -> usize {
        self.held.len()
    }

    /// The records in canonical order: by depth, then id.
    pub(crate) fn canonical(&self) -> impl Iterator<Item = &Held> {
        self.order.iter().filter_map(|(_, id)| self.held.get(id))
    }

    /// The ids, ascending.
    pub(crate) fn ids(&self) -> impl Iterator<Item = RecordId> + '_ {
        self.held.keys().copied()
    }

    /// The heads: the records no other record names as a parent, ascending.
    pub(crate) fn heads(&self) -> Vec<RecordId> {
        self.heads.iter().copied().collect()
    }

    /// The membership closure's heads, ascending.
    pub(crate) fn closure_heads(&self) -> Vec<RecordId> {
        self.closure_heads.iter().copied().collect()
    }

    /// The digest: `SHA-256("bramble-access record set digest" 00 ‖ ids ascending)`.
    pub(crate) fn digest(&self) -> [u8; 32] {
        if let Some(d) = self.digest.get() {
            return d;
        }
        let mut h = Sha256::new();
        h.update(DIGEST);
        for id in self.held.keys() {
            h.update(id.0);
        }
        let d: [u8; 32] = h.finalize().into();
        self.digest.set(Some(d));
        d
    }

    /// The whole set's resolution.
    pub(crate) fn resolution(&self) -> Resolution {
        match &self.whole {
            Some(k) => k.res.clone(),
            None => Kept::fresh(self, Within::All).res,
        }
    }

    /// The whole set's resolution, by reference when it is kept.
    pub(crate) fn resolved(&self) -> Option<&Resolution> {
        self.whole.as_ref().map(|k| &k.res)
    }

    /// The ancestors of the records `of`, `of` excluded unless one is another's ancestor.
    pub(crate) fn ancestors(&self, of: &[RecordId]) -> BTreeSet<RecordId> {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<RecordId> = of
            .iter()
            .filter_map(|id| self.held.get(id))
            .flat_map(|h| h.record.claims.parents.iter().flatten().copied())
            .collect();
        while let Some(id) = stack.pop() {
            if seen.insert(id)
                && let Some(h) = self.held.get(&id)
            {
                stack.extend(h.record.claims.parents.iter().flatten().copied());
            }
        }
        seen
    }

    /// The set's encoding (a box's file): `[1, [+ record as bytes]]` in canonical order.
    pub(crate) fn encode(&self) -> Vec<u8> {
        encoded(|e| {
            e.array(2);
            e.uint(1);
            e.array(self.held.len());
            for h in self.canonical() {
                e.bytes(&h.record.bytes);
            }
        })
    }

    /// Decodes a set's encoding, inserting each record in order: one out of order, twice or not
    /// admissible refuses the whole.
    pub(crate) fn decode(mesh: MeshId, bytes: &[u8]) -> Result<RecordSet, Refused> {
        let bad = |b: Bad| Refused::Unsealed(Unsealed::Encoding(b));
        let mut d = Dec::new(bytes);
        if d.array().map_err(bad)? != 2 || d.uint().map_err(bad)? != 1 {
            return Err(bad(Bad::Shape));
        }
        let n = d.array().map_err(bad)?;
        let mut set = RecordSet::new(mesh);
        let mut last: Option<(u32, RecordId)> = None;
        for _ in 0..n {
            let record = d.bytes().map_err(bad)?;
            let id = match set.insert(record)? {
                Entered::New(id) => id,
                Entered::Held(_) | Entered::Lower(_) => return Err(bad(Bad::Order)),
            };
            let key = (set.held.get(&id).map_or(0, |h| h.depth), id);
            if last.is_some_and(|l| key <= l) {
                return Err(bad(Bad::Order));
            }
            last = Some(key);
        }
        d.end();
        d.end();
        d.finish().map_err(bad)?;
        Ok(set)
    }

    /// The membership closure's records, in canonical order.
    pub(crate) fn closure(&self) -> impl Iterator<Item = &Held> {
        self.canonical().filter(|h| h.closure)
    }

    /// Inserts a record's bytes, if it is admissible.
    pub(crate) fn insert(&mut self, bytes: &[u8]) -> Result<Entered, Refused> {
        let record = open(bytes, Some(self.mesh)).map_err(Refused::Unsealed)?;
        self.insert_opened(record)
    }

    /// Inserts a record opened under this set's mesh, if it is admissible.
    pub(crate) fn insert_opened(&mut self, record: Record) -> Result<Entered, Refused> {
        let id = record.id;
        if let Some(h) = self.held.get_mut(&id) {
            // One statement, two signatures: the lower complete bytes are kept.
            if record.bytes < h.record.bytes {
                h.record.bytes = record.bytes;
                return Ok(Entered::Lower(id));
            }
            return Ok(Entered::Held(id));
        }
        if !record.kind.in_set() {
            return Err(Refused::NotForTheSet);
        }
        if record.kind == RecordKind::Seed {
            if id != RecordId(self.mesh.0) {
                return Err(Refused::OtherMesh);
            }
            self.enter(
                Held {
                    record,
                    depth: 0,
                    deps: Vec::new(),
                    about: Vec::new(),
                    support: None,
                    rank: 0,
                    closure: true,
                },
                BTreeSet::new(),
            );
            self.whole = Some(if mutating() {
                oracle_kept(self)
            } else {
                Kept::fresh(self, Within::All)
            });
            return Ok(Entered::New(id));
        }
        let parents: Vec<RecordId> = record.claims.parents.clone().unwrap_or_default();
        let missing: Vec<RecordId> = parents
            .iter()
            .filter(|p| !self.held.contains_key(p))
            .copied()
            .collect();
        if !missing.is_empty() && !mutated!(ParentsUnchecked) {
            return Err(Refused::Missing(missing));
        }
        let parents: Vec<RecordId> = parents
            .into_iter()
            .filter(|p| self.held.contains_key(p))
            .collect();
        if parents
            .iter()
            .any(|p| parents.iter().any(|q| q != p && self.in_past(p, q)))
        {
            return Err(Refused::Parents);
        }
        let closure = self.in_closure(&record);
        if closure
            && parents
                .iter()
                .any(|p| self.held.get(p).is_some_and(|h| !h.closure))
        {
            return Err(Refused::Closure);
        }
        // Its past is every record held but those not reached from its parents: none, when it
        // was made on every head the box holds (the common case).
        let concurrent = self.not_in_past_of(&parents);
        let in_past = |e: &RecordId| self.held.contains_key(e) && !concurrent.contains(e);
        let mut kept = match self.whole.take() {
            Some(k) => k,
            None => Kept::fresh(self, Within::All),
        };
        // The resolution of its past: the kept one, less what is concurrent with it, taken away
        // and put back; or, where what is concurrent changed step 1, that past resolved alone.
        let oracle = oracle_of_past(self, &concurrent);
        let takings = (oracle.is_none() && !concurrent.is_empty())
            .then(|| kept.can_take_away(self, &concurrent))
            .flatten();
        let alone = (oracle.is_none() && !concurrent.is_empty() && takings.is_none())
            .then(|| Kept::fresh(self, Within::AllBut(&concurrent)));
        let undone = takings.map(|n| kept.take_away(self, &concurrent, n));
        let res = match (&oracle, &alone) {
            (Some(o), _) => o,
            (None, Some(a)) => &a.res,
            (None, None) => &kept.res,
        };
        #[cfg(test)]
        if self.held.len() <= ORACLE_UP_TO && !mutating() {
            let past: BTreeSet<RecordId> = self.ids().filter(|e| !concurrent.contains(e)).collect();
            let want = crate::resolve::resolve(self, Some(&past));
            assert!(*res == want, "a past's resolution: {}", differ(res, &want));
        }
        let admitted = admit(self, &record, res, &in_past);
        if let Some(undone) = &undone {
            kept.put_back(self, &concurrent, undone);
        }
        let admitted = match admitted {
            Ok(a) => a,
            Err(no) => {
                self.whole = Some(kept);
                return Err(no);
            }
        };
        let depth = parents
            .iter()
            .filter_map(|p| self.held.get(p))
            .map(|h| h.depth)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        self.enter(
            Held {
                record,
                depth,
                deps: admitted.deps,
                about: admitted.about,
                support: admitted.support,
                rank: admitted.rank,
                closure,
            },
            concurrent,
        );
        if mutating() {
            kept = oracle_kept(self);
        } else {
            kept.enter(self, id);
        }
        #[cfg(test)]
        if self.held.len() <= ORACLE_UP_TO && !mutating() {
            let want = crate::resolve::resolve(self, None);
            assert!(
                kept.res == want,
                "the kept resolution: {}",
                differ(&kept.res, &want)
            );
            let above = self.ancestors(&[id]);
            for r in self.ids() {
                assert_eq!(self.in_past(&id, &r), above.contains(&r), "the index");
                assert!(
                    !self.in_past(&r, &id),
                    "the index: nothing has a new record in its past"
                );
            }
        }
        self.whole = Some(kept);
        Ok(Entered::New(id))
    }

    /// Enters an admitted record, with what this box held then that is not in its past; the
    /// kept resolution is the caller's.
    fn enter(&mut self, held: Held, concurrent: BTreeSet<RecordId>) {
        let id = held.record.id;
        let at = u64::try_from(self.taken_at.len()).unwrap_or(u64::MAX);
        self.taken_at.insert(id, at);
        if !concurrent.is_empty() {
            self.concurrent.insert(id, concurrent);
        }
        for p in held.record.claims.parents.iter().flatten() {
            self.heads.remove(p);
        }
        self.heads.insert(id);
        if held.closure {
            for p in held.record.claims.parents.iter().flatten() {
                self.closure_heads.remove(p);
            }
            self.closure_heads.insert(id);
        }
        for d in &held.deps {
            self.relying.entry(*d).or_default().push(id);
        }
        for a in &held.about {
            self.about_it.entry(*a).or_default().push(id);
        }
        if let Some(k) = bound_key(&held) {
            self.binding.entry(k).or_default().push(id);
        }
        if let (RecordKind::SecretVersion, Some(Target::Resource(s))) =
            (held.record.kind, &held.record.claims.target)
            && let ResourceId::Bytes(secret) = s.id
        {
            self.versions.entry(secret).or_default().push(id);
        }
        self.order.insert((held.depth, id));
        self.held.insert(id, held);
        self.digest.set(None);
    }

    /// Whether a record is of the membership closure: a membership grant, a credential binding
    /// of the owner, a taking back that ends only records of the closure.
    fn in_closure(&self, r: &Record) -> bool {
        let owner = crate::view::owner_id(self.mesh);
        match r.kind {
            RecordKind::Seed | RecordKind::Membership => true,
            RecordKind::Binding => {
                matches!(r.claims.sub, Some(SubjectText::Who(w)) if w.id == owner && w.mesh.is_none())
            }
            RecordKind::TakingBack => r
                .claims
                .ends
                .iter()
                .flatten()
                .all(|e| self.held.get(e).is_some_and(|h| h.closure)),
            _ => false,
        }
    }
}

/// Whether a test-only mutation is on: then the oracle resolves, as the rule it breaks says.
fn mutating() -> bool {
    #[cfg(feature = "mutation")]
    let on = crate::mutation::any();
    #[cfg(not(feature = "mutation"))]
    let on = false;
    on
}

/// Under a test-only mutation: the oracle's resolution of a record's past (`concurrent` is what
/// the set holds outside it), and with `TakenBackIssues` as if no taking back were applied.
#[cfg(feature = "mutation")]
fn oracle_of_past(set: &RecordSet, concurrent: &BTreeSet<RecordId>) -> Option<Resolution> {
    if !mutating() {
        return None;
    }
    let past: BTreeSet<RecordId> = set.ids().filter(|e| !concurrent.contains(e)).collect();
    Some(if mutated!(TakenBackIssues) {
        crate::mutation::ignoring_takings_back(|| resolve(set, Some(&past)))
    } else {
        resolve(set, Some(&past))
    })
}

#[cfg(not(feature = "mutation"))]
fn oracle_of_past(_: &RecordSet, _: &BTreeSet<RecordId>) -> Option<Resolution> {
    None
}

/// Under a test-only mutation: the oracle's resolution of the whole set, kept as it is.
#[cfg(feature = "mutation")]
fn oracle_kept(set: &RecordSet) -> Kept {
    Kept::oracle(resolve(set, None))
}

#[cfg(not(feature = "mutation"))]
fn oracle_kept(set: &RecordSet) -> Kept {
    Kept::fresh(set, Within::All)
}

/// What admission found of a record.
struct Admitted {
    deps: Vec<RecordId>,
    about: Vec<RecordId>,
    support: Option<RecordId>,
    rank: u32,
}

/// The record that states `p`, in `res`: the seed for the owner, the membership grant for a
/// node, the statement for anyone else.
fn stating(set: &RecordSet, res: &Resolution, p: PrincipalId) -> Option<RecordId> {
    if p == res.view.owner {
        return Some(RecordId(set.mesh.0));
    }
    if let Some(m) = res.membership.get(&p) {
        return Some(*m);
    }
    res.effective
        .contains(&RecordId(p.0))
        .then_some(RecordId(p.0))
}

/// Section 6, rules 3 to 7, for a record whose parents are in the set.
fn admit(
    set: &RecordSet,
    r: &Record,
    res: &Resolution,
    past: &dyn Fn(&RecordId) -> bool,
) -> Result<Admitted, Refused> {
    let mesh = set.mesh;
    let c = &r.claims;
    let iss = c.iss.ok_or(Refused::NotIssuers)?.id;
    if mutated!(IssuerUnchecked) && r.kind == RecordKind::Membership {
        return Ok(Admitted {
            deps: Vec::new(),
            about: Vec::new(),
            support: None,
            rank: 0,
        });
    }
    // Rule 3: its key is its issuer's.
    let key = res.keys.get(&r.kid).ok_or(Refused::NotIssuers)?;
    if key.principal != iss {
        return Err(Refused::NotIssuers);
    }
    let issuer = stating(set, res, iss).ok_or(Refused::NotIssuers)?;
    let mut deps = alloc::vec![issuer, key.record];
    let mut about = Vec::new();
    let mut support = None;
    let mut rank = 0;
    let owner = res.view.owner;
    let stated_principal = |p: PrincipalId| -> Option<RecordId> {
        stating(set, res, p).filter(|_| {
            p == owner || res.membership.contains_key(&p) || res.view.principals.contains_key(&p)
        })
    };
    let free_key =
        |k: &[u8; 32]| valid_key(k) && !res.keys.contains_key(k) && !res.twice.contains(k);
    // Rule 8: a key that was taken back is ended for good: nothing binds or admits it again.
    if let (
        RecordKind::Membership | RecordKind::Binding | RecordKind::SealingKey,
        Some(CoseKey::Ed25519(k) | CoseKey::X25519(k)),
    ) = (r.kind, c.cnf)
        && res.ended_keys.contains(&k)
    {
        return Err(Refused::EndedKey);
    }
    // Rule 4, by kind.
    match r.kind {
        RecordKind::Membership => {
            let (Some(CoseKey::Ed25519(k)), Some(SubjectText::Who(sub))) = (c.cnf, c.sub) else {
                return Err(Refused::Authority);
            };
            // Valid, not the owner key, bound to no principal: a member is not admitted again.
            let unbound = valid_key(&k) && !res.twice.contains(&k) && !res.keys.contains_key(&k);
            if sub.id != node_id(mesh, &k) || !unbound {
                return Err(Refused::Authority);
            }
            if iss == owner {
                if c.invite.is_some() {
                    return Err(Refused::Authority);
                }
            } else {
                // A member, under an invite of this mesh by a member, its token not yet used
                // for another node in this record's past.
                if !res.view.members.contains(&iss) {
                    return Err(Refused::Authority);
                }
                let invite = c
                    .invite
                    .as_deref()
                    .and_then(|b| open(b, Some(mesh)).ok())
                    .filter(|i| i.kind == RecordKind::Invite)
                    .ok_or(Refused::Authority)?;
                let inviter = invite.claims.iss.ok_or(Refused::Authority)?.id;
                let inviter_key = res.keys.get(&invite.kid).ok_or(Refused::Authority)?;
                if inviter_key.principal != inviter || !res.view.members.contains(&inviter) {
                    return Err(Refused::Authority);
                }
                let token = (inviter, invite.claims.cti.clone().unwrap_or_default());
                if res
                    .tokens
                    .get(&token)
                    .is_some_and(|nodes| nodes.iter().any(|n| *n != sub.id))
                {
                    return Err(Refused::SpentToken);
                }
                if let Some(m) = res.membership.get(&inviter) {
                    deps.push(*m);
                }
                support = res.membership.get(&iss).copied();
            }
        }
        RecordKind::Statement => {
            let s = c.stated.as_ref().ok_or(Refused::Authority)?;
            if reserved(s) {
                return Err(Refused::Authority);
            }
            let kind = Kind::System(s.kind);
            let target = match s.scope {
                Some(scope) => {
                    if !known_scope(res, scope) {
                        return Err(Refused::Authority);
                    }
                    if s.kind.scoping() == Scoping::System && scope != res.view.system {
                        return Err(Refused::Authority);
                    }
                    Target::KindIn(scope, kind)
                }
                None => Target::Kind(kind),
            };
            support =
                holds(&res.view, iss, &Action::Manage, &target).map_err(|()| Refused::Authority)?;
            if let Some(scope) = s.scope
                && scope != res.view.system
                && scope != res.view.default
            {
                about.push(RecordId(scope.0));
            }
        }
        RecordKind::Name => {
            let s = c.stated.as_ref().ok_or(Refused::Authority)?;
            if reserved(s) {
                return Err(Refused::Authority);
            }
            let thing = s.thing.ok_or(Refused::Authority)?;
            let derived = (s.kind == SystemKind::User && thing == owner.0)
                || (s.kind == SystemKind::Scope
                    && (thing == res.view.system.0 || thing == res.view.default.0));
            if !derived && res.stated.get(&thing) != Some(&(s.kind, s.scope)) {
                return Err(Refused::Authority);
            }
            let target = Target::Resource(Resource {
                scope: s.scope,
                kind: Kind::System(s.kind),
                id: ResourceId::Bytes(thing),
                sub: None,
            });
            support =
                holds(&res.view, iss, &Action::Manage, &target).map_err(|()| Refused::Authority)?;
            if !derived {
                about.push(RecordId(thing));
            }
        }
        RecordKind::GroupMember => {
            let (Some(SubjectText::Who(sub)), Some(Target::Resource(g))) = (c.sub, &c.target)
            else {
                return Err(Refused::Authority);
            };
            let ResourceId::Bytes(group) = g.id else {
                return Err(Refused::Authority);
            };
            if res.stated.get(&group) != Some(&(SystemKind::Group, None)) {
                return Err(Refused::Authority);
            }
            let member = stated_principal(sub.id).ok_or(Refused::Authority)?;
            let target = Target::Resource(g.clone());
            support =
                holds(&res.view, iss, &Action::Manage, &target).map_err(|()| Refused::Authority)?;
            about.extend([RecordId(group), member]);
        }
        RecordKind::Binding => {
            let (Some(CoseKey::Ed25519(k)), Some(SubjectText::Who(sub))) = (c.cnf, c.sub) else {
                return Err(Refused::Authority);
            };
            if res.membership.contains_key(&sub.id) {
                return Err(Refused::Authority);
            }
            let bound = stated_principal(sub.id).ok_or(Refused::Authority)?;
            if !free_key(&k) {
                return Err(Refused::SecondKey);
            }
            let target =
                Target::Resource(principal_resource(&res.view, sub.id).ok_or(Refused::Authority)?);
            support =
                holds(&res.view, iss, &Action::Manage, &target).map_err(|()| Refused::Authority)?;
            about.push(bound);
        }
        RecordKind::Grant => {
            let held = Held {
                record: r.clone(),
                depth: 0,
                deps: Vec::new(),
                about: Vec::new(),
                support: None,
                rank: 0,
                closure: false,
            };
            let g = grant_of(mesh, &held).ok_or(Refused::Authority)?;
            support = could_issue(&res.view, &g).map_err(|()| Refused::Authority)?;
            if let crate::model::Subject::Principal(p) = g.subject
                && p.mesh == mesh
                && let Some(s) = stated_principal(p.id)
            {
                about.push(s);
            }
        }
        RecordKind::Delegation => {
            let is_user = iss == owner
                || res
                    .view
                    .principals
                    .get(&iss)
                    .is_some_and(|e| e.kind == PrincipalKind::User);
            if !is_user {
                return Err(Refused::Authority);
            }
            let held = Held {
                record: r.clone(),
                depth: 0,
                deps: Vec::new(),
                about: Vec::new(),
                support: None,
                rank: 0,
                closure: false,
            };
            let d = delegation_of(mesh, &held).ok_or(Refused::Authority)?;
            if let Some(under) = d.under {
                let u = res.view.delegations.get(&under).ok_or(Refused::Authority)?;
                let narrower = u.audience.id == iss
                    && u.audience.mesh == mesh
                    && u.actions.contains(&Action::Grant)
                    && d.actions.is_subset(&u.actions)
                    && u.target.covers_target(&d.target)
                    && d.until <= u.until
                    && crate::eval::no_wider(&u.conditions, &u.terms, &d.conditions, &d.terms);
                if !narrower {
                    return Err(Refused::Authority);
                }
                support = Some(under);
            }
            if d.audience.mesh == mesh
                && let Some(s) = stated_principal(d.audience.id)
            {
                about.push(s);
            }
        }
        RecordKind::TakingBack => {
            for e in c.ends.iter().flatten() {
                if (1..=7).any(|n| standing_id(mesh, n) == *e) {
                    if iss != owner {
                        return Err(Refused::Authority);
                    }
                    continue;
                }
                if !past(e) {
                    return Err(Refused::Authority);
                }
                let ended = set.get(e).ok_or(Refused::Authority)?;
                if matches!(ended.record.kind, RecordKind::Seed | RecordKind::TakingBack) {
                    return Err(Refused::Authority);
                }
                // M3's other rules, for the comparison (rung W2c): only the owner takes back a
                // membership grant; or any member takes back any.
                if ended.record.kind == RecordKind::Membership && iss != owner {
                    if mutated!(OwnerOnly) {
                        return Err(Refused::Authority);
                    }
                    if mutated!(AnyMember) && res.view.members.contains(&iss) {
                        continue;
                    }
                }
                if iss == owner || ended.record.claims.iss.is_some_and(|w| w.id == iss) {
                    continue;
                }
                // Its own key: a record that binds the key this taking back is signed under, whoever
                // issued it (a box leaving for good). Rule 3 made that key the issuer's; the record
                // that binds it is already among the deps.
                if matches!(
                    ended.record.kind,
                    RecordKind::Membership | RecordKind::Binding
                ) && ended.record.claims.cnf == Some(CoseKey::Ed25519(r.kid))
                    && !mutated!(OwnKeyKept)
                {
                    continue;
                }
                // Above it: the issuer of a record on its chain.
                let mut link = ended.support;
                let mut found = None;
                while let Some(s) = link {
                    let Some(h) = set.get(&s) else { break };
                    if h.record.claims.iss.is_some_and(|w| w.id == iss) {
                        found = Some(s);
                        break;
                    }
                    link = h.support;
                }
                // Above it by its invite (the owner's answer of 2026-12-15): of a membership grant a
                // node made under an invite, the invite's issuer, or the issuer of a record on that
                // issuer's chain.
                if found.is_none() && !mutated!(InviterNotAbove) {
                    found = above_by_invite(set, ended, iss);
                }
                let found = found.ok_or(Refused::Authority)?;
                deps.push(found);
                let mut up = set.get(&found).and_then(|h| h.support);
                while let Some(l) = up {
                    deps.push(l);
                    up = set.get(&l).and_then(|h| h.support);
                }
            }
            rank = res.rank_of(iss);
        }
        RecordKind::SecretVersion => {
            // Whom the evaluator lets `write` the secret, by the model's own rule: the issuer
            // holds `write` on it (rule 4, as a statement's issuer holds `manage`).
            let (Some(Target::Resource(s)), Some(v)) = (&c.target, c.version) else {
                return Err(Refused::Authority);
            };
            let (Some(scope), ResourceId::Bytes(secret)) = (s.scope, s.id.clone()) else {
                return Err(Refused::Authority);
            };
            if res.stated.get(&secret) != Some(&(SystemKind::Secret, Some(scope))) {
                return Err(Refused::Authority);
            }
            let target = Target::Resource(s.clone());
            support =
                holds(&res.view, iss, &Action::Write, &target).map_err(|()| Refused::Authority)?;
            // Its number: one more than the highest of the secret's versions in its past.
            let last = set
                .versions_of(&secret)
                .filter(|e| past(e))
                .filter_map(|e| set.get(e)?.record.claims.version)
                .map(|w| w.number)
                .max()
                .unwrap_or(0);
            if last.checked_add(1) != Some(v.number) {
                return Err(Refused::Version);
            }
            about.push(RecordId(secret));
            // Fixed when it is made: what orders two versions of one number that did not see
            // each other (`spec/records.md`, section 7).
            rank = res.rank_of(iss);
        }
        RecordKind::SealingKey => {
            // Rule 6: a key another principal's sealing key in effect states is refused.
            if let Some(CoseKey::X25519(x)) = c.cnf
                && res
                    .sealing
                    .get(&x)
                    .is_some_and(|by| by.iter().any(|p| *p != iss))
            {
                return Err(Refused::SecondKey);
            }
        }
        RecordKind::Seed
        | RecordKind::Invite
        | RecordKind::Context
        | RecordKind::Instance
        | RecordKind::Sealed => {
            return Err(Refused::NotForTheSet);
        }
    }
    if let Some(s) = support {
        deps.push(s);
        // The rest of the chain, back to root authority or a standing grant.
        let mut link = set.get(&s).and_then(|h| h.support);
        while let Some(l) = link {
            deps.push(l);
            link = set.get(&l).and_then(|h| h.support);
        }
    }
    deps.sort();
    deps.dedup();
    about.sort();
    about.dedup();
    Ok(Admitted {
        deps,
        about,
        support,
        rank,
    })
}

/// Whether `taker` is above `ended`, a membership grant a node made under an invite, by that
/// invite (section 6, rule 4): the record found, which goes into the taking back's `deps` with
/// its own chain as a record found on the grant's chain does. It is the inviter's membership grant
/// the grant relied on when `taker` issued the invite; else the first record on that grant's chain
/// that `taker` issued. `None` for any other record, and for a taker above it by neither.
fn above_by_invite(set: &RecordSet, ended: &Held, taker: PrincipalId) -> Option<RecordId> {
    if ended.record.kind != RecordKind::Membership {
        return None;
    }
    let invite = open(ended.record.claims.invite.as_deref()?, Some(set.mesh)).ok()?;
    let inviter = invite.claims.iss?.id;
    // The inviter's membership grant, which the grant's admission put among its deps.
    let invited_by = ended.deps.iter().copied().find(|d| {
        set.get(d).is_some_and(|h| {
            h.record.kind == RecordKind::Membership
                && matches!(h.record.claims.sub, Some(SubjectText::Who(w)) if w.id == inviter)
        })
    })?;
    if inviter == taker {
        return Some(invited_by);
    }
    let mut link = Some(invited_by);
    while let Some(s) = link {
        let h = set.get(&s)?;
        if h.record.claims.iss.is_some_and(|w| w.id == taker) {
            return Some(s);
        }
        link = h.support;
    }
    None
}

/// Whether `scope` is a scope of the mesh: `system`, `default`, or one an effective statement
/// states.
fn known_scope(res: &Resolution, scope: crate::model::ScopeId) -> bool {
    scope == res.view.system
        || scope == res.view.default
        || res.stated.get(&scope.0) == Some(&(SystemKind::Scope, None))
}

/// A scope's name that references take (`spec/model.md`, section 3): `user`, `group`, `mesh` and
/// `scope`.
fn reserved(s: &crate::record::Stated) -> bool {
    s.kind == SystemKind::Scope && ["user", "group", "mesh", "scope"].contains(&s.name.as_str())
}
