//! Golden vectors: a box's config as `key=value` lines, in key order, for the shapes the hosts
//! make. Another host that writes a box's config itself (the page, until it reads this crate)
//! is checked against these files. `BRAMBLE_BLESS=1` writes them anew.

use bramble_box::{Apps, Ground, Meet, Parts, Place, Reach, Uplink, WayOut, images, wiring};

/// The box `brambled --box 2` makes: every box on one LAN, its own switch `sw` with the node
/// on port 0 and the router on port 1, discovery on (decision 0057).
fn brambled_box_2() -> (Place, Parts) {
    (
        Place {
            index: 1,
            host: 2,
            lan: "sw".into(),
            node_port: 0,
            router_port: Some(1),
            home_port: None,
            latency: 1_000,
            drawn: None,
            inner: bramble_box::Inner::NATIVE,
        },
        Parts {
            store: true,
            apps: Some(Apps {
                images: images(),
                replica_fuel: Some(4_000_000_000),
                grant: None,
            }),
            discovery: true,
            ..Parts::default()
        },
    )
}

/// The second box at the home site of the sites scenarios with fronts and labels, as the page
/// makes its boxes too (decisions 0026 and 0030): a home router, a contact.
fn site_home_host_2() -> (Place, Parts) {
    (
        Place {
            index: 1,
            host: 2,
            lan: "lan0".into(),
            node_port: 2,
            router_port: Some(3),
            home_port: None,
            latency: 500_000,
            drawn: None,
            inner: bramble_box::Inner::SHARED,
        },
        Parts {
            store: true,
            apps: Some(Apps {
                images: images(),
                replica_fuel: Some(4_000_000_000),
                grant: None,
            }),
            home_router: true,
            front: Some("lan0:13".into()),
            site: Some("home".into()),
            low_power: false,
            name: None,
            reach: Reach::Contact(
                "0101010101010101010101010101010101010101010101010101010101010101\
                 @[fd62:7261:6d00::1]:7000 via 203.0.113.1:6081"
                    .into(),
            ),
            discovery: false,
            peers: Vec::new(),
            out: None,
            uplink: None,
            meet: None,
        },
    )
}

/// The first box at the home site of a place that joins a mesh founded elsewhere, as the page makes
/// a linked tab's box 0 (decision 0062): a reachable box at its home router's outside address, and
/// joining through another place's reachable box, its contact.
fn joined_place_reachable() -> (Place, Parts) {
    let (mut place, mut parts) = site_home_host_2();
    place.index = 0;
    place.host = 1;
    place.node_port = 0;
    place.router_port = Some(1);
    parts.front = Some("lan0:12".into());
    parts.reach = Reach::Both {
        outer: "203.0.113.1:6081".into(),
        contact: "0202020202020202020202020202020202020202020202020202020202020202\
                  @[fd62:7261:6d00::4]:7000 via 203.0.113.3:6081"
            .into(),
    };
    (place, parts)
}

/// The box `brambled --box 1 --meet https://relay.example` makes (decision 0067, section 11.9):
/// a way out to every public address, its router's uplink the default route beside the place's
/// home router, which carries the key's shared Internet; its edge device keeping the box's
/// secrets (decision 0074); its meeting device and home router on
/// a ground drawn from fixed bytes.
fn brambled_box_1_meets() -> (Place, Parts) {
    let (mut place, mut parts) = brambled_box_2();
    place.index = 0;
    place.host = 1;
    place.home_port = Some(2);
    parts.home_router = true;
    parts.out = Some(WayOut {
        edge: Some(("bramble-http-edge-client".into(), Vec::new())),
        relay: Some("https://relay.example".into()),
        rules: Vec::new(),
        keeps_secrets: true,
        sign_in: None,
        workbench: None,
    });
    parts.uplink = Some(Uplink::default());
    parts.meet = Some(Ground::draw([1, 2, 3, 4, 0xa5, 6, 7, 8]).meet(Vec::new()));
    (place, parts)
}

