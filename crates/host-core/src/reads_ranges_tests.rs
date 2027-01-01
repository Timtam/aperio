//! What becomes of a month a view asks for while its calendar is being read, or has just
//! been.

use chrono::{Datelike, Duration};
use tokio::sync::Semaphore;

use super::*;

/// A calendar that answers a read when it is let, and notes which ranges it was asked for.
/// Each month has one event, called after it.
struct Paced {
    /// It knows what changed, and says all there is of the calendar at once, as CalDAV, or
    /// what lies in the range, as Google. Without that it is read range by range, as a feed.
    changes: Option<bool>,
    asked: Mutex<Vec<DateRange>>,
    answers: Semaphore,
    /// What the next read fails with.
    fails: Mutex<Option<cal_core::Error>>,
    /// It has no events.
    empty: bool,
}

impl Paced {
    fn new(changes: Option<bool>) -> Self {
        Self {
            changes,
            asked: Mutex::default(),
            answers: Semaphore::new(0),
            fails: Mutex::default(),
            empty: false,
        }
    }

    fn asked(&self) -> Vec<DateRange> {
        self.asked.lock().unwrap().clone()
    }

    /// Let it answer `reads` of them, now or later.
    async fn answer(&self, reads: usize) {
        self.answers.add_permits(reads);
        settled().await;
    }

    async fn read(&self, range: DateRange) -> cal_core::Result<Vec<Event>> {
        self.asked.lock().unwrap().push(range);
        self.answers.acquire().await.unwrap().forget();
        if let Some(err) = self.fails.lock().unwrap().take() {
            return Err(err);
        }
        if self.empty {
            return Ok(Vec::new());
        }
        let years = (2010..2040).flat_map(|year| (1..=12).map(move |at| month(year, at)));
        let of_month = |range: DateRange| {
            let start = range.start + chrono::Duration::days(9);
            Event {
                start,
                end: start + chrono::Duration::hours(1),
                ..event(&name(range), 8, 9)
            }
        };
        let within = |event: &Event| event.start >= range.start && event.end <= range.end;
        Ok(years.map(of_month).filter(within).collect())
    }
}

#[async_trait]
impl CalendarFeature for Paced {
    async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        unreachable!("only events are read here")
    }
    async fn get_events(&self, _: &str, range: DateRange) -> cal_core::Result<Vec<Event>> {
        self.read(range).await
    }
    fn offers_changes(&self) -> bool {
        self.changes.is_some()
    }
    async fn get_events_delta(
        &self,
        _: &str,
        range: DateRange,
        _: Option<&str>,
    ) -> cal_core::Result<cal_core::ChangeSet<Event>> {
        let complete = self.changes == Some(true);
        let all = DateRange::new(month(2010, 1).start, month(2039, 12).end);
        let changes = self.read(if complete { all } else { range }).await?;
        Ok(cal_core::ChangeSet {
            changes,
            new_token: Some("next".into()),
            full_resync: true,
            complete,
            ..Default::default()
        })
    }
    async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
        unreachable!("reads write nothing")
    }
    async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
        unreachable!("reads write nothing")
    }
    async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
        unreachable!("reads write nothing")
    }
    async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
        unreachable!("no view asks for it here")
    }
}

fn month(year: i32, month: u32) -> DateRange {
    let first = |year, month| Utc.with_ymd_and_hms(year, month, 1, 0, 0, 0).unwrap();
    let end = if month == 12 {
        first(year + 1, 1)
    } else {
        first(year, month + 1)
    };
    DateRange::new(first(year, month), end)
}

fn name(month: DateRange) -> String {
    month.start.format("%Y-%m").to_string()
}

struct Paging {
    f: Fixture,
    paced: Arc<Paced>,
}

impl Paging {
    fn new(paced: Paced) -> Self {
        let f = Fixture::new("server", Provider::default());
        f.registry.note_calendar_route(CAL, ACC);
        let paced = Arc::new(paced);
        let paging = Self { f, paced };
        paging.answers_from_here_on(&paging.paced);
        paging
    }

