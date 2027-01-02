//! What is asked before and said after, with devices that share the folder of the built-in
//! store. What each step writes is tested in `sync_target`.

use std::path::Path;

use cal_core::message::spoken::say;
use cal_core::outcome::Stands;
use serde_json::json;
use sync_core::LogFileName;

use super::*;
use crate::account_host::tests::{object, Device};
use crate::device_names::local_device_name;

const PASSPHRASE: &str = "correct horse battery";

impl Device {
    pub(super) fn syncs(&self) -> SyncActions<'_> {
        SyncActions { sync: self.sync() }
    }

    pub(super) fn with_accounts(&self) -> AccountActions<'_> {
        AccountActions {
            host: self.host(),
            lang: "de",
        }
    }

    async fn chooses(
        &self,
        place: &SyncPlace,
        passphrase: Option<&str>,
        answers: &Said,
    ) -> Step<SyncPlaceChosen> {
        let (sync, accounts) = (self.syncs(), self.with_accounts());
        sync.choose(&accounts, place, passphrase, answers).await
    }

    /// Starts to sync at `folder`, agreeing to what it is asked.
    pub(super) async fn starts_at(&self, folder: &Path) {
        let place = new_at(folder, "");
        let answers = match self.chooses(&place, None, &Said::default()).await {
            Step::Ask(question) => agreeing(&question),
            _ => return,
        };
        let step = self.chooses(&place, None, &answers).await;
        assert_eq!(done(step).outcome.stands, Stands::Whole);
    }

    /// The built-in account has its folder there from now on.
    fn moves_to(&self, folder: &Path) {
        let sync = self.sync();
        let (prefs, accounts) = (UserPrefsRepo::new(sync.db), AccountsRepo::new(sync.db));
        let loaded = sync_target::LoadedPlugins(sync.plugins);
        let values = object(json!({ "remote_root": folder.to_string_lossy() }));
        sync_target::connect(&prefs, &accounts, sync.secrets, &loaded, "local", &values).unwrap();
    }

    fn is_syncing(&self) -> bool {
        self.sync().orchestrator.adapter_handle().is_some()
    }
}

pub(super) fn new_at(folder: &Path, device_name: &str) -> SyncPlace {
    let values = json!({ "remote_root": folder.to_string_lossy() });
    SyncPlace::New {
        adapter_kind: "local".into(),
        values: FormValues(object(values)),
        device_name: device_name.into(),
    }
}

fn account(id: &str) -> SyncPlace {
    SyncPlace::Account {
        account_id: id.into(),
    }
}

/// The answer that goes on with `question`.
fn agreeing(question: &Question) -> Said {
    let choice = question.choices[0].id.clone();
    Said {
        answers: [(question.id.clone(), choice)].into(),
        go: true,
    }
}

pub(super) fn german(message: &Message) -> String {
    say("de", message)
}

fn asked<T: std::fmt::Debug>(step: Step<T>) -> Question {
    match step {
        Step::Ask(question) => question,
        other => panic!("no question: {other:?}"),
    }
}

fn done<T: std::fmt::Debug>(step: Step<T>) -> T {
    match step {
        Step::Done(done) => done,
        other => panic!("not done: {other:?}"),
    }
}

/// What came of it, in words, and whether it was done.
fn told(outcome: &Outcome) -> (String, bool) {
    (german(&outcome.said), outcome.stands == Stands::Whole)
}

fn refused(words: &str) -> (String, bool) {
    (words.to_owned(), false)
}

fn whole(words: &str) -> (String, bool) {
    (words.to_owned(), true)
}

/// Asks first, and does it once you agreed.
async fn after_asking<F>(question: &str, step: impl Fn(Said) -> F) -> (String, bool)
where
    F: std::future::Future<Output = Step<Outcome>>,
{
    let asks = asked(step(Said::default()).await);
    assert_eq!(german(&asks.title), question);
    assert!(asks.then.is_some(), "the last question");
    told(&done(step(agreeing(&asks)).await))
}

