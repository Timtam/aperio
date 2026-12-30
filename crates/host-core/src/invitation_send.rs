//! Sending an invitation as a file (DESIGN-invitation-file.md): what the guests of an event
//! are offered to be sent, the question before it, the files of the mails, and what is said
//! once they were handed over. Handing them over is each surface's own.

use std::path::Path;

use cal_core::attendee::is_mail_address;
use cal_core::message::{key, Message};
use cal_core::question::{Halt, Said};
use cal_core::{series_master_id, Error, Event};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::invitation_mail::{
    addressed, invitation_folder, invitation_mails, invitation_plan, rows_for_invitation, MailPlan,
    MailSend,
};
use crate::reads::ReadHost;

mod offers;
mod words;

#[cfg(test)]
#[path = "invitation_send_tests.rs"]
mod tests;

pub(crate) use offers::{after_save, tells_by_file};
pub use words::mails_handed;

/// What the guests of an event are to be told by mail.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct InvitationToSend {
    /// The event; a series as a whole, or by one of its occurrences.
    pub event: Box<Event>,
    pub offer: OfferedMail,
    /// Those a save took off it; empty for all its guests.
    #[serde(default)]
    pub to: Vec<String>,
    /// Only this occurrence of the series is called off.
    #[serde(default)]
    pub occurrence: Option<OccurrenceCalledOff>,
    /// The changed occurrences that went along: their own guests never had the file of
    /// the series, and get the cancellation in the same send.
    #[serde(default)]
    pub gone: Vec<Event>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum OfferedMail {
    /// They have none yet.
    Invite,
    /// Something they see has changed.
    Update,
    Cancel,
    /// You asked for it yourself.
    Menu,
}

/// One occurrence the guests are told is off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OccurrenceCalledOff {
    /// Its place in the series.
    pub slot: DateTime<Utc>,
    /// As it stood, with the guests it is off for.
    pub row: Box<Event>,
}

impl InvitationToSend {
    pub(crate) fn new(event: &Event, offer: OfferedMail) -> Self {
        Self {
            event: Box::new(event.clone()),
            offer,
            to: Vec::new(),
            occurrence: None,
            gone: Vec::new(),
        }
    }

    fn is_cancellation(&self) -> bool {
        self.offer == OfferedMail::Cancel
    }

    fn send(&self) -> MailSend<'_> {
        let gone = &self.gone;
        match (self.is_cancellation(), &self.occurrence) {
            (true, Some(off)) => MailSend::CancelOccurrence {
                slot: off.slot,
                row: &off.row,
            },
            (true, None) => MailSend::Cancel { gone },
            (false, _) => MailSend::Invite { gone },
        }
    }
}

/// A mail that is offered, and the question about it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct InvitationOffered {
    pub mail: InvitationToSend,
    pub title: Message,
    /// Whether to send it now.
    pub question: Message,
    /// How it goes out, and who writes its text.
    pub how: Message,
    /// The button that sends it.
    pub send: Message,
    /// The button that does not.
    pub leave: Message,
}

/// The files of the mails that were agreed to.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct InvitationFiles {
    pub subject: String,
    pub files: Vec<InvitationFile>,
}

/// One mail, with the file it carries.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct InvitationFile {
    pub path: String,
    pub file_name: String,
    pub mime_type: String,
    pub mail: MailPlan,
    /// What it is, and which of them it is and to whom: said before it is opened, where
    /// there are several.
    pub next: Option<NextMail>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct NextMail {
    pub title: Message,
    pub text: Message,
}

/// A mail, and how far it got.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MailHanded {
    pub mail: MailPlan,
    pub handed: Handed,
}

/// How far a mail got from here.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Handed {
    Sent,
    /// The mail program keeps it as a draft.
    Draft,
    /// It was closed without being sent, or left out.
    Abandoned,
    /// A mail program has it, and says no more.
    Taken,
    /// Without a mail program: another app has the file.
    Shared,
    /// The same, and nobody says whether one took it.
    Offered,
    /// No mail program took it: the file is kept there.
    Saved {
        path: String,
    },
    /// Nothing on this device can take it.
    Unsupported,
    Failed {
        message: String,
    },
}

impl Handed {
    fn is_failure(&self) -> bool {
        matches!(self, Self::Unsupported | Self::Failed { .. })
    }

    fn got_out(&self) -> bool {
        !self.is_failure() && *self != Self::Abandoned
    }
}

