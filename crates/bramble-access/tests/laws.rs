//! The laws of signing and checking: a signature holds for the request it was made for, at
//! the time it was made, and for no other; the rule gives each signer what it may do and no
//! more; and no bytes make the checker panic.

use bramble_access::{
    Act, AppGrant, GRANT_VERSION, MAX_COUNT, MAX_GRANT_REPLICAS, PLACES, Reach, Refusal, Request,
    SKEW, Signer, Who, allows, signer,
};
use bramble_keys::OwnerSecret;
use bramble_sigv4::{
    Signature, sign_as_owner, sign_hash_as_owner, sign_hash_with_key, sign_with_key,
};
use proptest::prelude::*;
use sha2::{Digest as _, Sha256};

const NOW: u64 = 1_767_225_600_000;

/// The fields a request sends: its `Host` and the signature's three.
fn fields<'a>(host: &'a str, s: &'a Signature) -> Vec<(&'a str, &'a [u8])> {
    let mut f = vec![("host", host.as_bytes())];
    f.extend(s.fields().map(|(n, v)| (n, v.as_bytes())));
    f
}

fn method() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["GET", "HEAD", "PUT", "DELETE"])
}

fn target() -> impl Strategy<Value = String> {
    (
        "[a-z0-9.-]{3,12}",
        "[ -~]{0,30}",
        prop::option::of("[a-z=&%0-9-]{0,20}"),
    )
        .prop_map(|(bucket, key, query)| {
            let key: String = key
                .bytes()
                .map(|b| match b {
                    b'?' | b'#' | b'%' | b' ' => "%20".to_owned(),
                    b => char::from(b).to_string(),
                })
                .collect();
            match query {
                Some(q) if !q.contains('%') => format!("/{bucket}/{key}?{q}"),
                _ => format!("/{bucket}/{key}"),
            }
        })
}

