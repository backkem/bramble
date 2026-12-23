//! Readable examples: the owner, each row of the visibility table (`spec/model.md`, section 8),
//! a secret used toward a destination (`spec/secrets.md`, section 3), a rate, an agent acting
//! for a person (section 7), a permit, and a line's exact text (`spec/hook.md`, section 3).

use alloc::collections::BTreeSet;
use alloc::string::String;

use super::*;
use crate::hook::{Code, Fact, Point, Validity, Via, Which};
use crate::model::{Kind, PrincipalRef, Rate, ResourceId, Subject, SystemKind};

fn bucket(scope: &'static str, name: &'static str) -> Named<'static> {
    named(Some(scope), "bucket", name, None)
}

fn service(scope: &'static str, name: &'static str) -> Named<'static> {
    named(Some(scope), "service", name, None)
}

fn owner(view: &View) -> Caller {
    Caller::Principal(view.principal(view.owner))
}

fn kind(k: SystemKind) -> Kind {
    Kind::System(k)
}

#[test]
fn the_owner_may_do_every_action_that_exists() {
    let view = View::rooted(MESH);
    let a = judge(
        &view,
        owner(&view),
        &ask(Point::Store, "delete", bucket("default", "board"), &[]),
    );
    assert!(a.allowed());
    assert_eq!(
        a.line(),
        Some(
            "access yes point=store principal=user:owner#45871c0d8dfc3c54 action=delete \
             resource=default/bucket/board by=root\n"
        )
    );
    // `invoke` on a bucket is no action: the owner is told so like anyone.
    let a = judge(
        &view,
        owner(&view),
        &ask(Point::Store, "invoke", bucket("default", "board"), &[]),
    );
    assert_eq!(a.refusal().map(|r| r.code()), Some(Code::NoSuchAction));
}

#[test]
fn a_visitor_reads_from_the_lan_and_writes_nothing() {
    let view = View::rooted(MESH);
    let lan = [Fact::Via(Via::Lan)];
    let read = judge(
        &view,
        Caller::Anyone,
        &ask(Point::Store, "read", bucket("default", "board"), &lan),
    );
    assert!(read.allowed(), "G5");
    let put = judge(
        &view,
        Caller::Anyone,
        &ask(Point::Store, "write", bucket("default", "board"), &lan),
    );
    assert_eq!(verdict(&put), "not-granted grant");
    assert_eq!(put.refusal().map(|r| r.status()), Some(403));
    assert_eq!(
        put.line(),
        Some(
            "access no point=store principal=anyone action=write resource=default/bucket/board \
             code=not-granted missing=grant\n"
        )
    );
    // From the app segment, G5 does not hold: it names the LAN alone.
    let apps = [Fact::Via(Via::Apps)];
    let read = judge(
        &view,
        Caller::Anyone,
        &ask(Point::Store, "read", bucket("default", "board"), &apps),
    );
    assert_eq!(verdict(&read), "condition via");
}

/// User private: Alice invokes her notes service; it reads and writes its bucket; nobody else
/// has anything, Alice not even its bucket.
#[test]
fn user_private() {
    let mut view = bare(MESH);
    let alice_scope = view.scope(crate::model::ScopeId(id("scope alice")), "alice");
    let alice = view.user(pid("alice"), "alice");
    let bob = view.user(pid("bob"), "bob");
    let notes = view.service(pid("notes"), alice_scope, "notes");
    let g = grant(
        &view,
        "g1",
        Subject::Principal(alice),
        &[Action::Invoke],
        Target::Resource(resource(&view, &service("alice", "notes"))),
    );
    view.grant(g);
    let g = grant(
        &view,
        "g2",
        Subject::Principal(notes),
        &[Action::Read, Action::Write, Action::Delete],
        Target::Resource(resource(&view, &bucket("alice", "notes"))),
    );
    view.grant(g);

    let invoke = ask(Point::Ingress, "invoke", service("alice", "notes"), &[]);
    assert!(judge(&view, Caller::Principal(alice), &invoke).allowed());
    assert!(!judge(&view, Caller::Principal(bob), &invoke).allowed());
    assert!(!judge(&view, Caller::Anyone, &invoke).allowed());
    let write = ask(
        Point::Store,
        "write",
        named(Some("alice"), "bucket", "notes", Some("n/1")),
        &[],
    );
    assert!(judge(&view, Caller::Principal(notes), &write).allowed());
    assert!(!judge(&view, Caller::Principal(alice), &write).allowed());
}

