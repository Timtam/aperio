//! The zone part of an event editor's form (DESIGN-event-time-zone.md,
//! "Stufe 2 in sieben Schritten", step 2d). Decision H7 puts every new rule
//! of stage 2 in the core, with a door for each platform, and `shared` only
//! asks and words the answers: which kind of form the editor holds (a single
//! event or a series, from what is edited), where each edge's choice shows,
//! which clock each edge's fields stand on (E10, T2, H5), which zone is in
//! effect at each edge with the defaults (E1, H2, 117a, 22a, 26a), the
//! verdicts per edge (E4, T4, H3, 98a, 139a), who waits before a zone choice
//! (138a), the zones a save writes (E6, E7, 3a, 46a, 47a), and what a pick
//! and a switch do: the other edge following (E9, 120a), how the fields
//! move, and when the series' clock change is asked (138a, 141a, H2): at a
//! pick, or at the save after a switch (H8, H9, H10).
//!
//! The question carries the form as the editor holds it
//! ([`EventZoneForm`]): what is edited, the row it opened (read whole, as a
//! `CalendarEvent` or a file's appointment), the target calendar (read whole,
//! with [`crate::Calendar`]'s own defaults), the rule and all-day as they
//! stand, the device's zone and the names this device's `Intl` refuses, the
//! instants the fields name, and the E9 state the answers keep.
//!
//! The core reads no device clock and no `Intl` here, and it never moves a
//! field: the shell applies the clocks the answers name
//! (`shared/clockFields.ts`), and a save judges the instants the fields name
//! once they landed.
//!
//! Stage 2d-2 answers opening, the view, saving, the device's default and
//! the spelling of a chosen zone; 2d-3 choosing and switching; 2d-4 opens
//! the door to both surfaces (`eventZoneForm` through WebAssembly and
//! UniFFI), pinned by `tests/fixtures/eventZoneForm.json`; 2e-1 lets every
//! switch go through and has the save settle the series' clock change; 2g-1
//! has a scope switch drop the whole series' answer (H11) and name the
//! picks it leaves behind (H12), and the view say why a zone is only read
//! (H13). Stage 3 (3.3) judges a row going into a calendar outside an
//! editor by the same rule ([`zones_into_calendar`]), and 3.6 the zones a
//! copy takes when a change is carried to it
//! ([`crate::zones_onto_copy`]), 3.8a also one occurrence of a series copy.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::group_carry::{CarriedZone, CarryField};
use crate::group_copy_zones::{CopyOccurrence, CopyZones};
use crate::rrule_parts::end_is_a_day;
use crate::{canonical_zone, named_clock, one_clock, read_zone, series_clock_zone, CalendarZones};

/// Which part of a series an editor opened from one of its occurrences
/// edits: asked before the editor opened, or the scope in the form as it
/// stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum EditScope {
    /// The whole series.
    Series,
    /// "Dieses und alle folgenden": the tail, a series of its own from the
    /// opened occurrence on (K8).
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
/// for the whole series and for "Dieses und alle folgenden" (the tail starts
/// from the series' zones and all-day, K8); the occurrence's own row for "Nur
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
    /// the form has times: a picker takes the default (46a), a line to read
    /// shows none (H1, H4, H6).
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
    /// The zone the series' rule and exceptions stand on where the core
    /// moved them with the start (an answered [`ZoneAsk`]); `None`: a series
    /// as stored (a file's too, and the tail of "Dieses und alle folgenden",
    /// K8) on its stored start's zone, or where it opened all-day on
    /// [`Self::took_default`] (46a); a rule typed in this form on the start's
    /// zone in effect.
    #[serde(default)]
    pub rule_clock: Option<PickedZone>,
    /// The device's default the start of a series that opened all-day (a
    /// file's too) took when the form last got times, under any scope
    /// (46a): all-day off, also on a changed occurrence's own row, which
    /// carries no rule, or a timed form swapped onto the series' row. Its
    /// rule stands there until an answer moves it, and another calendar's
    /// default later moves only the start. `None` while all-day, and for
    /// every other form.
    #[serde(default)]
    pub took_default: Option<PickedZone>,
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

impl ZoneEdge {
    fn other(self) -> Self {
        match self {
            Self::Start => Self::End,
            Self::End => Self::Start,
        }
    }
}

impl EventZoneState {
    fn edge(&self, edge: ZoneEdge) -> &EdgeState {
        match edge {
            ZoneEdge::Start => &self.start,
            ZoneEdge::End => &self.end,
        }
    }

    fn edge_mut(&mut self, edge: ZoneEdge) -> &mut EdgeState {
        match edge {
            ZoneEdge::Start => &mut self.start,
            ZoneEdge::End => &mut self.end,
        }
    }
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

/// Why the zones show as lines to read, for the words of the line and of a
/// refusal under it (H1, H4, H13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ReadOnlyReason {
    /// The editor only shows the event (H1), or the reader holds the row as
    /// an occurrence of a series it does not read (H4).
    Fixed,
    /// "Nur dieser Termin" in a calendar that keeps no zone of an
    /// occurrence's own (H6, H13): it changes for the whole series or its
    /// tail (K8).
    Occurrence,
}

/// Where an edge's zone shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum EdgePlacement {
    /// A button and the list (E2, E7).
    Picker,
    /// A line to read (H1, H4, H6).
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

/// Why choosing a zone for a stored series, or a save's clock change after
/// a switch, waits (138a): the start changed in this session (or the series
/// opened all-day), or a field names no instant.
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
    /// eigene Zeitzone" is marked and cannot be chosen; so too where the
    /// other edge follows a pick here and would lose its stored zone, even
    /// at an edge stored without one. A zone is any stored name but one of
    /// UTC's, also one tzdata does not know, as the readers keep it. False
    /// for a new event, an edge stored without a zone whose other edge
    /// does not follow it or keeps nothing, an event going into another
    /// calendar, and where no zone is in effect at the edge: the row is
    /// then the current one.
    pub keeps_zone: bool,
    /// Why a zone choice at this edge waits (138a).
    pub wait: Option<ZoneWait>,
    /// The list marks the zones this device's `Intl` refuses, and they
    /// cannot be chosen: a pick here puts the series' start on one, and the
    /// series would stand on UTC (26a). A series' start, and its end while
    /// the start follows it (E9); never a single's edge, which the core
    /// reads on its zone (H5), nor an end on a clock of its own.
    pub marks_unusable: bool,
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
    /// The zone the series' rule and exceptions stand on as the form holds
    /// them, `None` for UTC: an answer's; a series as stored (a file's too)
    /// on its stored start's zone, or on the default it took where it
    /// opened all-day (46a); otherwise the start's zone in effect, which a
    /// rule typed in this form takes. A switch can leave the start on
    /// another zone than the rule's until the save settles it (H8): the
    /// repeat field reads and moves the rule on this one meanwhile.
    pub rule_zone: Option<String>,
    /// Why the zones are lines to read; set exactly where the edges'
    /// placement is [`EdgePlacement::ReadOnly`].
    pub read_only: Option<ReadOnlyReason>,
}

/// What changed in this session, for the refusal of a series whose zone
/// (its start's) this device cannot use, as the editors read it: `times` is
/// an all-day switch, or fields that name no instant or other instants than
/// the form opened with; `rule` a rule other than the opened one. What an
/// answer of the core moved is no change: the shell measures both against
/// what the form opened with, moved along by each answer (`zoneChangesOf`).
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
    /// The series' clock change the save settles first (H8); absent where
    /// there is none.
    #[serde(
        rename = "clockChange",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub clock_change: Option<ZoneClockChange>,
}

/// A series whose start a switch put on another clock than the one its rule
/// stands on (H8): the save asks the series' clock change first, as a pick
/// at the start would have (138a, 141a), or says why it waits. The shell
/// asks [`ZoneAsk`] with the weekday question: an answer applies and the
/// form takes `answered`; "Zeitzone nicht ändern" puts the start back on the
/// rule's clock ([`keep_rule_zone`]), and the save goes on (H9); closing the
/// question saves nothing. Where it waits for the start to be saved
/// ([`ZoneWait::Start`]), the shell asks whether to save without the new
/// zone, the series staying on `ask.from_tzid`: yes puts the start back and
/// saves, no saves nothing (H10). Where it waits for valid times
/// ([`ZoneWait::Times`]), the save is refused as for any invalid times.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ZoneClockChange {
    pub ask: ZoneAsk,
    /// Why the core cannot be asked yet (138a).
    pub wait: Option<ZoneWait>,
    /// The zone state once the change is answered: the rule on the start's
    /// zone.
    pub answered: EventZoneState,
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

/// What a pick in the zone list does, in the shape of the list's own answer
/// (`ZonePick`, `shared/zonePicker.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum EdgePick {
    /// The row of the zone in effect: nothing changes, not even its
    /// spelling (120a).
    Unchanged,
    /// A zone as the list names it (the device's own row: the name the
    /// device reports); `None` for "Keine eigene Zeitzone" and UTC.
    Zone { zone: Option<String> },
}

/// How an edge's fields move onto a new clock (`shared/clockFields.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum KeepMode {
    /// The instant stays, shown on the new clock (`keepingInstants`).
    Instants,
    /// The typed date and time stay and now mean the new clock
    /// (`keepingWallTimes`).
    WallTimes,
}

/// One edge moving onto a new clock.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EdgeMove {
    pub clock: EdgeClock,
    pub keep: KeepMode,
}

/// The edges whose clock changes; an edge that keeps its clock is absent.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EdgeMoves {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub start: Option<EdgeMove>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub end: Option<EdgeMove>,
}

/// What the shell asks the series' clock change
/// (`cal_core::series_clock_change`) before a pick goes through, or before a
/// save after a switch ([`ZoneClockChange`]): the rule, the start and the
/// exceptions as the form holds them, from the zone the rule stands on to
/// the start's new zone.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ZoneAsk {
    pub from_tzid: Option<String>,
    pub to_tzid: Option<String>,
    /// The rule's end is the day typed in this form, no stored series' end
    /// (141a, D3): the shell asks without it and writes it back. Only where
    /// the rule repeats at most once a day (`endIsADay`): a rule by the
    /// hour keeps a moment as its end, which the core moves.
    pub typed_end: bool,
}

/// What a pick does (E9).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ZoneChosen {
    pub state: EventZoneState,
    pub moves: EdgeMoves,
    /// The other edge, where it followed the pick to another zone, for the
    /// words ("Zeitzone Ende ebenfalls …").
    pub follower: Option<ZoneEdge>,
    /// Asked before the pick goes through; where the shell's question is
    /// cancelled, nothing of the answer applies.
    pub ask: Option<ZoneAsk>,
    /// The pick changes nothing (120a).
    pub unchanged: bool,
}

/// Which of H2's two sentences a switch of the rule says, where the clock of
/// the fields really changes with it. Never for another switch, such as the
/// scope in the form, whose kind may change while the rule stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum RepeatClock {
    /// A series on UTC became a single: the fields now stand on this
    /// device's clock.
    Device,
    /// A single without a zone became a series on UTC.
    Utc,
}

/// The form after a switch: what is edited (the scope in the form), the row
/// the save writes over ([`EventZoneOpened`] says which, so a switch of the
/// scope swaps it), the target calendar, the rule and all-day. The device,
/// the instants and the zone state stay the form's.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EventZoneSituation {
    #[serde(default)]
    pub editor: EventZoneEditor,
    #[serde(default)]
    pub opened: Option<EventZoneOpened>,
    #[serde(default)]
    pub calendar: Option<EventZoneCalendar>,
    #[serde(default)]
    pub now: EventZoneNow,
}

/// What a switch does to the zone part. It always goes through (H8): a
/// series' clock change it causes is settled by the save
/// ([`SavedZones::clock_change`]).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ZoneSwitched {
    pub state: EventZoneState,
    pub moves: EdgeMoves,
    pub repeat_clock: Option<RepeatClock>,
    /// The scope left the whole series or its tail ("Diesen und alle
    /// folgenden", K8), whose rule the answers there had moved onto the
    /// start's new zone (H11): the state forgets them all, so
    /// the rule stands on its stored zone again. The shell takes back all it
    /// holds of them, as it stood before the first: the rule, the
    /// exceptions, the times, the start a change of the start is measured
    /// from (the baseline), the minutes they moved the series by, the
    /// reference the changes are measured against, and the start the rule
    /// was set at. The times go onto the clocks the fields stood on just
    /// before the switch, keeping their instants, or, where the form is
    /// all-day by then, keep the dates they showed; then they take `moves`.
    /// Fields that already took `moves` keep the answers' times, so the
    /// shell does not use them. The zone chosen stays in the state; in a
    /// scope that shows it a picker it applies again, and the save asks
    /// again.
    pub drops_answer: bool,
    /// The edges whose zone chosen in this form applied before a switch of
    /// the scope and does not in the new one, where another clock is in
    /// effect there (H12): the state keeps the pick, and it applies again
    /// back in the old scope. Empty for every other switch.
    pub unapplied: Vec<ZoneEdge>,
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
    /// A pick at one edge: answers [`ZoneChosen`].
    Choose {
        form: EventZoneForm,
        edge: ZoneEdge,
        pick: EdgePick,
    },
    /// The rule, all-day, the calendar or the scope switched: answers
    /// [`ZoneSwitched`].
    Switch {
        form: EventZoneForm,
        to: Box<EventZoneSituation>,
    },
    /// The start back on the clock its rule stands on, where a save's
    /// clock change is not wanted (H9, H10): answers [`ZoneChosen`].
    KeepRuleZone { form: EventZoneForm },
    /// A row going into a calendar outside an editor (stage 3): a copy, a
    /// move or a duplicate, a file's appointment in the import list.
    /// Answers [`SavedZones`], as the editor's save of a move would
    /// ([`zones_into_calendar`]).
    IntoCalendar {
        row: EventZoneOpened,
        #[serde(default)]
        calendar: Option<EventZoneCalendar>,
    },
    /// The zones a copy takes when a change is carried to it (stage 3,
    /// 3.6 and 3.8: E12, E7, K4, K5, K9, K12): answers [`CopyZones`]
    /// ([`crate::zones_onto_copy`]). `after` is the changed event's zones
    /// (`CarryableFields::zone`, absent where it is all-day now), `changed`
    /// the plan's fields, `repeats` whether the changed event is a series,
    /// `occurrence` how a series copy's paired occurrence is written where
    /// one occurrence changed (absent for a whole copy), `device` the device
    /// for a single that takes a new event's zone (K12).
    OntoCopy {
        #[serde(default)]
        after: Option<CarriedZone>,
        changed: Vec<CarryField>,
        #[serde(default)]
        repeats: bool,
        copy: EventZoneOpened,
        #[serde(default)]
        calendar: Option<EventZoneCalendar>,
        #[serde(default)]
        occurrence: Option<CopyOccurrence>,
        #[serde(default)]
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
    Choose(ZoneChosen),
    Switch(ZoneSwitched),
    OntoCopy(CopyZones),
}

/// Answers one question; `None` where an instant is not RFC 3339, and for a
/// pick the form does not take ([`choose_event_zone`]).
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
        EventZoneQuestion::Choose { form, edge, pick } => {
            choose_event_zone(form, *edge, pick).map(EventZoneAnswer::Choose)
        }
        EventZoneQuestion::Switch { form, to } => {
            switch_event_zones(form, to).map(EventZoneAnswer::Switch)
        }
        EventZoneQuestion::KeepRuleZone { form } => {
            keep_rule_zone(form).map(EventZoneAnswer::Choose)
        }
        EventZoneQuestion::IntoCalendar { row, calendar } => {
            zones_into_calendar(row, calendar.as_ref()).map(EventZoneAnswer::Save)
        }
        EventZoneQuestion::OntoCopy {
            after,
            changed,
            repeats,
            copy,
            calendar,
            occurrence,
            device,
        } => Some(EventZoneAnswer::OntoCopy(crate::zones_onto_copy(
            after.as_ref(),
            changed,
            *repeats,
            copy,
            calendar.as_ref(),
            occurrence.as_ref(),
            device,
        ))),
    }
}

