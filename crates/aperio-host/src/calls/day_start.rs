//! The start of a day on this device: whether it is still to come, what it does, its review
//! and what you decide there. Each device begins the days for itself.

use std::time::Duration;

use cal_core::day_start::{rings_at, DayStartDue, DayStartNotice, DayStartReview, DaysBegun};
use cal_core::message::Message;
use cal_core::outcome::Outcome;
use cal_core::{device_zone, WallPolicy, Zone};
use chrono::{DateTime, NaiveDate, Utc};
use host_core::day_start::{
    AccountsRead, CarryBack, DayBegun, DayStarts, ReviewDecided, ReviewDecision,
};
use host_core::user_prefs::settings;
use serde::Serialize;

use super::visibility::kept;
use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

/// Not among the keys that go to the other devices (`sync_engine::whitelist`).
const KEY: &str = "device.dayStart";

/// How long a day waits for the accounts. Without a network it begins with what is known.
const WAITS_FOR: Duration = Duration::from_secs(60);

host_calls! { DayStartCalls, host;
    /// Whether the day is still to begin here. Asked again and again, it costs little.
    Short day_start_due(device: Option<String>) -> bool =
        host.is_day_due(&device_zone(device.as_deref()));
    /// Begin it, once the accounts were read: plan what is due today for today, and carry what
    /// was left over where its list has it so. `rings_ahead`: the system rings for the days to
    /// come ([`day_start_rings`]), so nobody is told twice.
    Send begin_day(device: Option<String>, rings_ahead: bool) -> DayBegun =
        host.begin_day(&device_zone(device.as_deref()), rings_ahead).await;
    /// What there is to decide today, and what you are reminded of.
    Read day_start_review(device: Option<String>) -> DayStartReview =
        host.day_starts(today(&device_zone(device.as_deref())))?.review().await;
    /// Decide it.
    Send decide_in_review(decision: ReviewDecision, device: Option<String>) -> ReviewDecided =
        Ok::<_, HostError>(
            host.day_starts(today(&device_zone(device.as_deref())))?.decide(decision).await,
        );
    /// Take back what the start of the day carried.
    Send take_back_carry(back: CarryBack, device: Option<String>) -> Outcome =
        Ok::<_, HostError>(
            host.day_starts(today(&device_zone(device.as_deref())))?.take_back(back).await,
        );
    /// The review comes later, also the one that is open. The answer says when.
    Short put_off_review() -> Message = host.put_off_review();
    /// The review was gone through: one that was put off does not come again.
    Short end_review() -> () = host.end_review();
    /// When the system is to ring for the start of today and of the next `days` days, and for
    /// a review that was put off, as the tasks are now.
    Read day_start_rings(days: u32, device: Option<String>) -> Vec<DayStartRing> =
        host.day_start_rings(days, &device_zone(device.as_deref())).await;
}

/// A day that starts while the app may be closed.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayStartRing {
    pub at: DateTime<Utc>,
    #[serde(flatten)]
    pub notice: DayStartNotice,
}

/// The start of a day that was tried and is still to come: an account took too long, or a
/// list could not be read, and of the others nothing came up.
pub(crate) struct InVain {
    tried: Tried,
    /// When the accounts had been read last.
    read_at: Option<String>,
    /// The day was tried with accounts that were read. After one more time it is over.
    were_read: bool,
}

#[derive(PartialEq)]
struct Tried {
    day: NaiveDate,
    due: DayStartDue,
    /// Since when the app is in front.
    since: DateTime<Utc>,
}

fn today(device: &Zone) -> NaiveDate {
    device.wall(Utc::now()).date()
}

impl Host {
    fn days_begun(&self) -> HostResult<DaysBegun> {
        kept(&self.db.shared(), KEY)
    }

    fn trigger(&self) -> String {
        settings(&self.db.shared()).day_start_trigger
    }

    /// The day it is, and what of its start is still to come.
    fn day_due(&self, device: &Zone) -> HostResult<(NaiveDate, DayStartDue)> {
        let now = Utc::now();
        let wall = device.wall(now);
        let opened = device.wall(self.front.since()).date();
        let due = self.days_begun()?.due(&self.trigger(), now, wall, opened);
        Ok((wall.date(), due))
    }

    /// Tried in vain it is due once the accounts were read again, or the app comes back to
    /// the front: whoever asks each minute would have every account read each minute.
    fn is_day_due(&self, device: &Zone) -> HostResult<bool> {
        let (today, due) = self.day_due(device)?;
        let now = self.in_vain(today, due, false);
        let is_as_it_was = |last: &InVain| last.tried == now.tried && last.read_at == now.read_at;
        let last = self.day_begins.try_lock();
        let is_as_it_was = last.is_ok_and(|last| last.as_ref().is_some_and(is_as_it_was));
        Ok(due.is_any() && !is_as_it_was)
    }

