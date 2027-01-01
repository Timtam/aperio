//! An occurrence that leaves its series, and what is left of it there.

use cal_core::{Reminder, ReminderKind};

use super::*;

const SLOT: &str = "2026-08-10T08:00:00Z";

fn slot() -> DateTime<Utc> {
    SLOT.parse().unwrap()
}

/// "ev-1" of "cal-a", every week.
fn weekly() -> Event {
    Event {
        recurrence: Some(EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: Vec::new(),
        }),
        ..event("ev-1", "cal-a")
    }
}

/// The occurrence of `series` on 10 August, which becomes an event of `to`.
fn leaving(series: (&str, &str), to: &str) -> Detach {
    Detach {
        calendar_id: series.0.into(),
        series: series.1.into(),
        occurrence: slot(),
        event: EventCreate {
            calendar_id: to.into(),
            event: new_event("Mine"),
            use_calendar_defaults: false,
            may_wait: true,
            asked: Asked::default(),
        },
        private_reminders: None,
    }
}

fn minutes(minutes_before: i64) -> Reminder {
    Reminder {
        kind: ReminderKind::Relative { minutes_before },
        sound: None,
    }
}

/// The private reminders of the event `id`, `None` where it has no row.
fn private(store: &Store, calendar: &str, id: &str) -> Option<Vec<Reminder>> {
    let shared = store.db.shared();
    let row = EventRemindersRepo::new(&shared).get(calendar, id).unwrap();
    row.map(|row| row.reminders)
}

/// The event is created first, in the same calendar or in another, and then its series
/// skips the slot. One changed on its own is deleted there. Nobody is mailed.
#[tokio::test]
async fn it_is_created_before_its_series_skips_it() {
    let changed = Event {
        etag: Some("7".into()),
        ..event(&cal_core::override_id("ev-1", slot()), "cal-a")
    };
    for (rows, to, removed) in [
        (vec![weekly()], "cal-a", "skip ev-1 in cal-a on 2026-08-10"),
        (vec![weekly()], "cal-b", "skip ev-1 in cal-a on 2026-08-10"),
        (
            vec![weekly(), changed],
            "cal-b",
            "delete ev-1::rid::2026-08-10T08:00:00Z in cal-a",
        ),
    ] {
        let (store, provider) = served_by(Provider::default());
        caches(&store, &rows);
        store.heard.take();
        let made = detach_occurrence(&host(&store), leaving(("cal-a", "ev-1"), to)).await;
        let made = made.unwrap();
        assert_eq!((made.id.as_str(), &*made.calendar_id), ("made", to));
        assert_eq!(made.original_left_in, None);
        let created = format!("create Mine in {to}, 0 rows");
        assert_eq!(provider.asked(), [created.as_str(), removed]);
        assert_eq!(store.operations.list().unwrap().changes.len(), 0);
        assert!(store.heard.take().contains(&"written cal-a".to_string()));
    }
}

/// Guests the event invites hear that its slot is off: they would have both otherwise. So
/// does whoever hears of it only later, without another question.
#[tokio::test]
async fn the_guests_of_the_event_hear_that_its_slot_is_off() {
    let changed = event(&cal_core::override_id("ev-1", slot()), "cal-a");
    let skip = "skip ev-1 in cal-a on 2026-08-10, telling";
    let delete = "delete ev-1::rid::2026-08-10T08:00:00Z in cal-a, telling";
    for (rows, may_wait, removed) in [
        (vec![weekly()], true, skip),
        (vec![weekly()], false, skip),
        (vec![weekly(), changed], true, delete),
    ] {
        for busy in [&[][..], &["skip", "delete"]] {
            let (store, provider) = served_by(Provider {
                busy,
                ..Provider::default()
            });
            caches(&store, &rows);
            let mut detach = leaving(("cal-a", "ev-1"), "cal-a");
            detach.event.may_wait = may_wait;
            detach.event.event.attendees = vec!["ada@example.com".into()];
            detach.event.event.send_invitations = true;
            detach_occurrence(&host(&store), detach).await.unwrap();
            assert_eq!(provider.asked()[1..], [removed], "{may_wait} {busy:?}");
            let waits = store.operations.list().unwrap().changes;
            assert_eq!(waits.len(), busy.len().min(1));
            assert!(waits.iter().all(|it| it.state == OperationState::Waiting));
        }
    }
}

