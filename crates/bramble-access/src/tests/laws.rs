//! The evaluator's laws (`spec/model.md`, section 12), over views and asks drawn at random from a
//! small world: two users, three services in two scopes, a node, a group, a foreign principal,
//! two secrets, and resources of most kinds, with and without subresources.
//!
//! 1. No record, no. 2. Local. 3. Monotone (both halves). 4. No more than its issuer.
//! 5. The intersection. 6. Deterministic, and the same on 32-bit wasm (a pinned digest).
//!
//! Law 7 (seen stays, unseen falls) is resolution's, and comes with it.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use proptest::prelude::*;
use sha2::{Digest as _, Sha256};

use super::*;
use crate::eval::{could_issue, matches};
use crate::hook::{Code, Fact, Point, Via};
use crate::model::{
    Delegation, Kind, PrincipalRef, Rate, ResourceId, ScopeId, Scoping, Subject, SystemKind,
};

const NODE_KEY: [u8; 32] = [1; 32];
const IMAGE: [u8; 32] = [0x1a; 32];

/// The world every law draws from.
fn world(secrets: bool) -> View {
    let mut v = View::rooted(MESH);
    v.scope(ScopeId(id("scope alt")), "alt");
    v.user(pid("alice"), "alice");
    v.user(pid("bob"), "bob");
    v.service(pid("pages"), v.default, "pages");
    v.service(pid("photos"), ScopeId(id("scope alt")), "photos");
    v.service(pid("agent"), v.default, "agent");
    v.member(&NODE_KEY, rid("membership"), "box-0");
    let (alice, pages) = (v.principal(pid("alice")), v.principal(pid("pages")));
    v.group(id("group fam"), "fam", &[alice, pages]);
    if secrets {
        v.secret(v.default, ResourceId::Text(String::from("k0")), "k0", false);
        v.secret(v.default, ResourceId::Text(String::from("k1")), "k1", true);
    }
    v
}

fn foreign() -> PrincipalRef {
    PrincipalRef {
        mesh: ELSEWHERE,
        id: pid("friend"),
    }
}

/// The callers: the owner, alice, bob, pages, photos, agent, the node, a foreign one, anyone.
fn caller(v: &View, i: usize) -> Caller {
    let p = |tag| Caller::Principal(v.principal(pid(tag)));
    match i % 9 {
        0 => Caller::Principal(v.principal(v.owner)),
        1 => p("alice"),
        2 => p("bob"),
        3 => p("pages"),
        4 => p("photos"),
        5 => p("agent"),
        6 => Caller::Principal(v.principal(crate::view::node_id(MESH, &NODE_KEY))),
        7 => Caller::Principal(foreign()),
        _ => Caller::Anyone,
    }
}

/// The resources, as a point names them.
fn resources() -> Vec<Named<'static>> {
    let node = crate::view::node_id(MESH, &NODE_KEY).0;
    let n = |scope, kind, name, sub| named(scope, kind, name, sub);
    alloc::vec![
        n(Some("default"), "bucket", "b0", None),
        n(Some("default"), "bucket", "b0", Some("a/b")),
        n(Some("default"), "bucket", "b0", Some("a/")),
        n(Some("alt"), "bucket", "b1", None),
        n(Some("default"), "service", "pages", None),
        n(Some("alt"), "service", "photos", None),
        n(
            Some("default"),
            "destination",
            "https:x.example:443",
            Some("v1/m")
        ),
        n(Some("default"), "destination", "https:x.example:443", None),
        n(Some("default"), "secret", "k0", None),
        n(Some("default"), "secret", "k1", None),
        Named {
            scope: None,
            kind: "mesh",
            id: NamedId::Bytes(MESH.0),
            subresource: None
        },
        Named {
            scope: Some("system"),
            kind: "node",
            id: NamedId::Bytes(node),
            subresource: None
        },
        n(Some("default"), "deployment", "d0", None),
        n(Some("default"), "pages.note", "n1", None),
        Named {
            scope: Some("default"),
            kind: "image",
            id: NamedId::Bytes(IMAGE),
            subresource: None
        },
        n(None, "user", "alice", None),
    ]
}

const ACTIONS: [&str; 9] = [
    "discover", "connect", "invoke", "read", "write", "delete", "manage", "grant", "pin",
];

