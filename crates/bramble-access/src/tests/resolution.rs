//! Resolution (`spec/records.md`, section 7) and the model's law 7, "seen stays, unseen falls":
//! the readable cases of section 9, item 7, then laws over record sets drawn at random.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use proptest::prelude::*;

use super::fixture::{Key, Mesh, heads};
use super::{ask, judge, named};
use crate::hook::{Point, Sign};
use crate::make::Issuer;
use crate::model::{
    Action, Caller, Conditions, GrantTerms, Kind, MeshId, PrincipalId, RecordId, SystemKind, Target,
};
use crate::record::{RecordKind, SubjectText, Who};
use crate::resolve::{Conflict, Resolution, bound_key, resolve};
use crate::set::{RecordSet, Refused};
use crate::view::node_id;

/// A user the owner states and gives a key.
pub(super) struct User {
    pub(super) id: PrincipalId,
    pub(super) key: Key,
}

impl User {
    pub(super) fn issuer<'a>(&'a self, m: &Mesh) -> Issuer<'a> {
        Issuer {
            mesh: m.id(),
            id: self.id,
            key: &self.key,
        }
    }

    pub(super) fn who(&self) -> Who {
        Who::local(self.id)
    }
}

/// States user `name` and binds the key of tag `name` to it.
pub(super) fn user(m: &mut Mesh, name: &str) -> User {
    let s = m
        .owner()
        .statement(SystemKind::User, None, name, false, &m.heads());
    let id = PrincipalId(m.add(s).0);
    let key = Key::of(name);
    let b = m.owner().binding(id, key.public(), None, &m.heads());
    m.add(b);
    User { id, key }
}

fn buckets(m: &Mesh) -> Target {
    Target::KindIn(m.seed.default, Kind::System(SystemKind::Bucket))
}

fn users_kind() -> Target {
    Target::Kind(Kind::System(SystemKind::User))
}

/// A plain grant.
fn grant(
    by: &Issuer<'_>,
    to: SubjectText,
    actions: &[Action],
    target: Target,
    on: &[RecordId],
) -> Vec<u8> {
    by.grant(
        to,
        actions,
        target,
        Conditions::default(),
        GrantTerms::default(),
        on,
    )
}

/// One of section 9's readable cases: a mesh, the records it adds, what is effective.
pub(super) struct Case {
    pub(super) what: &'static str,
    pub(super) mesh: Mesh,
    /// The records of the case, after the users' statements and bindings, with what each is.
    pub(super) named: Vec<(&'static str, RecordId)>,
}

impl Case {
    pub(super) fn resolution(&self) -> Resolution {
        self.mesh.set.resolution()
    }

    pub(super) fn id(&self, what: &str) -> RecordId {
        self.named
            .iter()
            .find(|(w, _)| *w == what)
            .map(|(_, id)| *id)
            .unwrap()
    }

