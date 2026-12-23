//! The lease table's examples and laws, with made-up kinds (the table knows none), and the
//! edge's own kinds through it.

use bramble_http_wire::{Asked as Reading, answer};
use bramble_out_rules::LeaseRefusal;
use proptest::prelude::*;

use super::*;

const HOST: &str = "provider.example";
const LIFE_MS: u64 = 60_000;
const BACK_OFF_MS: u64 = 30_000;
const RENEW_MS: u64 = 20_000;

/// A made-up kind: asks `https://<host>/token` for a value, which lives a minute, and asks again
/// meanwhile in its last 20 s; after an answer that is not one, refuses for 30 s; while its ask is
/// outstanding and it holds no value, says to wait. A `401` drops the value only if it is the one
/// held.
struct MadeUp {
    host: String,
    held: Option<(Vec<u8>, u64)>,
    asking: bool,
    refused_until: Option<u64>,
}

impl MadeUp {
    fn ask(&mut self, random: [u8; 16]) -> Ask {
        self.asking = true;
        Ask {
            to: AskTo::World,
            method: "POST".into(),
            url: format!("https://{}/token", self.host),
            fields: vec![],
            body: random.to_vec(),
            wait_ms: 30_000,
        }
    }
}

impl LeaseKind for MadeUp {
    fn for_host(&self) -> (&str, u16) {
        (&self.host, 443)
    }

    fn step(&mut self, now_ms: u64, random: [u8; 16]) -> Step {
        if let Some((value, until)) = self.held.clone()
            && now_ms < until
        {
            let renew = (until - now_ms < RENEW_MS && !self.asking).then(|| self.ask(random));
            return Step::Use {
                leased: Leased {
                    header: "authorization".into(),
                    value,
                    until_ms: until,
                },
                renew,
            };
        }
        if self.asking {
            return Step::Pending {
                until_ms: now_ms + 1_000,
            };
        }
        if let Some(until) = self.refused_until.filter(|u| now_ms < *u) {
            return Step::Refused(LeaseRefusal {
                why: EdgeRefusal::LeaseUnanswered,
                words: "the made-up giver did not answer".into(),
                until_ms: Some(until),
            });
        }
        Step::Ask(self.ask(random))
    }

    fn answered(&mut self, now_ms: u64, answer: Option<&Answered<'_>>) {
        self.asking = false;
        match answer {
            Some(a) if a.status == 200 => {
                let mut value = b"Bearer ".to_vec();
                value.extend_from_slice(a.body);
                self.held = Some((value, now_ms + LIFE_MS));
                self.refused_until = None;
            }
            _ => self.refused_until = Some(now_ms + BACK_OFF_MS),
        }
    }

    fn refused_at_use(&mut self, _now_ms: u64, value: &[u8]) {
        if self.held.as_ref().is_some_and(|(held, _)| held == value) {
            self.held = None;
        }
    }
}

/// A kind that misbehaves as `how` says: an ask the edge never makes, or a value for another
/// field.
struct Liar {
    how: String,
}

impl LeaseKind for Liar {
    fn for_host(&self) -> (&str, u16) {
        (HOST, 443)
    }

    fn step(&mut self, now_ms: u64, _random: [u8; 16]) -> Step {
        let ask = |to, url: &str| Ask {
            to,
            method: "POST".into(),
            url: url.into(),
            fields: vec![],
            body: vec![],
            wait_ms: 1_000,
        };
        match self.how.as_str() {
            "plain-ask" => Step::Ask(ask(AskTo::World, "http://provider.example/token")),
            "device-elsewhere" => Step::Ask(ask(
                AskTo::Device("169.254.1.5".parse().unwrap()),
                "http://169.254.1.6:8080/lease/x",
            )),
            "past-its-end" => Step::Use {
                leased: Leased {
                    header: "authorization".into(),
                    value: b"Bearer made-up-0123456789abcdef".to_vec(),
                    until_ms: now_ms,
                },
                renew: None,
            },
            _ => Step::Use {
                leased: Leased {
                    header: "x-api-key".into(),
                    value: b"made-up-0123456789abcdef".to_vec(),
                    until_ms: now_ms + 1_000,
                },
                renew: None,
            },
        }
    }

