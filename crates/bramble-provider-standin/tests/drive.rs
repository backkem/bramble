//! The box's lease of kind `federation` (`bramble-federation`, through the seam the edge uses)
//! driven end to end against the stand-in: boxes each with its own key, one issuer with their
//! public keys inline, one rule (decision 0078).

use bramble_federation::{Claims, Federation, Key, Settings};
use bramble_out_rules::{Answered, EdgeRefusal, LeaseKind, Step};
use bramble_provider_standin::{AUDIENCE, Denial, Endpoint, Issuer, Rule, http_date, verify_es256};
use serde_json::Value;

const ISSUER: &str = "https://bramble.invalid/owner/0123456789abcdef";
const ORG: &str = "00000000-0000-4000-8000-000000000000";
const RULE: &str = "fdrl_01standin";
const ACCOUNT: &str = "svac_01standin";
const WORKSPACE: &str = "wrkspc_01agent";
const T0: u64 = 1_797_106_244;

fn key(n: u8) -> Key {
    Key::from_bytes(&[n; 32]).unwrap()
}

fn jwk(k: &Key) -> Value {
    serde_json::from_str(&k.jwk()).unwrap()
}

fn rule() -> Rule {
    Rule {
        id: RULE.into(),
        organization: ORG.into(),
        subject_prefix: "bramble-box:*".into(),
        audience: None,
        token_lifetime_s: 600,
        scope: "workspace:inference".into(),
        service_account: ACCOUNT.into(),
        workspaces: vec![WORKSPACE.into()],
        archived: false,
    }
}

fn endpoint(keys: &[&Key], rule: Rule) -> Endpoint {
    Endpoint::new(
        Issuer {
            issuer_url: ISSUER.into(),
            keys: keys.iter().map(|k| jwk(k)).collect(),
            check_jti: true,
            max_jwt_lifetime_s: 3600,
        },
        rule,
    )
}

fn settings(box_name: &str) -> Settings {
    let mut s = Settings::new(ISSUER, &format!("bramble-box:{box_name}"));
    s.organization = Some(ORG.into());
    s.rule = Some(RULE.into());
    s.account = Some(ACCOUNT.into());
    s
}

fn lease(n: u8, box_name: &str) -> Federation {
    Federation::new(key(n), settings(box_name)).unwrap()
}

fn claims(sub: &str, iat: u64, jti: u8) -> Claims<'_> {
    Claims {
        iss: ISSUER,
        sub,
        aud: AUDIENCE,
        iat,
        exp: iat + 600,
        jti: [jti; 16],
    }
}

fn request(k: &Key, c: &Claims<'_>) -> Vec<u8> {
    settings("x")
        .token_request(&k.assertion(c).unwrap())
        .into_bytes()
}

fn denied(e: &mut Endpoint, now: u64, body: &[u8]) -> Denial {
    let a = e.exchange(now, body);
    assert_eq!(a.status, 401, "{}", String::from_utf8_lossy(&a.body));
    let v: Value = serde_json::from_slice(&a.body).unwrap();
    assert_eq!(v["type"], "error");
    assert_eq!(v["error"]["type"], "authentication_error");
    assert_eq!(v["error"]["message"], "Authentication failed");
    e.history().last().unwrap().1
}

/// The lease's step at the box's `box_s`: an ask made of the endpoint at its own `true_s`,
/// answered with its `date`; the step after that. `None` if the lease did not ask.
fn ask(
    l: &mut Federation,
    e: &mut Endpoint,
    box_ms: u64,
    true_s: u64,
    jti: u8,
) -> Option<(u16, Step)> {
    let ask = match l.step(box_ms, [jti; 16]) {
        Step::Ask(ask) => ask,
        Step::Use {
            renew: Some(ask), ..
        } => ask,
        _ => return None,
    };
    let answer = e.exchange(true_s, &ask.body);
    let fields = vec![("date".to_owned(), http_date(true_s).into_bytes())];
    l.answered(
        box_ms,
        Some(&Answered {
            status: answer.status,
            fields: &fields,
            body: &answer.body,
        }),
    );
    Some((answer.status, l.step(box_ms + 1, [jti; 16])))
}