/// Shared: the family group invokes the photos service; who is not in it does not.
#[test]
fn shared_with_a_group() {
    let mut view = bare(MESH);
    let family = view.scope(crate::model::ScopeId(id("scope family")), "family");
    let alice = view.user(pid("alice"), "alice");
    let bob = view.user(pid("bob"), "bob");
    let carol = view.user(pid("carol"), "carol");
    view.service(pid("photos"), family, "photos");
    view.group(id("group family"), "family", &[alice, bob]);
    let g = grant(
        &view,
        "g",
        Subject::Group(id("group family")),
        &[Action::Invoke],
        Target::Resource(resource(&view, &service("family", "photos"))),
    );
    view.grant(g);
    let invoke = ask(Point::Ingress, "invoke", service("family", "photos"), &[]);
    assert!(judge(&view, Caller::Principal(alice), &invoke).allowed());
    assert!(judge(&view, Caller::Principal(bob), &invoke).allowed());
    assert!(!judge(&view, Caller::Principal(carol), &invoke).allowed());
}

/// Scope shared: the services of `home-automation` invoke its devices service; a service of
/// another scope does not.
#[test]
fn shared_within_a_scope() {
    let mut view = bare(MESH);
    let home = view.scope(crate::model::ScopeId(id("scope home")), "home-automation");
    view.service(pid("devices"), home, "devices");
    let lights = view.service(pid("lights"), home, "lights");
    let pages = view.service(pid("pages"), view.default, "pages");
    let g = grant(
        &view,
        "g",
        Subject::ServicesOf(home),
        &[Action::Invoke],
        Target::Resource(resource(&view, &service("home-automation", "devices"))),
    );
    view.grant(g);
    let invoke = ask(
        Point::Between,
        "invoke",
        service("home-automation", "devices"),
        &[],
    );
    assert!(judge(&view, Caller::Principal(lights), &invoke).allowed());
    assert!(!judge(&view, Caller::Principal(pages), &invoke).allowed());
}

/// Mesh local, cross-mesh and public: `authenticated`, a principal of another mesh, and `anyone`
/// through a front.
#[test]
fn mesh_local_cross_mesh_and_public() {
    let mut view = bare(MESH);
    let site = view.scope(crate::model::ScopeId(id("scope site")), "site");
    let alice = view.user(pid("alice"), "alice");
    view.service(pid("wiki"), site, "wiki");
    view.service(pid("shop"), site, "shop");
    view.service(pid("blog"), site, "blog");
    let friend = PrincipalRef {
        mesh: ELSEWHERE,
        id: pid("friend"),
    };
    let stranger = PrincipalRef {
        mesh: ELSEWHERE,
        id: pid("stranger"),
    };
    let target = |v: &View, name| Target::Resource(resource(v, &service("site", name)));
    let g = grant(
        &view,
        "local",
        Subject::Authenticated,
        &[Action::Invoke],
        target(&view, "wiki"),
    );
    view.grant(g);
    let g = grant(
        &view,
        "cross",
        Subject::Principal(friend),
        &[Action::Invoke],
        target(&view, "shop"),
    );
    view.grant(g);
    let mut g = grant(
        &view,
        "public",
        Subject::Anyone,
        &[Action::Invoke],
        target(&view, "blog"),
    );
    g.conditions.via = Some(BTreeSet::from([Via::Front]));
    view.grant(g);

    let wiki = ask(Point::Ingress, "invoke", service("site", "wiki"), &[]);
    assert!(judge(&view, Caller::Principal(alice), &wiki).allowed());
    assert!(!judge(&view, Caller::Anyone, &wiki).allowed());
    assert!(
        !judge(&view, Caller::Principal(friend), &wiki).allowed(),
        "not of this mesh"
    );

    let shop = ask(Point::Ingress, "invoke", service("site", "shop"), &[]);
    assert!(judge(&view, Caller::Principal(friend), &shop).allowed());
    assert!(!judge(&view, Caller::Principal(stranger), &shop).allowed());
    let a = judge(
        &view,
        Caller::Principal(friend),
        &ask(Point::Ingress, "invoke", service("site", "wiki"), &[]),
    );
    assert!(
        a.line()
            .is_some_and(|l| l.contains("principal=foreign:e1e1e1e1e1e1e1e1#")),
        "{a:?}"
    );

    let front = [Fact::Via(Via::Front)];
    let lan = [Fact::Via(Via::Lan)];
    assert!(
        judge(
            &view,
            Caller::Anyone,
            &ask(Point::Ingress, "invoke", service("site", "blog"), &front)
        )
        .allowed()
    );
    assert!(
        !judge(
            &view,
            Caller::Anyone,
            &ask(Point::Ingress, "invoke", service("site", "blog"), &lan)
        )
        .allowed()
    );
}

