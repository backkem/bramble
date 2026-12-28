//! Today's rules said in the model (`spec/moves.md`), and compared, for requests drawn at random,
//! with the rules they replace: [`allows`](crate::allows) over every `Who`, `Reach` and `Act`;
//! [`AppGrant::allows`](crate::AppGrant::allows), with the bounds decision 0077 has the node
//! hold a made app's Deployment to; and the out rules' matching in `bramble-out-rules`
//! (versions 1 to 4, the cap as `rate`).
//!
//! **Today's tree as a view.** The owner holds root authority; the standing grants G1 to G7
//! stand; each app is a service of `default` named as the app, with the grant made at its first
//! apply: `read`, `write` and `delete` on the bucket of its name. An app grant is the owner's grant
//! to the app's service of `manage` on the deployments of a scope of its own (`made`), under
//! `image`, `replicas` and `count`. An out rule `i` is a grant of `invoke` on its destination
//! (`connect` for a tunnel), its path a subresource, with `methods`, `rate` (the cap, an hour),
//! and the terms `wait` and `body` written out even where the rule leaves them at their
//! defaults; with a secret or a lease, a second grant of `invoke` on it, `toward` the rule's
//! destination, under the rule's `methods`, with the term `field`. Rule `i`'s grants have the
//! `i`-th lowest record ids, so that the model's "lowest record id" is the rules' order.
//!
//! **Every difference found, and where the spec names it as meant.** Any other difference fails
//! the test.
//!
//! | # | Request | Today | The model | Where the spec says it is meant |
//! |---|---|---|---|---|
//! | 1 | an app's key on the bucket `apps`, under `<app>.` or `<app>-` (its places; and so app `a` on the places of app `a-b`) | let | refused `not-granted` | `spec/moves.md`, section 2, last paragraph (a comparison of a prefix of a name cannot be said); `spec/model.md`, section 3, "Names and ids" |
//! | 2 | an app's key, from the LAN, reading a bucket of `default` not its own | refused | let, by G5 | `spec/model.md`, section 6, "Subjects": `anyone` matches every ask, with a credential or without; said of this case in `spec/moves.md`, section 2 |
//! | 3 | a request out that two or more out rules match | the first rule in the box's order: its terms, its cap, its secret | the widest terms among the grants that let it, its `rate`; two secrets toward it are `ambiguous` | `spec/model.md`, section 6, "Constraints", the paragraph after the table; `spec/secrets.md`, section 3 |
//! | 4 | a made app's apply under an app grant | a name under the grant's prefix, in `default` | a name in the scope of the grant's own | `spec/moves.md`, section 1, "An app applies apps of its own"; the test compares name for name |
//!
//! Differences 1 and 2 are counted and allowed by their class; for 3 the sequence of requests is
//! compared up to the first that two rules match, since from there the counts of the caps differ
//! by design.

use alloc::borrow::ToOwned as _;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::net::Ipv4Addr;

use bramble_out_rules::{Asked as OutAsked, Count, Requester, Rule, Scheme};
use proptest::prelude::*;

use super::*;
use crate::hook::{Fact, Point, Via};
use crate::model::{Kind, Rate, ResourceId, ScopeId, Subject, SystemKind};
use crate::{Act, AppGrant, PLACES, Reach, Who, allows};

const APPS: [&str; 6] = ["board", "pages", "agent", "a", "a-b", "apps"];

/// Today's tree: the owner, G1 to G7, and each app's service with its first apply's grant.
fn today() -> View {
    let mut v = View::rooted(MESH);
    for app in APPS {
        let me = v.service(pid(app), v.default, app);
        let bucket = Resource {
            scope: Some(v.default),
            kind: Kind::System(SystemKind::Bucket),
            id: ResourceId::Text(app.to_owned()),
            sub: None,
        };
        let g = grant(
            &v,
            &format!("first apply {app}"),
            Subject::Principal(me),
            &[Action::Read, Action::Write, Action::Delete],
            Target::Resource(bucket),
        );
        v.grant(g);
    }
    v
}

