//! What the user does with an account: list it, add it, sign in anew, test it, rename it,
//! remove it. Editing one is beside it, in [`crate::account_update`].
//!
//! The surfaces keep how a provider's sign-in runs (a loopback on the desktop, the app's
//! own redirect on the phone) and what they refresh afterwards. Which steps there are, in
//! which order, and what travels to the other devices is here.

use plugin_core::account_schema::{AccountActionEntry, AccountOauth, AccountSchema};
use plugin_core::{DiscoverError, PluginManager};
use serde::Serialize;
use serde_json::{Map, Value};
use sync_core::{AccountPayload, IdPayload, SyncEvent};
use sync_engine::{EventLogWriter, SecretSlot, SecretStore};

use crate::account_local;
use crate::account_setup::{
    choose_oauth_client, missing_own_oauth_client_secret, plan_new_account, repair_slot,
    required_slots, signs_in_with_oauth, AccountSetupError, OauthClient, OauthClientChoice,
};
use crate::account_update::inherit_stored_secrets;
use crate::accounts::{
    create_account, kind_taken, travels_between_devices, Account, AccountsError, AccountsRepo,
    AdapterKind,
};
use crate::builtin_adapters::kind_name_for;
use crate::credential_sync::emit_credential_set;
use crate::db::SharedConn;
use crate::operations::Operations;
use crate::registry::{AdapterRegistry, RegistryError};
use crate::sync_target::selected_account_id;
use crate::user_prefs::UserPrefsRepo;

/// The host's parts an account is made of.
pub struct AccountHost<'a> {
    pub db: &'a SharedConn,
    pub secrets: &'a dyn SecretStore,
    pub plugins: &'a PluginManager,
    pub registry: &'a AdapterRegistry,
    pub event_log: &'a EventLogWriter,
}

/// Why something with an account did not work.
#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    /// The form, the stored row or the keychain.
    #[error(transparent)]
    Setup(#[from] AccountSetupError),
    /// The row itself: gone, not to be removed, or the one its kind allows is there.
    #[error(transparent)]
    Row(#[from] AccountsError),
    /// No loaded plugin has this kind of account, or it does not offer what was asked.
    #[error("{0}")]
    Unserved(String),
    /// This device syncs through it. Stopping someone's sync is a decision for the place
    /// that says "sync".
    #[error(
        "This account is the sync target for this device. Disconnect it in Settings → Sync \
         before deleting it."
    )]
    SyncTarget,
    /// The adapter did not open.
    #[error("adapter registration failed: {0}")]
    Adapter(RegistryError),
    /// The credentials did not pass the test.
    #[error(transparent)]
    Probe(RegistryError),
    /// The action the adapter offers on its form.
    #[error(transparent)]
    Action(DiscoverError),
    /// A provider or a plugin answered something else than was agreed.
    #[error("{0}")]
    Protocol(String),
}

type Result<T> = std::result::Result<T, AccountError>;
type Values = Map<String, Value>;

/// An account as the surfaces list it: the row, and what the loaded plugins say of it.
#[derive(Debug, Serialize)]
pub struct AccountRow {
    #[serde(flatten)]
    pub account: Account,
    /// What the adapter behind this row calls itself, in the language asked for.
    ///
    /// It rides on the ROW rather than being looked up from the adapter-kind listing. The
    /// listing is fetched separately, arrives later than the rows, can fail, and hides
    /// disabled plugins — three ways for a row to be drawn with no name, and a row with no
    /// name reads out its kind string. [`kind_name_for`] reaches the manifest of a disabled
    /// plugin too; only a genuinely uninstalled one is nameless, and that row says so.
    pub kind_name: String,
    /// The compact form, for surfaces listing many accounts at once.
    pub kind_short_name: String,
    /// `false` brings the §20.8 "plugin missing" note that points at the plugins. An
    /// account that needs no plugin is always `true`.
    pub plugin_loaded: bool,
    /// Whether this account can mint meetings. Read from the manifest rather than from a
    /// list of provider names, so an adapter added later is offered as well.
    pub is_videoconference: bool,
}

