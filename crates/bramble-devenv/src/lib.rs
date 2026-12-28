//! A device a box's owner brings, as one WebAssembly file: a development environment, which stands beside a
//! workbench and checks, tests and builds projects of one kind (decision 0117), or a workbench itself
//! (decision 0119). Its component, what it says of itself, and the files it runs from.
//!
//! The file is an ordinary component with custom sections after its last other one, so every tool that
//! reads a component reads it:
//!
//! | Section | What |
//! |---|---|
//! | `bramble-devenv` or `bramble-workbench` | what it says of itself, a [`Devenv`] or a [`Workbench`] as text; exactly one, before its files |
//! | `bramble-devenv-file` | a file: its name (its length as a LEB128 number, then its bytes) and what it holds; as many as there are files, each under 4 GB |
//! | `code-` and 64 hexadecimal digits | a piece of the component's code: a core module it imports by this name, which says its SHA-256; as many as there are |
//!
//! Whoever runs it compiles the component without them ([`Layout::component`]), then each piece by itself
//! ([`Layout::pieces`]), and serves the files by ranges of the file ([`Layout::files`]). So nobody holds the
//! whole file, and an image of a gigabyte is neither compiled nor in memory. A component that says nothing
//! of itself may bring pieces too: it is read as a `Layout<()>`.
//!
//! Sans-IO: [`read`] asks for the ranges it needs, and [`description`] and [`file_head`] give the bytes
//! to append.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The first line of what an environment says of itself, and with it the version of the contract by which its
/// projects are sent and answered (decision 0117).
const FIRST: &str = "bramble-devenv 1";
/// The most bytes in what an environment says of itself.
const MOST_TEXT: u32 = 16 * 1024;
/// The most files.
const MOST_FILES: usize = 64;
/// The most pieces of code: enough for a program of hundreds of megabytes.
const MOST_PIECES: usize = 4096;

/// The first line of what a workbench says of itself.
const FIRST_WORKBENCH: &str = "bramble-workbench 1";

const FILE: &str = "bramble-devenv-file";
/// What the name of a piece of code begins with, before 64 hexadecimal digits.
const PIECE: &str = "code-";
/// What a component begins with.
const COMPONENT: [u8; 8] = *b"\0asm\x0d\0\x01\0";

/// What an environment says of itself.
///
/// As text, a line for each, in this order, a space after the first word and after the second where
/// there are three:
///
/// ```text
/// bramble-devenv 1
/// name js
/// about Apps in JavaScript, a page and a small server
/// version 0.0.23
/// at 8080 /tools/js
/// mark app.json
/// verb check is it right, without running it
/// verb test its tests
/// verb build the app a box runs
/// guide app how an app is written, with a small whole one
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Devenv {
    /// What it is called: 1 to 24 small letters and `-`, a letter first, as every device beside a workbench.
    pub name: String,
    /// What it is for, a line for people.
    pub about: String,
    /// Its version, for people.
    pub version: String,
    /// The port it serves at.
    pub port: u16,
    /// What its requests' paths begin with: empty, or `/` and more, with no `/` at the end.
    pub path: String,
    /// The file that marks a folder as a project of its kind.
    pub mark: String,
    /// What it does with a project, each with a line of words: one at least. `check`, `test` and `build` mean the
    /// same wherever they are; what `build` made is fetched, and an environment without it makes nothing.
    pub verbs: Vec<(String, String)>,
    /// The topics of its guide, the first to be read first, each with a line of words.
    pub guide: Vec<(String, String)>,
}

/// What a workbench says of itself: as [`Devenv`]'s text, its first line `bramble-workbench 1`, and `name`,
/// `about` and `version` alone. How it runs is in its files (`settings`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workbench {
    /// What it is called: 1 to 24 small letters and `-`, a letter first.
    pub name: String,
    /// What it is for, a line for people.
    pub about: String,
    /// Its version, for people.
    pub version: String,
}

