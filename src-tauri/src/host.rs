//! The host of this desktop (`aperio_host`): what it is opened with, the one
//! command the window asks it through, and the one event the window hears it by.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use aperio_host::{Host, HostEvent, HostObserver, Setup};
use host_core::sync_log::SyncTrigger;
use plugin_core::PluginManager;
use tauri::{AppHandle, Emitter, State};
use tracing::{info, warn};

use crate::logging::LogState;
use crate::secrets::KeyringSecretStore;

/// Carries every [`HostEvent`] to the window (`src/api/host.ts`).
const HOST_EVENT: &str = "host-event";

/// How long whoever quits is made to wait for the last push.
const EXIT_PATIENCE: Duration = Duration::from_secs(10);

/// The window, which hears what the host tells. It comes up after the host is open, and the
/// host tells nothing before it is started.
#[derive(Default)]
pub struct Listeners(OnceLock<AppHandle>);

impl Listeners {
    pub fn listen(&self, app: AppHandle) {
        let _ = self.0.set(app);
    }
}

impl HostObserver for Listeners {
    fn told(&self, event: HostEvent) {
        let Some(app) = self.0.get() else { return };
        if let Err(err) = app.emit(HOST_EVENT, &event) {
            warn!(?err, "the window could not be told of a change");
        }
    }
}

/// Open the host over the database in `data_dir`.
///
/// # Panics
///
/// Where the database does not open: there is nothing to show without it.
pub fn open(
    data_dir: &Path,
    plugins: Arc<PluginManager>,
    logs: Arc<LogState>,
    listeners: &Arc<Listeners>,
) -> Arc<Host> {
    // The host lives in Tauri's runtime, and nothing before `app.run()` is inside it.
    let runtime = tauri::async_runtime::handle();
    let _inside = runtime.inner().enter();
    Host::open(Setup {
        db_path: data_dir.join("aperio.sqlite"),
        secrets: Arc::new(KeyringSecretStore),
        plugins,
        logs,
        observer: Arc::clone(listeners) as _,
    })
    .expect("failed to open local database")
}

/// Ask the host for `name`. The arguments come and the answer goes as JSON
/// ([`Host::call`]): what went wrong is in the answer, so the command itself
/// never fails.
#[tauri::command]
pub async fn host_call(
    host: State<'_, Arc<Host>>,
    name: String,
    arguments: String,
) -> tauri::Result<String> {
    Ok(host.call(&name, &arguments).await)
}

/// Send what is new here before the app ends (DESIGN.md §19.8), so that the next
/// device does not see this one as it was days ago. Only that: what a round
/// would fetch, nobody sees any more. A hung network drive holds the end up for
/// at most [`EXIT_PATIENCE`].
pub fn push_before_exit(host: &Host) {
    if !host.syncs() {
        return;
    }
    tauri::async_runtime::block_on(async {
        match tokio::time::timeout(EXIT_PATIENCE, host.push(SyncTrigger::AppExit)).await {
            Ok(Ok(pushed)) => info!(pushed, "sent what was new before the end"),
            Ok(Err(err)) => warn!(%err, "what was new could not be sent before the end"),
            Err(_) => warn!("sending what is new took too long; ending without"),
        }
    });
}