/// A secret used toward a destination: the agent's request out is let by `invoke` on the
/// destination, and the one secret it may `invoke` toward it goes on in its field; the agent's
/// own value of that field is dropped. Elsewhere no secret goes on.
#[test]
fn a_secret_used_toward_a_destination() {
    let mut view = bare(MESH);
    let agent = view.service(pid("agent"), view.default, "agent");
    let api = named(
        Some("default"),
        "destination",
        "https:api.example.com:443",
        None,
    );
    let messages = named(
        Some("default"),
        "destination",
        "https:api.example.com:443",
        Some("v1/messages"),
    );
    let other = named(
        Some("default"),
        "destination",
        "https:other.example:443",
        Some("v1/messages"),
    );
    let under_v1 = Resource {
        sub: Some(String::from("v1/")),
        ..resource(&view, &api)
    };
    let mut out = grant(
        &view,
        "out",
        Subject::Principal(agent),
        &[Action::Invoke],
        Target::Resource(under_v1.clone()),
    );
    out.conditions.methods = Some(BTreeSet::from([String::from("POST")]));
    out.terms.wait = Some(120_000);
    view.grant(out);
    let mut out = grant(
        &view,
        "other",
        Subject::Principal(agent),
        &[Action::Invoke],
        Target::Resource(resource(&view, &other)),
    );
    out.conditions.methods = Some(BTreeSet::from([String::from("POST")]));
    view.grant(out);
    view.secret(
        view.default,
        ResourceId::Text(String::from("anthropic")),
        "anthropic",
        false,
    );
    let mut key = grant(
        &view,
        "key",
        Subject::Principal(agent),
        &[Action::Invoke],
        Target::Resource(resource(
            &view,
            &named(Some("default"), "secret", "anthropic", None),
        )),
    );
    key.conditions.toward = Some(Target::Resource(under_v1));
    key.terms.field = Some(String::from("x-api-key"));
    view.grant(key);

    let post = [Fact::Method("POST")];
    let a = judge(
        &view,
        Caller::Principal(agent),
        &ask(Point::OutSide, "invoke", messages, &post),
    );
    assert!(a.allowed());
    let t = a.terms();
    assert_eq!(
        t.secret.as_ref().map(|(s, f)| (s.as_str(), f.as_str())),
        Some(("anthropic", "x-api-key"))
    );
    assert_eq!(
        t.drop
            .iter()
            .map(|f| f.as_str())
            .collect::<alloc::vec::Vec<_>>(),
        ["x-api-key"]
    );
    assert_eq!(t.wait, Some(120_000));
    // The line names the grant that let the request out, and no value.
    assert!(
        a.line().is_some_and(
            |l| l.ends_with(&alloc::format!("by={}\n", crate::model::hex16(&id("out"))))
        )
    );

    // Toward another destination the request goes out bare.
    let a = judge(
        &view,
        Caller::Principal(agent),
        &ask(Point::OutSide, "invoke", other, &post),
    );
    assert!(a.allowed());
    assert_eq!(a.terms().secret, None);
    // A GET is no request the agent may send.
    let a = judge(
        &view,
        Caller::Principal(agent),
        &ask(Point::OutSide, "invoke", messages, &[Fact::Method("GET")]),
    );
    assert_eq!(verdict(&a), "condition methods");

    // A second secret toward the same place: the agent must name the one it means.
    view.secret(
        view.default,
        ResourceId::Text(String::from("spare")),
        "spare",
        true,
    );
    let mut spare = grant(
        &view,
        "spare",
        Subject::Principal(agent),
        &[Action::Invoke],
        Target::KindIn(view.default, kind(SystemKind::Secret)),
    );
    spare.conditions.toward = Some(Target::Resource(resource(&view, &api)));
    spare.terms.field = Some(String::from("authorization"));
    view.grant(spare);
    let a = judge(
        &view,
        Caller::Principal(agent),
        &ask(Point::OutSide, "invoke", messages, &post),
    );
    assert_eq!(verdict(&a), "ambiguous one-name");
    let named_spare = [Fact::Method("POST"), Fact::Secret("spare")];
    let a = judge(
        &view,
        Caller::Principal(agent),
        &ask(Point::OutSide, "invoke", messages, &named_spare),
    );
    assert_eq!(
        a.terms()
            .lease
            .as_ref()
            .map(|(s, f)| (s.as_str(), f.as_str())),
        Some(("spare", "authorization"))
    );
}

