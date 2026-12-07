//! The glue: exports `wasi:cli/run@0.3.0` (world `wasmnet:app/app`), listens on TCP port 3128 and
//! serves one connection at a time by the rules in `lib.rs`, journalling each request as a
//! `probe-request` event. Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::net::{Ipv4Addr, SocketAddr};

use wasip3::sockets::types::{IpAddressFamily, TcpSocket};
use wasmnet_app_kit::to_wit;
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

use crate::{Head, MAX_HEAD, PORT, Reply, Rules, head};

wasmnet_app_kit::app_bindings!();

/// One accepted connection: what it sends us and what we send it.
struct Conn {
    _socket: TcpSocket,
    rx: StreamReader<u8>,
    tx: StreamWriter<u8>,
    _sending: wit_bindgen::FutureReader<Result<(), wasip3::sockets::types::ErrorCode>>,
}

impl Conn {
    fn new(socket: TcpSocket) -> Conn {
        let (rx, _done) = socket.receive();
        let (tx, tx_reader) = wasip3::wit_stream::new::<u8>();
        let sending = socket.send(tx_reader);
        Conn {
            _socket: socket,
            rx,
            tx,
            _sending: sending,
        }
    }

    async fn read(&mut self) -> Vec<u8> {
        let (result, data) = self.rx.read(Vec::with_capacity(16 * 1024)).await;
        match result {
            StreamResult::Complete(_) => data,
            _ => Vec::new(),
        }
    }

    async fn write(&mut self, bytes: Vec<u8>) {
        let _ = self.tx.write_all(bytes).await;
    }
}

/// Reads one request head and its body (dropped); `None` if the connection ended first.
async fn request(conn: &mut Conn) -> Option<Result<Head, &'static str>> {
    let mut buf = Vec::new();
    loop {
        if let Some(parsed) = head(&buf) {
            let Ok((h, used)) = parsed else {
                return Some(Err("not a request"));
            };
            let mut body = buf.len().saturating_sub(used);
            while body < h.length {
                let more = conn.read().await;
                if more.is_empty() {
                    break;
                }
                body += more.len();
            }
            return Some(Ok(h));
        }
        if buf.len() > MAX_HEAD {
            return Some(Err("a head too large"));
        }
        let more = conn.read().await;
        if more.is_empty() {
            return None;
        }
        buf.extend_from_slice(&more);
    }
}

async fn serve_one(conn: &mut Conn, rules: &mut Rules) {
    let h = match request(conn).await {
        None => return,
        Some(Err(why)) => {
            event("probe-request", &[("refused", why.to_owned())]);
            return;
        }
        Some(Ok(h)) => h,
    };
    let reply = rules.reply(&h);
    event(
        "probe-request",
        &[
            ("line", h.line.clone()),
            ("absolute", h.absolute().to_string()),
            ("upgrade", h.websocket_key.is_some().to_string()),
            ("status", reply.status().to_string()),
        ],
    );
    match reply {
        Reply::Answer(bytes) => conn.write(bytes).await,
        Reply::WebSocket(head, frames) => {
            conn.write(head).await;
            let count = frames.len();
            for f in frames {
                conn.write(f).await;
            }
            // The client's close (or the end of the connection), then done.
            let answer = conn.read().await;
            event(
                "probe-websocket",
                &[
                    ("frames-sent", count.to_string()),
                    ("bytes-back", answer.len().to_string()),
                ],
            );
        }
    }
}

async fn serve() -> Result<(), String> {
    let listener =
        TcpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("create: {e:?}"))?;
    listener
        .bind(to_wit(SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT))))
        .map_err(|e| format!("bind: {e:?}"))?;
    let mut incoming = listener.listen().map_err(|e| format!("listen: {e:?}"))?;
    event("probe-listening", &[("port", PORT.to_string())]);
    let mut rules = Rules::default();
    while let Some(socket) = incoming.next().await {
        let mut conn = Conn::new(socket);
        serve_one(&mut conn, &mut rules).await;
    }
    Ok(())
}

struct Probe;

impl exports::wasi::cli::run::Guest for Probe {
    async fn run() -> Result<(), ()> {
        serve().await.map_err(|reason| {
            event("probe-error", &[("reason", reason)]);
        })
    }
}

export!(Probe);

/// `bramble:meeting/peers`, connecting nothing: where the trial's meeting image would have a
/// host's peer connections.
mod peers {
    wit_bindgen::generate!({
        inline: "package bramble:meeting-probe; world peers-stub { export bramble:meeting/peers@0.1.0; }",
        path: "../bramble-meeting/wit",
        generate_all,
    });

    use exports::bramble::meeting::peers::{Event, Guest, GuestPeer};

    /// A peer connection that never connects: its first event is its end.
    struct NoPeer;

    impl GuestPeer for NoPeer {
        fn new() -> Self {
            super::event("probe-peer", &[("new", "connects nothing".to_owned())]);
            NoPeer
        }
        fn describe(&self, _: bool) {}
        fn set_remote(&self, _: bool, _: String) {}
        fn add_candidate(&self, _: String) {}
        fn send(&self, _: u16, _: bool, _: Vec<u8>) {}
        async fn next(&self) -> Option<Event> {
            None
        }
    }

    struct Peers;

    impl Guest for Peers {
        type Peer = NoPeer;
    }

    export!(Peers);
}
