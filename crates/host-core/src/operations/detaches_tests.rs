//! Occurrences that became events of their own, and wait: the new event takes the place of
//! the occurrence as soon as it is shown, and at the provider once it stands there.

use super::new_events::new;
use chrono::TimeZone;

use super::occurrences::{midnight, of_days, standup, FAR, SEVENTEENTH, TENTH};
use super::*;
use crate::event_save::{
    delete_event, detach_occurrence, settle_event, split_series, update_event, Detach, EventCreate,
    EventSave, SeriesSplit, SeriesSplitOutcome,
};

impl Fixture {
    /// Make the event `title` of the occurrence of "Standup" at `slot`.
    async fn detaches(&self, slot: &str, title: &str) -> cal_core::Result<Event> {
        self.detaches_of("Standup", at(slot), title).await
    }

    pub(super) async fn detaches_of(
        &self,
        series: &str,
        occurrence: DateTime<Utc>,
        title: &str,
    ) -> cal_core::Result<Event> {
        self.detaches_as(series, occurrence, new(title)).await
    }

    async fn detaches_as(
        &self,
        series: &str,
        occurrence: DateTime<Utc>,
        event: cal_core::NewEvent,
    ) -> cal_core::Result<Event> {
        let detach = Detach {
            calendar_id: CAL.into(),
            series: series.into(),
            occurrence,
            event: EventCreate {
                calendar_id: CAL.into(),
                event,
                use_calendar_defaults: false,
                may_wait: true,
                asked: Default::default(),
            },
            private_reminders: None,
        };
        detach_occurrence(&self.host(), detach).await
    }

    /// [`Self::detaches`] without a connection.
    pub(super) async fn detaches_later(&self, slot: &str, title: &str) -> Event {
        self.offline();
        let shown = self.detaches(slot, title).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::NotSent));
        assert_eq!(shown.original_left_in, None);
        self.diary.asked();
        shown
    }

    /// The slots "Standup" is shown without.
    fn left_empty(&self) -> Vec<DateTime<Utc>> {
        let series = self.shown("Standup").unwrap();
        series.recurrence.unwrap().exceptions
    }

    /// The rows of the provider are the ones the store has.
    pub(super) fn reads_all(&self) {
        let rows = self.diary.rows.lock().unwrap().clone();
        let cache = &self.store.cache;
        cache
            .replace_calendar_events(ACC, CAL, august(), &rows)
            .unwrap();
    }

    /// What is on at the 10th, by title and mark.
    fn on_the_tenth(&self) -> Vec<(String, Option<PendingMark>)> {
        let shown = self.shown_in(august()).into_iter();
        let shown = shown.filter(|row| !row.cancelled && names_the_same(&row.id, TENTH, false));
        shown.map(|row| (row.title, row.pending)).collect()
    }
}

fn every_other_week(series: &mut Event) {
    series.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;INTERVAL=2".into();
}

/// What becomes of the occurrence until the new event goes out is not taken for a change of
/// that: it is of its series.
#[tokio::test]
async fn a_detached_occurrence_is_not_looked_at_again() {
    let f = standup(true);
    f.detaches_later("10T08:00", "Retro").await;
    for row in f.diary.rows.lock().unwrap().iter_mut() {
        if names_the_same(&row.id, TENTH, false) {
            row.location = Some("Room 9".into());
        }
    }
    f.reads_all();
    assert_eq!(f.later().await[0], "create Retro in cal-a");
    assert_eq!(f.shown("Retro-there").unwrap().location, None);
}

/// A whole day stays that day where the device is in another zone by then.
#[tokio::test]
async fn a_whole_day_that_waits_to_be_an_event_stays_that_day() {
    for zone in FAR {
        let f = Fixture::with(Diary::default(), &[of_days("FREQ=DAILY")]);
        f.offline();
        f.detaches_of("Days", midnight(5), "Trip").await.unwrap();
        let left_out = || {
            let series = f
                .shown_in(august())
                .into_iter()
                .find(|row| row.id == "Days");
            series.unwrap().recurrence.unwrap().exceptions
        };
        assert_eq!(left_out(), [midnight(5)]);
        f.is_in(zone);
        let clock = cal_core::Zone::named(zone).unwrap();
        let there = clock.with_ymd_and_hms(2026, 8, 5, 0, 0, 0).unwrap();
        assert_eq!(left_out(), [there.with_timezone(&Utc)], "{zone}");
        f.is_home();
        assert_eq!(left_out(), [midnight(5)], "{zone}");
    }
}

