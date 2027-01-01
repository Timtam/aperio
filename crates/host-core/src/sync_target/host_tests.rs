//! The sync target against the real built-in store: devices that share a folder, each with
//! its own database and keychain, opened as an app opens them.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::{pin, Pin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use adapter_local::LocalAdapter;
use async_trait::async_trait;
use chrono::Utc;
use sync_core::{
    DeviceId, EventPayload, IdPayload, LogFile, LogFileName, SettingsPayload, Snapshot, SyncEvent,
    SyncResult,
};
use sync_engine::test_support::FakeSecrets;
use sync_engine::SecretError;
use tokio::sync::Notify;

use super::*;
use crate::accounts::AdapterKind;
use crate::db::DbHandle;
use crate::event_log::before_join;
use crate::overrides::{ContainerKind, OverridesRepo};
use crate::startup::{open, Opened};

const PASSPHRASE: &str = "correct horse battery";

struct Device {
    parts: Opened,
    db: DbHandle,
    shared: SharedConn,
    secrets: Arc<dyn SecretStore>,
    plugins: Arc<PluginManager>,
    dir: tempfile::TempDir,
}

impl Device {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = DbHandle::open(dir.path().join("aperio.sqlite")).unwrap();
        Self::started(db, Arc::new(FakeSecrets::default()), dir)
    }

    fn started(db: DbHandle, secrets: Arc<dyn SecretStore>, dir: tempfile::TempDir) -> Self {
        let plugins = Arc::new(sample_plugins::with(&[sample_plugins::server::linked]));
        Self {
            parts: open(&db, dir.path(), &secrets, &plugins),
            shared: db.shared(),
            db,
            secrets,
            plugins,
            dir,
        }
    }

    /// The app, ended and started again.
    fn reopened(self) -> Self {
        let Self {
            parts,
            db,
            shared,
            secrets,
            dir,
            ..
        } = self;
        drop((parts, db, shared));
        let db = DbHandle::open(dir.path().join("aperio.sqlite")).unwrap();
        Self::started(db, secrets, dir)
    }

    fn host(&self) -> SyncHost<'_> {
        SyncHost {
            db: &self.shared,
            secrets: self.secrets.as_ref(),
            plugins: &self.plugins,
            orchestrator: &self.parts.sync.orchestrator,
            onboarding: &self.parts.sync.onboarding,
            event_log: &self.parts.sync.writer,
        }
    }

    fn local(&self) -> LocalAdapter {
        LocalAdapter::new(self.shared.clone())
    }

    /// Something to sync: a colour label of this name.
    fn makes(&self, name: &str) {
        let label = self.local().create_color_label(name, "#112233").unwrap();
        self.tells(SyncEvent::ColorLabelCreated, label.id.as_str(), &label);
    }

    fn has(&self, name: &str) -> bool {
        let labels = self.local().list_color_labels().unwrap();
        labels.iter().any(|label| label.name == name)
    }

    async fn round(&self) -> SyncResult<()> {
        self.parts.sync.writer.flush().await;
        self.parts.sync.orchestrator.sync_now().await.map(|_| ())
    }

    async fn starts(&self, folder: &Path, passphrase: Option<&str>) {
        let values = form(folder);
        let started = self.host().adopt(at(&values), None, passphrase).await;
        started.unwrap();
    }

    async fn joins(&self, folder: &Path, passphrase: Option<&str>) -> Result<(), &'static str> {
        let values = form(folder);
        let joined = self.host().accept(at(&values), None, passphrase).await;
        joined.map(|_| ()).map_err(|refusal| refusal.code)
    }

    /// Writes down the folder of the built-in account without syncing through it.
    fn knows(&self, folder: &Path) {
        let prefs = UserPrefsRepo::new(&self.shared);
        let accounts = AccountsRepo::new(&self.shared);
        let loaded = LoadedPlugins(&self.plugins);
        let secrets = self.secrets.as_ref();
        connect(&prefs, &accounts, secrets, &loaded, "local", &form(folder)).unwrap();
        select_account(&prefs, None).unwrap();
    }

    /// Whether a dataset came with it.
    async fn selects(&self, passphrase: Option<&str>) -> Result<bool, &'static str> {
        let selected = self.host().select("local", passphrase, false).await;
        selected
            .map(|came| came.is_some())
            .map_err(|refusal| refusal.code)
    }

    /// Syncs into `folder` from now on.
    async fn moves(&self, folder: &Path) -> bool {
        self.knows(folder);
        self.selects(None).await.unwrap()
    }

    fn label(&self, name: &str) -> cal_core::ColorLabel {
        let labels = self.local().list_color_labels().unwrap();
        labels.into_iter().find(|label| label.name == name).unwrap()
    }

    fn tells(&self, change: fn(EventPayload) -> SyncEvent, id: &str, row: &impl serde::Serialize) {
        let (id, fields) = (id.to_owned(), serde_json::to_value(row).unwrap());
        let writer = &self.parts.sync.writer;
        writer.append(change(EventPayload { id, fields }));
    }

    /// Makes a list with a heading. Answers their ids.
    fn makes_list(&self, name: &str) -> [String; 2] {
        let local = self.local();
        let list = local.create_task_list(name, None, None, None, None);
        let list = list.unwrap();
        self.tells(SyncEvent::TaskListCreated, &list.id, &list);
        let heading = local.create_section(&list.id, "Heading", 0, None).unwrap();
        self.tells(SyncEvent::SectionCreated, &heading.id, &heading);
        [list.id, heading.id]
    }

    fn task(&self, id: &str) -> Option<cal_core::Task> {
        self.local().get_task_by_id(id).unwrap()
    }

    /// Makes a task there and tells nobody. Answers its id.
    fn task_in(&self, list: &str, section: Option<&str>, parent: Option<&str>) -> String {
        let new = serde_json::json!({
            "title": "Task", "priority": "medium", "status": "open", "reminders": [],
            "section_id": section, "parent_id": parent
        });
        let new = serde_json::from_value(new).unwrap();
        self.local().create_task_sync(list, new).unwrap().id
    }

    fn renames(&self, from: &str, to: &str) {
        let mut label = self.label(from);
        label.name = to.to_owned();
        self.local().update_color_label(label.clone()).unwrap();
        self.tells(SyncEvent::ColorLabelUpdated, label.id.as_str(), &label);
    }

    fn deletes(&self, name: &str) {
        let id = self.label(name).id.as_str().to_string();
        self.local().delete_color_label(&id).unwrap();
        let gone = SyncEvent::ColorLabelDeleted(IdPayload { id });
        self.parts.sync.writer.append(gone);
    }

    fn sets(&self, key: &str, value: &str) {
        UserPrefsRepo::new(&self.shared).set(key, value).unwrap();
        let told = SyncEvent::SettingsUpdated(SettingsPayload::stored(key, value));
        self.parts.sync.writer.append(told);
    }

    fn resets(&self, key: &str) {
        UserPrefsRepo::new(&self.shared).delete(key).unwrap();
        let value = serde_json::Value::Null;
        let key = key.to_owned();
        let told = SyncEvent::SettingsUpdated(SettingsPayload { key, value });
        self.parts.sync.writer.append(told);
    }

    fn marks(&self, day: &str, markers: &[&str]) {
        let markers = markers.iter().map(|it| (*it).to_owned()).collect();
        let log = cal_core::DayLog {
            markers,
            ..cal_core::DayLog::empty(day.parse().unwrap(), chrono::Utc::now())
        };
        self.local().set_day_log(&log).unwrap();
        self.tells(SyncEvent::DayLogSet, day, &log);
    }

    fn marked(&self, day: &str) -> bool {
        let log = self.local().day_log(day.parse().unwrap()).unwrap();
        !log.markers.is_empty()
    }

    fn setting(&self, key: &str) -> Option<String> {
        UserPrefsRepo::new(&self.shared).get(key).unwrap()
    }

    fn names(&self) -> Vec<String> {
        let labels = self.local().list_color_labels().unwrap().into_iter();
        let mut names: Vec<String> = labels.map(|label| label.name).collect();
        names.sort();
        names
    }

    fn key(&self) -> Option<Key> {
        e2e_key(self.secrets.as_ref())
    }

    /// Whether the device syncs, and whether it encrypts.
    fn state(&self) -> (bool, bool) {
        let configured = self.parts.sync.orchestrator.adapter_handle().is_some();
        let chosen = super::super::selected_account_id(&self.host().prefs()).is_some();
        assert_eq!(
            configured, chosen,
            "the pointer and the adapter go together"
        );
        (configured, e2e_enabled(&self.shared))
    }
}

fn form(folder: &Path) -> Map<String, Value> {
    let folder = Value::from(folder.to_string_lossy());
    Map::from_iter([("remote_root".to_string(), folder)])
}

fn at(values: &Map<String, Value>) -> Described<'_> {
    Described {
        kind: "local",
        values,
    }
}

/// Whether `text` can be read in a file below `folder`.
fn readable(folder: &Path, text: &str) -> bool {
    std::fs::read_dir(folder).unwrap().flatten().any(|entry| {
        let path = entry.path();
        if path.is_dir() {
            return readable(&path, text);
        }
        let bytes = std::fs::read(&path).unwrap();
        bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes())
    })
}

