//! Who asks (`spec/adapters.md`, `spec/credentials.md`): each adapter's evidence through
//! [`Core::ask`], what it proves and every refusal that matters; the port; the handed context and
//! the instance statement; and the law that a bad credential is never better than none.

// Test tables: wide tuples, and `Limits` set field by field as a point outside the crate must.
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::field_reassign_with_default,
    clippy::vec_init_then_push
)]

use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use proptest::prelude::*;
use sha2::{Digest as _, Sha256};

use super::fixture::{EveryKind, Key, OWNER_SECRET, T0, every_kind};
use super::{NOW, named};
use crate::cbor::encoded;
use crate::evidence::{key_info, proof_message, signature_base, signed_part};
use crate::hook::{
    Adapter, Addresses, Answer, Ask, Code, Core, Evidence, Fact, Instance, InstanceName, Limits,
    LocalGrants, Millis, Named, Point, Port, Sign, Via, Why,
};
use crate::make::Issuer;
use crate::model::{Action, Conditions, GrantTerms, Kind, RecordId, hex};
use crate::model::{SystemKind, Target};
use crate::record::{SubjectText, Who};
use crate::view::node_id;
use bramble_sigv4::{Request, canonical_request, string_to_sign};

/// When the boxes started: an hour before [`NOW`].
pub(super) const START: Millis = NOW - 3_600_000;
/// The box's address, as a `Host` names it.
pub(super) const HOST: &str = "[fd00::1]:8080";

pub(super) fn addresses() -> Addresses {
    Addresses::new([IpAddr::V6(Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 1))])
}

/// The mesh of every kind, and the cores of its two nodes holding all of it.
pub(super) struct Boxes {
    pub(super) e: EveryKind,
    pub(super) a: Core,
    pub(super) b: Core,
}

pub(super) fn core(e: &EveryKind, node: &str) -> Core {
    let mut c = Core::new(e.mesh.id(), Box::new(Key::of(node)), addresses(), START);
    for bytes in &e.mesh.made {
        c.insert(bytes).unwrap();
    }
    c
}

pub(super) fn boxes() -> Boxes {
    let e = every_kind();
    let (a, b) = (core(&e, "node a"), core(&e, "node b"));
    Boxes { e, a, b }
}

/// `sigv4` evidence (`spec/adapters.md`, section 1).
pub(super) fn sigv4_evidence(method: &str, target: &str, fields: &[(String, Vec<u8>)]) -> Vec<u8> {
    encoded(|e| {
        e.array(5);
        e.uint(1);
        e.bytes(method.as_bytes());
        e.bytes(target.as_bytes());
        e.array(fields.len());
        for (n, v) in fields {
            e.array(2);
            e.bytes(n.as_bytes());
            e.bytes(v);
        }
        e.text("http");
    })
}

/// `http-sig` evidence (section 2).
pub(super) fn http_evidence(method: &str, uri: &str, fields: &[(String, Vec<u8>)]) -> Vec<u8> {
    encoded(|e| {
        e.array(4);
        e.uint(2);
        e.bytes(method.as_bytes());
        e.bytes(uri.as_bytes());
        e.array(fields.len());
        for (n, v) in fields {
            e.array(2);
            e.bytes(n.as_bytes());
            e.bytes(v);
        }
    })
}

/// How a `sigv4` signature is made.
pub(super) enum Signer<'k> {
    /// `BRAMBLE1-ED25519` under a key.
    Key(&'k Key),
    /// `AWS4-HMAC-SHA256` under an instance credential.
    Hmac(&'k str, &'k str),
}

/// A request's fields signed as `sigv4`: `host`, the date, the body's hash and `extra`, signed
/// for `service` at `at`, with `Authorization` last. `host` is [`HOST`] unless `extra` names one.
pub(super) fn sigv4_signed(
    by: &Signer<'_>,
    service: &str,
    method: &str,
    target: &str,
    extra: &[(&str, &str)],
    body: &[u8],
    at: Millis,
) -> Vec<(String, Vec<u8>)> {
    let date = bramble_sigv4::date::format(at);
    let payload = hex(&Sha256::digest(body));
    let mut signed: Vec<(String, Vec<u8>)> = vec![
        ("x-amz-content-sha256".into(), payload.clone().into_bytes()),
        ("x-amz-date".into(), date.clone().into_bytes()),
    ];
    if !extra.iter().any(|(n, _)| *n == "host") {
        signed.push(("host".into(), HOST.into()));
    }
    for (n, v) in extra {
        signed.push(((*n).to_owned(), v.as_bytes().to_vec()));
    }
    signed.sort();
    let names: Vec<&str> = signed.iter().map(|(n, _)| n.as_str()).collect();
    let fields: Vec<(&str, &[u8])> = signed
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_slice()))
        .collect();
    let request = Request {
        method,
        target,
        fields: &fields,
    };
    let canonical = canonical_request(&request, &names, payload.as_bytes()).unwrap();
    let day = &date[..8];
    let scope = format!("{day}/bramble/{service}/aws4_request");
    let (algorithm, id, signature) = match by {
        Signer::Key(k) => {
            let text = string_to_sign("BRAMBLE1-ED25519", &date, &scope, &canonical);
            let message = [&b"bramble-membership owner request\0"[..], &text].concat();
            ("BRAMBLE1-ED25519", hex(&k.public()), hex(&k.sign(&message)))
        }
        Signer::Hmac(id, secret) => {
            let text = string_to_sign("AWS4-HMAC-SHA256", &date, &scope, &canonical);
            let mac = bramble_sigv4::hmac_v4(secret, day, "bramble", service, &text);
            ("AWS4-HMAC-SHA256", (*id).to_owned(), hex(&mac))
        }
    };
    let authorization = format!(
        "{algorithm} Credential={id}/{scope}, SignedHeaders={}, Signature={signature}",
        names.join(";")
    );
    signed.push(("authorization".into(), authorization.into_bytes()));
    signed
}

/// A request's fields signed as `http-sig` by `key`: `Content-Digest`, `Signature-Input`,
/// `Signature`, and `bramble-under` if `under`.
#[allow(clippy::too_many_arguments)]
pub(super) fn http_signed(
    key: &Key,
    method: &str,
    uri: &str,
    body: &[u8],
    created: u64,
    expires: u64,
    nonce: &str,
    under: Option<&str>,
) -> Vec<(String, Vec<u8>)> {
    let digest = format!("sha-256=:{}:", crate::b64::encode(&Sha256::digest(body)));
    let covered = if under.is_some() {
        " \"bramble-under\""
    } else {
        ""
    };
    let input = format!(
        "bramble=(\"@method\" \"@target-uri\" \"content-digest\"{covered});created={created};expires={expires};nonce=\"{nonce}\";keyid=\"{}\";alg=\"ed25519\";tag=\"bramble-access-v1\"",
        hex(&key.public())
    );
    let base = signature_base(
        method,
        uri,
        digest.as_bytes(),
        under.map(str::as_bytes),
        &input,
    );
    let signature = format!("bramble=:{}:", crate::b64::encode(&key.sign(&base)));
    let mut fields = vec![
        ("content-digest".to_owned(), digest.into_bytes()),
        ("signature-input".to_owned(), input.into_bytes()),
        ("signature".to_owned(), signature.into_bytes()),
    ];
    if let Some(u) = under {
        fields.push(("bramble-under".to_owned(), u.as_bytes().to_vec()));
    }
    fields
}

/// The link-proof evidence of `peer` dialing `own` (`spec/adapters.md`, section 3).
pub(super) fn link_evidence(
    own: &Key,
    peer: &Key,
    own_nonce: [u8; 32],
    peer_nonce: [u8; 32],
) -> Vec<u8> {
    let hello = |k: &Key, nonce: [u8; 32]| {
        let node = k.public();
        let key_signature = k.sign(&key_info(&node));
        let signature = k.sign(&signed_part(&node, &key_signature));
        [&[0x01, 3][..], &node, &nonce, &key_signature, &signature].concat()
    };
    let message = [
        &b"bramble-membership link proof\0"[..],
        &proof_message(&peer.public(), &own.public(), &own_nonce, &peer_nonce),
    ]
    .concat();
    let proof = [&[0x02][..], &peer.sign(&message)].concat();
    encoded(|e| {
        e.array(4);
        e.uint(3);
        e.bytes(&hello(own, own_nonce));
        e.bytes(&hello(peer, peer_nonce));
        e.bytes(&proof);
    })
}