/// Without a connection the new event waits, and its occurrence is not shown any more, with
/// a row of its own or none. The list has one change. Later the event is created first,
/// and then the slot goes.
#[tokio::test]
async fn a_detached_occurrence_waits() {
    for (has_row, gone) in [
        (false, "skip Standup on 2026-08-10"),
        (
            true,
            "delete Standup::rid::2026-08-10T08:00:00+00:00 in cal-a",
        ),
    ] {
        let f = standup(has_row);
        let retro = f.detaches_later("10T08:00", "Retro").await;
        assert_eq!(f.shown(&retro.id).unwrap().title, "Retro");
        assert_eq!(f.on_the_tenth(), []);
        assert_eq!(f.left_empty(), [at("10T08:00")]);
        assert_eq!(f.states(), [OperationState::Waiting]);
        assert_eq!(f.listed()[0].title, "Retro");
        let of_series = crate::operations::PendingOrigin {
            list_id: CAL.into(),
            of_series: true,
        };
        assert_eq!(f.listed()[0].origin, Some(of_series));

        let asked = f.later().await;
        let sent = [
            "create Retro in cal-a",
            "read Retro-there",
            "read Standup",
            gone,
        ];
        assert_eq!(asked, sent);
        assert_eq!(f.states(), [OperationState::Landed; 2]);
        assert_eq!(f.on_the_tenth(), []);
        assert_eq!(f.skipped(), [at("10T08:00")]);
        assert_eq!(f.how_many("Retro"), 1);
        assert_eq!(f.later().await, [""; 0]);
    }
}

/// Once the event stands, a slot that cannot go yet waits by itself: the occurrence is
/// shown again, marked as one that is being deleted.
#[tokio::test]
async fn a_slot_that_stays_is_shown_as_being_deleted() {
    let f = standup(true);
    f.detaches_later("10T08:00", "Retro").await;
    f.answers(Answer::Goes);
    f.offline();
    assert_eq!(f.later().await.len(), 4);
    let marked = (
        "Standup::rid::2026-08-10T08:00:00+00:00".to_string(),
        Some(PendingMark::Deleting),
    );
    assert_eq!(f.on_the_tenth(), [marked]);
    f.later().await;
    assert_eq!(f.on_the_tenth(), []);
    assert_eq!(f.skipped(), [at("10T08:00")]);
}

/// Taken back in the list, the occurrence is there again as it was. Nothing is sent.
#[tokio::test]
async fn one_you_take_back_is_an_occurrence_again() {
    for has_row in [false, true] {
        let f = standup(has_row);
        let before = f.shown_in(august());
        f.detaches_later("10T08:00", "Retro").await;
        f.operations.discard(&f.listed()[0].id).unwrap();
        assert_eq!(f.shown_in(august()), before);
        assert_eq!(f.states(), []);
        assert_eq!(f.later().await, [""; 0]);
    }
}

/// Deleted before it went out, the event takes its occurrence along: that is the one you
/// see and delete.
#[tokio::test]
async fn one_you_delete_is_gone_as_an_occurrence_too() {
    for (has_row, gone) in [
        (false, "skip Standup on 2026-08-10"),
        (
            true,
            "delete Standup::rid::2026-08-10T08:00:00+00:00 in cal-a",
        ),
    ] {
        let f = standup(has_row);
        let retro = f.detaches_later("10T08:00", "Retro").await;
        f.deletes(&retro.id).await.unwrap();
        assert_eq!(f.shown(&retro.id), None);
        assert_eq!(f.later().await, ["read Standup", gone]);
        assert_eq!(f.on_the_tenth(), []);
        assert_eq!(f.skipped(), [at("10T08:00")]);
        assert_eq!(f.how_many("Retro"), 0);
    }
}

