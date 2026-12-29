//! Another device is let into the mesh by a code this box shows (decision 0090): the side of the one that has
//! the owner's key, as the page is. The box's meeting device keeps the room, asked and answering through its disk; the
//! owner compares what both screens show; their yes is an admission of that one device, signed by the key.
//!
//! The key is held for as long as the code is there, and the code itself is only on the screen.

use std::path::Path;
use std::time::{Duration, Instant};

use bramble_native_host::meet::replace_private;
use bramble_owner::OwnerSecret;
use screens::Invites;

use crate::join::{ANSWER, ASKS, EVERY, SAYS, file, forget, sentence};
use crate::keys::{hex, unhex};
use crate::node::{Node, Turn};

/// A meeting device takes what it is asked, and says a code within this time. One that starts takes it away unread, and is
/// asked again.
const TAKEN: Duration = Duration::from_secs(3);
/// How long the box may take until it says a code.
const READY: Duration = Duration::from_secs(90);
/// How long a room may go on: its five minutes, those the owner may look, and a margin.
const ROOM: Duration = Duration::from_secs(12 * 60);
/// How long the device may take to say that the room is over, for one who leaves it.
const ENDS: Duration = Duration::from_secs(2);

/// The owner left it.
struct Left;

/// How a room came to its end.
type End = Result<(), Result<String, Left>>;

/// Keeps a room for one device until it is in, or nobody wants the code any more: it goes as `node` shows.
pub(crate) fn invite(node: &Node, turn: Turn, dir: &Path, secret: &OwnerSecret) {
    let mut room = Room {
        node,
        turn,
        dir,
        read: 0,
    };
    let end = room.keeps(secret);
    if !matches!(end, Ok(())) {
        // Whoever came by it is told, as far as there is one.
        room.closes();
    }
    forget(dir);
    match end {
        Err(Ok(why)) => {
            node.invited(turn, Some(Invites::Failed(sentence(&why).into())));
        }
        _ => {
            node.invited(turn, Some(Invites::No));
        }
    }
}

struct Room<'a> {
    node: &'a Node,
    turn: Turn,
    dir: &'a Path,
    /// So many of the device's lines were read.
    read: usize,
}

impl Room<'_> {
    fn asks(&self, text: &str) -> Result<(), String> {
        replace_private(&file(self.dir, ASKS), text)
            .map_err(|e| format!("the box was not asked: {e}"))
    }

    /// The device's lines that were not read yet. The last may be only half written: one that is whole ends.
    fn said(&mut self) -> Vec<String> {
        let text = std::fs::read_to_string(file(self.dir, SAYS)).unwrap_or_default();
        let whole = text.rfind('\n').map_or("", |end| &text[..end]);
        let new: Vec<_> = whole.lines().skip(self.read).map(str::to_owned).collect();
        self.read += new.len();
        new
    }

    fn shows(&self, invites: Option<Invites>) -> Result<(), Result<String, Left>> {
        match self.node.invited(self.turn, invites) {
            true => Ok(()),
            false => Err(Err(Left)),
        }
    }

    fn keeps(&mut self, secret: &OwnerSecret) -> End {
        let _ = std::fs::remove_file(file(self.dir, SAYS));
        let keep = format!("keep {}\n", hex(secret.owner_key().as_bytes()));
        let until = Instant::now() + ROOM;
        let ready = Instant::now() + READY;
        self.asks(&keep).map_err(Ok)?;
        // Since when what it was asked is gone.
        let mut taken = None::<Instant>;
        let mut has_code = false;
        // Before there is a code the end of the last room may still be said, by which no other is meant.
        let mut ended = None::<(Instant, String)>;
        // Who has come by the code, and whether they were answered.
        let (mut comes, mut answered) = (None::<String>, false);
        loop {
            self.shows(None)?;
            let said = self.said();
            if !has_code && said.is_empty() {
                if Instant::now() >= ready {
                    return Err(Ok("the box did not get ready to be called".to_owned()));
                }
                taken = match file(self.dir, ASKS).exists() {
                    true => None,
                    false => taken.or_else(|| Some(Instant::now())),
                };
                if taken.is_some_and(|taken| taken.elapsed() >= TAKEN) {
                    self.asks(&keep).map_err(Ok)?;
                    (taken, self.read) = (None, 0);
                }
            }
            for line in said {
                match line.split_once(' ').unwrap_or((&line, "")) {
                    ("code", code) => {
                        (has_code, ended) = (true, None);
                        self.shows(Some(Invites::Code(code.into())))?;
                    }
                    ("asks", asks) => {
                        let (shows, id) = asks.split_once(" node=").unwrap_or((asks, ""));
                        comes = Some(id.trim().to_owned());
                        self.shows(Some(Invites::Asks(shows.into())))?;
                    }
                    // What it calls itself is its own to say, and stands beside its id in the mesh.
                    ("added", name) => {
                        self.node.tell(&format!("{name} was let in"));
                        return Ok(());
                    }
                    ("declined", _) => return Ok(()),
                    ("ended", why) if !has_code => {
                        ended = Some((Instant::now(), why.to_owned()));
                    }
                    ("ended", why) => return Err(Ok(why.to_owned())),
                    _ => {}
                }
            }
            if let Some((_, why)) = ended.take_if(|(since, _)| since.elapsed() >= TAKEN) {
                return Err(Ok(why));
            }
            if let (Some(id), Some(yes), false) = (&comes, self.node.admitted(), answered) {
                let answer = match yes {
                    true => {
                        let node = unhex(id).ok_or(Ok("it did not say who it is".to_owned()))?;
                        let admission = bramble_owner::admission_text(secret, node);
                        format!("yes {}\n", admission.map_err(|e| Ok(e.to_string()))?)
                    }
                    false => "no\n".to_owned(),
                };
                let put = replace_private(&file(self.dir, ANSWER), &answer);
                put.map_err(|e| Ok(format!("the box was not told: {e}")))?;
                answered = true;
            }
            if Instant::now() >= until {
                return Err(Ok("the other screen said nothing more".to_owned()));
            }
            std::thread::sleep(EVERY);
        }
    }

    fn closes(&mut self) {
        if self.asks("end\n").is_ok() {
            let until = Instant::now() + ENDS;
            while Instant::now() < until && !self.said().iter().any(|l| l.starts_with("ended ")) {
                std::thread::sleep(EVERY);
            }
        }
    }
}
