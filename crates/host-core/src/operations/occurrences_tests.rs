//! Changed and deleted occurrences that wait: each by itself, after what waits of its
//! series.

use chrono::TimeZone;

use super::*;
use crate::cache::series_rows;
use crate::event_save::skip_occurrence;
use crate::operations::days;

/// "Standup" of the 10th, and of the 17th, as an editor opens it.
pub(super) const TENTH: &str = "Standup::rid::2026-08-10T08:00:00Z";
pub(super) const SEVENTEENTH: &str = "Standup::rid::2026-08-17T08:00:00Z";

/// A fixture with a row for the occurrence of the 10th, or without one.
pub(super) fn standup(has_row: bool) -> Fixture {
    match has_row {
        true => Fixture::with(Diary::default(), &[moved_occurrence()]),
        false => Fixture::new(),
    }
}

impl Fixture {
    /// The occurrence `id` as an editor opens it now: with its own row, or as the series
    /// shows it, under the version of that.
    fn opened(&self, id: &str) -> Event {
        let (series, slot) = cal_core::split_override_id(id).unwrap().unwrap();
        let shown = self.shown_in(august());
        let own = shown.iter().find(|row| names_the_same(&row.id, id, false));
        own.cloned().unwrap_or_else(|| {
            let series = shown.iter().find(|row| row.id == series).unwrap();
            Event {
                id: id.into(),
                etag: series.etag.clone(),
                pending: series.pending,
                ..occurrence_at(series, slot).unwrap()
            }
        })
    }

    async fn saves_one(
        &self,
        id: &str,
        change: impl FnOnce(&mut Event),
    ) -> cal_core::Result<Event> {
        self.saves_over(self.opened(id), change).await
    }

    pub(super) async fn skips(&self, slot: &str) -> Option<Event> {
        let host = self.host();
        let skipped = skip_occurrence(&host, "Standup", at(slot), CAL, false, None);
        skipped.await.unwrap()
    }

    /// What stands of the occurrence `id` at its provider.
    fn there(&self, id: &str) -> Option<Event> {
        let rows = self.diary.rows.lock().unwrap();
        let mut rows = rows.iter();
        rows.find(|row| names_the_same(&row.id, id, false)).cloned()
    }

    /// Somebody else has made `theirs` of the occurrence `id` there.
    pub(super) fn puts(&self, id: &str, theirs: Event) {
        let mut rows = self.diary.rows.lock().unwrap();
        rows.retain(|row| !names_the_same(&row.id, id, false));
        rows.push(theirs.as_read());
    }

    /// The slots "Standup" skips at its provider.
    pub(super) fn skipped(&self) -> Vec<DateTime<Utc>> {
        let series = self.diary.row("Standup").unwrap();
        series.recurrence.unwrap().exceptions
    }

    /// The mark of the event `id`, and `None` where it is not shown at all.
    pub(super) fn mark(&self, id: &str) -> Option<Option<PendingMark>> {
        let shown = self.shown_in(august());
        let mut shown = shown.into_iter().filter(|row| !row.cancelled);
        shown
            .find(|row| names_the_same(&row.id, id, false))
            .map(|row| row.pending)
    }
}

/// Without a connection a changed occurrence is kept and shown, with a row of its own or
/// none, and its series stays as it is. Later the series is read, and only the
/// occurrence written.
#[tokio::test]
async fn a_changed_occurrence_waits() {
    for has_row in [false, true] {
        let f = standup(has_row);
        f.offline();
        let shown = f.saves_one(TENTH, title("Retro")).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::NotSent));
        assert_eq!(shown.title, "Retro");
        assert_eq!(f.opened(TENTH), shown);
        assert_eq!(f.mark("Standup"), Some(None), "the series is as it was");
        let listed = f.listed().remove(0);
        let start = if has_row { "10T14:00" } else { "10T08:00" };
        assert_eq!(listed.occurrence, Some(at(start)));
        assert_eq!(listed.title, "Retro");

        assert_eq!(f.later().await, ["read Standup", "save Retro"], "{has_row}");
        assert_eq!(f.states(), [OperationState::Landed]);
        let there = f.there(TENTH).unwrap();
        assert_eq!((there.title.as_str(), there.start), ("Retro", at(start)));
        assert_eq!(f.opened(TENTH), there);
        assert!(f.skipped().is_empty());
    }
}

/// A deleted occurrence stays in sight, marked, until its deletion arrived. One without
/// a row is named by its slot. From then on the series skips it.
#[tokio::test]
async fn a_deleted_occurrence_waits() {
    for has_row in [false, true] {
        let f = standup(has_row);
        f.offline();
        let shown = match has_row {
            true => f.deletes(&moved_occurrence().id).await.unwrap(),
            false => f.skips("10T08:00").await,
        };
        assert_eq!(shown.unwrap().pending, Some(PendingMark::Deleting));
        assert_eq!(f.mark(TENTH), Some(Some(PendingMark::Deleting)));
        assert_eq!(f.mark("Standup"), Some(None));

        let gone = match has_row {
            true => "delete Standup::rid::2026-08-10T08:00:00+00:00 in cal-a",
            false => "skip Standup on 2026-08-10",
        };
        assert_eq!(f.later().await, ["read Standup", gone]);
        assert_eq!(f.states(), [OperationState::Landed]);
        assert_eq!(f.mark(TENTH), None);
        assert_eq!(f.skipped(), [at("10T08:00")]);
        let shown = f.shown("Standup").unwrap().recurrence.unwrap();
        assert_eq!(shown.exceptions, [at("10T08:00")], "until it is read again");
    }
}

