//! Peer authentication for karyon links: a transport wrapper that proves, on every connection,
//! that each end holds the key of the node id it claims, and hands karyon a certificate of that
//! id so that karyon's own handshake holds the peer to it.
//!
//! # Why a transport does this
//!
//! `karyon_p2p` on wasm adds no TLS: it uses the streams a transport gives it as they are. Its
//! handshake (version messages, protocol negotiation) carries a claimed `PeerID`, and checks
//! that claim only against a certificate the stream returns (`ByteStream::peer_certificates`).
//! [`Authenticated`] wraps any [`Transport`] and runs a short exchange on each new connection,
//! before karyon reads a byte of it:
//!
//! ```text
//!  hello = 0x01 · version (u8, 3) · node id (32) · nonce (32)
//!          · certificate key signature (64) · certificate signature (64)          194 bytes
//!  proof = 0x02 · link proof (64)                                                  65 bytes
//! ```
//!
//! Each end sends its hello as soon as the connection is open, reads the other's, answers it
//! with its proof (`SecretKey::sign_link_proof` over [`proof_message`]: both node ids and both
//! nonces), and checks the other's proof under the node id in the other's hello. An end that
//! holds no key for the id it claims cannot answer the fresh nonce. The two signatures in the
//! hello make the end's **certificate** ([`certificate`]): an X.509 certificate in karyon's
//! shape (`karyon_p2p`'s `peer_cert.rs`), whose key is the node's own key, whose extension
//! holds the node id and the node's signature over the certificate's key, and which the node
//! signs itself. The receiver rebuilds it from the node id and the two signatures (there is one
//! encoding, so nothing is parsed), checks both signatures, and returns it from
//! `peer_certificates`: karyon then refuses a version message that claims another id.
//!
//! A certificate that does not verify would make karyon skip that check silently (it reads such
//! a stream as one without a certificate), so a hello whose signatures do not verify is
//! refused here. For the same reason the transport also records, per remote endpoint, the id
//! it proved there ([`Identities`]); the node's `AccessControl` compares karyon's claimed id with
//! it, so the guarantee does not rest on karyon's certificate path alone.
//!
//! # What it does not protect
//!
//! No encryption, and no integrity after the exchange. Anyone on the path reads every byte, can
//! change, drop or inject bytes after it, or can relay a whole exchange between two honest
//! nodes and then speak on the connection. What it stops: a node that holds no key for a node
//! id, and is not relaying the real holder, cannot open a link as that id.
//!
//! # Connections
//!
//! A dial runs the exchange inside `dial` (karyon bounds a dial by its handshake timeout). An
//! accepted connection runs it in a task of its own, bounded by [`Settings::timeout`], so that a
//! silent peer never holds back the accept loop; `accept` returns the next connection whose
//! exchange succeeded. A connection to this node itself is refused. Every dial's outcome is
//! reported ([`Report`]), so that the embedder can keep its own dialing policy.

use std::collections::BTreeMap;
use std::fmt;
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use async_trait::async_trait;
use bramble_membership::{NodeId, SecretKey};
use karyon_core::async_runtime::{Executor, Task};
use karyon_core::crypto::{KeyPair, KeyPairType, PublicKey};
use karyon_net::transport::{Transport, TransportListener};
use karyon_net::{ByteStream, Endpoint, Error, Result};
use rustls_pki_types::CertificateDer;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, ReadBuf};
use tokio::sync::{Notify, mpsc};

/// The version of the exchange; a hello with another is refused.
pub const VERSION: u8 = 3;
/// The length of a hello.
pub const HELLO_LEN: usize = 1 + 1 + 32 + 32 + 64 + 64;
/// The length of a proof.
pub const PROOF_LEN: usize = 1 + 64;
/// The most accepted connections whose exchange is under way at once; more are closed as
/// they arrive.
pub const MAX_PENDING: usize = 64;

const HELLO: u8 = 0x01;
const PROOF: u8 = 0x02;

// ---- The certificate. ----

