//! What the tests of the shared write paths stand on: the real local store,
//! cache and sync log, and a notice that records what it hears.

use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use adapter_local::LocalAdapter;
use cal_core::operation::{Asked, SavedBy};
use cal_core::{CalendarFeature, ContactsFeature, Event, TasksFeature};
use plugin_core::{PluginManager, PluginManifest};
use sync_core::DeviceId;
use tempfile::TempDir;

use crate::cache::{CacheObserver, CacheRefreshStatus, CacheStore, CacheUpdatedPayload};
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;
use crate::operations::Operations;
use crate::registry::AdapterRegistry;
use crate::write_notice::WriteNotice;

/// What the host's scheduling heard, in order.
#[derive(Default)]
pub struct Heard(Mutex<Vec<String>>);

impl Heard {
    fn push(&self, what: String) {
        self.0.lock().unwrap().push(what);
    }

    /// What it heard since it was asked last.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

impl WriteNotice for Heard {
    fn external_list_written(&self, list_id: &str) {
        self.push(format!("written {list_id}"));
    }
    fn external_calendar_written(&self, calendar_id: &str) {
        self.push(format!("written {calendar_id}"));
    }
    fn external_list_removed(&self, list_id: &str) {
        self.push(format!("removed {list_id}"));
    }
    fn external_calendar_removed(&self, calendar_id: &str) {
        self.push(format!("removed calendar {calendar_id}"));
    }
    fn contacts_changed(&self) {
        self.push("contacts changed".into());
    }
    fn changed(&self) {
        self.push("changed".into());
    }
    fn accounts_changed(&self) {
        self.push("accounts changed".into());
    }
    fn reminders_changed(&self) {
        self.push("reminders changed".into());
    }
}

/// Which containers the views were told to show anew.
#[derive(Default)]
pub struct Views(Mutex<Vec<CacheUpdatedPayload>>);

impl Views {
    /// What they were told since they were asked last, each once.
    pub fn take(&self) -> Vec<String> {
        let told = std::mem::take(&mut *self.0.lock().unwrap());
        let mut told: Vec<_> = told.into_iter().map(|update| update.container_id).collect();
        told.sort();
        told.dedup();
        told
    }

    /// The scopes whose listing they were told to show anew since they were asked last.
    pub fn listings(&self) -> Vec<String> {
        let told = std::mem::take(&mut *self.0.lock().unwrap());
        let listings = told.into_iter().filter(|it| it.container_id.is_empty());
        listings.map(|update| update.scope).collect()
    }
}

impl CacheObserver for Views {
    fn cache_updated(&self, update: &CacheUpdatedPayload) {
        self.0.lock().unwrap().push(update.clone());
    }
    fn refresh_status(&self, _: &CacheRefreshStatus) {}
    fn pending_changed(&self) {}
}

/// Nobody shows anything here.
pub struct NoViews;

impl CacheObserver for NoViews {
    fn cache_updated(&self, _: &CacheUpdatedPayload) {}
    fn refresh_status(&self, _: &CacheRefreshStatus) {}
    fn pending_changed(&self) {}
}

/// A manager that knows CalDAV, whose manifest says what its calendars take.
pub fn knows_caldav() -> &'static PluginManager {
    static PLUGINS: LazyLock<PluginManager> = LazyLock::new(|| {
        let plugins = PluginManager::new("0.1.0");
        learns_caldav(&plugins);
        plugins
    });
    &PLUGINS
}

/// `plugins` knows CalDAV from now on.
pub fn learns_caldav(plugins: &PluginManager) {
    let manifest = PluginManifest::from_bytes(adapter_caldav_plugin::MANIFEST);
    // Leaked for the life of the process, as every descriptor is.
    let descriptor = unsafe { adapter_caldav_plugin::build_descriptor() };
    let destroy = adapter_caldav_plugin::DESTROY_FN;
    let registered = plugins.register_static(manifest.unwrap(), descriptor, destroy);
    registered.unwrap();
}

/// The same of Webex, which makes meetings.
pub fn learns_webex(plugins: &PluginManager) {
    let manifest = PluginManifest::from_bytes(adapter_webex_plugin::MANIFEST);
    // Leaked as well.
    let descriptor = unsafe { adapter_webex_plugin::build_descriptor() };
    let destroy = adapter_webex_plugin::DESTROY_FN;
    let registered = plugins.register_static(manifest.unwrap(), descriptor, destroy);
    registered.unwrap();
}

/// A manager that knows Google, whose manifest says what its lists keep of a task.
pub fn with_google() -> PluginManager {
    let plugins = PluginManager::new("0.1.0");
    let manifest = PluginManifest::from_bytes(adapter_google_plugin::MANIFEST);
    let descriptor = unsafe { adapter_google_plugin::build_descriptor() };
    let destroy = adapter_google_plugin::DESTROY_FN;
    let registered = plugins.register_static(manifest.unwrap(), descriptor, destroy);
    registered.unwrap();
    plugins
}

