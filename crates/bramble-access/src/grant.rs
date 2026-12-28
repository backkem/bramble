//! An app grant (decision 0077, a shortcut): the owner's statement, given to a box at its start,
//! that one app, or one of the box's own services, may apply apps of its own, within bounds.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use core::fmt;

use crate::rule::{Act, Who};

/// The first words of a grant's text: its kind and version.
pub const GRANT_VERSION: &str = "app-grant 1";
/// The longest grant's text, in bytes.
pub const MAX_GRANT: usize = 1_024;
/// The highest `count`: made apps of one app at once.
pub const MAX_COUNT: u16 = 1_000;
/// The highest `replicas`: the most replicas one made app may ask for (`bramble-apps`' own).
pub const MAX_GRANT_REPLICAS: u16 = 16;
/// The longest app name: a Deployment's name, a DNS label.
const MAX_NAME: usize = 63;
/// The longest image name (`bramble-apps`' own).
const MAX_IMAGE: usize = 255;

/// What a grant's `image` says for any image by its hash (`sha256:<hex>`).
const ANY_IMAGE: &str = "any";
/// The usual grant of a box's workbench: what it may put on the mesh unless the owner says otherwise (decision 0104).
/// Whoever starts a box with a workbench gives it this, whatever program that is.
pub const WORKBENCH_GRANT: &str =
    "app-grant 1 service=workbench prefix=lab- count=20 replicas=16 image=any";
/// The same as a person gives it: its first field alone.
const WORKBENCH: &str = "service=workbench";

/// The fields of a grant, in the one order its text gives them; the first may be `service`.
const FIELDS: [&str; 5] = ["app", "prefix", "count", "replicas", "image"];

/// Why a grant's text was refused: the field, and what it should be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrantError {
    /// The field (`app`, `prefix`, ...), `version`, or `grant` for the whole line.
    pub field: &'static str,
    /// What it should be.
    pub why: &'static str,
}

impl fmt::Display for GrantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.why)
    }
}

impl core::error::Error for GrantError {}

fn refuse<T>(field: &'static str, why: &'static str) -> Result<T, GrantError> {
    Err(GrantError { field, why })
}

/// An app grant (decision 0077): app `app` may apply apps whose names start with `prefix`, at
/// most `count` at once, each of at most `replicas` replicas, each running `image` alone.
/// `service=` in place of `app=` names one of the box's own services (decision 0104), whose prefix need
/// not begin with its name; `image=any` is any image by its hash.
///
/// Its text is one canonical line, every field once and in order:
///
/// ```text
/// app-grant 1 service=workbench prefix=lab- count=20 replicas=16 image=any
/// app-grant 1 app=agent prefix=agent-made- count=3 replicas=2 image=sha256:<64 lowercase hex>
/// ```
///
/// What the made apps' Deployments may say, and the count, are checked by the node that takes
/// the apply, against its view of the map; this type says only what was granted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppGrant {
    /// `app` is a service of the box's.
    service: bool,
    app: String,
    prefix: String,
    count: u16,
    replicas: u16,
    image: String,
}

impl AppGrant {
    /// A grant from its whole text, `app-grant 1 app=...`; anything that is not exactly what
    /// [`encode`](Self::encode) writes is refused, saying which field.
    pub fn decode(text: &str) -> Result<AppGrant, GrantError> {
        if text.len() > MAX_GRANT {
            return refuse("grant", "at most 1,024 bytes");
        }
        let Some(rest) = text.strip_prefix("app-grant ") else {
            return refuse("grant", "a grant's text begins `app-grant 1`");
        };
        let Some(fields) = rest.strip_prefix("1 ") else {
            return refuse("version", "this box reads `app-grant 1`");
        };
        AppGrant::from_whole(fields)
    }

    /// A grant from its fields alone, as a person gives them (`brambled --grant`): `app=...
    /// prefix=... count=... replicas=... image=...`, in that order, each once.
    /// `service=workbench` alone is the workbench's usual grant, [`WORKBENCH_GRANT`].
    pub fn from_fields(fields: &str) -> Result<AppGrant, GrantError> {
        if fields == WORKBENCH {
            return AppGrant::decode(WORKBENCH_GRANT);
        }
        AppGrant::from_whole(fields)
    }

    fn from_whole(fields: &str) -> Result<AppGrant, GrantError> {
        if fields.len() > MAX_GRANT {
            return refuse("grant", "at most 1,024 bytes");
        }
        let mut words = fields.split(' ');
        let mut values: [&str; 5] = [""; 5];
        let service = fields.starts_with("service=");
        for (&want, value) in FIELDS.iter().zip(values.iter_mut()) {
            let Some(word) = words.next() else {
                return refuse(want, "missing: every field once, in order");
            };
            match word.split_once('=') {
                Some((name, v))
                    if name == want || (service && want == "app" && name == "service") =>
                {
                    *value = v;
                }
                _ => {
                    return refuse(
                        want,
                        "expected here: app (or service), prefix, count, replicas, image, in that order",
                    );
                }
            }
        }
        if words.next().is_some() {
            return refuse("grant", "nothing after `image`, one space between fields");
        }
        let [app, prefix, count, replicas, image] = values;
        if !dns_label(app) {
            return refuse(
                "app",
                "an app's name: 1 to 63 of a-z 0-9 -, a letter or digit at each end",
            );
        }
        let under = if service { "" } else { app };
        if !valid_prefix(under, prefix) {
            return refuse(
                "prefix",
                "`<app>-` (but for a service), a letter or digit, then a-z 0-9 -, ending in `-`, at most 62 \
                 bytes",
            );
        }
        let Some(count) = number(count).filter(|n| (1..=MAX_COUNT).contains(n)) else {
            return refuse("count", "1 to 1000, in decimal, no leading zero");
        };
        let Some(replicas) = number(replicas).filter(|n| (1..=MAX_GRANT_REPLICAS).contains(n))
        else {
            return refuse("replicas", "1 to 16, in decimal, no leading zero");
        };
        if !valid_image(image) {
            return refuse(
                "image",
                "an image as a Deployment names it: 1 to 255 of printable ASCII, no spaces; one that \
                 starts with sha256: is sha256: and 64 lower-case hex digits",
            );
        }
        Ok(AppGrant {
            service,
            app: app.to_owned(),
            prefix: prefix.to_owned(),
            count,
            replicas,
            image: image.to_owned(),
        })
    }

