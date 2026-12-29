use std::sync::{Arc, Mutex};

use cal_core::{
    AttendeeStatus, Calendar, CalendarFeature, DateRange, Error, Event, FreeBusy, ItemRef, NewEvent,
};
use chrono::{DateTime, Utc};
use host_core::cache::{unbounded_window, SyncScope};
use host_core::event_groups::{EventGroupsRepo, NewMember};
use host_core::overrides::OverridesRepo;

use super::pending::spoken;
use super::*;

/// A calendar account whose every write fails with the error `0` makes.
struct FailingWrites(fn() -> Error);

#[async_trait::async_trait]
impl CalendarFeature for FailingWrites {
    async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        Ok(Vec::new())
    }
    async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
        Ok(Vec::new())
    }
    async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
        Err((self.0)())
    }
    async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
        Err((self.0)())
    }
    async fn delete_event(&self, _: &ItemRef, _: bool) -> cal_core::Result<()> {
        Err((self.0)())
    }
    async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
        Ok(Vec::new())
    }
}

/// A calendar account that takes what it is given, and keeps it here: a copy
/// at the target of a move is created under a new id, the original deleted.
#[derive(Default)]
struct MovesThrough {
    created: Mutex<Vec<NewEvent>>,
    updated: Mutex<Vec<Event>>,
}

#[async_trait::async_trait]
impl CalendarFeature for MovesThrough {
    async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        Ok(Vec::new())
    }
    async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
        Ok(Vec::new())
    }
    async fn create_event(&self, calendar_id: &str, new: NewEvent) -> cal_core::Result<Event> {
        self.created.lock().unwrap().push(new.clone());
        let mut event = an_event("M:T|ck1", calendar_id, "2026-08-03T08:00:00Z");
        event["title"] = json!(new.title);
        Ok(serde_json::from_value(event).unwrap())
    }
    async fn update_event(&self, event: Event) -> cal_core::Result<Event> {
        self.updated.lock().unwrap().push(event.clone());
        Ok(event)
    }
    async fn delete_event(&self, _: &ItemRef, _: bool) -> cal_core::Result<()> {
        Ok(())
    }
    async fn record_guest_answer(
        &self,
        _: &Event,
        _: &str,
        _: AttendeeStatus,
        _: Option<DateTime<Utc>>,
    ) -> cal_core::Result<bool> {
        Ok(true)
    }
    async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
        Ok(Vec::new())
    }
}

/// An event as a provider has it.
pub(super) fn an_event(id: &str, calendar: &str, at: &str) -> Value {
    let mut event = new_event(calendar, "Standup");
    event["id"] = json!(id);
    for key in ["start", "end", "created_at", "updated_at"] {
        event[key] = json!(at);
    }
    event["etag"] = Value::Null;
    event
}