/// Its provider brings the deleted occurrences at `slots` back with a save of the series,
/// and has no time to delete them again.
pub(super) fn leaves_back(slots: &[&str]) -> Diary {
    Diary {
        leaves_back: slots.iter().map(|slot| at(slot)).collect(),
        ..Diary::default()
    }
}

/// A deleted occurrence that came back with a save of its series is deleted again as soon
/// as its provider has time: its deletion waits like one of yours.
#[tokio::test]
async fn a_deleted_occurrence_that_came_back_is_deleted_later() {
    for waits in [false, true] {
        // The series does not take place on the 11th, so nothing came back there.
        let f = Fixture::with(leaves_back(&["10T08:00", "11T08:00"]), &[]);
        f.skips("10T08:00").await;
        assert_eq!(f.skipped(), [at("10T08:00")]);
        let before = f.states().len();
        if waits {
            f.offline();
        }
        let saved = f.saves("Standup", title("Daily")).await.unwrap();
        if waits {
            assert_eq!(f.mark(TENTH), None);
            assert_eq!(f.later().await[..2], ["read Standup", "save Daily"]);
        } else {
            assert_eq!(saved.deletions_left, [at("10T08:00")]);
        }
        let open = |f: &Fixture| f.states().iter().filter(|state| state.is_open()).count();
        if !waits {
            assert_eq!((f.states().len(), open(&f)), (before + 1, 1));
            assert_eq!(f.mark(TENTH), Some(Some(PendingMark::Deleting)));
            assert!(f.skipped().is_empty());
            let shown = f.shown("Standup").unwrap();
            assert!(shown.deletions_left.is_empty(), "a row keeps none");

            // It is not there twice after the next save.
            f.saves("Standup", title("Weekly")).await.unwrap();
            assert_eq!(open(&f), 1);
        }
        f.later().await;
        assert_eq!(open(&f), 0);
        assert_eq!(f.skipped(), [at("10T08:00")]);
        assert_eq!(f.mark(TENTH), None);
    }
}

/// An occurrence that waits is made over its series as you see it, so it goes out after
/// what waits of that.
#[tokio::test]
async fn an_occurrence_waits_for_its_series() {
    let f = Fixture::new();
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.diary.asked();
    let shown = f.saves_one(TENTH, place("Turin")).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(shown.title, "Daily");
    assert_eq!(f.diary.asked(), [] as [String; 0], "nothing overtakes it");
    let behind: Vec<bool> = (f.listed().iter())
        .map(|change| change.behind_another)
        .collect();
    assert_eq!(behind, [false, true]);

    let asked = f.later().await;
    let saves = ["save Daily", "save Daily"];
    let saved = asked.iter().filter(|call| call.starts_with("save"));
    assert_eq!(saved.collect::<Vec<_>>(), saves, "{asked:?}");
    assert_eq!(f.states(), [OperationState::Landed; 2]);
    let there = f.there(TENTH).unwrap();
    assert_eq!(there.location.as_deref(), Some("Turin"));
    assert_eq!(f.diary.row("Standup").unwrap().location, None);
}

/// An editor stood open from before an occurrence was changed and that waited. What the
/// change took along of somebody else's is not to be overwritten unseen; what you
/// changed yourself is.
#[tokio::test]
async fn what_a_waiting_change_took_along_stays_somebody_elses() {
    let to_title: fn(&mut Event) = |row| row.title = "Sync".into();
    let to_place: fn(&mut Event) = |row| row.location = Some("Genoa".into());
    for (edit, lands) in [(to_title, true), (to_place, false)] {
        let f = Fixture::new();
        let (series, open) = (f.shown("Standup"), f.opened(TENTH));
        f.offline();
        f.saves_one(TENTH, title("Retro")).await.unwrap();
        let theirs = Event {
            location: Some("Turin".into()),
            etag: Some("7".into()),
            ..open.clone()
        };
        f.diary.rows.lock().unwrap().push(theirs);
        f.later().await;
        let mut event = open;
        edit(&mut event);
        let save = EventSave {
            event,
            previous_calendar_id: Some(CAL.into()),
            before: series,
            changed_occurrences: Vec::new(),
            may_wait: true,
            kept: None,
        };
        let saved = update_event(&f.host(), save).await;
        assert_eq!(saved.is_ok(), lands, "{saved:?}");
        let there = f.there(TENTH).unwrap();
        let expected = if lands { "Sync" } else { "Retro" };
        assert_eq!(there.title, expected);
        assert_eq!(there.location.as_deref(), Some("Turin"));
    }
}

/// You give the change of the series up: of the occurrence only what you changed on it
/// alone is sent.
#[tokio::test]
async fn an_occurrence_goes_on_without_its_series() {
    let f = Fixture::new();
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.saves_one(TENTH, place("Turin")).await.unwrap();
    let series = f.listed().remove(0);
    assert_eq!(series.title, "Daily");
    assert!(f.operations.discard(&series.id).unwrap());
    let shown = f.opened(TENTH);
    assert_eq!(shown.title, "Standup");
    assert_eq!(shown.location.as_deref(), Some("Turin"));
    assert_eq!(f.later().await, ["read Standup", "save Standup"]);
    assert_eq!(f.there(TENTH).unwrap().title, "Standup");
}

