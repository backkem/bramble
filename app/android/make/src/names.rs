//! The names of functions, taken out of what the phone gets: a tenth of the machine code's files, and no code.

use std::ops::Range;

/// The component without the custom sections that hold names, at any depth; none if it is not one.
pub fn without(component: &[u8]) -> Option<Vec<u8>> {
    let mut out = component.get(..8)?.to_vec();
    out.starts_with(b"\0asm").then_some(())?;
    // A component's sections that hold a module or a component are 1 and 4; a module's own are others.
    let holds = component[6] == 1;
    let mut at = 8;
    while at < component.len() {
        let id = component[at];
        let (size, from) = number(component, at + 1)?;
        let inside = component.get(from..from.checked_add(size)?)?;
        at = from + size;
        if id == 0 {
            let (long, name) = number(inside, 0)?;
            let name = inside.get(name..name.checked_add(long)?)?;
            if matches!(name, b"name" | b"component-name") {
                continue;
            }
        }
        let whole = if holds && matches!(id, 1 | 4) {
            without(inside)?
        } else {
            inside.to_vec()
        };
        out.push(id);
        let mut size = u32::try_from(whole.len()).ok()?;
        while size >= 0x80 {
            out.push((size & 0x7F) as u8 | 0x80);
            size >>= 7;
        }
        out.push(size as u8);
        out.extend(whole);
    }
    Some(out)
}

/// A LEB128 number of 32 bits at `at`, and where what follows it begins.
fn number(bytes: &[u8], at: usize) -> Option<(usize, usize)> {
    let mut value = 0;
    for (index, byte) in bytes.get(at..)?.iter().take(5).enumerate() {
        value |= usize::from(byte & 0x7F) << (7 * index);
        if byte & 0x80 == 0 {
            return Some((value, at + index + 1));
        }
    }
    None
}

/// Empties an ELF file's list of symbols, which a debugger reads and Wasmtime does not: its sections stay, of
/// the size they had, with nothing in them, so that no other moves.
pub fn unlisted(elf: &mut [u8]) -> Option<()> {
    let word = |at: usize, long: usize| -> Option<usize> {
        let bytes = elf.get(at..at.checked_add(long)?)?;
        let value = (bytes.iter().rev()).fold(0u64, |value, byte| value << 8 | u64::from(*byte));
        usize::try_from(value).ok()
    };
    elf.starts_with(b"\x7FELF\x02\x01").then_some(())?;
    let (table, each, count) = (word(0x28, 8)?, word(0x3A, 2)?, word(0x3C, 2)?);
    let of = |section: usize| table + section * each;
    let mut empty: Vec<Range<usize>> = Vec::new();
    for section in (0..count).map(of) {
        // `SHT_SYMTAB`, and the strings it names by its link, unless the sections' own names are in them.
        if word(section + 4, 4)? != 2 {
            continue;
        }
        let strings = word(section + 40, 4)?;
        let mut both = vec![section];
        if strings != word(0x3E, 2)? {
            both.push(of(strings));
        }
        for section in both {
            let from = word(section + 24, 8)?;
            empty.push(from..from.checked_add(word(section + 32, 8)?)?);
        }
    }
    for range in empty {
        elf.get_mut(range)?.fill(0);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A section, by its number.
    fn section(id: u8, inside: &[u8]) -> Vec<u8> {
        let mut section = vec![id, u8::try_from(inside.len()).unwrap()];
        section.extend(inside);
        section
    }

    #[test]
    fn names_go_and_nothing_else() {
        let names = section(0, b"\x04name\x01\x02");
        let other = section(0, b"\x05other\x01");
        let module = |more: &[u8]| [b"\0asm\x01\0\0\0", &other[..], more].concat();
        let component = |module: &[u8], more: &[u8]| {
            [b"\0asm\x0D\0\x01\0", &section(1, module)[..], more].concat()
        };
        let named = component(&module(&names), &section(0, b"\x0Ecomponent-name\0"));
        let nameless = component(&module(&[]), &[]);
        assert_eq!(without(&named), Some(nameless.clone()));
        assert_eq!(without(&nameless), Some(nameless.clone()));
        assert_eq!(without(&named[..named.len() - 3]), None);
        assert_eq!(without(b"\x7FELF"), None);
    }
}
