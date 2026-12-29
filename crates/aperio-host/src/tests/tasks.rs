use std::sync::{Arc, Mutex};

use cal_core::{Error, NewTask, Task, TaskList, TaskUser, TasksFeature};
use host_core::cache::SyncScope;

use super::*;

/// A task a provider answers a create with.
fn created_there(list_id: &str, new: NewTask) -> Task {
    let mut task: Task = serde_json::from_value(a_task("t-new", list_id)).unwrap();
    task.title = new.title;
    task.assignees = new.assignees;
    task
}

/// A task account whose lists take a create, and which turns a deletion away
/// busy.
struct BusyDeletes;

#[async_trait::async_trait]
impl TasksFeature for BusyDeletes {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(Vec::new())
    }
    async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
        Ok(Vec::new())
    }
    async fn create_task(&self, list_id: &str, new: NewTask) -> cal_core::Result<Task> {
        Ok(created_there(list_id, new))
    }
    async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
        unreachable!("a move creates at the target")
    }
    async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        Err(busy())
    }
}

/// A task account that notes whom a create names; with `turns_away`, it takes
/// the task but not its people, as a busy Vikunja does after the create stood.
#[derive(Default)]
struct TakesPeople {
    named: Mutex<Vec<TaskUser>>,
    turns_away: bool,
}

#[async_trait::async_trait]
impl TasksFeature for TakesPeople {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(Vec::new())
    }
    async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
        Ok(Vec::new())
    }
    async fn create_task(&self, list_id: &str, new: NewTask) -> cal_core::Result<Task> {
        *self.named.lock().unwrap() = new.assignees.clone();
        if !self.turns_away {
            return Ok(created_there(list_id, new));
        }
        if !new.keep_what_landed {
            return Err(partly_saved("assignees"));
        }
        let mut task = created_there(list_id, new);
        task.assignees = Vec::new();
        task.left_out = vec![cal_core::LeftOut::new(
            cal_core::TaskPart::Assignees,
            &busy(),
        )];
        Ok(task)
    }
    async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
        unreachable!("a move creates at the target")
    }
    async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        unreachable!("the original is in the local list")
    }
}

/// A provider whose writes land without a later step, and whose deletions lose
/// their answer.
struct PartlySavedTasks;

#[async_trait::async_trait]
impl TasksFeature for PartlySavedTasks {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(Vec::new())
    }
    async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
        Ok(Vec::new())
    }
    async fn create_task(&self, _: &str, _: NewTask) -> cal_core::Result<Task> {
        Err(partly_saved("assignees"))
    }
    async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
        Err(partly_saved("assignees"))
    }
    async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        Err(Error::Network("connection reset".into()))
    }
}

/// A provider nobody reaches.
pub(super) struct Unreached;

#[async_trait::async_trait]
impl TasksFeature for Unreached {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Err(Error::Network("no route".into()))
    }
    async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
        Err(Error::Network("no route".into()))
    }
    async fn create_task(&self, _: &str, _: NewTask) -> cal_core::Result<Task> {
        unreachable!("its account is stopped")
    }
    async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
        unreachable!("its account is stopped")
    }
    async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        unreachable!("its account is stopped")
    }
}

