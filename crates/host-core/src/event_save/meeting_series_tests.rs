//! The meeting of a series is a series at its service, and the dates that are different
//! are different there.

use cal_core::{ErrorClass, EventRecurrence, WriteRefusal};

use super::*;
use crate::event_save::detach::{detach_occurrence, Detach};

#[path = "meeting_date_tests.rs"]
mod dates;
#[path = "meeting_offers_tests.rs"]
mod offers;
#[path = "meeting_split_tests.rs"]
mod split;

const WEEKLY: &str = "FREQ=WEEKLY;INTERVAL=1;BYDAY=MO";

/// [`to_come`], every Monday.
fn mondays() -> Event {
    repeating(&to_come(), "FREQ=WEEKLY")
}

fn repeating(event: &Event, rrule: &str) -> Event {
    let recurrence = EventRecurrence {
        rrule: rrule.into(),
        exceptions: Vec::new(),
    };
    Event {
        recurrence: Some(recurrence),
        ..event.clone()
    }
}

/// The date of [`mondays`] on that day of August.
fn date(day: u32) -> DateTime<Utc> {
    format!("2099-08-{day:02}T08:00:00Z").parse().unwrap()
}

/// The date of [`mondays`] on that day as a row of its own.
fn row_of(day: u32) -> Event {
    Event {
        id: override_id("ev-1", date(day)),
        start: date(day),
        end: date(day) + Duration::hours(1),
        recurrence: None,
        ..mondays()
    }
}

impl Office {
    /// Delete one date of the series as you do in the app.
    async fn skips(&self, day: u32) -> Vec<String> {
        let host = host(&self.store);
        let skipped = skip_occurrence(&host, "ev-1", date(day), "cal-a", false, None).await;
        skipped.unwrap();
        self.rooms.asked()
    }

    /// The date of 10 August becomes an event of its own.
    async fn detaches(&self, calendar: &str, series: &str) {
        self.detaches_as(new_event("Mine"), calendar, series).await;
    }

    async fn detaches_as(&self, event: NewEvent, calendar: &str, series: &str) {
        let detach = Detach {
            calendar_id: calendar.into(),
            series: series.into(),
            occurrence: date(10),
            event: EventCreate {
                calendar_id: "cal-b".into(),
                event,
                use_calendar_defaults: false,
                may_wait: true,
                asked: Asked::default(),
            },
            private_reminders: None,
        };
        let made = detach_occurrence(&host(&self.store), detach).await;
        assert_eq!(made.unwrap().original_left_in, None);
    }

    /// What the service hears once somebody read the calendar.
    async fn hears(&self) -> Vec<String> {
        let runner = tokio::spawn(self.store.operations.clone().keep_running());
        let asked = self.is_asked().await;
        runner.abort();
        asked
    }

    /// The event `id` of cal-a as the views have it.
    fn row(&self, id: &str) -> Event {
        let row = self.meetings().reads.event(id, Some("cal-a"));
        row.unwrap().unwrap()
    }
}

/// A meeting for a series repeats as that does.
#[tokio::test]
async fn a_series_gets_a_meeting_that_repeats() {
    let office = Office::new(Provider::default(), Rooms::default());
    let series = Event {
        location: None,
        description: None,
        ..mondays()
    };
    caches(&office.store, &[series]);
    office.attach("ev-1", "cal-a").await.unwrap();
    assert_eq!(office.rooms.asked(), [format!("make Standup [] {WEEKLY}")]);
    // It was told all of it as it was made.
    let row = mondays();
    assert!(office.saves(row.clone()).await.is_empty());
    let twice = repeating(&row, "FREQ=WEEKLY;INTERVAL=2");
    let every_other = "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO";
    assert_eq!(
        office.saves(twice).await,
        [format!("change m-9 08:00-09:00 {every_other}")]
    );
    assert_eq!(
        office.saves(to_come()).await,
        ["change m-9 08:00-09:00 no longer"]
    );
    assert_eq!(
        office.saves(row).await,
        [format!("change m-9 08:00-09:00 {WEEKLY}")]
    );
}

/// A date that is deleted, changed or put back is so at the service, too.
#[tokio::test]
async fn a_meeting_has_the_dates_of_its_series() {
    let office = Office::with(&mondays(), Provider::default(), Rooms::default());
    assert_eq!(office.skips(10).await, ["change m-9, not on 08-10"]);
    let moved = Event {
        start: clock(8) + Duration::days(15),
        end: clock(9) + Duration::days(15),
        ..row_of(17)
    };
    let there = "08-17 on 08-18 08:00 Standup";
    assert_eq!(
        office.saves(moved.clone()).await,
        [format!("change m-9, {there}")]
    );
    assert!(office.saves(noted(&moved, "Agenda")).await.is_empty());
    let renamed = titled(&moved, "Review");
    let there = "08-17 on 08-18 08:00 Review";
    assert_eq!(
        office.saves(renamed).await,
        [format!("change m-9, {there}")]
    );
    // Told anew, the service forgets them. How the provider moved the changed date along is
    // known once the calendar is read.
    let row = moved_to_ten(&office.row("ev-1"));
    let anew = format!("change m-9 10:00-11:00 {WEEKLY}, not on 08-10");
    assert_eq!(office.saves(row.clone()).await, [anew]);
    let later = Duration::hours(2);
    let of_ten = Event {
        id: override_id("ev-1", date(17) + later),
        ..titled(&moved, "Review")
    };
    caches(&office.store, &[row, of_ten]);
    assert_eq!(
        office.hears().await,
        ["change m-9, 08-17 on 08-18 08:00 Review"]
    );
    assert!(office.changes().is_empty());
}

