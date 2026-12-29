//! The evaluator (`spec/model.md`, sections 6 to 8 and 12): a view, a context, an ask and a
//! moment give an answer. Pure: it reads no clock and keeps no count; the caller gives the time,
//! when the box was last in step with another member, and the counts `rate` and `count` read.
//!
//! The rules it carries out, each in the spec:
//!
//! - **Root authority** lets the owner every action that exists on the kind.
//! - **A grant lets an ask** when its subject matches the caller, its actions hold the action,
//!   its target covers the resource and every condition holds. Conditions are judged in one
//!   order (`spec/model.md`, section 6): what the ask is (`via`, `page`, `methods`, `toward`,
//!   `image`, `replicas`, `body`), then time (`not-before`, `until`, `fresh`), then counts (`count`,
//!   `rate`), so that a refusal for a count is never given for an ask no wait would let.
//! - **Several grants** let it: the answer carries the widest terms (the largest `body`, then
//!   the longest `wait`, an absent one widest), between equals the grant with the lowest record
//!   id; that one grant's `rate` counts the yes.
//! - **None lets it**: if a grant matched but a condition failed, the refusal names the condition
//!   of the grant that came nearest (the latest in that order; between equals the lowest record
//!   id); otherwise `not-granted`.
//! - **A delegated ask** is let only if the caller's own grants, the user's and every delegation
//!   of its chain let it, and it is never answered by the caller's authority alone.
//! - **A request out** (`invoke` on a destination) is given the one secret the context may
//!   `invoke` toward it with a `field`; two are ambiguous, unless the ask names one.

use alloc::borrow::ToOwned as _;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::hook::{
    Answer, Ask, Asked, Code, Fact, Field, Millis, Named, NamedId, Refusal, SecretName, Terms,
    Validity, Which,
};
use crate::line::{self, Line};
use crate::model::{
    Action, Caller, Conditions, Context, Delegation, Grant, GrantTerms, Kind, PrincipalKind,
    RecordId, Resource, ResourceId, Scoping, Subject, SystemKind, hex16, plain,
};
use crate::opened::Opener;
use crate::view::View;

/// The counts the conditions `rate` and `count` read, kept by the caller.
pub(crate) trait Tally {
    /// How many yeses were counted under `grant` at or after `since`, and the oldest of them.
    fn yeses(&self, grant: RecordId, since: Millis) -> (u32, Option<Millis>);
    /// How many resources of `resource`'s kind are in its scope, `resource` included.
    fn count(&self, resource: &Resource) -> u32;
}

/// The moment an ask is answered at.
pub(crate) struct Moment<'t> {
    /// The box's clock.
    pub(crate) now: Millis,
    /// When the box was last in step with another member, if ever.
    pub(crate) in_step: Option<Millis>,
    /// The counts.
    pub(crate) tally: &'t dyn Tally,
}

/// How long a yes for something that lasts ([`Fact::Lasts`]) stands at most, before the point asks
/// again. Provisional: rung W3 fixes it (`spec/hook.md`, "A yes carried out over time").
pub(crate) const LASTS_MS: Millis = 10_000;

/// What let a yes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum By {
    Root,
    Grant {
        id: RecordId,
        local: bool,
        terms: GrantTerms,
    },
}

/// Why no grant let it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Miss {
    code: Code,
    retry_ms: Option<u64>,
    /// Who opens the page that was asked for, if that is what is missing.
    opener: Option<Opener>,
}

impl Miss {
    fn not_granted() -> Miss {
        Miss {
            code: Code::NotGranted,
            retry_ms: None,
            opener: None,
        }
    }
}

/// A yes of one principal (or of the delegated three), and the grants whose `rate` it counts.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Yes {
    by: By,
    terms: GrantTerms,
    counted: Vec<RecordId>,
    /// The earliest end of a record it rests on.
    ends: Option<Millis>,
}

/// An end in seconds, as a record states it, in milliseconds.
fn end(until: Option<u64>) -> Option<Millis> {
    until.map(|s| s.saturating_mul(1_000))
}

/// The earlier of two ends, none being later than any.
fn earlier(a: Option<Millis>, b: Option<Millis>) -> Option<Millis> {
    a.into_iter().chain(b).min()
}

