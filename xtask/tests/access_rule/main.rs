//! The rule's own check (`spec/enforcement.md`, section 7; `AGENTS.md`, "Access is decided in
//! one place"): the tree's findings, from its crate graph and its sources, equal the ledger of
//! what has not moved (`ledger.txt`, beside this file) exactly.
//!
//! A finding the ledger lacks is a new decision about access outside the core: move it into the
//! core, or (only where `spec/` says so) list it with the rung that moves it. An entry the tree
//! lacks is a place that has moved: delete its entry in the same commit. So the ledger only
//! shrinks, and when it is empty no part decides for itself as far as a scan can see.

mod scan;

use std::path::{Path, PathBuf};

use scan::{Finding, compare, core_made, graph, ledger, members, scan_member, scan_source};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits in the workspace")
        .to_owned()
}

fn metadata() -> serde_json::Value {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = std::process::Command::new(cargo)
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--offline",
        ])
        .current_dir(root())
        .output()
        .expect("cargo metadata runs");
    assert!(
        out.status.success(),
        "cargo metadata: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("cargo metadata's JSON")
}

/// Every finding of the tree, in order.
fn tree() -> Vec<Finding> {
    let root = root();
    let members = members(&metadata());
    let mut found = graph(&members);
    for m in &members {
        found.extend(scan_member(&root, m));
    }
    let hook = std::fs::read_to_string(root.join("crates/bramble-access/src/hook.rs"))
        .expect("the core's hook");
    found.extend(core_made(&hook));
    found.sort();
    found
}

#[test]
fn the_tree_equals_the_ledger() {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/access_rule/ledger.txt"),
    )
    .expect("the ledger");
    let mut ledger = ledger(&text).unwrap_or_else(|e| panic!("{e}"));
    // The scenarios stay in the development tree; the public tree (decision 0036) has none, and
    // reads their lines as not its own. Nothing else is left out.
    if !root().join("scenarios").exists() {
        ledger.retain(|e| {
            !(e.finding.place.starts_with("scenarios/")
                || e.finding.place.starts_with("bramble-scenarios -> "))
        });
    }
    let found = tree();
    let (new, gone) = compare(&found, &ledger);
    let mut why = String::new();
    for f in &new {
        why.push_str(&format!(
            "\n  a decision outside the core, not in the ledger (ask the core instead): {f}"
        ));
        for m in &f.marks {
            why.push_str(&format!("\n      {m}: {}", scan::meaning(m)));
        }
    }
    for e in &gone {
        why.push_str(&format!(
            "\n  ledger line {} ({}, {}) is not in the tree as written: if it moved, delete it; \
             if fewer marks are left, write those: {}",
            e.line, e.rung, e.place, e.finding
        ));
    }
    assert!(
        new.is_empty() && gone.is_empty(),
        "spec/enforcement.md, section 7:{why}"
    );
}

/// Prints the tree's findings in the ledger's form, for a rung that moves a part to read.
#[test]
#[ignore = "prints; not a check"]
fn print_the_findings() {
    for f in tree() {
        println!("{f}");
    }
}

// ---------------------------------------------------------------------------------------------
// The check checks (section 7, item 6): a fault planted for each check is found, and the form a
// point should take is not.

fn findings(src: &str) -> Vec<(u8, String, Vec<String>)> {
    findings_in("bramble-node", src)
}

fn findings_in(krate: &str, src: &str) -> Vec<(u8, String, Vec<String>)> {
    scan_source(src, krate)
        .into_iter()
        .map(|((c, item), marks)| (c, item, marks.into_iter().collect()))
        .collect()
}

fn member(name: &str, deps: &[&str]) -> scan::Member {
    scan::Member {
        name: name.into(),
        dir: PathBuf::new(),
        deps: deps.iter().map(|d| (*d).to_owned()).collect(),
    }
}

