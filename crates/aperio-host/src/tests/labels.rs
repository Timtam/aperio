use host_core::overrides::OverridesRepo;

use super::*;

fn make_label(host: &Opened) -> String {
    let label = json!({ "name": "Work", "hex": "#e53935" });
    id_of(&host.ask("create_color_label", label).unwrap())
}

#[test]
fn a_colour_label_is_made_changed_and_deleted() {
    let (_dir, host) = open_host();
    let labels = || host.ask("list_color_labels", json!({})).unwrap();
    let id = make_label(&host);
    let mut label = row(&labels(), &id).clone();
    assert_eq!(
        (&label["name"], &label["hex"], &label["ad_hoc"]),
        (&json!("Work"), &json!("#e53935"), &json!(false))
    );
    label["name"] = json!("Job");
    label["hex"] = json!("#43a047");
    let changed = host
        .ask("update_color_label", json!({ "label": label }))
        .unwrap();
    assert_eq!(
        (&changed["name"], &changed["hex"]),
        (&label["name"], &label["hex"])
    );
    assert_eq!(row(&labels(), &id)["name"], "Job");
    host.ask("delete_color_label", json!({ "id": id })).unwrap();
    assert!(row(&labels(), &id).is_null());
}

/// The markers you have, and which of them a day has.
#[test]
fn a_day_has_the_markers_you_gave_it() {
    let (_dir, host) = open_host();
    let new = json!({ "name": "Sport", "symbol": "S" });
    let mut marker = host.ask("create_day_marker", new).unwrap();
    let id = id_of(&marker);
    marker["name"] = json!("Laufen");
    host.ask("update_day_marker", json!({ "marker": marker }))
        .unwrap();
    let markers = || host.ask("list_day_markers", json!({})).unwrap();
    assert_eq!(row(&markers(), &id)["name"], "Laufen");

    let mark = |marked: bool| {
        let tick = json!({ "day": "2026-05-02", "marker": id, "marked": marked });
        host.ask("mark_day", tick).unwrap()
    };
    assert_eq!(mark(true)["markers"], json!([id]));
    let log = host.ask("day_log", json!({ "day": "2026-05-02" })).unwrap();
    assert_eq!(log["markers"], json!([id]));
    let notes = |from: &str, to: &str| {
        host.ask("day_notes", json!({ "from": from, "to": to }))
            .unwrap()
    };
    let note = notes("2026-05-02", "2026-05-02");
    assert_eq!(note[0]["day"], "2026-05-02");
    assert_eq!(note[0]["symbols"], "S");
    assert!(note[0]["spoken"].to_string().contains("Laufen"));
    assert_eq!(notes("2026-05-03", "2026-05-09"), json!([]));
    mark(false);
    assert_eq!(notes("2026-05-02", "2026-05-02"), json!([]));
    mark(true);

    host.ask("delete_day_marker", json!({ "id": id })).unwrap();
    assert!(row(&markers(), &id).is_null());
    assert_eq!(notes("2026-05-02", "2026-05-02"), json!([]));
    let no_day = host.ask("day_log", json!({ "day": "02.05.2026" }));
    assert_eq!(no_day.unwrap_err().code, "invalid_input");
}

#[test]
fn a_marker_takes_the_place_you_give_it() {
    let (_dir, host) = open_host();
    let make = |name: &str| {
        let made = host.ask("create_day_marker", json!({ "name": name }));
        id_of(&made.unwrap())
    };
    let [a, b, c] = ["A", "B", "C"].map(make);
    let before = host.ask("list_day_markers", json!({})).unwrap();
    host.told("day_markers");
    let place = |id: &str, to: usize| {
        let moved = host.ask("move_day_marker", json!({ "id": id, "to": to }));
        moved.unwrap()
    };
    let names = |markers: &Value| -> Vec<String> {
        let markers = markers.as_array().unwrap().iter();
        markers
            .map(|m| m["name"].as_str().unwrap().into())
            .collect()
    };
    let after = place(&c, 0);
    assert_eq!(names(&after), ["C", "A", "B"]);
    assert_eq!(host.ask("list_day_markers", json!({})).unwrap(), after);
    assert_eq!(host.told("day_markers").len(), 1, "once for all of them");

    // Nothing moves, and nobody is told.
    assert_eq!(place(&c, 0), after);
    assert_eq!(place(&a, 9), after);
    assert_eq!(host.told("day_markers").len(), 0);

    // Renamed by who read it before: it stays where it is now.
    let renamed = json!({ "marker": row(&before, &b).clone() });
    host.ask("update_day_marker", renamed).unwrap();
    let now = host.ask("list_day_markers", json!({})).unwrap();
    assert_eq!(names(&now), ["C", "A", "B"]);
}

