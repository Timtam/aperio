use super::pending::spoken;
use super::*;

fn make_label(host: &Opened) -> String {
    let label = json!({ "name": "Work", "hex": "#e53935" });
    id_of(&host.ask("create_color_label", label).unwrap()["label"])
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
    assert_eq!(changed["label"], label);
    assert_eq!(spoken(&changed["said"]), "Label „Job\" wurde aktualisiert.");
    assert_eq!(row(&labels(), &id)["name"], "Job");
    for (field, text, said) in [
        ("name", "  ", "Bitte gib einen Namen ein."),
        ("hex", "#43a04", "Gib eine Farbe als #RRGGBB ein."),
    ] {
        let mut wrong = label.clone();
        wrong[field] = json!(text);
        let refused = host.ask("update_color_label", json!({ "label": wrong }));
        let refused = refused.unwrap();
        assert_eq!(
            (&refused["stands"], &refused["label"]),
            (&json!("nothing"), &Value::Null)
        );
        assert_eq!(spoken(&refused["said"]), said);
    }
    assert_eq!(row(&labels(), &id), &label);
    let asked = host.ask(
        "delete_color_label",
        json!({ "label": label, "said": { "answers": {}, "go": false } }),
    );
    assert_eq!(asked.unwrap()["step"], "ask");
    assert_eq!(row(&labels(), &id), &label);
    delete(&host, "delete_color_label", "label", &label);
    assert!(row(&labels(), &id).is_null());
}

/// The marker called `name`.
fn marker(host: &Opened, name: &str) -> Value {
    let listed = host.ask("list_day_markers", json!({})).unwrap();
    let listed = listed.as_array().unwrap().iter();
    let named = |marker: &&Value| marker["name"] == name;
    listed.clone().find(named).unwrap().clone()
}

/// The markers you have, and which of them a day has.
#[test]
fn a_day_has_the_markers_you_gave_it() {
    let (_dir, host) = open_host();
    let new = json!({ "name": " Sport ", "symbol": " S " });
    let made = host.ask("create_day_marker", new).unwrap();
    assert_eq!(spoken(&made["said"]), "Check-in-Punkt Sport hinzugefügt.");
    let mut marker = marker(&host, "Sport");
    assert_eq!(marker["symbol"], "S");
    let id = id_of(&marker);
    marker["name"] = json!(" Laufen ");
    let save = |marker: &Value| {
        let saved = host.ask("update_day_marker", json!({ "marker": marker }));
        spoken(&saved.unwrap()["said"])
    };
    assert_eq!(save(&marker), "Check-in-Punkt Laufen gespeichert.");
    let markers = || host.ask("list_day_markers", json!({})).unwrap();
    assert_eq!(row(&markers(), &id)["name"], "Laufen");
    let mut nameless = marker.clone();
    nameless["name"] = json!(" ");
    assert_eq!(save(&nameless), "Bitte gib einen Namen ein.");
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

    delete(&host, "delete_day_marker", "marker", &marker);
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
        made.unwrap();
        id_of(&marker(&host, name))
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
    told("create_day_marker", json!({ "name": "Sport" }));
    let marker = marker(&host, "Sport");
    let id = id_of(&marker);
    told("update_day_marker", json!({ "marker": marker }));
    told(
        "mark_day",
        json!({ "day": "2026-05-02", "marker": id, "marked": true }),
    );
    let sure = json!({ "answers": { "sure": "yes" }, "go": true });
    told(
        "delete_day_marker",
        json!({ "marker": marker, "said": sure }),
    );
}
