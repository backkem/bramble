//! The node's two text channels (`PLAN.md`, D14): commands arrive as lines on stdin, events
//! leave as lines on stdout. A command line goes to the consumer that answers its first word.

use bramble_access::hook::{Admission, Invite, Records};
use bramble_keys::NodeId;

/// The longest command line the node reads: room for `app-apply` with a Deployment of the
/// shared map's 16 KiB, every byte written as `%XX`. A longer line is refused whole.
pub const MAX_LINE: usize = 64 * 1024;

/// A command from the owner, as typed, for the box's membership (decision 0081, section 6). Its
/// texts are the access core's: an invite, an admission and records.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    /// `invite`: issue an invite to this node's mesh.
    Invite,
    /// `join <invite as text>`: join the invite's mesh.
    Join(Invite),
    /// `enter <admission as text>`: hold the admission's records, and be a member of its mesh if
    /// they count this node one: the admission the owner's tool made for it (decision 0081).
    Enter(Admission),
    /// `id`: this node's id, and its mesh if it is in one. What the owner's tool needs to make
    /// the node's admission off the box (`brambled ctl <dir> enter <file>`, decision 0064).
    Id,
    /// `leave`: say to every linked member that this node is about to stop, and go quiet
    /// (decision 0063).
    Leave,
    /// `leave for-good`: take this node's own membership back, a record it makes and gossips; it
    /// is never a member of the mesh again.
    LeaveForGood,
    /// `remove <node id>`: take back the records that bind that node's key, a record this node
    /// makes; the core admits it only from one who may.
    Remove(NodeId),
    /// `records <records as text>`: records the owner's tool made off the box (its taking back of
    /// a box, say), each inserted and gossiped as a record made on the box.
    Records(Records),
    /// `membership <node id>`: the records that bind that node's key, and the set's heads: what
    /// the owner's tool signs a taking back on.
    Membership(NodeId),
    /// `old-members`: what the box read of its membership of version 2, for the owner's tool
    /// that crosses it (decision 0081, section 4): the old mesh, its owner key, the mesh it
    /// crosses to and the members the old grant set counted.
    OldMembers,
}

/// The words a box answers to an owner secret typed to it, which it never takes (decision
/// 0064): the line is not repeated, and says where the secret belongs.
pub const NEVER_TYPED: &str = "an owner secret is never typed to a box; `brambled ctl <dir> enter <file>` makes the box's admission from it off the box";

/// Whether `word` is, or begins, an owner secret text, plain or locked.
pub fn is_owner_secret(word: &str) -> bool {
    word.starts_with("BRAMBLE-OWNER-SECRET")
}

impl Command {
    /// The command's word.
    pub fn word(&self) -> &'static str {
        match self {
            Command::Invite => "invite",
            Command::Join(_) => "join",
            Command::Enter(_) => "enter",
            Command::Id => "id",
            Command::Leave | Command::LeaveForGood => "leave",
            Command::Remove(_) => "remove",
            Command::Records(_) => "records",
            Command::Membership(_) => "membership",
            Command::OldMembers => "old-members",
        }
    }

    /// Reads one line (without its newline). Fails, saying why, for anything but a gossip
    /// command.
    pub fn parse(line: &str) -> Result<Command, String> {
        Command::parse_words(&words(line)?)
    }

    /// Reads a line already split into words ([`words`]). A text the core does not read is
    /// refused in its words.
    pub fn parse_words(words: &[&str]) -> Result<Command, String> {
        if words.iter().any(|w| is_owner_secret(w)) {
            return Err(NEVER_TYPED.to_owned());
        }
        match words {
            ["invite"] => Ok(Command::Invite),
            ["join", text] => Invite::from_text(text)
                .map(Command::Join)
                .map_err(|e| format!("join: the invite is {e}")),
            ["join"] => Err("join: expected `join <invite>`".to_owned()),
            ["id"] => Ok(Command::Id),
            ["enter", text] => Admission::from_text(text)
                .map(Command::Enter)
                .map_err(|e| format!("enter: the admission is {e}")),
            ["enter"] => Err("enter: expected `enter <admission>`".to_owned()),
            ["leave"] => Ok(Command::Leave),
            ["leave", "for-good"] => Ok(Command::LeaveForGood),
            ["remove", node] => node_id(node)
                .map(Command::Remove)
                .ok_or_else(|| "remove: expected `remove <node id>`, 64 hex digits".to_owned()),
            ["records", text] => Records::from_text(text)
                .map(Command::Records)
                .map_err(|e| format!("records: the text is {e}")),
            ["membership", node] => node_id(node).map(Command::Membership).ok_or_else(|| {
                "membership: expected `membership <node id>`, 64 hex digits".to_owned()
            }),
            ["old-members"] => Ok(Command::OldMembers),
            [] => Err("empty line".to_owned()),
            _ => Err(
                "expected `invite`, `join <invite>`, `enter <admission>`, `id`, `leave`, \
                 `leave for-good`, `remove <node id>`, `records <text>`, `membership <node id>` \
                 or `old-members`"
                    .to_owned(),
            ),
        }
    }
}

/// A node id written as 64 lowercase hex digits, as lines print it.
fn node_id(text: &str) -> Option<NodeId> {
    if text.len() != 64 {
        return None;
    }
    let mut bytes = [0u8; 32];
    for (i, b) in bytes.iter_mut().enumerate() {
        let pair = text.get(2 * i..2 * i + 2)?;
        if pair.bytes().any(|c| c.is_ascii_uppercase()) {
            return None;
        }
        *b = u8::from_str_radix(pair, 16).ok()?;
    }
    NodeId::from_bytes(bytes).ok()
}

