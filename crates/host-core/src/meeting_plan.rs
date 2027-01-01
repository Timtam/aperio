//! What the service of a meeting is told of its event: how the meeting is to be
//! ([`wanted`]), and what the service has to hear so that it has it like that ([`told`]).
//!
//! No service lets a meeting begin in the past. So of a series it hears only what is to
//! come: from its next date on, as many dates as are left, and of the dates that are
//! different those that did not begin yet. And told anew when it takes place, a service
//! starts the series over, without the different dates; these are told again then.

use cal_core::booked_meeting::{BookedMeeting, MeetingField, MeetingRepeat};
use cal_core::booked_meeting::{OccurrenceApart, OccurrenceHeld};
use cal_core::change::Item;
use cal_core::{same_slot, split_override_id, Event, Series, Zone};
use chrono::{DateTime, Duration, Utc};
use vc_core::{MeetingChange, MeetingWindow, Repeats};

use crate::cache::SeriesRows;
use crate::reminders::{date_of, device_clock, occurrences};

/// When a series that begins at `start` takes place by its rule, from `from` to `to`.
fn slots(
    start: DateTime<Utc>,
    repeat: &MeetingRepeat,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<DateTime<Utc>> {
    let series = Series {
        start,
        rrule: &repeat.rrule,
        exceptions: &[],
        all_day: false,
        tzid: Some(&repeat.timezone),
    };
    let is_inside = |at: &DateTime<Utc>| (from..=to).contains(at);
    let found = occurrences(&series, Zone::UTC, from, to);
    found.into_iter().filter(is_inside).collect()
}

/// The first date of a series after `at`; `None` where it is over.
fn next_slot(
    start: DateTime<Utc>,
    repeat: &MeetingRepeat,
    at: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let from = start.max(at + Duration::milliseconds(1));
    // Most series have one soon. One that repeats every few years has it far off.
    [40, 400, 30 * 366].into_iter().find_map(|days| {
        let near = slots(start, repeat, from, from + Duration::days(days));
        near.first().copied()
    })
}

/// `repeat` as it goes on after `at`: one that ends after a number of dates has fewer left.
fn from_here(start: DateTime<Utc>, repeat: &MeetingRepeat, at: DateTime<Utc>) -> MeetingRepeat {
    let left = |part: &str| {
        let count: usize = part.strip_prefix("COUNT=")?.parse().ok()?;
        let gone = slots(start, repeat, start, at).len();
        Some(format!("COUNT={}", count.saturating_sub(gone)))
    };
    let parts = repeat.rrule.split(';');
    let parts: Vec<_> = parts
        .map(|part| left(part).unwrap_or_else(|| part.to_owned()))
        .collect();
    MeetingRepeat {
        rrule: parts.join(";"),
        timezone: repeat.timezone.clone(),
    }
}

/// When the meeting of a series next takes place, and how it goes on from there.
fn window_from(
    (start, end): (DateTime<Utc>, DateTime<Utc>),
    repeat: &MeetingRepeat,
    at: DateTime<Utc>,
) -> Option<MeetingWindow> {
    let next = next_slot(start, repeat, at)?;
    Some(MeetingWindow {
        start_time: next,
        end_time: next + (end - start),
        repeat: Repeats::By(from_here(start, repeat, at)),
    })
}

/// When a new meeting for `event` is to take place, made at `at`. The meeting of a series
/// that is over is a single one, as it has nothing to come.
pub(crate) fn window_of_new(event: &Event, at: DateTime<Utc>) -> MeetingWindow {
    let times = (event.start, event.end);
    let repeat = repeat_of(event);
    let to_come = repeat.and_then(|repeat| window_from(times, &repeat, at));
    to_come.unwrap_or(MeetingWindow {
        start_time: event.start,
        end_time: event.end,
        repeat: Repeats::Once,
    })
}

fn repeat_of(event: &Event) -> Option<MeetingRepeat> {
    MeetingRepeat::of(event, Some(device_clock().name()))
}

/// Whether the series `event` has a date at `slot` by its rule.
pub(crate) fn has_date(event: &Event, slot: DateTime<Utc>) -> bool {
    let half_a_day = Duration::hours(12);
    let around = (slot - half_a_day, slot + half_a_day);
    let dates = |repeat| slots(event.start, &repeat, around.0, around.1);
    let is_it = |at: &DateTime<Utc>| same_slot(*at, slot, event.all_day);
    repeat_of(event).is_some_and(|repeat| dates(repeat).iter().any(is_it))
}

/// The meeting `id` of `event`, every date of a series as its rule has it.
pub(crate) fn by_its_rule(id: &str, event: &Event) -> BookedMeeting {
    BookedMeeting {
        id: id.to_owned(),
        title: event.title.clone(),
        start: Some(event.start),
        end: Some(event.end),
        repeat: repeat_of(event),
        apart: Vec::new(),
    }
}

/// The meeting `id` as `event` is to have it. `rows`: the dates of the series that are
/// different, and how far they are known; `elsewhere`: those that have a meeting of their own.
/// What `had` says of others stays: a calendar that was not read whole since it was written to
/// does not show them.
pub(crate) fn wanted(
    id: &str,
    event: &Event,
    rows: &SeriesRows,
    elsewhere: &[DateTime<Utc>],
    had: &[OccurrenceApart],
) -> BookedMeeting {
    let mut meeting = by_its_rule(id, event);
    let Some((repeat, recurrence)) = meeting.repeat.as_ref().zip(event.recurrence.as_ref()) else {
        return meeting;
    };
    let skipped = |slot: DateTime<Utc>| OccurrenceApart { slot, held: None };
    let of_row = |row: &Event| {
        let (_, slot) = split_override_id(&row.id).ok()??;
        let held = (!row.cancelled).then(|| OccurrenceHeld {
            title: row.title.clone(),
            start: row.start,
            end: row.end,
        });
        Some(OccurrenceApart { slot, held })
    };
    let is_unseen = |apart: &OccurrenceApart| {
        let shown = apart.held.as_ref().map_or(apart.slot, |held| held.start);
        !(rows.reach.holds(apart.slot) && rows.reach.holds(shown))
    };
    // Of a series whose dates are rows all of them, one that is not among them counts as deleted.
    // It may also have been moved to where nothing was read.
    let may_stand = |slot: DateTime<Utc>| {
        let mut unseen = had.iter().filter(|apart| is_unseen(apart));
        event.dates_are_rows() && unseen.any(|apart| same_slot(apart.slot, slot, event.all_day))
    };
    // A changed date is both where the series leaves its slot out and has a row for it.
    let of_rows = rows.rows.iter().filter_map(of_row);
    let of_rows = of_rows.filter(|named| named.held.is_some() || !may_stand(named.slot));
    let named: Vec<_> = elsewhere
        .iter()
        .copied()
        .map(skipped)
        .chain(of_rows)
        .chain(recurrence.exceptions.iter().copied().map(skipped))
        .collect();
    let all = || named.iter().chain(had).map(|apart| apart.slot);
    let Some((first, last)) = all().min().zip(all().max()) else {
        return meeting;
    };
    let half_a_day = Duration::hours(12);
    let by_rule = slots(event.start, repeat, first - half_a_day, last + half_a_day);
    let on_rule = |slot: DateTime<Utc>, by_day: bool| {
        let after = by_rule.partition_point(|at| *at < slot);
        let near = [after.checked_sub(1), Some(after)];
        near.into_iter()
            .flatten()
            .filter_map(|at| by_rule.get(at).copied())
            .find(|at| same_slot(*at, slot, by_day))
    };
    let mut apart: Vec<OccurrenceApart> = Vec::new();
    let mut add = |slot: DateTime<Utc>, held: Option<OccurrenceHeld>| {
        if !apart.iter().any(|there| there.slot == slot) {
            apart.push(OccurrenceApart { slot, held });
        }
    };
    for named in named {
        if let Some(slot) = on_rule(named.slot, event.all_day) {
            add(slot, named.held);
        }
    }
    for unseen in had.iter().filter(|apart| is_unseen(apart)) {
        if let Some(slot) = on_rule(unseen.slot, false) {
            add(slot, unseen.held.clone());
        }
    }
    let as_its_rule_says = |apart: &OccurrenceApart| {
        let by_rule = date_of(event, apart.slot);
        let held = apart.held.as_ref();
        held.is_some_and(|held| {
            (&held.title, held.start, held.end) == (&by_rule.title, by_rule.start, by_rule.end)
        })
    };
    apart.retain(|apart| !as_its_rule_says(apart));
    apart.sort_by_key(|apart| apart.slot);
    meeting.apart = apart;
    meeting
}

/// `meeting` while its event still has dates to come, and goes on as another series behind
/// them ([`crate::meeting_successors`]). The service holds one series for both: it keeps the
/// rule it `had`, and behind the last date of this one also what was different there.
pub(crate) fn until_it_passes(meeting: BookedMeeting, had: &BookedMeeting) -> BookedMeeting {
    let Some((start, repeat)) = meeting.start.zip(had.repeat.clone()) else {
        return BookedMeeting {
            repeat: None,
            apart: Vec::new(),
            ..meeting
        };
    };
    let half_a_day = Duration::hours(12);
    let is_behind = |slot: DateTime<Utc>| match &meeting.repeat {
        Some(own) => next_slot(start, own, slot - half_a_day).is_none(),
        None => slot > start,
    };
    // The whole series may take place at another time by now.
    let by_rule = |slot: DateTime<Utc>| {
        let near = slots(start, &repeat, slot - half_a_day, slot + half_a_day);
        near.into_iter().min_by_key(|at| (*at - slot).abs())
    };
    let behind = had.apart.iter().filter(|apart| is_behind(apart.slot));
    let behind = behind.filter_map(|apart| {
        let (slot, held) = (by_rule(apart.slot)?, apart.held.clone());
        Some(OccurrenceApart { slot, held })
    });
    let mut apart: Vec<_> = meeting.apart.iter().cloned().chain(behind).collect();
    apart.sort_by_key(|apart| apart.slot);
    BookedMeeting {
        repeat: Some(repeat),
        apart,
        ..meeting
    }
}

/// The date `slot` of a series, held as the series is.
fn by_rule_at(series: &BookedMeeting, slot: DateTime<Utc>) -> Option<OccurrenceHeld> {
    let (start, end) = series.start.zip(series.end)?;
    Some(OccurrenceHeld {
        title: series.title.clone(),
        start: slot,
        end: slot + (end - start),
    })
}

/// Whether anything of `meeting` is still to begin after `at`.
pub(crate) fn is_to_come(meeting: &BookedMeeting, at: DateTime<Utc>) -> bool {
    let Some(start) = meeting.start else {
        return true;
    };
    let Some(repeat) = &meeting.repeat else {
        return start > at;
    };
    let mut held = meeting.apart.iter().filter_map(|apart| apart.held.as_ref());
    held.any(|held| held.start > at) || next_slot(start, repeat, at).is_some()
}

/// Whether anything of `event` is still to end after `at`, by its own rule.
pub(crate) fn has_more(event: &Event, at: DateTime<Utc>) -> bool {
    is_to_come(&by_its_rule("", event), at - (event.end - event.start))
}

/// What the service that has the meeting like `had` is to be told at `at`, so that it has
/// it like `now`; `tells`: whether it tells the guests. `None` where it has all that is
/// still to come. A meeting that has begun stays as it is: the guests are on their way or
/// there.
///
/// Where nobody wrote down when `had` ends, nobody knows what the service has, and it is
/// told all of it.
pub(crate) fn told(
    had: &BookedMeeting,
    now: &BookedMeeting,
    tells: bool,
    at: DateTime<Utc>,
) -> Option<MeetingChange> {
    let is_unknown = had.end.is_none();
    let is_new = |field| is_unknown || !BookedMeeting::same(field, had, now);
    let is_named = is_new(MeetingField::Title);
    let is_moved = [MeetingField::Start, MeetingField::End, MeetingField::Repeat]
        .into_iter()
        .any(is_new);
    let times = now.start.zip(now.end);
    let change = |is_named: bool, window: Option<MeetingWindow>, occurrences: Vec<_>| {
        let is_any = is_named || window.is_some() || !occurrences.is_empty();
        is_any.then(|| MeetingChange {
            id: now.id.clone(),
            title: is_named.then(|| now.title.clone()),
            window,
            occurrences,
            notify_attendees: tells,
        })
    };
    let Some((times, repeat)) = times.zip(now.repeat.as_ref()) else {
        if now.start.is_some_and(|start| start <= at) {
            return None;
        }
        let window = times
            .filter(|_| is_moved)
            .map(|(start_time, end_time)| MeetingWindow {
                start_time,
                end_time,
                repeat: match had.repeat {
                    Some(_) => Repeats::NoLonger,
                    None => Repeats::Once,
                },
            });
        return change(is_named, window, Vec::new());
    };
    let in_now = |slot| now.apart.iter().find(|apart| apart.slot == slot);
    let in_had = |slot| had.apart.iter().find(|apart| apart.slot == slot);
    let begins = |held: &OccurrenceHeld| held.start > at;
    let is_ahead = |apart: &OccurrenceApart| apart.held.as_ref().is_some_and(begins);
    // Only a series that is told anew brings back a date that was taken out of it, or that
    // took place already where it was before.
    let comes_back = |was: &OccurrenceApart| {
        was.slot > at && !is_ahead(was) && in_now(was.slot).is_none_or(is_ahead)
    };
    let is_moved = is_moved || had.apart.iter().any(comes_back);
    let window = window_from(times, repeat, at);
    let is_named = is_named && window.is_some();
    let window = window.filter(|_| is_moved);
    let is_anew = is_named || window.is_some();

    let skipped = |slot| OccurrenceApart { slot, held: None };
    let different = now.apart.iter().filter_map(|apart| {
        let was = in_had(apart.slot);
        if !is_anew && !is_unknown && was == Some(apart) {
            return None;
        }
        if is_ahead(apart) {
            return Some(apart.clone());
        }
        // It does not take place any more, or began already where it is now. Is it still
        // to come at the service?
        let by_rule = apart.slot > at;
        let stands = match was.map(|was| was.held.as_ref()) {
            Some(held) => held.is_some_and(begins) || (window.is_some() && by_rule),
            None => by_rule,
        };
        stands.then(|| skipped(apart.slot))
    });
    let again = had.apart.iter().filter_map(|was| {
        let held = was.held.as_ref()?;
        if window.is_some() || in_now(was.slot).is_some() {
            return None;
        }
        if was.slot > at {
            let held = by_rule_at(now, was.slot);
            return Some(OccurrenceApart {
                slot: was.slot,
                held,
            });
        }
        begins(held).then(|| skipped(was.slot))
    });
    let mut occurrences: Vec<_> = different.chain(again).collect();
    occurrences.sort_by_key(|apart| apart.slot);
    change(is_named, window, occurrences)
}

#[cfg(test)]
#[path = "meeting_plan_tests.rs"]
mod tests;
