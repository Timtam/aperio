//! The series of the device's own calendars.
//!
//! The platform lays a series out itself and hands out its dates, and those are what is shown
//! ([`EventRecurrence::dates_are_rows`]). Beside them stands the series with its rule, to be
//! told and changed. Each date is named by its series and by the time it has there by the
//! rule, which it keeps when it is moved.
//!
//! What a bridge writes and reads is in `shared/contracts/deviceEventSeries.json`.

use std::collections::HashSet;

use cal_core::{
    canonical_zone, device_zone, occurrence_named, occurrence_of, occurrences_between, override_id,
    rule_until_text, same_slot, series_end_on_clock, series_times::SeriesClock, split_override_id,
    utc_until, with_until, RuleFields, Series, SeriesLoss, SeriesRewrite, WallPolicy, Zone,
};
use chrono::{NaiveDateTime, SecondsFormat};

use super::*;

/// What the id of a series begins with, so that none is taken for an event of its own.
const SERIES: &str = "series:";

fn series_id(series: &str) -> String {
    format!("{SERIES}{series}")
}

fn instant(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// What a bridge finds an event by.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum Reference {
    /// One that stands for itself.
    Event { id: String },
    /// The date a series has at `slot` by its rule, wherever it stands by now.
    Date { series: String, slot: String },
    /// All of a series.
    Series { series: String },
    /// Of a series of the iPhone the date at `slot` and all that follow.
    Following {
        series: String,
        slot: String,
        following: bool,
    },
}

impl Reference {
    pub(crate) fn of(event_id: &str) -> Result<Self> {
        let (id, slot) = match split_override_id(event_id)? {
            Some((series, slot)) => (series, Some(slot)),
            None => (event_id, None),
        };
        match (
            id.strip_prefix(SERIES).map(str::to_owned),
            slot.map(instant),
        ) {
            (Some(series), Some(slot)) => Ok(Self::Date { series, slot }),
            (Some(series), None) => Ok(Self::Series { series }),
            (None, None) => Ok(Self::Event { id: id.to_owned() }),
            (None, Some(_)) => Err(Error::invalid_input(format!(
                "'{event_id}' names a date of no series of this device"
            ))),
        }
    }
}

// ── Reading ─────────────────────────────────────────────────────────────────

/// How a series repeats, in the words of its platform.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct DeviceRepeat {
    /// Android's columns of these names, as they are.
    #[serde(default)]
    rrule: Option<String>,
    #[serde(default)]
    rdate: Option<String>,
    #[serde(default)]
    exrule: Option<String>,
    /// EventKit's `recurrenceRules`.
    #[serde(default)]
    rules: Vec<DeviceRule>,
}

#[derive(Debug, Clone, Deserialize)]
struct DeviceRule {
    #[serde(flatten)]
    fields: RuleFields,
    /// Its last day (`YYYY-MM-DD`) where it is a series of days, otherwise an instant.
    #[serde(default)]
    until: Option<String>,
}

impl DeviceRule {
    fn text(&self) -> Option<String> {
        let rule = self.fields.clone().in_order()?.rrule();
        let Some(until) = &self.until else {
            return Some(rule);
        };
        let until = match parse_date(until) {
            Ok(day) => day.format("%Y%m%d").to_string(),
            Err(_) => rule_until_text(parse_instant(until).ok()?),
        };
        Some(format!("{rule};UNTIL={until}"))
    }
}

impl DeviceRepeat {
    /// `None` where it is not one rule that says it all.
    fn rule(&self, all_day: bool) -> Option<String> {
        let is_blank = |text: &Option<String>| text.as_deref().unwrap_or("").trim().is_empty();
        match (self.rrule.as_deref().map(str::trim), self.rules.as_slice()) {
            (None | Some(""), [rule]) => rule.text(),
            (Some(rule), []) if is_blank(&self.rdate) && is_blank(&self.exrule) => {
                // Android keeps days in UTC, and so their end.
                Some(match utc_until(rule).filter(|_| all_day) {
                    Some(end) => with_until(rule, &end.format("%Y%m%d").to_string()),
                    None => rule.to_owned(),
                })
            }
            _ => None,
        }
    }
}

