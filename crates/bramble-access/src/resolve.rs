//! Resolution (`spec/records.md`, section 7): one pure function of a record set, with no time,
//! from which the evaluator's [`View`] comes. This is its plain form, worked out whole: the
//! record set keeps its resolution by [`crate::kept`], and this is that one's oracle in the tests,
//! and the resolution under a test-only mutation.
//!
//! Step 1 visits the takings back in the smallest topological order by rank, then record id, and
//! applies each whose own footing is not gone; step 2 decides every other record in canonical
//! order. A record `d` is **gone for** `r` if it is not effective, unless a taking back that
//! ended it had `r` in its past ("seen stays").

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::eval::matches;
use crate::line::escape;
use crate::model::{
    Action, Caller, Conditions, Delegation, Grant, Kind, MeshId, PrincipalId, PrincipalKind,
    PrincipalRef, RecordId, Resource, ResourceId, ScopeId, Subject, SystemKind, Target, hex16,
};
use crate::record::{CoseKey, RecordKind, SubjectText, Who, open};
use crate::set::{Held, RecordSet};
use crate::view::{Credential, Entry, NameKey, SecretEntry, View, node_id, standing_id};

/// Who a key is a credential of, and the record that binds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyOf {
    pub(crate) principal: PrincipalId,
    pub(crate) record: RecordId,
    /// When its binding ends (`exp`, in seconds): of several that bind it to one principal, the
    /// latest end, none being later than any.
    pub(crate) until: Option<u64>,
}

impl KeyOf {
    /// What the view holds of it.
    pub(crate) fn credential(&self) -> Credential {
        Credential {
            principal: self.principal,
            until: self.until,
        }
    }
}

/// The latest of `ends`, none being later than any.
pub(crate) fn latest_end(mut ends: impl Iterator<Item = Option<u64>>) -> Option<u64> {
    ends.try_fold(0, |last: u64, end| end.map(|e| last.max(e)))
}

/// A conflict: records that did not see each other, which change nothing but are reported
/// (`spec/records.md`, section 7, "What comes out").
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Conflict {
    /// An invite's token used for several nodes.
    Token {
        inviter: PrincipalId,
        token: Vec<u8>,
        nodes: BTreeSet<PrincipalId>,
    },
    /// One key bound to several principals: it counts for none.
    Key {
        key: [u8; 32],
        principals: BTreeSet<PrincipalId>,
    },
    /// One name moved to several things: it names none.
    Name {
        kind: String,
        scope: Option<ScopeId>,
        name: String,
        things: BTreeSet<[u8; 32]>,
    },
    /// Two sealing keys of one credential: neither is used.
    SealingKey {
        principal: PrincipalId,
        kid: [u8; 32],
        records: BTreeSet<RecordId>,
    },
    /// One sealing key stated by several principals: it is used for none.
    Sealing {
        key: [u8; 32],
        principals: BTreeSet<PrincipalId>,
    },
}

fn list<'a>(ids: impl Iterator<Item = &'a [u8; 32]>) -> String {
    ids.map(hex16).collect::<Vec<_>>().join(",")
}

impl Conflict {
    /// Its line in the node's journal (`spec/records.md`, section 7).
    pub(crate) fn line(&self) -> String {
        match self {
            Conflict::Token {
                inviter,
                token,
                nodes,
            } => format!(
                "access conflict token={}/{} nodes={}\n",
                hex16(&inviter.0),
                crate::model::hex(token),
                list(nodes.iter().map(|n| &n.0))
            ),
            Conflict::Key { key, principals } => format!(
                "access conflict key={} principals={}\n",
                hex16(key),
                list(principals.iter().map(|p| &p.0))
            ),
            Conflict::Name {
                kind,
                scope,
                name,
                things,
            } => format!(
                "access conflict name={}/{}/{} things={}\n",
                scope.map_or_else(|| String::from("-"), |s| hex16(&s.0)),
                kind,
                escape(name),
                list(things.iter())
            ),
            Conflict::SealingKey {
                principal,
                kid,
                records,
            } => format!(
                "access conflict sealing-key={}/{} records={}\n",
                hex16(&principal.0),
                hex16(kid),
                list(records.iter().map(|r| &r.0))
            ),
            Conflict::Sealing { key, principals } => format!(
                "access conflict sealing={} principals={}\n",
                hex16(key),
                list(principals.iter().map(|p| &p.0))
            ),
        }
    }
}