/// A rate: three an hour, the fourth refused `429` with when to try again.
#[test]
fn a_rate_counts_the_yeses_of_its_grant() {
    let mut view = bare(MESH);
    let probe = view.service(pid("probe"), view.default, "probe");
    let dest = named(Some("default"), "destination", "https:px.example:443", None);
    let mut g = grant(
        &view,
        "capped",
        Subject::Principal(probe),
        &[Action::Invoke],
        Target::Resource(resource(&view, &dest)),
    );
    g.conditions.rate = Some(Rate {
        n: 3,
        period_s: 3_600,
    });
    view.grant(g);
    let ctx = Context::of(Caller::Principal(probe));
    let mut counts = Counts::default();
    let asked = ask(Point::OutSide, "invoke", dest, &[]);
    for minute in 0..3 {
        let now = NOW + minute * 60_000;
        let a = judge_with(&view, &ctx, &asked, now, &counts);
        assert!(a.allowed());
        counts.record(&a, now);
    }
    let a = judge_with(&view, &ctx, &asked, NOW + 10 * 60_000, &counts);
    let r = a.refusal().expect("the fourth is refused");
    assert_eq!(
        (r.code(), r.status(), r.retry_after()),
        (Code::Condition(Which::Rate), 429, Some(50 * 60))
    );
    assert_eq!(r.code().s3(), ("SlowDown", 503));
    // An hour after the first, one more may go.
    assert!(judge_with(&view, &ctx, &asked, NOW + 3_600_000, &counts).allowed());
}

/// Acting for someone: the agent reads Alice's bucket under her delegation, which needs Alice's
/// own grant, the agent's and the delegation; after its end, or for a write it does not carry, no;
/// and never by the agent's own grant alone.
#[test]
fn an_agent_acting_for_a_person() {
    let mut view = bare(MESH);
    let alice = view.user(pid("alice"), "alice");
    let agent = view.service(pid("agent"), view.default, "agent");
    let photos = Target::Resource(resource(&view, &bucket("default", "photos")));
    let g = grant(
        &view,
        "alice",
        Subject::Principal(alice),
        &[Action::Read, Action::Write],
        photos.clone(),
    );
    view.grant(g);
    let g = grant(
        &view,
        "agent",
        Subject::Principal(agent),
        &[Action::Read, Action::Write],
        photos.clone(),
    );
    view.grant(g);
    view.delegation(crate::model::Delegation {
        id: rid("d"),
        issuer: alice,
        audience: agent,
        actions: BTreeSet::from([Action::Read]),
        target: photos,
        until: NOW / 1_000 + 3_600,
        conditions: Conditions::default(),
        terms: GrantTerms::default(),
        under: None,
    });
    let ctx = Context {
        caller: Caller::Principal(agent),
        instance: Some(String::from("agent-0")),
        on_behalf_of: Some(alice),
        delegation: Some(rid("d")),
    };
    let read = ask(Point::Store, "read", bucket("default", "photos"), &[]);
    let a = judge_with(&view, &ctx, &read, NOW, &Counts::default());
    assert!(a.allowed());
    let line = a.line().unwrap_or_default();
    assert!(
        line.contains(" instance=agent-0 for=user:alice#") && line.contains(" under="),
        "{line}"
    );
    let write = ask(Point::Store, "write", bucket("default", "photos"), &[]);
    let a = judge_with(&view, &ctx, &write, NOW, &Counts::default());
    assert_eq!(verdict(&a), "not-granted delegation");
    assert!(
        judge(&view, Caller::Principal(agent), &write).allowed(),
        "its own work stays apart"
    );
    let late = judge_with(&view, &ctx, &read, NOW + 3_600_000, &Counts::default());
    assert_eq!(verdict(&late), "condition until");
}

