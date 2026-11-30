//! The mail that carries an invitation the user sends as a file
//! (DESIGN-invitation-file.md, E2, E3, E9): who it goes to and the file it
//! carries. The hosts hand it to the mail program — the desktop through
//! Simple MAPI, the phone through its mail composer — and the user writes the
//! covering text there, in whatever language the guests read.
//!
//! The file itself is `ical_mapping::invitation_file`; this module adds only
//! what a mail needs around it, so both hosts address it alike.

use cal_core::attendee::same_address;
use cal_core::Event;
use chrono::{DateTime, Utc};
use ical_mapping::invitation_file::{
    invitation_file, invitation_sequence, Invitation, InvitationMethod,
};
use serde::Serialize;

use crate::cache::{series_rows, CacheStore, SeriesReach};
use crate::registry::AdapterRegistry;

/// Why no file could be made; the hosts map it to what they say.
pub use ical_mapping::invitation_file::InvitationError;

/// The series an invitation for `event` carries: its head and its changed
/// and cancelled occurrences, as they stand now. Anything but a series, and a
/// local calendar (whose changed occurrence is an appointment of its own),
/// comes back as it is, with none.
///
/// The cache answers only where it vouches for the whole calendar as read
/// since its last write ([`SeriesReach::Complete`]); its row then also names
/// the series by the id it has now (Exchange re-mints it on every save).
/// Anywhere else — a cache that holds a window (Google), and any cache right
/// after a write, which still shows the rows as they were before it — the
/// series is read whole from the provider
/// ([`cal_core::CalendarFeature::get_series_rows`]; Toni, 2026-11-28: load
/// it before sending). Its head is then the one stored, not the copy the
/// cache or the caller held (review round 3, findings 1, 6 and 7).
///
/// A read that fails, and a provider that cannot read a series, is an error,
/// never the cache's rows: those would send moved occurrences at their old
/// times and changed ones as deletions (review round 2, findings 7 and 9).
pub async fn series_for_invitation(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    event: Event,
) -> cal_core::Result<(Event, Vec<Event>)> {
    if event.recurrence.is_none() {
        return Ok((event, Vec::new()));
    }
    let Some(account) = registry.account_for_calendar(&event.calendar_id) else {
        return Ok((event, Vec::new()));
    };
    let cached = cache
        .read_event(&account, &event.calendar_id, &event.id)
        .map_err(|err| cal_core::Error::internal(err.to_string()))?
        .filter(|cached| cached.recurrence.is_some());
    // The series under the id the cache knows it by now.
    let probe = match &cached {
        Some(row) => Event {
            id: row.id.clone(),
            ..event.clone()
        },
        None => event.clone(),
    };
    let rows = series_rows(registry, cache, &probe.calendar_id, &probe.id)?;
    if rows.reach == SeriesReach::Complete {
        return Ok((cached.unwrap_or(event), rows.rows));
    }
    let adapter = registry.calendar_adapter(&account).ok_or_else(|| {
        cal_core::Error::NotFound(format!("calendar '{}' is not routable", probe.calendar_id))
    })?;
    let read = adapter
        .get_series_rows(&probe)
        .await
        .map_err(|err| match err {
            cal_core::Error::Unsupported(_) => cal_core::Error::Unsupported(
                "this calendar cannot read the series as it stands now; refresh it and send again"
                    .into(),
            ),
            other => other,
        })?;
    let (heads, occurrences): (Vec<Event>, Vec<Event>) = read
        .into_iter()
        .partition(|row| !row.id.contains(cal_core::OVERRIDE_ID_MARKER));
    let head = heads
        .into_iter()
        .find(|row| row.recurrence.is_some())
        .ok_or_else(|| {
            cal_core::Error::NotFound(format!("the series '{}' is not at the provider", probe.id))
        })?;
    Ok((head, occurrences))
}

/// The rows a file for `event` carries: [`series_for_invitation`], except
/// for a cancellation, which carries the meeting alone. A cancellation of
/// the whole takes no changed occurrence along, and it is made after the
/// meeting was deleted (stage 7), when no series can be read any more: the
/// row read before the delete is all there is. The cancellation of one
/// occurrence carries that occurrence's row itself
/// ([`MailSend::CancelOccurrence`]).
pub async fn rows_for_invitation(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    event: Event,
    cancel: bool,
) -> cal_core::Result<(Event, Vec<Event>)> {
    if cancel {
        return Ok((event, Vec::new()));
    }
    // An occurrence stands for its series; sent as it is, the guests'
    // calendars would make the whole series this one appointment (review
    // round 6). The surfaces read the series first.
    if let Ok(Some(_)) = cal_core::split_override_id(&event.id) {
        return Err(cal_core::Error::InvalidInput(
            "an occurrence is sent as its series; read the series first".into(),
        ));
    }
    series_for_invitation(registry, cache, event).await
}

/// Whether a delete may let the provider tell the guests, as a surface
/// asked (`asked`): never for a meeting invited by file, whose guests only
/// Aperio's own file ever reached — its cancellation is offered after the
/// delete (stage 7), and a provider's on top would be a second one in its
/// own language (review round 6). The stored row says which it is; a row
/// the cache does not hold lets the surface's word stand.
pub fn provider_may_cancel(
    cache: &CacheStore,
    account: &str,
    calendar_id: &str,
    event_id: &str,
    asked: bool,
) -> bool {
    if !asked {
        return false;
    }
    let series = cal_core::series_master_id(event_id);
    !matches!(
        cache.read_event(account, calendar_id, series),
        Ok(Some(row)) if row.invites_by_file
    )
}

