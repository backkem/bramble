//! The owner's image (decisions 0070 and 0072): `brambled ctl <dir> image <key file> <file>
//! --apply <deployment>` puts an app's component into a box's store by its hash, as one object,
//! through the box's visitor, and applies a Deployment naming it; the box's node reads it back,
//! has it supplied and runs it. An image well past the old bound of 16 MiB (Pages with a custom
//! section of 33 MiB) is put, applied and served the same way. The same file again writes
//! nothing; a wrong file under a stated name is refused in words and leaves no image; a tool cut
//! off in the middle leaves nothing; `--apps` is gone.
//!
//! The owner's key never reaches the box (decision 0072, part B): the tool signs its one request
//! itself. A relay between the tools and the box keeps every byte each way; no byte it carried,
//! no line typed by hand, no line a box, a tool or a second console attached through the puts
//! printed, neither box's command line or environment, and no file of either box, the run's ctl
//! files or what the compile cache gained, holds eight consecutive characters of the key in any
//! form (the key file's text, its bytes in hex, its bytes). A visitor typed `host visit owner` is
//! refused, and holds no key: its own put is anonymous.

mod common;
mod owner;

use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use sha2::{Digest as _, Sha256};

use common::{BOOT, Host, STEP, field, fresh, list, write_key};
use owner::{Relay, cut_off, hex, holds, needles, process_text, signed};

/// `brambled ctl <dir> image <key> <file>` and `more`, run to its end.
fn image(dir: &Path, key: &Path, file: &Path, more: &[&str]) -> Host {
    let mut args: Vec<OsString> = vec![
        "ctl".into(),
        dir.into(),
        "image".into(),
        key.into(),
        file.into(),
    ];
    args.extend(more.iter().map(OsString::from));
    let mut tool = Host::spawn("ctl image", &args);
    assert!(tool.exited(BOOT).is_some(), "{}", tool.tail());
    tool
}

/// The tool's line for the image: the device's answer.
fn answer(tool: &Host) -> String {
    tool.seen
        .iter()
        .find(|l| l.starts_with("response ") && l.contains(" method=IMAGE "))
        .cloned()
        .unwrap_or_default()
}

/// A Deployment of Pages as `name`, serving the bucket named as the app.
fn deployment(name: &str) -> String {
    format!(
        r#"{{"apiVersion": "apps/v1", "kind": "Deployment",
 "metadata": {{"name": "{name}", "labels": {{"app": "{name}"}}}},
 "spec": {{"replicas": 1, "selector": {{"matchLabels": {{"app": "{name}"}}}},
  "template": {{"metadata": {{"labels": {{"app": "{name}"}}}},
   "spec": {{"containers": [{{"name": "web", "image": "{{image}}",
    "env": [{{"name": "app.bramble-app-pages.bucket", "value": "{name}"}},
            {{"name": "app.bramble-app-pages.listen", "value": "[::]:8080"}}],
    "ports": [{{"containerPort": 8080}}]}}]}}}}}}}}
"#
    )
}

/// `bytes` with a custom section of `pad` bytes after them: the same component, larger.
fn padded(bytes: &[u8], pad: usize) -> Vec<u8> {
    let name = b"bramble-padding";
    let mut payload = vec![u8::try_from(name.len()).unwrap()];
    payload.extend_from_slice(name);
    payload.extend((0..pad).map(|i| (i % 251) as u8));
    let mut out = bytes.to_vec();
    out.push(0);
    let mut n = payload.len();
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
    out.extend(payload);
    out
}

