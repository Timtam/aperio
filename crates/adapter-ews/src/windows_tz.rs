//! Windows ↔ tzdata time-zone names for Exchange.
//!
//! Exchange (EWS) names a series' zone by its WINDOWS id ("W. Europe Standard
//! Time"); the rest of Aperio speaks tzdata ("Europe/Berlin"). The translation
//! is the Unicode CLDR `windowsZones` mapping in the core
//! (`cal_core::windows_zone`), which the iCalendar reader shares. This module
//! holds Exchange's own rules on top of it: which id means no zone, and which
//! zone Exchange cannot store.
//!
//! ## Reading a series' zone
//!
//! A series created without a zone comes back from Exchange with the start zone
//! `Greenwich Standard Time` and the end zone `tzone://Microsoft/Utc` (live
//! test, DESIGN-series-time-zone.md stage 4). That end zone means no zone
//! (decision 43b). Otherwise the start zone's id reads as the zone of its
//! default ("001") row, in tzdata's canonical spelling: `India Standard Time`
//! is `Asia/Kolkata`, not CLDR's `Asia/Calcutta`. Exchange keeps one id for a
//! group of cities on one clock, so a Vienna series reads back as Berlin. The
//! id `UTC` and a UTC name of tzdata mean no zone. An id the table does not
//! know that is tzdata's own name (236) — the TZID Exchange keeps for an
//! imported file's series (I6) — reads as that zone. An id nothing names whose
//! definition Exchange sends beside it (`Customized Time Zone`, decision 232,
//! or an id only a server's registry has) reads as the tzdata zone that runs
//! that clock ([`read_series_definition`], `cal_core::zone_with_clock`, decision
//! 279): the device's own zone where it does, else the first Windows id's
//! default zone, else the first listed zone (Toni, 2026-11-09). An unknown id
//! without its definition, a definition that cannot be read and one no zone
//! runs mean no zone: the series repeats in UTC.
//!
//! ## Writing a zone
//!
//! A series' stored zone goes through the core's one rule for zones first
//! (`cal_core::series_clock_zone`, then `cal_core::canonical_zone`): no zone, a
//! UTC name or a name tzdata does not know writes no zone (decisions 14a, 26a);
//! any spelling of a zone writes that zone's id, `Asia/Calcutta` as
//! `India Standard Time`, and a merged place its target's (25b).
//!
//! A zone Exchange cannot store (22a) refuses the write by name, where the
//! zone would go out and the server does not already hold it (decision 98a):
//! CLDR has no id for it, CLDR's id runs another clock than the zone in the
//! five years after the pinned release, or the server does not know the id
//! (41a). A server refuses an id it does not know with `ErrorTimeZone`, and
//! the whole save fails; Exchange 2019 does not know `Sao Tome Standard
//! Time`. Written without a zone, as before 98a, the series stood on UTC.
//!
//! ## The translation id
//!
//! Events the host caches were translated with one table, one tzdata release,
//! one clock-guard window and one reading rule. [`translation_id`] names all
//! four: the generated table's `TABLE_ID`, which the generator derives from
//! the table's rows; its `TZDATA_VERSION` and `CLOCKS_COMPARED_FROM`, because
//! a series on a zone Exchange defines in full is matched to a tzdata zone by
//! its clock (decision 232), and new data or a new window can match another
//! zone without any row changing; and [`READ_RULE`], which is bumped
//! by hand whenever the way an id becomes a series' zone changes outside the
//! table — here in [`read_series_zone`], or in the read path of `mapping.rs` —
//! or a cached item otherwise turns into a different event.
//! The EWS delta sync compares it with the one in the host's token and emits
//! every cached item again when they differ.

pub use cal_core::windows_zone::{CLDR_RELEASE, TZDATA_VERSION};

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, Utc};

use crate::zone_definition::{ZoneDefinition, ZoneRules};

use cal_core::windows_zone::{
    folded, lookup, CLOCKS_COMPARED_FROM, OTHER_CLOCK, TABLE_ID, UNMAPPED, WINDOWS_ZONES,
    ZONE_WINDOWS,
};

