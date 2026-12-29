//! Starting with the computer: where the system says so for this person, one word of theirs that is this program's, and
//! nothing where they never asked for it.

/// Puts it there, or takes it away.
type Writes = Box<dyn Fn(Option<&str>) -> Result<(), String>>;

/// The word the system does at a start, as it is read and as it is written; none is there, or is to be.
pub(crate) struct Starting {
    /// What is to be there while it is on: this program, with nobody seeing its window.
    word: String,
    reads: Box<dyn Fn() -> Option<String>>,
    writes: Writes,
}

impl Starting {
    /// The system's own.
    #[cfg(windows)]
    pub(crate) fn real(home: Option<&std::path::Path>) -> Option<Self> {
        let program = std::env::current_exe().ok()?;
        Some(Self {
            word: word(&program, home),
            reads: Box::new(crate::windows::starts),
            writes: Box::new(crate::windows::starts_with),
        })
    }

    /// Elsewhere there is none as yet.
    #[cfg(not(windows))]
    pub(crate) fn real(_: Option<&std::path::Path>) -> Option<Self> {
        None
    }

    /// One that the system knows nothing of, for a program with no window.
    pub(crate) fn made_up() -> Self {
        let there = std::rc::Rc::new(std::cell::RefCell::<Option<String>>::default());
        let has = std::rc::Rc::clone(&there);
        Self {
            word: word("bramble-desktop.exe".as_ref(), None),
            reads: Box::new(move || has.borrow().clone()),
            writes: Box::new(move |word| {
                there.replace(word.map(str::to_owned));
                Ok(())
            }),
        }
    }

    /// Whether the system starts this very program.
    pub(crate) fn is_on(&self) -> bool {
        (self.reads)().as_deref() == Some(&*self.word)
    }

    /// Has the system start it, or not.
    ///
    /// # Errors
    /// The system does not take it.
    pub(crate) fn turns(&self, on: bool) -> Result<(), String> {
        match (on, self.is_on()) {
            (true, false) => (self.writes)(Some(&self.word)),
            (false, true) => (self.writes)(None),
            _ => Ok(()),
        }
    }
}

/// What the system is to do: a program by its path, which may have spaces in it, and where it has its things if not where
/// it would have them by itself.
fn word(program: &std::path::Path, home: Option<&std::path::Path>) -> String {
    // The system starts it in a directory of the system's choice.
    let home = home.map(|home| std::path::absolute(home).unwrap_or_else(|_| home.to_owned()));
    let home = home.map(|home| format!(" --home \"{}\"", home.display()));
    let program = program.display();
    format!("\"{program}\" --away{}", home.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn nothing_is_written_but_what_was_asked_for() {
        let written = Rc::new(RefCell::new(Vec::new()));
        let there = Rc::new(RefCell::new(Some("another program".to_owned())));
        let (to, writes, has) = (written.clone(), there.clone(), there.clone());
        let starting = Starting {
            word: word("Z:/My things/Bramble.exe".as_ref(), Some("b".as_ref())),
            reads: Box::new(move || has.borrow().clone()),
            writes: Box::new(move |word| {
                to.borrow_mut().push(word.map(str::to_owned));
                writes.replace(word.map(str::to_owned));
                Ok(())
            }),
        };
        // Another's word there is not this one's to take away.
        assert!(!starting.is_on());
        starting.turns(false).unwrap();
        assert!(written.borrow().is_empty());
        starting.turns(true).unwrap();
        starting.turns(true).unwrap();
        assert!(starting.is_on());
        starting.turns(false).unwrap();
        assert!(!starting.is_on());
        let home = std::path::absolute("b").unwrap();
        let home = home.display();
        let word = format!("\"Z:/My things/Bramble.exe\" --away --home \"{home}\"");
        assert_eq!(*written.borrow(), [Some(word), None]);
    }
}