/// The DER of a certificate's algorithm: Ed25519 (RFC 8410).
const ED25519: [u8; 7] = [0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70];
/// The issuer and the subject: `CN=bramble`.
const NAME: [u8; 20] = [
    0x30, 0x12, 0x31, 0x10, 0x30, 0x0e, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, 0x07, b'b', b'r', b'a',
    b'm', b'b', b'l', b'e',
];
/// Valid from 1970-01-01 to 9999-12-31 23:59:59 (RFC 5280's "no well-defined expiration"):
/// karyon checks a certificate's validity against the wall clock, which a node does not trust.
const VALIDITY: [u8; 34] = [
    0x30, 0x20, 0x17, 0x0d, b'7', b'0', b'0', b'1', b'0', b'1', b'0', b'0', b'0', b'0', b'0', b'0',
    b'Z', 0x18, 0x0f, b'9', b'9', b'9', b'9', b'1', b'2', b'3', b'1', b'2', b'3', b'5', b'9', b'5',
    b'9', b'Z',
];
/// The length of the certificate's DER.
pub const CERTIFICATE_LEN: usize = 329;

/// The certificate's subject public key info: the node's key (44 bytes).
pub fn key_info(node: &NodeId) -> Vec<u8> {
    let mut out = Vec::with_capacity(44);
    out.extend_from_slice(&[0x30, 0x2a]);
    out.extend_from_slice(&ED25519);
    out.extend_from_slice(&[0x03, 0x21, 0x00]);
    out.extend_from_slice(node.as_bytes());
    out
}

/// The certificate's signed part: version 3, serial 1, Ed25519, `CN=bramble` as issuer and
/// subject, a validity from 1970 to 9999, the node's key, and karyon's peer-id extension (OID `0.0.0.0`, not
/// critical) holding the node id and `key_signature`, the node's signature over
/// [`key_info`]. 251 bytes.
pub fn signed_part(node: &NodeId, key_signature: &[u8; 64]) -> Vec<u8> {
    let mut out = Vec::with_capacity(251);
    out.extend_from_slice(&[0x30, 0x81, 0xf8]);
    out.extend_from_slice(&[0xa0, 0x03, 0x02, 0x01, 0x02]);
    out.extend_from_slice(&[0x02, 0x01, 0x01]);
    out.extend_from_slice(&ED25519);
    out.extend_from_slice(&NAME);
    out.extend_from_slice(&VALIDITY);
    out.extend_from_slice(&NAME);
    out.extend_from_slice(&key_info(node));
    // [3] { SEQUENCE { Extension { OID 0.0.0.0, OCTET STRING { SEQUENCE { id, signature } } } } }
    out.extend_from_slice(&[0xa3, 0x71, 0x30, 0x6f, 0x30, 0x6d]);
    out.extend_from_slice(&[0x06, 0x03, 0x00, 0x00, 0x00]);
    out.extend_from_slice(&[0x04, 0x66, 0x30, 0x64, 0x04, 0x20]);
    out.extend_from_slice(node.as_bytes());
    out.extend_from_slice(&[0x04, 0x40]);
    out.extend_from_slice(key_signature);
    out
}

/// The whole certificate: [`signed_part`], the algorithm, and `signature`, the node's signature
/// over the signed part. [`CERTIFICATE_LEN`] bytes.
pub fn certificate(node: &NodeId, key_signature: &[u8; 64], signature: &[u8; 64]) -> Vec<u8> {
    let mut out = Vec::with_capacity(CERTIFICATE_LEN);
    out.extend_from_slice(&[0x30, 0x82, 0x01, 0x45]);
    out.extend_from_slice(&signed_part(node, key_signature));
    out.extend_from_slice(&ED25519);
    out.extend_from_slice(&[0x03, 0x41, 0x00]);
    out.extend_from_slice(signature);
    out
}

/// Whether both signatures of a certificate verify under `node`, as karyon checks them.
pub fn certificate_verifies(node: &NodeId, key_signature: &[u8; 64], signature: &[u8; 64]) -> bool {
    let Ok(key) = PublicKey::from_bytes(&KeyPairType::Ed25519, node.as_bytes()) else {
        return false;
    };
    key.verify(&key_info(node), key_signature).is_ok()
        && key
            .verify(&signed_part(node, key_signature), signature)
            .is_ok()
}

// ---- The key. ----

/// A node's key as the transport uses it: its id, the two signatures of its certificate, and
/// what makes link proofs.
#[derive(Clone)]
pub struct LinkKey {
    key: SecretKey,
    id: NodeId,
    key_signature: [u8; 64],
    signature: [u8; 64],
}

