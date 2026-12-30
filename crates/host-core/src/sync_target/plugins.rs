//! The loaded plugins, as the sync target asks for them.

use std::sync::Arc;

use plugin_core::account_schema::AccountSchema;
use plugin_core::error::PluginError;
use plugin_core::manifest::PluginManifest;
use plugin_core::shim::FfiSyncAdapter;
use plugin_core::PluginManager;
use sync_core::SyncAdapter;

use super::SyncPlugins;
use crate::builtin_adapters;

/// The [`SyncPlugins`] of a running app.
pub struct LoadedPlugins<'a>(pub &'a PluginManager);

impl SyncPlugins for LoadedPlugins<'_> {
    fn resolve(&self, adapter_kind: &str) -> Option<(String, AccountSchema)> {
        // The built-in store first. It declares that it can hold the dataset
        // and has no vtable to do it with, so its execution is a plugin's —
        // see `builtin_adapters::sync_plugin_for`. Asked first because no
        // plugin declares its kind, so the lookup below would simply miss and
        // the built-in account could never be a sync target.
        if let Some(found) = builtin_adapters::sync_plugin_for(adapter_kind) {
            return Some(found);
        }
        let plugin = self.0.plugin_for_adapter_kind(adapter_kind)?;
        let schema = plugin.manifest.account.clone()?;
        Some((plugin.manifest.id.clone(), schema))
    }

    fn manifest(&self, adapter_kind: &str) -> Option<PluginManifest> {
        if let Some(own) = builtin_adapters::own_store(adapter_kind) {
            return Some(own.clone());
        }
        let plugin = self.0.any_plugin_for_adapter_kind(adapter_kind)?;
        Some(plugin.manifest.clone())
    }

    fn open(&self, plugin_id: &str, config_json: String) -> Result<Arc<dyn SyncAdapter>, String> {
        // The built-in store's sync half is linked in, not loaded.
        if let Some(built) = builtin_adapters::open_sync(plugin_id, &config_json) {
            return built;
        }
        let plugin = self
            .0
            .get(plugin_id)
            .ok_or_else(|| format!("plugin {plugin_id} is not loaded"))?;
        let instance = self
            .0
            .open_instance(plugin, &config_json)
            .map_err(|err| match err {
                // The plugin's own complaint, without the id in front.
                PluginError::InstanceOpen { message, .. } => message,
                other => other.to_string(),
            })?;
        let adapter = FfiSyncAdapter::new(instance)
            .ok_or_else(|| format!("plugin {plugin_id} has no SyncAdapter surface"))?;
        Ok(Arc::new(adapter))
    }

    fn single_instance(&self, adapter_kind: &str) -> bool {
        builtin_adapters::single_instance(self.0, adapter_kind)
    }
}
