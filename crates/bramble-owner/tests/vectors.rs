//! Golden vectors: fixed inputs, and the exact texts, keys and ids they must produce. The page
//! checks its own encoder and derivations against these files, as it checks its box config
//! against `bramble-box`'s (decision 0057).
//!
//! - `secret.txt`: the owner secret `0e`×32 (the made-up key of the vectors of
//!   `bramble-membership`, a crate removed since) and its text.
//! - `derived.txt`: what that secret derives: owner key, mesh nonce, mesh id, mesh mark,
//!   signaller root, and the admission of the node of secret key `02`×32 (its node id, the
//!   access core's seed and the owner's membership grant as hex, and the admission as the
//!   `enter` line's text); then what a holder that signs elsewhere is given to sign for that
//!   admission (`to_sign`: the seed's and the grant's `ToBeSigned`) and the secret's signature
//!   of each, in hex (decision 0081, "The page").
//! - `passkey.txt`: the PRF output `50`×32, the owner secret it gives, and that secret's text.
//! - `refused.txt`: one text per line that [`decode`] refuses, after the reason it gives.
//! - `root.txt`: the signaller root of the secret `0e`×32 and its text (decision 0067), which
//!   the owner's tool writes into a box's directory.
//! - `root-refused.txt`: one text per line that [`decode_root`] refuses, after the reason.
//!
//! To change them on purpose, regenerate and review the diff:
//!
//! ```sh
//! BRAMBLE_REGENERATE_VECTORS=1 cargo test -p bramble-owner --test vectors
//! ```

use std::fmt::Write as _;

use bramble_keys::SecretKey;
use bramble_owner::{
    LOCKED_PREFIX, OwnerSecret, PREFIX, ROOT_PREFIX, RootTextError, TextError, admission,
    admission_text, decode, decode_root, encode, encode_root, from_passkey, mesh, mesh_mark,
    mesh_nonce, signaller_root, to_sign,
};

const FILES: [(&str, &str); 6] = [
    ("secret.txt", include_str!("vectors/secret.txt")),
    ("derived.txt", include_str!("vectors/derived.txt")),
    ("passkey.txt", include_str!("vectors/passkey.txt")),
    ("refused.txt", include_str!("vectors/refused.txt")),
    ("root.txt", include_str!("vectors/root.txt")),
    ("root-refused.txt", include_str!("vectors/root-refused.txt")),
];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn base32(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for &b in bytes {
        acc = (acc << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(ALPHABET[((acc >> bits) & 31) as usize]));
        }
        acc &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(char::from(ALPHABET[((acc << (5 - bits)) & 31) as usize]));
    }
    out
}

/// The refused texts, each with the reason `decode` must give.
pub fn refused() -> Vec<(TextError, String)> {
    let good = encode(&OwnerSecret::from_bytes(&[0x0e; 32]));
    let body = good.strip_prefix(PREFIX).unwrap().to_owned();
    let mut changed = body.clone().into_bytes();
    changed[10] = if changed[10] == b'A' { b'B' } else { b'A' };
    let changed = String::from_utf8(changed).unwrap();
    let mut spare = body.clone();
    spare.pop();
    spare.push('B');
    // A body of 36 bytes, version 1: canonical base32, the wrong length.
    let mut short = vec![1u8];
    short.extend_from_slice(&[0x0e; 35]);
    // Version 2, otherwise the shape of version 1.
    let mut later = vec![2u8];
    later.extend_from_slice(&[0x0e; 36]);
    vec![
        (TextError::NotASecret, "BRAMBLE-INVITE:AAAA".to_owned()),
        (
            TextError::NotASecret,
            format!("bramble-owner-secret:{body}"),
        ),
        (TextError::NotASecret, format!(" {good}")),
        (
            TextError::BadCharacters,
            format!("{PREFIX}{}", body.to_lowercase()),
        ),
        (TextError::BadCharacters, format!("{good}=")),
        (TextError::BadCharacters, format!("{good} ")),
        (TextError::BadCharacters, format!("{PREFIX}{spare}")),
        (
            TextError::BadCharacters,
            format!("{PREFIX}{} {}", &body[..30], &body[30..]),
        ),
        (TextError::BadCharacters, format!("{PREFIX}{}", &body[1..])),
        (TextError::BadCheck, format!("{PREFIX}{changed}")),
        (TextError::Length, PREFIX.to_owned()),
        (TextError::Length, format!("{PREFIX}{}", base32(&short))),
        (
            TextError::UnknownVersion,
            format!("{PREFIX}{}", base32(&later)),
        ),
        (TextError::Locked, format!("{LOCKED_PREFIX}AE")),
        (TextError::TooLong, format!("{PREFIX}{}", "A".repeat(1024))),
    ]
}

