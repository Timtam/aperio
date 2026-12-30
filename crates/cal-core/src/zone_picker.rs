//! The list a time zone is chosen from, as both apps show it
//! (DESIGN-core-frontends.md §3.42): its rows in words, and what choosing each does.

use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::event_zone_form::{EdgePick, ZoneFormKind};
use crate::message::{key, Message, Sentence, Slot};
use crate::series_clock::listed_zones;
use crate::zone_list::{
    choice_of, label_of, listed_zone_labels, zone_choice, zone_groups, zone_offsets, zone_search,
    GroupClock, HeadEntry, HeadKind, ListedZone, ListingKind, MissingRegion, OffsetSign,
    RegionName, ZoneChoice, ZoneChoiceQuestion, ZoneGroup, ZoneGroups, ZoneGroupsQuestion, ZoneHit,
    ZoneOffset, ZoneOffsets, ZoneOffsetsQuestion, ZoneRef, ZoneSearchAnswer, ZoneSearchQuestion,
};
use crate::{device_zone, CalendarZones};

/// What the list is opened for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ZonesAsked {
    pub kind: ZoneFormKind,
    /// The moment the offsets are shown at: the edge's own.
    pub at: DateTime<Utc>,
    pub today: DateTime<Utc>,
    /// The zone in effect at the edge, as it is stored.
    pub stored: Option<String>,
    /// The zone this device reports.
    pub device: Option<String>,
    /// The zones the calendar stores.
    #[cfg_attr(feature = "ts-export", ts(type = "\"all\" | \"none\" | Array<string>"))]
    pub calendar_zones: CalendarZones,
    /// The calendar cannot take the zone away here.
    pub keeps_zone: bool,
}

/// The rows for what was typed, and how many zones that found.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ZonePicker {
    pub rows: Vec<ZoneRow>,
    pub count: Message,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ZoneRow {
    pub key: String,
    /// With the reason, where it cannot be chosen.
    pub text: Message,
    pub can_be_chosen: bool,
    pub pick: EdgePick,
    /// It names the zone in effect.
    pub is_current: bool,
}

/// What the rows of one list are made of, whatever is typed.
struct Zones {
    labels: Vec<ListedZone>,
    groups: ZoneGroups,
    offsets: ZoneOffsets,
}

impl Zones {
    fn of(asked: &ZonesAsked) -> Self {
        Self {
            labels: listed_zone_labels(),
            groups: zone_groups(&ZoneGroupsQuestion {
                today: asked.today,
                stored: asked.stored.clone(),
                device: asked.device.clone(),
                calendar_zones: asked.calendar_zones.clone(),
            }),
            offsets: zone_offsets(&ZoneOffsetsQuestion {
                at: asked.at,
                today: asked.today,
            }),
        }
    }

    /// Those of the list that is open. Every letter typed asks again, and every zone's
    /// clock of two years stands behind them.
    fn at_hand(asked: &ZonesAsked) -> Arc<Self> {
        static OPEN: Mutex<Option<(ZonesAsked, Arc<Zones>)>> = Mutex::new(None);
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((of, zones)) = &*open {
            if of == asked {
                return zones.clone();
            }
        }
        let zones = Arc::new(Self::of(asked));
        *open = Some((asked.clone(), zones.clone()));
        zones
    }

    fn city(&self, position: usize) -> Sentence {
        city(&self.labels[position], &self.offsets.zones[position].offset)
    }

    /// Its clock first (119b), then the cities; the first is the one choosing it stores.
    fn group(&self, group: &ZoneGroup) -> Sentence {
        let name = |position: &usize| {
            let ListedZone { city, area, .. } = &self.labels[*position];
            match area {
                Some(area) => format!("{city} ({area})"),
                None => city.clone(),
            }
        };
        let clock = clock(&group.clock);
        if let (&[only], 0) = (&*group.named, group.more) {
            return text("groupEntryOneCity")
                .with("clock", clock)
                .with("city", name(&only))
                .with("region", region(&self.labels[only]));
        }
        let named: Vec<_> = group.named.iter().map(name).collect();
        let named = named.join(", ");
        let cities = match count(group.more) {
            0 => Slot::from(named),
            more => text("groupCitiesMore")
                .with("cities", named)
                .with("count", more)
                .into(),
        };
        text("groupEntry")
            .with("clock", clock)
            .with("cities", cities)
    }
}

fn text(name: &str) -> Sentence {
    key(format!("dialogs.seriesTimeZone.{name}"))
}

/// "Berlin, Europa, UTC+02:00"
fn city(zone: &ListedZone, at: &ZoneOffset) -> Sentence {
    let entry = |form: &str| {
        text(form)
            .with("city", zone.city.as_str())
            .with("region", region(zone))
            .with("offset", offset(at))
    };
    match &zone.area {
        Some(area) => entry("entryWithArea").with("area", area.as_str()),
        None => entry("entry"),
    }
}

