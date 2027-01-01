//! Which fields an edit changed against a copy of the same event.
//!
//! An adapter that holds the provider's current copy can tell whether a save
//! would change anything there at all. A calendar server that mails the
//! invitees about every saved change to a meeting (RFC 6638 implicit
//! scheduling, decision 76a) must not get a write that changes nothing: a
//! colour, a sound or a private reminder lives on this device, and saving one
//! would otherwise mail every guest.
//!
//! The comparison is exact apart from what the editors change on their own
//! and what no provider stores:
//!
//! - title, description and location compare as the editors save them:
//!   trimmed the JavaScript way, with an empty text the same as none and
//!   however a server breaks the lines;
//! - reminders compare as a set of their kinds: the sound of a reminder and
//!   an app-start reminder live on this device only;
//! - invitees compare by address ([`crate::attendee::same_invitees`]);
//! - the zones compare as written. They are fields of their own, not part of
//!   the repeat (DESIGN-event-time-zone.md, T5): a save that changes only a
//!   zone leaves every instant where it was, and would otherwise write
//!   nothing.

use crate::attendee::same_invitees;
use crate::signatures::same_text;
use crate::{Event, EventRecurrence, Reminder, ReminderKind};

/// A field an edit can change and a provider stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventField {
    Title,
    Description,
    Location,
    Start,
    End,
    AllDay,
    Recurrence,
    /// The zone of the start, [`Event::tzid`]: for a series also the clock
    /// it repeats on.
    Zone,
    /// The zone of the end, [`Event::end_tzid`].
    EndZone,
    Reminders,
    Attendees,
    ColorHex,
}

impl EventField {
    /// Every field, in [`changed_fields`] order.
    pub const ALL: [EventField; 12] = [
        Self::Title,
        Self::Description,
        Self::Location,
        Self::Start,
        Self::End,
        Self::AllDay,
        Self::Recurrence,
        Self::Zone,
        Self::EndZone,
        Self::Reminders,
        Self::Attendees,
        Self::ColorHex,
    ];

    /// The field a [`token`](Self::token) names; `None` for one this build
    /// does not know.
    pub fn from_token(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.token() == token)
    }

    /// The name the refusal message carries, so a surface can say which field
    /// was refused ([`crate::WriteRefusal`]).
    pub const fn token(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Description => "description",
            Self::Location => "location",
            Self::Start => "start",
            Self::End => "end",
            Self::AllDay => "all-day",
            Self::Recurrence => "recurrence",
            Self::Zone => "zone",
            Self::EndZone => "end-zone",
            Self::Reminders => "reminders",
            Self::Attendees => "attendees",
            Self::ColorHex => "color",
        }
    }
}

/// The fields of `edit` that differ from `before`, in the order of
/// [`EventField`]. Empty when saving `edit` over `before` changes nothing a
/// provider stores. Host-local parts (colour label, sound) are not fields.
pub fn changed_fields(edit: &Event, before: &Event) -> Vec<EventField> {
    let mut changed = Vec::new();
    if !same_text(Some(&edit.title), Some(&before.title)) {
        changed.push(EventField::Title);
    }
    if !same_text(edit.description.as_deref(), before.description.as_deref()) {
        changed.push(EventField::Description);
    }
    if !same_text(edit.location.as_deref(), before.location.as_deref()) {
        changed.push(EventField::Location);
    }
    if edit.start != before.start {
        changed.push(EventField::Start);
    }
    if edit.end != before.end {
        changed.push(EventField::End);
    }
    if edit.all_day != before.all_day {
        changed.push(EventField::AllDay);
    }
    if !same_recurrence(edit.recurrence.as_ref(), before.recurrence.as_ref()) {
        changed.push(EventField::Recurrence);
    }
    if edit.tzid != before.tzid {
        changed.push(EventField::Zone);
    }
    if edit.end_tzid != before.end_tzid {
        changed.push(EventField::EndZone);
    }
    if !same_reminders(&edit.reminders, &before.reminders) {
        changed.push(EventField::Reminders);
    }
    if !same_invitees(&edit.attendees, &before.attendees) {
        changed.push(EventField::Attendees);
    }
    if edit.color_hex != before.color_hex {
        changed.push(EventField::ColorHex);
    }
    changed
}

/// The fields `edit` leaves exactly as the copy the editor opened has them
/// (decision 106): what an adapter should leave as the PROVIDER has it, even
/// where the provider's value differs from this device's, because then the
/// difference is somebody else's change and not the user's.
///
/// A two-way comparison against the provider (`changed_fields(edit, server)`)
/// cannot tell those apart: a field this device holds stale differs from the
/// server and would be written back. This is the third side.
///
/// `opened` counts only when it is provably the copy the edit was made from.
/// Its ETag must be known and equal the edit's, and `refreshed_since_last_write`
/// must hold: the caller's copy has been read from the provider again since
/// this app last wrote there. The second half is not a nicety. A host that only
/// marks its copy stale after a write still hands out the pre-write row, with
/// the pre-write ETag, to every surface that asks — and an edit built from it
/// (a split's restore, a revert right after a save, a meeting link removed
/// just after it was added) would compare equal to it field by field, keep
/// every field, and write nothing. Without that proof nothing is kept, and the
/// adapter compares with the provider alone, as before.
///
/// The invitees are never named: [`Event::keep_attendees`] carries decision
/// 71a's own rule for them. Nor is the colour, which the host resolves.
pub fn kept_fields(
    edit: &Event,
    opened: Option<&Event>,
    refreshed_since_last_write: bool,
) -> Vec<EventField> {
    let Some(opened) = opened else {
        return Vec::new();
    };
    if !refreshed_since_last_write || opened.etag.is_none() || opened.etag != edit.etag {
        return Vec::new();
    }
    let changed = changed_fields(edit, opened);
    EventField::ALL
        .into_iter()
        .filter(|field| !matches!(field, EventField::Attendees | EventField::ColorHex))
        .filter(|field| !changed.contains(field))
        .collect()
}

/// Whether `edit` takes the repeat away from a series (decision 280): it has
/// none, the copy the host last read has one, and that copy is the version
/// the edit was made from (the same known ETag).
///
/// An adapter that writes only the fields it is given (Google, Microsoft 365)
/// cannot tell "no repeat" from "nothing to say about the repeat": both are a
/// missing rule. Sending its delete value for every missing rule would cost a
/// series whose rule Aperio could not read — it holds such a series as no
/// repeat — its repeat on any later save. So the delete goes out only on this
/// proof: the user saw a repeat and removed it. An edit made from an older
/// copy than the host's (another device has made the event a series since)
/// removes nothing; then the series comes back, as before.
///
/// Never for an occurrence, which has no rule of its own to remove.
pub fn clears_recurrence(edit: &Event, opened: Option<&Event>) -> bool {
    let Some(opened) = opened else {
        return false;
    };
    let occurrence = !matches!(crate::split_override_id(&edit.id), Ok(None));
    edit.recurrence.is_none()
        && opened.recurrence.is_some()
        && opened.etag.is_some()
        && opened.etag == edit.etag
        && !occurrence
}

