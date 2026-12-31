//! The time zones a calendar body defines itself (`VTIMEZONE`, RFC 5545
//! §3.6.5), for a `TZID` neither tzdata nor the Windows table knows.
//!
//! A `TZID` is usually a tzdata name (Apple, Google, Nextcloud) or a Windows id
//! (Outlook, Teams, Exchange): both resolve without the body
//! (`cal_core::windows_zone`). A file may also name a zone of its own —
//! Outlook's "Customized Time Zone", a server's private label — and then only
//! its `VTIMEZONE` says what clock it runs. This reads that definition, enough
//! for the shapes calendars write: observances with a `DTSTART`, the offsets
//! before and after, and a yearly rule on the nth weekday of a month or a list
//! of `RDATE`s. Anything else in a definition is ignored, and a zone it cannot
//! read stays unresolved, as before.
//!
//! Such a zone is named by the tzdata zone that runs its clock, the device's
//! zone first (decision F5 of DESIGN-event-time-zone.md, as Exchange names a
//! zone it defines in full, 232/279): [`ZoneDefinitions::zone_with_clock`]. A
//! series then repeats on a clock the expander knows, and a save writes a
//! zone every reader knows instead of UTC.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use cal_core::Clock as _;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc, Weekday};

use crate::ical_raw::all_lines;

/// The reading rule's version, in every CalDAV events token
/// ([`zone_reading`]). Bump it whenever the shared reader turns the same body
/// into other cached events without the core's zone table changing: a zone
/// only a body defines gets another name, a block reads zones it did not, an
/// event's start or end reads differently. Every CalDAV calendar is then read
/// again; an iCal feed reads its body on every fetch and needs nothing.
///
/// 1: decision F5. A zone only a body defines is named by its clock, the
/// device's zone first. Before, it kept its own name, which no expansion
/// knew, and a save wrote its edges in UTC.
/// 2: step 4c (DESIGN-event-time-zone.md, T9). A changed occurrence (a
/// RECURRENCE-ID block) reads the zones of its own DTSTART and DTEND. Before,
/// it read none.
/// 3: step L1 (DESIGN-event-time-zone.md, "Nach Stufe 3"). An event that
/// gives its length as `DURATION` instead of DTEND lasts it. Before, one with
/// a time ended at its start, and a save from such a cached row wrote that to
/// the server.
/// 4: step L2. A definition's rule ends at its UTC `UNTIL`, an ended rule's
/// last onset counts years later too, and a wall time a change skips reads
/// with the offset before it (RFC 5545 §3.3.5). Before, a zone east of UTC
/// lost the last change before an `UNTIL`, an ended rule fell back to its
/// first onset, and a skipped time read an hour early.
/// 5: an all-day edge on a day without a midnight reads that day's first
/// time, and a day without an end lasts to the next midnight. Before, the
/// first read midnight UTC — the day before, west of it —, the second 24 hours
/// on, and a changed occurrence cached so was not found on the server.
pub const READING_RULE: u32 = 5;

/// What CalDAV's cached events depend on besides the body: the core's zone
/// table and the first day its clocks are compared from (they name a zone
/// only a body defines), and [`READING_RULE`] (every other change in how the
/// shared reader reads a body). Not the tzdata release, unlike Exchange's
/// translation: a CalDAV account reads every calendar from the server again
/// when this changes, and would after every update that brings a new release.
pub fn zone_reading() -> String {
    let (y, m, d) = cal_core::windows_zone::CLOCKS_COMPARED_FROM;
    format!(
        "{}.{y:04}{m:02}{d:02}.{READING_RULE}",
        cal_core::windows_zone::TABLE_ID
    )
}

/// The device's zone in tzdata's canonical spelling, `None` where the system
/// does not say or names a zone tzdata does not know. The canonical spelling
/// is the one [`cal_core::zone_with_clock`] compares, so a link and its
/// target give the same CalDAV token.
///
/// The one place that asks. `chrono::Local` follows `TZ` before the system on
/// Unix, so the name does too: a day would be read on one clock and named
/// after another otherwise.
pub fn device_zone() -> Option<&'static str> {
    #[cfg(unix)]
    if let Some(set) = std::env::var_os("TZ") {
        return zone_set(set.to_str()?);
    }
    let name = iana_time_zone::get_timezone().ok()?;
    cal_core::canonical_zone(name.trim())
}

/// The zone the variable `TZ` names, as `chrono` reads it: UTC where it is
/// empty, `None` where it is a rule or a file instead of a name.
#[cfg_attr(not(unix), allow(dead_code))]
fn zone_set(tz: &str) -> Option<&'static str> {
    let name = tz.strip_prefix(':').unwrap_or(tz);
    cal_core::canonical_zone(if name.is_empty() { "UTC" } else { name })
}

/// The zones one body defines, by `TZID`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZoneDefinitions {
    zones: HashMap<String, Vec<Observance>>,
    /// The zones with an observance that could not be read. They resolve by
    /// what was read, as before, but are not named: their clock would be the
    /// part that is left, not the zone's.
    partial: HashSet<String>,
}

/// Why [`ZoneDefinitions::wall_alone`] gives no wall time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallRefusal {
    /// The zone is not defined here, or lost an observance on the way in.
    Undefined,
    /// The wall time names another instant too (the hour a change repeats).
    NotAlone,
}

/// One `STANDARD` or `DAYLIGHT` block: from each onset on, the clock runs at
/// `offset_to`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Observance {
    /// The first onset, in the local time before it.
    start: NaiveDateTime,
    offset_from: i64,
    offset_to: i64,
    rule: Option<YearlyRule>,
    rdates: Vec<NaiveDateTime>,
}

/// `FREQ=YEARLY;BYMONTH=m;BYDAY=nWD`, optionally bounded by `UNTIL`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct YearlyRule {
    month: u32,
    weekday: Weekday,
    /// 1 to 5 from the start of the month, -1 to -5 from its end.
    nth: i64,
    /// The last onset the rule may give, on the clock its onsets are written
    /// on: the one before them ([`Draft::finish`] moves a UTC `UNTIL` there).
    until: Option<NaiveDateTime>,
}

