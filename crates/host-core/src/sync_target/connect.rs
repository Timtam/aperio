//! Writing down where this device syncs: as an account row, its
//! device-local half, keychain entries under that row's id, and a pointer
//! saying this device syncs through it.
//!
//! A user fills in the connect form, the host probes it, and only then does
//! [`connect`] write anything. [`disconnect`] undoes it. [`preview_adapter`]
//! opens the same form without writing, for the onboarding question of
//! whether a dataset is already there.
//!
//! ## One record
//!
//! The pointer is the only thing that starts a sync on this device. A pointer
//! at a missing row refuses rather than recovering, so once [`disconnect`] has
//! removed the row or the pointer, no configuration on this device can produce
//! an adapter. Before August a device kept its target in twenty
//! `sync.adapter.*` preferences and seven keychain pseudo-accounts. Nothing
//! reads those any more, and nothing here writes or deletes them.
//!
//! ## What deliberately does not move
//!
//! The end-to-end encryption key (`SECRET_ACCOUNT_E2E`) and its flag. They
//! belong to the DATASET and to this device's posture towards it, not to the
//! place the dataset is kept; the reasoning is in [`super::from_account`].
//! It matters most in [`disconnect`]: disconnecting from a target is not a
//! decision to throw away the key that makes the data readable, and the
//! ordinary "delete the account, delete its secrets" sweep would have taken it.
//!
//! Host-key pins stay keyed by `host:port`. A user who already confirmed a
//! server's fingerprint must not be asked again because Aperio changed how it
//! models the target.
//!
//! ## No event is emitted
//!
//! A sync-only plugin's account does not travel
//! (`accounts::travels_between_devices` says so), and nothing here takes an
//! emitter, so there is nothing to call. One leftover does travel: an
//! August `local_folder` row is the built-in store's, which holds calendars too.
//! Letting go of it deletes it on this device alone, as it always did.

use std::sync::Arc;

use plugin_core::account_schema::AccountSchema;
use serde_json::{Map, Value};
use sync_core::SyncAdapter;
use sync_engine::{SecretError, SecretSlot, SecretStore};

use super::from_account::{
    select_account, selected_account_id, selected_account_id_result, SyncPlugins,
};
use super::kinds::{name_of, new_place, removed_on_release};
use crate::account_setup::{choose_oauth_client, host_slot, plan_new_account};
use crate::accounts::{Account, AccountsError, AccountsRepo, AdapterKind};
use crate::registry::HostKeyPins;
use crate::user_prefs::UserPrefsRepo;

/// Why the choice could not be written down.
///
/// Strings rather than the underlying error types: both hosts turn this
/// straight into their own wire error, and nothing downstream matches on the
/// cause.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    /// The dataset cannot be put at such a place before there is an account for it (see
    /// `sync_target::kinds`). Refused before anything is written.
    #[error("no dataset goes to a new place of the kind `{0}`")]
    NoNewPlace(String),
    /// No loaded plugin declares the kind, so nothing can say which of the
    /// form's values are secret and which stay on this device.
    #[error("no loaded plugin serves `{0}`")]
    NoPlugin(String),
    /// The form does not describe an account this build can open.
    #[error("{0}")]
    Invalid(String),
    #[error("preferences: {0}")]
    Prefs(String),
    #[error("accounts: {0}")]
    Accounts(String),
    #[error("keychain: {0}")]
    Secret(String),
    /// The protocol pins host keys and this device has not confirmed one for
    /// this host. A step in the flow rather than a fault: the frontend answers
    /// it with the fingerprint dialog.
    #[error("the host key for {host_port} has not been confirmed on this device")]
    HostKeyNotTrusted { host_port: String },
    /// The plugin refused the config it was handed.
    #[error("{0}")]
    PluginRefused(String),
}

fn prefs_err(err: impl std::fmt::Display) -> ConnectError {
    ConnectError::Prefs(err.to_string())
}

fn accounts_err(err: impl std::fmt::Display) -> ConnectError {
    ConnectError::Accounts(err.to_string())
}

fn secret_err(err: impl std::fmt::Display) -> ConnectError {
    ConnectError::Secret(err.to_string())
}

