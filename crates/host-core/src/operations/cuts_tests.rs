//! "This and all following" deleted while its provider cannot be reached: the series ends
//! earlier, and what it had behind that is gone at once.

use super::occurrences::{leaves_back, midnight, of_days};
use super::*;
use crate::cache::series_rows;

/// An occurrence of "Standup" before the cut and one behind it, each with a row of its own.
const TENTH: &str = "Standup::rid::2026-08-10T08:00:00+00:00";
const TWENTY_FOURTH: &str = "Standup::rid::2026-08-24T08:00:00+00:00";

/// Until right before the 17th.
const CUT: &str = "FREQ=WEEKLY;UNTIL=20260817T075959Z";

/// A series that has changed occurrences of the 10th and the 24th.
fn standup() -> Fixture {
    let behind = Event {
        title: "Retro".into(),
        start: at("24T15:00"),
        end: at("24T16:00"),
        ..named(TWENTY_FOURTH)
    };
    Fixture::with(Diary::default(), &[moved_occurrence(), behind])
}

fn cut(row: &mut Event) {
    row.truncate_tail_overrides = true;
    row.recurrence.as_mut().unwrap().rrule = CUT.into();
}

impl Fixture {
    /// The series is cut before the 17th, without a connection.
    async fn cuts(&self) -> Event {
        self.offline();
        let shown = self.saves("Standup", cut).await.unwrap();
        self.diary.asked();
        shown
    }

    /// The ids shown of "Standup".
    fn of_the_series(&self) -> Vec<String> {
        let shown = self.shown_in(august()).into_iter().map(|row| row.id);
        shown.filter(|id| id.starts_with("Standup")).collect()
    }

    /// The titles a search for `word` finds.
    pub(super) fn finds(&self, word: &str) -> Vec<String> {
        let filters = SearchFilters::default();
        let hits = self.store.cache.search_events_fts(word, &filters).unwrap();
        hits.into_iter().map(|row| row.title).collect()
    }

    fn rule(&self) -> String {
        let shown = self.shown("Standup").unwrap();
        shown.recurrence.unwrap().rrule
    }

    fn rows_there(&self) -> Vec<String> {
        let rows = self.diary.rows.lock().unwrap();
        let of_it = rows.iter().filter(|row| row.id.starts_with("Standup::"));
        of_it.map(|row| row.id.clone()).collect()
    }
}

/// The cut waits, although the series has a changed occurrence it keeps. What is behind it
/// leaves every view and the search at once, and its provider's store with its arrival.
#[tokio::test]
async fn a_cut_waits() {
    let f = standup();
    let shown = f.cuts().await;
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert!(!shown.truncate_tail_overrides, "a word for its provider");
    assert_eq!(f.shown("Standup"), Some(shown));
    assert_eq!(f.rule(), CUT);
    assert_eq!(f.of_the_series(), ["Standup", TENTH]);
    assert_eq!(f.shown_in(day(24)), []);
    assert_eq!(f.finds("\"Retro\""), [] as [&str; 0]);
    let apart = series_rows(&f.store.registry, &f.store.cache, CAL, "Standup");
    let apart: Vec<_> = { apart.unwrap().rows }
        .into_iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(apart, [TENTH]);
    assert_eq!(f.rows_there(), [TENTH, TWENTY_FOURTH], "nothing arrived");

    assert_eq!(f.later().await, ["read Standup", "save Standup"]);
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(
        f.rows_there(),
        [TENTH],
        "its provider was told that it is cut"
    );
    assert_eq!(f.of_the_series(), ["Standup", TENTH]);
    assert_eq!(f.rule(), CUT);
    assert_eq!(f.shown_in(day(24)), []);
}

/// Taken back, the series goes on, with what was changed of it.
#[tokio::test]
async fn a_cut_you_discard_leaves_the_series_as_it_was() {
    let f = standup();
    f.cuts().await;
    let id = f.listed().remove(0).id;
    assert!(f.operations.discard(&id).unwrap());
    assert_eq!(f.of_the_series(), ["Standup", TENTH, TWENTY_FOURTH]);
    assert_eq!(f.rule(), "FREQ=WEEKLY");
    assert_eq!(f.finds("\"Retro\""), ["Retro"]);
    assert_eq!(f.later().await, [] as [&str; 0]);
}

