//! The provider's sign-in endpoints inside a tunnel (decision 0091): what the real sign-in device's
//! tool reaches through its box's `CONNECT`. The made-up server certificate of
//! `components/bramble-http-client/tests/tls` (`relay.test`) ends its TLS; one request is answered
//! per connection, by `bramble-provider-standin`'s [`SignIns`], and the connection closed, as the
//! native stand-in of `brambled`'s check does. Sans-IO: the glue hands each connection's bytes to
//! [`Session::feed`] and sends what it gives back.

use alloc::sync::Arc;

use bramble_provider_standin::sign_in::SignIns;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection};

use crate::head;

/// The made-up server certificate, which names `relay.test`.
const CERTIFICATE: &[u8] = include_bytes!("../../bramble-http-client/tests/tls/server.pem");
/// Its private key, published with it on purpose.
const KEY: &[u8] = include_bytes!("../../bramble-http-client/tests/tls/server.key.der");

/// The token endpoint's path.
pub const TOKEN_PATH: &str = "/v1/oauth/token";
/// Where a sign-out revokes its tokens.
pub const REVOKE_PATH: &str = "/v1/oauth/token/revoke";

/// The largest request it reads inside a tunnel, head and body.
const MAX_REQUEST: usize = 64 * 1024;

/// The TLS server's configuration, made once.
pub fn config() -> Result<Arc<ServerConfig>, String> {
    let chain = vec![CertificateDer::from_pem_slice(CERTIFICATE).map_err(|e| format!("{e:?}"))?];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(KEY.to_vec()));
    let config = ServerConfig::builder_with_provider(Arc::new(rustls_rustcrypto::provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("{e}"))?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|e| format!("{e}"))?;
    Ok(Arc::new(config))
}

/// What one request inside a tunnel was, for the probe's line: never a token or a code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    /// Its request line, `METHOD path HTTP/1.1`.
    pub line: String,
    /// The status it was answered with.
    pub status: u16,
}

/// What [`Session::feed`] gives back.
#[derive(Debug, Default)]
pub struct Step {
    /// Bytes to send on the connection.
    pub out: Vec<u8>,
    /// The request answered in this step, if one was.
    pub served: Option<Served>,
    /// Whether the connection is done: answered and closed, or failed.
    pub done: bool,
}

/// One tunnel's TLS session, from the first byte after the tunnel's `200`.
pub struct Session {
    tls: ServerConnection,
    plain: Vec<u8>,
    answered: bool,
}

impl Session {
    /// A session under `config`.
    pub fn new(config: Arc<ServerConfig>) -> Result<Session, String> {
        Ok(Session {
            tls: ServerConnection::new(config).map_err(|e| format!("{e}"))?,
            plain: Vec::new(),
            answered: false,
        })
    }