/// What one of these files may say of itself.
pub trait Says: Sized {
    /// The section that says it, if it must be there.
    const SECTION: Option<&'static str>;
    /// What a file without it is not, in words.
    const WHAT: &'static str;
    /// Reads it; without a [`Says::SECTION`], of nothing.
    fn says(text: &str) -> Result<Self, Refused>;
}

impl Says for Devenv {
    const SECTION: Option<&'static str> = Some("bramble-devenv");
    const WHAT: &'static str = "development environment";
    fn says(text: &str) -> Result<Self, Refused> {
        Devenv::parse(text)
    }
}

impl Says for Workbench {
    const SECTION: Option<&'static str> = Some("bramble-workbench");
    const WHAT: &'static str = "workbench";
    fn says(text: &str) -> Result<Self, Refused> {
        Workbench::parse(text)
    }
}

/// A component that says nothing of itself.
impl Says for () {
    const SECTION: Option<&'static str> = None;
    const WHAT: &'static str = "component";
    fn says(_: &str) -> Result<Self, Refused> {
        Ok(())
    }
}

/// Why a file or a text is no such device.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// It is no WebAssembly component.
    NotAComponent,
    /// It is a component that does not say that it is this.
    SaysNothing(&'static str),
    /// What it says is not in the form, and which line is not.
    Text(String),
    /// Its sections are not in the form, and how.
    Sections(&'static str),
}

impl core::fmt::Display for Refused {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Refused::NotAComponent => f.write_str("no WebAssembly component"),
            Refused::SaysNothing(what) => write!(f, "a component, and no {what}"),
            Refused::Text(line) => write!(f, "what it says of itself is not in the form: {line}"),
            Refused::Sections(why) => write!(f, "its sections are not in the form: {why}"),
        }
    }
}

impl core::error::Error for Refused {}

fn small_word(text: &str) -> bool {
    (1..=24).contains(&text.len())
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}

fn line_of_words(text: &str) -> bool {
    (1..=200).contains(&text.chars().count())
        && text.trim() == text
        && !text.chars().any(char::is_control)
}

fn plain(text: &str, more: &[u8]) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_alphanumeric() || more.contains(&b))
}

/// Whether a section of this name is a piece of code.
fn piece_name(name: &str) -> bool {
    let hash = name.strip_prefix(PIECE).unwrap_or("");
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn refused(line: &str) -> Refused {
    Refused::Text(line.chars().take(80).collect())
}

/// What `line` says after `word`.
fn after(line: Option<&str>, word: &str) -> Result<String, Refused> {
    let line = line.unwrap_or("");
    let rest = line.strip_prefix(word).and_then(|l| l.strip_prefix(' '));
    rest.map(str::to_owned)
        .ok_or_else(|| refused(&format!("{line:?} where `{word}` is due")))
}

/// Refuses a name, a purpose and a version no text can say.
fn check_head(name: &str, about: &str, version: &str) -> Result<(), Refused> {
    let refused = |what: &str| Err(Refused::Text(what.to_owned()));
    if !small_word(name) {
        return refused("its name is 1 to 24 small letters and `-`, a letter first");
    }
    if !line_of_words(about) || !line_of_words(version) {
        return refused("what it is for and its version are a line of words each");
    }
    Ok(())
}

impl Workbench {
    /// Reads what a workbench says of itself.
    pub fn parse(text: &str) -> Result<Workbench, Refused> {
        let mut lines = text.lines();
        let first = lines.next().unwrap_or("");
        if first != FIRST_WORKBENCH {
            return Err(refused(first));
        }
        let read = Workbench {
            name: after(lines.next(), "name")?,
            about: after(lines.next(), "about")?,
            version: after(lines.next(), "version")?,
        };
        check_head(&read.name, &read.about, &read.version)?;
        if read.text() == text {
            Ok(read)
        } else {
            Err(refused(
                "more than its name, what it is for and its version",
            ))
        }
    }

    /// The text that says it.
    pub fn text(&self) -> String {
        format!(
            "{FIRST_WORKBENCH}\nname {}\nabout {}\nversion {}\n",
            self.name, self.about, self.version
        )
    }
}

/// Whether a file of an environment may be called this: small letters, digits, `.` and `-`, a letter or digit first.
fn file_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && !name.starts_with(['.', '-'])
        && !name.ends_with('.')
        && !name.bytes().any(|b| b.is_ascii_uppercase())
        && plain(name, b".-")
}

