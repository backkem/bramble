//! What a device is called in its mesh (decision 0093): the name its owner gave it, kept in a file of the
//! app's own, or else what its system calls it. The box is given it at every start.

use std::path::Path;

use bramble_native_host::Name;

/// The owner's name for it, in the app's directory.
const FILE: &str = "name";

/// What it is called: in `files` as its owner gave it, else as its `system` calls it.
pub fn kept(files: &Path, system: &str) -> Option<Name> {
    let own = std::fs::read_to_string(files.join(FILE)).ok();
    own.and_then(|own| Name::new(&own))
        .or_else(|| of_system(system))
}

/// Keeps what the owner typed; nothing gives it the name of its `system` again. What it is called now, or why not.
pub fn keep(files: &Path, typed: &str, system: &str) -> Result<Option<Name>, String> {
    let (file, typed) = (files.join(FILE), typed.trim());
    let done = if typed.is_empty() {
        std::fs::remove_file(&file).or_else(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(e),
        })
    } else {
        let name = Name::new(typed).ok_or("At most 32 characters, and no \" or \\")?;
        std::fs::create_dir_all(files).and_then(|()| std::fs::write(&file, name.as_bytes()))
    };
    done.map_err(|e| format!("Not kept: {e}"))?;
    Ok(kept(files, system))
}

/// As much of what the system calls it as may be in a name.
fn of_system(system: &str) -> Option<Name> {
    let plain = |c: &char| (c.is_ascii_graphic() || *c == ' ') && !matches!(c, '"' | '\\');
    let name: String = system.trim().chars().filter(plain).take(32).collect();
    Name::new(name.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_system_says_is_a_name() {
        let named = |system| of_system(system).map(|name| name.to_string());
        assert_eq!(named("Pixel 9").as_deref(), Some("Pixel 9"));
        assert_eq!(named(" a \"b\"\\\u{7} ").as_deref(), Some("a b"));
        assert_eq!(named("\u{202e}"), None);
        assert_eq!(named(&"x".repeat(80)).map(|name| name.len()), Some(32));
    }

    #[test]
    fn the_owners_name_is_kept_until_it_is_taken_away() {
        let files = std::env::temp_dir().join(format!("bramble-home-name-{}", std::process::id()));
        let named = |name: Option<Name>| name.map(|name| name.to_string());
        let now = || named(kept(&files, "STUDY"));
        assert_eq!(now().as_deref(), Some("STUDY"));
        let typed = |typed: &str| keep(&files, typed, "STUDY").map(named);
        assert_eq!(typed(" Zo\u{eb}'s\n"), Ok(Some("Zo\u{eb}'s".into())));
        assert_eq!(now().as_deref(), Some("Zo\u{eb}'s"));
        assert!(typed(&"x".repeat(33)).is_err() && typed("a\"b").is_err());
        assert_eq!(now().as_deref(), Some("Zo\u{eb}'s"), "as it was");
        assert_eq!(typed("  "), Ok(Some("STUDY".into())));
        assert_eq!(typed(""), Ok(Some("STUDY".into())));
        std::fs::remove_dir_all(&files).unwrap();
    }
}
