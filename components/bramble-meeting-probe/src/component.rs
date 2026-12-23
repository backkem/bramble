//! The glue: exports `wasi:cli/run@0.3.0` (world `wasmnet:app/app`), listens on TCP port 3128 and
//! serves one connection at a time (an answer due later sent then, beside the next) by the rules in `lib.rs`, journalling each request as a
//! `probe-request` event, and as a provider each one's credential fields as `probe-fields`.
//! Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::net::{Ipv4Addr, SocketAddr};

use wasip3::sockets::types::{IpAddressFamily, TcpSocket};
use wasmnet_app_kit::to_wit;
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

use crate::{
    FEDERATION_KEY_PREFIX, Federation, Head, MAX_HEAD, PORT, PROVIDER_HOST_KEY, PROVIDER_KEY_KEY,
    PROVIDER_SIGN_IN_KEY, PROVIDER_SIGN_INS_KEY, PROVIDER_SIGN_INS_REVOKE_KEY, Provider, Reply,
    Rules, SIGN_IN_KEY_PREFIX, SignInStandIn, head, tunnel,
};

/// The most of a request's body kept: a token request is a few KiB.
const MAX_BODY: usize = 64 * 1024;

/// The wall clock, in whole seconds.
fn now_s() -> u64 {
    u64::try_from(wasip3::clocks::system_clock::now().seconds).unwrap_or(0)
}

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

/// Reads one request head and its body (its first [`MAX_BODY`] bytes kept); `None` if the
/// connection ended first.
async fn request(conn: &mut Conn) -> Option<Result<(Head, Vec<u8>), &'static str>> {
    let mut buf = Vec::new();
    loop {
        if let Some(parsed) = head(&buf) {
            let Ok((h, used)) = parsed else {
                return Some(Err("not a request"));
            };
            let mut body = buf.get(used..).unwrap_or_default().to_vec();
            let mut got = body.len();
            while got < h.length {
                let more = conn.read().await;
                if more.is_empty() {
                    break;
                }
                got += more.len();
                if body.len() < MAX_BODY {
                    body.extend_from_slice(&more);
                }
            }
            // A tunnel's bytes after its head are its own.
            if h.method != "CONNECT" {
                body.truncate(h.length.min(MAX_BODY));
            }
            return Some(Ok((h, body)));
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

/// Serves one connection; an answer due later is handed back, with its connection, to be sent then
/// while the next connections are served.
async fn serve_one(
    mut conn: Conn,
    rules: &mut Rules,
    tls: Option<&alloc::sync::Arc<rustls::ServerConfig>>,
) -> Option<(Conn, u64, Vec<u8>)> {
    let h = match request(&mut conn).await {
        None => return None,
        Some(Err(why)) => {
            event("probe-request", &[("refused", why.to_owned())]);
            return None;
        }
        Some(Ok(read)) => read,
    };
    let (h, body) = h;
    let reply = rules.reply_at(&h, &body, now_s());
    if let Some(line) = rules.token_line() {
        event("probe-token", &line);
    }
    event(
        "probe-request",
        &[
            ("line", h.line.clone()),
            ("absolute", h.absolute().to_string()),
            ("upgrade", h.websocket_key.is_some().to_string()),
            ("status", reply.status().to_string()),
        ],
    );
    if let Some(fields) = rules.fields_line(&h) {
        let mut fields = fields;
        fields.push(("status", reply.status().to_string()));
        event("probe-fields", &fields);
    }
    match reply {
        Reply::Answer(bytes) => conn.write(bytes).await,
        Reply::Later(ms, bytes) => return Some((conn, ms, bytes)),
        Reply::Tunnel(head) => {
            conn.write(head).await;
            if let Some(config) = tls {
                in_tls(conn, config, body, rules).await;
                return None;
            }
            let first = if body.is_empty() {
                conn.read().await
            } else {
                body
            };
            event(
                "probe-tunnel",
                &[
                    ("target", h.target.clone()),
                    ("bytes", first.len().to_string()),
                ],
            );
            conn.write(first).await;
        }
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
    None
}

/// A tunnel's TLS session, the provider's sign-in stood in (decision 0091): `first` the bytes that came
/// after the `CONNECT`'s head, then the connection's, until it is answered or ends.
async fn in_tls(
    mut conn: Conn,
    config: &alloc::sync::Arc<rustls::ServerConfig>,
    first: Vec<u8>,
    rules: &mut Rules,
) {
    let mut session = match tunnel::Session::new(config.clone()) {
        Ok(s) => s,
        Err(why) => {
            event("probe-tunnel-request", &[("refused", why)]);
            return;
        }
    };
    let mut first = Some(first).filter(|f| !f.is_empty());
    loop {
        let bytes = match first.take() {
            Some(f) => f,
            None => conn.read().await,
        };
        let Some(sign_ins) = rules.sign_ins_mut() else {
            return;
        };
        let step = session.feed(&bytes, sign_ins);
        let given = sign_ins.given();
        if !step.out.is_empty() {
            conn.write(step.out).await;
        }
        if let Some(served) = step.served {
            event(
                "probe-tunnel-request",
                &[
                    ("line", served.line),
                    ("status", served.status.to_string()),
                    ("given", given.to_string()),
                ],
            );
        }
        if step.done {
            return;
        }
    }
}

async fn serve() -> Result<(), String> {
    let setting = |key: &str| wasi::config::store::get(key).ok().flatten();
    if let Some(life) = setting(&format!("{SIGN_IN_KEY_PREFIX}life")) {
        let script = setting(&format!("{SIGN_IN_KEY_PREFIX}script"));
        let stand_in = SignInStandIn::from_settings(&life, script.as_deref())?;
        return serve_sign_in(stand_in).await;
    }
    let listener =
        TcpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("create: {e:?}"))?;
    listener
        .bind(to_wit(SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT))))
        .map_err(|e| format!("bind: {e:?}"))?;
    let mut incoming = listener.listen().map_err(|e| format!("listen: {e:?}"))?;
    event("probe-listening", &[("port", PORT.to_string())]);
    let provider = match (setting(PROVIDER_HOST_KEY), setting(PROVIDER_KEY_KEY)) {
        (Some(host), Some(key)) => Some(Provider {
            host: host.trim().to_ascii_lowercase(),
            key: key.trim().to_owned(),
        }),
        _ => None,
    };
    let federation: Vec<(String, String)> = [
        "issuer",
        "keys",
        "rule",
        "organization",
        "account",
        "workspace",
        "subject",
        "audience",
        "lifetime",
        "ahead",
        "revoke-after",
    ]
    .iter()
    .filter_map(|n| setting(&format!("{FEDERATION_KEY_PREFIX}{n}")).map(|v| ((*n).to_owned(), v)))
    .collect();
    let mut rules = match (provider, Federation::from_settings(&federation)) {
        (Some(p), Some(Ok(f))) => Rules::with_federation(p, f),
        (_, Some(Err(why))) => return Err(why),
        (None, Some(Ok(_))) => return Err("federation: a provider's host and key first".into()),
        (Some(p), None) if setting(PROVIDER_SIGN_INS_KEY).is_some() => {
            let life = setting(PROVIDER_SIGN_INS_KEY).unwrap_or_default();
            let life = life
                .trim()
                .parse()
                .map_err(|_| format!("{PROVIDER_SIGN_INS_KEY}={life:?}: seconds"))?;
            let rules = Rules::with_sign_ins(p, life);
            match setting(PROVIDER_SIGN_INS_REVOKE_KEY) {
                Some(after) => {
                    let after: u64 = after.trim().parse().map_err(|_| {
                        format!("{PROVIDER_SIGN_INS_REVOKE_KEY}={after:?}: seconds")
                    })?;
                    rules.revoking_at(now_s().saturating_add(after))
                }
                None => rules,
            }
        }
        (Some(p), None) if setting(PROVIDER_SIGN_IN_KEY).is_some() => {
            let refused = setting(PROVIDER_SIGN_IN_KEY)
                .unwrap_or_default()
                .split(',')
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            Rules::with_sign_in(p, refused)
        }
        (provider, None) => Rules::with_provider(provider),
    };
    let tls = match rules.sign_ins_mut() {
        Some(_) => Some(tunnel::config()?),
        None => None,
    };
    while let Some(socket) = incoming.next().await {
        if rules.revoke_due(now_s()) {
            event("probe-revoked", &[("all", "yes".to_owned())]);
        }
        if let Some((mut conn, ms, bytes)) =
            serve_one(Conn::new(socket), &mut rules, tls.as_ref()).await
        {
            wit_bindgen::spawn_local(async move {
                let now = wasip3::clocks::monotonic_clock::now();
                let at = now.saturating_add(ms.saturating_mul(1_000_000));
                wasip3::clocks::monotonic_clock::wait_until(at).await;
                conn.write(bytes).await;
            });
        }
    }
    Ok(())
}