    pub(super) fn effective(&self, what: &str) -> bool {
        self.resolution().effective.contains(&self.id(what))
    }
}

/// A taking back that saw a grant made under what it ends, and one that did not.
pub(super) fn saw_and_did_not() -> Case {
    let mut m = Mesh::fixed();
    let alice = user(&mut m, "alice");
    let bob = user(&mut m, "bob");
    let carol = user(&mut m, "carol");
    let b = buckets(&m);
    let g_alice = m.add(grant(
        &m.owner(),
        SubjectText::Who(alice.who()),
        &[Action::Read, Action::Grant],
        b.clone(),
        &m.heads(),
    ));
    let g_bob = m.add(grant(
        &alice.issuer(&m),
        SubjectText::Who(bob.who()),
        &[Action::Read],
        b.clone(),
        &m.heads(),
    ));
    let on = m.heads();
    let t = m.add(m.owner().taking_back(&[g_alice], &on));
    let g_carol = m.add(grant(
        &alice.issuer(&m),
        SubjectText::Who(carol.who()),
        &[Action::Read],
        b,
        &on,
    ));
    Case {
        what: "the owner takes back alice's grant having seen her grant to bob, not her grant to carol",
        mesh: m,
        named: alloc::vec![
            (
                "grant: alice may read and grant the buckets of default",
                g_alice
            ),
            ("grant by alice: bob may read them", g_bob),
            (
                "taking back by the owner of alice's grant, on the grant to bob",
                t
            ),
            (
                "grant by alice: carol may read them, concurrent with the taking back",
                g_carol
            ),
        ],
    }
}

/// Two users each holding `manage` on users from the owner; bob's first key bound by the owner,
/// alice's by bob, bob's second by alice.
struct Mutual {
    m: Mesh,
    alice: User,
    bob: User,
    bob2: Key,
    named: Vec<(&'static str, RecordId)>,
}

fn mutual(alice_by_carol: bool, tag: &str) -> Mutual {
    let mut m = Mesh::fixed();
    let mut named = Vec::new();
    let stated = |m: &mut Mesh, name: &str| {
        let s = m
            .owner()
            .statement(SystemKind::User, None, name, false, &m.heads());
        PrincipalId(m.add(s).0)
    };
    let alice_id = stated(&mut m, "alice");
    let bob_id = stated(&mut m, "bob");
    let alice = User {
        id: alice_id,
        key: Key::of(&format!("alice {tag}")),
    };
    let bob = User {
        id: bob_id,
        key: Key::of(&format!("bob {tag}")),
    };
    let bob2 = Key::of(&format!("bob's second {tag}"));
    if alice_by_carol {
        // Alice holds `manage` on users from carol, who holds it from the owner: rank 2.
        let carol = user(&mut m, "carol");
        m.add(grant(
            &m.owner(),
            SubjectText::Who(carol.who()),
            &[Action::Manage, Action::Grant],
            users_kind(),
            &m.heads(),
        ));
        let g = m.add(grant(
            &carol.issuer(&m),
            SubjectText::Who(alice.who()),
            &[Action::Manage],
            users_kind(),
            &m.heads(),
        ));
        named.push(("grant by carol: alice may manage users", g));
    } else {
        let g = m.add(grant(
            &m.owner(),
            SubjectText::Who(alice.who()),
            &[Action::Manage],
            users_kind(),
            &m.heads(),
        ));
        named.push(("grant: alice may manage users", g));
    }
    let g = m.add(grant(
        &m.owner(),
        SubjectText::Who(bob.who()),
        &[Action::Manage],
        users_kind(),
        &m.heads(),
    ));
    named.push(("grant: bob may manage users", g));
    let b1 = m.add(
        m.owner()
            .binding(bob.id, bob.key.public(), None, &m.heads()),
    );
    named.push(("binding by the owner: bob's first key", b1));
    let ba = m.add(
        bob.issuer(&m)
            .binding(alice.id, alice.key.public(), None, &m.heads()),
    );
    named.push(("binding by bob: alice's key", ba));
    let bb = m.add(
        alice
            .issuer(&m)
            .binding(bob.id, bob2.public(), None, &m.heads()),
    );
    named.push(("binding by alice: bob's second key", bb));
    Mutual {
        m,
        alice,
        bob,
        bob2,
        named,
    }
}

/// Two concurrent takings back of different rank: the owner's (0) is first, whatever the ids.
/// The keys' tag is the first for which alice's taking back has the lower id, so that rank, not
/// the id, decides.
pub(super) fn different_rank() -> Case {
    let (m, _, mut named, t_owner, t_alice) = (0u32..)
        .map(|tag| {
            let Mutual {
                mut m,
                alice,
                named,
                ..
            } = mutual(false, &format!("rank {tag}"));
            let on = m.heads();
            let t_owner = m.add(m.owner().taking_back(&[named[3].1], &on));
            let t_alice = m.add(alice.issuer(&m).taking_back(&[named[4].1], &on));
            (m, alice, named, t_owner, t_alice)
        })
        .find(|(.., t_owner, t_alice)| t_alice < t_owner)
        .unwrap();
    named.push(("taking back by the owner (rank 0) of alice's key", t_owner));
    named.push((
        "taking back by alice (rank 1) of bob's second key, concurrent",
        t_alice,
    ));
    Case {
        what: "the owner ends alice's key and alice ends bob's second key, neither seeing the other",
        mesh: m,
        named,
    }
}

/// Two concurrent takings back of equal rank, each ending the key the other is signed with: the
/// lower record id is first, and the other is not applied.
pub(super) fn equal_rank(tag: &str) -> Case {
    let Mutual {
        mut m,
        alice,
        bob,
        bob2,
        mut named,
    } = mutual(false, tag);
    let on = m.heads();
    let ba = named[3].1;
    let bb = named[4].1;
    let t_alice = m.add(alice.issuer(&m).taking_back(&[bb], &on));
    let as_bob2 = Issuer {
        mesh: m.id(),
        id: bob.id,
        key: &bob2,
    };
    let t_bob = m.add(as_bob2.taking_back(&[ba], &on));
    named.push(("taking back by alice (rank 1) of bob's second key", t_alice));
    named.push((
        "taking back by bob (rank 1), signed with that key, of alice's key",
        t_bob,
    ));
    Case {
        what: "alice and bob, of equal rank, each end the key the other signs with, unseen",
        mesh: m,
        named,
    }
}

/// One key bound to two principals by bindings that did not see each other.
pub(super) fn bound_twice() -> Case {
    let mut m = Mesh::fixed();
    let alice = user(&mut m, "alice");
    let bob = user(&mut m, "bob");
    let k = Key::of("one key");
    let on = m.heads();
    let b1 = m.add(m.owner().binding(alice.id, k.public(), None, &on));
    let b2 = m.add(m.owner().binding(bob.id, k.public(), None, &on));
    Case {
        what: "one key bound to alice and to bob, unseen: it counts for neither",
        mesh: m,
        named: alloc::vec![
            ("binding: the key to alice", b1),
            ("binding: the same key to bob, concurrent", b2),
        ],
    }
}

/// One name moved to two things by name records that did not see each other, then once more by
/// one that saw both.
pub(super) fn named_twice() -> Case {
    let mut m = Mesh::fixed();
    let alice = user(&mut m, "alice");
    let bob = user(&mut m, "bob");
    let on = m.heads();
    let n1 = m.add(
        m.owner()
            .name(SystemKind::User, None, "pal", alice.id.0, &on),
    );
    let n2 = m.add(m.owner().name(SystemKind::User, None, "pal", bob.id.0, &on));
    Case {
        what: "the name pal moved to alice and to bob, unseen: it names neither",
        mesh: m,
        named: alloc::vec![
            ("name: pal to alice", n1),
            ("name: pal to bob, concurrent", n2),
        ],
    }
}

/// One sealing key stated by two principals, alice and bob, by sealing keys that did not see each
/// other.
pub(super) fn sealed_twice() -> Case {
    let mut m = Mesh::fixed();
    let alice = user(&mut m, "alice");
    let bob = user(&mut m, "bob");
    let on = m.heads();
    let a = m.add(alice.issuer(&m).sealing_key(ONE_SEALING_KEY, &on));
    let b = m.add(bob.issuer(&m).sealing_key(ONE_SEALING_KEY, &on));
    Case {
        what: "one sealing key stated by alice and by bob, unseen: it is used for neither",
        mesh: m,
        named: alloc::vec![
            ("sealing key: alice's", a),
            ("sealing key: the same key, bob's, concurrent", b),
        ],
    }
}

/// The X25519 key [`sealed_twice`] states twice.
const ONE_SEALING_KEY: [u8; 32] = [0x5e; 32];

/// A node's key ended (section 7, "Ended keys"): the owner admits box x and takes it back, while
/// node a, which saw neither, admits x's key by an invite of its own. The taking back ends x's
/// key, so a's admission falls though a is a member and the taking back never saw it.
pub(super) fn ended_key() -> Case {
    let mut m = Mesh::fixed();
    let a = Key::of("node a");
    let x = Key::of("box x");
    let mesh = m.id();
    let ma = m.add(m.owner().membership(a.public(), None, &m.heads()));
    let on = m.heads();
    let mx = m.add(m.owner().membership(x.public(), None, &on));
    let t = m.add(m.owner().taking_back(&[mx], &[mx]));
    let by_a = Issuer::node(mesh, &a);
    let invite = by_a.invite([0xe0; 16], &on);
    let again = m.add(by_a.membership(x.public(), Some(invite), &on));
    Case {
        what: "the owner admits box x and takes it back; node a admits x's key, seeing neither",
        mesh: m,
        named: alloc::vec![
            ("membership grant by the owner: node a", ma),
            ("membership grant by the owner: box x", mx),
            ("taking back by the owner of box x's membership", t),
            (
                "membership grant by node a: box x's key again, concurrent: its key is ended",
                again
            ),
        ],
    }
}

/// Section 9, item 7, case h: a box leaves for good (section 6, rule 4, "its own key").
pub(super) fn left_for_good() -> Case {
    let mut m = Mesh::fixed();
    let a = Key::of("node a");
    let b = Key::of("node b");
    let mesh = m.id();
    let ma = m.add(m.owner().membership(a.public(), None, &m.heads()));
    let by_a = Issuer::node(mesh, &a);
    let on = m.heads();
    let mb = m.add(by_a.membership(b.public(), Some(by_a.invite([0xe1; 16], &on)), &on));
    let t = m.add(by_a.taking_back(&[ma], &[mb]));
    Case {
        what: "the owner admits node a, node a admits node b, node a takes back its own membership",
        mesh: m,
        named: alloc::vec![
            ("membership grant by the owner: node a", ma),
            (
                "membership grant by node a: node b, seen by its leaving",
                mb
            ),
            (
                "taking back by node a of its own membership, signed by its key",
                t
            ),
        ],
    }
}

/// Section 6, rule 8, and section 7, "Ended keys": a key taken back is never bound or admitted
/// again, seen or not, the owner included; a new key is the way back.
#[test]
fn an_ended_key_stays_ended() {
    let mut c = ended_key();
    let res = c.resolution();
    let x = Key::of("box x");
    let mesh = c.mesh.id();
    assert!(
        res.applied
            .contains(&c.id("taking back by the owner of box x's membership"))
    );
    assert!(
        !c.effective("membership grant by node a: box x's key again, concurrent: its key is ended")
    );
    assert!(!res.view.members.contains(&node_id(mesh, &x.public())));
    assert!(res.ended_keys.contains(&x.public()));
    // Seen: refused at insert, by a member and by the owner.
    let a = Key::of("node a");
    let by_a = Issuer::node(mesh, &a);
    let heads = c.mesh.heads();
    let invite = by_a.invite([0xe1; 16], &heads);
    let by_node = by_a.membership(x.public(), Some(invite), &heads);
    assert_eq!(c.mesh.refuse(&by_node), Refused::EndedKey);
    let by_owner = c.mesh.owner().membership(x.public(), None, &heads);
    assert_eq!(c.mesh.refuse(&by_owner), Refused::EndedKey);
    // The way back: a new key, a new node.
    let x2 = Key::of("box x, its new key");
    c.mesh
        .add(c.mesh.owner().membership(x2.public(), None, &heads));
    assert!(
        c.mesh
            .set
            .resolution()
            .view
            .members
            .contains(&node_id(mesh, &x2.public()))
    );

    // A credential: alice's key taken back is bound to no one again; a new key is hers.
    let mut m = Mesh::fixed();
    let alice = user(&mut m, "alice");
    let binding = m
        .set
        .canonical()
        .find(|h| h.record.kind == crate::record::RecordKind::Binding)
        .map(|h| h.record.id)
        .unwrap();
    m.add(m.owner().taking_back(&[binding], &m.heads()));
    let again = m
        .owner()
        .binding(alice.id, alice.key.public(), None, &m.heads());
    assert_eq!(m.refuse(&again), Refused::EndedKey);
    let bob = m
        .owner()
        .statement(SystemKind::User, None, "bob", false, &m.heads());
    let bob = PrincipalId(m.add(bob).0);
    let to_bob = m.owner().binding(bob, alice.key.public(), None, &m.heads());
    assert_eq!(m.refuse(&to_bob), Refused::EndedKey);
    let new = Key::of("alice's new key");
    m.add(m.owner().binding(alice.id, new.public(), None, &m.heads()));
    assert_eq!(
        m.set
            .resolution()
            .keys
            .get(&new.public())
            .map(|k| k.principal),
        Some(alice.id)
    );
}

/// Section 6, rule 4: a node already a member is not admitted again, by a member or the owner.
#[test]
fn a_member_is_not_admitted_again() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let a = Key::of("node a");
    let b = Key::of("node b");
    m.add(m.owner().membership(a.public(), None, &m.heads()));
    m.add(m.owner().membership(b.public(), None, &m.heads()));
    let by_a = Issuer::node(mesh, &a);
    let heads = m.heads();
    let invite = by_a.invite([0xe2; 16], &heads);
    let again = by_a.membership(b.public(), Some(invite), &heads);
    assert_eq!(m.refuse(&again), Refused::Authority);
    let again = m.owner().membership(b.public(), None, &heads);
    assert_eq!(m.refuse(&again), Refused::Authority);
}

fn reads(c: &Case, who: PrincipalId) -> bool {
    let res = c.resolution();
    let a = ask(
        Point::Store,
        "read",
        named(Some("default"), "bucket", "photos", None),
        &[],
    );
    judge(&res.view, Caller::Principal(res.view.principal(who)), &a).allowed()
}

#[test]
fn seen_stays_unseen_falls() {
    let c = saw_and_did_not();
    let res = c.resolution();
    assert!(
        res.ended
            .contains(&c.id("grant: alice may read and grant the buckets of default"))
    );
    assert!(c.effective("grant by alice: bob may read them"));
    assert!(!c.effective("grant by alice: carol may read them, concurrent with the taking back"));
    let sub = |what| match c.mesh.set.get(&c.id(what)).unwrap().record.claims.sub {
        Some(SubjectText::Who(w)) => w.id,
        other => panic!("{other:?}"),
    };
    assert!(reads(&c, sub("grant by alice: bob may read them")));
    assert!(!reads(
        &c,
        sub("grant by alice: carol may read them, concurrent with the taking back")
    ));
}

#[test]
fn the_lower_rank_is_applied_first() {
    let c = different_rank();
    let res = c.resolution();
    let owner = c.id("taking back by the owner (rank 0) of alice's key");
    let alice = c.id("taking back by alice (rank 1) of bob's second key, concurrent");
    assert!(alice < owner);
    assert_eq!(res.applied, alloc::vec![owner]);
    assert!(!c.effective("binding by bob: alice's key"));
    assert!(c.effective("binding by alice: bob's second key"));
}

/// Of equal rank, unseen by each other, both are applied whatever their ids (both fall): each
/// ends the key the other signs with.
#[test]
fn of_equal_rank_both_are_applied() {
    for tag in ["", "1", "2", "3"] {
        let c = equal_rank(tag);
        let res = c.resolution();
        let a = c.id("taking back by alice (rank 1) of bob's second key");
        let b = c.id("taking back by bob (rank 1), signed with that key, of alice's key");
        assert_eq!(res.applied, alloc::vec![a.min(b), a.max(b)], "tag {tag}");
        assert!(!c.effective("binding by bob: alice's key"), "tag {tag}");
        assert!(
            !c.effective("binding by alice: bob's second key"),
            "tag {tag}"
        );
    }
}

#[test]
fn a_key_bound_twice_unseen_counts_for_neither() {
    let mut c = bound_twice();
    let res = c.resolution();
    let k = Key::of("one key");
    assert!(
        c.effective("binding: the key to alice")
            && c.effective("binding: the same key to bob, concurrent")
    );
    assert!(!res.view.keys.contains_key(&k.public()) && res.twice.contains(&k.public()));
    assert!(matches!(res.conflicts.first(), Some(Conflict::Key { .. })));
    let alice = PrincipalId(
        c.mesh
            .set
            .canonical()
            .find(|h| {
                h.record
                    .claims
                    .stated
                    .as_ref()
                    .is_some_and(|s| s.name == "alice")
            })
            .unwrap()
            .record
            .id
            .0,
    );
    let as_alice = Issuer {
        mesh: c.mesh.id(),
        id: alice,
        key: &k,
    };
    let g = grant(
        &as_alice,
        SubjectText::Anyone,
        &[Action::Read],
        buckets(&c.mesh),
        &c.mesh.heads(),
    );
    assert_eq!(c.mesh.refuse(&g), Refused::NotIssuers);
    // And a third binding of it, having seen both, is refused: the key is bound.
    let third = c
        .mesh
        .owner()
        .binding(alice, k.public(), None, &c.mesh.heads());
    assert_eq!(c.mesh.refuse(&third), Refused::SecondKey);
    let line = res.conflicts.first().unwrap().line();
    assert!(line.starts_with("access conflict key="), "{line}");
}

#[test]
fn a_sealing_key_stated_by_two_principals_unseen_is_used_for_neither() {
    let mut c = sealed_twice();
    let res = c.resolution();
    assert!(
        c.effective("sealing key: alice's")
            && c.effective("sealing key: the same key, bob's, concurrent")
    );
    assert!(res.view.sealing.is_empty(), "{:?}", res.view.sealing);
    let Some(Conflict::Sealing { key, principals }) = res.conflicts.first() else {
        panic!("{:?}", res.conflicts);
    };
    let alice = User {
        id: stated(&c, "alice"),
        key: Key::of("alice"),
    };
    let bob = stated(&c, "bob");
    assert_eq!(
        (*key, principals.clone()),
        (ONE_SEALING_KEY, BTreeSet::from([alice.id, bob]))
    );
    let line = res.conflicts.first().unwrap().line();
    assert!(line.starts_with("access conflict sealing="), "{line}");
    // A third principal stating it, having seen both, is refused; so is alice stating it again.
    let carol = user(&mut c.mesh, "carol");
    let on = c.mesh.heads();
    let third = carol.issuer(&c.mesh).sealing_key(ONE_SEALING_KEY, &on);
    assert_eq!(c.mesh.refuse(&third), Refused::SecondKey);
    let again = alice.issuer(&c.mesh).sealing_key(ONE_SEALING_KEY, &on);
    assert_eq!(c.mesh.refuse(&again), Refused::SecondKey);
    // Alice replaces hers: the key is bob's alone, and used; alice's new one is hers.
    let other = [0x6f; 32];
    c.mesh.add(alice.issuer(&c.mesh).sealing_key(other, &on));
    let res = c.resolution();
    let used: Vec<(PrincipalId, [u8; 32])> = res
        .view
        .sealing
        .iter()
        .map(|((p, _), x)| (*p, *x))
        .collect();
    assert_eq!(used.len(), 2, "{used:?}");
    assert!(used.contains(&(bob, ONE_SEALING_KEY)) && used.contains(&(alice.id, other)));
    assert!(res.conflicts.is_empty(), "{:?}", res.conflicts);
    // Bob's in effect, alice stating it now, having seen it, is refused (rule 6).
    let on = c.mesh.heads();
    let seen = alice.issuer(&c.mesh).sealing_key(ONE_SEALING_KEY, &on);
    assert_eq!(c.mesh.refuse(&seen), Refused::SecondKey);
}

/// The principal a case's owner stated under `name`.
fn stated(c: &Case, name: &str) -> PrincipalId {
    let id = c
        .mesh
        .set
        .canonical()
        .find(|h| {
            h.record
                .claims
                .stated
                .as_ref()
                .is_some_and(|s| s.name == name)
        })
        .map(|h| h.record.id.0);
    PrincipalId(id.unwrap_or_default())
}

#[test]
fn a_name_moved_twice_unseen_names_neither_until_moved_again() {
    let mut c = named_twice();
    let res = c.resolution();
    let key = (String::from("user"), None, String::from("pal"));
    assert_eq!(res.view.names.get(&key).map(Vec::len), Some(2));
    assert!(matches!(res.conflicts.first(), Some(Conflict::Name { .. })));
    let alice = res
        .view
        .names
        .get(&(String::from("user"), None, String::from("alice")))
        .unwrap()[0];
    let again = c
        .mesh
        .owner()
        .name(SystemKind::User, None, "pal", alice, &c.mesh.heads());
    c.mesh.add(again);
    let res = c.mesh.set.resolution();
    assert_eq!(res.view.names.get(&key), Some(&alloc::vec![alice]));
    assert!(res.conflicts.is_empty());
}

// ---------------------------------------------------------------------------------------------
// Drawn record sets.

/// One step of a drawn record set.
#[derive(Clone, Debug)]
struct Op {
    kind: u8,
    a: u8,
    b: u8,
    c: u8,
    parents: u16,
}

fn op() -> impl Strategy<Value = Op> {
    (0u8..6, any::<u8>(), any::<u8>(), any::<u8>(), any::<u16>()).prop_map(
        |(kind, a, b, c, parents)| Op {
            kind,
            a,
            b,
            c,
            parents,
        },
    )
}

/// A drawn record set: three users, then grants, bindings, sealing keys and takings back by the
/// owner and the users on parents drawn from what came before; what is refused is left out.
struct Drawn {
    mesh: MeshId,
    records: Vec<Vec<u8>>,
    set: RecordSet,
}

fn draw(ops: &[Op], takings_back: bool) -> Drawn {
    let mut m = Mesh::fixed();
    let users: Vec<User> = ["u0", "u1", "u2"].iter().map(|n| user(&mut m, n)).collect();
    let targets = [
        buckets(&m),
        Target::Kind(Kind::System(SystemKind::Bucket)),
        users_kind(),
    ];
    let words = [Action::Read, Action::Write, Action::Manage, Action::Grant];
    // u0 holds what it may give from the owner, u1 from u0; u2 holds nothing.
    let all_words = [Action::Read, Action::Write, Action::Manage, Action::Grant];
    for (t, words) in [
        (&targets[1], &all_words[..]),
        (&targets[2], &[Action::Manage, Action::Grant][..]),
    ] {
        let all_words = words;
        let g = grant(
            &m.owner(),
            SubjectText::Who(users[0].who()),
            all_words,
            t.clone(),
            &m.heads(),
        );
        m.add(g);
        let g = grant(
            &users[0].issuer(&m),
            SubjectText::Who(users[1].who()),
            all_words,
            t.clone(),
            &m.heads(),
        );
        m.add(g);
    }
    for (n, o) in ops.iter().enumerate() {
        // Parents: of a window of up to 16 records that ends at a drawn place, those the mask
        // picks, none an ancestor of another.
        let ids: Vec<RecordId> = m.set.canonical().map(|h| h.record.id).collect();
        let end = ids.len() - usize::from(o.parents >> 12) % (ids.len() / 2 + 1);
        let recent = &ids[end.saturating_sub(12)..end];
        let picked: Vec<RecordId> = recent
            .iter()
            .enumerate()
            .filter(|(i, _)| o.parents >> i & 1 == 1)
            .map(|(_, id)| *id)
            .collect();
        let above = m.set.ancestors(&picked);
        let mut parents: Vec<RecordId> =
            picked.into_iter().filter(|p| !above.contains(p)).collect();
        if parents.is_empty() {
            parents = m.heads();
        }
        let owner = m.owner();
        let issuer = match o.a % 4 {
            0 => owner,
            i => users[usize::from(i - 1)].issuer(&m),
        };
        let to = &users[usize::from(o.b % 3)];
        let bytes = match o.kind {
            0 | 1 => {
                let actions: Vec<Action> = words
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| o.c >> i & 1 == 1)
                    .map(|(_, a)| a.clone())
                    .collect();
                let actions = if actions.is_empty() {
                    alloc::vec![Action::Read]
                } else {
                    actions
                };
                grant(
                    &issuer,
                    SubjectText::Who(to.who()),
                    &actions,
                    targets[usize::from(o.c >> 4) % 3].clone(),
                    &parents,
                )
            }
            2 => issuer.binding(
                to.id,
                Key::of(&format!("drawn {n}")).public(),
                None,
                &parents,
            ),
            // A sealing key of three, so that two principals often state one.
            5 => issuer.sealing_key([0x40 | (o.c % 3); 32], &parents),
            _ if takings_back => {
                let all: Vec<RecordId> = m.set.ids().collect();
                let end = all[usize::from(o.b) * 7 % all.len()];
                issuer.taking_back(&[end], &parents)
            }
            _ => continue,
        };
        let _ = m.set.insert(&bytes).map(|_| m.made.push(bytes));
    }
    Drawn {
        mesh: m.id(),
        records: m.made,
        set: m.set,
    }
}

