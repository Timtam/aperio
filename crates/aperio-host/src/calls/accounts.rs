//! Accounts: listing, connecting, signing in, editing and removing them.
//!
//! No adapter is named here. Each declares its form and its sign-in in its own
//! `plugin.json`, and `host_core::account_host` carries that out.

use std::collections::BTreeSet;

use cal_core::message::{key, Message};
use cal_core::outcome::{Outcome, Stands};
use cal_core::question::{Said, Step};
use host_core::account_actions::{
    AccountActionDone, AccountActions, AccountDone, AccountToSave, PRIVACY_NOTICE_READ,
};
use host_core::account_form::{AccountForm, AccountFormOn};
use host_core::account_host::{chosen_client, AccountError, AccountRow, SignedIn};
use host_core::account_setup::{AccountSetupError, OauthClient, OauthClientChoice};
use host_core::accounts::{Account, AccountsRepo};
use host_core::builtin_adapters::{all_adapter_kinds, device_adapter_kind_info};
use host_core::container_actions::named;
use host_core::db::SharedConn;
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
    /// The form of an account, ready to be shown and labelled in `lang`; `null`
    /// where no adapter here serves it.
    Read account_form(form: AccountFormOn, lang: Option<String>) -> Option<AccountForm> =
        host.account_actions(&host.db.shared(), lang.as_deref()).form(&form);
    /// Why the form cannot be taken as it is; `null` where it can. For whoever signs in
    /// by itself, before it opens the provider's page.
    Read account_refused(save: AccountToSave, lang: Option<String>) -> Option<Message> =
        Ok::<_, HostError>(host.account_actions(&host.db.shared(), lang.as_deref()).refused(&save));
    /// Try what the form holds, without keeping anything.
    Slow test_account(save: AccountToSave, lang: Option<String>) -> Outcome =
        Ok::<_, HostError>(host.account_actions(&host.db.shared(), lang.as_deref())
            .test(&save)
            .await);
    /// Do what a button of the form offers, and answer the values the form then
    /// holds, by field.
    Slow run_account_action(
        save: AccountToSave,
        action_key: String,
        lang: Option<String>,
    ) -> AccountActionDone =
        Ok::<_, HostError>(host.account_actions(&host.db.shared(), lang.as_deref())
            .run_action(&save, &action_key)
            .await);
    /// Save an account's form, or add one that signs in nowhere. A password left empty
    /// keeps the one there is.
    Slow save_account(save: AccountToSave, lang: Option<String>) -> AccountDone =
        Ok::<_, HostError>(host.save_account(&save, lang.as_deref()));
    /// The page to sign in at. Kept nowhere here: `finish_sign_in` takes `pkce_verifier`
    /// and `state` back from the caller.
    Short begin_sign_in(to: SignInTo, lang: Option<String>) -> SignInStep =
        Ok::<_, HostError>(host.begin_sign_in(&to, lang.as_deref()).await);
    /// Exchange what came back from that page: a code that is no longer good leaves
    /// nothing behind. An account that signs in again keeps its id, and with it its
    /// calendars and colours.
    Slow finish_sign_in(to: SignInTo, redirect: Redirect, lang: Option<String>) -> AccountDone =
        Ok::<_, HostError>(host.finish_sign_in(&to, &redirect, lang.as_deref()).await);
    /// What to say of an account the caller signed in by itself. `is_new`: it was added.
    Read account_signed_in(account_id: String, is_new: bool, lang: Option<String>) -> AccountDone =
        host.signed_in(&account_id, is_new, lang.as_deref());
    Short rename_account(id: String, new_name: String) -> Outcome =
        host.rename_account(&id, &new_name);
    /// Close an account and forget its password, once you said so. The local one cannot
    /// go, nor the one this device syncs through.
    Short delete_account(account_id: String, said: Said) -> Step<Outcome> =
        Ok::<_, HostError>(host.delete_account(&account_id, &said));
    /// Enter the password or token of an account again, for one that does not
    /// sign in on a page.
    Short set_account_secret(
        account_id: String,
        secret: String,
        lang: Option<String>,
    ) -> AccountDone =
        Ok::<_, HostError>(host.set_secret(&account_id, &secret, lang.as_deref()));
    /// The notice about contacts was read: it is not shown again.
    Short close_privacy_notice() -> () = host.set_pref(PRIVACY_NOTICE_READ.to_owned(), Some("true".into()));
}

/// Whom to sign in.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum SignInTo {
    /// An account to be added.
    Add { save: AccountToSave },
    /// One that is there.
    Renew {
        account_id: String,
        /// The secret of a registration of its own, where this device was asked for it.
        client_secret: Option<String>,
    },
}

/// Where a sign-in goes on.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "step", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum SignInStep {
    /// Open this page, and hand over what comes back from it.
    Open(SignInPage),
    /// Nothing is opened: it is refused before.
    Done(AccountDone),
}

/// Where to sign in, and what the caller hands back once it has.
#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SignInPage {
    pub authorize_url: String,
    pub pkce_verifier: String,
    pub state: String,
}

