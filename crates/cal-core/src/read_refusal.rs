//! Why a read was refused, in a word both surfaces can translate.
//!
//! The reading twin of [`crate::WriteRefusal`], for the same reason: the
//! refusal is a fact of its error ([`crate::WriteError`]'s `read_refusal`,
//! [`crate::Error::read_refused`]), and it crosses to the shells as a fact
//! of the error's object (stage 2-3d), which they read through
//! [`crate::shell_error`]; the surfaces look the sentence up in their own
//! locale files. Its token starts only the log text the core writes:
//!
//! ```text
//! token-refused: users search (projects)
//! import-too-large: riesig.ics is 26214401 bytes, more than an import reads
//! ```
//!
//! The refusal is the rule; its detail names what the provider wanted, in
//! the provider's own words, so the sentence can say which permission to
//! grant without the surface knowing anything about the provider — or, for a
//! file too large to import, the file, for the log.

use serde::{Deserialize, Serialize};

/// The reason a read did not happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum ReadRefusal {
    /// The provider refused the account's token for this read. Either the
    /// token lacks the permission the read needs, or it is no longer valid,
    /// and the provider does not say which — Vikunja answers both with the
    /// same 401. The detail names the permission the read needs.
    TokenRefused,
    /// A file handed to an import is larger than an import reads, so it was
    /// not read (`host_core::file_import::MAX_IMPORT_BYTES`): no calendar
    /// file is that large. The detail names the file and its size, for the
    /// log (stage 2-3f).
    ImportTooLarge,
}

impl ReadRefusal {
    /// Every read refusal, once.
    pub const ALL: [Self; 2] = [Self::TokenRefused, Self::ImportTooLarge];

    /// The token that starts the message.
    pub const fn token(self) -> &'static str {
        match self {
            Self::TokenRefused => "token-refused",
            Self::ImportTooLarge => "import-too-large",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_the_serialized_name() {
        // The surfaces match the token they read from the generated type, so
        // the two spellings must be the same word.
        for refusal in ReadRefusal::ALL {
            let serialized = serde_json::to_string(&refusal).unwrap();
            assert_eq!(serialized, format!("\"{}\"", refusal.token()));
        }
        let err = crate::Error::read_refused(
            crate::ErrorClass::Forbidden,
            ReadRefusal::TokenRefused,
            "users search (projects)",
        );
        assert_eq!(err.message(), "token-refused: users search (projects)");
        assert_eq!(
            err.facts().and_then(|facts| facts.read_refusal),
            Some(ReadRefusal::TokenRefused)
        );
    }
}
