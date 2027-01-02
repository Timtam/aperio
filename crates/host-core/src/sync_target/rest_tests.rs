//! What is left of the other form, in a folder: what becomes of each of its files, and when
//! nobody asks for them any more.

use adapter_local::LocalFsSyncAdapter;
use chrono::{DateTime, Utc};
use sync_core::{CredentialPayload, EventEnvelope, IdPayload, LogFileName, Snapshot, SyncEvent};
use sync_engine::test_support::FakeSecrets;
use sync_engine::whitelist::PREF_E2E_ENABLED;
use sync_engine::SecretSlot;

use super::*;
use crate::db::DbHandle;
use crate::sync_target::SECRET_ACCOUNT_E2E;

const KEY: [u8; KEY_LEN] = [7; KEY_LEN];
const OTHER_KEY: [u8; KEY_LEN] = [8; KEY_LEN];

struct Place {
    at: LocalFsSyncAdapter,
    db: SharedConn,
    secrets: FakeSecrets,
    device: DeviceId,
    _db: DbHandle,
    dir: tempfile::TempDir,
}

impl Place {
    /// A dataset this device has a key of, that is `encrypted` from now on.
    fn new(encrypted: bool, rest: &Rest) -> Self {
        use base64::Engine as _;
        let dir = tempfile::tempdir().unwrap();
        for folder in ["remote", "remote/log"] {
            std::fs::create_dir(dir.path().join(folder)).unwrap();
        }
        let db = DbHandle::open(dir.path().join("aperio.sqlite")).unwrap();
        let place = Self {
            at: LocalFsSyncAdapter::new(dir.path().join("remote")),
            db: db.shared(),
            secrets: FakeSecrets::default(),
            device: DeviceId::from_string("own".into()),
            _db: db,
            dir,
        };
        let key = base64::engine::general_purpose::STANDARD.encode(KEY);
        let slot = SecretSlot::SyncEncryptionKey;
        place.secrets.store(SECRET_ACCOUNT_E2E, slot, &key).unwrap();
        if encrypted {
            place.prefs().set(PREF_E2E_ENABLED, "true").unwrap();
        }
        rest.keep(&place.prefs()).unwrap();
        place
    }

    fn prefs(&self) -> UserPrefsRepo<'_> {
        UserPrefsRepo::new(&self.db)
    }

    fn path(&self, device: &str) -> std::path::PathBuf {
        let name = LogFileName::new(at(1), DeviceId::from_string(device.into()));
        self.dir.path().join("remote/log").join(name.to_filename())
    }

    fn writes(&self, device: &str, bytes: &[u8]) {
        std::fs::write(self.path(device), bytes).unwrap();
    }

    fn holds(&self, device: &str) -> Vec<u8> {
        std::fs::read(self.path(device)).unwrap()
    }

    fn opens(&self, device: &str) -> Vec<u8> {
        decrypt(&KEY, &self.holds(device)).unwrap()
    }

    /// A round's look at it. Answers how many files it wrote.
    async fn round(&self) -> usize {
        let done = go_over(&self.db, &self.secrets, &self.device, &self.at).await;
        done.unwrap().logs_rewritten
    }

    fn left(&self) -> Option<Rest> {
        Rest::of(&self.prefs()).unwrap()
    }

    fn left_names(&self) -> Vec<String> {
        match self.left() {
            Some(Rest::Named(names)) => names.into_keys().collect(),
            left => panic!("{left:?}"),
        }
    }

    fn name(&self, device: &str) -> String {
        let name = self.path(device).file_name().unwrap().to_owned();
        name.into_string().unwrap()
    }

    fn has_key(&self) -> bool {
        e2e_key(&self.secrets).is_some()
    }
}

fn at(minute: i64) -> DateTime<Utc> {
    DateTime::UNIX_EPOCH + chrono::Duration::minutes(minute)
}

fn line(event: SyncEvent) -> String {
    let device = DeviceId::from_string("own".into());
    let envelope = EventEnvelope::new(device, event);
    format!("{}\n", serde_json::to_string(&envelope).unwrap())
}

fn change() -> String {
    line(SyncEvent::TaskDeleted(IdPayload { id: "t".into() }))
}

fn sealed(text: &str) -> Vec<u8> {
    encrypt(&KEY, text.as_bytes()).unwrap()
}

/// What anybody could read is encrypted, also where this version cannot read it. A file that
/// ends in the middle of a line may still be written, and waits until it was seen twice.
#[tokio::test]
async fn what_is_readable_is_encrypted() {
    let place = Place::new(true, &Rest::All);
    let (change, newer) = (change(), "{\"event\":\"of a newer version\"}\n");
    place.writes("own", change.as_bytes());
    place.writes("newer", newer.as_bytes());
    place.writes("torn", b"{\"id\":");
    place.writes("done", &sealed("kept"));
    place.writes("other", &encrypt(&OTHER_KEY, b"{}\n").unwrap());
    let before = ["done", "other"].map(|device| place.holds(device));

    assert_eq!(place.round().await, 2);
    assert_eq!(place.opens("own"), change.as_bytes());
    assert_eq!(place.opens("newer"), newer.as_bytes());
    assert_eq!(place.holds("torn"), b"{\"id\":");
    assert_eq!(place.left(), Some(Rest::All), "they may still be written");

    assert_eq!(place.round().await, 0);
    assert_eq!(place.left_names(), [place.name("torn")]);
    assert_eq!(place.round().await, 1, "nobody wrote it any further");
    assert_eq!(place.opens("torn"), b"{\"id\":");
    assert_eq!(place.round().await, 0);
    assert_eq!(place.left(), None);
    assert!(place.has_key());
    let after = ["done", "other"].map(|device| place.holds(device));
    assert_eq!(after, before);
}