/// With the deletion of its series nothing is left of what waits of an occurrence. What
/// has arrived stays in the list.
#[tokio::test]
async fn a_deleted_series_ends_what_waits_of_its_occurrences() {
    let f = Fixture::new();
    f.offline();
    f.saves_one(SEVENTEENTH, title("Retro")).await.unwrap();
    f.later().await;
    f.offline();
    f.saves_one(TENTH, title("Retro")).await.unwrap();
    f.offline();
    f.deletes("Standup").await.unwrap();
    assert_eq!(f.mark(TENTH), Some(Some(PendingMark::Deleting)));
    let gone = f.later().await;
    assert_eq!(gone, ["read Standup", "delete Standup in cal-a"]);
    assert_eq!(f.states(), [OperationState::Landed; 2]);
    assert_eq!(f.shown_in(august()).len(), 1, "only the other event");
}

/// You change one occurrence of a series you deleted: you keep the series. Deleting one
/// keeps none of it.
#[tokio::test]
async fn a_changed_occurrence_keeps_its_series() {
    for keeps in [true, false] {
        let f = Fixture::new();
        f.offline();
        f.deletes("Standup").await.unwrap();
        f.diary.asked();
        if keeps {
            f.saves_one(TENTH, title("Retro")).await.unwrap();
            assert_eq!(f.diary.asked(), ["save Retro"]);
            assert_eq!(f.mark("Standup"), Some(None));
            assert_eq!(f.there(TENTH).unwrap().title, "Retro");
            assert!(f.listed().is_empty());
        } else {
            let shown = f.skips("10T08:00").await.unwrap();
            assert_eq!(shown.pending, Some(PendingMark::Deleting));
            assert_eq!(f.mark("Standup"), Some(Some(PendingMark::Deleting)));
            f.later().await;
            assert_eq!(f.diary.row("Standup"), None);
            assert_eq!(f.states(), [OperationState::Landed]);
        }
    }
}

/// Another time for a series cannot wait beside a changed occurrence of it, arrived or
/// not: only its provider knows what becomes of that. What waits is sent first.
#[tokio::test]
async fn a_series_is_not_moved_later_beside_a_waiting_occurrence() {
    let f = Fixture::new();
    f.offline();
    f.saves_one(TENTH, title("Retro")).await.unwrap();
    f.offline();
    f.diary.asked();
    let failed = f.saves("Standup", from("04T10:00")).await.unwrap_err();
    assert_eq!(failed.landed(), Landed::Never);
    assert_eq!(f.diary.asked(), ["read Standup", "save Retro"]);
    assert_eq!(f.states(), [OperationState::Waiting]);

    f.saves("Standup", from("04T10:00")).await.unwrap();
    let asked = ["read Standup", "save Retro", "save Standup"];
    assert_eq!(f.diary.asked(), asked);
    assert_eq!(f.diary.row("Standup").unwrap().start, at("04T10:00"));

    // Its title can wait.
    f.offline();
    f.saves_one(
        SEVENTEENTH
            .replace("T08", "T10")
            .replace("17", "18")
            .as_str(),
        title("Retro"),
    )
    .await
    .unwrap();
    f.offline();
    let shown = f.saves("Standup", title("Daily")).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
}

/// Where a change takes an occurrence, it is shown. In its old place, on whatever day
/// that is asked for, its series shows nothing.
#[tokio::test]
async fn an_occurrence_is_shown_where_you_put_it() {
    let f = Fixture::new();
    f.offline();
    f.saves_one(TENTH, from("12T10:00")).await.unwrap();
    let shown = f.shown_in(day(12));
    assert_eq!(shown.len(), 2, "with its series: {shown:?}");
    let own = shown.iter().find(|row| row.id == TENTH).unwrap();
    assert_eq!((own.start, own.cancelled), (at("12T10:00"), false));
    let there = f.shown_in(day(10));
    let own = there.iter().find(|row| row.id == TENTH).unwrap();
    assert!(own.cancelled, "it stands there as a deleted one: {own:?}");
}

/// Somebody else changed the occurrence meanwhile: what you did not change stays, the
/// same thing changed twice asks, and so does a deletion of one that was moved.
#[tokio::test]
async fn somebody_else_changed_the_occurrence_too() {
    for has_row in [false, true] {
        for (deletes, state) in [
            (false, OperationState::Landed),
            (false, OperationState::Question),
            (true, OperationState::Question),
        ] {
            let f = standup(has_row);
            let before = f.opened(TENTH);
            f.offline();
            match deletes {
                true => f.skips("10T08:00").await.map(drop).unwrap(),
                false => f.saves_one(TENTH, title("Mine")).await.map(drop).unwrap(),
            }
            let theirs = Event {
                etag: Some("7".into()),
                ..before
            };
            let theirs = match state {
                OperationState::Landed => Event {
                    location: Some("Turin".into()),
                    ..theirs
                },
                _ => Event {
                    title: "Theirs".into(),
                    start: at("11T14:00"),
                    end: at("11T15:00"),
                    ..theirs
                },
            };
            f.puts(TENTH, theirs);
            f.later().await;
            assert_eq!(f.states(), [state], "{has_row} {deletes}");
            let there = f.there(TENTH).unwrap();
            if state == OperationState::Landed {
                assert_eq!(there.title, "Mine");
                assert_eq!(there.location.as_deref(), Some("Turin"));
                continue;
            }
            assert_eq!(there.title, "Theirs");
            let id = f.listed().remove(0).id;
            assert!(f.operations.decide(&id, true).unwrap());
            f.later().await;
            assert_eq!(f.states(), [OperationState::Landed]);
            match deletes {
                true => assert_eq!(f.there(TENTH), None),
                false => assert_eq!(f.there(TENTH).unwrap().title, "Mine"),
            }
        }
    }
}

