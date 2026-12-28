//! An app's older machine code leaves the compile cache (decision 0069, section 7).
//!
//! Each new version of an app is an image of its own, and so is each run of changed tests: some megabytes of machine code
//! that nothing asks for again. The least recently used go once the cache is full, but "used" is when a box last loaded it,
//! so what it loaded at its start, its workbench first of all, would go before them.
//!
//! So the box forgets by what it runs. The machine code of an image goes [`HOLDS`] after a later version of its app was
//! started here and the last replica of the older one went. Until then a `deploy` may go back to it. What an app that is
//! gone, or runs on another box now, ran last here stays: it may come back, and is one per app. Nothing is lost by this
//! that is not made again when it is asked for.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use crate::overview::field;

/// How long an older version is kept: more than the three minutes in which `deploy` goes back to it.
const HOLDS: Duration = Duration::from_secs(5 * 60);

/// Which images this run of the box started for apps, by the hex of their SHA-256.
#[derive(Default)]
pub(crate) struct Outdated {
    /// What each app was started from last.
    last: BTreeMap<String, String>,
    /// Those the fabric keeps for a replica.
    held: BTreeSet<String>,
    /// Those that are neither, and since when.
    since: BTreeMap<String, Duration>,
}

impl Outdated {
    /// A line the node wrote, at `now` since the box started.
    pub(crate) fn heard(&mut self, line: &str, now: Duration) {
        if !line.starts_with("replica-start ") {
            return;
        }
        let (Some(app), Some(image)) = (field(line, "app"), field(line, "image")) else {
            return;
        };
        // An image by a catalog's name is the box's own component, and stays.
        let image = by_hash(image).unwrap_or_default();
        self.since.remove(image);
        if !image.is_empty() {
            self.held.insert(image.to_owned());
        }
        if let Some(before) = self.last.insert(app.to_owned(), image.to_owned()) {
            self.let_go(&before, now);
        }
    }

    /// The fabric no longer keeps the image `digest` for the node.
    pub(crate) fn dropped(&mut self, digest: &str, now: Duration) {
        if let Some(image) = by_hash(digest)
            && self.held.remove(image)
        {
            self.let_go(image, now);
        }
    }

    fn let_go(&mut self, image: &str, now: Duration) {
        let needed = self.held.contains(image) || self.last.values().any(|last| last == image);
        if !needed && !image.is_empty() {
            self.since.insert(image.to_owned(), now);
        }
    }

    /// Takes what is outdated by `now` out of the cache in `dir`, and gives the console's lines. What cannot go yet
    /// (Windows keeps a file that is still mapped) is tried again as long after.
    pub(crate) fn clear(&mut self, dir: Option<&Path>, now: Duration) -> Vec<String> {
        let due = |since: &Duration| now >= since.saturating_add(HOLDS);
        if !self.since.values().any(due) {
            return Vec::new();
        }
        let images: Vec<String> = (self.since.iter())
            .filter(|(_, since)| due(since))
            .map(|(image, _)| image.clone())
            .collect();
        let mut lines = Vec::new();
        for image in images {
            match dir.map_or(Ok(0), |dir| remove(dir, &image)) {
                Ok(bytes) => {
                    self.since.remove(&image);
                    if bytes > 0 {
                        lines.push(format!(
                            "host compiled-dropped image=sha256:{image} bytes={bytes}"
                        ));
                    }
                }
                Err(_) => {
                    self.since.insert(image, now);
                }
            }
        }
        lines
    }
}