/// A rule's `UNTIL` as written: RFC 5545 §3.6.5 has it in UTC in a zone
/// definition; a date, or a time without the `Z`, is taken as a wall time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Until {
    Utc(NaiveDateTime),
    Wall(NaiveDateTime),
}

impl ZoneDefinitions {
    /// The `VTIMEZONE`s of `body`. A definition without a `TZID`, or without
    /// an observance it can read, is left out; one that lost an observance is
    /// kept, and marked so it is not named.
    pub fn from_body(body: &str) -> Self {
        let mut zones = HashMap::new();
        let mut partial = HashSet::new();
        let mut tzid: Option<String> = None;
        let mut observances: Vec<Observance> = Vec::new();
        let mut lost = false;
        let mut current: Option<Draft> = None;
        let mut in_zone = false;
        for (name, params, value) in all_lines(body) {
            match name.as_str() {
                "BEGIN" if value.eq_ignore_ascii_case("VTIMEZONE") => {
                    in_zone = true;
                    tzid = None;
                    observances.clear();
                    lost = false;
                }
                "BEGIN"
                    if in_zone
                        && (value.eq_ignore_ascii_case("STANDARD")
                            || value.eq_ignore_ascii_case("DAYLIGHT")) =>
                {
                    current = Some(Draft::default());
                }
                "END"
                    if in_zone
                        && (value.eq_ignore_ascii_case("STANDARD")
                            || value.eq_ignore_ascii_case("DAYLIGHT")) =>
                {
                    match current.take().and_then(Draft::finish) {
                        Some(observance) => observances.push(observance),
                        None => lost = true,
                    }
                }
                "END" if value.eq_ignore_ascii_case("VTIMEZONE") => {
                    if let Some(id) = tzid.take() {
                        if !observances.is_empty() {
                            if lost {
                                partial.insert(id.clone());
                            }
                            zones.insert(id, std::mem::take(&mut observances));
                        }
                    }
                    in_zone = false;
                }
                _ if !in_zone => {}
                "TZID" if current.is_none() => tzid = Some(value.trim().to_string()),
                _ => {
                    if let Some(draft) = current.as_mut() {
                        draft.take(&name, &params, &value);
                    }
                }
            }
        }
        Self { zones, partial }
    }

    /// Whether `tzid` is defined here.
    #[cfg(test)]
    pub fn defines(&self, tzid: &str) -> bool {
        self.zones.contains_key(tzid)
    }

    /// The `TZID` of every zone defined here.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.zones.keys().map(String::as_str)
    }

    /// The instant the wall-clock time `local` names in the zone `tzid`, by
    /// its definition here. `None` when the body does not define it.
    pub fn resolve(&self, tzid: &str, local: NaiveDateTime) -> Option<DateTime<Utc>> {
        let observances = self.zones.get(tzid)?;
        // The latest onset at or before `local` decides the clock.
        let mut best: Option<(NaiveDateTime, &Observance)> = None;
        for observance in observances {
            for onset in observance.onsets_through(local) {
                if best.is_none_or(|(at, _)| onset > at) {
                    best = Some((onset, observance));
                }
            }
        }
        let offset = match best {
            // A wall time the change skips reads with the offset before it
            // (RFC 5545 §3.3.5, as the core's `WallPolicy::Rfc5545`): 02:30
            // on the morning Berlin skips to 03:00 is 03:30 summer time.
            Some((onset, observance))
                if local - onset
                    < Duration::seconds(observance.offset_to - observance.offset_from) =>
            {
                observance.offset_from
            }
            Some((_, observance)) => observance.offset_to,
            // Before every onset: the clock the earliest one changes from.
            None => observances.iter().min_by_key(|o| o.start)?.offset_from,
        };
        Some(Utc.from_utc_datetime(&(local - Duration::seconds(offset))))
    }

    /// The wall time `instant` shows in the zone `tzid` by its definition
    /// here, where that wall time names `instant` alone: what a
    /// `RECURRENCE-ID` in that zone says for a slot (step L3). Refused for a
    /// zone not defined here or defined only in part, and in the hour a
    /// change repeats, whose wall time names two instants (as the core's
    /// `WallPolicy::Strict` refuses it for a tzdata zone).
    pub fn wall_alone(
        &self,
        tzid: &str,
        instant: DateTime<Utc>,
    ) -> Result<NaiveDateTime, WallRefusal> {
        if self.partial.contains(tzid) {
            return Err(WallRefusal::Undefined);
        }
        let observances = self.zones.get(tzid).ok_or(WallRefusal::Undefined)?;
        let clock = DefinedClock(observances);
        let offset = clock.offset_at(instant).ok_or(WallRefusal::Undefined)?;
        let wall = instant
            .naive_utc()
            .checked_add_signed(Duration::seconds(offset.into()))
            .ok_or(WallRefusal::Undefined)?;
        // Every offset the definition knows that reads `wall` as an instant
        // the clock really shows it at.
        let mut offsets: Vec<i64> = observances
            .iter()
            .flat_map(|o| [o.offset_from, o.offset_to])
            .collect();
        offsets.sort_unstable();
        offsets.dedup();
        let readings = offsets
            .iter()
            .filter(|&&o| {
                let at = Utc.from_utc_datetime(&(wall - Duration::seconds(o)));
                clock.offset_at(at).map(i64::from) == Some(o)
            })
            .count();
        if readings == 1 && self.resolve(tzid, wall) == Some(instant) {
            Ok(wall)
        } else {
            Err(WallRefusal::NotAlone)
        }
    }

    /// Which tzdata zone runs the clock `tzid` is defined with here, for an
    /// event first starting at `first_start`, by the core's rule
    /// ([`cal_core::zone_with_clock`]: UTC, then `device`, then the Windows
    /// ids' zones, then every listed zone). `None` when `tzid` is not defined
    /// here, or lost an observance.
    ///
    /// Remembered per definition, first start and device zone, as Exchange
    /// remembers its definitions (`read_series_definition`): a refresh reads
    /// one zone for many events, and the comparison walks five years of days
    /// for each zone it tries.
    pub fn zone_with_clock(
        &self,
        tzid: &str,
        first_start: DateTime<Utc>,
        device: Option<&str>,
    ) -> Option<cal_core::ClockMatch> {
        type Key = (Vec<Observance>, DateTime<Utc>, Option<String>);
        static NAMED: OnceLock<Mutex<HashMap<Key, cal_core::ClockMatch>>> = OnceLock::new();
        if self.partial.contains(tzid) {
            return None;
        }
        let observances = self.zones.get(tzid)?;
        let key = (observances.clone(), first_start, device.map(str::to_string));
        let named = NAMED.get_or_init(Default::default);
        if let Some(known) = named.lock().ok().and_then(|known| known.get(&key).copied()) {
            return Some(known);
        }
        let answer = cal_core::zone_with_clock(&DefinedClock(observances), first_start, device);
        if let Ok(mut known) = named.lock() {
            known.insert(key, answer);
        }
        Some(answer)
    }

    /// Whether a series whose start is the wall time `first_wall` on the zone
    /// `tzid` defines here has an occurrence at `slot` both as Aperio expands
    /// it and as a reader without tzdata does. Aperio repeats the series on
    /// the clock its reader names for the definition ([`Self::zone_with_clock`]
    /// with `device`, as the readers pass it: a tzdata zone, or UTC where none
    /// runs it, decision F5), from the wall time that clock shows at the
    /// first start; such a reader repeats it on the definition, from
    /// `first_wall`. Both give the same wall times only where they start from
    /// the same one, and a slot is the same occurrence only where both clocks
    /// show it the same wall time. So a start Aperio's clock shows as another
    /// wall time is refused, such as one in the hour that clock's spring
    /// change skips (Aperio reads it an hour on), and so is any start on a
    /// definition no zone runs that is not on UTC: Aperio repeats that one on
    /// UTC's days, and a rule by weekday or date would fall a day apart.
    ///
    /// In the day after Aperio's clock moved forward, a slot may be a wall
    /// time that change skipped, read on by as much as the clock moved (an
    /// hour mostly, half an hour on Lord Howe); a reader without tzdata reads
    /// it on the definition, which agrees only where the definition moved
    /// within that span before the slot too. So there both clocks must also
    /// show the instant that span before the slot alike (round 3 of L3). A
    /// definition that moved at another instant that day is refused there
    /// even for a slot that was no skipped wall time; that costs a rare
    /// refusal, never a wrong line. `false` where `tzid` is not defined
    /// here, or lost an observance.
    pub fn expands_alike(
        &self,
        tzid: &str,
        first_wall: NaiveDateTime,
        slot: DateTime<Utc>,
        device: Option<&str>,
    ) -> bool {
        let Some(first) = self.resolve(tzid, first_wall) else {
            return false;
        };
        let Some(named) = self.zone_with_clock(tzid, first, device) else {
            return false;
        };
        let Some(observances) = self.zones.get(tzid) else {
            return false;
        };
        let defined = DefinedClock(observances);
        let aperio = |at: DateTime<Utc>| match named {
            cal_core::ClockMatch::Zone(zone) => {
                cal_core::zone_of(zone).map(|tz| tz.offset_at(at).local_minus_utc())
            }
            cal_core::ClockMatch::Utc | cal_core::ClockMatch::NoZone => Some(0),
        };
        let starts_alike = aperio(first).and_then(|offset| {
            first
                .naive_utc()
                .checked_add_signed(Duration::seconds(i64::from(offset)))
        }) == Some(first_wall);
        let alike_at = |at: DateTime<Utc>| {
            defined.offset_at(at).is_some() && defined.offset_at(at) == aperio(at)
        };
        // How far Aperio's clock moved forward in the day before the slot.
        let moved = slot
            .checked_sub_signed(Duration::days(1))
            .and_then(|day_before| Some(aperio(slot)? - aperio(day_before)?));
        let crossed_alike = match moved {
            Some(forward) if forward > 0 => slot
                .checked_sub_signed(Duration::seconds(i64::from(forward)))
                .is_some_and(alike_at),
            Some(_) => true,
            None => false,
        };
        starts_alike && alike_at(slot) && crossed_alike
    }
}

