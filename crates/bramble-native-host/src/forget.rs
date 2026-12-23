//! A box that left for good starts again as a new one, in the same directory (decision 0092): what
//! a removed box's directory holds is of a key that can never be a member again.

use std::path::Path;

/// What the host and its devices keep in a box's directory. The node's state is last: a forgetting
/// that a power loss cut short leaves a box that still knows it was removed.
const KEPT: [&str; 8] = [
    bramble_box::SECRETS_DISK,
    bramble_box::LEASES_DISK,
    bramble_box::SIGN_IN_DISK,
    bramble_box::MEETING_DISK,
    "objects",
    crate::meet::GROUND_FILE,
    crate::system::FILE,
    "state",
];

/// Removes what a box keeps in `dir`: its key and its mesh's records and map, its copies of
/// objects, its signaller root, secrets, leases and sign-in, its ground and its system address.
/// The next [`run`](crate::run) over `dir` is a new box, in no mesh, which can join one by a code.
/// A file of anyone else's in `dir` stays.
///
/// For a box that left for good ([`Handle::leave_for_good`](crate::Handle::leave_for_good)) or was
/// removed, **after its `run` has returned**. The copies it held are gone with it: a member that
/// is forgotten instead is, to its mesh, a box that vanished with its disk. `Err` names what could
/// not be removed; calling again goes on from there.
pub fn forget(dir: &Path) -> Result<(), String> {
    for name in KEPT {
        let path = dir.join(name);
        let removed = match std::fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(e) => Err(e),
        };
        match removed {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("forgetting {}: {e}", path.display()));
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_boxs_files_go_and_no_other() {
        let dir = std::env::temp_dir().join(format!("bramble-host-forget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for disk in ["state", "objects", "secrets", "meeting"] {
            std::fs::create_dir_all(dir.join(disk)).expect("a disk");
            std::fs::write(dir.join(disk).join("a"), "x").expect("a file");
        }
        for file in ["ground", "system-address", "theirs"] {
            std::fs::write(dir.join(file), "x").expect("a file");
        }
        forget(&dir).expect("forgotten");
        let left: Vec<_> = std::fs::read_dir(&dir)
            .expect("the directory stays")
            .map(|e| e.expect("an entry").file_name())
            .collect();
        assert_eq!(left, ["theirs"]);
        forget(&dir).expect("again: nothing to do");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