/// Inserts `records` in the order `order` gives, as gossip would: what lacks parents waits and is
/// tried again.
fn insert_all(mesh: MeshId, records: &[Vec<u8>], order: &[usize]) -> RecordSet {
    let mut set = RecordSet::new(mesh);
    let mut pending: Vec<&Vec<u8>> = order.iter().map(|i| &records[*i]).collect();
    loop {
        let before = pending.len();
        pending.retain(|r| match set.insert(r) {
            Ok(_) => false,
            Err(Refused::Missing(_)) => true,
            Err(other) => panic!("refused on the way: {other:?}"),
        });
        if pending.is_empty() || pending.len() == before {
            break;
        }
    }
    assert!(pending.is_empty(), "{} never entered", pending.len());
    set
}

/// A permutation of `0..n` from `seed` (xorshift; the tests' own, never the core's).
fn shuffled(n: usize, mut seed: u64) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    seed |= 1;
    for i in (1..n).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let j = usize::try_from(seed % (i as u64 + 1)).unwrap();
        v.swap(i, j);
    }
    v
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// The kept resolution is the whole resolve (`crate::kept`): every insert of a set of up to
    /// 100 drawn records, in any order, is checked against the oracle by the set itself (the
    /// kept resolution, that of the past admission read, and the reachability index; up to
    /// `ORACLE_UP_TO` records), and the sets in two orders end the same.
    #[test]
    fn the_kept_resolution_is_the_whole_resolve(ops in prop::collection::vec(op(), 40..100), seed in any::<u64>()) {
        let d = draw(&ops, true);
        let again = insert_all(d.mesh, &d.records, &shuffled(d.records.len(), seed));
        prop_assert_eq!(again.resolution(), d.set.resolution());
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// Section 6: admissibility is judged against a record's past alone, so every insertion
    /// order gives the same set, the same digest and the same resolution; and the resolution a
    /// set keeps, extended as each record enters, is the one resolving it whole gives.
    #[test]
    fn every_insertion_order_gives_the_same_view(ops in prop::collection::vec(op(), 1..40), seed in any::<u64>()) {
        let d = draw(&ops, true);
        let order = shuffled(d.records.len(), seed);
        let again = insert_all(d.mesh, &d.records, &order);
        prop_assert_eq!(again.digest(), d.set.digest());
        prop_assert_eq!(again.encode(), d.set.encode());
        prop_assert_eq!(again.resolution(), d.set.resolution());
        // What the set kept, extended record by record, is what resolving it whole gives.
        prop_assert_eq!(d.set.resolution(), resolve(&d.set, None));
        prop_assert_eq!(again.resolution(), resolve(&again, None));
    }

    /// Law 7, unseen falls: a record is effective only if every record it relied on is, or was
    /// taken (ended, or what it is about ended) by a taking back that saw the record.
    #[test]
    fn unseen_falls(ops in prop::collection::vec(op(), 1..40)) {
        let d = draw(&ops, true);
        let res = d.set.resolution();
        // Whether `t` ended `x` or, through `about`, what `x` is about.
        let took = |t: RecordId, x: RecordId| {
            let ends: BTreeSet<RecordId> = d.set.get(&t).into_iter().flat_map(|t| t.record.claims.ends.iter().flatten().copied()).collect();
            let mut stack = alloc::vec![x];
            let mut seen = BTreeSet::new();
            while let Some(x) = stack.pop() {
                if ends.contains(&x) {
                    return true;
                }
                if seen.insert(x) {
                    stack.extend(d.set.get(&x).into_iter().flat_map(|h| h.about.iter().copied()));
                }
            }
            false
        };
        for h in d.set.canonical().filter(|h| res.effective.contains(&h.record.id)) {
            for dep in h.deps.iter().filter(|dep| !res.effective.contains(dep)) {
                let saw = res.applied.iter().any(|t| {
                    took(*t, *dep) && d.set.ancestors(&[*t]).contains(&h.record.id)
                });
                prop_assert!(saw, "effective, relying on an ended record no taking back saw it beside");
            }
        }
    }

    /// Section 7, "Ended keys": no effective record binds a key a record taken back bound, and
    /// every record that binds one is not effective, whoever issued it and whatever it saw.
    #[test]
    fn an_ended_key_binds_nothing(ops in prop::collection::vec(op(), 1..40)) {
        let d = draw(&ops, true);
        let res = d.set.resolution();
        for h in d.set.canonical() {
            if let Some(k) = bound_key(h) && res.ended_keys.contains(&k) {
                prop_assert!(!res.effective.contains(&h.record.id), "an ended key bound");
            }
        }
        for k in &res.ended_keys {
            prop_assert!(!res.keys.contains_key(k), "an ended key counts for someone");
        }
    }

    /// Law 7, seen stays: one taking back, put on drawn parents, ends what it names and nothing
    /// in its past besides; whatever relied on it and it had not seen falls.
    #[test]
    fn seen_stays(ops in prop::collection::vec(op(), 1..30), last in op()) {
        let mut d = draw(&ops, false);
        let before = d.set.resolution();
        let mut m = Mesh::fixed();
        m.set = d.set.clone();
        let users: Vec<User> = ["u0", "u1", "u2"].iter().map(|n| User { id: PrincipalId(d.set.canonical().find(|h| h.record.claims.stated.as_ref().is_some_and(|s| s.name == *n)).unwrap().record.id.0), key: Key::of(n) }).collect();
        let all: Vec<RecordId> = d.set.ids().collect();
        let end = all[usize::from(last.b) * 7 % all.len()];
        let ids: Vec<RecordId> = d.set.canonical().map(|h| h.record.id).collect();
        let parents: Vec<RecordId> = {
            let picked: Vec<RecordId> = ids.iter().enumerate().filter(|(i, _)| last.parents >> (i % 16) & 1 == 1).map(|(_, id)| *id).collect();
            let above = d.set.ancestors(&picked);
            let p: Vec<RecordId> = picked.into_iter().filter(|p| !above.contains(p)).collect();
            if p.is_empty() { heads(&d.set) } else { p }
        };
        let issuer = match last.a % 4 { 0 => m.owner(), i => users[usize::from(i - 1)].issuer(&m) };
        let t = issuer.taking_back(&[end], &parents);
        let Ok(_) = d.set.insert(&t) else { return Ok(()) };
        let after = d.set.resolution();
        let Some(&t) = after.applied.first() else {
            return Err(TestCaseError::fail("the one taking back was not applied"));
        };
        let past = d.set.ancestors(&[t]);
        // What is about the ended record (its credentials, the grants to it alone) ends with it,
        // and the key it binds, or they bind, is ended: whatever binds that key falls, seen or not
        // (section 7, "Ended keys"), and what is about that.
        let mut gone: BTreeSet<RecordId> = BTreeSet::from([end]);
        for h in d.set.canonical() {
            if h.about.iter().any(|a| gone.contains(a)) {
                gone.insert(h.record.id);
            }
        }
        let ended: BTreeSet<[u8; 32]> = d.set.canonical().filter(|h| gone.contains(&h.record.id)).filter_map(bound_key).collect();
        for h in d.set.canonical() {
            if bound_key(h).is_some_and(|k| ended.contains(&k)) || h.about.iter().any(|a| gone.contains(a)) {
                gone.insert(h.record.id);
            }
        }
        for id in &past {
            let was = before.effective.contains(id);
            let is = after.effective.contains(id);
            prop_assert_eq!(is, was && !gone.contains(id), "seen, changed");
        }
        for h in d.set.canonical().filter(|h| !past.contains(&h.record.id) && h.record.id != t) {
            if h.deps.contains(&end) {
                prop_assert!(!after.effective.contains(&h.record.id), "unseen, kept");
            }
        }
    }

    /// Section 7's tie-break: of two concurrent takings back that each end the other's footing,
    /// the one of lower rank is applied and the other is not; of one rank, both are applied
    /// (both fall), whatever their ids.
    #[test]
    fn the_lower_rank_wins_and_one_rank_both_fall(tag in any::<u32>(), carol in any::<bool>()) {
        let Mutual { mut m, alice, bob, bob2, named } = mutual(carol, &format!("{tag}"));
        let on = m.heads();
        let t_alice = m.add(alice.issuer(&m).taking_back(&[named[4].1], &on));
        let as_bob2 = Issuer { mesh: m.id(), id: bob.id, key: &bob2 };
        let t_bob = m.add(as_bob2.taking_back(&[named[3].1], &on));
        let res = m.set.resolution();
        let rank = |p| res.rank_of(p);
        prop_assert_eq!(rank(alice.id), if carol { 2 } else { 1 });
        prop_assert_eq!(rank(bob.id), 1);
        let mut applied = res.applied.clone();
        applied.sort();
        let want = if carol {
            alloc::vec![t_bob]
        } else {
            let mut both = alloc::vec![t_alice, t_bob];
            both.sort();
            both
        };
        prop_assert_eq!(applied, want);
    }
}