/// The reading rule's version. Bump it when an id read from Exchange becomes
/// a series' zone differently without the generated table changing, or when
/// a cached item turns into an event differently, so every cached event is
/// translated again.
///
/// 1: stage 4 — an id reads as its 001 zone, canonical; `UTC` and unknown ids
/// are no zone.
/// 2: stage 4 review — the end zone `tzone://Microsoft/Utc` means no zone.
/// 3: a series' `EndDate` reads as its date whatever zone Exchange appends
/// ("2026-11-05Z", "2026-11-05-05:00"). Before, such a rule was unreadable,
/// and the series showed only at its master's start.
/// 4: an all-day boundary reads in its own zone (the end in the end zone,
/// decision 233), in a zone whose id is tzdata's own name (236), and in a
/// zone Exchange defines in full (232, 239).
/// 5: a series' start zone whose id is tzdata's own name (236) reads as that
/// zone, as Exchange keeps an imported file's TZID (I6, live run 130307).
/// Before, such a series repeated in UTC.
/// 6: a series' start zone Exchange defines in full (232) reads as the zone
/// that runs its clock ([`read_series_definition`]). Before, such a series
/// repeated in UTC, an hour off in summer.
/// 7: a series' end date reads back as the end of that day on the series'
/// clock (DESIGN-series-time-zone.md 107b), which changes the UNTIL of every
/// series ending at the hour the 105a guard reads as a cut: New York 19:00
/// (20:00 in summer), Berlin 01:00 (02:00).
/// 8: a series' start and end zone ids are trimmed, as every other reader
/// trims them. Before, a padded Windows id read as no zone, and the series
/// repeated in UTC.
pub const READ_RULE: u32 = 8;

/// The end zone Exchange stores for a series created without a zone.
const NO_ZONE_END: &str = "tzone://Microsoft/Utc";

/// Which translation cached events were made with: the table's rows, the
/// tzdata release and clock-guard window behind them, and the reading rule.
pub fn translation_id() -> String {
    let (y, m, d) = CLOCKS_COMPARED_FROM;
    format!("{TABLE_ID}.{TZDATA_VERSION}.{y:04}{m:02}{d:02}.{READ_RULE}")
}

/// What a Windows zone id read from Exchange means for a series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowsZoneRead {
    /// A zone, in tzdata's canonical spelling.
    Zone(&'static str),
    /// No zone, so the series repeats in UTC: the id `UTC`, or a series
    /// Exchange marks as created without a zone.
    Utc,
    /// An id the table does not know and that is not tzdata's own name either:
    /// empty, a custom definition's (`Customized Time Zone`), an id only a
    /// server's registry has (`Kamchatka Standard Time`), or an invented one.
    /// No zone either, unless Exchange sends the definition beside it
    /// ([`read_series_definition`]).
    Unknown,
}

/// What Exchange gets for a series' stored zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowsZoneWrite {
    /// StartTimeZone and EndTimeZone with this id.
    Id(&'static str),
    /// No zone: none is stored, a UTC name, or a name tzdata does not know. The
    /// series repeats in UTC.
    NoZone,
    /// A zone Exchange cannot store; the write is refused by name (98a).
    NotStorable {
        zone: &'static str,
        reason: NotStorable,
    },
}

/// Why Exchange cannot store a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotStorable {
    /// CLDR has no Windows id for it.
    NoWindowsZone,
    /// CLDR's id for it runs another clock in the years after the pinned
    /// release, so Exchange would store another zone than the one chosen.
    OtherClock { windows: &'static str },
    /// The server does not know CLDR's id for it, and would refuse the save.
    NotOnServer { windows: &'static str },
}

impl NotStorable {
    /// The machine word the refusal carries for the log
    /// ([`cal_core::WriteRefusal::SeriesZoneNotStorable`]).
    pub fn token(self) -> &'static str {
        match self {
            Self::NoWindowsZone => "no-windows-zone",
            Self::OtherClock { .. } => "other-clock",
            Self::NotOnServer { .. } => "not-on-server",
        }
    }

    /// The refusal of a write that would store `zone`, a canonical tzdata
    /// name, for this reason (decision 98a): its message carries the zone and
    /// this word.
    pub fn refusal(self, zone: &str) -> String {
        cal_core::WriteRefusal::SeriesZoneNotStorable.message(&format!("{zone} {}", self.token()))
    }
}