/// The deleted occurrences its provider brings back with it are news, told once like it.
#[tokio::test]
async fn a_cut_names_the_deletions_that_came_back() {
    let diary = Diary {
        brings_back: vec![at("10T08:00")],
        ..Diary::default()
    };
    let f = Fixture::with(diary, &[]);
    f.cuts().await;
    f.later().await;
    assert_eq!(f.states(), [OperationState::Landed]);
    let news = f.operations.news().unwrap();
    assert_eq!((news.len(), &news[0].back), (1, &vec![at("10T08:00")]));
    assert_eq!(f.operations.news().unwrap(), []);
    let shown = f.shown("Standup").unwrap();
    assert!(shown.deletions_not_restored.is_empty(), "a row keeps none");
}

/// The ones it had no time to delete again are no news: Aperio deletes them later.
#[tokio::test]
async fn a_cut_deletes_what_came_back_later() {
    let f = Fixture::with(leaves_back(&["10T08:00"]), &[]);
    f.skips("10T08:00").await;
    f.cuts().await;
    f.later().await;
    f.later().await;
    assert_eq!(f.skipped(), [at("10T08:00")]);
    assert!(f.states().iter().all(|state| !state.is_open()));
    assert!(f
        .operations
        .news()
        .unwrap()
        .iter()
        .all(|new| new.back.is_empty()));
}

/// What waits of an occurrence behind the cut is over once that arrived, and what waits of
/// one before it goes out after it.
#[tokio::test]
async fn what_waits_behind_a_cut_is_over_with_it() {
    let f = standup();
    for (id, text) in [(TENTH, "Planning"), (TWENTY_FOURTH, "Review")] {
        f.offline();
        f.saves(id, title(text)).await.unwrap();
    }
    assert_eq!(f.finds("\"Review\""), ["Review"]);
    f.cuts().await;
    assert_eq!(f.of_the_series(), ["Standup", TENTH]);
    assert_eq!(f.finds("\"Review\""), [] as [&str; 0]);

    let asked = f.later().await;
    let to_the_series = ["read Standup", "save Standup"];
    assert_eq!(asked[..2], to_the_series);
    assert_eq!(asked[2..], ["read Standup", "save Planning"]);
    assert_eq!(f.rows_there(), [TENTH]);
    assert_eq!(f.states(), [OperationState::Landed; 2]);
}

/// An occurrence without a row of its own goes the same way.
#[tokio::test]
async fn a_change_without_a_row_goes_with_the_cut() {
    let f = Fixture::new();
    f.offline();
    f.skips("24T08:00").await.unwrap();
    f.cuts().await;
    assert_eq!(f.of_the_series(), ["Standup"]);
    assert_eq!(f.shown_in(day(24)), []);
    assert_eq!(f.later().await, ["read Standup", "save Standup"]);
    assert_eq!(f.states(), [OperationState::Landed]);
    let there = f.diary.row("Standup").unwrap().recurrence.unwrap();
    assert_eq!(there.exceptions, [] as [DateTime<Utc>; 0]);
}

/// Nobody hears an answer to the cut: whether it arrived is seen by the series.
#[tokio::test]
async fn a_cut_whose_answer_is_lost_is_seen_by_its_end() {
    let f = standup();
    f.answers(Answer::Lost(Error::Network("reset".into())));
    let shown = f.saves("Standup", cut).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
    assert_eq!(f.of_the_series(), ["Standup", TENTH]);
    assert_eq!(f.later().await, ["read Standup"]);
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.of_the_series(), ["Standup", TENTH]);
    assert_eq!(f.shown("Standup").unwrap().pending, None);
}

/// An occurrence somebody else deleted meanwhile stays deleted.
#[tokio::test]
async fn a_cut_brings_back_nothing_somebody_deleted() {
    let f = standup();
    f.cuts().await;
    f.diary.elsewhere("Standup", |row| {
        row.recurrence = weekly(&["03T08:00"]);
    });
    f.later().await;
    assert_eq!(f.states(), [OperationState::Landed]);
    let there = f.diary.row("Standup").unwrap().recurrence.unwrap();
    assert_eq!(
        (there.rrule.as_str(), there.exceptions),
        (CUT, vec![at("03T08:00")])
    );
}

