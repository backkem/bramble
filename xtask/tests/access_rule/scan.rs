//! The scanner of `spec/enforcement.md`, section 7: what the tree's crate graph and sources say
//! about where access is decided, as findings a ledger is compared with.
//!
//! It reads Rust as tokens (comments dropped, strings kept as literals), follows `use` trees to
//! know which names come from the crates it watches, and names each finding by its file and the
//! item it sits in (at most two levels: `Clients::handle`, `main`). Test code is not read: a
//! crate's `tests/`, `benches/` and `examples/`, a file named `tests.rs` or under a directory
//! `tests`, and any item under `#[cfg(test)]`.

use std::collections::{BTreeMap, BTreeSet};

/// The access core: the one crate that decides.
pub(crate) const CORE: &str = "bramble-access";

/// The crates that may depend on the core (check 1): the node, the one decider; gossip, which
/// carries records in the node; the owner's tools that make records (`bramble-owner`, and
/// `brambled`'s `ctl`); the simulator and the scenarios.
pub(crate) const MAY_DEPEND_ON_CORE: [&str; 6] = [
    "bramble-node",
    "bramble-gossip",
    "bramble-owner",
    "brambled",
    "bramble-sim",
    "bramble-scenarios",
];

/// Crates that are the old rule whole (check 1): each is a finding while it exists, and so is
/// every crate that depends on it (but by `[dev-dependencies]`).
pub(crate) const OLD_CRATES: [&str; 1] = ["bramble-out-rules"];

/// Whose dependents are findings of check 1 (the core's are, unless listed above).
const DEPENDENTS_WATCHED: [&str; 1] = ["bramble-out-rules"];

/// The core's hook (check 2): what a point may name of the core. Everything under
/// `bramble_access::hook`, and the sealed value's types, which the hook's `seal` and `open` take.
const HOOK_ITEMS: [&str; 5] = [
    "hook",
    "DerivedSealingKey",
    "SecretValue",
    "ToSeal",
    "Outcome",
];

/// The retired rule of the core's crate (check 4): `allows` and its words, the app grant, and
/// the reading of a signature that names a caller for `allows`.
const OLD_CORE_ITEMS: [&str; 17] = [
    "Request",
    "Who",
    "Reach",
    "Act",
    "allows",
    "PLACES",
    "AppGrant",
    "GrantError",
    "GRANT_VERSION",
    "MAX_COUNT",
    "MAX_GRANT",
    "MAX_GRANT_REPLICAS",
    "signer",
    "Signer",
    "Seen",
    "SKEW",
    "Refusal",
];

/// A name or a string literal that marks a decision wherever it stands (check 4).
pub(crate) struct Mark {
    /// The name, or the literal's text.
    pub(crate) text: &'static str,
    /// Whether it is a string literal (compared without regard to case) or a name.
    pub(crate) literal: bool,
    /// The crates it marks a decision in; none: every crate read.
    pub(crate) crates: &'static [&'static str],
    /// A credential field or a signature check: not in the crates of N2's exempt list.
    pub(crate) credential: bool,
    /// What it is.
    pub(crate) what: &'static str,
}

const fn name(text: &'static str, what: &'static str) -> Mark {
    Mark {
        text,
        literal: false,
        crates: &[],
        credential: false,
        what,
    }
}

const fn check(text: &'static str, what: &'static str) -> Mark {
    Mark {
        text,
        literal: false,
        crates: &[],
        credential: true,
        what,
    }
}

