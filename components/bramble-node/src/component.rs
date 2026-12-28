//! The glue: exports `wasi:cli/run@0.3.0`, runs the [`Host`] on karyon (`LocalRuntime`,
//! `WasiTcp` and `karyon_net` framing) and carries out its effects. Compiled for wasm only.
//!
//! One component-model task. `run` polls, together: the runtime's driver with the node's main
//! loop (a karyon task), the printer that writes event lines to stdout, and stdout itself. The
//! main loop waits for whatever comes first: something from a connection, the listener or stdin
//! (each a karyon task that reports on one channel), or the host's next deadline.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::collections::BTreeMap;
use std::future::{IntoFuture as _, poll_fn};
use std::net::SocketAddr;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::Poll;
use std::time::Duration;

use bramble_gossip::Time;
use bramble_keys::NodeId;
use bramble_store::ObjectHash;
use karyon_core::async_runtime::{Executor, Task};
use karyon_core::async_util::{Either, select};
use karyon_net::{Addr, Endpoint};
use karyon_p2p::{DiscoveryRef, NodeRef, PeerEvent};
use karyon_wasi::auth::{Authenticated, LinkKey, Refused, Report, Reports, Settings};
use karyon_wasi::runtime::LocalRuntime;
use karyon_wasi::transport::WasiTcp;
use tokio::sync::{mpsc, oneshot};
use wasip3::clocks::{monotonic_clock, system_clock};
use wasip3::sockets::types::{
    IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress, TcpSocket,
};
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

use crate::apphost;
use crate::clients::{ClientId, MAX_CLIENTS};
use crate::config::MAX_PEERS;
use crate::config::NodeConfig;
use crate::host::Dialed;
use crate::ingress::Door;
use crate::lan::{self, Heard};
use crate::lines::{MAX_LINE, event_line};
use crate::links::{self, Admission, Bramble, Dials, Event, Events, Links};
use crate::store::{Change, Entropy, ObjectDisk, Records, StateStore, StoreError};
use crate::tunnels::{
    Allow, TunnelChange, TunnelEvent, TunnelOp, TunnelPage, TunnelPhase, TunnelState,
};
use crate::{Effect, Host};

/// Bindings for what `wasip3` does not cover: `wasi:config/store`, `bramble:node/state` and
/// `bramble:node/objects` (world `bramble:node/node`, `wit/` at the root).
mod bindings {
    wit_bindgen::generate!({
        world: "bramble:node/node@0.1.0",
        path: "../../wit",
        generate_all,
    });
}

use bindings::bramble::node::{discovery, fabric, objects, state};
use bindings::wasi::config::store;

struct Node;

impl wasip3::exports::cli::run::Guest for Node {
    async fn run() -> Result<(), ()> {
        let (stdout, stdout_reader) = wasip3::wit_stream::new::<u8>();
        let (lines, lines_rx) = mpsc::unbounded_channel();
        let (stop, stopped) = oneshot::channel();
        let runtime = LocalRuntime::new(monotonic_clock::now);
        let executor = Executor::from(runtime.runtime_ref());
        let body = {
            let executor = executor.clone();
            let lines = lines.clone();
            async move {
                let main = serve(executor.clone(), lines);
                executor
                    .spawn(main)
                    .await
                    .map_err(|e| format!("the node's task: {e}"))?
            }
        };
        let main = async move {
            let drive = runtime.drive(monotonic_clock::wait_until);
            let result = match select(drive, body).await {
                Either::Right(result) => result,
                Either::Left(()) => Err("the runtime's driver stopped".to_owned()),
            };
            if let Err(reason) = &result {
                let _ = lines.send(event_line("error", &[("reason", reason.clone())]));
            }
            // Every line is queued by now; the printer writes them and ends stdout.
            let _ = stop.send(());
            result
        };
        let (result, (), _) = join3(
            main,
            print(lines_rx, stopped, stdout),
            wasip3::cli::stdout::write_via_stream(stdout_reader).into_future(),
        )
        .await;
        result.map_err(|_| ())
    }
}

wasip3::cli::command::export!(Node);

/// What the node's tasks report to its main loop.
enum Io {
    /// What a karyon session said ([`links::Bramble`]).
    Session(Event),
    /// karyon's peer events: a peer left its pool, or a connection failed its handshake.
    Peer(PeerEvent),
    /// The transport: how a dial ended, or that a listener failed.
    Report(Report),
    Line(String),
    Failed(String),
    /// The store interface accepted a connection.
    ClientAccepted(TcpSocket, SocketAddr),
    /// Bytes a client sent, read as the host asked.
    ClientBytes(ClientId, Vec<u8>),
    /// The client sent its FIN, or reading failed.
    ClientEof(ClientId),
    /// One write to the client is done.
    ClientWritten(ClientId),
    /// A write to the client failed.
    ClientBroken(ClientId),
    /// The client's task ended after a close.
    ClientDone(ClientId),
    /// The layer 7 router's out side accepted a connection from a device of the box's own.
    ForwardAccepted(TcpSocket, SocketAddr),
    /// The out side's listener for this box's apps accepted a connection (decision 0075).
    ForwardAppAccepted(TcpSocket, SocketAddr),
    /// The layer 7 router accepted a connection.
    IngressAccepted(Door, TcpSocket, SocketAddr),
    /// A connection the router asked for is up.
    ClientConnected(ClientId, TcpSocket),
    /// A connection the router asked for could not be made.
    ClientConnectFailed(ClientId),
    /// The fabric answered a replica's start.
    ReplicaStarted(String, Result<(), String>),
    /// The fabric's replicas on this box.
    Replicas(Result<Vec<(String, apphost::Phase)>, String>),
    /// The fabric answered an image's hand-over.
    ImageSupplied(String, Result<(), String>),
    /// What the box's router said happened to its tunnels.
    TunnelEvents(Result<TunnelPage, String>),
    /// The box's router's tunnels now.
    Tunnels(Result<Vec<TunnelState>, String>),
    /// The names the box's front said it holds, as `(LAN name, held name)`.
    FrontEvents(Result<Vec<(String, String)>, String>),
    /// The boxes heard on the LAN changed (decision 0054), or the provider failed.
    Lan(Result<Vec<lan::Change>, String>),
    /// The sign-in device answered a call (its status and body), or why it did not.
    SignInAnswered(u64, Result<(u16, Vec<u8>), String>),
}

/// What a client's task is asked to read.
enum Grant {
    /// The next bytes, up to this many.
    Read(u32),
    /// Nothing more for the host: read and drop what comes until the client's FIN.
    Linger,
}

/// What a client's task is asked to write.
enum Out {
    Write(Vec<u8>),
    /// Our FIN, once everything before it is written.
    Close,
}

/// One client connection of the store interface, in the glue.
struct ClientWire {
    grants: mpsc::UnboundedSender<Grant>,
    outs: mpsc::UnboundedSender<Out>,
    /// Dropping it drops the connection.
    _task: Task<()>,
}

/// How long a closed client connection still reads and drops what the client sends, so that
/// its answer is read rather than reset by a stack that finds unread bytes at the close.
const LINGER: Duration = Duration::from_secs(2);
/// How long a node that stops waits for the answers it gave its clients to be written.
const FLUSH: Duration = Duration::from_secs(1);

/// A karyon session's side in the glue: where its frames go, and how to end it.
struct Session {
    serial: u64,
    /// At most [`WINDOW`] frames, since the host hands over no more until the glue reports
    /// one taken.
    frames: mpsc::Sender<Vec<u8>>,
    close: Option<oneshot::Sender<()>>,
}

