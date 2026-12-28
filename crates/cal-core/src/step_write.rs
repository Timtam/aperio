//! A write that settles in steps: one request the provider confirms, then
//! more that complete it — or that take it back (decisions 202-213).
//!
//! A provider may not take a new series' deleted and changed occurrences with
//! it, or Aperio may not trust how it takes them: the adapter creates the
//! series bare, removes and changes them again one by one and checks the
//! result, and where that fails it deletes the series again
//! ([`NewEvent::settles_in_steps`]). A provider may invite with the series or
//! only once it is proved. What such a write may take, which deletions it
//! writes again and how its outcome names the invitees is decided once, here,
//! for every adapter that writes a series this way. The order of the steps, the
//! pacing and the clock are the run's: `series-steps` for a provider whose
//! occurrences are deleted by their ids, Exchange's own where they are deleted
//! by their place in the series. This crate reads no clock (it is compiled to
//! WebAssembly too), so everything here takes the durations and days the run
//! measured.

use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};

use crate::event_anchor::all_day_slot_day;
use crate::types::NewEvent;

/// How long the steps after the first write may take, and the time kept back
/// to take that write back (decision 213).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettleBudget {
    /// For the steps that complete the write. It starts when the provider
    /// confirms the first write, which is never cut short itself (226): a slow
    /// first write must not leave nothing for the steps.
    pub settle: Duration,
    /// For taking the first write back, from the moment a step fails.
    pub undo: Duration,
}

/// A new series and its deleted occurrences: fifteen seconds to delete them
/// and prove it, fifteen more to delete the series again (213).
pub const SERIES_WITH_DELETIONS: SettleBudget = SettleBudget {
    settle: Duration::from_secs(15),
    undo: Duration::from_secs(15),
};

/// The time each changed occurrence adds to [`SERIES_WITH_DELETIONS`]…
const PER_CHANGED_OCCURRENCE: Duration = Duration::from_secs(1);

/// …for this many of them at most, so that the steps after the create, with
/// the take-back, end within a minute.
const MOST_COUNTED: u32 = 30;

/// The same for a series an earlier try left unfinished
/// ([`NewEvent::resumes`]), and there for every one of them: each try writes all
/// of them again, so a time only some fit into would never end. Nobody waits
/// at a dialog for it.
const PER_CHANGED_ON_A_RESUME: Duration = Duration::from_secs(3);

impl NewEvent {
    /// Whether an adapter whose provider takes a series without its deleted
    /// and changed occurrences writes this one in steps: it repeats and has
    /// some.
    pub fn settles_in_steps(&self) -> bool {
        self.recurrence.as_ref().is_some_and(|r| {
            !r.rrule.trim().is_empty()
                && !(r.exceptions.is_empty() && self.changed_occurrences.is_empty())
        })
    }

    /// What those steps may take: [`SERIES_WITH_DELETIONS`], and a second more
    /// to settle for each changed occurrence, which takes more than one
    /// request. Without it a series with many could never be moved at all. A
    /// series an earlier try left unfinished gets more, whatever their number.
    pub fn settle_budget(&self) -> SettleBudget {
        let changed = u32::try_from(self.changed_occurrences.len()).unwrap_or(u32::MAX);
        let for_changed = match self.resumes {
            Some(_) => PER_CHANGED_ON_A_RESUME.saturating_mul(changed),
            None => PER_CHANGED_OCCURRENCE * changed.min(MOST_COUNTED),
        };
        SettleBudget {
            settle: SERIES_WITH_DELETIONS.settle.saturating_add(for_changed),
            ..SERIES_WITH_DELETIONS
        }
    }
}

/// Whether one more request fits in what is left of a budget: the wait before
/// it and the slowest request of these steps so far. One that does not fit is
/// not sent, so a budget runs out between requests rather than inside one the
/// adapter would have to abandon halfway.
///
/// The first request of a take-back is sent whatever this says (226): without
/// it nothing can be taken back at all. Only a wait the provider named that
/// fits is sat out before it ([`take_back_wait`]).
pub fn may_send(remaining: Duration, wait: Duration, slowest: Duration) -> bool {
    wait.checked_add(slowest)
        .is_some_and(|needed| needed <= remaining)
}

