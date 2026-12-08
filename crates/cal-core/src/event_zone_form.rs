//! The zone part of an event editor's form (DESIGN-event-time-zone.md,
//! "Stufe 2 in sieben Schritten", step 2d). Decision H7 puts every new rule
//! of stage 2 in the core, with a door for each platform, and `shared` only
//! asks and words the answers: which kind of form the editor holds (a single
//! event or a series, from what is edited), where each edge's choice shows,
//! which clock each edge's fields stand on (E10, T2, H5), which zone is in
//! effect at each edge with the defaults (E1, H2, 117a, 22a, 26a), the
//! verdicts per edge (E4, T4, H3, 98a, 139a), who waits before a zone choice
//! (138a), and the zones a save writes (E6, E7, 3a, 46a, 47a).
//!
//! The question carries the form as the editor holds it
//! ([`EventZoneForm`]): what is edited, the row it opened (read whole, as a
//! `CalendarEvent` or a file's appointment), the target calendar (read whole,
//! with [`crate::Calendar`]'s own defaults), the rule and all-day as they
//! stand, the device's zone and the names this device's `Intl` refuses, the
//! instants the fields name, and the E9 state the answers keep.
//!
//! The core reads no clock and no `Intl` here, and it never moves a field:
//! the shell applies the clocks the answers name (`shared/clockFields.ts`).
//! Nothing here needs tzdata's rules, so the module is not behind the
//! `zones` feature.
//!
//! Stage 2d-2 answers opening, the view, saving, the device's default and
//! the spelling of a chosen zone; 2d-3 adds choosing and switching. No
//! editor asks before 2f.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{canonical_zone, named_clock, one_clock, series_clock_zone, CalendarZones};

/// Which part of a series an editor opened from one of its occurrences
/// edits: asked before the editor opened, or the scope in the form as it
/// stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum EditScope {
    /// The whole series.
    Series,
    /// "Dieses und alle folgenden" (21a).
    ThisAndFuture,
    /// "Nur dieser Termin", the form's first choice.
    #[default]
    Occurrence,
}

/// What the editor opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EventZoneEditor {
    /// Something stored, not a new event.
    #[serde(default)]
    pub is_edit: bool,
    /// One occurrence of a series (expanded, or a changed one).
    #[serde(default)]
    pub is_occurrence: bool,
    /// Which part of the series an occurrence's form edits; read only where
    /// [`is_occurrence`](Self::is_occurrence).
    #[serde(default)]
    pub scope: EditScope,
    /// A file's appointment fills the editor: it counts as stored (136a) and
    /// as moved into the calendar it goes to (E4).
    #[serde(default)]
    pub imported: bool,
    /// The editor only shows the event: a locked invitation, an event in a
    /// calendar only read, an invitation from a file (H1).
    #[serde(default)]
    pub read_only: bool,
}

/// The rule of the row the editor opened.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OpenedRule {
    /// The rule as stored; blank counts as none.
    #[serde(default)]
    pub rrule: String,
}

/// The row the editor opened, as read: the stored event; the series' head
/// for the whole series and for "Dieses und alle folgenden" (the tail takes
/// the series' zones and all-day, 21a); the occurrence's own row for "Nur
/// dieser Termin" (its own zones, T9); or a file's appointment. A switch of
/// the scope swaps it. The fields carry `CalendarEvent`'s own names, so the
/// shell passes the row itself and every other field is ignored.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventZoneOpened {
    /// The zone of the start, as read.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub tzid: Option<String>,
    /// The zone of the end, as read.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub end_tzid: Option<String>,
    /// Whether the row is all-day. An all-day row's zones do not count while
    /// the form has times: a picker and the tail of "Dieses und alle
    /// folgenden" take the default (46a, 21a), a line to read shows none
    /// (H1, H4, H6).
    #[serde(default)]
    pub all_day: bool,
    /// The row's rule: whether it opened as a series.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub recurrence: Option<OpenedRule>,
    /// The reader holds the row as an occurrence of a series it does not
    /// read (`CalendarEvent::zones_read_only`, H4).
    #[serde(default, skip_serializing_if = "crate::types::is_false")]
    pub zones_read_only: bool,
}

/// The target calendar's facts about zones (T8), under
/// [`crate::Calendar`]'s own names and defaults, so the shell passes the
/// calendar row itself.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventZoneCalendar {
    /// [`crate::Calendar::time_zones`].
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(type = "\"all\" | \"none\" | Array<string>"))]
    pub time_zones: CalendarZones,
    /// [`crate::Calendar::end_zone`].
    #[serde(default = "crate::types::end_zone_kept")]
    pub end_zone: bool,
    /// [`crate::Calendar::occurrence_zone`].
    #[serde(default)]
    pub occurrence_zone: bool,
    /// [`crate::Calendar::clears_zone`].
    #[serde(default = "crate::types::zone_clearable")]
    pub clears_zone: bool,
}

impl Default for EventZoneCalendar {
    /// A calendar not known (yet): every default, as a payload that says
    /// nothing reads.
    fn default() -> Self {
        Self {
            time_zones: CalendarZones::Every,
            end_zone: crate::types::end_zone_kept(),
            occurrence_zone: false,
            clears_zone: crate::types::zone_clearable(),
        }
    }
}

/// The form as it stands now.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EventZoneNow {
    /// The rule the form holds; blank counts as none.
    #[serde(default)]
    pub rrule: Option<String>,
    /// Whether the form is all-day.
    #[serde(default)]
    pub all_day: bool,
    /// Whether the target calendar is another than the one the event opened
    /// in.
    #[serde(default)]
    pub calendar_moved: bool,
}

/// What the device says about zones; only the shell can read it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EventZoneDevice {
    /// The device's zone as its runtime reports it; `None` for none.
    #[serde(default)]
    pub zone: Option<String>,
    /// The names this device's `Intl` refuses (old zone data), compared in
    /// any ASCII case.
    #[serde(default)]
    pub unusable: Vec<String>,
}

/// The instants the fields name, as RFC 3339 text.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EventZoneInstants {
    /// The start the field names; `None` where it names none (a time the
    /// clock skips, half a value).
    #[serde(default)]
    pub start_at: Option<String>,
    /// The end the field names; `None` where it names none.
    #[serde(default)]
    pub end_at: Option<String>,
    /// Whether the start field carries a value it did not get on its clock.
    #[serde(default)]
    pub start_carried: bool,
    /// Whether the end field carries a value it did not get on its clock.
    #[serde(default)]
    pub end_carried: bool,
    /// The start the fields are measured against for a stored series: the
    /// one they opened with (for the whole series opened from an
    /// occurrence, that occurrence's, never the head's), or where the last
    /// zone answer moved it; `None` for a new event.
    #[serde(default)]
    pub baseline_start: Option<String>,
}

/// A zone chosen in the form, already spelled as this device writes it
/// (117a); `None` for "no own zone".
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PickedZone {
    pub tzid: Option<String>,
}

/// One edge's part of the E9 state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EdgeState {
    /// The zone chosen here, by a pick at this edge or by following the
    /// other; `None` while untouched.
    #[serde(default)]
    pub chosen: Option<PickedZone>,
    /// E9's "einzeln gewählt": the edge does not follow a pick at the other.
    #[serde(default)]
    pub alone: bool,
}

/// The zone state the editor holds, from the answers to opening, choosing
/// and switching.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EventZoneState {
    #[serde(default)]
    pub start: EdgeState,
    #[serde(default)]
    pub end: EdgeState,
    /// The zone a stored series' rule and exceptions still stand on after
    /// its start zone changed while the form did not repeat (2d-3).
    #[serde(default)]
    pub rule_clock: Option<PickedZone>,
}

/// The form, as the editor holds it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EventZoneForm {
    #[serde(default)]
    pub editor: EventZoneEditor,
    /// The row the save writes over ([`EventZoneOpened`] says which);
    /// `None` for a new event.
    #[serde(default)]
    pub opened: Option<EventZoneOpened>,
    /// The target calendar; `None` reads as every default.
    #[serde(default)]
    pub calendar: Option<EventZoneCalendar>,
    #[serde(default)]
    pub now: EventZoneNow,
    #[serde(default)]
    pub device: EventZoneDevice,
    #[serde(default)]
    pub instants: EventZoneInstants,
    #[serde(default)]
    pub state: EventZoneState,
}

/// An edge of the event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ZoneEdge {
    Start,
    End,
}

/// Whether the form edits a single event or a series, for the clock of a
/// zoneless edge (E10, T2) and the words (T12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ZoneFormKind {
    /// A single event, and "Nur dieser Termin".
    Single,
    /// A series.
    Series,
}

/// Where an edge's zone shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum EdgePlacement {
    /// A button and the list (E2, E7).
    Picker,
    /// A line to read (H1, H4, H6, 21a).
    ReadOnly,
    /// Nothing: all-day, or a calendar that stores no zones.
    None,
}

/// The clock an edge's fields stand on, in the wire shape of the fields'
/// own clock (`FieldClock`, `shared/clockFields.ts`). A zone's clock carries
/// the name as the event stores it, or `None`, which the core reads as UTC.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum EdgeClock {
    /// The device's clock.
    Device,
    /// A zone's clock.
    Zone { tzid: Option<String> },
}

/// Why choosing a zone for a stored series waits (138a): the start changed
/// in this session (or the series opened all-day), or a field names no
/// instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ZoneWait {
    Start,
    Times,
}

/// What the form shows of one edge.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EdgeView {
    pub placement: EdgePlacement,
    pub clock: EdgeClock,
    /// The zone in effect, as a save would write it; the list's current row.
    pub zone: Option<String>,
    /// The series' zone (its start's), as stored, where this device's `Intl`
    /// refuses it: the fields of both edges stand on UTC, and changed times
    /// or a changed rule cannot be saved. An end alone on such a zone is
    /// read through the core, as a single's (H5).
    pub unusable: Option<String>,
    /// The zone in effect, canonically, where it was chosen here or the
    /// event moves to another calendar (a line to read only by the move),
    /// and the target calendar cannot keep it (139a, E4); a save is
    /// refused.
    pub not_storable: Option<String>,
    /// The calendar cannot take this edge's stored zone away (H3): "Keine
    /// eigene Zeitzone" is marked and cannot be chosen. False for a new
    /// event, an edge stored without a zone and an event going into another
    /// calendar, and where no zone is in effect at the edge: the row is then
    /// the current one.
    pub keeps_zone: bool,
    /// Why a zone choice at this edge waits (138a).
    pub wait: Option<ZoneWait>,
}

/// What the form shows of its zones.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EventZoneView {
    pub kind: ZoneFormKind,
    pub start: EdgeView,
    pub end: EdgeView,
    /// The device's zone, canonically, where a series takes it by default
    /// and the calendar cannot store it, so the series stands on UTC and the
    /// save asks first (22a, T10, H2).
    pub calendar_refuses: Option<String>,
    /// The calendar keeps no end of its own (T4, `end_zone` false), and the
    /// edges are two clocks after a choice or a move: a save is refused.
    pub end_zone_refused: bool,
}

/// What changed in this session, for the refusal of a series whose zone
/// (its start's) this device cannot use, as the editors read it: `times`
/// includes an all-day switch and fields that name no instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ZoneChanges {
    #[serde(default)]
    pub times: bool,
    #[serde(default)]
    pub rule: bool,
}

