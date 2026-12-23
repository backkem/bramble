//! The lease of kind `sign-in` (decision 0091), step by step: what the edge is told to do at each
//! request, and what the device's answers make of it.

use bramble_out_rules::{Answered, AskTo, EdgeRefusal, LeaseKind, LeaseText, Step};
use bramble_sign_in_lease::{
    ASK_TIMEOUT_MS, Answer, DEVICE, FLOOR_MS, FRESH_MS, RENEW_BEFORE_MS, SignIn, USE_MARGIN_MS,
};

const T0: u64 = 1_781_000_000_000;
const HOUR: u64 = 3_600_000;

fn lease() -> SignIn {
    let text = LeaseText::decode(b"bramble-lease 1 sign-in\nprofile=provider\nhost=api.example\n")
        .unwrap();
    SignIn::from_text(&text).unwrap()
}

fn answer(m: &mut SignIn, now: u64, a: &Answer) {
    let (status, body) = a.encode();
    m.answered(
        now,
        Some(&Answered {
            status,
            fields: &[],
            body: &body,
        }),
    );
}

fn token(t: &str, end: u64) -> Answer {
    Answer::token(t.as_bytes(), end).unwrap()
}

/// The value a step puts on, and whether it also asks.
fn used(step: &Step) -> Option<(String, bool)> {
    match step {
        Step::Use { leased, renew } => Some((
            String::from_utf8(leased.value.clone()).unwrap(),
            renew.is_some(),
        )),
        _ => None,
    }
}

