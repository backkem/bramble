//! The store interface's requests and answers in the shape of S3: what a request head asks of
//! the store, and the response that tells a client what the store answered. No I/O, no state.
//!
//! # Requests
//!
//! Path-style, one object per request: `PUT`, `GET`, `HEAD` and `DELETE` on `/<bucket>/<key>`.
//! The object key in the store is the bucket, `/`, and the key, both percent-decoded:
//! `/photos/2026/a%20b.jpg` is the object key `photos/2026/a b.jpg`, so the bucket is the first
//! segment of an object key. A bucket is named as S3 names them (3 to 63 of `a-z`, `0-9`, `.`
//! and `-`, a letter or digit at each end, no `..`); an object key whose first segment is not
//! such a name cannot be reached over HTTP. The whole object key is at most 250 bytes.
//!
//! A `PUT`'s `Content-Type` is stored with the object (`application/octet-stream` if it sends
//! none; one that is not a media type is `400 InvalidArgument`) and returned by `GET` and
//! `HEAD`.
//!
//! **Listing**: `GET /<bucket>?list-type=2` (or `/<bucket>/?list-type=2`), in the shape of S3's
//! `ListObjectsV2`, with `prefix`, `delimiter` (up to 32 bytes), `max-keys` (1,000 if absent,
//! and at most 1,000), `continuation-token`, `start-after` and `encoding-type=url`;
//! `fetch-owner` is taken and ignored. A bucket is a name, not a thing: one that no key names
//! lists empty. The continuation token is the hex of the key the next page starts at. The page
//! is this node's view of the index, and may lag as a get does.
//!
//! Not handled, and answered `501 NotImplemented`: other bucket operations (`/`, `/<bucket>`
//! without `list-type=2`), any other query parameter but `x-id` (which SDKs add and which names
//! the operation the method already names), `POST`, `Transfer-Encoding` (so no `aws-chunked`
//! uploads), integrity headers this interface cannot check (`Content-MD5`,
//! `x-amz-checksum-crc32`, `-crc32c`, `-crc64nvme`, `-sha1`, `x-amz-trailer`, a streaming
//! `x-amz-content-sha256`), and conditional writes (`If-Match`, `If-None-Match` on `PUT` or
//! `DELETE`: they need agreement, which this store does not offer). Other methods are `405
//! MethodNotAllowed`. Anything else in a request (`x-amz-meta-*`, `Range`) is ignored and no
//! other metadata is stored.
//!
//! **Who may ask** (decision 0052) is the interface's (`clients.rs`, by `bramble-access`), once
//! a head is read here: `Authorization`, `x-amz-date` and `x-amz-content-sha256` say who signed.
//!
//! **Desired state** (decision 0052): `PUT /_apps/<name>` with a Deployment of at most 16 KiB as
//! its body, `DELETE /_apps/<name>` and `GET /_apps/<name>` are the console's `app-apply`,
//! `app-delete` and `app-status`, the owner's only; `_apps` is a first segment no bucket can
//! have. The answer is the console's `reply` line as `text/plain`: `200`, `404` for an app the
//! map does not hold, `400` for a Deployment refused (or a name that is not the path's), `503`
//! when the box cannot write desired state.
//! `GET /_apps` (decision 0104) is the list: a line of what holds for whoever asks, then one an app.
//! `GET /_apps/<name>/image` (decision 0109) is the app's file, the bytes its Deployment names by
//! their hash, to whoever may read its status.
//!
//! **Images by reference** (decision 0070) are one object each, `_images/<hex>` (decision 0072):
//! `_images` is reached as a bucket is (objects and listings) and is no app's bucket, so only the
//! owner writes there, and the node takes there only the bytes the key names (`400
//! XAmzContentSHA256Mismatch` for any other put, as for a body that is not its stated hash).
//!
//! # Answers
//!
//! | request | answer |
//! |---|---|
//! | `PUT`, stored | `200`, `x-bramble-ack: stored` |
//! | `PUT` with `x-bramble-wait: safe`, stored on fewer than `copies` boxes for want of room | `202 Accepted`, `x-bramble-ack: stored`, `x-bramble-short: room` |
//! | the same, for want of members: the mesh has fewer than `copies` | at once, `202 Accepted`, `x-bramble-ack: stored`, `x-bramble-short: members` |
//! | `PUT` that does not fit the disk of the box that takes it | `507 InsufficientStorage` |
//! | `PUT` with `x-bramble-wait: safe`, safe in time | `200`, `x-bramble-ack: safe` |
//! | the same, not safe within the wait | `202 Accepted`, `x-bramble-ack: stored` |
//! | `GET`, `HEAD`, found | `200`, the bytes (`GET`, streamed a chunk at a time: decision 0072), `Content-Length` the size, `Content-Type` as stored; a `GET` whose source goes half way is closed short of its length |
//! | `GET /<bucket>?list-type=2` | `200`, S3's `ListBucketResult` XML |
//! | `GET`, `HEAD`: the index names nothing | `404 NoSuchKey` |
//! | `GET`: named, but no reachable box has the bytes | `503 ObjectUnavailable`, `x-bramble-unavailable: <hash>` |
//! | `DELETE` | `204`, `x-bramble-existed: yes` or `no` |
//!
//! Every answer that names an object carries its SHA-256 twice: as the `ETag` (in quotes, 64
//! hex digits; not the MD5 that S3 gives a simple upload) and as `x-amz-checksum-sha256`
//! (base64), which S3 clients know. A `PUT` that sends `x-amz-checksum-sha256`, or a hex
//! `x-amz-content-sha256`, is checked against its body (`400 BadDigest`,
//! `400 XAmzContentSHA256Mismatch`). `GET` and `HEAD` honour `If-Match` (`412`) and
//! `If-None-Match` (`304`) against that `ETag`. Error bodies are S3's XML,
//! `<Error><Code>…</Code><Message>…</Message></Error>`.
//!
//! **Objects of any size** (decision 0072): a `PUT` of more than a chunk (1 MiB) is handed to the
//! store as its body arrives, and must name its SHA-256 at its head, in hex in
//! `x-amz-content-sha256` (which every signed write carries); the store checks the body against
//! it at its end. Its body may be silent for at most 30 s at a time.
//!
//! The wait for `safe` is asked with `x-bramble-wait: safe` on a `PUT`, for
//! `x-bramble-wait-ms` milliseconds (1 to [`WAIT_MAX`], default [`WAIT_DEFAULT`]).

use bramble_store::{
    ContentType, List, Listed, Listing, MAX_DELIMITER, MAX_KEY, MAX_PAGE, ObjectHash, Shortage,
};

use bramble_apps::MAX_DESIRED;

use crate::http::{Head, Response};

/// How long a `PUT` with `x-bramble-wait: safe` waits for `safe` when it does not say, in ms.
pub(crate) const WAIT_DEFAULT: u64 = 10_000;
/// The longest wait a `PUT` may ask for, in ms.
pub(crate) const WAIT_MAX: u64 = 60_000;

/// What a request asks of the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    Put,
    Get,
    Head,
    Delete,
    /// `GET /<bucket>?list-type=2`: one page of a listing.
    List,
    /// `PUT /_apps/<name>`: apply the Deployment in the body (decision 0052; the owner's).
    Apply,
    /// `DELETE /_apps/<name>`: delete the app.
    AppDelete,
    /// `GET /_apps/<name>`: the app's status.
    AppStatus,
    /// `GET /_apps`: the apps whoever asks may change (decision 0104).
    Apps,
    /// `GET /_apps/<name>/image`: the app's file (decision 0109).
    AppImage,
}

/// The first segment of a target that names desired state: no bucket can be named so.
pub(crate) const DESIRED: &str = "_apps";