/// An event the provider turns down leaves the occurrence where it is, in sight. Tried
/// again, it takes the place again.
#[tokio::test]
async fn one_turned_down_shows_its_occurrence_again() {
    let f = standup(true);
    let before = f.on_the_tenth();
    f.detaches_later("10T08:00", "Retro").await;
    f.answers(Answer::Fails(Error::server_refused(403, "read only")));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Refused]);
    assert_eq!(f.on_the_tenth(), before);
    assert!(f.left_empty().is_empty());

    // What you make of the occurrence meanwhile is no reason to ask about it.
    f.saves(&moved_occurrence().id, title("Daily"))
        .await
        .unwrap();
    f.diary.asked();
    f.operations.retry(&f.listed()[0].id).await.unwrap();
    f.later().await;
    assert_eq!(f.on_the_tenth(), []);
    assert_eq!(f.skipped(), [at("10T08:00")]);
    assert_eq!(f.how_many("Retro"), 1);
    assert_eq!(f.how_many("Daily"), 0);
}

/// Turned away, it does not lack what you save of its series: that is meant for the series.
#[tokio::test]
async fn a_new_title_of_the_series_is_no_question_once_it_is_tried_again() {
    let f = standup(false);
    f.detaches_later("10T08:00", "Retro").await;
    f.answers(Answer::Fails(Error::server_refused(403, "read only")));
    f.later().await;
    let refused = f.listed().remove(0);
    assert_eq!(refused.state, OperationState::Refused);
    f.saves("Standup", title("Daily")).await.unwrap();
    f.operations.retry(&refused.id).await.unwrap();
    f.later().await;
    assert_eq!(f.skipped(), [at("10T08:00")], "{:?}", f.listed());
    assert_eq!(f.how_many("Retro"), 1);
}

/// Guests who get a file are told of the gap once it is there, so their event is created
/// now or not at all.
#[tokio::test]
async fn one_whose_guests_get_a_file_does_not_wait() {
    let f = standup(false);
    f.saves("Standup", guest_by_file).await.unwrap();
    f.offline();
    let failed = f.detaches("10T08:00", "Retro").await.unwrap_err();
    assert_eq!(failed.landed(), Landed::Never);
    assert_eq!(f.states(), []);
    assert!(f.left_empty().is_empty());
}

/// "Standup" with a guest, in a calendar whose provider mails them.
fn standup_with_a_guest(has_row: bool) -> Fixture {
    let f = standup(has_row);
    f.diary.elsewhere("Standup", guest);
    if has_row {
        f.diary.elsewhere(&moved_occurrence().id, guest);
    }
    f.reads_all();
    f.listed_as(|calendar| calendar.supports_scheduling = true);
    f
}

/// "Retro" with `guests`, who are mailed.
fn retro_for(guests: &[&str]) -> cal_core::NewEvent {
    cal_core::NewEvent {
        attendees: guests.iter().map(|it| (*it).to_owned()).collect(),
        send_invitations: true,
        ..new("Retro")
    }
}

/// The guests it invites hear that the slot is off as well, with the one word of yours that
/// they are mailed. Where it invites nobody, or nobody is in it, nobody hears of that either.
#[tokio::test]
async fn the_guests_of_one_that_waits_hear_that_its_slot_is_off() {
    let silent = cal_core::NewEvent {
        send_invitations: false,
        ..retro_for(&["ada@example.com"])
    };
    for (event, invites) in [
        (retro_for(&["ada@example.com"]), true),
        (silent, false),
        (retro_for(&[]), false),
    ] {
        let f = standup_with_a_guest(false);
        f.offline();
        let detached = f.detaches_as("Standup", at("10T08:00"), event).await;
        detached.unwrap();
        f.diary.asked();
        let mut asked = f.later().await;
        if invites {
            assert!(
                !asked.iter().any(|it| it.starts_with("create")),
                "{asked:?}"
            );
            f.agrees();
            asked = f.later().await;
        }
        let told = if invites { ", told" } else { "" };
        let skipped = format!("skip Standup on 2026-08-10{told}");
        assert_eq!(asked.last(), Some(&skipped), "{asked:?}");
        assert_eq!(f.states(), [OperationState::Landed; 2]);
    }
}