/// The ranks of the conditions in the order they are judged.
fn rank(which: Which) -> u8 {
    match which {
        Which::Via => 0,
        Which::Page => 1,
        Which::Opened => 2,
        Which::Methods => 3,
        Which::Toward => 4,
        Which::Image => 5,
        Which::Replicas => 6,
        Which::Body => 7,
        Which::NotBefore => 8,
        Which::Until => 9,
        Which::Fresh => 10,
        Which::Count => 11,
        Which::Rate => 12,
        // Judged before any grant is.
        Which::Address => 13,
        Which::Ceiling => 14,
    }
}

/// A resource the core can judge, or why the point's name names none.
pub(crate) enum Resolved {
    One(Resource),
    Nothing,
    /// The things a name in conflict names, each as a resource the caller may or may not
    /// `discover`.
    Ambiguous(Vec<Resource>),
}

/// The things of `kind` in `scope` under `ids`.
fn things(scope: Option<crate::model::ScopeId>, kind: Kind, ids: &[[u8; 32]]) -> Vec<Resource> {
    ids.iter()
        .map(|id| Resource {
            scope,
            kind: kind.clone(),
            id: ResourceId::Bytes(*id),
            sub: None,
        })
        .collect()
}

/// The resource a point named, resolved in the view (`spec/model.md`, section 3): a scope by
/// its name, an app's kind by its service's name in that scope, a stated thing's name to its id;
/// a name the view does not hold stays a name (a named thing, or one stated by no record yet).
pub(crate) fn resolve(view: &View, named: &Named<'_>) -> Resolved {
    let lookup = |kind: &str, scope, name: &str| {
        view.names
            .get(&(kind.to_owned(), scope, name.to_owned()))
            .cloned()
    };
    let scope = match named.scope {
        None => None,
        Some(name) => match lookup("scope", None, name).as_deref() {
            Some([id]) => Some(crate::model::ScopeId(*id)),
            Some(ids) if ids.len() > 1 => {
                return Resolved::Ambiguous(things(None, Kind::System(SystemKind::Scope), ids));
            }
            _ => return Resolved::Nothing,
        },
    };
    let kind = match SystemKind::from_word(named.kind) {
        Some(k) => Kind::System(k),
        None => {
            let Some((service, word)) = named.kind.split_once('.') else {
                return Resolved::Nothing;
            };
            if !crate::model::is_word(word) {
                return Resolved::Nothing;
            }
            match lookup("service", scope, service).as_deref() {
                Some([id]) => Kind::App {
                    service: crate::model::PrincipalId(*id),
                    word: word.to_owned(),
                },
                Some(ids) if ids.len() > 1 => {
                    let service = Kind::System(SystemKind::Service);
                    return Resolved::Ambiguous(things(scope, service, ids));
                }
                _ => return Resolved::Nothing,
            }
        }
    };
    let placed = match kind.scoping() {
        Scoping::None => scope.is_none(),
        Scoping::One => scope.is_some(),
        Scoping::System => scope == Some(view.system),
    };
    if !placed {
        return Resolved::Nothing;
    }
    let id = match (named.id, &kind) {
        (NamedId::Bytes(b), _) => ResourceId::Bytes(b),
        (NamedId::Text(t), Kind::System(k)) => match lookup(k.word(), scope, t).as_deref() {
            Some([id]) => ResourceId::Bytes(*id),
            Some(ids) if ids.len() > 1 => {
                return Resolved::Ambiguous(things(scope, kind.clone(), ids));
            }
            _ => ResourceId::Text(t.to_owned()),
        },
        (NamedId::Text(t), Kind::App { .. }) => ResourceId::Text(t.to_owned()),
    };
    if matches!(kind, Kind::System(SystemKind::Mesh)) && id != ResourceId::Bytes(view.mesh.0) {
        return Resolved::Nothing;
    }
    let sub = named.subresource.filter(|s| !s.is_empty());
    // A destination's paths are read by a server outside: only a plain one is asked.
    if matches!(kind, Kind::System(SystemKind::Destination)) && sub.is_some_and(|s| !plain(s)) {
        return Resolved::Nothing;
    }
    Resolved::One(Resource {
        scope,
        kind,
        id,
        sub: sub.map(str::to_owned),
    })
}