/// A listing as a client asked it: S3's `ListObjectsV2` parameters, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ListRequest {
    /// The bucket.
    pub(crate) bucket: String,
    /// `prefix`, after the bucket.
    pub(crate) prefix: Vec<u8>,
    /// `delimiter`, if any (an empty one is none).
    pub(crate) delimiter: Option<Vec<u8>>,
    /// `max-keys`: 1,000 if absent, and at most 1,000.
    pub(crate) max_keys: u16,
    /// `continuation-token`, as sent.
    pub(crate) token: Option<String>,
    /// `start-after`, after the bucket.
    pub(crate) start_after: Option<Vec<u8>>,
    /// `encoding-type=url`: keys in the answer are percent-encoded.
    pub(crate) url: bool,
    /// Where the store's listing starts: the token's key, or just after `start-after`.
    pub(crate) from: Vec<u8>,
}

impl ListRequest {
    /// The page to ask of the store: the bucket's keys under the prefix.
    pub(crate) fn store(&self) -> List {
        List {
            prefix: [self.bucket.as_bytes(), b"/", &self.prefix].concat(),
            delimiter: self.delimiter.clone(),
            from: self.from.clone(),
            limit: self.max_keys,
        }
    }
}

/// A request the interface takes, as read from its head.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Request {
    pub(crate) method: Method,
    /// The object key in the store: bucket, `/`, key. For a listing, the bucket, `/` and the
    /// prefix.
    pub(crate) key: Vec<u8>,
    /// A `PUT`'s `Content-Type` (the default, `application/octet-stream`, if it sent none).
    pub(crate) content_type: ContentType,
    /// A listing's parameters.
    pub(crate) list: Option<ListRequest>,
    /// The body's length: `Content-Length` (0 for anything but a `PUT`).
    pub(crate) length: u64,
    /// Wait this many ms for `safe` before answering a `PUT`.
    pub(crate) wait: Option<u64>,
    /// `x-amz-checksum-sha256`, as sent: the body's SHA-256 in base64.
    pub(crate) checksum: Option<String>,
    /// `x-amz-content-sha256` when it is a hex SHA-256 of the body.
    pub(crate) content_sha256: Option<String>,
    /// `If-Match` entity tags (`*` stands for any), on a `GET` or `HEAD`.
    pub(crate) if_match: Option<Vec<String>>,
    /// `If-None-Match` entity tags, on a `GET` or `HEAD`.
    pub(crate) if_none_match: Option<Vec<String>>,
    /// The client asked to be told to send the body (`Expect: 100-continue`).
    pub(crate) expect: bool,
    /// The connection may carry another request after this one.
    pub(crate) keep_alive: bool,
}

/// How a `PUT` was acknowledged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ack {
    /// Stored, and the client did not ask to wait.
    Stored,
    /// Stored, then safe within the wait.
    Safe,
    /// Stored; the wait ended before `safe`.
    NotYetSafe,
    /// Stored, and short of copies: the other members refuse it for room, or there are none
    /// (decision 0072). Waiting on would not make it safe.
    Short(Shortage),
}

/// What a put is short of, in the word of the journal and of `x-bramble-short`.
pub(crate) fn shortage(of: Shortage) -> &'static str {
    match of {
        Shortage::Room => "room",
        Shortage::Members => "members",
        _ => "copies",
    }
}

/// Why the store did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// This node is not a member of a mesh.
    NotMember,
    /// Too many requests are waiting for the store already.
    Busy,
    /// The box that took the put has no room for it on its disk.
    Full,
    /// The body does not match the SHA-256 the put named.
    Mismatch,
    /// The body is longer than the put said.
    Length,
    /// Not a valid object key.
    Key,
    /// The shared map refused the index write.
    Index,
    /// A listing out of the store's range (the interface checks first, so not expected).
    List,
    /// A put under `_images/` that is not an image under its name (decision 0072).
    Image,
}

/// What the store answered a client's request.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Answer {
    /// A put, acknowledged.
    Stored {
        hash: ObjectHash,
        size: u64,
        ack: Ack,
    },
    /// A get: the bytes, checked against `hash`, and the content type the index named.
    Found {
        hash: ObjectHash,
        content_type: ContentType,
        bytes: Vec<u8>,
    },
    /// A head: what the index names.
    Named {
        hash: ObjectHash,
        size: u64,
        content_type: ContentType,
    },
    /// A get in parts: what it names, before its parts.
    Head {
        hash: ObjectHash,
        size: u64,
        content_type: ContentType,
    },
    /// A get in parts: the next part.
    Part(Vec<u8>),
    /// A get in parts: every part was handed out, and the whole matched.
    End,
    /// A get in parts: ended short, its source gone or its bytes wrong.
    Cut,
    /// A page of a listing.
    Listed(Listing),
    /// A delete, written to the index.
    Deleted,
    /// The index names nothing under the key.
    NotFound,
    /// The index names `hash`; no reachable box could give its bytes.
    Unavailable(ObjectHash),
    /// Nothing was done.
    Refused(Refusal),
    /// What the reconciler answered a request for desired state: the status to give, and its
    /// `reply` line, as the owner's command would have printed it; and the words of a bound of
    /// the box's app grant that refused it, given in `bramble-refused` (decision 0077).
    Desired {
        status: u16,
        line: String,
        refused: Option<String>,
    },
    /// The app's file is the object under this key: the store is asked for it next.
    Image(Vec<u8>),
}

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Answer::Found {
                hash,
                content_type,
                bytes,
            } => write!(f, "Found({hash:?}, {content_type}, {} bytes)", bytes.len()),
            Answer::Stored { hash, size, ack } => write!(f, "Stored({hash:?}, {size}, {ack:?})"),
            Answer::Named {
                hash,
                size,
                content_type,
            } => write!(f, "Named({hash:?}, {size}, {content_type})"),
            Answer::Head {
                hash,
                size,
                content_type,
            } => write!(f, "Head({hash:?}, {size}, {content_type})"),
            Answer::Part(bytes) => write!(f, "Part({} bytes)", bytes.len()),
            Answer::End => f.write_str("End"),
            Answer::Cut => f.write_str("Cut"),
            Answer::Listed(l) => write!(f, "Listed({} entries)", l.entries.len()),
            Answer::Deleted => f.write_str("Deleted"),
            Answer::NotFound => f.write_str("NotFound"),
            Answer::Unavailable(h) => write!(f, "Unavailable({h:?})"),
            Answer::Refused(r) => write!(f, "Refused({r:?})"),
            Answer::Desired { status, line, .. } => {
                write!(f, "Desired({status}, {})", line.trim_end())
            }
            Answer::Image(key) => write!(f, "Image({})", String::from_utf8_lossy(key)),
        }
    }
}

