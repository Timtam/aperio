use std::sync::atomic::Ordering;

use cal_core::message::{spoken, Message};
use host_core::accounts::AdapterKind;
use host_core::conflicts::{ConflictKind, ConflictsRepo, NewConflict};
use host_core::credential_sync::PREF_E2E_ENABLED;
use host_core::event_reminders::EventRemindersRepo;
use host_core::sftp_host_keys::UserPrefsHostKeyVerifier;
use host_core::sync_log::{SyncLogEntry, SyncLogRepo};
use host_core::sync_target::select_account;
use sync_core::SyncAdapter;

use super::*;

const PASSPHRASE: &str = "correct horse battery";

/// A device with a folder of its own. The folder goes last.
pub(super) struct Device {
    pub host: Opened,
    pub dir: tempfile::TempDir,
}

impl std::ops::Deref for Device {
    type Target = Opened;

    fn deref(&self) -> &Opened {
        &self.host
    }
}

impl Device {
    fn new() -> Self {
        let (dir, host) = open_host();
        Self { host, dir }
    }

    /// One that syncs into `folder`.
    pub fn into_folder(folder: &tempfile::TempDir) -> Self {
        let device = Self::new();
        sync_into_folder(&device, folder.path());
        device
    }

    /// The app is closed and opened again.
    fn reopened(self) -> Self {
        let Self { host, dir } = self;
        let secrets = Arc::clone(&host.secrets);
        drop(host);
        let host = open_at(&dir.path().join("aperio.sqlite"), secrets);
        Self { host, dir }
    }

    pub fn round(&self) -> Result<Value, Refused> {
        self.ask("sync_now", json!({ "trigger": "manual" }))
    }

    /// A round that sends what was changed here.
    pub fn send(&self) {
        wait_for_pending(&self.dir);
        self.round().unwrap();
    }

    fn status(&self) -> Value {
        self.ask("get_sync_status", json!({})).unwrap()
    }

    /// What it syncs through, in words; `null` where nothing is chosen.
    fn target(&self) -> Value {
        let page = self.ask("sync_page", json!({ "lang": "de" })).unwrap();
        page["through"].clone()
    }

    pub fn log(&self) -> Vec<SyncLogEntry> {
        SyncLogRepo::new(&self.db.shared()).list(50).unwrap()
    }

    pub fn make_list(&self) -> String {
        let list = a_new("tasks", "Shared");
        id_of(&self.ask("create_container", list).unwrap())
    }

    fn make_task(&self, list: &str, title: &str) -> String {
        let task = json!({
            "title": title, "description": null, "status": "open", "priority": "medium",
            "scheduled_date": null, "scheduled_time": null, "deadline_date": null,
            "deadline_time": null, "recurrence": null, "parent_id": null, "color_label": null,
            "reminders": [], "sound": null
        });
        let new = json!({ "list_id": list, "task": task, "asked": { "by": "you" } });
        id_of(&self.ask("create_task", new).unwrap())
    }

    pub fn make_event(&self, title: &str) -> Value {
        let request = new_event(&make_calendar(self), title);
        self.ask("create_event", json!({ "request": request }))
            .unwrap()
    }

    /// How often it has the event.
    fn has_event(&self, event: &Value) -> usize {
        let calendar = event["calendar_id"].as_str().unwrap();
        let events = self.ask("get_events", covering_range(calendar)).unwrap();
        let events = events.as_array().unwrap().iter();
        events.filter(|e| e["id"] == event["id"]).count()
    }
}

/// The built-in store in `folder`, as the wizard describes it.
fn new_in(folder: &tempfile::TempDir, passphrase: Option<&str>) -> Value {
    let values = json!({ "remote_root": folder.path() });
    let place = json!({
        "at": "new", "adapter_kind": "local", "values": values, "device_name": "This device"
    });
    json!({ "place": place, "passphrase": passphrase })
}

/// The built-in store where it is, as the page of the sync chooses it.
fn own_folder() -> Value {
    json!({ "place": { "at": "account", "account_id": "local" } })
}

#[test]
fn a_new_device_syncs_nowhere_and_has_failed_nothing() {
    let device = Device::new();
    let status = device.status();
    assert_eq!(status["configured"], false);
    assert_eq!(status["sustained_failure"], false);
    assert!(status["last_error_code"].is_null(), "{status}");
    // What is changed here is noted all the same, for a sync chosen later.
    device.make_event("Logged");
    wait_for_pending(&device.dir);
    let noted = std::fs::read_dir(device.dir.path().join("sync/log/pending"));
    assert!(noted.unwrap().count() > 0);
}