fn refused(step: &Step) -> (EdgeRefusal, String, Option<u64>) {
    match step {
        Step::Refused(r) => (r.why, r.words.clone(), r.until_ms),
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn the_device_is_asked_and_its_token_put_on_until_shortly_before_its_end() {
    let mut m = lease();
    assert_eq!(m.for_host(), ("api.example", 443));
    let Step::Ask(ask) = m.step(T0, [0; 16]) else {
        panic!("asks first");
    };
    assert_eq!(ask.to, AskTo::Device(DEVICE));
    assert_eq!(
        (ask.method.as_str(), ask.url.as_str()),
        ("POST", "http://169.254.1.5:8080/lease/provider")
    );
    assert!(ask.fields.is_empty() && ask.body.is_empty());
    assert_eq!(ask.wait_ms, ASK_TIMEOUT_MS);
    // Another request while the ask is out waits for it.
    assert_eq!(
        m.step(T0 + 5, [0; 16]),
        Step::Pending {
            until_ms: T0 + ASK_TIMEOUT_MS
        }
    );
    let end = T0 + HOUR;
    answer(&mut m, T0 + 200, &token("made-up-access-1", end));
    let Step::Use { leased, renew } = m.step(T0 + 300, [0; 16]) else {
        panic!("a token");
    };
    assert_eq!(leased.header, "authorization");
    assert_eq!(leased.value, b"Bearer made-up-access-1");
    assert_eq!(leased.until_ms, end - USE_MARGIN_MS);
    assert!(renew.is_none());
    // Up to 150 s before its end, nothing asked.
    let renew_at = end - RENEW_BEFORE_MS;
    assert_eq!(
        used(&m.step(renew_at - 1, [0; 16])),
        Some(("Bearer made-up-access-1".into(), false))
    );
    // Then put on and asked again meanwhile; the tool refreshes only with 120 s left, so the same
    // token comes back, and the next ask is a floor later.
    assert_eq!(
        used(&m.step(renew_at, [0; 16])),
        Some(("Bearer made-up-access-1".into(), true))
    );
    answer(&mut m, renew_at + 100, &token("made-up-access-1", end));
    assert_eq!(
        used(&m.step(renew_at + 100 + FLOOR_MS - 1, [0; 16])),
        Some(("Bearer made-up-access-1".into(), false))
    );
    let again = renew_at + 100 + FLOOR_MS;
    assert_eq!(
        used(&m.step(again, [0; 16])),
        Some(("Bearer made-up-access-1".into(), true))
    );
    answer(
        &mut m,
        again + 900,
        &token("made-up-access-2", again + HOUR),
    );
    assert_eq!(
        used(&m.step(again + 1_000, [0; 16])),
        Some(("Bearer made-up-access-2".into(), false))
    );
}

#[test]
fn what_the_device_refuses_is_said_in_the_edges_words() {
    // No sign-in: `no-lease`, no retry-after (the owner signs in), asked again a floor later.
    let mut m = lease();
    m.step(T0, [0; 16]);
    answer(&mut m, T0, &Answer::NoSignIn);
    let (why, words, until) = refused(&m.step(T0 + 1, [0; 16]));
    assert_eq!((why, until), (EdgeRefusal::NoLease, None));
    assert_eq!(
        words,
        "this box holds no sign-in provider: sign in with brambled ctl <dir> sign-in provider"
    );
    assert!(matches!(
        m.step(T0 + FLOOR_MS - 1, [0; 16]),
        Step::Refused(_)
    ));
    assert!(matches!(m.step(T0 + FLOOR_MS, [0; 16]), Step::Ask(_)));
    // Ended: `lease-refused`, and a token held before is dropped.
    let mut m = lease();
    m.step(T0, [0; 16]);
    answer(&mut m, T0, &token("made-up-access-1", T0 + HOUR));
    m.step(T0 + HOUR - RENEW_BEFORE_MS, [0; 16]);
    answer(&mut m, T0 + HOUR - RENEW_BEFORE_MS, &Answer::Ended);
    let (why, words, until) = refused(&m.step(T0 + HOUR - RENEW_BEFORE_MS + 1, [0; 16]));
    assert_eq!((why, until), (EdgeRefusal::LeaseRefused, None));
    assert!(
        words.starts_with("the sign-in provider has ended"),
        "{words}"
    );
    // Busy, then failed: `lease-unanswered`, retry-after the back-off, doubled.
    let mut m = lease();
    m.step(T0, [0; 16]);
    answer(&mut m, T0, &Answer::Busy);
    let (why, _, until) = refused(&m.step(T0 + 1, [0; 16]));
    assert_eq!(
        (why, until),
        (EdgeRefusal::LeaseUnanswered, Some(T0 + 30_000))
    );
    let t1 = T0 + 30_000;
    assert!(matches!(m.step(t1, [0; 16]), Step::Ask(_)));
    answer(&mut m, t1, &Answer::Failed);
    let (why, words, until) = refused(&m.step(t1 + 1, [0; 16]));
    assert_eq!(
        (why, until),
        (EdgeRefusal::LeaseUnanswered, Some(t1 + 60_000))
    );
    assert_eq!(
        words,
        "the sign-in device could not give the token of provider"
    );
    // An answer in no form of the device's, and a token at its end.
    let mut m = lease();
    m.step(T0, [0; 16]);
    m.answered(
        T0,
        Some(&Answered {
            status: 200,
            fields: &[],
            body: b"{\"token\":\"x\"}",
        }),
    );
    assert_eq!(
        refused(&m.step(T0 + 1, [0; 16])).0,
        EdgeRefusal::LeaseUnanswered
    );
    let mut m = lease();
    m.step(T0, [0; 16]);
    answer(&mut m, T0, &token("made-up-access-1", T0 + USE_MARGIN_MS));
    let (why, _, until) = refused(&m.step(T0 + 1, [0; 16]));
    assert_eq!((why, until), (EdgeRefusal::LeaseRefused, Some(T0 + 30_000)));
}

#[test]
fn an_ask_unanswered_is_waited_out_then_backed_off() {
    let mut m = lease();
    assert!(matches!(m.step(T0, [0; 16]), Step::Ask(_)));
    // The edge gave up: no answer.
    m.answered(T0 + ASK_TIMEOUT_MS, None);
    let (why, words, until) = refused(&m.step(T0 + ASK_TIMEOUT_MS + 1, [0; 16]));
    assert_eq!(
        (why, words.as_str(), until),
        (
            EdgeRefusal::LeaseUnanswered,
            "the sign-in device did not answer",
            Some(T0 + 2 * ASK_TIMEOUT_MS)
        )
    );
    // An ask whose answer never came is taken as unanswered at its timeout.
    let mut m = lease();
    m.step(T0, [0; 16]);
    assert!(matches!(
        m.step(T0 + ASK_TIMEOUT_MS - 1, [0; 16]),
        Step::Pending { .. }
    ));
    assert!(matches!(
        m.step(T0 + ASK_TIMEOUT_MS, [0; 16]),
        Step::Refused(_)
    ));
}

#[test]
fn a_token_the_provider_refuses() {
    // Refused soon after it was given: backed off, in words that send the owner to sign in.
    let mut m = lease();
    m.step(T0, [0; 16]);
    answer(&mut m, T0, &token("made-up-access-1", T0 + HOUR));
    m.refused_at_use(T0 + 1_000, b"Bearer made-up-access-1");
    let (why, words, until) = refused(&m.step(T0 + 1_001, [0; 16]));
    assert_eq!((why, until), (EdgeRefusal::LeaseRefused, None));
    assert!(words.starts_with("the provider refused the token of the sign-in provider"));
    // Refused long after: dropped, and the device asked at once.
    let mut m = lease();
    m.step(T0, [0; 16]);
    answer(&mut m, T0, &token("made-up-access-1", T0 + HOUR));
    m.refused_at_use(T0 + FRESH_MS, b"Bearer made-up-access-1");
    assert!(matches!(m.step(T0 + FRESH_MS, [0; 16]), Step::Ask(_)));
    // A value no longer held (a newer token came while the request was out): the newer is kept.
    let mut m = lease();
    m.step(T0, [0; 16]);
    answer(&mut m, T0, &token("made-up-access-2", T0 + HOUR));
    m.refused_at_use(T0 + 1_000, b"Bearer made-up-access-1");
    assert_eq!(
        used(&m.step(T0 + 1_001, [0; 16])),
        Some(("Bearer made-up-access-2".into(), false))
    );
}

#[test]
fn another_host_and_port() {
    let text = LeaseText::decode(b"bramble-lease 1 sign-in\nprofile=box-2\nhost=127.0.0.1:47844\n")
        .unwrap();
    let m = SignIn::from_text(&text).unwrap();
    assert_eq!(m.for_host(), ("127.0.0.1", 47844));
    assert_eq!(m.ask().url, "http://169.254.1.5:8080/lease/box-2");
}
