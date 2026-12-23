//! The golden vectors of who asks: each adapter's evidence, one accepted and the refusals that
//! matter (`tests/vectors/adapters.txt`, in `spec/adapters.md`, section 8), and a context and an
//! instance statement in use (`tests/vectors/contexts.txt`, in `spec/credentials.md`, section 6).
//! Every one is asked of a core of the mesh of `tests/vectors/records.txt` (node a's, but where a
//! vector says node b's), at the box address `fd00::1`, and its answer written beside it.
//!
//! `BRAMBLE_ACCESS_VECTORS=write cargo test -p bramble-access --lib who_vectors` writes both
//! files again; copy each into its section in the same commit.

extern crate std;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv6Addr};

use super::adapters::{
    Boxes, HOST, START, Signer, asking, boxes, http_evidence, http_signed, link_evidence,
    principal_of, sigv4_evidence, sigv4_signed,
};
use super::fixture::{Key, T0};
use super::{NOW, named};
use crate::cbor::encoded;
use crate::evidence::signature_base;
use crate::hook::{
    Adapter, Answer, Ask, Code, Core, Evidence, Fact, Instance, InstanceName, Millis, Named,
    NamedId, Point, Port, Sign as _, Via, Why,
};
use crate::model::hex;

const ADAPTERS: &str = include_str!("../../tests/vectors/adapters.txt");
const CONTEXTS: &str = include_str!("../../tests/vectors/contexts.txt");
const ADAPTERS_SPEC: &str = include_str!("../../../../spec/adapters.md");
const CREDENTIALS_SPEC: &str = include_str!("../../../../spec/credentials.md");

/// A vector file's text.
struct Text(String);

impl Text {
    fn heading(&mut self, line: &str) {
        self.0.push_str(&format!("\n# {line}\n"));
    }

    fn put(&mut self, what: &str, name: &str, bytes: &[u8]) {
        self.0
            .push_str(&format!("# {what}\n{name} {}\n", hex(bytes)));
    }

    fn note(&mut self, line: &str) {
        self.0.push_str(&format!("# {line}\n"));
    }

    fn word(&mut self, name: &str, word: &str) {
        self.0.push_str(&format!("{name} {word}\n"));
    }

    /// The answer to a vector: `yes <principal>`, or `no <code> <why or what is missing> <principal>`.
    fn answer(&mut self, name: &str, a: &Answer) {
        let who = principal_of(a);
        let said = match a.refusal().map(|r| r.code()) {
            None => format!("yes {who}"),
            Some(Code::BadCredential(why)) => format!("no bad-credential {} {who}", why_word(why)),
            Some(code) => {
                let missing = a.refusal().map(|r| r.missing()).unwrap_or_default();
                format!("no {} {missing} {who}", code.word())
            }
        };
        self.word(&format!("answer-{name}"), &said);
    }
}

fn why_word(why: Why) -> &'static str {
    match why {
        Why::Malformed => "malformed",
        Why::Signature => "signature",
        Why::Clock => "clock",
        Why::UnknownKey => "unknown-key",
        Why::TakenOnce => "taken-once",
        Why::BeforeStart => "before-start",
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "a test's one call, every part of an ask"
)]
fn ask_with(
    core: &mut Core,
    at: Millis,
    adapter: Adapter,
    bytes: &[u8],
    point: Point,
    action: &str,
    resource: Named<'_>,
    facts: &[Fact<'_>],
) -> Answer {
    let ev = [Evidence { adapter, bytes }];
    let ask: Ask<'_> = asking(point, &ev, None, action, resource, facts);
    core.ask(at, &ask)
}

fn board() -> Named<'static> {
    named(Some("default"), "bucket", "board", Some("n1"))
}

fn album() -> Named<'static> {
    named(Some("photos"), "bucket", "album", None)
}

