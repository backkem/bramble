//! Reconciling two record sets (`spec/records.md`, section 5, "Reconciling"): range-based set
//! reconciliation over the record ids, as Meyer gives it ("Range-Based Set Reconciliation",
//! arXiv:2212.13567, section 3.1), its fingerprint a SHA-256 of the ids a range holds (its
//! section 5.2: one an adversary that chooses items cannot collide).
//!
//! A message covers every id, in ranges that follow each other; each range says nothing more is
//! needed there (`skip`), gives the fingerprint of its sender's ids in it, or lists them. Its
//! answer, range by range: a fingerprint equal to the answerer's own is skipped; one that differs
//! is answered with the answerer's ids if it holds at most [`THRESHOLD`] there, or split into
//! [`BRANCHES`] ranges by its own ids, each with its fingerprint. A list is the end of a range:
//! the answerer gives what the list lacks and wants what it lacks of the list. The exchange ends
//! when an answer would skip everything.
//!
//! Pure: what a side holds is given as its sorted ids; the core decides which ids those are for a
//! peer, and which records a peer is given.

use alloc::vec::Vec;

use sha2::{Digest as _, Sha256};

use crate::model::RecordId;

/// Into how many ranges a range whose fingerprints differ is split.
pub(crate) const BRANCHES: usize = 16;

/// At most how many ids a side lists in place of a fingerprint.
pub(crate) const THRESHOLD: usize = 16;

/// The version byte a message begins with.
pub(crate) const VERSION: u8 = 1;

/// At most how many bytes an answer has: a gossip message's bound, 65,536, less its version and
/// kind (decision 0081). Past it, the rest is one fingerprint, taken up by the next answer (Meyer,
/// section 3.2.2, with bounded messages).
pub(crate) const MAX_MESSAGE: usize = 65_534;

/// What the fingerprint of the rest adds: its bound, the end, and the fingerprint; and the
/// longest skip that may come before it, where an answer stops inside a list's range.
const REST: usize = 2 + FINGERPRINT + 34;

/// At most how many bytes of records one answer gives, each counted with the two bytes of its
/// length: one `records` message of gossip (65,536 bytes less its version, kind and count). An
/// answer that has more to give gives this much, at least one record, and ends in the fingerprint
/// of the rest, which the next answer takes up: a reconciliation moves at most this much a round
/// trip on a link (decision 0081, "Its pace").
pub(crate) const GIVE: usize = 65_532;

/// At most how many ids one answer asks for: the asker cannot know their sizes, and the answer to
/// them is held to [`GIVE`] as well.
pub(crate) const MAX_WANTS: usize = 64;

/// How many bytes of a range's SHA-256 its fingerprint keeps.
const FINGERPRINT: usize = 16;

const DOMAIN: &[u8] = b"bramble-access record range\0";

const SKIP: u8 = 0;
const PRINT: u8 = 1;
const IDS: u8 = 2;

/// Where a range ends: below an id (exclusive), or at the end of the ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Bound {
    /// Every id below these 32 bytes (a prefix, zeros after it).
    Below([u8; 32]),
    /// Every id.
    End,
}

impl Bound {
    fn holds(&self, id: &RecordId) -> bool {
        match self {
            Bound::Below(b) => id.0 < *b,
            Bound::End => true,
        }
    }
}

/// What a range says.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Mode {
    Skip,
    Print([u8; FINGERPRINT]),
    Ids(Vec<RecordId>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Range {
    upper: Bound,
    mode: Mode,
}

/// A message that is not one, or not in its one canonical form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Malformed(pub(crate) &'static str);

/// What one message asks of its receiver.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    /// The message to answer with, if anything is left to say.
    pub(crate) reply: Option<Vec<u8>>,
    /// The ids the receiver holds that the sender's lists lack: to give.
    pub(crate) give: Vec<RecordId>,
    /// The ids the sender listed that the receiver lacks: to ask for.
    pub(crate) want: Vec<RecordId>,
}

/// A range's fingerprint: the first 16 bytes of `SHA-256("bramble-access record range" 00 ‖ ids)`.
fn fingerprint(ids: &[RecordId]) -> [u8; FINGERPRINT] {
    let mut h = Sha256::new();
    h.update(DOMAIN);
    for id in ids {
        h.update(id.0);
    }
    let full: [u8; 32] = h.finalize().into();
    let mut out = [0; FINGERPRINT];
    out.copy_from_slice(full.get(..FINGERPRINT).unwrap_or(&[0; FINGERPRINT]));
    out
}

