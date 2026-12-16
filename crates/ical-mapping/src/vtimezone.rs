//! Minimal `VTIMEZONE` generation for zoned events written to CalDAV.
//!
//! RFC 5545 §3.6.5 requires that any `TZID` a `VEVENT` references is DEFINED by a
//! matching `VTIMEZONE` component in the same `VCALENDAR`. Aperio previously wrote
//! `DTSTART;TZID=<zone>` WITHOUT the `VTIMEZONE` — technically invalid. iCloud
//! tolerates that for open-ended rules but drops the recurrence of a zoned
//! recurring event with a `COUNT` bound (it can't resolve the zone to compute the
//! Nth occurrence), so a "repeat 2×" event silently lost its rule.
//!
//! We emit a `VTIMEZONE` derived from the zone's ACTUAL transitions — not a
//! hand-rolled table — as cal_core::Zone reads them from the tzdata bundled
//! with jiff-tzdb: every change of the total offset, with tzdata's
//! daylight-saving flag and abbreviation for it. A zone whose onsets follow a
//! fixed yearly Gregorian rule (Berlin, New York, Sydney, …) gets the compact
//! DAYLIGHT + STANDARD yearly RRULEs Apple/Thunderbird emit. A zone whose
//! onsets DON'T (Ramadan-tracking Asia/Gaza, whose transitions drift ~11
//! days/year; America/Santiago's varying week; Africa/Casablanca, which tracked
//! Ramadan until it stayed on +00 from 2026-09-20) gets each real transition
//! emitted explicitly across the event's window — a single yearly rule would
//! place the onset weeks off and shift events by an hour on strict clients.
//! Zones without DST get a single fixed STANDARD.
//!
//! The bundled data is tzdata's rearguard form, so the labels are the
//! conventional ones: Europe/Dublin's winter GMT is its STANDARD and its summer
//! IST its DAYLIGHT. Numeric abbreviations are written as tzdata writes them
//! (`TZNAME:+04`).

use cal_core::Zone;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};

/// A detected offset change: the first UTC instant on the new offset, plus the
/// offsets on either side and the new side's DST flag + abbreviation.
struct Transition {
    /// UTC instant of the change (first instant on `to_total`).
    at_utc: NaiveDateTime,
    from_total: i32,
    to_total: i32,
    to_is_dst: bool,
    to_name: String,
}

/// The zone a `TZID` is written with, or `None` where none may be: "UTC" in
/// any case (a bare-UTC value needs no definition), a name the core does not
/// know (`cal_core::zone_of`: any case, links followed; the `TZID` keeps the
/// series' own spelling), or an event so far out that the definition's
/// years (the one before the event to [`IRREGULAR_HORIZON_YEARS`] after it,
/// and the next) leave the years the bundled data covers. ONE predicate for
/// `zoned_datetime` (mapping.rs) and [`vtimezone_for`]: a `TZID` written
/// without its `VTIMEZONE` breaks RFC 5545 §3.6.5, and iCloud then drops a
/// `COUNT` rule.
pub(crate) fn writable_zone(tzid: &str, ref_year: i32) -> Option<Zone> {
    if tzid.eq_ignore_ascii_case("UTC") {
        return None;
    }
    let years = cal_core::COVERED_YEARS;
    let first = ref_year.checked_sub(1)?;
    let last = ref_year.checked_add(IRREGULAR_HORIZON_YEARS + 1)?;
    if !years.contains(&first) || !years.contains(&last) {
        return None;
    }
    cal_core::zone_of(tzid)
}

/// A `VTIMEZONE` block (CRLF-terminated iCalendar lines, no trailing CRLF) for
/// `tzid`, or `None` where `writable_zone` refuses it (a bare-UTC `DTSTART`
/// needs none). `ref_year` is the event's start year.
pub fn vtimezone_for(tzid: &str, ref_year: i32) -> Option<String> {
    let tz = writable_zone(tzid, ref_year)?;

    // Anchor the observance onsets to the year BEFORE the event. A VTIMEZONE
    // observance applies from its `DTSTART` onward, so a strict client (iCloud)
    // can only resolve an instant that has an onset at or before it. Anchoring
    // to the event's OWN year would leave a Jan–March event (before that year's
    // spring transition) with no preceding onset — the same unresolvable-zone
    // failure we're fixing. The prior year's onsets precede every instant in the
    // event's year, and (for a fixed-rule zone) the yearly RRULE still extends
    // forward. (Apple anchors Europe/Berlin at 19810329 for the same reason.)
    let base_year = ref_year - 1;
    let transitions = year_transitions(tz, base_year)?;

    // The current rule = the latest STANDARD-onset and DAYLIGHT-onset transitions
    // in the base year.
    let daylight = transitions.iter().rev().find(|t| t.to_is_dst);
    let standard = transitions.iter().rev().find(|t| !t.to_is_dst);

    let mut out = String::new();
    out.push_str("BEGIN:VTIMEZONE\r\n");
    out.push_str(&format!("TZID:{tzid}\r\n"));

    match (standard, daylight) {
        // A DST zone. If its onsets follow a fixed yearly Gregorian rule (the
        // overwhelming majority — Berlin, New York, Sydney, …) emit the compact,
        // infinite-correct DAYLIGHT + STANDARD yearly rules. If they DON'T — a
        // Ramadan-tracking zone (Africa/Casablanca, Asia/Gaza, …) whose onsets
        // drift ~11 days/year, or a zone whose week varies (America/Santiago) —
        // a single yearly rule would resolve the wrong offset, so emit each real
        // transition explicitly across the event's window instead.
        (Some(std_t), Some(dst_t)) => {
            if rule_is_stable(tz, base_year) {
                out.push_str(&sub_component("DAYLIGHT", dst_t));
                out.push_str(&sub_component("STANDARD", std_t));
            } else {
                out.push_str(&explicit_observances(
                    tz,
                    base_year,
                    ref_year + IRREGULAR_HORIZON_YEARS,
                ));
            }
        }
        // The event's own year changes the clock, though the year before had
        // no pair of changes: no single offset is right, so every real
        // transition is written. Where the year before had none at all, a
        // STANDARD at its offset comes first, so an event before the first
        // change still has an onset at or before it (Africa/Cairo in 2023).
        _ if !year_transitions(tz, ref_year)?.is_empty() => {
            if transitions.is_empty() {
                let info = tz.offset_info(utc_midnight(base_year)?);
                out.push_str(&fixed_standard(
                    info.offset.local_minus_utc(),
                    &info.abbreviation,
                    base_year,
                ));
            }
            out.push_str(&explicit_observances(
                tz,
                base_year,
                ref_year + IRREGULAR_HORIZON_YEARS,
            ));
        }
        // No clock change in the event's year → a single fixed STANDARD, read
        // in the event's OWN year: the year before may still have changed the
        // clock once (America/Vancouver into its last daylight saving in
        // March 2026), and its midyear reading would then name the wrong
        // offset or abbreviation for the event.
        _ => {
            let info = tz.offset_info(midyear(ref_year)?);
            out.push_str(&fixed_standard(
                info.offset.local_minus_utc(),
                &info.abbreviation,
                base_year,
            ));
        }
    }

    out.push_str("END:VTIMEZONE\r\n");
    Some(out)
}

