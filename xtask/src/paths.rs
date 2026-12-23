//! No path of the building machine in what is built (`PLAN.md`, K3): a component carries the path
//! of each source that can panic, so built as it comes it says who built it and where, and one
//! commit gives other bytes in another directory. Every wasm build of this crate's is told to
//! write the machine's places under fixed names ([`Places::name`]), and what it built is read for
//! the ones it was told to leave out ([`Places::check`]).

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Result;

/// What separates the flags in `CARGO_ENCODED_RUSTFLAGS`.
const UNIT: &str = "\u{1f}";

/// The machine's places, each with the name it is written under, the general before the
/// particular: rustc takes the last that fits.
pub(crate) struct Places(Vec<(String, &'static str)>);

impl Places {
    /// The places of a build of the workspace at `root` into `target`, with `wasmnet` and
    /// `wasmshim` checked out where they are.
    pub(crate) fn new(
        root: &Path,
        target: &Path,
        wasmnet: &Path,
        wasmshim: Option<&Path>,
    ) -> Places {
        let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"));
        let of = |variable: &str, below: &str| {
            env::var_os(variable)
                .filter(|v| !v.is_empty())
                .or_else(|| Some(Path::new(home.as_ref()?).join(below).into()))
        };
        let places = [
            (of("RUSTUP_HOME", ".rustup"), "/rustup"),
            (of("CARGO_HOME", ".cargo"), "/cargo"),
            (Some(root.into()), "/bramble"),
            (Some(target.into()), "/target"),
            (Some(wasmnet.into()), "/wasmnet"),
            (wasmshim.map(OsString::from), "/wasmshim"),
        ];
        let text = |p: OsString| {
            let path = PathBuf::from(p);
            path.to_str()
                .map(|p| p.trim_end_matches(['/', '\\']).to_owned())
        };
        Places(
            places
                .into_iter()
                .filter_map(|(path, name)| Some((text(path?)?, name)))
                .filter(|(path, _)| !path.is_empty())
                .collect(),
        )
    }

    /// Tells the cargo command `cmd` to write each place under its name, beside the flags the
    /// environment gives rustc.
    pub(crate) fn name<'c>(&self, cmd: &'c mut Command) -> &'c mut Command {
        let given = env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_else(|_| {
            let flags = env::var("RUSTFLAGS").unwrap_or_default();
            flags.split_whitespace().collect::<Vec<_>>().join(UNIT)
        });
        cmd.env("CARGO_ENCODED_RUSTFLAGS", self.flags(&given))
    }

    fn flags(&self, given: &str) -> String {
        let mut flags: Vec<String> = Vec::new();
        if !given.is_empty() {
            flags.push(given.to_owned());
        }
        for (path, name) in &self.0 {
            flags.push(format!("--remap-path-prefix={path}={name}"));
            // Windows: the other way some tools spell it.
            let slashes = path.replace('\\', "/");
            if slashes != *path {
                flags.push(format!("--remap-path-prefix={slashes}={name}"));
            }
        }
        flags.join(UNIT)
    }

    /// Fails, naming them, if any of `files` still holds a path below one of the places.
    pub(crate) fn check(&self, files: &[PathBuf]) -> Result<()> {
        let mut held = Vec::new();
        for file in files {
            if let Some(name) = self.held(&fs::read(file)?) {
                held.push(format!("  {}: below {name}", file.display()));
            }
        }
        if held.is_empty() {
            return Ok(());
        }
        Err(format!(
            "paths of this machine in what was built:\n{}",
            held.join("\n")
        )
        .into())
    }

    /// The name of a place whose path `bytes` holds, in any case and with either slash.
    fn held(&self, bytes: &[u8]) -> Option<&'static str> {
        let plain = |bytes: &[u8]| -> String {
            let one = |b: &u8| match b {
                b'\\' => '/',
                b if b.is_ascii() => char::from(b.to_ascii_lowercase()),
                _ => '\u{1a}',
            };
            bytes.iter().map(one).collect()
        };
        let bytes = plain(bytes);
        self.0
            .iter()
            .find(|(path, _)| bytes.contains(&format!("{}/", plain(path.as_bytes()))))
            .map(|(_, name)| *name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Places {
        Places(vec![
            (r"D:\Homes\Ada\.cargo".to_owned(), "/cargo"),
            ("/made/tree".to_owned(), "/bramble"),
        ])
    }

    #[test]
    fn each_place_is_named_in_each_spelling_beside_the_flags_given() {
        let flags = places().flags("-C\u{1f}opt-level=3");
        let want = [
            "-C",
            "opt-level=3",
            r"--remap-path-prefix=D:\Homes\Ada\.cargo=/cargo",
            "--remap-path-prefix=D:/Homes/Ada/.cargo=/cargo",
            "--remap-path-prefix=/made/tree=/bramble",
        ];
        assert_eq!(flags.split(UNIT).collect::<Vec<_>>(), want);
        assert!(places().flags("").starts_with("--remap-path-prefix="));
    }

    #[test]
    fn a_path_left_is_found_however_it_is_spelled() {
        for (bytes, want) in [
            (
                &b"\0d:/homes/ada/.cargo/registry/src/x.rs\xff"[..],
                Some("/cargo"),
            ),
            (br"\xD:\Homes\Ada\.cargo\git", Some("/cargo")),
            (b"at /made/tree/crates/a.rs:3", Some("/bramble")),
            (b"/made/trees/a.rs /cargo/registry /bramble/crates", None),
            (b"", None),
        ] {
            assert_eq!(places().held(bytes), want, "{}", bytes.escape_ascii());
        }
    }
}
