//! Shared parsing for the attendee strings the UI collects.
//!
//! Aperio models attendees as a flat `Vec<String>` where each entry is
//! either `"Display Name <email@host>"` (the form the contact picker emits)
//! or a bare `"email@host"` (free-form entry). Every calendar adapter has to
//! turn that into its own wire shape — EWS `<t:Mailbox>` (Name + EmailAddress),
//! CalDAV `ATTENDEE;CN=..:mailto:..`, Google `{email, displayName}`, Graph
//! `emailAddress.{address,name}`. Centralising the split here keeps those four
//! mappings consistent instead of each re-inventing a parser.
//!
//! # The organizer is never an invitee (decision 67a)
//!
//! Providers list the organizer among the attendees: Exchange as a row with
//! the response "Organizer", Google with `organizer: true`, Graph with the
//! response "organizer", CalDAV as an `ATTENDEE` equal to `ORGANIZER`. Read
//! as an invitee, an appointment the user made alone looked like a meeting:
//! the editors offered to notify, and Exchange refused the save because the
//! only recipient was the sender. So the rule lives here, once:
//!
//! - On read, [`people_from_read`] drops the organizer's row from both the
//!   editable list and the responses. Each adapter hands it the provider's
//!   explicit per-row flag; without one, an exact match of the normalised
//!   address with the organizer counts. An unknown organizer drops nothing.
//! - Only an event the connected account organizes may notify anyone
//!   (decision 70a). The adapter says whether it does, from the provider's
//!   own statement; [`people_from_read`] turns that into
//!   [`Event::organized_elsewhere`].
//! - On write, [`guard_update`] and [`guard_create`] keep the organizer out of
//!   what goes to the provider, clear a send intent nobody may act on, and
//!   (decision 71a) tell the adapter to leave the provider's list alone when
//!   the edit did not change it.
//!
//! [`Event::organized_elsewhere`]: crate::Event::organized_elsewhere

use serde::{Deserialize, Serialize};

use crate::{
    split_override_id, AttendeeResponse, AttendeeStatus, Calendar, Event, InvitationImport,
    NewEvent,
};

/// An address in the one spelling comparisons use: trimmed, without a
/// leading `mailto:` in any case, and lower-cased.
pub fn normalize_address(address: &str) -> String {
    let trimmed = address.trim();
    let bare = match trimmed.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("mailto:") => &trimmed[7..],
        _ => trimmed,
    };
    bare.trim().to_lowercase()
}

/// The editable form of one attendee: `"Name <email>"` when the trimmed name
/// says something the address does not, otherwise the bare address. The
/// inverse of [`parse`].
pub fn format(name: Option<&str>, email: &str) -> String {
    match name.map(str::trim).filter(|n| !n.is_empty() && *n != email) {
        Some(name) => format!("{name} <{email}>"),
        None => email.to_string(),
    }
}

/// One attendee row as a provider reports it, in core terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadAttendee {
    pub email: String,
    pub name: Option<String>,
    pub status: AttendeeStatus,
    /// The provider marks this row as the organizer's own.
    pub is_organizer: bool,
}

/// Who an event involves, as the rules above read it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EventPeople {
    pub organizer: Option<String>,
    /// The invitees, in the editable form: never the organizer.
    pub attendees: Vec<String>,
    /// The invitees' responses, in the same order: never the organizer's.
    pub attendee_responses: Vec<AttendeeResponse>,
    /// Someone other than the connected account organizes the event, or an
    /// organizer is named and the provider does not say it is the account
    /// (see [`organized_elsewhere`]).
    pub organized_elsewhere: bool,
}

/// The read rule: the event's people without the organizer among them.
///
/// `organizer` is the provider's organizer address, if it names one. A row is
/// the organizer's when the provider flags it, or when its normalised address
/// equals the organizer's. When the provider names no organizer, the address
/// of the one flagged row stands in for it; with several flagged rows it stays
/// unknown. Rows without an address are skipped; the others keep their order.
///
/// `organized_by_me` is the provider's own statement that the connected
/// account organizes the event: `Some(true)` or `Some(false)` when it says,
/// `None` when it cannot. See [`organized_elsewhere`] for how it counts.
pub fn people_from_read(
    organizer: Option<String>,
    organized_by_me: Option<bool>,
    rows: impl IntoIterator<Item = ReadAttendee>,
) -> EventPeople {
    let rows: Vec<ReadAttendee> = rows
        .into_iter()
        .filter(|r| !r.email.trim().is_empty())
        .collect();
    let organizer = organizer.filter(|o| !o.trim().is_empty()).or_else(|| {
        let mut flagged = rows.iter().filter(|r| r.is_organizer);
        match (flagged.next(), flagged.next()) {
            (Some(only), None) => Some(only.email.clone()),
            _ => None,
        }
    });
    let organizer_address = organizer.as_deref().map(normalize_address);
    let mut people = EventPeople {
        organized_elsewhere: organized_elsewhere(organizer.as_deref(), organized_by_me),
        organizer,
        ..EventPeople::default()
    };
    for row in rows {
        let is_organizer = row.is_organizer
            || organizer_address.as_deref() == Some(normalize_address(&row.email).as_str());
        if is_organizer {
            continue;
        }
        let name = row.name.filter(|n| !n.trim().is_empty());
        people.attendees.push(format(name.as_deref(), &row.email));
        people.attendee_responses.push(AttendeeResponse {
            email: row.email,
            name,
            status: row.status,
        });
    }
    people
}