/// The door both platforms call: a question as JSON in, the answer as JSON
/// out, JSON `null` where [`event_zone_form`] answers none.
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
        ..EventZoneState::default()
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
        rule_zone: facts.rule_clock(),
        read_only: facts.read_only,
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
///   edge, 46a), else the one it opened with, literally (3a: never
///   renamed, never made canonical). A line to read writes the row's zones
///   as read (T9, H1, H4, H6), none where the row opened all-day and now
///   has times.
///   A repeating form no longer writes the start's zone at both edges (E6,
///   E7); the rule decides only H2's default at a zoneless edge of a stored
///   single.
/// - The refusals, in order: the series' zone this device cannot use, the
///   start's zone the calendar cannot keep, then the end's, two clocks
///   where the calendar keeps no end, a zone taken away where the calendar
///   cannot (H3). A line to read is judged where the event moves to another
///   calendar or comes from a file (E4, T4).
/// - The series' clock change a switch left (H8): a series whose start
///   stands on another clock than the one its rule stands on (a pick while
///   the rule was off, or at "Nur dieser Termin" before the whole series,
///   another calendar's default on a series that opened all-day). A stored
///   series waits (138a): where it opened all-day, where the start moved
///   from the one the core is asked against, or where a field names no
///   instant. Otherwise it is asked where the start names an instant it got
///   on its clock: the shell moved the fields, carrying both edges' values
///   as typed where one of two moving edges named none. An all-day form, a
///   single, a line to read, and a calendar that stores no zones settle
///   nothing. The tail of "Dieses und alle folgenden" is asked as the stored
///   series it becomes from its start (K8).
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
        clock_change: facts.clock_change(),
    })
}

/// The zones a row takes into a calendar outside an editor, and why it is
/// refused (DESIGN-event-time-zone.md, 3.3: E4, K2, K3, K7): the row a copy,
/// a move or a duplicate would write (a series' head; one occurrence as the
/// single it becomes there), or a file's appointment in the import list. The
/// rule is the editor's for an event moved to another calendar
/// ([`event_zones_to_save`] with `calendar_moved`, nothing changed), so both
/// ways judge alike:
///
/// - Each edge writes the zone the row carries, literally (3a). A calendar
///   that stores no zones takes a row with times without them, and refuses
///   nothing (K7). An all-day row keeps the zones it carries and is never
///   refused (46a, 47a).
/// - Refused, in order: the start's zone the calendar cannot keep, then the
///   end's (E4; compared canonically, and no zone, UTC and a name tzdata
///   does not know always fit), then two clocks where the calendar keeps no
///   end of its own (T4). The edges count as the row gives them: an end
///   without a zone beside a start with one is two clocks. A provider's
///   reader has already given a missing end the start's zone
///   ([`crate::read_edge_zones`]); a caller that builds a row passes both.
/// - A row the reader marks (`zones_read_only`, H4) is a single there with
///   the zones it carries (2c), none where it carries none. Nothing takes a
///   zone away (H3 asks only in the event's own calendar), and nothing gets
///   the device's zone (E1 is for a new event): the question carries no
///   device, and no edge of a stored row that keeps its kind takes a default.
///
/// `None` never: the row names no instant, so the editor's save answers it,
/// and its rule stands on the start's zone it carries, so it settles no
/// clock change.
pub fn zones_into_calendar(
    row: &EventZoneOpened,
    calendar: Option<&EventZoneCalendar>,
) -> Option<SavedZones> {
    let form = EventZoneForm {
        editor: EventZoneEditor {
            is_edit: true,
            ..EventZoneEditor::default()
        },
        opened: Some(row.clone()),
        calendar: calendar.cloned(),
        now: EventZoneNow {
            rrule: row.recurrence.as_ref().map(|rule| rule.rrule.clone()),
            all_day: row.all_day,
            calendar_moved: true,
        },
        ..EventZoneForm::default()
    };
    event_zones_to_save(&form, ZoneChanges::default())
}

/// A pick at one edge (E9).
///
/// - The row of the zone in effect, or the zone in effect as it is spelled:
///   nothing changes, nothing unlinks, nothing is asked (120a).
/// - Any other zone, spelled as this device writes it (117a): the edge has
///   it, chosen by itself. The other edge follows unless it was chosen by
///   itself; already on that clock in a spelling this device can use, it
///   stays as it is (98a). A second pick at the other edge so separates
///   them.
/// - Every edge whose clock changes moves: a new event keeps its typed times
///   on the new clock, anything stored its instants (E9, 2a).
/// - The series' clock change is asked where the form edits something
///   stored and repeats, the start's zone becomes another clock than the
///   one its rule stands on ([`EventZoneState::rule_clock`]: a series as
///   stored, a file's too, on its stored start's zone, or on the device's
///   default where it opened all-day, 46a; or where the last answer put
///   it), and the start names an instant it got on its clock, the end too
///   where it moves along. Never for a new event, a single, "Nur dieser
///   Termin" or a change at a separated end.
///
/// `None` where an instant is not RFC 3339, where no picker shows at the
/// edge, where the pick waits (138a), and where "Keine eigene Zeitzone"
/// would take away a stored zone the calendar keeps, here or at the edge
/// that follows (H3): the view says why.
pub fn choose_event_zone(
    form: &EventZoneForm,
    edge: ZoneEdge,
    pick: &EdgePick,
) -> Option<ZoneChosen> {
    let before = Facts::of(form)?;
    if before.placement != EdgePlacement::Picker || before.wait(edge).is_some() {
        return None;
    }
    let unchanged = ZoneChosen {
        state: form.state.clone(),
        moves: EdgeMoves::default(),
        follower: None,
        ask: None,
        unchanged: true,
    };
    let EdgePick::Zone { zone } = pick else {
        return Some(unchanged);
    };
    let picked = zone.as_deref().map(|zone| spelled_zone(zone, &form.device));
    let current = before.zone_in_effect(edge);
    // The row of the zone in effect, also in another spelling this device
    // can use, changes nothing and unlinks nothing (120a).
    if picked == current || kept_on(current.as_deref(), picked.as_deref(), &form.device) {
        return Some(unchanged);
    }
    if read_zone(picked.as_deref()).is_none() && before.keeps_zone(edge) {
        return None;
    }
    let mut state = form.state.clone();
    *state.edge_mut(edge) = EdgeState {
        chosen: Some(PickedZone {
            tzid: picked.clone(),
        }),
        alone: true,
    };
    let other = edge.other();
    let mut follower = None;
    if !form.state.edge(other).alone {
        let theirs = before.zone_in_effect(other);
        if !kept_on(theirs.as_deref(), picked.as_deref(), &form.device) {
            if picked != theirs {
                follower = Some(other);
            }
            state.edge_mut(other).chosen = Some(PickedZone {
                tzid: picked.clone(),
            });
        }
    }
    let next = EventZoneForm {
        state: state.clone(),
        ..form.clone()
    };
    let after = Facts::of(&next)?;
    let keep = if before.edited == Edited::New {
        KeepMode::WallTimes
    } else {
        KeepMode::Instants
    };
    let moves = edge_moves(&before, &after, |_| keep);
    let from = before.rule_clock();
    let to = after.zone_in_effect(ZoneEdge::Start);
    let start_moves = !one_clock(
        before.zone_in_effect(ZoneEdge::Start).as_deref(),
        to.as_deref(),
    );
    let ask = (before.edited != Edited::New
        && after.kind == ZoneFormKind::Series
        && start_moves
        && !one_clock(from.as_deref(), to.as_deref())
        && after.instants_hold(moves.end.is_some()))
    .then(|| ZoneAsk {
        from_tzid: from,
        to_tzid: to.clone(),
        typed_end: before.typed_end(),
    });
    if ask.is_some() {
        state.rule_clock = Some(PickedZone { tzid: to });
    }
    Some(ZoneChosen {
        state,
        moves,
        follower,
        ask,
        unchanged: false,
    })
}

/// "Zeitzone nicht ändern" at a save's clock change, or saving without the
/// new zone where it waits (H9, H10): the start goes back onto the clock its
/// rule stands on, and the end with it where it follows the start (E9), both
/// keeping their instants; nothing is asked and nothing waits, and the rule
/// stays where it stands. An edge whose zone, untouched, is the rule's goes
/// back to untouched, so a stored zone in its own calendar is written as
/// read again (3a, 98a).
///
/// Unchanged where the save settles no clock change, which it does only
/// where the start shows a picker; `None` where an instant is not RFC 3339.
pub fn keep_rule_zone(form: &EventZoneForm) -> Option<ZoneChosen> {
    let before = Facts::of(form)?;
    let Some(change) = before.clock_change() else {
        return Some(ZoneChosen {
            state: form.state.clone(),
            moves: EdgeMoves::default(),
            follower: None,
            ask: None,
            unchanged: true,
        });
    };
    let rule = change.ask.from_tzid;
    // The edge as the rule's zone puts it: untouched where that is the
    // rule's clock untouched, by any of its names this device uses, or by
    // the very name the rule has.
    let back = |state: &EventZoneState, edge: ZoneEdge| {
        let mut untouched = EventZoneForm {
            state: state.clone(),
            ..form.clone()
        };
        untouched.state.edge_mut(edge).chosen = None;
        let untouched = Facts::of(&untouched)?.zone_in_effect(edge);
        let on_rule =
            untouched == rule || kept_on(untouched.as_deref(), rule.as_deref(), &form.device);
        Some((!on_rule).then(|| PickedZone { tzid: rule.clone() }))
    };
    let mut state = form.state.clone();
    state.start.chosen = back(&state, ZoneEdge::Start)?;
    let mut follower = None;
    if !form.state.end.alone {
        let theirs = before.zone_in_effect(ZoneEdge::End);
        if !kept_on(theirs.as_deref(), rule.as_deref(), &form.device) {
            if theirs != rule {
                follower = Some(ZoneEdge::End);
            }
            state.end.chosen = back(&state, ZoneEdge::End)?;
        }
    }
    let next = EventZoneForm {
        state: state.clone(),
        ..form.clone()
    };
    let after = Facts::of(&next)?;
    let moves = edge_moves(&before, &after, |_| KeepMode::Instants);
    Some(ZoneChosen {
        state,
        moves,
        follower,
        ask: None,
        unchanged: false,
    })
}

/// What a switch does: the rule on or off, all-day on or off, another
/// calendar, another scope in the form, or a title suggestion changing
/// several at once (`to` is the form after it).
///
/// - Every edge whose clock changes moves, by the first of: all-day changed
///   keeps the typed dates and times; the rule changed keeps the instants
///   (H2); onto the device's clock the instants stay; an untouched edge of a
///   new event keeps its typed times on the clock its calendar gives it
///   (22a); everything else keeps its instants.
/// - The zone state stays, so the zones come back with their link after an
///   all-day round trip (E9).
/// - Where the switch swaps the row (the scope in the form), an edge no
///   pick touched links as that row opens (E9).
/// - Leaving the whole series or its tail (K8) drops the answer that moved
///   its rule onto the start's new zone (H11, `drops_answer`): the rule
///   stands where it is stored again. The pick stays: a zone chosen there
///   that the new scope shows only to read is named (H12, `unapplied`), and
///   in a scope with pickers it applies again, so the save asks again.
/// - It always goes through (H8): a series whose start's zone the switch
///   puts on another clock than the one its rule stands on is settled by
///   the save ([`SavedZones::clock_change`]). A series that opened all-day
///   stands on the device's default (46a), the one its start took when the
///   form last got times, under any scope (all-day off, also on a changed
///   occurrence's own row, or a timed form swapped onto the series' row):
///   another calendar's default then moves the start, not the rule.
/// - `repeat_clock` names H2's sentence where the rule itself switched and
///   the start's clock really changed between this device's and UTC; never
///   for a device on UTC.
///
/// `None` where an instant is not RFC 3339.
pub fn switch_event_zones(form: &EventZoneForm, to: &EventZoneSituation) -> Option<ZoneSwitched> {
    let before = Facts::of(form)?;
    let mut state = form.state.clone();
    if to.opened != form.opened {
        let opened = open_event_zones(to.opened.as_ref());
        for edge in [ZoneEdge::Start, ZoneEdge::End] {
            if state.edge(edge).chosen.is_none() {
                state.edge_mut(edge).alone = opened.edge(edge).alone;
            }
        }
    }
    let next = EventZoneForm {
        editor: to.editor,
        opened: to.opened.clone(),
        calendar: to.calendar.clone(),
        now: to.now.clone(),
        instants: form.instants.clone(),
        device: form.device.clone(),
        state: state.clone(),
    };
    let after = Facts::of(&next)?;
    let moves = edge_moves(&before, &after, |edge| switch_keep(&before, &after, edge));
    // The answer moved the rule of the whole series or of its tail, each
    // asked at its own start (H11, both ways since K8): no other scope holds
    // it. The clock of the fields does not hang on it.
    let drops_answer = matches!(before.edited, Edited::WholeSeries | Edited::Following)
        && after.edited != before.edited
        && state.rule_clock.is_some();
    if drops_answer {
        state.rule_clock = None;
    }
    // A pick the new scope shows only to read, where another clock is in
    // effect there (H12).
    let unapplied = if before.edited == after.edited {
        Vec::new()
    } else {
        [ZoneEdge::Start, ZoneEdge::End]
            .into_iter()
            .filter(|&edge| {
                before.chosen(edge).is_some_and(|chosen| {
                    after.chosen(edge).is_none()
                        && !one_clock(
                            chosen.tzid.as_deref(),
                            after.zone_in_effect(edge).as_deref(),
                        )
                })
            })
            .collect()
    };
    // A series that opened all-day stands on the default its start took
    // when the form last got times, under any scope (46a): all-day off,
    // also on a changed occurrence's own row, which carries no rule, or a
    // timed form swapped onto the series' row. All-day forgets it.
    // Another calendar's default later moves the start, not the rule.
    let all_day_series =
        after.opened_all_day() && (after.opened_repeated || after.form.editor.is_occurrence);
    if !after.timed {
        state.took_default = None;
    } else if all_day_series && state.took_default.is_none() {
        state.took_default = Some(PickedZone {
            tzid: after.default().zone,
        });
    }
    // A device whose zone tzdata does not know still has a clock of its own;
    // only a device on UTC has nothing to say.
    let device_on_utc = read_zone(form.device.zone.as_deref()).is_none();
    let rule_switched = repeats(form.now.rrule.as_deref()) != repeats(to.now.rrule.as_deref());
    let repeat_clock = if rule_switched && before.kind != after.kind && !device_on_utc {
        match (
            before.clock_at(ZoneEdge::Start),
            after.clock_at(ZoneEdge::Start),
        ) {
            (EdgeClock::Device, EdgeClock::Zone { tzid })
                if named_clock(tzid.as_deref()).is_none() =>
            {
                Some(RepeatClock::Utc)
            }
            (EdgeClock::Zone { tzid }, EdgeClock::Device)
                if named_clock(tzid.as_deref()).is_none() =>
            {
                Some(RepeatClock::Device)
            }
            _ => None,
        }
    } else {
        None
    };
    Some(ZoneSwitched {
        state,
        moves,
        repeat_clock,
        drops_answer,
        unapplied,
    })
}

/// How a switch moves an edge whose clock changes: between all-day and a
/// time of day the typed times stay; repeat switched on or off, and a move
/// onto the device's clock, keep the instant; a new event's edge on its
/// untouched default keeps the typed times on the clock the new calendar
/// gives it (22a); anything else keeps the instant (question 8 of stage 12,
/// 139a).
fn switch_keep(before: &Facts, after: &Facts, edge: ZoneEdge) -> KeepMode {
    if before.timed != after.timed {
        KeepMode::WallTimes
    } else if before.kind != after.kind || after.clock_at(edge) == EdgeClock::Device {
        KeepMode::Instants
    } else if after.edited == Edited::New && after.chosen(edge).is_none() {
        KeepMode::WallTimes
    } else {
        KeepMode::Instants
    }
}

