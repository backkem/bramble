//! The place for data in a component: a core module that is only bytes, found by a custom section of its own.

use alloc::vec;
use alloc::vec::Vec;

use crate::form::{
    COMPONENT, CORE_MODULE, INNER, MODULE, Reader, put_number, put_section, sections,
};

/// The custom section by which a place is found in a component; after its name stands the name of the place.
/// It stays when the place is filled, so whoever has the app finds what it holds without running it: [`held`].
const PLACE: &str = "plain-data";
/// Where the bytes are in the module's memory; what is before them is for whoever reads them (`place.wat`).
const AT: u32 = 16;

/// The template with `bytes` in its place called `place`; `None` if it has not exactly one.
pub fn fill(template: &[u8], place: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    let (filled, found) = put(template, place, &module(place, bytes)?)?;
    (found == 1).then_some(filled)
}

fn put(component: &[u8], place: &str, module: &[u8]) -> Option<(Vec<u8>, usize)> {
    let (mut out, mut found) = (COMPONENT.to_vec(), 0);
    for (id, content) in sections(component, &COMPONENT)? {
        match id {
            CORE_MODULE if is_place(content, place) => {
                found += 1;
                put_section(&mut out, id, module);
            }
            INNER => {
                let (inner, n) = put(content, place, module)?;
                found += n;
                put_section(&mut out, id, &inner);
            }
            _ => put_section(&mut out, id, content),
        }
    }
    Some((out, found))
}

/// The bytes in the place called `place`, read without running anything, none of them if nothing was put there; `None` if
/// there is no such place.
pub fn held<'a>(component: &'a [u8], place: &str) -> Option<&'a [u8]> {
    let module = find(component, place)?;
    let mut all = sections(module, &MODULE)?.into_iter();
    let Some((_, data)) = all.find(|(id, _)| *id == 11) else {
        // As `place.wat` has it.
        return Some(&[]);
    };
    let mut r = Reader(data);
    (r.take(5)? == [1, 0, 0x41, AT as u8, 0x0b]).then(|| r.sized())?
}

/// The first such place in a component, or in one inside it.
fn find<'a>(component: &'a [u8], place: &str) -> Option<&'a [u8]> {
    sections(component, &COMPONENT)?
        .into_iter()
        .find_map(|(id, content)| match id {
            CORE_MODULE => is_place(content, place).then_some(content),
            INNER => find(content, place),
            _ => None,
        })
}

pub(crate) fn is_place(module: &[u8], place: &str) -> bool {
    sections(module, &MODULE).is_some_and(|all| {
        all.iter().any(|(id, content)| {
            let mut r = Reader(content);
            *id == 0 && r.name() == Some(PLACE) && r.0 == place.as_bytes()
        })
    })
}

/// A module that is only `bytes`: a memory with them at [`AT`], and a function that says how many they are.
pub(crate) fn module(place: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    let size = u32::try_from(bytes.len()).ok()?;
    let pages = size.checked_add(AT)?.div_ceil(65536);
    let name = |out: &mut Vec<u8>, n: &str| {
        put_number(out, n.len());
        out.extend_from_slice(n.as_bytes());
    };
    let mut out = MODULE.to_vec();
    let mut mark = Vec::new();
    name(&mut mark, PLACE);
    mark.extend_from_slice(place.as_bytes());
    put_section(&mut out, 0, &mark);
    // One type, `() -> i32`, and one function of it.
    put_section(&mut out, 1, &[1, 0x60, 0, 1, 0x7f]);
    put_section(&mut out, 3, &[1, 0]);
    let mut memory = vec![1, 0];
    put_number(&mut memory, usize::try_from(pages).ok()?);
    put_section(&mut out, 5, &memory);
    let mut exports = vec![2];
    name(&mut exports, "memory");
    exports.extend([2, 0]);
    name(&mut exports, "size");
    exports.extend([0, 0]);
    put_section(&mut out, 7, &exports);
    // `i32.const size`, a signed number of five bytes.
    let mut body = vec![0, 0x41];
    for shift in [0, 7, 14, 21] {
        body.push((size >> shift) as u8 & 0x7f | 0x80);
    }
    body.push(((size as i32) >> 28) as u8 & 0x7f);
    body.push(0x0b);
    let mut code = vec![1, body.len() as u8];
    code.extend(body);
    put_section(&mut out, 10, &code);
    let mut data = vec![1, 0, 0x41, AT as u8, 0x0b];
    put_number(&mut data, bytes.len());
    data.extend_from_slice(bytes);
    put_section(&mut out, 11, &data);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A template with two places, one of them in a component inside.
    fn places() -> Vec<u8> {
        let mut inner = COMPONENT.to_vec();
        put_section(&mut inner, CORE_MODULE, &module("view", b"").unwrap());
        let mut out = COMPONENT.to_vec();
        put_section(&mut out, CORE_MODULE, &module("site", b"").unwrap());
        put_section(&mut out, INNER, &inner);
        out
    }

    #[test]
    fn what_is_put_in_a_place_is_found_there() {
        let page = fill(&places(), "site", b"the page").unwrap();
        for size in [0, 1, 127, 128, 65_520, 65_521, 200_000] {
            let view: Vec<u8> = (0..size).map(|i| i as u8).collect();
            let app = fill(&page, "view", &view).unwrap();
            assert_eq!(held(&app, "view"), Some(&view[..]));
            assert_eq!(held(&app, "site"), Some(&b"the page"[..]));
            // Another in its place leaves nothing of the first.
            assert_eq!(fill(&app, "view", b"").unwrap(), page);
        }
        assert_eq!(fill(&page, "none", b""), None);
        assert_eq!(held(&page, "none"), None);
        // A place nothing was ever put in has no data section.
        let mut empty = MODULE.to_vec();
        put_section(&mut empty, 0, b"\x0aplain-dataview");
        let mut all = COMPONENT.to_vec();
        put_section(&mut all, CORE_MODULE, &empty);
        assert_eq!(held(&all, "view"), Some(&[][..]));
        assert_eq!(
            held(&fill(&all, "view", b"x").unwrap(), "view"),
            Some(&b"x"[..])
        );
    }

    #[test]
    fn no_bytes_make_it_panic() {
        let whole = fill(&places(), "view", b"a view").unwrap();
        for at in 0..whole.len() {
            drop((held(&whole[..at], "view"), fill(&whole[..at], "view", b"")));
            for b in [0, 0x7f, 0x80, 0xff] {
                let mut bad = whole.clone();
                bad[at] = b;
                drop((held(&bad, "view"), fill(&bad, "view", b"")));
            }
        }
    }
}