/// A permit is spent once, on the action and resource it was asked for.
#[test]
fn a_permit_is_for_one_thing() {
    let view = View::rooted(MESH);
    let board = bucket("default", "board");
    let a = judge(&view, owner(&view), &ask(Point::Store, "write", board, &[]));
    assert_eq!(a.valid(), Validity::Once);
    let permit = a.clone().permit().expect("a yes");
    assert!(
        permit
            .spend("write", &bucket("default", "other"), NOW)
            .is_err()
    );
    let spent = a
        .permit()
        .and_then(|p| p.spend("write", &board, NOW))
        .expect("spent");
    assert_eq!(spent.action(), "write");
    let no = judge(
        &view,
        Caller::Anyone,
        &ask(Point::Store, "write", board, &[]),
    );
    assert!(no.permit().is_err());
}

/// A line's values are escaped, and a long resource is cut at a whole character.
#[test]
fn a_line_escapes_and_cuts() {
    let view = View::rooted(MESH);
    let a = judge(
        &view,
        owner(&view),
        &ask(
            Point::Store,
            "read",
            named(Some("default"), "bucket", "board", Some("a b=%é")),
            &[],
        ),
    );
    assert_eq!(
        a.line(),
        Some(
            "access yes point=store principal=user:owner#45871c0d8dfc3c54 action=read \
             resource=default/bucket/board/a%20b%3D%25%C3%A9 by=root\n"
        )
    );
    let long = "é".repeat(400);
    let a = judge(
        &view,
        owner(&view),
        &ask(
            Point::Store,
            "read",
            named(Some("default"), "bucket", "board", Some(&long)),
            &[],
        ),
    );
    let line = a.line().unwrap_or_default();
    assert!(line.len() <= 1_024, "{}", line.len());
    assert!(line.ends_with("%E2%80%A6 by=root cut=yes\n"), "{line}");
    assert!(line.contains("%C3%A9%E2%80%A6"), "cut at a whole character");
}

/// The standing grants are where today's openness is, and the owner may take each back.
#[test]
fn a_standing_grant_taken_back() {
    let mut view = View::rooted(MESH);
    let lan = [Fact::Via(Via::Lan)];
    let read = ask(Point::Store, "read", bucket("default", "board"), &lan);
    let a = judge(&view, Caller::Anyone, &read);
    assert!(a.line().is_some_and(|l| l.ends_with(&alloc::format!(
        "by={}\n",
        crate::model::hex16(&crate::view::standing_id(MESH, 5).0)
    ))));
    view.take_back(crate::view::standing_id(MESH, 5));
    assert!(!judge(&view, Caller::Anyone, &read).allowed());
}

/// A name moved to two things by name records that did not see each other names neither: the
/// owner, who may discover both, is told it is ambiguous; a visitor is told no more than that
/// no grant lets it.
#[test]
fn a_name_in_conflict() {
    let mut view = View::rooted(MESH);
    view.conflicting_name(
        "service",
        Some(view.default),
        "wiki",
        alloc::vec![id("wiki 1"), id("wiki 2")],
    );
    let invoke = ask(
        Point::Ingress,
        "invoke",
        service("default", "wiki"),
        &[Fact::Via(Via::Lan)],
    );
    assert_eq!(
        verdict(&judge(&view, owner(&view), &invoke)),
        "ambiguous one-name"
    );
    assert_eq!(
        verdict(&judge(&view, Caller::Anyone, &invoke)),
        "not-granted grant"
    );
}

