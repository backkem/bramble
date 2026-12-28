//! A list of the code pages that ran the most in an image, without a byte of them: which file, which page of it, and at
//! which offsets its blocks begin.
//!
//! A profile holds the pages themselves, and so a part of every program that ran. Whoever may not give a program on may
//! not give its profile on either. A list may go out: whoever makes the image has the program, and finds the pages there.
//!
//! ```text
//! cargo run --release -p xtask -- pages <list> <image.tar> --profile <file>... [--most <pages>]
//! cargo run --release -p xtask -- workbench <file.wasm> --pages <list> --image <image.tar> [--per-module <pages>]
//! ```
//!
//! The list is text. Its first line is `bramble-pages 1`; a line that begins with `#` says nothing. `file <path>
//! <sha256>` names a file of the image, and each line after it is a page of that file, the one that ran the most first:
//! its number, and then the block entries, three digits each, counted in instructions from the page's start. All numbers
//! are hexadecimal. A file whose bytes are others than the list's is left out, and that is said.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::path::Path;

use wasmshim_aarch64_engine::profile::Profile;
use wasmshim_aarch64_translate::aot::{PageKey, page_key};
use wasmshim_image_pack::sha256_hex;
use wasmshim_linux::Blob;
use wasmshim_linux::vfs::tar::TarReader;

use crate::Result;
use crate::devenv::Tar;
use crate::workbench::{hottest, merged};

const VERSION: &str = "bramble-pages 1";
const PAGE: usize = 4096;

/// The command `pages`.
pub(crate) fn make(args: &[&str]) -> Result<()> {
    let usage = "usage: xtask pages <list> <image.tar> --profile <file>... [--most <pages>]";
    let [list, image, flags @ ..] = args else {
        return Err(usage.into());
    };
    let (mut profiles, mut most) = (Vec::new(), None);
    for pair in flags.chunks(2) {
        match pair {
            ["--profile", file] => profiles.push(file.into()),
            ["--most", n] => most = Some(n.parse()?),
            _ => return Err(usage.into()),
        }
    }
    let profile = merged(&profiles)?;
    let (text, found) = write(&profile, most, &mut open(Path::new(image))?)?;
    fs::write(list, &text)?;
    println!(
        "xtask pages: {list}: {found} pages of {}, {} bytes",
        profile.pages.len(),
        text.len()
    );
    Ok(())
}

/// What the list `list` shows of the image `image`, as a profile.
pub(crate) fn listed(list: &Path, image: &Path) -> Result<Profile> {
    let text = fs::read_to_string(list).map_err(|e| format!("{}: {e}", list.display()))?;
    let (profile, others) =
        read(&text, &mut open(image)?).map_err(|e| format!("{}: {e}", list.display()))?;
    for other in others {
        println!(
            "xtask: {other} is not the one that {} is of: its code is interpreted, which is many times slower",
            list.display()
        );
    }
    Ok(profile)
}

fn open(image: &Path) -> Result<Tar<File>> {
    let file = File::open(image).map_err(|e| format!("{}: {e}", image.display()))?;
    let length = file.metadata()?.len();
    Ok(Tar { file, length })
}

/// The files of the image that `wanted` names, one after another.
fn files(
    image: &mut impl Blob,
    wanted: impl Fn(&str) -> bool,
    mut each: impl FnMut(&str, &[u8]) -> Result<()>,
) -> Result<()> {
    let mut members = Vec::new();
    let mut reader = TarReader::new(image);
    while let Some(member) = reader.next_entry()? {
        let path = String::from_utf8_lossy(&member.path).into_owned();
        if member.size > 0 && wanted(&path) {
            members.push((path, member.data_offset, member.size));
        }
    }
    for (path, at, size) in members {
        let mut bytes = vec![0; usize::try_from(size)?];
        (image.read_at(at, &mut bytes)).map_err(|e| format!("{path}: {e:?}"))?;
        each(&path, &bytes)?;
    }
    Ok(())
}

