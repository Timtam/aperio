//! Sending an invitation as a file from the user's own mail program
//! (DESIGN-invitation-file.md, stage 4): the file is built by
//! `host_core::invitation_mail`, written next to Aperio's other temporary
//! files, and handed to the default mail program. Where none takes it, the
//! file is saved in the downloads folder, and the answer says where.
//!
//! And the guests' answers (stage 6): those a reply file brings, entered by
//! `host_core::invitation_reply`, and those a meeting shows.

use std::path::PathBuf;
use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::{Event, InvitationReply};
use chrono::Utc;
use host_core::cache::CacheStore;
use host_core::invitation_mail::{InvitationError, MailPlan, MailSend};
use host_core::invitation_reply::{GuestAnswer, PrefAnswerStore, ReplyOutcome};
use host_core::registry::AdapterRegistry;
use serde::Serialize;
use tauri::State;

use super::{CommandError, CommandResult};
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;
use crate::mail_handoff::{hand_to_mail_program, Handoff, Recipient};
use crate::reminders::SchedulerHandle;

/// Enter the guests' answers a reply file brought, each at its meeting
/// (`host_core::invitation_reply`): one outcome per answer, in order.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn apply_invitation_replies(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    scheduler: State<'_, SchedulerHandle>,
    adapter: State<'_, LocalAdapter>,
    db: State<'_, DbHandle>,
    event_log: State<'_, Arc<EventLogWriter>>,
    replies: Vec<InvitationReply>,
) -> CommandResult<Vec<ReplyOutcome>> {
    let shared = db.shared();
    let store = PrefAnswerStore {
        db: &shared,
        event_log: &event_log,
    };
    let applied = host_core::invitation_reply::apply_invitation_replies(
        &registry, &cache, &adapter, &store, replies,
    )
    .await;
    // A calendar an answer was written to (the core invalidated its cache)
    // is read again, as after an RSVP.
    for calendar in &applied.written_calendars {
        scheduler.external_calendar_written(calendar);
    }
    if !applied.written_calendars.is_empty() {
        scheduler.invalidate();
    }
    Ok(applied.outcomes)
}

/// The answers of a meeting's guests, for a meeting invited by file; none
/// for any other (`host_core::invitation_reply::guest_answers`).
/// `occurrence` is the slot of an occurrence the surface expanded from its
/// series, so the answers kept for that occurrence count.
#[tauri::command]
pub async fn invitation_guest_answers(
    db: State<'_, DbHandle>,
    event_log: State<'_, Arc<EventLogWriter>>,
    event: Event,
    occurrence: Option<chrono::DateTime<Utc>>,
) -> CommandResult<Vec<GuestAnswer>> {
    let shared = db.shared();
    let store = PrefAnswerStore {
        db: &shared,
        event_log: &event_log,
    };
    host_core::invitation_reply::guest_answers_from(&event, occurrence, &store).map_err(|message| {
        CommandError {
            code: "internal",
            message,
        }
    })
}

/// What became of the invitation.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InvitationSent {
    /// The mail program opened the new mail.
    Handed,
    /// The user closed the new mail without sending it.
    Abandoned,
    /// No mail program took it: the file is saved at `path`.
    Saved { path: String },
}

/// One occurrence a cancellation is for (`send_invitation_mail`): its slot,
/// and the occurrence as it stood, whose guests it goes to.
#[derive(Debug, serde::Deserialize)]
pub struct OccurrenceCancel {
    pub slot: chrono::DateTime<Utc>,
    pub row: Event,
}

/// What a send asks, from the frontend's answers. `gone` are the changed
/// occurrences a delete or a cut took, read before it: their own guests get
/// their cancellation in the same send.
fn mail_send<'a>(
    cancel: bool,
    occurrence: Option<&'a OccurrenceCancel>,
    gone: &'a [Event],
) -> MailSend<'a> {
    match (cancel, occurrence) {
        (true, Some(one)) => MailSend::CancelOccurrence {
            slot: one.slot,
            row: &one.row,
        },
        (true, None) => MailSend::Cancel { gone },
        (false, _) => MailSend::Invite { gone },
    }
}

/// One mail of a send, and what became of it.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SentMail {
    pub recipients: Vec<host_core::invitation_mail::MailRecipient>,
    /// The occurrences it was limited to; empty for the whole appointment.
    pub occurrences: Vec<host_core::invitation_mail::MailOccurrence>,
    /// Whether it was a cancellation: an update also cancels what it cut
    /// off to its own guests.
    pub cancel: bool,
    /// The changed occurrences its series left out: its guests were taken
    /// off them.
    pub left_out: Vec<host_core::invitation_mail::MailOccurrence>,
    pub sent: InvitationSent,
}