/// The resolution of the whole set equals that of the set rebuilt from its own encoding.
#[test]
fn a_set_reads_back_from_its_file() {
    let d = draw(
        &[
            Op {
                kind: 0,
                a: 0,
                b: 1,
                c: 0x0f,
                parents: 0,
            },
            Op {
                kind: 3,
                a: 0,
                b: 3,
                c: 0,
                parents: 0,
            },
        ],
        true,
    );
    let file = d.set.encode();
    let back = RecordSet::decode(d.mesh, &file).unwrap();
    assert_eq!(back.digest(), d.set.digest());
    assert_eq!(back.resolution(), d.set.resolution());
    let mut longer = file.clone();
    longer.push(0);
    assert!(RecordSet::decode(d.mesh, &longer).is_err());
    let _ = resolve(&back, None);
}

/// One record more of the measures' sets: a user and its key for every three records, else one in
/// ten a taking back of a grant, else a grant to a user.
fn measured_step(m: &mut Mesh, users: &mut Vec<User>, grants: &mut Vec<RecordId>) {
    let k = m.set.len();
    if users.len() * 3 < k || users.is_empty() {
        let u = user(m, &format!("measured-{k}"));
        users.push(u);
    } else if k.is_multiple_of(10) && grants.len() > 1 {
        let g = grants.remove(1);
        let t = m.owner().taking_back(&[g], &m.heads());
        m.add(t);
    } else {
        let to = &users[k % users.len()];
        let g = grant(
            &m.owner(),
            SubjectText::Who(to.who()),
            &[Action::Read],
            buckets(m),
            &m.heads(),
        );
        grants.push(m.add(g));
    }
}

