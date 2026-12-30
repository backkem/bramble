//! A join room (decision 0090): a place that holds the key keeps a room drawn for one phone, a
//! place with no key calls it by the code, the short code appears at both, and the owner's
//! answer is taken only as the code says. Made-up keys only.

use bramble_meeting::{Event, Join};
use bramble_owner::{
    OwnerSecret, admission_text, decode_join_code, encode_join_code, encode_root, signaller_root,
};

use super::common::{RELAY, Sim, T0};

const OWNER: [u8; 32] = [0x0b; 32];
const SECRET: [u8; 32] = [0x5e; 32];
/// The phone's node id: a public key, as a node's is (made up).
fn node() -> [u8; 32] {
    *OwnerSecret::from_bytes(&[0x40; 32]).owner_key().as_bytes()
}

fn owner() -> OwnerSecret {
    OwnerSecret::from_bytes(&OWNER)
}

/// A keeper (place 0, of `OWNER`'s key) keeping the room of `SECRET`, and the code of it.
fn keeper(sim: &mut Sim, seed: u8) -> (usize, String) {
    let k = sim.start(signaller_root(&owner()), seed);
    let key = *owner().owner_key().as_bytes();
    sim.deliver(
        k,
        Event::Join(Join::Keep {
            secret: SECRET,
            owner: key,
        }),
    );
    let code = encode_join_code(&SECRET, &key, RELAY).unwrap();
    let first = sim.records[k].join().first().cloned();
    assert_eq!(first, Some(format!("code {code}")));
    (k, code)
}

/// A phone with no key that calls `code` as `name`.
fn phone(sim: &mut Sim, seed: u8, code: &str, name: &str) -> usize {
    let p = sim.start_bare(seed);
    let call = Join::Call {
        code: decode_join_code(code).unwrap(),
        node: node(),
        name: name.into(),
    };
    sim.deliver(p, Event::Join(call));
    p
}

fn last(sim: &Sim, p: usize) -> String {
    sim.records[p].join().last().cloned().unwrap_or_default()
}

fn has(sim: &Sim, p: usize, first: &str) -> bool {
    sim.records[p].join().iter().any(|l| l.starts_with(first))
}

