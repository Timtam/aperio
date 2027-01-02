//! What a VEVENT says that Aperio writes no line of.
//!
//! A save replaces the event's whole resource and builds the VEVENT anew
//! ([`crate::mapping`]), so what Aperio does not know would be gone: that the time
//! stays free, that the event is private, an attachment, the app that made it. It
//! goes back as the server's own text.

use std::ops::Range;

use cal_core::event_diff::EventField;

use crate::ical_raw::{
    component_lines, component_ranges, insert_before_end, line_ending, vtimezone_tzid,
};

/// Written by Aperio, or taken along from the server's copy elsewhere: the people with
/// what belongs to an invitation, and the alarms.
const ELSEWHERE: [&str; 20] = [
    "UID",
    "DTSTAMP",
    "LAST-MODIFIED",
    "SUMMARY",
    "DESCRIPTION",
    "LOCATION",
    "DTSTART",
    "DTEND",
    "DURATION",
    "RRULE",
    "EXDATE",
    "RECURRENCE-ID",
    // iCloud mails the guests about it.
    "COLOR",
    "ORGANIZER",
    "ATTENDEE",
    "SEQUENCE",
    "STATUS",
    "X-APPLE-DEFAULT-ALARM",
    "VALARM",
    "VTIMEZONE",
];

/// Whether `name` says more about one of the `changed` fields, and would say it of what
/// stood there before.
fn is_of_a_change(name: &str, changed: &[EventField]) -> bool {
    use EventField::*;
    let of: &[EventField] = match name {
        "GEO"
        | "STRUCTURED-LOCATION"
        | "VLOCATION"
        | "X-APPLE-STRUCTURED-LOCATION"
        | "X-APPLE-TRAVEL-DURATION"
        | "X-APPLE-TRAVEL-START" => &[Location],
        "STYLED-DESCRIPTION" | "X-ALT-DESC" => &[Description],
        "X-MICROSOFT-CDO-ALLDAYEVENT" => &[AllDay],
        "EXRULE" | "RDATE" => &[Start, End, AllDay, Zone, EndZone, Recurrence],
        _ => &[],
    };
    of.iter().any(|field| changed.contains(field))
}

/// Which VEVENT the parts go into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carry {
    /// The one they stand in.
    SameEvent,
    /// One date of the series they stand in, which gets a VEVENT of its own.
    NewOccurrence,
}

/// What a VEVENT of the server says beyond what Aperio writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForeignParts {
    lines: String,
    components: String,
}

impl ForeignParts {
    /// Those of `vevent`, over which an edit writes that `changed` these fields.
    pub fn of(vevent: &str, changed: &[EventField], carry: Carry) -> Self {
        let goes_along = |name: &str| {
            let of_the_series = matches!(name, "CREATED" | "EXRULE" | "RDATE");
            !ELSEWHERE.contains(&name)
                && !is_of_a_change(name, changed)
                && !(of_the_series && carry == Carry::NewOccurrence)
        };
        let text = |range: Range<usize>| {
            let text = &vevent[range];
            match line_ending(text) {
                "\n" => text.replace('\n', "\r\n"),
                _ => text.to_owned(),
            }
        };
        let lines = component_lines(vevent).into_iter();
        let lines = lines.filter(|line| goes_along(&line.name));
        let components = children(vevent).into_iter();
        let components = components.filter(|(name, _)| goes_along(name));
        Self {
            lines: lines.map(|line| text(line.range)).collect(),
            components: components.map(|(_, range)| text(range)).collect(),
        }
    }

    /// The definitions in `body` of the zones the parts name.
    pub fn zones(&self, body: &str) -> String {
        let block = format!("BEGIN:VEVENT\r\n{}END:VEVENT\r\n", self.lines);
        let lines = component_lines(&block);
        let named = |tzid: &str| lines.iter().any(|line| line.param("TZID") == Some(tzid));
        let blocks = component_ranges(body, "VTIMEZONE").into_iter();
        let blocks = blocks.map(|range| &body[range]);
        blocks
            .filter(|block| vtimezone_tzid(block).is_some_and(|tzid| named(&tzid)))
            .collect()
    }

    /// `vevent`, as Aperio writes it, with the parts in it.
    pub fn put_into(&self, vevent: &str) -> String {
        // Properties come before any nested component (RFC 5545 §3.6.1).
        let at = match children(vevent).first() {
            Some((_, first)) => first.start,
            None => insert_before_end(vevent, "\0").find('\0').unwrap_or(0),
        };
        let with_lines = format!("{}{}{}", &vevent[..at], self.lines, &vevent[at..]);
        insert_before_end(&with_lines, &self.components)
    }
}