/// You delete it again while nobody knows whether it arrived, and its guests are not to hear
/// of that: then they do not hear of its slot either.
#[tokio::test]
async fn what_you_say_of_its_deletion_counts_for_its_slot() {
    let lost = || Error::Network("timed out".into());
    for answer in [Answer::Lost(lost()), Answer::Fails(lost())] {
        let f = standup_with_a_guest(false);
        f.answers(answer);
        let event = retro_for(&["ada@example.com"]);
        let shown = f.detaches_as("Standup", at("10T08:00"), event).await;
        let shown = shown.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
        f.deletes(&shown.id).await.unwrap();
        f.diary.asked();
        let asked = f.later().await;
        assert!(!asked.iter().any(|it| it.contains("told")), "{asked:?}");
        assert_eq!(f.how_many("Retro"), 0);
        assert_eq!(f.skipped(), [at("10T08:00")], "{asked:?}");
    }
}

/// They are to hear of the deletion, though nobody told them of the event: you are asked
/// before either mail goes out.
#[tokio::test]
async fn a_slot_that_goes_with_a_silent_event_asks_for_its_mail() {
    let f = standup_with_a_guest(false);
    f.answers(Answer::Lost(Error::Network("timed out".into())));
    let silent = cal_core::NewEvent {
        send_invitations: false,
        ..retro_for(&["ada@example.com"])
    };
    let shown = f.detaches_as("Standup", at("10T08:00"), silent).await;
    let shown = shown.unwrap();
    let gone = delete_event(&f.host(), &shown.id, Some(CAL), true, true, None).await;
    gone.unwrap();
    f.diary.asked();
    f.later().await;
    let asked = f.later().await;
    assert!(!asked.iter().any(|it| it.contains("told")), "{asked:?}");
    assert!(f.skipped().is_empty());
    f.agrees();
    f.later().await;
    assert_eq!(f.skipped(), [at("10T08:00")]);
}

/// It still waits, and goes to another calendar instead: its guests hear that the slot is off
/// only where they are invited to it there, whatever was to happen before.
#[tokio::test]
async fn the_guests_of_one_that_went_elsewhere_hear_of_its_slot_where_they_are_invited() {
    for (was, is, invites) in [
        (true, true, false),
        (true, true, true),
        (false, true, true),
        (false, false, true),
    ] {
        let f = standup_with_a_guest(false);
        let calendar = |id: &str, invites| {
            let mut calendar = crate::cache::tests::calendar(id);
            calendar.supports_scheduling = invites;
            calendar
        };
        let calendars = [calendar(CAL, true), calendar("cal-b", invites)];
        f.store.cache.replace_calendars(ACC, &calendars).unwrap();
        f.offline();
        let event = cal_core::NewEvent {
            send_invitations: was,
            ..retro_for(&["ada@example.com"])
        };
        let shown = f.detaches_as("Standup", at("10T08:00"), event).await;
        f.diary.asked();
        let there = |row: &mut Event| {
            row.calendar_id = "cal-b".into();
            row.send_invitations = is;
        };
        f.saves(&shown.unwrap().id, there).await.unwrap();
        let mut asked = f.diary.asked();
        for _ in 0..3 {
            for change in f.listed() {
                f.operations.decide(&change.id, true).unwrap();
            }
            asked.extend(f.later().await);
        }
        let told = if is && invites { ", told" } else { "" };
        let skipped = format!("skip Standup on 2026-08-10{told}");
        let skips: Vec<_> = asked.iter().filter(|it| it.starts_with("skip")).collect();
        assert_eq!(skips, [&skipped], "{was} {is} {invites}: {asked:?}");
    }
}

/// Somebody else changed the occurrence meanwhile. The question about it says that its guests
/// get a cancellation, and with your word they do.
#[tokio::test]
async fn a_question_about_its_slot_names_the_mail() {
    let f = standup_with_a_guest(true);
    f.offline();
    let event = retro_for(&["ada@example.com"]);
    let detached = f.detaches_as("Standup", at("10T08:00"), event).await;
    detached.unwrap();
    f.later().await;
    f.agrees();
    f.diary.elsewhere(&moved_occurrence().id, title("Theirs"));
    f.later().await;
    let listed = f.listed().into_iter();
    let asks: Vec<_> = listed
        .filter(|c| c.state == OperationState::Question)
        .collect();
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].mails, Some(MailTo::Guests));
    assert!(!asks[0].asks_for_mail);
    f.operations.decide(&asks[0].id, true).unwrap();
    let asked = f.later().await;
    let deleted = format!("delete {} in {CAL}, told", moved_occurrence().id);
    assert_eq!(asked.last(), Some(&deleted), "{asked:?}");
}

