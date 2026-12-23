//! `brambled key new <file>`: a new owner key, written as the owner secret text (decisions 0064
//! and 0066), for a person who has no page at hand to make one.
//!
//! The 32 bytes come from the operating system's generator. The file must not exist: a key is
//! never overwritten, since whoever held the old one would lose their mesh. On Unix it is
//! created readable by its owner only (`0600`), as `ctl enter` asks of it; on Windows it takes
//! its folder's access, and `ctl enter` does not check it (decision 0064). The key is never
//! printed: only the file's name and the mesh's mark, which is no secret. A folder the file is
//! named in that does not exist yet is made first (on Unix readable by its owner only, `0700`),
//! and said.

use std::io::Write as _;
use std::path::Path;

/// Makes a new owner key and writes its text to `file`, which must not exist.
pub(crate) fn new(file: &Path) -> Result<(), String> {
    let shown = file.display();
    if let Some(folder) = file
        .parent()
        .filter(|p| !p.as_os_str().is_empty() && !p.exists())
    {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o700);
        }
        builder
            .create(folder)
            .map_err(|e| format!("making the folder {}: {e}", folder.display()))?;
        println!("folder made {}", folder.display());
    }

    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("the operating system's random bytes: {e}"))?;
    let secret = bramble_owner::OwnerSecret::from_bytes(&bytes);
    bytes.fill(0);
    std::hint::black_box(&bytes);
    let mark = bramble_owner::mesh_mark(bramble_owner::mesh(&secret));
    let mut text = bramble_owner::encode(&secret);
    drop(secret);
    text.push('\n');

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let written = match options.open(file) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(format!(
            "{shown} already exists: a key is never overwritten; choose another name"
        )),
        Err(e) => Err(format!("{shown}: {e}")),
        Ok(mut f) => f
            .write_all(text.as_bytes())
            .and_then(|()| f.sync_all())
            .map_err(|e| {
                // A key cut short is no key: the file this call made goes.
                drop(f);
                let _ = std::fs::remove_file(file);
                format!("writing {shown}: {e}")
            }),
    };
    // Best effort: the text is overwritten in place (same length, so no new allocation); the
    // secret wiped itself when dropped.
    let zeros = "0".repeat(text.len());
    text.replace_range(.., &zeros);
    std::hint::black_box(&text);
    written?;
    println!("key written file={shown} mesh={mark}");
    Ok(())
}