/// The series is another one by now than the one you cut: what is behind that is not
/// deleted before you were asked. The calendar shows the series as you left it until then.
#[tokio::test]
async fn a_cut_of_another_series_is_a_question() {
    let f = standup();
    f.cuts().await;
    f.diary.elsewhere("Standup", place("Turin"));
    assert_eq!(f.later().await, ["read Standup"]);
    assert_eq!(f.states(), [OperationState::Question]);
    assert_eq!(f.of_the_series(), ["Standup", TENTH]);
    assert!(f.diary.row(TWENTY_FOURTH).is_some());
}

/// Where it repeats in another way by now and has changed occurrences, there is no
/// answer that would keep those: the cut is turned down, and the series stands whole.
#[tokio::test]
async fn a_cut_of_a_series_that_repeats_another_way_is_over() {
    let f = standup();
    f.cuts().await;
    f.diary.elsewhere("Standup", |row| {
        row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;INTERVAL=2".into();
    });
    assert_eq!(f.later().await, ["read Standup"]);
    assert_eq!(f.states(), [OperationState::Refused]);
    assert_eq!(f.of_the_series(), ["Standup", TENTH, TWENTY_FOURTH]);
    assert_eq!(f.rule(), "FREQ=WEEKLY;INTERVAL=2");
}

/// The days of a series of whole days are known however its occurrences spell them.
#[tokio::test]
async fn a_series_of_days_is_cut_on_a_day() {
    let of_day = |day: u32| {
        let slot = midnight(day) + chrono::Duration::hours(2);
        Event {
            all_day: true,
            start: midnight(day),
            end: midnight(day + 1),
            ..named(&format!("Days::rid::{}", slot.to_rfc3339()))
        }
    };
    let rows = [of_days("FREQ=DAILY"), of_day(10), of_day(11)];
    let f = Fixture::with(Diary::default(), &rows);
    let shown = || {
        let shown = f.shown_in(august()).into_iter().map(|row| row.id);
        shown
            .filter(|id| id.starts_with("Days::"))
            .collect::<Vec<_>>()
    };
    f.offline();
    let until = |row: &mut Event| {
        row.truncate_tail_overrides = true;
        row.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;UNTIL=20260810".into();
    };
    f.saves("Days", until).await.unwrap();
    assert_eq!(shown(), [rows[1].id.as_str()]);
    f.later().await;
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(shown(), [rows[1].id.as_str()]);
}

/// An editor opened before the cut still shows an occurrence that is behind it: saving that
/// waits for nothing.
#[tokio::test]
async fn an_occurrence_behind_a_cut_does_not_wait() {
    let f = standup();
    let opened = f.shown(TWENTY_FOURTH).unwrap();
    f.cuts().await;
    f.offline();
    let failed = f.saves_over(opened, title("Review")).await.unwrap_err();
    assert_eq!(failed.landed(), Landed::Never, "{failed:?}");
    assert_eq!(f.states(), [OperationState::Waiting]);
    assert_eq!(f.of_the_series(), ["Standup", TENTH]);
}

/// A series whose deletion waits is not kept by a cut.
#[tokio::test]
async fn a_cut_takes_back_no_deletion() {
    let f = standup();
    f.offline();
    f.deletes("Standup").await.unwrap();
    f.offline();
    let failed = f.saves("Standup", cut).await.unwrap_err();
    assert_eq!(failed.landed(), Landed::Never, "{failed:?}");
    let mark = f.shown("Standup").unwrap().pending;
    assert_eq!(mark, Some(PendingMark::Deleting));
    assert_eq!(f.states(), [OperationState::Waiting]);
}

