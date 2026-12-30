//! What the editor of an event opens with, and the save of its form.

use chrono::{DateTime, Utc};
use host_core::event_reminders::EventRemindersRepo;

use super::events::{create, in_june};
use super::pending::spoken;
use super::*;

fn agreed(answers: &[(&str, &str)]) -> Value {
    let answers: std::collections::BTreeMap<_, _> = answers.iter().copied().collect();
    json!({ "answers": answers, "go": true })
}

/// The editor of `what`, with the questions before it answered.
pub(super) fn open(host: &Opened, what: Value, answers: &[(&str, &str)]) -> Value {
    let asked = json!({
        "open": what, "said": agreed(answers), "device": "UTC", "language": "de",
    });
    host.ask("open_event", asked).unwrap()
}

/// A stored event, as a view names it.
pub(super) fn of(event: &Value) -> Value {
    json!({ "opens": "row", "id": event["id"], "calendar_id": event["calendar_id"] })
}

/// Save the form of an editor.
pub(super) fn save(host: &Opened, opened: &Value, answers: &[(&str, &str)]) -> Value {
    let save = json!({ "form": opened["form"], "on": opened["given"]["on"], "device": "UTC" });
    let asked = json!({ "save": save, "said": agreed(answers), "language": "de" });
    host.ask("save_event", asked).unwrap()
}

/// Whose address is not known yet is asked behind the answer, for the next editor. A calendar
/// that others organize has none.
#[test]
fn a_form_names_the_organizer_once_the_account_has_said_who_that_is() {
    let (_dir, host) = open_host();
    let mine = Arc::new(super::people::Mailbox);
    super::events::serve(&host, "acc-x", "caldav", &["own", "shared"], mine);
    let calendars = ["own", "shared"].map(|id| -> cal_core::Calendar {
        let row = json!({
            "id": id, "name": id, "color": null, "read_only": false, "default_sound": null,
            "organized_by_account": id == "own",
        });
        serde_json::from_value(row).unwrap()
    });
    host.cache.replace_calendars("acc-x", &calendars).unwrap();
    // It said nothing once, as Google does where it cannot be reached.
    host.cache.note_address("acc-x", None).unwrap();
    let organizers = || {
        let given = &open(&host, json!({ "opens": "new" }), &[])["given"];
        let listed = given["calendars"].as_array().unwrap().iter();
        ["own", "shared"].map(|id| {
            let calendar = listed.clone().find(|it| it["id"] == id).unwrap();
            calendar["organizer"].clone()
        })
    };
    assert_eq!(organizers(), [json!(null), json!(null)]);
    let long = std::time::Duration::from_secs(20);
    assert!(within(long, || organizers()[0] != json!(null)));
    assert_eq!(organizers()[1], json!(null));
}

/// Save `event` with a reminder that only Aperio knows.
pub(super) fn with_private(host: &Opened, event: &Value, reminder: &Value) -> Value {
    let mut opened = open(host, of(event), &[]);
    let kept = json!({ "kind": reminder["kind"], "sound": reminder["sound"], "attach": false });
    opened["form"]["reminders"] = json!([kept]);
    opened["form"]["reminders_from"] = json!("chosen");
    save(host, &opened, &[])
}

fn instant(value: &Value) -> DateTime<Utc> {
    value.as_str().unwrap().parse().unwrap()
}

/// "Standup" every day from the twentieth of June on, at nine.
fn a_series(host: &Opened) -> Value {
    let mut series = new_event(&make_calendar(host), "Standup");
    series["recurrence"] = json!({ "rrule": "FREQ=DAILY", "exceptions": [] });
    create(host, series)
}

/// Its occurrence on the day after.
fn next_day(series: &Value) -> Value {
    let mut row = of(series);
    row["at"] = json!(instant(&series["start"]) + chrono::Duration::days(1));
    row
}

#[test]
fn a_new_event_starts_on_the_day_and_in_the_calendar_asked_for() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    let new = json!({
        "opens": "new", "calendar_id": calendar, "day": "2026-06-21", "time": "10:30",
        "title": "Friseur",
    });
    let opened = open(&host, new, &[]);
    assert_eq!(
        (&opened["step"], &opened["is"]),
        (&json!("done"), &json!("form"))
    );
    let form = &opened["form"];
    assert_eq!(
        (&form["title"], &form["calendar_id"]),
        (&json!("Friseur"), &json!(calendar))
    );
    let start = &form["times"]["start"];
    assert_eq!(
        (&start["date"], &start["time"]),
        (&json!("2026-06-21"), &json!("10:30"))
    );
    let saved = save(&host, &opened, &[]);
    assert_eq!(saved["stands"], "whole", "{saved}");
    let there = in_june(&host, &calendar);
    assert_eq!(there[0]["title"], "Friseur");
    assert_eq!(
        instant(&there[0]["start"]),
        instant(&json!("2026-06-21T10:30:00Z"))
    );
}

/// A field for a day may hand over what is only half typed.
#[test]
fn a_day_nobody_can_read_is_none() {
    let (_dir, host) = open_host();
    let new = json!({ "opens": "new", "day": "12026-06-21", "time": "1" });
    let opened = open(&host, new, &[]);
    assert_eq!(opened["step"], "done", "{opened}");
    assert_ne!(opened["form"]["times"]["start"]["date"], "");
}