fn code<T>(refused: Done<T>) -> &'static str {
    refused.err().expect("a refusal").code
}

/// The passphrase gives the key, and a join without it, or with another, leaves the device
/// as it was.
#[tokio::test]
async fn an_encrypted_dataset_is_joined_with_its_passphrase() {
    let folder = tempfile::tempdir().unwrap();
    let first = Device::new();
    first.starts(folder.path(), Some(PASSPHRASE)).await;
    assert_eq!(first.state(), (true, true));
    first.makes("TopSecret");
    first.round().await.unwrap();
    assert!(!readable(folder.path(), "TopSecret"));

    let second = Device::new();
    let values = form(folder.path());
    let look = |passphrase| {
        let (host, place) = (second.host(), at(&values));
        async move { host.preview_described(place, passphrase).await }
    };
    let seen = look(Some(PASSPHRASE)).await.unwrap();
    let encrypted = matches!(
        seen,
        SyncPreview::Existing {
            e2e_enabled: true,
            ..
        }
    );
    assert!(encrypted, "{seen:?}");
    for (passphrase, refusal) in [
        (None, "encryption_required"),
        (Some("  "), "encryption_required"),
        (Some("another"), "decryption_failed"),
    ] {
        assert_eq!(code(look(passphrase).await), refusal);
        assert_eq!(second.joins(folder.path(), passphrase).await, Err(refusal));
        assert_eq!(second.state(), (false, false));
        assert_eq!(second.key(), None);
    }
    second.joins(folder.path(), Some(PASSPHRASE)).await.unwrap();
    assert_eq!(second.state(), (true, true));
    assert_eq!(second.key(), first.key());
    assert!(second.has("TopSecret"));

    // It goes on encrypted after the next start.
    let second = second.reopened();
    assert_eq!(second.state(), (true, true));
    second.makes("AnotherSecret");
    second.round().await.unwrap();
    assert!(!readable(folder.path(), "AnotherSecret"));
    first.round().await.unwrap();
    assert!(first.has("AnotherSecret"));
}

/// A device that encrypted elsewhere joins a plain dataset without its flag: the flag lets
/// the credentials into the log.
#[tokio::test]
async fn a_plain_dataset_takes_the_flag_away() {
    let folder = tempfile::tempdir().unwrap();
    Device::new().starts(folder.path(), None).await;
    let device = Device::new();
    device.knows(folder.path());
    for how in ["select", "accept", "adopt"] {
        device.host().flag_encrypted().unwrap();
        match how {
            "select" => assert!(device.selects(None).await.unwrap()),
            "accept" => device.joins(folder.path(), None).await.unwrap(),
            _ => device.starts(folder.path(), None).await,
        }
        assert_eq!(device.state(), (true, false), "{how}");
    }
}

/// An account the device has becomes the target; a refusal writes nothing.
#[tokio::test]
async fn an_account_is_chosen_by_its_id() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    let host = device.host();
    for (id, refusal) in [
        ("  ", "invalid_input"),
        ("nope", "not_found"),
        // Its folder is not set on this device.
        ("local", "invalid_input"),
    ] {
        assert_eq!(code(host.select(id, None, false).await), refusal, "{id}");
        assert_eq!(code(host.preview(id, None).await), refusal, "{id}");
        assert_eq!(device.state(), (false, false));
    }
    let made = AccountsRepo::new(&device.shared).create("vault".into(), "NAS", "{}");
    let sftp = made.unwrap().id;
    assert_eq!(
        code(host.select(&sftp, None, false).await),
        "plugin_missing"
    );
    assert_eq!(code(host.host_key_of(&sftp).await), "plugin_missing");

    device.knows(folder.path());
    let seen = host.preview("local", None).await.unwrap();
    assert_eq!(seen, SyncPreview::Empty { leftovers: false });
    device.selects(None).await.unwrap();
    assert_eq!(device.state(), (true, false));
    let seen = host.preview("local", None).await.unwrap();
    assert!(matches!(seen, SyncPreview::Existing { .. }), "{seen:?}");

    host.disconnect().unwrap();
    assert_eq!(device.state(), (false, false));
    let device = device.reopened();
    assert_eq!(device.state(), (false, false));
    // The built-in store stayed, with its folder.
    device.selects(None).await.unwrap();
}

/// The keychain outlives the data folder. A key left over from another dataset is refused
/// here and not at the next round, and the passphrase of this dataset replaces it.
#[tokio::test]
async fn a_key_of_another_dataset_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let first = Device::new();
    first.starts(folder.path(), Some(PASSPHRASE)).await;
    first.makes("Secret");
    first.round().await.unwrap();

    let device = Device::new();
    device.knows(folder.path());
    let looks = |passphrase| {
        let host = device.host();
        async move {
            let seen = host.preview("local", passphrase).await;
            seen.map(|_| ()).map_err(|refusal| refusal.code)
        }
    };
    assert_eq!(looks(None).await, Err("encryption_required"));
    assert_eq!(device.selects(None).await, Err("encryption_required"));
    let other = fresh_data_key();
    for by_logs in [false, true] {
        if by_logs {
            std::fs::remove_file(folder.path().join("snapshot.json")).unwrap();
        }
        device.host().keep_key(&other).unwrap();
        for (passphrase, refusal) in [
            (None, "encryption_key_mismatch"),
            (Some(" "), "encryption_key_mismatch"),
            (Some("another"), "decryption_failed"),
        ] {
            assert_eq!(looks(passphrase).await, Err(refusal), "{by_logs}");
            assert_eq!(device.selects(passphrase).await, Err(refusal), "{by_logs}");
            assert_eq!(device.state(), (false, false));
            assert_eq!(device.key(), Some(other));
        }
        // A look keeps nothing.
        looks(Some(PASSPHRASE)).await.unwrap();
        assert_eq!(device.key(), Some(other));
        device.selects(Some(PASSPHRASE)).await.unwrap();
        assert_eq!(device.state(), (true, true));
        assert_eq!(device.key(), first.key());
        // The key that opens it needs no passphrase.
        device.selects(None).await.unwrap();
        device.host().disconnect().unwrap();
        let _ = device.host().prefs().delete(PREF_E2E_ENABLED);
    }
}

/// A device that never joined an encrypted dataset, and holds no key at all, chooses the
/// account it is kept at with its passphrase.
#[tokio::test]
async fn an_encrypted_dataset_is_chosen_with_its_passphrase() {
    let folder = tempfile::tempdir().unwrap();
    let first = Device::new();
    first.starts(folder.path(), Some(PASSPHRASE)).await;
    first.makes("Secret");
    first.round().await.unwrap();

    let device = Device::new();
    device.knows(folder.path());
    let wrong = device.selects(Some("another")).await;
    assert_eq!(wrong, Err("decryption_failed"));
    assert_eq!((device.state(), device.key()), ((false, false), None));
    device.selects(Some(PASSPHRASE)).await.unwrap();
    assert_eq!((device.state(), device.key()), ((true, true), first.key()));
    device.round().await.unwrap();
    assert!(device.has("Secret"));
}

/// What could not be read says nothing about the key. Neither does a dataset that holds
/// nothing yet, which is accepted.
#[tokio::test]
async fn a_failed_look_is_no_wrong_key() {
    let folder = tempfile::tempdir().unwrap();
    Device::new().starts(folder.path(), Some(PASSPHRASE)).await;
    let device = Device::new();
    device.knows(folder.path());
    device.host().keep_key(&fresh_data_key()).unwrap();

    let snapshot = folder.path().join("snapshot.json");
    std::fs::remove_file(&snapshot).unwrap();
    std::fs::create_dir(&snapshot).unwrap();
    let refused = device.selects(None).await.unwrap_err();
    assert_ne!(refused, "encryption_key_mismatch");
    assert_eq!(device.state(), (false, false));

    std::fs::remove_dir(&snapshot).unwrap();
    device.selects(None).await.unwrap();
    assert_eq!(device.state(), (true, true));
}

/// What was plain at the target is encrypted, and the device that was there before goes
/// along with the passphrase.
#[tokio::test]
async fn encryption_is_switched_on_and_gone_along_with() {
    let folder = tempfile::tempdir().unwrap();
    let (first, second) = (Device::new(), Device::new());
    first.starts(folder.path(), None).await;
    second.joins(folder.path(), None).await.unwrap();
    first.makes("WasPlain");
    first.round().await.unwrap();
    assert!(readable(folder.path(), "WasPlain"));

    let done = first.host().enable_encryption(PASSPHRASE).await.unwrap();
    assert!(
        done.logs_rewritten > 0 && done.snapshot_rewritten,
        "{done:?}"
    );
    assert!(!readable(folder.path(), "WasPlain"));
    assert_eq!(first.state(), (true, true));
    first.round().await.unwrap();
    assert_eq!(
        code(first.host().enable_encryption(PASSPHRASE).await),
        "conflict",
    );

    // The other device meets it at its next round, and does not start one of its own.
    let refused = second.round().await.unwrap_err();
    assert_eq!(refused.code(), "encryption_required");
    assert_eq!(
        code(second.host().enable_encryption("its own").await),
        "conflict",
    );
    assert_eq!(
        code(second.host().adopt_encryption("its own").await),
        "decryption_failed",
    );
    assert_eq!(second.state(), (true, false));
    second.host().adopt_encryption(PASSPHRASE).await.unwrap();
    assert_eq!(second.state(), (true, true));
    second.round().await.unwrap();
    assert!(second.has("WasPlain"));
}

