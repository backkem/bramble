//! A call let, asked about again, and taken back (decision 0084): an app's own kind, `line` of
//! the service `operator`, and its action `call`; and what lasts ([`Fact::Lasts`]).
//!
//! The records of it are golden vectors, `tests/vectors/calls.txt`, for the checks outside this
//! crate that need a grant: nothing public makes one until rungs W4 and W5.
//! `BRAMBLE_ACCESS_VECTORS=write cargo test -p bramble-access --lib calls` writes the file again.

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr};

use super::adapters::{Boxes, asking, boxes, handed_by_a};
use super::fixture::{Key, Mesh, T0};
use super::{Counts, NOW, ask, bare, grant, judge, judge_with, named, pid, resource, rid};
use crate::hook::{
    Addresses, Answer, Ask, Core, Fact, Instance, InstanceName, Issuer, Millis, Named, Point, Port,
    Validity,
};
use crate::model::{
    Action, Caller, Conditions, Context, Delegation, GrantTerms, Kind, RecordId, Resource,
    ResourceId, Subject, Target, hex,
};
use crate::record::{SubjectText, Who};
use crate::view::{named_service_id, scope_id};

extern crate std;

const FILE: &str = include_str!("../../tests/vectors/calls.txt");

const OWNER: [u8; 32] = [0xca; 32];
const NODE: [u8; 32] = [0xcb; 32];
const NONCE: [u8; 32] = [0xcc; 32];

fn line() -> Named<'static> {
    named(Some("default"), "operator.line", "main", None)
}

fn port(n: u8) -> Port {
    Port::Address(IpAddr::V4(Ipv4Addr::new(10, 0, 0, n)))
}

/// The records of a mesh of one box whose service `caller` may `call` the operator's line, by the
/// name each has in the file.
fn records() -> Vec<(&'static str, Vec<u8>)> {
    let mut m = Mesh::founded(OWNER, NONCE);
    let mesh = m.id();
    let node = Key::from_seed(NODE);
    let parents = m.heads();
    let membership = m
        .owner()
        .membership(crate::hook::Sign::public(&node), None, &parents);
    m.add(membership.clone());
    let default = scope_id(mesh, "default");
    let of = |name| named_service_id(mesh, default, name);
    let target = Target::Resource(Resource {
        scope: Some(default),
        kind: Kind::App {
            service: of("operator"),
            word: String::from("line"),
        },
        id: ResourceId::Text(String::from("main")),
        sub: None,
    });
    let let_call = |until| {
        let heads = m.heads();
        let bytes = m.owner().grant(
            SubjectText::Who(Who::local(of("caller"))),
            &[Action::Own(String::from("call"))],
            target.clone(),
            Conditions {
                until,
                ..Conditions::default()
            },
            GrantTerms::default(),
            &heads,
        );
        (bytes, heads)
    };
    let (ends, _) = let_call(Some(T0 + 4));
    let (grant, _) = let_call(None);
    let id = m.add(grant.clone());
    alloc::vec![
        ("owner-secret", OWNER.to_vec()),
        ("node-secret", NODE.to_vec()),
        ("mesh", mesh.0.to_vec()),
        ("seed", m.seed.bytes.clone()),
        ("membership", membership),
        ("grant", grant),
        ("grant-id", id.0.to_vec()),
        ("grant-until", ends),
    ]
}

fn text() -> String {
    let mut out = String::from(
        "# A mesh of one box whose service `caller` of `default` may `call` the line `main` of the\n\
         # service `operator` there: what each is, then its bytes. Made-up keys.\n\
         # `grant-until` is the same grant, which ends four seconds after 2027-01-01T00:00:00Z.\n",
    );
    for (name, bytes) in records() {
        out.push_str(&format!("{name} {}\n", hex(&bytes)));
    }
    out
}