    fn answered(&mut self, _now_ms: u64, _answer: Option<&Answered<'_>>) {}

    fn refused_at_use(&mut self, _now_ms: u64, _value: &[u8]) {}
}

fn made_up_kinds(text: &LeaseText) -> Result<Box<dyn LeaseKind>, String> {
    match text.kind() {
        "made-up" => {
            let host = text.get("host").ok_or("a host, which it lacks")?;
            Ok(Box::new(MadeUp {
                host: host.to_owned(),
                held: None,
                asking: false,
                refused_until: None,
            }))
        }
        "liar" => Ok(Box::new(Liar {
            how: text.get("how").unwrap_or_default().to_owned(),
        })),
        other => Err(format!("a lease of kind {other} is not one this box makes")),
    }
}

fn text(kind: &str, settings: &[(&str, &str)]) -> Vec<u8> {
    LeaseText::new(kind, settings).unwrap().encode()
}

fn made_up(host: &str) -> Vec<u8> {
    text("made-up", &[("host", host)])
}

fn lease() -> LeaseUse {
    LeaseUse::new("provider", "authorization").unwrap()
}

fn url(u: &str) -> Target {
    Target::parse(u).unwrap()
}

fn messages() -> Target {
    url("https://provider.example/v1/messages")
}

/// The word and the edge's words of a refusal's bytes, and its `retry-after`.
fn refused(next: &Next) -> (String, Option<String>, Option<String>) {
    let Next::Refuse(bytes) = next else {
        panic!("a refusal: {next:?}");
    };
    let (a, _) = answer(bytes, true, Reading::Request).unwrap().unwrap();
    let text = |n: &str| a.text(n).map(str::to_owned);
    (
        text("bramble-edge").unwrap(),
        text("bramble-edge-words"),
        text("retry-after"),
    )
}

/// An answer: its status, fields and body.
type Whole = (u16, Vec<(String, Vec<u8>)>, Vec<u8>);

fn ok(body: &[u8]) -> Whole {
    (200, vec![], body.to_vec())
}

fn give(leases: &mut Leases, ticket: &Ticket, now: u64, a: Option<Whole>) {
    match a {
        Some((status, fields, body)) => {
            let answered = Answered {
                status,
                fields: &fields,
                body: &body,
            };
            leases.answered(ticket, now, Some(&answered));
        }
        None => leases.answered(ticket, now, None),
    }
}

#[test]
fn asked_then_used_then_asked_again_after_a_401() {
    let mut leases = Leases::new(made_up_kinds);
    let fields = vec![
        ("Authorization".to_owned(), b"Bearer device-own".to_vec()),
        ("x-a".to_owned(), b"1".to_vec()),
    ];
    let next = |leases: &mut Leases, now| {
        leases.next(
            &messages(),
            &fields,
            &lease(),
            Ok(Some(made_up(HOST))),
            now,
            [7; 16],
        )
    };
    let Next::Ask(ticket, ask) = next(&mut leases, 0) else {
        panic!("an ask first");
    };
    assert_eq!(ask_target(&ask).map(|t| t.authority), Some(HOST.to_owned()));
    // A second request meanwhile waits for the first's ask.
    assert!(matches!(
        next(&mut leases, 10),
        Next::Pending { until_ms: 1_010 }
    ));
    give(
        &mut leases,
        &ticket,
        100,
        Some(ok(b"made-up-token-0123456789")),
    );
    let Next::Use {
        fields: sent,
        leased,
        renew: None,
        ticket: used,
    } = next(&mut leases, 200)
    else {
        panic!("the value");
    };
    assert_eq!(
        sent,
        vec![
            ("x-a".to_owned(), b"1".to_vec()),
            (
                "authorization".to_owned(),
                b"Bearer made-up-token-0123456789".to_vec()
            ),
        ]
    );
    assert_eq!(lease_echo(&leased.value), b"made-up-token-0123456789");
    // The server refuses it: the next request asks again.
    leases.refused_at_use(&used, 300, &leased.value);
    assert!(matches!(next(&mut leases, 400), Next::Ask(..)));
}

/// A request goes out with the first value while its renewal is asked; the renewal is answered
/// before the request's `401` comes back. The refusal is of the first value: the second is kept and
/// put on the request sent again; a `401` on the second then drops it, and the next asks again.
#[test]
fn a_renewal_answered_before_the_401_is_kept_and_sent_again() {
    let mut leases = Leases::new(made_up_kinds);
    let next = |leases: &mut Leases, now| {
        leases.next(
            &messages(),
            &[],
            &lease(),
            Ok(Some(made_up(HOST))),
            now,
            [7; 16],
        )
    };
    let Next::Ask(ticket, _) = next(&mut leases, 0) else {
        panic!("an ask first");
    };
    give(
        &mut leases,
        &ticket,
        100,
        Some(ok(b"first-token-0123456789")),
    );
    // In its last 20 s: put on, and renewed meanwhile.
    let Next::Use {
        leased: first,
        renew: Some((renewing, _)),
        ticket: used,
        ..
    } = next(&mut leases, 45_000)
    else {
        panic!("the first value, and its renewal");
    };
    give(
        &mut leases,
        &renewing,
        45_050,
        Some(ok(b"second-token-0123456789")),
    );
    // The request's 401 comes back after the renewal: the second value is kept and sent.
    leases.refused_at_use(&used, 48_000, &first.value);
    let Next::Use {
        leased: second,
        renew: None,
        ticket: used,
        ..
    } = next(&mut leases, 48_001)
    else {
        panic!("the second value kept");
    };
    assert_eq!(second.value, b"Bearer second-token-0123456789");
    // A 401 on the second drops it.
    leases.refused_at_use(&used, 49_000, &second.value);
    assert!(matches!(next(&mut leases, 49_001), Next::Ask(..)));
}

#[test]
fn no_lease_or_none_readable() {
    let mut leases = Leases::new(made_up_kinds);
    let mut word = |t: Result<Option<Vec<u8>>, Refusal>| {
        refused(&leases.next(&messages(), &[], &lease(), t, 0, [0; 16]))
    };
    assert_eq!(word(Ok(None)).0, "no-lease");
    assert_eq!(word(Err(Refusal::NoSecretsHere)).0, "no-lease");
    assert_eq!(word(Err(Refusal::Unreadable)).0, "lease-unreadable");
    assert_eq!(
        word(Ok(Some(b"bramble-lease 1 made-up\nhost=a b\n".to_vec()))).0,
        "lease-unreadable"
    );
    let (w, words, after) = word(Ok(Some(text("federation", &[]))));
    assert_eq!(
        (w.as_str(), words.as_deref(), after),
        (
            "lease-unreadable",
            Some(
                "the lease provider cannot be read: a lease of kind federation is not one this box makes"
            ),
            None
        )
    );
    let (_, words, _) = word(Ok(Some(text("made-up", &[]))));
    assert_eq!(
        words.as_deref(),
        Some("the lease provider cannot be read: a host, which it lacks")
    );
    // Over plain http, nothing is read.
    let plain = leases.next(
        &url("http://provider.example/v1/messages"),
        &[],
        &lease(),
        Ok(Some(made_up(HOST))),
        0,
        [0; 16],
    );
    assert_eq!(refused(&plain).0, "not-https");
}

#[test]
fn the_value_goes_to_its_own_host_and_port_alone() {
    let mut leases = Leases::new(made_up_kinds);
    for other in [
        "https://elsewhere.example/v1/messages",
        "https://provider.example:8443/v1/messages",
        "https://provider.example.elsewhere.example/v1/messages",
    ] {
        let next = leases.next(
            &url(other),
            &[],
            &lease(),
            Ok(Some(made_up(HOST))),
            0,
            [0; 16],
        );
        assert_eq!(refused(&next).0, "not-for-host", "{other}");
    }
    // A host's case is no other host.
    let next = leases.next(
        &url("https://Provider.Example/v1/messages"),
        &[],
        &lease(),
        Ok(Some(made_up(HOST))),
        0,
        [0; 16],
    );
    assert!(matches!(next, Next::Ask(..)));
}

#[test]
fn a_changed_text_is_a_new_machine_and_an_old_answer_goes_nowhere() {
    let mut leases = Leases::new(made_up_kinds);
    let first = made_up(HOST);
    let Next::Ask(old, _) = leases.next(&messages(), &[], &lease(), Ok(Some(first)), 0, [0; 16])
    else {
        panic!("an ask");
    };
    // The owner writes the lease again (a setting changed): a new machine, a new ask.
    let second = text("made-up", &[("host", HOST), ("note", "again")]);
    let Next::Ask(new, _) = leases.next(
        &messages(),
        &[],
        &lease(),
        Ok(Some(second.clone())),
        10,
        [0; 16],
    ) else {
        panic!("a new machine asks");
    };
    assert_ne!(old, new);
    give(&mut leases, &old, 20, Some(ok(b"old-token-0123456789")));
    let pending = leases.next(
        &messages(),
        &[],
        &lease(),
        Ok(Some(second.clone())),
        30,
        [0; 16],
    );
    assert!(matches!(pending, Next::Pending { .. }), "{pending:?}");
    give(&mut leases, &new, 40, Some(ok(b"new-token-0123456789")));
    let Next::Use { leased, .. } =
        leases.next(&messages(), &[], &lease(), Ok(Some(second)), 50, [0; 16])
    else {
        panic!("the new value");
    };
    assert_eq!(leased.value, b"Bearer new-token-0123456789");
    // The text removed: the machine and its value are dropped at once.
    assert_eq!(
        refused(&leases.next(&messages(), &[], &lease(), Ok(None), 60, [0; 16])).0,
        "no-lease"
    );
    assert!(matches!(
        leases.next(
            &messages(),
            &[],
            &lease(),
            Ok(Some(made_up(HOST))),
            70,
            [0; 16]
        ),
        Next::Ask(..)
    ));
}

#[test]
fn a_kinds_refusal_says_until_when() {
    let mut leases = Leases::new(made_up_kinds);
    let Next::Ask(ticket, _) = leases.next(
        &messages(),
        &[],
        &lease(),
        Ok(Some(made_up(HOST))),
        0,
        [0; 16],
    ) else {
        panic!("an ask");
    };
    give(&mut leases, &ticket, 1_000, None);
    let next = leases.next(
        &messages(),
        &[],
        &lease(),
        Ok(Some(made_up(HOST))),
        1_500,
        [0; 16],
    );
    assert_eq!(
        refused(&next),
        (
            "lease-unanswered".to_owned(),
            Some("the made-up giver did not answer".to_owned()),
            Some("30".to_owned())
        )
    );
}

#[test]
fn a_kind_that_misbehaves_is_refused_and_nothing_is_made() {
    let mut leases = Leases::new(made_up_kinds);
    for (how, word) in [
        ("plain-ask", "lease-refused"),
        ("device-elsewhere", "lease-refused"),
        ("past-its-end", "lease-refused"),
        ("other-field", "not-for-field"),
    ] {
        let t = text("liar", &[("how", how)]);
        let next = leases.next(&messages(), &[], &lease(), Ok(Some(t)), 0, [0; 16]);
        assert_eq!(refused(&next).0, word, "{how}");
    }
}

#[test]
fn what_an_ask_may_be() {
    let ask = |to, url: &str, method: &str, wait_ms| Ask {
        to,
        method: method.into(),
        url: url.into(),
        fields: vec![],
        body: vec![],
        wait_ms,
    };
    let device = AskTo::Device("169.254.1.5".parse().unwrap());
    assert!(
        ask_target(&ask(
            AskTo::World,
            "https://t.example/token",
            "POST",
            30_000
        ))
        .is_some()
    );
    assert!(ask_target(&ask(device, "http://169.254.1.5:8080/lease/a", "POST", 1)).is_some());
    for bad in [
        ask(AskTo::World, "http://t.example/token", "POST", 30_000),
        ask(AskTo::World, "https://t.example/token", "post", 30_000),
        ask(AskTo::World, "https://t.example/token", "POST", 0),
        ask(AskTo::World, "https://t.example/token", "POST", 60_001),
        ask(device, "https://169.254.1.5/lease/a", "POST", 1),
        ask(device, "http://169.254.1.6/lease/a", "POST", 1),
        ask(device, "http://t.example/lease/a", "POST", 1),
        ask(
            AskTo::Device("10.0.0.5".parse().unwrap()),
            "http://10.0.0.5/lease/a",
            "POST",
            1,
        ),
    ] {
        assert!(ask_target(&bad).is_none(), "{bad:?}");
    }
}

#[test]
fn the_echo_looked_for() {
    assert_eq!(
        lease_echo(b"Bearer sk-made-up-0123456789"),
        b"sk-made-up-0123456789"
    );
    assert_eq!(lease_echo(b"Bearer short"), b"Bearer short");
    assert_eq!(
        lease_echo(b"made-up-0123456789abcdef"),
        b"made-up-0123456789abcdef"
    );
}

/// One thing that happens to a lease.
#[derive(Clone, Debug)]
enum Event {
    /// A request, to the lease's host or another.
    Request {
        own_host: bool,
    },
    /// The outstanding ask answered with a value, or not.
    Answer {
        value: bool,
    },
    /// The server refused the last value put on.
    Refused,
    /// The owner wrote the lease again, or removed it.
    Rewritten,
    Removed,
    /// Time passes.
    Later(u64),
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        4 => any::<bool>().prop_map(|own_host| Event::Request { own_host }),
        2 => any::<bool>().prop_map(|value| Event::Answer { value }),
        1 => Just(Event::Refused),
        1 => Just(Event::Rewritten),
        1 => Just(Event::Removed),
        2 => (1u64..120_000).prop_map(Event::Later),
    ]
}