/// One defined zone as a [`cal_core::Clock`]: the offset in force at an
/// instant, from the same onsets [`ZoneDefinitions::resolve`] reads.
struct DefinedClock<'a>(&'a [Observance]);

impl cal_core::Clock for DefinedClock<'_> {
    fn offset_at(&self, at: DateTime<Utc>) -> Option<i32> {
        // An onset is a wall time on the clock before it, so it falls at that
        // time less the offset it changes from. The latest onset at or before
        // `at` decides the clock.
        let mut best: Option<(NaiveDateTime, i64)> = None;
        for observance in self.0 {
            let shift = Duration::seconds(observance.offset_from);
            for onset in observance.onsets_through(at.naive_utc() + shift) {
                let falls = onset - shift;
                if best.is_none_or(|(when, _)| falls > when) {
                    best = Some((falls, observance.offset_to));
                }
            }
        }
        // Before every onset: the clock the earliest one changes from.
        let offset = match best {
            Some((_, offset)) => offset,
            None => self.0.iter().min_by_key(|o| o.start)?.offset_from,
        };
        i32::try_from(offset).ok()
    }
}

impl Observance {
    /// Every onset at or before `local` that can be the latest: the first,
    /// the dates, and the rule's in the year of `local` or of its `UNTIL`,
    /// whichever is earlier, and the year before. A rule that ended years
    /// before `local` still gives its last onset.
    fn onsets_through(&self, local: NaiveDateTime) -> Vec<NaiveDateTime> {
        let mut onsets = Vec::new();
        if self.start <= local {
            onsets.push(self.start);
        }
        onsets.extend(self.rdates.iter().copied().filter(|d| *d <= local));
        if let Some(rule) = &self.rule {
            let bound = rule.until.map_or(local, |until| until.min(local));
            for year in [bound.year() - 1, bound.year()] {
                let Some(day) = rule.day_in(year) else {
                    continue;
                };
                let onset = day.and_time(self.start.time());
                if onset >= self.start && onset <= bound {
                    onsets.push(onset);
                }
            }
        }
        onsets
    }
}

