//! Invitations sent as a file, and the answers that come back as one
//! (DESIGN-invitation-file.md). Handing the mail over is the frontend's.

use std::path::Path;

use cal_core::outcome::{Outcome, Stands};
use cal_core::question::{Halt, Said, Step};
use cal_core::{Event, InvitationReply};
use chrono::{DateTime, Utc};
use host_core::invitation_reply::{
    apply_invitation_replies, guest_answers_from, GuestAnswer, PrefAnswerStore, ReplyOutcome,
};
use host_core::invitation_send::{
    asked_for, mails_handed, write_files, InvitationFiles, InvitationOffered, InvitationToSend,
    MailHanded,
};

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { InvitationCalls, host;
    /// The mail to send about an event, or about the series of an occurrence, because you
    /// ask for it.
    Read invitation_of(id: String, calendar_id: String) -> Step<InvitationOffered> =
        Ok::<_, HostError>(asked_for(&host.reads(), &id, &calendar_id).into());
    /// Write the file of every mail, each into a new folder below `dir`, with the answers to
    /// go to `reply_to`.
    Lookup invitation_files(
        mail: InvitationToSend,
        reply_to: String,
        dir: String,
        said: Said,
    ) -> Step<InvitationFiles> =
        Ok::<_, HostError>(host.invitation_files(&mail, &reply_to, &dir, &said).await.into());
    /// What to say of the mails once they were handed over. The address the answers go to is
    /// offered first the next time.
    Short invitation_handed(mails: Vec<MailHanded>, reply_to: String) -> Outcome =
        Ok::<_, HostError>(host.invitation_handed(&mails, &reply_to));
    /// How the guests of a meeting answered that was sent out as a file; nothing
    /// for any other. `occurrence` is the slot of an occurrence of its series.
    Short invitation_guest_answers(
        event: Event,
        occurrence: Option<DateTime<Utc>>,
    ) -> Vec<GuestAnswer> =
        host.guest_answers(&event, occurrence);
}

impl Host {
    /// The call `invitation_files`, for a frontend that hands the files over in Rust.
    pub async fn invitation_files(
        &self,
        mail: &InvitationToSend,
        reply_to: &str,
        dir: &str,
        said: &Said,
    ) -> Result<InvitationFiles, Halt> {
        write_files(&self.reads(), mail, reply_to, Path::new(dir), said).await
    }

    /// The call `invitation_handed`, for the same.
    pub fn invitation_handed(&self, mails: &[MailHanded], reply_to: &str) -> Outcome {
        let handed = mails_handed(mails);
        if handed.stands == Stands::Nothing {
            return handed;
        }
        if let Err(err) = self.used_reply_address(reply_to) {
            tracing::warn!(%err, "the address for answers is not offered first the next time");
        }
        handed
    }

    /// Enter the answers a file brought, each at its meeting; what became of each, in order.
    pub(super) async fn apply_replies(&self, replies: Vec<InvitationReply>) -> Vec<ReplyOutcome> {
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
