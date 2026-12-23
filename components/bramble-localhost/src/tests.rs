use super::*;

fn settings() -> Settings {
    let pairs = [
        ("ipv4", "10.0.0.10/24"),
        ("app.bramble-localhost.name.pages", "10.0.0.11:80"),
        ("app.bramble-localhost.name.board", "10.0.0.12:8080"),
    ];
    Settings::from_config(pairs.map(|(k, v)| (k.to_owned(), v.to_owned())).into()).unwrap()
}

/// What becomes of `GET <path>` with these `Host` fields: the name and address it goes to, or the
/// status it is answered with.
fn get(path: &str, hosts: &[&str]) -> Result<(String, SocketAddr), u16> {
    let hosts: String = hosts.iter().map(|h| format!("Host: {h}\r\n")).collect();
    let head = format!("GET {path} HTTP/1.1\r\n{hosts}\r\n");
    match settings().read(head.as_bytes()).unwrap() {
        Next::Relay { name, to, .. } => Ok((name, to)),
        Next::Answer(own) => Err(own.status),
    }
}

#[test]
fn a_request_goes_where_its_name_is() {
    let pages = Ok(("pages".to_owned(), "10.0.0.11:80".parse().unwrap()));
    for host in [
        "pages.localhost",
        "pages.localhost:47080",
        "PAGES.LocalHost:1",
        "pages.localhost.",
        "pages.localhost.:47080",
    ] {
        assert_eq!(get("/", &[host]), pages, "{host}");
    }
    let board = Ok(("board".to_owned(), "10.0.0.12:8080".parse().unwrap()));
    assert_eq!(get("/a?b", &["board.localhost:47080"]), board);
}

#[test]
fn any_other_name_goes_nowhere() {
    for (hosts, status) in [
        // Under localhost, and nobody's.
        (&["shop.localhost"][..], 404),
        (&["a.pages.localhost"], 404),
        (&[".localhost"], 404),
        (&["localhost.localhost"], 404),
        // Not under it: a name another site may have pointed here, or no name at all.
        (&["evil.example"], 421),
        (&["pages.evil.example"], 421),
        (&["pages.localhost.evil.example"], 421),
        (&["pageslocalhost"], 421),
        (&["pages.localhost.."], 421),
        (&["pages.local"], 421),
        (&["pages"], 421),
        (&["127.0.0.1:47080"], 421),
        (&["[::1]:47080"], 421),
        (&["pages.localhost, evil.example"], 421),
        (&[""], 421),
        // Not one name.
        (&[], 400),
        (&["pages.localhost", "pages.localhost"], 400),
        (&["pages.localhost", "evil.example"], 400),
    ] {
        assert_eq!(get("/", hosts), Err(status), "{hosts:?}");
    }
    // In absolute form a request names its host twice.
    let absolute = "http://board.localhost/";
    assert_eq!(get(absolute, &["pages.localhost"]), Err(400));
    assert_eq!(get(absolute, &["localhost"]), Err(400));
}

/// The answer to `head`, answered here, as text.
fn own(settings: &Settings, head: &str) -> String {
    match settings.read(head.as_bytes()).unwrap() {
        Next::Answer(own) => String::from_utf8(own.bytes()).unwrap(),
        relayed => panic!("{relayed:?}"),
    }
}

#[test]
fn localhost_alone_lists_the_names() {
    let s = settings();
    let page = own(&s, "GET /?x HTTP/1.1\r\nHost: localhost:47080\r\n\r\n");
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
    let links = "<li><a href=\"//board.localhost:47080/\">board</a></li>\n\
                 <li><a href=\"//pages.localhost:47080/\">pages</a></li>\n";
    assert!(page.contains(links), "{page}");
    let page = own(&s, "GET / HTTP/1.1\r\nHost: localhost.\r\n\r\n");
    assert!(page.contains("\"//pages.localhost/\""), "{page}");
    let head = own(&s, "HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(
        head.ends_with("\r\n\r\n") && !head.contains("Content-Length: 0"),
        "{head}"
    );
    let post = own(&s, "POST / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(
        post.contains(" 405 ") && post.contains("Allow: GET, HEAD\r\n"),
        "{post}"
    );
    assert_eq!(get("/favicon.ico", &["localhost"]), Err(404));
    let none = Settings::from_config(Vec::new()).unwrap();
    assert!(own(&none, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").contains("No names yet"));
}

#[test]
fn a_head_goes_on_once_it_is_whole() {
    let head = "POST /n HTTP/1.1\r\nHost: board.localhost:47080\r\nConnection: keep-alive\r\n\
                Transfer-Encoding: chunked\r\n\r\n";
    let s = settings();
    for cut in 0..head.len() {
        assert_eq!(s.read(&head.as_bytes()[..cut]), None, "{cut}");
    }
    let Next::Relay {
        head: on, taken, ..
    } = s.read(format!("{head}3\r\nabc").as_bytes()).unwrap()
    else {
        panic!("answered here");
    };
    assert_eq!(taken, head.len());
    assert_eq!(
        String::from_utf8(on).unwrap(),
        head.replace("Transfer-Encoding: chunked\r\n", "").replace(
            "Connection: keep-alive",
            "Transfer-Encoding: chunked\r\nConnection: close"
        )
    );
}

#[test]
fn settings_it_cannot_use() {
    let one = |key: &str, value: &str| {
        Settings::from_config(vec![(
            format!("app.bramble-localhost.{key}"),
            value.to_owned(),
        )])
    };
    assert_eq!(one("listen", "0.0.0.0:47080").unwrap().listen.port(), 47080);
    for (key, value) in [
        ("listen", "80"),
        ("name.pages", "pages:80"),
        ("name.Pages", "10.0.0.1:80"),
        ("name.a.b", "10.0.0.1:80"),
        ("name.", "10.0.0.1:80"),
        ("nmae.pages", "10.0.0.1:80"),
    ] {
        assert!(one(key, value).unwrap_err().contains(key), "{key}={value}");
    }
}
