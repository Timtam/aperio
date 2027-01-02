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

/// Task lists that take everything and note what they were sent.
pub(super) struct Lists {
    lists: Vec<TaskList>,
    sent: Mutex<Vec<(&'static str, Task)>>,
}

impl Lists {
    /// Served by the account `kind`; `read_only` where nothing may be written.
    pub(super) fn at(host: &Opened, kind: &str, lists: &[&str], read_only: bool) -> Arc<Self> {
        let list = |id: &&str| json!({ "id": id, "name": id, "read_only": read_only });
        let named: Vec<Value> = lists.iter().map(list).collect();
        let adapter = Arc::new(Self {
            lists: serde_json::from_value(json!(named)).unwrap(),
            sent: Mutex::default(),
        });
        serve(host, kind, kind, lists, Arc::clone(&adapter) as _);
        host.cache.replace_task_lists(kind, &adapter.lists).unwrap();
        adapter
    }

    /// What was sent since the last look: which call, the title and the planned time.
    fn sent(&self) -> Vec<(&'static str, String, Option<String>)> {
        let sent = std::mem::take(&mut *self.sent.lock().unwrap());
        let time = |task: &Task| task.scheduled_time.map(|at| at.format("%H:%M").to_string());
        sent.into_iter()
            .map(|(call, task)| (call, task.title.clone(), time(&task)))
            .collect()
    }
}

#[async_trait::async_trait]
impl TasksFeature for Lists {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(self.lists.clone())
    }
    async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
        Ok(Vec::new())
    }
    async fn create_task(&self, list_id: &str, new: NewTask) -> cal_core::Result<Task> {
        let mut task = created_there(list_id, new.clone());
        task.scheduled_date = new.scheduled_date;
        task.scheduled_time = new.scheduled_time;
        self.sent.lock().unwrap().push(("create", task.clone()));
        Ok(task)
    }
    async fn update_task(&self, task: Task) -> cal_core::Result<Task> {
        self.sent.lock().unwrap().push(("update", task.clone()));
        Ok(task)
    }
    async fn delete_task(&self, item: &cal_core::ItemRef) -> cal_core::Result<()> {
        let gone = serde_json::from_value(a_task(&item.id, "")).unwrap();
        self.sent.lock().unwrap().push(("delete", gone));
        Ok(())
    }
    async fn delete_section(&self, _: &str, _: &str) -> cal_core::Result<()> {
        Ok(())
    }
}

/// The answer to "are you sure".
const SURE: &[(&str, &str)] = &[("sure", "yes")];

/// What a call that may ask first answers to `answers`; with `go` it is to be done.
fn answer(
    host: &Opened,
    call: &str,
    what: &str,
    payload: &Value,
    answers: &[(&str, &str)],
    go: bool,
) -> Value {
    let answers: std::collections::BTreeMap<_, _> = answers.iter().copied().collect();
    let said = json!({ "answers": answers, "go": go });
    host.ask(call, json!({ what: payload, "said": said }))
        .unwrap()
}

/// What became of it, once nothing was left to ask.
fn go(host: &Opened, call: &str, what: &str, payload: Value, answers: &[(&str, &str)]) -> Value {
    let done = answer(host, call, what, &payload, answers, true);
    assert_eq!(done["step"], "done", "{call}: {done}");
    done
}

