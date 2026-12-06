//! The components a box reads, and their manifest (decision 0066).
//!
//! A release of `brambled` carries its components in `components/` beside the executable, with
//! `SHA256SUMS`, the **components manifest**: one line per component, `<64 hex>  <file>`, as
//! `sha256sum` writes it, sorted by file name. The release's binary is built with the manifest's
//! own SHA-256 in it (`BRAMBLE_COMPONENTS_SHA256`): with no `--components`, it reads the directory
//! beside it, refuses to start unless the manifest is the one it was built with, and checks every
//! component it reads against its line, reading each file once, into memory, so that what is
//! checked is what is compiled.
//!
//! A directory named by `--components` is the person's: checked against its own manifest if it
//! has one, read unchecked if it has none (a build tree's `target/components`, decision 0057). A
//! binary built without a manifest hash, a build tree's, reads `target/components` by default.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

/// The manifest's file name in a components directory.
pub(crate) const MANIFEST: &str = "SHA256SUMS";

/// The release's tag, when this binary was built as one (`crates/brambled/release/pack.sh`).
const RELEASE: Option<&str> = option_env!("BRAMBLE_RELEASE");
/// The commit it was built from.
const COMMIT: Option<&str> = option_env!("BRAMBLE_COMMIT");
/// The SHA-256 of the manifest of the components it was released with, in hexadecimal.
const PINNED: Option<&str> = option_env!("BRAMBLE_COMPONENTS_SHA256");

/// What `brambled --version` prints: the release, the commit and the manifest's hash.
pub(crate) fn version() -> String {
    format!(
        "brambled {} commit={} components={}",
        RELEASE.unwrap_or("0.0.0-dev"),
        COMMIT.unwrap_or("unknown"),
        PINNED.unwrap_or("unchecked"),
    )
}

/// A manifest's lines: each file's SHA-256, by file name.
type Lines = BTreeMap<String, [u8; 32]>;

/// A components directory, opened: where it is and, if it has one, its manifest.
#[derive(Clone)]
pub(crate) struct Components {
    dir: PathBuf,
    /// The manifest's own SHA-256 and its lines, by file name.
    manifest: Option<([u8; 32], Lines)>,
}

impl Components {
    /// Opens `given` (`--components`), or the default: beside the executable for a release's
    /// binary, `target/components` for a build tree's. Refuses a manifest that is not canonical,
    /// and, for a release's own directory, a missing manifest or one that is not the release's.
    pub(crate) fn open(given: Option<PathBuf>) -> Result<Components, String> {
        let pinned = match PINNED {
            Some(hex) => Some(
                parse_hex(hex)
                    .ok_or("this build's BRAMBLE_COMPONENTS_SHA256 is not 64 hex digits")?,
            ),
            None => None,
        };
        let (dir, required) = match given {
            Some(dir) => (dir, None),
            None if pinned.is_some() => {
                let exe = std::env::current_exe()
                    .map_err(|e| format!("finding this program's directory: {e}"))?;
                let beside = exe
                    .parent()
                    .map(|p| p.join("components"))
                    .ok_or("this program has no directory")?;
                (beside, pinned)
            }
            None => (PathBuf::from("target/components"), None),
        };
        Components::open_dir(dir, required)
    }

