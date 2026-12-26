//! Tauri commands invoked from the frontend.
//!
//! Each command translates a `cal_core::Error` into a [`CommandError`] —
//! a structured, serialisable error that the frontend can pattern-match
//! against. We intentionally do **not** stringify errors with `.to_string()`
//! here, because the frontend needs to distinguish "not found" from
//! "conflict" from "auth failure" to render appropriate UI.

mod accounts;
mod cache;
pub(crate) mod cache_swr;
mod calendars;
mod color_labels;
mod conflicts;
mod contacts;
mod context_menu;
mod day_markers;
mod event_groups;
mod event_reminders;
mod external;
mod feedback;
mod file_import;
mod invitations;
mod logs;
mod overrides;
mod pending;
mod plugins;
mod reads;
mod reminders;
mod search;
mod sounds;
mod sync;
mod tasks;
mod time_zones;
mod user_prefs;
mod videoconference;
mod writes;

use plugin_core::manager::{DiscoverError, InteractiveAuthError, ProbeHostKeyError};
use plugin_core::PluginManager;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

pub use accounts::*;
pub use cache::*;
pub use calendars::*;
pub use color_labels::*;
pub use conflicts::*;
pub use contacts::*;
pub use context_menu::*;
pub use day_markers::*;
pub use event_groups::*;
pub use event_reminders::*;
pub use external::*;
pub use feedback::*;
pub use file_import::*;
pub use invitations::*;
pub use logs::*;
pub use overrides::*;
pub use pending::*;
pub use plugins::*;
pub use reminders::*;
pub use search::*;
pub use sounds::*;
pub use sync::*;
pub use tasks::*;
pub use time_zones::*;
pub use user_prefs::*;
pub use videoconference::*;

/// Frontend-friendly error envelope.
///
/// `code` is a stable, machine-readable identifier. `message` is a host's
/// own words, in English, or for a core error its object as JSON
/// (`Error::shell_message`, stage 2-3d). The surfaces read it through the
/// shared readers (`errorMessage`, `writeErrorMessage` and the others in
/// `@aperio/shared`), never raw.
#[derive(Debug, Serialize)]
pub struct CommandError {
    pub code: &'static str,
    pub message: String,
}

/// The core's error as the shell reads it: its kind's code and its object
/// as the message ([`cal_core::Error::shell_message`], G10), which the shell
/// reads with the core's rules (`shellErrorRead`). The phone's
/// `map_store_err` hands on the same two.
impl From<cal_core::Error> for CommandError {
    fn from(err: cal_core::Error) -> Self {
        Self {
            code: err.code(),
            message: err.shell_message(),
        }
    }
}

impl From<crate::DbError> for CommandError {
    fn from(err: crate::DbError) -> Self {
        Self {
            code: "internal",
            message: err.to_string(),
        }
    }
}

/// Shorthand used by every command implementation.
pub type CommandResult<T> = std::result::Result<T, CommandError>;

/// Run an OAuth-style interactive auth dance via the plugin
/// manager and parse the resulting credential blob into a
/// `serde_json::Value`. Each plugin returns its provider-
/// specific TokenSet shape (Google has `access_token` +
/// `refresh_token` + `expires_at` + `scope`, Dropbox just
/// `refresh_token` + `access_token` + `expires_at`, …); callers
/// extract the fields they need via `.get(...)`.
pub async fn run_plugin_auth(
    plugin_manager: &PluginManager,
    plugin_id: &str,
    args_json: Value,
) -> Result<Value, CommandError> {
    let bytes = plugin_manager
        .interactive_auth(plugin_id, &args_json.to_string())
        .await
        .map_err(interactive_auth_error_to_command)?;
    serde_json::from_slice(&bytes).map_err(|e| CommandError {
        code: "protocol",
        message: format!("plugin {plugin_id} returned non-JSON token blob: {e}"),
    })
}

