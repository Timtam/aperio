use cal_core::{ItemRef, NewTask, Task, TaskList, TaskUser, TasksFeature};
use chrono::{Duration, Utc};
use tokio::sync::Semaphore;

use super::*;

/// Aperio's own calendars and lists, with an hour that is on in each calendar and a task
/// for today in the list.
fn a_day(host: &Opened) -> [String; 2] {
    let now = Utc::now();
    let calendars = ["Shown", "Hidden"].map(|name| {
        let calendar = id_of(
            &host
                .ask("create_calendar", json!({ "name": name }))
                .unwrap(),
        );
        let mut event = new_event(&calendar, name);
        event["start"] = json!(now - Duration::minutes(30));
        event["end"] = json!(now + Duration::minutes(30));
        events::create(host, event);
        calendar
    });
    let list = id_of(
        &host
            .ask("create_task_list", json!({ "name": "List" }))
            .unwrap(),
    );
    let mut task = tasks::new_task("Task");
    task["scheduled_date"] = json!(now.date_naive());
    let task = json!({ "list_id": list, "task": task, "asked": { "by": "you" } });
    host.ask("create_task", task).unwrap();
    calendars
}

#[test]
fn what_comes_next_leaves_out_the_calendars_hidden_here() {
    let (_dir, host) = open_host();
    let [_, hidden] = a_day(&host);
    let titles = |limit: usize| {
        let asked = json!({
            "days": 7,
            "limit": limit,
            "device": "UTC",
            "language": "de",
        });
        let upcoming = host.ask("upcoming_items", asked).unwrap();
        let items = upcoming["items"].as_array().unwrap();
        let title = |item: &Value| item["title"].as_str().unwrap().to_owned();
        items.iter().map(title).collect::<Vec<_>>()
    };
    assert_eq!(titles(9), ["Hidden", "Shown", "Task"]);
    hide(&host, "calendars", &hidden);
    assert_eq!(titles(9), ["Shown", "Task"]);
    assert_eq!(titles(1), ["Shown"]);
}

#[test]
fn what_is_left_today_counts_every_calendar_and_list() {
    let (_dir, host) = open_host();
    a_day(&host);
    let left = host.ask("left_today", json!({ "device": "UTC" })).unwrap();
    assert_eq!(left, json!(3));
}

/// The titles the days from the 14th to the 16th of June 2026 show of `lists`, in order.
fn titles_of(host: &Opened, lists: &[&str]) -> Vec<String> {
    let asked = json!({
        "calendar_ids": [], "list_ids": lists, "device": "Europe/Berlin", "language": "de",
        "start": "2026-06-13T22:00:00Z", "end": "2026-06-16T21:59:59Z",
    });
    let window = host.ask("calendar_window", asked).unwrap();
    let days = window["days"].as_array().unwrap().iter();
    let rows = days.flat_map(|day| day["tasks"].as_array().unwrap());
    let title = |row: &Value| {
        let at = usize::try_from(row["task"].as_u64().unwrap()).unwrap();
        window["tasks"][at]["task"]["title"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    rows.map(title).collect()
}

/// As you set them: in the order of their priority, and the finished ones of the lists
/// that keep them.
#[test]
fn the_days_hold_the_tasks_of_the_lists_asked_for() {
    let (_dir, host) = open_host();
    let list = |name: &str| {
        let list = host.ask("create_task_list", json!({ "name": name }));
        id_of(&list.unwrap())
    };
    let [home, work] = ["Home", "Work"].map(list);
    let make = |list: &str, title: &str, priority: &str| {
        let mut task = tasks::new_task(title);
        task["scheduled_date"] = json!("2026-06-15");
        task["priority"] = json!(priority);
        let task = json!({ "list_id": list, "task": task, "asked": { "by": "you" } });
        host.ask("create_task", task).unwrap()
    };
    make(&work, "Bericht", "medium");
    make(&home, "Post", "medium");
    make(&home, "Wäsche", "high");
    let before = make(&home, "Müll", "medium");
    let mut done = before.clone();
    done["status"] = json!("completed");
    let done = json!({ "task": done, "before": before, "by": "you" });
    host.ask("update_task", done).unwrap();

    assert_eq!(titles_of(&host, &[&home]), ["Wäsche", "Post"]);
    assert_eq!(titles_of(&host, &[]), Vec::<String>::new());
    let shown = json!({ "listId": home, "shown": true });
    let change = json!({ "change": { "set": "finishedInCalendar", "to": shown } });
    host.ask("set_setting", change).unwrap();
    let all = titles_of(&host, &[&home, &work]);
    assert_eq!(all, ["Wäsche", "Bericht", "Müll", "Post"]);
}

/// A shared list, whose server says who you are once it has a permit.
struct Team {
    tasks: Vec<Task>,
    says: Semaphore,
}

#[async_trait::async_trait]
impl TasksFeature for Team {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        let list = json!([{ "id": "V1", "name": "V1", "read_only": false }]);
        Ok(serde_json::from_value(list).unwrap())
    }
    async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
        Ok(self.tasks.clone())
    }
    async fn current_user(&self) -> cal_core::Result<Option<TaskUser>> {
        self.says.acquire().await.unwrap().forget();
        let me = json!({ "id": "me", "name": "Ich", "email": null });
        Ok(Some(serde_json::from_value(me).unwrap()))
    }
    async fn create_task(&self, _: &str, _: NewTask) -> cal_core::Result<Task> {
        unreachable!("only read")
    }
    async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
        unreachable!("only read")
    }
    async fn delete_task(&self, _: &ItemRef) -> cal_core::Result<()> {
        unreachable!("only read")
    }
}

