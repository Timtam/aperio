//! Which time zones a calendar stores: [`crate::Calendar::time_zones`]
//! (decision 97a; DESIGN-event-time-zone.md, T8). It lives in the core
//! because the calendar carries it and the zone list reads it for its groups
//! (decision 118a).

use serde::{Deserialize, Serialize};

/// Which time zones a calendar stores for an event with a time of day, a
/// single as well as a series ([`crate::Calendar::time_zones`], T8).
///
/// On the wire it is `"all"`, `"none"` or a list of zone names. A list holds
/// canonical tzdata names in exact case, and it is the adapter's own
/// statement, made for each calendar it lists: Exchange's is the zones its
/// Windows table writes, so the host names no provider (decision 97a). The
/// editors refuse a zone the list does not hold through
/// [`fits`](CalendarZones::fits) before it is saved (DESIGN-event-time-zone.md,
/// E4), and so do a copy, a move and a duplicate, which ask the same rule
/// before they write ([`crate::event_zone_form::zones_into_calendar`], K2); a single's save
/// that still meets one, by a way that does not ask (the import list, until
/// step 3.5 of stage 3), drops it with a log line (F3, T10). The list
/// does not tell which of its zones one server of a provider does not know,
/// so no editor refuses those: a series' save that meets one is refused by
/// name ([`crate::WriteRefusal::SeriesZoneNotStorable`], decision 98a), and a
/// single's does not send it, with a log line (F3): a created single has no
/// zone there, a changed one keeps the zone the server holds.
///
/// UTC is no zone ([`crate::series_clock_zone`] reads every UTC name as
/// none) and is never listed: ask only for a named zone. An event in UTC is
/// stored by every calendar (26a; Exchange writes a series in UTC without a
/// zone).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CalendarZones {
    /// Every zone (`"all"`).
    #[default]
    Every,
    /// No zone (`"none"`): an event there keeps the device's clock or UTC,
    /// and the editors offer no choice.
    NoZone,
    /// Only these canonical tzdata names.
    Only(Vec<String>),
}

impl CalendarZones {
    /// Whether an event in this calendar can keep `zone`, a canonical tzdata
    /// name in exact case that is not a UTC name. The caller
    /// canonicalizes: a list names a place tzdata merged with another city
    /// (Oslo with Berlin, 25b) by the city it points to, as the editors store
    /// it. A UTC name is no zone and not asked here (see the type).
    pub fn stores(&self, zone: &str) -> bool {
        match self {
            Self::Every => true,
            Self::NoZone => false,
            Self::Only(zones) => zones.iter().any(|listed| listed == zone),
        }
    }

    /// Whether an event in this calendar can keep `tzid` at an edge, as the
    /// edge stores it (DESIGN-event-time-zone.md, E4, T10; decisions 98a,
    /// 139a). None, a UTC name and a name tzdata does not know always fit,
    /// as an event on UTC is stored everywhere (26a). Any other name is read
    /// as its zone ([`crate::named_clock`]), so a link fits where the list
    /// names the zone it points to, and then [`stores`](Self::stores)
    /// decides.
    pub fn fits(&self, tzid: Option<&str>) -> bool {
        match crate::named_clock(tzid) {
            Some(zone) => self.stores(zone),
            None => true,
        }
    }
}

impl Serialize for CalendarZones {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Every => serializer.serialize_str("all"),
            Self::NoZone => serializer.serialize_str("none"),
            Self::Only(zones) => zones.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for CalendarZones {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Word(String),
            List(Vec<String>),
        }
        match Written::deserialize(deserializer)? {
            Written::Word(word) if word == "all" => Ok(Self::Every),
            Written::Word(word) if word == "none" => Ok(Self::NoZone),
            Written::Word(other) => Err(serde::de::Error::custom(format!(
                "time_zones: expected \"all\", \"none\" or a list of zone names, found \"{other}\""
            ))),
            Written::List(zones) => Ok(Self::Only(zones)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only(zones: &[&str]) -> CalendarZones {
        CalendarZones::Only(zones.iter().map(|zone| zone.to_string()).collect())
    }

    #[test]
    fn fits_lets_none_utc_names_and_unknown_names_fit() {
        for calendar in [CalendarZones::Every, CalendarZones::NoZone, only(&[])] {
            for tzid in [
                None,
                Some("UTC"),
                Some("Etc/UTC"),
                Some("GMT"),
                Some("Mars/Olympus"),
            ] {
                assert!(calendar.fits(tzid), "{calendar:?} {tzid:?}");
            }
        }
    }

    #[test]
    fn fits_compares_a_link_canonically() {
        let calendar = only(&["Asia/Kolkata", "Europe/Berlin"]);
        assert!(calendar.fits(Some("Asia/Calcutta")));
        assert!(calendar.fits(Some("asia/kolkata")));
        // Oslo is a link to Berlin (25b).
        assert!(calendar.fits(Some("Europe/Oslo")));
    }

    #[test]
    fn fits_refuses_a_zone_an_exchange_like_list_lacks() {
        let calendar = only(&["Europe/Berlin", "America/New_York"]);
        assert!(!calendar.fits(Some("Asia/Kathmandu")));
        assert!(calendar.fits(Some("America/New_York")));
        assert!(!CalendarZones::NoZone.fits(Some("Europe/Berlin")));
        assert!(CalendarZones::Every.fits(Some("Asia/Kathmandu")));
    }
}
