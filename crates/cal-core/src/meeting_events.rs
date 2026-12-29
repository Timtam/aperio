//! Hiding a provider-side meeting that already has a calendar entry.
//!
//! A videoconference account contributes a read-only calendar of its own
//! meetings, so a meeting created in the provider's web UI — which has no
//! calendar entry anywhere — still shows up. But most meetings DO have one:
//! Aperio's own event, or the invitation Outlook wrote. Left alone, those
//! appear twice.
//!
//! The filter is the **join URL**, and that choice is the whole point. It is
//! what the provider issued, what the event carries, and what identifies the
//! meeting to everyone involved — an exact key, not a resemblance. Matching on
//! title and time instead would be worse than it looks: Aperio writes the
//! event's own title into the meeting it creates, so title equality carries
//! almost no evidence, and the times drift apart precisely when an event is
//! moved, which is when a user most wants the two seen as one.
//!
//! Which rows a day holds is the question, and an adapter asked for one calendar cannot
//! know what the others hold. The rule therefore takes the day.

use crate::conferencing::{detect_conference, ConferenceSources};

/// The suffix that turns an account id into its meetings-calendar id.
///
/// Aperio's own convention, not a provider's: the host mints and routes these calendars,
/// and the rules here tell their rows apart by it.
pub const MEETINGS_CALENDAR_SUFFIX: &str = "::meetings";

/// Whether this calendar is the read-only calendar of an account's meetings.
pub fn is_meeting_calendar(calendar_id: &str) -> bool {
    calendar_id.ends_with(MEETINGS_CALENDAR_SUFFIX)
}

/// The least a row needs for the duplicate filter.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MeetingRow<'a> {
    pub calendar_id: &'a str,
    /// Its join URL ([`join_url_of`]).
    pub link: Option<&'a str>,
    /// Whether this row is already a member of a group.
    ///
    /// A grouped meeting row must NOT be dropped: the folding is what hides it
    /// then, and it hides it while COUNTING it — the row says "2×" and the
    /// group can be opened. Dropped first, the count would be a lie about a
    /// row that is not there.
    ///
    /// This is also the transition. As automatic grouping spreads, the filter
    /// quietly stops applying to the pairs it covers, and what is left is the
    /// case it was written for: a meeting whose partner is not in view.
    pub grouped: bool,
}

/// The join URL a row carries, or `None`.
///
/// The same reading the detection gives, because it IS the detection: two
/// readers that disagreed would mean a row this filter drops and the
/// meeting-link grouping never pairs — the duplicate gone with nothing to say
/// where.
pub fn join_url_of(location: Option<&str>, description: Option<&str>) -> Option<String> {
    detect_conference(&ConferenceSources {
        provider_field: None,
        icalendar_conference: &[],
        vendor_properties: &[],
        location,
        description,
    })
    .map(|link| link.join_url)
}

/// Which rows survive the duplicate filter, as positions in the input.
///
/// Order-independent and stable: real events are never dropped, only the
/// synthesized ones, and only when something else in view already shows that
/// exact meeting.
pub(crate) fn without_duplicate_meetings(rows: &[MeetingRow<'_>]) -> Vec<usize> {
    // The links REAL events carry: a second synthesized event for the same
    // meeting (two accounts on one site, say) must not suppress the first.
    let claimed: std::collections::HashSet<&str> = rows
        .iter()
        .filter(|row| !is_meeting_calendar(row.calendar_id))
        .filter_map(|row| row.link)
        .collect();
    let stays = |row: &MeetingRow<'_>| {
        !is_meeting_calendar(row.calendar_id)
            || row.grouped
            || row.link.is_none_or(|link| !claimed.contains(link))
    };
    (0..rows.len()).filter(|at| stays(&rows[*at])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOIN: &str = "https://example.webex.com/meet/j.doe";
    const OTHER: &str = "https://example.webex.com/meet/a.other";

    fn row<'a>(calendar_id: &'a str, link: Option<&'a str>) -> MeetingRow<'a> {
        MeetingRow {
            calendar_id,
            link,
            grouped: false,
        }
    }

    #[test]
    fn a_meeting_whose_entry_is_in_view_is_dropped() {
        let rows = [
            row("work", Some(JOIN)),
            row("acc::meetings", Some(JOIN)),
            row("work", None),
        ];
        assert_eq!(without_duplicate_meetings(&rows), vec![0, 2]);
    }

    /// A meeting created in the provider's web UI has no calendar entry
    /// anywhere. Dropping it would lose an appointment the user really has.
    #[test]
    fn a_meeting_with_no_entry_in_view_stays() {
        let rows = [row("work", Some(OTHER)), row("acc::meetings", Some(JOIN))];
        assert_eq!(without_duplicate_meetings(&rows), vec![0, 1]);
    }

    /// The folding is what hides a GROUPED meeting, and it hides it while
    /// counting it. Dropped first, the "2×" mark would describe a row that is
    /// not there.
    #[test]
    fn a_grouped_meeting_is_never_dropped() {
        let mut meeting = row("acc::meetings", Some(JOIN));
        meeting.grouped = true;
        let rows = [row("work", Some(JOIN)), meeting];
        assert_eq!(without_duplicate_meetings(&rows), vec![0, 1]);
    }

    /// Real events are never dropped, whatever else is in view.
    #[test]
    fn two_real_events_sharing_a_link_both_stay() {
        let rows = [row("work", Some(JOIN)), row("private", Some(JOIN))];
        assert_eq!(without_duplicate_meetings(&rows), vec![0, 1]);
    }

    /// A second synthesized row for the same meeting — two accounts on one
    /// site — must not suppress the first. Only a REAL event claims a link.
    #[test]
    fn one_meeting_row_never_suppresses_another() {
        let rows = [
            row("acc-a::meetings", Some(JOIN)),
            row("acc-b::meetings", Some(JOIN)),
        ];
        assert_eq!(without_duplicate_meetings(&rows), vec![0, 1]);
    }

    #[test]
    fn a_window_with_no_links_at_all_is_untouched() {
        let rows = [row("work", None), row("acc::meetings", None)];
        assert_eq!(without_duplicate_meetings(&rows), vec![0, 1]);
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