/// The account `id`, where it is not there yet.
pub(super) fn an_account(host: &Opened, id: &str, kind: &str) {
    let account = "INSERT OR IGNORE INTO accounts
        (id, adapter_kind, display_name, config_json, created_at, updated_at)
        VALUES (?1, ?2, 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')";
    host.db
        .with_conn(|c| c.execute(account, [id, kind]))
        .unwrap();
}

/// An account of `kind` whose events `adapter` serves, in the calendars named.
pub(super) fn serve(
    host: &Opened,
    id: &str,
    kind: &str,
    calendars: &[&str],
    adapter: Arc<dyn CalendarFeature>,
) {
    an_account(host, id, kind);
    host.registry.register_host_adapter(id, Some(adapter), None);
    for calendar in calendars {
        host.registry.note_calendar_route(calendar, id);
    }
}

pub(super) fn create(host: &Opened, request: Value) -> Value {
    host.ask("create_event", json!({ "request": request }))
        .unwrap()
}

fn by_id(host: &Opened, id: &str) -> Value {
    host.ask("get_event_by_id", json!({ "id": id })).unwrap()
}

fn in_june(host: &Opened, calendar: &str) -> Value {
    host.ask("get_events", covering_range(calendar)).unwrap()
}

/// A calendar routes from the moment it is made, and says whose it is.
#[test]
fn a_calendar_is_made_listed_and_deleted() {
    let (_dir, host) = open_host();
    let id = make(&host, "calendars", "Trips");
    let route = || host.registry.account_for_calendar(&id);
    assert_eq!(route().as_deref(), Some("local"));

    let listed = || host.ask("list_calendars", json!({})).unwrap();
    let made = row(&listed(), &id).clone();
    assert_eq!(
        (&made["name"], &made["account_id"]),
        (&json!("Trips"), &json!("local"))
    );
    assert_eq!(made.get("color_label"), Some(&Value::Null));
    let trips = json!({ "kind": "calendars", "id": id, "name": "Trips" });
    delete(&host, "delete_container", "container", &trips);
    assert!(row(&listed(), &id).is_null());
}

#[test]
fn an_event_is_made_changed_moved_and_deleted() {
    let (_dir, host) = open_host();
    let (a, b) = (make_calendar(&host), make_calendar(&host));
    let mut event = create(&host, new_event(&a, "Old"));
    let id = id_of(&event);
    // What is not set is not on the wire.
    assert!(event.get("color_hex").is_none() && event.get("send_invitations").is_none());
    assert_eq!(row(&in_june(&host, &a), &id)["title"], "Old");

    // Saved from the calendar it was opened in: no move.
    event["title"] = json!("New");
    let save = |event: &Value| {
        host.ask(
            "update_event",
            json!({ "event": event, "previous_calendar_id": a }),
        )
    };
    assert_eq!(save(&event).unwrap()["title"], "New");
    assert_eq!(by_id(&host, &id)["title"], "New");

    event["calendar_id"] = json!(b);
    save(&event).unwrap();
    assert!(row(&in_june(&host, &a), &id).is_null());
    assert_eq!(row(&in_june(&host, &b), &id)["title"], "New");

    assert_eq!(host.delete_event(&id, &b, None)["step"], "done");
    assert!(by_id(&host, &id).is_null());
    // An editor still open on it.
    let words = format!("event '{id}' not found");
    assert_eq!(
        core_object(
            &host
                .ask("update_event", json!({ "event": event }))
                .unwrap_err()
        ),
        (
            "not_found",
            json!({ "class": "not_found", "detail": words })
        )
    );
}

/// Where nobody chose a reminder the calendar's own go onto the event, but for
/// those that stay in Aperio. Chosen none is chosen.
#[test]
fn a_new_event_takes_the_reminders_of_its_calendar_where_nobody_chose() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    let defaults = json!([
        { "kind": { "type": "relative", "minutes_before": 60 }, "attach": true },
        { "kind": { "type": "relative", "minutes_before": 1440 }, "attach": false },
    ]);
    let change = json!({ "set": "default_reminders", "to": defaults });
    let change = json!({ "calendar_id": calendar, "change": change });
    host.ask("set_calendar_setting", change).unwrap();

    let mut event = new_event(&calendar, "Zahnarzt");
    assert_eq!(create(&host, event.clone())["reminders"], json!([]));
    event["use_calendar_defaults"] = json!(true);
    let reminders = create(&host, event)["reminders"].take();
    assert_eq!(reminders.as_array().map(Vec::len), Some(1), "{reminders}");
    let of_the_calendar = json!({ "type": "relative", "minutes_before": 60 });
    assert_eq!(reminders[0]["kind"], of_the_calendar);

    // In a quick add nobody chooses.
    let quick = json!({
        "calendar_id": calendar, "title": "Friseur", "day": "2026-06-21", "time": "10:30",
    });
    host.ask("add_event", json!({ "event": quick })).unwrap();
    let there = in_june(&host, &calendar);
    let mut there = there.as_array().unwrap().iter();
    let quick = there.find(|event| event["title"] == "Friseur").unwrap();
    assert_eq!(quick["reminders"][0]["kind"], of_the_calendar);
}

#[test]
fn an_occurrence_is_taken_out_of_a_series() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    let mut series = new_event(&calendar, "Standup");
    series["recurrence"] = json!({ "rrule": "FREQ=DAILY", "exceptions": [] });
    let id = id_of(&create(&host, series));
    let done = host.delete_event(&id, &calendar, Some("2026-06-21T09:00:00Z"));
    assert_eq!(done["step"], "done", "{done}");
    let kept = &by_id(&host, &id)["recurrence"]["exceptions"];
    assert_eq!(kept.as_array().unwrap().len(), 1, "{kept}");
    // It is no date of the series any more.
    let again = host.delete_event(&id, &calendar, Some("2026-06-21T09:00:00Z"));
    assert_eq!(again["step"], "refused", "{again}");
}