/// The Windows zone ids one Exchange server knows, from `GetServerTimeZones`,
/// compared in ASCII case folded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerTimeZones(BTreeSet<String>);

impl ServerTimeZones {
    pub fn new<I, S>(ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Self(
            ids.into_iter()
                .map(|id| id.as_ref().to_ascii_lowercase())
                .collect(),
        )
    }

    /// Whether the server knows `windows`.
    pub fn knows(&self, windows: &str) -> bool {
        self.0.contains(&windows.to_ascii_lowercase())
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A Windows zone id as Exchange reports it, in any ASCII case.
pub fn read_windows_zone(id: &str) -> WindowsZoneRead {
    match lookup(WINDOWS_ZONES, id) {
        Some(zone) if cal_core::series_clock_zone(Some(zone)).is_none() => WindowsZoneRead::Utc,
        Some(zone) => WindowsZoneRead::Zone(zone),
        None => WindowsZoneRead::Unknown,
    }
}

/// A series' zone from the StartTimeZone and EndTimeZone ids Exchange reports.
/// The end zone `tzone://Microsoft/Utc`, in any ASCII case, means no zone
/// whatever the start zone is (43b); otherwise the start id is read — a
/// Windows id through the table, else an id that is tzdata's own name (236),
/// as Exchange keeps the TZID of an imported file's series (I6) — and `None`
/// means Exchange reported no start zone.
pub fn read_series_zone(start: Option<&str>, end: Option<&str>) -> Option<WindowsZoneRead> {
    // Trimmed, as `id_names_a_clock` and `made_without_zone` read them: a
    // padded id must not lose its definition there and find no zone here
    // (review round 1).
    if end.is_some_and(|end| end.trim().eq_ignore_ascii_case(NO_ZONE_END)) {
        return Some(WindowsZoneRead::Utc);
    }
    start.map(str::trim).map(|id| match read_windows_zone(id) {
        WindowsZoneRead::Unknown => read_tzdata_name(id),
        read => read,
    })
}

/// An id that is tzdata's own name, in any ASCII case, as its canonical zone;
/// a UTC name is no zone.
fn read_tzdata_name(id: &str) -> WindowsZoneRead {
    match cal_core::canonical_zone(id.trim()) {
        Some(zone) if cal_core::series_clock_zone(Some(zone)).is_none() => WindowsZoneRead::Utc,
        Some(zone) => WindowsZoneRead::Zone(zone),
        None => WindowsZoneRead::Unknown,
    }
}

/// A series' zone from the definition Exchange sends of it (decision 232): the
/// tzdata zone that runs the definition's clock over the
/// [`cal_core::clock_window`] of a series first starting at `first_start`.
/// `device` is the device's own zone, which comes first where it runs that
/// clock. A definition that reads +00:00 throughout is no zone; one that
/// cannot be read, or that no zone runs, is [`WindowsZoneRead::Unknown`].
///
/// Remembered per definition, first start and device zone: the reminder scan
/// reads every cached item again every few minutes, and the comparison walks
/// five years of days per candidate zone. The first start is part of the
/// answer, not only of the window: the zone must read the definition's
/// offset at it.
pub fn read_series_definition(
    definition: &ZoneDefinition,
    first_start: DateTime<Utc>,
    device: Option<&str>,
) -> WindowsZoneRead {
    type Key = (ZoneDefinition, DateTime<Utc>, Option<String>);
    static READ: OnceLock<Mutex<HashMap<Key, WindowsZoneRead>>> = OnceLock::new();
    let key = (definition.clone(), first_start, device.map(str::to_string));
    let read = READ.get_or_init(Default::default);
    if let Some(known) = read.lock().ok().and_then(|known| known.get(&key).copied()) {
        return known;
    }
    let answer = match ZoneRules::try_from(definition) {
        Ok(rules) => match cal_core::zone_with_clock(&rules, first_start, device) {
            cal_core::ClockMatch::Zone(zone) => WindowsZoneRead::Zone(zone),
            cal_core::ClockMatch::Utc => WindowsZoneRead::Utc,
            cal_core::ClockMatch::NoZone => WindowsZoneRead::Unknown,
        },
        Err(error) => {
            tracing::warn!(
                target: "adapter_ews::zones",
                %error,
                "an Exchange zone definition cannot be read; the series repeats in UTC",
            );
            WindowsZoneRead::Unknown
        }
    };
    if let Ok(mut known) = read.lock() {
        known.insert(key, answer);
    }
    answer
}

/// The Windows id Exchange gets for a series' stored zone. `server` is the
/// list the server knows; `None`, or an empty list, when it could not be asked.
pub fn windows_zone_for(tzid: Option<&str>, server: Option<&ServerTimeZones>) -> WindowsZoneWrite {
    let Some(zone) = cal_core::series_clock_zone(tzid).and_then(cal_core::canonical_zone) else {
        return WindowsZoneWrite::NoZone;
    };
    if let Some(windows) = lookup(ZONE_WINDOWS, zone) {
        return match server {
            Some(server) if !server.is_empty() && !server.knows(windows) => {
                WindowsZoneWrite::NotStorable {
                    zone,
                    reason: NotStorable::NotOnServer { windows },
                }
            }
            _ => WindowsZoneWrite::Id(windows),
        };
    }
    let reason = if let Some(windows) = lookup(OTHER_CLOCK, zone) {
        NotStorable::OtherClock { windows }
    } else {
        if UNMAPPED.binary_search_by(|z| folded(z, zone)).is_err() {
            // The generator places every zone of its tzdata in one of the three
            // lists, and CI's `windows-zones --check` holds the committed table
            // to that. A zone in none of them means a table generated from
            // another tzdata release than the core's.
            tracing::warn!(
                target: "adapter_ews::zones",
                zone,
                table = TZDATA_VERSION,
                core = cal_core::TZDATA_VERSION,
                "the Exchange zone table has no row for this zone",
            );
        }
        NotStorable::NoWindowsZone
    };
    WindowsZoneWrite::NotStorable { zone, reason }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const CONTRACT: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/windowsZones.json"
    ));