fn who_of(v: &View, who: Who<'_>) -> Caller {
    match who {
        Who::Owner => Caller::Principal(v.principal(v.owner)),
        Who::App { bucket } => Caller::Principal(v.principal(pid(bucket))),
        _ => Caller::Anyone,
    }
}

fn via(reach: Reach) -> Fact<'static> {
    Fact::Via(match reach {
        Reach::Lan => Via::Lan,
        _ => Via::Apps,
    })
}

/// The model's asks for one of today's acts: a write is a `PUT` or a `DELETE`.
fn asks_of(act: Act<'_>) -> Vec<(&'static str, String, Option<String>)> {
    let sub = |key: &str| (!key.is_empty()).then(|| key.to_owned());
    match act {
        Act::Read { bucket, key } => alloc::vec![("read", bucket.to_owned(), sub(key))],
        Act::Write { bucket, key } => alloc::vec![
            ("write", bucket.to_owned(), sub(key)),
            ("delete", bucket.to_owned(), sub(key)),
        ],
        _ => alloc::vec![("manage", String::new(), None)],
    }
}

fn who_draw() -> impl Strategy<Value = Who<'static>> {
    prop_oneof![
        Just(Who::Owner),
        Just(Who::Anyone),
        prop::sample::select(APPS.to_vec()).prop_map(|bucket| Who::App { bucket }),
    ]
}

fn act_draw() -> impl Strategy<Value = Act<'static>> {
    let bucket = prop::sample::select(alloc::vec![
        "board", "pages", "agent", "a", "a-b", "apps", "other"
    ]);
    let key = prop::sample::select(alloc::vec![
        "",
        "n1",
        "notes/n1",
        "a.pointer",
        "a-c1/index.html",
        "a-b.pointer",
        "a-b-c2/x",
        "agent.good",
        "agent-c1/x",
        "a-",
        "a.",
        "board.pointer",
    ]);
    prop_oneof![
        (bucket.clone(), key.clone()).prop_map(|(bucket, key)| Act::Read { bucket, key }),
        (bucket, key).prop_map(|(bucket, key)| Act::Write { bucket, key }),
        Just(Act::Desire),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    /// `allows` over every `Who`, `Reach` and `Act`, against the evaluator over today's view.
    #[test]
    fn the_store_rule(who in who_draw(), lan in any::<bool>(), act in act_draw()) {
        let v = today();
        let reach = if lan { Reach::Lan } else { Reach::Apps };
        let old = allows(who, reach, act);
        let facts = [via(reach)];
        for (action, bucket, sub) in asks_of(act) {
            let n = if action == "manage" {
                named(Some("default"), "deployment", "board", None)
            } else {
                named(Some("default"), "bucket", &bucket, sub.as_deref())
            };
            let new = judge(&v, who_of(&v, who), &ask(Point::Store, action, n, &facts)).allowed();
            if old == new {
                continue;
            }
            let app = match who { Who::App { bucket } => Some(bucket), _ => None };
            // Difference 1: an app's places in `apps`, by a prefix of its name.
            let places = old && !new && app.is_some_and(|a| a != PLACES) && bucket == PLACES;
            // Difference 2: an app's key on the LAN reads what anyone may.
            let anyone = !old && new && app.is_some() && reach == Reach::Lan && action == "read";
            prop_assert!(places || anyone, "{who:?} {reach:?} {act:?} {action}: today {old}, the model {new}");
        }
    }

    /// `AppGrant::allows`, with the bounds the node holds a made app to, against the owner's
    /// grant of `manage` on the deployments of a scope of the app's own.
    #[test]
    fn the_app_grant(
        app in prop::sample::select(alloc::vec!["agent", "a"]), count in 1u16..4, replicas in 1u16..4,
        who in who_draw(), lan in any::<bool>(), name in prop::sample::select(alloc::vec!["x", "y-1"]),
        in_made in any::<bool>(), asked_replicas in 0u32..5, ours in any::<bool>(), after in 0u32..5,
    ) {
        let hash = id("the made image");
        let image = format!("sha256:{}", crate::model::hex(&hash));
        let fields = format!("app={app} prefix={app}-made- count={count} replicas={replicas} image={image}");
        let old_grant = AppGrant::from_fields(&fields).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let reach = if lan { Reach::Lan } else { Reach::Apps };
        let asked_image = if ours { hash } else { id("another image") };
        // Today: the owner by the rule; the app by its grant, a name under its prefix, within
        // the grant's bounds.
        let today_name = if in_made { format!("{app}-made-{name}") } else { String::from(name) };
        let old = allows(who, reach, Act::Desire)
            || (old_grant.allows(who, Act::Desire)
                && old_grant.covers(&today_name)
                && image == format!("sha256:{}", crate::model::hex(&asked_image))
                && asked_replicas <= u32::from(replicas)
                && after <= u32::from(count));
        // The model: the made apps in a scope of their own.
        let mut v = today();
        let made = v.scope(ScopeId(id("scope made")), "made");
        let mut g = grant(&v, "app grant", Subject::Principal(v.principal(pid(app))), &[Action::Manage],
            Target::KindIn(made, Kind::System(SystemKind::Deployment)));
        g.conditions.image = Some(BTreeSet::from([hash]));
        g.conditions.replicas = Some(u32::from(replicas));
        g.conditions.count = Some(u32::from(count));
        v.grant(g);
        let scope = if in_made { "made" } else { "default" };
        let facts = [via(reach), Fact::Deployment { image: asked_image, replicas: asked_replicas }];
        let counts = Counts { existing: after, ..Counts::default() };
        let a = ask(Point::Apply, "manage", named(Some(scope), "deployment", name, None), &facts);
        let new = judge_with(&v, &Context::of(who_of(&v, who)), &a, NOW, &counts).allowed();
        prop_assert_eq!(old, new, "{:?} {} {}", who, scope, name);
    }
}