/// What came back from the provider's page, and what it was opened with.
#[derive(Debug, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Redirect {
    /// The address it came back to; none where it was closed before.
    pub url: Option<String>,
    pub pkce_verifier: String,
    pub state: String,
}

impl Redirect {
    /// The code, and the state it came with: another one is somebody else's answer.
    fn answer(&self) -> Result<(String, String), AccountError> {
        let url = self.url.as_deref().ok_or(AccountError::Cancelled)?;
        let url = url::Url::parse(url).map_err(|_| AccountError::NoCode)?;
        let named = |name: &str| {
            let mut pairs = url.query_pairs();
            pairs
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
        };
        match named("error").as_deref() {
            // To say no there is no failure.
            Some("access_denied" | "user_cancelled") => return Err(AccountError::Cancelled),
            Some(refused) => {
                let refused = plugin_core::InteractiveAuthError::Plugin(refused.to_owned());
                return Err(refused.into());
            }
            None => {}
        }
        let code = named("code").filter(|code| !code.is_empty());
        Ok((
            code.ok_or(AccountError::NoCode)?,
            named("state").unwrap_or_default(),
        ))
    }
}

type Values = serde_json::Map<String, Value>;

impl SignInTo {
    fn form(&self) -> AccountFormOn {
        match self {
            Self::Add { save } => save.form.clone(),
            Self::Renew { account_id, .. } => AccountFormOn::Account {
                account_id: account_id.clone(),
            },
        }
    }
}

