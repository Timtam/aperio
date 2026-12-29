use super::*;

#[test]
fn a_setting_is_kept_until_it_is_deleted() {
    let (_dir, host) = open_host();
    let locale = || host.ask("get_user_pref", json!({ "key": "locale" }));
    assert_eq!(locale(), Ok(Value::Null));
    host.ask("set_user_pref", json!({ "key": "locale", "value": "de" }))
        .unwrap();
    assert_eq!(locale(), Ok(json!("de")));
    host.ask("delete_user_pref", json!({ "key": "locale" }))
        .unwrap();
    assert_eq!(locale(), Ok(Value::Null));
}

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

/// The later write wins between two devices, so a choice that was made already must not go
/// out as if it was made just now.
#[test]
fn only_what_becomes_another_goes_to_the_other_devices() {
    let (dir, host) = open_host();
    // What the host noted for the other devices.
    let gone_out = || {
        host.runtime.block_on(host.writer.flush());
        let noted = std::fs::read_dir(dir.path().join("sync/log/pending"));
        let files = noted.into_iter().flatten().flatten();
        let texts = files.map(|file| std::fs::read_to_string(file.path()).unwrap());
        texts.map(|text| text.matches("view.weekNumbers").count()).sum::<usize>()
    };
    set(&host, "weekNumbers", json!(true));
    assert_eq!(gone_out(), 0);
    set(&host, "weekNumbers", json!(false));
    set(&host, "weekNumbers", json!(false));
    assert_eq!(gone_out(), 1);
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
    assert!(system.contains("(app 1.0.0, build 70)"), "{system}");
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