/// `mails` with the question about each: one after the other, each once the one before it
/// was sent or left.
pub(crate) fn offered(
    reads: &ReadHost<'_>,
    mails: Vec<InvitationToSend>,
) -> Vec<InvitationOffered> {
    let question = |mail: InvitationToSend| {
        let guests = match whole(reads, &mail) {
            Ok(event) => addressed(&event.attendees).len(),
            Err(err) => {
                tracing::warn!(%err, "nobody knows how many guests a mail is offered to");
                0
            }
        };
        words::offered(mail, guests)
    };
    mails.into_iter().map(question).collect()
}

impl InvitationOffered {
    /// The changed occurrences that went along could not be read.
    pub(crate) fn with_some_unread(self) -> Self {
        words::some_unread(self)
    }
}

/// The mail you ask for about the event `id`, or one of its occurrences.
pub fn asked_for(
    reads: &ReadHost<'_>,
    id: &str,
    calendar_id: &str,
) -> Result<InvitationOffered, Halt> {
    let event = reads.event(series_master_id(id), Some(calendar_id));
    let event = event.map_err(|err| Halt::Refused(words::failed(false, &err)))?;
    let Some(event) = event else {
        return Err(Halt::Refused(key("dialogs.event.gone").into()));
    };
    let mail = InvitationToSend::new(&event, OfferedMail::Menu);
    Ok(words::offered(mail, addressed(&event.attendees).len()))
}

/// The event whose file goes out. An occurrence is read as its series: alone it would become
/// the whole of it in the guests' calendars. What a save answered goes as it is, as Aperio
/// may not have it stored yet; so does what was deleted, which nobody can read any more.
fn whole(reads: &ReadHost<'_>, mail: &InvitationToSend) -> cal_core::Result<Event> {
    let event = &*mail.event;
    let series = series_master_id(&event.id);
    let is_gone = mail.is_cancellation() && mail.occurrence.is_none();
    if is_gone || series == event.id {
        return Ok(event.clone());
    }
    let read = reads.event(series, Some(&event.calendar_id))?;
    read.ok_or_else(|| Error::NotFound(format!("series {series}")))
}

/// Write the file of every mail, each into a new folder below `dir`, with the answers to go
/// to `reply_to`. The guests of the series come first, then one mail per changed occurrence
/// to those who are guests of it alone; that somebody gets one of their own is asked first.
pub async fn write_files(
    reads: &ReadHost<'_>,
    mail: &InvitationToSend,
    reply_to: &str,
    dir: &Path,
    said: &Said,
) -> Result<InvitationFiles, Halt> {
    let is_cancel = mail.is_cancellation();
    let failed = |err: Error| Halt::Refused(words::failed(is_cancel, &err));
    let reply_to = reply_to.trim();
    if !is_mail_address(reply_to) {
        return Err(Halt::Refused(words::said("replyToInvalid").into()));
    }
    let event = whole(reads, mail).map_err(|err| {
        tracing::warn!(%err, "a series that is to go out as a file was not read");
        let title = mail.event.title.as_str();
        Halt::Refused(words::said("seriesUnreadable").with("title", title).into())
    })?;
    // From the provider, where Aperio may lack an occurrence.
    let rows = rows_for_invitation(reads.registry, reads.cache, event, is_cancel);
    let (event, changed) = rows.await.map_err(failed)?;
    let to = match mail.to.is_empty() {
        true => &event.attendees,
        false => &mail.to,
    };
    let plan = invitation_plan(&event, to, &changed, mail.send());
    words::ask_own_mails(mail, &plan, &said.answers)?;
    said.goes()?;
    let mails = invitation_mails(&event, reply_to, to, &changed, mail.send(), Utc::now());
    let mails = mails.map_err(|why| Halt::Refused(words::no_file(is_cancel, &why)))?;
    let root = dir.join("invitations");
    let total = mails.len();
    let mut files = Vec::with_capacity(total);
    for (at, made) in mails.into_iter().enumerate() {
        let not_written =
            |err: std::io::Error| failed(Error::Internal(format!("{}: {err}", root.display())));
        let path = invitation_folder(&root)
            .map_err(not_written)?
            .join(&made.file_name);
        std::fs::write(&path, &made.content).map_err(not_written)?;
        let one = MailPlan {
            recipients: made.recipients,
            occurrences: made.occurrences,
            cancel: made.cancel,
            left_out: made.left_out,
        };
        files.push(InvitationFile {
            path: path.to_string_lossy().into_owned(),
            file_name: made.file_name,
            mime_type: made.mime_type,
            next: (total > 1).then(|| words::next_mail(mail, &one, at + 1, total)),
            mail: one,
        });
    }
    Ok(InvitationFiles {
        subject: event.title,
        files,
    })
}
