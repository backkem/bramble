//! Records made for the tests: keys from fixed seeds, a builder that keeps a set's heads, and a
//! mesh with one record of every kind (the golden vectors' records, `spec/records.md`, section 9).

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use ed25519_dalek::{Signer as _, SigningKey};

use super::id;
use crate::hook::{Sign, Via};
use crate::make::{Issuer, Seed, seed};
use crate::model::{
    Action, Conditions, GrantTerms, Kind, MeshId, PrincipalId, Rate, RecordId, Resource,
    ResourceId, ScopeId, SystemKind, Target,
};
use crate::record::{SubjectText, Who};
use crate::set::{Entered, RecordSet, Refused};
use crate::view::node_id;

/// An Ed25519 key from a fixed seed: a test's signer.
pub(super) struct Key(SigningKey);

impl Key {
    pub(super) fn from_seed(seed: [u8; 32]) -> Key {
        Key(SigningKey::from_bytes(&seed))
    }

    /// A key whose seed is the SHA-256 of `tag`.
    pub(super) fn of(tag: &str) -> Key {
        Key::from_seed(id(tag))
    }
}

impl Sign for Key {
    fn public(&self) -> [u8; 32] {
        self.0.verifying_key().to_bytes()
    }

    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign(to_be_signed).to_bytes()
    }
}

/// `bramble-owner`'s fixed owner secret (its `tests/vectors/secret.txt`): 32 bytes of `0e`.
pub(super) const OWNER_SECRET: [u8; 32] = [0x0e; 32];

/// The mesh nonce `bramble-owner` derives from that secret's owner key.
pub(super) const OWNER_NONCE: &str =
    "b982392dc5f697589817c86151706354d5f6450b0a252f7f8005383db2260234";