#[test]
fn check_1_finds_a_crate_that_depends_on_the_core() {
    let planted = graph(&[member("bramble-store", &["bramble-access"])]);
    assert_eq!(planted.len(), 1, "{planted:?}");
    assert_eq!(planted[0].place, "bramble-store -> bramble-access");
    assert!(graph(&[member("bramble-node", &["bramble-access"])]).is_empty());
}

#[test]
fn check_1_finds_an_old_crate_and_its_dependents_and_not_a_dev_dependency() {
    let planted = graph(&[
        member("bramble-out-rules", &[]),
        member("bramble-x", &["bramble-out-rules"]),
    ]);
    let places: Vec<&str> = planted.iter().map(|f| f.place.as_str()).collect();
    assert_eq!(
        places,
        ["bramble-out-rules", "bramble-x -> bramble-out-rules"]
    );
    // A dev-dependency is test code: `members` leaves it out of `deps`.
    let json = serde_json::json!({"packages": [
        {"name": "bramble-access", "manifest_path": "/w/crates/bramble-access/Cargo.toml", "dependencies": []},
        {"name": "bramble-y", "manifest_path": "/w/crates/bramble-y/Cargo.toml", "dependencies": [
            {"name": "bramble-access", "kind": "dev"}]}]});
    assert!(graph(&members(&json)).is_empty());
}

#[test]
fn check_2_finds_a_part_of_the_core_that_is_not_the_hook() {
    let planted = "use bramble_access::eval::evaluate;\nfn point() { evaluate(); }";
    assert_eq!(
        findings(planted),
        [(2, "point".into(), vec!["eval".into()])]
    );
    let through_alias = "use bramble_access as a;\nfn point() { a::view::View::new(); }";
    assert_eq!(
        findings(through_alias),
        [(2, "point".into(), vec!["view".into()])]
    );
    let hook = "use bramble_access::hook::{Ask, Core};\nuse bramble_access::SecretValue;\n\
                fn point(core: &mut Core, ask: Ask<'_>) { let a = core.ask(ask); let _ = a.permit(); }";
    assert!(findings(hook).is_empty(), "{:?}", findings(hook));
}

#[test]
fn check_3_finds_an_answer_or_a_permit_a_point_could_make() {
    let real = std::fs::read_to_string(root().join("crates/bramble-access/src/hook.rs")).unwrap();
    assert!(core_made(&real).is_empty(), "{:?}", core_made(&real));
    let planted = [
        (
            "pub struct Permit {\n    pub action: String,\n}",
            "a public field",
        ),
        (
            "#[derive(Clone, Debug)]\npub struct Permit {\n    action: String,\n}",
            "derives Clone",
        ),
        (
            "#[derive(Default)]\npub struct Answer {\n    x: u8,\n}",
            "derives Default",
        ),
        (
            "pub struct Spent {\n    a: u8,\n}\nimpl Spent {\n    pub fn new() -> Spent { Spent { a: 0 } }\n}",
            "pub fn new makes one",
        ),
        (
            "pub struct Answer {\n    x: u8,\n}\nimpl Default for Answer {\n    fn default() -> Self { Answer { x: 0 } }\n}",
            "impl Default",
        ),
    ];
    for (src, what) in planted {
        let rest =
            "pub struct Answer {} pub struct Permit {} pub struct Spent {} pub struct Refusal {}";
        let found = core_made(&format!("{src}\n{rest}"));
        assert!(
            found.iter().any(|f| f.marks.contains(what)),
            "{what} not found in {src}: {found:?}"
        );
    }
}