/// The hex of a reference `sha256:<64 hex digits>`.
fn by_hash(image: &str) -> Option<&str> {
    let hex = image.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

/// Removes the machine code of `image` from the cache in `dir`, for whatever engine it was made: wasmnet names it
/// `<image>-<engine>.cwasm`. How many bytes went.
fn remove(dir: &Path, image: &str) -> std::io::Result<u64> {
    let mut bytes = 0;
    for file in std::fs::read_dir(dir)? {
        let file = file?;
        let name = file.file_name();
        let its = name.to_str().and_then(|n| n.strip_prefix(image));
        if its.is_some_and(|rest| rest.starts_with('-') && rest.ends_with(".cwasm")) {
            let long = file.metadata()?.len();
            std::fs::remove_file(file.path())?;
            bytes += long;
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    fn hex(n: u8) -> String {
        format!("{n:02x}").repeat(32)
    }

    /// A cache that holds machine code of five images for one engine, and of the first for another; and a box.
    struct Case {
        dir: std::path::PathBuf,
        outdated: Outdated,
    }

    impl Case {
        fn new(name: &str) -> Case {
            let dir = std::env::temp_dir().join(format!("outdated-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            for n in 1..=5 {
                std::fs::write(dir.join(format!("{}-e1.cwasm", hex(n))), b"code").unwrap();
            }
            std::fs::write(dir.join(format!("{}-e2.cwasm", hex(1))), b"code").unwrap();
            let outdated = Outdated::default();
            Case { dir, outdated }
        }

        fn starts(&mut self, app: &str, n: u8, at: Duration) {
            let line = format!(
                "replica-start app={app} replica={app}-1-1 image=sha256:{} address=[::1]:80",
                hex(n)
            );
            self.outdated.heard(&line, at);
        }

        fn drops(&mut self, n: u8, at: Duration) {
            self.outdated.dropped(&format!("sha256:{}", hex(n)), at);
        }

        /// Whose machine code is there at `at`.
        fn there(&mut self, at: Duration) -> Vec<u8> {
            self.outdated.clear(Some(&self.dir), at);
            let named = |n: &u8| {
                (std::fs::read_dir(&self.dir).unwrap()).any(|f| {
                    f.unwrap()
                        .file_name()
                        .to_str()
                        .unwrap()
                        .starts_with(&hex(*n))
                })
            };
            (1..=5).filter(named).collect()
        }
    }

    impl Drop for Case {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// The older version goes once the newer holds: five minutes after its last replica went, never while one runs. What
    /// this run of the box did not start for an app is never touched.
    #[test]
    fn an_older_version_goes_once_the_newer_holds() {
        let mut b = Case::new("older");
        b.starts("notes", 1, MINUTE);
        b.starts("notes", 2, 2 * MINUTE);
        assert_eq!(b.there(20 * MINUTE), [1, 2, 3, 4, 5], "a replica runs on");
        b.drops(1, 20 * MINUTE);
        assert_eq!(b.there(24 * MINUTE), [1, 2, 3, 4, 5]);
        assert_eq!(b.there(25 * MINUTE), [2, 3, 4, 5]);
        assert_eq!(b.there(60 * MINUTE), [2, 3, 4, 5]);
    }

    /// Gone back to within the three minutes, the older one stays and the newer goes.
    #[test]
    fn what_is_gone_back_to_stays() {
        let mut b = Case::new("back");
        b.starts("notes", 1, MINUTE);
        b.starts("notes", 2, 2 * MINUTE);
        b.drops(1, 2 * MINUTE);
        b.starts("notes", 1, 5 * MINUTE);
        b.drops(2, 5 * MINUTE);
        assert_eq!(b.there(9 * MINUTE), [1, 2, 3, 4, 5]);
        assert_eq!(b.there(60 * MINUTE), [1, 3, 4, 5]);
    }

    /// Tests whose app is gone after each run: the last run's stays, the one before goes when the next runs. An app that
    /// is gone or runs elsewhere now keeps its last, and what another app was started from last stays too.
    #[test]
    fn what_an_app_ran_last_stays() {
        let mut b = Case::new("last");
        b.starts("tests-notes", 1, MINUTE);
        b.drops(1, MINUTE);
        b.starts("away", 5, MINUTE);
        b.drops(5, MINUTE);
        assert_eq!(b.there(60 * MINUTE), [1, 2, 3, 4, 5]);
        b.starts("tests-notes", 2, 60 * MINUTE);
        b.drops(2, 61 * MINUTE);
        assert_eq!(b.there(66 * MINUTE), [2, 3, 4, 5]);
        b.starts("copy", 2, 70 * MINUTE);
        b.starts("tests-notes", 3, 70 * MINUTE);
        assert_eq!(b.there(99 * MINUTE), [2, 3, 4, 5]);
    }

    /// An app's later version may be a component of the box's own, by its name; what is no hash names no file.
    #[test]
    fn a_name_is_no_hash() {
        let mut b = Case::new("name");
        b.starts("notes", 1, MINUTE);
        let line = "replica-start app=notes replica=notes-1-2 image=bramble-app-noticeboard";
        b.outdated.heard(line, 2 * MINUTE);
        b.drops(1, 2 * MINUTE);
        for none in ["sha256:", "sha256:01", ""] {
            b.outdated.dropped(none, 2 * MINUTE);
        }
        assert_eq!(b.there(9 * MINUTE), [2, 3, 4, 5]);
    }
}
