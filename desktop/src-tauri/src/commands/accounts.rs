//! Accounts whose provider signs you in (DESIGN.md §6.2 + §6.4). A plugin opens
//! the browser itself here and waits on a port of this computer for the answer;
//! the phone signs in on a page it opens, through the host's calls. Everything
//! else about accounts is the host's (`aperio_host`).

use aperio_host::Host;
use host_core::account_host::{chosen_client, AccountError, AccountHost, SignedIn};
use host_core::accounts::{Account, AccountsRepo, AdapterKind};
use host_core::cache::CacheRefresher;
use host_core::db::{DbHandle, SharedConn};
use host_core::registry::AdapterRegistry;
use plugin_core::PluginManager;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use sync_core::SyncEvent;
use sync_engine::EventLogWriter;
use tauri::{AppHandle, Manager, State};

use super::{run_plugin_auth, CommandError, CommandResult};
use crate::secrets::{self, SecretSlot};

// ── Plugin-id constants ──────────────────────────────────────
//
// The OAuth connects route to the same plugin ids the registry uses at
// bootstrap time.
const PLUGIN_ID_GOOGLE: &str = "com.aperio.cal-adapter-google";
const PLUGIN_ID_GRAPH: &str = "com.aperio.cal-adapter-microsoft-graph";

/// The host's accounts, over the database's shared handle, which it borrows.
fn accounts<'a>(app: &'a AppHandle, db: &'a SharedConn) -> AccountHost<'a> {
    app.state::<Arc<Host>>().inner().accounts(db)
}

/// Interactive Google sign-in. Runs the OAuth 2.0 PKCE dance via
/// the system browser, persists access + refresh tokens to the
/// platform keychain, creates the account row and registers the
/// adapter. The frontend's "Connect Google" button awaits this
/// command; the user sees a "Connecting…" state while the consent
/// screen is open.
///
/// The command is best-effort transactional: if any post-OAuth step
/// fails (DB insert, keychain write, registry registration) we tear
/// down everything we touched so the next attempt starts clean.
#[tauri::command]
pub async fn connect_google_account(
    db: State<'_, DbHandle>,
    registry: State<'_, Arc<AdapterRegistry>>,
    plugin_manager: State<'_, Arc<PluginManager>>,
    event_log: State<'_, Arc<EventLogWriter>>,
    refresher: State<'_, Arc<CacheRefresher>>,
    request: ConnectGoogleRequest,
) -> CommandResult<Account> {
    let name = request.display_name.trim();
    if name.is_empty() {
        return Err(CommandError {
            code: "invalid_input",
            message: "display_name must not be empty".into(),
        });
    }
    let client_id = request.client_id.trim();
    if client_id.is_empty() {
        return Err(CommandError {
            code: "invalid_input",
            message: "client_id must not be empty".into(),
        });
    }
    let client_secret = request.client_secret.trim();
    if client_secret.is_empty() {
        return Err(CommandError {
            code: "invalid_input",
            message: "client_secret must not be empty".into(),
        });
    }

    // 1) Run the OAuth dance via the plugin. This opens the
    //    system browser and blocks the command until the user
    //    completes consent (or times out at 5 min, or the user
    //    denies). Errors here are surfaced verbatim — we
    //    haven't touched anything persistent yet. This command only ever
    //    signs in with the pair the user typed.
    let tokens = run_plugin_auth(
        plugin_manager.inner(),
        PLUGIN_ID_GOOGLE,
        connect_auth_args(&host_core::account_setup::OauthClient {
            id: client_id.to_string(),
            secret: Some(client_secret.to_string()),
            builtin: false,
        }),
    )
    .await?;

    // 2) Create the account row. Config_json carries
    //    `client_id` + `client_secret` (the latter is what
    //    Google's docs themselves say "is not treated as a
    //    secret" for installed apps); the plugin's InitConfig
    //    deserialiser reads them back at open_instance time.
    let config_json = json!({
        "client_id": client_id,
        "client_secret": client_secret,
    })
    .to_string();
    let shared = db.shared();
    let repo = AccountsRepo::new(&shared);
    let created = host_core::accounts::create_account(
        &plugin_manager,
        &repo,
        AdapterKind::new("google"),
        name,
        &config_json,
    )?;

    // 3) Persist tokens to the keychain. If either write fails
    //    we delete the row and surface an error so the user can
    //    retry with a clean slate.
    let access = tokens
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or(CommandError {
            code: "protocol",
            message: "Google plugin returned no access_token".into(),
        })?;
    if let Err(err) = secrets::store(&created.id, SecretSlot::AccessToken, access) {
        let _ = repo.delete(&created.id);
        return Err(CommandError {
            code: "internal",
            message: format!("failed to store access token: {err}"),
        });
    }
    if let Some(refresh) = tokens.get("refresh_token").and_then(Value::as_str) {
        if let Err(err) = secrets::store(&created.id, SecretSlot::RefreshToken, refresh) {
            let _ = secrets::delete_all(&created.id);
            let _ = repo.delete(&created.id);
            return Err(CommandError {
                code: "internal",
                message: format!("failed to store refresh token: {err}"),
            });
        }
        // E2E only: sync the durable refresh token to the user's other
        // devices (the short-lived access token is re-derived per device).
        host_core::credential_sync::emit_credential_set(
            &event_log,
            &shared,
            &plugin_manager,
            &created.id,
            SecretSlot::RefreshToken,
            refresh,
        );
    }

    // 4) Register the adapter so subsequent reads/writes route
    //    through it. The registry reads tokens from keychain
    //    again — round-trip is intentional so the read-path
    //    stays identical to what happens at app boot.
    if let Err(err) = registry.register(&created) {
        let _ = secrets::delete_all(&created.id);
        let _ = repo.delete(&created.id);
        return Err(CommandError {
            code: "internal",
            message: format!("adapter registration failed: {err}"),
        });
    }
    event_log.append(SyncEvent::AccountCreated((&created).into()));
    // The boot warm pass may already have run; kick a warm so the new account's
    // calendars/lists load now instead of only after the next pass / restart.
    // Forced for this account only (decision 271).
    refresher.trigger_account(&created.id);
    Ok(created)
}

