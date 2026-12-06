//! The laws of signing and checking: a signature holds for the request it was made for, at
//! the time it was made, and for no other; the rule gives each signer what it may do and no
//! more; and no bytes make the checker panic.

use bramble_access::{
    Act, PLACES, Reach, Refusal, Request, SKEW, Signature, Signer, Who, allows, sign_as_owner,
    sign_with_key, signer,
};
use bramble_membership::OwnerSecret;
use proptest::prelude::*;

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
    s.payload = bramble_access::UNSIGNED_PAYLOAD.to_owned();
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
