//! The box joins a mesh by a code that another of its owner's screens shows (decision 0090): the
//! side of the one that comes, as `brambled ctl join` is a box's.
//!
//! A box in no mesh knows no relay, so it starts again with the code's; its meeting device calls the room of
//! the code, asked and answering through its disk; both screens show the same characters; and the owner's
//! yes there brings an admission and what the box meets its mesh with. Whether the admission is of the owner
//! the code is bound to is `bramble_owner::take_join_answer`'s to say, and the access core's below it.
//!
//! What a code is made of is a secret: neither it nor the answer is in a line, on the screen, or on the disk
//! longer than it takes the device to read it. A ceremony that brought the box into no mesh, or that the app
//! ended in the middle of, leaves the box as it was.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bramble_native_host::meet::{replace_private, root_file};
use bramble_owner::{JoinCodeError, decode_join_code};
use screens::{Standing, Step};

use crate::node::{Node, Phase, Turn, begins_anew, keep_meet};

/// What the meeting device is asked with, on its disk; it takes it away as it reads it.
pub(crate) const ASKS: &str = "join";
/// What it says of the room, a line for each thing that comes about.
pub(crate) const SAYS: &str = "join-said";
/// The keeper's answer ([`crate::invite`]). Removed with the others.
pub(crate) const ANSWER: &str = "join-answer";

/// How long the box may take until its meeting device listens.
const READY: Duration = Duration::from_secs(60);
/// How long the room may go on: the five minutes of the other side, and a margin.
const ROOM: Duration = Duration::from_secs(7 * 60);
/// How long the device may take to say that the room is over, for one who leaves it.
const ENDS: Duration = Duration::from_secs(2);
pub(crate) const EVERY: Duration = Duration::from_millis(250);

/// Whether a text read somewhere is meant as a code, a damaged one and one of a later Bramble among them:
/// what is wrong with it is for [`join`] to say. The decoder is the only judge of that.
pub fn is_code(text: &str) -> bool {
    !matches!(decode_join_code(text.trim()), Err(JoinCodeError::NotACode))
}

/// Why a code is of no use here, in the decoder's words.
fn no_use(why: JoinCodeError) -> String {
    let why = why.to_string();
    match why.strip_prefix("it ") {
        Some(is) => sentence(&format!("This code {is}")),
        None => sentence(&format!("This code cannot be used: {why}")),
    }
}

pub(crate) fn file(dir: &Path, key: &str) -> PathBuf {
    root_file(dir).with_file_name(key)
}

/// Removes what a room left on the meeting device's disk.
pub(crate) fn forget(dir: &Path) {
    for key in [ASKS, SAYS, ANSWER] {
        let _ = std::fs::remove_file(file(dir, key));
    }
}

/// What the way in by a code asks of the device it is on, where the system there has a word in it.
pub trait Device {
    /// Whether the devices on this network may be reached. The owner is asked, if that is still to be asked, `first`
    /// called before.
    fn may_reach(&mut self, first: &dyn Fn()) -> bool {
        let _ = first;
        true
    }

    /// No link came, for the reason `why`: that, and what the device knows of it beside. `near`: what
    /// [`Device::may_reach`] said.
    fn unlinked(&mut self, why: String, near: bool) -> String {
        let _ = near;
        why
    }
}

/// One whose system asks nobody.
pub struct Free;

impl Device for Free {}

