//! Accounts: listing, connecting, signing in, editing and removing them.
//!
//! No adapter is named here. Each declares its form and its sign-in in its own
//! `plugin.json`, and `host_core::account_host` carries that out.

use std::collections::BTreeSet;

use cal_core::message::{key, Message};
use cal_core::outcome::Outcome;
use host_core::account_form::{account_form_spec, AccountFormSpec};
use host_core::account_host::{chosen_client, AccountError, AccountRow, SignedIn};
use host_core::account_setup::{OauthClient, OauthClientChoice};
use host_core::accounts::{Account, AccountsRepo, AdapterKind};
use host_core::builtin_adapters::{all_adapter_kinds, device_adapter_kind_info};
use host_core::container_actions::named;
use plugin_core::account_schema::AccountOauth;
use plugin_core::{AdapterKindInfo, FALLBACK_LANG};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { AccountCalls, host;
    /// Every account, in the order they were added, each with what its adapter
    /// calls itself in `lang` (English without one).
    Read list_accounts(lang: Option<String>) -> Vec<AccountRow> =
        host.accounts(&host.db.shared()).rows(lang.as_deref());
    /// The accounts whose password or token is not on this device: expired, or
    /// brought by the sync without it. As `list_accounts` names them.
    Read list_accounts_missing_credentials(lang: Option<String>) -> Vec<AccountRow> =
        host.accounts(&host.db.shared()).rows_without_credentials(lang.as_deref());
    /// Every kind of account this build has an adapter for, named in `lang`.
    Short list_adapter_kinds(lang: Option<String>) -> Vec<AdapterKindInfo> =
        Ok::<_, HostError>(host.adapter_kinds(lang.as_deref().unwrap_or(FALLBACK_LANG)));
    /// The form that connects an account of this kind, labelled in `lang`;
    /// `null` for a kind that has none.
    Short account_form_spec(adapter_kind: String, lang: Option<String>) -> Option<AccountFormSpec> =
        Ok::<_, HostError>(account_form_spec(&host.plugin_manager, &adapter_kind, lang.as_deref()));
    /// Try what the form holds, without keeping anything.
    Slow test_account(request: AccountForm) -> () =
        host.accounts(&host.db.shared())
            .test(&request.adapter_kind.into(), request.account_id.as_deref(), &request.values.0)
            .await;
    /// Do what a button of the form offers, and answer the values the form then
    /// holds, by field. A field it found nothing for is left out.
    Slow run_account_action(request: AccountAction) -> FormValues =
        host.accounts(&host.db.shared())
            .run_action(&request.adapter_kind.into(), &request.action_key, &request.values.0)
            .await
            .map(FormValues);
    /// The page to sign in at, for an account of this kind with these values.
    /// Kept nowhere here: `connect_account` takes `pkce_verifier` and `state`
    /// back from the caller.
    Short begin_account_oauth(adapter_kind: String, values: FormValues) -> SignInPage =
        host.begin_oauth(&adapter_kind, &values).await;
    /// Add an account, and exchange what came back from its sign-in page first,
    /// where it has one: a code that is no longer good leaves nothing behind.
    Slow connect_account(request: NewAccount) -> Account = host.connect_account(request).await;
    /// Save an account's form. A password field left empty keeps the one there is.
    Slow update_account(account_id: String, display_name: String, values: FormValues) -> Account =
        host.update_account(&account_id, &display_name, &values);
    Short rename_account(id: String, new_name: String) -> Outcome =
        host.rename_account(&id, &new_name);
    /// Close an account and forget its password. The local one cannot go, nor
    /// the one this device syncs through.
    Short delete_account(id: String) -> () =
        host.delete_account(&id);
    /// Enter the password or token of an account again, for one that does not
    /// sign in on a page.
    Short set_account_secret(account_id: String, secret: String) -> () =
        host.set_secret(&account_id, &secret);
    /// The page to sign in at again. `client_secret_required` where the account
    /// has a registration of its own that this device knows nothing of.
    Short begin_account_reconnect(account_id: String) -> SignInPage =
        host.begin_reconnect(&account_id).await;
    /// Finish signing in again: the account keeps its id, and with it its
    /// calendars and colours. `client_secret` answers `client_secret_required`.
    Slow complete_account_reconnect(
        account_id: String,
        redirect: Redirect,
        client_secret: Option<String>,
    ) -> Account =
        host.complete_reconnect(&account_id, redirect, client_secret.as_deref()).await;
}

