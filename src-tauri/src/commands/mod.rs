//! What the window asks of the desktop itself: its notifications, its menus, its
//! plugins, the mail program. Everything about your data it asks the host, by
//! name, through one command ([`crate::host::host_call`]).

mod accounts;
mod context_menu;
mod device;
mod external;
mod invitations;
mod logs;
mod plugins;
mod reminders;
mod sounds;

use plugin_core::PluginManager;
use serde_json::Value;

pub use accounts::*;
pub use context_menu::*;
pub use device::*;
pub use external::*;
pub use invitations::*;
pub use logs::*;
pub use plugins::*;
pub use reminders::*;
pub use sounds::*;

/// What a command refuses with: the host's error, so that the window reads one
/// kind of it.
pub use aperio_host::{HostError as CommandError, HostResult as CommandResult};

/// Run a plugin's own sign-in, which opens the browser and waits for it, and
/// hand back what it brought. The shape is the provider's.
pub async fn run_plugin_auth(
    plugin_manager: &PluginManager,
    plugin_id: &str,
    args_json: Value,
) -> CommandResult<Value> {
    let bytes = plugin_manager
        .interactive_auth(plugin_id, &args_json.to_string())
        .await?;
    serde_json::from_slice(&bytes).map_err(|e| {
        CommandError::new(
            "protocol",
            format!("plugin {plugin_id} returned non-JSON token blob: {e}"),
        )
    })
}
