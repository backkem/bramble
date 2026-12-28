//! Made apps (decision 0077, a shortcut): an app, or the box's workbench (decision 0104), that
//! applies apps of its own under the box's app grant. What its Deployment may say, checked against
//! the grant and this box's view of the map, each bound refused in its own words; and the text the node writes for it, with the mark
//! [`MADE_BY`] and the grant's image.
//!
//! The checks run in the record's order, at the apply, after `bramble-apps` took the Deployment
//! (its subset already refuses every other field, and takes one container):
//!
//! 1. the name is under the grant's prefix;
//! 2. it does not nest in a made app's name, nor one in it (an app's key reaches `<name>-…`);
//! 3. a Deployment of that name, if there is one, carries the maker's mark;
//! 4. the maker's made apps, with this one, are at most the grant's count;
//! 5. replicas, 1 to the grant's;
//! 6. the image, `granted` or the grant's own; any by its hash, if the grant says so (decision 0104);
//! 7. one TCP port, and the container named as the app, with no arguments;
//! 8. the environment, from a closed list of the runner's settings, each held to its value;
//! 9. no annotation;
//! 10. labels and selector exactly `app: <name>`.

use std::collections::{BTreeMap, BTreeSet};

use bramble_access::AppGrant;
use bramble_apps::{DESIRED_PREFIX, Deployment, MADE_BY, Protocol};

/// The image a made app's Deployment may name in place of the grant's: the node writes the
/// grant's own.
pub(crate) const GRANTED: &str = "granted";

/// The runner's settings' prefix.
const RUNNER: &str = "app.bramble-app-script.";

/// The runner's settings a made app may set: everything else is refused by name.
const SETTINGS: [&str; 8] = [
    "listen",
    "place",
    "pointer",
    "data",
    "pointer-every-ms",
    "first-wait-ms",
    "first-spread-ms",
    "settle-ms",
];

/// Why a made app's request was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// `bramble-apps` refused the Deployment, in its words: `400`, as for any apply.
    Invalid(String),
    /// A bound of the grant, in its words: `403`, and the line `app-grant refused`.
    Bound(String),
}

/// The app names desired state holds, each with its maker if a made app.
pub(crate) fn desired_apps(
    desired: &BTreeMap<Vec<u8>, Vec<u8>>,
) -> BTreeMap<String, Option<String>> {
    desired
        .iter()
        .filter_map(|(key, text)| {
            let name = std::str::from_utf8(key.strip_prefix(DESIRED_PREFIX)?).ok()?;
            let made_by = mark(text);
            Some((name.to_owned(), made_by))
        })
        .collect()
}

/// The maker that the Deployment `text` is marked with, if it is a made app's.
pub(crate) fn mark(text: &[u8]) -> Option<String> {
    Deployment::parse(text)
        .ok()
        .and_then(|d| d.made_by().map(str::to_owned))
}

/// The maker of app `name` in desired state: `None` if absent, `Some(None)` if the app is there
/// and no app made it.
pub(crate) fn maker(desired: &BTreeMap<Vec<u8>, Vec<u8>>, name: &str) -> Option<Option<String>> {
    let text = desired.get(&bramble_apps::desired_key(name))?;
    Some(mark(text))
}

/// A made app's delete or status, by the grant's app: refused if desired state holds `name` and
/// the grant's app did not make it. A name it does not hold goes on, to be answered `404`.
pub(crate) fn change(
    grant: &AppGrant,
    desired: &BTreeMap<Vec<u8>, Vec<u8>>,
    name: &str,
) -> Result<(), String> {
    match maker(desired, name) {
        Some(by) if by.as_deref() != Some(grant.app()) => Err(not_made(grant, name)),
        _ => Ok(()),
    }
}

fn not_made(grant: &AppGrant, name: &str) -> String {
    format!("{name} is not one {} made", grant.app())
}