/// Takes the box into the mesh of the code `text`, as far as `turn` is still asked for: what it comes to is
/// in what `node` shows. `start` starts the box. It returns when the room is over and the box is as it is to
/// stay.
pub fn join(
    node: &Node,
    turn: Turn,
    dir: &Path,
    text: &str,
    name: &str,
    device: &mut dyn Device,
    start: &dyn Fn(),
) {
    let _alone = node.alone();
    let step = |step| node.goes(turn, Some(Standing::Joining(step)));
    let code = match decode_join_code(text.trim()) {
        Ok(code) => code,
        Err(e) => {
            node.goes(turn, Some(Standing::Refused(no_use(e).into())));
            return;
        }
    };
    if !step(Step::Ready) {
        return;
    }
    let near = device.may_reach(&|| {
        step(Step::Asks);
    });
    if !step(Step::Ready) {
        return;
    }
    if node.taken_out()
        && let Err(why) = begins_anew(dir)
    {
        node.goes(turn, Some(Standing::Refused(why.into())));
        return;
    }
    node.calls_at(Some(&code.relay));
    // What the box said before this start is not of its new device, not even what it said as it stopped: a
    // device asked a second time to call would end the room of the first.
    let listened = Cell::new(0);
    let starts = || {
        listened.set(node.shown().listens);
        start();
    };
    let came = node.start_again(&starts).and_then(|()| {
        let mut room = Room {
            node,
            turn,
            dir,
            text: text.trim(),
            name,
            listened: listened.get(),
        };
        let answer = room.answer().map_err(|over| match over {
            Over::Other(why) => why,
            // Asked only now: before the call nobody can say what the network will do.
            Over::NoLink(why) => device.unlinked(why, near),
        })?;
        let taken =
            bramble_owner::take_join_answer(&code, answer.trim()).map_err(|e| e.to_string())?;
        node.goes(turn, Some(Standing::Joining(Step::Enters)));
        node.enter(&format!("enter {}", taken.admission_text()))?;
        // From here on the box is in, and what it meets with is kept, whatever the owner asks for now.
        keep_meet(dir, taken.root_text(), taken.relay())
    });
    forget(dir);
    node.calls_at(None);
    match came {
        Ok(()) => {
            node.goes(turn, None);
            node.tell("joined by a code");
        }
        Err(why) => {
            let why = sentence(&why);
            // One who left hears no more of it.
            if node.goes(turn, Some(Standing::Refused(why.as_str().into()))) {
                node.tell(&format!("not joined: {why}"));
            }
            // As it was before, unless it did enter: then a start does it no harm.
            if let Err(why) = node.start_again(start) {
                node.tell(&why);
            }
        }
    }
}

/// The room of a code, as its meeting device has it.
struct Room<'a> {
    node: &'a Node,
    turn: Turn,
    dir: &'a Path,
    text: &'a str,
    name: &'a str,
    /// How often the device had begun to listen when that was last asked.
    listened: u64,
}

/// Why a room came to no answer.
enum Over {
    /// The other side answered at the relay, and it ended before the two were linked; the device's own words.
    NoLink(String),
    /// Anything else, in words.
    Other(String),
}

impl From<String> for Over {
    fn from(why: String) -> Over {
        Over::Other(why)
    }
}

impl Room<'_> {
    /// Calls the room and waits for the owner's answer there, the steps on the way said.
    fn answer(&mut self) -> Result<String, Over> {
        let until = Instant::now() + READY;
        while !self.listens()? {
            if Instant::now() >= until {
                return Err("The box did not get ready to call".to_owned().into());
            }
            self.wait()?;
        }
        self.asks()?;
        let until = Instant::now() + ROOM;
        let (mut read, mut answered, mut linked) = (0, false, false);
        loop {
            self.wait()?;
            if self.listens()? {
                // The device has begun anew, and takes nothing that was asked before.
                read = 0;
                self.asks()?;
            }
            // The last line may be only half written: one that is whole ends.
            let text = std::fs::read_to_string(file(self.dir, SAYS)).unwrap_or_default();
            let whole = text.rfind('\n').map_or("", |end| &text[..end]);
            for line in whole.lines().skip(read) {
                read += 1;
                match line.split_once(' ').unwrap_or((line, "")) {
                    ("answered", _) => answered = true,
                    ("check", code) => {
                        linked = true;
                        self.step(Step::Check(code.into()));
                    }
                    ("admitted", answer) => return Ok(answer.to_owned()),
                    ("ended", why) if answered && !linked => {
                        return Err(Over::NoLink(why.to_owned()));
                    }
                    ("ended", why) => return Err(why.to_owned().into()),
                    // On its way: calling.
                    _ => {}
                }
            }
            if Instant::now() >= until {
                let why = "The other screen said nothing more: make a new code there";
                return Err(why.to_owned().into());
            }
        }
    }

    fn step(&self, step: Step) {
        self.node.goes(self.turn, Some(Standing::Joining(step)));
    }

    /// Whether the device has said, since this was last asked, that it begins to listen: a key put on its
    /// disk before that is removed.
    fn listens(&mut self) -> Result<bool, String> {
        let shown = self.node.shown();
        let listens = shown.listens > self.listened;
        self.listened = shown.listens;
        match shown.phase {
            Phase::Stopped(why) => Err(why.unwrap_or_else(|| "the box was stopped".to_owned())),
            _ => Ok(listens),
        }
    }

    /// Has the device call.
    fn asks(&self) -> Result<(), String> {
        self.step(Step::Calls);
        let node = self
            .node
            .shown()
            .node
            .ok_or("The box has not said its id")?;
        let asks = format!("call {node}\n{}\n{}\n", self.text, self.name);
        replace_private(&file(self.dir, ASKS), &asks)
            .map_err(|e| format!("The box was not asked: {e}"))
    }

    /// Waits a little. An error when the owner has left: the room is then ended.
    fn wait(&self) -> Result<(), String> {
        std::thread::sleep(EVERY);
        if self.node.asks(self.turn) {
            return Ok(());
        }
        // The other side is told, as far as there is one.
        if replace_private(&file(self.dir, ASKS), "end\n").is_ok() {
            let until = Instant::now() + ENDS;
            let over = |text: String| text.lines().any(|l| l.starts_with("ended "));
            while Instant::now() < until
                && !std::fs::read_to_string(file(self.dir, SAYS)).is_ok_and(over)
            {
                std::thread::sleep(EVERY);
            }
        }
        Err("left".to_owned())
    }
}