/// A second edit of the series goes on behind the cut, and keeps its end.
#[tokio::test]
async fn a_cut_series_is_edited_further() {
    let f = standup();
    f.cuts().await;
    let shown = f.saves("Standup", title("Daily")).await.unwrap();
    assert_eq!(shown.recurrence.unwrap().rrule, CUT);
    assert_eq!(f.of_the_series(), ["Standup", TENTH]);
    f.later().await;
    let there = f.diary.row("Standup").unwrap();
    assert_eq!(there.title, "Daily");
    assert_eq!(there.recurrence.unwrap().rrule, CUT);
    assert_eq!(f.rows_there(), [TENTH]);
    assert_eq!(f.of_the_series(), ["Standup", TENTH]);
}

/// Until right before the 10th.
const EARLIER: &str = "FREQ=WEEKLY;UNTIL=20260810T075959Z";

/// Cut once more further up, the series ends there, whether or not the first cut may have
/// arrived already.
#[tokio::test]
async fn a_second_cut_ends_the_series_earlier() {
    let lost = Answer::Lost(Error::Network("reset".into()));
    for first in [Answer::Fails(Error::unreached("no route")), lost] {
        let f = standup();
        f.answers(first);
        f.saves("Standup", cut).await.unwrap();
        let earlier = |row: &mut Event| {
            cut(row);
            row.recurrence.as_mut().unwrap().rrule = EARLIER.into();
        };
        f.saves("Standup", earlier).await.unwrap();
        assert_eq!(f.rule(), EARLIER);
        assert_eq!(f.of_the_series(), ["Standup"]);
        f.later().await;
        let there = f.diary.row("Standup").unwrap().recurrence.unwrap();
        assert_eq!(there.rrule, EARLIER);
        assert_eq!(f.rows_there(), [] as [&str; 0]);
        assert_eq!(f.rule(), EARLIER);
        assert!(f
            .states()
            .iter()
            .all(|state| *state == OperationState::Landed));
    }
}

/// An earlier end chosen in the editor counts behind a cut as well.
#[tokio::test]
async fn an_earlier_end_behind_a_cut_counts() {
    let f = Fixture::new();
    f.answers(Answer::Lost(Error::Network("reset".into())));
    f.saves("Standup", cut).await.unwrap();
    let ends = |row: &mut Event| row.recurrence.as_mut().unwrap().rrule = EARLIER.into();
    f.saves("Standup", ends).await.unwrap();
    f.later().await;
    let there = f.diary.row("Standup").unwrap().recurrence.unwrap();
    assert_eq!(there.rrule, EARLIER);
    assert_eq!(f.rule(), EARLIER);
}

