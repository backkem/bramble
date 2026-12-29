//! The way to a running program: a loopback port, and a file beside it that names the port and a token of 128 random
//! bits, as `brambled`'s `ctl` has it (decision 0053). The file lies in the person's own directory; who can read it may
//! drive the program. A client sends the token, then steps, a line each, and gets a line of JSON for each.
//!
//! A program that was started as any other is takes one step alone, `show`, which its second start asks for. The rest is
//! for one that was started to be steered. And the program proves itself too, by a second secret of the file: a port may be another
//! program's by now, and what is typed is not for that.

use crate::steps::Hand;
use serde_json::json;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::thread;
use std::time::{Duration, Instant};

/// The first line of the file: its kind and version.
const MAGIC: &str = "bramble-window 2";
/// How long a client has to send its token.
const TOKEN_TIME: Duration = Duration::from_secs(5);
/// The longest line that is read.
const LONGEST: u64 = 64 << 10;

/// How long the program's end waits for the answers that are being written.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// A program that can be reached, until this is dropped.
pub(crate) struct Control {
    file: PathBuf,
    /// Read by each that does a step, until its answer is written.
    answers: Arc<RwLock<()>>,
}

impl Drop for Control {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
        // A step may have been what ended the program: whoever asked for it is to hear that it did.
        let until = Instant::now() + LAST_WORDS;
        while self.answers.try_write().is_err() && Instant::now() < until {
            thread::sleep(Duration::from_millis(2));
        }
    }
}

/// The file of the program of this name, in this directory.
fn file(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let plain = |one: char| one.is_ascii_alphanumeric() || one == '-';
    if name.is_empty() || !name.chars().all(plain) {
        return Err(format!("{name:?} is no name: letters, digits and `-`"));
    }
    Ok(dir.join(format!("{name}.control")))
}

/// 128 bits of the system's generator.
fn secret() -> Result<String, String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| format!("the system's random bytes: {e}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Whether they are the same, in a time that does not say where they differ.
fn same(one: &str, other: &str) -> bool {
    let pairs = one.bytes().zip(other.bytes());
    one.len() == other.len() && pairs.fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

/// Whether one of this name runs.
pub(crate) fn runs(dir: &Path, name: &str) -> bool {
    connect(dir, name).is_ok()
}

/// Has the one of this name, of the program with this directory, do the steps that come to it: all, or `show` alone, unless it is
/// `steered`. `quit` is called for the step of that name.
///
/// # Errors
/// There is one of that name, or no port or file is to be had.
pub(crate) fn open(
    dir: &Path,
    name: &str,
    hand: Hand,
    steered: bool,
    quit: impl Fn() + Clone + Send + 'static,
) -> Result<Control, String> {
    let file = file(dir, name)?;
    if runs(dir, name) {
        return Err(format!(
            "one of the name {name:?} is running; `--name` gives another"
        ));
    }
    let wrong = |error: io::Error| format!("the remote control: {error}");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(wrong)?;
    let address = listener.local_addr().map_err(wrong)?;
    let secrets = Arc::new((secret()?, secret()?));
    let (token, proof) = &*secrets;
    write_private(&file, &format!("{MAGIC}\n{address}\n{token}\n{proof}\n"))
        .map_err(|error| format!("{}: {error}", file.display()))?;
    let answers = Arc::new(RwLock::new(()));
    let writes = Arc::clone(&answers);
    thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let (hand, secrets, quit) = (hand.clone(), Arc::clone(&secrets), quit.clone());
            let writes = Arc::clone(&writes);
            thread::spawn(move || {
                let _ = serve(client, &secrets, &hand, steered, &writes, &quit);
            });
        }
    });
    Ok(Control { file, answers })
}

fn serve(
    client: TcpStream,
    (token, proof): &(String, String),
    hand: &Hand,
    steered: bool,
    writes: &RwLock<()>,
    quit: &impl Fn(),
) -> io::Result<()> {
    client.set_nodelay(true)?;
    client.set_read_timeout(Some(TOKEN_TIME))?;
    let mut answers = client.try_clone()?;
    let mut lines = BufReader::new(client);
    let said = line(&mut lines)?.unwrap_or_default();
    if !same(said.trim_end(), token) {
        return answers.write_all(b"refused\n");
    }
    lines.get_ref().set_read_timeout(None)?;
    writeln!(answers, "{proof}")?;
    while let Some(line) = line(&mut lines)? {
        let answer = {
            let _written = writes.read().unwrap_or_else(PoisonError::into_inner);
            let answer = match steered {
                true => hand.step(&line),
                false => shows(hand, &line),
            };
            if let Some((answer, _)) = &answer {
                writeln!(answers, "{answer}")?;
            }
            answer
        };
        let quits = steered && line.trim() == "quit";
        if quits || answer.is_some_and(|(answer, _)| answer["ends"] == true) {
            quit();
        }
    }
    Ok(())
}

/// The one step of a program that nobody said is steered. Its answer says no more than whether it is done.
fn shows(hand: &Hand, line: &str) -> Option<(serde_json::Value, bool)> {
    if line.trim() != "show" {
        let error = "this program is not steered: it takes `show` alone, unless it is started with --steered";
        return Some((json!({ "error": error, "ok": false }), false));
    }
    let (_, ok) = hand.step(line)?;
    Some((json!({ "ok": ok, "step": "show" }), ok))
}

/// The next line, if one comes.
fn line(from: &mut impl io::BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    let had = io::Read::take(from, LONGEST).read_line(&mut line)?;
    Ok((had > 0).then_some(line))
}

