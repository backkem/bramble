//! The node's state over a disk of files: kept in memory, kept on the disk as files written once
//! (decision 0053).
//!
//! A [`Store`] answers `get` and `scan` from memory. A `write` is one new file, `log-<seq>`,
//! durable and whole when the disk's write returns, or absent; nothing is ever changed in place.
//! Behind the writes, three steps bound what the disk holds and what a write costs:
//!
//! 1. **Runs.** When the logs since the last run reach [`Policy::run_logs`] files or
//!    [`Policy::run_bytes`] bytes, they are merged into one `run-<first>-<last>` (each key's last
//!    change) and removed.
//! 2. **Merged runs.** Whenever the newest run is at least half the size of the one before it,
//!    the two are merged into one, and so on: the runs' sizes at least double from the newest to
//!    the oldest, so there are at most about log2 of their bytes over the smallest run's of them,
//!    and each byte is rewritten about that many times.
//! 3. **Snapshots.** When the runs and logs since the last snapshot hold as many bytes as that
//!    snapshot, every entry is written as `snap-<seq>.<part>` files of at most
//!    [`Policy::part_bytes`] and then their manifest `snap-<seq>`; the snapshot before it and the
//!    runs and logs after that one are kept (two generations), and everything older is removed.
//!
//! So a write of `w` bytes costs its log (`w` plus about 50 bytes), its run, its merges and its
//! share of the snapshots, a few times `w` in all, whatever the state's size; and the disk holds
//! the state about two to three times over at most (decision 0053, "The cost of copy on write").
//!
//! **The rule a person can follow** ([`Store::open`]): *the newest snapshot whose manifest and
//! parts are all there and whose hashes hold; then, from the write after it, the longest run or
//! the log that starts at the next write, as long as one is whole; up to the first write for
//! which none is.* Every file that is damaged or that holds writes past that point is set aside as
//! `lost-<name>`, kept and not deleted, and [`Report`] says so. If the disk holds state files but
//! no snapshot holds and the writes do not start at the first, the store refuses to open: an
//! empty state would be a new node.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

/// A state's entries: values by key, in key order.
pub type Entries = BTreeMap<Vec<u8>, Vec<u8>>;

use crate::format::{Change, Damage, File, Name, PartRef, decode, encode, sha256};

/// Why the disk did not do what was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The disk has no room. Nothing was changed.
    Full,
    /// The disk failed, or the store refuses; the text says how, for people.
    Failed(String),
}

/// A disk of files, as the store uses it: whole files under names, each written at once.
pub trait Files {
    /// The file's bytes, or `None` if there is no such file.
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, Failure>;
    /// Writes `bytes` under `name`, whole: durable when it returns `Ok`, absent or whole after
    /// a stop during the call.
    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), Failure>;
    /// Removes the file; one that is not there is no error.
    fn remove(&mut self, name: &str) -> Result<(), Failure>;
    /// Every file's name, in ascending order.
    fn names(&mut self) -> Result<Vec<String>, Failure>;
}

/// When the store merges and snapshots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// The logs merged into a run once there are this many.
    pub run_logs: usize,
    /// The logs merged into a run once they hold this many bytes.
    pub run_bytes: u64,
    /// The largest snapshot part, in bytes (a disk's value is at most 16 MiB).
    pub part_bytes: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            run_logs: 64,
            run_bytes: 1 << 20,
            part_bytes: 4 << 20,
        }
    }
}

/// What opening the store found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The snapshot it started from, if one held.
    pub snapshot: Option<u64>,
    /// The last write it applied.
    pub applied: u64,
    /// The runs and logs it applied after the snapshot.
    pub files: usize,
    /// Files that did not hold, and why.
    pub damaged: Vec<(String, Damage)>,
    /// Files set aside as `lost-<name>`: damaged, or past the last write applied.
    pub set_aside: Vec<String>,
    /// `lost-*` files already on the disk.
    pub lost_before: usize,
}

impl Report {
    /// Whether it found anything a person should hear of.
    pub fn troubled(&self) -> bool {
        !self.damaged.is_empty() || !self.set_aside.is_empty()
    }

    /// The node's line about it: `disk-recovered disk=<disk> snapshot=<seq or none>
    /// applied=<seq> files=<n> damaged=<name:why,...> lost=<names>`, the writes' numbers in the
    /// 16 hexadecimal digits the files' names use.
    pub fn line(&self, disk: &str) -> String {
        let damaged: Vec<String> = self
            .damaged
            .iter()
            .map(|(n, d)| format!("{n}:{}", damage_word(*d)))
            .collect();
        format!(
            "disk-recovered disk={disk} snapshot={} applied={:016x} files={} damaged={} lost={}",
            self.snapshot
                .map_or("none".to_string(), |s| format!("{s:016x}")),
            self.applied,
            self.files,
            if damaged.is_empty() {
                "-".to_string()
            } else {
                damaged.join(",")
            },
            if self.set_aside.is_empty() {
                "-".to_string()
            } else {
                self.set_aside.join(",")
            },
        )
    }
}

