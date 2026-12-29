use super::*;

/// The invitation is written into a folder of its own below the one the caller
/// names, and says who it goes to. One that cannot be written says why, with a
/// code the screens have a sentence for.
#[test]
fn an_invitation_file_lands_in_the_folder_named() {
    let (dir, host) = open_host();
    let mut request = new_event(&make_calendar(&host), "Planning");
    request["attendees"] = json!(["Ana <ana@example.org>", "Bob"]);
    request["invites_by_file"] = json!(true);
    let event = host
        .ask("create_event", json!({ "request": request }))
        .unwrap();
    let cache = dir.path().join("cache");
    let write = |reply_to: &str| {
        let mail = json!({ "event": event });
        host.ask(
            "write_invitation_files",
            json!({ "mail": mail, "reply_to": reply_to, "dir": cache }),
        )
    };
    // Only who has a mail address gets one.
    let ana = json!([{ "name": "Ana", "address": "ana@example.org" }]);
    let files = write("toni@example.org").unwrap();
    assert_eq!(files.as_array().map(Vec::len), Some(1), "{files}");
    let file = &files[0];
    assert_eq!(file["occurrences"], json!([]));
    assert_eq!(file["file_name"], "invite.ics");
    assert_eq!(file["recipients"], ana);
    let path = PathBuf::from(file["path"].as_str().unwrap());
    assert!(path.starts_with(cache.join("invitations")), "{path:?}");
    let content = std::fs::read_to_string(&path).unwrap();
    assert!(content.contains("METHOD:REQUEST"), "{content}");

    // Who each mail goes to, without a file.
    let plan = host.ask(
        "invitation_mail_plan",
        json!({ "mail": { "event": event } }),
    );
    let mail = json!({ "recipients": ana, "occurrences": [], "cancel": false, "left_out": [] });
    assert_eq!(plan, Ok(json!([mail])));
    // A single meeting has no changed occurrences to read before it goes.
    let rows = host.ask("invitation_series_rows", json!({ "event": event }));
    assert_eq!(rows, Ok(json!([])));

    let nowhere = write(" ").unwrap_err();
    assert_eq!(nowhere.code, "invitation_no_reply_address");
}

/// An imported invitation keeps its organizer and invitees where the calendar
/// keeps invitations, as a local one does: someone else's meeting, and nobody
/// is told. Any other create is the account's own: a copy of someone else's
/// meeting names its organizer only to keep them out of the invitees.
#[test]
fn an_imported_invitation_is_kept_only_where_the_calendar_keeps_it() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    let create = |with: Value| {
        let mut request = new_event(&calendar, "Jour fixe");
        request["attendees"] = json!(["bob@example.org"]);
        request["organizer"] = json!("boss@example.org");
        for (key, value) in with.as_object().unwrap() {
            request[key] = value.clone();
        }
        host.ask("create_event", json!({ "request": request }))
            .unwrap()
    };
    let imported = create(json!({ "keeps_invitation": true, "send_invitations": true }));
    assert_eq!(imported["attendees"], json!(["bob@example.org"]));
    assert_eq!(imported["organizer"], "boss@example.org");
    assert_eq!(imported["organized_elsewhere"], true);

    let copied = create(json!({ "organized_elsewhere": true }));
    assert!(copied["organizer"].is_null(), "{copied}");
    assert_ne!(copied["organized_elsewhere"], true, "{copied}");
}
