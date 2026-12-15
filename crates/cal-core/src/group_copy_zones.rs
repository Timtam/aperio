//! The zones a copy takes when a change is carried to it
//! (DESIGN-event-time-zone.md, stage 3, step 3.6: E12, E7, K4, T10).
//!
//! A series' START zone moves its occurrences: a series copy takes it with
//! its own rule and times, or not at all ([`crate::zone_carry`], stage 13 of
//! DESIGN-series-time-zone.md), and its end with it (E7). Every other
//! carried zone names a clock for instants that stay where they are: a
//! single's start and end (E12), a series' end that changed alone (E7). A
//! copy takes such a zone as its own editor takes a pick of it, by the
//! editor's rule ([`crate::event_zones_to_save`]):
//!
//! - Each edge whose zone changed travels on its own (E7), onto the zone the
//!   changed event now has there. Where only the start changed, an end on
//!   the copy's start's clock goes with the start, as the editor moves a
//!   linked end (E9); an end of its own stays. An edge already on the clock
//!   it would take, compared canonically, keeps its own spelling (3a, 98a);
//!   a name tzdata does not know is on none, as in the editor. A copy
//!   turning from all-day to a time of day with the changed event takes both
//!   of its zones, instead of the device's (T10): an all-day row's zones do
//!   not count (46a).
//! - Row facts first, as for a series (146a): a copy of the other kind (a
//!   series where the changed event is a single, or a single where it is a
//!   series, K4), a copy that stays all-day, a copy whose zones are only
//!   read (`zones_read_only`, H4) does not get the zones. K4 is judged here
//!   also where a series' start zone changed, so a single copy of an event
//!   that became a series is named.
//! - A calendar without zones takes the copy without them, and says nothing
//!   (K7).
//! - Then the calendar, as the editor's save judges a pick: the start's zone
//!   it cannot store, then the end's (E4), two clocks where it keeps no end
//!   of its own (T4), a zone taken away where it cannot (H3).
//!
//! A refused copy still gets the other fields, and the surfaces name it
//! (146a). The question carries no device: no edge gets the device's zone
//! (E1 is for a new event).
//!
//! Pinned by `tests/fixtures/eventZoneForm.json` (op `ontoCopy`), which both
//! surfaces replay through the event zone form's door.

use serde::Serialize;

use crate::event_zone_form::{
    event_zones_to_save, EdgeState, EventZoneCalendar, EventZoneEditor, EventZoneForm,
    EventZoneNow, EventZoneOpened, EventZoneState, PickedZone, ZoneChanges, ZoneEdge,
    ZoneSaveRefusal,
};
use crate::group_carry::{CarriedZone, CarryField};
use crate::{canonical_zone, one_clock, CalendarZones, ZoneCarryRefusal};

/// What one copy gets of the changed event's zones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum CopyZones {
    /// No zone travels to it, or it already stands on them: nothing is
    /// written for its zones.
    Unchanged,
    /// The zones it is written with, under its own names where an edge
    /// keeps its own.
    Changed {
        tzid: Option<String>,
        end_tzid: Option<String>,
    },
    /// It does not get the zones; it still gets the other fields.
    Refused { reason: ZoneCarryRefusal },
}

