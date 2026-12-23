//! The box's leases (decision 0078): `brambled ctl <dir> lease <name> ...`, which makes, sets,
//! shows or removes one, and `brambled ctl jwks <dir>...`, the issuer's keys for the provider's
//! Console.
//!
//! A lease is a file of the box's directory, `<dir>/leases/<name>`, holding a lease's text
//! (`bramble-out-rules`): the HTTP edge device's disk `leases`, which `files.rs` serves to that
//! device alone. Of kind `federation` (`bramble-federation`) it holds the box's own federation
//! key, which the tool draws from the operating system and writes itself; no line it prints, and
//! nothing it sends, holds the private key. On Unix the file is `0600` in a directory of `0700`,
//! and a box refuses to start with one that others can read (`secrets::check`); Windows checks
//! neither (the README says so).

use std::path::{Path, PathBuf};

use bramble_federation::{KIND, Key, Settings, TOKEN_URL, jwks as keys_array};
use bramble_out_rules::{LeaseText, valid_name};

const USAGE: &str = "usage: brambled ctl <box dir> lease <name> new federation --issuer <url> \
                     [--subject <subject>], ... set organization=<uuid> rule=<fdrl_...> \
                     [account=<svac_...>] [workspace=<wrkspc_...>] [token-url=<url>], ... show, \
                     or ... --remove";

/// The directory of the box's leases.
pub(crate) fn leases(dir: &Path) -> PathBuf {
    dir.join(bramble_box::LEASES_DISK)
}

/// `brambled ctl <dir> lease <name> <verb> ...`.
pub(crate) fn lease(
    dir: &str,
    name: &str,
    verb: &str,
    rest: impl Iterator<Item = String>,
) -> Result<(), String> {
    if !valid_name(name) {
        return Err(format!(
            "{name:?}: a lease's name is a-z, 0-9 and -, a letter first, at most 32, no - last"
        ));
    }
    let dir = Path::new(dir);
    if !dir.is_dir() {
        return Err(format!("{}: no box's directory", dir.display()));
    }
    let file = leases(dir).join(name);
    let rest: Vec<String> = rest.collect();
    match verb {
        "new" => new(dir, name, &file, &rest),
        "set" => set(dir, name, &file, &rest),
        "show" if rest.is_empty() => {
            let (settings, key) = read(name, &file)?;
            show(name, &settings, &key);
            Ok(())
        }
        "--remove" if rest.is_empty() => match std::fs::remove_file(&file) {
            Ok(()) => {
                println!(
                    "lease {name} removed: a request a rule names it for is now refused. Its key \
                     is still in the issuer's keys at the provider until you leave it out there \
                     (brambled ctl jwks with the other boxes' directories prints the rest)"
                );
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(format!("this box holds no lease {name}"))
            }
            Err(e) => Err(format!("{}: {e}", file.display())),
        },
        _ => Err(USAGE.to_owned()),
    }
}

/// `new federation --issuer <url> [--subject <subject>]`: a key drawn from the operating system,
/// the text written, what `show` prints printed.
fn new(dir: &Path, name: &str, file: &Path, rest: &[String]) -> Result<(), String> {
    let Some((kind, flags)) = rest.split_first() else {
        return Err(USAGE.to_owned());
    };
    if kind != KIND {
        return Err(format!(
            "{kind}: the kinds this tool makes: {KIND} (a sign-in device's leases are its own)"
        ));
    }
    let (mut issuer, mut subject) = (None, None);
    for pair in flags.chunks(2) {
        let (flag, value) = match pair {
            [flag, value] => (flag, value.clone()),
            [flag] => return Err(format!("{flag}: a value")),
            _ => return Err(USAGE.to_owned()),
        };
        match flag.as_str() {
            "--issuer" => issuer = Some(value),
            "--subject" => subject = Some(value),
            _ => return Err(format!("{flag}: not an option of lease new ({USAGE})")),
        }
    }
    let issuer = issuer.ok_or("--issuer: the issuer's https URL, as the owner registers it")?;
    if file.exists() {
        return Err(format!(
            "this box holds a lease {name} already: show it, set its ids, or --remove it first \
             (its key may be registered at the provider)"
        ));
    }
    let key = draw()?;
    let subject = subject.unwrap_or_else(|| format!("bramble-box:{}", key.kid()));
    let settings = Settings::new(&issuer, &subject);
    write(dir, file, &settings, &key)?;
    show(name, &settings, &key);
    Ok(())
}