/// A `VTIMEZONE` for `tzid` that serves every event from `first_year` to
/// `last_year`, and the years after them as far as the bundled data knows. A
/// resource defines each zone once, for all its blocks, and a changed
/// occurrence shares its resource with a series that may have begun years
/// before it (DESIGN-event-time-zone.md, 4c); the invitation file defines the
/// series' own zones for the years of all its blocks too (4e).
///
/// Where both years are one, [`vtimezone_for`]'s definition, built for that
/// year alone: a single event's, or a resource's whose blocks all start in
/// one year. (A series always asks for more years than its start's,
/// `series_years` in mapping.rs, step L4.) Where they differ, every real
/// change from the year before `first_year` on, so every year between
/// resolves, up to the year from which the zone's changes stay the same, the
/// time of day and the offsets of each included ([`lasting_rule`]): from
/// there its yearly DAYLIGHT and STANDARD rules go on for ever, or, where it
/// stops changing its clock, the list ends on the offset it keeps. That year
/// may lie well
/// after `last_year`: a series begun in 2005 with a change in 2012 still has
/// occurrences after Vancouver's last change in 2026. Where the changes never
/// settle (a zone whose changes follow no fixed rule), the list runs to
/// [`IRREGULAR_HORIZON_YEARS`] after `last_year`, and beyond it a reader
/// keeps the last offset. `None` where [`vtimezone_for`] refuses either
/// year.
///
/// Two years whose own definitions agree are no shortcut: where neither year
/// nor the one before it changes the clock, each is one fixed offset, though
/// the years between may change it (Karachi in 2002, Perth from 2006 to 2009;
/// review of 4e). A zone that never changes it gets one observance, the
/// fixed STANDARD that opens the list, and nothing from [`lasting_rule`].
pub fn vtimezone_spanning(tzid: &str, first_year: i32, last_year: i32) -> Option<String> {
    let (first_year, last_year) = (first_year.min(last_year), first_year.max(last_year));
    if first_year == last_year {
        return vtimezone_for(tzid, first_year);
    }
    writable_zone(tzid, last_year)?;
    let tz = writable_zone(tzid, first_year)?;
    let base_year = first_year - 1;
    let mut out = String::new();
    out.push_str("BEGIN:VTIMEZONE\r\n");
    out.push_str(&format!("TZID:{tzid}\r\n"));
    // The year before changed nothing: its offset first, so an event of the
    // first year before its first change still has an onset (as for Cairo in
    // `vtimezone_for`). For a zone that never changes its clock it is the
    // only observance.
    if year_transitions(tz, base_year)?.is_empty() {
        let info = tz.offset_info(utc_midnight(base_year)?);
        out.push_str(&fixed_standard(
            info.offset.local_minus_utc(),
            &info.abbreviation,
            base_year,
        ));
    }
    match lasting_rule(tz, base_year, last_year) {
        Some((from, rule)) => {
            out.push_str(&explicit_observances(tz, base_year, from - 1));
            out.push_str(&rule);
        }
        None => out.push_str(&explicit_observances(
            tz,
            base_year,
            last_year + IRREGULAR_HORIZON_YEARS,
        )),
    }
    out.push_str("END:VTIMEZONE\r\n");
    Some(out)
}

/// How far [`lasting_rule`] checks that a zone's changes stay the same. zic
/// writes tzdata's changes out to 2037 and a rule for the years after, and a
/// release predicts changes (a Ramadan-tracking zone's) well short of this: a
/// rule that holds to here holds for ever as far as the data knows.
pub(crate) const RULES_CHECKED_UNTIL: i32 = 2100;

/// How many years after its first a run of years with the same changes must
/// reach to count as a rule. The calendar repeats its weekdays every 28
/// years, so within that time a change on a fixed day of the month, or on
/// the first Friday on or after the 23rd (Jerusalem), falls in another week
/// of its month: a few years alike just before [`RULES_CHECKED_UNTIL`], as
/// Jerusalem's from 2097, are no rule a yearly `BYDAY` writes.
const RULE_CYCLE_YEARS: i32 = 28;

/// One change of the clock as a yearly rule writes it, on the clock before
/// it: whether daylight saving starts, its month, its weekday in the month and
/// its time of day, both offsets and the abbreviation after it.
#[derive(PartialEq)]
struct RuleKey {
    to_is_dst: bool,
    month: u32,
    ordinal: i32,
    weekday: &'static str,
    time: NaiveTime,
    from_total: i32,
    to_total: i32,
    to_name: String,
}

/// The changes of `year` as [`RuleKey`]s, earliest first.
fn rule_keys(tz: Zone, year: i32) -> Option<Vec<RuleKey>> {
    Some(
        year_transitions(tz, year)?
            .into_iter()
            .map(|t| {
                let local = t.at_utc + Duration::seconds(t.from_total as i64);
                let (ordinal, weekday) = nth_weekday(local.date());
                RuleKey {
                    to_is_dst: t.to_is_dst,
                    month: local.month(),
                    ordinal,
                    weekday,
                    time: local.time(),
                    from_total: t.from_total,
                    to_total: t.to_total,
                    to_name: t.to_name,
                }
            })
            .collect(),
    )
}

/// The year from which `tz`'s changes stay the same every year until
/// [`RULES_CHECKED_UNTIL`], or [`RULE_CYCLE_YEARS`] after `last_year` where
/// that is later (`from` where they already do), with what writes them from
/// then on: their DAYLIGHT and STANDARD as yearly RRULEs anchored that year,
/// or nothing where the zone stops changing its clock (the list before it
/// ends on the offset it keeps). `None` where no run of [`RULE_CYCLE_YEARS`]
/// years reaches that end (the changes never settle), or in a shape a yearly
/// pair cannot write (more than one change each way).
///
/// Not [`rule_is_stable`], which samples six years and leaves out the time
/// of day and the offsets: Vancouver's rule held from 2018 to 2024 and ended
/// in 2026, and St. John's changed at 00:01 in March 2011 and at 02:00 after
/// (review of 4e).
///
/// The check stops at the last year the data covers in full: a year past it
/// reads as one without changes, and a short run of those after the last
/// real year would refuse the rule and list thousands of years (a block
/// year of 9980; review of 4e).
fn lasting_rule(tz: Zone, from: i32, last_year: i32) -> Option<(i32, String)> {
    let until = RULES_CHECKED_UNTIL
        .max(last_year + RULE_CYCLE_YEARS)
        .min(*cal_core::COVERED_YEARS.end());
    let keys = (from..=until)
        .map(|year| rule_keys(tz, year))
        .collect::<Option<Vec<_>>>()?;
    let mut settled = keys.len() - 1;
    while settled > 0 && keys[settled - 1] == keys[settled] {
        settled -= 1;
    }
    let year = from + i32::try_from(settled).ok()?;
    if until - year < RULE_CYCLE_YEARS {
        return None;
    }
    let transitions = year_transitions(tz, year)?;
    match transitions.as_slice() {
        [] => Some((year, String::new())),
        [a, b] if a.to_is_dst != b.to_is_dst => {
            let (daylight, standard) = if a.to_is_dst { (a, b) } else { (b, a) };
            Some((
                year,
                format!(
                    "{}{}",
                    sub_component("DAYLIGHT", daylight),
                    sub_component("STANDARD", standard)
                ),
            ))
        }
        _ => None,
    }
}