#[derive(Debug, serde::Deserialize)]
pub struct ConnectGoogleRequest {
    pub client_id: String,
    pub client_secret: String,
    pub display_name: String,
}

/// Interactive Microsoft sign-in. Same shape as the Google
/// equivalent: opens the system browser, runs the OAuth dance,
/// persists tokens, registers the adapter. PKCE-only — no
/// `client_secret` for Microsoft public clients.
#[tauri::command]
pub async fn connect_microsoft_account(
    db: State<'_, DbHandle>,
    registry: State<'_, Arc<AdapterRegistry>>,
    plugin_manager: State<'_, Arc<PluginManager>>,
    event_log: State<'_, Arc<EventLogWriter>>,
    refresher: State<'_, Arc<CacheRefresher>>,
    request: ConnectMicrosoftRequest,
) -> CommandResult<Account> {
    let name = request.display_name.trim();
    if name.is_empty() {
        return Err(CommandError {
            code: "invalid_input",
            message: "display_name must not be empty".into(),
        });
    }
    let client_id = request.client_id.trim();
    if client_id.is_empty() {
        return Err(CommandError {
            code: "invalid_input",
            message: "client_id must not be empty".into(),
        });
    }
    let authority = request
        .authority
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("common");

    let tokens = run_plugin_auth(
        plugin_manager.inner(),
        PLUGIN_ID_GRAPH,
        json!({
            "client_id": client_id,
            "authority": authority,
        }),
    )
    .await?;

    let config_json = json!({
        "client_id": client_id,
        "authority": authority,
    })
    .to_string();
    let shared = db.shared();
    let repo = AccountsRepo::new(&shared);
    let created = host_core::accounts::create_account(
        &plugin_manager,
        &repo,
        AdapterKind::new("microsoft_graph"),
        name,
        &config_json,
    )?;

    let access = tokens
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or(CommandError {
            code: "protocol",
            message: "Microsoft Graph plugin returned no access_token".into(),
        })?;
    if let Err(err) = secrets::store(&created.id, SecretSlot::AccessToken, access) {
        let _ = repo.delete(&created.id);
        return Err(CommandError {
            code: "internal",
            message: format!("failed to store access token: {err}"),
        });
    }
    if let Some(refresh) = tokens.get("refresh_token").and_then(Value::as_str) {
        if let Err(err) = secrets::store(&created.id, SecretSlot::RefreshToken, refresh) {
            let _ = secrets::delete_all(&created.id);
            let _ = repo.delete(&created.id);
            return Err(CommandError {
                code: "internal",
                message: format!("failed to store refresh token: {err}"),
            });
        }
        // E2E only: sync the durable refresh token to the user's other
        // devices (the short-lived access token is re-derived per device).
        host_core::credential_sync::emit_credential_set(
            &event_log,
            &shared,
            &plugin_manager,
            &created.id,
            SecretSlot::RefreshToken,
            refresh,
        );
    }

    if let Err(err) = registry.register(&created) {
        let _ = secrets::delete_all(&created.id);
        let _ = repo.delete(&created.id);
        return Err(CommandError {
            code: "internal",
            message: format!("adapter registration failed: {err}"),
        });
    }
    event_log.append(SyncEvent::AccountCreated((&created).into()));
    // The boot warm pass may already have run; kick a warm so the new account's
    // calendars/lists load now instead of only after the next pass / restart.
    // Forced for this account only (decision 271).
    refresher.trigger_account(&created.id);
    Ok(created)
}