fn moved_to_ten(series: &Event) -> Event {
    let mut series = moved(series, 10);
    let recurrence = series.recurrence.as_mut().unwrap();
    for exception in &mut recurrence.exceptions {
        *exception += Duration::hours(2);
    }
    series
}

/// The deletion of one date that has to wait takes its meeting along once it has arrived.
#[tokio::test]
async fn a_date_goes_from_the_meeting_once_it_is_gone() {
    let away = Provider {
        unreached: &["delete", "skip"],
        ..Provider::default()
    };
    let mut office = Office::with(&mondays(), away, Rooms::default());
    assert!(office.skips(10).await.is_empty());
    office.answers(standing(&mondays()));
    office.later().await;
    office.later().await;
    assert_eq!(office.rooms.asked(), ["change m-9, not on 08-10"]);
}

/// A date that becomes an event of its own is none of the series any more.
#[tokio::test]
async fn a_date_that_leaves_its_series_leaves_the_meeting() {
    let office = Office::with(&mondays(), Provider::default(), Rooms::default());
    office.detaches("cal-a", "ev-1").await;
    assert_eq!(office.rooms.asked(), ["change m-9, not on 08-10"]);
}

/// A series of this device leaves its dates out at once.
#[tokio::test]
async fn the_meeting_of_a_series_on_this_device_leaves_dates_out() {
    let office = Office::new(Provider::default(), Rooms::default());
    let home = local_calendar(&office.store, "Home");
    let made = local_event(&office.store, &home).await;
    let series = Event {
        id: made.id.clone(),
        calendar_id: home.clone(),
        ..mondays()
    };
    office
        .store
        .local
        .update_event(series.clone())
        .await
        .unwrap();
    office.bind_as(&series, Origin::Made);
    let host = host(&office.store);
    let skipped = skip_occurrence(&host, &made.id, date(17), &home, false, None).await;
    skipped.unwrap();
    assert_eq!(office.rooms.asked(), ["change m-9, not on 08-17"]);
    office.detaches(&home, &made.id).await;
    assert_eq!(office.rooms.asked(), ["change m-9, not on 08-10"]);
}

/// The service took some of the dates and not others: told again, it hears all of it.
#[tokio::test]
async fn a_change_that_arrived_in_part_is_told_whole() {
    let mut office = Office::with(&mondays(), Provider::default(), keeping(refuses));
    assert_eq!(office.skips(10).await, ["change m-9, not on 08-10"]);
    let refused = office.changes();
    assert_eq!(refused[0].state, OperationState::Refused);
    office.meets(Rooms::default());
    assert_eq!(
        office.skips(17).await,
        [format!(
            "change m-9 Standup 08:00-09:00 {WEEKLY}, not on 08-10, not on 08-17"
        )]
    );
    assert!(office.changes().is_empty());
}

/// Its guests hear of a change even where nobody knows any more what the service has.
#[tokio::test]
async fn the_guests_hear_of_a_change_after_two_that_were_turned_away() {
    let series = Event {
        attendees: vec!["ada@example.com".into()],
        ..mondays()
    };
    let mut office = Office::with(&series, Provider::default(), keeping(refuses));
    office.list(["cal-a", "cal-b"].map(calendar));
    office.skips(10).await;
    office.skips(17).await;
    office.meets(Rooms::default());
    let asked = office.skips(24).await;
    assert_eq!(asked.len(), 1);
    assert!(asked[0].ends_with(", not on 08-24, telling"), "{asked:?}");
}

/// A repeat the service does not know is turned away before it is asked. It has all it had.
#[tokio::test]
async fn nothing_is_told_anew_after_a_repeat_the_service_cannot_do() {
    let cannot = |why: String| {
        Error::refused(
            ErrorClass::Unsupported,
            WriteRefusal::MeetingRuleNotStorable,
            &why,
        )
    };
    let mut office = Office::with(&mondays(), Provider::default(), Rooms::default());
    office.skips(10).await;
    office.meets(keeping(cannot));
    let series = office.row("ev-1");
    let twice_a_month = repeating(&series, "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=3,17");
    assert_eq!(office.saves(twice_a_month).await.len(), 1);
    assert_eq!(office.changes()[0].state, OperationState::Refused);
    office.meets(Rooms::default());
    assert!(office.saves(series).await.is_empty());
    assert!(office.changes().is_empty());
}