/// Guests of a series that invites by file hear of the gap by the file that is offered, and
/// not by mail from the provider as well.
#[tokio::test]
async fn guests_invited_by_file_get_no_mail_about_the_slot() {
    let (store, provider) = served_by(Provider::default());
    let by_file = Event {
        attendees: vec!["ada@example.com".into()],
        invites_by_file: true,
        ..weekly()
    };
    caches(&store, &[by_file]);
    let mut detach = leaving(("cal-a", "ev-1"), "cal-a");
    detach.event.event.attendees = vec!["ada@example.com".into()];
    detach.event.event.send_invitations = true;
    detach_occurrence(&host(&store), detach).await.unwrap();
    assert_eq!(provider.asked()[1..], ["skip ev-1 in cal-a on 2026-08-10"]);
}

/// A series of this device skips the slot at once, and the other devices are told both.
/// What cannot be written there is left, and nothing tries again.
#[tokio::test]
async fn a_series_of_this_device_skips_it() {
    for refuses in [false, true] {
        let (store, provider) = served_by(Provider::default());
        let home = local_calendar(&store, "Home");
        let mut series = local_event(&store, &home).await;
        series.recurrence = weekly().recurrence;
        let id = store.local.update_event(series).await.unwrap().id;
        if refuses {
            let refuses = "CREATE TRIGGER stays BEFORE UPDATE ON events
                           BEGIN SELECT RAISE(ABORT, 'no'); END";
            let shared = store.db.shared();
            shared.lock().unwrap().execute_batch(refuses).unwrap();
        }
        let made = detach_occurrence(&host(&store), leaving((&home, &id), "cal-b")).await;
        let failed = left(&home, OriginalDeletion::Failed);
        let expected = failed.filter(|_| refuses);
        assert_eq!(made.unwrap().original_left_in, expected);
        assert_eq!(provider.asked(), ["create Mine in cal-b, 0 rows"]);
        let there = store.local.get_event_by_id(&id).unwrap().unwrap();
        let skipped = there.recurrence.unwrap().exceptions;
        assert_eq!(skipped, [slot()][usize::from(refuses)..]);
        let updated = format!("event.updated {id}");
        assert_eq!(store.told().await, [updated][usize::from(refuses)..]);
    }
}

/// The event stands and its slot is still in the series: Aperio takes that out itself as
/// soon as the provider lets it, and what it turned down stays in the list.
#[tokio::test]
async fn a_slot_that_stays_is_taken_out_later() {
    let busy = Provider {
        busy: &["skip"],
        ..Provider::default()
    };
    let lost = Provider {
        lost: &["skip"],
        ..Provider::default()
    };
    let refused = Provider {
        refused: &["skip"],
        ..Provider::default()
    };
    let (waits, no) = (OriginalDeletion::Waits, OriginalDeletion::Refused);
    for (provider, deletion, state) in [
        (busy, waits, OperationState::Waiting),
        (lost, waits, OperationState::Waiting),
        (refused, no, OperationState::Refused),
    ] {
        let (store, _) = served_by(provider);
        caches(&store, &[weekly()]);
        let made = detach_occurrence(&host(&store), leaving(("cal-a", "ev-1"), "cal-a")).await;
        assert_eq!(made.unwrap().original_left_in, left("cal-a", deletion));
        let listed = store.operations.list().unwrap().changes;
        let listed: Vec<_> = listed.iter().map(|c| (c.of_a_move, c.state)).collect();
        assert_eq!(listed, [(true, state)]);
        // The answer says it already.
        assert_eq!(store.operations.news().unwrap().len(), 0);
    }
}

