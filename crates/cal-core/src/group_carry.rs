//! Carrying a change to the other copies (`DESIGN-event-groups.md`, Stufe 2).
//!
//! A group says several events mean the same appointment. When the appointment
//! moves, all of them have to move — that is the second thing groups are for,
//! after not being read out four times. Doing it by hand is what the feature
//! exists to end: whoever forgets a copy has calendars that contradict each
//! other and finds out when somebody turns up at the wrong time.
//!
//! Two things are deliberately narrow.
//!
//! WHICH FIELDS travel: what the appointment IS (title, when, where, what it
//! says), and nothing that is a property of the copy. Reminders above all — the
//! private copy usually exists precisely because it has a reminder the work one
//! does not, and carrying those across would delete the reason for the copy.
//! Colour, calendar and attendees are per-copy for the same kind of reason.
//!
//! WHICH MEMBERS travel: only those Aperio may write. A colleague's calendar is
//! read-only, and the design is explicit that "carry to all" must SAY which
//! members it could not do rather than skip them quietly — otherwise it
//! produces exactly the contradiction it set out to prevent.
//!
//! # What this answers with
//!
//! FIELD VALUES, not rows. A caller's own row carries far more than the
//! fields here — its reminders, its colour, its calendar — and the core has no
//! business knowing about them. So the row-shaped rules answer with the
//! fields to write, and the caller lays them over what it already holds. That
//! is also what keeps a copy's reminder, the reason it exists, untouched.
//!
//! An event's ZONES are named here and never written. A copy takes them
//! through its own verdict, or not at all: a series copy, where the series'
//! start changed, at both edges with its rule and times
//! (`crate::group_zone_carry`, stage 13 of DESIGN-series-time-zone.md),
//! every other edge as the copy's own editor would take a pick
//! (`crate::zones_onto_copy`, DESIGN-event-time-zone.md, E12, E7, K4).

use serde::{Deserialize, Serialize};

use crate::named_clock;

/// The fields a change is carried in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CarryableFields {
    pub title: String,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub location: Option<String>,
    pub description: Option<String>,
    /// The zones of a timed event, a single or a series (E12, E7; for a
    /// series since stage 13, 143a); absent for an all-day one. A change of
    /// them is named, never copied: each copy is asked how it takes them
    /// (`cal_core::zone_carry`, `cal_core::zones_onto_copy`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub zone: Option<CarriedZone>,
}

/// The zones of a timed event, as [`CarryableFields::zone`] carries them:
/// the names it stores at each edge, read as the readers give them (an end
/// without its own zone on the start's, [`crate::read_edge_zones`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CarriedZone {
    /// The start's zone; `None` for none (a series: UTC).
    pub tzid: Option<String>,
    /// The end's zone; `None` for none (a series: UTC).
    pub end_tzid: Option<String>,
}

/// One of the fields that travel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum CarryField {
    /// The start's zone (143a, E12): first, so the offer names the zones
    /// first ("Zeitzone: New York, Titel").
    StartZone,
    /// The end's zone, its own value (E7).
    EndZone,
    Title,
    Start,
    End,
    AllDay,
    Location,
    Description,
}

/// The order they are reported in, which is the order they are declared in.
const CARRIED: [CarryField; 8] = [
    CarryField::StartZone,
    CarryField::EndZone,
    CarryField::Title,
    CarryField::Start,
    CarryField::End,
    CarryField::AllDay,
    CarryField::Location,
    CarryField::Description,
];

/// Why a copy does not get a zone: a series' start
/// (`cal_core::zone_carry`) or any other edge's
/// ([`crate::zones_onto_copy`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ZoneCarryRefusal {
    /// It has no rule there, and the changed event is a series: the zone
    /// does not apply to it (K4).
    NotASeries,
    /// It is a series there, and the changed event is not (K4).
    ASeries,
    /// It is all-day there.
    AllDay,
    /// The reader holds it as an occurrence of a series it does not read
    /// (`zones_read_only`, H4): its zones are only read.
    ZonesReadOnly,
    /// Its occurrence is carved out of its series, whose calendar keeps no
    /// changed occurrence inside it: the event put in its place stands on
    /// the series' zones there (K9, E6), or on a new event's where it turns
    /// timed (K12).
    CarvedOut,
    /// Its occurrence stays inside its series, whose calendar keeps it on the
    /// series' zone (E11).
    OccurrenceZone,
    /// Its calendar cannot store the changed event's new start zone (E4).
    ZoneNotStorable,
    /// Its calendar cannot store the changed event's new end zone (E4).
    EndZoneNotStorable,
    /// Its calendar keeps no end zone of its own, and the copy would stand
    /// on two clocks (T4).
    EndZone,
    /// Its calendar cannot take a zone away, and the copy would lose one
    /// (H3).
    KeepsZone,
    /// Its occurrences are not on the series' days.
    OffPattern,
    /// Its rule cannot move by its shift; `rule` says why.
    RuleCannotMove,
}

/// One member of the group, as the caller knows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CarryTarget {
    pub calendar_id: String,
    pub event_id: String,
    /// The name to show when reporting what happened to it.
    pub title: String,
    /// Whether Aperio may write to the calendar it lives in.
    pub writable: bool,
}

