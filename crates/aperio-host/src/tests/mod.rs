//! The host as a frontend meets it: asked by name, with JSON in and out. One
//! file per table of calls.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use host_core::accounts::AccountsRepo;
use host_core::cache::{CacheObserver, CacheRefreshStatus, CacheUpdatedPayload};
use host_core::contact_sync::{ContactSyncObserver, ContactsSyncedPayload};
use host_core::sync_target::LoadedPlugins;
use host_core::user_prefs::UserPrefsRepo;
use plugin_core::PluginManager;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use sync_engine::test_support::FakeSecrets;
use sync_engine::{SecretSlot, SecretStore};

use crate::{Host, LogSink, Setup};

mod accounts;
mod contacts;
mod device;
mod error;
mod events;
mod invitations;
mod labels;
mod people;
mod refresh;
mod reminders;
mod settings;
mod sync;
mod tables;
mod tasks;

/// Why a call was refused, as a frontend reads it.
#[derive(Debug, PartialEq, serde::Deserialize)]
struct Refused {
    code: String,
    message: String,
}

/// A host on a runtime of its own, in a folder of its own.
struct Opened {
    host: Arc<Host>,
    runtime: tokio::runtime::Runtime,
    secrets: Arc<FakeSecrets>,
    logs: Arc<Log>,
}

impl std::ops::Deref for Opened {
    type Target = Host;

    fn deref(&self) -> &Host {
        &self.host
    }
}

impl Opened {
    fn ask(&self, name: &str, arguments: Value) -> Result<Value, Refused> {
        let answer = self
            .runtime
            .block_on(self.host.call(name, &arguments.to_string()));
        let mut answer: Value = serde_json::from_str(&answer).unwrap();
        match answer.get_mut("ok") {
            Some(ok) => Ok(ok.take()),
            None => Err(serde_json::from_value(answer["error"].take()).unwrap()),
        }
    }

    /// [`Opened::ask`] for an answer read as what it is.
    fn ask_as<T: DeserializeOwned>(&self, name: &str, arguments: Value) -> Result<T, Refused> {
        self.ask(name, arguments)
            .map(|answer| serde_json::from_value(answer).unwrap())
    }
}

/// The log of the tests: a folder, and the level last set.
#[derive(Default)]
struct Log {
    dir: PathBuf,
    level: std::sync::Mutex<Option<String>>,
}

impl LogSink for Log {
    fn dir(&self) -> Option<PathBuf> {
        Some(self.dir.clone())
    }

    fn set_level(&self, level: &str) {
        *self.level.lock().unwrap() = Some(level.to_string());
    }
}

struct Unheard;

impl CacheObserver for Unheard {
    fn cache_updated(&self, _: &CacheUpdatedPayload) {}
    fn refresh_status(&self, _: &CacheRefreshStatus) {}
    fn pending_changed(&self) {}
}

impl ContactSyncObserver for Unheard {
    fn contacts_synced(&self, _: &ContactsSyncedPayload) {}
}

/// The host over the database at `db_path`, telling `observer`.
fn open_telling(
    db_path: &Path,
    secrets: Arc<FakeSecrets>,
    observer: Arc<dyn CacheObserver>,
) -> Opened {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let plugins = Arc::new(PluginManager::new(env!("CARGO_PKG_VERSION")));
    host_plugins::register_all_static(&plugins).unwrap();
    let logs = Arc::new(Log {
        dir: db_path.with_file_name("logs"),
        ..Log::default()
    });
    let host = {
        let _inside = runtime.enter();
        Host::open(Setup {
            db_path: db_path.to_path_buf(),
            version: env!("CARGO_PKG_VERSION"),
            secrets: Arc::clone(&secrets) as _,
            plugins,
            logs: Arc::clone(&logs) as _,
            observer,
            contacts_observer: Arc::new(Unheard),
        })
        .unwrap()
    };
    Opened {
        host,
        runtime,
        secrets,
        logs,
    }
}

fn open_at(db_path: &Path, secrets: Arc<FakeSecrets>) -> Opened {
    open_telling(db_path, secrets, Arc::new(Unheard))
}

/// The folder goes last: bind it before the host.
fn open_host() -> (tempfile::TempDir, Opened) {
    let dir = tempfile::tempdir().unwrap();
    let host = open_named(&dir, "aperio");
    (dir, host)
}

fn open_named(dir: &tempfile::TempDir, name: &str) -> Opened {
    open_at(&dir.path().join(format!("{name}.sqlite")), Arc::default())
}

