//! Windows ↔ tzdata time-zone names for Exchange.
//!
//! Exchange (EWS) names an event's zones by their WINDOWS ids ("W. Europe
//! Standard Time"); the rest of Aperio speaks tzdata ("Europe/Berlin"). The translation
//! is the Unicode CLDR `windowsZones` mapping in the core
//! (`cal_core::windows_zone`), which the iCalendar reader shares. Microsoft's
//! rules on top of it — which id means no zone (43b), how an id is read, which
//! zone Exchange cannot store, which ids a server knows — live in the
//! `microsoft-zones` crate, which Microsoft 365 shares
//! (DESIGN-event-time-zone.md, G1), and are re-exported here. This module
//! keeps what is Exchange's alone: a zone Exchange defines in full, and the
//! translation id its sync token carries.
//!
//! ## A zone Exchange defines in full
//!
//! An id nothing names whose definition Exchange sends beside it (`Customized
//! Time Zone`, decision 232, or an id only a server's registry has) reads as
//! the tzdata zone that runs that clock ([`read_series_definition`],
//! `cal_core::zone_with_clock`, decision 279): the device's own zone where it
//! does, else the first Windows id's default zone, else the first listed zone
//! (Toni, 2026-11-09). An unknown id without its definition, a definition that
//! cannot be read and one no zone runs mean no zone at that edge: a series
//! with no zone at its start repeats in UTC.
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
//! by hand whenever the way an id becomes an event's zone changes outside the
//! table — in `microsoft-zones`, or in the read path of `mapping.rs` — or a
//! cached item otherwise turns into a different event.
//! The EWS delta sync compares it with the one in the host's token and emits
//! every cached item again when they differ.

pub use cal_core::windows_zone::{CLDR_RELEASE, TZDATA_VERSION};
pub use microsoft_zones::{
    read_windows_zone, windows_zone_for, NotStorable, ServerTimeZones, WindowsZoneRead,
    WindowsZoneWrite,
};

/// The zones Exchange keeps for an event, which the adapter states on every
/// calendar it lists (`Calendar::time_zones`, decision 97a;
/// DESIGN-event-time-zone.md, T8): each canonical tzdata zone the Windows
/// table writes with an id, sorted. Computed once from the table, so it
/// cannot drift from what a write sends. A zone one server does not know
/// still refuses a series by name when it is written (41a, 98a, D4); a
/// single's save drops it with a log line (F3).
pub fn stored_zones() -> &'static [String] {
    static ZONES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    ZONES.get_or_init(|| {
        let mut zones: Vec<String> = cal_core::Zone::all()
            .filter_map(|zone| cal_core::canonical_zone(zone.name()))
            .filter(|zone| matches!(windows_zone_for(Some(zone), None), WindowsZoneWrite::Id(_)))
            .map(str::to_string)
            .collect();
        zones.sort();
        zones.dedup();
        zones
    })
}

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, Utc};

use crate::zone_definition::{ZoneDefinition, ZoneRules};

use cal_core::windows_zone::{CLOCKS_COMPARED_FROM, TABLE_ID};

/// The reading rule's version. Bump it when an id read from Exchange becomes
/// an event's zone differently without the generated table changing — here,
/// in the read path of `mapping.rs`, or in the shared rule of
/// `microsoft-zones` (its own `READ_RULE`, which a test here pins) — or when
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
/// 9: every timed event reads both zones, each edge on its own; all-day events
/// and changed occurrences read none (DESIGN-event-time-zone.md, 3d). Before,
/// only a series read a zone, its start's at both edges.
/// 10: a changed occurrence's row, read from its own item or inherited from
/// the series, carries its series' zones, read only (DESIGN-event-time-zone.md,
/// 4e; E11, T9, P3); an all-day one none. Before, it carried none.
pub const READ_RULE: u32 = 10;

/// Which translation cached events were made with: the table's rows, the
/// tzdata release and clock-guard window behind them, and the reading rule.
pub fn translation_id() -> String {
    let (y, m, d) = CLOCKS_COMPARED_FROM;
    format!("{TABLE_ID}.{TZDATA_VERSION}.{y:04}{m:02}{d:02}.{READ_RULE}")
}

/// An edge's zone from the definition Exchange sends of it (decision 232): the
/// tzdata zone that runs the definition's clock over the
/// [`cal_core::clock_window`] of an event first starting at `first_start`.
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
                "an Exchange zone definition cannot be read; the zone reads as none",
            );
            WindowsZoneRead::Unknown
        }
    };
    if let Ok(mut known) = read.lock() {
        known.insert(key, answer);
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The version of the shared rule in `microsoft-zones` stands beside
    /// Exchange's [`READ_RULE`]. A change there reads Exchange's ids
    /// differently, so it must bump [`READ_RULE`] too, or cached events keep
    /// the old reading; a bump of [`READ_RULE`] alone (as step 3d's and
    /// 4e's) needs only this pin moved.
    #[test]
    fn the_shared_rule_is_pinned_beside_exchanges() {
        assert_eq!(
            (microsoft_zones::READ_RULE, READ_RULE),
            (1, 10),
            "a READ_RULE moved: a change of the shared rule bumps windows_tz's too; then move this pin"
        );
    }
}
