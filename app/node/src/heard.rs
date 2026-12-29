//! What the box's console lines say of the relay it meets at, kept as the screens show it: the lines are those
//! of the box's meeting device and host (`host m0 …`). What there is to show of the mesh, its host gives whole
//! ([`mod`]).

use std::sync::Arc;

use screens::{Here, Relay};

use crate::node::field;

/// What a run of the box has said so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heard {
    /// The relay's host, for a box that meets.
    host: Option<Arc<str>>,
    /// How the last request to the relay went.
    reached: Option<bool>,
    /// The places its meeting is linked to.
    linked: usize,
    /// A link to another place was given up, and none stands since.
    unlinked: bool,
    /// The clock is so wrong that the relay may refuse the box: by how much, against the relay's.
    clock: Option<Arc<str>>,
}

impl Heard {
    /// A run begins, meeting at the relay of this URL or at none.
    pub fn of_run(relay: Option<&str>) -> Heard {
        Heard {
            host: relay.map(|relay| host_of(relay).into()),
            ..Heard::default()
        }
    }

    /// Takes a line of the console.
    pub fn take(&mut self, line: &str) {
        if let Some(said) = line.strip_prefix("host ") {
            self.host_says(said);
        }
    }

    /// A line of the host's or of one of its devices, without its first word.
    fn host_says(&mut self, line: &str) {
        if line.starts_with("clock-stepped ") {
            self.clock = None;
        }
        // `m0`, the meeting device; its request's end is said whatever became of it.
        let Some(said) = line.strip_prefix("m0 ") else {
            return;
        };
        if said.starts_with("meeting-request ") {
            let status = field(said, "status").and_then(|s| s.parse::<u16>().ok());
            // An answer of the relay's own, be it a refusal, says that it is there; 502 and 504 are
            // the box's words for none.
            self.reached = Some(status.is_some_and(|s| !matches!(s, 502 | 504)));
        } else if said.starts_with("peers-unlinked ") {
            self.unlinked = self.linked == 0;
        } else if let Some(words) = said.strip_prefix("meeting-say words=") {
            if let Some((_, links)) = words
                .strip_prefix("door ")
                .and_then(|door| door.split_once(" links="))
            {
                self.linked = match links {
                    "none" => 0,
                    links => links.split(',').count(),
                };
                self.unlinked &= self.linked == 0;
            } else if let Some((_, clock)) = words.split_once("this device's clock is ") {
                let clock = clock.split_once(" the relay's").map_or(clock, |(by, _)| by);
                self.clock = Some(clock.into());
            }
        }
    }

    /// How the box stands at its relay, if it meets at one; `kept_off` when the owner did not allow the
    /// app the devices on this Wi-Fi.
    pub fn relay(&self, here: Here, kept_off: bool) -> Option<Relay> {
        let this = here.word();
        let clock = |by: &str| format!("This {this}'s clock is {by} the relay's").into();
        let (says, well) = match (self.linked, self.reached, &self.clock) {
            (1, ..) => ("Linked to one place".into(), true),
            (2.., ..) => (format!("Linked to {} places", self.linked).into(), true),
            (0, Some(false), _) => ("Not reached".into(), false),
            (0, _, Some(by)) => (clock(by), false),
            (0, ..) if self.unlinked && kept_off => (
                format!("No way to another place: this {this} may not reach devices on this Wi-Fi")
                    .into(),
                false,
            ),
            (0, ..) if self.unlinked => ("Found another place, but no way to it".into(), false),
            (0, Some(true), _) => ("Waiting for others".into(), true),
            (0, None, _) => ("Calling".into(), true),
        };
        Some(Relay {
            host: self.host.clone()?,
            says,
            well,
        })
    }
}

/// The host a URL names.
pub fn host_of(url: &str) -> &str {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    rest.split(['/', '?']).next().unwrap_or(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(lines: &[&str]) -> Heard {
        let mut heard = Heard::of_run(Some("https://relay.example"));
        for line in lines {
            heard.take(line);
        }
        heard
    }

    #[test]
    fn the_relay_says_how_the_box_stands_there() {
        let says = |heard: &Heard, kept_off| {
            let relay = heard.relay(Here::Phone, kept_off).expect("a relay");
            assert_eq!(&*relay.host, "relay.example");
            (relay.says.to_string(), relay.well)
        };
        assert_eq!(Heard::of_run(None).relay(Here::Phone, false), None);
        let mut heard = heard(&["host m0 meeting-say words=at the door as 775581b6"]);
        let request = |status| {
            format!(
                "host m0 meeting-request call=2 method=GET host=relay.example status={status} bytes=0/0"
            )
        };
        let steps = [
            (String::new(), "Calling", true),
            (request(502), "Not reached", false),
            (request(200), "Waiting for others", true),
            // Its clock is wrong until the host puts it right.
            (
                "host m0 meeting-say words=meeting 1: this device's clock is 480 minutes behind the relay's, and the relay refuses its requests: set the clock right".into(),
                "This phone's clock is 480 minutes behind the relay's",
                false,
            ),
            (
                "host clock-stepped by-ms=28800000 wall-ms=1".into(),
                "Waiting for others",
                true,
            ),
            (
                "host m0 peers-unlinked offered=a heard=b: no pair answered".into(),
                "Found another place, but no way to it",
                false,
            ),
            (
                "host m0 meeting-say words=door open keeper=1f links=1:Room(a):2e,2:Room(b):3d".into(),
                "Linked to 2 places",
                true,
            ),
            // One link given up while another stands is no matter.
            (
                "host m0 peers-unlinked offered=a heard=b: no pair answered".into(),
                "Linked to 2 places",
                true,
            ),
            (
                "host m0 meeting-say words=door open keeper=1f links=none".into(),
                "Waiting for others",
                true,
            ),
        ];
        for (line, words, well) in steps {
            heard.take(&line);
            assert_eq!(
                says(&heard, false),
                (words.to_owned(), well),
                "after {line:?}"
            );
        }
        heard.take("host m0 peers-unlinked offered=a heard=b: no pair answered");
        assert_eq!(
            says(&heard, true).0,
            "No way to another place: this phone may not reach devices on this Wi-Fi"
        );
    }
}