/// `set <key>=<value>...`: the organization, the rule, the account, the workspace or the token
/// URL; an empty value takes an optional one away. The key is kept.
fn set(dir: &Path, name: &str, file: &Path, rest: &[String]) -> Result<(), String> {
    if rest.is_empty() {
        return Err(USAGE.to_owned());
    }
    let (mut settings, key) = read(name, file)?;
    for field in rest {
        let (k, v) = field
            .split_once('=')
            .ok_or(format!("{field}: <setting>=<value> ({USAGE})"))?;
        let value = (!v.is_empty()).then(|| v.to_owned());
        match k {
            "organization" => settings.organization = value,
            "rule" => settings.rule = value,
            "account" => settings.account = value,
            "workspace" => settings.workspace = value,
            "token-url" => settings.token_url = value.unwrap_or_else(|| TOKEN_URL.to_owned()),
            _ => {
                return Err(format!(
                    "{k}: not a setting of a federation lease: organization, rule, account, \
                     workspace or token-url"
                ));
            }
        }
    }
    settings.check().map_err(|e| e.to_string())?;
    write(dir, file, &settings, &key)?;
    show(name, &settings, &key);
    match settings.complete() {
        Ok(()) => println!(
            "lease {name} complete: the box's edge asks with it at the next request a rule names it for"
        ),
        Err(e) => println!("lease {name} not complete: {e}"),
    }
    Ok(())
}

/// 32 bytes from the operating system, drawn again in the one case in 2^32 that is not a P-256
/// private key.
fn draw() -> Result<Key, String> {
    for _ in 0..8 {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)
            .map_err(|e| format!("the operating system's random bytes: {e}"))?;
        let key = Key::from_bytes(&bytes);
        bytes.fill(0);
        std::hint::black_box(&bytes);
        if let Ok(key) = key {
            return Ok(key);
        }
    }
    Err("the operating system's random bytes: eight draws that were no key".to_owned())
}

/// The settings and the key of the lease `name` in `file`.
fn read(name: &str, file: &Path) -> Result<(Settings, Key), String> {
    let mut bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("this box holds no lease {name}"));
        }
        Err(e) => return Err(format!("{}: {e}", file.display())),
    };
    let read = LeaseText::decode(&bytes)
        .map_err(|e| e.to_string())
        .and_then(|t| Settings::from_text(&t).map_err(|e| e.to_string()));
    bytes.fill(0);
    std::hint::black_box(&bytes);
    read.map_err(|e| format!("{}: {e}", file.display()))
}

/// Writes the lease's text to `file`, `0600`, its directory `0700` (Unix).
fn write(dir: &Path, file: &Path, settings: &Settings, key: &Key) -> Result<(), String> {
    let text = settings.lease_text(key).map_err(|e| e.to_string())?;
    write_text(dir, file, text)
}

/// Writes a lease's text to `file` in the edge's disk of leases, which is made `0700` on Unix,
/// the file `0600` (the sign-in's, decision 0091, as federation's).
pub(crate) fn write_text(
    dir: &Path,
    file: &Path,
    text: bramble_out_rules::LeaseText,
) -> Result<(), String> {
    let folder = leases(dir);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    let mut bytes = text.encode();
    drop(text);
    let written = std::str::from_utf8(&bytes)
        .map_err(|_| "a lease's text is ASCII".to_owned())
        .and_then(|t| {
            bramble_native_host::meet::replace_private(file, t)
                .map_err(|e| format!("{}: {e}", file.display()))
        });
    bytes.fill(0);
    std::hint::black_box(&bytes);
    written
}

/// What a lease says that is no secret: its settings, its key id and its public key.
fn show(name: &str, settings: &Settings, key: &Key) {
    let unset = |v: &Option<String>| v.clone().unwrap_or_else(|| "(not set)".to_owned());
    println!("lease {name} kind={KIND}");
    println!("issuer={}", settings.issuer);
    println!("subject={}", settings.subject);
    println!("organization={}", unset(&settings.organization));
    println!("rule={}", unset(&settings.rule));
    if let Some(a) = &settings.account {
        println!("account={a}");
    }
    if let Some(w) = &settings.workspace {
        println!("workspace={w}");
    }
    if settings.token_url != TOKEN_URL {
        println!("token-url={}", settings.token_url);
    }
    println!("kid={}", key.kid());
    println!("jwk={}", key.jwk());
}

