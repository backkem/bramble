//! A page of a box's own that is opened by its owner's own programs, and by nobody else at the machine (`spec/model.md`,
//! section 6, `opened`; decision 0127).
//!
//! A port of the loopback address is reached by every program of every user of the machine, and nothing that arrives there says whose
//! it is. So the box has a key for such a page, which its host keeps where only the box's owner reads, and what asks for the page shows
//! one of three things made from it:
//!
//! | what | where | who has it |
//! |---|---|---|
//! | the key | `Authorization: Bearer <key>` (RFC 6750, section 2.1) | a program that its owner handed it to: the app's own view |
//! | a ticket | `?ticket=` in the address, on a `GET` | whoever opens a browser: it goes once, within ten minutes, and not over a start of the box |
//! | the cookie | `Cookie` (RFC 6265) | the browser that came with a ticket |
//!
//! The address and the cookie hold values that the key makes, and from which it is not found again: an address stays in a
//! browser's history and may be seen by others while the browser starts, and a cookie lies in the browser's files.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use bramble_sigv4::hmac;

use crate::hook::{Fact, Millis};

/// How long a ticket is good, in ms.
const TICKET: Millis = 600_000;
/// How far ahead of the box's clock its maker's may be, in ms: they are one machine's.
const AHEAD: Millis = 5_000;
/// How long a browser keeps the cookie, in s: a year.
const KEEPS: u32 = 31_536_000;

/// The key of a page of a box's own.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PageKey([u8; 32]);

impl fmt::Debug for PageKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PageKey")
    }
}

impl PageKey {
    /// The key of these 32 random bytes.
    pub const fn new(bytes: [u8; 32]) -> PageKey {
        PageKey(bytes)
    }

    /// The key whose [text](PageKey::text) this is.
    pub fn decode(text: &str) -> Option<PageKey> {
        bramble_sigv4::unhex::<32>(text.as_bytes()).map(PageKey)
    }

    /// Its text, 64 digits: what a program shows as `Bearer`, and what its host keeps.
    pub fn text(&self) -> String {
        hex(&self.0)
    }

    /// The address `page` with a ticket made at `now`, for a browser.
    pub fn address(&self, page: &str, now: Millis) -> String {
        let (page, rest) = page
            .split_once('#')
            .map_or((page, None), |(p, r)| (p, Some(r)));
        let sign = if page.contains('?') { '&' } else { '?' };
        let ticket = self.ticket(now);
        let rest = rest.map(|r| format!("#{r}")).unwrap_or_default();
        format!("{page}{sign}ticket={ticket}{rest}")
    }

    fn ticket(&self, made: Millis) -> String {
        let mac = hmac(&self.0, &[b"bramble page ticket\0", &made.to_be_bytes()]);
        format!("{made}-{}", hex(&mac))
    }

    /// When this ticket was made, if it is one of this key's.
    fn made(&self, ticket: &str) -> Option<Millis> {
        let made = ticket.split_once('-')?.0.parse().ok()?;
        same(ticket.as_bytes(), self.ticket(made).as_bytes()).then_some(made)
    }

    /// The cookie's name and value. Cookies do not tell ports apart, so two boxes of one machine have two names.
    fn cookie(&self) -> (String, String) {
        let value = hmac(&self.0, &[b"bramble page cookie\0"]);
        let name = hmac(&self.0, &[b"bramble page cookie's name\0"]);
        let name: Vec<u8> = name.into_iter().take(4).collect();
        (format!("bramble-{}", hex(&name)), hex(&value))
    }
}

/// What a request for such a page shows, as it arrived. Which of its fields open one is said here and nowhere else.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Shown<'a> {
    /// Its fields: all of them, or those that [`Shown::takes`].
    pub fields: &'a [(String, Vec<u8>)],
    /// Its target: its path and query.
    pub target: &'a str,
}

impl fmt::Debug for Shown<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Shown")
    }
}

impl<'a> Shown<'a> {
    /// Whether a page may be opened by the field of this name: it is stated to the core, and is not for whoever serves the page.
    pub fn takes(name: &str) -> bool {
        ["authorization", "cookie"]
            .iter()
            .any(|its| name.eq_ignore_ascii_case(its))
    }

    fn all(self, name: &str) -> impl Iterator<Item = &'a [u8]> {
        let its = self
            .fields
            .iter()
            .filter(move |(is, _)| is.eq_ignore_ascii_case(name));
        its.map(|(_, value)| value.as_slice())
    }
}

/// What a browser that came with a ticket is answered, in the place of the page: it is given a cookie, and goes on to an address without the
/// ticket. The way there is a page's and no redirect: a cookie that is `Strict` may not go along on one that began elsewhere.
#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    /// The value of `Set-Cookie`.
    pub cookie: String,
    /// Where it goes: a path of the same page, of characters that a field and a page may have as they are but for `&`.
    pub to: String,
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("to", &self.to)
            .finish_non_exhaustive()
    }
}

