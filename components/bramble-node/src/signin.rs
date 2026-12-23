//! The box's sign-in device, as its node sees it (decision 0091): its settings, the one out rule
//! the node writes for it, and the owner's `sign-in` command, which the node passes to the device.
//!
//! ```text
//! sign-in <lease> [workspace <id>]   the device starts a sign-in: `reply ... url=<authorize URL>`
//! sign-in <lease> code <code>        the code the owner pasted: `reply ... signed-in=yes said=...`
//! sign-in <lease> remove             the sign-in revoked, its files removed: `reply ... removed=yes`
//! ```
//!
//! The node asks the device on its system segment, from its own address there, which is the one
//! the device's sign-in endpoint takes; the device answers the tool's words. The URL passes the
//! node in its reply (a client id, a challenge and a state: nothing that signs anyone in); the code
//! passes it in the command, good once and only with the verifier the device keeps, and is in no
//! line. No token passes the node.

use std::net::{IpAddr, SocketAddr};

use bramble_apps::ImageRef;
use bramble_sign_in_lease::{Call, DEVICE, PORT};

use crate::lines::event_line;

/// The cap of the device's tunnel rule: sign-ins and refreshes an hour.
pub const TUNNEL_CAP: u32 = 60;

/// The box's sign-in device: its image by reference and its tunnel's rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// The device's image, one object of the store.
    pub image: ImageRef,
    /// The host and port its tunnel goes to (`api.example:443`).
    pub host: String,
    /// The one out rule the node writes for it: `out-rule 4 from=169.254.1.5
    /// to=tunnel://<host>:<port> cap=60`.
    pub rule: bramble_out_rules::Rule,
}

impl Device {
    /// The device of the config value `sha256:<hex> <host>:<port>`, or why not.
    pub fn parse(value: &str) -> Result<Device, String> {
        let form = "the device's image by reference and its tunnel's host and port, like \
                    sha256:<64 hex digits> api.example:443";
        let mut words = value.split(' ');
        let (Some(image), Some(host), None) = (words.next(), words.next(), words.next()) else {
            return Err(form.to_owned());
        };
        let image = ImageRef::parse(image).ok_or_else(|| form.to_owned())?;
        let text = format!("out-rule 4 from={DEVICE} to=tunnel://{host} cap={TUNNEL_CAP}");
        let rule = bramble_out_rules::Rule::decode(&text).map_err(|e| format!("{form}: {e}"))?;
        Ok(Device {
            image,
            host: host.to_owned(),
            rule,
        })
    }

    /// Where the node reaches the device.
    pub fn at(&self) -> SocketAddr {
        SocketAddr::new(IpAddr::V4(DEVICE), PORT)
    }
}

/// The call the command words `sign-in <lease> ...` make, or why they make none.
pub(crate) fn command(words: &[&str]) -> Result<Call, String> {
    let usage = "sign-in <lease> [workspace <id>] | sign-in <lease> code <code> | \
                 sign-in <lease> remove";
    let profile = match words.get(1) {
        Some(p) if bramble_sign_in_lease::valid_profile(p) => (*p).to_owned(),
        Some(p) => return Err(format!("{p}: not a lease's name; {usage}")),
        None => return Err(usage.to_owned()),
    };
    match words.get(2..).unwrap_or_default() {
        [] => Ok(Call::SignIn {
            profile,
            workspace: None,
        }),
        ["workspace", id] if bramble_sign_in_lease::valid_workspace(id) => Ok(Call::SignIn {
            profile,
            workspace: Some((*id).to_owned()),
        }),
        ["workspace", _] => Err("workspace: 1 to 128 of A-Z, a-z, 0-9, _ and -".to_owned()),
        ["code", code] if bramble_sign_in_lease::valid_code(code) => Ok(Call::Code {
            profile,
            code: (*code).to_owned(),
        }),
        // The words of a refused code never repeat it.
        ["code", _] => Err("code: the code the provider's page shows, with no space".to_owned()),
        ["remove"] => Ok(Call::SignOut { profile }),
        _ => Err(usage.to_owned()),
    }
}