#[test]
fn a_round_is_in_the_log_until_that_is_cleared() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::into_folder(&folder);
    let log = || device.ask("sync_log", json!({})).unwrap();
    assert_eq!(log(), json!([]));
    device.round().unwrap();
    let rows = log();
    assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
    let by_hand = "dialogs.settings.sync.protocolTriggerManual";
    assert_eq!(rows[0]["trigger"][0]["key"], by_hand);
    assert_eq!(rows[0]["success"], true);
    assert!(rows[0]["took"].is_array());
    agreeing(&device, "clear_sync_log", json!({}));
    assert_eq!(log(), json!([]));
}

/// While a round runs, another one says so and does nothing: no failure to
/// report, and no row in the log.
#[test]
fn a_round_beside_a_running_one_is_no_failure() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::into_folder(&folder);
    let running = device
        .runtime
        .block_on(device.rounds.orchestrator.hold_rounds())
        .expect("held");
    device.told("");
    assert_eq!(device.round().unwrap_err().code, "already_running");
    let told = device.told("sync_status");
    let refused = told.last().unwrap();
    let why = "dialogs.settings.sync.errorAlreadyRunning";
    assert_eq!(refused["said"][0]["key"], why, "{refused}");
    assert_eq!(refused["urgent"], true);
    drop(running);
    assert_eq!(device.log(), []);
    assert!(device.status()["last_error_code"].is_null());
}

#[test]
fn an_account_deleted_through_sync_loses_its_adapter() {
    let (_dir, host) = open_host();
    let account_id = with_tasks(&host, "Tasks");
    assert!(host.registry.has_adapter(&account_id));
    // Deleted on another device: its row is gone.
    AccountsRepo::new(&host.db.shared())
        .delete(&account_id)
        .unwrap();
    host.register_synced_accounts();
    assert!(!host.registry.has_adapter(&account_id));
}

/// An account that arrived through sync is read at once, as an automatic round
/// does it: a provider that cannot be reached is asked once, and not reported
/// after that one time (decision 271).
#[test]
fn an_account_arrived_through_sync_is_warmed_in_an_automatic_round() {
    let (_dir, host) = open_host();
    let account_id = with_tasks(&host, "Tasks");
    // Its row arrived, and no adapter yet.
    assert!(read_through(&host, &[&account_id]));
    host.registry.unregister(&account_id);
    never_read(&host);
    host.register_synced_accounts();
    assert!(host.registry.has_adapter(&account_id));
    assert!(
        read_through(&host, &[&account_id]),
        "the account that arrived was not read"
    );
    assert!(!failing(&host).contains(&account_id));
}

/// The built-in store as the place: the folder is what is chosen, and no second
/// account is made for it.
#[test]
fn choosing_the_built_in_store_makes_it_the_target() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    let accounts = || device.ask("list_accounts", json!({})).unwrap();
    let before = accounts();
    let begun = agreeing(&device, "choose_sync_place", new_in(&folder, None));
    assert_eq!(
        (&begun["stands"], &begun["joined"]),
        (&json!("whole"), &json!(false))
    );
    assert_eq!(accounts(), before);
    let current = || device.ask("sync_page", json!({})).unwrap()["current"].clone();
    assert_eq!(current(), "local");
    device.round().unwrap();
    // Chosen again by its id, as the sync screen does.
    agreeing(&device, "choose_sync_place", own_folder());
    assert_eq!(current(), "local");
}

#[test]
fn what_one_device_makes_is_on_the_other_once() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    assert_eq!(a.status()["configured"], true);
    let event = a.make_event("Across devices");
    let list = a.make_list();
    let task = a.make_task(&list, "Across devices");
    a.send();
    // A second round takes nothing over again.
    for _ in 0..2 {
        b.round().unwrap();
        assert_eq!(b.has_event(&event), 1);
        let lists = b.ask("list_task_lists", json!({})).unwrap();
        assert_eq!(row(&lists, &list)["name"], "Shared");
        let tasks = b.ask("get_tasks", json!({ "list_id": list })).unwrap();
        let ids: Vec<_> = tasks.as_array().unwrap().iter().map(id_of).collect();
        assert_eq!(ids, [task.as_str()]);
    }
}

/// Deleted on one device, an event loses its private reminders on the other
/// too: left there with title and start, they would be given to another event
/// that has the same.
#[test]
fn a_deleted_event_retires_its_private_reminders_on_every_device() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    let event = a.make_event("Zahnarzt");
    let reminder = json!({ "kind": { "type": "relative", "minutes_before": 60 }, "sound": null });
    event_editor::with_private(&a, &event, &reminder);
    let calendar = event["calendar_id"].as_str().unwrap();
    let on_b = || {
        a.send();
        b.round().unwrap();
        let kept = EventRemindersRepo::new(&b.db.shared()).get(calendar, &id_of(&event));
        kept.unwrap().unwrap()
    };
    b.noticed();
    assert_eq!(on_b().title, "Zahnarzt");
    // It rings here too, and what is planned was read without it.
    assert_eq!(b.noticed(), ["reminders"]);

    let done = a.delete_event(&id_of(&event), calendar, None);
    assert_eq!(done["step"], "done", "{done}");
    let retired = on_b();
    assert!(retired.reminders.is_empty(), "{retired:?}");
    assert_eq!((&*retired.title, &*retired.starts_at), ("", ""));
}