#[test]
fn the_records_of_a_call_are_the_files() {
    let made = text();
    if std::env::var_os("BRAMBLE_ACCESS_VECTORS").is_some_and(|v| v == "write") {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/calls.txt");
        std::fs::write(path, &made).unwrap();
        return;
    }
    assert_eq!(FILE.replace('\r', ""), made);
}

fn bytes(name: &str) -> Vec<u8> {
    let mut all = records().into_iter();
    all.find(|(n, _)| *n == name).unwrap().1
}

/// The box: its operator at .1, its caller at .2, and the records of `names`.
fn the_box(names: &[&str]) -> Core {
    let mesh = Mesh::founded(OWNER, NONCE).id();
    let node = Box::new(Key::from_seed(NODE));
    let mut core = Core::new(mesh, node, Addresses::new([]), 0);
    for name in names {
        core.insert(&bytes(name)).unwrap();
    }
    for (n, name) in [(1, "operator"), (2, "caller"), (3, "stranger")] {
        let instance = Instance::new(InstanceName::new(name).unwrap(), "default", name)
            .unwrap()
            .at(port(n));
        core.started(instance, [n; 32]);
    }
    core
}

fn call(core: &mut Core, from: u8, now: Millis) -> Answer {
    let facts = [Fact::Port(port(from)), Fact::Lasts];
    core.ask(
        now,
        &Ask {
            point: Point::Between,
            evidence: &[],
            handed: None,
            action: "call",
            resource: line(),
            facts: &facts,
        },
    )
}

/// No standing grant covers an app's own kind: without a grant of its own a line is closed to
/// everyone but the owner, whatever it is asked through.
#[test]
fn a_line_is_closed_until_a_grant_opens_it() {
    let mut core = the_box(&["seed", "membership"]);
    let no = call(&mut core, 2, NOW);
    assert!(!no.allowed());
    assert_eq!(no.principal(), None);
    let refusal = no.refusal().unwrap();
    assert_eq!((refusal.status(), refusal.missing()), (403, "grant"));
    // A line that is not there reads the same but for its name.
    let mut other = ask(Point::Between, "call", line(), &[]);
    other.resource.id = crate::hook::NamedId::Text("none");
    let nowhere = core.ask(NOW, &other);
    assert_eq!(nowhere.refusal().unwrap().status(), 403);
}

#[test]
fn a_call_is_let_asked_about_again_and_taken_back() {
    let mut core = the_box(&["seed", "membership", "grant"]);
    let yes = call(&mut core, 2, NOW);
    assert!(yes.allowed(), "{:?}", yes.line());
    assert_eq!(yes.valid(), Validity::Until(NOW + 10_000));
    let who = yes.principal().unwrap();
    assert_eq!(
        (who.kind(), who.scope(), who.name()),
        ("service", Some("default"), Some("caller"))
    );
    let shown = format!("principal=service:default/caller#{} ", who.id());
    assert!(yes.line().unwrap().contains(&shown));
    // Another service of the scope may not, though it may call every service there (G7).
    assert!(!call(&mut core, 3, NOW).allowed());

    // Taken back: the next asking is a no.
    let id = RecordId(bytes("grant-id").try_into().unwrap());
    let owner = Key::from_seed(OWNER);
    let back = Issuer::owner(core.mesh(), &owner).taking_back(&[id], &core.heads());
    core.insert(&back).unwrap();
    let no = call(&mut core, 2, NOW + 10_000);
    assert_eq!(no.refusal().unwrap().missing(), "grant");
}

/// What lasts is let for at most ten seconds, and never past the end of the grant; a yes past its
/// time starts nothing.
#[test]
fn a_yes_that_lasts_ends_with_its_grant() {
    let mut core = the_box(&["seed", "membership", "grant-until"]);
    let yes = call(&mut core, 2, NOW);
    assert_eq!(yes.valid(), Validity::Until((T0 + 4) * 1_000));
    let spend = |a: &Answer, now| a.clone().permit().unwrap().spend("call", &line(), now);
    let spent = spend(&yes, NOW + 3_999).unwrap();
    assert_eq!(spent.until(), Some(NOW + 4_000));
    assert!(spend(&yes, NOW + 4_000).is_err());
    let no = call(&mut core, 2, NOW + 4_000);
    assert!(
        no.refusal()
            .unwrap()
            .words()
            .contains("the grant has ended")
    );
}

