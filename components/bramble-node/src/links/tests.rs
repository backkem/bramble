//! karyon's node natively, on `LocalRuntime` with a virtual clock and in-memory connections
//! wrapped in the transport's proof: who links, and who is refused.

use std::collections::BTreeMap;
use std::future::{Future, ready};
use std::pin::{Pin, pin};
use std::sync::Mutex as StdMutex;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use bramble_membership::SecretKey;
use karyon_core::async_runtime::Executor;
use karyon_net::transport::{Transport, TransportListener};
use karyon_net::{ByteStream, Error, Result as NetResult};
use karyon_p2p::{ConnDirection, Node, NodeRef, PeerCandidate, PeerID};
use karyon_wasi::auth::{Authenticated, LinkKey, Settings};
use karyon_wasi::runtime::LocalRuntime;
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf, duplex};

use super::*;

/// The virtual clock: it jumps to the next deadline whenever every task waits.
static NOW: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    NOW.load(Ordering::SeqCst)
}

/// Listeners by endpoint, shared by every node of a test.
#[derive(Clone, Default)]
struct Mem {
    listeners: Arc<StdMutex<BTreeMap<String, mpsc::UnboundedSender<MemStream>>>>,
    ports: Arc<AtomicU64>,
}

struct MemTransport {
    mem: Mem,
    /// This node's address, for the far end's view of a connection it dials.
    ip: [u8; 4],
}

struct MemStream {
    pipe: DuplexStream,
    peer: Endpoint,
    local: Endpoint,
}

impl ByteStream for MemStream {
    fn peer_endpoint(&self) -> Option<Endpoint> {
        Some(self.peer.clone())
    }

    fn local_endpoint(&self) -> Option<Endpoint> {
        Some(self.local.clone())
    }
}

impl AsyncRead for MemStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.pipe).poll_read(cx, buf)
    }
}

impl AsyncWrite for MemStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.pipe).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.pipe).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.pipe).poll_shutdown(cx)
    }
}

struct MemListener {
    accepted: Mutex<mpsc::UnboundedReceiver<MemStream>>,
    local: Endpoint,
}

#[async_trait]
impl TransportListener for MemListener {
    async fn accept(&self) -> NetResult<Box<dyn ByteStream>> {
        match self.accepted.lock().await.recv().await {
            Some(s) => Ok(Box::new(s)),
            None => Err(Error::ConnectionClosed),
        }
    }

    fn local_endpoint(&self) -> NetResult<Endpoint> {
        Ok(self.local.clone())
    }
}

#[async_trait]
impl Transport for MemTransport {
    fn supports(&self, endpoint: &Endpoint) -> bool {
        matches!(endpoint, Endpoint::Tcp(..))
    }

    async fn dial(&self, endpoint: &Endpoint) -> NetResult<Box<dyn ByteStream>> {
        let listener = self
            .mem
            .listeners
            .lock()
            .unwrap()
            .get(&endpoint.to_string())
            .cloned();
        let Some(listener) = listener else {
            return Err(Error::IO(std::io::ErrorKind::ConnectionRefused.into()));
        };
        let port = 40_000 + self.mem.ports.fetch_add(1, Ordering::SeqCst) as u16;
        let me = Endpoint::new_tcp_addr(SocketAddr::from((self.ip, port)));
        let (ours, theirs) = duplex(64 * 1024);
        let _ = listener.send(MemStream {
            pipe: theirs,
            peer: me.clone(),
            local: endpoint.clone(),
        });
        Ok(Box::new(MemStream {
            pipe: ours,
            peer: endpoint.clone(),
            local: me,
        }))
    }

    async fn listen(&self, endpoint: &Endpoint) -> NetResult<Box<dyn TransportListener>> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.mem
            .listeners
            .lock()
            .unwrap()
            .insert(endpoint.to_string(), tx);
        Ok(Box::new(MemListener {
            accepted: Mutex::new(rx),
            local: endpoint.clone(),
        }))
    }
}