/// An account of `kind` whose tasks `adapter` serves, in the lists named.
pub(super) fn serve(
    host: &Opened,
    id: &str,
    kind: &str,
    lists: &[&str],
    adapter: Arc<dyn TasksFeature>,
) {
    let account = "INSERT INTO accounts
        (id, adapter_kind, display_name, config_json, created_at, updated_at)
        VALUES (?1, ?2, 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')";
    host.db
        .with_conn(|c| c.execute(account, [id, kind]))
        .unwrap();
    host.registry.register_host_adapter(id, None, Some(adapter));
    for list in lists {
        host.registry.note_task_list_route(list, id);
    }
}

fn make_list(host: &Opened, name: &str) -> String {
    let list = json!({ "name": name });
    id_of(&host.ask("create_task_list", list).unwrap())
}

pub(super) fn new_task(title: &str) -> Value {
    json!({
        "title": title, "description": null, "status": "open", "priority": "medium",
        "scheduled_date": null, "scheduled_time": null, "deadline_date": null,
        "deadline_time": null, "recurrence": null, "parent_id": null, "color_label": null,
        "reminders": [], "sound": null
    })
}

fn make_task(host: &Opened, list: &str, title: &str) -> Value {
    create(host, list, title).unwrap()
}

fn create(host: &Opened, list: &str, title: &str) -> Result<Value, Refused> {
    host.ask(
        "create_task",
        json!({ "list_id": list, "task": new_task(title), "asked": { "by": "you" } }),
    )
}

fn save(host: &Opened, task: &Value, before: &Value) -> Result<Value, Refused> {
    host.ask(
        "update_task",
        json!({ "task": task, "before": before, "by": "you" }),
    )
}

fn tasks_in(host: &Opened, list: &str) -> Value {
    host.ask("get_tasks", json!({ "list_id": list })).unwrap()
}

/// A move whose source a busy provider did not delete stands: never an error,
/// which would invite moving again. It names the list the original is still in,
/// and Aperio deletes it there later.
#[test]
fn a_move_whose_source_delete_is_busy_deletes_the_original_later() {
    let (_dir, host) = open_host();
    serve(
        &host,
        "acc-x",
        "caldav",
        &["L1", "L2"],
        Arc::new(BusyDeletes),
    );
    let original = a_task("t-old", "L1");
    let cached: Task = serde_json::from_value(original.clone()).unwrap();
    host.cache
        .replace_list_tasks("acc-x", "L1", &[cached])
        .unwrap();

    let moved = save(&host, &a_task("t-old", "L2"), &original).expect("the move stands");
    assert_eq!(moved["id"], "t-new");
    assert_eq!(moved["original_left_in"]["container"], "L1");
    assert_eq!(moved["original_left_in"]["deletion"], "waits");
    // The original still stands at the provider: its row stays, marked.
    let left = tasks_in(&host, "L1");
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(
        (&left[0]["id"], &left[0]["pending"]),
        (&json!("t-old"), &json!("deleting"))
    );
}

/// A task moved from the local list to one of a provider, with people picked
/// from there in the same save, takes them along. Where they are turned away it
/// moves all the same, and the row that comes back names what it is without.
#[test]
fn a_move_to_a_provider_carries_the_people_picked_there() {
    for turns_away in [false, true] {
        let (_dir, host) = open_host();
        let target = Arc::new(TakesPeople {
            turns_away,
            ..TakesPeople::default()
        });
        serve(&host, "acc-v", "vikunja", &["V1"], Arc::clone(&target) as _);
        let local = make_list(&host, "Inbox");
        let before = make_task(&host, &local, "Plan the trip");
        let mut task = before.clone();
        task["list_id"] = json!("V1");
        task["assignees"] = json!([{ "id": "7", "name": "Ana", "email": null }]);

        let moved = save(&host, &task, &before).unwrap();

        assert_eq!(target.named.lock().unwrap()[0].id, "7");
        assert!(row(&tasks_in(&host, &local), &id_of(&before)).is_null());
        assert_eq!(moved["id"], "t-new");
        if turns_away {
            assert_eq!(moved["assignees"], json!([]));
            assert_eq!(moved["left_out"][0]["part"], "assignees");
            assert_eq!(moved["left_out"][0]["cause"]["refusal"], "provider-busy");
        } else {
            assert_eq!(moved["assignees"][0]["name"], "Ana");
        }
    }
}

/// A create or save that failed may stand in part, the task without its people,
/// and a deletion whose answer was lost may have landed: the list is read
/// again, and a refresh under way drops what it read (decisions 273, 277).
#[test]
fn a_write_that_may_have_landed_has_its_list_read_again() {
    let (_dir, host) = open_host();
    host.registry
        .register_host_adapter("acc-x", None, Some(Arc::new(PartlySavedTasks)));
    host.registry.note_task_list_route("L1", "acc-x");
    let read_again = |what: &str, write: &dyn Fn()| {
        let generation = || {
            host.cache
                .refresh_generation("acc-x", SyncScope::Tasks, "L1")
        };
        let before = generation();
        write();
        assert!(generation() > before, "{what}");
    };
    read_again("a create", &|| {
        // It is in the list of the pending changes, which looks whether it stands.
        let kept = create(&host, "L1", "Einkaufen").expect("kept");
        assert!(!kept["pending"].is_null(), "{kept}");
    });
    let task = a_task("t-1", "L1");
    read_again("a save", &|| {
        assert!(save(&host, &task, &task).is_err());
    });
    read_again("a deletion", &|| {
        let deletion = json!({ "deletion": deletion_of(&task) });
        assert!(host.ask("delete_task", deletion).is_err());
    });
}

/// A calendar, task list or address book no adapter serves (its account went
/// while a screen was open) is not found, in one wording, whatever is asked of
/// it.
#[test]
fn a_list_no_adapter_serves_is_not_found() {
    let (_dir, host) = open_host();
    host.registry.note_calendar_route("K9", "acc-gone");
    host.registry.note_task_list_route("L9", "acc-gone");
    host.registry.note_contact_list_route("C9", "acc-gone");
    let rename = |id: &str, kind: &str| json!({ "container_id": id, "kind": kind, "name": "X" });
    let deletion = json!({ "deletion": deletion_of(&a_task("t-1", "L9")) });
    for (call, arguments, words) in [
        (
            "get_events",
            covering_range("K9"),
            "calendar 'K9' is not routable",
        ),
        ("delete_task", deletion, "task list 'L9' is not routable"),
        (
            "get_contacts",
            json!({ "list_id": "C9" }),
            "contact list 'C9' is not routable",
        ),
        (
            "rename_container",
            rename("K9", "calendar"),
            "calendar 'K9' is not routable",
        ),
        (
            "rename_container",
            rename("L9", "task_list"),
            "task list 'L9' is not routable",
        ),
    ] {
        let refused = host.ask(call, arguments).unwrap_err();
        assert_eq!(
            core_object(&refused),
            (
                "not_found",
                json!({ "class": "not_found", "detail": words })
            ),
            "{call}"
        );
    }
}

#[test]
fn a_search_finds_events_and_tasks() {
    let (_dir, host) = open_host();
    let list = make_list(&host, "Work");
    make_task(&host, &list, "Quarterly planning");
    let calendar = make_calendar(&host);
    let event = new_event(&calendar, "Planning offsite");
    host.ask("create_event", json!({ "request": event }))
        .unwrap();

    let found = |query: &str| {
        let found = host.ask("search", json!({ "query": query })).unwrap();
        let titles = |of: &str| -> Vec<String> {
            let rows = found[of].as_array().unwrap().iter();
            rows.map(|row| row["title"].as_str().unwrap().to_string())
                .collect()
        };
        (titles("tasks"), titles("events"))
    };
    let (tasks, events) = found("planning");
    assert_eq!(tasks, ["Quarterly planning"]);
    assert_eq!(events, ["Planning offsite"]);
    assert_eq!(found("zzznomatch"), (vec![], vec![]));
}

/// A list says which account it is of and what its tasks can have, for a
/// screen to offer no more than that.
#[test]
fn a_task_list_says_what_it_can() {
    let (_dir, host) = open_host();
    let id = make_list(&host, "Mine");
    let lists = host.ask("list_task_lists", json!({})).unwrap();
    let list = row(&lists, &id);
    assert_eq!(list["account_id"], "local");
    for can in [
        "sections",
        "manageable_sections",
        "nested_projects",
        "task_recurrence",
    ] {
        assert_eq!(list["task_capabilities"][can], true, "{can}: {list}");
    }
}

#[test]
fn a_task_is_changed_where_it_is_and_moved_between_local_lists() {
    let (_dir, host) = open_host();
    let (a, b) = (make_list(&host, "A"), make_list(&host, "B"));
    let before = make_task(&host, &a, "Old");
    let id = id_of(&before);
    let mut task = before.clone();
    task["title"] = json!("Renamed");
    let renamed = save(&host, &task, &before).unwrap();
    let read = || host.ask("get_task_by_id", json!({ "id": id })).unwrap();
    assert_eq!(read()["title"], "Renamed");

    let mut moved = renamed.clone();
    moved["list_id"] = json!(b);
    save(&host, &moved, &renamed).unwrap();
    assert!(row(&tasks_in(&host, &a), &id).is_null());
    assert_eq!(row(&tasks_in(&host, &b), &id)["title"], "Renamed");

    let gone = host.ask("get_task_by_id", json!({ "id": "nope" }));
    assert_eq!(gone, Ok(Value::Null));
}

/// A task that becomes one repeating from the backlog gets a series id (DESIGN
/// §9.12): without one, each device would add the next turn once more.
#[test]
fn a_task_that_starts_to_repeat_gets_a_series() {
    let (_dir, host) = open_host();
    let list = make_list(&host, "S");
    let before = make_task(&host, &list, "Plain");
    assert!(before["series_id"].is_null());
    let mut task = before.clone();
    task["recurrence"] = json!({
        "frequency": "daily", "interval": 1, "day_of_week": null, "day_of_month": null,
        "end": null, "placement": "backlog"
    });
    save(&host, &task, &before).unwrap();
    let read = host
        .ask("get_task_by_id", json!({ "id": before["id"] }))
        .unwrap();
    assert!(read["series_id"].is_string(), "{read}");
}
