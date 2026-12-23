//! The box's secrets and the owner's out rules (decision 0074): `--allow`, and `brambled
//! ctl <dir> secret`, which writes or removes one; the start's check of the secrets' files is the
//! host's (`bramble_native_host`).
//!
//! A secret is a file of the box's directory, `<dir>/secrets/<name>`, holding a secret's text
//! (`bramble-out-rules`): the HTTP edge device's disk `secrets`, which `files.rs` serves to that
//! device alone. The tool writes the file itself; no value goes to the box over `ctl`, no line
//! says it or its length. On Unix the file is `0600` in a directory of `0700`, and a box refuses
//! to start with one that others can read; Windows checks neither (the README says so).

use std::io::Read as _;
use std::path::{Path, PathBuf};

use bramble_out_rules::{MAX_VALUE, Rule, Scheme, encode_secret, valid_name, value_from_input};

/// The most bytes read from the owner's input: a value, its line break, and one byte more to know
/// it was longer.
const INPUT_MAX: usize = MAX_VALUE + 3;

/// One `--allow`: a rule's fields as the owner writes them, decoded and written whole. A tunnel
/// rule is the node's own, for its sign-in device (decision 0091): never the owner's to type.
pub(crate) fn allow(fields: &str) -> Result<String, String> {
    let rule = Rule::from_fields(fields).map_err(|e| format!("--allow {fields:?}: {e}"))?;
    if rule.scheme() == Scheme::Tunnel {
        return Err(format!(
            "--allow {fields:?}: to: a tunnel rule is written by the node for its sign-in device \
             alone (brambled --sign-in)"
        ));
    }
    Ok(rule.encode())
}

/// The directory of the box's secrets.
fn secrets(dir: &Path) -> PathBuf {
    dir.join(bramble_box::SECRETS_DISK)
}

/// `brambled ctl <dir> secret <name> <file>`, `... -` (standard input, never a terminal) or
/// `... --remove`.
pub(crate) fn secret(
    dir: &str,
    name: &str,
    from: &str,
    mut rest: impl Iterator<Item = String>,
) -> Result<(), String> {
    if rest.next().is_some() {
        return Err(
            "usage: brambled ctl <box dir> secret <name> <file>, - (piped in) or --remove"
                .to_owned(),
        );
    }
    if !valid_name(name) {
        return Err(format!(
            "{name:?}: a secret's name is a-z, 0-9 and -, a letter first, at most 32, no - last"
        ));
    }
    let dir = Path::new(dir);
    if !dir.is_dir() {
        return Err(format!("{}: no box's directory", dir.display()));
    }
    let file = secrets(dir).join(name);
    if from == "--remove" {
        return match std::fs::remove_file(&file) {
            Ok(()) => {
                println!(
                    "secret {name} removed: a request a rule names it for is now refused. A copy \
                     made before, a backup or the disk's blocks may still hold it: delete the key \
                     where it was made to take it back"
                );
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(format!("this box holds no secret {name}"))
            }
            Err(e) => Err(format!("{}: {e}", file.display())),
        };
    }
    let mut input = read_input(from)?;
    let written = value_from_input(&input)
        .map_err(|e| format!("{}: {e}", shown(from)))
        .and_then(|value| encode_secret(value).map_err(|e| format!("{}: {e}", shown(from))))
        .and_then(|mut text| {
            let result = write(dir, &file, &text);
            text.fill(0);
            std::hint::black_box(&text);
            result
        });
    // Best effort: the input's bytes are overwritten here.
    input.fill(0);
    std::hint::black_box(&input);
    written?;
    println!(
        "secret {name} written to {}: the box's edge device puts it on the next request a rule \
         names it for, running or not",
        file.display()
    );
    Ok(())
}

fn shown(from: &str) -> String {
    if from == "-" {
        "standard input".to_owned()
    } else {
        from.to_owned()
    }
}

/// The owner's input, at most [`INPUT_MAX`] bytes: standard input, piped, or a file only its
/// owner may read (on Unix).
fn read_input(from: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(INPUT_MAX);
    if from == "-" {
        use std::io::IsTerminal as _;
        let stdin = std::io::stdin();
        if stdin.is_terminal() {
            return Err(
                "standard input is a terminal: pipe the value in (typed, it would be on the \
                 screen), or give a file"
                    .to_owned(),
            );
        }
        let limit = u64::try_from(INPUT_MAX).unwrap_or(u64::MAX);
        stdin
            .lock()
            .take(limit)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("standard input: {e}"))?;
        return Ok(bytes);
    }
    let path = Path::new(from);
    let meta = std::fs::metadata(path).map_err(|e| format!("{from}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{from}: not a file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(format!(
                "{from}: readable by others (mode {mode:o}); a key is for its owner only: \
                 chmod 600 {from}"
            ));
        }
    }
    let limit = u64::try_from(INPUT_MAX).unwrap_or(u64::MAX);
    std::fs::File::open(path)
        .and_then(|f| f.take(limit).read_to_end(&mut bytes))
        .map_err(|e| format!("{from}: {e}"))?;
    Ok(bytes)
}

