//! What the first program of a workbench's machine does: it lets go of root, and it waits for every program that ends.
//!
//! The module holds this crate's one line of unsafe code, a declaration of `waitpid(2)` and its call. The first process
//! is given every process whose parent ended, and has to wait for it: one that nobody waited for stays, and still counts
//! as there to a program that asks (`kill -0`). `std` waits only for a child it started itself. The shell that was the
//! first program here before did this unseen.

use std::io;
use std::os::unix::fs::chown;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};

/// Who works at a workbench: no program needs root there, and some refuse to work as root.
const USER: u32 = 1000;

/// The home of who works here, and the folder in it where the work is.
#[must_use]
pub fn places() -> (PathBuf, PathBuf) {
    let home = std::env::var_os("HOME").unwrap_or_else(|| "/root".into());
    let home = PathBuf::from(home);
    let work = home.join("work");
    (home, work)
}

/// Goes on as `program`, in the folder for the work, as the user whose home that is; the home and the folder are made
/// that user's first. Comes back only with why it could not.
pub fn goes_on(program: &mut Command) -> io::Error {
    let (home, work) = places();
    let made = || -> io::Result<()> {
        std::fs::create_dir_all(&work)?;
        chown(&home, Some(USER), Some(USER))?;
        chown(&work, Some(USER), Some(USER))
    };
    if let Err(why) = made() {
        return at(&work, &why);
    }
    let why = program.uid(USER).gid(USER).current_dir(&work).exec();
    at(Path::new(program.get_program()), &why)
}

fn at(path: &Path, why: &io::Error) -> io::Error {
    io::Error::new(why.kind(), format!("{}: {why}", path.display()))
}

/// Waits until this child ended, and meanwhile for every other process that ends and that is this one's to wait for.
///
/// # Errors
/// The child is not there to be waited for.
#[allow(unsafe_code)]
pub fn waits(child: Child) -> io::Result<ExitStatus> {
    unsafe extern "C" {
        /// `waitpid(2)`, as POSIX declares it: `pid_t` and `int` are 32 bits on every Linux.
        fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    }
    loop {
        let mut status = 0;
        // SAFETY: `status` is an `i32` of this frame's, alive and not otherwise borrowed for the length of the call, which
        // writes one `int` there and keeps no pointer to it. Any child may be waited for: `child` is not waited for by
        // anybody else (its handle is given up here), and `std` waits for no process but through such a handle.
        let ended = unsafe { waitpid(-1, &raw mut status, 0) };
        if ended == -1 {
            let why = io::Error::last_os_error();
            if why.kind() != io::ErrorKind::Interrupted {
                return Err(why);
            }
        } else if u32::try_from(ended) == Ok(child.id()) {
            return Ok(ExitStatus::from_raw(status));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Alone in this program: whoever waits for any child would take another test's.
    #[test]
    fn who_ends_meanwhile_is_waited_for() {
        let other = Command::new("true").spawn().unwrap();
        let mut child = Command::new("sh");
        let child = child.args(["-c", "sleep 0.3; exit 7"]).spawn().unwrap();
        assert_eq!(waits(child).unwrap().code(), Some(7));
        // It was this one's to wait for, and nobody is left.
        assert!(waits(other).is_err());
    }
}