/// The devices and apps that ask for requests out.
const DEVICES: [(Ipv4Addr, &str); 2] = [
    (Ipv4Addr::new(169, 254, 1, 2), "dev-a"),
    (Ipv4Addr::new(169, 254, 1, 3), "dev-b"),
];
const OUT_APPS: [&str; 2] = ["agent", "a-b"];
const HOSTS: [&str; 2] = ["api.example.com", "px.example"];
const PATHS: [&str; 4] = ["/", "/v1/", "/v1/messages", "/v1/messages/batch"];
const ASKED_PATHS: [&str; 9] = [
    "/",
    "/v1/",
    "/v1/messages",
    "/v1/messages?beta=true",
    "/v1/messages/batch",
    "/v1//messages",
    "/v1/./messages",
    "/v2",
    "/v1/%6dessages",
];

fn from_text(i: usize) -> String {
    match DEVICES.get(i) {
        Some((a, _)) => a.to_string(),
        None => format!("app:{}", OUT_APPS[i % 2]),
    }
}

fn requester(i: usize) -> Requester {
    match DEVICES.get(i) {
        Some((a, _)) => Requester::Device(*a),
        None => Requester::App(
            bramble_out_rules::AppName::new(OUT_APPS[i % 2]).unwrap_or_else(|| unreachable!()),
        ),
    }
}

fn service_of(v: &View, i: usize) -> Caller {
    match DEVICES.get(i) {
        Some((_, name)) => Caller::Principal(v.principal(pid(name))),
        None => Caller::Principal(v.principal(pid(OUT_APPS[i % 2]))),
    }
}

/// A rule, drawn: from, scheme, host, port, path, methods, secret or lease, cap, wait, body.
type RuleDraw = (
    usize,
    usize,
    usize,
    bool,
    usize,
    u8,
    Option<(u8, bool)>,
    Option<u32>,
    Option<bool>,
    Option<bool>,
);

fn rule_draw() -> impl Strategy<Value = RuleDraw> {
    (
        0usize..4,
        0usize..3,
        0usize..2,
        any::<bool>(),
        0usize..4,
        0u8..4,
        prop::option::of((0u8..3, any::<bool>())),
        prop::option::of(1u32..4),
        prop::option::of(any::<bool>()),
        prop::option::of(any::<bool>()),
    )
}

