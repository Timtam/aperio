//! The clock a series repeats on, read from the zone name it stores.
//!
//! A recurring event stores the IANA zone of its start, or none. With a zone it
//! repeats on that zone's wall clock, so 09:00 stays 09:00 across a clock
//! change; without one it repeats on UTC. Which stored names count as a zone
//! used to be answered three ways: the views took every name but `UTC`, the
//! reminders trimmed the name and knew it only in its exact case, and a new
//! series was stamped with whatever the device reported. A series Exchange
//! stored as `Etc/UTC` took the zoned path in the views.
//!
//! One rule now, for the views, the reminders and the device's own zone
//! (DESIGN-series-time-zone.md, "UTC und Anbieter"; decided 2026-09-14):
//!
//! - A name counts only if tzdata knows it, ignoring ASCII case and nothing
//!   else. `europe/berlin` is Berlin; ` Europe/Berlin `, a Windows name, an
//!   offset such as `+05:30` and a zone newer than [`TZDATA_VERSION`] are not
//!   zones, and such a series repeats on UTC everywhere.
//! - The eighteen names tzdata gives UTC — `Etc/UTC`, `Etc/GMT` and every link
//!   to either (`UTC`, `GMT`, `Zulu`, `Etc/Universal`, …) — are no zone either.
//!   `Etc/GMT+8` is a zone.
//!
//! The names are generated into `series_clock/zone_names.rs` by
//! `cargo xtask tz-list` from the names jiff-tzdb bundles and the `backward`
//! and `etcetera` files pinned in `tzdata/`, rather than read through a zone
//! dependency here: this crate needs names and links, not offsets, and twelve
//! adapter repositories and the WebAssembly module compile it. Every zone
//! reads its offsets from that same bundled release (`cal_core::Zone`, behind
//! the `zones` feature), so every zone [`canonical_zone`] returns is one
//! `Zone::named` knows. `Zone::named` takes names in their exact case only (and
//! jiff's own lookup, which ignores case, would also take `Factory` and
//! `Etc/Unknown`): a Rust caller that reads a stored series' zone resolves it
//! through [`canonical_zone`] first — `cal_core::zone_of` does both — as
//! host-core's reminders do. The CalDAV, iCal and Graph adapters resolve a
//! stored name through `zone_of` too; iCal keeps the stored spelling on the
//! wire, and Graph is sent it as [`tzdata_spelling`] spells it
//! (DESIGN-series-time-zone.md, "Risiken").
//!
//! Pinned row by row in `tests/fixtures/seriesClock.json`; the `contract`
//! module below reads it, and so does the TypeScript contract test through the
//! WebAssembly door.

#[rustfmt::skip]
mod zone_names;

use std::cmp::Ordering;

use chrono::{DateTime, Utc};
use serde::Serialize;

/// What kind of tzdata name an entry of the table is: a zone, or a link and
/// the reason tzdata keeps it — the section of tzdata's `backward` file that
/// declares it, or `etcetera`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum NameKind {
    /// A zone of its own.
    Zone,
    /// A pre-1993 naming convention: `US/Eastern`, `EST5EDT`.
    Pre1993,
    /// A two-part name renamed to three parts in 1995: `America/Buenos_Aires`.
    Renamed1995,
    /// A place tzdata merged into another whose clocks have agreed since 1970,
    /// and which had a zone.tab line of its own: `Europe/Oslo`.
    MergedZoneTab,
    /// A merged place without a zone.tab line: `America/Montreal`.
    MergedNonZoneTab,
    /// Another name for the same place: `Europe/Kiev`, `Asia/Calcutta`.
    Alternate,
    /// A UTC alias from `etcetera`: `GMT`.
    Etcetera,
}

/// The IANA tzdata release the zone names were generated from.
pub const TZDATA_VERSION: &str = zone_names::TZDATA_VERSION;

/// The zone a tzdata name resolves to, spelled as tzdata spells it, or `None`
/// when tzdata does not know the name.
///
/// ASCII letters match in either case. Nothing is trimmed, and no other
/// character folds: a dotless `ı` is not an `i`. A link resolves to its
/// target — `Asia/Calcutta` is `Asia/Kolkata`, `Europe/Oslo` is
/// `Europe/Berlin`, `UTC` is `Etc/UTC` — and `Etc/GMT+8` is a zone of its own.
pub fn canonical_zone(name: &str) -> Option<&'static str> {
    zone_names::NAMES
        .binary_search_by(|(entry, _, _)| ascii_folded(entry, name))
        .ok()
        .map(|at| zone_names::NAMES[at].1)
}