/// Siri asks for something, under the id its request has.
pub fn spoken() -> Asked {
    Asked {
        by: SavedBy::Widget,
        request: Some("6F9619FF-8B86-4D01-B42D-00CF4FC964FF".into()),
    }
}

/// The sync log of a device whose data lies in `dir`.
pub fn event_log(dir: &Path) -> Arc<EventLogWriter> {
    EventLogWriter::spawn(dir.to_path_buf(), DeviceId::from_string("device-a".into()))
}

pub struct Store {
    pub db: DbHandle,
    pub local: LocalAdapter,
    pub registry: Arc<AdapterRegistry>,
    pub cache: Arc<CacheStore>,
    pub log: Arc<EventLogWriter>,
    /// The changes that wait.
    pub operations: Arc<Operations>,
    /// Those that hear of them.
    pub views: Arc<Views>,
    pub heard: Heard,
    /// Last, so that the database is closed when its folder goes: Windows keeps the
    /// folder of an open file.
    pub tmp: TempDir,
}

impl Store {
    /// Must run inside a Tokio runtime: the sync log starts its writer task.
    pub fn new() -> Self {
        let tmp = TempDir::new().unwrap();
        let db = DbHandle::open(tmp.path().join("test.sqlite")).unwrap();
        let log = event_log(tmp.path());
        let registry = Arc::new(AdapterRegistry::new(
            Arc::new(with_google()),
            Arc::new(sync_engine::test_support::FakeSecrets::default()),
        ));
        let cache = Arc::new(CacheStore::new(db.clone()));
        let views = Arc::new(Views::default());
        let operations = Arc::new(Operations::new(
            registry.clone(),
            cache.clone(),
            db.clone(),
            log.clone(),
            views.clone(),
        ));
        Self {
            local: LocalAdapter::new(db.shared()),
            heard: Heard::default(),
            tmp,
            db,
            registry,
            cache,
            log,
            operations,
            views,
        }
    }

    /// The row of an external account of `kind`.
    pub fn account_row(&self, account: &str, kind: &str) {
        let insert = "INSERT INTO accounts
            (id, adapter_kind, display_name, config_json, created_at, updated_at)
            VALUES (?1, ?2, 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')";
        self.db
            .with_conn(|c| c.execute(insert, [account, kind]))
            .unwrap();
    }

    /// An external account of `kind` with `provider` serving the task `lists`.
    pub fn task_account(
        &self,
        account: &str,
        kind: &str,
        provider: Arc<dyn TasksFeature>,
        lists: &[&str],
    ) {
        self.account_row(account, kind);
        self.registry
            .register_host_adapter(account, None, Some(provider));
        for list in lists {
            self.registry.note_task_list_route(list, account);
        }
    }

    /// [`Self::task_account`] for `calendars`.
    pub fn calendar_account(
        &self,
        account: &str,
        kind: &str,
        provider: Arc<dyn CalendarFeature>,
        calendars: &[&str],
    ) {
        self.account_row(account, kind);
        self.registry
            .register_host_adapter(account, Some(provider), None);
        for calendar in calendars {
            self.registry.note_calendar_route(calendar, account);
        }
    }

    /// [`Self::task_account`] for the address `books`.
    pub fn contact_account(
        &self,
        account: &str,
        kind: &str,
        provider: Arc<dyn ContactsFeature>,
        books: &[&str],
    ) {
        self.account_row(account, kind);
        self.registry.register_host_contacts(account, provider);
        for book in books {
            self.registry.note_contact_list_route(book, account);
        }
    }

    /// Everything the sync log holds once it wrote all it was given.
    pub async fn log_text(&self) -> String {
        assert!(self.log.flush().await, "the event-log writer stopped");
        let pending = self.tmp.path().join("sync").join("log").join("pending");
        let Ok(dir) = std::fs::read_dir(&pending) else {
            return String::new();
        };
        dir.map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
            .collect()
    }

    /// What was told to the other devices, in order: each change's type and the
    /// id it is about.
    pub async fn told(&self) -> Vec<String> {
        let text = self.log_text().await;
        let line = |line: &str| {
            let line: serde_json::Value = serde_json::from_str(line).unwrap();
            let id = line["payload"]["id"].as_str().unwrap().to_string();
            format!("{} {id}", line["type"].as_str().unwrap())
        };
        text.lines().filter(|l| !l.is_empty()).map(line).collect()
    }
}

/// The event `id` of `calendar`, an hour on a Monday morning.
pub fn event(id: &str, calendar: &str) -> Event {
    serde_json::from_value(serde_json::json!({
        "id": id, "calendar_id": calendar, "title": "Standup",
        "description": null, "location": null,
        "start": "2026-08-03T08:00:00Z", "end": "2026-08-03T09:00:00Z", "all_day": false,
        "recurrence": null, "color_label": null, "reminders": [], "sound": null,
        "attendees": [], "created_at": "2026-08-01T00:00:00Z",
        "updated_at": "2026-08-01T00:00:00Z", "etag": null
    }))
    .unwrap()
}
