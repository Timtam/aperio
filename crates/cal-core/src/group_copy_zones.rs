//! The zones a copy takes when a change is carried to it
//! (DESIGN-event-time-zone.md, stage 3, step 3.6: E12, E7, K4, T10; step
//! 3.8a: K5, K9, K12).
//!
//! A series' START zone moves its occurrences: a series copy takes it with
//! its own rule and times, or not at all ([`crate::group_zone_carry`], stage 13 of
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
//!   series, K4; a single turning timed with a series takes a new event's
//!   zone, below), a copy that stays all-day, a copy whose zones are only
//!   read (`zones_read_only`, H4) does not get the zones. K4 is judged here
//!   also where a series' start zone changed, so a single copy of an event
//!   that became a series is named.
//! - A calendar without zones takes the copy without them, and says nothing
//!   (K7).
//! - One occurrence of a series copy, paired with a changed occurrence ("Nur
//!   diesen Termin", 3.8: K5, K9), is asked as the single it is, whatever
//!   rule its row carries (an expanded occurrence keeps its series'), as in
//!   its own editor. Its calendar keeps it inside the series, or it is
//!   carved out as an event of its own on its series' zones and does not
//!   get the changed ones (K9, E6); kept inside, it takes them where its
//!   calendar keeps an occurrence's zone of its own (E11). Either way it is
//!   named only where an edge would move: one already on the changed
//!   event's zones says nothing, as a whole copy.
//! - Then the calendar, as the editor's save judges a pick: the start's zone
//!   it cannot store, then the end's (E4), two clocks where it keeps no end
//!   of its own (T4), a zone taken away where it cannot (H3).
//!
//! A refused copy still gets the other fields, and the surfaces name it
//! (146a). No edge gets the device's zone, with one exception (K12): a
//! single turning timed with the changed event, whose calendar cannot take
//! the changed event's zones, which is carved out of its series, or which
//! is no series where the changed event is one (K4, 3.8c), has times and
//! needs a zone, so it takes the one a new event takes in its calendar (E1). A series turning timed that way stays all-day and gets
//! the texts only: its occurrences would move.
//!
//! Pinned by `tests/fixtures/groupCopyZones.json`.

use serde::{Deserialize, Serialize};

use crate::event_zone_form::{
    device_default_zone, event_zones_to_save, EdgeState, EventZoneCalendar, EventZoneDevice,
    EventZoneEditor, EventZoneForm, EventZoneNow, EventZoneOpened, EventZoneState, PickedZone,
    ZoneChanges, ZoneEdge, ZoneSaveRefusal,
};
use crate::group_carry::{CarriedZone, CarryField, ZoneCarryRefusal};
use crate::{canonical_zone, one_clock, CalendarZones};

/// How one occurrence of a series copy is written, where a changed
/// occurrence is carried to it ("Nur diesen Termin", K9): the answer of
/// `occurrenceWrite` in `shared` for the copy's occurrence, which keeps the
/// one rule for every surface that writes an occurrence (79b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
pub struct CopyOccurrence {
    /// It stays inside its series: it is a changed occurrence already, or
    /// its calendar keeps one. Otherwise it is carved out.
    #[serde(default)]
    pub in_place: bool,
}

/// What one copy gets of the changed event's zones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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
    /// It does not get the zones; it still gets the other fields. A series
    /// turning timed with the changed event stays all-day and gets the texts
    /// only (K12, 146a).
    Refused { reason: ZoneCarryRefusal },
    /// A single turning timed with the changed event does not get its zones:
    /// it is written with the zones a new event takes in its calendar (E1;
    /// none where there is none), and the surfaces name it with `reason`
    /// (K12).
    OnDefault {
        tzid: Option<String>,
        end_tzid: Option<String>,
        reason: ZoneCarryRefusal,
    },
}