pub fn interactive_auth_error_to_command(err: InteractiveAuthError) -> CommandError {
    match err {
        InteractiveAuthError::PluginMissing(id) => CommandError {
            code: "plugin_missing",
            message: format!("plugin {id} is not loaded"),
        },
        InteractiveAuthError::Unsupported(id) => CommandError {
            code: "unsupported",
            message: format!("plugin {id} doesn't support interactive auth"),
        },
        // A failure that says more than its kind (a busy token
        // endpoint) is the core error it is, as on the phone.
        InteractiveAuthError::Provider(err) => CommandError::from(err),
        // The plugin's own error message (Google's "invalid_grant",
        // Microsoft's CSRF mismatch, browser-closed timeout, …)
        // surfaces verbatim under the generic `auth` code so the
        // frontend renders it next to the Sign-in button.
        InteractiveAuthError::Plugin(msg) => CommandError {
            code: "auth",
            message: msg,
        },
    }
}

/// Run a service-discovery cascade via the plugin manager and
/// deserialise the result into the caller's `T` (the host stays
/// adapter-crate-agnostic — only the plugin knows the discovery
/// protocol's response shape; the host names the JSON layout it
/// expects via `T`).
pub async fn run_plugin_discover<T: DeserializeOwned>(
    plugin_manager: &PluginManager,
    plugin_id: &str,
    args_json: Value,
) -> Result<T, CommandError> {
    let bytes = plugin_manager
        .discover(plugin_id, &args_json.to_string())
        .await
        .map_err(discover_error_to_command)?;
    serde_json::from_slice(&bytes).map_err(|e| CommandError {
        code: "protocol",
        message: format!("plugin {plugin_id} returned non-JSON discover blob: {e}"),
    })
}

pub fn discover_error_to_command(err: DiscoverError) -> CommandError {
    match err {
        DiscoverError::PluginMissing(id) => CommandError {
            code: "plugin_missing",
            message: format!("plugin {id} is not loaded"),
        },
        DiscoverError::Unsupported(id) => CommandError {
            code: "unsupported",
            message: format!("plugin {id} doesn't support discover"),
        },
        // A failure that says more than its kind (a busy provider)
        // is the core error it is, as on the phone.
        DiscoverError::Provider(err) => CommandError::from(err),
        // Discovery failures land under `not_found` so the
        // AccountsDialog can suggest "enter the endpoint
        // manually" — the plugin's own message ("Autodiscover
        // HTTP 401", "no endpoint for hs-anhalt.de", …) carries
        // the actionable text.
        DiscoverError::Plugin(msg) => CommandError {
            code: "not_found",
            message: msg,
        },
    }
}

/// Run a TOFU host-key probe via the plugin manager and
/// deserialise the result into the caller's `T` (typically
/// `{"fingerprint": "SHA256:..."}`). Same shape as
/// [`run_plugin_discover`].
pub async fn run_plugin_probe_host_key<T: DeserializeOwned>(
    plugin_manager: &PluginManager,
    plugin_id: &str,
    args_json: Value,
) -> Result<T, CommandError> {
    let bytes = plugin_manager
        .probe_host_key(plugin_id, &args_json.to_string())
        .await
        .map_err(probe_host_key_error_to_command)?;
    serde_json::from_slice(&bytes).map_err(|e| CommandError {
        code: "protocol",
        message: format!("plugin {plugin_id} returned non-JSON probe blob: {e}"),
    })
}