impl Host {
    pub(super) fn account_actions<'a>(
        &'a self,
        shared: &'a SharedConn,
        lang: Option<&'a str>,
    ) -> AccountActions<'a> {
        AccountActions {
            host: self.accounts(shared),
            lang: lang.unwrap_or(FALLBACK_LANG),
        }
    }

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

    fn save_account(&self, save: &AccountToSave, lang: Option<&str>) -> AccountDone {
        let shared = self.db.shared();
        let actions = self.account_actions(&shared, lang);
        if let Some(why) = actions.refused(save) {
            return AccountDone::refused(why);
        }
        let (name, values) = (save.name.as_deref().unwrap_or_default(), &save.values.0);
        let saved = match &save.form {
            AccountFormOn::New { adapter_kind } => {
                let kind = adapter_kind.as_str().into();
                let added = actions.host.connect(kind, name, values, None);
                added.inspect(|account| self.read_anew(account))
            }
            AccountFormOn::Account { account_id } => {
                let updated = actions.host.update(account_id, Some(name), values);
                match &updated {
                    Ok(account) => {
                        // What rings of the server before goes now, not when it would
                        // next be read.
                        self.notice.accounts_changed();
                        self.read_anew(account);
                    }
                    // New settings its adapter does not open with take the calendars
                    // it had along.
                    Err(_) => self.accounts_changed(),
                }
                updated
            }
        };
        match (saved, &save.form) {
            (Ok(account), AccountFormOn::New { .. }) => actions.added(account),
            (Ok(account), AccountFormOn::Account { .. }) => actions.saved(account),
            (Err(err), form) => actions.failed(form, err),
        }
    }

    fn delete_account(&self, id: &str, said: &Said) -> Step<Outcome> {
        let shared = self.db.shared();
        let actions = self.account_actions(&shared, None);
        let step = actions.remove(id, &self.operations, said);
        if matches!(&step, Step::Done(done) if done.stands == Stands::Whole) {
            self.notice.accounts_changed();
        }
        step
    }

    fn set_secret(&self, id: &str, secret: &str, lang: Option<&str>) -> AccountDone {
        let shared = self.db.shared();
        let done = self.account_actions(&shared, lang).set_secret(id, secret);
        if let Some(row) = &done.account {
            self.read_anew(&row.account);
        }
        done
    }

    /// Read an account that was added or changed at once: storing a password
    /// asks no provider, so what could not be read before would stay said until
    /// the next pass, and a password that is still wrong would look right. One
    /// that has no calendars, lists or address books has nothing to read. The
    /// one this device syncs through has a round as well.
    pub fn read_anew(&self, account: &Account) {
        self.synced_through_anew(&account.id);
        let plugin = self
            .plugin_manager
            .plugin_for_adapter_kind(account.adapter_kind.as_str());
        if plugin.is_some_and(|plugin| plugin.manifest.has_data_family()) {
            self.refresh_accounts(BTreeSet::from([account.id.clone()]));
        }
    }

    // ── signing in ─────────────────────────────────────────────────────────

    async fn begin_sign_in(&self, to: &SignInTo, lang: Option<&str>) -> SignInStep {
        let shared = self.db.shared();
        let actions = self.account_actions(&shared, lang);
        let page = match to {
            SignInTo::Add { save } => match actions.refused(save) {
                Some(why) => return SignInStep::Done(AccountDone::refused(why)),
                None => self.page_for(&save.form, &save.values.0).await,
            },
            SignInTo::Renew { account_id, .. } => self.page_again(account_id).await,
        };
        match page {
            Ok(page) => SignInStep::Open(page),
            Err(err) => SignInStep::Done(actions.failed(&to.form(), err)),
        }
    }

    async fn finish_sign_in(
        &self,
        to: &SignInTo,
        redirect: &Redirect,
        lang: Option<&str>,
    ) -> AccountDone {
        let shared = self.db.shared();
        let actions = self.account_actions(&shared, lang);
        let signed_in = match to {
            SignInTo::Add { save } => self.added_by(save, redirect).await,
            SignInTo::Renew {
                account_id,
                client_secret,
            } => {
                self.renewed_by(account_id, client_secret.as_deref(), redirect)
                    .await
            }
        };
        match (signed_in, to) {
            (Ok(account), SignInTo::Add { .. }) => actions.added(account),
            (Ok(account), SignInTo::Renew { .. }) => actions.connected(account),
            (Err(err), _) => actions.failed(&to.form(), err),
        }
    }

    fn signed_in(&self, id: &str, is_new: bool, lang: Option<&str>) -> HostResult<AccountDone> {
        let shared = self.db.shared();
        let account = AccountsRepo::new(&shared).get(id)?;
        let account = account.ok_or_else(|| cal_core::Error::NotFound(id.to_owned()))?;
        let actions = self.account_actions(&shared, lang);
        Ok(match is_new {
            true => actions.added(account),
            false => actions.connected(account),
        })
    }

    async fn page_for(
        &self,
        form: &AccountFormOn,
        values: &Values,
    ) -> Result<SignInPage, AccountError> {
        let shared = self.db.shared();
        let host = self.accounts(&shared);
        let (plugin_id, schema) = host.served(host.kind_of(form)?.as_str())?;
        let oauth = signs_in(schema.oauth.as_ref())?;
        let choice = chosen_client(oauth, values)?;
        let args = auth_args(oauth, values, &choice.client, "authorize", &[]);
        self.sign_in(&plugin_id, &args).await
    }

    async fn page_again(&self, account_id: &str) -> Result<SignInPage, AccountError> {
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
                    let refused = AccountSetupError::ClientSecretRequired(refused.to_string());
                    return Err(refused.into());
                }
            },
        };
        let args = auth_args(oauth, values, &client, "authorize", &[]);
        self.sign_in(&renewal.plugin_id, &args).await
    }

    async fn renewed_by(
        &self,
        account_id: &str,
        client_secret: Option<&str>,
        redirect: &Redirect,
    ) -> Result<Account, AccountError> {
        let shared = self.db.shared();
        let host = self.accounts(&shared);
        let renewal = host.renewal(account_id, client_secret)?;
        let answer = redirect.answer()?;
        let choice = renewal.choice()?;
        let (plugin_id, oauth) = (&renewal.plugin_id, renewal.oauth());
        let signed_in = self
            .exchanged(plugin_id, oauth, &renewal.values, choice, redirect, answer)
            .await?;
        let renewed = host.renewed(renewal, &signed_in);
        if let Err(AccountError::Adapter(_)) = &renewed {
            self.accounts_changed();
        }
        let renewed = renewed?;
        self.read_anew(&renewed);
        Ok(renewed)
    }

    async fn added_by(
        &self,
        save: &AccountToSave,
        redirect: &Redirect,
    ) -> Result<Account, AccountError> {
        let shared = self.db.shared();
        let host = self.accounts(&shared);
        let kind = host.kind_of(&save.form)?;
        let values = &save.values.0;
        let (plugin_id, schema) = host.addable(&kind)?;
        let oauth = signs_in(schema.oauth.as_ref())?;
        let answer = redirect.answer()?;
        let choice = chosen_client(oauth, values)?;
        let signed_in = self
            .exchanged(&plugin_id, oauth, values, choice, redirect, answer)
            .await?;
        let name = save.name.as_deref().unwrap_or_default();
        let added = host.connect(kind, name, values, Some(signed_in))?;
        self.read_anew(&added);
        Ok(added)
    }

    /// The second half of a sign-in: the code from the page for tokens.
    async fn exchanged(
        &self,
        plugin_id: &str,
        oauth: &AccountOauth,
        values: &Values,
        choice: OauthClientChoice,
        redirect: &Redirect,
        (code, returned_state): (String, String),
    ) -> Result<SignedIn, AccountError> {
        let extra = [
            ("code", code),
            ("pkce_verifier", redirect.pkce_verifier.clone()),
            ("state", redirect.state.clone()),
            ("returned_state", returned_state),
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
    ) -> Result<T, AccountError> {
        let answer = self
            .plugin_manager
            .interactive_auth(plugin_id, &args.to_string())
            .await?;
        serde_json::from_slice(&answer).map_err(|err| {
            AccountError::Protocol(format!("{plugin_id} answered no sign-in: {err}"))
        })
    }
}

fn signs_in(oauth: Option<&AccountOauth>) -> Result<&AccountOauth, AccountError> {
    oauth.ok_or_else(|| {
        let message = "this adapter does not sign in on a page";
        AccountSetupError::InvalidInput(message.into()).into()
    })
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