/// The series `d`; `None` where its rule cannot be told.
fn map_series(d: DeviceEvent, zone: &str) -> Result<Option<Event>> {
    let Some(rrule) = d.repeats.as_ref().and_then(|it| it.rule(d.all_day)) else {
        return Ok(None);
    };
    let floats = !d.all_day && d.tzid.as_deref().unwrap_or("").trim().is_empty();
    let mut event = map_event(DeviceEvent {
        id: series_id(&d.id),
        ..d
    })?;
    if floats {
        on_the_clock_of(&mut event, zone);
    }
    event.recurrence = Some(EventRecurrence {
        dates_are_rows: true,
        ..EventRecurrence::new(rrule, Vec::new())
    });
    let (start, device) = (event.start, device_zone(Some(zone)));
    let is_read = Series::of(&event)
        .is_some_and(|series| occurrences_between(&series, device, start, start).is_some());
    Ok(is_read.then_some(event))
}

/// An event, or a date of a series where `is_known` that it is read as one.
fn map_date(d: DeviceEvent, zone: &str, is_known: impl Fn(&str) -> bool) -> Result<Event> {
    let floats = !d.all_day && d.tzid.as_deref().unwrap_or("").trim().is_empty();
    let id = match (&d.series, &d.slot) {
        (Some(series), Some(slot)) if is_known(series) => {
            override_id(&series_id(series), parse_instant(slot)?)
        }
        _ => return map_event(d),
    };
    let mut date = map_event(DeviceEvent { id, ..d })?;
    if floats {
        on_the_clock_of(&mut date, zone);
    }
    Ok(date)
}

/// A series without a zone repeats on the clock of its device, and so do its dates.
fn on_the_clock_of(event: &mut Event, zone: &str) {
    event.tzid = Some(zone.to_owned());
    event.end_tzid = event.tzid.clone();
}

/// What a bridge lists: the dates, and each series of them once. The dates of one whose rule
/// cannot be told are events of their own.
pub(crate) fn read(devices: Vec<DeviceEvent>, zone: &str) -> Result<Vec<Event>> {
    let (series, dates): (Vec<_>, Vec<_>) =
        devices.into_iter().partition(|it| it.repeats.is_some());
    let mut events = Vec::with_capacity(series.len() + dates.len());
    let mut known = HashSet::new();
    for one in series {
        let id = one.id.clone();
        if let Some(event) = map_series(one, zone)? {
            known.insert(id);
            events.push(event);
        }
    }
    for date in dates {
        events.push(map_date(date, zone, |series| known.contains(series))?);
    }
    Ok(events)
}

/// What a bridge answers to a write.
fn answered(json: &str, zone: &str) -> Result<Event> {
    let device: DeviceEvent = parse(json)?;
    if device.repeats.is_some() {
        if let Some(series) = map_series(device.clone(), zone)? {
            return Ok(series);
        }
    }
    map_date(device, zone, |_| true)
}

/// One series as its platform holds it by now.
#[derive(Debug, Deserialize)]
struct DeviceSeries {
    series: DeviceEvent,
    /// Its dates: all of them up to `listed_until`, or those alone that were changed.
    dates: Vec<DeviceEvent>,
    /// EventKit says nowhere which dates were deleted: they are those the rule makes up to
    /// then that are not listed.
    #[serde(default)]
    listed_until: Option<String>,
    /// Android does: here, and in the column of this name.
    #[serde(default)]
    deleted: Vec<String>,
    #[serde(default)]
    exdate: Option<String>,
}

/// The instants an `EXDATE` column names: a line has them behind its zone and a semicolon, or
/// in UTC.
fn deleted_dates(text: &str, all_day: bool, device: Zone) -> Vec<DateTime<Utc>> {
    let on = |zone: Zone, wall: NaiveDateTime| zone.to_utc(wall, WallPolicy::Rfc5545);
    let read = |zone: Zone, date: &str| {
        if all_day {
            let day = NaiveDate::parse_from_str(date.get(..8)?, "%Y%m%d").ok()?;
            return on(device, day.and_time(NaiveTime::MIN));
        }
        let (wall, zone) = match date.strip_suffix('Z') {
            Some(wall) => (wall, Zone::UTC),
            None => (date, zone),
        };
        on(
            zone,
            NaiveDateTime::parse_from_str(wall, "%Y%m%dT%H%M%S").ok()?,
        )
    };
    let line = |line: &str| {
        let (zone, dates) = match line.split_once(';') {
            Some((zone, dates)) => (device_zone(Some(zone.trim_start_matches("TZID="))), dates),
            None => (Zone::UTC, line),
        };
        let dates = dates.split(',');
        dates
            .filter_map(|it| read(zone, it.trim()))
            .collect::<Vec<_>>()
    };
    text.lines().flat_map(line).collect()
}

