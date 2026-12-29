//! What a request's `Host` names to this router, answer by answer.

use super::*;

/// The app a request goes to, or its refusal.
type Named<A> = Result<A, (u16, &'static str)>;

/// A map in which the app `noticeboard` states the LAN name `board`, and `web` none.
struct Board;

impl AppNames for Board {
    fn local(&self, label: &str) -> Option<Name> {
        (label == "board").then(|| Name::new("noticeboard").unwrap())
    }

    fn localhost(&self, label: &str) -> Option<Name> {
        self.local(label).or_else(|| Name::new(label))
    }
}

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
    let from = SocketAddr::from(([10, 0, 0, 9], 4000));
    read_request(&head, from, &Board, false).map(|(asked, ..)| asked.app.to_string())
}

#[test]
fn a_host_names_an_app() {
    const NO_NAME: (u16, &str) = (404, "no app has this LAN name");
    const NO_APP: (u16, &str) = (400, "the Host field names no app");
    const NOT_OURS: (u16, &str) = (421, "not a name this box serves");
    const ONE: (u16, &str) = (400, "one Host field names the app");
    let table: [(&[&[u8]], Named<&str>); 37] = [
        // An app's own name, alone, on the device itself or in a home's domain (decision 0015).
        (&[b"web"], Ok("web")),
        (&[b"web:80"], Ok("web")),
        (&[b"web."], Ok("web")),
        (&[b"web:abc"], Ok("web")),
        (&[b"web.localhost:47080"], Ok("web")),
        (&[b"web.home.arpa"], Ok("web")),
        // On the machine itself, a LAN name first (decision 0092).
        (&[b"board.localhost:47080"], Ok("noticeboard")),
        (&[b"BOARD.Localhost."], Ok("noticeboard")),
        (&[b"board.home.arpa"], Ok("board")),
        (&[b"not_a_name.localhost"], Err(NO_APP)),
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

/// The router on its own, of a box in no mesh, at `ms`.
fn at<R>(
    ingress: &mut Ingress,
    ms: u64,
    f: impl FnOnce(&mut Ingress, &mut Ctx<'_>) -> R,
) -> (R, Vec<Effect>) {
    let (r, effects, _) = within(ingress, None, ms, f);
    (r, effects)
}

/// The same, of a box whose core is `core`, which has a workbench if it has a core; and its lines.
fn within<R>(
    ingress: &mut Ingress,
    core: Option<&mut Core>,
    ms: u64,
    f: impl FnOnce(&mut Ingress, &mut Ctx<'_>) -> R,
) -> (R, Vec<Effect>, Vec<String>) {
    beside(ingress, &workbench::tests::bench(), core, ms, f)
}

/// The same, with this workbench.
fn beside<R>(
    ingress: &mut Ingress,
    bench: &Workbench,
    core: Option<&mut Core>,
    ms: u64,
    f: impl FnOnce(&mut Ingress, &mut Ctx<'_>) -> R,
) -> (R, Vec<Effect>, Vec<String>) {
    let key = bramble_keys::SecretKey::from_bytes(&[7; 32]);
    let mut net = Net::new(key.node_id(), None);
    let mut cx = Ctx {
        now: Time::from_millis(ms),
        wall: ms,
        workbench: core.is_some().then_some(bench),
        core,
        net: &mut net,
        effects: Vec::new(),
        requests: Vec::new(),
    };
    let r = f(ingress, &mut cx);
    let lines = cx.requests.into_iter().filter_map(|r| match r {
        Request::Print(l) => Some(l.trim_end().to_owned()),
        _ => None,
    });
    (r, cx.effects, lines.collect())
}

/// The workbench's page (decisions 0096 and 0127): at the machine's loopback alone, by its name, each request asked of the
/// core, no other site's page let in, and nobody who shows nothing.
#[test]
fn the_workbenchs_page_is_its_machines_alone() {
    const YES: &str = "access yes point=ingress principal=anyone action=invoke \
                       resource=system/service/workbench";
    let mut core = workbench::tests::core(0);
    // What a request at `door` comes to: the device connected to, or the status answered.
    let mut ask =
        |door, from: &str, host: &str, more: &str| -> (Result<SocketAddr, String>, String) {
            let mut i = Ingress::default();
            let from = SocketAddr::new(from.parse().unwrap(), 50_000);
            let shows = workbench::tests::key().text();
            let head = format!(
                "POST /keys HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {shows}\r\n{more}\r\n"
            );
            let (_, effects, lines) = within(&mut i, Some(&mut core), 5, |i, cx| {
                let id = i.accepted(cx, door, from);
                i.bytes(cx, id, head.as_bytes());
            });
            let to = effects.iter().find_map(|e| match e {
                Effect::ClientConnect { to, .. } => Some(Ok(*to)),
                Effect::ClientWrite { bytes, .. } => {
                    let text = String::from_utf8_lossy(bytes);
                    Some(Err(text.get(9..12).unwrap_or_default().to_owned()))
                }
                _ => None,
            });
            (
                to.expect("sent on or answered"),
                lines.first().cloned().unwrap_or_default(),
            )
        };
    let uplink = "192.0.2.254";
    let page: SocketAddr = "169.254.1.6:80".parse().unwrap();
    for host in ["workbench.localhost:8023", "WORKBENCH.localhost.:8023"] {
        let own = format!("Origin: http://{host}\r\nSec-Fetch-Site: same-origin\r\n");
        for more in ["", own.as_str()] {
            let (to, line) = ask(Door::Loopback, uplink, host, more);
            assert_eq!(to, Ok(page), "{host} {more:?}");
            assert!(line.starts_with(YES), "{line}");
        }
        // Another site open in the same browser, however it says so; one of the mesh's apps too.
        for more in [
            "Origin: https://elsewhere.example\r\n",
            "Origin: null\r\n",
            "Origin: http://board.localhost:8023\r\n",
            "Origin: http://127.0.0.1:8080\r\n",
            "Sec-Fetch-Site: cross-site\r\nSec-Fetch-Mode: no-cors\r\n",
            "Origin: https://elsewhere.example\r\nSec-Fetch-Site: cross-site\r\n",
        ] {
            let (to, line) = ask(Door::Loopback, uplink, host, more);
            assert_eq!(to, Err("403".to_owned()), "{host} {more:?}");
            assert!(line.contains("code=condition missing=page"), "{line}");
        }
    }
    // A name a stranger pointed at the machine, and the machine's own, whose cookies go to other ports' programs; and the LAN's door, where it is no name.
    for (host, no) in [
        ("evil.example:8023", "421"),
        ("127.0.0.1:8023", "421"),
        ("[::1]:8023", "421"),
        ("localhost:8023", "404"),
    ] {
        assert_eq!(
            ask(Door::Loopback, uplink, host, "").0,
            Err(no.into()),
            "{host}"
        );
    }
    assert_eq!(
        ask(Door::Lan, "10.0.0.9", "127.0.0.1", "").0,
        Err("421".into())
    );
    assert_eq!(
        ask(Door::Lan, "10.0.0.9", "workbench", "").0,
        Err("404".into())
    );
    // The workbench itself is no visitor, at either door.
    for door in [Door::Lan, Door::Loopback] {
        for from in ["169.254.1.6", "fe80::6"] {
            let (to, line) = ask(door, from, "workbench.localhost", "");
            assert_eq!(to, Err("403".to_owned()));
            assert!(line.starts_with("access no point=connect-out"), "{line}");
        }
    }
}

/// Every path of the workbench's wants what the box's key makes (decision 0127): a browser gets the cookie for a ticket, on a page that leads on, and
/// none of it goes to the device; a refusal is a page for a browser and words for a program.
#[test]
fn the_workbench_opens_by_the_boxs_key_alone() {
    let mut core = workbench::tests::core(0);
    let key = workbench::tests::key();
    // What is connected to, what is sent there, and what is answered.
    let mut ask = |line: &str, more: &str| -> (bool, String) {
        let mut i = Ingress::default();
        let from = SocketAddr::from(([192, 0, 2, 254], 50_000));
        let head = format!("{line} HTTP/1.1\r\nHost: workbench.localhost:8023\r\n{more}\r\n");
        let (_, effects, lines) = within(&mut i, Some(&mut core), 5_000, |i, cx| {
            let id = i.accepted(cx, Door::Loopback, from);
            i.bytes(cx, id, head.as_bytes());
        });
        assert!(
            lines
                .iter()
                .all(|l| !l.contains("ticket") && !l.contains(&key.text())),
            "{lines:?}"
        );
        let up = effects.iter().find_map(|e| match e {
            Effect::ClientConnect { client, .. } => Some(*client),
            _ => None,
        });
        let effects = match up {
            Some(up) => within(&mut i, Some(&mut core), 5_000, |i, cx| i.connected(cx, up)).1,
            None => effects,
        };
        let said = effects.iter().find_map(|e| match e {
            Effect::ClientWrite { bytes, .. } => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        });
        (up.is_some(), said.expect("sent on or answered"))
    };
    let html = "Accept: text/html,*/*\r\n";
    let every = [
        "GET /",
        "GET /?view",
        "GET /screen",
        "POST /keys",
        "POST /size",
        "GET /hears",
        "POST /hears/1",
        "DELETE /hears/1",
        "GET /apps/a.wasm",
        "GET /anything/else",
        "PUT /files/a",
        "HEAD /",
        "OPTIONS /keys",
    ];
    let address = key.address("/", 5_000);
    let (sent, entry) = ask(&format!("GET {address}"), html);
    assert!(!sent && entry.starts_with("HTTP/1.1 200 "), "{entry}");
    for field in [
        "Refresh: 0; url=/\r\n",
        "Referrer-Policy: no-referrer\r\n",
        "Cache-Control: no-store\r\n",
        "; HttpOnly; SameSite=Strict\r\n",
    ] {
        assert!(entry.contains(field), "{field}: {entry}");
    }
    let cookie = entry
        .split_once("Set-Cookie: ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    let other = "bramble-00000000=0000000000000000000000000000000000000000000000000000000000000000";
    for line in every {
        for no in [
            String::new(),
            format!("Cookie: {other}\r\n"),
            format!("Authorization: Bearer {}\r\n", "0".repeat(64)),
        ] {
            let (sent, said) = ask(line, &no);
            assert!(
                !sent && said.starts_with("HTTP/1.1 403 ") && said.contains("text/plain"),
                "{line}: {said}"
            );
        }
        for yes in [
            format!("Cookie: a=b; {cookie}\r\n"),
            format!("Authorization: Bearer {}\r\n", key.text()),
        ] {
            let (sent, said) = ask(line, &yes);
            assert!(sent && said.starts_with(line), "{line}: {said}");
            let lower = said.to_lowercase();
            assert!(
                !lower.contains("cookie") && !lower.contains("authorization"),
                "{said}"
            );
        }
        // The cookie that a page of another site has its browser send.
        let cross = format!(
            "Cookie: {cookie}\r\nSec-Fetch-Site: cross-site\r\nSec-Fetch-Mode: no-cors\r\n"
        );
        assert!(ask(line, &cross).1.starts_with("HTTP/1.1 403 "), "{line}");
    }
    // The ticket again; and what a person reads.
    let (sent, said) = ask(&format!("GET {address}"), html);
    assert!(
        !sent && said.starts_with("HTTP/1.1 403 ") && said.contains("text/html"),
        "{said}"
    );
    assert!(
        said.contains("ctl &lt;the box's directory> workbench address"),
        "{said}"
    );
}

/// While its host makes it ready, the workbench's page says how far it is and asks again by itself, and so it does
/// while the device starts; an app's never does.
#[test]
fn the_workbenchs_page_says_how_far_it_is() {
    let mut core = workbench::tests::core(0);
    let mut bench = workbench::tests::bench();
    let mut ask = |bench: &Workbench, host: &str, ms: u64| {
        let mut i = Ingress::default();
        let shows = workbench::tests::key().text();
        let head =
            format!("GET / HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {shows}\r\n\r\n");
        let from = SocketAddr::from(([192, 0, 2, 254], 50_000));
        let (id, mut effects, _) = beside(&mut i, bench, Some(&mut core), ms, |i, cx| {
            let id = i.accepted(cx, Door::Loopback, from);
            i.bytes(cx, id, head.as_bytes());
            id
        });
        // A device that nobody is at.
        if let Some(up) = effects.iter().find_map(|e| match e {
            Effect::ClientConnect { client, .. } if *client != id => Some(*client),
            _ => None,
        }) {
            let refused = |i: &mut Ingress, cx: &mut Ctx<'_>| i.connect_failed(cx, up);
            effects = beside(&mut i, bench, Some(&mut core), ms, refused).1;
        }
        let said = effects.iter().find_map(|e| match e {
            Effect::ClientWrite { bytes, .. } => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        });
        said.expect("answered")
    };
    let page = "workbench.localhost:8023";
    assert!(!ask(&bench, page, 5).contains("Refresh"));
    bench.is_made_by_its_host();
    bench
        .making(&["making", "workbench", "3", "17"], 5)
        .unwrap();
    let said = ask(&bench, page, 5);
    assert!(
        said.starts_with("HTTP/1.1 503 ") && said.contains("\r\nRefresh: 2\r\n"),
        "{said}"
    );
    assert!(said.contains(": 3 of 17 parts."), "{said}");
    assert!(!ask(&bench, "board.localhost:8023", 5).contains("Refresh"));
    bench.making(&["making", "workbench", "ready"], 5).unwrap();
    let said = ask(&bench, page, 6);
    assert!(
        said.contains("does not answer") && said.contains("Refresh"),
        "{said}"
    );
    assert!(!ask(&bench, page, 500_000).contains("Refresh"));
    bench
        .making(&["making", "workbench", "failed", "why"], 5)
        .unwrap();
    let said = ask(&bench, page, 6);
    assert!(
        said.contains("without its workbench: why") && !said.contains("Refresh"),
        "{said}"
    );
}

/// What the machine's own programs may hold open leaves the LAN's visitors theirs (decision 0092).
#[test]
fn the_loopbacks_connections_are_bounded_apart() {
    let mut i = Ingress::default();
    let from = SocketAddr::from(([192, 0, 2, 254], 50_000));
    let open = |i: &mut Ingress, door| {
        let (id, effects) = at(i, 0, |i, cx| i.accepted(cx, door, from));
        (id, matches!(effects[..], [Effect::ClientRead { .. }]))
    };
    for _ in 0..MAX_LOOPBACK {
        assert!(open(&mut i, Door::Loopback).1);
    }
    let (past, taken) = open(&mut i, Door::Loopback);
    assert!(!taken, "answered 503 and closed");
    at(&mut i, 0, |i, cx| i.written(cx, past));
    for _ in 0..MAX_CONNECTIONS - MAX_LOOPBACK {
        assert!(open(&mut i, Door::Lan).1);
    }
    assert!(!open(&mut i, Door::Lan).1);
}

/// A client that never takes the end of its answer is let go.
#[test]
fn a_reader_that_stops_is_let_go() {
    let mut i = Ingress::default();
    let from = SocketAddr::from(([192, 0, 2, 254], 50_000));
    let (id, _) = at(&mut i, 0, |i, cx| i.accepted(cx, Door::Loopback, from));
    let ((), said) = at(&mut i, 5, |i, cx| {
        i.bytes(cx, id, b"GET / HTTP/1.1\r\n\r\n")
    });
    assert!(matches!(said[..], [Effect::ClientWrite { .. }]), "400");
    assert_eq!(i.next_deadline(), Some(Time::from_millis(5 + RELAY_IDLE)));
    let ((), early) = at(&mut i, 4 + RELAY_IDLE, |i, cx| i.tick(cx));
    assert!(early.is_empty());
    let ((), late) = at(&mut i, 5 + RELAY_IDLE, |i, cx| i.tick(cx));
    assert!(matches!(late[..], [Effect::ClientDrop { client }] if client == id));
    assert_eq!(i.next_deadline(), None);
}

/// Visitors of an answer that has no end, who leave while it stands still: each is let go at once, with its replica's
/// connection, and the next is let in.
#[test]
fn who_leaves_a_long_answer_gives_the_place_back() {
    let shows = workbench::tests::key().text();
    let asks = format!(
        "GET /screen HTTP/1.1\r\nHost: workbench.localhost\r\nAuthorization: Bearer {shows}\r\n\r\n"
    );
    let mut core = workbench::tests::core(0);
    let mut i = Ingress::default();
    let from = SocketAddr::from(([192, 0, 2, 254], 50_000));
    let reads = |e: &[Effect], of| {
        e.iter()
            .any(|e| matches!(e, Effect::ClientRead { client, .. } if *client == of))
    };
    for n in 0..3 * MAX_LOOPBACK {
        let mut does = |i: &mut Ingress, f: &mut dyn FnMut(&mut Ingress, &mut Ctx<'_>)| {
            within(i, Some(&mut core), 5, |i, cx| f(i, cx)).1
        };
        let mut id = 0;
        let asked = does(&mut i, &mut |i, cx| {
            id = i.accepted(cx, Door::Loopback, from);
            i.bytes(cx, id, asks.as_bytes());
        });
        let up = asked.iter().find_map(|e| match e {
            Effect::ClientConnect { client, .. } => Some(*client),
            _ => None,
        });
        let up = up.unwrap_or_else(|| panic!("visitor {n} is not let in"));
        assert!(reads(&asked, id));
        // It may leave before the replica is there, before it answers, or after.
        if n % 3 > 0 {
            does(&mut i, &mut |i, cx| i.connected(cx, up));
        }
        if n % 3 > 1 {
            let head = b"HTTP/1.1 200 OK\r\n\r\n";
            does(&mut i, &mut |i, cx| i.bytes(cx, up, head));
            does(&mut i, &mut |i, cx| i.written(cx, id));
        }
        // What it says besides is not kept, and its end is still waited for.
        let more = does(&mut i, &mut |i, cx| i.bytes(cx, id, b"more"));
        assert!(matches!(more[..], [Effect::ClientRead { client, .. }] if client == id));
        let left = does(&mut i, &mut |i, cx| i.eof(cx, id));
        let dropped = |of| {
            let it = |e: &Effect| matches!(e, Effect::ClientDrop { client } if *client == of);
            left.iter().any(it)
        };
        assert!(dropped(id) && dropped(up));
        assert!(i.downs.is_empty() && i.ups.is_empty());
    }
}

/// An answer that is whole is written to the end, though the visitor said its last before.
#[test]
fn the_end_of_an_answer_waits_for_nobodys_word() {
    let mut i = Ingress::default();
    let from = SocketAddr::from(([192, 0, 2, 254], 50_000));
    let (id, _) = at(&mut i, 0, |i, cx| i.accepted(cx, Door::Loopback, from));
    at(&mut i, 5, |i, cx| {
        i.bytes(cx, id, b"GET / HTTP/1.1\r\n\r\n")
    });
    assert!(at(&mut i, 5, |i, cx| i.eof(cx, id)).1.is_empty());
    let done = at(&mut i, 5, |i, cx| i.written(cx, id)).1;
    assert!(matches!(done[..], [Effect::ClientClose { client }] if client == id));
}

/// A box with so many replicas of `web`, and one visitor who asked for its page at 0 ms.
struct Asks {
    ingress: Ingress,
    net: Net,
    visitor: ClientId,
}

impl Asks {
    fn of(replicas: u8) -> (Self, Vec<Effect>) {
        let mut asks = Asks {
            ingress: Ingress::default(),
            net: crate::net::tests::with_web(replicas),
            visitor: 0,
        };
        let said = asks.asks(0);
        (asks, said)
    }

    /// A visitor asks for the page at `ms`.
    fn asks(&mut self, ms: u64) -> Vec<Effect> {
        let from = SocketAddr::from(([10, 0, 0, 9], 4_000));
        let mut visitor = 0;
        let said = self.at(ms, |i, cx| {
            visitor = i.accepted(cx, Door::Lan, from);
            i.bytes(cx, visitor, b"GET / HTTP/1.1\r\nHost: web\r\n\r\n");
        });
        self.visitor = visitor;
        said
    }

    fn at(&mut self, ms: u64, f: impl FnOnce(&mut Ingress, &mut Ctx<'_>)) -> Vec<Effect> {
        let mut cx = Ctx {
            now: Time::from_millis(ms),
            wall: ms,
            workbench: None,
            core: None,
            net: &mut self.net,
            effects: Vec::new(),
            requests: Vec::new(),
        };
        f(&mut self.ingress, &mut cx);
        cx.effects
    }

    fn deadline(&self) -> Option<u64> {
        self.ingress.next_deadline().map(Time::as_millis)
    }

    /// What the visitor was written, if anything: its status.
    fn status(&self, said: &[Effect]) -> Option<String> {
        said.iter().find_map(|e| match e {
            Effect::ClientWrite { client, bytes } if *client == self.visitor => {
                Some(String::from_utf8_lossy(bytes.get(9..12)?).into_owned())
            }
            _ => None,
        })
    }
}

/// The connection to a replica that is asked for, and where.
fn connects(said: &[Effect]) -> Option<(ClientId, SocketAddr)> {
    said.iter().find_map(|e| match e {
        Effect::ClientConnect { client, to, .. } => Some((*client, *to)),
        _ => None,
    })
}

/// The only replica of an app is waited for on a busy device, and the visitor has its answer.
#[test]
fn the_only_replica_may_be_slow_to_connect() {
    let (mut asks, said) = Asks::of(1);
    let (up, _) = connects(&said).expect("one replica");
    assert_eq!(asks.deadline(), Some(CONNECT_TIME));
    assert!(asks.at(CONNECT_TIME, |i, cx| i.tick(cx)).is_empty());
    assert_eq!(asks.deadline(), Some(LAST_CONNECT_TIME));
    let sent = asks.at(600, |i, cx| i.connected(cx, up));
    assert!(matches!(&sent[0], Effect::ClientWrite { client, .. } if *client == up));
    let answer = b"HTTP/1.1 200 OK\r\n\r\nhere";
    let said = asks.at(610, |i, cx| i.bytes(cx, up, answer));
    assert_eq!(asks.status(&said).as_deref(), Some("200"));
}

/// Another replica is turned to as fast as ever; that one is the last then.
#[test]
fn a_silent_replica_costs_little_while_there_is_another() {
    let (mut asks, said) = Asks::of(2);
    let (first, at) = connects(&said).expect("a replica");
    assert!(asks.at(CONNECT_TIME - 1, |i, cx| i.tick(cx)).is_empty());
    let said = asks.at(CONNECT_TIME, |i, cx| i.tick(cx));
    assert!(matches!(said[0], Effect::ClientDrop { client } if client == first));
    let (_, other) = connects(&said).expect("the other");
    assert_ne!(at, other);
    assert!(asks.at(2 * CONNECT_TIME, |i, cx| i.tick(cx)).is_empty());
    let end = CONNECT_TIME + LAST_CONNECT_TIME;
    assert_eq!(asks.deadline(), Some(end));
    let said = asks.at(end, |i, cx| i.tick(cx));
    assert_eq!(asks.status(&said).as_deref(), Some("502"));
}

/// The visitor hears that the only replica is gone: at once if it refuses, and when it was waited for long enough if it
/// is silent. The next visitor's request is sent to it all the same.
#[test]
fn the_only_replica_that_is_gone_is_said_so() {
    let (mut asks, said) = Asks::of(1);
    let (up, at) = connects(&said).expect("one replica");
    let said = asks.at(5, |i, cx| i.connect_failed(cx, up));
    assert_eq!(asks.status(&said).as_deref(), Some("502"));
    let said = asks.asks(10);
    assert_eq!(connects(&said).map(|(_, to)| to), Some(at));
    asks.at(10 + CONNECT_TIME, |i, cx| i.tick(cx));
    let end = 10 + LAST_CONNECT_TIME;
    assert!(asks.at(end - 1, |i, cx| i.tick(cx)).is_empty());
    let said = asks.at(end, |i, cx| i.tick(cx));
    assert_eq!(asks.status(&said).as_deref(), Some("502"));
    let (up, _) = connects(&asks.asks(end + 10)).expect("asked again");
    let sent = asks.at(end + 700, |i, cx| i.connected(cx, up));
    assert!(matches!(&sent[0], Effect::ClientWrite { client, .. } if *client == up));
}