/// The organizer never stays among the invitees, however the address is
/// spelled (decisions 67a, 72a).
#[test]
fn writes_keep_the_organizer_out_of_the_invitees() {
    let (_dir, host) = open_host();
    let mut new = new_event(&make_calendar(&host), "Sync");
    new["organizer"] = json!("boss@example.com");
    new["attendees"] = json!(["The Boss <Boss@Example.com>", "bob@example.com"]);
    let mut event = create(&host, new);
    assert_eq!(event["attendees"], json!(["bob@example.com"]));

    event["organizer"] = json!("boss@example.com");
    event["attendees"] = json!([
        "mailto:BOSS@example.com",
        "bob@example.com",
        "carol@example.com"
    ]);
    host.ask("update_event", json!({ "event": event })).unwrap();
    assert_eq!(
        by_id(&host, &id_of(&event))["attendees"],
        json!(["bob@example.com", "carol@example.com"])
    );
}

/// A write that failed may still have landed, whole or in part: a series taken
/// back or one that may stand (203, 210), a detached occurrence whose old one is
/// still there. Its calendar is read again, and a refresh under way drops what it
/// read.
#[test]
fn a_write_that_may_have_landed_has_its_calendar_read_again() {
    let writes: [(&str, fn() -> Error); 3] = [
        ("create_event", || {
            Error::created_may_stand("no-occurrence", false, None)
        }),
        ("create_event", || {
            Error::deletions_not_kept("after-control", false, None)
        }),
        ("update_event", || partly_saved("delete")),
    ];
    for (call, fail) in writes {
        let (_dir, host) = open_host();
        host.registry
            .register_host_adapter("acc-x", Some(Arc::new(FailingWrites(fail))), None);
        host.registry.note_calendar_route("cal-x", "acc-x");
        let generation = || {
            host.cache
                .refresh_generation("acc-x", SyncScope::Events, "cal-x")
        };
        let at = "2026-06-15T08:00:00Z";
        let arguments = match call {
            "create_event" => json!({ "request": new_event("cal-x", "Weekly") }),
            _ => json!({ "event": an_event("ev-1", "cal-x", at) }),
        };
        let before = generation();
        let refused = host.ask(call, arguments).unwrap_err();
        assert!(generation() > before, "{call}: {refused:?}");
        assert_eq!(
            refused.message.contains("partly-saved"),
            call == "update_event",
            "{refused:?}"
        );
    }
}

/// An editor opened before a refresh gave its event another id (the ChangeKey
/// of Exchange) still sends the old one. A move to another calendar takes the
/// group along all the same, from the newer id.
#[test]
fn a_move_from_an_editor_holding_an_older_id_takes_the_group_along() {
    let (_dir, host) = open_host();
    serve(
        &host,
        "acc-x",
        "ews",
        &["cal-x", "cal-y"],
        Arc::new(MovesThrough::default()),
    );
    let mut held = an_event("M:A|ck1b", "cal-x", "2026-08-03T08:00:00Z");
    held["etag"] = json!("ck1b");
    let cached: Event = serde_json::from_value(held.clone()).unwrap();
    let august = DateRange::new(
        "2026-08-01T00:00:00Z".parse().unwrap(),
        "2026-08-31T00:00:00Z".parse().unwrap(),
    );
    host.cache
        .replace_calendar_events("acc-x", "cal-x", august, &[cached])
        .unwrap();
    let shared = host.db.shared();
    let groups = EventGroupsRepo::new(&shared);
    let member = |calendar: &str, event: &str| NewMember {
        calendar_id: calendar.into(),
        event_id: event.into(),
        title: "Standup".into(),
        starts_at: "2026-08-03T08:00:00Z".into(),
    };
    groups
        .group(&[member("cal-x", "M:A|ck1b"), member("cal-z", "copy")])
        .unwrap();

    held["id"] = json!("M:A|ck1");
    held["calendar_id"] = json!("cal-y");
    host.ask(
        "update_event",
        json!({ "event": held, "previous_calendar_id": "cal-x" }),
    )
    .expect("the move stands");

    let of = |calendar: &str, event: &str| {
        let event = [(calendar.to_string(), event.to_string())];
        groups.for_events(&event).unwrap().len()
    };
    assert_eq!(of("cal-y", "M:T|ck1"), 1, "the copy at the target");
    assert_eq!(of("cal-x", "M:A|ck1b"), 0);
}