/// A measure, not a check: what one record set holds in memory beyond its records' own bytes, at
/// 10,000 and 100,000 records of the shape [`measure_resolution`] makes (`BRAMBLE_MEASURE_N=<n>`
/// for one size). Under wasmtime, what a node's component has: the growth of its 32-bit linear
/// memory while the records go into a set of their own, which never shrinks and so is the set's
/// high-water mark with what its allocator keeps. Natively it prints the sizes only, and the
/// process's peak is read from outside.
/// `CARGO_TARGET_WASM32_WASIP2_RUNNER=wasmtime cargo test --release --target wasm32-wasip2 -p
/// bramble-access --lib -- --ignored --nocapture measure_memory`.
///
/// Measured (W3's groundwork, wasm32 under wasmtime, about 40 s): 4,351 bytes a record at 10,000
/// and 4,365 at 100,000 (437 MB), 4,056 beyond the record's 309; of which the resolution about
/// 580, and a held record 1,216 before what it points to (it keeps the claims parsed beside the
/// bytes). One core's set alone fills 4 GiB of linear memory near 980,000 records and 1 GiB near
/// 245,000.
#[test]
#[ignore]
fn measure_memory() {
    extern crate std;
    let linear = || {
        #[cfg(target_arch = "wasm32")]
        let pages = core::arch::wasm32::memory_size::<0>();
        #[cfg(not(target_arch = "wasm32"))]
        let pages = 0usize;
        pages.saturating_mul(65_536)
    };
    let one: Option<usize> = std::env::var("BRAMBLE_MEASURE_N")
        .ok()
        .and_then(|n| n.parse().ok());
    let sizes = one.map_or_else(|| alloc::vec![10_000usize, 100_000], |n| alloc::vec![n]);
    for n in sizes {
        // The set that made the records is kept while they go into another, so that the other's
        // memory is its own and none the first freed.
        let mut m = Mesh::fixed();
        let mut users: Vec<User> = Vec::new();
        let mut grants: Vec<RecordId> = Vec::new();
        while m.set.len() < n {
            measured_step(&mut m, &mut users, &mut grants);
        }
        let bytes = m.made.iter().map(Vec::len).sum::<usize>();
        let before = linear();
        let mut set = RecordSet::new(m.id());
        for r in &m.made {
            set.insert(r).unwrap();
        }
        let grown = linear().saturating_sub(before);
        // Of which the resolution it keeps, as much again in a copy of it.
        let at = linear();
        let res = set.resolution();
        let resolution = linear().saturating_sub(at);
        std::println!(
            "records {}: their bytes {bytes} ({} each); the linear memory grew {grown} bytes while \
             they went into a set ({} a record, {} beyond its bytes), a copy of its resolution \
             {resolution} more ({} a record); a held record is {} bytes before what it points to",
            set.len(),
            bytes / n,
            grown / n,
            (grown / n).saturating_sub(bytes / n),
            resolution / n,
            core::mem::size_of::<crate::set::Held>()
        );
        drop(res);
        drop(set);
        drop(m);
    }
}

/// A measure, not a check: what inserting and resolving a set costs, at 1,000, 10,000 and 100,000
/// records (a third users and their keys, the rest grants to them, one in ten taken back), and the
/// bytes that bring a new box in step with it (rungs W2e and W3's groundwork).
/// `cargo test --release -p bramble-access --lib -- --ignored --nocapture measure_resolution`,
/// and the same under wasmtime. `BRAMBLE_MEASURE_N=<n>` measures that size alone, to read its
/// memory; `BRAMBLE_MEASURE_SECS=<s>` stops making a set after that long (default 900) and says
/// where it stopped. Every 10,000 records it prints the time those took to insert.
///
/// At each size, beside making the set and inserting it again into a set of its own: the whole
/// resolve the set keeps worked out from nothing (`Kept::fresh`, what a record that changes step 1
/// pays) and, up to 10,000, the oracle's; one grant and one taking back on the heads; and one
/// grant and one taking back concurrent with the last 100 records (made on the heads as they were
/// 100 records before), the first decided against the kept resolution less those 100, the second
/// working it out again.
///
/// Measured before the kept resolution (rung W2e, release, natively): an insert on the heads
/// 0.52 ms at 1,000 and 6.6 ms at 10,000; one whole resolve, which a record concurrent with others
/// paid, 11.6 ms and 1.54 s; making the 10,000 took 79 s, peak 190 MiB; 100,000 was not reached (30,000
/// after 1,008 s).
///
/// Measured with it (W3's groundwork, release, natively, all three sizes in 20 s): an insert on
/// the heads 55 µs at 1,000, 75 µs at 10,000 and 82 µs at 100,000, a taking back on them 55, 66 and
/// 64 µs; concurrent with the last 100, a grant 0.63, 0.96 and 1.37 ms, a taking back 0.58, 0.82 and
/// 1.03 ms; inserted again 53 µs a record at 10,000 and 100,000; the whole resolve from nothing
/// 3.0 ms, 42 ms and 574 ms (the oracle's 11.7 ms and 1.63 s; at 100,000 not run). Making the
/// 100,000 took 9.8 s. Peak working set, this measure's two sets and their bytes held at once:
/// 226 MiB at 10,000 alone, 1.31 GiB at 100,000 alone.
///
/// A box's restore at its start (`Core::restore`, decision 0081, slice 1), the records read back in
/// the reverse of their canonical order: 55 µs a record at 10,000 and 56 µs at 100,000 (5.6 s),
/// against 53 µs inserted in order.
#[test]
#[ignore]
fn measure_resolution() {
    extern crate std;
    use crate::kept::{Kept, Within};
    use std::time::{Duration, Instant};
    let one: Option<usize> = std::env::var("BRAMBLE_MEASURE_N")
        .ok()
        .and_then(|n| n.parse().ok());
    let budget = Duration::from_secs(
        std::env::var("BRAMBLE_MEASURE_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(900),
    );
    let sizes = one.map_or_else(
        || alloc::vec![1_000usize, 10_000, 100_000],
        |n| alloc::vec![n],
    );
    for n in sizes {
        let mut m = Mesh::fixed();
        let mut users: Vec<User> = Vec::new();
        let mut grants: Vec<RecordId> = Vec::new();
        let made = Instant::now();
        let mut block = Instant::now();
        let mut stopped = false;
        let mut mark = 10_000;
        let mut since = 0;
        // The heads 100 records before the end, and the grants made before them.
        let mut before: Option<(Vec<RecordId>, RecordId)> = None;
        while m.set.len() < n {
            let k = m.set.len();
            if k >= mark {
                std::println!(
                    "  {k} records: the last {} inserted in {:?}, {:?} since the start",
                    k - since,
                    block.elapsed(),
                    made.elapsed()
                );
                block = Instant::now();
                since = k;
                mark = k - k % 10_000 + 10_000;
                if made.elapsed() > budget {
                    stopped = true;
                    break;
                }
            }
            if before.is_none() && k + 100 >= n && !grants.is_empty() {
                before = Some((m.heads(), grants[0]));
            }
            measured_step(&mut m, &mut users, &mut grants);
        }
        let built = made.elapsed();
        if stopped {
            std::println!(
                "records {}: stopped after {built:?} (budget {budget:?}); the target was {n}",
                m.set.len()
            );
            continue;
        }
        let records: Vec<Vec<u8>> = m.made.clone();
        let bytes = records.iter().map(Vec::len).sum::<usize>();
        // What brings a new box in step, on the records channel as the simulator frames it: a
        // digest each way (65 bytes), its ids (33 and 32 for the seed it holds), and every record
        // in one message (33, and 4 before each).
        let catch_up = 65 * 2 + 33 + 32 + 33 + bytes + 4 * records.len();
        let again = Instant::now();
        let mut set = RecordSet::new(m.id());
        for r in &records {
            set.insert(r).unwrap();
        }
        let inserted = again.elapsed();
        // Read back as a box restores them at its start, in the reverse of their order: the
        // worst order for the core's own ordering.
        let mut kept: Vec<([u8; 32], &[u8])> = set
            .canonical()
            .map(|h| (h.record.id.0, h.record.bytes.as_slice()))
            .collect();
        kept.reverse();
        let back = Instant::now();
        let mut core = crate::hook::Core::new(
            m.id(),
            alloc::boxed::Box::new(Key::of("this box")),
            crate::hook::Addresses::default(),
            0,
        );
        let lines = core.restore(kept.iter().map(|(k, v)| (&k[..], *v)));
        let restored = back.elapsed();
        assert!(lines.is_empty() && core.digest().as_bytes() == &set.digest());
        drop(core);
        let once = Instant::now();
        let fresh = Kept::fresh(&set, Within::All);
        let resolved = once.elapsed();
        assert!(
            fresh.res == set.resolution(),
            "the kept resolution is the fresh one"
        );
        let oracle = (n <= 10_000).then(|| {
            let once = Instant::now();
            let res = resolve(&set, None);
            assert!(res == fresh.res, "the oracle agrees");
            once.elapsed()
        });
        // One more of each, on the heads: a grant and a taking back.
        let to = &users[0];
        let g = grant(
            &m.owner(),
            SubjectText::Who(to.who()),
            &[Action::Read],
            buckets(&m),
            &m.heads(),
        );
        let one_grant = Instant::now();
        let gid = m.add(g);
        let one_grant = one_grant.elapsed();
        let t = m.owner().taking_back(&[gid], &m.heads());
        let one_taking = Instant::now();
        m.add(t);
        let one_taking = one_taking.elapsed();
        // And concurrent with the last 100 records: a grant, then a taking back of a grant made
        // before them.
        let (old_heads, old_grant) = before.expect("the heads 100 records before");
        let g = grant(
            &m.owner(),
            SubjectText::Who(to.who()),
            &[Action::Write],
            buckets(&m),
            &old_heads,
        );
        let concurrent_grant = Instant::now();
        m.add(g);
        let concurrent_grant = concurrent_grant.elapsed();
        let t = m.owner().taking_back(&[old_grant], &old_heads);
        let concurrent_taking = Instant::now();
        m.add(t);
        let concurrent_taking = concurrent_taking.elapsed();
        let res = m.set.resolution();
        std::println!(
            "records {} ({} bytes; a new box brought in step with {} bytes): made and inserted \
             {:?}, inserted again {:?} ({:?} each), restored in reverse {:?} ({:?} each), a fresh whole resolve {:?} (the oracle's {:?}); \
             on the heads one grant more {:?}, one taking back more {:?}; concurrent with the last \
             100, a grant {:?}, a taking back {:?}; effective {}, applied {}",
            set.len(),
            bytes,
            catch_up,
            built,
            inserted,
            inserted / u32::try_from(set.len()).unwrap(),
            restored,
            restored / u32::try_from(set.len()).unwrap(),
            resolved,
            oracle,
            one_grant,
            one_taking,
            concurrent_grant,
            concurrent_taking,
            res.effective.len(),
            res.applied.len()
        );
    }
}

/// A member's taking back of its own admission of a key ends the key, so the owner's admission of
/// the same key, made concurrently where the member's was not seen, falls with it (section 7,
/// "Ended keys": whoever issued it, the owner included). The way back is a new key.
#[test]
fn a_members_taking_back_ends_a_key_the_owner_also_admitted() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let a = Key::of("node a");
    let x = Key::of("box x");
    m.add(m.owner().membership(a.public(), None, &m.heads()));
    let on = m.heads();
    let by_owner = m.add(m.owner().membership(x.public(), None, &on));
    let by_a = Issuer::node(mesh, &a);
    let invite = by_a.invite([0xe3; 16], &on);
    let by_node = m.add(by_a.membership(x.public(), Some(invite), &on));
    let t = m.add(by_a.taking_back(&[by_node], &[by_node]));
    let res = m.set.resolution();
    assert!(res.applied.contains(&t));
    assert!(!res.effective.contains(&by_owner));
    assert!(!res.view.members.contains(&node_id(mesh, &x.public())));
}

