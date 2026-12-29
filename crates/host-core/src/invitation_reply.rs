//! A guest's answer from a reply file, entered at the meeting it answers
//! (DESIGN-invitation-file.md, stage 6).
//!
//! A guest answers an invitation sent as a file with a reply file
//! (`METHOD:REPLY`) to the organizer's reply address. The user opens it in
//! Aperio like any calendar file; the adapter reads each answer in it
//! ([`InvitationReply`]) and this module enters it at the meeting with the
//! reply's UID — where the provider keeps it (Toni, 2026-11-29):
//!
//! - iCloud and the other CalDAV servers keep the guest's `PARTSTAT` and send
//!   nothing ([`CalendarFeature::record_guest_answer`]; measured, rounds 6
//!   and 7);
//! - everywhere else Aperio keeps the answer itself, in synced preferences:
//!   Exchange drops an answer the organizer sets, Google is not measured yet,
//!   and a local calendar has no provider.
//!
//! Each kept answer is a preference of its own, one per meeting, guest and
//! occurrence (`invitations.replies.<uid>.<address>.<slot>`, each part hex
//! encoded so no UID or address can run into another's keys). A synced
//! preference travels whole and the last write wins: one list per meeting
//! would let two devices that each enter a different guest's answer before
//! they sync keep only one of them (review round 6).
//!
//! What a meeting shows as its guests' answers merges both
//! ([`guest_answers`]).
//!
//! Answers count in the order the guest gave them, not the order the files
//! are opened (RFC 5546 §2.1.5): an answer to a newer version of the
//! invitation (`SEQUENCE`) counts over one to an older, and of two to the
//! same version the later (`DTSTAMP`). So each guest and occurrence keeps
//! the version and stamp of the answer entered last — beside the answer
//! itself, or alone where the provider keeps the answer — and an older one
//! is said and not entered (review round 6 of stage 6).
//!
//! An answer for the whole meeting covers its occurrences too. An answer for
//! one occurrence older than the guest's answer for the whole meeting is
//! older; an answer for one occurrence given after the one for the whole
//! meeting stands beside it, also at a provider that writes the whole
//! meeting's answer into every occurrence (iCloud, CalDAV), where it is
//! entered again; one given before is replaced (review round 1 of the
//! order).
//!
//! [`CalendarFeature::record_guest_answer`]: cal_core::CalendarFeature::record_guest_answer

use adapter_local::LocalAdapter;
use cal_core::attendee::{normalize_address, parse, same_address};
use cal_core::failure_words::{or_later, write_failure_reason, Failure};
use cal_core::message::{key, words, Message, Sentence};
use cal_core::{AttendeeStatus, Event, InvitationReply};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sync_core::{SettingsPayload, SyncEvent};
use sync_engine::{whitelist::is_synced_key, EventLogWriter};

use crate::cache::{CacheStore, SyncScope};
use crate::db::SharedConn;
use crate::registry::AdapterRegistry;
use crate::user_prefs::UserPrefsRepo;

/// The preferences that hold the answers Aperio keeps. On the sync
/// whitelist, so every device shows them.
pub const REPLIES_PREF_PREFIX: &str = "invitations.replies.";

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

/// The prefix every kept answer of the meeting `uid` starts with.
pub fn meeting_prefix(uid: &str) -> String {
    format!("{REPLIES_PREF_PREFIX}{}.", hex(uid.trim()))
}

/// The preference key for one guest's answer to the meeting `uid`: to the
/// whole meeting, or to the occurrence whose slot `occurrence` names.
pub fn answer_key(uid: &str, address: &str, occurrence: Option<DateTime<Utc>>) -> String {
    let slot = occurrence.map_or_else(|| "all".to_string(), |slot| hex(&slot.to_rfc3339()));
    format!(
        "{}{}.{slot}",
        meeting_prefix(uid),
        hex(&normalize_address(address))
    )
}

/// What Aperio keeps for one meeting: the answers no provider keeps, and the
/// record of each answer a provider keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeldAnswers {
    /// The answers Aperio keeps itself.
    pub answers: Vec<HeldAnswer>,
    /// The answers a provider keeps, by their version and stamp only: what a
    /// later file is measured against. Not shown; the provider shows them.
    pub at_provider: Vec<HeldAnswer>,
}

/// One guest's answer Aperio keeps, or the record of one a provider keeps:
/// the value of its own preference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldAnswer {
    pub address: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub status: AttendeeStatus,
    /// The occurrence it is for, by its slot; absent for the whole meeting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<DateTime<Utc>>,
    /// The version of the invitation it answered (`SEQUENCE`).
    #[serde(default)]
    pub sequence: u32,
    /// When the guest's calendar wrote it (`DTSTAMP`); absent where the file
    /// gave none, and for an answer kept before stamps were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<DateTime<Utc>>,
    /// The provider keeps the answer: this is only its record.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub at_provider: bool,
}

impl HeldAnswers {
    /// The answers in `values`, the stored values of one meeting's keys. One
    /// that cannot be read is left out and logged: it is one guest's answer,
    /// and the others stand.
    pub fn from_values(values: impl IntoIterator<Item = String>) -> Self {
        let (at_provider, answers) = values
            .into_iter()
            .filter_map(|value| match serde_json::from_str::<HeldAnswer>(&value) {
                Ok(answer) => Some(answer),
                Err(err) => {
                    tracing::warn!(%err, "invitation reply: a kept answer cannot be read");
                    None
                }
            })
            .partition(|answer| answer.at_provider);
        Self {
            answers,
            at_provider,
        }
    }

    /// The answer the guest `address` gave for `occurrence`, if Aperio keeps
    /// it.
    pub fn find(&self, address: &str, occurrence: Option<DateTime<Utc>>) -> Option<&HeldAnswer> {
        self.answers
            .iter()
            .find(|a| a.occurrence == occurrence && same_address(&a.address, address))
    }

    /// The answer entered last for the guest `address` and `occurrence`,
    /// kept here or at the provider: what a later file has to be newer than.
    pub fn last_entered(
        &self,
        address: &str,
        occurrence: Option<DateTime<Utc>>,
    ) -> Option<&HeldAnswer> {
        self.answers
            .iter()
            .chain(&self.at_provider)
            .find(|a| a.occurrence == occurrence && same_address(&a.address, address))
    }
}

/// An answer's place in the order a guest gave them: the version of the
/// invitation it answers (`SEQUENCE`) and when it was written (`DTSTAMP`).
type Revision = (u32, Option<DateTime<Utc>>);

impl HeldAnswer {
    fn revision(&self) -> Revision {
        (self.sequence, self.stamp)
    }
}

/// Whether the answer at `earlier` was given before the one at `later` (RFC
/// 5546 §2.1.5): it answers an older version of the invitation, or the same
/// one and was written earlier. Without both stamps nothing tells two answers
/// to one version apart, and the answer opened last counts, as it always
/// did.
fn given_before(earlier: Revision, later: Revision) -> bool {
    if earlier.0 != later.0 {
        return earlier.0 < later.0;
    }
    matches!((earlier.1, later.1), (Some(a), Some(b)) if a < b)
}

/// Where Aperio keeps the answers no provider keeps. The hosts use
/// [`PrefAnswerStore`]; tests use a map.
pub trait AnswerStore: Send + Sync {
    /// The values of every key that starts with `prefix`.
    fn read_prefix(&self, prefix: &str) -> Result<Vec<String>, String>;
    fn write(&self, key: &str, value: &str) -> Result<(), String>;
    /// Remove `key`, everywhere: a synced key's removal travels too.
    fn remove(&self, key: &str) -> Result<(), String>;
}

/// [`AnswerStore`] over the user preferences, as `set_user_pref` writes
/// them: a key on the sync whitelist also goes into
/// the event log (a removal as `null`), so the change reaches the user's
/// other devices.
pub struct PrefAnswerStore<'a> {
    pub db: &'a SharedConn,
    pub event_log: &'a EventLogWriter,
}