/// The changed occurrences of a series go along, with a copy and with a move,
/// into a calendar whose adapter takes them. Into any other the write is
/// refused before anything is sent: nobody was asked about losing them.
#[test]
fn changed_occurrences_go_with_a_series_only_where_they_are_kept() {
    let (_dir, host) = open_host();
    let (m365, caldav) = <(Arc<MovesThrough>, Arc<MovesThrough>)>::default();
    let graph = "microsoft_graph";
    serve(
        &host,
        "acc-m365",
        graph,
        &["cal-m365"],
        Arc::clone(&m365) as _,
    );
    serve(
        &host,
        "acc-dav",
        "caldav",
        &["cal-dav"],
        Arc::clone(&caldav) as _,
    );
    let changed = "ev-1::rid::2026-08-10T08:00:00Z";
    let write = |from: &str, to: &str| {
        let mut series = an_event("ev-1", to, "2026-08-03T08:00:00Z");
        series["recurrence"] = json!({ "rrule": "FREQ=WEEKLY", "exceptions": [] });
        let rows = json!([an_event(changed, from, "2026-08-12T08:00:00Z")]);
        let mut copy = series.clone();
        copy["changed_occurrences"] = rows.clone();
        let moved = json!({
            "event": series, "previous_calendar_id": from, "changed_occurrences": rows
        });
        [
            host.ask("update_event", moved),
            host.ask("create_event", json!({ "request": copy })),
        ]
    };

    let local = make_calendar(&host);
    for to in ["cal-m365", local.as_str()] {
        for refused in write("cal-dav", to) {
            assert_eq!(refused.unwrap_err().code, "invalid_input", "{to}");
        }
    }
    assert!(m365.created.lock().unwrap().is_empty());

    for stands in write("cal-m365", "cal-dav") {
        stands.unwrap();
    }
    let created = caldav.created.lock().unwrap();
    let taken: Vec<Vec<&str>> = created
        .iter()
        .map(|new| {
            new.changed_occurrences
                .iter()
                .map(|o| o.id.as_str())
                .collect()
        })
        .collect();
    assert_eq!(taken, [[changed], [changed]]);
}

/// The colour of an event reaches a calendar that keeps colours itself, with a
/// create and with a save, and one given on this device before gives way.
#[test]
fn a_colour_reaches_a_calendar_that_stores_it() {
    let (_dir, host) = open_host();
    let adapter = Arc::new(MovesThrough::default());
    serve(
        &host,
        "acc-x",
        "caldav",
        &["cal-x"],
        Arc::clone(&adapter) as _,
    );
    let calendar: Calendar = serde_json::from_value(json!({
        "id": "cal-x", "name": "Work", "color": null, "read_only": false,
        "default_sound": null, "supports_event_color": true
    }))
    .unwrap();
    host.cache.replace_calendars("acc-x", &[calendar]).unwrap();
    let (red, blue) = (
        label(&host, "Red", "#ff0000"),
        label(&host, "Blue", "#0000ff"),
    );

    let mut event = an_event("ev-1", "cal-x", "2026-08-03T08:00:00Z");
    event["color_label"] = json!(red);
    create(&host, event.clone());
    let created = adapter.created.lock().unwrap()[0].color_hex.clone();
    assert_eq!(created.as_deref(), Some("#ff0000"));

    // Given on this device before the calendar kept colours.
    let shared = host.db.shared();
    let given = OverridesRepo::new(&shared);
    given.set_event_color_label("ev-1", &red).unwrap();
    event["color_label"] = json!(blue);
    event["color_hex"] = json!("#ff0000");
    host.ask("update_event", json!({ "event": event })).unwrap();
    let updated = adapter.updated.lock().unwrap()[0].color_hex.clone();
    assert_eq!(updated.as_deref(), Some("#0000ff"));
    assert!(given.list_event_color_overrides().unwrap().is_empty());
}

/// A label called `name`, and the colour `hex` for an event as its row gives it.
fn label(host: &Opened, name: &str, hex: &str) -> String {
    let label = json!({ "name": name, "hex": hex });
    id_of(&host.ask("create_color_label", label).unwrap()["label"])
}