/// What a provider's sign-in brought.
pub struct SignedIn {
    pub choice: OauthClientChoice,
    /// The plugin's answer: `refresh_token`, `access_token`.
    pub tokens: Value,
}

/// An account whose sign-in is to be done anew.
pub struct Renewal {
    pub account: Account,
    pub plugin_id: String,
    pub schema: AccountSchema,
    /// Its settings, with the client secret of a registration of its own.
    pub values: Values,
    /// Whether that secret is not in this device's keychain yet.
    secret_is_new: bool,
}

impl Renewal {
    pub fn oauth(&self) -> &AccountOauth {
        let oauth = self.schema.oauth.as_ref();
        oauth.expect("only an account that signs in is renewed")
    }

    /// The registration to sign in with, as the account names it.
    /// [`AccountSetupError::ClientSecretRequired`] is the refusal the user can answer.
    pub fn choice(&self) -> std::result::Result<OauthClientChoice, AccountSetupError> {
        chosen_client(self.oauth(), &self.values)
    }
}

/// The registration `values` name for a sign-in, or the build's own.
pub fn chosen_client(
    oauth: &AccountOauth,
    values: &Values,
) -> std::result::Result<OauthClientChoice, AccountSetupError> {
    let secret = oauth.client_secret_field.as_deref();
    choose_oauth_client(
        oauth,
        text(values, &oauth.client_id_field),
        secret.and_then(|field| text(values, field)),
    )
}

/// What a plugin's sign-in is handed: everything the form or the account says, so that
/// Microsoft's tenant and Webex's site arrive, and the registration the host settled on, with
/// whose it is ([`OauthClient::write_source`]). What the values say of either does not
/// outvote it.
pub fn sign_in_args(oauth: &AccountOauth, values: &Values, client: &OauthClient) -> Values {
    let mut args = values.clone();
    // Under the name the schema gave the field and under the protocol's own, so an adapter
    // that calls it something else is understood as well.
    for key in [oauth.client_id_field.as_str(), "client_id"] {
        args.insert(key.to_string(), client.id.clone().into());
    }
    let secret_field = oauth.client_secret_field.as_deref();
    for key in secret_field.into_iter().chain(["client_secret"]) {
        match &client.secret {
            Some(secret) => args.insert(key.to_string(), secret.clone().into()),
            None => args.remove(key),
        };
    }
    client.write_source(&mut args);
    args
}

fn text<'v>(values: &'v Values, key: &str) -> Option<&'v str> {
    values.get(key).and_then(Value::as_str)
}

fn invalid(message: impl Into<String>) -> AccountError {
    AccountSetupError::InvalidInput(message.into()).into()
}

/// The row as it travels: what the other devices write from it is the row the snapshot
/// would have brought. Nothing writes a secret into it any more; those go through the gate
/// of [`crate::credential_sync`]. A row of an earlier build may still name its client secret
/// until the next sign-in (`AdapterRegistry::adopt_legacy_config_secrets`).
impl From<&Account> for AccountPayload {
    fn from(account: &Account) -> Self {
        Self {
            id: account.id.clone(),
            adapter_kind: account.adapter_kind.as_str().to_string(),
            display_name: account.display_name.clone(),
            config_json: account.config_json.clone(),
            created_at: account.created_at.clone(),
            updated_at: account.updated_at.clone(),
        }
    }
}