/// Who each mail of a send goes to, before anything is written
/// (`host_core::invitation_mail::invitation_plan`): for the send dialog to
/// name a guest of single occurrences, who gets a mail of their own.
#[tauri::command]
pub async fn invitation_mail_plan(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    event: Event,
    to: Option<Vec<String>>,
    cancel: Option<bool>,
    occurrence: Option<OccurrenceCancel>,
    gone: Option<Vec<Event>>,
) -> CommandResult<Vec<MailPlan>> {
    let to = to.unwrap_or_else(|| event.attendees.clone());
    let cancel = cancel.unwrap_or(false);
    let gone = gone.unwrap_or_default();
    let (event, overrides) =
        host_core::invitation_mail::rows_for_invitation(&registry, &cache, event, cancel).await?;
    Ok(host_core::invitation_mail::invitation_plan(
        &event,
        &to,
        &overrides,
        mail_send(cancel, occurrence.as_ref(), &gone),
    ))
}

/// The changed occurrences of the series `event`, read as a send reads them
/// (`host_core::invitation_mail::series_for_invitation`): from the provider
/// wherever the cache is not known to be whole. A delete or a cut reads them
/// before it, for the cancellations of their own guests (`gone`).
#[tauri::command]
pub async fn invitation_series_rows(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    event: Event,
) -> CommandResult<Vec<Event>> {
    let (_, rows) =
        host_core::invitation_mail::series_for_invitation(&registry, &cache, event).await?;
    Ok(rows)
}

/// Hand the mails for `event` to the mail program, one after the other: to
/// its attendees, or to `to` where given (a cancellation for removed
/// attendees), with the answers going to `reply_to` — one mail per set of
/// changed occurrences its guests are off (Toni, 2026-11-30); for each
/// changed occurrence, a mail of its own to its guests who are no guest of
/// the series (Toni, 2026-11-29); and the cancellations of what `gone` holds.
/// `subject` is the frontend's, as it speaks the user's language; `cancel`
/// makes it a cancellation, of `occurrence` alone where given. `gone` are
/// the changed occurrences a delete or a cut took, read before it.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn send_invitation_mail(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    event: Event,
    reply_to: String,
    subject: String,
    to: Option<Vec<String>>,
    cancel: Option<bool>,
    occurrence: Option<OccurrenceCancel>,
    gone: Option<Vec<Event>>,
) -> CommandResult<Vec<SentMail>> {
    let to = to.unwrap_or_else(|| event.attendees.clone());
    let cancel = cancel.unwrap_or(false);
    let gone = gone.unwrap_or_default();
    // The series as it stands now, and its changed occurrences, which go
    // along: from the provider where the cache may miss some. A cancellation
    // is the row it was offered with (the meeting may be deleted).
    let (event, overrides) =
        host_core::invitation_mail::rows_for_invitation(&registry, &cache, event, cancel).await?;
    let mails = host_core::invitation_mail::invitation_mails(
        &event,
        &reply_to,
        &to,
        &overrides,
        mail_send(cancel, occurrence.as_ref(), &gone),
        Utc::now(),
    )
    .map_err(invitation_error)?;
    let mut sent = Vec::with_capacity(mails.len());
    for mail in mails {
        let outcome = hand_one(&subject, &mail).await?;
        sent.push(SentMail {
            recipients: mail.recipients,
            occurrences: mail.occurrences,
            cancel: mail.cancel,
            left_out: mail.left_out,
            sent: outcome,
        });
    }
    Ok(sent)
}

/// Hand one mail to the mail program; where none takes it, save its file.
/// Each mail gets a folder of its own, as every file of a send has the same
/// name.
async fn hand_one(
    subject: &str,
    mail: &host_core::invitation_mail::InvitationMail,
) -> CommandResult<InvitationSent> {
    let dir = scratch_dir()?;
    let file = dir.join(&mail.file_name);
    std::fs::write(&file, &mail.content).map_err(|err| CommandError {
        code: "invitation_file",
        message: format!("could not write {}: {err}", file.display()),
    })?;
    let handoff = {
        let subject = subject.to_string();
        let file = file.clone();
        let file_name = mail.file_name.clone();
        let recipients: Vec<(Option<String>, String)> = mail
            .recipients
            .iter()
            .map(|r| (r.name.clone(), r.address.clone()))
            .collect();
        tokio::task::spawn_blocking(move || {
            let recipients: Vec<Recipient<'_>> = recipients
                .iter()
                .map(|(name, address)| Recipient {
                    name: name.as_deref(),
                    address,
                })
                .collect();
            hand_to_mail_program(&subject, &recipients, &file, &file_name)
        })
        .await
        .unwrap_or_else(|err| Handoff::Unavailable(format!("the hand-off panicked: {err}")))
    };
    match handoff {
        Handoff::Taken => Ok(InvitationSent::Handed),
        Handoff::Abandoned => Ok(InvitationSent::Abandoned),
        Handoff::Unavailable(why) => {
            tracing::info!(
                target: "aperio::invitations",
                %why,
                "no mail program took the invitation; saving the file",
            );
            let target = save_target(subject, &mail.file_name)?;
            std::fs::copy(&file, &target).map_err(|err| CommandError {
                code: "invitation_file",
                message: format!("could not save {}: {err}", target.display()),
            })?;
            Ok(InvitationSent::Saved {
                path: target.display().to_string(),
            })
        }
    }
}

