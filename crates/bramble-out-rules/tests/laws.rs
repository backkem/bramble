//! The laws of out rules, their cap, the secret's text (decision 0074) and the lease's text (0078),
//! natively and as wasm.

use bramble_out_rules::{
    AppName, Asked, Count, HOUR_MS, LeaseText, LeaseTextError, Requester, Rule, Scheme, SecretUse,
    ask_tunnel, ask_wait, asked_tunnel, asked_wait, carries, decode_secret, encode_secret,
    keep_field, safe_path, value_from_input,
};
use proptest::prelude::*;

fn name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,30}[a-z0-9]"
}

fn host() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z][a-z0-9-]{0,10}[a-z0-9](\\.[a-z][a-z0-9]{0,10}){0,3}",
        (0u8..=255, 0u8..=255).prop_map(|(a, b)| format!("10.{a}.{b}.1")),
        Just("[::1]".to_owned()),
    ]
}

fn path() -> impl Strategy<Value = String> {
    (
        prop::collection::vec("[a-zA-Z0-9_~-]{1,8}", 0..4),
        any::<bool>(),
    )
        .prop_map(|(segs, under)| {
            let mut p = String::from("/");
            p.push_str(&segs.join("/"));
            if under && !segs.is_empty() {
                p.push('/');
            }
            p
        })
}

/// A rule's fields as a person writes them, always canonical.
fn rule_fields() -> impl Strategy<Value = String> {
    (
        1u8..=254,
        host(),
        prop::option::of(1u16..=65535),
        path(),
        prop::option::of((name(), "x-[a-z]{1,10}", 1u32..=10_000)),
        prop::sample::subsequence(vec!["DELETE", "GET", "POST", "PUT"], 1..=4),
    )
        .prop_map(|(d, host, port, path, secret, methods)| {
            let port = port
                .filter(|p| *p != 443)
                .map(|p| format!(":{p}"))
                .unwrap_or_default();
            let mut s = format!("from=169.254.1.{d} to=https://{host}{port}{path}");
            if let Some((n, h, cap)) = secret {
                s.push_str(&format!(
                    " methods={} secret={n} header={h} cap={cap}",
                    methods.join(",")
                ));
            }
            s
        })
}

/// A rule's fields of any version (decisions 0075 and 0078): a device or an app, a secret, a
/// lease in its place or neither, and a wait and a body bound or not, each never at its default;
/// with the version its text must be written in.
fn rule_fields_any() -> impl Strategy<Value = (String, u8)> {
    (
        rule_fields(),
        prop::option::of("[a-z0-9]([a-z0-9-]{0,20}[a-z0-9])?"),
        prop::option::of((1u32..=600).prop_filter("not the default", |w| *w != 30)),
        prop::option::of((1u32..=1024).prop_filter("not the default", |b| *b != 64)),
        any::<bool>(),
    )
        .prop_map(|(fields, app, wait, body, lease)| {
            let mut s = match &app {
                Some(name) => {
                    let (_, rest) = fields.split_once(' ').unwrap();
                    format!("from=app:{name} {rest}")
                }
                None => fields,
            };
            let lease = lease && s.contains(" secret=");
            if lease {
                s = s.replacen(" secret=", " lease=", 1);
            }
            if let Some(w) = wait {
                s.push_str(&format!(" wait={w}"));
            }
            if let Some(b) = body {
                s.push_str(&format!(" body={b}"));
            }
            let version = if lease {
                3
            } else if app.is_some() || wait.is_some() || body.is_some() {
                2
            } else {
                1
            };
            (s, version)
        })
}

fn asked<'a>(rule: &'a Rule, method: &'a str, path: &'a str) -> Asked<'a> {
    Asked {
        requester: rule.requester(),
        method,
        scheme: rule.scheme(),
        host: rule.host(),
        port: rule.port(),
        path_and_query: path,
    }
}