fn damage_word(d: Damage) -> &'static str {
    match d {
        Damage::Short => "short",
        Damage::Hash => "hash",
        Damage::Form => "form",
    }
}

/// A run since the last snapshot.
#[derive(Clone, Copy, Debug)]
struct RunRef {
    first: u64,
    last: u64,
    bytes: u64,
}

/// The state, in memory, and where it stands on the disk.
#[derive(Debug)]
pub struct Store {
    map: BTreeMap<Vec<u8>, Vec<u8>>,
    /// The last write committed.
    seq: u64,
    /// The newest snapshot's write and its bytes (0 and 0: none).
    base: (u64, u64),
    /// The logs since the last run: each one's write, changes and bytes.
    logs: Vec<(u64, Vec<Change>, u64)>,
    /// The runs since the last snapshot, oldest first.
    runs: Vec<RunRef>,
    policy: Policy,
}

/// The file `name` decoded, or why not: `Ok(None)` if there is no such file.
fn load(files: &mut impl Files, name: &str) -> Result<Option<Result<File, Damage>>, Failure> {
    Ok(files.read(name)?.map(|bytes| decode(&bytes)))
}

impl Store {
    /// Opens the state on `files` by the rule above, setting aside what does not hold. `Err`
    /// when the disk fails, or when it holds state files of which nothing can be recovered.
    pub fn open(files: &mut impl Files, policy: Policy) -> Result<(Store, Report), Failure> {
        let names = files.names()?;
        let mut report = Report {
            lost_before: names.iter().filter(|n| n.starts_with("lost-")).count(),
            ..Report::default()
        };
        let parsed: Vec<Name> = names.iter().filter_map(|n| Name::parse(n)).collect();
        let mut damaged: BTreeMap<String, Damage> = BTreeMap::new();

        // The newest snapshot that holds whole.
        let mut snaps: Vec<u64> = parsed
            .iter()
            .filter_map(|n| match n {
                Name::Snap(s) => Some(*s),
                _ => None,
            })
            .collect();
        snaps.sort_unstable_by(|a, b| b.cmp(a));
        let mut map = BTreeMap::new();
        let mut base = (0u64, 0u64);
        // Snapshots that did not hold go aside whole: their manifest and every part.
        let mut failed: Vec<u64> = Vec::new();
        for seq in &snaps {
            if let Some((entries, bytes)) = read_snapshot(files, *seq, &mut damaged)? {
                map = entries;
                base = (*seq, bytes);
                report.snapshot = Some(*seq);
                break;
            }
            failed.push(*seq);
        }

        // The chain after it.
        let mut seq = base.0;
        let mut logs: Vec<(u64, Vec<Change>, u64)> = Vec::new();
        let mut runs: Vec<RunRef> = Vec::new();
        loop {
            let next = seq + 1;
            let mut candidates: Vec<Name> = parsed
                .iter()
                .filter(|n| matches!(n, Name::Run(a, _) if *a == next))
                .copied()
                .collect();
            candidates.sort_unstable_by(|a, b| b.cmp(a));
            if parsed.contains(&Name::Log(next)) {
                candidates.push(Name::Log(next));
            }
            let mut applied = false;
            for name in candidates {
                let text = name.text();
                match load(files, &text)? {
                    Some(Ok(File::Run {
                        first,
                        last,
                        changes,
                    })) if Name::Run(first, last) == name => {
                        let bytes = encode(&File::Run {
                            first,
                            last,
                            changes: changes.clone(),
                        })
                        .len() as u64;
                        apply(&mut map, &changes);
                        // Logs before a run (a stop left them): applied, and left on the disk
                        // for the next snapshot to remove, but merged into no run.
                        logs.clear();
                        runs.push(RunRef { first, last, bytes });
                        seq = last;
                    }
                    Some(Ok(File::Log { seq: s, changes })) if Name::Log(s) == name => {
                        let bytes = encode(&File::Log {
                            seq: s,
                            changes: changes.clone(),
                        })
                        .len() as u64;
                        apply(&mut map, &changes);
                        logs.push((s, changes, bytes));
                        seq = s;
                    }
                    Some(Ok(_)) => {
                        damaged.insert(text, Damage::Form);
                        continue;
                    }
                    Some(Err(d)) => {
                        damaged.insert(text, d);
                        continue;
                    }
                    None => continue,
                }
                report.files += 1;
                applied = true;
                break;
            }
            if !applied {
                break;
            }
        }
        report.applied = seq;

        // Nothing holds, yet there were state files: refuse.
        let any_state = !parsed.is_empty();
        if report.snapshot.is_none() && seq == 0 && any_state {
            let found: Vec<String> = parsed.iter().take(8).map(|n| n.text()).collect();
            return Err(Failure::Failed(format!(
                "the state cannot be recovered: no snapshot holds and no write from the first is \
                 whole ({} state files, {} damaged, among them {}); move them away to start a \
                 new node",
                parsed.len(),
                damaged.len(),
                found.join(" ")
            )));
        }

        // Set aside what is damaged, and what holds writes past the last one applied.
        let mut aside: Vec<String> = damaged.keys().cloned().collect();
        for n in &parsed {
            let past = match *n {
                Name::Log(s) => s > seq,
                Name::Run(_, b) => b > seq,
                Name::Snap(s) | Name::Part(s, _) => s > seq || failed.contains(&s),
            };
            if past {
                aside.push(n.text());
            }
        }
        aside.sort();
        aside.dedup();
        for name in &aside {
            set_aside(files, name, &names)?;
        }
        report.damaged = damaged.into_iter().collect();
        report.set_aside = aside;

        Ok((
            Store {
                map,
                seq,
                base,
                logs,
                runs,
                policy,
            },
            report,
        ))
    }