/// One STANDARD observance at a fixed offset from 1970 on, or from the start
/// of `base_year` where that is earlier: an onset at or before every event
/// after `base_year`, and before every change a list after it names. From
/// 1970 alone it hid an earlier change: a Jakarta series from 1960 read
/// +07:30 for ever, though Jakarta has kept +07 since 1964 (review of 4e).
fn fixed_standard(offset: i32, name: &str, base_year: i32) -> String {
    let from = base_year.clamp(1, 1970);
    format!(
        "BEGIN:STANDARD\r\nTZOFFSETFROM:{0}\r\nTZOFFSETTO:{0}\r\nTZNAME:{name}\r\n\
         DTSTART:{from:04}0101T000000\r\nEND:STANDARD\r\n",
        fmt_offset(offset)
    )
}

/// How many years forward from the event an irregular zone's explicit
/// observances cover. Beyond it a strict client reuses the last observance's
/// offset — inherently approximate for an unbounded (NEVER) recurrence in a zone
/// whose onsets can't be expressed as a fixed rule, which is the same trade-off
/// real clients (Apple) make for these zones. A decade covers any COUNT/UNTIL
/// series and a long stretch of an open-ended one.
const IRREGULAR_HORIZON_YEARS: i32 = 10;

/// Emit the shared `BEGIN:<kind> … DTSTART:` head of an observance and return it
/// together with the transition's LOCAL wall-clock (read in the OFFSET-FROM —
/// RFC 5545: a VTIMEZONE `DTSTART` is local time in `TZOFFSETFROM`).
fn observance_open(kind: &str, t: &Transition) -> (String, NaiveDateTime) {
    let local = t.at_utc + Duration::seconds(t.from_total as i64);
    let mut s = String::new();
    s.push_str(&format!("BEGIN:{kind}\r\n"));
    s.push_str(&format!("TZOFFSETFROM:{}\r\n", fmt_offset(t.from_total)));
    s.push_str(&format!("TZOFFSETTO:{}\r\n", fmt_offset(t.to_total)));
    s.push_str(&format!("TZNAME:{}\r\n", t.to_name));
    s.push_str(&format!("DTSTART:{}\r\n", local.format("%Y%m%dT%H%M%S")));
    (s, local)
}

/// A STANDARD/DAYLIGHT sub-component for a transition, as a yearly RRULE anchored
/// on the transition's local wall-clock. Used for fixed-rule zones only.
fn sub_component(kind: &str, t: &Transition) -> String {
    let (mut s, local) = observance_open(kind, t);
    let (ord, weekday) = nth_weekday(local.date());
    s.push_str(&format!(
        "RRULE:FREQ=YEARLY;BYMONTH={};BYDAY={}{}\r\n",
        local.month(),
        ord,
        weekday
    ));
    s.push_str(&format!("END:{kind}\r\n"));
    s
}

/// One explicit observance PER real transition across `[from_year, to_year]`,
/// each with an explicit `DTSTART` and NO `RRULE` — the correct representation
/// for a zone whose onsets don't follow a fixed yearly rule (they'd be misplaced
/// by a single `RRULE`). Every transition in the window resolves to its true
/// offset; the anchor guarantee holds because the window starts in the year
/// before the event. Where the clock keeps the last change's offset but
/// takes another name before the end of `to_year`, one more observance says
/// so ([`renamed_after`]).
fn explicit_observances(tz: Zone, from_year: i32, to_year: i32) -> String {
    let mut out = String::new();
    let mut last = None;
    for year in from_year..=to_year {
        let Some(transitions) = year_transitions(tz, year) else {
            continue;
        };
        for t in transitions {
            let kind = if t.to_is_dst { "DAYLIGHT" } else { "STANDARD" };
            let (head, _) = observance_open(kind, &t);
            out.push_str(&head);
            out.push_str(&format!("END:{kind}\r\n"));
            last = Some(t);
        }
    }
    if let Some(renamed) = last.and_then(|last| renamed_after(tz, &last, to_year)) {
        out.push_str(&renamed);
    }
    out
}

/// Where the clock keeps the offset `last` changed to but takes another name
/// or daylight-saving flag by the end of `to_year`, one more observance at
/// that offset from the second it does, with the kind and name it keeps;
/// `None` where `last`'s still hold. [`year_transitions`] lists no such
/// change, as the offset stays: America/Vancouver's PDT became MST on
/// 2026-11-01, and a list that ended on its last daylight saving called
/// every later year "PDT" (review of 4e). One such change after `last` is
/// found exactly; of more, one of them.
fn renamed_after(tz: Zone, last: &Transition, to_year: i32) -> Option<String> {
    let end = utc_midnight(to_year.checked_add(1)?)?;
    let kept = tz.offset_info(end);
    if last.to_is_dst == kept.dst && last.to_name == kept.abbreviation {
        return None;
    }
    let (mut before, mut after) = (
        Utc.from_utc_datetime(&last.at_utc).timestamp(),
        end.timestamp(),
    );
    while after - before > 1 {
        let middle = before + (after - before) / 2;
        let info = tz.offset_info(Utc.timestamp_opt(middle, 0).single()?);
        if info.dst == kept.dst && info.abbreviation == kept.abbreviation {
            after = middle;
        } else {
            before = middle;
        }
    }
    let renamed = Transition {
        at_utc: Utc.timestamp_opt(after, 0).single()?.naive_utc(),
        from_total: last.to_total,
        to_total: last.to_total,
        to_is_dst: kept.dst,
        to_name: kept.abbreviation,
    };
    let kind = if renamed.to_is_dst {
        "DAYLIGHT"
    } else {
        "STANDARD"
    };
    let (head, _) = observance_open(kind, &renamed);
    Some(format!("{head}END:{kind}\r\n"))
}