impl LinkKey {
    /// The transport's view of `key`. Signs the certificate once.
    pub fn new(key: SecretKey) -> LinkKey {
        let id = key.node_id();
        let pair = karyon_key(&key);
        let key_signature = to_signature(&pair.sign(&key_info(&id)));
        let signature = to_signature(&pair.sign(&signed_part(&id, &key_signature)));
        LinkKey {
            key,
            id,
            key_signature,
            signature,
        }
    }

    /// The node id.
    pub fn node_id(&self) -> NodeId {
        self.id
    }

    /// This node's certificate, as the other end of a connection rebuilds it.
    pub fn certificate(&self) -> Vec<u8> {
        certificate(&self.id, &self.key_signature, &self.signature)
    }

    /// The same key as karyon's: `karyon_p2p::Node` runs under it, so node id and `PeerID` are
    /// one (decision D3).
    pub fn karyon_key(&self) -> KeyPair {
        karyon_key(&self.key)
    }
}

fn karyon_key(key: &SecretKey) -> KeyPair {
    // 32 bytes are always a valid Ed25519 secret key.
    KeyPair::from_secret(&KeyPairType::Ed25519, &key.to_bytes())
        .unwrap_or_else(|_| unreachable!("an Ed25519 secret key is 32 bytes"))
}

fn to_signature(bytes: &[u8]) -> [u8; 64] {
    let mut out = [0; 64];
    if let Some(s) = bytes.get(..64) {
        out.copy_from_slice(s);
    }
    out
}

// ---- The exchange. ----

/// One end's hello.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hello {
    /// The node id the end claims.
    pub node: NodeId,
    /// Its fresh challenge for this connection.
    pub nonce: [u8; 32],
    /// Its signature over its certificate's key.
    pub key_signature: [u8; 64],
    /// Its signature over its certificate's signed part.
    pub signature: [u8; 64],
}

impl Hello {
    /// The hello's bytes.
    pub fn encode(&self) -> [u8; HELLO_LEN] {
        let mut out = [0; HELLO_LEN];
        out[0] = HELLO;
        out[1] = VERSION;
        out[2..34].copy_from_slice(self.node.as_bytes());
        out[34..66].copy_from_slice(&self.nonce);
        out[66..130].copy_from_slice(&self.key_signature);
        out[130..194].copy_from_slice(&self.signature);
        out
    }

    /// Reads a hello: exactly what [`encode`](Self::encode) writes for a valid node id and
    /// this [`VERSION`]. Never panics.
    pub fn decode(bytes: &[u8; HELLO_LEN]) -> Option<Hello> {
        let (head, rest) = bytes.split_first_chunk::<2>()?;
        if *head != [HELLO, VERSION] {
            return None;
        }
        let (node, rest) = rest.split_first_chunk::<32>()?;
        let (nonce, rest) = rest.split_first_chunk::<32>()?;
        let (key_signature, signature) = rest.split_first_chunk::<64>()?;
        Some(Hello {
            node: NodeId::from_bytes(*node).ok()?,
            nonce: *nonce,
            key_signature: *key_signature,
            signature: signature.try_into().ok()?,
        })
    }
}

/// The bytes a proof signs: the version, the signer's and the verifier's node ids, the
/// verifier's nonce (the challenge answered) and the signer's own.
///
/// Binding both ids keeps a proof made for one peer from serving towards another, and the
/// verifier's fresh nonce keeps it from being replayed on a later connection.
pub fn proof_message(
    signer: &NodeId,
    verifier: &NodeId,
    verifier_nonce: &[u8; 32],
    signer_nonce: &[u8; 32],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 4 * 32);
    out.push(VERSION);
    out.extend_from_slice(signer.as_bytes());
    out.extend_from_slice(verifier.as_bytes());
    out.extend_from_slice(verifier_nonce);
    out.extend_from_slice(signer_nonce);
    out
}

/// Why a connection was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// The connection failed, or closed, before the exchange was done.
    Connection,
    /// The other end sent something that is not a hello or a proof of this version.
    Malformed,
    /// The other end is this node.
    Myself,
    /// The other end's certificate does not verify under the id it claims.
    Certificate,
    /// The other end's proof does not verify: it does not hold the key of the id it claims.
    Proof,
    /// The exchange took longer than allowed.
    Timeout,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refused::Connection => "connection",
            Refused::Malformed => "malformed",
            Refused::Myself => "myself",
            Refused::Certificate => "certificate",
            Refused::Proof => "proof",
            Refused::Timeout => "timeout",
        })
    }
}