proptest! {
    /// Signing with the body's SHA-256 (decision 0072) gives the signature signing the body
    /// gives, for the owner and for an app's key.
    #[test]
    fn a_body_or_its_hash_sign_alike(
        m in method(), t in target(), body in prop::collection::vec(any::<u8>(), 0..256),
        k in any::<[u8; 32]>(), secret in "[0-9a-f]{64}",
    ) {
        let owner = OwnerSecret::from_bytes(&k);
        let hash: [u8; 32] = Sha256::digest(&body).into();
        prop_assert_eq!(
            sign_as_owner(&owner, m, &t, "h", &body, NOW),
            sign_hash_as_owner(&owner, m, &t, "h", &hash, NOW)
        );
        prop_assert_eq!(
            sign_with_key("K", &secret, m, &t, "h", &body, NOW),
            sign_hash_with_key("K", &secret, m, &t, "h", &hash, NOW)
        );
    }

    /// What the owner signs, a box takes as the owner's, anywhere within the skew.
    #[test]
    fn the_owners_signature_holds(
        m in method(), t in target(), body in prop::collection::vec(any::<u8>(), 0..64),
        late in 0..=SKEW, early in any::<bool>(), k in any::<[u8; 32]>(),
    ) {
        let owner = OwnerSecret::from_bytes(&k);
        let s = sign_as_owner(&owner, m, &t, "[fd00:1a::1]:8080", &body, NOW).unwrap();
        let f = fields("[fd00:1a::1]:8080", &s);
        let r = Request { method: m, target: &t, fields: &f };
        // The signature has whole seconds; the box's clock may be anywhere around them.
        let at = NOW / 1_000 * 1_000;
        let now = if early { at.saturating_sub(late) } else { at + late };
        prop_assert_eq!(signer(&r, now, Some(&owner.owner_key()), |_| None), Ok(Some(Signer::Owner)));
    }

    /// An app key's signature holds under its own secret, and not under another.
    #[test]
    fn an_apps_signature_holds_under_its_secret(
        m in method(), t in target(), body in prop::collection::vec(any::<u8>(), 0..64),
        secret in "[0-9a-f]{64}", other in "[0-9a-f]{64}",
    ) {
        let s = sign_with_key("BRAMBLEKEY1", &secret, m, &t, "[fd00::1]:8080", &body, NOW).unwrap();
        let f = fields("[fd00::1]:8080", &s);
        let r = Request { method: m, target: &t, fields: &f };
        prop_assert_eq!(
            signer(&r, NOW, None, |id| (id == "BRAMBLEKEY1").then_some(secret.as_str())),
            Ok(Some(Signer::Key("BRAMBLEKEY1".to_owned())))
        );
        if other != secret {
            prop_assert_eq!(
                signer(&r, NOW, None, |_| Some(other.as_str())),
                Err(Refusal::BadSignature)
            );
        }
        prop_assert_eq!(signer(&r, NOW, None, |_| None), Err(Refusal::UnknownKey));
    }

    /// Any change to what was signed (the method, the target, the address, the body, the
    /// time), or another owner key, and the signature does not hold.
    #[test]
    fn a_signature_holds_for_its_request_only(
        t in target(), u in target(), body in prop::collection::vec(any::<u8>(), 0..64),
        k in any::<[u8; 32]>(), j in any::<[u8; 32]>(), skew in SKEW + 1_000..10 * SKEW,
    ) {
        let owner = OwnerSecret::from_bytes(&k);
        let key = owner.owner_key();
        let s = sign_as_owner(&owner, "PUT", &t, "[fd00:1a::1]:8080", &body, NOW).unwrap();
        let f = fields("[fd00:1a::1]:8080", &s);
        let check = |r: &Request<'_>, now| signer(r, now, Some(&key), |_| None);
        // Another method, another target.
        let r = Request { method: "DELETE", target: &t, fields: &f };
        prop_assert_eq!(check(&r, NOW), Err(Refusal::BadSignature));
        if u != t {
            let r = Request { method: "PUT", target: &u, fields: &f };
            prop_assert_eq!(check(&r, NOW), Err(Refusal::BadSignature));
        }
        // Another box's address.
        let f2 = fields("[fd00:1a::2]:8080", &s);
        let r = Request { method: "PUT", target: &t, fields: &f2 };
        prop_assert_eq!(check(&r, NOW), Err(Refusal::BadSignature));
        // Another body: its hash is what is signed.
        let mut other = s.clone();
        other.payload = "0".repeat(64);
        let f3 = fields("[fd00:1a::1]:8080", &other);
        let r = Request { method: "PUT", target: &t, fields: &f3 };
        prop_assert_eq!(check(&r, NOW), Err(Refusal::BadSignature));
        // Too late, or too early.
        let r = Request { method: "PUT", target: &t, fields: &f };
        prop_assert_eq!(check(&r, NOW + skew), Err(Refusal::Skewed));
        prop_assert_eq!(check(&r, NOW - skew), Err(Refusal::Skewed));
        // Another owner.
        let stranger = OwnerSecret::from_bytes(&j).owner_key();
        if stranger != key {
            prop_assert_eq!(signer(&r, NOW, Some(&stranger), |_| None), Err(Refusal::UnknownKey));
        }
        // A mesh without an owner takes no owner's signature.
        prop_assert_eq!(signer(&r, NOW, None, |_| None), Err(Refusal::UnknownKey));
    }

    /// No fields, however made, make the checker panic.
    #[test]
    fn any_fields_are_taken_or_refused(
        m in "[A-Z]{0,7}", t in "[ -~]{0,60}",
        f in prop::collection::vec(
            (prop::sample::select(vec!["host", "authorization", "x-amz-date", "x-amz-content-sha256", "range"]),
             prop::collection::vec(any::<u8>(), 0..200)),
            0..6),
        auth in "(AWS4-HMAC-SHA256|BRAMBLE1-ED25519) [ -~]{0,200}",
    ) {
        let owner = OwnerSecret::from_bytes(&[1; 32]).owner_key();
        let fields: Vec<(&str, &[u8])> = f.iter().map(|(n, v)| (*n, v.as_slice())).collect();
        let r = Request { method: &m, target: &t, fields: &fields };
        let _ = signer(&r, NOW, Some(&owner), |_| Some("s"));
        let mut with = fields.clone();
        with.push(("authorization", auth.as_bytes()));
        let r = Request { method: &m, target: &t, fields: &with };
        let _ = signer(&r, NOW, Some(&owner), |_| Some("s"));
    }
}

/// A request without `Authorization` is nobody's.
#[test]
fn unsigned_is_nobody() {
    let r = Request {
        method: "DELETE",
        target: "/board/n1",
        fields: &[("host", b"[fd00:1a::1]:8080")],
    };
    assert_eq!(signer(&r, NOW, None, |_| None), Ok(None));
}

