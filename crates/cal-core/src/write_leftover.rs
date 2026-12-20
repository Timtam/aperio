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
//! Each is a fact of its error ([`crate::WriteError`]'s `leftover`): a series
//! that may stand ([`crate::Error::created_may_stand`]), and a save that
//! stands in part ([`crate::Error::after_landed`]) with the step that did not
//! land and why. The core writes the token, and reads only the facts. Both
//! are network errors, the one kind that says "this may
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
    /// "try the rest later". It carries the step turned away, one word, and
    /// its cause ([`crate::WriteError`]'s `step` and `cause`,
    /// [`crate::Error::after_landed`]); its text says the step, then for any
    /// other cause than a busy provider the cause's code and text
    /// (`partly-saved: assignees auth: token refused`). The step decides: [`crate::STATUS_STEP`] when that was a task's status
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_token_is_the_serialized_name() {
        for leftover in WriteLeftover::ALL {
            assert_eq!(
                serde_json::to_value(leftover).unwrap(),
                serde_json::json!(leftover.token()),
            );
        }
        assert_eq!(WriteLeftover::PartlySaved.token(), "partly-saved");
        assert_eq!(WriteLeftover::CreatedMayStand.token(), "created-may-stand");
    }

    /// A text that merely spells a leftover says none: the core reads the
    /// fact only.
    #[test]
    fn a_spelled_leftover_is_no_leftover() {
        for text in ["partly-saved: members", "created-may-stand: time"] {
            for err in [
                crate::Error::Network(text.into()),
                crate::Error::Forbidden(text.into()),
            ] {
                assert!(!err.is_partly_saved(), "{err:?}");
                assert_eq!(err.partly_saved_step(), None, "{err:?}");
                assert!(!err.status_landed(), "{err:?}");
            }
        }
    }
}
