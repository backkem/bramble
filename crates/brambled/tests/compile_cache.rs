//! What a box compiles is kept (decision 0069): a box started a second time with the same compile
//! cache compiles nothing, by the cache's own counters in `host ready` and `host stats`; a box
//! given a directory it cannot make runs without one and says so; `off` keeps nothing.

mod common;

use common::{BOOT, Host, STEP, field, fresh};

/// `load-ms` of a `host ready` line.
fn load_ms(ready: &str) -> u64 {
    field(ready, "load-ms")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("load-ms= in {ready}"))
}

/// Starts box 1 in `dir` with `cache` as its `--compile-cache`, and returns its `host ready`
/// line and its `host stats` line, then stops it.
fn start(dir: &std::path::Path, cache: &str) -> (String, String) {
    let mut b = Host::start(1, dir, 0, &[], &["--compile-cache", cache]);
    let ready = b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    b.expect(STEP, "booted", |l| l.starts_with("booted "));
    b.send("host stats");
    let stats = b.expect(STEP, "host stats", |l| l.starts_with("host stats"));
    assert!(b.stop(STEP), "it stops when told");
    (ready, stats)
}

#[test]
fn a_second_start_compiles_nothing() {
    let root = fresh("compile-cache");
    let cache = root.join("cache");
    let cache = cache.to_str().expect("a UTF-8 path");

    let (first, _) = start(&root.join("box"), cache);
    assert_eq!(field(&first, "compile-cache"), Some(cache), "{first}");
    assert_eq!(
        field(&first, "compiled"),
        Some("2"),
        "the node and the switch: {first}"
    );
    assert_eq!(field(&first, "cached"), Some("0"), "{first}");

    let (second, stats) = start(&root.join("box"), cache);
    assert_eq!(
        field(&second, "compiled"),
        Some("0"),
        "nothing compiled: {second}"
    );
    assert_eq!(field(&second, "cached"), Some("2"), "{second}");
    assert_eq!(field(&stats, "compiled"), Some("0"), "{stats}");
    assert!(field(&stats, "up-ms").is_some(), "{stats}");

    // A copy of the box's directory holds none of it.
    let held: Vec<_> = walk(&root.join("box"))
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "cwasm"))
        .collect();
    assert!(
        held.is_empty(),
        "compiled code in the box's directory: {held:?}"
    );
    eprintln!(
        "load-ms: {} compiling, {} from the cache",
        load_ms(&first),
        load_ms(&second)
    );
}

#[test]
fn a_cache_it_cannot_make_is_not_used_and_said() {
    let root = fresh("compile-cache-unusable");
    let file = root.join("a-file");
    std::fs::write(&file, b"not a directory").expect("writing the file");
    let cache = file.join("cache");
    let mut b = Host::start(
        1,
        &root.join("box"),
        0,
        &[],
        &["--compile-cache", cache.to_str().expect("a UTF-8 path")],
    );
    let said = b.expect(BOOT, "the cache refused", |l| {
        l.starts_with("host compile-cache-unusable ")
    });
    assert!(field(&said, "reason").is_some(), "{said}");
    let ready = b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    assert_eq!(field(&ready, "compile-cache"), Some("off"), "{ready}");
    assert_eq!(field(&ready, "compiled"), Some("2"), "{ready}");
    b.expect(STEP, "booted", |l| l.starts_with("booted "));
    assert!(b.stop(STEP), "it runs, and stops when told");
}

#[test]
fn off_keeps_nothing() {
    let root = fresh("compile-cache-off");
    let (ready, _) = start(&root.join("box"), "off");
    assert_eq!(field(&ready, "compile-cache"), Some("off"), "{ready}");
    assert_eq!(field(&ready, "compiled"), Some("2"), "{ready}");
    assert!(!ready.contains("cached="), "{ready}");
}

/// Every file under `dir`.
fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).expect("reading a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}