/// A `PUT` must sign its body's hash; a presigned URL is not taken.
#[test]
fn what_a_signature_must_cover() {
    let owner = OwnerSecret::from_bytes(&[3; 32]);
    let key = owner.owner_key();
    let mut s = sign_as_owner(&owner, "PUT", "/b/k", "h", b"x", NOW).unwrap();
    s.payload = bramble_sigv4::UNSIGNED_PAYLOAD.to_owned();
    let f = fields("h", &s);
    let r = Request {
        method: "PUT",
        target: "/b/k",
        fields: &f,
    };
    assert_eq!(
        signer(&r, NOW, Some(&key), |_| None),
        Err(Refusal::UnsignedBody)
    );
    let r = Request {
        method: "GET",
        target: "/b/k?X-Amz-Signature=00",
        fields: &[("host", b"h")],
    };
    assert_eq!(signer(&r, NOW, None, |_| None), Err(Refusal::Presigned));
}

/// The rule, every case.
#[test]
fn the_rule() {
    use Act::*;
    let board = "board";
    let read = |bucket, key| Read { bucket, key };
    let write = |bucket, key| Write { bucket, key };
    for reach in [Reach::Lan, Reach::Apps] {
        for act in [read(board, "n1"), write(board, "n1"), Desire] {
            assert!(allows(Who::Owner, reach, act));
        }
        let app = Who::App { bucket: board };
        assert!(allows(app, reach, read(board, "notes/n1")));
        assert!(allows(app, reach, write(board, "notes/n1")));
        assert!(!allows(app, reach, read("web", "index.html")));
        assert!(!allows(app, reach, write("web", "index.html")));
        assert!(!allows(app, reach, Desire));
        assert!(!allows(Who::Anyone, reach, write(board, "n1")));
        assert!(!allows(Who::Anyone, reach, Desire));
    }
    assert!(allows(Who::Anyone, Reach::Lan, read(board, "n1")));
    assert!(!allows(Who::Anyone, Reach::Apps, read(board, "n1")));
}

/// An app's key reaches its own places in the bucket of app places, and no other app's: its
/// pointer and records (`<app>.`), its places (`<app>-`), and listings of them (decision 0052,
/// its addendum).
#[test]
fn an_app_reaches_its_own_places() {
    use Act::*;
    let app = Who::App {
        bucket: "guestbook",
    };
    for key in [
        "guestbook.pointer",
        "guestbook.loaded/1-abc/r1",
        "guestbook.good",
        "guestbook-1a2b3c4d5e6f/server.js",
        "guestbook-1a2b3c4d5e6f.failed",
        "guestbook-v1/index.html",
    ] {
        let (read, write) = (
            Read {
                bucket: PLACES,
                key,
            },
            Write {
                bucket: PLACES,
                key,
            },
        );
        assert!(allows(app, Reach::Apps, read), "{key}");
        assert!(allows(app, Reach::Apps, write), "{key}");
    }
    for key in [
        "",
        "guestbook",
        "guestbooks.pointer",
        "board.pointer",
        "board-1/x",
        "g.pointer",
    ] {
        let (read, write) = (
            Read {
                bucket: PLACES,
                key,
            },
            Write {
                bucket: PLACES,
                key,
            },
        );
        assert!(!allows(app, Reach::Apps, read), "{key:?}");
        assert!(!allows(app, Reach::Apps, write), "{key:?}");
    }
    // Only in that bucket: elsewhere, the app's own bucket alone.
    let key = "guestbook.pointer";
    assert!(!allows(
        app,
        Reach::Apps,
        Write {
            bucket: "board",
            key
        }
    ));
    // A key for no bucket covers no place.
    let nameless = Who::App { bucket: "" };
    let key = ".pointer";
    assert!(!allows(
        nameless,
        Reach::Apps,
        Read {
            bucket: PLACES,
            key
        }
    ));
}

