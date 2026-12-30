//! What each host does at start-up to get its sync target back.
//!
//! The account this device points at answers, and nothing else does: a device
//! that points at nothing does not sync. Before August a device kept its
//! target in `sync.adapter.*` preferences; nothing reads those any more, and
//! such a device connects its target again.
//!
//! The reasoning is the same on both hosts, which is the whole argument for it
//! living here rather than twice. The desktop and the mobile host contribute
//! what only they can: how to reach a plugin, where their keychain is, where
//! their host-key pins are. What the log says is decided once.
//!
//! A pointer at an account that is GONE is reported, not recovered from:
//! [`Unbuildable::AccountMissing`] says so, and the line below names the id.
//! Every other refusal (an untrusted host key, a credential that is gone, a
//! plugin that is not installed) is a device that DOES point at an account
//! and something about it is wrong, and the line says what.
//!
//! ## One line, so there is something to ask for
//!
//! Every path here logs under one target, so "what does the sync restore line
//! say" is a question with an answer, on either host.

use std::sync::Arc;

use sync_core::SyncAdapter;
use sync_engine::SecretStore;

use super::build::Unbuildable;
use super::from_account::{build_selected, selected_account_id, SyncPlugins};
use crate::accounts::AccountsRepo;
use crate::registry::HostKeyPins;
use crate::user_prefs::UserPrefsRepo;

/// One target for every line this module writes, so a user asked for "the sync
/// restore line" has one thing to search for and a support answer does not
/// depend on which host they are on.
const TARGET: &str = "aperio::sync_target";

