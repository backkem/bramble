//! What a box costs while nothing happens (decision 0110): how often its loop steps, by its
//! own count (`host stats`), and what its devices compute (`host cost`). Two boxes of one owner that
//! met at a relay on the loopback address, as a phone and a machine at home do, then left alone.
//!
//! The check holds the steps of a minute under a bound; the measure, ignored, prints the table of
//! the decision: `cargo test -p brambled --test at_rest -- --ignored --nocapture` (four minutes,
//! with nothing beside it).

mod common;
#[allow(
    dead_code,
    reason = "the meeting's check reads more of the relay than this one"
)]
mod relay;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use common::{BOOT, Host, STEP, booted_id, enter, field, fresh, health, write_key};
use relay::{Relay, tls_file};

/// The most a box's loop may step in a minute at rest: about twice what it does. One that asked
/// every two seconds, checked a tunnel in use and stepped again for its own wakes came to 3,300.
const WAKES: u64 = 2_200;
/// How long two boxes may take to meet.
const MEET: Duration = Duration::from_secs(90);

/// What a box counted so far: its loop's steps, and the fuel of each of its own devices.
struct Count {
    steps: u64,
    fuel: BTreeMap<String, u64>,
}

fn count(h: &mut Host) -> Count {
    let mark = h.mark();
    h.send("host stats");
    h.expect_after(mark, STEP, "what it costs", |l| l.starts_with("host cost "));
    // The lines of its other devices come with that one.
    std::thread::sleep(Duration::from_millis(200));
    h.mark();
    let number = |l: &str, name: &str| field(l, name).and_then(|n| n.parse().ok());
    let lines = &h.seen[mark..];
    Count {
        steps: (lines.iter().find(|l| l.starts_with("host stats ")))
            .and_then(|l| number(l, "steps"))
            .expect("its steps"),
        fuel: (lines.iter().filter(|l| l.starts_with("host cost ")))
            .filter_map(|l| Some((field(l, "device")?.to_owned(), number(l, "fuel")?)))
            .collect(),
    }
}

/// Lets `boxes` settle for `settle`, then counts for `time`: a minute's steps and fuel by device.
fn at_rest(boxes: &mut [Host], settle: Duration, time: Duration) -> Vec<Count> {
    std::thread::sleep(settle);
    let before: Vec<Count> = boxes.iter_mut().map(count).collect();
    std::thread::sleep(time);
    let minute = |n: u64| n * 60 / time.as_secs();
    boxes
        .iter_mut()
        .map(count)
        .zip(before)
        .map(|(now, was)| Count {
            steps: minute(now.steps - was.steps),
            fuel: (now.fuel.into_iter())
                .map(|(d, f)| (d.clone(), minute(f - was.fuel.get(&d).unwrap_or(&0))))
                .collect(),
        })
        .collect()
}

/// Two boxes of one owner that met at `relay`, each up at the other.
fn met(name: &str, relay: &Relay) -> [Host; 2] {
    let root = fresh(name);
    let url = format!("https://{}:{}", bramble_box::HOST_LOOPBACK, relay.port);
    let roots = tls_file("ca.pem");
    let key = root.join("owner.key");
    let secret = bramble_owner::OwnerSecret::from_bytes(&[0x3c; 32]);
    write_key(&key, &format!("{}\n", bramble_owner::encode(&secret)));
    let start = |dir: &Path| {
        let roots = roots.to_str().expect("a path of text");
        let meet = [
            "--meet",
            &url,
            "--way-out",
            "loopback",
            "--roots",
            roots,
            "--discovery",
            "off",
        ];
        let mut h = Host::start(1, dir, 0, &[], &meet);
        h.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
        let ctl = ["ctl".into(), dir.into(), "enter".into(), key.clone().into()];
        let mut tool = Host::spawn("ctl enter", &ctl as &[OsString]);
        assert_eq!(tool.exited(STEP), Some(0), "{}", tool.tail());
        h
    };
    let mut a = start(&root.join("a"));
    a.expect(MEET, "the door kept", |l| {
        l.starts_with("host m0 meeting-say words=door keeping")
    });
    let mut b = start(&root.join("b"));
    let ids = [booted_id(&mut a), booted_id(&mut b)];
    a.expect(MEET, "the other up", |l| health(l, &ids[1], "up"));
    b.expect(MEET, "the other up", |l| health(l, &ids[0], "up"));
    [a, b]
}

#[test]
fn a_box_at_rest_lets_its_machine_sleep() {
    let relay = Relay::start();
    let mut boxes = met("at-rest", &relay);
    let counts = at_rest(&mut boxes, Duration::from_secs(20), Duration::from_secs(20));
    for (h, count) in boxes.iter().zip(&counts) {
        assert!(
            (60..WAKES).contains(&count.steps),
            "{}: {} steps a minute\n{}",
            h.name,
            count.steps,
            h.tail()
        );
    }
}

#[test]
#[ignore = "a measure"]
fn measure_a_minute_at_rest() {
    let minute = Duration::from_secs(60);
    let say = |what: &str, counts: Vec<Count>| {
        for c in counts {
            let all: u64 = c.fuel.values().sum();
            let by: Vec<String> = (c.fuel.iter())
                .map(|(d, f)| format!("{d} {:.1}", *f as f64 / 1e6))
                .collect();
            println!(
                "{what}: {} steps, {:.0} M of fuel: {}",
                c.steps,
                all as f64 / 1e6,
                by.join(", ")
            );
        }
    };
    let root = fresh("at-rest-alone");
    let mut alone = Host::start(1, &root, 0, &[], &["--discovery", "off"]);
    alone.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let id = booted_id(&mut alone);
    enter(&mut alone, &id);
    say("alone", at_rest(&mut [alone], minute / 3, minute));
    let relay = Relay::start();
    let mut boxes = met("at-rest-measure", &relay);
    say("two that met", at_rest(&mut boxes, minute, minute));
}
