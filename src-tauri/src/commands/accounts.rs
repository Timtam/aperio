//! Account management commands (DESIGN.md §6.2 + §6.4).

use host_core::account_form::AccountFormSpec;
use host_core::account_host::{chosen_client, AccountError, AccountRow, SignedIn};
use host_core::account_setup::AccountSetupError;
use host_core::operations::Operations;
use host_core::registry::RegistryError;
use plugin_core::PluginManager;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::State;

use super::writes::accounts;
use super::{discover_error_to_command, run_plugin_auth, CommandError, CommandResult};
use crate::accounts::{Account, AccountsError, AccountsRepo, AdapterKind};
use crate::cache::CacheRefresher;
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;
use crate::registry::AdapterRegistry;
use crate::reminders::SchedulerHandle;
use crate::secrets::{self, SecretSlot};
use sync_core::SyncEvent;

// ── Plugin-id constants ──────────────────────────────────────
//
// The OAuth connects route to the same plugin ids the registry uses at
// bootstrap time.
const PLUGIN_ID_GOOGLE: &str = "com.aperio.cal-adapter-google";
const PLUGIN_ID_GRAPH: &str = "com.aperio.cal-adapter-microsoft-graph";

#[tauri::command]
pub async fn list_accounts(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    // The language to name each row's adapter in. Absent means English.
    lang: Option<String>,
) -> CommandResult<Vec<AccountRow>> {
    Ok(accounts(&app, &db.shared()).rows(lang.as_deref())?)
}

/// §19.11 step 8 — the accounts this device cannot open for want of a credential. After
/// joining a dataset the rows are there and the keychain is empty; the onboarding wizard
/// renders its "Konten verbinden" step from this.
#[tauri::command]
pub async fn list_accounts_missing_credentials(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    lang: Option<String>,
) -> CommandResult<Vec<AccountRow>> {
    let shared = db.shared();
    Ok(accounts(&app, &shared).rows_without_credentials(lang.as_deref())?)
}

#[tauri::command]
pub async fn delete_account(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    scheduler: State<'_, SchedulerHandle>,
    operations: State<'_, Arc<Operations>>,
    id: String,
) -> CommandResult<()> {
    accounts(&app, &db.shared()).delete(&id, &operations)?;
    // Its reminders go now: the planner may be asleep until one of them.
    scheduler.accounts_changed();
    Ok(())
}

/// Rename an account, also the local one. Returns the updated row so the caller can refresh
/// without a round-trip.
#[tauri::command]
pub async fn rename_account(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    id: String,
    new_name: String,
) -> CommandResult<Account> {
    Ok(accounts(&app, &db.shared()).rename(&id, &new_name)?)
}