pub(super) fn make_list(host: &Opened, name: &str) -> String {
    make(host, "tasks", name)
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
        "server",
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
        serve(&host, "acc-v", "board", &["V1"], Arc::clone(&target) as _);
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
        let left = go(&host, "delete_task", "deletion", deletion_of(&task), SURE);
        assert_eq!(left["stands"], "nothing", "{left}");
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
    let task = a_task("t-1", "L9");
    let task = json!({ "task": task, "before": task, "by": "you" });
    for (call, arguments, words) in [
        (
            "get_events",
            covering_range("K9"),
            "calendar 'K9' is not routable",
        ),
        ("update_task", task, "task list 'L9' is not routable"),
        (
            "get_contacts",
            json!({ "list_id": "C9" }),
            "contact list 'C9' is not routable",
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

/// The titles and hints of what is offered while `title` is typed.
fn offered(host: &Opened, call: &str, title: &str) -> Vec<(String, Value)> {
    let offers = host.ask(call, json!({ "title": title })).unwrap();
    let offers = offers.as_array().unwrap().iter();
    offers
        .map(|offer| {
            let title = offer["item"]["title"].as_str().unwrap();
            (title.to_owned(), offer["hint"].clone())
        })
        .collect()
}

#[test]
fn what_was_written_before_is_offered_with_where_it_is() {
    let (_dir, host) = open_host();
    let list = make_list(&host, "Work");
    make_task(&host, &list, "Quarterly planning");
    let calendar = make_calendar(&host);
    for title in ["Planning offsite", "The quarterly plan"] {
        let event = new_event(&calendar, title);
        host.ask("create_event", json!({ "request": event }))
            .unwrap();
    }
    let events = offered(&host, "earlier_events", "planning");
    let of_calendar = json!([{ "words": "Cal" }]);
    assert_eq!(events, [("Planning offsite".to_owned(), of_calendar)]);
    let tasks = offered(&host, "earlier_tasks", "planning");
    let of_list = json!([{ "words": "Work" }]);
    assert_eq!(tasks, [("Quarterly planning".to_owned(), of_list)]);
    for call in ["earlier_events", "earlier_tasks"] {
        assert!(offered(&host, call, "p").is_empty());
    }
}

/// A search finds two hundred at most, and those that are done can be more.
#[test]
fn a_task_still_to_do_is_offered_however_many_are_done() {
    let (_dir, host) = open_host();
    serve(&host, "acc-x", "server", &["L1"], Arc::new(BusyDeletes));
    let mut rows: Vec<Task> = Vec::new();
    for at in 0..250 {
        let mut done = a_task(&format!("t{at}"), "L1");
        done["title"] = json!("Bericht");
        done["status"] = json!("completed");
        rows.push(serde_json::from_value(done).unwrap());
    }
    let mut live = a_task("live", "L1");
    live["title"] = json!("Bericht für den Vorstand schreiben");
    rows.push(serde_json::from_value(live).unwrap());
    host.cache.replace_list_tasks("acc-x", "L1", &rows).unwrap();

    let offers = offered(&host, "earlier_tasks", "bericht");
    let titles: Vec<_> = offers.iter().map(|(title, _)| &**title).collect();
    assert_eq!(titles, ["Bericht", "Bericht für den Vorstand schreiben"]);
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

/// Deleting asks first, and only the answer together with the word to go deletes.
#[test]
fn a_task_is_deleted_once_you_said_so() {
    let (_dir, host) = open_host();
    let list = make_list(&host, "Inbox");
    let deletion = deletion_of(&make_task(&host, &list, "Milch"));
    let step = |answers, go| answer(&host, "delete_task", "deletion", &deletion, answers, go);

    let asked = step(&[], false);
    assert_eq!(asked["step"], "ask", "{asked}");
    assert_eq!(asked["id"], "sure");
    // Without the answer it is asked again, whatever else is said.
    assert_eq!(step(&[], true)["step"], "ask");
    assert_eq!(step(SURE, false)["step"], "ready");
    assert_eq!(tasks_in(&host, &list).as_array().unwrap().len(), 1);

    let done = step(SURE, true);
    assert_eq!(
        (&done["step"], &done["stands"], &done["task"]),
        (&json!("done"), &json!("whole"), &Value::Null)
    );
    assert_eq!(done["said"][0]["key"], "actions.deleted");
    assert_eq!(tasks_in(&host, &list), json!([]));
}

/// A task of a list that only shows is not deleted, and nothing is asked about it.
#[test]
fn a_task_of_a_list_only_to_read_stays() {
    let (_dir, host) = open_host();
    let shared = Lists::at(&host, "board", &["T1"], true);
    let deletion = deletion_of(&a_task("t-1", "T1"));
    for (answers, go) in [(&[][..], false), (SURE, true)] {
        let refused = answer(&host, "delete_task", "deletion", &deletion, answers, go);
        assert_eq!(refused["step"], "refused", "{refused}");
        let why = &refused["why"][0]["key"];
        assert_eq!(why, "views.readOnlyTaskList.deleteRefused");
    }
    assert_eq!(shared.sent(), []);
}

/// Nor is it changed, or taken away by its editor. A copy of it can be made elsewhere.
#[test]
fn a_task_of_a_list_only_to_read_takes_no_change() {
    let (_dir, host) = open_host();
    let shared = Lists::at(&host, "board", &["T1"], true);
    let inbox = make_list(&host, "Inbox");
    let (task, today) = (a_task("t-1", "T1"), "2026-06-01");
    let target = json!({ "list_id": inbox, "section_id": null });
    for (call, what, payload) in [
        (
            "change_task_status",
            "change",
            json!({ "task": task, "status": "completed", "today": today }),
        ),
        (
            "change_task",
            "change",
            json!({ "task": task, "today": today, "change": "priority", "to": "high" }),
        ),
        (
            "create_subtask",
            "subtask",
            json!({ "parent": task, "title": "Milch", "today": today }),
        ),
    ] {
        let done = host.ask(call, json!({ what: payload })).unwrap();
        assert_eq!(done["stands"], "nothing", "{call}: {done}");
        assert_eq!(
            done["said"][0]["key"],
            "views.readOnlyTaskList.changeRefused"
        );
    }
    let family = json!({ "task": task, "target": target });
    let mut elsewhere = task.clone();
    elsewhere["list_id"] = json!(inbox);
    let save = |edited: &Value| to_save(edited, Some(&task));
    for (call, what, payload) in [
        ("move_family", "family", family.clone()),
        ("copy_task", "copy", json!({ "task": task })),
        ("save_task", "save", save(&task)),
        ("save_task", "save", save(&elsewhere)),
    ] {
        let refused = answer(&host, call, what, &payload, &[], true);
        assert_eq!(refused["stands"], "nothing", "{call}: {refused}");
        assert_eq!(
            refused["said"][0]["key"],
            "views.readOnlyTaskList.changeRefused"
        );
    }
    assert_eq!(shared.sent(), []);
    assert_eq!(tasks_in(&host, &inbox), json!([]));
    let copied = go(&host, "copy_task", "copy", family, &[]);
    assert_eq!(copied["stands"], "whole", "{copied}");
    assert_eq!(tasks_in(&host, &inbox).as_array().unwrap().len(), 1);
}

/// `edited` as an editor has it: a change of `task`, or a new one.
fn to_save(edited: &Value, task: Option<&Value>) -> Value {
    let on = cal_core::task_form::TaskFormOn::Task {
        task: serde_json::from_value(edited.clone()).unwrap(),
    };
    let form = cal_core::task_form::task_form(on);
    json!({ "form": form, "task": task, "subtasks": [], "today": "2026-06-01" })
}

/// A tick on the widget, handed over once more under the same id.
#[test]
fn a_tick_is_known_by_its_id() {
    let (_dir, host) = open_host();
    let list = make_list(&host, "Home");
    host.ask(
        "set_user_pref",
        json!({ "key": "tasks.checkoffMode", "value": "cycle" }),
    )
    .unwrap();
    let mut task = make_task(&host, &list, "Milch");
    for (tick, status) in [
        ("tick-1", "in_progress"),
        ("tick-1", "in_progress"),
        ("tick-2", "completed"),
    ] {
        let change =
            json!({ "task": task, "today": "2026-06-01", "by": "widget", "request": tick });
        host.ask("change_task_status", json!({ "change": change }))
            .unwrap();
        task = tasks_in(&host, &list)[0].clone();
        assert_eq!(task["status"], status, "{tick}");
    }
}

/// Nothing is made that could not be found again, and the reason is said.
#[test]
fn a_task_needs_a_title_and_a_list() {
    let (_dir, host) = open_host();
    let inbox = make_list(&host, "Inbox");
    let add = |list: &str, title: &str| {
        let new = json!({ "list_id": list, "title": title, "day": null, "today": "2026-06-01" });
        go(&host, "add_task", "new", new, &[])
    };
    let mut nameless = a_task("t-1", &inbox);
    nameless["title"] = json!("  ");
    let no_title = "dialogs.task.titleRequired";
    for (done, why) in [
        (add(&inbox, " "), no_title),
        (add("", "Milch"), "dialogs.task.listRequired"),
        (
            go(&host, "save_task", "save", to_save(&nameless, None), &[]),
            no_title,
        ),
    ] {
        assert_eq!(done["stands"], "nothing", "{done}");
        assert_eq!(done["said"][0]["key"], why);
    }
    assert_eq!(tasks_in(&host, &inbox), json!([]));
    let added = add(&inbox, " Milch ");
    assert_eq!(added["said"][0]["key"], "actions.added");
    assert_eq!(tasks_in(&host, &inbox)[0]["title"], "Milch");
}

/// A list that keeps whole days would drop a time and say nothing: you are asked before,
/// however the task comes there, and it goes without its times only then.
#[test]
fn a_time_goes_nowhere_it_would_be_lost_without_a_question() {
    const WITHOUT: &[(&str, &str)] = &[("lost", "without")];
    let (_dir, host) = open_host();
    let days = Lists::at(&host, "suite", &["G1"], false);
    let inbox = make_list(&host, "Inbox");
    let mut timed = new_task("Zahnarzt");
    timed["scheduled_date"] = json!("2026-06-15");
    timed["scheduled_time"] = json!("09:00:00");
    let made = json!({ "list_id": inbox, "task": timed, "asked": { "by": "you" } });
    let made = host.ask("create_task", made).unwrap();
    let mut there = made.clone();
    there["list_id"] = json!("G1");
    let today = "2026-06-01";
    let target = json!({ "list_id": "G1", "section_id": null });
    for (call, what, payload) in [
        ("save_task", "save", to_save(&there, None)),
        (
            "copy_task",
            "copy",
            json!({ "task": made, "target": target }),
        ),
        ("save_task", "save", to_save(&there, Some(&made))),
    ] {
        let asked = answer(&host, call, what, &payload, &[], false);
        assert_eq!(
            (&asked["step"], &asked["id"]),
            (&json!("ask"), &json!("lost"))
        );
        assert_eq!(days.sent(), [], "{call}");
        let done = go(&host, call, what, payload, WITHOUT);
        assert_eq!(done["stands"], "whole", "{call}: {done}");
        let sent = days.sent();
        assert_eq!(sent, [("create", "Zahnarzt".into(), None)], "{call}");
    }
    // Without a time there is nothing to ask.
    let plain = json!({ "list_id": "G1", "title": "Milch", "day": null, "today": today });
    go(&host, "add_task", "new", plain, &[]);
    // Dropped on an hour it takes the day, and that is said.
    let mut task = a_task("t-1", "G1");
    task["scheduled_date"] = json!("2026-06-14");
    let change = json!({
        "task": task, "today": today,
        "change": "put_on_time", "day": "2026-06-15", "minute": 600
    });
    days.sent();
    let done = host
        .ask("change_task", json!({ "change": change }))
        .unwrap();
    assert_eq!(done["said"][0]["key"], "actions.taskPlannedDayOnly");
    assert_eq!(days.sent(), [("update", "Einkaufen".into(), None)]);
}

/// A repeat nobody here can read stays with its task, also where that is copied beside itself.
#[test]
fn a_duplicate_does_not_lose_its_repeat_without_a_question() {
    let (_dir, host) = open_host();
    let lists = Lists::at(&host, "suite", &["G1"], false);
    let mut pill = a_task("t-1", "G1");
    let plain = go(&host, "copy_task", "copy", json!({ "task": pill }), &[]);
    assert_eq!(plain["stands"], "whole", "{plain}");
    lists.sent();
    pill["unread_repeat"] = json!({ "as": "rule", "rrule": "FREQ=HOURLY" });
    let copy = json!({ "task": pill });
    let asked = answer(&host, "copy_task", "copy", &copy, &[], false);
    assert_eq!(asked["id"], "lost", "{asked}");
    assert_eq!(lists.sent(), []);
    let done = go(&host, "copy_task", "copy", copy, &[("lost", "without")]);
    assert_eq!(done["stands"], "whole", "{done}");
    assert_eq!(lists.sent(), [("create", "Einkaufen".into(), None)]);
}

/// The device repeats its reminders itself: deleting one asks whether it is this turn or
/// all of them, and this turn alone moves it on to the next.
#[test]
fn a_reminder_the_device_repeats_is_asked_about_by_its_turns() {
    let (_dir, host) = open_host();
    let kind = host_core::builtin_adapters::device_calendar_kind();
    let device = Lists::at(&host, kind, &["R1"], false);
    let mut task = a_task("r-1", "R1");
    task["scheduled_date"] = json!("2026-06-15");
    task["recurrence"] = json!({
        "frequency": "daily", "interval": 1, "day_of_week": null, "day_of_month": null,
        "end": null
    });
    let deletion = deletion_of(&task);
    let asked = answer(&host, "delete_task", "deletion", &deletion, &[], false);
    assert_eq!(asked["id"], "turns", "{asked}");

    let this = [("turns", "this")];
    let done = go(&host, "delete_task", "deletion", deletion.clone(), &this);
    assert_eq!(done["said"][0]["key"], "dialogs.taskDeleteScope.skipped");
    assert_eq!(done["task"]["scheduled_date"], "2026-06-16");
    assert_eq!(device.sent(), [("update", "Einkaufen".into(), None)]);

    let all = [("turns", "all")];
    let done = go(&host, "delete_task", "deletion", deletion, &all);
    assert_eq!(done["said"][0]["key"], "dialogs.taskDeleteScope.deleted");
    assert_eq!(device.sent(), [("delete", "Einkaufen".into(), None)]);
}