/// The sigv4 vectors: a `GET` of `default/bucket/board/n1` from the app network.
fn sigv4(t: &mut Text, b: &mut Boxes) {
    let owner_key = Key::from_seed(super::fixture::OWNER_SECRET);
    let owner = Signer::Key(&owner_key);
    let get = |by: &Signer<'_>, service: &str, method: &str, at: Millis| {
        sigv4_signed(by, service, method, "/board/n1", &[], b"", at)
    };
    let facts = [Fact::Via(Via::Apps)];
    let one = |t: &mut Text,
               core: &mut Core,
               name: &str,
               what: &str,
               method: &str,
               target: &str,
               fields: &[(String, Vec<u8>)],
               action: &str,
               at: Millis| {
        let bytes = sigv4_evidence(method, target, fields);
        t.put(what, &format!("sigv4-{name}"), &bytes);
        let a = ask_with(
            core,
            at,
            Adapter::Sigv4,
            &bytes,
            Point::Store,
            action,
            board(),
            &facts,
        );
        t.answer(&format!("sigv4-{name}"), &a);
    };
    let a = &mut b.a;
    one(
        t,
        a,
        "owner",
        "the owner's GET, BRAMBLE1-ED25519: accepted",
        "GET",
        "/board/n1",
        &get(&owner, "s3", "GET", NOW),
        "read",
        NOW,
    );
    let alice = get(&Signer::Key(&b.e.alice_key), "s3", "GET", NOW);
    one(
        t,
        a,
        "user",
        "alice's bound key: alice asks (only G5 reads board, and from the LAN)",
        "GET",
        "/board/n1",
        &alice,
        "read",
        NOW,
    );
    let none = alloc::vec![(String::from("host"), HOST.as_bytes().to_vec())];
    one(
        t,
        a,
        "none",
        "no Authorization: anyone (G5 reads board from the LAN only)",
        "GET",
        "/board/n1",
        &none,
        "read",
        NOW,
    );
    let put = get(&owner, "s3", "PUT", NOW);
    one(
        t,
        a,
        "put",
        "the owner's PUT of no bytes: accepted, taken once",
        "PUT",
        "/board/n1",
        &put,
        "write",
        NOW,
    );
    one(
        t,
        a,
        "again",
        "the same PUT a second time",
        "PUT",
        "/board/n1",
        &put,
        "write",
        NOW + 1,
    );
    one(
        t,
        a,
        "before-start",
        "a PUT dated at the core's start",
        "PUT",
        "/board/n1",
        &get(&owner, "s3", "PUT", START),
        "write",
        START + 60_000,
    );
    one(
        t,
        a,
        "service",
        "signed for bramble-access, sent to the store",
        "GET",
        "/board/n1",
        &get(&owner, "bramble-access", "GET", NOW),
        "read",
        NOW,
    );
    one(
        t,
        a,
        "clock",
        "dated 16 minutes before now",
        "GET",
        "/board/n1",
        &get(&owner, "s3", "GET", NOW - 960_000),
        "read",
        NOW,
    );
    one(
        t,
        a,
        "stranger",
        "a key the records bind to no one",
        "GET",
        "/board/n1",
        &get(&Signer::Key(&Key::of("stranger")), "s3", "GET", NOW),
        "read",
        NOW,
    );
    one(
        t,
        a,
        "path",
        "the owner's GET sent for another path",
        "GET",
        "/board/n2",
        &get(&owner, "s3", "GET", NOW),
        "read",
        NOW,
    );
    let elsewhere: Vec<(String, Vec<u8>)> = get(&owner, "s3", "GET", NOW)
        .into_iter()
        .map(|(n, v)| {
            if n == "host" {
                (n, b"[fd00::2]:8080".to_vec())
            } else {
                (n, v)
            }
        })
        .collect();
    one(
        t,
        a,
        "address",
        "Host another box's address (the signature over it fails as well)",
        "GET",
        "/board/n1",
        &elsewhere,
        "read",
        NOW,
    );
    one(
        t,
        a,
        "presigned",
        "a presigned URL",
        "GET",
        "/board/n1?X-Amz-Signature=00",
        &get(&owner, "s3", "GET", NOW),
        "read",
        NOW,
    );
    // An instance credential its node made: the core's secret for the random bytes 51...51.
    let instance =
        Instance::new(InstanceName::new("pages-1").unwrap(), "default", "pages").unwrap();
    let credential = a.started(instance, [0x51; 32]);
    let (id, secret) = (
        String::from(credential.id()),
        String::from(credential.secret()),
    );
    t.word("sigv4-instance-secret", &secret);
    let hmac = get(&Signer::Hmac(&id, &secret), "s3", "GET", NOW);
    one(
        t,
        a,
        "instance",
        "pages-1's GET under its instance credential: pages asks (only G5 reads board, and from the LAN)",
        "GET",
        "/board/n1",
        &hmac,
        "read",
        NOW,
    );
    a.stopped(&InstanceName::new("pages-1").unwrap());
    one(
        t,
        a,
        "stopped",
        "the same once pages-1 is stopped",
        "GET",
        "/board/n1",
        &hmac,
        "read",
        NOW,
    );
}

