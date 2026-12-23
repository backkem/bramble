//! The box's sign-in device (decision 0091): `--sign-in`, which declares it, and the owner's
//! `brambled ctl <dir> sign-in <lease>`, which signs in through it.
//!
//! `--sign-in sha256:<hex>` names the device's image, which the owner put into the store
//! (`ctl image`): the node reads it from there, starts the device through its fabric and writes
//! its one out rule, a tunnel to the host `--sign-in-host <host>:<port>` names, which it needs:
//! no host is assumed. The host serves the device its own disk, `<dir>/sign-in/` (`files`), and
//! nothing else of it. `--roots` adds an authority to what the device trusts, as it does to the
//! edge's client (a check's stand-in).
//!
//! `ctl <dir> sign-in <lease>` types `sign-in <lease>` to the box; the node asks its device, which
//! answers the URL to open. The tool prints it, reads the code the
//! owner pastes on standard input, types `sign-in <lease> code <code>`, prints the device's words,
//! and once signed in writes the lease's text to the edge's disk (`<dir>/leases/<lease>`, no
//! secret in it). `--remove` signs out and removes that text. No token passes this process; the
//! code passes it once, on its way to the device, and is printed nowhere.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::time::Duration;

use bramble_sign_in_lease::Settings;

/// How long the tool waits for each answer of the box: the device starts its tool for a
/// sign-in, and exchanges the code through the tunnel.
const ANSWER_TIME: Duration = Duration::from_secs(330);

