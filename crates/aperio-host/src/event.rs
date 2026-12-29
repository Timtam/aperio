//! What the host tells by itself, without being asked: somewhere, something is
//! another now. A frontend gets one stream of it, and each part of it picks out
//! what it shows (`shared/hostEvents.ts`).

use std::sync::Arc;

use cal_core::message::Message;
use host_core::cache::{CacheObserver, CacheRefreshStatus, CacheUpdatedPayload, SyncScope};
use host_core::contact_sync::{ContactSyncObserver, ContactsSyncedPayload};
use host_core::sync_standing::SyncStanding;
use serde::Serialize;
use sync_engine::SyncRoundReport;

use crate::failures::Failures;
use crate::reminder_clock::ReminderClock;

/// Something is another now. `of` says what, where the kind alone does not.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", content = "of", rename_all = "snake_case")]
pub enum HostEvent {
    /// A container has fresh data, or accounts came or went: read again.
    CacheUpdated(CacheUpdatedPayload),
    /// A pass over the accounts began, went on or ended.
    CacheRefresh(CacheRefreshStatus),
    /// Something else cannot be read of the accounts than was told, or this is to be said
    /// of it: the warning, mostly nothing.
    RefreshFailures(Message),
    /// A pass over the contacts ended.
    ContactsSynced(ContactsSyncedPayload),
    /// The list of the changes that wait for their provider is another.
    PendingChanges,
    /// A round of the sync began or ended, or how the sync stands is another without one.
    SyncStatus(Box<SyncNews>),
    /// The log of the rounds has a new line.
    SyncLog,
    /// There is something to decide that two devices changed at once, or
    /// something of it was decided.
    SyncConflicts,
    /// A round wrote these settings, by their keys.
    Settings(Vec<String>),
    /// Another day marker, or a day has others: written here or by a round.
    DayMarkers,
    /// What is coming up may be another: a task, an appointment or a birthday was written
    /// here or came, or something decides otherwise when it rings. Whoever handed a list
    /// of it to the system, for the reminders, a widget or a badge, makes it anew.
    Upcoming,
}

/// How the sync stands, and how the round went that just ended.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncNews {
    #[serde(flatten)]
    pub standing: SyncStanding,
    /// What is worth hearing of it now, mostly nothing: rounds nobody asked for begin and
    /// end all the time.
    pub said: Message,
    /// Whether it may cut other speech short: somebody has to do something, or does not get
    /// what they asked for.
    pub urgent: bool,
    /// What the round did; `None` where none just ended, or it failed.
    pub report: Option<SyncRoundReport>,
}

/// A frontend's ear.
pub trait HostObserver: Send + Sync {
    /// Called from any thread, also in the middle of a call: it hands the event
    /// on and comes back.
    fn told(&self, event: HostEvent);
}

/// Tells the frontend, and the clock of the reminders what changed at a provider. The parts
/// of `host-core` know it as their own observers.
#[derive(Clone)]
pub(crate) struct Teller {
    pub observer: Arc<dyn HostObserver>,
    pub clock: Arc<ReminderClock>,
    pub failures: Arc<Failures>,
}

impl Teller {
    pub fn tell(&self, event: HostEvent) {
        if let HostEvent::CacheUpdated(changed) = &event {
            self.clock
                .container_updated(&changed.scope, &changed.container_id);
        }
        self.observer.told(event);
    }

    /// Calendars, lists and address books came or went.
    pub fn listings_changed(&self) {
        self.all_updated(&[
            SyncScope::Calendars,
            SyncScope::TaskLists,
            SyncScope::ContactLists,
        ]);
    }

    /// About no account and no container in particular, so the ids stay empty.
    pub fn all_updated(&self, scopes: &[SyncScope]) {
        for scope in scopes {
            self.tell(HostEvent::CacheUpdated(CacheUpdatedPayload {
                scope: scope.as_str().to_string(),
                account_id: String::new(),
                container_id: String::new(),
            }));
        }
    }
}

impl CacheObserver for Teller {
    fn cache_updated(&self, payload: &CacheUpdatedPayload) {
        self.tell(HostEvent::CacheUpdated(payload.clone()));
    }

    fn refresh_status(&self, status: &CacheRefreshStatus) {
        self.failures.pass(status);
        self.tell(HostEvent::CacheRefresh(status.clone()));
    }

    fn pending_changed(&self) {
        self.tell(HostEvent::PendingChanges);
    }
}

impl ContactSyncObserver for Teller {
    fn contacts_synced(&self, payload: &ContactsSyncedPayload) {
        self.tell(HostEvent::ContactsSynced(payload.clone()));
    }
}