/// Whether `edit` takes the zone away from an event with times, at its start
/// and at its end (DESIGN-event-time-zone.md, 3d, decision D1): the edge has
/// none in the edit, the copy the host last read has one there, and that copy
/// is the version the edit was made from (the same known ETag), as for a
/// repeat (decision 280, [`clears_recurrence`]).
///
/// An adapter whose provider keeps a zone it is not given (Exchange: an update
/// writes only the fields it names) cannot tell "no zone" from "a copy read
/// before its reader named zones": both are a missing zone. Writing `UTC` for
/// every missing zone would cost an event the zone its provider keeps on a
/// save from such a copy. So the removal goes out only on this proof: the user
/// saw a zone and removed it. A blank name and a UTC name are no zone, as the
/// readers read them ([`crate::read_zone`]).
///
/// Never for an occurrence: only Exchange reads the proof, and an Exchange
/// occurrence keeps no zone of its own (F7), so its zones stand to read
/// (`occurrence_zone`, H6); where an occurrence has pickers, the writer
/// rewrites its whole block (CalDAV since step 4c) or writes UTC for a
/// missing zone (Google). Nor for an all-day event, which has none (T2).
pub fn clears_zones(edit: &Event, opened: Option<&Event>) -> (bool, bool) {
    let Some(opened) = opened else {
        return (false, false);
    };
    let occurrence = !matches!(crate::split_override_id(&edit.id), Ok(None));
    let proven = opened.etag.is_some() && opened.etag == edit.etag && !occurrence && !edit.all_day;
    let removed = |edit: &Option<String>, opened: &Option<String>| {
        proven
            && crate::read_zone(edit.as_deref()).is_none()
            && crate::read_zone(opened.as_deref()).is_some()
    };
    (
        removed(&edit.tzid, &opened.tzid),
        removed(&edit.end_tzid, &opened.end_tzid),
    )
}

/// Whether `edit` names another zone than the copy the host last read, at its
/// start and at its end (DESIGN-event-time-zone.md, 2f): the edge names a zone
/// in the edit ([`crate::read_zone`]), and its name differs from the copy's as
/// text, a zone the copy had none for included.
///
/// A writer that spells a zone in its platform's own names (the device
/// calendar, P2) respells only such an edge. One the edit left as read goes
/// back as read (3a): a read name the platform lists under another
/// (`Asia/Calcutta` where it lists `Asia/Kolkata`) would otherwise come back
/// renamed, a change nobody made. So the names are compared as text, as
/// [`changed_fields`] does, not as zones: a zone chosen under another name
/// than the one read is respelled too, which only makes it one the platform
/// lists.
///
/// No version tag is needed, unlike [`clears_zones`]: a respelling takes
/// nothing away, and a device row has no tag. Nor the proof of decision 106:
/// until the next refresh the copy may be the one from before this app's
/// last write, and an edit naming exactly its name is not named here, so it
/// goes literally; naming every edge without that proof would respell read
/// names the platform does not list after every write. Without a read copy
/// nothing is named, and the writer sends the edge as the edit names it.
/// Never for an all-day event, which writes no zone (T2).
pub fn changed_zones(edit: &Event, opened: Option<&Event>) -> (bool, bool) {
    let Some(opened) = opened else {
        return (false, false);
    };
    if edit.all_day {
        return (false, false);
    }
    let changed = |named: &Option<String>, read: &Option<String>| {
        crate::read_zone(named.as_deref()).is_some() && named != read
    };
    (
        changed(&edit.tzid, &opened.tzid),
        changed(&edit.end_tzid, &opened.end_tzid),
    )
}

/// `edit`, with the content it left alone taken from `provider`: the title,
/// description, location and reminders named in [`Event::keep_fields`], and
/// the invitees when [`Event::keep_attendees`] says the edit did not change
/// them.
///
/// For a write that CREATES what the edit describes rather than updating a
/// field at a time — an Exchange exception Exchange will not move is created
/// again as a single — so what the user did not touch is the provider's, not
/// whatever this device's copy said. The slot is always the edit's, its zones
/// too: it is one fact, and a create exists to put it somewhere new. A
/// reminder only this device keeps (app start) stays with the edit, since the
/// provider never had it.
pub fn take_kept_content(edit: &Event, provider: &Event) -> Event {
    let kept = |field: EventField| edit.keep_fields.contains(&field);
    let mut out = edit.clone();
    if kept(EventField::Title) {
        out.title = provider.title.clone();
    }
    if kept(EventField::Description) {
        out.description = provider.description.clone();
    }
    if kept(EventField::Location) {
        out.location = provider.location.clone();
    }
    if kept(EventField::Reminders) {
        out.reminders = provider_reminders(provider, edit);
    }
    if edit.keep_attendees {
        out.attendees = provider.attendees.clone();
    }
    out
}

/// When an event takes place and how it repeats. One thing: a start somebody
/// else moved does not fit the end or the repeat the user typed.
const SLOT: [EventField; 6] = [
    EventField::Start,
    EventField::End,
    EventField::AllDay,
    EventField::Recurrence,
    EventField::Zone,
    EventField::EndZone,
];

/// Whether `field`, or what makes up one thing with it, is among `changed`.
fn touched(changed: &[EventField], field: EventField) -> bool {
    changed.contains(&field)
        || (SLOT.contains(&field) && changed.iter().any(|other| SLOT.contains(other)))
}

/// Whether two copies of an event take place, and repeat, at the same times. What is
/// skipped of the repeat is left out.
pub fn takes_place_alike(one: &Event, other: &Event) -> bool {
    let rule = |event: &Event| event.recurrence.as_ref().map(|repeat| repeat.rrule.clone());
    let changed = changed_fields(one, other);
    let slot = |field: &&EventField| SLOT.contains(*field);
    rule(one) == rule(other)
        && (changed.iter().filter(slot)).all(|field| *field == EventField::Recurrence)
}

/// What changed of an event at its provider since `seen` was read, whoever
/// changed it. An occurrence that is among the exceptions of `seen` and not of
/// `now` is no change: a host may have read it from a row of its own.
pub fn changed_since(now: &Event, seen: &Event) -> Vec<EventField> {
    let mut changed = changed_fields(now, seen);
    if no_other_repeat(now, seen) {
        changed.retain(|field| *field != EventField::Recurrence);
    }
    changed
}

/// Whether nothing of an event but its colour changed since `seen` was read, given that
/// it stands as `now` ([`changed_since`]).
pub fn is_as_seen(now: &Event, seen: &Event) -> bool {
    let changed = changed_since(now, seen);
    changed.iter().all(|field| *field == EventField::ColorHex)
}

/// Whether nobody changed how an event repeats since `seen` was read, given that it
/// stands as `now`. An occurrence that is among the exceptions of `seen` and not of
/// `now` is no change ([`changed_since`]).
pub(crate) fn no_other_repeat(now: &Event, seen: &Event) -> bool {
    match (&now.recurrence, &seen.recurrence) {
        (Some(now), Some(seen)) if names_no_deletions(now, seen) => now.rrule == seen.rrule,
        (Some(now), Some(seen)) => {
            let known = |slot| seen.exceptions.contains(slot);
            now.rrule == seen.rrule && now.exceptions.iter().all(known)
        }
        (now, seen) => now.is_none() && seen.is_none(),
    }
}

