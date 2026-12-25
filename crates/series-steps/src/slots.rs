//! The slots a new series' deleted and changed occurrences name, and which
//! listed occurrence each one is (269).

use std::collections::HashSet;

use cal_core::{Event, NewEvent};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};

/// How far from a slot an occurrence may start and still be the one
/// it names (269): what an outdated zone table puts between the two.
const MATCH_TOLERANCE: chrono::Duration = chrono::Duration::hours(1);

/// Where an occurrence stands: an instant for a timed series, a day for an
/// all-day one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    At(DateTime<Utc>),
    Day(NaiveDate),
}

/// An occurrence of the new series as the provider listed it, by the slot its
/// rule made it for.
#[derive(Debug, Clone)]
pub struct Occurrence {
    pub id: String,
    pub slot: Slot,
    /// Listed as deleted, where the provider lists such.
    pub deleted: bool,
}

/// An occurrence the series is to keep deleted or changed: its slot as the
/// request spelled it, and the one it is compared by.
#[derive(Debug, Clone)]
pub(crate) struct Wanted {
    pub(crate) asked: DateTime<Utc>,
    pub(crate) slot: Slot,
    /// What the occurrence there becomes; `None` where it is deleted.
    pub(crate) row: Option<Event>,
}

/// The deleted and changed occurrences of a new series that are written again.
/// By default none: any other new event.
#[derive(Debug, Default)]
pub struct Adjustments {
    /// One per day or instant, in order, as the series' occurrences come.
    pub(crate) wanted: Vec<Wanted>,
    /// How many deletions lie in the past and are not (263).
    pub(crate) past: usize,
}

impl Adjustments {
    /// `event`'s deletions from today on, by the clock of `device`
    /// ([`cal_core::deletions_from_today`]), and every changed occurrence it
    /// brings: the surface left those of the past behind.
    pub fn from_today<D: TimeZone>(event: &NewEvent, now: DateTime<Utc>, device: &D) -> Self {
        let asked = event
            .recurrence
            .as_ref()
            .map(|r| r.exceptions.as_slice())
            .unwrap_or_default();
        let parted = cal_core::deletions_from_today(asked, event.all_day, now, device);
        let at = |asked: DateTime<Utc>, row: Option<Event>| Wanted {
            asked,
            slot: if event.all_day {
                Slot::Day(cal_core::all_day_deletion_day(asked, device))
            } else {
                Slot::At(asked)
            },
            row,
        };
        let changed = event.changed_occurrences.iter().filter_map(|row| {
            // The host refuses a create whose rows name no slot.
            let (_, slot) = cal_core::split_override_id(&row.id).ok().flatten()?;
            Some(at(slot, Some(row.clone())))
        });
        let deleted = parted.kept.iter().map(|&asked| at(asked, None));
        let mut wanted: Vec<Wanted> = deleted.chain(changed).collect();
        wanted.sort_by_key(|w| w.slot);
        // The same deletion spelled twice is one; a changed occurrence is
        // never dropped for another.
        wanted.dedup_by(|b, a| a.slot == b.slot && a.row.is_none() && b.row.is_none());
        Self {
            wanted,
            past: parted.past.len(),
        }
    }

    /// Whether nothing is left to write: every deletion lies in the past, and
    /// no occurrence is changed.
    pub fn is_empty(&self) -> bool {
        self.wanted.is_empty()
    }

    /// How many deletions lie in the past.
    pub fn past(&self) -> usize {
        self.past
    }

    /// The windows those occurrences lie in, in order, each wide enough that an
    /// occurrence starting or ending at its edge is listed: a provider may
    /// filter by an occurrence's end at the window's start. One for all of
    /// them, or as many as keep those of each at most `longest` apart. In a
    /// series an earlier try left unfinished (`resumed`), a changed occurrence
    /// may already stand where it was moved to.
    pub(crate) fn windows(
        &self,
        event: &NewEvent,
        resumed: bool,
        longest: Option<chrono::Duration>,
    ) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
        let mut asked: Vec<DateTime<Utc>> = self.wanted.iter().map(|w| w.asked).collect();
        if resumed {
            let moved = self.wanted.iter().filter_map(|w| w.row.as_ref());
            asked.extend(moved.flat_map(|row| [row.start, row.end]));
        }
        asked.sort();
        let mut spans: Vec<(DateTime<Utc>, DateTime<Utc>)> = Vec::new();
        for at in asked {
            match spans.last_mut() {
                Some((first, last)) if longest.is_none_or(|longest| at - *first <= longest) => {
                    *last = at
                }
                _ => spans.push((at, at)),
            }
        }
        let length = (event.end - event.start).max(chrono::Duration::zero());
        let pad = chrono::Duration::days(2);
        spans
            .into_iter()
            .map(|(first, last)| (first - length - pad, last + pad))
            .collect()
    }
}