/// The reply line to `call`, from the device's answer (its status and body) or why there was
/// none. A code is never in it; the device's words are, escaped as every value is.
pub(crate) fn reply(call: &Call, host: &str, answered: Result<(u16, Vec<u8>), String>) -> String {
    let mut fields = vec![
        ("command", "sign-in".to_owned()),
        ("lease", call.profile().to_owned()),
    ];
    match answered {
        Ok((200, body)) => {
            let text = String::from_utf8_lossy(&body);
            match call {
                Call::SignIn { .. } => fields.push(("url", text.trim_end().to_owned())),
                Call::Code { code, .. } => {
                    fields.push(("signed-in", "yes".to_owned()));
                    fields.push(("for", host.to_owned()));
                    fields.push(("said", text.replace(code.as_str(), "")));
                }
                _ => {
                    fields.push(("removed", "yes".to_owned()));
                    fields.push(("said", text.into_owned()));
                }
            }
        }
        Ok((status, body)) => {
            let mut text = String::from_utf8_lossy(&body).into_owned();
            if let Call::Code { code, .. } = call {
                text = text.replace(code.as_str(), "");
            }
            fields.push(("refused", status.to_string()));
            fields.push(("said", text));
        }
        Err(why) => {
            fields.push(("refused", "unanswered".to_owned()));
            fields.push(("why", why));
        }
    }
    event_line("reply", &fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> String {
        format!("sha256:{}", "ab".repeat(32))
    }

    #[test]
    fn the_device_and_its_rule() {
        let d = Device::parse(&format!("{} api.example:443", image())).unwrap();
        assert_eq!(
            d.rule.encode(),
            "out-rule 4 from=169.254.1.5 to=tunnel://api.example:443 cap=60"
        );
        assert_eq!(d.at(), "169.254.1.5:8080".parse().unwrap());
        for bad in [
            "api.example:443".to_owned(),
            format!("{} api.example", image()),
            "sha256:ab api.example:443".to_owned(),
            format!("{} api.example:443 more", image()),
        ] {
            assert!(Device::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_command_and_its_calls() {
        assert_eq!(
            command(&["sign-in", "provider"]),
            Ok(Call::SignIn {
                profile: "provider".into(),
                workspace: None
            })
        );
        assert_eq!(
            command(&["sign-in", "provider", "workspace", "wrkspc_01"]),
            Ok(Call::SignIn {
                profile: "provider".into(),
                workspace: Some("wrkspc_01".into())
            })
        );
        assert_eq!(
            command(&["sign-in", "provider", "remove"]),
            Ok(Call::SignOut {
                profile: "provider".into()
            })
        );
        assert!(command(&["sign-in"]).is_err());
        assert!(command(&["sign-in", "Provider"]).is_err());
        assert!(command(&["sign-in", "a", "workspace", "a/b"]).is_err());
        let refused = command(&["sign-in", "a", "code", "\u{7f}made-up"]).unwrap_err();
        assert!(!refused.contains("made-up"));
    }

    #[test]
    fn a_reply_never_holds_the_code() {
        let call = Call::Code {
            profile: "provider".into(),
            code: "made-up-code#state".into(),
        };
        let line = reply(
            &call,
            "api.example:443",
            Ok((200, b"made-up-code#state\nLogged in\n".to_vec())),
        );
        assert!(line.starts_with("reply command=sign-in lease=provider signed-in=yes"));
        assert!(!line.contains("made-up-code"));
        let line = reply(
            &call,
            "h:1",
            Ok((502, b"made-up-code#state refused".to_vec())),
        );
        assert!(line.contains("refused=502") && !line.contains("made-up-code"));
        let start = Call::SignIn {
            profile: "provider".into(),
            workspace: None,
        };
        let line = reply(
            &start,
            "h:1",
            Ok((200, b"https://x.example/oauth/authorize?a=b\n".to_vec())),
        );
        assert_eq!(
            line,
            "reply command=sign-in lease=provider url=https://x.example/oauth/authorize?a=b\n"
        );
        let line = reply(&start, "h:1", Err("no answer".into()));
        assert!(line.contains("refused=unanswered why=no\\x20answer"));
    }
}
