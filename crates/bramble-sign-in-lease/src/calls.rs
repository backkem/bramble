//! The sign-in device's calls (decision 0091, sections 3 and 4): what its two callers may ask,
//! as a method, a path and a body, read by the device and written by its callers in one form.
//!
//! The box's HTTP edge device asks for a lease (`POST /lease/<profile>`, answered as
//! [`Answer`](crate::Answer) says). The box's node asks, for its owner, for a sign-in: `POST
//! /sign-in/<profile>` (its body empty or `workspace=<id>`, answered the authorize URL), `POST
//! /sign-in/<profile>/code` (its body the code the owner pasted, answered the tool's words), and
//! `DELETE /sign-in/<profile>` (the sign-in revoked and its files removed).

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::answer::LEASE_PATH;

/// The path of the node's calls, before the profile's name.
pub const SIGN_IN_PATH: &str = "/sign-in/";
/// The longest workspace id a sign-in may name.
pub const MAX_WORKSPACE: usize = 128;
/// The longest code the owner pastes (`code#state`).
pub const MAX_CODE: usize = 1_024;

/// The words of the device's answers to its node, beside [`words`](crate::words)' to its edge:
/// each the whole body of an answer, with a line break.
pub mod node_words {
    /// No sign-in waits for a code for the profile (`409`).
    pub const NOT_WAITING: &str = "no-sign-in-waiting";
    /// The caller is not the one this endpoint takes (`403`).
    pub const NOT_YOURS: &str = "not-yours";
    /// The profile is not a lease's name (`400`).
    pub const BAD_PROFILE: &str = "bad-profile";
    /// The code is empty, too long, or holds a space or a control character (`400`).
    pub const BAD_CODE: &str = "bad-code";
    /// The body names no workspace a sign-in may name (`400`).
    pub const BAD_WORKSPACE: &str = "bad-workspace";
    /// The request is not one the device takes in this form (`400`).
    pub const BAD_REQUEST: &str = "bad-request";
    /// The path names no call (`404`).
    pub const NO_SUCH_CALL: &str = "no-such-call";
    /// The path's call is not made with this method (`405`).
    pub const METHOD: &str = "method";
}

/// Whether `profile` may name a sign-in: as a lease's name
/// ([`bramble_out_rules::valid_name`]), so that the lease and the profile are one name.
pub fn valid_profile(profile: &str) -> bool {
    bramble_out_rules::valid_name(profile)
}

/// Whether `id` may be a workspace's id: 1 to [`MAX_WORKSPACE`] of `A`-`Z`, `a`-`z`, `0`-`9`,
/// `_` and `-`.
pub fn valid_workspace(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_WORKSPACE
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Whether `code` may be typed to the tool: 1 to [`MAX_CODE`] printable ASCII characters, no
/// space. Nothing else reaches the tool's terminal, so no control character (an interrupt, a line
/// edit) can.
pub fn valid_code(code: &str) -> bool {
    !code.is_empty() && code.len() <= MAX_CODE && code.bytes().all(|b| b.is_ascii_graphic())
}

/// Who may make a call: each endpoint takes connections from one address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Caller {
    /// The box's HTTP edge device, for a lease.
    Edge,
    /// The box's node, for a sign-in.
    Node,
}

/// A call the device takes. Its `Debug` never shows a code.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Call {
    /// `POST /lease/<profile>`: the access token and its end.
    Lease {
        /// The profile.
        profile: String,
    },
    /// `POST /sign-in/<profile>`, its body empty or `workspace=<id>`: start a sign-in, answer
    /// the authorize URL.
    SignIn {
        /// The profile.
        profile: String,
        /// The workspace the sign-in is bound to, if the body names one.
        workspace: Option<String>,
    },
    /// `POST /sign-in/<profile>/code`, its body the code: type it to the waiting sign-in, answer
    /// the tool's words.
    Code {
        /// The profile.
        profile: String,
        /// The code, as the provider's page shows it.
        code: String,
    },
    /// `DELETE /sign-in/<profile>`: revoke the sign-in and remove its files.
    SignOut {
        /// The profile.
        profile: String,
    },
}