/// What one copy gets of the changed event's zones (see the module's doc).
///
/// - `after`: the changed event's zones after its save
///   (`CarryableFields::zone`); `None` where it is all-day now, and then no
///   zone travels: a copy turning all-day keeps the zones it carries.
/// - `changed`: the plan's changed fields (`CarryPlan::changed`).
/// - `repeats`: the changed event is a series after its save. Where its
///   start's zone changed, a series copy's zones are [`crate::group_zone_carry`]'s
///   (it moves the occurrences, and the end with them, E7) and answer
///   `Unchanged` here, unless the copy turns timed with it (T10).
/// - `copy`: the copy as read; `calendar` its calendar, `None` for every
///   default.
/// - `occurrence`: where the changed event is one occurrence and the copy a
///   series ("Nur diesen Termin", K9), how the copy's paired occurrence is
///   written; `copy` is then that occurrence's row (a rule it carries, as
///   an expanded occurrence does, is dropped) and `repeats` false. `None`
///   for a whole copy.
/// - `device`: the device, for a single turning timed that its calendar
///   refuses the changed event's zones, that is carved out of its series,
///   or that is no series where the changed event is one (K12, E1, K4).
pub fn zones_onto_copy(
    after: Option<&CarriedZone>,
    changed: &[CarryField],
    repeats: bool,
    copy: &EventZoneOpened,
    calendar: Option<&EventZoneCalendar>,
    occurrence: Option<&CopyOccurrence>,
    device: &EventZoneDevice,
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
    // An occurrence is the single it is, whatever rule its row carries (an
    // expanded occurrence keeps its series'), as in its own editor.
    let single;
    let copy = if occurrence.is_some() && copy.recurrence.is_some() {
        single = EventZoneOpened {
            recurrence: None,
            ..copy.clone()
        };
        &single
    } else {
        copy
    };

    // Row facts.
    let copy_repeats = copy
        .recurrence
        .as_ref()
        .is_some_and(|rule| !rule.rrule.trim().is_empty());
    // A single turning timed with a series does not get the series' zones
    // (K4), but it has times and needs a zone: a new event's, below (K12).
    let other_kind = (copy_repeats != repeats).then_some(if copy_repeats {
        ZoneCarryRefusal::ASeries
    } else {
        ZoneCarryRefusal::NotASeries
    });
    if let Some(reason) = other_kind {
        if !(turns_timed && !copy_repeats) {
            return refused(reason);
        }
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
    // A single turning timed has times and needs a zone: where it cannot
    // take the changed event's, it takes a new event's (K12, E1). A series
    // stays all-day (`Refused`).
    let on_default = |reason| {
        if turns_timed && !copy_repeats {
            let zone = device_default_zone(Some(&calendar), device).zone;
            CopyZones::OnDefault {
                tzid: zone.clone(),
                end_tzid: zone,
                reason,
            }
        } else {
            refused(reason)
        }
    };
    if let Some(reason) = other_kind {
        return on_default(reason);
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
    if let Some(occurrence) = occurrence {
        // An edge would move. Carved out, the occurrence stands on its
        // series' zones (K9, E6), or on a new event's where it turns timed
        // (K12).
        if !occurrence.in_place {
            return on_default(ZoneCarryRefusal::CarvedOut);
        }
        // Kept inside, it stands on its series' zone where its calendar
        // keeps none of its own (E11). Turning timed alone it is not named:
        // its own editor would give it no zone and say nothing (T10).
        if !calendar.occurrence_zone {
            return if start_changed || end_changed {
                refused(ZoneCarryRefusal::OccurrenceZone)
            } else {
                CopyZones::Unchanged
            };
        }
    }

    let edge = |picked: bool, zone: &Option<String>| EdgeState {
        chosen: picked.then(|| PickedZone { tzid: zone.clone() }),
        alone: true,
    };
    let form = EventZoneForm {
        editor: EventZoneEditor {
            is_edit: true,
            // "Nur dieser Termin", the scope's default.
            is_occurrence: occurrence.is_some(),
            ..EventZoneEditor::default()
        },
        opened: Some(copy.clone()),
        calendar: Some(calendar.clone()),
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
        }) => on_default(ZoneCarryRefusal::EndZoneNotStorable),
        // `Unusable` never: the question changes no times and no rule.
        Some(ZoneSaveRefusal::NotStorable { .. } | ZoneSaveRefusal::Unusable { .. }) => {
            on_default(ZoneCarryRefusal::ZoneNotStorable)
        }
        Some(ZoneSaveRefusal::EndZone) => on_default(ZoneCarryRefusal::EndZone),
        // A copy turning timed never: its all-day row's zones do not count.
        Some(ZoneSaveRefusal::KeepsZone { .. }) => refused(ZoneCarryRefusal::KeepsZone),
    }
}

