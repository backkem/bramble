//! Golden vectors: the canonical encoding of one template and its id, and the placement order
//! of five boxes for one app. Each is also checked against a hand encoder written from
//! `docs/protocol.md` ("Apps"). Any drift in the encoding or in placement fails these tests,
//! natively and as 32-bit wasm.
//!
//! To change the vectors on purpose (a new encoding version, say), regenerate them and review
//! the diff:
//!
//! ```sh
//! BRAMBLE_REGENERATE_VECTORS=1 cargo test -p bramble-apps --test vectors
//! ```

mod common;

use bramble_apps::{Deployment, ImageRef};
use common::{id, ranked};
use sha2::{Digest as _, Sha256};

const TEMPLATE: &str = include_str!("vectors/template.hex");
const TEMPLATE_ID: &str = include_str!("vectors/template-id.hex");
const PLACEMENT: &str = include_str!("vectors/placement.txt");
const IMAGE: &str = include_str!("vectors/image.txt");

/// A Deployment with every field of the subset that the template covers.
const DEPLOYMENT: &str = r#"{
  "apiVersion": "apps/v1",
  "kind": "Deployment",
  "metadata": {"name": "web", "namespace": "default", "labels": {"tier": "web"}},
  "spec": {
    "replicas": 2,
    "selector": {"matchLabels": {"app": "web"}},
    "template": {
      "metadata": {"labels": {"app": "web", "tier": "web"}},
      "spec": {
        "containers": [{
          "name": "web",
          "image": "pages:1",
          "args": ["--root", "/srv"],
          "env": [{"name": "MODE", "value": "eco"}, {"name": "EMPTY"}],
          "ports": [{"containerPort": 8080, "name": "http"}, {"containerPort": 5353, "protocol": "UDP"}]
        }]
      }
    }
  }
}"#;

fn to_hex(bytes: &[u8]) -> String {
    let digits: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let mut out = String::new();
    for line in digits.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(line).unwrap());
        out.push('\n');
    }
    out
}

fn check(name: &str, want: &str, got: &str) {
    if std::env::var("BRAMBLE_REGENERATE_VECTORS").is_ok() {
        let path = format!("{}/tests/vectors/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::write(path, got).unwrap();
    } else {
        assert_eq!(got, want, "{name} drifted");
    }
}

/// The template's encoding, by hand from the document.
fn by_hand() -> Vec<u8> {
    fn s(out: &mut Vec<u8>, x: &str) {
        out.extend_from_slice(&(x.len() as u16).to_be_bytes());
        out.extend_from_slice(x.as_bytes());
    }
    let mut out = vec![1u8];
    s(&mut out, "web");
    s(&mut out, "pages:1");
    out.extend_from_slice(&2u16.to_be_bytes());
    s(&mut out, "--root");
    s(&mut out, "/srv");
    out.extend_from_slice(&2u16.to_be_bytes());
    s(&mut out, "MODE");
    s(&mut out, "eco");
    s(&mut out, "EMPTY");
    s(&mut out, "");
    out.extend_from_slice(&2u16.to_be_bytes());
    out.extend_from_slice(&8080u16.to_be_bytes());
    out.push(1);
    out.push(1);
    s(&mut out, "http");
    out.extend_from_slice(&5353u16.to_be_bytes());
    out.push(2);
    out.push(0);
    out
}

#[test]
fn a_template_matches_its_vector_and_the_document() {
    let d = Deployment::parse(DEPLOYMENT.as_bytes()).unwrap();
    let encoding = d.template().encode();
    assert_eq!(encoding, by_hand());
    let id: [u8; 32] = Sha256::new()
        .chain_update(b"bramble-apps template\0")
        .chain_update(&encoding)
        .finalize()
        .into();
    assert_eq!(*d.template().id().as_bytes(), id);
    check("template.hex", TEMPLATE, &to_hex(&encoding));
    check("template-id.hex", TEMPLATE_ID, &to_hex(&id));
}

#[test]
fn placement_matches_its_vector() {
    let ids: Vec<_> = (1..=5u8).map(id).collect();
    let order: Vec<String> = ranked("web", &ids.iter().copied().collect())
        .iter()
        .map(|n| (ids.iter().position(|x| x == n).unwrap() + 1).to_string())
        .collect();
    let got = format!(
        "# Boxes with secret keys 32 bytes 0x01 to 0x05, ranked for the app \"web\".\n{}\n",
        order.join(" ")
    );
    check("placement.txt", PLACEMENT, &got);
}

/// An image by its hash (decision 0070): the reference of three bytes and its one object key
/// (decision 0072).
#[test]
fn an_image_matches_its_vector_and_the_document() {
    let image = ImageRef::of(b"abc");
    let got = format!(
        "# The image reference of the bytes \"abc\" and its object key in the store\n\
         # (decisions 0070 and 0072).\n{}\n{}",
        image,
        String::from_utf8(image.key()).unwrap(),
    );
    check("image.txt", IMAGE, &got);
}
