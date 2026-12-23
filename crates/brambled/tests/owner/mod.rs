//! What the checks of the owner's tools that write (`ctl image`, `ctl put`; decision 0072, part
//! B) share: the search for the owner's key, a relay that records every byte between a tool and
//! a box, a signed framed line typed by hand, and a process's memory.

#![allow(dead_code, unreachable_pub)]

use std::collections::HashSet;
use std::io::{Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use crate::common::Host;

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Every eight consecutive bytes of the key in each form it could take: the key file's text,
/// its bytes in hex (lower and upper case), and the bytes.
pub fn needles(text: &str, bytes: &[u8]) -> HashSet<[u8; 8]> {
    let lower = hex(bytes);
    let upper = lower.to_uppercase();
    let mut all = HashSet::new();
    for form in [text.as_bytes(), lower.as_bytes(), upper.as_bytes(), bytes] {
        for w in form.windows(8) {
            all.insert(<[u8; 8]>::try_from(w).unwrap());
        }
    }
    all
}

/// Whether `held` holds any of `needles`.
pub fn holds(held: &[u8], needles: &HashSet<[u8; 8]>) -> bool {
    held.windows(8)
        .any(|w| needles.contains(&<[u8; 8]>::try_from(w).unwrap()))
}

/// On Linux, the process's command line and environment as the system holds them; with the
/// arguments the check gave it and the environment it inherits from the check, on every system.
pub fn process_text(b: &Host, args: &[&str]) -> Vec<u8> {
    let mut text = args.join(" ").into_bytes();
    #[cfg(target_os = "linux")]
    for part in ["cmdline", "environ"] {
        let read = std::fs::read(format!("/proc/{}/{part}", b.pid()));
        text.extend(read.unwrap_or_else(|e| panic!("/proc/{}/{part}: {e}", b.pid())));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = b;
    for (k, v) in std::env::vars_os() {
        text.extend(k.as_encoded_bytes());
        text.extend(v.as_encoded_bytes());
    }
    text
}

/// What each connection carried, in the order they came: the tool's bytes, the box's.
type Carried = Mutex<Vec<(Vec<u8>, Vec<u8>)>>;

/// A relay between the owner's tools and a box's console: it takes the box's address's place in
/// the box's ctl file, and passes every connection on to the box, keeping every byte each way.
pub struct Relay {
    file: PathBuf,
    original: String,
    /// What each connection carried, in the order they came: the tool's bytes, the box's.
    pub carried: Arc<Carried>,
}

impl Relay {
    /// Puts a relay in the place of the box whose ctl file is `file`.
    pub fn start(file: &Path) -> Relay {
        let original = std::fs::read_to_string(file).unwrap();
        let mut lines: Vec<String> = original.lines().map(str::to_owned).collect();
        let to = lines[1].clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        lines[1] = listener.local_addr().unwrap().to_string();
        std::fs::write(file, format!("{}\n", lines.join("\n"))).unwrap();
        let carried: Arc<Carried> = Arc::default();
        let kept = Arc::clone(&carried);
        thread::spawn(move || {
            for tool in listener.incoming().flatten() {
                let Ok(to_box) = TcpStream::connect(&to) else {
                    continue;
                };
                let k = {
                    let mut all = kept.lock().unwrap_or_else(PoisonError::into_inner);
                    all.push((Vec::new(), Vec::new()));
                    all.len() - 1
                };
                let (a, b) = (tool.try_clone().unwrap(), to_box.try_clone().unwrap());
                let (up, down) = (Arc::clone(&kept), Arc::clone(&kept));
                thread::spawn(move || pass(a, to_box, &up, k, true));
                thread::spawn(move || pass(b, tool, &down, k, false));
            }
        });
        Relay {
            file: file.to_owned(),
            original,
            carried,
        }
    }

    /// Every byte the relay carried, both ways, all connections.
    pub fn all(&self) -> Vec<u8> {
        let carried = self.carried.lock().unwrap_or_else(PoisonError::into_inner);
        carried
            .iter()
            .flat_map(|(up, down)| up.iter().chain(down).copied())
            .collect()
    }

    /// The tool's bytes of the `k`-th connection.
    pub fn sent(&self, k: usize) -> Vec<u8> {
        let carried = self.carried.lock().unwrap_or_else(PoisonError::into_inner);
        carried.get(k).map(|(up, _)| up.clone()).unwrap_or_default()
    }

    /// How many connections it carried.
    pub fn connections(&self) -> usize {
        self.carried
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Puts the box's own ctl file back.
    pub fn restore(&self) {
        std::fs::write(&self.file, &self.original).unwrap();
    }
}

/// Passes `from` to `to`, keeping a copy; `up` says which side of connection `k` it is.
fn pass(mut from: TcpStream, mut to: TcpStream, kept: &Carried, k: usize, up: bool) {
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        {
            let mut all = kept.lock().unwrap_or_else(PoisonError::into_inner);
            let (a, b) = &mut all[k];
            if up { a } else { b }.extend_from_slice(&buf[..n]);
        }
        if to.write_all(&buf[..n]).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Write);
}

/// The `date=… auth=…` a tool that holds the owner key puts on its line: the owner's signature of
/// `PUT <target>` at the store interface `store`, of a body whose SHA-256 is `hash`, now.
pub fn signed(secret: &[u8; 32], target: &str, store: &str, hash: &[u8; 32]) -> String {
    let owner = bramble_owner::OwnerSecret::from_bytes(secret);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let host = store.parse::<std::net::SocketAddr>().unwrap().to_string();
    let s = bramble_sigv4::sign_hash_as_owner(&owner, "PUT", target, &host, hash, now).unwrap();
    let auth: String = s
        .authorization
        .bytes()
        .map(|b| {
            if b.is_ascii_graphic() && !matches!(b, b'%' | b'"' | b'\\' | b'@') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("date={} auth={auth}", s.date)
}

/// A tool cut off in the middle of its bytes, typed by hand through the box's ctl file (`dir`'s):
/// its token, `line` with `framed`, a frame of 1 MiB of `bytes` and half of a second, and the
/// connection closed. Returns what it sent.
pub fn cut_off(dir: &Path, line: &str, bytes: &[u8]) -> Vec<u8> {
    let ctl = std::fs::read_to_string(dir.with_extension("ctl")).unwrap();
    let ctl: Vec<&str> = ctl.lines().collect();
    let mut raw = TcpStream::connect(ctl[1]).unwrap();
    let mib = 1 << 20;
    let mut sent = format!("{}\nhost visit {line} framed\n", ctl[2]).into_bytes();
    sent.extend(format!("host visit-frame {mib}\n").bytes());
    sent.extend(&bytes[..mib]);
    sent.extend(format!("host visit-frame {mib}\n").bytes());
    sent.extend(&bytes[mib..mib + mib / 2]);
    raw.write_all(&sent).unwrap();
    drop(raw);
    sent
}

/// The resident memory of process `pid` now, in KiB, as the system reports it: `VmRSS` on Linux,
/// the working set `tasklist` gives on Windows; `None` elsewhere or once it is gone.
pub fn resident_kib(pid: u32) -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
        line.split_whitespace().nth(1)?.parse().ok()
    }
    #[cfg(windows)]
    {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let last = text.trim().rsplit("\",\"").next()?;
        let digits: String = last.chars().filter(char::is_ascii_digit).collect();
        digits.parse().ok()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = pid;
        None
    }
}