/// Exchange makes a changed occurrence an event of its own where it may not stand in its
/// series. What is left of it there is deleted later, and guests who were invited to the
/// event hear that, by your one word on the save.
#[tokio::test]
async fn guests_hear_that_an_occurrence_set_apart_is_off() {
    for tells in [true, false] {
        let diary = Diary {
            sets_apart: true,
            ..Diary::default()
        };
        let f = Fixture::with(diary, &[moved_occurrence()]);
        f.diary.elsewhere(&moved_occurrence().id, guest);
        f.reads_all();
        f.listed_as(|calendar| calendar.supports_scheduling = true);
        let told = |row: &mut Event| {
            row.title = "Retro".into();
            row.send_invitations = tells;
        };
        let saved = f.saves(&moved_occurrence().id, told).await.unwrap();
        assert!(saved.original_left_in.is_some());
        f.diary.asked();
        let asked = f.later().await;
        let told = if tells { ", told" } else { "" };
        let deleted = format!("delete {} in {CAL}{told}", moved_occurrence().id);
        assert_eq!(asked.last(), Some(&deleted), "{asked:?}");
        assert!(f.states().iter().all(|state| !state.is_open()));
    }
}

/// Two occurrences of one series, each an event of its own.
#[tokio::test]
async fn two_of_one_series_wait() {
    let f = standup(false);
    f.detaches_later("10T08:00", "Retro").await;
    f.detaches_later("17T08:00", "Review").await;
    assert_eq!(f.left_empty(), [at("10T08:00"), at("17T08:00")]);
    f.later().await;
    assert_eq!(f.skipped(), [at("10T08:00"), at("17T08:00")]);
    assert_eq!((f.how_many("Retro"), f.how_many("Review")), (1, 1));
}

/// A window that still shows the occurrence makes no second event of it.
#[tokio::test]
async fn one_that_waits_is_detached_once() {
    for has_row in [false, true] {
        let f = standup(has_row);
        f.detaches_later("10T08:00", "Retro").await;
        let again = f.detaches("10T08:00", "Retro").await;
        assert!(matches!(again, Err(Error::NotFound(_))), "{again:?}");
        assert_eq!(f.states(), [OperationState::Waiting]);
        assert_eq!(f.diary.asked(), [""; 0]);
    }
}

/// What somebody else made of the occurrence meanwhile, or of its series where it is no
/// other than that, is not deleted unseen, though Aperio read it by then: you are asked, and
/// the event stands either way.
#[tokio::test]
async fn somebody_else_changed_the_occurrence() {
    let own = moved_occurrence().id;
    for (row, keep, is_read) in [
        (Some(&own), true, false),
        (Some(&own), false, true),
        (None, true, true),
        (None, false, false),
    ] {
        let f = standup(row.is_some());
        f.detaches_later("10T08:00", "Retro").await;
        let changed = row.map_or("Standup", |id| id.as_str());
        f.diary.elsewhere(changed, title("Theirs"));
        if is_read {
            let rows = f.diary.rows.lock().unwrap().clone();
            let cache = &f.store.cache;
            let read = cache.replace_calendar_events(ACC, CAL, august(), &rows);
            read.unwrap();
        }
        f.later().await;
        let listed = f.listed().into_iter();
        let asks: Vec<_> = listed
            .filter(|c| c.state == OperationState::Question)
            .collect();
        assert_eq!(asks.len(), 1);
        assert!(asks[0].of_a_move);
        assert_eq!(f.how_many("Retro"), 1);
        f.operations.decide(&asks[0].id, keep).unwrap();
        f.later().await;
        let slots: &[_] = if keep { &[at("10T08:00")] } else { &[] };
        assert_eq!(f.skipped(), slots, "{row:?}");
    }
}