/// Whether someone other than the connected account organizes an event.
///
/// The provider's answer counts first: `Some(true)` is the account's own,
/// `Some(false)` is someone else's, even when the provider names no organizer
/// address. Without an answer, an event with an organizer counts as organized
/// elsewhere, because only the organizer may notify anyone and an unconfirmed
/// claim notifies nobody; an event with no organizer is the account's own (a
/// plain appointment).
pub fn organized_elsewhere(organizer: Option<&str>, organized_by_me: Option<bool>) -> bool {
    match organized_by_me {
        Some(mine) => !mine,
        None => organizer.is_some_and(|o| !o.trim().is_empty()),
    }
}

/// Whether two addresses name the same mailbox, as the rules above compare
/// them (see [`normalize_address`]). Empty addresses name nobody.
pub fn same_address(a: &str, b: &str) -> bool {
    let a = normalize_address(a);
    !a.is_empty() && a == normalize_address(b)
}

/// `attendees` without the entries whose address is the organizer's.
/// Unchanged when the organizer is unknown.
pub fn without_organizer(attendees: &[String], organizer: Option<&str>) -> Vec<String> {
    let Some(organizer) = organizer.map(normalize_address).filter(|o| !o.is_empty()) else {
        return attendees.to_vec();
    };
    attendees
        .iter()
        .filter(|entry| normalize_address(&parse(entry).1) != organizer)
        .cloned()
        .collect()
}

/// Whether two attendee lists invite the same people: the same normalised
/// addresses, in any order. Display names and spelling do not count.
pub fn same_invitees(a: &[String], b: &[String]) -> bool {
    let set = |list: &[String]| {
        let mut addresses: Vec<String> = list
            .iter()
            .map(|entry| normalize_address(&parse(entry).1))
            .filter(|address| !address.is_empty())
            .collect();
        addresses.sort();
        addresses.dedup();
        addresses
    };
    set(a) == set(b)
}

/// What an update does with the invitee list the provider holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InviteeWrite {
    /// Leave the provider's list exactly as it is (decision 71a).
    Keep,
    /// Write the edit's list: the invitees in it stay or are added, the
    /// others are removed.
    Replace,
    /// Remove every invitee (decision 74a).
    Clear,
}

/// Decide [`InviteeWrite`] for an update against the list the provider holds
/// right now. `now` is the edit's list, `current` the provider's; neither
/// holds the organizer. `event` carries the host's flags
/// ([`Event::keep_attendees`], [`Event::clear_attendees`]).
///
/// The same invitees, or the host's keep flag, keep the list. An edit with
/// nobody left clears it only when the host confirmed the removal
/// ([`guard_update`] saw invitees in the cached read): an empty list alone
/// uninvites nobody, so an event read without its invitees cannot empty the
/// provider's list by accident.
pub fn invitee_write(event: &Event, now: &[String], current: &[String]) -> InviteeWrite {
    if event.keep_attendees || same_invitees(now, current) {
        return InviteeWrite::Keep;
    }
    let nobody_now = now
        .iter()
        .all(|entry| normalize_address(&parse(entry).1).is_empty());
    if nobody_now {
        return if event.clear_attendees {
            InviteeWrite::Clear
        } else {
            InviteeWrite::Keep
        };
    }
    InviteeWrite::Replace
}

/// The write rule for an update, run by the host before the adapter sees the
/// event. `read` is the event as it was last read, when the host has it.
///
/// - The organizer leaves the attendee list, and the responses.
/// - The send intent survives only for an event the account organizes, with
///   someone else invited, or with invitees just removed, who may be told
///   (decision 74a).
/// - When `read` shows the same invitees, [`Event::keep_attendees`] tells the
///   adapter to leave the provider's list as it is (decision 71a), so a title
///   or time change never rewrites who is invited.
/// - When the edit removed every invitee `read` shows,
///   [`Event::clear_attendees`] tells the adapter to write the list empty,
///   which it never does for an empty list alone.
pub fn guard_update(event: &mut Event, read: Option<&Event>) {
    let organizer = event.organizer.clone();
    event.attendees = without_organizer(&event.attendees, organizer.as_deref());
    if let Some(organizer) = organizer.as_deref().map(normalize_address) {
        event
            .attendee_responses
            .retain(|r| normalize_address(&r.email) != organizer);
    }
    let before = read.map(|read| without_organizer(&read.attendees, read.organizer.as_deref()));
    event.keep_attendees = before
        .as_deref()
        .is_some_and(|before| same_invitees(before, &event.attendees));
    event.clear_attendees =
        event.attendees.is_empty() && before.as_deref().is_some_and(|before| !before.is_empty());
    // Of an occurrence nobody has changed before no copy is known here. It is compared once
    // more with what its provider holds, which tells whether its last guest went.
    let unseen = read.is_none() && matches!(split_override_id(&event.id), Ok(Some(_)));
    event.send_invitations &= !event.organized_elsewhere
        && (!event.attendees.is_empty() || event.clear_attendees || unseen);
    // A meeting whose invitations the user sends as a file asks its provider
    // for nothing (DESIGN-invitation-file.md): not the edit that says so, and
    // not the one that takes its last guest away, whatever way that edit
    // names — nobody was invited through the provider to be told now.
    if event.invites_by_file || (event.clear_attendees && read.is_some_and(|r| r.invites_by_file)) {
        event.send_invitations = false;
    }
}

/// Who gets mail from the provider with a write of an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum MailTo {
    /// Whoever is in it.
    Guests,
    /// The one who invited you: that you do not come.
    Organizer,
}