/// A single's row without a zone stands where a series has UTC (E10).
fn no_zone(kind: ZoneFormKind) -> Sentence {
    match kind {
        ZoneFormKind::Single => text("noOwnZone"),
        ZoneFormKind::Series => text("utcEntry"),
    }
}

pub(crate) fn unreadable(name: &str, kind: ZoneFormKind) -> Sentence {
    let entry = match kind {
        ZoneFormKind::Single => "unreadableSingle",
        ZoneFormKind::Series => "unreadable",
    };
    text(entry).with("name", name)
}

/// The name of a stored zone Aperio cannot read.
pub(crate) fn unreadable_name(zone: Option<&str>) -> Option<String> {
    match choice_of(zone, false) {
        ZoneChoice::Unreadable { name } => Some(name),
        ZoneChoice::Utc | ZoneChoice::Listed { .. } | ZoneChoice::NotListed { .. } => None,
    }
}

/// The zone in effect as the list has it, with its clock at `at`.
pub(crate) fn zone_entry(zone: Option<&str>, kind: ZoneFormKind, at: DateTime<Utc>) -> Sentence {
    match choice_of(zone, false) {
        ZoneChoice::Utc => no_zone(kind),
        ZoneChoice::Listed { position } => {
            let name = listed_zones()[position];
            let seconds = device_zone(Some(name)).offset_at(at).local_minus_utc();
            city(&label_of(name), &ZoneOffset::from_seconds(seconds))
        }
        ZoneChoice::NotListed { name, .. } => text("notListed").with("name", name),
        ZoneChoice::Unreadable { name } => unreadable(&name, kind),
    }
}

fn count(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

fn region(zone: &ListedZone) -> Sentence {
    text(&format!("region.{}", zone.region.word()))
}

/// "UTC−04:00"
fn offset(offset: &ZoneOffset) -> Sentence {
    let sign = match offset.sign {
        OffsetSign::Plus => "offsetSign.plus",
        OffsetSign::Minus => "offsetSign.minus",
    };
    text("offset")
        .with("sign", text(sign))
        .with("hh", offset.hh.as_str())
        .with("mm", offset.mm.as_str())
}

fn clock(clock: &GroupClock) -> Sentence {
    match clock {
        GroupClock::Fixed { offset: always } => text("clockFixed").with("offset", offset(always)),
        GroupClock::Seasonal { standard, summer } => text("clockSeasonal")
            .with("standard", offset(standard))
            .with("summer", offset(summer)),
        GroupClock::Changing {
            now, next, next_on, ..
        } => text("clockChanging")
            .with("now", offset(now))
            .with("day", Slot::Date { date: *next_on })
            .with("next", offset(next)),
    }
}

/// `entry`, with why it cannot be chosen where it cannot.
fn marked(entry: Sentence, mark: Option<&str>) -> Message {
    match mark {
        Some(mark) => text(mark).with("entry", entry).into(),
        None => entry.into(),
    }
}

/// The rows for `query`: above the list, while nothing is typed, the zone in effect, the
/// device's and UTC; in it the groups, or the cities a word finds (118a, 121a).
///
/// `region_names`: what the regions are called in the reader's language, which a search
/// finds them by.
pub fn zone_picker(
    asked: &ZonesAsked,
    query: &str,
    region_names: Vec<RegionName>,
) -> Result<ZonePicker, MissingRegion> {
    let zones = Zones::at_hand(asked);
    let query = query.trim();
    let found = zone_search(&ZoneSearchQuestion {
        query: query.to_owned(),
        region_names,
        offsets: Some(zones.offsets.clone()),
        groups: Some(zones.groups.clone()),
    })?;
    let picker = Picker {
        zones: &zones,
        asked,
        is_on_utc: zone_choice(&ZoneChoiceQuestion {
            stored: asked.stored.clone(),
            device: None,
        })
        .stored
            == ZoneChoice::Utc,
    };
    let head = zones.groups.head.iter().filter(|_| query.is_empty());
    let head = head.filter_map(|head| picker.head(head));
    let hits = found.hits.iter();
    let hits = hits.filter_map(|hit| picker.hit(hit, found.kind));
    Ok(ZonePicker {
        rows: head.chain(hits).collect(),
        count: picker.count(&found),
    })
}

struct Picker<'a> {
    zones: &'a Zones,
    asked: &'a ZonesAsked,
    is_on_utc: bool,
}

