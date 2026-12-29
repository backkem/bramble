//! The program's own directory, where the way to it lies, what views keep, and all else that is its person's alone.

use std::io;
use std::path::Path;

/// Makes it, for its person alone where the system says that of a directory. One that is there is left as it is: it was named, and is
/// somebody's.
pub(crate) fn make(dir: &Path) -> io::Result<()> {
    let mut makes = std::fs::DirBuilder::new();
    makes.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut makes, 0o700);
    makes.create(dir)
}

/// Whether others at this computer can look into it.
#[cfg(unix)]
pub(crate) fn is_open(dir: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(dir).is_ok_and(|about| about.permissions().mode() & 0o077 != 0)
}

/// Whether others at this computer may be able to look into it: Windows gives what lies in a person's own folder to them alone, and what
/// is made elsewhere to all. Who may in truth is not asked.
#[cfg(not(unix))]
pub(crate) fn is_open(dir: &Path) -> bool {
    let own = std::env::var_os("USERPROFILE").and_then(|own| Path::new(&own).canonicalize().ok());
    match (dir.canonicalize(), own) {
        (Ok(dir), Some(own)) => !dir.starts_with(own),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_its_persons_alone() {
        let own = std::env::temp_dir().join(format!("bramble-window-home-{}", std::process::id()));
        let dir = own.join("a/b");
        make(&dir).unwrap();
        make(&dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert!(!is_open(&dir));
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(is_open(&dir));
        }
        std::fs::remove_dir_all(&own).unwrap();
        #[cfg(windows)]
        {
            let own = std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
            assert!(!is_open(&own) && is_open(own.parent().unwrap()));
        }
    }
}
