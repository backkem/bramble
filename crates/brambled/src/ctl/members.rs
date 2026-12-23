//! The owner's tools over who is a member (decision 0081, section 6), each one connection to the
//! box's console: `brambled ctl <dir> remove <node id> [<key file>]` and `brambled ctl <dir> leave
//! --for-good`.
//!
//! `remove` with a key file is the owner's: the tool asks the box what binds the node's key and
//! the membership closure's heads (`membership <node id>`), signs a taking back of them with the
//! owner secret here, off the box, and types it (`records <text>`). Without a key file it is the
//! box's own act: the console's `remove <node id>`, which its node signs; the box's core takes it
//! only from a box above what it ends: the one that admitted that node or invited it, or one that
//! admitted the admitter or the inviter, and so on up. `leave --for-good` is the console's `leave
//! for-good`: the box takes back its own key. Each prints what the box answered, in the core's
//! words, and fails when the box refused; none writes a file. Whether a taking back is taken is
//! the box's core's alone: the tool decides nothing, and a key that is not the mesh's owner's is
//! refused there.
//!
//! `brambled ctl <dir> cross <key file> [--leave-out <node id>]...` is the owner's crossing from
//! membership version 2 (decision 0081, section 4): the tool asks the box what it read of its old
//! membership (`old-members`: the old mesh, its owner key, the mesh it crosses to and the members
//! the old grant set counted), signs here, off the box, the seed of the key file's mesh and one
//! membership grant per old member but those left out, each on the seed alone, and types them
//! (`records <text>`). The box's core takes them only if they are of the mesh it awaits, which a
//! key that is not the old seed's owner's is not. The other boxes follow by gossip.

use std::io::{BufRead as _, BufReader, Lines, Write as _};
use std::net::TcpStream;
use std::path::Path;

use bramble_access::hook::{Issuer, MeshId, RecordId, Records, Sign, record_id};

use super::{ANSWER_TIME, connect, field, read_key, unhex32};

/// A connection to the box's console that types a line and waits for its reply.
pub(super) struct Console {
    writer: TcpStream,
    lines: Lines<BufReader<TcpStream>>,
}

/// A reply of the node's, and the core's lines (`access …`) the console printed before it.
pub(super) struct Answer {
    /// The reply, or the line that says the node did not take the line (`command-error`).
    pub(super) reply: Result<String, String>,
    pub(super) core: Vec<String>,
    /// The node's `removed` line, if it printed one meanwhile (a box that left for good).
    pub(super) removed: Option<String>,
}

impl Console {
    /// Connects to the box whose directory is `dir`.
    pub(super) fn open(dir: &Path) -> Result<Console, String> {
        let stream = connect(dir)?;
        stream
            .set_read_timeout(Some(ANSWER_TIME))
            .map_err(|e| format!("the connection: {e}"))?;
        let writer = stream
            .try_clone()
            .map_err(|e| format!("the connection: {e}"))?;
        Ok(Console {
            writer,
            lines: BufReader::new(stream).lines(),
        })
    }

    /// Types `line` and waits for the node's `reply command=<word> …`; a line the node does not
    /// take (`command-error`) is an error in its words.
    pub(super) fn ask(&mut self, line: &str, word: &str) -> Result<Answer, String> {
        writeln!(self.writer, "{line}").map_err(|e| format!("typing {word}: {e}"))?;
        let want = format!("reply command={word} ");
        let mut core = Vec::new();
        let mut removed = None;
        self.until(word, |l| {
            if l.starts_with(&want) {
                return Some(Ok(()));
            }
            if l.starts_with("command-error ") {
                return Some(Err(l.to_owned()));
            }
            if l.starts_with("access ") {
                core.push(l.to_owned());
            }
            if l.starts_with("removed ") {
                removed = Some(l.to_owned());
            }
            None
        })
        .map(|reply| Answer {
            reply,
            core,
            removed,
        })
    }

    /// The first line `done` says something of, with what it said.
    pub(super) fn until(
        &mut self,
        what: &str,
        mut done: impl FnMut(&str) -> Option<Result<(), String>>,
    ) -> Result<Result<String, String>, String> {
        for line in self.lines.by_ref() {
            let line = line.map_err(|e| format!("waiting for the box's {what}: {e}"))?;
            if line == "host ctl refused" {
                return Err("the box refused the token".to_owned());
            }
            match done(&line) {
                Some(Ok(())) => return Ok(Ok(line)),
                Some(Err(e)) => return Ok(Err(e)),
                None => {}
            }
        }
        Err(format!("the box closed before its {what}"))
    }

