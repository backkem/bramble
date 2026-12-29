//! `cargo run --release -p xtask -- android <file.apk>`: Bramble's app for an Android phone (`app/android`, a workspace of its
//! own), out of the components of a `build` before it. No SDK, no NDK and no Java: Rust, for this machine and for the phone.
//!
//! Wasmtime is built there without its few lines of C, which would want a C compiler for Android: the crate as published, known
//! by its SHA-256, with `app/android/wasmtime-50.0.1-no-c.patch`. `-- android ready` makes that and no more, for whoever
//! works in `app/android` with cargo alone. The crate is fetched by cargo, which has it for this workspace too.
//!
//! The APK is signed with a key of this machine, and is for trying. Whoever gives one away signs it again, where the key is:
//! `oxidroid-build sign`, oxidroid's, at the revision `app/android/Cargo.toml` names. The bytes are then those of a build with
//! that key.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest as _, Sha256};

use crate::{Result, Workspace, run, workspace};

/// The crate that is patched, and the SHA-256 of its published file, as crates.io's index and our lock file have it.
const CRATE: &str = "wasmtime-50.0.1";
const SHA256: &str = "fdfacce893df54d319b29720e79edb001cd1b48faaf78fdb3b9c608eaeeea29f";

/// Makes what cargo wants in the app's workspace before it says anything of it.
pub(crate) fn ready_in(ws: &Workspace) -> Result<()> {
    ready(&ws.root, &ws.root.join("app").join("android"))
}

/// `android <what>`: an APK's file, or `ready`.
pub(crate) fn make(what: &str) -> Result<()> {
    let ws = workspace()?;
    let app = ws.root.join("app").join("android");
    ready(&ws.root, &app)?;
    if what == "ready" {
        return Ok(());
    }
    // Beside what is patched, where git looks at nothing: `phone/Cargo.toml` names it for the APK.
    let licences = app.join("patched").join("THIRD-PARTY-LICENCES");
    fs::write(licences, crate::licences::of_the_phones_app(&ws)?)?;
    if Path::new(what).extension().is_none_or(|e| e != "apk") {
        return Err(format!("{what}: an APK's name ends in `.apk`").into());
    }
    let apk = std::path::absolute(what)?;
    if let Some(dir) = apk.parent() {
        fs::create_dir_all(dir)?;
    }
    let work = ws.target.join("android");
    // The app's own Rust, which its `rust-toolchain.toml` names: not the one this runs by, which rustup and cargo hand on.
    let mut make = Command::new("cargo");
    make.current_dir(&app)
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("CARGO")
        .env("CARGO_TARGET_DIR", &work)
        .env("BRAMBLE_PRECOMPILED", work.join("precompiled"))
        .env("BRAMBLE_VIEWS", work.join("views"))
        .env("BRAMBLE_BUILD", commit(&ws))
        .args([
            "run",
            "--release",
            "--locked",
            "-p",
            "bramble-android-make",
            "--",
        ])
        .arg(ws.components())
        .arg(&apk);
    run(&mut make, "the app for a phone")
}