impl AnswerStore for PrefAnswerStore<'_> {
    fn read_prefix(&self, prefix: &str) -> Result<Vec<String>, String> {
        UserPrefsRepo::new(self.db)
            .values_with_prefix(prefix)
            .map_err(|err| err.to_string())
    }

    fn write(&self, key: &str, value: &str) -> Result<(), String> {
        UserPrefsRepo::new(self.db)
            .set(key, value)
            .map_err(|err| err.to_string())?;
        if is_synced_key(key) {
            let value = serde_json::from_str(value)
                .unwrap_or_else(|_| serde_json::Value::String(value.to_string()));
            self.event_log
                .append(SyncEvent::SettingsUpdated(SettingsPayload {
                    key: key.to_string(),
                    value,
                }));
        }
        Ok(())
    }

    fn remove(&self, key: &str) -> Result<(), String> {
        UserPrefsRepo::new(self.db)
            .delete(key)
            .map_err(|err| err.to_string())?;
        if is_synced_key(key) {
            self.event_log
                .append(SyncEvent::SettingsUpdated(SettingsPayload {
                    key: key.to_string(),
                    value: serde_json::Value::Null,
                }));
        }
        Ok(())
    }
}

/// The answers Aperio keeps for the meeting `uid`.
pub fn held_answers(store: &dyn AnswerStore, uid: &str) -> Result<HeldAnswers, String> {
    Ok(HeldAnswers::from_values(
        store.read_prefix(&meeting_prefix(uid))?,
    ))
}

/// What became of one guest's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyOutcome {
    /// The guest as the reply names them: their name, else their address.
    pub guest: String,
    /// The address that answered, as the reply gives it: said where the
    /// meeting does not invite it (an alias).
    pub address: String,
    pub status: AttendeeStatus,
    /// The occurrence answered, by its slot; absent for the whole meeting.
    pub occurrence: Option<DateTime<Utc>>,
    /// The meeting's title: the calendar's when the meeting was found, else
    /// the one the reply repeats.
    pub title: Option<String>,
    pub result: ReplyResult,
}

impl ReplyOutcome {
    /// It in one sentence.
    pub fn said(&self) -> Message {
        let of = |word: &str| key(format!("fileImport.replies.{word}"));
        let title = self.title.as_deref().map(str::trim);
        let title = title.filter(|title| !title.is_empty());
        let named = |word: &str| {
            let said = of(word).with("guest", self.guest.as_str());
            match title {
                Some(title) => said.with("title", title),
                None => said.with("title", of("untitled")),
            }
        };
        let at = |said: Sentence| match self.occurrence {
            Some(slot) => said.with("when", slot),
            None => said,
        };
        let failed = |reason: Message| Message::from(named("failed").with("message", reason));
        match &self.result {
            ReplyResult::AtProvider | ReplyResult::InAperio => {
                let part = match self.occurrence {
                    Some(_) => "recordedOccurrence",
                    None => "recorded",
                };
                let status = match self.status {
                    AttendeeStatus::Accepted => "accepted",
                    AttendeeStatus::Declined => "declined",
                    // A reply never says that there is no answer yet.
                    _ => "tentative",
                };
                at(named(&format!("{part}.{status}"))).into()
            }
            ReplyResult::NoMeeting if title.is_none() => {
                of("noMeeting").with("guest", self.guest.as_str()).into()
            }
            ReplyResult::NoMeeting => named("noMeetingTitled").into(),
            // One who is invited may have answered from another address.
            ReplyResult::NotInvited
                if normalize_address(&self.guest) == normalize_address(&self.address) =>
            {
                named("notInvited").into()
            }
            ReplyResult::NotInvited => named("notInvitedFrom")
                .with("address", self.address.as_str())
                .into(),
            ReplyResult::ProviderInvites => named("providerInvites").into(),
            ReplyResult::Older => at(named(match self.occurrence {
                Some(_) => "olderOccurrence",
                None => "older",
            }))
            .into(),
            ReplyResult::Failed { message } => failed(words(message.as_str()).into()),
            ReplyResult::ProviderFailed { error } => {
                let failure = Failure::from(error);
                or_later(failed(write_failure_reason(&failure)), &failure)
            }
        }
    }
}

/// Where an answer went, or why nowhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyResult {
    /// Entered at the provider, which keeps it.
    AtProvider,
    /// Kept by Aperio: the provider keeps no answer the organizer enters, or
    /// holds no row for this one.
    InAperio,
    /// No calendar Aperio has loaded holds a meeting with the reply's UID.
    NoMeeting,
    /// The meeting does not invite this guest (by address).
    NotInvited,
    /// The meeting's invitations go out through its provider, which takes
    /// the answers in itself.
    ProviderInvites,
    /// The guest's answer entered last is newer: this one answers an older
    /// version of the invitation, or the same one earlier. Not entered.
    Older,
    /// Entering it failed in Aperio; `message` says why, in English: the
    /// store's error, or that the reply gives no answer (which the file
    /// reader never yields).
    Failed { message: String },
    /// The provider did not take it: it turned the answer away, or its
    /// answer was lost. `error` says why, as the core reads it, for the
    /// surfaces to say in words (stage 2-3e of the pending-changes arc).
    ProviderFailed { error: cal_core::WriteError },
}

/// What [`apply_invitation_replies`] did: an outcome per answer, and the
/// calendars a provider was written to (or may have been: a write that
/// failed may have landed), for the host to refresh.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppliedReplies {
    pub outcomes: Vec<ReplyOutcome>,
    pub written_calendars: Vec<String>,
}

/// Enter each answer of a reply file at its meeting, in the order read.
///
/// The meeting is found by the reply's UID among the cached events of every
/// account and the local calendars' events. Of several rows under the UID,
/// the series head (or single meeting) counts, and one invited by file before
/// one that is not. A guest counts as invited when the head names them or,
/// for an answer to one occurrence, that occurrence's own row does; for an
/// answer to the whole meeting, any of its rows. A meeting whose invitations
/// its provider sends is left alone: its provider takes the answers itself.
///
/// Where a provider was written to, its calendar's cache is invalidated here,
/// so the next read shows the answer and the next save carries the new ETag;
/// the host also tells its refresh, with [`AppliedReplies::written_calendars`].
pub async fn apply_invitation_replies(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    local: &LocalAdapter,
    store: &dyn AnswerStore,
    replies: Vec<InvitationReply>,
) -> AppliedReplies {
    let mut applied = AppliedReplies::default();
    // A guest's answers for the whole meeting before those for single
    // occurrences: one file gives both at the same moment, and the
    // occurrence's is the more specific. Said in the file's order.
    let mut order: Vec<usize> = (0..replies.len()).collect();
    order.sort_by_key(|&i| replies[i].occurrence.is_some());
    // A file's answer for one occurrence and its answer for the whole
    // meeting, from one guest, are one moment: a client may stamp the
    // occurrence's block earlier than the series', which would make it older
    // than the answer just entered from the same file (review round 2). So
    // the occurrence's counts as at least as new as the whole meeting's.
    let mut replies = replies;
    let whole: Vec<(String, String, Revision)> = replies
        .iter()
        .filter(|reply| reply.occurrence.is_none())
        .map(|reply| {
            (
                reply.uid.trim().to_string(),
                normalize_address(&reply.address),
                (reply.sequence, reply.stamp),
            )
        })
        .collect();
    for reply in replies
        .iter_mut()
        .filter(|reply| reply.occurrence.is_some())
    {
        let uid = reply.uid.trim().to_string();
        let address = normalize_address(&reply.address);
        let newest = whole
            .iter()
            .filter(|(u, a, _)| *u == uid && *a == address)
            .map(|(_, _, revision)| *revision)
            .max();
        if let Some(newest) = newest.filter(|newest| *newest > (reply.sequence, reply.stamp)) {
            reply.sequence = newest.0;
            reply.stamp = newest.1;
        }
    }
    let mut pending: Vec<Option<InvitationReply>> = replies.into_iter().map(Some).collect();
    let mut outcomes: Vec<Option<ReplyOutcome>> = vec![None; pending.len()];
    for i in order {
        let Some(reply) = pending[i].take() else {
            continue;
        };
        let found = find_meeting(cache, local, &reply.uid);
        let (outcome, written) = apply_one(registry, store, reply, found).await;
        if let Some(calendar) = written {
            if let Some(account) = registry.account_for_calendar(&calendar) {
                let _ = cache.invalidate(&account, SyncScope::Events, &calendar);
            }
            if !applied.written_calendars.contains(&calendar) {
                applied.written_calendars.push(calendar);
            }
        }
        outcomes[i] = Some(outcome);
    }
    applied.outcomes = outcomes.into_iter().flatten().collect();
    applied
}

/// The rows a meeting with `uid` has in Aperio: the cache's, then the local
/// calendars'. A failed read counts as none found, and is logged.
fn find_meeting(cache: &CacheStore, local: &LocalAdapter, uid: &str) -> Vec<Event> {
    let mut rows = cache.read_events_by_uid(uid).unwrap_or_else(|err| {
        tracing::warn!(%err, "invitation reply: the cache could not be searched");
        Vec::new()
    });
    match local.events_by_ical_uid(uid) {
        Ok(found) => rows.extend(found),
        Err(err) => tracing::warn!(%err, "invitation reply: local calendars could not be searched"),
    }
    rows
}