/// The series gets another title beside it. Another time goes out after the event, which
/// takes its slot out first; without a connection nothing of that is changed.
#[tokio::test]
async fn its_series_is_changed_meanwhile() {
    let f = standup(false);
    f.detaches_later("10T08:00", "Retro").await;
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    assert_eq!(f.on_the_tenth(), []);
    f.later().await;
    assert_eq!(f.diary.row("Standup").unwrap().title, "Daily");
    assert_eq!(f.skipped(), [at("10T08:00")]);

    let earlier = |series: &mut Event| {
        series.start = at("03T07:00");
        series.end = at("03T08:00");
    };
    let f = standup(false);
    f.detaches_later("10T08:00", "Retro").await;
    f.offline();
    let failed = f.saves("Standup", earlier).await.unwrap_err();
    assert_eq!(failed.landed(), Landed::Never);
    assert_eq!(f.states(), [OperationState::Waiting]);
    assert_eq!(f.diary.row("Standup").unwrap().start, at("03T08:00"));
    assert_eq!(f.on_the_tenth(), []);

    f.diary.asked();
    f.saves("Standup", earlier).await.unwrap();
    assert_eq!(f.how_many("Retro"), 1);
    assert_eq!(f.diary.row("Standup").unwrap().start, at("03T07:00"));
}

/// Its series is moved to another calendar: the event is created first, so that it stands
/// whatever comes, and the series has no slot for it there. Where it cannot be created,
/// nothing is moved.
#[tokio::test]
async fn its_series_is_moved_meanwhile() {
    let away = |series: &mut Event| series.calendar_id = "cal-b".into();
    let f = standup(false);
    f.detaches_later("10T08:00", "Retro").await;
    f.offline();
    let failed = f.saves("Standup", away).await.unwrap_err();
    assert_eq!(failed.landed(), Landed::Never);
    assert_eq!(f.diary.asked(), ["create Retro in cal-a"]);
    assert_eq!(f.states(), [OperationState::Waiting]);
    assert_eq!(f.on_the_tenth(), []);

    f.answers(Answer::Fails(Error::server_refused(403, "read only")));
    let opened = f.shown("Standup").unwrap();
    f.saves_over(opened.clone(), away).await.unwrap_err();
    assert!(f.diary.row("Standup").is_some());
    assert_eq!(f.states(), [OperationState::Refused]);
    assert!(f.left_empty().is_empty());
    // It is an occurrence again, which the copy that is still open has not.
    let again = f.saves_over(opened, away).await.unwrap_err();
    assert!(matches!(again, Error::Conflict(_)), "{again:?}");
    let moved = f.saves("Standup", away).await.unwrap();
    let there = f.diary.row(&moved.id).unwrap();
    assert!(there.recurrence.unwrap().exceptions.is_empty());

    // The slot is out by then, or still waits for that.
    for lands in [false, true] {
        let f = standup(false);
        f.detaches_later("10T08:00", "Retro").await;
        let opened = f.shown("Standup").unwrap();
        if lands {
            f.later().await;
        }
        let moved = f.saves_over(opened, away).await.unwrap();
        assert_eq!(moved.original_left_in, None);
        assert_eq!(f.diary.row("Standup"), None);
        let there = f.diary.row(&moved.id).unwrap();
        assert_eq!(there.recurrence.unwrap().exceptions, [at("10T08:00")]);
        f.later().await;
        assert_eq!(f.how_many("Retro"), 1);
        assert_eq!(f.diary.row(&moved.id).unwrap().calendar_id, "cal-b");
    }
}

/// The event was turned away while a copy of the series was open: that copy lacks the
/// occurrence, which is shown again. Nothing that is made from it is written, whether the
/// series stays or goes, and whoever saves it says what it was opened as or not. Opened
/// anew, it has the occurrence, and may lack it again once you deleted it yourself.
#[tokio::test]
async fn a_copy_of_its_series_lacks_it() {
    let refused = || Answer::Fails(Error::server_refused(403, "read only"));
    let away = |series: &mut Event| series.calendar_id = "cal-b".into();
    for has_row in [false, true] {
        let f = standup(has_row);
        f.detaches_later("10T08:00", "Retro").await;
        let opened = f.shown("Standup").unwrap();
        f.answers(refused());
        f.later().await;
        assert_eq!(f.states(), [OperationState::Refused]);
        let is_conflict = |saved: cal_core::Result<Event>| {
            let failed = saved.unwrap_err();
            assert!(matches!(failed, Error::Conflict(_)), "{failed:?}");
        };
        f.diary.asked();
        is_conflict(f.saves_over(opened.clone(), every_other_week).await);
        is_conflict(f.saves_over(opened.clone(), away).await);
        for change in [&every_other_week as &dyn Fn(&mut Event), &away] {
            let mut event = opened.clone();
            change(&mut event);
            let previous = Some(CAL.to_string()).filter(|cal| *cal != event.calendar_id);
            let save = EventSave {
                event,
                previous_calendar_id: previous,
                before: None,
                changed_occurrences: Vec::new(),
                may_wait: true,
                kept: None,
            };
            is_conflict(update_event(&f.host(), save).await);
        }
        let settled = settle_event(&f.host(), "Standup", CAL, Some(opened)).await;
        assert!(matches!(settled, Err(Error::Conflict(_))), "{settled:?}");
        assert_eq!(f.diary.asked(), [""; 0]);

        f.saves("Standup", title("Daily")).await.unwrap();
        assert_eq!(f.skipped().len(), 0);
        f.deletes(TENTH).await.unwrap();
        f.offline();
        f.saves("Standup", title("Stand up")).await.unwrap();
        f.later().await;
        assert_eq!(f.skipped(), [at("10T08:00")]);
        assert_eq!(f.diary.row("Standup").unwrap().title, "Stand up");
    }
}