/// An ask carrying `evidence` (none if empty).
pub(super) fn asking<'a>(
    point: Point,
    evidence: &'a [Evidence<'a>],
    handed: Option<&'a [u8]>,
    action: &'a str,
    resource: Named<'a>,
    facts: &'a [Fact<'a>],
) -> Ask<'a> {
    Ask {
        point,
        evidence,
        handed,
        action,
        resource,
        facts,
    }
}

pub(super) fn code(a: &Answer) -> Option<Code> {
    a.refusal().map(|r| r.code())
}

/// Who the line says asked.
pub(super) fn principal_of(a: &Answer) -> String {
    let line = a.line().unwrap_or_default();
    line.split(' ')
        .find_map(|p| p.strip_prefix("principal="))
        .unwrap_or_default()
        .to_owned()
}

/// The answer of `core` to a `sigv4` request at the store: `action` on `default/bucket/<bucket>`.
pub(super) fn store(
    core: &mut Core,
    point: Point,
    fields: &[(String, Vec<u8>)],
    method: &str,
    target: &str,
    action: &str,
    resource: Named<'_>,
    via: Via,
    at: Millis,
) -> Answer {
    let bytes = sigv4_evidence(method, target, fields);
    let ev = [Evidence {
        adapter: Adapter::Sigv4,
        bytes: &bytes,
    }];
    let facts = [Fact::Via(via)];
    core.ask(at, &asking(point, &ev, None, action, resource, &facts))
}

fn board() -> Named<'static> {
    named(Some("default"), "bucket", "board", Some("n1"))
}

#[test]
fn the_owners_signature_is_the_owner() {
    let Boxes { e, mut a, .. } = boxes();
    let owner = Signer::Key(&e.mesh.owner_key);
    let get = sigv4_signed(&owner, "s3", "GET", "/board/n1", &[], b"", NOW);
    let yes = store(
        &mut a,
        Point::Store,
        &get,
        "GET",
        "/board/n1",
        "read",
        board(),
        Via::Apps,
        NOW,
    );
    assert!(yes.allowed(), "{:?}", yes.line());
    assert!(
        principal_of(&yes).starts_with("user:owner#"),
        "{:?}",
        yes.line()
    );
    assert!(yes.line().unwrap().contains(" by=root"));
    // The signer the owner's tools use today gives the same: the core checks what they sign.
    let tool = bramble_sigv4::sign_as_owner(
        &bramble_keys::OwnerSecret::from_bytes(&OWNER_SECRET),
        "PUT",
        "/board/n1",
        HOST,
        b"a note",
        NOW,
    )
    .unwrap();
    let mut put = vec![("host".to_owned(), HOST.as_bytes().to_vec())];
    put.extend(
        tool.fields()
            .map(|(n, v)| (n.to_owned(), v.as_bytes().to_vec())),
    );
    let w = store(
        &mut a,
        Point::Store,
        &put,
        "PUT",
        "/board/n1",
        "write",
        board(),
        Via::Apps,
        NOW,
    );
    assert!(w.allowed(), "{:?}", w.line());
    assert_eq!(
        w.terms().content_sha256,
        Some(Sha256::digest(b"a note").into()),
        "the point holds the body to the signed hash"
    );
    // A write is taken once.
    let again = store(
        &mut a,
        Point::Store,
        &put,
        "PUT",
        "/board/n1",
        "write",
        board(),
        Via::Apps,
        NOW + 1,
    );
    assert_eq!(code(&again), Some(Code::BadCredential(Why::TakenOnce)));
    // A signature dated at or before the box's start may have been taken before it.
    let old = sigv4_signed(&owner, "s3", "PUT", "/board/n2", &[], b"", START);
    let before = store(
        &mut a,
        Point::Store,
        &old,
        "PUT",
        "/board/n2",
        "write",
        board(),
        Via::Apps,
        START + 60_000,
    );
    assert_eq!(code(&before), Some(Code::BadCredential(Why::BeforeStart)));
}

#[test]
fn sigv4_refusals_each_with_its_reason() {
    let Boxes { e, mut a, .. } = boxes();
    let owner = Signer::Key(&e.mesh.owner_key);
    let stranger = Key::of("stranger");
    let get = |by: &Signer<'_>, service: &str, at: Millis| {
        sigv4_signed(by, service, "GET", "/board/n1", &[], b"", at)
    };
    let set = |fields: &mut Vec<(String, Vec<u8>)>, name: &str, value: &[u8]| {
        for (n, v) in fields.iter_mut() {
            if n == name {
                *v = value.to_vec();
            }
        }
    };
    let mut cases: Vec<(&str, Vec<(String, Vec<u8>)>, &str, Point, Why)> = Vec::new();
    cases.push((
        "another service's signature",
        get(&owner, "bramble-access", NOW),
        "/board/n1",
        Point::Store,
        Why::Signature,
    ));
    cases.push((
        "an s3 signature at the access interface",
        get(&owner, "s3", NOW),
        "/board/n1",
        Point::AppObjects,
        Why::Signature,
    ));
    cases.push((
        "16 minutes behind",
        get(&owner, "s3", NOW - 16 * 60_000),
        "/board/n1",
        Point::Store,
        Why::Clock,
    ));
    cases.push((
        "a key the records bind to no one",
        get(&Signer::Key(&stranger), "s3", NOW),
        "/board/n1",
        Point::Store,
        Why::UnknownKey,
    ));
    cases.push((
        "a node's key: not a user's",
        get(&Signer::Key(&e.node_b), "s3", NOW),
        "/board/n1",
        Point::Store,
        Why::UnknownKey,
    ));
    cases.push((
        "an instance key no instance holds",
        get(&Signer::Hmac("pages-9", "00"), "s3", NOW),
        "/board/n1",
        Point::Store,
        Why::UnknownKey,
    ));
    let mut f = get(&owner, "s3", NOW);
    let auth = String::from_utf8(f.last().unwrap().1.clone()).unwrap();
    let flipped = format!("{}0", &auth[..auth.len() - 1]);
    let flipped = if flipped == auth {
        format!("{}1", &auth[..auth.len() - 1])
    } else {
        flipped
    };
    set(&mut f, "authorization", flipped.as_bytes());
    cases.push((
        "a signature changed",
        f,
        "/board/n1",
        Point::Store,
        Why::Signature,
    ));
    cases.push((
        "another path than signed",
        get(&owner, "s3", NOW),
        "/board/n2",
        Point::Store,
        Why::Signature,
    ));
    cases.push((
        "signed for another box's address",
        sigv4_signed(&owner, "s3", "GET", "/board/n1", &[], b"", NOW)
            .into_iter()
            .map(|(n, v)| {
                if n == "host" {
                    (n, b"[fd00::2]:8080".to_vec())
                } else {
                    (n, v)
                }
            })
            .collect(),
        "/board/n1",
        Point::Store,
        Why::Signature,
    ));
    cases.push((
        "a presigned URL",
        get(&owner, "s3", NOW),
        "/board/n1?X-Amz-Signature=00",
        Point::Store,
        Why::Malformed,
    ));
    let mut f = get(&owner, "s3", NOW);
    set(&mut f, "authorization", b"BRAMBLE1-ED25519 Credential=x");
    cases.push((
        "an Authorization that cannot be read",
        f,
        "/board/n1",
        Point::Store,
        Why::Malformed,
    ));
    let mut f = get(&owner, "s3", NOW);
    f.push(("bramble-under".into(), hex(&[7; 32]).into_bytes()));
    cases.push((
        "bramble-under sent but not signed",
        f,
        "/board/n1",
        Point::Store,
        Why::Malformed,
    ));
    let mut f = get(&owner, "s3", NOW);
    f.push(("x-amz-date".into(), b"20270101T000000Z".to_vec()));
    cases.push((
        "x-amz-date twice",
        f,
        "/board/n1",
        Point::Store,
        Why::Malformed,
    ));
    cases.push((
        "sigv4 at link admission",
        get(&owner, "s3", NOW),
        "/board/n1",
        Point::LinkAdmission,
        Why::Malformed,
    ));
    for (what, fields, target, point, why) in cases {
        let no = store(
            &mut a,
            point,
            &fields,
            "GET",
            target,
            "read",
            board(),
            Via::Apps,
            NOW,
        );
        assert_eq!(
            code(&no),
            Some(Code::BadCredential(why)),
            "{what}: {:?}",
            no.line()
        );
        assert!(no.line().unwrap().contains("principal=anyone"), "{what}");
        assert!(
            no.line()
                .unwrap()
                .contains("code=bad-credential missing=credential"),
            "{what}"
        );
    }
    // A PUT that does not sign its body.
    let mut f = sigv4_signed(&owner, "s3", "PUT", "/board/n1", &[], b"", NOW);
    set(&mut f, "x-amz-content-sha256", b"UNSIGNED-PAYLOAD");
    let no = store(
        &mut a,
        Point::Store,
        &f,
        "PUT",
        "/board/n1",
        "write",
        board(),
        Via::Apps,
        NOW,
    );
    assert_eq!(code(&no), Some(Code::BadCredential(Why::Malformed)));
    // A name in Host is taken as it is.
    let named_host = sigv4_signed(
        &owner,
        "s3",
        "GET",
        "/board/n1",
        &[("host", "box.example")],
        b"",
        NOW,
    );
    let yes = store(
        &mut a,
        Point::Store,
        &named_host,
        "GET",
        "/board/n1",
        "read",
        board(),
        Via::Apps,
        NOW,
    );
    assert!(yes.allowed());
    // An address the box is given later is its own from then on; the one it had no longer is.
    let moved = sigv4_signed(
        &owner,
        "s3",
        "GET",
        "/board/n1",
        &[("host", "[fd00::2]:8080")],
        b"",
        NOW,
    );
    let before = store(
        &mut a,
        Point::Store,
        &moved,
        "GET",
        "/board/n1",
        "read",
        board(),
        Via::Apps,
        NOW,
    );
    assert_eq!(code(&before), Some(Code::BadCredential(Why::Signature)));
    a.addresses(Addresses::new([IpAddr::V6(Ipv6Addr::new(
        0xfd00, 0, 0, 0, 0, 0, 0, 2,
    ))]));
    let after = store(
        &mut a,
        Point::Store,
        &moved,
        "GET",
        "/board/n1",
        "read",
        board(),
        Via::Apps,
        NOW,
    );
    assert!(after.allowed(), "{:?}", after.refusal());
    let old = sigv4_signed(&owner, "s3", "GET", "/board/n1", &[], b"", NOW);
    let gone = store(
        &mut a,
        Point::Store,
        &old,
        "GET",
        "/board/n1",
        "read",
        board(),
        Via::Apps,
        NOW,
    );
    assert_eq!(code(&gone), Some(Code::BadCredential(Why::Signature)));
}