/// A command line's words: separated by spaces, spaces at either end ignored. Fails for a line
/// longer than [`MAX_LINE`] bytes, or one with no word.
pub fn words(line: &str) -> Result<Vec<&str>, String> {
    if line.len() > MAX_LINE {
        return Err(format!("longer than {MAX_LINE} bytes"));
    }
    let words: Vec<&str> = line.split(' ').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Err("empty line".to_owned());
    }
    Ok(words)
}

/// One event as a line for stdout: `<kind> <key>=<value> ...` and a newline.
///
/// Every byte of a value outside printable ASCII, and every backslash, is written as `\xNN`,
/// so a value never contains a space, a newline or a control character, and the line splits
/// on spaces. `kind` and the keys are our own words and are written as they are.
pub fn event_line(kind: &str, fields: &[(&str, String)]) -> String {
    let mut line = String::from(kind);
    for (key, value) in fields {
        line.push(' ');
        line.push_str(key);
        line.push('=');
        for b in value.bytes() {
            if b.is_ascii_graphic() && b != b'\\' {
                line.push(char::from(b));
            } else {
                line.push_str(&format!("\\x{b:02x}"));
            }
        }
    }
    line.push('\n');
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use bramble_access::hook::{Issuer, Sign};
    use bramble_keys::SecretKey;
    use proptest::prelude::*;

    struct Key(SecretKey);

    impl Sign for Key {
        fn public(&self) -> [u8; 32] {
            *self.0.node_id().as_bytes()
        }
        fn sign(&self, tbs: &[u8]) -> [u8; 64] {
            self.0.sign_record(tbs)
        }
    }

    #[test]
    fn commands() {
        // The owner's tool's texts: an admission of node 1, records of a taking back by it.
        let owner = Key(SecretKey::from_bytes(&[0x0e; 32]));
        let node = SecretKey::from_bytes(&[1; 32]);
        let (mesh, seed) = bramble_access::hook::seed(&owner, [7; 32]);
        let grant = Issuer::owner(mesh, &owner).membership(
            *node.node_id().as_bytes(),
            None,
            &[bramble_access::hook::record_id(mesh, &seed).unwrap()],
        );
        let admission = Admission::new(vec![seed, grant.clone()]).unwrap();
        let text = admission.text();
        assert_eq!(Command::parse("  invite "), Ok(Command::Invite));
        assert_eq!(Command::parse("leave"), Ok(Command::Leave));
        assert_eq!(Command::parse("leave for-good"), Ok(Command::LeaveForGood));
        assert_eq!(
            Command::parse(&format!("enter {text}")),
            Ok(Command::Enter(admission))
        );
        let id = node.node_id();
        assert_eq!(
            Command::parse(&format!("remove {id}")),
            Ok(Command::Remove(id))
        );
        assert_eq!(
            Command::parse(&format!("membership {id}")),
            Ok(Command::Membership(id))
        );
        let gid = bramble_access::hook::record_id(mesh, &grant).unwrap();
        let back = Issuer::owner(mesh, &owner).taking_back(&[gid], &[gid]);
        let records = Records::new(mesh, vec![back]).unwrap();
        assert_eq!(
            Command::parse(&format!("records {}", records.text())),
            Ok(Command::Records(records))
        );
        let upper = id.to_string().to_uppercase();
        for bad in [
            "",
            "claim",
            "Invite",
            "invite now",
            "leave now",
            "leave for-good now",
            "join",
            "join BRAMBLE-INVITE:AAAA",
            "enter",
            "enter BRAMBLE-ADMISSION:AAAA",
            &format!("enter {text} {text}"),
            "remove x",
            &format!("remove {upper}"),
            "records BRAMBLE-RECORDS:AAAA",
            &"x".repeat(MAX_LINE + 1),
        ] {
            assert!(Command::parse(bad).is_err(), "{bad:?}");
        }
        assert_eq!(Command::parse("id"), Ok(Command::Id));
    }

    /// An owner secret typed to a box is refused, and the refusal does not repeat it, however
    /// the line is made (decision 0064).
    #[test]
    fn an_owner_secret_is_refused_without_an_echo() {
        let secret = bramble_owner::encode(&bramble_keys::OwnerSecret::from_bytes(&[0x42; 32]));
        let body = &secret[bramble_owner::PREFIX.len()..];
        for line in [
            format!("enter {secret}"),
            format!("enter {secret} again"),
            format!("join {secret}"),
            format!("records {secret}"),
            format!("enter BRAMBLE-OWNER-SECRET-LOCKED:{body}"),
        ] {
            let reason = Command::parse(&line).unwrap_err();
            assert!(reason.contains("never typed to a box"), "{reason}");
            assert!(!reason.contains(&body[..8]), "{reason}");
        }
    }

    #[test]
    fn an_event_line() {
        let line = event_line(
            "health",
            &[("node", "ab".to_owned()), ("text", "a b\\c\n".to_owned())],
        );
        assert_eq!(line, "health node=ab text=a\\x20b\\x5cc\\x0a\n");
    }

    proptest! {
        #[test]
        fn every_line_has_one_word_per_field(
            values in proptest::collection::vec(any::<String>(), 0..4),
        ) {
            let fields: Vec<(&str, String)> = values.iter().map(|v| ("k", v.clone())).collect();
            let line = event_line("kind", &fields);
            let body = line.strip_suffix('\n').unwrap();
            prop_assert!(!body.contains('\n'));
            prop_assert_eq!(body.split(' ').count(), 1 + values.len());
        }

        #[test]
        fn parsing_never_panics(line in "\\PC{0,64}") {
            let _ = Command::parse(&line);
        }
    }
}