/// The http-sig vectors: a `POST` to the access interface asking to read `photos/bucket/album`.
fn http_sig(t: &mut Text, b: &mut Boxes) {
    let uri = "https://[fd00::1]:8443/_access/check";
    let alice = &b.e.alice_key;
    let created = T0;
    let nonce = |i: u8| format!("{:032x}", u128::from(i));
    let one = |t: &mut Text,
               core: &mut Core,
               name: &str,
               what: &str,
               method: &str,
               uri: &str,
               fields: &[(String, Vec<u8>)],
               at: Millis| {
        let bytes = http_evidence(method, uri, fields);
        t.put(what, &format!("http-sig-{name}"), &bytes);
        let a = ask_with(
            core,
            at,
            Adapter::HttpSig,
            &bytes,
            Point::Between,
            "read",
            album(),
            &[Fact::Via(Via::Apps)],
        );
        t.answer(&format!("http-sig-{name}"), &a);
    };
    let ok = http_signed(
        alice,
        "POST",
        uri,
        b"{}",
        created,
        created + 300,
        &nonce(1),
        None,
    );
    let input = String::from_utf8(ok[1].1.clone()).unwrap();
    let digest = ok[0].1.clone();
    t.put(
        "the signature base of the accepted request (RFC 9421, section 2.5)",
        "http-sig-base",
        &signature_base("POST", uri, &digest, None, &input),
    );
    let a = &mut b.a;
    one(
        t,
        a,
        "alice",
        "alice's POST of {}: accepted",
        "POST",
        uri,
        &ok,
        NOW,
    );
    one(
        t,
        a,
        "again",
        "the same nonce a second time",
        "POST",
        uri,
        &ok,
        NOW + 1,
    );
    one(
        t,
        a,
        "expired",
        "expires 60 s after created, sent at 61 s",
        "POST",
        uri,
        &http_signed(
            alice,
            "POST",
            uri,
            b"",
            created,
            created + 60,
            &nonce(2),
            None,
        ),
        NOW + 61_000,
    );
    one(
        t,
        a,
        "life",
        "expires 301 s after created",
        "POST",
        uri,
        &http_signed(
            alice,
            "POST",
            uri,
            b"",
            created,
            created + 301,
            &nonce(3),
            None,
        ),
        NOW,
    );
    let mut spelled = http_signed(
        alice,
        "POST",
        uri,
        b"",
        created,
        created + 60,
        &nonce(4),
        None,
    );
    spelled[1].1 = String::from_utf8(spelled[1].1.clone())
        .unwrap()
        .replace(";created", "; created")
        .into_bytes();
    one(
        t,
        a,
        "spelling",
        "Signature-Input with a space after a semicolon",
        "POST",
        uri,
        &spelled,
        NOW,
    );
    let mut no_digest = http_signed(
        alice,
        "POST",
        uri,
        b"",
        created,
        created + 60,
        &nonce(5),
        None,
    );
    no_digest.remove(0);
    one(
        t,
        a,
        "digest",
        "no Content-Digest",
        "POST",
        uri,
        &no_digest,
        NOW,
    );
    one(
        t,
        a,
        "stranger",
        "a key the records bind to no one",
        "POST",
        uri,
        &http_signed(
            &Key::of("stranger"),
            "POST",
            uri,
            b"",
            created,
            created + 60,
            &nonce(6),
            None,
        ),
        NOW,
    );
    one(
        t,
        a,
        "method",
        "signed for POST, sent as PUT",
        "PUT",
        uri,
        &http_signed(
            alice,
            "POST",
            uri,
            b"",
            created,
            created + 60,
            &nonce(7),
            None,
        ),
        NOW,
    );
}

