//! The form of an account, ready to be shown (DESIGN-core-frontends.md §3.38).
//!
//! An adapter declares in its manifest what it needs to be told. Which of that is asked for
//! here, what a field holds as the form opens, and what is said beside it is worked out in
//! this one place; a frontend draws the fields in the order they come and hands their values
//! back.
//!
//! Labels are in the reader's language already. They are the plugin's own words, from its own
//! catalogue: the app has no table to look them up in, and an adapter without a catalogue
//! arrives as its author wrote it.

use cal_core::message::{key, Message};
use plugin_core::account_schema::{AccountField, AccountFieldDefault, AccountFieldKind};
use plugin_core::manager::PluginManager;
use plugin_core::strings::StringCatalogue;
use plugin_core::PluginManifest;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::account_setup::{has_builtin_client, supports_credential_test};
use crate::builtin_adapters::own_store;

/// Which account a form is about.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "opens", rename_all = "snake_case")]
pub enum AccountFormOn {
    /// One to be added.
    New { adapter_kind: String },
    /// One that is there.
    Account { account_id: String },
}

/// What a form holds, by its fields' keys: text, or whether a box is ticked.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FormValues(
    #[cfg_attr(feature = "ts-export", ts(type = "Record<string, string | boolean>"))]
    pub  Map<String, Value>,
);

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountForm {
    /// What the account is called; empty for one to be added.
    pub name: String,
    /// To be known before it is filled in, a paragraph each.
    pub notes: Vec<Message>,
    pub fields: Vec<AccountFormField>,
    /// The buttons its adapter offers besides the ones to test and to save.
    pub actions: Vec<AccountFormAction>,
    /// Whether what it holds can be tried first.
    pub can_test: bool,
    /// Whether adding the account opens its provider's page.
    pub signs_in: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountFormField {
    pub key: String,
    pub kind: AccountFieldKind,
    pub label: String,
    pub hint: Option<String>,
    /// Whether it cannot stay empty.
    pub required: bool,
    /// The choices of a choice; empty for any other field.
    pub options: Vec<AccountFormOption>,
    /// What it holds as the form opens. A stored password never leaves the host: its field
    /// is empty.
    #[cfg_attr(feature = "ts-export", ts(type = "string | boolean"))]
    pub value: Value,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountFormOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AccountFormAction {
    pub key: String,
    pub label: String,
    /// What it is called while it runs.
    pub busy_label: Option<String>,
    pub hint: Option<String>,
}

/// What is stored of an account whose form opens.
pub struct Stored<'a> {
    pub name: &'a str,
    /// Its settings, and the ones only this device has.
    pub settings: &'a Map<String, Value>,
}

/// `read` of the manifest that serves `kind` here, and of its texts in `lang`: of a plugin
/// that is switched on, or of the store Aperio brings along, which can keep the dataset in a
/// folder of this device.
pub(crate) fn of_served<T>(
    plugins: &PluginManager,
    kind: &str,
    lang: &str,
    read: impl FnOnce(&PluginManifest, &StringCatalogue) -> T,
) -> Option<T> {
    if let Some(manifest) = own_store(kind) {
        return Some(read(manifest, &manifest.strings));
    }
    let plugin = plugins.plugin_for_adapter_kind(kind)?;
    let strings = PluginManager::strings_for(&plugin, lang);
    Some(read(&plugin.manifest, &strings))
}

/// The form of the accounts `manifest` declares, filled in from what is `stored` of one.
pub fn form_of_manifest(
    manifest: &PluginManifest,
    strings: &StringCatalogue,
    lang: &str,
    stored: Option<Stored>,
) -> Option<AccountForm> {
    let schema = manifest.account.as_ref()?;
    let label = |key: Option<&str>, verbatim: &str| {
        plugin_core::resolve_label(Some(strings), key, verbatim, lang).to_owned()
    };
    // What says nothing is not there: an empty line would be a stop for a screen reader.
    let hint = |verbatim: Option<&str>, key: Option<&str>| {
        let words = label(key, verbatim.unwrap_or_default());
        Some(words).filter(|words| !words.is_empty())
    };
    let is_new = stored.is_none();
    let oauth = schema.oauth.as_ref();
    let is_builtin = oauth.is_some_and(has_builtin_client);
    // The registration to sign in with is asked for only where this build has none, and is
    // no longer changed once the account is there: its tokens belong to it.
    let is_shown = |field: &&AccountField| {
        let of_client = oauth.is_some_and(|oauth| oauth.is_client_field(&field.key));
        !of_client || (is_new && !is_builtin)
    };
    let shown: Vec<_> = schema.fields.iter().filter(is_shown).collect();
    let is_secret = |field: &AccountField| field.kind == AccountFieldKind::Secret;
    let keeps_secrets = !is_new && shown.iter().any(|field| is_secret(field));
    let signs_in = is_new && oauth.is_some();
    let notes = [
        (signs_in && !is_builtin, "oauthOwnIntegrationHint"),
        (signs_in, "oauthFlowHint"),
        (keeps_secrets, "editSecretsHint"),
    ];
    let notes = notes.into_iter().filter(|(holds, _)| *holds);
    let fields = shown.into_iter().map(|field| AccountFormField {
        key: field.key.clone(),
        kind: field.kind,
        label: label(field.label_key.as_deref(), &field.label),
        hint: hint(field.hint.as_deref(), field.hint_key.as_deref()),
        // One left empty keeps the password there is.
        required: field.required && (is_new || !is_secret(field)),
        options: field
            .options
            .iter()
            .map(|option| AccountFormOption {
                value: option.value.clone(),
                label: label(option.label_key.as_deref(), &option.label),
            })
            .collect(),
        value: opens_with(field, stored.as_ref().map(|stored| stored.settings)),
    });
    let actions = schema.actions.iter().map(|action| AccountFormAction {
        key: action.key.clone(),
        label: label(action.label_key.as_deref(), &action.label),
        busy_label: hint(
            action.busy_label.as_deref(),
            action.busy_label_key.as_deref(),
        ),
        hint: hint(action.hint.as_deref(), action.hint_key.as_deref()),
    });
    Some(AccountForm {
        name: stored.as_ref().map_or("", |stored| stored.name).to_owned(),
        notes: notes
            .map(|(_, note)| key(format!("dialogs.accounts.{note}")).into())
            .collect(),
        fields: fields.collect(),
        actions: actions.collect(),
        can_test: supports_credential_test(schema),
        signs_in,
    })
}

/// What a field holds as its form opens: what is stored, or what its adapter starts with.
fn opens_with(field: &AccountField, stored: Option<&Map<String, Value>>) -> Value {
    let held = stored.and_then(|stored| stored.get(&field.key));
    let is_on = || field.default == Some(AccountFieldDefault::Bool(true));
    let starts_with = || match &field.default {
        Some(AccountFieldDefault::Text(text)) => text.clone(),
        _ => String::new(),
    };
    match (field.kind, held) {
        (AccountFieldKind::Bool, held) => {
            held.and_then(Value::as_bool).unwrap_or_else(is_on).into()
        }
        (AccountFieldKind::Secret, _) => "".into(),
        (_, Some(Value::String(text))) => text.as_str().into(),
        (_, Some(held @ (Value::Number(_) | Value::Bool(_)))) => held.to_string().into(),
        _ => starts_with().into(),
    }
}

/// What the field `key` of the form in `manifest` is called.
pub(crate) fn field_label(
    manifest: &PluginManifest,
    strings: &StringCatalogue,
    key: &str,
    lang: &str,
) -> String {
    let fields = manifest.account.iter().flat_map(|it| &it.fields);
    let Some(field) = fields.into_iter().find(|field| field.key == key) else {
        return key.to_owned();
    };
    let label = field.label_key.as_deref();
    plugin_core::resolve_label(Some(strings), label, &field.label, lang).to_owned()
}

#[cfg(test)]
#[path = "account_form_tests.rs"]
mod tests;
