use super::*;
use crate::message::spoken::{say, texts};
use crate::zone_list::ZoneRegion;

const VIENNA: &str = "Europe/Vienna";
const BERLIN: &str = "Europe/Berlin";

/// A series in winter, on a computer in Berlin, in a calendar that stores every zone.
fn asked(stored: Option<&str>) -> ZonesAsked {
    ZonesAsked {
        kind: ZoneFormKind::Series,
        at: "2026-11-22T23:30:00Z".parse().unwrap(),
        today: "2026-11-22T12:00:00Z".parse().unwrap(),
        stored: stored.map(Into::into),
        device: Some(BERLIN.into()),
        calendar_zones: CalendarZones::Every,
        keeps_zone: false,
    }
}

fn single(stored: Option<&str>) -> ZonesAsked {
    ZonesAsked {
        kind: ZoneFormKind::Single,
        ..asked(stored)
    }
}

/// Every listed zone but `zone`.
fn all_but(zone: &str) -> CalendarZones {
    let zones = listed_zone_labels().into_iter().map(|it| it.zone);
    CalendarZones::Only(zones.filter(|it| it != zone).collect())
}

struct Said {
    rows: Vec<Row>,
    count: String,
}

#[derive(Debug, PartialEq)]
struct Row {
    key: String,
    text: String,
    /// None where it cannot be chosen.
    pick: Option<EdgePick>,
    is_current: bool,
}

impl Said {
    fn row(&self, key: &str) -> &Row {
        let row = self.rows.iter().find(|row| row.key == key);
        row.unwrap_or_else(|| panic!("no row {key}"))
    }

    fn group_with(&self, city: &str) -> &Row {
        let mut groups = self.rows.iter().filter(|row| row.key.starts_with("group-"));
        let row = groups.find(|row| row.text.contains(city));
        row.unwrap_or_else(|| panic!("no group with {city}"))
    }

    fn has(&self, key: &str) -> bool {
        self.rows.iter().any(|row| row.key == key)
    }

    fn texts(&self) -> Vec<&str> {
        self.rows.iter().map(|row| row.text.as_str()).collect()
    }
}

fn typed(query: &str, asked: &ZonesAsked) -> Said {
    said_in("de", query, asked)
}

fn said_in(language: &str, query: &str, asked: &ZonesAsked) -> Said {
    let texts = texts(language);
    let names = ZoneRegion::ALL.map(|region| {
        let name = format!("dialogs.seriesTimeZone.region.{}", region.word());
        let name = texts.text(&name).to_owned();
        RegionName { region, name }
    });
    let picker = zone_picker(asked, query, names.to_vec()).unwrap();
    let rows = picker.rows.into_iter().map(|row| Row {
        key: row.key,
        text: say(language, &row.text),
        pick: row.can_be_chosen.then_some(row.pick),
        is_current: row.is_current,
    });
    Said {
        rows: rows.collect(),
        count: say(language, &picker.count),
    }
}

fn to(zone: &str) -> Option<EdgePick> {
    let zone = Some(zone.to_owned());
    Some(EdgePick::Zone { zone })
}

const SAME: Option<EdgePick> = Some(EdgePick::Unchanged);
const NO_ZONE: Option<EdgePick> = Some(EdgePick::Zone { zone: None });

#[test]
fn above_the_list_stand_the_zone_in_effect_the_device_and_utc() {
    let list = typed("", &asked(Some(VIENNA)));
    let keys: Vec<_> = list.rows[..3].iter().map(|row| row.key.as_str()).collect();
    assert_eq!(keys, ["head-current", "head-device", "head-utc"]);
    let row = |key: &str| {
        let row = list.row(key);
        (row.text.as_str(), row.pick.clone(), row.is_current)
    };
    let current = "Aktuell: Vienna, Europa, UTC+01:00";
    assert_eq!(row("head-current"), (current, SAME, true));
    let device = "Dieses Gerät: Berlin, Europa, UTC+01:00";
    assert_eq!(row("head-device"), (device, to(BERLIN), false));
    assert_eq!(row("head-utc"), ("UTC (ohne Sommerzeit)", NO_ZONE, false));
    assert_eq!(list.count, "62 Gruppen");
    assert!(!typed("+2", &asked(Some(VIENNA))).has("head-device"));
}

#[test]
fn on_utc_choosing_utc_changes_nothing() {
    let list = typed("", &asked(None));
    assert!(!list.has("head-current"));
    for key in ["head-utc", "utc"] {
        let row = list.row(key);
        assert_eq!((row.pick.clone(), row.is_current), (SAME, true), "{key}");
    }
}