fn key(seed: u8) -> SecretKey {
    SecretKey::from_bytes(&[seed; 32])
}

fn endpoint(i: u8) -> Endpoint {
    Endpoint::new_tcp_addr(SocketAddr::from(([10, 0, 0, i], 7000)))
}

fn counter(bytes: &mut [u8]) {
    static N: AtomicU64 = AtomicU64::new(1);
    for b in bytes {
        *b = N.fetch_add(1, Ordering::SeqCst) as u8;
    }
}

/// What a node's sessions and access control said, as lines.
type Log = Arc<StdMutex<Vec<String>>>;

/// A node at `10.0.0.<i>:7000` whose transport proves `proves` and whose karyon handshake
/// claims `claims` (the same key, for an honest node), dialing `dial`.
fn node(
    ex: &Executor,
    mem: &Mem,
    i: u8,
    proves: u8,
    claims: u8,
    dial: Vec<Endpoint>,
    log: &Log,
) -> (NodeRef, Links) {
    let transport = Authenticated::new(
        MemTransport {
            mem: mem.clone(),
            ip: [10, 0, 0, i],
        },
        Settings {
            key: LinkKey::new(key(proves)),
            executor: ex.clone(),
            timeout: Duration::from_secs(HANDSHAKE_SECS),
            random: counter,
            reports: Arc::new(|_| {}),
        },
    );
    let (lines, mut refused) = mpsc::unbounded_channel();
    let transport_identities = transport.identities();
    let admission = Admission {
        identities: transport.identities(),
        lines,
    };
    let refusals = Arc::clone(log);
    ex.spawn(async move {
        while let Some(line) = refused.recv().await {
            refusals.lock().unwrap().push(line);
        }
    })
    .detach();
    let config = karyon_p2p::Config {
        listen_endpoints: vec![endpoint(i)],
        dial_peers: dial,
        handshake_timeout: HANDSHAKE_SECS,
        ping_interval: PING_INTERVAL_SECS,
        ping_timeout: PING_TIMEOUT_SECS,
        max_connect_retries: 1,
        transport: Some(Arc::new(transport)),
        access_control: Arc::new(admission),
        ..karyon_p2p::Config::default()
    };
    let links = Links {
        events: events(log),
        waits: Arc::new(AtomicU64::new(0)),
        identities: transport_identities,
        executor: ex.clone(),
    };
    (
        Node::new(&LinkKey::new(key(claims)).karyon_key(), config, ex.clone()),
        links,
    )
}

/// A glue that keeps each session's ends, and logs when sessions start and end.
fn events(log: &Log) -> Events {
    let log = Arc::clone(log);
    let kept = StdMutex::new(Vec::new());
    Arc::new(move |event| {
        match event {
            Event::Started {
                peer,
                frames,
                close,
                ..
            } => {
                log.lock()
                    .unwrap()
                    .push(format!("started {peer} at {}", now()));
                kept.lock().unwrap().push((frames, close));
            }
            Event::Ended { peer, reason, .. } => {
                log.lock()
                    .unwrap()
                    .push(format!("ended {peer} {reason} at {}", now()));
            }
            _ => {}
        }
        true
    })
}