/// A tzdata name as tzdata spells it, or `None` when tzdata does not know the
/// name: [`canonical_zone`]'s match, but the name itself rather than the zone
/// it resolves to. "europe/berlin" gives "Europe/Berlin", "us/eastern"
/// "US/Eastern" (a link stays a link). For a provider that is handed the name
/// and may not match it in any case.
pub fn tzdata_spelling(name: &str) -> Option<&'static str> {
    zone_names::NAMES
        .binary_search_by(|(entry, _, _)| ascii_folded(entry, name))
        .ok()
        .map(|at| zone_names::NAMES[at].0)
}

/// Every tzdata name with the zone it resolves to and its kind, sorted by the
/// name with ASCII case folded.
pub(crate) fn names() -> &'static [(&'static str, &'static str, NameKind)] {
    zone_names::NAMES
}

/// A listed zone's position in [`listed_zones`], for its id in any ASCII case.
pub(crate) fn listed_position(zone: &str) -> Option<usize> {
    zone_names::LISTED
        .binary_search_by(|entry| ascii_folded(entry, zone))
        .ok()
}

/// The zone a series repeats on, as the series stores it, or `None` when it
/// repeats on UTC: no zone, one of the names tzdata gives UTC, or a name
/// tzdata does not know.
///
/// The stored spelling comes back unchanged, so a surface keeps handing Intl
/// the name it has always handed it; only the question "is this a zone" is
/// answered here. A caller that reads the zone with `cal_core::Zone`, which
/// knows names in their exact case only, resolves it through
/// [`canonical_zone`] first (`cal_core::zone_of`).
pub fn series_clock_zone(tzid: Option<&str>) -> Option<&str> {
    let tzid = tzid?;
    match canonical_zone(tzid)? {
        "Etc/UTC" | "Etc/GMT" => None,
        _ => Some(tzid),
    }
}

/// The canonical zone whose clock a stored name names, or `None` for UTC: no
/// zone, any of the names tzdata gives UTC, and a name tzdata does not know,
/// as a series repeats on it ([`series_clock_zone`]). A link is its zone:
/// `Asia/Calcutta` names `Asia/Kolkata`, `Europe/Kiev` names `Europe/Kyiv`.
/// The core's one reading of a stored name: the zone carry, the group
/// carry, the wall clock, Exchange's writer (`microsoft-zones`,
/// `adapter-ews`), the reminders' expansion (`host-core`) and the event zone
/// form (`event_zone_form`) read through it.
pub fn named_clock(tzid: Option<&str>) -> Option<&'static str> {
    series_clock_zone(tzid).and_then(canonical_zone)
}

/// Whether two stored names are one clock, compared canonically
/// ([`named_clock`]; DESIGN-event-time-zone.md, E9): `Europe/Kiev` beside
/// `Europe/Kyiv` is one clock, and so is none beside `Etc/UTC`, but
/// `Europe/Berlin` beside `Europe/Paris` is two, although their rules agree
/// today. Agreeing rules are a question of their own (decision 120a, the
/// zone list's groups).
pub fn one_clock(a: Option<&str>, b: Option<&str>) -> bool {
    named_clock(a) == named_clock(b)
}

/// The zone a provider's edge of an event is read as: none for a blank name
/// and for the eighteen names tzdata gives UTC, otherwise the name exactly as
/// the provider wrote it, known to tzdata or not (DESIGN-event-time-zone.md,
/// T2, T3).
///
/// A UTC read back is no choice: Google answers `Etc/UTC` for everything
/// Aperio wrote without a zone, Graph `UTC`, and a timestamp in `Z` names none
/// at all. Exchange's Windows ids go through Microsoft's own rule first (the
/// `microsoft-zones` crate, decision 43b), which answers tzdata's canonical
/// spelling. Every other name is kept as read, so a
/// save writes back what was read and the change detection (which compares
/// the names as text, `event_diff`) sees no change nobody made. A name tzdata
/// does not know stays too: the clock it stands for is [`series_clock_zone`]'s
/// question, asked where the zone is used, and dropping it here would write
/// UTC over the provider's zone on the next save.
pub fn read_zone(tzid: Option<&str>) -> Option<&str> {
    let tzid = tzid?;
    if tzid.trim().is_empty() {
        return None;
    }
    match canonical_zone(tzid) {
        Some("Etc/UTC" | "Etc/GMT") => None,
        _ => Some(tzid),
    }
}

