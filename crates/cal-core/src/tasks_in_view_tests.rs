use super::*;

use serde_json::json;

use crate::calendar_window::tests::{at, event};
use crate::upcoming::tests::{person, task};
use crate::EventsInView;

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 8, day).expect("a day")
}

/// What the days from the 3rd to the 5th of August 2026 show of `lists` in Berlin.
fn in_view(lists: Vec<ListedTasks>, finished: &[&str]) -> TasksInView {
    let finished = finished.iter().map(|list| (*list).to_owned()).collect();
    let asked = TaskDays {
        first: day(3),
        last: day(5),
        device: Zone::named("Europe/Berlin").expect("tzdata knows it"),
        language: "de",
        scale: PriorityScale::default(),
        finished: &finished,
    };
    TasksInView::of(lists, &asked)
}

fn mine(tasks: Vec<Task>) -> Vec<ListedTasks> {
    vec![ListedTasks { tasks, me: None }]
}

impl TasksInView {
    /// Which task each day shows, and whether it is only to come.
    fn titles(&self) -> Vec<(NaiveDate, Vec<(&str, bool)>)> {
        let named = |row: &TaskRow| (&*self.tasks[row.task].task.title, row.to_come);
        let days = self.days.iter();
        days.map(|(day, rows)| (*day, rows.iter().map(named).collect()))
            .collect()
    }
}

/// It crosses once, however often it is shown, and only its own day has the task itself.
#[test]
fn a_task_that_repeats_stands_on_every_day_of_its_turns() {
    let daily = json!({"frequency": "daily", "interval": 1, "day_of_week": null,
        "day_of_month": null, "end": {"type": "never"}});
    let view = in_view(
        mine(vec![
            task("elsewhere", json!({"scheduled_date": day(9)})),
            task(
                "Gießen",
                json!({"scheduled_date": day(4), "scheduled_time": "08:00:00",
                    "scheduled_end_time": "08:30:00", "recurrence": daily}),
            ),
            task("Abgabe", json!({"deadline_date": day(5)})),
        ]),
        &[],
    );
    assert_eq!(
        view.titles(),
        [
            (day(4), vec![("Gießen", false)]),
            (day(5), vec![("Abgabe", false), ("Gießen", true)]),
        ]
    );
    assert_eq!(view.tasks.len(), 2);
    let [due, turn] = &view.days[1].1[..] else {
        panic!("two rows");
    };
    assert_eq!((due.is_due, due.time, due.end_time), (true, None, None));
    let hour = |minute| chrono::NaiveTime::from_hms_opt(8, minute, 0);
    assert_eq!(
        (turn.is_due, turn.time, turn.end_time),
        (false, hour(0), hour(30))
    );
}

/// The parent of a subtask is often on another day, or done, and so is what is below a
/// task: the row says it without them.
#[test]
fn a_row_knows_of_its_family_what_no_day_shows() {
    let view = in_view(
        mine(vec![
            task("Umzug", json!({})),
            task(
                "Kartons",
                json!({"parent_id": "Umzug", "scheduled_date": day(3)}),
            ),
            task(
                "Klebeband",
                json!({"parent_id": "Kartons", "status": "completed"}),
            ),
            task("Stift", json!({"parent_id": "Kartons"})),
            task(
                "Garten",
                json!({"scheduled_date": day(3), "parent_id": "gone"}),
            ),
        ]),
        &[],
    );
    let said = |title: &str| {
        let shown = view.tasks.iter().find(|it| it.task.title == title).unwrap();
        let below = shown.below.as_ref().map(|it| (it.done, it.total));
        (below, shown.above.as_deref())
    };
    assert_eq!(view.tasks.len(), 2);
    assert_eq!(said("Kartons"), (Some((1, 2)), Some("Umzug")));
    assert_eq!(said("Garten"), (None, None));
}

#[test]
fn a_finished_task_stays_on_the_day_of_the_device_where_its_list_keeps_it() {
    let done = |fields| task("Post", fields);
    let late = json!({"status": "completed", "completed_at": "2026-08-03T22:30:00Z"});
    let shown = |finished: &[&str]| in_view(mine(vec![done(late.clone())]), finished).days;
    assert_eq!(shown(&["another"]), []);
    let days: Vec<_> = shown(&["list"]).into_iter().map(|(day, _)| day).collect();
    assert_eq!(days, [day(4)]);
}

#[test]
fn what_is_given_to_somebody_else_is_not_yours_to_see() {
    let given = |id: &str, to: &str| {
        let to = json!([{ "id": to, "name": to, "email": null }]);
        task(id, json!({"scheduled_date": day(3), "assignees": to}))
    };
    let lists = |me| {
        vec![ListedTasks {
            tasks: vec![given("Bericht", "anna"), given("Folien", "me")],
            me,
        }]
    };
    let shown = |me| in_view(lists(me), &[]).tasks.len();
    assert_eq!(shown(Some(person("me"))), 1);
    // Nobody can say whose they are.
    assert_eq!(shown(None), 2);
}

#[test]
fn a_day_has_its_tasks_with_or_without_an_event() {
    let [from, to] = ["2026-08-02T22:00:00Z", "2026-08-05T21:59:59Z"].map(at);
    let berlin = Zone::named("Europe/Berlin").unwrap();
    let meeting = event("meeting", "cal", "2026-08-04T08:00:00Z");
    let window = EventsInView::of(vec![meeting], berlin, from, to).with_groups(Vec::new(), None);
    let tasks = mine(vec![
        task("before", json!({"scheduled_date": day(3)})),
        task("beside", json!({"scheduled_date": day(4)})),
    ]);
    let window = window.with_tasks(in_view(tasks, &[]));
    let held: Vec<_> = window
        .days
        .iter()
        .map(|it| (it.day, it.rows.len(), it.tasks.len()))
        .collect();
    assert_eq!(held, [(day(3), 0, 1), (day(4), 1, 1)]);
}
