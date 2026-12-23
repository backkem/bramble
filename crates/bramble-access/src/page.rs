//! Whose page made a request, as the browser that sent it says (`spec/enforcement.md`,
//! section 2): the condition `page`.
//!
//! A browser that opens an app's page also runs every other page its person has open, and any of
//! them can have it send a request to an address it reaches: a form's post, an image, a frame. The
//! browser says so in fields no page can write: `Sec-Fetch-Site` and its companions (W3C, Fetch
//! Metadata Request Headers), and `Origin` (RFC 6454, section 7; Fetch, section 3.2).
//!
//! | what arrived | |
//! |---|---|
//! | `Sec-Fetch-Site` is `same-origin` or `none` (the person typed it, or opened it from a bookmark) | the app's own page, or its person |
//! | another `Sec-Fetch-Site`, a `GET` with `Sec-Fetch-Mode: navigate` and `Sec-Fetch-Dest: document` | a link to the app followed: a page opens, in no other page's frame |
//! | another `Sec-Fetch-Site` | another site's page: refused |
//! | no `Sec-Fetch-Site`, an `Origin` that is `http://` and the request's `Host` | the app's own page |
//! | no `Sec-Fetch-Site`, another `Origin` (`null` too) | another site's page: refused |
//! | neither | a program, or an old browser reading: nothing says a page made it |

use crate::hook::{Fact, Via};

/// What a request says of the page that made it: its fields' values as they arrived, of a field
/// given more than once all of them, joined by commas (RFC 9110, section 5.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Page<'a> {
    /// `Host`.
    pub host: &'a [u8],
    /// `Origin`.
    pub origin: Option<&'a [u8]>,
    /// `Sec-Fetch-Site`.
    pub site: Option<&'a [u8]>,
    /// `Sec-Fetch-Mode`.
    pub mode: Option<&'a [u8]>,
    /// `Sec-Fetch-Dest`.
    pub dest: Option<&'a [u8]>,
}

impl Page<'_> {
    /// Whether nothing says that another site's page made the request, but for a link followed.
    fn holds(&self, method: Option<&str>) -> bool {
        let is = |field: Option<&[u8]>, word: &str| field == Some(word.as_bytes());
        match (self.site, self.origin) {
            (Some(b"same-origin" | b"none"), _) => true,
            (Some(_), _) => {
                method == Some("GET") && is(self.mode, "navigate") && is(self.dest, "document")
            }
            (None, Some(origin)) => origin
                .strip_prefix(b"http://")
                .is_some_and(|host| host.eq_ignore_ascii_case(self.host)),
            (None, None) => true,
        }
    }
}

/// The condition `page`, which every grant has: no fact says that another site's page made the
/// request. An ask through the machine's own loopback states the fact, or does not hold it.
pub(crate) fn holds(facts: &[Fact<'_>]) -> bool {
    let method = facts.iter().find_map(|f| match *f {
        Fact::Method(m) => Some(m),
        _ => None,
    });
    let mut pages = facts.iter().filter_map(|f| match f {
        Fact::Page(p) => Some(p),
        _ => None,
    });
    match pages.next() {
        Some(page) => page.holds(method) && pages.all(|p| p.holds(method)),
        None => !facts.contains(&Fact::Via(Via::Loopback)),
    }
}