/// The components right inside the one `block` holds, by name.
fn children(block: &str) -> Vec<(String, Range<usize>)> {
    let mut out = Vec::new();
    let mut open: Vec<(String, usize)> = Vec::new();
    let mut at = 0;
    for line in block.split_inclusive('\n') {
        // A line that goes on from the one before starts with a space.
        let marker = line.trim_end_matches(['\r', '\n']);
        let start = at;
        at += line.len();
        if let Some(name) = marker.strip_prefix("BEGIN:") {
            open.push((name.to_ascii_uppercase(), start));
        } else if marker.starts_with("END:") {
            if let Some((name, from)) = open.pop() {
                if open.len() == 1 {
                    out.push((name, from..at));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEIRS: &str = "BEGIN:VEVENT\r\nUID:a\r\nDTSTART;TZID=Europe/Berlin:20260601T090000\r\n\
DURATION:PT1H\r\nCREATED:20260101T000000Z\r\nTRANSP:TRANSPARENT\r\nCLASS:PRIVATE\r\n\
X-APPLE-CREATOR-IDENTITY:com.apple.mobilecal\r\n\
X-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-TITLE=\"Hall, left\":geo:52.5,1\r\n 3.4\r\n\
X-ALT-DESC;FMTTYPE=text/html:<b>Hi</b>\r\nRDATE;TZID=Europe/Berlin:20260603T090000\r\n\
SUMMARY:Sync\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\n\
BEGIN:VLOCATION\r\nUID:b\r\nNAME:Hall\r\nEND:VLOCATION\r\n\
BEGIN:PARTICIPANT\r\nUID:c\r\nEND:PARTICIPANT\r\nEND:VEVENT\r\n";

    const OURS: &str = "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Sync 2\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nEND:VALARM\r\nEND:VEVENT\r\n";

    fn kept(changed: &[EventField], carry: Carry) -> String {
        ForeignParts::of(THEIRS, changed, carry).put_into(OURS)
    }

    #[test]
    fn what_aperio_does_not_write_goes_back_as_it_stood() {
        let expected = "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Sync 2\r\n\
CREATED:20260101T000000Z\r\nTRANSP:TRANSPARENT\r\nCLASS:PRIVATE\r\n\
X-APPLE-CREATOR-IDENTITY:com.apple.mobilecal\r\n\
X-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-TITLE=\"Hall, left\":geo:52.5,1\r\n 3.4\r\n\
X-ALT-DESC;FMTTYPE=text/html:<b>Hi</b>\r\nRDATE;TZID=Europe/Berlin:20260603T090000\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nEND:VALARM\r\n\
BEGIN:VLOCATION\r\nUID:b\r\nNAME:Hall\r\nEND:VLOCATION\r\n\
BEGIN:PARTICIPANT\r\nUID:c\r\nEND:PARTICIPANT\r\nEND:VEVENT\r\n";
        assert_eq!(kept(&[EventField::Title], Carry::SameEvent), expected);
    }

    #[test]
    fn what_describes_a_field_goes_with_it() {
        let moved = kept(&[EventField::Location], Carry::SameEvent);
        assert!(!moved.contains("LOCATION"), "{moved}");
        assert!(moved.contains("X-ALT-DESC") && moved.contains("RDATE"));
        let told = kept(&[EventField::Description], Carry::SameEvent);
        assert!(!told.contains("X-ALT-DESC") && told.contains("VLOCATION"));
        for field in [EventField::Start, EventField::Recurrence] {
            assert!(!kept(&[field], Carry::SameEvent).contains("RDATE"));
        }
    }

    #[test]
    fn one_date_of_a_series_is_as_free_and_as_private_as_the_series() {
        let date = kept(&[], Carry::NewOccurrence);
        assert!(date.contains("TRANSP") && date.contains("CLASS"), "{date}");
        assert!(!date.contains("CREATED") && !date.contains("RDATE"));
    }

    #[test]
    fn the_zones_of_what_goes_back_come_from_the_body() {
        let zone = |tzid: &str| format!("BEGIN:VTIMEZONE\r\nTZID:{tzid}\r\nEND:VTIMEZONE\r\n");
        let body = format!("{}{}{THEIRS}", zone("Asia/Tokyo"), zone("Europe/Berlin"));
        let parts = ForeignParts::of(THEIRS, &[], Carry::SameEvent);
        assert_eq!(parts.zones(&body), zone("Europe/Berlin"));
        let parts = ForeignParts::of(THEIRS, &[EventField::Start], Carry::SameEvent);
        assert_eq!(parts.zones(&body), "");
    }

    #[test]
    fn bare_line_feeds_become_the_endings_aperio_writes() {
        let theirs = THEIRS.replace("\r\n", "\n");
        let parts = ForeignParts::of(&theirs, &[], Carry::SameEvent);
        assert_eq!(parts, ForeignParts::of(THEIRS, &[], Carry::SameEvent));
    }

    #[test]
    fn an_event_without_any_stays_as_it_is_written() {
        let parts = ForeignParts::of(OURS, &[], Carry::SameEvent);
        assert_eq!(parts.put_into(OURS), OURS);
        let bare = "BEGIN:VEVENT\r\nUID:a\r\nEND:VEVENT\r\n";
        let parts = ForeignParts::of(THEIRS, &[], Carry::SameEvent);
        let with = parts.put_into(bare);
        assert!(
            with.starts_with("BEGIN:VEVENT\r\nUID:a\r\nCREATED:"),
            "{with}"
        );
        assert!(
            with.ends_with("END:PARTICIPANT\r\nEND:VEVENT\r\n"),
            "{with}"
        );
    }
}