/// One recipient of the mail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailRecipient {
    /// The name the attendee entry carries, if any.
    pub name: Option<String>,
    pub address: String,
}

/// An invitation (or a cancellation) ready to hand to a mail program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InvitationMail {
    pub recipients: Vec<MailRecipient>,
    /// The occurrences the file is limited to: the file for guests of a
    /// single changed occurrence, or the cancellation of one occurrence.
    /// Empty for the whole appointment.
    pub occurrences: Vec<MailOccurrence>,
    /// Whether it is a cancellation (`METHOD:CANCEL`): a send of an update
    /// carries the cancellation of the occurrences it cut off to their own
    /// guests, in a mail of its own.
    pub cancel: bool,
    /// The changed occurrences this mail's series leaves out: its guests are
    /// not invited to them, so their series deletes them (Toni, 2026-11-30:
    /// "Eigene Serienfassung"). Empty for every other mail.
    pub left_out: Vec<MailOccurrence>,
    /// `invite.ics`, or `cancel.ics` for a cancellation.
    pub file_name: String,
    /// `text/calendar; method=REQUEST` (or `CANCEL`), so mail programs show
    /// it as an invitation.
    pub mime_type: String,
    /// The iCalendar file.
    pub content: String,
}

/// What a send asks of the guests.
#[derive(Debug, Clone, Copy)]
pub enum MailSend<'a> {
    /// An invitation, or an update of one: to the guests in `to`, and for
    /// each changed occurrence a file of its own to its guests who are no
    /// guests of the series. `gone` are changed occurrences "this and all
    /// following" cut off, read before the cut: their guests who are no
    /// guests of the series get that occurrence's cancellation, in a mail of
    /// its own in the same send.
    Invite { gone: &'a [Event] },
    /// The cancellation of the whole meeting, to `to`. `gone` are its changed
    /// occurrences, read before the delete (the series cannot be read after
    /// it): their guests who are no guests of the series get that
    /// occurrence's cancellation, in a mail of its own in the same send.
    Cancel { gone: &'a [Event] },
    /// The cancellation of one occurrence the user took out of the series,
    /// to that occurrence's guests (Toni, 2026-11-29: "Absage nur dieses
    /// Vorkommens"). `row` is the occurrence as it stood: a changed
    /// occurrence's own row, or the series at its slot.
    CancelOccurrence { slot: DateTime<Utc>, row: &'a Event },
}

/// Who one mail of a send goes to, and the occurrences it is limited to
/// ([`invitation_plan`]): what the send dialog names before anything is
/// written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailPlan {
    pub recipients: Vec<MailRecipient>,
    /// Empty for the whole appointment.
    pub occurrences: Vec<MailOccurrence>,
    /// Whether the mail is a cancellation ([`InvitationMail::cancel`]).
    pub cancel: bool,
    /// The changed occurrences its series leaves out
    /// ([`InvitationMail::left_out`]).
    pub left_out: Vec<MailOccurrence>,
}

/// One occurrence a mail is limited to: the slot it stands in (its
/// RECURRENCE-ID), and where it is now, as the surfaces name it — a moved
/// occurrence by its new time, an all-day one by its day (review round 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailOccurrence {
    pub slot: DateTime<Utc>,
    pub start: DateTime<Utc>,
    pub all_day: bool,
}

fn occurrences_of(only: Option<&[(DateTime<Utc>, Event)]>) -> Vec<MailOccurrence> {
    only.map(|only| {
        only.iter()
            .map(|(slot, row)| MailOccurrence {
                slot: *slot,
                start: row.start,
                all_day: row.all_day,
            })
            .collect()
    })
    .unwrap_or_default()
}

/// One mail of a send before its file: its guests as the event keeps them,
/// the occurrences it is limited to, each with the row it is written from,
/// and whether it cancels.
struct Planned {
    to: Vec<String>,
    only: Option<Vec<(DateTime<Utc>, Event)>>,
    cancel: bool,
    /// The changed occurrences its series leaves out, each with its row.
    leave_out: Vec<(DateTime<Utc>, Event)>,
    /// The guests the file names where they are not the recipients: a
    /// series version names every guest of the series (review round 2).
    named: Option<Vec<String>>,
}

/// The entries of `entries` that carry a mail address (no `@` is bare text
/// `attendee::parse` takes for one).
fn addressed(entries: &[String]) -> Vec<String> {
    entries
        .iter()
        .filter(|entry| cal_core::attendee::parse(entry).1.contains('@'))
        .cloned()
        .collect()
}

fn slot_of(row: &Event) -> Option<DateTime<Utc>> {
    cal_core::split_override_id(&row.id)
        .ok()
        .flatten()
        .map(|(_, slot)| slot)
}