/// Why a save is refused for its zones, in the order the save checks them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum ZoneSaveRefusal {
    /// The series' zone, as stored, which this device cannot use, with
    /// changed times, rule or all-day: the fields stand on UTC. Another
    /// zone chosen at the start is the series' zone then.
    Unusable { zone: String },
    /// The calendar cannot keep the edge's zone (E4, 139a); canonically.
    NotStorable { edge: ZoneEdge, zone: String },
    /// The calendar keeps no end of its own, and the edges are two clocks
    /// (T4).
    EndZone,
    /// The calendar cannot take the edge's stored zone away, and the form
    /// took it (H3).
    KeepsZone { edge: ZoneEdge },
}

/// The zones a save writes, under the event's own names.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SavedZones {
    pub tzid: Option<String>,
    pub end_tzid: Option<String>,
    /// Why the save is refused; absent where it may go ahead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub refusal: Option<ZoneSaveRefusal>,
}

/// The zone a new event with a time of day gets (E1, 117a), and why it gets
/// none.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DeviceDefault {
    pub zone: Option<String>,
    /// The device's zone, canonically, where the calendar cannot store it
    /// (22a).
    pub refused: Option<String>,
}

/// One question about the zone part of an event's form.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum EventZoneQuestion {
    /// How the edges open (E9): answers an [`EventZoneState`].
    Open {
        #[serde(default)]
        opened: Option<EventZoneOpened>,
    },
    /// What the form shows: answers an [`EventZoneView`].
    View { form: EventZoneForm },
    /// What a save writes: answers [`SavedZones`].
    Save {
        form: EventZoneForm,
        #[serde(default)]
        changed: ZoneChanges,
    },
    /// The zone a new event gets outside the form (a split's tail turning
    /// timed): answers a [`DeviceDefault`].
    DeviceDefault {
        #[serde(default)]
        calendar: Option<EventZoneCalendar>,
        device: EventZoneDevice,
    },
    /// A chosen zone as this device writes it (117a): answers the name.
    Spell {
        zone: String,
        device: EventZoneDevice,
    },
}

/// The answer to an [`EventZoneQuestion`], in the shape its op names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(untagged)]
pub enum EventZoneAnswer {
    Open(EventZoneState),
    View(EventZoneView),
    Save(SavedZones),
    DeviceDefault(DeviceDefault),
    Spell(String),
}

/// Answers one question; `None` where an instant is not RFC 3339.
pub fn event_zone_form(question: &EventZoneQuestion) -> Option<EventZoneAnswer> {
    match question {
        EventZoneQuestion::Open { opened } => {
            Some(EventZoneAnswer::Open(open_event_zones(opened.as_ref())))
        }
        EventZoneQuestion::View { form } => event_zone_view(form).map(EventZoneAnswer::View),
        EventZoneQuestion::Save { form, changed } => {
            event_zones_to_save(form, *changed).map(EventZoneAnswer::Save)
        }
        EventZoneQuestion::DeviceDefault { calendar, device } => Some(
            EventZoneAnswer::DeviceDefault(device_default_zone(calendar.as_ref(), device)),
        ),
        EventZoneQuestion::Spell { zone, device } => {
            Some(EventZoneAnswer::Spell(spelled_zone(zone, device)))
        }
    }
}

/// The door both platforms call: a question as JSON in, the answer as JSON
/// out, JSON `null` where an instant is not RFC 3339.
pub fn event_zone_form_json(question_json: &str) -> Result<String, serde_json::Error> {
    let question: EventZoneQuestion = serde_json::from_str(question_json)?;
    serde_json::to_string(&event_zone_form(&question))
}

/// How the edges open (E9). A new event opens linked, and so does a stored
/// one whose edges are one clock, compared canonically ([`one_clock`]); an
/// all-day row reads as no zone at either edge. Otherwise the edges open
/// separated: each is "einzeln gewählt", but nothing counts as chosen, so
/// an untouched zone is still written as read (3a) and not refused in its
/// own calendar (98a).
pub fn open_event_zones(opened: Option<&EventZoneOpened>) -> EventZoneState {
    let Some(opened) = opened else {
        return EventZoneState::default();
    };
    let (start, end) = if opened.all_day {
        (None, None)
    } else {
        (opened.tzid.as_deref(), opened.end_tzid.as_deref())
    };
    if one_clock(start, end) {
        return EventZoneState::default();
    }
    let alone = EdgeState {
        chosen: None,
        alone: true,
    };
    EventZoneState {
        start: alone.clone(),
        end: alone,
        rule_clock: None,
    }
}

/// What the form shows; `None` where an instant is not RFC 3339.
pub fn event_zone_view(form: &EventZoneForm) -> Option<EventZoneView> {
    let facts = Facts::of(form)?;
    let start = facts.edge_view(ZoneEdge::Start);
    let end = facts.edge_view(ZoneEdge::End);
    let calendar_refuses = if facts.kind == ZoneFormKind::Series
        && facts.chosen(ZoneEdge::Start).is_none()
        && facts.takes_default(ZoneEdge::Start)
    {
        facts.default().refused
    } else {
        None
    };
    let end_zone_refused = facts.end_zone_refused();
    Some(EventZoneView {
        kind: facts.kind,
        start,
        end,
        calendar_refuses,
        end_zone_refused,
    })
}

/// The zones a save writes, and why it is refused; `None` where an instant
/// is not RFC 3339.
///
/// - All-day writes none, or the zones it opened with, literally, where it
///   opened all-day and stays all-day (46a, 47a); "Nur dieser Termin" none
///   (T9).
/// - A calendar that stores no zones writes none.
/// - Otherwise each edge writes its zone in effect: the one chosen (already
///   spelled, 117a), else the default where the edge takes it (E1, H2 per
///   edge, 46a, 21a), else the one it opened with, literally (3a: never
///   renamed, never made canonical). A line to read writes the row's zones
///   as read (T9, H1, H4, H6), none where the row opened all-day and now
///   has times; the tail of "Dieses und alle folgenden" what it gets (21a).
///   A repeating form no longer writes the start's zone at both edges (E6,
///   E7); the rule decides only H2's default at a zoneless edge of a stored
///   single.
/// - The refusals, in order: the series' zone this device cannot use, the
///   start's zone the calendar cannot keep, then the end's, two clocks
///   where the calendar keeps no end, a zone taken away where the calendar
///   cannot (H3). A line to read is judged where the event moves to another
///   calendar or comes from a file (E4, T4).
pub fn event_zones_to_save(form: &EventZoneForm, changed: ZoneChanges) -> Option<SavedZones> {
    let facts = Facts::of(form)?;
    let tzid = facts.zone_in_effect(ZoneEdge::Start);
    let end_tzid = facts.zone_in_effect(ZoneEdge::End);
    let refusal = if facts.timed {
        facts.save_refusal(changed)
    } else {
        None
    };
    Some(SavedZones {
        tzid,
        end_tzid,
        refusal,
    })
}

/// The zone a new event with a time of day gets (E1): the device's, spelled
/// as this device writes it (117a). None for a device on UTC or on a name
/// tzdata does not know (26a), in a calendar that stores no zones, and where
/// the calendar cannot store the device's zone, which `refused` names
/// canonically (22a).
pub fn device_default_zone(
    calendar: Option<&EventZoneCalendar>,
    device: &EventZoneDevice,
) -> DeviceDefault {
    let none = DeviceDefault {
        zone: None,
        refused: None,
    };
    let zones = calendar.map_or(&CalendarZones::Every, |calendar| &calendar.time_zones);
    if *zones == CalendarZones::NoZone {
        return none;
    }
    let Some(zone) = series_clock_zone(device.zone.as_deref()) else {
        return none;
    };
    let spelled = spelled_zone(zone, device);
    if zones.fits(Some(&spelled)) {
        DeviceDefault {
            zone: Some(spelled),
            refused: None,
        }
    } else {
        DeviceDefault {
            zone: None,
            refused: canonical_zone(&spelled).map(str::to_string),
        }
    }
}

/// A zone as the form writes it (117a): tzdata's spelling, or the name as
/// given where this device can use that and not tzdata's (old zone data
/// reports `Europe/Kiev` and refuses `Europe/Kyiv`). A name tzdata does not
/// know stays as it is.
pub fn spelled_zone(name: &str, device: &EventZoneDevice) -> String {
    let Some(canonical) = canonical_zone(name) else {
        return name.to_string();
    };
    if usable(canonical, device) || !usable(name, device) {
        canonical.to_string()
    } else {
        name.to_string()
    }
}

/// Whether this device's `Intl` can use a name.
fn usable(name: &str, device: &EventZoneDevice) -> bool {
    !device
        .unusable
        .iter()
        .any(|refused| refused.eq_ignore_ascii_case(name))
}

fn repeats(rule: Option<&str>) -> bool {
    rule.is_some_and(|rule| !rule.trim().is_empty())
}

fn instant(text: Option<&str>) -> Result<Option<DateTime<Utc>>, ()> {
    match text {
        None => Ok(None),
        Some(text) => DateTime::parse_from_rfc3339(text)
            .map(|at| Some(at.with_timezone(&Utc)))
            .map_err(|_| ()),
    }
}

/// What the editor edits, from the editor's facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edited {
    /// A new event.
    New,
    /// A stored event, single or series, or a file's appointment.
    Stored,
    /// A whole series, from one of its occurrences.
    WholeSeries,
    /// "Dieses und alle folgenden".
    Following,
    /// "Nur dieser Termin".
    Occurrence,
}

/// A form read once, for the rules that answer it.
struct Facts<'a> {
    form: &'a EventZoneForm,
    calendar: EventZoneCalendar,
    edited: Edited,
    kind: ZoneFormKind,
    placement: EdgePlacement,
    /// A read-only form (H1), or a row the reader marks (H4).
    fixed: bool,
    timed: bool,
    /// The calendar moved, or a file's appointment goes into it (E4).
    moved: bool,
    opened_repeated: bool,
    start_at: Option<DateTime<Utc>>,
    end_at: Option<DateTime<Utc>>,
    baseline: Option<DateTime<Utc>>,
}

impl<'a> Facts<'a> {
    fn of(form: &'a EventZoneForm) -> Option<Self> {
        let start_at = instant(form.instants.start_at.as_deref()).ok()?;
        let end_at = instant(form.instants.end_at.as_deref()).ok()?;
        let baseline = instant(form.instants.baseline_start.as_deref()).ok()?;
        let editor = &form.editor;
        let edited = if editor.imported || (editor.is_edit && !editor.is_occurrence) {
            Edited::Stored
        } else if !editor.is_edit {
            Edited::New
        } else {
            match editor.scope {
                EditScope::Series => Edited::WholeSeries,
                EditScope::ThisAndFuture => Edited::Following,
                EditScope::Occurrence => Edited::Occurrence,
            }
        };
        let kind = if edited == Edited::Occurrence || !repeats(form.now.rrule.as_deref()) {
            ZoneFormKind::Single
        } else {
            ZoneFormKind::Series
        };
        let calendar = form.calendar.clone().unwrap_or_default();
        // A row the reader marks is its own only in its own calendar; moved,
        // it is a single there (2c).
        let marked = form
            .opened
            .as_ref()
            .is_some_and(|opened| opened.zones_read_only)
            && !form.now.calendar_moved;
        let fixed = editor.read_only || marked;
        // "Nur dieser Termin" moved to another calendar is carved out there,
        // a single with pickers (as a marked row, 2c); H6 asks only the
        // calendar that keeps the occurrence.
        let placement = if form.now.all_day || calendar.time_zones == CalendarZones::NoZone {
            EdgePlacement::None
        } else if fixed {
            EdgePlacement::ReadOnly
        } else {
            match edited {
                Edited::Following => EdgePlacement::ReadOnly,
                Edited::Occurrence if !calendar.occurrence_zone && !form.now.calendar_moved => {
                    EdgePlacement::ReadOnly
                }
                _ => EdgePlacement::Picker,
            }
        };
        let opened_repeated = form
            .opened
            .as_ref()
            .and_then(|opened| opened.recurrence.as_ref())
            .is_some_and(|rule| repeats(Some(&rule.rrule)));
        Some(Self {
            form,
            calendar,
            edited,
            kind,
            placement,
            fixed,
            timed: !form.now.all_day,
            moved: form.now.calendar_moved || editor.imported,
            opened_repeated,
            start_at,
            end_at,
            baseline,
        })
    }