/// The page `n` of a file, as it stands in memory: after the file's end there are zeros.
fn page(file: &[u8], n: usize) -> Option<Vec<u8>> {
    let rest = file.get(n.checked_mul(PAGE)?..).filter(|r| !r.is_empty())?;
    let mut page = rest[..rest.len().min(PAGE)].to_vec();
    page.resize(PAGE, 0);
    Some(page)
}

/// The list of the pages of `profile` that a file of the image holds, at most `most` of them, and how many.
fn write(profile: &Profile, most: Option<usize>, image: &mut impl Blob) -> Result<(String, usize)> {
    // Where each page stands is asked before how many are wanted: what ran and is in no file is not counted.
    let mut places: BTreeMap<PageKey, (String, usize)> = BTreeMap::new();
    let mut sums = BTreeMap::new();
    files(
        image,
        |_| true,
        |path, bytes| {
            for n in 0..bytes.len().div_ceil(PAGE) {
                let key = page_key(&page(bytes, n).unwrap_or_default());
                if profile.pages.contains_key(&key) && !places.contains_key(&key) {
                    places.insert(key, (path.to_owned(), n));
                    sums.entry(path.to_owned())
                        .or_insert_with(|| sha256_hex(bytes));
                }
            }
            Ok(())
        },
    )?;
    let mut of: BTreeMap<&str, String> = BTreeMap::new();
    let mut found = 0;
    let pages = hottest(profile, None);
    let there = pages
        .into_iter()
        .filter_map(|page| Some((page, places.get(&page_key(&page.bytes))?)));
    for (page, (path, n)) in there.take(most.unwrap_or(usize::MAX)) {
        let lines = of.entry(path).or_default();
        write!(lines, "{n:x} ")?;
        for entry in &page.entries {
            write!(lines, "{:03x}", entry / 4)?;
        }
        lines.push('\n');
        found += 1;
    }
    let mut text = format!("{VERSION}\n");
    for (path, lines) in of {
        write!(text, "file {path} {}\n{lines}", sums[path])?;
    }
    Ok((text, found))
}