/// The link-proof vectors: node a's core admitting a link, asked `connect` on the mesh.
fn link_proof(t: &mut Text, b: &mut Boxes) {
    let mesh = b.e.mesh.id().0;
    let one =
        |t: &mut Text, core: &mut Core, name: &str, what: &str, bytes: &[u8], action: &str| {
            t.put(what, &format!("link-proof-{name}"), bytes);
            let n = Named {
                scope: None,
                kind: "mesh",
                id: NamedId::Bytes(mesh),
                subresource: None,
            };
            let a = ask_with(
                core,
                NOW,
                Adapter::LinkProof,
                bytes,
                Point::LinkAdmission,
                action,
                n,
                &[Fact::Via(Via::Link)],
            );
            t.answer(&format!("link-proof-{name}-{action}"), &a);
        };
    let (node_a, node_b) = (&b.e.node_a, &b.e.node_b);
    let stranger = Key::of("a stranger's node");
    let a = &mut b.a;
    one(
        t,
        a,
        "member",
        "node b dials node a, nonces 01... and 02...: accepted, node b",
        &link_evidence(node_a, node_b, [1; 32], [2; 32]),
        "connect",
    );
    let outsider = link_evidence(node_a, &stranger, [1; 32], [3; 32]);
    one(
        t,
        a,
        "outsider",
        "a stranger's node: anyone on a link, connect refused",
        &outsider,
        "connect",
    );
    one(
        t,
        a,
        "outsider",
        "the same asking invoke on the mesh (the join, G4)",
        &outsider,
        "invoke",
    );
    let mut stale = link_evidence(node_a, node_b, [1; 32], [2; 32]);
    let other = link_evidence(node_a, node_b, [9; 32], [2; 32]);
    let n = stale.len();
    stale[n - 64..].copy_from_slice(&other[n - 64..]);
    one(
        t,
        a,
        "stale",
        "node b's proof for another challenge",
        &stale,
        "connect",
    );
    one(
        t,
        a,
        "own",
        "node a's own id as the peer's",
        &link_evidence(node_a, node_a, [1; 32], [3; 32]),
        "connect",
    );
}

/// The reserved adapters.
fn reserved(t: &mut Text, b: &mut Boxes) {
    let bearer = |tls: bool| {
        encoded(|e| {
            e.array(3);
            e.uint(4);
            e.bytes(b"a token");
            e.bool(tls);
        })
    };
    let cases = [
        (
            "bearer-plain",
            "a bearer token without TLS",
            Adapter::Bearer,
            bearer(false),
        ),
        (
            "bearer-tls",
            "a bearer token over TLS, before rung W9",
            Adapter::Bearer,
            bearer(true),
        ),
        (
            "mesh-link",
            "mesh-link, reserved for rung H1",
            Adapter::MeshLink,
            encoded(|e| {
                e.array(1);
                e.uint(5);
            }),
        ),
        (
            "url-grant",
            "url-grant, reserved",
            Adapter::Sigv4,
            encoded(|e| {
                e.array(2);
                e.uint(6);
                e.bytes(b"x");
            }),
        ),
    ];
    for (name, what, adapter, bytes) in cases {
        t.put(what, name, &bytes);
        let a = ask_with(
            &mut b.a,
            NOW,
            adapter,
            &bytes,
            Point::Ingress,
            "read",
            board(),
            &[Fact::Via(Via::Lan)],
        );
        t.answer(name, &a);
    }
}

fn adapters() -> String {
    let mut t = Text(String::from(
        "# Who asks: each adapter's evidence and the core's answer (spec/adapters.md, section 8).\n\
         # The mesh, its keys and its records are tests/vectors/records.txt's; the core is node a's,\n\
         # started at 1798758000000 ms, at the address fd00::1, asked at 1798761600000 ms.\n\
         # An answer is `yes <principal>` or `no <code> <why or what is missing> <principal>`,\n\
         # the principal as the line names it.\n",
    ));
    let mut b = boxes();
    t.heading(
        "1. sigv4: a GET of default/bucket/board/n1 from the app network, Host [fd00::1]:8080.",
    );
    sigv4(&mut t, &mut b);
    t.heading("2. http-sig: a POST asking to read photos/bucket/album.");
    http_sig(&mut t, &mut b);
    t.heading("3. link-proof: link admission at node a.");
    link_proof(&mut t, &mut b);
    t.heading("4 to 6. bearer, mesh-link, url-grant.");
    reserved(&mut t, &mut b);
    t.0
}