/// An account where no dataset is gets one at once, with what the device held before: who
/// joins next has it, without a round of the first.
#[tokio::test]
async fn an_account_without_a_dataset_gets_one() {
    for passphrase in [None, Some(PASSPHRASE)] {
        let folder = tempfile::tempdir().unwrap();
        let device = Device::new();
        device.knows(folder.path());
        device.makes("FromBefore");
        let accounts = AccountsRepo::new(&device.shared);
        let work = accounts.create(AdapterKind::new("server"), "Work", "{}");
        let work = work.unwrap().id;
        let password = SecretSlot::Password;
        device.secrets.store(&work, password, "hunter2").unwrap();
        device.selects(passphrase).await.unwrap();
        let encrypts = passphrase.is_some();
        assert_eq!(device.state(), (true, encrypts));
        assert_eq!(readable(folder.path(), "FromBefore"), !encrypts);

        let second = Device::new();
        second.joins(folder.path(), passphrase).await.unwrap();
        assert!(second.has("FromBefore"));

        device.round().await.unwrap();
        assert_eq!(readable(folder.path(), "FromBefore"), !encrypts);
        second.round().await.unwrap();
        let held = second.secrets.retrieve(&work, password).ok();
        assert_eq!(held.as_deref(), encrypts.then_some("hunter2"));
    }
}

/// Nothing but choosing a place begins a dataset.
#[tokio::test]
async fn a_dataset_that_is_gone_is_missed() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(folder.path(), None).await;
    std::fs::remove_file(folder.path().join("meta.json")).unwrap();
    let host = device.host();
    for refused in [
        host.enable_encryption(PASSPHRASE).await.map(|_| ()),
        host.devices().await.map(|_| ()),
        device.round().await.map_err(Refusal::from),
    ] {
        assert_eq!(code(refused), "not_found");
    }
    assert!(!folder.path().join("meta.json").exists());
    assert_eq!(device.state(), (true, false));
}