/// The rule's fields as a person writes them; `None` if the rule cannot be said.
fn rule_of(
    (from, scheme, host, port, path, methods, put, cap, wait, body): &RuleDraw,
) -> Option<Rule> {
    let scheme = ["http", "https", "tunnel"][*scheme % 3];
    let host = HOSTS[*host % 2];
    let mut to = if scheme == "tunnel" {
        format!("tunnel://{host}:{}", if *port { 8443 } else { 443 })
    } else if *port {
        format!("{scheme}://{host}:8443{}", PATHS[*path % 4])
    } else {
        format!("{scheme}://{host}{}", PATHS[*path % 4])
    };
    if scheme == "tunnel" {
        to = to.trim_end_matches('/').to_owned();
    }
    let mut fields = format!("from={} to={to}", from_text(*from));
    let m = match methods % 4 {
        1 => Some("GET"),
        2 => Some("POST"),
        3 => Some("GET,POST"),
        _ => None,
    };
    if let Some(m) = m {
        fields.push_str(&format!(" methods={m}"));
    }
    if let Some((which, auth)) = put {
        let header = if *auth { "authorization" } else { "x-api-key" };
        let what = ["secret=k0", "secret=k1", "lease=l0"][usize::from(*which % 3)];
        fields.push_str(&format!(" {what} header={header}"));
    }
    if let Some(cap) = cap {
        fields.push_str(&format!(" cap={cap}"));
    }
    if let Some(long) = wait {
        fields.push_str(if *long { " wait=120" } else { " wait=10" });
    }
    if let Some(big) = body {
        fields.push_str(if *big { " body=128" } else { " body=1" });
    }
    Rule::from_fields(&fields).ok()
}

fn requester_index(r: Requester) -> usize {
    (0..4).find(|i| requester(*i) == r).unwrap_or(0)
}

fn origin(scheme: Scheme, host: &str, port: u16) -> String {
    format!("{}:{host}:{port}", scheme.as_str())
}

/// A path's subresource: the path without its `/` and its query; none for `/`.
fn sub_of(path_and_query: &str) -> Option<String> {
    let path = path_and_query
        .split_once('?')
        .map_or(path_and_query, |(p, _)| p);
    let sub = path.strip_prefix('/').unwrap_or(path);
    (!sub.is_empty()).then(|| sub.to_owned())
}

/// Rule `i`'s `part`-th grant id: the rules' order is the ids' order.
fn rule_id(i: usize, part: u8) -> crate::model::RecordId {
    let mut b = [0u8; 32];
    b[0] = u8::try_from(i).unwrap_or(u8::MAX);
    b[1] = part;
    crate::model::RecordId(b)
}

/// Today's out rules as the model's grants.
fn out_view(rules: &[Rule]) -> View {
    let mut v = View::rooted(MESH);
    for (_, name) in DEVICES {
        v.service(pid(name), v.system, name);
    }
    for app in OUT_APPS {
        v.service(pid(app), v.default, app);
    }
    v.secret(v.default, ResourceId::Text(String::from("k0")), "k0", false);
    v.secret(v.default, ResourceId::Text(String::from("k1")), "k1", false);
    v.secret(v.default, ResourceId::Text(String::from("l0")), "l0", true);
    for (i, r) in rules.iter().enumerate() {
        let subject = Subject::Principal(match service_of(&v, requester_index(r.requester())) {
            Caller::Principal(p) => p,
            Caller::Anyone => unreachable!(),
        });
        let tunnel = r.scheme() == Scheme::Tunnel;
        let path = match r.path() {
            bramble_out_rules::PathRule::Exact(p) | bramble_out_rules::PathRule::Under(p) => {
                p.as_str()
            }
        };
        let dest = Target::Resource(Resource {
            scope: Some(v.default),
            kind: Kind::System(SystemKind::Destination),
            id: ResourceId::Text(origin(r.scheme(), r.host(), r.port())),
            sub: if tunnel { None } else { sub_of(path) },
        });
        let methods =
            (!r.methods().is_empty()).then(|| r.methods().iter().cloned().collect::<BTreeSet<_>>());
        let mut out = Grant {
            id: rule_id(i, 0),
            subject: subject.clone(),
            actions: BTreeSet::from([if tunnel {
                Action::Connect
            } else {
                Action::Invoke
            }]),
            target: dest.clone(),
            issuer: v.principal(v.owner),
            conditions: Conditions {
                methods: methods.clone(),
                rate: r.cap().map(|n| Rate { n, period_s: 3_600 }),
                ..Conditions::default()
            },
            terms: GrantTerms::default(),
        };
        if !tunnel {
            out.terms.wait = Some(r.wait_ms());
            out.terms.body = Some(u64::from(r.body_bytes()));
        }
        v.grant(out);
        let put = r
            .secret()
            .map(|s| (s.name(), s.header()))
            .or_else(|| r.lease().map(|l| (l.name(), l.header())));
        if let Some((name, header)) = put {
            v.grant(Grant {
                id: rule_id(i, 1),
                subject,
                actions: BTreeSet::from([Action::Invoke]),
                target: Target::Resource(Resource {
                    scope: Some(v.default),
                    kind: Kind::System(SystemKind::Secret),
                    id: ResourceId::Text(name.to_owned()),
                    sub: None,
                }),
                issuer: v.principal(v.owner),
                conditions: Conditions {
                    methods,
                    toward: Some(dest),
                    ..Conditions::default()
                },
                terms: GrantTerms {
                    field: Some(header.to_owned()),
                    ..GrantTerms::default()
                },
            });
        }
    }
    v
}