/// The first device of a dataset is not asked. The next one is, with who is there already,
/// and joins only if it agrees.
#[tokio::test]
async fn a_device_that_starts_begins_a_dataset_or_joins_it() {
    let folder = tempfile::tempdir().unwrap();
    let first = Device::new();
    let place = new_at(folder.path(), " Desktop ");
    let begun = done(first.chooses(&place, None, &Said::default()).await);
    let words = "Neuen Datensatz auf diesem Ziel angelegt.";
    assert_eq!(told(&begun.outcome), whole(words));
    assert!(!begun.joined && !begun.asks_passphrase && begun.signed_out.is_empty());
    assert!(first.is_syncing());

    let second = Device::new();
    let place = new_at(folder.path(), "");
    let question = asked(second.chooses(&place, None, &Said::default()).await);
    assert!(!second.is_syncing());
    assert_eq!(german(&question.title), "Diesem Datensatz beitreten?");
    let text = german(&question.text);
    assert!(text.contains("Gerät: Desktop"), "{text}");
    assert_eq!(german(&question.choices[0].label), "Beitreten");
    let joined = second.chooses(&place, None, &agreeing(&question)).await;
    let joined = done(joined);
    let words = "Dem Datensatz auf diesem Ziel beigetreten.";
    assert_eq!(told(&joined.outcome), whole(words));
    assert!(joined.joined && second.is_syncing());
}

/// The accounts that came with a dataset have no credentials here yet.
#[tokio::test]
async fn the_accounts_that_came_are_named() {
    let folder = tempfile::tempdir().unwrap();
    let first = Device::new();
    let server = first.adds("server", crate::account_host::tests::typed());
    let server = server.unwrap();
    first.starts_at(folder.path()).await;

    let second = Device::new();
    let place = new_at(folder.path(), "");
    let question = asked(second.chooses(&place, None, &Said::default()).await);
    let joined = done(second.chooses(&place, None, &agreeing(&question)).await);
    let ids: Vec<_> = joined
        .signed_out
        .iter()
        .map(|row| &row.account.id)
        .collect();
    assert_eq!(ids, [&server.id]);
}

