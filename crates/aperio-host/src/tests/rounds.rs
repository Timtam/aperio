//! What the host tells and does by itself: the rounds of the sync, and what
//! they bring.

use host_core::conflicts::{ConflictKind, ConflictsRepo, NewConflict};

use super::sync::Device;
use super::*;

#[test]
fn a_round_tells_how_it_went() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::into_folder(&folder);
    device.told("");
    device.round().unwrap();
    let events = device.told("sync_status");
    let [begun, ended] = events.as_slice() else {
        panic!("told {events:?}");
    };
    assert_eq!(begun["tone"], "uploading");
    assert!(begun["report"].is_null(), "{begun}");
    assert_eq!(ended["tone"], "synced");
    assert_eq!(ended["report"]["conflicts"], 0, "{ended}");

    // What says who syncs here cannot be read any more.
    std::fs::write(folder.path().join("meta.json"), "no JSON").unwrap();
    device.told("");
    let refused = device.round().unwrap_err();
    let events = device.told("sync_status");
    let failed = events.last().unwrap();
    assert!(failed["report"].is_null(), "{failed}");
    assert_eq!(failed["last_error_code"], refused.code, "{failed}");
    assert_eq!(failed["tone"], "error");
    let why = json!([{ "words": refused.message }]);
    assert_eq!(failed["failure"], why, "{failed}");
    device.round().unwrap_err();
    assert_eq!(device.told("sync_log").len(), 1);
}

/// Said is what somebody asked for, and what is another now; a round of its own that goes
/// like the last one says nothing.
#[test]
fn a_round_is_said_where_that_is_news() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::into_folder(&folder);
    let in_front = |yes: bool| {
        device.ask("app_in_front", json!({ "yes": yes })).unwrap();
    };
    in_front(true);
    let said = |trigger: &str| -> Vec<String> {
        device.told("");
        let _ = device.ask("sync_now", json!({ "trigger": trigger }));
        let told = device.told("sync_status").into_iter();
        let said = told.flat_map(|news| news["said"].as_array().unwrap().clone());
        said.map(|sentence| sentence["key"].as_str().unwrap().replace("syncStatus.", ""))
            .collect()
    };
    let nothing = [] as [&str; 0];
    assert_eq!(said("app_start"), ["announceSynced"]);
    assert_eq!(said("periodic"), nothing);
    assert_eq!(said("manual"), ["announceUploading", "announceSynced"]);

    let meta = folder.path().join("meta.json");
    let whole = std::fs::read(&meta).unwrap();
    std::fs::write(&meta, "no JSON").unwrap();
    assert_eq!(said("periodic"), ["announceFailure"]);
    assert_eq!(said("periodic"), nothing);
    assert_eq!(said("manual"), ["announceUploading", "announceFailure"]);
    std::fs::write(&meta, &whole).unwrap();
    assert_eq!(said("periodic"), ["announceSynced"]);

    // What is met while nobody looks is said once somebody does, but not by a round that
    // still ran as the app was left.
    let ends_in_the_next_stay = |is_asked_for: bool| {
        let stay_before = device.front.watch();
        in_front(false);
        std::fs::write(&meta, "no JSON").unwrap();
        assert_eq!(said("periodic"), nothing);
        in_front(true);
        device.told("");
        device.tell_end(&stay_before, is_asked_for, None);
        let told = device.told("sync_status");
        assert_eq!(told[0]["tone"], "error");
        told[0]["said"] != json!([])
    };
    assert!(!ends_in_the_next_stay(false));
    assert_eq!(said("periodic"), ["announceFailure"]);

    // One that was asked for is said all the same, and then is no news to the next.
    std::fs::write(&meta, &whole).unwrap();
    assert_eq!(said("periodic"), ["announceSynced"]);
    assert!(ends_in_the_next_stay(true));
    assert_eq!(said("periodic"), nothing);
}