fn colour(host: &Opened, event: &Value, label: Option<&str>) -> Value {
    let colouring = json!({ "event": event, "label": label });
    host.ask("colour_event", json!({ "colouring": colouring }))
        .unwrap()
}

/// A colour given to an occurrence is that of its series, which stays where it is.
#[test]
fn a_local_series_gets_its_colour_and_keeps_its_time() {
    let (_dir, host) = open_host();
    let red = label(&host, "Red", "#ff0000");
    let mut series = new_event(&make_calendar(&host), "Standup");
    series["recurrence"] = json!({ "rrule": "FREQ=DAILY", "exceptions": [] });
    let series = create(&host, series);
    let mut occurrence = series.clone();
    occurrence["start"] = json!("2026-06-22T09:00:00Z");
    occurrence["end"] = json!("2026-06-22T09:30:00Z");
    let done = colour(&host, &occurrence, Some(&red));
    assert_eq!(done["stands"], "whole", "{done}");
    assert_eq!(done["said"][0]["key"], "chipMenu.colorSet");
    let stored = by_id(&host, &id_of(&series));
    assert_eq!(stored["color_label"], json!(red));
    assert_eq!(stored["start"], series["start"]);
    colour(&host, &occurrence, None);
    assert_eq!(by_id(&host, &id_of(&series))["color_label"], Value::Null);
}

/// A changed occurrence wears a colour of its own: it gets the new one with its series,
/// at the provider where that keeps colours, else on this device.
#[test]
fn a_changed_occurrence_and_its_series_get_the_colour_wherever_it_is_kept() {
    let apart = "series-1::rid::2026-06-20T08:00:00Z";
    for keeps in [true, false] {
        let (_dir, host) = open_host();
        let red = label(&host, "Red", "#ff0000");
        let adapter = Arc::new(MovesThrough::default());
        let served = Arc::clone(&adapter);
        serve(&host, "acc-x", "caldav", &["cal-x"], served);
        let calendar: Calendar = serde_json::from_value(json!({
            "id": "cal-x", "name": "Work", "color": null, "read_only": false,
            "default_sound": null, "supports_event_color": keeps
        }))
        .unwrap();
        host.cache.replace_calendars("acc-x", &[calendar]).unwrap();
        let mut rows = ["series-1", apart].map(|id| {
            let mut event = an_event(id, "cal-x", "2026-06-20T08:00:00Z");
            event["etag"] = json!("v1");
            event
        });
        rows[0]["recurrence"] = json!({ "rrule": "FREQ=DAILY", "exceptions": [] });
        let cached = rows.clone().map(|row| serde_json::from_value(row).unwrap());
        host.cache
            .replace_calendar_events("acc-x", "cal-x", unbounded_window(), &cached)
            .unwrap();

        let done = colour(&host, &rows[1], Some(&red));
        assert_eq!(done["stands"], "whole", "{done}");
        let given = OverridesRepo::new(&host.db.shared())
            .list_event_color_overrides()
            .unwrap();
        let sent: Vec<_> = std::mem::take(&mut *adapter.updated.lock().unwrap())
            .into_iter()
            .map(|event| (event.id, event.color_hex, event.etag))
            .collect();
        if keeps {
            let hex = Some("#ff0000".to_owned());
            let version = Some("v1".to_owned());
            let row = |id: &str, version| (id.to_owned(), hex.clone(), version);
            assert_eq!(sent, [row("series-1", version), row(apart, None)]);
            assert!(given.is_empty());
        } else {
            assert_eq!((sent.len(), given.len()), (0, 2));
        }
    }
}