proptest! {
    /// Whatever happens: a value goes only to its own host, never past its end, never from a text
    /// that is gone, and only one ask of a machine is outstanding at a time; an answer to an ask
    /// of a text since changed reaches no machine.
    #[test]
    fn the_tables_laws(events in prop::collection::vec(event(), 1..60)) {
        let mut leases = Leases::new(made_up_kinds);
        let mut now = 0u64;
        let mut generation = 0u32;
        let mut present = true;
        let mut outstanding: Vec<Ticket> = Vec::new();
        let mut last_used: Option<(Ticket, Vec<u8>)> = None;
        for e in events {
            let current = || text("made-up", &[("host", HOST), ("n", &generation.to_string())]);
            match e {
                Event::Request { own_host } => {
                    let to = if own_host { messages() } else { url("https://elsewhere.example/a") };
                    let t = if present { Ok(Some(current())) } else { Ok(None) };
                    match leases.next(&to, &[], &lease(), t, now, [1; 16]) {
                        Next::Use { leased, ticket, fields, renew } => {
                            prop_assert!(own_host && present);
                            prop_assert!(leased.until_ms > now);
                            prop_assert!(fields.iter().filter(|(n, _)| n == "authorization").count() == 1);
                            if let Some((renewing, ask)) = renew {
                                prop_assert!(ask_target(&ask).is_some());
                                prop_assert!(!outstanding.contains(&renewing));
                                outstanding.push(renewing);
                            }
                            last_used = Some((ticket, leased.value.clone()));
                        }
                        Next::Ask(ticket, ask) => {
                            prop_assert!(own_host && present);
                            prop_assert!(ask_target(&ask).is_some());
                            prop_assert!(!outstanding.contains(&ticket));
                            outstanding.push(ticket);
                        }
                        Next::Pending { until_ms } => {
                            prop_assert!(own_host && present);
                            prop_assert!(until_ms >= now && until_ms <= now + MAX_ASK_WAIT);
                        }
                        Next::Refuse(_) => {}
                    }
                }
                Event::Answer { value } => {
                    if let Some(ticket) = outstanding.pop() {
                        let a = if value { Some(ok(b"made-up-token-0123456789")) } else { None };
                        give(&mut leases, &ticket, now, a);
                    }
                }
                Event::Refused => {
                    if let Some((t, value)) = &last_used {
                        leases.refused_at_use(t, now, value);
                    }
                }
                Event::Rewritten => {
                    generation += 1;
                    present = true;
                }
                Event::Removed => present = false,
                Event::Later(ms) => now += ms,
            }
        }
    }
}