impl Devenv {
    /// Reads what an environment says of itself.
    pub fn parse(text: &str) -> Result<Devenv, Refused> {
        let mut lines = text.lines();
        let first = lines.next().unwrap_or("");
        if first != FIRST {
            return Err(refused(first));
        }
        let mut next = |word: &str| after(lines.next(), word);
        let (name, about, version) = (next("name")?, next("about")?, next("version")?);
        let at = next("at")?;
        let (port, path) = at.split_once(' ').unwrap_or((&at, ""));
        let port = port.parse().map_err(|_| refused(&at))?;
        let mut read = Devenv {
            name,
            about,
            version,
            port,
            path: path.to_owned(),
            mark: next("mark")?,
            verbs: Vec::new(),
            guide: Vec::new(),
        };
        for line in lines {
            let mut words = line.splitn(3, ' ');
            let of = match words.next() {
                Some("verb") => &mut read.verbs,
                Some("guide") => &mut read.guide,
                _ => return Err(refused(line)),
            };
            let (what, words) = words
                .next()
                .zip(words.next())
                .ok_or_else(|| refused(line))?;
            of.push((what.to_owned(), words.to_owned()));
        }
        read.check()?;
        // One text for one environment: what is read is what would be written.
        if read.text() == text {
            Ok(read)
        } else {
            Err(refused(
                "lines out of their order, or not one line's end each",
            ))
        }
    }

    /// Refuses one that no text can say.
    pub fn check(&self) -> Result<(), Refused> {
        let refused = |what: &str| Err(Refused::Text(what.to_owned()));
        check_head(&self.name, &self.about, &self.version)?;
        if self.port == 0 {
            return refused("its port is 1 to 65535");
        }
        let path = &self.path;
        if !path.is_empty()
            && (!path.starts_with('/') || path.ends_with('/') || !plain(path, b"/._-"))
        {
            return refused("its path is empty, or `/` and letters, digits, `/`, `.`, `_` and `-`");
        }
        if !(1..=64).contains(&self.mark.len())
            || self.mark.starts_with('.')
            || !plain(&self.mark, b"._-")
        {
            return refused("its mark is a file's name of letters, digits, `.`, `_` and `-`");
        }
        for all in [&self.verbs, &self.guide] {
            for (i, (what, words)) in all.iter().enumerate() {
                if !small_word(what) || !line_of_words(words) {
                    return refused(&format!(
                        "{what}: a word of small letters, and a line of words"
                    ));
                }
                if all.iter().take(i).any(|(w, _)| w == what) {
                    return refused(&format!("{what} twice"));
                }
            }
        }
        if self.verbs.is_empty() {
            return refused("it has no verb");
        }
        if self.guide.is_empty() {
            return refused("it has no guide");
        }
        if self.text().len() > MOST_TEXT as usize {
            return refused("it is too long");
        }
        Ok(())
    }

    /// The text that says it.
    pub fn text(&self) -> String {
        let mut text = format!(
            "{FIRST}\nname {}\nabout {}\nversion {}\nat {}",
            self.name, self.about, self.version, self.port
        );
        if !self.path.is_empty() {
            text.push(' ');
            text.push_str(&self.path);
        }
        text.push_str(&format!("\nmark {}\n", self.mark));
        for (word, all) in [("verb", &self.verbs), ("guide", &self.guide)] {
            for (what, words) in all {
                text.push_str(&format!("{word} {what} {words}\n"));
            }
        }
        text
    }
}