/// One form value as the text it will be stored as, or `None` for absent and
/// blank.
///
/// Numbers arrive as JSON numbers from one host and as strings from the other —
/// a port is `2222` or `"2222"` depending on which frontend asked — and both
/// mean the same thing.
pub(super) fn text_of(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Open an adapter from what the user just typed, WITHOUT writing anything
/// down.
///
/// The onboarding flow needs this and [`connect`] cannot give it. Setting up a
/// target from the settings is one decision — this is the target, use it — and
/// the row can be written as soon as the probe passes. Joining a dataset is
/// two: reach the target, see whether a dataset is already there, and only
/// then choose between adopting it and starting a fresh one. The first half
/// has to happen against a live adapter that nothing has committed to.
///
/// Everything provider-specific still comes from the schema, so the wizard
/// stops needing a form per backend — which is the point. It splits the values
/// exactly as [`connect`] does, through the same `plan_new_account`, and then
/// puts the secrets back under their own field names rather than fetching them
/// from a keychain they are not in yet.
pub fn preview_adapter(
    plugins: &dyn SyncPlugins,
    pins: &dyn HostKeyPins,
    kind: &str,
    values: &Map<String, Value>,
) -> Result<Arc<dyn SyncAdapter>, ConnectError> {
    let kind = kind.trim();
    new_place(plugins, kind)?;
    let (plugin_id, schema) = plugins
        .resolve(kind)
        .ok_or_else(|| ConnectError::NoPlugin(kind.to_string()))?;
    let mut config_json = described_config(&schema, values)?.to_string();
    if let Some(pin) = schema.host_key_pin.as_ref() {
        config_json = super::from_account::merge_pin_for_preview(&config_json, pin, pins)
            .map_err(|host_port| ConnectError::HostKeyNotTrusted { host_port })?;
    }

    plugins
        .open(&plugin_id, config_json)
        .map_err(ConnectError::PluginRefused)
}

/// The host and the port of the server the form names, as the adapter would be opened with
/// them. None where its protocol pins no host key.
pub(super) fn described_server(
    plugins: &dyn SyncPlugins,
    kind: &str,
    values: &Map<String, Value>,
) -> Result<Option<(String, String)>, ConnectError> {
    let schema = plugins.resolve(kind).map(|(_, schema)| schema);
    let Some((schema, pin)) = schema.and_then(|it| it.host_key_pin.clone().map(|pin| (it, pin)))
    else {
        return Ok(None);
    };
    let config = described_config(&schema, values)?;
    let text = |field: &str| text_of(config.get(field)).unwrap_or_default();
    Ok(Some((text(&pin.host_field), text(&pin.port_field))))
}

/// The whole config of the account the form describes, its secrets included.
fn described_config(
    schema: &AccountSchema,
    fields: &Map<String, Value>,
) -> Result<Value, ConnectError> {
    let oauth = match schema.oauth.as_ref() {
        Some(oauth) => Some(
            choose_oauth_client(
                oauth,
                fields.get(&oauth.client_id_field).and_then(Value::as_str),
                oauth
                    .client_secret_field
                    .as_deref()
                    .and_then(|key| fields.get(key))
                    .and_then(Value::as_str),
            )
            .map_err(|err| ConnectError::Invalid(err.to_string()))?,
        ),
        None => None,
    };

    let plan = plan_new_account(schema, fields, oauth.as_ref())
        .map_err(|err| ConnectError::Invalid(err.to_string()))?;

    // `probe_config_json` merges this device's half back in; the secrets are
    // still only in the plan, so they go in here under the keys the schema
    // gave them. On the committed path the keychain does this, which is why
    // that path has no equivalent line.
    let mut config: Value = serde_json::from_str(&plan.probe_config_json())
        .map_err(|err| ConnectError::Invalid(err.to_string()))?;
    let obj = config
        .as_object_mut()
        .ok_or_else(|| ConnectError::Invalid("config is not a JSON object".into()))?;
    for field in &schema.fields {
        let Some(slot) = field.secret_slot.map(host_slot) else {
            continue;
        };
        if let Some((_, value)) = plan.secrets.iter().find(|(s, _)| *s == slot) {
            obj.insert(field.key.clone(), Value::String(value.clone()));
        }
    }
    Ok(config)
}

/// Connect this device to a target, and make the account row its record.
///
/// `values` is the connect form, keyed by the plugin's own field names
/// (`remote_root`, `url`, `host`, `password`, …): both hosts' schema forms
/// send exactly those. `kind` is the account kind; what `sync_target::kinds` takes for no
/// new place is refused.
///
/// ## The order of the writes, and why it is that order
///
/// The row, then this device's half, then the credentials, then the pointer,
/// then the row this device moved off is let go. Callers run their probe and
/// their `orchestrator.configure` BEFORE this, so nothing here can be reached
/// by a target that was rejected.
///
/// - The pointer comes after everything the row needs, because a pointer at a
///   half-written account is worse than no pointer at all: it refuses at the
///   next start-up and offers nothing in its place.
/// - Letting go of the previous account is last, because a spare row in a
///   list is a smaller thing to leave behind than a device with no target at
///   all.
pub fn connect(
    prefs: &UserPrefsRepo<'_>,
    accounts: &AccountsRepo<'_>,
    secrets: &dyn SecretStore,
    plugins: &dyn SyncPlugins,
    kind: &str,
    values: &Map<String, Value>,
) -> Result<String, ConnectError> {
    let kind = kind.trim();
    let manifest = new_place(plugins, kind)?;
    // Everything provider-specific comes from here: which values are secret and
    // which slot each lives in, which stay on this device, which are required.
    // This function knows none of it.
    let (_, schema) = plugins
        .resolve(kind)
        .ok_or_else(|| ConnectError::NoPlugin(kind.to_string()))?;

    // The row this device syncs through today, if any. Read through the
    // fallible twin: a database that will not say whether this device has
    // chosen must not be answered for, because "nobody chose" would create a
    // second account and leave the first one unreferenced.
    let previous = match selected_account_id_result(prefs).map_err(prefs_err)? {
        Some(id) => accounts.get(&id).map_err(accounts_err)?,
        None => None,
    };
    // Reusable only when it is the same kind. A WebDAV row is not an SFTP row
    // with different fields — most obviously its keychain entries are the WebDAV
    // server's, and inheriting them below would authenticate against the new
    // host with the old host's password.
    let current = previous
        .as_ref()
        .filter(|account| account.adapter_kind == kind);

    // The form, with the credentials it left out filled in below.
    let mut fields = values.clone();

    // Whether this is the SAME target with an edited credential, or a different
    // one that merely speaks the same protocol.
    //
    // The distinction decides whether a stored password may be inherited below,
    // and getting it wrong sends the old server's credential to the new one at
    // probe time. Same kind is not enough: two WebDAV servers are the same kind.
    //
    // The test is that no non-secret value changed. It is deliberately blunt —
    // editing a folder path on the same server also costs a retyped password —
    // because the alternative is the host deciding which fields identify a
    // server, and that is exactly the per-adapter knowledge this layer does not
    // have. Erring toward "you changed where this goes, so say the password
    // again" is the safe direction.
    let same_target = current.is_some_and(|account| {
        let stored: Map<String, Value> = serde_json::from_str(&account.config_json)
            .ok()
            .and_then(|v: Value| v.as_object().cloned())
            .unwrap_or_default();
        let local = crate::account_local::load(
            prefs,
            &account.id,
            &schema
                .fields
                .iter()
                .filter(|f| f.device_local && !f.is_secret())
                .map(|f| f.key.clone())
                .collect::<Vec<_>>(),
        );
        schema
            .fields
            .iter()
            .filter(|f| !f.is_secret())
            .all(|field| {
                // A value the form left blank says nothing either way: an optional
                // field nobody filled in is not a change.
                match text_of(fields.get(&field.key)) {
                    None => true,
                    Some(entered) => {
                        let held = local.get(&field.key).or_else(|| stored.get(&field.key));
                        match held {
                            Some(Value::String(s)) => s.trim() == entered,
                            Some(Value::Number(n)) => n.to_string() == entered,
                            Some(Value::Bool(b)) => b.to_string() == entered,
                            _ => false,
                        }
                    }
                }
            })
    });

    // "Edit the host without retyping the password." A credential the form left
    // out is the one already stored, and the plan below has to SEE it —
    // otherwise it refuses a required field the user never lost, and an OAuth
    // pair with half a value refuses too.
    //
    // Seeing it is all it does. These slots are recorded so nothing writes them
    // back: the plan trims every text value it takes, and a credential is not
    // text to be tidied — some generators emit passwords with a trailing space,
    // they survive a paste, and they match only in their exact form. The value
    // is already where it belongs: on the row this call rewrites.
    let mut inherited: Vec<SecretSlot> = Vec::new();
    for field in &schema.fields {
        let Some(slot) = field.secret_slot.map(host_slot) else {
            continue;
        };
        if text_of(fields.get(&field.key)).is_some() {
            continue;
        }
        if !same_target {
            continue;
        }
        if let Some(held) = held_credential(secrets, current, slot)? {
            inherited.push(slot);
            fields.insert(field.key.clone(), Value::String(held));
        }
    }

    // The OAuth client pair is settled by the posture rather than by the loop
    // below, so a schema that declares one has to be asked. Skipping this does
    // not merely lose the choice — `plan_new_account` leaves BOTH fields out of
    // the row entirely when no choice is passed, and the account comes back
    // without a client id.
    let oauth = match schema.oauth.as_ref() {
        Some(oauth) => Some(
            choose_oauth_client(
                oauth,
                fields.get(&oauth.client_id_field).and_then(Value::as_str),
                oauth
                    .client_secret_field
                    .as_deref()
                    .and_then(|key| fields.get(key))
                    .and_then(Value::as_str),
            )
            .map_err(|err| ConnectError::Invalid(err.to_string()))?,
        ),
        None => None,
    };

    // The same split every other account goes through, rather than a second
    // implementation of it: a value that landed in `config_json` when the
    // schema calls it device-local would travel to every other device, and one
    // that landed in this device's store when the schema does not would be
    // missing on every other device.
    let plan = plan_new_account(&schema, &fields, oauth.as_ref())
        .map_err(|err| ConnectError::Invalid(err.to_string()))?;

    // The built-in store is one row that already exists — created at bootstrap,
    // never deleted, and the one every calendar without a provider hangs off.
    // Choosing it as the storage must not mint a second one, and must not touch
    // its name or its config: the only thing the form carries for it is the
    // folder, which is device-local and written below like any other.
    let builtin = AdapterKind::new(kind)
        .is_host_internal()
        .then(|| accounts.get(kind))
        .transpose()
        .map_err(accounts_err)?
        .flatten();
    let account = match builtin {
        Some(existing) => existing,
        None => match current {
            // An edit of the target this device already syncs through. The row
            // keeps its id — its credentials and its device-local half are keyed by
            // that.
            //
            // It keeps its NAME only while it is the same target: a name the user
            // changed must survive a password edit, but a row now pointing at a
            // different server must not go on announcing the old one. That name is
            // what the sync panel reads back, so leaving it would have shown one
            // host while uploading to another.
            Some(existing) if same_target => accounts
                .set_config(&existing.id, &plan.config_json, Some(&schema))
                .map_err(accounts_err)?,
            Some(existing) => {
                // The row is reused — its id is what the device-local half and the
                // keychain entries are keyed by — but it now describes a DIFFERENT
                // server, so every credential on it belongs to the old one. Not
                // inheriting them into the form was only half the job: they would
                // still be sitting in the keychain under this id, and `init_config`
                // reads them from there at open time. So the new host would have
                // been handed the old host's password anyway, by a different route.
                for field in &schema.fields {
                    if let Some(slot) = field.secret_slot.map(host_slot) {
                        let _ = secrets.delete(&existing.id, slot);
                    }
                }
                let renamed = accounts
                    .set_config(&existing.id, &plan.config_json, Some(&schema))
                    .map_err(accounts_err)?;
                accounts
                    .rename(&renamed.id, &name_of(&manifest, kind, values))
                    .map_err(accounts_err)?
            }
            None => {
                let name = name_of(&manifest, kind, values);
                // The rule every door that creates accounts follows
                // (`accounts::create_account`), asked through the host.
                if plugins.single_instance(kind) {
                    accounts.create_sole(AdapterKind::new(kind), &name, &plan.config_json)
                } else {
                    accounts.create(AdapterKind::new(kind), &name, &plan.config_json)
                }
                .map_err(accounts_err)?
            }
        },
    };

    // Every device-local field the schema declares, so one the form left out is
    // actively cleared rather than surviving from the target before it — a
    // stale SSH key path that a later switch back to key auth would resurrect
    // as if the user had re-entered it.
    let local_fields: Vec<String> = schema
        .fields
        .iter()
        .filter(|field| field.device_local && !field.is_secret())
        .map(|field| field.key.clone())
        .collect();
    crate::account_local::store(prefs, &account.id, &local_fields, &plan.device_local)
        .map_err(prefs_err)?;

    for (slot, value) in &plan.secrets {
        if inherited.contains(slot) {
            continue;
        }
        secrets
            .store(&account.id, *slot, value)
            .map_err(secret_err)?;
    }

    select_account(prefs, Some(&account.id)).map_err(prefs_err)?;

    // A switch through this form leaves ONE target, not two: the row this
    // device moved off is let go by the rule in [`removed_on_release`]. Any
    // row other than the one written above: two rows of one kind are still
    // two rows (the August migration wrote a second `local` row per folder
    // device). Choosing another account in the sync screen's picker
    // (`select_account`) only moves the pointer.
    if let Some(old) = previous.filter(|old| old.id != account.id) {
        release(prefs, accounts, secrets, plugins, &old)?;
    }

    Ok(account.id)
}

/// Stop syncing through the account this device points at.
///
/// The row is let go by the rule in `removed_on_release`: a row that holds
/// the target and nothing else is deleted with its credentials and its
/// device-local half; any other row is left exactly as it is. That covers the
/// built-in store, whose folder stays for the next time it is chosen, and an
/// account that also holds the user's calendars, such as a Google account.
/// The encryption key and its flag stay either way.
///
/// The pointer is cleared LAST, because it is what names the row. A failure
/// before it leaves a pointer at a row that is gone or half cleared, which
/// refuses at start-up rather than syncing; calling this again finishes the
/// job.
pub fn disconnect(
    prefs: &UserPrefsRepo<'_>,
    accounts: &AccountsRepo<'_>,
    secrets: &dyn SecretStore,
    plugins: &dyn SyncPlugins,
) -> Result<(), ConnectError> {
    let Some(id) = selected_account_id_result(prefs).map_err(prefs_err)? else {
        return Ok(());
    };
    match accounts.get(&id).map_err(accounts_err)? {
        Some(account) => release(prefs, accounts, secrets, plugins, &account)?,
        // A pointer at a row that is already gone is the state an interrupted
        // disconnect leaves. What it held under that id is unreachable and
        // goes too.
        None => {
            secrets.delete_all(&id).map_err(secret_err)?;
            crate::account_local::forget_all(prefs, &id).map_err(prefs_err)?;
        }
    }
    select_account(prefs, None).map_err(prefs_err)?;
    Ok(())
}

/// Let go of a row this device no longer syncs through.
///
/// The row goes first: once it is gone the pointer at it refuses, so a failure
/// in what follows leaves values nothing can reach, never a working target.
fn release(
    prefs: &UserPrefsRepo<'_>,
    accounts: &AccountsRepo<'_>,
    secrets: &dyn SecretStore,
    plugins: &dyn SyncPlugins,
    account: &Account,
) -> Result<(), ConnectError> {
    if !removed_on_release(plugins, account) {
        return Ok(());
    }
    match accounts.delete(&account.id) {
        Ok(()) | Err(AccountsError::NotFound(_)) => {}
        Err(err) => return Err(accounts_err(err)),
    }
    secrets.delete_all(&account.id).map_err(secret_err)?;
    crate::account_local::forget_all(prefs, &account.id).map_err(prefs_err)?;
    Ok(())
}

/// What this device syncs through, for the sync panel's card.
///
/// Any row the pointer names, whatever its kind: the sync screen can choose an
/// account added for its calendars, and a device syncing through it must still
/// show the card and its Disconnect button. `None` when this device points at
/// nothing, or at a row that is gone; the panel then says nothing rather than
/// something wrong.
pub fn summary(
    prefs: &UserPrefsRepo<'_>,
    accounts: &AccountsRepo<'_>,
    plugins: &dyn SyncPlugins,
) -> Option<SyncTargetSummary> {
    let id = selected_account_id(prefs)?;
    let account = accounts.get(&id).ok().flatten()?;
    Some(SyncTargetSummary {
        removes_account: removed_on_release(plugins, &account),
        account_id: account.id,
        display_name: account.display_name,
    })
}

/// The account this device syncs through, as the sync panel shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncTargetSummary {
    /// The id beside the name: the panel marks this row in a list of the accounts that
    /// could hold the dataset, and two may carry the same name.
    pub account_id: String,
    /// The account's display name rather than a re-assembled
    /// `user@host:port/path`. It is derived from the target when the account
    /// is created and the user can change it afterwards, so two SFTP targets
    /// on one server do not read as one string repeated twice.
    pub display_name: String,
    /// Whether [`disconnect`] deletes the account, so the question before it
    /// can say so. False for the built-in store and for an account that holds
    /// more than the sync.
    pub removes_account: bool,
}

