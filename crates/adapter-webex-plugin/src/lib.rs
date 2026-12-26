//! Cisco WebEx videoconference adapter packaged as a plugin
//! (DESIGN.md §11 + §20).
//!
//! ## Init config
//!
//! ```json
//! {
//!   "client_id": "…",
//!   "client_secret": "…",
//!   "refresh_token": "…",
//!   "site_url": "example.webex.com",
//!   "use_personal_room": false,
//!   "send_webex_emails": false
//! }
//! ```
//!
//! The host merges the two CREDENTIALS — `client_secret` and `refresh_token` —
//! in from the keychain at open time; only the rest is persisted in the account
//! row. That split matters: the account row is appended to the sync event log
//! unencrypted whenever end-to-end encryption is off, so a secret living there
//! would travel to the user's own sync target in the clear.
//!
//! Unlike Teams (Microsoft Graph) and Meet (Google Calendar), Webex does not
//! piggy-back on any of Aperio's calendar adapters — it runs its own OAuth flow
//! against the Webex Meetings REST API, so the refresh token lives in a
//! Webex-specific keychain slot and the host runs a separate sign-in for each
//! Webex account.

/// This plugin's manifest, embedded from the crate's own directory.
///
/// Hosts read the manifest through this const rather than reaching across the
/// workspace for `../../<crate>/plugin.json`. Bytes, not a parsed
/// `PluginManifest`: the parsed type belongs to whichever `plugin-core` the
/// reader resolved, which need not be this crate's (DESIGN.md section 20).
pub const MANIFEST: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/plugin.json"));

use std::os::raw::{c_char, c_void};

use adapter_webex::{oauth, WebexAccountConfig, WebexAdapter};
use plugin_sdk::plugin_core::abi::OpenInstanceResult;
use plugin_sdk::plugin_core::ffi::PluginCallResult;
use plugin_sdk::plugin_core::vtables::{AdapterVtable, VcVtable};
use plugin_sdk::vc_core::{MeetingChange, MeetingId, MeetingRemoval, NewMeeting, VcAdapter};
use plugin_sdk::{decode_args, open_instance_with, PluginInstance};
use serde::Deserialize;

plugin_sdk::vc_dispatch_helpers!(WebexAdapter);

/// Bridges the adapter's credential reports onto the plugin host channel.
///
/// The adapter is a plain library and knows nothing about FFI; this wrapper is
/// where the two meet.
struct HostChannelSink;

impl adapter_webex::api::CredentialSink for HostChannelSink {
    fn credential_rotated(&self, scope: &str, slot: &str, value: &str, expires_at: Option<&str>) {
        let status =
            plugin_sdk::host_channel::report_credential_rotated(scope, slot, value, expires_at);
        // Never log the value. The status alone says whether the host took
        // durable responsibility, which is the only thing worth knowing here.
        if status != plugin_sdk::plugin_core::abi::HOST_CHANNEL_ACCEPTED {
            tracing::warn!(
                slot,
                status,
                "the host did not accept a rotated Webex credential; it stays in memory                  until this instance closes"
            );
        }
    }
}

#[derive(Debug, Deserialize)]
struct InitConfig {
    client_id: String,
    client_secret: String,
    refresh_token: String,
    /// The capability token the host splices in so a report can name this
    /// account. Absent on a host that predates the channel.
    #[serde(default, rename = "__aperio_host_token")]
    host_token: Option<String>,
    #[serde(default)]
    site_url: Option<String>,
    #[serde(default)]
    use_personal_room: bool,
    #[serde(default)]
    send_webex_emails: bool,
}

/// # Safety
/// FFI export; `config_json` must be NUL-terminated UTF-8.
pub unsafe extern "C" fn plugin_open_instance(config_json: *const c_char) -> OpenInstanceResult {
    open_instance_with(config_json, |json| {
        let cfg: InitConfig =
            serde_json::from_str(json).map_err(|e| format!("malformed init config: {e}"))?;
        if cfg.client_id.trim().is_empty()
            || cfg.client_secret.trim().is_empty()
            || cfg.refresh_token.trim().is_empty()
        {
            return Err("client_id, client_secret and refresh_token must not be empty".to_string());
        }
        Ok(WebexAdapter::new(
            WebexAccountConfig {
                client_id: cfg.client_id,
                site_url: cfg.site_url.filter(|s| !s.trim().is_empty()),
                use_personal_room: cfg.use_personal_room,
                send_webex_emails: cfg.send_webex_emails,
            },
            cfg.client_secret,
            cfg.refresh_token,
        )
        .with_credential_sink(cfg.host_token, Box::new(HostChannelSink)))
    })
}

