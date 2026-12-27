//! Whole days after a journey.
//!
//! The store and the changes that wait hold a whole day as an instant, the midnight of
//! the device it was read on. After a journey the device reads the same day at another
//! instant. Taken as it stands, what was kept before would name another day, or a time
//! that somebody has changed since. So it is noted whose midnights these are, and where
//! that is another zone than now, all of them are spelled anew before anything is sent.

use std::collections::HashSet;

use cal_core::event_change::EventChange;
use cal_core::{Event, WallPolicy, Zone};
use chrono::{DateTime, Duration, Local, NaiveTime, Offset, TimeZone, Utc};
use ical_mapping::zone_definitions::device_zone;
use rusqlite::{params, Connection, OptionalExtension};

use super::{journal, replaced, split};
use crate::cache::{event_row, respell_events, series_of};
use crate::db::DbResult;
use crate::reminders::device_clock;

/// The zone whose midnights this device reads days at. `None` where the system names none,
/// or this process still runs on the clock of another one.
pub(super) fn zone_here() -> Option<&'static str> {
    let zone = device_zone()?;
    let now = Utc::now();
    let named = now.with_timezone(&Zone::named(zone)?).offset().fix();
    let clock = now.with_timezone(&Local).offset().fix();
    (named == clock).then_some(zone)
}

/// Spell the days of the store and of all changes to events as `here` does, the clock of
/// the zone `zone`, where they are another zone's. The calendars, each with its account,
/// that show something else since.
pub(super) fn settle<D: TimeZone>(
    c: &Connection,
    here: &D,
    zone: &str,
) -> DbResult<HashSet<(String, String)>> {
    let sql = "SELECT zone FROM day_zone";
    let noted: Option<String> = c.query_row(sql, [], |r| r.get(0)).optional()?;
    if noted.as_deref() == Some(zone) {
        return Ok(HashSet::new());
    }
    let days = Days {
        there: noted.and_then(|zone| Zone::named(&zone)),
        here,
    };
    let mut calendars = respell_events(c, |row, of_days| days.settled(row, of_days))?;
    for mut op in journal::of_all::<EventChange>(c)? {
        let series = match series_of(&op.item) {
            Some(series) => event_row(c, &op.account, &op.list, series, Ok)?,
            None => None,
        };
        let of_days = series.as_ref().map(|series| series.all_day);
        op.item = days.named(&op.item, of_days);
        if let Some(change) = &mut op.change {
            let base = days.base(&change.base, series.as_ref());
            if let Some(target) = &mut change.target {
                let times = |event: &Event| (event.all_day, event.start, event.end);
                let kept = times(target) == times(&change.base);
                *target = days.settled(target, of_days);
                if kept && target.all_day {
                    target.end = base.end;
                }
            }
            for row in &mut op.occurrences {
                *row = days.settled(row, Some(base.all_day));
            }
            change.base = base;
        }
        journal::put(c, &op)?;
        calendars.insert((op.account, op.list));
    }
    // What a copy takes the place of is compared with what its provider says then.
    replaced::respell(c, |kept| {
        let series = match series_of(&kept.item) {
            Some(series) => event_row(c, &kept.account, &kept.calendar, series, Ok)?,
            None => None,
        };
        kept.item = days.named(&kept.item, series.as_ref().map(|series| series.all_day));
        if let Some(seen) = &mut kept.seen {
            *seen = days.base(seen, series.as_ref());
            for row in kept.apart.iter_mut().chain(&mut kept.yours) {
                *row = days.settled(row, Some(seen.all_day));
            }
        }
        Ok(())
    })?;
    // So is a series that is to be split.
    split::respell(c, |kept| {
        let of_days = Some(kept.seen.all_day);
        if kept.seen.all_day {
            kept.slot = days.day_here(kept.slot);
        }
        kept.seen = days.settled(&kept.seen, None);
        for row in kept.apart.iter_mut().chain(&mut kept.yours) {
            *row = days.settled(row, of_days);
        }
        if let Some(part) = &mut kept.new_part {
            let of_days = Some(part.event.all_day);
            part.event = days.settled(&part.event, None);
            for row in &mut part.apart {
                *row = days.settled(row, of_days);
            }
        }
    })?;
    c.execute(
        "INSERT INTO day_zone (one, zone) VALUES (1, ?1)
         ON CONFLICT (one) DO UPDATE SET zone = excluded.zone",
        params![zone],
    )?;
    Ok(calendars)
}