    /// Ends what the tool types; the box's lines already sent still arrive.
    pub(super) fn done(&mut self) {
        let _ = self.writer.shutdown(std::net::Shutdown::Write);
    }
}

/// The owner secret as the access core's signer of records.
struct OwnerSign<'a>(&'a bramble_owner::OwnerSecret);

impl Sign for OwnerSign<'_> {
    fn public(&self) -> [u8; 32] {
        *self.0.owner_key().as_bytes()
    }

    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign_record(to_be_signed)
    }
}

/// Record ids as the node writes them: 64 hex digits each, comma-separated.
fn ids(list: &str) -> Option<Vec<RecordId>> {
    list.split(',')
        .filter(|s| !s.is_empty())
        .map(|hex| unhex32(hex).map(RecordId::from_bytes))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `brambled ctl <dir> remove <node id> [<key file>]`: as the module says.
pub(crate) fn remove(dir: &Path, node: &str, key: Option<&Path>) -> Result<(), String> {
    if unhex32(node).is_none() {
        return Err(format!(
            "{node}: not a node id (64 lower-case hex digits, as the box's `id` prints it)"
        ));
    }
    let Some(key) = key else {
        // The box's own act: its node signs.
        let mut console = Console::open(dir)?;
        let answer = console.ask(&format!("remove {node}"), "remove");
        console.done();
        return said(answer?, "remove");
    };
    let secret = read_key(key)?;
    let mut console = Console::open(dir)?;
    let asked = console.ask(&format!("membership {node}"), "membership")?;
    let reply = asked.reply?;
    let mesh = field(&reply, "mesh")
        .and_then(unhex32)
        .map(MeshId::from_bytes)
        .ok_or("the box is in no mesh: there is nothing to remove it from")?;
    let (Some(ends), Some(heads)) = (
        field(&reply, "records").and_then(ids),
        field(&reply, "heads").and_then(ids),
    ) else {
        return Err(format!("the box's answer is not one: {reply}"));
    };
    if ends.is_empty() {
        return Err(format!("no record of the box's binds node {node}"));
    }
    let back = Issuer::owner(mesh, &OwnerSign(&secret)).taking_back(&ends, &heads);
    drop(secret);
    let id = record_id(mesh, &back).ok_or("the taking back made here is not a record")?;
    let text = Records::new(mesh, vec![back])
        .map_err(|e| format!("the taking back: {e}"))?
        .text();
    let typed = console.ask(&format!("records {text}"), "records");
    console.done();
    let typed = typed?;
    let reply = typed.reply.clone()?;
    for line in &typed.core {
        println!("{line}");
    }
    println!("{reply}");
    if field(&reply, "refused") != Some("0") {
        let first = typed.core.first().map_or(reply.as_str(), String::as_str);
        return Err(format!("the box refused the taking back: {first}"));
    }
    println!("taken-back node={node} record={}", hex(id.as_bytes()));
    Ok(())
}

/// `brambled ctl <dir> cross <key file> [--leave-out <node id>]...`: as the module says. Prints
/// `host crossing …` lines: what the box read, what was signed, the box's answer in its words,
/// and the nodes admitted and left out.
pub(crate) fn cross(dir: &Path, key: &Path, leave_out: &[String]) -> Result<(), String> {
    let mut out_keys = Vec::new();
    for node in leave_out {
        out_keys.push(unhex32(node).ok_or_else(|| {
            format!("--leave-out {node}: not a node id (64 lower-case hex digits)")
        })?);
    }
    let secret = read_key(key)?;
    let mut console = Console::open(dir)?;
    let asked = console.ask("old-members", "old-members")?;
    let reply = asked.reply?;
    if field(&reply, "refused").is_some() {
        let words = field(&reply, "words").map_or(reply.clone(), |w| w.replace("\\x20", " "));
        return Err(format!("the box does not cross: {words}"));
    }
    let (Some(from), Some(awaits), Some(members)) = (
        field(&reply, "from"),
        field(&reply, "mesh"),
        field(&reply, "members").map(|m| {
            m.split(',')
                .filter(|s| !s.is_empty())
                .map(unhex32)
                .collect::<Option<Vec<_>>>()
        }),
    ) else {
        return Err(format!("the box's answer is not one: {reply}"));
    };
    let members = members.ok_or_else(|| format!("the box's answer is not one: {reply}"))?;
    for (node, key) in leave_out.iter().zip(&out_keys) {
        if !members.contains(key) {
            return Err(format!(
                "--leave-out {node}: not one of the {} members of mesh {} the box read",
                members.len(),
                mark(from)
            ));
        }
    }
    println!(
        "host crossing read from={} to={} members={} owner={}",
        mark(from),
        mark(awaits),
        members.len(),
        field(&reply, "owner").map_or("?", |o| o.get(..16).unwrap_or(o)),
    );
    let (mesh, seed) = bramble_owner::seed(&secret);
    let parent = record_id(mesh, &seed).ok_or("the seed made here is not a record")?;
    let admitted: Vec<[u8; 32]> = members
        .iter()
        .filter(|m| !out_keys.contains(m))
        .copied()
        .collect();
    let mut records = vec![seed];
    {
        let signer = OwnerSign(&secret);
        let issuer = Issuer::owner(mesh, &signer);
        records.extend(
            admitted
                .iter()
                .map(|m| issuer.membership(*m, None, &[parent])),
        );
    }
    drop(secret);
    let signed = hex(mesh.as_bytes());
    println!(
        "host crossing signed mesh={} seed=1 grants={} left-out={}",
        mark(&signed),
        admitted.len(),
        out_keys.len()
    );
    let text = Records::new(mesh, records)
        .map_err(|e| format!("the crossing's records: {e}"))?
        .text();
    let typed = console.ask(&format!("records {text}"), "records");
    console.done();
    let typed = typed?;
    for line in &typed.core {
        println!("{line}");
    }
    let reply = typed.reply?;
    println!("{reply}");
    match field(&reply, "refused") {
        Some("0") => {}
        Some(why) => {
            let first = typed.core.first().map_or(why, String::as_str);
            return Err(format!(
                "the box refused the crossing: {}; the key file roots mesh {}, the box awaits {}",
                first.replace("\\x20", " "),
                mark(&signed),
                mark(awaits)
            ));
        }
        None => return Err(format!("the box's answer is not one: {reply}")),
    }
    let ids = |keys: &[[u8; 32]]| keys.iter().map(|k| hex(k)).collect::<Vec<_>>().join(",");
    println!(
        "host crossing done mesh={} from={} admitted={} left-out={}",
        signed,
        from,
        ids(&admitted),
        ids(&out_keys)
    );
    Ok(())
}

/// A mesh's mark: the first 8 hex digits of its id, as `bramble_owner::mesh_mark` writes it.
fn mark(hex: &str) -> &str {
    hex.get(..8).unwrap_or(hex)
}

/// `brambled ctl <dir> leave --for-good`: as the module says. Prints the box's reply, then its
/// `removed` line once its core no longer counts it.
pub(crate) fn leave_for_good(dir: &Path) -> Result<(), String> {
    let mut console = Console::open(dir)?;
    let answer = console.ask("leave for-good", "leave")?;
    let before = answer.removed.clone();
    let left = said(answer, "leave");
    if left.is_ok() {
        let removed = match before {
            Some(line) => Ok(Ok(line)),
            None => console.until("removed line", |l| {
                l.starts_with("removed ").then_some(Ok(()))
            }),
        };
        if let Ok(Ok(line)) = removed {
            println!("{line}");
        }
    }
    console.done();
    left
}

/// Prints the box's answer to a taking back it made itself (`remove`, `leave for-good`), and
/// fails, in the core's words, when it was refused.
fn said(answer: Answer, word: &str) -> Result<(), String> {
    for line in &answer.core {
        println!("{line}");
    }
    let reply = answer.reply?;
    println!("{reply}");
    match field(&reply, "refused") {
        Some(why) => {
            let first = answer.core.first().map_or(why, String::as_str);
            Err(format!("the box refused {word}: {first}"))
        }
        None => Ok(()),
    }
}