/// Starts the node's links: karyon's node, under the node's key, on `WasiTcp` with the
/// transport's proof of node ids; its protocol, its discovery fed by the host and its access
/// control. Returns the node (it runs while it is kept) and where the host's dials go. Given the
/// node's key and the host's boot dials, not the host: the host is not shared across an await.
async fn start_links(
    executor: &Executor,
    secret: bramble_keys::SecretKey,
    boot_dials: Vec<SocketAddr>,
    listen: &[SocketAddr],
    io: &mpsc::UnboundedSender<Io>,
    lines: &Lines,
    waits: &Arc<AtomicU64>,
) -> Result<(NodeRef, mpsc::UnboundedSender<SocketAddr>), String> {
    let key = LinkKey::new(secret);
    let reports: Reports = {
        let io = io.clone();
        Arc::new(move |report| {
            let _ = io.send(Io::Report(report));
        })
    };
    let transport = Authenticated::new(
        WasiTcp,
        Settings {
            key: key.clone(),
            executor: executor.clone(),
            timeout: Duration::from_secs(links::HANDSHAKE_SECS),
            random: fill_random,
            reports,
        },
    );
    let identities = transport.identities();
    let admission = Admission {
        identities: identities.clone(),
        lines: lines.clone(),
    };
    let config = karyon_p2p::Config {
        listen_endpoints: listen.iter().map(|a| Endpoint::new_tcp_addr(*a)).collect(),
        dial_peers: boot_dials.into_iter().map(Endpoint::new_tcp_addr).collect(),
        handshake_timeout: links::HANDSHAKE_SECS,
        ping_interval: links::PING_INTERVAL_SECS,
        ping_timeout: links::PING_TIMEOUT_SECS,
        // The host dials again, with its own backoff, whatever failed.
        max_connect_retries: 1,
        inbound_slots: MAX_PEERS,
        outbound_slots: MAX_PEERS,
        transport: Some(Arc::new(transport)),
        access_control: Arc::new(admission),
        ..karyon_p2p::Config::default()
    };
    let (dials, ask) = Dials::new();
    let dials: DiscoveryRef = Arc::new(dials);
    let node =
        karyon_p2p::Node::with_discovery(&key.karyon_key(), config, |_| dials, executor.clone());
    let events: Events = {
        let io = io.clone();
        Arc::new(move |event| io.send(Io::Session(event)).is_ok())
    };
    let links = Links {
        events,
        waits: Arc::clone(waits),
        identities,
        executor: executor.clone(),
    };
    node.attach_protocol(move |peer| Bramble::new(peer, &links))
        .await
        .map_err(|e| format!("links: {e}"))?;
    node.run().await.map_err(|e| format!("links: {e}"))?;
    Ok((node, ask))
}

/// `wasi:random`, for the transport's nonces.
fn fill_random(bytes: &mut [u8]) {
    WasiEntropy.fill(bytes);
}

type Lines = mpsc::UnboundedSender<String>;