impl fmt::Debug for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Call::Lease { profile } => write!(f, "Lease({profile})"),
            Call::SignIn { profile, workspace } => write!(f, "SignIn({profile}, {workspace:?})"),
            Call::Code { profile, .. } => write!(f, "Code({profile}, <hidden>)"),
            Call::SignOut { profile } => write!(f, "SignOut({profile})"),
        }
    }
}

/// Why a call was not taken: its answer's status and its one word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallRefused {
    /// The HTTP status.
    pub status: u16,
    /// The answer's body, one word of [`node_words`].
    pub word: &'static str,
}

const fn refused(status: u16, word: &'static str) -> CallRefused {
    CallRefused { status, word }
}

impl Call {
    /// The call a request makes, from its method, its path (origin form) and its body. One form
    /// each: the body's one line break, if any, is its last byte.
    pub fn parse(method: &str, path: &str, body: &[u8]) -> Result<Call, CallRefused> {
        use node_words::*;
        let body = core::str::from_utf8(body).map_err(|_| refused(400, BAD_REQUEST))?;
        let body = body.strip_suffix('\n').unwrap_or(body);
        if body.contains('\n') {
            return Err(refused(400, BAD_REQUEST));
        }
        let profile = |p: &str| {
            if valid_profile(p) {
                Ok(p.to_owned())
            } else {
                Err(refused(400, BAD_PROFILE))
            }
        };
        let empty = |body: &str| {
            if body.is_empty() {
                Ok(())
            } else {
                Err(refused(400, BAD_REQUEST))
            }
        };
        if let Some(rest) = path.strip_prefix(LEASE_PATH) {
            if method != "POST" {
                return Err(refused(405, METHOD));
            }
            empty(body)?;
            return Ok(Call::Lease {
                profile: profile(rest)?,
            });
        }
        let Some(rest) = path.strip_prefix(SIGN_IN_PATH) else {
            return Err(refused(404, NO_SUCH_CALL));
        };
        match (method, rest.strip_suffix("/code")) {
            ("POST", Some(p)) => {
                let profile = profile(p)?;
                if !valid_code(body) {
                    return Err(refused(400, BAD_CODE));
                }
                Ok(Call::Code {
                    profile,
                    code: body.to_owned(),
                })
            }
            ("POST", None) => {
                let profile = profile(rest)?;
                let workspace = match body {
                    "" => None,
                    b => match b.strip_prefix("workspace=") {
                        Some(w) if valid_workspace(w) => Some(w.to_owned()),
                        _ => return Err(refused(400, BAD_WORKSPACE)),
                    },
                };
                Ok(Call::SignIn { profile, workspace })
            }
            ("DELETE", None) => {
                empty(body)?;
                Ok(Call::SignOut {
                    profile: profile(rest)?,
                })
            }
            _ => Err(refused(405, METHOD)),
        }
    }

    /// The request that makes the call: its method, its path and its body, as [`Call::parse`]
    /// reads them.
    pub fn request(&self) -> (&'static str, String, Vec<u8>) {
        let line = |s: &str| {
            let mut b = s.as_bytes().to_vec();
            b.push(b'\n');
            b
        };
        match self {
            Call::Lease { profile } => {
                ("POST", alloc::format!("{LEASE_PATH}{profile}"), Vec::new())
            }
            Call::SignIn { profile, workspace } => (
                "POST",
                alloc::format!("{SIGN_IN_PATH}{profile}"),
                workspace
                    .as_deref()
                    .map(|w| line(&alloc::format!("workspace={w}")))
                    .unwrap_or_default(),
            ),
            Call::Code { profile, code } => (
                "POST",
                alloc::format!("{SIGN_IN_PATH}{profile}/code"),
                line(code),
            ),
            Call::SignOut { profile } => (
                "DELETE",
                alloc::format!("{SIGN_IN_PATH}{profile}"),
                Vec::new(),
            ),
        }
    }