/// Who gets mail from the provider when you answer the invitation `row`. A calendar that
/// is not known (`None`) may mail anybody.
pub fn mail_with_answer(calendar: Option<&Calendar>, row: &Event) -> Option<MailTo> {
    let mails = calendar.is_none_or(|calendar| calendar.supports_scheduling);
    (mails && !row.scheduling_silenced).then_some(MailTo::Organizer)
}

/// Who gets mail from the provider when `row`, as it stands there, is saved as `edit`,
/// or deleted (`None`). `asked`: the user wants the guests to be told. What is said
/// before a write is [`attendee_notice`](crate::attendee_notice).
///
/// A calendar that is not known (`None`) may mail anybody.
pub fn mail_with(
    calendar: Option<&Calendar>,
    row: &Event,
    edit: Option<&Event>,
    asked: bool,
) -> Option<MailTo> {
    let by_file = edit.unwrap_or(row).invites_by_file;
    if by_file || row.scheduling_silenced {
        return None;
    }
    if row.organized_elsewhere {
        let declines = calendar.is_none_or(|calendar| calendar.invitations_reply_only);
        return (edit.is_none() && declines).then_some(MailTo::Organizer);
    }
    let has_guests = |event: &Event| !event.attendees.is_empty();
    if !has_guests(row) && !edit.is_some_and(has_guests) {
        return None;
    }
    let mails = calendar.is_none_or(|calendar| {
        calendar.supports_scheduling && (asked || calendar.always_notifies_attendees)
    });
    mails.then_some(MailTo::Guests)
}

/// The write rule for a create, run by the host before the adapter sees it.
/// A create derived from an existing event (a single occurrence carved out, a
/// copy, a carried or detached one) names that event's organizer in
/// [`NewEvent::organizer`], so the organizer leaves the list here too; and it
/// may notify only if that event was the account's own (decision 72a). The
/// changed occurrences a series brings are the same meeting: its organizer
/// leaves their lists too.
pub fn guard_create(event: &mut NewEvent) {
    event.attendees = without_organizer(&event.attendees, event.organizer.as_deref());
    for row in &mut event.changed_occurrences {
        let organizer = row.organizer.as_deref().or(event.organizer.as_deref());
        row.attendees = without_organizer(&row.attendees, organizer);
    }
    event.send_invitations &=
        !event.organized_elsewhere && !event.attendees.is_empty() && !event.invites_by_file;
}

/// The write rule for an imported invitation (DESIGN-file-import.md, I6), run
/// by the host before the adapter sees the create: a meeting someone else
/// organizes, marked [`NewEvent::keeps_invitation`]. A calendar that keeps
/// invitations takes it as it is, someone else's and telling nobody. One that
/// does not ([`InvitationImport::NotKept`]) gets the account's own appointment,
/// without the organizer and the invitees, which it could not keep without
/// telling them.
pub fn guard_invitation_import(event: &mut NewEvent, import: InvitationImport) {
    if !event.keeps_invitation {
        return;
    }
    event.send_invitations = false;
    match import {
        InvitationImport::Kept | InvitationImport::KeptTentative => {
            event.organized_elsewhere = true;
        }
        InvitationImport::NotKept => {
            event.keeps_invitation = false;
            event.organizer = None;
            event.organized_elsewhere = false;
            clear_invitees(event);
        }
    }
}

/// Nobody is invited to `event`, nor to one of its changed occurrences.
fn clear_invitees(event: &mut NewEvent) {
    event.attendees.clear();
    for row in &mut event.changed_occurrences {
        row.attendees.clear();
    }
}

/// The organizer of a create marked [`NewEvent::keeps_invitation`] when it is
/// someone else: their address, without `mailto:`. `None` for an unmarked
/// create, for one without an organizer, and for one the account (`own`)
/// organizes itself, which is the account's own meeting and goes the ordinary
/// way. An adapter that writes an imported invitation its own way (Exchange's
/// request, Google's import) asks this.
pub fn invitation_organizer(event: &NewEvent, own: Option<&str>) -> Option<String> {
    if !event.keeps_invitation {
        return None;
    }
    let organizer = event.organizer.as_deref()?.trim();
    let organizer = match organizer.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("mailto:") => organizer[7..].trim(),
        _ => organizer,
    };
    if organizer.is_empty() || own.is_some_and(|own| same_address(own, organizer)) {
        return None;
    }
    Some(organizer.to_string())
}

/// The invitees an imported invitation names at the provider: the file's,
/// never the organizer, and the account (`own`) where the file named it under
/// another address or not at all (Toni, 2026-10-26). A provider takes the
/// meeting as the account's copy only with the account among them: Exchange's
/// reply answers for the account's own row, and Google refuses an import its
/// calendar's owner is neither organizer nor attendee of.
pub fn invitation_attendees(
    attendees: &[String],
    organizer: &str,
    own: Option<&str>,
) -> Vec<String> {
    let mut invitees: Vec<String> = attendees
        .iter()
        .filter(|entry| {
            let address = parse(entry).1;
            !address.trim().is_empty() && !same_address(&address, organizer)
        })
        .cloned()
        .collect();
    if let Some(own) = own.map(str::trim).filter(|own| !own.is_empty()) {
        if !invitees
            .iter()
            .any(|entry| same_address(&parse(entry).1, own))
        {
            invitees.push(own.to_string());
        }
    }
    invitees
}

