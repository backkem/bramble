//! [`fill`](crate::fill) for who does not hold the template: it reads the template's headers and says what
//! the app is made of, pieces of the template and bytes between them, to be sent one after another.

use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::ops::Range;

use crate::form::{COMPONENT, CORE_MODULE, INNER, Reader, put_number, put_section};
use crate::place::{is_place, module};
use crate::source::{Source, named};

/// A piece of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// These bytes of the template.
    Kept(Range<u64>),
    /// These bytes.
    New(Vec<u8>),
}

impl Piece {
    /// How many bytes it is.
    pub fn length(&self) -> u64 {
        match self {
            Piece::Kept(range) => range.end - range.start,
            Piece::New(bytes) => bytes.len() as u64,
        }
    }
}

/// The largest module looked at for being the place: an empty place is far less.
const SMALL: u64 = 1024;

/// The way from the outside to the place: for each component around it, where the length of its section is written,
/// and how much it says; and the place's own section last.
type Way = Vec<(Range<u64>, u64)>;

fn way(
    read: &mut dyn FnMut(Range<u64>) -> Option<Vec<u8>>,
    content: Range<u64>,
    place: &str,
    found: &mut Vec<Way>,
    around: &mut Way,
) -> Option<()> {
    let mut at = content.start;
    if read(at..at + 8)? != COMPONENT {
        return None;
    }
    at += 8;
    while at < content.end {
        let head = read(at..content.end.min(at + 6))?;
        let mut left = Reader(&head);
        let id = left.byte()?;
        let size = u64::from(left.number()?);
        let from = at + (head.len() - left.0.len()) as u64;
        let to = from.checked_add(size).filter(|to| *to <= content.end)?;
        around.push((at + 1..from, size));
        match id {
            CORE_MODULE if size <= SMALL && is_place(&read(from..to)?, place) => {
                found.push(around.clone());
            }
            INNER => way(read, from..to, place, found, around)?,
            _ => {}
        }
        around.pop();
        at = to;
    }
    Some(())
}

/// The app of a template of `length` bytes, which `read` gives by ranges, with `bytes` in its one place called `place`,
/// and the project's name and source after it, as [`with_source`](crate::with_source) writes them. The template has neither yet.
///
/// # Errors
/// In words, if the template is no component with one such place, or the source is none an app may carry.
pub fn pieces(
    length: u64,
    read: &mut dyn FnMut(Range<u64>) -> Option<Vec<u8>>,
    place: &str,
    bytes: &[u8],
    name: &str,
    source: Option<&Source>,
) -> Result<Vec<Piece>, String> {
    let mut found = Vec::new();
    let read = way(read, 0..length, place, &mut found, &mut Vec::new());
    let (Some(()), [way]) = (read, &found[..]) else {
        return Err(format!("the template has not one place {place:?}"));
    };
    let filled = module(place, bytes).ok_or("this is more than an app holds")?;
    // From the inside out, each length as it is now.
    let (mut lengths, mut now) = (Vec::new(), filled.len() as u64);
    let (mut was, mut wrote) = (0, 0);
    for (at, size) in way.iter().rev() {
        if !lengths.is_empty() {
            now += size - was + wrote;
        }
        let mut number = Vec::new();
        put_number(
            &mut number,
            usize::try_from(now).map_err(|e| e.to_string())?,
        );
        // What of the component around it this section was, and is, but for its content.
        (was, wrote) = (size + (at.end - at.start), number.len() as u64);
        lengths.push(number);
    }
    lengths.reverse();
    let (mut out, mut next) = (Vec::new(), 0);
    for ((at, _), number) in way.iter().zip(lengths) {
        out.extend([Piece::Kept(next..at.start), Piece::New(number)]);
        next = at.end;
    }
    let old = way.last().map_or(0, |(_, size)| *size);
    out.extend([Piece::New(filled), Piece::Kept(next + old..length)]);
    let mut after = Vec::new();
    for content in named(name, source)? {
        put_section(&mut after, 0, &content);
    }
    out.push(Piece::New(after));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::borrow::ToOwned as _;
    use alloc::vec;

    use crate::form::sections;
    use crate::{Files, fill, with_source};

    /// A template with a place at each of two depths, and what is around them.
    fn template(deep: bool) -> Vec<u8> {
        let mut inner = COMPONENT.to_vec();
        put_section(&mut inner, 0, b"\x01aabc");
        put_section(&mut inner, CORE_MODULE, &module("site", b"").unwrap());
        put_section(&mut inner, CORE_MODULE, &module("other", b"").unwrap());
        if deep {
            let mut around = COMPONENT.to_vec();
            put_section(&mut around, 0, &[b"\x01b".to_vec(), vec![7; 300]].concat());
            put_section(&mut around, INNER, &inner);
            inner = around;
        }
        let mut out = COMPONENT.to_vec();
        put_section(&mut out, 0, b"\x01c");
        put_section(&mut out, INNER, &inner);
        put_section(&mut out, 0, &[b"\x01d".to_vec(), vec![9; 200]].concat());
        out
    }

    #[test]
    fn the_pieces_are_the_app_that_the_whole_template_gives() {
        for deep in [false, true] {
            let template = template(deep);
            let source = Source {
                made: "a maker".to_owned(),
                files: Files::from([("server.js".to_owned(), b"x".to_vec())]),
            };
            for size in [0, 1, 40, 150, 20_000, 3_000_000] {
                let bytes = vec![b'x'; size];
                let mut read = |r: Range<u64>| {
                    let (from, to) = (r.start as usize, r.end as usize);
                    template.get(from..to).map(<[u8]>::to_vec)
                };
                let length = template.len() as u64;
                let made = pieces(length, &mut read, "site", &bytes, "notes", Some(&source));
                let whole: Vec<u8> = (made.unwrap().into_iter())
                    .flat_map(|p| match p {
                        Piece::Kept(r) => template[r.start as usize..r.end as usize].to_vec(),
                        Piece::New(b) => b,
                    })
                    .collect();
                let expected = fill(&template, "site", &bytes).unwrap();
                let expected = with_source(&expected, "notes", Some(&source)).unwrap();
                assert!(whole == expected, "{deep} {size}");
                assert!(sections(&whole, &COMPONENT).is_some());
            }
        }
    }

    #[test]
    fn a_template_without_the_place_or_cut_short_is_refused() {
        let all = template(true);
        let made = |all: &[u8], place| {
            let mut read = |r: Range<u64>| {
                all.get(r.start as usize..r.end as usize)
                    .map(<[u8]>::to_vec)
            };
            pieces(all.len() as u64, &mut read, place, b"", "a", None)
        };
        assert!(made(&all, "site").is_ok() && made(&all, "none").is_err());
        // Cut where no section ends.
        for n in 0..all.len() - 1 {
            if sections(&all[..n], &COMPONENT).is_none() {
                assert!(made(&all[..n], "site").is_err(), "{n}");
            }
        }
    }
}
