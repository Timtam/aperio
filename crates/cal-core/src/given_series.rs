//! What a frontend hands over to split a series or to move one, as JSON.
//!
//! For as long as the editors save an event themselves.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::expansion::{device_zone, GivenRow, Row};
use crate::series_split::{AnsweredTail, SeriesSplitPlan, TailOnNewClock, TailZoneAnswer};
use crate::series_tail::{NewStart, RuleField, RuleToMove, TailSeries, TailToWrite};
use crate::series_times::SeriesClock;
use crate::ShiftRefusal;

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

/// The rows of a call.
pub fn read_rows(rows: &[GivenRow]) -> Vec<Row<'_>> {
    rows.iter().map(GivenRow::read).collect()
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

/// [`TailToWrite`].
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GivenTail {
    pub master: GivenRow,
    pub end_tzid: Option<String>,
    pub plan: SeriesSplitPlan,
    pub cut: DateTime<Utc>,
    pub to: NewStart,
    pub opened: Option<DateTime<Utc>>,
    pub rule: Option<RuleField>,
    pub whole: bool,
    pub timed_zone: Option<String>,
    pub ends_by_date: bool,
    pub elsewhere: bool,
}

impl GivenTail {
    pub fn read(&self) -> TailToWrite<'_> {
        TailToWrite {
            master: self.master.read(),
            end_tzid: self.end_tzid.as_deref(),
            plan: &self.plan,
            cut: self.cut,
            to: self.to,
            opened: self.opened,
            rule: self.rule.as_ref(),
            whole: self.whole,
            timed_zone: self.timed_zone.as_deref(),
            ends_by_date: self.ends_by_date,
            elsewhere: self.elsewhere,
        }
    }
}

/// What came of [`crate::series_tail::tail_series`].
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum TailAnswer {
    Written {
        series: TailSeries,
    },
    /// The rule cannot move with the start.
    Refused {
        reason: ShiftRefusal,
    },
}

impl From<Result<TailSeries, ShiftRefusal>> for TailAnswer {
    fn from(answer: Result<TailSeries, ShiftRefusal>) -> Self {
        match answer {
            Ok(series) => Self::Written { series },
            Err(reason) => Self::Refused { reason },
        }
    }
}

/// [`TailOnNewClock`].
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GivenTailOnNewClock {
    pub master: GivenRow,
    pub rows: Vec<GivenRow>,
    pub plan: SeriesSplitPlan,
    pub cut: DateTime<Utc>,
    pub tzid: Option<String>,
    pub answer: Option<TailZoneAnswer>,
    pub counts_from_cut: bool,
    pub ends_by_date: bool,
}

impl GivenTailOnNewClock {
    pub fn answer(&self, device: Option<&str>) -> Option<AnsweredTail> {
        let asked = TailOnNewClock {
            master: self.master.read(),
            rows: &read_rows(&self.rows),
            plan: &self.plan,
            cut: self.cut,
            tzid: self.tzid.as_deref(),
            answer: self.answer.as_ref(),
            counts_from_cut: self.counts_from_cut,
            ends_by_date: self.ends_by_date,
        };
        crate::series_split::answered_tail(&asked, device_zone(device))
    }
}
