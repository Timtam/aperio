//! What rings when, for a frontend whose system rings by itself: it hands the
//! list over ahead of time.

use std::collections::{BTreeSet, HashSet};

use cal_core::live_activity::{
    live_activity_plan, LiveActivityInput, LiveActivityPlan, LiveTrigger, LiveTriggerKey,
};
use cal_core::SoundConfig;
use chrono::{DateTime, Duration, Utc};
use host_core::db::SharedConn;
use host_core::event_groups::EventGroupsRepo;
use host_core::reminders::{
    enumerate_app_start_triggers, enumerate_birthday_triggers, enumerate_scan,
    mark_app_start_moments, AppStartRung, ItemKind, OccurrenceSink, Trigger,
};
use serde::Serialize;

use crate::call::host_calls;
use crate::{Host, HostError};

/// How far back a scan looks for the last reminder of an appointment that is
/// still running. One that started longer ago than a day is not one a countdown
/// on the lock screen is for.
const LOOKBACK_HOURS: i64 = 24;

host_calls! { ReminderCalls, host;
    /// The reminders within the next `horizon_minutes`, in the order they ring,
    /// each once.
    Reminders upcoming_reminders(horizon_minutes: u32) -> Vec<UpcomingReminder> =
        Ok::<_, HostError>(host.upcoming(horizon_minutes).await);
    /// The same list and the plan of the Live Activities, from one look at the
    /// accounts: two could see different states, and a reminder would ring twice
    /// or not at all. `hidden_calendars` are those hidden on this device.
    Reminders live_activity_plan(
        horizon_minutes: u32,
        hidden_calendars: Vec<String>,
    ) -> LiveActivityAnswer =
        Ok::<_, HostError>(host.live_activities(horizon_minutes, hidden_calendars).await);
    /// The reminders "at the next start of the app" that are due now, each once
    /// per device. One of a hidden calendar waits until that is shown again.
    Read app_start_reminders(hidden_calendars: Vec<String>) -> Vec<UpcomingReminder> =
        Ok::<_, HostError>(app_start(&host.db.shared(), &hidden_calendars));
    /// Remember which of them were shown, so that none rings again.
    Write mark_app_start_rung(rung: Vec<AppStartRung>) -> () =
        Ok::<_, HostError>(mark_app_start_moments(&host.db.shared(), &rung));
}

/// One reminder, and when it rings.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct UpcomingReminder {
    pub item_id: String,
    pub item_kind: ItemKind,
    /// The calendar or the task list it is in.
    pub container_id: String,
    pub title: String,
    pub body: String,
    pub trigger_at: DateTime<Utc>,
    /// The occurrence it is for, its end excluded. With `all_day` for a text
    /// that names days instead of "00:00".
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    /// The sound it plays, wherever that was set.
    pub sound: SoundConfig,
}

impl From<Trigger> for UpcomingReminder {
    fn from(trigger: Trigger) -> Self {
        Self {
            item_id: trigger.item_id,
            item_kind: trigger.item_kind,
            container_id: trigger.container_id,
            title: trigger.title,
            body: trigger.body,
            trigger_at: trigger.trigger_at,
            start: trigger.start,
            end: trigger.relevant_until,
            all_day: trigger.all_day,
            sound: trigger.sound,
        }
    }
}

/// One reminder beside a plan of the Live Activities.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PlannedReminder {
    #[serde(flatten)]
    #[cfg_attr(feature = "ts-export", ts(flatten))]
    pub reminder: UpcomingReminder,
    /// Whether a section of the plan IS this reminder. It may be left out of
    /// the notifications only once the system has taken the plan over.
    pub absorbed: bool,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct LiveActivityAnswer {
    pub reminders: Vec<PlannedReminder>,
    pub plan: LiveActivityPlan,
}

impl Host {
    /// Everything that rings from `earliest` to `latest`, and the birthdays
    /// from `now` on: their calendars have no adapter a scan would ask.
    async fn scanned(
        &self,
        shared: &SharedConn,
        earliest: DateTime<Utc>,
        now: DateTime<Utc>,
        latest: DateTime<Utc>,
        sink: Option<&mut OccurrenceSink>,
    ) -> Vec<Trigger> {
        let (registry, cache) = (&self.registry, &self.cache);
        let mut found = enumerate_scan(shared, registry, cache, earliest, latest, sink).await;
        let birthdays = enumerate_birthday_triggers(&self.adapter, registry, cache, shared).await;
        let within = |t: &Trigger| t.trigger_at >= now && t.trigger_at <= latest;
        found.extend(birthdays.into_iter().filter(within));
        found
    }