/// The slot an override row stands in for, if it is one.
fn slot_of(row: &Event) -> Option<DateTime<Utc>> {
    cal_core::split_override_id(&row.id)
        .ok()
        .flatten()
        .map(|(_, slot)| slot)
}

/// The row of `rows` that stands for the meeting: a series head or single
/// meeting before a changed occurrence, a series before a single, one invited
/// by file before one that is not.
fn meeting_row(rows: &[Event]) -> Option<&Event> {
    rows.iter().max_by_key(|row| {
        (
            slot_of(row).is_none(),
            row.invites_by_file,
            row.recurrence.is_some(),
        )
    })
}

/// Whether `row` invites `address`: one of its guests, by address.
fn invites(row: &Event, address: &str) -> bool {
    row.attendees
        .iter()
        .any(|entry| same_address(&parse(entry).1, address))
}

/// Whether the meeting invites the guest the reply comes from: see
/// [`apply_invitation_replies`]. Only rows of the meeting's own calendar
/// count — another calendar's copy under the same UID is not this meeting.
fn invited(rows: &[Event], meeting: &Event, reply: &InvitationReply) -> bool {
    rows.iter()
        .filter(|row| row.calendar_id == meeting.calendar_id)
        .filter(|row| match (reply.occurrence, slot_of(row)) {
            (_, None) | (None, Some(_)) => true,
            (Some(asked), Some(slot)) => asked == slot,
        })
        .any(|row| invites(row, &reply.address))
}

async fn apply_one(
    registry: &AdapterRegistry,
    store: &dyn AnswerStore,
    reply: InvitationReply,
    rows: Vec<Event>,
) -> (ReplyOutcome, Option<String>) {
    let guest = reply
        .name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| reply.address.trim().to_string());
    let outcome = |title: Option<String>, result: ReplyResult| {
        match &result {
            ReplyResult::Failed { message } => {
                tracing::warn!(%message, "invitation reply: an answer could not be entered");
            }
            ReplyResult::ProviderFailed { error } => {
                let code = error.class.code();
                let error = error.text();
                tracing::warn!(%code, %error, "invitation reply: the provider did not take an answer");
            }
            _ => {}
        }
        ReplyOutcome {
            guest: guest.clone(),
            address: reply.address.trim().to_string(),
            status: reply.status,
            occurrence: reply.occurrence,
            title,
            result,
        }
    };
    let Some(meeting) = meeting_row(&rows) else {
        return (outcome(reply.title.clone(), ReplyResult::NoMeeting), None);
    };
    let title = Some(meeting.title.clone()).filter(|t| !t.trim().is_empty());
    // Not a guest first: a meeting whose last guest was removed reads as not
    // invited by file any more, and no provider takes an answer for it
    // (review round 6).
    if !invited(&rows, meeting, &reply) {
        return (outcome(title, ReplyResult::NotInvited), None);
    }
    if !meeting.invites_by_file {
        return (outcome(title, ReplyResult::ProviderInvites), None);
    }
    if reply.status == AttendeeStatus::NeedsAction {
        // The file reader never yields one (it leaves such rows out); a
        // caller that builds a reply could.
        return (
            outcome(
                title,
                ReplyResult::Failed {
                    message: "the reply gives no answer".into(),
                },
            ),
            None,
        );
    }

    // An older answer than the one entered last changes nothing, wherever
    // that one is kept. What cannot be read counts as nothing entered: the
    // answer opened now then counts, as it did before answers were ordered.
    let held = held_answers(store, reply.uid.trim()).unwrap_or_else(|message| {
        tracing::warn!(%message, "invitation reply: the answers entered before cannot be read");
        HeldAnswers::default()
    });
    // For one occurrence, the guest's answer for the whole meeting counts as
    // well: it covers this occurrence too.
    let revision: Revision = (reply.sequence, reply.stamp);
    let mut against = vec![held.last_entered(&reply.address, reply.occurrence)];
    if reply.occurrence.is_some() {
        against.push(held.last_entered(&reply.address, None));
    }
    if against
        .into_iter()
        .flatten()
        .any(|last| given_before(revision, last.revision()))
    {
        return (outcome(title, ReplyResult::Older), None);
    }

    let adapter = registry
        .account_for_calendar(&meeting.calendar_id)
        .and_then(|account| registry.calendar_adapter(&account));
    let mut written = None;
    let at_provider = match adapter.as_ref() {
        None => false,
        Some(adapter) => {
            let recorded = adapter
                .record_guest_answer(meeting, &reply.address, reply.status, reply.occurrence)
                .await;
            match recorded {
                Ok(kept) => {
                    if kept {
                        written = Some(meeting.calendar_id.clone());
                    }
                    kept
                }
                Err(cal_core::Error::Unsupported(_)) => false,
                Err(err) => {
                    // A write whose answer was lost may have landed: the
                    // calendar is read again either way.
                    return (
                        outcome(
                            title,
                            ReplyResult::ProviderFailed {
                                error: err.to_write_error(),
                            },
                        ),
                        Some(meeting.calendar_id.clone()),
                    );
                }
            }
        }
    };

    let key = answer_key(reply.uid.trim(), &reply.address, reply.occurrence);
    let answer = HeldAnswer {
        address: reply.address.trim().to_string(),
        name: reply.name.clone().filter(|n| !n.trim().is_empty()),
        status: reply.status,
        occurrence: reply.occurrence,
        sequence: reply.sequence,
        stamp: reply.stamp,
        at_provider,
    };
    let stored = serde_json::to_string(&answer)
        .map_err(|err| err.to_string())
        .and_then(|value| store.write(&key, &value));
    let kept_here = if at_provider {
        // Only its record: an answer Aperio kept for the same guest and
        // occurrence would hide the provider's (see `guest_answers`), and the
        // record replaces it. The answer stands at the provider whether or
        // not the record could be written.
        if let Err(message) = stored {
            tracing::warn!(%message, "invitation reply: the answer's record could not be written");
        }
        Ok(())
    } else {
        stored
    };
    // An answer for the whole meeting, entered: the guest's answers for
    // single occurrences given before it are replaced by it, and those given
    // after it stand — where the provider wrote it into every occurrence,
    // entered there again.
    if reply.occurrence.is_none() && kept_here.is_ok() {
        let for_occurrences = held
            .answers
            .iter()
            .chain(&held.at_provider)
            .filter(|entry| {
                entry.occurrence.is_some() && same_address(&entry.address, &reply.address)
            });
        for entry in for_occurrences {
            if given_before(revision, entry.revision()) {
                if let (true, true, Some(adapter)) =
                    (entry.at_provider, at_provider, adapter.as_ref())
                {
                    let again = adapter
                        .record_guest_answer(
                            meeting,
                            &entry.address,
                            entry.status,
                            entry.occurrence,
                        )
                        .await;
                    if !matches!(again, Ok(true)) {
                        // Not at the provider any more: Aperio keeps it, so
                        // the meeting still shows it (review round 2).
                        tracing::warn!(?again, "invitation reply: a newer answer for one occurrence could not be entered again; Aperio keeps it");
                        let kept = HeldAnswer {
                            at_provider: false,
                            ..entry.clone()
                        };
                        let key = answer_key(reply.uid.trim(), &entry.address, entry.occurrence);
                        if let Err(message) = serde_json::to_string(&kept)
                            .map_err(|err| err.to_string())
                            .and_then(|value| store.write(&key, &value))
                        {
                            tracing::warn!(%message, "invitation reply: a newer answer for one occurrence could not be kept");
                        }
                    }
                }
            } else if let Err(message) = store.remove(&answer_key(
                reply.uid.trim(),
                &entry.address,
                entry.occurrence,
            )) {
                tracing::warn!(%message, "invitation reply: an older answer for one occurrence could not be cleared");
            }
        }
    }
    let result = match kept_here {
        Err(message) => ReplyResult::Failed { message },
        Ok(()) if at_provider => ReplyResult::AtProvider,
        Ok(()) => ReplyResult::InAperio,
    };
    (outcome(title, result), written)
}

/// One guest of a meeting with the answer they gave, as a meeting invited by
/// file shows it ("Antworten der Gäste").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GuestAnswer {
    /// The guest entry as the meeting keeps it (`Name <address>` or an
    /// address).
    pub guest: String,
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub name: Option<String>,
    pub status: AttendeeStatus,
}

