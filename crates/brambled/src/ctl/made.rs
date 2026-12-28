//! `brambled ctl <dir> made <app> <key file> [--prefix <p>] [--remove]`: the owner's one command
//! over what an app made within its grant (decision 0077, section 5). Every request is the
//! owner's, signed here as `ctl image` and `ctl put` sign theirs, and sent by the box's visitor:
//! the key never reaches the box.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;

use super::{ANSWER_TIME, OwnerVisit, field, read_key};

/// The keys one page of a listing asks for: a page's XML stays well inside what the visitor
/// shows of a body (64 KiB).
const PAGE: u32 = 100;

/// What the tool found of one name under the prefix.
#[derive(Default)]
struct Name {
    /// `made`: in desired state with the app's mark; `owner`: in it without; `none`: not in it.
    desired: &'static str,
    replicas: String,
    /// Its keys in bucket `apps` (places and records), with their sizes.
    apps: Vec<(String, u64)>,
    /// The objects of its own bucket, with their sizes.
    bucket: Vec<(String, u64)>,
}

impl Name {
    fn places(&self) -> usize {
        let mut dirs: Vec<&str> = self
            .apps
            .iter()
            .filter_map(|(k, _)| k.split_once('/').map(|(d, _)| d))
            .collect();
        dirs.sort_unstable();
        dirs.dedup();
        dirs.len()
    }
}

fn bytes(keys: &[(String, u64)]) -> u64 {
    keys.iter().map(|(_, s)| *s).fold(0, u64::saturating_add)
}

/// `brambled ctl <dir> made <app> <key file> [--prefix <p>] [--remove]`. Reads the owner's key
/// as `ctl enter` does (on Unix, refused if others can read it), takes the prefix from the box's
/// app grant (`host grant`) unless `--prefix` names it, and lists, by the owner's signed requests:
/// the names under the prefix in bucket `apps` (a key `<name>-<12 hex>/…` or `<name>.…`), each
/// name's state (`GET /_apps/<name>`, marked `made-by=<app>` or not) and its bucket. It prints
/// one line a name: whether desired state holds it with the app's mark (`desired=made`), without
/// (`owner`) or not at all (`none`: an app the maker removed, its places left), its replicas, and
/// the bytes of its places and of its bucket.
///
/// With `--remove`, it then deletes each marked Deployment (`DELETE /_apps/<name>`), and then
/// every key of each name in `apps` and every object of its bucket; a name in desired state
/// without the mark is the owner's, skipped and said. The agent's own keys (`<app>-…` without the
/// prefix, `<app>.…`) are never under the prefix, which never covers the app's own name.
pub(crate) fn made(
    dir: &Path,
    app: &str,
    key: &Path,
    prefix: Option<&str>,
    remove: bool,
) -> Result<(), String> {
    let secret = read_key(key)?;
    let mut visit = OwnerVisit::open(dir, ANSWER_TIME)?;
    let prefix = match prefix {
        Some(p) => p.to_owned(),
        None => grant_prefix(&mut visit, app)?,
    };
    let fits = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    if prefix.is_empty() || !prefix.bytes().all(fits) || app.starts_with(&prefix) {
        return Err(format!(
            "{prefix}: not a prefix of {app}'s made apps (a-z 0-9 -, not covering {app} itself)"
        ));
    }
    // The owner's signature of one request is taken once (the node keeps what it saw until the
    // date is old): starting in a second after any earlier run's last request keeps this run's
    // from equalling one of those, the same request in the same second.
    next_second();
    let mut asker = Asker {
        visit,
        secret: &secret,
        n: 0,
        empty: sha2::Digest::finalize(<sha2::Sha256 as sha2::Digest>::new()).into(),
    };
    let mut names: BTreeMap<String, Name> = BTreeMap::new();
    for (k, size) in asker.list("apps", Some(&prefix))? {
        let name = name_of(&k);
        if name.starts_with(&prefix) && name.len() > prefix.len() {
            names
                .entry(name.to_owned())
                .or_default()
                .apps
                .push((k, size));
        }
    }
    for (name, found) in &mut names {
        let answer = asker.ask("get", "GET", &format!("/_apps/{name}"), "body=head")?;
        match field(&answer, "status") {
            Some("200") => {
                let body = String::from_utf8_lossy(&body_of(&answer)?).into_owned();
                let marked = field(&body, "made-by") == Some(app);
                found.desired = if marked { "made" } else { "owner" };
                found.replicas = field(&body, "replicas").unwrap_or("-").to_owned();
            }
            Some("404") => {
                found.desired = "none";
                found.replicas = "-".to_owned();
            }
            _ => return Err(failed(&format!("the state of {name}"), &answer)),
        }
        found.bucket = asker.list(name, None)?;
    }
    for (name, found) in &names {
        println!(
            "made name={name} desired={} replicas={} places={} place-bytes={} objects={} object-bytes={}",
            found.desired,
            found.replicas,
            found.places(),
            bytes(&found.apps),
            found.bucket.len(),
            bytes(&found.bucket)
        );
    }
    if !remove {
        println!("made {app} prefix={prefix} names={}", names.len());
        let _ = asker.visit.writer.shutdown(std::net::Shutdown::Write);
        return Ok(());
    }
    // First the Deployments, so that no replica runs from a place being deleted.
    for (name, found) in &names {
        if found.desired != "made" {
            continue;
        }
        let answer = asker.ask("delete", "DELETE", &format!("/_apps/{name}"), "")?;
        if !matches!(field(&answer, "status"), Some("200" | "404")) {
            return Err(failed(
                &format!("deleting the Deployment of {name}"),
                &answer,
            ));
        }
    }
    let mut removed = 0u32;
    for (name, found) in &names {
        if found.desired == "owner" {
            println!(
                "made name={name} skipped=yes reason=\"in desired state without {app}'s mark: the owner's\""
            );
            continue;
        }
        let targets = found
            .apps
            .iter()
            .map(|(k, _)| format!("/apps/{k}"))
            .chain(found.bucket.iter().map(|(k, _)| format!("/{name}/{k}")));
        let mut keys = 0u32;
        for target in targets {
            let answer = asker.ask("delete", "DELETE", &target, "")?;
            if field(&answer, "status").is_none_or(|s| !s.starts_with('2')) {
                return Err(failed(&format!("deleting {target}"), &answer));
            }
            keys = keys.saturating_add(1);
        }
        removed = removed.saturating_add(1);
        println!(
            "made name={name} removed=yes keys={keys} bytes={}",
            bytes(&found.apps).saturating_add(bytes(&found.bucket))
        );
    }
    println!("made {app} removed {removed} apps");
    let _ = asker.visit.writer.shutdown(std::net::Shutdown::Write);
    Ok(())
}