/// # Safety
/// FFI export.
pub unsafe extern "C" fn plugin_close_instance(handle: *mut c_void) {
    plugin_sdk::guarded_void("close_instance", || {
        PluginInstance::<WebexAdapter>::drop_handle(handle);
    })
}

unsafe extern "C" fn ffi_create_meeting(
    h: *mut c_void,
    a: *const u8,
    l: usize,
) -> PluginCallResult {
    let spec: NewMeeting = match decode_args(a, l) {
        Ok(v) => v,
        Err(r) => return r,
    };
    dispatch(h, move |p| async move { p.create_meeting(spec).await })
}

unsafe extern "C" fn ffi_get_meeting(h: *mut c_void, a: *const u8, l: usize) -> PluginCallResult {
    let id: MeetingId = match decode_args(a, l) {
        Ok(v) => v,
        Err(r) => return r,
    };
    dispatch(h, move |p| async move { p.get_meeting(&id).await })
}

unsafe extern "C" fn ffi_delete_meeting(
    h: *mut c_void,
    a: *const u8,
    l: usize,
) -> PluginCallResult {
    let removal: MeetingRemoval = match decode_args(a, l) {
        Ok(v) => v,
        Err(r) => return r,
    };
    dispatch_unit(h, move |p| async move { p.delete_meeting(removal).await })
}

unsafe extern "C" fn ffi_update_meeting(
    h: *mut c_void,
    a: *const u8,
    l: usize,
) -> PluginCallResult {
    let change: MeetingChange = match decode_args(a, l) {
        Ok(v) => v,
        Err(r) => return r,
    };
    dispatch_unit(h, move |p| async move { p.update_meeting(change).await })
}

unsafe extern "C" fn ffi_resolve_meeting(
    h: *mut c_void,
    a: *const u8,
    l: usize,
) -> PluginCallResult {
    let args: ResolveMeetingArgs = match decode_args(a, l) {
        Ok(v) => v,
        Err(r) => return r,
    };
    dispatch(h, move |p| async move {
        p.resolve_meeting(&args.join_url).await
    })
}

unsafe extern "C" fn ffi_list_meetings(h: *mut c_void, a: *const u8, l: usize) -> PluginCallResult {
    let args: ListMeetingsArgs = match decode_args(a, l) {
        Ok(v) => v,
        Err(r) => return r,
    };
    dispatch(h, move |p| async move {
        p.list_meetings(args.start, args.end).await
    })
}

/// Argument shapes for the two ABI-3 slots. The keys mirror the Rust parameter
/// names, as every other vtable call does.
#[derive(Debug, Deserialize)]
struct ResolveMeetingArgs {
    join_url: String,
}

#[derive(Debug, Deserialize)]
struct ListMeetingsArgs {
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
}

pub static VC_VTABLE: VcVtable = VcVtable {
    create_meeting: Some(ffi_create_meeting),
    get_meeting: Some(ffi_get_meeting),
    delete_meeting: Some(ffi_delete_meeting),
    // ABI 3: the link→meeting lookup that lets the host manage a meeting it did
    // not create, and the listing that surfaces meetings with no calendar entry.
    resolve_meeting: Some(ffi_resolve_meeting),
    list_meetings: Some(ffi_list_meetings),
    update_meeting: Some(ffi_update_meeting),
    ..VcVtable::empty()
};

// ---------------------------------------------------------------------------
// Interactive sign-in
// ---------------------------------------------------------------------------

/// Arguments for `aperio_plugin_interactive_auth`, matching the shape the
/// Google and Microsoft plugins already use so the host's OAuth plumbing does
/// not need a Webex-specific branch.
///
/// Three phases:
///
///  - absent / `"full"` — the desktop loopback dance: bind 127.0.0.1:8080, open
///    the browser, capture the redirect, exchange. One call, blocking until the
///    user is done.
///  - `"authorize"` — mobile: return the consent URL plus the PKCE verifier and
///    the CSRF state; the host opens it in a native auth session.
///  - `"exchange"` — mobile: swap the returned code for tokens.
///
/// The adapter keeps no state between the two mobile phases, so the host holds
/// the verifier and the state and replays them.
#[derive(Debug, Deserialize)]
struct InteractiveAuthArgs {
    client_id: String,
    /// Webex requires a client secret at the token endpoint even under PKCE —
    /// measured against the live endpoint, not assumed. Absent only in the
    /// `authorize` phase, which does no I/O.
    #[serde(default)]
    client_secret: Option<String>,
    #[serde(default)]
    phase: Option<String>,
    /// `authorize` + `exchange`: the redirect the host will actually receive
    /// on. Must be byte-identical across the two phases and registered on the
    /// integration, or Webex rejects the exchange with an error that names
    /// neither value.
    #[serde(default)]
    redirect_uri: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    pkce_verifier: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    returned_state: Option<String>,
}