/// The answers of `meeting`'s guests, one per guest in the meeting's order.
///
/// `occurrence` is the occurrence the meeting is shown as, by its slot: an
/// occurrence the surface expanded from the series (its id names no slot),
/// or `None` for the series or a single meeting. A changed occurrence's own
/// row names its slot in its id, which counts where `occurrence` is `None`.
///
/// For each guest the first that says something counts: what Aperio keeps
/// for that occurrence, then what it keeps for the whole meeting, then the
/// provider's row, else no answer yet. What Aperio keeps comes first because
/// it is kept only where the provider could not keep it — Exchange, for one,
/// reports no answer for every guest of a meeting it does not send the
/// invitations of — and is replaced by a record that shows nothing when the
/// provider later keeps one. Aperio's answer for the whole meeting does not
/// count for an occurrence whose answer the provider keeps and that was not
/// given before it: entering the whole meeting's answer removed every older
/// one, so a record still there came after it (review rounds 2 and 3).
pub fn guest_answers(
    meeting: &Event,
    held: &HeldAnswers,
    occurrence: Option<DateTime<Utc>>,
) -> Vec<GuestAnswer> {
    let occurrence = occurrence.or_else(|| slot_of(meeting));
    meeting
        .attendees
        .iter()
        .map(|entry| {
            let (name, address) = parse(entry);
            // Aperio's answer for the whole meeting gives way to one for this
            // occurrence that the provider keeps and that was not given
            // before it (review rounds 2 and 3).
            let newer_at_provider = |whole: &HeldAnswer| {
                occurrence.is_some_and(|slot| {
                    held.at_provider.iter().any(|record| {
                        record.occurrence == Some(slot)
                            && same_address(&record.address, &address)
                            && !given_before(record.revision(), whole.revision())
                    })
                })
            };
            let kept = occurrence
                .and_then(|slot| held.find(&address, Some(slot)))
                .or_else(|| {
                    held.find(&address, None)
                        .filter(|whole| !newer_at_provider(whole))
                })
                .map(|a| a.status);
            let provider = meeting
                .attendee_responses
                .iter()
                .find(|row| normalize_address(&row.email) == normalize_address(&address))
                .map(|row| row.status)
                .filter(|status| *status != AttendeeStatus::NeedsAction);
            GuestAnswer {
                guest: entry.clone(),
                address,
                name,
                status: kept.or(provider).unwrap_or_default(),
            }
        })
        .collect()
}