/// Whoever shows them hears of every change, also of one made here.
#[test]
fn a_change_of_the_markers_is_told() {
    let (_dir, host) = open_host();
    let told = |call: &str, args: Value| {
        host.told("day_markers");
        let answer = host.ask(call, args).unwrap();
        assert_eq!(host.told("day_markers").len(), 1, "{call}");
        answer
    };
    let marker = told("create_day_marker", json!({ "name": "Sport" }));
    let id = id_of(&marker);
    told("update_day_marker", json!({ "marker": marker }));
    told(
        "mark_day",
        json!({ "day": "2026-05-02", "marker": id, "marked": true }),
    );
    told("delete_day_marker", json!({ "id": id }));
}

/// What is in this device's own store has its colour in its own row.
#[test]
fn a_local_list_and_calendar_take_a_colour() {
    let (_dir, host) = open_host();
    let label = make_label(&host);
    let made = |call: &str| id_of(&host.ask(call, json!({ "name": "New" })).unwrap());
    for (kind, create, list) in [
        ("task_list", "create_task_list", "list_task_lists"),
        ("calendar", "create_calendar", "list_calendars"),
    ] {
        let id = made(create);
        let colour = || row(&host.ask(list, json!({})).unwrap(), &id)["color_label"].clone();
        assert_eq!(colour(), Value::Null);
        for label in [json!(label), Value::Null] {
            let binding = json!({ "container_id": id, "kind": kind, "color_label_id": label });
            host.ask("set_container_color_label", binding).unwrap();
            assert_eq!(colour(), label, "{kind}");
        }
    }
}

/// An address book has its colour beside it, also a local one.
#[test]
fn an_address_book_has_its_colour_beside_it() {
    let (_dir, host) = open_host();
    let label = make_label(&host);
    let set = |kind: &str, label: Value| {
        host.ask(
            "set_container_color_label",
            json!({ "container_id": "contacts:work", "kind": kind, "color_label_id": label }),
        )
    };
    let kept = || {
        let shared = host.db.shared();
        let colours = OverridesRepo::new(&shared).list_color_overrides().unwrap();
        let mut colours = colours.into_iter();
        colours
            .find(|colour| colour.container_id == "contacts:work")
            .map(|colour| colour.color_label_id)
    };
    set("contact_list", json!(label)).unwrap();
    assert_eq!(kept(), Some(label));
    set("contact_list", Value::Null).unwrap();
    assert_eq!(kept(), None);

    let unknown = set("bogus", Value::Null).unwrap_err();
    assert_eq!(unknown.code, "invalid_input");
}

#[test]
fn a_section_takes_a_colour() {
    let (_dir, host) = open_host();
    let label = make_label(&host);
    let list = id_of(
        &host
            .ask("create_task_list", json!({ "name": "Inbox" }))
            .unwrap(),
    );
    host.ask("list_task_lists", json!({})).unwrap();
    let section = json!({ "list_id": list, "name": "Today", "position": 0 });
    let section = id_of(&host.ask("create_section", section).unwrap());
    for label in [json!(label), Value::Null] {
        let binding = json!({
            "section_id": section, "list_id": list, "color_label_id": label
        });
        host.ask("set_section_color", binding).unwrap();
        let listed = json!({ "list_id": list, "language": "de" });
        let listed = host.ask("list_sections", listed).unwrap();
        assert_eq!(listed["unread"], Value::Null);
        assert_eq!(row(&listed["sections"], &section)["color_label"], label);
    }
}

#[test]
fn what_is_in_the_local_store_is_renamed_there() {
    let (_dir, host) = open_host();
    let rename = |id: &str, kind: &str, name: &str| {
        host.ask(
            "rename_container",
            json!({ "container_id": id, "kind": kind, "name": name }),
        )
    };
    for (kind, create, list) in [
        ("task_list", "create_task_list", "list_task_lists"),
        ("calendar", "create_calendar", "list_calendars"),
        ("contact_list", "create_contact_list", "list_contact_lists"),
    ] {
        let id = id_of(&host.ask(create, json!({ "name": "Old" })).unwrap());
        host.ask(list, json!({})).unwrap();
        rename(&id, kind, "  New  ").unwrap();
        let rows = host.ask(list, json!({})).unwrap();
        assert_eq!(row(&rows, &id)["name"], "New", "{kind}, trimmed");
        let unnamed = rename(&id, kind, "   ").unwrap_err();
        assert!(
            unnamed.message.contains("name must not be empty"),
            "{unnamed:?}"
        );
    }
    let unknown = rename("whatever", "contact_list", "X").unwrap_err();
    assert_eq!(
        core_object(&unknown),
        (
            "not_found",
            json!({ "class": "not_found", "detail": "contact list 'whatever' not found" })
        )
    );
}