/// The client secret, rejected when blank.
///
/// Its own function because the two phases that need it fail for the same
/// reason and should say so identically — and because "present but whitespace"
/// is the shape a half-filled form produces, which would otherwise reach Webex
/// and come back as an opaque `invalid_client`.
fn require_secret(secret: Option<&str>, phase: &str) -> Result<String, String> {
    let secret = secret.unwrap_or_default().trim();
    if secret.is_empty() {
        return Err(format!(
            "client_secret is required in the {phase} phase — Webex issues no token without one, \
             even under PKCE"
        ));
    }
    Ok(secret.to_string())
}

async fn plugin_interactive_auth(args_json: String) -> Result<Vec<u8>, plugin_sdk::AuthFailure> {
    let args: InteractiveAuthArgs = serde_json::from_str(&args_json)
        .map_err(|e| format!("malformed interactive_auth args: {e}"))?;
    let client_id = args.client_id.trim().to_string();
    if client_id.is_empty() {
        return Err("client_id must not be empty".into());
    }
    let http = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| format!("could not build an HTTP client: {e}"))?;

    match args.phase.as_deref() {
        Some("authorize") => {
            let redirect_uri = args
                .redirect_uri
                .ok_or_else(|| "redirect_uri is required in the authorize phase".to_string())?;
            let authz = oauth::authorize(&client_id, &redirect_uri, oauth::WEBEX_AUTH_URL)
                .map_err(|e| format!("Webex authorize: {e}"))?;
            serde_json::to_vec(&authz)
                .map_err(|e| format!("serialise authorize response: {e}").into())
        }
        Some("exchange") => {
            let secret = require_secret(args.client_secret.as_deref(), "exchange")?;
            let code = args
                .code
                .ok_or_else(|| "code is required in the exchange phase".to_string())?;
            let verifier = args
                .pkce_verifier
                .ok_or_else(|| "pkce_verifier is required in the exchange phase".to_string())?;
            let redirect_uri = args
                .redirect_uri
                .ok_or_else(|| "redirect_uri is required in the exchange phase".to_string())?;
            plugin_sdk::verify_oauth_state(args.state.as_deref(), args.returned_state.as_deref())?;
            let tokens = oauth::exchange_code(
                &http,
                oauth::WEBEX_TOKEN_URL,
                &client_id,
                Some(secret.as_str()),
                code.trim(),
                verifier.trim(),
                &redirect_uri,
            )
            .await
            .map_err(|e| auth_failure("Webex exchange", e))?;
            serde_json::to_vec(&tokens).map_err(|e| format!("serialise TokenSet: {e}").into())
        }
        None | Some("full") => {
            let secret = require_secret(args.client_secret.as_deref(), "full")?;
            let tokens = oauth::run_loopback(
                &client_id,
                Some(secret.as_str()),
                oauth::WEBEX_AUTH_URL,
                oauth::WEBEX_TOKEN_URL,
                &http,
            )
            .await
            .map_err(|e| auth_failure("Webex OAuth", e))?;
            serde_json::to_vec(&tokens).map_err(|e| format!("serialise TokenSet: {e}").into())
        }
        Some(other) => Err(format!("unknown interactive_auth phase: {other}").into()),
    }
}

/// A sign-in phase's failure: a busy token endpoint the busy provider it is
/// (decision 270), as the Google and Graph plugins say it
/// (`plugin_sdk::auth_error`); anything else a refused sign-in named by its
/// phase, in the meeting error's own words.
fn auth_failure(phase: &str, err: plugin_sdk::vc_core::VcError) -> plugin_sdk::cal_core::Error {
    match err {
        plugin_sdk::vc_core::VcError::Provider(core) => core,
        other => plugin_sdk::cal_core::Error::Authentication(format!("{phase}: {other}")),
    }
}

plugin_sdk::declare_interactive_auth! {
    handler: plugin_interactive_auth,
}

/// The outer vtable the host reads. One pointer per feature family;
/// this plugin serves videoconference and leaves the rest null.
pub static ADAPTER_VTABLE: AdapterVtable = AdapterVtable {
    videoconference: &VC_VTABLE,
    ..AdapterVtable::empty()
};