/// The invitees a copy in ANOTHER calendar gets: none, when the event it was
/// copied from is somebody else's meeting (decision 81b).
///
/// Moving such a meeting is a create and a delete. The guests belong to the
/// organizer's copy — the new one would look like a meeting this account
/// invited them to, and nobody would ever be told of it. A copy that stays
/// where it is (an occurrence carved out, a duplicate, a carried copy) keeps
/// the list the editor showed: it is the same meeting in the same place, and
/// dropping its people would lose what the user can see.
pub fn invitees_of_moved_copy(event: &mut NewEvent) {
    if event.organized_elsewhere {
        clear_invitees(event);
        event.send_invitations = false;
    }
}

/// Split an attendee entry into an optional display name and an email.
///
/// Recognises `"Display Name <email@host>"` (the inner address is taken
/// verbatim, the leading text becomes the trimmed, dequoted name) and bare
/// `"email@host"` (yields `(None, entry)`). A bracketed form with an empty
/// address falls back to treating the whole entry as the address. No
/// validation beyond the bracket split — callers treat the returned address
/// as authoritative.
pub fn parse(entry: &str) -> (Option<String>, String) {
    let entry = entry.trim();
    if let Some(open) = entry.rfind('<') {
        if let Some(rel_close) = entry[open + 1..].find('>') {
            let email = entry[open + 1..open + 1 + rel_close].trim();
            if !email.is_empty() {
                let name = entry[..open].trim().trim_matches('"').trim();
                let display = (!name.is_empty()).then(|| name.to_string());
                return (display, email.to_string());
            }
        }
    }
    (None, entry.to_string())
}

/// Whether `text` is one mail address, and nothing else.
pub fn is_mail_address(text: &str) -> bool {
    let text = text.trim();
    let odd = |c: char| c.is_whitespace() || matches!(c, '<' | '>');
    let parts = text.split_once('@');
    parts.is_some_and(|(who, at)| !who.is_empty() && !at.is_empty() && !at.contains('@'))
        && !text.contains(odd)
}

#[cfg(test)]
mod tests {
    use super::{is_mail_address, parse};

    #[test]
    fn a_mail_address_is_one_and_nothing_else() {
        assert!(is_mail_address(" me@example.com "));
        for other in [
            "",
            "me at example.com",
            "Me <me@example.com>",
            "@example.com",
            "me@",
            "me@you@example.com",
            "me @example.com",
        ] {
            assert!(!is_mail_address(other), "{other:?}");
        }
    }

    #[test]
    fn bare_email_has_no_display_name() {
        assert_eq!(
            parse("alice@example.com"),
            (None, "alice@example.com".into())
        );
    }

    #[test]
    fn name_and_angle_bracket_email_split() {
        assert_eq!(
            parse("Alice Smith <alice@example.com>"),
            (Some("Alice Smith".into()), "alice@example.com".into())
        );
    }

    #[test]
    fn surrounding_and_inner_whitespace_trimmed() {
        assert_eq!(
            parse("  Bob   <  bob@example.com  > "),
            (Some("Bob".into()), "bob@example.com".into())
        );
    }

    #[test]
    fn quoted_display_name_is_dequoted() {
        assert_eq!(
            parse("\"Doe, John\" <john@example.com>"),
            (Some("Doe, John".into()), "john@example.com".into())
        );
    }

    #[test]
    fn angle_brackets_without_a_name() {
        assert_eq!(
            parse("<just@brackets.com>"),
            (None, "just@brackets.com".into())
        );
    }

    #[test]
    fn empty_angle_brackets_fall_back_to_whole_entry() {
        // Degenerate input — keep the raw string rather than inventing data.
        assert_eq!(parse("weird <>"), (None, "weird <>".into()));
    }

    mod organizer {
        use super::super::*;
        use chrono::{TimeZone, Utc};

        fn row(email: &str, is_organizer: bool) -> ReadAttendee {
            ReadAttendee {
                email: email.into(),
                name: None,
                status: AttendeeStatus::Accepted,
                is_organizer,
            }
        }

        fn event(organizer: Option<&str>, attendees: &[&str]) -> Event {
            let at = Utc.with_ymd_and_hms(2026, 10, 6, 7, 0, 0).unwrap();
            Event {
                original_left_in: None,
                id: "ev".into(),
                calendar_id: "cal".into(),
                title: "Standup".into(),
                description: None,
                location: None,
                start: at,
                end: at,
                all_day: false,
                recurrence: None,
                tzid: None,
                end_tzid: None,
                color_label: None,
                color_hex: None,
                reminders: Vec::new(),
                sound: None,
                attendees: attendees.iter().map(|a| a.to_string()).collect(),
                send_invitations: true,
                truncate_tail_overrides: false,
                accepts_exception_loss: false,
                moved_occurrences: Vec::new(),
                deletions_not_restored: Vec::new(),
                deletions_left: Vec::new(),
                last_look_error: None,
                keep_attendees: false,
                keep_fields: Vec::new(),
                clear_attendees: false,
                clear_recurrence: false,
                clear_zone: false,
                clear_end_zone: false,
                zone_changed: false,
                end_zone_changed: false,
                pending: None,
                was: None,
                zones_read_only: false,
                created_at: at,
                updated_at: at,
                etag: None,
                organizer: organizer.map(str::to_string),
                organized_elsewhere: false,
                attendee_responses: Vec::new(),
                cancelled: false,
                scheduling_silenced: false,
                invites_by_file: false,
                ical_uid: None,
            }
        }

