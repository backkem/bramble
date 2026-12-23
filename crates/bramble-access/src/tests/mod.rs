//! The access core's tests: readable examples that double as its documentation
//! ([`examples`]), the evaluator's laws (`spec/model.md`, section 12, laws 1 to 6: [`laws`]),
//! today's rules said in the model and compared with the rules they replace ([`today`]); the
//! records' bytes ([`records`]), resolution and law 7 ([`resolution`]), a record's end at an ask
//! ([`ends`]), a call let and taken back ([`calls`]), the core as a type ([`the_core`]), records
//! read back at a start ([`restore`]), an invite and an admission as text ([`texts`]), and the
//! golden vectors of `spec/records.md`, section 9 ([`vectors`]), all on records made by
//! [`fixture`].

extern crate std;

mod adapters;
mod calls;
mod ends;
mod examples;
mod fixture;
mod laws;
mod once;
mod records;
mod resolution;
mod restore;
mod sealed;
mod texts;
mod the_core;
mod today;
mod vectors;
mod who_vectors;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use sha2::{Digest as _, Sha256};

use crate::eval::{Moment, Tally, evaluate};
use crate::hook::{Answer, Ask, Fact, Millis, Named, NamedId, Point};
use crate::model::{
    Action, Caller, Conditions, Context, Grant, GrantTerms, MeshId, PrincipalId, RecordId,
    Resource, Target,
};
use crate::view::View;

/// The mesh every test's view is of.
pub(super) const MESH: MeshId = MeshId([0x6d; 32]);

/// Another mesh, whose principals are foreign.
pub(super) const ELSEWHERE: MeshId = MeshId([0xe1; 32]);

/// 1 January 2027, 00:00:00 UTC.
pub(super) const NOW: Millis = 1_798_761_600_000;

/// 32 bytes made from a tag: a test's ids.
pub(super) fn id(tag: &str) -> [u8; 32] {
    Sha256::digest(tag.as_bytes()).into()
}

pub(super) fn pid(tag: &str) -> PrincipalId {
    PrincipalId(id(tag))
}

pub(super) fn rid(tag: &str) -> RecordId {
    RecordId(id(tag))
}

/// The counts a box keeps: the yeses under each grant, and how many of a kind there are.
#[derive(Clone, Debug, Default)]
pub(super) struct Counts {
    pub(super) yeses: BTreeMap<RecordId, Vec<Millis>>,
    pub(super) existing: u32,
}

impl Tally for Counts {
    fn yeses(&self, grant: RecordId, since: Millis) -> (u32, Option<Millis>) {
        let times: Vec<Millis> = self
            .yeses
            .get(&grant)
            .map(|t| t.iter().copied().filter(|&t| t >= since).collect())
            .unwrap_or_default();
        (
            u32::try_from(times.len()).unwrap_or(u32::MAX),
            times.iter().copied().min(),
        )
    }

    fn count(&self, _: &Resource) -> u32 {
        self.existing
    }
}

impl Counts {
    /// Counts a yes at `now` under every grant it counts against.
    pub(super) fn record(&mut self, answer: &Answer, now: Millis) {
        if answer.allowed() {
            for g in &answer.counted {
                self.yeses.entry(*g).or_default().push(now);
            }
        }
    }
}

/// A resource as a point names it.
pub(super) fn named<'a>(
    scope: Option<&'a str>,
    kind: &'a str,
    name: &'a str,
    sub: Option<&'a str>,
) -> Named<'a> {
    Named {
        scope,
        kind,
        id: NamedId::Text(name),
        subresource: sub,
    }
}

/// An ask with no evidence.
pub(super) fn ask<'a>(
    point: Point,
    action: &'a str,
    resource: Named<'a>,
    facts: &'a [Fact<'a>],
) -> Ask<'a> {
    Ask {
        point,
        evidence: &[],
        handed: None,
        action,
        resource,
        facts,
    }
}

/// The answer to `ask` for `ctx` at `now`, with `counts`.
pub(super) fn judge_with(
    view: &View,
    ctx: &Context,
    ask: &Ask<'_>,
    now: Millis,
    counts: &dyn Tally,
) -> Answer {
    let at = Moment {
        now,
        in_step: Some(now),
        tally: counts,
    };
    evaluate(view, ctx, ask, &at)
}

/// The answer to `ask` for `caller` acting under its own authority, at [`NOW`], no counts.
pub(super) fn judge(view: &View, caller: Caller, ask: &Ask<'_>) -> Answer {
    judge_with(view, &Context::of(caller), ask, NOW, &Counts::default())
}

/// A grant from the owner, with no constraints.
pub(super) fn grant(
    view: &View,
    tag: &str,
    subject: crate::model::Subject,
    actions: &[Action],
    target: Target,
) -> Grant {
    Grant {
        id: rid(tag),
        subject,
        actions: actions.iter().cloned().collect::<BTreeSet<_>>(),
        target,
        issuer: view.principal(view.owner),
        conditions: Conditions::default(),
        terms: GrantTerms::default(),
    }
}

/// The view with standing grants G1 to G7 taken back: root authority and nothing else.
pub(super) fn bare(mesh: MeshId) -> View {
    let mut view = View::rooted(mesh);
    for n in 1..=7 {
        view.take_back(crate::view::standing_id(mesh, n));
    }
    view
}

/// The resource a point's name resolves to in `view` (a test's names always resolve).
pub(super) fn resource(view: &View, n: &Named<'_>) -> Resource {
    match crate::eval::resolve(view, n) {
        crate::eval::Resolved::One(r) => r,
        _ => panic!("{n:?} names no one resource"),
    }
}

/// The refusal's code word and missing, or `yes`.
pub(super) fn verdict(a: &Answer) -> String {
    match a.refusal() {
        None => String::from("yes"),
        Some(r) => alloc::format!("{} {}", r.code().word(), r.missing()),
    }
}