/// Restore what this device syncs through.
///
/// Returns the adapter the orchestrator should be configured with, already
/// wrapped for encryption where this device encrypts. [`build_selected`] does
/// that itself, so no host has to remember to, and neither may wrap it again.
///
/// `None` means nothing is configured, or that what is configured could not be
/// opened. The reason is logged rather than returned because both hosts call
/// this while starting up, where there is no user to hand an error to.
pub fn restore_sync_target(
    prefs: &UserPrefsRepo<'_>,
    accounts: &AccountsRepo<'_>,
    secrets: &dyn SecretStore,
    pins: &dyn HostKeyPins,
    plugins: &dyn SyncPlugins,
) -> Option<Arc<dyn SyncAdapter>> {
    let chosen = selected_account_id(prefs);
    let account_id = chosen.as_deref().unwrap_or_default();
    match build_selected(prefs, accounts, secrets, pins, plugins) {
        Ok(adapter) => {
            tracing::info!(
                target: TARGET,
                account_id,
                "restored this device's sync target through the account it points at",
            );
            Some(adapter)
        }
        // A device that never configured a target is the ordinary case and
        // says so quietly.
        Err(Unbuildable::NotConfigured) => {
            tracing::debug!(target: TARGET, "this device syncs through nothing");
            None
        }
        // The one refusal worth its own line, said in the words of what the
        // user would see: they disconnected or deleted an account.
        Err(Unbuildable::AccountMissing { account_id }) => {
            tracing::warn!(
                target: TARGET,
                %account_id,
                "this device points at a sync account that no longer exists; it does \
                 not sync until it is pointed at an account that exists",
            );
            None
        }
        Err(err) => {
            tracing::warn!(
                target: TARGET,
                account_id,
                %err,
                "could not restore this device's sync target through the account it \
                 points at; this device does not sync until that is fixed",
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use plugin_core::account_schema::AccountSchema;
    use plugin_core::manifest::PluginManifest;
    use serde_json::{Map, Value};
    use sync_engine::test_support::FakeSecrets;

    use super::*;
    use crate::accounts::AdapterKind;
    use crate::db::DbHandle;
    use crate::sync_target::select_account;

    /// The ids this host resolves the two kinds to. The recorded id is direct
    /// evidence of which account was opened.
    const WEBDAV: &str = "resolved-for-webdav";
    const FOLDER: &str = "resolved-for-the-built-in-store";

    /// Records what was opened, with its config, and refuses to open it. No
    /// test here needs a real adapter: these are about WHICH account answers.
    #[derive(Default)]
    struct Host {
        opened: Mutex<Vec<(String, String)>>,
    }

    impl Host {
        /// The shipped schemas, so the account path resolves the way it does
        /// on a real device rather than against a hand-written twin.
        fn schema(manifest: &[u8]) -> AccountSchema {
            PluginManifest::from_bytes(manifest)
                .expect("the shipped manifest parses")
                .account
                .expect("it declares an account schema")
        }

        fn opened(&self) -> Vec<String> {
            self.opened
                .lock()
                .unwrap()
                .iter()
                .map(|(id, _)| id.clone())
                .collect()
        }

        fn configs(&self) -> Vec<String> {
            self.opened
                .lock()
                .unwrap()
                .iter()
                .map(|(_, config)| config.clone())
                .collect()
        }
    }

    impl SyncPlugins for Host {
        fn resolve(&self, adapter_kind: &str) -> Option<(String, AccountSchema)> {
            match adapter_kind {
                "storage" => Some((
                    WEBDAV.to_string(),
                    Self::schema(sample_plugins::storage::MANIFEST),
                )),
                "local" => Some((FOLDER.to_string(), Self::schema(adapter_local::MANIFEST))),
                _ => None,
            }
        }
        fn open(
            &self,
            plugin_id: &str,
            config_json: String,
        ) -> Result<Arc<dyn SyncAdapter>, String> {
            self.opened
                .lock()
                .unwrap()
                .push((plugin_id.to_string(), config_json));
            Err("captured".into())
        }
    }

    struct NoPins;
    impl HostKeyPins for NoPins {
        fn peek(&self, _host_port: &str) -> Option<String> {
            None
        }
    }

    /// What a build from before August left on a device. A migrated device
    /// still carries all of it (the migration deleted nothing), so the tests
    /// below keep it there and pin that nothing reads it.
    fn legacy_webdav(prefs: &UserPrefsRepo<'_>) {
        prefs.set("sync.adapter.kind", "storage").unwrap();
        prefs
            .set("sync.adapter.webdav.url", "https://old.example.test/dav/")
            .unwrap();
    }

    /// A WebDAV account and a pointer at it.
    fn webdav_account(prefs: &UserPrefsRepo<'_>, accounts: &AccountsRepo<'_>) -> String {
        let account = accounts
            .create(
                AdapterKind::new("storage"),
                "cloud.example.test",
                r#"{"url":"https://cloud.example.test/dav/anna/"}"#,
            )
            .unwrap();
        select_account(prefs, Some(&account.id)).unwrap();
        account.id
    }

    /// The preferences alone are not a target any more. A device that never
    /// moved off them gets no adapter, no account and no pointer, and its user
    /// connects the target again.
    #[test]
    fn legacy_preferences_alone_restore_nothing() {
        let db = DbHandle::open_in_memory().unwrap();
        let shared = db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        legacy_webdav(&prefs);
        let before = accounts.list().unwrap().len();

        let host = Host::default();
        let adapter =
            restore_sync_target(&prefs, &accounts, &FakeSecrets::default(), &NoPins, &host);

        assert!(adapter.is_none());
        assert!(
            host.opened().is_empty(),
            "something read the legacy preferences"
        );
        assert_eq!(
            accounts.list().unwrap().len(),
            before,
            "an account appeared"
        );
        assert_eq!(selected_account_id(&prefs), None);
    }

    /// The everyday launch: the account the pointer names answers, and the
    /// leftovers beside it are not consulted.
    #[test]
    fn a_device_restores_through_the_account_it_points_at() {
        let db = DbHandle::open_in_memory().unwrap();
        let shared = db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        legacy_webdav(&prefs);
        webdav_account(&prefs, &accounts);

        let host = Host::default();
        let _ = restore_sync_target(&prefs, &accounts, &FakeSecrets::default(), &NoPins, &host);

        assert_eq!(host.opened(), vec![WEBDAV.to_string()]);
        let config = &host.configs()[0];
        assert!(config.contains("cloud.example.test"), "{config}");
        assert!(!config.contains("old.example.test"), "{config}");
    }

    /// The shape a folder device migrated in August has: not the built-in row,
    /// but a SECOND row of kind `local` with an id of its own, its folder in
    /// that row's device-local half. It restores through the built-in store's
    /// plugin with that folder.
    #[test]
    fn a_migrated_folder_device_restores_through_its_own_local_row() {
        let db = DbHandle::open_in_memory().unwrap();
        let shared = db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        prefs.set("sync.adapter.kind", "local").unwrap();
        prefs.set("sync.adapter.local.path", "/old/folder").unwrap();
        let row = accounts
            .create(AdapterKind::new("local"), "aperio", "{}")
            .unwrap();
        assert_ne!(row.id, "local");
        let mut folder = Map::new();
        folder.insert("remote_root".into(), Value::String("/srv/aperio".into()));
        crate::account_local::store(&prefs, &row.id, &["remote_root".to_string()], &folder)
            .unwrap();
        select_account(&prefs, Some(&row.id)).unwrap();

        let host = Host::default();
        let _ = restore_sync_target(&prefs, &accounts, &FakeSecrets::default(), &NoPins, &host);

        assert_eq!(host.opened(), vec![FOLDER.to_string()]);
        let config = &host.configs()[0];
        assert!(config.contains("/srv/aperio"), "{config}");
        assert!(!config.contains("/old/folder"), "{config}");
    }

    /// A pointer at an account that has been DELETED opens nothing, and the
    /// restore does not rewrite the choice.
    #[test]
    fn a_pointer_at_a_deleted_account_restores_nothing() {
        let db = DbHandle::open_in_memory().unwrap();
        let shared = db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        legacy_webdav(&prefs);
        let id = webdav_account(&prefs, &accounts);
        accounts.delete(&id).unwrap();

        let host = Host::default();
        let adapter =
            restore_sync_target(&prefs, &accounts, &FakeSecrets::default(), &NoPins, &host);
        assert!(adapter.is_none());
        assert!(
            host.opened().is_empty(),
            "a deleted account opened something"
        );
        assert_eq!(
            selected_account_id(&prefs).as_deref(),
            Some(id.as_str()),
            "the restore path rewrote this device's choice",
        );
    }

    /// A device that points at an account it cannot OPEN gets no adapter. The
    /// refusal is the answer.
    #[test]
    fn a_broken_account_restores_nothing() {
        let db = DbHandle::open_in_memory().unwrap();
        let shared = db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);
        legacy_webdav(&prefs);
        webdav_account(&prefs, &accounts);

        // A host whose plugin for the kind is gone.
        #[derive(Default)]
        struct NoPlugin(Host);
        impl SyncPlugins for NoPlugin {
            fn resolve(&self, _kind: &str) -> Option<(String, AccountSchema)> {
                None
            }
            fn open(&self, plugin_id: &str, cfg: String) -> Result<Arc<dyn SyncAdapter>, String> {
                self.0.open(plugin_id, cfg)
            }
        }
        let host = NoPlugin::default();
        let adapter =
            restore_sync_target(&prefs, &accounts, &FakeSecrets::default(), &NoPins, &host);
        assert!(adapter.is_none());
        assert!(
            host.0.opened().is_empty(),
            "a broken account opened something"
        );
    }

    /// A device that never configured anything gets no adapter, no account and
    /// no fault.
    #[test]
    fn nothing_configured_restores_nothing() {
        let db = DbHandle::open_in_memory().unwrap();
        let shared = db.shared();
        let prefs = UserPrefsRepo::new(&shared);
        let accounts = AccountsRepo::new(&shared);

        // The built-in local store is an account too, so this is "no NEW
        // account".
        let before = accounts.list().unwrap().len();
        let host = Host::default();
        assert!(
            restore_sync_target(&prefs, &accounts, &FakeSecrets::default(), &NoPins, &host)
                .is_none()
        );
        assert!(host.opened().is_empty());
        assert_eq!(accounts.list().unwrap().len(), before);
    }
}