/// What one copy gets of the changed event's zones (see the module's doc).
///
/// - `after`: the changed event's zones after its save
///   (`CarryableFields::zone`); `None` where it is all-day now, and then no
///   zone travels: a copy turning all-day keeps the zones it carries.
/// - `changed`: the plan's changed fields (`CarryPlan::changed`).
/// - `repeats`: the changed event is a series after its save. Where its
///   start's zone changed, a series copy's zones are [`crate::zone_carry`]'s
///   (it moves the occurrences, and the end with them, E7) and answer
///   `Unchanged` here, unless the copy turns timed with it (T10).
/// - `copy`: the copy as read; `calendar` its calendar, `None` for every
///   default.
pub fn zones_onto_copy(
    after: Option<&CarriedZone>,
    changed: &[CarryField],
    repeats: bool,
    copy: &EventZoneOpened,
    calendar: Option<&EventZoneCalendar>,
) -> CopyZones {
    let refused = |reason| CopyZones::Refused { reason };
    let Some(after) = after else {
        return CopyZones::Unchanged;
    };
    let all_day_changed = changed.contains(&CarryField::AllDay);
    // A copy turning timed with the changed event takes both of its zones
    // (T10).
    let turns_timed = all_day_changed && copy.all_day;
    let start_changed = changed.contains(&CarryField::StartZone);
    let end_changed = changed.contains(&CarryField::EndZone);
    if !turns_timed && !start_changed && !end_changed {
        return CopyZones::Unchanged;
    }

    // Row facts.
    let copy_repeats = copy
        .recurrence
        .as_ref()
        .is_some_and(|rule| !rule.rrule.trim().is_empty());
    if copy_repeats != repeats {
        return refused(if copy_repeats {
            ZoneCarryRefusal::ASeries
        } else {
            ZoneCarryRefusal::NotASeries
        });
    }
    // A series' start zone moves its occurrences: where it changed, the zone
    // carry takes both edges of a series copy (E7).
    if repeats && start_changed && !turns_timed {
        return CopyZones::Unchanged;
    }
    // `after` names zones, so the changed event has times: a copy that
    // took the all-day change has them too.
    if copy.all_day && !all_day_changed {
        return refused(ZoneCarryRefusal::AllDay);
    }
    if copy.zones_read_only {
        return refused(ZoneCarryRefusal::ZonesReadOnly);
    }

    // A calendar without zones (K7).
    let calendar = calendar.cloned().unwrap_or_default();
    if calendar.time_zones == CalendarZones::NoZone {
        return CopyZones::Unchanged;
    }

    // The edges picked: those whose zone changed and that are not on that
    // clock already (`kept_on` in the editor: a name tzdata does not know is
    // on none).
    let picked = |travels: bool, own: &Option<String>, to: &Option<String>| {
        let on_it = one_clock(own.as_deref(), to.as_deref())
            && own
                .as_deref()
                .is_none_or(|zone| canonical_zone(zone).is_some());
        travels && (turns_timed || !on_it)
    };
    let start_picked = picked(turns_timed || start_changed, &copy.tzid, &after.tzid);
    // Where only the start changed, an end on the copy's start's clock goes
    // with a start that moves, as the editor moves a linked end (E9); a
    // start already there moves nothing.
    let end_follows = !turns_timed
        && start_picked
        && !end_changed
        && one_clock(copy.end_tzid.as_deref(), copy.tzid.as_deref());
    let end_to = if end_follows {
        &after.tzid
    } else {
        &after.end_tzid
    };
    let end_picked = picked(
        turns_timed || end_changed || end_follows,
        &copy.end_tzid,
        end_to,
    );
    if !start_picked && !end_picked {
        return CopyZones::Unchanged;
    }
    let edge = |picked: bool, zone: &Option<String>| EdgeState {
        chosen: picked.then(|| PickedZone { tzid: zone.clone() }),
        alone: true,
    };
    let form = EventZoneForm {
        editor: EventZoneEditor {
            is_edit: true,
            ..EventZoneEditor::default()
        },
        opened: Some(copy.clone()),
        calendar: Some(calendar),
        now: EventZoneNow {
            rrule: copy.recurrence.as_ref().map(|rule| rule.rrule.clone()),
            all_day: false,
            calendar_moved: false,
        },
        state: EventZoneState {
            start: edge(start_picked, &after.tzid),
            end: edge(end_picked, end_to),
            ..EventZoneState::default()
        },
        ..EventZoneForm::default()
    };
    // The form names no instant, so the save always answers.
    let Some(saved) = event_zones_to_save(&form, ZoneChanges::default()) else {
        return CopyZones::Unchanged;
    };
    match saved.refusal {
        None => CopyZones::Changed {
            tzid: saved.tzid,
            end_tzid: saved.end_tzid,
        },
        Some(ZoneSaveRefusal::NotStorable {
            edge: ZoneEdge::End,
            ..
        }) => refused(ZoneCarryRefusal::EndZoneNotStorable),
        // `Unusable` never: the question changes no times and no rule.
        Some(ZoneSaveRefusal::NotStorable { .. } | ZoneSaveRefusal::Unusable { .. }) => {
            refused(ZoneCarryRefusal::ZoneNotStorable)
        }
        Some(ZoneSaveRefusal::EndZone) => refused(ZoneCarryRefusal::EndZone),
        Some(ZoneSaveRefusal::KeepsZone { .. }) => refused(ZoneCarryRefusal::KeepsZone),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_zone_form::OpenedRule;

    const BERLIN: &str = "Europe/Berlin";
    const NEW_YORK: &str = "America/New_York";
    const LONDON: &str = "Europe/London";

    fn zones(tzid: Option<&str>, end_tzid: Option<&str>) -> CarriedZone {
        CarriedZone {
            tzid: tzid.map(str::to_string),
            end_tzid: end_tzid.map(str::to_string),
        }
    }

    fn single(tzid: Option<&str>, end_tzid: Option<&str>) -> EventZoneOpened {
        EventZoneOpened {
            tzid: tzid.map(str::to_string),
            end_tzid: end_tzid.map(str::to_string),
            ..EventZoneOpened::default()
        }
    }

    fn series(tzid: Option<&str>, end_tzid: Option<&str>) -> EventZoneOpened {
        EventZoneOpened {
            recurrence: Some(OpenedRule {
                rrule: "FREQ=WEEKLY".into(),
            }),
            ..single(tzid, end_tzid)
        }
    }

    const BOTH: [CarryField; 2] = [CarryField::StartZone, CarryField::EndZone];

    fn changed(tzid: Option<&str>, end_tzid: Option<&str>) -> CopyZones {
        CopyZones::Changed {
            tzid: tzid.map(str::to_string),
            end_tzid: end_tzid.map(str::to_string),
        }
    }

    fn refused(reason: ZoneCarryRefusal) -> CopyZones {
        CopyZones::Refused { reason }
    }

    /// A single's zones go to a single copy (E12).
    #[test]
    fn a_single_takes_both_zones() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        let copy = single(Some(BERLIN), Some(BERLIN));
        assert_eq!(
            zones_onto_copy(Some(&after), &BOTH, false, &copy, None),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
    }

    /// Only what changed travels: an end-only change leaves the copy's
    /// start as it is, and a series' end is its own value (E7).
    #[test]
    fn only_the_changed_edge_travels() {
        let after = zones(Some(BERLIN), Some(LONDON));
        let copy = single(Some("Europe/Vienna"), Some("Europe/Vienna"));
        assert_eq!(
            zones_onto_copy(Some(&after), &[CarryField::EndZone], false, &copy, None),
            changed(Some("Europe/Vienna"), Some(LONDON))
        );
        let copy = series(Some("Europe/Vienna"), Some("Europe/Vienna"));
        assert_eq!(
            zones_onto_copy(Some(&after), &[CarryField::EndZone], true, &copy, None),
            changed(Some("Europe/Vienna"), Some(LONDON))
        );
    }

    /// Where only the start changed, an end on the copy's start's clock
    /// goes with it, as the editor moves a linked end (E9); an end of its
    /// own stays. So a copy in a calendar that keeps no end of its own
    /// follows a start move of an event on two clocks (T4).
    #[test]
    fn a_linked_end_goes_with_its_start() {
        let after = zones(Some(NEW_YORK), Some(LONDON));
        let start = [CarryField::StartZone];
        assert_eq!(
            zones_onto_copy(
                Some(&after),
                &start,
                false,
                &single(Some(BERLIN), Some(BERLIN)),
                None
            ),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
        assert_eq!(
            zones_onto_copy(
                Some(&after),
                &start,
                false,
                &single(Some(BERLIN), Some("Europe/Paris")),
                None
            ),
            changed(Some(NEW_YORK), Some("Europe/Paris"))
        );
        // No zone at either edge is one clock too.
        assert_eq!(
            zones_onto_copy(
                Some(&after),
                &start,
                false,
                &single(None, Some("Etc/UTC")),
                None
            ),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
        let iphone = calendar(CalendarZones::Every, false, false);
        assert_eq!(
            zones_onto_copy(
                Some(&after),
                &start,
                false,
                &single(Some(BERLIN), Some(BERLIN)),
                Some(&iphone)
            ),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
        // A start already on that clock moves nothing. The second case pins
        // it: an end on a name tzdata does not know, on no clock, would
        // otherwise follow and be refused in this calendar, which cannot take
        // a zone away (H3); the editor's pick changes nothing there.
        assert_eq!(
            zones_onto_copy(
                Some(&after),
                &start,
                false,
                &single(Some(NEW_YORK), Some(NEW_YORK)),
                None
            ),
            CopyZones::Unchanged
        );
        assert_eq!(
            zones_onto_copy(
                Some(&zones(None, Some(LONDON))),
                &start,
                false,
                &single(None, Some("W. Europe Standard Time")),
                Some(&calendar(CalendarZones::Every, true, false))
            ),
            CopyZones::Unchanged
        );
        // An end-only change never moves the start.
        assert_eq!(
            zones_onto_copy(
                Some(&after),
                &[CarryField::EndZone],
                false,
                &single(Some(BERLIN), Some(BERLIN)),
                None
            ),
            changed(Some(BERLIN), Some(LONDON))
        );
    }

    /// A name tzdata does not know stands on no clock, as in the editor
    /// (`kept_on`): taking the zone away replaces it, or is refused where
    /// the calendar cannot take a zone away (H3).
    #[test]
    fn a_name_tzdata_does_not_know_is_on_no_clock() {
        const UNKNOWN: &str = "W. Europe Standard Time";
        let after = zones(None, None);
        let copy = single(Some(UNKNOWN), Some(UNKNOWN));
        assert_eq!(
            zones_onto_copy(Some(&after), &BOTH, false, &copy, None),
            changed(None, None)
        );
        assert_eq!(
            zones_onto_copy(
                Some(&after),
                &BOTH,
                false,
                &copy,
                Some(&calendar(CalendarZones::Every, true, false))
            ),
            refused(ZoneCarryRefusal::KeepsZone)
        );
    }

    /// A series' start zone moves its occurrences: it is `zone_carry`'s,
    /// and so is the end that changed with it.
    #[test]
    fn a_series_start_zone_is_left_to_the_zone_carry() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        let copy = series(Some(BERLIN), Some(BERLIN));
        assert_eq!(
            zones_onto_copy(Some(&after), &[CarryField::StartZone], true, &copy, None),
            CopyZones::Unchanged
        );
        // Both changed: the zone carry takes the end with the start.
        assert_eq!(
            zones_onto_copy(Some(&after), &BOTH, true, &copy, None),
            CopyZones::Unchanged
        );
        assert_eq!(
            zones_onto_copy(Some(&after), &[CarryField::EndZone], true, &copy, None),
            changed(Some(BERLIN), Some(NEW_YORK))
        );
    }

    /// K4: a series copy of a single, and a single copy of a series, do not
    /// get the zones.
    #[test]
    fn the_other_kind_does_not_take_the_zones() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        assert_eq!(
            zones_onto_copy(Some(&after), &BOTH, false, &series(None, None), None),
            refused(ZoneCarryRefusal::ASeries)
        );
        assert_eq!(
            zones_onto_copy(
                Some(&after),
                &[CarryField::EndZone],
                true,
                &single(None, None),
                None
            ),
            refused(ZoneCarryRefusal::NotASeries)
        );
        // Also where the event became a series with a new start zone: the
        // zone carry asks no copy then (its series was no series before).
        assert_eq!(
            zones_onto_copy(Some(&after), &BOTH, true, &single(None, None), None),
            refused(ZoneCarryRefusal::NotASeries)
        );
    }

    /// An edge already on that clock keeps its spelling; a copy on the
    /// zones already is not written.
    #[test]
    fn a_copy_on_that_clock_keeps_its_spelling() {
        let after = zones(Some("Europe/Kyiv"), Some("Europe/Kyiv"));
        let copy = single(Some("Europe/Kiev"), Some(BERLIN));
        assert_eq!(
            zones_onto_copy(Some(&after), &BOTH, false, &copy, None),
            changed(Some("Europe/Kiev"), Some("Europe/Kyiv"))
        );
        let copy = single(Some("Europe/Kiev"), Some("Europe/Kiev"));
        assert_eq!(
            zones_onto_copy(Some(&after), &BOTH, false, &copy, None),
            CopyZones::Unchanged
        );
    }

    /// Nothing travels where no zone changed, nor where the changed event is
    /// all-day now.
    #[test]
    fn no_zone_change_writes_nothing() {
        let copy = single(Some(BERLIN), Some(BERLIN));
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        assert_eq!(
            zones_onto_copy(Some(&after), &[CarryField::Title], false, &copy, None),
            CopyZones::Unchanged
        );
        assert_eq!(
            zones_onto_copy(None, &[CarryField::AllDay], false, &copy, None),
            CopyZones::Unchanged
        );
    }

    /// T10: a copy turning timed with the changed event takes both of its
    /// zones, whatever its all-day row carried; one that stays all-day is
    /// named.
    #[test]
    fn a_copy_turning_timed_takes_both_zones() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        let copy = EventZoneOpened {
            all_day: true,
            ..single(Some(NEW_YORK), Some(NEW_YORK))
        };
        assert_eq!(
            zones_onto_copy(
                Some(&after),
                &[CarryField::Start, CarryField::AllDay],
                false,
                &copy,
                None
            ),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
        assert_eq!(
            zones_onto_copy(Some(&after), &BOTH, false, &copy, None),
            refused(ZoneCarryRefusal::AllDay)
        );
    }

    /// A copy whose zones are only read does not get them (H4).
    #[test]
    fn zones_only_read_are_refused() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        let copy = EventZoneOpened {
            zones_read_only: true,
            ..single(Some(BERLIN), Some(BERLIN))
        };
        assert_eq!(
            zones_onto_copy(Some(&after), &BOTH, false, &copy, None),
            refused(ZoneCarryRefusal::ZonesReadOnly)
        );
    }

    fn calendar(time_zones: CalendarZones, end_zone: bool, clears_zone: bool) -> EventZoneCalendar {
        EventZoneCalendar {
            time_zones,
            end_zone,
            occurrence_zone: false,
            clears_zone,
        }
    }

    /// The calendar, as the editor's save judges a pick: the start's zone,
    /// then the end's, two clocks where it keeps no end, a zone taken away
    /// where it cannot; a calendar without zones says nothing (K7).
    #[test]
    fn the_calendar_judges_as_the_editor() {
        let berlin_only = CalendarZones::Only(vec![BERLIN.into()]);
        let copy = single(Some(BERLIN), Some(BERLIN));
        let ask = |after: &CarriedZone, calendar: &EventZoneCalendar| {
            zones_onto_copy(Some(after), &BOTH, false, &copy, Some(calendar))
        };
        assert_eq!(
            ask(
                &zones(Some(NEW_YORK), Some(BERLIN)),
                &calendar(berlin_only.clone(), true, true)
            ),
            refused(ZoneCarryRefusal::ZoneNotStorable)
        );
        assert_eq!(
            ask(
                &zones(Some(BERLIN), Some(NEW_YORK)),
                &calendar(berlin_only, true, true)
            ),
            refused(ZoneCarryRefusal::EndZoneNotStorable)
        );
        assert_eq!(
            ask(
                &zones(Some(BERLIN), Some(LONDON)),
                &calendar(CalendarZones::Every, false, true)
            ),
            refused(ZoneCarryRefusal::EndZone)
        );
        assert_eq!(
            ask(
                &zones(None, None),
                &calendar(CalendarZones::Every, true, false)
            ),
            refused(ZoneCarryRefusal::KeepsZone)
        );
        assert_eq!(
            ask(
                &zones(Some(NEW_YORK), Some(NEW_YORK)),
                &calendar(CalendarZones::NoZone, true, true)
            ),
            CopyZones::Unchanged
        );
        assert_eq!(
            ask(
                &zones(Some(NEW_YORK), Some(NEW_YORK)),
                &calendar(CalendarZones::Every, false, false)
            ),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
    }
}