/// That not everything went up is a state of its own: it hides no failure that comes after
/// it, and none hides it.
#[test]
fn falling_short_and_failing_are_news_to_each_other() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::into_folder(&folder);
    device.ask("app_in_front", json!({ "yes": true })).unwrap();
    let said = || -> Vec<String> {
        device.told("");
        let _ = device.ask("sync_now", json!({ "trigger": "periodic" }));
        let told = device.told("sync_status").into_iter();
        let said = told.flat_map(|news| news["said"].as_array().unwrap().clone());
        said.map(|sentence| sentence["key"].as_str().unwrap().to_owned())
            .collect()
    };
    let (synced, failed) = ("syncStatus.announceSynced", "syncStatus.announceFailure");
    assert_eq!(said(), [synced]);

    let pending = device.dir.path().join("sync").join("log").join("pending");
    std::fs::create_dir_all(&pending).unwrap();
    let name = sync_core::LogFileName::new(chrono::Utc::now(), sync_core::DeviceId::new());
    let of_a_newer = pending.join(name.to_filename());
    std::fs::write(&of_a_newer, "{\"of\":\"a newer version\"}\n").unwrap();
    let short = said();
    assert!(
        short.len() == 1 && ![synced, failed].contains(&short[0].as_str()),
        "{short:?}"
    );
    assert!(said().is_empty());

    let meta = folder.path().join("meta.json");
    let whole = std::fs::read(&meta).unwrap();
    std::fs::write(&meta, "no JSON").unwrap();
    assert_eq!(said(), [failed]);
    assert!(said().is_empty());
    std::fs::write(&meta, &whole).unwrap();
    assert_eq!(said(), short);

    std::fs::remove_file(&of_a_newer).unwrap();
    assert_eq!(said(), [synced]);

    // A conflict that waits is said once, whatever goes up beside it.
    let conflict = NewConflict {
        row_kind: ConflictKind::Task,
        row_id: "task-1".into(),
        field: "title".into(),
        local_value: Some(r#""Local""#.into()),
        remote_value: Some(r#""Remote""#.into()),
        remote_device_id: "device-2".into(),
        remote_timestamp: chrono::Utc::now(),
        remote_moved: None,
    };
    let conflicts = device.db.shared();
    ConflictsRepo::new(&conflicts).record(conflict).unwrap();
    assert_eq!(said(), ["syncStatus.announceConflict"]);
    std::fs::write(&of_a_newer, "{\"of\":\"a newer version\"}\n").unwrap();
    assert!(said().is_empty());
    std::fs::remove_file(&of_a_newer).unwrap();
    assert!(said().is_empty());
}

/// Another device's settings and days are told, and so is what the interval
/// paces; its own are not.
#[test]
fn what_a_round_brings_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    b.round().unwrap();
    a.round().unwrap();
    let set = |key: &str, value: &str| {
        a.ask("set_user_pref", json!({ "key": key, "value": value }))
            .unwrap();
    };
    set("view.showCancelledEvents", "false");
    a.told("");
    a.send();
    assert_eq!(a.told("settings"), [] as [Value; 0]);
    b.told("");
    b.noticed();
    b.round().unwrap();
    assert_eq!(b.told("settings"), [json!(["view.showCancelledEvents"])]);
    assert_eq!(b.noticed(), ["reminders"]);

    set("sync.intervalMinutes", "25");
    a.send();
    b.round().unwrap();
    assert_eq!(b.noticed(), ["reminders", "changed"]);
    b.told("");
    b.round().unwrap();
    assert_eq!(b.told("settings"), [] as [Value; 0]);
    assert!(b.noticed().is_empty());

    let marker = json!({ "name": "Office", "symbol": "o", "color_label": null });
    a.ask("create_day_marker", marker).unwrap();
    a.told("");
    a.send();
    assert_eq!(a.told("day_markers"), [] as [Value; 0]);
    b.round().unwrap();
    assert_eq!(b.told("day_markers").len(), 1);
}

/// What another device made may ring before what is planned here.
#[test]
fn what_a_round_brings_wakes_the_reminders() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    b.round().unwrap();
    b.noticed();
    b.round().unwrap();
    assert!(b.noticed().is_empty(), "nothing came");
    a.make_event("Across devices");
    a.send();
    b.round().unwrap();
    assert_eq!(b.noticed(), ["changed"]);
}

/// Set here, the interval counts at once; another setting paces nothing.
#[test]
fn the_interval_set_here_is_measured_anew() {
    let (_dir, host) = open_host();
    let set = |key: &str, value: Value| {
        host.ask("set_user_pref", json!({ "key": key, "value": value }))
            .unwrap();
        host.noticed()
    };
    assert_eq!(set("sync.intervalMinutes", json!("25")), ["changed"]);
    assert!(set("view.showCancelledEvents", json!("false")).is_empty());
}

/// Why its rounds ran, the first of them first.
fn triggers(device: &Device) -> Vec<String> {
    let rows = device.log().into_iter().rev();
    rows.map(|row| row.trigger).collect()
}

