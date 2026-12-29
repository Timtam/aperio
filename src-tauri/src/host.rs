//! The host of this desktop (`aperio_host`): what it is opened with, the one
//! command the window asks it through, and the one event the window hears it by.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use aperio_host::{Host, HostEvent, HostObserver, Setup};
use host_core::sync_log::SyncTrigger;
use host_core::write_notice::WriteNotice;
use plugin_core::PluginManager;
use tauri::{AppHandle, Emitter, State};
use tracing::{info, warn};

use crate::logging::LogState;
use crate::reminders::{ReminderScheduler, SchedulerHandle};
use crate::secrets::KeyringSecretStore;

/// Carries every [`HostEvent`] to the window (`src/api/host.ts`).
const HOST_EVENT: &str = "host-event";

/// How long whoever quits is made to wait for the last push.
const EXIT_PATIENCE: Duration = Duration::from_secs(10);

/// Who hears what the host tells: the window, and what plans the reminders. Both
/// come up after the host is open, and it tells nothing before it is started.
#[derive(Default)]
pub struct Listeners {
    app: OnceLock<AppHandle>,
    reminders: OnceLock<SchedulerHandle>,
}

impl Listeners {
    pub fn listen(&self, app: AppHandle, reminders: SchedulerHandle) {
        let _ = self.app.set(app);
        let _ = self.reminders.set(reminders);
    }

    fn planner(&self, tell: impl FnOnce(&ReminderScheduler)) {
        if let Some(reminders) = self.reminders.get() {
            tell(reminders);
        }
    }
}

impl HostObserver for Listeners {
    fn told(&self, event: HostEvent) {
        // What changed at a provider rings as it stands there now.
        if let HostEvent::CacheUpdated(changed) = &event {
            self.planner(|reminders| {
                reminders.external_container_changed(&changed.scope, &changed.container_id);
            });
        }
        let Some(app) = self.app.get() else { return };
        if let Err(err) = app.emit(HOST_EVENT, &event) {
            warn!(?err, "the window could not be told of a change");
        }
    }
}

/// The planner reads a written container again and plans at once.
impl WriteNotice for Listeners {
    fn external_list_written(&self, list_id: &str) {
        self.planner(|reminders| reminders.external_task_list_written(list_id));
    }

    fn external_calendar_written(&self, calendar_id: &str) {
        self.planner(|reminders| reminders.external_calendar_written(calendar_id));
    }

    fn external_list_removed(&self, list_id: &str) {
        self.planner(|reminders| reminders.external_task_list_removed(list_id));
    }

    fn external_calendar_removed(&self, calendar_id: &str) {
        self.planner(|reminders| reminders.external_calendar_removed(calendar_id));
    }

    fn contacts_changed(&self) {
        self.planner(ReminderScheduler::contacts_changed);
    }

    fn changed(&self) {
        self.planner(ReminderScheduler::invalidate);
    }

    fn accounts_changed(&self) {
        self.planner(ReminderScheduler::accounts_changed);
    }

    /// What is planned of the external calendars was planned under what was set
    /// before, a default reminder among it.
    fn reminders_changed(&self) {
        self.planner(|reminders| {
            reminders.invalidate_external_cache();
            reminders.invalidate();
        });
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
        version: env!("CARGO_PKG_VERSION"),
        secrets: Arc::new(KeyringSecretStore),
        plugins,
        logs,
        observer: Arc::clone(listeners) as _,
        notice: Arc::clone(listeners) as _,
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
