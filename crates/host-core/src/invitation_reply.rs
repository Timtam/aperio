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
//!   nothing ([`CalendarFeature::record_guest_answer`]; measured, round 6);
//! - everywhere else Aperio keeps the answer itself, in a synced preference
//!   per meeting (`invitations.replies.<uid>`): Exchange drops an answer the
//!   organizer sets, Google is not measured yet, and a local calendar has no
//!   provider.
//!
//! What a meeting shows as its guests' answers merges both
//! ([`guest_answers`]).
//!
//! [`CalendarFeature::record_guest_answer`]: cal_core::CalendarFeature::record_guest_answer

use adapter_local::LocalAdapter;
use cal_core::attendee::{normalize_address, parse, same_address};
use cal_core::{AttendeeStatus, Event, InvitationReply};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sync_core::{SettingsPayload, SyncEvent};
use sync_engine::{whitelist::is_synced_key, EventLogWriter};

use crate::cache::CacheStore;
use crate::db::SharedConn;
use crate::registry::AdapterRegistry;
use crate::user_prefs::UserPrefsRepo;

/// The preference that holds the answers Aperio keeps for one meeting, by its
/// UID. On the sync whitelist, so every device shows them.
pub const REPLIES_PREF_PREFIX: &str = "invitations.replies.";

/// The preference key for the meeting `uid`.
pub fn replies_pref_key(uid: &str) -> String {
    format!("{REPLIES_PREF_PREFIX}{}", uid.trim())
}

/// The answers Aperio keeps for one meeting: those no provider keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldAnswers {
    #[serde(default)]
    pub answers: Vec<HeldAnswer>,
}

/// One guest's answer Aperio keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldAnswer {
    pub address: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub status: AttendeeStatus,
    /// The occurrence it is for, by its slot; absent for the whole meeting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<DateTime<Utc>>,
}

impl HeldAnswers {
    /// Read the stored value. An unreadable one is an error, never "none":
    /// writing over it would lose every answer it holds.
    pub fn parse(value: Option<&str>) -> Result<Self, String> {
        match value {
            None => Ok(Self::default()),
            Some(text) => serde_json::from_str(text)
                .map_err(|err| format!("the stored answers cannot be read: {err}")),
        }
    }

    /// The answer the guest `address` gave for `occurrence`, if kept.
    pub fn find(&self, address: &str, occurrence: Option<DateTime<Utc>>) -> Option<&HeldAnswer> {
        self.answers
            .iter()
            .find(|a| a.occurrence == occurrence && same_address(&a.address, address))
    }

    /// Keep `reply`, in place of what the same guest said before for the same
    /// occurrence (or the whole meeting): the answer read last counts.
    pub fn record(&mut self, reply: &InvitationReply) {
        self.forget(&reply.address, reply.occurrence);
        self.answers.push(HeldAnswer {
            address: reply.address.trim().to_string(),
            name: reply.name.clone().filter(|n| !n.trim().is_empty()),
            status: reply.status,
            occurrence: reply.occurrence,
        });
    }

    /// Drop what the guest said for `occurrence`; whether anything was kept.
    pub fn forget(&mut self, address: &str, occurrence: Option<DateTime<Utc>>) -> bool {
        let before = self.answers.len();
        self.answers
            .retain(|a| !(a.occurrence == occurrence && same_address(&a.address, address)));
        self.answers.len() != before
    }
}

/// Where Aperio keeps the answers no provider keeps. The hosts use
/// [`PrefAnswerStore`]; tests use a map.
pub trait AnswerStore: Send + Sync {
    fn read(&self, key: &str) -> Result<Option<String>, String>;
    fn write(&self, key: &str, value: &str) -> Result<(), String>;
}

/// [`AnswerStore`] over the user preferences, as `set_user_pref` writes
/// them: a key on the sync whitelist also goes into the event log, so the
/// answer reaches the user's other devices.
pub struct PrefAnswerStore<'a> {
    pub db: &'a SharedConn,
    pub event_log: &'a EventLogWriter,
}

impl AnswerStore for PrefAnswerStore<'_> {
    fn read(&self, key: &str) -> Result<Option<String>, String> {
        UserPrefsRepo::new(self.db)
            .get(key)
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
}

/// What became of one guest's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReplyOutcome {
    /// The guest as the reply names them: their name, else their address.
    pub guest: String,
    pub status: AttendeeStatus,
    /// The occurrence answered, by its slot; absent for the whole meeting.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub occurrence: Option<DateTime<Utc>>,
    /// The meeting's title: the calendar's when the meeting was found, else
    /// the one the reply repeats.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title: Option<String>,
    pub result: ReplyResult,
}

