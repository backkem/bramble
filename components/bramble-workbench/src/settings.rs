//! What a workbench runs, as the file `settings` beside its image says it.
//!
//! Lines of text, each a word and its value to the line's end; the first names the version, a
//! line that starts with `#` and an empty line say nothing:
//!
//! ```text
//! bramble-workbench 1
//! image rootfs.tar
//! hostname workbench
//! keep /var/me
//! keep-most 1024
//! env LANG=C.UTF-8
//! roots /etc/workbench/roots.pem
//! microphone What you say goes to somebody else.
//! option --ns-per-insn
//! option 0.1
//! run /bin/sh
//! arg -l
//! ```
//!
//! `image`, the root filesystem's file, and `run`, the program by its path in it, are given once
//! and always; `hostname`, `keep-most` (the most MiB of files kept, for what is only a cache: past it
//! those changed longest ago are not kept), `roots` (where in the guest the owner's further certificate
//! authorities are written, if the box was given any) and `microphone` (a program there may hear whoever
//! has the page open, who is told this once) at most once; the others as often as there is
//! something to say: `keep` a path whose files last, `env` a variable, `option` one more argument of
//! wasmshim's node, `arg` one more of the program.

use std::fmt;

/// The first line.
const VERSION: &str = "bramble-workbench 1";

/// What a workbench runs and what it keeps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// The root filesystem's file.
    pub image: String,
    /// The guest's name.
    pub hostname: String,
    /// The directories whose files last, each absolute and none in another.
    pub keep: Vec<String>,
    /// The most of their files that lasts, in MiB; `None`: all.
    pub keep_most: Option<u32>,
    /// The guest's environment, each `NAME=value`.
    pub env: Vec<String>,
    /// Where the owner's certificate authorities are written in the guest.
    pub roots: Option<String>,
    /// What the person is told, once, of a microphone that the guest has; `None`: it has none.
    pub microphone: Option<String>,
    /// Further options of wasmshim's node.
    pub options: Vec<String>,
    /// The program, and its arguments.
    pub run: Vec<String>,
}

/// Why settings are not read: the line, from 1, and what is wrong there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The line, from 1; 0 for the whole.
    pub line: usize,
    /// What is wrong with it.
    pub why: &'static str,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 {
            write!(f, "settings: {}", self.why)
        } else {
            write!(f, "settings, line {}: {}", self.line, self.why)
        }
    }
}

impl std::error::Error for Fault {}

/// Whether `path` is absolute and plain: no empty part, `.` or `..`, and not the root.
pub(crate) fn plain(path: &[u8]) -> bool {
    path.first() == Some(&b'/')
        && path.len() > 1
        && !path.contains(&0)
        && path
            .get(1..)
            .unwrap_or_default()
            .split(|b| *b == b'/')
            .all(|part| !part.is_empty() && part != b"." && part != b"..")
}

/// Whether `inner` is `outer` or below it.
pub(crate) fn within(inner: &[u8], outer: &[u8]) -> bool {
    inner
        .strip_prefix(outer)
        .is_some_and(|rest| rest.is_empty() || rest.first() == Some(&b'/'))
}