/// Reads what `head` asks. `Err` is the answer to give at once, without reading a body; it
/// closes the connection when a body it did not read follows the head.
pub(crate) fn request(head: &Head) -> Result<Request, Response> {
    let keep_alive = head.minor == 1 && !head.has_token("connection", "close");
    let declared = head.one("content-length");
    // An answer before the body is read ends the connection if a body may follow.
    let body_follows = !matches!(declared, Ok(None) | Ok(Some(b"0")))
        || head.all("transfer-encoding").next().is_some();
    let refuse = |status, code, message: &str| {
        let mut r = error(status, code, message, head.method == "HEAD");
        r.close = body_follows || !keep_alive;
        r
    };
    if head.minor == 1 && head.all("host").count() != 1 {
        return Err(refuse(
            400,
            "InvalidRequest",
            "an HTTP/1.1 request needs one Host field",
        ));
    }
    if head.all("transfer-encoding").next().is_some() {
        return Err(refuse(
            501,
            "NotImplemented",
            "Transfer-Encoding is not supported; send Content-Length",
        ));
    }
    let length = match declared {
        Err(_) => {
            return Err(refuse(
                400,
                "InvalidRequest",
                "more than one Content-Length",
            ));
        }
        Ok(None) => None,
        Ok(Some(v)) => match decimal(v) {
            Some(n) => Some(n),
            None => {
                return Err(refuse(
                    400,
                    "InvalidRequest",
                    "Content-Length is not a number",
                ));
            }
        },
    };
    let method = match head.method.as_str() {
        "PUT" => Method::Put,
        "GET" => Method::Get,
        "HEAD" => Method::Head,
        "DELETE" => Method::Delete,
        "POST" => {
            return Err(refuse(
                501,
                "NotImplemented",
                "POST (multipart uploads, multi-object deletes) is not supported",
            ));
        }
        _ => {
            let mut r = refuse(
                405,
                "MethodNotAllowed",
                "the method is not allowed; use GET, HEAD, PUT or DELETE",
            );
            r.fields
                .push(("Allow", "GET, HEAD, PUT, DELETE".to_owned()));
            return Err(r);
        }
    };
    let (method, key, list) = match target(&head.target, method)
        .map_err(|(status, code, message)| refuse(status, code, message))?
    {
        Target::Object(key) => (method, key, None),
        Target::List(list) => (Method::List, list.store().prefix, Some(list)),
        Target::Apps => (Method::Apps, Vec::new(), None),
        Target::Image(name) => (Method::AppImage, name, None),
        Target::Desired(name) => match method {
            Method::Put => (Method::Apply, name, None),
            Method::Delete => (Method::AppDelete, name, None),
            Method::Get => (Method::AppStatus, name, None),
            _ => {
                let mut r = refuse(
                    405,
                    "MethodNotAllowed",
                    "desired state takes PUT, GET or DELETE",
                );
                r.fields.push(("Allow", "GET, PUT, DELETE".to_owned()));
                return Err(r);
            }
        },
    };
    let length = match (method, length) {
        (Method::Apply, None) => {
            return Err(refuse(
                411,
                "MissingContentLength",
                "a PUT needs Content-Length",
            ));
        }
        (Method::Apply, Some(n)) if n > MAX_DESIRED as u64 => {
            return Err(refuse(
                400,
                "EntityTooLarge",
                "a Deployment is at most 16 KiB",
            ));
        }
        (Method::Apply, Some(n)) => n,
        (Method::Put, None) => {
            return Err(refuse(
                411,
                "MissingContentLength",
                "a PUT needs Content-Length",
            ));
        }
        (Method::Put, Some(n)) => n,
        (_, None | Some(0)) => 0,
        (_, Some(_)) => {
            return Err(refuse(400, "InvalidRequest", "only a PUT has a body"));
        }
    };
    for name in [
        "content-md5",
        "x-amz-checksum-crc32",
        "x-amz-checksum-crc32c",
        "x-amz-checksum-crc64nvme",
        "x-amz-checksum-sha1",
        "x-amz-trailer",
    ] {
        if head.all(name).next().is_some() {
            return Err(refuse(
                501,
                "NotImplemented",
                "this integrity check is not supported; x-amz-checksum-sha256 is",
            ));
        }
    }
    let text = |name: &str| -> Result<Option<String>, Response> {
        match head.one(name) {
            Err(_) => Err(refuse(400, "InvalidArgument", "a field given twice")),
            Ok(None) => Ok(None),
            Ok(Some(v)) => match std::str::from_utf8(v) {
                Ok(s) => Ok(Some(s.trim().to_owned())),
                Err(_) => Err(refuse(400, "InvalidArgument", "a field that is not text")),
            },
        }
    };
    let content_type = match (method, text("content-type")?) {
        (Method::Put, Some(sent)) => ContentType::new(&sent).map_err(|_| {
            refuse(
                400,
                "InvalidArgument",
                "Content-Type is not a media type (type/subtype; name=value, printable ASCII, \
                 at most 255 bytes)",
            )
        })?,
        _ => ContentType::default(),
    };
    let checksum = text("x-amz-checksum-sha256")?;
    let content_sha256 = match text("x-amz-content-sha256")? {
        None => None,
        Some(v) if v == "UNSIGNED-PAYLOAD" => None,
        Some(v) if v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()) => {
            Some(v.to_ascii_lowercase())
        }
        Some(_) => {
            return Err(refuse(
                501,
                "NotImplemented",
                "streaming payloads (aws-chunked) are not supported",
            ));
        }
    };
    let conditions = |name: &str| -> Result<Option<Vec<String>>, Response> {
        let values: Vec<&[u8]> = head.all(name).collect();
        if values.is_empty() {
            return Ok(None);
        }
        let mut tags = Vec::new();
        for v in values {
            let v = std::str::from_utf8(v)
                .map_err(|_| refuse(400, "InvalidArgument", "an entity tag that is not text"))?;
            for tag in v.split(',').map(str::trim).filter(|t| !t.is_empty()) {
                tags.push(tag.strip_prefix("W/").unwrap_or(tag).to_owned());
            }
        }
        Ok(Some(tags))
    };
    let (if_match, if_none_match) = (conditions("if-match")?, conditions("if-none-match")?);
    if matches!(method, Method::Put | Method::Delete)
        && (if_match.is_some() || if_none_match.is_some())
    {
        return Err(refuse(
            501,
            "NotImplemented",
            "conditional writes need agreement, which this store does not offer",
        ));
    }
    let wait = match (
        text("x-bramble-wait")?.as_deref(),
        text("x-bramble-wait-ms")?,
    ) {
        (None, None) => None,
        (Some("safe"), ms) if method == Method::Put => match ms {
            None => Some(WAIT_DEFAULT),
            Some(ms) => match decimal(ms.as_bytes()) {
                Some(n) if (1..=WAIT_MAX).contains(&n) => Some(n),
                _ => {
                    return Err(refuse(
                        400,
                        "InvalidArgument",
                        "x-bramble-wait-ms is 1 to 60000",
                    ));
                }
            },
        },
        _ => {
            return Err(refuse(
                400,
                "InvalidArgument",
                "x-bramble-wait takes `safe`, on a PUT only",
            ));
        }
    };
    Ok(Request {
        method,
        key,
        content_type,
        list,
        length,
        wait,
        checksum,
        content_sha256,
        if_match,
        if_none_match,
        expect: matches!(method, Method::Put | Method::Apply)
            && head.has_token("expect", "100-continue"),
        keep_alive,
    })
}

/// What a request's target names.
enum Target {
    /// An object key: bucket, `/`, key.
    Object(Vec<u8>),
    /// A listing of a bucket.
    List(ListRequest),
    /// An app's desired state, by the app's name.
    Desired(Vec<u8>),
    /// The apps desired state holds.
    Apps,
    /// An app's file, by the app's name.
    Image(Vec<u8>),
}

/// A refusal: status, S3 code, message.
type Refused = (u16, &'static str, &'static str);

/// What `target` names for `method`; or the status, code and message that refuse it.
fn target(target: &str, method: Method) -> Result<Target, Refused> {
    let Some(rest) = target.strip_prefix('/') else {
        return Err((400, "InvalidURI", "the target is not a path"));
    };
    let (path, query) = match rest.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (rest, None),
    };
    let params = match query {
        Some(query) => parameters(query)?,
        None => Vec::new(),
    };
    if let Some(name) = path
        .strip_prefix(DESIRED)
        .and_then(|rest| rest.strip_prefix('/'))
    {
        let image = (name.strip_suffix("/image")).filter(|_| method == Method::Get);
        let name = image.unwrap_or(name);
        let label = (1..=63).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !label {
            return Err((
                400,
                "InvalidArgument",
                "an app's name is 1 to 63 of a-z 0-9 -",
            ));
        }
        if !params.is_empty() {
            return Err((501, "NotImplemented", "desired state takes no query"));
        }
        let name = name.as_bytes().to_vec();
        return Ok(match image {
            Some(_) => Target::Image(name),
            None => Target::Desired(name),
        });
    }
    if path == DESIRED && method == Method::Get && params.is_empty() {
        return Ok(Target::Apps);
    }
    let bucket_only = match path.split_once('/') {
        None => Some(path),
        Some((bucket, "")) => Some(bucket),
        Some(_) => None,
    };
    if let Some(bucket) = bucket_only
        && !bucket.is_empty()
        && method == Method::Get
        && params.iter().any(|(k, v)| k == "list-type" && v == b"2")
    {
        let bucket = decode(bucket).ok_or((400, "InvalidURI", "a malformed percent escape"))?;
        if !reachable_bucket(&bucket) {
            return Err((400, "InvalidBucketName", "the bucket is not a valid name"));
        }
        let bucket = String::from_utf8(bucket).map_err(|_| (400, "InvalidBucketName", "-"))?;
        return list_request(bucket, &params).map(Target::List);
    }
    if params.iter().any(|(k, _)| k != "x-id") {
        return Err((
            501,
            "NotImplemented",
            "query parameters (sub-resources) are not supported, but list-type=2 on a bucket",
        ));
    }
    let Some((bucket, key)) = path.split_once('/').filter(|(_, k)| !k.is_empty()) else {
        return Err((
            501,
            "NotImplemented",
            "bucket operations are not supported, but GET /<bucket>?list-type=2",
        ));
    };
    let bucket = decode(bucket).ok_or((400, "InvalidURI", "a malformed percent escape"))?;
    let key = decode(key).ok_or((400, "InvalidURI", "a malformed percent escape"))?;
    if !reachable_bucket(&bucket) {
        return Err((400, "InvalidBucketName", "the bucket is not a valid name"));
    }
    let full = [&bucket[..], b"/", &key].concat();
    if full.len() > MAX_KEY {
        return Err((
            400,
            "KeyTooLongError",
            "bucket and key are longer than 250 bytes",
        ));
    }
    Ok(Target::Object(full))
}