/// Two accounts on one server may both have a shared list.
#[test]
fn a_list_two_accounts_have_shows_its_tasks_once() {
    let (_dir, host) = open_host();
    let mut post = a_task("Post", "V1");
    post["title"] = json!("Post");
    post["scheduled_date"] = json!("2026-06-15");
    let team = Arc::new(Team {
        tasks: vec![serde_json::from_value(post).unwrap()],
        says: Semaphore::new(9),
    });
    let lists = host.runtime.block_on(team.list_task_lists()).unwrap();
    for account in ["acc-a", "acc-b"] {
        tasks::serve(&host, account, "vikunja", &["V1"], Arc::clone(&team) as _);
        host.cache.replace_task_lists(account, &lists).unwrap();
        // Either of them may answer for the list.
        let tasks = host.cache.replace_list_tasks(account, "V1", &team.tasks);
        tasks.unwrap();
    }
    let listed = host.ask("list_task_lists", json!({})).unwrap();
    let shared = |row: &&Value| row["id"] == "V1";
    assert_eq!(listed.as_array().unwrap().iter().filter(shared).count(), 2);
    assert_eq!(titles_of(&host, &["V1"]), ["Post"]);
}

/// The days are there before the account said who you are. Once it did, they are told
/// anew, and what is somebody else's is gone.
#[test]
fn the_days_do_not_wait_for_who_you_are() {
    let (_dir, host) = open_host();
    let given = |title: &str, to: &str| -> Task {
        let mut task = a_task(title, "V1");
        task["title"] = json!(title);
        task["scheduled_date"] = json!("2026-06-15");
        task["assignees"] = json!([{ "id": to, "name": to, "email": null }]);
        serde_json::from_value(task).unwrap()
    };
    let team = Arc::new(Team {
        tasks: vec![given("Bericht", "ana"), given("Folien", "me")],
        says: Semaphore::new(0),
    });
    tasks::serve(&host, "acc-v", "vikunja", &["V1"], Arc::clone(&team) as _);
    let lists = host.runtime.block_on(team.list_task_lists()).unwrap();
    host.cache.replace_task_lists("acc-v", &lists).unwrap();
    host.cache
        .replace_list_tasks("acc-v", "V1", &team.tasks)
        .unwrap();

    assert_eq!(titles_of(&host, &["V1"]), ["Bericht", "Folien"]);
    team.says.add_permits(1);
    let long = std::time::Duration::from_secs(20);
    assert!(within(long, || titles_of(&host, &["V1"]) == ["Folien"]));
    assert!(within(long, || {
        let told = host.told("cache_updated");
        told.iter().any(|of| of["scope"] == "tasks")
    }));
}