    fn in_vain(&self, day: NaiveDate, due: DayStartDue, were_read: bool) -> InVain {
        InVain {
            tried: Tried {
                day,
                due,
                since: self.front.since(),
            },
            read_at: self.cache_refresher.status().last_refreshed_at,
            were_read,
        }
    }

    fn day_starts(&self, today: NaiveDate) -> HostResult<DayStarts<'_>> {
        Ok(DayStarts {
            tasks: self.task_actions(),
            shown: self.visibility()?,
            today,
        })
    }

    async fn begin_day(&self, device: &Zone, rings_ahead: bool) -> HostResult<DayBegun> {
        // Whoever asks meanwhile has nothing to say: this one says it.
        let Ok(mut in_vain) = self.day_begins.try_lock() else {
            return Ok(DayBegun::default());
        };
        // Tried before, it goes by what somebody else had read since.
        let (today, due) = self.day_due(device)?;
        let now = self.in_vain(today, due, false).tried;
        let reads = in_vain.as_ref().is_none_or(|last| last.tried != now);
        let is_settled = self.cache_refresher.settled(reads, WAITS_FOR).await;
        // It may be another day since. And without anybody there who hears of it, it comes
        // when they are back.
        let (today, due) = self.day_due(device)?;
        if !due.is_any() || !self.front.is() {
            return Ok(DayBegun::default());
        }
        let last = in_vain.as_ref();
        let were_read = last.is_some_and(|last| last.were_read && last.tried.day == today);
        let read = match (is_settled, were_read) {
            (false, _) => AccountsRead::InPart,
            (true, false) => AccountsRead::Once,
            (true, true) => AccountsRead::Again,
        };
        let were_read = were_read || is_settled;
        // Also where it breaks off.
        *in_vain = Some(self.in_vain(today, due, were_read));
        let (mut begun, over) = self.day_starts(today)?.begin(due, read).await?;
        tracing::info!(?due, ?over, ?read, opens = begun.opens, "the day began");
        let mut days = self.days_begun()?;
        if rings_ahead && days.has_rung(&self.trigger()) {
            begun.notice = None;
        }
        // "Later" came while it was being written, from a review that was still open.
        if days.is_put_off(Utc::now()) {
            begun.opens = false;
            begun.notice = None;
        }
        days.over(over, today, Utc::now());
        self.keep(KEY, &days)?;
        let (_, still_due) = self.day_due(device)?;
        let is_open = still_due.is_any();
        *in_vain = is_open.then(|| self.in_vain(today, still_due, were_read));
        Ok(begun)
    }

    fn put_off_review(&self) -> HostResult<Message> {
        let mut days = self.days_begun()?;
        let said = days.put_off(Utc::now());
        self.keep(KEY, &days)?;
        // It rings then, and for no day that starts before.
        self.notice.changed();
        Ok(said)
    }

    fn end_review(&self) -> HostResult<()> {
        let mut days = self.days_begun()?;
        if days.put_off.take().is_some() {
            self.keep(KEY, &days)?;
            self.notice.changed();
        }
        Ok(())
    }

    async fn day_start_rings(&self, days: u32, device: &Zone) -> HostResult<Vec<DayStartRing>> {
        let now = Utc::now();
        let today = device.wall(now).date();
        let begun = self.days_begun()?;
        let trigger = self.trigger();
        // Put off beyond midnight it waits for the day to start.
        let put_off = begun.put_off.filter(|until| *until > now);
        let put_off = put_off.and_then(|until| {
            let wall = device.wall(until);
            let due = begun.due(&trigger, until, wall, wall.date());
            let day = (wall.date(), due.carry);
            due.review.then_some((day, until))
        });
        let mut starts: Vec<_> = put_off.into_iter().collect();
        if let Some(time) = rings_at(&trigger) {
            let to_come = today
                .iter_days()
                .take(days as usize + 1)
                .filter(|day| begun.reviewed != Some(*day));
            starts.extend(to_come.filter_map(|day| {
                let at = device.to_utc(day.and_time(time), WallPolicy::Rfc5545)?;
                (at > now && !begun.is_put_off(at)).then_some(((day, true), at))
            }));
        }
        if starts.is_empty() {
            return Ok(Vec::new());
        }
        let days: Vec<_> = starts.iter().map(|(day, _)| *day).collect();
        let counts = self.day_starts(today)?.comes_up(&days).await?;
        let rings = starts.into_iter().map(|(_, at)| at).zip(counts);
        let rings = rings.filter(|(_, count)| *count > 0);
        let ring = |(at, count)| DayStartRing {
            at,
            notice: DayStartNotice::of(count),
        };
        Ok(rings.map(ring).collect())
    }
}