/// The pages of a list, from the image, and the files it is not of.
fn read(text: &str, image: &mut impl Blob) -> Result<(Profile, Vec<String>)> {
    type Page = (usize, Vec<u16>);
    let mut lines = text.lines().enumerate();
    if lines.next().map(|(_, line)| line) != Some(VERSION) {
        return Err(format!("its first line is not `{VERSION}`").into());
    }
    let mut of: BTreeMap<&str, (&str, Vec<Page>)> = BTreeMap::new();
    let mut last = None;
    for (n, line) in lines.filter(|(_, line)| !line.is_empty() && !line.starts_with('#')) {
        let bad = || format!("line {}: neither a file nor a page of one", n + 1);
        if let Some(file) = line.strip_prefix("file ") {
            let (path, sum) = file.rsplit_once(' ').ok_or_else(bad)?;
            of.insert(path, (sum, Vec::new()));
            last = Some(path);
            continue;
        }
        let (number, digits) = line.split_once(' ').ok_or_else(bad)?;
        let entries = digits.as_bytes().chunks(3).map(|entry| {
            let entry = u16::from_str_radix(std::str::from_utf8(entry).ok()?, 16).ok()?;
            (entry < 1024).then_some(entry * 4)
        });
        let entries = entries.collect::<Option<Vec<_>>>().ok_or_else(bad)?;
        let number = usize::from_str_radix(number, 16).map_err(|_| bad())?;
        let pages = last.and_then(|path| of.get_mut(path)).ok_or_else(bad)?;
        pages.1.push((number, entries));
    }
    let mut profile = Profile::default();
    let mut others: BTreeSet<String> = of.keys().map(|path| (*path).to_owned()).collect();
    files(
        image,
        |path| of.contains_key(path),
        |path, bytes| {
            let (sum, pages) = &of[path];
            if sha256_hex(bytes) != *sum {
                return Ok(());
            }
            others.remove(path);
            for (at, (n, entries)) in pages.iter().enumerate() {
                let page = page(bytes, *n).ok_or_else(|| format!("{path} has no page {n:x}"))?;
                for entry in entries {
                    profile.record(&page, *entry);
                }
                // The order of the list is all that it says of how much each ran.
                let heat = (pages.len() - at) as u64;
                profile.heat.insert(page_key(&page), heat);
            }
            Ok(())
        },
    )?;
    Ok((profile, others.into_iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use wasmshim_image_pack::tar::{Member, TarWriter};

    fn image(files: &[(&str, &[u8])]) -> Tar<Cursor<Vec<u8>>> {
        let mut tar = TarWriter::new();
        for (path, data) in files {
            let data = data.to_vec();
            tar.add(path, &Member::File { mode: 0o755, data }).unwrap();
        }
        let tar = tar.finish();
        let length = tar.len() as u64;
        let file = Cursor::new(tar);
        Tar { file, length }
    }

    /// Three pages and a bit, each of another byte.
    fn program() -> Vec<u8> {
        let mut all: Vec<u8> = (1..=3).flat_map(|b| [b; PAGE]).collect();
        all.extend([4; 100]);
        all
    }

    fn profile() -> Profile {
        let mut profile = Profile::default();
        let mut end = vec![4; 100];
        end.resize(PAGE, 0);
        for (bytes, entries, heat) in [
            (vec![2; PAGE], &[0, 0x18, 0xffc][..], 7),
            (end, &[4], 90),
            // In no file: what a program wrote for itself.
            (vec![9; PAGE], &[0], 1000),
            (vec![1; PAGE], &[8], 3),
        ] {
            for entry in entries {
                profile.record(&bytes, *entry);
            }
            profile.heat.insert(page_key(&bytes), heat);
        }
        profile
    }

    #[test]
    fn a_list_and_the_image_give_the_pages_back() {
        let mut image = image(&[("bin/other", b"small"), ("bin/program", &program())]);
        let (text, found) = write(&profile(), None, &mut image).unwrap();
        let sum = sha256_hex(&program());
        assert_eq!(
            text,
            format!("bramble-pages 1\nfile bin/program {sum}\n3 001\n1 0000063ff\n0 002\n")
        );
        let (read, others) = read(&text, &mut image).unwrap();
        let mut want = profile();
        let own = page_key(&[9; PAGE]);
        want.pages.remove(&own);
        want.heat.remove(&own);
        assert!(others.is_empty());
        assert_eq!((read.pages.len(), found), (3, 3));
        assert_eq!(read.pages, want.pages);
        let order =
            |p: &Profile| -> Vec<u8> { hottest(p, None).iter().map(|p| p.bytes[0]).collect() };
        assert_eq!(order(&read), order(&want));
        let (text, found) = write(&profile(), Some(1), &mut image).unwrap();
        assert!(found == 1 && text.ends_with("\n3 001\n"));
    }

    #[test]
    fn another_release_of_the_program_is_said_and_left_out() {
        let (text, _) =
            write(&profile(), None, &mut image(&[("bin/program", &program())])).unwrap();
        let (read, others) = read(&text, &mut image(&[("bin/program", b"newer")])).unwrap();
        assert!(read.pages.is_empty());
        assert_eq!(others, ["bin/program"]);
    }

    #[test]
    fn what_is_no_list_is_refused() {
        let sum = sha256_hex(b"small");
        for text in [
            String::new(),
            "bramble-pages 2\n".into(),
            "bramble-pages 1\n0 000\n".into(),
            format!("bramble-pages 1\nfile bin/other {sum}\n0 400\n"),
            format!("bramble-pages 1\nfile bin/other {sum}\nx 000\n"),
            format!("bramble-pages 1\nfile bin/other {sum}\n1 000\n"),
        ] {
            assert!(
                read(&text, &mut image(&[("bin/other", b"small")])).is_err(),
                "{text}"
            );
        }
    }
}