/// Whether the zone's DST onsets follow a fixed yearly Gregorian rule that a
/// single `FREQ=YEARLY;BYMONTH;BYDAY` observance reproduces. Samples several
/// consecutive years from `base_year`; stable iff every sampled year has the
/// SAME set of `(is_dst, month, ordinal, weekday)` transition keys. Fails for
/// zones whose onsets drift (Ramadan-tracking Asia/Gaza, Africa/Casablanca
/// until 2026),
/// vary by a week (America/Santiago), or key off a fixed day-of-month (whose
/// weekday ordinal moves year to year) — all of which then take the explicit
/// path.
fn rule_is_stable(tz: Zone, base_year: i32) -> bool {
    const SAMPLE_YEARS: i32 = 6;
    let key_for = |year: i32| -> Option<Vec<(bool, u32, i32, &'static str)>> {
        let mut keys: Vec<_> = year_transitions(tz, year)?
            .iter()
            .map(|t| {
                let local = t.at_utc + Duration::seconds(t.from_total as i64);
                let (ord, wd) = nth_weekday(local.date());
                (t.to_is_dst, local.month(), ord, wd)
            })
            .collect();
        keys.sort();
        Some(keys)
    };
    let Some(reference) = key_for(base_year) else {
        return false;
    };
    if reference.is_empty() {
        return false;
    }
    ((base_year + 1)..=(base_year + SAMPLE_YEARS)).all(|y| key_for(y).as_ref() == Some(&reference))
}

/// Every change of the total offset inside `year` (UTC), earliest first: the
/// window is (Jan 1 00:00Z, next Jan 1 00:00Z]. A transition that changes only
/// the abbreviation or the daylight-saving flag is no clock change and is not
/// listed (cal_core::Zone::offset_changes).
fn year_transitions(tz: Zone, year: i32) -> Option<Vec<Transition>> {
    let start = utc_midnight(year)?;
    let end = utc_midnight(year.checked_add(1)?)?;
    Some(
        tz.offset_changes(start)
            .take_while(|c| c.at <= end)
            .map(|c| Transition {
                at_utc: c.at.naive_utc(),
                from_total: c.from.local_minus_utc(),
                to_total: c.to.local_minus_utc(),
                to_is_dst: c.dst,
                to_name: c.abbreviation,
            })
            .collect(),
    )
}

fn utc_midnight(year: i32) -> Option<DateTime<Utc>> {
    Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).single()
}

fn midyear(year: i32) -> Option<DateTime<Utc>> {
    Utc.with_ymd_and_hms(year, 7, 1, 0, 0, 0).single()
}

/// `+0100` / `-0500` from a whole-second offset (rounded to the minute).
fn fmt_offset(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let mins = seconds.abs() / 60;
    format!("{sign}{:02}{:02}", mins / 60, mins % 60)
}