#[test]
fn a_full_memory_refuses_rather_than_forgets() {
    let Boxes { e, mut a, .. } = boxes();
    a.once_at_most(2);
    let owner = Signer::Key(&e.mesh.owner_key);
    let put = |path: &str, at: Millis| sigv4_signed(&owner, "s3", "PUT", path, &[], b"", at);
    let first = put("/board/n1", NOW);
    for (path, at) in [("/board/n1", NOW), ("/board/n2", NOW + 1_000)] {
        let f = if path == "/board/n1" {
            first.clone()
        } else {
            put(path, at)
        };
        let yes = store(
            &mut a,
            Point::Store,
            &f,
            "PUT",
            path,
            "write",
            board(),
            Via::Apps,
            at,
        );
        assert!(yes.allowed(), "{:?}", yes.refusal());
    }
    // A third write while both are remembered: 429, until the first one's 15 minutes end.
    let third = put("/board/n3", NOW + 2_000);
    let full = store(
        &mut a,
        Point::Store,
        &third,
        "PUT",
        "/board/n3",
        "write",
        board(),
        Via::Apps,
        NOW + 2_000,
    );
    let refusal = full.refusal().unwrap();
    assert_eq!(refusal.code(), Code::Condition(crate::hook::Which::Rate));
    assert_eq!(refusal.status(), 429);
    assert_eq!(
        refusal.retry_after(),
        Some(899),
        "the first ends 898.001 s on"
    );
    // The first is still refused as taken: it was not forgotten to make room.
    let again = store(
        &mut a,
        Point::Store,
        &first,
        "PUT",
        "/board/n1",
        "write",
        board(),
        Via::Apps,
        NOW + 3_000,
    );
    assert_eq!(code(&again), Some(Code::BadCredential(Why::TakenOnce)));
    // Once the first one's window ends, there is room; a fresh signature is taken.
    let later = NOW + 15 * 60_000 + 1;
    let fresh = put("/board/n3", later);
    let yes = store(
        &mut a,
        Point::Store,
        &fresh,
        "PUT",
        "/board/n3",
        "write",
        board(),
        Via::Apps,
        later,
    );
    assert!(yes.allowed(), "{:?}", yes.refusal());
}

#[test]
fn no_signature_is_anyone() {
    let Boxes { mut a, .. } = boxes();
    let fields = vec![("host".to_owned(), HOST.as_bytes().to_vec())];
    let read = store(
        &mut a,
        Point::Store,
        &fields,
        "GET",
        "/board/n1",
        "read",
        board(),
        Via::Lan,
        NOW,
    );
    assert!(
        read.allowed(),
        "G5: anyone reads default's buckets from the LAN"
    );
    assert!(principal_of(&read) == "anyone");
    let write = store(
        &mut a,
        Point::Store,
        &fields,
        "PUT",
        "/board/n1",
        "write",
        board(),
        Via::Lan,
        NOW,
    );
    assert_eq!(code(&write), Some(Code::NotGranted));
}

#[test]
fn a_users_key_and_an_instance_key() {
    let Boxes { e, mut a, .. } = boxes();
    // Alice's bound key signs as she does: she reads the buckets of photos.
    let album = named(Some("photos"), "bucket", "album", None);
    let f = sigv4_signed(
        &Signer::Key(&e.alice_key),
        "s3",
        "GET",
        "/album",
        &[],
        b"",
        NOW,
    );
    let yes = store(
        &mut a,
        Point::Store,
        &f,
        "GET",
        "/album",
        "read",
        album,
        Via::Apps,
        NOW,
    );
    assert!(yes.allowed(), "{:?}", yes.line());
    assert!(principal_of(&yes).starts_with("user:ally#"));
    // An instance its node started: its key is its service's, the line names the instance.
    let instance =
        Instance::new(InstanceName::new("pages-1").unwrap(), "default", "pages").unwrap();
    let cred = a.started(instance, [0x51; 32]);
    assert_eq!(cred.id(), "pages-1");
    let secret = cred.secret().to_owned();
    let f = sigv4_signed(
        &Signer::Hmac("pages-1", &secret),
        "s3",
        "GET",
        "/board/n1",
        &[],
        b"",
        NOW,
    );
    let no = store(
        &mut a,
        Point::Store,
        &f,
        "GET",
        "/board/n1",
        "read",
        board(),
        Via::Apps,
        NOW,
    );
    assert!(
        !no.allowed() && !matches!(code(&no), Some(Code::BadCredential(_))),
        "pages holds no grant on board from the apps"
    );
    let line = no.line().unwrap();
    assert!(line.contains("principal=service:default/pages#"), "{line}");
    assert!(line.contains(" instance=pages-1 "), "{line}");
    // Stopped, it stands for nothing.
    a.stopped(&InstanceName::new("pages-1").unwrap());
    let gone = store(
        &mut a,
        Point::Store,
        &f,
        "GET",
        "/board/n1",
        "read",
        board(),
        Via::Apps,
        NOW,
    );
    assert_eq!(code(&gone), Some(Code::BadCredential(Why::UnknownKey)));
}

