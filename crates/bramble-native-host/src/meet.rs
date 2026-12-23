//! `--meet`: what the host keeps for a box that meets its key's other places (decision 0067,
//! section 11.9). The node starts the meeting device and the home router itself, through its
//! fabric's hooks; the host does only what no component can:
//!
//! - **the ground** (`<dir>/ground`, [`bramble_box::Ground`]): the place's outer address on the
//!   key's shared Internet and its home router's MAC, drawn once from the operating system's
//!   random bytes and kept, so that the box's contact (`... via <outer>:6081`) and its
//!   neighbours' address caches stay right across a restart, and a box moved by copying its
//!   directory is the same place where it lands. A file that is not a ground refuses the start.
//! - **the signaller root** (`<dir>/meeting/signaller-root`): written by the owner's tool
//!   (`ctl enter`, never the owner secret), in the directory that is the meeting device's own
//!   disk (`files`), so that the device reads it there, at its start or within a second of its
//!   writing.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use bramble_box::Ground;

/// The ground's file in the box's directory.
pub(crate) const GROUND_FILE: &str = "ground";

/// The file of the signaller root: the key [`bramble_box::MEETING_ROOT_KEY`] on the meeting
/// device's disk [`bramble_box::MEETING_DISK`], a directory of the box's directory.
pub fn root_file(dir: &Path) -> PathBuf {
    dir.join(bramble_box::MEETING_DISK)
        .join(bramble_box::MEETING_ROOT_KEY)
}

/// Writes `text` to `file`, readable by its owner only, replacing it whole: written beside under
/// a name no disk holds (so never read half-written, never swept), flushed, then renamed over.
pub fn replace_private(file: &Path, text: &str) -> std::io::Result<()> {
    let dir = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let beside = dir.join(format!(".{name}.new"));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut f = options.open(&beside)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    fs::rename(&beside, file)
}

/// Writes the signaller root's text where the meeting device reads it.
pub fn write_root(file: &Path, text: &str) -> std::io::Result<()> {
    replace_private(file, &format!("{text}\n"))
}

/// The box's ground: read from `<dir>/ground`, or drawn and kept there if the file is not there.
pub(crate) fn ground(dir: &Path) -> Result<Ground, String> {
    let file = dir.join(GROUND_FILE);
    match fs::read_to_string(&file) {
        Ok(text) => Ground::from_text(&text).map_err(|e| {
            format!(
                "{}: {e}; it is this box's place on its key's shared Internet, drawn once: \
                 remove the file and the box draws another",
                file.display()
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut random = [0u8; 8];
            getrandom::fill(&mut random)
                .map_err(|e| format!("the operating system's random bytes: {e}"))?;
            let ground = Ground::draw(random);
            replace_private(&file, &ground.text())
                .map_err(|e| format!("writing {}: {e}", file.display()))?;
            Ok(ground)
        }
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

/// The console's lines when the box meets, said at start before anything leaves the machine
/// (decision 0067, sections 6 and 11.10): where it talks, and without a STUN server what its
/// peers will not reach and what to give.
pub(crate) fn said(relay: &str, stun: Option<&bramble_box::Stun>) -> Vec<String> {
    match stun {
        Some(server) => vec![format!(
            "host meet relay={relay} stun={server}: this box talks beyond this machine, to that \
             relay, to that STUN server and to the places of its key"
        )],
        None => vec![
            format!(
                "host meet relay={relay} stun=none: this box talks beyond this machine, to that \
                 relay and to the places of its key"
            ),
            "host meet no STUN server: this box offers its peers only the address its own \
             router sees, this machine's loopback with --way-out loopback (boxes on this \
             machine), else its address on its network (at home, a LAN address, which works \
             only when --way-out names the LAN's prefix, as any,192.168.1.0/24). Boxes and tabs \
             at other homes do not reach it: give --stun <host>:<port>, a STUN server of the \
             Internet"
                .to_owned(),
        ],
    }
}

/// The console's line for a box that meets and holds no signaller root yet, if it holds none.
pub(crate) fn waiting(dir: &Path) -> Option<String> {
    (!root_file(dir).is_file()).then(|| {
        format!(
            "host meet waiting for a signaller root: brambled ctl {} enter <key file>",
            dir.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("brambled-meet-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a directory");
        dir
    }

    #[test]
    fn a_ground_is_drawn_once_and_kept() {
        let dir = fresh("ground");
        let one = ground(&dir).expect("drawn");
        let two = ground(&dir).expect("read");
        assert_eq!(one, two);
        let text = fs::read_to_string(dir.join(GROUND_FILE)).expect("kept");
        assert_eq!(text, one.text());
        // Another directory, another place.
        let other = fresh("ground-other");
        assert_ne!(ground(&other).expect("drawn"), one);
        // A damaged file refuses the start, saying what to do.
        fs::write(dir.join(GROUND_FILE), "outer=10.0.0.1\n").expect("damaged");
        let why = ground(&dir).unwrap_err();
        assert!(why.contains("remove the file"), "{why}");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn the_root_is_written_where_the_meeting_device_reads_it() {
        let dir = fresh("root");
        assert!(waiting(&dir).is_some());
        let file = root_file(&dir);
        write_root(&file, "BRAMBLE-SIGNALLER-ROOT:ONE").expect("written");
        write_root(&file, "BRAMBLE-SIGNALLER-ROOT:TWO").expect("replaced");
        assert_eq!(
            fs::read_to_string(&file).expect("read"),
            "BRAMBLE-SIGNALLER-ROOT:TWO\n"
        );
        assert_eq!(file, dir.join("meeting").join("signaller-root"));
        assert!(waiting(&dir).is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&file).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