/// What a form holds, by its fields' keys: text, or whether a box is ticked.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FormValues(
    #[cfg_attr(feature = "ts-export", ts(type = "Record<string, string | boolean>"))]
    pub  serde_json::Map<String, Value>,
);

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountForm {
    pub adapter_kind: String,
    /// The account the form edits: a password field left empty is then tried
    /// with the one it has.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub account_id: Option<String>,
    #[serde(default)]
    pub values: FormValues,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountAction {
    pub adapter_kind: String,
    /// Which button, by the key its adapter gave it.
    pub action_key: String,
    #[serde(default)]
    pub values: FormValues,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct NewAccount {
    pub adapter_kind: String,
    pub display_name: String,
    #[serde(default)]
    pub values: FormValues,
    /// For an account that signs in on a page.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub redirect: Option<Redirect>,
}

/// Where to sign in, and what the caller hands back once it has.
#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SignInPage {
    pub authorize_url: String,
    pub pkce_verifier: String,
    pub state: String,
}

/// What came back from the provider's page, and what the caller sent it with.
#[derive(Debug, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Redirect {
    pub code: String,
    pub pkce_verifier: String,
    pub state: String,
    /// The state the page came back with: another one is somebody else's answer.
    pub returned_state: String,
}

impl Host {
    fn adapter_kinds(&self, lang: &str) -> Vec<AdapterKindInfo> {
        let mut kinds = all_adapter_kinds(&self.plugin_manager, lang);
        // The device's own store is a kind only where there is one. Whether to
        // OFFER it is the frontend's question, but an account that is there
        // needs its name either way.
        if self.device_provider().is_some() {
            kinds.push(device_adapter_kind_info(lang));
            kinds.sort_by(|a, b| a.kind.cmp(&b.kind));
        }
        kinds
    }

    fn rename_account(&self, id: &str, name: &str) -> HostResult<Outcome> {
        let name = match named(name) {
            Ok(name) => name,
            Err(missing) => return Ok(missing),
        };
        let shared = self.db.shared();
        let known = AccountsRepo::new(&shared).list()?;
        if known
            .iter()
            .any(|one| one.id == id && one.display_name == name)
        {
            return Ok(Outcome::whole(Message::default()));
        }
        self.accounts(&shared).rename(id, name)?;
        // What fails there is told by its name.
        self.tell_failures();
        let said = key("dialogs.accounts.renamed").with("name", name);
        Ok(Outcome::whole(said))
    }

    fn update_account(&self, id: &str, name: &str, values: &FormValues) -> HostResult<Account> {
        let updated = self
            .accounts(&self.db.shared())
            .update(id, Some(name), &values.0);
        if updated.is_err() {
            // New settings its adapter does not open with take the calendars
            // it had along.
            self.accounts_changed();
        }
        let updated = updated?;
        // What rings of the server before goes now, not when it would next be
        // read.
        self.notice.accounts_changed();
        self.read_anew(&updated);
        Ok(updated)
    }

    fn delete_account(&self, id: &str) -> HostResult<()> {
        self.accounts(&self.db.shared())
            .delete(id, &self.operations)?;
        self.notice.accounts_changed();
        Ok(())
    }

    fn set_secret(&self, id: &str, secret: &str) -> HostResult<()> {
        let shared = self.db.shared();
        self.accounts(&shared).set_secret(id, secret)?;
        if let Some(account) = AccountsRepo::new(&shared).get(id)? {
            self.read_anew(&account);
        }
        Ok(())
    }

    /// Read an account that was added or changed at once: storing a password
    /// asks no provider, so what could not be read before would stay said until
    /// the next pass, and a password that is still wrong would look right. One
    /// that has no calendars, lists or address books has nothing to read.
    pub fn read_anew(&self, account: &Account) {
        let plugin = self
            .plugin_manager
            .plugin_for_adapter_kind(account.adapter_kind.as_str());
        if plugin.is_some_and(|plugin| plugin.manifest.has_data_family()) {
            self.refresh_accounts(BTreeSet::from([account.id.clone()]));
        }
    }

    async fn begin_oauth(&self, kind: &str, values: &FormValues) -> HostResult<SignInPage> {
        let shared = self.db.shared();
        let (plugin_id, schema) = self.accounts(&shared).served(kind)?;
        let Some(oauth) = schema.oauth.as_ref() else {
            return Err(HostError::invalid(
                "this adapter does not sign in on a page",
            ));
        };
        let choice = chosen_client(oauth, &values.0)?;
        let args = auth_args(oauth, &values.0, &choice.client, "authorize", &[]);
        self.sign_in(&plugin_id, &args).await
    }