    fn answers_from_here_on(&self, paced: &Arc<Paced>) {
        let calendars = Arc::clone(paced) as Arc<dyn CalendarFeature>;
        self.f
            .registry
            .register_host_adapter(ACC, Some(calendars), None);
    }

    /// A view opens `month`; what it shows at once.
    async fn opens(&self, month: DateRange) -> Vec<String> {
        let events = self.f.reads().events(CAL, month).await.unwrap();
        settled().await;
        ids(&events, |event| &event.id)
    }
}

/// A month opened while another is being read is read after it, whatever became of that.
#[tokio::test]
async fn a_month_opened_while_another_is_read_comes_after_it() {
    let (spring, autumn) = (month(2031, 3), month(2031, 9));
    let lost = || cal_core::Error::Network("lost".into());
    let busy = || {
        cal_core::Error::provider_busy(
            cal_core::BusyDetail::TooManyRequests,
            cal_core::BusyReach::Account,
        )
    };
    for changes in [None, Some(false), Some(true)] {
        for (fails, empty) in [
            (None, false),
            (None, true),
            (Some(lost()), false),
            (Some(busy()), false),
        ] {
            let told = format!("{changes:?} {fails:?} {empty}");
            // All there is comes with the first read, unless that fails.
            let reads = if changes == Some(true) && fails.is_none() {
                1
            } else {
                2
            };
            let paging = Paging::new(Paced {
                fails: Mutex::new(fails),
                empty,
                ..Paced::new(changes)
            });
            let paced = &paging.paced;
            assert!(paging.opens(spring).await.is_empty(), "{told}");
            for _ in 0..3 {
                assert!(paging.opens(autumn).await.is_empty(), "{told}");
            }
            assert_eq!(paced.asked().len(), 1, "{told}");

            paced.answer(1).await;
            assert_eq!(paced.asked().len(), reads, "{told}");
            paced.answer(5).await;
            assert_eq!(paced.asked().len(), reads, "{told}");

            let shown = if empty { vec![] } else { vec![name(autumn)] };
            assert_eq!(paging.opens(autumn).await, shown, "{told}");
            assert_eq!(paced.asked().len(), reads, "{told}");
            if changes.is_none() {
                assert_eq!(paced.asked(), [spring, autumn], "{told}");
            }
            // And the view hears of it, of an empty month too: until then it says that this
            // one is not read.
            assert!(!paging.f.heard().is_empty(), "{told}");
        }
    }
}

/// Just after a refresh a month nobody has read yet is read like any other.
#[tokio::test]
async fn a_month_opened_just_after_a_refresh_is_read() {
    for changes in [None, Some(false)] {
        let paging = Paging::new(Paced::new(changes));
        paging.paced.answer(5).await;
        for at in [month(2031, 3), month(2031, 9), month(2032, 5)] {
            paging.opens(at).await;
            assert_eq!(paging.opens(at).await, [name(at)], "{changes:?}");
        }
        assert_eq!(paging.paced.asked().len(), 3, "{changes:?}");
    }
}

/// Who goes back while another year waits keeps what is on the screen: the two are read in
/// one.
#[tokio::test]
async fn what_waited_leaves_there_what_was_read_before_it() {
    let this_year = Utc::now().year();
    // A view asks up to the last moment of its range.
    let asked = |at: DateRange| DateRange::new(at.start, at.end - Duration::milliseconds(1));
    let ahead = asked(month(this_year + 1, 12));
    let back = asked(month(this_year - 1, 1));
    let paging = Paging::new(Paced::new(Some(false)));
    for at in [ahead, back, ahead] {
        assert!(paging.opens(at).await.is_empty());
    }
    paging.paced.answer(5).await;
    for at in [ahead, back, ahead] {
        assert_eq!(paging.opens(at).await, [name(at)]);
    }
    assert_eq!(paging.paced.asked().len(), 2);
}

