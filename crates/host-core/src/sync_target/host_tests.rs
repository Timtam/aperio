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
use tokio::sync::Notify;

use super::*;
use crate::accounts::AdapterKind;
use crate::db::DbHandle;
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
        let plugins = Arc::new(PluginManager::new("0.0.0"));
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
            secrets,
            dir,
            ..
        } = self;
        drop(parts);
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
        let writer = &self.parts.sync.writer;
        writer.append(SyncEvent::ColorLabelCreated(EventPayload {
            id: label.id.as_str().to_string(),
            fields: serde_json::to_value(&label).unwrap(),
        }));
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

    /// Makes a task there and tells nobody. Answers its id.
    fn task_in(&self, list: &str, section: &str) -> String {
        let new = serde_json::json!({
            "title": "Task", "priority": "medium", "status": "open", "reminders": [],
            "section_id": section
        });
        let new = serde_json::from_value(new).unwrap();
        self.local().create_task_sync(list, new).unwrap().id
    }

    fn renames(&self, from: &str, to: &str) {
        let mut label = self.label(from);
        label.name = to.to_owned();
        self.local().update_color_label(label.clone()).unwrap();
        let writer = &self.parts.sync.writer;
        writer.append(SyncEvent::ColorLabelUpdated(EventPayload {
            id: label.id.as_str().to_string(),
            fields: serde_json::json!({ "name": to }),
        }));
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

/// Two devices move to another place one after the other, and both went on meanwhile. Of what
/// both know the newer side stands, a deletion too, and nothing else is told.
#[tokio::test]
async fn the_newer_side_stands_after_a_merge() {
    const SETTING: &str = "view.startOnToday";
    let (before, after) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (first, second) = (Device::new(), Device::new());
    first.starts(before.path(), None).await;
    for name in ["Same", "First", "Second", "GoneFirst", "GoneSecond"] {
        first.makes(name);
    }
    first.sets(SETTING, "false");
    first.round().await.unwrap();
    second.joins(before.path(), None).await.unwrap();
    assert_eq!(second.names(), first.names());

    assert!(!first.moves(after.path()).await);
    second.renames("First", "Older");
    first.renames("First", "Newer");
    first.renames("Second", "Older");
    second.renames("Second", "Latest");
    first.deletes("GoneFirst");
    second.deletes("GoneSecond");
    second.sets(SETTING, "true");
    second.makes("Made");
    first.round().await.unwrap();
    second.round().await.unwrap();

    assert!(second.moves(after.path()).await);
    let names = ["Latest", "Made", "Newer", "Same"];
    assert_eq!(second.names(), names);
    assert_eq!(second.setting(SETTING).as_deref(), Some("true"));
    second.round().await.unwrap();
    first.round().await.unwrap();
    assert_eq!(first.names(), names);
    assert_eq!(first.setting(SETTING).as_deref(), Some("true"));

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
    let writer = &first.parts.sync.writer;
    let lists = ["Goes", "Stays"].map(|name| {
        let list = first
            .local()
            .create_task_list(name, None, None, None, None)
            .unwrap();
        writer.append(SyncEvent::TaskListCreated(EventPayload {
            id: list.id.clone(),
            fields: serde_json::to_value(&list).unwrap(),
        }));
        list.id
    });
    let heading = first
        .local()
        .create_section(&lists[1], "Heading", 0, None)
        .unwrap();
    writer.append(SyncEvent::SectionCreated(EventPayload {
        id: heading.id.clone(),
        fields: serde_json::to_value(&heading).unwrap(),
    }));
    first.round().await.unwrap();
    second.joins(before.path(), None).await.unwrap();

    first.moves(after.path()).await;
    first.local().delete_section(&heading.id).unwrap();
    first.local().delete_task_list(&lists[0]).unwrap();
    for gone in [
        SyncEvent::SectionDeleted(IdPayload {
            id: heading.id.clone(),
        }),
        SyncEvent::TaskListDeleted(IdPayload {
            id: lists[0].clone(),
        }),
    ] {
        writer.append(gone);
    }
    first.round().await.unwrap();
    // Told to nobody, as by a device whose place has it already.
    let made = lists
        .each_ref()
        .map(|list| second.task_in(list, &heading.id));

    assert!(second.moves(after.path()).await);
    second.round().await.unwrap();
    first.round().await.unwrap();
    for device in [&second, &first] {
        let tasks = made
            .each_ref()
            .map(|id| device.local().get_task_by_id(id).unwrap());
        let [gone, stays] = tasks;
        assert!(gone.is_none());
        let stays = stays.expect("in a list that stands");
        assert_eq!((stays.list_id, stays.section_id), (lists[1].clone(), None));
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
