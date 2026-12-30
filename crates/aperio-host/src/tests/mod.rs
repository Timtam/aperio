//! The host as a frontend meets it: asked by name, with JSON in and out. One
//! file per table of calls.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use host_core::accounts::AccountsRepo;
use host_core::cache::SyncScope;
use host_core::sync_target::LoadedPlugins;
use host_core::user_prefs::UserPrefsRepo;
use host_core::write_notice::WriteNotice;
use plugin_core::PluginManager;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use sync_engine::test_support::FakeSecrets;
use sync_engine::{SecretSlot, SecretStore};

use crate::{Host, HostEvent, HostObserver, LogSink, Setup};

mod accounts;
mod contacts;
mod containers;
mod day_start;
mod device;
mod error;
mod event_groups;
mod events;
mod files;
mod invitations;
mod labels;
mod overview;
mod pending;
mod people;
mod refresh;
mod reminders;
mod rounds;
mod settings;
mod sync;
mod tables;
mod tasks;
mod visibility;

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
    heard: Arc<Heard>,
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

    /// Save what an editor makes of the event `opened`, whole, with the reminders `private`
    /// that only Aperio knows.
    fn edit(&self, opened: &Value, now: &Value, private: Value) -> Value {
        let text = |field: &str| now[field].as_str().unwrap_or_default();
        let edited = json!({
            "calendar_id": now["calendar_id"], "title": now["title"],
            "location": text("location"), "description": text("description"),
            "start": now["start"], "end": now["end"], "all_day": now["all_day"],
            "tzid": now["tzid"], "end_tzid": now["end_tzid"], "repeat": {},
            "color_label": now["color_label"], "reminders": now["reminders"],
            "attendees": now["attendees"], "notify": false, "by_file": false,
        });
        let event = json!({
            "opened": { "shown": opened, "scope": "series" }, "edited": edited,
            "private_reminders": private, "language": "de",
        });
        let said = json!({ "answers": {}, "go": true });
        self.ask("save_event", json!({ "event": event, "said": said }))
            .unwrap()
    }

    /// Delete an event, or its occurrence at `occurrence`, as somebody does who is
    /// sure of it.
    fn delete_event(&self, id: &str, calendar: &str, occurrence: Option<&str>) -> Value {
        let removal = json!({
            "event_id": id, "calendar_id": calendar, "title": "", "occurrence": occurrence,
            "language": "en", "answers": { "sure": "yes", "reach": "occurrence" }, "go": true,
        });
        self.ask("remove_event", json!({ "removal": removal }))
            .unwrap()
    }

    /// What it told of `kind` since this was last asked for anything.
    fn told(&self, kind: &str) -> Vec<Value> {
        let events = std::mem::take(&mut *self.heard.events.lock().unwrap());
        let of_kind = events.into_iter().filter(|event| event["kind"] == kind);
        of_kind.map(|mut event| event["of"].take()).collect()
    }

    /// What it asked of the reminders since this was last asked.
    fn noticed(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.heard.notices.lock().unwrap())
    }
}

/// The log of the tests: a folder, and the level last set.
#[derive(Default)]
struct Log {
    dir: PathBuf,
    level: Mutex<Option<String>>,
}

impl LogSink for Log {
    fn dir(&self) -> Option<PathBuf> {
        Some(self.dir.clone())
    }

    fn set_level(&self, level: &str) {
        *self.level.lock().unwrap() = Some(level.to_string());
    }
}

/// All the host told by itself, and what it asked of the reminders.
#[derive(Default)]
struct Heard {
    events: Mutex<Vec<Value>>,
    notices: Mutex<Vec<&'static str>>,
}

impl HostObserver for Heard {
    fn told(&self, event: HostEvent) {
        let event = serde_json::to_value(event).unwrap();
        self.events.lock().unwrap().push(event);
    }
}

impl WriteNotice for Heard {
    fn external_list_written(&self, _: &str) {}
    fn external_calendar_written(&self, _: &str) {
        self.notices.lock().unwrap().push("calendar");
    }
    fn external_list_removed(&self, _: &str) {}
    fn external_calendar_removed(&self, _: &str) {}
    fn contacts_changed(&self) {}
    fn changed(&self) {
        self.notices.lock().unwrap().push("changed");
    }
    fn accounts_changed(&self) {
        self.notices.lock().unwrap().push("accounts");
    }
    fn reminders_changed(&self) {
        self.notices.lock().unwrap().push("reminders");
    }
}