/// What resolution gives: the view, and what admissibility and the core read beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resolution {
    pub(crate) view: View,
    /// The effective records, standing grants among them.
    pub(crate) effective: BTreeSet<RecordId>,
    /// The records ended by applied takings back.
    pub(crate) ended: BTreeSet<RecordId>,
    /// The same, each with the applied takings back that ended it.
    pub(crate) ended_by: BTreeMap<RecordId, Vec<RecordId>>,
    /// The takings back applied, in step 1's order.
    pub(crate) applied: Vec<RecordId>,
    /// The keys ended for good: each key a record taken by an applied taking back binds.
    pub(crate) ended_keys: BTreeSet<[u8; 32]>,
    /// The effective credentials: each key, who it is of and what binds it. A key bound twice
    /// unseen is in none.
    pub(crate) keys: BTreeMap<[u8; 32], KeyOf>,
    /// The keys bound twice unseen.
    pub(crate) twice: BTreeSet<[u8; 32]>,
    /// Each sealing key in effect, the principals that state it: one, or several unseen
    /// (section 6, rules 6 and 7). A principal's two of one credential, unseen, count here too.
    pub(crate) sealing: BTreeMap<[u8; 32], BTreeSet<PrincipalId>>,
    /// Each member node's effective membership grant, the lowest id of its grants.
    pub(crate) membership: BTreeMap<PrincipalId, RecordId>,
    /// Each stated thing, by id: its kind and scope.
    pub(crate) stated: BTreeMap<[u8; 32], (SystemKind, Option<ScopeId>)>,
    /// Each invite token, `(inviter, token)`, and the nodes the grants that carry it admit.
    pub(crate) tokens: BTreeMap<(PrincipalId, Vec<u8>), BTreeSet<PrincipalId>>,
    /// Each principal's rank: the length of its shortest chain to root authority.
    pub(crate) rank: BTreeMap<PrincipalId, u32>,
    /// The conflicts, as their lines say them.
    pub(crate) conflicts: BTreeSet<Conflict>,
}

impl Resolution {
    /// A principal's rank: the owner 0, one with no chain [`u32::MAX`].
    pub(crate) fn rank_of(&self, p: PrincipalId) -> u32 {
        self.rank.get(&p).copied().unwrap_or(u32::MAX)
    }
}

/// The model's principal for a record's text.
pub(crate) fn principal(mesh: MeshId, w: Who) -> PrincipalRef {
    PrincipalRef {
        mesh: w.mesh.unwrap_or(mesh),
        id: w.id,
    }
}

/// The model's subject for a record's subject text.
pub(crate) fn subject(mesh: MeshId, s: SubjectText) -> Subject {
    match s {
        SubjectText::Who(w) => Subject::Principal(principal(mesh, w)),
        SubjectText::Group(g) => Subject::Group(g),
        SubjectText::Services(s) => Subject::ServicesOf(s),
        SubjectText::Members => Subject::Members,
        SubjectText::Authenticated => Subject::Authenticated,
        SubjectText::Anyone => Subject::Anyone,
    }
}

/// The grant a grant record states.
pub(crate) fn grant_of(mesh: MeshId, h: &Held) -> Option<Grant> {
    let c = &h.record.claims;
    let mut conditions = c.conditions.clone().unwrap_or_default();
    conditions.until = c.exp;
    conditions.not_before = c.nbf;
    Some(Grant {
        id: h.record.id,
        subject: subject(mesh, c.sub?),
        actions: c.actions.clone()?,
        target: c.target.clone()?,
        issuer: principal(mesh, c.iss?),
        conditions,
        terms: c.terms.clone().unwrap_or_default(),
    })
}

/// The delegation a delegation record states.
pub(crate) fn delegation_of(mesh: MeshId, h: &Held) -> Option<Delegation> {
    let c = &h.record.claims;
    Some(Delegation {
        id: h.record.id,
        issuer: principal(mesh, c.iss?),
        audience: principal(mesh, c.may_act?),
        actions: c.actions.clone()?,
        target: c.target.clone()?,
        until: c.exp?,
        conditions: Conditions {
            not_before: c.nbf,
            ..c.conditions.clone().unwrap_or_default()
        },
        terms: c.terms.clone().unwrap_or_default(),
        under: c.under,
    })
}