/// The occurrence takes place no more at its provider: somebody deleted it, or gave the
/// series other days. Your deletion is done then, and your change has no place.
#[tokio::test]
async fn an_occurrence_that_is_gone_there() {
    for moved in [false, true] {
        for deletes in [false, true] {
            let f = Fixture::new();
            f.offline();
            match deletes {
                true => f.skips("10T08:00").await.map(drop).unwrap(),
                false => f.saves_one(TENTH, title("Mine")).await.map(drop).unwrap(),
            }
            f.diary.elsewhere("Standup", |row| match moved {
                true => from("05T10:00")(row),
                false => row.recurrence = weekly(&["10T08:00"]),
            });
            assert_eq!(f.later().await, ["read Standup"]);
            let state = match deletes {
                true => OperationState::Landed,
                false => OperationState::Refused,
            };
            assert_eq!(f.states(), [state], "{moved} {deletes}");
        }
    }
}

/// A guest who came to the series is in every occurrence of it: you are asked before
/// your change might be mailed.
#[tokio::test]
async fn an_occurrence_of_what_became_a_meeting_is_a_question() {
    let f = Fixture::new();
    f.offline();
    f.saves_one(TENTH, title("Mine")).await.unwrap();
    f.diary.elsewhere("Standup", guest);
    assert_eq!(f.later().await, ["read Standup"]);
    assert_eq!(f.states(), [OperationState::Question]);

    assert!(!f.listed()[0].asks_for_mail, "somebody else changed it");

    // One that was a meeting when you changed it asks for the mail alone.
    let f = Fixture::new();
    f.diary.elsewhere("Standup", guest);
    f.reads("Standup");
    f.offline();
    f.saves_one(TENTH, title("Mine")).await.unwrap();
    assert_eq!(f.later().await, ["read Standup"]);
    assert_eq!(f.states(), [OperationState::Question]);
    assert!(f.listed()[0].asks_for_mail);
}

/// A series moved or copied elsewhere takes along what waits of its occurrences: a
/// changed one as you see it, a deleted one not at all. One whose change was turned away
/// is as its series has it. Whoever makes a part of the series anew sees the same.
#[tokio::test]
async fn a_series_is_read_with_what_waits_of_its_occurrences() {
    let f = standup(true);
    f.offline();
    let thirty_first = TENTH.replace("08-10", "08-31");
    f.saves_one(&thirty_first, title("Never")).await.unwrap();
    f.answers(Answer::Fails(Error::Forbidden("no".into())));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Refused]);
    f.offline();
    f.saves_one(TENTH, title("Retro")).await.unwrap();
    f.offline();
    f.saves_one(SEVENTEENTH, title("Review")).await.unwrap();
    f.offline();
    f.skips("24T08:00").await.unwrap();
    let series = f.diary.row("Standup").unwrap();
    let rows = vec![moved_occurrence()];
    let read = f.store.cache.shown_series(ACC, series, rows);
    let (series, mut rows) = read.unwrap();
    rows.sort_by_key(|row| row.start);
    let titles: Vec<_> = rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["Retro", "Review"]);
    assert_eq!(series.recurrence.unwrap().exceptions, [at("24T08:00")]);

    let shown = f.shown("Standup").unwrap().recurrence.unwrap();
    assert_eq!(shown.exceptions, [at("24T08:00")]);
    let apart = series_rows(&f.store.registry, &f.store.cache, CAL, "Standup");
    let mut apart = apart.unwrap().rows;
    apart.sort_by_key(|row| row.start);
    let apart: Vec<_> = (apart.iter())
        .map(|row| (row.title.as_str(), row.cancelled))
        .collect();
    let deleted = ("Standup", true);
    assert_eq!(apart, [("Retro", false), ("Review", false), deleted]);
}

/// The series is cut, by a save that names no copy, while the deletion of an earlier
/// occurrence waits: that goes out first, and the cut does not bring the occurrence back.
#[tokio::test]
async fn a_cut_brings_back_no_deleted_occurrence() {
    let f = Fixture::new();
    f.offline();
    f.skips("10T08:00").await.unwrap();
    f.diary.asked();
    let mut event = f.shown("Standup").unwrap();
    event.truncate_tail_overrides = true;
    event.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=3".into();
    let save = EventSave {
        event,
        previous_calendar_id: Some(CAL.into()),
        before: None,
        changed_occurrences: Vec::new(),
        may_wait: false,
        kept: None,
    };
    update_event(&f.host(), save).await.unwrap();
    let asked = ["read Standup", "skip Standup on 2026-08-10", "save Standup"];
    assert_eq!(f.diary.asked()[..3], asked);
    let there = f.diary.row("Standup").unwrap().recurrence.unwrap();
    assert_eq!(there.rrule, "FREQ=WEEKLY;COUNT=3");
    assert_eq!(there.exceptions, [at("10T08:00")]);
}