/// The zones of an event's two edges as a provider names them, each read by
/// [`read_zone`]: none at both edges for an all-day event (46a), and a
/// missing or blank end has the start's zone, while an end the provider names
/// as UTC has none (DESIGN-event-time-zone.md, T2, T3; "Ohne Rückfrage
/// festgelegt": a missing end has the start's zone). For a provider that
/// hands over plain names; Exchange and Microsoft 365 read their Windows ids
/// through `microsoft_zones::read_edges`, and an iCalendar file reads its
/// `DTEND` through its own rules.
pub fn read_edge_zones<'a>(
    start: Option<&'a str>,
    end: Option<&'a str>,
    all_day: bool,
) -> (Option<&'a str>, Option<&'a str>) {
    if all_day {
        return (None, None);
    }
    let start = read_zone(start);
    let end = match end {
        Some(name) if !name.trim().is_empty() => read_zone(Some(name)),
        _ => start,
    };
    (start, end)
}

/// The zone an event hands a provider for one of its edges when it is
/// written: none for an all-day event, otherwise the zone stored for that edge
/// (`Event::tzid` for the start, `Event::end_tzid` for the end) as stored, for
/// the adapter's own rule (such as [`series_clock_zone`]) to read
/// (DESIGN-event-time-zone.md, T4).
///
/// An all-day event has no zone of its own (DESIGN-series-time-zone.md, 13b;
/// DESIGN-event-time-zone.md, T2), and a zone does harm on the wire: Exchange
/// moves an all-day series to that zone's midnights and stretches it over more
/// days (live test round 2, decision 46a). Every adapter that writes a zone
/// asks this — Exchange, Microsoft 365, Google and CalDAV — so the rule lives
/// here once.
pub fn written_zone(tzid: Option<&str>, all_day: bool) -> Option<&str> {
    if all_day {
        None
    } else {
        tzid
    }
}

/// The clock a series' rule is read on — the answer [`expansion_clock`] gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum ExpansionClock {
    /// UTC: a series with no zone of its own repeats on it.
    Utc,
    /// The wall clock of the zone the series stores, so a time of day survives
    /// a clock change.
    Zone,
    /// The calendar days of the DEVICE: an all-day series repeats on the days
    /// its reader sees.
    DeviceDays,
}

/// Which clock `all_day` and `tzid` make a series repeat on (decision 48a).
///
/// An all-day series names days, not instants, so it repeats on the device's
/// calendar days whatever zone it carries — it carries none of its own (46a),
/// and one a provider added would move the series to that zone's midnights.
/// Read on UTC instead, as Aperio read it until now, a named weekday lands a
/// day late east of Greenwich, and a day of the month can land in the wrong
/// month.
///
/// Only the CHOICE is made here. The device's zone is the caller's to know:
/// the core never reads a clock ([`crate::event_anchor`]), so the host hands
/// its own zone to the expander (host-core's reminders, the views' `Intl`).
pub fn expansion_clock(all_day: bool, tzid: Option<&str>) -> ExpansionClock {
    if all_day {
        ExpansionClock::DeviceDays
    } else if series_clock_zone(tzid).is_some() {
        ExpansionClock::Zone
    } else {
        ExpansionClock::Utc
    }
}

/// Half a day. Two instants this close name the same day of a series of days,
/// and two further apart never do. An occurrence of one is the device's
/// midnight; what another writer stored for that day (midnight in UTC, noon,
/// the midnight of a zone nearby) lies within hours of it, and the next
/// occurrence a whole day away (decision 95).
///
/// Read as days instead, midnight in UTC falls on the day before everywhere
/// west of Greenwich, and an exception would hide a day nobody deleted.
pub(crate) const SAME_DAY_MS: i64 = 12 * 60 * 60 * 1000;

/// Whether two instants name the same occurrence of a series: exactly, and in a
/// series of days (`by_day`) by the day they name.
pub fn same_slot(one: DateTime<Utc>, other: DateTime<Utc>, by_day: bool) -> bool {
    let (one, other) = (one.timestamp_millis(), other.timestamp_millis());
    one == other || (by_day && (one - other).abs() < SAME_DAY_MS)
}

