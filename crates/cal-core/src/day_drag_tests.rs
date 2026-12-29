use super::*;
use crate::series_fixture::at;

fn zone(name: &str) -> Zone {
    Zone::named(name).unwrap()
}

/// From `start` to `end`, dropped on `target` on a device in `device`.
fn dropped([start, end]: [&str; 2], tzid: Option<&str>, target: &str, device: &str) -> EventTimes {
    let times = EventTimes {
        start: at(start),
        end: at(end),
    };
    dropped_on_day(times, false, tzid, target.parse().unwrap(), zone(device))
}

fn times([start, end]: [&str; 2]) -> EventTimes {
    EventTimes {
        start: at(start),
        end: at(end),
    }
}

const NY: Option<&str> = Some("America/New_York");
const BERLIN: &str = "Europe/Berlin";

/// New York changes to summer time on 8 March 2026, Berlin three weeks later.
#[test]
fn it_keeps_its_time_of_day_on_its_own_clock() {
    let noon = ["2026-03-07 17:00", "2026-03-07 18:00"];
    let next = times(["2026-03-08 16:00", "2026-03-08 17:00"]);
    assert_eq!(dropped(noon, NY, "2026-03-08", BERLIN), next);
    assert_eq!(dropped(noon, NY, "2026-03-08", "Asia/Dubai"), next);
    // 02:30 is skipped there: 03:30.
    let night = ["2026-03-07 07:30", "2026-03-07 08:00"];
    let next = times(["2026-03-08 07:30", "2026-03-08 08:00"]);
    assert_eq!(dropped(night, NY, "2026-03-08", BERLIN), next);
    // 01:30 comes twice on 1 November: the first.
    let night = ["2026-10-31 05:30", "2026-10-31 06:00"];
    let next = times(["2026-11-01 05:30", "2026-11-01 06:00"]);
    assert_eq!(dropped(night, NY, "2026-11-01", BERLIN), next);
}

/// Nine hours stay nine hours, wherever it ends (102a).
#[test]
fn it_stays_as_long_as_it_was() {
    let flight = ["2026-03-07 09:00", "2026-03-07 18:00"];
    let moved = dropped(flight, Some(BERLIN), "2026-03-08", BERLIN);
    assert_eq!(moved, times(["2026-03-08 09:00", "2026-03-08 18:00"]));
}

#[test]
fn without_a_zone_it_keeps_the_time_this_device_shows() {
    let october = ["2026-10-24 08:00", "2026-10-24 09:00"];
    let next = times(["2026-10-25 09:00", "2026-10-25 10:00"]);
    for tzid in [None, Some("UTC"), Some("Etc/UTC"), Some("Mars/Olympus")] {
        assert_eq!(
            dropped(october, tzid, "2026-10-25", BERLIN),
            next,
            "{tzid:?}"
        );
    }
}

#[test]
fn on_its_own_day_it_stays_where_it_is() {
    let seconds = EventTimes {
        start: "2026-03-07T15:00:30.250Z".parse().unwrap(),
        end: at("2026-03-07 16:00"),
    };
    let day = |day: &str| dropped_on_day(seconds, false, NY, day.parse().unwrap(), zone(BERLIN));
    assert_eq!(day("2026-03-07"), seconds);
    let next: DateTime<Utc> = "2026-03-08T14:00:30.250Z".parse().unwrap();
    assert_eq!(day("2026-03-08").start, next);
}

/// Tokyo never changes its clock. Near midnight in Berlin a day of Tokyo's is another day
/// there once Berlin has changed (K1).
#[test]
fn it_lands_on_the_day_it_was_dropped_on() {
    let tokyo = Some("Asia/Tokyo");
    // 23:30 on 28 March, before the hour is skipped: two days on would show 00:30.
    let late = ["2026-03-28 22:30", "2026-03-28 23:00"];
    let moved = dropped(late, tokyo, "2026-03-30", BERLIN);
    assert_eq!(moved, times(["2026-03-29 22:30", "2026-03-29 23:00"]));
    // 00:30 on 24 October, before it comes twice: two days on would show 23:30.
    let early = ["2026-10-23 22:30", "2026-10-23 23:00"];
    let moved = dropped(early, tokyo, "2026-10-26", BERLIN);
    assert_eq!(moved, times(["2026-10-26 22:30", "2026-10-26 23:00"]));
}

#[test]
fn an_all_day_one_moves_by_the_days_of_this_device() {
    let days = times(["2026-10-23 22:00", "2026-10-25 23:00"]);
    let target = "2026-10-26".parse().unwrap();
    let moved = dropped_on_day(days, true, NY, target, zone(BERLIN));
    assert_eq!(moved, times(["2026-10-25 23:00", "2026-10-27 23:00"]));
}