/// A query's parameters, names and values percent-decoded (`+` is itself, not a space). A
/// name given twice, or one that is not text, is refused.
fn parameters(query: &str) -> Result<Vec<(String, Vec<u8>)>, Refused> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let malformed = (400, "InvalidURI", "a malformed percent escape");
        let name = String::from_utf8(decode(name).ok_or(malformed)?).map_err(|_| {
            (
                400,
                "InvalidArgument",
                "a query parameter's name is not text",
            )
        })?;
        let value = decode(value).ok_or(malformed)?;
        if out.iter().any(|(n, _)| *n == name) {
            return Err((400, "InvalidArgument", "a query parameter given twice"));
        }
        out.push((name, value));
    }
    Ok(out)
}

/// The longest `continuation-token`: the hex of a key one byte over the longest.
const MAX_TOKEN: usize = 2 * (MAX_KEY + 1);

/// A `ListObjectsV2` request on `bucket`, from its query's parameters.
fn list_request(bucket: String, params: &[(String, Vec<u8>)]) -> Result<ListRequest, Refused> {
    let mut list = ListRequest {
        bucket,
        prefix: Vec::new(),
        delimiter: None,
        max_keys: MAX_PAGE,
        token: None,
        start_after: None,
        url: false,
        from: Vec::new(),
    };
    let bad = |message| (400, "InvalidArgument", message);
    for (name, value) in params {
        match name.as_str() {
            "list-type" | "x-id" | "fetch-owner" => {}
            "prefix" => list.prefix = value.clone(),
            "delimiter" if value.is_empty() => {}
            "delimiter" if value.len() <= MAX_DELIMITER => list.delimiter = Some(value.clone()),
            "delimiter" => return Err(bad("a delimiter is at most 32 bytes")),
            "max-keys" => {
                let n = decimal(value).ok_or(bad("max-keys is a number"))?;
                list.max_keys = u16::try_from(n.min(u64::from(MAX_PAGE))).unwrap_or(MAX_PAGE);
            }
            "continuation-token" => {
                let token = std::str::from_utf8(value)
                    .ok()
                    .filter(|t| t.len() <= MAX_TOKEN)
                    .ok_or(bad("the continuation token is not one this node gave"))?;
                list.token = Some(token.to_owned());
            }
            "start-after" => list.start_after = Some(value.clone()),
            "encoding-type" if value == b"url" => list.url = true,
            "encoding-type" => return Err(bad("encoding-type takes `url`")),
            _ => {
                return Err((
                    501,
                    "NotImplemented",
                    "this listing parameter is not supported",
                ));
            }
        }
    }
    let base = [list.bucket.as_bytes(), b"/"].concat();
    if base.len() + list.prefix.len() > MAX_KEY {
        return Err(bad("the prefix is longer than any key"));
    }
    // The token wins over `start-after`, as in S3.
    list.from = match (&list.token, &list.start_after) {
        (Some(token), _) => unhex(token)
            .filter(|from| from.starts_with(&base) && from.len() <= MAX_KEY + 1)
            .ok_or(bad("the continuation token is not one this node gave"))?,
        (None, Some(after)) if base.len() + after.len() > MAX_KEY => {
            return Err(bad("start-after is longer than any key"));
        }
        (None, Some(after)) => [&base[..], after, &[0]].concat(),
        (None, None) => Vec::new(),
    };
    Ok(list)
}

/// Bytes as lower-case hex: a continuation token.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The bytes of lower-case hex; `None` for anything else.
fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    if !digits.len().is_multiple_of(2)
        || !digits
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    {
        return None;
    }
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

/// `text` with every `%XX` decoded; `None` for a `%` not followed by two hex digits.
fn decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            let pair = bytes.get(i + 1..i + 3)?;
            if !pair.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    Some(out)
}

/// A first segment the interface reaches: a bucket name, or `_images`, where images by reference
/// lie (decision 0070), which no app's key reaches, so that only the owner writes there.
fn reachable_bucket(name: &[u8]) -> bool {
    valid_bucket(name) || name == bramble_apps::IMAGES_SEGMENT.as_bytes()
}

/// A bucket name as S3 allows them: 3 to 63 of `a-z`, `0-9`, `.` and `-`, a letter or digit at
/// each end, no two dots in a row.
fn valid_bucket(name: &[u8]) -> bool {
    let alnum = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    (3..=63).contains(&name.len())
        && name.iter().all(|b| alnum(b) || *b == b'.' || *b == b'-')
        && name.first().is_some_and(alnum)
        && name.last().is_some_and(alnum)
        && !name.windows(2).any(|w| w == b"..")
}

/// A decimal number of at most 19 digits, nothing else.
fn decimal(text: &[u8]) -> Option<u64> {
    if text.is_empty() || text.len() > 19 || !text.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(text).ok()?.parse().ok()
}

/// The SHA-256 a `PUT` names in hex in `x-amz-content-sha256`, if it names one: what a body
/// over a chunk is handed to the store with, and checked against at its end.
pub(crate) fn declared(request: &Request) -> Option<ObjectHash> {
    let bytes: [u8; 32] = unhex(request.content_sha256.as_deref()?)?.try_into().ok()?;
    Some(ObjectHash::from_bytes(bytes))
}

/// Checks a `PUT`'s body against the checksums its head gave. `Err` is the answer.
pub(crate) fn check_body(request: &Request, body: &[u8]) -> Result<(), Response> {
    if request.checksum.is_none() && request.content_sha256.is_none() {
        return Ok(());
    }
    let hash = ObjectHash::of(body);
    let refuse = |code, message| {
        let mut r = error(400, code, message, false);
        r.close = !request.keep_alive;
        r
    };
    if let Some(sent) = &request.checksum
        && *sent != base64(hash.as_bytes())
    {
        return Err(refuse(
            "BadDigest",
            "the body does not match x-amz-checksum-sha256",
        ));
    }
    if let Some(sent) = &request.content_sha256
        && *sent != hash.to_string()
    {
        return Err(refuse(
            "XAmzContentSHA256Mismatch",
            "the body does not match x-amz-content-sha256",
        ));
    }
    Ok(())
}

