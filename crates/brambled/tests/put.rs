//! The owner's write of one file (decision 0073): `brambled ctl <dir> put <key file> <file>
//! <bucket>/<key> --type <content type>` puts the file at the key through the box's visitor,
//! signed as the owner, waits for `safe` and exits 0; a visitor reads it back, unsigned, with its
//! type. A file of 1.5 MiB, more than one chunk of the store (decision 0072), and one of 40 MiB,
//! past any bound the tools had, are put and read back whole the same way; the tool's memory
//! stays far below the file's size while it sends (measured). An address that is not
//! `<bucket>/<key>` is refused in words before the box is reached; a put the store refuses (a key
//! past its bound) exits 1 with its status, the tool stopping its bytes when the answer comes.
//!
//! The owner's key never reaches the box (decision 0072, part B): the tool signs its one request
//! itself, as `ctl image` does (tests/image.rs): no byte a relay between the tools and the box
//! carried, no line typed by hand, no line a box, a tool or a second console printed, neither
//! box's command line or environment, and no file of either box, the run's ctl files or what the
//! compile cache gained, holds eight consecutive characters of it in any form. A tool cut off in
//! the middle of a put leaves nothing at its key.

mod common;
mod owner;

use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use sha2::{Digest as _, Sha256};

use common::{BOOT, Host, STEP, field, fresh, list, write_key};
use owner::{Relay, cut_off, hex, holds, needles, process_text, resident_kib, signed};

/// `brambled ctl <dir> put <key> <file> <at>` and `more`, started.
fn start(dir: &Path, key: &Path, file: &Path, at: &str, more: &[&str]) -> Host {
    let mut args: Vec<OsString> = vec![
        "ctl".into(),
        dir.into(),
        "put".into(),
        key.into(),
        file.into(),
        at.into(),
    ];
    args.extend(more.iter().map(OsString::from));
    Host::spawn("ctl put", &args)
}

/// `brambled ctl <dir> put <key> <file> <at>` and `more`, run to its end.
fn put(dir: &Path, key: &Path, file: &Path, at: &str, more: &[&str]) -> Host {
    let mut tool = start(dir, key, file, at, more);
    assert!(tool.exited(BOOT).is_some(), "{}", tool.tail());
    tool
}

/// The tool's line for the put: the device's answer.
fn answer(tool: &Host) -> String {
    tool.seen
        .iter()
        .find(|l| l.starts_with("response ") && l.contains(" method=PUT "))
        .cloned()
        .unwrap_or_default()
}

/// A visitor's line typed on `b`'s console, and the device's answer to it.
fn visit(b: &mut Host, id: &str, line: &str, typed: &mut Vec<u8>) -> String {
    let mark = b.mark();
    let line = format!("host visit {line}");
    typed.extend(line.bytes());
    b.send(&line);
    let tag = format!(" response id={id} ");
    b.expect_after(mark, STEP, "the visitor's answer", |l| {
        l.starts_with("host v") && l.contains(&tag)
    })
}