        /// A meeting invited by file asks its provider for nothing: neither
        /// a save that keeps the file's way nor one that takes the last guest
        /// away, whatever way that edit names (review round 1, finding 1).
        #[test]
        fn a_meeting_invited_by_file_never_asks_the_provider_to_send() {
            let mut read = event(None, &["ana@x"]);
            read.invites_by_file = true;

            let mut kept = read.clone();
            guard_update(&mut kept, Some(&read));
            assert!(!kept.send_invitations);

            let mut emptied = event(None, &[]);
            guard_update(&mut emptied, Some(&read));
            assert!(emptied.clear_attendees);
            assert!(!emptied.send_invitations, "the last guest left quietly");

            // The provider's own meeting still tells a guest it removes.
            let provider = event(None, &["ana@x"]);
            let mut removed = event(None, &[]);
            guard_update(&mut removed, Some(&provider));
            assert!(removed.send_invitations);
        }

        #[test]
        fn an_address_is_compared_in_one_spelling() {
            assert_eq!(
                normalize_address("  MailTo:Boss@Example.COM "),
                "boss@example.com"
            );
            assert_eq!(normalize_address(" bob@example.com "), "bob@example.com");
            assert!(same_address("mailto:A@x", "a@x"));
            assert!(!same_address("", ""), "an empty address names nobody");
        }

        #[test]
        fn format_is_the_inverse_of_parse() {
            assert_eq!(format(Some(" Alice "), "a@x"), "Alice <a@x>");
            assert_eq!(format(Some("a@x"), "a@x"), "a@x");
            assert_eq!(format(None, "a@x"), "a@x");
            assert_eq!(
                parse(&format(Some("Alice"), "a@x")),
                (Some("Alice".into()), "a@x".into())
            );
        }

        /// Live round 4: an appointment made in Outlook lists its organizer, the
        /// account itself, as the only attendee.
        #[test]
        fn an_organizer_alone_leaves_no_invitees() {
            let people = people_from_read(Some("toni@x".into()), Some(true), [row("toni@x", true)]);
            assert!(people.attendees.is_empty());
            assert!(people.attendee_responses.is_empty());
            assert_eq!(people.organizer.as_deref(), Some("toni@x"));
            assert!(!people.organized_elsewhere);
        }

        /// The flag wins where the addresses differ (an Exchange-internal
        /// organizer address, an alias), and the address wins where there is no
        /// flag (CalDAV).
        #[test]
        fn the_organizer_row_is_found_by_flag_or_by_address() {
            let by_flag = people_from_read(
                Some("/o=Org/cn=boss".into()),
                None,
                [row("boss@x", true), row("bob@x", false)],
            );
            assert_eq!(by_flag.attendees, ["bob@x"]);
            assert_eq!(by_flag.organizer.as_deref(), Some("/o=Org/cn=boss"));
            let by_address = people_from_read(
                Some("mailto:Boss@X".into()),
                None,
                [row("boss@x", false), row("bob@x", false)],
            );
            assert_eq!(by_address.attendees, ["bob@x"]);
        }

        #[test]
        fn nothing_is_guessed() {
            // No organizer, no flag: nobody is the organizer.
            let unknown = people_from_read(None, None, [row("a@x", false), row("b@x", false)]);
            assert_eq!(unknown.attendees, ["a@x", "b@x"]);
            assert!(
                !unknown.organized_elsewhere,
                "no organizer: the account's own"
            );
            // An organizer that matches no row drops nothing.
            let absent = people_from_read(Some("c@x".into()), None, [row("a@x", false)]);
            assert_eq!(absent.attendees, ["a@x"]);
        }

        #[test]
        fn one_flagged_row_names_a_missing_organizer() {
            let one = people_from_read(None, None, [row("boss@x", true), row("bob@x", false)]);
            assert_eq!(one.organizer.as_deref(), Some("boss@x"));
            assert_eq!(one.attendees, ["bob@x"]);
            let two = people_from_read(
                None,
                None,
                [
                    row("a@x", true),
                    row("b@x", true),
                    row("", false),
                    row("c@x", false),
                ],
            );
            assert_eq!(two.organizer, None, "two flags name nobody");
            assert_eq!(
                two.attendees,
                ["c@x"],
                "flagged and empty rows go, order stays"
            );
            assert_eq!(two.attendee_responses.len(), 1);
        }

        /// Only the organizer may notify; an unconfirmed claim notifies nobody.
        #[test]
        fn only_a_confirmed_organizer_is_the_accounts() {
            assert!(!organized_elsewhere(Some("me@x"), Some(true)));
            assert!(organized_elsewhere(Some("boss@x"), Some(false)));
            assert!(organized_elsewhere(Some("boss@x"), None));
            assert!(!organized_elsewhere(None, None));
            assert!(!organized_elsewhere(Some("  "), None));
            // The provider's answer counts even without an organizer address.
            assert!(organized_elsewhere(None, Some(false)));
            assert!(!organized_elsewhere(None, Some(true)));
            let unnamed = people_from_read(
                None,
                Some(false),
                [row("a@x", true), row("b@x", true), row("c@x", false)],
            );
            assert_eq!(unnamed.organizer, None);
            assert!(unnamed.organized_elsewhere);
        }