    async fn begin_reconnect(&self, account_id: &str) -> HostResult<SignInPage> {
        let shared = self.db.shared();
        let renewal = self.accounts(&shared).renewal(account_id, None)?;
        let (oauth, values) = (renewal.oauth(), &renewal.values);
        let client = match renewal.choice() {
            Ok(choice) => choice.client,
            // The secret is asked for once somebody signed in; its page needs
            // only the id.
            Err(refused) => match values.get(&oauth.client_id_field).and_then(Value::as_str) {
                Some(id) if !id.trim().is_empty() => OauthClient {
                    id: id.trim().to_string(),
                    secret: None,
                    // An id in the row is one the user brought: the build's
                    // own registration is never written there.
                    builtin: false,
                },
                _ => {
                    return Err(HostError::new(
                        "client_secret_required",
                        refused.to_string(),
                    ))
                }
            },
        };
        let args = auth_args(oauth, values, &client, "authorize", &[]);
        self.sign_in(&renewal.plugin_id, &args).await
    }

    async fn complete_reconnect(
        &self,
        account_id: &str,
        redirect: Redirect,
        client_secret: Option<&str>,
    ) -> HostResult<Account> {
        let shared = self.db.shared();
        let host = self.accounts(&shared);
        let renewal = host.renewal(account_id, client_secret)?;
        let choice = renewal.choice()?;
        let signed_in = self
            .exchanged(
                &renewal.plugin_id,
                renewal.oauth(),
                &renewal.values,
                choice,
                redirect,
            )
            .await?;
        let renewed = host.renewed(renewal, &signed_in);
        if let Err(AccountError::Adapter(_)) = &renewed {
            self.accounts_changed();
        }
        let renewed = renewed?;
        self.read_anew(&renewed);
        Ok(renewed)
    }

    async fn connect_account(&self, new: NewAccount) -> HostResult<Account> {
        let shared = self.db.shared();
        let host = self.accounts(&shared);
        let kind = AdapterKind::new(new.adapter_kind);
        let values = &new.values.0;
        let (plugin_id, schema) = host.addable(&kind)?;
        let signed_in = match &schema.oauth {
            Some(oauth) => {
                let choice = chosen_client(oauth, values)?;
                let redirect = new.redirect.unwrap_or_default();
                Some(
                    self.exchanged(&plugin_id, oauth, values, choice, redirect)
                        .await?,
                )
            }
            None => None,
        };
        let connected = host.connect(kind, &new.display_name, values, signed_in)?;
        self.read_anew(&connected);
        Ok(connected)
    }

    /// The second half of a sign-in: the code from the page for tokens.
    async fn exchanged(
        &self,
        plugin_id: &str,
        oauth: &AccountOauth,
        values: &serde_json::Map<String, Value>,
        choice: OauthClientChoice,
        redirect: Redirect,
    ) -> HostResult<SignedIn> {
        let extra = [
            ("code", redirect.code),
            ("pkce_verifier", redirect.pkce_verifier),
            ("state", redirect.state),
            ("returned_state", redirect.returned_state),
        ];
        let args = auth_args(oauth, values, &choice.client, "exchange", &extra);
        let tokens = self.sign_in(plugin_id, &args).await?;
        Ok(SignedIn { choice, tokens })
    }

    /// One phase of a plugin's sign-in, and its answer.
    async fn sign_in<T: serde::de::DeserializeOwned>(
        &self,
        plugin_id: &str,
        args: &Value,
    ) -> HostResult<T> {
        let answer = self
            .plugin_manager
            .interactive_auth(plugin_id, &args.to_string())
            .await?;
        serde_json::from_slice(&answer).map_err(|err| {
            HostError::new(
                "protocol",
                format!("{plugin_id} answered no sign-in: {err}"),
            )
        })
    }
}

/// What a plugin's sign-in is called with: the form's values, the registration
/// to sign in with, and the phase.
pub(crate) fn auth_args(
    oauth: &AccountOauth,
    values: &serde_json::Map<String, Value>,
    client: &OauthClient,
    phase: &str,
    extra: &[(&str, String)],
) -> Value {
    let mut args = values.clone();
    // Under the name the SCHEMA gave the field, and under the protocol's
    // own, so an adapter that calls it something else is still understood.
    for key in [oauth.client_id_field.as_str(), "client_id"] {
        args.insert(key.to_string(), client.id.clone().into());
    }
    let secret = client.secret.clone().map_or(Value::Null, Value::String);
    if let Some(field) = oauth.client_secret_field.as_deref() {
        args.insert(field.to_string(), secret.clone());
    }
    args.insert("client_secret".to_string(), secret);
    client.write_source(&mut args);
    args.insert("phase".to_string(), phase.into());
    args.insert(
        "redirect_uri".to_string(),
        oauth.app_redirect_uri.clone().into(),
    );
    for (key, value) in extra {
        args.insert((*key).to_string(), value.clone().into());
    }
    Value::Object(args)
}