/// Aperio ended once the event stood, before the slot was taken out: that is done when it
/// runs again.
#[tokio::test]
async fn a_slot_is_taken_out_though_aperio_ended() {
    let (store, provider) = served_by(Provider {
        stands: Some(weekly()),
        ..Provider::default()
    });
    caches(&store, &[weekly()]);
    let slot = crate::reminders::occurrence_at(&weekly(), slot()).unwrap();
    let replaces = Replaces {
        account: ACC,
        list: "cal-a",
        item: &slot,
        apart: &[],
        yours: &[],
        unread: false,
    };
    let create = leaving(("cal-a", "ev-1"), "cal-b").event;
    let made = create_in_place_of(&host(&store), create, Of::Original(replaces)).await;
    let (made, deletion) = made.unwrap();
    assert_eq!((made.pending, deletion.is_some()), (None, true));
    drop(deletion);
    provider.asked();
    store.operations.run(Run::Due).await;
    let asked = provider.asked();
    assert_eq!(asked, ["skip ev-1 in cal-a on 2026-08-10"]);
}

/// An event the provider turns down leaves the series whole, and what belongs to it.
#[tokio::test]
async fn a_failed_creation_leaves_the_series_whole() {
    let (store, provider) = served_by(Provider {
        refused: &["create"],
        ..Provider::default()
    });
    caches(&store, &[weekly()]);
    tie(&store, "cal-a", "ev-1");
    let made = detach_occurrence(&host(&store), leaving(("cal-a", "ev-1"), "cal-b")).await;
    assert!(made.is_err(), "{made:?}");
    assert_eq!(provider.asked(), ["create Mine in cal-b, 0 rows"]);
    assert_eq!(store.operations.list().unwrap().changes.len(), 0);
    assert_eq!(tied(&store), both("cal-a ev-1"));
}

/// One that waits has its private reminders already, and both calendars are read again.
/// Nobody asks its provider to take the slot out before it stands. One that leaves a
/// series of this device does not wait: nothing would take the slot out there later.
#[tokio::test]
async fn a_creation_that_waits_leaves_the_slot_for_later() {
    let busy = || Provider {
        busy: &["create"],
        ..Provider::default()
    };
    let (store, provider) = served_by(busy());
    caches(&store, &[weekly()]);
    tie(&store, "cal-a", "ev-1");
    store.heard.take();
    let made = detach_occurrence(&host(&store), leaving(("cal-a", "ev-1"), "cal-b")).await;
    let made = made.unwrap();
    assert!(made.pending.is_some());
    assert_eq!(made.original_left_in, None);
    assert_eq!(private(&store, "cal-b", &made.id), Some(vec![minutes(10)]));
    assert_eq!(provider.asked(), ["create Mine in cal-b, 0 rows"]);
    let heard = store.heard.take();
    for calendar in ["written cal-a", "written cal-b"] {
        assert!(heard.contains(&calendar.to_string()), "{heard:?}");
    }

    let (store, _) = served_by(busy());
    let home = local_calendar(&store, "Home");
    let mut series = local_event(&store, &home).await;
    series.recurrence = weekly().recurrence;
    let id = store.local.update_event(series).await.unwrap().id;
    let made = detach_occurrence(&host(&store), leaving((&home, &id), "cal-b")).await;
    assert!(made.is_err(), "{made:?}");
    assert_eq!(store.operations.list().unwrap().changes.len(), 0);
    let there = store.local.get_event_by_id(&id).unwrap().unwrap();
    assert!(there.recurrence.unwrap().exceptions.is_empty());
}

