//! An event made of a title, a day and a time, as a quick add takes it.

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};

use crate::event_zone_form::{device_default_zone, EventZoneCalendar, EventZoneDevice};
use crate::message::{key, Message, Slot};
use crate::wall_clock::{instant_of, WallReading};
use crate::zone_list::zone_city;
use crate::NewEvent;

const MINUTES: i64 = 60;

/// What was typed.
pub struct Typed<'a> {
    pub title: &'a str,
    /// `YYYY-MM-DD`.
    pub day: &'a str,
    /// `HH:MM`.
    pub time: &'a str,
}

/// An hour of that name, on the clock of the zone it gets in `calendar`: the one of the
/// `device`, or none where the calendar keeps none. Otherwise what is missing for it.
pub fn an_hour(
    typed: &Typed<'_>,
    calendar: Option<&EventZoneCalendar>,
    device: Option<&str>,
) -> Result<NewEvent, Message> {
    let title = typed.title.trim();
    if title.is_empty() {
        return Err(key("dialogs.event.titleRequired").into());
    }
    let on_device = EventZoneDevice {
        zone: device.map(str::to_owned),
        unusable: Vec::new(),
    };
    let zone = device_default_zone(calendar, &on_device).zone;
    let start = begins(typed, zone.as_deref().or(device))?;
    Ok(NewEvent {
        title: title.to_owned(),
        start,
        end: start + Duration::minutes(MINUTES),
        tzid: zone.clone(),
        end_tzid: zone,
        ..nothing_yet(start)
    })
}

fn begins(typed: &Typed<'_>, clock: Option<&str>) -> Result<DateTime<Utc>, Message> {
    let day = NaiveDate::parse_from_str(typed.day.trim(), "%Y-%m-%d");
    let time = NaiveTime::parse_from_str(typed.time.trim(), "%H:%M");
    let (Ok(day), Ok(time)) = (day, time) else {
        return Err(key("dialogs.event.dateInvalid").into());
    };
    let read = instant_of(day, time, clock);
    let at = match read.wall {
        Some(WallReading::Single { at } | WallReading::Fold { at, .. }) => at,
        // The clocks go forward over it.
        _ => {
            let skipped = key("dialogs.event.zone.gap")
                .with("time", time)
                .with("date", Slot::Date { date: day })
                .with("clock", zone_city(read.clock.as_deref().unwrap_or("UTC")));
            return Err(skipped.into());
        }
    };
    let at = DateTime::parse_from_rfc3339(&at).expect("the clock answers an instant");
    Ok(at.to_utc())
}

/// An event of which only its time is known.
pub(crate) fn nothing_yet(at: DateTime<Utc>) -> NewEvent {
    NewEvent {
        title: String::new(),
        description: None,
        location: None,
        start: at,
        end: at,
        all_day: false,
        recurrence: None,
        tzid: None,
        end_tzid: None,
        color_label: None,
        color_hex: None,
        reminders: Vec::new(),
        sound: None,
        attendees: Vec::new(),
        send_invitations: false,
        organizer: None,
        organized_elsewhere: false,
        uid_to_keep: None,
        keeps_invitation: false,
        invites_by_file: false,
        changed_occurrences: Vec::new(),
        key: None,
        resumes: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;
    use crate::CalendarZones;

    fn made(day: &str, time: &str, zones: CalendarZones, device: &str) -> Result<NewEvent, String> {
        let typed = Typed {
            title: " Zahnarzt ",
            day,
            time,
        };
        let calendar = EventZoneCalendar {
            time_zones: zones,
            ..EventZoneCalendar::default()
        };
        an_hour(&typed, Some(&calendar), Some(device)).map_err(|why| say("de", &why))
    }
    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    #[test]
    fn it_lasts_an_hour_on_the_clock_of_the_device() {
        let new = made("2026-06-24", "09:30", CalendarZones::Every, "Europe/Berlin").unwrap();
        assert_eq!(new.title, "Zahnarzt");
        assert_eq!(new.start, at("2026-06-24T07:30:00Z"));
        assert_eq!(new.end, at("2026-06-24T08:30:00Z"));
        assert_eq!(new.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(new.end_tzid, new.tzid);
    }

    #[test]
    fn a_calendar_that_cannot_keep_the_zone_gets_the_same_hour_without_one() {
        let tokyo = CalendarZones::Only(vec!["Asia/Tokyo".into()]);
        for zones in [CalendarZones::NoZone, tokyo] {
            let new = made("2026-06-24", "09:30", zones, "Europe/Berlin").unwrap();
            assert_eq!(new.start, at("2026-06-24T07:30:00Z"));
            assert_eq!((new.tzid, new.end_tzid), (None, None));
        }
        let new = made("2026-06-24", "09:30", CalendarZones::Every, "UTC").unwrap();
        assert_eq!((new.start, new.tzid), (at("2026-06-24T09:30:00Z"), None));
    }

    #[test]
    fn a_time_the_clocks_skip_or_nobody_can_read_makes_none() {
        for zones in [CalendarZones::Every, CalendarZones::NoZone] {
            let skipped = made("2026-03-29", "02:30", zones, "Europe/Berlin").unwrap_err();
            assert!(
                skipped.starts_with("02:30 gibt es am 29. März 2026 in Berlin nicht"),
                "{skipped}"
            );
        }
        for (day, time) in [("", "09:30"), ("2026-02-30", "09:30"), ("2026-06-24", "9")] {
            let why = made(day, time, CalendarZones::Every, "Europe/Berlin").unwrap_err();
            assert_eq!(why, "Das angegebene Datum ist ungültig.", "{day} {time}");
        }
        let nameless = Typed {
            title: "  ",
            day: "2026-06-24",
            time: "09:30",
        };
        let why = an_hour(&nameless, None, None).unwrap_err();
        assert_eq!(say("de", &why), "Bitte gib einen Titel ein.");
    }
}