/// The prefix of the box's app grant for `app`, from `host grant`.
fn grant_prefix(visit: &mut OwnerVisit, app: &str) -> Result<String, String> {
    writeln!(visit.writer, "host grant").map_err(|e| format!("asking the grant: {e}"))?;
    let line = until(visit, "the box's grant", &|l| {
        l.starts_with("host app-grant")
    })?;
    let who = field(&line, "app").or_else(|| field(&line, "service"));
    match (who, field(&line, "prefix")) {
        (Some(a), Some(p)) if a == app => Ok(p.to_owned()),
        _ => Err(format!(
            "the box holds no app grant for {app} ({line}): name its prefix with --prefix"
        )),
    }
}

/// [`OwnerVisit::wait`] within [`ANSWER_TIME`] in all, however many other lines the console
/// prints meanwhile; a line of the visitor's that says it could not take the command ends it too.
fn until(
    visit: &mut OwnerVisit,
    what: &str,
    done: &dyn Fn(&str) -> bool,
) -> Result<String, String> {
    let end = std::time::Instant::now() + ANSWER_TIME;
    visit
        .wait(what, &|l| {
            done(l)
                || (l.starts_with("host v") && l.contains(" command-error "))
                || std::time::Instant::now() > end
        })
        .and_then(|l| {
            if done(&l) {
                Ok(l)
            } else if l.contains(" command-error ") {
                Err(format!("the visitor refused the request: {l}"))
            } else {
                Err(format!(
                    "no {what} from the box in {} s",
                    ANSWER_TIME.as_secs()
                ))
            }
        })
}
/// Sleeps until the system clock is in the next whole second.
fn next_second() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let left = 1_000_000_000u32.saturating_sub(now.subsec_nanos());
    std::thread::sleep(std::time::Duration::from_nanos(u64::from(left) + 1_000_000));
}