/// The response that tells the client what the store answered `request`.
pub(crate) fn respond(request: &Request, answer: Answer) -> Response {
    let head_only = request.method == Method::Head;
    let mut response = match answer {
        Answer::Stored { hash, ack, .. } => {
            let (status, said) = match ack {
                Ack::Stored => (200, "stored"),
                Ack::Safe => (200, "safe"),
                Ack::NotYetSafe | Ack::Short(_) => (202, "stored"),
            };
            let mut fields = tags(&hash);
            fields.push(("x-bramble-ack", said.to_owned()));
            if let Ack::Short(of) = ack {
                fields.push(("x-bramble-short", shortage(of).to_owned()));
            }
            Response::new(status, fields, Vec::new())
        }
        Answer::Found {
            hash,
            content_type,
            bytes,
        } => found(request, &hash, &content_type, bytes.len() as u64, bytes),
        Answer::Named {
            hash,
            size,
            content_type,
        }
        | Answer::Head {
            hash,
            size,
            content_type,
        } => found(request, &hash, &content_type, size, Vec::new()),
        Answer::Part(_) | Answer::End | Answer::Cut | Answer::Image(_) => error(
            500,
            "InternalError",
            "a part of an object outside a get",
            head_only,
        ),
        Answer::Listed(listing) => match &request.list {
            Some(list) => listed(list, &listing),
            None => error(
                500,
                "InternalError",
                "a listing for a request that asked none",
                false,
            ),
        },
        Answer::Desired {
            status,
            line,
            refused,
        } => {
            let mut fields = vec![("Content-Type", "text/plain".to_owned())];
            if let Some(words) = refused {
                fields.push(("bramble-refused", words));
            }
            Response::new(status, fields, line.into_bytes())
        }
        Answer::Deleted => deleted(true),
        Answer::NotFound if request.method == Method::Delete => deleted(false),
        Answer::NotFound => error(404, "NoSuchKey", "the key names no object", head_only),
        Answer::Unavailable(hash) => {
            let mut r = error(
                503,
                "ObjectUnavailable",
                "the object exists, and no reachable box has its bytes now",
                head_only,
            );
            r.fields.push(("x-bramble-unavailable", hash.to_string()));
            r
        }
        Answer::Refused(why) => {
            let (status, code, message) = match why {
                Refusal::NotMember => (
                    503,
                    "ServiceUnavailable",
                    "this node is not a member of a mesh",
                ),
                Refusal::Busy => (503, "SlowDown", "too many requests are waiting"),
                Refusal::Full => (
                    507,
                    "InsufficientStorage",
                    "the disk of the box that took the put has no room for the object",
                ),
                Refusal::Mismatch => (
                    400,
                    "XAmzContentSHA256Mismatch",
                    "the body does not match x-amz-content-sha256",
                ),
                Refusal::Length => (400, "IncompleteBody", "the body is longer than it said"),
                Refusal::Key => (400, "KeyTooLongError", "not a valid object key"),
                Refusal::Index => (
                    503,
                    "ServiceUnavailable",
                    "the shared map refused the index write",
                ),
                Refusal::List => (400, "InvalidArgument", "the listing is out of range"),
                Refusal::Image => (
                    400,
                    "XAmzContentSHA256Mismatch",
                    "under _images/ only _images/<hex>, of the bytes whose SHA-256 is <hex>",
                ),
            };
            error(status, code, message, head_only)
        }
    };
    if head_only {
        response.body.clear();
    }
    response.close = response.close || !request.keep_alive;
    response
}

fn deleted(existed: bool) -> Response {
    let said = if existed { "yes" } else { "no" };
    Response::new(
        204,
        vec![("x-bramble-existed", said.to_owned())],
        Vec::new(),
    )
}

/// A found object, after its conditions: `412`, `304`, or `200` with `body`.
fn found(
    request: &Request,
    hash: &ObjectHash,
    content_type: &ContentType,
    size: u64,
    body: Vec<u8>,
) -> Response {
    let etag = etag(hash);
    let matches = |tags: &[String]| tags.iter().any(|t| t == "*" || *t == etag);
    if request.if_match.as_deref().is_some_and(|t| !matches(t)) {
        return error(
            412,
            "PreconditionFailed",
            "If-Match does not name this object",
            request.method == Method::Head,
        );
    }
    if request.if_none_match.as_deref().is_some_and(matches) {
        return Response::new(304, tags(hash), Vec::new());
    }
    let mut fields = tags(hash);
    if request.method == Method::AppImage {
        // For whoever opens a link to it: a browser saves it under the app's name.
        let name = String::from_utf8_lossy(&request.key);
        let kept = format!("attachment; filename=\"{name}.wasm\"");
        fields.push(("Content-Disposition", kept));
        fields.push(("Content-Type", "application/wasm".to_owned()));
        fields.push(("X-Content-Type-Options", "nosniff".to_owned()));
    } else {
        fields.push(("Content-Type", content_type.as_str().to_owned()));
    }
    let mut r = Response::new(200, fields, body);
    r.length = size;
    r
}

/// S3's XML namespace for a listing.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// A page of a listing as S3's `ListBucketResult`. Keys, prefixes, the delimiter and
/// `start-after` are percent-encoded with `encoding-type=url`; without it they are written as
/// XML text, and a page holding one that XML cannot carry (not UTF-8, a control character,
/// U+FFFE or U+FFFF) is refused, `400 InvalidArgument`, naming `encoding-type=url`.
fn listed(list: &ListRequest, listing: &Listing) -> Response {
    let base = list.bucket.len() + 1;
    let strip = |key: &[u8]| -> Vec<u8> { key.get(base..).unwrap_or_default().to_vec() };
    let text = |bytes: &[u8]| -> Option<String> {
        if list.url {
            Some(url_encode(bytes))
        } else {
            xml_text(bytes)
        }
    };
    let refuse = || {
        let message = "a key in this page cannot be written as XML text; ask with \
                       encoding-type=url";
        error(400, "InvalidArgument", message, false)
    };
    let mut body = String::with_capacity(512 + listing.entries.len() * 160);
    body.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    body.push_str(&format!("<ListBucketResult xmlns=\"{XMLNS}\">"));
    body.push_str(&format!("<Name>{}</Name>", list.bucket));
    let Some(prefix) = text(&list.prefix) else {
        return refuse();
    };
    body.push_str(&format!("<Prefix>{prefix}</Prefix>"));
    if let Some(d) = &list.delimiter {
        let Some(d) = text(d) else {
            return refuse();
        };
        body.push_str(&format!("<Delimiter>{d}</Delimiter>"));
    }
    body.push_str(&format!("<MaxKeys>{}</MaxKeys>", list.max_keys));
    if list.url {
        body.push_str("<EncodingType>url</EncodingType>");
    }
    body.push_str(&format!("<KeyCount>{}</KeyCount>", listing.entries.len()));
    body.push_str(&format!(
        "<IsTruncated>{}</IsTruncated>",
        listing.next.is_some()
    ));
    if let Some(token) = &list.token {
        body.push_str(&format!("<ContinuationToken>{token}</ContinuationToken>"));
    }
    if let Some(next) = &listing.next {
        body.push_str(&format!(
            "<NextContinuationToken>{}</NextContinuationToken>",
            hex(next)
        ));
    }
    if let Some(after) = &list.start_after {
        let Some(after) = text(after) else {
            return refuse();
        };
        body.push_str(&format!("<StartAfter>{after}</StartAfter>"));
    }
    let mut prefixes = String::new();
    for entry in &listing.entries {
        let Some(key) = text(&strip(entry.key())) else {
            return refuse();
        };
        match entry {
            Listed::Object { named, .. } => body.push_str(&format!(
                "<Contents><Key>{key}</Key><ETag>&quot;{}&quot;</ETag><Size>{}</Size>\
                 <StorageClass>STANDARD</StorageClass></Contents>",
                named.hash, named.size
            )),
            _ => prefixes.push_str(&format!(
                "<CommonPrefixes><Prefix>{key}</Prefix></CommonPrefixes>"
            )),
        }
    }
    body.push_str(&prefixes);
    body.push_str("</ListBucketResult>\n");
    let fields = vec![("Content-Type", "application/xml".to_owned())];
    Response::new(200, fields, body.into_bytes())
}

