use serde_json::{json, Value};

use super::*;
use crate::message::spoken::say;
use crate::rule_call::ask;

/// What the menu of a row offers, as a frontend asks for it.
fn offers(row: Value) -> Value {
    let offers = ask("container_offers", &row.to_string()).unwrap();
    serde_json::from_str(&offers).unwrap()
}

#[test]
fn a_row_offers_what_its_account_can_do_with_it() {
    let own = |kind: &str| json!({ "kind": kind, "account_id": "local" });
    assert_eq!(
        offers(own("calendars")),
        json!(["rename", "colour", "delete"])
    );
    assert_eq!(
        offers(own("contacts")),
        json!(["rename", "colour", "delete"])
    );
    // A capability no build before knew, or none at all, offers nothing more.
    let list = |account: &str, can: Value| {
        offers(json!({ "kind": "tasks", "account_id": account, "task_capabilities": can }))
    };
    let all = json!({
        "nested_projects": true, "manageable": true, "manageable_sections": true,
        "delete_lists": true, "one_not_known": true,
    });
    assert_eq!(
        list("local", all.clone()),
        json!(["rename", "move", "members", "sections", "colour", "delete"])
    );
    // A provider's list stands where it is put there.
    assert_eq!(
        list("acc", all),
        json!(["rename", "members", "sections", "colour", "delete"])
    );
    assert_eq!(list("acc", json!({})), json!(["rename", "colour"]));
    assert_eq!(list("acc", Value::Null), json!(["rename", "colour"]));
}

#[test]
fn what_is_only_to_read_keeps_a_name_of_its_own_only_where_this_device_can_give_one() {
    let row = |kind: &str| json!({ "kind": kind, "account_id": "acc", "read_only": true });
    assert_eq!(offers(row("calendars")), json!(["rename", "colour"]));
    assert_eq!(offers(row("contacts")), json!(["colour"]));
    let mut shared = row("tasks");
    shared["task_capabilities"] =
        json!({ "manageable": true, "manageable_sections": true, "delete_lists": true });
    assert_eq!(offers(shared), json!(["rename", "colour"]));
    let birthdays = json!({ "kind": "calendars", "account_id": "local", "shows_birthdays": true });
    assert_eq!(offers(birthdays), json!([]));
}

/// `id` of `account`, below `parent`.
fn at(id: &str, account: &str, parent: Option<&str>) -> ListPlace {
    ListPlace {
        id: id.into(),
        account_id: account.into(),
        parent_id: parent.map(Into::into),
    }
}

#[test]
fn a_list_goes_below_none_of_its_own_and_not_where_it_is() {
    let lists = [
        at("Haus", OWN, None),
        at("Garten", OWN, Some("Haus")),
        at("Beete", OWN, Some("Garten")),
        at("Arbeit", OWN, None),
        at("Team", "acc", None),
    ];
    let places = |id: &str| {
        let ListPlaces { top, below } = places_for(id, &lists);
        (top, below.join(" "))
    };
    assert_eq!(places("Haus"), (false, "Arbeit".into()));
    assert_eq!(places("Garten"), (true, "Arbeit".into()));
    assert_eq!(places("Beete"), (true, "Haus Arbeit".into()));
    assert_eq!(places("Arbeit"), (false, "Haus Garten Beete".into()));
    assert_eq!(places("Team"), (false, String::new()), "the account's");
    assert_eq!(places("gone"), (false, String::new()));
}

#[test]
fn lists_that_stand_below_each_other_do_not_go_round() {
    let lists = [
        at("a", OWN, Some("b")),
        at("b", OWN, Some("a")),
        at("c", OWN, None),
    ];
    assert_eq!(places_for("c", &lists).below, ["a", "b"]);
    assert_eq!(places_for("a", &lists).below, ["c"]);
}

#[test]
fn a_deletion_says_what_goes_along() {
    let text = |question: &Question| {
        let choice = &question.choices[0];
        assert!(choice.destructive && question.choices.len() == 1);
        assert_eq!(say("de", &choice.label), "Löschen");
        [&question.title, &question.text].map(|message| say("de", message))
    };
    let container = |kind, going| text(&ask_container_deletion(kind, "Haus", going));
    let own = Going::default;
    let [title, question] = container(SourceKind::Calendars, own());
    assert_eq!(title, "Kalender löschen");
    assert!(question.contains("„Haus“ und alle enthaltenen Termine"));
    assert!(container(SourceKind::Contacts, own())[1].contains("alle enthaltenen Kontakte"));
    assert!(container(SourceKind::Tasks, own())[1].contains("alle enthaltenen Aufgaben"));
    let at = |account: &str, has_events| Going {
        account: Some(account.to_owned()),
        has_events,
        ..Going::default()
    };
    let [_, there] = container(SourceKind::Tasks, at("Vikunja", false));
    assert!(there.contains("aus Vikunja") && there.contains("für alle Geräte"));
    let [_, both] = container(SourceKind::Tasks, at("Nextcloud", true));
    assert!(both.contains("bei Nextcloud zugleich ein Kalender") && both.contains("Terminen"));
    let with_lists = Going {
        below: vec!["Küche".into(), "Bad".into()],
        ..at("Todoist", false)
    };
    let [_, lists] = container(SourceKind::Tasks, with_lists);
    let end = "Auch die Listen darunter werden mit ihren Aufgaben gelöscht: Küche und Bad.";
    assert!(lists.ends_with(end), "{lists}");

    let [title, alone] = text(&ask_section_deletion("Später", false));
    assert_eq!(title, "Abschnitt löschen");
    assert!(alone.contains("„Später“") && alone.contains("bleiben"));
    let [_, with] = text(&ask_section_deletion("Später", true));
    assert!(with.contains("„Später“ und alle Aufgaben darin"));

    for question in [
        ask_label_deletion("Rot"),
        ask_marker_deletion("Rot"),
        ask_signature_deletion("Rot"),
    ] {
        assert!(text(&question)[1].contains("„Rot“"));
    }
}