    /// Takes `bytes` from the connection (none: it ended) and answers a whole request, if one
    /// came, by `sign_ins`.
    pub fn feed(&mut self, mut bytes: &[u8], sign_ins: &mut SignIns) -> Step {
        let mut step = Step::default();
        if bytes.is_empty() {
            step.done = true;
            return step;
        }
        while !bytes.is_empty() {
            if self.tls.read_tls(&mut bytes).is_err() {
                step.done = true;
                return step;
            }
            if self.tls.process_new_packets().is_err() {
                // The alert rustls has for the client, then done.
                self.write_out(&mut step.out);
                step.done = true;
                return step;
            }
        }
        let mut more = [0u8; 4096];
        loop {
            match std::io::Read::read(&mut self.tls.reader(), &mut more) {
                Ok(0) => break,
                Ok(n) => {
                    self.plain
                        .extend_from_slice(more.get(..n).unwrap_or_default());
                    if self.plain.len() > MAX_REQUEST {
                        step.done = true;
                        return step;
                    }
                }
                Err(_) => break,
            }
        }
        if !self.answered
            && let Some((status, line, body)) = answer(&self.plain, sign_ins)
        {
            self.answered = true;
            let head = format!(
                "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let mut whole = head.into_bytes();
            whole.extend_from_slice(&body);
            let _ = std::io::Write::write_all(&mut self.tls.writer(), &whole);
            self.tls.send_close_notify();
            step.served = Some(Served { line, status });
            step.done = true;
        }
        self.write_out(&mut step.out);
        step
    }

    fn write_out(&mut self, out: &mut Vec<u8>) {
        while self.tls.wants_write() {
            if self.tls.write_tls(out).is_err() {
                break;
            }
        }
    }
}

/// The answer to the request at the start of `plain` once it is whole: its status, its line and
/// its body. The token endpoint's `POST` is the stand-in's exchange; a `POST` to [`REVOKE_PATH`] its
/// revocation; any other request is the
/// API's, `200` for the last access token given and `401` otherwise. A request that cannot be read
/// is answered `400`.
fn answer(plain: &[u8], sign_ins: &mut SignIns) -> Option<(u16, String, Vec<u8>)> {
    let (h, used) = match head(plain)? {
        Ok(read) => read,
        Err(why) => return Some((400, why.to_owned(), b"{}".to_vec())),
    };
    let body = plain.get(used..)?;
    if body.len() < h.length {
        return None;
    }
    let body = body.get(..h.length).unwrap_or_default();
    let field = |name: &str| {
        h.fields
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    };
    let path = h.target.split('?').next().unwrap_or_default();
    if h.method == "POST" && path == TOKEN_PATH {
        let a = sign_ins.exchange(field("content-type"), body);
        return Some((a.status, h.line, a.body));
    }
    if h.method == "POST" && path == REVOKE_PATH {
        sign_ins.revoke(field("content-type"), body);
        return Some((200, h.line, b"{}".to_vec()));
    }
    let status = sign_ins.api(field("authorization"));
    let body: &[u8] = if status == 200 {
        b"{\"content\":\"a made-up answer\"}"
    } else {
        br#"{"type":"error","error":{"type":"authentication_error","message":"invalid bearer token"}}"#
    };
    Some((status, h.line, body.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bramble_provider_standin::sign_in::{ACCESS, CODE, REFRESH};
    use rustls::pki_types::ServerName;
    use rustls::{ClientConfig, ClientConnection, RootCertStore};

    const CA: &[u8] = include_bytes!("../../bramble-http-client/tests/tls/ca.pem");

    fn client() -> ClientConnection {
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from_pem_slice(CA).unwrap())
            .unwrap();
        let config = ClientConfig::builder_with_provider(Arc::new(rustls_rustcrypto::provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        ClientConnection::new(
            Arc::new(config),
            ServerName::try_from("relay.test").unwrap(),
        )
        .unwrap()
    }

    /// One request through a session: what it was answered, its line, and the answer's bytes.
    fn through(request: &[u8], sign_ins: &mut SignIns) -> (Option<Served>, Vec<u8>) {
        let mut session = Session::new(config().unwrap()).unwrap();
        let mut c = client();
        std::io::Write::write_all(&mut c.writer(), request).unwrap();
        let mut served = None;
        let mut answer = Vec::new();
        for _ in 0..20 {
            let mut to_server = Vec::new();
            while c.wants_write() {
                c.write_tls(&mut to_server).unwrap();
            }
            if to_server.is_empty() && served.is_some() {
                break;
            }
            let step = session.feed(&to_server, sign_ins);
            if step.served.is_some() {
                served = step.served;
            }
            let mut back = &step.out[..];
            while !back.is_empty() {
                c.read_tls(&mut back).unwrap();
            }
            c.process_new_packets().unwrap();
            let mut buf = [0u8; 4096];
            while let Ok(n) = std::io::Read::read(&mut c.reader(), &mut buf) {
                if n == 0 {
                    break;
                }
                answer.extend_from_slice(&buf[..n]);
            }
        }
        (served, answer)
    }

    fn post(body: &str) -> Vec<u8> {
        format!(
            "POST {TOKEN_PATH} HTTP/1.1\r\nHost: relay.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    #[test]
    fn a_code_exchanged_then_the_api_and_a_refresh_inside_tls() {
        let mut sign_ins = SignIns::new(30);
        let (served, answer) = through(
            &post(&format!(
                r#"{{"grant_type":"authorization_code","code":"{CODE}","code_verifier":"v"}}"#
            )),
            &mut sign_ins,
        );
        let served = served.unwrap();
        assert_eq!(served.status, 200);
        assert_eq!(served.line, format!("POST {TOKEN_PATH} HTTP/1.1"));
        let text = String::from_utf8(answer).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 "), "{text}");
        assert!(
            text.contains(&format!("\"access_token\":\"{ACCESS}1\"")),
            "{text}"
        );

        let api = |sign_ins: &mut SignIns, token: &str| {
            let request = format!(
                "GET /api/oauth/profile HTTP/1.1\r\nHost: relay.test\r\nAuthorization: Bearer {token}\r\n\r\n"
            );
            through(request.as_bytes(), sign_ins).0.unwrap().status
        };
        assert_eq!(api(&mut sign_ins, &format!("{ACCESS}1")), 200);
        assert_eq!(api(&mut sign_ins, "made-up-other"), 401);

        let (served, _) = through(
            &post(&format!(
                r#"{{"grant_type":"refresh_token","refresh_token":"{REFRESH}1"}}"#
            )),
            &mut sign_ins,
        );
        assert_eq!(served.unwrap().status, 200);
        assert_eq!(sign_ins.given(), 2);
    }

    #[test]
    fn bytes_that_are_not_tls_end_the_session_without_a_panic() {
        let mut session = Session::new(config().unwrap()).unwrap();
        let mut sign_ins = SignIns::new(30);
        let step = session.feed(b"GET / HTTP/1.1\r\n\r\n", &mut sign_ins);
        assert!(step.done);
        assert!(step.served.is_none());
        assert!(session.feed(b"", &mut sign_ins).done);
    }
}
