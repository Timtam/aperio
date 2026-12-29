//! Rings what is due, for a frontend that runs while it is due ([`Host::start_reminders`]).
//! One whose system rings by itself hands the list over instead ([`crate::calls::reminders`]),
//! and again whenever it is told that what is coming up is another ([`HostEvent::Upcoming`]).
//!
//! One task sleeps until the next reminder. Every write wakes it ([`WriteNotice`]), and it
//! plans anew. What the accounts hold is kept for as long as the refresh interval says, so
//! that a handful of writes does not read every account again; a container that changed, by a
//! write here or at the provider, is read again alone.
//!
//! What rang is remembered for as long as the app runs. After a crash between a reminder and
//! the next look at the plan it may ring again.
//!
//! [`Host::start_reminders`]: crate::Host::start_reminders

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use adapter_local::LocalAdapter;
use cal_core::ItemKind;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use host_core::birthdays::is_birthday_calendar_id;
use host_core::cache::CacheStore;
use host_core::db::SharedConn;
use host_core::registry::AdapterRegistry;
use host_core::reminders::{
    catchup_eligible, enumerate_birthday_triggers, enumerate_external_triggers,
    enumerate_local_triggers, external_calendar_triggers, external_task_list_triggers,
    mark_app_start_rung, ContainerTriggers, Trigger, CATCH_UP_GRACE,
};
use host_core::write_notice::WriteNotice;
use tokio::sync::Notify;

use crate::calls::reminders::{due_at_start, one_each, without_hidden, UpcomingReminder};
use crate::calls::visibility::hidden_calendars;
use crate::{HostEvent, HostObserver};

/// How far ahead the clock plans. Every change plans anew, so this only has to bridge a
/// quiet stretch.
const HORIZON: ChronoDuration = ChronoDuration::days(30);
/// How far back it looks for what became due while the app was closed. What of that still
/// rings is [`catchup_eligible`]'s to say.
const CATCH_UP: ChronoDuration = ChronoDuration::days(7);
/// What the overview shows: so far back, where asked, and so far ahead.
const OVERVIEW_PAST: ChronoDuration = ChronoDuration::days(7);
const OVERVIEW_AHEAD: ChronoDuration = ChronoDuration::days(90);
/// The most that are still to come in it: a list is read, or listened to, from its start.
const MOST_AHEAD: usize = 100;

/// Makes a reminder heard, and seen.
pub trait Bell: Send + Sync {
    /// Called from the clock's task: it comes back at once.
    fn ring(&self, reminder: &UpcomingReminder);
}

/// What rang, by its item and its moment. An item Aperio named itself keeps that name here
/// once its provider gave it another.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Rung {
    item: String,
    at: DateTime<Utc>,
}

impl Rung {
    fn of(trigger: &Trigger) -> Self {
        Self {
            item: trigger.was.as_ref().unwrap_or(&trigger.item_id).clone(),
            at: trigger.trigger_at,
        }
    }
}

/// What rings of the accounts, as they were read last.
struct Snapshot {
    read_at: Instant,
    triggers: Vec<Trigger>,
}

impl Snapshot {
    /// Put what was read again of one container in place of what is held of it. A calendar
    /// and a task list may share an id (a CalDAV collection that holds both), so the kind
    /// decides with it. What could not be read stays as it is: the next full read settles it.
    fn replace(&mut self, kind: ItemKind, container: &str, fresh: ContainerTriggers) {
        let ContainerTriggers::Read(fresh) = fresh else {
            return;
        };
        self.triggers
            .retain(|t| !(t.item_kind == kind && t.container_id == container));
        self.triggers.extend(fresh);
    }

    /// The same for the birthdays. They are made from the contacts, never read from a
    /// server, so all of them are made again at little cost.
    fn replace_birthdays(&mut self, fresh: Vec<Trigger>) {
        self.triggers
            .retain(|t| !is_birthday_calendar_id(&t.container_id));
        self.triggers.extend(fresh);
    }
}