/// What waits for its account as it was before that became another one is not created, and
/// its series is not moved without it.
#[tokio::test]
async fn one_of_another_login_keeps_its_series() {
    let f = standup(false);
    f.detaches_later("10T08:00", "Retro").await;
    let other = "UPDATE write_operations SET made_for = 'another'";
    let changed = f.store.db.with_conn(|c| c.execute(other, []));
    assert_eq!(changed.unwrap(), 1);
    let away = |series: &mut Event| series.calendar_id = "cal-b".into();
    let is_held_up = |failed: Error| {
        assert_eq!(failed.refusal(), Some(WriteRefusal::EarlierChangeWaits));
    };
    is_held_up(f.saves("Standup", away).await.unwrap_err());
    is_held_up(f.saves("Standup", every_other_week).await.unwrap_err());
    let opened = f.shown("Standup");
    let settled = settle_event(&f.host(), "Standup", CAL, opened).await;
    is_held_up(settled.unwrap_err());
    assert_eq!(f.diary.asked(), [""; 0]);
    assert!(f.diary.row("Standup").is_some());
    assert_eq!(f.states(), [OperationState::Waiting]);
}

/// Exchange names each occurrence with a row of its own in the series. The event that was
/// to take the place of the one on the 10th was turned away.
async fn turned_away_at_exchange() -> Fixture {
    let f = standup(true);
    f.diary.elsewhere("Standup", |series| {
        series.recurrence.as_mut().unwrap().exceptions = vec![at("10T08:00")];
    });
    f.reads_all();
    f.detaches_later("10T08:00", "Retro").await;
    f.answers(Answer::Fails(Error::server_refused(403, "read only")));
    f.later().await;
    assert_eq!(f.on_the_tenth().len(), 1);
    f
}

/// A series opened anew lacks no occurrence, though it names one that is shown.
#[tokio::test]
async fn a_row_of_its_own_is_named_in_its_series() {
    let f = turned_away_at_exchange().await;
    let opened = f.shown("Standup");
    let settled = settle_event(&f.host(), "Standup", CAL, opened).await;
    settled.unwrap();
    f.saves("Standup", every_other_week).await.unwrap();

    // Moved, the series names the deleted ones only: this copy is an older one.
    let away = |series: &mut Event| series.calendar_id = "cal-b".into();
    let failed = f.saves("Standup", away).await.unwrap_err();
    assert!(matches!(failed, Error::Conflict(_)), "{failed:?}");
    f.saves("Standup", |series| {
        away(series);
        series.recurrence.as_mut().unwrap().exceptions.clear();
    })
    .await
    .unwrap();
    assert_eq!(f.diary.row("Standup"), None);
}

/// The new part of such a series names the deleted occurrences only. One that names the
/// 10th was made when it was to go: nothing is written.
#[tokio::test]
async fn a_new_part_without_an_occurrence_that_is_shown_is_an_older_one() {
    let f = turned_away_at_exchange().await;
    let read = || vec!["read Standup".to_string()];
    for (deleted, splits) in [(vec![at("10T08:00")], false), (Vec::new(), true)] {
        f.diary.asked();
        let opened = f.shown("Standup").unwrap();
        let mut tail = new("From the 10th on");
        let mut repeat = opened.recurrence.clone().unwrap();
        repeat.exceptions = deleted;
        tail.recurrence = Some(repeat);
        let split = SeriesSplit {
            opened,
            head_rule: "FREQ=WEEKLY;UNTIL=20260809T235959Z".into(),
            cut_at: at("10T08:00"),
            tells: false,
            tail: EventCreate {
                calendar_id: CAL.into(),
                event: tail,
                use_calendar_defaults: false,
                may_wait: false,
                asked: Default::default(),
            },
            private_reminders: None,
            kept: None,
        };
        match split_series(&f.host(), split).await {
            Ok(SeriesSplitOutcome::Done { .. }) => assert!(splits),
            Err(Error::Conflict(_)) => assert_eq!((splits, f.diary.asked()), (false, read())),
            other => panic!("{other:?}"),
        }
    }
}