/// Where an answer went, or why nowhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplyResult {
    /// Entered at the provider, which keeps it.
    AtProvider,
    /// Kept by Aperio: the provider keeps no answer the organizer enters, or
    /// holds no row for this one.
    InAperio,
    /// No calendar Aperio has loaded holds a meeting with the reply's UID.
    NoMeeting,
    /// The meeting does not invite this guest.
    NotInvited,
    /// The meeting's invitations go out through its provider, which takes
    /// the answers in itself.
    ProviderInvites,
    /// Entering it failed.
    Failed { message: String },
}

/// Enter each answer of a reply file at its meeting, in the order read.
///
/// The meeting is found by the reply's UID among the cached events of every
/// account and the local calendars' events. Of several rows under the UID,
/// the series head (or single meeting) counts, and one invited by file before
/// one that is not. A meeting whose invitations its provider sends is left
/// alone: its provider takes the answers itself.
pub async fn apply_invitation_replies(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    local: &LocalAdapter,
    store: &dyn AnswerStore,
    replies: Vec<InvitationReply>,
) -> Vec<ReplyOutcome> {
    let mut out = Vec::with_capacity(replies.len());
    for reply in replies {
        let found = find_meeting(cache, local, &reply.uid);
        out.push(apply_one(registry, store, reply, found).await);
    }
    out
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

/// The row of `rows` that stands for the meeting: a series head or single
/// meeting before a changed occurrence, a series before a single, one invited
/// by file before one that is not.
fn meeting_row(rows: Vec<Event>) -> Option<Event> {
    rows.into_iter().max_by_key(|row| {
        (
            !row.id.contains(cal_core::OVERRIDE_ID_MARKER),
            row.invites_by_file,
            row.recurrence.is_some(),
        )
    })
}

/// Whether `meeting` invites `address`: one of its guests, by address.
fn invites(meeting: &Event, address: &str) -> bool {
    meeting
        .attendees
        .iter()
        .any(|entry| same_address(&parse(entry).1, address))
}

async fn apply_one(
    registry: &AdapterRegistry,
    store: &dyn AnswerStore,
    reply: InvitationReply,
    rows: Vec<Event>,
) -> ReplyOutcome {
    let guest = reply
        .name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| reply.address.trim().to_string());
    let outcome = |title: Option<String>, result: ReplyResult| ReplyOutcome {
        guest: guest.clone(),
        status: reply.status,
        occurrence: reply.occurrence,
        title,
        result,
    };
    let Some(meeting) = meeting_row(rows) else {
        return outcome(reply.title.clone(), ReplyResult::NoMeeting);
    };
    let title = Some(meeting.title.clone()).filter(|t| !t.trim().is_empty());
    if !meeting.invites_by_file {
        return outcome(title, ReplyResult::ProviderInvites);
    }
    if !invites(&meeting, &reply.address) {
        return outcome(title, ReplyResult::NotInvited);
    }
    if reply.status == AttendeeStatus::NeedsAction {
        // The reader never yields one; a hand-made reply could.
        return outcome(
            title,
            ReplyResult::Failed {
                message: "the reply gives no answer".into(),
            },
        );
    }

    let adapter = registry
        .account_for_calendar(&meeting.calendar_id)
        .and_then(|account| registry.calendar_adapter(&account));
    let at_provider = match adapter {
        None => false,
        Some(adapter) => match adapter
            .record_guest_answer(&meeting, &reply.address, reply.status, reply.occurrence)
            .await
        {
            Ok(kept) => kept,
            Err(cal_core::Error::Unsupported(_)) => false,
            Err(err) => {
                return outcome(
                    title,
                    ReplyResult::Failed {
                        message: err.to_string(),
                    },
                )
            }
        },
    };

    let key = replies_pref_key(&reply.uid);
    let mut held = match store
        .read(&key)
        .and_then(|v| HeldAnswers::parse(v.as_deref()))
    {
        Ok(held) => held,
        // At the provider the answer stands; only an older one Aperio kept,
        // which would hide it, could not be cleared.
        Err(_) if at_provider => return outcome(title, ReplyResult::AtProvider),
        Err(message) => return outcome(title, ReplyResult::Failed { message }),
    };
    let changed = if at_provider {
        // What Aperio kept for the same guest and occurrence would hide the
        // provider's answer (see `guest_answers`).
        held.forget(&reply.address, reply.occurrence)
    } else {
        held.record(&reply);
        true
    };
    if changed {
        let written = if held.answers.is_empty() {
            // `null` is how a synced preference is removed; an empty list
            // would read as one more value to merge.
            serde_json::to_string(&serde_json::Value::Null)
        } else {
            serde_json::to_string(&held)
        };
        let result = written
            .map_err(|err| err.to_string())
            .and_then(|value| store.write(&key, &value));
        if let Err(message) = result {
            if !at_provider {
                return outcome(title, ReplyResult::Failed { message });
            }
            tracing::warn!(%message, "invitation reply: an older answer could not be cleared");
        }
    }
    outcome(
        title,
        if at_provider {
            ReplyResult::AtProvider
        } else {
            ReplyResult::InAperio
        },
    )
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
/// For each guest the first that says something counts: what Aperio keeps
/// for the occurrence `meeting` is (a changed occurrence's row), then what it
/// keeps for the whole meeting, then the provider's row, else no answer yet.
/// What Aperio keeps comes first because it is kept only where the provider
/// could not keep it — Exchange, for one, reports no answer for every guest
/// of a meeting it does not send the invitations of.
pub fn guest_answers(meeting: &Event, held: &HeldAnswers) -> Vec<GuestAnswer> {
    let occurrence = cal_core::split_override_id(&meeting.id)
        .ok()
        .flatten()
        .map(|(_, slot)| slot);
    meeting
        .attendees
        .iter()
        .map(|entry| {
            let (name, address) = parse(entry);
            let kept = occurrence
                .and_then(|slot| held.find(&address, Some(slot)))
                .or_else(|| held.find(&address, None))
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
    store: &dyn AnswerStore,
) -> Result<Vec<GuestAnswer>, String> {
    if !meeting.invites_by_file {
        return Ok(Vec::new());
    }
    let held = match meeting.ical_uid.as_deref().filter(|u| !u.trim().is_empty()) {
        Some(uid) => HeldAnswers::parse(store.read(&replies_pref_key(uid))?.as_deref())?,
        None => HeldAnswers::default(),
    };
    Ok(guest_answers(meeting, &held))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use crate::db::DbHandle;

    #[derive(Default)]
    struct MapStore(Mutex<HashMap<String, String>>);

    impl AnswerStore for MapStore {
        fn read(&self, key: &str) -> Result<Option<String>, String> {
            Ok(self.0.lock().unwrap().get(key).cloned())
        }
        fn write(&self, key: &str, value: &str) -> Result<(), String> {
            self.0
                .lock()
                .unwrap()
                .insert(key.to_string(), value.to_string());
            Ok(())
        }
    }

    impl MapStore {
        fn held(&self, uid: &str) -> HeldAnswers {
            HeldAnswers::parse(self.read(&replies_pref_key(uid)).unwrap().as_deref()).unwrap()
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
    impl cal_core::Adapter for Keeps {
        async fn authenticate(
            &self,
            _credentials: cal_core::Credentials,
        ) -> cal_core::Result<cal_core::AuthToken> {
            unreachable!()
        }
        fn capabilities(&self) -> &[cal_core::Capability] {
            &[]
        }
    }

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
        async fn delete_event(&self, _id: &str, _notify: bool) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(
            &self,
            _emails: &[&str],
            _range: cal_core::DateRange,
        ) -> cal_core::Result<Vec<cal_core::FreeBusy>> {
            unreachable!()
        }
        fn calendar_color(&self, _calendar: &str) -> Option<cal_core::ContainerColor> {
            None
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
                Err(err) => Err(cal_core::Error::Network(err.to_string())),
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
        let occurrence = Event {
            title: "Jour fixe (später)".into(),
            ..meeting("series-1::rid::2026-12-08T09:00:00Z", true)
        };
        vec![occurrence, head]
    }

    /// Where the provider keeps the answer it is entered there, at the series
    /// head even when the cache lists a changed occurrence first; Aperio
    /// keeps nothing.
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
        assert_eq!(got[0].result, ReplyResult::AtProvider);
        assert_eq!(got[0].title.as_deref(), Some("Jour fixe"));
        assert_eq!(got[0].guest, "Lea@Example.org");
        assert_eq!(provider.0.lock().unwrap().len(), 1);
        assert!(store.held("jf-1@aperio").answers.is_empty());
    }

    /// A provider without the write, or without a row to keep the answer at,
    /// leaves it to Aperio; a later answer of the same guest replaces it, and
    /// one the provider keeps clears it.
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
            got.iter().all(|o| o.result == ReplyResult::InAperio),
            "{got:?}"
        );
        assert_eq!(got[1].guest, "Bo");
        let held = store.held("jf-1@aperio");
        assert_eq!(held.answers.len(), 2, "{held:?}");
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
        assert_eq!(got[0].result, ReplyResult::AtProvider);
        let held = store.held("jf-1@aperio");
        assert!(held.find("lea@example.org", None).is_none(), "{held:?}");
        assert!(held.find("bo@example.org", None).is_some(), "{held:?}");
    }

    /// No meeting, a meeting its provider invites to, a guest it does not
    /// invite, a failed write: each said, nothing kept.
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
        assert_eq!(got[0].result, ReplyResult::NoMeeting);
        assert_eq!(got[0].title.as_deref(), Some("Angenommen: Jour fixe"));

        let by_provider = cache_with(&[Event {
            id: "series-1".into(),
            ..meeting("series-1", false)
        }]);
        let got = apply_invitation_replies(
            &failing,
            &by_provider,
            &local(),
            &store,
            vec![reply("lea@example.org", AttendeeStatus::Accepted)],
        )
        .await;
        assert_eq!(got[0].result, ReplyResult::ProviderInvites);

        let cache = cache_with(&series_rows());
        let got = apply_invitation_replies(
            &failing,
            &cache,
            &local(),
            &store,
            vec![
                reply("eve@example.org", AttendeeStatus::Accepted),
                reply("lea@example.org", AttendeeStatus::Accepted),
            ],
        )
        .await;
        assert_eq!(got[0].result, ReplyResult::NotInvited);
        assert!(
            matches!(&got[1].result, ReplyResult::Failed { message } if message.contains("offline")),
            "{got:?}"
        );
        assert!(store.0.lock().unwrap().is_empty());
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
                color_label: None,
                color_hex: None,
                reminders: vec![],
                sound: None,
                attendees: vec!["lea@example.org".into()],
                send_invitations: false,
                uid_to_keep: None,
                keeps_invitation: false,
                invites_by_file: true,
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
        assert_eq!(got[0].result, ReplyResult::InAperio, "{got:?}");
        assert_eq!(got[0].title.as_deref(), Some("Grillen"));
        let answers = guest_answers_from(&created, &store).unwrap();
        assert_eq!(answers[0].status, AttendeeStatus::Tentative);
    }

    /// Aperio's answer for the occurrence, then for the whole meeting, then
    /// the provider's row; a guest nobody answered for has none yet. A
    /// meeting not invited by file has no such list.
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
        let mut held = HeldAnswers::default();
        let answers = guest_answers(&head, &held);
        assert_eq!(answers[0].name.as_deref(), Some("Lea Beispiel"));
        assert_eq!(answers[0].address, "lea@example.org");
        assert_eq!(
            answers[0].status,
            AttendeeStatus::Declined,
            "the provider's"
        );
        assert_eq!(answers[1].status, AttendeeStatus::NeedsAction);

        held.record(&reply("bo@example.org", AttendeeStatus::Accepted));
        held.record(&InvitationReply {
            occurrence: Some(slot),
            ..reply("lea@example.org", AttendeeStatus::Tentative)
        });
        let answers = guest_answers(&head, &held);
        assert_eq!(
            answers[0].status,
            AttendeeStatus::Declined,
            "not for the series"
        );
        assert_eq!(answers[1].status, AttendeeStatus::Accepted);
        let answers = guest_answers(&occurrence, &held);
        assert_eq!(answers[0].status, AttendeeStatus::Tentative);
        assert_eq!(
            answers[1].status,
            AttendeeStatus::Accepted,
            "the series' answer"
        );

        let store = MapStore::default();
        store
            .write(
                &replies_pref_key("jf-1@aperio"),
                &serde_json::to_string(&held).unwrap(),
            )
            .unwrap();
        assert_eq!(guest_answers_from(&head, &store).unwrap().len(), 2);
        let by_provider = Event {
            invites_by_file: false,
            ..head
        };
        assert!(guest_answers_from(&by_provider, &store).unwrap().is_empty());
    }

    /// The stored answers travel to the other devices: their key is synced.
    #[test]
    fn the_answers_aperio_keeps_are_synced() {
        assert!(is_synced_key(&replies_pref_key("jf-1@aperio")));
        assert!(HeldAnswers::parse(Some("not json")).is_err());
    }
}
