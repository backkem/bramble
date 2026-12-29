//! What a box's workbench page is opened by (decision 0127): a key in the box's directory, `<dir>/workbench-key`, readable by its owner
//! alone where the system has that, made the first time the box has a workbench and kept over its starts, so that a
//! page that is open goes on with a box that came back. What is made of it, and who gets in, is the access core's to say.
//!
//! Three lines: the key, 64 hexadecimal digits; the port its owner's browser opens the box's pages at; and the port of this
//! machine that leads there. The two are of the box's last start, and `-` where it opened none.

use std::fmt;
use std::path::{Path, PathBuf};

/// The file, in the box's directory.
const FILE: &str = "workbench-key";

/// What opens the workbench's page of a box, and where that is.
#[derive(Clone, PartialEq, Eq)]
pub struct WorkbenchKey {
    /// The key's text.
    pub key: String,
    /// The port its owner's browser opens the box's pages at: [`Self::port`], or one forwarded to it.
    pub opened_at: Option<u16>,
    /// The port of this machine's loopback that leads to the page.
    pub port: Option<u16>,
}

impl fmt::Debug for WorkbenchKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut f = f.debug_struct("WorkbenchKey");
        f.field("opened_at", &self.opened_at)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl WorkbenchKey {
    /// That of the box in `dir`, if it ever had a workbench.
    pub fn read(dir: &Path) -> Option<WorkbenchKey> {
        let file = file(dir);
        if is_open(&file) {
            return None;
        }
        let text = std::fs::read_to_string(file).ok()?;
        let mut lines = text.lines();
        let key = lines.next()?;
        let digits = key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        let mut port = || lines.next().and_then(|port| port.parse().ok());
        (key.len() == 64 && digits).then(|| WorkbenchKey {
            key: key.to_owned(),
            opened_at: port(),
            port: port(),
        })
    }

    /// That of the box in `dir` at its start, its page at these ports: the key it has, or a new one where it has none, or one that others could
    /// read.
    pub(crate) fn at_start(
        dir: &Path,
        opened_at: Option<u16>,
        port: Option<u16>,
    ) -> Result<WorkbenchKey, String> {
        let wrong = |e: &dyn fmt::Display| format!("{}: {e}", file(dir).display());
        let key = match Self::read(dir) {
            Some(has) => has.key,
            None => {
                let mut bytes = [0; 32];
                getrandom::fill(&mut bytes).map_err(|e| wrong(&e))?;
                bytes.iter().map(|b| format!("{b:02x}")).collect()
            }
        };
        let said = |port: Option<u16>| port.map_or("-".to_owned(), |port| port.to_string());
        let text = format!("{key}\n{}\n{}\n", said(opened_at), said(port));
        crate::meet::replace_private(&file(dir), &text).map_err(|e| wrong(&e))?;
        Ok(WorkbenchKey {
            key,
            opened_at,
            port,
        })
    }
}

fn file(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// Whether others can read it, where the system says so of a file.
fn is_open(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(file).is_ok_and(|about| about.permissions().mode() & 0o077 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_keeps_its_key_and_says_where_it_is_now() {
        let dir = std::env::temp_dir().join(format!("bramble-page-key-{}", std::process::id()));
        assert_eq!(WorkbenchKey::read(&dir), None);
        let first = WorkbenchKey::at_start(&dir, Some(80), Some(47080)).unwrap();
        assert_eq!(WorkbenchKey::read(&dir), Some(first.clone()));
        assert!(!format!("{first:?}").contains(&first.key));
        let again = WorkbenchKey::at_start(&dir, None, None).unwrap();
        assert_eq!((&again.key, again.port), (&first.key, None));
        assert_eq!(WorkbenchKey::read(&dir), Some(again));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let others = std::fs::Permissions::from_mode(0o644);
            std::fs::set_permissions(file(&dir), others).unwrap();
            assert_eq!(WorkbenchKey::read(&dir), None);
            let new = WorkbenchKey::at_start(&dir, None, None).unwrap();
            assert_ne!(new.key, first.key);
            assert_eq!(WorkbenchKey::read(&dir), Some(new));
        }
        std::fs::write(file(&dir), "no key\n").unwrap();
        assert_eq!(WorkbenchKey::read(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