#[test]
fn check_4_finds_the_old_rule_and_its_words() {
    // The retired rule, imported and through the crate's alias.
    let planted = "use bramble_access::{self as access, Who};\n\
                   impl Clients { fn handle(&self) { if access::allows(Who::Owner, r, a) {} } }";
    assert_eq!(
        findings(planted),
        [(
            4,
            "Clients::handle".into(),
            vec!["Who".into(), "allows".into()]
        )]
    );
    // A rule of the out side, the uplink's list, a credential field, a policy argument.
    let more = "use bramble_out_rules::Rule;\n\
                fn a(r: &Rule) {}\nconst C: &[&str] = &UPLINK_RULES;\n\
                fn d(h: &Headers) { h.get(\"Authorization\"); }\n\
                fn f(n: NodeId) { n.verify_grant(b, s); }\nfn g(k: &mut Config) { k.remove(\"app-grant\"); }";
    let got = findings(more);
    let want: Vec<(u8, String, Vec<String>)> = vec![
        (4, "C".into(), vec!["UPLINK_RULES".into()]),
        (4, "a".into(), vec!["Rule".into()]),
        (4, "d".into(), vec!["\"authorization\"".into()]),
        (4, "f".into(), vec!["verify_grant".into()]),
        (4, "g".into(), vec!["\"app-grant\"".into()]),
    ];
    assert_eq!(got, want);
    // A host argument that states policy, in the host.
    let host = "fn args(a: &str) { match a { \"--grant\" => {} _ => {} } }";
    assert_eq!(
        findings_in("brambled", host),
        [(4, "args".into(), vec!["\"--grant\"".into()])]
    );
}

#[test]
fn check_4_keeps_a_mark_to_its_crates_and_n2s_exempt_list() {
    // A client signs: it names the credential field, and decides nothing.
    let client =
        "fn sign(r: &mut Request) { r.set(\"authorization\", v); r.set(\"x-amz-date\", d); }";
    assert!(findings_in("bramble-client", client).is_empty());
    assert_eq!(findings_in("bramble-node", client).len(), 1);
    // The sign-in device's own disk is named `sign-in`; only a box's configuration is policy.
    let disk = "const DISK: &str = \"sign-in\";";
    assert!(findings_in("bramble-sign-in", disk).is_empty());
    assert_eq!(
        findings_in("bramble-box", disk),
        [(4, "DISK".into(), vec!["\"sign-in\"".into()])]
    );
}

#[test]
fn check_4_reads_no_comment_no_test_and_no_name_that_only_looks_alike() {
    let clean = "//! `allows` and `Who` were the old rule.\n\
                 use bramble_keys::NodeId;\n\
                 /// Not `bramble_access::allows`.\n\
                 fn a(n: NodeId) { let who = n; self.allows(); }\n\
                 #[cfg(test)]\nmod tests { use bramble_access::Who; fn t() { let _ = Who::Owner; } }\n\
                 fn b() { let s = \"authorization is a word\"; }";
    assert!(findings(clean).is_empty(), "{:?}", findings(clean));
}

#[test]
fn a_re_export_is_found_where_it_is_made() {
    let planted =
        "pub use bramble_access::Who;\npub(crate) use bramble_out_rules::{Rule, HOUR_MS};";
    let got = findings(planted);
    assert_eq!(
        got,
        [(
            4,
            "pub use".into(),
            vec!["HOUR_MS".into(), "Rule".into(), "Who".into()]
        )]
    );
}

#[test]
fn the_ledger_only_shrinks() {
    let found = vec![Finding {
        check: 4,
        place: "a.rs".into(),
        item: "f".into(),
        marks: ["Who".to_owned()].into(),
    }];
    let listed = ledger("4 | a.rs | f | Who | W3 | the store\n").unwrap();
    let (new, gone) = compare(&found, &listed);
    assert!(new.is_empty() && gone.is_empty());
    // The code moved: the entry must go.
    let (new, gone) = compare(&[], &listed);
    assert!(new.is_empty() && gone.len() == 1);
    // A new mark in a listed item is a new finding, and its old entry is gone.
    let mut more = found.clone();
    more[0].marks.insert("allows".into());
    let (new, gone) = compare(&more, &listed);
    assert_eq!((new.len(), gone.len()), (1, 1));
    assert!(
        ledger("4 | a.rs | f | Who | W3\n").is_err(),
        "a place is needed"
    );
    assert!(
        ledger("5 | a.rs | f | Who | W3 | x\n").is_err(),
        "checks 1 to 4 only"
    );
}