        #[test]
        fn the_update_guard_drops_the_organizer_and_the_send_nobody_needs() {
            let mut alone = event(Some("toni@x"), &["Toni <TONI@x>"]);
            guard_update(&mut alone, None);
            assert!(alone.attendees.is_empty());
            assert!(!alone.send_invitations, "nobody else to notify");

            let mut meeting = event(Some("toni@x"), &["Toni <toni@x>", "bob@x"]);
            guard_update(&mut meeting, None);
            assert_eq!(meeting.attendees, ["bob@x"]);
            assert!(meeting.send_invitations);

            let mut invitation = event(Some("boss@x"), &["me@x", "bob@x"]);
            invitation.organized_elsewhere = true;
            guard_update(&mut invitation, None);
            assert!(!invitation.send_invitations, "only the organizer notifies");

            // Whom an occurrence without a row of its own had its series says, later.
            let mut one = event(Some("toni@x"), &[]);
            one.id = crate::override_id("ev", one.start);
            guard_update(&mut one, None);
            assert!(one.send_invitations);
            let mut alone = one.clone();
            guard_update(&mut alone, Some(&one));
            assert!(!alone.send_invitations);
        }

        /// Decision 71a: an edit that invites the same people leaves the
        /// provider's list alone, whatever the spelling or order.
        #[test]
        fn the_update_guard_keeps_an_unchanged_list() {
            let read = event(Some("toni@x"), &["Toni <toni@x>", "Bob <bob@x>", "carol@x"]);
            let mut same = event(Some("toni@x"), &["CAROL@x", "bob@x"]);
            guard_update(&mut same, Some(&read));
            assert!(same.keep_attendees);

            let mut changed = event(Some("toni@x"), &["bob@x"]);
            guard_update(&mut changed, Some(&read));
            assert!(!changed.keep_attendees, "carol was removed");

            let mut unknown = event(Some("toni@x"), &["bob@x"]);
            guard_update(&mut unknown, None);
            assert!(!unknown.keep_attendees, "nothing to compare with: write");
        }

        /// Decision 74a: removing the last invitee clears the provider's
        /// list, and the one removed may still be told. Only a read that
        /// showed invitees says so; an empty list alone clears nothing.
        #[test]
        fn removing_the_last_invitee_clears_the_list() {
            let read = event(Some("toni@x"), &["Toni <toni@x>", "bob@x"]);
            let mut removed = event(Some("toni@x"), &[]);
            guard_update(&mut removed, Some(&read));
            assert!(removed.clear_attendees);
            assert!(!removed.keep_attendees);
            assert!(removed.send_invitations, "bob may get a cancellation");

            let mut elsewhere = event(Some("boss@x"), &[]);
            elsewhere.organized_elsewhere = true;
            guard_update(&mut elsewhere, Some(&event(Some("boss@x"), &["bob@x"])));
            assert!(elsewhere.clear_attendees);
            assert!(!elsewhere.send_invitations, "only the organizer notifies");

            let mut alone = event(Some("toni@x"), &[]);
            guard_update(&mut alone, Some(&event(Some("toni@x"), &["Toni <toni@x>"])));
            assert!(!alone.clear_attendees, "the organizer was never a guest");
            assert!(alone.keep_attendees);
            assert!(!alone.send_invitations);

            let mut unknown = event(Some("toni@x"), &[]);
            guard_update(&mut unknown, None);
            assert!(!unknown.clear_attendees, "nothing read: nothing cleared");
            assert!(!unknown.send_invitations);
        }

        /// The adapter's rule against the provider's list as it is right now:
        /// the same people keep it, a change replaces it, and nobody left
        /// clears it only when the host confirmed the removal (74a).
        #[test]
        fn invitee_write_against_the_providers_list() {
            let current = ["Bob <bob@x>".to_string(), "carol@x".to_string()];
            let mut edit = event(Some("toni@x"), &["CAROL@x", "bob@x"]);
            assert_eq!(
                invitee_write(&edit, &edit.attendees.clone(), &current),
                InviteeWrite::Keep
            );

            edit.attendees = vec!["bob@x".into()];
            assert_eq!(
                invitee_write(&edit, &edit.attendees.clone(), &current),
                InviteeWrite::Replace
            );

            edit.keep_attendees = true;
            assert_eq!(
                invitee_write(&edit, &edit.attendees.clone(), &current),
                InviteeWrite::Keep
            );
            edit.keep_attendees = false;

            edit.attendees = vec![];
            assert_eq!(
                invitee_write(&edit, &[], &current),
                InviteeWrite::Keep,
                "an empty list alone uninvites nobody"
            );
            edit.clear_attendees = true;
            assert_eq!(invitee_write(&edit, &[], &current), InviteeWrite::Clear);

            let first = event(Some("toni@x"), &["dave@x"]);
            assert_eq!(
                invitee_write(&first, &first.attendees.clone(), &[]),
                InviteeWrite::Replace
            );
        }

