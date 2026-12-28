//! `cargo run --release -p xtask -- devenv <out.wasm> <component.wasm> <description> [<name>=<file>]...
//! [--pack <name>=<image.tar>]...`: a development environment's one file (decision 0117), or a workbench's
//! (decision 0119), as the description's first line says: the component of its device, what it says of itself, a
//! text as `bramble-devenv` has it, the pieces of its code the component's file carries, and the files it runs from. An
//! image given by `--pack` is packed (`bramble-packed`): each large file in the tar begins a piece of its own,
//! so that equal ones are kept once. It gets wasmshim's index in front if it has none: a mount reads that alone, where
//! the head of each file would have a piece unpacked for it.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use bramble_devenv::{Devenv, Layout, Refused, Says, Workbench};
use bramble_packed::{HEAD, PIECE, Packer};
use wasmshim_linux::vfs::{index, tar::TarReader};
use wasmshim_linux::{Blob, BlobError};

use crate::Result;

const USAGE: &str = "usage: xtask devenv <out.wasm> <component.wasm> <description> \
    [<name>=<file>]... [--pack <name>=<image.tar>]...";

/// A tar's block.
const BLOCK: usize = 512;

/// A file of the environment: its name in it, where it is here, and whether it is packed.
#[derive(Debug, PartialEq, Eq)]
struct Given {
    name: String,
    file: PathBuf,
    packed: bool,
}

fn given(args: &[&str]) -> Option<Vec<Given>> {
    let mut all = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let packed = *arg == "--pack";
        let (name, file) = if packed { args.next()? } else { arg }.split_once('=')?;
        all.push(Given {
            name: name.to_owned(),
            file: PathBuf::from(file),
            packed,
        });
    }
    Some(all)
}

/// The section of what the description says, and its name: a development environment's, or a workbench's.
fn said(text: &str) -> std::result::Result<(Vec<u8>, String), Refused> {
    if text.starts_with("bramble-workbench ") {
        let says = Workbench::parse(text)?;
        Ok((bramble_devenv::workbench_description(&says)?, says.name))
    } else {
        let says = Devenv::parse(text)?;
        Ok((bramble_devenv::description(&says)?, says.name))
    }
}