    /// The rows the rules turn on, by name: a row that goes missing from the
    /// fixture fails here by its name, and a row not named here fails too.
    const MUST_RUN: &[&str] = &[
        "berlin-default",
        "vienna-member",
        "lowercase-berlin",
        "device-spelling-calcutta",
        "merged-oslo",
        "merged-amsterdam-takes-brussels",
        "merged-copenhagen-takes-berlin",
        "kyiv-only-through-kiev",
        "kanton-through-enderbury",
        "chihuahua-cldr43",
        "almaty-cldr45",
        "beirut-middle-east",
        "coyhaique-cldr48",
        "etc-gmt-minus-1",
        "troll-no-windows-zone",
        "scoresbysund-other-clock",
        "utc-name-utc",
        "utc-name-gmt",
        "utc-name-etc-zulu",
        "unknown-name",
        "offset-string",
        "padded-berlin",
        "no-tzid",
        "w-europe-berlin",
        "lowercase-id",
        "india-kolkata",
        "fle-kyiv",
        "greenwich-abidjan",
        "greenwich-created-without-zone",
        "utc-end-zone-in-any-case",
        "utc-is-no-zone",
        "utc-minus-02-etc",
        "mountain-mexico-mazatlan",
        "central-asia-bishkek",
        "middle-east-beirut",
        "kamchatka-registry-only",
        "lebanon-not-an-id",
        "custom-definition",
        "empty-id",
        "tzdata-name-berlin",
        "tzdata-name-any-case",
        "tzdata-name-link",
        "tzdata-name-utc",
    ];

    fn written(write: WindowsZoneWrite) -> Value {
        match write {
            WindowsZoneWrite::Id(id) => json!({ "id": id }),
            WindowsZoneWrite::NoZone => json!({ "no_zone": true }),
            WindowsZoneWrite::NotStorable {
                reason: NotStorable::NoWindowsZone,
                ..
            } => json!({ "not_storable": "no_windows_zone" }),
            WindowsZoneWrite::NotStorable {
                reason: NotStorable::OtherClock { windows },
                ..
            } => json!({ "not_storable": "other_clock", "windows": windows }),
            WindowsZoneWrite::NotStorable {
                reason: NotStorable::NotOnServer { windows },
                ..
            } => json!({ "not_storable": "not_on_server", "windows": windows }),
        }
    }