/// What carrying would do, decided before anything is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CarryPlan {
    /// The fields that actually differ from the saved event.
    pub changed: Vec<CarryField>,
    /// Members Aperio can and will write.
    pub targets: Vec<CarryTarget>,
    /// Members it must leave alone, and the user has to be told about.
    pub skipped: Vec<CarryTarget>,
    /// Whether the plan is worth asking the user about at all: something
    /// changed and some copy can be written, or a zone changed and some copy
    /// exists — a zone change names its read-only copies even where none can
    /// be written (stage 13).
    ///
    /// Part of the plan rather than a separate call: it is two comparisons, and
    /// crossing a door for them would be silly — but writing them out on the
    /// other side would be a twin, which is the thing this whole move is
    /// against.
    pub worth_carrying: bool,
}

/// Treat empty and absent as the same thing.
///
/// Providers disagree about which they return for a field the user never filled
/// in, and a change from absent to empty is not a change anybody made.
fn norm(value: Option<&str>) -> Option<&str> {
    match value {
        None | Some("") => None,
        some => some,
    }
}

fn millis(iso: &str) -> Option<i64> {
    iso.parse::<chrono::DateTime<chrono::Utc>>()
        .ok()
        .map(|at| at.timestamp_millis())
}

/// The same comparison, for the two fields that are INSTANTS.
///
/// The editor rebuilds start and end through its own ISO formatter, which is
/// not the spelling the backend sent. Compared as strings, every save looked
/// like it had moved the appointment — so a reminder-only edit asked to carry,
/// and carrying rewrote start and end onto every copy.
fn same_instant(a: &str, b: &str) -> bool {
    match (millis(a), millis(b)) {
        (Some(a), Some(b)) => a == b,
        _ => norm(Some(a)) == norm(Some(b)),
    }
}

fn field_of(fields: &CarryableFields, field: CarryField) -> Option<&str> {
    match field {
        CarryField::Title => Some(fields.title.as_str()),
        CarryField::Start => Some(fields.start.as_str()),
        CarryField::End => Some(fields.end.as_str()),
        CarryField::StartZone | CarryField::EndZone | CarryField::AllDay => None,
        CarryField::Location => fields.location.as_deref(),
        CarryField::Description => fields.description.as_deref(),
    }
}

/// Whether an edge's zone names another clock after than before, compared
/// canonically ([`named_clock`]): none, every UTC name and a name tzdata
/// does not know are one, an alias is its zone. Only between two timed
/// sides: turning all-day on or off leaves one side without zones, and that
/// is no zone change (the other fields still are).
fn zone_differs(
    before: &CarryableFields,
    after: &CarryableFields,
    edge: fn(&CarriedZone) -> Option<&str>,
) -> bool {
    match (&before.zone, &after.zone) {
        (Some(before), Some(after)) => named_clock(edge(before)) != named_clock(edge(after)),
        _ => false,
    }
}

fn differs(before: &CarryableFields, after: &CarryableFields, field: CarryField) -> bool {
    match field {
        CarryField::StartZone => zone_differs(before, after, |zone| zone.tzid.as_deref()),
        CarryField::EndZone => zone_differs(before, after, |zone| zone.end_tzid.as_deref()),
        CarryField::Start => !same_instant(&before.start, &after.start),
        CarryField::End => !same_instant(&before.end, &after.end),
        CarryField::AllDay => before.all_day != after.all_day,
        other => norm(field_of(before, other)) != norm(field_of(after, other)),
    }
}

/// What carrying this edit to the group's other copies would do.
///
/// Decided from the data, before the question is even asked: with nothing
/// changed there is nothing to carry and no reason to ask, and with every other
/// member read-only the honest answer is "this cannot be carried" rather than a
/// dialog that does nothing. A change of a zone is the exception (stage 13,
/// E12): it is worth offering while any other copy exists, so the copies
/// that cannot take it — read-only ones included — are named.
///
/// `members` is the group's membership, already annotated by the caller with the
/// name to show and whether Aperio may write there — two things only a surface
/// knows. The `anchor` is the copy that was edited, and is excluded, having been
/// saved already.
pub fn plan_carry(
    members: &[CarryTarget],
    anchor: (&str, &str),
    before: &CarryableFields,
    after: &CarryableFields,
) -> CarryPlan {
    let changed = CARRIED
        .into_iter()
        .filter(|&field| differs(before, after, field))
        .collect();
    let mut targets = Vec::new();
    let mut skipped = Vec::new();
    for member in members {
        if (member.calendar_id.as_str(), member.event_id.as_str()) == anchor {
            continue;
        }
        if member.writable {
            targets.push(member.clone());
        } else {
            skipped.push(member.clone());
        }
    }
    let changed: Vec<CarryField> = changed;
    let zone_changed =
        changed.contains(&CarryField::StartZone) || changed.contains(&CarryField::EndZone);
    let worth_carrying =
        !changed.is_empty() && (!targets.is_empty() || (zone_changed && !skipped.is_empty()));
    CarryPlan {
        changed,
        targets,
        skipped,
        worth_carrying,
    }
}

/// Apply the carried fields onto one member's own current values.
///
/// A member keeps everything else it has — its calendar, its colour, and above
/// all its reminders. Only what the appointment IS travels. Its zones are
/// never copied: a copy takes them through its own verdict, or not at all
/// (`cal_core::zone_carry`, `cal_core::zones_onto_copy`).
pub fn carry_onto(
    member: &CarryableFields,
    after: &CarryableFields,
    changed: &[CarryField],
) -> CarryableFields {
    let mut next = member.clone();
    for &field in changed {
        match field {
            CarryField::StartZone | CarryField::EndZone => {}
            CarryField::Title => next.title = after.title.clone(),
            CarryField::Start => next.start = after.start.clone(),
            CarryField::End => next.end = after.end.clone(),
            CarryField::AllDay => next.all_day = after.all_day,
            CarryField::Location => next.location = after.location.clone(),
            CarryField::Description => next.description = after.description.clone(),
        }
    }
    next
}

