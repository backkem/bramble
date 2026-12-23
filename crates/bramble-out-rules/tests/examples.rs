//! Examples that double as documentation: the route's first agent's rule (decision 0074), as an
//! app (0075) and with a lease (0078).

use bramble_out_rules::{
    AppName, Asked, Count, EdgeRefusal, LeaseText, Requester, Rule, Scheme, ask_lease, ask_secret,
    asked_lease, asked_secret, keep_field,
};

const AGENT: &str = "from=169.254.1.2 to=https://api.anthropic.com/v1/messages methods=POST \
                     secret=anthropic header=x-api-key cap=60";

fn ask<'a>(method: &'a str, host: &'a str, path: &'a str) -> Asked<'a> {
    Asked {
        requester: Requester::Device("169.254.1.2".parse().unwrap()),
        method,
        scheme: Scheme::Https,
        host,
        port: 443,
        path_and_query: path,
    }
}

#[test]
fn the_agents_rule() {
    let rule = Rule::from_fields(AGENT).unwrap();
    assert_eq!(rule.encode(), format!("out-rule 1 {AGENT}"));
    let host = "api.anthropic.com";
    assert!(rule.matches(&ask("POST", host, "/v1/messages")));
    assert!(rule.matches(&ask("POST", host, "/v1/messages?beta=true")));
    // Another method, another path, a path that could be read as another, another host.
    assert!(!rule.matches(&ask("GET", host, "/v1/messages")));
    assert!(!rule.matches(&ask("POST", host, "/v1/messages/batches")));
    assert!(!rule.matches(&ask("POST", host, "/v1/messages/../models")));
    assert!(!rule.matches(&ask("POST", host, "/v1/%6dessages")));
    assert!(!rule.matches(&ask("POST", "api.anthropic.com.example", "/v1/messages")));
    // The node asks its edge for the secret by name and field; the edge reads it back.
    let secret = rule.secret().unwrap();
    assert_eq!(ask_secret(secret), "anthropic x-api-key");
    assert_eq!(asked_secret(b"anthropic x-api-key").as_ref(), Some(secret));
    // What the device sent that could carry a credential stays behind.
    for dropped in ["x-api-key", "Authorization", "cookie", "bramble-secret"] {
        assert!(!keep_field(dropped, rule.filled()), "{dropped}");
    }
    assert!(keep_field("anthropic-version", rule.filled()));
}

/// The same agent as an app (decision 0075): every replica of `agent` on the box, a wait for a
/// model's answer and a body for its context. `brambled --allow` writes the version for the owner.
#[test]
fn the_agent_as_an_app() {
    let fields = "from=app:agent to=https://api.anthropic.com/v1/messages methods=POST \
                  secret=anthropic header=x-api-key cap=60 wait=300 body=256";
    let rule = Rule::from_fields(fields).unwrap();
    assert_eq!(rule.encode(), format!("out-rule 2 {fields}"));
    assert_eq!((rule.wait_ms(), rule.body_bytes()), (300_000, 262_144));
    let agent = Requester::App(AppName::new("agent").unwrap());
    let asked = Asked {
        requester: agent,
        ..ask("POST", "api.anthropic.com", "/v1/messages")
    };
    assert!(rule.matches(&asked));
    // The device at 169.254.1.2 is not the app, and another app is not either.
    assert!(!rule.matches(&ask("POST", "api.anthropic.com", "/v1/messages")));
    let other = Requester::App(AppName::new("pages").unwrap());
    assert!(!rule.matches(&Asked {
        requester: other,
        ..asked
    }));
    assert_eq!(agent.field(), ("app", "agent".to_owned()));
    // The first agent's rule names no wait and no body: it stays version 1, 30 s and 64 KiB.
    let device = Rule::from_fields(AGENT).unwrap();
    assert_eq!(
        (device.version(), device.wait_ms(), device.body_bytes()),
        (1, 30_000, 65_536)
    );
}