/// What a quick add typed becomes an event of an hour, or says what is missing.
#[test]
fn an_event_is_added_from_a_title_a_day_and_a_time() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    let add = |calendar: &str, title: &str, time: &str| {
        let event = json!({
            "calendar_id": calendar, "title": title, "day": "2026-06-20", "time": time,
            "device": "Europe/Berlin",
        });
        let done = host.ask("add_event", json!({ "event": event })).unwrap();
        (spoken(&done["said"]), done["stands"].clone())
    };
    let done = add(&calendar, " Zahnarzt ", "10:30");
    assert_eq!(done, ("Zahnarzt hinzugefügt.".into(), json!("whole")));
    let made = in_june(&host, &calendar)[0].clone();
    assert_eq!(made["title"], "Zahnarzt");
    assert_eq!(made["start"], "2026-06-20T08:30:00Z");
    assert_eq!(made["end"], "2026-06-20T09:30:00Z");
    assert_eq!(made["tzid"], "Europe/Berlin");

    for (calendar, title, time, why) in [
        (
            calendar.as_str(),
            " ",
            "10:30",
            "Bitte gib einen Titel ein.",
        ),
        ("", "Zahnarzt", "10:30", "Bitte wähle einen Kalender."),
        (
            &calendar,
            "Zahnarzt",
            "",
            "Das angegebene Datum ist ungültig.",
        ),
    ] {
        assert_eq!(add(calendar, title, time), (why.into(), json!("nothing")));
    }
    assert_eq!(in_june(&host, &calendar).as_array().unwrap().len(), 1);
}

/// One the provider has no time for waits, and is said to; one it refuses is not there.
#[test]
fn an_event_that_does_not_go_out_says_so() {
    for (fails, stands) in [
        ((|| busy()) as fn() -> Error, "whole"),
        (|| Error::Forbidden("not here".into()), "nothing"),
    ] {
        let (_dir, host) = open_host();
        an_account(&host, "acc", "caldav");
        serve(
            &host,
            "acc",
            "caldav",
            &["work"],
            Arc::new(FailingWrites(fails)),
        );
        let event = json!({
            "calendar_id": "work", "title": "Zahnarzt", "day": "2026-06-20", "time": "10:30",
        });
        let done = host.ask("add_event", json!({ "event": event })).unwrap();
        assert_eq!(done["stands"], stands, "{done}");
        let said = spoken(&done["said"]);
        assert_eq!(
            said.starts_with("Zahnarzt hinzugefügt."),
            stands == "whole",
            "{said}"
        );
        assert!(said.len() > "Zahnarzt hinzugefügt.".len(), "{said}");
    }
}

/// A colour that was turned away is said as any other write of an event.
#[test]
fn a_colour_that_is_not_taken_says_why() {
    let (_dir, host) = open_host();
    let red = label(&host, "Red", "#ff0000");
    let gone = an_event("nowhere", &make_calendar(&host), "2026-06-20T08:00:00Z");
    let done = colour(&host, &gone, Some(&red));
    assert_eq!(done["stands"], "nothing", "{done}");
    assert!(!done["said"].as_array().unwrap().is_empty());
}

