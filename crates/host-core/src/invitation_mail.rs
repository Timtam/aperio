//! The mail that carries an invitation the user sends as a file
//! (DESIGN-invitation-file.md, E2, E3, E9): who it goes to and the file it
//! carries. The hosts hand it to the mail program — the desktop through
//! Simple MAPI, the phone through its mail composer — and the user writes the
//! covering text there, in whatever language the guests read.
//!
//! The file itself is `ical_mapping::invitation_file`; this module adds only
//! what a mail needs around it, so both hosts address it alike.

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
/// for a cancellation, which carries the meeting alone. A cancellation
/// cancels the whole and takes no changed occurrence along, and it is made
/// after the meeting was deleted (stage 7), when no series can be read any
/// more: the row read before the delete is all there is.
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
    /// `invite.ics`, or `cancel.ics` for a cancellation.
    pub file_name: String,
    /// `text/calendar; method=REQUEST` (or `CANCEL`), so mail programs show
    /// it as an invitation.
    pub mime_type: String,
    /// The iCalendar file.
    pub content: String,
}

/// The mail for `event`, sent to `to` (entries as the event keeps them,
/// `Name <address>` or an address) with the answers going to `reply_to`.
/// `overrides` are a series' changed occurrences ([`series_for_invitation`]);
/// they go along.
/// `cancel` makes it a cancellation. Entries without a mail address (no
/// `@`; `attendee::parse` takes bare text for one) are left out; none left
/// is [`InvitationError::NoAttendees`].
pub fn invitation_mail(
    event: &Event,
    reply_to: &str,
    to: &[String],
    overrides: &[Event],
    cancel: bool,
    now: DateTime<Utc>,
) -> Result<InvitationMail, InvitationError> {
    let reply_to = reply_to.trim();
    if reply_to.is_empty() {
        return Err(InvitationError::NoOrganizer);
    }
    let addressed: Vec<String> = to
        .iter()
        .filter(|entry| cal_core::attendee::parse(entry).1.contains('@'))
        .cloned()
        .collect();
    // An update goes to the guests of its changed occurrences too: one added
    // to an occurrence only is in the file and must get it (review round 6).
    // A cancellation goes to whom it names.
    let mut recipients_of = addressed.clone();
    if !cancel {
        for occurrence in overrides.iter().filter(|o| !o.cancelled) {
            for entry in &occurrence.attendees {
                let address = cal_core::attendee::parse(entry).1;
                let known = recipients_of.iter().any(|known| {
                    cal_core::attendee::same_address(&cal_core::attendee::parse(known).1, &address)
                });
                if address.contains('@') && !known {
                    recipients_of.push(entry.clone());
                }
            }
        }
    }
    let method = if cancel {
        InvitationMethod::Cancel
    } else {
        InvitationMethod::Request
    };
    let content = invitation_file(
        event,
        &Invitation {
            method,
            organizer: reply_to,
            organizer_name: None,
            attendees: &addressed,
            sequence: invitation_sequence(now),
            stamp: now,
            overrides,
        },
    )?;
    let recipients = recipients_of
        .iter()
        .map(|entry| {
            let (name, address) = cal_core::attendee::parse(entry);
            MailRecipient { name, address }
        })
        .collect();
    let (file_name, token) = if cancel {
        ("cancel.ics", "CANCEL")
    } else {
        ("invite.ics", "REQUEST")
    };
    Ok(InvitationMail {
        recipients,
        file_name: file_name.into(),
        mime_type: format!("text/calendar; method={token}"),
        content,
    })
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

    /// An update also goes to the guests of its changed occurrences, each
    /// once; a cancellation only to whom it names (review round 6).
    #[test]
    fn an_update_goes_to_the_guests_of_its_changed_occurrences_too() {
        let mut series = meeting();
        series.recurrence = serde_json::from_value(serde_json::json!({
            "rrule": "FREQ=WEEKLY;COUNT=3", "exceptions": []
        }))
        .unwrap();
        let mut moved = meeting();
        moved.id = "ev-1::rid::2026-12-21T09:00:00Z".into();
        moved.attendees = vec!["ANA@example.org".into(), "Carl <carl@example.org>".into()];
        let to = series.attendees.clone();
        let mail = invitation_mail(
            &series,
            "me@example.com",
            &to,
            &[moved.clone()],
            false,
            now(),
        )
        .unwrap();
        let addresses: Vec<&str> = mail.recipients.iter().map(|r| r.address.as_str()).collect();
        assert_eq!(
            addresses,
            ["ana@example.org", "bo@example.org", "carl@example.org"]
        );
        let cancel = invitation_mail(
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

    /// The mail goes to every attendee with an address, carries the file as
    /// `invite.ics`, and names the reply address as organizer.
    #[test]
    fn the_mail_goes_to_the_attendees_with_the_file() {
        let event = meeting();
        let mut to = event.attendees.clone();
        to.push("Nobody".into());
        let mail = invitation_mail(&event, " me@example.com ", &to, &[], false, now()).unwrap();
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
            invitation_mail(&event, "me@example.com", &event.attendees, &[], true, now()).unwrap();
        assert_eq!(mail.file_name, "cancel.ics");
        assert_eq!(mail.mime_type, "text/calendar; method=CANCEL");
        assert!(mail.content.contains("METHOD:CANCEL"), "{}", mail.content);
    }

    #[test]
    fn nobody_to_send_to_or_no_reply_address_is_no_mail() {
        let event = meeting();
        assert_eq!(
            invitation_mail(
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
            invitation_mail(&event, "  ", &event.attendees, &[], false, now()),
            Err(InvitationError::NoOrganizer)
        );
        let no_uid = Event {
            ical_uid: None,
            ..event.clone()
        };
        assert_eq!(
            invitation_mail(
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