/// The same agent with a lease in the key's place (decision 0078): a token made for the occasion,
/// in `authorization`. The node asks for it by name as for a secret, and drops the same fields.
#[test]
fn the_agent_with_a_lease() {
    let fields = "from=app:agent to=https://api.anthropic.com/v1/messages methods=POST \
                  lease=anthropic header=authorization cap=60 wait=300 body=256";
    let rule = Rule::from_fields(fields).unwrap();
    assert_eq!(rule.encode(), format!("out-rule 3 {fields}"));
    assert_eq!(rule.version(), 3);
    assert!(rule.secret().is_none());
    let lease = rule.lease().unwrap();
    assert_eq!(ask_lease(lease), "anthropic authorization");
    assert_eq!(
        asked_lease(b"anthropic authorization").as_ref(),
        Some(lease)
    );
    assert_eq!(asked_lease(b"anthropic"), None);
    for dropped in ["Authorization", "x-api-key", "cookie", "bramble-lease"] {
        assert!(!keep_field(dropped, rule.filled()), "{dropped}");
    }
    assert!(keep_field("anthropic-version", rule.filled()));
    // A lease is held to a secret's conditions; a rule names one or the other.
    for (bad, field) in [
        (fields.replace("https://", "http://"), "to"),
        (fields.replace(" methods=POST", ""), "methods"),
        (fields.replace(" cap=60", ""), "cap"),
        (fields.replace(" header=authorization", ""), "header"),
        (
            fields.replace(" lease=", " secret=anthropic lease="),
            "lease",
        ),
    ] {
        assert_eq!(Rule::from_fields(&bad).unwrap_err().field, field, "{bad}");
    }
}

/// A lease's text: its kind on the first line, then the kind's settings in the kind's order.
#[test]
fn a_leases_text() {
    let text = LeaseText::new(
        "made-up",
        &[("host", "provider.example"), ("profile", "anthropic")],
    )
    .unwrap();
    let bytes = text.encode();
    assert_eq!(
        bytes,
        b"bramble-lease 1 made-up\nhost=provider.example\nprofile=anthropic\n"
    );
    let back = LeaseText::decode(&bytes).unwrap();
    assert_eq!(
        (back.kind(), back.get("profile")),
        ("made-up", Some("anthropic"))
    );
    // Its Debug never shows a value.
    assert!(!format!("{back:?}").contains("anthropic"));
}

#[test]
fn the_cap() {
    let mut count = Count::default();
    for second in 0..60 {
        assert_eq!(count.take(60, second * 1_000), Ok(()));
    }
    // The 61st within the hour waits until the first leaves it.
    assert_eq!(count.take(60, 60_000), Err(3_540_000));
    assert_eq!(count.take(60, 3_600_000), Ok(()));
}

#[test]
fn the_edges_words() {
    let no = EdgeRefusal::from_word(b"no-secret").unwrap();
    assert_eq!(no.word(), "no-secret");
    assert_eq!(
        (no.status(), no.words("anthropic").as_str()),
        (403, "this box holds no secret anthropic")
    );
    assert_eq!(EdgeRefusal::from_word(b"echoed").unwrap().status(), 502);
    assert_eq!(EdgeRefusal::from_word(b"nonsense"), None);
    // A lease's (decision 0078).
    for (word, status, words) in [
        ("no-lease", 403, "this box holds no lease anthropic"),
        (
            "lease-unreadable",
            403,
            "the lease anthropic cannot be read: write it again with brambled ctl <dir> lease anthropic",
        ),
        (
            "lease-refused",
            403,
            "the lease anthropic has no value to give",
        ),
        (
            "lease-unanswered",
            502,
            "whoever gives the lease anthropic did not answer",
        ),
        (
            "not-for-host",
            403,
            "the lease anthropic is not for this host",
        ),
    ] {
        let r = EdgeRefusal::from_word(word.as_bytes()).unwrap();
        assert_eq!(r.word(), word);
        assert_eq!(
            (r.status(), r.lease_words("anthropic").as_str()),
            (status, words)
        );
    }
    let echoed = EdgeRefusal::from_word(b"echoed").unwrap();
    assert_eq!(
        echoed.lease_words("anthropic"),
        "the answer carried the lease anthropic: withheld"
    );
}