/// Which listed occurrence each slot of `wanted` names (269), in the order of
/// `wanted`: the one starting there, else the nearest one not yet taken that
/// starts at most [`MATCH_TOLERANCE`] off and closer to the slot than half
/// the way to its neighbours; an all-day slot by its day only. One listed as
/// deleted is the occurrence of its slot all the same: passed over, its
/// neighbour could be taken for it. Where that can happen although — the
/// series lacks occurrences that a listing may leave out, and has several a
/// day ([`near_counts`]) — only the one starting there counts (`near` false).
pub(crate) fn judge(wanted: &[Wanted], listed: &[Occurrence], near: bool) -> Vec<Option<usize>> {
    let mut taken: HashSet<usize> = HashSet::new();
    let mut found: Vec<Option<usize>> = vec![None; wanted.len()];
    // Exact first, so a near one never takes an occurrence another slot names.
    for (w, wanted) in wanted.iter().enumerate() {
        if let Some(index) = listed.iter().position(|o| o.slot == wanted.slot) {
            if taken.insert(index) {
                found[w] = Some(index);
            }
        }
    }
    for (w, wanted) in wanted.iter().enumerate() {
        if found[w].is_some() || !near {
            continue;
        }
        let Slot::At(at) = wanted.slot else {
            continue;
        };
        let mut best: Option<(chrono::Duration, usize)> = None;
        for index in 0..listed.len() {
            if taken.contains(&index) {
                continue;
            }
            let Slot::At(start) = listed[index].slot else {
                continue;
            };
            let off = (start - at).abs();
            if off > MATCH_TOLERANCE {
                continue;
            }
            // Closer than half the way to either neighbour.
            let neighbour_gap = [index.checked_sub(1), Some(index + 1)]
                .into_iter()
                .flatten()
                .filter_map(|n| listed.get(n))
                .filter_map(|other| match other.slot {
                    Slot::At(other) => Some((other - start).abs()),
                    Slot::Day(_) => None,
                })
                .min();
            if neighbour_gap.is_some_and(|gap| off * 2 >= gap) {
                continue;
            }
            if best.is_none_or(|(best_off, _)| off < best_off) {
                best = Some((off, index));
            }
        }
        if let Some((_, index)) = best {
            taken.insert(index);
            found[w] = Some(index);
        }
    }
    found
}

/// Whether an occurrence that starts near a slot can only be the one it names:
/// in a series just made, whose occurrences all stand, by the distance to its
/// neighbours; in one an earlier try `resumed` here deleted from only where
/// its neighbours are a day off, since a gap next to it says nothing.
pub(crate) fn near_counts(event: &NewEvent, resumed: bool) -> bool {
    let rule = event.recurrence.as_ref().map(|r| r.rrule.as_str());
    !resumed || rule.is_none_or(cal_core::at_most_once_a_day)
}

/// Why a slot has no occurrence, for the log: before the series'
/// start, after the last occurrence listed, or between two off the pattern.
pub(crate) fn skip_reason(slot: Slot, event: &NewEvent, listed: &[Occurrence]) -> &'static str {
    let start = if event.all_day {
        Slot::Day(event.start.date_naive())
    } else {
        Slot::At(event.start)
    };
    if slot < start {
        "before-start"
    } else if listed.iter().all(|o| o.slot < slot) {
        "past-end"
    } else {
        "off-pattern"
    }
}