/// The owner's requests through the visitor, each signed here.
struct Asker<'a> {
    visit: OwnerVisit,
    secret: &'a bramble_owner::OwnerSecret,
    n: u32,
    /// The SHA-256 of an empty body: every request here has one.
    empty: [u8; 32],
}

impl Asker<'_> {
    /// The visitor's answer to `<verb> <target> <options>`, signed as the owner's `method`.
    fn ask(
        &mut self,
        verb: &str,
        method: &str,
        target: &str,
        options: &str,
    ) -> Result<String, String> {
        self.n = self.n.saturating_add(1);
        let id = format!("made-{}-{}", std::process::id(), self.n);
        let auth = self
            .visit
            .sign_as(self.secret, method, target, &self.empty)?;
        writeln!(
            self.visit.writer,
            "host visit {verb} {id} {} {target} {options} timeout=30000 {auth}",
            self.visit.store
        )
        .map_err(|e| format!("asking the store: {e}"))?;
        let tag = format!(" response id={id} ");
        let line = until(&mut self.visit, "the store's answer", &|l| {
            l.starts_with("host v") && l.contains(&tag)
        })?;
        let line = line.split_once(' ').map_or(&*line, |(_, a)| a);
        Ok(line.split_once(' ').map_or(line, |(_, a)| a).to_owned())
    }

    /// Every key of `bucket` (under `prefix`), as the node encodes it (`encoding-type=url`, so a
    /// path), with its size; a page at a time.
    fn list(&mut self, bucket: &str, prefix: Option<&str>) -> Result<Vec<(String, u64)>, String> {
        let mut keys = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut target = format!("/{bucket}?list-type=2&encoding-type=url&max-keys={PAGE}");
            if let Some(p) = prefix {
                target.push_str(&format!("&prefix={p}"));
            }
            if let Some(t) = &token {
                target.push_str(&format!("&continuation-token={t}"));
            }
            let answer = self.ask("get", "GET", &target, "body=65536")?;
            match field(&answer, "status") {
                Some("200") => {}
                Some("404") => return Ok(keys),
                _ => return Err(failed(&format!("listing {bucket}"), &answer)),
            }
            let body = body_of(&answer)?;
            let page = page_of(&String::from_utf8_lossy(&body))?;
            keys.extend(page.keys);
            match page.next {
                Some(next) => token = Some(next),
                None => return Ok(keys),
            }
        }
    }
}

/// What a failed request says: its status and the store's code, or why it was not answered.
fn failed(what: &str, answer: &str) -> String {
    match field(answer, "status") {
        Some(status) => format!(
            "{what}: the store answered {status}{}",
            field(answer, "code").map_or_else(String::new, |c| format!(" {c}"))
        ),
        None => format!("{what}: {}", field(answer, "failed").unwrap_or("no answer")),
    }
}

/// The body the visitor showed at the end of its answer (`body=`, its bytes as they are but
/// `\xNN`); refused if it was cut.
fn body_of(answer: &str) -> Result<Vec<u8>, String> {
    let after = answer
        .split_once(" elapsed-us=")
        .map_or("", |(_, rest)| rest);
    let (head, text) = after.split_once(" body=").unwrap_or((after, ""));
    if head.contains("body-cut=yes") {
        return Err("an answer longer than the visitor shows".to_owned());
    }
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&b, tail)) = rest.split_first() {
        if b == b'\\'
            && let Some(hex) = tail.get(1..3).filter(|_| tail.first() == Some(&b'x'))
            && let Some(byte) = std::str::from_utf8(hex)
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(byte);
            rest = tail.get(3..).unwrap_or_default();
            continue;
        }
        out.push(b);
        rest = tail;
    }
    Ok(out)
}

/// One page of a `ListBucketResult`.
struct Page {
    keys: Vec<(String, u64)>,
    next: Option<String>,
}

/// The text between `<tag>` and `</tag>` from the start of `text`, and what follows it.
fn element<'a>(text: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let (_, rest) = text.split_once(&format!("<{tag}>"))?;
    rest.split_once(&format!("</{tag}>"))
}