const fn literal(text: &'static str, crates: &'static [&'static str], what: &'static str) -> Mark {
    Mark {
        text,
        literal: true,
        crates,
        credential: false,
        what,
    }
}

/// The marks. A name is found in its definition too.
pub(crate) const MARKS: [Mark; 25] = [
    name("UPLINK_RULES", "the uplink's egress list"),
    Mark {
        crates: &["bramble-state"],
        ..name("NotOwner", "the shared map's owned key")
    },
    name("TcpTo", "a tunnel's inbound filter"),
    name("AnyTo", "a tunnel's inbound filter"),
    name("ImportPolicy", "what an image may import, by hash"),
    name("set_supply_admission", "what an image may import, by hash"),
    check("verify_grant", "a grant's signature checked"),
    check("verify_invite", "an invite's signature checked"),
    check("verify_link_proof", "a link's proof checked"),
    check("verify_request", "an owner's request signature checked"),
    check("verify_leaving", "a word of leaving's signature checked"),
    check("verify_incarnation", "an incarnation's signature checked"),
    check("verify_strict", "an Ed25519 signature checked"),
    check("verify_es256", "an ES256 assertion checked"),
    literal(
        "--allow",
        &["brambled"],
        "a host argument that states policy (N3)",
    ),
    literal(
        "--grant",
        &["brambled"],
        "a host argument that states policy (N3)",
    ),
    literal(
        "--sign-in",
        &["brambled"],
        "a host argument that states policy (N3)",
    ),
    literal(
        "--way-out",
        &["brambled"],
        "a host argument that states policy (N3)",
    ),
    literal(
        "app-grant",
        NODE_CONFIG,
        "a configuration key that states policy (N3)",
    ),
    literal(
        "sign-in",
        NODE_CONFIG,
        "a configuration key that states policy (N3)",
    ),
    literal(
        "way-out.allow",
        NODE_CONFIG,
        "a configuration key that states policy (N3)",
    ),
    Mark {
        credential: true,
        ..literal("authorization", &[], "a credential field")
    },
    Mark {
        credential: true,
        ..literal("x-amz-date", &[], "a credential field (S3's signature)")
    },
    Mark {
        credential: true,
        ..literal(
            "x-amz-content-sha256",
            &[],
            "a credential field (S3's signature)",
        )
    },
    Mark {
        credential: true,
        ..literal("x-amz-security-token", &[], "a credential field")
    },
];

/// Where a box's configuration keys are read and written: the node, the fabric, the wiring.
const NODE_CONFIG: &[&str] = &["bramble-node", "bramble-fabric", "bramble-box"];

/// Crates whose credential fields and signature checks are not access (N2's exempt list): a
/// client that signs (`bramble-sigv4`, `bramble-client`), the world's TLS servers
/// (`bramble-http-client`), and the stand-ins of the world that tests run against.
pub(crate) const EXEMPT_FROM_CREDENTIALS: [&str; 7] = [
    "bramble-sigv4",
    "bramble-client",
    "bramble-http-client",
    "bramble-meeting-probe",
    "bramble-provider-standin",
    "bramble-way-out-probe",
    "bramble-scenarios",
];

/// Crates not read for checks 2 and 4: the core; the simulator, whose checks are oracles of the
/// old rule and the core alike; and the old crates, each a finding whole (check 1).
pub(crate) const NOT_READ: [&str; 3] = [CORE, "bramble-sim", "bramble-out-rules"];

/// The crates watched by name, as a Rust path names them.
const WATCHED_CRATES: [(&str, &str); 2] = [
    ("bramble_access", CORE),
    ("bramble_out_rules", "bramble-out-rules"),
];

/// One finding: a check, where (a crate edge or a file), the item, and the marks found there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Finding {
    pub(crate) check: u8,
    pub(crate) place: String,
    pub(crate) item: String,
    pub(crate) marks: BTreeSet<String>,
}

impl std::fmt::Display for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let marks: Vec<&str> = self.marks.iter().map(String::as_str).collect();
        write!(
            f,
            "{} | {} | {} | {}",
            self.check,
            self.place,
            self.item,
            marks.join(" ")
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Tokens.

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    Ident(String),
    Punct(char),
    Str(String),
    Other,
}