/// Words as the screen has them: with a large letter first and a full stop.
pub(crate) fn sentence(words: &str) -> String {
    let mut chars = words.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect::<String>())
        .map(|words| words.trim_end_matches('.').to_owned() + ".")
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use screens::Here;

    /// A device that is asked nothing.
    struct NotAsked;

    impl Device for NotAsked {
        fn may_reach(&mut self, _: &dyn Fn()) -> bool {
            panic!("asked for the devices near it");
        }
    }

    /// What the owner is told of a code that is of no use, before anything is asked or started.
    fn refused(text: &str) -> String {
        let node = Node::new(Here::Phone, Box::new(|| {}), Box::new(|_| {}));
        let turn = node.begins(Standing::Entering(None));
        let started = std::cell::Cell::new(false);
        join(
            &node,
            turn,
            Path::new("nowhere"),
            text,
            "A device",
            &mut NotAsked,
            &|| started.set(true),
        );
        assert!(!started.get());
        let Standing::Refused(why) = node.state(false, false, 0).mesh else {
            panic!("{:?}", node.state(false, false, 0).mesh);
        };
        why.to_string()
    }

    #[test]
    fn a_damaged_code_says_so_and_nothing_is_started() {
        let owner = [0x5a; 32];
        let code =
            bramble_owner::encode_join_code(&[0x17; 32], &owner, "https://relay.invalid").unwrap();
        // One character of the secret is another.
        let (head, tail) = code.split_at(20);
        let other = if tail.starts_with('A') { 'B' } else { 'A' };
        let damaged = format!("{head}{other}{}", &tail[1..]);
        assert!(is_code(&damaged));
        let why = refused(&damaged);
        assert!(why.starts_with("This code is damaged"), "{why}");
        assert!(!why.contains(&code[13..20]), "{why}");
    }

    /// An app that is out cannot be mended: it has to know a code of any later Bramble as one, whatever
    /// comes after its version, and to say what helps.
    #[test]
    fn a_code_of_a_later_bramble_says_to_update_the_app() {
        for rest in [
            String::new(),
            "BAEAQC HTTPS://RELAY.EXAMPLE".to_owned(),
            "BAEAQC https://relay.example/?a=1 and more".to_owned(),
            "A".repeat(3000),
        ] {
            // Its first byte is 02.
            let text = format!("BRAMBLE-JOIN:AI{rest}");
            assert!(is_code(&text), "{text}");
            let why = refused(&format!(" {text}\n"));
            assert!(
                why.starts_with("This code is from a newer Bramble"),
                "{why}"
            );
            assert!(why.contains("update this app"), "{why}");
        }
        assert!(!is_code("https://example.org"));
        assert!(!is_code(&"x".repeat(3000)));
    }
}