/// Only one of two months lying far apart fits the snapshot of a calendar that hands out
/// ranges. Two views that show them do not push each other out of it at once.
#[tokio::test]
async fn two_months_far_apart_do_not_take_turns_for_ever() {
    let paging = Paging::new(Paced::new(Some(false)));
    paging.paced.answer(50).await;
    for _ in 0..5 {
        paging.opens(month(2015, 3)).await;
        paging.opens(month(2035, 3)).await;
    }
    assert_eq!(paging.paced.asked().len(), 2);
}

/// Who goes back to the first of them within seconds gets it a little later: the read of
/// the second pushed it out.
#[tokio::test(start_paused = true)]
async fn a_month_pushed_out_comes_back() {
    let (first, second) = (month(2015, 3), month(2035, 3));
    let paging = Paging::new(Paced::new(Some(false)));
    paging.opens(first).await;
    paging.opens(second).await;
    assert!(paging.opens(first).await.is_empty());
    paging.paced.answer(50).await;
    assert_eq!(paging.paced.asked().len(), 2);
    assert!(paging.opens(first).await.is_empty());
    assert_eq!(paging.paced.asked().len(), 2);

    tokio::time::sleep(std::time::Duration::from_secs(6)).await;
    settled().await;
    assert_eq!(paging.paced.asked().len(), 3);
    assert_eq!(paging.opens(first).await, [name(first)]);
    // And then it is quiet.
    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    settled().await;
    assert_eq!(paging.paced.asked().len(), 3);
}

/// Something saved meanwhile has the running read thrown away. What waits for it is read by
/// what holds then, and by the adapter that is there then.
#[tokio::test]
async fn what_waits_is_read_by_what_holds_then() {
    let (spring, autumn) = (month(2031, 3), month(2031, 9));
    let paging = Paging::new(Paced::new(None));
    paging.opens(spring).await;
    paging.opens(autumn).await;
    paging
        .f
        .cache
        .invalidate(ACC, SyncScope::Events, CAL)
        .unwrap();
    let other = Arc::new(Paced::new(None));
    paging.answers_from_here_on(&other);
    other.answer(5).await;
    paging.paced.answer(5).await;

    assert_eq!(paging.paced.asked(), [spring]);
    assert_eq!(other.asked(), [autumn]);
    assert_eq!(paging.opens(autumn).await, [name(autumn)]);
    assert!(paging.opens(spring).await.is_empty());
}

/// A view says of a month nobody has read that it is not loaded yet. It is told to look again
/// once that was read, also where nothing is in it, and no more after that.
#[tokio::test]
async fn an_empty_month_is_told_of_once() {
    for changes in [None, Some(false), Some(true)] {
        let paging = Paging::new(Paced {
            empty: true,
            ..Paced::new(changes)
        });
        let spring = month(2031, 3);
        let has_read = || paging.f.reads().has_read(CAL, spring);
        paging.opens(spring).await;
        assert!(!has_read(), "{changes:?}");
        assert!(paging.f.heard().is_empty(), "{changes:?}");
        paging.paced.answer(1).await;
        assert!(has_read(), "{changes:?}");
        assert_eq!(paging.f.heard(), [format!("events {CAL}")], "{changes:?}");

        paging.f.age(crate::cache::SWR_TTL_SECS + 60);
        paging.opens(spring).await;
        paging.paced.answer(1).await;
        assert_eq!(paging.paced.asked().len(), 2, "{changes:?}");
        assert_eq!(paging.f.heard().len(), 1, "{changes:?}");
    }
}

/// One that cannot be read stays unread.
#[tokio::test]
async fn a_month_that_cannot_be_read_stays_unread() {
    let paging = Paging::new(Paced::new(None));
    *paging.paced.fails.lock().unwrap() = Some(cal_core::Error::Network("lost".into()));
    paging.opens(month(2031, 3)).await;
    paging.paced.answer(1).await;
    assert!(!paging.f.reads().has_read(CAL, month(2031, 3)));
    assert!(paging.f.reads().has_read("local-calendar", month(2031, 3)));
}
