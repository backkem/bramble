//! A box that left for good starts again as a new one, in the same directory (decision 0092): what
//! a removed box's directory holds is of a key that can never be a member again.

use std::path::{Path, PathBuf};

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

/// What was worked on at a workbench, in its box's directory: its home.
pub const WORK: &str = bramble_box::WORKBENCH_DISK;

/// Removes what a box keeps in `dir`: its key and its mesh's records and map, its copies of
/// objects, its signaller root, secrets, leases and sign-in, its ground and its system address.
/// The next [`run`](crate::run) over `dir` is a new box, in no mesh, which can join one by a code.
/// A file of anyone else's in `dir` stays, and so does what the box's person worked at: its workbench's home and what
/// the devices beside it kept (decision 0115). None of that came from the mesh.
///
/// For a box that left for good ([`Handle::leave_for_good`](crate::Handle::leave_for_good)) or was
/// removed, **after its `run` has returned**. The copies it held are gone with it: a member that
/// is forgotten instead is, to its mesh, a box that vanished with its disk. `Err` names what could
/// not be removed; calling again goes on from there.
pub fn forget(dir: &Path) -> Result<(), String> {
    remove("forgetting", KEPT.map(|name| dir.join(name)))
}

/// Deletes what was worked on at the workbench of the box in `dir`: its home and what the devices beside it kept. For good, so
/// only when its person asks for just that, and **after the box's `run` has returned**. `Err` names what could not be
/// removed; calling again goes on from there.
pub fn forget_workbench(dir: &Path) -> Result<(), String> {
    let beside = crate::files::beside(dir).into_iter();
    remove("deleting", beside.chain([dir.join(WORK)]))
}

fn remove(doing: &str, paths: impl IntoIterator<Item = PathBuf>) -> Result<(), String> {
    for path in paths {
        let removed = match std::fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(e) => Err(e),
        };
        match removed {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{doing} {}: {e}", path.display()));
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
        let worked_at = ["beside-lab", "workbench"];
        for disk in ["state", "objects", "secrets", "meeting"]
            .iter()
            .chain(&worked_at)
        {
            std::fs::create_dir_all(dir.join(disk)).expect("a disk");
            std::fs::write(dir.join(disk).join("a"), "x").expect("a file");
        }
        for file in ["ground", "system-address", "theirs"] {
            std::fs::write(dir.join(file), "x").expect("a file");
        }
        forget(&dir).expect("forgotten");
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .expect("the directory stays")
            .map(|e| e.expect("an entry").file_name())
            .collect();
        left.sort_unstable();
        assert_eq!(left, ["beside-lab", "theirs", "workbench"]);
        forget(&dir).expect("again: nothing to do");
        forget_workbench(&dir).expect("deleted");
        assert_eq!(std::fs::read_dir(&dir).expect("the directory").count(), 1);
        forget_workbench(&dir).expect("again: nothing to do");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
