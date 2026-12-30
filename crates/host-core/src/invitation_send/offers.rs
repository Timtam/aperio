//! What the guests of an event invited by a file are offered once a save stands
//! (DESIGN-invitation-file.md, E11 and stage 7).

use cal_core::attendee::{parse, same_address};
use cal_core::series_clock::{canonical_zone, series_clock_zone};
use cal_core::{split_override_id, Event};

use super::{InvitationToSend, OccurrenceCalledOff, OfferedMail};
use crate::event_edit::{EventWritten, WrittenPart};
use crate::invitation_mail::addressed;

/// Whether the guests of `event` hear of it by the mails Aperio offers to send.
pub(crate) fn tells_by_file(event: &Event) -> bool {
    event.invites_by_file && !event.organized_elsewhere && has_guests(event)
}

/// Whether it has guests a mail reaches.
fn has_guests(event: &Event) -> bool {
    !addressed(&event.attendees).is_empty()
}

/// The mails there are to send after `written`, one after the other. `row` is what the
/// editor was opened on, an occurrence by its own id; `None` for something new.
pub(crate) fn after_save(written: &EventWritten, row: Option<&Event>) -> Vec<InvitationToSend> {
    let saved = &written.saved;
    let (Some(row), Some(stood)) = (row, &written.stood) else {
        return of_event(saved, None);
    };
    match written.part {
        WrittenPart::Occurrence => of_occurrence(written, stood, row),
        // The guests of the series hear of the gap first, once there is one: what they are
        // sent is made from the series as its provider has it. Then of the event that
        // stands for it.
        WrittenPart::OfItsOwn => {
            let has_gap = saved.original_left_in.is_none() && saved.pending.is_none();
            let gap = (has_gap && tells_by_file(row))
                .then(|| InvitationToSend::new(row, OfferedMail::Update));
            gap.into_iter().chain(of_event(saved, None)).collect()
        }
        WrittenPart::Rest => Vec::new(),
        WrittenPart::New | WrittenPart::FromFirst | WrittenPart::Whole => {
            of_event(saved, Some(stood))
        }
    }
}

/// An event saved as a whole. Whoever was taken off it is told so, also where its provider
/// invites from now on: that one never invited them, and so never tells them. Then the
/// others get the invitation, where none of them had one by file, or what is new.
fn of_event(saved: &Event, before: Option<&Event>) -> Vec<InvitationToSend> {
    let before = before.filter(|it| it.invites_by_file);
    let off = before.map_or_else(Vec::new, |before| taken_off(saved, before));
    let off = (!off.is_empty()).then(|| InvitationToSend {
        to: off,
        ..InvitationToSend::new(saved, OfferedMail::Cancel)
    });
    let next = match before.filter(|it| has_guests(it)) {
        _ if !tells_by_file(saved) => None,
        None => Some(OfferedMail::Invite),
        Some(before) => is_news(saved, before).then_some(OfferedMail::Update),
    };
    let next = next.map(|offer| InvitationToSend::new(saved, offer));
    off.into_iter().chain(next).collect()
}

/// One occurrence changed in its series. The update carries the series, for its guests and
/// for those the occurrence has alone. Whoever was taken off the occurrence is told first
/// that it is off: the update, which leaves it out of their series, does not say so.
fn of_occurrence(written: &EventWritten, stood: &Event, row: &Event) -> Vec<InvitationToSend> {
    let EventWritten { sent, saved, .. } = written;
    let is_by_file = stood.invites_by_file || saved.invites_by_file;
    let is_occurrence = matches!(split_override_id(&saved.id), Ok(Some(_)));
    if !is_by_file || !is_occurrence || stood.organized_elsewhere {
        return Vec::new();
    }
    let off = taken_off(saved, stood);
    let called_off = written.occurrence.filter(|_| !off.is_empty()).map(|slot| {
        let without = Event {
            attendees: off.clone(),
            ..stood.clone()
        };
        InvitationToSend {
            to: off,
            occurrence: Some(OccurrenceCalledOff {
                slot,
                row: Box::new(without),
            }),
            ..InvitationToSend::new(row, OfferedMail::Cancel)
        }
    });
    // What was read may have no zone, or another name for it: only what the editor wrote
    // tells whether it is on another clock now (E14).
    let is_news = differs(saved, stood) || !stood.all_day && clocks(sent) != clocks(stood);
    let update = (is_news && (has_guests(saved) || has_guests(stood)))
        .then(|| InvitationToSend::new(row, OfferedMail::Update));
    called_off.into_iter().chain(update).collect()
}

/// Whether the guests see something new.
fn is_news(saved: &Event, before: &Event) -> bool {
    differs(saved, before)
        || saved.recurrence != before.recurrence
        || !saved.all_day && clocks(saved) != clocks(before)
}

/// Whether an event says or takes something else, apart from its rule and its zones.
fn differs(saved: &Event, before: &Event) -> bool {
    let text = |it: &Option<String>| it.clone().unwrap_or_default();
    saved.title != before.title
        || (saved.start, saved.end, saved.all_day) != (before.start, before.end, before.all_day)
        || text(&saved.location) != text(&before.location)
        || text(&saved.description) != text(&before.description)
        || saved.attendees != before.attendees
}

/// The clocks it begins and ends on: another name of the same zone is none.
fn clocks(event: &Event) -> [Option<&str>; 2] {
    [&event.tzid, &event.end_tzid].map(|zone| {
        let zone = series_clock_zone(zone.as_deref())?;
        Some(canonical_zone(zone).unwrap_or(zone))
    })
}

/// The guests of `before` with a mail address whom `saved` no longer has.
fn taken_off(saved: &Event, before: &Event) -> Vec<String> {
    let is_kept = |entry: &String| {
        let address = parse(entry).1;
        let mut now = saved.attendees.iter();
        now.any(|kept| same_address(&parse(kept).1, &address))
    };
    let mut off = addressed(&before.attendees);
    off.retain(|entry| !is_kept(entry));
    off
}
