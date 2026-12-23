//! The laws of the owner secret's text and derivations (decision 0064), as property tests.

use bramble_access::hook::{Addresses, Core, Inserted, Sign};
use bramble_keys::SecretKey;
use bramble_owner::{
    MAX_RELAY, MeetLineError, OwnerAsNode, OwnerSecret, PREFIX, ROOT_PREFIX, ROOT_TEXT_LEN,
    Refused, RootTextError, TEXT_LEN, admission, admission_signed, decode, decode_join_code,
    decode_meet_line, decode_root, encode, encode_join_code, encode_meet_line, encode_root, mesh,
    mesh_mark, mesh_nonce, mesh_of, signaller_root, to_sign,
};
use proptest::prelude::*;

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

proptest! {
    /// Every secret and relay a code may name has one join code (decision 0090), of QR alphanumeric
    /// characters, and it decodes back to them; no other string decodes, and nothing panics.
    #[test]
    fn the_join_code_round_trips(
        bytes in any::<[u8; 32]>(),
        relay in "https://[a-z0-9.-]{1,16}(:[0-9]{1,5})?",
        noise in "[ -~]{0,120}",
    ) {
        let text = encode_join_code(&bytes, &[9; 32], &relay).unwrap();
        prop_assert!(text.bytes().all(|b| b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:".contains(&b)));
        let code = decode_join_code(&text).unwrap();
        prop_assert_eq!(code.secret, bytes);
        prop_assert_eq!(code.relay, relay);
        // Nothing but a code decodes, and nothing panics.
        if decode_join_code(&noise).is_ok() {
            prop_assert!(noise.starts_with("BRAMBLE-JOIN:"));
        }
    }

    /// A code of any other version is known as one, whatever follows its version byte: a body of
    /// any length, canonical or not, with any tail or none, a relay of any form or none, longer
    /// than any code of this version. Never damaged, never a wrong length or relay (decision 0090,
    /// section 1: the version byte is the lever a later format moves).
    #[test]
    fn a_code_of_another_version_is_known_as_one(
        version in any::<u8>().prop_filter("not this version", |v| *v != bramble_owner::VERSION),
        rest in proptest::collection::vec(any::<u8>(), 0..2000),
        tail in "[ -~]{0,2000}",
    ) {
        let mut body = vec![version];
        body.extend_from_slice(&rest);
        let text = format!("BRAMBLE-JOIN:{}{tail}", base32(&body));
        let refused = decode_join_code(&text).unwrap_err();
        prop_assert_eq!(refused, bramble_owner::JoinCodeError::UnknownVersion);
        prop_assert!(refused.to_string().contains("newer Bramble"));
    }

    /// The access core takes an admission as of the owner a code names exactly when its seed is
    /// that owner's: an admission of another owner's key does not fit the tag (decision 0090).
    #[test]
    fn a_code_names_its_owner_alone(
        owner in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        room in any::<[u8; 32]>(),
        node in any::<[u8; 32]>(),
    ) {
        prop_assume!(owner != other);
        let ours = OwnerSecret::from_bytes(&owner);
        let theirs = OwnerSecret::from_bytes(&other);
        let text = encode_join_code(&room, ours.owner_key().as_bytes(), "https://relay.example").unwrap();
        let code = decode_join_code(&text).unwrap();
        for (secret, fits) in [(&ours, true), (&theirs, false)] {
            let Ok(admission) = admission(secret, node) else { continue };
            let read = bramble_access::hook::Admission::from_text(&admission.text()).unwrap();
            prop_assert_eq!(read.of_tagged_owner(&code.secret, &code.tag), fits);
            prop_assert!(!read.of_tagged_owner(&[0x5a; 32], &code.tag) || room == [0x5a; 32]);
        }
    }

    /// Every secret has one text, of the one length, and it decodes back to the secret.
    #[test]
    fn the_text_round_trips(bytes in any::<[u8; 32]>()) {
        let secret = OwnerSecret::from_bytes(&bytes);
        let text = encode(&secret);
        prop_assert_eq!(text.len(), TEXT_LEN);
        prop_assert!(text.starts_with(PREFIX));
        prop_assert_eq!(decode(&text).unwrap().to_bytes(), bytes);
    }

    /// No string decodes but a canonical text: whatever decodes encodes back to itself.
    /// Nothing panics.
    #[test]
    fn only_the_canonical_text_decodes(text in ".{0,120}") {
        if let Ok(secret) = decode(&text) {
            prop_assert_eq!(encode(&secret), text);
        }
    }

    /// Strings built of the prefix and the alphabet, of any length: still only canonical texts.
    #[test]
    fn near_texts_decode_only_when_canonical(body in proptest::collection::vec(0usize..32, 0..70)) {
        let text: String = PREFIX.chars().chain(body.iter().map(|&i| char::from(ALPHABET[i]))).collect();
        if let Ok(secret) = decode(&text) {
            prop_assert_eq!(encode(&secret), text);
        }
    }

    /// One character changed, removed or added is refused: never another key.
    #[test]
    fn a_damaged_text_is_refused(
        bytes in any::<[u8; 32]>(),
        at in 0usize..60,
        to in 0usize..32,
        what in 0u8..3,
    ) {
        let text = encode(&OwnerSecret::from_bytes(&bytes));
        let mut body: Vec<u8> = text[PREFIX.len()..].bytes().collect();
        match what {
            0 => {
                prop_assume!(body[at] != ALPHABET[to]);
                body[at] = ALPHABET[to];
            }
            1 => {
                body.remove(at);
            }
            _ => body.insert(at, ALPHABET[to]),
        }
        let damaged = format!("{PREFIX}{}", String::from_utf8(body).unwrap());
        prop_assert!(decode(&damaged).is_err(), "{damaged}");
    }

    /// The admission made from a decoded text is of the secret's mesh: a core of that mesh takes
    /// its records, holds the owner key, and counts that node its one member; the same secret and
    /// node give the same text.
    #[test]
    fn an_admission_from_the_text_is_of_the_secrets_mesh(
        bytes in any::<[u8; 32]>(),
        node in any::<[u8; 32]>(),
    ) {
        let secret = OwnerSecret::from_bytes(&bytes);
        let node = SecretKey::from_bytes(&node);
        let decoded = decode(&encode(&secret)).unwrap();
        let admitted = admission(&decoded, *node.node_id().as_bytes()).unwrap();
        prop_assert_eq!(admitted.mesh(), mesh(&secret));
        let mut core = Core::new(mesh(&secret), Box::new(Node(node.clone())), Addresses::default(), 0);
        for record in admitted.records() {
            prop_assert!(matches!(core.insert(record), Ok(Inserted::New(_))));
        }
        prop_assert_eq!(core.owner_key(), Some(*secret.owner_key().as_bytes()));
        prop_assert_eq!(core.members(), vec![*node.node_id().as_bytes()]);
        prop_assert_eq!(
            admission(&secret, *node.node_id().as_bytes()).unwrap().text(),
            admitted.text()
        );
    }

    /// No admission admits the owner key as a node.
    #[test]
    fn the_owner_key_is_no_node_signed_elsewhere(bytes in any::<[u8; 32]>()) {
        let owner = OwnerSecret::from_bytes(&bytes).owner_key();
        prop_assert_eq!(to_sign(&owner, *owner.as_bytes()), Err(OwnerAsNode));
        let refused = admission_signed(&owner, *owner.as_bytes(), [0; 64], [0; 64]).unwrap_err();
        prop_assert_eq!(refused.word(), "owner-as-node");
    }

    /// The owner key is no node: no admission names it.
    #[test]
    fn the_owner_key_is_no_node(bytes in any::<[u8; 32]>()) {
        let secret = OwnerSecret::from_bytes(&bytes);
        prop_assert_eq!(
            admission(&secret, *secret.owner_key().as_bytes()).err(),
            Some(Refused::OwnerAsNode)
        );
    }

    /// Two secrets: two owner keys, two nonces, two meshes, two signaller roots.
    #[test]
    fn two_secrets_two_meshes(a in any::<[u8; 32]>(), b in any::<[u8; 32]>()) {
        prop_assume!(a != b);
        let (a, b) = (OwnerSecret::from_bytes(&a), OwnerSecret::from_bytes(&b));
        prop_assert_ne!(mesh_nonce(&a.owner_key()), mesh_nonce(&b.owner_key()));
        prop_assert_ne!(mesh(&a), mesh(&b));
        prop_assert_ne!(signaller_root(&a), signaller_root(&b));
        prop_assert_eq!(mesh_mark(mesh(&a)).len(), 8);
        let hex: String = mesh(&a).as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        prop_assert!(hex.starts_with(&mesh_mark(mesh(&a))));
    }

    /// The mesh of the owner key alone is the mesh of its secret: what a crossing box awaits.
    #[test]
    fn the_key_alone_names_the_mesh(bytes in any::<[u8; 32]>()) {
        let secret = OwnerSecret::from_bytes(&bytes);
        prop_assert_eq!(mesh_of(&secret.owner_key()), mesh(&secret));
    }

    /// Signed elsewhere, in two calls, an admission is the one the secret makes, byte for byte:
    /// what `to_sign` asks to sign, signed with the owner key, completes to `admission`'s records
    /// (decision 0081, "The page"). Asked twice, `to_sign` asks the same.
    #[test]
    fn signed_elsewhere_is_signed_here(bytes in any::<[u8; 32]>(), n in any::<[u8; 32]>()) {
        let secret = OwnerSecret::from_bytes(&bytes);
        let owner = secret.owner_key();
        let node = *SecretKey::from_bytes(&n).node_id().as_bytes();
        prop_assume!(node != *owner.as_bytes());
        let asked = to_sign(&owner, node).unwrap();
        prop_assert_eq!(&asked, &to_sign(&owner, node).unwrap());
        prop_assert_eq!(asked.mesh, mesh(&secret));
        let made = admission_signed(
            &owner,
            node,
            secret.sign_record(&asked.seed),
            secret.sign_record(&asked.grant),
        )
        .unwrap();
        prop_assert_eq!(made, admission(&secret, node).unwrap());
    }

    /// A signature with any one bit flipped, of either record, makes no admission: the core's
    /// strict verifier refuses it, in its words (`record`).
    #[test]
    fn a_flipped_bit_is_refused(bytes in any::<[u8; 32]>(), bit in 0usize..1024) {
        let secret = OwnerSecret::from_bytes(&bytes);
        let owner = secret.owner_key();
        let node = *SecretKey::from_bytes(&[0x02; 32]).node_id().as_bytes();
        prop_assume!(node != *owner.as_bytes());
        let asked = to_sign(&owner, node).unwrap();
        let mut seed = secret.sign_record(&asked.seed);
        let mut grant = secret.sign_record(&asked.grant);
        let which = if bit < 512 { &mut seed } else { &mut grant };
        which[(bit % 512) / 8] ^= 1 << (bit % 8);
        let refused = admission_signed(&owner, node, seed, grant).unwrap_err();
        prop_assert!(matches!(refused, Refused::Text(_)), "{refused:?}");
        prop_assert_eq!(refused.word(), "record");
    }

    /// Every signaller root has one text, of the one length, and it decodes back (decision 0067).
    #[test]
    fn the_root_text_round_trips(bytes in any::<[u8; 32]>()) {
        let text = encode_root(&bytes);
        prop_assert_eq!(text.len(), ROOT_TEXT_LEN);
        prop_assert!(text.starts_with(ROOT_PREFIX));
        prop_assert_eq!(decode_root(&text), Ok(bytes));
    }

    /// No string decodes as a root but a canonical root text; nothing panics.
    #[test]
    fn only_the_canonical_root_text_decodes(text in ".{0,120}") {
        if let Ok(root) = decode_root(&text) {
            prop_assert_eq!(encode_root(&root), text);
        }
    }

    /// The two texts are never taken for each other: the secret's is no root, the root's no
    /// secret, and the body of one under the other's prefix fails the check.
    #[test]
    fn a_root_text_is_never_a_secret(bytes in any::<[u8; 32]>()) {
        let secret = encode(&OwnerSecret::from_bytes(&bytes));
        let root = encode_root(&bytes);
        prop_assert_eq!(decode_root(&secret), Err(RootTextError::NotARoot));
        prop_assert!(decode(&root).is_err());
        let swapped = format!("{ROOT_PREFIX}{}", &secret[PREFIX.len()..]);
        prop_assert_eq!(decode_root(&swapped), Err(RootTextError::BadCheck));
    }

    /// Every root and relay URL a line may hold have one meeting line, and it decodes back
    /// (decision 0089).
    #[test]
    fn the_meet_line_round_trips(bytes in any::<[u8; 32]>(), host in "[a-z0-9.-]{1,40}(:[0-9]{1,5})?(/[!-~]{0,60})?") {
        let relay = format!("https://{host}");
        let line = encode_meet_line(&bytes, &relay).expect("a relay a line holds");
        prop_assert_eq!(decode_meet_line(&line), Ok((bytes, relay.as_str())));
    }

    /// No string decodes as a meeting line but the one form; nothing panics, and a reason never
    /// repeats the root.
    #[test]
    fn only_the_one_meet_line_decodes(bytes in any::<[u8; 32]>(), noise in ".{0,40}", at in 0usize..200) {
        let line = encode_meet_line(&bytes, "https://relay.example").expect("a line");
        let at = at.min(line.len());
        let mut changed = String::from(line.get(..at).unwrap_or(""));
        changed.push_str(&noise);
        changed.push_str(line.get(at..).unwrap_or(""));
        match decode_meet_line(&changed) {
            Ok((root, relay)) => prop_assert_eq!(encode_meet_line(&root, relay), Ok(changed.clone())),
            Err(e) => prop_assert!(!e.to_string().contains(&encode_root(&bytes)[23..])),
        }
    }
}

/// A node key as the core's signer.
struct Node(SecretKey);

impl Sign for Node {
    fn public(&self) -> [u8; 32] {
        *self.0.node_id().as_bytes()
    }

    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign_record(to_be_signed)
    }
}

/// What a meeting line is refused for, each in its words (decision 0089).
#[test]
fn a_meet_line_is_refused_saying_why() {
    let root = encode_root(&[7; 32]);
    let refused = |line: &str| decode_meet_line(line).err();
    assert_eq!(
        refused(&format!("enter {root}")),
        Some(MeetLineError::NotAMeetLine)
    );
    assert_eq!(
        refused(&format!("meet  {root} relay=https://r")),
        Some(MeetLineError::Root(RootTextError::NotARoot))
    );
    assert_eq!(
        refused(&format!("meet {root}")),
        Some(MeetLineError::NoRelay)
    );
    assert_eq!(
        refused(&format!("meet {root} https://r")),
        Some(MeetLineError::NoRelay)
    );
    for relay in [
        "http://r",
        "https://",
        "https://a b",
        "https://r\u{e9}",
        "ftp://r",
    ] {
        assert_eq!(
            refused(&format!("meet {root} relay={relay}")),
            Some(MeetLineError::BadRelay),
            "{relay}"
        );
    }
    let long = format!("https://{}", "r".repeat(MAX_RELAY));
    assert_eq!(
        encode_meet_line(&[7; 32], &long),
        Err(MeetLineError::BadRelay)
    );
    assert_eq!(
        encode_meet_line(&[7; 32], "https://relay.example:443"),
        Ok(format!("meet {root} relay=https://relay.example:443"))
    );
}

/// A mistyped node id (32 bytes that are no Ed25519 key) is refused in the core's words, never as
/// the owner key (`brambled admit` once said so for `abab…ab`).
#[test]
fn bytes_that_are_no_key_are_refused_in_the_cores_words() {
    let secret = OwnerSecret::from_bytes(&[7; 32]);
    let refused = admission(&secret, [0xab; 32]).err();
    assert!(matches!(refused, Some(Refused::Text(_))), "{refused:?}");
    assert_ne!(refused.map(Refused::word), Some("owner-as-node"));
}

/// RFC 4648 base32 of `bytes`, upper case, no padding: written here from the RFC.
fn base32(bytes: &[u8]) -> String {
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