#[derive(Debug)]
struct Stood {
    event: Event,
    /// Its dates that were changed on their own, as they are listed.
    changed: Vec<Event>,
    dates: Dates,
    /// It starts with the first date that nobody changed, as the iPhone tells it.
    is_told_by_date: bool,
}

#[derive(Debug)]
enum Dates {
    /// Those its rule makes but for the `deleted` ones, and its start as well where the rule
    /// does not make that: both platforms show it.
    ByRule {
        deleted: Vec<DateTime<Utc>>,
        /// How many of them, at the end, may never have been: the iPhone names as the first date
        /// one that nobody changed, and counts those before it, of which it does not tell.
        unsure: usize,
        /// Those of them that Android keeps a row of.
        cancelled: Vec<DateTime<Utc>>,
        start: Option<Box<Event>>,
    },
    /// They are others than the rule says as it is read: all that are listed and were not
    /// changed. It would call dates deleted that nobody deleted.
    Listed(Vec<Event>),
}

/// The date `series` has at `slot`, whatever it skips: one its rule makes, or its start, which
/// both platforms show in any case.
fn stands_at(series: &Series<'_>, device: Zone, slot: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let whole = Series {
        exceptions: &[],
        ..*series
    };
    let is_start = same_slot(series.start, slot, series.all_day);
    occurrence_named(&whole, device, slot).or(is_start.then_some(series.start))
}

fn unread(why: &str) -> Error {
    Error::refused(ErrorClass::Protocol, WriteRefusal::CopyUnreadable, why)
}

fn slot_of(date: &Event) -> Option<DateTime<Utc>> {
    let of = split_override_id(&date.id).ok().flatten();
    of.map(|(_, slot)| slot)
}

impl Stood {
    fn read(json: &str, zone: &str) -> Result<Self> {
        let found: DeviceSeries = parse(json)?;
        let device = device_zone(Some(zone));
        let event = map_series(found.series, zone)?.ok_or_else(|| unread("device-rule"))?;
        let mut changed = Vec::new();
        let mut listed = Vec::new();
        for date in found.dates {
            let was_changed = date.detached;
            let date = map_date(date, zone, |_| true)?;
            match was_changed {
                true => changed.push(date),
                false => listed.push(date),
            }
        }
        let is_told_by_date = found.listed_until.is_some();
        let series = Series::of(&event).ok_or_else(|| unread("device-rule"))?;
        let is_at = |one: DateTime<Utc>, other| same_slot(one, other, event.all_day);
        let (deleted, unsure, cancelled, has_start) = match &found.listed_until {
            None => {
                let cancelled = found.deleted.iter().map(|slot| parse_instant(slot));
                let cancelled = cancelled.collect::<Result<Vec<_>>>()?;
                let mut deleted =
                    deleted_dates(found.exdate.as_deref().unwrap_or(""), event.all_day, device);
                deleted.extend(&cancelled);
                (deleted, 0, cancelled, true)
            }
            Some(until) => {
                let by_rule =
                    occurrences_between(&series, device, event.start, parse_instant(until)?)
                        .ok_or_else(|| unread("device-rule"))?;
                let slots: Vec<_> = listed.iter().filter_map(slot_of).collect();
                let is_made = |slot: &DateTime<Utc>| by_rule.iter().any(|at| is_at(*at, *slot));
                let is_start = |slot: &DateTime<Utc>| is_at(event.start, *slot);
                if !slots.iter().all(|slot| is_made(slot) || is_start(slot)) {
                    let dates = Dates::Listed(listed);
                    return Ok(Self {
                        event,
                        changed,
                        dates,
                        is_told_by_date,
                    });
                }
                let stands = |at: &DateTime<Utc>| {
                    let mut all = slots
                        .iter()
                        .copied()
                        .chain(changed.iter().filter_map(slot_of));
                    all.any(|slot| is_at(slot, *at))
                };
                let last = by_rule.iter().rposition(stands).map_or(0, |at| at + 1);
                let is_counted = rule_part(series.rrule, "COUNT").is_some();
                let unsure = if is_counted { by_rule.len() - last } else { 0 };
                let deleted = by_rule.into_iter().filter(|at| !stands(at)).collect();
                let has_start = slots.iter().any(is_start);
                (deleted, unsure, Vec::new(), has_start)
            }
        };
        let is_apart = |slot: DateTime<Utc>| {
            let mut apart = changed
                .iter()
                .filter_map(slot_of)
                .chain(deleted.iter().copied());
            apart.any(|other| is_at(other, slot))
        };
        let is_by_rule = occurrence_named(&series, device, event.start).is_some();
        let start = (has_start && !is_by_rule && !is_apart(event.start))
            .then(|| Box::new(occurrence_of(&event, event.start, device)));
        let dates = Dates::ByRule {
            deleted,
            unsure,
            cancelled,
            start,
        };
        Ok(Self {
            event,
            changed,
            dates,
            is_told_by_date,
        })
    }