/// The node's main loop: reads the config, listens, boots the host, and feeds it until it
/// stops. Returns only on an error.
async fn serve(executor: Executor, lines: Lines) -> Result<(), String> {
    let pairs = store::get_all().map_err(|e| format!("config: {e:?}"))?;
    let mut config = NodeConfig::from_config(pairs).map_err(|e| e.to_string())?;
    // Images by reference (decision 0070): a box with an app network whose fabric may supply
    // states it in its facts, having let go of what the fabric kept for it before this boot.
    if config.net_transit.is_some() && fabric::may_supply() {
        config.runs_images = true;
        for image in fabric::images().unwrap_or_default() {
            let _ = fabric::release_image(&image);
        }
    }
    let (io, mut inbox) = mpsc::unbounded_channel();
    let _reading = executor.spawn(stdin(io.clone()));
    // The listening socket is kept for the node's life, beside the task that accepts on it.
    let _serving = match config.http {
        None => None,
        Some(at) => {
            let (socket, incoming, local) =
                listen_http(at).map_err(|e| format!("listen on {at}: {e}"))?;
            let _ = lines.send(event_line(
                "listening",
                &[("address", local.to_string()), ("for", "http".to_owned())],
            ));
            let accepted = |socket, remote| Io::ClientAccepted(socket, remote);
            Some((
                socket,
                executor.spawn(accept_clients(incoming, io.clone(), accepted)),
            ))
        }
    };
    // The store interface again, at the node's address on its system segment, for the workbench
    // (decision 0104): the listener above is IPv6's.
    let _bench_store = match (&config.workbench, config.http, config.http_out) {
        (Some(_), Some(http), Some(out)) => {
            let at = SocketAddr::new((*out.ip()).into(), http.port());
            let (socket, incoming, local) =
                listen_http(at).map_err(|e| format!("listen on {at}: {e}"))?;
            let _ = lines.send(event_line(
                "listening",
                &[
                    ("address", local.to_string()),
                    ("for", "http-workbench".to_owned()),
                ],
            ));
            let accepted = |socket, remote| Io::ClientAccepted(socket, remote);
            Some((
                socket,
                executor.spawn(accept_clients(incoming, io.clone(), accepted)),
            ))
        }
        _ => None,
    };
    let _routing = match config.ingress {
        None => None,
        Some(at) => {
            let (socket, incoming, local) =
                listen_http(at).map_err(|e| format!("listen on {at}: {e}"))?;
            let _ = lines.send(event_line(
                "listening",
                &[
                    ("address", local.to_string()),
                    ("for", "ingress".to_owned()),
                ],
            ));
            let accepted = |socket, remote| Io::IngressAccepted(Door::Lan, socket, remote);
            Some((
                socket,
                executor.spawn(accept_clients(incoming, io.clone(), accepted)),
            ))
        }
    };
    // The layer 7 router's second listener, which the box's router leads a port of the machine's
    // loopback to (decision 0092).
    let _loopback = match config.ingress_loopback {
        None => None,
        Some(at) => {
            let at = SocketAddr::V4(at);
            let (socket, incoming, local) =
                listen_http(at).map_err(|e| format!("listen on {at}: {e}"))?;
            let _ = lines.send(event_line(
                "listening",
                &[
                    ("address", local.to_string()),
                    ("for", "ingress-loopback".to_owned()),
                ],
            ));
            let accepted = |socket, remote| Io::IngressAccepted(Door::Loopback, socket, remote);
            Some((
                socket,
                executor.spawn(accept_clients(incoming, io.clone(), accepted)),
            ))
        }
    };
    // The layer 7 router's out side, on the node's address on its system segment only
    // (decision 0067).
    let _out_side = match config.http_out {
        None => None,
        Some(at) => {
            let at = SocketAddr::V4(at);
            let (socket, incoming, local) =
                listen_http(at).map_err(|e| format!("listen on {at}: {e}"))?;
            let _ = lines.send(event_line(
                "listening",
                &[
                    ("address", local.to_string()),
                    ("for", "http-out".to_owned()),
                ],
            ));
            let accepted = |socket, remote| Io::ForwardAccepted(socket, remote);
            Some((
                socket,
                executor.spawn(accept_clients(incoming, io.clone(), accepted)),
            ))
        }
    };
    // Its listener for this box's apps, on the node's LAN address, only while some out rule
    // names an app (decision 0075).
    let _out_for_apps = match config.out_for_apps() {
        None => None,
        Some(at) => {
            let (socket, incoming, local) =
                listen_http(at).map_err(|e| format!("listen on {at}: {e}"))?;
            let _ = lines.send(event_line(
                "listening",
                &[
                    ("address", local.to_string()),
                    ("for", "http-out-apps".to_owned()),
                ],
            ));
            let accepted = |socket, remote| Io::ForwardAppAccepted(socket, remote);
            Some((
                socket,
                executor.spawn(accept_clients(incoming, io.clone(), accepted)),
            ))
        }
    };

    // Links on the LAN, and on the system network too if the host gave the box an address
    // there (decision 0019).
    let discovery_on = config.discovery;
    let mut listen = vec![config.listen];
    listen.extend(config.system.map(SocketAddr::V6));
    let (mut host, effects) =
        Host::boot(config, WasiState, WasiObjects, WasiEntropy, wall_ms, now())
            .map_err(|e| e.to_string())?;
    let waits = Arc::new(AtomicU64::new(0));
    let (key, boot_dials) = (host.secret_key().clone(), host.boot_dials());
    let (node, dials) =
        start_links(&executor, key, boot_dials, &listen, &io, &lines, &waits).await?;
    for (i, at) in listen.iter().enumerate() {
        let mut fields = vec![("address", at.to_string())];
        if i > 0 {
            fields.push(("for", "system".to_owned()));
        }
        let _ = lines.send(event_line("listening", &fields));
    }
    let peer_events = node.register_peer_events();
    let removed = io.clone();
    let _following_peers = executor.spawn(async move {
        while let Ok(event) = peer_events.recv().await {
            if removed.send(Io::Peer(event)).is_err() {
                return;
            }
        }
    });
    let mut glue = Glue {
        executor: executor.clone(),
        node,
        ending: None,
        io,
        lines,
        sessions: BTreeMap::new(),
        ended: BTreeMap::new(),
        dials,
        clients: BTreeMap::new(),
        closing: BTreeMap::new(),
        connecting: BTreeMap::new(),
        waits,
        following: None,
        following_front: None,
        front_cursor: Arc::new(AtomicU64::new(0)),
    };
    // The box's LAN (decision 0054): a follower of what the provider hears, kept for the node's
    // life, and what the box says, announced again whenever it changes.
    let _following_lan =
        discovery_on.then(|| executor.spawn(follow_lan(executor.clone(), glue.io.clone())));
    let mut advertised: Option<lan::Advert> = None;
    if let Err(reason) = glue.apply(effects) {
        glue.flush(&mut inbox).await;
        return Err(reason);
    }
    loop {
        if discovery_on {
            advertise(&executor, &glue.io, &host, &mut advertised);
        }
        let event = match host.next_deadline() {
            None => inbox.recv().await,
            Some(at) => {
                let wait = at
                    .as_millis()
                    .saturating_mul(1_000_000)
                    .saturating_sub(monotonic_clock::now());
                match select(inbox.recv(), executor.sleep(Duration::from_nanos(wait))).await {
                    Either::Left(event) => event,
                    Either::Right(()) => None,
                }
            }
        };
        let now = now();
        let effects = match event {
            None => host.tick(now),
            Some(Io::Session(event)) => glue.session(&mut host, now, event),
            Some(Io::Peer(PeerEvent::Removed(pid))) => match NodeId::from_bytes(pid.0) {
                // A session of an earlier connection; the peer has a newer one.
                Ok(peer) if glue.sessions.contains_key(&peer) => Vec::new(),
                Ok(peer) => {
                    let reason = glue.ended.remove(&peer).unwrap_or("session ended");
                    host.link_down(now, peer, reason)
                }
                Err(_) => Vec::new(),
            },
            Some(Io::Peer(PeerEvent::HandshakeFailed(pid))) => {
                let peer = pid
                    .and_then(|p| NodeId::from_bytes(p.0).ok())
                    .map_or_else(|| "?".to_owned(), |n| n.to_string());
                vec![Effect::Print(event_line(
                    "link-refused",
                    &[("peer", peer), ("reason", "handshake".to_owned())],
                ))]
            }
            Some(Io::Peer(_)) => Vec::new(),
            Some(Io::Report(Report::Dialed { to, outcome })) => match socket_addr(&to) {
                Some(to) => {
                    let outcome = match outcome {
                        Ok(node) => Dialed::Proved(node),
                        Err(Refused::Myself) => Dialed::Myself,
                        Err(_) => Dialed::Failed,
                    };
                    host.dialed(now, to, outcome)
                }
                None => Vec::new(),
            },
            Some(Io::Report(Report::ListenFailed(reason))) => {
                return Err(format!("links: accept: {reason}"));
            }
            Some(Io::Report(_)) => Vec::new(),
            // The glue answers `memory` itself: only it can see the component's memory.
            Some(Io::Line(line)) if line.trim() == "memory" => vec![Effect::Print(event_line(
                "memory",
                &[
                    ("bytes", memory_bytes().to_string()),
                    (
                        "receive-waits",
                        glue.waits.load(Ordering::Relaxed).to_string(),
                    ),
                ],
            ))],
            Some(Io::Line(line)) => {
                let effects = host.line(now, &line);
                // A line that held an owner secret was refused; overwritten, best effort.
                if line.contains("BRAMBLE-OWNER-SECRET") {
                    let mut bytes = line.into_bytes();
                    bytes.fill(0);
                    std::hint::black_box(&bytes);
                }
                effects
            }
            Some(Io::Failed(reason)) => return Err(reason),
            Some(Io::ClientAccepted(socket, remote)) => {
                let (client, effects) = host.client_accepted(now, remote);
                glue.open_client(client, socket);
                effects
            }
            Some(Io::ClientBytes(client, bytes)) => host.client_bytes(now, client, &bytes),
            Some(Io::ClientEof(client)) => host.client_eof(now, client),
            Some(Io::ClientWritten(client)) => host.client_written(now, client),
            Some(Io::ClientBroken(client)) => host.client_gone(now, client),
            Some(Io::ClientDone(client)) => {
                glue.closing.remove(&client);
                Vec::new()
            }
            Some(Io::IngressAccepted(door, socket, remote)) => {
                let (client, effects) = host.ingress_accepted(now, door, remote);
                glue.open_client(client, socket);
                effects
            }
            Some(Io::ForwardAccepted(socket, remote)) => {
                let (client, effects) = host.forward_accepted(now, remote);
                glue.open_client(client, socket);
                effects
            }
            Some(Io::ForwardAppAccepted(socket, remote)) => {
                let (client, effects) = host.forward_app_accepted(now, remote);
                glue.open_client(client, socket);
                effects
            }
            Some(Io::ClientConnected(client, socket)) => {
                // Only a connection still wanted: one given up was dropped from `connecting`.
                if glue.connecting.remove(&client).is_some() {
                    glue.open_client(client, socket);
                    host.client_connected(now, client)
                } else {
                    Vec::new()
                }
            }
            Some(Io::ClientConnectFailed(client)) => {
                if glue.connecting.remove(&client).is_some() {
                    host.client_connect_failed(now, client)
                } else {
                    Vec::new()
                }
            }
            Some(Io::ReplicaStarted(name, result)) => host.replica_started(now, &name, result),
            Some(Io::Replicas(listed)) => host.replicas_polled(now, listed),
            Some(Io::ImageSupplied(image, result)) => host.image_supplied(now, &image, result),
            Some(Io::TunnelEvents(page)) => host.tunnel_events(now, page),
            Some(Io::Tunnels(list)) => host.tunnels_listed(now, list),
            Some(Io::SignInAnswered(id, answered)) => host.sign_in_answered(now, id, answered),
            Some(Io::FrontEvents(page)) => host.front_events(now, page),
            Some(Io::Lan(Ok(changes))) => host.lan_changes(now, changes),
            Some(Io::Lan(Err(reason))) => vec![Effect::Print(event_line(
                "lan-failed",
                &[("reason", reason)],
            ))],
        };
        if let Err(reason) = glue.apply(effects) {
            glue.flush(&mut inbox).await;
            return Err(reason);
        }
    }
}

