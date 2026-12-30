//! What you do with an account, on the desktop and on the phone: what is refused and asked
//! before, and what is said after (DESIGN-core-frontends.md §3.38).
//!
//! What is written is in [`crate::account_host`] and [`crate::account_update`]. How the page
//! of a provider is opened is each frontend's; what comes of it is said here.

use std::collections::BTreeMap;

use cal_core::failure_words::{write_failed_in, write_failed_said, Failure, Frame};
use cal_core::message::{key, Message, Sentence};
use cal_core::outcome::Outcome;
use cal_core::question::{Choices, Question, Said, Step, Sure};
use cal_core::Error;
use plugin_core::account_schema::PrivacyPolicy;
use plugin_core::strings::StringCatalogue;
use plugin_core::{resolve_label, Capability, DiscoverError, InteractiveAuthError, PluginManifest};
use serde::{Deserialize, Serialize};

use crate::account_form::{field_label, of_served, AccountForm, AccountFormOn, FormValues};
use crate::account_host::{AccountError, AccountHost, AccountRow};
use crate::account_setup::{AccountSetupError, FieldRefusal};
use crate::accounts::{Account, AccountsError};
use crate::builtin_adapters::kind_name_for;
use crate::operations::Operations;
use crate::pending_words::account_removal_question;
use crate::registry::RegistryError;

/// Set to `true` once the notice about contacts was read.
pub const PRIVACY_NOTICE_READ: &str = "contacts.privacyNoticeAcknowledged";

/// An account as its form has it.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountToSave {
    pub form: AccountFormOn,
    /// None where no name is asked for, as for the place a dataset is kept at.
    pub name: Option<String>,
    #[serde(default)]
    pub values: FormValues,
}

/// What became of what you did with an account.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountDone {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// The account as it stands now.
    pub account: Option<AccountRow>,
    /// The account signs in with a registration of its own, whose secret this device does
    /// not know: ask for it, and sign in once more with it.
    pub needs_client_secret: bool,
    /// To be shown before anything else, once.
    pub notice: Option<PrivacyNotice>,
}

/// What a button of the form did.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountActionDone {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// What the form holds now, by field. One it found nothing for is left out.
    pub values: FormValues,
}

/// What Aperio keeps of contacts, for whoever adds the first account that has some
/// (DESIGN.md §10.6).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PrivacyNotice {
    pub title: Message,
    /// A paragraph each. The last one leads to the link, where there is one.
    pub lines: Vec<Message>,
    pub link: Option<PolicyLink>,
    /// The button that closes it.
    pub close: Message,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PolicyLink {
    pub label: Message,
    pub url: String,
}

impl AccountDone {
    fn of(outcome: Outcome, account: Option<AccountRow>) -> Self {
        Self {
            outcome,
            account,
            needs_client_secret: false,
            notice: None,
        }
    }

    pub fn refused(why: impl Into<Message>) -> Self {
        Self::of(Outcome::refused(why), None)
    }
}

/// What you do with accounts.
pub struct AccountActions<'a> {
    pub host: AccountHost<'a>,
    /// The language of what the adapters say.
    pub lang: &'a str,
}

fn said(word: &str) -> Sentence {
    key(format!("dialogs.accounts.{word}"))
}