/// Who changed the event the provider holds now, since the copy an edit was made
/// from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangedBy<'a> {
    /// An earlier save of this app: the later one says how it is meant. But for the
    /// fields `others`, which somebody else changed as well, where the copy the edit was
    /// made from does not say so already.
    ThisApp { others: &'a [EventField] },
    /// Anybody, another device of the user's included.
    Anybody,
}

/// `edit`, made from the copy `opened`, laid over the event as the provider holds
/// it `now`: what the edit left alone is taken as it stands there, and the
/// provider's own facts and its version with it.
///
/// `None` where one of the two would be lost and only the user can say which:
/// somebody else changed the same thing to something different. When an event
/// takes place and how it repeats counts as one thing. A colour never stands in
/// the way, the user's own wins. A cut
/// ([`Event::truncate_tail_overrides`]) goes only over an event nobody else
/// changed: its new part was made from the copy opened, and what somebody changed
/// meanwhile would be missing there.
///
/// The signals the host computes for a write ([`Event::keep_fields`] and the like)
/// are left empty: they are computed anew against `now`. A consent the user gave
/// ([`Event::accepts_exception_loss`]) stays: asked again, they would meet the same
/// changed event once more.
pub fn laid_over(edit: &Event, opened: &Event, now: &Event, by: ChangedBy) -> Option<Event> {
    let mine = changed_fields(edit, opened);
    let mut theirs = changed_since(now, opened);
    theirs.retain(|field| match by {
        _ if *field == EventField::ColorHex => false,
        ChangedBy::ThisApp { others } => others.contains(field),
        ChangedBy::Anybody => true,
    });
    let differ = changed_fields(edit, now);
    let lost = |field| touched(&theirs, field) && touched(&mine, field) && touched(&differ, field);
    let cuts_theirs = edit.truncate_tail_overrides && !theirs.is_empty();
    if EventField::ALL.into_iter().any(lost) || cuts_theirs {
        return None;
    }
    let kept = |field| !touched(&mine, field);
    let of = |field| if kept(field) { now } else { edit };
    let slot = of(EventField::Start);
    let switched = edit.invites_by_file != opened.invites_by_file;
    Some(Event {
        title: of(EventField::Title).title.clone(),
        description: of(EventField::Description).description.clone(),
        location: of(EventField::Location).location.clone(),
        start: slot.start,
        end: slot.end,
        all_day: slot.all_day,
        recurrence: slot.recurrence.clone(),
        tzid: slot.tzid.clone(),
        end_tzid: slot.end_tzid.clone(),
        reminders: if kept(EventField::Reminders) {
            provider_reminders(now, edit)
        } else {
            edit.reminders.clone()
        },
        attendees: of(EventField::Attendees).attendees.clone(),
        color_hex: of(EventField::ColorHex).color_hex.clone(),
        // What only this device keeps, and what the save asks for.
        color_label: edit.color_label.clone(),
        sound: edit.sound.clone(),
        send_invitations: edit.send_invitations,
        truncate_tail_overrides: edit.truncate_tail_overrides,
        accepts_exception_loss: edit.accepts_exception_loss,
        occurrence_shift_minutes: edit.occurrence_shift_minutes,
        invites_by_file: if switched {
            edit.invites_by_file
        } else {
            now.invites_by_file
        },
        ..now.as_read()
    })
}

/// [`laid_over`] for a store that keeps all of an event itself, with its calendar, the
/// label of its colour and its sounds: the user's other devices change those there too.
/// A sound stands in the way of nothing, as a colour does not: the one given here wins.
pub fn laid_over_in_store(edit: &Event, opened: &Event, now: &Event) -> Option<Event> {
    let over = laid_over(edit, opened, now, ChangedBy::Anybody)?;
    let kinds = |event: &Event| -> Vec<ReminderKind> {
        let kinds = event.reminders.iter().map(|reminder| reminder.kind.clone());
        kinds.collect()
    };
    let reminders = if edit.reminders == opened.reminders {
        now.reminders.clone()
    } else if kinds(now) == kinds(opened) {
        edit.reminders.clone()
    } else {
        // No provider holds the one that rings as the app starts, so that is left to say
        // who changed it.
        let (here, mut others): (Vec<_>, Vec<_>) = over.reminders.into_iter().partition(at_start);
        let of = |event: &Event| -> Vec<Reminder> {
            let rows = event.reminders.iter().filter(|row| at_start(row));
            rows.cloned().collect()
        };
        let left_alone = of(edit) == of(opened);
        others.extend(if left_alone { of(now) } else { here });
        others
    };
    let of = |mine: bool| if mine { edit } else { now };
    let moved = edit.calendar_id != opened.calendar_id;
    let relabelled = edit.color_label != opened.color_label;
    let resounded = edit.sound != opened.sound;
    Some(Event {
        calendar_id: of(moved).calendar_id.clone(),
        reminders,
        color_label: of(relabelled).color_label.clone(),
        sound: of(resounded).sound.clone(),
        ..over
    })
}

/// Whether the event the user deletes is still the one they saw, `seen`, as the
/// provider holds it `now`. Reminders, a colour and a skipped occurrence make no
/// other event of it, and one called off meanwhile may go all the more.
pub fn still_the_one_to_delete(now: &Event, seen: &Event) -> bool {
    let changed = changed_since(now, seen);
    let mut changed = changed.into_iter();
    now.cancelled || (!changed.any(|field| makes_another(field, now, seen)) && !seen.cancelled)
}

/// Whether `field`, which `now` has another value of than `seen`, makes the event
/// another one than the one the user is deleting.
pub fn makes_another(field: EventField, now: &Event, seen: &Event) -> bool {
    let rule = |event: &Event| event.recurrence.as_ref().map(|repeat| repeat.rrule.clone());
    match field {
        EventField::Reminders | EventField::ColorHex => false,
        EventField::Recurrence => rule(now) != rule(seen),
        _ => true,
    }
}

/// The reminders the provider keeps for `provider`, with those only this device
/// keeps for `edit` (app start), which the provider never had.
fn provider_reminders(provider: &Event, edit: &Event) -> Vec<Reminder> {
    let theirs = provider.reminders.iter().filter(|row| !at_start(row));
    theirs
        .chain(edit.reminders.iter().filter(|row| at_start(row)))
        .cloned()
        .collect()
}

/// Whether `reminder` rings as the app starts. No provider holds such a one.
fn at_start(reminder: &Reminder) -> bool {
    matches!(reminder.kind, ReminderKind::AppStart)
}

/// [`Event::keep_fields`] on the wire: each field by its [`EventField::token`],
/// the one spelling the refusal messages already use.
///
/// Read leniently. The list reaches every adapter plugin, and a plugin built
/// before a field existed must not fail the whole update over a token it does
/// not know: that token is dropped, the field counts as not kept, and it is
/// written — which is what that plugin always did.
pub(crate) mod keep_fields_wire {
    use super::EventField;
    use serde::ser::SerializeSeq;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        fields: &[EventField],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(fields.len()))?;
        for field in fields {
            seq.serialize_element(field.token())?;
        }
        seq.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<EventField>, D::Error> {
        let tokens = Vec::<String>::deserialize(deserializer)?;
        Ok(tokens
            .iter()
            .filter_map(|token| EventField::from_token(token))
            .collect())
    }
}