/// It rings as the series does here, or as somebody chose for it; the series keeps its
/// own. Its group and its meeting stay the series' too.
#[tokio::test]
async fn it_takes_the_private_reminders_along() {
    for (chosen, rings) in [
        (None, Some(vec![minutes(10)])),
        (Some(vec![minutes(45)]), Some(vec![minutes(45)])),
        (Some(Vec::new()), None),
    ] {
        let (store, _) = served_by(Provider::default());
        caches(&store, &[weekly()]);
        tie(&store, "cal-a", "ev-1");
        let shared = store.db.shared();
        let meetings = MeetingsRepo::new(&shared);
        meetings
            .bind("ev-1", "rooms", "m-1", "https://meet")
            .unwrap();
        let detach = Detach {
            private_reminders: chosen,
            ..leaving(("cal-a", "ev-1"), "cal-b")
        };
        detach_occurrence(&host(&store), detach).await.unwrap();
        assert_eq!(private(&store, "cal-b", "made"), rings);
        assert_eq!(private(&store, "cal-a", "ev-1"), Some(vec![minutes(10)]));
        assert_eq!(tied(&store).0, ["cal-a ev-1"]);
        let bound = meetings.list().unwrap();
        let bound: Vec<_> = bound.iter().map(|row| row.event_id.as_str()).collect();
        assert_eq!(bound, ["ev-1"]);
    }
}

/// Also those still kept under the name the series was shown by, before it stood.
#[tokio::test]
async fn it_finds_the_reminders_under_the_name_the_series_was_shown_by() {
    let (store, _) = served_by(Provider::default());
    caches(&store, &[weekly()]);
    let request = Some("7f0c5a52-3a0e-4d0b-9f3a-6a1f6f1f2d11");
    let operations = &store.operations;
    let shown = operations.new_event("cal-a", new_event("Mine"), request).id;
    operations.answered(request, (ACC, "cal-a"), "ev-1");
    tie(&store, "cal-a", &shown);
    let detach = leaving(("cal-a", &shown), "cal-b");
    detach_occurrence(&host(&store), detach).await.unwrap();
    assert_eq!(private(&store, "cal-b", "made"), Some(vec![minutes(10)]));
}

/// Its colour stays with it on this device where the calendar stores none.
#[tokio::test]
async fn it_keeps_its_colour_here() {
    for stores in [false, true] {
        let (store, _) = served_by(Provider::default());
        let listed = ["cal-a", "cal-b"].map(|id| Calendar {
            supports_event_color: stores,
            ..calendar(id)
        });
        store.cache.replace_calendars(ACC, &listed).unwrap();
        caches(&store, &[weekly()]);
        let red = store.local.create_color_label("Red", "#ff0000").unwrap().id;
        let mut detach = leaving(("cal-a", "ev-1"), "cal-b");
        detach.event.event.color_label = Some(red);
        detach_occurrence(&host(&store), detach).await.unwrap();
        let shared = store.db.shared();
        let kept = OverridesRepo::new(&shared).list_event_color_overrides();
        let kept: Vec<_> = kept.unwrap().into_iter().map(|row| row.event_id).collect();
        assert_eq!(kept, vec!["made"; usize::from(!stores)]);
    }
}

/// What waits for the series goes first, and where that is turned down nothing is created.
#[tokio::test]
async fn what_waits_for_the_series_goes_first() {
    for refused in [&[][..], &["update"][..]] {
        let (store, provider) = served_by(Provider {
            stands: Some(weekly()),
            refused,
            ..Provider::default()
        });
        caches(&store, &[weekly()]);
        store.operations.pause(ACC, true).unwrap();
        let edit = EventSave {
            event: Event {
                title: "Renamed".into(),
                ..weekly()
            },
            previous_calendar_id: None,
            before: Some(weekly()),
            changed_occurrences: Vec::new(),
            may_wait: true,
            kept: None,
        };
        update_event(&host(&store), edit).await.unwrap();
        store.operations.pause(ACC, false).unwrap();
        provider.asked();
        let made = detach_occurrence(&host(&store), leaving(("cal-a", "ev-1"), "cal-b")).await;
        let asked = provider.asked();
        assert_eq!(asked[0], "update ev-1 in cal-a", "{asked:?}");
        assert_eq!(made.is_ok(), refused.is_empty(), "{made:?}");
        let rest = [
            "create Mine in cal-b, 0 rows",
            "skip ev-1 in cal-a on 2026-08-10",
        ];
        assert_eq!(asked[1..], rest[..if refused.is_empty() { 2 } else { 0 }]);
    }
}