/// `(ordinal, weekday-code)` for a date's weekday within its month: `-1` (last)
/// when the date is in the final week, else the 1-based ordinal (`1`..`4`).
fn nth_weekday(date: NaiveDate) -> (i32, &'static str) {
    const CODES: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    let code = CODES[date.weekday().num_days_from_monday() as usize];
    let last_day = NaiveDate::from_ymd_opt(date.year(), date.month() + 1, 1)
        .or_else(|| NaiveDate::from_ymd_opt(date.year() + 1, 1, 1))
        .map(|first_next| first_next.pred_opt().map_or(31, |d| d.day()))
        .unwrap_or(31);
    if date.day() > last_day.saturating_sub(7) {
        (-1, code)
    } else {
        (((date.day() - 1) / 7 + 1) as i32, code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pull the value of a single-occurrence line (`KEY:value`) out of a block.
    fn line<'a>(block: &'a str, key: &str) -> Option<&'a str> {
        block
            .lines()
            .find_map(|l| l.strip_prefix(key).map(|v| v.trim_end_matches('\r')))
    }

    /// Split a VTIMEZONE into its `(STANDARD, DAYLIGHT)` sub-component strings.
    fn sub<'a>(vtz: &'a str, kind: &str) -> Option<&'a str> {
        let begin = vtz.find(&format!("BEGIN:{kind}"))?;
        let end = vtz[begin..].find(&format!("END:{kind}"))? + begin;
        Some(&vtz[begin..end])
    }

    #[test]
    fn utc_and_unresolvable_zones_emit_nothing() {
        assert_eq!(vtimezone_for("UTC", 2026), None);
        assert_eq!(vtimezone_for("utc", 2026), None);
        assert_eq!(vtimezone_for("Not/AZone", 2026), None);
        assert_eq!(vtimezone_for("", 2026), None);
    }

    #[test]
    fn europe_berlin_has_last_sunday_dst_rules() {
        let vtz = vtimezone_for("Europe/Berlin", 2026).expect("Berlin resolves");
        assert!(vtz.starts_with("BEGIN:VTIMEZONE\r\n"));
        assert!(vtz.trim_end().ends_with("END:VTIMEZONE"));
        assert_eq!(line(&vtz, "TZID:"), Some("Europe/Berlin"));
        // Every line is CRLF-terminated (RFC 5545 §3.1) so the block can splice
        // straight into the icalendar-crate output without mixing endings.
        assert!(vtz.split("\r\n").all(|l| !l.contains('\n')));

        // Spring: CET(+0100) → CEST(+0200), last Sunday of March at 02:00 local.
        let daylight = sub(&vtz, "DAYLIGHT").expect("has DAYLIGHT");
        assert_eq!(line(daylight, "TZOFFSETFROM:"), Some("+0100"));
        assert_eq!(line(daylight, "TZOFFSETTO:"), Some("+0200"));
        assert_eq!(line(daylight, "TZNAME:"), Some("CEST"));
        assert_eq!(
            line(daylight, "RRULE:"),
            Some("FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU")
        );
        // Anchored to the year BEFORE the event (2025) so an onset precedes any
        // instant in 2026: last Sunday of March 2025 = the 30th.
        assert_eq!(line(daylight, "DTSTART:"), Some("20250330T020000"));

        // Autumn: CEST(+0200) → CET(+0100), last Sunday of October at 03:00 local.
        let standard = sub(&vtz, "STANDARD").expect("has STANDARD");
        assert_eq!(line(standard, "TZOFFSETFROM:"), Some("+0200"));
        assert_eq!(line(standard, "TZOFFSETTO:"), Some("+0100"));
        assert_eq!(line(standard, "TZNAME:"), Some("CET"));
        assert_eq!(
            line(standard, "RRULE:"),
            Some("FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU")
        );
        // Last Sunday of October 2025 = the 26th.
        assert_eq!(line(standard, "DTSTART:"), Some("20251026T030000"));
    }

    #[test]
    fn observance_onsets_precede_an_early_year_event() {
        // The failure this guards against: an event whose first occurrence is
        // before its year's spring transition (e.g. a January meal plan) must
        // still have a VTIMEZONE onset at or before it, or a strict client can't
        // resolve the zone. Both observance DTSTARTs must fall in the year
        // before the event (2025 for a 2026 event), not the event's own year.
        let vtz = vtimezone_for("Europe/Berlin", 2026).expect("Berlin resolves");
        for kind in ["DAYLIGHT", "STANDARD"] {
            let block = sub(&vtz, kind).unwrap();
            let dtstart = line(block, "DTSTART:").unwrap();
            assert!(
                dtstart.starts_with("2025"),
                "{kind} DTSTART must anchor in the prior year, got {dtstart}"
            );
        }
    }

    #[test]
    fn america_new_york_has_us_dst_rules() {
        let vtz = vtimezone_for("America/New_York", 2026).expect("NY resolves");
        assert_eq!(line(&vtz, "TZID:"), Some("America/New_York"));

        // Spring forward: 2nd Sunday of March, EST(-0500) → EDT(-0400).
        let daylight = sub(&vtz, "DAYLIGHT").expect("has DAYLIGHT");
        assert_eq!(line(daylight, "TZOFFSETFROM:"), Some("-0500"));
        assert_eq!(line(daylight, "TZOFFSETTO:"), Some("-0400"));
        assert_eq!(line(daylight, "TZNAME:"), Some("EDT"));
        assert_eq!(
            line(daylight, "RRULE:"),
            Some("FREQ=YEARLY;BYMONTH=3;BYDAY=2SU")
        );

        // Fall back: 1st Sunday of November, EDT(-0400) → EST(-0500).
        let standard = sub(&vtz, "STANDARD").expect("has STANDARD");
        assert_eq!(line(standard, "TZOFFSETFROM:"), Some("-0400"));
        assert_eq!(line(standard, "TZOFFSETTO:"), Some("-0500"));
        assert_eq!(line(standard, "TZNAME:"), Some("EST"));
        assert_eq!(
            line(standard, "RRULE:"),
            Some("FREQ=YEARLY;BYMONTH=11;BYDAY=1SU")
        );
    }

    #[test]
    fn no_dst_zones_emit_a_single_fixed_standard() {
        // Tokyo: fixed +0900, no DST since 1951.
        let tokyo = vtimezone_for("Asia/Tokyo", 2026).expect("Tokyo resolves");
        assert!(sub(&tokyo, "DAYLIGHT").is_none());
        let std = sub(&tokyo, "STANDARD").expect("has STANDARD");
        assert_eq!(line(std, "TZOFFSETFROM:"), Some("+0900"));
        assert_eq!(line(std, "TZOFFSETTO:"), Some("+0900"));
        assert_eq!(line(std, "TZNAME:"), Some("JST"));
        assert!(line(std, "RRULE:").is_none());

        // Arizona: fixed -0700, opts out of US DST.
        let phoenix = vtimezone_for("America/Phoenix", 2026).expect("Phoenix resolves");
        assert!(sub(&phoenix, "DAYLIGHT").is_none());
        let std = sub(&phoenix, "STANDARD").expect("has STANDARD");
        assert_eq!(line(std, "TZOFFSETTO:"), Some("-0700"));
        assert_eq!(line(std, "TZNAME:"), Some("MST"));
    }

    #[test]
    fn fixed_rule_zones_are_detected_as_stable() {
        // Ordinary DST zones follow a fixed yearly Gregorian rule.
        assert!(rule_is_stable("Europe/Berlin".parse().unwrap(), 2025));
        assert!(rule_is_stable("America/New_York".parse().unwrap(), 2025));
        assert!(rule_is_stable("Australia/Sydney".parse().unwrap(), 2025));
    }

    #[test]
    fn ramadan_zone_uses_explicit_observances_not_a_yearly_rule() {
        // Africa/Casablanca's clock tracked Ramadan until 2026 (onsets drift ~11
        // days/year) and stays on +00 from 2026-09-20, so a single
        // FREQ=YEARLY;BYDAY rule would place the transition weeks off and shift
        // events by an hour. It must be detected as unstable and emitted as
        // explicit per-transition observances (no RRULE) across the event window.
        let tz: Zone = "Africa/Casablanca".parse().unwrap();
        assert!(
            !rule_is_stable(tz, 2025),
            "Casablanca is not a fixed-rule zone"
        );

        let vtz = vtimezone_for("Africa/Casablanca", 2026).expect("Casablanca resolves");
        assert!(
            !vtz.contains("RRULE"),
            "an irregular zone must not use a yearly RRULE:\n{vtz}"
        );
        // Explicit coverage spans multiple years, including the event's own year,
        // so every occurrence resolves to its true offset.
        assert!(
            vtz.contains("DTSTART:2026"),
            "covers the event year:\n{vtz}"
        );
        let observances =
            vtz.matches("BEGIN:STANDARD").count() + vtz.matches("BEGIN:DAYLIGHT").count();
        assert!(
            observances >= 4,
            "expected explicit observances across several years, got {observances}:\n{vtz}"
        );
        // Sanity: the observances that flip Casablanca to +01 (Ramadan end) and to
        // +00 (Ramadan start) are both represented.
        assert!(vtz.contains("TZOFFSETTO:+0100"), "{vtz}");
        assert!(vtz.contains("TZOFFSETTO:+0000"), "{vtz}");
    }

    #[test]
    fn dublins_daylight_is_its_summer_from_rearguard_data() {
        // tzdata's main form calls Ireland's winter GMT the daylight-saving
        // time (a negative save); the bundled rearguard data calls it
        // standard. Offsets and instants are the same either way.
        let vtz = vtimezone_for("Europe/Dublin", 2026).expect("Dublin resolves");
        let daylight = sub(&vtz, "DAYLIGHT").expect("has DAYLIGHT");
        assert_eq!(line(daylight, "TZOFFSETFROM:"), Some("+0000"));
        assert_eq!(line(daylight, "TZOFFSETTO:"), Some("+0100"));
        assert_eq!(line(daylight, "TZNAME:"), Some("IST"));
        assert_eq!(
            line(daylight, "RRULE:"),
            Some("FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU")
        );
        let standard = sub(&vtz, "STANDARD").expect("has STANDARD");
        assert_eq!(line(standard, "TZOFFSETTO:"), Some("+0000"));
        assert_eq!(line(standard, "TZNAME:"), Some("GMT"));
        assert_eq!(
            line(standard, "RRULE:"),
            Some("FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU")
        );
    }

    #[test]
    fn a_numeric_abbreviation_is_written_as_tzdata_writes_it() {
        // chrono-tz had no abbreviation for Dubai and an empty TZNAME was
        // written; the bundled data says +04.
        let vtz = vtimezone_for("Asia/Dubai", 2026).expect("Dubai resolves");
        let std = sub(&vtz, "STANDARD").expect("has STANDARD");
        assert_eq!(line(std, "TZOFFSETTO:"), Some("+0400"));
        assert_eq!(line(std, "TZNAME:"), Some("+04"));
        assert!(vtz.lines().all(|l| l.trim_end() != "TZNAME:"), "{vtz}");
    }

    #[test]
    fn vancouver_after_its_last_daylight_saving_reads_its_own_year() {
        // tzdata 2026b: British Columbia sprang forward on 2026-03-08 and stays
        // on -07 (MST) from 2026-11-01. The year before a 2027 event changed
        // the clock once, into PDT; the definition is read in 2027 itself.
        let vtz = vtimezone_for("America/Vancouver", 2027).expect("Vancouver resolves");
        assert!(sub(&vtz, "DAYLIGHT").is_none(), "{vtz}");
        let std = sub(&vtz, "STANDARD").expect("has STANDARD");
        assert_eq!(line(std, "TZOFFSETFROM:"), Some("-0700"));
        assert_eq!(line(std, "TZOFFSETTO:"), Some("-0700"));
        assert_eq!(line(std, "TZNAME:"), Some("MST"));
        assert_eq!(vtz.matches("BEGIN:STANDARD").count(), 1, "{vtz}");
        // A 2026 event still sees 2026's spring change.
        let vtz = vtimezone_for("America/Vancouver", 2026).expect("Vancouver resolves");
        assert!(vtz.contains("TZOFFSETTO:-0700"), "{vtz}");
        assert!(vtz.contains("TZOFFSETTO:-0800"), "{vtz}");
        assert!(!vtz.contains("RRULE"), "{vtz}");
    }

    #[test]
    fn a_clock_change_in_the_events_own_year_keeps_an_onset_before_it() {
        // Egypt had no change in 2022 and brought daylight saving back on
        // 2023-04-28: an event in February 2023 needs an onset before it.
        let vtz = vtimezone_for("Africa/Cairo", 2023).expect("Cairo resolves");
        let onsets: Vec<&str> = vtz
            .lines()
            .filter_map(|l| l.trim_end().strip_prefix("DTSTART:"))
            .collect();
        assert!(onsets.iter().any(|d| *d <= "20230101T000000"), "{vtz}");
        assert!(vtz.contains("TZOFFSETTO:+0300"), "{vtz}");
        let first = sub(&vtz, "STANDARD").expect("a STANDARD first");
        assert_eq!(line(first, "TZOFFSETTO:"), Some("+0200"));
        assert_eq!(line(first, "DTSTART:"), Some("19700101T000000"));
    }

    #[test]
    fn a_zone_is_written_with_its_definition_or_not_at_all() {
        // One predicate decides both: a TZID never goes out without its
        // VTIMEZONE, at the edge of the years the bundled data covers too.
        let (first, last) = (
            *cal_core::COVERED_YEARS.start(),
            *cal_core::COVERED_YEARS.end(),
        );
        for year in [
            first - 1,
            first,
            first + 1,
            2026,
            last - 11,
            last - 10,
            last,
        ] {
            for tzid in [
                "Europe/Berlin",
                "Etc/UTC",
                "UTC",
                "europe/berlin",
                "Factory",
            ] {
                assert_eq!(
                    writable_zone(tzid, year).is_some(),
                    vtimezone_for(tzid, year).is_some(),
                    "{tzid} {year}"
                );
            }
        }
        assert!(writable_zone("Europe/Berlin", last - 11).is_some());
        assert!(writable_zone("Europe/Berlin", last - 10).is_none());
        assert!(writable_zone("Europe/Berlin", first + 1).is_some());
        assert!(writable_zone("Europe/Berlin", first).is_none());
        assert!(writable_zone("UTC", 2026).is_none());
        assert!(writable_zone("Etc/UTC", 2026).is_some());
    }

    /// The `DTSTART` values of a definition's observances, in order.
    fn onsets(vtz: &str) -> Vec<&str> {
        vtz.lines()
            .filter_map(|l| l.trim_end().strip_prefix("DTSTART:"))
            .collect()
    }

    /// A definition for every block of a resource, the earliest years back
    /// (4c, reworked in 4e): every change from the year before the earliest
    /// up to the year from which the zone's changes stay the same, then that
    /// year's rule; only the rule where it held all along.
    #[test]
    fn a_spanning_definition_serves_every_year_between() {
        // Berlin's rules held: the one built for 2020, its onsets in 2019.
        let berlin = vtimezone_spanning("Europe/Berlin", 2020, 2027);
        assert_eq!(berlin, vtimezone_for("Europe/Berlin", 2020));
        assert_ne!(berlin, vtimezone_for("Europe/Berlin", 2027));
        // A fixed offset is one definition either way.
        assert_eq!(
            vtimezone_spanning("Asia/Tokyo", 2000, 2027),
            vtimezone_for("Asia/Tokyo", 2027)
        );
        // Vancouver changed its clock twice a year until it stayed on -07
        // from March 2026: every change, from 2023 to the last one, and the
        // name it keeps from November 2026, standard time MST.
        let vancouver = vtimezone_spanning("America/Vancouver", 2024, 2027).unwrap();
        assert!(!vancouver.contains("RRULE"), "{vancouver}");
        let changes = onsets(&vancouver);
        assert_eq!(changes.first(), Some(&"20230312T020000"), "{vancouver}");
        assert!(changes.contains(&"20260308T020000"), "{vancouver}");
        assert_eq!(changes.last(), Some(&"20261101T020000"), "{vancouver}");
        let renamed = &vancouver[vancouver.rfind("BEGIN:").unwrap()..];
        assert!(
            renamed.starts_with(concat!(
                "BEGIN:STANDARD\r\nTZOFFSETFROM:-0700\r\nTZOFFSETTO:-0700\r\n",
                "TZNAME:MST\r\nDTSTART:20261101T020000\r\n"
            )),
            "{vancouver}"
        );
        // A single year's own list says so too.
        let own = vtimezone_for("America/Vancouver", 2026).unwrap();
        assert!(
            own.contains("TZNAME:MST\r\nDTSTART:20261101T020000"),
            "{own}"
        );
        let last = vancouver.rfind("TZOFFSETTO:").unwrap();
        assert!(
            vancouver[last..].starts_with("TZOFFSETTO:-0700"),
            "{vancouver}"
        );
        // St. John's kept its months and weekdays but moved its changes
        // from 00:01 to 02:00 in 2011: no yearly rule serves both years.
        // Every change up to 2011, then the rule of 02:00 from 2012 on.
        let st_johns = vtimezone_spanning("America/St_Johns", 2009, 2027).unwrap();
        let changes = onsets(&st_johns);
        assert!(changes.contains(&"20090308T000100"), "{st_johns}");
        assert!(changes.contains(&"20110313T000100"), "{st_johns}");
        assert!(changes.contains(&"20120311T020000"), "{st_johns}");
        assert!(!changes.iter().any(|c| c[..4] > *"2012"), "{st_johns}");
        assert_eq!(st_johns.matches("RRULE:").count(), 2, "{st_johns}");
        // Neither end changes the clock, a year between does: each end's own
        // definition is one fixed offset, the span every change.
        for (tzid, first, last, local, utc) in [
            (
                "Asia/Karachi",
                2000,
                2005,
                "2002-06-01T12:00:00",
                "2002-06-01T06:00:00Z",
            ),
            (
                "Australia/Perth",
                2005,
                2012,
                "2007-01-15T12:00:00",
                "2007-01-15T03:00:00Z",
            ),
        ] {
            assert_eq!(vtimezone_for(tzid, first), vtimezone_for(tzid, last));
            let defined = vtimezone_spanning(tzid, first, last).unwrap();
            assert_eq!(
                resolved(&defined, tzid, local),
                Some(utc.parse().unwrap()),
                "{defined}"
            );
        }
        // Before 1970: the opening offset starts in the year before the span,
        // ahead of every change after it. From 1970 it hid Jakarta's move to
        // +07 in 1964, and left Berlin's 1960s without an onset.
        let jakarta = vtimezone_spanning("Asia/Jakarta", 1960, 2026).unwrap();
        assert!(jakarta.contains("DTSTART:19590101T000000"), "{jakarta}");
        assert_eq!(
            resolved(&jakarta, "Asia/Jakarta", "2026-06-01T12:00:00"),
            Some("2026-06-01T05:00:00Z".parse().unwrap())
        );
        let berlin = vtimezone_spanning("Europe/Berlin", 1960, 1980).unwrap();
        assert!(berlin.contains("DTSTART:19590101T000000"), "{berlin}");
        // A block year near the end of the data still gets the rule, not
        // thousands of years of changes.
        let far = vtimezone_spanning("Europe/Berlin", 2020, 9980).unwrap();
        assert_eq!(far.matches("RRULE:").count(), 2, "{far}");
        assert!(far.len() < 2_000, "{}", far.len());
        // The years in either order; no zone, none.
        assert_eq!(
            vtimezone_spanning("Europe/Berlin", 2027, 2020),
            vtimezone_spanning("Europe/Berlin", 2020, 2027)
        );
        assert_eq!(vtimezone_spanning("Not/AZone", 2020, 2027), None);
    }

    /// The zones whose changes never settle into a yearly `BYDAY` rule, so
    /// their spanning definitions end ten years after their last year: a
    /// change on the Friday on or after March 23 (Jerusalem) falls in the
    /// fourth or the last week, and Gaza's follow Ramadan. Each with its
    /// links, as one of them may be read first.
    const NEVER_SETTLED: [&str; 12] = [
        "Africa/Cairo",
        "America/Godthab",
        "America/Nuuk",
        "America/Santiago",
        "America/Scoresbysund",
        "Asia/Gaza",
        "Asia/Hebron",
        "Asia/Jerusalem",
        "Asia/Tel_Aviv",
        "Chile/Continental",
        "Egypt",
        "Israel",
    ];

    /// Every zone's spanning definition reads as tzdata does from its first
    /// year to 2060, except a zone of [`NEVER_SETTLED`] after ten years past
    /// its last year. Read at noon on the 1st and the 15th of every month,
    /// half an hour before every change on the clock before it, and half an
    /// hour after it on the clock after it (after the repeated hour, where the
    /// clock goes back), so a change at the wrong time of day shows too. One
    /// span starts before 1970. Less than a minute off counts as right, as
    /// offsets are written in whole minutes. Measured for 4e, where it found
    /// the fixed-offset shortcut (Karachi, Perth) and the prefix from 1970
    /// (Jakarta).
    #[test]
    fn every_zone_reads_its_spanning_definition_as_tzdata_does() {
        const UNTIL: i32 = 2060;
        let half_hour = Duration::minutes(30);
        let mut seen = std::collections::HashSet::new();
        let mut wrong = Vec::new();
        for zone in cal_core::Zone::all().filter(|zone| *zone != cal_core::Zone::UTC) {
            let tzid = zone.name();
            for (first, last) in [
                (1960, 1975),
                (2000, 2005),
                (2005, 2012),
                (2010, 2020),
                (2018, 2027),
            ] {
                let Some(defined) = vtimezone_spanning(tzid, first, last) else {
                    continue;
                };
                // A link defines what its zone does: read each body once.
                let body: String = defined
                    .lines()
                    .filter(|l| !l.starts_with("TZID:"))
                    .collect();
                if !seen.insert(body) {
                    continue;
                }
                let zones = crate::zone_definitions::ZoneDefinitions::from_body(&format!(
                    "BEGIN:VCALENDAR\r\n{defined}END:VCALENDAR\r\n"
                ));
                let horizon = if NEVER_SETTLED.contains(&tzid) {
                    last + IRREGULAR_HORIZON_YEARS
                } else {
                    UNTIL
                };
                let noons = (first..=horizon).flat_map(|year| {
                    (1..=12).flat_map(move |month| {
                        [1, 15].map(|day| {
                            NaiveDate::from_ymd_opt(year, month, day)
                                .and_then(|date| date.and_hms_opt(12, 0, 0))
                                .unwrap()
                        })
                    })
                });
                let from = utc_midnight(first).unwrap();
                let to = utc_midnight(horizon + 1).unwrap();
                let around_changes = zone
                    .offset_changes(from)
                    .take_while(|change| change.at < to)
                    .flat_map(|change| {
                        let on = |at: DateTime<Utc>, offset: chrono::FixedOffset| {
                            at.naive_utc() + Duration::seconds(offset.local_minus_utc().into())
                        };
                        let repeated =
                            (change.from.local_minus_utc() - change.to.local_minus_utc()).max(0);
                        [
                            on(change.at - half_hour, change.from),
                            on(
                                change.at + Duration::seconds(repeated.into()) + half_hour,
                                change.to,
                            ),
                        ]
                    });
                let first_wrong = noons.chain(around_changes).find(|local| {
                    let truth = zone
                        .from_local_datetime(local)
                        .earliest()
                        .map(|at| at.with_timezone(&Utc));
                    // Offsets are written in whole minutes (`fmt_offset`):
                    // Monrovia's -00:44:30 until 1972 reads 30 s off.
                    let off_by_a_minute = |truth: DateTime<Utc>| {
                        zones
                            .resolve(tzid, *local)
                            .is_none_or(|got| (got - truth).num_seconds().abs() >= 60)
                    };
                    truth.is_some_and(off_by_a_minute)
                });
                if let Some(local) = first_wrong {
                    wrong.push(format!("{tzid} {first}..{last} at {local}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Where `defined` resolves `local` in `tzid`.
    fn resolved(defined: &str, tzid: &str, local: &str) -> Option<DateTime<Utc>> {
        crate::zone_definitions::ZoneDefinitions::from_body(&format!(
            "BEGIN:VCALENDAR\r\n{defined}END:VCALENDAR\r\n"
        ))
        .resolve(tzid, local.parse().unwrap())
    }

    /// A series' own definition serves every later occurrence of an
    /// open-ended rule (review of 4e): the changes are listed up to the year
    /// from which they stay the same, the time of day and the offsets
    /// included, and that year's rule goes on from there. New York changed
    /// its rule in 2007: a list that stopped ten years after 2010 left every
    /// summer after 2020 on standard time, and the rule of 2004 alone (sampled
    /// for six years) would hold the old April start for ever.
    #[test]
    fn a_spanning_definition_keeps_the_lasting_rule_for_ever() {
        let new_york = vtimezone_spanning("America/New_York", 2000, 2010).unwrap();
        assert!(
            new_york.contains("RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU"),
            "{new_york}"
        );
        assert_eq!(new_york.matches("RRULE:").count(), 2, "{new_york}");
        let changes = onsets(&new_york);
        assert!(changes.contains(&"19990404T020000"), "{new_york}");
        assert!(changes.contains(&"20061029T020000"), "{new_york}");
        assert!(changes.contains(&"20070311T020000"), "{new_york}");
        assert!(!changes.iter().any(|c| c[..4] > *"2007"), "{new_york}");
        for (local, utc) in [
            ("2003-03-20T09:00:00", "2003-03-20T14:00:00Z"),
            ("2003-07-02T09:00:00", "2003-07-02T13:00:00Z"),
            ("2008-03-20T09:00:00", "2008-03-20T13:00:00Z"),
            ("2015-07-01T09:00:00", "2015-07-01T13:00:00Z"),
            ("2036-07-02T09:00:00", "2036-07-02T13:00:00Z"),
            ("2036-12-03T09:00:00", "2036-12-03T14:00:00Z"),
        ] {
            assert_eq!(
                resolved(&new_york, "America/New_York", local),
                Some(utc.parse().unwrap()),
                "{local}"
            );
        }
        // A last year whose own six years cross the change: the same.
        assert_eq!(
            vtimezone_spanning("America/New_York", 2000, 2005).as_deref(),
            Some(new_york.as_str())
        );

        // Vancouver's rule held for the six years after 2018 and ended in
        // 2026: the list runs to its last change, and -07 holds after it.
        let vancouver = vtimezone_spanning("America/Vancouver", 2005, 2019).unwrap();
        assert!(!vancouver.contains("RRULE"), "{vancouver}");
        assert_eq!(onsets(&vancouver).last(), Some(&"20261101T020000"));
        assert_eq!(
            resolved(&vancouver, "America/Vancouver", "2026-12-03T09:00:00"),
            Some("2026-12-03T16:00:00Z".parse().unwrap())
        );
        // Also where that change lies more than ten years after the latest
        // block: a list that stopped in 2022 left every later summer, and
        // every day from March 2026, on -08.
        let vancouver = vtimezone_spanning("America/Vancouver", 2005, 2012).unwrap();
        assert!(!vancouver.contains("RRULE"), "{vancouver}");
        assert_eq!(onsets(&vancouver).last(), Some(&"20261101T020000"));
        for (local, utc) in [
            ("2024-07-01T09:00:00", "2024-07-01T16:00:00Z"),
            ("2024-12-02T09:00:00", "2024-12-02T17:00:00Z"),
            ("2027-12-01T09:00:00", "2027-12-01T16:00:00Z"),
        ] {
            assert_eq!(
                resolved(&vancouver, "America/Vancouver", local),
                Some(utc.parse().unwrap()),
                "{local}"
            );
        }

        // St. John's changed at 00:01 in March 2011 and at 02:00 after: the
        // rule starts in 2012, at 02:00.
        let st_johns = vtimezone_spanning("America/St_Johns", 2009, 2012).unwrap();
        assert!(st_johns.contains("DTSTART:20120311T020000"), "{st_johns}");
        assert_eq!(
            resolved(&st_johns, "America/St_Johns", "2030-03-10T01:30:00"),
            Some("2030-03-10T05:00:00Z".parse().unwrap())
        );

        // A zone whose changes never settle (Gaza tracks Ramadan): every
        // change to ten years after the last year, as before.
        let gaza = vtimezone_spanning("Asia/Gaza", 2020, 2022).unwrap();
        assert!(!gaza.contains("RRULE"), "{gaza}");
        assert!(onsets(&gaza).last().unwrap().starts_with("2032"), "{gaza}");
        // Nor do Jerusalem's: its spring change falls on the Friday on or
        // after March 23, in the fourth or the last week. That the years from
        // 2097 to 2100 happen to agree makes no rule.
        let jerusalem = vtimezone_spanning("Asia/Jerusalem", 2015, 2020).unwrap();
        assert!(!jerusalem.contains("RRULE"), "{jerusalem}");
        assert!(
            onsets(&jerusalem).last().unwrap().starts_with("2030"),
            "{jerusalem}"
        );
    }

    #[test]
    fn india_half_hour_offset_formats_correctly() {
        let vtz = vtimezone_for("Asia/Kolkata", 2026).expect("Kolkata resolves");
        let std = sub(&vtz, "STANDARD").expect("has STANDARD");
        assert_eq!(line(std, "TZOFFSETTO:"), Some("+0530"));
    }

    #[test]
    fn fmt_offset_covers_sign_and_half_hours() {
        assert_eq!(fmt_offset(0), "+0000");
        assert_eq!(fmt_offset(3600), "+0100");
        assert_eq!(fmt_offset(-5 * 3600), "-0500");
        assert_eq!(fmt_offset(5 * 3600 + 30 * 60), "+0530");
        assert_eq!(fmt_offset(-(3 * 3600 + 30 * 60)), "-0330");
    }

    #[test]
    fn nth_weekday_classifies_ordinals_and_last() {
        // 2nd Sunday of March 2026 = the 8th.
        assert_eq!(
            nth_weekday(NaiveDate::from_ymd_opt(2026, 3, 8).unwrap()),
            (2, "SU")
        );
        // 1st Sunday of November 2026 = the 1st.
        assert_eq!(
            nth_weekday(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()),
            (1, "SU")
        );
        // Last Sunday of March 2026 = the 29th → last, not 5th.
        assert_eq!(
            nth_weekday(NaiveDate::from_ymd_opt(2026, 3, 29).unwrap()),
            (-1, "SU")
        );
        // Last Sunday of October 2026 = the 25th (a 31-day month) → last.
        assert_eq!(
            nth_weekday(NaiveDate::from_ymd_opt(2026, 10, 25).unwrap()),
            (-1, "SU")
        );
    }
}