/// Runs `f` with the runtime's tasks, jumping the clock whenever every task waits.
fn run<F: Future>(rt: &LocalRuntime, f: F) -> F::Output {
    let mut drive = pin!(rt.drive(|deadline| {
        NOW.fetch_max(deadline, Ordering::SeqCst);
        ready(())
    }));
    let mut f = pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..1_000_000 {
        let _ = drive.as_mut().poll(&mut cx);
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
    panic!("no end at {} ns", now());
}

/// Two honest nodes link, each under its own id. A third proves one key but claims, in
/// karyon's handshake, the id of a node that is not there: it is refused, and never linked
/// under either id.
#[test]
fn honest_nodes_link_and_a_peer_claiming_another_nodes_id_is_refused() {
    let rt = LocalRuntime::new(now);
    let ex = Executor::from(rt.runtime_ref());
    let mem = Mem::default();
    let logs: Vec<Log> = (0..3).map(|_| Log::default()).collect();
    let a = node(&ex, &mem, 1, 1, 1, vec![], &logs[0]);
    let b = node(&ex, &mem, 2, 2, 2, vec![endpoint(1)], &logs[1]);
    // Proves key 3, claims key 4's id.
    let c = node(&ex, &mem, 3, 3, 4, vec![endpoint(1)], &logs[2]);
    let peer_events = a.0.register_peer_events();
    let failures = Arc::clone(&logs[0]);
    ex.spawn(async move {
        while let Ok(event) = peer_events.recv().await {
            if let karyon_p2p::PeerEvent::HandshakeFailed(pid) = event {
                failures
                    .lock()
                    .unwrap()
                    .push(format!("handshake-failed {pid:?}"));
            }
        }
    })
    .detach();
    let ex2 = ex.clone();
    run(&rt, async {
        for (n, links) in [&a, &b, &c] {
            let links = links.clone();
            n.attach_protocol(move |peer| Bramble::new(peer, &links))
                .await
                .unwrap();
        }
        a.0.run().await.unwrap();
        b.0.run().await.unwrap();
        c.0.run().await.unwrap();
        ex2.sleep(Duration::from_secs(5)).await;
    });
    let id = |seed: u8| key(seed).node_id().to_string();
    let a_log = logs[0].lock().unwrap().clone();
    let started = |log: &[String], seed: u8| {
        log.iter()
            .any(|l| l.starts_with(&format!("started {}", id(seed))))
    };
    assert!(started(&a_log, 2), "{a_log:?}");
    // karyon refused the claim in its handshake: the certificate proves another id.
    assert!(
        a_log.iter().any(|l| l.starts_with("handshake-failed")),
        "{a_log:?}"
    );
    assert!(
        a_log.iter().all(|l| !l.starts_with("ended")),
        "still linked after five seconds of pings: {a_log:?}"
    );
    assert!(
        !a_log
            .iter()
            .any(|l| l.contains(&id(4)) || l.contains(&id(3))),
        "a never linked the impostor: {a_log:?}"
    );
    assert!(started(&logs[1].lock().unwrap(), 1));
    assert!(
        !logs[2]
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.starts_with("started")),
        "{:?}",
        logs[2]
    );
    // Still linked after five seconds of pings.
    assert_eq!(run(&rt, a.0.peers()), 1);
}

/// The access control holds a claimed id to the one the transport proved on the same
/// connection, whatever karyon's certificate check did.
#[test]
fn the_access_control_refuses_a_claim_the_transport_did_not_prove() {
    let rt = LocalRuntime::new(now);
    let ex = Executor::from(rt.runtime_ref());
    let transport = Authenticated::new(
        MemTransport {
            mem: Mem::default(),
            ip: [10, 0, 0, 9],
        },
        Settings {
            key: LinkKey::new(key(1)),
            executor: ex,
            timeout: Duration::from_secs(1),
            random: counter,
            reports: Arc::new(|_| {}),
        },
    );
    let (lines, mut refused) = mpsc::unbounded_channel();
    let admission = Admission {
        identities: transport.identities(),
        lines,
    };
    let remote = endpoint(7);
    let claimed = PeerID(*key(2).node_id().as_bytes());
    let candidate = PeerCandidate {
        peer_id: &claimed,
        remote_endpoint: &remote,
        negotiated_protocols: &[],
    };
    let action = Action::Connect(ConnDirection::Inbound);
    assert!(!admission.allow(&Subject::Peer(&candidate), action.clone()));
    let line = refused.try_recv().unwrap();
    assert!(line.starts_with("link-refused claimed="), "{line}");
    assert!(line.contains("proved=none"), "{line}");
    // Endpoints alone are the router's business.
    assert!(admission.allow(&Subject::Endpoint(&remote), action));
}