#[test]
fn the_owner_puts_a_file_and_a_visitor_reads_it() {
    let root = fresh("put");
    let began = SystemTime::now();
    // A made-up key, not a pattern a file would hold by chance.
    let secret: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(71).wrapping_add(13));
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
    let ctl = std::fs::read_to_string(dir.with_extension("ctl")).unwrap();
    let ctl: Vec<String> = ctl.lines().map(str::to_owned).collect();
    let store = ctl[3].clone();
    // Every tool below reaches the box through the relay.
    let relay = Relay::start(&dir.with_extension("ctl"));
    // A second console, attached to the box every put below goes through.
    let mut watcher = Host::spawn("ctl watching", &["ctl".into(), dir.clone().into()]);
    watcher.send("host stats");
    watcher.expect(STEP, "the console attached", |l| {
        l.starts_with("host stats ")
    });

    // A page of 300 KiB, its bytes not all text.
    let page: Vec<u8> = (0..300u32 << 10)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let file = root.join("page.bin");
    std::fs::write(&file, &page).unwrap();
    let sum = hex(&Sha256::digest(&page));
    let at = Instant::now();
    let mut tool = put(
        &dir,
        &key,
        &file,
        "site/a/page.html",
        &["--type", "text/html; charset=utf-8"],
    );
    assert_eq!(tool.exited(STEP), Some(0), "{}", tool.tail());
    let said = answer(&tool);
    eprintln!("{said} ({} ms)", at.elapsed().as_millis());
    assert_eq!(field(&said, "status"), Some("200"), "{said}");
    assert_eq!(field(&said, "ack"), Some("safe"), "{said}");
    assert_eq!(field(&said, "etag"), Some(sum.as_str()), "{said}");
    tools.push(tool);

    // A visitor reads it back, unsigned, from the other box: its hash, its size and its type.
    let other_store = std::fs::read_to_string(dirs[1].with_extension("ctl")).unwrap();
    let other_store = other_store.lines().nth(3).unwrap().to_owned();
    let read = visit(
        &mut boxes[1],
        "r1",
        &format!("head r1 {other_store} /site/a/page.html"),
        &mut typed,
    );
    assert_eq!(field(&read, "status"), Some("200"), "{read}");
    assert_eq!(field(&read, "etag"), Some(sum.as_str()), "{read}");
    assert!(
        field(&read, "type").is_some_and(|t| t.starts_with("text/html")),
        "{read}"
    );
    eprintln!("{read}");

    // Refused in words, before the box is reached: an address that is not `<bucket>/<key>`.
    for (at, words) in [
        ("nokey", "not <bucket>/<key>"),
        ("UPPER/a", "not <bucket>/<key>"),
        ("site/a b", "not <bucket>/<key>"),
    ] {
        let mut refused = put(&dir, &key, &file, at, &[]);
        assert_eq!(refused.exited(STEP), Some(1), "{}", refused.tail());
        assert!(
            refused.seen.iter().any(|l| l.contains(words)),
            "{}",
            refused.tail()
        );
        tools.push(refused);
    }
    // A file of 1.5 MiB, more than one chunk of the store (decision 0072): safe as the page is,
    // and read back whole by a visitor of the other box, its size and its hash.
    let large_bytes: Vec<u8> = (0..3u32 << 19)
        .map(|i| (i.wrapping_mul(2_246_822_519) >> 11) as u8)
        .collect();
    let large = root.join("large.bin");
    std::fs::write(&large, &large_bytes).unwrap();
    let large_sum = hex(&Sha256::digest(&large_bytes));
    let mut tool = put(&dir, &key, &large, "site/large", &[]);
    assert_eq!(tool.exited(STEP), Some(0), "{}", tool.tail());
    let said = answer(&tool);
    assert_eq!(field(&said, "status"), Some("200"), "{said}");
    assert_eq!(field(&said, "ack"), Some("safe"), "{said}");
    assert_eq!(field(&said, "etag"), Some(large_sum.as_str()), "{said}");
    tools.push(tool);
    let read = visit(
        &mut boxes[1],
        "r2",
        &format!("get r2 {other_store} /site/large"),
        &mut typed,
    );
    assert_eq!(field(&read, "status"), Some("200"), "{read}");
    assert_eq!(field(&read, "size"), Some("1572864"), "{read}");
    assert_eq!(field(&read, "hash"), Some(large_sum.as_str()), "{read}");
    assert_eq!(field(&read, "verified"), Some("yes"), "{read}");
    eprintln!("{said}\n{read}");

    // A file of 40 MiB, past the 16 MiB any tool once carried and past what the tool sends ahead
    // of the visitor: read as it is sent, never held whole. Its resident memory is sampled while
    // it runs.
    let huge_size: u32 = 40 << 20;
    let huge = root.join("huge.bin");
    let huge_sum = {
        use std::io::Write as _;
        let mut f = std::io::BufWriter::new(std::fs::File::create(&huge).unwrap());
        let mut hasher = Sha256::new();
        let mut piece = vec![0u8; 1 << 20];
        for m in 0..huge_size >> 20 {
            for (i, b) in piece.iter_mut().enumerate() {
                *b = ((m << 20) + i as u32)
                    .wrapping_mul(2_654_435_761)
                    .to_le_bytes()[3];
            }
            hasher.update(&piece);
            f.write_all(&piece).unwrap();
        }
        hex(&hasher.finalize())
    };
    let at = Instant::now();
    let mut tool = start(&dir, &key, &huge, "site/huge", &[]);
    let pid = tool.pid();
    let mut samples = Vec::new();
    let code = loop {
        if let Some(code) = tool.exited(Duration::from_millis(200)) {
            break code;
        }
        samples.extend(resident_kib(pid));
        assert!(at.elapsed() < BOOT, "{}", tool.tail());
    };
    assert_eq!(code, 0, "{}", tool.tail());
    let said = answer(&tool);
    let took = at.elapsed().as_millis();
    assert_eq!(field(&said, "status"), Some("200"), "{said}");
    assert_eq!(field(&said, "ack"), Some("safe"), "{said}");
    assert_eq!(field(&said, "etag"), Some(huge_sum.as_str()), "{said}");
    tools.push(tool);
    let read = visit(
        &mut boxes[1],
        "r3",
        &format!("get r3 {other_store} /site/huge timeout=120000"),
        &mut typed,
    );
    assert_eq!(field(&read, "status"), Some("200"), "{read}");
    assert_eq!(
        field(&read, "size"),
        Some(huge_size.to_string().as_str()),
        "{read}"
    );
    assert_eq!(field(&read, "hash"), Some(huge_sum.as_str()), "{read}");
    assert_eq!(field(&read, "verified"), Some("yes"), "{read}");
    let (low, high) = (
        samples.iter().min().copied().unwrap_or(0),
        samples.iter().max().copied().unwrap_or(0),
    );
    eprintln!(
        "{said} ({took} ms)\n{read}\nthe tool's resident memory over {} samples while it sent \
         {huge_size} bytes: {low} to {high} KiB",
        samples.len()
    );
    if cfg!(any(target_os = "linux", windows)) {
        assert!(!samples.is_empty(), "no sample of the tool's memory");
        assert!(
            high < u64::from(huge_size >> 10) / 2,
            "the tool held {high} KiB while it sent {huge_size} bytes"
        );
    }

    // A put the store refuses: a key the tool takes and the store does not (bucket and key past
    // its 250 bytes), exit 1 and the store's status. With the 40 MiB file the answer comes while
    // the tool still has bytes to send: it stops, and tells the visitor no more come.
    let long = format!("site/{}", "k".repeat(250));
    let before = relay.connections();
    let mut refused = put(&dir, &key, &huge, &long, &[]);
    assert_eq!(refused.exited(STEP), Some(1), "{}", refused.tail());
    let said = answer(&refused);
    let sent = relay.sent(before);
    let frames = sent
        .windows(17)
        .filter(|w| w == b"host visit-frame ")
        .count();
    assert!(
        sent.windows(19).any(|w| w == b"host visit-frame 0\n") && frames < 40,
        "{frames} frames, none empty"
    );
    eprintln!("the refused put stopped after {} frames", frames - 1);
    std::fs::remove_file(&huge).unwrap();
    assert!(
        refused
            .seen
            .iter()
            .any(|l| l.contains("was not put: the store answered 400 KeyTooLongError")),
        "{}",
        refused.tail()
    );
    eprintln!("{said}");
    tools.push(refused);

    // A tool cut off in the middle of a put, through the relay (its signed line, a frame and
    // half of a second, and the connection closed): the box makes up the frame and says no more
    // come, the visitor gives the put up, and nothing is stored at the key.
    {
        let bytes: Vec<u8> = (0..(3u32 << 20) + 5)
            .map(|i| (i.wrapping_mul(2_246_822_519) >> 19) as u8)
            .collect();
        let hash: [u8; 32] = Sha256::digest(&bytes).into();
        let line = format!(
            "put cut {store} /site/a/cut.bin bytes={} sha256={} wait=safe {}",
            bytes.len(),
            hex(&hash),
            signed(&secret, "/site/a/cut.bin", &store, &hash)
        );
        let mark = boxes[0].mark();
        typed.extend(cut_off(&dir, &line, &bytes));
        let cut = boxes[0].expect_after(mark, STEP, "the cut put's answer", |l| {
            l.starts_with("host v0 response id=cut ")
        });
        assert_eq!(field(&cut, "failed"), Some("short"), "{cut}");
        let gone = visit(
            &mut boxes[0],
            "h1",
            &format!("head h1 {store} /site/a/cut.bin"),
            &mut typed,
        );
        assert_eq!(field(&gone, "status"), Some("404"), "{gone}");
        eprintln!("{cut}\n{gone}");
    }
    watcher.close_stdin();
    assert!(watcher.exited(STEP).is_some(), "{}", watcher.tail());
    relay.restore();
    let ctl_files: Vec<_> = dirs.iter().map(|d| d.with_extension("ctl")).collect();
    let ctl_held: Vec<Vec<u8>> = ctl_files
        .iter()
        .map(|f| std::fs::read(f).expect("the ctl file of a running box"))
        .collect();
    let processes: Vec<Vec<u8>> = boxes.iter().map(|b| process_text(b, &box_args)).collect();
    for b in &mut boxes {
        assert!(b.stop(STEP), "{}", b.tail());
    }

    // The search finds the key where it is, the relay carried the tools' requests and their
    // bytes, and the watching console saw the four puts that reached the box (the page, the two
    // large files and the key the store refused).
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
    assert!(carries(&page[..4096]), "the relay carried no file");
    let answers = watcher
        .seen
        .iter()
        .filter(|l| l.contains(" response id=put-"))
        .count();
    assert_eq!(answers, 4, "{}", watcher.tail());
    // Nothing the relay carried, nothing typed, and neither box's command line or environment.
    assert!(!holds(&carried, &needles), "the relay carried the key");
    assert!(!holds(&typed, &needles), "a line typed holds the key");
    for (b, held) in boxes.iter().zip(&processes) {
        assert!(
            !holds(held, &needles),
            "{}'s command line or environment",
            b.name
        );
    }
    // Nothing printed holds the key: the boxes, every tool, and the console that watched.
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
}