        #[test]
        fn the_create_guard_drops_the_source_organizer() {
            let at = Utc.with_ymd_and_hms(2026, 10, 6, 7, 0, 0).unwrap();
            let mut new = NewEvent {
                title: "Standup".into(),
                description: None,
                location: None,
                start: at,
                end: at,
                all_day: false,
                recurrence: None,
                tzid: None,
                end_tzid: None,
                color_label: None,
                color_hex: None,
                reminders: Vec::new(),
                sound: None,
                attendees: vec!["Toni <toni@x>".into()],
                send_invitations: true,
                organizer: Some("mailto:toni@x".into()),
                organized_elsewhere: false,
                uid_to_keep: None,
                key: None,
                resumes: None,
                keeps_invitation: false,
                invites_by_file: false,
                changed_occurrences: Vec::new(),
            };
            guard_create(&mut new);
            assert!(new.attendees.is_empty());
            assert!(!new.send_invitations);

            new.attendees = vec!["bob@x".into()];
            new.send_invitations = true;
            new.organized_elsewhere = true;
            guard_create(&mut new);
            assert_eq!(
                new.attendees,
                ["bob@x"],
                "a copy that stays where it is keeps the list the editor showed"
            );
            assert!(
                !new.send_invitations,
                "a copy of someone else's meeting notifies nobody"
            );

            // Only a copy in ANOTHER calendar loses them: there it would look
            // like a meeting this account invited them to (81b).
            invitees_of_moved_copy(&mut new);
            assert!(new.attendees.is_empty());

            // The account's own meeting keeps its guests when it is copied or
            // moved: they were invited by this account.
            new.attendees = vec!["bob@x".into()];
            new.send_invitations = true;
            new.organized_elsewhere = false;
            new.organizer = None;
            guard_create(&mut new);
            assert_eq!(new.attendees, ["bob@x"]);
            assert!(new.send_invitations);
        }

        /// The changed occurrences a series brings are the same meeting: its
        /// organizer is no guest of one, and where the series loses its
        /// people, they lose theirs.
        #[test]
        fn the_occurrences_of_a_new_series_follow_it_with_their_people() {
            let series = |organizer: &str| NewEvent {
                attendees: vec!["bob@x".into()],
                changed_occurrences: vec![
                    event(None, &["Boss <boss@x>", "bob@x"]),
                    event(Some("mailto:eve@x"), &["eve@x", "bob@x"]),
                ],
                ..kept_invitation(organizer)
            };
            let people = |new: &NewEvent| -> Vec<Vec<String>> {
                let rows = new.changed_occurrences.iter();
                rows.map(|row| row.attendees.clone()).collect()
            };
            let mut new = series("mailto:boss@x");
            guard_create(&mut new);
            assert_eq!(people(&new), [["bob@x"], ["bob@x"]]);

            let mut moved = new.clone();
            invitees_of_moved_copy(&mut moved);
            assert!(moved.attendees.is_empty());
            assert_eq!(people(&moved), [Vec::<String>::new(), Vec::new()]);

            guard_invitation_import(&mut new, InvitationImport::NotKept);
            assert!(new.attendees.is_empty());
            assert_eq!(people(&new), [Vec::<String>::new(), Vec::new()]);
        }

        /// An imported invitation (I6) is someone else's and tells nobody
        /// where the calendar keeps invitations; elsewhere it becomes the
        /// account's own appointment, without the people it could not keep
        /// quietly. A create that is no imported invitation is left alone.
        #[test]
        fn an_imported_invitation_is_kept_only_where_the_calendar_keeps_it() {
            let at = Utc.with_ymd_and_hms(2026, 11, 2, 9, 0, 0).unwrap();
            let invitation = NewEvent {
                title: "Jour fixe".into(),
                description: None,
                location: None,
                start: at,
                end: at,
                all_day: false,
                recurrence: None,
                tzid: None,
                end_tzid: None,
                color_label: None,
                color_hex: None,
                reminders: Vec::new(),
                sound: None,
                attendees: vec!["Toni <toni@x>".into(), "bob@x".into()],
                send_invitations: true,
                organizer: Some("boss@x".into()),
                organized_elsewhere: false,
                uid_to_keep: Some("jf-1@x".into()),
                key: None,
                resumes: None,
                keeps_invitation: true,
                invites_by_file: false,
                changed_occurrences: Vec::new(),
            };
            for import in [InvitationImport::Kept, InvitationImport::KeptTentative] {
                let mut kept = invitation.clone();
                guard_invitation_import(&mut kept, import);
                assert!(
                    kept.keeps_invitation && kept.organized_elsewhere,
                    "{import:?}"
                );
                assert_eq!(kept.organizer.as_deref(), Some("boss@x"));
                assert_eq!(kept.attendees, invitation.attendees);
                assert!(!kept.send_invitations, "{import:?}: nobody is told");
            }

            let mut own = invitation.clone();
            guard_invitation_import(&mut own, InvitationImport::NotKept);
            assert!(!own.keeps_invitation && !own.organized_elsewhere);
            assert_eq!(own.organizer, None);
            assert!(own.attendees.is_empty());
            assert!(!own.send_invitations);
            assert_eq!(
                own.uid_to_keep.as_deref(),
                Some("jf-1@x"),
                "still the same appointment"
            );

            let mut plain = NewEvent {
                keeps_invitation: false,
                invites_by_file: false,
                ..invitation.clone()
            };
            guard_invitation_import(&mut plain, InvitationImport::NotKept);
            assert_eq!(
                plain.attendees, invitation.attendees,
                "not an import: untouched"
            );
            assert!(plain.send_invitations);
        }

        fn kept_invitation(organizer: &str) -> NewEvent {
            let at = Utc.with_ymd_and_hms(2026, 11, 24, 9, 0, 0).unwrap();
            NewEvent {
                title: "Jour fixe".into(),
                description: None,
                location: None,
                start: at,
                end: at,
                all_day: false,
                recurrence: None,
                tzid: None,
                end_tzid: None,
                color_label: None,
                color_hex: None,
                reminders: Vec::new(),
                sound: None,
                attendees: Vec::new(),
                send_invitations: false,
                organizer: Some(organizer.into()),
                organized_elsewhere: true,
                uid_to_keep: Some("jf-1@example.net".into()),
                key: None,
                resumes: None,
                keeps_invitation: true,
                invites_by_file: false,
                changed_occurrences: Vec::new(),
            }
        }

