//! Golden vectors: out rules' texts, those refused and the field named, a secret's text
//! (decision 0074) and a lease's text (decision 0078). Any drift in the encodings fails these,
//! natively and as 32-bit wasm. The files are written by hand; a change to them is a change of the
//! encodings.

use bramble_out_rules::{LeaseText, Rule, decode_secret, encode_secret};

const RULES: &str = include_str!("vectors/rules.txt");
const SECRET: &str = include_str!("vectors/secret.txt");
const LEASE: &str = include_str!("vectors/lease.txt");

fn unhex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn rules() {
    let (mut ok, mut no) = (0, 0);
    for line in RULES
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        if let Some(text) = line.strip_prefix("ok ") {
            let rule = Rule::decode(text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(rule.encode(), text);
            ok += 1;
        } else if let Some(rest) = line.strip_prefix("no ") {
            let (field, text) = rest.split_once(' ').unwrap();
            let refused = Rule::decode(text).expect_err(text);
            assert_eq!(refused.field, field, "{text}: {refused}");
            no += 1;
        } else {
            panic!("a vector line: {line}");
        }
    }
    assert!(ok >= 19 && no >= 75, "{ok} {no}");
}

#[test]
fn a_secrets_text() {
    let mut lines = SECRET.lines().filter(|l| !l.starts_with('#'));
    let value = lines.next().unwrap().strip_prefix("value ").unwrap();
    let text = unhex(lines.next().unwrap().strip_prefix("text ").unwrap());
    assert_eq!(encode_secret(value.as_bytes()).unwrap(), text);
    assert_eq!(decode_secret(&text).unwrap(), value.as_bytes());
    let mut refused = 0;
    for line in lines {
        let (hex, words) = line.strip_prefix("no ").unwrap().split_once(' ').unwrap();
        let why = decode_secret(&unhex(hex)).expect_err(hex).to_string();
        assert!(why.starts_with(words), "{why} / {words}");
        refused += 1;
    }
    assert_eq!(refused, 5);
}

#[test]
fn a_leases_text() {
    let mut lines = LEASE.lines().filter(|l| !l.starts_with('#'));
    let kind = lines.next().unwrap().strip_prefix("kind ").unwrap();
    let mut settings = Vec::new();
    let text = loop {
        let line = lines.next().unwrap();
        if let Some(s) = line.strip_prefix("setting ") {
            settings.push(s.split_once(' ').unwrap());
        } else {
            break unhex(line.strip_prefix("text ").unwrap());
        }
    };
    let made = LeaseText::new(kind, &settings).unwrap();
    assert_eq!(made.encode(), text);
    assert_eq!(LeaseText::decode(&text).unwrap(), made);
    let mut refused = 0;
    for line in lines {
        let (hex, words) = line.strip_prefix("no ").unwrap().split_once(' ').unwrap();
        let why = LeaseText::decode(&unhex(hex)).expect_err(hex).to_string();
        assert!(why.starts_with(words), "{why} / {words}");
        refused += 1;
    }
    assert_eq!(refused, 9);
}