/// Choosing an account with a dataset takes what its snapshot holds too: the log files with it
/// may be gone. What the device had stays, and goes there.
#[tokio::test]
async fn merging_takes_what_only_the_snapshot_holds() {
    let (folder, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let first = Device::new();
    first.makes("Old");
    first.starts(folder.path(), Some(PASSPHRASE)).await;
    first.round().await.unwrap();
    for log in std::fs::read_dir(folder.path().join("log")).unwrap() {
        std::fs::remove_file(log.unwrap().path()).unwrap();
    }
    let device = Device::new();
    device.starts(elsewhere.path(), None).await;
    device.makes("Own");
    let accounts = AccountsRepo::new(&device.shared);
    let work = accounts.create(AdapterKind::new("server"), "Work", "{}");
    let (work, password) = (work.unwrap().id, SecretSlot::Password);
    device.secrets.store(&work, password, "hunter2").unwrap();
    // It went where the device syncs so far.
    device.round().await.unwrap();
    device.knows(folder.path());
    assert_eq!(device.selects(None).await, Err("encryption_required"));
    assert!(!device.has("Old"));
    assert_eq!(device.selects(Some(PASSPHRASE)).await, Ok(true));
    assert!(device.has("Own") && device.has("Old"));
    assert_eq!(device.state(), (true, true));

    device.round().await.unwrap();
    first.round().await.unwrap();
    assert!(first.has("Own"));
    let held = first.secrets.retrieve(&work, password).unwrap();
    assert_eq!(held, "hunter2");
}

/// A device that runs for days writes into one file, named as it started. What it puts into a
/// list of a later file is there on a device that takes in both at once.
#[tokio::test]
async fn files_of_one_round_are_taken_in_together() {
    let folder = tempfile::tempdir().unwrap();
    let running = Device::new();
    running.starts(folder.path(), None).await;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let (started, other) = (Device::new(), Device::new());
    for device in [&started, &other] {
        device.joins(folder.path(), None).await.unwrap();
    }
    let [list, heading] = started.makes_list("List");
    started.round().await.unwrap();
    running.round().await.unwrap();
    let task = running.task_in(&list, Some(&heading), None);
    let row = running.task(&task).unwrap();
    running.tells(SyncEvent::TaskCreated, &task, &row);
    running.round().await.unwrap();

    other.round().await.unwrap();
    let task = other
        .task(&task)
        .expect("its list came with the same round");
    assert_eq!(task.section_id, Some(heading));
}

/// Two devices move to another place one after the other, and both went on meanwhile. Of what
/// both know the newer side stands, a deletion too, and nothing else is told.
#[tokio::test]
async fn the_newer_side_stands_after_a_merge() {
    const SETTING: &str = "view.startOnToday";
    const RESET: &str = "view.showCancelledEvents";
    const DAY: &str = "2026-12-31";
    let (before, after) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (first, second) = (Device::new(), Device::new());
    first.starts(before.path(), None).await;
    for name in [
        "Same",
        "First",
        "Second",
        "GoneFirst",
        "GoneSecond",
        "GoneEarlier",
    ] {
        first.makes(name);
    }
    first.sets(SETTING, "false");
    first.sets(RESET, "true");
    first.marks(DAY, &["good"]);
    first.round().await.unwrap();
    second.joins(before.path(), None).await.unwrap();
    assert_eq!(second.names(), first.names());

    assert!(!first.moves(after.path()).await);
    second.renames("First", "Older");
    second.deletes("GoneEarlier");
    first.renames("GoneEarlier", "Kept");
    first.renames("First", "Newer");
    first.renames("Second", "Older");
    second.renames("Second", "Latest");
    first.deletes("GoneFirst");
    second.deletes("GoneSecond");
    second.sets(SETTING, "true");
    second.resets(RESET);
    second.marks(DAY, &[]);
    second.makes("Made");
    first.round().await.unwrap();
    // Started anew it has no file left that says what it changed: that went to the old place. Files
    // of one second would be one.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let second = second.reopened();
    second.round().await.unwrap();
    let pending = second.dir.path().join("sync").join("log").join("pending");
    for file in std::fs::read_dir(pending).unwrap() {
        assert_eq!(file.unwrap().metadata().unwrap().len(), 0);
    }

    assert!(second.moves(after.path()).await);
    let names = ["Kept", "Latest", "Made", "Newer", "Same"];
    for device in [&second, &first] {
        device.round().await.unwrap();
        assert_eq!(device.names(), names);
        assert_eq!(device.setting(SETTING).as_deref(), Some("true"));
        assert_eq!(device.setting(RESET), None);
        assert!(!device.marked(DAY));
    }

    // What did not change is not told.
    let own = second.parts.sync.writer.device_id().as_str();
    let same = second.label("Same").id;
    for log in std::fs::read_dir(after.path().join("log")).unwrap() {
        let log = log.unwrap().path();
        let is_own = log.to_string_lossy().contains(own);
        assert!(
            !is_own
                || !std::fs::read_to_string(log)
                    .unwrap()
                    .contains(same.as_str())
        );
    }
}

/// What one device put into a list and under a heading another device deleted: the list takes it
/// along, without the heading it only stands in none.
#[tokio::test]
async fn what_was_deleted_meanwhile_takes_along_what_is_in_it() {
    let (before, after) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (first, second) = (Device::new(), Device::new());
    first.starts(before.path(), None).await;
    let [goes, _] = first.makes_list("Goes");
    let [stays, heading] = first.makes_list("Stays");
    let task = first.task_in(&stays, None, None);
    first.tells(SyncEvent::TaskCreated, &task, &first.task(&task).unwrap());
    first.round().await.unwrap();
    second.joins(before.path(), None).await.unwrap();

    first.moves(after.path()).await;
    first.local().delete_section(&heading).unwrap();
    first.local().delete_task_list(&goes).unwrap();
    first.local().delete_task_sync(&task).unwrap();
    let writer = &first.parts.sync.writer;
    for (gone, id) in [
        (
            SyncEvent::SectionDeleted as fn(IdPayload) -> SyncEvent,
            &heading,
        ),
        (SyncEvent::TaskListDeleted, &goes),
        (SyncEvent::TaskDeleted, &task),
    ] {
        writer.append(gone(IdPayload { id: id.clone() }));
    }
    first.round().await.unwrap();
    // Told to nobody, as by a device whose place has it already.
    let in_it = second.task_in(&goes, None, None);
    let below = second.task_in(&stays, None, Some(&task));
    let deeper = second.task_in(&stays, None, Some(&below));
    let under = second.task_in(&stays, Some(&heading), None);

    assert!(second.moves(after.path()).await);
    second.round().await.unwrap();
    first.round().await.unwrap();
    for device in [&second, &first] {
        for gone in [&in_it, &below, &deeper] {
            assert!(device.task(gone).is_none());
        }
        let under = device.task(&under).expect("in a list that stands");
        assert_eq!((under.list_id, under.section_id), (stays.clone(), None));
    }
    // Nobody is told what nobody could take.
    for gone in [&in_it, &below, &deeper] {
        assert!(!readable(after.path(), gone));
    }
}

/// A list deleted on one device and renamed on another later stays, and so does what is in it,
/// told or not, on the one that renamed it as on the others.
#[tokio::test]
async fn what_comes_back_brings_what_is_in_it() {
    for told in [true, false] {
        let (before, after) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (first, second, third) = (Device::new(), Device::new(), Device::new());
        first.starts(before.path(), None).await;
        let [list, heading] = first.makes_list("List");
        let known = first.task_in(&list, Some(&heading), None);
        first.tells(SyncEvent::TaskCreated, &known, &first.task(&known).unwrap());
        first.round().await.unwrap();
        second.joins(before.path(), None).await.unwrap();

        let deletes = |device: &Device| {
            device.local().delete_task_list(&list).unwrap();
            let gone = SyncEvent::TaskListDeleted(IdPayload { id: list.clone() });
            device.parts.sync.writer.append(gone);
        };
        if told {
            first.moves(after.path()).await;
            deletes(&first);
            first.round().await.unwrap();
        } else {
            deletes(&first);
            first.moves(after.path()).await;
            first.round().await.unwrap();
            // Only the snapshot still says so, as after a compaction.
            let logs = after.path().join("log");
            let files: Vec<_> = std::fs::read_dir(&logs).unwrap().collect();
            assert!(!files.is_empty());
            files
                .into_iter()
                .for_each(|file| std::fs::remove_file(file.unwrap().path()).unwrap());
        }
        let below = second.task_in(&list, Some(&heading), Some(&known));
        let mut renamed = second.local().get_task_list_by_id(&list).unwrap().unwrap();
        renamed.name = "Renamed".into();
        second.local().update_task_list(renamed.clone()).unwrap();
        second.tells(SyncEvent::TaskListUpdated, &list, &renamed);

        assert!(second.moves(after.path()).await);
        second.round().await.unwrap();
        first.round().await.unwrap();
        third.joins(after.path(), None).await.unwrap();
        for device in [&second, &first, &third] {
            let list = device.local().get_task_list_by_id(&list).unwrap();
            assert_eq!(list.unwrap().name, "Renamed");
            for task in [&known, &below] {
                let task = device.task(task).expect("it is in the list");
                assert_eq!(task.section_id.as_deref(), Some(heading.as_str()));
            }
        }
    }
}

/// What a device brings into a dataset without knowing when it changed gives way to what
/// another one brings that does know, though it changed before.
#[tokio::test]
async fn a_row_without_a_time_gives_way() {
    let (before, after) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (there, first, second) = (Device::new(), Device::new(), Device::new());
    there.starts(after.path(), None).await;
    first.starts(before.path(), None).await;
    first.makes("Label");
    first.round().await.unwrap();
    second.joins(before.path(), None).await.unwrap();
    {
        let conn = first.shared.lock().unwrap();
        conn.execute("DELETE FROM sync_row_clock", []).unwrap();
    }
    second.renames("Label", "Renamed");

    for device in [&first, &second] {
        assert!(device.moves(after.path()).await);
        device.round().await.unwrap();
    }
    assert_eq!(second.names(), ["Renamed"]);
    for device in [&first, &there] {
        device.round().await.unwrap();
        assert_eq!(device.names(), ["Renamed"]);
    }
}

/// What a snapshot holds no row of any more goes from a device that still has it: what was
/// deleted, a day that was emptied, a setting that was put back.
#[tokio::test]
async fn what_the_snapshot_says_is_gone_goes() {
    const SETTING: &str = "view.startOnToday";
    const DAY: &str = "2026-12-31";
    let (before, after) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (first, second) = (Device::new(), Device::new());
    let accounts = AccountsRepo::new(&first.shared);
    let work = accounts.create(AdapterKind::new("server"), "Work", "{}");
    let work = work.unwrap().id;
    let knows = |device: &Device| {
        let account = AccountsRepo::new(&device.shared).get(&work);
        account.unwrap().is_some()
    };
    first.starts(before.path(), None).await;
    first.makes("Label");
    first.sets(SETTING, "true");
    first.marks(DAY, &["good"]);
    first.round().await.unwrap();
    second.joins(before.path(), None).await.unwrap();
    assert!(second.has("Label") && second.marked(DAY) && knows(&second));

    first.deletes("Label");
    first.resets(SETTING);
    accounts.delete(&work).unwrap();
    let gone = SyncEvent::AccountDeleted(IdPayload { id: work.clone() });
    first.parts.sync.writer.append(gone);
    first.marks(DAY, &[]);
    // No round follows: no log says it.
    first.moves(after.path()).await;
    assert!(second.moves(after.path()).await);
    assert!(!second.has("Label") && !second.marked(DAY) && !knows(&second));
    assert_eq!(second.setting(SETTING), None);
}

/// Of a password that changed on both sides the newer one stands, though datasets without
/// encryption heard nothing of it, and a join broke off at its end.
#[tokio::test]
async fn the_newer_password_stands() {
    for changes_last in [false, true] {
        let (home, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (stays, leaves) = (Device::new(), Device::new());
        let plain = tempfile::tempdir().unwrap();
        Device::new().starts(plain.path(), None).await;
        let accounts = AccountsRepo::new(&stays.shared);
        let work = accounts.create(AdapterKind::new("server"), "Work", "{}");
        let work = work.unwrap().id;
        let change = |device: &Device, secret: &str| {
            let slot = SecretSlot::Password;
            device.secrets.store(&work, slot, secret).unwrap();
            let (log, plugins) = (&device.parts.sync.writer, &device.plugins);
            let shared = &device.shared;
            crate::credential_sync::emit_credential_set(log, shared, plugins, &work, slot, secret);
        };
        stays
            .secrets
            .store(&work, SecretSlot::Password, "old")
            .unwrap();
        stays.starts(home.path(), Some(PASSPHRASE)).await;
        stays.round().await.unwrap();
        leaves.joins(home.path(), Some(PASSPHRASE)).await.unwrap();
        assert!(!leaves.moves(elsewhere.path()).await);
        assert_eq!(leaves.state(), (true, false));
        match changes_last {
            true => {
                change(&stays, "there");
                change(&leaves, "here");
            }
            false => {
                change(&leaves, "here");
                change(&stays, "there");
            }
        }
        stays.round().await.unwrap();
        assert!(leaves.moves(plain.path()).await);
        let target = Stubborn::at(&stays);
        target.refuses.store(true, Ordering::SeqCst);
        let onboarding = leaves.host().onboarding;
        let refused = onboarding.accept_remote(target.as_ref(), None).await;
        refused.unwrap_err();
        let own = leaves.secrets.retrieve(&work, SecretSlot::Password);
        assert_eq!(own.unwrap(), "here");
        target.refuses.store(false, Ordering::SeqCst);
        leaves.knows(home.path());
        assert_eq!(leaves.selects(Some(PASSPHRASE)).await, Ok(true));
        leaves.round().await.unwrap();
        stays.round().await.unwrap();
        let newer = if changes_last { "here" } else { "there" };
        for device in [&leaves, &stays] {
            let held = device.secrets.retrieve(&work, SecretSlot::Password);
            assert_eq!(held.unwrap(), newer);
        }
    }
}

/// A join that does not reach its end leaves the device with the dataset it had, which hears
/// nothing of the other one: whether it is refused, taken back once it came, or the app ends
/// before it is written down. What was changed here meanwhile stands.
#[tokio::test]
async fn a_join_that_was_given_up_says_nothing_of_the_other_dataset() {
    for (comes, ends) in [(false, false), (true, false), (true, true)] {
        let (home, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (stays, leaves, other) = (Device::new(), Device::new(), Device::new());
        stays.starts(home.path(), None).await;
        leaves.joins(home.path(), None).await.unwrap();
        let [list, heading] = leaves.makes_list("List");
        let task = leaves.task_in(&list, Some(&heading), None);
        leaves.tells(SyncEvent::TaskCreated, &task, &leaves.task(&task).unwrap());
        leaves.makes("Both");
        leaves.round().await.unwrap();
        other.joins(home.path(), None).await.unwrap();
        other.moves(elsewhere.path()).await;
        other.local().delete_task_list(&list).unwrap();
        let gone = SyncEvent::TaskListDeleted(IdPayload { id: list.clone() });
        other.parts.sync.writer.append(gone);
        other.deletes("Both");
        other.makes("Foreign");
        other.round().await.unwrap();

        let target = Stubborn::at(&other);
        target.refuses.store(!comes, Ordering::SeqCst);
        let onboarding = leaves.host().onboarding;
        let joined = onboarding.accept_remote(target.as_ref(), None).await;
        assert_eq!(joined.is_ok(), comes);
        assert_eq!((leaves.has("Foreign"), leaves.has("Both")), (comes, !comes));
        leaves.makes("Since");
        leaves.parts.sync.writer.flush().await;
        assert_eq!(!ends && onboarding.give_up().await.unwrap(), comes && !ends);
        let leaves = match ends {
            true => leaves.reopened(),
            false => leaves,
        };
        assert_eq!(leaves.names(), ["Both", "Since"]);
        leaves.round().await.unwrap();
        stays.round().await.unwrap();
        for device in [&leaves, &stays] {
            assert_eq!(device.names(), ["Both", "Since"]);
            let task = device.task(&task).expect("its list stands");
            assert_eq!(task.section_id.as_deref(), Some(heading.as_str()));
        }
    }
}

/// Where a dataset came or began but cannot be written down as this device's, it goes again, and
/// the device syncs as before, with the key it had.
#[tokio::test]
async fn a_dataset_that_cannot_be_written_down_goes_again() {
    for begins in [false, true] {
        let (home, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let leaves = Device::new();
        leaves.starts(home.path(), Some(PASSPHRASE)).await;
        leaves.makes("Own");
        leaves.round().await.unwrap();
        let key = leaves.key();
        if !begins {
            let other = Device::new();
            other.starts(elsewhere.path(), Some("another one")).await;
            other.makes("Foreign");
            other.round().await.unwrap();
        }

        let here = leaves.host().place().unwrap();
        let refuse = format!(
            "CREATE TRIGGER refuses BEFORE INSERT ON user_prefs
             WHEN NEW.key = 'sync.place' AND NEW.value <> '{here}'
             BEGIN SELECT RAISE(ABORT, 'full'); END"
        );
        let run = |sql: &str| leaves.shared.lock().unwrap().execute_batch(sql).unwrap();
        run(&refuse);
        let values = form(elsewhere.path());
        let (host, place, passphrase) = (leaves.host(), at(&values), Some("another one"));
        let refused = match begins {
            true => host.adopt(place, None, passphrase).await,
            false => host.accept(place, None, passphrase).await,
        };
        assert_eq!(code(refused), "internal");
        run("DROP TRIGGER refuses");
        assert_eq!((leaves.names(), leaves.key()), (vec!["Own".into()], key));
        leaves.makes("Since");
        leaves.round().await.unwrap();
        assert_eq!(leaves.reopened().names(), ["Own", "Since"]);
        let joins = Device::new();
        joins.joins(home.path(), Some(PASSPHRASE)).await.unwrap();
        assert_eq!(joins.names(), ["Own", "Since"]);
    }
}

/// A dataset whose `meta.json` does not go through has not begun: the device is part of the one
/// it had, with every setting of it.
#[tokio::test]
async fn a_dataset_that_did_not_begin_is_taken_back() {
    let (home, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (device, other) = (Device::new(), Device::new());
    device.starts(home.path(), None).await;
    device.round().await.unwrap();
    other.starts(elsewhere.path(), None).await;
    let settings = || -> Vec<(String, String)> {
        let conn = device.shared.lock().unwrap();
        let mut all = conn
            .prepare("SELECT key, value FROM user_prefs ORDER BY key")
            .unwrap();
        let rows = all.query_map([], |row| Ok((row.get(0)?, row.get(1)?)));
        rows.unwrap().map(Result::unwrap).collect()
    };
    let before = settings();

    let target = Stubborn::at(&other);
    target.refuses.store(true, Ordering::SeqCst);
    let onboarding = device.host().onboarding;
    let begun = onboarding.adopt_local(target.as_ref(), Some("New"), None);
    begun.await.unwrap_err();
    assert!(onboarding.stands());
    assert_eq!(settings(), before);
}

/// The app ends after the dataset it was joining took the password of an account. The account
/// opens at the next start, with the one it had.
#[tokio::test]
async fn an_account_opens_with_the_password_it_had() {
    let device = Device::new();
    let run = |sql: &str| device.shared.lock().unwrap().execute_batch(sql).unwrap();
    run(r#"INSERT INTO accounts
               (id, adapter_kind, display_name, config_json, created_at, updated_at)
           VALUES ('work', 'server', 'Work',
                   '{"server_url": "https://server.invalid/", "username": "u"}', '', '')"#);
    let password = SecretSlot::Password;
    device.secrets.store("work", password, "old").unwrap();
    let device = device.reopened();
    assert!(device.parts.registry.has_adapter("work"));

    before_join::keep(&device.shared).unwrap();
    device.host().kept().delete_all("work").unwrap();
    let device = device.reopened();
    assert!(device.parts.registry.has_adapter("work"));
    assert_eq!(device.secrets.retrieve("work", password).unwrap(), "old");
}

/// A join that could not be taken back goes before another target is chosen, or what it left
/// would be this device's.
#[tokio::test]
async fn what_a_join_left_goes_before_a_choice() {
    let home = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(home.path(), None).await;
    device.makes("Own");
    device.round().await.unwrap();
    let password = SecretSlot::Password;
    device.secrets.store("work", password, "old").unwrap();

    before_join::keep(&device.shared).unwrap();
    let host = device.host();
    host.kept().store("work", password, "theirs").unwrap();
    device
        .local()
        .create_color_label("Foreign", "#112233")
        .unwrap();
    host.orchestrator.deconfigure();

    assert_eq!(device.selects(None).await, Ok(false));
    assert!(host.onboarding.stands());
    assert_eq!(device.names(), ["Own"]);
    assert_eq!(device.secrets.retrieve("work", password).unwrap(), "old");
    device.round().await.unwrap();
}

/// While a join runs nobody stops the sync: its end says where the device syncs.
#[tokio::test]
async fn nobody_stops_the_sync_beside_a_join() {
    let home = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(home.path(), None).await;
    let host = device.host();
    let hold = host.orchestrator.hold_rounds().await.unwrap();
    before_join::keep(&device.shared).unwrap();
    host.disconnect().unwrap_err();
    assert_eq!(device.state(), (true, false));
    host.onboarding.give_up().await.unwrap();
    host.disconnect().unwrap();
    assert_eq!(device.state(), (false, false));
    drop(hold);
}

/// Renews the token as soon as somebody has read it.
#[derive(Default)]
struct Renews {
    keychain: FakeSecrets,
    now: AtomicBool,
}
impl SecretStore for Renews {
    fn store(&self, id: &str, slot: SecretSlot, value: &str) -> Result<(), SecretError> {
        self.keychain.store(id, slot, value)
    }
    fn retrieve(&self, id: &str, slot: SecretSlot) -> Result<String, SecretError> {
        let held = self.keychain.retrieve(id, slot);
        if slot == SecretSlot::RefreshToken && self.now.swap(false, Ordering::SeqCst) {
            self.keychain.store(id, slot, "renewed")?;
        }
        held
    }
    fn delete(&self, id: &str, slot: SecretSlot) -> Result<(), SecretError> {
        self.keychain.delete(id, slot)
    }
    fn delete_all(&self, id: &str) -> Result<(), SecretError> {
        self.keychain.delete_all(id)
    }
}

/// A provider may renew a token while a join runs, and the one before is worth nothing then.
#[tokio::test]
async fn a_token_renewed_during_a_join_stays() {
    let elsewhere = tempfile::tempdir().unwrap();
    Device::new().starts(elsewhere.path(), None).await;
    let dir = tempfile::tempdir().unwrap();
    let db = DbHandle::open(dir.path().join("aperio.sqlite")).unwrap();
    let renews = Arc::new(Renews::default());
    let device = Device::started(db, renews.clone(), dir);
    let accounts = AccountsRepo::new(&device.shared);
    let work = accounts.create(AdapterKind::new("server"), "Work", "{}");
    let (work, slot) = (work.unwrap().id, SecretSlot::RefreshToken);
    device.secrets.store(&work, slot, "held").unwrap();
    let (log, shared, plugins) = (&device.parts.sync.writer, &device.shared, &device.plugins);
    crate::credential_sync::emit_credential_set(log, shared, plugins, &work, slot, "held");

    renews.now.store(true, Ordering::SeqCst);
    device.joins(elsewhere.path(), None).await.unwrap();
    assert!(!renews.now.load(Ordering::SeqCst));
    assert_eq!(device.secrets.retrieve(&work, slot).unwrap(), "renewed");
}

/// The same where the dataset brings an older one of its own: what stood here right before that
/// is the newest.
#[tokio::test]
async fn a_token_renewed_before_the_dataset_writes_stays() {
    let (home, plain) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (first, slot) = (Device::new(), SecretSlot::RefreshToken);
    let accounts = AccountsRepo::new(&first.shared);
    let work = accounts.create(AdapterKind::new("server"), "Work", "{}");
    let work = work.unwrap().id;
    first.secrets.store(&work, slot, "old").unwrap();
    first.starts(home.path(), Some(PASSPHRASE)).await;
    first.round().await.unwrap();
    Device::new().starts(plain.path(), None).await;

    let dir = tempfile::tempdir().unwrap();
    let db = DbHandle::open(dir.path().join("aperio.sqlite")).unwrap();
    let renews = Arc::new(Renews::default());
    let device = Device::started(db, renews.clone(), dir);
    device.joins(home.path(), Some(PASSPHRASE)).await.unwrap();
    assert!(device.moves(plain.path()).await);
    device.secrets.store(&work, slot, "held").unwrap();
    let (log, shared, plugins) = (&device.parts.sync.writer, &device.shared, &device.plugins);
    crate::credential_sync::emit_credential_set(log, shared, plugins, &work, slot, "held");

    renews.now.store(true, Ordering::SeqCst);
    device.knows(home.path());
    assert_eq!(device.selects(Some(PASSPHRASE)).await, Ok(true));
    assert!(!renews.now.load(Ordering::SeqCst));
    assert_eq!(device.secrets.retrieve(&work, slot).unwrap(), "renewed");
}

/// The app ends with the key of another dataset in the keychain, before it is written down that
/// this device syncs with that one. What it then sends to its own can be read there.
#[tokio::test]
async fn a_key_that_came_too_early_goes_again() {
    let (home, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (leaves, other) = (Device::new(), Device::new());
    leaves.starts(home.path(), Some(PASSPHRASE)).await;
    other.starts(elsewhere.path(), Some("another one")).await;
    let target = Stubborn::at(&other);
    target.refuses.store(false, Ordering::SeqCst);
    let onboarding = leaves.host().onboarding;
    onboarding
        .accept_remote(target.as_ref(), None)
        .await
        .unwrap();
    leaves.host().keep_key(&other.key().unwrap()).unwrap();
    assert_eq!(leaves.key(), other.key());

    let leaves = leaves.reopened();
    assert_eq!(leaves.state(), (true, true));
    leaves.makes("Since");
    leaves.round().await.unwrap();
    let joins = Device::new();
    joins.joins(home.path(), Some(PASSPHRASE)).await.unwrap();
    assert_eq!(joins.names(), ["Since"]);
}

/// With part of another dataset over its rows, a device syncs with nobody, whatever is done to
/// the account it syncs through.
#[tokio::test]
async fn what_may_be_anothers_is_not_sent() {
    let home = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(home.path(), None).await;
    let orchestrator = &device.parts.sync.orchestrator;
    crate::event_log::before_join::keep(&device.shared).unwrap();
    orchestrator.deconfigure();
    device.host().open_anew().unwrap();
    assert!(orchestrator.adapter_handle().is_none());
    assert!(device.host().onboarding.give_up().await.unwrap());
    device.host().open_anew().unwrap();
    assert!(orchestrator.adapter_handle().is_some());
}

/// A sound this device uploaded elsewhere goes to the dataset it comes to, too.
#[tokio::test]
async fn sounds_go_where_the_device_goes() {
    let places = [(); 3].map(|()| tempfile::tempdir().unwrap());
    let [home, there, empty] = &places;
    Device::new().starts(there.path(), None).await;
    let device = Device::new();
    let sound = Path::new("assets/sounds").join(format!("{}.mp3", "a".repeat(64)));
    let own = device.dir.path().join(&sound);
    std::fs::create_dir_all(own.parent().unwrap()).unwrap();
    std::fs::write(own, b"sound").unwrap();
    device.starts(home.path(), None).await;
    device.round().await.unwrap();
    for (place, joins) in [(there, true), (empty, false)] {
        assert_eq!(device.moves(place.path()).await, joins);
        device.round().await.unwrap();
    }
    for place in &places {
        assert!(place.path().join(&sound).is_file());
    }
}

/// What changed here after another device deleted it stands as it was, and so does what only
/// this device hangs on it. A group that was dissolved is as long gone as it says.
#[tokio::test]
async fn what_changed_after_its_deletion_was_never_gone() {
    let (before, after) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (first, second) = (Device::new(), Device::new());
    let group = |device: &Device, id: &str, event: &str| {
        let at = Utc::now().to_rfc3339();
        let member = |event: &str| {
            serde_json::json!({
                "calendar_id": "c", "event_id": event, "title": "", "starts_at": "", "added_at": at
            })
        };
        let members = [member(&format!("{id}-1")), member(event)];
        let group = serde_json::json!({
            "id": id, "created_at": at, "updated_at": at, "members": members
        });
        let group: cal_core::EventGroup = serde_json::from_value(group).unwrap();
        device.local().upsert_event_group_from_sync(&group).unwrap();
        device.tells(SyncEvent::EventGroupUpdated, id, &group);
    };
    let grouped = |device: &Device| -> Vec<(String, usize)> {
        let groups = device.local().dump_event_groups_for_snapshot().unwrap();
        let groups = groups.into_iter().map(|it| (it.id, it.members.len()));
        groups.collect()
    };
    first.starts(before.path(), None).await;
    first.makes("Label");
    group(&first, "changed", "old");
    group(&first, "other", "old-2");
    first.round().await.unwrap();
    second.joins(before.path(), None).await.unwrap();
    let label = second.label("Label");
    let overrides = OverridesRepo::new(&second.shared);
    let kind = ContainerKind::Calendar;
    overrides
        .set_color_label("external", kind, label.id.as_str())
        .unwrap();

    first.deletes("Label");
    for id in ["changed", "other"] {
        let at = Utc::now().to_rfc3339();
        first.local().delete_event_group_from_sync(id, &at).unwrap();
        let gone = SyncEvent::EventGroupDissolved(IdPayload { id: id.into() });
        first.parts.sync.writer.append(gone);
    }
    second.renames("Label", "Renamed");
    group(&second, "changed", "new");
    let since = Utc::now();
    first.moves(after.path()).await;
    assert!(second.moves(after.path()).await);
    second.round().await.unwrap();
    first.round().await.unwrap();
    for device in [&second, &first] {
        assert_eq!(device.names(), ["Renamed"]);
        assert_eq!(grouped(device), [("changed".to_owned(), 2)]);
    }
    assert_eq!(overrides.list_color_overrides().unwrap().len(), 1);
    let stones = second.local().dump_event_group_tombstones_for_snapshot();
    let stones = stones.unwrap();
    assert_eq!(stones.len(), 2);
    for stone in stones {
        assert!(stone.dissolved_at < since.to_rfc3339(), "{stone:?}");
    }
}

/// A device that comes back to a dataset has what happened there meanwhile, and brings what it
/// did elsewhere.
#[tokio::test]
async fn a_device_comes_back_to_a_dataset() {
    let (home, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (stays, leaves) = (Device::new(), Device::new());
    stays.starts(home.path(), None).await;
    leaves.joins(home.path(), None).await.unwrap();
    assert!(!leaves.moves(elsewhere.path()).await);
    stays.makes("Meanwhile");
    stays.round().await.unwrap();
    leaves.makes("Elsewhere");
    leaves.round().await.unwrap();

    assert!(leaves.moves(home.path()).await);
    assert_eq!(leaves.names(), ["Elsewhere", "Meanwhile"]);
    leaves.round().await.unwrap();
    stays.round().await.unwrap();
    assert_eq!(stays.names(), leaves.names());
    // Choosing what is chosen brings nothing.
    assert_eq!(leaves.selects(None).await, Ok(false));
}

/// Whoever agreed to a dataset does not begin one where it went meanwhile, and a snapshot
/// alone is what is left of one.
#[tokio::test]
async fn a_dataset_that_went_after_the_question_is_missed() {
    for passphrase in [None, Some(PASSPHRASE)] {
        let folder = tempfile::tempdir().unwrap();
        Device::new().starts(folder.path(), passphrase).await;
        std::fs::remove_file(folder.path().join("meta.json")).unwrap();
        let device = Device::new();
        device.knows(folder.path());
        let host = device.host();
        assert_eq!(
            code(host.select("local", passphrase, true).await),
            "not_found"
        );
        assert!(!folder.path().join("meta.json").exists());
        assert_eq!(device.state(), (false, false));
        let seen = host.preview("local", None).await.unwrap();
        assert_eq!(seen, SyncPreview::Empty { leftovers: true });
    }
}

/// The target, but when told it refuses `meta.json`, or stops at the snapshot until it is
/// let go on.
struct Stubborn {
    inner: Arc<dyn SyncAdapter>,
    refuses: AtomicBool,
    stops: AtomicBool,
    stopped: Notify,
    goes_on: Notify,
}

impl Stubborn {
    fn at(device: &Device) -> Arc<Self> {
        let orchestrator = &device.parts.sync.orchestrator;
        let stubborn = Arc::new(Self {
            inner: orchestrator.adapter_handle().unwrap(),
            refuses: AtomicBool::new(false),
            stops: AtomicBool::new(false),
            stopped: Notify::new(),
            goes_on: Notify::new(),
        });
        orchestrator.configure(stubborn.clone());
        stubborn
    }

    /// Runs `change` with `meanwhile` in the middle of it, at the snapshot.
    async fn halfway<T>(&self, change: impl Future<Output = T>, meanwhile: impl FnOnce()) -> T {
        self.stops.store(true, Ordering::SeqCst);
        let ((), done) = tokio::join!(
            async {
                self.stopped.notified().await;
                meanwhile();
                self.stops.store(false, Ordering::SeqCst);
                self.goes_on.notify_one();
            },
            change,
        );
        done
    }
}

#[async_trait]
impl SyncAdapter for Stubborn {
    async fn test_connection(&self) -> SyncResult<()> {
        self.inner.test_connection().await
    }
    async fn fetch_meta(&self) -> SyncResult<Option<MetaJson>> {
        self.inner.fetch_meta().await
    }
    async fn push_meta(&self, meta: &MetaJson) -> SyncResult<()> {
        if self.refuses.load(Ordering::SeqCst) {
            return Err(SyncError::network("reset"));
        }
        self.inner.push_meta(meta).await
    }
    async fn fetch_new_logs(&self, since: &DeviceCursor) -> SyncResult<Vec<LogFile>> {
        self.inner.fetch_new_logs(since).await
    }
    async fn push_log(&self, log: &LogFile) -> SyncResult<()> {
        self.inner.push_log(log).await
    }
    async fn fetch_snapshot(&self) -> SyncResult<Option<Snapshot>> {
        if self.stops.load(Ordering::SeqCst) {
            self.stopped.notify_one();
            self.goes_on.notified().await;
        }
        self.inner.fetch_snapshot().await
    }
    async fn push_snapshot(&self, snapshot: &Snapshot) -> SyncResult<()> {
        self.inner.push_snapshot(snapshot).await
    }
    async fn delete_log(&self, name: &LogFileName) -> SyncResult<()> {
        self.inner.delete_log(name).await
    }
    async fn push_sound_asset(&self, hash: &str, ext: &str, bytes: &[u8]) -> SyncResult<()> {
        self.inner.push_sound_asset(hash, ext, bytes).await
    }
    async fn fetch_sound_asset(&self, hash: &str, ext: &str) -> SyncResult<Option<Vec<u8>>> {
        self.inner.fetch_sound_asset(hash, ext).await
    }
}

/// Where `meta.json` did not go through, the dataset is still a plain one, and so is what
/// this device writes into it.
#[tokio::test]
async fn an_encryption_that_was_not_told_is_taken_back() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(folder.path(), None).await;
    device.round().await.unwrap();
    let stubborn = Stubborn::at(&device);
    stubborn.refuses.store(true, Ordering::SeqCst);
    let refused = device.host().enable_encryption(PASSPHRASE).await;
    assert_eq!(code(refused), "network");
    assert_eq!(device.state(), (true, false));

    stubborn.refuses.store(false, Ordering::SeqCst);
    device.makes("StaysPlain");
    device.round().await.unwrap();
    assert!(readable(folder.path(), "StaysPlain"));
    device.host().enable_encryption(PASSPHRASE).await.unwrap();
    assert!(!readable(folder.path(), "StaysPlain"));
    device.round().await.unwrap();
}

/// Where a log cannot be read, the device goes on encrypting, and the next try works.
#[tokio::test]
async fn an_encryption_that_cannot_be_taken_off_stays_on() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(folder.path(), Some(PASSPHRASE)).await;
    device.makes("Sent");
    device.round().await.unwrap();
    let unreadable = unreadable_log(folder.path());
    let refused = device.host().disable_encryption(PASSPHRASE).await;
    assert_eq!(code(refused), "io");
    assert_eq!(device.state(), (true, true));
    assert!(!readable(folder.path(), "Sent"));

    std::fs::remove_dir(&unreadable).unwrap();
    device.host().disable_encryption(PASSPHRASE).await.unwrap();
    assert_eq!(device.state(), (true, false));
    assert!(readable(folder.path(), "Sent"));
}

/// Named like a log, and no file.
fn unreadable_log(folder: &Path) -> PathBuf {
    let name = LogFileName::new(Utc::now(), DeviceId::from_string("nas".into()));
    let path = folder.join("log").join(name.to_filename());
    std::fs::create_dir(&path).unwrap();
    path
}

/// Where only `meta.json` did not go through, nothing encrypts here any more. A second try
/// that fails leaves it at that: the flag beside a plain adapter would let the secrets out
/// readable.
#[tokio::test]
async fn a_second_try_that_fails_raises_no_flag() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(folder.path(), Some(PASSPHRASE)).await;
    device.round().await.unwrap();
    let (meta, aside) = (folder.path().join("meta.json"), folder.path().join("aside"));
    let host = device.host();
    let refused = Stubborn::at(&device)
        .halfway(host.disable_encryption(PASSPHRASE), || {
            std::fs::rename(&meta, &aside).unwrap();
            std::fs::create_dir(&meta).unwrap();
        })
        .await;
    assert_eq!(code(refused), "io");
    assert_eq!(device.state(), (true, false));
    std::fs::remove_dir(&meta).unwrap();
    std::fs::rename(&aside, &meta).unwrap();

    let unreadable = unreadable_log(folder.path());
    let refused = host.disable_encryption(PASSPHRASE).await;
    assert_eq!(code(refused), "io");
    assert_eq!(device.state(), (true, false));

    std::fs::remove_dir(&unreadable).unwrap();
    host.disable_encryption(PASSPHRASE).await.unwrap();
    let second = Device::new();
    second.joins(folder.path(), None).await.unwrap();
}

/// Who lets go of the target while its encryption is switched does not sync there again;
/// the switch is still finished, for the other devices.
#[tokio::test]
async fn a_target_that_is_let_go_of_stays_gone() {
    for encrypts in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let device = Device::new();
        let before = (!encrypts).then_some(PASSPHRASE);
        device.starts(folder.path(), before).await;
        device.round().await.unwrap();
        let (host, stubborn) = (device.host(), Stubborn::at(&device));
        let lets_go = || host.disconnect().unwrap();
        let switched = match encrypts {
            true => {
                let on = host.enable_encryption(PASSPHRASE);
                stubborn.halfway(on, lets_go).await
            }
            false => {
                let off = host.disable_encryption(PASSPHRASE);
                stubborn.halfway(off, lets_go).await
            }
        };
        switched.unwrap();
        assert_eq!(device.state(), (false, encrypts));
        let after = encrypts.then_some(PASSPHRASE);
        Device::new().joins(folder.path(), after).await.unwrap();
    }
}

/// What waited for a round goes by the target there is once the wait is over.
#[tokio::test]
async fn what_waited_takes_no_target_from_before() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(folder.path(), Some(PASSPHRASE)).await;
    let host = device.host();
    let mut compact = pin!(async { code(host.compact().await) });
    let mut change = pin!(async { code(host.change_passphrase(PASSPHRASE, "new").await) });
    let mut resume = pin!(async { code(host.resume().await) });
    let mut forget = pin!(async { code(host.forget_device("other").await) });
    let hold = device.parts.sync.orchestrator.hold_rounds().await.unwrap();
    let soon = Duration::from_millis(50);
    let mut waits: [Pin<&mut dyn Future<Output = &'static str>>; 4] = [
        compact.as_mut(),
        change.as_mut(),
        resume.as_mut(),
        forget.as_mut(),
    ];
    for wait in &mut waits {
        assert!(tokio::time::timeout(soon, wait.as_mut()).await.is_err());
    }
    drop(hold);
    host.disconnect().unwrap();
    for wait in waits {
        assert_eq!(wait.await, "not_configured");
    }
    Device::new()
        .joins(folder.path(), Some(PASSPHRASE))
        .await
        .unwrap();
}

/// A compaction that waited while the encryption was switched on encrypts too. Through the
/// adapter from before it would write every secret readable.
#[tokio::test]
async fn a_compaction_that_waited_encrypts() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(folder.path(), None).await;
    device.makes("NeverPlain");
    let host = device.host();
    let mut compact = Box::pin(host.compact());
    let hold = device.parts.sync.orchestrator.hold_rounds().await.unwrap();
    let soon = Duration::from_millis(50);
    assert!(tokio::time::timeout(soon, &mut compact).await.is_err());
    drop(hold);
    host.enable_encryption(PASSPHRASE).await.unwrap();
    compact.await.unwrap();
    assert!(!readable(folder.path(), "NeverPlain"));
}

/// A round goes on with the adapter it began with. So whatever changes the target or its
/// encryption waits until none runs, and does nothing before.
#[tokio::test]
async fn nothing_is_switched_beside_a_round() {
    let folder = tempfile::tempdir().unwrap();
    let (plain, encrypted) = (Device::new(), Device::new());
    plain.starts(&folder.path().join("plain"), None).await;
    let own = folder.path().join("own");
    encrypted.starts(&own, Some(PASSPHRASE)).await;
    let holds = [&plain, &encrypted].map(|device| &device.parts.sync.orchestrator);
    let holds = (
        holds[0].hold_rounds().await.unwrap(),
        holds[1].hold_rounds().await.unwrap(),
    );
    let (host, other) = (plain.host(), encrypted.host());
    let values = form(&own);
    let waits: [(&str, Pin<Box<dyn Future<Output = ()> + '_>>); 8] = [
        (
            "enable",
            Box::pin(async { drop(host.enable_encryption("new").await) }),
        ),
        ("compact", Box::pin(async { drop(host.compact().await) })),
        (
            "adopt",
            Box::pin(async { drop(host.adopt(at(&values), None, None).await) }),
        ),
        (
            "accept",
            Box::pin(async { drop(host.accept(at(&values), None, Some(PASSPHRASE)).await) }),
        ),
        (
            "select",
            Box::pin(async {
                let _ = plain.selects(None).await;
            }),
        ),
        (
            "disable",
            Box::pin(async { drop(other.disable_encryption(PASSPHRASE).await) }),
        ),
        (
            "passphrase",
            Box::pin(async { drop(other.change_passphrase(PASSPHRASE, "new").await) }),
        ),
        (
            "go along",
            Box::pin(async { drop(other.adopt_encryption(PASSPHRASE).await) }),
        ),
    ];
    for (what, wait) in waits {
        let waited = tokio::time::timeout(Duration::from_millis(100), wait).await;
        assert!(waited.is_err(), "{what}");
        assert_eq!(
            (plain.state(), encrypted.state()),
            ((true, false), (true, true)),
            "{what}"
        );
    }
    drop(holds);
    plain.host().enable_encryption("new").await.unwrap();
    other.disable_encryption(PASSPHRASE).await.unwrap();
}

/// Another device starts a dataset while this one waits for its round: that one counts.
#[tokio::test]
async fn a_dataset_that_came_first_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let (late, first) = (Device::new(), Device::new());
    late.knows(folder.path());
    late.selects(None).await.unwrap();
    let hold = late.parts.sync.orchestrator.hold_rounds().await.unwrap();
    let host = late.host();
    let (refused, ()) = tokio::join!(host.enable_encryption("its own"), async {
        first.starts(folder.path(), Some(PASSPHRASE)).await;
        drop(hold);
    });
    assert_eq!(code(refused), "conflict");
    late.host().adopt_encryption(PASSPHRASE).await.unwrap();
}

/// A device that encrypts already and is asked for the passphrase encrypts once.
#[tokio::test]
async fn going_along_again_encrypts_once() {
    let folder = tempfile::tempdir().unwrap();
    let (first, second) = (Device::new(), Device::new());
    first.starts(folder.path(), Some(PASSPHRASE)).await;
    second.joins(folder.path(), Some(PASSPHRASE)).await.unwrap();
    first.host().adopt_encryption(PASSPHRASE).await.unwrap();
    first.makes("Once");
    first.round().await.unwrap();
    second.round().await.unwrap();
    assert!(second.has("Once"));
}

/// The dataset is plain again, the key is gone, and what waited here went out with it.
#[tokio::test]
async fn encryption_is_switched_off() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(folder.path(), Some(PASSPHRASE)).await;
    device.makes("Sent");
    device.round().await.unwrap();
    device.makes("Waiting");
    device.parts.sync.writer.flush().await;

    let host = device.host();
    assert_eq!(code(host.disable_encryption(" ").await), "invalid_input");
    assert_eq!(
        code(host.disable_encryption("another").await),
        "decryption_failed",
    );
    assert_eq!(device.state(), (true, true));
    let done = host.disable_encryption(PASSPHRASE).await.unwrap();
    assert!(
        done.logs_rewritten > 0 && done.snapshot_rewritten,
        "{done:?}"
    );
    assert_eq!(device.state(), (true, false));
    assert_eq!(device.key(), None);
    for name in ["Sent", "Waiting"] {
        assert!(readable(folder.path(), name), "{name}");
    }
    assert_eq!(
        code(host.disable_encryption(PASSPHRASE).await),
        "not_configured",
    );
    device.round().await.unwrap();
    let second = Device::new();
    second.joins(folder.path(), None).await.unwrap();
    assert!(second.has("Sent") && second.has("Waiting"));
}

/// The new passphrase opens the dataset, the old one does not, and the devices that hold
/// the key go on.
#[tokio::test]
async fn a_passphrase_is_changed() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(folder.path(), Some("old")).await;
    let key = device.key();
    let host = device.host();
    assert_eq!(
        code(host.change_passphrase("another", "new").await),
        "decryption_failed",
    );
    host.change_passphrase("old", "new").await.unwrap();
    assert_eq!(device.key(), key);
    device.makes("Secret");
    device.round().await.unwrap();

    let second = Device::new();
    let refused = second.joins(folder.path(), Some("old")).await;
    assert_eq!(refused, Err("decryption_failed"));
    second.joins(folder.path(), Some("new")).await.unwrap();
    assert!(second.has("Secret"));
}