plugin_sdk::declare_lifecycle! {
    id: "com.aperio.vc-adapter-webex",
    name: "Aperio Cisco WebEx",
    version: "0.1.0",
    plugin_type: "adapter",
    vtable: ADAPTER_VTABLE,
    open_instance: plugin_open_instance,
    close_instance: plugin_close_instance,
}

#[cfg(test)]
mod tests {
    /// A busy token endpoint is the busy provider it is in the auth failure
    /// the host carries, so the surfaces say the provider is busy, not "sign
    /// in again" (decision 270), and the wait it named goes along
    /// (DESIGN-write-operations.md §9.4.5a); any other failure is a refused
    /// sign-in named by its phase, in the meeting error's own words.
    #[test]
    fn a_busy_sign_in_is_the_busy_provider_it_is() {
        for (retry_after, said) in [
            (None, "provider-busy: http-429"),
            (Some("30"), "provider-busy: http-429 wait=30"),
        ] {
            let busy = adapter_webex::api::busy(retry_after);
            let err = super::auth_failure("Webex OAuth", busy);
            assert!(err.is_provider_busy(), "{err:?}");
            assert_eq!(err.message(), said);
        }
        for (other, said) in [
            (
                plugin_sdk::vc_core::VcError::Network("reset".into()),
                "Webex OAuth: network: reset",
            ),
            (
                plugin_sdk::vc_core::VcError::Authentication("invalid_grant".into()),
                "Webex OAuth: authentication: invalid_grant",
            ),
        ] {
            let err = super::auth_failure("Webex OAuth", other);
            assert!(
                matches!(err, plugin_sdk::cal_core::Error::Authentication(_)),
                "{err:?}"
            );
            assert_eq!(err.message(), said);
        }
    }

    /// The manifest ships beside this crate and is the ONLY thing that tells
    /// the host how to set up a Webex account. Parsing it here means a typo
    /// fails the build rather than the first user who tries to connect.
    fn manifest() -> plugin_sdk::plugin_core::manifest::PluginManifest {
        plugin_sdk::plugin_core::manifest::PluginManifest::from_bytes(crate::MANIFEST)
            .expect("plugin.json parses and its account schema validates")
    }

    #[test]
    fn every_schema_field_is_a_key_the_init_config_actually_reads() {
        // The schema and `InitConfig` are two descriptions of the same thing,
        // in two languages, and nothing but this test connects them. A field
        // the host faithfully collects and merges under a name the plugin does
        // not deserialise is silently dropped — the account connects, and then
        // behaves as though the setting were never set.
        let schema = manifest()
            .account
            .expect("Webex declares an account schema");
        let known = [
            "client_id",
            "client_secret",
            "refresh_token",
            "site_url",
            "use_personal_room",
            "send_webex_emails",
        ];
        for field in &schema.fields {
            assert!(
                known.contains(&field.key.as_str()),
                "schema field `{}` is not read by InitConfig",
                field.key
            );
        }
        let oauth = schema.oauth.expect("Webex signs in via OAuth");
        for key in [
            Some(oauth.client_id_field.as_str()),
            oauth.client_secret_field.as_deref(),
            oauth.refresh_token_field.as_deref(),
            oauth.access_token_field.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            assert!(
                known.contains(&key),
                "oauth key `{key}` is not read by InitConfig"
            );
        }
    }

    #[test]
    fn the_two_credentials_are_routed_away_from_the_account_row() {
        use plugin_sdk::plugin_core::account_schema::AccountSecretSlot;
        let schema = manifest().account.unwrap();
        let secret = schema.field("client_secret").unwrap();
        assert_eq!(
            secret.secret_slot,
            Some(AccountSecretSlot::OauthClientSecret)
        );
        // The client id is NOT a secret: it travels in every authorization URL
        // the user's own browser visits, and the host needs it in the row to
        // record which registration an account belongs to.
        assert!(!schema.field("client_id").unwrap().is_secret());
        assert_eq!(
            schema
                .oauth
                .as_ref()
                .unwrap()
                .refresh_token_field
                .as_deref(),
            Some("refresh_token")
        );
    }

    #[test]
    fn the_adapter_asks_for_a_capability_token() {
        // It reports a rotated refresh token back through the host channel, and
        // without a token the host cannot tell which account is speaking.
        assert!(manifest().account.unwrap().host_channel);
    }

    #[test]
    fn no_access_token_is_requested() {
        // The adapter mints one on first use from the refresh token, so being
        // handed a stale one would only give the host something to keep fresh.
        assert_eq!(
            manifest()
                .account
                .unwrap()
                .oauth
                .unwrap()
                .access_token_field,
            None
        );
    }
}