/// The edges whose clock differs between two readings of a form, each with
/// its new clock and how it moves there; another spelling of one clock is
/// no move.
fn edge_moves(before: &Facts, after: &Facts, keep: impl Fn(ZoneEdge) -> KeepMode) -> EdgeMoves {
    let moved = |edge| {
        let clock = after.clock_at(edge);
        let same = match (&before.clock_at(edge), &clock) {
            (EdgeClock::Device, EdgeClock::Device) => true,
            (EdgeClock::Zone { tzid: a }, EdgeClock::Zone { tzid: b }) => {
                one_clock(a.as_deref(), b.as_deref())
            }
            _ => false,
        };
        (!same).then(|| EdgeMove {
            clock,
            keep: keep(edge),
        })
    };
    EdgeMoves {
        start: moved(ZoneEdge::Start),
        end: moved(ZoneEdge::End),
    }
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

/// Whether an edge on `current` already stands on the clock of `picked`
/// in a spelling this device can use: it stays as it is (120a, 98a). A
/// name tzdata does not know is no spelling of UTC, though the core reads
/// it so: the UTC row and "Keine eigene Zeitzone" replace it.
fn kept_on(current: Option<&str>, picked: Option<&str>, device: &EventZoneDevice) -> bool {
    one_clock(current, picked)
        && current.is_none_or(|zone| usable(zone, device) && canonical_zone(zone).is_some())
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
    /// Why the placement is a line to read.
    read_only: Option<ReadOnlyReason>,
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
        let shows_none = form.now.all_day || calendar.time_zones == CalendarZones::NoZone;
        let read_only = if shows_none {
            None
        } else if fixed {
            Some(ReadOnlyReason::Fixed)
        } else {
            match edited {
                Edited::Occurrence if !calendar.occurrence_zone && !form.now.calendar_moved => {
                    Some(ReadOnlyReason::Occurrence)
                }
                _ => None,
            }
        };
        let placement = if shows_none {
            EdgePlacement::None
        } else if read_only.is_some() {
            EdgePlacement::ReadOnly
        } else {
            EdgePlacement::Picker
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
            read_only,
            timed: !form.now.all_day,
            moved: form.now.calendar_moved || editor.imported,
            opened_repeated,
            start_at,
            end_at,
            baseline,
        })
    }

    /// The zone chosen at an edge; only a picker's edge has one.
    fn chosen(&self, edge: ZoneEdge) -> Option<&PickedZone> {
        if self.placement != EdgePlacement::Picker {
            return None;
        }
        self.form.state.edge(edge).chosen.as_ref()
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
    ///   with a zone keeps it (E6).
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
            EdgePlacement::ReadOnly | EdgePlacement::None => false,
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
            keeps_zone: self.keeps_zone(edge),
            wait: self.wait(edge),
            marks_unusable: self.marks_unusable(edge),
            zone,
            unusable,
        }
    }

    /// Whether the list at an edge marks the zones this device's `Intl`
    /// refuses: a pick there puts the series' start on one (the start, or
    /// the end while the start follows it, E9), and the series would stand
    /// on UTC (26a). A single's edge is read on its zone through the core
    /// (H5), and so is an end on a clock of its own.
    fn marks_unusable(&self, edge: ZoneEdge) -> bool {
        self.placement == EdgePlacement::Picker
            && self.kind == ZoneFormKind::Series
            && (edge == ZoneEdge::Start || !self.form.state.start.alone)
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

    /// Whether "Keine eigene Zeitzone" at an edge, where a zone is in effect,
    /// would take a stored zone away (H3): at the edge itself, or at the
    /// other edge where that follows the pick (E9 links no zone with a name
    /// tzdata does not know, one clock).
    fn keeps_zone(&self, edge: ZoneEdge) -> bool {
        let zone_at = |edge| read_zone(self.zone_in_effect(edge).as_deref()).is_some();
        let other = edge.other();
        zone_at(edge)
            && (self.takes_zone_away(edge)
                || (!self.form.state.edge(other).alone
                    && self.takes_zone_away(other)
                    && zone_at(other)))
    }

    /// Whether "Keine eigene Zeitzone" at an edge would take a stored zone
    /// away where the calendar cannot (H3), measured against the stored
    /// edge: never for a new event, an edge stored without a zone (no name,
    /// or one of UTC's), or an event going into another calendar, which the
    /// save creates there. A name tzdata does not know is a zone here, as
    /// the readers keep it and a save would take it away
    /// ([`crate::event_diff::clears_zones`]).
    fn takes_zone_away(&self, edge: ZoneEdge) -> bool {
        self.placement == EdgePlacement::Picker
            && !self.calendar.clears_zone
            && !self.moved
            && read_zone(self.opened_zone(edge)).is_some()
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
        if !moves_start || !self.stored_series() {
            return None;
        }
        self.start_wait()
    }

    /// Whether the form edits a series as it is stored: the whole series,
    /// its tail (K8), or a stored event that opened repeating, not a file's.
    fn stored_series(&self) -> bool {
        match self.edited {
            Edited::Stored => self.opened_repeated && !self.form.editor.imported,
            Edited::WholeSeries | Edited::Following => true,
            _ => false,
        }
    }

    /// Why the core cannot be asked about a stored series' start now
    /// (138a): it opened all-day, a field names no instant, or the start
    /// moved from the one the core is asked against. Nothing where the
    /// shell gives no baseline.
    fn start_wait(&self) -> Option<ZoneWait> {
        let baseline = self.baseline?;
        if self.opened_all_day() {
            return Some(ZoneWait::Start);
        }
        let (Some(start), Some(_)) = (self.start_at, self.end_at) else {
            return Some(ZoneWait::Times);
        };
        (start != baseline).then_some(ZoneWait::Start)
    }

    /// The zone the series' rule stands on as the form holds it: where the
    /// last answer of the core moved it; else, for a series as it was stored
    /// (a file's too, and the tail of "Dieses und alle folgenden", K8), its
    /// stored start's, or where it opened all-day the device's default its
    /// start took when all-day last went off (its rule stood on days, 46a),
    /// the current one before that; else (a rule typed in this form) the
    /// start's in effect.
    fn rule_clock(&self) -> Option<String> {
        if let Some(clock) = &self.form.state.rule_clock {
            return clock.tzid.clone();
        }
        if !self.stored_rule() {
            self.zone_in_effect(ZoneEdge::Start)
        } else if self.opened_all_day() {
            match &self.form.state.took_default {
                Some(took) => took.tzid.clone(),
                None => self.default().zone,
            }
        } else {
            self.opened_zone(ZoneEdge::Start).map(str::to_string)
        }
    }

    /// Whether the series' rule is one as stored, a file's too: the whole
    /// series, its tail (K8), or a stored event that opened repeating.
    fn stored_rule(&self) -> bool {
        match self.edited {
            Edited::Stored => self.opened_repeated,
            Edited::WholeSeries | Edited::Following => true,
            Edited::New | Edited::Occurrence => false,
        }
    }

    /// Whether the rule's end is the day typed in this form (141a, D3): the
    /// rule is no stored series' own (a single that repeats here, a file's
    /// series) and repeats at most once a day (`endIsADay`). Only a picker
    /// asks it.
    fn typed_end(&self) -> bool {
        !self.stored_series() && self.form.now.rrule.as_deref().is_some_and(end_is_a_day)
    }

    /// The series' clock change a save settles first (H8): the start's
    /// zone in effect on another clock than the one the rule stands on, in
    /// a series with a picker. A stored series waits (138a); otherwise it is
    /// asked where the start names an instant it got on its clock. A line
    /// to read settles nothing.
    fn clock_change(&self) -> Option<ZoneClockChange> {
        if self.kind != ZoneFormKind::Series || self.placement != EdgePlacement::Picker {
            return None;
        }
        let from = self.rule_clock();
        let to = self.zone_in_effect(ZoneEdge::Start);
        if one_clock(from.as_deref(), to.as_deref()) {
            return None;
        }
        let wait = if self.stored_series() {
            self.start_wait()
        } else {
            None
        };
        if wait.is_none() && !self.instants_hold(false) {
            return None;
        }
        let mut answered = self.form.state.clone();
        answered.rule_clock = Some(PickedZone { tzid: to.clone() });
        Some(ZoneClockChange {
            ask: ZoneAsk {
                from_tzid: from,
                to_tzid: to,
                typed_end: self.typed_end(),
            },
            wait,
            answered,
        })
    }

    /// Whether the start names an instant it got on its clock, and the end
    /// too where it moves along (`keepingInstants` moves both as typed
    /// where one of two moving edges names none).
    fn instants_hold(&self, end_moves: bool) -> bool {
        let instants = &self.form.instants;
        self.start_at.is_some()
            && !instants.start_carried
            && (!end_moves || (self.end_at.is_some() && !instants.end_carried))
    }

    /// The clock an edge's fields stand on.
    fn clock_at(&self, edge: ZoneEdge) -> EdgeClock {
        self.clock(edge).0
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
                && read_zone(self.zone_in_effect(edge).as_deref()).is_none())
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
            clock_change: None,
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
            (EditScope::ThisAndFuture, EdgePlacement::Picker),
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
    fn the_view_says_why_a_zone_is_only_read() {
        let reason = |form: &EventZoneForm| {
            let v = view(form);
            assert_eq!(
                v.read_only.is_some(),
                v.start.placement == EdgePlacement::ReadOnly
            );
            v.read_only
        };
        let series = || series_row(Some(BERLIN), Some(BERLIN));
        // Pickers, and nothing at all, have no reason.
        assert_eq!(reason(&new_event()), None);
        let mut day = new_event();
        day.now.all_day = true;
        assert_eq!(reason(&day), None);
        // The tail has pickers (K8); one occurrence where the calendar keeps
        // no zone of its own for it is read (H6, H13).
        let tail = occurrence(series(), EditScope::ThisAndFuture, true);
        assert_eq!(reason(&tail), None);
        let one = occurrence(series(), EditScope::Occurrence, false);
        assert_eq!(reason(&one), Some(ReadOnlyReason::Occurrence));
        let mut moved = one.clone();
        moved.now.calendar_moved = true;
        assert_eq!(reason(&moved), None);
        // A form only shown (H1) and a marked row (H4) come first, also at
        // the tail.
        let mut shown = tail.clone();
        shown.editor.read_only = true;
        assert_eq!(reason(&shown), Some(ReadOnlyReason::Fixed));
        let marked = stored(EventZoneOpened {
            zones_read_only: true,
            ..row(Some(BERLIN), Some(BERLIN))
        });
        assert_eq!(reason(&marked), Some(ReadOnlyReason::Fixed));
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
    fn the_view_names_the_zone_the_rule_stands_on() {
        // A series as stored: its stored start's zone, whatever the end's.
        let series = stored(series_row(Some(NEW_YORK), Some(TOKYO)));
        assert_eq!(view(&series).rule_zone.as_deref(), Some(NEW_YORK));
        // A rule typed here: the start's zone in effect, a new event's
        // default (E1).
        let mut typed = new_event();
        typed.now.rrule = Some("FREQ=WEEKLY".to_string());
        assert_eq!(view(&typed).rule_zone.as_deref(), Some(BERLIN));
        // A series that opened all-day, now timed: the default it took.
        let mut took = stored(EventZoneOpened {
            all_day: true,
            ..series_row(Some(NEW_YORK), Some(NEW_YORK))
        });
        took.now.all_day = false;
        took.state.took_default = Some(PickedZone {
            tzid: Some(TOKYO.to_string()),
        });
        assert_eq!(view(&took).rule_zone.as_deref(), Some(TOKYO));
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
        // "Dieses und alle folgenden" picks as the series it becomes (K8),
        // from the default.
        let form = timed(occurrence(all_day_series, EditScope::ThisAndFuture, false));
        let v = view(&form);
        assert_eq!(v.start.placement, EdgePlacement::Picker);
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
    fn an_untouched_zone_is_judged_where_the_event_moves_or_comes_from_a_file() {
        // "Dieses und alle folgenden" into a calendar without its zone (E4),
        // nothing chosen.
        let mut form = occurrence(
            series_row(Some(KATHMANDU), Some(KATHMANDU)),
            EditScope::ThisAndFuture,
            true,
        );
        form.calendar = Some(only(&[BERLIN, NEW_YORK]));
        let v = view(&form);
        assert_eq!(v.start.placement, EdgePlacement::Picker);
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
                r#""end":{"chosen":null,"alone":true},"ruleClock":null,"tookDefault":null}"#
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
        let edge = |tzid: &str, marks: bool| {
            format!(
                concat!(
                    r#"{{"placement":"picker","clock":{{"kind":"zone","tzid":"{0}"}},"#,
                    r#""zone":"{0}","unusable":null,"notStorable":null,"keepsZone":false,"#,
                    r#""wait":null,"marksUnusable":{1}}}"#
                ),
                tzid, marks
            )
        };
        assert_eq!(
            event_zone_form_json(&question.to_string()).unwrap(),
            format!(
                concat!(
                    r#"{{"kind":"series","start":{},"end":{},"calendarRefuses":null,"#,
                    r#""endZoneRefused":false,"ruleZone":"Europe/Berlin","readOnly":null}}"#
                ),
                edge(BERLIN, true),
                edge(NEW_YORK, false)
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

    // --- choose (E9, 120a) ---

    const TOKYO: &str = "Asia/Tokyo";
    const PARIS: &str = "Europe/Paris";
    const LONDON: &str = "Europe/London";
    const KIEV: &str = "Europe/Kiev";

    fn pick(name: Option<&str>) -> EdgePick {
        EdgePick::Zone {
            zone: name.map(str::to_string),
        }
    }

    fn choose(form: &EventZoneForm, edge: ZoneEdge, name: Option<&str>) -> ZoneChosen {
        choose_event_zone(form, edge, &pick(name)).expect("the form takes the pick")
    }

    /// The form after a pick's answer.
    fn after(form: &EventZoneForm, chosen: &ZoneChosen) -> EventZoneForm {
        EventZoneForm {
            state: chosen.state.clone(),
            ..form.clone()
        }
    }

    /// A start and an end the fields got on their clocks, the start the
    /// core is asked against.
    fn held() -> EventZoneInstants {
        at(
            "2026-12-07T09:00:00Z",
            "2026-12-07T10:00:00Z",
            "2026-12-07T09:00:00Z",
        )
    }

    fn both(change: EdgeMove) -> EdgeMoves {
        EdgeMoves {
            start: Some(change.clone()),
            end: Some(change),
        }
    }

    fn ask(from: Option<&str>, to: Option<&str>, typed_end: bool) -> Option<ZoneAsk> {
        Some(ZoneAsk {
            from_tzid: from.map(str::to_string),
            to_tzid: to.map(str::to_string),
            typed_end,
        })
    }

    #[test]
    fn start_pick_drags_the_end_then_end_pick_separates_then_start_pick_changes_only_the_start() {
        let form = new_event();
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(
            c.state.start,
            EdgeState {
                chosen: picked(Some(TOKYO)),
                alone: true
            }
        );
        assert_eq!(
            c.state.end,
            EdgeState {
                chosen: picked(Some(TOKYO)),
                alone: false
            }
        );
        assert_eq!(c.follower, Some(ZoneEdge::End));
        assert!(!c.unchanged);
        let form = after(&form, &c);
        let c = choose(&form, ZoneEdge::End, Some(LONDON));
        assert_eq!(c.state.start.chosen, picked(Some(TOKYO)));
        assert_eq!(
            c.state.end,
            EdgeState {
                chosen: picked(Some(LONDON)),
                alone: true
            }
        );
        assert_eq!(c.follower, None);
        // Only the edge picked moves.
        assert_eq!(
            c.moves,
            EdgeMoves {
                start: None,
                end: Some(EdgeMove {
                    clock: EdgeClock::Zone { tzid: zone(LONDON) },
                    keep: KeepMode::WallTimes
                })
            }
        );
        let form = after(&form, &c);
        let c = choose(&form, ZoneEdge::Start, Some(NEW_YORK));
        assert_eq!(c.state.end.chosen, picked(Some(LONDON)));
        assert_eq!(c.follower, None);
        assert_eq!(
            c.moves,
            EdgeMoves {
                start: Some(EdgeMove {
                    clock: EdgeClock::Zone {
                        tzid: zone(NEW_YORK)
                    },
                    keep: KeepMode::WallTimes
                }),
                end: None
            }
        );
        let v = view(&after(&form, &c));
        assert_eq!((v.start.zone, v.end.zone), (zone(NEW_YORK), zone(LONDON)));
        // A pick at the end first drags the start alike.
        let c = choose(&new_event(), ZoneEdge::End, Some(TOKYO));
        assert_eq!(c.state.start.chosen, picked(Some(TOKYO)));
        assert!(!c.state.start.alone);
        assert_eq!(c.follower, Some(ZoneEdge::Start));
    }

    #[test]
    fn a_new_event_keeps_typed_times_on_every_moved_edge() {
        let c = choose(&new_event(), ZoneEdge::Start, Some(TOKYO));
        assert_eq!(
            c.moves,
            both(EdgeMove {
                clock: on(TOKYO),
                keep: KeepMode::WallTimes
            })
        );
        assert_eq!(c.ask, None);
    }

    #[test]
    fn a_stored_event_keeps_instants_on_every_moved_edge() {
        let form = stored(row(Some(BERLIN), Some(BERLIN)));
        let c = choose(&form, ZoneEdge::End, Some(TOKYO));
        assert_eq!(c.follower, Some(ZoneEdge::Start));
        assert_eq!(
            c.moves,
            both(EdgeMove {
                clock: on(TOKYO),
                keep: KeepMode::Instants
            })
        );
        // A zoneless single moves from the device's clock alike.
        let form = stored(row(None, None));
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(
            c.moves,
            both(EdgeMove {
                clock: on(TOKYO),
                keep: KeepMode::Instants
            })
        );
    }

    #[test]
    fn an_unchanged_pick_changes_nothing_and_does_not_unlink() {
        let form = stored(row(Some(BERLIN), Some(BERLIN)));
        for pick in [EdgePick::Unchanged, pick(Some(BERLIN))] {
            let c = choose_event_zone(&form, ZoneEdge::Start, &pick).expect("a picker");
            assert!(c.unchanged, "{pick:?}");
            assert_eq!(c.state, form.state);
            assert_eq!(c.moves, EdgeMoves::default());
            assert_eq!((c.follower, c.ask), (None, None));
        }
        // The name of the zone in effect as spelled for this device is that
        // zone (117a).
        let form = stored(row(Some(KYIV), Some(KYIV)));
        let c = choose(&form, ZoneEdge::End, Some(KIEV));
        assert!(c.unchanged);
        assert_eq!(c.state, form.state);
        // "Keine eigene Zeitzone" where there is none.
        let form = stored(row(None, None));
        assert!(choose(&form, ZoneEdge::Start, None).unchanged);
    }

    #[test]
    fn a_follower_already_on_that_clock_keeps_its_spelling() {
        // The zone in effect in another spelling this device can use changes
        // nothing and unlinks nothing (120a) ...
        let form = stored(row(Some(KIEV), Some(KIEV)));
        let c = choose(&form, ZoneEdge::Start, Some(KYIV));
        assert!(c.unchanged);
        assert_eq!(c.state, form.state);
        assert_eq!(save(&after(&form, &c)), saved(Some(KIEV), Some(KIEV)));
        // ... and a follower already on the picked clock stays as it is:
        // untouched, so still written as read and not refused in its own
        // calendar (98a).
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.state.end = EdgeState {
            chosen: picked(Some(KIEV)),
            alone: false,
        };
        let c = choose(&form, ZoneEdge::Start, Some(KYIV));
        assert_eq!(
            c.state.start,
            EdgeState {
                chosen: picked(Some(KYIV)),
                alone: true
            }
        );
        assert_eq!(c.state.end, form.state.end);
        assert_eq!(c.follower, None);
        // Another spelling of one clock moves no field.
        assert_eq!(c.moves.end, None);
        assert!(c.moves.start.is_some());
        assert_eq!(save(&after(&form, &c)), saved(Some(KYIV), Some(KIEV)));
        // Where this device cannot use the stored spelling, the pick
        // respells it; one clock, so no field moves.
        let mut form = stored(row(Some(KIEV), Some(KIEV)));
        form.device.unusable = vec![KIEV.to_string()];
        let c = choose(&form, ZoneEdge::Start, Some(KYIV));
        assert!(!c.unchanged);
        assert_eq!(c.moves, EdgeMoves::default());
        assert_eq!(save(&after(&form, &c)), saved(Some(KYIV), Some(KYIV)));
    }

    #[test]
    fn a_follower_on_an_unusable_spelling_takes_the_picks() {
        let mut form = stored(row(Some(KIEV), Some(KIEV)));
        form.device.unusable = vec![KIEV.to_string()];
        let c = choose(&form, ZoneEdge::Start, Some(KYIV));
        assert_eq!(c.state.end.chosen, picked(Some(KYIV)));
        assert!(!c.state.end.alone);
        assert_eq!(c.follower, Some(ZoneEdge::End));
        assert_eq!(c.moves, EdgeMoves::default());
    }

    #[test]
    fn a_single_is_never_asked() {
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.instants = held();
        assert_eq!(choose(&form, ZoneEdge::Start, Some(TOKYO)).ask, None);
    }

    #[test]
    fn an_occurrence_is_never_asked() {
        let mut form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Occurrence,
            true,
        );
        form.instants = held();
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(c.ask, None);
        assert_eq!(c.state.rule_clock, None);
    }

    #[test]
    fn an_end_pick_on_a_separated_series_never_asks() {
        let mut form = stored(series_row(Some(BERLIN), Some(NEW_YORK)));
        // Nothing waits either: the start stays.
        form.instants = start_moved();
        let c = choose(&form, ZoneEdge::End, Some(TOKYO));
        assert_eq!((c.follower, c.ask), (None, None));
        // Not even where the start already stands on another zone than the
        // rule, which this pick does not change.
        form.instants = held();
        form.state.start.chosen = picked(Some(LONDON));
        assert_eq!(choose(&form, ZoneEdge::End, Some(TOKYO)).ask, None);
    }

    #[test]
    fn an_end_pick_on_a_linked_series_asks_about_the_start() {
        let mut form = stored(series_row(Some(BERLIN), Some(BERLIN)));
        form.instants = held();
        let c = choose(&form, ZoneEdge::End, Some(TOKYO));
        assert_eq!(c.follower, Some(ZoneEdge::Start));
        assert_eq!(c.ask, ask(Some(BERLIN), Some(TOKYO), false));
        assert_eq!(c.state.rule_clock, picked(Some(TOKYO)));
        // The next pick asks from where the answer left the rule.
        let form = after(&form, &c);
        let c = choose(&form, ZoneEdge::Start, Some(LONDON));
        assert_eq!(c.ask, ask(Some(TOKYO), Some(LONDON), false));
        // Back on the stored zone, the rule's clock still changes.
        let form = after(&form, &c);
        let c = choose(&form, ZoneEdge::Start, Some(BERLIN));
        assert_eq!(c.ask, ask(Some(LONDON), Some(BERLIN), false));
        assert_eq!(c.state.rule_clock, picked(Some(BERLIN)));
    }

    #[test]
    fn a_stored_single_that_repeats_asks_with_typed_end() {
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.now.rrule = Some(WEEKLY.to_string());
        form.instants = held();
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(c.ask, ask(Some(BERLIN), Some(TOKYO), true));
        // A rule by the hour keeps a moment as its end, which the core
        // moves (`endIsADay`).
        let mut hourly = form.clone();
        hourly.now.rrule = Some("FREQ=HOURLY;UNTIL=20261231T120000Z".to_string());
        let c = choose(&hourly, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(c.ask, ask(Some(BERLIN), Some(TOKYO), false));
        // A file's series is no stored series either.
        let mut form = stored(series_row(Some(BERLIN), Some(BERLIN)));
        form.editor.imported = true;
        form.instants = held();
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(c.ask, ask(Some(BERLIN), Some(TOKYO), true));
        // Its rule stands on the file's zone, so a pick while the rule was
        // off is asked when it repeats again, and never waits.
        let mut off = situation(&form);
        off.now.rrule = None;
        let s = switch(&form, &off);
        let form = switched(&form, &s, &off);
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(c.ask, None);
        let form = after(&form, &c);
        let s = switch(&form, &rule_on(&form));
        assert_eq!(
            (s.ask, s.wait),
            (ask(Some(BERLIN), Some(TOKYO), true), None)
        );
        // A new event that repeats is never asked.
        let mut form = new_event();
        form.now.rrule = Some(WEEKLY.to_string());
        form.instants = EventZoneInstants {
            baseline_start: None,
            ..held()
        };
        assert_eq!(choose(&form, ZoneEdge::Start, Some(TOKYO)).ask, None);
        // A stored single picked before its rule comes on: the rule is typed
        // on the start's zone, and the switch asks nothing.
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.instants = held();
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(TOKYO)));
        let s = switch(&form, &rule_on(&form));
        assert_eq!((s.ask, s.wait), (None, None));
    }

    #[test]
    fn a_typed_rule_an_answer_moved_is_asked_again_after_a_pick_while_off() {
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.now.rrule = Some(WEEKLY.to_string());
        form.instants = held();
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(c.state.rule_clock, picked(Some(TOKYO)));
        let form = after(&form, &c);
        let mut off = situation(&form);
        off.now.rrule = None;
        let form = switched(&form, &switch(&form, &off), &off);
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(LONDON)));
        // A typed rule names no stored exceptions: a moved start does not
        // wait.
        let form = EventZoneForm {
            instants: start_moved(),
            ..form
        };
        let s = switch(&form, &rule_on(&form));
        assert_eq!(s.wait, None);
        assert_eq!(s.ask, ask(Some(TOKYO), Some(LONDON), true));
        assert_eq!(s.state.rule_clock, picked(Some(TOKYO)));
        assert_eq!(
            s.answered.map(|state| state.rule_clock),
            Some(picked(Some(LONDON)))
        );
    }

    #[test]
    fn a_start_without_an_instant_or_carried_is_not_asked() {
        let mut form = stored(series_row(Some(BERLIN), Some(BERLIN)));
        // Without a baseline nothing waits, and nothing is asked either.
        form.instants = EventZoneInstants {
            end_at: zone("2026-12-07T10:00:00Z"),
            ..EventZoneInstants::default()
        };
        assert_eq!(choose(&form, ZoneEdge::Start, Some(TOKYO)).ask, None);
        form.instants = EventZoneInstants {
            start_carried: true,
            ..held()
        };
        assert_eq!(choose(&form, ZoneEdge::Start, Some(TOKYO)).ask, None);
        // A linked end moves along: it must name its instant too.
        form.instants = EventZoneInstants {
            end_carried: true,
            ..held()
        };
        assert_eq!(choose(&form, ZoneEdge::Start, Some(TOKYO)).ask, None);
        // A separated end stays: what it carries does not matter.
        let mut form = stored(series_row(Some(BERLIN), Some(NEW_YORK)));
        form.instants = EventZoneInstants {
            end_carried: true,
            ..held()
        };
        assert_eq!(
            choose(&form, ZoneEdge::Start, Some(TOKYO)).ask,
            ask(Some(BERLIN), Some(TOKYO), false)
        );
    }

    #[test]
    fn a_pick_where_no_picker_shows_answers_null() {
        let tokyo = pick(Some(TOKYO));
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.editor.read_only = true;
        assert_eq!(choose_event_zone(&form, ZoneEdge::Start, &tokyo), None);
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.now.all_day = true;
        assert_eq!(choose_event_zone(&form, ZoneEdge::Start, &tokyo), None);
        form.now.all_day = false;
        form.calendar = Some(EventZoneCalendar {
            time_zones: CalendarZones::NoZone,
            ..EventZoneCalendar::default()
        });
        assert_eq!(choose_event_zone(&form, ZoneEdge::Start, &tokyo), None);
        let form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Occurrence,
            false,
        );
        assert_eq!(choose_event_zone(&form, ZoneEdge::Start, &tokyo), None);
        assert_eq!(
            choose_event_zone(&form, ZoneEdge::Start, &EdgePick::Unchanged),
            None
        );
    }

    #[test]
    fn a_waiting_pick_answers_null() {
        let mut form = stored(series_row(Some(BERLIN), Some(BERLIN)));
        form.instants = start_moved();
        let tokyo = pick(Some(TOKYO));
        assert_eq!(choose_event_zone(&form, ZoneEdge::Start, &tokyo), None);
        // Linked: a pick at the end moves the start too.
        assert_eq!(choose_event_zone(&form, ZoneEdge::End, &tokyo), None);
    }

    #[test]
    fn no_zone_where_a_stored_zone_would_go_is_refused() {
        let keeps = EventZoneCalendar {
            clears_zone: false,
            ..EventZoneCalendar::default()
        };
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.calendar = Some(keeps.clone());
        assert_eq!(choose_event_zone(&form, ZoneEdge::Start, &pick(None)), None);
        assert!(choose_event_zone(&form, ZoneEdge::Start, &pick(Some(TOKYO))).is_some());
        // A calendar that clears a zone takes "Keine eigene Zeitzone".
        form.calendar = Some(EventZoneCalendar::default());
        let c = choose(&form, ZoneEdge::Start, None);
        assert_eq!(c.state.start.chosen, picked(None));
        assert_eq!(c.state.end.chosen, picked(None));
        // Moved, the event is created there: nothing is taken away.
        form.calendar = Some(keeps);
        form.now.calendar_moved = true;
        assert!(choose_event_zone(&form, ZoneEdge::Start, &pick(None)).is_some());
    }

    /// H3 reads a stored name as the readers and `clears_zones` do: one
    /// tzdata does not know is a zone a save would take away, though its
    /// single stands on the device's clock (E10).
    #[test]
    fn a_calendar_that_keeps_zones_keeps_a_name_tzdata_does_not_know() {
        const UNKNOWN: &str = "GMT+0100";
        let keeps = EventZoneCalendar {
            clears_zone: false,
            ..EventZoneCalendar::default()
        };
        let mut form = stored(row(Some(UNKNOWN), Some(UNKNOWN)));
        form.calendar = Some(keeps);
        let v = view(&form);
        assert!(v.start.keeps_zone && v.end.keeps_zone);
        assert_eq!(save(&form), saved(Some(UNKNOWN), Some(UNKNOWN)));
        // Neither "Keine eigene Zeitzone" nor the UTC row goes, at either edge.
        for edge in [ZoneEdge::Start, ZoneEdge::End] {
            assert_eq!(
                choose_event_zone(&form, edge, &pick(None)),
                None,
                "{edge:?}"
            );
        }
        // Another zone replaces it, the end following.
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(save(&after(&form, &c)), saved(Some(TOKYO), Some(TOKYO)));
        // A form that took it away is refused.
        let mut taken = form.clone();
        taken.state.start.chosen = picked(None);
        assert!(!view(&taken).start.keeps_zone);
        assert_eq!(
            save(&taken).refusal,
            Some(ZoneSaveRefusal::KeepsZone {
                edge: ZoneEdge::Start
            })
        );
        // The device's own row on a name tzdata does not know is a zone too.
        let mut mars = form.clone();
        mars.device = on_device("Mars/Olympus_Mons");
        let device_row = pick(Some("Mars/Olympus_Mons"));
        assert!(choose_event_zone(&mars, ZoneEdge::Start, &device_row).is_some());
        // A zoneless start opens linked with such an end, one clock (E9). A
        // zone picked at the start moves the end along; "Keine eigene
        // Zeitzone" there then would take the end's name away.
        let mut linked_end = stored(row(None, Some(UNKNOWN)));
        linked_end.calendar = form.calendar.clone();
        assert!(!view(&linked_end).start.keeps_zone, "no zone in effect");
        let c = choose(&linked_end, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(c.follower, Some(ZoneEdge::End));
        let linked_end = after(&linked_end, &c);
        assert!(view(&linked_end).start.keeps_zone);
        assert_eq!(
            choose_event_zone(&linked_end, ZoneEdge::Start, &pick(None)),
            None
        );
        // An end on a clock of its own does not follow: the start is free.
        let mut own_end = stored(row(None, Some(TOKYO)));
        own_end.calendar = form.calendar.clone();
        let c = choose(&own_end, ZoneEdge::Start, Some(PARIS));
        assert_eq!(c.follower, None);
        let own_end = after(&own_end, &c);
        assert!(!view(&own_end).start.keeps_zone);
        assert!(choose_event_zone(&own_end, ZoneEdge::Start, &pick(None)).is_some());
        // A calendar that clears zones takes it away.
        form.calendar = Some(EventZoneCalendar::default());
        let c = choose(&form, ZoneEdge::Start, None);
        assert_eq!(save(&after(&form, &c)), saved(None, None));
    }

    // --- switch (E9, H2, 22a) ---

    /// The form's situation as it stands, to change one part of.
    fn situation(form: &EventZoneForm) -> EventZoneSituation {
        EventZoneSituation {
            editor: form.editor,
            opened: form.opened.clone(),
            calendar: form.calendar.clone(),
            now: form.now.clone(),
        }
    }

    /// A switch as the user meets it: it always goes through (H8), and the
    /// save after it settles the series' clock change. `ask` and `wait` are
    /// the save's ([`SavedZones::clock_change`], `ask` only where nothing
    /// waits), judged on the fields as the shell moved them ([`landed`]);
    /// `answered` is the state once the save's question is answered.
    struct Settled {
        state: EventZoneState,
        moves: EdgeMoves,
        repeat_clock: Option<RepeatClock>,
        ask: Option<ZoneAsk>,
        wait: Option<ZoneWait>,
        answered: Option<EventZoneState>,
    }

    fn switch(form: &EventZoneForm, to: &EventZoneSituation) -> Settled {
        let s = switch_event_zones(form, to).expect("the instants read");
        let change = event_zones_to_save(&landed(form, &s, to), ZoneChanges::default())
            .expect("the instants read")
            .clock_change;
        let (ask, wait, answered) = match change {
            None => (None, None, None),
            Some(change) if change.wait.is_some() => (None, change.wait, None),
            Some(change) => (Some(change.ask), None, Some(change.answered)),
        };
        Settled {
            state: s.state,
            moves: s.moves,
            repeat_clock: s.repeat_clock,
            ask,
            wait,
            answered,
        }
    }

    /// The form after a switch, its fields where they stood.
    fn switched(form: &EventZoneForm, s: &Settled, to: &EventZoneSituation) -> EventZoneForm {
        form_after(form, &s.state, to)
    }

    fn form_after(
        form: &EventZoneForm,
        state: &EventZoneState,
        to: &EventZoneSituation,
    ) -> EventZoneForm {
        EventZoneForm {
            editor: to.editor,
            opened: to.opened.clone(),
            calendar: to.calendar.clone(),
            now: to.now.clone(),
            instants: form.instants.clone(),
            device: form.device.clone(),
            state: state.clone(),
        }
    }

    /// The form after a switch, its fields' carried values as the shell
    /// leaves them (`shared/clockFields.ts`): an edge that keeps its typed
    /// date and time carries nothing (`keepingWallTimes`); two edges that
    /// keep their instants both carry their values as typed where one names
    /// none (`keepingInstants`). The instants stay as given: a test that
    /// moves typed times onto another clock gives the ones they land on.
    fn landed(form: &EventZoneForm, s: &ZoneSwitched, to: &EventZoneSituation) -> EventZoneForm {
        let mut next = form_after(form, &s.state, to);
        let instants = &mut next.instants;
        let keep = |change: &Option<EdgeMove>| change.as_ref().map(|change| change.keep);
        if keep(&s.moves.start) == Some(KeepMode::WallTimes) {
            instants.start_carried = false;
        }
        if keep(&s.moves.end) == Some(KeepMode::WallTimes) {
            instants.end_carried = false;
        }
        if keep(&s.moves.start) == Some(KeepMode::Instants)
            && keep(&s.moves.end) == Some(KeepMode::Instants)
            && (instants.start_at.is_none() || instants.end_at.is_none())
        {
            instants.start_carried = true;
            instants.end_carried = true;
        }
        next
    }

    /// A stored series on Berlin, switched off, its start then put on Tokyo.
    fn picked_while_off(instants: EventZoneInstants) -> EventZoneForm {
        let mut form = stored(series_row(Some(BERLIN), Some(BERLIN)));
        form.instants = held();
        let mut off = situation(&form);
        off.now.rrule = None;
        let s = switch(&form, &off);
        assert_eq!(
            (s.ask.clone(), s.wait, s.repeat_clock, s.moves.clone()),
            (None, None, None, EdgeMoves::default())
        );
        let form = switched(&form, &s, &off);
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(c.ask, None);
        EventZoneForm {
            instants,
            ..after(&form, &c)
        }
    }

    fn rule_on(form: &EventZoneForm) -> EventZoneSituation {
        let mut to = situation(form);
        to.now.rrule = Some(WEEKLY.to_string());
        to
    }

    #[test]
    fn repeat_off_start_changed_repeat_on_asks_again() {
        let form = picked_while_off(held());
        let s = switch(&form, &rule_on(&form));
        assert_eq!(s.ask, ask(Some(BERLIN), Some(TOKYO), false));
        assert_eq!(s.state.rule_clock, None);
        assert_eq!(
            s.answered.map(|state| state.rule_clock),
            Some(picked(Some(TOKYO)))
        );
        assert_eq!(s.wait, None);
        assert_eq!(s.moves, EdgeMoves::default());
        assert_eq!(s.repeat_clock, None);
    }

    #[test]
    fn picking_the_old_zone_back_before_repeat_on_asks_nothing() {
        let form = picked_while_off(held());
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(BERLIN)));
        let s = switch(&form, &rule_on(&form));
        assert_eq!((s.ask, s.wait), (None, None));
        assert_eq!(s.state.rule_clock, None);
    }

    #[test]
    fn a_switch_that_must_ask_but_waits_says_why() {
        let form = picked_while_off(start_moved());
        let s = switch(&form, &rule_on(&form));
        assert_eq!((s.ask, s.wait), (None, Some(ZoneWait::Start)));
        assert_eq!(s.state.rule_clock, None);
        let form = picked_while_off(EventZoneInstants {
            start_at: None,
            ..held()
        });
        let s = switch(&form, &rule_on(&form));
        assert_eq!((s.ask, s.wait), (None, Some(ZoneWait::Times)));
        // A start the field carries is not asked, and nothing waits.
        let form = picked_while_off(EventZoneInstants {
            start_carried: true,
            ..held()
        });
        let s = switch(&form, &rule_on(&form));
        assert_eq!((s.ask, s.wait), (None, None));
    }

    #[test]
    fn after_an_asked_pick_a_switch_does_not_ask_again() {
        let mut form = stored(series_row(Some(BERLIN), Some(BERLIN)));
        form.instants = held();
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert!(c.ask.is_some());
        let form = after(&form, &c);
        let mut to = situation(&form);
        to.calendar = Some(only(&[TOKYO, BERLIN]));
        let s = switch(&form, &to);
        assert_eq!((s.ask, s.wait), (None, None));
    }

    #[test]
    fn an_occurrence_pick_then_the_whole_series_asks_about_the_master() {
        let mut form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Occurrence,
            true,
        );
        form.instants = held();
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(c.ask, None);
        let form = after(&form, &c);
        let mut whole = situation(&form);
        whole.editor.scope = EditScope::Series;
        let s = switch(&form, &whole);
        assert_eq!(s.ask, ask(Some(BERLIN), Some(TOKYO), false));
        assert_eq!(s.state.rule_clock, None);
        assert_eq!(
            s.answered.map(|state| state.rule_clock),
            Some(picked(Some(TOKYO)))
        );
        assert_eq!(s.moves, EdgeMoves::default());
    }

    #[test]
    fn a_switch_between_the_whole_series_and_its_tail_drops_the_answer() {
        // H11 both ways (K8): the whole series is asked at its start, the
        // tail at its own. The answer that put the rule on Tokyo is dropped,
        // the pick stays and applies at the tail, and its save asks again
        // from the series' zone (H8).
        let form = answered_whole_series();
        let tail = scope(&form, EditScope::ThisAndFuture);
        let s = switch_event_zones(&form, &tail).expect("the instants read");
        assert!(s.drops_answer);
        assert!(s.unapplied.is_empty());
        assert_eq!(s.state.rule_clock, None);
        assert_eq!(s.state.start.chosen, picked(Some(TOKYO)));
        assert_eq!(s.moves, EdgeMoves::default());
        let form = landed(&form, &s, &tail);
        assert_eq!(view(&form).rule_zone.as_deref(), Some(BERLIN));
        let change = save(&form).clock_change.expect("the tail asks");
        assert_eq!(
            (Some(change.ask.clone()), change.wait),
            (ask(Some(BERLIN), Some(TOKYO), false), None)
        );
        // The tail's answer goes the other way too, and the whole series
        // asks again.
        let form = EventZoneForm {
            state: change.answered,
            ..form
        };
        assert_eq!(view(&form).rule_zone.as_deref(), Some(TOKYO));
        let whole = scope(&form, EditScope::Series);
        let s = switch_event_zones(&form, &whole).expect("the instants read");
        assert!(s.drops_answer);
        assert!(s.unapplied.is_empty());
        let form = landed(&form, &s, &whole);
        let change = save(&form).clock_change.expect("asked again");
        assert_eq!(
            (Some(change.ask), change.wait),
            (ask(Some(BERLIN), Some(TOKYO), false), None)
        );
        // "Nur dieser Termin" with a picker keeps the pick applied: only the
        // answer goes.
        let form = answered_whole_series();
        let one = scope(&form, EditScope::Occurrence);
        let s = switch_event_zones(&form, &one).expect("the instants read");
        assert!(s.drops_answer);
        assert!(s.unapplied.is_empty());
        assert_eq!(s.moves, EdgeMoves::default());
        // Without an answer before (the pick waits for the save), nothing
        // is dropped, and the pick applies at the tail, unnamed.
        let mut form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Series,
            true,
        );
        form.instants = held();
        form.state.start.chosen = picked(Some(TOKYO));
        form.state.end.chosen = picked(Some(TOKYO));
        let tail = scope(&form, EditScope::ThisAndFuture);
        let s = switch_event_zones(&form, &tail).expect("the instants read");
        assert!(!s.drops_answer);
        assert!(s.unapplied.is_empty());
        // Every other switch names nothing, though a pick stops applying.
        let form = answered_whole_series();
        let day = all_day(&form, true);
        let s = switch_event_zones(&form, &day).expect("the instants read");
        assert!(!s.drops_answer);
        assert!(s.unapplied.is_empty());
        assert_eq!(s.state.rule_clock, picked(Some(TOKYO)));
    }

    #[test]
    fn a_scope_without_occurrence_zone_names_the_pick_at_one_occurrence() {
        // H12 at "Nur dieser Termin" in a calendar keeping no occurrence's
        // zone: the pick is named; the answer goes too.
        let mut form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Series,
            false,
        );
        form.instants = held();
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert!(c.ask.is_some());
        let form = after(&form, &c);
        let one = scope(&form, EditScope::Occurrence);
        let s = switch_event_zones(&form, &one).expect("the instants read");
        assert!(s.drops_answer);
        assert_eq!(s.unapplied, vec![ZoneEdge::Start, ZoneEdge::End]);
        let form = landed(&form, &s, &one);
        assert_eq!(view(&form).read_only, Some(ReadOnlyReason::Occurrence));
    }

    #[test]
    fn a_scope_switch_says_no_sentence_of_h2() {
        let form = occurrence(series_row(None, None), EditScope::Series, true);
        let mut one = situation(&form);
        one.editor.scope = EditScope::Occurrence;
        let s = switch(&form, &one);
        // The fields go from UTC to the device's clock, but the rule stays.
        assert_eq!(
            s.moves.start,
            Some(EdgeMove {
                clock: EdgeClock::Device,
                keep: KeepMode::Instants
            })
        );
        assert_eq!(s.repeat_clock, None);
        let form = switched(&form, &s, &one);
        let mut whole = situation(&form);
        whole.editor.scope = EditScope::Series;
        let s = switch(&form, &whole);
        assert!(s.moves.start.is_some());
        assert_eq!(s.repeat_clock, None);
    }

    #[test]
    fn a_scope_switch_links_untouched_edges_as_the_new_row_opens() {
        // A changed occurrence on one zone, its series a flight.
        let mut form = occurrence(
            series_row(Some(TOKYO), Some(TOKYO)),
            EditScope::Occurrence,
            true,
        );
        form.instants = held();
        assert!(!form.state.end.alone);
        let mut whole = situation(&form);
        whole.editor.scope = EditScope::Series;
        whole.opened = Some(series_row(Some(BERLIN), Some(NEW_YORK)));
        let s = switch(&form, &whole);
        assert!(s.state.start.alone && s.state.end.alone);
        let form = switched(&form, &s, &whole);
        let c = choose(&form, ZoneEdge::Start, Some(LONDON));
        assert_eq!(c.follower, None);
        assert_eq!(c.state.end.chosen, None);
        // An edge a pick touched keeps its link.
        let mut form = occurrence(
            series_row(Some(TOKYO), Some(TOKYO)),
            EditScope::Occurrence,
            true,
        );
        form.instants = held();
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(LONDON)));
        let s = switch(&form, &whole);
        assert_eq!(s.state.start, form.state.start);
        assert_eq!(s.state.end, form.state.end);
    }

    #[test]
    fn a_name_tzdata_does_not_know_is_no_spelling_of_utc() {
        let windows = "W. Europe Standard Time";
        let form = stored(row(Some(windows), Some(windows)));
        let c = choose(&form, ZoneEdge::Start, None);
        assert!(!c.unchanged);
        // The end follows: it was on no clock of UTC's either.
        assert_eq!(c.follower, Some(ZoneEdge::End));
        assert_eq!(save(&after(&form, &c)), saved(None, None));
        // A UTC name is UTC: the row of the zone in effect (120a).
        let form = stored(row(Some("UTC"), Some("UTC")));
        assert!(choose(&form, ZoneEdge::Start, None).unchanged);
    }

    /// A whole series opened from an occurrence, its start picked onto
    /// Tokyo and the core's question answered.
    fn answered_whole_series() -> EventZoneForm {
        let mut form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Series,
            true,
        );
        form.instants = held();
        let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
        assert_eq!(c.ask, ask(Some(BERLIN), Some(TOKYO), false));
        after(&form, &c)
    }

    fn scope(form: &EventZoneForm, scope: EditScope) -> EventZoneSituation {
        let mut to = situation(form);
        to.editor.scope = scope;
        to
    }

    fn all_day(form: &EventZoneForm, all_day: bool) -> EventZoneSituation {
        let mut to = situation(form);
        to.now.all_day = all_day;
        to
    }

    #[test]
    fn the_tail_asks_and_waits_as_a_stored_series_of_its_own() {
        // K8: the tail is the series it becomes from the opened occurrence
        // on. The pick that stays from the whole series asks from the
        // series' zone, with the series' own end, never a typed day (141a:
        // a weekly rule would be one).
        let form = answered_whole_series();
        let tail = scope(&form, EditScope::ThisAndFuture);
        let s = switch(&form, &tail);
        assert_eq!(
            (s.ask.clone(), s.wait),
            (ask(Some(BERLIN), Some(TOKYO), false), None)
        );
        // All-day before the tail, its typed 18:00 not the start it opened
        // with: it waits for its start, as the whole series would (138a).
        let form = answered_whole_series();
        let day = all_day(&form, true);
        let mut form = switched(&form, &switch(&form, &day), &day);
        form.instants = at(
            "2026-12-07T17:00:00Z",
            "2026-12-07T18:00:00Z",
            "2026-12-07T09:00:00Z",
        );
        let tail = scope(&form, EditScope::ThisAndFuture);
        let s = switch(&form, &tail);
        assert_eq!((s.ask.clone(), s.wait), (None, None));
        let form = switched(&form, &s, &tail);
        let s = switch(&form, &all_day(&form, false));
        assert_eq!((s.ask, s.wait), (None, Some(ZoneWait::Start)));
        // A calendar that stores no zones: no clock to ask about.
        let form = answered_whole_series();
        let mut none = situation(&form);
        none.calendar = Some(EventZoneCalendar {
            time_zones: CalendarZones::NoZone,
            occurrence_zone: true,
            ..EventZoneCalendar::default()
        });
        let form = switched(&form, &switch(&form, &none), &none);
        assert_eq!(
            switch(&form, &scope(&form, EditScope::ThisAndFuture)).ask,
            None
        );
        // A field that names no instant: the answer goes all the same, and
        // the tail waits for times.
        let form = EventZoneForm {
            instants: EventZoneInstants {
                start_at: None,
                ..held()
            },
            ..answered_whole_series()
        };
        let s = switch(&form, &scope(&form, EditScope::ThisAndFuture));
        assert_eq!((s.ask, s.wait), (None, Some(ZoneWait::Times)));
        assert_eq!(s.state.rule_clock, None);
    }

    #[test]
    fn an_all_day_series_picked_while_its_rule_is_off_is_judged_as_a_direct_pick() {
        let opened = EventZoneOpened {
            all_day: true,
            ..series_row(None, None)
        };
        // Times, the rule off, a pick, the rule on.
        let detour = |mut form: EventZoneForm| {
            form.instants = held();
            let timed = all_day(&form, false);
            let s = switch(&form, &timed);
            // Times on the default: nothing to ask, nothing to wait for.
            assert_eq!((s.ask.clone(), s.wait), (None, None));
            let form = switched(&form, &s, &timed);
            let mut off = situation(&form);
            off.now.rrule = None;
            let form = switched(&form, &switch(&form, &off), &off);
            let c = choose(&form, ZoneEdge::Start, Some(TOKYO));
            assert_eq!(c.ask, None);
            let form = after(&form, &c);
            switch(&form, &rule_on(&form))
        };
        // A stored series waits for a save, as the pick itself would.
        let s = detour(stored(opened.clone()));
        assert_eq!((s.ask, s.wait), (None, Some(ZoneWait::Start)));
        // A file's series is asked from the default its start took.
        let mut file = stored(opened.clone());
        file.editor.imported = true;
        let s = detour(file);
        assert_eq!(
            (s.ask, s.wait),
            (ask(Some(BERLIN), Some(TOKYO), true), None)
        );
        // At "Nur dieser Termin", then the whole series: it waits.
        let mut form = occurrence(opened, EditScope::Occurrence, true);
        form.instants = held();
        let timed = all_day(&form, false);
        let form = switched(&form, &switch(&form, &timed), &timed);
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(TOKYO)));
        let s = switch(&form, &scope(&form, EditScope::Series));
        assert_eq!((s.ask, s.wait), (None, Some(ZoneWait::Start)));
    }

    /// A series that opened all-day stands on the default its start took
    /// when it got times (46a): another calendar's default moves the start,
    /// not the rule.
    #[test]
    fn another_calendars_default_moves_the_start_of_an_all_day_series_not_its_rule() {
        let opened = EventZoneOpened {
            all_day: true,
            ..series_row(None, None)
        };
        // A calendar that cannot store the device's zone (22a).
        let tokyo_only = |form: &EventZoneForm| EventZoneSituation {
            calendar: Some(only(&[TOKYO])),
            ..situation(form)
        };
        let timed = |mut form: EventZoneForm| {
            form.instants = held();
            let to = all_day(&form, false);
            switched(&form, &switch(&form, &to), &to)
        };
        // A file's series: times, the rule off, a pick, that calendar, the
        // rule on. Asked from the default its start took.
        let mut file = stored(opened.clone());
        file.editor.imported = true;
        let form = timed(file);
        let mut off = situation(&form);
        off.now.rrule = None;
        let form = switched(&form, &switch(&form, &off), &off);
        assert_eq!(form.state.took_default, picked(Some(BERLIN)));
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(TOKYO)));
        let to = tokyo_only(&form);
        let s = switch(&form, &to);
        assert_eq!((s.ask.clone(), s.wait), (None, None));
        assert_eq!(
            (s.state.rule_clock.clone(), s.state.took_default.clone()),
            (None, picked(Some(BERLIN)))
        );
        let form = switched(&form, &s, &to);
        let s = switch(&form, &rule_on(&form));
        assert_eq!(
            (s.ask, s.wait),
            (ask(Some(BERLIN), Some(TOKYO), true), None)
        );
        // A stored series whose start takes the new default waits, as a
        // pick there would (138a).
        let form = timed(stored(opened.clone()));
        let s = switch(&form, &tokyo_only(&form));
        assert_eq!((s.ask, s.wait), (None, Some(ZoneWait::Start)));
        // Still all-day, it takes the new calendar's default with its times.
        let mut form = stored(opened.clone());
        form.instants = held();
        let to = tokyo_only(&form);
        let s = switch(&form, &to);
        assert_eq!(s.state.took_default, None);
        let form = switched(&form, &s, &to);
        let s = switch(&form, &all_day(&form, false));
        assert_eq!((s.ask, s.wait), (None, None));
        assert_eq!(s.state.took_default, picked(None));
        // So also with times and that calendar at once (a title suggestion).
        let mut form = stored(opened.clone());
        form.instants = held();
        let mut to = tokyo_only(&form);
        to.now.all_day = false;
        let s = switch(&form, &to);
        assert_eq!((s.ask, s.wait), (None, None));
        assert_eq!(s.state.took_default, picked(None));
        // All-day on forgets the default: times again in that calendar take
        // its own, and the rule with them.
        let form = timed(stored(opened.clone()));
        let mut off = situation(&form);
        off.now.rrule = None;
        let form = switched(&form, &switch(&form, &off), &off);
        let to = tokyo_only(&form);
        let form = switched(&form, &switch(&form, &to), &to);
        let day = all_day(&form, true);
        let s = switch(&form, &day);
        assert_eq!(s.state.took_default, None);
        let form = switched(&form, &s, &day);
        let form = timed(form);
        let s = switch(&form, &rule_on(&form));
        assert_eq!((s.ask, s.wait), (None, None));
        // Under any scope: times at the tail, that calendar, and the tail
        // waits as the series it becomes (K8), then the whole series as on
        // the direct way; and times at the whole series, the tail, that
        // calendar, the whole series again.
        for tail_first in [true, false] {
            let first = if tail_first {
                EditScope::ThisAndFuture
            } else {
                EditScope::Series
            };
            let form = timed(occurrence(opened.clone(), first, true));
            assert_eq!(form.state.took_default, picked(Some(BERLIN)));
            let tail = scope(&form, EditScope::ThisAndFuture);
            let form = switched(&form, &switch(&form, &tail), &tail);
            let to = tokyo_only(&form);
            let s = switch(&form, &to);
            assert_eq!(
                (s.ask.clone(), s.wait),
                (None, Some(ZoneWait::Start)),
                "{first:?}"
            );
            let form = switched(&form, &s, &to);
            let s = switch(&form, &scope(&form, EditScope::Series));
            assert_eq!((s.ask, s.wait), (None, Some(ZoneWait::Start)), "{first:?}");
        }
        // A changed occurrence's own row carries no rule (a provider's
        // override): all-day off there counts too, and so does a timed one
        // swapped onto the all-day series.
        let changed = |all_day| EventZoneOpened {
            all_day,
            ..row(None, None)
        };
        for was_all_day in [true, false] {
            let mut form = occurrence(changed(was_all_day), EditScope::Occurrence, true);
            form.instants = held();
            if was_all_day {
                let to = all_day(&form, false);
                form = switched(&form, &switch(&form, &to), &to);
                assert_eq!(form.state.took_default, picked(Some(BERLIN)));
            }
            // The whole series shows its rule again.
            let mut whole = scope(&form, EditScope::Series);
            whole.opened = Some(opened.clone());
            whole.now.rrule = Some(WEEKLY.to_string());
            let s = switch(&form, &whole);
            assert_eq!(s.state.took_default, picked(Some(BERLIN)), "{was_all_day}");
            let form = switched(&form, &s, &whole);
            let s = switch(&form, &tokyo_only(&form));
            assert_eq!(
                (s.ask, s.wait),
                (None, Some(ZoneWait::Start)),
                "{was_all_day}"
            );
        }
        // All-day on that row forgets it too: times again in that calendar
        // take its own default, rule and start together.
        let form = timed(occurrence(opened.clone(), EditScope::Series, true));
        assert_eq!(form.state.took_default, picked(Some(BERLIN)));
        let mut own = scope(&form, EditScope::Occurrence);
        own.opened = Some(changed(true));
        own.now.rrule = None;
        let form = switched(&form, &switch(&form, &own), &own);
        assert_eq!(form.state.took_default, picked(Some(BERLIN)), "kept");
        let day = all_day(&form, true);
        let form = switched(&form, &switch(&form, &day), &day);
        assert_eq!(form.state.took_default, None);
        let to = tokyo_only(&form);
        let form = timed(switched(&form, &switch(&form, &to), &to));
        assert_eq!(form.state.took_default, picked(None));
        let mut whole = scope(&form, EditScope::Series);
        whole.opened = Some(opened.clone());
        whole.now.rrule = Some(WEEKLY.to_string());
        let s = switch(&form, &whole);
        assert_eq!((s.ask, s.wait), (None, None));
    }

    /// The save judges the fields where the shell moved them (138a): an
    /// edge that keeps its typed date and time onto a new clock names the
    /// instant they read there.
    #[test]
    fn a_save_judges_the_fields_where_the_shell_moved_them() {
        // "Nur dieser Termin" on Tokyo: the fields read 18:00 there, the
        // start the series opened with.
        let mut form = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Occurrence,
            true,
        );
        form.instants = held();
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(TOKYO)));
        let day = all_day(&form, true);
        let s = switch(&form, &day);
        assert_eq!(
            s.moves,
            both(EdgeMove {
                clock: EdgeClock::Device,
                keep: KeepMode::WallTimes
            })
        );
        // All-day, they read 18:00 and 19:00 on the device's clock; then
        // the whole series.
        let mut form = switched(&form, &s, &day);
        form.instants = at(
            "2026-12-07T17:00:00Z",
            "2026-12-07T18:00:00Z",
            "2026-12-07T09:00:00Z",
        );
        let whole = scope(&form, EditScope::Series);
        let s = switch(&form, &whole);
        assert_eq!((s.ask.clone(), s.wait), (None, None));
        let form = switched(&form, &s, &whole);
        // Times again: the shell moves 18:00 onto Tokyo, the start it
        // opened with, and the save asks.
        let timed = all_day(&form, false);
        let s = switch_event_zones(&form, &timed).expect("the instants read");
        assert_eq!(
            s.moves,
            both(EdgeMove {
                clock: EdgeClock::Zone { tzid: zone(TOKYO) },
                keep: KeepMode::WallTimes
            })
        );
        let landed_on = |instants: EventZoneInstants| {
            let mut next = landed(&form, &s, &timed);
            next.instants = EventZoneInstants {
                start_carried: next.instants.start_carried,
                end_carried: next.instants.end_carried,
                ..instants
            };
            save(&next)
                .clock_change
                .map(|change| (change.ask, change.wait))
        };
        assert_eq!(
            landed_on(held()),
            Some((ask(Some(BERLIN), Some(TOKYO), false).unwrap(), None))
        );
        // Values carried as typed are typed there now: the move carries
        // nothing.
        let mut carried = form.clone();
        carried.instants.start_carried = true;
        carried.instants.end_carried = true;
        let mut next = landed(&carried, &s, &timed);
        next.instants.start_at = held().start_at;
        next.instants.end_at = held().end_at;
        assert_eq!(
            save(&next).clock_change.map(|change| change.ask),
            ask(Some(BERLIN), Some(TOKYO), false)
        );
        // Typed 10:00 instead, the start's instant on the device's clock: on
        // Tokyo it moved, and the series waits, still naming its zones.
        assert_eq!(
            landed_on(at(
                "2026-12-07T01:00:00Z",
                "2026-12-07T02:00:00Z",
                "2026-12-07T09:00:00Z",
            )),
            Some((
                ask(Some(BERLIN), Some(TOKYO), false).unwrap(),
                Some(ZoneWait::Start)
            ))
        );
        // A time the new clock skips names no instant: it waits for times.
        assert_eq!(
            landed_on(EventZoneInstants {
                start_at: None,
                ..held()
            }),
            Some((
                ask(Some(BERLIN), Some(TOKYO), false).unwrap(),
                Some(ZoneWait::Times)
            ))
        );
    }

    #[test]
    fn a_stored_all_day_series_gets_times_without_a_question() {
        for scope in [None, Some(EditScope::Series)] {
            let opened = EventZoneOpened {
                all_day: true,
                ..series_row(None, None)
            };
            let mut form = match scope {
                None => stored(opened),
                Some(scope) => occurrence(opened, scope, true),
            };
            form.instants = held();
            let mut timed = situation(&form);
            timed.now.all_day = false;
            let s = switch(&form, &timed);
            // Its rule stands on days, on no clock: the default is its clock
            // now (46a), and the typed times stay.
            assert_eq!((s.ask.clone(), s.wait), (None, None), "{scope:?}");
            assert_eq!(
                s.moves,
                both(EdgeMove {
                    clock: EdgeClock::Zone { tzid: zone(BERLIN) },
                    keep: KeepMode::WallTimes
                }),
                "{scope:?}"
            );
            // A pick then waits for a save (138a).
            let form = switched(&form, &s, &timed);
            assert_eq!(
                choose_event_zone(&form, ZoneEdge::Start, &pick(Some(TOKYO))),
                None,
                "{scope:?}"
            );
        }
    }

    #[test]
    fn all_day_keeps_the_typed_times_also_where_the_rule_switches_with_it() {
        let form = stored(EventZoneOpened {
            all_day: true,
            ..row(None, None)
        });
        let mut to = rule_on(&form);
        to.now.all_day = false;
        let s = switch(&form, &to);
        assert_eq!(
            s.moves,
            both(EdgeMove {
                clock: EdgeClock::Zone { tzid: zone(BERLIN) },
                keep: KeepMode::WallTimes
            })
        );
    }

    #[test]
    fn a_switch_asks_only_where_the_start_holds_its_instant() {
        // Rule on, a pick asked, rule off, "no zone": both edges on the
        // device's clock.
        let mut form = stored(row(Some(BERLIN), Some(BERLIN)));
        form.instants = held();
        let on = rule_on(&form);
        let form = switched(&form, &switch(&form, &on), &on);
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(TOKYO)));
        assert_eq!(form.state.rule_clock, picked(Some(TOKYO)));
        let mut off = situation(&form);
        off.now.rrule = None;
        let form = switched(&form, &switch(&form, &off), &off);
        let form = after(&form, &choose(&form, ZoneEdge::Start, None));
        // The end names no instant: both move as typed, so the start's is
        // not the one the core would be asked about.
        let form = EventZoneForm {
            instants: EventZoneInstants {
                end_at: None,
                ..held()
            },
            ..form
        };
        let s = switch(&form, &rule_on(&form));
        assert!(s.moves.start.is_some() && s.moves.end.is_some());
        assert_eq!(s.ask, None);
        // Where it does, the core is asked.
        let form = EventZoneForm {
            instants: held(),
            ..form
        };
        assert_eq!(
            switch(&form, &rule_on(&form)).ask,
            ask(Some(TOKYO), None, true)
        );
    }

    #[test]
    fn a_utc_series_switched_off_moves_to_device_keeping_instants_and_says_device() {
        let form = stored(series_row(None, None));
        let mut off = situation(&form);
        off.now.rrule = None;
        let s = switch(&form, &off);
        assert_eq!(
            s.moves,
            both(EdgeMove {
                clock: EdgeClock::Device,
                keep: KeepMode::Instants
            })
        );
        assert_eq!(s.repeat_clock, Some(RepeatClock::Device));
        assert_eq!(s.ask, None);
        // All-day is no switch of the rule: no sentence.
        let mut day = situation(&form);
        day.now.all_day = true;
        let s = switch(&form, &day);
        assert!(s.moves.start.is_some());
        assert_eq!(s.repeat_clock, None);
    }

    #[test]
    fn a_zoneless_single_that_repeats_in_a_refusing_calendar_moves_to_utc_and_says_utc() {
        let mut form = stored(row(None, None));
        form.calendar = Some(only(&[NEW_YORK]));
        let s = switch(&form, &rule_on(&form));
        assert_eq!(
            s.moves,
            both(EdgeMove {
                clock: UTC_CLOCK,
                keep: KeepMode::Instants
            })
        );
        assert_eq!(s.repeat_clock, Some(RepeatClock::Utc));
        // A new event alike: the rule keeps the instants (H2), not the
        // typed times its untouched default would keep.
        let mut form = new_event();
        form.calendar = Some(only(&[NEW_YORK]));
        let s = switch(&form, &rule_on(&form));
        assert_eq!(
            s.moves,
            both(EdgeMove {
                clock: UTC_CLOCK,
                keep: KeepMode::Instants
            })
        );
        assert_eq!(s.repeat_clock, Some(RepeatClock::Utc));
        // Where the calendar keeps the device's zone, the series stands on
        // it (H2): no sentence.
        let form = stored(row(None, None));
        let s = switch(&form, &rule_on(&form));
        assert_eq!(
            s.moves,
            both(EdgeMove {
                clock: on(BERLIN),
                keep: KeepMode::Instants
            })
        );
        assert_eq!(s.repeat_clock, None);
    }

    #[test]
    fn a_berlin_series_switched_off_moves_nothing_and_says_nothing() {
        let form = stored(series_row(Some(BERLIN), Some(BERLIN)));
        let mut off = situation(&form);
        off.now.rrule = None;
        let s = switch(&form, &off);
        assert_eq!(s.moves, EdgeMoves::default());
        assert_eq!((s.ask, s.wait, s.repeat_clock), (None, None, None));
        assert_eq!(s.state, form.state);
    }

    #[test]
    fn a_device_on_utc_says_nothing() {
        for device in [None, Some("Etc/UTC")] {
            let mut form = stored(series_row(None, None));
            form.device.zone = device.map(str::to_string);
            let mut off = situation(&form);
            off.now.rrule = None;
            let s = switch(&form, &off);
            assert!(s.moves.start.is_some(), "{device:?}");
            assert_eq!(s.repeat_clock, None, "{device:?}");
        }
        // A device on a zone tzdata does not know has a clock of its own: the
        // series it repeats on UTC (26a) is a real change, said.
        let mut form = stored(row(None, None));
        form.device.zone = zone("Mars/Olympus_Mons");
        let s = switch(&form, &rule_on(&form));
        assert_eq!(s.repeat_clock, Some(RepeatClock::Utc));
    }

    #[test]
    fn an_all_day_round_trip_keeps_dates_and_brings_zones_back_linked() {
        let form = stored(row(Some(BERLIN), Some(BERLIN)));
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(TOKYO)));
        let mut day = situation(&form);
        day.now.all_day = true;
        let s = switch(&form, &day);
        assert_eq!(
            s.moves,
            both(EdgeMove {
                clock: EdgeClock::Device,
                keep: KeepMode::WallTimes
            })
        );
        assert_eq!(s.state, form.state);
        let form = switched(&form, &s, &day);
        let mut timed = situation(&form);
        timed.now.all_day = false;
        let s = switch(&form, &timed);
        assert_eq!(
            s.moves,
            both(EdgeMove {
                clock: on(TOKYO),
                keep: KeepMode::WallTimes
            })
        );
        let form = switched(&form, &s, &timed);
        let v = view(&form);
        assert_eq!((v.start.zone, v.end.zone), (zone(TOKYO), zone(TOKYO)));
        // Still linked: a pick at the start drags the end.
        assert_eq!(
            choose(&form, ZoneEdge::Start, Some(LONDON)).follower,
            Some(ZoneEdge::End)
        );
    }

    #[test]
    fn a_calendar_switch_keeps_typed_times_on_a_new_event_s_untouched_default() {
        let mut form = new_event();
        form.now.rrule = Some(WEEKLY.to_string());
        let mut to = situation(&form);
        to.calendar = Some(only(&[NEW_YORK]));
        let s = switch(&form, &to);
        assert_eq!(
            s.moves,
            both(EdgeMove {
                clock: UTC_CLOCK,
                keep: KeepMode::WallTimes
            })
        );
        assert_eq!(s.repeat_clock, None);
    }

    #[test]
    fn a_calendar_switch_moves_no_chosen_edge_and_keeps_instants_onto_the_device_clock() {
        let mut form = new_event();
        form.now.rrule = Some(WEEKLY.to_string());
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(TOKYO)));
        let mut to = situation(&form);
        to.calendar = Some(only(&[NEW_YORK]));
        let s = switch(&form, &to);
        assert_eq!(s.moves, EdgeMoves::default());
        assert_eq!(
            view(&switched(&form, &s, &to)).start.not_storable,
            zone(TOKYO)
        );
        let no_zone = EventZoneCalendar {
            time_zones: CalendarZones::NoZone,
            ..EventZoneCalendar::default()
        };
        to.calendar = Some(no_zone.clone());
        let onto_device = both(EdgeMove {
            clock: EdgeClock::Device,
            keep: KeepMode::Instants,
        });
        assert_eq!(switch(&form, &to).moves, onto_device);
        // A stored event moved into a calendar without zones alike.
        let form = stored(row(Some(BERLIN), Some(BERLIN)));
        let mut to = situation(&form);
        to.calendar = Some(no_zone);
        to.now.calendar_moved = true;
        assert_eq!(switch(&form, &to).moves, onto_device);
    }

    #[test]
    fn the_door_chooses_and_switches() {
        let question = json!({
            "op": "choose",
            "form": {"device": {"zone": BERLIN}},
            "edge": "start",
            "pick": {"kind": "zone", "zone": TOKYO}
        });
        assert_eq!(
            event_zone_form_json(&question.to_string()).unwrap(),
            concat!(
                r#"{"state":{"start":{"chosen":{"tzid":"Asia/Tokyo"},"alone":true},"#,
                r#""end":{"chosen":{"tzid":"Asia/Tokyo"},"alone":false},"ruleClock":null,"tookDefault":null},"#,
                r#""moves":{"start":{"clock":{"kind":"zone","tzid":"Asia/Tokyo"},"keep":"wall_times"},"#,
                r#""end":{"clock":{"kind":"zone","tzid":"Asia/Tokyo"},"keep":"wall_times"}},"#,
                r#""follower":"end","ask":null,"unchanged":false}"#
            )
        );
        let question = json!({
            "op": "choose",
            "form": {"device": {"zone": BERLIN}},
            "edge": "end",
            "pick": {"kind": "unchanged"}
        });
        assert_eq!(
            event_zone_form_json(&question.to_string()).unwrap(),
            concat!(
                r#"{"state":{"start":{"chosen":null,"alone":false},"#,
                r#""end":{"chosen":null,"alone":false},"ruleClock":null,"tookDefault":null},"#,
                r#""moves":{},"follower":null,"ask":null,"unchanged":true}"#
            )
        );
        let question = json!({
            "op": "choose",
            "form": {"editor": {"readOnly": true}, "device": {"zone": BERLIN}},
            "edge": "start",
            "pick": {"kind": "zone", "zone": null}
        });
        assert_eq!(event_zone_form_json(&question.to_string()).unwrap(), "null");
        let series = json!({"tzid": null, "end_tzid": null, "recurrence": {"rrule": WEEKLY}});
        let question = json!({
            "op": "switch",
            "form": {
                "editor": {"isEdit": true},
                "opened": series,
                "now": {"rrule": WEEKLY},
                "device": {"zone": BERLIN}
            },
            "to": {"editor": {"isEdit": true}, "opened": series}
        });
        assert_eq!(
            event_zone_form_json(&question.to_string()).unwrap(),
            concat!(
                r#"{"state":{"start":{"chosen":null,"alone":false},"#,
                r#""end":{"chosen":null,"alone":false},"ruleClock":null,"tookDefault":null},"#,
                r#""moves":{"start":{"clock":{"kind":"device"},"keep":"instants"},"#,
                r#""end":{"clock":{"kind":"device"},"keep":"instants"}},"#,
                r#""repeatClock":"device","dropsAnswer":false,"unapplied":[]}"#
            )
        );
        let question = json!({
            "op": "switch",
            "form": {"instants": {"startAt": "tomorrow"}},
            "to": {}
        });
        assert_eq!(event_zone_form_json(&question.to_string()).unwrap(), "null");
        let question = json!({
            "op": "keepRuleZone",
            "form": {"instants": {"startAt": "tomorrow"}}
        });
        assert_eq!(event_zone_form_json(&question.to_string()).unwrap(), "null");
    }

    #[test]
    fn not_json_is_an_error() {
        assert!(event_zone_form_json("not json").is_err());
        assert!(event_zone_form_json(r#"{"op":"choose"}"#).is_err());
        assert!(event_zone_form_json(r#"{"form":{}}"#).is_err());
    }

    // --- the save after a switch (H8, H9, H10) ---

    /// The form as the save sees it after a switch: through it, its state
    /// adopted.
    fn through(form: &EventZoneForm, to: &EventZoneSituation) -> EventZoneForm {
        let s = switch_event_zones(form, to).expect("the instants read");
        landed(form, &s, to)
    }

    fn keep(form: &EventZoneForm) -> ZoneChosen {
        keep_rule_zone(form).expect("the instants read")
    }

    #[test]
    fn a_switch_goes_through_and_the_save_asks_the_clock_change() {
        let form = picked_while_off(held());
        let to = rule_on(&form);
        let s = switch_event_zones(&form, &to).expect("the instants read");
        // The rule stays where it stands; nothing is held back.
        assert_eq!(s.state, form.state);
        let form = landed(&form, &s, &to);
        // Until the save settles it, the start is on Tokyo and the rule on
        // the stored Berlin, which the repeat field reads it on.
        let shown = view(&form);
        assert_eq!(
            (shown.start.zone.as_deref(), shown.rule_zone.as_deref()),
            (Some(TOKYO), Some(BERLIN))
        );
        let saved = save(&form);
        assert_eq!(
            (saved.tzid.as_deref(), saved.end_tzid.as_deref()),
            (Some(TOKYO), Some(TOKYO))
        );
        let change = saved.clock_change.expect("the save asks");
        assert_eq!(Some(change.ask), ask(Some(BERLIN), Some(TOKYO), false));
        assert_eq!(change.wait, None);
        assert_eq!(
            change.answered,
            EventZoneState {
                rule_clock: picked(Some(TOKYO)),
                ..form.state.clone()
            }
        );
        // Answered, the save settles nothing more.
        let answered = EventZoneForm {
            state: change.answered,
            ..form
        };
        assert_eq!(view(&answered).rule_zone.as_deref(), Some(TOKYO));
        assert_eq!(save(&answered).clock_change, None);
    }

    #[test]
    fn keeping_the_rule_zone_puts_the_start_back_and_the_end_with_it() {
        let form = through(
            &picked_while_off(held()),
            &rule_on(&picked_while_off(held())),
        );
        let c = keep(&form);
        assert!(!c.unchanged);
        assert_eq!((c.ask.clone(), c.follower), (None, Some(ZoneEdge::End)));
        // Back to the stored Berlin: untouched again, so it is written as
        // read (3a) and judged as untouched in its own calendar (98a).
        assert_eq!(
            (c.state.start.chosen.clone(), c.state.end.chosen.clone()),
            (None, None)
        );
        assert_eq!(c.state.rule_clock, None);
        assert_eq!(
            c.moves,
            both(EdgeMove {
                clock: EdgeClock::Zone { tzid: zone(BERLIN) },
                keep: KeepMode::Instants
            })
        );
        let form = after(&form, &c);
        assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)));
        // Nothing pending any more: unchanged.
        assert!(keep(&form).unchanged);
    }

    #[test]
    fn keeping_the_rule_zone_waits_for_nothing() {
        // The start moved too: the save waits (H10), and "yes" puts the
        // start back all the same.
        let form = picked_while_off(start_moved());
        let form = through(&form, &rule_on(&form));
        let change = save(&form).clock_change.expect("the save waits");
        assert_eq!(change.wait, Some(ZoneWait::Start));
        assert_eq!(Some(change.ask), ask(Some(BERLIN), Some(TOKYO), false));
        let form = after(&form, &keep(&form));
        assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)));
    }

    #[test]
    fn an_end_on_a_clock_of_its_own_stays_where_the_start_goes_back() {
        // A flight series, Berlin to New York: the end does not follow.
        let mut form = stored(series_row(Some(BERLIN), Some(NEW_YORK)));
        form.instants = held();
        let mut off = situation(&form);
        off.now.rrule = None;
        let form = switched(&form, &switch(&form, &off), &off);
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(TOKYO)));
        let form = through(&form, &rule_on(&form));
        assert!(save(&form).clock_change.is_some());
        let c = keep(&form);
        assert_eq!(c.follower, None);
        assert_eq!(c.moves.end, None);
        let form = after(&form, &c);
        assert_eq!(save(&form), saved(Some(BERLIN), Some(NEW_YORK)));
    }

    #[test]
    fn an_end_on_another_spelling_of_the_rule_zone_goes_back_untouched() {
        // Stored Kyiv to Kiev, one clock, linked (E9): put back, the end is
        // untouched again and written as read, not respelled (3a).
        let mut form = stored(series_row(Some(KYIV), Some(KIEV)));
        form.instants = held();
        let mut off = situation(&form);
        off.now.rrule = None;
        let form = switched(&form, &switch(&form, &off), &off);
        let form = after(&form, &choose(&form, ZoneEdge::Start, Some(TOKYO)));
        let form = through(&form, &rule_on(&form));
        assert!(save(&form).clock_change.is_some());
        let c = keep(&form);
        assert_eq!(c.follower, Some(ZoneEdge::End));
        assert_eq!(
            (c.state.start.chosen.clone(), c.state.end.chosen.clone()),
            (None, None)
        );
        let form = after(&form, &c);
        assert_eq!(save(&form), saved(Some(KYIV), Some(KIEV)));
    }

    #[test]
    fn the_rule_zone_another_calendar_cannot_keep_is_refused_as_a_pick_would_be() {
        // A series that opened all-day took Berlin with its times; a
        // calendar that cannot store Berlin moves its start to none, and the
        // save waits (138a). Saving without the new zone puts Berlin back,
        // chosen, and that calendar cannot keep it (E4, 139a).
        let mut form = stored(EventZoneOpened {
            all_day: true,
            ..series_row(None, None)
        });
        form.instants = held();
        let form = through(&form, &all_day(&form, false));
        assert_eq!(form.state.took_default, picked(Some(BERLIN)));
        let mut to = situation(&form);
        to.calendar = Some(only(&[TOKYO]));
        to.now.calendar_moved = true;
        let form = through(&form, &to);
        let change = save(&form).clock_change.expect("the save waits");
        assert_eq!(change.wait, Some(ZoneWait::Start));
        assert_eq!(change.ask.from_tzid.as_deref(), Some(BERLIN));
        let c = keep(&form);
        assert_eq!(
            c.state.start.chosen,
            Some(PickedZone { tzid: zone(BERLIN) })
        );
        let form = after(&form, &c);
        let saved = save(&form);
        assert_eq!(saved.clock_change, None);
        assert_eq!(
            saved.refusal,
            Some(ZoneSaveRefusal::NotStorable {
                edge: ZoneEdge::Start,
                zone: BERLIN.to_string()
            })
        );
    }

    #[test]
    fn keeping_the_rule_zone_puts_the_tail_back_and_reads_its_instants() {
        // The tail of "Dieses und alle folgenden" keeps its series' zone as
        // the whole series does (K8): the pick that stayed from the whole
        // series goes, and the save writes the zones as read.
        let form = answered_whole_series();
        let form = through(&form, &scope(&form, EditScope::ThisAndFuture));
        assert!(save(&form).clock_change.is_some());
        let c = keep(&form);
        assert!(!c.unchanged);
        assert_eq!(
            (c.state.start.chosen.clone(), c.state.end.chosen.clone()),
            (None, None)
        );
        let form = after(&form, &c);
        assert_eq!(save(&form), saved(Some(BERLIN), Some(BERLIN)));
        assert!(keep(&form).unchanged);
        // A form that settles nothing is unchanged; an instant that is not
        // RFC 3339 answers none.
        let mut new = new_event();
        assert!(keep(&new).unchanged);
        new.instants.start_at = Some("tomorrow".to_string());
        assert_eq!(keep_rule_zone(&new), None);
    }

    #[test]
    fn the_list_marks_unusable_zones_only_where_a_pick_moves_a_series_start() {
        let marks = |form: &EventZoneForm| {
            let v = view(form);
            (v.start.marks_unusable, v.end.marks_unusable)
        };
        // A single never: the core reads it on its zone (H5).
        assert_eq!(marks(&new_event()), (false, false));
        assert_eq!(
            marks(&stored(row(Some(BERLIN), Some(NEW_YORK)))),
            (false, false)
        );
        // A series' start, and its end while the start follows it.
        let mut series = stored(series_row(Some(BERLIN), Some(BERLIN)));
        assert_eq!(marks(&series), (true, true));
        series.state.start.alone = true;
        assert_eq!(marks(&series), (true, false));
        // An end alone, the start following: the end's pick moves the start.
        series.state.start.alone = false;
        series.state.end.alone = true;
        assert_eq!(marks(&series), (true, true));
        // The tail is a series of its own (K8).
        let tail = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::ThisAndFuture,
            true,
        );
        assert_eq!(marks(&tail), (true, true));
        // No picker, no list: all-day, a line to read.
        series.now.all_day = true;
        assert_eq!(marks(&series), (false, false));
        let one = occurrence(
            series_row(Some(BERLIN), Some(BERLIN)),
            EditScope::Occurrence,
            false,
        );
        assert_eq!(marks(&one), (false, false));
    }
}