/// The host over the database at `db_path`.
fn open_at(db_path: &Path, secrets: Arc<FakeSecrets>) -> Opened {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let plugins = Arc::new(PluginManager::new(cal_core::VERSION));
    host_plugins::register_all_static(&plugins).unwrap();
    let logs = Arc::new(Log {
        dir: db_path.with_file_name("logs"),
        ..Log::default()
    });
    let heard = Arc::new(Heard::default());
    let host = {
        let _inside = runtime.enter();
        let setup = Setup {
            db_path: db_path.to_path_buf(),
            secrets: Arc::clone(&secrets) as _,
            plugins,
            logs: Arc::clone(&logs) as _,
            observer: Arc::clone(&heard) as _,
        };
        Host::open_noticed(setup, |_| Arc::clone(&heard) as _).unwrap()
    };
    Opened {
        host,
        runtime,
        secrets,
        logs,
        heard,
    }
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
    let place = json!({ "at": "account", "account_id": "local" });
    let chosen = agreeing(host, "choose_sync_place", json!({ "place": place }));
    assert_eq!(chosen["stands"], "whole", "{chosen}");
}

/// What comes of `call` for whoever agrees to all it asks.
fn agreeing(host: &Opened, call: &str, mut args: Value) -> Value {
    args["said"] = json!({ "answers": {}, "go": false });
    loop {
        let step = host.ask(call, args.clone()).unwrap();
        if step["step"] == "ask" {
            let question = step["id"].as_str().unwrap();
            args["said"]["answers"][question] = step["choices"][0]["id"].clone();
        } else if step["step"] != "ready" {
            return step;
        }
        args["said"]["go"] = json!(step["step"] == "ready" || step["then"].is_object());
    }
}

/// Adds an account at a task server that is never reached, and answers its id.
fn with_tasks(host: &Opened, name: &str) -> String {
    let server = "https://vikunja.example.invalid/";
    let values = json!({ "server_url": server, "token": "tok_123" });
    added(host, "vikunja", name, values)
}

/// Adds an account of `kind`, and answers its id.
fn added(host: &Opened, kind: &str, name: &str, values: Value) -> String {
    let form = json!({ "opens": "new", "adapter_kind": kind });
    let save = json!({ "form": form, "name": name, "values": values });
    let added = host.ask("save_account", json!({ "save": save })).unwrap();
    assert_eq!(added["stands"], "whole", "{added}");
    id_of(&added["account"])
}

/// Hide a calendar, a task list or an address book on this device.
fn hide(host: &Opened, kind: &str, id: &str) -> Value {
    host.ask("show", json!({ "kind": kind, "ids": [id], "shown": false }))
        .unwrap()
}

fn show(host: &Opened, kind: &str, id: &str) -> Value {
    host.ask("show", json!({ "kind": kind, "ids": [id], "shown": true }))
        .unwrap()
}

/// Asks until `over`, but not for ever: a stall fails loudly.
fn within(limit: Duration, mut over: impl FnMut() -> bool) -> bool {
    let began = Instant::now();
    while began.elapsed() < limit {
        if over() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// Waits until the task lists of `accounts` were asked for, in vain, and the
/// pass that did it is over.
fn read_through(host: &Opened, accounts: &[&String]) -> bool {
    let failed = |account: &&String| {
        host.cache
            .get_sync_state(account, SyncScope::TaskLists, "")
            .unwrap()
            .is_some_and(|state| state.last_error.is_some())
    };
    within(Duration::from_secs(30), || {
        let status = host.ask("get_cache_refresh_status", json!({})).unwrap();
        accounts.iter().all(failed) && status["refreshing"] == false
    })
}

/// The accounts of which something cannot be read at the moment.
fn failing(host: &Opened) -> Vec<String> {
    let errors = host.cache.refresh_errors().unwrap();
    errors.into_iter().map(|error| error.account_id).collect()
}

/// Forgets every read there was: the next failure is the first one again.
fn never_read(host: &Opened) {
    let forget = "DELETE FROM cache_sync_state";
    host.db.with_conn(|c| c.execute(forget, [])).unwrap();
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

/// What a calendar, a list or an address book of this device is created with.
fn a_new(kind: &str, name: &str) -> Value {
    let mut new = json!({ "kind": kind, "name": name });
    if kind == "tasks" {
        new["account_id"] = json!("local");
    }
    json!({ "new": new })
}

/// Create one; its id.
fn make(host: &Opened, kind: &str, name: &str) -> String {
    id_of(&host.ask("create_container", a_new(kind, name)).unwrap())
}

fn make_calendar(host: &Opened) -> String {
    make(host, "calendars", "Cal")
}

/// Delete `what` by `call`, once that you are sure is said; what became of it.
fn delete(host: &Opened, call: &str, what: &str, thing: &Value) -> Value {
    let said = json!({ "answers": { "sure": "yes" }, "go": true });
    let done = host
        .ask(call, json!({ what: thing, "said": said }))
        .unwrap();
    assert_eq!(done["step"], "done", "{call}: {done}");
    done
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