    async fn upcoming(&self, horizon_minutes: u32) -> Vec<UpcomingReminder> {
        let now = Utc::now();
        let latest = now + Duration::minutes(horizon_minutes.into());
        let shared = self.db.shared();
        let found = self.scanned(&shared, now, now, latest, None).await;
        ringing(found, now).map(UpcomingReminder::from).collect()
    }

    async fn live_activities(
        &self,
        horizon_minutes: u32,
        hidden_calendars: Vec<String>,
    ) -> LiveActivityAnswer {
        let now = Utc::now();
        let latest = now + Duration::minutes(horizon_minutes.into());
        let earliest = now - Duration::hours(LOOKBACK_HOURS);
        let shared = self.db.shared();
        // What follows the last appointment of the horizon may be later that
        // day, so the occurrences reach a day further than the reminders.
        let mut sink = OccurrenceSink::new(earliest, latest + Duration::days(1));
        let found = self
            .scanned(&shared, earliest, now, latest, Some(&mut sink))
            .await;
        let occurrences = sink.into_occurrences();
        let events: BTreeSet<_> = occurrences
            .iter()
            .map(|occ| (occ.calendar_id.clone(), occ.series_id.clone()))
            .collect();
        let events: Vec<_> = events.into_iter().collect();
        // Without the groups, copies of one appointment stand side by side.
        let groups = EventGroupsRepo::new(&shared)
            .groups_for_events(&events)
            .unwrap_or_else(|err| {
                tracing::warn!(
                    ?err,
                    "live activity plan: event groups unreadable; copies not folded"
                );
                Vec::new()
            });
        let of_events = found.iter().filter(|t| t.item_kind == ItemKind::Event);
        let plan = live_activity_plan(&LiveActivityInput {
            now,
            horizon_end: latest,
            occurrences,
            triggers: of_events
                .map(|t| LiveTrigger {
                    item_id: t.item_id.clone(),
                    calendar_id: t.container_id.clone(),
                    occurrence_start: t.start,
                    fire_at: t.trigger_at,
                    absolute: t.absolute,
                })
                .collect(),
            groups,
            hidden_calendars,
        });
        LiveActivityAnswer {
            reminders: planned(found, now, &plan.absorbed()),
            plan,
        }
    }
}

/// What is still to ring, in its order, one per item and moment. A trigger at
/// `now` cannot be handed to the system any more.
pub(crate) fn ringing(
    mut found: Vec<Trigger>,
    now: DateTime<Utc>,
) -> impl Iterator<Item = Trigger> {
    // Of several at one moment (a reminder at a fixed time rings from every
    // occurrence of a series), the first that is not over when it rings comes
    // first: the occurrence the plan of the Live Activities gives it too.
    found.sort_by_key(|t| (t.trigger_at, t.relevant_until <= t.trigger_at));
    let mut seen = HashSet::new();
    found
        .into_iter()
        .filter(move |t| t.trigger_at > now && seen.insert((t.item_id.clone(), t.trigger_at)))
}

/// [`ringing`], each with whether the plan took it over: where it took over ANY
/// of those that ring for one item at one moment. The list keeps one of them,
/// and the plan may have taken another.
pub(crate) fn planned(
    found: Vec<Trigger>,
    now: DateTime<Utc>,
    absorbed: &BTreeSet<LiveTriggerKey>,
) -> Vec<PlannedReminder> {
    let absorbed: HashSet<_> = absorbed
        .iter()
        .map(|key| (key.item_id.as_str(), key.fire_at))
        .collect();
    ringing(found, now)
        .map(|t| PlannedReminder {
            absorbed: absorbed.contains(&(t.item_id.as_str(), t.trigger_at)),
            reminder: t.into(),
        })
        .collect()
}

fn app_start(shared: &SharedConn, hidden_calendars: &[String]) -> Vec<UpcomingReminder> {
    enumerate_app_start_triggers(shared)
        .into_iter()
        .filter(|t| t.item_kind != ItemKind::Event || !hidden_calendars.contains(&t.container_id))
        .map(UpcomingReminder::from)
        .collect()
}
