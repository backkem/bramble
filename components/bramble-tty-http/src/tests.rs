use super::*;

#[test]
fn a_request_is_a_programs_and_says_how_long_it_is() {
    let keys = request(
        "POST",
        "workbench.localhost:8023",
        Some("4b4b"),
        "/keys",
        b"ls\r",
    );
    let text = String::from_utf8(keys.clone()).unwrap();
    assert_eq!(
        text,
        "POST /keys HTTP/1.1\r\nHost: workbench.localhost:8023\r\nConnection: close\r\nAuthorization: Bearer 4b4b\r\nContent-Length: 3\r\n\r\nls\r"
    );
    let (read, head) = bramble_http_wire::request(&keys).unwrap().unwrap();
    assert_eq!(
        (read.method.as_str(), &keys[head..]),
        ("POST", &b"ls\r"[..])
    );
    // A page says where it is from, and is asked about for it.
    for field in ["origin", "sec-fetch-site"] {
        assert_eq!(read.values(field).count(), 0);
    }
    let screen = request("GET", "h", None, "/screen", b"");
    assert!(screen.ends_with(b"close\r\n\r\n"));
}

/// Nothing typed is lost, doubled or out of order, whatever fails and whenever the program goes.
#[test]
fn what_is_typed_arrives_whole_and_in_order() {
    let mut seed = 7u32;
    let mut chance = |of: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) % of
    };
    let (mut link, mut typed, mut arrived) = (Link::default(), Vec::new(), Vec::new());
    let mut under_way: Option<Vec<u8>> = None;
    for n in 0..4000u32 {
        match chance(6) {
            0 => link.joins(),
            1 => link.loses(),
            2 | 3 => {
                let piece = vec![n as u8; chance(20_000) as usize];
                typed.extend_from_slice(&piece);
                link.types(&piece);
            }
            // One request at a time: the next is taken when the one before was answered.
            _ => match under_way.take() {
                None => under_way = link.keys(),
                Some(keys) if chance(3) == 0 => link.puts_back(keys),
                Some(keys) => arrived.extend(keys),
            },
        }
        assert!(
            under_way
                .as_ref()
                .is_none_or(|keys| (1..=PIECE).contains(&keys.len()))
        );
    }
    arrived.extend(under_way.into_iter().flatten());
    link.joins();
    while let Some(keys) = link.keys() {
        arrived.extend(keys);
    }
    assert!(typed == arrived);
}

#[test]
fn a_program_that_is_joined_draws_anew_and_is_told_the_last_size_alone() {
    let mut link = Link::default();
    link.resize(100, 30);
    assert_eq!(link.says_size(), None);
    link.joins();
    assert_eq!(link.says_size(), Some((100, 29)));
    link.resize(90, 20);
    link.resize(80, 1);
    assert_eq!(link.says_size(), Some((80, 2)));
    assert_eq!(link.says_size(), None);
    link.loses();
    link.joins();
    assert_eq!(
        (link.says_size(), link.says_size()),
        (Some((80, 2)), Some((80, 2)))
    );
    link.misses_size();
    assert_eq!(
        [(); 3].map(|()| link.says_size()),
        [Some((80, 2)), Some((80, 2)), None]
    );
}

#[test]
fn who_listens_is_a_number_and_nothing_else() {
    let mut link = Link::default();
    link.told(52, "3");
    link.told(LISTENS, "3; and more");
    link.told(LISTENS, "99999999999");
    assert_eq!((link.listens(), link.is_wanted()), (None, false));
    link.told(LISTENS, "3");
    assert_eq!(
        (link.listens(), link.is_wanted(), link.is_wanted()),
        (Some(3), true, false)
    );
    link.told(LISTENS, "4");
    link.told(LISTENS, "");
    assert_eq!((link.listens(), link.is_wanted()), (None, false));
    link.told(LISTENS, "5");
    link.loses();
    assert_eq!((link.listens(), link.is_wanted()), (None, false));
}