/// Once one device has written the dataset anew, another that has everything
/// goes on as before: it is not taken for one that was away too long.
#[test]
fn compacting_leaves_a_device_that_has_everything_alone() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    let list = a.make_list();
    a.make_task(&list, "t");
    a.send();
    b.round().unwrap();
    // And the other way round: both have all there is.
    b.make_task(&list, "t");
    b.send();
    a.round().unwrap();
    a.ask("compact_now", json!({})).unwrap();
    for device in [&b, &a] {
        device.round().unwrap();
        assert!(device.status()["stale_device_since"].is_null());
    }
}

/// One that was away too long takes the whole dataset over by itself with its
/// next round, and asks nobody.
#[test]
fn a_device_away_for_too_long_comes_back_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    let list = a.make_list();
    a.make_task(&list, "t");
    let hide = json!({ "key": "view.showCancelledEvents", "value": "false" });
    a.ask("set_user_pref", hide).unwrap();
    a.send();
    b.round().unwrap();
    a.ask("compact_now", json!({})).unwrap();
    // As compacting marks a device that is behind.
    let path = folder.path().join("meta.json");
    let mut meta: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for device in meta["devices"].as_object_mut().unwrap().values_mut() {
        device["stale"] = json!(true);
    }
    std::fs::write(&path, meta.to_string()).unwrap();

    b.told("");
    b.noticed();
    b.round().unwrap();
    // The settings among it are told, and only those the devices share.
    let told = b.told("settings");
    assert_eq!(told, [json!(["view.showCancelledEvents"])], "{told:?}");
    assert!(b.noticed().contains(&"reminders"));
    assert!(b.status()["stale_device_since"].is_null());
    let lists = b.ask("list_task_lists", json!({})).unwrap();
    assert_eq!(row(&lists, &list)["name"], "Shared");
}

/// What a build of long ago left in the settings is no target: the device comes
/// up syncing nowhere, with no account made of it.
#[test]
fn old_preferences_alone_restore_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    let accounts = |device: &Device| device.ask("list_accounts", json!({})).unwrap();
    let before = accounts(&device);
    let path = folder.path().to_string_lossy();
    for (key, value) in [("kind", "local"), ("local.path", &path)] {
        UserPrefsRepo::new(&device.db.shared())
            .set(&format!("sync.adapter.{key}"), value)
            .unwrap();
    }
    let device = device.reopened();
    assert_eq!(device.status()["configured"], false);
    assert!(device.target().is_null());
    assert_eq!(accounts(&device), before);
}

/// Disconnected, the built-in store stays and the next start syncs nowhere;
/// chosen again, it goes on into the folder it had.
#[test]
fn a_disconnected_folder_stays_so_until_it_is_chosen_again() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::into_folder(&folder).reopened();
    assert_eq!(device.status()["configured"], true, "it is there again");
    agreeing(&device, "disconnect_sync", json!({}));
    assert!(device.target().is_null());
    let accounts = device.ask("list_accounts", json!({})).unwrap();
    assert_eq!(row(&accounts, "local")["adapter_kind"], "local");

    let device = device.reopened();
    assert_eq!(device.status()["configured"], false);
    agreeing(&device, "choose_sync_place", own_folder());
    assert_eq!(device.status()["configured"], true);
}

/// An account that is there for more than the sync stays, with its credential,
/// where the sync is disconnected.
#[test]
fn disconnecting_an_account_that_holds_more_keeps_it() {
    let device = Device::new();
    let account_id = with_tasks(&device, "Tasks");
    select_account(&UserPrefsRepo::new(&device.db.shared()), Some(&account_id)).unwrap();
    assert_eq!(device.target()[0]["slots"]["detail"], "Tasks");
    let said = json!({ "said": { "answers": {}, "go": false } });
    let asked = device.ask("disconnect_sync", said).unwrap();
    let it_stays = "dialogs.settings.sync.adapterDisconnectConfirmKeep";
    assert_eq!(asked["text"][0]["key"], it_stays, "{asked}");
    agreeing(&device, "disconnect_sync", json!({}));
    assert!(device.target().is_null());
    let accounts = device.ask("list_accounts", json!({})).unwrap();
    assert_eq!(row(&accounts, &account_id)["display_name"], "Tasks");
    let token = device.secrets.retrieve(&account_id, SecretSlot::ApiToken);
    assert!(token.is_ok());
}

