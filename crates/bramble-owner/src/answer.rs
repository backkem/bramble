//! The owner's answer to a phone that joined by a code (decision 0090): what the keeper's meeting
//! device handed on, taken only as the code says. Every host of a phone takes it here, so the
//! order of the asking is written once: the admission and the meeting line decoded, the relay the
//! code's, then the access core asked whether the admission is of the owner the code's tag names
//! (`Admission::of_tagged_owner`). The decision is the core's; this only asks it, and says what
//! the host may then write: the admission to enter, and the signaller root once it entered.
//!
//! ```text
//!  <admission text> meet <root text> relay=<URL>
//! ```

use alloc::string::String;
use core::fmt;

use bramble_access::hook::Admission;

use crate::JoinCode;
use crate::meet::{MEET_WORD, MeetLineError, decode_meet_line};
use crate::root::encode_root;

/// The owner's answer, taken: what the host types and writes. The root is wiped when it drops,
/// and never in its `Debug`.
pub struct JoinAnswer {
    admission: Admission,
    root: String,
    relay: String,
}

impl JoinAnswer {
    /// The admission's text, for the box to enter with (`enter <text>`).
    pub fn admission_text(&self) -> String {
        self.admission.text()
    }

    /// The signaller root's text (`BRAMBLE-ROOT:`), for the host to write only once the box
    /// entered. A secret: never in a line.
    pub fn root_text(&self) -> &str {
        &self.root
    }

    /// The relay the room was at, the code's own.
    pub fn relay(&self) -> &str {
        &self.relay
    }
}

impl Drop for JoinAnswer {
    fn drop(&mut self) {
        let mut bytes = core::mem::take(&mut self.root).into_bytes();
        bytes.fill(0);
        core::hint::black_box(&bytes);
    }
}

impl fmt::Debug for JoinAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The root is the meeting's secret: never in a line.
        f.debug_struct("JoinAnswer")
            .field("relay", &self.relay)
            .finish_non_exhaustive()
    }
}

/// Why an answer was refused. Nothing of a refused answer is kept; the words never repeat it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum JoinAnswerError {
    /// It is not an admission and a meeting line.
    Shape,
    /// Its admission does not decode: the core's words.
    Admission(String),
    /// Its meeting line does not decode.
    MeetLine(MeetLineError),
    /// Its relay is not the code's.
    OtherRelay,
    /// Its admission is of another owner than the code's tag names.
    OtherOwner,
}

impl fmt::Display for JoinAnswerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JoinAnswerError::Shape => {
                f.write_str("the answer is not an admission and a meeting line")?
            }
            JoinAnswerError::Admission(e) => write!(f, "the answer's admission is {e}")?,
            JoinAnswerError::MeetLine(e) => write!(f, "the answer's meeting line: {e}")?,
            JoinAnswerError::OtherRelay => f.write_str("the answer's relay is not the code's")?,
            JoinAnswerError::OtherOwner => {
                f.write_str("the answer admits this box into a mesh of another owner")?
            }
        }
        f.write_str(": refused, nothing kept")
    }
}

/// Takes the owner's answer `rest` (the room's `admitted` line, after its first word) to a box
/// that called with `code`.
pub fn take_join_answer(code: &JoinCode, rest: &str) -> Result<JoinAnswer, JoinAnswerError> {
    let (admission, meet) = rest.split_once(" meet ").ok_or(JoinAnswerError::Shape)?;
    let admission = Admission::from_text(admission)
        .map_err(|e| JoinAnswerError::Admission(alloc::format!("{e}")))?;
    let mut line = String::with_capacity(MEET_WORD.len() + 1 + meet.len());
    line.push_str(MEET_WORD);
    line.push(' ');
    line.push_str(meet);
    let taken = decode_meet_line(&line).map(|(root, relay)| (root, String::from(relay)));
    let mut bytes = core::mem::take(&mut line).into_bytes();
    bytes.fill(0);
    core::hint::black_box(&bytes);
    let (mut root, relay) = taken.map_err(JoinAnswerError::MeetLine)?;
    let root_text = encode_root(&root);
    root.fill(0);
    core::hint::black_box(&root);
    let answer = JoinAnswer {
        admission,
        root: root_text,
        relay,
    };
    if answer.relay != code.relay {
        return Err(JoinAnswerError::OtherRelay);
    }
    if !answer.admission.of_tagged_owner(&code.secret, &code.tag) {
        return Err(JoinAnswerError::OtherOwner);
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        OwnerSecret, admission_text, decode_join_code, encode_join_code, encode_meet_line,
    };
    use alloc::format;

    const RELAY: &str = "https://relay.example";

    /// The code of a room with `secret`, for the owner of `owner`.
    fn code(secret: [u8; 32], owner: &OwnerSecret) -> JoinCode {
        let text = encode_join_code(&secret, owner.owner_key().as_bytes(), RELAY).unwrap();
        decode_join_code(&text).unwrap()
    }

    /// What the keeper of `owner` hands on for the node `node`, at `relay`.
    fn answer(owner: &OwnerSecret, node: [u8; 32], relay: &str) -> String {
        let admission = admission_text(owner, node).unwrap();
        let meet = encode_meet_line(&[9; 32], relay).unwrap();
        format!("{admission} {meet}")
    }

    #[test]
    fn the_owners_answer_is_taken() {
        let owner = OwnerSecret::from_bytes(&[4; 32]);
        let node = OwnerSecret::from_bytes(&[5; 32]).owner_key();
        let taken = take_join_answer(
            &code([7; 32], &owner),
            &answer(&owner, *node.as_bytes(), RELAY),
        )
        .unwrap();
        assert_eq!(
            taken.admission_text(),
            admission_text(&owner, *node.as_bytes()).unwrap()
        );
        assert_eq!(taken.root_text(), encode_root(&[9; 32]));
        assert_eq!(taken.relay(), RELAY);
        assert!(!format!("{taken:?}").contains(taken.root_text()));
    }

    #[test]
    fn every_other_answer_is_refused_in_words() {
        let owner = OwnerSecret::from_bytes(&[4; 32]);
        let other = OwnerSecret::from_bytes(&[6; 32]);
        let node = *OwnerSecret::from_bytes(&[5; 32]).owner_key().as_bytes();
        let code = code([7; 32], &owner);
        let good = answer(&owner, node, RELAY);
        let (admission, _) = good.split_once(" meet ").unwrap();
        let cases = [
            (answer(&other, node, RELAY), JoinAnswerError::OtherOwner),
            (
                answer(&owner, node, "https://other.example"),
                JoinAnswerError::OtherRelay,
            ),
            (String::from(admission), JoinAnswerError::Shape),
            (
                format!("{admission} meet BRAMBLE-ROOT:X relay={RELAY}"),
                JoinAnswerError::MeetLine(
                    decode_meet_line(&format!("meet BRAMBLE-ROOT:X relay={RELAY}")).unwrap_err(),
                ),
            ),
        ];
        for (text, want) in cases {
            let got = take_join_answer(&code, &text).unwrap_err();
            assert_eq!(got, want, "{text}");
            assert!(format!("{got}").ends_with(": refused, nothing kept"));
        }
        let damaged = good.replacen("BRAMBLE-ADMISSION:", "BRAMBLE-ADMISSION:A", 1);
        assert!(matches!(
            take_join_answer(&code, &damaged),
            Err(JoinAnswerError::Admission(_))
        ));
        // Another owner's admission at another relay: the relay is said first.
        assert_eq!(
            take_join_answer(&code, &answer(&other, node, "https://other.example")).unwrap_err(),
            JoinAnswerError::OtherRelay
        );
    }
}