fn page_of(xml: &str) -> Result<Page, String> {
    if !xml.contains("<ListBucketResult") {
        return Err("a listing that is not a ListBucketResult".to_owned());
    }
    let mut keys = Vec::new();
    let mut rest = xml;
    while let Some((entry, after)) = element(rest, "Contents") {
        let key = element(entry, "Key").map(|(k, _)| k.to_owned());
        let size = element(entry, "Size").and_then(|(s, _)| s.parse::<u64>().ok());
        match (key, size) {
            (Some(k), Some(s)) if !k.is_empty() => keys.push((k, s)),
            _ => return Err("a listing entry without a key or a size".to_owned()),
        }
        rest = after;
    }
    let truncated = element(xml, "IsTruncated").is_some_and(|(t, _)| t == "true");
    let next = element(xml, "NextContinuationToken").map(|(t, _)| t.to_owned());
    match (truncated, next) {
        (true, Some(t)) if t.bytes().all(|b| b.is_ascii_alphanumeric()) => Ok(Page {
            keys,
            next: Some(t),
        }),
        (true, _) => Err("a truncated listing without a continuation token".to_owned()),
        (false, _) => Ok(Page { keys, next: None }),
    }
}

/// The app name a key of bucket `apps` belongs to: a place `<name>-<12 hex>/…`, its record
/// `<name>-<12 hex>.failed`, or a record `<name>.…`.
fn name_of(key: &str) -> &str {
    let end = key
        .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
        .unwrap_or(key.len());
    let head = key.get(..end).unwrap_or(key);
    let cut = head.len().saturating_sub(13);
    match (head.get(..cut), head.get(cut..)) {
        (Some(name), Some(tail))
            if !name.is_empty()
                && tail.starts_with('-')
                && tail
                    .bytes()
                    .skip(1)
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && tail.len() == 13 =>
        {
            name
        }
        _ => head,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_belong_to_their_app() {
        assert_eq!(
            name_of("agent-made-book-0123456789ab/server.js"),
            "agent-made-book"
        );
        assert_eq!(
            name_of("agent-made-book-0123456789ab/.place"),
            "agent-made-book"
        );
        assert_eq!(
            name_of("agent-made-book-0123456789ab.failed"),
            "agent-made-book"
        );
        assert_eq!(name_of("agent-made-book.lineage"), "agent-made-book");
        // Not twelve hex digits: part of the name.
        assert_eq!(name_of("agent-made-book-01234/x"), "agent-made-book-01234");
        assert_eq!(
            name_of("agent-made-0123456789xy/x"),
            "agent-made-0123456789xy"
        );
    }

    #[test]
    fn a_listing_is_read_a_page_at_a_time() {
        let xml = "<?xml version=\"1.0\"?><ListBucketResult><Name>apps</Name>\
            <IsTruncated>true</IsTruncated><NextContinuationToken>6162</NextContinuationToken>\
            <Contents><Key>a-0123456789ab/server.js</Key><ETag>&quot;x&quot;</ETag><Size>12</Size></Contents>\
            <Contents><Key>a-0123456789ab/.place</Key><ETag>&quot;y&quot;</ETag><Size>30</Size></Contents>\
            </ListBucketResult>";
        let page = page_of(xml).unwrap();
        assert_eq!(page.keys.len(), 2);
        assert_eq!(bytes(&page.keys), 42);
        assert_eq!(page.next.as_deref(), Some("6162"));
        let last = page_of("<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>")
            .unwrap();
        assert!(last.keys.is_empty() && last.next.is_none());
        assert!(page_of("<Error/>").is_err());
        assert!(
            page_of("<ListBucketResult><IsTruncated>true</IsTruncated></ListBucketResult>")
                .is_err()
        );
    }

    #[test]
    fn a_shown_body_is_read_back() {
        let answer = "response id=m status=200 elapsed-us=5 body=a\\x20b\\x5cc";
        assert_eq!(body_of(answer).unwrap(), b"a b\\c");
        assert!(body_of("response id=m status=200 elapsed-us=5 body-cut=yes body=ab").is_err());
        assert_eq!(
            body_of("response id=m status=404 elapsed-us=5").unwrap(),
            b""
        );
    }
}