/// Cancelled events are there until they are switched off, and the row of a
/// deleted occurrence even then: the view hides its slot by it, and a split
/// plans with it (decision 125).
#[test]
fn hiding_cancelled_events_keeps_the_rows_of_deleted_occurrences() {
    let (_dir, host) = open_host();
    serve(
        &host,
        "acc-x",
        "google",
        &["cal-x"],
        Arc::new(MovesThrough::default()),
    );
    let deleted = "series-1::rid::2026-06-20T08:00:00Z";
    let rows = [("cancelled", true), (deleted, true), ("plain", false)].map(|(id, cancelled)| {
        let mut event = an_event(id, "cal-x", "2026-06-20T08:00:00Z");
        event["cancelled"] = json!(cancelled);
        serde_json::from_value::<Event>(event).unwrap()
    });
    host.cache
        .replace_calendar_events("acc-x", "cal-x", unbounded_window(), &rows)
        .unwrap();
    let shown = || {
        let events = in_june(&host, "cal-x");
        let mut ids: Vec<_> = events.as_array().unwrap().iter().map(id_of).collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(shown(), ["cancelled", "plain", deleted]);
    let hide = json!({ "key": "view.showCancelledEvents", "value": "false" });
    host.ask("set_user_pref", hide).unwrap();
    assert_eq!(shown(), ["plain", deleted]);
    // Whoever asks what the calendar holds is told of them all the same.
    let mut all = covering_range("cal-x");
    all["with_cancelled"] = json!(true);
    let held = host.ask("get_events", all).unwrap();
    assert_eq!(held.as_array().unwrap().len(), 3);
}

/// What `calendars` show in June 2026, on Berlin's clock.
fn window_in_june(host: &Opened, calendars: &[&str]) -> Result<Value, Refused> {
    let asked = json!({
        "calendar_ids": calendars, "list_ids": [], "device": "Europe/Berlin", "language": "de",
        "start": "2026-06-01T00:00:00Z", "end": "2026-07-01T00:00:00Z"
    });
    host.ask("calendar_window", asked)
}

/// The rows of the external calendar `id`, as they were read last.
fn cached(host: &Opened, id: &str, rows: &[Value]) {
    an_account(host, "acc-x", "google");
    host.registry.note_calendar_route(id, "acc-x");
    let rows: Vec<Event> = rows
        .iter()
        .map(|row| serde_json::from_value(row.clone()).unwrap())
        .collect();
    host.cache
        .replace_calendar_events("acc-x", id, unbounded_window(), &rows)
        .unwrap();
}

/// The end of a night shift stands on the day after, unless that night was called off.
#[test]
fn a_view_begins_without_what_was_called_off_the_day_before() {
    let (_dir, host) = open_host();
    let mut nights = an_event("n", "cal-x", "2026-05-25T20:00:00Z");
    nights["end"] = json!("2026-05-26T04:00:00Z");
    nights["recurrence"] = json!({ "rrule": "FREQ=DAILY;COUNT=7", "exceptions": [] });
    let last = "2026-05-31T20:00:00+00:00";
    let mut off = an_event(&format!("n::rid::{last}"), "cal-x", last);
    off["cancelled"] = json!(true);
    let days = |rows: &[Value]| {
        cached(&host, "cal-x", rows);
        let window = window_in_june(&host, &["cal-x"]).unwrap();
        window["days"].as_array().unwrap().len()
    };
    assert_eq!(days(std::slice::from_ref(&nights)), 1);
    assert_eq!(days(&[nights, off]), 0);
}

#[test]
fn a_view_gets_its_days_from_all_its_calendars() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    let mut series = new_event(&calendar, "Standup");
    series["recurrence"] = json!({ "rrule": "FREQ=DAILY;COUNT=2", "exceptions": [] });
    create(&host, series);
    cached(
        &host,
        "cal-x",
        &[an_event("e-1", "cal-x", "2026-06-20T08:00:00Z")],
    );

    let window = window_in_june(&host, &[&calendar, "cal-x"]).unwrap();
    let rows: Vec<_> = window["days"]
        .as_array()
        .unwrap()
        .iter()
        .map(|day| {
            let rows = day["rows"].as_array().unwrap();
            (day["day"].as_str().unwrap(), rows.len())
        })
        .collect();
    assert_eq!(rows, [("2026-06-20", 2), ("2026-06-21", 1)]);
    assert_eq!(window["events"].as_array().unwrap().len(), 2);
    // 09:00 in UTC is 11:00 in Berlin.
    assert_eq!(window["days"][1]["rows"][0]["from_minute"], 11 * 60);
}

#[test]
fn a_calendar_that_cannot_be_read_does_not_hide_the_others() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    create(&host, new_event(&calendar, "Standup"));
    // Its account does not run, and nothing of it was ever read.
    host.registry.note_calendar_route("cal-gone", "acc-gone");
    let window = window_in_june(&host, &["cal-gone", &calendar]).unwrap();
    assert_eq!(window["events"].as_array().unwrap().len(), 1);
    assert!(window_in_june(&host, &["cal-gone"]).is_err());
}

#[test]
fn a_meeting_is_grouped_with_its_appointment_as_soon_as_both_are_shown() {
    let (_dir, host) = open_host();
    let meetings = "acc-x::meetings";
    let at_room = |id: &str, calendar: &str| {
        let mut event = an_event(id, calendar, "2026-06-20T08:00:00Z");
        event["location"] = json!("https://example.webex.com/meet/j.doe");
        event
    };
    cached(&host, "cal-x", &[at_room("e-1", "cal-x")]);
    cached(&host, meetings, &[at_room("m-1", meetings)]);

    let one_row = |window: &Value| {
        let rows = &window["days"][0]["rows"];
        assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
        rows[0].clone()
    };
    let row = one_row(&window_in_june(&host, &["cal-x", meetings]).unwrap());
    assert_eq!(row["other_members"], 1);
    let group = row["group_id"].as_str().unwrap().to_owned();

    // Taken apart by hand, the two stay apart.
    let dissolve = json!({ "group_id": group });
    host.ask("dissolve_event_group", dissolve).unwrap();
    let row = one_row(&window_in_june(&host, &["cal-x", meetings]).unwrap());
    assert_eq!(row["group_id"], Value::Null);
}

