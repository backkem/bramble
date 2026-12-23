//! The names boxes give themselves for people (decision 0093, `--name`): two boxes on this
//! machine, one given its name at its start and one while it runs, each read by the other; kept
//! by a box started again without it; and a text that is no name refused before anything starts.
//!
//! Ignored, by hand: beside them a box of a release from before the name (`BRAMBLED_OLDER` and
//! `BRAMBLE_COMPONENTS_OLDER`, a `brambled` and its components), which stays a member and reads
//! every box's site, labels and apps as the others do, whatever a name field holds, and whose own
//! facts, written again while the others run, they read as it does:
//!
//! ```sh
//! BRAMBLED_OLDER=<brambled> BRAMBLE_COMPONENTS_OLDER=<dir> \
//!   cargo test -p brambled --test names -- --ignored
//! ```

mod common;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};

use common::{Host, STEP, booted_id, enter, field, free_port, fresh, health};

/// Box `n` of those at `ports`, dialling the others; of another release if `older` names its
/// program and components.
fn start(
    n: u8,
    dir: &Path,
    ports: &[u16],
    older: Option<&(OsString, OsString)>,
    extra: &[&str],
) -> Host {
    let others = || (1..=ports.len()).filter(|m| *m != usize::from(n));
    let mut args: Vec<OsString> = vec!["--dir".into(), dir.into()];
    let mut more = |flag: &str, value: String| args.extend([flag.into(), value.into()]);
    more("--box", n.to_string());
    more(
        "--listen",
        format!("127.0.0.1:{}", ports[usize::from(n) - 1]),
    );
    more("--hello", "off".to_owned());
    for m in others() {
        more("--peer", format!("127.0.0.1:{}", ports[m - 1]));
        more("--dial", format!("203.0.113.{m}:7000"));
    }
    args.extend(extra.iter().map(OsString::from));
    args.push("--components".into());
    match older {
        Some((program, components)) => {
            args.push(components.clone());
            Host::spawn_program(program, None, &format!("older box {n}"), &args)
        }
        None => {
            args.push(common::components().into());
            Host::spawn(&format!("box {n}"), &args)
        }
    }
}

/// What the reply to `line` says.
fn ask(host: &mut Host, line: &str) -> String {
    let from = host.mark();
    host.send(line);
    let word = line.split(' ').next().expect("a word");
    let want = format!("reply command={word}");
    host.expect_after(from, STEP, line, |l| {
        l.split(' ').take(2).collect::<Vec<_>>().join(" ") == want
    })
}

/// The boxes `host` lists: by node id, what it says of each beside its name, and the name.
fn boxes(host: &mut Host) -> BTreeMap<String, (String, Option<String>)> {
    let said = ask(host, "overview");
    let items = field(&said, "boxes").expect("boxes=").split(',');
    items
        .filter_map(|item| item.split_once('/'))
        .map(|(node, rest)| {
            let mut parts = rest.split('/').collect::<Vec<_>>();
            let named = parts.last().and_then(|p| p.strip_prefix("name="));
            let name = named.map(str::to_owned);
            if name.is_some() {
                parts.pop();
            }
            (node.to_owned(), (parts.join("/"), name))
        })
        .collect()
}