impl YearlyRule {
    /// The rule's day in `year`.
    fn day_in(&self, year: i32) -> Option<NaiveDate> {
        if self.nth > 0 {
            NaiveDate::from_weekday_of_month_opt(year, self.month, self.weekday, self.nth as u8)
        } else {
            let first_of_next = if self.month == 12 {
                NaiveDate::from_ymd_opt(year + 1, 1, 1)?
            } else {
                NaiveDate::from_ymd_opt(year, self.month + 1, 1)?
            };
            let last = first_of_next.pred_opt()?;
            let back = (7 + last.weekday().num_days_from_monday() as i64
                - self.weekday.num_days_from_monday() as i64)
                % 7;
            let day = last - Duration::days(back + 7 * (-self.nth - 1));
            (day.month() == self.month).then_some(day)
        }
    }
}

/// An observance as its lines arrive.
#[derive(Default)]
struct Draft {
    start: Option<NaiveDateTime>,
    offset_from: Option<i64>,
    offset_to: Option<i64>,
    rule: Option<(YearlyRule, Option<Until>)>,
    unreadable_rule: bool,
    rdates: Vec<NaiveDateTime>,
}

impl Draft {
    fn take(&mut self, name: &str, _params: &[(String, String)], value: &str) {
        match name {
            "DTSTART" => self.start = local_time(value),
            "TZOFFSETFROM" => self.offset_from = offset_seconds(value),
            "TZOFFSETTO" => self.offset_to = offset_seconds(value),
            "RRULE" => match yearly_rule(value) {
                Some(rule) => self.rule = Some(rule),
                None => self.unreadable_rule = true,
            },
            "RDATE" => self
                .rdates
                .extend(value.split(',').filter_map(|v| local_time(v.trim()))),
            _ => {}
        }
    }

    /// The observance, when every part it needs was read. A rule it cannot
    /// read would place the onsets wrong, so the observance goes with it. A
    /// UTC `UNTIL` moves onto the clock before the onsets, where they are
    /// written: Berlin's last change at 02:00 with `UNTIL=…T010000Z` is
    /// still one.
    fn finish(self) -> Option<Observance> {
        if self.unreadable_rule {
            return None;
        }
        let offset_from = self.offset_from?;
        let rule = match self.rule {
            Some((mut rule, until)) => {
                rule.until = match until {
                    Some(Until::Utc(at)) => {
                        Some(at.checked_add_signed(Duration::try_seconds(offset_from)?)?)
                    }
                    Some(Until::Wall(at)) => Some(at),
                    None => None,
                };
                Some(rule)
            }
            None => None,
        };
        Some(Observance {
            start: self.start?,
            offset_from,
            offset_to: self.offset_to?,
            rule,
            rdates: self.rdates,
        })
    }
}

/// A local date-time, `YYYYMMDDTHHMMSS` (a trailing `Z` is read as local too:
/// some writers put one there by mistake).
fn local_time(value: &str) -> Option<NaiveDateTime> {
    let value = value.trim().trim_end_matches(['Z', 'z']);
    NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%S").ok()
}

/// `+0100`, `-0530`, `+053000` in seconds east of UTC.
fn offset_seconds(value: &str) -> Option<i64> {
    let value = value.trim();
    let (sign, digits) = match value.as_bytes().first()? {
        b'+' => (1, &value[1..]),
        b'-' => (-1, &value[1..]),
        _ => return None,
    };
    if !(digits.len() == 4 || digits.len() == 6) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours: i64 = digits[0..2].parse().ok()?;
    let minutes: i64 = digits[2..4].parse().ok()?;
    let seconds: i64 = if digits.len() == 6 {
        digits[4..6].parse().ok()?
    } else {
        0
    };
    Some(sign * (hours * 3600 + minutes * 60 + seconds))
}

/// A yearly rule on the nth weekday of one month — the only shape zone
/// definitions use in practice — and its `UNTIL` as written. `None` for any
/// other.
fn yearly_rule(value: &str) -> Option<(YearlyRule, Option<Until>)> {
    let mut freq_yearly = false;
    let mut month = None;
    let mut by_day = None;
    let mut until = None;
    for part in value.split(';') {
        let (key, val) = part.split_once('=')?;
        match key.trim().to_ascii_uppercase().as_str() {
            "FREQ" => freq_yearly = val.trim().eq_ignore_ascii_case("YEARLY"),
            "BYMONTH" => {
                month = val
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|m| (1..=12).contains(m))
            }
            "BYDAY" => by_day = nth_weekday(val.trim()),
            "UNTIL" => {
                let val = val.trim();
                let in_utc = val.ends_with(['Z', 'z']);
                until = local_time(val)
                    .map(|at| {
                        if in_utc {
                            Until::Utc(at)
                        } else {
                            Until::Wall(at)
                        }
                    })
                    .or_else(|| {
                        NaiveDate::parse_from_str(val, "%Y%m%d")
                            .ok()
                            .and_then(|d| d.and_hms_opt(23, 59, 59))
                            .map(Until::Wall)
                    })
            }
            "INTERVAL" if val.trim() != "1" => return None,
            "INTERVAL" | "WKST" => {}
            _ => return None,
        }
    }
    let (nth, weekday) = by_day?;
    let rule = YearlyRule {
        month: month?,
        weekday,
        nth,
        until: None,
    };
    freq_yearly.then_some((rule, until))
}