    /// The value under `key`.
    pub fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.map.get(key).map(Vec::as_slice)
    }

    /// The entries whose keys start with `prefix` and come after `after`, in key order: at most
    /// `limit` of them and `max_bytes` of keys and values, but at least one if there is one.
    pub fn scan(
        &self,
        prefix: &[u8],
        after: Option<&[u8]>,
        limit: usize,
        max_bytes: usize,
    ) -> Vec<(Vec<u8>, Vec<u8>)> {
        use core::ops::Bound;
        let lower = match after {
            Some(a) if a >= prefix => Bound::Excluded(a.to_vec()),
            _ => Bound::Included(prefix.to_vec()),
        };
        let mut out = Vec::new();
        let mut bytes = 0usize;
        for (k, v) in self.map.range((lower, Bound::Unbounded)) {
            if !k.starts_with(prefix) || out.len() >= limit {
                break;
            }
            let size = k.len().saturating_add(v.len());
            if !out.is_empty() && bytes.saturating_add(size) > max_bytes {
                break;
            }
            bytes = bytes.saturating_add(size);
            out.push((k.clone(), v.clone()));
        }
        out
    }

    /// How many entries the state holds.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether the state holds no entry.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Commits `changes` as one write: one new file. When it returns `Ok` the write is durable;
    /// on `Err` nothing changed. Then merges and snapshots as the policy says; a failure there
    /// leaves the files as they were and is tried again at the next write.
    pub fn write(&mut self, files: &mut impl Files, changes: Vec<Change>) -> Result<(), Failure> {
        let seq = self.seq + 1;
        let file = File::Log { seq, changes };
        let bytes = encode(&file);
        files.write(&Name::Log(seq).text(), &bytes)?;
        let File::Log { changes, .. } = file else {
            return Ok(());
        };
        apply(&mut self.map, &changes);
        self.seq = seq;
        self.logs.push((seq, changes, bytes.len() as u64));
        let _ = self.tidy(files);
        Ok(())
    }

    /// The merges and the snapshot the policy asks for now.
    fn tidy(&mut self, files: &mut impl Files) -> Result<(), Failure> {
        let log_bytes: u64 = self.logs.iter().map(|(_, _, b)| *b).sum();
        if self.logs.len() >= self.policy.run_logs || log_bytes >= self.policy.run_bytes {
            self.merge_logs(files)?;
            while self.runs.len() >= 2 {
                let (a, b) = (
                    self.runs[self.runs.len() - 2],
                    self.runs[self.runs.len() - 1],
                );
                if b.bytes.saturating_mul(2) < a.bytes {
                    break;
                }
                self.merge_runs(files, a, b)?;
            }
        }
        let since: u64 = self.runs.iter().map(|r| r.bytes).sum::<u64>()
            + self.logs.iter().map(|(_, _, b)| *b).sum::<u64>();
        if !self.runs.is_empty() && since >= self.base.1 {
            self.snapshot(files)?;
        }
        Ok(())
    }

    /// The logs since the last run, as one run.
    fn merge_logs(&mut self, files: &mut impl Files) -> Result<(), Failure> {
        let (Some(first), Some(last)) = (self.logs.first(), self.logs.last()) else {
            return Ok(());
        };
        let (first, last) = (first.0, last.0);
        let mut merged: BTreeMap<Vec<u8>, Change> = BTreeMap::new();
        for (_, changes, _) in &self.logs {
            for c in changes {
                merged.insert(c.key().to_vec(), c.clone());
            }
        }
        let bytes = encode(&File::Run {
            first,
            last,
            changes: merged.into_values().collect(),
        });
        files.write(&Name::Run(first, last).text(), &bytes)?;
        for (s, _, _) in self.logs.drain(..) {
            files.remove(&Name::Log(s).text())?;
        }
        self.runs.push(RunRef {
            first,
            last,
            bytes: bytes.len() as u64,
        });
        Ok(())
    }

    /// Runs `a` and `b` (the newer), the last two, as one.
    fn merge_runs(&mut self, files: &mut impl Files, a: RunRef, b: RunRef) -> Result<(), Failure> {
        let older = read_run(files, a)?;
        let newer = read_run(files, b)?;
        let mut merged: BTreeMap<Vec<u8>, Change> = BTreeMap::new();
        for c in older.into_iter().chain(newer) {
            merged.insert(c.key().to_vec(), c);
        }
        let bytes = encode(&File::Run {
            first: a.first,
            last: b.last,
            changes: merged.into_values().collect(),
        });
        files.write(&Name::Run(a.first, b.last).text(), &bytes)?;
        files.remove(&Name::Run(a.first, a.last).text())?;
        files.remove(&Name::Run(b.first, b.last).text())?;
        self.runs.truncate(self.runs.len() - 2);
        self.runs.push(RunRef {
            first: a.first,
            last: b.last,
            bytes: bytes.len() as u64,
        });
        Ok(())
    }

    /// Every entry as of the last write: its parts, then its manifest; then what is older than
    /// the snapshot before it goes.
    fn snapshot(&mut self, files: &mut impl Files) -> Result<(), Failure> {
        let seq = self.seq;
        let mut parts: Vec<PartRef> = Vec::new();
        let mut entries: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        let mut size = 0u64;
        let mut total = 0u64;
        for (k, v) in &self.map {
            let add = (k.len() + v.len() + 8) as u64;
            if !entries.is_empty() && size + add > self.policy.part_bytes {
                total += write_part(files, seq, &mut entries, &mut parts)?;
                size = 0;
            }
            size += add;
            entries.push((k.clone(), v.clone()));
        }
        if !entries.is_empty() || parts.is_empty() {
            total += write_part(files, seq, &mut entries, &mut parts)?;
        }
        files.write(&Name::Snap(seq).text(), &encode(&File::Snap { seq, parts }))?;

        // Two generations: the snapshot before this one stays, with the runs and logs after it.
        let keep_from = self.base.0;
        for name in files.names()? {
            let old = match Name::parse(&name) {
                Some(Name::Snap(s) | Name::Part(s, _)) => s < keep_from,
                Some(Name::Run(_, b)) => b <= keep_from,
                Some(Name::Log(s)) => s <= keep_from,
                None => false,
            };
            if old {
                files.remove(&name)?;
            }
        }
        self.base = (seq, total);
        self.runs.clear();
        self.logs.clear();
        Ok(())
    }

    /// The last write committed.
    pub fn seq(&self) -> u64 {
        self.seq
    }
}