/// Whether `subject` matches `caller`.
pub(crate) fn matches(view: &View, subject: &Subject, caller: Caller) -> bool {
    let Caller::Principal(p) = caller else {
        return *subject == Subject::Anyone;
    };
    let ours = p.mesh == view.mesh;
    match subject {
        Subject::Anyone => true,
        Subject::Authenticated => ours,
        Subject::Members => ours && view.members.contains(&p.id),
        Subject::Principal(q) => *q == p,
        Subject::Group(g) => view.groups.get(g).is_some_and(|m| m.contains(&p)),
        Subject::ServicesOf(scope) => {
            ours && view
                .principals
                .get(&p.id)
                .is_some_and(|e| e.kind == PrincipalKind::Service && e.scope == Some(*scope))
        }
    }
}

/// The destination the request goes to: the one given, or the ask's fact, in `scope`.
fn destination(facts: &[Fact<'_>], scope: Option<crate::model::ScopeId>) -> Option<Resource> {
    facts.iter().find_map(|f| match *f {
        Fact::Destination {
            scheme,
            host,
            port,
            path,
        } => {
            let sub = path.strip_prefix('/').unwrap_or(path);
            Some(Resource {
                scope,
                kind: Kind::System(SystemKind::Destination),
                id: ResourceId::Text(format!("{scheme}:{host}:{port}")),
                sub: (!sub.is_empty()).then(|| sub.to_owned()),
            })
        }
        _ => None,
    })
}

/// What a grant or a delegation is judged by.
struct Judged<'a> {
    id: RecordId,
    conditions: &'a Conditions,
    terms: &'a GrantTerms,
}