/// `brambled ctl jwks <dir>...`: the `keys` array of every federation lease in these boxes'
/// directories, in the order given (a directory's leases by name), each key once; for the
/// issuer's inline keys in the provider's Console, which an update replaces whole.
pub(crate) fn jwks(dirs: impl Iterator<Item = String>) -> Result<(), String> {
    let mut keys: Vec<Key> = Vec::new();
    let mut any_dir = false;
    for dir in dirs {
        any_dir = true;
        let folder = leases(Path::new(&dir));
        let mut names: Vec<String> = match std::fs::read_dir(&folder) {
            Ok(entries) => entries
                .flatten()
                .filter_map(|e| e.file_name().to_str().map(str::to_owned))
                .filter(|n| valid_name(n))
                .collect(),
            Err(_) => Vec::new(),
        };
        names.sort();
        let mut found = false;
        for name in names {
            let file = folder.join(&name);
            let mut bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let text = LeaseText::decode(&bytes);
            bytes.fill(0);
            std::hint::black_box(&bytes);
            let Ok(text) = text else {
                return Err(format!("{}: not a lease's text", file.display()));
            };
            if text.kind() != KIND {
                continue;
            }
            let (_, key) =
                Settings::from_text(&text).map_err(|e| format!("{}: {e}", file.display()))?;
            found = true;
            if keys.iter().all(|k| k.kid() != key.kid()) {
                keys.push(key);
            }
        }
        if !found {
            return Err(format!(
                "{dir}: no federation lease (brambled ctl {dir} lease <name> new federation \
                 --issuer <url>)"
            ));
        }
    }
    if !any_dir {
        return Err("usage: brambled ctl jwks <box dir>...".to_owned());
    }
    let refs: Vec<&Key> = keys.iter().collect();
    println!("{}", keys_array(&refs));
    Ok(())
}

/// Whether a lease's text makes a machine as the edge would: for a check of what the tool wrote.
#[cfg(test)]
fn usable(file: &Path) -> bool {
    std::fs::read(file)
        .ok()
        .and_then(|b| LeaseText::decode(&b).ok())
        .is_some_and(|t| bramble_federation::Federation::from_text(&t).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> impl Iterator<Item = String> {
        s.split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn a_lease_made_set_shown_and_removed() {
        let dir = std::env::temp_dir().join(format!("brambled-lease-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.to_str().unwrap();
        let file = dir.join("leases").join("anthropic");
        // Refused: no issuer, another kind, a name no file may have.
        assert!(lease(d, "anthropic", "new", args("federation")).is_err());
        assert!(
            lease(
                d,
                "anthropic",
                "new",
                args("sign-in --issuer https://i.example")
            )
            .is_err()
        );
        assert!(
            lease(
                d,
                "../x",
                "new",
                args("federation --issuer https://i.example")
            )
            .is_err()
        );
        lease(
            d,
            "anthropic",
            "new",
            args("federation --issuer https://bramble.invalid/owner/0123abcd"),
        )
        .unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with(
            "bramble-lease 1 federation\nissuer=https://bramble.invalid/owner/0123abcd\nsubject=bramble-box:"
        ));
        assert!(!usable(&file), "no organization or rule yet");
        // Made once: a second `new` leaves the key as it was.
        assert!(
            lease(
                d,
                "anthropic",
                "new",
                args("federation --issuer https://i.example")
            )
            .is_err()
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        // Set: refused naming the field, and nothing written; then set, the key kept.
        let refused = lease(d, "anthropic", "set", args("rule=rule-1")).unwrap_err();
        assert!(refused.starts_with("rule: "), "{refused}");
        assert!(lease(d, "anthropic", "set", args("colour=green")).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        lease(
            d,
            "anthropic",
            "set",
            args("organization=00000000-0000-4000-8000-000000000000 rule=fdrl_madeup token-url=https://198.51.100.1:4443/v1/oauth/token"),
        )
        .unwrap();
        assert!(usable(&file));
        let after = std::fs::read_to_string(&file).unwrap();
        let key_line = |t: &str| t.lines().last().unwrap().to_owned();
        assert_eq!(key_line(&after), key_line(&text));
        assert!(after.contains("\ntoken-url=https://198.51.100.1:4443/v1/oauth/token\n"));
        lease(d, "anthropic", "set", args("token-url=")).unwrap();
        assert!(
            !std::fs::read_to_string(&file)
                .unwrap()
                .contains("token-url")
        );
        lease(d, "anthropic", "show", args("")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&file), mode(&dir.join("leases"))), (0o600, 0o700));
        }
        // The issuer's keys: this box's, once, even given twice.
        jwks(args(&format!("{d} {d}"))).unwrap();
        assert!(jwks(args("")).is_err());
        lease(d, "anthropic", "--remove", args("")).unwrap();
        assert_eq!(
            lease(d, "anthropic", "--remove", args("")),
            Err("this box holds no lease anthropic".to_owned())
        );
        assert!(jwks(args(d)).unwrap_err().contains("no federation lease"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