/// The first box of the agent's kit (decision 0075): `brambled`'s box with an app space and a way
/// out, its edge keeping the box's secrets, and the owner's rules of both versions: a device's
/// (version 1) and an app's with its wait and body (version 2).
fn brambled_box_1_agent() -> (Place, Parts) {
    let (mut place, mut parts) = brambled_box_2();
    place.index = 0;
    place.host = 1;
    parts.out = Some(WayOut {
        edge: Some(("bramble-http-edge-client".into(), Vec::new())),
        relay: None,
        rules: vec![
            "out-rule 1 from=169.254.1.4 to=https://elsewhere.example/".into(),
            "out-rule 2 from=app:agent to=https://api.anthropic.com/v1/messages methods=POST \
             secret=anthropic header=x-api-key cap=60 wait=300 body=256"
                .into(),
        ],
        keeps_secrets: true,
        sign_in: None,
        workbench: None,
    });
    parts.uplink = Some(Uplink::default());
    (place, parts)
}

/// The first box of a tab that expanded, as the page makes it (decision 0067, section 13.4): one
/// place, its node meeting for it through the devices the page serves (the meeting image without
/// peers, `bramble-meeting`, and the HTTP edge device whose requests the page makes,
/// `bramble-http-edge-page`), no layer 4 way out, its home router on the LAN switch's port the
/// page's home router had, on a ground drawn from fixed bytes.
fn tab_box_0_meets() -> (Place, Parts) {
    let (mut place, mut parts) = site_home_host_2();
    place.index = 0;
    place.host = 1;
    place.node_port = 0;
    place.router_port = Some(1);
    place.home_port = Some(6);
    parts.front = Some("lan0:12".into());
    // What the page calls the first box of a tab (decision 0093, `web/src/name.ts`).
    parts.name = Some("Chrome on Windows · shed".into());
    parts.reach = Reach::Lan;
    parts.out = Some(WayOut {
        edge: Some(("bramble-http-edge-page".into(), Vec::new())),
        relay: Some("https://relay.example".into()),
        rules: Vec::new(),
        keeps_secrets: false,
        sign_in: None,
        workbench: None,
    });
    let ground = Ground::draw([1, 2, 3, 4, 0xa5, 6, 7, 8]);
    parts.meet = Some(Meet {
        image: ("bramble-meeting".into(), Vec::new()),
        outer: ground.outer.to_string(),
        mac: ground.mac_text(),
    });
    (place, parts)
}

fn text(place: &Place, parts: &Parts) -> String {
    let w = wiring(place, parts).expect("a box");
    let mut out = format!(
        "# devices: {} {} {} {}{}\n",
        w.node,
        w.segment,
        w.system,
        w.router,
        w.front
            .as_deref()
            .map(|f| format!(" {f}"))
            .unwrap_or_default()
    );
    for c in &w.cables {
        out.push_str(&format!(
            "# cable: {}.{} {}.{}\n",
            c.from.0, c.from.1, c.to.0, c.to.1
        ));
    }
    for (k, v) in &w.config {
        out.push_str(&format!("{k}={v}\n"));
    }
    out
}

#[test]
fn the_boxes_hosts_make() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    let bless = std::env::var_os("BRAMBLE_BLESS").is_some();
    for (name, (place, parts)) in [
        ("brambled-box-2", brambled_box_2()),
        ("site-home-host-2", site_home_host_2()),
        ("joined-place-reachable", joined_place_reachable()),
        ("brambled-box-1-meets", brambled_box_1_meets()),
        ("tab-box-0-meets", tab_box_0_meets()),
        ("brambled-box-1-agent", brambled_box_1_agent()),
    ] {
        let got = text(&place, &parts);
        let file = dir.join(format!("{name}.txt"));
        if bless {
            std::fs::create_dir_all(&dir).expect("the vectors' directory");
            std::fs::write(&file, &got).expect("writing a vector");
            continue;
        }
        let want = std::fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("{}: {e} (BRAMBLE_BLESS=1 writes it)", file.display()))
            .replace("\r\n", "\n");
        assert_eq!(got, want, "{name}");
    }
}