/// The glue's side of every connection, and how to reach the main loop and stdout.
struct Glue {
    executor: Executor,
    /// karyon's node: it runs while it is kept.
    node: NodeRef,
    /// Its end, once the host closed its links.
    ending: Option<Task<()>>,
    io: mpsc::UnboundedSender<Io>,
    lines: Lines,
    /// The current karyon session of each peer.
    sessions: BTreeMap<NodeId, Session>,
    /// Why each peer's last session ended, until karyon says the peer left its pool.
    ended: BTreeMap<NodeId, &'static str>,
    /// Where the host's dials go: karyon's discovery.
    dials: mpsc::UnboundedSender<SocketAddr>,
    /// The store interface's connections the host knows.
    clients: BTreeMap<ClientId, ClientWire>,
    /// Connections the host closed, until their tasks end.
    closing: BTreeMap<ClientId, ClientWire>,
    /// Connections the layer 7 router asked for, while they are being made.
    connecting: BTreeMap<ClientId, Task<()>>,
    /// How often a connection's reader found its frames all unhandled and waited.
    waits: Arc<AtomicU64>,
    /// The task that follows the router's tunnel events, from the first tunnel on.
    following: Option<Task<()>>,
    /// The task that follows what the box's front says it holds, while the box has one.
    following_front: Option<Task<()>>,
    /// Where that follower read up to: the front's events are numbered across its lives.
    front_cursor: Arc<AtomicU64>,
}

impl Glue {
    /// Carries out the host's effects, in order.
    fn apply(&mut self, effects: Vec<Effect>) -> Result<(), String> {
        for effect in effects {
            match effect {
                Effect::Dial { to } => {
                    let _ = self.dials.send(to);
                }
                Effect::Send { peer, frame } => {
                    let full = match self.sessions.get(&peer) {
                        Some(s) => matches!(
                            s.frames.try_send(frame),
                            Err(mpsc::error::TrySendError::Full(_))
                        ),
                        // Between a replaced session's end and its successor's start: lost, as
                        // on the replaced connection; the successor's link-up starts afresh.
                        None => false,
                    };
                    if full {
                        // More than the host may hand over: end the session.
                        self.end(peer, "stuck");
                    }
                }
                Effect::Close { peer } => self.end(peer, "closed"),
                Effect::CloseLinks => {
                    let node = Arc::clone(&self.node);
                    self.ending = Some(self.executor.spawn(async move { node.shutdown().await }));
                }
                Effect::Print(line) => {
                    let _ = self.lines.send(line);
                }
                Effect::Stop(reason) => return Err(reason),
                Effect::ClientRead { client, max } => {
                    if let Some(wire) = self.clients.get(&client) {
                        let _ = wire.grants.send(Grant::Read(max));
                    }
                }
                Effect::ClientWrite { client, bytes } => {
                    if let Some(wire) = self.clients.get(&client) {
                        let _ = wire.outs.send(Out::Write(bytes));
                    }
                }
                Effect::ClientClose { client } => {
                    if let Some(wire) = self.clients.remove(&client) {
                        let _ = wire.outs.send(Out::Close);
                        let _ = wire.grants.send(Grant::Linger);
                        self.closing.insert(client, wire);
                    }
                }
                Effect::ClientDrop { client } => {
                    self.clients.remove(&client);
                    self.connecting.remove(&client);
                }
                Effect::ClientConnect {
                    client,
                    to,
                    from,
                    watched,
                } => {
                    let io = self.io.clone();
                    let task = self.executor.spawn(async move {
                        let family = if to.is_ipv4() {
                            IpAddressFamily::Ipv4
                        } else {
                            IpAddressFamily::Ipv6
                        };
                        let created = TcpSocket::create(family).and_then(|socket| {
                            if let Some(from) = from {
                                socket.bind(to_wit(from))?;
                            }
                            if watched {
                                watch(&socket)?;
                            }
                            Ok(socket)
                        });
                        let report = match created {
                            Ok(socket) => match socket.connect(to_wit(to)).await {
                                Ok(()) => Io::ClientConnected(client, socket),
                                Err(_) => Io::ClientConnectFailed(client),
                            },
                            Err(_) => Io::ClientConnectFailed(client),
                        };
                        let _ = io.send(report);
                    });
                    self.connecting.insert(client, task);
                }
                Effect::ProgramRouter(plan) => {
                    let router = fabric::Router {
                        transit: fabric::Prefix {
                            address: groups(plan.transit.0),
                            length: plan.transit.1,
                        },
                        segment: plan.segment.map(|(address, length)| fabric::Prefix {
                            address: groups(address),
                            length,
                        }),
                        routes: plan
                            .routes
                            .iter()
                            .map(|(destination, via)| fabric::Route {
                                destination: fabric::Prefix {
                                    address: groups(destination.address()),
                                    length: destination.len(),
                                },
                                via: groups(*via),
                            })
                            .collect(),
                        system: plan.system.map(groups),
                        tunnel_routes: plan
                            .tunnel_routes
                            .iter()
                            .map(|(destination, tunnel)| fabric::TunnelRoute {
                                destination: fabric::Prefix {
                                    address: groups(destination.address()),
                                    length: destination.len(),
                                },
                                tunnel: tunnel.clone(),
                            })
                            .collect(),
                    };
                    if let Err(reason) = fabric::program_router(&router) {
                        let _ = self
                            .lines
                            .send(event_line("router-failed", &[("reason", reason)]));
                    }
                }
                // The fabric's calls are synchronous; their answers come back through the main
                // loop, after the effects of this call.
                Effect::ReplicaStart(spec) => {
                    let replica = fabric::Replica {
                        name: spec.name.clone(),
                        image: spec.image,
                        address: fabric::Prefix {
                            address: groups(spec.address.0),
                            length: spec.address.1,
                        },
                        gateway: groups(spec.gateway),
                        port: spec.port,
                        env: spec.env,
                        args: spec.args,
                    };
                    let result = fabric::start_replica(&replica);
                    let _ = self.io.send(Io::ReplicaStarted(spec.name, result));
                }
                Effect::ImageSupply { image, bytes } => {
                    let result = fabric::supply_image(&image, &bytes);
                    let _ = self.io.send(Io::ImageSupplied(image, result));
                }
                Effect::ImageRelease(image) => {
                    if let Err(reason) = fabric::release_image(&image) {
                        let _ = self.lines.send(event_line(
                            "image-release-failed",
                            &[("image", image), ("reason", reason)],
                        ));
                    }
                }
                Effect::ReplicaStop { name, grace } => {
                    if let Err(reason) = fabric::stop_replica(&name, grace) {
                        let _ = self.lines.send(event_line(
                            "replica-stop-failed",
                            &[("replica", name), ("reason", reason)],
                        ));
                    }
                }
                Effect::ReplicaPoll => {
                    let listed = fabric::replicas().map(|list| {
                        list.into_iter()
                            .map(|r| {
                                let phase = match r.phase {
                                    fabric::ReplicaPhase::Starting => apphost::Phase::Starting,
                                    fabric::ReplicaPhase::Running => apphost::Phase::Running,
                                    fabric::ReplicaPhase::Failed(why) => {
                                        apphost::Phase::Failed(why)
                                    }
                                };
                                (r.name, phase)
                            })
                            .collect()
                    });
                    let _ = self.io.send(Io::Replicas(listed));
                }
                Effect::Tunnel(op) => {
                    let (what, result) = match op {
                        TunnelOp::Add(spec) => {
                            let tunnel = fabric::Tunnel {
                                name: spec.name,
                                id: spec.id,
                                local: fabric::Prefix {
                                    address: groups(spec.local.0),
                                    length: spec.local.1,
                                },
                                peers: spec.peers.into_iter().map(to_endpoint).collect(),
                                routes: spec
                                    .routes
                                    .iter()
                                    .map(|(address, length)| fabric::Prefix {
                                        address: groups(*address),
                                        length: *length,
                                    })
                                    .collect(),
                                inbound: spec
                                    .inbound
                                    .iter()
                                    .map(|allow| match allow {
                                        Allow::TcpTo((address, length), port) => {
                                            fabric::Allow::TcpTo(fabric::TcpTo {
                                                destination: fabric::Prefix {
                                                    address: groups(*address),
                                                    length: *length,
                                                },
                                                port: *port,
                                            })
                                        }
                                        Allow::AnyTo((address, length)) => {
                                            fabric::Allow::AnyTo(fabric::Prefix {
                                                address: groups(*address),
                                                length: *length,
                                            })
                                        }
                                    })
                                    .collect(),
                                liveness: spec.liveness.map(|(keepalive_ms, dead_ms)| {
                                    fabric::Liveness {
                                        keepalive_ms,
                                        dead_ms,
                                    }
                                }),
                            };
                            ("add", fabric::add_tunnel(&tunnel))
                        }
                        TunnelOp::Remove(name) => ("remove", fabric::remove_tunnel(&name)),
                        TunnelOp::Peer(name, peer) => {
                            ("peer", fabric::add_tunnel_peer(&name, to_endpoint(peer)))
                        }
                    };
                    if let Err(reason) = result {
                        let _ = self.lines.send(event_line(
                            "tunnel-failed",
                            &[("op", what.to_owned()), ("reason", reason)],
                        ));
                    }
                    if self.following.is_none() {
                        self.following = Some(
                            self.executor
                                .spawn(follow_tunnels(self.executor.clone(), self.io.clone())),
                        );
                    }
                }
                Effect::Front(plan) => {
                    let holding = plan.is_some();
                    let front = plan.map(|p| {
                        let [a, b, c, d] = p.address.octets();
                        let [m0, m1, m2, m3, m4, m5] = p.mac;
                        fabric::Front {
                            address: (a, b, c, d),
                            length: p.length,
                            mac: (m0, m1, m2, m3, m4, m5),
                            relay: to_endpoint(SocketAddr::V4(p.relay)),
                            names: p.names,
                        }
                    });
                    if let Err(reason) = fabric::set_front(front.as_ref()) {
                        let _ = self
                            .lines
                            .send(event_line("front-failed", &[("reason", reason)]));
                    }
                    if !holding {
                        self.following_front = None;
                    } else if self.following_front.is_none() {
                        self.following_front = Some(self.executor.spawn(follow_front(
                            self.executor.clone(),
                            self.io.clone(),
                            self.front_cursor.clone(),
                        )));
                    }
                }
                Effect::StartDevice(role) => {
                    if let Err(reason) = fabric::start_device(&role) {
                        let _ = self.lines.send(event_line(
                            "device-failed",
                            &[("role", role), ("reason", reason)],
                        ));
                    }
                }
                Effect::SignIn { id, to, call } => {
                    let io = self.io.clone();
                    let executor = self.executor.clone();
                    // A task of its own, left to finish: the answer comes in a later instant.
                    self.executor
                        .spawn(async move {
                            let call = sign_in_call(to, &call);
                            let wait = executor.sleep(SIGN_IN_WAIT);
                            let answered = match select(call, wait).await {
                                Either::Left(answered) => answered,
                                Either::Right(()) => Err("no answer in time".to_owned()),
                            };
                            let _ = io.send(Io::SignInAnswered(id, answered));
                        })
                        .detach();
                }
                Effect::ListTunnels => {
                    let io = self.io.clone();
                    // A task of its own, left to finish: the answer comes in a later instant.
                    self.executor
                        .spawn(async move {
                            let listed = fabric::tunnels()
                                .await
                                .map(|list| list.into_iter().map(from_tunnel_state).collect());
                            let _ = io.send(Io::Tunnels(listed));
                        })
                        .detach();
                }
            }
        }
        Ok(())
    }