fn invitation_error(err: InvitationError) -> CommandError {
    let code = match err {
        InvitationError::NoUid => "invitation_no_uid",
        InvitationError::NoAttendees => "invitation_no_attendees",
        InvitationError::NoOrganizer => "invitation_no_reply_address",
    };
    CommandError {
        code,
        message: err.to_string(),
    }
}

/// A fresh folder for one invitation file, under the system's temporary
/// folder ([`host_core::invitation_mail::invitation_folder`]).
fn scratch_dir() -> CommandResult<PathBuf> {
    let root = std::env::temp_dir().join("Aperio").join("invitations");
    host_core::invitation_mail::invitation_folder(&root).map_err(|err| CommandError {
        code: "invitation_file",
        message: format!("could not create a folder under {}: {err}", root.display()),
    })
}

/// Where a file no mail program took is saved: the downloads folder (else
/// the home folder), named after the subject, never over an existing file.
fn save_target(subject: &str, fallback: &str) -> CommandResult<PathBuf> {
    let dir = dirs::download_dir()
        .or_else(dirs::home_dir)
        .ok_or_else(|| CommandError {
            code: "invitation_file",
            message: "no downloads or home folder to save the invitation in".into(),
        })?;
    let stem = file_stem(subject).unwrap_or_else(|| fallback.trim_end_matches(".ics").to_string());
    let mut target = dir.join(format!("{stem}.ics"));
    let mut n = 2;
    while target.exists() {
        target = dir.join(format!("{stem} ({n}).ics"));
        n += 1;
    }
    Ok(target)
}

/// `subject` as a file name: without the characters Windows forbids and
/// without control characters, at most 80 characters, `None` if nothing is
/// left.
fn file_stem(subject: &str) -> Option<String> {
    let cleaned: String = subject
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
        .take(80)
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    (!trimmed.is_empty() && !names_a_device(trimmed)).then(|| trimmed.to_string())
}

/// Whether Windows takes `stem` (up to its first dot, any case) for a device
/// rather than a file: CON, PRN, AUX, NUL, COM0-9, LPT0-9, with superscript
/// digits too, and CONIN$ and CONOUT$.
fn names_a_device(stem: &str) -> bool {
    let name = stem
        .split('.')
        .next()
        .unwrap_or(stem)
        .trim()
        .to_ascii_uppercase();
    if matches!(
        name.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let numbered = |prefix: &str| {
        name.strip_prefix(prefix).is_some_and(|rest| {
            let mut chars = rest.chars();
            matches!(
                (chars.next(), chars.next()),
                (Some('0'..='9' | '\u{00B9}' | '\u{00B2}' | '\u{00B3}'), None)
            )
        })
    };
    numbered("COM") || numbered("LPT")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subject_makes_a_file_name_windows_takes() {
        assert_eq!(
            file_stem("Planung: Q1/Q2?").as_deref(),
            Some("Planung Q1Q2")
        );
        assert_eq!(file_stem("  Review.  ").as_deref(), Some("Review"));
        assert_eq!(file_stem("<>:*?"), None);
        // A device name is no file name (review round 1, finding 11).
        for device in [
            "Con",
            "aux",
            "NUL.",
            "com1",
            "LPT9",
            "Com\u{00B9}",
            "conout$",
            "prn.txt",
        ] {
            assert_eq!(file_stem(device), None, "{device}");
        }
        assert_eq!(file_stem("Console").as_deref(), Some("Console"));
        assert_eq!(file_stem("COM10").as_deref(), Some("COM10"));
        assert_eq!(file_stem(&"x".repeat(200)).map(|s| s.len()), Some(80));
    }

    #[test]
    fn the_answer_says_what_became_of_it() {
        let saved = serde_json::to_value(InvitationSent::Saved {
            path: "C:/Users/x/Downloads/Planung.ics".into(),
        })
        .unwrap();
        assert_eq!(saved["kind"], "saved");
        assert_eq!(saved["path"], "C:/Users/x/Downloads/Planung.ics");
        assert_eq!(
            serde_json::to_value(InvitationSent::Handed).unwrap()["kind"],
            "handed"
        );
    }

    #[test]
    fn a_file_the_builder_refuses_says_why() {
        assert_eq!(
            invitation_error(InvitationError::NoUid).code,
            "invitation_no_uid"
        );
        assert_eq!(
            invitation_error(InvitationError::NoOrganizer).code,
            "invitation_no_reply_address"
        );
    }
}
