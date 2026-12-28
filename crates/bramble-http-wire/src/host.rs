//! Whom a request's `Host` names (RFC 9110, section 7.2), and what the name says under an ending.
//! Where a request goes, never who may ask.

use alloc::string::String;

/// Why a request names no host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostFault {
    /// It has no `Host` field.
    None,
    /// It has more than one.
    Several,
}

/// The host a request is for, as its one `Host` field names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    name: String,
    port: Option<u16>,
}

/// The names a router takes, one part of the list its caller gives [`Host::pick`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// One label and this ending, which is in lower case and without a dot before it:
    /// `Under("local")` takes `board.local`, and neither `local` nor `a.board.local`.
    Under(&'static str),
    /// One label alone: `web`, which no public name is.
    Bare,
}

/// What a [`Host`] is to the endings asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked<'a> {
    /// The label, by the first ending that takes the name: not empty, without a dot or a colon,
    /// and checked for nothing else.
    Label(&'a str, Ending),
    /// The name is one of the endings itself (`localhost`).
    Itself(&'static str),
    /// The name is below one of the endings, and not by one label (`a.board.local`).
    Below(&'static str),
    /// The name is none of theirs, as an IP address always is.
    Elsewhere,
}

impl Host {
    /// The host named by the values of a request's `Host` fields. What it says is taken as it
    /// comes, in lower case: a value that is no host name gives a name no ending takes, or a label
    /// that no caller holds.
    pub fn read<'a>(mut values: impl Iterator<Item = &'a [u8]>) -> Result<Host, HostFault> {
        let value = values.next().ok_or(HostFault::None)?;
        if values.next().is_some() {
            return Err(HostFault::Several);
        }
        let text = core::str::from_utf8(value).unwrap_or("").trim();
        let (name, port) = match text.rsplit_once(':') {
            Some((name, port)) => (name, port.parse().ok()),
            None => (text, None),
        };
        Ok(Host {
            name: name.to_ascii_lowercase(),
            port,
        })
    }

    /// The same host without the dot of the DNS root, if its name ends with one:
    /// `board.localhost.` is `board.localhost` (RFC 3986, section 3.2.2).
    #[must_use]
    pub fn without_root(mut self) -> Host {
        if self.name.ends_with('.') {
            self.name.pop();
        }
        self
    }

    /// Whether it names the machine itself and nothing more: `localhost`, or a loopback address
    /// (`127.0.0.1`, `[::1]`). A browser sends such a `Host` only for a URL that says so: no name
    /// a stranger can have resolved gives it.
    pub fn is_loopback(&self) -> bool {
        self.name == "localhost"
            || self.name == "[::1]"
            || self
                .name
                .parse::<core::net::Ipv4Addr>()
                .is_ok_and(|a| a.is_loopback())
    }

    /// The port it names, if it names one.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// What the name is to `endings`, the first that takes it deciding.
    pub fn pick(&self, endings: &[Ending]) -> Picked<'_> {
        let mut other = Picked::Elsewhere;
        // An IPv6 address: a colon stands in no name.
        if self.name.contains(':') {
            return other;
        }
        for ending in endings {
            let under = match ending {
                Ending::Bare => {
                    if !self.name.is_empty() && !self.name.contains('.') {
                        return Picked::Label(&self.name, *ending);
                    }
                    continue;
                }
                Ending::Under(under) => *under,
            };
            if self.name == under {
                other = Picked::Itself(under);
                continue;
            }
            let above = self.name.strip_suffix(under);
            let Some(above) = above.and_then(|a| a.strip_suffix('.')) else {
                continue;
            };
            if !above.is_empty() && !above.contains('.') {
                return Picked::Label(above, *ending);
            }
            other = Picked::Below(under);
        }
        other
    }
}