/// The passwords in them do not become readable, and where a newer version's line may hold one,
/// the file stays as it is, with the key that opens it.
#[tokio::test]
async fn what_becomes_readable_holds_no_password() {
    let place = Place::new(false, &Rest::All);
    let password = line(SyncEvent::CredentialSet(CredentialPayload {
        account_id: "a".into(),
        slot: "password".into(),
        secret: "hunter2".into(),
    }));
    let change = change();
    place.writes("own", &sealed(&format!("{password}{change}")));
    place.writes("newer", &sealed("{\"event\":\"of a newer version\"}\n"));
    let other = encrypt(&OTHER_KEY, b"{}\n").unwrap();
    place.writes("other", &other);
    let body = serde_json::json!({"credentials": ["hunter2"], "dump": {}});
    let snapshot = Snapshot::new(at(1), "1.0.0", body).seal(&KEY).unwrap();
    place.at.push_snapshot(&snapshot).await.unwrap();

    assert_eq!(place.round().await, 1);
    assert_eq!(place.holds("own"), change.as_bytes());
    let snapshot = place.at.fetch_snapshot().await.unwrap().unwrap();
    assert_eq!(snapshot.body, serde_json::json!({"dump": {}}));
    for _ in 0..3 {
        assert_eq!(place.round().await, 0);
    }
    assert_eq!(place.left_names(), [place.name("newer")]);
    assert!(place.has_key());
    assert_eq!(place.holds("other"), other);

    std::fs::remove_file(place.path("newer")).unwrap();
    place.round().await;
    assert_eq!((place.left(), place.has_key()), (None, false));
}

/// A device that goes along with an encryption brings its own files: what others left readable
/// may be somebody's who put it there.
#[tokio::test]
async fn whoever_goes_along_brings_its_own() {
    let place = Place::new(true, &Rest::Own);
    let change = change();
    place.writes("own", change.as_bytes());
    place.writes("foreign", change.as_bytes());
    let body = serde_json::json!({"dump": {}});
    let snapshot = Snapshot::new(at(1), "1.0.0", body);
    place.at.push_snapshot(&snapshot).await.unwrap();
    assert_eq!(place.round().await, 1);
    assert_eq!(place.left(), Some(Rest::Own));
    assert_eq!(place.round().await, 0);
    assert_eq!(place.left(), None);
    assert_eq!(place.opens("own"), change.as_bytes());
    assert_eq!(place.holds("foreign"), change.as_bytes());
    let now = place.at.fetch_snapshot().await.unwrap().unwrap();
    assert!(!now.is_sealed());
}

/// What the storage does not give out is asked for with every round, and holds up no other. The
/// snapshot that nobody can open stays.
#[tokio::test]
async fn what_is_withheld_is_asked_for_again() {
    let place = Place::new(true, &Rest::All);
    std::fs::create_dir(place.path("withheld")).unwrap();
    let change = change();
    place.writes("own", change.as_bytes());
    assert_eq!(place.round().await, 1);
    for _ in 0..3 {
        assert_eq!(place.round().await, 0);
        assert_eq!(place.left_names(), [place.name("withheld")]);
    }
    std::fs::remove_dir(place.path("withheld")).unwrap();
    place.writes("withheld", change.as_bytes());
    assert_eq!(place.round().await, 1);
    assert_eq!(place.opens("withheld"), change.as_bytes());
}

/// Without the key, which a locked keychain keeps to itself, nothing is done and nothing is
/// forgotten.
#[tokio::test]
async fn without_the_key_it_waits() {
    let place = Place::new(false, &Rest::All);
    place.writes("own", &sealed(&change()));
    let nothing = FakeSecrets::default();
    let done = go_over(&place.db, &nothing, &place.device, &place.at).await;
    assert_eq!(done.unwrap(), Rewritten::default());
    assert_eq!(place.left(), Some(Rest::All));
    assert_eq!(place.round().await, 1);
}

#[test]
fn what_is_left_is_written_down() {
    let named = BTreeMap::from([("a.log".to_owned(), None), ("b.log".to_owned(), Some(3))]);
    for rest in [Rest::All, Rest::Own, Rest::Named(named)] {
        let place = Place::new(true, &rest);
        assert_eq!(place.left(), Some(rest));
    }
    let place = Place::new(true, &Rest::All);
    place
        .prefs()
        .set(PREF_E2E_REST, "a newer version's")
        .unwrap();
    assert_eq!(place.left(), Some(Rest::All));
}