fn bearer(step: &Step) -> String {
    match step {
        Step::Use { leased, .. } => String::from_utf8(leased.value.clone()).unwrap(),
        other => panic!("{other:?}"),
    }
}

/// Sign, exchange, use, renew, let a token end, be refused with it, exchange again; and a
/// request sent twice refused.
#[test]
fn sign_exchange_use_renew_expire_again() {
    let a = key(0x11);
    let mut e = endpoint(&[&a, &key(0x22)], rule());
    let mut l = lease(0x11, "a");
    let ms = |s: u64| s * 1000;
    let (status, step) = ask(&mut l, &mut e, ms(T0), T0, 1).unwrap();
    assert_eq!(status, 200);
    let first = bearer(&step);
    assert!(first.starts_with("Bearer sk-ant-oat01-standin-"), "{first}");
    assert_eq!(e.api(T0 + 1, Some(&first)), 200);
    // Two minutes before its end the lease renews while the token still serves.
    let (status, step) = ask(&mut l, &mut e, ms(T0 + 480), T0 + 480, 2).unwrap();
    assert_eq!(status, 200);
    let second = bearer(&step);
    assert_ne!(second, first);
    assert_eq!(e.api(T0 + 600, Some(&first)), 401);
    assert_eq!(e.api(T0 + 600, Some(&second)), 200);
    // Unused, the second ends; the API refuses it; the lease drops it and asks again at once.
    assert_eq!(e.api(T0 + 1_100, Some(&second)), 401);
    l.refused_at_use(ms(T0 + 1_100), second.as_bytes());
    let (_, step) = ask(&mut l, &mut e, ms(T0 + 1_100), T0 + 1_100, 3).unwrap();
    let third = bearer(&step);
    assert_eq!(e.api(T0 + 1_101, Some(&third)), 200);
    // Revoked: refused at use, asked again (the token is past a minute old), given a new one.
    e.revoke_all();
    assert_eq!(e.api(T0 + 1_200, Some(&third)), 401);
    l.refused_at_use(ms(T0 + 1_200), third.as_bytes());
    let (_, step) = ask(&mut l, &mut e, ms(T0 + 1_200), T0 + 1_200, 4).unwrap();
    assert_eq!(e.api(T0 + 1_201, Some(&bearer(&step))), 200);
    assert_eq!(e.given(), 4);
    assert!(e.history().is_empty(), "{:?}", e.history());
    // The same request sent again (a replay of its `jti`): refused, and said in the history.
    let body = request(&a, &claims("bramble-box:a", T0, 9));
    assert_eq!(e.exchange(T0, &body).status, 200);
    assert_eq!(denied(&mut e, T0 + 2, &body), Denial::JtiReused);
}