pub(super) fn unhex<const N: usize>(text: &str) -> [u8; N] {
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

pub(super) fn unhex_vec(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

/// A record set being built, its heads kept: each record made on the heads is inserted at once.
pub(super) struct Mesh {
    pub(super) owner_key: Key,
    pub(super) seed: Seed,
    pub(super) set: RecordSet,
    /// Every record inserted, in the order it was.
    pub(super) made: Vec<Vec<u8>>,
}

impl Mesh {
    /// A mesh founded by the owner key whose seed is `secret`.
    pub(super) fn founded(secret: [u8; 32], nonce: [u8; 32]) -> Mesh {
        let owner_key = Key::from_seed(secret);
        let seed = seed(&owner_key, nonce);
        let mut set = RecordSet::new(seed.mesh);
        assert_eq!(
            set.insert(&seed.bytes),
            Ok(Entered::New(RecordId(seed.mesh.0)))
        );
        Mesh {
            owner_key,
            made: alloc::vec![seed.bytes.clone()],
            seed,
            set,
        }
    }

    /// The test mesh: `bramble-owner`'s fixed owner secret.
    pub(super) fn fixed() -> Mesh {
        Mesh::founded(OWNER_SECRET, unhex(OWNER_NONCE))
    }

    pub(super) fn id(&self) -> MeshId {
        self.seed.mesh
    }

    /// The set's heads: the records no other names as a parent.
    pub(super) fn heads(&self) -> Vec<RecordId> {
        heads(&self.set)
    }

    pub(super) fn owner(&self) -> Issuer<'_> {
        Issuer::owner(self.id(), &self.owner_key)
    }

    /// Inserts `bytes`, which must be admissible.
    pub(super) fn add(&mut self, bytes: Vec<u8>) -> RecordId {
        match self.set.insert(&bytes) {
            Ok(Entered::New(id)) => {
                self.made.push(bytes);
                id
            }
            other => panic!("not admitted: {other:?}"),
        }
    }

    /// Inserts `bytes`, which must be refused; the refusal.
    pub(super) fn refuse(&mut self, bytes: &[u8]) -> Refused {
        match self.set.insert(bytes) {
            Err(refused) => refused,
            Ok(entered) => panic!("admitted: {entered:?}"),
        }
    }
}

/// A set's heads.
pub(super) fn heads(set: &RecordSet) -> Vec<RecordId> {
    set.heads()
}

/// The mesh of the golden vectors: one record of every kind the set holds, and the records that
/// are never in it, each with a line that says what it is.
pub(super) struct EveryKind {
    pub(super) mesh: Mesh,
    /// Each record, in the order made, with what it is.
    pub(super) records: Vec<(&'static str, Vec<u8>)>,
    /// The records that are never in the set: an invite, a context, an instance statement.
    pub(super) outside: Vec<(&'static str, Vec<u8>)>,
    pub(super) node_a: Key,
    pub(super) node_b: Key,
    pub(super) alice: PrincipalId,
    pub(super) alice_key: Key,
    pub(super) bob: PrincipalId,
    pub(super) bob_key: Key,
    pub(super) photos: ScopeId,
    pub(super) family: [u8; 32],
}

/// 1 January 2027, in seconds.
pub(super) const T0: u64 = 1_798_761_600;

pub(super) fn every_kind() -> EveryKind {
    let mut m = Mesh::fixed();
    let mesh = m.id();
    let mut records: Vec<(&'static str, Vec<u8>)> = alloc::vec![(
        "seed: the owner key of bramble-owner's fixed secret, the mesh nonce",
        m.seed.bytes.clone()
    )];
    macro_rules! add {
        ($what:expr, $bytes:expr $(,)?) => {{
            let bytes: Vec<u8> = $bytes;
            records.push(($what, bytes.clone()));
            m.add(bytes)
        }};
    }
    let node_a = Key::of("node a");
    let node_b = Key::of("node b");
    let a = Issuer::node(mesh, &node_a);
    let heads = m.heads();
    let m1 = add!(
        "membership grant by the owner: node a",
        m.owner().membership(node_a.public(), None, &heads),
    );
    let invite = a.invite([0xa1; 16], &[m1]);
    let heads = m.heads();
    add!(
        "membership grant by node a: node b, under node a's invite",
        a.membership(node_b.public(), Some(invite.clone()), &heads),
    );
    let mut outside = alloc::vec![("invite by node a, token a1 x 16", invite)];

    let heads = m.heads();
    let alice = PrincipalId(
        add!(
            "statement: user alice",
            m.owner()
                .statement(SystemKind::User, None, "alice", false, &heads),
        )
        .0,
    );
    let alice_key = Key::of("alice");
    let heads = m.heads();
    add!(
        "credential binding: alice's key to alice, until 2028",
        m.owner()
            .binding(alice, alice_key.public(), Some(T0 + 31_536_000), &heads),
    );
    let heads = m.heads();
    let bob = PrincipalId(
        add!(
            "statement: user bob",
            m.owner()
                .statement(SystemKind::User, None, "bob", false, &heads),
        )
        .0,
    );
    let bob_key = Key::of("bob");
    let heads = m.heads();
    add!(
        "credential binding: bob's key to bob",
        m.owner().binding(bob, bob_key.public(), None, &heads),
    );
    let heads = m.heads();
    let photos = ScopeId(
        add!(
            "statement: scope photos",
            m.owner()
                .statement(SystemKind::Scope, None, "photos", false, &heads),
        )
        .0,
    );
    let heads = m.heads();
    let family = add!(
        "statement: group family",
        m.owner()
            .statement(SystemKind::Group, None, "family", false, &heads),
    )
    .0;
    let heads = m.heads();
    add!(
        "group member: alice in family",
        m.owner().group_member(Who::local(alice), family, &heads),
    );
    let heads = m.heads();
    add!(
        "name: user ally moved to alice",
        m.owner()
            .name(SystemKind::User, None, "ally", alice.0, &heads),
    );
    let default = m.seed.default;
    let heads = m.heads();
    let secret = add!(
        "statement: secret anthropic in default, a lease",
        m.owner()
            .statement(SystemKind::Secret, Some(default), "anthropic", true, &heads),
    )
    .0;
    let heads = m.heads();
    let pages = PrincipalId(
        add!(
            "statement: service pages in default",
            m.owner()
                .statement(SystemKind::Service, Some(default), "pages", false, &heads),
        )
        .0,
    );
    let toward = Target::Resource(Resource {
        scope: Some(default),
        kind: Kind::System(SystemKind::Destination),
        id: ResourceId::Text(String::from("https://api.example.com")),
        sub: None,
    });
    let every = Conditions {
        until: Some(T0 + 86_400),
        not_before: Some(T0),
        fresh: Some(60_000),
        rate: Some(Rate {
            n: 3,
            period_s: 3_600,
        }),
        via: Some([Via::Lan, Via::Link].into_iter().collect()),
        opened: None,
        methods: Some(
            ["GET", "POST"]
                .into_iter()
                .map(String::from)
                .collect::<BTreeSet<_>>(),
        ),
        toward: Some(toward),
        image: Some([[0x1a; 32]].into_iter().collect()),
        replicas: Some(2),
        count: Some(5),
    };
    let terms = GrantTerms {
        field: Some(String::from("x-api-key")),
        wait: Some(120_000),
        body: Some(204_800),
    };
    let heads = m.heads();
    add!(
        "grant: the pages service may read the secret anthropic, every condition and term",
        m.owner().grant(
            SubjectText::Who(Who::local(pages)),
            &[Action::Read],
            Target::Resource(Resource {
                scope: Some(default),
                kind: Kind::System(SystemKind::Secret),
                id: ResourceId::Bytes(secret),
                sub: None,
            }),
            every,
            terms,
            &heads,
        ),
    );
    let in_photos = Target::KindIn(photos, Kind::System(SystemKind::Bucket));
    let heads = m.heads();
    add!(
        "grant: alice may manage and grant the buckets of photos",
        m.owner().grant(
            SubjectText::Who(Who::local(alice)),
            &[Action::Read, Action::Write, Action::Manage, Action::Grant],
            in_photos.clone(),
            Conditions::default(),
            GrantTerms::default(),
            &heads,
        ),
    );
    let as_alice = Issuer {
        mesh,
        id: alice,
        key: &alice_key,
    };
    let heads = m.heads();
    add!(
        "grant by alice: family may read the buckets of photos, under alice's grant",
        as_alice.grant(
            SubjectText::Group(family),
            &[Action::Read],
            in_photos.clone(),
            Conditions::default(),
            GrantTerms::default(),
            &heads,
        ),
    );
    let heads = m.heads();
    let d1 = add!(
        "delegation: alice to bob, read and grant on the buckets of photos, a day",
        as_alice.delegation(
            Who::local(bob),
            &[Action::Read, Action::Grant],
            in_photos.clone(),
            T0 + 86_400,
            Conditions::default(),
            None,
            &heads,
        ),
    );
    let as_bob = Issuer {
        mesh,
        id: bob,
        key: &bob_key,
    };
    let heads = m.heads();
    let d2 = add!(
        "delegation passed on: bob to alice, read on the buckets of photos, an hour, under it",
        as_bob.delegation(
            Who::local(alice),
            &[Action::Read],
            in_photos,
            T0 + 3_600,
            Conditions::default(),
            Some(d1),
            &heads,
        ),
    );
    let heads = m.heads();
    add!(
        "taking back: alice ends bob's delegation, being above it",
        as_alice.taking_back(&[d2], &heads),
    );
    let heads = m.heads();
    add!(
        "sealing key: alice's X25519 key for her credential",
        as_alice.sealing_key([0x58; 32], &heads),
    );
    let heads = m.heads();
    let b = node_id(mesh, &node_b.public());
    outside.push((
        "context by node a for node b: alice asks, handed to photos-1, 60 s",
        a.context(
            b,
            Some(Who::local(alice)),
            None,
            None,
            "photos-1",
            T0,
            [0xc7; 16],
            &heads,
        ),
    ));
    outside.push((
        "instance statement by node a: instance pages-1 of pages, 10 min",
        a.instance(
            pages,
            Key::of("pages-1").public(),
            "pages-1",
            T0,
            T0 + 600,
            &heads,
        ),
    ));
    EveryKind {
        mesh: m,
        records,
        outside,
        node_a,
        node_b,
        alice,
        alice_key,
        bob,
        bob_key,
        photos,
        family,
    }
}