/// Format an instant the way every caller's rows are spelled.
fn iso(ms: i64) -> Option<String> {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms)
        .map(|at| at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
}

/// The fields a carried OCCURRENCE edit writes on a member's occurrence.
///
/// An occurrence edit changes one occurrence: it is written inside the
/// series where its calendar keeps a changed occurrence, or carved out, an
/// EXDATE on the series and a single event in its place (79b, K9;
/// `occurrenceCarryFor` in `shared` decides which, for the carry dialogs from
/// step 3.9 on; until then they carve out every copy). Either way the row
/// written is NOT the anchor's — it is the
/// member's own occurrence with the carried fields laid over it. So a private
/// copy keeps its own reminder, its own colour and its own calendar; what
/// travels is what the appointment IS.
///
/// `master` is the row the occurrence is read from: the member's series, or
/// the row its provider keeps for an occurrence changed before; `occurrence_iso`
/// where that occurrence starts (the paired slot, or that row's own start).
///
/// Start and end come from the member's own occurrence unless the edit MOVED it:
/// a title-only edit must not drag the copy to the master's start, and a moved
/// occurrence must land where the user put it. The copies are aligned by the
/// premise of the group, so the anchor's new instants are the right ones
/// (`occurrenceCarryFor` hands both edges where either changed: one edge laid
/// on a copy at its own hour could end before it starts). A copy's occurrence
/// of the other kind, all-day against a time of day, goes to the day the
/// changed one now stands on instead (`onDayNamedBy` in `shared`: the
/// device's calendar days, which pair the two kinds).
///
/// `None` when the occurrence instant cannot be read. See
/// [`future_carry_fields`] for why that is an answer rather than a panic.
pub fn occurrence_carry_fields(
    master: &CarryableFields,
    occurrence_iso: &str,
    after: &CarryableFields,
    changed: &[CarryField],
) -> Option<CarryableFields> {
    let occurrence_ms = millis(occurrence_iso)?;
    let duration = match (millis(&master.start), millis(&master.end)) {
        (Some(start), Some(end)) => (end - start).max(0),
        _ => 0,
    };
    let row = CarryableFields {
        start: occurrence_iso.to_string(),
        end: iso(occurrence_ms + duration)?,
        ..master.clone()
    };
    Some(carry_onto(&row, after, changed))
}

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// How many whole days a shift of `ms` is, rounding a tie towards the FUTURE.
///
/// This is JavaScript's `Math.round`, which is NOT Rust's. Both round to the
/// nearest whole number; they break a tie differently. `Math.round` goes
/// towards +∞ — `-0.5` is `-0` — while `f64::round` goes away from zero, so
/// `-0.5` is `-1`. For an all-day copy that is a whole day: an anchor moved
/// back by exactly twelve hours must not move the copy at all, and `f64::round`
/// would move it a day.
///
/// Done in INTEGERS, and that is not only tidiness. Adding half a day and
/// dividing with a floor is exactly `Math.round`'s tie rule, it is exact where
/// a float divide is approximate — and the float version compiled to
/// `i64.trunc_sat_f64_s`, a WebAssembly instruction from a feature `wasm-opt`
/// is not run with here, so the desktop's module would not build at all.
///
/// `div_euclid` is floor division for a positive divisor, which `/` is not:
/// `/` truncates towards zero, and that would break the tie the other way for
/// every backward move.
///
/// Pinned by `src/state/groupCarry.test.ts`, whose expectations were measured
/// from the TypeScript this replaces.
fn whole_days(ms: i64) -> i64 {
    (ms + DAY_MS / 2).div_euclid(DAY_MS)
}