/// The sign-in device's stand-in (decision 0091): listens on the device's port and answers each
/// lease ask by its script, one connection at a time, journalling `probe-sign-in` with the ask's
/// line, the answer's status and the number of the token held, never a token.
async fn serve_sign_in(mut stand_in: SignInStandIn) -> Result<(), String> {
    let listener =
        TcpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("create: {e:?}"))?;
    let port = bramble_sign_in_lease::PORT;
    listener
        .bind(to_wit(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))))
        .map_err(|e| format!("bind: {e:?}"))?;
    let mut incoming = listener.listen().map_err(|e| format!("listen: {e:?}"))?;
    event("probe-listening", &[("port", port.to_string())]);
    while let Some(socket) = incoming.next().await {
        let mut conn = Conn::new(socket);
        let Some(Ok((h, _))) = request(&mut conn).await else {
            continue;
        };
        let now_ms = wasip3::clocks::system_clock::now();
        let now_ms = u64::try_from(now_ms.seconds)
            .unwrap_or(0)
            .saturating_mul(1_000)
            .saturating_add(u64::from(now_ms.nanoseconds / 1_000_000));
        let (answer, line) = stand_in.answer(now_ms);
        let mut fields = vec![("line", h.line.clone())];
        fields.extend(line);
        event("probe-sign-in", &fields);
        if let Some(a) = answer {
            let (status, body) = a.encode();
            let head = format!(
                "HTTP/1.1 {status} Answer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let mut bytes = head.into_bytes();
            bytes.extend_from_slice(&body);
            conn.write(bytes).await;
        }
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
