//! The glue: `bramble-http-exports`' three exports, each request and WebSocket on a TCP
//! connection of its own to the proxy, in absolute form. Compiled for wasm only.

// `export!` needs unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use bramble_http_exports::bindings::wasi::config::store;
use bramble_http_exports::{Conn, ErrorCode, Exports, Way, error_code};
use bramble_http_wire::{Form, Target};

/// The config key that holds the proxy's address.
const PROXY_KEY: &str = "app.bramble-http-out.proxy";

/// To the proxy, whatever the target: its scheme and host tell the proxy what to reach.
struct Proxy;

impl Way for Proxy {
    const FORM: Form = Form::Absolute;

    async fn open(_target: &Target) -> Result<Conn, ErrorCode> {
        let to = match store::get(PROXY_KEY) {
            Ok(Some(v)) => bramble_http_wire::proxy_address(&v).map_err(|f| error_code(&f))?,
            _ => return Err(ErrorCode::ConfigurationError),
        };
        Conn::connect(to).await
    }
}

type Component = Exports<Proxy>;

bramble_http_exports::bindings::export!(Component with_types_in bramble_http_exports::bindings);
