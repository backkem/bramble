//! The node's two text channels (`PLAN.md`, D14): commands arrive as lines on stdin, events
//! leave as lines on stdout. A command line goes to the consumer that answers its first word.

use bramble_membership::{GrantSet, Invite};

use crate::{admission_text, invite_text};

/// The longest command line the node reads: room for `app-apply` with a Deployment of the
/// shared map's 16 KiB, every byte written as `%XX`. A longer line is refused whole.
pub const MAX_LINE: usize = 64 * 1024;

/// A command from the owner, as typed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    /// `claim`: found a new mesh with this node as its first member.
    Claim,
    /// `invite`: issue an invite to this node's mesh.
    Invite,
    /// `join <invite as text>`: join the invite's mesh.
    Join(Invite),
    /// `enter <admission as text>`: become a member of the mesh of grants that count this node
    /// one, typically an admission the owner's device made for it (decision 0059).
    Enter(GrantSet),
    /// `id`: this node's id, and its mesh if it is in one. What the owner's tool needs to make
    /// the node's admission off the box (`brambled ctl <dir> enter <file>`, decision 0064).
    Id,
    /// `leave`: say to every linked member that this node is about to stop, and go quiet
    /// (decision 0063).
    Leave,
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
            Command::Claim => "claim",
            Command::Invite => "invite",
            Command::Join(_) => "join",
            Command::Enter(_) => "enter",
            Command::Id => "id",
            Command::Leave => "leave",
        }
    }

    /// Reads one line (without its newline). Fails, saying why, for anything but a gossip
    /// command.
    pub fn parse(line: &str) -> Result<Command, String> {
        Command::parse_words(&words(line)?)
    }

    /// Reads a line already split into words ([`words`]).
    pub fn parse_words(words: &[&str]) -> Result<Command, String> {
        if words.iter().any(|w| is_owner_secret(w)) {
            return Err(NEVER_TYPED.to_owned());
        }
        match words {
            ["claim"] => Ok(Command::Claim),
            ["invite"] => Ok(Command::Invite),
            ["join", text] => invite_text::decode(text)
                .map(Command::Join)
                .map_err(|e| format!("join: the invite {e}")),
            ["join"] => Err("join: expected `join <invite>`".to_owned()),
            ["id"] => Ok(Command::Id),
            ["enter", text] => admission_text::decode(text)
                .map(Command::Enter)
                .map_err(|e| format!("enter: the admission {e}")),
            ["enter"] => Err("enter: expected `enter <admission>`".to_owned()),
            ["leave"] => Ok(Command::Leave),
            [] => Err("empty line".to_owned()),
            _ => Err(
                "expected `claim`, `invite`, `join <invite>`, `enter <admission>`, `id` or `leave`"
                    .to_owned(),
            ),
        }
    }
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
    use bramble_membership::{GrantSet, SecretKey};
    use proptest::prelude::*;

    #[test]
    fn commands() {
        let key = SecretKey::from_bytes(&[1; 32]);
        let invite = GrantSet::claim(&key, [7; 32])
            .invite(&key, [9; 16])
            .unwrap();
        let text = invite_text::encode(&invite);
        assert_eq!(Command::parse("claim"), Ok(Command::Claim));
        assert_eq!(Command::parse("  invite "), Ok(Command::Invite));
        assert_eq!(Command::parse("leave"), Ok(Command::Leave));
        assert_eq!(
            Command::parse(&format!("join {text}")),
            Ok(Command::Join(invite))
        );
        let owner = bramble_membership::OwnerSecret::from_bytes(&[0x0e; 32]);
        let admission = GrantSet::admission(&owner, [7; 32], key.node_id()).unwrap();
        let text = admission_text::encode(&admission);
        assert_eq!(
            Command::parse(&format!("enter {text}")),
            Ok(Command::Enter(admission))
        );
        for bad in [
            "",
            "Claim",
            "claim now",
            "leave now",
            "join",
            "join BRAMBLE-INVITE:AAAA",
            "enter",
            "enter BRAMBLE-ADMISSION:AAAA",
            &format!("enter {text} {text}"),
            "remove x",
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
        let secret =
            bramble_owner::encode(&bramble_membership::OwnerSecret::from_bytes(&[0x42; 32]));
        let body = &secret[bramble_owner::PREFIX.len()..];
        for line in [
            format!("enter {secret}"),
            format!("enter {secret} again"),
            format!("join {secret}"),
            format!("claim {secret}"),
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