    /// Starts the task of the store interface's connection `client`: it reads what the host
    /// asks for, writes what the host hands it, and on a close sends our FIN once everything is
    /// written, then reads and drops what still comes for up to [`LINGER`].
    fn open_client(&mut self, client: ClientId, socket: TcpSocket) {
        let (grants, mut asked) = mpsc::unbounded_channel::<Grant>();
        let (outs, mut handed) = mpsc::unbounded_channel::<Out>();
        let io = self.io.clone();
        let executor = self.executor.clone();
        let task = self.executor.spawn(async move {
            let (mut rx, _rx_done) = socket.receive();
            let (mut tx, tx_reader) = wasip3::wit_stream::new::<u8>();
            let sent = socket.send(tx_reader);
            let (fin_seen, mut fin) = oneshot::channel::<()>();
            let incoming = io.clone();
            let read = async move {
                let mut eof = false;
                let mut fin_seen = Some(fin_seen);
                while let Some(grant) = asked.recv().await {
                    let linger = matches!(grant, Grant::Linger);
                    let max = match grant {
                        Grant::Read(max) => max as usize,
                        Grant::Linger => 16 * 1024,
                    };
                    while !eof {
                        let (status, chunk) = rx.read(Vec::with_capacity(max)).await;
                        match status {
                            StreamResult::Dropped => {
                                eof = true;
                                if !linger {
                                    let _ = incoming.send(Io::ClientEof(client));
                                }
                            }
                            _ if chunk.is_empty() => {}
                            _ if linger => {}
                            _ => {
                                let _ = incoming.send(Io::ClientBytes(client, chunk));
                                break;
                            }
                        }
                    }
                    if linger && let Some(seen) = fin_seen.take() {
                        let _ = seen.send(());
                    }
                }
                // The glue let go of the connection: nothing more to read.
                std::future::pending::<()>().await;
            };
            let written = io.clone();
            let write = async move {
                while let Some(out) = handed.recv().await {
                    match out {
                        Out::Write(bytes) => {
                            if !tx.write_all(bytes).await.is_empty() {
                                let _ = written.send(Io::ClientBroken(client));
                                std::future::pending::<()>().await;
                            }
                            let _ = written.send(Io::ClientWritten(client));
                        }
                        Out::Close => break,
                    }
                }
                // Our FIN once everything is out; then up to LINGER for the client's.
                drop(tx);
                let _ = sent.await;
                let _ = select(
                    executor.sleep(LINGER),
                    poll_fn(|cx| Pin::new(&mut fin).poll(cx)),
                )
                .await;
            };
            select(read, write).await;
            let _ = io.send(Io::ClientDone(client));
        });
        self.clients.insert(
            client,
            ClientWire {
                grants,
                outs,
                _task: task,
            },
        );
    }

    /// The node stops: waits up to [`FLUSH`] for the connections it closed to be written.
    async fn flush(&mut self, inbox: &mut mpsc::UnboundedReceiver<Io>) {
        let until = monotonic_clock::now().saturating_add(FLUSH.as_nanos() as u64);
        while !self.closing.is_empty() {
            let left = until.saturating_sub(monotonic_clock::now());
            if left == 0 {
                return;
            }
            let sleep = self.executor.sleep(Duration::from_nanos(left));
            match select(inbox.recv(), sleep).await {
                Either::Left(Some(Io::ClientDone(client))) => {
                    self.closing.remove(&client);
                }
                Either::Left(Some(_)) => {}
                Either::Left(None) | Either::Right(()) => return,
            }
        }
    }