/// The fields of the row a carried "this and all following" edit creates.
///
/// Unlike [`occurrence_carry_fields`] this one carries the MOVE, not the
/// instant. The two scopes differ exactly there: an occurrence edit lands on one
/// instant that every copy shares, while "and all following" cuts each copy at
/// ITS own next occurrence — which need not be the anchor's, because a copy may
/// run to a different pattern, or have that one occurrence deleted.
///
/// Writing the anchor's new instant onto such a copy was wrong twice over: the
/// head was truncated before the copy's own occurrence while the tail began at
/// the anchor's, so the two halves did not meet — the copy lost a real
/// appointment, gained one on a day it never had, and every occurrence after it
/// fell out of phase. So what travels is the SHIFT the user made (start moved by
/// so much, duration is now so long), applied to the copy's own cut point.
///
/// Two deliberate narrowings:
///   - an ALL-DAY copy moves in whole days, whatever the anchor's shift was to
///     the minute; a start that is not local midnight is not an all-day event;
///   - the anchor's new DURATION is adopted only when both agree about being
///     all-day, so an hour-long edit cannot shrink an all-day copy to an hour.
///
/// The duration is always derived, never an instant taken from the anchor: an
/// end lifted verbatim onto a copy cut at a different point could precede its
/// own start, which no provider will accept and some will accept and mangle.
///
/// One exception: an edit that turned the anchor all-day or gave it times of
/// day (`AllDay`). From midnight to an hour, or back, is no move a copy could
/// repeat, and its own length was a day's or an hour's: an all-day copy
/// turning timed with it would start at midnight and last a day. The copy
/// takes the anchor's new instants, both, as many whole days from them as
/// its cut is from where the anchor stood (step 3.8c of
/// DESIGN-event-time-zone.md). Both come from one row, so the end cannot
/// precede the start.
///
/// # `None` means "this copy could not be carried"
///
/// A cut point that cannot be read has no answer, and inventing one would put a
/// row at an instant nobody chose. The TypeScript this replaces THREW here —
/// `new Date(NaN).toISOString()` raises — which abandoned the rest of the carry
/// mid-loop rather than reporting the one copy. The caller already has the right
/// shape for this: it keeps a list of members it could not write and reports
/// them, because a copy that silently kept its old shape is the contradiction
/// the group exists to prevent.
pub fn future_carry_fields(
    master: &CarryableFields,
    anchor_iso: &str,
    before: &CarryableFields,
    after: &CarryableFields,
    changed: &[CarryField],
) -> Option<CarryableFields> {
    let anchor_ms = millis(anchor_iso)?;
    // Everything else travels as it does everywhere else; start and end are
    // decided here and must not be overwritten with the anchor's instants,
    // and a zone is never copied.
    let rest: Vec<CarryField> = changed
        .iter()
        .copied()
        .filter(|&f| {
            !matches!(
                f,
                CarryField::StartZone | CarryField::EndZone | CarryField::Start | CarryField::End
            )
        })
        .collect();
    if changed.contains(&CarryField::AllDay) && before.all_day != after.all_day {
        let days = millis(&before.start).map_or(0, |stood| whole_days(anchor_ms - stood));
        let start = millis(&after.start)? + days * DAY_MS;
        let end = millis(&after.end)? + days * DAY_MS;
        let row = CarryableFields {
            start: iso(start)?,
            end: iso(end.max(start))?,
            ..master.clone()
        };
        return Some(carry_onto(&row, after, &rest));
    }
    let own_duration = match (millis(&master.start), millis(&master.end)) {
        (Some(start), Some(end)) => (end - start).max(0),
        _ => 0,
    };
    let moved_by = if changed.contains(&CarryField::Start) {
        match (millis(&after.start), millis(&before.start)) {
            (Some(a), Some(b)) => a - b,
            _ => 0,
        }
    } else {
        0
    };
    let shift = if master.all_day {
        whole_days(moved_by) * DAY_MS
    } else {
        moved_by
    };
    let same_kind = master.all_day == after.all_day;
    let duration = if changed.contains(&CarryField::End) && same_kind {
        match (millis(&after.end), millis(&after.start)) {
            (Some(end), Some(start)) => (end - start).max(0),
            _ => own_duration,
        }
    } else {
        own_duration
    };
    let start = anchor_ms + shift;
    let row = CarryableFields {
        start: iso(start)?,
        end: iso(start + duration)?,
        ..master.clone()
    };
    Some(carry_onto(&row, after, &rest))
}

/// Everything [`plan_carry`] needs, in one JSON value.
#[derive(Debug, Clone, Deserialize)]
pub struct PlanCarryInput {
    /// The group's membership, annotated with what only a surface knows.
    pub members: Vec<CarryTarget>,
    pub anchor_calendar_id: String,
    pub anchor_event_id: String,
    pub before: CarryableFields,
    pub after: CarryableFields,
}

/// Everything the two row-shaped rules need, in one JSON value.
#[derive(Debug, Clone, Deserialize)]
pub struct CarryRowInput {
    /// The member's own current values.
    pub master: CarryableFields,
    /// The instant this copy is cut at, or the occurrence being replaced.
    pub at: String,
    pub before: CarryableFields,
    pub after: CarryableFields,
    pub changed: Vec<CarryField>,
}

/// Plan from JSON, and answer with JSON.
pub fn plan_carry_json(input_json: &str) -> Result<String, serde_json::Error> {
    let input: PlanCarryInput = serde_json::from_str(input_json)?;
    let plan = plan_carry(
        &input.members,
        (&input.anchor_calendar_id, &input.anchor_event_id),
        &input.before,
        &input.after,
    );
    serde_json::to_string(&plan)
}

/// The occurrence row's fields, from JSON. `"null"` when the instant cannot be
/// read, which means this copy could not be carried.
pub fn occurrence_carry_fields_json(input_json: &str) -> Result<String, serde_json::Error> {
    let input: CarryRowInput = serde_json::from_str(input_json)?;
    let fields = occurrence_carry_fields(&input.master, &input.at, &input.after, &input.changed);
    serde_json::to_string(&fields)
}

/// The "and all following" row's fields, from JSON. `"null"` when the cut point
/// cannot be read.
pub fn future_carry_fields_json(input_json: &str) -> Result<String, serde_json::Error> {
    let input: CarryRowInput = serde_json::from_str(input_json)?;
    let fields = future_carry_fields(
        &input.master,
        &input.at,
        &input.before,
        &input.after,
        &input.changed,
    );
    serde_json::to_string(&fields)
}