/// Makes the file.
pub(crate) fn make(args: &[&str]) -> Result<()> {
    let [out, component, description, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let files = given(rest).ok_or(USAGE)?;
    let text = fs::read_to_string(description).map_err(|e| format!("{description}: {e}"))?;
    let (says, name) = said(&text).map_err(|e| format!("{description}: {e}"))?;
    let out = Path::new(out);
    let mut to = BufWriter::new(File::create(out).map_err(|e| format!("{}: {e}", out.display()))?);
    let from = Path::new(component);
    let (mut given, layout) = layout::<()>(from).map_err(|e| format!("{component}: {e}"))?;
    let mut part = |at: u64, length: u64, to: &mut BufWriter<File>| -> Result<()> {
        given.seek(SeekFrom::Start(at))?;
        std::io::copy(&mut Read::by_ref(&mut given).take(length), to)?;
        Ok(())
    };
    part(0, layout.component, &mut to)?;
    to.write_all(&says)?;
    let mut bytes = 0;
    for (name, at, length) in &layout.pieces {
        to.write_all(&bramble_devenv::piece_head(name, *length)?)?;
        part(*at, *length, &mut to)?;
        bytes += length;
    }
    println!(
        "xtask devenv: {name}, the component {} bytes, {} pieces of its code {bytes}",
        layout.component,
        layout.pieces.len()
    );
    let work = out.with_extension("packing");
    for f in &files {
        let from = if f.packed {
            pack(&f.file, &work)?;
            &work
        } else {
            &f.file
        };
        let length = fs::metadata(from)
            .map_err(|e| format!("{}: {e}", from.display()))?
            .len();
        to.write_all(&bramble_devenv::file_head(&f.name, length)?)?;
        append(&mut to, from)?;
        let plain = fs::metadata(&f.file)?.len();
        println!("xtask devenv: {} {length} bytes of {plain}", f.name);
    }
    to.flush()?;
    if work.exists() {
        fs::remove_file(&work)?;
    }
    let made = if text.starts_with("bramble-workbench ") {
        layout_of::<Workbench>(out)?
    } else {
        layout_of::<Devenv>(out)?
    };
    let same = made.0.iter().eq(files.iter().map(|f| &f.name));
    if !same || made.1 != layout.pieces.len() {
        return Err("what was made does not hold its files and its pieces".into());
    }
    println!(
        "xtask devenv: {}, {} bytes",
        out.display(),
        fs::metadata(out)?.len()
    );
    Ok(())
}

/// The file `from`, and where its parts are, as its host reads them.
fn layout<S: Says>(from: &Path) -> Result<(File, Layout<S>)> {
    let mut file = File::open(from)?;
    let length = file.metadata()?.len();
    let layout = bramble_devenv::read(length, &mut |at, n| -> Result<Vec<u8>> {
        file.seek(SeekFrom::Start(at))?;
        let mut bytes = Vec::new();
        Read::by_ref(&mut file)
            .take(n.into())
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    })?;
    Ok((file, layout))
}

/// The names of the files in what was made, and how many pieces it has.
fn layout_of<S: Says>(out: &Path) -> Result<(Vec<String>, usize)> {
    let (_, layout) = layout::<S>(out)?;
    let names = layout.files.into_iter().map(|(name, ..)| name);
    Ok((names.collect(), layout.pieces.len()))
}

fn append(to: &mut impl Write, from: &Path) -> Result<u64> {
    let mut file = File::open(from).map_err(|e| format!("{}: {e}", from.display()))?;
    Ok(std::io::copy(&mut file, to)?)
}

/// The image `tar`, packed, as the file `out`.
fn pack(tar: &Path, out: &Path) -> Result<()> {
    let mut from = File::open(tar).map_err(|e| format!("{}: {e}", tar.display()))?;
    let length = from.metadata()?.len();
    let front = front(&mut Tar {
        file: &mut from,
        length,
    })
    .map_err(|e| format!("{}: {e}", tar.display()))?;
    from.seek(SeekFrom::Start(0))?;
    let mut to = BufWriter::new(File::create(out)?);
    to.write_all(&[0; HEAD])?;
    let head = pieces(&mut front.chain(BufReader::new(from)), &mut to)?;
    let mut to = to.into_inner().map_err(|e| e.into_error())?;
    to.seek(SeekFrom::Start(0))?;
    to.write_all(&head)?;
    Ok(())
}

/// A tar as wasmshim reads one.
pub(crate) struct Tar<F> {
    pub(crate) file: F,
    pub(crate) length: u64,
}

impl<F: Read + Seek> Blob for Tar<F> {
    fn len(&self) -> u64 {
        self.length
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BlobError> {
        let end = offset.checked_add(buf.len() as u64);
        if end.is_none_or(|end| end > self.length) {
            return Err(BlobError::OutOfRange);
        }
        let read = self.file.seek(SeekFrom::Start(offset));
        read.and_then(|_| self.file.read_exact(buf))
            .map_err(|_| BlobError::Host)
    }
}

/// The head of a member called `name` with `length` bytes: a file nobody writes, of nobody's.
fn member_head(name: &[u8], length: usize) -> [u8; BLOCK] {
    let mut head = [0; BLOCK];
    head[..name.len()].copy_from_slice(name);
    let mut put =
        |at: usize, text: &str| head[at..at + text.len()].copy_from_slice(text.as_bytes());
    put(100, "0000444");
    put(108, "0000000");
    put(116, "0000000");
    put(124, &format!("{length:011o}"));
    put(136, "00000000000");
    put(148, "        0");
    put(257, "ustar\x0000");
    let sum: u32 = head.iter().map(|b| u32::from(*b)).sum();
    head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    head
}

/// What goes in front of `tar`: the index of its members, a member itself; nothing if it has one.
fn front(tar: &mut impl Blob) -> Result<Vec<u8>> {
    let mut reader = TarReader::new(tar);
    let mut members = Vec::new();
    while let Some(member) = reader.next_entry()? {
        if member.path == index::INDEX_NAME {
            return Ok(Vec::new());
        }
        members.push(member);
    }
    let end = reader.pos();
    let length = index::encode(&members, 0, 0).len();
    let shift = (BLOCK + length.next_multiple_of(BLOCK)) as u64;
    let mut all = member_head(index::INDEX_NAME, length).to_vec();
    all.extend(index::encode(&members, shift, end + shift));
    all.resize(usize::try_from(shift)?, 0);
    Ok(all)
}

/// Packs `tar` after a head's room in `to`, and returns the head.
fn pieces(tar: &mut impl Read, to: &mut impl Write) -> Result<[u8; HEAD]> {
    let (mut packer, mut out) = (Packer::new(), Vec::new());
    let mut block = [0; BLOCK];
    while let n @ 1.. = filled(tar, &mut block)? {
        let block = &block[..n];
        packer.push(block, &mut out);
        // What is no member's head is packed as it comes.
        let mut left = member(block).unwrap_or(0);
        let alone = left >= PIECE as u64;
        if alone {
            packer.cut(&mut out);
        }
        let padding = left.next_multiple_of(BLOCK as u64) - left;
        let mut content = vec![0; PIECE];
        while left > 0 {
            let most = left.min(PIECE as u64) as usize;
            let n = filled(tar, &mut content[..most])?;
            if n == 0 {
                return Err("the tar ends in the middle of a file".into());
            }
            packer.push(&content[..n], &mut out);
            left -= n as u64;
            to.write_all(&out)?;
            out.clear();
        }
        if alone {
            packer.cut(&mut out);
        }
        let n = filled(tar, &mut content[..padding as usize])?;
        packer.push(&content[..n], &mut out);
        to.write_all(&out)?;
        out.clear();
    }
    let head = packer.end(&mut out);
    to.write_all(&out)?;
    Ok(head)
}

/// Fills `buf` as far as `from` goes.
fn filled(from: &mut impl Read, buf: &mut [u8]) -> Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match from.read(&mut buf[n..])? {
            0 => break,
            more => n += more,
        }
    }
    Ok(n)
}