/// The first condition of `j` that does not hold, in the order they are judged.
fn first_failing(
    j: &Judged<'_>,
    resource: &Resource,
    facts: &[Fact<'_>],
    toward: Option<&Resource>,
    at: &Moment<'_>,
) -> Option<Miss> {
    let c = j.conditions;
    let fail = |which| {
        Some(Miss {
            code: Code::Condition(which),
            retry_ms: None,
            opener: None,
        })
    };
    if let Some(via) = &c.via {
        let ok = facts
            .iter()
            .any(|f| matches!(f, Fact::Via(v) if via.contains(v)));
        if !ok {
            return fail(Which::Via);
        }
    }
    if !crate::page::holds(facts) {
        return fail(Which::Page);
    }
    if let Some(opens) = &c.opened
        && crate::opened::opened(&opens.key, facts, at.now).is_none()
    {
        let miss = fail(Which::Opened);
        return miss.map(|miss| Miss {
            opener: Some(opens.by),
            ..miss
        });
    }
    if let Some(methods) = &c.methods {
        let ok = facts
            .iter()
            .any(|f| matches!(f, Fact::Method(m) if methods.contains(*m)));
        if !ok {
            return fail(Which::Methods);
        }
    }
    if let Some(target) = &c.toward {
        let dest = toward
            .cloned()
            .or_else(|| destination(facts, resource.scope));
        if !dest.is_some_and(|d| target.covers(&d)) {
            return fail(Which::Toward);
        }
    }
    let deployment = facts.iter().find_map(|f| match *f {
        Fact::Deployment { image, replicas } => Some((image, replicas)),
        _ => None,
    });
    if let Some(images) = &c.image {
        let image = deployment.map(|(i, _)| i).or_else(|| {
            facts.iter().find_map(|f| match *f {
                Fact::Image { hash, .. } => Some(hash),
                _ => None,
            })
        });
        if !image.is_some_and(|i| images.contains(&i)) {
            return fail(Which::Image);
        }
    }
    if let Some(most) = c.replicas
        && !deployment.is_some_and(|(_, r)| r <= most)
    {
        return fail(Which::Replicas);
    }
    if let Some(most) = j.terms.body {
        let length = facts.iter().find_map(|f| match *f {
            Fact::BodyLength(n) => Some(n),
            _ => None,
        });
        if length.is_some_and(|n| n > most) {
            return fail(Which::Body);
        }
    }
    if let Some(nbf) = c.not_before
        && at.now < nbf.saturating_mul(1_000)
    {
        return fail(Which::NotBefore);
    }
    if let Some(exp) = c.until
        && at.now >= exp.saturating_mul(1_000)
    {
        return fail(Which::Until);
    }
    if let Some(bound) = c.fresh
        && !at
            .in_step
            .is_some_and(|t| t >= at.now.saturating_sub(bound))
    {
        return fail(Which::Fresh);
    }
    if let Some(most) = c.count
        && at.tally.count(resource) > most
    {
        return fail(Which::Count);
    }
    if let Some(rate) = c.rate {
        let period = u64::from(rate.period_s).saturating_mul(1_000);
        // Yeses of the last period: at most `period` before now, `now - period` itself not.
        let since = at
            .now
            .checked_sub(period)
            .map_or(0, |s| s.saturating_add(1));
        let (yeses, oldest) = at.tally.yeses(j.id, since);
        if yeses >= rate.n {
            let free = oldest
                .unwrap_or(at.now)
                .saturating_add(period)
                .saturating_sub(at.now)
                .max(1);
            return Some(Miss {
                code: Code::Condition(Which::Rate),
                retry_ms: Some(free),
                opener: None,
            });
        }
    }
    None
}

/// Whether one miss came nearer than another: a condition beats `not-granted`, a later
/// condition an earlier one.
fn nearer(a: &Miss, b: &Miss) -> bool {
    match (a.code, b.code) {
        (Code::Condition(x), Code::Condition(y)) => rank(x) > rank(y),
        (Code::Condition(_), _) => true,
        _ => false,
    }
}

/// How wide a grant's terms are: an absent bound is the widest.
fn width(t: &GrantTerms) -> (u64, u64) {
    (t.body.unwrap_or(u64::MAX), t.wait.unwrap_or(u64::MAX))
}

/// Whether `who`, under its own authority, may do `action` on `resource`.
fn lets(
    view: &View,
    who: Caller,
    action: &Action,
    resource: &Resource,
    facts: &[Fact<'_>],
    toward: Option<&Resource>,
    at: &Moment<'_>,
) -> Result<Yes, Miss> {
    if who == Caller::Principal(view.principal(view.owner)) {
        return Ok(Yes {
            by: By::Root,
            terms: GrantTerms::default(),
            counted: Vec::new(),
            ends: None,
        });
    }
    let mut best: Option<&Grant> = None;
    let mut miss = Miss::not_granted();
    for grant in view.grants.values() {
        if !matches(view, &grant.subject, who)
            || !grant.actions.contains(action)
            || !grant.target.covers(resource)
        {
            continue;
        }
        let judged = Judged {
            id: grant.id,
            conditions: &grant.conditions,
            terms: &grant.terms,
        };
        match first_failing(&judged, resource, facts, toward, at) {
            Some(m) => {
                if nearer(&m, &miss) {
                    miss = m;
                }
            }
            None => {
                if best.is_none_or(|b| width(&grant.terms) > width(&b.terms)) {
                    best = Some(grant);
                }
            }
        }
    }
    match best {
        Some(g) => Ok(Yes {
            by: By::Grant {
                id: g.id,
                local: view.local.contains(&g.id),
                terms: g.terms.clone(),
            },
            terms: g.terms.clone(),
            counted: g.conditions.rate.map(|_| vec![g.id]).unwrap_or_default(),
            ends: end(g.conditions.until),
        }),
        None => Err(miss),
    }
}

/// The narrower of two terms, bound by bound.
fn narrowest(a: &GrantTerms, b: &GrantTerms) -> GrantTerms {
    let min = |x: Option<u64>, y: Option<u64>| match (x, y) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, None) => x,
        (None, y) => y,
    };
    GrantTerms {
        field: a.field.clone().or_else(|| b.field.clone()),
        wait: min(a.wait, b.wait),
        body: min(a.body, b.body),
    }
}

/// Which part of a delegated ask did not let it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Caller,
    User,
    Delegation,
}

/// The chain of delegations `ctx` is under, nearest the caller first, if every link is effective
/// and joined: the first's audience the caller, each one's issuer the audience of the one it is
/// under, the last's issuer the user.
fn chain<'v>(view: &'v View, ctx: &Context) -> Option<Vec<&'v Delegation>> {
    let (Caller::Principal(caller), Some(user), Some(first)) =
        (ctx.caller, ctx.on_behalf_of, ctx.delegation)
    else {
        return None;
    };
    let mut links = Vec::new();
    let mut seen = BTreeSet::new();
    let mut audience = caller;
    let mut next = Some(first);
    while let Some(id) = next {
        if !seen.insert(id) {
            return None;
        }
        let d = view.delegations.get(&id)?;
        if d.audience != audience {
            return None;
        }
        links.push(d);
        audience = d.issuer;
        next = d.under;
    }
    // The chain ends at the user it is for: a user of this mesh, or a principal of another.
    let a_user = user.mesh != view.mesh
        || view
            .principals
            .get(&user.id)
            .is_some_and(|e| e.kind == PrincipalKind::User);
    (audience == user && a_user).then_some(links)
}

