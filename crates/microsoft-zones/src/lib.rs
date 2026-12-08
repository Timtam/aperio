//! Microsoft's time-zone names and tzdata's, for the two adapters that meet
//! them: Exchange (EWS) and Microsoft 365 (Graph).
//!
//! Both name a zone by its WINDOWS id ("W. Europe Standard Time"); the rest of
//! Aperio speaks tzdata ("Europe/Berlin"). The translation is the Unicode CLDR
//! `windowsZones` mapping in the core (`cal_core::windows_zone`), which the
//! iCalendar reader shares. This crate holds Microsoft's own rules on top of
//! it, once for both adapters (DESIGN-event-time-zone.md, step 3c): which id
//! means no zone, how an event's two zone ids are read, which zone Exchange
//! cannot store, and which ids a server knows. Windows ids are a provider's
//! detail, so the rules live here and not in the core.
//!
//! ## Reading a zone
//!
//! A series created without a zone comes back from Exchange with the start zone
//! `Greenwich Standard Time` and the end zone `tzone://Microsoft/Utc` (live
//! test, DESIGN-series-time-zone.md stage 4). That end zone means no zone
//! (decision 43b), [`is_no_zone_marker`]. Otherwise an id reads as the zone of
//! its default ("001") row, in tzdata's canonical spelling: `India Standard
//! Time` is `Asia/Kolkata`, not CLDR's `Asia/Calcutta`. Exchange keeps one id
//! for a group of cities on one clock, so a Vienna series reads back as
//! Berlin. The id `UTC` and a UTC name of tzdata mean no zone. An id the table
//! does not know that is tzdata's own name (236) — the TZID Exchange keeps for
//! an imported file's series (I6) — reads as that zone ([`read_zone_id`]).
//! Any other id is [`WindowsZoneRead::Unknown`]; an adapter that has the
//! definition beside it may name it by its clock (Exchange, decisions 232 and
//! 279), else it means no zone.
//!
//! [`read_series_zone`] reads a series' clock from its two ids, as Exchange's
//! reader has since stage 4. [`read_edges`] reads both zones of any event, one
//! per edge (DESIGN-event-time-zone.md, T3).
//!
//! ## Writing a zone
//!
//! A stored zone goes through the core's one rule for zones first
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
//! ## The reading rule's version
//!
//! [`READ_RULE`] names how an id becomes a zone here. Each adapter that caches
//! what it read names it beside the table in what it keeps (Exchange through
//! its own `READ_RULE`, which a test there pins to this one), so a change
//! reads every cached event again. Microsoft 365 names its own reading
//! (`READING_RULE` in its mapping) beside the table and this rule, so a
//! change only Graph makes never reads Exchange again
//! (DESIGN-event-time-zone.md, H4).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use cal_core::windows_zone::{
    folded, lookup, OTHER_CLOCK, TZDATA_VERSION, UNMAPPED, WINDOWS_ZONES, ZONE_WINDOWS,
};

/// The version of the reading rule: how an id read from Exchange or Microsoft
/// 365 becomes a zone outside the generated table ([`read_zone_id`],
/// [`read_series_zone`], [`read_edges`], [`is_no_zone_marker`]). Bump it with
/// every change there, and Exchange's `READ_RULE` with it (a test there pins
/// this number).
///
/// 1: step 3c — the rule moved here from the Exchange adapter, unchanged, and
/// [`read_edges`] reads both zones of an event.
pub const READ_RULE: u32 = 1;

/// The end zone Exchange stores for an item created without a zone (43b).
pub const NO_ZONE_END: &str = "tzone://Microsoft/Utc";

/// Whether `id` is the end zone Exchange marks an item created without a zone
/// with (43b): [`NO_ZONE_END`], trimmed, in any ASCII case. ONE predicate for
/// every reader, so a padded or lower-case marker means the same everywhere.
pub fn is_no_zone_marker(id: &str) -> bool {
    id.trim().eq_ignore_ascii_case(NO_ZONE_END)
}

