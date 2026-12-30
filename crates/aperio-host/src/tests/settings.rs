use std::sync::Arc;

use super::pending::spoken;
use super::*;

fn set(host: &Opened, set: &str, to: Value) -> Value {
    host.ask("set_setting", json!({ "change": { "set": set, "to": to } }))
        .unwrap()
}

#[test]
fn a_setting_is_read_back_and_what_moved_with_it_is_said() {
    let (_dir, host) = open_host();
    let settings = || host.ask("settings", json!({})).unwrap();
    assert_eq!(settings()["dayEndMin"], 1440);

    set(&host, "dayEndMin", json!(1080));
    let answer = set(&host, "dayStartMin", json!(1200));
    assert_eq!(answer["settings"]["dayStartMin"], 1200);
    assert_eq!(answer["settings"]["dayEndMin"], 1230);
    let said: cal_core::message::Message =
        serde_json::from_value(answer["besides"].clone()).unwrap();
    let said = cal_core::message::spoken::say("de", &said);
    assert_eq!(said, "Endzeit auf 20:30 angepasst");
    assert_eq!(settings(), answer["settings"]);

    let answer = set(&host, "weekNumbers", json!(false));
    assert_eq!(answer["besides"], json!([]));
}

/// How often the host noted `key` for the other devices.
pub(super) fn gone_out(dir: &tempfile::TempDir, host: &Opened, key: &str) -> usize {
    host.runtime.block_on(host.writer.flush());
    let noted = std::fs::read_dir(dir.path().join("sync/log/pending"));
    let files = noted.into_iter().flatten().flatten();
    let texts = files.map(|file| std::fs::read_to_string(file.path()).unwrap());
    texts.map(|text| text.matches(key).count()).sum()
}

/// The later write wins between two devices, so a choice that was made already must not go
/// out as if it was made just now.
#[test]
fn only_what_becomes_another_goes_to_the_other_devices() {
    let (dir, host) = open_host();
    let gone_out = || gone_out(&dir, &host, "view.weekNumbers");
    set(&host, "weekNumbers", json!(true));
    assert_eq!(gone_out(), 0);
    set(&host, "weekNumbers", json!(false));
    set(&host, "weekNumbers", json!(false));
    assert_eq!(gone_out(), 1);
}

/// One thing of a calendar is set, and the others stay. What rings is planned anew at once
/// where that is another.
#[test]
fn a_calendar_has_settings_of_its_own() {
    let (dir, host) = open_host();
    let settings = |calendar: &str| {
        host.ask("calendar_settings", json!({ "calendar_id": calendar }))
            .unwrap()
    };
    let set = |set: &str, to: Value| {
        let change = json!({ "set": set, "to": to });
        host.ask(
            "set_calendar_setting",
            json!({ "calendar_id": "work", "change": change }),
        )
        .unwrap()
    };
    let nothing = json!({
        "default_reminders": [], "signature": null, "reply_to": null, "invitation_way": null,
    });
    assert_eq!(settings("work"), nothing);

    let reminder = json!({
        "kind": { "type": "relative", "minutes_before": 15 }, "sound": null, "attach": true,
    });
    set_default_reminders(&host, "work", &json!([reminder]));
    assert_eq!(host.noticed(), ["reminders"]);
    set_default_reminders(&host, "work", &json!([reminder]));
    assert!(host.noticed().is_empty());
    set("reply_to", json!(" team@example.org "));
    set("invitation_way", json!("file"));
    let now = set("signature", json!("s1"));
    assert!(host.noticed().is_empty());
    let expected = json!({
        "default_reminders": [reminder],
        "signature": "s1",
        "reply_to": "team@example.org",
        "invitation_way": "file",
    });
    assert_eq!(now, expected);
    assert_eq!(settings("work"), expected);
    assert_eq!(settings("home"), nothing);
    assert_eq!(gone_out(&dir, &host, "calendar.work.defaultReminders"), 1);
    assert_eq!(set("signature", Value::Null)["signature"], Value::Null);
}

/// What a calendar reminds you of, set `to`, once nothing is left to ask.
pub(super) fn set_default_reminders(host: &Opened, calendar: &str, to: &Value) -> Value {
    let said = json!({ "answers": {}, "go": true });
    let done = host.ask(
        "set_default_reminders",
        json!({ "calendar_id": calendar, "to": to, "said": said }),
    );
    let done = done.unwrap();
    assert_eq!(done["step"], "done", "{done}");
    done
}