/// What changed of the accounts since the snapshot was read.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Changed {
    calendars: HashSet<String>,
    task_lists: HashSet<String>,
    /// These are gone. Nobody asks for them, and their reminders go.
    removed_calendars: HashSet<String>,
    removed_task_lists: HashSet<String>,
    birthdays: bool,
    /// No single container answers for it: an account came or went, or its list of
    /// calendars is another.
    everything: bool,
}

pub(crate) struct ReminderClock {
    db: SharedConn,
    registry: Arc<AdapterRegistry>,
    /// The contacts of the accounts, for the birthdays.
    cache: Arc<CacheStore>,
    /// Hears that something else is coming up.
    observer: Arc<dyn HostObserver>,
    /// None where the system rings: then nothing is kept here.
    bell: OnceLock<Arc<dyn Bell>>,
    /// Wakes the task. Several calls at once wake it once.
    wake: Notify,
    rung: Mutex<HashSet<Rung>>,
    snapshot: Mutex<Option<Snapshot>>,
    changed: Mutex<Changed>,
    /// Counts what no read that began before it may answer for: the accounts changed, or
    /// what was planned was planned under other settings. Such a read is not kept. One the
    /// overview began before an account was deleted would bring its reminders back.
    generation: AtomicU64,
}

impl ReminderClock {
    pub fn new(
        db: SharedConn,
        registry: Arc<AdapterRegistry>,
        cache: Arc<CacheStore>,
        observer: Arc<dyn HostObserver>,
    ) -> Self {
        Self {
            db,
            registry,
            cache,
            observer,
            bell: OnceLock::new(),
            wake: Notify::new(),
            rung: Mutex::default(),
            snapshot: Mutex::default(),
            changed: Mutex::default(),
            generation: AtomicU64::new(0),
        }
    }

    /// Ring what waited for this start, and from now on whatever is due.
    pub fn start(self: &Arc<Self>, bell: Arc<dyn Bell>, runtime: &tokio::runtime::Handle) {
        if self.bell.set(bell).is_err() {
            return;
        }
        let clock = Arc::clone(self);
        runtime.spawn(async move {
            clock.ring_at_start();
            loop {
                clock.ring_next().await;
            }
        });
    }

    fn ring_at_start(&self) {
        let due = due_at_start(&self.db);
        for trigger in &due {
            self.ring(trigger);
        }
        mark_app_start_rung(&self.db, &due);
    }

    /// Wait for the next reminder and ring it, or for a change.
    async fn ring_next(&self) {
        let pending = self.pending().await;
        let next = pending.first();
        // With nothing planned it still looks again: an account may hold something by then
        // that nobody told of.
        let wait = next.map_or_else(
            || self.refresh_interval(),
            |t| {
                (t.trigger_at - Utc::now())
                    .to_std()
                    .unwrap_or(Duration::ZERO)
            },
        );
        tokio::select! {
            () = tokio::time::sleep(wait) => {
                if let Some(trigger) = next {
                    self.ring(trigger);
                }
            }
            () = self.wake.notified() => {}
        }
    }

    fn ring(&self, trigger: &Trigger) {
        tracing::info!(item_kind = ?trigger.item_kind, item_id = %trigger.item_id, "a reminder rings");
        if let Some(bell) = self.bell.get() {
            bell.ring(&UpcomingReminder::from(trigger.clone()));
        }
        lock(&self.rung).insert(Rung::of(trigger));
    }

    /// The one refresh interval: how long the snapshot answers.
    fn refresh_interval(&self) -> Duration {
        host_core::user_prefs::sync_interval(&self.db)
    }

    /// What is still to ring, in its order.
    async fn pending(&self) -> Vec<Trigger> {
        let now = Utc::now();
        let mut found = self.within(now - CATCH_UP, now + HORIZON, true).await;
        one_each(&mut found);
        found.retain(|t| catchup_eligible(t, now, CATCH_UP_GRACE));
        let rung = lock(&self.rung);
        found.retain(|t| !rung.contains(&Rung::of(t)));
        found
    }