/// A phone's app comes and goes: each stay begins with a round, and what is changed is
/// sent as it ends, or meanwhile where the system let it be changed.
#[test]
fn a_phone_syncs_while_somebody_has_it_in_front() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    // The place was chosen before: it asks for a round of its own.
    a.round().unwrap();
    agreeing(&a, "clear_sync_log", json!({}));
    a.host.host.run_by_itself(false);
    let after = |wanted: &[&str]| {
        within(Duration::from_secs(30), || {
            triggers(&a).len() >= wanted.len()
        });
        assert_eq!(triggers(&a), wanted);
    };
    let in_front = |yes: bool| a.ask("app_in_front", json!({ "yes": yes })).unwrap();
    let sent = |list: &str| {
        b.round().unwrap();
        let lists = b.ask("list_task_lists", json!({})).unwrap();
        lists.as_array().unwrap().iter().any(|l| l["id"] == list)
    };
    // Nobody looks: nothing is fetched, and nothing new is there to send.
    std::thread::sleep(Duration::from_secs(4));
    after(&[]);
    in_front(true);
    after(&["app_start"]);
    let first = a.make_list();
    after(&["app_start", "kick"]);
    assert!(sent(&first));

    // Left right after a change, before that has a round of its own.
    let second = a.make_list();
    in_front(false);
    a.ask("send_before_leaving", json!({})).unwrap();
    after(&["app_start", "kick", "app_exit"]);
    assert!(sent(&second));
    // Left again without one.
    a.ask("send_before_leaving", json!({})).unwrap();
    after(&["app_start", "kick", "app_exit"]);

    let third = a.make_list();
    after(&["app_start", "kick", "app_exit", "kick"]);
    assert!(sent(&third));
    in_front(true);
    after(&["app_start", "kick", "app_exit", "kick", "periodic"]);
}

/// On a desktop: a round after the start, and one after each change, which has the other
/// device's changes too.
#[test]
fn the_host_syncs_by_itself_once_it_is_told_to() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    let rounds = |n: usize| within(Duration::from_secs(30), || triggers(&a).len() == n);
    a.host.host.run_by_itself(true);
    // One after the start, and one for the place that was chosen before it.
    assert!(rounds(2), "{:?}", triggers(&a));
    assert_eq!(triggers(&a), ["app_start", "kick"]);
    let list = a.make_list();
    assert!(rounds(3), "no round after the change");
    assert_eq!(triggers(&a)[2], "kick");
    b.round().unwrap();
    let lists = b.ask("list_task_lists", json!({})).unwrap();
    assert_eq!(row(&lists, &list)["name"], "Shared");
    assert_eq!(triggers(&b), ["manual"], "nobody told it to");
}

/// An account that is added or signed in to again is read at once: what could
/// not be read of it before would stay said until the next pass. One that only
/// stores the sync holds nothing to read.
#[test]
fn an_account_that_changed_is_read_at_once() {
    let (_dir, host) = open_host();
    let read = || {
        within(Duration::from_secs(30), || {
            let passes = host.told("cache_refresh");
            passes.iter().any(|pass| pass["refreshing"] == false)
        })
    };
    let id = with_tasks(&host, "Tasks");
    assert!(read(), "added, and not read");
    assert_eq!(failing(&host), std::slice::from_ref(&id));
    let secret = json!({ "account_id": id, "secret": "tok_456" });
    host.ask("set_account_secret", secret).unwrap();
    assert!(read(), "a new token, and not read");
    moved(&host, &id, "https://board.example.invalid/");
    assert!(read(), "saved, and not read");

    let nas = "https://nas.example.invalid/";
    let storage = json!({ "url": nas, "user": "u", "password": "pw" });
    added(&host, "storage", "Storage", storage);
    let passes = || !host.told("cache_refresh").is_empty();
    assert!(!within(Duration::from_millis(300), passes));
}

/// Saves the form of the task account `id` with this server.
fn moved(host: &Opened, id: &str, server: &str) {
    let form = json!({ "opens": "account", "account_id": id });
    let save = json!({ "form": form, "name": "Tasks", "values": { "server_url": server } });
    let saved = host.ask("save_account", json!({ "save": save })).unwrap();
    assert_eq!(saved["stands"], "whole", "{saved}");
}

/// The reminders of an account that goes, or moves to another server, do not
/// wait for the next read.
#[test]
fn the_reminders_hear_of_an_account_that_goes_or_moves() {
    let (_dir, host) = open_host();
    let id = with_tasks(&host, "Tasks");
    assert!(host.noticed().is_empty(), "nothing of it rang before");
    moved(&host, &id, "https://other.example.invalid/");
    assert_eq!(host.noticed(), ["accounts"]);
    super::accounts::remove(&host, &id);
    assert_eq!(host.noticed(), ["accounts"]);
}