#[test]
fn http_signatures() {
    let Boxes { e, mut a, .. } = boxes();
    let uri = "https://[fd00::1]:8443/_access/check";
    let nonce = "0123456789abcdef0123456789abcdef";
    let album = || named(Some("photos"), "bucket", "album", None);
    let send = |a: &mut Core, fields: &[(String, Vec<u8>)], method: &str, uri: &str, at: Millis| {
        let bytes = http_evidence(method, uri, fields);
        let ev = [Evidence {
            adapter: Adapter::HttpSig,
            bytes: &bytes,
        }];
        let facts = [Fact::Via(Via::Apps)];
        a.ask(
            at,
            &asking(Point::Between, &ev, None, "read", album(), &facts),
        )
    };
    let t = T0;
    let ok = http_signed(&e.alice_key, "POST", uri, b"{}", t, t + 300, nonce, None);
    let yes = send(&mut a, &ok, "POST", uri, NOW);
    assert!(yes.allowed(), "{:?} {:?}", yes.line(), yes.refusal());
    assert!(principal_of(&yes).starts_with("user:ally#"));
    assert_eq!(
        yes.terms().content_sha256,
        Some(Sha256::digest(b"{}").into())
    );
    // Its nonce is taken once.
    let again = send(&mut a, &ok, "POST", uri, NOW + 1);
    assert_eq!(code(&again), Some(Code::BadCredential(Why::TakenOnce)));
    let n = |i: u8| format!("{:032x}", u128::from(i));
    let mut cases: Vec<(&str, Vec<(String, Vec<u8>)>, &str, &str, Millis, Why)> = vec![
        (
            "another method than signed",
            http_signed(&e.alice_key, "POST", uri, b"", t, t + 60, &n(1), None),
            "PUT",
            uri,
            NOW,
            Why::Signature,
        ),
        (
            "another URI than signed",
            http_signed(&e.alice_key, "POST", uri, b"", t, t + 60, &n(2), None),
            "POST",
            "https://[fd00::1]:8443/_access/connect",
            NOW,
            Why::Signature,
        ),
        (
            "expired",
            http_signed(&e.alice_key, "POST", uri, b"", t, t + 60, &n(3), None),
            "POST",
            uri,
            NOW + 61_000,
            Why::Clock,
        ),
        (
            "created 16 minutes ago",
            http_signed(
                &e.alice_key,
                "POST",
                uri,
                b"",
                t - 960,
                t - 840,
                &n(4),
                None,
            ),
            "POST",
            uri,
            NOW,
            Why::Clock,
        ),
        (
            "expires 301 s after created",
            http_signed(&e.alice_key, "POST", uri, b"", t, t + 301, &n(5), None),
            "POST",
            uri,
            NOW,
            Why::Malformed,
        ),
        (
            "a key bound to no one",
            http_signed(
                &Key::of("stranger"),
                "POST",
                uri,
                b"",
                t,
                t + 60,
                &n(6),
                None,
            ),
            "POST",
            uri,
            NOW,
            Why::UnknownKey,
        ),
        (
            "signed for another box's address",
            http_signed(
                &e.alice_key,
                "POST",
                "https://[fd00::2]/x",
                b"",
                t,
                t + 60,
                &n(7),
                None,
            ),
            "POST",
            "https://[fd00::2]/x",
            NOW,
            Why::Signature,
        ),
    ];
    let mut spaced = http_signed(&e.alice_key, "POST", uri, b"", t, t + 60, &n(8), None);
    spaced[1].1 = String::from_utf8(spaced[1].1.clone())
        .unwrap()
        .replace(";created", "; created")
        .into_bytes();
    cases.push((
        "a second spelling of Signature-Input",
        spaced,
        "POST",
        uri,
        NOW,
        Why::Malformed,
    ));
    let mut padded = http_signed(&e.alice_key, "POST", uri, b"", t, t + 60, &n(9), None);
    padded[2].1.insert(9, b' ');
    cases.push((
        "a second spelling of Signature",
        padded,
        "POST",
        uri,
        NOW,
        Why::Malformed,
    ));
    let mut no_digest = http_signed(&e.alice_key, "POST", uri, b"", t, t + 60, &n(10), None);
    no_digest.remove(0);
    cases.push((
        "no Content-Digest",
        no_digest,
        "POST",
        uri,
        NOW,
        Why::Malformed,
    ));
    let mut other_body = http_signed(&e.alice_key, "POST", uri, b"", t, t + 60, &n(11), None);
    other_body[0].1 =
        format!("sha-256=:{}:", crate::b64::encode(&Sha256::digest(b"more"))).into_bytes();
    cases.push((
        "a body added on the way",
        other_body,
        "POST",
        uri,
        NOW,
        Why::Signature,
    ));
    let mut under = http_signed(&e.alice_key, "POST", uri, b"", t, t + 60, &n(12), None);
    under.push(("bramble-under".into(), hex(&[7; 32]).into_bytes()));
    cases.push((
        "bramble-under not covered",
        under,
        "POST",
        uri,
        NOW,
        Why::Malformed,
    ));
    for (what, fields, method, uri, at, why) in cases {
        let no = send(&mut a, &fields, method, uri, at);
        assert_eq!(
            code(&no),
            Some(Code::BadCredential(why)),
            "{what}: {:?}",
            no.refusal()
        );
    }
    // Nothing that claims a signature is nobody.
    let none = send(&mut a, &[], "POST", uri, NOW);
    assert_eq!(code(&none), Some(Code::NotGranted));
    assert_eq!(principal_of(&none), "anyone");
}

#[test]
fn an_instance_statement_names_a_replica_of_another_box() {
    let Boxes { mut a, mut b, e } = boxes();
    let replica = Key::of("pages-1's own key");
    let pages = Instance::new(InstanceName::new("pages-1").unwrap(), "default", "pages")
        .unwrap()
        .with_key(replica.public());
    a.started(pages, [0x52; 32]);
    let name = InstanceName::new("pages-1").unwrap();
    let statement = a.statement(NOW, &name).unwrap();
    let uri = "https://[fd00::1]/board";
    let send = |b: &mut Core, key: &Key, statement: &str, nonce: &str, at: Millis| {
        let mut fields = http_signed(
            key,
            "GET",
            uri,
            b"",
            at / 1_000,
            at / 1_000 + 60,
            nonce,
            None,
        );
        fields.push(("bramble-instance".into(), statement.as_bytes().to_vec()));
        let bytes = http_evidence("GET", uri, &fields);
        let ev = [Evidence {
            adapter: Adapter::HttpSig,
            bytes: &bytes,
        }];
        b.ask(at, &asking(Point::Between, &ev, None, "read", board(), &[]))
    };
    let at_b = send(
        &mut b,
        &replica,
        &statement,
        "aa000000000000000000000000000001",
        NOW,
    );
    let line = at_b.line().unwrap();
    assert!(line.contains("principal=service:default/pages#"), "{line}");
    assert!(line.contains(" instance=pages-1 "), "{line}");
    // Signed by another key than it states.
    let other = send(
        &mut b,
        &Key::of("not pages-1"),
        &statement,
        "aa000000000000000000000000000002",
        NOW,
    );
    assert_eq!(code(&other), Some(Code::BadCredential(Why::Signature)));
    // Past its 600 s.
    let late = send(
        &mut b,
        &replica,
        &statement,
        "aa000000000000000000000000000003",
        NOW + 601_000,
    );
    assert_eq!(code(&late), Some(Code::BadCredential(Why::Clock)));
    // Stated by a box that is no member.
    let stranger = Key::of("a stranger's node");
    let forged = Issuer::node(e.mesh.id(), &stranger).instance(
        crate::model::PrincipalId(e.mesh.set.ids().last().unwrap().0),
        replica.public(),
        "pages-1",
        T0,
        T0 + 600,
        &e.mesh.heads(),
    );
    let forged = crate::b64::encode_url(&forged);
    let no = send(
        &mut b,
        &replica,
        &forged,
        "aa000000000000000000000000000004",
        NOW,
    );
    assert_eq!(code(&no), Some(Code::BadCredential(Why::UnknownKey)));
}

