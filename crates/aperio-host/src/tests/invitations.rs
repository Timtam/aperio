use super::pending::spoken;
use super::*;

/// The invitation you ask for is written into a folder of its own below the one the caller
/// names, and says who it goes to. One that cannot be written says why.
#[test]
fn an_invitation_file_lands_in_the_folder_named() {
    let (dir, host) = open_host();
    let calendar = make_calendar(&host);
    let mut request = new_event(&calendar, "Planning");
    request["attendees"] = json!(["Ana <ana@example.org>", "Bob"]);
    request["invites_by_file"] = json!(true);
    let event = host
        .ask("create_event", json!({ "request": request }))
        .unwrap();
    let of = |id: &Value| {
        let of = json!({ "id": id, "calendar_id": calendar });
        host.ask("invitation_of", of).unwrap()
    };
    let offered = of(&event["id"]);
    assert_eq!(offered["step"], "done", "{offered}");
    // Only who has a mail address gets one.
    assert_eq!(
        spoken(&offered["question"]),
        "Einladung zu „Planning“ jetzt an einen Teilnehmer verschicken?"
    );
    assert_eq!(of(&json!("ev-x"))["step"], "refused");

    let cache = dir.path().join("cache");
    let write = |reply_to: &str| {
        let said = json!({ "answers": {}, "go": false });
        let files = json!({
            "mail": offered["mail"], "reply_to": reply_to, "dir": cache, "said": said
        });
        host.ask("invitation_files", files).unwrap()
    };
    let ana = json!([{ "name": "Ana", "address": "ana@example.org" }]);
    let files = write("toni@example.org");
    assert_eq!(files["files"].as_array().map(Vec::len), Some(1), "{files}");
    let file = &files["files"][0];
    let mail = json!({ "recipients": ana, "occurrences": [], "cancel": false, "left_out": [] });
    assert_eq!(file["mail"], mail);
    assert_eq!(
        (&file["file_name"], &file["next"]),
        (&json!("invite.ics"), &Value::Null)
    );
    let path = PathBuf::from(file["path"].as_str().unwrap());
    assert!(path.starts_with(cache.join("invitations")), "{path:?}");
    let content = std::fs::read_to_string(&path).unwrap();
    assert!(content.contains("METHOD:REQUEST"), "{content}");

    let nowhere = write(" ");
    assert_eq!(nowhere["step"], "refused", "{nowhere}");
    assert_eq!(
        spoken(&nowhere["why"]),
        "Bitte eine Mail-Adresse eingeben, an die die Antworten gehen."
    );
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