/// What the exchange proved of the other end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proved {
    /// The node id it holds the key of.
    pub node: NodeId,
    /// Its certificate.
    pub certificate: Vec<u8>,
}

/// Runs the exchange on `stream` as `key`, with `nonce` as this end's challenge.
pub async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    key: &LinkKey,
    nonce: [u8; 32],
) -> std::result::Result<Proved, Refused> {
    let ours = Hello {
        node: key.id,
        nonce,
        key_signature: key.key_signature,
        signature: key.signature,
    };
    let io = |_| Refused::Connection;
    stream.write_all(&ours.encode()).await.map_err(io)?;
    stream.flush().await.map_err(io)?;
    let mut bytes = [0; HELLO_LEN];
    stream.read_exact(&mut bytes).await.map_err(io)?;
    let theirs = Hello::decode(&bytes).ok_or(Refused::Malformed)?;
    if theirs.node == key.id {
        return Err(Refused::Myself);
    }
    if !certificate_verifies(&theirs.node, &theirs.key_signature, &theirs.signature) {
        return Err(Refused::Certificate);
    }
    let proof = key.key.sign_link_proof(&proof_message(
        &ours.node,
        &theirs.node,
        &theirs.nonce,
        &ours.nonce,
    ));
    let mut out = [0; PROOF_LEN];
    out[0] = PROOF;
    out[1..].copy_from_slice(&proof);
    stream.write_all(&out).await.map_err(io)?;
    stream.flush().await.map_err(io)?;
    let mut bytes = [0; PROOF_LEN];
    stream.read_exact(&mut bytes).await.map_err(io)?;
    let (&tag, signature) = bytes.split_first().ok_or(Refused::Malformed)?;
    let signature: [u8; 64] = signature.try_into().map_err(|_| Refused::Malformed)?;
    if tag != PROOF {
        return Err(Refused::Malformed);
    }
    let message = proof_message(&theirs.node, &ours.node, &ours.nonce, &theirs.nonce);
    theirs
        .node
        .verify_link_proof(&message, &signature)
        .map_err(|_| Refused::Proof)?;
    Ok(Proved {
        node: theirs.node,
        certificate: certificate(&theirs.node, &theirs.key_signature, &theirs.signature),
    })
}

// ---- The transport. ----

/// What [`Authenticated`] tells its embedder.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Report {
    /// A dial of `to` ended: the node proved there, or why there is none.
    Dialed {
        /// The endpoint dialed.
        to: Endpoint,
        /// The node proved at the other end, or why the dial failed.
        outcome: std::result::Result<NodeId, Refused>,
    },
    /// A listener's own socket failed; it accepts nothing more.
    ListenFailed(String),
}

/// Where reports go.
pub type Reports = Arc<dyn Fn(Report) + Send + Sync>;

/// How [`Authenticated`] runs.
#[derive(Clone)]
pub struct Settings {
    /// This node's key.
    pub key: LinkKey,
    /// Runs the accepted connections' exchanges and their timeouts.
    pub executor: Executor,
    /// The longest an accepted connection's exchange may take.
    pub timeout: Duration,
    /// Fills a fresh nonce.
    pub random: fn(&mut [u8]),
    /// Where dial outcomes and listener failures go.
    pub reports: Reports,
}

struct Shared {
    settings: Settings,
    proven: Mutex<BTreeMap<String, Open>>,
    next: AtomicU64,
}

/// One open connection, as the transport keeps it by remote endpoint.
struct Open {
    node: NodeId,
    serial: u64,
    written: Arc<Written>,
}

