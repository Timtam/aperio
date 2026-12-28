//! UniFFI surface for Aperio's mobile clients.
//!
//! This crate is the *engine-reuse* boundary. The Rust domain logic in
//! [`cal_core`] stays the single source of truth; this thin wrapper re-exports
//! selected pieces of it across an FFI boundary so a Swift (iOS) or Kotlin
//! (Android) UI can call them. The UI is rebuilt per platform — the engine is
//! not. The same generated bindings serve React Native or Flutter, so this is
//! decoupled from the eventual UI choice.
//!
//! cal-core is kept free of any UniFFI dependency. Types that cross the
//! boundary are *mirrored* here as UniFFI records/enums, with `From` /
//! `TryFrom` conversions to and from the core types. Where a core type carries
//! a `chrono::NaiveDate` (which UniFFI has no built-in mapping for), the mirror
//! represents it as an ISO `YYYY-MM-DD` string and parses it back in the
//! conversion — surfacing a [`StoreError::InvalidField`] to the foreign side on bad
//! input rather than panicking.

use cal_core::CollationLanguage;

uniffi::setup_scaffolding!();

/// The full on-device engine handle (accounts + adapter registry over the
/// statically-embedded plugins). Its `#[uniffi::export]` items register
/// themselves with the scaffolding regardless of module visibility.
mod host;

/// Process-global rolling-file log sink + level control (the mobile twin of the
/// desktop's Tauri-managed `LogState`). Installed once from `Host::open`.
mod logging;

// ──────────────────────────── The core's rules ──────────────────────────────

