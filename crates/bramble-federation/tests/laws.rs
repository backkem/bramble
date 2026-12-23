//! The laws of a box's federation, through the seam the edge uses ([`LeaseKind`]): when the lease
//! asks, renews, gives its token and waits, and what it does with any bytes (decision 0078). Each
//! runs natively and as wasm.

use bramble_federation::{
    Claims, Federation, Key, MAX_RETRY_AFTER_S, Settings, TOKEN_URL, read_answer,
};
use bramble_out_rules::{Answered, AskTo, EdgeRefusal, LeaseKind, LeaseText, Step};
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use proptest::prelude::*;

fn settings() -> Settings {
    Settings {
        token_url: "https://tokens.example:8443/v1/oauth/token".into(),
        issuer: "https://bramble.invalid/owner/0123456789abcdef".into(),
        subject: "bramble-box:00112233445566778899aabbccddeeff".into(),
        organization: Some("00000000-0000-4000-8000-000000000000".into()),
        rule: Some("fdrl_01AbC".into()),
        account: Some("svac_01AbC".into()),
        workspace: None,
    }
}

fn lease() -> Federation {
    Federation::new(Key::from_bytes(&[0x22; 32]).unwrap(), settings()).unwrap()
}

fn token(expires_in: u64) -> Vec<u8> {
    format!(
        r#"{{"access_token":"sk-ant-oat01-made-up-0001","token_type":"Bearer","expires_in":{expires_in},"scope":"workspace:inference"}}"#
    )
    .into_bytes()
}

/// The value of [`token`]'s token, as the lease puts it on.
const BEARER: &[u8] = b"Bearer sk-ant-oat01-made-up-0001";

const DENIED: &[u8] = br#"{"type":"error","error":{"type":"authentication_error","message":"Authentication failed"},"request_id":"req_1"}"#;

/// The answer `status`, `body`, with `fields`, given to the lease at `now`.
fn answer(l: &mut Federation, now: u64, status: u16, fields: &[(&str, &str)], body: &[u8]) {
    let fields: Vec<(String, Vec<u8>)> = fields
        .iter()
        .map(|(n, v)| ((*n).to_owned(), v.as_bytes().to_vec()))
        .collect();
    l.answered(
        now,
        Some(&Answered {
            status,
            fields: &fields,
            body,
        }),
    );
}