    /// What a karyon session said, as the host hears it.
    fn session(
        &mut self,
        host: &mut Host<WasiState, WasiObjects, WasiEntropy>,
        now: Time,
        event: Event,
    ) -> Vec<Effect> {
        let current = |sessions: &BTreeMap<NodeId, Session>, peer: &NodeId, serial: u64| {
            sessions.get(peer).is_some_and(|s| s.serial == serial)
        };
        match event {
            Event::Started {
                peer,
                serial,
                info,
                frames,
                close,
            } => {
                // A replacement takes the place of the session there was: the host hears the
                // link come up again, and never down.
                self.ended.remove(&peer);
                self.sessions.insert(
                    peer,
                    Session {
                        serial,
                        frames,
                        close: Some(close),
                    },
                );
                host.link_up(now, peer, info)
            }
            Event::Ended {
                peer,
                serial,
                reason,
            } => {
                // The link is down once karyon removes the peer from its pool; a replaced
                // session ends without that.
                if current(&self.sessions, &peer, serial) {
                    self.sessions.remove(&peer);
                    self.ended.insert(peer, reason);
                }
                Vec::new()
            }
            // The ticket is dropped once the host has handled the frame: room for the next.
            Event::Frame {
                peer,
                serial,
                frame,
                ticket: _ticket,
            } if current(&self.sessions, &peer, serial) => host.frame(now, peer, &frame),
            Event::Sent { peer, serial } if current(&self.sessions, &peer, serial) => {
                host.sent(now, peer)
            }
            Event::Frame { .. } | Event::Sent { .. } => Vec::new(),
        }
    }

    /// Ends `peer`'s session; karyon removes it from its pool, and the host hears the link go
    /// down (if it has not already).
    fn end(&mut self, peer: NodeId, reason: &'static str) {
        if let Some(close) = self.sessions.get_mut(&peer).and_then(|s| s.close.take()) {
            let _ = close.send(());
            self.ended.insert(peer, reason);
        }
    }
}

/// A listening socket for HTTP at `at` (the store interface's, or the layer 7 router's): its
/// connections, and the address it got.
fn listen_http(at: SocketAddr) -> Result<(TcpSocket, StreamReader<TcpSocket>, SocketAddr), String> {
    let family = if at.is_ipv4() {
        IpAddressFamily::Ipv4
    } else {
        IpAddressFamily::Ipv6
    };
    let socket = TcpSocket::create(family).map_err(|e| format!("create: {e:?}"))?;
    socket
        .bind(to_wit(at))
        .map_err(|e| format!("bind: {e:?}"))?;
    // Room for every connection the interface takes to be mid-handshake at once: the
    // netstack's default backlog (8) refuses the ninth SYN of a burst with a reset.
    socket
        .set_listen_backlog_size(MAX_CLIENTS as u64)
        .map_err(|e| format!("backlog: {e:?}"))?;
    let incoming = socket.listen().map_err(|e| format!("listen: {e:?}"))?;
    let local = socket
        .get_local_address()
        .map(to_std)
        .map_err(|e| format!("local address: {e:?}"))?;
    Ok((socket, incoming, local))
}

/// Accepts the connections of the store interface or the layer 7 router until the listener
/// fails; `accepted` says which.
async fn accept_clients(
    mut incoming: StreamReader<TcpSocket>,
    io: mpsc::UnboundedSender<Io>,
    accepted: fn(TcpSocket, SocketAddr) -> Io,
) {
    loop {
        let Some(socket) = incoming.next().await else {
            let _ = io.send(Io::Failed("an HTTP listener closed".to_owned()));
            return;
        };
        let remote = socket
            .get_remote_address()
            .map(to_std)
            .unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], 0)));
        if io.send(accepted(socket, remote)).is_err() {
            return;
        }
    }
}

/// Follows what the box's front says it holds while the box has a front: each wait of
/// `bramble:node/fabric`'s `front-events` ends in the instant the front journals a name, and
/// what it said goes to the main loop. Dropped when the box removes its front.
async fn follow_front(executor: Executor, io: mpsc::UnboundedSender<Io>, cursor: Arc<AtomicU64>) {
    loop {
        let since = cursor.load(Ordering::Relaxed);
        let found = fabric::front_events(since).await;
        let idle = match &found {
            Ok(page) => {
                cursor.store(page.next, Ordering::Relaxed);
                page.names.is_empty()
            }
            Err(_) => true,
        };
        if !idle {
            let names =
                found.map(|page| page.names.into_iter().map(|n| (n.asked, n.held)).collect());
            if io.send(Io::FrontEvents(names)).is_err() {
                return;
            }
        }
        if idle {
            executor.sleep(FOLLOW_BACKOFF).await;
        }
    }
}

/// Follows the boxes heard on the LAN for the node's life (decision 0054): one call of
/// `bramble:node/discovery`'s `changes` waits at all times, which is when the provider works;
/// what it returns goes to the main loop. After a failure it waits [`FOLLOW_BACKOFF`] and calls
/// again.
async fn follow_lan(executor: Executor, io: mpsc::UnboundedSender<Io>) {
    loop {
        let found = discovery::changes().await;
        let failed = found.is_err();
        let changes = found.map(|list| list.into_iter().filter_map(from_lan_change).collect());
        if io.send(Io::Lan(changes)).is_err() {
            return;
        }
        if failed {
            executor.sleep(FOLLOW_BACKOFF).await;
        }
    }
}

/// A change the provider reported, if it is well formed: a node id that is a key, 32-byte ids.
fn from_lan_change(change: discovery::Change) -> Option<lan::Change> {
    let id = |bytes: Vec<u8>| -> Option<[u8; 32]> { bytes.try_into().ok() };
    Some(match change {
        discovery::Change::Found(f) => lan::Change::Found(Heard {
            node: NodeId::from_bytes(id(f.node)?).ok()?,
            mesh: match f.mesh {
                Some(m) => Some(bramble_access::hook::MeshId::from_bytes(id(m)?)),
                None => None,
            },
            address: match f.address {
                discovery::Address::Ipv4((a, b, c, d)) => SocketAddr::from(([a, b, c, d], f.port)),
                discovery::Address::Ipv6((a, b, c, d, e, g, h, i)) => {
                    SocketAddr::from((std::net::Ipv6Addr::new(a, b, c, d, e, g, h, i), f.port))
                }
            },
        }),
        discovery::Change::Gone(node) => lan::Change::Gone(NodeId::from_bytes(id(node)?).ok()?),
    })
}

/// Announces what the box says on its LAN if it changed since `advertised`: a task of its own,
/// left to finish (the provider announces twice, a second apart). A failure is a line.
fn advertise(
    executor: &Executor,
    io: &mpsc::UnboundedSender<Io>,
    host: &Host<WasiState, WasiObjects, WasiEntropy>,
    advertised: &mut Option<lan::Advert>,
) {
    let advert = host.lan_advert();
    if *advertised == Some(advert) {
        return;
    }
    *advertised = Some(advert);
    let io = io.clone();
    executor
        .spawn(async move {
            let said = discovery::advertise(Some(discovery::Advert {
                node: advert.node.as_bytes().to_vec(),
                port: advert.port,
                mesh: advert.mesh.map(|m| m.as_bytes().to_vec()),
            }))
            .await;
            if let Err(reason) = said {
                let _ = io.send(Io::Lan(Err(reason)));
            }
        })
        .detach();
}