/// Two members of one rank, each admitted by the owner and each admitted again by the other where
/// the owner's admission of the other was not seen, take each other back at once: both takings
/// back are applied, both keys are ended, and neither box is a member (both fall; the owner's
/// answer of 2026-12-14). Under the rule before (the test-only mutation `LowerIdWins`) the lower
/// record id was applied and the other box stayed. The owner admits the honest one again, under a
/// new key: nothing undoes a taking back.
#[test]
fn two_members_of_one_rank_take_each_other_back() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let a = Key::of("node a, mutual");
    let b = Key::of("node b, mutual");
    let on = m.heads();
    let g1 = m.add(m.owner().membership(a.public(), None, &on));
    let h1 = m.add(m.owner().membership(b.public(), None, &on));
    let (by_a, by_b) = (Issuer::node(mesh, &a), Issuer::node(mesh, &b));
    let h2 = m.add(by_a.membership(b.public(), Some(by_a.invite([0xa2; 16], &[g1])), &[g1]));
    let g2 = m.add(by_b.membership(a.public(), Some(by_b.invite([0xb2; 16], &[h1])), &[h1]));
    let t_a = m.add(by_a.taking_back(&[h2], &[h2]));
    let t_b = m.add(by_b.taking_back(&[g2], &[g2]));
    let res = m.set.resolution();
    let mut applied = res.applied.clone();
    applied.sort();
    let mut both = alloc::vec![t_a, t_b];
    both.sort();
    assert_eq!(applied, both);
    assert!(res.ended_keys.contains(&a.public()));
    assert!(res.ended_keys.contains(&b.public()));
    assert!(res.view.members.is_empty());
    // Under its old key, refused; under a new key, a member.
    let again = m.owner().membership(a.public(), None, &m.heads());
    assert_eq!(m.refuse(&again), Refused::EndedKey);
    let a2 = Key::of("node a, mutual, again");
    m.add(m.owner().membership(a2.public(), None, &m.heads()));
    let res = m.set.resolution();
    assert_eq!(
        res.view.members.iter().copied().collect::<Vec<_>>(),
        alloc::vec![node_id(mesh, &a2.public())]
    );
}

/// The owner's rank still settles a tie: its taking back of node b, concurrent with the two
/// members' takings back of each other, comes first (rank 0); b's, its footing gone and unseen,
/// ends nothing, and a stays a member.
#[test]
fn the_owner_settles_a_tie() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let a = Key::of("node a, settled");
    let b = Key::of("node b, settled");
    let on = m.heads();
    let g1 = m.add(m.owner().membership(a.public(), None, &on));
    let h1 = m.add(m.owner().membership(b.public(), None, &on));
    let (by_a, by_b) = (Issuer::node(mesh, &a), Issuer::node(mesh, &b));
    let h2 = m.add(by_a.membership(b.public(), Some(by_a.invite([0xa3; 16], &[g1])), &[g1]));
    let g2 = m.add(by_b.membership(a.public(), Some(by_b.invite([0xb3; 16], &[h1])), &[h1]));
    let t_owner = m.add(m.owner().taking_back(&[h1], &[h1]));
    m.add(by_a.taking_back(&[h2], &[h2]));
    let t_b = m.add(by_b.taking_back(&[g2], &[g2]));
    let res = m.set.resolution();
    assert!(res.applied.contains(&t_owner));
    assert!(!res.applied.contains(&t_b));
    assert!(res.view.members.contains(&node_id(mesh, &a.public())));
    assert!(!res.view.members.contains(&node_id(mesh, &b.public())));
}

/// A box leaves for good (section 6, rule 4, "its own key"; rung W2e): node a, admitted by the
/// owner, admits node b, then signs the taking back of its own membership. It is applied though the
/// owner issued what it ends; a is no member and its key is ended, so the owner's admission of it
/// again is refused; b, admitted in a grant the leaving saw, stays.
#[test]
fn a_box_leaves_for_good() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let a = Key::of("node a, leaving");
    let b = Key::of("node b, staying");
    let g = m.add(m.owner().membership(a.public(), None, &m.heads()));
    let by_a = Issuer::node(mesh, &a);
    let on = m.heads();
    m.add(by_a.membership(b.public(), Some(by_a.invite([0x1e; 16], &on)), &on));
    let t = m.add(by_a.taking_back(&[g], &m.heads()));
    let res = m.set.resolution();
    assert_eq!(res.applied, alloc::vec![t]);
    assert!(!res.view.members.contains(&node_id(mesh, &a.public())));
    assert!(res.view.members.contains(&node_id(mesh, &b.public())));
    assert!(res.ended_keys.contains(&a.public()));
    let again = m.owner().membership(a.public(), None, &m.heads());
    assert_eq!(m.refuse(&again), Refused::EndedKey);
}

/// Its own key and nothing more: a leaving box's taking back that also ends another box's
/// membership is refused whole, as is its taking back of another's alone; another box's taking back
/// of its membership is refused; a taking back signed under one key ends no record that binds
/// another (rung W2e: a stolen box can remove only itself, and nobody leaves for another).
#[test]
fn a_box_ends_its_own_key_only() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let a = Key::of("node a, own key");
    let c = Key::of("node c, someone else");
    let ga = m.add(m.owner().membership(a.public(), None, &m.heads()));
    let gc = m.add(m.owner().membership(c.public(), None, &m.heads()));
    let (by_a, by_c) = (Issuer::node(mesh, &a), Issuer::node(mesh, &c));
    let both = by_a.taking_back(&[ga, gc], &m.heads());
    assert_eq!(m.refuse(&both), Refused::Authority);
    let other = by_a.taking_back(&[gc], &m.heads());
    assert_eq!(m.refuse(&other), Refused::Authority);
    let for_a = by_c.taking_back(&[ga], &m.heads());
    assert_eq!(m.refuse(&for_a), Refused::Authority);
    assert_eq!(m.set.resolution().view.members.len(), 2);
}

