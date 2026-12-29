//! The terminal's shell as a workbench in one file, for whoever has a box with one, and as a development environment for it.

use std::path::{Path, PathBuf};

/// It in `to`, of this version, made of what `xtask build` left in `components` and beside it.
pub fn file(components: &Path, to: &Path, version: u32) -> PathBuf {
    with(components, to, version, &[])
}

/// The same with these files in it too, each a program or not, by their names from the root on.
pub fn with(components: &Path, to: &Path, version: u32, more: &[(&str, bool, Vec<u8>)]) -> PathBuf {
    let settings = "bramble-workbench 1\nimage rootfs.tar\nhostname bench\nkeep /var/me\nenv TERM=xterm\n\
        env PATH=/bin\noption --quantum\noption 100000\noption --dns-stub\noption 127.0.0.53\nrun /bin/sh\n";
    let says = format!("bramble-workbench 1\nname lines\nabout A shell\nversion {version}\n");
    let says = bramble_devenv::Workbench::parse(&says).unwrap();
    let says = bramble_devenv::workbench_description(&says).unwrap();
    let file = to.join(format!("lines-{version}.wasm"));
    whole(components, &says, settings, more, file)
}

/// One called `lab`, which builds nothing: it answers with its version whoever asks at its port.
#[allow(dead_code)]
pub fn devenv(components: &Path, to: &Path, version: u32) -> PathBuf {
    let settings = format!(
        "bramble-workbench 1\nimage rootfs.tar\nhostname lab\nenv PATH=/bin\nrun /bin/sh\narg -c\n\
         arg exec nc -L -p 8080 /bin/sh -c 'head -n 1 > /got; echo HTTP/1.0 200 OK; echo; echo lab {version} here'\n"
    );
    let says = format!(
        "bramble-devenv 1\nname lab\nabout Tries things\nversion {version}\nat 8080\nmark lab.json\n\
         verb check a\nverb test b\nverb build c\nguide app d\n"
    );
    let says = bramble_devenv::Devenv::parse(&says).unwrap();
    let says = bramble_devenv::description(&says).unwrap();
    let file = to.join(format!("lab-{version}.wasm"));
    whole(components, &says, &settings, &[], file)
}

/// The same made of another file of that device, its code in pieces, and as large as this many bytes by a file nobody reads.
#[allow(dead_code)]
pub fn large_devenv(components: &Path, device: &Path, to: &Path, bytes: usize) -> PathBuf {
    let small = std::fs::read(devenv(components, to, 1)).unwrap();
    let plain = components.join("node-bramble-workbench.wasm");
    let plain = usize::try_from(plain.metadata().unwrap().len()).unwrap();
    let mut all = std::fs::read(device).unwrap();
    all.extend(&small[plain..]);
    let fill = vec![7; bytes.saturating_sub(all.len())];
    all.extend(bramble_devenv::file_head("fill", fill.len() as u64).unwrap());
    all.extend(fill);
    let file = to.join("large.wasm");
    std::fs::write(&file, all).unwrap();
    file
}

/// The device that runs a program, with what it `says` of itself, the terminal's image and its settings.
fn whole(
    components: &Path,
    says: &[u8],
    settings: &str,
    more: &[(&str, bool, Vec<u8>)],
    file: PathBuf,
) -> PathBuf {
    let image = components.join("../wasmshim-images/terminal.tar");
    let first = std::fs::read(image).expect("`xtask build` with the terminal's image");
    let more = more
        .iter()
        .map(|(name, runs, bytes)| entry(name, *runs, bytes));
    let image = more.chain([first]).collect::<Vec<_>>().concat();
    let mut all = std::fs::read(components.join("node-bramble-workbench.wasm")).unwrap();
    all.extend(says);
    for (name, bytes) in [("rootfs.tar", &*image), ("settings", settings.as_bytes())] {
        all.extend(bramble_devenv::file_head(name, bytes.len() as u64).unwrap());
        all.extend(bytes);
    }
    std::fs::write(&file, all).unwrap();
    file
}

/// A file as an archive's entry.
fn entry(name: &str, runs: bool, bytes: &[u8]) -> Vec<u8> {
    let mut head = [0u8; 512];
    let mut put =
        |at: usize, text: &str| head[at..at + text.len()].copy_from_slice(text.as_bytes());
    put(0, name);
    let mode = if runs { "0000755" } else { "0000644" };
    for (at, text) in [(100, mode), (108, "0000000"), (116, "0000000")] {
        put(at, text);
    }
    put(124, &format!("{:011o}", bytes.len()));
    put(136, "00000000000");
    put(148, "        ");
    put(156, "0");
    put(257, "ustar\0");
    put(263, "00");
    let sum: u32 = head.iter().map(|b| u32::from(*b)).sum();
    head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut all = [&head[..], bytes].concat();
    all.resize(all.len().next_multiple_of(512), 0);
    all
}
