//! What became of something you did, as a frontend is told of it: in words, and whether it
//! can be done again.

use serde::Serialize;

use crate::failure_words::{write_failed_said, Failure};
use crate::message::Message;
use crate::{Error, WriteError};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Outcome {
    /// What to say of it; nothing where there was nothing to do.
    pub said: Message,
    pub stands: Stands,
}

/// How much of what you did stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Stands {
    /// All of it, or it waits to be sent.
    Whole,
    /// Part of it. Doing it again would not add the rest, and might make it twice: a form
    /// only says so and closes.
    Partly,
    /// Nothing, as far as is known. A form stays open to try again.
    Nothing,
}

impl Outcome {
    pub fn whole(said: impl Into<Message>) -> Self {
        Self {
            said: said.into(),
            stands: Stands::Whole,
        }
    }

    pub fn partly(said: impl Into<Message>) -> Self {
        Self {
            said: said.into(),
            stands: Stands::Partly,
        }
    }

    /// Nothing was done, and `why` says what is missing for it.
    pub fn refused(why: impl Into<Message>) -> Self {
        Self {
            said: why.into(),
            stands: Stands::Nothing,
        }
    }

    pub fn failed(err: &Error) -> Self {
        Self::of_failure(&err.to_write_error())
    }

    pub fn of_failure(facts: &WriteError) -> Self {
        Self {
            said: write_failed_said(&Failure::from(facts)),
            stands: match facts.leftover {
                Some(_) => Stands::Partly,
                None => Stands::Nothing,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;

    #[test]
    fn a_failure_is_open_to_another_try_unless_part_of_it_stands() {
        let lost = Error::Network("connection reset".into());
        let failed = Outcome::failed(&lost);
        assert_eq!(failed.stands, Stands::Nothing);
        assert_eq!(
            say("de", &failed.said),
            "Das hat nicht geklappt: die Verbindung zum Anbieter ist gescheitert (connection reset)."
        );
        let partly = Outcome::failed(&lost.after_landed(crate::ASSIGNEES_STEP));
        assert_eq!(partly.stands, Stands::Partly);
        assert!(say("de", &partly.said).contains("nur zum Teil gespeichert"));
    }
}
