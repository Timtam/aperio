//! An appointment put on another day of this device (DESIGN-event-time-zone.md, 3.2: E13,
//! K1).

use chrono::{DateTime, NaiveDate, Utc};

use crate::series_times::{moved_on, EventTimes};
use crate::wall_clock::clock_of;
use crate::Zone;

/// `times` put on `target`, a day of `device`.
///
/// - A timed one keeps its time of day on its own clock, `tzid`'s, or this device's where
///   that names none, UTC or a zone nobody knows (E10). Its end keeps the time that passes
///   between the two (102a).
/// - It lands on `target` as this device shows it, also in a week in which the two clocks
///   change on different days: a day more or fewer is taken where only that does (K1).
/// - An all-day one moves by the days of this device (48a).
pub(crate) fn dropped_on_day(
    times: EventTimes,
    all_day: bool,
    tzid: Option<&str>,
    target: NaiveDate,
    device: Zone,
) -> EventTimes {
    let shown_on = |at: DateTime<Utc>| device.wall(at).date();
    let days = (target - shown_on(times.start)).num_days();
    let shifted = |zone: Zone, at: DateTime<Utc>, days: i64| match days {
        0 => at,
        _ => moved_on(zone, at, days, zone.wall(at).time()),
    };
    if all_day {
        return EventTimes {
            start: shifted(device, times.start, days),
            end: shifted(device, times.end, days),
        };
    }
    let zone = match clock_of(tzid) {
        (zone, Some(_)) => zone,
        (_, None) => device,
    };
    let start = shifted(zone, times.start, days);
    let off = (shown_on(start) - target).num_days();
    let nearer = shifted(zone, times.start, days - off.signum());
    times.from(if shown_on(nearer) == target {
        nearer
    } else {
        start
    })
}

#[cfg(test)]
#[path = "day_drag_tests.rs"]
mod tests;
