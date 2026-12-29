//! What rings when, for a frontend whose system rings by itself: it hands the
//! list over ahead of time. One that runs while something is due has it rung
//! ([`crate::reminder_clock`]).

use std::collections::{BTreeSet, HashSet};

use cal_core::live_activity::{
    live_activity_plan, LiveActivityInput, LiveActivityPlan, LiveTrigger, LiveTriggerKey,
};
use cal_core::message::Message;
use cal_core::reminder_tap::{event_opening, EventOpening, Tap};
use cal_core::{device_zone, DateRange, Event, ItemKind, SoundConfig, Task};
use chrono::{DateTime, Duration, Utc};
use host_core::birthdays::is_birthday_calendar_id;
use host_core::db::SharedConn;
use host_core::event_groups::EventGroupsRepo;
use host_core::reminders::{
    enumerate_app_start_triggers, enumerate_birthday_triggers, enumerate_scan,
    mark_app_start_moments, AppStartRung, OccurrenceSink, Trigger,
};
use serde::Serialize;

use super::visibility::hidden_calendars;
use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

/// How far back a scan looks for the last reminder of an appointment that is
/// still running. One that started longer ago than a day is not one a countdown
/// on the lock screen is for.
const LOOKBACK_HOURS: i64 = 24;

host_calls! { ReminderCalls, host;
    /// The reminders within the next `horizon_minutes`, in the order they ring,
    /// each once. A calendar this device hides does not ring.
    Reminders upcoming_reminders(horizon_minutes: u32) -> Vec<UpcomingReminder> =
        Ok::<_, HostError>(host.upcoming(horizon_minutes).await);
    /// The same list and the plan of the Live Activities, from one look at the
    /// accounts: two could see different states, and a reminder would ring twice
    /// or not at all.
    Reminders live_activity_plan(horizon_minutes: u32) -> LiveActivityAnswer =
        Ok::<_, HostError>(host.live_activities(horizon_minutes).await);
    /// The reminders "at the next start of the app" that are due now, each once
    /// per device. One of a hidden calendar waits until that is shown again.
    Read app_start_reminders() -> Vec<UpcomingReminder> =
        Ok::<_, HostError>(
            due_at_start(&host.db.shared()).into_iter().map(UpcomingReminder::from).collect(),
        );
    /// What rings in the next three months, in its order, at most 100; `with_past`
    /// also what rang in the last seven days, before it.
    Reminders reminder_overview(with_past: bool) -> ReminderOverview =
        Ok::<_, HostError>(host.reminder_overview(with_past).await);
    /// What a tap on the notification of a reminder, or its row in the list, opens.
    /// `device` is the zone of this device, for the days of a series.
    Read tap_opens(tap: Tap, device: Option<String>) -> TapOpens =
        Ok::<_, HostError>(host.tap_opens(tap, device.as_deref()).await);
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
    /// What stands under the title.
    pub body: Message,
    pub trigger_at: DateTime<Utc>,
    /// The start of the occurrence it is for.
    pub start: DateTime<Utc>,
    /// Whether that goes on all day, which its memory tells apart ([`AppStartRung`]).
    pub all_day: bool,
    /// What a tap on it opens.
    pub tap: Tap,
    /// The sound it plays, wherever that was set.
    pub sound: SoundConfig,
}