#[derive(Debug, serde::Deserialize)]
pub struct ConnectMicrosoftRequest {
    pub client_id: String,
    #[serde(default)]
    pub authority: Option<String>,
    pub display_name: String,
}

#[derive(Debug, Deserialize)]
pub struct ConnectAccountRequest {
    pub adapter_kind: AdapterKind,
    pub display_name: String,
    /// The form's values, keyed by the schema's field keys. Text fields arrive
    /// as strings and checkboxes as booleans; anything else is rejected rather
    /// than coerced.
    #[serde(default)]
    pub values: serde_json::Map<String, Value>,
}

/// What a plugin's loopback sign-in is handed for a NEW account: the client
/// pair under the protocol's own names, and whose registration it is
/// ([`host_core::account_setup::OauthClient::write_source`]) — a plugin may ask
/// for less on the build's own registration.
fn connect_auth_args(client: &host_core::account_setup::OauthClient) -> Value {
    let mut args = serde_json::Map::new();
    args.insert("client_id".into(), Value::String(client.id.clone()));
    if let Some(secret) = &client.secret {
        args.insert("client_secret".into(), Value::String(secret.clone()));
    }
    client.write_source(&mut args);
    Value::Object(args)
}

/// What a plugin's loopback sign-in is handed to REPAIR an account.
///
/// Everything else the account was configured with rides along — the tenant
/// for Graph, the site for Webex. The per-provider closures this replaces each
/// rebuilt two or three fields by hand and dropped the rest. The client is the
/// one the host resolved, and so is whose registration it is: the row's own
/// `client_source` does not outvote it.
fn reconnect_auth_args(
    oauth: &plugin_core::account_schema::AccountOauth,
    values: &serde_json::Map<String, Value>,
    client: &host_core::account_setup::OauthClient,
) -> Value {
    let mut args = values.clone();
    args.insert(
        oauth.client_id_field.clone(),
        Value::String(client.id.clone()),
    );
    if let (Some(field), Some(secret)) = (oauth.client_secret_field.as_deref(), &client.secret) {
        args.insert(field.to_string(), Value::String(secret.clone()));
    }
    client.write_source(&mut args);
    Value::Object(args)
}