/// Where the parts of such a file are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout<S = Devenv> {
    /// What it says of itself.
    pub says: S,
    /// The component is the file's first bytes, this many: what is compiled.
    pub component: u64,
    /// The files it runs from, by name: where each begins, and its length.
    pub files: Vec<(String, u64, u64)>,
    /// The pieces of its component's code, by the name it imports each by: where each begins, and its length.
    /// That a piece is what its name says is for whoever compiles it to see.
    pub pieces: Vec<(String, u64, u64)>,
}

/// Reads where the parts of the file of `length` bytes are, with `bytes` to give a range of it: from where, and at
/// most how many bytes. A read that comes back short of the file's end is refused.
pub fn read<S: Says, E: From<Refused>>(
    length: u64,
    bytes: &mut dyn FnMut(u64, u32) -> Result<Vec<u8>, E>,
) -> Result<Layout<S>, E> {
    let sections = |why| E::from(Refused::Sections(why));
    if bytes(0, 8)? != COMPONENT {
        return Err(Refused::NotAComponent.into());
    }
    let mut at = 8;
    // Where the component ends: at the first of these sections.
    let mut component: Option<u64> = None;
    let mut says: Option<S> = None;
    let mut files: Vec<(String, u64, u64)> = Vec::new();
    let mut pieces: Vec<(String, u64, u64)> = Vec::new();
    while at < length {
        // A section's head and, of a custom one, its name: more than enough for the longest here.
        let head = bytes(at, 192)?;
        let mut r = Reader {
            bytes: &head,
            at: 0,
        };
        let (id, size) = r.byte().zip(r.number()).ok_or(Refused::NotAComponent)?;
        let content = at + r.at as u64;
        let end = content + u64::from(size);
        if end > length {
            return Err(sections("one goes past the file's end"));
        }
        let name = if id == 0 { r.name() } else { None };
        let after = at + r.at as u64;
        let held = end.checked_sub(after);
        let held = held.ok_or_else(|| sections("a name goes past its section"))?;
        match name {
            Some(name) if S::SECTION == Some(name) => {
                if says.is_some() {
                    return Err(sections("it says twice what it is"));
                }
                let size = u32::try_from(held).ok().filter(|n| *n <= MOST_TEXT);
                let size = size.ok_or_else(|| sections("what it says of itself is too long"))?;
                let text = bytes(after, size)?;
                let text = core::str::from_utf8(&text)
                    .map_err(|_| Refused::Text("not UTF-8".to_owned()))?;
                says = Some(S::says(text)?);
            }
            Some(FILE) if says.is_some() => {
                let name = r.name().filter(|n| file_name(n));
                let name = name.ok_or_else(|| sections("a file with no name a file may have"))?;
                let from = at + r.at as u64;
                let held = end
                    .checked_sub(from)
                    .ok_or_else(|| sections("a file's name goes past its section"))?;
                if files.iter().any(|(n, ..)| n == name) || files.len() >= MOST_FILES {
                    return Err(sections("two files of one name, or too many"));
                }
                files.push((name.to_owned(), from, held));
            }
            Some(name) if piece_name(name) => {
                if pieces.iter().any(|(n, ..)| n == name) || pieces.len() >= MOST_PIECES {
                    return Err(sections("two pieces of code of one name, or too many"));
                }
                pieces.push((name.to_owned(), after, held));
            }
            _ if component.is_some() => {
                if says.is_none() && S::SECTION.is_some() {
                    break;
                }
                return Err(sections("something stands after its component"));
            }
            _ => {
                at = end;
                continue;
            }
        }
        component.get_or_insert(at);
        at = end;
    }
    let says = match says {
        Some(says) => says,
        None if S::SECTION.is_none() => S::says("")?,
        None => return Err(Refused::SaysNothing(S::WHAT).into()),
    };
    Ok(Layout {
        says,
        component: component.unwrap_or(length),
        files,
        pieces,
    })
}

