//! Invitations sent as a file, and the answers that come back as one
//! (DESIGN-invitation-file.md). Handing the mail over is the frontend's.

use std::path::Path;

use cal_core::{Event, InvitationReply};
use chrono::{DateTime, Utc};
use host_core::invitation_mail::{
    invitation_folder, invitation_mails, invitation_plan, rows_for_invitation,
    series_for_invitation, MailOccurrence, MailPlan, MailRecipient, MailSend,
};
use host_core::invitation_reply::{
    apply_invitation_replies, guest_answers_from, GuestAnswer, PrefAnswerStore, ReplyOutcome,
};
use serde::{Deserialize, Serialize};

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { InvitationCalls, host;
    /// Who each mail of a send goes to, before anything is written: a guest of
    /// single occurrences gets a mail of their own.
    Slow invitation_mail_plan(mail: InvitationToSend) -> Vec<MailPlan> =
        host.invitation_plan(mail).await;
    /// The changed occurrences of a series as a send reads them. A delete or a
    /// cut reads them before it, for `gone`.
    Slow invitation_series_rows(event: Event) -> Vec<Event> =
        series_for_invitation(&host.registry, &host.cache, event).await.map(|(_, rows)| rows);
    /// Write the file of every mail, each into a new folder below `dir`, with
    /// the answers to go to `reply_to`. The series' guests come first, then one
    /// mail per changed occurrence to those who are guests of it alone.
    Slow write_invitation_files(
        mail: InvitationToSend,
        reply_to: String,
        dir: String,
    ) -> Vec<InvitationFile> =
        host.write_invitations(mail, &reply_to, &dir).await;
    /// Enter the answers a file brought, each at its meeting, and say what
    /// became of each, in order.
    Slow apply_invitation_replies(replies: Vec<InvitationReply>) -> Vec<ReplyOutcome> =
        Ok::<_, HostError>(host.apply_replies(replies).await);
    /// How the guests of a meeting answered that was sent out as a file; nothing
    /// for any other. `occurrence` is the slot of an occurrence of its series.
    Short invitation_guest_answers(
        event: Event,
        occurrence: Option<DateTime<Utc>>,
    ) -> Vec<GuestAnswer> =
        host.guest_answers(&event, occurrence);
}

/// An invitation or a cancellation to send as a file.
#[derive(Deserialize)]
#[cfg_attr(
    feature = "ts-export",
    derive(ts_rs::TS),
    ts(export, optional_fields = nullable)
)]
pub struct InvitationToSend {
    pub event: Event,
    /// Who it goes to; the event's guests where it is left out.
    pub to: Option<Vec<String>>,
    pub cancel: Option<bool>,
    /// The one occurrence a cancellation is for, where it is one.
    pub occurrence: Option<OccurrenceCancel>,
    /// The changed occurrences a delete or a cut took, read before it: their
    /// own guests get their cancellation in the same send.
    pub gone: Option<Vec<Event>>,
}

/// One occurrence a cancellation is for: its slot, and the occurrence as it
/// stood, whose guests it goes to.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OccurrenceCancel {
    pub slot: DateTime<Utc>,
    pub row: Event,
}

/// The file written for a mail and who it goes to.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct InvitationFile {
    pub path: String,
    pub file_name: String,
    pub mime_type: String,
    pub recipients: Vec<MailRecipient>,
    /// The occurrences it is limited to; empty for the whole appointment.
    pub occurrences: Vec<MailOccurrence>,
    /// Whether it is a cancellation: an update also cancels what it cut off to
    /// its own guests.
    pub cancel: bool,
    /// The changed occurrences its series leaves out: its guests were taken off
    /// them.
    pub left_out: Vec<MailOccurrence>,
}

/// An [`InvitationToSend`] with the series as it stands now.
struct Prepared {
    event: Event,
    changed: Vec<Event>,
    to: Vec<String>,
    cancel: bool,
    occurrence: Option<OccurrenceCancel>,
    gone: Vec<Event>,
}

impl Prepared {
    fn send(&self) -> MailSend<'_> {
        let gone = &self.gone;
        match (self.cancel, &self.occurrence) {
            (true, Some(one)) => MailSend::CancelOccurrence {
                slot: one.slot,
                row: &one.row,
            },
            (true, None) => MailSend::Cancel { gone },
            (false, _) => MailSend::Invite { gone },
        }
    }
}

impl Host {
    async fn prepared(&self, mail: InvitationToSend) -> HostResult<Prepared> {
        let to = mail.to.unwrap_or_else(|| mail.event.attendees.clone());
        let cancel = mail.cancel.unwrap_or(false);
        // From the provider where the cache may miss an occurrence. A
        // cancellation is the event it was offered with: the meeting may be
        // deleted by then.
        let (event, changed) =
            rows_for_invitation(&self.registry, &self.cache, mail.event, cancel).await?;
        Ok(Prepared {
            event,
            changed,
            to,
            cancel,
            occurrence: mail.occurrence,
            gone: mail.gone.unwrap_or_default(),
        })
    }

    async fn invitation_plan(&self, mail: InvitationToSend) -> HostResult<Vec<MailPlan>> {
        let mail = self.prepared(mail).await?;
        Ok(invitation_plan(
            &mail.event,
            &mail.to,
            &mail.changed,
            mail.send(),
        ))
    }

    /// The call `write_invitation_files`, for a frontend that hands the files
    /// over in Rust.
    pub async fn write_invitations(
        &self,
        mail: InvitationToSend,
        reply_to: &str,
        dir: &str,
    ) -> HostResult<Vec<InvitationFile>> {
        let mail = self.prepared(mail).await?;
        let mails = invitation_mails(
            &mail.event,
            reply_to,
            &mail.to,
            &mail.changed,
            mail.send(),
            Utc::now(),
        )?;
        let root = Path::new(dir).join("invitations");
        let write = |mail: host_core::invitation_mail::InvitationMail| {
            let folder = invitation_folder(&root).map_err(|err| {
                HostError::internal(format!("no folder under {}: {err}", root.display()))
            })?;
            let path = folder.join(&mail.file_name);
            std::fs::write(&path, &mail.content).map_err(|err| {
                HostError::internal(format!("could not write {}: {err}", path.display()))
            })?;
            Ok(InvitationFile {
                path: path.to_string_lossy().into_owned(),
                file_name: mail.file_name,
                mime_type: mail.mime_type,
                recipients: mail.recipients,
                occurrences: mail.occurrences,
                cancel: mail.cancel,
                left_out: mail.left_out,
            })
        };
        mails.into_iter().map(write).collect()
    }

    async fn apply_replies(&self, replies: Vec<InvitationReply>) -> Vec<ReplyOutcome> {
        let shared = self.db.shared();
        let store = PrefAnswerStore {
            db: &shared,
            event_log: &self.writer,
        };
        let applied =
            apply_invitation_replies(&self.registry, &self.cache, &self.adapter, &store, replies)
                .await;
        // A calendar an answer was written to is asked again at the next read.
        for calendar in &applied.written_calendars {
            self.notice.external_calendar_written(calendar);
        }
        if !applied.written_calendars.is_empty() {
            self.notice.changed();
        }
        applied.outcomes
    }

    fn guest_answers(
        &self,
        event: &Event,
        occurrence: Option<DateTime<Utc>>,
    ) -> HostResult<Vec<GuestAnswer>> {
        let shared = self.db.shared();
        let store = PrefAnswerStore {
            db: &shared,
            event_log: &self.writer,
        };
        guest_answers_from(event, occurrence, &store).map_err(HostError::internal)
    }
}