    /// The grant's text, canonical.
    pub fn encode(&self) -> String {
        format!(
            "{GRANT_VERSION} {} prefix={} count={} replicas={} image={}",
            self.who(),
            self.prefix,
            self.count,
            self.replicas,
            self.image
        )
    }

    /// Whom it is to, as its text says it: `app=<name>` or `service=<name>`.
    pub fn who(&self) -> String {
        let kind = if self.service { "service" } else { "app" };
        format!("{kind}={}", self.app)
    }

    /// The app or the service that may apply.
    pub fn app(&self) -> &str {
        &self.app
    }

    /// What every made app's name starts with: `<app>-`, then more, ending in `-`; for a service what
    /// the owner chose.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// The most made apps of [`app`](Self::app) in desired state at once.
    pub fn count(&self) -> u16 {
        self.count
    }

    /// The most replicas one made app may ask for.
    pub fn replicas(&self) -> u16 {
        self.replicas
    }

    /// The one image a made app may run, or `any`: any by its hash.
    pub fn image(&self) -> &str {
        &self.image
    }

    /// Whether a made app may run `image`, as a Deployment names it.
    pub fn takes(&self, image: &str) -> bool {
        if self.image == ANY_IMAGE {
            image.starts_with("sha256:") && valid_image(image)
        } else {
            image == self.image
        }
    }

    /// What a made app may run, in words, for a refusal of another image.
    pub fn image_words(&self) -> String {
        if self.image == ANY_IMAGE {
            "an image by its hash: sha256:<hex>".to_owned()
        } else {
            format!("{}, the grant's image", self.image)
        }
    }

    /// Whether this grant lets `who` do `act`, which [`allows`](crate::allows) leaves to the owner: the
    /// app it names, by its key, ask for desired state; the service it names, by its port, that and
    /// bring an image. The node then holds what is asked for to the grant's bounds.
    pub fn allows(&self, who: Who<'_>, act: Act<'_>) -> bool {
        match act {
            Act::Desire => self.names(who),
            Act::Bring => self.service && self.names(who),
            _ => false,
        }
    }

    /// Whether this grant lets `who` do `act` in the bucket of an app it made: get and list there, and nothing
    /// else. `made_by` is the maker's mark on the app of that bucket in desired state; `None` says that no such
    /// app is there, or that nobody made it but the owner. So it ends when the app is removed.
    pub fn reads(&self, who: Who<'_>, act: Act<'_>, made_by: Option<&str>) -> bool {
        let Act::Read { bucket, .. } = act else {
            return false;
        };
        self.names(who) && self.covers(bucket) && made_by == Some(self.app.as_str())
    }

    /// Whether `who` is the one this grant is to.
    fn names(&self, who: Who<'_>) -> bool {
        match who {
            Who::App { bucket } => !self.service && bucket == self.app,
            Who::Service { name } => self.service && name == self.app,
            _ => false,
        }
    }

    /// Whether the app named `name` is under the grant's prefix: a name a made app may have.
    /// The grant's own app never is, since the prefix is longer than `<app>-`.
    pub fn covers(&self, name: &str) -> bool {
        name.len() > self.prefix.len() && name.starts_with(self.prefix.as_str())
    }
}

impl fmt::Display for AppGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.encode())
    }
}

/// A DNS label of at most [`MAX_NAME`]: `bramble-apps`' rule for an app's name.
fn dns_label(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= MAX_NAME
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && b.first().is_some_and(u8::is_ascii_alphanumeric)
        && b.last().is_some_and(u8::is_ascii_alphanumeric)
}

/// `<app>-` (nothing for an empty `app`), a letter or digit, then `a-z 0-9 -`, ending in `-`; short
/// enough that a name under it, one more character at least, is still a label.
fn valid_prefix(app: &str, prefix: &str) -> bool {
    let rest = match app {
        "" => Some(prefix),
        app => prefix.strip_prefix(app).and_then(|r| r.strip_prefix('-')),
    };
    let Some(rest) = rest else {
        return false;
    };
    let b = rest.as_bytes();
    prefix.len() < MAX_NAME
        && b.len() >= 2
        && b.first().is_some_and(u8::is_ascii_alphanumeric)
        && b.last() == Some(&b'-')
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// A decimal number of one encoding: digits, no sign, no leading zero.
fn number(s: &str) -> Option<u16> {
    let canonical = !s.is_empty()
        && s.len() <= 5
        && s.bytes().all(|c| c.is_ascii_digit())
        && (s == "0" || !s.starts_with('0'));
    canonical.then(|| s.parse().ok()).flatten()
}

/// An image as `bramble-apps` takes it, a reference held to its one form.
fn valid_image(s: &str) -> bool {
    let printable =
        !s.is_empty() && s.len() <= MAX_IMAGE && s.bytes().all(|c| c.is_ascii_graphic());
    match s.strip_prefix("sha256:") {
        Some(hex) => {
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        }
        None => printable,
    }
}
