//! What the page of the sync says, with the devices of the actions' tests.

use std::time::Duration;

use sync_core::SyncError;
use sync_engine::{SyncRoundReport, SyncStatus};

use super::super::tests::german;
use super::*;
use crate::account_host::tests::Device;
use crate::sync_standing::tests as standing;

fn page(device: &Device, status: SyncStatus) -> SyncPage {
    let standing = SyncStanding::new(status, 0, None);
    let page = device.syncs().page(&device.with_accounts(), &standing);
    page.unwrap()
}

fn row<'p>(page: &'p SyncPage, name: &str) -> &'p SyncPlaceRow {
    let mut rows = page.groups.iter().flat_map(|group| &group.places);
    rows.find(|row| row.name == name).unwrap()
}

fn status(configured: bool, last_error_code: Option<&str>) -> SyncStatus {
    SyncStatus {
        configured,
        last_error_code: last_error_code.map(str::to_owned),
        ..standing::status()
    }
}

/// Only what can hold a dataset stands there, by the name its adapter gives it, and any of
/// it can be chosen where nothing is.
#[tokio::test]
async fn a_device_that_does_not_sync_can_choose_any_account() {
    let device = Device::new();
    device.server();
    device
        .adds("server", crate::account_host::tests::typed())
        .unwrap();
    let page = page(&device, status(false, None));
    assert_eq!(german(&page.state), "Noch kein Sync-Adapter eingerichtet.");
    let nothing = "Dieses Gerät synchronisiert über kein Konto.";
    assert_eq!(
        (german(&page.status), &page.through),
        (nothing.into(), &None)
    );
    let kinds: Vec<_> = page.groups.iter().map(|it| &*it.adapter_kind).collect();
    assert_eq!(kinds, ["local", "vault"]);
    assert!(page.groups.iter().all(|group| !group.name.is_empty()));

    let work = row(&page, "Work");
    assert_eq!((&page.current, &work.fingerprint), (&None, &None));
    assert_eq!(german(&work.summary), "hält den Sync-Datensatz nicht");
    let note = "Work hält den Sync-Datensatz dieses Geräts nicht.";
    assert_eq!(german(&work.note), note);
    let choose = work.choose.as_ref().unwrap();
    assert_eq!(german(&choose.label), "Über Work synchronisieren");
    assert_eq!(german(&choose.busy_label), "Work wird geprüft …");
}

/// Whose changes are missing here is said, each device by its name.
#[tokio::test]
async fn a_device_whose_files_do_not_read_is_named() {
    let device = Device::new();
    device.server();
    let unread = |configured| {
        let page = page(&device, status(configured, None));
        page.unread.as_ref().map(german)
    };
    assert_eq!(unread(true), None);
    let own = device.sync().event_log.device_id().as_str().to_owned();
    let files = [
        ("2026-06-08T09-14-22Z", "laptop"),
        ("2026-06-09T09-14-22Z", "laptop"),
        ("2026-06-08T09-14-22Z", "0123456789"),
        ("2026-06-08T09-14-22Z", &*own),
    ];
    let files = files.map(|(at, by)| (format!("{at}_{by}.jsonl"), 3));
    let record = UnreadableLogs {
        files: files.into(),
        ..UnreadableLogs::default()
    };
    let record = serde_json::to_string(&record).unwrap();
    let syncs = device.syncs();
    let named = syncs.prefs().set(SYNC_UNREADABLE_LOGS_PREF_KEY, &record);
    named.unwrap();
    let names = DeviceNamesRepo::new(device.sync().db);
    names.upsert("laptop", Some("Laptop ")).unwrap();
    let said = unread(true).unwrap();
    let one = "Von „Unbenannt (01234567…)“ lässt sich eine Datei im Sync-Ordner nicht lesen.";
    assert!(said.starts_with(one), "{said}");
    let two = "Von „Laptop“ lassen sich 2 Dateien im Sync-Ordner nicht lesen.";
    assert!(said.contains(two), "{said}");
    assert!(!said.contains(&own), "{said}");
    assert_eq!(unread(false), None);
}

/// The chosen one can be tried again where nothing syncs through it, also for another host
/// key than the one confirmed, and where the dataset is gone.
#[tokio::test]
async fn the_chosen_account_says_whether_it_works() {
    let device = Device::new();
    let vault = device.server();
    let sync = device.sync();
    sync.trust_host_key("nas:22", "SHA256:a").unwrap();
    crate::sync_target::select_account(&device.syncs().prefs(), Some(&vault.id)).unwrap();

    let works = page(&device, status(true, None));
    let words = "Dieses Gerät synchronisiert über das Konto Work.";
    assert_eq!(german(&works.status), words);
    let through = works.through.as_ref().map(german);
    assert_eq!(through.as_deref(), Some("Verbunden über Work"));
    let work = row(&works, "Work");
    assert_eq!(works.current.as_ref(), Some(&work.account_id));
    assert!(work.choose.is_none());
    assert_eq!(german(&work.summary), "hält den Sync-Datensatz");
    let pin = work.fingerprint.as_ref().map(german);
    let words = "Gespeicherter Fingerprint: SHA256:a";
    assert_eq!(pin.as_deref(), Some(words));

    for (status, runs) in [
        (status(false, None), false),
        (status(true, Some("host_key_changed")), true),
        (status(true, Some("not_found")), true),
    ] {
        let broken = page(&device, status);
        let words = german(&broken.status);
        assert!(words.contains("nicht gestartet"), "{words}");
        let through = german(broken.through.as_ref().unwrap());
        assert_eq!(through.starts_with("Verbunden"), runs, "{through}");
        let choose = row(&broken, "Work").choose.as_ref().unwrap();
        assert_eq!(german(&choose.label), "Work erneut versuchen");
    }
}