/// Asks `what` of every box again until it is `true`, for at most `within`.
fn until(what: &str, within: Duration, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + within;
    while !done() {
        assert!(Instant::now() < end, "not within {within:?}: {what}");
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[test]
fn boxes_are_called_what_they_call_themselves() {
    let root = fresh("names");
    let ports = [free_port(), free_port()];
    let dirs = [root.join("box1"), root.join("box2")];
    let attic = ["--name", "Zoë’s attic, 1/2"];
    let said = "Zo%C3%AB%E2%80%99s%20attic%2C%201%2F2";
    let mut one = start(1, &dirs[0], &ports, None, &attic);
    let mut two = start(2, &dirs[1], &ports, None, &[]);
    let (id1, id2) = (booted_id(&mut one), booted_id(&mut two));
    enter(&mut one, &id1);
    enter(&mut two, &id2);
    // Its name reaches the other with its facts; none is made up for the box given none.
    until("the name read by the other box", STEP, || {
        boxes(&mut two).get(&id1) == Some(&("up".to_owned(), Some(said.to_owned())))
    });
    assert_eq!(ask(&mut two, "name"), "reply command=name name=\"\"");
    until("the box with no name up", STEP, || {
        boxes(&mut one).get(&id2) == Some(&("up".to_owned(), None))
    });

    // Given one while it runs, the same as another's: two boxes, by their ids.
    let from = one.mark();
    two.send("name Pixel%2010a");
    let named = one.expect_after(from, STEP, "the new name", |l| l.starts_with("named "));
    assert_eq!(named, format!("named node={id2} name=Pixel%2010a"));

    // Started again without `--name`, the first keeps its own.
    assert!(one.stop(STEP), "an orderly stop");
    two.expect(STEP, "down", |l| health(l, &id1, "down"));
    let mut one = start(1, &dirs[0], &ports, None, &[]);
    assert_eq!(booted_id(&mut one), id1);
    until("both up, by their names", STEP, || {
        let up = |name: &str| ("up".to_owned(), Some(name.to_owned()));
        let want = BTreeMap::from([(id1.clone(), up(said)), (id2.clone(), up("Pixel%2010a"))]);
        boxes(&mut one) == want && boxes(&mut two) == want
    });
}

#[test]
fn a_text_that_is_no_name_is_refused() {
    let root = fresh("no-name");
    for bad in ["", "a\u{202e}b", &"a".repeat(33)] {
        let mut refused = start(1, &root.join("box1"), &[0], None, &["--name", bad]);
        assert!(refused.exited(STEP).is_some_and(|c| c != 0));
        let words = "stderr brambled: --name: plain text of 1 to 32 characters";
        assert!(refused.seen.iter().any(|l| l.starts_with(words)));
    }
    assert!(!root.join("box1").exists(), "nothing was made");
}

/// Facts as a box writes them (`bramble-facts`): the fields by their tags, ascending, each by its
/// bytes; as the node's console takes a value.
fn facts(fields: &[(u8, &[u8])]) -> String {
    let count = u8::try_from(fields.len()).expect("few");
    let mut bytes = vec![2, count];
    for (tag, field) in fields {
        let len = u8::try_from(field.len()).expect("short");
        bytes.extend([*tag, 0, len]);
        bytes.extend_from_slice(field);
    }
    let text = bytes.iter().map(|b| match b {
        b'a'..=b'z' => char::from(*b).to_string(),
        b => format!("%{b:02X}"),
    });
    text.collect()
}

/// Two replicas of the noticeboard under a name of its own: where they are placed is looked at.
const DEPLOYMENT: &str = "{%22apiVersion%22:%22apps/v1%22,%22kind%22:%22Deployment%22,\
    %22metadata%22:{%22name%22:%22web%22},%22spec%22:{%22replicas%22:2,\
    %22selector%22:{%22matchLabels%22:{%22app%22:%22web%22}},\
    %22template%22:{%22metadata%22:{%22labels%22:{%22app%22:%22web%22}},\
    %22spec%22:{%22containers%22:[{%22name%22:%22web%22,%22image%22:%22board:1%22,\
    %22env%22:[{%22name%22:%22app.bramble-app-noticeboard.bucket%22,%22value%22:%22web%22}],\
    %22ports%22:[{%22containerPort%22:8080}]}]}}}}";

/// The tags of the site, the low power label, runs images and the name.
const SITE: u8 = 1;
const LOW: u8 = 3;
const RUNS: u8 = 5;
const NAME: u8 = 6;

#[test]
#[ignore = "needs a brambled of a release from before the name: BRAMBLED_OLDER, BRAMBLE_COMPONENTS_OLDER"]
fn an_older_box_beside_them_reads_all_else_the_same() {
    let var = |v: &str| std::env::var_os(v).unwrap_or_else(|| panic!("{v} is not set"));
    let older = (var("BRAMBLED_OLDER"), var("BRAMBLE_COMPONENTS_OLDER"));
    let root = fresh("names-older");
    let ports = [free_port(), free_port(), free_port()];
    let dir = |n: u8| root.join(format!("box{n}"));
    let mut all = vec![
        start(1, &dir(1), &ports, None, &["--name", "attic"]),
        start(2, &dir(2), &ports, None, &["--name", "Pixel 10a"]),
        start(3, &dir(3), &ports, Some(&older), &[]),
    ];
    let ids: Vec<String> = all.iter_mut().map(booted_id).collect();
    for (host, id) in all.iter_mut().zip(&ids) {
        enter(host, id);
    }
    /// Until every box lists the three as `want` says of each, and one placement of the app on
    /// two of them; the new ones with `names`, the older with none. The boxes it is placed on.
    fn agree(what: &str, all: &mut [Host], ids: &[String], want: [&str; 3], names: [&str; 3]) {
        until(what, STEP * 4, || {
            let mut placed = Vec::new();
            for (i, host) in all.iter_mut().enumerate() {
                let seen = boxes(host);
                let as_wanted = ids.iter().enumerate().all(|(n, id)| {
                    let name = (i != 2 && !names[n].is_empty()).then(|| names[n].to_owned());
                    seen.get(id) == Some(&(want[n].to_owned(), name))
                });
                if !as_wanted || seen.len() != 3 {
                    return false;
                }
                let said = ask(host, "overview");
                let app = field(&said, "apps").unwrap_or("none").to_owned();
                placed.push(app.rsplit('/').next().unwrap_or_default().to_owned());
            }
            placed.iter().all(|p| *p == placed[0]) && placed[0].contains('+')
        });
    }
    let named = ["attic", "Pixel%2010a", ""];
    until("one mesh", STEP, || {
        all.iter_mut().all(|h| boxes(h).len() == 3)
    });
    all[0].send(&format!("app-apply {DEPLOYMENT}"));
    agree("the mesh as it starts", &mut all, &ids, ["up"; 3], named);

    // The older box writes its own facts again, stating what it did not: read alike.
    let put = |host: &mut Host, id: &str, fields: &[(u8, &[u8])]| {
        let reply = ask(host, &format!("put @{id}/facts {}", facts(fields)));
        assert!(field(&reply, "refused").is_none(), "{reply}");
    };
    put(
        &mut all[2],
        &ids[2],
        &[(SITE, b"cabin"), (LOW, b""), (RUNS, b"")],
    );
    let away = "up/reserve";
    let want = ["up", "up", away];
    agree("the older box in reserve", &mut all, &ids, want, named);

    // A new box's labels are read past its name, by the older one too; and past a field that is
    // no name, which the new ones read as none and refuse nothing for.
    let label = [(SITE, &b"cabin"[..]), (LOW, b""), (RUNS, b"")];
    let with = |name: &'static [u8]| [&label[..], &[(NAME, name)]].concat();
    put(&mut all[0], &ids[0], &with(b"attic"));
    let want = [away, "up", away];
    agree("a new box in reserve", &mut all, &ids, want, named);
    put(&mut all[0], &ids[0], &with(b"a\nb"));
    let broken = ["", "Pixel%2010a", ""];
    agree("a broken name", &mut all, &ids, want, broken);

    // The older box started again writes the facts it starts with, a member as before.
    assert!(all[2].stop(STEP), "an orderly stop");
    all[2] = start(3, &dir(3), &ports, Some(&older), &[]);
    assert_eq!(booted_id(&mut all[2]), ids[2]);
    let want = [away, "up", "up"];
    agree("the older box back", &mut all, &ids, want, broken);
}
