//! A series that is split: what is written in which order, and what a failure leaves.

use cal_core::{ErrorClass, Reminder, ReminderKind, WriteRefusal};

use super::*;

const ENDS: &str = "FREQ=WEEKLY;UNTIL=20260809T235959Z";

/// "ev-1" of "cal-a", every week with a guest, as it was opened.
fn weekly() -> Event {
    Event {
        etag: Some("7".into()),
        attendees: vec!["ada@example.org".into()],
        recurrence: Some(EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: Vec::new(),
        }),
        ..event("ev-1", "cal-a")
    }
}

/// Split `opened` ahead of 10 August. "Mine" of `to` goes on from there; nobody is mailed.
fn cut(opened: Event, to: &str) -> SeriesSplit {
    SeriesSplit {
        opened,
        head_rule: ENDS.into(),
        cut_at: "2026-08-10T08:00:00Z".parse().unwrap(),
        tells: false,
        tail: EventCreate {
            calendar_id: to.into(),
            event: new_event("Mine"),
            use_calendar_defaults: false,
            may_wait: false,
            asked: Asked::default(),
        },
        private_reminders: None,
        kept: None,
    }
}

/// The store with the series at a provider that has it as it was opened.
fn serves(provider: Provider) -> (Store, Arc<Provider>) {
    let (store, provider) = served_by(Provider {
        stands: Some(weekly()),
        ..provider
    });
    caches(&store, &[weekly()]);
    store.heard.take();
    (store, provider)
}

/// Split it into "cal-b", where the guests of the new series are mailed. What became of
/// it, and what the provider was asked.
async fn splits(provider: Provider) -> (cal_core::Result<SeriesSplitOutcome>, Vec<String>) {
    let (store, provider) = serves(provider);
    let mut split = cut(weekly(), "cal-b");
    split.tail.event.send_invitations = true;
    let outcome = split_series(&host(&store), split).await;
    // Whatever failed is said by the outcome: nothing of it waits.
    assert_eq!(store.operations.list().unwrap().changes.len(), 0);
    (outcome, provider.asked())
}

const CREATED: &str = "create Mine in cal-b, 0 rows";
const ENDED: &str = "update ev-1 in cal-a";
const DELETED: &str = "delete made in cal-b, telling";

/// The new series stands before the old one ends, which keeps all but its rule. Whether its
/// guests are told is said apart.
#[tokio::test]
async fn the_new_series_stands_before_the_old_one_ends() {
    for (to, tells) in [("cal-a", false), ("cal-b", true)] {
        let (store, provider) = serves(Provider::default());
        let split = SeriesSplit {
            tells,
            ..cut(weekly(), to)
        };
        let outcome = split_series(&host(&store), split).await.unwrap();
        let SeriesSplitOutcome::Done { head, tail } = outcome else {
            panic!("{outcome:?}")
        };
        assert_eq!((tail.id.as_str(), &*tail.calendar_id), ("made", to));
        let ended = Event {
            recurrence: Some(EventRecurrence {
                rrule: ENDS.into(),
                exceptions: Vec::new(),
            }),
            send_invitations: tells,
            keep_attendees: true,
            truncate_tail_overrides: true,
            ..weekly()
        };
        assert_eq!(*head, ended);
        let created = format!("create Mine in {to}, 0 rows");
        assert_eq!(provider.asked(), [created.as_str(), ENDED]);
        assert!(store.heard.take().contains(&"written cal-a".to_string()));
    }
}

/// A series of this device is split the same way, and the other devices are told of both.
#[tokio::test]
async fn a_series_of_this_device_is_split() {
    let (store, _) = served_by(Provider::default());
    let home = local_calendar(&store, "Home");
    let mut series = local_event(&store, &home).await;
    series.recurrence = weekly().recurrence;
    let opened = store.local.update_event(series).await.unwrap();
    let split = split_series(&host(&store), cut(opened.clone(), &home)).await;
    let SeriesSplitOutcome::Done { tail, .. } = split.unwrap() else {
        panic!("it is split")
    };
    let there = store.local.get_event_by_id(&opened.id).unwrap().unwrap();
    assert_eq!(there.recurrence.unwrap().rrule, ENDS);
    let told = [
        format!("event.created {}", tail.id),
        format!("event.updated {}", opened.id),
    ];
    assert_eq!(store.told().await, told);
}

/// Somebody changed it since it was opened, or it does not repeat: nothing is written.
#[tokio::test]
async fn a_series_that_is_not_as_it_was_opened_is_left_alone() {
    let older = Event {
        etag: Some("6".into()),
        title: "Older".into(),
        ..weekly()
    };
    let single = Event {
        recurrence: None,
        ..weekly()
    };
    for opened in [older, single] {
        let (store, provider) = serves(Provider::default());
        let split = split_series(&host(&store), cut(opened.clone(), "cal-b")).await;
        let err = split.unwrap_err();
        let expected = match opened.recurrence {
            Some(_) => ErrorClass::Conflict,
            None => ErrorClass::InvalidInput,
        };
        assert_eq!(err.class(), expected);
        assert_eq!(provider.asked(), [""; 0]);
    }
}

/// The new series is not created: the old one goes on. Where nobody knows whether it was,
/// the outcome says that, and nothing is cut either.
#[tokio::test]
async fn a_new_series_that_failed_leaves_the_old_one_whole() {
    let refused = Provider {
        refused: &["create"],
        ..Provider::default()
    };
    let (outcome, asked) = splits(refused).await;
    assert_eq!(outcome.unwrap_err().class(), ErrorClass::Forbidden);
    assert_eq!(asked, [CREATED]);

    let lost = Provider {
        lost: &["create"],
        ..Provider::default()
    };
    let (outcome, asked) = splits(lost).await;
    let SeriesSplitOutcome::TailUnsure { failure } = outcome.unwrap() else {
        panic!("it may stand")
    };
    assert_eq!(failure.class, ErrorClass::Network);
    assert_eq!(asked, [CREATED]);
}