/// `bytes` as XML character data, escaped; `None` if XML 1.0 cannot carry them as they are:
/// not UTF-8, a control character (tab, line ends and DEL among them: a parser would change
/// them), U+FFFE or U+FFFF.
fn xml_text(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() || c == '\u{fffe}' || c == '\u{ffff}' => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

/// `bytes` percent-encoded for `encoding-type=url`: every byte but `A-Z a-z 0-9 - . _ ~ /`
/// as `%XX`. Never needs XML escaping.
fn url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// An object's `ETag`: its SHA-256 in 64 hex digits, in quotes.
pub(crate) fn etag(hash: &ObjectHash) -> String {
    format!("\"{hash}\"")
}

fn tags(hash: &ObjectHash) -> Vec<(&'static str, String)> {
    vec![
        ("ETag", etag(hash)),
        ("x-amz-checksum-sha256", base64(hash.as_bytes())),
    ]
}

/// An S3 error: `status`, and unless `head_only` an XML body with `code` and `message` (our
/// own words, which hold nothing XML would need escaped).
pub(crate) fn error(status: u16, code: &str, message: &str, head_only: bool) -> Response {
    let body = if head_only {
        Vec::new()
    } else {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Error><Code>{code}</Code>\
             <Message>{message}</Message></Error>\n"
        )
        .into_bytes()
    };
    let fields = if head_only {
        Vec::new()
    } else {
        vec![("Content-Type", "application/xml".to_owned())]
    };
    Response::new(status, fields, body)
}