#[test]
fn a_zone_that_is_not_listed_is_said_by_its_name() {
    let outside = ZonesAsked {
        device: Some("EST5EDT".into()),
        ..asked(None)
    };
    let list = typed("", &outside);
    let device = list.row("head-device");
    assert_eq!(
        device.text,
        "Dieses Gerät: EST5EDT (nicht in Aperios Liste)"
    );
    assert_eq!(device.pick, to("EST5EDT"));
    let there = typed(
        "",
        &ZonesAsked {
            stored: outside.device.clone(),
            ..outside
        },
    );
    let device = there.row("head-device");
    assert_eq!((device.pick.clone(), device.is_current), (SAME, true));
}

#[test]
fn a_zone_nobody_can_read_says_what_counts_instead_and_can_stay() {
    let unread = Some("Pacific Standard Time");
    for (asked, instead) in [
        (asked(unread), "die Serie wiederholt sich nach UTC"),
        (
            single(unread),
            "die Zeiten stehen auf der Uhr dieses Geräts",
        ),
    ] {
        let list = typed("", &asked);
        let current = list.row("head-current");
        let said = format!(
            "Aktuell: Pacific Standard Time (Aperio kann diese Zeitzone nicht lesen; {instead})"
        );
        assert_eq!((&current.text, current.pick.clone()), (&said, SAME));
    }
}

#[test]
fn the_group_of_the_zone_in_effect_keeps_it() {
    let list = typed("", &asked(Some(VIENNA)));
    let group = list.group_with("Vienna");
    assert_eq!((group.pick.clone(), group.is_current), (SAME, true));
    let named = "UTC+01:00, Sommerzeit UTC+02:00: Vienna, Berlin, Paris und 13 weitere";
    assert_eq!(group.text, named);
    assert_eq!(list.group_with("London").pick, to("Europe/London"));
    // As it is spelled.
    let kiev = typed("kyiv", &asked(Some("Europe/Kiev")));
    assert_eq!(kiev.rows.len(), 1);
    assert_eq!(
        (kiev.rows[0].pick.clone(), kiev.rows[0].is_current),
        (SAME, true)
    );
    let head = typed("", &asked(Some("Europe/Kiev")));
    assert_eq!(
        head.row("head-current").text,
        "Aktuell: Europe/Kiev (nicht in Aperios Liste)"
    );
}

#[test]
fn a_group_says_its_clock_and_a_city_alone_its_region() {
    let list = typed("", &asked(None));
    assert_eq!(
        list.group_with("Kathmandu").text,
        "UTC+05:45, ohne Sommerzeit: Kathmandu, Asien"
    );
    // A clock that changes once says when.
    let before_a_change = ZonesAsked {
        today: "2026-01-15T12:00:00Z".parse().unwrap(),
        ..asked(None)
    };
    let english = said_in("en", "", &before_a_change);
    let changing = english.rows.iter().find(|row| row.text.contains(", from "));
    let changing = &changing.expect("a clock that changes once").text;
    assert!(changing.contains("20"), "with its year: {changing}");
}

#[test]
fn the_device_has_one_zone_whatever_it_calls_it() {
    let calcutta = ZonesAsked {
        device: Some("Asia/Calcutta".into()),
        ..asked(None)
    };
    let list = typed("", &calcutta);
    assert_eq!(list.group_with("Kolkata").pick, to("Asia/Kolkata"));
    assert_eq!(list.row("head-device").pick, to("Asia/Kolkata"));
}

#[test]
fn a_city_found_by_another_name_says_it() {
    let oslo = typed("oslo", &asked(None));
    assert_eq!(oslo.texts(), ["Berlin, Europa, UTC+01:00 (auch Oslo)"]);
    assert_eq!(oslo.rows[0].pick, to(BERLIN));
    let gmt = typed("gmt", &asked(None));
    assert_eq!(gmt.texts(), ["UTC (ohne Sommerzeit) (auch GMT)"]);
    let area = typed("indianapolis", &asked(None));
    let first = "Indianapolis (Indiana), Amerika, UTC−05:00";
    assert_eq!(area.texts(), [first]);
}