/// The zones outside `Etc/` with a region part, in tzdata's spelling and in
/// the order the names sort with ASCII case folded — the zones a series' zone
/// is chosen from. The region part keeps out the POSIX-style names such as
/// `EST5EDT`, which tzdata 2026d turned from links back into zones.
pub fn listed_zones() -> &'static [&'static str] {
    zone_names::LISTED
}

/// `a` against `b` with ASCII letters lowercased, byte by byte.
fn ascii_folded(a: &str, b: &str) -> Ordering {
    a.bytes()
        .map(|c| c.to_ascii_lowercase())
        .cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
}

#[cfg(test)]
mod clocks {
    use super::*;

    #[test]
    fn named_clock_reads_none_utc_names_and_unknown_names_as_utc() {
        for name in [
            None,
            Some("UTC"),
            Some("Etc/UTC"),
            Some("gmt"),
            Some("Etc/GMT"),
        ] {
            assert_eq!(named_clock(name), None, "{name:?}");
        }
        for name in [Some("Mars/Olympus"), Some(""), Some(" Europe/Berlin")] {
            assert_eq!(named_clock(name), None, "{name:?}");
        }
        assert_eq!(named_clock(Some("europe/berlin")), Some("Europe/Berlin"));
        assert_eq!(named_clock(Some("Asia/Calcutta")), Some("Asia/Kolkata"));
        assert_eq!(named_clock(Some("Etc/GMT+8")), Some("Etc/GMT+8"));
    }

    #[test]
    fn one_clock_resolves_links() {
        assert!(one_clock(Some("Europe/Kiev"), Some("Europe/Kyiv")));
        assert!(one_clock(Some("Asia/Calcutta"), Some("Asia/Kolkata")));
        assert!(one_clock(Some("US/Eastern"), Some("america/new_york")));
    }

    #[test]
    fn one_clock_is_not_same_rules() {
        assert!(!one_clock(Some("Europe/Berlin"), Some("Europe/Paris")));
        assert!(!one_clock(Some("Europe/Berlin"), None));
        assert!(one_clock(None, Some("Etc/UTC")));
        assert!(one_clock(Some("GMT"), Some("Mars/Olympus")));
        assert!(one_clock(None, None));
    }
}

/// The generated table holds what the lookups above assume of it.
#[cfg(test)]
mod table {
    use super::*;

    #[test]
    fn the_names_are_sorted_folded_and_unique_when_folded() {
        for pair in zone_names::NAMES.windows(2) {
            assert_eq!(
                ascii_folded(pair[0].0, pair[1].0),
                Ordering::Less,
                "{:?} does not sort before {:?}",
                pair[0].0,
                pair[1].0,
            );
        }
    }

    #[test]
    fn every_name_resolves_to_a_zone_that_resolves_to_itself() {
        for (name, target, _) in zone_names::NAMES {
            assert_eq!(canonical_zone(name), Some(*target), "{name}");
            assert_eq!(canonical_zone(target), Some(*target), "{name} -> {target}");
        }
    }

    #[test]
    fn a_name_in_any_case_is_spelled_as_tzdata_spells_it() {
        assert_eq!(tzdata_spelling("europe/berlin"), Some("Europe/Berlin"));
        // A link stays a link, in its own case.
        assert_eq!(tzdata_spelling("us/eastern"), Some("US/Eastern"));
        assert_eq!(tzdata_spelling("ETC/UTC"), Some("Etc/UTC"));
        assert_eq!(tzdata_spelling(" Europe/Berlin"), None);
        assert_eq!(tzdata_spelling("Mars/Olympus"), None);
        for (name, _, _) in zone_names::NAMES {
            assert_eq!(tzdata_spelling(name), Some(*name), "{name}");
        }
    }

    #[test]
    fn the_listed_zones_are_the_zones_outside_etc() {
        for pair in zone_names::LISTED.windows(2) {
            assert_eq!(ascii_folded(pair[0], pair[1]), Ordering::Less);
        }
        let zones: Vec<&str> = zone_names::NAMES
            .iter()
            .filter(|(name, target, _)| {
                name == target && name.contains('/') && !name.starts_with("Etc/")
            })
            .map(|(name, _, _)| *name)
            .collect();
        assert_eq!(listed_zones(), zones.as_slice());
        // Named rather than counted: a tzdata release that adds a zone must not
        // turn this red, one that loses these must.
        for zone in [
            "Europe/Berlin",
            "Asia/Kolkata",
            "Europe/Kyiv",
            "America/Argentina/Buenos_Aires",
            "Pacific/Kanton",
        ] {
            assert!(listed_zones().contains(&zone), "{zone} is not listed");
        }
    }