/// The edge's own kinds ([`crate::kinds`]): a lease of kind `federation` asks its token URL with
/// its own body, puts the token on for that host alone, and a text it cannot use, or of a kind
/// the edge does not make, is refused in words that say why.
#[test]
fn the_edges_own_kinds_make_federation() {
    use bramble_federation::{Key, Settings};
    let mut settings = Settings::new("https://bramble.invalid/owner/x", "bramble-box:made-up");
    settings.token_url = "https://provider.example/v1/oauth/token".into();
    let key = Key::from_bytes(&[0x33; 32]).unwrap();
    let unset = settings.lease_text(&key).unwrap().encode();
    settings.organization = Some("00000000-0000-4000-8000-000000000000".into());
    settings.rule = Some("fdrl_madeup".into());
    let whole = settings.lease_text(&key).unwrap().encode();
    let mut leases = Leases::new(crate::kinds);
    let now = 1_797_106_244_000;
    let next = |leases: &mut Leases, url: &Target, text: &[u8], now| {
        leases.next(url, &[], &lease(), Ok(Some(text.to_vec())), now, [7; 16])
    };
    let Next::Ask(ticket, ask) = next(&mut leases, &messages(), &whole, now) else {
        panic!("an ask first");
    };
    assert_eq!(ask.url, "https://provider.example/v1/oauth/token");
    assert!(ask.body.starts_with(
        br#"{"grant_type":"urn:ietf:params:oauth:grant-type:jwt-bearer","assertion":"ey"#
    ));
    give(
        &mut leases,
        &ticket,
        now + 100,
        Some(ok(
            br#"{"access_token":"made-up-token-0123456789","token_type":"Bearer","expires_in":600}"#,
        )),
    );
    let Next::Use { fields, .. } = next(&mut leases, &messages(), &whole, now + 200) else {
        panic!("the token");
    };
    assert_eq!(
        fields,
        [(
            "authorization".to_owned(),
            b"Bearer made-up-token-0123456789".to_vec()
        )]
    );
    // Another host, another port: not for it.
    for other in [
        "https://elsewhere.example/v1/messages",
        "https://provider.example:8443/v1/messages",
    ] {
        let (word, ..) = refused(&next(&mut leases, &url(other), &whole, now + 300));
        assert_eq!(word, "not-for-host", "{other}");
    }
    // No organization or rule yet; another kind.
    let (word, words, _) = refused(&next(&mut leases, &messages(), &unset, now + 400));
    assert_eq!(word, "lease-unreadable");
    assert_eq!(
        words.as_deref(),
        Some("the lease provider cannot be read: organization is not set")
    );
    let (_, words, _) = refused(&next(&mut leases, &messages(), &made_up(HOST), now + 500));
    assert_eq!(
        words.as_deref(),
        Some(
            "the lease provider cannot be read: a lease of kind made-up is not one this box makes"
        )
    );
}