    /// Which of its dates are deleted, as far as its rule tells them; under another rule only
    /// those that are it for `certain`.
    fn deleted(&self, certain: bool) -> &[DateTime<Utc>] {
        match &self.dates {
            Dates::ByRule {
                deleted, unsure, ..
            } => &deleted[..deleted.len() - if certain { *unsure } else { 0 }],
            Dates::Listed(_) => &[],
        }
    }

    /// Whether a date may stand at `slot`: its rule makes one there, and it is not deleted. The
    /// iPhone counts a deleted first date only until the series is written, so that a date at
    /// the end that was taken for deleted is none at all then.
    fn may_have(&self, slot: DateTime<Utc>, device: Zone) -> bool {
        let Dates::ByRule { deleted, .. } = &self.dates else {
            return true;
        };
        let is_it = |gone: &DateTime<Utc>| same_slot(*gone, slot, self.event.all_day);
        let is_made = |series| stands_at(&series, device, slot).is_some();
        !deleted.iter().any(is_it) && rule_of(&self.event).is_none_or(is_made)
    }

    /// It as every row of it, for a calendar that lays it out by its rule. Where that does not
    /// tell its dates, they are rows all of them still ([`EventRecurrence::dates_are_rows`]).
    fn rows(self) -> Vec<Event> {
        let mut series = self.event;
        let apart = match self.dates {
            Dates::ByRule { deleted, start, .. } => {
                if let Some(repeat) = series.recurrence.take() {
                    series.recurrence = Some(EventRecurrence::new(repeat.rrule, deleted));
                }
                start.map(|start| *start).into_iter().collect()
            }
            Dates::Listed(dates) => dates,
        };
        let rows = std::iter::once(series).chain(self.changed);
        rows.chain(apart).collect()
    }
}

// ── Writing ─────────────────────────────────────────────────────────────────

/// What becomes of the repeat of an event.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub(crate) enum RepeatChange {
    Clear,
    /// The rule stays, and ends on the clock the series has from now on.
    End {
        /// The same for Android, without that end.
        rrule: String,
        until: String,
    },
    Set {
        /// For Android, without the date it ends on.
        rrule: String,
        /// For EventKit, which has no text of a rule; absent where it cannot hold this one.
        #[serde(skip_serializing_if = "Option::is_none")]
        fields: Option<Box<RuleFields>>,
        /// Its last day where it is a series of days, otherwise the last instant of that day.
        #[serde(skip_serializing_if = "Option::is_none")]
        until: Option<String>,
    },
}

/// The last day `series` takes place on, as its rule ends it.
fn last_day(series: &Series<'_>, zone: &str) -> Option<NaiveDate> {
    let Series {
        rrule,
        start,
        all_day,
        tzid,
        ..
    } = *series;
    let end = series_end_on_clock(rrule, start, all_day, tzid, Some(zone))?;
    parse_date(&end.end_day).ok()
}

fn clock<'a>(series: &Series<'a>, zone: &str) -> SeriesClock<'a> {
    SeriesClock {
        all_day: series.all_day,
        tzid: series.tzid,
        device: device_zone(Some(zone)),
    }
}

impl RepeatChange {
    pub(crate) fn to(series: &Series<'_>, zone: &str) -> Result<Self> {
        let Some(fields) = RuleFields::read(series.rrule) else {
            return Err(Error::refused(
                ErrorClass::Unsupported,
                WriteRefusal::RuleNotStorable,
                "device-calendar",
            ));
        };
        Ok(Self::Set {
            rrule: fields.rrule(),
            until: until(series, zone),
            fields: for_event_kit(fields, clock(series, zone).day(series.start)).map(Box::new),
        })
    }