/// Google keeps none after the start in its events: that is asked about before it is set,
/// and until you agree nothing is.
#[test]
fn a_reminder_that_would_not_arrive_is_asked_about() {
    let (_dir, host) = open_host();
    let adapter = Arc::new(events::MovesThrough::default());
    events::serve(&host, "acc-g", "google", &["cal-g"], adapter);
    let calendar: cal_core::Calendar = serde_json::from_value(json!({
        "id": "cal-g", "name": "Arbeit", "color": null, "read_only": false,
        "default_sound": null, "supports_event_color": true
    }))
    .unwrap();
    host.cache.replace_calendars("acc-g", &[calendar]).unwrap();

    let after = |attach: bool| {
        json!([{
            "kind": { "type": "relative", "minutes_before": -5 }, "sound": null, "attach": attach,
        }])
    };
    let set = |to: &Value, answers: Value| {
        let said = json!({ "answers": answers, "go": true });
        let set = json!({ "calendar_id": "cal-g", "to": to, "said": said });
        host.ask("set_default_reminders", set).unwrap()
    };
    let settings = || {
        let settings = host.ask("calendar_settings", json!({ "calendar_id": "cal-g" }));
        settings.unwrap()["default_reminders"].take()
    };
    let asked = set(&after(true), json!({}));
    assert_eq!(asked["step"], "ask", "{asked}");
    assert_eq!(settings(), json!([]));
    assert!(host.noticed().is_empty());

    let choice = &asked["choices"][0]["id"];
    let done = set(&after(true), json!({ "defaults": choice }));
    assert_eq!(done["step"], "done", "{done}");
    assert_eq!(settings(), after(true));
    assert_eq!(host.noticed(), ["reminders"]);
    // In Aperio alone it rings.
    set_default_reminders(&host, "cal-g", &after(false));
}

#[test]
fn a_sound_is_set_for_what_it_belongs_to() {
    let (dir, host) = open_host();
    let sound = |of: &Value| host.ask("sound_of", json!({ "sound_of": of })).unwrap();
    let set = |of: &Value, sound: &Value| {
        host.ask("set_sound", json!({ "sound_of": of, "sound": sound }))
            .unwrap()
    };
    let [list, item] = ["task_list", "item"].map(|of| json!({ "of": of, "id": "x" }));
    let silent = json!({ "source": { "type": "silent" }, "volume": 50 });
    assert_eq!(sound(&list), Value::Null);
    assert_eq!(set(&list, &silent), silent);
    assert_eq!(set(&list, &silent), silent);
    assert_eq!(host.noticed(), ["reminders"], "only the first is another");
    assert_eq!(sound(&list), silent);
    assert_eq!(sound(&item), Value::Null);
    assert_eq!(gone_out(&dir, &host, "sound.tasklist.x"), 1);

    assert_eq!(set(&list, &Value::Null), Value::Null);
    assert_eq!(sound(&list), Value::Null);
}

