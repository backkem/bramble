//! `--grant '<app grant>'` (decision 0077, a shortcut): the owner's statement that one app may
//! apply apps of its own within bounds, given to the box at its start and read by its node alone.
//! Refused at the start when it does not decode, when a second one is given, and when its prefix
//! covers an app that an `--allow` rule names, so that a grant never widens what a rule gives.

use bramble_access::AppGrant;
use bramble_out_rules::{Requester, Rule};

/// The grant from its fields, as `--grant` takes them (`app=agent prefix=agent-made- count=3
/// replicas=2 image=sha256:<hex>`): its whole text, or the words that refuse it.
pub(crate) fn parse(fields: &str, before: Option<&String>) -> Result<String, String> {
    if before.is_some() {
        return Err(
            "--grant: one grant a box in this shortcut (decision 0077); a second was given"
                .to_owned(),
        );
    }
    AppGrant::from_fields(fields)
        .map(|g| g.encode())
        .map_err(|e| format!("--grant {fields:?}: {e}"))
}

/// Refuses a grant whose prefix covers an app that one of `rules` (each written whole) names.
pub(crate) fn check(grant: &str, rules: &[String]) -> Result<(), String> {
    let grant = AppGrant::decode(grant).map_err(|e| format!("--grant: {e}"))?;
    for text in rules {
        let Ok(rule) = Rule::decode(text) else {
            continue;
        };
        if let Requester::App(app) = rule.requester()
            && grant.covers(app.as_str())
        {
            return Err(format!(
                "--grant: its prefix {} covers the app {app} that a rule names, and a grant may \
                 not widen a rule: `{text}`",
                grant.prefix()
            ));
        }
    }
    Ok(())
}

/// The line a box prints at its start, the word shortcut in it.
pub(crate) fn line(grant: &str) -> String {
    match AppGrant::decode(grant) {
        Ok(g) => format!(
            "host app-grant app={} prefix={} count={} replicas={} image={} (a shortcut: decision \
             0077)",
            g.app(),
            g.prefix(),
            g.count(),
            g.replicas(),
            g.image()
        ),
        Err(e) => format!("host app-grant refused {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELDS: &str = "app=agent prefix=agent-made- count=3 replicas=2 image=script:1";

    #[test]
    fn a_grant_its_line_and_its_refusals() {
        let text = parse(FIELDS, None).unwrap();
        assert_eq!(text, format!("app-grant 1 {FIELDS}"));
        assert_eq!(
            line(&text),
            format!("host app-grant {FIELDS} (a shortcut: decision 0077)")
        );
        assert!(
            parse(FIELDS, Some(&text))
                .unwrap_err()
                .contains("a second was given")
        );
        for (bad, field) in [
            (
                "app=agent prefix=agent- count=3 replicas=2 image=script:1",
                "prefix: ",
            ),
            (
                "app=agent prefix=agent-made- count=0 replicas=2 image=script:1",
                "count: ",
            ),
            (
                "app=agent prefix=agent-made- count=3 replicas=17 image=script:1",
                "replicas: ",
            ),
            ("app=agent prefix=agent-made- count=3 replicas=2", "image: "),
            (
                "prefix=agent-made- app=agent count=3 replicas=2 image=x",
                "app: ",
            ),
        ] {
            let words = parse(bad, None).unwrap_err();
            assert!(words.contains(field), "{bad}: {words}");
        }
        let covered = "out-rule 2 from=app:agent-made-x to=https://provider.example/".to_owned();
        let agent = "out-rule 2 from=app:agent to=https://provider.example/".to_owned();
        assert_eq!(check(&text, std::slice::from_ref(&agent)), Ok(()));
        let words = check(&text, &[agent, covered]).unwrap_err();
        assert!(words.contains("covers the app agent-made-x"), "{words}");
    }
}