impl AccountActions<'_> {
    /// The form of an account; none where no adapter here serves it.
    pub fn form(&self, on: &AccountFormOn) -> Result<Option<AccountForm>, AccountError> {
        self.host.form(on, self.lang)
    }

    /// `read` of the manifest of the adapter behind `form`, and of its texts.
    fn of_adapter<T>(
        &self,
        form: &AccountFormOn,
        read: impl FnOnce(&PluginManifest, &StringCatalogue) -> T,
    ) -> Option<T> {
        let kind = self.host.kind_of(form).ok()?;
        of_served(self.host.plugins, kind.as_str(), self.lang, read)
    }

    /// Why an account cannot be saved as its form has it.
    pub fn refused(&self, save: &AccountToSave) -> Option<Message> {
        let name = save.name.as_deref().map(str::trim);
        if name == Some("") {
            return Some(said("nameRequired").into());
        }
        let checked = self.host.check(&save.form, &save.values.0, name.is_some());
        checked.err().map(|err| self.why(&save.form, err))
    }

    /// Why nothing became of it.
    pub fn why(&self, form: &AccountFormOn, err: AccountError) -> Message {
        let field = |key: String| {
            let label = self.of_adapter(form, |manifest, strings| {
                field_label(manifest, strings, &key, self.lang)
            });
            label.unwrap_or(key)
        };
        match err {
            AccountError::Setup(AccountSetupError::Field { key, why }) => {
                field_refused(why).with("field", field(key)).into()
            }
            AccountError::Setup(AccountSetupError::ClientSecretRequired(_)) => {
                said("clientSecretNeeded").into()
            }
            AccountError::Row(AccountsError::KindTaken { kind, .. }) => {
                let (name, _) = kind_name_for(self.host.plugins, &kind, self.lang);
                said("kindTaken").with("kind", name).into()
            }
            AccountError::Row(AccountsError::DeleteLocalForbidden) => {
                said("localCannotDelete").into()
            }
            AccountError::Unserved(_) => said("pluginMissing").into(),
            AccountError::SyncTarget => said("isSyncTarget").into(),
            AccountError::Probe(RegistryError::HostKeyNotTrusted { .. })
            | AccountError::Adapter(RegistryError::HostKeyNotTrusted { .. }) => {
                said("serverUnknown").into()
            }
            AccountError::Needs { message, key } => {
                let words = self.of_adapter(form, |_, strings| {
                    resolve_label(Some(strings), key.as_deref(), &message, self.lang).to_owned()
                });
                cal_core::message::words(words.unwrap_or(message)).into()
            }
            AccountError::Cancelled => said("signInCancelled").into(),
            AccountError::NoCode => said("signInNoCode").into(),
            AccountError::Probe(RegistryError::Probe(err))
            | AccountError::Adapter(RegistryError::Probe(err))
            | AccountError::Action(DiscoverError::Provider(err))
            | AccountError::SignIn(InteractiveAuthError::Provider(err)) => failed(&err),
            AccountError::SignIn(InteractiveAuthError::Plugin(why)) => {
                failed(&Error::Authentication(why))
            }
            // In the words of whoever failed.
            err => write_failed_said(&Failure {
                message: err.to_string(),
                ..Failure::default()
            }),
        }
    }

    /// That nothing became of it, and why.
    pub fn failed(&self, form: &AccountFormOn, err: AccountError) -> AccountDone {
        let needs_client_secret = matches!(
            err,
            AccountError::Setup(AccountSetupError::ClientSecretRequired(_))
        );
        AccountDone {
            needs_client_secret,
            ..AccountDone::refused(self.why(form, err))
        }
    }

    /// An account was added.
    pub fn added(&self, account: Account) -> AccountDone {
        let words = key("actions.added").with("title", &*account.display_name);
        let notice = self.privacy_notice(account.adapter_kind.as_str());
        AccountDone {
            notice,
            ..self.done(words, account)
        }
    }

    /// The form of an account was saved.
    pub fn saved(&self, account: Account) -> AccountDone {
        let words = key("actions.saved").with("title", &*account.display_name);
        self.done(words, account)
    }

    /// An account has a password, a token or a sign-in that is good again.
    pub fn connected(&self, account: Account) -> AccountDone {
        let words = said("credentialUpdated").with("name", &*account.display_name);
        self.done(words, account)
    }

    fn done(&self, words: Sentence, account: Account) -> AccountDone {
        AccountDone::of(
            Outcome::whole(words),
            Some(self.host.row(account, Some(self.lang))),
        )
    }

    /// Try what the form holds, without keeping it.
    pub async fn test(&self, save: &AccountToSave) -> Outcome {
        match self.host.test(&save.form, &save.values.0).await {
            Ok(()) => Outcome::whole(said("testOk")),
            Err(err) => Outcome::refused(self.why(&save.form, err)),
        }
    }

    /// Do what a button of the form offers.
    pub async fn run_action(&self, save: &AccountToSave, action: &str) -> AccountActionDone {
        let values = &save.values.0;
        match self.host.run_action(&save.form, action, values).await {
            Ok(values) => AccountActionDone {
                outcome: Outcome::whole(self.action_words(&save.form, action)),
                values: FormValues(values),
            },
            Err(err) => AccountActionDone {
                outcome: Outcome::refused(self.why(&save.form, err)),
                values: FormValues::default(),
            },
        }
    }

    /// What its adapter says once the action `key` has run.
    fn action_words(&self, form: &AccountFormOn, key: &str) -> Message {
        let words = self.of_adapter(form, |manifest, strings| {
            let action = manifest.account.as_ref()?.action(key)?;
            let verbatim = action.success.as_deref().unwrap_or_default();
            let of = action.success_key.as_deref();
            Some(resolve_label(Some(strings), of, verbatim, self.lang).to_owned())
        });
        match words.flatten().filter(|words| !words.is_empty()) {
            Some(words) => cal_core::message::words(words).into(),
            None => Message::default(),
        }
    }

    /// Enter the password or token of an account again.
    pub fn set_secret(&self, account_id: &str, secret: &str) -> AccountDone {
        let form = AccountFormOn::Account {
            account_id: account_id.to_owned(),
        };
        let kept = self.host.set_secret(account_id, secret);
        match kept.and_then(|()| self.host.account(account_id)) {
            Ok(account) => self.connected(account),
            Err(err) => self.failed(&form, err),
        }
    }

    /// Remove an account, once you said so.
    pub fn remove(
        &self,
        account_id: &str,
        operations: &Operations,
        answers: &Said,
    ) -> Step<Outcome> {
        let form = AccountFormOn::Account {
            account_id: account_id.to_owned(),
        };
        let account = match self.host.removable(account_id) {
            Ok(account) => account,
            Err(err) => {
                return Step::Refused {
                    why: self.why(&form, err),
                }
            }
        };
        let name = account.display_name.as_str();
        let asked = answers.before_deletion(|| ask_removal(account_id, name, operations));
        if let Err(halt) = asked {
            return halt.into();
        }
        Step::Done(match self.host.delete(account_id, operations) {
            Ok(()) => Outcome::whole(key("actions.deleted").with("title", name)),
            Err(err) => Outcome::refused(self.why(&form, err)),
        })
    }

    /// The notice about contacts, where an account of `kind` is the first one that brings
    /// some. Shown once more rather than never where it is unknown whether it was read.
    fn privacy_notice(&self, kind: &str) -> Option<PrivacyNotice> {
        let plugin = self.host.plugins.plugin_for_adapter_kind(kind)?;
        if !plugin.manifest.has_capability(&Capability::Contacts) {
            return None;
        }
        let read = self.host.prefs().get(PRIVACY_NOTICE_READ);
        if matches!(read.ok().flatten().as_deref(), Some("true")) {
            return None;
        }
        let account = plugin.manifest.account.as_ref();
        Some(privacy_notice(
            account.and_then(|it| it.privacy_policy.as_ref()),
        ))
    }
}