/// How a request opened a page.
pub(crate) struct Opened {
    /// The ticket it counts by: when that was made, and until when it must be remembered.
    pub(crate) ticket: Option<(Millis, Millis)>,
    /// What its browser is answered, where the address has a ticket in it.
    pub(crate) entry: Option<Entry>,
}

/// Whether what the request shows opens the page of `key` at `now`. The caller takes a ticket once.
pub(crate) fn opened(key: &PageKey, facts: &[Fact<'_>], now: Millis) -> Option<Opened> {
    let mut all = facts.iter().filter_map(|f| match f {
        Fact::Shown(s) => Some(s),
        _ => None,
    });
    let shown = match (all.next(), all.next()) {
        (Some(one), None) => one,
        _ => return None,
    };
    let mut credentials = shown.all("authorization");
    let credential = credentials.next().filter(|_| credentials.next().is_none());
    let bearer = credential.and_then(|field| {
        let (scheme, value) = field.split_at_checked(7)?;
        scheme.eq_ignore_ascii_case(b"bearer ").then_some(value)
    });
    if bearer.is_some_and(|value| same(value.trim_ascii(), key.text().as_bytes())) {
        return Some(Opened {
            ticket: None,
            entry: None,
        });
    }
    let gets = facts.iter().any(|f| matches!(f, Fact::Method("GET")));
    let (ticket, to) = split(shown.target).filter(|_| gets).unzip();
    let (name, value) = key.cookie();
    let entry = to.map(|to| Entry {
        cookie: format!("{name}={value}; Path=/; Max-Age={KEEPS}; HttpOnly; SameSite=Strict"),
        to,
    });
    let holds = |pair: &[u8]| {
        let pair = pair.trim_ascii().strip_prefix(name.as_bytes());
        let its = pair.and_then(|rest| rest.strip_prefix(b"="));
        its.is_some_and(|its| same(its, value.as_bytes()))
    };
    // It has the cookie: whatever became of the ticket, its browser is sent on.
    let mut pairs = shown
        .all("cookie")
        .flat_map(|all| all.split(|b| *b == b';'));
    if pairs.any(holds) {
        return Some(Opened {
            ticket: None,
            entry,
        });
    }
    let made = key.made(ticket?)?;
    let until = made.saturating_add(TICKET);
    let good = made <= now.saturating_add(AHEAD) && now < until;
    good.then_some(Opened {
        ticket: Some((made, until)),
        entry,
    })
}

/// The ticket in a request's target, and the target without it: `/` where that could lead a browser elsewhere.
fn split(target: &str) -> Option<(&str, String)> {
    let (path, query) = target.split_once('?')?;
    let ticket = query.split('&').find_map(|p| p.strip_prefix("ticket="))?;
    let rest: Vec<&str> = query
        .split('&')
        .filter(|p| !p.starts_with("ticket="))
        .collect();
    let to = match rest.is_empty() {
        true => path.to_owned(),
        false => format!("{path}?{}", rest.join("&")),
    };
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~!$()*+,;=:@%/?&".contains(&b);
    let here = to.starts_with('/') && !to.starts_with("//") && to.bytes().all(plain);
    Some((ticket, if here { to } else { String::from("/") }))
}

/// Whether they are the same, in a time that does not say where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Who opens such a page for the box's owner: what somebody who is refused is told to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Opener {
    /// Bramble's app, whose box it is: it opens the page itself, and nobody types a command there.
    App,
    /// Whoever runs the box by its commands, one of which prints an address.
    Command,
}

impl Opener {
    /// The core's sentence for whoever did not open it so.
    pub(crate) const fn words(self) -> &'static str {
        match self {
            Opener::App => "This page opens from Bramble: open it there.",
            Opener::Command => {
                "This page opens from Bramble: open it there, or by the address that \
                 `brambled ctl <the box's directory> workbench address` prints. Such an address is good once, for ten minutes."
            }
        }
    }
}

