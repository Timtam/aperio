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