/// What a take-back sits out before its first request (G4, Toni
/// 2026-12-19): what is left of the wait the provider named, where it and the
/// time that request takes fit the time kept to take back. That time is the
/// slowest request so far, and at least `floor`, the least the first request
/// of a take-back is always given (226), so a request sent after the wait
/// still ends inside the time kept. A longer one is not waited: the first
/// request goes out at once, since without it nothing can be taken back.
pub fn take_back_wait(
    left: Option<Duration>,
    remaining: Duration,
    slowest: Duration,
    floor: Duration,
) -> Option<Duration> {
    left.filter(|wait| may_send(remaining, *wait, slowest.max(floor)))
}

/// Whether a new series one of whose steps failed is left as it stands, for a
/// later try to go on with it, instead of being taken back.
///
/// `keyed`: the request came with a key of its own ([`NewEvent::key`]), so
/// whoever sent it sends the same creation again. `resumed`: an earlier try
/// made the series; nothing this one meets is a reason to take it back.
/// `may_pass`: the failure may be gone by then. `told`: the create itself
/// invited everyone; a first try that did ends as one without a key.
pub fn left_for_later(keyed: bool, resumed: bool, may_pass: bool, told: bool) -> bool {
    may_pass && (resumed || (keyed && !told))
}

/// The word the text of a step-wise write's outcome shows in front of its
/// reason when the invitees may have heard of the write
/// ([`crate::WriteError`]'s `invited`): an invitation may have gone out, so
/// the take-back sent its cancellation too (212, 264), or a series that may
/// stand may stand in their calendars as well (228).
pub const INVITED: &str = "invited";

/// The reason a step-wise write gives when its steps did not fit the budget
/// ([`SERIES_WITH_DELETIONS`]). With [`crate::WriteRefusal::DeletionsNotKept`]
/// the surfaces say that it took too long: the provider answered slowly or
/// asked to wait, or there are very many occurrences to write, and a later
/// retry may well fit. With [`crate::WriteLeftover::CreatedMayStand`] it is
/// for the log only: the surfaces say the series may stand, and that it must
/// not be written again.
pub const OUT_OF_TIME: &str = "time";

/// The reason a step-wise write gives when the request that invites failed:
/// turned down, never sent, or its answer lost. The deletions were kept, so
/// with [`crate::WriteRefusal::DeletionsNotKept`] the surfaces name the
/// invitees instead.
pub const INVITATION: &str = "invitation";

/// The reason a step-wise write gives when it gave up because the provider
/// kept asking it to wait (decision 276): the wait it asked for last did not
/// fit the budget, or waiting for it used up half the time to settle or more
/// ([`busy_used_up`]). With [`crate::WriteRefusal::DeletionsNotKept`] the
/// surfaces say the provider was busy and to try again later; with
/// [`crate::WriteLeftover::CreatedMayStand`] it is for the log only.
/// [`OUT_OF_TIME`] stays for a slow provider and very many deletions.
pub const PROVIDER_BUSY: &str = "busy";

/// The reason a step-wise write gives when a request of it got no answer: it
/// never left, it was cut off, or its answer got lost. No failure of the write
/// itself, so what waits in the queue goes on trying
/// ([`crate::Error::waits_for_provider`]).
pub const NO_CONNECTION: &str = "network";

/// The step a new series that stands unfinished stopped at
/// ([`crate::Error::left_unfinished`]): writing its deleted and changed
/// occurrences, or inviting to it, which comes last.
pub const OCCURRENCES_STEP: &str = "occurrences";

/// Whether waiting for a busy provider used up a decisive share of a
/// step-wise write's time to settle: half of it or more (decision 276). A run
/// that then runs out of time gives [`PROVIDER_BUSY`], not [`OUT_OF_TIME`].
pub fn busy_used_up(waited: Duration, budget: SettleBudget) -> bool {
    waited.saturating_mul(2) >= budget.settle
}

/// The reason a step-wise write gives for a step it cannot send in time
/// (decision 276): [`PROVIDER_BUSY`] right after an answer that asked to wait,
/// or once waiting for such answers took half the time to settle or more
/// ([`busy_used_up`]); [`OUT_OF_TIME`] otherwise. `busy_waited` is what the
/// run waited for those answers.
pub fn out_of_time_reason(
    after_busy: bool,
    busy_waited: Duration,
    budget: SettleBudget,
) -> &'static str {
    if after_busy || busy_used_up(busy_waited, budget) {
        PROVIDER_BUSY
    } else {
        OUT_OF_TIME
    }
}