    /// For a `series` that keeps its rule at other times: an end is written as an instant, and
    /// the last date may stand behind that now. `None` where it ends on no day.
    fn end_of(series: &Series<'_>, zone: &str) -> Option<Self> {
        let until = until(series, zone)?;
        let rrule = match RuleFields::read(series.rrule) {
            Some(fields) => fields.rrule(),
            None => without_end(series.rrule),
        };
        Some(Self::End { rrule, until })
    }
}

/// The end of `series` as a write names it, where it ends on a day.
fn until(series: &Series<'_>, zone: &str) -> Option<String> {
    let day = last_day(series, zone)?;
    let last = day.and_hms_opt(23, 59, 59).filter(|_| !series.all_day);
    let clock = clock(series, zone);
    let last = last.and_then(|wall| clock.zone().to_utc(wall, WallPolicy::Rfc5545));
    Some(last.map_or_else(|| day.format("%Y-%m-%d").to_string(), instant))
}

/// The part `name` of `rrule` as it is written there.
fn rule_part<'a>(rrule: &'a str, name: &str) -> Option<&'a str> {
    let is_it = |part: &&str| {
        let key = part.split('=').next().unwrap_or_default();
        key.trim().eq_ignore_ascii_case(name)
    };
    rrule.split(';').find(is_it)
}

/// `rrule` without the day it ends on.
fn without_end(rrule: &str) -> String {
    let end = rule_part(rrule, "UNTIL");
    let parts: Vec<_> = rrule.split(';').filter(|part| Some(*part) != end).collect();
    parts.join(";")
}

/// `rule`, of a series that starts on `first`, as EventKit takes it: it knows a day of the
/// month in a monthly rule alone, and weeks that begin on no day one chooses.
fn for_event_kit(rule: RuleFields, first: NaiveDate) -> Option<RuleFields> {
    use chrono::Datelike;
    use RecurrenceFrequency::{Daily, Monthly, Weekly, Yearly};
    let mut kept = rule.clone();
    let week_start = kept.week_start.take().filter(|day| day != "MO");
    let counts_weeks = rule.frequency == Weekly && rule.interval > 1 && rule.weekdays.len() > 1;
    if week_start.is_some() && (counts_weeks || !rule.weeks.is_empty()) {
        return None;
    }
    if rule.frequency == Yearly && !rule.month_days.is_empty() {
        // The day it starts on is what a yearly rule falls on anyway. Without a month it is one
        // of every month.
        let (day, month) = (first.day() as i32, first.month() as i32);
        let is_first = rule.month_days == [day] && rule.months == [month];
        if !is_first || !rule.weekdays.is_empty() || !rule.positions.is_empty() {
            return None;
        }
        kept.month_days.clear();
    }
    let counted = |day: &String| day.len() > 2;
    let (days, months) = (&kept.weekdays, &kept.months);
    let is_held = match rule.frequency {
        Daily => days.is_empty() && months.is_empty() && kept.month_days.is_empty(),
        Weekly => !days.iter().any(counted) && months.is_empty() && kept.month_days.is_empty(),
        Monthly => months.is_empty(),
        Yearly => true,
    };
    let in_years = kept.weeks.is_empty() && kept.year_days.is_empty();
    let picks = rule.frequency == Monthly || rule.frequency == Yearly;
    let is_held = is_held && (in_years || rule.frequency == Yearly);
    (is_held && (picks || kept.positions.is_empty())).then_some(kept)
}

fn rule_of(event: &Event) -> Option<Series<'_>> {
    Series::of(event).filter(|it| !it.rrule.trim().is_empty())
}

/// Whether both repeat alike and end on the same day.
fn same_repeat(one: &Series<'_>, other: &Series<'_>, zone: &str) -> bool {
    let fields = match (RuleFields::read(one.rrule), RuleFields::read(other.rrule)) {
        (Some(one), Some(other)) => one == other,
        _ => return one.rrule.trim() == other.rrule.trim(),
    };
    fields && last_day(one, zone) == last_day(other, zone)
}

fn same_zone(one: Option<&str>, other: Option<&str>) -> bool {
    let canonical = |name: Option<&str>| name.map(|it| canonical_zone(it).unwrap_or(it).to_owned());
    canonical(one) == canonical(other)
}

/// How a series is written.
#[derive(Debug)]
struct Change {
    write: DeviceEventWrite,
    /// The dates deleted of it, where they stand from now on.
    deleted: Vec<DateTime<Utc>>,
}

