//! What the host tells and does by itself: the rounds of the sync, and what
//! they bring.

use std::time::{Duration, Instant};

use super::sync::Device;
use super::*;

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

#[test]
fn a_round_tells_how_it_went() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::into_folder(&folder);
    device.told("");
    device.round().unwrap();
    let events = device.told("sync_status");
    let [ended] = events.as_slice() else {
        panic!("told {events:?}");
    };
    assert_eq!(ended["configured"], true);
    assert_eq!(ended["report"]["conflicts"], 0, "{ended}");
    assert!(ended["error"].is_null());

    // Where the folder was, there is a file now.
    let path = folder.path().join("gone");
    std::fs::write(&path, "").unwrap();
    sync_into_folder(&device, &path);
    device.told("");
    let refused = device.round().unwrap_err();
    let events = device.told("sync_status");
    let failed = events.last().unwrap();
    assert!(failed["report"].is_null(), "{failed}");
    assert_eq!(failed["last_error_code"], refused.code, "{failed}");
    assert!(failed["error"].is_string());
    device.round().unwrap_err();
    assert_eq!(device.told("sync_log").len(), 1);
}

/// Another device's settings and days are told, and so is what the interval
/// paces; its own are not.
#[test]
fn what_a_round_brings_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    b.round().unwrap();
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
    host.ask("delete_user_pref", json!({ "key": "sync.intervalMinutes" }))
        .unwrap();
    assert_eq!(host.noticed(), ["changed"]);
}

/// Where the frontend leaves it to the host: a round after the start, and one
/// after each change, which has the other device's changes too.
#[test]
fn the_host_syncs_by_itself_once_it_is_told_to() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b] = [(); 2].map(|()| Device::into_folder(&folder));
    let triggers = |device: &Device| -> Vec<String> {
        let log = device.log();
        let rows = log.as_array().unwrap().iter().rev();
        rows.map(|row| row["trigger"].as_str().unwrap().to_string())
            .collect()
    };
    a.host.start_rounds();
    assert!(
        within(Duration::from_secs(30), || !triggers(&a).is_empty()),
        "no round after the start"
    );
    assert_eq!(triggers(&a), ["app_start"]);
    let list = a.make_list();
    assert!(
        within(Duration::from_secs(30), || triggers(&a).len() > 1),
        "no round after the change"
    );
    assert_eq!(triggers(&a)[1], "kick");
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
    let (dir, host) = open_host();
    let read = |id: &str| {
        within(Duration::from_secs(30), || {
            let errors = host.ask("get_refresh_errors", json!({})).unwrap();
            let status = host.ask("get_cache_refresh_status", json!({})).unwrap();
            errors.to_string().contains(id) && status["refreshing"] == false
        })
    };
    let id = with_tasks(&host, "Tasks");
    assert!(read(&id), "added, and not read");
    let secret = json!({ "account_id": id, "secret": "tok_456" });
    for (call, arguments) in [
        ("set_account_secret", secret),
        (
            "update_account",
            json!({ "account_id": id, "display_name": "Renamed", "values": {
                "server_url": "https://vikunja.example.invalid/"
            } }),
        ),
    ] {
        host.told("");
        host.ask(call, arguments).unwrap();
        let passes = || !host.told("cache_refresh").is_empty();
        assert!(within(Duration::from_secs(30), passes), "{call}");
        assert!(read(&id), "{call}");
    }

    host.told("");
    let storage = json!({
        "adapter_kind": "local", "display_name": "Folder",
        "values": { "remote_root": dir.path() }
    });
    // There is one such account at most, and it is there.
    host.ask("connect_account", json!({ "request": storage }))
        .unwrap_err();
    assert!(host.told("cache_refresh").is_empty());
}

/// The reminders of an account that goes, or moves to another server, do not
/// wait for the next read.
#[test]
fn the_reminders_hear_of_an_account_that_goes_or_moves() {
    let (_dir, host) = open_host();
    let id = with_tasks(&host, "Tasks");
    assert!(host.noticed().is_empty(), "nothing of it rang before");
    let moved = json!({ "account_id": id, "display_name": "Tasks", "values": {
        "server_url": "https://other.example.invalid/"
    } });
    host.ask("update_account", moved).unwrap();
    assert_eq!(host.noticed(), ["accounts"]);
    host.ask("delete_account", json!({ "id": id })).unwrap();
    assert_eq!(host.noticed(), ["accounts"]);
}