/// A request out, drawn: requester, method, scheme, host, port given, path, body, seconds after
/// the one before.
type OutDraw = (usize, usize, usize, usize, bool, usize, usize, u64);

fn out_draw() -> impl Strategy<Value = OutDraw> {
    (
        0usize..4,
        0usize..3,
        0usize..3,
        0usize..2,
        any::<bool>(),
        0usize..9,
        0usize..3,
        0u64..1_800,
    )
}

/// What a box answers, in the words both sides can be compared in: a status, and for a yes
/// the wait, the body bound, and the secret or lease with its field.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    Yes {
        wait: Option<u64>,
        body: Option<u64>,
        secret: Option<(String, String)>,
        lease: Option<(String, String)>,
    },
    No {
        status: u16,
        retry_after: Option<u32>,
    },
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    /// The out rules' matching, their body bound and their cap, against the evaluator over the
    /// rules as grants, request by request, until two rules match one.
    #[test]
    fn the_out_rules(
        rules in prop::collection::vec(rule_draw(), 1..5),
        requests in prop::collection::vec((out_draw(), prop::option::weighted(0.8, 0usize..4)), 1..10),
    ) {
        let rules: Vec<Rule> = rules.iter().filter_map(rule_of).collect();
        // Not a reject: draws whose rules cannot all be said are common, and proptest stops at
        // 1,024 rejects.
        if rules.is_empty() {
            return Ok(());
        }
        let v = out_view(&rules);
        let mut caps: Vec<Count> = rules.iter().map(|_| Count::default()).collect();
        let mut counts = Counts::default();
        let mut now = NOW;
        for ((who, method, scheme, host, port, path, body, after), aim) in requests {
            now += after * 1_000;
            let mut who = who;
            let mut scheme = [Scheme::Http, Scheme::Https, Scheme::Tunnel][scheme % 3];
            let mut host = String::from(HOSTS[host % 2]);
            let mut port = match (port, scheme) { (true, _) => 8443, (false, Scheme::Http) => 80, _ => 443 };
            let method = ["GET", "POST", "PUT"][method % 3];
            let mut path = String::from(ASKED_PATHS[path % 9]);
            // Most requests are aimed at a rule: its requester, destination and a path at or
            // under its own, plain or not.
            if let Some(rule) = aim.and_then(|k| rules.get(k % rules.len())) {
                who = requester_index(rule.requester());
                scheme = rule.scheme();
                host = rule.host().to_owned();
                port = rule.port();
                let suffix = ["", "messages", "x/y", "?beta=true", "/x", "./x", "%2e"][body.wrapping_add(path.len()) % 7];
                path = match rule.path() {
                    bramble_out_rules::PathRule::Exact(p) => format!("{p}{}", if suffix.starts_with('?') { suffix } else { "" }),
                    bramble_out_rules::PathRule::Under(p) => format!("{p}{suffix}"),
                };
            }
            let tunnel = scheme == Scheme::Tunnel;
            let (host, path) = (host.as_str(), path.as_str());
            let length = [0u64, 2_000, 200_000][body % 3];
            let r = requester(who);
            // Today.
            let matched: Vec<usize> = (0..rules.len()).filter(|&i| {
                if tunnel {
                    rules[i].tunnels(r, host, port)
                } else {
                    rules[i].matches(&OutAsked { requester: r, method, scheme, host, port, path_and_query: path })
                }
            }).collect();
            if matched.len() > 1 {
                // Difference 3: from here on the rules' order and the widest terms part.
                break;
            }
            let old = match matched.first() {
                None => Said::No { status: 403, retry_after: None },
                Some(&i) => {
                    let rule = &rules[i];
                    if !tunnel && length > u64::from(rule.body_bytes()) {
                        Said::No { status: 413, retry_after: None }
                    } else if let (Some(cap), Err(ms)) = (rule.cap(), rule.cap().map_or(Ok(()), |c| caps[i].take(c, now))) {
                        let _ = cap;
                        Said::No { status: 429, retry_after: Some(u32::try_from(ms.div_ceil(1_000)).unwrap_or(u32::MAX)) }
                    } else {
                        let pair = |n: &str, h: &str| (n.to_owned(), h.to_owned());
                        Said::Yes {
                            wait: (!tunnel).then(|| rule.wait_ms()),
                            body: (!tunnel).then(|| u64::from(rule.body_bytes())),
                            secret: rule.secret().map(|s| pair(s.name(), s.header())),
                            lease: rule.lease().map(|l| pair(l.name(), l.header())),
                        }
                    }
                }
            };
            // The model.
            let id = origin(scheme, host, port);
            let sub = if tunnel { None } else { sub_of(path) };
            let bare_path = path.split_once('?').map_or(path, |(p, _)| p);
            let facts = [
                Fact::Method(method),
                Fact::BodyLength(length),
                Fact::Destination { scheme: scheme.as_str(), host, port, path: bare_path },
            ];
            let facts: &[Fact<'_>] = if tunnel { &[] } else { &facts };
            let a = ask(
                if tunnel { Point::ConnectOut } else { Point::OutSide },
                if tunnel { "connect" } else { "invoke" },
                named(Some("default"), "destination", &id, sub.as_deref()),
                facts,
            );
            let answer = judge_with(&v, &Context::of(service_of(&v, who)), &a, now, &counts);
            counts.record(&answer, now);
            let pair = |p: &Option<(crate::hook::SecretName, crate::hook::Field)>| {
                p.as_ref().map(|(s, f)| (s.as_str().to_owned(), f.as_str().to_owned()))
            };
            let new = match answer.refusal() {
                None => Said::Yes {
                    wait: answer.terms().wait,
                    body: answer.terms().body,
                    secret: pair(&answer.terms().secret),
                    lease: pair(&answer.terms().lease),
                },
                Some(r) => Said::No { status: r.status(), retry_after: r.retry_after() },
            };
            prop_assert_eq!(&old, &new, "{} {} {}://{}:{}{} {} bytes; rules {:?}", from_text(who), method, scheme.as_str(), host, port, path, length,
                rules.iter().map(Rule::encode).collect::<Vec<_>>());
        }
    }
}