/// Waits until a visitor of `b` gets Pages' not-found page for app `host`, an empty bucket's.
fn served(b: &mut Host, host: &str, k: &mut u32) -> String {
    let deadline = Instant::now() + STEP;
    loop {
        *k += 1;
        let mark = b.mark();
        b.send(&format!(
            "host visit get g{k} 203.0.113.1:80 /nothing host={host} body=head timeout=3000"
        ));
        let tag = format!(" response id=g{k} ");
        let got = b.expect_after(mark, STEP, "the visitor's answer", |l| {
            l.starts_with("host v0") && l.contains(&tag)
        });
        if got.contains(" status=404 ") && got.contains("not\\x20found") {
            return got;
        }
        assert!(Instant::now() < deadline, "{host} never served: {got}");
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Waits until one of the boxes says a replica of `app` is ready; the box's name.
fn ready(boxes: &mut [&mut Host], marks: &[usize], app: &str) -> String {
    let deadline = Instant::now() + STEP;
    loop {
        for (b, m) in boxes.iter_mut().zip(marks) {
            if b.wait_after(*m, Duration::from_millis(200), |l| {
                l.starts_with("replica-ready ") && field(l, "app") == Some(app)
            })
            .is_some()
            {
                return b.name.clone();
            }
        }
        assert!(Instant::now() < deadline, "no replica of {app}");
    }
}

#[test]
fn the_owner_puts_an_image_and_applies_it() {
    let root = fresh("image");
    let began = SystemTime::now();
    // A made-up key, not a pattern a file would hold by chance.
    let secret: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(53).wrapping_add(7));
    let text = bramble_owner::encode(&bramble_owner::OwnerSecret::from_bytes(&secret));
    let key = root.join("owner.key");
    write_key(&key, &format!("{text}\n"));
    let needles = needles(&text[bramble_owner::PREFIX.len()..], &secret);
    let mut tools = Vec::new();
    // What the check typed by hand to a box.
    let mut typed: Vec<u8> = Vec::new();

    // Two boxes of the key, which find each other on the loopback by a hello: a put is safe
    // once a second box holds it.
    let port = common::free_port().to_string();
    let dirs = [root.join("one"), root.join("two")];
    let box_args = ["--hello", port.as_str()];
    let mut boxes: Vec<Host> = (0..2)
        .map(|i| Host::start(i as u8 + 1, &dirs[i], 0, &[], &box_args))
        .collect();
    let mut ids = Vec::new();
    for b in &mut boxes {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
        ids.push(common::booted_id(b));
    }
    // A box refuses a signature dated in the second it started or before (`bramble-access`).
    std::thread::sleep(Duration::from_secs(2));
    for dir in &dirs {
        let mut enter = Host::spawn(
            "ctl enter",
            &[
                "ctl".into(),
                dir.clone().into_os_string(),
                "enter".into(),
                key.clone().into_os_string(),
            ],
        );
        assert_eq!(enter.exited(STEP), Some(0), "{}", enter.tail());
        tools.push(enter);
    }
    let other = ids[1].clone();
    boxes[0].expect(STEP, "the other box up", |l| {
        common::health(l, &other, "up")
    });
    let dir = dirs[0].clone();
    let ctl_file = dir.with_extension("ctl");
    let store = std::fs::read_to_string(&ctl_file).unwrap();
    let store = store.lines().nth(3).unwrap().to_owned();
    // Every tool below reaches the box through the relay.
    let relay = Relay::start(&ctl_file);
    // A second console, attached to the box the image goes through for every put below: it is
    // sent every line the box's console prints.
    let mut watcher = Host::spawn("ctl watching", &["ctl".into(), dir.clone().into()]);
    watcher.send("host stats");
    watcher.expect(STEP, "the console attached", |l| {
        l.starts_with("host stats ")
    });
    let (box1, box2) = boxes.split_at_mut(1);
    let (box1, box2) = (&mut box1[0], &mut box2[0]);

    let pages = common::components().join("node-bramble-app-pages.wasm");
    let bytes = std::fs::read(&pages).expect("Pages, built");
    let name = format!("sha256:{}", hex(&Sha256::digest(&bytes)));
    let web = root.join("web.json");
    std::fs::write(&web, deployment("web")).expect("the Deployment");

    let from = [box1.mark(), box2.mark()];
    let at = Instant::now();
    let mut put = image(&dir, &key, &pages, &["--apply", web.to_str().unwrap()]);
    assert_eq!(put.exited(STEP), Some(0), "{}", put.tail());
    let said = answer(&put);
    eprintln!("{said} ({} ms)", at.elapsed().as_millis());
    assert_eq!(field(&said, "status"), Some("200"), "{said}");
    assert_eq!(field(&said, "present"), Some("no"), "{said}");
    assert_eq!(field(&said, "put"), Some("1"), "{said}");
    assert_eq!(field(&said, "verified"), Some("yes"), "{said}");
    assert!(
        put.seen
            .iter()
            .any(|l| l.starts_with("reply command=app-apply ")),
        "{}",
        put.tail()
    );
    assert_eq!(field(&said, "ack"), Some("safe"), "{said}");
    // The box that runs the replica reads the image from the store and has it supplied.
    let on = ready(&mut [&mut *box1, &mut *box2], &from, "web");
    let supplied = [&*box1, &*box2]
        .iter()
        .flat_map(|b| b.seen.iter())
        .find(|l| l.starts_with("image-supplied ") && field(l, "image") == Some(name.as_str()))
        .cloned();
    eprintln!("replica on {on}: {}", supplied.unwrap_or_default());
    // Pages from the store answers: its not-found page, for an empty bucket.
    let mut k = 0;
    eprintln!("{}", served(box1, "web", &mut k));

    // An image well past the old bound: Pages with 33 MiB more, put, applied and served.
    let big_bytes = padded(&bytes, 33 << 20);
    let big_name = format!("sha256:{}", hex(&Sha256::digest(&big_bytes)));
    let big = root.join("big.wasm");
    std::fs::write(&big, &big_bytes).unwrap();
    drop(big_bytes);
    let big_doc = root.join("big.json");
    std::fs::write(&big_doc, deployment("big")).unwrap();
    let from = [box1.mark(), box2.mark()];
    let at = Instant::now();
    let mut large = image(&dir, &key, &big, &["--apply", big_doc.to_str().unwrap()]);
    assert_eq!(large.exited(STEP), Some(0), "{}", large.tail());
    let said = answer(&large);
    let size = std::fs::metadata(&big).unwrap().len();
    eprintln!("{said} ({} ms)", at.elapsed().as_millis());
    assert_eq!(field(&said, "status"), Some("200"), "{said}");
    assert_eq!(
        field(&said, "size"),
        Some(size.to_string().as_str()),
        "{said}"
    );
    assert_eq!(field(&said, "ack"), Some("safe"), "{said}");
    let on = ready(&mut [&mut *box1, &mut *box2], &from, "big");
    let fetched = [&*box1, &*box2]
        .iter()
        .flat_map(|b| b.seen.iter())
        .find(|l| l.starts_with("image-fetch ") && field(l, "image") == Some(big_name.as_str()))
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        field(&fetched, "size"),
        Some(size.to_string().as_str()),
        "{fetched}"
    );
    eprintln!(
        "{size} bytes, a replica on {on} in {} ms: {}",
        at.elapsed().as_millis(),
        served(box1, "big", &mut k)
    );
    std::fs::remove_file(&big).unwrap();
    tools.push(large);

    // The same file again: there already, nothing written.
    let mut again = image(&dir, &key, &pages, &[]);
    assert_eq!(again.exited(STEP), Some(0), "{}", again.tail());
    let said = answer(&again);
    assert_eq!(field(&said, "present"), Some("yes"), "{said}");
    assert_eq!(field(&said, "put"), Some("0"), "{said}");
    tools.push(put);
    tools.push(again);

    // A wrong file under a stated name: refused in words, nothing stored under it; under the
    // running image's name, nothing of the image is touched.
    let wrong = common::components().join("node-bramble-client.wasm");
    let other = format!("sha256:{}", "ab".repeat(32));
    for stated in [other.as_str(), name.as_str()] {
        let mut refused = image(&dir, &key, &wrong, &["--name", stated]);
        assert_eq!(refused.exited(STEP), Some(1), "{}", refused.tail());
        let said = answer(&refused);
        assert_eq!(field(&said, "failed"), Some("mismatch"), "{said}");
        let words = format!("is not {stated}: its bytes are sha256:");
        assert!(
            refused.seen.iter().any(|l| l.contains(&words)),
            "{}",
            refused.tail()
        );
        eprintln!("{said}");
        tools.push(refused);
    }
    let head = |b: &mut Host, id: &str, path: &str, typed: &mut Vec<u8>| {
        let line = format!("host visit head {id} {store} {path}");
        typed.extend(line.bytes());
        let mark = b.mark();
        b.send(&line);
        let tag = format!(" response id={id} ");
        b.expect_after(mark, STEP, "the visitor's answer", |l| {
            l.starts_with("host v0") && l.contains(&tag)
        })
    };
    let absent = head(
        box1,
        "h0",
        &format!("/_images/{}", "ab".repeat(32)),
        &mut typed,
    );
    assert_eq!(field(&absent, "status"), Some("404"), "{absent}");

    // A tool cut off in the middle of an image, through the relay (its signed line, a frame and
    // half of a second, and the connection closed): the box makes up the frame and says no more
    // come, the visitor gives the put up, and the store keeps nothing of it.
    let cut_bytes: Vec<u8> = (0..(3u32 << 20) + 5)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 21) as u8)
        .collect();
    let cut_hash: [u8; 32] = Sha256::digest(&cut_bytes).into();
    let target = format!("/_images/{}", hex(&cut_hash));
    let line = format!(
        "image cut {store} sha256:{} bytes={} {}",
        hex(&cut_hash),
        cut_bytes.len(),
        signed(&secret, &target, &store, &cut_hash)
    );
    let mark = box1.mark();
    typed.extend(cut_off(&dir, &line, &cut_bytes));
    let cut = box1.expect_after(mark, STEP, "the cut image's answer", |l| {
        l.starts_with("host v0 response id=cut ")
    });
    assert_eq!(field(&cut, "failed"), Some("short"), "{cut}");
    let nothing = head(box1, "h1", &target, &mut typed);
    assert_eq!(field(&nothing, "status"), Some("404"), "{nothing}");
    // The visitor is never given the key: typed, it is refused, and its own put is anonymous.
    let mark = box1.mark();
    let fake = format!("host visit owner {}", "0".repeat(64));
    typed.extend(fake.bytes());
    box1.send(&fake);
    let refused = box1.expect_after(mark, STEP, "the refusal", |l| {
        l.starts_with("host visit-failed ")
    });
    assert!(refused.contains("ctl image and ctl put sign"), "{refused}");
    let mark = box1.mark();
    box1.send(&format!("host visit put after {store} /web/after bytes=1"));
    box1.send("host visit x");
    let after = box1.expect_after(mark, STEP, "the put's answer", |l| {
        l.starts_with("host v0 response id=after ")
    });
    assert_eq!(field(&after, "status"), Some("403"), "{after}");
    eprintln!("{cut}\n{nothing}\n{refused}\n{after}");

    watcher.close_stdin();
    assert!(watcher.exited(STEP).is_some(), "{}", watcher.tail());
    relay.restore();
    let ctl_files: Vec<_> = dirs.iter().map(|d| d.with_extension("ctl")).collect();
    let ctl_held: Vec<Vec<u8>> = ctl_files
        .iter()
        .map(|f| std::fs::read(f).expect("the ctl file of a running box"))
        .collect();
    let processes: Vec<Vec<u8>> = [&*box1, &*box2]
        .iter()
        .map(|b| process_text(b, &box_args))
        .collect();
    assert!(box1.stop(STEP), "{}", box1.tail());
    assert!(box2.stop(STEP), "{}", box2.tail());

    // The search finds the key where it is, the relay carried the tools' requests and their
    // bytes, and the watching console saw the puts.
    assert!(holds(&std::fs::read(&key).unwrap(), &needles));
    assert!(holds(
        format!("owner {}", hex(&secret)).as_bytes(),
        &needles
    ));
    let carried = relay.all();
    let carries = |what: &[u8]| carried.windows(what.len()).any(|w| w == what);
    assert!(
        carries(b" auth=BRAMBLE1-ED25519"),
        "the relay carried no signed line"
    );
    assert!(carries(&bytes[..4096]), "the relay carried no image");
    assert!(carries(b"host visit-frame "));
    let answers = watcher
        .seen
        .iter()
        .filter(|l| l.contains(" response id=image-"))
        .count();
    assert_eq!(answers, 5, "{}", watcher.tail());
    // Nothing the relay carried, nothing typed, and neither box's command line or environment.
    assert!(!holds(&carried, &needles), "the relay carried the key");
    assert!(!holds(&typed, &needles), "a line typed holds the key");
    for (b, held) in [&*box1, &*box2].iter().zip(&processes) {
        assert!(
            !holds(held, &needles),
            "{}'s command line or environment",
            b.name
        );
    }
    // Nothing printed holds the key: the boxes (stdout, and stderr as `stderr ` lines), every
    // tool, and the console that watched.
    let mut lines = 0;
    for p in boxes.iter().chain(&tools).chain([&watcher]) {
        for line in &p.seen {
            assert!(
                !holds(line.as_bytes(), &needles),
                "{} printed the key: {line}",
                p.name
            );
            lines += 1;
        }
    }
    // Nor any file: the boxes' directories, the ctl files the running boxes held, and what the
    // compile cache gained in this run.
    let mut files = Vec::new();
    for d in &dirs {
        list(d, &mut files);
    }
    let cache = std::path::PathBuf::from(common::compile_cache());
    let mut cached = Vec::new();
    if cache.is_dir() {
        list(&cache, &mut cached);
    }
    files.extend(cached.into_iter().filter(|f| {
        std::fs::metadata(f)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t >= began)
    }));
    for file in &files {
        let held = std::fs::read(file).unwrap();
        assert!(!holds(&held, &needles), "{} holds the key", file.display());
    }
    for (file, held) in ctl_files.iter().zip(&ctl_held) {
        assert!(!holds(held, &needles), "{} holds the key", file.display());
    }
    eprintln!(
        "the key in none of {} bytes the relay carried over {} connections, {} bytes typed, \
         {lines} lines printed, {} files, {} ctl files, or the boxes' command lines and \
         environments",
        carried.len(),
        relay.connections(),
        typed.len(),
        files.len(),
        ctl_files.len()
    );

    // The app directory is gone: the flag is refused.
    let mut apps = Host::start(1, &root.join("apps"), 0, &[], &["--apps", "apps"]);
    assert_eq!(apps.exited(BOOT), Some(1), "{}", apps.tail());
}
