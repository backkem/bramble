//! Golden vectors: AWS's own Signature Version 4 examples for S3, which an app's key must
//! match byte for byte, and the owner's signature of a fixed request, which must not drift.
//!
//! AWS's examples (the S3 API reference, "Signature Calculations for the Authorization Header",
//! examples dated 2013-05-24): access key `AKIAIOSFODNN7EXAMPLE`, secret
//! `wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY`, region `us-east-1`.
//!
//! To change the owner's vector on purpose, regenerate it and review the diff:
//!
//! ```sh
//! BRAMBLE_REGENERATE_VECTORS=1 cargo test -p bramble-access --test vectors
//! ```

use bramble_access::{AppGrant, Refusal, Request, Signer, signer};
use bramble_keys::OwnerSecret;
use bramble_sigv4::sign_as_owner;

const ID: &str = "AKIAIOSFODNN7EXAMPLE";
const SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
/// 2013-05-24T00:00:00Z, in ms.
const THEN: u64 = 1_369_353_600_000;

fn aws(
    target: &str,
    extra: &[(&'static str, &'static str)],
    signed: &str,
    sig: &str,
) -> Result<Option<Signer>, Refusal> {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={ID}/20130524/us-east-1/s3/aws4_request,SignedHeaders={signed},Signature={sig}"
    );
    let mut fields: Vec<(&str, &[u8])> = vec![
        ("host", b"examplebucket.s3.amazonaws.com"),
        ("authorization", authorization.as_bytes()),
    ];
    fields.extend(extra.iter().map(|(n, v)| (*n, v.as_bytes())));
    fields.push(("x-amz-content-sha256", EMPTY.as_bytes()));
    fields.push(("x-amz-date", b"20130524T000000Z"));
    let request = Request {
        method: "GET",
        target,
        fields: &fields,
    };
    signer(&request, THEN, None, |id| (id == ID).then_some(SECRET))
}

/// GET Object: a range read, four signed fields.
#[test]
fn awss_get_object_example() {
    assert_eq!(
        aws(
            "/test.txt",
            &[("range", "bytes=0-9")],
            "host;range;x-amz-content-sha256;x-amz-date",
            "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41",
        ),
        Ok(Some(Signer::Key(ID.to_owned())))
    );
}

/// GET Bucket (list objects): a query to sort.
#[test]
fn awss_list_objects_example() {
    assert_eq!(
        aws(
            "/?max-keys=2&prefix=J",
            &[],
            "host;x-amz-content-sha256;x-amz-date",
            "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7",
        ),
        Ok(Some(Signer::Key(ID.to_owned())))
    );
    // One digit changed is not the signature.
    assert_eq!(
        aws(
            "/?max-keys=2&prefix=J",
            &[],
            "host;x-amz-content-sha256;x-amz-date",
            "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f8",
        ),
        Err(Refusal::BadSignature)
    );
}

/// The owner's signature over one fixed request: the owner key of 32 bytes `0x0e`, `DELETE
/// /board/n1` to `[fd00:1a::1]:8080` at 2026-01-01T00:00:00Z.
#[test]
fn the_owners_signature_does_not_drift() {
    let owner = OwnerSecret::from_bytes(&[0x0e; 32]);
    let signed = sign_as_owner(
        &owner,
        "DELETE",
        "/board/n1",
        "[fd00:1a::1]:8080",
        b"",
        1_767_225_600_000,
    )
    .unwrap();
    let text = format!(
        "x-amz-date: {}\nx-amz-content-sha256: {}\nauthorization: {}\n",
        signed.date, signed.payload, signed.authorization
    );
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors/owner.txt");
    if std::env::var_os("BRAMBLE_REGENERATE_VECTORS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
        return;
    }
    assert_eq!(
        include_str!("vectors/owner.txt").replace("\r\n", "\n"),
        text,
        "tests/vectors/owner.txt has drifted; see this file's docs to regenerate on purpose"
    );
}

/// App grants' texts (decision 0077): each `ok` line decodes and encodes to itself, each `no`
/// line is refused naming its field. Written by hand; a change to the file is a change of the
/// encoding.
#[test]
fn app_grants() {
    let (mut ok, mut no) = (0, 0);
    for line in include_str!("vectors/grant.txt")
        .lines()
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        if let Some(text) = line.strip_prefix("ok ") {
            let grant = AppGrant::decode(text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(grant.encode(), text);
            let fields = text.strip_prefix("app-grant 1 ").unwrap();
            assert_eq!(AppGrant::from_fields(fields), Ok(grant));
            ok += 1;
        } else if let Some(rest) = line.strip_prefix("no ") {
            let (field, text) = rest.split_once(' ').unwrap();
            let refused = AppGrant::decode(text).expect_err(text);
            assert_eq!(refused.field, field, "{text}: {refused}");
            no += 1;
        } else {
            panic!("a line of neither kind: {line}");
        }
    }
    assert!(ok >= 5 && no >= 25, "{ok} ok, {no} refused");
}