/// What a Windows zone id read from Exchange or Microsoft 365 means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowsZoneRead {
    /// A zone, in tzdata's canonical spelling.
    Zone(&'static str),
    /// No zone, so a series repeats in UTC: the id `UTC`, or a series
    /// Exchange marks as created without a zone.
    Utc,
    /// An id the table does not know and that is not tzdata's own name either:
    /// empty, a custom definition's (`Customized Time Zone`), an id only a
    /// server's registry has (`Kamchatka Standard Time`), or an invented one.
    /// No zone either, unless the adapter has the definition beside it
    /// (Exchange's `read_series_definition`).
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

/// One zone id, trimmed: a Windows id through the table, else an id that is
/// tzdata's own name in any ASCII case (236), as Exchange keeps the TZID of an
/// imported file's series (I6) and Microsoft 365 may answer with an IANA name.
/// The zone comes in tzdata's canonical spelling; a UTC name is no zone.
pub fn read_zone_id(id: &str) -> WindowsZoneRead {
    let id = id.trim();
    match read_windows_zone(id) {
        WindowsZoneRead::Unknown => read_tzdata_name(id),
        read => read,
    }
}

/// A series' zone from the StartTimeZone and EndTimeZone ids Exchange reports.
/// The end zone `tzone://Microsoft/Utc`, in any ASCII case, means no zone
/// whatever the start zone is (43b); otherwise the start id is read
/// ([`read_zone_id`]), and `None` means Exchange reported no start zone.
pub fn read_series_zone(start: Option<&str>, end: Option<&str>) -> Option<WindowsZoneRead> {
    // Trimmed, as `id_names_a_clock` and `made_without_zone` read them: a
    // padded id must not lose its definition there and find no zone here
    // (review round 1).
    if end.is_some_and(is_no_zone_marker) {
        return Some(WindowsZoneRead::Utc);
    }
    start.map(read_zone_id)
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

/// Which edge of an event a zone stands at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// Both zones of an event with times, from the ids its provider reports for
/// its start and its end (DESIGN-event-time-zone.md, T3): the start's zone
/// and the end's, in tzdata's canonical spelling, `None` for no zone.
///
/// - The end marker `tzone://Microsoft/Utc` means no zone at BOTH edges, as
///   for a series (43b).
/// - Each id is read by [`read_zone_id`]; a UTC id has no zone.
/// - Where an edge has no id, a blank one or an [`WindowsZoneRead::Unknown`]
///   one, `define` is asked for that edge: an adapter that has the definition
///   beside the id names the zone by its clock (Exchange, 232/279); one that
///   has none answers `Unknown`. The marker is never asked about.
/// - An end without an id, and without a definition that names a clock, has
///   the start's zone (a missing end has the start's). An end whose id is
///   `UTC` or unknown does not: it has none.
pub fn read_edges(
    start: Option<&str>,
    end: Option<&str>,
    mut define: impl FnMut(Edge) -> WindowsZoneRead,
) -> (Option<&'static str>, Option<&'static str>) {
    if end.is_some_and(is_no_zone_marker) {
        return (None, None);
    }
    let start = read_edge(start, Edge::Start, &mut define);
    let end = match end.map(str::trim).filter(|id| !id.is_empty()) {
        Some(id) => read_edge(Some(id), Edge::End, &mut define),
        None => match define(Edge::End) {
            WindowsZoneRead::Unknown => start,
            read => read,
        },
    };
    (zone_of(start), zone_of(end))
}

/// One edge's id: the marker is no zone, an id the table or tzdata knows is
/// read, and only the rest asks `define`.
fn read_edge(
    id: Option<&str>,
    edge: Edge,
    define: &mut impl FnMut(Edge) -> WindowsZoneRead,
) -> WindowsZoneRead {
    if id.is_some_and(is_no_zone_marker) {
        return WindowsZoneRead::Utc;
    }
    match id.map(read_zone_id) {
        Some(WindowsZoneRead::Unknown) | None => define(edge),
        Some(read) => read,
    }
}

fn zone_of(read: WindowsZoneRead) -> Option<&'static str> {
    match read {
        WindowsZoneRead::Zone(zone) => Some(zone),
        WindowsZoneRead::Utc | WindowsZoneRead::Unknown => None,
    }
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
            // another tzdata release than the core's. The target keeps the
            // name it had in the Exchange adapter, which alone writes ids.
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

    /// The `edges` rows, by name, as [`MUST_RUN`] names the others.
    const EDGES_MUST_RUN: &[&str] = &[
        "edges-same-id",
        "edges-end-absent",
        "edges-end-blank",
        "edges-flight",
        "edges-made-without-zone",
        "edges-marker-padded-any-case",
        "edges-utc-ids",
        "edges-etc-utc",
        "edges-utc-end-is-no-zone",
        "edges-custom-twice",
        "edges-custom-start",
        "edges-unknown-end-is-no-zone",
        "edges-tzdata-names",
        "edges-tzdata-any-case",
        "edges-tzdata-link",
        "edges-padded-id",
        "edges-none",
        "edges-start-absent",
        "edges-marker-as-start",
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

    /// Every `edges` row: the two ids an event reports, read with no
    /// definition beside them (as Microsoft 365 reads them), give the two
    /// zones the row expects.
    #[test]
    fn every_edge_row_holds() {
        let doc: Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let mut seen = Vec::new();
        for row in doc["edges"].as_array().expect("edges rows") {
            let name = row["name"].as_str().expect("a row name");
            seen.push(name);
            let (start, end) = read_edges(row["start"].as_str(), row["end"].as_str(), |_| {
                WindowsZoneRead::Unknown
            });
            assert_eq!(
                json!({ "start": start, "end": end }),
                row["expect"],
                "{name}: {}",
                row["note"]
            );
        }
        for name in EDGES_MUST_RUN {
            assert!(seen.contains(name), "the contract lost the {name} row");
        }
        for name in &seen {
            assert!(
                EDGES_MUST_RUN.contains(name),
                "{name} is not in EDGES_MUST_RUN: name it there, so losing it is loud"
            );
        }
    }

    /// The start [`read_edges`] gives is the zone [`read_series_zone`] gives a
    /// series with the same ids: one rule, so a series and a single event in
    /// one zone read alike.
    #[test]
    fn the_start_edge_reads_as_the_series_reader_does() {
        let doc: Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        for row in doc["read"].as_array().expect("read rows") {
            let name = row["name"].as_str().expect("a row name");
            let id = row["windows"].as_str().expect("a Windows id");
            let end = row["end"].as_str();
            let series = match read_series_zone(Some(id), end) {
                Some(WindowsZoneRead::Zone(zone)) => Some(zone),
                _ => None,
            };
            let (start, _) = read_edges(Some(id), end, |_| WindowsZoneRead::Unknown);
            assert_eq!(start, series, "{name}");
        }
    }

    /// The definition is asked about only for an edge no id names a clock for:
    /// absent, blank or unknown. Never after the end marker, never for an id
    /// the table or tzdata knows; for an absent end it is asked before the end
    /// takes the start's zone, and its answer wins.
    #[test]
    fn a_definition_is_asked_only_where_no_id_names_a_clock() {
        let asked = |start: Option<&str>, end: Option<&str>| {
            let mut edges = Vec::new();
            let zones = read_edges(start, end, |edge| {
                edges.push(edge);
                WindowsZoneRead::Unknown
            });
            (edges, zones)
        };
        assert!(asked(
            Some("W. Europe Standard Time"),
            Some("Eastern Standard Time")
        )
        .0
        .is_empty());
        assert!(asked(Some("Europe/Berlin"), Some("UTC")).0.is_empty());
        assert!(asked(Some("Customized Time Zone"), Some(NO_ZONE_END))
            .0
            .is_empty());
        assert_eq!(
            asked(Some("Customized Time Zone"), Some("Customized Time Zone")).0,
            [Edge::Start, Edge::End]
        );
        assert_eq!(
            asked(Some(" "), Some("W. Europe Standard Time")).0,
            [Edge::Start]
        );
        assert_eq!(
            asked(None, None),
            (vec![Edge::Start, Edge::End], (None, None))
        );
        assert_eq!(
            asked(Some("W. Europe Standard Time"), None),
            (
                vec![Edge::End],
                (Some("Europe/Berlin"), Some("Europe/Berlin"))
            )
        );
        assert!(asked(Some(NO_ZONE_END), Some("Eastern Standard Time"))
            .0
            .is_empty());

        // A definition that names a clock wins at its edge, an absent end too;
        // one that reads +00:00 throughout is no zone there.
        let defined = |edge: Edge| match edge {
            Edge::Start => WindowsZoneRead::Zone("Europe/Paris"),
            Edge::End => WindowsZoneRead::Utc,
        };
        assert_eq!(
            read_edges(Some("Customized Time Zone"), None, defined),
            (Some("Europe/Paris"), None)
        );
        assert_eq!(
            read_edges(Some("W. Europe Standard Time"), Some(""), |_| {
                WindowsZoneRead::Zone("America/New_York")
            }),
            (Some("Europe/Berlin"), Some("America/New_York"))
        );
    }

    #[test]
    fn the_no_zone_marker_is_one_predicate() {
        assert!(is_no_zone_marker(NO_ZONE_END));
        assert!(is_no_zone_marker(" TZONE://microsoft/utc "));
        assert!(!is_no_zone_marker("tzone://Microsoft/Custom"));
        assert!(!is_no_zone_marker("UTC"));
        assert!(!is_no_zone_marker(""));
    }

    /// Every id the table holds reads as a zone or as UTC, never as unknown,
    /// padded or not.
    #[test]
    fn every_windows_id_reads_as_a_zone_or_utc() {
        for (windows, _) in WINDOWS_ZONES {
            for id in [windows.to_string(), format!(" {windows} ")] {
                assert_ne!(read_zone_id(&id), WindowsZoneRead::Unknown, "{id:?}");
            }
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
