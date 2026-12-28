//! Files as one piece of data, and where each of them is in it.

use alloc::borrow::ToOwned as _;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Files;

/// Files as one piece of data: a line for each, `OFFSET SIZE TAG NAME`, an empty line, and their bytes one after
/// another, from where the offsets count. The tag changes when the file does. `None` if a name has a line's end in it.
pub fn folder(files: &Files) -> Option<Vec<u8>> {
    let (mut index, mut all) = (String::new(), Vec::new());
    for (name, bytes) in files {
        if name.contains(['\n', '\r']) {
            return None;
        }
        // FNV-1a: enough to tell one version of a file from the next, and nothing more is asked of it.
        let tag = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        });
        index += &format!("{} {} {tag:016x} {name}\n", all.len(), bytes.len());
        all.extend_from_slice(bytes);
    }
    index.push('\n');
    Some([index.into_bytes(), all].concat())
}

/// Where a file lies in the data, and its tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Its first byte.
    pub at: u32,
    /// How many there are.
    pub size: u32,
    /// Another when the file is another.
    pub tag: String,
}

/// The files that lie in the data [`folder`] wrote, by their paths in the folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folder(BTreeMap<String, File>);

impl Folder {
    /// Reads the lines at the start of the data, up to the empty one; the files' own bytes may be missing from `data`.
    /// `None` if the lines are not whole or not of this form.
    pub fn read(data: &[u8]) -> Option<Self> {
        let end = data.windows(2).position(|w| w == b"\n\n");
        // No file at all is an empty line and nothing before it.
        let (lines, base) = match end {
            _ if data.first() == Some(&b'\n') => ("", 1),
            Some(end) => (core::str::from_utf8(data.get(..end)?).ok()?, end + 2),
            None => return None,
        };
        let base = u32::try_from(base).ok()?;
        let mut files = BTreeMap::new();
        for line in lines.lines() {
            let mut words = line.splitn(4, ' ');
            let at: u32 = words.next()?.parse().ok()?;
            let size = words.next()?.parse().ok()?;
            let (tag, name) = (words.next()?.to_owned(), words.next()?);
            let at = at.checked_add(base)?;
            files.insert(name.to_owned(), File { at, size, tag });
        }
        Some(Self(files))
    }

    /// The file `name`, by its path in the folder.
    pub fn file(&self, name: &str) -> Option<&File> {
        self.0.get(name)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;
    use alloc::vec;

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_folder_says_where_each_file_is() {
        // The tags are FNV-1a's own published ones of these three.
        let files = [("b.js", "foobar"), ("a", "a"), ("a/none", "")];
        let files = files.map(|(n, b)| (n.to_owned(), b.as_bytes().to_vec()));
        assert_eq!(
            String::from_utf8(folder(&files.into()).unwrap()).unwrap(),
            "0 1 af63dc4c8601ec8c a\n1 0 cbf29ce484222325 a/none\n1 6 85944171f73967e8 b.js\n\nafoobar"
        );
        assert_eq!(folder(&[("a\nb".to_owned(), vec![])].into()), None);
    }

    #[test]
    fn what_is_no_index_is_none() {
        const DATA: &[u8] = b"0 5 aa index.html\n5 3 bb a b/show.js\n\n<p>hijs!";
        assert_eq!(Folder::read(b"\n"), Some(Folder::default()));
        let whole = Folder::read(DATA).unwrap();
        let first = whole.file("index.html").unwrap();
        assert_eq!(&DATA[first.at as usize..][..first.size as usize], b"<p>hi");
        for at in 0..DATA.len() - b"<p>hijs!".len() {
            assert_eq!(Folder::read(&DATA[..at]), None, "{at}");
        }
        for wrong in ["x 5 aa a\n\n", "0 5 aa\n\n", "4294967295 5 aa a\n\n"] {
            assert_eq!(Folder::read(wrong.as_bytes()), None, "{wrong}");
        }
    }

    proptest! {
        /// Whatever is written is found again, each file where its bytes are.
        #[test]
        fn every_file_is_found_with_its_bytes(
            files in prop::collection::btree_map("[a-zA-Z0-9 ./_-]{1,20}", prop::collection::vec(any::<u8>(), 0..40), 0..8)
        ) {
            let data = folder(&files).unwrap();
            let read = Folder::read(&data).unwrap();
            for (name, bytes) in &files {
                let file = read.file(name).unwrap();
                let (from, to) = (file.at as usize, (file.at + file.size) as usize);
                prop_assert_eq!(&data[from..to], &bytes[..]);
            }
            prop_assert_eq!(read.file("no such file".to_string().repeat(3).as_str()), None);
        }
    }
}