    #[test]
    fn exactly_the_eighteen_utc_names_repeat_on_utc() {
        let mut utc: Vec<&str> = zone_names::NAMES
            .iter()
            .filter(|(_, target, _)| matches!(*target, "Etc/UTC" | "Etc/GMT"))
            .map(|(name, _, _)| *name)
            .collect();
        utc.sort_unstable();
        assert_eq!(
            utc,
            [
                "Etc/GMT",
                "Etc/GMT+0",
                "Etc/GMT-0",
                "Etc/GMT0",
                "Etc/Greenwich",
                "Etc/UCT",
                "Etc/UTC",
                "Etc/Universal",
                "Etc/Zulu",
                "GMT",
                "GMT+0",
                "GMT-0",
                "GMT0",
                "Greenwich",
                "UCT",
                "UTC",
                "Universal",
                "Zulu",
            ],
        );
    }

    #[test]
    fn the_posix_style_names_are_never_listed() {
        // tzdata 2026d turns these from links back into zones; the list keeps
        // the zones with a region part only.
        for name in ["CST6CDT", "EST5EDT", "MST7MDT", "PST8PDT"] {
            assert!(!listed_zones().contains(&name), "{name} is listed");
            assert!(canonical_zone(name).is_some(), "{name} no longer resolves");
        }
    }

    #[test]
    fn every_link_has_a_reason_and_every_zone_is_itself() {
        for (name, target, kind) in zone_names::NAMES {
            assert_eq!(
                name == target,
                *kind == NameKind::Zone,
                "{name} -> {target} ({kind:?})"
            );
        }
        // Named, one link per kind: a reader that lost a section fails here.
        for (name, kind) in [
            ("US/Eastern", NameKind::Pre1993),
            ("America/Buenos_Aires", NameKind::Renamed1995),
            ("Europe/Oslo", NameKind::MergedZoneTab),
            ("America/Montreal", NameKind::MergedNonZoneTab),
            ("Europe/Kiev", NameKind::Alternate),
            ("GMT", NameKind::Etcetera),
        ] {
            let found = zone_names::NAMES
                .iter()
                .find(|(entry, _, _)| *entry == name)
                .map(|(_, _, kind)| *kind);
            assert_eq!(found, Some(kind), "{name}");
        }
    }

    /// Decision 46a: an all-day event writes no zone, whatever it stores; any
    /// other event hands the zone of each edge on unchanged, in its own
    /// spelling (T4).
    #[test]
    fn an_all_day_event_writes_no_zone() {
        for tzid in [
            Some("Europe/Berlin"),
            Some("asia/calcutta"),
            Some("UTC"),
            Some("Mars/Olympus"),
            None,
        ] {
            assert_eq!(written_zone(tzid, true), None, "all-day {tzid:?}");
            assert_eq!(written_zone(tzid, false), tzid, "timed {tzid:?}");
        }
    }

    /// T2, T3: what a provider names an edge is read as no zone where it is
    /// blank or one of tzdata's names for UTC, and otherwise kept exactly as
    /// written, known or not, in its own case.
    #[test]
    fn a_read_zone_drops_only_blank_names_and_utc() {
        let utc_names: Vec<&str> = zone_names::NAMES
            .iter()
            .filter(|(_, target, _)| matches!(*target, "Etc/UTC" | "Etc/GMT"))
            .map(|(name, _, _)| *name)
            .collect();
        assert_eq!(utc_names.len(), 18, "tzdata's names for UTC");
        for name in utc_names {
            assert_eq!(read_zone(Some(name)), None, "{name}");
            let lower = name.to_ascii_lowercase();
            assert_eq!(read_zone(Some(&lower)), None, "{lower}");
        }
        for blank in ["", " ", "\t"] {
            assert_eq!(read_zone(Some(blank)), None, "{blank:?}");
        }
        assert_eq!(read_zone(None), None);
        for kept in [
            "Europe/Berlin",
            "europe/berlin",
            "Asia/Calcutta",
            "Etc/GMT+8",
            "Mars/Olympus",
            "W. Europe Standard Time",
            " Europe/Berlin ",
        ] {
            assert_eq!(read_zone(Some(kept)), Some(kept), "{kept}");
        }
    }