    /// Opens `dir`; with `required`, its manifest must exist and hash to it.
    fn open_dir(dir: PathBuf, required: Option<[u8; 32]>) -> Result<Components, String> {
        let path = dir.join(MANIFEST);
        let manifest = match std::fs::read(&path) {
            Ok(bytes) => {
                let hash: [u8; 32] = Sha256::digest(&bytes).into();
                let lines = parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                Some((hash, lines))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        if let Some(want) = required {
            match &manifest {
                None => {
                    return Err(format!(
                        "{} is missing: this release's components are not beside it; install it \
                         again, or name a components directory with --components",
                        path.display()
                    ));
                }
                Some((hash, _)) if *hash != want => {
                    return Err(format!(
                        "{} is not this release's (its SHA-256 is {}, this release's {}): install \
                         it again",
                        path.display(),
                        hex(hash),
                        hex(&want)
                    ));
                }
                Some(_) => {}
            }
        }
        Ok(Components { dir, manifest })
    }

    /// The manifest's SHA-256, or `none` for a directory without one: for `host ready`.
    pub(crate) fn manifest(&self) -> String {
        self.manifest
            .as_ref()
            .map_or_else(|| "none".to_owned(), |(hash, _)| hex(hash))
    }

    /// The bytes of `file`, read once: `Ok(None)` when the box has no such component (no file,
    /// or, with a manifest, a file the manifest does not list); refused when a listed file is
    /// missing or its bytes are not the ones listed.
    pub(crate) fn read(&self, file: &str) -> Result<Option<Vec<u8>>, String> {
        let path = self.dir.join(file);
        let listed = match &self.manifest {
            Some((_, lines)) => match lines.get(file) {
                Some(want) => Some(want),
                None => return Ok(None),
            },
            None => None,
        };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && listed.is_none() => {
                return Ok(None);
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        if let Some(want) = listed {
            let got: [u8; 32] = Sha256::digest(&bytes).into();
            if got != *want {
                return Err(format!(
                    "{}: its SHA-256 is {}, and {MANIFEST} says {}: the components were changed \
                     or damaged; install again",
                    path.display(),
                    hex(&got),
                    hex(want)
                ));
            }
        }
        Ok(Some(bytes))
    }

    /// The bytes of `file`, which the box cannot start without.
    pub(crate) fn require(&self, file: &str) -> Result<Vec<u8>, String> {
        self.read(file)?.ok_or_else(|| {
            format!(
                "{}: not there{}",
                self.dir.join(file).display(),
                if self.manifest.is_some() {
                    format!(" (or not in {MANIFEST})")
                } else {
                    String::new()
                }
            )
        })
    }

    /// The directory.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }
}

/// A manifest's lines: `<64 lower-case hex>  <file>\n`, files of `a`-`z`, `0`-`9`, `.` and `-`
/// ending in `.wasm`, in strictly ascending order, at least one. Any other text is refused: one
/// valid manifest per set of components.
fn parse(bytes: &[u8]) -> Result<Lines, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "not text".to_owned())?;
    let body = text
        .strip_suffix('\n')
        .ok_or("does not end with a line break")?;
    let mut lines = BTreeMap::new();
    let mut last: Option<&str> = None;
    for (n, line) in body.split('\n').enumerate() {
        let bad = || format!("line {}: not `<sha-256>  <file>.wasm`", n + 1);
        let (hash, file) = line.split_once("  ").ok_or_else(bad)?;
        let hash = parse_hex(hash).filter(|_| !hash.bytes().any(|b| b.is_ascii_uppercase()));
        let named = file.strip_suffix(".wasm").is_some_and(|stem| {
            !stem.is_empty()
                && stem
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        });
        let (Some(hash), true) = (hash, named) else {
            return Err(bad());
        };
        if last.is_some_and(|l| l >= file) {
            return Err(format!("line {}: not in ascending order", n + 1));
        }
        last = Some(file);
        lines.insert(file.to_owned(), hash);
    }
    Ok(lines)
}

/// 32 bytes from 64 hex digits.
fn parse_hex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// Lower-case hexadecimal.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(hash: &[u8; 32], file: &str) -> String {
        format!("{}  {file}\n", hex(hash))
    }

    #[test]
    fn a_manifest_parses_back_to_its_lines() {
        let text = format!(
            "{}{}",
            line(&[1; 32], "node-bramble-node.wasm"),
            line(&[2; 32], "switch.wasm")
        );
        let lines = parse(text.as_bytes()).expect("a manifest");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines.get("switch.wasm"), Some(&[2; 32]));
    }

    #[test]
    fn a_manifest_has_one_form() {
        let a = line(&[1; 32], "a.wasm");
        let b = line(&[2; 32], "b.wasm");
        for bad in [
            String::new(),
            a.trim_end().to_owned(),                 // no final line break
            format!("{b}{a}"),                       // not sorted
            format!("{a}{a}"),                       // repeated
            a.replace("  ", " "),                    // one space
            a.replace("  ", " *"),                   // binary mark
            a.replace("a.wasm", "../a.wasm"),        // leaves the directory
            a.replace("a.wasm", "A.wasm"),           // upper case
            a.replace("a.wasm", "a.txt"),            // not a component
            a.replace("0101", "0A0A"),               // upper-case hex
            a.replace('\n', "\r\n"),                 // a carriage return
            format!("{a}\n"),                        // an empty line
            format!("{}  a.wasm\n", "0".repeat(63)), // short hash
        ] {
            assert!(parse(bad.as_bytes()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn hex_round_trips() {
        let bytes: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(29));
        assert_eq!(parse_hex(&hex(&bytes)), Some(bytes));
        assert_eq!(parse_hex("zz"), None);
    }

    /// A directory with two components and their manifest, under the system's temporary directory.
    fn directory(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("brambled-components-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        let mut manifest = String::new();
        for (file, bytes) in [
            ("a.wasm", b"aaaa".as_slice()),
            ("b.wasm", b"bbbb".as_slice()),
        ] {
            std::fs::write(dir.join(file), bytes).expect("a component");
            manifest.push_str(&line(&Sha256::digest(bytes).into(), file));
        }
        std::fs::write(dir.join(MANIFEST), manifest).expect("the manifest");
        dir
    }

    #[test]
    fn listed_bytes_are_read_and_changed_bytes_refused() {
        let dir = directory("checked");
        std::fs::write(dir.join("c.wasm"), b"cccc").expect("an unlisted file");
        let opened = Components::open_dir(dir.clone(), None).expect("opens");
        assert_eq!(opened.read("a.wasm"), Ok(Some(b"aaaa".to_vec())));
        // Not listed: not this box's, though the file is there.
        assert_eq!(opened.read("c.wasm"), Ok(None));
        std::fs::write(dir.join("b.wasm"), b"BBBB").expect("changing a component");
        assert!(opened.read("b.wasm").is_err());
        std::fs::remove_file(dir.join("a.wasm")).expect("removing a component");
        assert!(
            opened.read("a.wasm").is_err(),
            "listed and missing is refused"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_release_needs_its_own_manifest() {
        let dir = directory("pinned");
        let bytes = std::fs::read(dir.join(MANIFEST)).expect("the manifest");
        let hash: [u8; 32] = Sha256::digest(&bytes).into();
        assert!(Components::open_dir(dir.clone(), Some(hash)).is_ok());
        assert!(Components::open_dir(dir.clone(), Some([0; 32])).is_err());
        std::fs::remove_file(dir.join(MANIFEST)).expect("removing the manifest");
        assert!(Components::open_dir(dir.clone(), Some(hash)).is_err());
        // Without a manifest and without a release's hash: read unchecked, as a build tree is.
        let tree = Components::open_dir(dir.clone(), None).expect("opens");
        assert_eq!(tree.manifest(), "none");
        assert_eq!(tree.read("b.wasm"), Ok(Some(b"bbbb".to_vec())));
        assert_eq!(tree.read("z.wasm"), Ok(None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