/// Runs until the keeper asks, and gives its question's code and node, and the phone's code.
fn until_asked(sim: &mut Sim, k: usize, p: usize) -> (String, String, String) {
    sim.run_until(T0 + 60_000, |s| has(s, k, "asks ") && has(s, p, "check "));
    let lines = sim.records[k].join();
    let asks = lines
        .iter()
        .find_map(|l| l.strip_prefix("asks "))
        .unwrap_or_else(|| {
            panic!(
                "the keeper asks: {lines:?}\nphone: {:?}\nsaid: {:?}\n{:?}",
                sim.records[p].join(),
                sim.records[k].said(),
                sim.records[p].said()
            )
        });
    let (code, node) = asks.rsplit_once(" node=").unwrap();
    let check = sim.records[p]
        .join()
        .iter()
        .find_map(|l| l.strip_prefix("check ").map(str::to_owned))
        .expect("the phone shows its code");
    (code.to_owned(), node.to_owned(), check)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn a_phone_joins_by_the_code_and_the_owners_yes() {
    let mut sim = Sim::new(siggy_admission::Policy::default());
    let (k, code) = keeper(&mut sim, 1);
    let p = phone(&mut sim, 2, &code, "Pixel 10a");
    let (asked, asked_node, check) = until_asked(&mut sim, k, p);
    assert_eq!(asked, check, "both screens show one code");
    assert_eq!(asked.len(), 9, "{asked}");
    assert_eq!(asked_node, hex(&node()));
    let admission = admission_text(&owner(), node()).unwrap();
    sim.deliver(k, Event::JoinAnswer(Some(admission.clone())));
    sim.run_until(T0 + 120_000, |s| {
        has(s, p, "admitted ") && has(s, k, "ended ")
    });
    assert_eq!(
        sim.records[k]
            .join()
            .iter()
            .find(|l| l.starts_with("added ")),
        Some(&"added Pixel 10a".to_owned())
    );
    let admitted = sim.records[p]
        .join()
        .into_iter()
        .find_map(|l| l.strip_prefix("admitted ").map(str::to_owned))
        .unwrap();
    let root = encode_root(&signaller_root(&owner()));
    assert_eq!(admitted, format!("{admission} meet {root} relay={RELAY}"));
    assert!(
        last(&sim, k).starts_with("ended the answer was sent"),
        "{}",
        last(&sim, k)
    );
    // The phone keeps nothing of the room; nothing more is asked of it.
    assert!(sim.places[p].as_ref().unwrap().deadline().is_none());
}

#[test]
fn the_question_holds_nothing_the_caller_chose() {
    // A caller in the middle names itself with the owner's own code: the question must not
    // carry the name, so that the owner compares the code and nothing else.
    let mut sim = Sim::new(siggy_admission::Policy::default());
    let (k, code) = keeper(&mut sim, 3);
    let p = phone(&mut sim, 4, &code, "check 7K2M 0QXR");
    let (asked, _, _) = until_asked(&mut sim, k, p);
    for line in sim.records[k].join() {
        assert!(!line.contains("7K2M"), "{line}");
        assert!(!line.contains("check"), "{line}");
    }
    sim.deliver(
        k,
        Event::JoinAnswer(Some(admission_text(&owner(), node()).unwrap())),
    );
    sim.run_until(T0 + 120_000, |s| has(s, k, "added "));
    assert!(has(&sim, k, "added check 7K2M 0QXR"), "{asked}");
}

#[test]
fn a_no_reaches_the_phone_in_words() {
    let mut sim = Sim::new(siggy_admission::Policy::default());
    let (k, code) = keeper(&mut sim, 5);
    let p = phone(&mut sim, 6, &code, "Pixel 10a");
    until_asked(&mut sim, k, p);
    sim.deliver(k, Event::JoinAnswer(None));
    sim.run_until(T0 + 120_000, |s| has(s, p, "ended "));
    assert_eq!(last(&sim, p), "ended the owner said no");
    assert!(has(&sim, k, "declined"));
    assert!(!has(&sim, p, "admitted"));
}

#[test]
fn the_device_decides_nothing_of_the_answer_its_host_reads() {
    // An admission of another owner is handed on as it came: whether it is taken is the host's
    // to ask the access core (`brambled ctl join`, and the node app), never this device's.
    let mut sim = Sim::new(siggy_admission::Policy::default());
    let (k, code) = keeper(&mut sim, 7);
    let p = phone(&mut sim, 8, &code, "Pixel 10a");
    until_asked(&mut sim, k, p);
    let other = OwnerSecret::from_bytes(&[0x0c; 32]);
    let theirs = admission_text(&other, node()).unwrap();
    sim.deliver(k, Event::JoinAnswer(Some(theirs.clone())));
    sim.run_until(T0 + 120_000, |s| has(s, p, "admitted "));
    let admitted = sim.records[p]
        .join()
        .into_iter()
        .find_map(|l| l.strip_prefix("admitted ").map(str::to_owned))
        .unwrap();
    assert!(admitted.starts_with(&theirs));
}

#[test]
fn an_answer_that_is_not_one_word_is_refused() {
    let mut sim = Sim::new(siggy_admission::Policy::default());
    let (k, code) = keeper(&mut sim, 22);
    let p = phone(&mut sim, 23, &code, "Pixel 10a");
    until_asked(&mut sim, k, p);
    sim.deliver(k, Event::JoinAnswer(Some("two words".into())));
    sim.run_until(T0 + 120_000, |s| has(s, p, "ended "));
    assert_eq!(
        last(&sim, p),
        "ended the answer's admission is not one word of text: refused, nothing kept"
    );
}

#[test]
fn a_used_code_and_a_late_code_find_nobody() {
    let mut sim = Sim::new(siggy_admission::Policy::default());
    let (k, code) = keeper(&mut sim, 9);
    let p = phone(&mut sim, 10, &code, "Pixel 10a");
    until_asked(&mut sim, k, p);
    sim.deliver(k, Event::JoinAnswer(None));
    sim.run_until(T0 + 120_000, |s| has(s, k, "ended "));
    // The same code again, once its room ended: used.
    let used_at = sim.now;
    let again = phone(&mut sim, 11, &code, "Pixel 10a");
    sim.run_until(used_at + 120_000, |s| has(s, again, "ended "));
    assert_eq!(
        last(&sim, again),
        "ended nobody keeps this room: the code was used, ended, or its page closed"
    );
    assert!(sim.now - used_at >= 45_000, "{}", sim.now - used_at);

    // A room kept past its five minutes: the code is late.
    let mut sim = Sim::new(siggy_admission::Policy::default());
    let (k, code) = keeper(&mut sim, 12);
    sim.run_until(T0 + 6 * 60_000, |s| has(s, k, "ended "));
    assert_eq!(
        last(&sim, k),
        "ended five minutes passed: the room ended; make a new code"
    );
    let late = phone(&mut sim, 13, &code, "Pixel 10a");
    sim.run_until(T0 + 8 * 60_000, |s| has(s, late, "ended "));
    assert!(last(&sim, late).starts_with("ended nobody keeps this room"));
}

#[test]
fn a_second_caller_finds_the_room_taken() {
    // Once the first phone's link is made, the room is no longer listened at: a second caller
    // (a photograph of the code) rings nobody and says so; the question and the answer stay the
    // first phone's.
    let mut sim = Sim::new(siggy_admission::Policy::default());
    let (k, code) = keeper(&mut sim, 14);
    let first = phone(&mut sim, 15, &code, "Pixel 10a");
    sim.run_until(T0 + 60_000, |s| has(s, first, "answered"));
    let second = phone(&mut sim, 16, &code, "Somebody");
    let (asked, _, check) = until_asked(&mut sim, k, first);
    assert_eq!(asked, check);
    sim.run_until(T0 + 180_000, |s| has(s, second, "ended "));
    assert_eq!(
        last(&sim, second),
        "ended nobody keeps this room: the code was used, ended, or its page closed"
    );
    sim.deliver(
        k,
        Event::JoinAnswer(Some(admission_text(&owner(), node()).unwrap())),
    );
    sim.run_until(T0 + 240_000, |s| has(s, first, "admitted "));
    assert!(has(&sim, first, "admitted "));
    assert!(!has(&sim, second, "admitted"));
}

#[test]
fn a_phone_answered_but_never_reached_says_what_to_try_on_both_screens() {
    // The relay joins them and no path does (two networks, a VPN): both say what a person can do.
    let mut sim = Sim::new(siggy_admission::Policy::default());
    sim.unreachable = true;
    let (k, code) = keeper(&mut sim, 18);
    let p = phone(&mut sim, 19, &code, "Pixel 10a");
    sim.run_until(T0 + 6 * 60_000, |s| {
        has(s, k, "ended ") && has(s, p, "ended ")
    });
    assert!(has(&sim, k, "answered") && has(&sim, p, "answered"));
    assert!(!has(&sim, k, "asks "));
    assert_eq!(
        last(&sim, k),
        format!("ended {}", crate::join::KEEPER_UNREACHABLE)
    );
    assert_eq!(
        last(&sim, p),
        format!("ended {}", crate::join::PHONE_UNREACHABLE)
    );
}

#[test]
fn two_callers_at_once_give_one_question_of_one_phone() {
    // Two phones call in the same instant: the keeper asks once, with the code one of them shows;
    // the other ends in words, and is never admitted.
    for seed in 0..8u8 {
        let mut sim = Sim::new(siggy_admission::Policy::default());
        let (k, code) = keeper(&mut sim, 30 + seed);
        let a = phone(&mut sim, 40 + seed, &code, "Pixel 10a");
        let b = phone(&mut sim, 50 + seed, &code, "Somebody");
        sim.run_until(T0 + 240_000, |s| {
            has(s, k, "asks ") && (has(s, a, "ended ") || has(s, b, "ended "))
                || has(s, k, "ended ")
        });
        let asks: Vec<String> = sim.records[k]
            .join()
            .into_iter()
            .filter(|l| l.starts_with("asks "))
            .collect();
        assert!(asks.len() <= 1, "{seed}: {asks:?}");
        let checks: Vec<String> = [a, b]
            .iter()
            .flat_map(|p| sim.records[*p].join())
            .filter_map(|l| l.strip_prefix("check ").map(str::to_owned))
            .collect();
        if let Some(asked) = asks.first() {
            let code = asked
                .strip_prefix("asks ")
                .unwrap()
                .split(" node=")
                .next()
                .unwrap();
            assert!(
                checks.iter().any(|c| c == code),
                "{seed}: {asks:?} {checks:?}"
            );
        }
        for p in [a, b] {
            assert!(!has(&sim, p, "admitted"));
        }
        assert!(
            has(&sim, a, "ended ") || has(&sim, b, "ended ") || has(&sim, k, "ended "),
            "{seed}: {:?} {:?} {:?}",
            sim.records[k].join(),
            sim.records[a].join(),
            sim.records[b].join()
        );
    }
}

#[test]
fn a_place_in_a_mesh_calls_no_room_and_a_keyless_one_keeps_none() {
    let mut sim = Sim::new(siggy_admission::Policy::default());
    let (_, code) = keeper(&mut sim, 17);
    let member = sim.start(signaller_root(&owner()), 18);
    let call = Join::Call {
        code: decode_join_code(&code).unwrap(),
        node: node(),
        name: "Pixel 10a".into(),
    };
    sim.deliver(member, Event::Join(call));
    assert_eq!(
        sim.records[member].join(),
        ["ended this place meets its key's places already: a code is for a box in no mesh"]
    );
    let bare = sim.start_bare(19);
    sim.deliver(
        bare,
        Event::Join(Join::Keep {
            secret: SECRET,
            owner: [1; 32],
        }),
    );
    assert_eq!(
        sim.records[bare].join(),
        ["ended this place holds no key: it offers no code"]
    );
}

#[test]
fn the_rooms_secret_is_in_no_line_and_no_request_but_the_code() {
    let mut sim = Sim::new(siggy_admission::Policy::default());
    let (k, code) = keeper(&mut sim, 20);
    let p = phone(&mut sim, 21, &code, "Pixel 10a");
    until_asked(&mut sim, k, p);
    sim.deliver(
        k,
        Event::JoinAnswer(Some(admission_text(&owner(), node()).unwrap())),
    );
    sim.run_until(T0 + 120_000, |s| has(s, p, "admitted "));
    let secret_hex = hex(&SECRET);
    let body = code.split_once(' ').unwrap().0;
    for (q, record) in sim.records.iter().enumerate() {
        for (_, action) in &record.actions {
            // The keeper's first line is the code, for its host to show: there alone.
            if *action == bramble_meeting::Action::JoinSaid(format!("code {code}")) {
                continue;
            }
            let shown = format!("{action:?}");
            assert!(!shown.contains(&secret_hex), "{q}: {shown}");
            assert!(!shown.contains(&body[13..30]), "{q}: {shown}");
            if let bramble_meeting::Action::Request(r) = action {
                let bytes = String::from_utf8_lossy(&r.body);
                assert!(!bytes.contains(&body[13..30]));
            }
        }
    }
}

/// Runs until `p`'s room ended: its last words, and how long after `from`.
fn until_ended(sim: &mut Sim, p: usize, from: u64) -> (String, u64) {
    sim.run_until(from + 8 * 60_000, |s| has(s, p, "ended "));
    (last(sim, p), sim.now - from)
}

#[test]
fn a_clock_the_relay_refuses_is_said_at_once_on_the_side_it_is_wrong() {
    // Ten minutes, the 4 min 20 s of a real machine, and less than a minute, either way.
    for (ahead_s, how) in [
        (-600i64, "10 minutes behind"),
        (600, "10 minutes ahead of"),
        (-260, "4 minutes behind"),
        (260, "4 minutes ahead of"),
        (-45, "45 seconds behind"),
        (20, "20 seconds ahead of"),
    ] {
        let words = format!(
            "ended this device's clock is {how} the relay's, and the relay refuses its requests: \
             set the clock right{}",
            if ahead_s > 0 {
                ", and if this is said again, start Bramble again"
            } else {
                ""
            }
        );
        for keeper_wrong in [true, false] {
            let mut sim = Sim::new(siggy_admission::Policy::default());
            sim.ahead
                .insert(usize::from(!keeper_wrong), ahead_s * 1_000);
            let (k, code) = keeper(&mut sim, 60);
            let p = phone(&mut sim, 61, &code, "Pixel 10a");
            let (wrong, right) = if keeper_wrong { (k, p) } else { (p, k) };
            let (said, after) = until_ended(&mut sim, wrong, T0);
            // The relay's `Date` counts whole seconds, so a short difference may read one off.
            if ahead_s.abs() >= 60 {
                assert_eq!(said, words, "{ahead_s} {keeper_wrong}");
            } else {
                assert!(said.contains(" seconds "), "{said}");
            }
            assert!(after <= 5_000, "{ahead_s} {keeper_wrong}: {after} ms");
            // The other side's clock is right: it hears nothing of a clock.
            let (said, _) = until_ended(&mut sim, right, T0);
            assert!(!said.contains("clock"), "{said}");
        }
    }
}

#[test]
fn a_clock_a_little_off_joins_as_any() {
    let mut sim = Sim::new(siggy_admission::Policy::default());
    sim.ahead.insert(0, -20_000);
    sim.ahead.insert(1, 8_000);
    let (k, code) = keeper(&mut sim, 62);
    let p = phone(&mut sim, 63, &code, "Pixel 10a");
    let (asked, _, check) = until_asked(&mut sim, k, p);
    assert_eq!(asked, check);
}

#[test]
fn a_relay_out_of_reach_is_said_as_that_and_not_as_an_empty_room() {
    // Either side with no way to the relay says so within half a minute.
    for (offline, words) in [
        (0, crate::join::KEEPER_NO_RELAY),
        (1, crate::join::PHONE_NO_RELAY),
    ] {
        let mut sim = Sim::new(siggy_admission::Policy::default());
        sim.offline.insert(offline);
        let (_, code) = keeper(&mut sim, 64);
        phone(&mut sim, 65, &code, "Pixel 10a");
        let (said, after) = until_ended(&mut sim, offline, T0);
        assert_eq!(said, format!("ended {words}"));
        assert!(after <= 30_000, "{after}");
    }
    // A phone whose connection comes back in that time joins.
    let mut sim = Sim::new(siggy_admission::Policy::default());
    sim.offline.insert(1);
    let (k, code) = keeper(&mut sim, 66);
    let p = phone(&mut sim, 67, &code, "Pixel 10a");
    sim.run_until(T0 + 8_000, |_| false);
    sim.offline.clear();
    let (asked, _, check) = until_asked(&mut sim, k, p);
    assert_eq!(asked, check);
}

#[test]
fn a_side_that_leaves_before_the_link_is_heard_at_once() {
    // Answered, and no link yet: the page goes back, or the phone gives up. The other side is told
    // through the relay, also by one that asks proof of work of each message.
    for policy in [siggy_admission::Policy::default(), super::pow::pow(12)] {
        for keeper_leaves in [true, false] {
            let mut sim = Sim::new(policy.clone());
            sim.unreachable = true;
            let (k, code) = keeper(&mut sim, 68);
            let p = phone(&mut sim, 69, &code, "Pixel 10a");
            sim.run_until(T0 + 60_000, |s| {
                has(s, k, "answered") && has(s, p, "answered")
            });
            let from = sim.now;
            let (leaves, stays) = if keeper_leaves { (k, p) } else { (p, k) };
            sim.deliver(leaves, Event::JoinEnd);
            assert_eq!(
                last(&sim, leaves),
                "ended the room was closed: nothing was sent"
            );
            let (said, after) = until_ended(&mut sim, stays, from);
            assert_eq!(
                said,
                if keeper_leaves {
                    "ended the owner's side closed before it answered; ask for a new code"
                } else {
                    "ended the device left before the answer: the room ended"
                }
            );
            assert!(after <= 3_000, "{after} ms");
            // The one that left sent its goodbye and is done.
            sim.run_until(from + 10_000, |_| false);
            if !keeper_leaves {
                assert!(sim.places[p].as_ref().unwrap().deadline().is_none());
            }
        }
    }
}