/// The series is saved while the deletion of one of its occurrences waits, or asks you:
/// only what you changed of it goes out. The deletion is not decided by that.
#[tokio::test]
async fn a_saved_series_deletes_no_occurrence() {
    for asks in [false, true] {
        let f = Fixture::new();
        f.offline();
        f.skips("10T08:00").await.unwrap();
        if asks {
            f.diary.elsewhere("Standup", title("Theirs"));
            f.later().await;
            assert_eq!(f.states(), [OperationState::Question]);
        }
        let open = f.shown("Standup").unwrap();
        let skips = open.recurrence.clone().unwrap().exceptions;
        let expected = if asks { vec![] } else { vec![at("10T08:00")] };
        assert_eq!(skips, expected, "what you are asked about stands: {asks}");
        let before = f.states();
        let to_text = |row: &mut Event| row.description = Some("Agenda".into());
        f.saves_over(open, to_text).await.unwrap();
        let there = f.diary.row("Standup").unwrap();
        assert_eq!(there.description.as_deref(), Some("Agenda"));
        assert!(f.skipped().is_empty(), "{asks}");
        assert_eq!(f.states(), before);

        f.later().await;
        let skipped = if asks { vec![] } else { vec![at("10T08:00")] };
        assert_eq!(f.skipped(), skipped, "{asks}");
    }
}

/// The series is saved as it was while the deletion of one of its occurrences waits, or
/// asks you: nothing goes out for that, and nothing stands in its way.
#[tokio::test]
async fn a_series_saved_as_it_was_sends_no_deletion() {
    for asks in [false, true] {
        let f = Fixture::new();
        f.offline();
        f.skips("10T08:00").await.unwrap();
        if asks {
            f.diary.elsewhere("Standup", title("Theirs"));
            f.later().await;
            assert_eq!(f.states(), [OperationState::Question]);
        }
        f.diary.asked();
        let before = f.states();
        let saved = f.saves("Standup", |_| {}).await.unwrap();
        assert_eq!(saved.title, if asks { "Theirs" } else { "Standup" });
        assert_eq!(f.diary.asked(), [] as [String; 0], "{asks}");
        assert_eq!(f.states(), before);
    }
}

/// An occurrence you are asked about before it is deleted stands as its series has it: a
/// copy of the series takes no change of it along.
#[tokio::test]
async fn what_you_are_asked_about_is_no_changed_occurrence() {
    let f = Fixture::new();
    f.offline();
    f.skips("10T08:00").await.unwrap();
    f.diary.elsewhere("Standup", title("Theirs"));
    f.later().await;
    assert_eq!(f.mark(TENTH), Some(Some(PendingMark::DeletionQuestion)));
    let series = f.diary.row("Standup").unwrap();
    let read = f.store.cache.shown_series(ACC, series.clone(), Vec::new());
    assert_eq!(read.unwrap(), (series, Vec::new()));
}

/// The calendar was read a moment ago, and its series has another version than the one
/// in the store: what waits of its occurrences is named by that one, so that they do not
/// take place, or ring, twice.
#[tokio::test]
async fn an_occurrence_is_named_by_the_series_beside_it() {
    let f = Fixture::new();
    f.offline();
    f.skips("10T08:00").await.unwrap();
    f.offline();
    f.saves_one(SEVENTEENTH, title("Review")).await.unwrap();
    let series = Event {
        id: "M:Standup|ck2".into(),
        ..f.diary.row("Standup").unwrap()
    };
    let shown = f
        .store
        .cache
        .shown_over_events(ACC, CAL, august(), vec![series]);
    let mut ids: Vec<_> = shown.iter().map(|row| row.id.as_str()).collect();
    ids.sort_unstable();
    let named = |slot: &str| cal_core::override_id("M:Standup|ck2", at(slot));
    let expected = ["M:Standup|ck2".into(), named("10T08:00"), named("17T08:00")];
    assert_eq!(ids, expected);
}

/// An editor stood open on an occurrence whose change waited, or was turned away.
/// Somebody else changed it meanwhile: that is read before your next save goes out.
#[tokio::test]
async fn what_waited_is_read_before_it_is_saved_again() {
    let to_text: fn(&mut Event) = |row| row.description = Some("Agenda".into());
    let to_place: fn(&mut Event) = |row| row.location = Some("Genoa".into());
    for refused in [false, true] {
        for (edit, lands) in [(to_text, true), (to_place, false)] {
            let f = Fixture::new();
            let before = f.opened(TENTH);
            f.offline();
            f.saves_one(TENTH, title("Retro")).await.unwrap();
            if refused {
                f.answers(Answer::Fails(Error::Forbidden("no".into())));
                f.later().await;
                assert_eq!(f.mark(TENTH), Some(Some(PendingMark::NotSaved)));
            }
            let open = f.opened(TENTH);
            assert_eq!(open.etag, None);
            let theirs = Event {
                location: Some("Turin".into()),
                etag: Some("7".into()),
                ..before
            };
            f.puts(TENTH, theirs);
            if !refused {
                f.later().await;
                assert_eq!(f.states(), [OperationState::Landed]);
            }
            let saved = f.saves_over(open, edit).await;
            assert_eq!(saved.is_ok(), lands, "{refused}: {saved:?}");
            let there = f.there(TENTH).unwrap();
            assert_eq!(there.location.as_deref(), Some("Turin"), "{refused}");
            let text = lands.then_some("Agenda");
            assert_eq!(there.description.as_deref(), text);
        }
    }
}

/// A change that arrived while an editor stood open on it is no part of the next save:
/// what somebody else made of it since stays.
#[tokio::test]
async fn what_arrived_is_no_change_of_the_next_save() {
    let f = Fixture::new();
    f.offline();
    f.saves_one(TENTH, title("Retro")).await.unwrap();
    let open = f.opened(TENTH);
    f.later().await;
    assert_eq!(f.states(), [OperationState::Landed]);
    let theirs = Event {
        title: "Review".into(),
        etag: Some("9".into()),
        ..f.there(TENTH).unwrap()
    };
    f.puts(TENTH, theirs);
    let to_text = |row: &mut Event| row.description = Some("Agenda".into());
    f.saves_over(open, to_text).await.unwrap();
    let there = f.there(TENTH).unwrap();
    assert_eq!(there.title, "Review");
    assert_eq!(there.description.as_deref(), Some("Agenda"));
}

