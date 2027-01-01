//! Series as the tests of their rules are written.

use chrono::{DateTime, Duration, NaiveDateTime, SecondsFormat, Utc};

use crate::expansion::{GivenSeries, Row};
use crate::OVERRIDE_ID_MARKER;

/// A [`Row`] that keeps what it is made of.
#[derive(Clone, Debug)]
pub(crate) struct GivenRow {
    pub id: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub cancelled: bool,
    pub series: Option<GivenSeries>,
}

impl GivenRow {
    pub fn read(&self) -> Row<'_> {
        Row {
            id: &self.id,
            start: self.start,
            end: self.end,
            cancelled: self.cancelled,
            series: self.series.as_ref().map(GivenSeries::read),
            dates_are_rows: false,
        }
    }
}

pub(crate) fn read_rows(rows: &[GivenRow]) -> Vec<Row<'_>> {
    rows.iter().map(GivenRow::read).collect()
}

/// The series the rows here belong to.
pub(crate) const ID: &str = "ev-1";

/// `2026-08-24 08:00`, in UTC.
pub(crate) fn at(text: &str) -> DateTime<Utc> {
    let read = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M");
    read.unwrap().and_utc()
}

/// The other way round.
pub(crate) fn text(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%d %H:%M").to_string()
}

pub(crate) fn texts(all: &[DateTime<Utc>]) -> Vec<String> {
    all.iter().copied().map(text).collect()
}

/// A series of an hour each, without a zone.
pub(crate) fn repeating(rrule: &str, start: &str) -> GivenRow {
    let start = at(start);
    GivenRow {
        id: ID.into(),
        start,
        end: start + Duration::hours(1),
        cancelled: false,
        series: Some(GivenSeries {
            start,
            rrule: rrule.into(),
            exceptions: Vec::new(),
            all_day: false,
            tzid: None,
        }),
    }
}

/// Ten Mondays at 08:00 from 3 August 2026.
pub(crate) fn mondays() -> GivenRow {
    repeating("FREQ=WEEKLY;COUNT=10", "2026-08-03 08:00")
}

impl GivenRow {
    fn with(mut self, change: impl FnOnce(&mut GivenSeries)) -> Self {
        change(self.series.as_mut().unwrap());
        self
    }

    pub fn by(self, rrule: &str) -> Self {
        self.with(|series| series.rrule = rrule.into())
    }

    /// With exceptions at `slots`.
    pub fn without(self, slots: &[&str]) -> Self {
        self.with(|series| series.exceptions = slots.iter().copied().map(at).collect())
    }

    pub fn in_zone(self, tzid: &str) -> Self {
        self.with(|series| series.tzid = Some(tzid.into()))
    }

    /// A day long each.
    pub fn of_days(mut self) -> Self {
        self.end = self.start + Duration::days(1);
        self.with(|series| series.all_day = true)
    }

    /// Without a rule.
    pub fn once(mut self) -> Self {
        self.series = None;
        self
    }

    pub fn named(mut self, id: &str) -> Self {
        self.id = id.into();
        self
    }
}

/// The row its provider keeps for the occurrence at `slot`, two hours later.
pub(crate) fn changed(slot: &str) -> GivenRow {
    let slot = at(slot);
    let named = slot.to_rfc3339_opts(SecondsFormat::Secs, true);
    GivenRow {
        id: format!("{ID}{OVERRIDE_ID_MARKER}{named}"),
        start: slot + Duration::hours(2),
        end: slot + Duration::hours(3),
        cancelled: false,
        series: None,
    }
}

/// The occurrence at `slot`, deleted as Google keeps it.
pub(crate) fn cancelled(slot: &str) -> GivenRow {
    GivenRow {
        cancelled: true,
        ..changed(slot)
    }
}

/// The occurrence of another series at `slot`.
pub(crate) fn foreign(row: GivenRow) -> GivenRow {
    let id = row.id.replacen(ID, "ev-10", 1);
    row.named(&id)
}