#[test]
fn an_occurrence_asks_how_much_of_its_series_is_meant() {
    let (_dir, host) = open_host();
    let series = a_series(&host);
    let asked = open(&host, next_day(&series), &[]);
    assert_eq!(
        (&asked["step"], &asked["id"]),
        (&json!("ask"), &json!("scope"))
    );
    let start = instant(&series["start"]);
    let day = chrono::Duration::days(1);
    for (scope, at) in [
        ("occurrence", start + day),
        ("this_and_future", start + day),
    ] {
        let opened = open(&host, next_day(&series), &[("scope", scope)]);
        assert_eq!(opened["form"]["scope"], scope);
        let on = &opened["given"]["on"];
        assert_eq!(
            (instant(&on["slot"]), instant(&on["shown"]["start"])),
            (at, at)
        );
        assert_eq!(on["is_scope_asked"], true);
    }
    let opened = open(&host, next_day(&series), &[("scope", "series")]);
    let on = &opened["given"]["on"];
    assert_eq!(
        (&on["slot"], instant(&on["shown"]["start"])),
        (&Value::Null, start)
    );
    // Said before, as when the phone opens its editor again.
    let mut row = next_day(&series);
    row["scope"] = json!("occurrence");
    assert_eq!(open(&host, row, &[])["step"], "done");
}

#[test]
fn a_series_that_cannot_be_read_leaves_the_choice() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    let mut own = create(&host, new_event(&calendar, "Standup"));
    let id = cal_core::override_id("nobody", instant(&own["start"]));
    let renamed = "UPDATE events SET id = ?1 WHERE id = ?2";
    let was = own["id"].as_str().unwrap();
    let renamed = host.db.with_conn(|c| c.execute(renamed, [&*id, was]));
    assert_eq!(renamed.unwrap(), 1);
    own["id"] = json!(id);
    let first = open(&host, of(&own), &[]);
    let again = open(&host, of(&own), &[("scope", "series")]);
    assert_eq!(
        (&again["step"], &again["id"]),
        (&json!("ask"), &first["id"])
    );
    assert_eq!(again["choices"], first["choices"]);
    let why = "Die Serie „Standup\" konnte nicht geladen werden.";
    assert!(spoken(&again["text"]).starts_with(why), "{again}");
    let one = open(&host, of(&own), &[("scope", "occurrence")]);
    assert_eq!(one["form"]["title"], "Standup");
    // Whoever chose it elsewhere is told.
    let mut row = of(&own);
    row["scope"] = json!("series");
    assert_eq!(open(&host, row, &[])["step"], "refused");
}

#[test]
fn an_occurrence_is_saved_by_itself() {
    let (_dir, host) = open_host();
    let series = a_series(&host);
    let mut opened = open(&host, next_day(&series), &[("scope", "occurrence")]);
    opened["form"]["title"] = json!("Standup, kurz");
    let saved = save(&host, &opened, &[]);
    assert_eq!(saved["stands"], "whole", "{saved}");
    let stays = open(&host, of(&series), &[]);
    assert_eq!(stays["form"]["title"], "Standup");
}

#[test]
fn what_is_gone_says_so() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    let series = a_series(&host);
    let mut before_it = next_day(&series);
    before_it["at"] = json!(instant(&series["start"]) - chrono::Duration::days(1));
    let nobody = json!({ "opens": "row", "id": "nobody", "calendar_id": calendar });
    let birthday = json!({
        "opens": "row", "id": "aperio-birthday:nobody:2026",
        "calendar_id": "aperio-birthdays:nobody", "at": Utc::now(),
    });
    for gone in [nobody, before_it, birthday] {
        let refused = open(&host, gone.clone(), &[]);
        assert_eq!(refused["step"], "refused", "{gone}");
        assert_eq!(refused["why"][0]["key"], "dialogs.event.gone");
    }
}

/// It is made when its calendar is read, and has no row of its own.
#[test]
fn a_birthday_is_only_shown() {
    let (_dir, host) = open_host();
    let book = contacts::make_book(&host);
    let ada = contacts::new_contact("Ada", Some("1990-06-15"));
    contacts::make_contact(&host, &book, ada);
    let calendars = host.ask("list_calendars", json!({})).unwrap();
    let mut calendars = calendars.as_array().unwrap().iter().map(id_of);
    let calendar = calendars.find(|id| id.starts_with("aperio-birthdays:"));
    let birthday = &in_june(&host, &calendar.unwrap())[0];
    let mut row = of(birthday);
    row["at"] = birthday["start"].clone();
    let opened = open(&host, row, &[]);
    assert_eq!(
        (&opened["is"], &opened["event"]),
        (&json!("birthday"), birthday)
    );
}

#[test]
fn the_reminders_only_aperio_knows_come_with_the_form() {
    let (_dir, host) = open_host();
    let event = create(&host, new_event(&make_calendar(&host), "Zahnarzt"));
    let reminder = json!({ "kind": { "type": "relative", "minutes_before": 60 }, "sound": null });
    let saved = with_private(&host, &event, &reminder);
    assert_eq!(saved["stands"], "whole", "{saved}");
    let shared = host.db.shared();
    let id = id_of(&event);
    let kept = EventRemindersRepo::new(&shared).get(event["calendar_id"].as_str().unwrap(), &id);
    assert_eq!(kept.unwrap().unwrap().reminders.len(), 1);
    let opened = open(&host, of(&event), &[]);
    let row = &opened["form"]["reminders"][0];
    assert_eq!(
        (&row["attach"], &row["kind"]),
        (&json!(false), &reminder["kind"])
    );
}

/// What a form is refused for is said, and nothing is written.
#[test]
fn a_form_without_a_title_is_not_saved() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    let new = json!({ "opens": "new", "calendar_id": calendar, "day": "2026-06-21" });
    let refused = save(&host, &open(&host, new, &[]), &[]);
    assert_eq!(refused["step"], "refused", "{refused}");
    assert_eq!(refused["why"][0]["key"], "dialogs.event.titleRequired");
    assert_eq!(in_june(&host, &calendar), json!([]));
}
