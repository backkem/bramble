//! `--compile-cache` (decision 0069): which directory the host's compile cache is in, the
//! program's to choose. By default the user's own cache directory
//! (`<the platform's per-user cache>/bramble/compile-cache`); `--compile-cache <dir>` names
//! another, `--compile-cache off` keeps nothing (`compile`).

use std::path::PathBuf;

use bramble_native_host::Compiler;

/// What `--compile-cache` said.
pub(crate) enum Choice {
    /// No flag: the user's cache directory, if the platform names one.
    Default,
    /// `--compile-cache off`.
    Off,
    /// `--compile-cache <dir>`.
    Dir(PathBuf),
}

impl Choice {
    /// `--compile-cache`'s value.
    pub(crate) fn parse(value: &str) -> Choice {
        match value {
            "off" => Choice::Off,
            dir => Choice::Dir(PathBuf::from(dir)),
        }
    }

    /// The compiler it gives: with no cache when the platform names no per-user cache directory,
    /// which its note says.
    pub(crate) fn compiler(self) -> Compiler {
        match self {
            Choice::Off => Compiler::open(None),
            Choice::Dir(dir) => Compiler::open(Some(dir)),
            Choice::Default => match default_dir() {
                Some(dir) => Compiler::open(Some(dir)),
                None => Compiler::without(Some(
                    "host compile-cache-unusable reason=\"this system names no per-user cache \
                     directory: give --compile-cache <dir>\""
                        .to_owned(),
                )),
            },
        }
    }
}

/// `<the platform's per-user cache directory>/bramble/compile-cache`: wasmnet's default place
/// for its own cache, `<base>/wasmnet/compile-cache`, with `bramble` in place of `wasmnet`.
fn default_dir() -> Option<PathBuf> {
    let wasmnet = wasmnet_host::default_cache_dir()?;
    let base = wasmnet.parent()?.parent()?;
    Some(base.join("bramble").join("compile-cache"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// The default is the user's, named for Bramble, beside wasmnet's own.
    #[test]
    fn the_default_is_beside_wasmnets() {
        if let (Some(ours), Some(theirs)) = (default_dir(), wasmnet_host::default_cache_dir()) {
            assert!(
                ours.ends_with(Path::new("bramble").join("compile-cache")),
                "{ours:?}"
            );
            assert_eq!(
                ours.parent().and_then(Path::parent),
                theirs.parent().and_then(Path::parent)
            );
        }
    }
}