/// A local grant: the node lets its meeting device ask its relay, and the line says `local`.
#[test]
fn a_local_grant() {
    let mut view = View::rooted(MESH);
    let meeting = view.service(pid("meeting"), view.system, "meeting");
    let relay = named(
        Some("system"),
        "destination",
        "https:relay.example:443",
        None,
    );
    let g = grant(
        &view,
        "local meeting",
        Subject::Principal(meeting),
        &[Action::Invoke],
        Target::Resource(resource(&view, &relay)),
    );
    view.local_grant(g);
    let a = judge(
        &view,
        Caller::Principal(meeting),
        &ask(Point::OutSide, "invoke", relay, &[]),
    );
    assert!(
        a.line().is_some_and(|l| l.ends_with(" by=local\n")),
        "{a:?}"
    );
    // The same destination in `default` is another resource.
    let elsewhere = named(
        Some("default"),
        "destination",
        "https:relay.example:443",
        None,
    );
    assert!(
        !judge(
            &view,
            Caller::Principal(meeting),
            &ask(Point::OutSide, "invoke", elsewhere, &[])
        )
        .allowed()
    );
}

/// Each code's word, HTTP status and S3 error, as `spec/hook.md`, section 4, tables them.
#[test]
fn each_code_on_each_protocol() {
    use crate::hook::{AskingOutcome, Code, Which, Why};
    let table = [
        (
            Code::NoCredential,
            "no-credential",
            403,
            ("AccessDenied", 403),
        ),
        (
            Code::BadCredential(Why::UnknownKey),
            "bad-credential",
            403,
            ("InvalidAccessKeyId", 403),
        ),
        (
            Code::BadCredential(Why::Signature),
            "bad-credential",
            403,
            ("SignatureDoesNotMatch", 403),
        ),
        (
            Code::BadCredential(Why::Clock),
            "bad-credential",
            403,
            ("RequestTimeTooSkewed", 403),
        ),
        (
            Code::BadCredential(Why::Malformed),
            "bad-credential",
            400,
            ("AuthorizationHeaderMalformed", 400),
        ),
        (Code::NotGranted, "not-granted", 403, ("AccessDenied", 403)),
        (
            Code::Condition(Which::Body),
            "condition",
            413,
            ("EntityTooLarge", 400),
        ),
        (
            Code::Condition(Which::Rate),
            "condition",
            429,
            ("SlowDown", 503),
        ),
        (
            Code::Condition(Which::Via),
            "condition",
            403,
            ("AccessDenied", 403),
        ),
        (Code::Ambiguous, "ambiguous", 403, ("AccessDenied", 403)),
        (
            Code::Asked(AskingOutcome::Refused),
            "asked",
            403,
            ("AccessDenied", 403),
        ),
        (
            Code::NoSuchAction,
            "no-such-action",
            403,
            ("AccessDenied", 403),
        ),
        (
            Code::Incomplete,
            "incomplete",
            503,
            ("ServiceUnavailable", 503),
        ),
    ];
    for (code, word, status, s3) in table {
        assert_eq!(
            (code.word(), code.status(), code.s3()),
            (word, status, s3),
            "{code:?}"
        );
    }
}

/// A grant that must be fresh (`spec/freshness.md`; rung W2e): Alice reads her bucket while her
/// box was in step with a member within the bound, and is refused `fresh` once it has not been
/// for longer, or never was; a grant that need not be fresh is answered alike throughout.
#[test]
fn a_fresh_grant_is_refused_on_a_box_cut_off_past_its_bound() {
    let mut view = bare(MESH);
    let alice = view.user(pid("alice"), "alice");
    let target = Target::Resource(resource(&view, &bucket("default", "board")));
    let mut g = grant(
        &view,
        "fresh",
        Subject::Principal(alice),
        &[Action::Read],
        target.clone(),
    );
    g.conditions.fresh = Some(60_000);
    view.grant(g);
    let read = ask(Point::Store, "read", bucket("default", "board"), &[]);
    let ctx = Context::of(Caller::Principal(alice));
    let at = |in_step: Option<Millis>| {
        let moment = crate::eval::Moment {
            now: NOW,
            in_step,
            tally: &Counts::default(),
        };
        verdict(&crate::eval::evaluate(&view, &ctx, &read, &moment))
    };
    assert_eq!(at(Some(NOW)), "yes");
    assert_eq!(at(Some(NOW - 60_000)), "yes", "at the bound itself");
    assert_eq!(at(Some(NOW - 60_001)), "condition fresh");
    assert_eq!(at(None), "condition fresh", "never in step");
    // The same grant, not fresh: what a box cut off still does.
    let mut durable = bare(MESH);
    let alice = durable.user(pid("alice"), "alice");
    let g = grant(
        &durable,
        "durable",
        Subject::Principal(alice),
        &[Action::Read],
        target,
    );
    durable.grant(g);
    let moment = crate::eval::Moment {
        now: NOW,
        in_step: None,
        tally: &Counts::default(),
    };
    let ctx = Context::of(Caller::Principal(alice));
    assert!(crate::eval::evaluate(&durable, &ctx, &read, &moment).allowed());
}