fn reason(e: TextError) -> &'static str {
    match e {
        TextError::TooLong => "too-long",
        TextError::Locked => "locked",
        TextError::NotASecret => "not-a-secret",
        TextError::BadCharacters => "bad-characters",
        TextError::UnknownVersion => "unknown-version",
        TextError::Length => "length",
        TextError::BadCheck => "bad-check",
        _ => "other",
    }
}

fn build() -> [String; 6] {
    let secret = OwnerSecret::from_bytes(&[0x0e; 32]);
    let owner = secret.owner_key();
    let node = SecretKey::from_bytes(&[0x02; 32]).node_id();
    let admitted = admission(&secret, *node.as_bytes()).unwrap();
    let records: Vec<&[u8]> = admitted.records().collect();
    let prf = [0x50; 32];
    let from = from_passkey(&prf);
    let secret_txt = format!(
        "secret {}\ntext {}\n",
        hex(&secret.to_bytes()),
        encode(&secret)
    );
    // What a holder that signs elsewhere is given to sign, and the signatures the secret makes of
    // it (decision 0081, "The page"): Ed25519, pure, of each `ToBeSigned`.
    let asked = to_sign(&owner, *node.as_bytes()).unwrap();
    let seed_signature = secret.sign_record(&asked.seed);
    let grant_signature = secret.sign_record(&asked.grant);
    let derived_txt = format!(
        "owner-key {}\nnonce {}\nmesh {}\nmark {}\nsignaller-root {}\nnode {}\nseed {}\ngrant {}\nadmission-text {}\nseed-to-sign {}\nseed-signature {}\ngrant-to-sign {}\ngrant-signature {}\n",
        owner,
        hex(&mesh_nonce(&owner)),
        hex(mesh(&secret).as_bytes()),
        mesh_mark(mesh(&secret)),
        hex(&signaller_root(&secret)),
        node,
        hex(records[0]),
        hex(records[1]),
        admission_text(&secret, *node.as_bytes()).unwrap(),
        hex(&asked.seed),
        hex(&seed_signature),
        hex(&asked.grant),
        hex(&grant_signature),
    );
    let passkey_txt = format!(
        "prf {}\nsecret {}\ntext {}\n",
        hex(&prf),
        hex(&from.to_bytes()),
        encode(&from)
    );
    let refused_txt = refused().iter().fold(String::new(), |mut s, (e, text)| {
        let _ = writeln!(s, "{} {text}", reason(*e));
        s
    });
    let root = signaller_root(&secret);
    let root_txt = format!("root {}\ntext {}\n", hex(&root), encode_root(&root));
    let root_refused_txt = root_refused()
        .iter()
        .fold(String::new(), |mut s, (e, text)| {
            let _ = writeln!(s, "{} {text}", root_reason(*e));
            s
        });
    [
        secret_txt,
        derived_txt,
        passkey_txt,
        refused_txt,
        root_txt,
        root_refused_txt,
    ]
}