/// Each way an assertion is denied, each a `401` "Authentication failed" with its reason only in
/// the history.
#[test]
fn denials() {
    let a = key(0x11);
    let stranger = key(0x33);
    let mut e = endpoint(&[&a], rule());
    let sub = "bramble-box:a";
    let r = request(&stranger, &claims(sub, T0, 1));
    assert_eq!(denied(&mut e, T0, &r), Denial::UnknownKid);
    // Expired: the assertion's end more than 30 s ago (a box's clock 11 minutes behind) ...
    let r = request(&a, &claims(sub, T0 - 660, 2));
    assert_eq!(denied(&mut e, T0, &r), Denial::Expired);
    // ... but 29 s past its end it is still taken: the leeway.
    let r = request(&a, &claims(sub, T0 - 629, 3));
    assert_eq!(e.exchange(T0, &r).status, 200);
    let r = request(&a, &claims(sub, T0 + 60, 4));
    assert_eq!(denied(&mut e, T0, &r), Denial::IatInFuture);
    let mut c = claims(sub, T0, 5);
    c.aud = "https://example.com";
    assert_eq!(denied(&mut e, T0, &request(&a, &c)), Denial::Audience);
    let mut c = claims(sub, T0, 6);
    c.iss = "https://bramble.invalid/owner/0123456789abcdeF";
    assert_eq!(denied(&mut e, T0, &request(&a, &c)), Denial::Issuer);
    let r = request(&a, &claims("laptop:a", T0, 7));
    assert_eq!(denied(&mut e, T0, &r), Denial::Subject);
    let mut c = claims(sub, T0, 8);
    c.exp = T0 + 3601;
    assert_eq!(denied(&mut e, T0, &request(&a, &c)), Denial::TooLong);
    let jwt = a.assertion(&claims(sub, T0, 9)).unwrap();
    let flipped = format!(
        "{}{}",
        &jwt[..jwt.len() - 2],
        if jwt.ends_with('A') { "AB" } else { "AA" }
    );
    let r = settings("a").token_request(&flipped).into_bytes();
    assert_eq!(denied(&mut e, T0, &r), Denial::Signature);
    let hs = jwt.replacen(
        jwt.split('.').next().unwrap(),
        "eyJhbGciOiJIUzI1NiIsImtpZCI6ImEifQ",
        1,
    );
    let r = settings("a").token_request(&hs).into_bytes();
    assert_eq!(denied(&mut e, T0, &r), Denial::Algorithm);
    let mut s = settings("a");
    s.account = Some("svac_other".into());
    let r = s
        .token_request(&a.assertion(&claims(sub, T0, 10)).unwrap())
        .into_bytes();
    assert_eq!(denied(&mut e, T0, &r), Denial::Account);
    let n = e.history().len();
    let bad = e.exchange(T0, br#"{"grant_type":"password"}"#);
    assert_eq!(bad.status, 400);
    let v: Value = serde_json::from_slice(&bad.body).unwrap();
    assert_eq!(v["error"]["type"], "invalid_request_error");
    let mut s = settings("a");
    s.rule = Some("fdrl_unknown".into());
    let r = s
        .token_request(&a.assertion(&claims(sub, T0, 11)).unwrap())
        .into_bytes();
    assert_eq!(e.exchange(T0, &r).status, 401);
    assert_eq!(e.history().len(), n);
}

/// What the owner does at the provider's side: a box added, a box removed, the rule archived.
#[test]
fn boxes_come_and_go() {
    let (a, b, c) = (key(0x11), key(0x22), key(0x44));
    let mut e = endpoint(&[&a, &b], rule());
    let ok = |e: &mut Endpoint, k: &Key, now: u64, jti: u8| {
        e.exchange(now, &request(k, &claims("bramble-box:k", now, jti)))
            .status
    };
    assert_eq!(ok(&mut e, &a, T0, 1), 200);
    assert_eq!(ok(&mut e, &b, T0, 2), 200);
    assert_eq!(ok(&mut e, &c, T0, 3), 401);
    e.set_keys(vec![jwk(&a), jwk(&b), jwk(&c)]);
    assert_eq!(ok(&mut e, &c, T0 + 1, 4), 200);
    let minted_by_b = e.exchange(T0 + 2, &request(&b, &claims("bramble-box:b", T0 + 2, 5)));
    let token: Value = serde_json::from_slice(&minted_by_b.body).unwrap();
    let bearer = format!("Bearer {}", token["access_token"].as_str().unwrap());
    e.set_keys(vec![jwk(&a), jwk(&c)]);
    assert_eq!(ok(&mut e, &b, T0 + 3, 6), 401);
    assert_eq!(e.history().last().unwrap().1, Denial::UnknownKid);
    assert_eq!(ok(&mut e, &a, T0 + 3, 7), 200);
    assert_eq!(e.api(T0 + 300, Some(&bearer)), 200);
    assert_eq!(e.api(T0 + 602, Some(&bearer)), 401);
    e.archive();
    assert_eq!(ok(&mut e, &a, T0 + 4, 8), 401);
    assert_eq!(e.history().last().unwrap().1, Denial::Archived);
}

/// The token's lifetime: the lesser of the rule's and twice the assertion's remaining life, never
/// below 60 s; and a rule of several workspaces wants one named.
#[test]
fn lifetimes_and_workspaces() {
    let a = key(0x11);
    let life = |rule_s: u64, iat: u64| {
        let mut r = rule();
        r.token_lifetime_s = rule_s;
        let mut e = endpoint(&[&a], r);
        let answer = e.exchange(T0, &request(&a, &claims("bramble-box:a", iat, 1)));
        let v: Value = serde_json::from_slice(&answer.body).unwrap();
        v["expires_in"].as_u64().unwrap()
    };
    assert_eq!(life(600, T0), 600);
    assert_eq!(life(3600, T0), 1200);
    assert_eq!(life(600, T0 - 580), 60);
    let mut r = rule();
    r.workspaces = vec![WORKSPACE.into(), "wrkspc_02other".into()];
    let mut e = endpoint(&[&a], r);
    let body = request(&a, &claims("bramble-box:a", T0, 2));
    assert_eq!(denied(&mut e, T0, &body), Denial::WorkspaceRequired);
    let mut s = settings("a");
    s.workspace = Some(WORKSPACE.into());
    let body = s
        .token_request(&a.assertion(&claims("bramble-box:a", T0, 3)).unwrap())
        .into_bytes();
    assert_eq!(e.exchange(T0, &body).status, 200);
}

/// A box whose key the owner never uploaded, and whose clock is 95 s ahead: refused in words that
/// name the clock, asked 8 times in an hour, then four an hour.
#[test]
fn a_misconfigured_box_backs_off() {
    let mut e = endpoint(&[&key(0x11)], rule());
    let mut l = lease(0x55, "e");
    let mut box_ms = (T0 + 95) * 1000;
    let end = box_ms + 3_600_000;
    let mut asked = 0u8;
    while box_ms < end {
        match ask(&mut l, &mut e, box_ms, box_ms / 1000 - 95, asked) {
            Some((status, Step::Refused(r))) => {
                asked += 1;
                assert_eq!(status, 401);
                assert_eq!(r.why, EdgeRefusal::LeaseRefused);
                assert!(r.words.contains("95 s ahead"), "{}", r.words);
                box_ms = r.until_ms.unwrap();
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(asked, 8);
    assert!(e.history().iter().all(|(_, d)| *d == Denial::UnknownKid));
}

/// The answer's `date`, as the stand-in writes it.
#[test]
fn dates() {
    assert_eq!(http_date(0), "Thu, 01 Jan 1970 00:00:00 GMT");
    assert_eq!(http_date(784_111_777), "Sun, 06 Nov 1994 08:49:37 GMT");
    assert_eq!(http_date(T0), "Sat, 12 Dec 2026 20:10:44 GMT");
    assert_eq!(http_date(1_835_395_200), "Tue, 29 Feb 2028 00:00:00 GMT");
}

/// RFC 7515, appendix A.3: an ES256 JWS made by another implementation verifies under the
/// stand-in's verifier, and does not with one character changed; and the box's own vector.
#[test]
fn rfc7515_a3_verifies() {
    let jwk: Value = serde_json::json!({
        "kty": "EC",
        "crv": "P-256",
        "x": "f83OJ3D2xF1Bg8vub9tLe1gHMzV76e8Tus9uPHvRVEU",
        "y": "x_FEzRu9m36HLN_tue659LNpXW6pCyStikYjKIWI5a0",
    });
    let jws = concat!(
        "eyJhbGciOiJFUzI1NiJ9",
        ".",
        "eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ",
        ".",
        "DtEhU3ljbEg8L38VWAfUAqOyKAM6-Xx-F4GawxaepmXFCgfTjDxw5djxLa8ISlSApmWQxfKTUJqPP3-Kg6NU1Q"
    );
    assert_eq!(verify_es256(&jwk, jws), Ok(()));
    let changed = jws.replacen("ICJleHAi", "ICJleHBi", 1);
    assert_eq!(verify_es256(&jwk, &changed), Err(Denial::Signature));
    let ours: Value = serde_json::from_str(include_str!(
        "../../bramble-federation/tests/vectors/jwk.json"
    ))
    .unwrap();
    let assertion = include_str!("../../bramble-federation/tests/vectors/assertion.txt").trim_end();
    assert_eq!(verify_es256(&ours, assertion), Ok(()));
}