impl From<AccountsError> for CommandError {
    fn from(err: AccountsError) -> Self {
        match err {
            AccountsError::NotFound(msg) => CommandError {
                code: "not_found",
                message: msg,
            },
            AccountsError::DeleteLocalForbidden => CommandError {
                code: "forbidden",
                message: "The local account cannot be deleted.".into(),
            },
            AccountsError::Sqlite(err) => CommandError {
                code: "internal",
                message: err.to_string(),
            },
            AccountsError::Waiting(err) => CommandError {
                code: "internal",
                message: err.to_string(),
            },
            err @ AccountsError::KindTaken { .. } => CommandError {
                code: "conflict",
                message: err.to_string(),
            },
        }
    }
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
        crate::credential_sync::emit_credential_set(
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
        crate::credential_sync::emit_credential_set(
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

/// The account form a plugin declares, or `None` when it declares none.
///
/// The frontend renders whatever comes back. It holds no per-adapter knowledge,
/// and gains none when an adapter is added.
///
/// The spec is BUILT in `host_core::account_form`, not here: the mobile bridge
/// needs the same answer, and the two hand-written builders this replaces had
/// drifted in both directions — mobile's omitted `options` and crashed its own
/// form on the FTP and SFTP plugins, and emitted an OAuth field the desktop
/// never sent.
#[tauri::command]
pub fn account_form_spec(
    plugin_manager: State<'_, Arc<PluginManager>>,
    adapter_kind: AdapterKind,
    // The language to render the form's labels in — the UI's, since the person
    // reading them is the one at the keyboard. Absent means English.
    lang: Option<String>,
) -> CommandResult<Option<AccountFormSpec>> {
    Ok(host_core::account_form::account_form_spec(
        &plugin_manager,
        adapter_kind.as_str(),
        lang.as_deref(),
    ))
}

/// Every adapter this build can connect an account for.
///
/// Assembled from the loaded manifests, not from a list in the UI: which
/// adapters exist is decided by which plugins are installed, and the connect
/// picker has no business knowing that in advance. Enabling or disabling a
/// plugin changes the answer on the next call.
///
/// The built-in store is in here too, from its own manifest — see
/// [`host_core::builtin_adapters`]. It is not a plugin and never will be on
/// this path, but that is a fact about how it is CALLED; a caller asking what
/// adapters exist should not have to know it, and both frontends used to.
///
/// The device calendar is still not here: it exists only on the phone
/// platforms and is added by granting an OS permission rather than by being
/// there, so the mobile accounts screen offers it on its own terms.
#[tauri::command]
pub fn list_adapter_kinds(
    plugin_manager: State<'_, Arc<PluginManager>>,
    // The language to name the kinds in. An adapter names its own kinds now
    // (`PluginManifest::kind_names`), so the answer is only as good as the
    // language it was asked in. Absent means English.
    lang: Option<String>,
) -> CommandResult<Vec<plugin_core::AdapterKindInfo>> {
    Ok(host_core::builtin_adapters::all_adapter_kinds(
        plugin_manager.inner(),
        lang.as_deref().unwrap_or(plugin_core::FALLBACK_LANG),
    ))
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

#[derive(Debug, Deserialize)]
pub struct RunAccountActionRequest {
    pub adapter_kind: AdapterKind,
    /// Which declared action. Not a verb the host knows — the adapter named it.
    pub action_key: String,
    /// The form's values so far, keyed by the schema's field keys.
    #[serde(default)]
    pub values: serde_json::Map<String, Value>,
}

/// Run one action a plugin declared on its connect form, and hand back what the
/// form should now contain, keyed by FIELD key.
#[tauri::command]
pub async fn run_account_action(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    request: RunAccountActionRequest,
) -> CommandResult<serde_json::Map<String, Value>> {
    let shared = db.shared();
    let host = accounts(&app, &shared);
    let RunAccountActionRequest {
        adapter_kind,
        action_key,
        values,
    } = &request;
    Ok(host.run_action(adapter_kind, action_key, values).await?)
}

#[derive(Debug, Deserialize)]
pub struct TestAccountRequest {
    pub adapter_kind: AdapterKind,
    /// Set by the EDIT form: a secret field left blank then probes with the
    /// credential stored for this account, so testing a changed URL does not
    /// demand retyping a password the user never lost.
    #[serde(default)]
    pub account_id: Option<String>,
    /// The form's values, keyed by the schema's field keys — the same shape
    /// [`ConnectAccountRequest`] carries, so what is tested is what would be
    /// connected.
    #[serde(default)]
    pub values: serde_json::Map<String, Value>,
}

/// Round-trip the entered credentials without persisting anything.
#[tauri::command]
pub async fn test_account(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    request: TestAccountRequest,
) -> CommandResult<()> {
    let shared = db.shared();
    let host = accounts(&app, &shared);
    let account_id = request.account_id.as_deref();
    Ok(host
        .test(&request.adapter_kind, account_id, &request.values)
        .await?)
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
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    plugin_manager: State<'_, Arc<PluginManager>>,
    refresher: State<'_, Arc<CacheRefresher>>,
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

    // A warm pass only has something to fetch when the account owns containers.
    // A videoconference account owns none, and the catalog calls have a
    // blocking cold path.
    let owns_containers = plugin_manager
        .plugin_for_adapter_kind(created.adapter_kind.as_str())
        .is_some_and(|plugin| plugin.manifest.has_data_family());
    if owns_containers {
        refresher.trigger_account(&created.id);
    }
    Ok(created)
}

/// What an account action refused, by codes the dialogs can act on.
impl From<AccountError> for CommandError {
    fn from(err: AccountError) -> Self {
        let code = match err {
            AccountError::Row(err) => return err.into(),
            // The adapter's own error keeps its kind and its object (a busy provider,
            // decision 273).
            AccountError::Probe(RegistryError::Probe(err)) => return err.into(),
            AccountError::Action(err) => return discover_error_to_command(err),
            AccountError::Probe(_) => "probe_failed",
            AccountError::Setup(AccountSetupError::ClientSecretRequired(_)) => {
                "client_secret_required"
            }
            AccountError::Setup(AccountSetupError::Secret(_)) | AccountError::Adapter(_) => {
                "internal"
            }
            AccountError::Setup(_) => "invalid_input",
            AccountError::Unserved(_) => "unsupported",
            AccountError::SyncTarget => "active_sync_conflict",
            AccountError::Protocol(_) => "protocol",
        };
        CommandError {
            code,
            message: err.to_string(),
        }
    }
}

// google_error_to_command + graph_error_to_command moved into
// the plugins themselves — the OAuth dance now runs plugin-side,
// the typed adapter error enums never cross into the host. The
// plugin's failed interactive_auth phase (a `plugin_sdk::AuthFailure`,
// sent as the error object of plugin ABI 6) flows through
// `interactive_auth_error_to_command` as `code: "auth"`, its text
// behind the `plugin status N:` the plugin manager puts in front;
// one that says more than its kind (a busy token endpoint) as the
// core error it is. The localised German
// "Verbindung abgelehnt" / "Anmeldung hat zu lange gedauert"
// text is gone for now; a follow-up could either re-thread the
// typed enum across the FFI boundary (extending the
// InteractiveAuthError variants) or move the i18n layer onto
// the frontend.

// ---------------------------------------------------------------------------
// §19.11.8 reconnect commands — re-attach credentials to existing
// account rows pulled in via the snapshot's `accounts` section. The
// onboarding wizard ("Konten verbinden") drives these.
// ---------------------------------------------------------------------------

/// Re-attach a password / API token to an account whose keychain slot is empty here, and
/// open it. The onboarding wizard's way for the accounts that type their credential.
#[tauri::command]
pub async fn set_account_secret(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    account_id: String,
    secret: String,
) -> CommandResult<()> {
    Ok(accounts(&app, &db.shared()).set_secret(&account_id, &secret)?)
}

/// Re-run the provider sign-in for an account whose grant expired. The account holds what
/// the first sign-in settled, so this needs no form; `client_secret` is the secret of its
/// own OAuth registration where this device does not have it, asked for after a
/// `client_secret_required`.
#[tauri::command]
pub async fn reconnect_account(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    plugin_manager: State<'_, Arc<PluginManager>>,
    scheduler: State<'_, SchedulerHandle>,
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
        adapter_went(&app, &scheduler);
    }
    renewed?;
    Ok(())
}

/// The Accounts panel's EDIT form: schema-keyed `values` (the connect form's
/// shape) applied to an existing account. The shared implementation inherits
/// blank secret fields from the keychain, carries non-form config keys over,
/// re-registers the live adapter and emits `account.updated` +
/// `credential.set` — see `host_core::account_update`.
#[derive(Debug, Deserialize)]
pub struct UpdateAccountRequest {
    pub account_id: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub values: serde_json::Map<String, Value>,
}

/// What an account's adapter served went with it, as its new settings did not
/// open: the views read their listings again, and its reminders ring no more.
fn adapter_went(app: &tauri::AppHandle, scheduler: &SchedulerHandle) {
    scheduler.accounts_changed();
    crate::event_log::scheduler::broadcast_account_listings(app);
}

#[tauri::command]
pub async fn update_account(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    refresher: State<'_, Arc<CacheRefresher>>,
    scheduler: State<'_, SchedulerHandle>,
    request: UpdateAccountRequest,
) -> CommandResult<()> {
    let shared = db.shared();
    let name = request.display_name.as_deref();
    let updated = accounts(&app, &shared).update(&request.account_id, name, &request.values);
    if updated.is_err() {
        adapter_went(&app, &scheduler);
    }
    updated?;
    // The reminders of the server before go now, not when they are read next.
    scheduler.accounts_changed();
    // New endpoint, new data: refresh so the views reflect the edited account
    // without waiting for the periodic loop. Forced for this account only.
    refresher.trigger_account(&request.account_id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A probe the adapter failed keeps the adapter's kind and its refusal
    /// (decision 273), as its object (stage 2-3d); a failure before the
    /// adapter was asked stays `probe_failed`.
    #[test]
    fn a_busy_probe_keeps_its_refusal() {
        let busy = cal_core::Error::provider_busy(
            cal_core::BusyDetail::TooManyRequests,
            cal_core::BusyReach::Account,
        );
        let probed = |err| CommandError::from(AccountError::Probe(err));
        let err = probed(RegistryError::Probe(busy));
        assert_eq!(err.code, "forbidden");
        let facts: cal_core::WriteError = serde_json::from_str(&err.message).unwrap();
        assert_eq!(facts.refusal, Some(cal_core::WriteRefusal::ProviderBusy));
        let other = probed(RegistryError::Construct("x".into()));
        assert_eq!(other.code, "probe_failed");
    }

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
