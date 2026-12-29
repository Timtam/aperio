//! Recognising a copy: "these two rows look like one appointment."
//!
//! Aperio never groups events by itself on a resemblance. The design says why
//! in one sentence — an office full of "Team meeting" at 10:00 would have two
//! different meetings declared one appointment, and a wrong group hides a real
//! commitment behind a copy of something else. So what this module produces is
//! an OFFER, and only the user's confirmation makes a group
//! (`DESIGN-event-groups.md`, Stufe 3).
//!
//! Two questions live here, and they are deliberately not the same one:
//!
//! - [`suggest_group_mate`] answers "which of these is a copy of THAT one" for
//!   someone who has already opened the grouping dialog.
//! - [`find_copy`] answers the question nobody asked — are there
//!   copies in this day at all? — and therefore has to be far more careful:
//!   it speaks unprompted, so a near miss offered every morning is worse than
//!   no offer.
//!
//! Both take rows that already carry a `series_id`: only the row of an
//! occurrence knows which series it belongs to.

use std::collections::HashSet;

use chrono::{DateTime, Utc};

use crate::{normalized_title, EventGroup, SuggestionDecline};

/// The suffix that turns an account id into its meetings-calendar id.
///
/// Aperio's own convention, not a provider's. It lives here because two
/// separate rules read it — the host mints and routes these calendars, and the
/// suggestion rule below refuses to offer their rows — and a suffix understood
/// differently in two places would mean a row one of them drops and the other
/// never pairs.
pub const MEETINGS_CALENDAR_SUFFIX: &str = "::meetings";

/// Whether this calendar is the read-only calendar of an account's meetings.
pub fn is_meeting_calendar(calendar_id: &str) -> bool {
    calendar_id.ends_with(MEETINGS_CALENDAR_SUFFIX)
}

/// One row, reduced to what recognising a copy needs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SuggestibleEvent<'a> {
    pub calendar_id: &'a str,
    /// The id this row would be GROUPED under — the series master.
    pub series_id: &'a str,
    pub title: &'a str,
    pub start: DateTime<Utc>,
    pub all_day: bool,
}

impl<'a> SuggestibleEvent<'a> {
    /// Three conditions, all required:
    ///
    /// - the SAME title, ignoring case, padding and the width of the gaps between
    ///   words — a copy is made by copying, so a near-match is far more often two
    ///   different things than one;
    /// - the SAME start (the same day for all-day rows) — "overlapping" would
    ///   catch the meeting before this one, which is exactly the wrong answer. A
    ///   timed row is never the copy of an all-day one that falls on its day;
    /// - a DIFFERENT calendar — two rows in one calendar are a duplicate to clean
    ///   up, not an appointment that lives in several places.
    fn looks_like(&self, other: &Self) -> bool {
        let same_time = match (self.all_day, other.all_day) {
            (true, true) => self.start.date_naive() == other.start.date_naive(),
            (false, false) => self.start == other.start,
            _ => false,
        };
        if self.calendar_id == other.calendar_id || !same_time {
            return false;
        }
        let title = normalized_title(self.title);
        !title.is_empty() && title == normalized_title(other.title)
    }

    /// The calendar and the id a group knows it by.
    fn place(&self) -> (&'a str, &'a str) {
        (self.calendar_id, self.series_id)
    }
}