/// `-1SU`, `2SU`, `+1MO`.
fn nth_weekday(value: &str) -> Option<(i64, Weekday)> {
    if value.len() < 3 {
        return None;
    }
    let (count, day) = value.split_at(value.len() - 2);
    let nth: i64 = count.trim_start_matches('+').parse().ok()?;
    if nth == 0 || nth.abs() > 5 {
        return None;
    }
    let weekday = match day.to_ascii_uppercase().as_str() {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    };
    Some((nth, weekday))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cal_core::{Clock, ClockMatch};

    /// What Outlook writes for a zone it has no id for: Berlin's clock under
    /// a name of its own.
    const CUSTOM: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VTIMEZONE\r\nTZID:Customized Time Zone\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\n\
END:VTIMEZONE\r\nEND:VCALENDAR\r\n";

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()
    }

    fn utc(text: &str) -> DateTime<Utc> {
        Utc.from_utc_datetime(&at(text))
    }

    #[test]
    fn a_zone_that_was_set_is_named_as_its_clock_runs() {
        assert_eq!(zone_set("Europe/Berlin"), Some("Europe/Berlin"));
        assert_eq!(zone_set(":US/Pacific"), Some("America/Los_Angeles"));
        assert_eq!(zone_set(""), Some("Etc/UTC"));
        // The clock runs by these, but nothing says which zone that is.
        assert_eq!(zone_set("CET-1CEST,M3.5.0,M10.5.0/3"), None);
        assert_eq!(zone_set(":/etc/localtime"), None);
    }

    /// The reading this build mints names rule 5, which reads an all-day edge
    /// on a day without a midnight, and a date without an end, as the days
    /// they are: a token minted under rule 4 (L2) reads its calendar again.
    #[test]
    fn the_reading_names_rule_five() {
        assert_eq!(READING_RULE, 5);
        assert!(zone_reading().ends_with(".5"), "{}", zone_reading());
    }

    /// A wall time the spring change skips reads with the offset before it
    /// (RFC 5545 §3.3.5): 02:30 on 29 March 2026 is 03:30 summer time, 01:30
    /// UTC. Before, it read with the offset after, an hour early. A time the
    /// autumn change repeats still reads as its first pass.
    #[test]
    fn a_skipped_time_reads_with_the_offset_before_the_change() {
        let zones = ZoneDefinitions::from_body(CUSTOM);
        let read = |text| zones.resolve("Customized Time Zone", at(text));
        assert_eq!(read("2026-03-29 02:00"), Some(utc("2026-03-29 01:00")));
        assert_eq!(read("2026-03-29 02:30"), Some(utc("2026-03-29 01:30")));
        assert_eq!(read("2026-03-29 03:00"), Some(utc("2026-03-29 01:00")));
        assert_eq!(read("2026-03-29 01:59"), Some(utc("2026-03-29 00:59")));
        assert_eq!(read("2026-10-25 02:30"), Some(utc("2026-10-25 00:30")));
    }

    /// A zone that keeps winter time after October 2026: both rules end with
    /// a UTC `UNTIL` at their last change (RFC 5545 §3.6.5). Each `UNTIL` is
    /// read on the clock the onsets are written on, so the last change of
    /// each still counts; before, a zone east of UTC lost it. Years after the
    /// rules ended, the last change still decides; before, the first onset
    /// did, and the clock read summer time for good.
    #[test]
    fn a_rule_ends_at_its_utc_until_and_keeps_its_last_change() {
        let body = "BEGIN:VTIMEZONE\r\nTZID:Ended\r\n\
BEGIN:STANDARD\r\nDTSTART:19801026T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10;UNTIL=20261025T010000Z\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:19810329T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3;UNTIL=20260329T010000Z\r\nEND:DAYLIGHT\r\n\
END:VTIMEZONE\r\n";
        let zones = ZoneDefinitions::from_body(body);
        let read = |text| zones.resolve("Ended", at(text));
        // The last spring change, 29 March 2026 at 02:00 (01:00 UTC).
        assert_eq!(read("2026-07-01 10:00"), Some(utc("2026-07-01 08:00")));
        // The last autumn change, 25 October 2026 at 03:00 (01:00 UTC).
        assert_eq!(read("2026-10-25 04:00"), Some(utc("2026-10-25 03:00")));
        assert_eq!(read("2026-11-16 10:00"), Some(utc("2026-11-16 09:00")));
        // Winter time for good.
        assert_eq!(read("2027-07-01 10:00"), Some(utc("2027-07-01 09:00")));
        assert_eq!(read("2030-07-01 10:00"), Some(utc("2030-07-01 09:00")));
        let ended = clock(&zones, "Ended");
        assert_eq!(ended.offset_at(utc("2026-07-01 08:00")), Some(7200));
        assert_eq!(ended.offset_at(utc("2026-10-25 01:30")), Some(3600));
        assert_eq!(ended.offset_at(utc("2030-07-01 09:00")), Some(3600));
    }

    /// The wall time an instant shows in a defined zone, where it names that
    /// instant alone (L3): not in the hour the autumn change repeats, not
    /// for a zone not defined or defined only in part.
    #[test]
    fn a_wall_time_alone_names_one_instant() {
        let zones = ZoneDefinitions::from_body(CUSTOM);
        let wall = |text| zones.wall_alone("Customized Time Zone", utc(text));
        assert_eq!(wall("2026-07-20 07:00"), Ok(at("2026-07-20 09:00")));
        assert_eq!(wall("2026-11-16 08:00"), Ok(at("2026-11-16 09:00")));
        // The spring change: 01:00 UTC is 03:00 summer time, shown once.
        assert_eq!(wall("2026-03-29 01:00"), Ok(at("2026-03-29 03:00")));
        assert_eq!(wall("2026-03-29 00:59"), Ok(at("2026-03-29 01:59")));
        // The autumn change shows 02:00 to 03:00 twice.
        assert_eq!(wall("2026-10-25 00:30"), Err(WallRefusal::NotAlone));
        assert_eq!(wall("2026-10-25 01:30"), Err(WallRefusal::NotAlone));
        assert_eq!(wall("2026-10-25 02:00"), Ok(at("2026-10-25 03:00")));
        assert_eq!(
            zones.wall_alone("Unbekannt", utc("2026-07-20 07:00")),
            Err(WallRefusal::Undefined)
        );
        let partial = ZoneDefinitions::from_body(
            "BEGIN:VTIMEZONE\r\nTZID:Half\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=MONTHLY;BYMONTHDAY=1\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n",
        );
        assert_eq!(
            partial.wall_alone("Half", utc("2026-07-20 07:00")),
            Err(WallRefusal::Undefined)
        );
    }

    /// Where Aperio's expansion and the definition's meet (L3, round 2). A
    /// definition that is Berlin's clock from 2020 on, with no summer time
    /// before, is named Berlin (the comparison starts in October 2026); its
    /// summer slots before 2020 stand an hour from Berlin's and are refused,
    /// its winter slots and those from 2020 meet. A start in the hour the
    /// spring change skips is read an hour on by Aperio and meets nothing.
    #[test]
    fn a_slot_meets_where_both_clocks_show_it_the_same_wall_time() {
        let late = ZoneDefinitions::from_body(
            "BEGIN:VTIMEZONE\r\nTZID:Spät\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:20200329T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n",
        );
        let berlin = Some("Europe/Berlin");
        let first = at("2019-01-07 09:00");
        assert_eq!(
            late.zone_with_clock("Spät", utc("2019-01-07 08:00"), berlin),
            Some(cal_core::ClockMatch::Zone("Europe/Berlin"))
        );
        let meets = |slot| late.expands_alike("Spät", first, utc(slot), berlin);
        assert!(meets("2019-01-14 08:00"));
        assert!(!meets("2019-07-08 07:00"));
        assert!(meets("2021-07-05 07:00"));
        // 02:30 on 29 March 2026 is skipped; Aperio repeats it at 03:30.
        let zones = ZoneDefinitions::from_body(CUSTOM);
        let skipped = at("2026-03-29 02:30");
        assert!(!zones.expands_alike(
            "Customized Time Zone",
            skipped,
            utc("2026-04-01 01:30"),
            berlin
        ));
        assert!(zones.expands_alike(
            "Customized Time Zone",
            at("2026-03-29 09:00"),
            utc("2026-04-01 07:00"),
            berlin
        ));
        assert!(!zones.expands_alike("Unbekannt", first, utc("2019-01-14 08:00"), berlin));
    }

    /// Today's US rules, defined since 1601, are New York's clock from the
    /// comparison on, but New York moved on 2 April 2006 and the definition
    /// on 12 March. Aperio reads that day's skipped 02:30 on New York an hour
    /// on, at 07:30 UTC; a reader without tzdata reads it on the definition,
    /// already on summer time, at 06:30 UTC. Both clocks show 07:30 UTC as
    /// 03:30, yet it is no occurrence on the definition, so it is refused
    /// (round 3 of L3). Where both moved at the same instant, as in 2026,
    /// the skipped wall time names the same instant on both.
    #[test]
    fn a_skipped_wall_time_meets_only_where_both_clocks_moved_then() {
        let zones = ZoneDefinitions::from_body(
            "BEGIN:VTIMEZONE\r\nTZID:Ostküste\r\n\
BEGIN:STANDARD\r\nDTSTART:16011104T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\n\
RRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=11\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010311T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\n\
RRULE:FREQ=YEARLY;BYDAY=2SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n",
        );
        let york = Some("America/New_York");
        assert_eq!(
            zones.zone_with_clock("Ostküste", utc("2006-01-01 07:30"), york),
            Some(cal_core::ClockMatch::Zone("America/New_York"))
        );
        let meets = |first, slot| zones.expands_alike("Ostküste", at(first), utc(slot), york);
        assert!(!meets("2006-01-01 02:30", "2006-04-02 07:30"));
        assert!(meets("2006-01-01 02:30", "2006-01-08 07:30"));
        assert!(meets("2026-01-04 02:30", "2026-03-08 07:30"));
        // Later that day, 10:00 is no skipped wall time, and both clocks have
        // moved an hour before it.
        assert!(meets("2026-01-04 10:00", "2026-03-08 14:00"));
    }

    /// The instant compared is the slot less the change: a definition that
    /// moves at 01:30 instead of 02:00 shows the same offsets as New York at
    /// every full hour, so it is named New York; but on 14 March 2027 the
    /// 02:45 New York skips is no skipped time on it. Aperio reads it at
    /// 07:45 UTC, the definition at 06:45 UTC, where the two clocks part;
    /// the day before, they agree (round 4 of L3).
    #[test]
    fn a_skipped_wall_time_is_compared_the_change_before_the_slot() {
        let zones = ZoneDefinitions::from_body(
            "BEGIN:VTIMEZONE\r\nTZID:Früh\r\n\
BEGIN:STANDARD\r\nDTSTART:16011104T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\n\
RRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=11\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010311T013000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\n\
RRULE:FREQ=YEARLY;BYDAY=2SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n",
        );
        let york = Some("America/New_York");
        assert_eq!(
            zones.zone_with_clock("Früh", utc("2027-01-03 07:45"), york),
            Some(cal_core::ClockMatch::Zone("America/New_York"))
        );
        let first = at("2027-01-03 02:45");
        assert!(zones.expands_alike("Früh", first, utc("2027-01-10 07:45"), york));
        assert!(!zones.expands_alike("Früh", first, utc("2027-03-14 07:45"), york));
    }

    /// The clock Aperio repeats a definition on is the reader's, which tries
    /// the device's zone first: a fixed -06:00 is Mexico City's clock on a
    /// device there, which was on summer time in 2021, and Regina's (first in
    /// the Windows table) without a device, which never is (round 3 of L3).
    #[test]
    fn the_device_names_the_clock_a_slot_is_compared_on() {
        let zones = ZoneDefinitions::from_body(
            "BEGIN:VTIMEZONE\r\nTZID:Fest\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T000000\r\nTZOFFSETFROM:-0600\r\nTZOFFSETTO:-0600\r\n\
END:STANDARD\r\nEND:VTIMEZONE\r\n",
        );
        let first = at("2021-01-04 09:00");
        let summer = utc("2021-07-05 15:00");
        let mexico = Some("America/Mexico_City");
        assert_eq!(
            zones.zone_with_clock("Fest", utc("2021-01-04 15:00"), mexico),
            Some(cal_core::ClockMatch::Zone("America/Mexico_City"))
        );
        assert!(!zones.expands_alike("Fest", first, summer, mexico));
        assert!(zones.expands_alike("Fest", first, summer, None));
    }

    /// An `UNTIL` without the `Z` stays the wall time it names, west of UTC
    /// too: New York's rules end at their last changes, 8 March and 1
    /// November 2026, each written as its wall time, so November is winter
    /// time. Moved by the offset like a UTC one, the November change would be
    /// lost (review round 1 of L2).
    #[test]
    fn a_wall_until_ends_a_rule_at_its_own_wall_time() {
        let body = "BEGIN:VTIMEZONE\r\nTZID:Ost\r\n\
BEGIN:STANDARD\r\nDTSTART:19701101T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\n\
RRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=11;UNTIL=20261101T020000\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:19700308T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\n\
RRULE:FREQ=YEARLY;BYDAY=2SU;BYMONTH=3;UNTIL=20260308T020000\r\nEND:DAYLIGHT\r\n\
END:VTIMEZONE\r\n";
        let zones = ZoneDefinitions::from_body(body);
        let read = |text| zones.resolve("Ost", at(text));
        assert_eq!(read("2026-07-01 10:00"), Some(utc("2026-07-01 14:00")));
        assert_eq!(read("2026-11-16 10:00"), Some(utc("2026-11-16 15:00")));
        assert_eq!(read("2028-07-01 10:00"), Some(utc("2028-07-01 15:00")));
    }

    /// An `UNTIL` without the `Z`, or a date, is a wall time, as before.
    #[test]
    fn an_until_without_utc_is_a_wall_time() {
        let (_, until) =
            yearly_rule("FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10;UNTIL=20261025T030000").unwrap();
        assert_eq!(until, Some(Until::Wall(at("2026-10-25 03:00"))));
        let (_, until) = yearly_rule("FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10;UNTIL=20261025").unwrap();
        assert_eq!(
            until,
            Some(Until::Wall(
                NaiveDate::from_ymd_opt(2026, 10, 25)
                    .unwrap()
                    .and_hms_opt(23, 59, 59)
                    .unwrap()
            ))
        );
        let (_, until) =
            yearly_rule("FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10;UNTIL=20261025T010000Z").unwrap();
        assert_eq!(until, Some(Until::Utc(at("2026-10-25 01:00"))));
    }

    #[test]
    fn a_defined_zone_runs_its_own_clock_through_the_year() {
        let zones = ZoneDefinitions::from_body(CUSTOM);
        assert!(zones.defines("Customized Time Zone"));
        // Winter: +01:00.
        assert_eq!(
            zones.resolve("Customized Time Zone", at("2026-11-16 10:00")),
            Some(utc("2026-11-16 09:00"))
        );
        // Summer: +02:00, from the last Sunday of March 2026 (29th).
        assert_eq!(
            zones.resolve("Customized Time Zone", at("2026-07-01 10:00")),
            Some(utc("2026-07-01 08:00"))
        );
        assert_eq!(
            zones.resolve("Customized Time Zone", at("2026-03-29 03:30")),
            Some(utc("2026-03-29 01:30"))
        );
        assert_eq!(
            zones.resolve("Customized Time Zone", at("2026-03-28 10:00")),
            Some(utc("2026-03-28 09:00"))
        );
        // Back to winter on the last Sunday of October 2026 (25th).
        assert_eq!(
            zones.resolve("Customized Time Zone", at("2026-10-25 04:00")),
            Some(utc("2026-10-25 03:00"))
        );
        // Early January reads the change of the October before.
        assert_eq!(
            zones.resolve("Customized Time Zone", at("2027-01-02 10:00")),
            Some(utc("2027-01-02 09:00"))
        );
        assert_eq!(zones.resolve("Unbekannt", at("2026-11-16 10:00")), None);
    }

    #[test]
    fn a_zone_without_a_rule_and_one_with_dates_resolve_too() {
        let body = "BEGIN:VTIMEZONE\r\nTZID:Fixed\r\n\
BEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:+0530\r\nTZOFFSETTO:+0530\r\nEND:STANDARD\r\n\
END:VTIMEZONE\r\n\
BEGIN:VTIMEZONE\r\nTZID:Dated\r\n\
BEGIN:STANDARD\r\nDTSTART:20261025T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:20260329T020000\r\nRDATE:20270328T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nEND:DAYLIGHT\r\n\
END:VTIMEZONE\r\n";
        let zones = ZoneDefinitions::from_body(body);
        assert_eq!(
            zones.resolve("Fixed", at("2026-11-16 10:00")),
            Some(utc("2026-11-16 04:30"))
        );
        assert_eq!(
            zones.resolve("Dated", at("2026-07-01 10:00")),
            Some(utc("2026-07-01 08:00"))
        );
        assert_eq!(
            zones.resolve("Dated", at("2026-12-01 10:00")),
            Some(utc("2026-12-01 09:00"))
        );
        assert_eq!(
            zones.resolve("Dated", at("2027-04-01 10:00")),
            Some(utc("2027-04-01 08:00"))
        );
        // Before its first onset: the clock the earliest one changes from.
        assert_eq!(
            zones.resolve("Dated", at("2026-01-15 10:00")),
            Some(utc("2026-01-15 09:00"))
        );
    }

    #[test]
    fn a_rule_it_cannot_read_leaves_the_zone_unresolved() {
        let body = "BEGIN:VTIMEZONE\r\nTZID:Odd\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=MONTHLY;BYDAY=-1SU\r\nEND:STANDARD\r\n\
END:VTIMEZONE\r\n";
        assert!(!ZoneDefinitions::from_body(body).defines("Odd"));
    }

    fn clock<'a>(zones: &'a ZoneDefinitions, tzid: &str) -> DefinedClock<'a> {
        DefinedClock(zones.zones.get(tzid).expect("defined"))
    }

    /// A defined clock changes at the instant of each onset, an onset being a
    /// wall time on the clock before it, and runs Berlin's clock through a
    /// whole comparison window (decision F5).
    #[test]
    fn a_defined_clock_changes_at_each_onset() {
        let zones = ZoneDefinitions::from_body(CUSTOM);
        let custom = clock(&zones, "Customized Time Zone");
        // Spring: 02:00 at +01:00 is 01:00 UTC on 29 March 2026.
        assert_eq!(custom.offset_at(utc("2026-03-29 00:59")), Some(3600));
        assert_eq!(custom.offset_at(utc("2026-03-29 01:00")), Some(7200));
        // Autumn: 03:00 at +02:00 is 01:00 UTC on 25 October 2026.
        assert_eq!(custom.offset_at(utc("2026-10-25 00:59")), Some(7200));
        assert_eq!(custom.offset_at(utc("2026-10-25 01:00")), Some(3600));
        let berlin = cal_core::TzClock(cal_core::zone_of("Europe/Berlin").unwrap());
        let window = cal_core::clock_window(utc("2026-01-01 00:00"));
        assert_eq!(
            cal_core::first_clock_difference(&custom, &berlin, window),
            None
        );
    }

    /// A definition without a rule runs one offset; one with dates runs the
    /// clock its onsets give, and the one the earliest changes from before.
    #[test]
    fn a_clock_without_a_rule_and_one_with_dates_read_their_offsets() {
        let body = "BEGIN:VTIMEZONE\r\nTZID:Fixed\r\n\
BEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:+0530\r\nTZOFFSETTO:+0530\r\nEND:STANDARD\r\n\
END:VTIMEZONE\r\n\
BEGIN:VTIMEZONE\r\nTZID:Dated\r\n\
BEGIN:STANDARD\r\nDTSTART:20261025T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:20260329T020000\r\nRDATE:20270328T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nEND:DAYLIGHT\r\n\
END:VTIMEZONE\r\n";
        let zones = ZoneDefinitions::from_body(body);
        let fixed = clock(&zones, "Fixed");
        assert_eq!(fixed.offset_at(utc("1960-01-01 00:00")), Some(19800));
        assert_eq!(fixed.offset_at(utc("2026-11-16 10:00")), Some(19800));
        let dated = clock(&zones, "Dated");
        assert_eq!(dated.offset_at(utc("2026-01-15 10:00")), Some(3600));
        assert_eq!(dated.offset_at(utc("2026-07-01 10:00")), Some(7200));
        assert_eq!(dated.offset_at(utc("2026-12-01 10:00")), Some(3600));
        assert_eq!(dated.offset_at(utc("2027-04-01 10:00")), Some(7200));
        assert_eq!(dated.offset_at(utc("2030-01-01 10:00")), Some(7200));
        // The fixed one runs India's clock; the dated one, on +02:00 for
        // good from 2027 on, runs no zone's clock.
        assert_eq!(
            zones.zone_with_clock("Fixed", utc("2026-07-01 10:00"), Some("Asia/Kolkata")),
            Some(ClockMatch::Zone("Asia/Kolkata"))
        );
        assert_eq!(
            zones.zone_with_clock("Dated", utc("2026-07-01 10:00"), Some("Europe/Berlin")),
            Some(ClockMatch::NoZone)
        );
    }

    /// A defined zone is named by the zone that runs its clock (decision F5,
    /// as Exchange names a zone it defines, 279): the device's own where it
    /// does, Berlin and Paris alike, else the first in the core's order,
    /// Budapest for Windows' "Central Europe". The answer is remembered per
    /// device: Berlin again after Paris is Berlin.
    #[test]
    fn a_defined_zone_is_named_by_its_clock_the_devices_zone_first() {
        let zones = ZoneDefinitions::from_body(CUSTOM);
        let start = utc("2026-07-01 16:00");
        let named = |device| zones.zone_with_clock("Customized Time Zone", start, device);
        let zone = |name| Some(ClockMatch::Zone(name));
        assert_eq!(named(Some("Europe/Berlin")), zone("Europe/Berlin"));
        assert_eq!(named(Some("Europe/Paris")), zone("Europe/Paris"));
        assert_eq!(named(Some("Europe/Berlin")), zone("Europe/Berlin"));
        assert_eq!(named(Some("America/New_York")), zone("Europe/Budapest"));
        assert_eq!(named(None), zone("Europe/Budapest"));
        assert_eq!(zones.zone_with_clock("Unbekannt", start, None), None);

        // The southern summer, from October to April.
        let sydney = "BEGIN:VTIMEZONE\r\nTZID:Eigene Zone\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+1100\r\nTZOFFSETTO:+1000\r\n\
RRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=4\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+1000\r\nTZOFFSETTO:+1100\r\n\
RRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=10\r\nEND:DAYLIGHT\r\n\
END:VTIMEZONE\r\n";
        assert_eq!(
            ZoneDefinitions::from_body(sydney).zone_with_clock(
                "Eigene Zone",
                start,
                Some("Australia/Sydney")
            ),
            zone("Australia/Sydney")
        );
    }

    /// +00:00 throughout is no zone, even where the device's zone runs it; a
    /// clock no zone runs gets no name, and neither does a definition that
    /// lost an observance, whose clock would be the part that is left.
    #[test]
    fn a_utc_clock_is_no_zone_and_an_unknown_or_partial_clock_gets_no_name() {
        let body = "BEGIN:VTIMEZONE\r\nTZID:Null\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T000000\r\nTZOFFSETFROM:+0000\r\nTZOFFSETTO:+0000\r\nEND:STANDARD\r\n\
END:VTIMEZONE\r\n\
BEGIN:VTIMEZONE\r\nTZID:Krumm\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T000000\r\nTZOFFSETFROM:+0317\r\nTZOFFSETTO:+0317\r\nEND:STANDARD\r\n\
END:VTIMEZONE\r\n\
BEGIN:VTIMEZONE\r\nTZID:Halb\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=MONTHLY;BYDAY=-1SU\r\nEND:DAYLIGHT\r\n\
END:VTIMEZONE\r\n";
        let zones = ZoneDefinitions::from_body(body);
        let start = utc("2026-07-01 16:00");
        assert_eq!(
            zones.zone_with_clock("Null", start, Some("Africa/Abidjan")),
            Some(ClockMatch::Utc)
        );
        assert_eq!(
            zones.zone_with_clock("Krumm", start, None),
            Some(ClockMatch::NoZone)
        );
        // The partial zone still resolves by what was read, as before.
        assert!(zones.defines("Halb"));
        assert_eq!(
            zones.zone_with_clock("Halb", start, Some("Europe/Berlin")),
            None
        );
    }

    #[test]
    fn the_nth_weekday_counts_from_either_end_of_the_month() {
        let rule = |nth, month| YearlyRule {
            month,
            weekday: Weekday::Sun,
            nth,
            until: None,
        };
        assert_eq!(
            rule(-1, 3).day_in(2026),
            NaiveDate::from_ymd_opt(2026, 3, 29)
        );
        assert_eq!(rule(2, 3).day_in(2026), NaiveDate::from_ymd_opt(2026, 3, 8));
        assert_eq!(
            rule(1, 11).day_in(2026),
            NaiveDate::from_ymd_opt(2026, 11, 1)
        );
        assert_eq!(
            rule(-1, 12).day_in(2026),
            NaiveDate::from_ymd_opt(2026, 12, 27)
        );
        assert_eq!(rule(-5, 2).day_in(2026), None);
        assert_eq!(offset_seconds("-0530"), Some(-19800));
        assert_eq!(offset_seconds("+053000"), Some(19800));
        assert_eq!(offset_seconds("0100"), None);
    }
}