/// A calendar nobody knows is taken for one of this device, which is empty.
#[test]
fn an_unknown_calendar_has_no_events() {
    let (_dir, host) = open_host();
    assert_eq!(in_june(&host, "does-not-exist"), json!([]));
    let without_range = host.ask("get_events", json!({ "calendar_id": "x" }));
    assert_eq!(without_range.unwrap_err().code, "invalid_input");
}

/// The changed occurrences of a series, and how far what is known of them
/// reaches (decisions 135, 139).
#[test]
fn a_series_is_read_with_the_reach_of_its_rows() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    host.registry.note_calendar_route("cal-ext", "acc-gone");
    let read = |calendar: &str, series: &str| {
        host.ask(
            "get_series_rows",
            json!({ "calendar_id": calendar, "series_id": series }),
        )
    };
    // One of this device keeps no such rows, and misses none.
    let nothing = json!({ "rows": [], "reach": { "kind": "complete" } });
    assert_eq!(read(&calendar, "ev-1"), Ok(nothing));
    let occurrence = "ev-1::rid::2026-06-01T09:00:00Z";
    let words = format!("'{occurrence}' names an occurrence, not a series");
    assert_eq!(
        core_object(&read(&calendar, occurrence).unwrap_err()),
        (
            "invalid_input",
            json!({ "class": "invalid_input", "detail": words })
        )
    );
    let words = "calendar 'cal-ext' is not routable";
    assert_eq!(
        core_object(&read("cal-ext", "ev-1").unwrap_err()),
        (
            "not_found",
            json!({ "class": "not_found", "detail": words })
        )
    );
}

/// A series to be written anew comes with its changed occurrences. A copy takes
/// them from a cache that has them all; a move (`live`) asks the account all
/// the same, here one that reads no series.
#[test]
fn a_whole_series_comes_from_the_cache_only_where_nothing_is_moved() {
    let (_dir, host) = open_host();
    serve(
        &host,
        "acc-x",
        "caldav",
        &["cal-x"],
        Arc::new(MovesThrough::default()),
    );
    let mut series = an_event("ev-1", "cal-x", "2026-06-01T09:00:00Z");
    series["recurrence"] = json!({ "rrule": "FREQ=WEEKLY", "exceptions": [] });
    let changed = "ev-1::rid::2026-06-08T09:00:00Z";
    let rows = [
        series.clone(),
        an_event(changed, "cal-x", "2026-06-08T09:00:00Z"),
    ]
    .map(|row| serde_json::from_value::<Event>(row).unwrap());
    host.cache
        .replace_calendar_events("acc-x", "cal-x", unbounded_window(), &rows)
        .unwrap();
    let read = |live: bool| host.ask("get_whole_series", json!({ "event": series, "live": live }));
    let whole = read(false).unwrap();
    assert_eq!(whole["series"]["id"], "ev-1");
    let rows = whole["rows"].as_array().unwrap();
    assert_eq!(rows.iter().map(id_of).collect::<Vec<_>>(), [changed]);
    assert_eq!(read(true).unwrap_err().code, "unsupported");
}

/// The calendar a guest's answer was written to is read again, and its
/// reminders with it.
#[test]
fn a_guests_answer_has_the_calendar_it_was_written_to_read_again() {
    let (_dir, host) = open_host();
    serve(
        &host,
        "acc-x",
        "google",
        &["cal-x"],
        Arc::new(MovesThrough::default()),
    );
    let mut meeting = an_event("ev-1", "cal-x", "2026-06-15T08:00:00Z");
    meeting["ical_uid"] = json!("meeting@example.org");
    meeting["invites_by_file"] = json!(true);
    meeting["attendees"] = json!(["Ana <ana@example.org>"]);
    let meeting: Event = serde_json::from_value(meeting).unwrap();
    host.cache
        .replace_calendar_events("acc-x", "cal-x", unbounded_window(), &[meeting])
        .unwrap();
    let answer = json!({
        "uid": "meeting@example.org", "address": "ana@example.org", "status": "accepted",
        "sequence": 0
    });
    let outcomes = host
        .ask("apply_invitation_replies", json!({ "replies": [answer] }))
        .unwrap();
    assert_eq!(host.noticed(), ["calendar", "changed"], "{outcomes}");
}