#[cfg(test)]
mod contract {
    //! The rows of the fixture.

    use serde_json::Value;

    use super::*;

    #[derive(Deserialize)]
    struct Question {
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
    }

    #[test]
    fn every_row_gives_its_answer() {
        let text = include_str!("../tests/fixtures/groupCopyZones.json");
        let doc: Value = serde_json::from_str(text).expect("the fixture parses");
        let rows = doc["rows"].as_array().expect("rows");
        assert!(!rows.is_empty());
        for row in rows {
            let asked = Question::deserialize(&row["question"]).expect("the question reads");
            let verdict = zones_onto_copy(
                asked.after.as_ref(),
                &asked.changed,
                asked.repeats,
                &asked.copy,
                asked.calendar.as_ref(),
                asked.occurrence.as_ref(),
                &asked.device,
            );
            let verdict = serde_json::to_value(verdict).expect("the verdict is JSON");
            assert_eq!(verdict, row["expect"], "{}", row["name"]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_zone_form::OpenedRule;

    /// A whole copy, asked without a device (3.6).
    fn onto(
        after: Option<&CarriedZone>,
        changed: &[CarryField],
        repeats: bool,
        copy: &EventZoneOpened,
        calendar: Option<&EventZoneCalendar>,
    ) -> CopyZones {
        zones_onto_copy(
            after,
            changed,
            repeats,
            copy,
            calendar,
            None,
            &EventZoneDevice::default(),
        )
    }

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
            onto(Some(&after), &BOTH, false, &copy, None),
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
            onto(Some(&after), &[CarryField::EndZone], false, &copy, None),
            changed(Some("Europe/Vienna"), Some(LONDON))
        );
        let copy = series(Some("Europe/Vienna"), Some("Europe/Vienna"));
        assert_eq!(
            onto(Some(&after), &[CarryField::EndZone], true, &copy, None),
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
            onto(
                Some(&after),
                &start,
                false,
                &single(Some(BERLIN), Some(BERLIN)),
                None
            ),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
        assert_eq!(
            onto(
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
            onto(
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
            onto(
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
            onto(
                Some(&after),
                &start,
                false,
                &single(Some(NEW_YORK), Some(NEW_YORK)),
                None
            ),
            CopyZones::Unchanged
        );
        assert_eq!(
            onto(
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
            onto(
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
            onto(Some(&after), &BOTH, false, &copy, None),
            changed(None, None)
        );
        assert_eq!(
            onto(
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
            onto(Some(&after), &[CarryField::StartZone], true, &copy, None),
            CopyZones::Unchanged
        );
        // Both changed: the zone carry takes the end with the start.
        assert_eq!(
            onto(Some(&after), &BOTH, true, &copy, None),
            CopyZones::Unchanged
        );
        assert_eq!(
            onto(Some(&after), &[CarryField::EndZone], true, &copy, None),
            changed(Some(BERLIN), Some(NEW_YORK))
        );
    }

    /// K4: a series copy of a single, and a single copy of a series, do not
    /// get the zones.
    #[test]
    fn the_other_kind_does_not_take_the_zones() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        assert_eq!(
            onto(Some(&after), &BOTH, false, &series(None, None), None),
            refused(ZoneCarryRefusal::ASeries)
        );
        assert_eq!(
            onto(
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
            onto(Some(&after), &BOTH, true, &single(None, None), None),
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
            onto(Some(&after), &BOTH, false, &copy, None),
            changed(Some("Europe/Kiev"), Some("Europe/Kyiv"))
        );
        let copy = single(Some("Europe/Kiev"), Some("Europe/Kiev"));
        assert_eq!(
            onto(Some(&after), &BOTH, false, &copy, None),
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
            onto(Some(&after), &[CarryField::Title], false, &copy, None),
            CopyZones::Unchanged
        );
        assert_eq!(
            onto(None, &[CarryField::AllDay], false, &copy, None),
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
            onto(
                Some(&after),
                &[CarryField::Start, CarryField::AllDay],
                false,
                &copy,
                None
            ),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
        assert_eq!(
            onto(Some(&after), &BOTH, false, &copy, None),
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
            onto(Some(&after), &BOTH, false, &copy, None),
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
            onto(Some(after), &BOTH, false, &copy, Some(calendar))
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

    const TOKYO: &str = "Asia/Tokyo";

    fn device(zone: &str) -> EventZoneDevice {
        EventZoneDevice {
            zone: Some(zone.into()),
            unusable: Vec::new(),
        }
    }

    /// A calendar that keeps a changed occurrence inside its series, and its
    /// zone with it (CalDAV, Google), or not.
    fn occurrence_calendar(occurrence_zone: bool) -> EventZoneCalendar {
        EventZoneCalendar {
            occurrence_zone,
            ..EventZoneCalendar::default()
        }
    }

    const IN_PLACE: CopyOccurrence = CopyOccurrence { in_place: true };
    const CARVED_OUT: CopyOccurrence = CopyOccurrence { in_place: false };

    /// "Nur diesen Termin" (K5, K9): the copy's paired occurrence, asked as
    /// the single it is.
    fn onto_occurrence(
        after: &CarriedZone,
        changed: &[CarryField],
        copy: &EventZoneOpened,
        calendar: &EventZoneCalendar,
        occurrence: CopyOccurrence,
    ) -> CopyZones {
        zones_onto_copy(
            Some(after),
            changed,
            false,
            copy,
            Some(calendar),
            Some(&occurrence),
            &device(BERLIN),
        )
    }

    /// K5, K9, E11: an occurrence kept inside its series takes the zones
    /// where its calendar keeps an occurrence's own; one carved out stands
    /// on its series' zones; one kept on its series' zone is named.
    #[test]
    fn an_occurrence_takes_the_zones_where_its_series_keeps_them() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        let copy = single(Some(BERLIN), Some(BERLIN));
        assert_eq!(
            onto_occurrence(&after, &BOTH, &copy, &occurrence_calendar(true), IN_PLACE),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
        assert_eq!(
            onto_occurrence(&after, &BOTH, &copy, &occurrence_calendar(true), CARVED_OUT),
            refused(ZoneCarryRefusal::CarvedOut)
        );
        assert_eq!(
            onto_occurrence(&after, &BOTH, &copy, &occurrence_calendar(false), IN_PLACE),
            refused(ZoneCarryRefusal::OccurrenceZone)
        );
        // An expanded occurrence keeps its series' rule: it is still the
        // single it is, not a series (K4).
        let expanded = EventZoneOpened {
            recurrence: series(Some(BERLIN), Some(BERLIN)).recurrence,
            ..copy.clone()
        };
        assert!(expanded.recurrence.is_some());
        assert_eq!(
            onto_occurrence(
                &after,
                &BOTH,
                &expanded,
                &occurrence_calendar(true),
                IN_PLACE
            ),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
    }

    /// An occurrence already on the changed event's zones moves no edge, so
    /// it is not named, wherever its calendar puts it: as a whole copy.
    #[test]
    fn an_occurrence_already_on_the_zones_says_nothing() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        let on_them = single(Some(NEW_YORK), Some(NEW_YORK));
        for (calendar, occurrence) in [
            (occurrence_calendar(true), CARVED_OUT),
            (occurrence_calendar(false), IN_PLACE),
            (occurrence_calendar(true), IN_PLACE),
        ] {
            assert_eq!(
                onto_occurrence(&after, &BOTH, &on_them, &calendar, occurrence),
                CopyZones::Unchanged
            );
        }
        // One edge off the clock is enough to name it.
        let end_apart = single(Some(NEW_YORK), Some(BERLIN));
        assert_eq!(
            onto_occurrence(
                &after,
                &BOTH,
                &end_apart,
                &occurrence_calendar(false),
                IN_PLACE
            ),
            refused(ZoneCarryRefusal::OccurrenceZone)
        );
    }

    /// The order: the row's facts, then a calendar without zones (K7), then
    /// edges already on the zones (silent), then a carve-out (K9) before the
    /// series' zone (E11), then the calendar.
    #[test]
    fn an_occurrence_is_judged_in_order() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        let all_day = EventZoneOpened {
            all_day: true,
            ..single(None, None)
        };
        assert_eq!(
            onto_occurrence(
                &after,
                &BOTH,
                &all_day,
                &occurrence_calendar(false),
                CARVED_OUT
            ),
            refused(ZoneCarryRefusal::AllDay)
        );
        let copy = single(Some(BERLIN), Some(BERLIN));
        let no_zones = EventZoneCalendar {
            time_zones: CalendarZones::NoZone,
            ..occurrence_calendar(false)
        };
        assert_eq!(
            onto_occurrence(&after, &BOTH, &copy, &no_zones, CARVED_OUT),
            CopyZones::Unchanged
        );
        assert_eq!(
            onto_occurrence(
                &after,
                &BOTH,
                &copy,
                &occurrence_calendar(false),
                CARVED_OUT
            ),
            refused(ZoneCarryRefusal::CarvedOut)
        );
        let berlin_only = EventZoneCalendar {
            time_zones: CalendarZones::Only(vec![BERLIN.into()]),
            ..occurrence_calendar(true)
        };
        assert_eq!(
            onto_occurrence(&after, &BOTH, &copy, &berlin_only, IN_PLACE),
            refused(ZoneCarryRefusal::ZoneNotStorable)
        );
        // No zone changed: nothing is said, wherever the occurrence goes.
        assert_eq!(
            onto_occurrence(
                &after,
                &[CarryField::Title],
                &copy,
                &occurrence_calendar(false),
                CARVED_OUT
            ),
            CopyZones::Unchanged
        );
    }

    /// T10 against E11: an occurrence kept on its series' zone that turns
    /// timed gets no zone and no sentence, as its own editor; one carved out
    /// is a single and takes a new event's zone (K12).
    #[test]
    fn an_occurrence_turning_timed() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        let all_day = EventZoneOpened {
            all_day: true,
            ..single(None, None)
        };
        let turning = [CarryField::Start, CarryField::End, CarryField::AllDay];
        assert_eq!(
            onto_occurrence(
                &after,
                &turning,
                &all_day,
                &occurrence_calendar(false),
                IN_PLACE
            ),
            CopyZones::Unchanged
        );
        assert_eq!(
            onto_occurrence(
                &after,
                &turning,
                &all_day,
                &occurrence_calendar(true),
                IN_PLACE
            ),
            changed(Some(NEW_YORK), Some(NEW_YORK))
        );
        assert_eq!(
            onto_occurrence(
                &after,
                &turning,
                &all_day,
                &occurrence_calendar(true),
                CARVED_OUT
            ),
            CopyZones::OnDefault {
                tzid: Some(BERLIN.into()),
                end_tzid: Some(BERLIN.into()),
                reason: ZoneCarryRefusal::CarvedOut,
            }
        );
        // An expanded occurrence keeps its series' rule: still a single,
        // and it takes a new event's zone rather than staying all-day.
        let expanded = EventZoneOpened {
            recurrence: series(None, None).recurrence,
            ..all_day.clone()
        };
        assert_eq!(
            onto_occurrence(
                &after,
                &turning,
                &expanded,
                &occurrence_calendar(true),
                CARVED_OUT
            ),
            CopyZones::OnDefault {
                tzid: Some(BERLIN.into()),
                end_tzid: Some(BERLIN.into()),
                reason: ZoneCarryRefusal::CarvedOut,
            }
        );
    }

    /// K12: a single turning timed whose calendar cannot take the changed
    /// event's zones takes a new event's (E1), none where its calendar
    /// cannot store the device's either; a series stays all-day.
    #[test]
    fn a_single_turning_timed_takes_a_new_events_zone() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        let turning = [CarryField::Start, CarryField::End, CarryField::AllDay];
        let berlin_only = calendar(CalendarZones::Only(vec![BERLIN.into()]), true, true);
        let all_day = EventZoneOpened {
            all_day: true,
            ..single(None, None)
        };
        let ask = |copy: &EventZoneOpened, repeats: bool, at: &str| {
            zones_onto_copy(
                Some(&after),
                &turning,
                repeats,
                copy,
                Some(&berlin_only),
                None,
                &device(at),
            )
        };
        assert_eq!(
            ask(&all_day, false, BERLIN),
            CopyZones::OnDefault {
                tzid: Some(BERLIN.into()),
                end_tzid: Some(BERLIN.into()),
                reason: ZoneCarryRefusal::ZoneNotStorable,
            }
        );
        assert_eq!(
            ask(&all_day, false, TOKYO),
            CopyZones::OnDefault {
                tzid: None,
                end_tzid: None,
                reason: ZoneCarryRefusal::ZoneNotStorable,
            }
        );
        let all_day_series = EventZoneOpened {
            all_day: true,
            ..series(None, None)
        };
        assert_eq!(
            ask(&all_day_series, true, BERLIN),
            refused(ZoneCarryRefusal::ZoneNotStorable)
        );
        // Two clocks where its calendar keeps no end of its own (T4).
        let no_end = calendar(CalendarZones::Every, false, true);
        assert_eq!(
            zones_onto_copy(
                Some(&zones(Some(NEW_YORK), Some(LONDON))),
                &turning,
                false,
                &all_day,
                Some(&no_end),
                None,
                &device(BERLIN),
            ),
            CopyZones::OnDefault {
                tzid: Some(BERLIN.into()),
                end_tzid: Some(BERLIN.into()),
                reason: ZoneCarryRefusal::EndZone,
            }
        );
    }

    /// A single turning timed with a series does not get the series' zones
    /// (K4), but it has times and needs a zone: a new event's (K12, E1),
    /// named as no series (3.8c). A series turning timed with a single stays
    /// refused, all-day.
    #[test]
    fn a_single_turning_timed_with_a_series_takes_a_new_events_zone() {
        let after = zones(Some(NEW_YORK), Some(NEW_YORK));
        let turning = [CarryField::Start, CarryField::End, CarryField::AllDay];
        let all_day = EventZoneOpened {
            all_day: true,
            ..single(None, None)
        };
        let ask = |copy: &EventZoneOpened, repeats: bool, calendar: Option<&EventZoneCalendar>| {
            zones_onto_copy(
                Some(&after),
                &turning,
                repeats,
                copy,
                calendar,
                None,
                &device(BERLIN),
            )
        };
        assert_eq!(
            ask(&all_day, true, None),
            CopyZones::OnDefault {
                tzid: Some(BERLIN.into()),
                end_tzid: Some(BERLIN.into()),
                reason: ZoneCarryRefusal::NotASeries,
            }
        );
        // Its zones only read, or a calendar without zones (K7): as ever.
        let read_only = EventZoneOpened {
            zones_read_only: true,
            ..all_day.clone()
        };
        assert_eq!(
            ask(&read_only, true, None),
            refused(ZoneCarryRefusal::ZonesReadOnly)
        );
        let no_zones = calendar(CalendarZones::NoZone, true, true);
        assert_eq!(ask(&all_day, true, Some(&no_zones)), CopyZones::Unchanged);
        let all_day_series = EventZoneOpened {
            all_day: true,
            ..series(None, None)
        };
        assert_eq!(
            ask(&all_day_series, false, None),
            refused(ZoneCarryRefusal::ASeries)
        );
    }
}