/// A point that does not say that a thing lasts gets a yes for once, as ever; spent, it says so.
#[test]
fn a_yes_for_once_starts_nothing_that_lasts() {
    let mut core = the_box(&["seed", "membership", "grant"]);
    let facts = [Fact::Port(port(2))];
    let yes = core.ask(NOW, &ask(Point::Between, "call", line(), &facts));
    assert_eq!(yes.valid(), Validity::Once);
    let spent = yes.permit().unwrap().spend("call", &line(), NOW).unwrap();
    assert_eq!(spent.until(), None);
}

/// Every record a yes rests on counts: in a delegated one the caller's grant, the user's and the
/// delegation.
#[test]
fn the_earliest_end_of_all_it_rests_on() {
    let lasts = [Fact::Lasts];
    let photos = named(Some("default"), "bucket", "photos", None);
    let read = ask(Point::Store, "read", photos, &lasts);
    let root = bare(super::MESH);
    let owner = Caller::Principal(root.principal(root.owner));
    let yes = judge(&root, owner, &read);
    assert_eq!(yes.valid(), Validity::Until(NOW + 10_000));

    let s = NOW / 1_000;
    for (a, b, d, least) in [(3, 5, 7, 3), (7, 3, 5, 3), (7, 5, 3, 3), (70, 50, 30, 10)] {
        let mut view = bare(super::MESH);
        let alice = view.user(pid("alice"), "alice");
        let agent = view.service(pid("agent"), view.default, "agent");
        let target = Target::Resource(resource(&view, &photos));
        for (tag, who, until) in [("a", alice, a), ("b", agent, b)] {
            let subject = Subject::Principal(who);
            let mut g = grant(&view, tag, subject, &[Action::Read], target.clone());
            g.conditions.until = Some(s + until);
            view.grant(g);
        }
        view.delegation(Delegation {
            id: rid("d"),
            issuer: alice,
            audience: agent,
            actions: BTreeSet::from([Action::Read]),
            target,
            until: s + d,
            conditions: Conditions::default(),
            terms: GrantTerms::default(),
            under: None,
        });
        let ctx = Context {
            caller: Caller::Principal(agent),
            instance: None,
            on_behalf_of: Some(alice),
            delegation: Some(rid("d")),
        };
        let yes = judge_with(&view, &ctx, &read, NOW, &Counts::default());
        let until = NOW + least * 1_000;
        assert_eq!(yes.valid(), Validity::Until(until), "{:?}", yes.line());
    }
}

/// A context handed on, too: nothing it says who asks for lasts past its 60 s.
#[test]
fn the_end_of_the_context_that_says_who_asks() {
    let Boxes { e, mut a, mut b } = boxes();
    let pages = Instance::new(InstanceName::new("pages-1").unwrap(), "default", "pages");
    b.started(pages.unwrap().at(port(5)), [0x54; 32]);
    let handed = handed_by_a(&mut a, &e.alice_key, "pages-1", [0xc1; 16], &e.node_b);
    let album = named(Some("photos"), "bucket", "album", None);
    let facts = [Fact::Port(port(5)), Fact::Lasts];
    for (at, until) in [(1_000, 11_000), (55_000, 60_000)] {
        let ask = asking(Point::AppObjects, &[], Some(&handed), "read", album, &facts);
        let yes = b.ask(NOW + at, &ask);
        assert_eq!(
            yes.valid(),
            Validity::Until(NOW + until),
            "{:?}",
            yes.line()
        );
        assert_eq!(yes.principal().unwrap().kind(), "user");
    }
}