/// The midnight of this device that the day `at` names begins with.
pub(super) fn day_of_this_device(at: DateTime<Utc>) -> DateTime<Utc> {
    let here = &device_clock();
    Days { there: None, here }.day_here(at)
}

/// The whole days of another device, as this one spells them.
struct Days<'a, D> {
    /// `None` where nobody noted it, or this build does not know it.
    there: Option<Zone>,
    here: &'a D,
}

/// The day that begins at `at` on `clock`.
fn begins<D: TimeZone>(at: DateTime<Utc>, clock: &D) -> Option<chrono::NaiveDate> {
    let at = at.with_timezone(clock);
    (at.time() == NaiveTime::MIN).then(|| at.date_naive())
}

/// How many days `lasts` is, whatever the clock does on them.
fn in_days(lasts: Duration) -> i64 {
    (lasts + Duration::hours(12)).num_days()
}

impl<D: TimeZone> Days<'_, D> {
    /// The day `at` names. One that was read here already stays as it is, and one that is
    /// nobody's midnight is the day it is in whatever zone wrote it.
    fn day_here(&self, at: DateTime<Utc>) -> DateTime<Utc> {
        let there = self.there.and_then(|there| begins(at, &there));
        if there.is_none() && begins(at, self.here).is_some() {
            return at;
        }
        let day = there.unwrap_or_else(|| cal_core::all_day_slot_day(at));
        let midnight = day.and_time(NaiveTime::MIN);
        let here = WallPolicy::EarlierElseHourLater.resolve(self.here, midnight);
        here.unwrap_or(at)
    }

    /// The id with the slot of an occurrence as here. `of_days` says whether its series is
    /// one of whole days. An occurrence may be a whole day in one that is not, and the
    /// other way round; where nobody knows the series, a midnight there is taken for a day.
    fn named(&self, id: &str, of_days: Option<bool>) -> String {
        let Ok(Some((series, slot))) = cal_core::split_override_id(id) else {
            return id.to_owned();
        };
        let was_day = || {
            self.there
                .is_some_and(|there| begins(slot, &there).is_some())
        };
        let here = self.day_here(slot);
        match here != slot && of_days.unwrap_or_else(was_day) {
            true => cal_core::override_id(series, here),
            false => id.to_owned(),
        }
    }

    /// `event` with its days as here.
    fn settled(&self, event: &Event, of_days: Option<bool>) -> Event {
        let mut event = event.clone();
        event.id = self.named(&event.id, of_days);
        if event.all_day {
            event.start = self.day_here(event.start);
            event.end = self.day_here(event.end);
            for day in event.recurrence.iter_mut().flat_map(|r| &mut r.exceptions) {
                *day = self.day_here(*day);
            }
        }
        event
    }

    /// [`Self::settled`] for what a change was made over. An occurrence `series` gives
    /// lasts as long as that, whatever the clock does on its day.
    fn base(&self, base: &Event, series: Option<&Event>) -> Event {
        let mut settled = self.settled(base, series.map(|series| series.all_day));
        let slot = cal_core::split_override_id(&base.id).ok().flatten();
        let is_given = base.etag.is_none() && slot.is_some_and(|(_, slot)| slot == base.start);
        if base.all_day && is_given {
            let lasts = base.end - base.start;
            let as_series = series.map(|series| series.end - series.start);
            let as_series = as_series.filter(|now| in_days(*now) == in_days(lasts));
            settled.end = settled.start + as_series.unwrap_or(lasts);
        }
        settled
    }
}