/// Through the machine's own loopback (decision 0092) a visitor reaches an app as from the LAN,
/// and no page of another site does, but for a link followed.
#[test]
fn an_app_is_for_its_own_pages_through_the_loopback() {
    use crate::hook::Page;

    let view = View::rooted(MESH);
    let asked = |action: &'static str, on: Named<'static>, facts: &[Fact<'_>]| {
        let a = judge(
            &view,
            Caller::Anyone,
            &ask(Point::Ingress, action, on, facts),
        );
        verdict(&a)
    };
    let visit = |method, page: Page<'_>| {
        let facts = [
            Fact::Via(Via::Loopback),
            Fact::Method(method),
            Fact::Page(page),
        ];
        asked("invoke", service("default", "board"), &facts)
    };
    let host = Page {
        host: b"noticeboard.localhost:47080",
        ..Page::default()
    };
    let by = |site: &'static str| Page {
        site: Some(site.as_bytes()),
        ..host
    };
    let from = |origin: &'static str| Page {
        origin: Some(origin.as_bytes()),
        ..host
    };

    // A program, which says nothing of a page; the person's own opening; the app's own page.
    assert_eq!(visit("POST", host), "yes");
    assert_eq!(visit("GET", by("none")), "yes");
    assert_eq!(visit("POST", by("same-origin")), "yes");
    assert_eq!(
        visit("POST", from("http://noticeboard.localhost:47080")),
        "yes"
    );
    // Another site's page: a form's post, whatever its browser says of it, and a frame.
    for site in ["cross-site", "same-site", "", "same-origin, none"] {
        assert_eq!(visit("POST", by(site)), "condition page", "{site}");
        assert_eq!(visit("GET", by(site)), "condition page", "{site}");
    }
    for origin in [
        "null",
        "https://noticeboard.localhost:47080",
        "http://noticeboard.localhost",
        "http://pages.localhost:47080",
        "http://noticeboard.localhost:47080.example.org",
    ] {
        assert_eq!(visit("POST", from(origin)), "condition page", "{origin}");
    }
    let navigate = |dest: &'static str| Page {
        mode: Some(b"navigate"),
        dest: Some(dest.as_bytes()),
        ..by("cross-site")
    };
    assert_eq!(visit("GET", navigate("document")), "yes", "a link followed");
    assert_eq!(visit("GET", navigate("iframe")), "condition page");
    assert_eq!(visit("POST", navigate("document")), "condition page");

    // The router must say what it knows of a page, wherever the loopback is; and the loopback
    // opens nothing but the apps.
    let bare = [Fact::Via(Via::Loopback)];
    assert_eq!(
        asked("invoke", service("default", "board"), &bare),
        "condition page"
    );
    let facts = [Fact::Via(Via::Loopback), Fact::Page(host)];
    assert_eq!(
        asked("read", bucket("default", "board"), &facts),
        "condition via"
    );
    // From the LAN nothing is asked of a page yet; what is stated counts.
    let lan = [Fact::Via(Via::Lan)];
    assert_eq!(asked("invoke", service("default", "board"), &lan), "yes");
    let lan = [Fact::Via(Via::Lan), Fact::Page(by("cross-site"))];
    assert_eq!(
        asked("invoke", service("default", "board"), &lan),
        "condition page"
    );
}