/// Sync `host` through `folder`: the folder of the built-in store, written as
/// the connect form writes it, and then what the sync screen does with it. No
/// `meta.json` and no device in it until the first round.
fn sync_into_folder(host: &Opened, folder: &Path) {
    let shared = host.db.shared();
    let values = json!({ "remote_root": folder.to_string_lossy() });
    host_core::sync_target::connect(
        &UserPrefsRepo::new(&shared),
        &AccountsRepo::new(&shared),
        host.secret_store.as_ref(),
        &LoadedPlugins(&host.plugin_manager),
        "local",
        values.as_object().unwrap(),
    )
    .unwrap();
    host.ask("select_sync_account", json!({ "account_id": "local" }))
        .unwrap();
}

/// Adds an account at a task server that is never reached, and answers its id.
fn with_tasks(host: &Opened, name: &str) -> String {
    let request = json!({
        "adapter_kind": "vikunja",
        "display_name": name,
        "values": { "server_url": "https://vikunja.example.invalid/", "token": "tok_123" },
    });
    id_of(
        &host
            .ask("connect_account", json!({ "request": request }))
            .unwrap(),
    )
}

fn id_of(row: &Value) -> String {
    row["id"].as_str().unwrap().to_string()
}

/// The row with the id `id`, or `null` where it is not in the list.
fn row<'a>(rows: &'a Value, id: &str) -> &'a Value {
    let mut rows = rows.as_array().unwrap().iter();
    rows.find(|row| row["id"] == id).unwrap_or(&Value::Null)
}

/// The code and the object of a core error, which its message carries.
fn core_object(refused: &Refused) -> (&str, Value) {
    let object = serde_json::from_str(&refused.message)
        .unwrap_or_else(|err| panic!("{refused:?} carries no object: {err}"));
    (&refused.code, object)
}

/// What a busy provider says to a request.
fn busy() -> cal_core::Error {
    cal_core::Error::provider_busy(
        cal_core::BusyDetail::TooManyRequests,
        cal_core::BusyReach::Account,
    )
}

/// A save that stands in part at `step`, its later request turned away by a
/// busy provider.
fn partly_saved(step: &str) -> cal_core::Error {
    busy().after_landed(step)
}

fn make_calendar(host: &Opened) -> String {
    id_of(
        &host
            .ask("create_calendar", json!({ "name": "Cal" }))
            .unwrap(),
    )
}

/// The least an event is made of.
fn new_event(calendar: &str, title: &str) -> Value {
    json!({
        "calendar_id": calendar, "title": title, "description": null, "location": null,
        "start": "2026-06-20T09:00:00Z", "end": "2026-06-20T09:30:00Z", "all_day": false,
        "recurrence": null, "color_label": null, "reminders": [], "sound": null, "attendees": []
    })
}

/// A month around [`new_event`].
fn covering_range(calendar: &str) -> Value {
    json!({
        "calendar_id": calendar,
        "start": "2026-06-01T00:00:00Z", "end": "2026-07-01T00:00:00Z"
    })
}

/// A task as a surface hands it in.
fn a_task(id: &str, list_id: &str) -> Value {
    json!({
        "id": id, "list_id": list_id, "title": "Einkaufen", "description": null,
        "status": "open", "priority": "medium", "scheduled_date": null,
        "scheduled_time": null, "scheduled_end_time": null, "deadline_date": null,
        "deadline_time": null, "recurrence": null, "resurface_date": null,
        "series_id": null, "parent_id": null, "section_id": null, "color_label": null,
        "reminders": [], "sound": null, "deadline_reminder_days": null,
        "created_at": "2026-05-01T00:00:00Z", "updated_at": "2026-05-01T00:00:00Z",
        "completed_at": null, "etag": null
    })
}

fn deletion_of(task: &Value) -> Value {
    json!({ "task": task, "today": "2026-05-01" })
}

/// Wait until what the host noted for the sync is on disk: it is written on a
/// task of its own. Several changes are there once the files stop growing;
/// after the first byte, a slow machine pushed only some of them.
fn wait_for_pending(dir: &tempfile::TempDir) {
    let pending = dir.path().join("sync").join("log").join("pending");
    let total = || -> u64 {
        std::fs::read_dir(&pending)
            .map(|es| {
                es.flatten()
                    .filter_map(|e| std::fs::metadata(e.path()).ok())
                    .map(|m| m.len())
                    .sum()
            })
            .unwrap_or(0)
    };
    let mut last = 0u64;
    let mut stable = 0u32;
    for _ in 0..200 {
        let bytes = total();
        if bytes > 0 && bytes == last {
            stable += 1;
            if stable >= 3 {
                return;
            }
        } else {
            stable = 0;
        }
        last = bytes;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
