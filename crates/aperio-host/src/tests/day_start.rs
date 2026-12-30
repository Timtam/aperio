use std::sync::atomic::{AtomicUsize, Ordering};

use cal_core::message::{spoken::say, Message};
use cal_core::{Error, NewTask, Task, TaskList, TasksFeature};
use chrono::{DateTime, Duration, NaiveDate, Utc};

use super::*;

fn today() -> NaiveDate {
    Utc::now().date_naive()
}

/// A list with a task that was planned for yesterday.
fn with_one_left_over(host: &Opened) {
    let list = tasks::make_list(host, "Home");
    let mut task = tasks::new_task("Walk");
    task["scheduled_date"] = json!(today() - Duration::days(1));
    let asked = json!({ "list_id": list, "task": task, "asked": { "by": "you" } });
    host.ask("create_task", asked).unwrap();
}

fn is_due(host: &Opened) -> bool {
    host.ask_as("day_start_due", json!({})).unwrap()
}

fn begin(host: &Opened) -> Value {
    host.ask("app_in_front", json!({ "yes": true })).unwrap();
    let day = json!({ "rings_ahead": true });
    host.ask("begin_day", day).unwrap()
}

fn review(host: &Opened) -> Value {
    host.ask("day_start_review", json!({})).unwrap()
}

/// When the phone rings, and what it says then.
fn rings(host: &Opened) -> Vec<(DateTime<Utc>, String)> {
    let rings = host.ask("day_start_rings", json!({ "days": 2 })).unwrap();
    let rings = rings.as_array().unwrap().iter().map(|ring| {
        let at = serde_json::from_value(ring["at"].clone()).unwrap();
        let body: Message = serde_json::from_value(ring["body"].clone()).unwrap();
        (at, say("de", &body))
    });
    rings.collect()
}

#[test]
fn a_day_begins_once() {
    let (dir, host) = open_host();
    with_one_left_over(&host);
    assert!(is_due(&host));
    let begun = begin(&host);
    assert_eq!(begun["opens"], json!(true));
    assert!(!begun["notice"].is_null(), "midnight is no time to ring at");
    assert!(!is_due(&host));
    assert_eq!(begin(&host)["opens"], json!(false));

    let slipped = review(&host)["slipped"].clone();
    let decision = json!({ "decision": "carry", "task": slipped[0]["task"], "to": "today" });
    let decided = json!({ "decision": decision });
    let decided = host.ask("decide_in_review", decided).unwrap();
    assert_eq!(decided["stands"], json!("whole"));
    assert_eq!(decided["gone"], json!([slipped[0]["task"]["id"]]));
    assert_eq!(review(&host)["slipped"], json!([]));

    drop(host);
    let host = open_named(&dir, "aperio");
    assert!(!is_due(&host), "nor after a restart");
    assert_eq!(settings::gone_out(&dir, &host, "dayStart"), 0);
}

#[test]
fn a_review_that_was_put_off_rings_then() {
    let (_dir, host) = open_host();
    with_one_left_over(&host);
    begin(&host);
    assert_eq!(rings(&host), []);
    host.noticed();
    let said: Message = host.ask_as("put_off_review", json!({})).unwrap();
    assert_eq!(say("de", &said), "Erinnerung für 4 Stunden verschoben.");
    assert_eq!(
        host.noticed(),
        ["changed"],
        "the reminders are planned anew"
    );
    assert!(!is_due(&host));
    let [(at, body)] = <[_; 1]>::try_from(rings(&host)).unwrap();
    let wait = at - Utc::now();
    assert!(wait > Duration::hours(3) && wait <= Duration::hours(4));
    assert_eq!(body, "1 Aufgabe braucht heute deine Aufmerksamkeit.");
    // Gone through before then, it does not come again.
    host.noticed();
    for told in [vec!["changed"], vec![]] {
        host.ask("end_review", json!({})).unwrap();
        assert_eq!(host.noticed(), told);
    }
    assert_eq!(rings(&host), []);
    assert!(!is_due(&host));
}

/// Nobody would hear of it.
#[test]
fn a_day_does_not_begin_while_the_app_is_away() {
    let (_dir, host) = open_host();
    with_one_left_over(&host);
    let day = json!({ "rings_ahead": true });
    let begun = host.ask("begin_day", day).unwrap();
    assert_eq!(begun["opens"], json!(false));
    assert!(is_due(&host));
    assert_eq!(begin(&host)["opens"], json!(true));
}

/// An account that names its list, counted, and cannot read it.
#[derive(Default)]
struct Broken(AtomicUsize);

#[async_trait::async_trait]
impl TasksFeature for Broken {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let list = json!([{ "id": "L1", "name": "L1", "read_only": false }]);
        Ok(serde_json::from_value(list).unwrap())
    }
    async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
        Err(Error::Network("no route".into()))
    }
    async fn create_task(&self, _: &str, _: NewTask) -> cal_core::Result<Task> {
        unreachable!("nothing is written")
    }
    async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
        unreachable!("nothing is written")
    }
    async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        unreachable!("nothing is written")
    }
}

/// Asked each minute whether the day has come, it would else have every account read each
/// minute.
#[test]
fn a_day_tried_in_vain_is_due_once_the_accounts_were_read_again() {
    let (_dir, host) = open_host();
    let account = Arc::new(Broken::default());
    tasks::serve(
        &host,
        "acc-x",
        "vikunja",
        &["L1"],
        Arc::clone(&account) as _,
    );
    let asked = || account.0.load(Ordering::SeqCst);
    let read_again = || host.runtime.block_on(host.cache_refresher.warm_periodic());
    assert!(is_due(&host));
    begin(&host);
    let once = asked();
    assert!(once > 0);
    assert!(!is_due(&host), "the list is as unknown as before");

    read_again();
    let twice = asked();
    assert!(twice > once && is_due(&host));
    begin(&host);
    assert_eq!(asked(), twice, "somebody else had the accounts read");
    // A list that can never be read does not keep the day open.
    read_again();
    assert!(!is_due(&host));
}

#[test]
fn a_day_tried_in_vain_asks_for_itself_again_once_the_app_is_back() {
    let (_dir, host) = open_host();
    let account = Arc::new(Broken::default());
    let served = Arc::clone(&account) as _;
    tasks::serve(&host, "acc-x", "vikunja", &["L1"], served);
    begin(&host);
    let once = account.0.load(Ordering::SeqCst);
    host.ask("app_in_front", json!({ "yes": false })).unwrap();
    begin(&host);
    assert!(account.0.load(Ordering::SeqCst) > once);
    assert!(!is_due(&host));
}

/// Not at midnight, which stands for the first look at the app.
#[test]
fn a_phone_rings_for_the_days_to_come() {
    let (_dir, host) = open_host();
    with_one_left_over(&host);
    assert_eq!(rings(&host), []);
    let change = json!({ "set": "dayStartTrigger", "to": "08:00" });
    host.ask("set_setting", json!({ "change": change }))
        .unwrap();
    let rings = rings(&host);
    let eight = chrono::NaiveTime::from_hms_opt(8, 0, 0).unwrap();
    assert!(rings.iter().all(|(at, _)| at.time() == eight));
    let days = |from| (from..3).map(|day| today() + Duration::days(day));
    let rung: Vec<_> = rings.iter().map(|(at, _)| at.date_naive()).collect();
    let is_past = Utc::now().time() >= eight;
    assert_eq!(rung, days(i64::from(is_past)).collect::<Vec<_>>());
}