/// Whether one of them is a series whose dates are rows: what was deleted of it is not among
/// its exceptions.
fn names_no_deletions(a: &EventRecurrence, b: &EventRecurrence) -> bool {
    a.dates_are_rows || b.dates_are_rows
}

fn same_recurrence(a: Option<&EventRecurrence>, b: Option<&EventRecurrence>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) if names_no_deletions(a, b) => a.rrule == b.rrule,
        (Some(a), Some(b)) => {
            let mut ea = a.exceptions.clone();
            let mut eb = b.exceptions.clone();
            ea.sort();
            ea.dedup();
            eb.sort();
            eb.dedup();
            a.rrule == b.rrule && ea == eb
        }
        _ => false,
    }
}

/// The same stored reminders, in any order, each as often: compared by
/// kind, without the app-start ones.
pub(crate) fn same_reminders(a: &[Reminder], b: &[Reminder]) -> bool {
    let stored = |list: &[Reminder]| -> Vec<ReminderKind> {
        list.iter()
            .map(|r| r.kind.clone())
            .filter(|k| !matches!(k, ReminderKind::AppStart))
            .collect()
    };
    let (a, b) = (stored(a), stored(b));
    if a.len() != b.len() {
        return false;
    }
    let mut left: Vec<&ReminderKind> = b.iter().collect();
    a.iter().all(|r| match left.iter().position(|l| *l == r) {
        Some(i) => {
            left.swap_remove(i);
            true
        }
        None => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ReminderKind;
    use chrono::{TimeZone, Utc};

    fn event() -> Event {
        let at = Utc.with_ymd_and_hms(2026, 11, 9, 15, 0, 0).unwrap();
        Event {
            original_left_in: None,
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
            organized_elsewhere: false,
            id: "ev".into(),
            calendar_id: "cal".into(),
            title: "Sync".into(),
            description: None,
            location: None,
            start: at,
            end: at + chrono::Duration::minutes(30),
            all_day: false,
            recurrence: Some(EventRecurrence::new(
                "FREQ=WEEKLY".into(),
                vec![at + chrono::Duration::weeks(1)],
            )),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            color_label: None,
            color_hex: None,
            reminders: vec![
                Reminder {
                    kind: ReminderKind::Relative { minutes_before: 10 },
                    sound: None,
                },
                Reminder {
                    kind: ReminderKind::Relative { minutes_before: 60 },
                    sound: None,
                },
            ],
            sound: None,
            attendees: vec!["Bob <bob@x>".into()],
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            created_at: at,
            updated_at: at,
            etag: None,
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    #[test]
    fn an_unchanged_copy_has_no_changed_field() {
        let before = event();
        let mut edit = before.clone();
        // Host-local parts, spelling and order do not count, nor what the
        // editors trim or no provider stores.
        edit.color_label = Some(crate::ColorLabelId("label".into()));
        edit.description = Some(String::new());
        edit.title = " Sync\u{00A0}\n".into();
        edit.reminders.reverse();
        edit.reminders[0].sound = Some(crate::SoundConfig::default());
        edit.reminders.push(Reminder {
            kind: ReminderKind::AppStart,
            sound: None,
        });
        edit.attendees = vec!["BOB@x".into()];
        edit.recurrence
            .as_mut()
            .unwrap()
            .exceptions
            .push(before.start + chrono::Duration::weeks(1));
        assert_eq!(changed_fields(&edit, &before), []);

        // A server breaks the lines its own way.
        let with = |text: &str| Event {
            description: Some(text.into()),
            ..before.clone()
        };
        let (sent, read) = (with("Agenda\n\nLink"), with("Agenda\r\n\r\nLink"));
        assert_eq!(changed_fields(&sent, &read), []);
    }

    /// Its head does not say which of its dates were deleted, and the provider's answer to a
    /// write does: the two repeat alike.
    #[test]
    fn a_head_whose_dates_are_rows_says_nothing_of_deleted_ones() {
        let read = event();
        let mut head = read.clone();
        let repeat = head.recurrence.as_mut().unwrap();
        repeat.exceptions.clear();
        assert_eq!(changed_fields(&read, &head), [EventField::Recurrence]);
        head.recurrence.as_mut().unwrap().dates_are_rows = true;
        for (one, other) in [(&read, &head), (&head, &read)] {
            assert_eq!(changed_fields(one, other), []);
            assert!(no_other_repeat(one, other));
        }
        head.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY".into();
        assert_eq!(changed_fields(&read, &head), [EventField::Recurrence]);
        assert!(!no_other_repeat(&read, &head));
    }

    #[test]
    fn every_field_has_a_stable_token() {
        // The refusal message carries the token
        // (`reply-only-invitation: title`), which is what a reader of a log,
        // a bug report or a server trace sees; the surfaces say the sentence
        // for the REFUSAL, not for the field. Renaming one silently would
        // change what every such message says.
        let tokens: Vec<&str> = EventField::ALL.iter().map(|f| f.token()).collect();
        assert_eq!(
            tokens,
            [
                "title",
                "description",
                "location",
                "start",
                "end",
                "all-day",
                "recurrence",
                "zone",
                "end-zone",
                "reminders",
                "attendees",
                "color"
            ]
        );
    }

    #[test]
    fn each_stored_field_is_named() {
        let before = event();
        let mut edit = before.clone();
        edit.title = "Sync 2".into();
        edit.description = Some("Agenda".into());
        edit.location = Some("Room 3".into());
        edit.start -= chrono::Duration::minutes(15);
        edit.end += chrono::Duration::minutes(15);
        edit.all_day = true;
        edit.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY".into();
        edit.tzid = Some("America/New_York".into());
        edit.end_tzid = Some("Europe/London".into());
        edit.reminders.pop();
        edit.attendees.push("carol@x".into());
        edit.color_hex = Some("#336699".into());
        assert_eq!(
            changed_fields(&edit, &before),
            [
                EventField::Title,
                EventField::Description,
                EventField::Location,
                EventField::Start,
                EventField::End,
                EventField::AllDay,
                EventField::Recurrence,
                EventField::Zone,
                EventField::EndZone,
                EventField::Reminders,
                EventField::Attendees,
                EventField::ColorHex,
            ]
        );
        // One more of the same kind is a change, the kind of one too.
        let mut edit = before.clone();
        edit.reminders.push(before.reminders[0].clone());
        assert_eq!(changed_fields(&edit, &before), [EventField::Reminders]);
        let mut edit = before.clone();
        edit.recurrence = None;
        assert_eq!(changed_fields(&edit, &before), [EventField::Recurrence]);
    }

    /// A zone is not part of the repeat (DESIGN-event-time-zone.md, T5): a
    /// save that changes only a zone moves no instant, so without a field of
    /// its own it would write nothing. Each end is its own field, and a
    /// series' rule stays unchanged when only its clock does.
    #[test]
    fn a_zone_alone_is_a_change_and_not_one_of_the_repeat() {
        let before = event();
        let mut edit = before.clone();
        edit.tzid = Some("America/New_York".into());
        assert_eq!(changed_fields(&edit, &before), [EventField::Zone]);
        let mut edit = before.clone();
        edit.end_tzid = None;
        assert_eq!(changed_fields(&edit, &before), [EventField::EndZone]);
        // A single event's zone counts as well.
        let single = Event {
            recurrence: None,
            ..event()
        };
        let edit = Event {
            tzid: None,
            end_tzid: None,
            ..single.clone()
        };
        assert_eq!(
            changed_fields(&edit, &single),
            [EventField::Zone, EventField::EndZone]
        );
    }

    /// The copy the editor opened, at a known version.
    fn opened() -> Event {
        Event {
            etag: Some("v1".into()),
            ..event()
        }
    }

    /// Decision 106: every field the edit left as the opened copy has it is
    /// kept — the invitees and the colour never, they have their own rules.
    #[test]
    fn the_fields_the_edit_left_alone_are_kept() {
        let edit = Event {
            title: "Sync, moved room".into(),
            ..opened()
        };
        assert_eq!(
            kept_fields(&edit, Some(&opened()), true),
            [
                EventField::Description,
                EventField::Location,
                EventField::Start,
                EventField::End,
                EventField::AllDay,
                EventField::Recurrence,
                EventField::Zone,
                EventField::EndZone,
                EventField::Reminders,
            ]
        );
    }

    #[test]
    fn the_invitees_and_the_colour_are_never_kept_here() {
        let kept = kept_fields(&opened(), Some(&opened()), true);
        assert!(!kept.contains(&EventField::Attendees), "{kept:?}");
        assert!(!kept.contains(&EventField::ColorHex), "{kept:?}");
        assert_eq!(kept.len(), 10, "everything else: {kept:?}");
    }

    /// Only a copy that is provably the one the edit was made from counts.
    /// Without that proof nothing is kept, and the adapter compares with the
    /// provider alone.
    #[test]
    fn without_proof_of_the_opened_copy_nothing_is_kept() {
        let edit = opened();
        // Another version: the edit was made from another copy.
        let newer = Event {
            etag: Some("v2".into()),
            title: "Renamed elsewhere".into(),
            ..opened()
        };
        assert_eq!(kept_fields(&edit, Some(&newer), true), []);
        // No version at all: two unknowns are not the same version.
        let unknown = Event {
            etag: None,
            ..opened()
        };
        let unknown_edit = Event {
            etag: None,
            ..opened()
        };
        assert_eq!(kept_fields(&unknown_edit, Some(&unknown), true), []);
        // A copy from before this app's last write there: the split's
        // restore, a revert right after a save.
        assert_eq!(kept_fields(&edit, Some(&opened()), false), []);
        // Nothing read at all.
        assert_eq!(kept_fields(&edit, None, true), []);
    }

    /// The list travels to every adapter plugin. A token a plugin's build does
    /// not know is dropped rather than failing the whole event: that field is
    /// then written, as that plugin always did.
    #[test]
    fn an_unknown_kept_field_is_dropped_not_fatal() {
        let mut json = serde_json::to_value(Event {
            keep_fields: vec![EventField::Title, EventField::Location],
            ..opened()
        })
        .unwrap();
        assert_eq!(
            json["keep_fields"],
            serde_json::json!(["title", "location"])
        );
        json["keep_fields"] = serde_json::json!(["title", "weather", "color"]);
        let read: Event = serde_json::from_value(json).unwrap();
        assert_eq!(read.keep_fields, [EventField::Title, EventField::ColorHex]);
        // Nothing kept: nothing on the wire, and an older payload reads as none.
        let json = serde_json::to_value(opened()).unwrap();
        assert!(json.get("keep_fields").is_none(), "{json}");
        let read: Event = serde_json::from_value(json).unwrap();
        assert!(read.keep_fields.is_empty());
    }

    /// The shift a zone change made (95a) rides only the update that sets it:
    /// no field on the wire when there is none, and a payload without it reads
    /// as none.
    #[test]
    fn the_occurrence_shift_travels_only_when_set() {
        let json = serde_json::to_value(opened()).unwrap();
        assert!(json.get("occurrence_shift_minutes").is_none(), "{json}");
        let read: Event = serde_json::from_value(json).unwrap();
        assert_eq!(read.occurrence_shift_minutes, None);
        let json = serde_json::to_value(Event {
            occurrence_shift_minutes: Some(-1380),
            ..opened()
        })
        .unwrap();
        assert_eq!(json["occurrence_shift_minutes"], serde_json::json!(-1380));
        let read: Event = serde_json::from_value(json).unwrap();
        assert_eq!(read.occurrence_shift_minutes, Some(-1380));
    }

    #[test]
    fn every_token_names_its_field_back() {
        for field in EventField::ALL {
            assert_eq!(EventField::from_token(field.token()), Some(field));
        }
        assert_eq!(EventField::from_token("color-hex"), None);
    }

    /// A create that stands in for an update takes what the user did not
    /// touch from the provider: the text, the place, the reminders and — when
    /// the edit left them alone — the invitees. The slot is always the edit's,
    /// and a reminder only this device keeps stays with it.
    #[test]
    fn a_create_in_place_of_an_update_takes_the_untouched_content_from_the_provider() {
        let provider = Event {
            title: "Kickoff".into(),
            description: Some("Own agenda".into()),
            location: Some("Room 7".into()),
            reminders: vec![Reminder {
                kind: ReminderKind::Relative { minutes_before: 30 },
                sound: None,
            }],
            attendees: vec!["carol@x".into()],
            ..event()
        };
        let moved = Event {
            start: event().start + chrono::Duration::days(7),
            end: event().end + chrono::Duration::days(7),
            reminders: vec![
                Reminder {
                    kind: ReminderKind::Relative { minutes_before: 10 },
                    sound: None,
                },
                Reminder {
                    kind: ReminderKind::AppStart,
                    sound: None,
                },
            ],
            keep_fields: vec![
                EventField::Title,
                EventField::Description,
                EventField::Location,
                EventField::Reminders,
            ],
            keep_attendees: true,
            ..event()
        };
        let created = take_kept_content(&moved, &provider);
        assert_eq!(created.title, "Kickoff");
        assert_eq!(created.description.as_deref(), Some("Own agenda"));
        assert_eq!(created.location.as_deref(), Some("Room 7"));
        assert_eq!(created.attendees, ["carol@x"]);
        assert_eq!(
            created
                .reminders
                .iter()
                .map(|r| r.kind.clone())
                .collect::<Vec<_>>(),
            [
                ReminderKind::Relative { minutes_before: 30 },
                ReminderKind::AppStart,
            ]
        );
        assert_eq!(created.start, moved.start, "the slot is the edit's");
        assert_eq!(created.end, moved.end);

        // What the user changed stays the user's.
        let retitled = Event {
            keep_fields: Vec::new(),
            keep_attendees: false,
            ..moved.clone()
        };
        let created = take_kept_content(&retitled, &provider);
        assert_eq!(created.title, moved.title);
        assert_eq!(created.location, moved.location);
        assert_eq!(created.attendees, moved.attendees);
    }

    /// Decision 280: the delete goes out only when the user saw a repeat and
    /// removed it, on the very version the host read.
    #[test]
    fn a_repeat_is_cleared_only_from_the_copy_the_edit_was_made_from() {
        let read = Event {
            etag: Some("v1".into()),
            ..event()
        };
        let single = Event {
            recurrence: None,
            ..read.clone()
        };
        assert!(clears_recurrence(&single, Some(&read)));

        // Nothing read, or read without a repeat (a rule Aperio could not
        // read looks like that): nothing to remove.
        assert!(!clears_recurrence(&single, None));
        let read_single = Event {
            recurrence: None,
            ..read.clone()
        };
        assert!(!clears_recurrence(&single, Some(&read_single)));

        // The edit keeps a repeat, changed or not.
        assert!(!clears_recurrence(&read, Some(&read)));

        // Made from another version, or from one nobody can name.
        let older = Event {
            etag: Some("v0".into()),
            ..single.clone()
        };
        assert!(!clears_recurrence(&older, Some(&read)));
        let unnamed = Event {
            etag: None,
            ..event()
        };
        let unnamed_single = Event {
            recurrence: None,
            ..unnamed.clone()
        };
        assert!(!clears_recurrence(&unnamed_single, Some(&unnamed)));
    }

    /// An occurrence has no rule of its own, even when its row says so, and
    /// an id that only looks like one is no series either.
    #[test]
    fn an_occurrence_never_clears_a_repeat() {
        let read = Event {
            etag: Some("v1".into()),
            ..event()
        };
        for id in ["ev::rid::2026-11-16T15:00:00Z", "ev::rid::not-a-slot"] {
            let occurrence = Event {
                id: id.into(),
                recurrence: None,
                ..read.clone()
            };
            let opened = Event {
                id: id.into(),
                ..read.clone()
            };
            assert!(!clears_recurrence(&occurrence, Some(&opened)), "{id}");
        }
    }

    /// 3d, D1: a zone is taken away only when the user saw it and removed it,
    /// on the very version the host read, each edge on its own.
    #[test]
    fn a_zone_is_cleared_only_from_the_copy_the_edit_was_made_from() {
        let read = Event {
            etag: Some("v1".into()),
            recurrence: None,
            end_tzid: Some("America/New_York".into()),
            ..event()
        };
        let none = Event {
            tzid: None,
            end_tzid: None,
            ..read.clone()
        };
        assert_eq!(clears_zones(&none, Some(&read)), (true, true));
        let start_only = Event {
            tzid: None,
            ..read.clone()
        };
        assert_eq!(clears_zones(&start_only, Some(&read)), (true, false));
        let end_only = Event {
            end_tzid: None,
            ..read.clone()
        };
        assert_eq!(clears_zones(&end_only, Some(&read)), (false, true));

        // A blank name and a UTC name are no zone, as the readers read them.
        let utc = Event {
            tzid: Some("Etc/UTC".into()),
            end_tzid: Some("  ".into()),
            ..read.clone()
        };
        assert_eq!(clears_zones(&utc, Some(&read)), (true, true));

        // Nothing read, or read without a zone (a copy from before its reader
        // named zones looks like that): nothing to remove.
        assert_eq!(clears_zones(&none, None), (false, false));
        assert_eq!(clears_zones(&none, Some(&none)), (false, false));
        let read_utc = Event {
            tzid: Some("UTC".into()),
            ..none.clone()
        };
        assert_eq!(clears_zones(&none, Some(&read_utc)), (false, false));

        // The edit keeps a zone, changed or not.
        assert_eq!(clears_zones(&read, Some(&read)), (false, false));
        let moved = Event {
            tzid: Some("Asia/Tokyo".into()),
            end_tzid: Some("Asia/Tokyo".into()),
            ..read.clone()
        };
        assert_eq!(clears_zones(&moved, Some(&read)), (false, false));

        // Made from another version, or from one nobody can name.
        let older = Event {
            etag: Some("v0".into()),
            ..none.clone()
        };
        assert_eq!(clears_zones(&older, Some(&read)), (false, false));
        let unnamed = Event {
            etag: None,
            ..read.clone()
        };
        let unnamed_none = Event {
            tzid: None,
            end_tzid: None,
            ..unnamed.clone()
        };
        assert_eq!(clears_zones(&unnamed_none, Some(&unnamed)), (false, false));

        // An all-day event has no zone to take away.
        let all_day = Event {
            all_day: true,
            ..none.clone()
        };
        assert_eq!(clears_zones(&all_day, Some(&read)), (false, false));
    }

    /// An occurrence never proves a removal (T9), even when its row once
    /// named a zone, and an id that only looks like one is no event either.
    #[test]
    fn an_occurrence_never_clears_a_zone() {
        let read = Event {
            etag: Some("v1".into()),
            recurrence: None,
            ..event()
        };
        for id in ["ev::rid::2026-11-16T15:00:00Z", "ev::rid::not-a-slot"] {
            let occurrence = Event {
                id: id.into(),
                tzid: None,
                end_tzid: None,
                ..read.clone()
            };
            let opened = Event {
                id: id.into(),
                ..read.clone()
            };
            assert_eq!(
                clears_zones(&occurrence, Some(&opened)),
                (false, false),
                "{id}"
            );
        }
    }

    /// 2f: each edge whose name differs from the read copy's as text is
    /// named, a zone the copy had none for included; the same name, a name
    /// that is no zone, an all-day event and no read copy name none.
    #[test]
    fn changed_zones_names_each_edge_whose_name_differs_as_text() {
        let read = Event {
            end_tzid: Some("America/New_York".into()),
            ..event()
        };
        assert_eq!(changed_zones(&read, Some(&read)), (false, false));
        let start = Event {
            tzid: Some("Asia/Tokyo".into()),
            ..read.clone()
        };
        assert_eq!(changed_zones(&start, Some(&read)), (true, false));
        let end = Event {
            end_tzid: Some("Asia/Tokyo".into()),
            ..read.clone()
        };
        assert_eq!(changed_zones(&end, Some(&read)), (false, true));

        // A zone where the copy had none, or only a UTC name.
        let unzoned = Event {
            tzid: None,
            end_tzid: Some("UTC".into()),
            ..read.clone()
        };
        assert_eq!(changed_zones(&read, Some(&unzoned)), (true, true));

        // A name that is no zone is nothing to spell, removed or not.
        let utc = Event {
            tzid: Some("Etc/UTC".into()),
            end_tzid: None,
            ..read.clone()
        };
        assert_eq!(changed_zones(&utc, Some(&read)), (false, false));

        // An all-day event writes no zone (T2).
        let all_day = Event {
            all_day: true,
            ..start.clone()
        };
        assert_eq!(changed_zones(&all_day, Some(&read)), (false, false));

        // Without a read copy, nothing is named: the edge goes as the edit
        // names it.
        assert_eq!(changed_zones(&start, None), (false, false));
    }

    /// 2f: unlike a removal, a new name needs no version tag: a device row
    /// has none, and a respelling takes nothing away. An occurrence counts
    /// like any edit.
    #[test]
    fn changed_zones_needs_no_etag() {
        let read = Event {
            etag: None,
            recurrence: None,
            ..event()
        };
        let moved = Event {
            tzid: Some("Asia/Tokyo".into()),
            end_tzid: Some("Asia/Tokyo".into()),
            ..read.clone()
        };
        assert_eq!(changed_zones(&moved, Some(&read)), (true, true));
        let older = Event {
            etag: Some("v0".into()),
            ..moved.clone()
        };
        let tagged = Event {
            etag: Some("v1".into()),
            ..read.clone()
        };
        assert_eq!(changed_zones(&older, Some(&tagged)), (true, true));
        let occurrence = Event {
            id: "ev::rid::2026-11-16T15:00:00Z".into(),
            ..moved
        };
        let opened = Event {
            id: occurrence.id.clone(),
            ..read
        };
        assert_eq!(changed_zones(&occurrence, Some(&opened)), (true, true));
    }

    /// 2f: the names are compared as text, not as zones: a zone chosen under
    /// another name than the one read counts as named anew, so the writer
    /// respells it to a name its platform lists, and a name only cased
    /// otherwise does too.
    #[test]
    fn a_respelled_zone_counts_as_changed() {
        let read = Event {
            tzid: Some("Asia/Calcutta".into()),
            end_tzid: Some("europe/berlin".into()),
            ..event()
        };
        let respelled = Event {
            tzid: Some("Asia/Kolkata".into()),
            end_tzid: Some("Europe/Berlin".into()),
            ..read.clone()
        };
        assert_eq!(changed_zones(&respelled, Some(&read)), (true, true));
        assert_eq!(changed_zones(&read, Some(&read)), (false, false));
    }

    fn read_as(etag: &str) -> Event {
        Event {
            etag: Some(etag.into()),
            ..event()
        }
    }

    /// Each side's change stands, field by field, with the provider's own facts
    /// and version, what only this device keeps, and what the save asks for. The
    /// signals of an earlier write are not among them.
    #[test]
    fn an_edit_is_laid_over_what_somebody_else_changed() {
        let opened = read_as("1");
        let app_start = Reminder {
            kind: ReminderKind::AppStart,
            sound: None,
        };
        let now = Event {
            id: "ev|2".into(),
            location: Some("Room 9".into()),
            reminders: vec![opened.reminders[0].clone()],
            attendees: vec!["Bob <bob@x>".into(), "Eve <eve@x>".into()],
            color_hex: Some("#00ff00".into()),
            attendee_responses: vec![crate::AttendeeResponse {
                email: "bob@x".into(),
                name: None,
                status: crate::AttendeeStatus::Accepted,
            }],
            ..read_as("2")
        };
        let mut edit = Event {
            title: "Sync 2".into(),
            end: opened.end + chrono::Duration::minutes(15),
            color_label: Some(crate::ColorLabelId("red".into())),
            send_invitations: true,
            accepts_exception_loss: true,
            occurrence_shift_minutes: Some(60),
            keep_fields: vec![EventField::Location],
            ..opened.clone()
        };
        edit.reminders.push(app_start.clone());

        let over = laid_over(&edit, &opened, &now, ChangedBy::Anybody).unwrap();

        let mut reminders = now.reminders.clone();
        reminders.push(app_start);
        let expected = Event {
            title: "Sync 2".into(),
            end: edit.end,
            color_label: edit.color_label.clone(),
            reminders,
            send_invitations: true,
            accepts_exception_loss: true,
            occurrence_shift_minutes: Some(60),
            ..now
        };
        assert_eq!(over, expected);
    }

    /// A store that keeps all of an event has its calendar, its colour's label and its
    /// sounds from both sides too: each as the one who changed it left it.
    #[test]
    fn a_store_keeps_what_no_provider_holds_from_both_sides() {
        let opened = read_as("1");
        let chime = || {
            Some(crate::SoundConfig {
                source: crate::SoundSource::Silent,
                ..crate::SoundConfig::default()
            })
        };
        let changed = |event: &mut Event| {
            event.calendar_id = "work".into();
            event.color_label = Some(crate::ColorLabelId("red".into()));
            event.sound = chime();
            event.reminders[0].sound = chime();
        };
        let renamed = |event: &mut Event| event.title = "Sync 2".into();
        let with = |changes: &[&dyn Fn(&mut Event)]| {
            let mut event = opened.clone();
            changes.iter().for_each(|change| change(&mut event));
            event
        };
        let both = with(&[&changed, &renamed]);
        for (edit, now) in [
            (with(&[&renamed]), with(&[&changed])),
            (with(&[&changed]), with(&[&renamed])),
        ] {
            assert_eq!(laid_over_in_store(&edit, &opened, &now), Some(both.clone()));
        }

        // Another sound on both sides: the one given here.
        let quiet = |event: &mut Event| {
            event.sound = None;
            event.reminders[0].sound = Some(crate::SoundConfig::default());
        };
        let over = laid_over_in_store(&with(&[&changed]), &opened, &with(&[&quiet])).unwrap();
        assert_eq!((over.sound, &over.reminders), (chime(), &both.reminders));

        // A reminder added there and a sound given here: the reminder is the more.
        let added = |event: &mut Event| {
            let more = Reminder {
                kind: ReminderKind::Relative { minutes_before: 5 },
                sound: None,
            };
            event.reminders.push(more);
        };
        let now = with(&[&added]);
        let over = laid_over_in_store(&with(&[&changed]), &opened, &now).unwrap();
        assert_eq!(over.reminders, now.reminders);

        // The one as the app starts, which nobody else keeps, given on one side and taken
        // on the other.
        let at_start = |event: &mut Event| {
            event.reminders.push(Reminder {
                kind: ReminderKind::AppStart,
                sound: None,
            });
        };
        let shown = with(&[&at_start]);
        for (opened, edit, now, kept) in [
            (&opened, with(&[&added]), with(&[&at_start]), true),
            (&opened, with(&[&at_start]), with(&[&added]), true),
            (&shown, with(&[&added]), with(&[&at_start]), false),
            (&shown, with(&[&at_start, &added]), opened.clone(), false),
        ] {
            let over = laid_over_in_store(&edit, opened, &now).unwrap();
            let has = |row: fn(&ReminderKind) -> bool| {
                over.reminders.iter().filter(|one| row(&one.kind)).count()
            };
            assert_eq!(
                has(|kind| *kind == ReminderKind::AppStart),
                usize::from(kept)
            );
            let five =
                |kind: &ReminderKind| matches!(kind, ReminderKind::Relative { minutes_before: 5 });
            assert_eq!(has(five), 1, "{:?}", over.reminders);
        }
        assert_eq!(
            laid_over_in_store(
                &with(&[&renamed]),
                &opened,
                &with(&[&|event| {
                    event.title = "Retro".into();
                }])
            ),
            None
        );
    }

    /// The same thing changed on both sides is lost on neither: only where both
    /// say the same does the edit go on. When an event takes place and how it
    /// repeats is one thing, whichever part of it each side changed.
    #[test]
    fn the_same_thing_changed_on_both_sides_is_not_laid_over() {
        let opened = read_as("1");
        let later = |event: &Event| Event {
            start: event.start + chrono::Duration::hours(1),
            ..event.clone()
        };
        let with = |change: fn(&mut Event)| {
            let mut event = opened.clone();
            change(&mut event);
            event
        };
        let monthly: fn(&mut Event) =
            |event| event.recurrence.as_mut().unwrap().rrule = "FREQ=MONTHLY".into();
        let longer: fn(&mut Event) = |event| event.end += chrono::Duration::hours(1);
        let skipped: fn(&mut Event) = |event| {
            let next = event.start + chrono::Duration::weeks(2);
            event.recurrence.as_mut().unwrap().exceptions.push(next);
        };
        let away: fn(&mut Event) = |event| event.tzid = Some("Asia/Tokyo".into());
        let over = |edit: &Event, now: &Event, by: ChangedBy<'_>| laid_over(edit, &opened, now, by);
        for (theirs, field) in [
            (monthly, EventField::Recurrence),
            (longer, EventField::End),
            (skipped, EventField::Recurrence),
            (away, EventField::Zone),
        ] {
            let now = with(theirs);
            assert_eq!(over(&later(&opened), &now, ChangedBy::Anybody), None);
            // This app's own earlier save: the later one says how it is meant.
            let own = |others| over(&later(&opened), &now, ChangedBy::ThisApp { others });
            let alone = own(&[]).unwrap();
            assert_eq!((alone.start, alone.end), (later(&opened).start, opened.end));
            // Somebody else's change is in it, of what this one is about or not.
            assert!(own(&[EventField::Title]).is_some());
            let others = [field];
            assert_eq!(own(&others), None);
            // The copy the edit was made from says so already.
            let by = ChangedBy::ThisApp { others: &others };
            let seen = laid_over(&later(&now), &now, &now, by);
            assert_eq!(seen.map(|event| event.start), Some(later(&opened).start));
            // Both said the same.
            assert_eq!(over(&now, &now, ChangedBy::Anybody), Some(now.as_read()));
        }
        let renamed = with(|event| event.title = "A".into());
        let otherwise = with(|event| event.title = "B".into());
        assert_eq!(over(&renamed, &otherwise, ChangedBy::Anybody), None);
        // A colour is no reason to stop.
        let red = with(|event| event.color_hex = Some("#ff0000".into()));
        let blue = with(|event| event.color_hex = Some("#0000ff".into()));
        let over = over(&red, &blue, ChangedBy::Anybody).unwrap();
        assert_eq!(over.color_hex, red.color_hex);
    }

    /// An occurrence the host knows to be skipped from a row of its own, which the
    /// series' own list does not name, is nobody's change.
    #[test]
    fn a_skipped_occurrence_missing_from_the_list_is_no_change() {
        let now = event();
        let mut opened = event();
        let next = opened.start + chrono::Duration::weeks(3);
        opened.recurrence.as_mut().unwrap().exceptions.push(next);
        let edit = Event {
            start: opened.start + chrono::Duration::hours(1),
            ..opened.clone()
        };
        let over = laid_over(&edit, &opened, &now, ChangedBy::Anybody).unwrap();
        assert_eq!(over.recurrence, edit.recurrence);
    }

    /// The new part of a cut is made from the copy opened: what somebody changed
    /// since would be missing there. A colour would not.
    #[test]
    fn a_cut_goes_only_over_an_event_nobody_changed() {
        let opened = read_as("1");
        let cut = Event {
            truncate_tail_overrides: true,
            recurrence: Some(EventRecurrence::new(
                "FREQ=WEEKLY;UNTIL=20270101T000000Z".into(),
                Vec::new(),
            )),
            ..opened.clone()
        };
        let same = Event {
            color_hex: Some("#00ff00".into()),
            ..read_as("2")
        };
        let over = laid_over(&cut, &opened, &same, ChangedBy::Anybody).unwrap();
        assert!(over.truncate_tail_overrides);
        assert_eq!(over.recurrence, cut.recurrence);
        let moved = Event {
            location: Some("Room 9".into()),
            ..same
        };
        assert_eq!(laid_over(&cut, &opened, &moved, ChangedBy::Anybody), None);
    }

    /// The way the invitations go out is the save's where it switched it, and the
    /// provider's otherwise.
    #[test]
    fn a_switch_of_the_invitations_is_kept() {
        let opened = event();
        let by_file = Event {
            invites_by_file: true,
            ..event()
        };
        let over = |edit: &Event, opened: &Event, now: &Event| {
            let over = laid_over(edit, opened, now, ChangedBy::Anybody);
            over.unwrap().invites_by_file
        };
        assert!(over(&by_file, &opened, &opened));
        assert!(!over(&opened, &by_file, &by_file));
        assert!(over(&opened, &opened, &by_file));
    }

    /// A skipped occurrence leaves the others where they are; a new time, length, zone
    /// or rule does not.
    #[test]
    fn a_skipped_occurrence_moves_no_other() {
        let one = read_as("1");
        let alike = |change: fn(&mut Event)| {
            let mut other = read_as("2");
            change(&mut other);
            takes_place_alike(&one, &other)
        };
        assert!(alike(|event| event.title = "Other".into()));
        assert!(alike(|event| {
            let next = event.start + chrono::Duration::weeks(1);
            event.recurrence.as_mut().unwrap().exceptions.push(next);
        }));
        assert!(!alike(|event| event.recurrence = None));
        assert!(!alike(|event| {
            event.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY".into();
        }));
        assert!(!alike(|event| event.end += chrono::Duration::hours(1)));
        assert!(!alike(|event| event.tzid = Some("Asia/Tokyo".into())));
    }

    /// What makes an event another one than the one the user is deleting.
    #[test]
    fn a_deletion_goes_on_over_what_says_nothing_about_it() {
        let seen = read_as("1");
        let changed = |change: fn(&mut Event)| {
            let mut now = read_as("2");
            change(&mut now);
            now
        };
        for (at, now) in [
            changed(|_| ()),
            changed(|event| event.reminders.clear()),
            changed(|event| event.color_hex = Some("#ff0000".into())),
            changed(|event| event.recurrence.as_mut().unwrap().exceptions.clear()),
            changed(|event| {
                let next = event.start + chrono::Duration::weeks(5);
                event.recurrence.as_mut().unwrap().exceptions.push(next);
            }),
            // Called off, or a tombstone: all the more.
            changed(|event| {
                event.cancelled = true;
                event.title.clear();
            }),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(still_the_one_to_delete(&now, &seen), "{at}");
        }
        for (at, now) in [
            changed(|event| event.title = "Interview".into()),
            changed(|event| event.end += chrono::Duration::hours(1)),
            changed(|event| event.recurrence = None),
            changed(|event| event.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY".into()),
            changed(|event| event.attendees.push("Eve <eve@x>".into())),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(!still_the_one_to_delete(&now, &seen), "{at}");
        }
        let called_off = Event {
            cancelled: true,
            ..seen.clone()
        };
        assert!(
            !still_the_one_to_delete(&seen, &called_off),
            "back on again"
        );
    }
}