/// Lay the carried fields onto a member's own values, from JSON.
pub fn carry_onto_json(input_json: &str) -> Result<String, serde_json::Error> {
    let input: CarryRowInput = serde_json::from_str(input_json)?;
    serde_json::to_string(&carry_onto(&input.master, &input.after, &input.changed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(start: &str, end: &str) -> CarryableFields {
        CarryableFields {
            title: "Wochenplanung".into(),
            start: start.into(),
            end: end.into(),
            all_day: false,
            location: None,
            description: None,
            zone: None,
        }
    }

    fn base() -> CarryableFields {
        fields("2026-08-10T08:00:00Z", "2026-08-10T09:00:00Z")
    }

    /// A timed event with `tzid` at its start and `end_tzid` at its end, as
    /// a surface hands it.
    fn on_zones(tzid: Option<&str>, end_tzid: Option<&str>) -> CarryableFields {
        CarryableFields {
            zone: Some(CarriedZone {
                tzid: tzid.map(str::to_string),
                end_tzid: end_tzid.map(str::to_string),
            }),
            ..base()
        }
    }

    /// A timed event on one zone at both edges.
    fn on_zone(tzid: Option<&str>) -> CarryableFields {
        on_zones(tzid, tzid)
    }

    const BOTH_ZONES: [CarryField; 2] = [CarryField::StartZone, CarryField::EndZone];

    // ── the zones of an event (stage 13, 143a; E12, E7) ──────────────────

    /// A save that changed only the zone is still a change worth offering:
    /// the copies are told, and asked. Both edges on the new zone name both.
    #[test]
    fn a_zone_only_change_is_worth_offering() {
        let plan = plan_carry(
            &members(),
            ("work", "ev-a"),
            &on_zone(None),
            &on_zone(Some("Europe/Berlin")),
        );
        assert_eq!(plan.changed, BOTH_ZONES.to_vec());
        assert!(plan.worth_carrying);
    }

    /// Each edge is its own value (E7): only the end changed names only the
    /// end, only the start only the start; an end losing its zone is a
    /// change, as a single gaining one is.
    #[test]
    fn each_edge_is_its_own_change() {
        for (before, after, changed) in [
            (
                on_zone(Some("Europe/Berlin")),
                on_zones(Some("Europe/Berlin"), Some("Europe/London")),
                vec![CarryField::EndZone],
            ),
            (
                on_zones(Some("Europe/Berlin"), Some("Europe/London")),
                on_zones(Some("America/New_York"), Some("Europe/London")),
                vec![CarryField::StartZone],
            ),
            (
                on_zones(Some("Europe/Berlin"), Some("Europe/London")),
                on_zones(Some("Europe/Berlin"), None),
                vec![CarryField::EndZone],
            ),
            (
                on_zone(None),
                on_zone(Some("Asia/Tokyo")),
                BOTH_ZONES.to_vec(),
            ),
        ] {
            let plan = plan_carry(&members(), ("work", "ev-a"), &before, &after);
            assert_eq!(plan.changed, changed, "{before:?} -> {after:?}");
            assert!(plan.worth_carrying);
        }
    }

    /// One zone under two names is no change: an alias and its zone, and
    /// every UTC name and none, at either edge.
    #[test]
    fn one_zone_by_two_names_is_no_change() {
        for (before, after) in [
            (Some("Asia/Calcutta"), Some("Asia/Kolkata")),
            (Some("UTC"), Some("Etc/UTC")),
            (Some("Etc/UTC"), None),
            (None, Some("UTC")),
            (Some("europe/berlin"), Some("Europe/Berlin")),
        ] {
            let plan = plan_carry(
                &members(),
                ("work", "ev-a"),
                &on_zone(before),
                &on_zone(after),
            );
            assert!(plan.changed.is_empty(), "{before:?} -> {after:?}");
            assert!(!plan.worth_carrying, "{before:?} -> {after:?}");
        }
        let plan = plan_carry(
            &members(),
            ("work", "ev-a"),
            &on_zones(Some("Europe/Berlin"), Some("Europe/Kiev")),
            &on_zones(Some("Europe/Berlin"), Some("Europe/Kyiv")),
        );
        assert!(plan.changed.is_empty());
    }

    /// A zone change names the copies that cannot take it, read-only ones
    /// too, even where no copy can be written; with no other copy at all
    /// there is nobody to name.
    #[test]
    fn a_zone_change_with_every_copy_read_only_is_worth_offering() {
        let read_only = vec![
            member("work", "ev-a", true),
            member("private", "ev-b", false),
            member("colleague", "ev-c", false),
        ];
        let plan = plan_carry(
            &read_only,
            ("work", "ev-a"),
            &on_zone(None),
            &on_zone(Some("America/New_York")),
        );
        assert!(plan.targets.is_empty());
        assert_eq!(plan.skipped.len(), 2);
        assert!(plan.worth_carrying);

        let alone = vec![member("work", "ev-a", true)];
        let plan = plan_carry(
            &alone,
            ("work", "ev-a"),
            &on_zone(None),
            &on_zone(Some("America/New_York")),
        );
        assert!(!plan.worth_carrying);
    }

    /// A zone counts only between two timed sides: turning all-day on or
    /// off leaves one side without zones, as the surfaces send an all-day
    /// event, and that is no zone change (the other fields still are).
    #[test]
    fn a_side_without_a_zone_is_no_zone_change() {
        let mut all_day = base();
        all_day.all_day = true;
        for after in [base(), all_day] {
            let plan = plan_carry(
                &members(),
                ("work", "ev-a"),
                &on_zone(Some("Europe/Berlin")),
                &after,
            );
            assert!(
                !BOTH_ZONES.iter().any(|field| plan.changed.contains(field)),
                "{after:?}"
            );
        }
        let plan = plan_carry(
            &members(),
            ("work", "ev-a"),
            &base(),
            &on_zone(Some("Europe/Berlin")),
        );
        assert!(plan.changed.is_empty());
    }

    /// The offer names the zones first: "Zeitzone: New York, Titel".
    #[test]
    fn the_zone_is_named_first() {
        let mut after = on_zone(Some("America/New_York"));
        after.title = "Neu".into();
        after.description = Some("Agenda".into());
        let plan = plan_carry(&members(), ("work", "ev-a"), &on_zone(None), &after);
        assert_eq!(
            plan.changed,
            vec![
                CarryField::StartZone,
                CarryField::EndZone,
                CarryField::Title,
                CarryField::Description
            ]
        );
    }

    /// A zone is never copied onto a copy: it takes the zones through its own
    /// verdict (`zone_carry`, `zones_onto_copy`), or keeps its own.
    #[test]
    fn carrying_never_touches_the_zone() {
        let mine = on_zone(Some("Europe/Vienna"));
        let mut after = on_zones(Some("America/New_York"), Some("Europe/London"));
        after.title = "Neu".into();
        let changed = [
            CarryField::StartZone,
            CarryField::EndZone,
            CarryField::Title,
        ];
        let carried = carry_onto(&mine, &after, &changed);
        assert_eq!(carried.zone, mine.zone);
        assert_eq!(carried.title, "Neu");

        let row = future_carry_fields(
            &mine,
            "2026-08-10T08:00:00Z",
            &on_zone(None),
            &after,
            &changed,
        )
        .expect("a readable cut point");
        assert_eq!(row.zone, mine.zone);
        let row = occurrence_carry_fields(&mine, "2026-08-10T08:00:00Z", &after, &changed)
            .expect("a readable occurrence");
        assert_eq!(row.zone, mine.zone);
    }

    /// The wire leaves an absent zone out, and reads JSON without one.
    #[test]
    fn an_absent_zone_stays_off_the_wire() {
        let json = serde_json::to_value(base()).expect("json");
        assert!(json.get("zone").is_none(), "{json}");
        let read: CarryableFields = serde_json::from_value(serde_json::json!({
            "title": "Wochenplanung",
            "start": "2026-08-10T08:00:00Z",
            "end": "2026-08-10T09:00:00Z",
            "all_day": false,
            "location": null,
            "description": null,
        }))
        .expect("fields without a zone");
        assert_eq!(read, base());
        let json = serde_json::to_value(on_zones(None, Some("Europe/London"))).expect("json");
        assert_eq!(
            json["zone"],
            serde_json::json!({ "tzid": null, "end_tzid": "Europe/London" })
        );
    }

    fn member(calendar_id: &str, event_id: &str, writable: bool) -> CarryTarget {
        CarryTarget {
            calendar_id: calendar_id.into(),
            event_id: event_id.into(),
            title: format!("Kopie {event_id}"),
            writable,
        }
    }

    fn members() -> Vec<CarryTarget> {
        vec![
            member("work", "ev-a", true),
            member("private", "ev-b", true),
            // The colleague's calendar is the read-only one, as it usually is.
            member("colleague", "ev-c", false),
        ]
    }

    #[test]
    fn it_names_what_changed_who_gets_it_and_who_cannot() {
        let plan = plan_carry(
            &members(),
            ("work", "ev-a"),
            &base(),
            &fields("2026-08-10T10:00:00Z", "2026-08-10T11:00:00Z"),
        );
        assert_eq!(plan.changed, vec![CarryField::Start, CarryField::End]);
        assert_eq!(
            plan.targets.iter().map(|t| &t.event_id).collect::<Vec<_>>(),
            vec!["ev-b"],
        );
        // The one it must not write is reported, never quietly dropped — that
        // silence is what produces the contradiction groups exist to prevent.
        assert_eq!(
            plan.skipped.iter().map(|t| &t.event_id).collect::<Vec<_>>(),
            vec!["ev-c"],
        );
        assert!(plan.worth_carrying);
    }

    #[test]
    fn the_edited_copy_is_left_out_of_its_own_carry() {
        let mut after = base();
        after.title = "Neu".into();
        let plan = plan_carry(&members(), ("work", "ev-a"), &base(), &after);
        assert!(plan.targets.iter().all(|t| t.event_id != "ev-a"));
        assert!(plan.skipped.iter().all(|t| t.event_id != "ev-a"));
    }

    /// The user only changed the reminder — a property of THIS copy, and very
    /// often the whole reason the copy exists.
    #[test]
    fn nothing_carried_is_not_worth_asking_about() {
        let plan = plan_carry(&members(), ("work", "ev-a"), &base(), &base());
        assert!(plan.changed.is_empty());
        assert!(!plan.worth_carrying);
    }

    #[test]
    fn every_other_copy_read_only_is_not_worth_asking_about() {
        let read_only = vec![
            member("work", "ev-a", true),
            member("private", "ev-b", false),
            member("colleague", "ev-c", false),
        ];
        let mut after = base();
        after.title = "Neu".into();
        let plan = plan_carry(&read_only, ("work", "ev-a"), &base(), &after);
        assert!(plan.targets.is_empty());
        assert_eq!(plan.skipped.len(), 2);
        assert!(!plan.worth_carrying);
    }

    /// Compared as strings, EVERY save looked like a move: a reminder-only
    /// edit asked to carry, and carrying rewrote start and end onto every copy.
    #[test]
    fn a_reserialised_start_is_not_a_change() {
        let plan = plan_carry(
            &members(),
            ("work", "ev-a"),
            &base(),
            &fields("2026-08-10T08:00:00.000Z", "2026-08-10T09:00:00.000Z"),
        );
        assert!(plan.changed.is_empty());
    }

    /// Providers disagree about which they return for a field nobody filled
    /// in; an absent-to-empty flip is not a change anyone made.
    #[test]
    fn empty_and_absent_are_the_same_value() {
        let mut after = base();
        after.location = Some(String::new());
        let plan = plan_carry(&members(), ("work", "ev-a"), &base(), &after);
        assert!(plan.changed.is_empty());
    }

    #[test]
    fn only_what_changed_travels() {
        let mut mine = base();
        mine.location = Some("Raum 3".into());
        let mut after = base();
        after.title = "Wochenplanung neu".into();
        after.location = Some("Raum 4".into());
        let carried = carry_onto(&mine, &after, &[CarryField::Title]);
        assert_eq!(carried.title, "Wochenplanung neu");
        // Not among the changed fields, so it stays.
        assert_eq!(carried.location.as_deref(), Some("Raum 3"));
    }

    #[test]
    fn an_occurrence_lands_on_the_copys_own_day() {
        let master = fields("2026-08-03T08:00:00.000Z", "2026-08-03T09:00:00.000Z");
        let mut after = base();
        after.title = "Wochenplanung kurz".into();
        let row = occurrence_carry_fields(
            &master,
            "2026-08-24T08:00:00.000Z",
            &after,
            &[CarryField::Title],
        )
        .expect("a readable occurrence");
        assert_eq!(row.start, "2026-08-24T08:00:00.000Z");
        assert_eq!(row.end, "2026-08-24T09:00:00.000Z");
        assert_eq!(row.title, "Wochenplanung kurz");
    }

    #[test]
    fn a_moved_occurrence_lands_where_the_user_put_it() {
        let master = fields("2026-08-03T08:00:00.000Z", "2026-08-03T09:00:00.000Z");
        let after = fields("2026-08-24T10:00:00.000Z", "2026-08-24T11:00:00.000Z");
        let row = occurrence_carry_fields(
            &master,
            "2026-08-24T08:00:00.000Z",
            &after,
            &[CarryField::Start, CarryField::End],
        )
        .expect("a readable occurrence");
        assert_eq!(row.start, "2026-08-24T10:00:00.000Z");
        assert_eq!(row.end, "2026-08-24T11:00:00.000Z");
    }

    // ── "this and all following" ────────────────────────────────────────
    //
    // Every expectation below was MEASURED from the TypeScript this replaces,
    // and is pinned there too (`src/state/groupCarry.test.ts`).

    /// The copy's own master: a week later than the anchor's, an hour long.
    fn copy_master() -> CarryableFields {
        fields("2026-08-12T14:00:00Z", "2026-08-12T15:00:00Z")
    }
    const COPY_CUT: &str = "2026-08-12T14:00:00Z";

    #[test]
    fn a_title_only_edit_leaves_the_copys_instants_alone() {
        let mut after = base();
        after.title = "Neuer Name".into();
        let row = future_carry_fields(
            &copy_master(),
            COPY_CUT,
            &base(),
            &after,
            &[CarryField::Title],
        )
        .expect("a readable cut point");
        assert_eq!(row.start, "2026-08-12T14:00:00.000Z");
        assert_eq!(row.end, "2026-08-12T15:00:00.000Z");
        assert_eq!(row.title, "Neuer Name");
    }

    /// The SHIFT travels, applied to the copy's own cut point. Writing the
    /// anchor's new instant here would put the tail three days before the head.
    #[test]
    fn the_shift_travels_not_the_instant() {
        let row = future_carry_fields(
            &copy_master(),
            COPY_CUT,
            &base(),
            &fields("2026-08-10T09:00:00Z", "2026-08-10T10:00:00Z"),
            &[CarryField::Start, CarryField::End],
        )
        .expect("a readable cut point");
        assert_eq!(row.start, "2026-08-12T15:00:00.000Z");
        assert_eq!(row.end, "2026-08-12T16:00:00.000Z");
    }

    #[test]
    fn a_backward_move_travels_the_same_way() {
        let row = future_carry_fields(
            &copy_master(),
            COPY_CUT,
            &base(),
            &fields("2026-08-09T08:00:00Z", "2026-08-09T09:00:00Z"),
            &[CarryField::Start, CarryField::End],
        )
        .expect("a readable cut point");
        assert_eq!(row.start, "2026-08-11T14:00:00.000Z");
    }

    #[test]
    fn a_new_duration_without_a_move() {
        let mut after = base();
        after.end = "2026-08-10T11:00:00Z".into();
        let row = future_carry_fields(
            &copy_master(),
            COPY_CUT,
            &base(),
            &after,
            &[CarryField::End],
        )
        .expect("a readable cut point");
        assert_eq!(row.start, "2026-08-12T14:00:00.000Z");
        assert_eq!(row.end, "2026-08-12T17:00:00.000Z");
    }

    fn all_day_copy() -> CarryableFields {
        CarryableFields {
            all_day: true,
            ..fields("2026-08-12T00:00:00Z", "2026-08-13T00:00:00Z")
        }
    }

    #[test]
    fn an_all_day_copy_moves_in_whole_days() {
        let row = future_carry_fields(
            &all_day_copy(),
            "2026-08-12T00:00:00Z",
            &base(),
            &fields("2026-08-10T20:00:00Z", "2026-08-10T21:00:00Z"),
            &[CarryField::Start, CarryField::End],
        )
        .expect("a readable cut point");
        // Twelve hours, rounded to a day.
        assert_eq!(row.start, "2026-08-13T00:00:00.000Z");
        // And an hour-long edit must not shrink it: the two disagree about
        // being all-day, so the copy keeps its own duration.
        assert_eq!(row.end, "2026-08-14T00:00:00.000Z");
    }

    /// THE TIE, and the reason [`round_half_up`] exists.
    ///
    /// `Math.round` breaks it towards +∞, so exactly twelve hours forward is a
    /// day and exactly twelve hours back is nothing. `f64::round` breaks it
    /// away from zero, which would move an all-day copy a whole day further
    /// back on every exact half-day rewind — silently.
    #[test]
    fn an_exact_half_day_tie_breaks_towards_the_future() {
        let back = future_carry_fields(
            &all_day_copy(),
            "2026-08-12T00:00:00Z",
            &base(),
            &fields("2026-08-09T20:00:00Z", "2026-08-09T21:00:00Z"),
            &[CarryField::Start, CarryField::End],
        )
        .expect("a readable cut point");
        assert_eq!(
            back.start, "2026-08-12T00:00:00.000Z",
            "exactly twelve hours back must not move the copy",
        );

        let further = future_carry_fields(
            &all_day_copy(),
            "2026-08-12T00:00:00Z",
            &base(),
            &fields("2026-08-08T20:00:00Z", "2026-08-08T21:00:00Z"),
            &[CarryField::Start, CarryField::End],
        )
        .expect("a readable cut point");
        assert_eq!(further.start, "2026-08-11T00:00:00.000Z");
    }

    #[test]
    fn both_all_day_adopts_the_new_duration() {
        let mut before = base();
        before.all_day = true;
        let after = CarryableFields {
            all_day: true,
            ..fields("2026-08-10T00:00:00Z", "2026-08-13T00:00:00Z")
        };
        let row = future_carry_fields(
            &all_day_copy(),
            "2026-08-12T00:00:00Z",
            &before,
            &after,
            &[CarryField::Start, CarryField::End],
        )
        .expect("a readable cut point");
        assert_eq!(row.start, "2026-08-12T00:00:00.000Z");
        assert_eq!(row.end, "2026-08-15T00:00:00.000Z");
    }

    /// A copy turning timed with the anchor takes its new instants, on the
    /// day of its own cut; not midnight for a day (3.8c).
    #[test]
    fn an_all_day_copy_turning_timed_takes_the_new_instants() {
        let mut before = all_day_copy();
        before.start = "2026-08-10T00:00:00Z".into();
        before.end = "2026-08-11T00:00:00Z".into();
        let after = fields("2026-08-10T14:00:00Z", "2026-08-10T15:00:00Z");
        let changed = [CarryField::Start, CarryField::End, CarryField::AllDay];
        let row = future_carry_fields(
            &all_day_copy(),
            "2026-08-10T00:00:00Z",
            &before,
            &after,
            &changed,
        )
        .expect("a readable cut point");
        assert_eq!(row.start, "2026-08-10T14:00:00.000Z");
        assert_eq!(row.end, "2026-08-10T15:00:00.000Z");
        assert!(!row.all_day);
        // A copy cut two days later keeps its day.
        let later = future_carry_fields(
            &all_day_copy(),
            "2026-08-12T00:00:00Z",
            &before,
            &after,
            &changed,
        )
        .expect("a readable cut point");
        assert_eq!(later.start, "2026-08-12T14:00:00.000Z");
        assert_eq!(later.end, "2026-08-12T15:00:00.000Z");
    }

    /// And back: a copy a little apart turning all-day with the anchor is
    /// that day, from its midnight, not at its own hour for an hour.
    #[test]
    fn a_timed_copy_turning_all_day_takes_the_day() {
        let after = CarryableFields {
            all_day: true,
            ..fields("2026-08-10T00:00:00Z", "2026-08-11T00:00:00Z")
        };
        let row = future_carry_fields(
            &fields("2026-08-10T07:45:00Z", "2026-08-10T09:00:00Z"),
            "2026-08-10T07:45:00Z",
            &base(),
            &after,
            &[CarryField::Start, CarryField::End, CarryField::AllDay],
        )
        .expect("a readable cut point");
        assert_eq!(row.start, "2026-08-10T00:00:00.000Z");
        assert_eq!(row.end, "2026-08-11T00:00:00.000Z");
        assert!(row.all_day);
    }

    /// An unreadable cut point has no answer, and inventing one would put a row
    /// at an instant nobody chose. The TypeScript this replaces THREW here,
    /// abandoning the rest of the carry mid-loop rather than reporting the one
    /// copy.
    #[test]
    fn an_unreadable_cut_point_carries_nothing() {
        assert!(future_carry_fields(
            &copy_master(),
            "irgendwann",
            &base(),
            &fields("2026-08-10T09:00:00Z", "2026-08-10T10:00:00Z"),
            &[CarryField::Start, CarryField::End],
        )
        .is_none());
        assert!(occurrence_carry_fields(
            &copy_master(),
            "irgendwann",
            &base(),
            &[CarryField::Title],
        )
        .is_none());
    }
}