/// [`guest_answers`] with what `store` keeps for the meeting. A meeting not
/// invited by file has no such list: its provider shows the answers.
pub fn guest_answers_from(
    meeting: &Event,
    occurrence: Option<DateTime<Utc>>,
    store: &dyn AnswerStore,
) -> Result<Vec<GuestAnswer>, String> {
    if !meeting.invites_by_file {
        return Ok(Vec::new());
    }
    let held = match meeting.ical_uid.as_deref().filter(|u| !u.trim().is_empty()) {
        Some(uid) => held_answers(store, uid)?,
        None => HeldAnswers::default(),
    };
    Ok(guest_answers(meeting, &held, occurrence))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use crate::db::DbHandle;

    #[derive(Default)]
    struct MapStore(Mutex<BTreeMap<String, String>>);

    impl AnswerStore for MapStore {
        fn read_prefix(&self, prefix: &str) -> Result<Vec<String>, String> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .iter()
                .filter(|(k, _)| k.starts_with(prefix))
                .map(|(_, v)| v.clone())
                .collect())
        }
        fn write(&self, key: &str, value: &str) -> Result<(), String> {
            self.0
                .lock()
                .unwrap()
                .insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn remove(&self, key: &str) -> Result<(), String> {
            self.0.lock().unwrap().remove(key);
            Ok(())
        }
    }

    impl MapStore {
        fn held(&self, uid: &str) -> HeldAnswers {
            held_answers(self, uid).unwrap()
        }
    }

    const ACC: &str = "acc-1";
    const CAL: &str = "cal-1";

    fn meeting(id: &str, by_file: bool) -> Event {
        let mut event: Event = serde_json::from_value(serde_json::json!({
            "id": id,
            "calendar_id": CAL,
            "title": "Jour fixe",
            "start": "2026-12-01T09:00:00Z",
            "end": "2026-12-01T10:00:00Z",
            "all_day": false,
            "reminders": [],
            "attendees": ["Lea Beispiel <lea@example.org>", "bo@example.org"],
            "created_at": "2026-11-01T00:00:00Z",
            "updated_at": "2026-11-01T00:00:00Z"
        }))
        .unwrap();
        event.ical_uid = Some("jf-1@aperio".into());
        event.invites_by_file = by_file;
        event
    }

    fn reply(address: &str, status: AttendeeStatus) -> InvitationReply {
        InvitationReply {
            uid: "jf-1@aperio".into(),
            occurrence: None,
            address: address.into(),
            name: None,
            status,
            title: Some("Angenommen: Jour fixe".into()),
            sequence: 0,
            stamp: None,
        }
    }

    fn at(text: &str) -> Option<DateTime<Utc>> {
        Some(text.parse().unwrap())
    }

    /// `reply`, answering version `sequence` of the invitation, written at
    /// `stamp`.
    fn stamped(
        address: &str,
        status: AttendeeStatus,
        sequence: u32,
        stamp: &str,
    ) -> InvitationReply {
        InvitationReply {
            sequence,
            stamp: at(stamp),
            ..reply(address, status)
        }
    }

    fn registry() -> AdapterRegistry {
        AdapterRegistry::new(
            Arc::new(plugin_core::PluginManager::new("0.1.0")),
            Arc::new(sync_engine::test_support::FakeSecrets::default()),
        )
    }

    fn cache_with(rows: &[Event]) -> CacheStore {
        let db = DbHandle::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES (?1, 'caldav', 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                rusqlite::params![ACC],
            )
        })
        .unwrap();
        let cache = CacheStore::new(db);
        cache
            .replace_calendar_events(
                ACC,
                CAL,
                cal_core::DateRange::new(
                    "2026-01-01T00:00:00Z".parse().unwrap(),
                    "2028-01-01T00:00:00Z".parse().unwrap(),
                ),
                rows,
            )
            .unwrap();
        cache
    }

    fn local() -> LocalAdapter {
        LocalAdapter::new(DbHandle::open_in_memory().unwrap().shared())
    }

    /// A provider that keeps an answer for Lea only, and counts its calls.
    struct Keeps(
        Mutex<Vec<(String, Option<DateTime<Utc>>)>>,
        cal_core::Result<bool>,
    );

    #[async_trait::async_trait]
    impl cal_core::CalendarFeature for Keeps {
        async fn list_calendars(&self) -> cal_core::Result<Vec<cal_core::Calendar>> {
            unreachable!()
        }
        async fn get_events(
            &self,
            _calendar: &str,
            _range: cal_core::DateRange,
        ) -> cal_core::Result<Vec<Event>> {
            unreachable!()
        }
        async fn create_event(
            &self,
            _calendar: &str,
            _event: cal_core::NewEvent,
        ) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _event: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(
            &self,
            _id: &cal_core::ItemRef,
            _notify: bool,
        ) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(
            &self,
            _emails: &[&str],
            _range: cal_core::DateRange,
        ) -> cal_core::Result<Vec<cal_core::FreeBusy>> {
            unreachable!()
        }
        async fn record_guest_answer(
            &self,
            meeting: &Event,
            address: &str,
            _status: AttendeeStatus,
            occurrence: Option<DateTime<Utc>>,
        ) -> cal_core::Result<bool> {
            assert_eq!(
                meeting.id, "series-1",
                "the head is written, not an occurrence"
            );
            self.0
                .lock()
                .unwrap()
                .push((address.to_string(), occurrence));
            match &self.1 {
                Ok(kept) => Ok(*kept && same_address(address, "lea@example.org")),
                Err(err) => Err(cal_core::Error::from(err.to_write_error())),
            }
        }
    }

    fn routed(adapter: Arc<Keeps>) -> AdapterRegistry {
        let reg = registry();
        reg.register_host_adapter(
            ACC,
            Some(adapter as Arc<dyn cal_core::CalendarFeature>),
            None,
        );
        reg.note_calendar_route(CAL, ACC);
        reg
    }

    fn series_rows() -> Vec<Event> {
        let mut head = meeting("series-1", true);
        head.recurrence = Some(
            serde_json::from_value(serde_json::json!({
                "rrule": "FREQ=WEEKLY;COUNT=4",
                "exceptions": []
            }))
            .unwrap(),
        );
        let mut occurrence = Event {
            title: "Jour fixe (später)".into(),
            ..meeting("series-1::rid::2026-12-08T09:00:00Z", true)
        };
        // Eve is a guest of this one occurrence only.
        occurrence.attendees.push("eve@example.org".into());
        vec![occurrence, head]
    }

    /// Where the provider keeps the answer it is entered there, at the series
    /// head even when the cache lists a changed occurrence first; Aperio
    /// keeps nothing, and the calendar is named for a refresh.
    #[tokio::test]
    async fn an_answer_goes_to_the_provider_that_keeps_it() {
        let cache = cache_with(&series_rows());
        let provider = Arc::new(Keeps(Mutex::default(), Ok(true)));
        let store = MapStore::default();
        let got = apply_invitation_replies(
            &routed(Arc::clone(&provider)),
            &cache,
            &local(),
            &store,
            vec![reply("Lea@Example.org", AttendeeStatus::Accepted)],
        )
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::AtProvider);
        assert_eq!(got.outcomes[0].title.as_deref(), Some("Jour fixe"));
        assert_eq!(got.outcomes[0].guest, "Lea@Example.org");
        assert_eq!(got.written_calendars, [CAL]);
        assert_eq!(provider.0.lock().unwrap().len(), 1);
        assert!(store.held("jf-1@aperio").answers.is_empty());
    }

    /// A provider without the write, or without a row to keep the answer at,
    /// leaves it to Aperio, one key per guest and occurrence; a later answer
    /// of the same guest replaces theirs, and one the provider keeps replaces
    /// it with a record that shows nothing — no `null` is left behind (review
    /// round 6).
    #[tokio::test]
    async fn aperio_keeps_what_no_provider_keeps_and_the_last_answer_counts() {
        let cache = cache_with(&series_rows());
        let store = MapStore::default();
        let keeps_none = routed(Arc::new(Keeps(Mutex::default(), Ok(false))));
        let got = apply_invitation_replies(
            &keeps_none,
            &cache,
            &local(),
            &store,
            vec![
                reply("lea@example.org", AttendeeStatus::Accepted),
                InvitationReply {
                    name: Some("Bo".into()),
                    ..reply("BO@example.org", AttendeeStatus::Tentative)
                },
                reply("lea@example.org", AttendeeStatus::Declined),
            ],
        )
        .await;
        assert!(
            got.outcomes
                .iter()
                .all(|o| o.result == ReplyResult::InAperio),
            "{got:?}"
        );
        assert!(got.written_calendars.is_empty());
        assert_eq!(got.outcomes[1].guest, "Bo");
        let held = store.held("jf-1@aperio");
        assert_eq!(held.answers.len(), 2, "{held:?}");
        assert_eq!(store.0.lock().unwrap().len(), 2, "a key per guest");
        assert_eq!(
            held.find("lea@example.org", None).unwrap().status,
            AttendeeStatus::Declined
        );

        let keeps_lea = routed(Arc::new(Keeps(Mutex::default(), Ok(true))));
        let got = apply_invitation_replies(
            &keeps_lea,
            &cache,
            &local(),
            &store,
            vec![reply("lea@example.org", AttendeeStatus::Accepted)],
        )
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::AtProvider);
        let held = store.held("jf-1@aperio");
        assert!(held.find("lea@example.org", None).is_none(), "{held:?}");
        assert!(held.find("bo@example.org", None).is_some(), "{held:?}");
        assert!(store.0.lock().unwrap().values().all(|v| v != "null"));
    }

    /// Answers count in the order the guest gave them, not the order the
    /// files are opened: an older one is said and not entered, an answer to a
    /// newer version of the invitation counts whenever it was written, and
    /// without stamps the answer opened last counts, as before.
    #[tokio::test]
    async fn an_older_answer_is_said_and_not_entered() {
        let cache = cache_with(&series_rows());
        let store = MapStore::default();
        let keeps_none = routed(Arc::new(Keeps(Mutex::default(), Ok(false))));
        let got = apply_invitation_replies(
            &keeps_none,
            &cache,
            &local(),
            &store,
            vec![
                stamped(
                    "lea@example.org",
                    AttendeeStatus::Declined,
                    0,
                    "2026-12-02T10:00:00Z",
                ),
                // Written before the decline, opened after it.
                stamped(
                    "lea@example.org",
                    AttendeeStatus::Accepted,
                    0,
                    "2026-12-01T10:00:00Z",
                ),
            ],
        )
        .await;
        let results: Vec<_> = got.outcomes.iter().map(|o| o.result.clone()).collect();
        assert_eq!(results, [ReplyResult::InAperio, ReplyResult::Older]);
        let held = store.held("jf-1@aperio");
        assert_eq!(
            held.find("lea@example.org", None).unwrap().status,
            AttendeeStatus::Declined
        );

        // An answer to the invitation as updated counts, though written
        // before the decline was by the clock of the guest's calendar.
        let got = apply_invitation_replies(
            &keeps_none,
            &cache,
            &local(),
            &store,
            vec![stamped(
                "lea@example.org",
                AttendeeStatus::Tentative,
                1,
                "2026-11-30T10:00:00Z",
            )],
        )
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::InAperio);
        // And now the decline, to the first version, is the older one.
        let got = apply_invitation_replies(
            &keeps_none,
            &cache,
            &local(),
            &store,
            vec![stamped(
                "lea@example.org",
                AttendeeStatus::Declined,
                0,
                "2026-12-03T10:00:00Z",
            )],
        )
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::Older);
        let held = store.held("jf-1@aperio");
        assert_eq!(
            held.find("lea@example.org", None).unwrap().status,
            AttendeeStatus::Tentative
        );

        // Without a stamp nothing tells two answers to one version apart.
        let got = apply_invitation_replies(
            &keeps_none,
            &cache,
            &local(),
            &store,
            vec![InvitationReply {
                sequence: 1,
                ..reply("lea@example.org", AttendeeStatus::Accepted)
            }],
        )
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::InAperio);
    }

    /// Where the provider keeps the answer, Aperio keeps its record only:
    /// not shown over the provider's, but what an older file is measured
    /// against. An older one writes nothing to the provider.
    #[tokio::test]
    async fn the_record_of_an_answer_the_provider_keeps_orders_the_next() {
        let cache = cache_with(&series_rows());
        let store = MapStore::default();
        let provider = Arc::new(Keeps(Mutex::default(), Ok(true)));
        let keeps = routed(provider.clone());
        let got = apply_invitation_replies(
            &keeps,
            &cache,
            &local(),
            &store,
            vec![
                stamped(
                    "lea@example.org",
                    AttendeeStatus::Declined,
                    0,
                    "2026-12-02T10:00:00Z",
                ),
                stamped(
                    "lea@example.org",
                    AttendeeStatus::Accepted,
                    0,
                    "2026-12-01T10:00:00Z",
                ),
            ],
        )
        .await;
        let results: Vec<_> = got.outcomes.iter().map(|o| o.result.clone()).collect();
        assert_eq!(results, [ReplyResult::AtProvider, ReplyResult::Older]);
        assert_eq!(
            provider.0.lock().unwrap().len(),
            1,
            "the older one wrote nothing"
        );
        let held = store.held("jf-1@aperio");
        assert!(held.answers.is_empty(), "{held:?}");
        let record = held.last_entered("lea@example.org", None).unwrap();
        assert!(record.at_provider);
        assert_eq!(record.stamp, at("2026-12-02T10:00:00Z"));
        // Shown as the provider has it, not as the record says.
        let head = meeting("series-1", true);
        assert_eq!(
            guest_answers(&head, &held, None)[0].status,
            AttendeeStatus::NeedsAction
        );
    }

    /// `stamped`, for the changed occurrence of `series_rows` on 8 December.
    fn on_the_8th(
        address: &str,
        status: AttendeeStatus,
        sequence: u32,
        stamp: &str,
    ) -> InvitationReply {
        InvitationReply {
            occurrence: at("2026-12-08T09:00:00Z"),
            ..stamped(address, status, sequence, stamp)
        }
    }

    /// Where the provider writes an answer for the whole meeting into every
    /// occurrence (iCloud, CalDAV), a newer answer for one occurrence stands:
    /// it is entered there again. An older answer for one occurrence than the
    /// whole meeting's is older (review round 1 of the order).
    #[tokio::test]
    async fn an_answer_for_one_occurrence_and_one_for_the_whole_meeting_keep_their_order() {
        let cache = cache_with(&series_rows());
        let store = MapStore::default();
        let provider = Arc::new(Keeps(Mutex::default(), Ok(true)));
        let keeps = routed(provider.clone());
        let local = local();
        let enter = |replies: Vec<InvitationReply>| {
            apply_invitation_replies(&keeps, &cache, &local, &store, replies)
        };
        // The decline of the 8th, given after the acceptance of the whole
        // meeting, opened before it.
        let got = enter(vec![on_the_8th(
            "lea@example.org",
            AttendeeStatus::Declined,
            0,
            "2026-12-02T10:00:00Z",
        )])
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::AtProvider);
        let got = enter(vec![stamped(
            "lea@example.org",
            AttendeeStatus::Accepted,
            0,
            "2026-11-30T10:00:00Z",
        )])
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::AtProvider);
        let eighth = at("2026-12-08T09:00:00Z");
        assert_eq!(
            *provider.0.lock().unwrap(),
            [
                ("lea@example.org".to_string(), eighth),
                ("lea@example.org".to_string(), None),
                // The decline of the 8th, entered again.
                ("lea@example.org".to_string(), eighth),
            ]
        );

        // An answer for the 8th older than the whole meeting's now.
        let got = enter(vec![stamped(
            "lea@example.org",
            AttendeeStatus::Tentative,
            0,
            "2026-12-03T10:00:00Z",
        )])
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::AtProvider);
        let got = enter(vec![on_the_8th(
            "lea@example.org",
            AttendeeStatus::Accepted,
            0,
            "2026-12-02T12:00:00Z",
        )])
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::Older);
        assert_eq!(
            provider.0.lock().unwrap().len(),
            4,
            "nothing written for it"
        );
    }

    /// Where Aperio keeps the answers, a newer one for the whole meeting
    /// replaces an older one for a single occurrence, which would otherwise
    /// still be shown there.
    #[tokio::test]
    async fn a_newer_answer_for_the_whole_meeting_replaces_an_older_one_for_an_occurrence() {
        let rows = series_rows();
        let cache = cache_with(&rows);
        let store = MapStore::default();
        let keeps_none = routed(Arc::new(Keeps(Mutex::default(), Ok(false))));
        apply_invitation_replies(
            &keeps_none,
            &cache,
            &local(),
            &store,
            vec![on_the_8th(
                "lea@example.org",
                AttendeeStatus::Declined,
                0,
                "2026-11-30T10:00:00Z",
            )],
        )
        .await;
        apply_invitation_replies(
            &keeps_none,
            &cache,
            &local(),
            &store,
            vec![stamped(
                "lea@example.org",
                AttendeeStatus::Accepted,
                0,
                "2026-12-02T10:00:00Z",
            )],
        )
        .await;
        let held = store.held("jf-1@aperio");
        assert!(held
            .find("lea@example.org", at("2026-12-08T09:00:00Z"))
            .is_none());
        let eighth = &rows[0];
        assert_eq!(
            guest_answers(eighth, &held, None)[0].status,
            AttendeeStatus::Accepted
        );
    }

    /// One file answering the whole meeting and one occurrence: the whole
    /// meeting's first, so the occurrence's stands; said in the file's order.
    #[tokio::test]
    async fn one_file_enters_the_whole_meeting_first_and_says_it_in_order() {
        let cache = cache_with(&series_rows());
        let store = MapStore::default();
        let provider = Arc::new(Keeps(Mutex::default(), Ok(true)));
        let got = apply_invitation_replies(
            &routed(provider.clone()),
            &cache,
            &local(),
            &store,
            vec![
                on_the_8th(
                    "lea@example.org",
                    AttendeeStatus::Declined,
                    0,
                    "2026-12-02T10:00:00Z",
                ),
                stamped(
                    "lea@example.org",
                    AttendeeStatus::Accepted,
                    0,
                    "2026-12-02T10:00:00Z",
                ),
            ],
        )
        .await;
        let said: Vec<_> = got
            .outcomes
            .iter()
            .map(|o| (o.occurrence, o.status))
            .collect();
        let eighth = at("2026-12-08T09:00:00Z");
        assert_eq!(
            said,
            [
                (eighth, AttendeeStatus::Declined),
                (None, AttendeeStatus::Accepted)
            ]
        );
        assert_eq!(
            *provider.0.lock().unwrap(),
            [
                ("lea@example.org".to_string(), None),
                ("lea@example.org".to_string(), eighth),
            ]
        );
    }

    /// A file that stamps an occurrence's block earlier than the series'
    /// is one moment all the same: its occurrence answer is not older than
    /// the series answer entered from it (review round 2).
    #[tokio::test]
    async fn one_file_is_one_moment_whatever_its_blocks_are_stamped() {
        let cache = cache_with(&series_rows());
        let store = MapStore::default();
        let keeps_none = routed(Arc::new(Keeps(Mutex::default(), Ok(false))));
        let got = apply_invitation_replies(
            &keeps_none,
            &cache,
            &local(),
            &store,
            vec![
                stamped(
                    "lea@example.org",
                    AttendeeStatus::Accepted,
                    0,
                    "2026-12-02T10:00:00Z",
                ),
                on_the_8th(
                    "lea@example.org",
                    AttendeeStatus::Declined,
                    0,
                    "2026-12-01T10:00:00Z",
                ),
            ],
        )
        .await;
        let results: Vec<_> = got.outcomes.iter().map(|o| o.result.clone()).collect();
        assert_eq!(results, [ReplyResult::InAperio, ReplyResult::InAperio]);
        let held = store.held("jf-1@aperio");
        assert_eq!(
            held.find("lea@example.org", at("2026-12-08T09:00:00Z"))
                .unwrap()
                .status,
            AttendeeStatus::Declined
        );
    }

    /// Aperio's answer for the whole meeting gives way, for one occurrence,
    /// to a newer answer for it that the provider keeps (review round 2).
    #[test]
    fn a_newer_answer_the_provider_keeps_shows_over_aperios_for_the_meeting() {
        let rows = series_rows();
        let whole = HeldAnswer {
            address: "lea@example.org".into(),
            name: None,
            status: AttendeeStatus::Accepted,
            occurrence: None,
            sequence: 0,
            stamp: at("2026-11-30T10:00:00Z"),
            at_provider: false,
        };
        let record = HeldAnswer {
            occurrence: at("2026-12-08T09:00:00Z"),
            status: AttendeeStatus::Declined,
            stamp: at("2026-12-02T10:00:00Z"),
            at_provider: true,
            ..whole.clone()
        };
        let held = HeldAnswers {
            answers: vec![whole],
            at_provider: vec![record],
        };
        let mut eighth = rows[0].clone();
        eighth.attendee_responses = serde_json::from_value(serde_json::json!([
            {"email": "lea@example.org", "name": null, "status": "declined"}
        ]))
        .unwrap();
        assert_eq!(
            guest_answers(&eighth, &held, None)[0].status,
            AttendeeStatus::Declined
        );
        // The series itself still shows Aperio's.
        assert_eq!(
            guest_answers(&rows[1], &held, None)[0].status,
            AttendeeStatus::Accepted
        );
        // Without stamps the record still came after Aperio's answer: that
        // answer removed every one older than itself (review round 3).
        let unstamped = HeldAnswers {
            answers: held
                .answers
                .iter()
                .map(|a| HeldAnswer {
                    stamp: None,
                    ..a.clone()
                })
                .collect(),
            at_provider: held
                .at_provider
                .iter()
                .map(|a| HeldAnswer {
                    stamp: None,
                    ..a.clone()
                })
                .collect(),
        };
        assert_eq!(
            guest_answers(&eighth, &unstamped, None)[0].status,
            AttendeeStatus::Declined
        );
    }

    /// No meeting, a meeting its provider invites to, a guest it does not
    /// invite, a failed write: each said, nothing kept — and a failed write
    /// still names the calendar, as it may have landed. The provider's error
    /// travels as its object (stage 2-3e).
    #[tokio::test]
    async fn an_answer_that_cannot_be_entered_says_why() {
        let store = MapStore::default();
        let failing = routed(Arc::new(Keeps(
            Mutex::default(),
            Err(cal_core::Error::Network("offline".into())),
        )));

        let empty = cache_with(&[]);
        let got = apply_invitation_replies(
            &failing,
            &empty,
            &local(),
            &store,
            vec![reply("lea@example.org", AttendeeStatus::Accepted)],
        )
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::NoMeeting);
        assert_eq!(
            got.outcomes[0].title.as_deref(),
            Some("Angenommen: Jour fixe")
        );

        let by_provider = cache_with(&[meeting("series-1", false)]);
        let got = apply_invitation_replies(
            &failing,
            &by_provider,
            &local(),
            &store,
            vec![
                reply("lea@example.org", AttendeeStatus::Accepted),
                reply("eve@example.org", AttendeeStatus::Accepted),
            ],
        )
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::ProviderInvites);
        // Not a guest is said as such, also where the provider invites.
        assert_eq!(got.outcomes[1].result, ReplyResult::NotInvited);

        let cache = cache_with(&series_rows());
        let got = apply_invitation_replies(
            &failing,
            &cache,
            &local(),
            &store,
            vec![
                reply("carl@example.org", AttendeeStatus::Accepted),
                reply("lea@example.org", AttendeeStatus::Accepted),
            ],
        )
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::NotInvited);
        assert_eq!(got.outcomes[0].address, "carl@example.org");
        assert_eq!(
            got.outcomes[1].result,
            ReplyResult::ProviderFailed {
                error: cal_core::WriteError::new(cal_core::ErrorClass::Network, "offline"),
            },
            "{got:?}"
        );
        assert_eq!(got.written_calendars, [CAL]);
        assert!(store.0.lock().unwrap().is_empty());
    }

    /// A busy provider's refusal reaches the surfaces as the refusal it is,
    /// never as its log text: they say "the provider is busy" and to try
    /// again later (stage 2-3e). Nothing is kept in Aperio, and the calendar
    /// is read again.
    #[tokio::test]
    async fn a_busy_provider_says_so_as_its_error() {
        let store = MapStore::default();
        let busy = routed(Arc::new(Keeps(
            Mutex::default(),
            Err(cal_core::Error::provider_busy_waiting(
                cal_core::BusyDetail::TooManyRequests,
                cal_core::BusyReach::Account,
                Some(std::time::Duration::from_secs(30)),
            )),
        )));
        let cache = cache_with(&series_rows());
        let got = apply_invitation_replies(
            &busy,
            &cache,
            &local(),
            &store,
            vec![reply("lea@example.org", AttendeeStatus::Accepted)],
        )
        .await;
        let ReplyResult::ProviderFailed { error } = &got.outcomes[0].result else {
            panic!("{got:?}");
        };
        assert_eq!(
            error.refusal,
            Some(cal_core::WriteRefusal::ProviderBusy),
            "{error:?}"
        );
        assert!(cal_core::Error::from(error.clone()).is_provider_busy());
        let wire = serde_json::to_value(&got.outcomes[0].result).unwrap();
        assert_eq!(wire["kind"], "provider_failed");
        assert_eq!(wire["error"]["refusal"], "provider-busy");
        assert_eq!(got.written_calendars, [CAL]);
        assert!(store.0.lock().unwrap().is_empty());
    }

    /// A store that cannot write.
    struct FullStore;

    impl AnswerStore for FullStore {
        fn read_prefix(&self, _prefix: &str) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }
        fn write(&self, _key: &str, _value: &str) -> Result<(), String> {
            Err("disk full".into())
        }
        fn remove(&self, _key: &str) -> Result<(), String> {
            Err("disk full".into())
        }
    }

    /// A store that cannot write is a failure in Aperio, never the
    /// provider's (stage 2-3e): an answer Aperio keeps itself fails in the
    /// store's words, and one the provider kept stands there, whether or not
    /// its record could be written.
    #[tokio::test]
    async fn a_store_that_cannot_write_fails_in_aperio() {
        let cache = cache_with(&series_rows());
        for kept_by_provider in [false, true] {
            let provider = routed(Arc::new(Keeps(Mutex::default(), Ok(kept_by_provider))));
            let got = apply_invitation_replies(
                &provider,
                &cache,
                &local(),
                &FullStore,
                vec![reply("lea@example.org", AttendeeStatus::Accepted)],
            )
            .await;
            let want = if kept_by_provider {
                ReplyResult::AtProvider
            } else {
                ReplyResult::Failed {
                    message: "disk full".into(),
                }
            };
            assert_eq!(got.outcomes[0].result, want, "{got:?}");
        }
    }

    /// A guest of one changed occurrence only answers for that occurrence,
    /// or for the meeting: both count as invited. For another occurrence
    /// they are not a guest (review round 6).
    #[tokio::test]
    async fn a_guest_of_one_occurrence_is_invited_to_it() {
        let cache = cache_with(&series_rows());
        let store = MapStore::default();
        let keeps_none = routed(Arc::new(Keeps(Mutex::default(), Ok(false))));
        let at = |s: &str| Some(s.parse::<DateTime<Utc>>().unwrap());
        let got = apply_invitation_replies(
            &keeps_none,
            &cache,
            &local(),
            &store,
            vec![
                InvitationReply {
                    occurrence: at("2026-12-08T09:00:00Z"),
                    ..reply("eve@example.org", AttendeeStatus::Accepted)
                },
                InvitationReply {
                    occurrence: at("2026-12-15T09:00:00Z"),
                    ..reply("eve@example.org", AttendeeStatus::Accepted)
                },
                reply("eve@example.org", AttendeeStatus::Tentative),
            ],
        )
        .await;
        let results: Vec<_> = got.outcomes.iter().map(|o| o.result.clone()).collect();
        assert_eq!(
            results,
            [
                ReplyResult::InAperio,
                ReplyResult::NotInvited,
                ReplyResult::InAperio
            ]
        );
    }

    /// The last guest removed: the meeting reads as not invited by file any
    /// more, and their reply is "not a guest", not "the provider takes it".
    #[tokio::test]
    async fn a_reply_after_the_last_guest_left_is_not_a_guests() {
        let mut alone = meeting("series-1", false);
        alone.attendees.clear();
        let cache = cache_with(&[alone]);
        let store = MapStore::default();
        let got = apply_invitation_replies(
            &registry(),
            &cache,
            &local(),
            &store,
            vec![reply("lea@example.org", AttendeeStatus::Declined)],
        )
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::NotInvited);
    }

    /// A local meeting is found by its UID, and Aperio keeps its answers.
    #[tokio::test]
    async fn a_local_meeting_keeps_its_answers_in_aperio() {
        let local = local();
        let cal = local.create_calendar("Privat", None, None, None).unwrap();
        let created = cal_core::CalendarFeature::create_event(
            &local,
            &cal.id,
            cal_core::NewEvent {
                organized_elsewhere: false,
                organizer: None,
                title: "Grillen".into(),
                description: None,
                location: None,
                start: "2026-12-05T15:00:00Z".parse().unwrap(),
                end: "2026-12-05T18:00:00Z".parse().unwrap(),
                all_day: false,
                recurrence: None,
                tzid: None,
                end_tzid: None,
                color_label: None,
                color_hex: None,
                reminders: vec![],
                sound: None,
                attendees: vec!["lea@example.org".into()],
                send_invitations: false,
                uid_to_keep: None,
                key: None,
                resumes: None,
                keeps_invitation: false,
                invites_by_file: true,
                changed_occurrences: Vec::new(),
            },
        )
        .await
        .unwrap();
        let uid = created.ical_uid.clone().unwrap();
        let store = MapStore::default();
        let got = apply_invitation_replies(
            &registry(),
            &cache_with(&[]),
            &local,
            &store,
            vec![InvitationReply {
                uid: uid.clone(),
                ..reply("lea@example.org", AttendeeStatus::Tentative)
            }],
        )
        .await;
        assert_eq!(got.outcomes[0].result, ReplyResult::InAperio, "{got:?}");
        assert_eq!(got.outcomes[0].title.as_deref(), Some("Grillen"));
        let answers = guest_answers_from(&created, None, &store).unwrap();
        assert_eq!(answers[0].status, AttendeeStatus::Tentative);
    }

    /// Aperio's answer for the occurrence, then for the whole meeting, then
    /// the provider's row; a guest nobody answered for has none yet. The
    /// occurrence comes from a changed occurrence's id or, for one the
    /// surface expanded, from the caller (review round 6). A meeting not
    /// invited by file has no such list.
    #[test]
    fn the_guests_answers_merge_what_aperio_and_the_provider_keep() {
        let mut head = meeting("series-1", true);
        head.attendee_responses = vec![
            cal_core::AttendeeResponse {
                email: "LEA@example.org".into(),
                name: None,
                status: AttendeeStatus::Declined,
            },
            cal_core::AttendeeResponse {
                email: "bo@example.org".into(),
                name: None,
                status: AttendeeStatus::NeedsAction,
            },
        ];
        let slot: DateTime<Utc> = "2026-12-08T09:00:00Z".parse().unwrap();
        let occurrence = Event {
            id: "series-1::rid::2026-12-08T09:00:00Z".into(),
            ..head.clone()
        };
        let expanded = Event {
            id: "series-1@2026-12-08T09:00:00.000Z".into(),
            ..head.clone()
        };
        let store = MapStore::default();
        let answers = guest_answers(&head, &store.held("jf-1@aperio"), None);
        assert_eq!(answers[0].name.as_deref(), Some("Lea Beispiel"));
        assert_eq!(answers[0].address, "lea@example.org");
        assert_eq!(
            answers[0].status,
            AttendeeStatus::Declined,
            "the provider's"
        );
        assert_eq!(answers[1].status, AttendeeStatus::NeedsAction);

        let keep = |reply: &InvitationReply| {
            let answer = HeldAnswer {
                address: reply.address.clone(),
                name: None,
                status: reply.status,
                occurrence: reply.occurrence,
                sequence: reply.sequence,
                stamp: reply.stamp,
                at_provider: false,
            };
            store
                .write(
                    &answer_key(&reply.uid, &reply.address, reply.occurrence),
                    &serde_json::to_string(&answer).unwrap(),
                )
                .unwrap();
        };
        keep(&reply("bo@example.org", AttendeeStatus::Accepted));
        keep(&InvitationReply {
            occurrence: Some(slot),
            ..reply("lea@example.org", AttendeeStatus::Tentative)
        });
        let held = store.held("jf-1@aperio");
        let answers = guest_answers(&head, &held, None);
        assert_eq!(
            answers[0].status,
            AttendeeStatus::Declined,
            "not for the series"
        );
        assert_eq!(answers[1].status, AttendeeStatus::Accepted);
        let answers = guest_answers(&occurrence, &held, None);
        assert_eq!(answers[0].status, AttendeeStatus::Tentative);
        assert_eq!(
            answers[1].status,
            AttendeeStatus::Accepted,
            "the series' answer"
        );
        let answers = guest_answers(&expanded, &held, Some(slot));
        assert_eq!(answers[0].status, AttendeeStatus::Tentative, "expanded");
        let answers = guest_answers(&expanded, &held, None);
        assert_eq!(answers[0].status, AttendeeStatus::Declined);

        assert_eq!(guest_answers_from(&head, None, &store).unwrap().len(), 2);
        let by_provider = Event {
            invites_by_file: false,
            ..head
        };
        assert!(guest_answers_from(&by_provider, None, &store)
            .unwrap()
            .is_empty());
    }

    /// The keys are synced, one meeting's never reach into another's (a UID
    /// that extends another by a dot), and an unreadable value leaves out
    /// that answer only.
    #[test]
    fn the_answers_aperio_keeps_are_synced_and_kept_apart() {
        let key = answer_key("jf-1@aperio", "Lea@Example.org", None);
        assert!(is_synced_key(&key));
        assert!(key.starts_with(&meeting_prefix("jf-1@aperio")));
        assert!(!answer_key("jf-1@aperio.b", "lea@example.org", None)
            .starts_with(&meeting_prefix("jf-1@aperio")));
        assert_eq!(key, answer_key("jf-1@aperio", "lea@example.org", None));
        let held = HeldAnswers::from_values([
            "not json".to_string(),
            r#"{"address":"bo@example.org","status":"accepted"}"#.to_string(),
        ]);
        assert_eq!(held.answers.len(), 1);
    }

    /// The preference store: a key per answer, read by the meeting's
    /// prefix, removed for good (review round 6: a written `null` stayed).
    #[tokio::test]
    async fn the_preference_store_reads_a_meeting_and_removes_a_key() {
        let tmp = tempfile::TempDir::new().unwrap();
        let db = DbHandle::open(tmp.path().join("test.sqlite")).unwrap();
        let shared = db.shared();
        let log = EventLogWriter::spawn(
            tmp.path().to_path_buf(),
            sync_core::DeviceId::from_string("device-a".into()),
        );
        let store = PrefAnswerStore {
            db: &shared,
            event_log: &log,
        };
        let key = answer_key("jf-1@aperio", "lea@example.org", None);
        store
            .write(&key, r#"{"address":"lea@example.org","status":"accepted"}"#)
            .unwrap();
        store
            .write(
                &answer_key("other@aperio", "lea@example.org", None),
                r#"{"address":"lea@example.org","status":"declined"}"#,
            )
            .unwrap();
        assert_eq!(
            held_answers(&store, "jf-1@aperio").unwrap().answers.len(),
            1
        );
        store.remove(&key).unwrap();
        assert!(held_answers(&store, "jf-1@aperio")
            .unwrap()
            .answers
            .is_empty());
        assert_eq!(UserPrefsRepo::new(&shared).get(&key).unwrap(), None);
    }

    /// Every outcome in a sentence of its own, so that several are said one after the other.
    #[test]
    fn what_became_of_an_answer_is_said() {
        use cal_core::message::spoken::say;
        use cal_core::{BusyDetail, BusyReach, Error};

        let outcome = |result| ReplyOutcome {
            guest: "Lea".into(),
            address: "lea@example.org".into(),
            status: AttendeeStatus::Accepted,
            occurrence: None,
            title: Some("Jour fixe".into()),
            result,
        };
        let said = |outcome: &ReplyOutcome| {
            say("en", &outcome.said());
            say("de", &outcome.said())
        };
        for (result, words) in [
            (
                ReplyResult::AtProvider,
                "Zusage von Lea eingetragen: Jour fixe.",
            ),
            (
                ReplyResult::InAperio,
                "Zusage von Lea eingetragen: Jour fixe.",
            ),
            (
                ReplyResult::NoMeeting,
                "Zur Antwort von Lea („Jour fixe“) steht kein Termin in den Kalendern, die \
                 Aperio geladen hat. Nichts geändert.",
            ),
            (
                ReplyResult::NotInvited,
                "Lea hat von lea@example.org geantwortet; diese Adresse ist zu „Jour fixe“ \
                 nicht eingeladen. Die Antwort ist nicht eingetragen.",
            ),
            (
                ReplyResult::ProviderInvites,
                "Die Einladungen zu „Jour fixe“ verschickt der Kalenderserver. Er trägt die \
                 Antwort von Lea selbst ein; hier ist nichts geändert.",
            ),
            (
                ReplyResult::Older,
                "Lea hat zu „Jour fixe“ schon eine neuere Antwort gegeben. Diese ältere ist \
                 nicht eingetragen.",
            ),
            (
                ReplyResult::Failed {
                    message: "the reply gives no answer".into(),
                },
                "Die Antwort von Lea zu „Jour fixe“ ließ sich nicht eintragen: the reply gives \
                 no answer.",
            ),
            (
                ReplyResult::ProviderFailed {
                    error: Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account)
                        .to_write_error(),
                },
                "Die Antwort von Lea zu „Jour fixe“ ließ sich nicht eintragen: der Anbieter ist \
                 gerade ausgelastet. Versuche es später noch einmal.",
            ),
        ] {
            assert_eq!(said(&outcome(result)), words);
        }

        // One occurrence of it, and a meeting without a title.
        let mut on_the_eighth = outcome(ReplyResult::Older);
        on_the_eighth.occurrence = at("2026-12-08T09:00:00Z");
        assert!(said(&on_the_eighth).starts_with("Lea hat für 8. Dezember 2026"));
        on_the_eighth.result = ReplyResult::AtProvider;
        on_the_eighth.status = AttendeeStatus::Tentative;
        on_the_eighth.title = Some(" ".into());
        let words = said(&on_the_eighth);
        assert!(
            words.starts_with("Vorläufige Zusage von Lea für 8. Dezember 2026"),
            "{words}"
        );
        assert!(words.ends_with("Termin ohne Titel."), "{words}");

        // Who has no name is their address.
        let nameless = |result| ReplyOutcome {
            guest: "Lea@Example.org".into(),
            title: None,
            ..outcome(result)
        };
        let uninvited = said(&nameless(ReplyResult::NotInvited));
        assert!(
            uninvited.starts_with("Lea@Example.org ist zu "),
            "{uninvited}"
        );
        let nowhere = said(&nameless(ReplyResult::NoMeeting));
        assert!(
            nowhere.starts_with("Zur Antwort von Lea@Example.org steht"),
            "{nowhere}"
        );
    }
}