#[test]
fn a_links_proof() {
    let Boxes { e, mut a, .. } = boxes();
    let link = |a: &mut Core, bytes: &[u8], point: Point, action: &str| {
        let ev = [Evidence {
            adapter: Adapter::LinkProof,
            bytes,
        }];
        let n = Named {
            scope: None,
            kind: "mesh",
            id: crate::hook::NamedId::Bytes(e.mesh.id().0),
            subresource: None,
        };
        a.ask(
            NOW,
            &asking(point, &ev, None, action, n, &[Fact::Via(Via::Link)]),
        )
    };
    // Node b, a member, proves its key: connect on the mesh, by its membership grant.
    let member = link_evidence(&e.node_a, &e.node_b, [1; 32], [2; 32]);
    let yes = link(&mut a, &member, Point::LinkAdmission, "connect");
    assert!(yes.allowed(), "{:?}", yes.line());
    assert!(principal_of(&yes).starts_with("node:"), "{:?}", yes.line());
    // A stranger proves its key: anyone on a link, whose only grant is the join (G4).
    let stranger = Key::of("a stranger's node");
    let outsider = link_evidence(&e.node_a, &stranger, [1; 32], [3; 32]);
    assert_eq!(
        code(&link(&mut a, &outsider, Point::LinkAdmission, "connect")),
        Some(Code::NotGranted)
    );
    assert!(link(&mut a, &outsider, Point::LinkAdmission, "invoke").allowed());
    // A proof for another challenge.
    let mut stale = link_evidence(&e.node_a, &e.node_b, [1; 32], [2; 32]);
    let fresh = link_evidence(&e.node_a, &e.node_b, [9; 32], [2; 32]);
    let n = stale.len();
    stale[n - 64..].copy_from_slice(&fresh[n - 64..]);
    assert_eq!(
        code(&link(&mut a, &stale, Point::LinkAdmission, "connect")),
        Some(Code::BadCredential(Why::Signature))
    );
    // A hello said to be this box's that is another's, and this box's own id as the peer.
    let not_ours = link_evidence(&e.node_b, &stranger, [1; 32], [3; 32]);
    assert_eq!(
        code(&link(&mut a, &not_ours, Point::LinkAdmission, "connect")),
        Some(Code::BadCredential(Why::Malformed))
    );
    let ourselves = link_evidence(&e.node_a, &e.node_a, [1; 32], [3; 32]);
    assert_eq!(
        code(&link(&mut a, &ourselves, Point::LinkAdmission, "connect")),
        Some(Code::BadCredential(Why::Malformed))
    );
    // A link's proof anywhere but link admission.
    assert_eq!(
        code(&link(&mut a, &member, Point::Store, "connect")),
        Some(Code::BadCredential(Why::Malformed))
    );
}

#[test]
fn reserved_adapters_and_evidence_that_cannot_be_read() {
    let Boxes { mut a, .. } = boxes();
    let one = |a: &mut Core, adapter: Adapter, bytes: &[u8]| {
        let ev = [Evidence { adapter, bytes }];
        a.ask(
            NOW,
            &asking(
                Point::Ingress,
                &ev,
                None,
                "read",
                board(),
                &[Fact::Via(Via::Lan)],
            ),
        )
    };
    let bearer = |tls: bool| {
        encoded(|e| {
            e.array(3);
            e.uint(4);
            e.bytes(b"a token");
            e.bool(tls);
        })
    };
    let cases: Vec<(&str, Adapter, Vec<u8>, Why)> = vec![
        (
            "a bearer token without TLS",
            Adapter::Bearer,
            bearer(false),
            Why::Malformed,
        ),
        (
            "a bearer token before rung W9",
            Adapter::Bearer,
            bearer(true),
            Why::UnknownKey,
        ),
        (
            "mesh-link, rung H1's",
            Adapter::MeshLink,
            encoded(|e| {
                e.array(1);
                e.uint(5);
            }),
            Why::Malformed,
        ),
        (
            "url-grant, reserved",
            Adapter::Sigv4,
            encoded(|e| {
                e.array(2);
                e.uint(6);
                e.bytes(b"x");
            }),
            Why::Malformed,
        ),
        (
            "evidence of another adapter than named",
            Adapter::HttpSig,
            sigv4_evidence("GET", "/", &[]),
            Why::Malformed,
        ),
        (
            "not CBOR of the profile",
            Adapter::Sigv4,
            vec![0xff, 0x00],
            Why::Malformed,
        ),
        (
            "bytes after the evidence",
            Adapter::Sigv4,
            [sigv4_evidence("GET", "/", &[]), vec![0]].concat(),
            Why::Malformed,
        ),
    ];
    for (what, adapter, bytes, why) in cases {
        let no = one(&mut a, adapter, &bytes);
        assert_eq!(
            code(&no),
            Some(Code::BadCredential(why)),
            "{what}: {:?}",
            no.refusal()
        );
    }
    // Two evidences: who asks must never be in doubt.
    let none = sigv4_evidence("GET", "/", &[]);
    let ev = [
        Evidence {
            adapter: Adapter::Sigv4,
            bytes: &none,
        },
        Evidence {
            adapter: Adapter::Sigv4,
            bytes: &none,
        },
    ];
    let no = a.ask(
        NOW,
        &asking(
            Point::Store,
            &ev,
            None,
            "read",
            board(),
            &[Fact::Via(Via::Lan)],
        ),
    );
    assert_eq!(code(&no), Some(Code::BadCredential(Why::Malformed)));
}

#[test]
fn a_device_is_known_by_its_port_and_its_local_grants() {
    let Boxes { mut a, .. } = boxes();
    let at = Port::Address(IpAddr::V4(Ipv4Addr::new(169, 254, 1, 2)));
    let meeting = Instance::new(InstanceName::new("meeting").unwrap(), "system", "meeting")
        .unwrap()
        .at(at);
    a.started(meeting, [0x53; 32]);
    let mut local = LocalGrants::new();
    let relay = named(
        Some("system"),
        "destination",
        "https:relay.example:443",
        None,
    );
    let mut limits = Limits::default();
    limits.methods = vec!["GET".into(), "POST".into()];
    local
        .grant("system", "meeting", &["invoke"], &relay, limits)
        .unwrap();
    a.local_grants(local);
    let out = |a: &mut Core, port: Port, method: &'static str| {
        let facts = [
            Fact::Port(port),
            Fact::Method(method),
            Fact::Destination {
                scheme: "https",
                host: "relay.example",
                port: 443,
                path: "/",
            },
        ];
        let n = named(
            Some("system"),
            "destination",
            "https:relay.example:443",
            None,
        );
        a.ask(NOW, &asking(Point::OutSide, &[], None, "invoke", n, &facts))
    };
    let yes = out(&mut a, at, "POST");
    assert!(yes.allowed(), "{:?}", yes.line());
    let line = yes.line().unwrap();
    assert!(line.contains("principal=service:system/meeting#"), "{line}");
    assert!(
        line.contains(" instance=meeting ") && line.contains(" by=local"),
        "{line}"
    );
    assert_eq!(
        code(&out(&mut a, at, "DELETE")),
        Some(Code::Condition(crate::hook::Which::Methods))
    );
    // Another address of the segment is no device the node started there: anyone.
    let elsewhere = Port::Address(IpAddr::V4(Ipv4Addr::new(169, 254, 1, 9)));
    let no = out(&mut a, elsewhere, "POST");
    assert_eq!(code(&no), Some(Code::NotGranted));
    assert_eq!(principal_of(&no), "anyone");
    // Stopped, its port is nobody's.
    a.stopped(&InstanceName::new("meeting").unwrap());
    assert_eq!(code(&out(&mut a, at, "POST")), Some(Code::NotGranted));
    // A local grant's target is in scope system.
    let elsewhere = named(Some("default"), "bucket", "board", None);
    assert!(
        LocalGrants::new()
            .grant(
                "system",
                "meeting",
                &["read"],
                &elsewhere,
                Limits::default()
            )
            .is_err()
    );
    // Nor `grant`, a rate of nothing, or a method as no HTTP names it.
    let relay = named(Some("system"), "destination", "*", None);
    let bad = |limits: Limits, actions: &[&str]| {
        LocalGrants::new()
            .grant("system", "meeting", actions, &relay, limits)
            .is_err()
    };
    assert!(bad(Limits::default(), &["grant"]));
    assert!(bad(Limits::default(), &[]));
    let mut zero = Limits::default();
    zero.rate = Some((0, 3_600));
    assert!(bad(zero, &["invoke"]));
    let mut lower = Limits::default();
    lower.methods = vec!["get".into()];
    assert!(bad(lower, &["invoke"]));
    assert!(!bad(Limits::default(), &["invoke"]));
}