/// The section that says what a workbench is, to append to its component.
pub fn workbench_description(workbench: &Workbench) -> Result<Vec<u8>, Refused> {
    let text = workbench.text();
    Workbench::parse(&text)?;
    section(<Workbench as Says>::SECTION, &text)
}

fn section(name: Option<&str>, text: &str) -> Result<Vec<u8>, Refused> {
    let mut out = head(name.unwrap_or(""), &[], text.len() as u64)?;
    out.extend_from_slice(text.as_bytes());
    Ok(out)
}

/// The head of the section of a piece of code called `name` of `length` bytes, which are appended after it.
pub fn piece_head(name: &str, length: u64) -> Result<Vec<u8>, Refused> {
    if !piece_name(name) {
        return Err(Refused::Sections(
            "a piece of code whose name says no SHA-256",
        ));
    }
    head(name, &[], length)
}

/// The section that says what an environment is, to append to its component.
pub fn description(devenv: &Devenv) -> Result<Vec<u8>, Refused> {
    devenv.check()?;
    section(<Devenv as Says>::SECTION, &devenv.text())
}

/// The head of the section of a file called `name` of `length` bytes, which are appended after it.
pub fn file_head(name: &str, length: u64) -> Result<Vec<u8>, Refused> {
    if !file_name(name) {
        return Err(Refused::Sections("a file with no name a file may have"));
    }
    let mut inner = Vec::new();
    number(&mut inner, name.len() as u32);
    inner.extend_from_slice(name.as_bytes());
    head(FILE, &inner, length)
}

/// A custom section's head: its name, `inner`, and `length` bytes to come.
fn head(name: &str, inner: &[u8], length: u64) -> Result<Vec<u8>, Refused> {
    let mut content = Vec::new();
    number(&mut content, name.len() as u32);
    content.extend_from_slice(name.as_bytes());
    content.extend_from_slice(inner);
    let size = length.checked_add(content.len() as u64);
    let size = size.and_then(|s| u32::try_from(s).ok());
    let mut out = Vec::from([0]);
    number(
        &mut out,
        size.ok_or(Refused::Sections("a file of 4 GB or more"))?,
    );
    out.extend_from_slice(&content);
    Ok(out)
}