/// An occurrence is saved by itself, though its series was opened without another one that
/// is shown again.
#[tokio::test]
async fn another_occurrence_is_saved_meanwhile() {
    let f = standup(false);
    f.detaches_later("10T08:00", "Retro").await;
    let opened = f.shown("Standup").unwrap();
    f.answers(Answer::Fails(Error::server_refused(403, "read only")));
    f.later().await;
    let mut event = crate::reminders::date_of(&opened, at("17T08:00"));
    event.title = "Planning".into();
    let save = EventSave {
        event,
        previous_calendar_id: None,
        before: Some(opened),
        changed_occurrences: Vec::new(),
        may_wait: true,
        kept: None,
    };
    let saved = update_event(&f.host(), save).await.unwrap();
    assert_eq!(saved.title, "Planning");
    assert_eq!(f.on_the_tenth().len(), 0);
    assert_eq!(f.left_empty().len(), 0);
}

/// A provider that keeps a deleted occurrence as a row that is cancelled does not name it
/// in the series any more: a copy opened while its slot was still to go is no older one.
#[tokio::test]
async fn a_deleted_occurrence_is_a_cancelled_row() {
    for turned_away in [false, true] {
        let f = standup(false);
        f.detaches_later("10T08:00", "Retro").await;
        let opened = f.shown("Standup").unwrap();
        if turned_away {
            f.answers(Answer::Fails(Error::server_refused(403, "read only")));
        }
        f.later().await;
        f.diary.elsewhere("Standup", |series| {
            series.recurrence.as_mut().unwrap().exceptions.clear();
        });
        let mut gone = crate::reminders::date_of(&f.diary.row("Standup").unwrap(), at("10T08:00"));
        gone.cancelled = true;
        f.diary.rows.lock().unwrap().push(gone);
        f.reads_all();
        let away = |series: &mut Event| series.calendar_id = "cal-b".into();
        f.saves_over(opened, away).await.unwrap();
        assert_eq!(f.diary.row("Standup"), None);
    }
}

/// Its series is deleted, or ends before it: the event is created all the same, and there
/// is no slot left to take out.
#[tokio::test]
async fn its_series_goes_before_it() {
    for cut in [false, true] {
        let f = standup(false);
        f.detaches_later("17T08:00", "Retro").await;
        f.diary.elsewhere("Standup", |series| {
            if cut {
                let repeat = series.recurrence.as_mut().unwrap();
                repeat.rrule = "FREQ=WEEKLY;UNTIL=20260811T080000Z".into();
            }
        });
        if !cut {
            f.diary
                .rows
                .lock()
                .unwrap()
                .retain(|row| row.id != "Standup");
        }
        f.later().await;
        assert_eq!(f.how_many("Retro"), 1);
        let states = f.states();
        assert!(
            states.iter().all(|state| *state == OperationState::Landed),
            "{states:?}"
        );
        assert_eq!(f.mark(SEVENTEENTH), None);
    }
}

/// An account that is taken away takes what waits of it along.
#[tokio::test]
async fn an_account_that_goes_leaves_nothing() {
    let f = standup(false);
    f.detaches_later("10T08:00", "Retro").await;
    let count = "SELECT count(*) FROM replaced_items";
    let left = f.store.db.with_conn(|c| {
        crate::operations::journal::give_up_account(c, ACC)?;
        Ok::<_, crate::db::DbError>(c.query_row(count, [], |row| row.get::<_, i64>(0))?)
    });
    assert_eq!(left.unwrap(), 0);
    // It is still said what it was to be.
    let news = f.store.operations.news().unwrap();
    assert!(news[0].origin.is_some(), "{news:?}");
}