/// The cut is turned down: the new series is deleted again, and its guests hear of that.
#[tokio::test]
async fn a_refused_cut_takes_the_new_series_back() {
    for (busy, refused) in [(&["update"][..], &[][..]), (&[][..], &["update"][..])] {
        let (outcome, asked) = splits(Provider {
            busy,
            refused,
            ..Provider::default()
        })
        .await;
        let SeriesSplitOutcome::TakenBack { failure } = outcome.unwrap() else {
            panic!("it is taken back")
        };
        let as_busy = failure.refusal == Some(WriteRefusal::ProviderBusy);
        assert_eq!(
            (failure.class, as_busy),
            (ErrorClass::Forbidden, !busy.is_empty())
        );
        assert_eq!(asked, [CREATED, ENDED, DELETED]);
    }
}

/// Without an answer to the cut, the new series may be all there is from there on.
#[tokio::test]
async fn a_cut_without_an_answer_keeps_the_new_series() {
    let (outcome, asked) = splits(Provider {
        lost: &["update"],
        ..Provider::default()
    })
    .await;
    let SeriesSplitOutcome::Unsure { tail, failure } = outcome.unwrap() else {
        panic!("nobody knows")
    };
    assert_eq!(
        (tail.id.as_str(), failure.class),
        ("made", ErrorClass::Network)
    );
    assert_eq!(asked, [CREATED, ENDED]);
}

/// The cut is turned down and the new series cannot be deleted either: both stand, and what
/// is said is why the cut failed.
#[tokio::test]
async fn a_new_series_that_stays_is_said_with_the_reason_of_the_cut() {
    for (lost, unreached) in [(&["delete"][..], &[][..]), (&[][..], &["delete"][..])] {
        let (outcome, asked) = splits(Provider {
            refused: &["update"],
            lost,
            unreached,
            ..Provider::default()
        })
        .await;
        let SeriesSplitOutcome::Twice { failure } = outcome.unwrap() else {
            panic!("both stand")
        };
        assert_eq!(failure.class, ErrorClass::Forbidden);
        assert_eq!(asked, [CREATED, ENDED, DELETED]);
    }
}

/// The connection went once the new series stood. Whoever reads "both stand" would delete
/// it, and the cut may still be made up for by hand: it is said as unsure. Back in time for
/// the deletion, it is taken back.
#[tokio::test]
async fn a_connection_that_went_in_between_keeps_both() {
    for (unreached, stays) in [(&["update", "delete"][..], true), (&["update"][..], false)] {
        let (outcome, asked) = splits(Provider {
            unreached,
            ..Provider::default()
        })
        .await;
        let failure = match outcome.unwrap() {
            SeriesSplitOutcome::Unsure { failure, .. } if stays => failure,
            SeriesSplitOutcome::TakenBack { failure } if !stays => failure,
            other => panic!("{other:?}"),
        };
        assert_eq!(failure.class, ErrorClass::Unreached);
        assert_eq!(asked, [CREATED, ENDED, DELETED]);
    }
}

/// The private reminders the editor chose are the new series', else those of the old one,
/// which keeps its own, its group and its meeting. One taken back leaves nothing here.
#[tokio::test]
async fn it_takes_along_what_only_this_device_has() {
    let ten = |minutes_before| Reminder {
        kind: ReminderKind::Relative { minutes_before },
        sound: None,
    };
    for (chosen, refused, rings) in [
        (None, &[][..], Some(vec![ten(10)])),
        (Some(vec![ten(45)]), &[][..], Some(vec![ten(45)])),
        (Some(Vec::new()), &[][..], None),
        (None, &["update"][..], Some(Vec::new())),
    ] {
        let (store, _) = serves(Provider {
            refused,
            ..Provider::default()
        });
        tie(&store, "cal-a", "ev-1");
        let red = store.local.create_color_label("Red", "#ff0000").unwrap().id;
        let mut split = SeriesSplit {
            private_reminders: chosen,
            ..cut(weekly(), "cal-b")
        };
        split.tail.event.color_label = Some(red);
        split_series(&host(&store), split).await.unwrap();
        // Whoever read the new series before its reminders stood reads it again.
        if refused.is_empty() {
            let heard = store.heard.take();
            let read = heard.iter().filter(|said| *said == "written cal-b");
            let rings = rings.as_ref().is_some_and(|row| !row.is_empty());
            assert_eq!(read.count(), 1 + usize::from(rings), "{heard:?}");
        }

        let shared = store.db.shared();
        let private = |calendar, id| {
            let row = EventRemindersRepo::new(&shared).get(calendar, id).unwrap();
            row.map(|row| row.reminders)
        };
        assert_eq!(private("cal-b", "made"), rings);
        assert_eq!(private("cal-a", "ev-1"), Some(vec![ten(10)]));
        assert_eq!(tied(&store).0, ["cal-a ev-1"]);
        let coloured = OverridesRepo::new(&shared).list_event_color_overrides();
        let coloured = coloured.unwrap().into_iter().map(|row| row.event_id);
        let expected = vec!["made"; usize::from(refused.is_empty())];
        assert_eq!(coloured.collect::<Vec<_>>(), expected);
    }
}