/// The changes of run `r`, read back from its file.
fn read_run(files: &mut impl Files, r: RunRef) -> Result<Vec<Change>, Failure> {
    let name = Name::Run(r.first, r.last).text();
    match load(files, &name)? {
        Some(Ok(File::Run { changes, .. })) => Ok(changes),
        _ => Err(Failure::Failed(format!("{name} does not read back"))),
    }
}

/// Writes `entries` as the next part of snapshot `seq`, notes it in `parts`; its bytes.
fn write_part(
    files: &mut impl Files,
    seq: u64,
    entries: &mut Vec<(Vec<u8>, Vec<u8>)>,
    parts: &mut Vec<PartRef>,
) -> Result<u64, Failure> {
    let index = u32::try_from(parts.len()).unwrap_or(u32::MAX);
    let bytes = encode(&File::Part {
        seq,
        index,
        entries: core::mem::take(entries),
    });
    files.write(&Name::Part(seq, index).text(), &bytes)?;
    parts.push(PartRef {
        size: bytes.len() as u64,
        hash: sha256(&bytes),
    });
    Ok(bytes.len() as u64)
}

/// The entries of snapshot `seq` and the bytes of its parts, if its manifest and every part are
/// whole; what is not is noted in `damaged`.
fn read_snapshot(
    files: &mut impl Files,
    seq: u64,
    damaged: &mut BTreeMap<String, Damage>,
) -> Result<Option<(Entries, u64)>, Failure> {
    let name = Name::Snap(seq).text();
    let parts = match load(files, &name)? {
        Some(Ok(File::Snap { seq: s, parts })) if s == seq => parts,
        Some(Ok(_)) => {
            damaged.insert(name, Damage::Form);
            return Ok(None);
        }
        Some(Err(d)) => {
            damaged.insert(name, d);
            return Ok(None);
        }
        None => return Ok(None),
    };
    let mut map = BTreeMap::new();
    let mut bytes = 0u64;
    let mut last: Option<Vec<u8>> = None;
    for (i, want) in parts.iter().enumerate() {
        let index = u32::try_from(i).unwrap_or(u32::MAX);
        let part = Name::Part(seq, index).text();
        let Some(raw) = files.read(&part)? else {
            damaged.insert(name, Damage::Short);
            return Ok(None);
        };
        if raw.len() as u64 != want.size || sha256(&raw) != want.hash {
            damaged.insert(part, Damage::Hash);
            return Ok(None);
        }
        match decode(&raw) {
            Ok(File::Part {
                seq: s,
                index: n,
                entries,
            }) if s == seq && n == index => {
                for (k, v) in entries {
                    if last.as_ref().is_some_and(|l| *l >= k) {
                        damaged.insert(part, Damage::Form);
                        return Ok(None);
                    }
                    last = Some(k.clone());
                    map.insert(k, v);
                }
            }
            Ok(_) => {
                damaged.insert(part, Damage::Form);
                return Ok(None);
            }
            Err(d) => {
                damaged.insert(part, d);
                return Ok(None);
            }
        }
        bytes += raw.len() as u64;
    }
    Ok(Some((map, bytes)))
}

