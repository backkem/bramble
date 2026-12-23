//! What this binary was released as, and where its components are by default (decision 0066).
//!
//! The release's binary is built with its tag, its commit and its components manifest's own
//! SHA-256 in it (`crates/brambled/release/pack.sh`). With no `--components`, a release reads
//! `components/` beside the executable and refuses to start unless the manifest there is the one
//! it was built with; a build tree's binary, built without them, reads `target/components`
//! (`components`).

use std::path::PathBuf;

use bramble_native_host::Components;
use bramble_native_host::components::parse_hex;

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

/// Opens `given` (`--components`), or the default: beside the executable for a release's
/// binary, `target/components` for a build tree's. Refuses a manifest that is not canonical,
/// and, for a release's own directory, a missing manifest or one that is not the release's.
pub(crate) fn components(given: Option<PathBuf>) -> Result<Components, String> {
    let pinned = match PINNED {
        Some(hex) => Some(
            parse_hex(hex).ok_or("this build's BRAMBLE_COMPONENTS_SHA256 is not 64 hex digits")?,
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
