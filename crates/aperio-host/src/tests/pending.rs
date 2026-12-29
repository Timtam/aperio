//! The changes that wait for their provider, as a frontend is told of them.

use cal_core::message::spoken::say;

use super::tasks::{serve, Unreached};
use super::*;

/// A change its provider turned away, of which nobody was told yet.
fn turned_away(host: &Opened, id: &str, account: &str) {
    let refused = "INSERT INTO write_operations
        (id, account_id, kind, state, list_id, item_id, title, version, base_json,
         fields_json, queued, announced, created_at_ms, changed_at_ms)
        VALUES (?1, ?2, 'edit_task', 'refused', 'l', 't', 'T', 1, '{}', '[]', 1, 0, 0, 0)";
    let kept = host.db.with_conn(|c| c.execute(refused, [id, account]));
    assert_eq!(kept.unwrap(), 1);
}

/// What was news, asked for as the apps do.
fn news(host: &Opened) -> Value {
    host.ask("pending_news", json!({ "device": null, "requested": [] }))
        .unwrap()
}

/// A message, as a German reads it.
fn spoken(message: &Value) -> String {
    say("de", &serde_json::from_value(message.clone()).unwrap())
}

/// The list, by the clock of Greenwich.
fn listed(host: &Opened) -> Value {
    host.ask("pending_changes", json!({ "device": null, "lang": "de" }))
        .unwrap()
}

/// With nothing to send, an app that was just left does not wait.
#[test]
fn what_is_left_of_the_pending_changes_is_said_at_once() {
    let (_dir, host) = open_host();
    let nothing = json!({
        "waiting": [], "questions": [], "failed": [], "signIn": [], "goesNow": false,
        "forYou": []
    });
    let began = Instant::now();
    let sent = host.ask("send_pending_within", json!({ "within_ms": 60_000 }));
    assert_eq!(sent, Ok(nothing));
    assert!(began.elapsed() < Duration::from_secs(30));
    turned_away(&host, "op", "acc");
    let left = host.ask("pending_left", json!({})).unwrap();
    assert_eq!(left["failed"], json!(["op"]));
    assert_eq!(spoken(&left["forYou"]), "1 Änderung ist fehlgeschlagen.");
}

/// What had not arrived at an account that goes is given up, so the list of
/// the pending changes is another one then: here and through sync.
#[test]
fn the_pending_changes_are_told_when_an_account_goes() {
    let (_dir, host) = open_host();
    let told = || host.told("pending_changes").len();
    for here in [true, false] {
        let account_id = with_tasks(&host, "Tasks");
        // Its first read has what waits there go along.
        assert!(read_through(&host, &[&account_id]));
        assert_eq!(told(), 0);
        turned_away(&host, &account_id, &account_id);
        // Told of before.
        news(&host);
        told();
        if here {
            host.ask("delete_account", json!({ "id": account_id }))
                .unwrap();
        } else {
            AccountsRepo::new(&host.db.shared())
                .delete(&account_id)
                .unwrap();
            host.register_synced_accounts();
        }
        assert_eq!(told(), 1);
        news(&host);
        host.register_synced_accounts();
        assert_eq!(told(), 0, "nothing else went");
    }
}

/// A task made in a list whose account you stopped, with its section and its colour label;
/// its id among the pending changes.
fn waiting(host: &Opened) -> String {
    serve(host, "acc-v", "vikunja", &["V1"], Arc::new(Unreached));
    let stop = json!({ "account_id": "acc-v", "paused": true });
    host.ask("pause_pending_changes", stop).unwrap();
    let label = json!({ "name": "Rot", "hex": "#e53935" });
    let label = id_of(&host.ask("create_color_label", label).unwrap());
    let mut task = super::tasks::new_task("Milch");
    task["color_label"] = json!(label);
    let made = json!({ "list_id": "V1", "task": task, "asked": { "by": "you" } });
    let made = host.ask("create_task", made).unwrap();
    assert!(!made["pending"].is_null(), "{made}");
    id_of(&listed(host)["groups"][0]["entries"][0])
}

/// Everything in the list is named and in words: the account, the item, what was given it.
#[test]
fn a_change_is_told_with_the_names_of_what_it_names() {
    let (_dir, host) = open_host();
    let nothing = listed(&host);
    assert_eq!(
        (&nothing["groups"], &nothing["status"]),
        (&json!([]), &json!([]))
    );
    let id = waiting(&host);

    let list = listed(&host);
    let (group, account) = (&list["groups"][0], &list["accounts"][0]);
    assert_eq!(
        (&group["account_id"], &group["name"]),
        (&json!("acc-v"), &json!("Work"))
    );
    assert_eq!(
        (&account["name"], &account["paused"]),
        (&json!("Work"), &json!(true))
    );
    let entry = &group["entries"][0];
    assert_eq!(
        (&entry["id"], &entry["state"]),
        (&json!(id), &json!("waiting"))
    );
    assert_eq!(spoken(&entry["title"]), "Milch");
    assert_eq!(
        spoken(&entry["standing"]),
        "Noch nicht gesendet, weil du dieses Konto pausiert hast."
    );
    let parts: Vec<_> = entry["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(spoken)
        .collect();
    assert!(parts.iter().any(|part| part.contains("Rot")), "{parts:?}");
    assert_eq!(
        spoken(&list["status"]),
        "1 Änderung steht aus."
    );
}

/// A button answers in words what became of it, also where the change is not there any more.
#[test]
fn what_is_done_with_a_change_is_answered_in_words() {
    let (_dir, host) = open_host();
    let id = waiting(&host);
    let change = json!({ "id": id, "device": null });
    let decide = json!({ "id": id, "keep_mine": true, "device": null });

    // It asks nothing, so there is nothing to decide.
    let stands = host.ask("decide_pending_change", decide.clone()).unwrap();
    assert_eq!(
        spoken(&stands),
        "Noch nicht gesendet, weil du dieses Konto pausiert hast."
    );
    let question = json!({ "account_id": "acc-v" });
    let question = host.ask("account_removal_question", question).unwrap();
    let question = spoken(&question);
    assert!(
        question.contains("„Work“") && question.contains("1 Änderung"),
        "{question}"
    );

    let dropped = host.ask("discard_pending_change", change.clone()).unwrap();
    assert_eq!(spoken(&dropped), "Änderung verworfen.");
    assert_eq!(listed(&host)["groups"], json!([]));
    let gone = "Diese Änderung steht nicht mehr aus.";
    for (call, arguments) in [
        ("discard_pending_change", &change),
        ("decide_pending_change", &decide),
    ] {
        assert_eq!(
            spoken(&host.ask(call, arguments.clone()).unwrap()),
            gone,
            "{call}"
        );
    }
    let tried = host.ask("retry_pending_change", change).unwrap();
    assert_eq!(
        (&tried["state"], spoken(&tried["said"]).as_str()),
        (&Value::Null, gone)
    );
}

/// What was asked for elsewhere and turned away is told apart, for whoever asked for it.
#[test]
fn news_of_a_request_are_told_apart() {
    let (_dir, host) = open_host();
    turned_away(&host, "op", "acc");
    let requested = json!([{ "item": "t", "of": "task" }, { "item": "other", "of": "event" }]);
    let told = json!({ "device": null, "requested": requested });
    let told = host.ask("pending_news", told).unwrap();
    assert_eq!(told["requests_over"], json!(["t"]), "{told}");
    assert_eq!(news(&host)["said"], json!([]), "each is told once");
}
