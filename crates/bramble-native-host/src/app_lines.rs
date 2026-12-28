//! What the box's apps write, as lines of the host's (decision 0101).
//!
//! ```text
//! host app-line box=2 app=notes replica=notes-1-2 text=a note of 4 bytes
//! host app-line box=2 app=notes replica=notes-1-2 stream=stderr cut=812 text=...
//! host app-lines-dropped box=2 app=notes lines=340
//! ```
//!
//! An app is not trusted: its line comes after the host's own words, on one line, whatever it holds,
//! and cut at [`LONGEST`] bytes. An app says at most [`BURST`] lines at once and [`PER_SECOND`] more a
//! second, all its replicas on this box together; what is over is counted and said, never kept.

use std::collections::BTreeMap;
use std::time::Duration;

use wasmnet_host::Stream;

/// The most bytes of one line shown.
const LONGEST: usize = 1_024;
/// The most lines an app says at once.
const BURST: u64 = 100;
/// The lines an app may say each second after that.
const PER_SECOND: u64 = 10;
/// What one line costs, and [`BURST`] of them, in ms of silence.
const PRICE: u64 = 1_000 / PER_SECOND;
const FULL: u64 = BURST * PRICE;
/// How long an app that goes on saying too much waits for the word that says so.
const SAID: Duration = Duration::from_secs(10);

/// The box's apps, as the console hears them.
pub(crate) struct AppLines {
    /// What the box's replicas' device names begin with: its app segment's name and a `-`.
    prefix: String,
    /// The box's number.
    n: u8,
    /// Each app that spoke lately.
    apps: BTreeMap<String, Spoken>,
}

/// What one app has left to say.
struct Spoken {
    /// The silence it has saved up, in ms, at most [`FULL`].
    saved: u64,
    at: Duration,
    dropped: u64,
    /// When the first of those dropped was.
    since: Duration,
}

impl Spoken {
    fn save(&mut self, now: Duration) {
        let passed = now.saturating_sub(self.at).as_millis();
        self.saved = FULL.min(
            self.saved
                .saturating_add(u64::try_from(passed).unwrap_or(FULL)),
        );
        self.at = now;
    }
}

impl AppLines {
    pub(crate) fn new(segment: &str, n: u8) -> AppLines {
        AppLines {
            prefix: format!("{segment}-"),
            n,
            apps: BTreeMap::new(),
        }
    }

    /// `line`, written by `device` at `now` (since the host started), as the console says it; `None` if
    /// the device is no replica's or its app says too much.
    pub(crate) fn heard(
        &mut self,
        device: &str,
        stream: Stream,
        line: &str,
        now: Duration,
    ) -> Option<String> {
        let replica = device.strip_prefix(&self.prefix)?;
        // `<app>-<incarnation>-<id>`, as the app host names it; an app's own name may hold a `-`.
        let app = replica.rsplitn(3, '-').nth(2)?;
        let spoken = self.apps.entry(app.to_owned()).or_insert(Spoken {
            saved: FULL,
            at: now,
            dropped: 0,
            since: now,
        });
        spoken.save(now);
        let Some(left) = spoken.saved.checked_sub(PRICE) else {
            if spoken.dropped == 0 {
                spoken.since = now;
            }
            spoken.dropped += 1;
            return None;
        };
        spoken.saved = left;
        let mut said = format!("host app-line box={} app={app} replica={replica}", self.n);
        if stream == Stream::Stderr {
            said.push_str(" stream=stderr");
        }
        let shown = line.floor_char_boundary(LONGEST);
        if shown < line.len() {
            said.push_str(&format!(" cut={}", line.len() - shown));
        }
        said.push_str(" text=");
        for c in line.chars().scan(0, |at, c| {
            *at += c.len_utf8();
            (*at <= shown).then_some(c)
        }) {
            // What a terminal shows as it is; a line end, a cursor's move or a turn of direction is escaped,
            // as Rust writes it.
            if c == ' ' || c.is_ascii_graphic() {
                said.push(c);
            } else {
                said.extend(c.escape_debug());
            }
        }
        Some(said)
    }