proptest! {
    /// Every rule written canonically decodes, and encodes to the same text.
    #[test]
    fn a_rule_round_trips(fields in rule_fields()) {
        let rule = Rule::from_fields(&fields).unwrap();
        let text = rule.encode();
        prop_assert_eq!(&text, &format!("out-rule 1 {fields}"));
        prop_assert_eq!(Rule::decode(&text).unwrap(), rule);
    }

    /// One text per rule: the same rule written otherwise is refused.
    #[test]
    fn one_text_per_rule(fields in rule_fields()) {
        let text = format!("out-rule 1 {fields}");
        let others = [
            text.replacen("to=https://", "to=HTTPS://", 1),
            text.replacen(" to=", "  to=", 1),
            text.replacen("to=https://", "to=https://X", 1),
            format!("{text} "),
            text.replacen("from=169.254.1.", "from=169.254.01.", 1),
            // The fields in another order.
            {
                let mut words: Vec<&str> = text.split(' ').collect();
                words.swap(2, 3);
                words.join(" ")
            },
        ];
        for other in others {
            prop_assert!(Rule::decode(&other).is_err(), "{other}");
        }
    }

    /// A rule of any version round trips, written in the lowest version that can say it; the
    /// same fields under another version are refused, so each rule has one text. A rule with a
    /// lease is the same rule with its secret, but for the one field.
    #[test]
    fn one_text_across_the_versions((fields, version) in rule_fields_any()) {
        let rule = Rule::from_fields(&fields).unwrap();
        let text = rule.encode();
        prop_assert_eq!(&text, &format!("out-rule {version} {fields}"));
        prop_assert_eq!(rule.version(), version);
        prop_assert_eq!(Rule::decode(&text).unwrap(), rule.clone());
        for other in (1..=3u8).filter(|v| *v != version) {
            let other = format!("out-rule {other} {fields}");
            let refused = Rule::decode(&other).unwrap_err();
            prop_assert_eq!(refused.field, "version", "{}", other);
        }
        if let Some(lease) = rule.lease() {
            let secret = Rule::from_fields(&fields.replacen(" lease=", " secret=", 1)).unwrap();
            prop_assert_eq!(secret.secret().map(|s| (s.name(), s.header())),
                Some((lease.name(), lease.header())));
            prop_assert_eq!(secret.filled(), rule.filled());
            prop_assert!(secret.matches(&asked(&secret, "GET", "/")) == rule.matches(&asked(&rule, "GET", "/")));
        }
    }

    /// A lease's text round trips; only that text decodes: a byte more, a byte less, a key twice,
    /// a space in a value or another first line are refused.
    #[test]
    fn a_leases_text_round_trips(
        kind in name(),
        settings in prop::collection::btree_map(name(), "[!-~]{1,64}", 0..8),
        junk in any::<u8>(),
    ) {
        let pairs: Vec<(&str, &str)> =
            settings.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let text = LeaseText::new(&kind, &pairs).unwrap();
        let bytes = text.encode();
        prop_assert_eq!(LeaseText::decode(&bytes).unwrap(), text);
        let mut more = bytes.clone();
        more.push(junk);
        prop_assert!(LeaseText::decode(&more).is_err());
        prop_assert!(LeaseText::decode(&bytes[..bytes.len() - 1]).is_err());
        prop_assert!(LeaseText::decode(&bytes[1..]).is_err());
        prop_assert!(LeaseText::decode(&[&b"bramble-lease 2"[..], &bytes[15..]].concat()).is_err());
        if let Some((k, v)) = pairs.first() {
            let twice = [bytes.as_slice(), format!("{k}={v}\n").as_bytes()].concat();
            prop_assert_eq!(LeaseText::decode(&twice), Err(LeaseTextError::Twice));
            let spaced = [bytes.as_slice(), &b"zz=a b\n"[..]].concat();
            prop_assert_eq!(LeaseText::decode(&spaced), Err(LeaseTextError::BadSetting));
        }
    }

    /// Any bytes at all: a lease's text decodes or is refused, never a panic; what decodes is
    /// canonical.
    #[test]
    fn any_bytes_as_a_leases_text(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        let mut with_head = b"bramble-lease 1 k\n".to_vec();
        with_head.extend_from_slice(&bytes);
        for b in [bytes, with_head] {
            if let Ok(text) = LeaseText::decode(&b) {
                prop_assert_eq!(text.encode(), b);
            }
        }
    }

    /// A rule's wait and body bound are what it says, or the defaults.
    #[test]
    fn a_rules_wait_and_body((fields, _) in rule_fields_any()) {
        let rule = Rule::from_fields(&fields).unwrap();
        let said = |key: &str| {
            fields
                .split(' ')
                .find_map(|w| w.strip_prefix(key))
                .map(|v| v.parse::<u64>().unwrap())
        };
        prop_assert_eq!(rule.wait_ms(), said("wait=").unwrap_or(30) * 1_000);
        prop_assert_eq!(u64::from(rule.body_bytes()), said("body=").unwrap_or(64) * 1_024);
        prop_assert!(rule.wait_ms() <= 600_000 && rule.body_bytes() <= 1024 * 1024);
    }

    /// A rule matches only a requester of its own kind and value: an app's rule never a device,
    /// a device's never an app.
    #[test]
    fn a_requester_of_another_kind_never_matches(
        (fields, _) in rule_fields_any(),
        app in "[a-z][a-z0-9]{0,10}",
        d in 1u8..=254,
    ) {
        let rule = Rule::from_fields(&fields).unwrap();
        let path = match rule.path() {
            bramble_out_rules::PathRule::Exact(p) | bramble_out_rules::PathRule::Under(p) => p.clone(),
        };
        let method = rule.methods().first().map_or("GET", String::as_str);
        let own = asked(&rule, method, &path);
        prop_assert!(rule.matches(&own));
        let device = Requester::Device(format!("169.254.1.{d}").parse().unwrap());
        let an_app = Requester::App(AppName::new(&app).unwrap());
        for other in [device, an_app] {
            let moved = Asked { requester: other, ..own };
            prop_assert_eq!(rule.matches(&moved), other == rule.requester());
        }
    }

    /// The wait the node tells its edge reads back; nothing past the longest wait does.
    #[test]
    fn a_wait_field_round_trips(ms in 1u64..=600_000, past in 600_001u64..u64::MAX) {
        prop_assert_eq!(asked_wait(ask_wait(ms).as_bytes()), Some(ms));
        prop_assert_eq!(asked_wait(ask_wait(past).as_bytes()), None);
        prop_assert_eq!(asked_wait(format!("0{ms}").as_bytes()), None);
    }

    /// What a rule lets through is its own requester, scheme, host and port, a method it names,
    /// and a safe path that is its own or under it.
    #[test]
    fn a_match_is_the_rules_own(
        fields in rule_fields(),
        method in prop::sample::select(vec!["GET", "POST", "PUT", "DELETE", "TRACE"]),
        tail in "[a-z/.%]{0,6}",
        other_host in host(),
        other_port in any::<u16>(),
    ) {
        let rule = Rule::from_fields(&fields).unwrap();
        let base = match rule.path() {
            bramble_out_rules::PathRule::Exact(p) | bramble_out_rules::PathRule::Under(p) => p.clone(),
        };
        let path = format!("{base}{tail}");
        let a = asked(&rule, method, &path);
        if rule.matches(&a) {
            prop_assert!(safe_path(&path));
            prop_assert!(rule.methods().is_empty() || rule.methods().iter().any(|m| m == method));
            let moved = Asked { host: &other_host, ..a };
            prop_assert_eq!(rule.matches(&moved), other_host == rule.host());
            let moved = Asked { port: other_port, ..a };
            prop_assert_eq!(rule.matches(&moved), other_port == rule.port());
            let moved = Asked { scheme: Scheme::Http, ..a };
            prop_assert!(!rule.matches(&moved));
            let moved = Asked { requester: Requester::Device("169.254.9.9".parse().unwrap()), ..a };
            prop_assert_eq!(rule.matches(&moved), rule.requester() == moved.requester);
        }
        if !safe_path(&path) {
            prop_assert!(!rule.matches(&a));
        }
    }

    /// A path with a dot segment, an empty segment before its end, a `%` or a `\` is never safe.
    #[test]
    fn a_path_that_could_be_read_otherwise_is_not_safe(
        segs in prop::collection::vec("[a-z0-9_-]{1,6}", 0..4),
        at in 0usize..5,
        bad in prop::sample::select(vec![".", "..", "", "%2e%2e", "a%2fb", "a\\b"]),
    ) {
        let mut segs = segs;
        let at = at.min(segs.len());
        segs.insert(at, bad.to_owned());
        segs.push("end".to_owned());
        let path = format!("/{}", segs.join("/"));
        prop_assert!(!safe_path(&path), "{path}");
    }

    /// Never more than `cap` let through in any hour, and a refusal says when one more may go.
    #[test]
    fn a_cap_holds_in_every_hour(
        cap in 1u32..=20,
        gaps in prop::collection::vec(0u64..=900_000, 1..200),
    ) {
        let mut count = Count::default();
        let mut now = 0u64;
        let mut through: Vec<u64> = Vec::new();
        for gap in gaps {
            now += gap;
            match count.take(cap, now) {
                Ok(()) => through.push(now),
                Err(wait) => {
                    prop_assert!((1..=HOUR_MS).contains(&wait));
                    let mut later = count.clone();
                    prop_assert!(later.take(cap, now + wait).is_ok());
                }
            }
        }
        for (i, t) in through.iter().enumerate() {
            let within = through[i..].iter().filter(|u| **u < t + HOUR_MS).count();
            prop_assert!(within <= cap as usize);
        }
    }

    /// No field named `bramble-*` goes on, under any rule; under a secret's, no credential.
    #[test]
    fn our_fields_never_go_on(
        field in "(bramble-|Bramble-|BRAMBLE-)[a-z]{0,8}",
        n in name(),
    ) {
        let secret = SecretUse::new(&n, "x-api-key").unwrap();
        prop_assert!(!keep_field(&field, None));
        prop_assert!(!keep_field(&field, Some(secret.header())));
        for credential in ["Authorization", "cookie", "X-API-KEY", "api-key"] {
            prop_assert!(!keep_field(credential, Some(secret.header())));
            prop_assert!(keep_field(credential, None));
        }
    }

    /// A value's text round trips; only that text decodes; the tool takes one line break off.
    #[test]
    fn a_secrets_text_round_trips(value in "[!-~][ -~]{14,200}[!-~]", junk in any::<u8>()) {
        let text = encode_secret(value.as_bytes()).unwrap();
        prop_assert_eq!(decode_secret(&text).unwrap(), value.as_bytes());
        let mut more = text.clone();
        more.push(junk);
        prop_assert!(decode_secret(&more).is_err());
        prop_assert!(decode_secret(&text[1..]).is_err());
        prop_assert_eq!(value_from_input(value.as_bytes()).unwrap(), value.as_bytes());
        let lf = format!("{value}\n");
        let crlf = format!("{value}\r\n");
        prop_assert_eq!(value_from_input(lf.as_bytes()).unwrap(), value.as_bytes());
        prop_assert_eq!(value_from_input(crlf.as_bytes()).unwrap(), value.as_bytes());
        let doubled = format!("{value}\n\n");
        prop_assert!(value_from_input(doubled.as_bytes()).is_err());
    }

    /// An answer that holds the value anywhere is found to.
    #[test]
    fn an_echo_is_found(
        value in "[!-~]{16,40}",
        before in prop::collection::vec(any::<u8>(), 0..64),
        after in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut answer = before.clone();
        answer.extend_from_slice(value.as_bytes());
        answer.extend_from_slice(&after);
        prop_assert!(carries(&answer, value.as_bytes()));
    }

    /// A tunnel rule (decision 0091) round trips in `out-rule 4` alone; it opens a tunnel for its
    /// own device, host and port and no other, and lets no request through; the edge's field
    /// names its host and port and reads back.
    #[test]
    fn a_tunnel_is_its_rules_own(
        d in 1u8..=254,
        host in host(),
        port in 1u16..=65535,
        cap in 1u32..=10_000,
        other_host in host(),
        other_port in any::<u16>(),
        method in prop::sample::select(vec!["GET", "POST", "CONNECT"]),
    ) {
        let fields = format!("from=169.254.1.{d} to=tunnel://{host}:{port} cap={cap}");
        let rule = Rule::from_fields(&fields).unwrap();
        let text = rule.encode();
        prop_assert_eq!(&text, &format!("out-rule 4 {fields}"));
        prop_assert_eq!(rule.version(), 4);
        prop_assert_eq!(Rule::decode(&text).unwrap(), rule.clone());
        for other in 1..=3u8 {
            let refused = Rule::decode(&format!("out-rule {other} {fields}")).unwrap_err();
            prop_assert_eq!(refused.field, "version");
        }
        let own = rule.requester();
        prop_assert!(rule.tunnels(own, &host, port));
        prop_assert_eq!(rule.tunnels(own, &other_host, port), other_host == host);
        prop_assert_eq!(rule.tunnels(own, &host, other_port), other_port == port);
        let device = Requester::Device("169.254.9.9".parse().unwrap());
        prop_assert_eq!(rule.tunnels(device, &host, port), device == own);
        for scheme in [Scheme::Http, Scheme::Https, Scheme::Tunnel] {
            let a = Asked { requester: own, method, scheme, host: &host, port, path_and_query: "/" };
            prop_assert!(!rule.matches(&a));
        }
        let field = ask_tunnel(&rule).unwrap();
        prop_assert_eq!(&field, &format!("{host}:{port}"));
        prop_assert_eq!(asked_tunnel(field.as_bytes()), Some((host.clone(), port)));
        prop_assert_eq!(asked_tunnel(format!("{host}:0{port}").as_bytes()), None);
        prop_assert_eq!(asked_tunnel(format!("{host}:{port}/").as_bytes()), None);
    }
}
