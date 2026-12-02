use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use proptest::prelude::*;
use tokio::io::duplex;
use x509_parser::prelude::{FromDer, X509Certificate};

use super::*;

fn key(seed: u8) -> LinkKey {
    LinkKey::new(SecretKey::from_bytes(&[seed; 32]))
}

/// Polls both futures until both are done, or `a` is and `b` waits for good; the pipes need no
/// runtime.
fn both<A: Future, B: Future>(a: A, b: B) -> (A::Output, Option<B::Output>) {
    let (mut a, mut b) = (pin!(a), pin!(b));
    let (mut ra, mut rb) = (None, None);
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..10_000 {
        if ra.is_none()
            && let Poll::Ready(v) = a.as_mut().poll(&mut cx)
        {
            ra = Some(v);
        }
        if rb.is_none()
            && let Poll::Ready(v) = b.as_mut().poll(&mut cx)
        {
            rb = Some(v);
        }
        if ra.is_some() && rb.is_some() {
            break;
        }
    }
    (ra.expect("a finished"), rb)
}

#[test]
fn two_ends_prove_their_ids_and_get_each_others_certificate() {
    let (a, b) = (key(1), key(2));
    let (mut x, mut y) = duplex(4096);
    let (pa, pb) = both(
        exchange(&mut x, &a, [10; 32]),
        exchange(&mut y, &b, [20; 32]),
    );
    let (pa, pb) = (pa.unwrap(), pb.unwrap().unwrap());
    assert_eq!(pa.node, b.node_id());
    assert_eq!(pb.node, a.node_id());
    assert_eq!(pa.certificate, b.certificate());
    assert_eq!(pb.certificate, a.certificate());
}

/// The certificate in karyon's shape, as karyon parses and checks it (`peer_cert.rs`): valid
/// now, the extension under OID 0.0.0.0 holding the node id and its signature over the key
/// info, the certificate signed by its own key, which is the node's.
#[test]
fn the_certificate_is_karyons_shape() {
    let k = key(7);
    let der = k.certificate();
    assert_eq!(der.len(), CERTIFICATE_LEN);
    let (rest, cert) = X509Certificate::from_der(&der).unwrap();
    assert!(rest.is_empty());
    assert!(cert.validity().is_valid());
    assert_eq!(cert.public_key().raw, key_info(&k.node_id()).as_slice());
    assert_eq!(
        cert.tbs_certificate.subject_pki.subject_public_key.as_ref(),
        k.node_id().as_bytes()
    );
    let oid = x509_parser::der_parser::oid::Oid::from(&[0u64, 0, 0, 0][..]).unwrap();
    let ext = cert.extensions().iter().find(|e| e.oid == oid).unwrap();
    assert!(!ext.critical);
    let (id, signature): (Vec<u8>, Vec<u8>) = yasna_decode(ext.value);
    assert_eq!(id, k.node_id().as_bytes());
    let public = PublicKey::from_bytes(&KeyPairType::Ed25519, &id).unwrap();
    public.verify(cert.public_key().raw, &signature).unwrap();
    public
        .verify(cert.tbs_certificate.as_ref(), cert.signature_value.as_ref())
        .unwrap();
}

/// `SEQUENCE { OCTET STRING, OCTET STRING }`, as karyon reads its extension with yasna.
fn yasna_decode(der: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let [0x30, len, rest @ ..] = der else {
        panic!("not a sequence")
    };
    assert_eq!(usize::from(*len), rest.len());
    let [0x04, a, rest @ ..] = rest else { panic!() };
    let (first, rest) = rest.split_at(usize::from(*a));
    let [0x04, b, second @ ..] = rest else {
        panic!()
    };
    assert_eq!(usize::from(*b), second.len());
    (first.to_vec(), second.to_vec())
}

/// An impostor that copies a node's hello (its id and its certificate's signatures) cannot
/// answer the fresh nonce; one that signs its own certificate wrongly is refused before.
#[test]
fn an_end_that_claims_another_nodes_id_is_refused() {
    let (honest, victim, impostor) = (key(1), key(2), key(3));
    let copied = LinkKey {
        key: impostor.key.clone(),
        ..victim.clone()
    };
    let (mut x, mut y) = duplex(4096);
    let (seen, _) = both(
        exchange(&mut x, &honest, [10; 32]),
        exchange(&mut y, &copied, [20; 32]),
    );
    assert_eq!(seen, Err(Refused::Proof));

    // Its own key, its own proof, but certificate signatures that are not its own.
    let forged = LinkKey {
        signature: [9; 64],
        ..impostor.clone()
    };
    let (mut x, mut y) = duplex(4096);
    let (seen, _) = both(
        exchange(&mut x, &honest, [10; 32]),
        exchange(&mut y, &forged, [20; 32]),
    );
    assert_eq!(seen, Err(Refused::Certificate));
}

#[test]
fn a_connection_to_itself_or_with_garbage_is_refused() {
    let a = key(1);
    let (mut x, mut y) = duplex(4096);
    let (seen, _) = both(
        exchange(&mut x, &a, [10; 32]),
        exchange(&mut y, &a, [20; 32]),
    );
    assert_eq!(seen, Err(Refused::Myself));

    let (mut x, mut y) = duplex(4096);
    let garbage = async move {
        y.write_all(&[0x47; HELLO_LEN]).await.unwrap();
        y
    };
    let (seen, _) = both(exchange(&mut x, &a, [10; 32]), garbage);
    assert_eq!(seen, Err(Refused::Malformed));

    // The other end closes before its hello is whole.
    let (mut x, y) = duplex(4096);
    drop(y);
    let (seen, _) = both(exchange(&mut x, &a, [10; 32]), async {});
    assert_eq!(seen, Err(Refused::Connection));
}

#[test]
fn a_proof_does_not_serve_another_connection_or_verifier() {
    let (a, b, c) = (key(1), key(2), key(3));
    let proof = a.key.sign_link_proof(&proof_message(
        &a.node_id(),
        &b.node_id(),
        &[20; 32],
        &[10; 32],
    ));
    let check = |verifier: &LinkKey, nonce: [u8; 32]| {
        a.node_id()
            .verify_link_proof(
                &proof_message(&a.node_id(), &verifier.node_id(), &nonce, &[10; 32]),
                &proof,
            )
            .is_ok()
    };
    assert!(check(&b, [20; 32]));
    assert!(!check(&b, [21; 32]), "a later connection's challenge");
    assert!(!check(&c, [20; 32]), "another verifier");
}

proptest! {
    #[test]
    fn hello_decoding_is_canonical_and_never_panics(
        bytes in proptest::collection::vec(any::<u8>(), HELLO_LEN..=HELLO_LEN),
        seed in any::<u8>(),
    ) {
        let bytes: [u8; HELLO_LEN] = bytes.try_into().unwrap();
        if let Some(hello) = Hello::decode(&bytes) {
            prop_assert_eq!(hello.encode(), bytes);
        }
        let k = key(seed);
        let hello = Hello {
            node: k.node_id(),
            nonce: [seed; 32],
            key_signature: k.key_signature,
            signature: k.signature,
        };
        prop_assert_eq!(Hello::decode(&hello.encode()), Some(hello));
    }
}