/// The guests of `row` who are no guests of the series (`series`), each
/// once.
fn own_guests(row: &Event, series: &[String]) -> Vec<String> {
    let in_series = |address: &str| {
        series
            .iter()
            .any(|entry| same_address(&cal_core::attendee::parse(entry).1, address))
    };
    let mut guests: Vec<String> = Vec::new();
    for entry in addressed(&row.attendees) {
        let address = cal_core::attendee::parse(&entry).1;
        let named = guests
            .iter()
            .any(|seen| same_address(&cal_core::attendee::parse(seen).1, &address));
        if !in_series(&address) && !named {
            guests.push(entry);
        }
    }
    guests
}

/// One mail per changed occurrence of `rows` that is still standing in its
/// slot (none cancelled, none of `skip`), to its own guests ([`own_guests`]),
/// by slot: a file of several occurrences without their series is one
/// Outlook files only the first of (review round 1), so a guest of two
/// occurrences gets two mails.
fn per_occurrence(
    rows: &[Event],
    series: &[String],
    skip: &[DateTime<Utc>],
    cancel: bool,
) -> Vec<Planned> {
    let mut mails: Vec<(DateTime<Utc>, Planned)> = rows
        .iter()
        .filter(|row| !row.cancelled)
        .filter_map(|row| {
            let slot = slot_of(row)?;
            if skip.contains(&slot) {
                return None;
            }
            let guests = own_guests(row, series);
            (!guests.is_empty()).then(|| {
                (
                    slot,
                    Planned {
                        to: guests,
                        only: Some(vec![(slot, row.clone())]),
                        cancel,
                        leave_out: Vec::new(),
                        named: None,
                    },
                )
            })
        })
        .collect();
    mails.sort_by_key(|(slot, _)| *slot);
    mails.into_iter().map(|(_, planned)| planned).collect()
}

/// The mails one send makes (see [`MailSend`]). An invitation goes to the
/// series' guests, one mail per set of changed occurrences they are not
/// invited to ([`series_versions`]: the set that leaves nothing out first);
/// a guest of single changed occurrences only gets the file of each such
/// occurrence alone, as the whole-series file would put every occurrence into
/// their calendar (review round 7; Toni, 2026-11-29: "Zweite Mail im selben
/// Versand"). One mail per occurrence, shared by its guests. A changed occurrence that is gone — deleted with
/// its series, cut off with "this and all following" — is cancelled to its
/// own guests the same way: they never had the series' file, so neither its
/// cancellation nor its shorter rule reaches them.
fn plan(event: &Event, to: &[String], overrides: &[Event], send: MailSend<'_>) -> Vec<Planned> {
    let series = addressed(to);
    let mut planned = Vec::new();
    match send {
        MailSend::Cancel { gone } => {
            planned.push(Planned {
                to: series.clone(),
                only: None,
                cancel: true,
                leave_out: Vec::new(),
                named: None,
            });
            planned.extend(per_occurrence(gone, &series, &[], true));
        }
        MailSend::CancelOccurrence { slot, row } => planned.push(Planned {
            to: addressed(&row.attendees),
            only: Some(vec![(slot, row.clone())]),
            cancel: true,
            leave_out: Vec::new(),
            named: None,
        }),
        MailSend::Invite { gone } => {
            planned.extend(series_versions(event, &series, overrides));
            if event.recurrence.is_some() {
                planned.extend(per_occurrence(overrides, &series, &[], false));
                // An occurrence the series still holds is no cancellation,
                // whatever was read before the cut.
                let standing: Vec<DateTime<Utc>> = overrides
                    .iter()
                    .filter(|row| !row.cancelled)
                    .filter_map(slot_of)
                    .collect();
                planned.extend(per_occurrence(gone, &series, &standing, true));
            }
        }
    }
    planned
}

/// The series' mails of an invitation: one per set of changed occurrences
/// its guests are not invited to. A guest taken off a changed occurrence gets
/// the series without it — its slot deleted (EXDATE) rather than its VEVENT,
/// which would put it back into their calendar — as RFC 6638 servers write
/// each guest's copy (Toni, 2026-11-30: "Eigene Serienfassung"). Guests with
/// the same set share a mail; a set that leaves nothing out, where there is
/// one, comes first. Every file names all the series' guests, as those
/// servers keep the series' attendees and delete only the occurrences a
/// guest is not in (review round 2).
///
/// A changed occurrence's row names its guests as the provider keeps them
/// (Exchange reads them from the occurrence's own item, Google and CalDAV
/// carry them per occurrence; one whose item could not be read has the
/// series' guests), so one that names nobody is left out for everyone, as
/// its block in the file names nobody either (review round 7).
fn series_versions(event: &Event, series: &[String], overrides: &[Event]) -> Vec<Planned> {
    if series.is_empty() {
        return Vec::new();
    }
    let named: Vec<(DateTime<Utc>, &Event)> = if event.recurrence.is_some() {
        overrides
            .iter()
            .filter(|row| !row.cancelled)
            .filter_map(|row| slot_of(row).map(|slot| (slot, row)))
            .collect()
    } else {
        Vec::new()
    };
    // Guests in groups by what their series leaves out, in the order they
    // stand; the group left nothing out first.
    let mut groups: Vec<(Vec<DateTime<Utc>>, Vec<String>)> = Vec::new();
    for guest in series {
        let address = cal_core::attendee::parse(guest).1;
        let mut out: Vec<DateTime<Utc>> = named
            .iter()
            .filter(|(_, row)| {
                !row.attendees
                    .iter()
                    .any(|entry| same_address(&cal_core::attendee::parse(entry).1, &address))
            })
            .map(|(slot, _)| *slot)
            .collect();
        out.sort();
        match groups.iter_mut().find(|(slots, _)| *slots == out) {
            Some((_, guests)) => guests.push(guest.clone()),
            None => groups.push((out, vec![guest.clone()])),
        }
    }
    groups.sort_by(|(a, _), (b, _)| a.len().min(1).cmp(&b.len().min(1)).then(a.cmp(b)));
    groups
        .into_iter()
        .map(|(slots, to)| Planned {
            to,
            named: Some(series.to_vec()),
            only: None,
            cancel: false,
            leave_out: slots
                .iter()
                .filter_map(|slot| {
                    named
                        .iter()
                        .find(|(at, _)| at == slot)
                        .map(|(at, row)| (*at, (*row).clone()))
                })
                .collect(),
        })
        .collect()
}