    fn edge_state(&self, edge: ZoneEdge) -> &EdgeState {
        match edge {
            ZoneEdge::Start => &self.form.state.start,
            ZoneEdge::End => &self.form.state.end,
        }
    }

    /// The zone chosen at an edge; only a picker's edge has one.
    fn chosen(&self, edge: ZoneEdge) -> Option<&PickedZone> {
        if self.placement != EdgePlacement::Picker {
            return None;
        }
        self.edge_state(edge).chosen.as_ref()
    }

    /// The zone the row opened with at an edge, as read; none for an
    /// all-day row, whose zone does not count once the form has times.
    fn opened_zone(&self, edge: ZoneEdge) -> Option<&str> {
        let opened = self.form.opened.as_ref()?;
        if opened.all_day {
            return None;
        }
        match edge {
            ZoneEdge::Start => opened.tzid.as_deref(),
            ZoneEdge::End => opened.end_tzid.as_deref(),
        }
    }

    fn opened_all_day(&self) -> bool {
        self.form
            .opened
            .as_ref()
            .is_some_and(|opened| opened.all_day)
    }

    fn default(&self) -> DeviceDefault {
        device_default_zone(Some(&self.calendar), &self.form.device)
    }

    /// Whether an untouched edge takes the device's default rather than
    /// the zone it opened with:
    /// - a new event with a time of day (E1);
    /// - an event opened all-day that now has times (46a, E1), an
    ///   occurrence only where its calendar keeps an occurrence's zone or
    ///   where it moves to another calendar, a single there;
    /// - an edge without a zone of a stored single that now repeats (H2,
    ///   per edge): a UTC name and a name tzdata does not know are no zone,
    ///   as the single stood on the device's clock there (E10), and an edge
    ///   with a zone keeps it (E6);
    /// - "Dieses und alle folgenden" where the series opened all-day and now
    ///   has times: what its tail gets (21a, `tailZone`).
    ///
    /// Never a row the reader marks (H4), a read-only form (H1), or a
    /// "Nur dieser Termin" that stays in a calendar keeping no occurrence's
    /// zone (H6).
    fn takes_default(&self, edge: ZoneEdge) -> bool {
        if !self.timed {
            return false;
        }
        match self.placement {
            EdgePlacement::Picker => match self.edited {
                Edited::New => true,
                _ if self.opened_all_day() => true,
                Edited::Stored => {
                    !self.opened_repeated
                        && self.kind == ZoneFormKind::Series
                        && named_clock(self.opened_zone(edge)).is_none()
                }
                _ => false,
            },
            EdgePlacement::ReadOnly => {
                self.edited == Edited::Following && !self.fixed && self.opened_all_day()
            }
            EdgePlacement::None => false,
        }
    }

    /// The zone in effect at an edge, as a save writes it: the one chosen,
    /// else the default where the edge takes it, else the one it opened
    /// with, literally. All-day: the zone it opened with, literally, where it
    /// opened all-day (47a), else none (46a); "Nur dieser Termin" none (T9,
    /// as `occurrenceZonesToSave`).
    fn zone_in_effect(&self, edge: ZoneEdge) -> Option<String> {
        if !self.timed {
            if self.edited == Edited::Occurrence {
                return None;
            }
            let opened = self.form.opened.as_ref().filter(|opened| opened.all_day)?;
            return match edge {
                ZoneEdge::Start => opened.tzid.clone(),
                ZoneEdge::End => opened.end_tzid.clone(),
            };
        }
        if self.calendar.time_zones == CalendarZones::NoZone {
            return None;
        }
        if let Some(chosen) = self.chosen(edge) {
            return chosen.tzid.clone();
        }
        if self.takes_default(edge) {
            return self.default().zone;
        }
        self.opened_zone(edge).map(str::to_string)
    }

    /// The clock an edge's fields stand on, and the stored name of a zone
    /// this device's `Intl` refuses where that puts a series edge on UTC.
    ///
    /// - All-day, and a calendar that stores no zones: the device's.
    /// - A single's edge (and "Nur dieser Termin") without a zone, on a UTC
    ///   name or on a name tzdata does not know: the device's (E10); never
    ///   UTC.
    /// - A single's edge with a zone: that zone's, read through the core,
    ///   also where `Intl` refuses it (H5).
    /// - A series edge: its zone's, or UTC where it has none (T2). Where
    ///   this device's `Intl` refuses the series' zone (its start's), both
    ///   edges stand on UTC, as the views read the series through `Intl`;
    ///   an end alone on such a zone is read through the core (H5).
    fn clock(&self, edge: ZoneEdge) -> (EdgeClock, Option<String>) {
        if self.placement == EdgePlacement::None {
            return (EdgeClock::Device, None);
        }
        let zone = self.zone_in_effect(edge);
        match self.kind {
            ZoneFormKind::Single if named_clock(zone.as_deref()).is_none() => {
                (EdgeClock::Device, None)
            }
            ZoneFormKind::Single => (EdgeClock::Zone { tzid: zone }, None),
            ZoneFormKind::Series => match self.series_unusable() {
                Some(named) => (EdgeClock::Zone { tzid: None }, Some(named)),
                None => (EdgeClock::Zone { tzid: zone }, None),
            },
        }
    }

    /// The series' zone (its start's in effect), as stored, where this
    /// device's `Intl` refuses it.
    fn series_unusable(&self) -> Option<String> {
        let zone = self.zone_in_effect(ZoneEdge::Start);
        series_clock_zone(zone.as_deref())
            .filter(|named| !usable(named, &self.form.device))
            .map(str::to_string)
    }

    fn edge_view(&self, edge: ZoneEdge) -> EdgeView {
        let zone = self.zone_in_effect(edge);
        let (clock, unusable) = self.clock(edge);
        EdgeView {
            placement: self.placement,
            clock,
            not_storable: self.not_storable(edge, zone.as_deref()),
            keeps_zone: self.takes_zone_away(edge) && named_clock(zone.as_deref()).is_some(),
            wait: self.wait(edge),
            zone,
            unusable,
        }
    }

    /// The zone in effect at an edge, canonically, where it was chosen here
    /// or the event moves to another calendar or comes from a file, and
    /// that calendar cannot keep it (139a, E4); a line to read only by the
    /// move, as nothing is chosen there. An untouched zone in its own
    /// calendar is written as read (98a).
    fn not_storable(&self, edge: ZoneEdge, zone: Option<&str>) -> Option<String> {
        if self.placement == EdgePlacement::None {
            return None;
        }
        let named = named_clock(zone)?;
        let chosen_or_moved = self.chosen(edge).is_some() || self.moved;
        (chosen_or_moved && !self.calendar.time_zones.fits(zone)).then(|| named.to_string())
    }

    /// Whether "Keine eigene Zeitzone" at an edge would take a stored zone
    /// away where the calendar cannot (H3), measured against the stored
    /// edge: never for a new event, an edge stored without a zone, or an
    /// event going into another calendar, which the save creates there.
    fn takes_zone_away(&self, edge: ZoneEdge) -> bool {
        self.placement == EdgePlacement::Picker
            && !self.calendar.clears_zone
            && !self.moved
            && named_clock(self.opened_zone(edge)).is_some()
    }

    /// T4: where the calendar keeps no end of its own, a choice or a move
    /// that leaves the edges on two clocks, compared canonically, is
    /// refused; a line to read only by the move. Kiev beside Kyiv is one
    /// clock; none beside a zone is two.
    fn end_zone_refused(&self) -> bool {
        if self.placement == EdgePlacement::None || self.calendar.end_zone {
            return false;
        }
        let touched = self.chosen(ZoneEdge::Start).is_some()
            || self.chosen(ZoneEdge::End).is_some()
            || self.moved;
        touched
            && !one_clock(
                self.zone_in_effect(ZoneEdge::Start).as_deref(),
                self.zone_in_effect(ZoneEdge::End).as_deref(),
            )
    }

    /// Why a zone choice at an edge waits (138a): only where the choice
    /// changes a stored series' start (a pick at the start, or at the end
    /// while the start follows it) and the form repeats. A series that
    /// opened all-day, or whose start moved from the one the core is asked
    /// against, waits for its start; fields that name no instant wait for
    /// times. A new event, a single and a file's appointment never wait.
    fn wait(&self, edge: ZoneEdge) -> Option<ZoneWait> {
        if self.placement != EdgePlacement::Picker || self.kind != ZoneFormKind::Series {
            return None;
        }
        let moves_start = edge == ZoneEdge::Start || !self.form.state.start.alone;
        let stored_series = match self.edited {
            Edited::Stored => self.opened_repeated && !self.form.editor.imported,
            Edited::WholeSeries => true,
            _ => false,
        };
        if !moves_start || !stored_series {
            return None;
        }
        let baseline = self.baseline?;
        if self.opened_all_day() {
            return Some(ZoneWait::Start);
        }
        let (Some(start), Some(_)) = (self.start_at, self.end_at) else {
            return Some(ZoneWait::Times);
        };
        (start != baseline).then_some(ZoneWait::Start)
    }

