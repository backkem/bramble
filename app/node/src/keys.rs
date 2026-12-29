//! The owner's keys that were made here, each in a file of its own by the mesh it is of, as `brambled key new` writes
//! one (Bramble's decisions 0064 and 0066). One is never written over and never removed: who lost it could let nobody
//! into that mesh any more, and that mesh may go on without this device.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use bramble_native_host::meet::replace_private;
use bramble_owner::OwnerSecret;

/// No file with a key in it is longer.
const LONGEST: u64 = 4096;

/// 64 digits of a mesh's or a box's id.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The 32 bytes they are.
pub(crate) fn unhex(text: &str) -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    for (at, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * at..2 * at + 2)?, 16).ok()?;
    }
    Some(bytes)
}

/// The id of the mesh this key is of, as the node says it.
pub(crate) fn mesh(secret: &OwnerSecret) -> String {
    hex(bramble_owner::mesh(secret).as_bytes())
}

/// Where the key of this mesh is, if it was made here.
fn file(files: &Path, mesh: &str) -> PathBuf {
    let short: String = mesh.chars().take(16).collect();
    files.join("keys").join(format!("{short}.key"))
}

/// Whether the key of this mesh is here.
pub fn has(files: &Path, mesh: &str) -> bool {
    file(files, mesh).is_file()
}

/// Makes one, and keeps it in `files`.
pub(crate) fn make(files: &Path) -> Result<OwnerSecret, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("the system's random bytes: {e}"))?;
    let secret = OwnerSecret::from_bytes(&bytes);
    bytes.fill(0);
    std::hint::black_box(&bytes);
    let file = file(files, &mesh(&secret));
    if file.exists() {
        return Err("the key was not kept: there is one already".to_owned());
    }
    write(&file, &secret).map_err(|e| format!("the key was not kept: {e}"))?;
    Ok(secret)
}

/// Writes its text, for its owner alone to read.
fn write(file: &Path, secret: &OwnerSecret) -> std::io::Result<()> {
    let mut text = bramble_owner::encode(secret);
    text.push('\n');
    let written = replace_private(file, &text);
    wipe(text);
    written
}

/// Overwrites it, as far as that can be done.
pub fn wipe(text: String) {
    let mut bytes = text.into_bytes();
    bytes.fill(0);
    std::hint::black_box(&bytes);
}

/// The key of this mesh, if it was made here.
pub(crate) fn of_mesh(files: &Path, mesh: &str) -> Option<Result<OwnerSecret, String>> {
    let file = file(files, mesh);
    file.is_file().then(|| read(&file))
}

/// The key in this file.
pub(crate) fn read(file: &Path) -> Result<OwnerSecret, String> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let mut text = String::new();
    let read = std::fs::File::open(file).and_then(|f| f.take(LONGEST).read_to_string(&mut text));
    let secret = match read {
        Ok(_) => of_text(&text).ok_or_else(|| format!("{name} holds no Bramble key")),
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
            Err(format!("{name} holds no Bramble key"))
        }
        Err(e) => Err(format!("{name}: {e}")),
    };
    wipe(text);
    secret
}

/// The key this text is, if it is one.
pub(crate) fn of_text(text: &str) -> Option<OwnerSecret> {
    bramble_owner::decode(text.trim()).ok()
}

/// Copies the key of this mesh to a file that its owner named.
pub(crate) fn copy(files: &Path, mesh: &str, to: &Path) -> Result<(), String> {
    let secret = of_mesh(files, mesh).ok_or("The key is not here")??;
    // The file may be another's to read; nothing but the owner's own folder decides that, as for `brambled`'s.
    let mut text = bramble_owner::encode(&secret);
    text.push('\n');
    let written = std::fs::File::create(to).and_then(|mut file| {
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
    });
    wipe(text);
    written.map_err(|e| format!("Not copied: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_kept_by_its_mesh_and_read_again() {
        let files = std::env::temp_dir().join(format!("bramble-home-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&files);
        let (one, other) = (make(&files).unwrap(), make(&files).unwrap());
        assert_ne!(mesh(&one), mesh(&other));
        for key in [&one, &other] {
            assert!(has(&files, &mesh(key)));
            let kept = of_mesh(&files, &mesh(key)).unwrap().unwrap();
            assert_eq!(mesh(&kept), mesh(key));
        }
        assert!(of_mesh(&files, &"0".repeat(64)).is_none());
        let copy_to = files.join("copy.key");
        copy(&files, &mesh(&one), &copy_to).unwrap();
        assert_eq!(mesh(&read(&copy_to).unwrap()), mesh(&one));
        // What is in a file that is none is not said.
        std::fs::write(&copy_to, "BRAMBLE-something else").unwrap();
        assert_eq!(
            read(&copy_to).err().as_deref(),
            Some("copy.key holds no Bramble key")
        );
        std::fs::remove_dir_all(&files).unwrap();
    }

    #[test]
    fn an_id_is_its_digits() {
        let id: [u8; 32] = std::array::from_fn(|at| at as u8 * 7);
        assert_eq!(unhex(&hex(&id)), Some(id));
        assert_eq!(unhex(&"g".repeat(64)), None);
        assert_eq!(unhex("ab"), None);
    }
}