#[cfg(test)]
mod into_calendar {
    //! A row going into a calendar outside an editor (3.3): the editor's
    //! rule for a move, by the row it would write.

    use super::*;

    const BERLIN: &str = "Europe/Berlin";
    const NEW_YORK: &str = "America/New_York";

    fn row(tzid: Option<&str>, end_tzid: Option<&str>) -> EventZoneOpened {
        EventZoneOpened {
            tzid: tzid.map(str::to_string),
            end_tzid: end_tzid.map(str::to_string),
            ..EventZoneOpened::default()
        }
    }

    fn series(tzid: Option<&str>, end_tzid: Option<&str>) -> EventZoneOpened {
        EventZoneOpened {
            recurrence: Some(OpenedRule {
                rrule: "FREQ=WEEKLY".to_string(),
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

    /// A calendar that keeps no end of its own (the iPhone's, T4).
    fn no_end() -> EventZoneCalendar {
        EventZoneCalendar {
            end_zone: false,
            ..EventZoneCalendar::default()
        }
    }

    fn into(row: &EventZoneOpened, calendar: &EventZoneCalendar) -> SavedZones {
        zones_into_calendar(row, Some(calendar)).expect("a row without instants is answered")
    }

    fn zones(saved: &SavedZones) -> (Option<&str>, Option<&str>) {
        (saved.tzid.as_deref(), saved.end_tzid.as_deref())
    }

    #[test]
    fn a_zone_the_list_lacks_is_refused_at_the_start_first() {
        let saved = into(&row(Some(NEW_YORK), Some(NEW_YORK)), &only(&[BERLIN]));
        assert_eq!(zones(&saved), (Some(NEW_YORK), Some(NEW_YORK)));
        assert_eq!(
            saved.refusal,
            Some(ZoneSaveRefusal::NotStorable {
                edge: ZoneEdge::Start,
                zone: NEW_YORK.to_string(),
            })
        );
        let saved = into(&row(Some(BERLIN), Some(NEW_YORK)), &only(&[BERLIN]));
        assert_eq!(
            saved.refusal,
            Some(ZoneSaveRefusal::NotStorable {
                edge: ZoneEdge::End,
                zone: NEW_YORK.to_string(),
            })
        );
    }

    #[test]
    fn a_listed_clock_fits_in_any_spelling_and_is_written_as_read() {
        // Kiev is Kyiv's old name: one clock, compared canonically (3a).
        let saved = into(
            &row(Some("Europe/Kiev"), Some("Europe/Kiev")),
            &only(&["Europe/Kyiv"]),
        );
        assert_eq!(zones(&saved), (Some("Europe/Kiev"), Some("Europe/Kiev")));
        assert_eq!(saved.refusal, None);
    }

    #[test]
    fn no_zone_utc_and_a_name_tzdata_does_not_know_always_fit() {
        for (tzid, end) in [
            (None, None),
            (Some("UTC"), Some("UTC")),
            (Some("Etc/UTC"), None),
            (Some("Mars/Olympus"), Some("Mars/Olympus")),
        ] {
            let saved = into(&row(tzid, end), &only(&[BERLIN]));
            assert_eq!(zones(&saved), (tzid, end), "{tzid:?} {end:?}");
            assert_eq!(saved.refusal, None, "{tzid:?} {end:?}");
        }
    }

    #[test]
    fn two_clocks_where_the_calendar_keeps_no_end_are_refused() {
        let saved = into(&row(Some(BERLIN), Some(NEW_YORK)), &no_end());
        assert_eq!(saved.refusal, Some(ZoneSaveRefusal::EndZone));
        // A zone beside none is two clocks; Kiev beside Kyiv is one.
        let saved = into(&row(Some(BERLIN), None), &no_end());
        assert_eq!(saved.refusal, Some(ZoneSaveRefusal::EndZone));
        let saved = into(&row(Some("Europe/Kiev"), Some("Europe/Kyiv")), &no_end());
        assert_eq!(saved.refusal, None);
        assert_eq!(
            into(&row(Some(BERLIN), Some(BERLIN)), &no_end()).refusal,
            None
        );
    }

    #[test]
    fn a_calendar_without_zones_takes_a_timed_row_without_them_k7() {
        let none = EventZoneCalendar {
            time_zones: CalendarZones::NoZone,
            ..EventZoneCalendar::default()
        };
        for opened in [
            row(Some(NEW_YORK), Some(BERLIN)),
            series(Some(NEW_YORK), None),
        ] {
            let saved = into(&opened, &none);
            assert_eq!(zones(&saved), (None, None));
            assert_eq!(saved.refusal, None);
            assert_eq!(saved.clock_change, None);
        }
    }

    #[test]
    fn an_all_day_row_keeps_its_zones_and_is_never_refused() {
        let all_day = EventZoneOpened {
            all_day: true,
            ..row(Some(NEW_YORK), Some(NEW_YORK))
        };
        for calendar in [only(&[BERLIN]), no_end()] {
            let saved = into(&all_day, &calendar);
            assert_eq!(zones(&saved), (Some(NEW_YORK), Some(NEW_YORK)));
            assert_eq!(saved.refusal, None);
        }
    }

    #[test]
    fn a_series_is_judged_by_the_zones_of_its_head_and_settles_nothing() {
        let saved = into(&series(Some(NEW_YORK), Some(NEW_YORK)), &only(&[BERLIN]));
        assert_eq!(
            saved.refusal,
            Some(ZoneSaveRefusal::NotStorable {
                edge: ZoneEdge::Start,
                zone: NEW_YORK.to_string(),
            })
        );
        assert_eq!(saved.clock_change, None);
        let saved = into(
            &series(Some(BERLIN), Some(NEW_YORK)),
            &EventZoneCalendar::default(),
        );
        assert_eq!(zones(&saved), (Some(BERLIN), Some(NEW_YORK)));
        assert_eq!(saved.refusal, None);
        assert_eq!(saved.clock_change, None);
        // A series without a zone stays without.
        let saved = into(&series(None, None), &EventZoneCalendar::default());
        assert_eq!(zones(&saved), (None, None));
    }

    #[test]
    fn a_marked_row_goes_as_a_single_with_the_zones_it_carries() {
        let marked = |tzid, end| EventZoneOpened {
            zones_read_only: true,
            ..row(tzid, end)
        };
        let saved = into(
            &marked(Some(NEW_YORK), Some(NEW_YORK)),
            &EventZoneCalendar::default(),
        );
        assert_eq!(zones(&saved), (Some(NEW_YORK), Some(NEW_YORK)));
        assert_eq!(saved.refusal, None);
        let saved = into(&marked(Some(NEW_YORK), Some(NEW_YORK)), &only(&[BERLIN]));
        assert!(matches!(
            saved.refusal,
            Some(ZoneSaveRefusal::NotStorable { .. })
        ));
        // Microsoft 365 marks a row without zones: it stays without.
        let saved = into(&marked(None, None), &only(&[BERLIN]));
        assert_eq!(zones(&saved), (None, None));
        assert_eq!(saved.refusal, None);
    }

    #[test]
    fn a_zone_goes_as_carried_where_the_calendar_cannot_take_one_away() {
        // A row going into another calendar takes its zones along, whether
        // that calendar can clear a zone or not. H3 (keeping a zone the own
        // calendar cannot clear) cannot be reached here: the question takes
        // the row's zones as the form's, so no zone is ever cleared. The test
        // pins the answer, not H3.
        let keeps = EventZoneCalendar {
            clears_zone: false,
            ..EventZoneCalendar::default()
        };
        let saved = into(&row(Some(NEW_YORK), Some(NEW_YORK)), &keeps);
        assert_eq!(zones(&saved), (Some(NEW_YORK), Some(NEW_YORK)));
        assert_eq!(saved.refusal, None);
        // A calendar not known reads every default.
        let saved =
            zones_into_calendar(&row(Some(NEW_YORK), Some(NEW_YORK)), None).expect("answered");
        assert_eq!(saved.refusal, None);
    }
}

#[cfg(test)]
mod contract {
    //! The shared fixture.

    use super::*;
    use serde_json::Value;

    fn fixture() -> Value {
        let text = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/eventZoneForm.json"
        ));
        serde_json::from_str(text).expect("the fixture parses")
    }

    #[test]
    fn every_row_gives_its_answer() {
        let doc = fixture();
        let rows = doc["rows"].as_array().expect("rows");
        // Anti-silence: the rows the rules turn on, by name.
        for needed in [
            "open-kiev-beside-kyiv-is-linked",
            "view-a-series-on-a-zone-the-device-refuses-stands-on-utc-at-both-edges",
            "view-a-new-series-in-a-calendar-without-the-device-zone-asks-22a",
            "view-a-stored-series-waits-for-its-moved-start",
            "save-a-moved-tail-the-calendar-cannot-keep-is-refused",
            "save-an-end-zone-comes-before-a-zone-taken-away",
            "spell-kiev-stays-kiev-where-the-device-refuses-kyiv",
            "choose-at-the-end-of-a-linked-stored-series-asks",
            "choose-no-zone-where-a-stored-zone-would-go-answers-null",
            "switch-the-whole-series-after-an-occurrence-pick-goes-through",
            "save-after-a-switch-asks-the-series-clock-change",
            "keep-rule-zone-puts-the-start-back-untouched",
            "choose-no-zone-where-the-linked-end-would-lose-its-zone-answers-null",
            "save-after-a-switch-waits-and-names-the-rule-zone",
            "view-a-separated-series-end-marks-no-unusable-zone",
            "view-a-form-only-shown-names-why-it-is-read",
            "view-the-tail-has-pickers-as-a-series-of-its-own",
            "choose-at-the-tail-asks-from-the-series-zone",
            "save-the-tail-after-a-switch-asks-the-clock-change",
            "view-a-tail-whose-start-moved-waits",
            "keep-rule-zone-at-the-tail-puts-the-start-back",
            "switch-from-the-tail-to-one-occurrence-drops-its-answer",
            "save-a-pick-at-the-tail-the-calendar-cannot-keep-is-refused",
            "view-an-occurrence-without-occurrence-zone-reads-its-zone",
            "view-an-occurrence-with-occurrence-zone-has-pickers",
            "switch-from-the-whole-series-to-its-tail-drops-the-answer",
            "an-instant-that-is-not-rfc-3339-answers-null",
            "into-calendar-a-zone-the-list-lacks-is-refused",
            "into-calendar-without-zones-takes-none-k7",
            "onto-copy-a-single-takes-both-zones",
            "onto-copy-only-the-end-travels",
            "onto-copy-a-series-whose-start-zone-changed-leaves-its-end-to-the-zone-carry",
            "onto-copy-a-linked-end-goes-with-its-start",
            "onto-copy-a-start-already-there-leaves-its-linked-end",
            "onto-copy-an-end-of-its-own-stays-where-only-the-start-changed",
            "onto-copy-a-linked-end-follows-where-the-calendar-keeps-no-end",
            "onto-copy-a-single-copy-of-a-new-series-is-refused-k4",
            "onto-copy-a-name-tzdata-does-not-know-is-on-no-clock",
            "onto-copy-a-series-copy-of-a-single-is-refused-k4",
            "onto-copy-a-copy-turning-timed-takes-both-zones-t10",
            "onto-copy-two-clocks-where-the-calendar-keeps-no-end",
            "onto-copy-a-zone-taken-away-where-the-calendar-cannot",
            "onto-copy-a-calendar-without-zones-says-nothing-k7",
            "onto-copy-an-occurrence-in-place-takes-its-zones-k5",
            "onto-copy-an-occurrence-carved-out-is-refused-k9",
            "onto-copy-an-exchange-override-in-place-is-refused-e11",
            "onto-copy-an-occurrence-in-a-calendar-without-zones-says-nothing-k7",
            "onto-copy-an-occurrence-turning-timed-without-occurrence-zone-gets-none",
            "onto-copy-an-occurrence-end-the-calendar-cannot-store",
            "onto-copy-a-single-turning-timed-takes-a-new-events-zone-k12",
            "onto-copy-a-series-turning-timed-the-calendar-refuses-stays-all-day-k12",
            "onto-copy-a-carved-out-occurrence-turning-timed-takes-a-new-events-zone-k12",
            "onto-copy-an-occurrence-carrying-its-series-rule-is-a-single",
            "onto-copy-an-occurrence-already-on-the-zones-says-nothing",
            "onto-copy-an-occurrence-in-place-turning-timed-its-calendar-refuses-k12",
            "onto-copy-a-single-turning-timed-with-a-series-takes-a-new-events-zone-k4-k12",
        ] {
            assert!(
                rows.iter().any(|r| r["name"] == needed),
                "fixture lost {needed}"
            );
        }
        // Every op is asked at least once.
        for op in [
            "open",
            "view",
            "save",
            "deviceDefault",
            "spell",
            "choose",
            "switch",
            "keepRuleZone",
            "intoCalendar",
            "ontoCopy",
        ] {
            assert!(
                rows.iter().any(|r| r["question"]["op"] == op),
                "no row asks {op}"
            );
        }
        for row in rows {
            let answer =
                event_zone_form_json(&row["question"].to_string()).expect("the question reads");
            let answer: Value = serde_json::from_str(&answer).expect("the answer is JSON");
            assert_eq!(answer, row["expect"], "{}", row["name"]);
        }
    }
}
