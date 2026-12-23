//! `brambled ctl <box dir> join [<code>|-] [--name <name>]` (decision 0090): a box in no mesh
//! joins one by the code a place of the owner's (a tab) shows. The tool hands the box's meeting
//! device the room to call, through its disk, and shows the short code to compare with the other
//! screen. Once the owner said yes, it takes the answer by `bramble_owner::take_join_answer` (which
//! asks the access core whether the admission is of the owner the code names, the code's tag),
//! types the admission and writes the signaller root, as `ctl enter` does. It holds no key.

use std::io::{BufRead as _, Read as _};
use std::path::Path;
use std::time::{Duration, Instant};

use bramble_native_host::Name;

use super::{field, members, unhex32};

/// How long the tool waits for the room to end: the keeper's five minutes and a margin.
const WAIT: Duration = Duration::from_secs(7 * 60);
/// How often it reads the room's lines.
const EVERY: Duration = Duration::from_millis(250);
/// The longest code it reads from standard input, in bytes.
const CODE_MAX: u64 = 1024;

/// The code: the argument, or one line of standard input for `-` or none (so that it is in no
/// shell's history and no process list).
fn read_code(arg: Option<&str>) -> Result<(String, bramble_owner::JoinCode), String> {
    let text = match arg {
        Some(code) if code != "-" => code.to_owned(),
        _ => {
            let mut line = String::new();
            std::io::stdin()
                .lock()
                .take(CODE_MAX)
                .read_line(&mut line)
                .map_err(|e| format!("reading the code from standard input: {e}"))?;
            line
        }
    };
    let text = text.trim().to_owned();
    let code = bramble_owner::decode_join_code(&text).map_err(|e| match e {
        // A code all the same, of a newer Bramble: its words say what to do.
        bramble_owner::JoinCodeError::UnknownVersion => {
            format!("this join code cannot be used here: {e}")
        }
        _ => format!("this is not a join code: {e}"),
    })?;
    Ok((text, code))
}

/// What the owner is asked about when the box has no name: said once and kept nowhere. Not the
/// machine's host name, which would tell what nobody chose to tell (decision 0093).
const NO_NAME: &str = "a brambled box";

/// Joins the box of `dir` by a code.
pub(crate) fn join(dir: &Path, code: Option<&str>, name: Option<Name>) -> Result<(), String> {
    let (text, code) = read_code(code)?;
    let mut console = members::Console::open(dir)?;
    let id = console.ask("id", "id")?.reply?;
    // The name typed here, which the box takes as its own once it is admitted; or the one it has.
    let asked = match &name {
        Some(name) => name.to_string(),
        None => (console.ask("name", "name")?.reply.ok())
            .and_then(|l| Name::new(&bramble_native_host::name::said(field(&l, "name")?)))
            .map(|name| name.to_string())
            .unwrap_or_else(|| NO_NAME.to_owned()),
    };
    console.done();
    let node = field(&id, "node")
        .and_then(unhex32)
        .ok_or_else(|| format!("the box's id is not a node id: {id}"))?;
    match field(&id, "mesh") {
        Some("none") => {}
        Some(mesh) => {
            return Err(format!(
                "this box is in mesh {} already: a code is for a box in no mesh",
                mesh.get(..16).unwrap_or(mesh)
            ));
        }
        None => return Err(format!("the box did not say its mesh: {id}")),
    }
    let disk = dir.join(bramble_box::MEETING_DISK);
    if !disk.is_dir() {
        return Err(format!(
            "the box has no meeting device: start it with --meet <relay>, then join ({} is \
             missing)",
            disk.display()
        ));
    }
    let said_file = disk.join("join-said");
    let _ = std::fs::remove_file(&said_file);
    let hex: String = node.iter().map(|b| format!("{b:02x}")).collect();
    bramble_native_host::meet::replace_private(
        &disk.join("join"),
        &format!("call {hex}\n{text}\n{asked}\n"),
    )
    .map_err(|e| format!("asking the meeting device: {e}"))?;
    drop(text);
    println!("calling the room of the code");

    let start = Instant::now();
    let mut shown = 0;
    loop {
        if start.elapsed() > WAIT {
            return Err("the room said nothing more in seven minutes: ask for a new code".into());
        }
        std::thread::sleep(EVERY);
        let Ok(text) = std::fs::read_to_string(&said_file) else {
            continue;
        };
        let lines: Vec<&str> = text.lines().collect();
        for line in lines.iter().skip(shown) {
            if let Some(code) = line.strip_prefix("check ") {
                println!("check that the other screen shows {code}");
            } else if let Some(rest) = line.strip_prefix("admitted ") {
                let _ = std::fs::remove_file(&said_file);
                let taken =
                    bramble_owner::take_join_answer(&code, rest).map_err(|e| e.to_string())?;
                return enter(dir, &taken, name.as_ref());
            } else if let Some(words) = line.strip_prefix("ended ") {
                let _ = std::fs::remove_file(&said_file);
                return Err(words.to_owned());
            } else {
                println!("{line}");
            }
        }
        shown = lines.len();
    }
}

/// The owner's answer, taken by `bramble_owner::take_join_answer` (the asking of the core, in
/// the order every phone's host shares): named, entered, and the root written only once the box
/// entered. The name first, so that the first facts the box writes state it (decision 0093).
fn enter(dir: &Path, taken: &bramble_owner::JoinAnswer, name: Option<&Name>) -> Result<(), String> {
    let mut console = members::Console::open(dir)?;
    if name.is_some() {
        console
            .ask(&bramble_native_host::name::name_line(name), "name")?
            .reply?;
    }
    let answer = console.ask(&format!("enter {}", taken.admission_text()), "enter");
    console.done();
    let answer = answer?;
    for line in &answer.core {
        println!("{line}");
    }
    let entered = answer.reply?;
    println!("{entered}");
    if field(&entered, "mesh").is_none() {
        return Err("the box did not enter".to_owned());
    }
    let file = bramble_native_host::meet::root_file(dir);
    bramble_native_host::meet::write_root(&file, taken.root_text())
        .map_err(|e| format!("writing {}: {e}", file.display()))?;
    println!(
        "added: the box meets its key's other boxes and tabs at the relay it was started with \
         (the code's is {})",
        taken.relay()
    );
    Ok(())
}