/// Every byte of the files below `dir`.
fn bytes_below(dir: &Path) -> Vec<u8> {
    let entries = std::fs::read_dir(dir).unwrap().flatten();
    entries
        .flat_map(|entry| match entry.path() {
            path if path.is_dir() => bytes_below(&path),
            path => std::fs::read(path).unwrap(),
        })
        .collect()
}

/// Encrypted, nothing that was sent can be read in the folder, and the device
/// still has its key after a restart.
#[test]
fn an_encrypted_dataset_shows_nothing_and_outlives_a_restart() {
    const TITLE: &str = "TopSecretRendezvous";
    let folder = tempfile::tempdir().unwrap();
    let device = Device::into_folder(&folder);
    device.make_event(TITLE);
    let passphrase = json!({ "passphrase": PASSPHRASE });
    let encrypted = agreeing(&device, "enable_sync_encryption", passphrase);
    assert_eq!(encrypted["stands"], "whole", "{encrypted}");
    assert_eq!(device.status()["e2e_enabled"], true);
    device.send();
    let sent = bytes_below(folder.path());
    assert!(!sent.is_empty());
    let mut windows = sent.windows(TITLE.len());
    assert!(!windows.any(|bytes| bytes == TITLE.as_bytes()));

    let device = device.reopened();
    let status = device.status();
    assert_eq!(
        (&status["configured"], &status["e2e_enabled"]),
        (&json!(true), &json!(true))
    );
    device.round().unwrap();
}

/// A device joins an encrypted dataset with its passphrase, and with no other.
#[test]
fn a_second_device_joins_an_encrypted_dataset_by_its_passphrase() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::into_folder(&folder);
    let event = a.make_event("Across encrypted devices");
    let passphrase = json!({ "passphrase": PASSPHRASE });
    let encrypted = agreeing(&a, "enable_sync_encryption", passphrase);
    assert_eq!(encrypted["stands"], "whole", "{encrypted}");
    a.send();
    let join = |device: &Device, passphrase: &str| {
        let place = new_in(&folder, Some(passphrase));
        agreeing(device, "choose_sync_place", place)
    };
    let refused = join(&Device::new(), "not the passphrase");
    assert_eq!(
        (&refused["stands"], &refused["asks_passphrase"]),
        (&json!("nothing"), &json!(true))
    );
    let b = Device::new();
    b.told("");
    b.noticed();
    let joined = join(&b, PASSPHRASE);
    assert_eq!(joined["joined"], true, "{joined}");
    // What came with it is read anew where it shows, and rings.
    assert!(b.noticed().contains(&"reminders"));
    let told = b.told("cache_updated");
    for scope in [
        "calendars",
        "events",
        "task_lists",
        "sections",
        "tasks",
        "contacts",
    ] {
        let of_all = json!({ "scope": scope, "account_id": "", "container_id": "" });
        assert!(told.contains(&of_all), "{scope}: {told:?}");
    }
    assert_eq!(b.status()["e2e_enabled"], true);
    assert_eq!(b.has_event(&event), 1);
    b.round().unwrap();
}

/// Two devices that synced in places of their own come to one. What is there shows at once on
/// the one that comes, and what only that one had gets to the other, though its own place has
/// long taken it out of the files it still had to send.
#[test]
fn two_datasets_are_merged() {
    let [folder, elsewhere] = [(); 2].map(|()| tempfile::tempdir().unwrap());
    let there = Device::into_folder(&folder);
    let theirs = there.make_event("There");
    there.send();
    let here = Device::into_folder(&elsewhere);
    let ours = here.make_event("Here");
    here.send();
    let here = here.reopened();
    here.round().unwrap();
    here.told("");

    sync_into_folder(&here, folder.path());
    let came = json!({ "scope": "events", "account_id": "", "container_id": "" });
    assert!(here.told("cache_updated").contains(&came));
    here.round().unwrap();
    there.round().unwrap();
    for device in [&here, &there] {
        assert_eq!((device.has_event(&theirs), device.has_event(&ours)), (1, 1));
    }
}