impl Shared {
    fn proven(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Open>> {
        self.proven.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs the exchange on `stream`, and wraps it.
    async fn authenticate(
        self: &Arc<Self>,
        mut stream: Box<dyn ByteStream>,
    ) -> std::result::Result<AuthStream, Refused> {
        let mut nonce = [0; 32];
        (self.settings.random)(&mut nonce);
        let proved = exchange(&mut stream, &self.settings.key, nonce).await?;
        let remote = stream.peer_endpoint().ok_or(Refused::Connection)?;
        let serial = self.next.fetch_add(1, Ordering::Relaxed);
        let written = Arc::new(Written::default());
        self.proven().insert(
            remote.to_string(),
            Open {
                node: proved.node,
                serial,
                written: Arc::clone(&written),
            },
        );
        Ok(AuthStream {
            inner: stream,
            written,
            certificate: CertificateDer::from(proved.certificate),
            entry: Entry {
                shared: Arc::clone(self),
                remote: remote.to_string(),
                node: proved.node,
                serial,
            },
        })
    }
}

/// Wraps a [`Transport`] with the exchange. See the module docs.
#[derive(Clone)]
pub struct Authenticated<T> {
    inner: Arc<T>,
    shared: Arc<Shared>,
}

impl<T: Transport> Authenticated<T> {
    /// `inner`, authenticated as `settings` say.
    pub fn new(inner: T, settings: Settings) -> Authenticated<T> {
        Authenticated {
            inner: Arc::new(inner),
            shared: Arc::new(Shared {
                settings,
                proven: Mutex::new(BTreeMap::new()),
                next: AtomicU64::new(0),
            }),
        }
    }

    /// What this transport proved, by remote endpoint, while the connections are open.
    pub fn identities(&self) -> Identities {
        Identities {
            shared: Arc::clone(&self.shared),
        }
    }
}

/// The node ids a transport proved, by the remote endpoint of each open connection.
#[derive(Clone)]
pub struct Identities {
    shared: Arc<Shared>,
}

impl Identities {
    /// The node proved on the open connection with this remote endpoint, if any (the latest,
    /// if several).
    pub fn at(&self, remote: &Endpoint) -> Option<NodeId> {
        self.shared
            .proven()
            .get(&remote.to_string())
            .map(|open| open.node)
    }

    /// How many bytes karyon has written so far on the open connection with this remote
    /// endpoint (the latest, if several), the exchange's included.
    pub fn written(&self, remote: &Endpoint) -> Option<Arc<Written>> {
        self.shared
            .proven()
            .get(&remote.to_string())
            .map(|open| Arc::clone(&open.written))
    }
}

/// The bytes written on one connection, counted as the stream takes them, and a way to wait
/// for a count. A sender that knows how many bytes it handed karyon can tell from it how far
/// karyon's writer has got: karyon queues messages before its writer and says nothing of it.
#[derive(Default)]
pub struct Written {
    bytes: AtomicU64,
    more: Notify,
}

impl Written {
    /// The bytes written so far.
    pub fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Acquire)
    }

    /// Waits until at least `bytes` have been written.
    pub async fn reached(&self, bytes: u64) {
        loop {
            let mut more = pin!(self.more.notified());
            more.as_mut().enable();
            if self.bytes() >= bytes {
                return;
            }
            more.await;
        }
    }

    fn add(&self, n: usize) {
        self.bytes
            .fetch_add(u64::try_from(n).unwrap_or(u64::MAX), Ordering::Release);
        self.more.notify_waiters();
    }
}

/// Reports a dial's end exactly once, also when the dial is dropped (karyon's timeout).
struct DialGuard {
    to: Endpoint,
    reports: Reports,
    done: bool,
}

impl DialGuard {
    fn end(&mut self, outcome: std::result::Result<NodeId, Refused>) {
        if !self.done {
            self.done = true;
            (self.reports)(Report::Dialed {
                to: self.to.clone(),
                outcome,
            });
        }
    }
}

impl Drop for DialGuard {
    fn drop(&mut self) {
        self.end(Err(Refused::Timeout));
    }
}

