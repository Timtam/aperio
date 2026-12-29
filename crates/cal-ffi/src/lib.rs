//! The door from the phone's native modules, Swift and Kotlin, into Aperio.
//!
//! There are two ways in, and both take a name and JSON: [`core_rule`] asks a
//! rule of the core while a view is drawn, and [`Host::call`] has the host do
//! something, and waits for it. What there is to ask stands in Rust, in the
//! tables of `cal_core::rule_call` and `aperio_host`, from which the types
//! TypeScript calls by are generated. A new one needs nothing here.
//!
//! Beside them stands what the phone brings along: its keychain, its calendars,
//! and somebody who hears what the host tells by itself.

use cal_core::CollationLanguage;

uniffi::setup_scaffolding!();

mod device_store;
mod host;
mod keychain;
mod logging;
mod observers;

pub use host::Host;

/// Ask the core's rule `name`: its arguments as a JSON array in, its answer as
/// JSON out ([`cal_core::call_rule`]). Synchronous on the bridge: the phone
/// asks while it draws.
#[uniffi::export]
pub fn core_rule(name: String, arguments_json: String) -> Result<String, BridgeError> {
    cal_core::call_rule(&name, &arguments_json).map_err(|e| BridgeError::Rule {
        name,
        detail: e.to_string(),
    })
}

/// Which of two names comes first: -1, 0 or 1. See [`cal_core::compare_names`].
#[uniffi::export]
pub fn compare_names(a: String, b: String, language_tag: String) -> i32 {
    cal_core::compare_names(&a, &b, CollationLanguage::from_tag(&language_tag)) as i32
}

/// Which of two titles comes first. See [`cal_core::compare_titles`].
#[uniffi::export]
pub fn compare_titles(a: String, b: String, language_tag: String) -> i32 {
    cal_core::compare_titles(&a, &b, CollationLanguage::from_tag(&language_tag)) as i32
}

/// What goes wrong before or beside a call of the host, whose own failures are
/// part of its answer.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum BridgeError {
    /// The host does not open.
    #[error("could not open the local database: {detail}")]
    Open { detail: String },
    /// The core knows no such rule, or cannot read what it was given.
    #[error("the rule {name}: {detail}")]
    Rule { name: String, detail: String },
    /// The database cannot be read.
    #[error("storage error: {detail}")]
    Storage { detail: String },
}

impl BridgeError {
    fn open(why: impl std::fmt::Display) -> Self {
        Self::Open {
            detail: why.to_string(),
        }
    }

    fn storage(why: impl std::fmt::Display) -> Self {
        Self::Storage {
            detail: why.to_string(),
        }
    }
}

#[cfg(test)]
mod tests;