/// Whether the context lets `action` on `resource`: the caller alone, or the delegated three.
fn decide(
    view: &View,
    ctx: &Context,
    action: &Action,
    resource: &Resource,
    facts: &[Fact<'_>],
    toward: Option<&Resource>,
    at: &Moment<'_>,
) -> Result<Yes, (Part, Miss)> {
    if ctx.on_behalf_of.is_none() && ctx.delegation.is_none() {
        return lets(view, ctx.caller, action, resource, facts, toward, at)
            .map_err(|m| (Part::Caller, m));
    }
    let Some(links) = chain(view, ctx) else {
        return Err((Part::Delegation, Miss::not_granted()));
    };
    let own = lets(view, ctx.caller, action, resource, facts, toward, at)
        .map_err(|m| (Part::Caller, m))?;
    let user = ctx
        .on_behalf_of
        .ok_or((Part::Delegation, Miss::not_granted()))?;
    let theirs = lets(
        view,
        Caller::Principal(user),
        action,
        resource,
        facts,
        toward,
        at,
    )
    .map_err(|m| (Part::User, m))?;
    let mut terms = narrowest(&own.terms, &theirs.terms);
    let mut counted = own.counted;
    counted.extend(theirs.counted);
    let mut ends = earlier(own.ends, theirs.ends);
    for d in links {
        if !d.actions.contains(action) || !d.target.covers(resource) {
            return Err((Part::Delegation, Miss::not_granted()));
        }
        let mut conditions = d.conditions.clone();
        conditions.until = Some(conditions.until.map_or(d.until, |u| u.min(d.until)));
        let judged = Judged {
            id: d.id,
            conditions: &conditions,
            terms: &d.terms,
        };
        if let Some(m) = first_failing(&judged, resource, facts, toward, at) {
            return Err((Part::Delegation, m));
        }
        ends = earlier(ends, end(conditions.until));
        terms = narrowest(&terms, &d.terms);
        if d.conditions.rate.is_some() {
            counted.push(d.id);
        }
    }
    Ok(Yes {
        by: own.by,
        terms,
        counted,
        ends,
    })
}

/// A secret the context may put on a request toward `dest`.
struct Usable {
    name: String,
    lease: bool,
    field: String,
    counted: Vec<RecordId>,
    ends: Option<Millis>,
}

/// The secrets the context may `invoke` toward `dest` with a `field`; only `named`, if the ask
/// names one.
fn secrets(
    view: &View,
    ctx: &Context,
    dest: &Resource,
    facts: &[Fact<'_>],
    at: &Moment<'_>,
) -> Vec<Usable> {
    let named = facts.iter().find_map(|f| match *f {
        Fact::Secret(name) => Some(name),
        _ => None,
    });
    let mut usable = Vec::new();
    for ((scope, id), entry) in &view.secrets {
        if named.is_some_and(|n| n != entry.name) {
            continue;
        }
        let secret = Resource {
            scope: Some(*scope),
            kind: Kind::System(SystemKind::Secret),
            id: id.clone(),
            sub: None,
        };
        if let Ok(yes) = decide(view, ctx, &Action::Invoke, &secret, facts, Some(dest), at)
            && let Some(field) = yes.terms.field
        {
            usable.push(Usable {
                name: entry.name.clone(),
                lease: entry.lease,
                field,
                counted: yes.counted,
                ends: yes.ends,
            });
        }
    }
    usable
}

/// The answer to `ask`, from the context the core made for it.
pub(crate) fn evaluate(view: &View, ctx: &Context, ask: &Ask<'_>, at: &Moment<'_>) -> Answer {
    let reference = line::reference(&ask.resource);
    let who = line::caller(view, ctx.caller);
    let refuse = |code: Code, missing: &str, words: String, retry_ms: Option<u64>| {
        let retry_after = retry_ms.map(|ms| u32::try_from(ms.div_ceil(1_000)).unwrap_or(u32::MAX));
        respond(
            view,
            ctx,
            ask,
            Err(Refusal {
                code,
                words,
                missing: missing.to_owned(),
                retry_after,
            }),
        )
    };
    let Some(action) = Action::parse(ask.action) else {
        let words = format!("{} is not an action", line::escape(ask.action));
        return refuse(Code::NoSuchAction, "action", words, None);
    };
    let resource = match resolve(view, &ask.resource) {
        Resolved::One(r) => r,
        Resolved::Ambiguous(things) => {
            // A name in conflict is said to be one only to a caller that may discover every
            // thing it names; to any other it is a name that names nothing it may see.
            let seen = things
                .iter()
                .all(|t| decide(view, ctx, &Action::Discover, t, ask.facts, None, at).is_ok());
            if !seen {
                let words = format!(
                    "{who} may not {} {}: no grant lets it",
                    ask.action,
                    line::escape(&reference)
                );
                return refuse(Code::NotGranted, "grant", words, None);
            }
            let ids: Vec<String> = things
                .iter()
                .map(|t| match &t.id {
                    ResourceId::Bytes(b) => hex16(b),
                    ResourceId::Text(t) => line::escape(t),
                })
                .collect();
            let words = format!(
                "{} names more than one thing ({}): name it by its id",
                line::escape(&reference),
                ids.join(", ")
            );
            return refuse(Code::Ambiguous, "one-name", words, None);
        }
        Resolved::Nothing => {
            let words = format!(
                "{who} may not {} {}: no grant lets it",
                ask.action,
                line::escape(&reference)
            );
            return refuse(Code::NotGranted, "grant", words, None);
        }
    };
    if !resource.kind.has(&action) {
        let words = format!(
            "{} is not an action on {}",
            ask.action,
            line::escape(&reference)
        );
        return refuse(Code::NoSuchAction, "action", words, None);
    }
    // The Internet is public addresses, for whoever asks.
    if resource.kind == Kind::System(SystemKind::Internet)
        && let ResourceId::Text(id) = &resource.id
        && let Some(what) = crate::internet::shut(id, ask.facts)
    {
        let words = format!(
            "{who} may not {} {}: the Internet is public addresses, and this is {what}",
            ask.action,
            line::escape(&reference)
        );
        let code = Code::Condition(Which::Address);
        return refuse(code, code.missing(), words, None);
    }
    let asking = ask.facts.iter().find_map(|f| match *f {
        Fact::Asking(outcome) => Some(outcome),
        _ => None,
    });
    let mut yes = match decide(view, ctx, &action, &resource, ask.facts, None, at) {
        Ok(yes) => yes,
        Err((part, miss)) => {
            let (code, missing) = match (asking, part, miss.code) {
                (Some(outcome), _, Code::NotGranted) => {
                    (Code::Asked(outcome), Code::Asked(outcome).missing())
                }
                (_, Part::User, Code::NotGranted) => (Code::NotGranted, "for-grant"),
                (_, Part::Delegation, Code::NotGranted) => (Code::NotGranted, "delegation"),
                (_, _, code) => (code, code.missing()),
            };
            let words = refusal_words(view, ctx, ask.action, &reference, code, part, &miss);
            return refuse(code, missing, words, miss.retry_ms);
        }
    };
    let mut terms = Terms {
        wait: yes.terms.wait,
        body: yes.terms.body,
        ..Terms::default()
    };
    if action == Action::Invoke && resource.kind == Kind::System(SystemKind::Destination) {
        let mut usable = secrets(view, ctx, &resource, ask.facts, at);
        let named = ask.facts.iter().any(|f| matches!(f, Fact::Secret(_)));
        if usable.len() > 1 {
            let names: Vec<String> = usable.iter().map(|u| line::escape(&u.name)).collect();
            let words = format!(
                "{who} may put more than one secret on a request to {} ({}): name the one it means",
                line::escape(&reference),
                names.join(", ")
            );
            return refuse(Code::Ambiguous, "one-name", words, None);
        }
        if named && usable.is_empty() {
            let words = format!(
                "{who} may not use the secret it named toward {}",
                line::escape(&reference)
            );
            return refuse(Code::NotGranted, "grant", words, None);
        }
        if let Some(u) = usable.pop() {
            let put = (SecretName(u.name), Field(u.field.clone()));
            if u.lease {
                terms.lease = Some(put);
            } else {
                terms.secret = Some(put);
            }
            terms.drop = vec![Field(u.field)];
            yes.ends = earlier(yes.ends, u.ends);
            yes.counted.extend(u.counted);
        }
    }
    let lasts = ask.facts.iter().any(|f| matches!(f, Fact::Lasts));
    let until = earlier(yes.ends, Some(at.now.saturating_add(LASTS_MS)));
    let mut answer = respond(view, ctx, ask, Ok((yes, terms)));
    if let Some(until) = until.filter(|_| lasts) {
        answer.valid = Validity::Until(until);
    }
    answer
}

/// The core's sentence for a refusal.
fn refusal_words(
    view: &View,
    ctx: &Context,
    action: &str,
    reference: &str,
    code: Code,
    part: Part,
    miss: &Miss,
) -> String {
    if let Some(opener) = miss.opener {
        return opener.words().to_owned();
    }
    let who = line::caller(view, ctx.caller);
    let what = format!("{who} may not {action} {}", line::escape(reference));
    let user = ctx
        .on_behalf_of
        .map(|u| line::principal(view, u))
        .unwrap_or_default();
    match (part, code) {
        (Part::Delegation, Code::NotGranted) => {
            format!("{what} for {user}: no delegation of {user}'s lets it")
        }
        (Part::User, Code::NotGranted) => format!("{what} for {user}: {user} may not"),
        (_, Code::NotGranted) => format!("{what}: no grant lets it; the owner may grant it"),
        (_, Code::Asked(_)) => format!("{what}: it was asked, and not given"),
        (_, Code::Condition(which)) => {
            let why = match which {
                Which::Via => "not through this listener",
                Which::Page => "not for a page of another site",
                Which::Opened => "not opened from Bramble",
                Which::Methods => "not with this method",
                Which::Toward => "not toward this destination",
                Which::Image => "not with this image",
                Which::Replicas => "not with this many replicas",
                Which::Body => "not with a body this large",
                Which::NotBefore => "not yet: the grant has not begun",
                Which::Until => "the grant has ended",
                Which::Fresh => {
                    "this box could not check the grant: not in step with another member recently enough"
                }
                Which::Count => "there would be more of them than the grant lets",
                Which::Rate => "more often than the grant lets",
                Which::Address => "not a public address",
                Which::Ceiling => "the host does not let this box have it",
            };
            let part = match part {
                Part::Caller => String::new(),
                Part::User => format!(" for {user}, by {user}'s grant"),
                Part::Delegation => format!(" for {user}, by the delegation"),
            };
            match miss.retry_ms {
                Some(ms) => format!("{what}{part}: {why}; try again in {} s", ms.div_ceil(1_000)),
                None => format!("{what}{part}: {why}"),
            }
        }
        (_, _) => what,
    }
}

/// The answer, with its line.
fn respond(
    view: &View,
    ctx: &Context,
    ask: &Ask<'_>,
    outcome: Result<(Yes, Terms), Refusal>,
) -> Answer {
    let who = line::caller(view, ctx.caller);
    let user = ctx.on_behalf_of.map(|u| line::principal(view, u));
    let under = ctx.delegation.map(|d| hex16(&d.0));
    let reference = line::reference(&ask.resource);
    let root_or_local = matches!(
        &outcome,
        Ok((
            Yes {
                by: By::Root | By::Grant { local: true, .. },
                ..
            },
            _
        ))
    );
    let (by, counted, terms, refusal) = match outcome {
        Ok((yes, terms)) => {
            let by = match &yes.by {
                By::Root => String::from("root"),
                By::Grant { local: true, .. } => String::from("local"),
                By::Grant { id, .. } => hex16(&id.0),
            };
            (Some(by), yes.counted, terms, None)
        }
        Err(refusal) => (None, Vec::new(), Terms::default(), Some(refusal)),
    };
    let text = Line {
        yes: refusal.is_none(),
        point: ask.point,
        principal: &who,
        instance: ctx.instance.as_deref(),
        on_behalf_of: user.as_deref(),
        under: under.as_deref(),
        action: ask.action,
        reference: &reference,
        by: by.as_deref(),
        refused: refusal
            .as_ref()
            .map(|r| (r.code.word(), r.missing.as_str())),
    }
    .text();
    Answer {
        terms,
        principal: match (&refusal, ctx.caller) {
            (None, Caller::Principal(p)) => Some(line::shown(view, p)),
            _ => None,
        },
        refusal,
        line: Some(text),
        valid: Validity::Once,
        action: ask.action.to_owned(),
        asked: Asked::of(&ask.resource),
        counted,
        root_or_local,
        handed: None,
        entry: None,
    }
}

/// A no the core gives before any grant is read: for a credential it did not take, or a memory
/// that is full.
pub(crate) fn refused(
    view: &View,
    ctx: &Context,
    ask: &Ask<'_>,
    code: Code,
    words: String,
    retry_after: Option<u32>,
) -> Answer {
    respond(
        view,
        ctx,
        ask,
        Err(Refusal {
            code,
            words,
            missing: code.missing().to_owned(),
            retry_after,
        }),
    )
}

/// How long a box that is incomplete asks a client to wait (`spec/hook.md`, section 4).
pub(crate) const INCOMPLETE_RETRY_S: u32 = 30;

/// The answer of a box that is incomplete (`spec/records.md`, section 5): a yes by root
/// authority or a local grant stands; every other answer is `incomplete`.
pub(crate) fn incomplete(
    view: &View,
    ctx: &Context,
    ask: &Ask<'_>,
    answer: Answer,
    why: &str,
) -> Answer {
    if answer.root_or_local {
        return answer;
    }
    respond(
        view,
        ctx,
        ask,
        Err(Refusal {
            code: Code::Incomplete,
            words: format!(
                "this box lacks records it was given ({why}), and answers only the owner until it holds them"
            ),
            missing: String::from("records"),
            retry_after: Some(INCOMPLETE_RETRY_S),
        }),
    )
}

/// Whether `issuer` could issue `grant` in `view` (`spec/records.md`, section 6, rule 4, a
/// grant): root authority, or one effective grant to the issuer whose actions hold every action
/// of the new one and `grant`, whose target covers the new target, and whose constraints are no
/// wider. Gives what supports it: `None` for root authority, the grant's id otherwise.
pub(crate) fn could_issue(view: &View, grant: &Grant) -> Result<Option<RecordId>, ()> {
    if let Some(kind) = grant.target.kind()
        && grant.actions.iter().any(|a| !kind.has(a))
    {
        return Err(());
    }
    if grant.issuer == view.principal(view.owner) {
        return Ok(None);
    }
    view.grants
        .values()
        .find(|s| {
            !view.local.contains(&s.id)
                && matches(view, &s.subject, Caller::Principal(grant.issuer))
                && s.actions.contains(&Action::Grant)
                && grant.actions.iter().all(|a| s.actions.contains(a))
                && s.target.covers_target(&grant.target)
                && no_wider(&s.conditions, &s.terms, &grant.conditions, &grant.terms)
        })
        .map(|s| Some(s.id))
        .ok_or(())
}

/// Whether the new constraints (`nc`, `nt`) are no wider than the supporting ones (`sc`, `st`).
pub(crate) fn no_wider(sc: &Conditions, st: &GrantTerms, nc: &Conditions, nt: &GrantTerms) -> bool {
    fn bound<T: Ord + Copy>(s: Option<T>, n: Option<T>, ok: impl Fn(T, T) -> bool) -> bool {
        match (s, n) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(s), Some(n)) => ok(s, n),
        }
    }
    fn subset<T: Ord>(s: &Option<BTreeSet<T>>, n: &Option<BTreeSet<T>>) -> bool {
        match (s, n) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(s), Some(n)) => n.is_subset(s),
        }
    }
    bound(sc.until, nc.until, |s, n| n <= s)
        && bound(sc.not_before, nc.not_before, |s, n| n >= s)
        && bound(sc.fresh, nc.fresh, |s, n| n <= s)
        // No more often: n/period no greater, and the period no shorter.
        && bound(sc.rate, nc.rate, |s, n| {
            u64::from(n.n).saturating_mul(u64::from(s.period_s))
                <= u64::from(s.n).saturating_mul(u64::from(n.period_s))
                && n.period_s >= s.period_s
        })
        && subset(&sc.via, &nc.via)
        && subset(&sc.methods, &nc.methods)
        && subset(&sc.image, &nc.image)
        && match (&sc.toward, &nc.toward) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(s), Some(n)) => s.covers_target(n),
        }
        && bound(sc.replicas, nc.replicas, |s, n| n <= s)
        && bound(sc.count, nc.count, |s, n| n <= s)
        // The same field: a grant without one puts no secret on, so one with one is wider.
        && st.field == nt.field
        && bound(st.wait, nt.wait, |s, n| n <= s)
        && bound(st.body, nt.body, |s, n| n <= s)
}