        /// Only a marked create is someone else's, and only while somebody
        /// else organizes it: the account's own meeting goes the ordinary
        /// way. The address loses its `mailto:`, in any case, and keeps its
        /// spelling.
        #[test]
        fn an_invitation_is_someone_elses_only_when_marked_and_foreign() {
            let event = kept_invitation("mailto:Boss@Example.net");
            assert_eq!(
                invitation_organizer(&event, Some("toni@example.org")).as_deref(),
                Some("Boss@Example.net")
            );
            assert_eq!(
                invitation_organizer(&event, None).as_deref(),
                Some("Boss@Example.net")
            );
            assert_eq!(
                invitation_organizer(&kept_invitation(" MAILTO:boss@example.net "), None)
                    .as_deref(),
                Some("boss@example.net")
            );
            assert_eq!(invitation_organizer(&event, Some("boss@example.net")), None);
            let unmarked = NewEvent {
                keeps_invitation: false,
                invites_by_file: false,
                ..event.clone()
            };
            assert_eq!(invitation_organizer(&unmarked, None), None);
            assert_eq!(invitation_organizer(&kept_invitation("  "), None), None);
            let nobody = NewEvent {
                organizer: None,
                ..event
            };
            assert_eq!(invitation_organizer(&nobody, None), None);
        }

        /// Who gets mail with a write: whoever is or was in it, where the calendar
        /// tells them by itself or you want it to; the organizer when you delete an
        /// invitation the calendar lets you do nothing but answer.
        #[test]
        fn mail_goes_to_the_guests_or_to_the_organizer() {
            let calendar = |tells: bool, by_itself: bool, reply_only: bool| -> Calendar {
                serde_json::from_value(serde_json::json!({
                    "id": "cal", "name": "Cal", "color": null, "read_only": false,
                    "default_sound": null, "supports_scheduling": tells,
                    "always_notifies_attendees": by_itself, "invitations_reply_only": reply_only,
                }))
                .unwrap()
            };
            let on_wish = calendar(true, false, false);
            let by_itself = calendar(true, true, true);
            let nobody = calendar(false, false, false);
            let (alone, meeting) = (event(None, &[]), event(None, &["ana@x"]));
            let guests = Some(MailTo::Guests);
            for (calendar, asked, expected) in [
                (Some(&on_wish), true, guests),
                (Some(&on_wish), false, None),
                (Some(&by_itself), false, guests),
                (Some(&nobody), true, None),
                (None, false, guests),
            ] {
                let mail = |row: &Event, edit| mail_with(calendar, row, edit, asked);
                assert_eq!(mail(&meeting, Some(&meeting)), expected);
                assert_eq!(mail(&meeting, None), expected);
                // The last guest taken out hears of it, the first one put in too.
                assert_eq!(mail(&meeting, Some(&alone)), expected);
                assert_eq!(mail(&alone, Some(&meeting)), expected);
                assert_eq!(mail(&alone, Some(&alone)), None);
                assert_eq!(mail(&alone, None), None);
            }

            let mut invitation = event(Some("boss@example.net"), &["ana@x"]);
            invitation.organized_elsewhere = true;
            let organizer = Some(MailTo::Organizer);
            for (calendar, expected) in [
                (Some(&by_itself), organizer),
                (Some(&on_wish), None),
                (None, organizer),
            ] {
                assert_eq!(mail_with(calendar, &invitation, None, true), expected);
                assert_eq!(
                    mail_with(calendar, &invitation, Some(&invitation), true),
                    None,
                    "your reminders are nobody's business"
                );
            }

            let mut by_file = meeting.clone();
            by_file.invites_by_file = true;
            let mut silenced = meeting.clone();
            silenced.scheduling_silenced = true;
            for row in [by_file, silenced] {
                assert_eq!(mail_with(Some(&by_itself), &row, Some(&row), true), None);
                assert_eq!(mail_with(None, &row, None, true), None);
            }

            // Your answer goes to the organizer wherever the calendar writes to anybody.
            for (calendar, expected) in [
                (Some(&on_wish), organizer),
                (Some(&by_itself), organizer),
                (Some(&nobody), None),
                (None, organizer),
            ] {
                assert_eq!(mail_with_answer(calendar, &invitation), expected);
            }
            invitation.scheduling_silenced = true;
            assert_eq!(mail_with_answer(None, &invitation), None);
        }

        /// The provider is handed the file's invitees, never the organizer,
        /// and the account where the file did not name it.
        #[test]
        fn an_invitation_names_the_account_and_never_the_organizer() {
            let file = [
                "boss@example.net".to_string(),
                "Gast <gast@example.net>".into(),
            ];
            assert_eq!(
                invitation_attendees(&file, "Boss@Example.net", Some("toni@example.org")),
                ["Gast <gast@example.net>", "toni@example.org"]
            );
            let named = ["Toni <TONI@example.org>".to_string()];
            assert_eq!(
                invitation_attendees(&named, "boss@example.net", Some("toni@example.org")),
                ["Toni <TONI@example.org>"]
            );
            assert_eq!(
                invitation_attendees(&named, "boss@example.net", None),
                ["Toni <TONI@example.org>"]
            );
            assert_eq!(
                invitation_attendees(&[" ".to_string()], "boss@example.net", Some(" ")),
                Vec::<String>::new()
            );
        }
    }
}
