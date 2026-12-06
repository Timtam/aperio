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
/// Windows table writes, so the host names no provider (decision 97a). What
/// one server of a provider does not know is not in it; a series' save that
/// meets it is refused by name ([`crate::WriteRefusal::SeriesZoneNotStorable`],
/// decision 98a), and a single's save drops it with a log line until the
/// editors refuse it (DESIGN-event-time-zone.md, F3, T10).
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