    fn read(read: WindowsZoneRead) -> Value {
        match read {
            WindowsZoneRead::Zone(zone) => json!({ "zone": zone }),
            WindowsZoneRead::Utc => json!({ "utc": true }),
            WindowsZoneRead::Unknown => json!({ "unknown": true }),
        }
    }

    #[test]
    fn every_contract_row_holds() {
        let doc: Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let mut seen = Vec::new();
        for row in doc["write"].as_array().expect("write rows") {
            let name = row["name"].as_str().expect("a row name");
            seen.push(name);
            assert_eq!(
                written(windows_zone_for(row["tzid"].as_str(), None)),
                row["expect"],
                "{name}: {}",
                row["note"]
            );
        }
        for row in doc["read"].as_array().expect("read rows") {
            let name = row["name"].as_str().expect("a row name");
            seen.push(name);
            let id = row["windows"].as_str().expect("a Windows id");
            let zone = read_series_zone(Some(id), row["end"].as_str()).expect("a start zone");
            assert_eq!(read(zone), row["expect"], "{name}: {}", row["note"]);
        }
        for name in MUST_RUN {
            assert!(seen.contains(name), "the contract lost the {name} row");
        }
        for name in &seen {
            assert!(
                MUST_RUN.contains(name),
                "{name} is not in MUST_RUN: name it there, so losing it is loud"
            );
        }
    }

    /// A padded id reads as the zone it names, and a padded end marker as no
    /// zone, as every other reader trims them (review round 1).
    #[test]
    fn padded_ids_read_as_their_zone() {
        assert_eq!(
            read_series_zone(Some(" W. Europe Standard Time "), None),
            Some(WindowsZoneRead::Zone("Europe/Berlin"))
        );
        assert_eq!(
            read_series_zone(Some(" europe/berlin "), None),
            Some(WindowsZoneRead::Zone("Europe/Berlin"))
        );
        assert_eq!(
            read_series_zone(
                Some("W. Europe Standard Time"),
                Some(" tzone://Microsoft/Utc ")
            ),
            Some(WindowsZoneRead::Utc)
        );
    }

    #[test]
    fn a_series_without_a_start_zone_has_none() {
        assert_eq!(read_series_zone(None, None), None);
        // The end marker alone still says: no zone.
        assert_eq!(
            read_series_zone(None, Some(NO_ZONE_END)),
            Some(WindowsZoneRead::Utc)
        );
    }

    #[test]
    fn an_id_the_server_does_not_know_is_not_written() {
        // Exchange 2019 (build 15.2.2562) knows 140 ids but not São Tomé's.
        let server = ServerTimeZones::new(["W. Europe Standard Time", "UTC"]);
        assert_eq!(
            windows_zone_for(Some("Europe/Berlin"), Some(&server)),
            WindowsZoneWrite::Id("W. Europe Standard Time")
        );
        assert_eq!(
            windows_zone_for(Some("Africa/Sao_Tome"), Some(&server)),
            WindowsZoneWrite::NotStorable {
                zone: "Africa/Sao_Tome",
                reason: NotStorable::NotOnServer {
                    windows: "Sao Tome Standard Time"
                },
            }
        );
        // In any ASCII case.
        let lower = ServerTimeZones::new(["w. europe standard time"]);
        assert!(lower.knows("W. Europe Standard Time"));
        // A server that could not be asked, or answered with nothing, does not
        // stop a zone: the CLDR id is written as before.
        assert_eq!(
            windows_zone_for(Some("Africa/Sao_Tome"), Some(&ServerTimeZones::default())),
            WindowsZoneWrite::Id("Sao Tome Standard Time")
        );
        assert_eq!(
            windows_zone_for(Some("Africa/Sao_Tome"), None),
            WindowsZoneWrite::Id("Sao Tome Standard Time")
        );
    }