/// Sets `name` aside as `lost-<name>`: its bytes copied, then the file removed. A stop between
/// the two leaves both; the next open sets the same file aside again and finds its copy there.
fn set_aside(files: &mut impl Files, name: &str, names: &[String]) -> Result<(), Failure> {
    let Some(bytes) = files.read(name)? else {
        return Ok(());
    };
    let mut target = format!("lost-{name}");
    let mut k = 0u32;
    while names.contains(&target) {
        if files.read(&target)?.as_deref() == Some(bytes.as_slice()) {
            return files.remove(name);
        }
        k += 1;
        target = format!("lost-{name}.{k}");
    }
    files.write(&target, &bytes)?;
    files.remove(name)
}

fn apply(map: &mut BTreeMap<Vec<u8>, Vec<u8>>, changes: &[Change]) {
    for c in changes {
        match c {
            Change::Set(k, v) => {
                map.insert(k.clone(), v.clone());
            }
            Change::Delete(k) => {
                map.remove(k);
            }
        }
    }
}

/// The files of a state that holds `records` and nothing else: one log, the first write. What a
/// box that comes with something on its disk starts from.
pub fn initial(records: &[(&[u8], &[u8])]) -> Vec<(String, Vec<u8>)> {
    if records.is_empty() {
        return Vec::new();
    }
    let changes = records
        .iter()
        .map(|(k, v)| Change::Set(k.to_vec(), v.to_vec()))
        .collect();
    let file = File::Log { seq: 1, changes };
    alloc::vec![(Name::Log(1).text(), encode(&file))]
}

/// Files held in memory: for tests, and for reading a disk's image back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryFiles {
    /// The files, by name.
    pub files: BTreeMap<String, Vec<u8>>,
    /// The bytes written so far, for measures.
    pub written: u64,
}

impl Files for MemoryFiles {
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, Failure> {
        Ok(self.files.get(name).cloned())
    }

    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), Failure> {
        self.written += bytes.len() as u64;
        self.files.insert(name.into(), bytes.to_vec());
        Ok(())
    }

    fn remove(&mut self, name: &str) -> Result<(), Failure> {
        self.files.remove(name);
        Ok(())
    }

    fn names(&mut self) -> Result<Vec<String>, Failure> {
        Ok(self.files.keys().cloned().collect())
    }
}

