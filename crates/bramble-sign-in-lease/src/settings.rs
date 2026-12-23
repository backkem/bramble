//! The lease's text: which sign-in of the device, and the host its token is for.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use core::net::Ipv4Addr;

use bramble_out_rules::{LeaseText, LeaseTextError, valid_name};

/// The kind's name in a lease's text.
pub const KIND: &str = "sign-in";
/// The sign-in device's address on the box's system segment: the box's layout, as the node's,
/// the meeting device's and the edge device's are (`bramble-box`).
pub const DEVICE: Ipv4Addr = Ipv4Addr::new(169, 254, 1, 5);

/// A lease of kind `sign-in`: its text is `bramble-lease 1 sign-in`, then `profile=<name>` (the
/// sign-in's name in the device, named as a secret is), then `host=<name>[:<port>]`, the host the
/// token is for, the name in lower case and a port of 1 to 65535 without a leading zero, written
/// only when it is not 443. Both are always there: no host is assumed. It holds no secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The sign-in's name in the device: the `--profile` of its runs.
    pub profile: String,
    /// The host its token goes to, in lower case.
    pub host: String,
    /// That host's port.
    pub port: u16,
}

/// Why a lease's text is not one of this kind. Its words never hold a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingsError {
    /// Not a lease's text at all.
    Text(LeaseTextError),
    /// A text of another kind.
    NotSignIn,
    /// A setting missing, unknown, out of order, or not of its form: its key.
    Field(&'static str),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::Text(e) => write!(f, "{e}"),
            SettingsError::NotSignIn => f.write_str("not a lease of kind sign-in"),
            SettingsError::Field("profile") => {
                f.write_str("profile=<name> first: a-z first, then a-z, 0-9 and -, not ending in -")
            }
            SettingsError::Field("host") => f.write_str(
                "host=<name>[:<port>] after the profile, the host the token is for (none is \
                 assumed): the name in lower case, the port 1 to 65535",
            ),
            SettingsError::Field(key) => {
                write!(f, "{key}: not a setting of a sign-in (profile, host)")
            }
        }
    }
}

/// `<name>[:<port>]`: a host name of lower-case letters, digits, `-` and `.`, and a port.
fn host_port(text: &str) -> Option<(String, u16)> {
    let (name, port) = match text.split_once(':') {
        Some((n, p)) => {
            let port: u16 = p.parse().ok().filter(|p| *p != 0)?;
            if port.to_string() != p {
                return None;
            }
            (n, port)
        }
        None => (text, 443),
    };
    let fine = !name.is_empty()
        && name.len() <= 253
        && !name.starts_with(['.', '-'])
        && !name.ends_with(['.', '-'])
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.');
    fine.then(|| (name.to_string(), port))
}

impl Settings {
    /// A sign-in named `profile`, its token for `host` (`<name>[:<port>]`, 443 when no port is
    /// given).
    pub fn new(profile: &str, host: &str) -> Result<Settings, SettingsError> {
        if !valid_name(profile) {
            return Err(SettingsError::Field("profile"));
        }
        let (host, port) = host_port(host).ok_or(SettingsError::Field("host"))?;
        Ok(Settings {
            profile: profile.into(),
            host,
            port,
        })
    }

    /// The settings of a lease's text of this kind; anything else is refused.
    pub fn from_text(text: &LeaseText) -> Result<Settings, SettingsError> {
        if text.kind() != KIND {
            return Err(SettingsError::NotSignIn);
        }
        let settings = text.settings();
        let mut it = settings.iter();
        let profile = match it.next() {
            Some((k, v)) if k == "profile" => v,
            Some(_) | None => return Err(SettingsError::Field("profile")),
        };
        let s = match it.next() {
            // A text without the host is refused: no host is assumed.
            None => return Err(SettingsError::Field("host")),
            Some((k, v)) if k == "host" => {
                let s = Settings::new(profile, v)?;
                // One text per lease: the port 443 is not written.
                if v.ends_with(":443") {
                    return Err(SettingsError::Field("host"));
                }
                s
            }
            Some(_) => return Err(SettingsError::Field("unknown")),
        };
        if it.next().is_some() {
            return Err(SettingsError::Field("unknown"));
        }
        Ok(s)
    }

    /// The lease's text, canonical: what [`Settings::from_text`] reads back.
    pub fn lease_text(&self) -> Result<LeaseText, SettingsError> {
        let host = if self.port == 443 {
            self.host.clone()
        } else {
            alloc::format!("{}:{}", self.host, self.port)
        };
        let settings: Vec<(&str, &str)> =
            alloc::vec![("profile", self.profile.as_str()), ("host", host.as_str())];
        LeaseText::new(KIND, &settings).map_err(SettingsError::Text)
    }
}