/// Without a target there is nothing to change, and a blank passphrase is no passphrase.
#[tokio::test]
async fn what_needs_a_target_or_a_passphrase_says_so() {
    let device = Device::new();
    let host = device.host();
    for (blank, unconfigured) in [
        (
            host.enable_encryption(" ").await.map(|_| ()),
            host.enable_encryption("pp").await.map(|_| ()),
        ),
        (
            host.disable_encryption(" ").await.map(|_| ()),
            host.disable_encryption("pp").await.map(|_| ()),
        ),
        (
            host.adopt_encryption(" ").await,
            host.adopt_encryption("pp").await,
        ),
        (
            host.change_passphrase("old", " ").await,
            host.change_passphrase("old", "new").await,
        ),
        (
            host.forget_device(" ").await,
            host.forget_device("other").await,
        ),
    ] {
        assert_eq!(code(blank), "invalid_input");
        assert_eq!(code(unconfigured), "not_configured");
    }
    assert_eq!(code(host.resume().await), "not_configured");
    assert_eq!(code(host.compact().await), "not_configured");
    assert_eq!(code(host.devices().await), "not_configured");
}

/// A plain dataset has no encryption to change or to go along with.
#[tokio::test]
async fn a_plain_dataset_is_told_apart() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new();
    device.starts(folder.path(), None).await;
    let host = device.host();
    for refused in [
        host.adopt_encryption("pp").await,
        host.change_passphrase("old", "new").await,
        host.disable_encryption("pp").await.map(|_| ()),
    ] {
        assert_eq!(code(refused), "not_configured");
    }
}

