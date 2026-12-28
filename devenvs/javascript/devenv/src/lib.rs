//! The development environment for apps in JavaScript (decision 0117): what a workbench sends is checked, tested on the
//! engine that will run it, and put into the app's template. The contract is the record's, over plain HTTP; here is
//! what it takes apart, with no input or output of its own.

use bramble_folder::Files;

#[cfg(all(target_arch = "wasm32", not(test), feature = "component"))]
mod component;

/// The largest project, as it is sent.
pub const MOST: usize = 24 << 20;
/// What checks and tests.
pub const KIT: &str = include_str!("kit.js");

/// How an app is written, with the whole small one.
pub fn guide() -> String {
    let mut files = String::new();
    for (name, text) in [
        ("app.json", include_str!("../../notes/app.json")),
        ("server.js", include_str!("../../notes/server.js")),
        ("notes.test.js", include_str!("../../notes/notes.test.js")),
        (
            "public/index.html",
            include_str!("../../notes/public/index.html"),
        ),
    ] {
        files += &format!("--- {name}\n{text}");
    }
    include_str!("guide.txt").replace("@files@", &(files + "---\n"))
}

/// A request's path, `/VERB/NAME.ID` or `/VERB/-`, taken apart; `None` for any other.
pub fn asked(path: &str) -> Option<(&str, &str)> {
    let (verb, project) = path.strip_prefix('/')?.split_once('/')?;
    let word = |text: &str| {
        text.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let (name, id) = project.split_once('.').unwrap_or((project, ""));
    let named = project == "-"
        || (name.len() <= 40 && name.starts_with(|c: char| c.is_ascii_lowercase()) && word(name));
    (named && word(id)).then_some((verb, project))
}

/// Base64 with its line ends, as `base64` writes it; `None` for what is none.
pub fn unbase64(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits, mut ended) = (0_u32, 0, 0);
    for &b in text {
        let six = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'\n' | b'\r' => continue,
            b'=' => {
                ended += 1;
                continue;
            }
            _ => return None,
        };
        if ended > 0 {
            return None;
        }
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    (bits < 6 && ended <= 2 && held == 0).then_some(out)
}

/// The files in a tar, by their paths without `./`, as a busybox's and GNU's `tar` write them: plain ones, folders
/// passed over, and names of over 100 bytes in either's way. Hidden files, and paths that lead out, are not taken.
///
/// # Errors
/// In words, if it is no whole tar or holds something else, a link for one.
pub fn untar(mut tar: &[u8]) -> Result<Files, String> {
    let damaged = || "what was sent is no whole tar".to_owned();
    let (mut files, mut long) = (Files::new(), None::<String>);
    loop {
        let (head, rest) = tar.split_at_checked(512).ok_or_else(damaged)?;
        if head.iter().all(|b| *b == 0) {
            return Ok(files);
        }
        let text = |at: usize, n: usize| {
            let field = &head[at..at + n];
            let end = field.iter().position(|b| *b == 0).unwrap_or(n);
            std::str::from_utf8(&field[..end]).map_err(|_| damaged())
        };
        let size = usize::from_str_radix(text(124, 12)?.trim(), 8).map_err(|_| damaged())?;
        let content = rest.get(..size).ok_or_else(damaged)?;
        tar = (rest.get(size.next_multiple_of(512)..)).ok_or_else(damaged)?;
        let name = match (long.take(), text(345, 155)?) {
            (Some(name), _) => name,
            (None, before) if !before.is_empty() && head[257..262] == *b"ustar" => {
                format!("{before}/{}", text(0, 100)?)
            }
            _ => text(0, 100)?.to_owned(),
        };
        match head[156] {
            b'0' | 0 => {}
            b'5' => continue,
            b'L' => {
                let name = content.strip_suffix(b"\0").unwrap_or(content);
                long = Some(String::from_utf8(name.to_vec()).map_err(|_| damaged())?);
                continue;
            }
            _ => return Err(format!("{name}: only plain files go in, and folders")),
        }
        let name = name.trim_start_matches("./");
        if name.is_empty() || name.split('/').any(|p| p.is_empty() || p.starts_with('.')) {
            continue;
        }
        files.insert(name.to_owned(), content.to_vec());
    }
}

/// What of a project the app holds: its page and its script.
pub fn held(files: &Files) -> Files {
    let kept = |name: &&String| *name == "server.js" || name.starts_with("public/");
    let of = files.keys().filter(kept);
    of.map(|name| (name.clone(), files[name].clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_a_verb_and_a_project() {
        assert_eq!(asked("/build/notes.0af3"), Some(("build", "notes.0af3")));
        assert_eq!(asked("/guide/-"), Some(("guide", "-")));
        for no in [
            "/build",
            "/build/",
            "/build/a b",
            "/build/../x",
            "/build/Notes",
            "build/a",
            "/build/a.b.c",
        ] {
            assert_eq!(asked(no), None, "{no}");
        }
    }

    #[test]
    fn base64_is_read_as_it_is_written() {
        assert_eq!(unbase64(b"aGVs\nbG8=\n").unwrap(), b"hello");
        assert_eq!(unbase64(b"").unwrap(), b"");
        for no in [&b"aGVs*"[..], b"a", b"aG=s", b"aH=="] {
            assert_eq!(unbase64(no), None);
        }
    }

    fn entry(name: &str, kind: u8, content: &[u8]) -> Vec<u8> {
        let mut head = vec![0; 512];
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[124..135].copy_from_slice(format!("{:011o}", content.len()).as_bytes());
        head[156] = kind;
        head[257..262].copy_from_slice(b"ustar");
        head.extend(content);
        head.resize(head.len().next_multiple_of(512), 0);
        head
    }

    #[test]
    fn a_tar_is_its_plain_files() {
        let deep = format!("./{}/a.js", "d".repeat(120));
        let all = [
            entry("./public/", b'5', b""),
            entry("./public/index.html", b'0', &[b'x'; 600]),
            entry("server.js", b'0', b"host"),
            entry("././@LongLink", b'L', format!("{deep}\0").as_bytes()),
            entry("cut", b'0', b"y"),
            entry(".env", b'0', b"secret"),
            entry("../out", b'0', b"z"),
            vec![0; 1024],
        ]
        .concat();
        let files = untar(&all).unwrap();
        let names: Vec<_> = files.keys().map(String::as_str).collect();
        assert_eq!(names, [&deep[2..], "public/index.html", "server.js"]);
        assert_eq!(files["public/index.html"].len(), 600);
        let held: Vec<_> = held(&files).into_keys().collect();
        assert_eq!(held, ["public/index.html", "server.js"]);
        assert!(untar(&all[..700]).is_err());
        assert!(untar(&[entry("a", b'2', b""), vec![0; 512]].concat()).is_err());
        assert!(untar(b"").is_err());
    }

    #[test]
    fn the_guide_holds_the_whole_small_app() {
        let guide = guide();
        assert!(guide.contains("--- server.js\nhost.serve(") && !guide.contains("@files@"));
        // Its lines fit a terminal of 120.
        assert!(guide.lines().all(|l| l.len() <= 120));
    }
}