/// Today's tree as records: the seed (the owner and G1 to G7), and each app's service statement
/// in `default` with its first apply's grant; the core of a box holding them.
fn today_core() -> (
    super::fixture::Mesh,
    crate::hook::Core,
    BTreeMap<&'static str, String>,
) {
    use super::fixture::{Key, Mesh};
    use crate::model::{Conditions, GrantTerms};
    use crate::record::{SubjectText, Who as RecordWho};
    let mut m = Mesh::fixed();
    let default = m.seed.default;
    for app in APPS {
        let heads = m.heads();
        let statement = m
            .owner()
            .statement(SystemKind::Service, Some(default), app, false, &heads);
        let service = crate::model::PrincipalId(m.add(statement).0);
        let heads = m.heads();
        let bucket = Target::Resource(Resource {
            scope: Some(default),
            kind: Kind::System(SystemKind::Bucket),
            id: ResourceId::Text(app.to_owned()),
            sub: None,
        });
        let g = m.owner().grant(
            SubjectText::Who(RecordWho::local(service)),
            &[Action::Read, Action::Write, Action::Delete],
            bucket,
            Conditions::default(),
            GrantTerms::default(),
            &heads,
        );
        m.add(g);
    }
    let mut core = crate::hook::Core::new(
        m.id(),
        alloc::boxed::Box::new(Key::of("node a")),
        super::adapters::addresses(),
        super::adapters::START,
    );
    for bytes in &m.made {
        core.insert(bytes).unwrap();
    }
    // Each app's replica, started by its box: its instance credential.
    let mut secrets = BTreeMap::new();
    for (n, app) in APPS.into_iter().enumerate() {
        let name = crate::hook::InstanceName::new(&format!("{app}-1")).unwrap();
        let instance = crate::hook::Instance::new(name, "default", app).unwrap();
        let byte = u8::try_from(n).unwrap();
        secrets.insert(app, core.started(instance, [byte; 32]).secret().to_owned());
    }
    (m, core, secrets)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// `allows` against [`Core::ask`](crate::hook::Core::ask) end to end: the owner's signed
    /// request, an app's replica's request signed with its instance credential, and a request
    /// signed by nobody, each read by the core from the bytes that arrived. The same two classes
    /// of difference as `the_store_rule` (1 and 2 above), and no other.
    #[test]
    fn the_store_rule_through_the_core(who in who_draw(), lan in any::<bool>(), act in act_draw()) {
        use super::adapters::{Signer, asking, sigv4_evidence, sigv4_signed, HOST};
        use crate::hook::{Adapter, Evidence};
        let (m, mut core, secrets) = today_core();
        let reach = if lan { Reach::Lan } else { Reach::Apps };
        let old = allows(who, reach, act);
        for (action, bucket, sub) in asks_of(act) {
            let (point, method, target, n) = if action == "manage" {
                (Point::Apply, "PUT", String::from("/_apply/board"), named(Some("default"), "deployment", "board", None))
            } else {
                let method = match action { "read" => "GET", "write" => "PUT", _ => "DELETE" };
                let target = match &sub { Some(k) => format!("/{bucket}/{k}"), None => format!("/{bucket}") };
                (Point::Store, method, target, named(Some("default"), "bucket", &bucket, sub.as_deref()))
            };
            let instance = match who { Who::App { bucket } => Some(format!("{bucket}-1")), _ => None };
            let fields = match who {
                Who::Owner => sigv4_signed(&Signer::Key(&m.owner_key), "s3", method, &target, &[], b"", NOW),
                Who::App { bucket } => {
                    let id = instance.as_deref().unwrap();
                    sigv4_signed(&Signer::Hmac(id, &secrets[bucket]), "s3", method, &target, &[], b"", NOW)
                }
                _ => alloc::vec![("host".to_owned(), HOST.as_bytes().to_vec())],
            };
            let bytes = sigv4_evidence(method, &target, &fields);
            let ev = [Evidence { adapter: Adapter::Sigv4, bytes: &bytes }];
            let facts = [via(reach)];
            let answer = core.ask(NOW, &asking(point, &ev, None, action, n, &facts));
            prop_assert!(
                !matches!(answer.refusal().map(|r| r.code()), Some(crate::hook::Code::BadCredential(_))),
                "{:?}", answer.refusal()
            );
            let new = answer.allowed();
            if old == new {
                continue;
            }
            let app = match who { Who::App { bucket } => Some(bucket), _ => None };
            let places = old && !new && app.is_some_and(|a| a != PLACES) && bucket == PLACES;
            let anyone = !old && new && app.is_some() && reach == Reach::Lan && action == "read";
            prop_assert!(places || anyone, "{who:?} {reach:?} {act:?} {action}: today {old}, the core {new}");
        }
    }
}