/// How long the follower of the router's tunnel events waits after a failed or empty wait,
/// so that a fabric that answers at once never spins.
const FOLLOW_BACKOFF: Duration = Duration::from_secs(1);

/// Follows the box's router's tunnel events for the node's life, from the first: each wait of
/// `bramble:node/fabric`'s `tunnel-events` ends in the instant the router says something, and
/// what it found goes to the main loop.
async fn follow_tunnels(executor: Executor, io: mpsc::UnboundedSender<Io>) {
    let mut since = 0;
    loop {
        let found = fabric::tunnel_events(since).await;
        let idle = match &found {
            Ok(page) => {
                since = page.next;
                page.events.is_empty() && page.missed == 0
            }
            Err(_) => true,
        };
        let report = found.map(|page| TunnelPage {
            events: page
                .events
                .into_iter()
                .map(|e| TunnelEvent {
                    tunnel: e.tunnel,
                    change: match e.change {
                        fabric::TunnelChange::Added => TunnelChange::Added,
                        fabric::TunnelChange::Removed => TunnelChange::Removed,
                        fabric::TunnelChange::Up(p) => TunnelChange::Up(from_endpoint(p)),
                        fabric::TunnelChange::Roamed(p) => TunnelChange::Roamed(from_endpoint(p)),
                        fabric::TunnelChange::Down => TunnelChange::Down,
                        fabric::TunnelChange::Failed => TunnelChange::Failed,
                        fabric::TunnelChange::Reflexive(p) => {
                            TunnelChange::Reflexive(from_endpoint(p))
                        }
                        fabric::TunnelChange::Candidate(p) => {
                            TunnelChange::Candidate(from_endpoint(p))
                        }
                    },
                })
                .collect(),
            missed: page.missed,
        });
        let failed = report.is_err();
        if (!idle || failed) && io.send(Io::TunnelEvents(report)).is_err() {
            return;
        }
        if idle {
            executor.sleep(FOLLOW_BACKOFF).await;
        }
    }
}

/// Has the netstack ask the far end of `socket` whether it is still there once it was quiet for 10 s, and end the
/// connection after three such asks, 5 s apart, with no answer.
fn watch(socket: &TcpSocket) -> Result<(), wasip3::sockets::types::ErrorCode> {
    const SECOND: u64 = 1_000_000_000;
    socket.set_keep_alive_idle_time(10 * SECOND)?;
    socket.set_keep_alive_interval(5 * SECOND)?;
    socket.set_keep_alive_count(3)?;
    socket.set_keep_alive_enabled(true)
}

fn from_tunnel_state(s: fabric::TunnelState) -> TunnelState {
    TunnelState {
        name: s.name,
        phase: match s.phase {
            fabric::TunnelPhase::Idle => TunnelPhase::Idle,
            fabric::TunnelPhase::Probing => TunnelPhase::Probing,
            fabric::TunnelPhase::Up => TunnelPhase::Up,
            fabric::TunnelPhase::Failed => TunnelPhase::Failed,
        },
        peer: s.peer.map(from_endpoint),
    }
}

fn to_endpoint(a: SocketAddr) -> fabric::Endpoint {
    let address = match a {
        SocketAddr::V4(v4) => {
            let [a, b, c, d] = v4.ip().octets();
            fabric::IpAddress::Ipv4((a, b, c, d))
        }
        SocketAddr::V6(v6) => fabric::IpAddress::Ipv6(groups(*v6.ip())),
    };
    fabric::Endpoint {
        address,
        port: a.port(),
    }
}

fn from_endpoint(e: fabric::Endpoint) -> SocketAddr {
    match e.address {
        fabric::IpAddress::Ipv4((a, b, c, d)) => SocketAddr::from(([a, b, c, d], e.port)),
        fabric::IpAddress::Ipv6((a, b, c, d, f, g, h, i)) => {
            SocketAddr::from((std::net::Ipv6Addr::new(a, b, c, d, f, g, h, i), e.port))
        }
    }
}

/// An IPv6 address as `wasi:sockets` and `bramble:node/fabric` write one.
fn groups(a: std::net::Ipv6Addr) -> (u16, u16, u16, u16, u16, u16, u16, u16) {
    let [a, b, c, d, e, f, g, h] = a.segments();
    (a, b, c, d, e, f, g, h)
}

/// A `std::net` socket address as a `wasi:sockets` one.
fn to_wit(a: SocketAddr) -> IpSocketAddress {
    match a {
        SocketAddr::V4(v4) => {
            let [a, b, c, d] = v4.ip().octets();
            IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port: v4.port(),
                address: (a, b, c, d),
            })
        }
        SocketAddr::V6(v6) => {
            let [a, b, c, d, e, f, g, h] = v6.ip().segments();
            IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port: v6.port(),
                flow_info: v6.flowinfo(),
                address: (a, b, c, d, e, f, g, h),
                scope_id: v6.scope_id(),
            })
        }
    }
}

/// A `wasi:sockets` socket address as a `std::net` one.
fn to_std(a: IpSocketAddress) -> SocketAddr {
    match a {
        IpSocketAddress::Ipv4(v4) => {
            let (a, b, c, d) = v4.address;
            SocketAddr::from(([a, b, c, d], v4.port))
        }
        IpSocketAddress::Ipv6(v6) => {
            let (a, b, c, d, e, f, g, h) = v6.address;
            let ip = std::net::Ipv6Addr::new(a, b, c, d, e, f, g, h);
            SocketAddr::V6(std::net::SocketAddrV6::new(
                ip,
                v6.port,
                v6.flow_info,
                v6.scope_id,
            ))
        }
    }
}

/// Reads stdin as lines. A line longer than [`MAX_LINE`] is cut there, so that the host refuses
/// it whole; a carriage return before the newline is dropped. What it read is overwritten once
/// it is handed on, so that an owner secret typed by mistake (decision 0064) does not linger in
/// these buffers: best effort, since the line itself is handed on and the allocator may have
/// copied it.
async fn stdin(io: mpsc::UnboundedSender<Io>) {
    let (mut rx, _done) = wasip3::cli::stdin::read_via_stream();
    let mut line = Vec::new();
    loop {
        let (status, mut chunk) = rx.read(Vec::with_capacity(1024)).await;
        for &b in &chunk {
            if b == b'\n' {
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                let text = String::from_utf8_lossy(&line).into_owned();
                line.fill(0);
                line.clear();
                if io.send(Io::Line(text)).is_err() {
                    return;
                }
            } else if line.len() <= MAX_LINE {
                line.push(b);
            }
        }
        chunk.fill(0);
        std::hint::black_box(&chunk);
        if matches!(status, StreamResult::Dropped) {
            return;
        }
    }
}

/// `bramble:node/state`, as the host's store.
struct WasiState;

fn store_error(e: state::Error) -> StoreError {
    StoreError(match e {
        state::Error::TooLarge => "too large".to_owned(),
        state::Error::Full => "full".to_owned(),
        state::Error::Failed(why) => why,
    })
}

impl StateStore for WasiState {
    fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        state::get(key).map_err(store_error)
    }

    fn write(&mut self, changes: Vec<Change>) -> Result<(), StoreError> {
        let changes: Vec<state::Change> = changes
            .into_iter()
            .map(|c| match c {
                Change::Set(key, value) => state::Change::Set(state::Entry { key, value }),
                Change::Delete(key) => state::Change::Delete(key),
            })
            .collect();
        state::write(&changes).map_err(store_error)
    }

    fn scan(
        &mut self,
        prefix: &[u8],
        after: Option<&[u8]>,
        limit: u32,
    ) -> Result<Records, StoreError> {
        let page = state::scan(prefix, after, limit).map_err(store_error)?;
        Ok(page.into_iter().map(|e| (e.key, e.value)).collect())
    }
}