/// Writes a secret's text to `file`, `0600`, its directory `0700` (Unix).
fn write(dir: &Path, file: &Path, text: &[u8]) -> Result<(), String> {
    let folder = secrets(dir);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    let text = std::str::from_utf8(text).map_err(|_| "a secret's text is ASCII".to_owned())?;
    bramble_native_host::meet::replace_private(file, text)
        .map_err(|e| format!("{}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_allow_is_a_rules_fields() {
        assert_eq!(
            allow("from=169.254.1.4 to=https://provider.example/v1/messages methods=POST secret=provider header=x-api-key cap=3"),
            Ok("out-rule 1 from=169.254.1.4 to=https://provider.example/v1/messages methods=POST secret=provider header=x-api-key cap=3".to_owned())
        );
        let refused = allow("from=169.254.1.4 to=https://provider.example/v1/messages secret=provider header=x-api-key cap=3").unwrap_err();
        assert!(
            refused.contains("methods: needed with a secret"),
            "{refused}"
        );
        // An app as the requester, a wait and a body (decision 0075): the version written for
        // the owner; the second version's refusals name their field.
        let agent = "from=app:agent to=https://api.example/v1/messages methods=POST \
                     secret=provider header=x-api-key cap=60 wait=300 body=256";
        assert_eq!(allow(agent), Ok(format!("out-rule 2 {agent}")));
        for (fields, field) in [
            (
                "from=app:agent to=https://relay.example/ wait=601",
                "wait: ",
            ),
            ("from=app:Agent to=https://relay.example/", "from: "),
            (
                "from=app:agent to=https://relay.example/ body=2048",
                "body: ",
            ),
        ] {
            let refused = allow(fields).unwrap_err();
            assert!(refused.contains(field), "{refused}");
        }
        // A tunnel rule is the node's own (decision 0091), refused in words though it decodes.
        let refused = allow("from=169.254.1.5 to=tunnel://api.example:443 cap=60").unwrap_err();
        assert!(
            refused.contains("to: a tunnel rule is written by the node"),
            "{refused}"
        );
    }

    #[test]
    fn a_secret_written_removed_and_refused() {
        let dir = std::env::temp_dir().join(format!("brambled-secret-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("key");
        std::fs::write(&input, b"made-up-key-0123456789\r\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&input, std::fs::Permissions::from_mode(0o644)).unwrap();
            let refused = secret(
                dir.to_str().unwrap(),
                "provider",
                input.to_str().unwrap(),
                std::iter::empty(),
            )
            .unwrap_err();
            assert!(refused.contains("chmod 600"), "{refused}");
            std::fs::set_permissions(&input, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let d = dir.to_str().unwrap();
        secret(d, "provider", input.to_str().unwrap(), std::iter::empty()).unwrap();
        let file = dir.join("secrets").join("provider");
        assert_eq!(
            std::fs::read(&file).unwrap(),
            b"bramble-secret 1\nmade-up-key-0123456789\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&file), mode(&dir.join("secrets"))), (0o600, 0o700));
        }
        // A short value, a second line, a name no file may have: refused, the input never shown.
        std::fs::write(&input, b"short\n").unwrap();
        let refused =
            secret(d, "provider", input.to_str().unwrap(), std::iter::empty()).unwrap_err();
        assert!(
            refused.ends_with("a value of at least 16 bytes") && !refused.contains("short\n"),
            "{refused}"
        );
        std::fs::write(&input, b"made-up-key-0123456789\nmore\n").unwrap();
        assert!(secret(d, "provider", input.to_str().unwrap(), std::iter::empty()).is_err());
        assert!(secret(d, "../x", input.to_str().unwrap(), std::iter::empty()).is_err());
        // What was written stays as it was.
        assert_eq!(
            std::fs::read(&file).unwrap(),
            b"bramble-secret 1\nmade-up-key-0123456789\n"
        );
        secret(d, "provider", "--remove", std::iter::empty()).unwrap();
        assert!(!file.exists());
        assert_eq!(
            secret(d, "provider", "--remove", std::iter::empty()),
            Err("this box holds no secret provider".to_owned())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