fn lex(src: &str) -> Vec<Tok> {
    let s: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let at = |i: usize| s.get(i).copied().unwrap_or('\0');
    while i < s.len() {
        let c = s[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && at(i + 1) == '/' {
            while i < s.len() && s[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && at(i + 1) == '*' {
            let mut depth = 0;
            while i < s.len() {
                if s[i] == '/' && at(i + 1) == '*' {
                    depth += 1;
                    i += 2;
                } else if s[i] == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if (c == 'r' || c == 'b' || c == 'c') && raw_string_at(&s, i).is_some() {
            let (text, end) = raw_string_at(&s, i).unwrap_or_default();
            out.push(Tok::Str(text));
            i = end;
        } else if (c == 'b' || c == 'c') && at(i + 1) == '"' {
            let (text, end) = quoted(&s, i + 1);
            out.push(Tok::Str(text));
            i = end;
        } else if c == '"' {
            let (text, end) = quoted(&s, i);
            out.push(Tok::Str(text));
            i = end;
        } else if c == 'b' && at(i + 1) == '\'' {
            i = char_literal(&s, i + 1);
            out.push(Tok::Other);
        } else if c == '\'' {
            // A char literal or a lifetime.
            if at(i + 1) == '\\' || at(i + 2) == '\'' {
                i = char_literal(&s, i);
                out.push(Tok::Other);
            } else {
                i += 1;
                while i < s.len() && (s[i].is_alphanumeric() || s[i] == '_') {
                    i += 1;
                }
                out.push(Tok::Other);
            }
        } else if c == 'r' && at(i + 1) == '#' && (at(i + 2).is_alphabetic() || at(i + 2) == '_') {
            let start = i + 2;
            i = start;
            while i < s.len() && (s[i].is_alphanumeric() || s[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(s[start..i].iter().collect()));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < s.len() && (s[i].is_alphanumeric() || s[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(s[start..i].iter().collect()));
        } else if c.is_ascii_digit() {
            while i < s.len()
                && (s[i].is_alphanumeric()
                    || s[i] == '_'
                    || (s[i] == '.' && at(i + 1).is_ascii_digit()))
            {
                i += 1;
            }
            out.push(Tok::Other);
        } else {
            out.push(Tok::Punct(c));
            i += 1;
        }
    }
    out
}

/// A raw string (`r"…"`, `r#"…"#`, `br"…"`, `cr"…"`) starting at `i`: its text and its end.
fn raw_string_at(s: &[char], i: usize) -> Option<(String, usize)> {
    let mut j = i;
    if s.get(j) == Some(&'b') || s.get(j) == Some(&'c') {
        j += 1;
    }
    if s.get(j) != Some(&'r') {
        return None;
    }
    j += 1;
    let mut hashes = 0;
    while s.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    if s.get(j) != Some(&'"') {
        return None;
    }
    j += 1;
    let start = j;
    while j < s.len() {
        if s[j] == '"' && (1..=hashes).all(|k| s.get(j + k) == Some(&'#')) {
            return Some((s[start..j].iter().collect(), j + 1 + hashes));
        }
        j += 1;
    }
    Some((s[start..].iter().collect(), s.len()))
}

/// A quoted string whose opening quote is at `i`: its text (escapes kept) and its end.
fn quoted(s: &[char], i: usize) -> (String, usize) {
    let mut j = i + 1;
    let start = j;
    while j < s.len() && s[j] != '"' {
        if s[j] == '\\' {
            j += 1;
        }
        j += 1;
    }
    (s[start..j.min(s.len())].iter().collect(), j + 1)
}

/// The end of a char literal whose opening quote is at `i`.
fn char_literal(s: &[char], i: usize) -> usize {
    let mut j = i + 1;
    while j < s.len() && s[j] != '\'' {
        if s[j] == '\\' {
            j += 1;
        }
        j += 1;
    }
    j + 1
}

// ---------------------------------------------------------------------------------------------
// Sources.

fn ident(t: Option<&Tok>) -> Option<&str> {
    match t {
        Some(Tok::Ident(s)) => Some(s),
        _ => None,
    }
}

fn is_punct(t: Option<&Tok>, c: char) -> bool {
    t == Some(&Tok::Punct(c))
}

fn is_path_sep(toks: &[Tok], i: usize) -> bool {
    is_punct(toks.get(i), ':') && is_punct(toks.get(i + 1), ':')
}

/// Whether the token before `i` leaves `i` at the start of an item.
fn at_item_start(toks: &[Tok], i: usize) -> bool {
    match i.checked_sub(1).and_then(|p| toks.get(p)) {
        None => true,
        Some(Tok::Punct(';' | '}' | '{' | ']' | ')')) => true,
        Some(Tok::Ident(k)) => matches!(k.as_str(), "pub" | "unsafe" | "default" | "async"),
        _ => false,
    }
}

/// Reads one source file: the findings of checks 2 and 4 in it, keyed by item.
///
/// `krate` is the crate it belongs to, which says which marks count (N2's exempt list, and a
/// mark's own crates).
pub(crate) fn scan_source(src: &str, krate: &str) -> BTreeMap<(u8, String), BTreeSet<String>> {
    let toks = lex(src);
    let crate_names: BTreeMap<&str, &str> = WATCHED_CRATES.iter().copied().collect();
    let mut aliases: BTreeMap<String, String> = BTreeMap::new(); // local name -> crate
    let mut imported: BTreeMap<String, (String, String)> = BTreeMap::new(); // local -> (crate, item)
    let mut found: BTreeMap<(u8, String), BTreeSet<String>> = BTreeMap::new();

    // First pass: the `use` trees of the file, wherever they stand (but under `#[cfg(test)]`).
    let skipped = test_ranges(&toks);
    let mut i = 0;
    while i < toks.len() {
        if skipped.iter().any(|r| r.contains(&i)) {
            i += 1;
            continue;
        }
        if ident(toks.get(i)) == Some("use") && at_item_start(&toks, i) {
            let end = (i..toks.len())
                .find(|&j| is_punct(toks.get(j), ';'))
                .unwrap_or(toks.len());
            let mut leaves = Vec::new();
            use_tree(&toks[i + 1..end], &[], &mut leaves);
            for (path, local) in leaves {
                let first = path.first().map(String::as_str).unwrap_or("");
                let Some(krate) = crate_names.get(first) else {
                    continue;
                };
                match path.get(1) {
                    None => {
                        aliases.insert(local, (*krate).to_owned());
                    }
                    Some(item) => {
                        imported.insert(local, ((*krate).to_owned(), item.clone()));
                    }
                }
            }
            i = end;
        }
        i += 1;
    }
    for (name, krate) in &crate_names {
        aliases.insert((*name).to_owned(), (*krate).to_owned());
    }

    // Second pass: every name, with the item it stands in.
    let mut items = Items::default();
    let mut in_use: Option<(usize, bool)> = None; // (end, public)
    let mut i = 0;
    while i < toks.len() {
        if let Some(r) = skipped.iter().find(|r| r.contains(&i)) {
            i = r.end;
            continue;
        }
        items.step(&toks, i);
        if ident(toks.get(i)) == Some("use") && at_item_start(&toks, i) {
            let end = (i..toks.len())
                .find(|&j| is_punct(toks.get(j), ';'))
                .unwrap_or(toks.len());
            let public = i
                .checked_sub(1)
                .and_then(|p| toks.get(p))
                .is_some_and(|t| *t == Tok::Ident("pub".into()) || *t == Tok::Punct(')'));
            in_use = Some((end, public));
        }
        if let Some((end, _)) = in_use
            && i >= end
        {
            in_use = None;
        }
        let label = items.label();
        let mut mark = |check: u8, what: String, label: &str| {
            found
                .entry((check, label.to_owned()))
                .or_default()
                .insert(what);
        };
        match &toks[i] {
            Tok::Ident(name) => {
                let prev_sep = i >= 2 && is_path_sep(&toks, i - 2);
                let prev_dot = is_punct(i.checked_sub(1).and_then(|p| toks.get(p)), '.');
                if let Some((_, public)) = in_use {
                    // A watched item re-exported is a finding where it is re-exported.
                    if public && let Some((krate, item)) = use_target(&toks, i, &crate_names) {
                        mark(core_check(&krate, &item), item.clone(), "pub use");
                    }
                } else if let Some(krate) = aliases.get(name.as_str()).filter(|_| !prev_sep)
                    && is_path_sep(&toks, i + 1)
                    && let Some(item) = ident(toks.get(i + 3))
                {
                    if let Some(c) = watched(krate, item) {
                        mark(c, item.to_owned(), &label);
                    }
                    i += 4;
                    continue;
                } else if let Some((krate, item)) = imported.get(name.as_str())
                    && !prev_sep
                    && !prev_dot
                    && let Some(c) = watched(krate, item)
                {
                    mark(c, item.clone(), &label);
                }
                if in_use.is_none()
                    && let Some(m) = MARKS.iter().find(|m| !m.literal && m.text == name)
                    && counts(m, krate)
                {
                    mark(4, name.clone(), &label);
                }
            }
            Tok::Str(text) if in_use.is_none() => {
                if let Some(m) = MARKS.iter().find(|m| m.literal && literal_is(m.text, text))
                    && counts(m, krate)
                {
                    mark(4, format!("\"{}\"", m.text), &label);
                }
            }
            _ => {}
        }
        i += 1;
    }
    found
}

/// The check a watched item of a crate is a finding of, if it is one.
fn watched(krate: &str, item: &str) -> Option<u8> {
    match krate {
        CORE if HOOK_ITEMS.contains(&item) => None,
        CORE => Some(core_check(krate, item)),
        "bramble-out-rules" => Some(4),
        _ => None,
    }
}

fn core_check(krate: &str, item: &str) -> u8 {
    if krate == CORE && !OLD_CORE_ITEMS.contains(&item) {
        2
    } else {
        4
    }
}

/// For a name inside a public `use`, the watched crate and item it re-exports, if it is the
/// last name of a path that starts at a watched crate.
fn use_target(toks: &[Tok], i: usize, crates: &BTreeMap<&str, &str>) -> Option<(String, String)> {
    // Walk back to the start of the `use` and read its tree; find the leaf ending at this name.
    let start = (0..i).rev().find(|&j| ident(toks.get(j)) == Some("use"))?;
    let end = (i..toks.len()).find(|&j| is_punct(toks.get(j), ';'))?;
    let mut leaves = Vec::new();
    use_tree(&toks[start + 1..end], &[], &mut leaves);
    let name = ident(toks.get(i))?;
    let following = ident(toks.get(i + 1)).is_none() && !is_path_sep(toks, i + 1);
    leaves.into_iter().find_map(|(path, _)| {
        let krate = crates.get(path.first()?.as_str())?;
        let item = path.get(1)?;
        (following && path.last().map(String::as_str) == Some(name))
            .then(|| watched(krate, item).map(|_| ((*krate).to_owned(), item.clone())))
            .flatten()
    })
}

/// Whether a mark counts in a crate.
fn counts(m: &Mark, krate: &str) -> bool {
    (m.crates.is_empty() || m.crates.contains(&krate))
        && !(m.credential && EXEMPT_FROM_CREDENTIALS.contains(&krate))
}

/// Whether a literal's text is a mark's, without regard to case.
fn literal_is(mark: &str, text: &str) -> bool {
    text.eq_ignore_ascii_case(mark)
}

/// What a mark is, for a person reading a failure.
pub(crate) fn meaning(mark: &str) -> &'static str {
    let bare = mark.trim_matches('"');
    if bare == "old-crate" {
        "a crate that is the old rule whole"
    } else if bare == "depends" {
        "a crate that depends on the core and section 7 does not list, or on an old crate"
    } else if let Some(m) = MARKS.iter().find(|m| m.text == bare) {
        m.what
    } else if OLD_CORE_ITEMS.contains(&bare) {
        "the core's retired rule (`allows`, its words, the app grant, its signature reading)"
    } else {
        "a part of the core that is not the hook, or an item of the out rules"
    }
}

/// The leaves of a `use` tree: each path and the local name it gives.
fn use_tree(toks: &[Tok], prefix: &[String], out: &mut Vec<(Vec<String>, String)>) {
    // Split at top-level commas.
    let mut depth = 0;
    let mut start = 0;
    for (j, t) in toks.iter().enumerate() {
        match t {
            Tok::Punct('{') => depth += 1,
            Tok::Punct('}') => depth -= 1,
            Tok::Punct(',') if depth == 0 => {
                use_leaf(&toks[start..j], prefix, out);
                start = j + 1;
            }
            _ => {}
        }
    }
    use_leaf(&toks[start..], prefix, out);
}

fn use_leaf(toks: &[Tok], prefix: &[String], out: &mut Vec<(Vec<String>, String)>) {
    let mut path = prefix.to_vec();
    let mut j = 0;
    if is_path_sep(toks, 0) {
        j = 2;
    }
    while j < toks.len() {
        match &toks[j] {
            Tok::Ident(s) if s == "as" => {
                let local = ident(toks.get(j + 1)).unwrap_or("_").to_owned();
                if path.last().map(String::as_str) == Some("self") {
                    path.pop();
                }
                out.push((path, local));
                return;
            }
            Tok::Ident(s) if s == "self" => path.push(s.clone()),
            Tok::Ident(s) => path.push(s.clone()),
            Tok::Punct('{') => {
                let close = matching(toks, j).unwrap_or(toks.len());
                use_tree(&toks[j + 1..close.min(toks.len())], &path, out);
                return;
            }
            Tok::Punct('*') => {
                path.push("*".into());
                out.push((path, "*".into()));
                return;
            }
            _ => {}
        }
        j += 1;
    }
    if path.last().map(String::as_str) == Some("self") {
        path.pop();
    }
    if let Some(local) = path.last().cloned()
        && path.len() > prefix.len()
    {
        out.push((path, local));
    } else if path.len() == prefix.len() && !path.is_empty() {
        // `{self}`: the prefix itself.
        let local = path.last().cloned().unwrap_or_default();
        out.push((path, local));
    }
}

fn matching(toks: &[Tok], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (j, t) in toks.iter().enumerate().skip(open) {
        match t {
            Tok::Punct('{' | '(' | '[') => depth += 1,
            Tok::Punct('}' | ')' | ']') => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
    }
    None
}

/// The token ranges of items under `#[cfg(test)]`.
fn test_ranges(toks: &[Tok]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 5 < toks.len() {
        let attr = is_punct(toks.get(i), '#')
            && is_punct(toks.get(i + 1), '[')
            && ident(toks.get(i + 2)) == Some("cfg")
            && is_punct(toks.get(i + 3), '(')
            && ident(toks.get(i + 4)) == Some("test")
            && is_punct(toks.get(i + 5), ')');
        if !attr {
            i += 1;
            continue;
        }
        // The item runs to its `;` before anything opens, or to the close of what it opens.
        let mut j = i + 7;
        let mut depth = 0;
        while j < toks.len() {
            match &toks[j] {
                Tok::Punct('{' | '(' | '[') => depth += 1,
                Tok::Punct('}' | ')' | ']') => {
                    depth -= 1;
                    if depth == 0 && toks[j] == Tok::Punct('}') {
                        break;
                    }
                }
                Tok::Punct(';') if depth == 0 => break,
                _ => {}
            }
            j += 1;
        }
        out.push(i..j + 1);
        i = j + 1;
    }
    out
}

/// The items a token stands in.
#[derive(Default)]
struct Items {
    depth: usize,
    /// How deep in parentheses and brackets: a `;` there ends nothing.
    nest: usize,
    frames: Vec<(String, usize)>,
    pending: Option<String>,
    flat: Option<(String, usize)>,
}

impl Items {
    fn step(&mut self, toks: &[Tok], i: usize) {
        match &toks[i] {
            Tok::Punct('{') => {
                self.depth += 1;
                if let Some(name) = self.pending.take() {
                    self.frames.push((name, self.depth));
                }
            }
            Tok::Punct('}') => {
                while self.frames.last().is_some_and(|f| f.1 == self.depth) {
                    self.frames.pop();
                }
                self.depth = self.depth.saturating_sub(1);
            }
            Tok::Punct('(' | '[') => self.nest += 1,
            Tok::Punct(')' | ']') => self.nest = self.nest.saturating_sub(1),
            Tok::Punct(';') if self.nest == 0 => {
                self.pending = None;
                if self.flat.as_ref().is_some_and(|f| f.1 == self.depth) {
                    self.flat = None;
                }
            }
            Tok::Ident(k) => match k.as_str() {
                "fn" | "struct" | "enum" | "union" | "trait" | "mod" => {
                    if let Some(name) = ident(toks.get(i + 1)) {
                        self.pending = Some(name.to_owned());
                    }
                }
                "const" | "static" | "type"
                    if at_item_start(toks, i) || self.after_pub(toks, i) =>
                {
                    if let Some(name) = ident(toks.get(i + 1)).filter(|n| *n != "fn" && *n != "mut")
                    {
                        self.flat = Some((name.to_owned(), self.depth));
                    } else if let Some(name) = ident(toks.get(i + 2)) {
                        self.flat = Some((name.to_owned(), self.depth));
                    }
                }
                "impl" if at_item_start(toks, i) => {
                    self.pending = impl_name(toks, i + 1);
                }
                "macro_rules" => {
                    if let Some(name) = ident(toks.get(i + 2)) {
                        self.pending = Some(name.to_owned());
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn after_pub(&self, toks: &[Tok], i: usize) -> bool {
        i.checked_sub(1).and_then(|p| toks.get(p)) == Some(&Tok::Punct(')'))
    }

    fn label(&self) -> String {
        let mut names: Vec<&str> = self.frames.iter().map(|f| f.0.as_str()).collect();
        if let Some(p) = &self.pending {
            names.push(p);
        } else if let Some(f) = &self.flat {
            names.push(&f.0);
        }
        names.truncate(2);
        if names.is_empty() {
            "(file)".to_owned()
        } else {
            names.join("::")
        }
    }
}

/// The type an `impl` is for: the last name of its type, after `for` if there is one.
fn impl_name(toks: &[Tok], mut j: usize) -> Option<String> {
    let mut angle = 0i32;
    let mut last: Option<String> = None;
    while j < toks.len() {
        match &toks[j] {
            Tok::Punct('<') => angle += 1,
            Tok::Punct('>') if !is_punct(toks.get(j.wrapping_sub(1)), '-') => angle -= 1,
            Tok::Punct('{') | Tok::Punct(';') if angle == 0 => break,
            Tok::Ident(s) if angle == 0 => match s.as_str() {
                "for" => last = None,
                "where" => break,
                "dyn" | "mut" | "const" | "unsafe" => {}
                _ => last = Some(s.clone()),
            },
            _ => {}
        }
        j += 1;
    }
    last
}

// ---------------------------------------------------------------------------------------------
// The crate graph.

/// One workspace member, as `cargo metadata` gives it.
#[derive(Clone, Debug)]
pub(crate) struct Member {
    pub(crate) name: String,
    pub(crate) dir: std::path::PathBuf,
    /// The workspace members it depends on, but by `[dev-dependencies]`.
    pub(crate) deps: BTreeSet<String>,
}

/// Reads the members out of `cargo metadata --no-deps`'s JSON.
pub(crate) fn members(metadata: &serde_json::Value) -> Vec<Member> {
    let packages = metadata["packages"].as_array().cloned().unwrap_or_default();
    let names: BTreeSet<String> = packages
        .iter()
        .filter_map(|p| p["name"].as_str().map(str::to_owned))
        .collect();
    packages
        .iter()
        .map(|p| Member {
            name: p["name"].as_str().unwrap_or_default().to_owned(),
            dir: std::path::Path::new(p["manifest_path"].as_str().unwrap_or_default())
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_default(),
            deps: p["dependencies"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|d| d["kind"].as_str() != Some("dev"))
                .filter_map(|d| d["name"].as_str().map(str::to_owned))
                .filter(|n| names.contains(n))
                .collect(),
        })
        .collect()
}

/// Check 1: an old crate that exists; a dependent of the core not listed; a dependent of an old
/// crate.
pub(crate) fn graph(members: &[Member]) -> Vec<Finding> {
    let mut out = Vec::new();
    for m in members {
        if OLD_CRATES.contains(&m.name.as_str()) {
            out.push(Finding {
                check: 1,
                place: m.name.clone(),
                item: "(crate)".into(),
                marks: ["old-crate".to_owned()].into(),
            });
        }
        for d in &m.deps {
            let edge = d == CORE && !MAY_DEPEND_ON_CORE.contains(&m.name.as_str())
                || DEPENDENTS_WATCHED.contains(&d.as_str());
            if edge {
                out.push(Finding {
                    check: 1,
                    place: format!("{} -> {d}", m.name),
                    item: "(crate)".into(),
                    marks: ["depends".to_owned()].into(),
                });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Check 3: the core's answer, permit and spent permit are made only by the core.

/// The structs of the hook that only the core makes.
pub(crate) const CORE_MADE: [&str; 4] = ["Answer", "Permit", "Spent", "Refusal"];

/// Those of them a point must not keep or copy.
const NOT_COPIED: [&str; 2] = ["Permit", "Spent"];

/// Check 3 over the hook's source: a public field, a derived or written `Default`, a
/// `Deserialize`, a public `fn` returning `Self` or the type in its own `impl`, and for a permit
/// a `Clone` or a `Copy`.
pub(crate) fn core_made(hook_src: &str) -> Vec<Finding> {
    let toks = lex(hook_src);
    let mut out = Vec::new();
    let mut flag = |ty: &str, what: &str| {
        out.push(Finding {
            check: 3,
            place: "crates/bramble-access/src/hook.rs".into(),
            item: ty.to_owned(),
            marks: [what.to_owned()].into(),
        });
    };
    for ty in CORE_MADE {
        // `pub struct <ty>`, with its attributes before it.
        let Some(at) = (0..toks.len()).find(|&j| {
            ident(toks.get(j)) == Some("pub")
                && ident(toks.get(j + 1)) == Some("struct")
                && ident(toks.get(j + 2)) == Some(ty)
        }) else {
            flag(ty, "no such struct");
            continue;
        };
        let mut a = at;
        let mut derives = BTreeSet::new();
        while a >= 2 && is_punct(toks.get(a - 1), ']') {
            let open = (0..a)
                .rev()
                .find(|&j| is_punct(toks.get(j), '#'))
                .unwrap_or(0);
            if ident(toks.get(open + 2)) == Some("derive") {
                for t in &toks[open..a] {
                    if let Tok::Ident(s) = t {
                        derives.insert(s.clone());
                    }
                }
            }
            a = open;
        }
        for d in ["Default", "Deserialize"] {
            if derives.contains(d) {
                flag(ty, &format!("derives {d}"));
            }
        }
        if NOT_COPIED.contains(&ty) {
            for d in ["Clone", "Copy"] {
                if derives.contains(d) {
                    flag(ty, &format!("derives {d}"));
                }
            }
        }
        // Its fields: none `pub` but `pub(crate)`.
        let open = at + 3;
        if is_punct(toks.get(open), '{') || is_punct(toks.get(open), '(') {
            let close = matching(&toks, open).unwrap_or(toks.len());
            for j in open..close {
                if ident(toks.get(j)) == Some("pub") && !is_punct(toks.get(j + 1), '(') {
                    flag(ty, "a public field");
                }
            }
        }
        // `impl Default for <ty>`, `impl Clone for <ty>`, and a `pub fn` that makes one.
        for j in 0..toks.len() {
            if ident(toks.get(j)) != Some("impl") {
                continue;
            }
            let name = impl_name(&toks, j + 1);
            if name.as_deref() != Some(ty) {
                continue;
            }
            let trait_name = ident(toks.get(j + 1));
            if ident(toks.get(j + 2)) == Some("for") {
                for t in ["Default", "Clone", "Copy", "From"] {
                    if trait_name == Some(t)
                        && (t == "Default" || t == "From" || NOT_COPIED.contains(&ty))
                    {
                        flag(ty, &format!("impl {t}"));
                    }
                }
                continue;
            }
            let Some(body) = (j..toks.len()).find(|&k| is_punct(toks.get(k), '{')) else {
                continue;
            };
            let end = matching(&toks, body).unwrap_or(toks.len());
            for k in body..end {
                if ident(toks.get(k)) == Some("pub") && ident(toks.get(k + 1)) == Some("fn") {
                    // Its return type, up to the body.
                    let sig_end = (k..end)
                        .find(|&m| is_punct(toks.get(m), '{'))
                        .unwrap_or(end);
                    let arrow = (k..sig_end)
                        .find(|&m| is_punct(toks.get(m), '-') && is_punct(toks.get(m + 1), '>'));
                    if let Some(arrow) = arrow {
                        let makes = toks[arrow..sig_end].iter().any(|t| {
                            *t == Tok::Ident("Self".into()) || *t == Tok::Ident(ty.into())
                        });
                        let takes_self = toks[k..arrow]
                            .iter()
                            .any(|t| *t == Tok::Ident("self".into()));
                        if makes && !takes_self {
                            let f = ident(toks.get(k + 2)).unwrap_or("?");
                            flag(ty, &format!("pub fn {f} makes one"));
                        }
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The tree.

/// Whether a path under a crate is test code, which the scan does not read.
pub(crate) fn is_test_path(rel: &std::path::Path) -> bool {
    rel.components().any(|c| {
        matches!(
            c.as_os_str().to_str(),
            Some("tests" | "benches" | "examples" | "target")
        )
    }) || rel.file_name().and_then(|f| f.to_str()) == Some("tests.rs")
}

/// Checks 2 and 4 over a member's sources.
pub(crate) fn scan_member(root: &std::path::Path, m: &Member) -> Vec<Finding> {
    let mut out = Vec::new();
    if NOT_READ.contains(&m.name.as_str()) {
        return out;
    }
    let mut files = Vec::new();
    rust_files(&m.dir, &m.dir, &mut files);
    for rel in files {
        let Ok(src) = std::fs::read_to_string(m.dir.join(&rel)) else {
            continue;
        };
        let path = m.dir.join(&rel);
        let shown = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        for ((check, item), marks) in scan_source(&src, &m.name) {
            out.push(Finding {
                check,
                place: shown.clone(),
                item,
                marks,
            });
        }
    }
    out
}

fn rust_files(base: &std::path::Path, dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let rel = p.strip_prefix(base).unwrap_or(&p).to_path_buf();
        if is_test_path(&rel) {
            continue;
        }
        if p.is_dir() {
            // A nested crate (a member of its own) is read as itself.
            if p.join("Cargo.toml").exists() {
                continue;
            }
            rust_files(base, &p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(rel);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The ledger.

/// One entry of the ledger: a finding, the rung that moves it and the place of the plan's table.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub(crate) finding: Finding,
    pub(crate) rung: String,
    pub(crate) place: String,
    pub(crate) line: usize,
}

/// The rungs an entry may name: the access ladder's, and `kept` (a place `spec/` says is not a
/// point). The node's membership moved onto the record set (decision 0081), and its rung with it.
pub(crate) const RUNGS: [&str; 7] = ["W3", "W4", "W5", "W6", "W7", "W8", "kept"];

/// Reads the ledger: `check | where | item | marks | rung | place`, `#` for a comment.
pub(crate) fn ledger(text: &str) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line_no = n + 1;
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = t.split(" | ").map(str::trim).collect();
        let [check, place, item, marks, rung, what] = cols[..] else {
            return Err(format!(
                "ledger line {line_no}: six columns, ' | ' between them: {t}"
            ));
        };
        let check: u8 = check
            .parse()
            .map_err(|_| format!("ledger line {line_no}: check {check:?}"))?;
        if !(1..=4).contains(&check) {
            return Err(format!(
                "ledger line {line_no}: check {check} is not 1 to 4"
            ));
        }
        if rung.is_empty() || what.is_empty() || marks.is_empty() {
            return Err(format!(
                "ledger line {line_no}: a rung, a place and marks are needed"
            ));
        }
        if let Some(r) = rung.split(' ').find(|r| !RUNGS.contains(r)) {
            return Err(format!(
                "ledger line {line_no}: {r:?} is not one of {RUNGS:?}"
            ));
        }
        out.push(Entry {
            finding: Finding {
                check,
                place: place.to_owned(),
                item: item.to_owned(),
                marks: marks
                    .split(' ')
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect(),
            },
            rung: rung.to_owned(),
            place: what.to_owned(),
            line: line_no,
        });
    }
    Ok(out)
}

/// What differs between the tree's findings and the ledger: findings the ledger lacks (a new
/// decision outside the core), and entries the tree lacks (moved, so the entry goes).
pub(crate) fn compare(found: &[Finding], ledger: &[Entry]) -> (Vec<Finding>, Vec<Entry>) {
    let listed: BTreeSet<&Finding> = ledger.iter().map(|e| &e.finding).collect();
    let present: BTreeSet<&Finding> = found.iter().collect();
    let new = found
        .iter()
        .filter(|f| !listed.contains(f))
        .cloned()
        .collect();
    let gone = ledger
        .iter()
        .filter(|e| !present.contains(&e.finding))
        .cloned()
        .collect();
    (new, gone)
}
