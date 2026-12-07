//! The relay's binding (siggy's binding-https-ws.md, doorbell-relay.md §7) at the level a browser
//! offers: requests and their answers, WebSockets and their messages. Building, signing and
//! reading are here; carrying the bytes is the host's.

use siggy_binding::wspost;
use siggy_proto::{AdmissionChallenge, ErrorCode, LogicalRequest, Offer};

/// An HTTPS request to the relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// Its id: the answer comes back with it.
    pub call: u64,
    /// `GET` or `POST`.
    pub method: &'static str,
    /// The whole URL.
    pub url: String,
    /// Its headers.
    pub headers: Vec<(String, String)>,
    /// Its body (empty for a `GET`).
    pub body: Vec<u8>,
}

/// An answer of the relay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// The HTTP status.
    pub status: u16,
    /// The headers the host could read (a browser: those the relay exposes).
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl Answer {
    /// A header, by name in any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// The base URL without a trailing `/`, its WebSocket form, and whether it may be used: `https:`,
/// or `http:` to a loopback address (binding-https-ws.md §1).
pub(crate) fn base(url: &str) -> Result<(String, String), String> {
    let url = url.trim_end_matches('/');
    let (ws, rest) = if let Some(r) = url.strip_prefix("https://") {
        ("wss://", r)
    } else if let Some(r) = url.strip_prefix("http://") {
        let host = r.split(['/', ':']).next().unwrap_or_default();
        let loopback = host == "localhost" || host.starts_with("127.") || r.starts_with("[::1]");
        if !loopback {
            return Err(format!("{url}: plain http only to a loopback address"));
        }
        ("ws://", r)
    } else {
        return Err(format!("{url}: a relay's address starts with https://"));
    };
    Ok((url.to_owned(), format!("{ws}{rest}")))
}

fn code_from_status(status: u16) -> ErrorCode {
    match status {
        400 => ErrorCode::BadRequest,
        401 => ErrorCode::Unauthorized,
        402 => ErrorCode::AdmissionRequired,
        403 => ErrorCode::Forbidden,
        404 => ErrorCode::NotFound,
        413 => ErrorCode::TooLarge,
        422 => ErrorCode::PlaintextSuspected,
        429 => ErrorCode::RateLimited,
        502 => ErrorCode::AdmissionUnavailable,
        503 => ErrorCode::Unavailable,
        _ => ErrorCode::Internal,
    }
}

/// The error an error answer carries (binding-https-ws.md §7): its code and admission offers.
pub(crate) fn refusal(a: &Answer) -> (ErrorCode, Vec<Offer>) {
    let cbor = a
        .header("content-type")
        .is_some_and(|c| c.starts_with(wspost::CONTENT_TYPE_CBOR));
    if cbor
        && let Ok(ch) = AdmissionChallenge::decode(&a.body)
        && let Some(code) = ErrorCode::from_close_code(ch.code)
    {
        return (code, ch.offers);
    }
    if let Some(code) = std::str::from_utf8(&a.body)
        .ok()
        .and_then(|t| ErrorCode::from_name(t.trim()))
    {
        return (code, Vec::new());
    }
    (code_from_status(a.status), Vec::new())
}

/// The code of a refused WebSocket: its close code, or its upgrade's status.
pub(crate) fn closed_code(code: Option<u16>, status: Option<u16>) -> Option<ErrorCode> {
    code.and_then(|c| ErrorCode::from_close_code(u64::from(c)))
        .or_else(|| status.map(code_from_status))
}

/// A signed request's headers: its authentication, and its body's type.
pub(crate) fn headers(req: &LogicalRequest, content: Option<&str>) -> Vec<(String, String)> {
    let mut h = vec![("Siggy-Auth".to_owned(), wspost::encode_auth(&req.auth))];
    if let Some(c) = content {
        h.push(("Content-Type".to_owned(), c.to_owned()));
    }
    h
}

/// The same authentication as WebSocket subprotocols, as a browser must carry it (§2).
pub(crate) fn protocols(req: &LogicalRequest) -> Vec<String> {
    wspost::client_subprotocols(&req.auth).to_vec()
}

/// The offset of this place's clock from the relay's, in seconds, from an answer's `Date`.
pub(crate) fn clock_offset(a: &Answer, now_s: u64) -> Option<i64> {
    let relay = siggy_client::transport::parse_http_date(a.header("date")?)?;
    Some(i64::try_from(now_s).ok()? - i64::try_from(relay).ok()?)
}