fn contexts() -> String {
    let mut t = Text(String::from(
        "# A context handed on, and an instance statement, in use (spec/credentials.md, section 6).\n\
         # The mesh, its keys and its records are tests/vectors/records.txt's; both cores were\n\
         # started at 1798758000000 ms, at the address fd00::1; asked at 1798761600000 ms.\n",
    ));
    let Boxes { e, mut a, mut b } = boxes();
    t.heading("3. A context: alice's GET at node a, handed to pages-1 on node b, nonce c1...c1.");
    let port = Port::Address(IpAddr::V6(Ipv6Addr::new(0xfd00, 0xa, 0, 0, 0, 0, 0, 5)));
    let other = Port::Address(IpAddr::V6(Ipv6Addr::new(0xfd00, 0xa, 0, 0, 0, 0, 0, 6)));
    for (name, at) in [("pages-1", port), ("pages-2", other)] {
        let instance = Instance::new(InstanceName::new(name).unwrap(), "default", "pages").unwrap();
        b.started(instance.at(at), [0x54; 32]);
    }
    let f = sigv4_signed(
        &Signer::Key(&e.alice_key),
        "s3",
        "GET",
        "/pages",
        &[],
        b"",
        NOW,
    );
    let bytes = sigv4_evidence("GET", "/pages", &f);
    t.put(
        "alice's request at node a (sigv4 evidence), with Fact::HandTo node b, pages-1",
        "context-asked",
        &bytes,
    );
    let facts = [
        Fact::Via(Via::Lan),
        Fact::HandTo {
            node: e.node_b.public(),
            instance: "pages-1",
            nonce: [0xc1; 16],
        },
    ];
    let yes = ask_with(
        &mut a,
        NOW,
        Adapter::Sigv4,
        &bytes,
        Point::Store,
        "invoke",
        named(Some("default"), "service", "pages", None),
        &facts,
    );
    t.answer("context-asked", &yes);
    let handed = yes.handed().unwrap().to_vec();
    t.word("context-field", core::str::from_utf8(&handed).unwrap());
    t.put(
        "the context record the field carries (kind 14)",
        "context-record",
        &crate::b64::decode_url(&handed).unwrap(),
    );
    let take = |b: &mut Core, from: Option<Port>, at: Millis| {
        let facts: Vec<Fact<'_>> = from.into_iter().map(Fact::Port).collect();
        b.ask(
            at,
            &asking(
                Point::AppObjects,
                &[],
                Some(&handed),
                "read",
                album(),
                &facts,
            ),
        )
    };
    t.word(
        "# node b, the field from pages-1's port, reading photos/bucket/album",
        "",
    );
    t.answer("context-taken", &take(&mut b, Some(port), NOW + 1_000));
    t.note("the same from pages-2's port");
    t.answer(
        "context-other-instance",
        &take(&mut b, Some(other), NOW + 1_000),
    );
    t.note("the same 60 s after it was made");
    t.answer("context-expired", &take(&mut b, Some(port), NOW + 60_000));
    t.heading("4. An instance statement: pages-1 on node a, its own key the seed SHA-256(\"pages-1's own key\").");
    let replica = Key::of("pages-1's own key");
    let pages = Instance::new(InstanceName::new("pages-1").unwrap(), "default", "pages").unwrap();
    a.started(pages.with_key(replica.public()), [0x52; 32]);
    let statement = a
        .statement(NOW, &InstanceName::new("pages-1").unwrap())
        .unwrap();
    t.word("statement-field", &statement);
    t.put(
        "the instance statement the field carries (kind 15)",
        "statement-record",
        &crate::b64::decode_url(statement.as_bytes()).unwrap(),
    );
    let uri = "https://[fd00::1]/board";
    let mut fields = http_signed(
        &replica,
        "GET",
        uri,
        b"",
        T0,
        T0 + 60,
        "aa000000000000000000000000000001",
        None,
    );
    fields.push((
        String::from("bramble-instance"),
        statement.as_bytes().to_vec(),
    ));
    let bytes = http_evidence("GET", uri, &fields);
    t.put(
        "pages-1's GET at node b, signed with its own key (http-sig evidence)",
        "statement-asked",
        &bytes,
    );
    let at_b = ask_with(
        &mut b,
        NOW,
        Adapter::HttpSig,
        &bytes,
        Point::Between,
        "read",
        board(),
        &[],
    );
    t.answer("statement-asked", &at_b);
    t.0
}

fn check(text: &str, file: &str, path: &str, spec: &str, section: &str) {
    if std::env::var_os("BRAMBLE_ACCESS_VECTORS").is_some_and(|v| v == "write") {
        std::fs::write(path, text).unwrap();
        return;
    }
    assert_eq!(file.replace('\r', ""), text, "{path}: write it again");
    assert!(
        spec.replace('\r', "").contains(text),
        "{section} does not hold the vectors' text"
    );
}

#[test]
fn golden_vectors_of_who_asks() {
    check(
        &adapters(),
        ADAPTERS,
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/adapters.txt"),
        ADAPTERS_SPEC,
        "spec/adapters.md, section 8,",
    );
    check(
        &contexts(),
        CONTEXTS,
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/contexts.txt"),
        CREDENTIALS_SPEC,
        "spec/credentials.md, section 6,",
    );
}