/// A user ends a credential of its own, signed with it: admissible though the owner bound it, the
/// key ended; the user's other credential stays.
#[test]
fn a_user_ends_its_own_credential() {
    let mut m = Mesh::fixed();
    let u = user(&mut m, "two-keys");
    let second = Key::of("a user's second key");
    let b2 = m.add(m.owner().binding(u.id, second.public(), None, &m.heads()));
    let b1 = *m
        .set
        .resolution()
        .keys
        .get(&u.key.public())
        .map(|k| &k.record)
        .unwrap();
    let t = m.add(u.issuer(&m).taking_back(&[b1], &m.heads()));
    let res = m.set.resolution();
    assert!(res.applied.contains(&t));
    assert!(res.ended_keys.contains(&u.key.public()));
    assert!(!res.ended_keys.contains(&second.public()));
    assert!(res.effective.contains(&b2));
}

/// A box leaves while the owner takes it back, neither seeing the other (rung W2e): the owner's
/// (rank 0) is applied first, the box's, its footing taken, is not; the key is ended all the same.
/// What the box admitted after the owner's taking back's past and before its own leaving falls by
/// the owner's, which had not seen it: the box's leaving having seen it does not keep it.
#[test]
fn leaving_while_the_owner_takes_back() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let a = Key::of("node a, leaving at once");
    let b = Key::of("node b, admitted by a late");
    let g = m.add(m.owner().membership(a.public(), None, &m.heads()));
    let by_a = Issuer::node(mesh, &a);
    let on = m.heads();
    let by_owner = m.add(m.owner().taking_back(&[g], &on));
    let gb = m.add(by_a.membership(b.public(), Some(by_a.invite([0x2e; 16], &on)), &on));
    let by_self = m.add(by_a.taking_back(&[g], &[gb]));
    let res = m.set.resolution();
    assert_eq!(res.applied, alloc::vec![by_owner]);
    assert!(!res.applied.contains(&by_self));
    assert!(res.ended_keys.contains(&a.public()));
    assert!(!res.view.members.contains(&node_id(mesh, &b.public())));
}

/// An invite a box gave before it left for good, used by another member that had not seen the
/// leaving: the admission relied on the inviter's membership, gone for it, and falls (unseen
/// falls, rung W2e). Seen, it would be refused: the inviter is no member then.
#[test]
fn an_invite_of_a_box_that_left_falls_where_unseen() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let a = Key::of("node a, left");
    let d = Key::of("node d, a member");
    let n = Key::of("node n, invited by a");
    let ga = m.add(m.owner().membership(a.public(), None, &m.heads()));
    m.add(m.owner().membership(d.public(), None, &m.heads()));
    let on = m.heads();
    let invite = Issuer::node(mesh, &a).invite([0x3e; 16], &on);
    let left = m.add(Issuer::node(mesh, &a).taking_back(&[ga], &on));
    let by_d = Issuer::node(mesh, &d);
    let gn = m.add(by_d.membership(n.public(), Some(invite.clone()), &on));
    let res = m.set.resolution();
    assert!(res.applied.contains(&left));
    assert!(!res.effective.contains(&gn));
    assert!(!res.view.members.contains(&node_id(mesh, &n.public())));
    let seen = by_d.membership(n.public(), Some(invite), &m.heads());
    assert_eq!(m.refuse(&seen), Refused::Authority);
}

/// Case h, as section 9 states it: node a's leaving is applied, node a is no member and its key is
/// ended, node b stays.
#[test]
fn case_h_a_box_left_for_good() {
    let c = left_for_good();
    let res = c.resolution();
    let mesh = c.mesh.id();
    assert!(
        res.applied
            .contains(&c.id("taking back by node a of its own membership, signed by its key"))
    );
    assert!(!c.effective("membership grant by the owner: node a"));
    assert!(c.effective("membership grant by node a: node b, seen by its leaving"));
    assert!(res.ended_keys.contains(&Key::of("node a").public()));
    assert_eq!(
        res.view.members.iter().copied().collect::<Vec<_>>(),
        alloc::vec![node_id(mesh, &Key::of("node b").public())]
    );
}

/// A taking back by a member off the chain of what it ends (rule 4, "the chain"): node c, admitted
/// by the owner, takes back node b's grant, made by node a under its invite. c is neither b's
/// grant's issuer nor above it on its chain (a's grant, the owner's), so it is refused at
/// admission, `authority`, and nothing holds it; a, its issuer, and the owner, above it, may.
#[test]
fn a_taking_back_off_the_chain_is_refused() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let a = Key::of("node a, granting");
    let b = Key::of("node b, granted by a");
    let c = Key::of("node c, off the chain");
    let ga = m.add(m.owner().membership(a.public(), None, &m.heads()));
    m.add(m.owner().membership(c.public(), None, &m.heads()));
    let by_a = Issuer::node(mesh, &a);
    let on = m.heads();
    let hb = m.add(by_a.membership(b.public(), Some(by_a.invite([0x0c; 16], &[ga])), &on));
    let by_c = Issuer::node(mesh, &c);
    let off = by_c.taking_back(&[hb], &m.heads());
    assert_eq!(m.refuse(&off), Refused::Authority);
    assert!(
        m.set
            .resolution()
            .view
            .members
            .contains(&node_id(mesh, &b.public()))
    );
    let t = m.add(by_a.taking_back(&[hb], &m.heads()));
    assert_eq!(m.set.resolution().applied, alloc::vec![t]);
}

/// The invite's issuer is above the box its invite brought in (section 6, rule 4; the owner's
/// answer of 2026-12-15): node a invites, node b answers the join and admits box x. Node c, on
/// neither chain, is refused `authority`; node a, the inviter, may take x back, the record found
/// (its own membership grant, which x's admission relied on) among its taking back's deps; node b,
/// the admitter, still may. Under the rule before (the test-only mutation `InviterNotAbove`) a was
/// refused, being above b on no chain.
#[test]
fn an_inviter_takes_back_the_box_another_member_admitted() {
    let made = || {
        let mut m = Mesh::fixed();
        let mesh = m.id();
        let (a, b, c) = (
            Key::of("node a, inviting"),
            Key::of("node b, admitting"),
            Key::of("node c, on neither chain"),
        );
        let ga = m.add(m.owner().membership(a.public(), None, &m.heads()));
        m.add(m.owner().membership(b.public(), None, &m.heads()));
        m.add(m.owner().membership(c.public(), None, &m.heads()));
        let on = m.heads();
        let invite = Issuer::node(mesh, &a).invite([0x4f; 16], &on);
        let x = Key::of("box x, a's invite, b's admission");
        let hx = m.add(Issuer::node(mesh, &b).membership(x.public(), Some(invite), &on));
        (m, ga, hx, x)
    };
    let (mut m, ga, hx, x) = made();
    let mesh = m.id();
    let off =
        Issuer::node(mesh, &Key::of("node c, on neither chain")).taking_back(&[hx], &m.heads());
    assert_eq!(m.refuse(&off), Refused::Authority);
    assert!(
        m.set
            .resolution()
            .view
            .members
            .contains(&node_id(mesh, &x.public()))
    );
    let by_a = Issuer::node(mesh, &Key::of("node a, inviting")).taking_back(&[hx], &m.heads());
    let t = m.add(by_a);
    assert!(m.set.get(&t).unwrap().deps.contains(&ga));
    let res = m.set.resolution();
    assert_eq!(res.applied, alloc::vec![t]);
    assert!(!res.view.members.contains(&node_id(mesh, &x.public())));
    assert!(res.ended_keys.contains(&x.public()));
    assert_eq!(res.view.members.len(), 3);
    // The admitter, in a set where the inviter has not.
    let (mut m, _, hx, x) = made();
    let by_b = Issuer::node(mesh, &Key::of("node b, admitting")).taking_back(&[hx], &m.heads());
    let t = m.add(by_b);
    let res = m.set.resolution();
    assert_eq!(res.applied, alloc::vec![t]);
    assert!(!res.view.members.contains(&node_id(mesh, &x.public())));
}

/// One above the inviter on its chain is above what the invite brought in: the owner admits node
/// a, a admits node a2, the owner admits node b; a2 invites and b admits box x. Node a, which
/// issued a2's membership grant, may take x back, that grant among its deps; a2 may as well.
#[test]
fn one_above_the_inviter_takes_back_what_its_invite_brought_in() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let (a, a2, b, x) = (
        Key::of("node a, above"),
        Key::of("node a2, a's"),
        Key::of("node b, admitting a2's invitee"),
        Key::of("box x, a2's invite"),
    );
    let ga = m.add(m.owner().membership(a.public(), None, &m.heads()));
    let on = m.heads();
    let by_a = Issuer::node(mesh, &a);
    let ga2 = m.add(by_a.membership(a2.public(), Some(by_a.invite([0x4a; 16], &on)), &on));
    m.add(m.owner().membership(b.public(), None, &m.heads()));
    let on = m.heads();
    let invite = Issuer::node(mesh, &a2).invite([0x4b; 16], &on);
    let hx = m.add(Issuer::node(mesh, &b).membership(x.public(), Some(invite), &on));
    let both = m.set.clone();
    let t = m.add(by_a.taking_back(&[hx], &m.heads()));
    let deps = &m.set.get(&t).unwrap().deps;
    assert!(deps.contains(&ga2) && deps.contains(&ga), "{deps:?}");
    let res = m.set.resolution();
    assert_eq!(res.applied, alloc::vec![t]);
    assert!(!res.view.members.contains(&node_id(mesh, &x.public())));
    m.set = both;
    let t = m.add(Issuer::node(mesh, &a2).taking_back(&[hx], &m.heads()));
    assert_eq!(m.set.resolution().applied, alloc::vec![t]);
}

