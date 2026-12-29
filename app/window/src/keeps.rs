//! What the views keep from one opening to the next (decision 0107): in memory for as long as this runs, and in files if
//! it was told where.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

/// By the place of a view.
pub(crate) struct Keeps {
    dir: Option<PathBuf>,
    all: BTreeMap<String, Vec<u8>>,
}

impl Keeps {
    pub(crate) fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            all: BTreeMap::new(),
        }
    }

    /// Nothing, the first time. What cannot be read is as none.
    pub(crate) fn of(&mut self, place: &str) -> Vec<u8> {
        if let Some(bytes) = self.all.get(place) {
            return bytes.clone();
        }
        self.dir
            .as_ref()
            .and_then(|dir| std::fs::read(dir.join(format!("{place}.keeps"))).ok())
            .unwrap_or_default()
    }

    /// Nothing is there any more.
    pub(crate) fn forget(&mut self, place: &str) {
        self.all.remove(place);
        if let Some(dir) = &self.dir {
            // Where none was, all is well.
            let _ = std::fs::remove_file(dir.join(format!("{place}.keeps")));
        }
    }

    /// The same at all places that begin so.
    pub(crate) fn forget_all(&mut self, begins: &str) {
        self.all.retain(|place, _| !place.starts_with(begins));
        let files = self.dir.iter().flat_map(std::fs::read_dir).flatten();
        for file in files.flatten() {
            let name = file.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(begins) && name.ends_with(".keeps") {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }

    /// Puts it down whole: the old bytes are there or these, and nothing between.
    pub(crate) fn keep(&mut self, place: &str, bytes: &[u8]) -> io::Result<()> {
        self.all.insert(place.to_owned(), bytes.to_vec());
        let Some(dir) = &self.dir else { return Ok(()) };
        std::fs::create_dir_all(dir)?;
        let part = dir.join(format!("{place}.part"));
        std::fs::write(&part, bytes)?;
        std::fs::rename(part, dir.join(format!("{place}.keeps")))
    }
}