/// The credential a connect form left out: what the row this device already
/// syncs through holds.
///
/// A keychain that will not answer is an error rather than an absent value:
/// the row is the record this call is about to rewrite, and treating "cannot
/// read" as "not set" would drop a credential the user still has whenever the
/// keystore is locked or busy.
fn held_credential(
    secrets: &dyn SecretStore,
    current: Option<&Account>,
    slot: SecretSlot,
) -> Result<Option<String>, ConnectError> {
    let Some(account) = current else {
        return Ok(None);
    };
    match secrets.retrieve(&account.id, slot) {
        Ok(value) => Ok(Some(value).filter(|value| !value.is_empty())),
        Err(SecretError::NotFound) => Ok(None),
        Err(err) => Err(secret_err(err)),
    }
}

#[cfg(test)]
mod tests {
    use plugin_core::account_schema::AccountSchema;
    use plugin_core::manifest::PluginManifest;
    use std::sync::Arc;
    use sync_core::SyncAdapter;

    use sync_engine::test_support::FakeSecrets;

    use super::*;
    use crate::db::DbHandle;
    use crate::sync_target::SECRET_ACCOUNT_E2E;

    /// The samples, which open nothing here.
    struct Plugins;

    impl SyncPlugins for Plugins {
        fn resolve(&self, adapter_kind: &str) -> Option<(String, AccountSchema)> {
            let manifest = self.manifest(adapter_kind)?;
            Some((manifest.id, manifest.account?))
        }
        fn manifest(&self, adapter_kind: &str) -> Option<PluginManifest> {
            // The folder of this device belongs to the built-in store.
            let host = PluginManifest::from_bytes(adapter_local::MANIFEST).unwrap();
            let samples = sample_plugins::ALL.iter().map(|it| it().manifest());
            let mut all = samples.map(sample_plugins::manifest).chain([host]);
            all.find(|it| {
                let mut kinds = it.adapter_kind.iter().chain(&it.adopts_adapter_kinds);
                kinds.any(|kind| kind == adapter_kind)
            })
        }
        fn open(
            &self,
            _plugin_id: &str,
            _config_json: String,
        ) -> Result<Arc<dyn SyncAdapter>, String> {
            Err("no test here opens an adapter".into())
        }
    }

