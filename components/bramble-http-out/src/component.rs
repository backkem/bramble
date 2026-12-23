//! The glue: `bramble-http-exports`' exports, each request and WebSocket on a TCP connection of
//! its own to the proxy, in absolute form, and each tunnel a `CONNECT` there. Compiled for wasm
//! only.

// `export!` needs unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use alloc::string::String;
use bramble_http_exports::bindings::wasi::config::store;
use bramble_http_exports::{Conn, ErrorCode, Exports, Way, error_code};

use bramble_http_wire::{Form, Target};

/// The config key that holds the proxy's address.
const PROXY_KEY: &str = "app.bramble-http-out.proxy";
/// Where an app's replica is told its node takes its requests out (decision 0075): the proxy when
/// [`PROXY_KEY`] is not set.
const APP_OUT_KEY: &str = "app.bramble.out";

/// To the proxy, whatever the target: its scheme and host tell the proxy what to reach.
struct Proxy;

impl Way for Proxy {
    const FORM: Form = Form::Absolute;

    async fn open(_target: &Target) -> Result<Conn, ErrorCode> {
        to_proxy().await
    }

    /// A tunnel through the proxy too: its own `CONNECT` there (decision 0091).
    async fn tunnel(host: String, port: u16) -> Option<Result<Conn, ErrorCode>> {
        Some(match to_proxy().await {
            Ok(conn) => conn.connect_through(&host, port).await,
            Err(e) => Err(e),
        })
    }
}

/// A connection to the proxy.
async fn to_proxy() -> Result<Conn, ErrorCode> {
    let set = store::get(PROXY_KEY).ok().flatten();
    let to = match set.or_else(|| store::get(APP_OUT_KEY).ok().flatten()) {
        Some(v) => bramble_http_wire::proxy_address(&v).map_err(|f| error_code(&f))?,
        None => return Err(ErrorCode::ConfigurationError),
    };
    Conn::connect(to).await
}

type Component = Exports<Proxy>;

bramble_http_exports::bindings::export!(Component with_types_in bramble_http_exports::bindings);