/// An account this device has keeps what is on the device, so the question is another one.
/// A device that is on the dataset already is not asked.
#[tokio::test]
async fn an_account_is_merged_with_the_dataset_there() {
    let (folder, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    Device::new().starts_at(folder.path()).await;
    let device = Device::new();
    device.starts_at(elsewhere.path()).await;
    let own = account("local");
    let again = done(device.chooses(&own, None, &Said::default()).await);
    let words = "Dieses Gerät synchronisiert jetzt über das Konto Local.";
    assert_eq!(told(&again.outcome), whole(words));

    // Its folder is moved to where the others are.
    device.moves_to(folder.path());
    let question = asked(device.chooses(&own, None, &Said::default()).await);
    let title = "Mit diesem Datensatz zusammenführen?";
    assert_eq!(german(&question.title), title);
    let text = german(&question.text);
    assert!(text.starts_with("Bei Local liegt bereits"), "{text}");
    let merged = done(device.chooses(&own, None, &agreeing(&question)).await);
    assert_eq!(told(&merged.outcome), whole(words));
    assert!(merged.joined, "a dataset came");

    // It went while the question stood, and nothing begins where it was.
    let third = tempfile::tempdir().unwrap();
    Device::new().starts_at(third.path()).await;
    device.moves_to(third.path());
    let question = asked(device.chooses(&own, None, &Said::default()).await);
    let meta = third.path().join("meta.json");
    std::fs::remove_file(&meta).unwrap();
    let missed = done(device.chooses(&own, None, &agreeing(&question)).await);
    assert_eq!(missed.outcome.stands, Stands::Nothing);
    assert!(!missed.joined && !meta.exists());
}

/// Where a dataset was, a new one begins only after a question: the old one may come back.
#[tokio::test]
async fn a_dataset_begins_anew_after_a_question() {
    let folder = tempfile::tempdir().unwrap();
    let meta = folder.path().join("meta.json");
    let device = Device::new();
    device.starts_at(folder.path()).await;
    let own = account("local");
    std::fs::remove_file(&meta).unwrap();
    let snapshot = folder.path().join("snapshot.json");
    for (snapshot_stays, log_stays) in [(false, false), (true, false), (false, true)] {
        let leftovers = snapshot_stays || log_stays;
        if !snapshot_stays {
            std::fs::remove_file(&snapshot).unwrap();
        }
        if log_stays {
            let name = LogFileName {
                timestamp: Utc::now(),
                device_id: sync_core::DeviceId::from_string("another".into()),
            };
            let log = folder.path().join("log").join(name.to_filename());
            std::fs::create_dir_all(log.parent().unwrap()).unwrap();
            std::fs::write(log, "{}").unwrap();
        }
        let question = asked(device.chooses(&own, None, &Said::default()).await);
        assert_eq!(german(&question.title), "Neuen Datensatz beginnen?");
        let start = match leftovers {
            true => "Hier liegen Reste eines Aperio-Datensatzes",
            false => "Bei Local liegt der Datensatz nicht mehr",
        };
        let text = german(&question.text);
        assert!(text.starts_with(start), "{text}");
        assert!(question.choices[0].destructive && !meta.exists());
        if leftovers {
            // Remains are asked about wherever they are.
            let place = new_at(folder.path(), "");
            let again = asked(Device::new().chooses(&place, None, &Said::default()).await);
            assert_eq!(again.title, question.title);
        }
        let begun = done(device.chooses(&own, None, &agreeing(&question)).await);
        assert_eq!(begun.outcome.stands, Stands::Whole);
        assert!(meta.exists() && !begun.joined);
        std::fs::remove_file(&meta).unwrap();
    }
    // It came back while the question stood.
    let question = asked(device.chooses(&own, None, &Said::default()).await);
    std::fs::remove_dir_all(folder.path()).unwrap();
    Device::new().starts_at(folder.path()).await;
    let there = asked(device.chooses(&own, None, &agreeing(&question)).await);
    let title = "Mit diesem Datensatz zusammenführen?";
    assert_eq!(german(&there.title), title);
}

/// A device that syncs encrypted goes on doing so at another place.
#[tokio::test]
async fn an_account_without_a_dataset_gets_an_encrypted_one() {
    let (folder, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let device = Device::new();
    let place = new_at(folder.path(), "");
    let begun = device
        .chooses(&place, Some(PASSPHRASE), &Said::default())
        .await;
    assert_eq!(done(begun).outcome.stands, Stands::Whole);
    device.moves_to(other.path());
    let own = account("local");
    let chosen = done(device.chooses(&own, None, &Said::default()).await);
    let words = german(&chosen.outcome.said);
    assert!(
        words.starts_with("Dieses Gerät synchronisiert verschlüsselt"),
        "{words}"
    );
    assert!(chosen.asks_passphrase && chosen.outcome.stands == Stands::Nothing);
    assert!(!other.path().join("meta.json").exists());

    let question = asked(
        device
            .chooses(&own, Some("another"), &Said::default())
            .await,
    );
    let agreed = agreeing(&question);
    let chosen = done(device.chooses(&own, Some("another"), &agreed).await);
    assert_eq!(chosen.outcome.stands, Stands::Whole);
    let meta = std::fs::read_to_string(other.path().join("meta.json")).unwrap();
    assert!(meta.contains(r#""e2e_enabled": true"#), "{meta}");

    // One that ended the sync has nothing that would stay encrypted.
    let third = tempfile::tempdir().unwrap();
    device.moves_to(third.path());
    let asks = asked(device.syncs().disconnect(&Said::default()));
    done(device.syncs().disconnect(&agreeing(&asks)));
    let chosen = done(device.chooses(&own, None, &Said::default()).await);
    assert_eq!(chosen.outcome.stands, Stands::Whole);
    let meta = std::fs::read_to_string(third.path().join("meta.json")).unwrap();
    assert!(meta.contains(r#""e2e_enabled": false"#), "{meta}");
}

#[tokio::test]
async fn an_encrypted_dataset_asks_for_its_passphrase() {
    let folder = tempfile::tempdir().unwrap();
    let first = Device::new();
    let place = new_at(folder.path(), "Desktop");
    let begun = first
        .chooses(&place, Some(PASSPHRASE), &Said::default())
        .await;
    assert!(done(begun).outcome.stands == Stands::Whole);

    let second = Device::new();
    let without = "Dieser Datensatz ist verschlüsselt. Gib das Passwort ein, um die Daten \
                   dieses Geräts freizuschalten.";
    for (passphrase, words) in [
        (None, without),
        (Some(" "), without),
        (Some("another"), "Falsche Sync-Passphrase."),
    ] {
        let chosen = second.chooses(&place, passphrase, &Said::default()).await;
        let chosen = done(chosen);
        assert_eq!(told(&chosen.outcome), refused(words));
        assert!(chosen.asks_passphrase && !second.is_syncing());
    }
    let step = second
        .chooses(&place, Some(PASSPHRASE), &Said::default())
        .await;
    let question = asked(step);
    // The blanks around it do not count.
    let typed = format!(" {PASSPHRASE} ");
    let step = second
        .chooses(&place, Some(&typed), &agreeing(&question))
        .await;
    assert!(done(step).joined);
}

/// Nothing is asked where the answer would lead nowhere: not for the passphrase either.
#[tokio::test]
async fn a_dataset_of_a_newer_version_is_refused_first() {
    for passphrase in [None, Some(PASSPHRASE)] {
        let folder = tempfile::tempdir().unwrap();
        let first = Device::new();
        let place = new_at(folder.path(), "");
        done(first.chooses(&place, passphrase, &Said::default()).await);
        let meta = folder.path().join("meta.json");
        let text = std::fs::read_to_string(&meta).unwrap();
        let mut newer: serde_json::Value = serde_json::from_str(&text).unwrap();
        newer["min_app_version"] = json!("99.0.0");
        std::fs::write(&meta, newer.to_string()).unwrap();

        let second = Device::new();
        let chosen = done(second.chooses(&place, None, &Said::default()).await);
        let words =
            "Der Sync-Datensatz braucht ein neueres Aperio. Aktualisiere Aperio auf diesem Gerät.";
        assert_eq!(told(&chosen.outcome), refused(words));
        assert!(!chosen.asks_passphrase && !second.is_syncing());
    }
}

#[tokio::test]
async fn a_place_that_cannot_be_is_refused_in_words() {
    let device = Device::new();
    let nowhere = new_at(Path::new(""), "");
    let Step::Refused { why } = device.chooses(&nowhere, None, &Said::default()).await else {
        panic!("a place without its folder was taken");
    };
    assert!(german(&why).contains("Ordner"), "{}", german(&why));
    let gone = device
        .chooses(&account("nope"), None, &Said::default())
        .await;
    assert!(matches!(gone, Step::Refused { .. }));
}

/// Both questions about a server name it with its fingerprint, and are put away before the
/// dataset behind it is looked at.
#[test]
fn a_server_is_shown_with_its_fingerprint() {
    let shown = |status| {
        ask_server(&HostKeyPreview {
            host_port: "nas:22".into(),
            fingerprint: "SHA256:b".into(),
            status,
        })
    };
    let new = shown(HostKeyPreviewStatus::New);
    let stored = "SHA256:a".to_owned();
    let changed = shown(HostKeyPreviewStatus::Changed { stored });
    for (question, title, lines) in [
        (
            &new,
            "Server-Fingerprint verifizieren",
            &["Host: nas:22", "Jetzt vorgelegter Fingerprint: SHA256:b"][..],
        ),
        (
            &changed,
            "Server-Fingerprint hat sich geändert",
            &[
                "Host: nas:22",
                "Zuvor gespeicherter Fingerprint: SHA256:a",
                "Jetzt vorgelegter Fingerprint: SHA256:b",
            ],
        ),
    ] {
        assert_eq!(german(&question.title), title);
        // The first sentence says what this is about, and the last one how to check it.
        let said: Vec<_> = question.text.0.iter().cloned().map(Message::from).collect();
        let said: Vec<_> = said.iter().map(german).collect();
        assert_eq!(said[1..said.len() - 1], *lines);
        assert!(question.then.is_some());
        assert!(question.choices.iter().all(|choice| choice.destructive));
    }
    // Whoever agreed to one key did not agree to another.
    let answers = agreeing(&new).answers;
    assert!(new.is_agreed(&answers) && !changed.is_agreed(&answers));
}

/// A server that was confirmed and does not answer now: nothing to ask, and it says why.
#[tokio::test]
async fn a_server_that_does_not_answer_is_no_question() {
    let device = Device::new();
    let values = json!({
        "host": "127.0.0.1", "port": 1, "user": "alice", "auth_method": "password",
        "password": "hunter2", "path": "/dataset",
    });
    let place = SyncPlace::New {
        adapter_kind: "vault".into(),
        values: FormValues(object(values)),
        device_name: String::new(),
    };
    for trusts in [false, true] {
        if trusts {
            let sync = device.sync();
            sync.trust_host_key("127.0.0.1:1", "SHA256:a").unwrap();
        }
        let chosen = done(device.chooses(&place, None, &Said::default()).await);
        assert_eq!(chosen.outcome.stands, Stands::Nothing);
        assert!(!german(&chosen.outcome.said).is_empty());
        assert!(!chosen.asks_passphrase && !device.is_syncing());
    }
}

#[tokio::test]
async fn the_encryption_is_switched_after_a_question() {
    let folder = tempfile::tempdir().unwrap();
    let device = &Device::new();
    device.starts_at(folder.path()).await;
    let sync = device.syncs();

    let blank = done(sync.encrypt("  ", &Said::default()).await);
    let words = "Bitte zuerst eine Passphrase wählen.";
    assert_eq!(told(&blank), refused(words));
    let encrypts = |said: Said| async move { sync_of(device).encrypt(PASSPHRASE, &said).await };
    let title = "Ende-zu-Ende-Verschlüsselung aktivieren";
    let (words, is_done) = after_asking(title, encrypts).await;
    assert!(
        is_done && words.starts_with("Verschlüsselung aktiviert."),
        "{words}"
    );
    let (words, is_done) = after_asking(title, encrypts).await;
    assert!(
        !is_done && words.starts_with("Ein anderes Gerät"),
        "{words}"
    );

    let changes = |old: &'static str, new: &'static str| async move {
        told(&sync_of(device).change_passphrase(old, new).await)
    };
    let empty = "Bitte beide Passphrase-Felder ausfüllen.";
    assert_eq!(changes("", "new").await, refused(empty));
    assert_eq!(changes(PASSPHRASE, " ").await, refused(empty));
    let same = "Die neue Passphrase muss sich von der aktuellen unterscheiden.";
    assert_eq!(changes("same", " same ").await, refused(same));
    let wrong = "Die aktuelle Passphrase ist nicht korrekt.";
    assert_eq!(changes("another", "new").await, refused(wrong));
    let changed = "Passphrase wurde geändert.";
    assert_eq!(changes(PASSPHRASE, "new").await, whole(changed));

    let blank = done(sync.decrypt("", &Said::default()).await);
    let words = "Bitte zuerst oben die aktuelle Passphrase eingeben.";
    assert_eq!(told(&blank), refused(words));
    let title = "Verschlüsselung deaktivieren";
    let decrypts = |passphrase: &'static str| {
        after_asking(title, move |said: Said| async move {
            sync_of(device).decrypt(passphrase, &said).await
        })
    };
    assert_eq!(decrypts(PASSPHRASE).await, refused(wrong));
    let (words, is_done) = decrypts("new").await;
    assert!(
        is_done && words.starts_with("Verschlüsselung deaktiviert."),
        "{words}"
    );
}

fn sync_of(device: &Device) -> SyncActions<'_> {
    device.syncs()
}

#[tokio::test]
async fn an_encryption_of_another_device_is_gone_along_with() {
    let folder = tempfile::tempdir().unwrap();
    let (first, second) = (&Device::new(), &Device::new());
    first.starts_at(folder.path()).await;
    second.starts_at(folder.path()).await;
    first.sync().enable_encryption(PASSPHRASE).await.unwrap();
    let goes =
        |passphrase: &'static str| async move { told(&sync_of(second).go_along(passphrase).await) };
    let blank = "Bitte zuerst ein Passwort eingeben.";
    assert_eq!(goes(" ").await, refused(blank));
    assert_eq!(goes("another").await, refused("Falsche Sync-Passphrase."));
    let words = "Verschlüsselung entsperrt. Synchronisation wird fortgesetzt.";
    assert_eq!(goes(PASSPHRASE).await, whole(words));
}

/// Whoever chooses the account again whose dataset was opened up elsewhere is asked as well.
#[tokio::test]
async fn a_dataset_that_was_opened_up_is_asked_about_when_it_is_chosen() {
    let folder = tempfile::tempdir().unwrap();
    let (first, second) = (&Device::new(), &Device::new());
    first.starts_at(folder.path()).await;
    second.starts_at(folder.path()).await;
    first.sync().enable_encryption(PASSPHRASE).await.unwrap();
    second.sync().adopt_encryption(PASSPHRASE).await.unwrap();
    first.sync().disable_encryption(PASSPHRASE).await.unwrap();

    let place = account("local");
    let question = asked(second.chooses(&place, None, &Said::default()).await);
    let title = "Die Verschlüsselung wurde auf einem anderen Gerät ausgeschaltet";
    assert_eq!(german(&question.title), title);
    assert!(e2e_enabled(second.sync().db));
    let chosen = done(second.chooses(&place, None, &agreeing(&question)).await);
    assert_eq!(
        (chosen.outcome.stands, chosen.joined),
        (Stands::Whole, false)
    );
    assert!(!e2e_enabled(second.sync().db));
    // Nothing is left to ask.
    let chosen = done(second.chooses(&place, None, &Said::default()).await);
    assert_eq!(chosen.outcome.stands, Stands::Whole);
}

/// Whoever agreed to a readable dataset agreed to none that was begun there meanwhile.
#[tokio::test]
async fn a_yes_to_reading_is_none_to_another_dataset() {
    let folder = tempfile::tempdir().unwrap();
    let (first, second) = (&Device::new(), &Device::new());
    first.starts_at(folder.path()).await;
    first.sync().enable_encryption(PASSPHRASE).await.unwrap();
    let values = object(json!({ "remote_root": folder.path().to_string_lossy() }));
    let at = SyncPlace::New {
        adapter_kind: "local".into(),
        values: FormValues(values),
        device_name: "Laptop".into(),
    };
    let asks = asked(
        second
            .chooses(&at, Some(PASSPHRASE), &Said::default())
            .await,
    );
    done(
        second
            .chooses(&at, Some(PASSPHRASE), &agreeing(&asks))
            .await,
    );
    first.sync().disable_encryption(PASSPHRASE).await.unwrap();
    let place = account("local");
    let readable = asked(second.chooses(&place, None, &Said::default()).await);

    for entry in std::fs::read_dir(folder.path()).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => std::fs::remove_dir_all(path).unwrap(),
            false => std::fs::remove_file(path).unwrap(),
        }
    }
    Device::new().starts_at(folder.path()).await;
    let other = asked(second.chooses(&place, None, &agreeing(&readable)).await);
    assert_ne!(german(&other.title), german(&readable.title));
    assert!(e2e_enabled(second.sync().db));
    let chosen = done(second.chooses(&place, None, &agreeing(&other)).await);
    assert!(chosen.joined && !e2e_enabled(second.sync().db));
}

#[tokio::test]
async fn the_dataset_and_its_devices_are_looked_after() {
    let folder = tempfile::tempdir().unwrap();
    let (first, second) = (&Device::new(), &Device::new());
    let nothing = "Dieses Gerät synchronisiert über kein Konto.";
    assert_eq!(told(&first.syncs().compact().await), refused(nothing));
    first.starts_at(folder.path()).await;
    second.starts_at(folder.path()).await;
    let (words, is_done) = told(&first.syncs().compact().await);
    assert!(is_done && words.starts_with("Snapshot erstellt"), "{words}");
    let (words, is_done) = told(&second.syncs().resume().await);
    assert!(
        is_done && words.starts_with("Der aktuelle Stand ist da"),
        "{words}"
    );

    let there = first.sync().devices().await.unwrap();
    let other = there.iter().find(|it| !it.is_this_device).unwrap();
    let named = &SyncDeviceNamed {
        id: other.id.clone(),
        name: "Laptop".into(),
    };
    let forgets = |said: Said| async move { sync_of(first).forget_device(named, &said).await };
    assert_eq!(
        after_asking("Gerät entfernen", forgets).await,
        whole("Laptop aus der Geräteliste entfernt.")
    );
    assert_eq!(first.sync().devices().await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_device_is_named_and_unnamed() {
    let device = Device::new();
    let name = || local_device_name(&device.syncs().prefs());
    let named = told(&device.syncs().name_device(" Laptop "));
    assert_eq!(named, whole("Gerätename gespeichert: Laptop."));
    assert_eq!(name().as_deref(), Some("Laptop"));
    let words = "Gerätename entfernt. Dieses Gerät erscheint wieder mit seiner Kennung.";
    assert_eq!(told(&device.syncs().name_device(" ")), whole(words));
    assert_eq!(name(), None);
}

/// The question says whether the account goes with it: the built-in store stays, one that is
/// there for the sync alone goes.
#[tokio::test]
async fn the_sync_ends_after_a_question() {
    let folder = tempfile::tempdir().unwrap();
    let device = &Device::new();
    device.starts_at(folder.path()).await;
    let ends = |said: Said| async move { sync_of(device).disconnect(&said) };
    let question = asked(ends(Said::default()).await);
    let text = german(&question.text);
    assert!(text.contains("Das Konto selbst bleibt erhalten"), "{text}");
    let gone = whole("Sync-Ziel getrennt.");
    assert_eq!(after_asking("Trennen", ends).await, gone);
    assert!(!device.is_syncing());

    let sftp = device.server();
    crate::sync_target::select_account(&device.syncs().prefs(), Some(&sftp.id)).unwrap();
    let question = asked(ends(Said::default()).await);
    let text = german(&question.text);
    assert!(text.contains("wird mit seinen Zugangsdaten"), "{text}");
    assert_eq!(after_asking("Trennen", ends).await, gone);
    assert_eq!(device.added(), 0);
}

#[tokio::test]
async fn a_server_is_forgotten_after_a_question() {
    let device = &Device::new();
    let sftp = &device.server();
    let forgets = |said: Said| async move { sync_of(device).forget_server(&sftp.id, &said) };
    let words = whole("Gespeicherter Fingerprint verworfen.");
    // Nothing was confirmed, so there is nothing to ask about.
    assert_eq!(told(&done(forgets(Said::default()).await)), words);
    device.sync().trust_host_key("nas:22", "SHA256:a").unwrap();
    let question = asked(forgets(Said::default()).await);
    assert!(german(&question.text).contains("nas:22"));
    assert_eq!(after_asking("Pin verwerfen", forgets).await, words);
    let pin = device.sync().host_key_pin_of(&sftp.id).unwrap().unwrap();
    assert_eq!(pin.fingerprint, None);
}

#[tokio::test]
async fn the_log_is_emptied_after_a_question() {
    let folder = tempfile::tempdir().unwrap();
    let device = &Device::new();
    device.starts_at(folder.path()).await;
    device.syncs().compact().await;
    assert_eq!(device.syncs().log().unwrap().len(), 1);
    let clears = |said: Said| async move { sync_of(device).clear_log(&said) };
    let words = whole("Sync-Protokoll geleert.");
    assert_eq!(after_asking("Verlauf leeren", clears).await, words);
    assert!(device.syncs().log().unwrap().is_empty());
}
