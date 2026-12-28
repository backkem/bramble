//! The box's secrets, leases, sign-in and workbench at rest (decisions 0074, 0078, 0091 and 0096): a
//! box refuses to start with one that others can read.
//!
//! A secret is a file of the box's directory, `<dir>/secrets/<name>`, the HTTP edge device's disk
//! `secrets`; a lease is one of `<dir>/leases/`, the same device's disk `leases`; the sign-in
//! device's is `<dir>/sign-in/`, the workbench's home `<dir>/workbench/`, what a device beside it keeps
//! `<dir>/beside-<name>/`. The program's tools write them `0600` in directories of `0700`;
//! Windows checks neither.

use std::path::Path;

/// At a box's start, before anything runs: on Unix, a file in `<dir>/secrets/` or
/// `<dir>/leases/` (decision 0078) that others may read refuses the start, naming the file and
/// what to type. Reads names and modes, no byte.
pub(crate) fn check(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    for (folder, what) in [
        (dir.join(bramble_box::SECRETS_DISK), "a secret"),
        (dir.join(bramble_box::LEASES_DISK), "a lease"),
        (dir.join(bramble_box::SIGN_IN_DISK), "a sign-in"),
        (dir.join(bramble_box::WORKBENCH_DISK), "a workbench's home"),
    ]
    .into_iter()
    .chain(
        crate::files::beside(dir)
            .into_iter()
            .map(|d| (d, "a device's files")),
    ) {
        use std::os::unix::fs::PermissionsExt as _;
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            let mode = meta.permissions().mode() & 0o777;
            if meta.is_file() && mode & 0o077 != 0 {
                return Err(format!(
                    "{shown}: {what} others can read (mode {mode:o}); it is for this box's user \
                     only: chmod 600 {shown}",
                    shown = path.display()
                ));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A secret only its user may read lets the box start; one its group may read refuses it,
    /// naming the file and what to type. Elsewhere than Unix nothing is read.
    #[test]
    fn a_secret_others_can_read_refuses_the_start() {
        let dir = std::env::temp_dir().join(format!("bramble-host-secret-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let secrets = dir.join(bramble_box::SECRETS_DISK);
        std::fs::create_dir_all(&secrets).unwrap();
        let file = secrets.join("provider");
        std::fs::write(&file, b"bramble-secret 1\nmade-up-key-0123456789\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
            assert_eq!(check(&dir), Ok(()));
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
            let refused = check(&dir).unwrap_err();
            assert!(
                refused.contains("provider") && refused.contains("chmod 600"),
                "{refused}"
            );
        }
        #[cfg(not(unix))]
        assert_eq!(check(&dir), Ok(()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
