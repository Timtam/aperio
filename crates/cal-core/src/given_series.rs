//! The clock and the rule of a series as a frontend hands them over, as JSON.
//!
//! For as long as an editor shows by itself what becomes of a rule whose start it moves.

use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::expansion::device_zone;
use crate::series_tail::{NewStart, RuleToMove};
use crate::series_times::SeriesClock;

/// The clock a series repeats on, and the zone of this device.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GivenClock {
    pub all_day: bool,
    pub tzid: Option<String>,
    pub device: Option<String>,
}

impl GivenClock {
    pub fn read(&self) -> SeriesClock<'_> {
        SeriesClock {
            all_day: self.all_day,
            tzid: self.tzid.as_deref(),
            device: device_zone(self.device.as_deref()),
        }
    }
}

/// [`RuleToMove`].
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GivenRuleMove {
    pub rrule: String,
    pub clock: GivenClock,
    pub ends_by_date: bool,
    pub from: DateTime<Utc>,
    pub opened: DateTime<Utc>,
    pub to: NewStart,
    pub timed_zone: Option<String>,
}

impl GivenRuleMove {
    pub fn read(&self) -> RuleToMove<'_> {
        RuleToMove {
            rrule: &self.rrule,
            clock: self.clock.read(),
            ends_by_date: self.ends_by_date,
            from: self.from,
            opened: self.opened,
            to: self.to,
            timed_zone: self.timed_zone.as_deref(),
        }
    }
}