fn recipients_of(entries: &[String]) -> Vec<MailRecipient> {
    entries
        .iter()
        .map(|entry| {
            let (name, address) = cal_core::attendee::parse(entry);
            MailRecipient { name, address }
        })
        .collect()
}

/// Who each mail of a send for `event` goes to, and what it is limited to,
/// without writing a file: for the send dialog to name a guest who gets a
/// mail of their own. The same plan as [`invitation_mails`].
pub fn invitation_plan(
    event: &Event,
    to: &[String],
    overrides: &[Event],
    send: MailSend<'_>,
) -> Vec<MailPlan> {
    plan(event, to, overrides, send)
        .into_iter()
        .filter(|planned| !planned.to.is_empty())
        .map(|planned| MailPlan {
            recipients: recipients_of(&planned.to),
            occurrences: occurrences_of(planned.only.as_deref()),
            cancel: planned.cancel,
            left_out: occurrences_of(Some(&planned.leave_out)),
        })
        .collect()
}

/// The mails for `event`, each with its file: to `to` (entries as the event
/// keeps them, `Name <address>` or an address), with the answers going to
/// `reply_to`, as `send` asks ([`MailSend`]). `overrides` are a series'
/// changed occurrences ([`series_for_invitation`]); they go along, and their
/// own guests get theirs. Entries without a mail address are left out; no
/// mail left is [`InvitationError::NoAttendees`].
pub fn invitation_mails(
    event: &Event,
    reply_to: &str,
    to: &[String],
    overrides: &[Event],
    send: MailSend<'_>,
    now: DateTime<Utc>,
) -> Result<Vec<InvitationMail>, InvitationError> {
    let reply_to = reply_to.trim();
    if reply_to.is_empty() {
        return Err(InvitationError::NoOrganizer);
    }
    let planned: Vec<Planned> = plan(event, to, overrides, send)
        .into_iter()
        .filter(|planned| !planned.to.is_empty())
        .collect();
    if planned.is_empty() {
        return Err(InvitationError::NoAttendees);
    }
    planned
        .into_iter()
        .map(|planned| {
            let (method, file_name, token) = if planned.cancel {
                (InvitationMethod::Cancel, "cancel.ics", "CANCEL")
            } else {
                (InvitationMethod::Request, "invite.ics", "REQUEST")
            };
            let leave_out: Vec<DateTime<Utc>> =
                planned.leave_out.iter().map(|(slot, _)| *slot).collect();
            let content = invitation_file(
                event,
                &Invitation {
                    method,
                    organizer: reply_to,
                    organizer_name: None,
                    attendees: planned.named.as_deref().unwrap_or(&planned.to),
                    sequence: invitation_sequence(now),
                    stamp: now,
                    overrides,
                    only: planned.only.as_deref(),
                    leave_out: &leave_out,
                },
            )?;
            Ok(InvitationMail {
                recipients: recipients_of(&planned.to),
                occurrences: occurrences_of(planned.only.as_deref()),
                cancel: planned.cancel,
                left_out: occurrences_of(Some(&planned.leave_out)),
                file_name: file_name.into(),
                mime_type: format!("text/calendar; method={token}"),
                content,
            })
        })
        .collect()
}