/// Ask the core's rule `name`: its arguments as a JSON array in, its answer as
/// JSON out ([`cal_core::call_rule`]). Synchronous on the bridge: the phone
/// asks while it draws.
#[uniffi::export]
pub fn core_rule(name: String, arguments_json: String) -> Result<String, StoreError> {
    cal_core::call_rule(&name, &arguments_json).map_err(|e| StoreError::InvalidField {
        field: name,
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

/// Errors surfaced from the on-device store to the foreign side.
///
/// A core error crosses whole as [`StoreError::Core`], under the code and
/// with the message the desktop's `CommandError` gives it — its object as
/// JSON (`Error::shell_message`; the `From<cal_core::Error>` mapping in
/// `src-tauri/src/commands/mod.rs`) —, so both shells read one error alike. The other variants are the phone host's own
/// errors, under the desktop's codes too, so the mobile UI can branch on the
/// same distinctions — re-auth on `Auth`, an optimistic-concurrency retry on
/// `Conflict`, a transient banner on `Network`, etc. — instead of getting one
/// opaque storage error.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum StoreError {
    /// Opening or migrating the database file failed.
    #[error("could not open the local database: {detail}")]
    Open { detail: String },
    /// A read or write against the local database (or an unclassified adapter
    /// failure) failed.
    #[error("storage error: {detail}")]
    Storage { detail: String },
    /// The requested row does not exist.
    #[error("not found")]
    NotFound,
    /// A value coming from the foreign side could not be parsed into the
    /// core model (a malformed date, time, datetime, recurrence rule, …) or
    /// was otherwise rejected as invalid input.
    #[error("invalid value for {field}: {detail}")]
    InvalidField { field: String, detail: String },
    /// The adapter rejected the credentials (expired / wrong token) — the UI
    /// surfaces the re-connect flow.
    #[error("authentication failed: {detail}")]
    Auth { detail: String },
    /// An ETag / precondition-failed clash (the row changed underneath us) —
    /// the UI re-reads and retries.
    #[error("conflict: {detail}")]
    Conflict { detail: String },
    /// A transient network failure reaching the provider.
    #[error("network error: {detail}")]
    Network { detail: String },
    /// The provider answered with something the adapter couldn't parse.
    #[error("protocol error: {detail}")]
    Protocol { detail: String },
    /// The adapter doesn't support this operation.
    #[error("operation not supported: {detail}")]
    Unsupported { detail: String },
    /// A synchronisation failure, carrying the engine's own stable code.
    ///
    /// Everything sync used to arrive as `Storage`, so the phone showed the
    /// engine's English `Display` text while the desktop, branching on the same
    /// code, showed a translated sentence. The code travels now, and the mobile
    /// side maps it the way the desktop's `useSyncErrorMessage` does.
    ///
    /// `code` is one of `SyncError::code()`'s values: `io`, `network`, `auth`,
    /// `protocol`, `encryption_required`, `decryption_failed`, `not_found`,
    /// `schema_too_old`, `stale_device`, `internal`.
    #[error("{detail}")]
    Sync { code: String, detail: String },
    /// A core error, whole: its code ([`cal_core::Error::code`]) and its
    /// object as JSON ([`cal_core::Error::shell_message`], G10), as the
    /// desktop's `CommandError` carries them; the shell reads it with the
    /// core's rules (`read_shell_error`). `detail`, not `message`,
    /// so the Kotlin binding does not clash with `Throwable.message`.
    #[error("{code}: {detail}")]
    Core { code: String, detail: String },
}

/// A core error as the shell gets it: [`StoreError::Core`], under the code
/// the desktop's `CommandError` gives it and with the same message, its
/// object (G10): an OS refusal is `forbidden` with its refusal (decision
/// 273), a request never sent `network` with its kind. One rule on both
/// shells; `hostCoded` hands it to JavaScript as it is, and on iOS, where
/// Expo drops the code, the object still says its kind.
fn map_store_err(e: cal_core::Error) -> StoreError {
    StoreError::Core {
        code: e.code().to_string(),
        detail: e.shell_message(),
    }
}

// ── JSON boundary ───────────────────────────────────────────────────────────
//
// Values cross as the `cal_core` serde shape — the same payloads the desktop
// hands its UI, so the two backends never drift apart.

/// Serialize a value to the JSON the bridge hands to JS — the `cal_core` serde
/// shape, identical to the desktop's Tauri payloads.
fn to_json<T: serde::Serialize>(value: &T) -> Result<String, StoreError> {
    serde_json::to_string(value).map_err(|e| StoreError::Storage {
        detail: format!("serialize: {e}"),
    })
}

/// Parse JSON from the foreign side into a `cal_core` value.
fn from_json<T: serde::de::DeserializeOwned>(field: &str, json: &str) -> Result<T, StoreError> {
    serde_json::from_str(json).map_err(|e| StoreError::InvalidField {
        field: field.to_string(),
        detail: format!("invalid JSON: {e}"),
    })
}

#[cfg(test)]
mod tests {
    /// Every core error reaches the shell whole, as the desktop's
    /// `CommandError` carries it: its code and its object (G10), whose log
    /// text says an OS refusal with its token in front, a request never sent
    /// as `network`, a not-found or invalid input with what the core says of
    /// it, and one with no text with none.
    #[test]
    fn a_core_error_reaches_the_shell_whole() {
        use cal_core::Error;
        for (err, code, detail) in [
            (Error::Authentication("a".into()), "auth", "a"),
            (Error::Forbidden("b".into()), "forbidden", "b"),
            (Error::NotFound("c".into()), "not_found", "c"),
            (Error::Conflict("d".into()), "conflict", "d"),
            (Error::Network("e".into()), "network", "e"),
            (Error::unreached("e"), "network", "e"),
            (Error::Protocol("f".into()), "protocol", "f"),
            (Error::InvalidInput("g".into()), "invalid_input", "g"),
            (Error::Unsupported("h".into()), "unsupported", "h"),
            (Error::Internal("i".into()), "internal", "i"),
            // A provider that answered with nothing to say: no text, as on
            // the desktop; the readers say the kind (`errorMessage`).
            (Error::NotFound(String::new()), "not_found", ""),
            (
                Error::AccessNotGranted("calendar".into()),
                "forbidden",
                "access-not-granted: calendar",
            ),
            (
                Error::provider_busy(
                    cal_core::BusyDetail::TooManyRequests,
                    cal_core::BusyReach::Account,
                ),
                "forbidden",
                "provider-busy: http-429",
            ),
        ] {
            let was = format!("{err:?}");
            assert_eq!(code, err.code(), "{was}");
            let message = err.shell_message();
            let object: cal_core::WriteError = serde_json::from_str(&message).unwrap();
            assert_eq!(
                (object.text(), object),
                (detail.to_owned(), err.to_write_error()),
                "{was}"
            );
            let mapped = super::map_store_err(err);
            assert!(
                matches!(&mapped, super::StoreError::Core { code: c, detail: d } if c == code && *d == message),
                "{was}: {mapped:?}"
            );
        }
    }

    /// A rule answers by its name, and a call out of step with the core names
    /// the rule.
    #[test]
    fn a_rule_answers_and_a_call_out_of_step_is_named() {
        let ask = |name: &str, arguments: &str| super::core_rule(name.into(), arguments.into());
        assert_eq!(ask("is_important", r#"["high"]"#).unwrap(), "true");
        for (name, arguments) in [("is_important", "[]"), ("prioritise", "[]")] {
            let refused = ask(name, arguments).unwrap_err();
            assert!(
                matches!(&refused, super::StoreError::InvalidField { field, .. } if field == name),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn a_comparison_crosses_as_a_sign() {
        let compare = |a: &str, b: &str| super::compare_titles(a.into(), b.into(), "de".into());
        assert_eq!(compare("Kapitel 2", "Kapitel 10"), -1);
        assert_eq!(compare("Kapitel 10", "Kapitel 2"), 1);
        assert_eq!(compare("Kapitel 2", "Kapitel 2"), 0);
    }
}