    #[test]
    fn the_translation_id_names_the_table_and_the_reading_rule() {
        let (y, m, d) = CLOCKS_COMPARED_FROM;
        assert_eq!(
            translation_id(),
            format!("{TABLE_ID}.{TZDATA_VERSION}.{y:04}{m:02}{d:02}.{READ_RULE}")
        );
        assert_eq!(
            translation_id(),
            format!("{TABLE_ID}.2026f.20261021.{READ_RULE}")
        );
        assert_eq!(TABLE_ID.len(), 16);
        assert!(TABLE_ID.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn every_listed_zone_is_written_or_named_as_unstorable() {
        let mut unstorable = Vec::new();
        for listed in cal_core::listed_zones() {
            match windows_zone_for(Some(listed), None) {
                WindowsZoneWrite::Id(_) => {}
                WindowsZoneWrite::NotStorable { zone, .. } => unstorable.push(zone),
                WindowsZoneWrite::NoZone => panic!("{listed} is a listed zone, not UTC"),
            }
        }
        // A change here is a CLDR or tzdata update, and asks decision 22a
        // again: these zones are marked in an Exchange calendar's list and
        // cannot be chosen there.
        assert_eq!(
            unstorable,
            [
                "America/Scoresbysund",
                "Antarctica/Casey",
                "Antarctica/Troll",
                "Antarctica/Vostok",
            ]
        );
    }

    /// CLDR release-49: British Columbia, Alberta (with Inuvik) and Manitoba
    /// kept their summer offsets from 2026-11-01 (tzdata 2026b-2026e) and got
    /// Windows ids of their own, read and written both ways.
    #[test]
    fn the_canadian_zones_that_stopped_changing_have_ids_of_their_own() {
        for (zone, windows) in [
            ("America/Vancouver", "British Columbia Standard Time"),
            ("America/Edmonton", "Alberta Standard Time"),
            ("America/Inuvik", "Alberta Standard Time"),
            ("America/Winnipeg", "Manitoba Standard Time"),
        ] {
            assert_eq!(
                windows_zone_for(Some(zone), None),
                WindowsZoneWrite::Id(windows),
                "{zone}"
            );
        }
        for (windows, zone) in [
            ("British Columbia Standard Time", "America/Vancouver"),
            ("Alberta Standard Time", "America/Edmonton"),
            ("Manitoba Standard Time", "America/Winnipeg"),
        ] {
            assert_eq!(
                read_windows_zone(windows),
                WindowsZoneRead::Zone(zone),
                "{windows}"
            );
        }
    }

    /// The POSIX-style names are zones of their own since tzdata 2026d, and
    /// CLDR maps no Windows id to them: a series stored under one goes to
    /// Exchange without a zone, as tzdata reads it (Toni, 2026-11-21).
    #[test]
    fn a_posix_style_zone_has_no_windows_id() {
        for zone in ["EST5EDT", "CST6CDT", "MST7MDT", "PST8PDT"] {
            assert!(
                matches!(
                    windows_zone_for(Some(zone), None),
                    WindowsZoneWrite::NotStorable {
                        reason: NotStorable::NoWindowsZone,
                        ..
                    }
                ),
                "{zone}: {:?}",
                windows_zone_for(Some(zone), None)
            );
        }
    }

    #[test]
    fn every_fixed_offset_zone_is_written() {
        // The 26 zones outside the list that are not UTC names: Etc/GMT-14 to
        // Etc/GMT-1 and Etc/GMT+1 to Etc/GMT+12. Each follows its CLDR row.
        let names = (1..=14)
            .map(|n| format!("Etc/GMT-{n}"))
            .chain((1..=12).map(|n| format!("Etc/GMT+{n}")));
        let mut count = 0;
        for name in names {
            assert_eq!(
                cal_core::canonical_zone(&name),
                Some(name.as_str()),
                "{name} is a zone"
            );
            assert!(
                matches!(windows_zone_for(Some(&name), None), WindowsZoneWrite::Id(_)),
                "{name}: {:?}",
                windows_zone_for(Some(&name), None)
            );
            count += 1;
        }
        assert_eq!(count, 26);
    }

    #[test]
    fn every_windows_id_writes_back_as_itself() {
        for (windows, zone) in WINDOWS_ZONES {
            let want = if *windows == "UTC" {
                WindowsZoneWrite::NoZone
            } else {
                WindowsZoneWrite::Id(windows)
            };
            assert_eq!(
                windows_zone_for(Some(zone), None),
                want,
                "{windows} reads as {zone}"
            );
        }
    }
}