/// The state a disk's files hold, by the rule, without changing them: what the scenario harness
/// reads back from a box's disk. `Err` with the reason when nothing can be recovered.
pub fn recover(files: &BTreeMap<String, Vec<u8>>) -> Result<Entries, String> {
    let mut copy = MemoryFiles {
        files: files.clone(),
        written: 0,
    };
    match Store::open(&mut copy, Policy::default()) {
        Ok((store, _)) => Ok(store.map),
        Err(Failure::Failed(t)) => Err(t),
        Err(Failure::Full) => Err("full".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use proptest::prelude::*;

    /// A small policy, so that a few writes reach runs, merges and snapshots of several parts.
    const SMALL: Policy = Policy {
        run_logs: 3,
        run_bytes: 600,
        part_bytes: 120,
    };

    /// Every write and removal a store made, in order.
    #[derive(Default)]
    struct Recording {
        files: MemoryFiles,
        ops: Vec<(String, Option<Vec<u8>>)>,
    }

    impl Files for Recording {
        fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, Failure> {
            self.files.read(name)
        }
        fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), Failure> {
            self.ops.push((name.into(), Some(bytes.to_vec())));
            self.files.write(name, bytes)
        }
        fn remove(&mut self, name: &str) -> Result<(), Failure> {
            self.ops.push((name.into(), None));
            self.files.remove(name)
        }
        fn names(&mut self) -> Result<Vec<String>, Failure> {
            self.files.names()
        }
    }

    fn write_strategy() -> impl Strategy<Value = Vec<Change>> {
        let key = prop::collection::vec(0u8..6, 1..3);
        let change = prop_oneof![
            3 => (key.clone(), prop::collection::vec(any::<u8>(), 0..40))
                .prop_map(|(k, v)| Change::Set(k, v)),
            1 => key.prop_map(Change::Delete),
        ];
        prop::collection::vec(change, 1..5)
    }

    /// Runs `writes` on a fresh store; the states after each write (index 0: empty) and the
    /// recording.
    fn run(writes: &[Vec<Change>]) -> (Vec<Entries>, Recording) {
        let mut rec = Recording::default();
        let (mut store, report) = Store::open(&mut rec, SMALL).expect("a fresh store opens");
        assert!(!report.troubled());
        let mut states = vec![BTreeMap::new()];
        for w in writes {
            store.write(&mut rec, w.clone()).expect("a write");
            let mut next = states.last().cloned().unwrap_or_default();
            apply(&mut next, w);
            states.push(next);
            assert_eq!(store.map, *states.last().expect("a state"));
        }
        (states, rec)
    }

    fn reopen(files: &BTreeMap<String, Vec<u8>>) -> Result<(Store, Report, MemoryFiles), Failure> {
        let mut copy = MemoryFiles {
            files: files.clone(),
            written: 0,
        };
        let (store, report) = Store::open(&mut copy, SMALL)?;
        Ok((store, report, copy))
    }

    proptest! {
        /// The files hold exactly what was written, and the store goes on from them as from
        /// where it was.
        #[test]
        fn reopening_gives_what_was_written(writes in prop::collection::vec(write_strategy(), 1..40)) {
            let (states, rec) = run(&writes);
            let (mut store, report, mut files) = reopen(&rec.files.files).expect("it opens");
            prop_assert!(!report.troubled(), "{report:?}");
            prop_assert_eq!(&store.map, states.last().expect("a state"));
            prop_assert_eq!(report.applied, writes.len() as u64);
            store.write(&mut files, vec![Change::Set(vec![9], vec![9])]).expect("a write");
            let (again, _, _) = reopen(&files.files).expect("it opens again");
            prop_assert_eq!(again.map.get(&[9u8][..]).map(Vec::as_slice), Some(&[9u8][..]));
        }

        /// A stop after any call the store made to the disk recovers the state of the last
        /// write whose log was written: no step after a write loses it, none half-applies one.
        #[test]
        fn any_prefix_of_the_calls_recovers_a_committed_state(
            writes in prop::collection::vec(write_strategy(), 1..25),
        ) {
            let (states, rec) = run(&writes);
            let mut files = BTreeMap::new();
            let mut committed = 0usize;
            for (name, op) in &rec.ops {
                match op {
                    Some(bytes) => {
                        if name.starts_with("log-") {
                            committed += 1;
                        }
                        files.insert(name.clone(), bytes.clone());
                    }
                    None => {
                        files.remove(name);
                    }
                }
                let (store, report, _) = reopen(&files).expect("every prefix opens");
                prop_assert!(!report.troubled(), "after {name}: {report:?}");
                prop_assert_eq!(&store.map, &states[committed], "after {}", name);
            }
        }

        /// One file removed, cut short, flipped or emptied: the store recovers the state of the
        /// write it says it applied, sets aside what it could not use, or refuses; it never
        /// panics and never serves a state that was not committed.
        #[test]
        fn damage_to_one_file_recovers_by_the_rule(
            writes in prop::collection::vec(write_strategy(), 1..40),
            pick in any::<prop::sample::Index>(),
            how in 0u8..4,
            at in any::<prop::sample::Index>(),
        ) {
            let (states, rec) = run(&writes);
            let mut files = rec.files.files.clone();
            let names: Vec<String> = files.keys().cloned().collect();
            let name = pick.get(&names).clone();
            let bytes = files.get(&name).cloned().unwrap_or_default();
            match how {
                0 => {
                    files.remove(&name);
                }
                1 => {
                    files.insert(name.clone(), bytes[..at.index(bytes.len())].to_vec());
                }
                2 => {
                    let mut b = bytes.clone();
                    let i = at.index(b.len());
                    b[i] ^= 0x5a;
                    files.insert(name.clone(), b);
                }
                _ => {
                    files.insert(name.clone(), Vec::new());
                }
            }
            match reopen(&files) {
                Ok((store, report, after)) => {
                    let applied = usize::try_from(report.applied).expect("a count");
                    prop_assert!(applied <= writes.len());
                    prop_assert_eq!(&store.map, &states[applied]);
                    for lost in &report.set_aside {
                        prop_assert!(after.files.contains_key(&format!("lost-{lost}")), "{lost}");
                        prop_assert!(!after.files.contains_key(lost));
                    }
                    // Opening again sets nothing more aside, and gives the same state.
                    let (again, report2, _) = reopen(&after.files).expect("it opens again");
                    prop_assert_eq!(&again.map, &store.map);
                    prop_assert!(report2.set_aside.is_empty(), "{report2:?}");
                }
                Err(Failure::Failed(why)) => prop_assert!(why.contains("cannot be recovered")),
                Err(Failure::Full) => prop_assert!(false, "full"),
            }
        }

        /// The files a store keeps stay few: the logs before a run, the runs whose sizes
        /// halve, and two snapshots.
        #[test]
        fn the_files_stay_few(writes in prop::collection::vec(write_strategy(), 1..120)) {
            let (_, rec) = run(&writes);
            let names: Vec<&String> = rec.files.files.keys().collect();
            let count = |p: &str| names.iter().filter(|n| n.starts_with(p)).count();
            let snaps = names
                .iter()
                .filter(|n| matches!(Name::parse(n), Some(Name::Snap(_))))
                .count();
            prop_assert!(count("log-") <= SMALL.run_logs * 2, "{names:?}");
            prop_assert!(count("run-") <= 24, "{names:?}");
            prop_assert!(snaps <= 2, "{names:?}");
        }
    }

    #[test]
    fn a_fresh_disk_opens_empty_and_initial_records_are_read_back() {
        let mut files = MemoryFiles::default();
        let (store, report) = Store::open(&mut files, Policy::default()).expect("opens");
        assert!(store.is_empty() && !report.troubled());
        let image: BTreeMap<String, Vec<u8>> = initial(&[(b"gossip/stored", b"key"), (b"a", b"1")])
            .into_iter()
            .collect();
        assert_eq!(image.keys().collect::<Vec<_>>(), ["log-0000000000000001"]);
        let state = recover(&image).expect("recovers");
        assert_eq!(
            state.get(&b"gossip/stored"[..]).map(Vec::as_slice),
            Some(&b"key"[..])
        );
    }

    #[test]
    fn nothing_that_holds_is_refused() {
        let mut image: BTreeMap<String, Vec<u8>> =
            initial(&[(b"gossip/stored", b"key")]).into_iter().collect();
        if let Some(b) = image.get_mut("log-0000000000000001") {
            b[10] ^= 1;
        }
        let err = recover(&image).expect_err("refused");
        assert!(err.contains("cannot be recovered"), "{err}");
        // Files that are not state files are no reason to refuse.
        let other: BTreeMap<String, Vec<u8>> = [("lost-log-0000000000000001".to_string(), vec![1])]
            .into_iter()
            .collect();
        assert!(recover(&other).expect("opens").is_empty());
    }

    #[test]
    fn a_scan_keeps_to_its_prefix_after_and_limits() {
        let mut files = MemoryFiles::default();
        let (mut store, _) = Store::open(&mut files, Policy::default()).expect("opens");
        let set = |k: &str, v: &str| Change::Set(k.as_bytes().to_vec(), v.as_bytes().to_vec());
        let w = vec![
            set("a/1", "x"),
            set("a/2", "yy"),
            set("a/3", "z"),
            set("b/1", "w"),
        ];
        store.write(&mut files, w).expect("write");
        let keys = |v: Vec<(Vec<u8>, Vec<u8>)>| -> Vec<String> {
            v.into_iter()
                .map(|(k, _)| String::from_utf8(k).expect("text"))
                .collect()
        };
        assert_eq!(
            keys(store.scan(b"a/", None, 10, 1 << 20)),
            ["a/1", "a/2", "a/3"]
        );
        assert_eq!(
            keys(store.scan(b"a/", Some(b"a/1"), 10, 1 << 20)),
            ["a/2", "a/3"]
        );
        assert_eq!(keys(store.scan(b"a/", None, 2, 1 << 20)), ["a/1", "a/2"]);
        assert_eq!(keys(store.scan(b"a/", None, 10, 1)), ["a/1"]);
        assert!(store.scan(b"a/", Some(b"a/9"), 10, 1 << 20).is_empty());
        assert_eq!(keys(store.scan(b"b/", Some(b"a"), 10, 1 << 20)), ["b/1"]);
    }

    /// The line a damaged disk gets.
    #[test]
    fn the_report_line() {
        let report = Report {
            snapshot: Some(65),
            applied: 70,
            files: 2,
            damaged: vec![("log-0000000000000047".into(), Damage::Hash)],
            set_aside: vec!["log-0000000000000047".into()],
            lost_before: 0,
        };
        assert_eq!(
            report.line("state"),
            "disk-recovered disk=state snapshot=0000000000000041 applied=0000000000000046 \
             files=2 damaged=log-0000000000000047:hash lost=log-0000000000000047"
        );
    }

    /// A measure, not a check (decision 0053, "The cost of copy on write"): a state of `n`
    /// index entries (a 40-byte key, a 120-byte value), then many writes of one entry each at
    /// random keys; the bytes the disk was given per write, the files, the bytes on the disk
    /// against the state's, and the time to open. Run with
    /// `cargo test --release -p bramble-disk --lib -- --ignored --nocapture measure`.
    #[test]
    #[ignore = "a measure; run with --ignored --nocapture"]
    fn measure_copy_on_write() {
        extern crate std;
        use std::time::Instant;
        let entry = |i: u64| -> (Vec<u8>, Vec<u8>) {
            let key = format!("idx/photos/{:029x}", i.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            (key.into_bytes(), vec![(i % 251) as u8; 120])
        };
        for n in [1_000u64, 100_000, 1_000_000] {
            let mut files = MemoryFiles::default();
            let (mut store, _) = Store::open(&mut files, Policy::default()).expect("opens");
            let mut i = 0u64;
            while i < n {
                let batch: Vec<Change> = (i..n.min(i + 4096))
                    .map(|j| {
                        let (k, v) = entry(j);
                        Change::Set(k, v)
                    })
                    .collect();
                i += batch.len() as u64;
                store.write(&mut files, batch).expect("write");
            }
            let state_bytes: u64 = store
                .map
                .iter()
                .map(|(k, v)| (k.len() + v.len()) as u64)
                .sum();
            let before = files.written;
            let mut most_files = 0usize;
            // Enough writes for a snapshot or more where that takes seconds; at a million
            // entries a snapshot comes after about a million writes: reckoned, not measured.
            let writes = if n < 1_000_000 {
                (20 * n).min(100_000)
            } else {
                2_000
            };
            let mut x = 1u64;
            let mut snapshots = 0u32;
            for _ in 0..writes {
                x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let (k, v) = entry(x % n);
                let base = store.base.0;
                store
                    .write(&mut files, vec![Change::Set(k, v)])
                    .expect("write");
                snapshots += u32::from(store.base.0 != base);
                most_files = most_files.max(files.files.len());
            }
            let per_write = (files.written - before) / writes;
            std::eprintln!("n={n}: {writes} writes, {snapshots} snapshots among them");
            let on_disk: u64 = files.files.values().map(|b| b.len() as u64).sum();
            let started = Instant::now();
            let (opened, _) = Store::open(&mut files.clone(), Policy::default()).expect("opens");
            let load = started.elapsed();
            assert_eq!(opened.len(), store.len());
            std::eprintln!(
                "n={n}: state {state_bytes} B; per one-entry write {per_write} B written \
                 (the log alone {} B); files now {}, at most {most_files}; on disk {on_disk} B \
                 = {:.2} x the state; open {} ms",
                encode(&File::Log {
                    seq: 1,
                    changes: vec![Change::Set(entry(0).0, entry(0).1)]
                })
                .len(),
                files.files.len(),
                on_disk as f64 / state_bytes as f64,
                load.as_millis(),
            );
        }
    }
}
