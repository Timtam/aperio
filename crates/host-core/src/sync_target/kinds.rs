//! Which places the dataset can be put at before there is an account for them, what such an
//! account is called, and which accounts go when a device stops syncing through them. Each
//! adapter says so itself.

use plugin_core::account_schema::AccountFieldKind;
use plugin_core::manifest::{resolve_kind_name, PluginManifest};
use plugin_core::FALLBACK_LANG;
use serde_json::{Map, Value};

use super::connect::{text_of, ConnectError};
use super::SyncPlugins;
use crate::accounts::{Account, LOCAL_ACCOUNT_ID};
use crate::builtin_adapters::own_store;

/// What the adapter of a new place of `kind` says of itself
/// ([`PluginManifest::takes_new_place`]).
pub(super) fn new_place(
    plugins: &dyn SyncPlugins,
    kind: &str,
) -> Result<PluginManifest, ConnectError> {
    let manifest = plugins
        .manifest(kind)
        .ok_or_else(|| ConnectError::NoPlugin(kind.to_owned()))?;
    match manifest.takes_new_place(kind) {
        true => Ok(manifest),
        false => Err(ConnectError::NoNewPlace(kind.to_owned())),
    }
}

/// Whether letting go of this row deletes it: a disconnect, or a switch to
/// another target through the connect form. Choosing another account in the
/// sync screen's picker only moves the pointer and lets go of nothing.
///
/// Only a row that holds the target and nothing else. Left behind, it would be
/// a target the user replaced, still in their account list with a live
/// credential. That is a row whose adapter can do nothing but sync, or a second row the
/// built-in store serves: the August migration wrote one per folder device (kind
/// `local` with an id of its own, or the old `local_folder`), and the built-in
/// store never registers it for calendars.
///
/// Never the built-in store itself: every calendar without a provider hangs off
/// it, and the folder it mirrors into stays for the next time it is chosen.
/// And never any other row, nor one whose adapter is not installed and cannot say. The sync
/// screen can choose an account the user added for its calendars, and deleting that
/// row would take its calendars, task lists and contacts with it. Stopping the
/// sync must not do that.
pub(super) fn removed_on_release(plugins: &dyn SyncPlugins, account: &Account) -> bool {
    if account.id == LOCAL_ACCOUNT_ID {
        return false;
    }
    let kind = account.adapter_kind.as_str();
    own_store(kind).is_some() || plugins.manifest(kind).is_some_and(|it| it.only_syncs())
}

/// What an account made from the form of a place is called: what the field stands for that its
/// adapter names it after, or else the adapter's short name.
pub(super) fn name_of(
    manifest: &PluginManifest,
    kind: &str,
    values: &Map<String, Value>,
) -> String {
    let schema = manifest.account.as_ref();
    let named_after = schema.and_then(|it| it.field(it.named_after.as_deref()?));
    let named = named_after.and_then(|field| {
        let value = text_of(values.get(&field.key))?;
        match field.kind {
            AccountFieldKind::Url => url_host(&value).or(Some(value)),
            _ => Some(value),
        }
    });
    named.unwrap_or_else(|| resolve_kind_name(manifest, &manifest.strings, kind, FALLBACK_LANG).1)
}

/// The `host[:port]` of a URL.
///
/// Hand-rolled rather than pulled in with a URL parser: this decides a display
/// name and nothing else, so being wrong about an exotic input costs a name the
/// user can edit, and `host-core` does not otherwise depend on one. Userinfo is
/// dropped: a name that reads `anna@cloud.example.com` puts an account name in
/// a place people copy out of.
fn url_host(url: &str) -> Option<String> {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
        .trim();
    (!host.is_empty()).then(|| host.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use plugin_core::account_schema::AccountSchema;
    use serde_json::json;
    use sync_core::SyncAdapter;

    use super::*;

    /// An adapter of its kind, with what it can do.
    fn manifest(kind: &str, capabilities: &[&str]) -> PluginManifest {
        let says = json!({
            "id": format!("com.example.{kind}"), "name": "Example", "version": "1.0.0",
            "plugin_type": "adapter", "abi_version": plugin_core::ABI_VERSION,
            "min_app_version": "0.1.0", "author": "Example", "description": "",
            "adapter_kind": kind, "capabilities": capabilities,
            "kind_names": { kind: { "name": "A server for files", "short_name": "Files" } },
            "account": {
                "named_after": "address",
                "fields": [{ "key": "address", "kind": "url", "label": "Address" }],
            },
        });
        PluginManifest::from_bytes(says.to_string().as_bytes()).unwrap()
    }

    struct Installed;
    impl SyncPlugins for Installed {
        fn resolve(&self, _: &str) -> Option<(String, AccountSchema)> {
            None
        }
        fn manifest(&self, kind: &str) -> Option<PluginManifest> {
            match kind {
                "files" => Some(manifest(kind, &["sync"])),
                "suite" => Some(manifest(kind, &["calendar", "sync"])),
                "calendar" => Some(manifest(kind, &["calendar"])),
                _ => None,
            }
        }
        fn open(&self, _: &str, _: String) -> Result<Arc<dyn SyncAdapter>, String> {
            Err("nothing here opens one".into())
        }
    }

    #[test]
    fn an_account_is_called_after_what_its_adapter_names() {
        let mut files = manifest("files", &["sync"]);
        let name = |manifest: &PluginManifest, value: &str| {
            let values = json!({ "address": value });
            name_of(manifest, "files", values.as_object().unwrap())
        };
        // Who signs in there is the one part of an address not to leave lying around.
        let address = "https://anna:pw@cloud.example.test:8443/dav/";
        assert_eq!(name(&files, address), "cloud.example.test:8443");
        assert_eq!(name(&files, "cloud.example.test/dav"), "cloud.example.test");
        assert_eq!(name(&files, "https:///dav"), "https:///dav");
        assert_eq!(name(&files, " "), "Files");
        files.account.as_mut().unwrap().fields[0].kind = AccountFieldKind::Text;
        assert_eq!(name(&files, "/srv/aperio"), "/srv/aperio");
        files.account.as_mut().unwrap().named_after = None;
        assert_eq!(name(&files, "/srv/aperio"), "Files");
    }

    #[test]
    fn a_new_place_is_one_the_form_says_all_about() {
        let new = |kind: &str| new_place(&Installed, kind).map(|it| it.id);
        assert_eq!(new("files").unwrap(), "com.example.files");
        assert!(new("suite").is_ok());
        assert!(matches!(new("calendar"), Err(ConnectError::NoNewPlace(_))));
        assert!(matches!(new("gone"), Err(ConnectError::NoPlugin(_))));
    }

    /// Letting go removes a row that holds the target and nothing else.
    #[test]
    fn only_a_row_that_was_for_the_sync_goes_with_it() {
        let goes = |id: &str, kind: &str| {
            let account = Account {
                id: id.to_string(),
                adapter_kind: crate::accounts::AdapterKind::new(kind),
                display_name: kind.to_string(),
                config_json: "{}".to_string(),
                created_at: String::new(),
                updated_at: String::new(),
            };
            removed_on_release(&Installed, &account)
        };
        // The two of the store are what the August migration left on folder devices.
        for kind in ["files", "local", "local_folder"] {
            assert!(goes("a1", kind), "{kind}");
        }
        assert!(!goes(LOCAL_ACCOUNT_ID, "local"), "the built-in store");
        for kind in ["suite", "calendar", "device_calendar", "gone"] {
            assert!(!goes("a1", kind), "{kind}");
        }
    }
}