/// An inviter and an admitter of one rank each take back the other's box where it was admitted
/// twice (section 7, step 1): node d, admitted by the owner, admits node b under node a's invite
/// where the owner's admission of b was not seen, and node a under b's invite where the owner's
/// admission of a was not seen. Then a, the inviter of b's second admission, takes it back, and b,
/// the inviter of a's, takes that back, neither seeing the other: each ends the key the other
/// signs with. Both are of rank 1: both are applied, both keys are ended, d alone stays (both
/// fall). The rule of rank and then both falling covers it as it covers two admitters: the
/// inviter's taking back stands on the inviter's own membership, as an admitter's does.
#[test]
fn an_inviter_and_an_admitter_of_one_rank_take_each_other_back() {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let (a, b, d) = (
        Key::of("node a, invited twice"),
        Key::of("node b, invited twice"),
        Key::of("node d, admitting both"),
    );
    let gd = m.add(m.owner().membership(d.public(), None, &m.heads()));
    let g1 = m.add(m.owner().membership(a.public(), None, &[gd]));
    let h1 = m.add(m.owner().membership(b.public(), None, &[gd]));
    let (by_a, by_b, by_d) = (
        Issuer::node(mesh, &a),
        Issuer::node(mesh, &b),
        Issuer::node(mesh, &d),
    );
    let h2 = m.add(by_d.membership(b.public(), Some(by_a.invite([0xa4; 16], &[g1])), &[g1]));
    let g2 = m.add(by_d.membership(a.public(), Some(by_b.invite([0xb4; 16], &[h1])), &[h1]));
    let t_a = m.add(by_a.taking_back(&[h2], &[h2]));
    let t_b = m.add(by_b.taking_back(&[g2], &[g2]));
    let res = m.set.resolution();
    // Each of rank 1 in its own past: the owner admitted each taker.
    assert_eq!(m.set.get(&t_a).unwrap().rank, 1);
    assert_eq!(m.set.get(&t_b).unwrap().rank, 1);
    let mut applied = res.applied.clone();
    applied.sort();
    let mut both = alloc::vec![t_a, t_b];
    both.sort();
    assert_eq!(applied, both);
    assert!(res.ended_keys.contains(&a.public()));
    assert!(res.ended_keys.contains(&b.public()));
    assert_eq!(
        res.view.members.iter().copied().collect::<Vec<_>>(),
        alloc::vec![node_id(mesh, &d.public())]
    );
}

/// A tied taking back is set apart whole, also where it is what keeps the other's footing: node d
/// admits e, w (under e's invite), x (under w's invite), and x admits y. The owner takes w back
/// having not seen x, which falls with its inviter; e takes w back too, having seen x, which so
/// stays ("seen stays"). x's taking back of y is of e's rank and neither saw the other: it is
/// judged without e's, under which x has fallen, and ends nothing, whatever the ids.
#[test]
fn a_tied_taking_back_props_up_nothing() {
    let mut orders = BTreeSet::new();
    for tag in 0..8 {
        let mut m = Mesh::fixed();
        let mesh = m.id();
        let key = |n: &str| Key::of(&format!("node {n}, propped {tag}"));
        let (d, e, w, x, y) = (key("d"), key("e"), key("w"), key("x"), key("y"));
        let [by_d, by_e, by_w, by_x] = [&d, &e, &w, &x].map(|k| Issuer::node(mesh, k));
        let gd = m.add(m.owner().membership(d.public(), None, &m.heads()));
        let ge = m.add(by_d.membership(e.public(), Some(by_d.invite([1; 16], &[gd])), &[gd]));
        let gw = m.add(by_d.membership(w.public(), Some(by_e.invite([2; 16], &[ge])), &[ge]));
        let gx = m.add(by_d.membership(x.public(), Some(by_w.invite([3; 16], &[gw])), &[gw]));
        let gy = m.add(by_x.membership(y.public(), Some(by_x.invite([4; 16], &[gx])), &[gx]));
        let by_owner = m.add(m.owner().taking_back(&[gw], &[gw]));
        let t_e = m.add(by_e.taking_back(&[gw], &[gx]));
        let t_x = m.add(by_x.taking_back(&[gy], &[gy]));
        orders.insert(t_e < t_x);
        assert_eq!(m.set.get(&t_e).unwrap().rank, m.set.get(&t_x).unwrap().rank);
        let res = m.set.resolution();
        assert_eq!(res.applied, alloc::vec![by_owner, t_e], "tag {tag}");
        assert!(
            res.effective.contains(&gx) && res.effective.contains(&gy),
            "tag {tag}"
        );
        assert_eq!(resolve(&m.set, None), res);
    }
    assert_eq!(orders.len(), 2, "both orders of the ids were tried");
}

/// Drawn record sets of nodes: the owner admits nodes 0 to 2; node 1 admits node 3 under node 0's
/// invite, node 0 admits node 4 under node 2's, node 3 admits node 5 under node 4's; then takings
/// back of drawn membership grants by drawn nodes (or the owner), admissions again of drawn nodes
/// and admissions of new ones, each under a drawn node's invite, on drawn parents; what is refused
/// is left out. The inviters' takings back among them.
fn draw_nodes(ops: &[Op]) -> Drawn {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let keys: Vec<Key> = (0..6)
        .map(|i| Key::of(&format!("drawn node {i}")))
        .collect();
    for k in &keys[..3] {
        m.add(m.owner().membership(k.public(), None, &m.heads()));
    }
    for (n, by, inviter) in [(3, 1, 0), (4, 0, 2), (5, 3, 4)] {
        let on = m.heads();
        let invite = Issuer::node(mesh, &keys[inviter]).invite([0x60 | n as u8; 16], &on);
        m.add(Issuer::node(mesh, &keys[by]).membership(keys[n].public(), Some(invite), &on));
    }
    for (n, o) in ops.iter().enumerate() {
        let ids: Vec<RecordId> = m.set.canonical().map(|h| h.record.id).collect();
        let end = ids.len() - usize::from(o.parents >> 12) % (ids.len() / 2 + 1);
        let recent = &ids[end.saturating_sub(12)..end];
        let picked: Vec<RecordId> = recent
            .iter()
            .enumerate()
            .filter(|(i, _)| o.parents >> i & 1 == 1)
            .map(|(_, id)| *id)
            .collect();
        let above = m.set.ancestors(&picked);
        let mut parents: Vec<RecordId> =
            picked.into_iter().filter(|p| !above.contains(p)).collect();
        if parents.is_empty() {
            parents = m.heads();
        }
        let by = &keys[usize::from(o.a) % 6];
        let owner = m.owner();
        let issuer = if o.a % 7 == 6 {
            owner
        } else {
            Issuer::node(mesh, by)
        };
        let inviter = Issuer::node(mesh, &keys[usize::from(o.c) % 6]);
        // A few tokens, so that some are used twice.
        let invite = inviter.invite([o.c >> 4; 16], &parents);
        let fresh = Key::of(&format!("drawn new node {n}"));
        let bytes = match o.kind % 3 {
            0 => {
                let grants: Vec<RecordId> = m
                    .set
                    .canonical()
                    .filter(|h| h.record.kind == RecordKind::Membership)
                    .map(|h| h.record.id)
                    .collect();
                issuer.taking_back(&[grants[usize::from(o.b) % grants.len()]], &parents)
            }
            1 => issuer.membership(keys[usize::from(o.b) % 6].public(), Some(invite), &parents),
            _ => issuer.membership(fresh.public(), Some(invite), &parents),
        };
        let _ = m.set.insert(&bytes).map(|_| m.made.push(bytes));
    }
    Drawn {
        mesh: m.id(),
        records: m.made,
        set: m.set,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Section 6 with the inviter above what its invite brought in: every insertion order of a
    /// drawn set of nodes, admissions and takings back gives the same set, digest and resolution,
    /// and the resolution kept as each record enters is the whole resolve's; no ended key counts.
    #[test]
    fn takings_back_by_inviters_in_every_order(ops in prop::collection::vec(op(), 1..40), seed in any::<u64>()) {
        let d = draw_nodes(&ops);
        let again = insert_all(d.mesh, &d.records, &shuffled(d.records.len(), seed));
        prop_assert_eq!(again.digest(), d.set.digest());
        prop_assert_eq!(again.encode(), d.set.encode());
        prop_assert_eq!(again.resolution(), d.set.resolution());
        prop_assert_eq!(d.set.resolution(), resolve(&d.set, None));
        let res = d.set.resolution();
        for k in &res.ended_keys {
            prop_assert!(!res.keys.contains_key(k), "an ended key counts for someone");
        }
    }
}