/// What a page of the box's own is opened by, and who does it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Opens {
    pub(crate) key: PageKey,
    pub(crate) by: Opener,
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Millis = 1_798_761_600_000;

    fn asks(key: &PageKey, method: &str, shown: Shown<'_>, now: Millis) -> Option<Opened> {
        opened(key, &[Fact::Method(method), Fact::Shown(shown)], now)
    }

    #[test]
    fn a_key_a_cookie_and_a_ticket_open_it_and_nothing_else_does() {
        let (key, other) = (PageKey::new([7; 32]), PageKey::new([8; 32]));
        assert_eq!(PageKey::decode(&key.text()), Some(key.clone()));
        assert_eq!(format!("{key:?}"), "PageKey");
        let page = "http://workbench.localhost:8023/apps/a.wasm?view#x";
        let address = key.address(page, NOW);
        assert!(
            address.ends_with("#x") && !address.contains(&key.text()),
            "{address}"
        );
        let target = address
            .strip_prefix("http://workbench.localhost:8023")
            .unwrap();
        let target = target.strip_suffix("#x").unwrap();
        let with = |target| Shown {
            target,
            ..Shown::default()
        };

        let came = asks(&key, "GET", with(target), NOW + 1_000).expect("a ticket");
        assert_eq!(came.ticket, Some((NOW, NOW + TICKET)));
        let entry = came.entry.expect("it is sent on");
        assert_eq!(entry.to, "/apps/a.wasm?view");
        for wanted in ["; HttpOnly", "; SameSite=Strict", "; Path=/"] {
            assert!(entry.cookie.contains(wanted), "{}", entry.cookie);
        }
        assert!(!entry.cookie.contains(&key.text()) && !entry.cookie.contains("Domain"));
        // Ten minutes, a GET, and this key's.
        assert!(asks(&key, "GET", with(target), NOW + TICKET).is_none());
        assert!(asks(&key, "GET", with(target), NOW - AHEAD - 1).is_none());
        assert!(asks(&key, "POST", with(target), NOW).is_none());
        assert!(asks(&other, "GET", with(target), NOW).is_none());
        let wrong = target.replace(&format!("{NOW}"), &format!("{}", NOW + 1));
        assert!(asks(&key, "GET", with(&wrong), NOW).is_none());

        // The cookie among others, for any request; and beside a ticket that is over it is sent on.
        let pair = entry.cookie.split(';').next().unwrap();
        let cookies = format!("a=b; {pair}; c=d");
        let cookie = [("cookie".to_owned(), cookies.into_bytes())];
        let has = asks(
            &key,
            "POST",
            Shown {
                fields: &cookie,
                ..with("/keys")
            },
            NOW,
        )
        .expect("a cookie");
        assert!(has.ticket.is_none() && has.entry.is_none());
        let late = Shown {
            fields: &cookie,
            ..with(target)
        };
        let late = asks(&key, "GET", late, NOW + TICKET).expect("a cookie");
        assert!(late.ticket.is_none() && late.entry.is_some());
        assert!(
            asks(
                &other,
                "GET",
                Shown {
                    fields: &cookie,
                    ..with("/")
                },
                NOW
            )
            .is_none()
        );

        // The key itself; and no other thing in its place.
        let shows = |text: String| {
            let field = [("authorization".to_owned(), text.into_bytes())];
            let shown = Shown {
                fields: &field,
                ..with("/")
            };
            asks(&key, "POST", shown, NOW).is_some()
        };
        assert!(shows(format!("Bearer {}", key.text())) && shows(format!("bearer {}", key.text())));
        let value = pair.split_once('=').unwrap().1;
        for no in [
            key.text(),
            format!("Basic {}", key.text()),
            format!("Bearer {value}"),
            "Bearer ".into(),
        ] {
            assert!(!shows(no.clone()), "{no}");
        }
        let key_as_cookie = pair.replace(value, &key.text());
        let cookie = [("cookie".to_owned(), key_as_cookie.into_bytes())];
        assert!(
            asks(
                &key,
                "GET",
                Shown {
                    fields: &cookie,
                    ..with("/")
                },
                NOW
            )
            .is_none()
        );
        assert!(asks(&key, "GET", with("/"), NOW).is_none());
        // Two of a field that is one.
        let one = (
            "Authorization".to_owned(),
            format!("Bearer {}", key.text()).into_bytes(),
        );
        let twice = Shown {
            fields: &[one.clone(), one],
            ..with("/")
        };
        assert!(asks(&key, "GET", twice, NOW).is_none());
        assert!(opened(&key, &[Fact::Method("GET")], NOW).is_none());
    }

    #[test]
    fn a_ticket_leads_nowhere_else() {
        let to = |target| split(target).map(|(_, to)| to);
        assert_eq!(to("/?ticket=1").as_deref(), Some("/"));
        assert_eq!(to("/a?b=c&ticket=1&d").as_deref(), Some("/a?b=c&d"));
        for away in [
            "//elsewhere.example/?ticket=1",
            "http://elsewhere.example/?ticket=1",
            "/\\elsewhere?ticket=1",
            "/<a>?ticket=1",
        ] {
            assert_eq!(to(away).as_deref(), Some("/"), "{away}");
        }
        assert_eq!(to("/?tickets=1"), None);
    }

    /// Whoever is refused is told what there is to do where the box is: an app's has no command.
    #[test]
    fn a_refusal_names_who_opens_the_page() {
        let (app, command) = (Opener::App.words(), Opener::Command.words());
        assert_eq!(app, "This page opens from Bramble: open it there.");
        assert!(command.starts_with("This page opens from Bramble: open it there, or by "));
        assert!(command.contains("`brambled ctl <the box's directory> workbench address`"));
    }
}