/// Midnight of a day in August on this device.
pub(super) fn midnight(day: u32) -> DateTime<Utc> {
    let at = chrono::Local.with_ymd_and_hms(2026, 8, day, 0, 0, 0);
    at.unwrap().with_timezone(&Utc)
}

/// "Days", whole days from Monday the 3rd on, as `rule` says.
pub(super) fn of_days(rule: &str) -> Event {
    Event {
        all_day: true,
        start: midnight(3),
        end: midnight(4),
        recurrence: Some(EventRecurrence {
            rrule: rule.into(),
            exceptions: Vec::new(),
        }),
        ..named("Days")
    }
}

/// The occurrence of a series of days is known by its day, however whoever wrote it last
/// spells that: it shows what waits of it, and what you do next joins that.
#[tokio::test]
async fn an_occurrence_of_days_is_known_by_its_day() {
    // Written there by somebody whose day begins two hours later.
    let slot = midnight(10) + chrono::Duration::hours(2);
    let as_exchange_does = format!("Days::rid::{}", slot.to_rfc3339());
    for id in [cal_core::override_id("Days", slot), as_exchange_does] {
        known_by_its_day(id).await;
    }
}

async fn known_by_its_day(id: String) {
    let f = Fixture::with(Diary::default(), &[of_days("FREQ=WEEKLY")]);
    f.offline();
    assert!(f.skips_day(midnight(10)).await.is_some());

    let theirs = Event {
        all_day: true,
        start: midnight(10),
        end: midnight(11),
        ..named(&id)
    };
    let db = &f.store.db;
    db.with_tx(|tx| put_event(tx, ACC, CAL, &theirs)).unwrap();
    let own = || {
        let rows = f.shown_in(august()).into_iter();
        let mut rows: Vec<_> = rows.filter(|row| row.id.starts_with("Days::")).collect();
        assert_eq!(rows.len(), 1, "{rows:?}");
        rows.remove(0)
    };
    assert_eq!(own().pending, Some(PendingMark::Deleting));
    assert_eq!(own().id, theirs.id);

    f.saves_over(own(), title("Mine")).await.unwrap();
    let kept = own();
    assert_eq!(kept.id, theirs.id);
    assert_eq!(kept.pending, Some(PendingMark::NotSent));
    assert_eq!(kept.title, "Mine");
    assert_eq!(f.states(), [OperationState::Waiting], "one change");

    // Turned away, it ends with the next one that arrives.
    f.puts(&theirs.id, theirs.clone());
    f.answers(Answer::Fails(Error::Forbidden("no".into())));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Refused]);
    f.saves_over(own(), title("Again")).await.unwrap();
    assert_eq!(own().pending, None);
    assert!(f.listed().is_empty(), "{:?}", f.states());
}

/// Far enough from any zone the tests run in, one of them at least.
pub(super) const FAR: [&str; 3] = ["Pacific/Auckland", "Pacific/Honolulu", "Pacific/Kiritimati"];

impl Fixture {
    /// Aperio runs on a device in `zone` now. What waits there.
    pub(super) fn is_in(&self, zone: &str) -> Vec<(String, EventChange)> {
        let clock = cal_core::Zone::named(zone).unwrap();
        self.settles(&clock, zone)
    }

    /// Aperio is back on this device.
    pub(super) fn is_home(&self) -> Vec<(String, EventChange)> {
        self.settles(&chrono::Local, days::zone_here().unwrap_or("home"))
    }

    fn settles<D: TimeZone>(&self, clock: &D, zone: &str) -> Vec<(String, EventChange)> {
        let settled = self.store.db.with_tx(|tx| {
            days::settle(tx, clock, zone)?;
            journal::of_all::<EventChange>(tx)
        });
        let of = |op: Operation<EventChange>| (op.item, op.change.unwrap());
        settled.unwrap().into_iter().map(of).collect()
    }

    /// The provider's events as the store has them.
    pub(super) fn stored(&self) -> Vec<Event> {
        let range = DateRange {
            start: at("01T00:00") - chrono::Duration::days(300),
            end: at("01T00:00") + chrono::Duration::days(300),
        };
        let mut rows = self.store.cache.read_events(ACC, CAL, range).unwrap();
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        rows
    }

    async fn skips_day(&self, day: DateTime<Utc>) -> Option<Event> {
        let host = self.host();
        let skipped = skip_occurrence(&host, "Days", day, CAL, false, None);
        skipped.await.unwrap()
    }
}

/// What was made far away, where a day begins half a day or more earlier or later, takes
/// the same day here, and nobody is said to have changed it. A request that was lost on
/// the way there is no exception.
#[tokio::test]
async fn a_day_named_far_away_is_the_same_day_here() {
    for zone in FAR {
        for (rule, is_lost) in [
            ("FREQ=WEEKLY", false),
            ("FREQ=DAILY", false),
            ("FREQ=DAILY", true),
        ] {
            let f = Fixture::with(Diary::default(), &[of_days(rule)]);
            f.offline();
            assert!(f.skips_day(midnight(10)).await.is_some());
            f.is_in(zone);
            if is_lost {
                let sql = "UPDATE write_operations SET state = 'sending', sent_by = 'before',
                               changed_at_ms = changed_at_ms - 90000";
                f.store.db.with_conn(|c| c.execute(sql, [])).unwrap();
            }
            f.is_home();
            f.later().await;
            assert_eq!(f.states(), [OperationState::Landed], "{zone}, {rule}");
            let days = f.diary.row("Days").unwrap().recurrence.unwrap();
            assert_eq!(days.exceptions, [midnight(10)], "{zone}, {rule}");
        }
        let day = Event {
            recurrence: None,
            ..of_days("")
        };
        let f = Fixture::with(Diary::default(), &[day]);
        f.offline();
        f.deletes("Days").await.unwrap();
        f.is_in(zone);
        f.is_home();
        f.later().await;
        assert_eq!(f.states(), [OperationState::Landed], "{zone}");
        assert_eq!(f.diary.row("Days"), None);
    }
}