#[async_trait]
impl<T: Transport + 'static> Transport for Authenticated<T> {
    fn supports(&self, endpoint: &Endpoint) -> bool {
        self.inner.supports(endpoint)
    }

    async fn dial(&self, endpoint: &Endpoint) -> Result<Box<dyn ByteStream>> {
        let mut guard = DialGuard {
            to: endpoint.clone(),
            reports: Arc::clone(&self.shared.settings.reports),
            done: false,
        };
        let stream = match self.inner.dial(endpoint).await {
            Ok(stream) => stream,
            Err(e) => {
                guard.end(Err(Refused::Connection));
                return Err(e);
            }
        };
        match self.shared.authenticate(stream).await {
            Ok(stream) => {
                guard.end(Ok(stream.entry.node));
                Ok(Box::new(stream))
            }
            Err(refused) => {
                guard.end(Err(refused));
                Err(refused_error(refused))
            }
        }
    }

    async fn listen(&self, endpoint: &Endpoint) -> Result<Box<dyn TransportListener>> {
        let inner = self.inner.listen(endpoint).await?;
        let local = inner.local_endpoint()?;
        let (ready, accepted) = mpsc::channel(MAX_PENDING);
        let shared = Arc::clone(&self.shared);
        let executor = shared.settings.executor.clone();
        let task = executor.spawn(accept_loop(inner, shared, ready));
        Ok(Box::new(AuthListener {
            accepted: tokio::sync::Mutex::new(accepted),
            local,
            _task: task,
        }))
    }
}

fn refused_error(refused: Refused) -> Error {
    Error::IO(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("link refused: {refused}"),
    ))
}

/// Accepts raw connections and runs each one's exchange in a task of its own, at most
/// [`MAX_PENDING`] at once; hands the authenticated ones to `accept`.
async fn accept_loop(
    inner: Box<dyn TransportListener>,
    shared: Arc<Shared>,
    ready: mpsc::Sender<Box<dyn ByteStream>>,
) {
    let pending = Arc::new(AtomicUsize::new(0));
    loop {
        let stream = match inner.accept().await {
            Ok(stream) => stream,
            Err(e) => {
                (shared.settings.reports)(Report::ListenFailed(e.to_string()));
                return;
            }
        };
        if pending.load(Ordering::Relaxed) >= MAX_PENDING {
            continue; // dropped: closed
        }
        pending.fetch_add(1, Ordering::Relaxed);
        let (shared, ready, pending) = (Arc::clone(&shared), ready.clone(), Arc::clone(&pending));
        let executor = shared.settings.executor.clone();
        executor
            .clone()
            .spawn(async move {
                let timeout = shared.settings.timeout;
                let done = executor.timeout(timeout, shared.authenticate(stream)).await;
                pending.fetch_sub(1, Ordering::Relaxed);
                if let Ok(Ok(stream)) = done {
                    let _ = ready.send(Box::new(stream)).await;
                }
            })
            .detach();
    }
}

struct AuthListener {
    accepted: tokio::sync::Mutex<mpsc::Receiver<Box<dyn ByteStream>>>,
    local: Endpoint,
    /// The accept loop; dropping the listener stops it.
    _task: Task<()>,
}

#[async_trait]
impl TransportListener for AuthListener {
    async fn accept(&self) -> Result<Box<dyn ByteStream>> {
        match self.accepted.lock().await.recv().await {
            Some(stream) => Ok(stream),
            // The socket failed (reported): accept nothing more, and never return at once, as
            // karyon's accept loop would call again without waiting.
            None => std::future::pending().await,
        }
    }

    fn local_endpoint(&self) -> Result<Endpoint> {
        Ok(self.local.clone())
    }
}

/// The record of one open connection's proven node; removed with the connection.
struct Entry {
    shared: Arc<Shared>,
    remote: String,
    node: NodeId,
    serial: u64,
}

impl Drop for Entry {
    fn drop(&mut self) {
        let mut proven = self.shared.proven();
        if proven
            .get(&self.remote)
            .is_some_and(|open| open.serial == self.serial)
        {
            proven.remove(&self.remote);
        }
    }
}

/// An authenticated connection: the inner stream, and the certificate its exchange proved.
struct AuthStream {
    inner: Box<dyn ByteStream>,
    written: Arc<Written>,
    certificate: CertificateDer<'static>,
    entry: Entry,
}

impl ByteStream for AuthStream {
    fn peer_endpoint(&self) -> Option<Endpoint> {
        self.inner.peer_endpoint()
    }

    fn local_endpoint(&self) -> Option<Endpoint> {
        self.inner.local_endpoint()
    }

    fn peer_certificates(&self) -> Option<Vec<CertificateDer<'static>>> {
        Some(vec![self.certificate.clone()])
    }
}

impl AsyncRead for AuthStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for AuthStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let done = Pin::new(&mut self.inner).poll_write(cx, buf);
        if let Poll::Ready(Ok(n)) = &done {
            self.written.add(*n);
        }
        done
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests;