/// The records of `set` (all, or those in `within`, which is closed under parents) in canonical
/// order.
fn records<'s>(set: &'s RecordSet, within: Option<&BTreeSet<RecordId>>) -> Vec<&'s Held> {
    set.canonical()
        .filter(|h| within.is_none_or(|w| w.contains(&h.record.id)))
        .collect()
}

/// The pasts of takings back, each worked out when first needed.
struct Pasts<'s> {
    set: &'s RecordSet,
    of: BTreeMap<RecordId, BTreeSet<RecordId>>,
}

impl<'s> Pasts<'s> {
    fn new(set: &'s RecordSet) -> Pasts<'s> {
        Pasts {
            set,
            of: BTreeMap::new(),
        }
    }

    /// Whether `r` is in the past of `t`.
    fn saw(&mut self, t: RecordId, r: RecordId) -> bool {
        let set = self.set;
        self.of
            .entry(t)
            .or_insert_with(|| set.ancestors(&[t]))
            .contains(&r)
    }
}

/// The key a record binds (`cnf`): a membership grant's node key, a credential binding's key, a
/// sealing key's X25519 key. The seed's is the owner key, which nothing ends.
pub(crate) fn bound_key(h: &Held) -> Option<[u8; 32]> {
    match (h.record.kind, h.record.claims.cnf) {
        (
            RecordKind::Membership | RecordKind::Binding | RecordKind::SealingKey,
            Some(CoseKey::Ed25519(k) | CoseKey::X25519(k)),
        ) => Some(k),
        _ => None,
    }
}

/// Each record or key, with the takings back that took or ended it.
type ByTaking<T> = BTreeMap<T, Vec<RecordId>>;

/// What the applied takings back end, before anything is judged effective: each record taken,
/// with the takings back that took it (those that ended it, and those that ended what it is
/// about: a principal's credentials fall with it), and each key ended, with the takings back
/// that ended it (a key a taken record binds: `spec/records.md`, section 7, "Ended keys").
fn taken_and_ended(
    records: &[&Held],
    ended_by: &BTreeMap<RecordId, Vec<RecordId>>,
) -> (ByTaking<RecordId>, ByTaking<[u8; 32]>) {
    let mut taken = ended_by.clone();
    let mut keys: BTreeMap<[u8; 32], Vec<RecordId>> = BTreeMap::new();
    for h in records {
        let id = h.record.id;
        let by: Vec<RecordId> = h
            .about
            .iter()
            .filter_map(|a| taken.get(a))
            .flatten()
            .copied()
            .collect();
        if !by.is_empty() {
            taken.entry(id).or_default().extend(by);
        }
        if let (Some(ts), Some(k)) = (taken.get(&id), bound_key(h)) {
            keys.entry(k).or_default().extend(ts.iter().copied());
        }
    }
    (taken, keys)
}

/// The keys the applied takings back ended.
fn keys_ended(
    records: &[&Held],
    ended_by: &BTreeMap<RecordId, Vec<RecordId>>,
) -> BTreeSet<[u8; 32]> {
    if mutated!(KeysNotEnded) || mutated!(AddWins) {
        return BTreeSet::new();
    }
    taken_and_ended(records, ended_by).1.into_keys().collect()
}

/// Which records are effective, given what the applied takings back ended; and, for each record
/// that is not, the takings back it was taken by: those that ended it, those that ended what it
/// is about, and those that ended the key it binds.
fn effective_pass(
    mesh: MeshId,
    records: &[&Held],
    ended_by: &BTreeMap<RecordId, Vec<RecordId>>,
    past: &mut Pasts<'_>,
) -> (BTreeSet<RecordId>, BTreeMap<RecordId, Vec<RecordId>>) {
    let mut eff: BTreeSet<RecordId> = (1..=7)
        .map(|n| standing_id(mesh, n))
        .filter(|s| !ended_by.contains_key(s))
        .collect();
    let (mut taken, ended_keys) = if mutated!(KeysNotEnded) || mutated!(AddWins) {
        (taken_and_ended(records, ended_by).0, BTreeMap::new())
    } else {
        taken_and_ended(records, ended_by)
    };
    for h in records {
        let id = h.record.id;
        if ended_by.contains_key(&id) {
            continue;
        }
        // A record that binds an ended key falls, seen or not, whoever issued it: it is taken by
        // the takings back that ended the key, and so is what is about it.
        let mut by: Vec<RecordId> = bound_key(h)
            .and_then(|k| ended_keys.get(&k))
            .cloned()
            .unwrap_or_default();
        let falls = !by.is_empty();
        by.extend(
            h.about
                .iter()
                .filter_map(|a| taken.get(a))
                .flatten()
                .copied(),
        );
        if !by.is_empty() {
            let ts = taken.entry(id).or_default();
            for t in by {
                if !ts.contains(&t) {
                    ts.push(t);
                }
            }
        }
        if falls {
            continue;
        }
        if h.about.iter().all(|a| eff.contains(a))
            && (mutated!(UnseenStays)
                || mutated!(AddWins)
                || h.deps.iter().all(|d| !gone_for(&eff, &taken, past, *d, id)))
        {
            eff.insert(id);
        }
    }
    (eff, taken)
}

/// Whether `d` is gone for `r`: not effective, and not taken by a taking back that saw `r`.
fn gone_for(
    eff: &BTreeSet<RecordId>,
    taken: &BTreeMap<RecordId, Vec<RecordId>>,
    past: &mut Pasts<'_>,
    d: RecordId,
    r: RecordId,
) -> bool {
    !eff.contains(&d)
        && (mutated!(SeenFalls)
            || !taken
                .get(&d)
                .is_some_and(|ts| ts.iter().any(|t| past.saw(*t, r))))
}

/// Step 1's order: rank, then record id (section 7). Under the test-only mutations, rank
/// ignored; or D5's rule, every member of one rank and the earlier admitted first.
fn order_key(records: &[&Held], t: &Held) -> (u32, u32, RecordId) {
    let _ = records;
    if mutated!(RankIgnored) {
        return (0, 0, t.record.id);
    }
    #[cfg(feature = "mutation")]
    if mutated!(AnyMember) {
        let admitted = t.record.claims.iss.and_then(|w| {
            records
                .iter()
                .filter(|h| h.record.kind == RecordKind::Membership)
                .filter(
                    |h| matches!(h.record.claims.sub, Some(SubjectText::Who(s)) if s.id == w.id),
                )
                .map(|h| h.depth)
                .min()
        });
        return (t.rank.min(1), admitted.unwrap_or(0), t.record.id);
    }
    (t.rank, 0, t.record.id)
}

/// The takings back of `applied` tied with `t`: of its rank, and concurrent with it (step 1 visits
/// none of them after `t`, so concurrent is `t` not having one in its past). Section 7: of two
/// takings back of one rank that did not see each other, neither stops the other (both fall).
/// None under the test-only mutations `LowerIdWins`, the rule before (the lower id first), and
/// `AnyMember`, D5's (the earlier admitted first).
fn tied_with(
    set: &RecordSet,
    applied: &[RecordId],
    t: &Held,
    past: &mut Pasts<'_>,
) -> BTreeSet<RecordId> {
    if mutated!(LowerIdWins) || mutated!(AnyMember) {
        return BTreeSet::new();
    }
    let rank_of = |id: &RecordId| set.get(id).map(|h| h.rank);
    applied
        .iter()
        .filter(|a| rank_of(a) == Some(t.rank) && !past.saw(t.record.id, **a))
        .copied()
        .collect()
}

/// `ended_by` less what the takings back `apart` ended.
pub(crate) fn without(
    ended_by: &BTreeMap<RecordId, Vec<RecordId>>,
    apart: &BTreeSet<RecordId>,
) -> BTreeMap<RecordId, Vec<RecordId>> {
    ended_by
        .iter()
        .filter_map(|(e, by)| {
            let by: Vec<RecordId> = by.iter().filter(|t| !apart.contains(t)).copied().collect();
            (!by.is_empty()).then_some((*e, by))
        })
        .collect()
}

/// Whether the taking back `t`'s footing holds, judged with `applied` (the takings back step 1
/// applied before it) but those tied with it ([`tied_with`]): what the kept resolution asks where
/// its own state, which counts them, says no.
pub(crate) fn applies_apart(
    set: &RecordSet,
    records: &[&Held],
    applied: &[RecordId],
    t: &Held,
) -> bool {
    let mut past = Pasts::new(set);
    let tied = tied_with(set, applied, t, &mut past);
    let mut ended_by: BTreeMap<RecordId, Vec<RecordId>> = BTreeMap::new();
    for a in applied.iter().filter(|a| !tied.contains(a)) {
        let Some(h) = set.get(a) else { continue };
        for e in h.record.claims.ends.iter().flatten() {
            ended_by.entry(*e).or_default().push(*a);
        }
    }
    let (eff, taken) = effective_pass(set.mesh, records, &ended_by, &mut past);
    t.deps
        .iter()
        .all(|d| !gone_for(&eff, &taken, &mut past, *d, t.record.id))
}

/// Whether any of `applied` is tied with `t` ([`tied_with`]), by the set's index of pasts.
pub(crate) fn any_tied(set: &RecordSet, applied: &[RecordId], t: &Held) -> bool {
    if mutated!(LowerIdWins) || mutated!(AnyMember) {
        return false;
    }
    applied.iter().any(|a| {
        set.get(a)
            .is_some_and(|h| h.rank == t.rank && !set.in_past(&t.record.id, a))
    })
}

/// Resolves `set`, or the part of it in `within` (a record's past, for admissibility).
pub(crate) fn resolve(set: &RecordSet, within: Option<&BTreeSet<RecordId>>) -> Resolution {
    let mesh = set.mesh;
    let records = records(set, within);
    let mut past = Pasts::new(set);
    let takings: Vec<&Held> = records
        .iter()
        .copied()
        .filter(|h| h.record.kind == RecordKind::TakingBack)
        .collect();
    // The takings back in each one's past: what must be visited before it.
    let mut before: BTreeMap<RecordId, BTreeSet<RecordId>> = BTreeMap::new();
    for t in &takings {
        let id = t.record.id;
        let earlier = takings
            .iter()
            .map(|o| o.record.id)
            .filter(|o| *o != id && past.saw(id, *o))
            .collect();
        before.insert(id, earlier);
    }

    // Step 1: the takings back, in order.
    let mut ended_by: BTreeMap<RecordId, Vec<RecordId>> = BTreeMap::new();
    let mut visited: BTreeSet<RecordId> = BTreeSet::new();
    let mut applied = Vec::new();
    while visited.len() < takings.len() {
        let next = takings
            .iter()
            .filter(|t| !visited.contains(&t.record.id))
            .filter(|t| {
                before
                    .get(&t.record.id)
                    .is_none_or(|b| b.is_subset(&visited))
            })
            .min_by_key(|t| order_key(&records, t));
        let Some(t) = next else { break };
        let id = t.record.id;
        visited.insert(id);
        // Judged with the takings back applied before it but those of its own rank it did not
        // see: of two of one rank, neither unseen by the other, both apply (both fall).
        let tied = tied_with(set, &applied, t, &mut past);
        let apart;
        let for_t = if tied.is_empty() {
            &ended_by
        } else {
            apart = without(&ended_by, &tied);
            &apart
        };
        let (eff, taken) = effective_pass(mesh, &records, for_t, &mut past);
        if !mutated!(TakingBackIgnored)
            && t.deps
                .iter()
                .all(|d| !gone_for(&eff, &taken, &mut past, *d, id))
        {
            applied.push(id);
            for e in t.record.claims.ends.iter().flatten() {
                ended_by.entry(*e).or_default().push(id);
            }
        }
    }

    // Step 2: every record.
    let (effective, _) = effective_pass(mesh, &records, &ended_by, &mut past);
    let ended_keys = keys_ended(&records, &ended_by);
    build(set, &records, effective, ended_by, applied, ended_keys)
}

/// What comes out: the view and the rest, from the effective records.
fn build(
    set: &RecordSet,
    records: &[&Held],
    effective: BTreeSet<RecordId>,
    ended_by: BTreeMap<RecordId, Vec<RecordId>>,
    applied: Vec<RecordId>,
    ended_keys: BTreeSet<[u8; 32]>,
) -> Resolution {
    let mesh = set.mesh;
    let ended: BTreeSet<RecordId> = ended_by.keys().copied().collect();
    let mut view = View::rooted(mesh);
    for n in 1..=7 {
        let s = standing_id(mesh, n);
        if ended.contains(&s) {
            view.take_back(s);
        }
    }
    let mut keys_seen: BTreeMap<[u8; 32], Vec<KeyOf>> = BTreeMap::new();
    let mut membership: BTreeMap<PrincipalId, RecordId> = BTreeMap::new();
    let mut stated: BTreeMap<[u8; 32], (SystemKind, Option<ScopeId>)> = BTreeMap::new();
    let mut tokens: BTreeMap<(PrincipalId, Vec<u8>), BTreeSet<PrincipalId>> = BTreeMap::new();
    // Name-giving records by name: (record, thing).
    let mut naming: BTreeMap<NameKey, Vec<(RecordId, [u8; 32])>> = BTreeMap::new();
    let mut sealing: BTreeMap<(PrincipalId, [u8; 32]), Vec<RecordId>> = BTreeMap::new();
    let mut conflicts = BTreeSet::new();
    let owner = view.owner;

    for h in records.iter().filter(|h| effective.contains(&h.record.id)) {
        let r = &h.record;
        let c = &r.claims;
        match r.kind {
            RecordKind::Seed => {
                if let Some(CoseKey::Ed25519(k)) = c.cnf {
                    keys_seen.entry(k).or_default().push(KeyOf {
                        principal: owner,
                        record: r.id,
                        until: None,
                    });
                }
            }
            RecordKind::Membership => {
                let (Some(CoseKey::Ed25519(key)), Some(iss)) = (c.cnf, c.iss) else {
                    continue;
                };
                let node = node_id(mesh, &key);
                view.member(&key, r.id, "");
                if let Some(e) = view.principals.get_mut(&node) {
                    e.name = None;
                }
                for part in 0..2u8 {
                    if let Some(g) = view.grants.get_mut(&(r.id, part)) {
                        g.issuer = principal(mesh, iss);
                    }
                }
                membership.entry(node).or_insert(r.id);
                keys_seen.entry(key).or_default().push(KeyOf {
                    principal: node,
                    record: r.id,
                    until: None,
                });
                if let Some(invite) = c.invite.as_deref().and_then(|b| open(b, Some(mesh)).ok())
                    && let (Some(inviter), Some(cti)) = (invite.claims.iss, invite.claims.cti)
                {
                    tokens.entry((inviter.id, cti)).or_default().insert(node);
                }
            }
            RecordKind::Statement => {
                let Some(s) = &c.stated else { continue };
                let id = r.id.0;
                stated.insert(id, (s.kind, s.scope));
                let entry = |kind| Entry {
                    kind,
                    scope: s.scope,
                    name: Some(s.name.clone()),
                };
                match s.kind {
                    SystemKind::User => {
                        view.principals
                            .insert(PrincipalId(id), entry(PrincipalKind::User));
                    }
                    SystemKind::Service => {
                        view.principals
                            .insert(PrincipalId(id), entry(PrincipalKind::Service));
                    }
                    SystemKind::Group => {
                        view.groups.entry(id).or_default();
                    }
                    SystemKind::Secret => {
                        if let Some(scope) = s.scope {
                            view.secrets.insert(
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
                naming
                    .entry((String::from(s.kind.word()), s.scope, s.name.clone()))
                    .or_default()
                    .push((r.id, id));
            }
            RecordKind::Binding => {
                if let (Some(CoseKey::Ed25519(k)), Some(SubjectText::Who(w))) = (c.cnf, c.sub) {
                    keys_seen.entry(k).or_default().push(KeyOf {
                        principal: w.id,
                        record: r.id,
                        until: c.exp,
                    });
                }
            }
            RecordKind::Name => {
                if let Some(s) = &c.stated
                    && let Some(thing) = s.thing
                {
                    naming
                        .entry((String::from(s.kind.word()), s.scope, s.name.clone()))
                        .or_default()
                        .push((r.id, thing));
                }
            }
            RecordKind::GroupMember => {
                if let (Some(SubjectText::Who(w)), Some(Target::Resource(g))) = (c.sub, &c.target)
                    && let ResourceId::Bytes(group) = g.id
                {
                    view.groups
                        .entry(group)
                        .or_default()
                        .insert(principal(mesh, w));
                }
            }
            RecordKind::Grant => {
                if let Some(g) = grant_of(mesh, h) {
                    view.grants.insert((g.id, 0), g);
                }
            }
            RecordKind::Delegation => {
                if let Some(d) = delegation_of(mesh, h) {
                    view.delegations.insert(d.id, d);
                }
            }
            RecordKind::SealingKey => {
                if let Some(iss) = c.iss {
                    sealing.entry((iss.id, r.kid)).or_default().push(r.id);
                }
            }
            _ => {}
        }
    }

    // Names: the records no other for the same name saw; several, a conflict.
    let mut renamed: Vec<((u32, RecordId), PrincipalId, String)> = Vec::new();
    for ((kind, scope, name), givers) in naming {
        let latest: Vec<(RecordId, [u8; 32])> = if givers.len() > 1 {
            maximal(set, &givers)
        } else {
            givers
        };
        let things: BTreeSet<[u8; 32]> = latest.iter().map(|(_, t)| *t).collect();
        if things.len() > 1 {
            conflicts.insert(Conflict::Name {
                kind: kind.clone(),
                scope,
                name: name.clone(),
                things: things.clone(),
            });
        }
        if let Some((by, thing)) = latest.first()
            && things.len() == 1
        {
            let depth = set.get(by).map_or(0, |h| h.depth);
            renamed.push(((depth, *by), PrincipalId(*thing), name.clone()));
        }
        view.names
            .insert((kind, scope, name), things.into_iter().collect());
    }
    // A principal's name in lines: the latest name given it.
    renamed.sort();
    for (_, p, name) in renamed {
        if let Some(e) = view.principals.get_mut(&p) {
            e.name = Some(name);
        }
    }

    // Keys: one principal each; bound twice unseen, none.
    let mut keys = BTreeMap::new();
    let mut twice = BTreeSet::new();
    for (key, of) in keys_seen {
        let principals: BTreeSet<PrincipalId> = of.iter().map(|k| k.principal).collect();
        match (principals.len(), of.first()) {
            (1, Some(first)) => {
                let lowest = of.iter().map(|k| k.record).min().unwrap_or(first.record);
                keys.insert(
                    key,
                    KeyOf {
                        principal: first.principal,
                        record: lowest,
                        until: latest_end(of.iter().map(|k| k.until)),
                    },
                );
            }
            _ => {
                twice.insert(key);
                conflicts.insert(Conflict::Key { key, principals });
            }
        }
    }
    view.keys = keys.iter().map(|(k, of)| (*k, of.credential())).collect();

    // Sealing keys: one per credential, while the credential is in use; two unseen, neither. One
    // key stated by two principals, unseen, is used for neither.
    let mut stating: BTreeMap<[u8; 32], BTreeSet<PrincipalId>> = BTreeMap::new();
    let x25519 = |record: &RecordId| match set.get(record).map(|h| h.record.claims.cnf) {
        Some(Some(CoseKey::X25519(x))) => Some(x),
        _ => None,
    };
    for ((p, kid), records) in sealing {
        if view.keys.get(&kid).map(|c| c.principal) != Some(p) {
            continue;
        }
        let pairs: Vec<(RecordId, [u8; 32])> = records.iter().map(|r| (*r, r.0)).collect();
        let latest = if pairs.len() > 1 {
            maximal(set, &pairs)
        } else {
            pairs
        };
        for x in latest.iter().filter_map(|(r, _)| x25519(r)) {
            stating.entry(x).or_default().insert(p);
        }
        match latest.as_slice() {
            [(record, _)] => {
                if let Some(x) = x25519(record) {
                    view.sealing.insert((p, kid), x);
                }
            }
            _ => {
                conflicts.insert(Conflict::SealingKey {
                    principal: p,
                    kid,
                    records: latest.iter().map(|(r, _)| *r).collect(),
                });
            }
        }
    }
    for (x, principals) in &stating {
        if principals.len() > 1 {
            view.sealing.retain(|_, used| used != x);
            conflicts.insert(Conflict::Sealing {
                key: *x,
                principals: principals.clone(),
            });
        }
    }

    // Tokens used for several nodes.
    for ((inviter, token), nodes) in &tokens {
        if nodes.len() > 1 {
            conflicts.insert(Conflict::Token {
                inviter: *inviter,
                token: token.clone(),
                nodes: nodes.clone(),
            });
        }
    }

    let rank = ranks(&view, &membership, set);
    Resolution {
        view,
        effective,
        ended,
        ended_by,
        applied,
        ended_keys,
        keys,
        twice,
        sealing: stating,
        membership,
        stated,
        tokens,
        rank,
        conflicts,
    }
}

/// Of records naming one thing each, those no other one has in its past, by record id.
fn maximal(set: &RecordSet, givers: &[(RecordId, [u8; 32])]) -> Vec<(RecordId, [u8; 32])> {
    let pasts: Vec<BTreeSet<RecordId>> = givers.iter().map(|(r, _)| set.ancestors(&[*r])).collect();
    let mut out: Vec<(RecordId, [u8; 32])> = givers
        .iter()
        .filter(|(r, _)| {
            !givers
                .iter()
                .zip(&pasts)
                .any(|((o, _), p)| o != r && p.contains(r))
        })
        .copied()
        .collect();
    out.sort();
    out
}

/// Each principal's rank: the owner 0; a node one more than the issuer of its membership grant;
/// any other principal one more than the issuer of a grant that names it, its group or its
/// scope's services. Grants to `members`, `authenticated` or `anyone` give no rank: every
/// principal would otherwise be one step from the owner through G4.
pub(crate) fn ranks(
    view: &View,
    membership: &BTreeMap<PrincipalId, RecordId>,
    set: &RecordSet,
) -> BTreeMap<PrincipalId, u32> {
    // Who each principal gives a chain to: the nodes it admitted, and the principals its grants
    // name, by themselves, by a group or as a scope's services.
    let mut services: BTreeMap<ScopeId, Vec<PrincipalId>> = BTreeMap::new();
    for (p, e) in &view.principals {
        if let (PrincipalKind::Service, Some(s)) = (e.kind, e.scope) {
            services.entry(s).or_default().push(*p);
        }
    }
    let mut to: BTreeMap<PrincipalId, Vec<PrincipalId>> = BTreeMap::new();
    for (node, record) in membership {
        if let Some(iss) = set.get(record).and_then(|h| h.record.claims.iss) {
            to.entry(iss.id).or_default().push(*node);
        }
    }
    for g in view.grants.values().filter(|g| g.issuer.mesh == view.mesh) {
        let named: Vec<PrincipalId> = match &g.subject {
            Subject::Principal(p) if p.mesh == view.mesh => alloc::vec![p.id],
            Subject::Group(group) => view
                .groups
                .get(group)
                .into_iter()
                .flatten()
                .filter(|p| p.mesh == view.mesh)
                .map(|p| p.id)
                .collect(),
            Subject::ServicesOf(s) => services.get(s).cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        to.entry(g.issuer.id).or_default().extend(named);
    }
    // Breadth first from the owner: each principal's shortest chain.
    let mut rank: BTreeMap<PrincipalId, u32> = BTreeMap::new();
    rank.insert(view.owner, 0);
    let mut frontier = alloc::vec![view.owner];
    let mut depth: u32 = 0;
    while !frontier.is_empty() {
        depth = depth.saturating_add(1);
        let mut next = Vec::new();
        for p in frontier {
            for q in to.get(&p).into_iter().flatten() {
                if !rank.contains_key(q) {
                    rank.insert(*q, depth);
                    next.push(*q);
                }
            }
        }
        frontier = next;
    }
    rank
}

/// The resource of a principal, as a target of `manage` (a credential binding's issuer holds
/// `manage` on it): a user in no scope, a service in its own.
pub(crate) fn principal_resource(view: &View, p: PrincipalId) -> Option<Resource> {
    let (kind, scope) = if p == view.owner {
        (SystemKind::User, None)
    } else {
        let e = view.principals.get(&p)?;
        match e.kind {
            PrincipalKind::User => (SystemKind::User, None),
            PrincipalKind::Service => (SystemKind::Service, e.scope),
        }
    };
    Some(Resource {
        scope,
        kind: Kind::System(kind),
        id: ResourceId::Bytes(p.0),
        sub: None,
    })
}

/// Whether `p` holds `action` on everything `target` covers, under its own authority, ignoring
/// conditions (`spec/records.md`, section 6, rule 4: admissibility has no time and no ask): root
/// authority (`None`), or the lowest grant that does (`Some`).
pub(crate) fn holds(
    view: &View,
    p: PrincipalId,
    action: &Action,
    target: &Target,
) -> Result<Option<RecordId>, ()> {
    if p == view.owner {
        return Ok(None);
    }
    view.grants
        .values()
        .find(|g| {
            !view.local.contains(&g.id)
                && matches(view, &g.subject, Caller::Principal(view.principal(p)))
                && g.actions.contains(action)
                && g.target.covers_target(target)
        })
        .map(|g| Some(g.id))
        .ok_or(())
}