fn date(seconds: u64) -> String {
    // The IMF-fixdate of `seconds`, for the few days these tests use (from 2026-12-12).
    let day = seconds / 86_400;
    let base = 20_799; // 2026-12-12, a Saturday.
    assert!((base..base + 19).contains(&day), "{seconds}");
    let names = ["Sat", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri"];
    let s = seconds % 86_400;
    format!(
        "{}, {:02} Dec 2026 {:02}:{:02}:{:02} GMT",
        names[((day - base) % 7) as usize],
        12 + day - base,
        s / 3_600,
        s / 60 % 60,
        s % 60
    )
}

const T0: u64 = 1_797_106_244_000; // Sat, 12 Dec 2026 20:10:44 GMT

#[test]
fn the_ask_is_the_lease_s_own() {
    let mut l = lease();
    assert_eq!(l.for_host(), ("tokens.example", 8443));
    let Step::Ask(ask) = l.step(T0, [1; 16]) else {
        panic!("no ask");
    };
    assert_eq!(ask.to, AskTo::World);
    assert_eq!(
        (ask.method.as_str(), ask.url.as_str()),
        ("POST", settings().token_url.as_str())
    );
    assert_eq!(
        ask.fields,
        [("content-type".to_owned(), b"application/json".to_vec())]
    );
    assert_eq!(ask.wait_ms, 30_000);
    let body = String::from_utf8(ask.body.clone()).unwrap();
    assert!(
        body.starts_with(
            r#"{"grant_type":"urn:ietf:params:oauth:grant-type:jwt-bearer","assertion":"ey"#
        ),
        "{body}"
    );
    assert!(body.ends_with(r#","federation_rule_id":"fdrl_01AbC","organization_id":"00000000-0000-4000-8000-000000000000","service_account_id":"svac_01AbC"}"#), "{body}");
    // Its Debug shows neither body nor fields.
    assert!(!format!("{ask:?}").contains("ey"), "{ask:?}");
    // The provider's own endpoint: port 443.
    let mut s = settings();
    s.token_url = TOKEN_URL.into();
    let l = Federation::new(Key::from_bytes(&[0x22; 32]).unwrap(), s).unwrap();
    assert_eq!(l.for_host(), ("api.anthropic.com", 443));
}

#[test]
fn exchange_use_renew_end() {
    let mut l = lease();
    assert!(matches!(l.step(T0, [1; 16]), Step::Ask(_)));
    // Asked and not answered: the next request waits for it.
    assert_eq!(
        l.step(T0 + 5, [2; 16]),
        Step::Pending {
            until_ms: T0 + 30_000
        }
    );
    answer(&mut l, T0 + 300, 200, &[], &token(600));
    // Used, no renewal, until two minutes before its end.
    match l.step(T0 + 1_000, [3; 16]) {
        Step::Use {
            leased,
            renew: None,
        } => {
            assert_eq!(leased.header, "authorization");
            assert_eq!(leased.value, b"Bearer sk-ant-oat01-made-up-0001");
            assert_eq!(leased.until_ms, T0 + 300 + 600_000 - 10_000);
        }
        other => panic!("{other:?}"),
    }
    let renew_at = T0 + 300 + 600_000 - 120_000;
    assert!(matches!(
        l.step(renew_at - 1, [4; 16]),
        Step::Use { renew: None, .. }
    ));
    // At the mark: used, and renewed meanwhile, once.
    assert!(matches!(
        l.step(renew_at, [5; 16]),
        Step::Use { renew: Some(_), .. }
    ));
    assert!(matches!(
        l.step(renew_at + 1, [6; 16]),
        Step::Use { renew: None, .. }
    ));
    // The renewal answered with a new token: used from then on, its own end.
    answer(&mut l, renew_at + 500, 200, &[], &token(600));
    match l.step(renew_at + 600, [7; 16]) {
        Step::Use { leased, .. } => {
            assert_eq!(leased.until_ms, renew_at + 500 + 600_000 - 10_000)
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_renewal_unanswered_then_refused() {
    let mut l = lease();
    let _ = l.step(T0, [1; 16]);
    answer(&mut l, T0, 200, &[], &token(600));
    let renew_at = T0 + 480_000;
    assert!(matches!(
        l.step(renew_at, [2; 16]),
        Step::Use { renew: Some(_), .. }
    ));
    // Never answered: after its timeout the token still serves, and a back-off follows.
    let late = renew_at + 31_000;
    assert!(matches!(
        l.step(late, [3; 16]),
        Step::Use { renew: None, .. }
    ));
    assert!(matches!(
        l.step(late + 29_000, [4; 16]),
        Step::Use { renew: None, .. }
    ));
    assert!(matches!(
        l.step(late + 30_000, [5; 16]),
        Step::Use { renew: Some(_), .. }
    ));
    // That one refused too, and the token past its end less the margin: refused in words, the
    // back-off (doubled) saying until when.
    answer(&mut l, late + 30_100, 401, &[], DENIED);
    match l.step(T0 + 595_000, [6; 16]) {
        Step::Refused(r) => {
            assert_eq!(r.why, EdgeRefusal::LeaseRefused);
            assert_eq!(r.until_ms, Some(late + 30_100 + 60_000));
            assert_eq!(
                r.words,
                "the provider refused this box's assertion: its key, the issuer, the rule or the clock; the Console's authentication history says which"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn refused_then_back_off_doubling() {
    let mut l = lease();
    let mut now = T0;
    let mut waits = Vec::new();
    for i in 0..8u8 {
        assert!(matches!(l.step(now, [i; 16]), Step::Ask(_)), "{i}");
        answer(&mut l, now + 100, 401, &[], DENIED);
        match l.step(now + 200, [0; 16]) {
            Step::Refused(r) => {
                let until = r.until_ms.unwrap();
                waits.push(until - (now + 100));
                now = until;
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(
        waits,
        [
            30_000, 60_000, 120_000, 240_000, 480_000, 900_000, 900_000, 900_000
        ]
    );
    // A token at last: the back-off is forgotten.
    assert!(matches!(l.step(now, [9; 16]), Step::Ask(_)));
    answer(&mut l, now, 200, &[], &token(600));
    assert!(matches!(l.step(now + 1, [9; 16]), Step::Use { .. }));
}

#[test]
fn unanswered_is_its_own_word() {
    let mut l = lease();
    let _ = l.step(T0, [1; 16]);
    l.answered(T0 + 30_000, None);
    match l.step(T0 + 30_001, [2; 16]) {
        Step::Refused(r) => {
            assert_eq!(r.why, EdgeRefusal::LeaseUnanswered);
            assert_eq!(r.words, "the provider's token endpoint did not answer");
            assert_eq!(r.until_ms, Some(T0 + 60_000));
        }
        other => panic!("{other:?}"),
    }
    // An ask outstanding past its timeout is taken as unanswered at the next step.
    let mut l = lease();
    let _ = l.step(T0, [1; 16]);
    assert!(matches!(
        l.step(T0 + 30_000, [2; 16]),
        Step::Refused(r) if r.why == EdgeRefusal::LeaseUnanswered
    ));
}

#[test]
fn the_clock_named_from_the_answer_s_date() {
    let now = T0;
    let mut l = lease();
    let _ = l.step(now, [1; 16]);
    answer(
        &mut l,
        now,
        401,
        &[("Date", &date(now / 1000 - 95))],
        DENIED,
    );
    let Step::Refused(r) = l.step(now + 1, [2; 16]) else {
        panic!("not refused");
    };
    assert_eq!(
        r.words,
        "the provider refused this box's assertion: this box's clock is 95 s ahead of the provider's; set it right"
    );
    let mut l = lease();
    let _ = l.step(now, [1; 16]);
    answer(
        &mut l,
        now,
        401,
        &[("date", &date(now / 1000 + 700))],
        DENIED,
    );
    let Step::Refused(r) = l.step(now + 1, [2; 16]) else {
        panic!("not refused");
    };
    assert!(r.words.contains("700 s behind"), "{}", r.words);
    // Within 30 s, or a date that is not one: the plain words.
    let mut l = lease();
    let _ = l.step(now, [1; 16]);
    answer(
        &mut l,
        now,
        401,
        &[("date", &date(now / 1000 + 20))],
        DENIED,
    );
    let Step::Refused(r) = l.step(now + 1, [2; 16]) else {
        panic!("not refused");
    };
    assert!(
        r.words.contains("the Console's authentication history"),
        "{}",
        r.words
    );
}

#[test]
fn retry_after_honoured() {
    let mut l = lease();
    let _ = l.step(T0, [1; 16]);
    answer(
        &mut l,
        T0,
        429,
        &[("retry-after", "300")],
        br#"{"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}"#,
    );
    match l.step(T0 + 299_000, [2; 16]) {
        Step::Refused(r) => {
            assert_eq!(
                r.words,
                "the provider's token endpoint is limiting this box"
            );
            assert_eq!(r.until_ms, Some(T0 + 300_000));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(l.step(T0 + 300_000, [3; 16]), Step::Ask(_)));
    // Nine digits of seconds, some thirty years: honoured up to an hour.
    answer(
        &mut l,
        T0 + 300_000,
        429,
        &[("retry-after", "999999999")],
        br#"{"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}"#,
    );
    let until = T0 + 300_000 + MAX_RETRY_AFTER_S * 1000;
    match l.step(T0 + 300_001, [4; 16]) {
        Step::Refused(r) => assert_eq!(r.until_ms, Some(until)),
        other => panic!("{other:?}"),
    }
    assert!(matches!(l.step(until, [5; 16]), Step::Ask(_)));
}

#[test]
fn a_token_refused_at_use() {
    let mut l = lease();
    let _ = l.step(T0, [1; 16]);
    answer(&mut l, T0, 200, &[], &token(600));
    // A value it never gave: nothing dropped.
    l.refused_at_use(T0 + 120_000, b"Bearer sk-ant-oat01-made-up-0002");
    assert!(matches!(l.step(T0 + 120_000, [2; 16]), Step::Use { .. }));
    // Refused long after it was given: dropped, asked again at once.
    l.refused_at_use(T0 + 120_000, BEARER);
    assert!(matches!(l.step(T0 + 120_001, [2; 16]), Step::Ask(_)));
    answer(&mut l, T0 + 120_100, 200, &[], &token(600));
    // Refused just after it was given: a back-off, not a loop.
    l.refused_at_use(T0 + 121_000, BEARER);
    match l.step(T0 + 121_001, [3; 16]) {
        Step::Refused(r) => {
            assert_eq!(r.words, "the provider refused a token it had just given")
        }
        other => panic!("{other:?}"),
    }
}

/// A request goes out with the first token while its renewal is asked; the renewal is answered
/// before the request's `401` comes back: the refusal is of the first token, so the second is
/// kept and put on the request sent again; a `401` on the second then drops it.
#[test]
fn a_renewal_answered_before_the_refusal_is_kept() {
    let mut l = lease();
    let _ = l.step(T0, [1; 16]);
    answer(&mut l, T0, 200, &[], &token(600));
    let Step::Use {
        leased: first,
        renew: Some(_),
    } = l.step(T0 + 500_000, [2; 16])
    else {
        panic!("the first token, and its renewal");
    };
    assert_eq!(first.value, BEARER);
    let second =
        br#"{"access_token":"sk-ant-oat01-made-up-0002","token_type":"Bearer","expires_in":600}"#;
    answer(&mut l, T0 + 500_100, 200, &[], second);
    l.refused_at_use(T0 + 503_000, &first.value);
    let Step::Use {
        leased,
        renew: None,
    } = l.step(T0 + 503_001, [3; 16])
    else {
        panic!("the second token kept");
    };
    assert_eq!(leased.value, b"Bearer sk-ant-oat01-made-up-0002");
    l.refused_at_use(T0 + 506_000, &leased.value);
    assert!(matches!(l.step(T0 + 506_001, [4; 16]), Step::Refused(_)));
}

fn verifies(key: &Key, jwt: &str) -> bool {
    let (input, sig) = jwt.rsplit_once('.').unwrap();
    let jwk = key.jwk();
    let field = |name: &str| {
        let from = jwk.find(&format!(r#""{name}":""#)).unwrap() + name.len() + 4;
        let to = from + jwk[from..].find('"').unwrap();
        de64(&jwk[from..to])
    };
    let mut point = vec![4u8];
    point.extend(field("x"));
    point.extend(field("y"));
    let vk = VerifyingKey::from_sec1_bytes(&point).unwrap();
    let Ok(sig) = Signature::from_slice(&de64(sig)) else {
        return false;
    };
    vk.verify(input.as_bytes(), &sig).is_ok()
}

/// Base64url, unpadded: the test's own reader.
fn de64(text: &str) -> Vec<u8> {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = Vec::new();
    for c in text.bytes() {
        bits = (bits << 6) | A.iter().position(|a| *a == c).unwrap() as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

fn en64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..=c.len() {
            out.push(char::from(A[((n >> (18 - 6 * i)) & 63) as usize]));
        }
    }
    out
}

fn settings_any() -> impl Strategy<Value = Settings> {
    (
        "[a-z]{1,12}(:[1-9][0-9]{0,3})?",
        "[a-zA-Z0-9:._/-]{1,40}",
        proptest::option::of("[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}"),
        proptest::option::of("fdrl_[A-Za-z0-9_-]{1,20}"),
        proptest::option::of("svac_[A-Za-z0-9_-]{1,20}"),
        proptest::option::of("wrkspc_[A-Za-z0-9_-]{1,20}"),
    )
        .prop_map(
            |(host, subject, organization, rule, account, workspace)| Settings {
                token_url: format!("https://{host}/token"),
                issuer: "https://bramble.invalid/owner/x".into(),
                subject,
                organization,
                rule,
                account,
                workspace,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every assertion verifies under the public key its JWK gives, and is the same when made
    /// again; one bit of its signature changed does not verify.
    #[test]
    fn an_assertion_verifies(d in any::<[u8; 32]>(), jti in any::<[u8; 16]>(), iat in 0u64..4_000_000_000, flip in 0usize..64) {
        let Ok(key) = Key::from_bytes(&d) else { return Ok(()); };
        let claims = Claims { iss: "https://i.example", sub: "bramble-box:x", aud: "https://api.anthropic.com", iat, exp: iat + 600, jti };
        let jwt = key.assertion(&claims).unwrap();
        prop_assert!(verifies(&key, &jwt));
        prop_assert_eq!(&jwt, &key.assertion(&claims).unwrap());
        let (input, sig) = jwt.rsplit_once('.').unwrap();
        let mut raw = de64(sig);
        raw[flip] ^= 1;
        let changed = format!("{input}.{}", en64(&raw));
        prop_assert!(!verifies(&key, &changed));
        prop_assert_eq!(Key::from_bytes(&key.to_bytes()).unwrap().jwk(), key.jwk());
    }

    /// A lease's text round trips: settings and key back as they were, and one text per lease.
    #[test]
    fn a_lease_text_round_trips(s in settings_any(), d in any::<[u8; 32]>()) {
        let Ok(key) = Key::from_bytes(&d) else { return Ok(()); };
        let text = s.lease_text(&key).unwrap();
        let bytes = text.encode();
        let (back, back_key) = Settings::from_text(&LeaseText::decode(&bytes).unwrap()).unwrap();
        prop_assert_eq!(&back, &s);
        prop_assert_eq!(back_key.to_bytes(), d);
        prop_assert_eq!(back.lease_text(&back_key).unwrap().encode(), bytes);
        prop_assert_eq!(Federation::from_text(&text).is_ok(), s.organization.is_some() && s.rule.is_some());
    }

    /// Any lease text of kind federation, and any answer, never panics: refused, or read.
    #[test]
    fn any_bytes(settings in proptest::collection::vec(("[a-z-]{1,12}", "[!-~]{1,60}"), 0..10), status in 100u16..600, body in proptest::collection::vec(any::<u8>(), 0..300), text in r#"[\[\]{}",:0-9a-z_\\ .eE+-]{0,120}"#, date in "[A-Za-z0-9 ,:]{0,32}") {
        let pairs: Vec<(&str, &str)> = settings.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        if let Ok(t) = LeaseText::new("federation", &pairs) {
            let _ = Settings::from_text(&t);
            let _ = Federation::from_text(&t);
        }
        let _ = read_answer(status, &body);
        let _ = read_answer(200, text.as_bytes());
        let mut l = lease();
        let _ = l.step(T0, [0; 16]);
        answer(&mut l, T0, status, &[("date", &date), ("retry-after", &date)], &body);
        let _ = l.step(T0 + 1, [0; 16]);
    }

    /// Whatever happens, in whatever order: a token is never given past its end less the margin,
    /// at most one ask is outstanding, after a refusal no ask comes before 30 s, and every refusal
    /// says until when.
    #[test]
    fn the_machines_laws(events in proptest::collection::vec((0u8..5, 1u64..400_000), 1..60)) {
        let mut l = lease();
        let mut now = T0;
        let mut outstanding = false;
        let mut until: Option<u64> = None;
        let mut refused_at: Option<u64> = None;
        let mut asked_at = 0u64;
        for (kind, step) in events {
            now += step;
            let timed_out = outstanding && now >= asked_at + 30_000;
            if outstanding && kind < 3 && !timed_out {
                match kind {
                    0 => { answer(&mut l, now, 200, &[], &token(600)); until = Some(now + 600_000); }
                    1 => { answer(&mut l, now, 401, &[], DENIED); refused_at = Some(now); }
                    _ => { l.answered(now, None); refused_at = Some(now); }
                }
                outstanding = false;
                continue;
            }
            if kind == 4 { l.refused_at_use(now, BEARER); until = None; continue; }
            if timed_out {
                outstanding = false;
                refused_at = Some(now);
            }
            match l.step(now, [kind; 16]) {
                Step::Use { leased, renew } => {
                    let u = until.expect("a token given back after it was dropped");
                    prop_assert!(now + 10_000 < u);
                    prop_assert_eq!(leased.until_ms, u - 10_000);
                    if renew.is_some() { prop_assert!(!outstanding); outstanding = true; asked_at = now; }
                }
                Step::Ask(_) => {
                    prop_assert!(!outstanding);
                    if let Some(r) = refused_at { prop_assert!(now >= r + 30_000); }
                    outstanding = true;
                    asked_at = now;
                }
                Step::Pending { until_ms } => prop_assert!(until_ms > now),
                Step::Refused(r) => prop_assert!(r.until_ms.is_some_and(|u| u > now)),
                other => prop_assert!(false, "{other:?}"),
            }
        }
    }
}