/// An occurrence that was given a time of its own is still known by its day.
#[tokio::test]
async fn an_occurrence_with_a_time_is_known_by_the_day_of_its_series() {
    let id = cal_core::override_id("Days", midnight(10));
    for zone in FAR {
        let f = Fixture::with(Diary::default(), &[of_days("FREQ=DAILY"), named(&id)]);
        f.offline();
        f.saves(&id, title("Lunch")).await.unwrap();
        f.is_in(zone);
        f.is_home();
        f.later().await;
        assert_eq!(f.states(), [OperationState::Landed], "{zone}");
        assert_eq!(f.diary.row(&id).unwrap().title, "Lunch");
        let rows = f.diary.rows.lock().unwrap();
        let own = rows.iter().filter(|row| row.id.starts_with("Days::"));
        assert_eq!(own.count(), 1, "no other day");
    }
}

/// What the store has moves along, so what you do after the journey names the same days as
/// what waits since before it, and each day is shown once.
#[tokio::test]
async fn the_events_of_the_store_move_along() {
    let own = Event {
        all_day: true,
        start: midnight(12),
        end: midnight(14),
        ..named(&cal_core::override_id("Days", midnight(11)))
    };
    let mut series = of_days("FREQ=DAILY;COUNT=20");
    let repeat = series.recurrence.as_mut().unwrap();
    repeat.exceptions = vec![midnight(9)];
    let single = Event {
        recurrence: None,
        id: "Single".into(),
        ..of_days("")
    };
    let rows = [series, own, single];
    let f = Fixture::with(Diary::default(), &rows);
    let home = f.stored();
    f.offline();
    f.skips_day(midnight(10)).await;
    for zone in FAR {
        f.is_in(zone);
        let clock = cal_core::Zone::named(zone).unwrap();
        let there = |day| clock.with_ymd_and_hms(2026, 8, day, 0, 0, 0).unwrap();
        let there = |day| there(day).with_timezone(&Utc);
        let away = f.stored();
        assert_eq!(away.len(), home.len(), "{zone}");
        let of = |id: &str| away.iter().find(|row| row.id == id).cloned().unwrap();
        let days = of("Days");
        assert_eq!((days.start, days.end), (there(3), there(4)), "{zone}");
        assert_eq!(days.recurrence.unwrap().exceptions, [there(9)], "{zone}");
        let own = of(&cal_core::override_id("Days", there(11)));
        assert_eq!((own.start, own.end), (there(12), there(14)), "{zone}");
        assert_eq!(of("Single").start, there(3), "{zone}");
        // Named with a time, it is the same event as before.
        for row in home.iter().filter(|row| !row.all_day) {
            assert!(away.contains(row), "{zone}");
        }
        f.is_home();
        assert_eq!(f.stored(), home, "{zone}");
    }
    // Another day deleted now, beside the one that waits since before.
    f.offline();
    f.skips_day(midnight(15)).await;
    f.later().await;
    assert_eq!(f.states(), [OperationState::Landed, OperationState::Landed]);
    let there = f.diary.row("Days").unwrap().recurrence.unwrap();
    assert_eq!(there.exceptions, [midnight(9), midnight(10), midnight(15)]);
}

/// Before it was noted whose midnights the store has, one that was read here stays, and
/// any other is the day it was wherever that was. What is read before the days are spelled
/// anew stays as well.
#[tokio::test]
async fn a_day_that_is_spelled_as_here_stays() {
    let f = Fixture::with(Diary::default(), &[of_days("FREQ=DAILY")]);
    let forget = "DELETE FROM day_zone";
    f.store.db.with_conn(|c| c.execute(forget, [])).unwrap();
    let home = f.stored();
    f.is_home();
    assert_eq!(f.stored(), home);
    f.is_in("Pacific/Auckland");
    f.store.db.with_conn(|c| c.execute(forget, [])).unwrap();
    f.is_home();
    assert_eq!(f.stored(), home, "from a journey nobody noted");
    // Nor is one that nobody would guess to be a day of here.
    f.is_in("Pacific/Kiritimati");
    let away = f.stored();
    f.store.db.with_conn(|c| c.execute(forget, [])).unwrap();
    f.is_in("Pacific/Kiritimati");
    assert_eq!(f.stored(), away);

    f.is_in("Asia/Tokyo");
    let away = f.stored();
    f.settles(&chrono::Local, "Pacific/Auckland");
    f.is_in("Asia/Tokyo");
    assert_eq!(f.stored(), away);
}