/// Decision 0127: what a page of the box's own is opened by, through the core: nothing shown, a ticket once and not over a start of the box, the
/// cookie it brings, and a page of another site with all of that.
#[test]
fn a_page_of_the_boxs_own_opens_by_what_its_key_makes() {
    use crate::hook::{Opener, Page, PageKey, Shown, Which};
    let Boxes { mut a, .. } = boxes();
    let bench = InstanceName::new("workbench").unwrap();
    a.started(
        Instance::new(bench, "system", "workbench").unwrap(),
        [0x57; 32],
    );
    let key = PageKey::new([0x4b; 32]);
    let mut local = LocalGrants::new();
    local
        .at_this_machine("workbench", key.clone(), Opener::Command)
        .unwrap();
    a.local_grants(local);
    let page = "http://workbench.localhost:8023";
    let own = Page {
        host: b"workbench.localhost:8023",
        ..Page::default()
    };
    let mut visit_at = |now, target: &str, cookie: Option<&str>, site| {
        let cookie = cookie.map(|its| ("cookie".to_owned(), its.as_bytes().to_vec()));
        let facts = [
            Fact::Via(Via::Loopback),
            Fact::Method("GET"),
            Fact::Page(Page { site, ..own }),
            Fact::Shown(Shown {
                fields: cookie.as_slice(),
                target,
            }),
        ];
        let n = named(Some("system"), "service", "workbench", None);
        a.ask(now, &asking(Point::Ingress, &[], None, "invoke", n, &facts))
    };
    // Made before the box started, an hour before this, and in time by the clock.
    let start = NOW - 3_600_000;
    for (made, taken) in [(start - 60_000, false), (start - 1, false), (start, true)] {
        let ticket = key.address(page, made).replace(page, "/");
        let came = visit_at(start + 1_000, &ticket, None, None);
        assert_eq!(came.allowed(), taken, "{made}");
        let why = (!taken).then_some(Code::BadCredential(Why::BeforeStart));
        assert_eq!(code(&came), why);
    }
    let mut visit = |target: &str, cookie: Option<&str>, site| visit_at(NOW, target, cookie, site);
    let ticket = |made| key.address(page, made).replace(page, "/");
    let no = visit("/", None, None);
    assert_eq!(code(&no), Some(Code::Condition(Which::Opened)));
    let words = no.refusal().unwrap();
    assert!(words.status() == 403 && words.words().contains("workbench address"));
    // A page of another site does not spend it.
    let cross: Option<&[u8]> = Some(b"cross-site");
    let spends = visit(&ticket(NOW), None, cross);
    assert_eq!(code(&spends), Some(Code::Condition(Which::Page)));
    let yes = visit(&ticket(NOW), None, None);
    let entry = yes.entry().expect("it is sent on").clone();
    assert_eq!(entry.to, "/");
    let (used, cookie) = (
        visit(&ticket(NOW), None, None),
        entry.cookie.split(';').next(),
    );
    assert_eq!(code(&used), Some(Code::BadCredential(Why::TakenOnce)));
    assert!(used.entry().is_none() && !used.line().unwrap().contains(&key.text()));
    let has = visit("/screen", cookie, None);
    assert!(has.allowed() && has.entry().is_none());
    assert_eq!(
        code(&visit("/screen", cookie, cross)),
        Some(Code::Condition(Which::Page))
    );
    assert!(visit(&ticket(NOW), cookie, None).entry().is_some());
    let old = visit(&ticket(NOW - 601_000), None, None);
    assert_eq!(code(&old), Some(Code::Condition(Which::Opened)));
}

