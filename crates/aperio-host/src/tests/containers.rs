use super::pending::spoken;
use super::tasks::Lists;
use super::*;

/// Each kind, and the call that lists it.
const KINDS: [(&str, &str); 3] = [
    ("calendars", "list_calendars"),
    ("tasks", "list_task_lists"),
    ("contacts", "list_contact_lists"),
];

#[test]
fn a_container_is_made_renamed_coloured_and_deleted() {
    let (_dir, host) = open_host();
    let label = json!({ "name": "Rot", "hex": "#e53935" });
    let label = id_of(&host.ask("create_color_label", label).unwrap()["label"]);
    for (kind, list) in KINDS {
        let row_of = |id: &str| row(&host.ask(list, json!({})).unwrap(), id).clone();
        let id = make(&host, kind, " Alt ");
        let at = json!({ "kind": kind, "id": id, "name": "Alt" });
        assert_eq!(row_of(&id)["name"], "Alt", "{kind}");

        let done = |call: &str, more: Value| {
            let mut arguments = json!({ "container": at });
            let more = more.as_object().unwrap().clone();
            arguments.as_object_mut().unwrap().extend(more);
            let done = host.ask(call, arguments).unwrap();
            assert_eq!(done["stands"], "whole", "{kind}: {done}");
            spoken(&done["said"])
        };
        let said = done("rename_container", json!({ "name": " Neu " }));
        assert_eq!(said, "Umbenannt zu „Neu“.");
        assert_eq!(row_of(&id)["name"], "Neu");
        if kind != "tasks" {
            // The colour it is created with goes as one it was given later.
            let mut new = a_new(kind, "Bunt");
            new["new"]["colour"] = json!(label);
            let id = id_of(&host.ask("create_container", new).unwrap());
            assert_eq!(row_of(&id)["color_label"], json!(label), "{kind}");
            let at = json!({ "kind": kind, "id": id, "name": "Bunt" });
            let plain = json!({ "container": at, "colour": null });
            host.ask("colour_container", plain).unwrap();
            assert_eq!(row_of(&id)["color_label"], Value::Null, "{kind}");
        }
        for (colour, said) in [
            (json!(label), "Farbe von „Alt“ auf Rot gesetzt."),
            (Value::Null, "Farbe von „Alt“ entfernt."),
        ] {
            assert_eq!(done("colour_container", json!({ "colour": colour })), said);
            assert_eq!(row_of(&id)["color_label"], colour, "{kind}");
        }

        let asked = json!({ "container": at, "said": { "answers": {}, "go": false } });
        assert_eq!(host.ask("delete_container", asked).unwrap()["step"], "ask");
        assert!(row_of(&id).is_object());
        delete(&host, "delete_container", "container", &at);
        assert!(row_of(&id).is_null(), "{kind}");
    }
}

#[test]
fn a_list_goes_below_another_and_back() {
    let (_dir, host) = open_host();
    let [home, garden] = ["Haus", "Garten"].map(|name| make(&host, "tasks", name));
    let place = |below: Value| {
        let to = json!({ "id": garden, "name": "Garten", "below": below });
        let moved = host.ask("move_task_list", to).unwrap();
        let lists = host.ask("list_task_lists", json!({})).unwrap();
        assert_eq!(row(&lists, &garden)["parent_id"], below);
        spoken(&moved["said"])
    };
    assert!(place(json!(home)).contains("unter „Haus"));
    assert!(place(Value::Null).contains("oberste Ebene"));
}

/// The sections of `list`, as they are shown.
fn sections(host: &Opened, list: &str) -> Value {
    let listed = json!({ "list_id": list, "language": "de" });
    let listed = host.ask("list_sections", listed).unwrap();
    assert_eq!(listed["unread"], Value::Null);
    listed["sections"].clone()
}

#[test]
fn a_section_is_made_changed_and_deleted() {
    let (_dir, host) = open_host();
    let label = json!({ "name": "Rot", "hex": "#e53935" });
    let label = id_of(&host.ask("create_color_label", label).unwrap()["label"]);
    let list = make(&host, "tasks", "Inbox");
    let save = |before: Value, name: &str, colour: Value| {
        let section = json!({ "list_id": list, "before": before, "name": name, "colour": colour });
        let saved = host.ask("save_section", json!({ "section": section }));
        saved.unwrap()["section"].clone()
    };
    save(Value::Null, "Später", Value::Null);
    let made = save(Value::Null, "Heute", json!(label));
    assert_eq!(made["order"], 1, "behind the other");
    assert_eq!(row(&sections(&host, &list), &id_of(&made)), &made);
    assert_eq!(made["color_label"], json!(label));
    let changed = save(made, "Morgen", Value::Null);
    assert_eq!(changed["name"], "Morgen");
    assert_eq!(row(&sections(&host, &list), &id_of(&changed)), &changed);
    delete(&host, "delete_section", "section", &changed);
    assert_eq!(sections(&host, &list).as_array().unwrap().len(), 1);
}

/// One provider deletes them, another puts them elsewhere: that is asked, done and said.
#[test]
fn a_provider_may_delete_the_tasks_of_a_section_with_it() {
    for (kind, takes_tasks) in [("suite", true), ("board", false)] {
        let (_dir, host) = open_host();
        let _lists = Lists::at(&host, kind, &["L"], false);
        let task = |id: &str, section: Value, above: Value| {
            let mut task = a_task(id, "L");
            task["section_id"] = section;
            task["parent_id"] = above;
            serde_json::from_value(task).unwrap()
        };
        let tasks = [
            task("in it", json!("S"), Value::Null),
            task("below", Value::Null, json!("in it")),
            task("far below", Value::Null, json!("below")),
            task("elsewhere", json!("T"), Value::Null),
        ];
        host.cache.replace_list_tasks(kind, "L", &tasks).unwrap();
        let section = json!({ "id": "S", "list_id": "L", "name": "Später", "order": 0 });
        let asked = json!({ "section": section, "said": { "answers": {}, "go": false } });
        let asked = host.ask("delete_section", asked).unwrap();
        let text = spoken(&asked["text"]);
        assert_eq!(text.contains("alle Aufgaben darin"), takes_tasks, "{text}");

        let gone = delete(&host, "delete_section", "section", &section);
        let said = spoken(&gone["said"]);
        assert_eq!(said.contains("noch in der Liste"), !takes_tasks, "{said}");
        let left = host.ask("get_tasks", json!({ "list_id": "L" })).unwrap();
        let left = left.as_array().unwrap().len();
        assert_eq!(left, if takes_tasks { 1 } else { 4 }, "{kind}");
    }
}
