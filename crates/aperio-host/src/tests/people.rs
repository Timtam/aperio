use cal_core::{Calendar, CalendarFeature, DateRange, Event, FreeBusy, ItemRef, NewEvent};
use host_core::account_gate::AccountGates;

use super::*;

/// A calendar account that knows whose it is.
pub(super) struct Mailbox;

#[async_trait::async_trait]
impl CalendarFeature for Mailbox {
    async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        Ok(Vec::new())
    }
    async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
        Ok(Vec::new())
    }
    async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
        unreachable!()
    }
    async fn update_event(&self, event: Event) -> cal_core::Result<Event> {
        Ok(event)
    }
    async fn delete_event(&self, _: &ItemRef, _: bool) -> cal_core::Result<()> {
        Ok(())
    }
    async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
        Ok(Vec::new())
    }
    async fn current_user_email(&self) -> cal_core::Result<Option<String>> {
        Ok(Some(" me@example.org ".into()))
    }
}

/// Where nobody is noted and the provider's named wait holds the account's tasks, a view
/// goes without who you are, and nothing is sent; for a task you opened the provider is
/// asked anyway. Who is noted is the answer to both.
#[test]
fn who_you_are_at_a_held_account_is_asked_only_where_you_want_it() {
    let (_dir, host) = open_host();
    let account_id = with_tasks(&host, "Tasks");
    host.registry.note_task_list_route("list-x", &account_id);
    let wait = cal_core::Error::provider_busy_waiting(
        cal_core::BusyDetail::TooManyRequests,
        cal_core::BusyReach::Family,
        Some(std::time::Duration::from_secs(600)),
    );
    AccountGates::new(host.db.clone())
        .note(
            &account_id,
            Some(cal_core::account_gate::Family::Tasks),
            &wait,
        )
        .unwrap();
    let list = |id: &str| json!({ "id": id, "name": id, "read_only": false });
    let lists: Vec<cal_core::TaskList> =
        serde_json::from_value(json!([list("list-x"), list("list-y")])).unwrap();
    host.cache.replace_task_lists(&account_id, &lists).unwrap();
    let drawn_by = || host.ask("own_people", json!({}));
    let opened = || host.ask("task_current_user", json!({ "list_id": "list-x" }));
    assert_eq!(drawn_by(), Ok(json!({})));
    assert_eq!(opened().unwrap_err().code, "network");

    let me = cal_core::TaskUser {
        id: "7".into(),
        name: "Toni".into(),
        email: None,
    };
    host.cache.note_person(&account_id, Some(&me)).unwrap();
    assert_eq!(drawn_by(), Ok(json!({ "list-x": me, "list-y": me })));
    assert_eq!(opened(), Ok(json!(me)));
}

/// The answers go where you said for the calendar, or else to your own address at its
/// account. To choose from are your own of all accounts, and those you used before.
#[test]
fn answers_to_an_invitation_go_where_you_said_or_to_yourself() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    super::events::serve(
        &host,
        "acc-x",
        "server",
        &["cal-x", "cal-y"],
        Arc::new(Mailbox),
    );
    let calendars = ["cal-x", "cal-y"].map(|id| -> Calendar {
        let row = json!({
            "id": id, "name": "Work", "color": null, "read_only": false, "default_sound": null,
        });
        serde_json::from_value(row).unwrap()
    });
    host.cache.replace_calendars("acc-x", &calendars).unwrap();
    let address = |calendar: &str| {
        host.ask("reply_address", json!({ "calendar_id": calendar }))
            .unwrap()
    };
    let known = || host.ask("known_reply_addresses", json!({})).unwrap();
    // Nobody is anybody on this device alone.
    assert_eq!(address(&calendar), json!({ "first": "", "own": null }));
    assert_eq!(
        address("cal-x"),
        json!({ "first": "me@example.org", "own": "me@example.org" })
    );
    assert_eq!(known(), json!(["me@example.org"]));

    let change = json!({ "set": "reply_to", "to": "team@example.org" });
    let set = json!({ "calendar_id": calendar, "change": change });
    host.ask("set_calendar_setting", set).unwrap();
    assert_eq!(
        address(&calendar),
        json!({ "first": "team@example.org", "own": null })
    );
    for used in [
        "a@example.org",
        "b@example.org",
        "A@example.org",
        "Me@example.org",
        "nobody",
    ] {
        let sent = json!({ "mails": [], "reply_to": used });
        host.ask("invitation_handed", sent).unwrap();
    }
    assert_eq!(
        known(),
        json!(["me@example.org", "A@example.org", "b@example.org"])
    );
}