/// Decision 0096: a page of the box's own is opened to whoever is at its machine by the node's
/// local grant, through the machine's loopback alone, to no page of another site, and to nothing
/// else of the box; and a device's connection that lasts is asked about again and ends when the
/// device does.
#[test]
fn a_page_of_the_boxs_own_is_its_machines_alone_and_what_lasts_is_asked_again() {
    use crate::hook::{Opener, Page, PageKey, Shown, Validity};
    let Boxes { mut a, .. } = boxes();
    let at = Port::Address(IpAddr::V4(Ipv4Addr::new(169, 254, 1, 6)));
    let name = InstanceName::new("workbench").unwrap();
    let bench = Instance::new(name.clone(), "system", "workbench")
        .unwrap()
        .at(at);
    a.started(bench, [0x57; 32]);
    let host = "tunnel:api.example:443";
    let far = |id| named(Some("system"), "destination", id, None);
    let key = PageKey::new([0x4b; 32]);
    let bearer = format!("Bearer {}", key.text()).into_bytes();
    let bearer = [("authorization".to_owned(), bearer)];
    let shows = Shown {
        fields: &bearer,
        target: "/keys",
    };
    let mut local = LocalGrants::new();
    local
        .grant(
            "system",
            "workbench",
            &["connect"],
            &far(host),
            Limits::default(),
        )
        .unwrap()
        .at_this_machine("workbench", key.clone(), Opener::App)
        .unwrap();
    a.local_grants(local);
    let own = Page {
        host: b"workbench.localhost:8023",
        origin: Some(b"http://workbench.localhost:8023"),
        ..Page::default()
    };
    let other = Page {
        origin: Some(b"https://elsewhere.example"),
        ..own
    };
    let mut visit = |service, action, via, page| {
        let facts = [
            Fact::Via(via),
            Fact::Method("POST"),
            Fact::Page(page),
            Fact::Shown(shows),
        ];
        let n = named(Some("system"), "service", service, None);
        a.ask(NOW, &asking(Point::Ingress, &[], None, action, n, &facts))
    };
    let yes = visit("workbench", "invoke", Via::Loopback, own);
    assert!(yes.allowed(), "{:?}", yes.line());
    assert_eq!(principal_of(&yes), "anyone");
    assert_eq!(
        code(&visit("workbench", "invoke", Via::Loopback, other)),
        Some(Code::Condition(crate::hook::Which::Page))
    );
    assert_eq!(
        code(&visit("workbench", "invoke", Via::Lan, own)),
        Some(Code::Condition(crate::hook::Which::Via))
    );
    for (service, action) in [("workbench", "connect"), ("meeting", "invoke")] {
        assert_eq!(
            code(&visit(service, action, Via::Loopback, own)),
            Some(Code::NotGranted),
            "{service} {action}"
        );
    }
    // An app's box sends whoever shows nothing to the app, and to no command.
    let facts = [
        Fact::Via(Via::Loopback),
        Fact::Method("GET"),
        Fact::Page(own),
    ];
    let n = named(Some("system"), "service", "workbench", None);
    let no = a.ask(NOW, &asking(Point::Ingress, &[], None, "invoke", n, &facts));
    assert_eq!(code(&no), Some(Code::Condition(crate::hook::Which::Opened)));
    let words = no.refusal().unwrap().words();
    assert!(words.contains("open it there") && !words.contains("brambled"));
    // The device's own connection out, to the host named and to no other, for ten seconds.
    let mut out = |id| {
        let facts = [Fact::Port(at), Fact::Lasts];
        a.ask(
            NOW,
            &asking(Point::ConnectOut, &[], None, "connect", far(id), &facts),
        )
    };
    let yes = out(host);
    assert!(yes.allowed(), "{:?}", yes.line());
    assert_eq!(yes.valid(), Validity::Until(NOW + 10_000));
    for elsewhere in ["tunnel:api.example:80", "tunnel:other.example:443"] {
        assert_eq!(code(&out(elsewhere)), Some(Code::NotGranted), "{elsewhere}");
    }
    // The Internet, all of it, once that is granted: public addresses, and none of the machine's
    // networks, whoever asks.
    let mut local = LocalGrants::new();
    local
        .grant(
            "system",
            "workbench",
            &["connect"],
            &named(Some("system"), "internet", "*", None),
            Limits::default(),
        )
        .unwrap();
    a.local_grants(local);
    let own = [("2606:4700:aa::7".parse().unwrap(), 64)];
    let mut dial = |id, networks: bool| {
        let mut facts = alloc::vec![Fact::Port(at), Fact::Lasts];
        facts.extend(networks.then_some(Fact::Networks(&own)));
        let to = named(Some("system"), "internet", id, None);
        a.ask(
            NOW,
            &asking(Point::ConnectOut, &[], None, "connect", to, &facts),
        )
    };
    for id in ["8.8.8.8:22", "[2606:4700::1111]:443"] {
        assert_eq!(
            dial(id, true).valid(),
            Validity::Until(NOW + 10_000),
            "{id}"
        );
    }
    for (id, networks, words) in [
        ("192.168.1.1:80", true, "a private address"),
        (
            "[2606:4700:aa::1]:443",
            true,
            "of the network this machine is on",
        ),
        ("[2606:4700::1111]:443", false, "is not known"),
        ("api.example:443", true, "no address and port"),
    ] {
        let no = dial(id, networks);
        assert_eq!(
            code(&no),
            Some(Code::Condition(crate::hook::Which::Address)),
            "{id}"
        );
        let said = no.permit().unwrap_err();
        assert!(said.words().contains(words), "{}", said.words());
    }
    a.stopped(&name);
    let facts = [Fact::Port(at), Fact::Lasts];
    let gone = a.ask(
        NOW,
        &asking(Point::ConnectOut, &[], None, "connect", far(host), &facts),
    );
    assert_eq!(code(&gone), Some(Code::NotGranted));
    assert!(
        LocalGrants::new()
            .at_this_machine("Work bench", key, Opener::App)
            .is_err()
    );
}

/// A yes at box a for alice's request, forwarded to `instance` on box b: its context.
pub(super) fn handed_by_a(
    a: &mut Core,
    alice: &Key,
    instance: &str,
    nonce: [u8; 16],
    b: &Key,
) -> Vec<u8> {
    let f = sigv4_signed(&Signer::Key(alice), "s3", "GET", "/pages", &[], b"", NOW);
    let bytes = sigv4_evidence("GET", "/pages", &f);
    let ev = [Evidence {
        adapter: Adapter::Sigv4,
        bytes: &bytes,
    }];
    let facts = [
        Fact::Via(Via::Lan),
        Fact::HandTo {
            node: b.public(),
            instance,
            nonce,
        },
    ];
    let n = named(Some("default"), "service", "pages", None);
    let yes = a.ask(NOW, &asking(Point::Store, &ev, None, "invoke", n, &facts));
    assert!(yes.allowed(), "{:?}", yes.refusal());
    yes.handed().expect("a context handed on").to_vec()
}

#[test]
fn a_context_handed_on_is_taken_from_its_instance_only() {
    let Boxes { e, mut a, mut b } = boxes();
    let port = Port::Address(IpAddr::V6(Ipv6Addr::new(0xfd00, 0xa, 0, 0, 0, 0, 0, 5)));
    b.started(
        Instance::new(InstanceName::new("pages-1").unwrap(), "default", "pages")
            .unwrap()
            .at(port),
        [0x54; 32],
    );
    let other = Port::Address(IpAddr::V6(Ipv6Addr::new(0xfd00, 0xa, 0, 0, 0, 0, 0, 6)));
    b.started(
        Instance::new(InstanceName::new("pages-2").unwrap(), "default", "pages")
            .unwrap()
            .at(other),
        [0x55; 32],
    );
    let handed = handed_by_a(&mut a, &e.alice_key, "pages-1", [0xc1; 16], &e.node_b);
    let take = |core: &mut Core, handed: &[u8], port: Option<Port>, at: Millis| {
        let facts: Vec<Fact<'_>> = port.into_iter().map(Fact::Port).collect();
        let n = named(Some("photos"), "bucket", "album", None);
        core.ask(
            at,
            &asking(Point::AppObjects, &[], Some(handed), "read", n, &facts),
        )
    };
    let yes = take(&mut b, &handed, Some(port), NOW + 1_000);
    assert!(yes.allowed(), "{:?}", yes.refusal());
    assert!(
        principal_of(&yes).starts_with("user:ally#"),
        "{:?}",
        yes.line()
    );
    let cases = [
        ("from another instance", Some(other), NOW, Why::Signature),
        ("from no instance at all", None, NOW, Why::Signature),
        ("after its 60 s", Some(port), NOW + 60_000, Why::Clock),
    ];
    for (what, from, at, why) in cases {
        assert_eq!(
            code(&take(&mut b, &handed, from, at)),
            Some(Code::BadCredential(why)),
            "{what}"
        );
    }
    // Box a is not the box it was made for.
    a.started(
        Instance::new(InstanceName::new("pages-1").unwrap(), "default", "pages")
            .unwrap()
            .at(port),
        [0x56; 32],
    );
    assert_eq!(
        code(&take(&mut a, &handed, Some(port), NOW)),
        Some(Code::BadCredential(Why::Signature))
    );
    // Made by a node that is no member.
    let stranger = Key::of("a stranger's node");
    let forged = Issuer::node(e.mesh.id(), &stranger).context(
        node_id(e.mesh.id(), &e.node_b.public()),
        Some(Who::local(e.alice)),
        None,
        None,
        "pages-1",
        T0,
        [0xc2; 16],
        &e.mesh.heads(),
    );
    let forged = crate::b64::encode_url(&forged);
    assert_eq!(
        code(&take(&mut b, forged.as_bytes(), Some(port), NOW)),
        Some(Code::BadCredential(Why::UnknownKey))
    );
    // Not base64url, or no record.
    assert_eq!(
        code(&take(&mut b, b"not=base64", Some(port), NOW)),
        Some(Code::BadCredential(Why::Malformed))
    );
}

#[test]
fn a_context_made_under_records_this_box_lacks() {
    let mut e = every_kind();
    let mut b = core(&e, "node b");
    let heads = e.mesh.heads();
    let later = e
        .mesh
        .owner()
        .statement(SystemKind::User, None, "carol", false, &heads);
    e.mesh.add(later);
    let mut a = core(&e, "node a");
    let port = Port::Fabric(7);
    b.started(
        Instance::new(InstanceName::new("pages-1").unwrap(), "default", "pages")
            .unwrap()
            .at(port),
        [0x57; 32],
    );
    let handed = handed_by_a(&mut a, &e.alice_key, "pages-1", [0xc3; 16], &e.node_b);
    let n = named(Some("photos"), "bucket", "album", None);
    let facts = [Fact::Port(port)];
    let no = b.ask(
        NOW,
        &asking(Point::AppObjects, &[], Some(&handed), "read", n, &facts),
    );
    assert_eq!(code(&no), Some(Code::BadCredential(Why::UnknownKey)));
    assert!(no.refusal().unwrap().words().contains("gossip"));
    // Once gossip brings them, it is taken.
    for bytes in a.records_for(
        &crate::hook::Sign::public(&Key::of("node b")),
        &b.ids().collect::<Vec<_>>(),
    ) {
        b.insert(bytes).unwrap();
    }
    let n = named(Some("photos"), "bucket", "album", None);
    assert!(
        b.ask(
            NOW,
            &asking(Point::AppObjects, &[], Some(&handed), "read", n, &facts)
        )
        .allowed()
    );
}