/// The reason alone: no sentence about a change fits an account that cannot be reached.
fn failed(err: &Error) -> Message {
    let frame = Frame {
        key: "dialogs.event.writeError.failed".into(),
        reason: "reason".into(),
        slots: BTreeMap::new(),
    };
    write_failed_in(frame, &Failure::from(err))
}

/// Why a field cannot be taken as it is, but for its name.
fn field_refused(why: FieldRefusal) -> Sentence {
    match why {
        FieldRefusal::Missing => said("fieldRequired"),
        FieldRefusal::NoNumber => said("fieldNoNumber"),
        FieldRefusal::Outside { min, max } => match (min, max) {
            (Some(min), Some(max)) => said("fieldBetween")
                .with("min", min.to_string())
                .with("max", max.to_string()),
            (Some(min), None) => said("fieldAtLeast").with("min", min.to_string()),
            (None, max) => said("fieldAtMost").with("max", max.unwrap_or_default().to_string()),
        },
    }
}

/// The question before an account goes: also what has not arrived there yet and is given up
/// with it.
fn ask_removal(id: &str, name: &str, operations: &Operations) -> Question {
    let waiting = operations.list().inspect_err(|err| {
        tracing::warn!(%err, "the pending changes could not be read before an account goes");
    });
    let text = account_removal_question(id, name, waiting.ok().as_ref());
    Sure::ask(said("deleteTitle"), text).or(Sure.taking(said("delete")))
}

fn privacy_notice(policy: Option<&PrivacyPolicy>) -> PrivacyNotice {
    let of = |word: &str| said(&format!("privacyNotice.{word}"));
    let provider = match policy {
        Some(policy) => of("providerLine").with("provider", &*policy.provider),
        None => of("providerGeneric"),
    };
    PrivacyNotice {
        title: of("title").into(),
        lines: vec![of("body").into(), of("cacheHint").into(), provider.into()],
        link: policy.map(|policy| PolicyLink {
            label: of("providerLink")
                .with("provider", &*policy.provider)
                .into(),
            url: policy.url.clone(),
        }),
        close: of("acknowledge").into(),
    }
}

#[cfg(test)]
#[path = "account_actions_tests.rs"]
mod tests;