/// A password entered again on one device is the other's too, at once: what it had open would
/// go on being refused with the old one until the next start.
#[test]
fn an_account_signed_in_anew_elsewhere_is_opened_anew() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::into_folder(&folder);
    let account = with_tasks(&a, "Tasks");
    let passphrase = json!({ "passphrase": PASSPHRASE });
    let encrypted = agreeing(&a, "enable_sync_encryption", passphrase);
    assert_eq!(encrypted["stands"], "whole", "{encrypted}");
    a.send();
    let b = Device::new();
    let joined = agreeing(&b, "choose_sync_place", new_in(&folder, Some(PASSPHRASE)));
    assert_eq!(joined["joined"], true, "{joined}");
    b.round().unwrap();
    let open = || {
        let mut adapters = b.registry.snapshot_task_adapters().into_iter();
        adapters.find(|(id, _)| *id == account).expect("open").1
    };
    let before = open();
    let password = |secret: &str| {
        let kept = json!({ "account_id": account, "secret": secret, "lang": "de" });
        let kept = a.ask("set_account_secret", kept).unwrap();
        assert_eq!(kept["stands"], "whole", "{kept}");
        a.send();
        b.round().unwrap();
    };

    // The same once more changes nothing: what its adapter knows stays.
    password("tok_123");
    assert!(Arc::ptr_eq(&before, &open()));
    password("tok_456");
    assert!(!Arc::ptr_eq(&before, &open()));
    let anew = open();
    b.round().unwrap();
    assert!(Arc::ptr_eq(&anew, &open()), "once is enough");

    // So is what syncs through it, if it is what this device syncs through.
    let outdated = || b.rounds.outdated.load(Ordering::SeqCst);
    assert!(!outdated());
    select_account(&UserPrefsRepo::new(&b.db.shared()), Some(&account)).unwrap();
    password("tok_789");
    assert!(outdated());
}

const NAS: &str = "https://nas.example.invalid/";

/// A device that has synced through an account on [`NAS`] since it was opened. There is no
/// such server, so no round of it succeeds.
fn on_a_server() -> (Device, String) {
    let device = Device::new();
    let values = json!({ "url": NAS, "user": "u", "password": "old" });
    let place = added(&device, "storage", "Storage", values);
    select_account(&UserPrefsRepo::new(&device.db.shared()), Some(&place)).unwrap();
    (device.reopened(), place)
}

impl Device {
    /// The adapter of its sync after another password was entered, and a round.
    fn after_password(&self, account: &str, secret: &str) -> Option<Arc<dyn SyncAdapter>> {
        let kept = json!({ "account_id": account, "secret": secret, "lang": "de" });
        let kept = self.ask("set_account_secret", kept).unwrap();
        assert_eq!(kept["stands"], "whole", "{kept}");
        self.after_a_round()
    }

    /// The adapter of its sync after the account's server was changed, and a round.
    fn after_a_move(&self, account: &str, url: &str) -> Option<Arc<dyn SyncAdapter>> {
        let form = json!({ "opens": "account", "account_id": account });
        let values = json!({ "url": url, "user": "u", "password": "moved" });
        let save = json!({ "form": form, "name": "Storage", "values": values });
        let saved = self.ask("save_account", json!({ "save": save })).unwrap();
        assert_eq!(saved["stands"], "whole", "{saved}");
        self.after_a_round()
    }

    fn after_a_round(&self) -> Option<Arc<dyn SyncAdapter>> {
        self.round().unwrap_err();
        self.rounds.orchestrator.adapter_handle()
    }
}

/// The sync does not go on with the password from before until the next start.
#[test]
fn the_sync_takes_a_new_password_at_once() {
    let (device, place) = on_a_server();
    let before = device.after_a_round().expect("open since the start");
    let other = with_tasks(&device, "Tasks");
    let same = device.after_password(&other, "tok_456").unwrap();
    assert!(Arc::ptr_eq(&before, &same));
    let anew = device.after_password(&place, "new").unwrap();
    assert!(!Arc::ptr_eq(&before, &anew));
    let same = device.after_a_round().unwrap();
    assert!(Arc::ptr_eq(&anew, &same), "once is enough");

    // It cannot be opened: the key is gone. What was open goes on, and it is tried again.
    let shared = device.db.shared();
    let prefs = UserPrefsRepo::new(&shared);
    prefs.set(PREF_E2E_ENABLED, "true").unwrap();
    let same = device.after_password(&place, "newer").unwrap();
    assert!(Arc::ptr_eq(&anew, &same));
    prefs.delete(PREF_E2E_ENABLED).unwrap();
    let newer = device.after_a_round().unwrap();
    assert!(!Arc::ptr_eq(&anew, &newer));
}