    /// What rings in the coming months, at most [`MOST_AHEAD`], and before it what rang in
    /// the last days, where asked. Whether more follow after them.
    pub async fn overview(&self, with_past: bool) -> (Vec<Trigger>, bool) {
        let now = Utc::now();
        let earliest = if with_past { now - OVERVIEW_PAST } else { now };
        let mut found = self.within(earliest, now + OVERVIEW_AHEAD, false).await;
        one_each(&mut found);
        let past = found.partition_point(|t| t.trigger_at <= now);
        let more = found.len() > past + MOST_AHEAD;
        found.truncate(past + MOST_AHEAD);
        (found, more)
    }

    /// What rings from `earliest` to `latest`, but for the calendars this device hides. Of
    /// this device it is read each time, of the accounts it comes from the snapshot.
    async fn within(
        &self,
        earliest: DateTime<Utc>,
        latest: DateTime<Utc>,
        take: bool,
    ) -> Vec<Trigger> {
        let mut found = enumerate_local_triggers(&self.db, earliest, latest);
        let external = self.external(take).await.into_iter();
        found.extend(external.filter(|t| (earliest..=latest).contains(&t.trigger_at)));
        without_hidden(&mut found, &hidden_calendars(&self.db));
        found
    }

    /// What rings of the accounts, all that is read of them.
    ///
    /// Only the clock's own task takes what changed (`take`). The overview reads it for
    /// itself and leaves it: else the task could plan from a snapshot the overview's read
    /// has not reached yet, and nothing would wake it again.
    async fn external(&self, take: bool) -> Vec<Trigger> {
        if self.bell.get().is_none() {
            return self.read_all().await;
        }
        // Before the snapshot is looked at: a write from now on is noted anew, and read by
        // the plan it wakes the task for.
        let changed = match take {
            true => std::mem::take(&mut *lock(&self.changed)),
            false => lock(&self.changed).clone(),
        };
        // Before the lock: it reads the database.
        let lives = self.refresh_interval();
        let held = lock(&self.snapshot)
            .as_ref()
            .filter(|held| held.read_at.elapsed() < lives)
            .map(|held| held.triggers.clone());
        if let Some(held) = held {
            if changed == Changed::default() {
                return held;
            }
            if let Some(fresh) = self.read_changed(changed).await {
                return fresh;
            }
        }
        let began_at = self.generation.load(Ordering::SeqCst);
        let fresh = self.read_all().await;
        self.keep(began_at, &fresh);
        fresh
    }

    /// Read only what changed again, and put it into the snapshot. `None` where only a full
    /// read answers.
    async fn read_changed(&self, changed: Changed) -> Option<Vec<Trigger>> {
        if changed.everything {
            return None;
        }
        let began_at = self.generation.load(Ordering::SeqCst);
        let (registry, cache, db) = (&self.registry, &self.cache, &self.db);
        let mut read = Vec::new();
        for id in changed.calendars {
            let fresh = external_calendar_triggers(registry, cache, db, &id).await;
            read.push((ItemKind::Event, id, fresh));
        }
        for id in changed.task_lists {
            let fresh = external_task_list_triggers(registry, cache, db, &id).await;
            read.push((ItemKind::Task, id, fresh));
        }
        // Two accounts have it, and each has reminders of its own on it.
        if read
            .iter()
            .any(|(_, _, fresh)| matches!(fresh, ContainerTriggers::Shared))
        {
            return None;
        }
        let gone = |kind| move |id| (kind, id, ContainerTriggers::Read(Vec::new()));
        read.extend(
            changed
                .removed_calendars
                .into_iter()
                .map(gone(ItemKind::Event)),
        );
        read.extend(
            changed
                .removed_task_lists
                .into_iter()
                .map(gone(ItemKind::Task)),
        );
        let birthdays = match changed.birthdays {
            true => Some(self.read_birthdays().await),
            false => None,
        };

        let mut snapshot = lock(&self.snapshot);
        if self.generation.load(Ordering::SeqCst) != began_at {
            return None;
        }
        let held = snapshot.as_mut()?;
        for (kind, id, fresh) in read {
            held.replace(kind, &id, fresh);
        }
        if let Some(fresh) = birthdays {
            held.replace_birthdays(fresh);
        }
        Some(held.triggers.clone())
    }