impl Settings {
    /// Reads the file's text.
    pub fn read(text: &str) -> Result<Settings, Fault> {
        let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l));
        if lines.next().map(|(_, l)| l) != Some(VERSION) {
            return Err(Fault {
                line: 1,
                why: "not `bramble-workbench 1`",
            });
        }
        let mut s = Settings::default();
        for (line, text) in lines {
            if text.is_empty() || text.starts_with('#') {
                continue;
            }
            let bad = |why| Fault { line, why };
            let (word, value) = text.split_once(' ').ok_or(bad("a word without a value"))?;
            if value.is_empty() || value.contains('\0') {
                return Err(bad("no value"));
            }
            let value = value.to_owned();
            match word {
                "image" if s.image.is_empty() => s.image = value,
                "microphone" if s.microphone.is_none() => s.microphone = Some(value),
                "hostname" if s.hostname.is_empty() => s.hostname = value,
                "roots" if s.roots.is_none() && plain(value.as_bytes()) => s.roots = Some(value),
                "keep" => {
                    if !plain(value.as_bytes()) {
                        return Err(bad("not an absolute path"));
                    }
                    if s.keep.iter().any(|k| {
                        within(k.as_bytes(), value.as_bytes())
                            || within(value.as_bytes(), k.as_bytes())
                    }) {
                        return Err(bad("a kept path in another"));
                    }
                    s.keep.push(value);
                }
                "keep-most" if s.keep_most.is_none() => {
                    let most = value.parse().ok().filter(|m: &u32| m.to_string() == value);
                    s.keep_most = Some(most.ok_or(bad("no number of MiB"))?);
                }
                "env" if value.find('=').is_some_and(|at| at > 0) => s.env.push(value),
                "option" => s.options.push(value),
                "run" if s.run.is_empty() && plain(value.as_bytes()) => s.run.push(value),
                "arg" if !s.run.is_empty() => s.run.push(value),
                "image" | "hostname" | "run" | "roots" | "keep-most" | "microphone" => {
                    return Err(bad("said twice, or no absolute path where one is needed"));
                }
                "env" => return Err(bad("not NAME=value")),
                "arg" => return Err(bad("an argument before `run`")),
                _ => return Err(bad("a word this version does not know")),
            }
        }
        if s.image.is_empty() || s.run.is_empty() {
            return Err(Fault {
                line: 0,
                why: "no `image` or no `run`",
            });
        }
        if s.hostname.is_empty() {
            s.hostname = "workbench".to_owned();
        }
        Ok(s)
    }

    /// The file's text, which [`Settings::read`] reads back to the same.
    pub fn write(&self) -> String {
        let mut out = format!(
            "{VERSION}\nimage {}\nhostname {}\n",
            self.image, self.hostname
        );
        let mut say = |word: &str, values: &[String]| {
            for value in values {
                out.push_str(&format!("{word} {value}\n"));
            }
        };
        say("keep", &self.keep);
        let most = self.keep_most.map(|m| m.to_string());
        say("keep-most", most.as_slice());
        say("env", &self.env);
        say("roots", self.roots.as_slice());
        say("microphone", self.microphone.as_slice());
        say("option", &self.options);
        say("run", self.run.get(..1).unwrap_or_default());
        say("arg", self.run.get(1..).unwrap_or_default());
        out
    }

    /// The arguments wasmshim's node takes: a console of this size, columns and rows, the
    /// environment, the settings' own options, and the program.
    pub fn arguments(&self, (columns, rows): (u16, u16)) -> Vec<String> {
        let mut args: Vec<String> = [
            "--console",
            "--console-size",
            &format!("{columns}x{rows}"),
            "--hostname",
            &self.hostname,
            "--image",
            &self.image,
        ]
        .map(str::to_owned)
        .into();
        for var in &self.env {
            args.extend(["--env".to_owned(), var.clone()]);
        }
        args.extend(self.options.iter().cloned());
        args.push("--".to_owned());
        args.extend(self.run.iter().cloned());
        args
    }
}

/// The time zone of the machine the box is on: its name, and its file for the guest's table, if the machine has
/// one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    /// `Europe/Brussels`.
    pub name: String,
    /// What `/usr/share/zoneinfo/<name>` holds.
    pub file: Option<Vec<u8>>,
}

impl Zone {
    /// From the form a box hands it on in: the name, and after a space the file in hexadecimal.
    pub fn read(text: &str) -> Option<Zone> {
        let (name, file) = text.split_once(' ').unzip();
        let name = name.unwrap_or(text);
        if name.split('/').any(|part| matches!(part, "" | "." | "..")) {
            return None;
        }
        let hex = |file: &str| -> Option<Vec<u8>> {
            let pairs = file.as_bytes().chunks(2).map(std::str::from_utf8);
            pairs
                .map(|p| u8::from_str_radix(p.ok().filter(|p| p.len() == 2)?, 16).ok())
                .collect()
        };
        Some(Zone {
            name: name.to_owned(),
            file: file.map(|f| hex(f).ok_or(())).transpose().ok()?,
        })
    }
}