fn subject(v: &View, i: usize) -> Subject {
    let p = |tag| Subject::Principal(v.principal(pid(tag)));
    match i % 12 {
        0 => p("alice"),
        1 => p("bob"),
        2 => p("pages"),
        3 => p("photos"),
        4 => p("agent"),
        5 => Subject::Group(id("group fam")),
        6 => Subject::ServicesOf(v.default),
        7 => Subject::ServicesOf(ScopeId(id("scope alt"))),
        8 => Subject::Members,
        9 => Subject::Authenticated,
        10 => Subject::Anyone,
        _ => Subject::Principal(foreign()),
    }
}

fn target(v: &View, (r, shape): (usize, u8)) -> Target {
    let all = resources();
    let named = all.get(r % all.len()).copied().unwrap_or(all[0]);
    let res = resource(v, &named);
    let scoped = res.kind.scoping() != Scoping::None;
    match (shape % 4, res.scope) {
        (0, _) => Target::Resource(res),
        (1, Some(s)) if scoped => Target::KindIn(s, res.kind),
        (2, Some(s)) if scoped => Target::Scope(s),
        _ => Target::Kind(res.kind),
    }
}

fn actions(mask: u16) -> BTreeSet<Action> {
    ACTIONS
        .iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .filter_map(|(_, w)| Action::parse(w))
        .collect()
}

/// Constraints, drawn: each present or not.
#[derive(Clone, Debug)]
struct Drawn {
    via: Option<u8>,
    methods: Option<u8>,
    until: Option<i64>,
    not_before: Option<i64>,
    rate: Option<(u32, u32)>,
    body: Option<u64>,
    wait: Option<u64>,
    field: bool,
    toward: Option<u8>,
    image: Option<bool>,
    replicas: Option<u32>,
    count: Option<u32>,
    fresh: Option<u64>,
}

fn drawn() -> impl Strategy<Value = Drawn> {
    (
        (
            prop::option::weighted(0.3, 1u8..8),
            prop::option::weighted(0.3, 1u8..4),
            prop::option::weighted(0.2, -7_200i64..7_200),
            prop::option::weighted(0.2, -7_200i64..7_200),
            prop::option::weighted(0.2, (1u32..4, 60u32..7_200)),
            prop::option::weighted(0.3, 0u64..200),
            prop::option::weighted(0.3, 1u64..200_000),
        ),
        (
            any::<bool>(),
            prop::option::weighted(0.3, 0u8..3),
            prop::option::weighted(0.2, any::<bool>()),
            prop::option::weighted(0.2, 0u32..4),
            prop::option::weighted(0.2, 0u32..4),
            prop::option::weighted(0.1, 0u64..120_000),
        ),
    )
        .prop_map(
            |(
                (via, methods, until, not_before, rate, body, wait),
                (field, toward, image, replicas, count, fresh),
            )| Drawn {
                via,
                methods,
                until,
                not_before,
                rate,
                body,
                wait,
                field,
                toward,
                image,
                replicas,
                count,
                fresh,
            },
        )
}

fn constrain(v: &View, d: &Drawn) -> (Conditions, GrantTerms) {
    let seconds =
        |off: i64| u64::try_from(i64::try_from(NOW / 1_000).unwrap_or(0) + off).unwrap_or(0);
    let vias = [Via::Lan, Via::Apps, Via::Front];
    let conditions = Conditions {
        until: d.until.map(seconds),
        not_before: d.not_before.map(seconds),
        fresh: d.fresh,
        opened: None,
        rate: d.rate.map(|(n, period_s)| Rate { n, period_s }),
        via: d.via.map(|m| {
            vias.iter()
                .enumerate()
                .filter(|(i, _)| m & (1 << i) != 0)
                .map(|(_, v)| *v)
                .collect()
        }),
        methods: d.methods.map(|m| {
            ["GET", "POST"]
                .iter()
                .enumerate()
                .filter(|(i, _)| m & (1 << i) != 0)
                .map(|(_, s)| String::from(*s))
                .collect()
        }),
        toward: d.toward.map(|t| target(v, (6 + usize::from(t % 2), t / 2))),
        image: d
            .image
            .map(|ours| BTreeSet::from([if ours { IMAGE } else { [0; 32] }])),
        replicas: d.replicas,
        count: d.count,
    };
    let terms = GrantTerms {
        field: d.field.then(|| String::from("x-key")),
        wait: d.wait,
        body: d.body,
    };
    (conditions, terms)
}

