//! Tauri commands invoked from the frontend.
//!
//! Each command translates a `cal_core::Error` into a [`CommandError`] —
//! a structured, serialisable error that the frontend can pattern-match
//! against. We intentionally do **not** stringify errors with `.to_string()`
//! here, because the frontend needs to distinguish "not found" from
//! "conflict" from "auth failure" to render appropriate UI.

mod accounts;
mod birthdays;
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
mod plugins;
mod reminders;
mod search;
mod sounds;
mod sync;
mod tasks;
mod time_zones;
mod user_prefs;
mod videoconference;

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
/// `code` is a stable, machine-readable identifier; `message` is the
/// human-readable description (already localised in English here — the
/// frontend translates known `code`s and falls back to `message` for
/// unknowns).
#[derive(Debug, Serialize)]
pub struct CommandError {
    pub code: &'static str,
    pub message: String,
}

impl From<cal_core::Error> for CommandError {
    fn from(err: cal_core::Error) -> Self {
        use cal_core::Error::*;
        let (code, message) = match err {
            Authentication(m) => ("auth", m),
            Forbidden(m) => ("forbidden", m),
            NotFound(m) => ("not_found", m),
            Conflict(m) => ("conflict", m),
            Network(m) => ("network", m),
            Protocol(m) => ("protocol", m),
            InvalidInput(m) => ("invalid_input", m),
            Unsupported(m) => ("unsupported", m),
            Internal(m) => ("internal", m),
            // The desktop has no device store; carried like the phone's.
            AccessNotGranted(m) => (
                "forbidden",
                cal_core::WriteRefusal::AccessNotGranted.message(&m),
            ),
        };
        Self { code, message }
    }
}

impl CommandError {
    /// What this error becomes when it met a later step of a save whose
    /// earlier request landed (decision 277): the core's rule
    /// ([`cal_core::Error::after_landed`]), read back from the code it
    /// crossed with — a busy answer leaves the save partly saved, never
    /// "nothing was changed".
    pub fn after_landed(self, step: &str) -> Self {
        use cal_core::Error::*;
        let core = match self.code {
            "auth" => Authentication(self.message),
            "forbidden" => Forbidden(self.message),
            "not_found" => NotFound(self.message),
            "conflict" => Conflict(self.message),
            "network" => Network(self.message),
            "protocol" => Protocol(self.message),
            "invalid_input" => InvalidInput(self.message),
            "unsupported" => Unsupported(self.message),
            _ => Internal(self.message),
        };
        core.after_landed(step).into()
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

impl From<vc_core::VcError> for CommandError {
    fn from(err: vc_core::VcError) -> Self {
        use vc_core::VcError::*;
        let (code, message) = match err {
            Authentication(m) => ("auth", m),
            Forbidden(m) => ("forbidden", m),
            NotFound(m) => ("not_found", m),
            Network(m) => ("network", m),
            Protocol(m) => ("protocol", m),
            InvalidInput(m) => ("invalid_input", m),
            Unsupported(m) => ("unsupported", m),
            Internal(m) => ("internal", m),
        };
        Self { code, message }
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
    /// What a meeting flow hands the shell when a core error met the event's
    /// save after the meeting was made (decision 277).
    fn after_landed_event(err: cal_core::Error) -> super::CommandError {
        super::CommandError::from(err).after_landed("event")
    }

    /// Each cause reads as the core reads it, its code and text behind the
    /// step; busy alone has none. The phone says the same
    /// (`a_core_error_after_a_landed_event_reads_as_the_desktop_reads_it`).
    #[test]
    fn a_core_error_after_a_landed_event_keeps_its_cause() {
        use cal_core::Error;
        for (err, message) in [
            (
                Error::provider_busy(cal_core::BusyDetail::TooManyRequests),
                "partly-saved: event",
            ),
            (
                Error::Network("reset".into()),
                "partly-saved: event network: reset",
            ),
            (
                Error::NotFound("gone".into()),
                "partly-saved: event not_found: gone",
            ),
            (
                Error::InvalidInput("bad".into()),
                "partly-saved: event invalid_input: bad",
            ),
            (
                Error::Internal("oops".into()),
                "partly-saved: event internal: oops",
            ),
            (
                Error::AccessNotGranted("calendar".into()),
                "partly-saved: event forbidden: access-not-granted: calendar",
            ),
        ] {
            let was = format!("{err:?}");
            let after = after_landed_event(err);
            assert_eq!(
                (after.code, after.message.as_str()),
                ("network", message),
                "{was}"
            );
        }
    }

    /// Every core error reaches the shell under its code with its text, an
    /// OS refusal with its token in front.
    #[test]
    fn a_core_error_reaches_the_shell_under_its_code_with_its_text() {
        use cal_core::Error;
        for (err, code, message) in [
            (Error::Authentication("a".into()), "auth", "a"),
            (Error::Forbidden("b".into()), "forbidden", "b"),
            (Error::NotFound("c".into()), "not_found", "c"),
            (Error::Conflict("d".into()), "conflict", "d"),
            (Error::Network("e".into()), "network", "e"),
            (Error::Protocol("f".into()), "protocol", "f"),
            (Error::InvalidInput("g".into()), "invalid_input", "g"),
            (Error::Unsupported("h".into()), "unsupported", "h"),
            (Error::Internal("i".into()), "internal", "i"),
            (
                Error::AccessNotGranted("calendar".into()),
                "forbidden",
                "access-not-granted: calendar",
            ),
        ] {
            let shell = super::CommandError::from(err);
            assert_eq!((shell.code, shell.message.as_str()), (code, message));
        }
    }

    /// A host error met after an earlier request landed reads as the core
    /// reads it: busy is partly saved, a lost answer stays, anything else may
    /// have landed (decision 277).
    #[test]
    fn a_command_error_after_a_landed_step_never_reads_as_never_landed() {
        let busy = super::CommandError {
            code: "forbidden",
            message: "provider-busy: http-429".into(),
        }
        .after_landed("event");
        assert_eq!(
            (busy.code, busy.message.as_str()),
            ("network", "partly-saved: event")
        );
        let lost = super::CommandError {
            code: "network",
            message: "reset".into(),
        }
        .after_landed("event");
        assert_eq!(
            (lost.code, lost.message.as_str()),
            ("network", "partly-saved: event network: reset")
        );
        let gone = super::CommandError {
            code: "not_found",
            message: "gone".into(),
        }
        .after_landed("event");
        assert_eq!(
            (gone.code, gone.message.as_str()),
            ("network", "partly-saved: event not_found: gone")
        );
    }
}