/// A dataset that cannot be written down as this device's leaves the account the device syncs
/// through, and its password.
#[test]
fn what_it_syncs_through_stays_where_a_join_fails() {
    let folder = tempfile::tempdir().unwrap();
    Device::into_folder(&folder);
    let (device, place) = on_a_server();
    let run = |sql: &str| {
        let shared = device.db.shared();
        let conn = shared.lock().unwrap();
        conn.execute_batch(sql).unwrap();
    };
    run(
        "CREATE TRIGGER refuses BEFORE INSERT ON user_prefs WHEN NEW.key = 'sync.place'
         BEGIN SELECT RAISE(ABORT, 'full'); END",
    );
    let joined = agreeing(&device, "choose_sync_place", new_in(&folder, None));
    assert_eq!(joined["stands"], "nothing", "{joined}");
    run("DROP TRIGGER refuses");

    let secret = device.secrets.retrieve(&place, SecretSlot::Password);
    assert_eq!(secret.unwrap(), "old");
    assert_eq!(device.status()["configured"], true);
    let device = device.reopened();
    assert!(device.after_a_round().is_some());
}

/// Another folder is another dataset. The other devices follow only if they hear of it where
/// the sync is now, so it goes there from the next start on.
#[test]
fn the_sync_moves_with_its_account_at_the_next_start() {
    let (device, place) = on_a_server();
    let before = device.after_a_round().unwrap();
    let there = format!("{NAS}other/");
    let same = device.after_a_move(&place, &there).unwrap();
    assert!(Arc::ptr_eq(&before, &same));
    let same = device.after_password(&place, "new").unwrap();
    assert!(Arc::ptr_eq(&before, &same));
    let device = device.reopened();
    let moved = device.after_a_round().unwrap();
    let anew = device.after_password(&place, "newer").unwrap();
    assert!(!Arc::ptr_eq(&moved, &anew));
}

/// A place that did not open at the start is opened as soon as its account can be.
#[test]
fn a_sync_that_could_not_begin_begins_with_its_account() {
    let (device, place) = on_a_server();
    let broken = AccountsRepo::new(&device.db.shared()).set_config(&place, "{}", None);
    broken.unwrap();
    let device = device.reopened();
    assert_eq!(device.status()["configured"], false);
    assert!(device.after_a_move(&place, NAS).is_some());
    assert_eq!(device.status()["configured"], true);
}

/// A folder that is gone is missed, not begun anew: a drive may be unplugged. What was
/// changed meanwhile goes out once it is back.
#[test]
fn a_folder_that_is_gone_is_missed() {
    let [folder, elsewhere] = [(); 2].map(|()| tempfile::tempdir().unwrap());
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    let away = elsewhere.path().join("away");
    std::fs::rename(folder.path(), &away).unwrap();
    let event = a.make_event("Meanwhile");
    wait_for_pending(&a.dir);
    assert_eq!(a.round().unwrap_err().code, "not_found");
    assert_eq!(a.status()["last_error_code"], "not_found");

    if folder.path().exists() {
        std::fs::remove_dir(folder.path()).expect("nothing was written there");
    }
    std::fs::rename(&away, folder.path()).unwrap();
    a.round().unwrap();
    b.round().unwrap();
    assert!(a.status()["last_error_code"].is_null());
    assert_eq!(b.has_event(&event), 1);
}

/// What does not go up stays here, and that is told: in the state, by what is said, and in
/// the log. What the others have comes all the same.
#[test]
fn what_does_not_go_up_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    let event = b.make_event("From the other");
    b.send();
    a.round().unwrap();
    let synced_at = a.status()["last_synced_at"].clone();
    assert!(synced_at.is_string());

    // A change only a newer version reads.
    wait_for_pending(&a.dir);
    let of_a_newer =
        sync_core::LogFileName::new(chrono::Utc::now(), sync_core::DeviceId::new()).to_filename();
    let pending = a.dir.path().join("sync").join("log").join("pending");
    let of_a_newer = pending.join(of_a_newer);
    std::fs::write(&of_a_newer, "{\"of\":\"a newer version\"}\n").unwrap();
    let another = b.make_event("Another");
    b.send();
    a.told("");
    a.round().unwrap();

    assert_eq!((a.has_event(&event), a.has_event(&another)), (1, 1));
    let status = a.status();
    assert_eq!(status["tone"], "error");
    assert_eq!(status["last_error_code"], "not_sent");
    assert_eq!(status["sustained_failure"], false);
    assert_eq!(status["last_synced_at"], synced_at);
    let told = a.told("sync_status");
    let said: Message = serde_json::from_value(told.last().unwrap()["said"].clone()).unwrap();
    let said = spoken::say("de", &said);
    assert!(
        said.starts_with("Nicht alle Änderungen dieses Geräts"),
        "{said}"
    );
    let line = &a.log()[0];
    assert!(!line.success && line.applied > Some(0), "{line:?}");

    std::fs::remove_file(&of_a_newer).unwrap();
    a.round().unwrap();
    let status = a.status();
    assert_eq!(status["tone"], "synced");
    assert!(status["last_error_code"].is_null());
}

