//! What an app carries of its making (decision 0111): the name of its project, and the project's text in a custom
//! section of the whole component, which no host reads to run it. Both are whatever the file's maker wrote there.
//!
//! The section is a line of who made it, and the files as [`folder`] writes them. One text has one form, and a
//! reader refuses any other; the names come from outside, so only a plain path below the folder passes.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::form::{COMPONENT, Reader, put_number, put_section, sections};
use crate::{Files, folder, held};

/// The custom section the text is in.
pub(crate) const SOURCE: &str = "bramble-source";
/// The custom section a component's own name is in, as `wasm-tools metadata add --name` writes it.
const NAME: &str = "component-name";
/// As many files at most, and all of them together, as an environment takes; and the length of a path.
const MOST: (usize, usize, usize) = (1000, 16 * 1024 * 1024, 200);

/// What an app says it was made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The compiler's version and the hash of what goes around a project, one line.
    pub made: String,
    /// The text.
    pub files: Files,
}

/// Why these are no source an app may carry, in words.
fn fits(made: &str, files: &Files) -> Result<(), String> {
    let (count, size, length) = MOST;
    if made.is_empty() || made.len() > length || !made.bytes().all(|b| matches!(b, b' '..=b'~')) {
        return Err("who made it is no plain line".to_owned());
    }
    if files.is_empty() || files.len() > count {
        return Err(format!(
            "it is {} files; from 1 to {count} go in",
            files.len()
        ));
    }
    if files.values().map(Vec::len).sum::<usize>() > size {
        return Err(format!("it is more than {} MB", size >> 20));
    }
    for name in files.keys() {
        let plain = |part: &str| !part.is_empty() && !part.starts_with('.');
        if name.len() > length
            || name.contains(|c: char| c.is_control() || matches!(c, '\\' | ':'))
            || !name.split('/').all(plain)
        {
            return Err(format!("{name:?} is no plain path below a folder"));
        }
        if name
            .match_indices('/')
            .any(|(at, _)| files.contains_key(&name[..at]))
        {
            return Err(format!("{name:?} lies in what is a file"));
        }
    }
    Ok(())
}

/// The component with its project's name in it, and its source or none, in place of what it had of either.
pub fn with_source(
    component: &[u8],
    name: &str,
    source: Option<&Source>,
) -> Result<Vec<u8>, String> {
    let mut out = COMPONENT.to_vec();
    for (id, content) in sections(component, &COMPONENT).ok_or("this is no component")? {
        if id != 0 || !matches!(Reader(content).name(), Some(NAME | SOURCE)) {
            put_section(&mut out, id, content);
        }
    }
    for content in named(name, source)? {
        put_section(&mut out, 0, &content);
    }
    Ok(out)
}

/// The custom sections that say it: the project's name, and its source if there is one.
pub(crate) fn named(name: &str, source: Option<&Source>) -> Result<Vec<Vec<u8>>, String> {
    let sized = |text: &str| {
        let mut out = Vec::new();
        put_number(&mut out, text.len());
        out.extend_from_slice(text.as_bytes());
        out
    };
    // Part 0 of the names is the component's own.
    let mut names = sized(NAME);
    put_section(&mut names, 0, &sized(name));
    let mut out = vec![names];
    if let Some(Source { made, files }) = source {
        fits(made, files)?;
        let text = folder(files).ok_or("a file's name has a line's end in it")?;
        out.push([&sized(SOURCE), made.as_bytes(), b"\n", &text].concat());
    }
    Ok(out)
}

/// What the component says it was made of, or the view in it does if it is the page around one; `None` if neither
/// says anything.
///
/// # Errors
/// What is there is not of the one form, or is more or other than a project's files may be.
pub fn source(component: &[u8]) -> Result<Option<Source>, String> {
    let text = |component| -> Result<Option<&[u8]>, String> {
        let mut found = None;
        for (id, content) in sections(component, &COMPONENT).ok_or("this is no component")? {
            let mut r = Reader(content);
            if id == 0 && r.name() == Some(SOURCE) && found.replace(r.0).is_some() {
                return Err("it holds two sources".to_owned());
            }
        }
        Ok(found)
    };
    let found = match (text(component)?, held(component, "view")) {
        (None, Some(view)) if !view.is_empty() => text(view)?,
        (found, _) => found,
    };
    let Some(found) = found else { return Ok(None) };
    let whole = || -> Option<Source> {
        let line = found.iter().position(|b| *b == b'\n')?;
        let (made, text) = (found.get(..line)?, found.get(line + 1..)?);
        let files = unfold(text)?;
        let made = core::str::from_utf8(made).ok()?.to_owned();
        Some(Source { made, files })
    };
    let source = whole().ok_or("the source in it is damaged")?;
    fits(&source.made, &source.files)?;
    Ok(Some(source))
}

