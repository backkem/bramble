//! A program at a terminal behind HTTP requests on this machine, as a workbench has it (decision 0096): `bramble:tty` for a view
//! outside a browser (decision 0120). In a page the page does the same (`web/src/view-tty.ts`).
//!
//! | | |
//! |---|---|
//! | `GET /screen` | what the program writes: an answer that ends when the program is lost |
//! | `POST /keys` | what is typed, one request after the other, so that it stays in order |
//! | `POST /size` | `<columns> <rows>` |
//! | `GET /hears` | whether the program can hear |
//! | `POST /hears/<n>`, `DELETE /hears/<n>` | what is said, for the so-many-th program that listens there; and that no more comes |
//!
//! **What is typed is never lost and never out of order**: it waits while the program is not joined, and what a failed request
//! had goes first in the next.
//!
//! The requests say of themselves neither an origin nor a page: they are a program's, and the box's access core answers for
//! them as such.

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
#[cfg(test)]
mod tests;

/// The most that one request takes.
pub const PIECE: usize = 32 << 10;
/// The command by which a program tells that it listens: its number, or nothing when it does no more.
pub const LISTENS: u16 = 7771;
/// Bytes of a tenth of a second of what is said: so much goes at once.
pub const TENTH: usize = 3200;

/// A request to the program's host, whole: an answer ends its connection. `key` is what it shows there, if anything.
#[must_use]
pub fn request(method: &str, host: &str, key: Option<&str>, path: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    if let Some(key) = key {
        out += &format!("Authorization: Bearer {key}\r\n");
    }
    if method == "POST" {
        out += &format!("Content-Length: {}\r\n", body.len());
    }
    out += "\r\n";
    let mut out = out.into_bytes();
    out.extend_from_slice(body);
    out
}

/// What there is to ask next, and what the program said of itself.
#[derive(Debug, Default)]
pub struct Link {
    joined: bool,
    /// What was typed and has not gone.
    typed: Vec<u8>,
    /// The terminal's size, and what the program was told of it last.
    size: (u16, u16),
    told: Option<(u16, u16)>,
    /// It is told of a row less first: then it draws its screen whole, whatever the first bytes began in the middle of.
    less: bool,
    /// The program that listens now, by its number, and whether that is new.
    listens: Option<u32>,
    news: bool,
}

impl Link {
    /// The terminal has this size.
    pub fn resize(&mut self, columns: u16, rows: u16) {
        // Of a smaller one nobody could read anything, and the program's host takes none.
        self.size = (columns.clamp(2, 1000), rows.clamp(2, 1000));
    }

    /// The program is joined.
    pub fn joins(&mut self) {
        (self.joined, self.less, self.told) = (true, true, None);
    }

    /// It is lost, and whatever of it listened.
    pub fn loses(&mut self) {
        (self.joined, self.listens, self.news) = (false, None, false);
    }

    /// Whether it is joined.
    #[must_use]
    pub fn is_joined(&self) -> bool {
        self.joined
    }

    /// This was typed.
    pub fn types(&mut self, bytes: &[u8]) {
        self.typed.extend_from_slice(bytes);
    }

    /// What goes to the program next of what was typed.
    pub fn keys(&mut self) -> Option<Vec<u8>> {
        if !self.joined || self.typed.is_empty() {
            return None;
        }
        let rest = self.typed.split_off(self.typed.len().min(PIECE));
        Some(std::mem::replace(&mut self.typed, rest))
    }

    /// These did not arrive: they go before all that was typed since.
    pub fn puts_back(&mut self, mut keys: Vec<u8>) {
        keys.append(&mut self.typed);
        self.typed = keys;
    }

    /// The size the program is to be told next, if it does not have it.
    pub fn says_size(&mut self) -> Option<(u16, u16)> {
        let (columns, rows) = self.size;
        if !self.joined {
            return None;
        }
        if std::mem::take(&mut self.less) {
            return Some((columns, rows.saturating_sub(1).max(2)));
        }
        (self.told != Some(self.size)).then(|| {
            self.told = Some(self.size);
            self.size
        })
    }

    /// That did not arrive: it is told anew.
    pub fn misses_size(&mut self) {
        (self.less, self.told) = (true, None);
    }

    /// The program told the system around its terminal something.
    pub fn told(&mut self, number: u16, text: &str) {
        let is = text.is_empty() || text.bytes().all(|b| b.is_ascii_digit());
        if number == LISTENS && is {
            self.listens = text.parse().ok();
            self.news = self.listens.is_some();
        }
    }

    /// The program that listens now.
    #[must_use]
    pub fn listens(&self) -> Option<u32> {
        self.listens
    }

    /// Whether another program listens than when this was asked last.
    pub fn is_wanted(&mut self) -> bool {
        std::mem::take(&mut self.news)
    }
}
