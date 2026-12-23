//! The bytes of a box's federation: RFC 6979's known answers, RFC 7515's key, the checked-in
//! assertion, JWK, lease text and token request, and the texts refused. Each runs natively and as
//! wasm (decision 0078).

use bramble_federation::{
    Claims, Federation, Key, KeyError, Settings, SettingsError, TOKEN_URL, jwks, read_answer,
};
use bramble_out_rules::LeaseText;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn key32(s: &str) -> [u8; 32] {
    hex(s).try_into().unwrap()
}

/// Base64url, unpadded: the test's own, not the crate's.
fn b64(bytes: &[u8]) -> String {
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

/// RFC 6979, appendix A.2.5: the P-256 key, and the signatures with SHA-256 of "sample" and
/// "test". The same signing call [`Key::assertion`] makes gives exactly these.
#[test]
fn rfc6979_known_answers() {
    let d = key32("C9AFA9D845BA75166B5C215767B1D6934E50C3DB36E89B127B8A622B120F6721");
    let signing = SigningKey::from_slice(&d).unwrap();
    let cases = [
        (
            "sample",
            "EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716",
            "F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8",
        ),
        (
            "test",
            "F1ABB023518351CD71D881567B1EA663ED3EFCF6C5132B354F28D3B0B7D38367",
            "019F4113742A2B14BD25926B49C649155F267E60D3814B4C0CC84250E46F0083",
        ),
    ];
    for (message, r, s) in cases {
        let signature: Signature = signing.sign(message.as_bytes());
        let mut want = hex(r);
        want.extend(hex(s));
        assert_eq!(signature.to_bytes().to_vec(), want, "{message}");
    }
    // And its public key, as the JWK writes it.
    let jwk = Key::from_bytes(&d).unwrap().jwk();
    let x = b64(&hex(
        "60FED4BA255A9D31C961EB74C6356D68C049B8923B61FA6CE669622E60F29FB6",
    ));
    let y = b64(&hex(
        "7903FE1008B8BC99A41AE9E95628BC64F2F1B20C2D7E9F5177A3C294D4462299",
    ));
    assert!(jwk.contains(&format!(r#""x":"{x}","y":"{y}""#)), "{jwk}");
}

/// RFC 7515, appendix A.3: the ES256 example's private key gives the example's public key.
#[test]
fn rfc7515_example_key() {
    let d = hex("8e9b109e719098bf980487df1f5d77e9cb29606ebed2263b5f57c213df84f4b2");
    assert_eq!(b64(&d), "jpsQnnGQmL-YBIffH1136cspYG6-0iY7X1fCE9-E9LI");
    let key = Key::from_bytes(&d.try_into().unwrap()).unwrap();
    let jwk = key.jwk();
    assert!(
        jwk.contains(r#""x":"f83OJ3D2xF1Bg8vub9tLe1gHMzV76e8Tus9uPHvRVEU""#),
        "{jwk}"
    );
    assert!(
        jwk.contains(r#""y":"x_FEzRu9m36HLN_tue659LNpXW6pCyStikYjKIWI5a0""#),
        "{jwk}"
    );
}

/// A made-up key, claims and `jti`: the same bytes natively and as wasm.
const VECTOR_KEY: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const VECTOR_JWK: &str = include_str!("vectors/jwk.json");
const VECTOR_JWT: &str = include_str!("vectors/assertion.txt");
const VECTOR_LEASE: &str = include_str!("vectors/lease.txt");
const VECTOR_REQUEST: &str = include_str!("vectors/token-request.json");

fn vector_claims() -> Claims<'static> {
    Claims {
        iss: "https://bramble.invalid/owner/0123456789abcdef",
        sub: "bramble-box:00112233445566778899aabbccddeeff",
        aud: "https://api.anthropic.com",
        iat: 1_797_000_000,
        exp: 1_797_000_600,
        jti: [7; 16],
    }
}

fn vector_settings() -> Settings {
    Settings {
        token_url: TOKEN_URL.into(),
        issuer: "https://bramble.invalid/owner/0123456789abcdef".into(),
        subject: "bramble-box:00112233445566778899aabbccddeeff".into(),
        organization: Some("00000000-0000-4000-8000-000000000000".into()),
        rule: Some("fdrl_01MadeUp".into()),
        account: Some("svac_01MadeUp".into()),
        workspace: None,
    }
}

#[test]
fn the_assertion() {
    let key = Key::from_bytes(&key32(VECTOR_KEY)).unwrap();
    let jwt = key.assertion(&vector_claims()).unwrap();
    assert_eq!(key.jwk(), VECTOR_JWK.trim_end());
    assert_eq!(jwt, VECTOR_JWT.trim_end());
    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(
        parts[0],
        b64(format!(r#"{{"alg":"ES256","kid":"{}","typ":"JWT"}}"#, key.kid()).as_bytes())
    );
    assert_eq!(
        parts[1],
        b64(br#"{"iss":"https://bramble.invalid/owner/0123456789abcdef","sub":"bramble-box:00112233445566778899aabbccddeeff","aud":"https://api.anthropic.com","iat":1797000000,"exp":1797000600,"jti":"BwcHBwcHBwcHBwcHBwcHBw"}"#)
    );
    // The issuer's keys: the JWKs in the order given.
    let other = Key::from_bytes(&[0x22; 32]).unwrap();
    assert_eq!(
        jwks(&[&key, &other]),
        format!("[{},{}]", key.jwk(), other.jwk())
    );
    assert_eq!(jwks(&[]), "[]");
}

/// The lease's text of the vector's settings and key, byte for byte; read back to the same.
#[test]
fn the_lease_text() {
    let key = Key::from_bytes(&key32(VECTOR_KEY)).unwrap();
    let text = vector_settings().lease_text(&key).unwrap();
    assert_eq!(String::from_utf8(text.encode()).unwrap(), VECTOR_LEASE);
    let (settings, back) =
        Settings::from_text(&LeaseText::decode(VECTOR_LEASE.as_bytes()).unwrap()).unwrap();
    assert_eq!(settings, vector_settings());
    assert_eq!(back.to_bytes(), key.to_bytes());
    // The machine is made from it, for the provider's host.
    let made = Federation::from_text(&text).unwrap();
    assert!(!format!("{made:?}").contains("ERERERER"), "{made:?}");
}

#[test]
fn the_token_request() {
    let body = vector_settings().token_request(VECTOR_JWT.trim_end());
    assert_eq!(body, VECTOR_REQUEST.trim_end());
}

/// Texts that are not a federation lease's, each refused naming why.
#[test]
fn texts_refused() {
    let key = format!("key={}", b64(&key32(VECTOR_KEY)));
    let issuer = "issuer=https://bramble.invalid/owner/x";
    let subject = "subject=bramble-box:x";
    let cases: [(&str, Vec<String>, SettingsError); 10] = [
        (
            "made-up",
            vec![issuer.into(), subject.into(), key.clone()],
            SettingsError::NotFederation,
        ),
        (
            "federation",
            vec![subject.into(), issuer.into(), key.clone()],
            SettingsError::NotCanonical,
        ),
        (
            "federation",
            vec![
                issuer.into(),
                subject.into(),
                "colour=green".into(),
                key.clone(),
            ],
            SettingsError::NotCanonical,
        ),
        (
            "federation",
            vec![
                issuer.into(),
                subject.into(),
                format!("token-url={TOKEN_URL}"),
                key.clone(),
            ],
            SettingsError::NotCanonical,
        ),
        (
            "federation",
            vec![subject.into(), key.clone()],
            SettingsError::Missing("issuer"),
        ),
        (
            "federation",
            vec![issuer.into(), subject.into()],
            SettingsError::Missing("key"),
        ),
        (
            "federation",
            vec![
                "issuer=http://bramble.invalid/x".into(),
                subject.into(),
                key.clone(),
            ],
            SettingsError::Field("issuer"),
        ),
        (
            "federation",
            vec![
                issuer.into(),
                subject.into(),
                "rule=rule-1".into(),
                key.clone(),
            ],
            SettingsError::Field("rule"),
        ),
        (
            "federation",
            vec![
                issuer.into(),
                subject.into(),
                format!("key={}", b64(&[0; 32])),
            ],
            SettingsError::Field("key"),
        ),
        (
            "federation",
            vec![
                issuer.into(),
                subject.into(),
                format!("key={}", b64(&[1; 31])),
            ],
            SettingsError::Field("key"),
        ),
    ];
    for (kind, lines, why) in cases {
        let settings: Vec<(&str, &str)> =
            lines.iter().map(|l| l.split_once('=').unwrap()).collect();
        let text = LeaseText::new(kind, &settings).unwrap();
        assert_eq!(Settings::from_text(&text).unwrap_err(), why, "{lines:?}");
    }
    // A text without the organization and the rule is kept, and makes no machine.
    let settings = [
        ("issuer", &issuer[7..]),
        ("subject", &subject[8..]),
        ("key", &key[4..]),
    ];
    let text = LeaseText::new("federation", &settings).unwrap();
    assert!(Settings::from_text(&text).is_ok());
    let refused = Federation::from_text(&text).unwrap_err();
    assert_eq!(refused, SettingsError::Missing("organization"));
    assert_eq!(refused.to_string(), "organization is not set");
}

#[test]
fn keys_and_claims_refused() {
    assert_eq!(Key::from_bytes(&[0; 32]).unwrap_err(), KeyError::NotAScalar);
    assert_eq!(
        Key::from_bytes(&[0xff; 32]).unwrap_err(),
        KeyError::NotAScalar
    );
    let key = Key::from_bytes(&key32(VECTOR_KEY)).unwrap();
    let mut claims = vector_claims();
    claims.sub = "a \"quoted\" box";
    assert_eq!(key.assertion(&claims).unwrap_err(), KeyError::Claim("sub"));
    let mut claims = vector_claims();
    claims.exp = claims.iat;
    assert_eq!(key.assertion(&claims).unwrap_err(), KeyError::Times);
    assert!(!format!("{key:?}").contains(&VECTOR_KEY[..16]));
}

#[test]
fn answers_read() {
    let token = br#"{"access_token":"sk-ant-oat01-made-up-0001","token_type":"Bearer","expires_in":600,"scope":"workspace:inference"}"#;
    let t = read_answer(200, token).unwrap();
    assert_eq!(
        (t.expires_in, t.scope.as_deref()),
        (600, Some("workspace:inference"))
    );
    assert!(!format!("{t:?}").contains("made-up"));
    for not_a_token in [
        &br#"{"access_token":"short","token_type":"Bearer","expires_in":60}"#[..],
        br#"{"access_token":"sk-ant-oat01-made-up-0001","token_type":"mac","expires_in":60}"#,
        br#"{"access_token":"sk-ant-oat01-made-up-0001","token_type":"Bearer","expires_in":-1}"#,
        br#"{"access_token":"sk-ant-oat01-made up-0001","token_type":"Bearer","expires_in":60}"#,
        br#"{"access_token":"sk-ant-oat01-made-up-0001","token_type":"Bearer"}"#,
        b"not json",
    ] {
        assert!(read_answer(200, not_a_token).is_err());
    }
    let denied = br#"{"type":"error","error":{"type":"authentication_error","message":"Authentication failed"},"request_id":"req_1"}"#;
    let refused = format!("{:?}", read_answer(401, denied).unwrap_err());
    assert!(refused.contains("authentication_error"), "{refused}");
}
