//! The laws of the lease of kind `sign-in` (decision 0091): its answers and texts round-trip and
//! are read in one form only, untrusted bytes never make it panic, and whatever the device answers
//! and whenever, the device is asked one ask at a time, never sooner than the floor after an answer,
//! and no token is put on past its end.

use bramble_out_rules::{Answered, LeaseKind, LeaseText, Step};
use bramble_sign_in_lease::{
    ASK_TIMEOUT_MS, Answer, DEVICE, FLOOR_MS, Settings, SignIn, USE_MARGIN_MS,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn an_answer_round_trips(token in "[!-~]{1,64}", end in any::<u64>()) {
        let a = Answer::token(token.as_bytes(), end).unwrap();
        let (status, body) = a.encode();
        prop_assert_eq!(status, 200);
        prop_assert!(Answer::read(status, &body).unwrap() == a);
    }

    #[test]
    fn an_answer_is_read_in_one_form_only(
        status in prop_oneof![Just(200u16), Just(404), Just(410), Just(502), Just(503), any::<u16>()],
        body in prop::collection::vec(any::<u8>(), 0..80),
    ) {
        if let Ok(a) = Answer::read(status, &body) {
            prop_assert_eq!(a.encode(), (status, body));
        }
    }

    #[test]
    fn a_lease_text_round_trips(
        profile in "[a-z]([a-z0-9-]{0,10}[a-z0-9])?",
        host in "[a-z][a-z0-9-]{0,8}\\.example",
        port in prop::option::of(1u16..),
    ) {
        let h = match port {
            Some(p) => format!("{host}:{p}"),
            None => host.clone(),
        };
        let s = Settings::new(&profile, &h).unwrap();
        let bytes = s.lease_text().unwrap().encode();
        let back = Settings::from_text(&LeaseText::decode(&bytes).unwrap()).unwrap();
        prop_assert_eq!(back, s);
    }

    #[test]
    fn a_lease_text_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..120)) {
        if let Ok(t) = LeaseText::decode(&bytes) {
            let _ = Settings::from_text(&t);
        }
    }

    /// Whatever the device answers, and whenever: one ask at a time, never sooner than the floor
    /// after an answer (or after an ask given up), and every value put on is good past `now`.
    #[test]
    fn the_device_is_asked_one_at_a_time_and_never_sooner_than_its_floor(
        events in prop::collection::vec((0u64..200_000, 0u8..10, 0u64..7_200_000), 1..80),
    ) {
        let settings = Settings::new("provider", "api.example").unwrap();
        let mut m = SignIn::new(settings, DEVICE);
        let mut now = 1_781_000_000_000u64;
        let mut asked_at: Option<u64> = None;
        let mut answered_at: Option<u64> = None;
        let mut last_value: Vec<u8> = Vec::new();
        for (dt, what, life) in events {
            now += dt;
            if what < 4 {
                // A request: a step.
                if let Some(at) = asked_at
                    && now >= at + ASK_TIMEOUT_MS
                {
                    asked_at = None;
                    answered_at = Some(now);
                }
                let step = m.step(now, [0; 16]);
                let asks = match &step {
                    Step::Ask(_) => true,
                    Step::Use { leased, renew } => {
                        prop_assert!(leased.until_ms > now, "a value past its end");
                        prop_assert!(leased.until_ms + USE_MARGIN_MS > now);
                        last_value = leased.value.clone();
                        renew.is_some()
                    }
                    Step::Pending { until_ms } => {
                        prop_assert!(asked_at.is_some(), "pending with no ask out");
                        prop_assert!(*until_ms > now);
                        false
                    }
                    _ => false,
                };
                if asks {
                    prop_assert!(asked_at.is_none(), "a second ask while one is out");
                    if let Some(a) = answered_at {
                        prop_assert!(now >= a + FLOOR_MS, "asked {} ms after an answer", now - a);
                    }
                    asked_at = Some(now);
                }
            } else if what == 9 {
                m.refused_at_use(now, &last_value);
            } else if asked_at.is_some() {
                let token = if life % 2 == 0 { "made-up-access-1" } else { "made-up-access-2" };
                let answer = match what {
                    4 => Some(Answer::token(token.as_bytes(), now + life).unwrap()),
                    5 => Some(Answer::NoSignIn),
                    6 => Some(Answer::Ended),
                    7 => Some(if life % 2 == 0 { Answer::Busy } else { Answer::Failed }),
                    _ => None,
                };
                match answer {
                    Some(a) => {
                        let (status, body) = a.encode();
                        m.answered(now, Some(&Answered { status, fields: &[], body: &body }));
                    }
                    None => m.answered(now, None),
                }
                asked_at = None;
                answered_at = Some(now);
            }
        }
    }
}

proptest! {
    /// Every call its callers write is read back as itself, and whatever a caller sends, the
    /// device's reading of it never panics and, when it takes a call, takes it in one form.
    #[test]
    fn a_call_round_trips(
        profile in "[a-z]([a-z0-9-]{0,10}[a-z0-9])?",
        workspace in proptest::option::of("[A-Za-z0-9_-]{1,20}"),
        code in "[!-~]{1,40}",
        which in 0u8..4,
    ) {
        use bramble_sign_in_lease::Call;
        let call = match which {
            0 => Call::Lease { profile },
            1 => Call::SignIn { profile, workspace },
            2 => Call::Code { profile, code },
            _ => Call::SignOut { profile },
        };
        let (method, path, body) = call.request();
        prop_assert!(Call::parse(method, &path, &body).unwrap() == call);
    }

    #[test]
    fn a_call_is_read_in_one_form_only(
        method in prop_oneof![Just("POST"), Just("DELETE"), Just("GET")],
        path in prop_oneof![
            "/lease/[a-z0-9./-]{0,12}",
            "/sign-in/[a-z0-9./-]{0,12}",
            "/sign-in/[a-z]{1,6}/code",
            "[ -~]{0,20}",
        ],
        body in prop::collection::vec(any::<u8>(), 0..40),
    ) {
        use bramble_sign_in_lease::Call;
        if let Ok(call) = Call::parse(method, &path, &body) {
            let (m, p, b) = call.request();
            prop_assert_eq!((m, p.as_str()), (method, path.as_str()));
            // The one line break a body may end with is the only freedom.
            let trimmed = body.strip_suffix(b"\n").unwrap_or(&body);
            let written = b.strip_suffix(b"\n").unwrap_or(&b);
            prop_assert_eq!(trimmed, written);
        }
    }
}