pub fn probe_host_key_error_to_command(err: ProbeHostKeyError) -> CommandError {
    match err {
        ProbeHostKeyError::PluginMissing(id) => CommandError {
            code: "plugin_missing",
            message: format!("plugin {id} is not loaded"),
        },
        ProbeHostKeyError::Unsupported(id) => CommandError {
            code: "unsupported",
            message: format!("plugin {id} doesn't support probe_host_key"),
        },
        // Probe failures land under `network` — most are
        // connection problems (dead host, TLS handshake, …). The
        // plugin's own message text carries the actionable bits.
        ProbeHostKeyError::Plugin(msg) => CommandError {
            code: "network",
            message: msg,
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    /// The object a core error's message carries (stage 2-3d).
    fn object(message: &str) -> serde_json::Value {
        serde_json::from_str(message).unwrap_or_else(|e| panic!("{message:?} is no object: {e}"))
    }

    /// The object of `Error::provider_busy(TooManyRequests, Account)`.
    fn busy() -> serde_json::Value {
        json!({
            "class": "forbidden",
            "refusal": "provider-busy",
            "busy": { "detail": "http-429", "reach": "account" },
        })
    }

    /// A sign-in or discovery failure that says more than its kind is the
    /// core error it is, in the code and text the phone gives it too
    /// (`a_sign_in_failure_with_facts_is_the_core_error_it_is` in cal-ffi);
    /// any other keeps its code and the plugin manager's words.
    #[test]
    fn a_sign_in_failure_with_facts_is_the_core_error_it_is() {
        use plugin_core::manager::{DiscoverError, InteractiveAuthError};
        let busy = || {
            cal_core::Error::provider_busy(
                cal_core::BusyDetail::TooManyRequests,
                cal_core::BusyReach::Account,
            )
        };
        for got in [
            super::interactive_auth_error_to_command(InteractiveAuthError::Provider(busy())),
            super::discover_error_to_command(DiscoverError::Provider(busy())),
        ] {
            assert_eq!(got.code, "forbidden");
            assert_eq!(object(&got.message), self::busy());
        }
        let refused = super::interactive_auth_error_to_command(InteractiveAuthError::Plugin(
            "plugin status 3: invalid_grant".into(),
        ));
        assert_eq!(
            (refused.code, refused.message.as_str()),
            ("auth", "plugin status 3: invalid_grant")
        );
        let none = super::discover_error_to_command(DiscoverError::Plugin(
            "plugin status 5: no endpoint".into(),
        ));
        assert_eq!(
            (none.code, none.message.as_str()),
            ("not_found", "plugin status 5: no endpoint")
        );
    }

    /// Every core error reaches the shell under its code as its object
    /// (stage 2-3d, G10), an OS refusal as a refusal.
    #[test]
    fn a_core_error_reaches_the_shell_under_its_code_as_its_object() {
        use cal_core::Error;
        for (err, code, facts) in [
            (
                Error::Authentication("a".into()),
                "auth",
                json!({"class": "auth", "detail": "a"}),
            ),
            (
                Error::Forbidden("b".into()),
                "forbidden",
                json!({"class": "forbidden", "detail": "b"}),
            ),
            (
                Error::NotFound("c".into()),
                "not_found",
                json!({"class": "not_found", "detail": "c"}),
            ),
            (
                Error::Conflict("d".into()),
                "conflict",
                json!({"class": "conflict", "detail": "d"}),
            ),
            (
                Error::Network("e".into()),
                "network",
                json!({"class": "network", "detail": "e"}),
            ),
            // A request never sent has a network error's code and its own kind.
            (
                Error::unreached("e"),
                "network",
                json!({"class": "unreached", "detail": "e"}),
            ),
            (
                Error::Protocol("f".into()),
                "protocol",
                json!({"class": "protocol", "detail": "f"}),
            ),
            (
                Error::InvalidInput("g".into()),
                "invalid_input",
                json!({"class": "invalid_input", "detail": "g"}),
            ),
            (
                Error::Unsupported("h".into()),
                "unsupported",
                json!({"class": "unsupported", "detail": "h"}),
            ),
            (
                Error::Internal("i".into()),
                "internal",
                json!({"class": "internal", "detail": "i"}),
            ),
            (
                Error::AccessNotGranted("calendar".into()),
                "forbidden",
                json!({"class": "forbidden", "refusal": "access-not-granted", "detail": "calendar"}),
            ),
        ] {
            let shell = super::CommandError::from(err);
            assert_eq!(shell.code, code);
            assert_eq!(object(&shell.message), facts);
        }
    }
}