/// How many bytes follow a tar member's head; `None` for another block.
fn member(block: &[u8]) -> Option<u64> {
    (block.get(257..262)? == b"ustar").then_some(())?;
    let digits = std::str::from_utf8(block.get(124..136)?).ok()?;
    u64::from_str_radix(digits.trim_matches(['\0', ' ']), 8).ok()
}

#[cfg(test)]
mod tests {
    use bramble_packed::{Head, Kept, Packed, Refused};

    use super::*;

    fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut all = Vec::new();
        for (name, bytes) in files {
            all.extend(member_head(name.as_bytes(), bytes.len()));
            all.extend_from_slice(bytes);
            all.resize(all.len().next_multiple_of(BLOCK), 0);
        }
        all.resize(all.len() + 2 * BLOCK, 0);
        all
    }

    #[test]
    fn a_file_in_a_tar_twice_is_packed_once_and_the_tar_is_the_same() {
        // Numbers that do not repeat within a piece, so that only the second copy is saved.
        let large: Vec<u8> = (0u64..40_000)
            .flat_map(|i| (i.wrapping_mul(0x9e37_79b9_7f4a_7c15)).to_le_bytes())
            .collect();
        let packed = |files: &[(&str, &[u8])]| {
            let mut out = vec![0; HEAD];
            let head = pieces(&mut &tar(files)[..], &mut out).unwrap();
            out[..HEAD].copy_from_slice(&head);
            out
        };
        let once = packed(&[("a", b"small"), ("b", &large)]);
        let files: [(&str, &[u8]); 4] = [
            ("a", b"small"),
            ("b", &large),
            ("c", b"else"),
            ("d", &large),
        ];
        let twice = packed(&files);
        assert!(twice.len() < once.len() + 1_000);

        let head = Head::read(&twice).unwrap();
        let part = |(at, n): (u64, u32)| twice[at as usize..][..n as usize].to_vec();
        let read = Packed::read(&head, &part(head.table().unwrap())).unwrap();
        let whole = read.bytes(0, read.length() as u32, &mut Kept::new(1), &mut |range| {
            Ok::<_, Refused>(part(range))
        });
        assert!(whole.unwrap() == tar(&files));
    }

    #[test]
    fn an_image_is_mounted_from_the_index_in_front_of_it() {
        let plain = tar(&[("a", b"small"), ("b", &[7; 70_000])]);
        let blob = |tar: &[u8]| -> Vec<_> {
            let length = tar.len() as u64;
            let mut file = std::io::Cursor::new(tar.to_vec());
            index::entries(&mut Tar {
                file: &mut file,
                length,
            })
            .unwrap()
        };
        let in_front = |tar: &[u8]| {
            let length = tar.len() as u64;
            let mut file = std::io::Cursor::new(tar.to_vec());
            front(&mut Tar {
                file: &mut file,
                length,
            })
            .unwrap()
        };
        let index = in_front(&plain);
        let whole = [&index[..], &plain].concat();
        assert!(in_front(&whole).is_empty(), "it has one");
        // What wasmshim makes of the same tar, byte for byte.
        assert!(index::with_index(&plain).unwrap() == whole);
        let shifted = |e: &wasmshim_linux::vfs::tar::Entry| (e.path.clone(), e.size, e.data_offset);
        let moved: Vec<_> = blob(&plain).iter().map(shifted).collect();
        let listed: Vec<_> = blob(&whole).iter().map(shifted).collect();
        assert_eq!(moved.len(), 2);
        for (was, is) in moved.iter().zip(&listed) {
            assert_eq!((&was.0, was.1), (&is.0, is.1));
            assert_eq!(was.2 + index.len() as u64, is.2);
        }
    }

    #[test]
    fn arguments_are_read() {
        let all = given(&["settings=a/b", "--pack", "rootfs.tar=c=d"]).unwrap();
        assert_eq!((all[0].name.as_str(), all[0].packed), ("settings", false));
        assert_eq!(all[1].file, PathBuf::from("c=d"));
        assert!(all[1].packed);
        assert!(given(&["--pack"]).is_none() && given(&["settings"]).is_none());
    }
}