/// The commit it is built from, which the app says in its settings and in what it tells of a crash.
fn commit(ws: &Workspace) -> String {
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(&ws.root)
            .args(args)
            .output();
        let out = out.ok().filter(|out| out.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    let Some(commit) = git(&["rev-parse", "--short=8", "HEAD"]) else {
        return "no commit".to_owned();
    };
    match git(&["status", "--porcelain", "--untracked-files=no"]) {
        Some(changes) if changes.is_empty() => commit,
        _ => format!("{commit} and changes"),
    }
}

/// Makes `patched/` in the app's directory, unless it is there already, of this patch.
fn ready(root: &Path, app: &Path) -> Result<()> {
    let patch = app.join(format!("{CRATE}-no-c.patch"));
    let patch = fs::read_to_string(&patch).map_err(|e| format!("{}: {e}", patch.display()))?;
    let dir = app.join("patched");
    let (made, stamp) = (dir.join(CRATE), dir.join("made-of"));
    let of = format!("{SHA256} {}\n", hex(patch.as_bytes()));
    if fs::read_to_string(&stamp).is_ok_and(|was| was == of) {
        return Ok(());
    }
    let published = match published()? {
        Some(bytes) => bytes,
        None => {
            // Cargo fetches what it builds, and nobody may have built that here yet.
            let mut fetch = Command::new("cargo");
            fetch.current_dir(root).args(["fetch", "--locked"]);
            run(&mut fetch, "fetching Wasmtime")?;
            published()?.ok_or_else(|| format!("no {CRATE}.crate with the SHA-256 {SHA256}"))?
        }
    };
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    let name = format!("{CRATE}.crate");
    fs::write(dir.join(&name), published)?;
    // By names within the directory: a `tar` of some systems takes `C:` for another machine's.
    let mut tar = Command::new("tar");
    tar.current_dir(&dir).args(["-xzf", &name]);
    run(&mut tar, "unpacking Wasmtime")?;
    fs::remove_file(dir.join(&name))?;
    for (file, changes) in read(&patch)? {
        let path = made.join(&file);
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        fs::write(
            &path,
            patched(&text, &changes).map_err(|e| format!("{file}: {e}"))?,
        )?;
    }
    fs::write(stamp, of)?;
    println!("{CRATE}: as published, sha256:{SHA256}, and patched");
    Ok(())
}

/// The crate's file as it was published, from where cargo keeps what it fetched, if it did.
fn published() -> Result<Option<Vec<u8>>> {
    let home = std::env::var_os("CARGO_HOME").map(PathBuf::from);
    let home = home.or_else(|| Some(std::env::home_dir()?.join(".cargo")));
    let kept = home
        .ok_or("no home directory, where cargo keeps what it fetched")?
        .join("registry")
        .join("cache");
    let name = format!("{CRATE}.crate");
    // Nothing was fetched yet where there is no such directory.
    let Ok(registries) = fs::read_dir(&kept) else {
        return Ok(None);
    };
    Ok(registries
        .filter_map(|registry| fs::read(registry.ok()?.path().join(&name)).ok())
        .find(|bytes| hex(bytes) == SHA256))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut hex = String::new();
    for byte in Sha256::digest(bytes) {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// One run of lines that a patch changes: where it begins in the file as it was, counted from 0, and its lines, each after its
/// mark (` ` stays, `-` goes, `+` comes).
#[derive(Debug, Default)]
struct Hunk<'a> {
    at: usize,
    lines: Vec<(char, &'a str)>,
}

/// What a unified patch changes, file by file.
fn read(patch: &str) -> Result<Vec<(String, Vec<Hunk<'_>>)>> {
    let mut files: Vec<(String, Vec<Hunk<'_>>)> = Vec::new();
    for line in patch.lines() {
        if line.starts_with("diff ") || line.starts_with("--- ") {
            continue;
        }
        if let Some(name) = line.strip_prefix("+++ b/") {
            files.push((name.to_owned(), Vec::new()));
            continue;
        }
        let no = || format!("no line of a patch: {line}");
        let (_, hunks) = files.last_mut().ok_or_else(no)?;
        if let Some(from) = line.strip_prefix("@@ -") {
            let at = from.split([',', ' ']).next().and_then(|n| n.parse().ok());
            let at: usize = at.ok_or_else(no)?;
            hunks.push(Hunk {
                at: at.saturating_sub(1),
                lines: Vec::new(),
            });
            continue;
        }
        let mut rest = line.chars();
        // An empty line that stays may have lost its mark.
        let mark = rest.next().unwrap_or(' ');
        if !matches!(mark, ' ' | '-' | '+') {
            return Err(no().into());
        }
        let hunk = hunks.last_mut().ok_or_else(no)?;
        hunk.lines.push((mark, rest.as_str()));
    }
    Ok(files)
}

/// `text` with the changes, each exactly where it says and nowhere else.
fn patched(text: &str, hunks: &[Hunk<'_>]) -> std::result::Result<String, String> {
    let was: Vec<&str> = text.lines().collect();
    let (mut now, mut at) = (Vec::new(), 0);
    for hunk in hunks {
        let before = was.get(at..hunk.at).ok_or("the patch is of another file")?;
        now.extend_from_slice(before);
        at = hunk.at;
        for (mark, line) in &hunk.lines {
            if *mark == '+' {
                now.push(line);
                continue;
            }
            if was.get(at) != Some(line) {
                return Err(format!("line {} is not `{line}`", at + 1));
            }
            at += 1;
            if *mark == ' ' {
                now.push(line);
            }
        }
    }
    now.extend_from_slice(was.get(at..).unwrap_or_default());
    Ok(now.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "\
diff -ru a/src/x.rs b/src/x.rs
--- a/src/x.rs
+++ b/src/x.rs
@@ -2,2 +2,3 @@
 two
-three
+3
+3.5
@@ -5,1 +6,1 @@
-five
+5
";

    #[test]
    fn a_patch_goes_where_it_says_and_nowhere_else() {
        let files = read(PATCH).unwrap();
        assert_eq!(files.len(), 1);
        let (name, hunks) = &files[0];
        assert_eq!(name, "src/x.rs");
        let text = "one\ntwo\nthree\nfour\nfive\nsix\n";
        let now = "one\ntwo\n3\n3.5\nfour\n5\nsix\n";
        assert_eq!(patched(text, hunks).unwrap(), now);
        // One line further down it is another file.
        assert!(patched(&format!("zero\n{text}"), hunks).is_err());
        assert!(patched("one\n", hunks).is_err());
        assert!(read("nothing of a patch").is_err());
    }
}
