//! A box's system address, kept in its directory (decision 0058, done here by decision 0089): the
//! drawn part `bramble-box` puts after the system prefix, drawn once from the operating system's
//! random bytes and written whole before the box first starts, so that the boxes of one mesh at
//! many places (each a `--box 1` of its own machine) do not share an address their links go to.

use std::path::Path;

use crate::meet::replace_private;

/// The file in the box's directory.
pub(crate) const FILE: &str = "system-address";

/// When a box with no drawn address draws one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Draw {
    /// Only a new box (a directory with no node state): a box that ran keeps `::<N>`, so that no
    /// running mesh sees an address of its own change (`brambled`).
    IfNew,
    /// Whenever none is kept: for a host whose boxes are in no mesh yet at their owners' (the node
    /// app, whose 0.2.0 kept none).
    IfAbsent,
}

/// The box's drawn part, read from its directory, or drawn and kept as `draw` says; `None`: the
/// box keeps `::<N>`.
pub(crate) fn drawn(dir: &Path, draw: Draw, new_box: bool) -> Result<Option<[u16; 3]>, String> {
    let file = dir.join(FILE);
    match std::fs::read_to_string(&file) {
        Ok(text) => bramble_box::system_from_text(&text)
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "{}: not a system address's text (`{}`, then `drawn=<a>:<b>:<c>`); it is this \
                 box's address on its mesh's system network: put back the one it held",
                    file.display(),
                    bramble_box::SYSTEM_HEADER
                )
            }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if draw == Draw::IfNew && !new_box {
                return Ok(None);
            }
            let mut random = [0u8; 6];
            getrandom::fill(&mut random)
                .map_err(|e| format!("the operating system's random bytes: {e}"))?;
            let drawn = bramble_box::draw_system(random);
            replace_private(&file, &bramble_box::system_text(drawn))
                .map_err(|e| format!("writing {}: {e}", file.display()))?;
            Ok(Some(drawn))
        }
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}