/// The shortest bound above `low` and at or below `high` (`low` < `high`): `high`'s bytes up to
/// the first that differs from `low`'s, zeros after.
fn between(low: &RecordId, high: &RecordId) -> Bound {
    let mut out = [0u8; 32];
    for (k, (a, b)) in low.0.iter().zip(high.0.iter()).enumerate() {
        if let Some(o) = out.get_mut(k) {
            *o = *b;
        }
        if a != b {
            break;
        }
    }
    Bound::Below(out)
}

/// `ids` (a side's, in a range ending at `upper`) as ranges: one list if at most [`THRESHOLD`],
/// otherwise [`BRANCHES`] ranges of about equal counts, each with its fingerprint.
fn split(ids: &[RecordId], upper: Bound, out: &mut Vec<Range>) {
    let n = ids.len();
    if n <= THRESHOLD {
        out.push(Range {
            upper,
            mode: Mode::Ids(ids.to_vec()),
        });
        return;
    }
    let mut start = 0;
    for part in 1..=BRANCHES {
        let end = n.saturating_mul(part) / BRANCHES;
        let (Some(slice), Some(last)) = (ids.get(start..end), end.checked_sub(1)) else {
            continue;
        };
        let bound = match (ids.get(last), ids.get(end)) {
            (Some(low), Some(high)) if part < BRANCHES => between(low, high),
            _ => upper,
        };
        out.push(Range {
            upper: bound,
            mode: Mode::Print(fingerprint(slice)),
        });
        start = end;
    }
}

/// The first message, after a digest that differs, from a side holding `mine` (ascending).
pub(crate) fn start(mine: &[RecordId]) -> Vec<u8> {
    let mut ranges = Vec::new();
    split(mine, Bound::End, &mut ranges);
    encode(&ranges)
}

/// The answer of a side holding `mine` (ascending) to `message`, each record it holds `size(id)`
/// bytes long: what it gives is held to [`GIVE`] and what it asks for to [`MAX_WANTS`].
pub(crate) fn answer(
    mine: &[RecordId],
    message: &[u8],
    size: impl Fn(&RecordId) -> usize,
) -> Result<Answer, Malformed> {
    let ranges = decode(message)?;
    let mut out: Vec<Range> = Vec::new();
    let mut answer = Answer::default();
    let mut size_out = 1usize;
    let mut given = 0usize;
    let mut from = 0usize;
    // The rest of the ids, from an index of `mine`, as one fingerprint the next answer takes up.
    let rest = |at: usize| Range {
        upper: Bound::End,
        mode: Mode::Print(fingerprint(mine.get(at..).unwrap_or_default())),
    };
    for range in ranges {
        let to = from.saturating_add(
            mine.get(from..)
                .unwrap_or_default()
                .partition_point(|id| range.upper.holds(id)),
        );
        let slice = mine.get(from..to).unwrap_or_default();
        // What this range's answer says, before anything of it is taken: a list's give and want
        // are taken only if its range fits.
        let mut said: Vec<Range> = Vec::new();
        match &range.mode {
            Mode::Print(f) if *f != fingerprint(slice) => split(slice, range.upper, &mut said),
            _ => said.push(Range {
                upper: range.upper,
                mode: Mode::Skip,
            }),
        }
        let added = said
            .iter()
            .map(range_size)
            .fold(0usize, usize::saturating_add);
        if size_out.saturating_add(added).saturating_add(REST) > MAX_MESSAGE {
            // The rest as one fingerprint, for the next answer to take up.
            out.push(rest(from));
            break;
        }
        size_out = size_out.saturating_add(added);
        out.append(&mut said);
        let Mode::Ids(theirs) = range.mode else {
            from = to;
            continue;
        };
        // The list's end: what it lacks given and what it holds asked for, in the ids' order,
        // until the answer holds what it may; there it stops (`cut`), at the id it did not take.
        let (mut a, mut b) = (slice.iter().peekable(), theirs.iter().peekable());
        let mut last: Option<RecordId> = None;
        let mut cut: Option<RecordId> = None;
        loop {
            let (x, y) = (a.peek().copied(), b.peek().copied());
            let id = match (x, y) {
                (Some(x), Some(y)) if x == y => {
                    a.next();
                    b.next();
                    *x
                }
                (Some(x), Some(y)) if x < y => {
                    let s = size(x).saturating_add(2);
                    if given > 0 && given.saturating_add(s) > GIVE {
                        cut = Some(*x);
                        break;
                    }
                    given = given.saturating_add(s);
                    answer.give.push(*x);
                    a.next();
                    *x
                }
                (Some(x), None) => {
                    let s = size(x).saturating_add(2);
                    if given > 0 && given.saturating_add(s) > GIVE {
                        cut = Some(*x);
                        break;
                    }
                    given = given.saturating_add(s);
                    answer.give.push(*x);
                    a.next();
                    *x
                }
                (_, Some(y)) => {
                    if answer.want.len() >= MAX_WANTS {
                        cut = Some(*y);
                        break;
                    }
                    answer.want.push(*y);
                    b.next();
                    *y
                }
                (None, None) => break,
            };
            last = Some(id);
        }
        if let Some(at) = cut {
            // The list's range is said up to `at` (a skip: everything below it is given or asked
            // for), and the rest, from there, is one fingerprint.
            out.pop();
            let mut next = from;
            if let Some(low) = last {
                let bound = between(&low, &at);
                out.push(Range {
                    upper: bound,
                    mode: Mode::Skip,
                });
                next = from.saturating_add(slice.partition_point(|id| bound.holds(id)));
            }
            out.push(rest(next));
            break;
        }
        from = to;
    }
    if out.iter().any(|r| r.mode != Mode::Skip) {
        answer.reply = Some(encode(&out));
    }
    Ok(answer)
}