/// A box takes a signature once: sent again, it is refused, until the window has passed for it
/// (when the signature is refused as too old anyway); one dated at or before the box's start is
/// refused; past its cap the box refuses rather than forget.
#[test]
fn a_signature_is_taken_once() {
    use bramble_access::Seen;
    let owner = OwnerSecret::from_bytes(&[5; 32]);
    let sign = |path: &str, at: u64| sign_as_owner(&owner, "DELETE", path, "h", b"", at).unwrap();
    let mut seen = Seen::new(NOW - 60_000, 2);
    let a = sign("/b/a", NOW);
    let f = fields("h", &a);
    let r = Request {
        method: "DELETE",
        target: "/b/a",
        fields: &f,
    };
    assert_eq!(seen.take(&r, NOW), Ok(()));
    assert_eq!(seen.take(&r, NOW + 1_000), Err(Refusal::Replayed));
    assert_eq!(seen.take(&r, NOW + SKEW), Err(Refusal::Replayed));
    // Past the window the box forgets it; `signer` refuses it as too old by then.
    assert_eq!(seen.take(&r, NOW + SKEW + 1), Ok(()));
    // Two at once at most: the third is refused, not taken unremembered.
    let mut seen = Seen::new(NOW - 60_000, 2);
    assert_eq!(seen.take(&r, NOW), Ok(()));
    let (b, c) = (sign("/b/b", NOW), sign("/b/c", NOW));
    let (fb, fc) = (fields("h", &b), fields("h", &c));
    let rb = Request {
        method: "DELETE",
        target: "/b/b",
        fields: &fb,
    };
    let rc = Request {
        method: "DELETE",
        target: "/b/c",
        fields: &fc,
    };
    assert_eq!(seen.take(&rb, NOW), Ok(()));
    assert_eq!(seen.take(&rc, NOW), Err(Refusal::Busy));
    assert_eq!(seen.len(), 2);
    // Signed before the box started, or in its first second.
    let mut fresh = Seen::new(NOW + 500, 10);
    assert_eq!(fresh.take(&r, NOW + 600), Err(Refusal::BeforeStart));
    let d = sign("/b/d", NOW + 1_000);
    let fd = fields("h", &d);
    let rd = Request {
        method: "DELETE",
        target: "/b/d",
        fields: &fd,
    };
    assert_eq!(fresh.take(&rd, NOW + 1_000), Ok(()));
    // An unsigned request is not remembered.
    let ru = Request {
        method: "GET",
        target: "/b/a",
        fields: &[("host", b"h")],
    };
    assert_eq!(fresh.take(&ru, NOW + 1_000), Ok(()));
    assert_eq!(fresh.len(), 1);
}

/// A valid app grant's fields: an app, a prefix under it, a count, replicas and an image.
fn grant_fields() -> impl Strategy<Value = String> {
    (
        "[a-z][a-z0-9-]{0,20}[a-z0-9]",
        "[a-z0-9][a-z0-9-]{0,20}",
        1u16..=MAX_COUNT,
        1u16..=MAX_GRANT_REPLICAS,
        prop_oneof![
            "[!-~]{1,40}".prop_filter("not a reference", |s| !s.starts_with("sha256:")),
            "[0-9a-f]{64}".prop_map(|h| format!("sha256:{h}")),
        ],
    )
        .prop_map(|(app, mid, count, replicas, image)| {
            format!("app={app} prefix={app}-{mid}- count={count} replicas={replicas} image={image}")
        })
}