/// Standard base64 with padding (RFC 4648, section 4).
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{Parsed, parse};
    use proptest::prelude::*;

    fn head(text: &str) -> Head {
        let text = text.replace('\n', "\r\n");
        match parse(text.as_bytes()) {
            Parsed::Complete(head, _) => head,
            other => panic!("{other:?}"),
        }
    }

    /// The status and S3 code of the answer to `text` (a head, lines ending in `\n`).
    fn refused(text: &str) -> (u16, String, bool) {
        let r = request(&head(text)).expect_err("refused");
        let body = String::from_utf8(r.body.clone()).unwrap();
        let code = body
            .split_once("<Code>")
            .and_then(|(_, rest)| rest.split_once("</Code>"))
            .map_or(String::new(), |(c, _)| c.to_owned());
        (r.status, code, r.close)
    }

    #[test]
    fn a_path_names_bucket_and_key() {
        let r = request(&head(
            "PUT /photos/2026/a%20b.jpg HTTP/1.1\nHost: n\nContent-Length: 3\n\n",
        ))
        .unwrap();
        assert_eq!(r.method, Method::Put);
        assert_eq!(r.key, b"photos/2026/a b.jpg");
        assert_eq!(r.length, 3);
        assert!(r.keep_alive);
        assert_eq!(r.wait, None);
        let r = request(&head(
            "GET /site/index.html?x-id=GetObject HTTP/1.1\nHost: n\n\n",
        ))
        .unwrap();
        assert_eq!(r.key, b"site/index.html");
        let r = request(&head("DELETE /abc/%00 HTTP/1.0\n\n")).unwrap();
        assert_eq!(r.key, b"abc/\0");
        assert!(!r.keep_alive, "HTTP/1.0 closes");
        // Images by reference (decision 0070): `_images` is reached as a bucket, `_other` is not.
        let r = request(&head(
            "PUT /_images/ab12/0 HTTP/1.1\nHost: n\nContent-Length: 3\n\n",
        ))
        .unwrap();
        assert_eq!(r.key, b"_images/ab12/0");
        let r = request(&head("GET /_images?list-type=2 HTTP/1.1\nHost: n\n\n")).unwrap();
        assert_eq!(r.method, Method::List);
        assert!(request(&head("GET /_other/k HTTP/1.1\nHost: n\n\n")).is_err());
    }

    #[test]
    fn the_wait_for_safe() {
        let put = "PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: 1\nx-bramble-wait: safe\n";
        assert_eq!(
            request(&head(&format!("{put}\n"))).unwrap().wait,
            Some(WAIT_DEFAULT)
        );
        let r = request(&head(&format!("{put}x-bramble-wait-ms: 2500\n\n"))).unwrap();
        assert_eq!(r.wait, Some(2500));
        for bad in [
            format!("{put}x-bramble-wait-ms: 0\n\n"),
            format!("{put}x-bramble-wait-ms: 60001\n\n"),
            "PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: 1\nx-bramble-wait: stored\n\n"
                .to_owned(),
            "GET /b0b/k HTTP/1.1\nHost: n\nx-bramble-wait: safe\n\n".to_owned(),
            "PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: 1\nx-bramble-wait-ms: 5\n\n".to_owned(),
        ] {
            assert_eq!(refused(&bad).1, "InvalidArgument", "{bad}");
        }
    }

    #[test]
    fn refusals_as_s3_gives_them() {
        let cases: &[(&str, u16, &str, bool)] = &[
            (
                "PUT /b0b/k HTTP/1.1\nHost: n\n",
                411,
                "MissingContentLength",
                false,
            ),
            (
                "PUT /b0b/k HTTP/1.1\nHost: n\nTransfer-Encoding: chunked\n",
                501,
                "NotImplemented",
                true,
            ),
            (
                "PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: 2\nContent-Length: 3\n",
                400,
                "InvalidRequest",
                true,
            ),
            (
                "PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: x\n",
                400,
                "InvalidRequest",
                true,
            ),
            (
                "PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: 1\nContent-MD5: x\n",
                501,
                "NotImplemented",
                true,
            ),
            (
                "PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: 1\nIf-None-Match: *\n",
                501,
                "NotImplemented",
                true,
            ),
            (
                "PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: 1\nx-amz-content-sha256: STREAMING-AWS4-HMAC-SHA256-PAYLOAD\n",
                501,
                "NotImplemented",
                true,
            ),
            ("GET / HTTP/1.1\nHost: n\n", 501, "NotImplemented", false),
            ("GET /b0b HTTP/1.1\nHost: n\n", 501, "NotImplemented", false),
            (
                "GET /b0b/ HTTP/1.1\nHost: n\n",
                501,
                "NotImplemented",
                false,
            ),
            (
                "GET /b0b/k?acl HTTP/1.1\nHost: n\n",
                501,
                "NotImplemented",
                false,
            ),
            (
                "POST /b0b/k?uploads HTTP/1.1\nHost: n\n",
                501,
                "NotImplemented",
                false,
            ),
            (
                "PATCH /b0b/k HTTP/1.1\nHost: n\n",
                405,
                "MethodNotAllowed",
                false,
            ),
            (
                "GET /Bad_Bucket/k HTTP/1.1\nHost: n\n",
                400,
                "InvalidBucketName",
                false,
            ),
            (
                "GET /ab/k HTTP/1.1\nHost: n\n",
                400,
                "InvalidBucketName",
                false,
            ),
            ("GET /b0b/%zz HTTP/1.1\nHost: n\n", 400, "InvalidURI", false),
            ("GET /b0b/k HTTP/1.1\n", 400, "InvalidRequest", false),
            (
                "GET /b0b/k HTTP/1.1\nHost: n\nContent-Length: 4\n",
                400,
                "InvalidRequest",
                true,
            ),
        ];
        for (text, status, code, close) in cases {
            assert_eq!(
                refused(&format!("{text}\n")),
                (*status, (*code).to_owned(), *close),
                "{text}"
            );
        }
        let long = format!("GET /b0b/{} HTTP/1.1\nHost: n\n\n", "k".repeat(247));
        assert_eq!(refused(&long).1, "KeyTooLongError");
        let fits = format!("GET /b0b/{} HTTP/1.1\nHost: n\n\n", "k".repeat(246));
        assert_eq!(request(&head(&fits)).unwrap().key.len(), 250);
    }

    #[test]
    fn answers_as_s3_gives_them() {
        let bytes = b"hello".to_vec();
        let hash = ObjectHash::of(&bytes);
        let get = request(&head("GET /b0b/k HTTP/1.1\nHost: n\n\n")).unwrap();
        let r = respond(
            &get,
            Answer::Found {
                hash,
                content_type: ContentType::default(),
                bytes: bytes.clone(),
            },
        );
        assert_eq!(
            (r.status, r.length, r.body.as_slice()),
            (200, 5, &bytes[..])
        );
        assert!(r.fields.contains(&("ETag", format!("\"{hash}\""))));
        // SHA-256("hello") in base64.
        assert!(r.fields.contains(&(
            "x-amz-checksum-sha256",
            "LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=".to_owned()
        )));
        let head_req = request(&head("HEAD /b0b/k HTTP/1.1\nHost: n\n\n")).unwrap();
        let html = ContentType::new("text/html").unwrap();
        let named = Answer::Named {
            hash,
            size: 5,
            content_type: html,
        };
        let r = respond(&head_req, named);
        assert!(r.fields.contains(&("Content-Type", "text/html".to_owned())));
        assert_eq!((r.status, r.length, r.body.len()), (200, 5, 0));
        assert_eq!(respond(&head_req, Answer::NotFound).status, 404);
        assert!(respond(&head_req, Answer::NotFound).body.is_empty());
        let r = respond(&get, Answer::Unavailable(hash));
        assert_eq!(r.status, 503);
        assert!(
            r.fields
                .contains(&("x-bramble-unavailable", hash.to_string()))
        );
        let put = request(&head("PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: 5\n\n")).unwrap();
        for (ack, status, said) in [
            (Ack::Stored, 200, "stored"),
            (Ack::Safe, 200, "safe"),
            (Ack::NotYetSafe, 202, "stored"),
            (Ack::Short(Shortage::Members), 202, "stored"),
        ] {
            let r = respond(&put, Answer::Stored { hash, size: 5, ack });
            assert_eq!(r.status, status);
            assert!(r.fields.contains(&("x-bramble-ack", said.to_owned())));
            let short = r.fields.iter().find(|(n, _)| *n == "x-bramble-short");
            let word = matches!(ack, Ack::Short(_)).then_some("members");
            assert_eq!(short.map(|(_, v)| v.as_str()), word);
        }
        let del = request(&head("DELETE /b0b/k HTTP/1.1\nHost: n\n\n")).unwrap();
        assert_eq!(respond(&del, Answer::Deleted).status, 204);
        assert_eq!(respond(&del, Answer::NotFound).status, 204);
        assert_eq!(
            respond(&put, Answer::Refused(Refusal::NotMember)).status,
            503
        );
    }

    #[test]
    fn conditional_reads_compare_the_etag() {
        let hash = ObjectHash::of(b"x");
        let etag = format!("\"{hash}\"");
        let ask = |field: &str| {
            let r = request(&head(&format!("GET /b0b/k HTTP/1.1\nHost: n\n{field}\n\n"))).unwrap();
            respond(
                &r,
                Answer::Found {
                    hash,
                    content_type: ContentType::default(),
                    bytes: b"x".to_vec(),
                },
            )
            .status
        };
        assert_eq!(ask(&format!("If-None-Match: {etag}")), 304);
        assert_eq!(ask(&format!("If-None-Match: W/{etag}")), 304);
        assert_eq!(ask("If-None-Match: \"other\""), 200);
        assert_eq!(ask(&format!("If-Match: \"other\", {etag}")), 200);
        assert_eq!(ask("If-Match: \"other\""), 412);
        assert_eq!(ask("If-Match: *"), 200);
    }

    #[test]
    fn checksums_are_checked() {
        let put = |field: &str| {
            request(&head(&format!(
                "PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: 5\n{field}\n\n"
            )))
            .unwrap()
        };
        let good = put("x-amz-checksum-sha256: LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=");
        assert!(check_body(&good, b"hello").is_ok());
        assert_eq!(check_body(&good, b"hellO").unwrap_err().status, 400);
        let hex = ObjectHash::of(b"hello").to_string();
        let good = put(&format!("x-amz-content-sha256: {}", hex.to_uppercase()));
        assert!(check_body(&good, b"hello").is_ok());
        assert!(check_body(&good, b"other").is_err());
        assert!(check_body(&put("x-amz-content-sha256: UNSIGNED-PAYLOAD"), b"any").is_ok());
    }

    #[test]
    fn base64_as_rfc_4648_gives_it() {
        for (bytes, text) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes), text);
        }
    }

    #[test]
    fn a_put_names_its_content_type() {
        let put = |field: &str| {
            request(&head(&format!(
                "PUT /b0b/k HTTP/1.1\nHost: n\nContent-Length: 1\n{field}\n\n"
            )))
        };
        let r = put("Content-Type: text/html; charset=utf-8").unwrap();
        assert_eq!(r.content_type.as_str(), "text/html; charset=utf-8");
        let r = put("X-Other: 1").unwrap();
        assert_eq!(r.content_type.as_str(), "application/octet-stream");
        for bad in [
            "Content-Type: text",
            "Content-Type: text/html;",
            "Content-Type: a/b\u{e9}",
        ] {
            let r = put(bad).expect_err(bad);
            assert_eq!(r.status, 400, "{bad}");
        }
    }

    /// The listing of `target`'s request (a `GET` head), or its refusal's status and code.
    fn list_of(target: &str) -> Result<ListRequest, (u16, String)> {
        let text = format!("GET {target} HTTP/1.1\nHost: n\n\n");
        match request(&head(&text)) {
            Ok(r) => {
                assert_eq!(r.method, Method::List, "{target}");
                Ok(r.list.unwrap())
            }
            Err(_) => {
                let (status, code, _) = refused(&text);
                Err((status, code))
            }
        }
    }

    #[test]
    fn a_listing_request_as_s3_gives_it() {
        let l = list_of("/site?list-type=2").unwrap();
        assert_eq!(
            (l.bucket.as_str(), l.max_keys, l.url),
            ("site", 1_000, false)
        );
        assert_eq!(l.store().prefix, b"site/");
        let l = list_of(
            "/site/?list-type=2&prefix=img%2F&delimiter=%2F&max-keys=2&encoding-type=url&fetch-owner=false",
        )
        .unwrap();
        assert_eq!(l.store().prefix, b"site/img/");
        assert_eq!(l.delimiter.as_deref(), Some(&b"/"[..]));
        assert_eq!((l.max_keys, l.url), (2, true));
        assert_eq!(
            list_of("/site?list-type=2&max-keys=5000").unwrap().max_keys,
            1_000
        );
        assert_eq!(
            list_of("/site?list-type=2&delimiter=").unwrap().delimiter,
            None
        );
        // `start-after` starts just after the key; a token, at the key it names, and wins.
        let l = list_of("/site?list-type=2&start-after=b").unwrap();
        assert_eq!(l.from, b"site/b\0");
        let token = hex(b"site/c");
        let l = list_of(&format!(
            "/site?list-type=2&start-after=b&continuation-token={token}"
        ))
        .unwrap();
        assert_eq!(l.from, b"site/c");
        for (target, status, code) in [
            (
                "/site?list-type=2&continuation-token=zz",
                400,
                "InvalidArgument",
            ),
            (
                "/site?list-type=2&continuation-token=6f746865722f",
                400,
                "InvalidArgument",
            ),
            ("/site?list-type=2&max-keys=x", 400, "InvalidArgument"),
            (
                "/site?list-type=2&encoding-type=xml",
                400,
                "InvalidArgument",
            ),
            (
                "/site?list-type=2&prefix=a&prefix=b",
                400,
                "InvalidArgument",
            ),
            (
                "/site?list-type=2&delimiter=0123456789012345678901234567890123",
                400,
                "InvalidArgument",
            ),
            ("/site?list-type=2&marker=a", 501, "NotImplemented"),
            ("/site?list-type=1", 501, "NotImplemented"),
            ("/Site?list-type=2", 400, "InvalidBucketName"),
            ("/site/k?list-type=2", 501, "NotImplemented"),
        ] {
            assert_eq!(list_of(target), Err((status, code.to_owned())), "{target}");
        }
        let long = format!("/site?list-type=2&prefix={}", "p".repeat(246));
        assert_eq!(list_of(&long).unwrap_err().0, 400);
        // HEAD on a bucket stays a bucket operation.
        assert_eq!(refused("HEAD /site HTTP/1.1\nHost: n\n\n").0, 501);
    }

    /// A store page for `site`, from (key, size) pairs and common prefixes.
    fn page(entries: &[&str], next: Option<&str>) -> Listing {
        let mut store = bramble_store::Store::boot(
            bramble_store::Config::default(),
            bramble_keys::SecretKey::from_bytes(&[1; 32]).node_id(),
            Vec::new(),
            bramble_state::Time::from_millis(0),
        )
        .unwrap();
        let records = entries
            .iter()
            .map(|k| {
                let kind = b"text/plain";
                let mut value = vec![2];
                value.extend_from_slice(ObjectHash::of(k.as_bytes()).as_bytes());
                value.extend_from_slice(&3u32.to_be_bytes());
                value.push(kind.len() as u8);
                value.extend_from_slice(kind);
                value.push(0);
                bramble_store::IndexRecord {
                    key: [b"store/".as_slice(), k.as_bytes()].concat(),
                    value: Some(value),
                    writer: store.node_id(),
                }
            })
            .collect();
        store.handle(
            bramble_state::Time::from_millis(0),
            bramble_store::Input::Index(records),
        );
        let mut listing = store
            .list(&List {
                prefix: b"site/".to_vec(),
                delimiter: Some(b"/".to_vec()),
                from: Vec::new(),
                limit: 1_000,
            })
            .unwrap();
        listing.next = next.map(|n| n.as_bytes().to_vec());
        listing
    }

    fn body(r: &Response) -> String {
        String::from_utf8(r.body.clone()).unwrap()
    }

    #[test]
    fn a_listing_answers_in_s3s_xml() {
        let l = list_of("/site?list-type=2&delimiter=%2F&max-keys=3").unwrap();
        let req = Request {
            method: Method::List,
            key: l.store().prefix,
            content_type: ContentType::default(),
            list: Some(l),
            length: 0,
            wait: None,
            checksum: None,
            content_sha256: None,
            if_match: None,
            if_none_match: None,
            expect: false,
            keep_alive: true,
        };
        let listing = page(
            &["site/a&b<c>.html", "site/css/x.css", "site/img/y.png"],
            Some("site/z"),
        );
        let r = respond(&req, Answer::Listed(listing));
        assert_eq!(r.status, 200);
        let xml = body(&r);
        let hash = ObjectHash::of(b"site/a&b<c>.html");
        assert!(
            xml.contains(&format!(
                "<Contents><Key>a&amp;b&lt;c&gt;.html</Key><ETag>&quot;{hash}&quot;</ETag>\
                 <Size>3</Size><StorageClass>STANDARD</StorageClass></Contents>"
            )),
            "{xml}"
        );
        assert!(xml.contains(
            "<CommonPrefixes><Prefix>css/</Prefix></CommonPrefixes>\
             <CommonPrefixes><Prefix>img/</Prefix></CommonPrefixes>"
        ));
        assert!(xml.contains("<Name>site</Name><Prefix></Prefix><Delimiter>/</Delimiter>"));
        assert!(xml.contains("<KeyCount>3</KeyCount><IsTruncated>true</IsTruncated>"));
        assert!(xml.contains(&format!(
            "<NextContinuationToken>{}</NextContinuationToken>",
            hex(b"site/z")
        )));
        // A key XML cannot carry: refused unless the keys are percent-encoded.
        let odd = page(&["site/tab\there", "site/\u{80}x"], None);
        let refused = respond(&req, Answer::Listed(odd.clone()));
        assert_eq!(refused.status, 400);
        assert!(body(&refused).contains("encoding-type=url"));
        let mut url = req.clone();
        if let Some(l) = url.list.as_mut() {
            l.url = true;
        }
        let xml = body(&respond(&url, Answer::Listed(odd)));
        assert!(xml.contains("<Key>tab%09here</Key>"), "{xml}");
        assert!(xml.contains("<Key>%C2%80x</Key>"), "{xml}");
        assert!(xml.contains("<EncodingType>url</EncodingType>"));
        assert!(xml.contains("<IsTruncated>false</IsTruncated>"));
        assert!(!xml.contains("NextContinuationToken"));
    }

    #[test]
    fn hex_and_xml_text() {
        assert_eq!(
            unhex(&hex(b"site/\x00\xff")),
            Some(b"site/\x00\xff".to_vec())
        );
        assert_eq!(unhex("ABCD"), None, "lower case only");
        assert_eq!(unhex("abc"), None);
        assert_eq!(
            xml_text("a'\"b".as_bytes()).as_deref(),
            Some("a&apos;&quot;b")
        );
        assert_eq!(xml_text(b"\xff"), None);
        assert_eq!(xml_text("\u{ffff}".as_bytes()), None);
        assert_eq!(xml_text("\u{7f}".as_bytes()), None);
        assert_eq!(xml_text("é/日本".as_bytes()).as_deref(), Some("é/日本"));
        assert_eq!(url_encode(b"a b/c%~"), "a%20b/c%25~");
    }

    proptest! {
        #[test]
        fn no_head_makes_it_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            if let Parsed::Complete(head, _) = parse(&bytes) {
                let _ = request(&head);
            }
        }

        #[test]
        fn any_target_is_taken_or_refused(target in "/[ -~]{0,80}") {
            let text = format!("GET {} HTTP/1.1\r\nHost: n\r\n\r\n", target.replace(' ', "%20"));
            if let Parsed::Complete(head, _) = parse(text.as_bytes())
                && let Ok(r) = request(&head)
            {
                prop_assert!(r.key.len() <= MAX_KEY);
                prop_assert!(valid_bucket(r.key.split(|b| *b == b'/').next().unwrap()));
            }
        }

        /// Any listing query is taken within the bounds or refused, never a panic.
        #[test]
        fn any_listing_query_is_taken_or_refused(query in "[ -~]{0,120}") {
            let target = format!("/site?list-type=2&{}", query.replace(' ', "%20"));
            let text = format!("GET {target} HTTP/1.1\r\nHost: n\r\n\r\n");
            if let Parsed::Complete(head, _) = parse(text.as_bytes())
                && let Ok(r) = request(&head)
                && let Some(l) = &r.list
            {
                let store = l.store();
                prop_assert!(store.prefix.len() <= MAX_KEY);
                prop_assert!(store.from.len() <= MAX_KEY + 1);
                prop_assert!(store.limit <= MAX_PAGE);
                prop_assert!(store.delimiter.is_none_or(|d| (1..=MAX_DELIMITER).contains(&d.len())));
            }
        }

        /// With `encoding-type=url`, any keys make a page of plain ASCII that round-trips.
        #[test]
        fn any_keys_list_in_url_encoding(keys in proptest::collection::btree_set(
            proptest::collection::vec(any::<u8>(), 1..20), 0..12,
        )) {
            let l = list_of("/site?list-type=2&encoding-type=url").unwrap();
            let listing = Listing {
                entries: keys
                    .iter()
                    .map(|k| Listed::Prefix([b"site/".as_slice(), k].concat()))
                    .collect(),
                next: None,
            };
            let req = Request {
                method: Method::List,
                key: l.store().prefix,
                content_type: ContentType::default(),
                list: Some(l),
                length: 0,
                wait: None,
                checksum: None,
                content_sha256: None,
                if_match: None,
                if_none_match: None,
                expect: false,
                keep_alive: true,
            };
            let r = respond(&req, Answer::Listed(listing));
            prop_assert_eq!(r.status, 200);
            prop_assert!(r.body.is_ascii());
            let xml = body(&r);
            for k in &keys {
                let encoded = format!("<Prefix>{}</Prefix>", url_encode(k));
                prop_assert!(xml.contains(&encoded));
                prop_assert_eq!(decode(&url_encode(k)), Some(k.clone()));
            }
        }
    }
}