    /// A line for each app that said too much, once it is quieter and at the latest every [`SAID`]; an app that
    /// has all its lines left is forgotten.
    pub(crate) fn dropped(&mut self, now: Duration) -> Vec<String> {
        let mut said = Vec::new();
        for (app, spoken) in &mut self.apps {
            spoken.save(now);
            let long = now.saturating_sub(spoken.since) >= SAID;
            if spoken.dropped > 0 && (long || spoken.saved >= 1_000) {
                let lines = std::mem::take(&mut spoken.dropped);
                said.push(format!(
                    "host app-lines-dropped box={} app={app} lines={lines}",
                    self.n
                ));
            }
        }
        self.apps.retain(|_, s| s.saved < FULL || s.dropped > 0);
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    fn lines() -> AppLines {
        AppLines::new("a1", 2)
    }

    #[test]
    fn a_line_names_the_box_the_app_and_the_replica() {
        let mut l = lines();
        assert_eq!(
            l.heard("a1-my-notes-3-12", Stream::Stdout, "kept a=b \u{e9}", S(0))
                .unwrap(),
            "host app-line box=2 app=my-notes replica=my-notes-3-12 text=kept a=b \u{e9}"
        );
        assert_eq!(
            l.heard("a1-notes-1-2", Stream::Stderr, "panicked", S(0))
                .unwrap(),
            "host app-line box=2 app=notes replica=notes-1-2 stream=stderr text=panicked"
        );
        for no in ["r1", "a11-notes-1-2", "a1-notes", "b1"] {
            assert_eq!(l.heard(no, Stream::Stdout, "x", S(0)), None, "{no}");
        }
    }

    #[test]
    fn no_line_ends_early_or_moves_the_terminal() {
        let line = "a\r\nhost failed\t\u{1b}[2J\u{202e}\u{2028}b";
        let said = lines()
            .heard("a1-n-1-2", Stream::Stdout, line, S(0))
            .unwrap();
        assert!(said.starts_with("host app-line box=2 app=n "));
        assert!(said.ends_with("text=a\\r\\nhost failed\\t\\u{1b}[2J\\u{202e}\\u{2028}b"));
        assert!(!said.chars().any(char::is_control));
    }

    #[test]
    fn a_long_line_is_cut_between_letters() {
        let said = lines()
            .heard("a1-n-1-2", Stream::Stdout, &"\u{20ac}".repeat(1_000), S(0))
            .unwrap();
        // 341 of three bytes each fit in 1,024.
        assert!(said.contains(" cut=1977 "), "{said}");
        assert_eq!(said.matches('\u{20ac}').count(), 341);
    }

    #[test]
    fn an_app_that_says_too_much_is_counted_and_the_others_are_heard() {
        let mut l = lines();
        let mut said = 0;
        for i in 0..1_000 {
            let replica = format!("a1-loud-1-{}", i % 2);
            said += usize::from(l.heard(&replica, Stream::Stdout, "x", S(1)).is_some());
        }
        assert_eq!(said, 100);
        assert!(l.heard("a1-quiet-1-2", Stream::Stdout, "x", S(1)).is_some());
        assert_eq!(l.dropped(S(1)), Vec::<String>::new());
        assert_eq!(
            l.dropped(S(2)),
            ["host app-lines-dropped box=2 app=loud lines=900"]
        );
        assert_eq!(l.dropped(S(3)), Vec::<String>::new());
        assert!(l.heard("a1-loud-1-0", Stream::Stdout, "x", S(3)).is_some());
        l.dropped(S(60));
        assert!(l.apps.is_empty());

        // One that never stops: a word every ten seconds, and ten lines a second.
        let (mut heard, mut words) = (0, 0);
        for ms in 0..60_000 {
            let now = Duration::from_millis(ms);
            heard += usize::from(l.heard("a1-loud-1-0", Stream::Stdout, "x", now).is_some());
            words += l.dropped(now).len();
        }
        assert_eq!((heard, words), (100 + 599, 5));
    }
}