impl Stood {
    /// Where `event` ends the series before the first date the iPhone names, the slot of the
    /// first one that goes. Only those that were changed before that are left, and EventKit holds
    /// no rule without a date. `None` where it gets other times as well, and dates with them.
    fn cut_from(&self, event: &Event, zone: &str) -> Option<DateTime<Utc>> {
        let (was, first) = (&self.event, self.event.start);
        let stays = (first, was.end, was.all_day) == (event.start, event.end, event.all_day);
        if !(self.is_told_by_date && stays) {
            return None;
        }
        let slots = self.changed.iter().filter_map(slot_of);
        let earlier: Vec<_> = slots.filter(|slot| *slot < first).collect();
        let next = rule_of(event).filter(|_| !earlier.is_empty())?;
        let (last, clock) = (last_day(&next, zone)?, clock(&next, zone));
        let goes = |slot: &DateTime<Utc>| clock.day(*slot) > last;
        goes(&first).then(|| earlier.into_iter().filter(goes).min().unwrap_or(first))
    }

    /// `event` is the series as it is to be. Refused where it would lose dates that were
    /// changed on their own and nobody agreed to that.
    fn change(&self, of: Reference, event: &Event, device: &Device<'_>) -> Result<Change> {
        let was = &self.event;
        let zone = device.zone;
        let has_new_times =
            (was.start, was.end, was.all_day) != (event.start, event.end, event.all_day);
        let edges = [
            (was.tzid.as_deref(), event.tzid.as_deref()),
            (was.end_tzid.as_deref(), event.end_tzid.as_deref()),
        ];
        let edges = edges.map(|(was, now)| (was, zone_to_write(now, event.all_day)));
        let is_new = |(was, now): &(Option<&str>, Option<&str>)| {
            now.is_some_and(|now| !same_zone(*was, Some(now)))
        };
        let has_new_zone = edges.iter().any(is_new);
        // Android reads an end without a zone as one in that of the start: both go, or none.
        let [tzid, end_tzid] = edges.map(|(_, now)| {
            let now = now.filter(|_| has_new_zone);
            now.map(|name| sent_name(device.zones.as_deref(), name))
        });
        let is_moved = has_new_times || has_new_zone;

        let (stood, next) = (rule_of(was), rule_of(event));
        let repeat = match (&stood, &next) {
            (_, None) => Some(RepeatChange::Clear),
            (Some(stood), Some(next)) if same_repeat(stood, next, zone) => {
                is_moved.then(|| RepeatChange::end_of(next, zone)).flatten()
            }
            (_, Some(next)) => Some(RepeatChange::to(next, zone)?),
        };
        let is_rewritten = is_moved || repeat.is_some();
        if is_rewritten && next.is_some() && matches!(self.dates, Dates::Listed(_)) {
            return Err(unread("device-dates-off-the-rule"));
        }
        let place = device_zone(Some(zone));
        let stands = |slot| stands_at(next.as_ref()?, place, slot);
        // The platform finds the date a changed one stands for by the very instant, and stores
        // that of a day otherwise than that of an hour.
        let stays =
            |slot: &DateTime<Utc>| was.all_day == event.all_day && stands(*slot) == Some(*slot);
        // One the old rule did not make either goes only with an end before it.
        let ends_before = |slot: &DateTime<Utc>| {
            let end = next
                .as_ref()
                .and_then(|next| last_day(next, zone).zip(Some(next)));
            end.is_some_and(|(last, next)| clock(next, zone).day(*slot) > last)
        };
        let was_made = |slot: &DateTime<Utc>| {
            let stood = stood.as_ref().filter(|_| !is_moved && next.is_some());
            stood.is_none_or(|stood| stands_at(stood, place, *slot).is_some())
        };
        // One before the first that the iPhone lists stays what it is.
        let slots = self.changed.iter().filter_map(slot_of);
        let lost: Vec<_> = slots
            .clone()
            .filter(|slot| is_rewritten && *slot >= was.start)
            .filter(|slot| !stays(slot) && (was_made(slot) || ends_before(slot)))
            .collect();
        let rewrite = match (has_new_times, has_new_zone) {
            (true, _) => SeriesRewrite::Slot,
            (false, true) => SeriesRewrite::Zone,
            (false, false) => SeriesRewrite::Pattern,
        };
        may_lose(event, rewrite, lost.len())?;
        let mut deleted = Vec::new();
        let mut dropped = lost.clone();
        if let (true, Some(stood), Some(next)) = (is_rewritten, &stood, &next) {
            let (from, to) = (clock(stood, zone), clock(next, zone));
            let moved =
                |slot: &DateTime<Utc>| stands(from.following(stood.start, *slot, &to, next.start));
            let is_new_rule = matches!(repeat, Some(RepeatChange::Set { .. }));
            deleted = self.deleted(is_new_rule).iter().filter_map(moved).collect();
            // The row of a deletion whose date stays where it is keeps hiding that.
            if let Dates::ByRule { cancelled, .. } = &self.dates {
                let goes =
                    |slot: &&DateTime<Utc>| is_moved && !(stays(slot) && deleted.contains(*slot));
                dropped.extend(cancelled.iter().filter(goes));
            }
            // A deletion that comes to where a changed date stays would take that away.
            deleted.retain(|slot| {
                lost.contains(slot) || !slots.clone().any(|changed| changed == *slot)
            });
        }
        let write = DeviceEventWrite {
            of: Some(of),
            calendar_id: event.calendar_id.clone(),
            title: event.title.clone(),
            description: event.description.clone(),
            location: event.location.clone(),
            start: is_moved.then(|| event.start.to_rfc3339()),
            end: is_moved.then(|| event.end.to_rfc3339()),
            all_day: is_moved.then_some(event.all_day),
            tzid,
            end_tzid,
            repeat,
            dropped: dropped.into_iter().map(instant).collect(),
        };
        Ok(Change { write, deleted })
    }
}