/// The row that most looks like a copy of `anchor`, or `None`.
///
/// Ties go to the first candidate in the order the caller supplied, which is
/// the order the user sees. Nothing here writes anything: a suggestion is an
/// offer, and the user's confirmation is what makes a group.
pub(crate) fn suggest_group_mate(
    anchor: &SuggestibleEvent<'_>,
    candidates: &[SuggestibleEvent<'_>],
) -> Option<usize> {
    candidates.iter().position(|one| anchor.looks_like(one))
}

/// Two copies worth offering, among the rows of ONE day, by their positions.
///
/// One day's rows, like the folding rule and for the same reason: a recurring
/// appointment renders a row per day, and across a range its own days would
/// pair up with each other.
///
/// Three rules keep an unprompted offer from becoming noise:
///
/// - the same strict match [`suggest_group_mate`] uses;
/// - never about rows that are already grouped, which is the answer to the
///   question already given;
/// - never about a pair the user has DECLINED. That record is what turns a
///   suggestion into a question asked once instead of a daily interruption,
///   and it is why migration 0037 exists.
///
/// One pair at a time: a day that somehow holds six is a day where something is
/// wrong with the matching, and six offers is not the way to find that out.
///
/// # A meeting row is never offered on a resemblance
///
/// This whole function guesses from a name and a time, which is why its answer
/// is an offer rather than a group. A videoconference meeting is the one row
/// that does not need guessing: it carries the join URL its provider issued,
/// and the meeting-link grouping pairs it on that identity. Offering it here
/// put the two mechanisms in each other's way — Aperio writes the event's own
/// title into the meeting it creates, so "same name, same time" is nearly
/// guaranteed for the wrong reasons.
///
/// Answering that offer wrote a refusal NAMING the meeting, and a refusal is
/// forever. The user was asked the wrong question and their answer was kept.
pub(crate) fn find_copy(
    events: &[SuggestibleEvent<'_>],
    groups: &[EventGroup],
    declines: &[SuggestionDecline],
) -> Option<(usize, usize)> {
    let grouped: HashSet<_> = groups
        .iter()
        .flat_map(|group| &group.members)
        .map(|member| (member.calendar_id.as_str(), member.event_id.as_str()))
        .collect();
    let declined: HashSet<_> = declines
        .iter()
        .filter(|decline| decline.is_declined())
        .flat_map(|decline| {
            let a = (decline.calendar_a.as_str(), decline.event_a.as_str());
            let b = (decline.calendar_b.as_str(), decline.event_b.as_str());
            [(a, b), (b, a)]
        })
        .collect();
    let offerable: Vec<_> = events
        .iter()
        .enumerate()
        .filter(|(_, one)| !is_meeting_calendar(one.calendar_id) && !grouped.contains(&one.place()))
        .collect();
    offerable.iter().enumerate().find_map(|(at, (first, one))| {
        let (second, _) = offerable[at + 1..].iter().find(|(_, other)| {
            one.looks_like(other) && !declined.contains(&(one.place(), other.place()))
        })?;
        Some((*first, *second))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EventGroupMember;

    fn ev<'a>(
        calendar_id: &'a str,
        series_id: &'a str,
        title: &'a str,
        start: &str,
    ) -> SuggestibleEvent<'a> {
        SuggestibleEvent {
            calendar_id,
            series_id,
            title,
            start: start.parse().unwrap(),
            all_day: false,
        }
    }

    fn all_day<'a>(
        calendar_id: &'a str,
        series_id: &'a str,
        title: &'a str,
        start: &str,
    ) -> SuggestibleEvent<'a> {
        SuggestibleEvent {
            all_day: true,
            ..ev(calendar_id, series_id, title, start)
        }
    }

    fn decline(a: (&str, &str), b: (&str, &str)) -> SuggestionDecline {
        SuggestionDecline::new(a, b, "2026-08-09T12:00:00Z")
    }

    fn day() -> Vec<SuggestibleEvent<'static>> {
        vec![
            ev("work", "ev-a", "Wochenplanung", "2026-08-10T08:00:00Z"),
            ev("private", "ev-b", "Wochenplanung", "2026-08-10T08:00:00Z"),
            ev("work", "ev-x", "Zahnarzt", "2026-08-10T11:00:00Z"),
        ]
    }

    fn anchor() -> SuggestibleEvent<'static> {
        ev("work", "ev-a", "Wochenplanung", "2026-08-10T08:00:00Z")
    }

    #[test]
    fn it_finds_the_same_appointment_in_another_calendar() {
        let candidates = [
            ev("private", "ev-x", "Standup", "2026-08-10T08:00:00Z"),
            ev(
                "private",
                "ev-b",
                "  wochenplanung ",
                "2026-08-10T08:00:00Z",
            ),
        ];
        assert_eq!(suggest_group_mate(&anchor(), &candidates), Some(1));
    }

    /// "Overlapping" would happily offer the meeting before this one, which is
    /// the wrong answer in the most ordinary calendar there is.
    #[test]
    fn a_meeting_that_merely_overlaps_is_refused() {
        let candidates = [ev(
            "private",
            "ev-b",
            "Wochenplanung",
            "2026-08-10T07:30:00Z",
        )];
        assert_eq!(suggest_group_mate(&anchor(), &candidates), None);
    }

    /// Two rows in one calendar are a duplicate to clean up, not an
    /// appointment that lives in several places.
    #[test]
    fn a_second_row_in_the_same_calendar_is_refused() {
        let candidates = [ev("work", "ev-b", "Wochenplanung", "2026-08-10T08:00:00Z")];
        assert_eq!(suggest_group_mate(&anchor(), &candidates), None);
    }

    #[test]
    fn a_different_name_at_the_same_time_is_refused() {
        let candidates = [ev("private", "ev-b", "Zahnarzt", "2026-08-10T08:00:00Z")];
        assert_eq!(suggest_group_mate(&anchor(), &candidates), None);
    }

    /// Every untitled row would otherwise look like a copy of every other one.
    #[test]
    fn a_nameless_event_is_never_a_copy() {
        let nameless = SuggestibleEvent {
            title: "   ".into(),
            ..anchor()
        };
        let candidates = [ev("private", "ev-b", "", "2026-08-10T08:00:00Z")];
        assert_eq!(suggest_group_mate(&nameless, &candidates), None);
    }

    #[test]
    fn all_day_rows_agree_on_the_day_not_the_instant() {
        let anchor = all_day("work", "ev-a", "Urlaub", "2026-08-10T00:00:00Z");
        let candidates = [all_day("private", "ev-b", "Urlaub", "2026-08-10T02:00:00Z")];
        assert_eq!(suggest_group_mate(&anchor, &candidates), Some(0));
    }

    /// The day rule belongs to all-day rows alone. A timed row that happens to
    /// fall on the same day is a different appointment, and reading the two as
    /// one is exactly the wrong group this module exists to avoid.
    #[test]
    fn a_timed_row_never_matches_an_all_day_one_on_its_day() {
        let anchor = all_day("work", "ev-a", "Urlaub", "2026-08-10T00:00:00Z");
        let candidates = [ev("private", "ev-b", "Urlaub", "2026-08-10T09:00:00Z")];
        assert_eq!(suggest_group_mate(&anchor, &candidates), None);
    }

    /// Ties go to the order the user sees.
    #[test]
    fn the_first_of_several_wins() {
        let candidates = [
            ev("private", "ev-b", "Wochenplanung", "2026-08-10T08:00:00Z"),
            ev("colleague", "ev-c", "Wochenplanung", "2026-08-10T08:00:00Z"),
        ];
        assert_eq!(suggest_group_mate(&anchor(), &candidates), Some(0));
    }

    #[test]
    fn it_spots_the_copy_in_another_calendar() {
        assert_eq!(find_copy(&day(), &[], &[]), Some((0, 1)));
    }

    /// A meeting carries the join URL its provider issued — an identity — and
    /// the meeting-link grouping pairs it on that. Offering it here asks the
    /// user the wrong question, and their answer is kept forever.
    #[test]
    fn a_videoconference_meeting_is_never_offered_on_a_resemblance() {
        let with_meeting = [
            ev(
                "acc::meetings",
                "vc::m1",
                "Team meeting",
                "2026-08-10T10:00:00Z",
            ),
            ev(
                "shared-team",
                "ev-strange",
                "Team meeting",
                "2026-08-10T10:00:00Z",
            ),
        ];
        assert_eq!(find_copy(&with_meeting, &[], &[]), None);
    }

    #[test]
    fn events_that_are_already_grouped_are_not_offered() {
        let member = |calendar_id: &str, event_id: &str| EventGroupMember {
            calendar_id: calendar_id.into(),
            event_id: event_id.into(),
            title: "Wochenplanung".into(),
            starts_at: "2026-08-10T08:00:00Z".into(),
            added_at: "2026-08-09T12:00:00Z".into(),
        };
        let group = EventGroup {
            id: "g1".into(),
            created_at: "2026-08-09T12:00:00Z".into(),
            updated_at: "2026-08-09T12:00:00Z".into(),
            members: vec![member("work", "ev-a"), member("private", "ev-b")],
        };
        assert_eq!(find_copy(&day(), &[group], &[]), None);
    }

    /// The whole reason the decline is stored: told once, Aperio has to stop.
    #[test]
    fn a_declined_pair_is_never_asked_about_again() {
        let declines = [decline(("work", "ev-a"), ("private", "ev-b"))];
        assert_eq!(find_copy(&day(), &[], &declines), None);
    }

    /// Declined from B's side; offering it again from A's would be the same
    /// question asked twice.
    #[test]
    fn a_decline_counts_whichever_way_round_it_was_made() {
        let declines = [decline(("private", "ev-b"), ("work", "ev-a"))];
        assert_eq!(find_copy(&day(), &[], &declines), None);
    }

    /// A refusal the user has since taken back by grouping the pair BY HAND
    /// does not silence anything.
    #[test]
    fn a_cleared_decline_stops_silencing_the_offer() {
        let mut taken_back = decline(("work", "ev-a"), ("private", "ev-b"));
        taken_back.cleared_at = Some("2026-08-09T13:00:00Z".into());
        assert!(!taken_back.is_declined());
        assert!(find_copy(&day(), &[], &[taken_back]).is_some());
    }

    #[test]
    fn the_strict_match_holds_here_too() {
        let rows = [
            ev("work", "ev-a", "Wochenplanung", "2026-08-10T08:00:00Z"),
            ev("work", "ev-dup", "Wochenplanung", "2026-08-10T08:00:00Z"),
            ev(
                "private",
                "ev-late",
                "Wochenplanung",
                "2026-08-10T09:00:00Z",
            ),
        ];
        assert_eq!(find_copy(&rows, &[], &[]), None);
    }

    #[test]
    fn the_meetings_suffix_is_the_one_the_host_mints() {
        assert!(is_meeting_calendar(&format!(
            "acc-1{MEETINGS_CALENDAR_SUFFIX}"
        )));
        assert!(!is_meeting_calendar("acc-1"));
        assert!(!is_meeting_calendar("meetings::acc-1"));
    }
}