/// The day an all-day deletion names on `device`: its own date where it is
/// the device's midnight — the spelling the views and the device's own reads
/// give —, else the day the 13:45 rule reads ([`all_day_slot_day`]), for a
/// provider's UTC midnight or another zone's. The rule alone misreads a
/// device's own midnight outside its window (Niue, Pago Pago at −11,
/// Kiritimati at +14) by a day; the device's own date never does.
pub fn all_day_deletion_day<D: TimeZone>(at: DateTime<Utc>, device: &D) -> chrono::NaiveDate {
    let local = at.with_timezone(device);
    if local.time() == chrono::NaiveTime::MIN {
        local.date_naive()
    } else {
        all_day_slot_day(at)
    }
}

/// A new series' deleted occurrences, parted by [`deletions_from_today`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeletionsFromToday {
    /// From today on: deleted again in the new series.
    pub kept: Vec<DateTime<Utc>>,
    /// Before today: they show again in the new series, as every deletion did
    /// before decision 263. A long history would outrun the budget and send
    /// cancellations for occurrences nobody can attend any more.
    pub past: Vec<DateTime<Utc>>,
}

/// Which of a new series' deleted occurrences an adapter deletes again one by
/// one (decision 263), in their order: those that fall on the device's day
/// `now` falls on, or later. A timed one falls on its date on the `device`'s
/// clock; an all-day one on the day it names there ([`all_day_deletion_day`]:
/// its own date where it is the device's midnight, else the 13:45 rule), so
/// the same day spelled as the device's midnight or as a provider's UTC
/// midnight lands on the same side on every device. An occurrence deleted
/// earlier today is kept: it is today's.
///
/// Only an adapter that deletes a new series' occurrences one by one asks, and
/// passes the device's zone: a provider that takes them with the series —
/// CalDAV, the local store — keeps every one at no cost, and the shells send
/// every one (decision 259).
pub fn deletions_from_today<D: TimeZone>(
    deleted: &[DateTime<Utc>],
    all_day: bool,
    now: DateTime<Utc>,
    device: &D,
) -> DeletionsFromToday {
    let today = now.with_timezone(device).date_naive();
    let day_of = |at: DateTime<Utc>| {
        if all_day {
            all_day_deletion_day(at, device)
        } else {
            at.with_timezone(device).date_naive()
        }
    };
    let mut parted = DeletionsFromToday::default();
    for &gone in deleted {
        if day_of(gone) < today {
            parted.past.push(gone);
        } else {
            parted.kept.push(gone);
        }
    }
    parted
}

/// A new series its steps did not bring to its end (decisions 202, 203): what stands,
/// and what is told of it.
#[derive(Debug, Clone, thiserror::Error)]
#[error("the new series did not take its deleted or changed occurrences ({why})")]
pub struct NotKept {
    /// Deleted again; otherwise it may stand: taking it back failed, its create's answer was
    /// lost, or it was left as far as it got for the same creation, sent again, to go on with.
    pub undone: bool,
    /// The step's reason.
    pub why: String,
    /// Whether the invitees may have heard of it.
    pub invited: bool,
    /// What is left of the wait the provider named that ends last…
    pub wait: Option<Duration>,
    /// …and the busy answer that named it: the account's gate holds as far as it reached.
    pub answer: Option<crate::Busy>,
}