    /// Every account, every calendar and list, and the birthdays, whose calendars have no
    /// adapter that would be asked.
    async fn read_all(&self) -> Vec<Trigger> {
        let mut read = enumerate_external_triggers(&self.registry, &self.cache, &self.db).await;
        read.extend(self.read_birthdays().await);
        read
    }

    async fn read_birthdays(&self) -> Vec<Trigger> {
        let local = LocalAdapter::new(Arc::clone(&self.db));
        enumerate_birthday_triggers(&local, &self.registry, &self.cache, &self.db).await
    }

    /// Keep a full read, unless something happened since it began that it cannot answer for.
    fn keep(&self, began_at: u64, read: &[Trigger]) {
        let mut snapshot = lock(&self.snapshot);
        if self.generation.load(Ordering::SeqCst) == began_at {
            *snapshot = Some(Snapshot {
                read_at: Instant::now(),
                triggers: read.to_vec(),
            });
        }
    }

    /// Something else may be coming up: plan it here, and wherever it was handed to.
    fn plan_anew(&self) {
        self.wake.notify_one();
        self.observer.told(HostEvent::Upcoming);
    }

    /// Note what changed, where it is of use to anybody.
    fn note<T>(&self, change: impl FnOnce(&mut Changed) -> T) {
        if self.bell.get().is_some() {
            change(&mut lock(&self.changed));
        }
    }

    /// A container has fresh data from its provider: an appointment a colleague added, a
    /// task done on the phone. `scope` is a `SyncScope` in words.
    pub fn container_updated(&self, scope: &str, id: &str) {
        let id = id.to_owned();
        match scope {
            "events" => self.note(|it| it.calendars.insert(id)),
            "tasks" => self.note(|it| it.task_lists.insert(id)),
            "contacts" | "contact_lists" => self.note(|it| it.birthdays = true),
            "calendars" | "task_lists" => self.note(|it| it.everything = true),
            _ => return,
        }
        self.plan_anew();
    }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().expect("a reminder made the clock panic")
}

/// A written container is read again alone, and what is due is planned at once.
impl WriteNotice for ReminderClock {
    fn external_list_written(&self, list_id: &str) {
        self.note(|it| it.task_lists.insert(list_id.to_owned()));
    }

    fn external_calendar_written(&self, calendar_id: &str) {
        self.note(|it| it.calendars.insert(calendar_id.to_owned()));
    }

    fn external_list_removed(&self, list_id: &str) {
        self.note(|it| it.removed_task_lists.insert(list_id.to_owned()));
    }

    fn external_calendar_removed(&self, calendar_id: &str) {
        self.note(|it| it.removed_calendars.insert(calendar_id.to_owned()));
    }

    fn contacts_changed(&self) {
        self.note(|it| it.birthdays = true);
        self.plan_anew();
    }

    fn changed(&self) {
        self.plan_anew();
    }

    fn accounts_changed(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.note(|it| it.everything = true);
        self.plan_anew();
    }

    /// What is planned of the accounts was planned under what was set before, a default
    /// reminder among it.
    fn reminders_changed(&self) {
        {
            let mut snapshot = lock(&self.snapshot);
            self.generation.fetch_add(1, Ordering::SeqCst);
            *snapshot = None;
        }
        self.plan_anew();
    }
}

#[cfg(test)]
#[path = "reminder_clock_tests.rs"]
mod tests;
