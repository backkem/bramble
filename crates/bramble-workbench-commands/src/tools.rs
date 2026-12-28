//! What the commands share: how one ends, a directory for its files, and the machine's own tools.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// How a command ended that did not do what it was asked.
#[derive(Debug)]
pub(crate) enum End {
    /// Why, to be said, and its exit code.
    Said(u8, String),
    /// It was said already.
    Code(u8),
}

pub(crate) type Done<T = ()> = Result<T, End>;

/// Asked for something there is not: a wrong word or a wrong file.
pub(crate) const USAGE: u8 = 2;
/// Whom it asks is not there, or has not got it.
pub(crate) const UNAVAILABLE: u8 = 69;

impl End {
    /// Says it as `me`, if it is not said yet: the exit code.
    pub(crate) fn told(self, me: &str) -> u8 {
        match self {
            End::Said(code, words) => {
                eprintln!("{me}: {words}");
                code
            }
            End::Code(code) => code,
        }
    }
}

/// What the system would not do.
impl From<io::Error> for End {
    fn from(why: io::Error) -> End {
        End::Said(1, why.to_string())
    }
}

/// Fails with these words.
pub(crate) fn no<T>(code: u8, words: impl Into<String>) -> Done<T> {
    Err(End::Said(code, words.into()))
}

/// Where a command says what it has to say.
#[derive(Clone, Copy)]
pub(crate) enum To {
    /// To whoever asked.
    Out,
    /// Beside the answer, which is another's.
    Beside,
}

impl To {
    /// Says these bytes at once. Nobody may be listening any more.
    pub(crate) fn say(self, bytes: &[u8]) {
        let _ = match self {
            To::Out => {
                let mut out = io::stdout().lock();
                out.write_all(bytes).and_then(|()| out.flush())
            }
            To::Beside => io::stderr().lock().write_all(bytes),
        };
    }

    pub(crate) fn stdio(self) -> Stdio {
        match self {
            To::Out => io::stdout().into(),
            To::Beside => io::stderr().into(),
        }
    }
}

/// A directory of this command's own, gone when it ends.
pub(crate) struct Room(PathBuf);

impl Room {
    pub(crate) fn new() -> io::Result<Room> {
        let all = std::env::temp_dir();
        for n in 0.. {
            let room = all.join(format!("bench-{}-{n}", std::process::id()));
            match fs::DirBuilder::new().mode(0o700).create(&room) {
                Err(why) if why.kind() == io::ErrorKind::AlreadyExists => {}
                made => return made.map(|()| Room(room)),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    pub(crate) fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `curl`, which says nothing but why it failed, into the file `err`.
pub(crate) fn curl(err: &Path) -> io::Result<Command> {
    let mut curl = Command::new("curl");
    curl.arg("-sS").stderr(File::create(err)?);
    Ok(curl)
}

/// A file's text, whatever is in it; empty if there is none.
pub(crate) fn text(file: &Path) -> String {
    let bytes = fs::read(file).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The SHA-256 of a file, in hexadecimal digits.
pub(crate) fn sha256(file: &Path) -> io::Result<String> {
    let mut sum = Command::new("sha256sum");
    let said = sum.stdin(File::open(file)?).output()?;
    match said.stdout.get(..64).map(str::from_utf8) {
        Some(Ok(hash)) if said.status.success() => Ok(hash.to_owned()),
        _ => Err(io::Error::other("sha256sum gave no hash")),
    }
}

/// Whether `bytes` hold `word`. Most bytes are not looked at (Horspool's way): an app is many
/// megabytes, and the machine here is emulated.
pub(crate) fn holds(bytes: &[u8], word: &[u8]) -> bool {
    let Some(last) = word.len().checked_sub(1) else {
        return true;
    };
    let mut skip = [word.len(); 256];
    for (at, byte) in word[..last].iter().enumerate() {
        skip[usize::from(*byte)] = last - at;
    }
    let mut end = last;
    while let Some(byte) = bytes.get(end) {
        if bytes[..=end].ends_with(word) {
            return true;
        }
        end += skip[usize::from(*byte)];
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_found_wherever_it_stands() {
        assert!(holds(b"wasi:wasi:webgpu/", b"wasi:webgpu/"));
        assert!(holds(b"\0\xffa", b"a"));
        assert!(!holds(b"wasi:webgpu", b"wasi:webgpu/"));
        assert!(!holds(b"", b"a"));
    }

    #[test]
    fn a_room_is_gone_with_who_made_it() {
        let (one, two) = (Room::new().unwrap(), Room::new().unwrap());
        fs::write(one.file("a"), "b").unwrap();
        assert_eq!(text(&one.file("a")), "b");
        let was = one.file("");
        assert_ne!(was, two.file(""));
        drop(one);
        assert!(!was.exists() && two.file("").exists());
    }
}