/// A range's bytes as [`encode`] writes it alone (a skip after a skip adds none there).
fn range_size(r: &Range) -> usize {
    let bound: usize = match r.upper {
        Bound::End => 1,
        Bound::Below(b) => 1usize.saturating_add(
            b.iter()
                .rposition(|&x| x != 0)
                .map_or(0, |p| p.saturating_add(1)),
        ),
    };
    let mode = match &r.mode {
        Mode::Skip => 1,
        Mode::Print(_) => 1 + FINGERPRINT,
        Mode::Ids(ids) => 3usize.saturating_add(ids.len().saturating_mul(32)),
    };
    bound.saturating_add(mode)
}

/// The message's bytes: `01 ‖ range*`, consecutive skips as one. A range is its bound (`00` for
/// the end; otherwise a length 1 to 32 and the bound's bytes to its last that is not zero) and
/// its mode: `00` skip, `01` and 16 bytes of fingerprint, `02`, a count (`u16`, big-endian) and
/// the ids ascending.
fn encode(ranges: &[Range]) -> Vec<u8> {
    let mut out = alloc::vec![VERSION];
    let mut k = 0;
    while let Some(r) = ranges.get(k) {
        // Consecutive skips are one range, to the last one's bound.
        let mut upper = r.upper;
        if r.mode == Mode::Skip {
            while let Some(next) = ranges.get(k.saturating_add(1))
                && next.mode == Mode::Skip
            {
                upper = next.upper;
                k = k.saturating_add(1);
            }
        }
        match upper {
            Bound::End => out.push(0),
            Bound::Below(b) => {
                let len = b
                    .iter()
                    .rposition(|&x| x != 0)
                    .map_or(0, |p| p.saturating_add(1));
                out.push(u8::try_from(len).unwrap_or(32));
                out.extend_from_slice(b.get(..len).unwrap_or_default());
            }
        }
        match &r.mode {
            Mode::Skip => out.push(SKIP),
            Mode::Print(f) => {
                out.push(PRINT);
                out.extend_from_slice(f);
            }
            Mode::Ids(ids) => {
                out.push(IDS);
                let n = u16::try_from(ids.len()).unwrap_or(u16::MAX);
                out.extend_from_slice(&n.to_be_bytes());
                for id in ids.iter().take(usize::from(n)) {
                    out.extend_from_slice(&id.0);
                }
            }
        }
        k = k.saturating_add(1);
    }
    out
}