/// Refused where a write of `event` takes `lost` dates that were changed on their own, and
/// nobody agreed to that.
fn may_lose(event: &Event, rewrite: SeriesRewrite, lost: usize) -> Result<()> {
    if lost == 0 || event.accepts_exception_loss || event.truncate_tail_overrides {
        return Ok(());
    }
    let loss = SeriesLoss::new(rewrite, lost, 0);
    Err(Error::exceptions_would_be_lost(ErrorClass::Forbidden, loss))
}

/// What a write has to know of the device.
struct Device<'a> {
    zone: &'a str,
    zones: Option<Arc<PlatformZones>>,
}

impl DeviceAdapter {
    fn stood(&self, calendar_id: &str, series: &str, zone: &str) -> Result<Stood> {
        Stood::read(&self.provider.get_series(calendar_id, series)?, zone)
    }

    fn delete_date(&self, series: &str, slot: DateTime<Utc>) -> Result<()> {
        let date = Reference::Date {
            series: series.to_owned(),
            slot: instant(slot),
        };
        self.provider.delete_event(&to_json(&date)?)
    }

    /// Every row of the series `master`.
    pub(crate) fn series_rows(&self, master: &Event) -> Result<Vec<Event>> {
        let Reference::Series { series } = Reference::of(&master.id)? else {
            return Ok(vec![master.clone()]);
        };
        let zone = self.provider.zone();
        Ok(self.stood(&master.calendar_id, &series, &zone)?.rows())
    }

    pub(crate) fn create(&self, calendar_id: &str, event: NewEvent) -> Result<Event> {
        let zone = self.provider.zone();
        let mut write = event_write_create(calendar_id, &event, self.platform_zones().as_deref());
        let whole = event.recurrence.as_ref().map(|repeat| Series {
            start: event.start,
            rrule: repeat.rrule.as_str(),
            exceptions: &[],
            all_day: event.all_day,
            tzid: event.tzid.as_deref(),
        });
        let whole = whole.filter(|it| !it.rrule.trim().is_empty());
        if let Some(series) = &whole {
            write.repeat = Some(RepeatChange::to(series, &zone)?);
        }
        let json = self.provider.create_event(calendar_id, &to_json(&write)?)?;
        let created = answered(&json, &zone)?;
        report_unkept(&write, event.start, event.end, &created);
        let (Some(whole), Some(repeat)) = (whole, &event.recurrence) else {
            return Ok(created);
        };
        let device = device_zone(Some(&zone));
        let named = |slot: &DateTime<Utc>| stands_at(&whole, device, *slot);
        let deleted: Vec<_> = repeat.exceptions.iter().filter_map(named).collect();
        if let Err(err) = self.delete_dates(&created, &deleted) {
            tracing::warn!(%err, "a new series of this device cannot keep what is deleted of it");
            let taken_back = self
                .provider
                .delete_event(&to_json(&Reference::of(&created.id)?)?);
            return Err(match taken_back {
                Ok(()) => Error::deletions_not_kept("device", false, None),
                Err(_) => Error::created_may_stand("device", false, None),
            });
        }
        Ok(created)
    }

