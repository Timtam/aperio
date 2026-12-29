use super::*;

/// What a device hides is its own: another shows it, and what rings there does not change.
#[test]
fn what_is_hidden_stays_on_this_device() {
    let (dir, host) = open_host();
    let nothing = json!({ "calendars": {}, "tasks": {}, "contacts": {} });
    let kept = || host.ask("visibility", json!({})).unwrap();
    assert_eq!(kept(), nothing);

    let answer = hide(&host, "calendars", "work");
    assert_eq!(answer["calendars"], json!({ "work": false }));
    assert_eq!(kept(), answer);
    assert_eq!(
        host.noticed(),
        ["changed"],
        "the reminders are planned anew"
    );
    hide(&host, "calendars", "work");
    assert!(host.noticed().is_empty(), "it was hidden already");
    hide(&host, "tasks", "chores");
    assert!(
        host.noticed().is_empty(),
        "a task rings from a hidden list too"
    );

    drop(host);
    let host = open_named(&dir, "aperio");
    let kept = host.ask("visibility", json!({})).unwrap();
    let expected = json!({
        "calendars": { "work": false }, "tasks": { "chores": false }, "contacts": {},
    });
    assert_eq!(kept, expected);
    assert_eq!(settings::gone_out(&dir, &host, "visibility"), 0);
}

/// Where something new was put last is kept on this device only.
#[test]
fn what_was_used_last_is_kept_for_each_kind() {
    let (dir, host) = open_host();
    assert_eq!(host.ask("last_used", json!({})).unwrap(), json!({}));
    let used = |kind: &str, id: &str| host.ask("used", json!({ "kind": kind, "id": id })).unwrap();
    used("calendars", "work");
    used("tasks", "chores");
    let expected = json!({ "calendars": "home", "tasks": "chores" });
    assert_eq!(used("calendars", "home"), expected);
    drop(host);
    let host = open_named(&dir, "aperio");
    assert_eq!(host.ask("last_used", json!({})).unwrap(), expected);
    assert_eq!(settings::gone_out(&dir, &host, "lastUsed"), 0);
}