/// Reads a message, refusing all but its canonical form: bounds ascending, the last the end and
/// only it, no two skips in a row, a bound in its shortest form and not zero, the ids of a list
/// ascending and within their range, nothing after the last range.
fn decode(bytes: &[u8]) -> Result<Vec<Range>, Malformed> {
    let mut rest = match bytes.split_first() {
        Some((&VERSION, rest)) => rest,
        Some(_) => return Err(Malformed("a version this core does not know")),
        None => return Err(Malformed("empty")),
    };
    let mut ranges: Vec<Range> = Vec::new();
    let mut lower: Option<[u8; 32]> = None;
    loop {
        let (&len, after) = rest
            .split_first()
            .ok_or(Malformed("a range is cut short"))?;
        let upper = if len == 0 {
            Bound::End
        } else {
            let len = usize::from(len);
            let prefix = after.get(..len).ok_or(Malformed("a bound is cut short"))?;
            if len > 32 || prefix.last() == Some(&0) {
                return Err(Malformed("a bound not in its shortest form"));
            }
            let mut b = [0u8; 32];
            b.get_mut(..len)
                .ok_or(Malformed("a bound longer than an id"))?
                .copy_from_slice(prefix);
            if lower.is_some_and(|l| b <= l) {
                return Err(Malformed("bounds not ascending"));
            }
            Bound::Below(b)
        };
        let after = match upper {
            Bound::End => after,
            Bound::Below(_) => after.get(usize::from(len)..).unwrap_or_default(),
        };
        let (&mode, after) = after
            .split_first()
            .ok_or(Malformed("a range without its mode"))?;
        let (mode, after) = match mode {
            SKIP => {
                if ranges.last().is_some_and(|r| r.mode == Mode::Skip) {
                    return Err(Malformed("two skips in a row"));
                }
                (Mode::Skip, after)
            }
            PRINT => {
                let f = after
                    .get(..FINGERPRINT)
                    .ok_or(Malformed("a fingerprint is cut short"))?;
                let mut print = [0u8; FINGERPRINT];
                print.copy_from_slice(f);
                (
                    Mode::Print(print),
                    after.get(FINGERPRINT..).unwrap_or_default(),
                )
            }
            IDS => {
                let n = after
                    .get(..2)
                    .ok_or(Malformed("a list without its count"))?;
                let n = usize::from(u16::from_be_bytes([
                    n.first().copied().unwrap_or(0),
                    n.get(1).copied().unwrap_or(0),
                ]));
                let body = after.get(2..).unwrap_or_default();
                let total = n.checked_mul(32).ok_or(Malformed("a list too long"))?;
                let list = body.get(..total).ok_or(Malformed("a list is cut short"))?;
                let mut ids: Vec<RecordId> = Vec::with_capacity(n);
                for chunk in list.as_chunks::<32>().0 {
                    let id = RecordId(*chunk);
                    let in_range = lower.is_none_or(|l| id.0 >= l) && upper.holds(&id);
                    if !in_range || ids.last().is_some_and(|last| *last >= id) {
                        return Err(Malformed("a list not ascending within its range"));
                    }
                    ids.push(id);
                }
                (Mode::Ids(ids), body.get(total..).unwrap_or_default())
            }
            _ => return Err(Malformed("a mode this core does not know")),
        };
        ranges.push(Range { upper, mode });
        rest = after;
        match upper {
            Bound::End if rest.is_empty() => return Ok(ranges),
            Bound::End => return Err(Malformed("bytes after the last range")),
            Bound::Below(b) => lower = Some(b),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeSet;
    use proptest::prelude::*;

    /// The length and SHA-256 of the message that splits 40 ids (`a_message_has_its_bytes`).
    const GOLDEN_SPLIT: (usize, &str) = (
        304,
        "0d6281b63e38da8c9c4b0b21ea0cc9458d46389f7a293bcf788e60ffb8cd23b3",
    );

    fn id(n: u64) -> RecordId {
        let h: [u8; 32] = Sha256::digest(n.to_be_bytes()).into();
        RecordId(h)
    }

    /// A record's size in these tests: about what a record of the owner's is.
    const SIZE: usize = 300;

    /// Runs an exchange to its end between sides holding `a` and `b`: `a` starts. Each side gives
    /// what is wanted or found missing at once. The ids each holds at the end, and the messages.
    fn run(
        a: &BTreeSet<RecordId>,
        b: &BTreeSet<RecordId>,
    ) -> (BTreeSet<RecordId>, BTreeSet<RecordId>, usize, usize) {
        run_sized(a, b, |_| SIZE)
    }

    /// [`run`] with records of `size(id)` bytes; every answer is held to its bounds.
    fn run_sized(
        a: &BTreeSet<RecordId>,
        b: &BTreeSet<RecordId>,
        size: impl Fn(&RecordId) -> usize + Copy,
    ) -> (BTreeSet<RecordId>, BTreeSet<RecordId>, usize, usize) {
        let mut sides = [a.clone(), b.clone()];
        let mut message = Some(start(&sides[0].iter().copied().collect::<Vec<_>>()));
        let mut turn = 1;
        let (mut messages, mut bytes) = (0, 0);
        while let Some(m) = message.take() {
            messages += 1;
            bytes += m.len();
            assert!(messages < 4_096, "no end");
            assert!(m.len() <= MAX_MESSAGE, "{}", m.len());
            let mine: Vec<RecordId> = sides[turn].iter().copied().collect();
            let got = answer(&mine, &m, size).unwrap();
            let given: usize = got.give.iter().map(|id| size(id) + 2).sum();
            assert!(got.give.len() <= 1 || given <= GIVE, "{given} bytes given");
            assert!(got.want.len() <= MAX_WANTS, "{} wanted", got.want.len());
            let other = 1 - turn;
            for g in &got.give {
                sides[other].insert(*g);
            }
            for w in &got.want {
                assert!(sides[other].contains(w));
                sides[turn].insert(*w);
            }
            message = got.reply;
            turn = other;
        }
        let [a, b] = sides;
        (a, b, messages, bytes)
    }

    #[test]
    fn equal_sets_end_at_once() {
        let a: BTreeSet<RecordId> = (0..1000).map(id).collect();
        let (x, y, messages, _) = run(&a, &a);
        assert_eq!((x, y.len(), messages), (a, 1000, 1));
    }

    #[test]
    fn one_record_more_costs_a_few_small_messages() {
        let a: BTreeSet<RecordId> = (0..10_000).map(id).collect();
        let mut b = a.clone();
        b.insert(id(10_000));
        let (x, y, messages, bytes) = run(&a, &b);
        assert_eq!(x, y);
        assert_eq!(x.len(), 10_001);
        assert!(
            messages <= 8 && bytes < 4_000,
            "{messages} messages, {bytes} bytes"
        );
    }

    #[test]
    fn an_empty_side_lists_nothing_and_is_given_all() {
        let a: BTreeSet<RecordId> = BTreeSet::new();
        let b: BTreeSet<RecordId> = (0..200).map(id).collect();
        let (x, y, messages, _) = run(&a, &b);
        assert_eq!((x.len(), y.len(), messages), (200, 200, 1));
    }

    /// A side that lacks 3,000 records is given them a records message at a time: the pace.
    #[test]
    fn a_large_give_is_paced() {
        let a: BTreeSet<RecordId> = BTreeSet::new();
        let b: BTreeSet<RecordId> = (0..3000).map(id).collect();
        let (x, y, messages, _) = run(&a, &b);
        assert_eq!((x.len(), y.len()), (3000, 3000));
        // 3,000 records of 302 bytes are 14 records messages: an answer each way for each.
        let least = (3000 * (SIZE + 2)).div_ceil(GIVE);
        assert!(
            messages >= 2 * least - 1 && messages <= 2 * least + 3,
            "{messages}"
        );
    }

    /// A record larger than the give's bound is given alone, and the exchange goes on.
    #[test]
    fn a_record_larger_than_the_bound_is_given_alone() {
        let a: BTreeSet<RecordId> = (0..20).map(id).collect();
        let b: BTreeSet<RecordId> = (0..100).map(id).collect();
        let (x, y, _, _) = run_sized(&a, &b, |_| 70_000);
        assert_eq!((x.len(), y.len()), (100, 100));
    }

    /// Sides that each hold many the other lacks ask for at most [`MAX_WANTS`] an answer, and end
    /// in the union.
    #[test]
    fn wants_are_bounded_and_end_in_the_union() {
        let a: BTreeSet<RecordId> = (0..2_000).map(id).collect();
        let b: BTreeSet<RecordId> = (1_000..3_000).map(id).collect();
        let union: BTreeSet<RecordId> = a.union(&b).copied().collect();
        let (x, y, _, _) = run(&a, &b);
        assert_eq!((x, y), (union.clone(), union));
    }

    /// A message of the bound's size whose every range is a fingerprint that differs, each over
    /// enough ids to be split: unbounded, its answer would be sixteen times as long.
    #[test]
    fn an_answer_never_passes_a_gossip_messages_bound() {
        let mut ids: Vec<RecordId> = (0..40_000).map(id).collect();
        ids.sort_unstable();
        let ranges: Vec<Range> = ids
            .chunks(30)
            .map(|c| c.last().unwrap())
            .take(1_300)
            .enumerate()
            .map(|(k, last)| Range {
                upper: if k == 1_299 {
                    Bound::End
                } else {
                    Bound::Below(last.0)
                },
                mode: Mode::Print([k as u8; FINGERPRINT]),
            })
            .collect();
        let message = encode(&ranges);
        assert!(message.len() <= MAX_MESSAGE, "{}", message.len());
        let got = answer(&ids, &message, |_| SIZE).unwrap();
        let reply = got.reply.unwrap();
        assert!(reply.len() <= MAX_MESSAGE, "{}", reply.len());
        assert!(reply.len() > MAX_MESSAGE / 2, "{}", reply.len());
        // It ends in the fingerprint of the rest, which the next answer takes up.
        assert!(matches!(
            decode(&reply).unwrap().last(),
            Some(Range {
                upper: Bound::End,
                mode: Mode::Print(_)
            })
        ));
    }

    /// Two sides of 100,000 ids, each with 2,000 the other lacks spread through them: the
    /// answers meet the bound and the exchange still ends in the union, every message within it.
    #[test]
    fn an_exchange_held_to_the_bound_ends_in_the_union() {
        let common: BTreeSet<RecordId> = (0..100_000).map(id).collect();
        let a: BTreeSet<RecordId> = common
            .iter()
            .copied()
            .chain((200_000..202_000).map(id))
            .collect();
        let b: BTreeSet<RecordId> = common
            .iter()
            .copied()
            .chain((300_000..302_000).map(id))
            .collect();
        let mut sides = [a.clone(), b.clone()];
        let mut message = Some(start(&sides[0].iter().copied().collect::<Vec<_>>()));
        let (mut turn, mut messages, mut largest) = (1, 0, 0);
        while let Some(m) = message.take() {
            messages += 1;
            largest = largest.max(m.len());
            assert!(m.len() <= MAX_MESSAGE, "{}", m.len());
            assert!(messages < 1_024, "no end");
            let mine: Vec<RecordId> = sides[turn].iter().copied().collect();
            let got = answer(&mine, &m, |_| SIZE).unwrap();
            let other = 1 - turn;
            for g in &got.give {
                sides[other].insert(*g);
            }
            for w in &got.want {
                sides[turn].insert(*w);
            }
            message = got.reply;
            turn = other;
        }
        let union: BTreeSet<RecordId> = a.union(&b).copied().collect();
        assert_eq!(sides[0], union);
        assert_eq!(sides[1], union);
        assert!(largest > MAX_MESSAGE / 2, "the bound was met: {largest}");
    }

    #[test]
    fn a_message_is_refused_unless_canonical() {
        let mut ids: Vec<RecordId> = (0..100).map(id).collect();
        ids.sort_unstable();
        let m = start(&ids);
        assert_eq!(decode(&m).err(), None);
        assert_eq!(encode(&decode(&m).unwrap()), m);
        assert!(decode(&[]).is_err());
        assert!(
            decode(&[2, 0, 0]).is_err(),
            "a version this core does not know"
        );
        assert!(decode(&[1, 0, 0, 0]).is_err(), "bytes after the end");
        assert!(decode(&[1, 1, 5, 0, 0, 0]).is_err(), "two skips in a row");
        assert!(
            decode(&[1, 2, 5, 0, 0, 0, 0]).is_err(),
            "a bound ending in zero"
        );
        assert!(
            decode(&[1, 1, 5, 0, 1, 4, 0, 0]).is_err(),
            "bounds not ascending"
        );
        assert!(
            decode(&[1, 1, 5, 0, 0, 1, 0xaa]).is_err(),
            "a fingerprint cut short"
        );
        let mut list = alloc::vec![1, 0, 2, 0, 2];
        list.extend_from_slice(&[9; 32]);
        list.extend_from_slice(&[8; 32]);
        assert!(decode(&list).is_err(), "a list not ascending");
        let mut outside = alloc::vec![1, 1, 5, 2, 0, 1];
        outside.extend_from_slice(&[9; 32]);
        outside.extend_from_slice(&[0, 0]);
        assert!(decode(&outside).is_err(), "an id outside its range");
    }

    #[test]
    fn a_message_has_its_bytes() {
        // Golden: a side with 3 ids lists them in one range to the end.
        let ids = [RecordId([1; 32]), RecordId([2; 32]), RecordId([3; 32])];
        let mut want = alloc::vec![1, 0, 2, 0, 3];
        for i in &ids {
            want.extend_from_slice(&i.0);
        }
        assert_eq!(start(&ids), want);
        // Golden: 40 ids split into 16 ranges, each a fingerprint, its bound the shortest
        // prefix between two ids.
        let mut ids: Vec<RecordId> = (0..40).map(id).collect();
        ids.sort_unstable();
        let m = start(&ids);
        assert_eq!(
            (m.len(), crate::model::hex(&Sha256::digest(&m))),
            (GOLDEN_SPLIT.0, GOLDEN_SPLIT.1.into())
        );
        // The fingerprint of nothing.
        assert_eq!(
            crate::model::hex(&fingerprint(&[])),
            crate::model::hex(&Sha256::digest(DOMAIN)[..16])
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Law: whatever two sides hold, the exchange ends with both holding the union, and each
        /// is given only what it lacked.
        #[test]
        fn every_exchange_ends_in_the_union(
            common in 0u64..3_000,
            only_a in proptest::collection::btree_set(10_000u64..20_000, 0..60),
            only_b in proptest::collection::btree_set(20_000u64..30_000, 0..60),
        ) {
            let base: BTreeSet<RecordId> = (0..common).map(id).collect();
            let a: BTreeSet<RecordId> = base.iter().copied().chain(only_a.iter().map(|&n| id(n))).collect();
            let b: BTreeSet<RecordId> = base.iter().copied().chain(only_b.iter().map(|&n| id(n))).collect();
            let union: BTreeSet<RecordId> = a.union(&b).copied().collect();
            let (x, y, _, _) = run(&a, &b);
            prop_assert_eq!(&x, &union);
            prop_assert_eq!(&y, &union);
        }

        /// Law: whatever the records' sizes, a paced exchange ends in the union, every answer
        /// within its bounds (`run_sized` checks them).
        #[test]
        fn a_paced_exchange_ends_in_the_union(
            common in 0u64..2_000,
            only_a in proptest::collection::btree_set(10_000u64..20_000, 0..400),
            only_b in proptest::collection::btree_set(20_000u64..30_000, 0..400),
            large in 1usize..40_000,
        ) {
            let base: BTreeSet<RecordId> = (0..common).map(id).collect();
            let a: BTreeSet<RecordId> = base.iter().copied().chain(only_a.iter().map(|&n| id(n))).collect();
            let b: BTreeSet<RecordId> = base.iter().copied().chain(only_b.iter().map(|&n| id(n))).collect();
            let union: BTreeSet<RecordId> = a.union(&b).copied().collect();
            let size = move |r: &RecordId| if r.0[0] < 16 { large } else { 1 + usize::from(r.0[1]) * 64 };
            let (x, y, _, _) = run_sized(&a, &b, size);
            prop_assert_eq!(&x, &union);
            prop_assert_eq!(&y, &union);
        }

        /// Law: bytes that are not a message are refused, never a panic; a message read is the
        /// one canonical form of what it says.
        #[test]
        fn any_bytes_are_refused_or_canonical(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            if let Ok(ranges) = decode(&bytes) {
                prop_assert_eq!(&encode(&ranges), &bytes);
            }
            let _ = answer(&[id(1), id(2)], &bytes, |_| SIZE);
        }
    }
}