/// The registry of the dataset, and the two repairs a device can ask for.
#[tokio::test]
async fn the_dataset_is_looked_after() {
    let folder = tempfile::tempdir().unwrap();
    let (first, second) = (Device::new(), Device::new());
    first.starts(folder.path(), None).await;
    second.joins(folder.path(), None).await.unwrap();
    let host = first.host();
    let ids = |devices: Vec<DeviceSummary>| -> Vec<(String, bool)> {
        let told = devices.into_iter();
        told.map(|device| (device.id, device.is_this_device))
            .collect()
    };
    let there = ids(host.devices().await.unwrap());
    let own = there.iter().find(|(_, own)| *own).unwrap().0.clone();
    let other = there.iter().find(|(_, own)| !*own).unwrap().0.clone();
    assert!(host.forget_device(&own).await.is_err());
    host.forget_device(&other).await.unwrap();
    assert_eq!(ids(host.devices().await.unwrap()), [(own, true)]);

    first.makes("Kept");
    first.round().await.unwrap();
    host.compact().await.unwrap();
    let rows = SyncLogRepo::new(&first.shared).list(10).unwrap();
    assert!(!rows.is_empty(), "the compaction left no line");
    second.host().resume().await.unwrap();
    assert!(second.has("Kept"));
}

/// The question about a server's key: a new one, the known one, or a changed one with what
/// was confirmed. A pin that cannot be read is no first use.
#[tokio::test]
async fn a_presented_host_key_is_compared() {
    let device = Device::new();
    let host = device.host();
    let seen = |fingerprint: &str| {
        let seen = host.compared("nas:22".into(), fingerprint.into());
        seen.map(|seen| seen.status)
    };
    assert_eq!(seen("SHA256:a").unwrap(), HostKeyPreviewStatus::New);
    assert_eq!(code(host.trust_host_key("nas:22", " ")), "invalid_input");
    assert_eq!(code(host.trust_host_key(" ", "SHA256:a")), "invalid_input");
    host.trust_host_key(" nas:22 ", "SHA256:a").unwrap();
    assert_eq!(seen("SHA256:a").unwrap(), HostKeyPreviewStatus::Unchanged);
    let stored = "SHA256:a".to_owned();
    let changed = HostKeyPreviewStatus::Changed { stored };
    assert_eq!(seen("SHA256:b").unwrap(), changed);
    assert_eq!(code(host.forget_host_key(" ")), "invalid_input");
    host.forget_host_key("nas:22").unwrap();
    assert_eq!(seen("SHA256:b").unwrap(), HostKeyPreviewStatus::New);

    // The built-in store is no server.
    assert_eq!(code(host.host_key_of("local").await), "invalid_input");
    assert!(host.host_key_pin_of("local").unwrap().is_none());
    assert!(host.host_key_pin_of("nope").unwrap().is_none());
    for (kind, refusal) in [("local", "invalid_input"), ("vault", "plugin_missing")] {
        let values = form(Path::new("/dataset"));
        let target = Described {
            kind,
            values: &values,
        };
        assert_eq!(code(host.host_key_described(target).await), refusal);
    }

    let conn = device.shared.lock().unwrap();
    conn.execute("DROP TABLE user_prefs", []).unwrap();
    drop(conn);
    assert_eq!(code(seen("SHA256:b")), "internal");
}