/// The devices by name, or by the start of their id; the own one by what it is called here,
/// which the dataset learns with the next round.
#[tokio::test]
async fn the_devices_are_listed_in_words() {
    let device = Device::new();
    let none = device.syncs().devices().await;
    assert!(!none.failed && none.devices.is_empty());
    let words = "Dieses Gerät synchronisiert über kein Ziel, es gibt also keine Geräteliste.";
    assert_eq!(german(&none.status), words);

    let folder = tempfile::tempdir().unwrap();
    device.starts_at(folder.path()).await;
    let other = Device::new();
    other.starts_at(folder.path()).await;
    device.syncs().name_device("Desktop");
    let there = device.syncs().devices().await;
    let words = "Ein weiteres Gerät ist registriert.";
    assert_eq!(german(&there.status), words);
    let own = there.devices.iter().find(|it| it.is_this_device).unwrap();
    assert_eq!(german(&own.name), "Desktop");
    assert!(german(&own.facts).starts_with("Dieses Gerät. Version des Kerns: "));
    let other = there.devices.iter().find(|it| !it.is_this_device).unwrap();
    let short = &other.id[..8];
    assert_eq!(german(&other.name), format!("Unbenannt ({short}…)"));
    assert_eq!(german(&other.known_as), format!("Kennung: {}", other.id));
    assert!(german(&other.facts).starts_with("Zuletzt gesehen: "));

    // A folder that cannot be read is a failure, and says so.
    drop(there);
    std::fs::write(folder.path().join("meta.json"), "nonsense").unwrap();
    let failed = device.syncs().devices().await;
    let words = german(&failed.status);
    assert!(
        failed.failed && words.starts_with("Die Geräteliste konnte"),
        "{words}"
    );
}

/// "Unknown" for a dataset that never noted it: when its content is from says nothing of it.
#[tokio::test]
async fn a_device_is_only_said_to_be_seen_where_that_is_known() {
    let device = Device::new();
    let summary = |last_seen: Option<&str>, stale| DeviceSummary {
        id: "0123456789abcdef".into(),
        name: Some(" Laptop ".into()),
        last_seen_log: "2026-12-01T08:00:00Z".into(),
        last_seen: last_seen.map(str::to_owned),
        app_version: "0.3.0".into(),
        stale,
        is_this_device: false,
    };
    let facts = |of: DeviceSummary| german(&device.syncs().device(&of).facts);
    let unknown = facts(summary(None, false));
    assert!(
        unknown.starts_with("Zuletzt gesehen: unbekannt"),
        "{unknown}"
    );
    assert!(unknown.ends_with("Version des Kerns: 0.3.0"), "{unknown}");
    let seen = facts(summary(Some("2026-12-24T09:30:00Z"), true));
    assert!(seen.contains("24. Dezember 2026"), "{seen}");
    assert!(
        seen.contains("Version des Kerns: 0.3.0. Dieses Gerät liegt hinter"),
        "{seen}"
    );
    let row = device.syncs().device(&summary(None, false));
    assert_eq!(german(&row.name), "Laptop");
}

/// The rounds, a compaction, and a failure, each with why it began.
#[tokio::test]
async fn the_log_says_what_each_round_did() {
    let device = Device::new();
    let sync = device.sync();
    let log = SyncLogRepo::new(sync.db);
    let report = SyncRoundReport {
        pushed_logs: 1,
        fetched_logs: 2,
        applied: 3,
        ..SyncRoundReport::default()
    };
    let took = Duration::from_millis(40);
    log.round(SyncTrigger::Background, &Ok(report), took);
    let failed = Err(SyncError::network("no route"));
    log.round(SyncTrigger::Kick, &failed, took);
    let compacted = sync_engine::CompactionReport {
        deleted_logs: 7,
        ..Default::default()
    };
    log.compaction(&Ok(compacted), took);
    let partly = SyncRoundReport {
        fetched_logs: 2,
        applied: 3,
        not_sent: Some(sync_engine::Shortfall {
            code: "io",
            message: "disk full".into(),
        }),
        ..SyncRoundReport::default()
    };
    log.round(SyncTrigger::Manual, &Ok(partly), took);

    let lines = device.syncs().log().unwrap();
    let words = |line: &SyncLogLine| (german(&line.trigger), german(&line.summary));
    let of = |trigger: &str, summary: &str| (trigger.to_owned(), summary.to_owned());
    let counts = "0 gesendet · 2 empfangen · 3 angewendet · Fehler: disk full";
    assert_eq!(words(&lines[0]).1, counts);
    assert!(!lines[0].success);
    let lines = &lines[1..];
    assert_eq!(
        words(&lines[0]),
        of("Kompaktierung", "7 alte Log-Dateien entfernt")
    );
    let (trigger, why) = words(&lines[1]);
    assert!(!lines[1].success && trigger == "Nach Änderung");
    assert!(
        why.starts_with("Fehlgeschlagen: ") && why.contains("no route"),
        "{why}"
    );
    let counts = "1 gesendet · 2 empfangen · 3 angewendet";
    assert_eq!(words(&lines[2]), of("Hintergrund", counts));
    assert_eq!(lines[2].took.as_ref().map(german).as_deref(), Some("40 ms"));
    assert_eq!(german(&trigger_words("brand_new").into()), "brand_new");
}