/// `bramble:node/objects`, as the object store's disk.
struct WasiObjects;

fn disk_error(e: objects::Error) -> StoreError {
    StoreError(match e {
        objects::Error::TooLarge => "too large".to_owned(),
        objects::Error::Full => "full".to_owned(),
        objects::Error::Failed(why) => why,
    })
}

impl ObjectDisk for WasiObjects {
    fn keep(&mut self, hash: &ObjectHash, bytes: &[u8]) -> Result<(), StoreError> {
        objects::keep(hash.as_bytes(), bytes).map_err(disk_error)
    }

    fn read(
        &mut self,
        hash: &ObjectHash,
        offset: u32,
        len: u32,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        objects::read(hash.as_bytes(), offset, len).map_err(disk_error)
    }

    fn remove(&mut self, hash: &ObjectHash) -> Result<(), StoreError> {
        objects::remove(hash.as_bytes()).map_err(disk_error)
    }

    fn held(
        &mut self,
        after: Option<&ObjectHash>,
        limit: u32,
    ) -> Result<Vec<(ObjectHash, u32)>, StoreError> {
        let page = objects::held(after.map(|h| &h.as_bytes()[..]), limit).map_err(disk_error)?;
        page.into_iter()
            .map(|o| {
                let hash: [u8; 32] = o
                    .hash
                    .try_into()
                    .map_err(|_| StoreError("held: a hash that is not 32 bytes".to_owned()))?;
                Ok((ObjectHash::from_bytes(hash), o.size))
            })
            .collect()
    }
}

/// The size of the component's own linear memory, in bytes (not the netstack's, which is
/// another instance in the composed node).
fn memory_bytes() -> u64 {
    (core::arch::wasm32::memory_size(0) as u64) * 65_536
}

/// `wasi:random`, as the host's entropy.
struct WasiEntropy;

impl Entropy for WasiEntropy {
    fn fill(&mut self, bytes: &mut [u8]) {
        let mut filled = 0;
        while filled < bytes.len() {
            let want = u64::try_from(bytes.len() - filled).unwrap_or(u64::MAX);
            let got = wasip3::random::random::get_random_bytes(want);
            if got.is_empty() {
                // The interface promises at least one byte; never spin if a host breaks that.
                break;
            }
            let n = got.len().min(bytes.len() - filled);
            bytes[filled..filled + n].copy_from_slice(&got[..n]);
            filled += n;
        }
    }
}

/// The monotonic clock in ms, as the host counts time.
fn now() -> Time {
    Time::from_millis(monotonic_clock::now() / 1_000_000)
}

/// The wall clock in ms since the Unix epoch, as the shared map dates writes (decision 0033); 0
/// (no reading) for a time before the epoch.
fn wall_ms() -> u64 {
    let now = system_clock::now();
    u64::try_from(now.seconds)
        .unwrap_or(0)
        .saturating_mul(1_000)
        .saturating_add(u64::from(now.nanoseconds / 1_000_000))
}

fn socket_addr(endpoint: &Endpoint) -> Option<SocketAddr> {
    match endpoint {
        Endpoint::Tcp(Addr::Ip(ip), port) => Some(SocketAddr::new(*ip, *port)),
        _ => None,
    }
}

/// Writes every line to stdout until `stop`, then the lines still queued, then ends stdout.
async fn print(
    mut lines: mpsc::UnboundedReceiver<String>,
    mut stop: oneshot::Receiver<()>,
    mut out: StreamWriter<u8>,
) {
    let mut stopping = false;
    loop {
        let line = poll_fn(|cx| {
            if !stopping && Pin::new(&mut stop).poll(cx).is_ready() {
                stopping = true;
                lines.close();
            }
            lines.poll_recv(cx)
        })
        .await;
        match line {
            // If the host stops reading stdout there is no one left to tell.
            Some(line) => drop(out.write_all(line.into_bytes()).await),
            None => break,
        }
    }
    drop(out);
}

/// Runs three futures to completion in one task, polling each on every wake.
async fn join3<A: Future, B: Future, C: Future>(
    a: A,
    b: B,
    c: C,
) -> (A::Output, B::Output, C::Output) {
    let (mut a, mut b, mut c) = (pin!(a), pin!(b), pin!(c));
    let (mut ra, mut rb, mut rc) = (None, None, None);
    poll_fn(move |cx| {
        if ra.is_none()
            && let Poll::Ready(v) = a.as_mut().poll(cx)
        {
            ra = Some(v);
        }
        if rb.is_none()
            && let Poll::Ready(v) = b.as_mut().poll(cx)
        {
            rb = Some(v);
        }
        if rc.is_none()
            && let Poll::Ready(v) = c.as_mut().poll(cx)
        {
            rc = Some(v);
        }
        match (ra.take(), rb.take(), rc.take()) {
            (Some(x), Some(y), Some(z)) => Poll::Ready((x, y, z)),
            (x, y, z) => {
                (ra, rb, rc) = (x, y, z);
                Poll::Pending
            }
        }
    })
    .await
}

/// How long the node waits for its sign-in device to answer a call: a sign-in starts the device's
/// tool and a code is exchanged through the tunnel, each in seconds; the code's call waits for the
/// exchange.
const SIGN_IN_WAIT: Duration = Duration::from_secs(300);

/// The most of the device's answer the node reads.
const SIGN_IN_ANSWER: usize = 64 * 1024;

/// Makes `call` of the sign-in device at `to` (decision 0091): one request, its answer read
/// whole. The node's address on the system segment is the source, the one the device's sign-in
/// endpoint takes.
async fn sign_in_call(
    to: SocketAddr,
    call: &bramble_sign_in_lease::Call,
) -> Result<(u16, Vec<u8>), String> {
    let (method, path, mut body) = call.request();
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nhost: {to}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    head.extend_from_slice(&body);
    // The body may hold the code: overwritten once copied (best effort).
    body.fill(0);
    let socket = TcpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("create: {e:?}"))?;
    socket
        .connect(to_wit(to))
        .await
        .map_err(|e| format!("connect: {e:?}"))?;
    let (mut rx, _rx_done) = socket.receive();
    let (mut tx, tx_reader) = wasip3::wit_stream::new::<u8>();
    let sent = socket.send(tx_reader);
    let left = tx.write_all(head).await;
    if !left.is_empty() {
        return Err("the device closed before the request was sent".to_owned());
    }
    drop(tx);
    let mut buf = Vec::new();
    let answered = loop {
        let (status, chunk) = rx.read(Vec::with_capacity(4096)).await;
        let ended = !matches!(status, StreamResult::Complete(_)) || chunk.is_empty();
        buf.extend_from_slice(&chunk);
        match bramble_http_wire::answer(&buf, ended, bramble_http_wire::Asked::Request) {
            Ok(Some((a, _))) if a.body.len() <= SIGN_IN_ANSWER => break Ok((a.status, a.body)),
            Ok(Some(_)) => break Err("an answer too large".to_owned()),
            Ok(None) if !ended && buf.len() <= SIGN_IN_ANSWER.saturating_mul(2) => {}
            Ok(None) => break Err("no whole answer".to_owned()),
            Err(e) => break Err(format!("not an answer: {e:?}")),
        }
    };
    buf.fill(0);
    let _ = sent.await;
    answered
}