/// Where another device switched the encryption on, a round is refused, the
/// status says why, and it goes on once the passphrase is given.
#[test]
fn a_device_goes_along_with_an_encryption_another_switched_on() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    let event = a.make_event("Adopt me");
    let passphrase = json!({ "passphrase": PASSPHRASE });
    let encrypted = agreeing(&a, "enable_sync_encryption", passphrase);
    assert_eq!(encrypted["stands"], "whole", "{encrypted}");
    a.send();
    assert_eq!(b.round().unwrap_err().code, "encryption_required");
    assert_eq!(b.status()["last_error_code"], "encryption_required");

    assert_eq!(b.status()["question"]["about"], "passphrase");
    let yes = json!({ "about": "passphrase", "passphrase": PASSPHRASE });
    let along = agreeing(&b, "answer_sync_question", yes);
    assert_eq!(along["stands"], "whole", "{along}");
    // It is asked for no more, also before the round that follows.
    assert!(b.status()["last_error_code"].is_null());
    b.round().unwrap();
    let status = b.status();
    assert_eq!(status["e2e_enabled"], true);
    assert!(status["last_error_code"].is_null(), "{status}");
    assert_eq!(b.has_event(&event), 1);
}

/// Where another device switched it off, that is asked, and nothing goes up before the answer.
#[test]
fn a_device_goes_along_with_an_encryption_another_switched_off() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| {
        let device = Device::new();
        let place = new_in(&folder, Some(PASSPHRASE));
        let chosen = agreeing(&device, "choose_sync_place", place);
        assert_eq!(chosen["stands"], "whole", "{chosen}");
        device
    });
    let passphrase = json!({ "passphrase": PASSPHRASE });
    agreeing(&a, "disable_sync_encryption", passphrase);
    let event = b.make_event("Mine");
    wait_for_pending(&b.dir);
    assert_eq!(b.round().unwrap_err().code, "encryption_off");
    assert_eq!(b.status()["question"]["about"], "plain_text");

    let yes = json!({ "about": "plain_text" });
    let along = agreeing(&b, "answer_sync_question", yes);
    assert_eq!(along["stands"], "whole", "{along}");
    assert!(b.status()["question"].is_null());
    b.round().unwrap();
    a.round().unwrap();
    assert_eq!(a.has_event(&event), 1);
}

/// The account leads to another folder from the next start on. What is there is another
/// dataset, and this device goes on with it once somebody agreed to merge the two.
#[test]
fn another_dataset_is_asked_about() {
    let [here, there] = [(); 2].map(|()| tempfile::tempdir().unwrap());
    let a = Device::into_folder(&here);
    let other = Device::into_folder(&there);
    let theirs = other.make_event("Theirs");
    other.send();
    keep_dataset_in(&a, there.path());
    let a = a.reopened();
    let mine = a.make_event("Mine");
    wait_for_pending(&a.dir);

    assert_eq!(a.round().unwrap_err().code, "other_dataset");
    assert_eq!(a.status()["question"]["about"], "joining");
    other.round().unwrap();
    assert_eq!(other.has_event(&mine), 0);

    let about = json!({ "about": "joining", "said": { "answers": {}, "go": false } });
    let step = a.ask("answer_sync_question", about).unwrap();
    assert_eq!(
        (&step["step"], &step["id"]),
        (&json!("ask"), &json!("join"))
    );
    let joined = agreeing(&a, "answer_sync_question", json!({ "about": "joining" }));
    assert_eq!(
        (&joined["stands"], &joined["joined"]),
        (&json!("whole"), &json!(true))
    );
    assert!(a.status()["question"].is_null());
    a.round().unwrap();
    other.round().unwrap();
    assert_eq!((a.has_event(&theirs), other.has_event(&mine)), (1, 1));
}

