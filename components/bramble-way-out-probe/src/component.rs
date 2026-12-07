//! The glue: exports `wasi:cli/run@0.3.0` (world `wasmnet:app/app`) and tries, in turn, what its
//! settings name, journalling each outcome. Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::future::{Future, poll_fn};
use std::net::SocketAddr;
use std::pin::pin;
use std::task::Poll;

use wasip3::clocks::monotonic_clock;
use wasip3::http::types::{ErrorCode, Fields, Method, Request, Response, Scheme};
use wasip3::sockets::types::{IpAddressFamily, UdpSocket};
use wasmnet_app_kit::{to_std, to_wit};
use wit_bindgen::StreamResult;

use crate::{PREFIX, binding_request, mapped};

wasmnet_app_kit::app_bindings!();

mod ws {
    wit_bindgen::generate!({
        inline: "package bramble:way-out-probe-imports; world ws { import bramble:http/websocket@0.1.0; }",
        path: "../bramble-http-out/wit",
        with: {
            "wasi:http/types@0.3.0": wasip3::http::types,
        },
        generate_all,
    });
}

use ws::bramble::http::websocket::{self, Message};

/// How long each try may take, in ns.
const TRY_NS: u64 = 20_000_000_000;

async fn within<T>(ns: u64, f: impl Future<Output = T>) -> Option<T> {
    let mut f = pin!(f);
    let mut timer = pin!(monotonic_clock::wait_until(
        monotonic_clock::now().saturating_add(ns)
    ));
    poll_fn(|cx| {
        if let Poll::Ready(v) = f.as_mut().poll(cx) {
            return Poll::Ready(Some(v));
        }
        if timer.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        Poll::Pending
    })
    .await
}

fn setting(key: &str) -> Option<String> {
    wasi::config::store::get(&format!("{PREFIX}{key}"))
        .ok()
        .flatten()
        .filter(|v| !v.trim().is_empty())
}

/// One GET: its status, its body's length, and its `bramble-refused` if any.
async fn get(url: &str) -> Result<(u16, usize, String), String> {
    let target = bramble_http_wire::Target::parse(url).map_err(|e| format!("{e:?}"))?;
    let headers = Fields::new();
    let (trailers_writer, trailers) =
        wasip3::wit_future::new::<Result<Option<Fields>, ErrorCode>>(|| Ok(None));
    drop(trailers_writer);
    let (request, _sent) = Request::new(headers, None, trailers, None);
    let scheme = match target.scheme {
        bramble_http_wire::Scheme::Http => Scheme::Http,
        _ => Scheme::Https,
    };
    let set = request.set_method(&Method::Get).is_ok()
        && request.set_scheme(Some(&scheme)).is_ok()
        && request.set_authority(Some(&target.authority)).is_ok()
        && request
            .set_path_with_query(Some(&target.path_and_query))
            .is_ok();
    if !set {
        return Err("a request its parts refuse".into());
    }
    let response = wasip3::http::client::send(request)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let status = response.get_status_code();
    let refused = response
        .get_headers()
        .get("bramble-refused")
        .first()
        .map(|v| String::from_utf8_lossy(v).replace(' ', "_"))
        .unwrap_or_default();
    let (done_writer, done) = wasip3::wit_future::new::<Result<(), ErrorCode>>(|| Ok(()));
    let (mut contents, _trailers) = Response::consume_body(response, done);
    let mut bytes = 0usize;
    loop {
        let (result, data) = contents.read(Vec::with_capacity(16 * 1024)).await;
        if !matches!(result, StreamResult::Complete(_)) {
            break;
        }
        bytes = bytes.saturating_add(data.len());
    }
    drop(done_writer);
    Ok((status, bytes, refused))
}

/// A WebSocket: opened, `one` and `two` said, two messages read, closed.
async fn websocket(url: &str) -> Result<(), String> {
    let c = websocket::open(url.to_owned(), Vec::new(), Vec::new())
        .await
        .map_err(|e| format!("{e:?}"))?;
    event("probe-ws-opened", &[]);
    for text in ["one", "two"] {
        c.send(Message::Text(text.to_owned()))
            .await
            .map_err(|e| format!("{e:?}"))?;
    }
    for _ in 0..2 {
        match c.receive().await {
            Some(Message::Text(t)) => event("probe-ws-message", &[("text", t)]),
            Some(Message::Binary(b)) => {
                event("probe-ws-message", &[("bytes", b.len().to_string())])
            }
            None => return Err("closed early".into()),
        }
    }
    c.close(1000, String::new()).await;
    let code = c.closed().map(|(code, _)| code).unwrap_or(0);
    event("probe-ws-closed", &[("code", code.to_string())]);
    Ok(())
}

/// From one socket: a STUN Binding request to `stun`, then a datagram to the echo at `echo`.
async fn udp(stun: Option<SocketAddr>, echo: Option<SocketAddr>) -> Result<(), String> {
    let socket = UdpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("{e:?}"))?;
    if let Some(stun) = stun {
        let tid = [0x5a; 12];
        socket
            .send(binding_request(tid).to_vec(), Some(to_wit(stun)))
            .await
            .map_err(|e| format!("{e:?}"))?;
        let (answer, _) = socket.receive().await.map_err(|e| format!("{e:?}"))?;
        let at = mapped(&answer, tid).ok_or("not a Binding answer")?;
        event("probe-stun", &[("mapped", at.to_string())]);
    }
    if let Some(echo) = echo {
        socket
            .send(b"ping".to_vec(), Some(to_wit(echo)))
            .await
            .map_err(|e| format!("{e:?}"))?;
        let (back, from) = socket.receive().await.map_err(|e| format!("{e:?}"))?;
        event(
            "probe-udp",
            &[
                ("bytes", back.len().to_string()),
                ("from", to_std(from).to_string()),
            ],
        );
    }
    Ok(())
}

async fn probe() {
    let urls = setting("get").unwrap_or_default();
    for (i, url) in urls.split(',').filter(|u| !u.trim().is_empty()).enumerate() {
        match within(TRY_NS, get(url.trim())).await {
            Some(Ok((status, bytes, refused))) => event(
                "probe-get",
                &[
                    ("index", i.to_string()),
                    ("status", status.to_string()),
                    ("bytes", bytes.to_string()),
                    ("refused", refused),
                ],
            ),
            Some(Err(reason)) => event(
                "probe-get-failed",
                &[("index", i.to_string()), ("reason", reason)],
            ),
            None => event(
                "probe-get-failed",
                &[("index", i.to_string()), ("reason", "timeout".into())],
            ),
        }
    }
    if let Some(url) = setting("ws") {
        match within(TRY_NS, websocket(url.trim())).await {
            Some(Ok(())) => {}
            Some(Err(reason)) => event("probe-ws-failed", &[("reason", reason)]),
            None => event("probe-ws-failed", &[("reason", "timeout".into())]),
        }
    }
    let addr = |key: &str| setting(key).and_then(|v| v.trim().parse::<SocketAddr>().ok());
    let (stun, echo) = (addr("stun"), addr("udp"));
    if stun.is_some() || echo.is_some() {
        match within(TRY_NS, udp(stun, echo)).await {
            Some(Ok(())) => {}
            Some(Err(reason)) => event("probe-udp-failed", &[("reason", reason)]),
            None => event("probe-udp-failed", &[("reason", "timeout".into())]),
        }
    }
    event("probe-done", &[]);
}

struct Probe;

impl exports::wasi::cli::run::Guest for Probe {
    async fn run() -> Result<(), ()> {
        probe().await;
        Ok(())
    }
}

export!(Probe);