/// A grant, drawn: (tag, subject, actions, target, constraints).
type GrantDraw = (u8, usize, u16, (usize, u8), Drawn);

fn grant_draw() -> impl Strategy<Value = GrantDraw> {
    (
        any::<u8>(),
        0usize..12,
        0u16..512,
        (0usize..16, 0u8..4),
        drawn(),
    )
}

fn make_grant(v: &View, (tag, s, mask, t, d): &GrantDraw) -> Grant {
    let (conditions, terms) = constrain(v, d);
    Grant {
        id: rid(&format!("drawn {tag} {s} {mask} {t:?} {d:?}")),
        subject: subject(v, *s),
        actions: actions(*mask),
        target: target(v, *t),
        issuer: v.principal(v.owner),
        conditions,
        terms,
    }
}

/// An ask, drawn: (resource, action, via, method, body, deployment, secret, time offset).
type AskDraw = (
    usize,
    usize,
    Option<u8>,
    Option<bool>,
    Option<u64>,
    Option<(bool, u32)>,
    Option<bool>,
    i64,
);

fn ask_draw() -> impl Strategy<Value = AskDraw> {
    (
        0usize..16,
        0usize..9,
        prop::option::of(0u8..3),
        prop::option::of(any::<bool>()),
        prop::option::of(0u64..300),
        prop::option::weighted(0.3, (any::<bool>(), 0u32..5)),
        prop::option::weighted(0.2, any::<bool>()),
        -7_200_000i64..7_200_000,
    )
}

/// The facts of a drawn ask: the destination stated for a destination.
fn facts(
    named: &Named<'static>,
    (_, _, via, method, body, dep, secret, _): &AskDraw,
) -> Vec<Fact<'static>> {
    let mut f = Vec::new();
    if let Some(v) = via {
        f.push(Fact::Via(
            [Via::Lan, Via::Apps, Via::Front][usize::from(*v % 3)],
        ));
    }
    if let Some(post) = method {
        f.push(Fact::Method(if *post { "POST" } else { "GET" }));
    }
    if let Some(n) = body {
        f.push(Fact::BodyLength(*n));
    }
    if let Some((ours, replicas)) = dep {
        f.push(Fact::Deployment {
            image: if *ours { IMAGE } else { [2; 32] },
            replicas: *replicas,
        });
    }
    if let Some(first) = secret {
        f.push(Fact::Secret(if *first { "k0" } else { "k1" }));
    }
    if named.kind == "destination" {
        f.push(Fact::Destination {
            scheme: "https",
            host: "x.example",
            port: 443,
            path: "/v1/m",
        });
    }
    f
}

/// One history for every grant (yeses at these offsets before now) and `existing` of every
/// kind: the same counts whatever a grant's id.
struct Shared {
    times: Vec<Millis>,
    existing: u32,
}

impl crate::eval::Tally for Shared {
    fn yeses(&self, _: crate::model::RecordId, since: Millis) -> (u32, Option<Millis>) {
        let held: Vec<Millis> = self.times.iter().copied().filter(|&t| t >= since).collect();
        (
            u32::try_from(held.len()).unwrap_or(u32::MAX),
            held.iter().copied().min(),
        )
    }

    fn count(&self, _: &Resource) -> u32 {
        self.existing
    }
}

fn counts(history: &[u32], existing: u32) -> Shared {
    let times = history
        .iter()
        .map(|s| NOW.saturating_sub(u64::from(*s) * 1_000))
        .collect();
    Shared { times, existing }
}

fn now_of(draw: &AskDraw) -> Millis {
    NOW.saturating_add_signed(draw.7)
}

fn answer(v: &View, ctx: &Context, draw: &AskDraw, c: &Shared) -> Answer {
    let all = resources();
    let named = all.get(draw.0 % all.len()).copied().unwrap_or(all[0]);
    let f = facts(&named, draw);
    let a = ask(Point::Store, ACTIONS[draw.1 % ACTIONS.len()], named, &f);
    judge_with(v, ctx, &a, now_of(draw), c)
}

fn delegation(v: &View, mask: u16, t: (usize, u8), until: i64, d: &Drawn) -> Delegation {
    let (conditions, terms) = constrain(v, d);
    Delegation {
        id: rid("d"),
        issuer: v.principal(pid("alice")),
        audience: v.principal(pid("agent")),
        actions: actions(mask),
        target: target(v, t),
        until: u64::try_from(i64::try_from(NOW / 1_000).unwrap_or(0) + until).unwrap_or(0),
        conditions,
        terms,
        under: None,
    }
}