/// The bucket grant of `actions` on the buckets of photos, to `who`.
fn photos_grant(e: &mut EveryKind, who: SubjectText, actions: &[Action]) -> RecordId {
    let heads = e.mesh.heads();
    let target = Target::KindIn(e.photos, Kind::System(SystemKind::Bucket));
    let g = e.mesh.owner().grant(
        who,
        actions,
        target,
        Conditions::default(),
        GrantTerms::default(),
        &heads,
    );
    e.mesh.add(g)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Law 5 through a context handed on (`spec/model.md`, sections 7 and 12): a delegated ask
    /// that arrives in a context is let exactly when the caller's own grants, the user's and the
    /// delegation each let it, and never by the authority of the node that forwarded it or of
    /// the instance that presents it, however wide those are.
    #[test]
    fn the_intersection_in_a_handed_context(
        bobs in 0usize..3, delegated in 0usize..2, write in any::<bool>(), in_photos in any::<bool>(),
        wide_presenter in any::<bool>(),
    ) {
        let mut e = every_kind();
        let sets: [&[Action]; 3] = [&[], &[Action::Read], &[Action::Read, Action::Write]];
        if !sets[bobs].is_empty() {
            let bob = e.bob;
            photos_grant(&mut e, SubjectText::Who(Who::local(bob)), sets[bobs]);
        }
        let pages = crate::model::PrincipalId(
            e.mesh.set.canonical()
                .find(|h| h.record.claims.stated.as_ref().is_some_and(|s| s.name == "pages"))
                .unwrap().record.id.0,
        );
        if wide_presenter {
            photos_grant(&mut e, SubjectText::Who(Who::local(pages)), &[Action::Read, Action::Write]);
            photos_grant(&mut e, SubjectText::Members, &[Action::Read, Action::Write]);
        }
        let as_alice = Issuer { mesh: e.mesh.id(), id: e.alice, key: &e.alice_key };
        let heads = e.mesh.heads();
        let actions: [&[Action]; 2] = [&[Action::Read], &[Action::Read, Action::Write]];
        let d = as_alice.delegation(
            Who::local(e.bob), actions[delegated], Target::KindIn(e.photos, Kind::System(SystemKind::Bucket)),
            T0 + 86_400, Conditions::default(), None, &heads,
        );
        let d = e.mesh.add(d);
        let (mut a, mut b) = (core(&e, "node a"), core(&e, "node b"));
        let port = Port::Fabric(9);
        b.started(Instance::new(InstanceName::new("pages-1").unwrap(), "default", "pages").unwrap().at(port), [0x58; 32]);
        // Bob asks box a with the delegation; box a hands the context to pages-1 on box b.
        let under = hex(&d.0);
        let f = sigv4_signed(&Signer::Key(&e.bob_key), "s3", "GET", "/pages", &[("bramble-under", &under)], b"", NOW);
        let bytes = sigv4_evidence("GET", "/pages", &f);
        let ev = [Evidence { adapter: Adapter::Sigv4, bytes: &bytes }];
        let facts = [Fact::Via(Via::Lan), Fact::HandTo { node: e.node_b.public(), instance: "pages-1", nonce: [0xc4; 16] }];
        // What box a forwards is itself a delegated ask: the three must let it there too.
        let n = named(Some("photos"), "bucket", "album", None);
        let forwarded = a.ask(NOW, &asking(Point::Store, &ev, None, "read", n, &facts));
        if !sets[bobs].contains(&Action::Read) {
            prop_assert_eq!(code(&forwarded), Some(Code::NotGranted));
            prop_assert!(forwarded.handed().is_none());
            return Ok(());
        }
        prop_assert!(forwarded.allowed(), "{:?}", forwarded.refusal());
        prop_assert!(forwarded.line().unwrap().contains(" for=user:ally#"));
        let handed = forwarded.handed().unwrap().to_vec();
        let (action, scope) = (if write { "write" } else { "read" }, if in_photos { "photos" } else { "default" });
        let n = named(Some(scope), "bucket", "album", None);
        let answer = b.ask(NOW, &asking(Point::AppObjects, &[], Some(&handed), action, n, &[Fact::Port(port)]));
        let wanted = if write { Action::Write } else { Action::Read };
        let expected = in_photos && sets[bobs].contains(&wanted) && actions[delegated].contains(&wanted);
        prop_assert_eq!(answer.allowed(), expected, "{:?}", answer.line());
        prop_assert!(principal_of(&answer).starts_with("user:bob#"));
        prop_assert!(answer.line().unwrap().contains(" for=user:ally#"));
        prop_assert!(!matches!(code(&answer), Some(Code::BadCredential(_))));
    }

    /// A bad credential is never better than none, and never worse than the spec says: a byte of
    /// an owner's signed request changed gives a no for the credential, the same answer, or the
    /// answer to a request that carries none.
    #[test]
    fn a_bad_credential_is_never_better_than_none(at in 0usize..4096, to in any::<u8>(), write in any::<bool>()) {
        let Boxes { e, mut a, .. } = boxes();
        let owner = Signer::Key(&e.mesh.owner_key);
        let method = if write { "PUT" } else { "GET" };
        let action = if write { "write" } else { "read" };
        let f = sigv4_signed(&owner, "s3", method, "/board/n1", &[], b"", NOW);
        let good = sigv4_evidence(method, "/board/n1", &f);
        let mut bad = good.clone();
        let i = at % bad.len();
        if bad[i] == to {
            return Ok(());
        }
        bad[i] = to;
        let ask = |a: &mut Core, bytes: &[u8]| {
            let ev = [Evidence { adapter: Adapter::Sigv4, bytes }];
            a.ask(NOW, &asking(Point::Store, &ev, None, action, board(), &[Fact::Via(Via::Lan)]))
        };
        let original = ask(&mut a, &good);
        let mut fresh = core(&e, "node a");
        let nobody = ask(&mut fresh, &sigv4_evidence(method, "/board/n1", &[("host".into(), HOST.into())]));
        let mut other = core(&e, "node a");
        let changed = ask(&mut other, &bad);
        let credential = matches!(code(&changed), Some(Code::BadCredential(_)));
        let same = changed.allowed() == original.allowed() && principal_of(&changed) == principal_of(&original);
        let none = changed.allowed() == nobody.allowed() && principal_of(&changed) == "anyone";
        prop_assert!(credential || same || none, "byte {i}: {:?}", changed.line());
        prop_assert!(!changed.allowed() || original.allowed() || nobody.allowed());
    }
}

#[test]
fn an_instance_statement_and_a_context_are_records_of_their_kinds() {
    // The bytes the vectors hold, opened as a box opens them.
    let Boxes { e, mut a, .. } = boxes();
    let handed = handed_by_a(&mut a, &e.alice_key, "pages-1", [0xc5; 16], &e.node_b);
    let bytes = crate::b64::decode_url(&handed).unwrap();
    let r = crate::record::open(&bytes, Some(e.mesh.id())).unwrap();
    assert_eq!(r.kind, crate::record::RecordKind::Context);
    assert_eq!(r.claims.exp, Some(T0 + 60));
    assert_eq!(r.claims.cti.as_deref(), Some(&[0xc5; 16][..]));
}