/// A slot as the log names it: an instant, or a day. No id ever: the log is
/// the user's to share.
pub(crate) fn describe_slot(slot: Slot) -> String {
    match slot {
        Slot::At(at) => at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        Slot::Day(day) => day.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn wanted(slots: &[&str]) -> Vec<Wanted> {
        let one = |s: &&str| Wanted {
            asked: at(s),
            slot: Slot::At(at(s)),
            row: None,
        };
        slots.iter().map(one).collect()
    }

    fn listed(slots: &[(&str, bool)]) -> Vec<Occurrence> {
        slots
            .iter()
            .map(|(s, deleted)| Occurrence {
                id: (*s).to_owned(),
                slot: Slot::At(at(s)),
                deleted: *deleted,
            })
            .collect()
    }

    /// Read in one window, or in as many as keep what each asks for within
    /// the length a provider takes; every window reaches from an occurrence's
    /// length before its first deletion to two days past its last.
    #[test]
    fn the_windows_cover_every_deletion() {
        let event: NewEvent = serde_json::from_value(serde_json::json!({
            "title": "Teamrunde",
            "start": "2026-11-02T09:00:00Z",
            "end": "2026-11-03T09:00:00Z",
            "all_day": false,
            "reminders": [],
            "attendees": [],
        }))
        .unwrap();
        let deletions = Adjustments {
            wanted: wanted(&[
                "2026-11-09T09:00:00Z",
                "2026-12-07T09:00:00Z",
                "2026-12-08T09:00:00Z",
                "2027-06-07T09:00:00Z",
            ]),
            past: 0,
        };
        let window = |from: &str, to: &str| (at(from), at(to));
        assert_eq!(
            deletions.windows(&event, false, None),
            [window("2026-11-06T09:00:00Z", "2027-06-09T09:00:00Z")]
        );
        // As far apart as may be is still one window, a day more is not.
        assert_eq!(
            deletions.windows(&event, false, Some(chrono::Duration::days(28))),
            [
                window("2026-11-06T09:00:00Z", "2026-12-09T09:00:00Z"),
                window("2026-12-05T09:00:00Z", "2026-12-10T09:00:00Z"),
                window("2027-06-04T09:00:00Z", "2027-06-09T09:00:00Z"),
            ]
        );
    }

    /// An occurrence an earlier try moved is listed where it was moved to, so
    /// a resumed series is looked at there as well.
    #[test]
    fn a_resumed_series_is_also_listed_where_its_changed_occurrences_went() {
        let row: Event = serde_json::from_value(serde_json::json!({
            "id": "row", "calendar_id": "cal", "title": "Teamrunde",
            "start": "2026-11-20T09:00:00Z", "end": "2026-11-20T10:00:00Z",
            "all_day": false, "reminders": [], "attendees": [],
            "created_at": "2026-10-01T00:00:00Z", "updated_at": "2026-10-01T00:00:00Z",
        }))
        .unwrap();
        let event: NewEvent = serde_json::from_value(serde_json::json!({
            "title": "Teamrunde",
            "start": "2026-11-02T09:00:00Z",
            "end": "2026-11-02T10:00:00Z",
            "all_day": false,
            "reminders": [],
            "attendees": [],
        }))
        .unwrap();
        let mut wanted = wanted(&["2026-11-09T09:00:00Z"]);
        wanted[0].row = Some(row);
        let changed = Adjustments { wanted, past: 0 };
        let first = at("2026-11-07T08:00:00Z");
        assert_eq!(
            changed.windows(&event, false, None),
            [(first, at("2026-11-11T09:00:00Z"))]
        );
        assert_eq!(
            changed.windows(&event, true, None),
            [(first, at("2026-11-22T10:00:00Z"))]
        );
    }

    #[test]
    fn a_slot_names_the_occurrence_there_before_one_near_it() {
        let listed = listed(&[
            ("2026-11-02T08:30:00Z", false),
            ("2026-11-02T09:00:00Z", false),
        ]);
        // The nearer slot does not take the occurrence the other one names.
        let found = judge(
            &wanted(&["2026-11-02T08:50:00Z", "2026-11-02T09:00:00Z"]),
            &listed,
            true,
        );
        assert_eq!(found, [None, Some(1)]);
    }

    /// A deleted one is still the occurrence of its slot: on a resumed run it
    /// is the deletion already made, and its neighbour is not taken for it.
    #[test]
    fn an_hour_off_is_the_one_and_a_deleted_one_is_as_well() {
        let weekly = listed(&[
            ("2026-11-02T10:00:00Z", false),
            ("2026-11-09T09:00:00Z", true),
            ("2026-11-16T10:00:01Z", false),
        ]);
        let slots = wanted(&[
            "2026-11-02T09:00:00Z",
            "2026-11-09T09:00:00Z",
            "2026-11-16T09:00:00Z",
        ]);
        assert_eq!(judge(&slots, &weekly, true), [Some(0), Some(1), None]);

        let half_hourly = listed(&[
            ("2026-11-02T09:00:00Z", true),
            ("2026-11-02T09:30:00Z", false),
        ]);
        let slot = wanted(&["2026-11-02T09:00:00Z"]);
        assert_eq!(judge(&slot, &half_hourly, true), [Some(0)]);
    }

    #[test]
    fn half_the_way_to_a_neighbour_is_too_far() {
        let hourly = listed(&[
            ("2026-11-02T09:00:00Z", false),
            ("2026-11-02T10:00:00Z", false),
        ]);
        let judged = |slot| judge(&wanted(&[slot]), &hourly, true);
        assert_eq!(judged("2026-11-02T09:29:00Z"), [Some(0)]);
        assert_eq!(judged("2026-11-02T09:30:00Z"), [None]);
    }

    /// Half past nine and ten are gone and not listed: nothing tells that
    /// nine is not the deletion at half past nine, a zone table off.
    #[test]
    fn next_to_a_gap_an_earlier_try_made_only_the_exact_one_counts() {
        let half_hourly = listed(&[
            ("2026-11-02T09:00:00Z", false),
            ("2026-11-02T10:30:00Z", false),
        ]);
        let gone = wanted(&["2026-11-02T09:30:00Z"]);
        assert_eq!(judge(&gone, &half_hourly, true), [Some(0)]);
        assert_eq!(judge(&gone, &half_hourly, false), [None]);
        let there = wanted(&["2026-11-02T09:00:00Z"]);
        assert_eq!(judge(&there, &half_hourly, false), [Some(0)]);

        let ruled = |rrule: &str| {
            serde_json::from_value::<NewEvent>(serde_json::json!({
                "title": "Runde",
                "start": "2026-11-02T09:00:00Z",
                "end": "2026-11-02T09:10:00Z",
                "all_day": false,
                "recurrence": { "rrule": rrule, "exceptions": [] },
                "reminders": [],
                "attendees": [],
            }))
            .unwrap()
        };
        let weekly = ruled("FREQ=WEEKLY;BYDAY=MO");
        let several = ruled("FREQ=DAILY;BYHOUR=9,10");
        assert!(near_counts(&weekly, true) && near_counts(&several, false));
        assert!(!near_counts(&several, true));
    }
}