/// A made app's apply of `text` as app `name`, by the grant's app: the Deployment's text the node
/// writes, and how many apps the grant's app has made with it. `name` is the path's, which the
/// caller has held to the Deployment's own.
pub(crate) fn apply(
    grant: &AppGrant,
    desired: &BTreeMap<Vec<u8>, Vec<u8>>,
    name: &str,
    text: &[u8],
) -> Result<(Vec<u8>, usize), Refused> {
    let d = Deployment::parse(text).map_err(|e| Refused::Invalid(e.to_string()))?;
    let bound = |words: String| Err(Refused::Bound(words));
    let app = grant.app();
    if !grant.covers(name) {
        return bound(format!("a made app's name starts with {}", grant.prefix()));
    }
    let apps = desired_apps(desired);
    for other in apps.keys().filter(|o| *o != name && grant.covers(o)) {
        if name.starts_with(&format!("{other}-")) {
            return bound(format!("{name} nests in {other}, a made app's name"));
        }
        if other.starts_with(&format!("{name}-")) {
            return bound(format!("{other}, a made app's name, nests in {name}"));
        }
    }
    let existing = apps.get(name);
    if existing.is_some_and(|by| by.as_deref() != Some(app)) {
        return bound(not_made(grant, name));
    }
    let made: BTreeSet<&String> = apps
        .iter()
        .filter(|(_, by)| by.as_deref() == Some(app))
        .map(|(n, _)| n)
        .collect();
    let count = made.len() + usize::from(existing.is_none());
    if count > usize::from(grant.count()) {
        return bound(format!(
            "{app} has made {} apps, its grant's count",
            grant.count()
        ));
    }
    if d.replicas() == 0 {
        return bound("a made app runs at least one replica".to_owned());
    }
    if d.replicas() > grant.replicas() {
        return bound(format!(
            "a made app runs at most {} replicas",
            grant.replicas()
        ));
    }
    let t = d.template();
    let image = if t.image() == GRANTED {
        grant.image()
    } else {
        t.image()
    };
    if !grant.takes(image) {
        return bound(format!("a made app runs {}", grant.image_words()));
    }
    let port = match t.ports() {
        [p] if p.protocol == Protocol::Tcp && p.name.as_deref().is_none_or(|n| n == "http") => p,
        _ => return bound("a made app listens on one TCP port".to_owned()),
    };
    if t.container() != name || !t.args().is_empty() {
        return bound(format!(
            "a made app's container is named {name} and takes no args"
        ));
    }
    for (key, value) in t.env() {
        let Some(setting) = key.strip_prefix(RUNNER).filter(|s| SETTINGS.contains(s)) else {
            return bound(format!("a made app may not set {key}"));
        };
        if let Err(what) = setting_value(setting, value, name, port.number) {
            return bound(format!("a made app's {setting} is {what}"));
        }
    }
    let l = d.labels();
    if !l.annotations.is_empty() {
        return bound("a made app carries no annotation".to_owned());
    }
    let only: BTreeMap<String, String> = [("app".to_owned(), name.to_owned())].into();
    if l.selector != only || l.template != only || !(l.labels.is_empty() || l.labels == only) {
        return bound(format!(
            "a made app's labels and selector are app: {name}, and nothing else"
        ));
    }
    let written = text_of(name, app, d.replicas(), image, t.env(), port);
    // What the node writes is a Deployment `bramble-apps` takes, with the mark.
    match Deployment::parse(written.as_bytes()) {
        Ok(w) if w.made_by() == Some(app) => Ok((written.into_bytes(), count)),
        Ok(_) => Err(Refused::Invalid("the mark was not written".to_owned())),
        Err(e) => Err(Refused::Invalid(e.to_string())),
    }
}

/// Whether `value` is what a made app named `name`, listening on `port`, may give `setting`:
/// the words for what it must be, if not.
fn setting_value(setting: &str, value: &str, name: &str, port: u16) -> Result<(), String> {
    let ok = match setting {
        "listen" => value == format!("[::]:{port}"),
        "place" => value
            .strip_prefix(&format!("apps/{name}-"))
            .and_then(|r| r.strip_suffix('/'))
            .is_some_and(|id| {
                id.len() == 12
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            }),
        "pointer" => value == format!("apps/{name}.pointer"),
        "data" => value == name,
        _ => !value.is_empty() && value.len() <= 10 && value.bytes().all(|c| c.is_ascii_digit()),
    };
    if ok {
        return Ok(());
    }
    Err(match setting {
        "listen" => format!("[::]:{port}, its one port"),
        "place" => format!("apps/{name}-<12 hex>/, its own place"),
        "pointer" => format!("apps/{name}.pointer, its own pointer"),
        "data" => format!("{name}, its own bucket"),
        _ => "a number of milliseconds".to_owned(),
    })
}

/// The Deployment's text the node writes for a made app: every field of its closed shape, the
/// mark naming its maker, and the grant's image.
fn text_of(
    name: &str,
    maker: &str,
    replicas: u16,
    image: &str,
    env: &[(String, String)],
    port: &bramble_apps::Port,
) -> String {
    let n = json(name);
    let env: Vec<String> = env
        .iter()
        .map(|(k, v)| format!(r#"{{"name":{},"value":{}}}"#, json(k), json(v)))
        .collect();
    let port_name = port
        .name
        .as_deref()
        .map(|p| format!(r#","name":{}"#, json(p)))
        .unwrap_or_default();
    format!(
        r#"{{"apiVersion":"apps/v1","kind":"Deployment","metadata":{{"name":{n},"labels":{{"app":{n}}},"annotations":{{{}:{}}}}},"spec":{{"replicas":{replicas},"selector":{{"matchLabels":{{"app":{n}}}}},"template":{{"metadata":{{"labels":{{"app":{n}}}}},"spec":{{"containers":[{{"name":{n},"image":{},"env":[{}],"ports":[{{"containerPort":{}{port_name}}}]}}]}}}}}}}}"#,
        json(MADE_BY),
        json(maker),
        json(image),
        env.join(","),
        port.number,
    )
}

/// A JSON string.
fn json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests;
