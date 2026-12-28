//! The time zone of the machine this runs on, which its box hands to the workbench (decision 0096),
//! so that the clock there is the one on the wall here.
//!
//! What the machine calls its zone (`Europe/Brussels`: the variable `TZ`, or where `/etc/localtime`
//! leads), and that zone's file from the machine's own table, which an image rarely has. A system
//! that keeps no such names (Windows) has `TZ` alone, and no table. An Android has neither variable nor link, and tells its
//! apps the name: whoever embeds this host in one says it ([`Settings::zone`](crate::Settings::zone)). Its table is one
//! file with all of them.

use std::fmt::Write as _;
use std::path::Path;

const TABLE: &str = "/usr/share/zoneinfo";
/// An Android's: the one that is brought up to date by itself, and the one it came with.
const PACKED: [&str; 2] = [
    "/apex/com.android.tzdata/etc/tz/tzdata",
    "/system/usr/share/zoneinfo/tzdata",
];
/// The largest file taken. The largest of the table is under 4 KiB.
const MOST: usize = 64 * 1024;

/// The zone as `app.bramble-workbench.zone` takes it: its name, and after a space its file in
/// hexadecimal, if the machine has it. `None` when neither who starts the box (`given`) nor the machine says.
pub(crate) fn of_this_machine(given: Option<&str>) -> Option<String> {
    let link = || std::fs::read_link("/etc/localtime").ok();
    let stated = given
        .map(str::to_owned)
        .or_else(|| std::env::var("TZ").ok());
    let stated = stated.filter(|z| !z.is_empty());
    let name = match &stated {
        Some(z) => named(z)?,
        None => named(link()?.to_str()?)?,
    };
    let file = std::fs::read(Path::new(TABLE).join(&name)).ok();
    let packed = || {
        let mut all = PACKED.iter().filter_map(|table| std::fs::read(table).ok());
        all.find_map(|table| packed(&table, &name).map(<[u8]>::to_vec))
    };
    let file = file.or_else(packed);
    Some(text(&name, file.as_deref()))
}

/// The zone's name in `said`: itself, or what follows `zoneinfo/`.
fn named(said: &str) -> Option<String> {
    let name = said
        .split_once("zoneinfo/")
        .map_or(said.trim_start_matches(':'), |(_, name)| name);
    let plain = |part: &str| {
        !part.is_empty()
            && (part.bytes()).all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
    };
    (name.len() <= 64 && name.split('/').all(plain)).then(|| name.to_owned())
}

/// The file of this zone in an Android's one file of them all: `tzdata` and its version in 12 bytes, where the index
/// begins, where the files do, and where that ends, each 4 bytes, the highest first; and in the index for each a name in 40
/// bytes, zeros after it, where its file is among the files, how long that is, and 4 bytes of nothing.
fn packed<'a>(table: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let number = |at: usize| {
        let bytes = table.get(at..at.checked_add(4)?)?;
        usize::try_from(u32::from_be_bytes(bytes.try_into().ok()?)).ok()
    };
    if !table.starts_with(b"tzdata") {
        return None;
    }
    let (index, files) = (number(12)?, number(16)?);
    let (entries, _) = table.get(index..files)?.as_chunks::<52>();
    let is = |entry: &[u8; 52]| entry.split(|b| *b == 0).next() == Some(name.as_bytes());
    let at = index + 52 * entries.iter().position(is)?;
    let from = files.checked_add(number(at + 40)?)?;
    table.get(from..from.checked_add(number(at + 44)?)?)
}

fn text(name: &str, file: Option<&[u8]>) -> String {
    let mut text = name.to_owned();
    if let Some(file) = file.filter(|f| f.starts_with(b"TZif") && f.len() <= MOST) {
        text.push(' ');
        for b in file {
            let _ = write!(text, "{b:02x}");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_is_named_by_a_variable_or_a_link() {
        for said in [
            "Europe/Brussels",
            ":Europe/Brussels",
            "/usr/share/zoneinfo/Europe/Brussels",
            "../usr/share/zoneinfo/Europe/Brussels",
        ] {
            assert_eq!(named(said).as_deref(), Some("Europe/Brussels"), "{said}");
        }
        assert_eq!(named("Etc/GMT+1").as_deref(), Some("Etc/GMT+1"));
        // A rule in place of a name, a path that leaves the table, and nothing.
        for said in [
            "CET-1CEST,M3.5.0,M10.5.0/3",
            "../../etc/passwd",
            "/etc/zone",
            "",
        ] {
            assert_eq!(named(said), None, "{said}");
        }
    }

    #[test]
    fn a_zone_is_found_in_the_file_of_them_all() {
        let mut table = b"tzdata2026b\0".to_vec();
        for number in [24u32, 24 + 2 * 52, 24 + 2 * 52 + 11] {
            table.extend(number.to_be_bytes());
        }
        for (name, from, long) in [("Etc/UTC", 0u32, 5u32), ("Europe/Brussels", 5, 6)] {
            let mut entry = name.as_bytes().to_vec();
            entry.resize(40, 0);
            table.extend(entry);
            table.extend(
                [from, long, 0]
                    .iter()
                    .flat_map(|number| number.to_be_bytes()),
            );
        }
        table.extend(b"TZif2TZif3x");
        assert_eq!(packed(&table, "Europe/Brussels"), Some(&b"TZif3x"[..]));
        assert_eq!(packed(&table, "Etc/UTC"), Some(&b"TZif2"[..]));
        assert_eq!(packed(&table, "Europe"), None);
        // Cut anywhere, it is refused or gives less, and nothing panics.
        for end in 0..table.len() {
            assert_eq!(packed(&table[..end], "Europe/Brussels"), None, "{end}");
        }
        assert_eq!(packed(b"something else", "Etc/UTC"), None);
    }

    #[test]
    fn who_starts_the_box_may_say_the_zone() {
        let said = of_this_machine(Some("Asia/Tokyo")).expect("a zone");
        assert_eq!(said.split(' ').next(), Some("Asia/Tokyo"));
        assert_eq!(of_this_machine(Some("../passwd")), None);
    }

    #[test]
    fn a_zone_comes_with_its_file_if_it_is_one() {
        assert_eq!(text("Etc/UTC", Some(b"TZif2")), "Etc/UTC 545a696632");
        assert_eq!(text("Etc/UTC", Some(b"something")), "Etc/UTC");
        assert_eq!(text("Etc/UTC", None), "Etc/UTC");
    }
}