    /// T3: both edges of an event, each by `read_zone`; a missing or blank
    /// end has the start's zone, an end named UTC has none, and an all-day
    /// event has none at either edge.
    #[test]
    fn the_edges_of_an_event_read_their_zones() {
        let berlin = Some("Europe/Berlin");
        assert_eq!(read_edge_zones(berlin, None, false), (berlin, berlin));
        for blank in ["", " ", "\t"] {
            assert_eq!(
                read_edge_zones(berlin, Some(blank), false),
                (berlin, berlin),
                "{blank:?}"
            );
        }
        assert_eq!(read_edge_zones(berlin, Some("UTC"), false), (berlin, None));
        assert_eq!(
            read_edge_zones(Some("Etc/UTC"), Some("America/New_York"), false),
            (None, Some("America/New_York"))
        );
        assert_eq!(read_edge_zones(Some("UTC"), None, false), (None, None));
        assert_eq!(
            read_edge_zones(Some("Mars/Olympus"), Some("europe/berlin"), false),
            (Some("Mars/Olympus"), Some("europe/berlin"))
        );
        assert_eq!(
            read_edge_zones(berlin, Some("America/New_York"), true),
            (None, None)
        );
        assert_eq!(read_edge_zones(None, None, false), (None, None));
    }

    #[test]
    fn the_tzdata_release_is_recorded() {
        assert!(!TZDATA_VERSION.is_empty());
    }
}

/// The rule against `tests/fixtures/seriesClock.json`.
#[cfg(test)]
mod contract {
    use super::*;
    use serde_json::Value;

    const CONTRACT: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/seriesClock.json"
    ));

    fn section(name: &str) -> Vec<Value> {
        let doc: Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        doc[name]
            .as_array()
            .unwrap_or_else(|| panic!("{name} is an array"))
            .clone()
    }

    #[test]
    fn every_series_clock_row_holds() {
        let rows = section("seriesClockZone");
        // Anti-silence: the rows the rule turns on, by input.
        for tzid in [
            "etc/utc",
            "GMT+0",
            " UTC",
            "Etc/Unıversal",
            "Asia/Calcutta",
            "Europe/Oslo",
            "Etc/GMT+8",
            "+05:30",
            "europe/berlin",
        ] {
            assert!(
                rows.iter().any(|r| r["tzid"].as_str() == Some(tzid)),
                "the contract lost the {tzid:?} row",
            );
        }
        for row in &rows {
            let tzid = row["tzid"].as_str();
            assert_eq!(
                series_clock_zone(tzid),
                row["zone"].as_str(),
                "{tzid:?}: {}",
                row["note"].as_str().unwrap_or(""),
            );
        }
    }

    #[test]
    fn every_canonical_zone_row_holds() {
        let rows = section("canonicalZone");
        for name in [
            "asia/calcutta",
            "Europe/Oslo",
            "Etc/GMT+8",
            "UTC",
            "Etc/Unıversal",
            "",
        ] {
            assert!(
                rows.iter().any(|r| r["name"].as_str() == Some(name)),
                "the contract lost the {name:?} row",
            );
        }
        for row in &rows {
            let name = row["name"].as_str().expect("every row names a zone");
            assert_eq!(
                canonical_zone(name),
                row["canonical"].as_str(),
                "{name:?}: {}",
                row["note"].as_str().unwrap_or(""),
            );
        }
    }

    #[test]
    fn every_expansion_clock_row_holds() {
        let rows = section("expansionClock");
        // Anti-silence: an all-day series answers the same however it is
        // spelled, and a timed one still asks the zone rule.
        assert!(
            rows.iter()
                .any(|r| r["allDay"] == true && r["tzid"].as_str() == Some("Europe/Berlin")),
            "the contract lost the all-day row that carries a zone",
        );
        assert!(
            rows.iter()
                .any(|r| r["allDay"] == false && r["clock"].as_str() == Some("zone")),
            "the contract lost the timed row that repeats on its zone",
        );
        for row in &rows {
            let all_day = row["allDay"].as_bool().expect("every row says all-day");
            let tzid = row["tzid"].as_str();
            assert_eq!(
                serde_json::json!(expansion_clock(all_day, tzid)),
                row["clock"].as_str().expect("every row names a clock"),
                "all_day={all_day} {tzid:?}: {}",
                row["note"].as_str().unwrap_or(""),
            );
        }
    }
}