/// The refused signaller root texts, each with the reason `decode_root` must give.
pub fn root_refused() -> Vec<(RootTextError, String)> {
    let root = signaller_root(&OwnerSecret::from_bytes(&[0x0e; 32]));
    let good = encode_root(&root);
    let body = good.strip_prefix(ROOT_PREFIX).unwrap().to_owned();
    let mut changed = body.clone().into_bytes();
    changed[10] = if changed[10] == b'A' { b'B' } else { b'A' };
    let changed = String::from_utf8(changed).unwrap();
    let secret = encode(&OwnerSecret::from_bytes(&[0x0e; 32]));
    let mut later = vec![2u8];
    later.extend_from_slice(&[0x0e; 36]);
    vec![
        (RootTextError::NotARoot, secret.clone()),
        (RootTextError::NotARoot, format!(" {good}")),
        (
            RootTextError::BadCharacters,
            format!("{ROOT_PREFIX}{}", body.to_lowercase()),
        ),
        (RootTextError::BadCharacters, format!("{good}=")),
        (RootTextError::BadCheck, format!("{ROOT_PREFIX}{changed}")),
        (
            RootTextError::BadCheck,
            format!("{ROOT_PREFIX}{}", &secret[PREFIX.len()..]),
        ),
        (RootTextError::Length, ROOT_PREFIX.to_owned()),
        (
            RootTextError::UnknownVersion,
            format!("{ROOT_PREFIX}{}", base32(&later)),
        ),
        (
            RootTextError::TooLong,
            format!("{ROOT_PREFIX}{}", "A".repeat(1024)),
        ),
    ]
}

fn root_reason(e: RootTextError) -> &'static str {
    match e {
        RootTextError::TooLong => "too-long",
        RootTextError::NotARoot => "not-a-root",
        RootTextError::BadCharacters => "bad-characters",
        RootTextError::UnknownVersion => "unknown-version",
        RootTextError::Length => "length",
        RootTextError::BadCheck => "bad-check",
        _ => "other",
    }
}

/// Every refused root text is refused for the reason recorded; the good one decodes back.
#[test]
fn the_root_texts_decode_as_recorded() {
    for (why, text) in root_refused() {
        assert_eq!(decode_root(&text).err(), Some(why), "{text:?}");
    }
    let root = signaller_root(&OwnerSecret::from_bytes(&[0x0e; 32]));
    let text = encode_root(&root);
    assert_eq!(text.len(), bramble_owner::ROOT_TEXT_LEN);
    assert_eq!(decode_root(&text), Ok(root));
}

#[test]
fn golden_vectors_do_not_drift() {
    let built = build();
    if std::env::var_os("BRAMBLE_REGENERATE_VECTORS").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
        std::fs::create_dir_all(&dir).unwrap();
        for ((name, _), content) in FILES.iter().zip(&built) {
            std::fs::write(dir.join(name), content).unwrap();
        }
        return;
    }
    for ((name, checked_in), content) in FILES.iter().zip(&built) {
        assert_eq!(
            checked_in.replace("\r\n", "\n"),
            *content,
            "tests/vectors/{name} has drifted; see this file's docs to regenerate on purpose"
        );
    }
}

/// Every refused text is refused for the reason recorded, and the good ones decode back.
#[test]
fn the_texts_decode_as_recorded() {
    for (why, text) in refused() {
        assert_eq!(decode(&text).err(), Some(why), "{text:?}");
    }
    let secret = OwnerSecret::from_bytes(&[0x0e; 32]);
    let text = encode(&secret);
    assert_eq!(text.len(), bramble_owner::TEXT_LEN);
    assert!(text.starts_with("BRAMBLE-OWNER-SECRET:A"), "{text}");
    assert_eq!(decode(&text).unwrap().to_bytes(), [0x0e; 32]);
}

/// The admission in `derived.txt` is two records of the mesh recorded, the seed first: what a
/// core of that mesh takes (the laws insert it).
#[test]
fn the_admission_is_of_its_mesh() {
    let secret = OwnerSecret::from_bytes(&[0x0e; 32]);
    let node = SecretKey::from_bytes(&[0x02; 32]).node_id();
    let admitted = admission(&secret, *node.as_bytes()).unwrap();
    assert_eq!(admitted.mesh(), mesh(&secret));
    let records: Vec<&[u8]> = admitted.records().collect();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0], &bramble_owner::seed(&secret).1[..]);
    let text = admission_text(&secret, *node.as_bytes()).unwrap();
    assert!(text.starts_with(bramble_owner::ADMISSION_PREFIX), "{text}");
}
