//! What a write left behind that it could not take back, in a word both
//! surfaces can translate.
//!
//! The opposite of a [`crate::WriteRefusal`]: a refusal says nothing was
//! written, a leftover says something was and may still stand. It is shown
//! the same way, as the token at the start of the text a shell reads:
//!
//! ```text
//! created-may-stand: invited no-occurrence
//! ```
//!
//! A series that may stand is a fact of its error ([`crate::WriteError`]'s
//! `leftover`, [`crate::Error::created_may_stand`]); a save that stands in
//! part is still its text ([`crate::Error::partly_saved`]) until stage 2-2d.
//! Both are network errors, the one kind that says "this may
//! have landed" and keeps its message through the plugin boundary, the
//! desktop's command error and the phone's native module. Never as a refusing
//! error: a surface that reads a write as never landed undoes the rest of it —
//! a split deletes its new part —, and that is wrong where the new part stands.

use serde::{Deserialize, Serialize};

/// What a failed write may have left behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum WriteLeftover {
    /// A new series was written and could not be completed — its deleted
    /// occurrences could not all be deleted again, or the answer to its
    /// creation was lost — nor deleted again, so it may stand in the calendar
    /// beside the old one (decisions 203, 210). It carries a reason, its
    /// invitees and a wait, as [`crate::WriteRefusal::DeletionsNotKept`]
    /// does.
    CreatedMayStand,
    /// A save of several requests failed at a later request after an earlier
    /// one of it had landed (decision 277; any cause since Toni, 2026-12-16):
    /// part of the change stands, the save stopped there. It counts as
    /// landed — nothing is taken back or sent again —, and the surfaces say
    /// where it stopped and to check what got through; a busy provider adds
    /// "try the rest later". The detail is the step turned away, one word,
    /// then for any other cause than a busy provider its code and text
    /// (`assignees auth: token refused`, [`crate::Error::after_landed`]).
    /// The step decides: [`crate::STATUS_STEP`] when that was a task's status
    /// request (or one before it while the status was still due), which
    /// [`crate::Error::status_landed`] reads as a status that did not land;
    /// any other step means the status went out with the fields.
    PartlySaved,
}

impl WriteLeftover {
    /// Every leftover, once.
    pub const ALL: [Self; 2] = [Self::CreatedMayStand, Self::PartlySaved];

    /// The token that starts the message.
    pub const fn token(self) -> &'static str {
        match self {
            Self::CreatedMayStand => "created-may-stand",
            Self::PartlySaved => "partly-saved",
        }
    }

    /// The message: the token, and the detail behind a colon when there is
    /// one. Only the core writes it, for a save that stands in part until
    /// stage 2-2d and in its own tests.
    pub(crate) fn message(self, detail: &str) -> String {
        let detail = detail.trim();
        if detail.is_empty() {
            self.token().to_string()
        } else {
            format!("{}: {detail}", self.token())
        }
    }

    /// The leftover a message names, and its detail, read from the start of
    /// the message: how the core reads a save that stands in part until it is
    /// a fact (stage 2-2d).
    pub fn parse(message: &str) -> Option<(Self, &str)> {
        let message = message.trim();
        for leftover in [Self::CreatedMayStand, Self::PartlySaved] {
            let Some(rest) = message.strip_prefix(leftover.token()) else {
                continue;
            };
            return match rest.strip_prefix(':') {
                Some(detail) => Some((leftover, detail.trim())),
                None if rest.is_empty() => Some((leftover, "")),
                None => continue,
            };
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_the_serialized_name_and_comes_back() {
        assert_eq!(
            serde_json::to_value(WriteLeftover::CreatedMayStand).unwrap(),
            serde_json::json!(WriteLeftover::CreatedMayStand.token()),
        );
        let msg = WriteLeftover::CreatedMayStand.message("invited time");
        assert_eq!(msg, "created-may-stand: invited time");
        assert_eq!(
            WriteLeftover::parse(&msg),
            Some((WriteLeftover::CreatedMayStand, "invited time"))
        );
        assert_eq!(
            WriteLeftover::CreatedMayStand.message(""),
            "created-may-stand"
        );
        assert_eq!(
            WriteLeftover::parse("created-may-stand"),
            Some((WriteLeftover::CreatedMayStand, ""))
        );
    }

    #[test]
    fn a_save_partly_made_comes_back_from_its_message() {
        let msg = WriteLeftover::PartlySaved.message("members");
        assert_eq!(msg, "partly-saved: members");
        assert_eq!(
            WriteLeftover::parse(&msg),
            Some((WriteLeftover::PartlySaved, "members"))
        );
        assert_eq!(
            serde_json::to_value(WriteLeftover::PartlySaved).unwrap(),
            serde_json::json!("partly-saved")
        );
    }

    #[test]
    fn a_refusal_is_never_a_leftover() {
        assert_eq!(WriteLeftover::parse("deletions-not-kept: time"), None);
        assert_eq!(WriteLeftover::parse("created-may-stand-elsewhere: x"), None);
    }

    /// The rows both surfaces read the same messages by (`writeOutcome.json`;
    /// `src/state/eventWriteError.test.ts` reads it too): a save that stands
    /// in part, which carries no error object yet, reads by its text. The
    /// rows with one are read by their facts (`write_error.rs`).
    #[test]
    fn a_shared_row_partly_saved_reads_by_its_text() {
        let rows: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/writeOutcome.json"
        )))
        .unwrap();
        let partly: Vec<_> = rows["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["leftover"] == "partly-saved")
            .collect();
        assert!(!partly.is_empty(), "the fixture lost its partly-saved rows");
        for row in partly {
            let message = row["message"].as_str().unwrap();
            assert!(row["error"].is_null(), "{message}");
            assert!(
                matches!(
                    WriteLeftover::parse(message),
                    Some((WriteLeftover::PartlySaved, _))
                ),
                "{message}"
            );
            let err = crate::Error::Network(message.to_owned());
            assert!(err.is_partly_saved(), "{message}");
            assert!(!err.never_landed(), "{message}");
            assert_eq!(err.provider_wait(), None, "{message}");
        }
    }
}