/// A fresh folder under `root` for one invitation file. A mail program may
/// read the attachment only when the mail goes out, so the file stays; the
/// folders of sends older than a week are cleared first. The desktop keeps
/// its under the system's temporary folder, the phone under the app's cache.
pub fn invitation_folder(root: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    clear_old_folders(root);
    let dir = root.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn clear_old_folders(root: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let week = std::time::Duration::from_secs(7 * 24 * 60 * 60);
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > week);
        if old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cal_core::{Calendar, NewEvent};

    /// Each send gets a folder of its own; a recent one stays.
    #[test]
    fn every_invitation_gets_a_folder_of_its_own() {
        let root = tempfile::tempdir().unwrap();
        let first = invitation_folder(root.path()).unwrap();
        std::fs::write(first.join("invite.ics"), "x").unwrap();
        let second = invitation_folder(root.path()).unwrap();
        assert_ne!(first, second);
        assert!(first.join("invite.ics").exists(), "a week has not passed");
        assert!(second.is_dir());
    }

    fn meeting() -> Event {
        let raw = serde_json::json!({
            "id": "ev-1",
            "calendar_id": "cal-1",
            "title": "Planning",
            "description": null,
            "location": null,
            "start": "2026-12-14T09:00:00Z",
            "end": "2026-12-14T10:00:00Z",
            "all_day": false,
            "recurrence": null,
            "color_label": null,
            "reminders": [],
            "sound": null,
            "attendees": ["Ana <ana@example.org>", "bo@example.org"],
            "created_at": "2026-11-28T09:00:00Z",
            "updated_at": "2026-11-28T09:00:00Z",
            "etag": null,
            "invites_by_file": true,
            "ical_uid": "plan-1@aperio"
        });
        serde_json::from_value(raw).expect("an event")
    }

    fn now() -> DateTime<Utc> {
        "2026-11-28T18:00:00Z".parse().unwrap()
    }

    /// The first mail of a send: the one tests about the whole appointment
    /// read.
    fn first_mail(
        event: &Event,
        reply_to: &str,
        to: &[String],
        overrides: &[Event],
        cancel: bool,
        now: DateTime<Utc>,
    ) -> Result<InvitationMail, InvitationError> {
        let send = if cancel {
            MailSend::Cancel { gone: &[] }
        } else {
            MailSend::Invite { gone: &[] }
        };
        invitation_mails(event, reply_to, to, overrides, send, now)
            .map(|mails| mails.into_iter().next().expect("a mail"))
    }

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    /// An update goes to the series' guests; a guest of one changed
    /// occurrence only gets no whole-series file (review round 7) but a
    /// mail of their own with that occurrence alone. A cancellation goes
    /// only to whom it names.
    #[test]
    fn an_update_goes_to_the_series_guests_only() {
        let mut series = meeting();
        series.recurrence = serde_json::from_value(serde_json::json!({
            "rrule": "FREQ=WEEKLY;COUNT=3", "exceptions": []
        }))
        .unwrap();
        let mut moved = meeting();
        moved.id = "ev-1::rid::2026-12-21T09:00:00Z".into();
        moved.attendees = vec![
            "ANA@example.org".into(),
            "bo@example.org".into(),
            "Carl <carl@example.org>".into(),
        ];
        let to = series.attendees.clone();
        let mails = invitation_mails(
            &series,
            "me@example.com",
            &to,
            &[moved.clone()],
            MailSend::Invite { gone: &[] },
            now(),
        )
        .unwrap();
        let [mail, carls] = mails.as_slice() else {
            panic!("two mails, got {mails:?}")
        };
        let addresses: Vec<&str> = mail.recipients.iter().map(|r| r.address.as_str()).collect();
        assert_eq!(addresses, ["ana@example.org", "bo@example.org"]);
        assert!(mail.occurrences.is_empty());
        assert!(mail.content.contains("RRULE"));
        // Carl's: that occurrence alone, with its guests, no series.
        assert_eq!(carls.recipients.len(), 1);
        assert_eq!(carls.recipients[0].address, "carl@example.org");
        let slots: Vec<DateTime<Utc>> = carls.occurrences.iter().map(|o| o.slot).collect();
        assert_eq!(slots, [at("2026-12-21T09:00:00Z")]);
        assert!(!carls.content.contains("RRULE"), "{}", carls.content);
        assert!(carls.content.contains("RECURRENCE-ID"), "{}", carls.content);
        assert!(
            carls.content.contains("METHOD:REQUEST"),
            "{}",
            carls.content
        );
        // The plan names the same mails before any file is written.
        let plan = invitation_plan(
            &series,
            &to,
            &[moved.clone()],
            MailSend::Invite { gone: &[] },
        );
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[1].recipients[0].address, "carl@example.org");
        assert_eq!(
            plan[1].occurrences,
            [MailOccurrence {
                slot: at("2026-12-21T09:00:00Z"),
                start: moved.start,
                all_day: false,
            }]
        );
        let cancel = first_mail(
            &series,
            "me@example.com",
            &["bo@example.org".into()],
            &[moved],
            true,
            now(),
        )
        .unwrap();
        assert_eq!(cancel.recipients.len(), 1);
    }

    /// One mail per changed occurrence, shared by its guests of no series;
    /// a guest of two gets two (Outlook files one meeting per mail, review
    /// round 1); a cancelled occurrence invites nobody; a moved one is named
    /// where it is now.
    #[test]
    fn guests_of_single_occurrences_get_one_mail_each_set() {
        let mut series = meeting();
        series.recurrence = serde_json::from_value(serde_json::json!({
            "rrule": "FREQ=WEEKLY;COUNT=4", "exceptions": []
        }))
        .unwrap();
        let row = |slot: &str, guests: &[&str], cancelled: bool| {
            let mut row = meeting();
            row.id = format!("ev-1::rid::{slot}");
            row.attendees = guests.iter().map(|g| g.to_string()).collect();
            row.cancelled = cancelled;
            row
        };
        let overrides = [
            row(
                "2026-12-21T09:00:00Z",
                &[
                    "ana@example.org",
                    "bo@example.org",
                    "carl@example.org",
                    "dora@example.org",
                ],
                false,
            ),
            row(
                "2026-12-28T09:00:00Z",
                &["ana@example.org", "bo@example.org", "carl@example.org"],
                false,
            ),
            row("2027-01-04T09:00:00Z", &["eve@example.org"], true),
        ];
        let to = series.attendees.clone();
        let mails = invitation_mails(
            &series,
            "me@example.com",
            &to,
            &overrides,
            MailSend::Invite { gone: &[] },
            now(),
        )
        .unwrap();
        let said: Vec<(Vec<&str>, Vec<DateTime<Utc>>)> = mails
            .iter()
            .map(|m| {
                (
                    m.recipients.iter().map(|r| r.address.as_str()).collect(),
                    m.occurrences.iter().map(|o| o.slot).collect(),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                (vec!["ana@example.org", "bo@example.org"], vec![]),
                (
                    vec!["carl@example.org", "dora@example.org"],
                    vec![at("2026-12-21T09:00:00Z")]
                ),
                (vec!["carl@example.org"], vec![at("2026-12-28T09:00:00Z")]),
            ]
        );
        assert!(mails[1..]
            .iter()
            .all(|m| m.content.matches("BEGIN:VEVENT").count() == 1));
    }

    /// The cancellation of one occurrence goes to its guests, with that
    /// occurrence alone (Toni, 2026-11-29).
    #[test]
    fn the_cancellation_of_one_occurrence_goes_to_its_guests() {
        let mut series = meeting();
        series.recurrence = serde_json::from_value(serde_json::json!({
            "rrule": "FREQ=WEEKLY;COUNT=4", "exceptions": []
        }))
        .unwrap();
        let slot = at("2026-12-21T09:00:00Z");
        let mut row = meeting();
        row.start = slot;
        row.end = at("2026-12-21T10:00:00Z");
        row.attendees.push("carl@example.org".into());
        let to = series.attendees.clone();
        let mails = invitation_mails(
            &series,
            "me@example.com",
            &to,
            &[],
            MailSend::CancelOccurrence { slot, row: &row },
            now(),
        )
        .unwrap();
        let [mail] = mails.as_slice() else {
            panic!("one mail, got {mails:?}")
        };
        assert_eq!(mail.recipients.len(), 3);
        assert_eq!(
            mail.occurrences,
            [MailOccurrence {
                slot,
                start: slot,
                all_day: false,
            }]
        );
        assert_eq!(mail.file_name, "cancel.ics");
        assert!(mail.content.contains("METHOD:CANCEL"), "{}", mail.content);
        assert!(
            mail.content.contains("RECURRENCE-ID:20261221T090000Z"),
            "{}",
            mail.content
        );
        assert!(!mail.content.contains("RRULE"), "{}", mail.content);
    }

    /// A weekly series of four, and a changed occurrence of it in `slot`
    /// with `guests`.
    fn series_and_row(slot: &str, guests: &[&str]) -> (Event, Event) {
        let mut series = meeting();
        series.recurrence = serde_json::from_value(serde_json::json!({
            "rrule": "FREQ=WEEKLY;COUNT=4", "exceptions": []
        }))
        .unwrap();
        let mut row = meeting();
        row.id = format!("ev-1::rid::{slot}");
        row.start = at(slot);
        row.end = at(slot) + chrono::Duration::hours(1);
        row.attendees = guests.iter().map(|g| g.to_string()).collect();
        (series, row)
    }

    /// The cancellation of a deleted series reaches a guest of one changed
    /// occurrence alone too, who never had the series' file: a cancellation
    /// of that occurrence, in the same send (TODO: "Die Absage einer
    /// gelöschten Serie erreicht Gäste nur einzelner Vorkommen nicht").
    #[test]
    fn a_deleted_series_cancels_its_occurrences_to_their_own_guests() {
        let (series, row) = series_and_row(
            "2026-12-21T09:00:00Z",
            &["ana@example.org", "carl@example.org"],
        );
        let to = series.attendees.clone();
        let gone = [row];
        let mails = invitation_mails(
            &series,
            "me@example.com",
            &to,
            &[],
            MailSend::Cancel { gone: &gone },
            now(),
        )
        .unwrap();
        let [whole, carls] = mails.as_slice() else {
            panic!("two mails, got {mails:?}")
        };
        assert!(whole.cancel && whole.occurrences.is_empty());
        assert_eq!(whole.recipients.len(), 2);
        // Carl alone: Ana is a guest of the series and has its cancellation.
        let addresses: Vec<&str> = carls
            .recipients
            .iter()
            .map(|r| r.address.as_str())
            .collect();
        assert_eq!(addresses, ["carl@example.org"]);
        assert!(carls.cancel);
        assert_eq!(carls.file_name, "cancel.ics");
        assert!(carls.content.contains("METHOD:CANCEL"), "{}", carls.content);
        assert!(
            carls.content.contains("RECURRENCE-ID:20261221T090000Z"),
            "{}",
            carls.content
        );
        assert!(!carls.content.contains("RRULE"), "{}", carls.content);
        // The plan says the same before any file is written.
        let plan = invitation_plan(&series, &to, &[], MailSend::Cancel { gone: &gone });
        let cancels: Vec<bool> = plan.iter().map(|mail| mail.cancel).collect();
        assert_eq!(cancels, [true, true]);
        assert_eq!(plan[1].occurrences[0].slot, at("2026-12-21T09:00:00Z"));
    }

    /// "This and all following" cut a changed occurrence off: its own guests
    /// get its cancellation with the update the series' guests get; one the
    /// series still holds is no cancellation (TODO: „Dieses und alle
    /// folgenden löschen“).
    #[test]
    fn a_cut_cancels_the_occurrences_it_took_to_their_own_guests() {
        let (series, cut) = series_and_row("2026-12-28T09:00:00Z", &["dora@example.org"]);
        let (_, kept) = series_and_row(
            "2026-12-21T09:00:00Z",
            &["ana@example.org", "bo@example.org", "carl@example.org"],
        );
        let to = series.attendees.clone();
        let gone = [cut, kept.clone()];
        let plan = invitation_plan(
            &series,
            &to,
            std::slice::from_ref(&kept),
            MailSend::Invite { gone: &gone },
        );
        let said: Vec<(bool, Vec<&str>, Vec<DateTime<Utc>>)> = plan
            .iter()
            .map(|mail| {
                (
                    mail.cancel,
                    mail.recipients.iter().map(|r| r.address.as_str()).collect(),
                    mail.occurrences.iter().map(|o| o.slot).collect(),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                (false, vec!["ana@example.org", "bo@example.org"], vec![]),
                (
                    false,
                    vec!["carl@example.org"],
                    vec![at("2026-12-21T09:00:00Z")]
                ),
                (
                    true,
                    vec!["dora@example.org"],
                    vec![at("2026-12-28T09:00:00Z")]
                ),
            ]
        );
        let mails = invitation_mails(
            &series,
            "me@example.com",
            &to,
            &[kept],
            MailSend::Invite { gone: &gone },
            now(),
        )
        .unwrap();
        let methods: Vec<(&str, bool)> = mails
            .iter()
            .map(|mail| {
                (
                    mail.file_name.as_str(),
                    mail.content.contains("METHOD:CANCEL"),
                )
            })
            .collect();
        assert_eq!(
            methods,
            [
                ("invite.ics", false),
                ("invite.ics", false),
                ("cancel.ics", true)
            ]
        );
    }

    /// A guest of the series taken off one changed occurrence gets the
    /// series without it: its slot deleted, no block for it, in a mail of
    /// their own; the others share the series with it (Toni, 2026-11-30:
    /// "Eigene Serienfassung"). One that names nobody is left out for all.
    #[test]
    fn a_guest_taken_off_an_occurrence_gets_the_series_without_it() {
        let (series, moved) = series_and_row("2026-12-21T09:00:00Z", &["ANA@example.org"]);
        let to = series.attendees.clone();
        let overrides = [moved.clone()];
        let plan = invitation_plan(&series, &to, &overrides, MailSend::Invite { gone: &[] });
        let said: Vec<(Vec<&str>, Vec<DateTime<Utc>>)> = plan
            .iter()
            .map(|mail| {
                (
                    mail.recipients.iter().map(|r| r.address.as_str()).collect(),
                    mail.left_out.iter().map(|o| o.slot).collect(),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                (vec!["ana@example.org"], vec![]),
                (vec!["bo@example.org"], vec![at("2026-12-21T09:00:00Z")]),
            ]
        );
        assert!(plan
            .iter()
            .all(|mail| mail.occurrences.is_empty() && !mail.cancel));
        let mails = invitation_mails(
            &series,
            "me@example.com",
            &to,
            &overrides,
            MailSend::Invite { gone: &[] },
            now(),
        )
        .unwrap();
        let [anas, bos] = mails.as_slice() else {
            panic!("two mails, got {mails:?}")
        };
        assert_eq!(
            anas.content.matches("BEGIN:VEVENT").count(),
            2,
            "{}",
            anas.content
        );
        assert!(anas.content.contains("RECURRENCE-ID"), "{}", anas.content);
        assert!(!anas.content.contains("EXDATE"), "{}", anas.content);
        assert_eq!(
            bos.content.matches("BEGIN:VEVENT").count(),
            1,
            "{}",
            bos.content
        );
        assert!(!bos.content.contains("RECURRENCE-ID"), "{}", bos.content);
        // Each file names every guest of the series on the series itself;
        // the changed occurrence names its own (review round 2).
        let unfolded = |text: &str| text.replace("\r\n ", "").replace("\n ", "");
        let (anas_head, anas_block) = {
            let text = unfolded(&anas.content);
            let at = text.find("RECURRENCE-ID").expect("a changed occurrence");
            (text[..at].to_string(), text[at..].to_string())
        };
        assert!(anas_head.contains("mailto:bo@example.org"), "{anas_head}");
        assert!(anas_head.contains("mailto:ana@example.org"), "{anas_head}");
        assert!(!anas_block.contains("bo@example.org"), "{anas_block}");
        let bos_text = unfolded(&bos.content);
        assert!(bos_text.contains("mailto:ana@example.org"), "{bos_text}");
        assert!(bos_text.contains("mailto:bo@example.org"), "{bos_text}");
        assert!(bos.content.contains("RRULE"), "{}", bos.content);
        assert!(
            bos.content
                .lines()
                .any(|line| line.starts_with("EXDATE") && line.contains("20261221T090000Z")),
            "{}",
            bos.content
        );
        assert_eq!(
            bos.left_out,
            [MailOccurrence {
                slot: at("2026-12-21T09:00:00Z"),
                start: moved.start,
                all_day: false,
            }]
        );

        // An occurrence that lost every guest is left out for everyone.
        let (_, alone) = series_and_row("2026-12-21T09:00:00Z", &[]);
        let plan = invitation_plan(&series, &to, &[alone], MailSend::Invite { gone: &[] });
        let [all] = plan.as_slice() else {
            panic!("one mail, got {plan:?}")
        };
        assert_eq!(all.recipients.len(), 2);
        assert_eq!(all.left_out.len(), 1);
    }

    /// The mail goes to every attendee with an address, carries the file as
    /// `invite.ics`, and names the reply address as organizer.
    #[test]
    fn the_mail_goes_to_the_attendees_with_the_file() {
        let event = meeting();
        let mut to = event.attendees.clone();
        to.push("Nobody".into());
        let mail = first_mail(&event, " me@example.com ", &to, &[], false, now()).unwrap();
        assert_eq!(
            mail.recipients,
            [
                MailRecipient {
                    name: Some("Ana".into()),
                    address: "ana@example.org".into(),
                },
                MailRecipient {
                    name: None,
                    address: "bo@example.org".into(),
                },
            ]
        );
        assert_eq!(mail.file_name, "invite.ics");
        assert_eq!(mail.mime_type, "text/calendar; method=REQUEST");
        assert!(mail.content.contains("METHOD:REQUEST"), "{}", mail.content);
        assert!(
            mail.content.contains("UID:plan-1@aperio"),
            "{}",
            mail.content
        );
        assert!(
            mail.content.contains("mailto:me@example.com"),
            "{}",
            mail.content
        );
        assert!(!mail.content.contains("Nobody"), "{}", mail.content);
    }

    #[test]
    fn a_cancellation_is_its_own_file() {
        let event = meeting();
        let mail =
            first_mail(&event, "me@example.com", &event.attendees, &[], true, now()).unwrap();
        assert_eq!(mail.file_name, "cancel.ics");
        assert_eq!(mail.mime_type, "text/calendar; method=CANCEL");
        assert!(mail.content.contains("METHOD:CANCEL"), "{}", mail.content);
    }

    #[test]
    fn nobody_to_send_to_or_no_reply_address_is_no_mail() {
        let event = meeting();
        assert_eq!(
            first_mail(
                &event,
                "me@example.com",
                &["Nobody".into()],
                &[],
                false,
                now()
            ),
            Err(InvitationError::NoAttendees)
        );
        assert_eq!(
            first_mail(&event, "  ", &event.attendees, &[], false, now()),
            Err(InvitationError::NoOrganizer)
        );
        let no_uid = Event {
            ical_uid: None,
            ..event.clone()
        };
        assert_eq!(
            first_mail(
                &no_uid,
                "me@example.com",
                &event.attendees,
                &[],
                false,
                now()
            ),
            Err(InvitationError::NoUid)
        );
    }

    fn calendar(id: &str, by_file: bool, keeps_uid: bool) -> Calendar {
        let raw = serde_json::json!({
            "id": id,
            "name": id,
            "color": null,
            "read_only": false,
            "invites_by_file": by_file,
            "keeps_uid": keeps_uid
        });
        serde_json::from_value(raw).expect("a calendar")
    }

    fn new_meeting() -> NewEvent {
        let raw = serde_json::json!({
            "title": "Planning",
            "description": null,
            "location": null,
            "start": "2026-12-14T09:00:00Z",
            "end": "2026-12-14T10:00:00Z",
            "all_day": false,
            "recurrence": null,
            "color_label": null,
            "reminders": [],
            "sound": null,
            "attendees": ["ana@example.org"],
            "invites_by_file": true
        });
        serde_json::from_value(raw).expect("a new event")
    }

    /// A create invited by file keeps the choice where the calendar offers
    /// it and loses it elsewhere; its UID is the adapter's to give.
    #[test]
    fn a_create_invited_by_file_keeps_the_choice_only_where_offered() {
        let calendars = [
            calendar("keeps", true, true),
            calendar("google", true, false),
            calendar("graph", false, false),
        ];
        let guard = |calendar_id: &str, mut event: NewEvent| {
            crate::event_write::guard_invites_by_file(&mut event, &calendars, calendar_id);
            event
        };

        let kept = guard("keeps", new_meeting());
        assert!(kept.invites_by_file);
        assert_eq!(kept.uid_to_keep, None, "the adapter mints it");
        // One the request brings stays.
        let given = guard(
            "keeps",
            NewEvent {
                uid_to_keep: Some("file-1@example.net".into()),
                ..new_meeting()
            },
        );
        assert_eq!(given.uid_to_keep.as_deref(), Some("file-1@example.net"));

        let google = guard("google", new_meeting());
        assert!(google.invites_by_file);
        assert_eq!(google.uid_to_keep, None);

        for elsewhere in ["graph", "unknown"] {
            let dropped = guard(elsewhere, new_meeting());
            assert!(!dropped.invites_by_file, "{elsewhere}");
            assert_eq!(dropped.uid_to_keep, None, "{elsewhere}");
        }
        // Not asked for: nothing happens.
        let provider = guard(
            "keeps",
            NewEvent {
                invites_by_file: false,
                ..new_meeting()
            },
        );
        assert_eq!(provider.uid_to_keep, None);
    }
}