/// What was read here before the days are spelled anew counts: it is newer than what the
/// store has of the same day from there.
#[tokio::test]
async fn what_was_read_here_stays() {
    let own = |day, title: &str| Event {
        all_day: true,
        start: day,
        end: day + chrono::Duration::days(1),
        title: title.into(),
        ..named(&cal_core::override_id("Days", day))
    };
    let rows = [of_days("FREQ=DAILY"), own(midnight(10), "Before")];
    let f = Fixture::with(Diary::default(), &rows);
    f.is_in("Pacific/Kiritimati");
    let db = &f.store.db;
    let read = own(midnight(10), "Read since");
    db.with_tx(|tx| put_event(tx, ACC, CAL, &read)).unwrap();
    let of_day = || {
        let mut rows = f.stored();
        rows.retain(|row| row.id.contains("::rid::"));
        rows
    };
    assert_eq!(of_day().len(), 2);
    f.is_home();
    assert_eq!(of_day(), [read]);
}

/// An event that filled a day and that you made one of whole days is one of that day here.
#[tokio::test]
async fn an_event_made_a_day_far_away_ends_that_day() {
    for zone in FAR {
        let clock = cal_core::Zone::named(zone).unwrap();
        let there = |day| clock.with_ymd_and_hms(2026, 8, day, 0, 0, 0).unwrap();
        let there = |day| there(day).with_timezone(&Utc);
        let filled = Event {
            start: there(3),
            end: there(4),
            ..named("Shift")
        };
        let f = Fixture::with(Diary::default(), &[filled]);
        f.is_in(zone);
        f.offline();
        f.saves("Shift", |row| row.all_day = true).await.unwrap();
        let target = f.is_home().remove(0).1.target.unwrap();
        let day = (midnight(3), midnight(4));
        assert_eq!((target.start, target.end), day, "{zone}");
    }
}

/// An occurrence without a row of its own lasts as long as its series says, also on a day
/// that has 25 hours here. One you gave another end lasts until the day you chose.
#[tokio::test]
async fn a_day_lasts_what_its_series_says() {
    let f = Fixture::with(Diary::default(), &[of_days("FREQ=DAILY")]);
    f.offline();
    let of = |month, day| {
        let at = chrono::Local.with_ymd_and_hms(2026, month, day, 0, 0, 0);
        at.unwrap().with_timezone(&Utc)
    };
    f.skips_day(of(11, 1)).await;
    let id = cal_core::override_id("Days", of(10, 31));
    let series = f.stored().into_iter().find(|row| row.id == "Days").unwrap();
    let row = occurrence_at(&series, of(10, 31)).unwrap();
    assert_eq!(row.id, id);
    f.offline();
    f.saves_over(row, |row| row.end = of(11, 2)).await.unwrap();

    f.is_in("Pacific/Auckland");
    let there = f.is_in("America/Los_Angeles");
    let first: DateTime<Utc> = "2026-11-01T07:00:00Z".parse().unwrap();
    let day = chrono::Duration::days(1);
    let (item, change) = &there[0];
    assert_eq!(*item, cal_core::override_id("Days", first));
    assert_eq!((change.base.start, change.base.end), (first, first + day));
    let (item, change) = &there[1];
    assert_eq!(*item, cal_core::override_id("Days", first - day));
    assert_eq!((change.base.start, change.base.end), (first - day, first));
    let target = change.target.as_ref().unwrap();
    let second = first + day + chrono::Duration::hours(1);
    assert_eq!((target.start, target.end), (first - day, second));
}

/// Where the store has no series for an occurrence, its days are spelled as well.
#[tokio::test]
async fn an_occurrence_without_its_series_is_known_by_its_day() {
    let f = Fixture::with(Diary::default(), &[of_days("FREQ=DAILY")]);
    f.is_home();
    f.offline();
    f.skips_day(midnight(10)).await;
    let gone = "DELETE FROM cache_events WHERE id = 'Days'";
    f.store.db.with_conn(|c| c.execute(gone, [])).unwrap();
    for (zone, begins) in [
        ("Pacific/Auckland", at("09T12:00")),
        ("America/Los_Angeles", at("10T07:00")),
    ] {
        let (item, change) = f.is_in(zone).remove(0);
        assert_eq!(item, cal_core::override_id("Days", begins), "{zone}");
        let (from, until) = (change.base.start, change.base.end);
        let day = chrono::Duration::days(1);
        assert_eq!((from, until), (begins, begins + day), "{zone}");
    }
}

/// Only days are spelled anew, and only once: a time stays what it is, and so does the
/// slot of an occurrence that lasts a whole day in a series that does not.
#[tokio::test]
async fn only_days_are_spelled_as_here() {
    let f = Fixture::with(Diary::default(), &[of_days("FREQ=WEEKLY")]);
    f.offline();
    f.saves("Call", title("Phone")).await.unwrap();
    let whole_day = |row: &mut Event| {
        row.all_day = true;
        (row.start, row.end) = (midnight(10), midnight(11));
    };
    f.offline();
    f.saves_one(TENTH, whole_day).await.unwrap();
    f.offline();
    f.saves("Days", title("Holiday")).await.unwrap();
    let far = f.is_in("Pacific/Auckland");
    assert_eq!(f.is_in("Pacific/Auckland"), far, "once is enough");
    let near = f.is_in("America/Los_Angeles");
    assert_eq!(near[0], far[0]);
    let target = |of: &(String, EventChange)| of.1.target.clone().unwrap();
    assert_eq!(near[1].0, TENTH);
    assert_eq!(target(&near[1]).id, target(&far[1]).id);
    assert_eq!(target(&far[1]).start, at("09T12:00"));
    assert_eq!(target(&near[1]).start, at("10T07:00"));
    assert_eq!(near[2].1.base.start, at("03T07:00"));
    assert_eq!(near[2].1.base.end, at("04T07:00"));
}