fn number(out: &mut Vec<u8>, mut n: u32) {
    while n >= 0x80 {
        out.push((n & 0x7f) as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// Bytes read in order; `None` past their end.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Option<u8> {
        let b = self.bytes.get(self.at).copied()?;
        self.at += 1;
        Some(b)
    }

    fn number(&mut self) -> Option<u32> {
        let mut value = 0u64;
        for shift in [0, 7, 14, 21, 28] {
            let b = self.byte()?;
            value |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return u32::try_from(value).ok();
            }
        }
        None
    }

    fn name(&mut self) -> Option<&'a str> {
        let n = usize::try_from(self.number()?).ok()?;
        let end = self.at.checked_add(n)?;
        let name = core::str::from_utf8(self.bytes.get(self.at..end)?).ok()?;
        self.at = end;
        Some(name)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use proptest::prelude::*;

    use super::*;

    const TEXT: &str = "bramble-devenv 1\nname js\nabout Apps in JavaScript\nversion 0.0.23\n\
        at 8080 /tools/js\nmark app.json\nverb check is it right\nverb test its tests\n\
        verb build the app a box runs\nverb page a page around a view\nguide app how an app is written\n";
    const VERBS: &str = "verb check is it right\nverb test its tests\nverb build the app a box runs\n\
        verb page a page around a view\n";

    /// A component of nothing but a custom section of its own.
    fn component() -> Vec<u8> {
        let mut out = COMPONENT.to_vec();
        out.extend([0, 6, 4, b'n', b'a', b'm', b'e', 9]);
        out
    }

    fn file(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = component();
        out.extend(description(&Devenv::parse(TEXT).unwrap()).unwrap());
        for (name, bytes) in files {
            out.extend(file_head(name, bytes.len() as u64).unwrap());
            out.extend_from_slice(bytes);
        }
        out
    }

    fn layout(file: &[u8]) -> Result<Layout, Refused> {
        read(file.len() as u64, &mut |at, n| {
            let from = file.get(usize::try_from(at).unwrap()..).unwrap_or(&[]);
            Ok(from.get(..n as usize).unwrap_or(from).to_vec())
        })
    }

    #[test]
    fn what_it_says_is_read() {
        let read = Devenv::parse(TEXT).unwrap();
        assert_eq!((read.name.as_str(), read.port), ("js", 8080));
        assert_eq!(read.path, "/tools/js");
        assert_eq!(read.mark, "app.json");
        assert_eq!(read.verbs[3].0, "page");
        assert_eq!(read.text(), TEXT);
        let bare = TEXT.replace("8080 /tools/js", "8080");
        assert_eq!(Devenv::parse(&bare).unwrap().path, "");
        // One that only checks and tests: it makes no app.
        let none = TEXT.replace("verb build the app a box runs\n", "");
        assert_eq!(Devenv::parse(&none).unwrap().verbs.len(), 3);
    }

    #[test]
    fn a_text_out_of_form_is_refused() {
        for (from, to) in [
            ("bramble-devenv 1", "bramble-devenv 2"),
            ("name js", "name JS"),
            ("name js", "name ../x"),
            ("name js\n", ""),
            ("about Apps", "about  Apps"),
            ("at 8080 ", "at 0 "),
            ("at 8080 ", "at +8080 "),
            ("/tools/js", "/tools/js/"),
            ("/tools/js", "/to ols"),
            ("/tools/js", ""),
            ("mark app.json", "mark a/b"),
            (VERBS, ""),
            ("verb page a page", "verb test a page"),
            ("verb page a page around a view", "verb page"),
            ("guide app how an app is written\n", ""),
            ("written\n", "written"),
            ("written\n", "written\r\n"),
            ("written\n", "written\n\n"),
            ("version 0.0.23\n", "version 0.0.23\nversion 1\n"),
        ] {
            assert!(TEXT.contains(from), "{from}");
            let text = TEXT.replacen(from, to, 1);
            assert!(Devenv::parse(&text).is_err(), "{text}");
        }
    }

    #[test]
    fn the_parts_of_a_file_are_where_it_says() {
        let image: Vec<u8> = (0..70_000u32).map(|i| i as u8).collect();
        let whole = file(&[
            ("settings", b"a b\n".to_vec()),
            ("rootfs.tar", image.clone()),
        ]);
        let layout = layout(&whole).unwrap();
        assert_eq!(layout.says.name, "js");
        assert_eq!(whole[..layout.component as usize], component());
        let held: Vec<_> = (layout.files.iter())
            .map(|(name, at, n)| (name.as_str(), &whole[*at as usize..(at + n) as usize]))
            .collect();
        assert_eq!(held, [("settings", &b"a b\n"[..]), ("rootfs.tar", &image)]);
    }

    #[test]
    fn another_file_is_refused_in_words() {
        assert_eq!(layout(b"\0asm\x01\0\0\0"), Err(Refused::NotAComponent));
        assert_eq!(layout(b""), Err(Refused::NotAComponent));
        assert_eq!(
            layout(&component()),
            Err(Refused::SaysNothing("development environment"))
        );
        let twice = [
            file(&[]),
            description(&Devenv::parse(TEXT).unwrap()).unwrap(),
        ];
        assert!(matches!(layout(&twice.concat()), Err(Refused::Sections(_))));
        let after = [file(&[]), component()[8..].to_vec()].concat();
        assert!(matches!(layout(&after), Err(Refused::Sections(_))));
        let same = file(&[("a", vec![1]), ("a", vec![2])]);
        assert!(matches!(layout(&same), Err(Refused::Sections(_))));
        assert!(file_head("a", u64::from(u32::MAX)).is_err());
        assert!(file_head("../a", 1).is_err());
    }

    #[test]
    fn a_workbench_is_read_and_so_is_a_component_alone_with_its_pieces() {
        let text = "bramble-workbench 1\nname bench\nabout A shell\nversion 7\n";
        let bench = Workbench::parse(text).unwrap();
        assert_eq!(bench.text(), text);
        for (from, to) in [
            ("bench 1\nname", "devenv 1\nname"),
            ("name bench", "name Bench"),
            ("version 7\n", "version 7"),
            ("version 7\n", "version 7\nat 80\n"),
        ] {
            assert!(
                Workbench::parse(&text.replacen(from, to, 1)).is_err(),
                "{to}"
            );
        }
        let name = |digit: &str| format!("code-{}", digit.repeat(64));
        let piece = |digit: &str, bytes: &[u8]| {
            let head = piece_head(&name(digit), bytes.len() as u64).unwrap();
            [head, bytes.to_vec()].concat()
        };
        fn of<S: Says>(file: &[u8]) -> Result<Layout<S>, Refused> {
            read(file.len() as u64, &mut |at, n| {
                let from = file.get(usize::try_from(at).unwrap()..).unwrap_or(&[]);
                Ok(from.get(..n as usize).unwrap_or(from).to_vec())
            })
        }

        // Its pieces before its files, among them or after: what is compiled whole is what is before all.
        let said = workbench_description(&bench).unwrap();
        let settings = [file_head("settings", 3).unwrap(), b"a b".to_vec()].concat();
        let (one, two) = (piece("1", b"one"), piece("a", b"other"));
        for parts in [
            [&said[..], &one, &settings, &two],
            [&one, &two, &said, &settings],
            [&said, &settings, &one, &two],
        ] {
            let whole = [component(), parts.concat()].concat();
            let layout = of::<Workbench>(&whole).unwrap();
            assert_eq!(layout.says, bench);
            assert_eq!(whole[..layout.component as usize], component());
            let part = |(_, at, n): &(String, u64, u64)| &whole[*at as usize..(at + n) as usize];
            assert_eq!(part(&layout.files[0]), b"a b");
            assert_eq!(layout.pieces[0].0, name("1"));
            assert_eq!(part(&layout.pieces[0]), b"one");
            assert_eq!(part(&layout.pieces[1]), b"other");
            assert_eq!(
                of::<Devenv>(&whole).unwrap_err(),
                Refused::SaysNothing("development environment")
            );
        }
        let alone = [component(), one.clone(), two].concat();
        let layout = of::<()>(&alone).unwrap();
        assert_eq!(
            (layout.component, layout.pieces.len()),
            (component().len() as u64, 2)
        );
        assert_eq!(
            of::<()>(&component()).unwrap().component,
            component().len() as u64
        );
        assert_eq!(
            of::<Workbench>(&alone),
            Err(Refused::SaysNothing("workbench"))
        );
        assert!(of::<()>(&[component(), one.clone(), one].concat()).is_err());
        assert!(piece_head("code-1", 1).is_err());
        // Another section of such a name is the component's own.
        assert!(!piece_name(&format!("code-{}", "G".repeat(64))) && !piece_name("code-"));
    }

    proptest! {
        /// Whatever the bytes are, they are read or refused, and no part of what is read is past the end.
        #[test]
        fn a_damaged_file_never_panics(at in 0usize..400, bit in 0u8..8, cut in 0usize..400) {
            let whole = file(&[("settings", vec![7; 20]), ("rootfs.tar", vec![9; 30])]);
            let mut bad = whole.clone();
            let at = at % bad.len();
            bad[at] ^= 1 << bit;
            bad.truncate(whole.len() - cut % whole.len());
            if let Ok(layout) = layout(&bad) {
                for (_, from, held) in layout.files {
                    prop_assert!(from + held <= bad.len() as u64);
                }
            }
        }
    }
}