/// The owner's certificate authorities as a guest's programs read them, in PEM, from the form a
/// box hands them on in: each certificate's base64, a comma between.
pub fn pem(roots: &str) -> String {
    let mut pem = String::new();
    for cert in roots.split(',') {
        pem.push_str("-----BEGIN CERTIFICATE-----\n");
        for line in cert.as_bytes().chunks(64) {
            pem.push_str(&String::from_utf8_lossy(line));
            pem.push('\n');
        }
        pem.push_str("-----END CERTIFICATE-----\n");
    }
    pem
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "bramble-workbench 1\nimage rootfs.tar\nhostname bench\nkeep /var/me\n\
        keep /srv\nkeep-most 64\nenv A=b c\nroots /etc/roots.pem\noption --quantum\noption 1000000\n\
        run /bin/sh\narg -c\narg echo one two\n";

    #[test]
    fn a_file_is_read_and_written_back() {
        let s = Settings::read(TEXT).unwrap();
        assert_eq!(s.run, ["/bin/sh", "-c", "echo one two"]);
        assert_eq!(s.keep, ["/var/me", "/srv"]);
        assert_eq!(s.keep_most, Some(64));
        assert_eq!(s.microphone, None);
        let hears = TEXT.replace("env A=b c", "microphone It is said.");
        let hears = Settings::read(&hears).unwrap();
        assert_eq!(hears.microphone.as_deref(), Some("It is said."));
        assert_eq!(Settings::read(&hears.write()), Ok(hears));
        assert_eq!(s.write(), TEXT);
        let commented = TEXT.replace("keep /srv", "# what lasts\n\nkeep /srv");
        assert_eq!(Settings::read(&commented), Ok(s));
    }

    #[test]
    fn what_is_wrong_is_said_with_its_line() {
        for (from, to, line) in [
            ("workbench 1", "workbench 2", 1),
            ("image rootfs.tar", "image", 2),
            ("hostname bench", "image other.tar", 3),
            ("keep /srv", "keep srv", 5),
            ("keep /srv", "keep /var/me/work", 5),
            ("keep /srv", "keep /srv/../etc", 5),
            ("keep-most 64", "keep-most 064", 6),
            ("env A=b c", "keep-most 65", 7),
            ("env A=b c", "env =b", 7),
            ("env A=b c", "microphone", 7),
            ("option --quantum", "arg early", 9),
            ("arg -c", "run /bin/other", 12),
            ("arg -c", "shell /bin/sh", 12),
            ("run /bin/sh\narg -c\narg echo one two\n", "", 0),
        ] {
            let text = TEXT.replacen(from, to, 1);
            assert_eq!(Settings::read(&text).unwrap_err().line, line, "{to}");
        }
    }

    #[test]
    fn a_zone_is_a_name_and_a_file() {
        let zone = |name: &str, file: Option<&[u8]>| {
            Some(Zone {
                name: name.to_owned(),
                file: file.map(<[u8]>::to_vec),
            })
        };
        assert_eq!(Zone::read("Etc/UTC"), zone("Etc/UTC", None));
        assert_eq!(
            Zone::read("Europe/Brussels 545a6966"),
            zone("Europe/Brussels", Some(b"TZif"))
        );
        for bad in [
            "",
            "../x",
            "a//b",
            "Etc/UTC 5",
            "Etc/UTC zz",
            "Etc/UTC 5\u{e9}",
        ] {
            assert_eq!(Zone::read(bad), None, "{bad}");
        }
    }

    #[test]
    fn roots_are_read_as_pem() {
        let text = pem(&format!("{},BBBB", "A".repeat(65)));
        assert_eq!(text.matches("BEGIN CERTIFICATE").count(), 2);
        assert!(text.contains(&format!("\n{}\nA\n-----END", "A".repeat(64))));
        assert!(text.ends_with("-----\nBBBB\n-----END CERTIFICATE-----\n"));
    }

    #[test]
    fn the_node_is_told_the_consoles_size_and_the_program() {
        let args = Settings::read(TEXT).unwrap().arguments((100, 30));
        assert!(args.windows(2).any(|w| w == ["--console-size", "100x30"]));
        assert!(args.ends_with(&["--", "/bin/sh", "-c", "echo one two"].map(str::to_owned)));
    }
}