/// Taken back, nothing stands: a refusal (203). Where the series may stand, a network error
/// naming the leftover, which no surface reads as "never landed" (210).
impl From<NotKept> for crate::Error {
    fn from(told: NotKept) -> Self {
        let tell = match told.undone {
            true => Self::deletions_not_kept,
            false => Self::created_may_stand,
        };
        tell(&told.why, told.invited, told.wait).with_wait_busy(told.answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_not_kept_is_a_refusal_or_a_leftover() {
        let busy = crate::Busy {
            detail: crate::BusyDetail::RateLimit,
            reach: crate::BusyReach::Family,
        };
        let told = |undone, wait| {
            crate::Error::from(NotKept {
                undone,
                why: "control".into(),
                invited: true,
                wait,
                answer: Some(busy),
            })
        };
        let left = Some(Duration::from_millis(4_200));

        // Deleted again: nothing stands. The answer behind the wait comes along while the
        // wait still runs, and never makes it a busy refusal.
        let undone = told(true, left);
        assert_eq!(undone.code(), "forbidden");
        assert_eq!(
            undone.message(),
            "deletions-not-kept: invited control wait=5"
        );
        let refusal = Some(crate::WriteRefusal::DeletionsNotKept);
        assert_eq!(undone.refusal(), refusal);
        assert_eq!((undone.wait_busy(), undone.busy()), (Some(busy), None));
        assert!(undone.never_landed());
        assert_eq!(told(true, None).wait_busy(), None);

        // Not deleted again: it may stand, never a refusal, which the surfaces would read as
        // never landed.
        let stands = told(false, left);
        assert_eq!(stands.code(), "network");
        assert_eq!(
            stands.message(),
            "created-may-stand: invited control wait=5"
        );
        let leftover = stands.facts().and_then(|facts| facts.leftover);
        assert_eq!(leftover, Some(crate::WriteLeftover::CreatedMayStand));
        assert_eq!(stands.refusal(), None);
        assert_eq!((stands.wait_busy(), stands.busy()), (Some(busy), None));
        assert!(!stands.never_landed());
    }

    #[test]
    fn a_series_is_left_only_where_a_later_try_goes_on_with_it() {
        // A first try: only one that is sent again, for what may pass, while
        // nobody was told.
        assert!(left_for_later(true, false, true, false));
        assert!(!left_for_later(false, false, true, false));
        assert!(!left_for_later(true, false, false, false));
        assert!(!left_for_later(true, false, true, true));
        // One an earlier try made: whatever may pass.
        for (keyed, told) in [(true, true), (true, false), (false, true)] {
            assert!(left_for_later(keyed, true, true, told));
            assert!(!left_for_later(keyed, true, false, told));
        }
    }

    #[test]
    fn a_step_out_of_time_names_a_busy_provider_where_it_was() {
        let budget = SERIES_WITH_DELETIONS;
        assert_eq!(
            out_of_time_reason(true, Duration::ZERO, budget),
            PROVIDER_BUSY
        );
        assert_eq!(
            out_of_time_reason(false, Duration::from_millis(7_500), budget),
            PROVIDER_BUSY
        );
        assert_eq!(
            out_of_time_reason(false, Duration::from_millis(7_499), budget),
            OUT_OF_TIME
        );
        assert_eq!(
            out_of_time_reason(false, Duration::ZERO, budget),
            OUT_OF_TIME
        );
    }

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn zone(hours: i32) -> chrono::FixedOffset {
        chrono::FixedOffset::east_opt(hours * 3600).unwrap()
    }

    /// Only a series, and only one with a deleted or a changed occurrence;
    /// each changed one adds a second, up to half a minute.
    #[test]
    fn a_series_with_deleted_or_changed_occurrences_settles_in_steps() {
        let row: crate::types::Event = serde_json::from_value(serde_json::json!({
            "id": "old::rid::2026-11-09T09:00:00Z",
            "calendar_id": "c",
            "title": "Moved",
            "start": "2026-11-10T09:00:00Z",
            "end": "2026-11-10T10:00:00Z",
            "all_day": false,
            "reminders": [],
            "attendees": [],
            "created_at": "2026-11-01T00:00:00Z",
            "updated_at": "2026-11-01T00:00:00Z",
        }))
        .unwrap();
        let series = |rrule: &str, deleted: usize, changed: usize| -> NewEvent {
            let mut event: NewEvent = serde_json::from_value(serde_json::json!({
                "title": "Weekly",
                "start": "2026-11-02T09:00:00Z",
                "end": "2026-11-02T10:00:00Z",
                "all_day": false,
                "recurrence": { "rrule": rrule, "exceptions": [] },
                "reminders": [],
                "attendees": [],
            }))
            .unwrap();
            let gone = vec![at("2026-11-16T09:00:00Z"); deleted];
            event.recurrence.as_mut().unwrap().exceptions = gone;
            event.changed_occurrences = vec![row.clone(); changed];
            event
        };
        let weekly = "FREQ=WEEKLY";
        assert!(!series(weekly, 0, 0).settles_in_steps());
        assert!(series(weekly, 1, 0).settles_in_steps());
        assert!(series(weekly, 0, 1).settles_in_steps());
        assert!(!series(" ", 1, 1).settles_in_steps());
        let single = NewEvent {
            recurrence: None,
            ..series(weekly, 1, 1)
        };
        assert!(!single.settles_in_steps());

        let settle = |changed| series(weekly, 3, changed).settle_budget().settle.as_secs();
        assert_eq!(
            [settle(0), settle(1), settle(30), settle(31)],
            [15, 16, 45, 45]
        );
        assert_eq!(series(weekly, 0, 31).settle_budget().undo.as_secs(), 15);

        // Finished later, it has time for all of them.
        let resumed = |changed| {
            let event = NewEvent {
                resumes: Some("made".into()),
                ..series(weekly, 3, changed)
            };
            event.settle_budget().settle.as_secs()
        };
        assert_eq!([resumed(0), resumed(1), resumed(100)], [15, 18, 315]);
    }

    #[test]
    fn a_request_is_sent_only_while_its_wait_and_the_slowest_fit() {
        let ms = Duration::from_millis;
        assert!(may_send(ms(1000), ms(400), ms(600)));
        assert!(!may_send(ms(999), ms(400), ms(600)));
        // The first step has no slowest request yet.
        assert!(may_send(ms(1), Duration::ZERO, Duration::ZERO));
        assert!(!may_send(Duration::ZERO, ms(1), Duration::ZERO));
        // A wait no clock could add up does not fit anything.
        assert!(!may_send(Duration::MAX, Duration::MAX, ms(1)));
    }

    #[test]
    fn a_take_back_sits_out_only_a_named_wait_that_fits() {
        let ms = Duration::from_millis;
        let none = Duration::ZERO;
        assert_eq!(
            take_back_wait(Some(ms(400)), ms(1000), ms(600), none),
            Some(ms(400))
        );
        // Too long for the time kept: the first request goes out at once.
        assert_eq!(take_back_wait(Some(ms(401)), ms(1000), ms(600), none), None);
        assert_eq!(
            take_back_wait(Some(Duration::MAX), ms(1000), ms(1), none),
            None
        );
        // However fast the requests were, the first one is given its floor
        // (226): the wait leaves room for it inside the time kept.
        assert_eq!(
            take_back_wait(Some(ms(400)), ms(1000), ms(1), ms(600)),
            Some(ms(400))
        );
        assert_eq!(
            take_back_wait(Some(ms(401)), ms(1000), ms(1), ms(600)),
            None
        );
        // Nothing named, or already passed: nothing to sit out.
        assert_eq!(take_back_wait(None, ms(1000), ms(1), none), None);
    }

    #[test]
    fn the_budget_is_fifteen_and_fifteen_seconds() {
        assert_eq!(SERIES_WITH_DELETIONS.settle, Duration::from_secs(15));
        assert_eq!(SERIES_WITH_DELETIONS.undo, Duration::from_secs(15));
    }

    #[test]
    fn timed_deletions_before_the_device_s_today_are_left() {
        let deleted = [
            at("2026-10-16T08:00:00Z"),
            at("2026-10-18T05:00:00Z"),
            at("2026-10-19T08:00:00Z"),
            at("2026-10-17T22:30:00Z"),
            at("2026-10-17T21:30:00Z"),
        ];
        // 10:00 on the 18th, two hours east of UTC: 22:30 UTC on the 17th is
        // 00:30 on the 18th there, today; 21:30 UTC is 23:30 yesterday.
        let parted = deletions_from_today(&deleted, false, at("2026-10-18T08:00:00Z"), &zone(2));
        assert_eq!(
            parted.kept,
            vec![deleted[1], deleted[2], deleted[3]],
            "today, later, and one that is today on the device's clock"
        );
        assert_eq!(parted.past, vec![deleted[0], deleted[4]]);
    }

    #[test]
    fn an_occurrence_deleted_earlier_today_is_kept() {
        let deleted = [at("2026-10-18T06:00:00Z")];
        let parted = deletions_from_today(&deleted, false, at("2026-10-18T20:00:00Z"), &zone(0));
        assert_eq!(parted.kept, deleted.to_vec());
    }

    #[test]
    fn an_all_day_deletion_is_read_by_the_day_it_names_east_and_west() {
        // The 17th and the 18th, each spelled as a UTC midnight and as the
        // device's own midnight.
        for hours in [-11, -8, -5, 0, 2, 9, 12, 14] {
            let device = zone(hours);
            let midnight = |d: &str| {
                chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d")
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_local_timezone(device)
                    .unwrap()
                    .with_timezone(&Utc)
            };
            let deleted = [
                at("2026-10-17T00:00:00Z"),
                midnight("2026-10-17"),
                at("2026-10-18T00:00:00Z"),
                midnight("2026-10-18"),
            ];
            // Noon of the 18th on the device.
            let now = midnight("2026-10-18") + chrono::Duration::hours(12);
            let parted = deletions_from_today(&deleted, true, now, &device);
            assert_eq!(parted.past, deleted[..2].to_vec(), "UTC{hours:+}");
            assert_eq!(parted.kept, deleted[2..].to_vec(), "UTC{hours:+}");
        }
    }
}