    /// The profile the call is for.
    pub fn profile(&self) -> &str {
        match self {
            Call::Lease { profile }
            | Call::SignIn { profile, .. }
            | Call::Code { profile, .. }
            | Call::SignOut { profile } => profile,
        }
    }

    /// Who may make it.
    pub fn caller(&self) -> Caller {
        match self {
            Call::Lease { .. } => Caller::Edge,
            Call::SignIn { .. } | Call::Code { .. } | Call::SignOut { .. } => Caller::Node,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(method: &str, path: &str, body: &str) -> Result<Call, (u16, &'static str)> {
        Call::parse(method, path, body.as_bytes()).map_err(|r| (r.status, r.word))
    }

    #[test]
    fn the_calls_and_their_callers() {
        assert_eq!(
            call("POST", "/lease/provider", ""),
            Ok(Call::Lease {
                profile: "provider".into()
            })
        );
        assert_eq!(
            call("POST", "/sign-in/provider", "workspace=w-1\n"),
            Ok(Call::SignIn {
                profile: "provider".into(),
                workspace: Some("w-1".into())
            })
        );
        assert_eq!(
            call("POST", "/sign-in/provider/code", "abc#xyz\n"),
            Ok(Call::Code {
                profile: "provider".into(),
                code: "abc#xyz".into()
            })
        );
        assert_eq!(
            call("DELETE", "/sign-in/provider", ""),
            Ok(Call::SignOut {
                profile: "provider".into()
            })
        );
        assert_eq!(
            call("POST", "/lease/a", "").map(|c| c.caller()),
            Ok(Caller::Edge)
        );
        assert_eq!(
            call("DELETE", "/sign-in/a", "").map(|c| c.caller()),
            Ok(Caller::Node)
        );
    }

    #[test]
    fn what_is_refused() {
        assert_eq!(call("GET", "/lease/a", ""), Err((405, "method")));
        assert_eq!(call("POST", "/lease/A", ""), Err((400, "bad-profile")));
        assert_eq!(call("POST", "/lease/a/../b", ""), Err((400, "bad-profile")));
        assert_eq!(call("POST", "/lease/", ""), Err((400, "bad-profile")));
        assert_eq!(call("POST", "/lease/a", "x"), Err((400, "bad-request")));
        assert_eq!(call("POST", "/other", ""), Err((404, "no-such-call")));
        assert_eq!(
            call("POST", "/sign-in/a/code", "a b"),
            Err((400, "bad-code"))
        );
        // A control character (an interrupt, a line kill) never reaches the terminal.
        assert_eq!(
            call("POST", "/sign-in/a/code", "a\u{3}b"),
            Err((400, "bad-code"))
        );
        assert_eq!(
            call("POST", "/sign-in/a/code", "a\n\n"),
            Err((400, "bad-request"))
        );
        assert_eq!(
            call("POST", "/sign-in/a", "workspace=a b"),
            Err((400, "bad-workspace"))
        );
        assert_eq!(
            call("POST", "/sign-in/a", "scope=x"),
            Err((400, "bad-workspace"))
        );
        assert_eq!(call("PUT", "/sign-in/a", ""), Err((405, "method")));
        assert_eq!(call("DELETE", "/sign-in/a/code", ""), Err((405, "method")));
        assert_eq!(
            Call::parse("POST", "/lease/a", &[0xff]).map_err(|r| r.word),
            Err("bad-request")
        );
    }

    #[test]
    fn a_code_is_never_shown() {
        let c = Call::Code {
            profile: "a".into(),
            code: "secret-code#state".into(),
        };
        assert!(!alloc::format!("{c:?}").contains("secret-code"));
    }
}