    fn save_refusal(&self, changed: ZoneChanges) -> Option<ZoneSaveRefusal> {
        let edges = [ZoneEdge::Start, ZoneEdge::End];
        if changed.times || changed.rule {
            if let (_, Some(zone)) = self.clock(ZoneEdge::Start) {
                return Some(ZoneSaveRefusal::Unusable { zone });
            }
        }
        for edge in edges {
            let zone = self.zone_in_effect(edge);
            if let Some(zone) = self.not_storable(edge, zone.as_deref()) {
                return Some(ZoneSaveRefusal::NotStorable { edge, zone });
            }
        }
        if self.end_zone_refused() {
            return Some(ZoneSaveRefusal::EndZone);
        }
        edges.into_iter().find_map(|edge| {
            (self.takes_zone_away(edge)
                && named_clock(self.zone_in_effect(edge).as_deref()).is_none())
            .then_some(ZoneSaveRefusal::KeepsZone { edge })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BERLIN: &str = "Europe/Berlin";
    const NEW_YORK: &str = "America/New_York";
    const KYIV: &str = "Europe/Kyiv";
    const KATHMANDU: &str = "Asia/Kathmandu";
    const WEEKLY: &str = "FREQ=WEEKLY";
    /// The clock a series without a zone stands on (T2).
    const UTC_CLOCK: EdgeClock = EdgeClock::Zone { tzid: None };

    fn zone(name: &str) -> Option<String> {
        Some(name.to_string())
    }

    fn on(name: &str) -> EdgeClock {
        EdgeClock::Zone { tzid: zone(name) }
    }

    fn picked(tzid: Option<&str>) -> Option<PickedZone> {
        Some(PickedZone {
            tzid: tzid.map(str::to_string),
        })
    }

    fn on_device(name: &str) -> EventZoneDevice {
        EventZoneDevice {
            zone: zone(name),
            unusable: Vec::new(),
        }
    }

    fn row(tzid: Option<&str>, end_tzid: Option<&str>) -> EventZoneOpened {
        EventZoneOpened {
            tzid: tzid.map(str::to_string),
            end_tzid: end_tzid.map(str::to_string),
            ..EventZoneOpened::default()
        }
    }

    fn series_row(tzid: Option<&str>, end_tzid: Option<&str>) -> EventZoneOpened {
        EventZoneOpened {
            recurrence: Some(OpenedRule {
                rrule: WEEKLY.to_string(),
            }),
            ..row(tzid, end_tzid)
        }
    }

    fn only(zones: &[&str]) -> EventZoneCalendar {
        EventZoneCalendar {
            time_zones: CalendarZones::Only(zones.iter().map(|zone| zone.to_string()).collect()),
            ..EventZoneCalendar::default()
        }
    }

    /// A new event on a device in Berlin, in a calendar with every default.
    fn new_event() -> EventZoneForm {
        EventZoneForm {
            device: on_device(BERLIN),
            ..EventZoneForm::default()
        }
    }

    /// A stored event as its editor opens it: its rule and all-day as read,
    /// the edges linked or separated as E9 says.
    fn stored(opened: EventZoneOpened) -> EventZoneForm {
        EventZoneForm {
            editor: EventZoneEditor {
                is_edit: true,
                ..EventZoneEditor::default()
            },
            now: EventZoneNow {
                rrule: opened.recurrence.as_ref().map(|rule| rule.rrule.clone()),
                all_day: opened.all_day,
                calendar_moved: false,
            },
            state: open_event_zones(Some(&opened)),
            opened: Some(opened),
            device: on_device(BERLIN),
            ..EventZoneForm::default()
        }
    }

    /// An editor opened from one occurrence of a series, with the scope
    /// given, in a calendar that keeps an occurrence's zone or not.
    fn occurrence(
        opened: EventZoneOpened,
        scope: EditScope,
        occurrence_zone: bool,
    ) -> EventZoneForm {
        let mut form = stored(opened);
        form.editor.is_occurrence = true;
        form.editor.scope = scope;
        form.calendar = Some(EventZoneCalendar {
            occurrence_zone,
            ..EventZoneCalendar::default()
        });
        form
    }

    fn view(form: &EventZoneForm) -> EventZoneView {
        event_zone_view(form).expect("the instants read")
    }

    fn save(form: &EventZoneForm) -> SavedZones {
        event_zones_to_save(form, ZoneChanges::default()).expect("the instants read")
    }

    fn saved(tzid: Option<&str>, end_tzid: Option<&str>) -> SavedZones {
        SavedZones {
            tzid: tzid.map(str::to_string),
            end_tzid: end_tzid.map(str::to_string),
            refusal: None,
        }
    }

    fn linked() -> EventZoneState {
        EventZoneState::default()
    }

    // --- open (E9) ---

    #[test]
    fn a_new_event_opens_linked() {
        let state = open_event_zones(None);
        assert_eq!(state, linked());
        assert!(!state.start.alone && !state.end.alone);
    }

    #[test]
    fn kiev_beside_kyiv_opens_linked() {
        let opened = row(Some("Europe/Kiev"), Some(KYIV));
        assert_eq!(open_event_zones(Some(&opened)), linked());
        let opened = row(Some(BERLIN), Some("europe/berlin"));
        assert_eq!(open_event_zones(Some(&opened)), linked());
    }

    #[test]
    fn a_flight_opens_separated_with_both_alone_and_nothing_chosen() {
        let state = open_event_zones(Some(&row(Some(BERLIN), Some(NEW_YORK))));
        let alone = EdgeState {
            chosen: None,
            alone: true,
        };
        assert_eq!(state.start, alone);
        assert_eq!(state.end, alone);
        assert_eq!(state.rule_clock, None);
        // Berlin beside Paris is two clocks, although their rules agree today.
        let state = open_event_zones(Some(&row(Some(BERLIN), Some("Europe/Paris"))));
        assert!(state.start.alone && state.end.alone);
        // A zone at one edge only is two clocks too.
        let state = open_event_zones(Some(&row(None, Some(BERLIN))));
        assert!(state.start.alone && state.end.alone);
    }

    #[test]
    fn none_beside_etc_utc_opens_linked() {
        for (tzid, end_tzid) in [
            (None, Some("Etc/UTC")),
            (Some("UTC"), Some("Etc/GMT")),
            (Some("UTC"), Some("Mars/Olympus")),
        ] {
            let opened = row(tzid, end_tzid);
            assert_eq!(open_event_zones(Some(&opened)), linked(), "{opened:?}");
        }
    }

    #[test]
    fn an_all_day_row_opens_linked() {
        let opened = EventZoneOpened {
            all_day: true,
            ..row(Some(BERLIN), Some(NEW_YORK))
        };
        assert_eq!(open_event_zones(Some(&opened)), linked());
    }

    // --- kind and placement ---

    #[test]
    fn an_occurrence_reads_no_zone_on_the_device_clock() {
        // "Nur dieser Termin" is a single, whatever rule the form shows.
        let form = occurrence(series_row(None, None), EditScope::Occurrence, true);
        assert!(repeats(form.now.rrule.as_deref()));
        let v = view(&form);
        assert_eq!(v.kind, ZoneFormKind::Single);
        assert_eq!(v.start.placement, EdgePlacement::Picker);
        assert_eq!(v.start.clock, EdgeClock::Device);
        assert_eq!(v.end.clock, EdgeClock::Device);
        // The whole series, from the same occurrence, stands on UTC (T2).
        let form = occurrence(series_row(None, None), EditScope::Series, true);
        let v = view(&form);
        assert_eq!(v.kind, ZoneFormKind::Series);
        assert_eq!(v.start.clock, UTC_CLOCK);
    }

    #[test]
    fn an_occurrence_without_occurrence_zone_shows_read_only_lines() {
        let form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Occurrence,
            false,
        );
        let v = view(&form);
        for edge in [&v.start, &v.end] {
            assert_eq!(edge.placement, EdgePlacement::ReadOnly);
            assert_eq!(edge.clock, on(BERLIN));
            assert_eq!(edge.zone.as_deref(), Some(BERLIN));
            assert!(!edge.keeps_zone);
            assert_eq!(edge.not_storable, None);
            assert_eq!(edge.wait, None);
        }
        assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)));
        // Without a zone: the device's clock, and none written (H6).
        let form = occurrence(series_row(None, None), EditScope::Occurrence, false);
        let v = view(&form);
        assert_eq!(v.start.clock, EdgeClock::Device);
        assert_eq!(save(&form), saved(None, None));
    }

    #[test]
    fn the_scope_radio_decides() {
        for (scope, placement) in [
            (EditScope::Series, EdgePlacement::Picker),
            (EditScope::ThisAndFuture, EdgePlacement::ReadOnly),
            (EditScope::Occurrence, EdgePlacement::Picker),
        ] {
            let form = occurrence(series_row(Some(BERLIN), Some(BERLIN)), scope, true);
            let v = view(&form);
            assert_eq!(v.start.placement, placement, "{scope:?}");
            assert_eq!(v.end.placement, placement, "{scope:?}");
            assert_eq!(v.start.clock, on(BERLIN), "{scope:?}");
        }
        // The scope a form starts with is "Nur dieser Termin".
        assert_eq!(EventZoneEditor::default().scope, EditScope::Occurrence);
    }

    #[test]
    fn a_zones_read_only_row_is_read_only_and_takes_no_default() {
        let marked = EventZoneOpened {
            zones_read_only: true,
            ..row(None, None)
        };
        let v = view(&stored(marked.clone()));
        for edge in [&v.start, &v.end] {
            assert_eq!(edge.placement, EdgePlacement::ReadOnly);
            assert_eq!(edge.clock, EdgeClock::Device);
            assert_eq!(edge.zone, None);
        }
        // Opened all-day, now with times: still no default (H4).
        let mut form = stored(EventZoneOpened {
            all_day: true,
            ..marked.clone()
        });
        form.now.all_day = false;
        let v = view(&form);
        assert_eq!(v.start.placement, EdgePlacement::ReadOnly);
        assert_eq!(v.start.zone, None);
        assert_eq!(save(&form), saved(None, None));
        // Nor where it repeats now (H2).
        let mut form = stored(marked);
        form.now.rrule = Some(WEEKLY.to_string());
        assert_eq!(view(&form).start.zone, None);
        // The same row unmarked takes the device's zone (46a, E1).
        let mut form = stored(EventZoneOpened {
            all_day: true,
            ..row(None, None)
        });
        form.now.all_day = false;
        let v = view(&form);
        assert_eq!(v.start.placement, EdgePlacement::Picker);
        assert_eq!(v.start.zone.as_deref(), Some(BERLIN));
    }

    #[test]
    fn a_marked_row_moved_is_a_single_with_pickers() {
        let mut form = stored(EventZoneOpened {
            zones_read_only: true,
            ..row(Some(BERLIN), Some(BERLIN))
        });
        form.now.calendar_moved = true;
        let v = view(&form);
        assert_eq!(v.start.placement, EdgePlacement::Picker);
        assert_eq!(v.start.clock, on(BERLIN));
    }

    #[test]
    fn a_read_only_form_stands_on_its_own_clocks() {
        let mut form = stored(row(Some(BERLIN), Some(NEW_YORK)));
        form.editor.read_only = true;
        let v = view(&form);
        assert_eq!(v.start.placement, EdgePlacement::ReadOnly);
        assert_eq!(v.start.clock, on(BERLIN));
        assert_eq!(v.end.clock, on(NEW_YORK));
        assert_eq!(save(&form), saved(Some(BERLIN), Some(NEW_YORK)));
        let mut form = stored(row(None, None));
        form.editor.read_only = true;
        let v = view(&form);
        assert_eq!(v.start.clock, EdgeClock::Device);
        assert_eq!(v.end.clock, EdgeClock::Device);
        // A series shown read-only stands on UTC, as it repeats there (T2).
        let mut form = stored(series_row(None, None));
        form.editor.read_only = true;
        assert_eq!(view(&form).start.clock, UTC_CLOCK);
    }

    #[test]
    fn all_day_has_no_placement_and_stands_on_device() {
        for opened in [row(Some(BERLIN), Some(BERLIN)), series_row(None, None)] {
            let mut form = stored(opened.clone());
            form.now.all_day = true;
            let v = view(&form);
            for edge in [&v.start, &v.end] {
                assert_eq!(edge.placement, EdgePlacement::None, "{opened:?}");
                assert_eq!(edge.clock, EdgeClock::Device, "{opened:?}");
                // What a save writes: none, as it did not open all-day (46a).
                assert_eq!(edge.zone, None, "{opened:?}");
                assert!(!edge.keeps_zone);
                assert_eq!(edge.wait, None);
            }
        }
        let mut form = new_event();
        form.now.all_day = true;
        let v = view(&form);
        assert_eq!(v.start.placement, EdgePlacement::None);
        assert_eq!(v.start.zone, None);
    }

    #[test]
    fn a_calendar_storing_no_zones_offers_no_choice() {
        let mut form = EventZoneForm {
            calendar: Some(EventZoneCalendar {
                time_zones: CalendarZones::NoZone,
                ..EventZoneCalendar::default()
            }),
            ..new_event()
        };
        let v = view(&form);
        assert_eq!(v.start.placement, EdgePlacement::None);
        assert_eq!(v.start.clock, EdgeClock::Device);
        assert_eq!(v.start.zone, None);
        form.now.rrule = Some(WEEKLY.to_string());
        let v = view(&form);
        assert_eq!(v.kind, ZoneFormKind::Series);
        assert_eq!(v.start.clock, EdgeClock::Device);
        assert_eq!(v.calendar_refuses, None);
        assert_eq!(save(&form), saved(None, None));
        // Moved there, a stored or chosen zone is not written either, and
        // nothing is refused: the calendar keeps none.
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.state.start.chosen = picked(Some(NEW_YORK));
        form.calendar = Some(EventZoneCalendar {
            time_zones: CalendarZones::NoZone,
            ..EventZoneCalendar::default()
        });
        form.now.calendar_moved = true;
        assert_eq!(save(&form), saved(None, None));
        // A form to read shows nothing there either.
        form.editor.read_only = true;
        assert_eq!(view(&form).start.placement, EdgePlacement::None);
        assert_eq!(save(&form), saved(None, None));
    }

    // --- clock (E10, T2, H5) ---

    #[test]
    fn a_zoneless_single_stands_on_the_device_clock_never_on_utc() {
        for (tzid, end_tzid) in [
            (None, None),
            (Some("UTC"), Some("Etc/GMT")),
            (Some("Mars/Olympus"), None),
        ] {
            let v = view(&stored(row(tzid, end_tzid)));
            assert_eq!(v.kind, ZoneFormKind::Single);
            assert_eq!(v.start.clock, EdgeClock::Device, "{tzid:?}");
            assert_eq!(v.end.clock, EdgeClock::Device, "{end_tzid:?}");
        }
    }

    #[test]
    fn a_zoneless_series_stands_on_utc() {
        let v = view(&stored(series_row(None, None)));
        assert_eq!(v.kind, ZoneFormKind::Series);
        assert_eq!(v.start.clock, UTC_CLOCK);
        assert_eq!(v.end.clock, UTC_CLOCK);
        assert_eq!(v.start.unusable, None);
        // A UTC name is carried as stored; the core reads it as UTC.
        let v = view(&stored(series_row(Some("Etc/UTC"), Some("Etc/UTC"))));
        assert_eq!(v.start.clock, on("Etc/UTC"));
    }

    #[test]
    fn a_utc_series_switched_off_stands_on_the_device_clock() {
        for rule in [None, Some("  ")] {
            let mut form = stored(series_row(None, None));
            form.now.rrule = rule.map(str::to_string);
            let v = view(&form);
            assert_eq!(v.kind, ZoneFormKind::Single, "{rule:?}");
            assert_eq!(v.start.clock, EdgeClock::Device, "{rule:?}");
            assert_eq!(save(&form), saved(None, None));
        }
    }

    #[test]
    fn a_new_single_stands_on_the_device_zone_clock() {
        let v = view(&new_event());
        assert_eq!(v.kind, ZoneFormKind::Single);
        for edge in [&v.start, &v.end] {
            assert_eq!(edge.placement, EdgePlacement::Picker);
            assert_eq!(edge.clock, on(BERLIN));
            assert_eq!(edge.zone.as_deref(), Some(BERLIN));
        }
    }

    #[test]
    fn a_series_on_a_zone_this_device_refuses_stands_on_utc_and_names_it() {
        let mut form = stored(series_row(Some(KYIV), Some(KYIV)));
        form.device.unusable = vec!["europe/kyiv".to_string()];
        let v = view(&form);
        for edge in [&v.start, &v.end] {
            assert_eq!(edge.clock, UTC_CLOCK);
            assert_eq!(edge.unusable.as_deref(), Some(KYIV));
            // The list's current row is the zone as stored.
            assert_eq!(edge.zone.as_deref(), Some(KYIV));
        }
        // The series' zone is its start's: on such a zone, the end stands on
        // UTC too, whatever its own zone.
        let mut form = stored(series_row(Some(KYIV), Some(NEW_YORK)));
        form.device.unusable = vec![KYIV.to_string()];
        let v = view(&form);
        assert_eq!(v.start.clock, UTC_CLOCK);
        assert_eq!(v.end.clock, UTC_CLOCK);
        assert_eq!(v.end.unusable.as_deref(), Some(KYIV));
        assert_eq!(v.end.zone.as_deref(), Some(NEW_YORK));
        // An end alone on such a zone is read through the core, as a
        // single's (H5), and nothing is refused: the series repeats on its
        // start's zone.
        let mut form = stored(series_row(Some(BERLIN), Some(KYIV)));
        form.device.unusable = vec![KYIV.to_string()];
        let v = view(&form);
        assert_eq!(v.start.clock, on(BERLIN));
        assert_eq!(v.end.clock, on(KYIV));
        assert_eq!(v.end.unusable, None);
        let changed = ZoneChanges {
            times: true,
            rule: true,
        };
        assert_eq!(event_zones_to_save(&form, changed).unwrap().refusal, None);
    }

    /// H5 decides it (DESIGN 2d, "Ohne Rückfrage"): a single's fields read
    /// a zone through the core, whatever this device's `Intl` knows. Made a
    /// series, it stands on UTC there and names the zone, as every series on
    /// such a zone does, and a changed rule is refused.
    #[test]
    fn a_single_on_a_zone_this_device_refuses_stands_on_that_zone() {
        let mut form = stored(row(Some(KYIV), Some(KYIV)));
        form.device.unusable = vec![KYIV.to_string()];
        let v = view(&form);
        assert_eq!(v.start.clock, on(KYIV));
        assert_eq!(v.start.unusable, None);
        let times = ZoneChanges {
            times: true,
            rule: false,
        };
        let answer = event_zones_to_save(&form, times).unwrap();
        assert_eq!(answer, saved(Some(KYIV), Some(KYIV)));
        let mut series = form.clone();
        series.now.rrule = Some(WEEKLY.to_string());
        let v = view(&series);
        assert_eq!(v.start.clock, UTC_CLOCK);
        assert_eq!(v.start.unusable.as_deref(), Some(KYIV));
        let rule = ZoneChanges {
            times: false,
            rule: true,
        };
        assert_eq!(
            event_zones_to_save(&series, rule).unwrap().refusal,
            Some(ZoneSaveRefusal::Unusable {
                zone: KYIV.to_string(),
            })
        );
        // "Nur dieser Termin" stands on its zone too.
        let mut form = occurrence(
            series_row(Some(KYIV), Some(KYIV)),
            EditScope::Occurrence,
            true,
        );
        form.device.unusable = vec![KYIV.to_string()];
        assert_eq!(view(&form).start.clock, on(KYIV));
    }

    // --- defaults (E1, H2, 22a, 26a, 46a, 117a) ---

    #[test]
    fn a_new_single_gets_the_device_zone_on_both_edges() {
        assert_eq!(save(&new_event()), saved(Some(BERLIN), Some(BERLIN)));
    }

    #[test]
    fn a_new_single_in_a_calendar_without_it_gets_none_and_no_question() {
        let form = EventZoneForm {
            calendar: Some(only(&[NEW_YORK])),
            ..new_event()
        };
        let v = view(&form);
        assert_eq!(v.start.zone, None);
        assert_eq!(v.start.clock, EdgeClock::Device);
        assert_eq!(v.start.not_storable, None);
        assert_eq!(v.calendar_refuses, None);
        assert_eq!(save(&form), saved(None, None));
    }

    #[test]
    fn a_new_series_there_asks_22a() {
        let mut form = EventZoneForm {
            calendar: Some(only(&[NEW_YORK])),
            ..new_event()
        };
        form.now.rrule = Some(WEEKLY.to_string());
        let v = view(&form);
        assert_eq!(v.calendar_refuses.as_deref(), Some(BERLIN));
        assert_eq!(v.start.zone, None);
        assert_eq!(v.start.clock, UTC_CLOCK);
        // The device's zone is named canonically.
        form.device = on_device("Europe/Kiev");
        assert_eq!(view(&form).calendar_refuses.as_deref(), Some(KYIV));
    }

    #[test]
    fn a_zoneless_stored_single_keeps_none() {
        let form = stored(row(None, None));
        let v = view(&form);
        assert_eq!(v.start.zone, None);
        assert_eq!(v.end.zone, None);
        assert_eq!(save(&form), saved(None, None));
    }

    #[test]
    fn a_zoneless_stored_single_that_repeats_takes_the_default_and_may_ask() {
        for (tzid, end_tzid) in [(None, None), (Some("UTC"), Some("Etc/UTC"))] {
            let mut form = stored(row(tzid, end_tzid));
            form.now.rrule = Some(WEEKLY.to_string());
            let v = view(&form);
            assert_eq!(v.kind, ZoneFormKind::Series);
            assert_eq!(v.start.zone.as_deref(), Some(BERLIN), "{tzid:?}");
            assert_eq!(v.end.zone.as_deref(), Some(BERLIN), "{end_tzid:?}");
            assert_eq!(v.start.clock, on(BERLIN));
            assert_eq!(v.calendar_refuses, None);
            assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)));
            // Where the calendar cannot keep it, the series stands on UTC,
            // and the save asks first (22a, H2).
            form.calendar = Some(only(&[NEW_YORK]));
            let v = view(&form);
            assert_eq!(v.calendar_refuses.as_deref(), Some(BERLIN));
            assert_eq!(v.start.zone, None);
            assert_eq!(v.start.clock, UTC_CLOCK);
        }
    }

    /// H2 per edge: a single that repeats keeps a zone where it has one
    /// (E6), and an edge without one gets the device's, so no edge moves to
    /// UTC unannounced.
    #[test]
    fn a_half_zoned_single_that_repeats_gives_its_zoneless_edge_the_default() {
        let mut form = stored(row(Some(NEW_YORK), None));
        form.now.rrule = Some(WEEKLY.to_string());
        let v = view(&form);
        assert_eq!(v.start.zone.as_deref(), Some(NEW_YORK));
        assert_eq!(v.end.zone.as_deref(), Some(BERLIN));
        assert_eq!(v.end.clock, on(BERLIN));
        assert_eq!(v.calendar_refuses, None);
        assert_eq!(save(&form), saved(Some(NEW_YORK), Some(BERLIN)));
        let mut form = stored(row(Some("Etc/UTC"), Some(NEW_YORK)));
        form.now.rrule = Some(WEEKLY.to_string());
        assert_eq!(save(&form), saved(Some(BERLIN), Some(NEW_YORK)));
        // A single keeps its zoneless edge as read.
        form.now.rrule = None;
        assert_eq!(save(&form), saved(Some("Etc/UTC"), Some(NEW_YORK)));
    }

    #[test]
    fn a_chosen_no_zone_is_never_overwritten_by_h2() {
        let mut form = stored(row(None, None));
        form.now.rrule = Some(WEEKLY.to_string());
        form.calendar = Some(only(&[NEW_YORK]));
        form.state.start.chosen = picked(None);
        form.state.end.chosen = picked(None);
        let v = view(&form);
        assert_eq!(v.start.zone, None);
        assert_eq!(v.start.clock, UTC_CLOCK);
        assert_eq!(
            v.calendar_refuses, None,
            "nothing to ask: no zone was chosen"
        );
        assert_eq!(save(&form), saved(None, None));
        // Nor is it on a new event by E1.
        let mut form = new_event();
        form.state.start.chosen = picked(None);
        form.state.end.chosen = picked(None);
        assert_eq!(view(&form).start.clock, EdgeClock::Device);
        assert_eq!(save(&form), saved(None, None));
    }

    #[test]
    fn a_device_on_utc_or_an_unknown_name_gives_none() {
        let none = DeviceDefault {
            zone: None,
            refused: None,
        };
        for name in [None, Some("UTC"), Some("Etc/GMT"), Some("Mars/Olympus")] {
            let device = EventZoneDevice {
                zone: name.map(str::to_string),
                unusable: Vec::new(),
            };
            assert_eq!(device_default_zone(None, &device), none, "{name:?}");
            let form = EventZoneForm {
                device,
                ..new_event()
            };
            let v = view(&form);
            assert_eq!(v.start.zone, None, "{name:?}");
            assert_eq!(v.start.clock, EdgeClock::Device, "{name:?}");
        }
    }

    #[test]
    fn the_default_is_spelled_as_this_device_can_use_it() {
        let old = EventZoneDevice {
            zone: zone("Europe/Kiev"),
            unusable: vec![KYIV.to_string()],
        };
        let current = on_device("Europe/Kiev");
        let default = |device: &EventZoneDevice| device_default_zone(None, device).zone;
        assert_eq!(default(&old).as_deref(), Some("Europe/Kiev"));
        assert_eq!(default(&current).as_deref(), Some(KYIV));
        assert_eq!(
            default(&on_device("europe/berlin")).as_deref(),
            Some(BERLIN)
        );
        // Neither spelling usable: tzdata's.
        let neither = EventZoneDevice {
            zone: zone("Europe/Kiev"),
            unusable: vec!["europe/kyiv".to_string(), "Europe/Kiev".to_string()],
        };
        assert_eq!(default(&neither).as_deref(), Some(KYIV));
        assert_eq!(spelled_zone("Mars/Olympus", &current), "Mars/Olympus");
        // The form's default is spelled the same way.
        let form = EventZoneForm {
            device: old,
            ..new_event()
        };
        let v = view(&form);
        assert_eq!(v.start.zone.as_deref(), Some("Europe/Kiev"));
        assert_eq!(v.start.clock, on("Europe/Kiev"));
    }

    #[test]
    fn opened_all_day_now_timed_takes_the_default() {
        let all_day = EventZoneOpened {
            all_day: true,
            ..row(Some(NEW_YORK), Some(NEW_YORK))
        };
        let all_day_series = EventZoneOpened {
            all_day: true,
            ..series_row(Some(NEW_YORK), Some(NEW_YORK))
        };
        let timed = |mut form: EventZoneForm| {
            form.now.all_day = false;
            form
        };
        for form in [
            timed(stored(all_day.clone())),
            timed(stored(all_day_series.clone())),
            timed(occurrence(
                all_day_series.clone(),
                EditScope::Occurrence,
                true,
            )),
            timed(occurrence(all_day_series.clone(), EditScope::Series, false)),
        ] {
            let v = view(&form);
            assert_eq!(v.start.zone.as_deref(), Some(BERLIN), "{:?}", form.editor);
            assert_eq!(v.end.zone.as_deref(), Some(BERLIN), "{:?}", form.editor);
        }
        // Not "Nur dieser Termin" where the calendar keeps no occurrence's
        // zone (H6): the line shows none.
        let form = timed(occurrence(
            all_day_series.clone(),
            EditScope::Occurrence,
            false,
        ));
        assert_eq!(view(&form).start.zone, None);
        // "Dieses und alle folgenden" shows what its tail gets (21a).
        let form = timed(occurrence(all_day_series, EditScope::ThisAndFuture, false));
        let v = view(&form);
        assert_eq!(v.start.placement, EdgePlacement::ReadOnly);
        assert_eq!(v.start.zone.as_deref(), Some(BERLIN));
        assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)));
    }

    #[test]
    fn the_following_scope_shows_the_series_zones_or_none_all_day() {
        let form = occurrence(
            series_row(Some(NEW_YORK), Some(NEW_YORK)),
            EditScope::ThisAndFuture,
            true,
        );
        let v = view(&form);
        assert_eq!(v.kind, ZoneFormKind::Series);
        assert_eq!(v.start.zone.as_deref(), Some(NEW_YORK));
        let mut form = form;
        form.now.all_day = true;
        assert_eq!(save(&form), saved(None, None));
        // A tail without a rule is a single; turning timed takes E1, and
        // where the calendar refuses, none without a question.
        let mut form = occurrence(
            EventZoneOpened {
                all_day: true,
                ..series_row(None, None)
            },
            EditScope::ThisAndFuture,
            false,
        );
        form.now = EventZoneNow::default();
        form.calendar = Some(only(&[NEW_YORK]));
        let v = view(&form);
        assert_eq!(v.kind, ZoneFormKind::Single);
        assert_eq!(v.start.zone, None);
        assert_eq!(v.calendar_refuses, None);
        form.calendar = None;
        let v = view(&form);
        assert_eq!(v.start.zone.as_deref(), Some(BERLIN));
        assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)));
    }

    #[test]
    fn a_line_to_read_is_judged_where_the_event_moves_or_comes_from_a_file() {
        // "Dieses und alle folgenden" into a calendar without its zone (E4).
        let mut form = occurrence(
            series_row(Some(KATHMANDU), Some(KATHMANDU)),
            EditScope::ThisAndFuture,
            true,
        );
        form.calendar = Some(only(&[BERLIN, NEW_YORK]));
        let v = view(&form);
        assert_eq!(v.start.placement, EdgePlacement::ReadOnly);
        // In its own calendar, never (98a).
        assert_eq!(v.start.not_storable, None);
        assert_eq!(save(&form).refusal, None);
        form.now.calendar_moved = true;
        assert_eq!(view(&form).start.not_storable.as_deref(), Some(KATHMANDU));
        assert_eq!(
            save(&form).refusal,
            Some(ZoneSaveRefusal::NotStorable {
                edge: ZoneEdge::Start,
                zone: KATHMANDU.to_string(),
            })
        );
        // A tail on two clocks into a calendar that keeps no end (T4).
        let mut form = occurrence(
            series_row(Some(BERLIN), Some(NEW_YORK)),
            EditScope::ThisAndFuture,
            true,
        );
        form.calendar = Some(EventZoneCalendar {
            end_zone: false,
            ..EventZoneCalendar::default()
        });
        assert!(!view(&form).end_zone_refused);
        form.now.calendar_moved = true;
        assert!(view(&form).end_zone_refused);
        assert_eq!(save(&form).refusal, Some(ZoneSaveRefusal::EndZone));
        // An invitation from a file, read-only: it goes into the calendar.
        let mut form = stored(row(Some(KATHMANDU), Some(KATHMANDU)));
        form.editor.read_only = true;
        form.editor.imported = true;
        form.calendar = Some(only(&[BERLIN]));
        assert_eq!(view(&form).start.placement, EdgePlacement::ReadOnly);
        assert_eq!(
            save(&form).refusal,
            Some(ZoneSaveRefusal::NotStorable {
                edge: ZoneEdge::Start,
                zone: KATHMANDU.to_string(),
            })
        );
        form.editor.imported = false;
        assert_eq!(save(&form).refusal, None);
    }

    #[test]
    fn a_moved_occurrence_is_a_single_there_with_pickers() {
        let tokyo = "Asia/Tokyo";
        let mut form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Occurrence,
            false,
        );
        form.state.start.chosen = picked(Some(tokyo));
        form.state.end.chosen = picked(Some(tokyo));
        assert_eq!(view(&form).start.placement, EdgePlacement::ReadOnly);
        assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)));
        form.now.calendar_moved = true;
        let v = view(&form);
        assert_eq!(v.kind, ZoneFormKind::Single);
        assert_eq!(v.start.placement, EdgePlacement::Picker);
        // The zones chosen stay (139a).
        assert_eq!(save(&form), saved(Some(tokyo), Some(tokyo)));
        form.calendar = Some(only(&[BERLIN]));
        assert_eq!(
            save(&form).refusal,
            Some(ZoneSaveRefusal::NotStorable {
                edge: ZoneEdge::Start,
                zone: tokyo.to_string(),
            })
        );
        // Opened all-day and given times, it takes the device's default
        // there, as a single does (46a, E1); in its own calendar it reads.
        let mut form = occurrence(
            EventZoneOpened {
                all_day: true,
                ..series_row(Some(NEW_YORK), Some(NEW_YORK))
            },
            EditScope::Occurrence,
            false,
        );
        form.now.all_day = false;
        assert_eq!(save(&form), saved(None, None));
        form.now.calendar_moved = true;
        assert_eq!(view(&form).start.placement, EdgePlacement::Picker);
        assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)));
    }

    #[test]
    fn device_default_op_answers_as_the_form_default() {
        let ask = |question: serde_json::Value| {
            event_zone_form_json(&question.to_string()).expect("the question reads")
        };
        assert_eq!(
            ask(json!({
                "op": "deviceDefault",
                "calendar": {"id": "work", "name": "Work", "color": null, "read_only": false,
                             "time_zones": [NEW_YORK]},
                "device": {"zone": BERLIN}
            })),
            r#"{"zone":null,"refused":"Europe/Berlin"}"#
        );
        assert_eq!(
            ask(json!({
                "op": "deviceDefault",
                "device": {"zone": "Europe/Kiev", "unusable": [KYIV]}
            })),
            r#"{"zone":"Europe/Kiev","refused":null}"#
        );
        assert_eq!(
            ask(json!({
                "op": "deviceDefault",
                "calendar": {"time_zones": "none"},
                "device": {"zone": BERLIN}
            })),
            r#"{"zone":null,"refused":null}"#
        );
        assert_eq!(
            ask(json!({"op": "spell", "zone": "europe/kiev", "device": {"zone": BERLIN}})),
            r#""Europe/Kyiv""#
        );
    }

    // --- verdicts (E4, T4, H3, 98a, 139a) ---

    #[test]
    fn a_chosen_end_zone_an_exchange_like_list_lacks_is_refused_at_the_end_only() {
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.calendar = Some(only(&[BERLIN, NEW_YORK]));
        form.state.end = EdgeState {
            chosen: picked(Some(KATHMANDU)),
            alone: true,
        };
        let v = view(&form);
        assert_eq!(v.start.not_storable, None);
        assert_eq!(v.end.not_storable.as_deref(), Some(KATHMANDU));
        assert_eq!(
            save(&form),
            SavedZones {
                refusal: Some(ZoneSaveRefusal::NotStorable {
                    edge: ZoneEdge::End,
                    zone: KATHMANDU.to_string(),
                }),
                ..saved(Some(BERLIN), Some(KATHMANDU))
            }
        );
    }

    #[test]
    fn an_untouched_stored_zone_in_its_own_calendar_is_not_refused() {
        let mut form = stored(row(Some(KATHMANDU), Some(KATHMANDU)));
        form.calendar = Some(only(&[BERLIN]));
        let v = view(&form);
        assert_eq!(v.start.not_storable, None);
        assert_eq!(v.end.not_storable, None);
        assert_eq!(save(&form), saved(Some(KATHMANDU), Some(KATHMANDU)));
    }

    #[test]
    fn a_calendar_move_refuses_an_untouched_stored_single() {
        let mut form = stored(row(Some(KATHMANDU), Some(KATHMANDU)));
        form.calendar = Some(only(&[BERLIN]));
        form.now.calendar_moved = true;
        let v = view(&form);
        assert_eq!(v.start.not_storable.as_deref(), Some(KATHMANDU));
        assert_eq!(v.end.not_storable.as_deref(), Some(KATHMANDU));
        assert_eq!(
            save(&form).refusal,
            Some(ZoneSaveRefusal::NotStorable {
                edge: ZoneEdge::Start,
                zone: KATHMANDU.to_string(),
            })
        );
        // A link moves where the list names its zone, and stays as spelled.
        let mut form = stored(row(Some("Asia/Calcutta"), Some("Asia/Calcutta")));
        form.calendar = Some(only(&["Asia/Kolkata"]));
        form.now.calendar_moved = true;
        assert_eq!(view(&form).start.not_storable, None);
        assert_eq!(
            save(&form),
            saved(Some("Asia/Calcutta"), Some("Asia/Calcutta"))
        );
    }

    #[test]
    fn an_import_counts_as_moved() {
        let mut form = stored(row(Some(KATHMANDU), Some(KATHMANDU)));
        form.editor = EventZoneEditor {
            imported: true,
            ..EventZoneEditor::default()
        };
        form.calendar = Some(only(&[BERLIN]));
        assert_eq!(view(&form).start.not_storable.as_deref(), Some(KATHMANDU));
    }

    #[test]
    fn end_zone_false_refuses_two_clocks_only_after_a_choice_or_move() {
        let calendar = EventZoneCalendar {
            end_zone: false,
            ..EventZoneCalendar::default()
        };
        let mut form = stored(row(Some(BERLIN), Some(NEW_YORK)));
        form.calendar = Some(calendar);
        assert!(!view(&form).end_zone_refused);
        assert_eq!(save(&form).refusal, None);
        let mut chosen = form.clone();
        chosen.state.end.chosen = picked(Some("Asia/Tokyo"));
        assert!(view(&chosen).end_zone_refused);
        assert_eq!(save(&chosen).refusal, Some(ZoneSaveRefusal::EndZone));
        let mut moved = form.clone();
        moved.now.calendar_moved = true;
        assert!(view(&moved).end_zone_refused);
        // A choice that leaves one clock is kept.
        let mut one = form;
        one.state.end.chosen = picked(Some(BERLIN));
        assert!(!view(&one).end_zone_refused);
        assert_eq!(save(&one).refusal, None);
    }

    #[test]
    fn end_zone_false_accepts_kiev_beside_kyiv() {
        let mut form = new_event();
        form.calendar = Some(EventZoneCalendar {
            end_zone: false,
            ..EventZoneCalendar::default()
        });
        form.state.start.chosen = picked(Some("Europe/Kiev"));
        form.state.end.chosen = picked(Some(KYIV));
        assert!(!view(&form).end_zone_refused);
    }

    #[test]
    fn end_zone_false_refuses_none_beside_a_zone() {
        let mut form = new_event();
        form.calendar = Some(EventZoneCalendar {
            end_zone: false,
            ..EventZoneCalendar::default()
        });
        form.state.end = EdgeState {
            chosen: picked(None),
            alone: true,
        };
        assert!(view(&form).end_zone_refused);
        assert_eq!(save(&form).refusal, Some(ZoneSaveRefusal::EndZone));
    }

    /// H3, measured against the stored edge: "Keine eigene Zeitzone" is
    /// marked only where choosing it would take a stored zone away.
    #[test]
    fn clears_zone_false_marks_the_no_zone_row_only_where_a_stored_zone_would_go() {
        let keeps = EventZoneCalendar {
            clears_zone: false,
            ..EventZoneCalendar::default()
        };
        let mut form = stored(row(Some(BERLIN), None));
        form.calendar = Some(keeps.clone());
        let v = view(&form);
        assert!(v.start.keeps_zone);
        assert!(!v.end.keeps_zone, "stored without a zone");
        assert_eq!(save(&form).refusal, None);
        // A zone picked by mistake at the zoneless end can go again.
        let mut mistaken = form.clone();
        mistaken.state.end.chosen = picked(Some("Asia/Tokyo"));
        assert!(!view(&mistaken).end.keeps_zone);
        // A form that took the start's zone away: the row is the current
        // one, and the save is refused.
        let mut taken = form.clone();
        taken.state.start.chosen = picked(None);
        assert!(!view(&taken).start.keeps_zone);
        assert_eq!(
            save(&taken).refusal,
            Some(ZoneSaveRefusal::KeepsZone {
                edge: ZoneEdge::Start
            })
        );
        // Not in another calendar: the save creates the event there.
        taken.now.calendar_moved = true;
        assert!(!view(&taken).start.keeps_zone);
        assert_eq!(save(&taken).refusal, None);
        // A new event has nothing to lose.
        let form = EventZoneForm {
            calendar: Some(keeps),
            ..new_event()
        };
        assert!(!view(&form).start.keeps_zone);
        // Nor where the edge shows no choice.
        let mut form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Occurrence,
            false,
        );
        form.calendar.as_mut().unwrap().clears_zone = false;
        assert!(!view(&form).start.keeps_zone);
    }

    #[test]
    fn calendar_rows_without_the_t8_fields_read_as_calendar_does() {
        let row = json!({"id": "work", "name": "Work", "color": null, "read_only": false});
        let read: EventZoneCalendar = serde_json::from_value(row.clone()).unwrap();
        let calendar: crate::Calendar = serde_json::from_value(row).unwrap();
        assert_eq!(read.time_zones, calendar.time_zones);
        assert_eq!(read.end_zone, calendar.end_zone);
        assert_eq!(read.occurrence_zone, calendar.occurrence_zone);
        assert_eq!(read.clears_zone, calendar.clears_zone);
        assert_eq!(
            read,
            EventZoneCalendar {
                time_zones: CalendarZones::Every,
                end_zone: true,
                occurrence_zone: false,
                clears_zone: true,
            }
        );
        assert_eq!(read, EventZoneCalendar::default());
    }

    #[test]
    fn an_event_row_without_zones_read_only_reads_false() {
        let mut event = json!({
            "id": "e1", "calendar_id": "work", "title": "Call",
            "description": null, "location": null,
            "start": "2026-11-30T09:00:00Z", "end": "2026-11-30T10:00:00Z",
            "all_day": false, "recurrence": {"rrule": WEEKLY, "exceptions": []},
            "tzid": BERLIN, "end_tzid": NEW_YORK,
            "color_label": null, "reminders": [], "sound": null, "attendees": [],
            "created_at": "2026-11-01T00:00:00Z", "updated_at": "2026-11-28T00:00:00Z",
            "etag": null
        });
        let _: crate::Event = serde_json::from_value(event.clone()).expect("a whole row");
        let read: EventZoneOpened = serde_json::from_value(event.clone()).unwrap();
        assert!(!read.zones_read_only);
        assert_eq!(read, series_row(Some(BERLIN), Some(NEW_YORK)));
        event["zones_read_only"] = json!(true);
        let read: EventZoneOpened = serde_json::from_value(event).unwrap();
        assert!(read.zones_read_only);
        // A file's appointment may carry no zones at all.
        let read: EventZoneOpened = serde_json::from_value(json!({"all_day": false})).unwrap();
        assert_eq!(read, row(None, None));
    }

    // --- wait (138a) ---

    fn at(start: &str, end: &str, baseline: &str) -> EventZoneInstants {
        EventZoneInstants {
            start_at: zone(start),
            end_at: zone(end),
            baseline_start: zone(baseline),
            ..EventZoneInstants::default()
        }
    }

    fn start_moved() -> EventZoneInstants {
        at(
            "2026-12-07T09:30:00Z",
            "2026-12-07T10:00:00Z",
            "2026-12-07T09:00:00Z",
        )
    }

    #[test]
    fn a_stored_series_waits_when_its_start_moved() {
        let mut form = stored(series_row(Some(BERLIN), Some(BERLIN)));
        // One instant, three spellings: nothing moved.
        for baseline in [
            "2026-12-07T09:00:00.000+00:00",
            "2026-12-07T10:00:00+01:00",
            "2026-12-07T09:00:00Z",
        ] {
            form.instants = at("2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z", baseline);
            let v = view(&form);
            assert_eq!(v.start.wait, None, "{baseline}");
            assert_eq!(v.end.wait, None, "{baseline}");
        }
        form.instants = start_moved();
        let v = view(&form);
        assert_eq!(v.start.wait, Some(ZoneWait::Start));
        // Linked: a pick at the end moves the start too.
        assert_eq!(v.end.wait, Some(ZoneWait::Start));
        form.instants.end_at = None;
        assert_eq!(view(&form).start.wait, Some(ZoneWait::Times));
        // The whole series from an occurrence waits alike.
        let mut form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Series,
            true,
        );
        form.instants = start_moved();
        assert_eq!(view(&form).start.wait, Some(ZoneWait::Start));
        // Measured against the occurrence the fields opened with, nothing
        // waits.
        form.instants = at(
            "2026-12-14T08:00:00Z",
            "2026-12-14T09:00:00Z",
            "2026-12-14T08:00:00Z",
        );
        assert_eq!(view(&form).start.wait, None);
    }

    #[test]
    fn an_opened_all_day_series_waits_for_start() {
        let mut form = stored(EventZoneOpened {
            all_day: true,
            ..series_row(None, None)
        });
        form.now.all_day = false;
        form.instants = at(
            "2026-12-07T09:00:00Z",
            "2026-12-07T10:00:00Z",
            "2026-12-07T09:00:00Z",
        );
        let v = view(&form);
        assert_eq!(v.start.wait, Some(ZoneWait::Start));
        assert_eq!(v.end.wait, Some(ZoneWait::Start));
    }

    #[test]
    fn an_end_button_of_a_separated_series_never_waits() {
        let mut form = stored(series_row(Some(BERLIN), Some(NEW_YORK)));
        form.instants = start_moved();
        let v = view(&form);
        assert_eq!(v.start.wait, Some(ZoneWait::Start));
        assert_eq!(v.end.wait, None);
    }

    #[test]
    fn new_single_and_import_never_wait() {
        // A new series.
        let mut form = new_event();
        form.now.rrule = Some(WEEKLY.to_string());
        form.instants = start_moved();
        assert_eq!(view(&form).start.wait, None);
        // A stored single that repeats now.
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.now.rrule = Some(WEEKLY.to_string());
        form.instants = start_moved();
        assert_eq!(view(&form).start.wait, None);
        // A file's series.
        let mut form = stored(series_row(Some(BERLIN), Some(BERLIN)));
        form.editor = EventZoneEditor {
            imported: true,
            ..EventZoneEditor::default()
        };
        form.instants = start_moved();
        assert_eq!(view(&form).start.wait, None);
        // A stored series whose rule was switched off.
        let mut form = stored(series_row(Some(BERLIN), Some(BERLIN)));
        form.now.rrule = None;
        form.instants = start_moved();
        assert_eq!(view(&form).start.wait, None);
    }

    // --- save (E6, E7, 3a, 46a, 47a) ---

    #[test]
    fn an_untouched_stored_single_saves_its_zones_byte_for_byte() {
        for (tzid, end_tzid) in [
            (Some("Asia/Calcutta"), Some("Asia/Calcutta")),
            (Some("UTC"), Some("UTC")),
            (Some("europe/berlin"), Some(NEW_YORK)),
        ] {
            assert_eq!(save(&stored(row(tzid, end_tzid))), saved(tzid, end_tzid));
        }
    }

    #[test]
    fn a_single_on_two_zones_becomes_a_series_with_both() {
        let mut form = stored(row(Some(BERLIN), Some(NEW_YORK)));
        form.now.rrule = Some(WEEKLY.to_string());
        assert_eq!(save(&form), saved(Some(BERLIN), Some(NEW_YORK)));
    }

    #[test]
    fn a_series_switched_off_keeps_its_zones() {
        let mut form = stored(series_row(Some(BERLIN), Some(NEW_YORK)));
        form.now.rrule = None;
        assert_eq!(save(&form), saved(Some(BERLIN), Some(NEW_YORK)));
    }

    #[test]
    fn a_chosen_zone_is_written_as_chosen_and_the_spell_op_spells_it() {
        let old = EventZoneDevice {
            zone: zone("Europe/Kiev"),
            unusable: vec![KYIV.to_string()],
        };
        // The device's own row in the list ("Dieses Gerät") names its zone
        // as the device does.
        let question = EventZoneQuestion::Spell {
            zone: "Europe/Kiev".to_string(),
            device: old.clone(),
        };
        assert_eq!(
            event_zone_form(&question),
            Some(EventZoneAnswer::Spell("Europe/Kiev".to_string()))
        );
        // tzdata's spelling where neither is usable: nothing better to write.
        let question = EventZoneQuestion::Spell {
            zone: KYIV.to_string(),
            device: old.clone(),
        };
        assert_eq!(
            event_zone_form(&question),
            Some(EventZoneAnswer::Spell(KYIV.to_string()))
        );
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.device = old;
        form.state.start.chosen = picked(Some("Europe/Kiev"));
        form.state.end.chosen = picked(Some("Europe/Kiev"));
        assert_eq!(save(&form), saved(Some("Europe/Kiev"), Some("Europe/Kiev")));
    }

    #[test]
    fn all_day_writes_none_unless_it_opened_all_day() {
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.now.all_day = true;
        assert_eq!(save(&form), saved(None, None));
        let form = stored(EventZoneOpened {
            all_day: true,
            ..row(Some(BERLIN), None)
        });
        assert_eq!(save(&form), saved(Some(BERLIN), None));
        assert_eq!(view(&form).start.zone.as_deref(), Some(BERLIN));
        let mut form = new_event();
        form.now.all_day = true;
        assert_eq!(save(&form), saved(None, None));
    }

    #[test]
    fn an_all_day_occurrence_writes_none_as_t9_says() {
        let opened = EventZoneOpened {
            all_day: true,
            ..series_row(Some(BERLIN), Some(BERLIN))
        };
        // The whole series and its tail write the zones as read (47a) ...
        for scope in [EditScope::Series, EditScope::ThisAndFuture] {
            let form = occurrence(opened.clone(), scope, true);
            assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)), "{scope:?}");
        }
        // ... "Nur dieser Termin" none, also where it moves (T9,
        // `occurrenceZonesToSave`), and the view shows what it writes.
        let mut form = occurrence(opened, EditScope::Occurrence, true);
        assert_eq!(save(&form), saved(None, None));
        assert_eq!(view(&form).start.zone, None);
        form.now.calendar_moved = true;
        assert_eq!(save(&form), saved(None, None));
    }

    #[test]
    fn a_marked_row_saves_its_zones_as_read() {
        let mut form = stored(EventZoneOpened {
            zones_read_only: true,
            ..row(Some(BERLIN), Some(BERLIN))
        });
        // A pick an editor sent anyway counts only where a picker shows.
        form.state.start.chosen = picked(Some(NEW_YORK));
        assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)));
    }

    #[test]
    fn the_refusal_order_is_unusable_then_not_storable_start_end_then_end_zone() {
        let mut form = stored(series_row(Some(KYIV), Some(NEW_YORK)));
        form.device.unusable = vec![KYIV.to_string()];
        form.now.calendar_moved = true;
        form.state.end.chosen = picked(Some("Asia/Tokyo"));
        let calendar = |zones: &[&str]| EventZoneCalendar {
            end_zone: false,
            clears_zone: false,
            ..only(zones)
        };
        form.calendar = Some(calendar(&[BERLIN]));
        let refusal = |form: &EventZoneForm, times| {
            let changed = ZoneChanges { times, rule: false };
            event_zones_to_save(form, changed).unwrap().refusal
        };
        assert_eq!(
            refusal(&form, true),
            Some(ZoneSaveRefusal::Unusable {
                zone: KYIV.to_string(),
            })
        );
        assert_eq!(
            refusal(&form, false),
            Some(ZoneSaveRefusal::NotStorable {
                edge: ZoneEdge::Start,
                zone: KYIV.to_string(),
            })
        );
        form.calendar = Some(calendar(&[BERLIN, KYIV]));
        assert_eq!(
            refusal(&form, false),
            Some(ZoneSaveRefusal::NotStorable {
                edge: ZoneEdge::End,
                zone: "Asia/Tokyo".to_string(),
            })
        );
        form.calendar = Some(calendar(&[BERLIN, KYIV, "Asia/Tokyo"]));
        assert_eq!(refusal(&form, false), Some(ZoneSaveRefusal::EndZone));
        // In its own calendar, taking the start's zone away comes last (H3).
        form.now.calendar_moved = false;
        form.state.start.chosen = picked(None);
        form.state.end.chosen = picked(None);
        assert_eq!(
            refusal(&form, false),
            Some(ZoneSaveRefusal::KeepsZone {
                edge: ZoneEdge::Start
            })
        );
        // An end taken to no zone where the calendar keeps neither an end
        // nor no zone: the end zone comes before the zone taken away.
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.calendar = Some(EventZoneCalendar {
            end_zone: false,
            clears_zone: false,
            ..EventZoneCalendar::default()
        });
        form.state.end = EdgeState {
            chosen: picked(None),
            alone: true,
        };
        assert_eq!(refusal(&form, false), Some(ZoneSaveRefusal::EndZone));
    }

    #[test]
    fn unusable_refuses_only_changed_times_or_rule() {
        let mut form = stored(series_row(Some(KYIV), Some(KYIV)));
        form.device.unusable = vec![KYIV.to_string()];
        let refusal = |form: &EventZoneForm, times, rule| {
            event_zones_to_save(form, ZoneChanges { times, rule })
                .unwrap()
                .refusal
        };
        let at_start = Some(ZoneSaveRefusal::Unusable {
            zone: KYIV.to_string(),
        });
        assert_eq!(refusal(&form, false, false), None);
        assert_eq!(refusal(&form, true, false), at_start);
        assert_eq!(refusal(&form, false, true), at_start);
        assert_eq!(save(&form), saved(Some(KYIV), Some(KYIV)));
        // A zone chosen there may be saved: the fields stand on it.
        form.state.start.chosen = picked(Some(BERLIN));
        form.state.end.chosen = picked(Some(BERLIN));
        assert_eq!(refusal(&form, true, true), None);
        // The end alone left on that zone stands on it through the core.
        form.state.end.chosen = None;
        form.state.end.alone = true;
        assert_eq!(refusal(&form, true, true), None);
        assert_eq!(view(&form).end.clock, on(KYIV));
        // A zone chosen at the end alone leaves the series on its zone.
        form.state.start.chosen = None;
        form.state.end.chosen = picked(Some(BERLIN));
        assert_eq!(refusal(&form, true, false), at_start);
    }

    // --- the door ---

    #[test]
    fn the_door_reads_a_whole_calendar_row_and_event_row() {
        let event = json!({
            "id": "e1", "calendar_id": "work", "title": "Flight",
            "description": null, "location": null,
            "start": "2026-11-30T09:00:00Z", "end": "2026-11-30T18:00:00Z",
            "all_day": false, "recurrence": {"rrule": WEEKLY, "exceptions": []},
            "tzid": BERLIN, "end_tzid": NEW_YORK,
            "color_label": null, "reminders": [], "sound": null, "attendees": [],
            "created_at": "2026-11-01T00:00:00Z", "updated_at": "2026-11-28T00:00:00Z",
            "etag": null
        });
        let calendar = json!({"id": "work", "name": "Work", "color": null, "read_only": false});
        let _: crate::Event = serde_json::from_value(event.clone()).expect("a whole event row");
        let _: crate::Calendar = serde_json::from_value(calendar.clone()).expect("a whole row");
        let opened = event_zone_form_json(&json!({"op": "open", "opened": event}).to_string());
        assert_eq!(
            opened.unwrap(),
            concat!(
                r#"{"start":{"chosen":null,"alone":true},"#,
                r#""end":{"chosen":null,"alone":true},"ruleClock":null}"#
            )
        );
        let question = json!({
            "op": "view",
            "form": {
                "editor": {"isEdit": true},
                "opened": event,
                "calendar": calendar,
                "now": {"rrule": WEEKLY},
                "device": {"zone": BERLIN},
                "state": {"start": {"alone": true}, "end": {"alone": true}}
            }
        });
        let edge = |tzid: &str| {
            format!(
                concat!(
                    r#"{{"placement":"picker","clock":{{"kind":"zone","tzid":"{0}"}},"#,
                    r#""zone":"{0}","unusable":null,"notStorable":null,"keepsZone":false,"#,
                    r#""wait":null}}"#
                ),
                tzid
            )
        };
        assert_eq!(
            event_zone_form_json(&question.to_string()).unwrap(),
            format!(
                r#"{{"kind":"series","start":{},"end":{},"calendarRefuses":null,"endZoneRefused":false}}"#,
                edge(BERLIN),
                edge(NEW_YORK)
            )
        );
        let question = json!({
            "op": "save",
            "form": {
                "editor": {"isEdit": true},
                "opened": event,
                "calendar": {"time_zones": [BERLIN]},
                "now": {"rrule": WEEKLY, "calendarMoved": true},
                "device": {"zone": BERLIN},
                "state": {"start": {"alone": true}, "end": {"alone": true}}
            },
            "changed": {"times": true}
        });
        assert_eq!(
            event_zone_form_json(&question.to_string()).unwrap(),
            concat!(
                r#"{"tzid":"Europe/Berlin","end_tzid":"America/New_York","#,
                r#""refusal":{"reason":"not_storable","edge":"end","zone":"America/New_York"}}"#
            )
        );
        let question = json!({"op": "save", "form": {"device": {"zone": BERLIN}}});
        assert_eq!(
            event_zone_form_json(&question.to_string()).unwrap(),
            r#"{"tzid":"Europe/Berlin","end_tzid":"Europe/Berlin"}"#
        );
    }

    #[test]
    fn the_door_answers_null_for_an_unreadable_instant() {
        for instants in [
            json!({"startAt": "tomorrow"}),
            json!({"endAt": "2026-12-07 09:00"}),
            json!({"baselineStart": ""}),
        ] {
            let question = json!({"op": "view", "form": {"instants": instants}});
            assert_eq!(
                event_zone_form_json(&question.to_string()).unwrap(),
                "null",
                "{instants}"
            );
            let question = json!({"op": "save", "form": {"instants": instants}});
            assert_eq!(event_zone_form_json(&question.to_string()).unwrap(), "null");
        }
    }

    #[test]
    fn not_json_is_an_error() {
        assert!(event_zone_form_json("not json").is_err());
        assert!(event_zone_form_json(r#"{"op":"choose"}"#).is_err());
        assert!(event_zone_form_json(r#"{"form":{}}"#).is_err());
    }
}