/// What [`folder`] wrote; `None` for anything it would not have written.
fn unfold(data: &[u8]) -> Option<Files> {
    let end = data.windows(2).position(|w| w == b"\n\n")?;
    let all = data.get(end + 2..)?;
    let (mut files, mut next) = (Files::new(), 0_usize);
    for line in core::str::from_utf8(data.get(..end)?).ok()?.lines() {
        let mut words = line.splitn(4, ' ');
        // One after another: so what is taken is never more than what is there.
        let at: usize = words.next()?.parse().ok()?;
        let size: usize = words.next()?.parse().ok()?;
        let (_tag, name) = (words.next()?, words.next()?);
        if at != next {
            return None;
        }
        next = at.checked_add(size)?;
        files.insert(name.to_owned(), all.get(at..next)?.to_vec());
    }
    (folder(&files)? == data).then_some(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::fill;
    use crate::place::module;

    fn files(of: &[(&str, &str)]) -> Files {
        of.iter()
            .map(|(n, t)| ((*n).to_owned(), t.as_bytes().to_vec()))
            .collect()
    }

    fn made_of(of: &[(&str, &str)]) -> Source {
        Source {
            made: "javascript 1, runner sha256:00".to_owned(),
            files: files(of),
        }
    }

    const PROJECT: [(&str, &str); 3] = [
        ("main.js", "pub fn answer() {}\n\n"),
        ("package.js", "Package { name: \"notes\" }"),
        ("tests/empty.js", ""),
    ];

    /// A component with a section of its own, and a place for a view if there is one.
    fn component(view: bool) -> Vec<u8> {
        let mut out = COMPONENT.to_vec();
        put_section(&mut out, 0, b"\x01x");
        if view {
            put_section(&mut out, 1, &module("view", b"").unwrap());
        }
        out
    }

    #[test]
    fn the_text_comes_back_and_the_same_text_is_the_same_bytes() {
        let source_of = made_of(&PROJECT);
        let one = with_source(&component(false), "notes", Some(&source_of)).unwrap();
        assert_eq!(source(&one).unwrap(), Some(source_of.clone()));
        assert!(one.starts_with(&component(false)));
        // Again, over what was there: nothing is there twice.
        assert_eq!(with_source(&one, "notes", Some(&source_of)).unwrap(), one);
        let bare = with_source(&one, "notes", None).unwrap();
        assert_eq!(source(&bare), Ok(None));
        assert_eq!(with_source(&component(false), "notes", None).unwrap(), bare);
        assert!(bare.ends_with(b"\x00\x17\x0ecomponent-name\x00\x06\x05notes"));
        // In the page around a view it is the view's.
        let app = fill(&component(true), "view", &one).unwrap();
        assert_eq!(source(&app).unwrap(), Some(source_of));
        assert_eq!(source(&component(true)), Ok(None));
    }

    /// A component whose section is exactly this, whoever wrote it.
    fn forged(made: &str, text: &[u8]) -> Vec<u8> {
        let mut out = COMPONENT.to_vec();
        let section = [b"\x0ebramble-source", made.as_bytes(), b"\n", text].concat();
        put_section(&mut out, 0, &section);
        out
    }

    #[test]
    fn a_name_that_leads_elsewhere_is_refused_and_so_is_too_much() {
        for name in [
            "/etc/passwd",
            "../up",
            "a/../../up",
            "a//b",
            "a/",
            "",
            ".",
            ".bashrc",
            "a/.git/hooks/x",
            "a\\b",
            "c:x",
            "bell\u{7}",
            "\u{9b}31m",
        ] {
            let text = folder(&files(&[(name, "x")])).unwrap();
            assert!(source(&forged("me", &text)).is_err(), "{name:?}");
        }
        let long = "a".repeat(201);
        let many: Files = (0..1001).map(|n| (format!("{n}"), Vec::new())).collect();
        let large = Files::from([("a".to_owned(), vec![0; (16 << 20) + 1])]);
        for all in [
            files(&[(&long, "")]),
            files(&[("a", ""), ("a/b", "")]),
            many,
            large,
            Files::new(),
        ] {
            let text = folder(&all).unwrap();
            assert!(source(&forged("me", &text)).is_err());
            let made = "me".to_owned();
            assert!(
                with_source(&component(false), "x", Some(&Source { made, files: all })).is_err()
            );
        }
        let text = folder(&files(&PROJECT)).unwrap();
        assert!(source(&forged("me", &text)).unwrap().is_some());
        assert!(source(&forged("\u{1b}[2J", &text)).is_err());
        let two = [forged("me", &text), forged("me", &text)[8..].to_vec()].concat();
        assert!(source(&two).is_err());
    }

    #[test]
    fn no_bytes_make_it_panic_and_none_are_a_second_form() {
        let source_of = made_of(&PROJECT);
        let whole = with_source(&component(false), "notes", Some(&source_of)).unwrap();
        for at in 0..whole.len() {
            drop(source(&whole[..at]));
            for b in [0, 0x0a, 0x20, 0x30, 0x39, 0x7f, 0x80, 0xff] {
                let mut bad = whole.clone();
                bad[at] = b;
                if let Ok(Some(read)) = source(&bad) {
                    // Whatever is read is what would be written.
                    let again = with_source(&component(false), "notes", Some(&read)).unwrap();
                    assert_eq!(source(&again), Ok(Some(read)));
                    assert_eq!(again.len(), bad.len());
                }
            }
        }
    }
}