/// Create an account for any plugin that declares an account schema: the sign-in, if its
/// provider has one, before anything is written, so an abandoned consent leaves nothing
/// behind, and then what the form and the sign-in brought. Nothing here names a provider.
#[tauri::command]
pub async fn connect_account(
    app: AppHandle,
    db: State<'_, DbHandle>,
    plugin_manager: State<'_, Arc<PluginManager>>,
    request: ConnectAccountRequest,
) -> CommandResult<Account> {
    let shared = db.shared();
    let host = accounts(&app, &shared);
    let ConnectAccountRequest {
        adapter_kind,
        display_name,
        values,
    } = request;
    let (plugin_id, schema) = host.addable(&adapter_kind)?;
    let signed_in = match &schema.oauth {
        Some(oauth) => {
            let choice = chosen_client(oauth, &values).map_err(AccountError::from)?;
            let args = connect_auth_args(&choice.client);
            let tokens = run_plugin_auth(plugin_manager.inner(), &plugin_id, args).await?;
            Some(SignedIn { choice, tokens })
        }
        None => None,
    };
    let created = host.connect(adapter_kind, &display_name, &values, signed_in)?;

    app.state::<Arc<Host>>().read_anew(&created);
    Ok(created)
}

/// Re-run the provider sign-in for an account whose grant expired. The account holds what
/// the first sign-in settled, so this needs no form; `client_secret` is the secret of its
/// own OAuth registration where this device does not have it, asked for after a
/// `client_secret_required`.
#[tauri::command]
pub async fn reconnect_account(
    app: AppHandle,
    db: State<'_, DbHandle>,
    plugin_manager: State<'_, Arc<PluginManager>>,
    account_id: String,
    client_secret: Option<String>,
) -> CommandResult<()> {
    let shared = db.shared();
    let host = accounts(&app, &shared);
    let renewal = host.renewal(&account_id, client_secret.as_deref())?;
    let choice = renewal.choice().map_err(AccountError::from)?;
    let args = reconnect_auth_args(renewal.oauth(), &renewal.values, &choice.client);
    let tokens = run_plugin_auth(&plugin_manager, &renewal.plugin_id, args).await?;
    let renewed = host.renewed(renewal, &SignedIn { choice, tokens });
    if let Err(AccountError::Adapter(_)) = &renewed {
        // What it served went with its adapter.
        app.state::<Arc<Host>>().accounts_changed();
    }
    app.state::<Arc<Host>>().read_anew(&renewed?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(builtin: bool) -> host_core::account_setup::OauthClient {
        host_core::account_setup::OauthClient {
            id: "C".into(),
            secret: Some("s".into()),
            builtin,
        }
    }

    fn source(args: &Value) -> Option<&str> {
        args.get(host_core::account_setup::CLIENT_SOURCE_KEY)
            .and_then(Value::as_str)
    }

    /// A new account's loopback sign-in tells the plugin whose registration
    /// it uses — Google asks for no Workspace directory on the build's own.
    #[test]
    fn a_new_sign_in_says_whose_registration_it_uses() {
        let builtin = connect_auth_args(&client(true));
        assert_eq!(source(&builtin), Some("builtin"));
        assert_eq!(builtin["client_id"], "C");
        assert_eq!(builtin["client_secret"], "s");
        assert_eq!(source(&connect_auth_args(&client(false))), None);
    }

    /// A repair says it too, and the client the host resolved wins over what
    /// the stored row says; the row's other values ride along.
    #[test]
    fn a_repair_says_whose_registration_it_uses() {
        let oauth: plugin_core::account_schema::AccountOauth = serde_json::from_value(json!({
            "client_id_field": "client_id",
            "client_secret_field": "client_secret",
            "builtin_provider": "google",
        }))
        .unwrap();
        let row = |source: Option<&str>| {
            let mut values = serde_json::Map::new();
            values.insert("folder_name".into(), json!("Aperio"));
            if let Some(source) = source {
                values.insert("client_source".into(), json!(source));
            }
            values
        };
        let builtin = reconnect_auth_args(&oauth, &row(None), &client(true));
        assert_eq!(source(&builtin), Some("builtin"));
        assert_eq!(builtin["folder_name"], "Aperio");
        let own = reconnect_auth_args(&oauth, &row(Some("builtin")), &client(false));
        assert_eq!(source(&own), None, "{own}");
        assert_eq!(own["client_id"], "C");
        assert_eq!(own["client_secret"], "s");
    }
}