/// A name given to the series while nobody knew whether its cut had arrived goes out
/// without that cut once you discarded it, and takes nothing away that stands behind there.
#[tokio::test]
async fn an_edit_over_a_discarded_cut_cuts_nothing() {
    let f = standup();
    f.answers(Answer::Fails(Error::Network("reset".into())));
    f.saves("Standup", cut).await.unwrap();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.diary.elsewhere("Standup", place("Turin"));
    f.later().await;
    let mut listed = f.listed().into_iter();
    let asks = listed.find(|change| change.state == OperationState::Question);
    assert!(f.operations.discard(&asks.unwrap().id).unwrap());
    f.later().await;
    let there = f.diary.row("Standup").unwrap();
    assert_eq!(there.title, "Daily");
    assert_eq!(there.recurrence.unwrap().rrule, "FREQ=WEEKLY");
    assert_eq!(f.rows_there(), [TENTH, TWENTY_FOURTH]);
    assert_eq!(f.of_the_series(), ["Standup", TENTH, TWENTY_FOURTH]);
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// Somebody moved the series to the afternoon and you still want it cut: it keeps the new
/// time and has nothing from the day on that you chose.
#[tokio::test]
async fn a_cut_you_insist_on_keeps_the_new_time() {
    let f = standup();
    f.cuts().await;
    f.diary.elsewhere("Standup", |row| {
        row.start = at("03T14:00");
        row.end = at("03T15:00");
    });
    f.later().await;
    assert_eq!(f.states(), [OperationState::Question]);
    let id = f.listed().remove(0).id;
    assert!(f.operations.decide(&id, true).unwrap());
    f.later().await;
    assert_eq!(f.states(), [OperationState::Landed]);
    let there = f.diary.row("Standup").unwrap();
    assert_eq!(there.start, at("03T14:00"));
    let rule = there.recurrence.unwrap().rrule;
    assert_eq!(rule, "FREQ=WEEKLY;UNTIL=20260816T235958Z");
    assert_eq!(f.rows_there(), [TENTH]);
}

/// Another edit of the series is no answer to what its cut asks.
#[tokio::test]
async fn an_edit_of_a_cut_that_asks_answers_nothing() {
    let f = standup();
    f.cuts().await;
    f.diary.elsewhere("Standup", |row| {
        row.start = at("03T14:00");
        row.end = at("03T15:00");
    });
    f.later().await;
    assert_eq!(f.states(), [OperationState::Question]);
    let _ = f.saves("Standup", title("Daily")).await;
    f.later().await;
    assert_eq!(f.states(), [OperationState::Question]);
    let there = f.diary.row("Standup").unwrap();
    assert_eq!(there.recurrence.unwrap().rrule, "FREQ=WEEKLY");
    assert_eq!(f.rows_there(), [TENTH, TWENTY_FOURTH]);

    let id = f.listed().remove(0).id;
    assert!(f.operations.decide(&id, true).unwrap());
    f.later().await;
    assert_eq!(f.states(), [OperationState::Landed]);
    let there = f.diary.row("Standup").unwrap();
    assert_eq!(
        (there.title.as_str(), there.start),
        ("Daily", at("03T14:00"))
    );
    assert_eq!(f.rows_there(), [TENTH]);
}

/// The series an hour earlier.
fn earlier_hour(row: &mut Event) {
    row.start = at("03T07:00");
    row.end = at("03T08:00");
}

/// Another time for the series does not wait behind its cut, nor a cut behind that: the one
/// that waits goes out first, and where it cannot, nothing is changed.
#[tokio::test]
async fn a_cut_and_another_time_go_one_after_the_other() {
    type Save = fn(&mut Event);
    let both: [(Save, Save); 2] = [(cut, earlier_hour), (earlier_hour, cut)];
    for (first, second) in both {
        let f = Fixture::new();
        f.offline();
        let waits = f.saves("Standup", first).await.unwrap();
        f.offline();
        let refused = f.saves("Standup", second).await.unwrap_err();
        assert_eq!(refused.landed(), Landed::Never);
        assert_eq!(f.shown("Standup").unwrap(), waits);
        assert_eq!(f.states(), [OperationState::Waiting]);

        f.saves("Standup", second).await.unwrap();
        assert_eq!(f.states(), [OperationState::Landed]);
        for row in [f.diary.row("Standup"), f.shown("Standup")].map(Option::unwrap) {
            assert_eq!(row.start, at("03T07:00"));
            assert_eq!(row.recurrence.unwrap().rrule, CUT);
        }
    }
}

/// Nor does one that was turned away once you send it anew: the one that waits by now goes
/// out first. Then you are asked, for the series is another one than you made it for: a cut
/// you insist on ends it on the day you chose, and another time or repeat takes the end back.
#[tokio::test]
async fn tried_anew_they_go_one_after_the_other_too() {
    type Save = fn(&mut Event);
    let on_tuesday: Save = |row| {
        row.start += chrono::Duration::days(1);
        row.end += chrono::Duration::days(1);
        row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=TU".into();
    };
    let (time, repeat) = (EventPart::Time, EventPart::Repeat);
    let by_day = "FREQ=WEEKLY;UNTIL=20260816T235958Z";
    let both: [(Save, Save, _, _, _); 4] = [
        (cut, earlier_hour, vec![repeat], "03T07:00", by_day),
        (
            earlier_hour,
            cut,
            vec![time, repeat],
            "03T07:00",
            "FREQ=WEEKLY",
        ),
        // The weekday belongs to the repeat, which is yours again.
        (cut, on_tuesday, vec![repeat, time], "03T08:00", CUT),
        (
            on_tuesday,
            cut,
            vec![time, repeat],
            "04T08:00",
            "FREQ=WEEKLY;BYDAY=TU",
        ),
    ];
    for (turned_away, waits, says, start, rule) in both {
        let f = Fixture::new();
        f.offline();
        f.saves("Standup", turned_away).await.unwrap();
        f.answers(Answer::Fails(Error::server_refused(403, "read only")));
        f.later().await;
        assert_eq!(f.states(), [OperationState::Refused]);
        let id = f.listed().remove(0).id;
        f.offline();
        let shown = f.saves("Standup", waits).await.unwrap();

        f.offline();
        let still = f.operations.retry(&id).await.unwrap().unwrap();
        assert_eq!(still.state, OperationState::Refused);
        let why = still.reason.and_then(|reason| reason.refusal);
        assert_eq!(why, Some(WriteRefusal::EarlierChangeWaits));
        assert_eq!(f.shown("Standup").unwrap(), shown);

        let asks = f.operations.retry(&id).await.unwrap().unwrap();
        assert_eq!(asks.state, OperationState::Question);
        assert_eq!(f.parts(), says);
        let there = f.diary.row("Standup").unwrap();
        assert_eq!(there.start, shown.start);
        assert_eq!(there.recurrence, shown.recurrence);

        assert!(f.operations.decide(&id, true).unwrap());
        f.later().await;
        assert_eq!(f.states(), [OperationState::Landed; 2]);
        let there = f.diary.row("Standup").unwrap();
        assert_eq!(there.start, at(start));
        assert_eq!(there.recurrence.unwrap().rrule, rule);
    }
}

/// What the one that arrives says as well is over in the one that was turned away: an older
/// title does not come back with a cut you try anew.
#[tokio::test]
async fn a_newer_title_stays_as_a_refused_cut_is_tried_anew() {
    let f = Fixture::new();
    f.offline();
    let cut_and_named = |row: &mut Event| {
        cut(row);
        row.title = "Daily".into();
    };
    f.saves("Standup", cut_and_named).await.unwrap();
    f.answers(Answer::Fails(Error::server_refused(403, "read only")));
    f.later().await;
    let id = f.listed().remove(0).id;
    let moved_and_named = |row: &mut Event| {
        earlier_hour(row);
        row.title = "Weekly".into();
    };
    f.saves("Standup", moved_and_named).await.unwrap();

    let asks = f.operations.retry(&id).await.unwrap().unwrap();
    assert_eq!(asks.state, OperationState::Question);
    assert_eq!(f.parts(), [EventPart::Repeat]);
    assert!(f.operations.decide(&id, true).unwrap());
    f.later().await;
    let there = f.diary.row("Standup").unwrap();
    assert_eq!(
        (there.title.as_str(), there.start),
        ("Weekly", at("03T07:00"))
    );
}

/// Nor is another time an answer to what a cut asks.
#[tokio::test]
async fn another_time_waits_for_your_answer_to_a_cut() {
    let f = Fixture::new();
    f.cuts().await;
    f.diary.elsewhere("Standup", place("Turin"));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Question]);
    let refused = f.saves("Standup", earlier_hour).await.unwrap_err();
    assert_eq!(refused.refusal(), Some(WriteRefusal::EarlierChangeWaits));
    assert_eq!(f.states(), [OperationState::Question]);
    let there = f.diary.row("Standup").unwrap();
    assert_eq!(there.start, at("03T08:00"));
    assert_eq!(there.recurrence.unwrap().rrule, "FREQ=WEEKLY");
}

/// Made longer while offline, and cut within what was added: the later end goes out first.
#[tokio::test]
async fn a_cut_of_what_you_added_goes_after_it() {
    let ends = |rule: &'static str| {
        move |row: &mut Event| row.recurrence.as_mut().unwrap().rrule = rule.into()
    };
    let f = Fixture::new();
    f.saves("Standup", ends(EARLIER)).await.unwrap();
    f.offline();
    let longer = "FREQ=WEEKLY;UNTIL=20260914T075959Z";
    f.saves("Standup", ends(longer)).await.unwrap();
    f.offline();
    f.saves("Standup", cut).await.unwrap_err();
    assert_eq!(f.rule(), longer);
    f.saves("Standup", cut).await.unwrap();
    assert_eq!(f.rule(), CUT);
    let there = f.diary.row("Standup").unwrap().recurrence.unwrap();
    assert_eq!(there.rrule, CUT);
}