    fn values(pairs: &[(&str, &str)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), Value::String((*v).to_string())))
            .collect()
    }

    fn storage_form() -> Map<String, Value> {
        values(&[
            ("url", "https://cloud.example.test/dav/aperio/"),
            ("user", "anna"),
            ("password", "hunter2"),
        ])
    }

    struct NoPins;
    impl HostKeyPins for NoPins {
        fn peek(&self, _host_port: &str) -> Option<String> {
            None
        }
    }

    struct Fixture {
        db: DbHandle,
        secrets: FakeSecrets,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                db: DbHandle::open_in_memory().unwrap(),
                secrets: FakeSecrets::default(),
            }
        }
    }

    /// The whole point, in one test: what connect leaves behind is a row, its
    /// credential under the row's id, and a pointer.
    #[test]
    fn connect_writes_a_row_a_secret_and_a_pointer() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);

        let id = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &storage_form(),
        )
        .expect("a complete form connects");

        let account = accounts.get(&id).unwrap().expect("the row exists");
        assert_eq!(account.adapter_kind, "storage");
        assert_eq!(account.display_name, "cloud.example.test");
        let config: Value = serde_json::from_str(&account.config_json).unwrap();
        assert_eq!(
            config.get("url").and_then(Value::as_str),
            Some("https://cloud.example.test/dav/aperio/"),
        );
        assert!(
            !account.config_json.contains("hunter2"),
            "config_json is appended to the event log in the clear: {}",
            account.config_json,
        );
        assert_eq!(
            f.secrets.retrieve(&id, SecretSlot::Password).ok(),
            Some("hunter2".to_string()),
        );
        assert_eq!(selected_account_id(&prefs).as_deref(), Some(id.as_str()));
    }

    /// Refused before anything is written: a kind that keeps no dataset, one that has to be
    /// signed in to on a page, and one its adapter took over from another.
    #[test]
    fn what_is_no_new_place_is_refused_and_writes_nothing() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        let before = accounts.list().unwrap().len();

        for kind in ["server", "suite", "suitedrive", "nobody"] {
            let form = storage_form();
            let written = connect(&prefs, &accounts, &f.secrets, &Plugins, kind, &form);
            let previewed = preview_adapter(&Plugins, &NoPins, kind, &form);
            for err in [written.err(), previewed.err()] {
                let refused = matches!(&err, Some(ConnectError::NoNewPlace(it)) if it == kind);
                assert!(refused, "{kind}: {err:?}");
            }
        }
        assert_eq!(accounts.list().unwrap().len(), before);
        assert_eq!(selected_account_id(&prefs), None);
    }

    /// The hosts probe before they call this, and a probe that says no must
    /// leave the working setup exactly as it was — including on the second
    /// connect, where a rejected edit must not disturb the row already there.
    #[test]
    fn a_connect_that_never_happens_leaves_the_previous_setup_untouched() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);

        let first = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &storage_form(),
        )
        .unwrap();

        // What a rejected probe means: the host returns before it reaches this
        // module at all. Nothing may have changed.
        let before = accounts.get(&first).unwrap().unwrap();
        assert_eq!(selected_account_id(&prefs).as_deref(), Some(first.as_str()));

        // And a form this module itself refuses — an empty required URL —
        // changes nothing either.
        let err = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &values(&[("url", "  "), ("user", "someone-else")]),
        )
        .expect_err("a blank required field must refuse");
        assert!(err.to_string().contains("url"), "{err}");

        let after = accounts.get(&first).unwrap().unwrap();
        assert_eq!(after.config_json, before.config_json);
        assert_eq!(accounts.list().unwrap().len(), 2, "local plus this one");
        assert_eq!(selected_account_id(&prefs).as_deref(), Some(first.as_str()));
        assert_eq!(
            f.secrets.retrieve(&first, SecretSlot::Password).ok(),
            Some("hunter2".to_string()),
        );
    }

    /// Nothing a restore path could find: not the row, not its credential, not
    /// the pointer.
    #[test]
    fn disconnect_leaves_nothing_that_could_bring_the_target_back() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        let id = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &storage_form(),
        )
        .unwrap();

        disconnect(&prefs, &accounts, &f.secrets, &Plugins).expect("disconnects");

        assert_eq!(selected_account_id(&prefs), None);
        assert_eq!(accounts.get(&id).unwrap().map(|a| a.id), None);
        assert!(
            f.secrets.retrieve(&id, SecretSlot::Password).is_err(),
            "the row's credential outlived the row",
        );
    }

    /// The built-in store as the target: the row every calendar without a
    /// provider hangs off. Deleting it is refused, and that refusal used to
    /// stop the whole disconnect, so the pointer survived and the next launch
    /// resumed the sync. Only the pointer goes now. The folder stays, because
    /// only the sync form can set one, and choosing the store again picks up
    /// where it left off.
    #[test]
    fn disconnecting_the_built_in_store_keeps_it_and_its_folder() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        let id = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "local",
            &values(&[("remote_root", "/srv/aperio")]),
        )
        .unwrap();
        assert_eq!(id, "local", "the folder is the built-in row's own");
        assert_eq!(
            summary(&prefs, &accounts, &Plugins).map(|s| s.removes_account),
            Some(false),
        );

        disconnect(&prefs, &accounts, &f.secrets, &Plugins).expect("disconnects");

        assert_eq!(selected_account_id(&prefs), None);
        assert!(
            accounts.get("local").unwrap().is_some(),
            "the built-in store went"
        );
        assert_eq!(
            crate::account_local::load(&prefs, "local", &["remote_root".to_string()])
                .get("remote_root")
                .and_then(Value::as_str),
            Some("/srv/aperio"),
            "the folder went with the pointer",
        );
    }

    /// A row the August migration wrote for a folder device: a second row the
    /// built-in store serves, under the store's kind or its old one. It holds
    /// the folder and nothing else, so letting go of it deletes it like any
    /// other sync-only row.
    #[test]
    fn disconnecting_a_folder_row_from_the_august_migration_deletes_it() {
        for kind in ["local", "local_folder"] {
            let f = Fixture::new();
            let shared = f.db.shared();
            let prefs = UserPrefsRepo::new(&shared);
            let accounts = AccountsRepo::new(&shared);
            let row = accounts
                .create(AdapterKind::new(kind), "aperio", "{}")
                .unwrap();
            crate::account_local::store(
                &prefs,
                &row.id,
                &["remote_root".to_string()],
                &values(&[("remote_root", "/srv/aperio")]),
            )
            .unwrap();
            select_account(&prefs, Some(&row.id)).unwrap();
            assert_eq!(
                summary(&prefs, &accounts, &Plugins).map(|s| s.removes_account),
                Some(true),
                "{kind}",
            );

            disconnect(&prefs, &accounts, &f.secrets, &Plugins).expect("disconnects");

            assert_eq!(selected_account_id(&prefs), None, "{kind}");
            assert!(
                accounts.get(&row.id).unwrap().is_none(),
                "{kind}: the row stayed"
            );
            assert!(
                crate::account_local::load(&prefs, &row.id, &["remote_root".to_string()])
                    .is_empty(),
                "{kind}: the folder outlived its row",
            );
            assert!(
                accounts.get("local").unwrap().is_some(),
                "{kind}: the built-in store went"
            );
        }
    }

    /// The same device choosing the built-in store in the form writes the
    /// folder onto the built-in row, and the August row it pointed at before
    /// goes. Same kind, different row: comparing kinds would have kept it.
    #[test]
    fn choosing_the_built_in_store_lets_go_of_the_august_folder_row() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        let august = accounts
            .create(AdapterKind::new("local"), "aperio", "{}")
            .unwrap();
        select_account(&prefs, Some(&august.id)).unwrap();

        let id = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "local",
            &values(&[("remote_root", "/srv/aperio")]),
        )
        .unwrap();

        assert_eq!(id, "local");
        assert_eq!(selected_account_id(&prefs).as_deref(), Some("local"));
        assert!(
            accounts.get(&august.id).unwrap().is_none(),
            "the August row stayed beside the built-in store",
        );
    }

    /// An account the sync screen chose that also holds the user's calendars.
    /// Stopping the sync must not delete it: the row going would take its
    /// calendars, task lists and contacts with it, and its sign-in too.
    ///
    /// `googledrive` too: the Google adapter serves such a row as a Google
    /// account, and after a reconnect it holds calendars like any other.
    #[test]
    fn disconnecting_an_account_that_holds_more_than_the_sync_keeps_it() {
        for kind in ["suite", "suitedrive"] {
            keeps_an_account_that_holds_more(kind);
        }
    }

    fn keeps_an_account_that_holds_more(kind: &str) {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        let google = accounts
            .create(AdapterKind::new(kind), "anna@example.test", "{}")
            .unwrap();
        f.secrets
            .store(&google.id, SecretSlot::RefreshToken, "r3fresh")
            .unwrap();
        crate::account_local::store(
            &prefs,
            &google.id,
            &["calendar_color".to_string()],
            &values(&[("calendar_color", "blue")]),
        )
        .unwrap();
        select_account(&prefs, Some(&google.id)).unwrap();
        assert_eq!(
            summary(&prefs, &accounts, &Plugins),
            Some(SyncTargetSummary {
                account_id: google.id.clone(),
                display_name: "anna@example.test".to_string(),
                removes_account: false,
            }),
            "{kind}: a device syncing through it shows the card and its Disconnect",
        );

        disconnect(&prefs, &accounts, &f.secrets, &Plugins).expect("disconnects");

        assert_eq!(selected_account_id(&prefs), None, "{kind}");
        assert!(
            accounts.get(&google.id).unwrap().is_some(),
            "{kind}: the account went"
        );
        assert_eq!(
            f.secrets
                .retrieve(&google.id, SecretSlot::RefreshToken)
                .ok(),
            Some("r3fresh".to_string()),
            "{kind}",
        );
        assert!(
            !crate::account_local::load(&prefs, &google.id, &["calendar_color".to_string()])
                .is_empty(),
            "{kind}: the account's own device-local half went",
        );
    }

    /// The key is not a property of the target, and the ordinary
    /// delete-the-account sweep would have taken it. Losing it means losing the
    /// ability to rejoin the dataset at all.
    #[test]
    fn disconnect_keeps_the_encryption_key_and_its_flag() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        f.secrets
            .store(
                SECRET_ACCOUNT_E2E,
                SecretSlot::SyncEncryptionKey,
                "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            )
            .unwrap();
        prefs
            .set(sync_engine::whitelist::PREF_E2E_ENABLED, "true")
            .unwrap();
        connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &storage_form(),
        )
        .unwrap();

        disconnect(&prefs, &accounts, &f.secrets, &Plugins).unwrap();

        assert_eq!(
            f.secrets
                .retrieve(SECRET_ACCOUNT_E2E, SecretSlot::SyncEncryptionKey)
                .ok(),
            Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_string()),
        );
        assert_eq!(
            prefs
                .get(sync_engine::whitelist::PREF_E2E_ENABLED)
                .unwrap()
                .as_deref(),
            Some("true"),
        );
    }

    /// One target per device. Switching backends replaces the row rather than
    /// collecting them, and the pointer names the one that is left.
    #[test]
    fn switching_kinds_leaves_exactly_one_account_and_one_pointer() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);

        let storage = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &storage_form(),
        )
        .unwrap();
        // The pin that schema demands is not this module's business — it is
        // read when the adapter is OPENED, not when the choice is written.
        let vault = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "vault",
            &values(&[
                ("host", "backup.example.test"),
                ("port", "22"),
                ("user", "anna"),
                ("path", "/srv/aperio"),
                ("auth_method", "key"),
                ("key_path", "/home/anna/.ssh/id_ed25519"),
                ("key_passphrase", "keypass"),
            ]),
        )
        .unwrap();

        assert_ne!(storage, vault);
        let sync_accounts: Vec<String> = accounts
            .list()
            .unwrap()
            .into_iter()
            .filter(|a| !a.adapter_kind.is_host_internal())
            .map(|a| a.id)
            .collect();
        assert_eq!(sync_accounts, vec![vault.clone()]);
        assert_eq!(selected_account_id(&prefs).as_deref(), Some(vault.as_str()));
        assert!(
            f.secrets.retrieve(&storage, SecretSlot::Password).is_err(),
            "the target the user left kept a live credential",
        );
    }

    /// The same rule on a switch: moving the sync off an account that also
    /// holds calendars moves the pointer and leaves the account alone.
    #[test]
    fn switching_away_from_an_account_that_holds_more_keeps_it() {
        for kind in ["suite", "suitedrive"] {
            switches_away_keeping(kind);
        }
    }

    fn switches_away_keeping(kind: &str) {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        let google = accounts
            .create(AdapterKind::new(kind), "anna@example.test", "{}")
            .unwrap();
        f.secrets
            .store(&google.id, SecretSlot::RefreshToken, "r3fresh")
            .unwrap();
        select_account(&prefs, Some(&google.id)).unwrap();

        let storage = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &storage_form(),
        )
        .unwrap();

        assert_eq!(
            selected_account_id(&prefs).as_deref(),
            Some(storage.as_str()),
            "{kind}",
        );
        assert!(
            accounts.get(&google.id).unwrap().is_some(),
            "{kind}: the account went"
        );
        assert_eq!(
            f.secrets
                .retrieve(&google.id, SecretSlot::RefreshToken)
                .ok(),
            Some("r3fresh".to_string()),
            "{kind}",
        );
    }

    /// Each value lands where the plugin's schema puts it: the folder in this
    /// device's half, Dropbox's base path in the row, its client secret in the
    /// keychain. The forms send the plugin's own keys, and a value under any
    /// other key is not an error anywhere (no plugin sets
    /// `deny_unknown_fields`); it is a field that silently takes its default.
    #[test]
    fn a_form_value_lands_where_the_schema_puts_it() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);

        let id = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "local",
            &values(&[("remote_root", "/srv/aperio")]),
        )
        .unwrap();
        // The local folder's one field is device-local, so the row that travels
        // carries nothing at all.
        assert_eq!(accounts.get(&id).unwrap().unwrap().config_json, "{}");
        assert_eq!(
            crate::account_local::load(&prefs, &id, &["remote_root".to_string()])
                .get("remote_root")
                .and_then(Value::as_str),
            Some("/srv/aperio"),
        );
    }

    /// A URL-only edit keeps the password. The credential the form leaves out
    /// is the one the row already holds.
    #[test]
    fn an_edit_that_omits_the_password_keeps_the_stored_one() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);

        let first = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &storage_form(),
        )
        .unwrap();
        let again = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            // The SAME target, password omitted. Changing the URL as well is
            // what this test used to do, and it is exactly the case the
            // inheritance rule now refuses — the stored credential belongs to
            // the server that was there before.
            &values(&[
                ("url", "https://cloud.example.test/dav/aperio/"),
                ("user", "anna"),
            ]),
        )
        .unwrap();

        assert_eq!(first, again, "an edit of the same target keeps the row");
        assert_eq!(
            f.secrets.retrieve(&again, SecretSlot::Password).ok(),
            Some("hunter2".to_string()),
        );
        let config: Value =
            serde_json::from_str(&accounts.get(&again).unwrap().unwrap().config_json).unwrap();
        assert_eq!(
            config.get("url").and_then(Value::as_str),
            Some("https://cloud.example.test/dav/aperio/"),
        );
    }

    /// The samples again, where the password of a storage is one of the required fields.
    struct Strict;

    impl SyncPlugins for Strict {
        fn resolve(&self, adapter_kind: &str) -> Option<(String, AccountSchema)> {
            let manifest = self.manifest(adapter_kind)?;
            Some((manifest.id, manifest.account?))
        }
        fn manifest(&self, adapter_kind: &str) -> Option<PluginManifest> {
            let mut manifest = Plugins.manifest(adapter_kind)?;
            let mut fields = manifest.account.as_mut()?.fields.iter_mut();
            fields.find(|field| field.key == "password")?.required = true;
            Some(manifest)
        }
        fn open(&self, id: &str, config: String) -> Result<Arc<dyn SyncAdapter>, String> {
            Plugins.open(id, config)
        }
    }

    /// Where the password is a required field, the same edit has to inherit it, or the plan
    /// refuses a field the user never lost.
    #[test]
    fn a_required_credential_is_inherited_rather_than_demanded_again() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        let form = storage_form();
        let id = connect(&prefs, &accounts, &f.secrets, &Strict, "storage", &form).unwrap();

        let again = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Strict,
            "storage",
            // Same host, same everything, password omitted — the case the
            // inheritance exists for. Another address instead would be a
            // different server, and the stored password is not its.
            &values(&[
                ("url", "https://cloud.example.test/dav/aperio/"),
                ("user", "anna"),
            ]),
        )
        .expect("an omitted password is the stored one, not a missing required field");
        assert_eq!(id, again);
        assert_eq!(
            f.secrets.retrieve(&again, SecretSlot::Password).ok(),
            Some("hunter2".to_string()),
        );
    }

    /// A credential the form did not carry is never rewritten, and therefore
    /// never tidied.
    ///
    /// Some generators emit passwords with a trailing space and they survive a
    /// paste. Trimming one on an edit that never touched it turns a working
    /// target into an authentication failure against what looks like the right
    /// password, and the form's own values ARE trimmed, so routing the
    /// inherited one through the same split would have done exactly that.
    #[test]
    fn an_inherited_credential_stays_byte_for_byte() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        let id = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &storage_form(),
        )
        .unwrap();
        // What a padded password looks like once it is stored: the form trims,
        // so it can only be there from a paste into an older build or the
        // keychain itself.
        f.secrets
            .store(&id, SecretSlot::Password, " hunter2 ")
            .unwrap();

        let again = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &values(&[
                ("url", "https://cloud.example.test/dav/aperio/"),
                ("user", "anna"),
            ]),
        )
        .unwrap();

        assert_eq!(id, again);
        assert_eq!(
            f.secrets.retrieve(&id, SecretSlot::Password).ok(),
            Some(" hunter2 ".to_string()),
        );
    }

    /// The port is a JSON number in the row: the plugins declare `u16`, serde
    /// will not coerce `"21"`, and the whole init config fails with it.
    #[test]
    fn a_port_is_a_number_in_the_row() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        let id = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "vault",
            &values(&[
                ("host", "backup.example.test"),
                ("port", "2121"),
                ("user", "anna"),
                ("path", "/srv/aperio"),
                ("password", "hunter2"),
            ]),
        )
        .unwrap();
        let config: Value =
            serde_json::from_str(&accounts.get(&id).unwrap().unwrap().config_json).unwrap();
        assert_eq!(config["port"], serde_json::json!(2121));
    }

    /// The card names the row the pointer names, and says whether disconnecting
    /// removes it. A pointer at a row that is gone reads like no pointer: the
    /// panel says nothing rather than something wrong.
    #[test]
    fn the_summary_names_the_chosen_row_or_nothing() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);

        assert_eq!(summary(&prefs, &accounts, &Plugins), None);

        let id = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &storage_form(),
        )
        .unwrap();
        assert_eq!(
            summary(&prefs, &accounts, &Plugins),
            Some(SyncTargetSummary {
                account_id: id.clone(),
                display_name: "cloud.example.test".to_string(),
                removes_account: true,
            }),
        );

        accounts.delete(&id).unwrap();
        assert_eq!(summary(&prefs, &accounts, &Plugins), None);
    }

    /// The key passphrase and the password are two slots on one row.
    /// Sharing one would make the second write win and the value come back
    /// under both names.
    #[test]
    fn a_key_passphrase_does_not_become_a_password() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);

        let id = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "vault",
            &values(&[
                ("host", "backup.example.test"),
                ("port", "22"),
                ("user", "anna"),
                ("path", "/srv/aperio"),
                ("auth_method", "key"),
                ("key_path", "/home/anna/.ssh/id_ed25519"),
                ("password", "pw"),
                ("key_passphrase", "keypass"),
            ]),
        )
        .unwrap();

        assert_eq!(
            f.secrets
                .retrieve(&id, SecretSlot::Password)
                .ok()
                .as_deref(),
            Some("pw"),
        );
        assert_eq!(
            f.secrets
                .retrieve(&id, SecretSlot::KeyPassphrase)
                .ok()
                .as_deref(),
            Some("keypass"),
        );
        // And the two device-local answers stayed off the row that travels.
        let config: Value =
            serde_json::from_str(&accounts.get(&id).unwrap().unwrap().config_json).unwrap();
        assert!(config.get("key_path").is_none(), "{config}");
        assert!(config.get("auth_method").is_none(), "{config}");
    }

    /// The one that would have sent a password to a server it does not belong
    /// to.
    ///
    /// Editing only the credential keeps the stored one visible to the plan, so
    /// "change the password without retyping the URL" still works. Pointing at
    /// a DIFFERENT server of the same kind must not: the row's keychain entry
    /// is the old host's, and inheriting it means the probe authenticates
    /// against the new host with the old host's password.
    #[test]
    fn a_different_server_of_the_same_kind_does_not_inherit_the_password() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);

        let first = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &values(&[
                ("url", "https://one.example.test/dav/"),
                ("user", "anna"),
                ("password", "first-secret"),
            ]),
        )
        .expect("first connect");

        // Same kind, same user, DIFFERENT host, password left blank.
        connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &values(&[("url", "https://two.example.test/dav/"), ("user", "anna")]),
        )
        .expect("WebDAV allows an anonymous target, so this connects");

        // Not inherited into the form, AND not left sitting in the keychain
        // under the reused row id — `init_config` would have read it back and
        // handed the new host the old host's password by a different route.
        assert!(
            f.secrets.retrieve(&first, SecretSlot::Password).is_err(),
            "the previous server's password survived a change of target",
        );
    }

    /// The behaviour the narrowing must not cost: same target, new password,
    /// nothing else retyped.
    #[test]
    fn the_same_target_still_takes_a_new_password_alone() {
        let f = Fixture::new();
        let shared = f.db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);

        let first = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &values(&[
                ("url", "https://one.example.test/dav/"),
                ("user", "anna"),
                ("password", "old"),
            ]),
        )
        .expect("first connect");

        let again = connect(
            &prefs,
            &accounts,
            &f.secrets,
            &Plugins,
            "storage",
            &values(&[
                ("url", "https://one.example.test/dav/"),
                ("user", "anna"),
                ("password", "new"),
            ]),
        )
        .expect("same target, new password");

        assert_eq!(first, again, "the row is reused, not replaced");
        assert_eq!(
            f.secrets.retrieve(&again, SecretSlot::Password).unwrap(),
            "new",
        );
    }
}
