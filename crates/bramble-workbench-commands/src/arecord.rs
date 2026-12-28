//! What a program records with that looks for `arecord`, `rec` or `sox` (decision 0116, "Speaking"): none of these is
//! ALSA's or SoX's. The microphone is that of the page: open there from when this asks, if the person has just pressed a
//! key, until this ends. `bramble-workbench` says what the device and the file are.
//!
//! It answers to three names because a program that looks for them one after another gives each a few seconds to say that it is
//! there, and may stand still for longer than that in its first minutes: without the other two it then says that
//! recording needs SoX.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::Duration;

use crate::tools::{Done, End, no};

/// What is said into the page: 16-bit samples, 16,000 a second, one channel.
const HEARD: &str = "/dev/hidraw0";
/// Who wants to hear it: a process, or 0 for one that only tries.
const ASKS: &str = "/run/microphone";

pub(crate) fn arecord(name: &str, args: &[String]) -> Done {
    match asked(name, args)? {
        Asked::Version => {
            println!("{name}: the workbench's own");
            Ok(())
        }
        // Tried out: that is said, and no microphone opened for it.
        Asked::Try => {
            let _ = std::fs::write(ASKS, "0\n");
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
        Asked::Record => {
            // As it comes: standard output waits for a line's end otherwise.
            let out = std::os::fd::AsFd::as_fd(&io::stdout()).try_clone_to_owned()?;
            records(Path::new(HEARD), Path::new(ASKS), &mut File::from(out))?;
            no(1, "no page has a microphone open for this")
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Version,
    Try,
    Record,
}

fn asked(name: &str, args: &[String]) -> Done<Asked> {
    let holds = |what: &[&str]| args.windows(what.len()).any(|some| some == what);
    if holds(&["--version"]) {
        return Ok(Asked::Version);
    }
    let sox = [
        "-t", "raw", "-r", "16000", "-e", "signed", "-b", "16", "-c", "1", "-",
    ];
    if !holds(&["-f", "S16_LE"]) {
        if !holds(&sox) {
            return no(
                1,
                "only records, 16-bit samples, 16,000 a second, one channel: arecord -f S16_LE -r 16000 -c 1 -t raw -",
            );
        }
        // `sox` says from where, and there is no such place here.
        if name != "rec" {
            return Err(End::Code(1));
        }
    }
    match args.last() {
        Some(to) if to == "/dev/null" => Ok(Asked::Try),
        _ => Ok(Asked::Record),
    }
}

/// Gives on what is heard until nobody is heard any more. A read takes a second of it at the most.
fn records(heard: &Path, asks: &Path, to: &mut impl Write) -> Done {
    let opened = File::open(heard).and_then(|heard| {
        std::fs::write(asks, format!("{}\n", std::process::id()))?;
        Ok(heard)
    });
    let mut heard = opened.map_err(|_| End::Code(1))?;
    let mut piece = [0; 32 * 1024];
    while let Ok(n @ 1..) = heard.read(&mut piece) {
        if to.write_all(&piece[..n]).is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Room;

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    /// The lines that a program was seen to ask with (decision 0116), and what is not for this.
    #[test]
    fn each_name_is_asked_in_its_own_way() {
        let of = |name, line| asked(name, &args(line)).ok();
        assert_eq!(of("arecord", "--version"), Some(Asked::Version));
        assert_eq!(of("sox", "--version"), Some(Asked::Version));
        let line = "-f S16_LE -r 16000 -c 1 -t raw -q -";
        assert_eq!(of("arecord", line), Some(Asked::Record));
        let line = "-f S16_LE -r 16000 -c 1 -t raw /dev/null";
        assert_eq!(of("arecord", line), Some(Asked::Try));
        let line = "-q --buffer 1024 -t raw -r 16000 -e signed -b 16 -c 1 -";
        assert_eq!(of("rec", line), Some(Asked::Record));
        assert_eq!(of("sox", line), None);
        assert_eq!(of("arecord", "-l"), None);
    }

    #[test]
    fn what_is_heard_comes_out_and_who_hears_is_said() {
        let room = Room::new().unwrap();
        let (heard, asks) = (room.file("heard"), room.file("asks"));
        let said: Vec<u8> = (0..100_000u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(&heard, &said).unwrap();
        let mut out = Vec::new();
        records(&heard, &asks, &mut out).unwrap();
        assert_eq!(out, said);
        let who = std::fs::read_to_string(&asks).unwrap();
        assert_eq!(who, format!("{}\n", std::process::id()));
        // Without a microphone nobody is told that one is wanted.
        std::fs::remove_file(&asks).unwrap();
        assert!(records(&room.file("none"), &asks, &mut out).is_err() && !asks.exists());
    }
}
