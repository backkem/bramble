//! What a request's `Host` names to this router, answer by answer.

use super::*;

/// The app a request goes to, or its refusal.
type Named<A> = Result<A, (u16, &'static str)>;

/// The app `hosts` (one `Host` field each) name on a box whose one LAN name, `board`, is the app
/// `noticeboard`'s; or the refusal's status and words.
fn app(hosts: &[&[u8]]) -> Named<String> {
    let mut head = b"GET / HTTP/1.1\r\n".to_vec();
    for host in hosts {
        head.extend_from_slice(b"Host: ");
        head.extend_from_slice(host);
        head.extend_from_slice(b"\r\n");
    }
    head.extend_from_slice(b"\r\n");
    let lan = |label: &str| (label == "board").then(|| Name::new("noticeboard").unwrap());
    let from = SocketAddr::from(([10, 0, 0, 9], 4000));
    read_request(&head, from, &lan).map(|(asked, ..)| asked.app.to_string())
}

#[test]
fn a_host_names_an_app() {
    const NO_NAME: (u16, &str) = (404, "no app has this LAN name");
    const NO_APP: (u16, &str) = (400, "the Host field names no app");
    const NOT_OURS: (u16, &str) = (421, "not a name this box serves");
    const ONE: (u16, &str) = (400, "one Host field names the app");
    let table: [(&[&[u8]], Named<&str>); 33] = [
        // An app's own name, alone, on the device itself or in a home's domain (decision 0015).
        (&[b"web"], Ok("web")),
        (&[b"web:80"], Ok("web")),
        (&[b"web."], Ok("web")),
        (&[b"web:abc"], Ok("web")),
        (&[b"web.localhost:47080"], Ok("web")),
        (&[b"web.home.arpa"], Ok("web")),
        (&[b"WEB.Home.Arpa.:80"], Ok("web")),
        (&[b"localhost"], Ok("localhost")),
        (&[b"local"], Ok("local")),
        // A LAN name: the app that has it, and no other (decision 0030).
        (&[b"board.local"], Ok("noticeboard")),
        (&[b"BOARD.LOCAL:80"], Ok("noticeboard")),
        (&[b"web.local"], Err(NO_NAME)),
        (&[b"a_b.local"], Err(NO_NAME)),
        (&[b"board.local."], Ok("noticeboard")),
        // A name a web site points at the box (DNS rebinding), whatever it begins with.
        (&[b"web.evil.example"], Err(NOT_OURS)),
        (&[b"web.evil.example:80"], Err(NOT_OURS)),
        (&[b"web.local.evil.example"], Err(NOT_OURS)),
        (&[b"web.localhost.evil.example"], Err(NOT_OURS)),
        (&[b"web.home.arpa.evil.example"], Err(NOT_OURS)),
        (&[b"evil.example"], Err(NOT_OURS)),
        // More than one label, or none, under an ending.
        (&[b"web.board.local"], Err(NOT_OURS)),
        (&[b"a.web.localhost"], Err(NOT_OURS)),
        (&[b"web.arpa"], Err(NOT_OURS)),
        (&[b"home.arpa"], Err(NOT_OURS)),
        (&[b".local"], Err(NOT_OURS)),
        (&[b"web.."], Err(NOT_OURS)),
        // An address.
        (&[b"10.0.0.1:80"], Err(NOT_OURS)),
        (&[b"[fd00::1]:80"], Err(NOT_OURS)),
        (&[b"[fd00::1]"], Err(NOT_OURS)),
        // What is no name.
        (&[b""], Err(NOT_OURS)),
        (&[b"not_a_name"], Err(NO_APP)),
        // One field says it.
        (&[], Err(ONE)),
        (&[b"web", b"web"], Err(ONE)),
    ];
    for (hosts, want) in table {
        let shown: Vec<_> = hosts.iter().map(|h| h.escape_ascii().to_string()).collect();
        assert_eq!(app(hosts), want.map(str::to_owned), "{shown:?}");
    }
}