impl Picker<'_> {
    fn is_single(&self) -> bool {
        self.asked.kind == ZoneFormKind::Single
    }

    fn no_zone_row(&self, key: &str, entry: Sentence) -> ZoneRow {
        let keeps = match self.is_single() {
            true => "mark.keepsZone",
            false => "mark.keepsZoneUtc",
        };
        ZoneRow {
            key: key.to_owned(),
            text: marked(entry, self.asked.keeps_zone.then_some(keeps)),
            can_be_chosen: !self.asked.keeps_zone,
            pick: match self.is_on_utc {
                true => EdgePick::Unchanged,
                false => EdgePick::Zone { zone: None },
            },
            is_current: self.is_on_utc,
        }
    }

    /// The zone in effect is kept as it is spelled (120a).
    fn pick(&self, position: usize) -> EdgePick {
        match self.zones.groups.kept == Some(position) {
            true => EdgePick::Unchanged,
            false => EdgePick::Zone {
                zone: Some(self.zones.labels[position].zone.clone()),
            },
        }
    }

    fn head(&self, head: &HeadEntry) -> Option<ZoneRow> {
        let (name, key) = match head.kind {
            HeadKind::Utc => return Some(self.no_zone_row("head-utc", no_zone(self.asked.kind))),
            HeadKind::Current => ("headCurrent", "head-current"),
            HeadKind::Device => ("headDevice", "head-device"),
        };
        let (entry, zone) = match &head.choice {
            ZoneChoice::Utc => return None,
            ZoneChoice::Listed { position } => (
                self.zones.city(*position),
                &self.zones.labels[*position].zone,
            ),
            ZoneChoice::NotListed { name, .. } => {
                (text("notListed").with("name", name.as_str()), name)
            }
            ZoneChoice::Unreadable { name } => (unreadable(name, self.asked.kind), name),
        };
        let is_chosen = head.keeps || head.kind == HeadKind::Current;
        Some(ZoneRow {
            key: key.to_owned(),
            text: marked(
                text(name).with("entry", entry),
                head.is_refused.then_some("mark.calendar"),
            ),
            can_be_chosen: !head.is_refused,
            pick: match is_chosen {
                true => EdgePick::Unchanged,
                false => EdgePick::Zone {
                    zone: Some(zone.clone()),
                },
            },
            is_current: head.current,
        })
    }

    fn hit(&self, hit: &ZoneHit, kind: ListingKind) -> Option<ZoneRow> {
        let also = |entry: Sentence| match &hit.also {
            Some(also) => text("alsoKnownAs")
                .with("entry", entry)
                .with("alias", also.label.as_str()),
            None => entry,
        };
        let is_kept = |position: usize| self.zones.groups.kept == Some(position);
        match hit.entry {
            // A row without a zone has no offset it could be found by: it stands on the
            // device's clock, which is no GMT and no Zulu either.
            ZoneRef::Utc if self.is_single() => (kind == ListingKind::Zones)
                .then(|| self.no_zone_row("utc", no_zone(self.asked.kind))),
            ZoneRef::Utc => Some(self.no_zone_row("utc", also(no_zone(self.asked.kind)))),
            ZoneRef::Zone { position } => {
                let is_refused = self.zones.groups.refused[position];
                Some(ZoneRow {
                    key: format!("zone-{position}"),
                    text: marked(
                        also(self.zones.city(position)),
                        is_refused.then_some("mark.calendar"),
                    ),
                    can_be_chosen: !is_refused,
                    pick: self.pick(position),
                    is_current: is_kept(position),
                })
            }
            ZoneRef::Group { group: at } => {
                let group = &self.zones.groups.groups[at];
                let is_refused = group.pick.is_none();
                Some(ZoneRow {
                    key: format!("group-{at}"),
                    text: marked(
                        self.zones.group(group),
                        is_refused.then_some("markGroup.calendar"),
                    ),
                    can_be_chosen: !is_refused,
                    pick: group.pick.map_or(EdgePick::Unchanged, |at| self.pick(at)),
                    is_current: group.pick.is_some_and(is_kept),
                })
            }
        }
    }

    /// Counted are zones, or groups (122b, 126a). A row without a zone is none, and is
    /// named instead.
    fn count(&self, found: &ZoneSearchAnswer) -> Message {
        let nothing = || text("noMatch").with("query", found.query.as_str());
        let is_utc = |hit: &ZoneHit| hit.entry == ZoneRef::Utc;
        let has_utc = !found.query.is_empty() && found.hits.iter().any(is_utc);
        let zones = found.hits.iter().filter(|hit| !is_utc(hit)).count();
        let zones = count(zones);
        let said = match found.kind {
            _ if found.hits.is_empty() => nothing(),
            ListingKind::Zones if !self.is_single() || !has_utc => {
                text("count").with("count", count(found.hits.len()))
            }
            ListingKind::Zones if zones == 0 => text("countNoOwnZone"),
            ListingKind::Zones => text("countWithNoOwnZone").with("count", zones),
            ListingKind::Groups if self.is_single() && zones == 0 => nothing(),
            ListingKind::Groups if self.is_single() || !has_utc => {
                text("groupCount").with("count", zones)
            }
            ListingKind::Groups => text("groupCountWithUtc").with("count", zones),
        };
        said.into()
    }
}

#[cfg(test)]
#[path = "zone_picker_tests.rs"]
mod tests;