/// The running program of this name, which knows its client.
fn connect(dir: &Path, name: &str) -> Result<(BufReader<TcpStream>, TcpStream), String> {
    let none = || format!("no window of the name {name:?} is running");
    let said = std::fs::read_to_string(file(dir, name)?).map_err(|_| none())?;
    let mut said = said.lines();
    let mut next = || said.next().unwrap_or_default();
    let (magic, address, token, proof) = (next(), next(), next(), next());
    if magic != MAGIC || proof.is_empty() {
        return Err(none());
    }
    let address = address.parse().map_err(|_| none())?;
    let patience = Duration::from_secs(2);
    let mut to = TcpStream::connect_timeout(&address, patience).map_err(|_| none())?;
    let wrong = |error: io::Error| format!("the remote control: {error}");
    to.set_nodelay(true).map_err(wrong)?;
    writeln!(to, "{token}").map_err(wrong)?;
    let mut from = BufReader::new(to.try_clone().map_err(wrong)?);
    // Whoever has the port now may be another program, which does not know the second secret.
    from.get_ref()
        .set_read_timeout(Some(patience))
        .map_err(wrong)?;
    match line(&mut from) {
        Ok(Some(first)) if same(first.trim_end(), proof) => {}
        _ => return Err(none()),
    }
    // Of the one that is read: on Windows each of the two has its own.
    from.get_ref().set_read_timeout(None).map_err(wrong)?;
    Ok((from, to))
}

/// Has the running program of this name do these steps, and prints an answer to each. Whether all went well: it stops at
/// the first that did not.
pub(crate) fn send(
    dir: &Path,
    name: &str,
    steps: impl Iterator<Item = String>,
) -> Result<bool, String> {
    let (mut from, mut to) = connect(dir, name)?;
    for step in steps {
        let is_none = step.trim().is_empty() || step.trim_start().starts_with('#');
        if is_none {
            continue;
        }
        let gone = |_| "the program is gone".to_owned();
        writeln!(to, "{step}").map_err(gone)?;
        let mut answer = String::new();
        from.read_line(&mut answer).map_err(gone)?;
        if answer.is_empty() {
            return Err("the program is gone".to_owned());
        }
        print!("{answer}");
        let ok = serde_json::from_str::<serde_json::Value>(&answer);
        if ok.is_ok_and(|answer| answer["ok"] != true) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Writes a file that this person alone may read: on Windows by where it lies.
fn write_private(file: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        crate::home::make(dir)?;
    }
    // Not over another's: who may read a file that is there stays as it was.
    let _ = std::fs::remove_file(file);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)?.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A control over nothing: what gets as far as the hand is counted, and goes no further.
    fn over(dir: &Path, steered: bool) -> (Control, Arc<Mutex<usize>>, Arc<Mutex<usize>>) {
        let (told, ended) = (
            Arc::<Mutex<usize>>::default(),
            Arc::<Mutex<usize>>::default(),
        );
        let (count, ends) = (Arc::clone(&told), Arc::clone(&ended));
        let hand = Hand::new(Arc::new(move |_| *count.lock().unwrap() += 1), None);
        let quit = move || *ends.lock().unwrap() += 1;
        (open(dir, "main", hand, steered, quit).unwrap(), told, ended)
    }

    fn asks(dir: &Path, step: &str) -> String {
        let (mut from, mut to) = connect(dir, "main").unwrap();
        writeln!(to, "{step}").unwrap();
        line(&mut from).unwrap().unwrap()
    }

    fn dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("bramble-window-{name}-{}", std::process::id()))
    }

    #[test]
    fn one_that_nobody_said_is_steered_takes_show_alone() {
        let dir = dir("unsteered");
        let (control, told, ended) = over(&dir, false);
        let file = dir.join("written");
        let writes = ["picture", "clipboard to", "sound", "pace"];
        let writes = writes.map(|step| format!("{step} {}", file.display()));
        let steps = [
            "press Add",
            "type x",
            "tree",
            "text",
            "help",
            "quit",
            "show x",
        ];
        for step in steps.map(str::to_owned).iter().chain(&writes) {
            let answer = asks(&dir, step);
            assert!(
                answer.contains("not steered") && answer.contains("--steered"),
                "{answer}"
            );
        }
        assert_eq!((*told.lock().unwrap(), *ended.lock().unwrap()), (0, 0));
        assert!(!file.exists());
        asks(&dir, "show");
        assert!(*told.lock().unwrap() > 0, "it is done");
        drop(control);

        let (control, told, ended) = over(&dir, true);
        assert!(!asks(&dir, "tree").contains("not steered"));
        asks(&dir, "quit");
        assert!(*told.lock().unwrap() > 0 && *ended.lock().unwrap() == 1);
        drop(control);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The port was given to another program, which answers whatever a program of ours is known to say.
    #[test]
    fn a_program_that_knows_the_port_alone_is_given_no_step() {
        let dir = dir("another");
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = door.local_addr().unwrap();
        let says = format!("{MAGIC}\n{address}\nthe token\nthe proof\n");
        write_private(&dir.join("main.control"), &says).unwrap();
        let hears = thread::spawn(move || {
            let (mut client, _) = door.accept().unwrap();
            client.write_all(format!("{MAGIC}\n").as_bytes()).unwrap();
            io::read_to_string(client).unwrap()
        });
        let sent = send(&dir, "main", ["type a secret".to_owned()].into_iter());
        assert!(sent.is_err());
        assert_eq!(hears.join().unwrap(), "the token\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
