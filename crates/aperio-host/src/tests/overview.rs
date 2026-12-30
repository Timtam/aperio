use cal_core::{ItemRef, NewTask, Task, TaskList, TaskUser, TasksFeature};
use chrono::{Duration, Utc};
use tokio::sync::Semaphore;

use super::*;

/// Aperio's own calendars and lists, with an hour that is on in each calendar and a task
/// for the day `in_days` from today in the list.
fn a_day(host: &Opened, in_days: i64) -> [String; 2] {
    let now = Utc::now();
    let calendars = ["Shown", "Hidden"].map(|name| {
        let calendar = make(host, "calendars", name);
        let mut event = new_event(&calendar, name);
        event["start"] = json!(now - Duration::minutes(30));
        event["end"] = json!(now + Duration::minutes(30));
        events::create(host, event);
        calendar
    });
    let list = make(host, "tasks", "List");
    let mut task = tasks::new_task("Task");
    task["scheduled_date"] = json!((now + Duration::days(in_days)).date_naive());
    let task = json!({ "list_id": list, "task": task, "asked": { "by": "you" } });
    host.ask("create_task", task).unwrap();
    calendars
}

#[test]
fn what_comes_next_leaves_out_the_calendars_hidden_here() {
    let (_dir, host) = open_host();
    // Tomorrow's: the hour that is on may end after midnight, and so after a task of today.
    let [_, hidden] = a_day(&host, 1);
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
    a_day(&host, 0);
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
    let [home, work] = ["Home", "Work"].map(|name| make(&host, "tasks", name));
    let create = |list: &str, title: &str, priority: &str| {
        let mut task = tasks::new_task(title);
        task["scheduled_date"] = json!("2026-06-15");
        task["priority"] = json!(priority);
        let task = json!({ "list_id": list, "task": task, "asked": { "by": "you" } });
        host.ask("create_task", task).unwrap()
    };
    create(&work, "Bericht", "medium");
    create(&home, "Post", "medium");
    create(&home, "Wäsche", "high");
    let before = create(&home, "Müll", "medium");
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

/// A server that says who you are, and nothing else.
struct Says(&'static str);

#[async_trait::async_trait]
impl TasksFeature for Says {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        unreachable!("the lists are there")
    }
    async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
        unreachable!("only its person is asked for")
    }
    async fn current_user(&self) -> cal_core::Result<Option<TaskUser>> {
        let me = json!({ "id": self.0, "name": self.0, "email": null });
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

/// A view may ask before anybody listed anything since the start. A list that two accounts
/// have goes by the one that serves it, and what an editor found out is told to the views.
#[test]
fn who_you_are_in_every_list_is_known_from_the_start() {
    let (_dir, host) = open_host();
    let list = |id: &str| json!({ "id": id, "name": id, "read_only": false });
    for (account, own) in [("acc-a", "z5"), ("acc-b", "B2")] {
        tasks::serve(&host, account, "vikunja", &[], Arc::new(Says(account)));
        let lists = json!([list("shared"), list(own)]);
        let lists: Vec<TaskList> = serde_json::from_value(lists).unwrap();
        host.cache.replace_task_lists(account, &lists).unwrap();
    }
    let people = || {
        let people = host.ask("own_people", json!({})).unwrap();
        let mut who: Vec<_> = people.as_object().unwrap().iter().collect::<Vec<_>>();
        who.sort_by_key(|(list, _)| *list);
        let who = who.into_iter();
        who.map(|(list, me)| format!("{list} {}", me["id"].as_str().unwrap()))
            .collect::<Vec<_>>()
    };
    assert!(people().is_empty(), "nobody is waited for");
    let long = std::time::Duration::from_secs(20);
    assert!(within(long, || people().len() == 3));
    for serves in ["acc-a", "acc-b"] {
        host.registry.note_task_list_route("shared", serves);
        let shared = format!("shared {serves}");
        assert_eq!(people(), ["B2 acc-b", &shared, "z5 acc-a"]);
    }

    // At another account now, the editor is the first to hear of it.
    host.registry.note_task_list_route("z5", "acc-a");
    let other = json!({ "id": "9", "name": "9", "email": null });
    let other: TaskUser = serde_json::from_value(other).unwrap();
    host.cache.note_person("acc-a", Some(&other)).unwrap();
    let opened = || {
        let me = host.ask("task_current_user", json!({ "list_id": "z5" }));
        assert_eq!(me.unwrap()["id"], "acc-a");
        // What the views asked behind their answers is told of the first list by its id.
        let told = host.told("cache_updated").into_iter();
        let here = told.filter(|of| of["container_id"] == "z5");
        here.map(|of| of["scope"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(opened(), ["tasks"]);
    assert!(opened().is_empty(), "that is no news");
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