/// `--sign-in`'s value: an image by reference, `sha256:` and 64 hexadecimal digits in lower case.
pub(crate) fn image(value: &str) -> Result<String, String> {
    value
        .strip_prefix("sha256:")
        .filter(|h| {
            h.len() == 64
                && h.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .map(|_| value.to_owned())
        .ok_or_else(|| {
            "--sign-in: the sign-in device's image by its hash, sha256:<64 hex digits> \
             (what `brambled ctl <dir> image` prints)"
                .to_owned()
        })
}

/// `--sign-in-host`'s value: a host and port a tunnel rule may name.
pub(crate) fn host(value: &str) -> Result<String, String> {
    let rule = format!("out-rule 4 from=169.254.1.5 to=tunnel://{value} cap=60");
    bramble_out_rules::Rule::decode(&rule)
        .map(|_| value.to_owned())
        .map_err(|e| format!("--sign-in-host: a host and port, like relay.test:8443: {e}"))
}

/// The device `bramble-box` wires: its image, its tunnel's host, and the roots it trusts beside its
/// image's.
pub(crate) fn device(image: String, host: String, roots: Option<&str>) -> bramble_box::SignIn {
    let mut settings = Vec::new();
    if let Some(r) = roots {
        settings.push(("app.bramble-sign-in.roots".to_owned(), r.to_owned()));
    }
    bramble_box::SignIn {
        image,
        host,
        settings,
    }
}

/// The value of `key` in a reply line, its `\xNN` escapes undone.
fn field(line: &str, key: &str) -> Option<String> {
    let raw = line
        .split(' ')
        .find_map(|w| w.strip_prefix(key).and_then(|r| r.strip_prefix('=')))?;
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let escaped = bytes
            .get(i..i + 4)
            .filter(|e| e.starts_with(b"\\x"))
            .and_then(|e| std::str::from_utf8(e.get(2..)?).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match escaped {
            Some(v) => {
                out.push(v);
                i += 4;
            }
            None => {
                out.push(b);
                i += 1;
            }
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// `brambled ctl <dir> sign-in <lease> [--workspace <id>] [--remove]`.
pub(crate) fn ctl(
    dir: &str,
    lease: &str,
    mut rest: impl Iterator<Item = String>,
) -> Result<(), String> {
    let usage = "usage: brambled ctl <box dir> sign-in <lease> [--workspace <id>] [--remove]";
    let (mut workspace, mut remove) = (None, false);
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--workspace" => workspace = Some(rest.next().ok_or(usage)?),
            "--remove" => remove = true,
            _ => return Err(usage.to_owned()),
        }
    }
    if !bramble_sign_in_lease::valid_profile(lease) {
        return Err(format!(
            "{lease}: not a lease's name (a-z first, then a-z, 0-9 and -)"
        ));
    }
    if workspace
        .as_deref()
        .is_some_and(|w| !bramble_sign_in_lease::valid_workspace(w))
        || (remove && workspace.is_some())
    {
        return Err(usage.to_owned());
    }
    let dir = Path::new(dir);
    let stream = crate::ctl::connect(dir)?;
    stream
        .set_read_timeout(Some(ANSWER_TIME))
        .map_err(|e| format!("the connection: {e}"))?;
    let mut writer = stream
        .try_clone()
        .map_err(|e| format!("the connection: {e}"))?;
    let mut lines = BufReader::new(stream).lines();
    let mut answer = || -> Result<String, String> {
        for line in lines.by_ref() {
            let line = line.map_err(|e| format!("waiting for the box: {e}"))?;
            if line == "host ctl refused" {
                return Err("the box refused the token".to_owned());
            }
            if line.starts_with("reply command=sign-in ") || line.starts_with("error ") {
                return Ok(line);
            }
        }
        Err("the box closed before it answered".to_owned())
    };
    let refused = |line: &str| {
        let said = field(line, "said")
            .or_else(|| field(line, "why"))
            .unwrap_or_default();
        format!(
            "the sign-in device refused ({}): {}",
            field(line, "refused").unwrap_or_else(|| line.to_owned()),
            said.trim_end()
        )
    };
    let lease_file = crate::leases::leases(dir).join(lease);

    if remove {
        writeln!(writer, "sign-in {lease} remove").map_err(|e| format!("typing: {e}"))?;
        let line = answer()?;
        if field(&line, "removed").as_deref() != Some("yes") {
            return Err(refused(&line));
        }
        print!("{}", field(&line, "said").unwrap_or_default());
        match std::fs::remove_file(&lease_file) {
            Ok(()) => println!("removed the sign-in {lease} and {}", lease_file.display()),
            Err(_) => println!("removed the sign-in {lease}"),
        }
        return Ok(());
    }

    let ask = match &workspace {
        Some(w) => format!("sign-in {lease} workspace {w}"),
        None => format!("sign-in {lease}"),
    };
    writeln!(writer, "{ask}").map_err(|e| format!("typing: {e}"))?;
    let line = answer()?;
    let Some(url) = field(&line, "url") else {
        return Err(refused(&line));
    };
    println!("Open this in your browser, sign in, and paste the code the page shows:");
    println!();
    println!("  {url}");
    println!();
    print!("Code: ");
    let _ = std::io::stdout().flush();
    let mut code = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut code)
        .map_err(|e| format!("reading the code: {e}"))?;
    let typed = code.trim().to_owned();
    // Best effort: the code is good once, and only with what the device keeps.
    code.clear();
    if !bramble_sign_in_lease::valid_code(&typed) {
        return Err("not a code: the code the provider's page shows, with no space".to_owned());
    }
    writeln!(writer, "sign-in {lease} code {typed}").map_err(|e| format!("typing: {e}"))?;
    drop(typed);
    let line = answer()?;
    let _ = writer.shutdown(std::net::Shutdown::Write);
    if field(&line, "signed-in").as_deref() != Some("yes") {
        return Err(refused(&line));
    }
    print!("{}", field(&line, "said").unwrap_or_default());
    // The lease's text, for the edge: the profile, and the host the device's tunnel reaches.
    let host = field(&line, "for").unwrap_or_default();
    let settings = Settings::new(lease, &host).map_err(|e| format!("the lease {lease}: {e}"))?;
    let text = settings
        .lease_text()
        .map_err(|e| format!("the lease {lease}: {e}"))?;
    crate::leases::write_text(dir, &lease_file, text)?;
    println!(
        "signed in: {} written; a rule with lease={lease} now puts the sign-in's token on",
        lease_file.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flags_values() {
        let hash = "ab".repeat(32);
        assert!(image(&format!("sha256:{hash}")).is_ok());
        for bad in ["", "sha256:", "ab", &format!("sha256:{}", "AB".repeat(32))] {
            assert!(image(bad).is_err(), "{bad}");
        }
        assert!(host("relay.test:8443").is_ok());
        assert!(host("198.51.100.1:8443").is_ok());
        assert!(host("relay.test").is_err());
        let d = device(format!("sha256:{hash}"), "api.example:443".into(), None);
        assert_eq!(d.host, "api.example:443");
        assert!(d.settings.is_empty());
        let d = device(
            format!("sha256:{hash}"),
            "198.51.100.1:8443".into(),
            Some("-----BEGIN CERTIFICATE-----"),
        );
        assert_eq!(
            d.settings,
            [(
                "app.bramble-sign-in.roots".to_owned(),
                "-----BEGIN CERTIFICATE-----".to_owned()
            )]
        );
    }

    #[test]
    fn a_reply_s_fields() {
        let line = "reply command=sign-in lease=a signed-in=yes for=h:1 said=Logged\\x20in\\x0a";
        assert_eq!(field(line, "said").as_deref(), Some("Logged in\n"));
        assert_eq!(field(line, "for").as_deref(), Some("h:1"));
        assert_eq!(field(line, "url"), None);
    }
}