#[test]
fn signatures_are_made_changed_and_deleted_one_by_one() {
    let (_dir, host) = open_host();
    let names = |rows: &Value| -> Vec<String> {
        let rows = rows.as_array().unwrap().iter();
        rows.map(|row| row["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let listed = || host.ask("list_signatures", json!({})).unwrap();
    let add = |name: &str| {
        let signature = json!({ "name": name, "body": "Raum 12" });
        spoken(&host.ask("add_signature", signature).unwrap()["said"])
    };
    assert_eq!(add(" Büro "), "Signatur Büro hinzugefügt.");
    add("Zuhause");
    assert_eq!(add("  "), "Bitte gib einen Namen ein.");
    let both = listed();
    assert_eq!(names(&both), ["Büro", "Zuhause"]);
    assert_ne!(both[0]["id"], both[1]["id"]);

    let mut first = both[0].clone();
    first["name"] = json!("Labor");
    let changed = host.ask("change_signature", json!({ "signature": first }));
    assert_eq!(
        spoken(&changed.unwrap()["said"]),
        "Signatur Labor gespeichert."
    );
    assert_eq!(names(&listed()), ["Labor", "Zuhause"]);
    delete(&host, "remove_signature", "signature", &both[1]);
    assert_eq!(names(&listed()), ["Labor"]);
    // Changed here while another device deleted it: what was typed stays.
    let second = json!({ "signature": both[1] });
    host.ask("change_signature", second).unwrap();
    assert_eq!(names(&listed()), ["Labor", "Zuhause"]);
}

/// The level is set at once and again when the host opens the next time. One
/// that is none would silence the log.
#[test]
fn a_log_level_holds_beyond_the_run() {
    let (dir, host) = open_host();
    let level = |host: &Opened| host.logs.level.lock().unwrap().clone();
    assert_eq!(host.ask("get_log_level", json!({})), Ok(json!("info")));
    assert_eq!(level(&host), None);
    host.ask("set_log_level", json!({ "level": "debug" }))
        .unwrap();
    assert_eq!(level(&host).as_deref(), Some("debug"));

    let loud = host.ask("set_log_level", json!({ "level": "loud" }));
    assert_eq!(loud.unwrap_err().code, "invalid_input");
    assert_eq!(level(&host).as_deref(), Some("debug"));
    assert_eq!(host.ask("get_log_level", json!({})), Ok(json!("debug")));

    drop(host);
    assert_eq!(level(&open_named(&dir, "aperio")).as_deref(), Some("debug"));
}

/// The log is read from the folder the frontend writes it to.
#[test]
fn the_log_is_read_and_shared_from_its_folder() {
    let (_dir, host) = open_host();
    assert_eq!(host.ask("get_recent_logs", json!({})), Ok(json!("")));
    std::fs::create_dir_all(&host.logs.dir).unwrap();
    let file = host.logs.dir.join("aperio.log.2026-12-28");
    std::fs::write(file, "one\ntwo\nto ana@example.org\n").unwrap();

    let recent = host
        .ask_as::<String>("get_recent_logs", json!({ "lines": 2 }))
        .unwrap();
    assert!(
        recent.starts_with("two\n") && recent.contains("ana@example.org"),
        "{recent}"
    );
    for shared in ["collect_logs", "feedback_logs"] {
        let shared = host.ask_as::<String>(shared, json!({})).unwrap();
        assert!(shared.contains("two"), "{shared}");
        assert!(!shared.contains("ana@example.org"), "{shared}");
    }
    let whole = host
        .ask_as::<String>("collect_logs", json!({ "redact": false }))
        .unwrap();
    assert!(whole.contains("ana@example.org"), "{whole}");
}

#[test]
fn the_feedback_form_hears_what_the_frontend_knows_of_its_device() {
    let (_dir, host) = open_host();
    let details = json!({
        "app_version": "1.0.0", "build": "70", "os_version": "18.1", "device": null
    });
    let info = host
        .ask("feedback_info", json!({ "details": details }))
        .unwrap();
    assert_eq!(
        info["available"],
        host_core::feedback::info(&Default::default()).available,
        "that is the build's, not the device's"
    );
    let system = info["system"].as_str().unwrap();
    assert!(
        system.starts_with("Aperio 1.0.0 (build 70) · core "),
        "{system}"
    );
    assert!(system.contains(" 18.1 · "), "{system}");
    // It hands over what it has.
    assert!(host.ask("feedback_info", json!({ "details": {} })).is_ok());
}

/// A build without a key stops at that, one with a key at the empty message;
/// neither reaches the network.
#[test]
fn feedback_that_cannot_go_says_why() {
    let (_dir, host) = open_host();
    let keyed = host_core::feedback::info(&Default::default()).available;
    let why = json!(if keyed {
        "empty_message"
    } else {
        "unavailable"
    });
    let empty = json!({ "message": "  " });
    assert_eq!(
        host.ask("feedback_check", json!({ "draft": empty })),
        Ok(why.clone())
    );
    let sent = host
        .ask("send_feedback", json!({ "draft": empty, "details": {} }))
        .unwrap();
    assert_eq!(
        (&sent["outcome"], &sent["reason"]),
        (&json!("failed"), &why)
    );

    let fine = host.ask("feedback_check", json!({ "draft": { "message": "Hallo" } }));
    assert_eq!(fine, Ok(if keyed { Value::Null } else { why }));
}