#[test]
fn a_conflict_decided_for_the_other_device_changes_the_task() {
    let device = Device::new();
    let list = device.make_list();
    let task = device.make_task(&list, "Local");
    ConflictsRepo::new(&device.db.shared())
        .record(NewConflict {
            row_kind: ConflictKind::Task,
            row_id: task.clone(),
            field: "title".into(),
            local_value: Some(r#""Local""#.into()),
            remote_value: Some(r#""Remote""#.into()),
            remote_device_id: "device-2".into(),
            remote_timestamp: chrono::Utc::now(),
            remote_moved: None,
        })
        .unwrap();
    assert_eq!(device.status()["conflicts"], 1);
    assert_eq!(device.status()["tone"], "conflict");
    let cards = device.ask("sync_conflicts", json!({})).unwrap();
    assert_eq!(cards[0]["key"], format!("task:{task}"));
    assert_eq!(cards[0]["name"], json!([{ "words": "Local" }]));
    let decided = json!({ "ids": [cards[0]["fields"][0]["id"]], "choice": "take_remote" });
    device.told("");
    let said = device.ask("resolve_sync_conflicts", decided).unwrap();
    let said: Message = serde_json::from_value(said).unwrap();
    assert_eq!(spoken::say("de", &said), "Konflikt gelöst.");
    let told: Vec<_> = std::mem::take(&mut *device.heard.events.lock().unwrap());
    let of = |kind: &str| told.iter().filter(|event| event["kind"] == kind).count();
    assert_eq!((of("sync_conflicts"), of("sync_status")), (1, 1));
    // The task is another one now, for a list that shows it and for what rings.
    let changed = told.iter().find(|event| event["kind"] == "cache_updated");
    assert_eq!(changed.unwrap()["of"]["scope"], "tasks");
    assert_eq!(of("upcoming"), 1);
    let tasks = device.ask("get_tasks", json!({ "list_id": list })).unwrap();
    assert_eq!(row(&tasks, &task)["title"], "Remote");
    assert_eq!(device.status()["conflicts"], 0);
}

/// A setting that is one of yours goes to the other device; one of how this
/// device looks stays.
#[test]
fn a_setting_syncs_only_where_it_is_not_this_devices() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    for (key, value) in [("locale", "de"), ("sidebar.expansion", "open")] {
        a.ask("set_user_pref", json!({ "key": key, "value": value }))
            .unwrap();
    }
    a.send();
    b.round().unwrap();
    let on_b = |key: &str| b.ask("get_user_pref", json!({ "key": key })).unwrap();
    assert_eq!(on_b("locale"), "de");
    assert!(on_b("sidebar.expansion").is_null());
}

/// A device that starts has no account to sign in to yet, and is told how it comes to those
/// places that need one.
#[test]
fn a_device_that_starts_is_offered_what_a_form_can_describe() {
    let device = Device::new();
    let places = device.ask("new_sync_places", json!({ "lang": "de" }));
    let places = places.unwrap();
    let kinds = places["kinds"].as_array().unwrap().iter();
    let kinds: Vec<_> = kinds
        .map(|it| it["adapter_kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["local", "storage", "vault"]);
    let others = super::pending::spoken(&places["others"]);
    assert!(others.starts_with("Musterpaket: "), "{others}");
    assert_eq!(places["by_account"], json!(["Musterpaket"]));

    // Nor can a form describe one that does nothing but hold a dataset, once it is signed in
    // to in the browser.
    let plugins = sample_plugins::with(&[sample_plugins::suite::linked]);
    sample_plugins::learns_as(&plugins, sample_plugins::vault::linked, |manifest| {
        manifest["account"]["oauth"] = json!({
            "builtin_provider": "vault", "client_id_field": "user",
        });
    });
    let places = host_core::sync_actions::new_sync_places(&plugins, "de");
    let others = super::pending::spoken(&serde_json::to_value(places.others).unwrap());
    assert!(
        others.starts_with("Musterpaket, Mustertresor: "),
        "{others}"
    );
}

/// A server is trusted only by its confirmed fingerprint. Without one, nothing
/// is sent to it, a password least of all. Here it does not even show one.
#[test]
fn a_server_is_trusted_only_once_confirmed() {
    let device = Device::new();
    let pinned = || UserPrefsHostKeyVerifier::new(device.db.shared()).peek("127.0.0.1:1");
    let values = json!({
        "host": "127.0.0.1", "port": 1, "user": "u", "path": "/p",
        "auth_method": "password", "password": "pw"
    });
    let place = json!({
        "at": "new", "adapter_kind": "vault", "values": values, "device_name": ""
    });
    let refused = agreeing(&device, "choose_sync_place", json!({ "place": place }));
    assert_eq!(refused["stands"], "nothing", "{refused}");
    assert!(device.target().is_null());
    assert_eq!(pinned(), None);

    // Nor can an account of its own be added there before.
    let sync = device.db.shared();
    let sftp = AdapterKind::new("vault");
    let accounts = AccountsRepo::new(&sync);
    let account = accounts.create(sftp, "NAS", &values.to_string());
    let account_id = account.unwrap().id;
    let confirmed = device
        .sync_target(&sync)
        .trust_host_key("127.0.0.1:1", "SHA256:abc");
    confirmed.unwrap();
    assert_eq!(pinned().as_deref(), Some("SHA256:abc"));
    let forgotten = agreeing(
        &device,
        "forget_sync_server",
        json!({ "account_id": account_id }),
    );
    assert_eq!(forgotten["stands"], "whole", "{forgotten}");
    assert_eq!(pinned(), None);
}