impl From<Trigger> for UpcomingReminder {
    fn from(trigger: Trigger) -> Self {
        Self {
            tap: trigger.tap(),
            item_id: trigger.item_id,
            item_kind: trigger.item_kind,
            container_id: trigger.container_id,
            title: trigger.title,
            body: trigger.body,
            trigger_at: trigger.trigger_at,
            start: trigger.start,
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

/// What a tap opens.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TapOpens {
    Event(Box<EventOpening>),
    Task {
        task: Box<Task>,
    },
    DayStart,
    PendingChanges,
    /// The appointment or the task is gone, or cannot be read: that is said, and no empty
    /// editor opens in its place.
    Gone,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct LiveActivityAnswer {
    pub reminders: Vec<PlannedReminder>,
    pub plan: LiveActivityPlan,
}

/// What a list of the reminders shows.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReminderOverview {
    pub reminders: Vec<UpcomingReminder>,
    /// More follow within the three months: a list is read, or listened to, from its start.
    pub more: bool,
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

    async fn tap_opens(&self, tap: Tap, device: Option<&str>) -> TapOpens {
        let opens = match tap {
            Tap::DayStart => return TapOpens::DayStart,
            Tap::PendingChanges => return TapOpens::PendingChanges,
            Tap::Event {
                event_id,
                calendar_id,
                start,
            } => {
                let opening = self.opening(&event_id, &calendar_id, start, device).await;
                opening.map(|it| it.map(|it| TapOpens::Event(Box::new(it))))
            }
            Tap::Task { task_id, list_id } => {
                let task = self.tapped_task(&task_id, &list_id).await;
                task.map(|it| it.map(|it| TapOpens::Task { task: Box::new(it) }))
            }
        };
        opens
            .unwrap_or_else(|err| {
                tracing::warn!(%err, "what a reminder was for could not be read");
                None
            })
            .unwrap_or(TapOpens::Gone)
    }

    async fn opening(
        &self,
        id: &str,
        calendar_id: &str,
        start: DateTime<Utc>,
        device: Option<&str>,
    ) -> HostResult<Option<EventOpening>> {
        // First: as the app starts, an event is only found once its calendar is known.
        let calendars = self.calendars().await?;
        let event = match is_birthday_calendar_id(calendar_id) {
            true => self.birthday(id, calendar_id, start).await?,
            false => self.reads().event(id, Some(calendar_id))?,
        };
        let Some(event) = event else { return Ok(None) };
        // By the calendar it stands in by now.
        let calendar = calendars.iter().find(|it| it.id == event.calendar_id);
        Ok(event_opening(event, start, calendar, device_zone(device)))
    }

    /// A birthday has no row to read by its id: it is made when its calendar is listed, one
    /// for each contact and year.
    async fn birthday(
        &self,
        id: &str,
        calendar_id: &str,
        start: DateTime<Utc>,
    ) -> HostResult<Option<Event>> {
        let around = DateRange::new(start - Duration::days(1), start + Duration::days(2));
        let events = self.reads().events(calendar_id, around).await?;
        let goes_by = |event: &Event| event.id == id || event.was.as_deref() == Some(id);
        Ok(events.into_iter().find(goes_by))
    }

    /// Of Aperio's own tasks by its id, and of an account's in its list.
    async fn tapped_task(&self, id: &str, list_id: &str) -> HostResult<Option<Task>> {
        if let Some(task) = self.adapter.get_task_by_id(id)? {
            return Ok(Some(task));
        }
        // First, as with an event.
        self.reads().task_lists(&self.plugin_manager).await?;
        let tasks = self.reads().tasks(list_id).await?;
        let goes_by = |task: &Task| task.id == id || task.was.as_deref() == Some(id);
        Ok(tasks.into_iter().find(goes_by))
    }

    async fn reminder_overview(&self, with_past: bool) -> ReminderOverview {
        let (listed, more) = self.clock.overview(with_past).await;
        ReminderOverview {
            reminders: listed.into_iter().map(UpcomingReminder::from).collect(),
            more,
        }
    }

    async fn upcoming(&self, horizon_minutes: u32) -> Vec<UpcomingReminder> {
        let now = Utc::now();
        let latest = now + Duration::minutes(horizon_minutes.into());
        let shared = self.db.shared();
        let mut found = self.scanned(&shared, now, now, latest, None).await;
        without_hidden(&mut found, &hidden_calendars(&shared));
        ringing(found, now).map(UpcomingReminder::from).collect()
    }

    async fn live_activities(&self, horizon_minutes: u32) -> LiveActivityAnswer {
        let now = Utc::now();
        let latest = now + Duration::minutes(horizon_minutes.into());
        let earliest = now - Duration::hours(LOOKBACK_HOURS);
        let shared = self.db.shared();
        // What follows the last appointment of the horizon may be later that
        // day, so the occurrences reach a day further than the reminders.
        let mut sink = OccurrenceSink::new(earliest, latest + Duration::days(1));
        let mut found = self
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
        let hidden = hidden_calendars(&shared);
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
            hidden_calendars: hidden.iter().cloned().collect(),
        });
        without_hidden(&mut found, &hidden);
        LiveActivityAnswer {
            reminders: planned(found, now, &plan.absorbed()),
            plan,
        }
    }
}

/// In their order, one per item and moment. Of several at one moment (a reminder at a
/// fixed time rings from every occurrence of a series), the first that is not over when it
/// rings stays: the occurrence the plan of the Live Activities gives it too.
pub(crate) fn one_each(found: &mut Vec<Trigger>) {
    found.sort_by_key(|t| (t.trigger_at, t.relevant_until <= t.trigger_at));
    let mut seen = HashSet::new();
    found.retain(|t| seen.insert((t.item_id.clone(), t.trigger_at)));
}

/// What is still to ring. A trigger at `now` cannot be handed to the system any more.
pub(crate) fn ringing(
    mut found: Vec<Trigger>,
    now: DateTime<Utc>,
) -> impl Iterator<Item = Trigger> {
    one_each(&mut found);
    found.into_iter().filter(move |t| t.trigger_at > now)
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

/// An appointment of a calendar this device hides does not ring. A task does: hiding its
/// list tidies the view, and the task is still to be done.
pub(crate) fn without_hidden(found: &mut Vec<Trigger>, hidden: &BTreeSet<String>) {
    found.retain(|t| t.item_kind != ItemKind::Event || !hidden.contains(&t.container_id));
}

/// The reminders "at the next start of the app" that ring now. One of a hidden calendar
/// waits until that is shown again.
pub(crate) fn due_at_start(shared: &SharedConn) -> Vec<Trigger> {
    let mut due = enumerate_app_start_triggers(shared);
    without_hidden(&mut due, &hidden_calendars(shared));
    due
}