#[test]
fn a_calendar_that_does_not_store_a_zone_marks_it() {
    let without = |zone: &str, stored: Option<&str>| ZonesAsked {
        calendar_zones: all_but(zone),
        ..asked(stored)
    };
    let marked = "(dieser Kalender kann diese Zeitzone nicht speichern)";
    let asked_for = without(VIENNA, Some(VIENNA));
    let city = &typed("vienna", &asked_for).rows[0];
    assert_eq!(city.text, format!("Vienna, Europa, UTC+01:00 {marked}"));
    assert_eq!((city.pick.clone(), city.is_current), (None, false));
    let list = typed("", &asked_for);
    let current = list.row("head-current");
    let said = format!("Aktuell: Vienna, Europa, UTC+01:00 {marked}");
    assert_eq!((&current.text, current.pick.clone()), (&said, None));
    // Its group goes on with one that is stored.
    let group = list.group_with("Berlin");
    assert!(!group.text.contains("Vienna"));
    assert_eq!((group.pick.clone(), group.is_current), (to(BERLIN), false));
    // The device's row still says it is the zone in effect.
    let list = typed("", &without(BERLIN, Some(BERLIN)));
    assert!(!list.has("head-current"));
    let device = list.row("head-device");
    let said = format!("Dieses Gerät: Berlin, Europa, UTC+01:00 {marked}");
    assert_eq!((&device.text, device.pick.clone()), (&said, None));
    assert!(device.is_current);
    // Neither is one stored that is not listed.
    let list = typed("", &without("", Some("EST5EDT")));
    let current = list.row("head-current");
    let said = format!("Aktuell: EST5EDT (nicht in Aperios Liste) {marked}");
    assert_eq!((&current.text, current.pick.clone()), (&said, None));
}

#[test]
fn a_calendar_without_zones_has_utc_alone() {
    let list = typed(
        "",
        &ZonesAsked {
            calendar_zones: CalendarZones::NoZone,
            ..asked(None)
        },
    );
    let london = list.group_with("London");
    let why = "(dieser Kalender kann keine dieser Zeitzonen speichern)";
    assert!(london.text.ends_with(why), "{}", london.text);
    assert_eq!(london.pick, None);
    assert_eq!(list.row("head-utc").pick, SAME);
}

#[test]
fn a_single_has_no_zone_of_its_own_where_a_series_has_utc() {
    let none = "Keine eigene Zeitzone (Uhr dieses Geräts)";
    let list = typed("", &single(Some("Europe/Paris")));
    let row = list.row("head-utc");
    assert_eq!((row.text.as_str(), row.pick.clone()), (none, NO_ZONE));
    // Found as GMT it is still the device's clock.
    for query in ["UTC", "GMT"] {
        let found = typed(query, &single(None));
        assert_eq!(found.row("utc").text, none);
    }
    assert_eq!(typed("UTC", &single(None)).count, "Keine eigene Zeitzone");
    let mixed = typed("u", &single(None));
    let cities = mixed.rows.len() - 1;
    assert!(mixed.has("utc"));
    assert_eq!(
        mixed.count,
        format!("Keine eigene Zeitzone und {cities} Zeitzonen")
    );
}

#[test]
fn the_devices_clock_has_no_offset_to_be_found_by() {
    let found = typed("+0", &single(None));
    assert!(!found.has("utc"));
    assert_eq!(found.count, "4 Gruppen");
    assert_eq!(typed("+0", &asked(None)).count, "UTC und 4 Gruppen");
}

#[test]
fn a_calendar_that_cannot_take_a_zone_away_marks_the_row_without_one() {
    let kept = |asked: ZonesAsked| ZonesAsked {
        keeps_zone: true,
        ..asked
    };
    let paris = Some("Europe/Paris");
    let none = "Keine eigene Zeitzone (Uhr dieses Geräts) \
                (dieser Kalender kann einem Termin seine Zeitzone nicht nehmen)";
    let utc = "UTC (ohne Sommerzeit) (UTC hieße hier keine Zeitzone, und dieser Kalender \
               kann einem Termin seine Zeitzone nicht nehmen)";
    for (asked, said) in [(kept(single(paris)), none), (kept(asked(paris)), utc)] {
        let list = typed("", &asked);
        let row = list.row("head-utc");
        assert_eq!((row.text.as_str(), row.pick.clone()), (said, None));
        assert_eq!(typed("UTC", &asked).row("utc").pick, None);
    }
}

#[test]
fn it_counts_what_it_found() {
    let count = |query: &str| typed(query, &asked(None)).count;
    assert_eq!(count("berlin"), "Eine Zeitzone");
    assert_eq!(count(" xyz "), "Keine Zeitzone passt zu „xyz“.");
    let zones = typed("ber", &asked(None));
    assert_eq!(zones.count, format!("{} Zeitzonen", zones.rows.len()));
    // A region is found by its name in the reader's language.
    let has_berlin = |language: &str| {
        let found = said_in(language, "Europa", &asked(None));
        found.rows.iter().any(|row| row.text.starts_with("Berlin"))
    };
    assert!(has_berlin("de") && !has_berlin("en"));
}

#[test]
fn another_list_is_made_anew() {
    let vienna = typed("", &asked(Some(VIENNA)));
    let paris = typed("", &asked(Some("Europe/Paris")));
    assert!(vienna.row("head-current").text.contains("Vienna"));
    assert!(paris.row("head-current").text.contains("Paris"));
}