proptest! {
    /// A grant made from valid fields encodes to `app-grant 1` and those fields, and decodes to
    /// itself.
    #[test]
    fn a_grant_round_trips(fields in grant_fields()) {
        let grant = AppGrant::from_fields(&fields).unwrap();
        let text = grant.encode();
        prop_assert_eq!(&text, &format!("{GRANT_VERSION} {fields}"));
        prop_assert_eq!(AppGrant::decode(&text), Ok(grant));
    }

    /// One encoding per grant: whatever text decodes is exactly what its grant encodes; and no
    /// text makes the decoder panic.
    #[test]
    fn a_grant_has_one_encoding(
        fields in grant_fields(),
        at in any::<prop::sample::Index>(),
        byte in prop::sample::select(b" =-0aZ+:\t".to_vec()),
        noise in "[ -~]{0,80}",
    ) {
        let mut text = format!("{GRANT_VERSION} {fields}").into_bytes();
        let i = at.index(text.len());
        text[i] = byte;
        for t in [String::from_utf8(text).unwrap(), noise] {
            if let Ok(grant) = AppGrant::decode(&t) {
                prop_assert_eq!(grant.encode(), t);
            }
        }
    }

    /// A grant to a service of the box's: that service asks for desired state and brings images, an app of
    /// its name neither; its prefix need not be its name's, and any image is one by its hash.
    #[test]
    fn a_grant_to_a_service(other in "[a-z][a-z0-9-]{0,30}", bucket in "[a-z_]{1,9}", key in "[a-z]{1,9}") {
        let grant = AppGrant::from_fields("service=workbench").unwrap();
        let own = Who::Service { name: "workbench" };
        let app = Who::App { bucket: "workbench" };
        let (bucket, key) = (bucket.as_str(), key.as_str());
        for act in [Act::Desire, Act::Bring] {
            prop_assert!(grant.allows(own, act));
            prop_assert!(!grant.allows(app, act));
            prop_assert!(!grant.allows(Who::Anyone, act));
            let another = Who::Service { name: &other };
            prop_assert_eq!(grant.allows(another, act), other == "workbench");
            prop_assert!(!allows(own, Reach::Lan, act));
        }
        for act in [Act::Read { bucket, key }, Act::Write { bucket, key }] {
            prop_assert!(!grant.allows(own, act));
            prop_assert!(!allows(own, Reach::Lan, act));
        }
        prop_assert!(grant.covers("lab-notes") && !grant.covers("lab-") && !grant.covers("notes"));
        let hash = format!("sha256:{}", "ab".repeat(32));
        prop_assert!(grant.takes(&hash));
        prop_assert!(!grant.takes("bramble-app-pages") && !grant.takes("any") && !grant.takes("sha256:ab"));
    }

    /// Who made an app reads that app's bucket: get and list, in the bucket of an app under the prefix that
    /// carries its own mark. Not another's app, not the owner's of such a name, no write, and nobody else.
    #[test]
    fn who_made_an_app_reads_its_bucket(
        service in any::<bool>(), tail in "[a-z0-9]{1,9}", other in "x[a-z]{1,9}", key in "[a-z/]{0,9}",
        marked in prop::sample::select(vec![None, Some("maker"), Some("another")]),
    ) {
        let kind = if service { "service" } else { "app" };
        let fields = format!("{kind}=maker prefix=maker-lab- count=2 replicas=1 image=any");
        let grant = AppGrant::from_fields(&fields).unwrap();
        let (own, not) = (Who::Service { name: "maker" }, Who::App { bucket: "maker" });
        let (own, not) = if service { (own, not) } else { (not, own) };
        let (made, key) = (format!("maker-lab-{tail}"), key.as_str());
        let read = |bucket| Act::Read { bucket, key };
        prop_assert_eq!(grant.reads(own, read(&made), marked), marked == Some("maker"));
        // A mark is not enough where the name is no made app's.
        prop_assert!(!grant.reads(own, read(&other), Some("maker")));
        for act in [Act::Write { bucket: &made, key }, Act::Desire, Act::Bring] {
            prop_assert!(!grant.reads(own, act, Some("maker")));
        }
        for who in [not, Who::Anyone, Who::Owner, Who::Service { name: &other }, Who::App { bucket: &made }] {
            prop_assert!(!grant.reads(who, read(&made), Some("maker")));
        }
    }

    /// The grant admits its own app's key and nobody else; it covers exactly the names longer
    /// than its prefix that start with it, never its own app.
    #[test]
    fn a_grant_admits_its_app_and_covers_its_prefix(
        fields in grant_fields(),
        other in "[a-z][a-z0-9-]{0,30}",
        tail in "[a-z0-9-]{0,10}",
    ) {
        let grant = AppGrant::from_fields(&fields).unwrap();
        let own = Who::App { bucket: grant.app() };
        let another = Who::App { bucket: &other };
        prop_assert!(grant.allows(own, Act::Desire));
        prop_assert!(!grant.allows(Who::Owner, Act::Desire));
        prop_assert!(!grant.allows(Who::Anyone, Act::Desire));
        prop_assert_eq!(grant.allows(another, Act::Desire), other == grant.app());
        let service = Who::Service { name: grant.app() };
        prop_assert!(!grant.allows(service, Act::Desire));
        prop_assert!(!grant.allows(own, Act::Bring));
        prop_assert!(!grant.covers(grant.app()));
        prop_assert!(!grant.covers(grant.prefix()));
        let under = format!("{}{tail}x", grant.prefix());
        prop_assert!(grant.covers(&under));
        prop_assert_eq!(
            grant.covers(&other),
            other.len() > grant.prefix().len() && other.starts_with(grant.prefix())
        );
        // The rule itself is unchanged: desired state stays the owner's.
        prop_assert!(!allows(own, Reach::Apps, Act::Desire));
    }
}
