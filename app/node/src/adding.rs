//! An app put into the mesh from its file, and taken out of it: what `brambled ctl image` does (Bramble's decisions
//! 0070 and 0072), by the box this program runs. The file goes into the store by its hash, and a Deployment names it.
//!
//! Each is one request, signed here with the owner's key and carried by the box's visitor (`host visit`): the box gets a
//! signature that holds for that request alone, never the key, and its access core decides on it as on anybody's.

use std::time::Duration;

use bramble_owner::OwnerSecret;
use sha2::{Digest as _, Sha256};

use crate::keys::hex;
use crate::node::Node;

/// How long an answer is waited for beyond the time the bytes take: a store may have to copy them to other boxes first.
const ANSWER: Duration = Duration::from_secs(600);
/// How long the mesh is given to say that it has the app.
const KNOWN: Duration = Duration::from_secs(20);

/// A file's name as one for an app of the mesh, whose page a browser finds by it: small letters, digits and dashes. None
/// if nothing of it is left.
pub fn name_of(file: &str) -> Option<String> {
    let mut name = String::new();
    for letter in file.to_lowercase().chars() {
        match letter {
            'a'..='z' | '0'..='9' => name.push(letter),
            _ if name.is_empty() || name.ends_with('-') => {}
            _ => name.push('-'),
        }
    }
    name.truncate(40);
    let name = name.trim_end_matches('-');
    (!name.is_empty()).then(|| name.to_owned())
}

/// Two replicas of the image, told nothing, as the page's (decision 0108): an app has the bucket of its own name.
fn deployment(name: &str, image: &str) -> String {
    format!(
        r#"{{"apiVersion": "apps/v1", "kind": "Deployment", "metadata": {{"name": "{name}", "labels": {{"app": "{name}"}}}},
 "spec": {{"replicas": 2, "selector": {{"matchLabels": {{"app": "{name}"}}}},
  "template": {{"metadata": {{"labels": {{"app": "{name}"}}}},
   "spec": {{"containers": [{{"name": "app", "image": "{image}", "ports": [{{"containerPort": 8080}}]}}]}}}}}}}}"#
    )
}

/// Has the mesh run the app in `file` by this name, in the place of one it has.
pub(crate) fn adds(
    node: &Node,
    key: &OwnerSecret,
    name: &str,
    file: Vec<u8>,
) -> Result<(), String> {
    let hash: [u8; 32] = Sha256::digest(&file).into();
    let (hash_text, long) = (hex(&hash), file.len());
    let image = format!("sha256:{hash_text}");
    let line = format!("{image} bytes={long}");
    let to = Request {
        verb: "image",
        method: "PUT",
        target: &format!("/_images/{hash_text}"),
        hash,
    };
    to.asks(node, key, &line, file)?;
    let text = deployment(name, &image);
    let hash: [u8; 32] = Sha256::digest(&text).into();
    let target = format!("/_apps/{name}");
    let line = format!("{target} bytes={} sha256={} framed", text.len(), hex(&hash));
    let to = Request {
        verb: "put",
        method: "PUT",
        target: &target,
        hash,
    };
    to.asks(
        node,
        key,
        &line,
        format!("{}\n{text}", text.len()).into_bytes(),
    )?;
    // It is said to be on its way until it is among the mesh's.
    let there = || {
        let shown = node.shown();
        let mut apps = shown.overview.iter().flat_map(|mesh| &mesh.apps);
        apps.any(|app| app.name == name).then_some(())
    };
    crate::node::within(KNOWN, there);
    Ok(())
}

/// Takes the app of this name out of the mesh. What it kept stays, for one of its name.
pub(crate) fn removes(node: &Node, key: &OwnerSecret, name: &str) -> Result<(), String> {
    let target = format!("/_apps/{name}");
    let to = Request {
        verb: "delete",
        method: "DELETE",
        target: &target,
        hash: Sha256::digest([]).into(),
    };
    to.asks(node, key, &target, Vec::new())
}

/// A request to the box's store interface.
struct Request<'a> {
    /// What the visitor calls it.
    verb: &'static str,
    method: &'static str,
    target: &'a str,
    /// The SHA-256 of its body.
    hash: [u8; 32],
}

impl Request<'_> {
    /// Has the box's visitor make it, `then` the bytes that follow its line, and waits for the answer.
    fn asks(
        &self,
        node: &Node,
        key: &OwnerSecret,
        says: &str,
        then: Vec<u8>,
    ) -> Result<(), String> {
        let now = node.takes_signed()?;
        let (at, hash) = (crate::node::STORE, &self.hash);
        let signed =
            bramble_sigv4::sign_hash_as_owner(key, self.method, self.target, at, hash, now)
                .map_err(|e| format!("the request was not signed: {e:?}"))?;
        let time = ANSWER + Duration::from_secs(then.len() as u64 >> 20);
        let line = format!(
            "{says} date={} auth={} timeout={}",
            signed.date,
            text(&signed.authorization),
            time.as_millis()
        );
        let answer = node.visits(self.verb, &line, then, time + Duration::from_secs(5))?;
        let field = |name: &str| {
            let mut words = answer.split(' ');
            words.find_map(|word| word.strip_prefix(name)?.strip_prefix('='))
        };
        match (field("status"), field("failed"), field("code")) {
            (Some(status), None, _) if status.starts_with('2') => Ok(()),
            (_, Some(why), _) => Err(format!("the box did not take it: {why}")),
            (_, _, Some(code)) => Err(format!("the box refused it: {code}")),
            (Some(status), ..) => Err(format!("the box refused it: {status}")),
            _ => Err(format!("the box did not take it: {answer}")),
        }
    }
}

/// `value` as the node's lines have it: printable bytes as they are, others as `%XX`.
fn text(value: &str) -> String {
    let byte = |b: u8| match b {
        b'%' | b'"' | b'\\' | b'@' => format!("%{b:02X}"),
        b if b.is_ascii_graphic() => char::from(b).to_string(),
        b => format!("%{b:02X}"),
    };
    value.bytes().map(byte).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_name_becomes_an_address() {
        let name = |file| name_of(file);
        assert_eq!(name("Noticeboard").as_deref(), Some("noticeboard"));
        assert_eq!(name("My Notes (2)").as_deref(), Some("my-notes-2"));
        assert_eq!(name("--Été--").as_deref(), Some("t"));
        assert_eq!(name("...").as_deref(), None);
        let long = name(&"ab-".repeat(20)).unwrap();
        assert!(long.len() <= 40 && !long.ends_with('-'), "{long}");
    }

    #[test]
    fn a_value_is_one_word() {
        assert_eq!(text("A b=\"c\"@d%"), "A%20b=%22c%22%40d%25");
    }
}