impl AccountHost<'_> {
    pub(crate) fn repo(&self) -> AccountsRepo<'_> {
        AccountsRepo::new(self.db)
    }

    pub(crate) fn prefs(&self) -> UserPrefsRepo<'_> {
        UserPrefsRepo::new(self.db)
    }

    pub(crate) fn account(&self, id: &str) -> Result<Account> {
        let account = self.repo().get(id)?;
        Ok(account.ok_or_else(|| AccountsError::NotFound(id.to_string()))?)
    }

    /// The plugin that serves accounts of `kind`, and what it asks for.
    pub fn served(&self, kind: &str) -> Result<(String, AccountSchema)> {
        let plugin = self.plugins.plugin_for_adapter_kind(kind).ok_or_else(|| {
            AccountError::Unserved(format!("no plugin serves adapter kind `{kind}`"))
        })?;
        let schema = plugin.manifest.account.clone().ok_or_else(|| {
            AccountError::Unserved("this adapter declares no account schema".into())
        })?;
        Ok((plugin.manifest.id.clone(), schema))
    }

    /// Tells the other devices, unless accounts of this kind stay on the device that made
    /// them ([`travels_between_devices`]).
    fn told(&self, kind: &AdapterKind, event: SyncEvent) {
        if travels_between_devices(self.plugins, kind.as_str()) {
            self.event_log.append(event);
        }
    }

    pub(crate) fn told_changed(&self, account: &Account) {
        let event = SyncEvent::AccountUpdated(account.into());
        self.told(&account.adapter_kind, event);
    }

    fn holds(&self, account_id: &str, slot: SecretSlot) -> bool {
        self.secrets.retrieve(account_id, slot).is_ok()
    }

    pub(crate) fn keeps(
        &self,
        account_id: &str,
        slot: SecretSlot,
        secret: &str,
    ) -> std::result::Result<(), AccountSetupError> {
        self.secrets.store(account_id, slot, secret).map_err(|err| {
            let slot = slot.wire_name();
            AccountSetupError::Secret(format!("failed to store {slot}: {err}"))
        })
    }

    /// Offers a stored secret to the other devices. The gate decides: only with end-to-end
    /// encryption, and never a short-lived access token.
    pub(crate) fn offers(&self, account_id: &str, slot: SecretSlot, secret: &str) {
        emit_credential_set(
            self.event_log,
            self.db,
            self.plugins,
            account_id,
            slot,
            secret,
        );
    }

    // ── the list ───────────────────────────────────────────────────────────

    /// Every account, in the order they were added. `lang` names their adapters; none means
    /// English.
    pub fn rows(&self, lang: Option<&str>) -> Result<Vec<AccountRow>> {
        let accounts = self.repo().list()?.into_iter();
        Ok(accounts.map(|account| self.row(account, lang)).collect())
    }

    /// The accounts this device cannot open for want of a credential (§19.11): after joining
    /// a dataset the rows are there and the keychain is empty.
    ///
    /// What is needed says the ADAPTER: the required secret fields of its schema. A kind no
    /// loaded plugin claims, such as the local store, needs nothing. An account with an
    /// OAuth registration of its own also needs that one's secret, however healthy its
    /// refresh token looks. A keychain that does not answer counts as empty: asking once too
    /// often is better than an account that is silently not connected.
    pub fn rows_without_credentials(&self, lang: Option<&str>) -> Result<Vec<AccountRow>> {
        let accounts = self.repo().list()?.into_iter();
        let lacking = accounts.filter(|account| {
            let Ok((_, schema)) = self.served(account.adapter_kind.as_str()) else {
                return false;
            };
            let holds = |slot| self.holds(&account.id, slot);
            !required_slots(&schema).into_iter().all(holds)
                || missing_own_oauth_client_secret(&schema, &account.config_json, holds)
        });
        Ok(lacking.map(|account| self.row(account, lang)).collect())
    }

    fn row(&self, account: Account, lang: Option<&str>) -> AccountRow {
        let kind = account.adapter_kind.as_str();
        let plugin = self.plugins.plugin_for_adapter_kind(kind);
        let lang = lang.unwrap_or(plugin_core::FALLBACK_LANG);
        let (kind_name, kind_short_name) = kind_name_for(self.plugins, kind, lang);
        let meets = &plugin_core::Capability::Videoconference;
        AccountRow {
            kind_name,
            kind_short_name,
            plugin_loaded: account.adapter_kind.is_host_internal() || plugin.is_some(),
            is_videoconference: plugin.is_some_and(|p| p.manifest.has_capability(meets)),
            account,
        }
    }

    // ── adding one ─────────────────────────────────────────────────────────

    /// Whether an account of `kind` can be added, and with which plugin and schema. Asked
    /// before the sign-in: a kind that allows one account must not run a provider's consent
    /// only to be refused afterwards (decision 183).
    pub fn addable(&self, kind: &AdapterKind) -> Result<(String, AccountSchema)> {
        let served = self.served(kind.as_str())?;
        match kind_taken(self.plugins, &self.repo(), kind.as_str())? {
            Some(existing) => {
                let kind = kind.as_str().to_string();
                Err(AccountsError::KindTaken { kind, existing }.into())
            }
            None => Ok(served),
        }
    }

    /// Adds an account from the values of its form and, where its provider has a sign-in,
    /// what that brought. A failure takes back everything written so far, so the next try
    /// starts clean.
    pub fn connect(
        &self,
        kind: AdapterKind,
        name: &str,
        values: &Values,
        signed_in: Option<SignedIn>,
    ) -> Result<Account> {
        let name = named(name)?;
        let (_, schema) = self.addable(&kind)?;
        let choice = signed_in.as_ref().map(|signed_in| &signed_in.choice);
        let mut plan = plan_new_account(&schema, values, choice)?;
        if let (Some(oauth), Some(signed_in)) = (&schema.oauth, &signed_in) {
            plan.secrets.extend(tokens_of(oauth, &signed_in.tokens)?);
        }

        let repo = self.repo();
        let account = create_account(self.plugins, &repo, kind, name, &plan.config_json)?;
        let id = &account.id;
        let opened = || -> Result<()> {
            let fields: Vec<String> = plan.device_local.keys().cloned().collect();
            account_local::store(&self.prefs(), id, &fields, &plan.device_local)
                .map_err(|err| AccountSetupError::Config(err.to_string()))?;
            for (slot, secret) in &plan.secrets {
                self.keeps(id, *slot, secret)?;
            }
            self.registry
                .register(&account)
                .map_err(AccountError::Adapter)
        };
        if let Err(err) = opened() {
            let _ = self.secrets.delete_all(id);
            let _ = account_local::forget_all(&self.prefs(), id);
            let _ = repo.delete(id);
            return Err(err);
        }
        // Told once it stands. The secrets first, as the account's adapter is opened when
        // the row arrives.
        for (slot, secret) in &plan.secrets {
            self.offers(id, *slot, secret);
        }
        let event = SyncEvent::AccountCreated((&account).into());
        self.told(&account.adapter_kind, event);
        Ok(account)
    }

    // ── its credentials ────────────────────────────────────────────────────

    /// Gives an account the password or token it lacks here, and opens it. Which slot it
    /// goes to is the adapter's own statement, as is whether typing one is the right repair
    /// at all: an account that signs in with its provider is renewed instead.
    pub fn set_secret(&self, account_id: &str, secret: &str) -> Result<()> {
        let account = self.account(account_id)?;
        let kind = account.adapter_kind.as_str();
        let (_, schema) = self.served(kind)?;
        if signs_in_with_oauth(&schema) {
            let message = format!("accounts of kind {kind} sign in through their provider");
            return Err(invalid(message));
        }
        let slot = repair_slot(&schema).ok_or_else(|| {
            invalid(format!(
                "adapter kind {kind} declares no single credential to replace"
            ))
        })?;
        self.keeps(account_id, slot, secret)?;
        self.offers(account_id, slot, secret);
        // Where it does not open, the secret stays: the user need not type it again.
        self.registry
            .register(&account)
            .map_err(AccountError::Adapter)
    }

    /// What a new sign-in of an account starts from: its settings, and the secret of a
    /// registration of its own from the keychain, or `typed` where this device has none. A
    /// second device is that device, as the secret is only where the account was added until
    /// an encrypted sync brings it.
    pub fn renewal(&self, account_id: &str, typed: Option<&str>) -> Result<Renewal> {
        let account = self.account(account_id)?;
        let kind = account.adapter_kind.as_str();
        let (plugin_id, schema) = self.served(kind)?;
        let Some(oauth) = &schema.oauth else {
            let message = format!("account kind {kind} does not sign in through a provider");
            return Err(invalid(message));
        };
        let mut values: Values = serde_json::from_str(&account.config_json)
            .map_err(|err| AccountSetupError::Config(format!("parse account config: {err}")))?;
        let mut secret_is_new = false;
        if let Some(field) = oauth.client_secret_field.as_deref() {
            let typed = typed.map(str::trim).filter(|typed| !typed.is_empty());
            let held = || {
                let slot = SecretSlot::OauthClientSecret;
                self.secrets.retrieve(account_id, slot).ok()
            };
            if let Some(typed) = typed {
                values.insert(field.to_string(), typed.into());
                secret_is_new = true;
            } else if let Some(held) = held() {
                values.insert(field.to_string(), held.into());
            } else {
                // An old row still names it itself, or nobody does.
                secret_is_new = text(&values, field).is_some();
            }
        }
        Ok(Renewal {
            account,
            plugin_id,
            schema,
            values,
            secret_is_new,
        })
    }

    /// Takes over what the new sign-in brought, under the id the account has, so its
    /// calendars, colours and the rest stay. Nothing is written where the provider sent no
    /// token to stay signed in with.
    pub fn renewed(&self, renewal: Renewal, signed_in: &SignedIn) -> Result<Account> {
        let SignedIn { choice, tokens } = signed_in;
        let oauth = renewal.oauth();
        let id = &renewal.account.id;
        let mut secrets = tokens_of(oauth, tokens)?;
        // The secret has just proved right.
        if let (true, Some(secret)) = (renewal.secret_is_new, &choice.client.secret) {
            if choice.persist_secret {
                secrets.push((SecretSlot::OauthClientSecret, secret.clone()));
            }
        }
        for (slot, secret) in &secrets {
            self.keeps(id, *slot, secret)?;
            self.offers(id, *slot, secret);
        }

        // Which registration the account is linked to NOW. Without it an account on the
        // build's own registration is told to sign in again once that has changed, does so,
        // and is told again.
        let mut config = renewal.values.clone();
        config.extend(choice.config.iter().cloned());
        if choice.client.builtin {
            config.remove(&oauth.client_id_field);
        }
        // Never into the row: it goes into the log, in plain text without encryption.
        if let Some(field) = oauth.client_secret_field.as_deref() {
            config.remove(field);
        }
        let config = Value::Object(config).to_string();
        let account = self.repo().set_config(id, &config, Some(&renewal.schema))?;
        // Told before the adapter opens: the row is written either way, and the devices
        // must not differ over an adapter that did not open here.
        self.told_changed(&account);
        self.registry
            .register(&account)
            .map_err(AccountError::Adapter)?;
        Ok(account)
    }

    // ── the form's helpers ─────────────────────────────────────────────────

    /// Tries what was entered, without keeping it. Split as [`Self::connect`] splits it, so
    /// testing and connecting cannot disagree about a field. With `account_id` a secret left
    /// blank is the stored one: testing a changed address needs no password typed again.
    pub async fn test(
        &self,
        kind: &AdapterKind,
        account_id: Option<&str>,
        values: &Values,
    ) -> Result<()> {
        let (_, schema) = self.served(kind.as_str())?;
        let values = match account_id {
            Some(id) => inherit_stored_secrets(self.secrets, id, &schema, values)?.0,
            None => values.clone(),
        };
        // No registration: a test never signs in.
        let plan = plan_new_account(&schema, &values, None)?;
        // One credential at most reaches a test; no adapter has asked for more.
        let secret = plan.secrets.first().map(|(_, value)| value.as_str());
        let config = plan.probe_config_json();
        let probe = self.registry.probe_account(kind, &config, secret);
        probe.await.map_err(AccountError::Probe)
    }

    /// Runs one action the adapter offers on its form, such as Exchange's Autodiscover, and
    /// returns what it fills in, by field. What it did not find is absent, so nothing the
    /// user typed is blanked.
    ///
    /// The manifest names the entry point, the fields that must be filled first, and how
    /// fields and results are paired; nothing here knows what the action is.
    pub async fn run_action(
        &self,
        kind: &AdapterKind,
        action_key: &str,
        values: &Values,
    ) -> Result<Values> {
        let (plugin_id, schema) = self.served(kind.as_str())?;
        let action = schema
            .action(action_key)
            .ok_or_else(|| AccountError::Unserved("this adapter declares no such action".into()))?;
        // The form checks this too, to spare a round trip.
        for needed in &action.requires {
            if text(values, &needed.field).is_none_or(|text| text.trim().is_empty()) {
                return Err(invalid(needed.message.clone()));
            }
        }
        let inputs = action.inputs.iter();
        let args: Values = inputs
            .filter_map(|(arg, field)| Some((arg.clone(), values.get(field)?.clone())))
            .collect();
        let answer = match action.entry {
            AccountActionEntry::Discover => {
                let args = Value::Object(args).to_string();
                let asked = self.plugins.discover(&plugin_id, &args);
                asked.await.map_err(AccountError::Action)?
            }
        };
        let answer: Values = serde_json::from_slice(&answer).map_err(|err| {
            AccountError::Protocol(format!("the plugin's answer was not a JSON object: {err}"))
        })?;
        let fills = action.fills.iter();
        Ok(fills
            .filter_map(|(field, result)| Some((field.clone(), answer.get(result)?.clone())))
            .collect())
    }

    // ── the row ────────────────────────────────────────────────────────────

    /// Gives an account another name, also the local one.
    pub fn rename(&self, account_id: &str, name: &str) -> Result<Account> {
        let account = self.repo().rename(account_id, named(name)?)?;
        self.told_changed(&account);
        Ok(account)
    }

    /// Removes an account with everything this device holds of it. Its deletion travels.
    pub fn delete(&self, account_id: &str, operations: &Operations) -> Result<()> {
        // The row says whether the deletion travels, so it is read before it goes.
        let kind = self.account(account_id)?.adapter_kind;
        let prefs = self.prefs();
        // The device would go on syncing into it, and after the next start not at all.
        if selected_account_id(&prefs).as_deref() == Some(account_id) {
            return Err(AccountError::SyncTarget);
        }
        self.repo().delete(account_id)?;
        // Nothing else would ever clear these: another device that deletes the account
        // cannot tell this one where its key file was.
        let _ = account_local::forget_all(&prefs, account_id);
        self.registry.unregister(account_id);
        operations.account_gone();
        if let Err(err) = self.secrets.delete_all(account_id) {
            tracing::warn!(?err, account_id, "secrets cleanup failed");
        }
        let id = account_id.to_string();
        self.told(&kind, SyncEvent::AccountDeleted(IdPayload { id }));
        Ok(())
    }
}

fn named(name: &str) -> Result<&str> {
    match name.trim() {
        "" => Err(invalid("Account name must not be empty.")),
        name => Ok(name),
    }
}

/// The credentials a sign-in brought. The refresh token is the one that lasts; an access
/// token is kept only where the plugin asks to be handed one.
fn tokens_of(oauth: &AccountOauth, tokens: &Value) -> Result<Vec<(SecretSlot, String)>> {
    let token = |name: &str| {
        let token = tokens.get(name).and_then(Value::as_str).map(str::trim);
        token.filter(|token| !token.is_empty()).map(str::to_string)
    };
    let mut kept = Vec::new();
    if oauth.refresh_token_field.is_some() {
        let refresh = token("refresh_token").ok_or_else(|| {
            let message = "the provider returned no refresh token — the account could not be \
                           kept signed in";
            AccountError::Protocol(message.into())
        })?;
        kept.push((SecretSlot::RefreshToken, refresh));
    }
    if oauth.access_token_field.is_some() {
        kept.extend(token("access_token").map(|access| (SecretSlot::AccessToken, access)));
    }
    Ok(kept)
}

#[cfg(test)]
#[path = "account_host_tests.rs"]
mod tests;