    fn delete_dates(&self, of: &Event, slots: &[DateTime<Utc>]) -> Result<()> {
        if slots.is_empty() {
            return Ok(());
        }
        let Reference::Series { series } = Reference::of(&of.id)? else {
            return Err(Error::internal("the device stored no series"));
        };
        slots
            .iter()
            .try_for_each(|slot| self.delete_date(&series, *slot))
    }

    pub(crate) fn update(&self, event: &Event) -> Result<Event> {
        let zone = self.provider.zone();
        let of = Reference::of(&event.id)?;
        if let Reference::Series { series } = &of {
            let series = series.clone();
            return self.update_series(&series, of, event, &zone);
        }
        // Asked only where an edge is respelled: an update that sends its
        // zones as read needs no listing (3a).
        let zones = match event.zone_changed || event.end_zone_changed {
            true => self.platform_zones(),
            false => None,
        };
        let mut write = event_write_update(event, of, zones.as_deref());
        if let Some(series) = rule_of(event) {
            if matches!(write.of, Some(Reference::Date { .. })) {
                let why = "device-date-repeats";
                let refusal = WriteRefusal::OccurrenceNotWritable;
                return Err(Error::refused(ErrorClass::Unsupported, refusal, why));
            }
            write.repeat = Some(RepeatChange::to(&series, &zone)?);
        }
        let json = self.provider.update_event(&to_json(&write)?)?;
        let updated = answered(&json, &zone)?;
        report_unkept(&write, event.start, event.end, &updated);
        Ok(updated)
    }

    fn update_series(
        &self,
        series: &str,
        of: Reference,
        event: &Event,
        zone: &str,
    ) -> Result<Event> {
        let stood = self.stood(&event.calendar_id, series, zone)?;
        if let Some(from) = stood.cut_from(event, zone) {
            let slots = stood.changed.iter().filter_map(slot_of);
            let lost = slots.filter(|slot| *slot >= from).count();
            may_lose(event, SeriesRewrite::Pattern, lost)?;
            let rest = Reference::Following {
                series: series.to_owned(),
                slot: instant(from),
                following: true,
            };
            self.provider.delete_event(&to_json(&rest)?)?;
            let rule = event.recurrence.as_ref().map(|it| it.rrule.clone());
            return Ok(Event {
                recurrence: rule.map(|rule| EventRecurrence {
                    dates_are_rows: true,
                    ..EventRecurrence::new(rule, Vec::new())
                }),
                ..stood.event
            });
        }
        let device = Device {
            zone,
            zones: self.platform_zones(),
        };
        let Change { write, deleted } = stood.change(of, event, &device)?;
        let json = self.provider.update_event(&to_json(&write)?)?;
        let mut updated = answered(&json, zone)?;
        if write.start.is_some() {
            report_unkept(&write, event.start, event.end, &updated);
        }
        if !deleted.is_empty() {
            updated.deletions_not_restored = self.delete_again(&updated, deleted, zone);
        }
        Ok(updated)
    }

    /// Deletes what a write of the series `event` brought back of its `deleted` dates, and
    /// says which stand again.
    fn delete_again(
        &self,
        event: &Event,
        deleted: Vec<DateTime<Utc>>,
        zone: &str,
    ) -> Vec<DateTime<Utc>> {
        let Ok(Reference::Series { series }) = Reference::of(&event.id) else {
            return Vec::new();
        };
        let stood = match self.stood(&event.calendar_id, &series, zone) {
            Ok(stood) => Some(stood),
            Err(err) => {
                tracing::warn!(%err, "a series of this device could not be read after its change");
                None
            }
        };
        let device = device_zone(Some(zone));
        let may_stand = |slot: &DateTime<Utc>| {
            let stood = stood.as_ref();
            stood.is_none_or(|stood| stood.may_have(*slot, device))
        };
        let stands_again = |slot: &DateTime<Utc>| {
            let deletion = self.delete_date(&series, *slot);
            if let Err(err) = &deletion {
                tracing::warn!(%err, "a deleted date of a series of this device stands again");
            }
            deletion.is_err()
        };
        let back = deleted.into_iter().filter(may_stand);
        back.filter(stands_again).collect()
    }
}

#[cfg(test)]
#[path = "series_tests.rs"]
mod tests;