fn delegated(v: &View) -> Context {
    Context {
        caller: Caller::Principal(v.principal(pid("agent"))),
        instance: None,
        on_behalf_of: Some(v.principal(pid("alice"))),
        delegation: Some(rid("d")),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Law 1: with root authority and no other record, every ask but the owner's is refused;
    /// the owner's is let wherever the action exists, but a request out naming a secret.
    #[test]
    fn no_record_no(c in 0usize..9, draw in ask_draw(), history in prop::collection::vec(0u32..7_200, 0..4)) {
        let mut v = bare(MESH);
        let w = world(true);
        v.principals = w.principals.clone();
        v.names = w.names.clone();
        v.members = w.members.clone();
        v.groups = w.groups.clone();
        v.secrets = w.secrets.clone();
        let who = caller(&v, c);
        let a = answer(&v, &Context::of(who), &draw, &counts(&history, 1));
        if who == Caller::Principal(v.principal(v.owner)) {
            let all = resources();
            let r = resource(&v, &all[draw.0 % all.len()]);
            let action = Action::parse(ACTIONS[draw.1 % ACTIONS.len()]);
            let exists = action.as_ref().is_some_and(|x| r.kind.has(x));
            // A request out that names a secret needs a grant's `field` to put it on, and root
            // authority states none (`spec/secrets.md`, section 3): refused.
            let names_secret = draw.6.is_some()
                && action == Some(Action::Invoke)
                && r.kind == Kind::System(SystemKind::Destination);
            prop_assert_eq!(a.allowed(), exists && !names_secret, "{:?}", a);
        } else {
            prop_assert!(!a.allowed(), "{:?}", a);
        }
    }

    /// Law 2: a grant whose subject does not match a principal changes none of its answers.
    #[test]
    fn local(
        grants in prop::collection::vec(grant_draw(), 0..6), extra in grant_draw(),
        c in 0usize..9, draw in ask_draw(), history in prop::collection::vec(0u32..7_200, 0..4),
    ) {
        let mut v = world(true);
        for g in &grants { let g = make_grant(&v, g); v.grant(g); }
        let who = caller(&v, c);
        let g = make_grant(&v, &extra);
        if matches(&v, &g.subject, who) {
            return Ok(());
        }
        let counts = counts(&history, 1);
        let before = answer(&v, &Context::of(who), &draw, &counts);
        v.grant(g);
        let after = answer(&v, &Context::of(who), &draw, &counts);
        prop_assert_eq!(before, after);
    }

    /// Law 3: adding a grant never turns a yes into a no, and so taking one back never turns a no
    /// into a yes, for a caller alone and for a delegated ask; the one exception the spec names
    /// is a second secret toward one destination, which makes an ask that names neither
    /// ambiguous (`spec/model.md`, section 12).
    #[test]
    fn monotone(
        grants in prop::collection::vec(grant_draw(), 0..6), extra in grant_draw(),
        c in 0usize..9, draw in ask_draw(), history in prop::collection::vec(0u32..7_200, 0..4),
        existing in 0u32..5, deleg in prop::option::of((0u16..512, (0usize..16, 0u8..4), -3_600i64..7_200, drawn())),
    ) {
        let mut v = world(true);
        for g in &grants { let g = make_grant(&v, g); v.grant(g); }
        let ctx = match &deleg {
            Some((mask, t, until, d)) => {
                let d = delegation(&v, *mask, *t, *until, d);
                v.delegation(d);
                delegated(&v)
            }
            None => Context::of(caller(&v, c)),
        };
        let counts = counts(&history, existing);
        let without = answer(&v, &ctx, &draw, &counts);
        let g = make_grant(&v, &extra);
        v.grant(g);
        let with = answer(&v, &ctx, &draw, &counts);
        let ambiguous = with.refusal().is_some_and(|r| r.code() == Code::Ambiguous);
        prop_assert!(!without.allowed() || with.allowed() || ambiguous, "{:?}\n{:?}", without, with);
    }

    /// Law 4: a grant its issuer could issue gives no more than the issuer held: whatever it
    /// lets, the grant that supports it lets.
    #[test]
    fn no_more_than_its_issuer(
        support in grant_draw(), narrow in grant_draw(), keep in prop::array::uniform4(prop::bool::weighted(0.8)),
        c in 1usize..7, draw in ask_draw(), history in prop::collection::vec(0u32..7_200, 0..4),
        existing in 0u32..5,
    ) {
        let w = world(false);
        let alice = w.principal(pid("alice"));
        let mut s = make_grant(&w, &support);
        s.id = rid("support");
        s.subject = Subject::Principal(alice);
        s.actions.insert(Action::Grant);
        let mut g = make_grant(&w, &narrow);
        g.id = rid("narrow");
        g.issuer = alice;
        // Half the time each part of the new grant is the supporting one's, so that many draws
        // are grants alice could issue.
        if keep[0] { g.actions = s.actions.iter().filter(|a| **a != Action::Grant).cloned().collect(); }
        if keep[1] { g.target = s.target.clone(); }
        if keep[2] { g.conditions = s.conditions.clone(); }
        if keep[3] { g.terms = s.terms.clone(); }
        let mut issuing = bare(MESH);
        issuing.principals = w.principals.clone();
        issuing.names = w.names.clone();
        issuing.grant(s.clone());
        if could_issue(&issuing, &g) != Ok(Some(s.id)) {
            return Ok(());
        }
        // Both given to one caller, each alone.
        let who = caller(&w, c);
        let Caller::Principal(p) = who else { return Ok(()); };
        let alone = |mut grant: Grant| {
            let mut v = bare(MESH);
            v.principals = w.principals.clone();
            v.names = w.names.clone();
            grant.subject = Subject::Principal(p);
            v.grant(grant);
            v
        };
        let counts = counts(&history, existing);
        let by_new = answer(&alone(g), &Context::of(who), &draw, &counts);
        let by_support = answer(&alone(s), &Context::of(who), &draw, &counts);
        prop_assert!(!by_new.allowed() || by_support.allowed(), "{:?}\n{:?}", by_new, by_support);
    }

    /// Law 5: a delegated ask is let exactly when the caller's own grants, the user's and the
    /// delegation each let it; so a no there is never a yes by the caller's own authority.
    #[test]
    fn the_intersection(
        grants in prop::collection::vec(grant_draw(), 0..8),
        mask in 0u16..512, t in (0usize..16, 0u8..4), until in -3_600i64..7_200, d in drawn(),
        draw in ask_draw(), history in prop::collection::vec(0u32..7_200, 0..4), existing in 0u32..5,
    ) {
        let mut v = world(false);
        for g in &grants { let g = make_grant(&v, g); v.grant(g); }
        let deleg = delegation(&v, mask, t, until, &d);
        v.delegation(deleg.clone());
        let counts = counts(&history, existing);
        let together = answer(&v, &delegated(&v), &draw, &counts);
        let agent = answer(&v, &Context::of(Caller::Principal(v.principal(pid("agent")))), &draw, &counts);
        let alice = answer(&v, &Context::of(Caller::Principal(v.principal(pid("alice")))), &draw, &counts);
        // The delegation alone, as a grant to its audience in a view with nothing else.
        let mut only = bare(MESH);
        only.principals = v.principals.clone();
        only.names = v.names.clone();
        let mut conditions = deleg.conditions.clone();
        conditions.until = Some(conditions.until.map_or(deleg.until, |u| u.min(deleg.until)));
        only.grant(Grant {
            id: deleg.id,
            subject: Subject::Principal(deleg.audience),
            actions: deleg.actions.clone(),
            target: deleg.target.clone(),
            issuer: deleg.issuer,
            conditions,
            terms: deleg.terms.clone(),
        });
        let by_delegation = answer(&only, &Context::of(Caller::Principal(v.principal(pid("agent")))), &draw, &counts);
        prop_assert_eq!(
            together.allowed(),
            agent.allowed() && alice.allowed() && by_delegation.allowed(),
            "{:?}\n{:?}\n{:?}\n{:?}", together, agent, alice, by_delegation
        );
    }

    /// Law 6, in part: the same view, ask and moment give the same answer, whatever order the
    /// view's grants were stated in.
    #[test]
    fn deterministic(
        grants in prop::collection::vec(grant_draw(), 0..8), c in 0usize..9, draw in ask_draw(),
        history in prop::collection::vec(0u32..7_200, 0..4),
    ) {
        let mut forward = world(true);
        let mut backward = world(true);
        for g in &grants { let g = make_grant(&forward, g); forward.grant(g); }
        for g in grants.iter().rev() { let g = make_grant(&backward, g); backward.grant(g); }
        let counts = counts(&history, 1);
        let ctx = Context::of(caller(&forward, c));
        let once = answer(&forward, &ctx, &draw, &counts);
        prop_assert_eq!(&once, &answer(&forward, &ctx, &draw, &counts));
        prop_assert_eq!(&once, &answer(&backward, &ctx, &draw, &counts));
    }

    /// No name a point hands in makes the core panic, and every line is printable ASCII, at most
    /// 1,024 bytes, one line feed at its end.
    #[test]
    fn any_name_is_answered_in_one_line(
        scope in prop::option::of(".{0,12}"), kind in ".{0,16}", name in ".{0,300}",
        sub in prop::option::of(".{0,1200}"), action in ".{0,40}", c in 0usize..9,
    ) {
        let v = world(true);
        let n = Named { scope: scope.as_deref(), kind: &kind, id: NamedId::Text(&name), subresource: sub.as_deref() };
        let a = judge(&v, caller(&v, c), &ask(Point::Ingress, &action, n, &[]));
        let line = a.line().unwrap_or_default();
        prop_assert!(line.len() <= 1_024, "{}", line.len());
        prop_assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
        prop_assert!(line.trim_end_matches('\n').bytes().all(|b| (0x20..0x7f).contains(&b)));
    }
}

/// Law 6, the rest: a pinned run. Views and asks from a fixed generator, every answer's line
/// and terms hashed; the digest is the same natively and on 32-bit wasm.
#[test]
fn a_pinned_run() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut hash = Sha256::new();
    for round in 0..300u32 {
        let mut v = world(true);
        for k in 0..(next() % 6) {
            let tag = u8::try_from((u64::from(round) * 7 + k) % 256).unwrap_or(0);
            let d = Drawn {
                via: (next() % 3 == 0).then(|| (next() % 7 + 1) as u8),
                methods: (next() % 3 == 0).then(|| (next() % 3 + 1) as u8),
                until: (next() % 4 == 0).then(|| (next() % 14_400) as i64 - 7_200),
                not_before: (next() % 4 == 0).then(|| (next() % 14_400) as i64 - 7_200),
                rate: (next() % 4 == 0)
                    .then(|| ((next() % 3 + 1) as u32, (next() % 7_000 + 60) as u32)),
                body: (next() % 3 == 0).then(|| next() % 200),
                wait: (next() % 3 == 0).then(|| next() % 200_000 + 1),
                field: next() % 2 == 0,
                toward: (next() % 3 == 0).then(|| (next() % 3) as u8),
                image: (next() % 5 == 0).then(|| next() % 2 == 0),
                replicas: (next() % 5 == 0).then(|| (next() % 4) as u32),
                count: (next() % 5 == 0).then(|| (next() % 4) as u32),
                fresh: (next() % 9 == 0).then(|| next() % 120_000),
            };
            let draw: GrantDraw = (
                tag,
                (next() % 12) as usize,
                (next() % 512) as u16,
                ((next() % 16) as usize, (next() % 4) as u8),
                d,
            );
            let g = make_grant(&v, &draw);
            v.grant(g);
        }
        let history: Vec<u32> = (0..next() % 4).map(|_| (next() % 7_200) as u32).collect();
        let counts = counts(&history, (next() % 5) as u32);
        for _ in 0..10 {
            let draw: AskDraw = (
                (next() % 16) as usize,
                (next() % 9) as usize,
                (next() % 2 == 0).then(|| (next() % 3) as u8),
                (next() % 2 == 0).then(|| next() % 2 == 0),
                (next() % 2 == 0).then(|| next() % 300),
                (next() % 3 == 0).then(|| (next() % 2 == 0, (next() % 5) as u32)),
                (next() % 5 == 0).then(|| next() % 2 == 0),
                (next() % 14_400_000) as i64 - 7_200_000,
            );
            let ctx = Context::of(caller(&v, (next() % 9) as usize));
            let a = answer(&v, &ctx, &draw, &counts);
            hash.update(a.line().unwrap_or_default().as_bytes());
            hash.update(format!("{:?}", a.terms()).as_bytes());
        }
    }
    let digest = crate::model::hex(&<[u8; 32]>::from(hash.finalize()));
    assert_eq!(
        digest, "e1bf64a943b6438224d20fd4ff3c1b0e979656a23c4d21b1cd5dceeb5a1d596a",
        "the pinned run's digest"
    );
}
