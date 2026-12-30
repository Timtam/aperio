//! The tasks of the days, for the views, and what is left of the day and comes next, for the
//! places outside of them: the app's icon and the widgets on the home screen.

use std::collections::hash_map::{Entry, HashMap};
use std::collections::HashSet;

use cal_core::tasks_in_view::{ListedTasks, TaskDays, TasksInView};
use cal_core::upcoming::{left_today, Outlook, Upcoming};
use cal_core::{device_zone, CollationLanguage, DateRange, TaskUser};
use chrono::{DateTime, Duration, SubsecRound, Utc};
use host_core::cache::Lookup;
use host_core::event_groups::EventGroupsRepo;
use host_core::user_prefs::settings;
use plugin_core::FALLBACK_LANG;

use crate::call::host_calls;
use crate::{Host, HostResult};

host_calls! { OverviewCalls, host;
    /// The appointments and tasks of the next `days` days, soonest first and at most
    /// `limit`. Without the calendars hidden on this device; a task list is never hidden.
    Lookup upcoming_items(
        days: u32,
        limit: usize,
        device: Option<String>,
        language: String,
    ) -> Upcoming =
        host.upcoming_items(
            Duration::days(days.into()),
            limit,
            device.as_deref(),
            CollationLanguage::from_tag(&language),
        )
        .await;
    /// How many appointments and tasks are still ahead today, of every calendar and every
    /// list.
    Lookup left_today(device: Option<String>) -> usize = host.left_today(device.as_deref()).await;
}

impl Host {
    async fn upcoming_items(
        &self,
        reach: Duration,
        limit: usize,
        device: Option<&str>,
        language: CollationLanguage,
    ) -> HostResult<Upcoming> {
        // The widgets read no fraction of a second.
        let now = Utc::now().trunc_subsecs(0);
        let until = now + reach;
        let mut calendars = self.calendars().await?;
        let hidden = self.visibility()?.hidden_calendars();
        calendars.retain(|calendar| !hidden.contains(&calendar.id));
        let ids: Vec<_> = calendars.iter().map(|it| it.id.clone()).collect();
        let shown = self.still_to_come(&ids, now, until, device).await;
        let outlook = Outlook {
            now,
            until,
            device: device_zone(device),
            language,
            limit,
            labels: &self.adapter.list_color_labels()?,
        };
        Ok(outlook.of(&shown, &calendars, self.listed_tasks(None).await?))
    }

    async fn left_today(&self, device: Option<&str>) -> HostResult<usize> {
        let now = Utc::now();
        let ids: Vec<_> = self
            .calendars()
            .await?
            .into_iter()
            .map(|it| it.id)
            .collect();
        // The day on which the clock goes back is the longest.
        let shown = self
            .still_to_come(&ids, now, now + Duration::hours(25), device)
            .await;
        Ok(left_today(
            now,
            device_zone(device),
            &shown,
            self.listed_tasks(None).await?,
        ))
    }

    /// To look into, not to name.
    pub(super) async fn calendars(&self) -> HostResult<Vec<cal_core::Calendar>> {
        let reads = self.reads();
        let rows = reads.calendars(&self.plugin_manager, FALLBACK_LANG).await?;
        Ok(rows.into_iter().map(|row| row.inner).collect())
    }

    /// Tasks are known without the calendars: where none of those can be read, there is
    /// nothing in them.
    async fn still_to_come(
        &self,
        calendars: &[String],
        now: DateTime<Utc>,
        until: DateTime<Utc>,
        device: Option<&str>,
    ) -> cal_core::CalendarWindow {
        let range = DateRange::new(now, until);
        let view = match self.events_in_view(calendars, range, device).await {
            Ok(view) => view,
            Err(_) => cal_core::EventsInView::of(Vec::new(), device_zone(device), now, until),
        };
        // Only read: a count in the background ties no meeting to its appointment, which
        // a view does that shows you both.
        let view = view.still_to_come(now);
        let shared = self.db.shared();
        let groups = EventGroupsRepo::new(&shared).groups_for_events(&view.members());
        let groups = groups.unwrap_or_else(|err| {
            tracing::warn!(
                ?err,
                "the event groups cannot be read; copies are not folded"
            );
            Vec::new()
        });
        view.with_groups(groups, None)
    }

    /// The tasks of `lists` on the days of `range`, as a view shows them.
    pub(super) async fn tasks_in_view(
        &self,
        lists: &[String],
        range: DateRange,
        device: Option<&str>,
        language: &str,
    ) -> HostResult<TasksInView> {
        let settings = settings(&self.db.shared());
        let device = device_zone(device);
        let asked = TaskDays {
            first: device.wall(range.start).date(),
            last: device.wall(range.end).date(),
            device,
            language,
            scale: settings.priority_scale,
            finished: &settings.finished_in_calendar,
        };
        Ok(TasksInView::of(
            self.listed_tasks(Some(lists)).await?,
            &asked,
        ))
    }

    /// The tasks of the lists `in_view`, or of every list, and who you are there. Two
    /// accounts on one server may list the same one: it is read once. A list that cannot be
    /// read is left out. A view does not wait until an account says who you
    /// are; what is drawn in the background is not drawn again so soon.
    async fn listed_tasks(&self, in_view: Option<&[String]>) -> HostResult<Vec<ListedTasks>> {
        let mut listed = Vec::new();
        // One account may have many lists, and does not answer at once.
        let mut known: HashMap<Option<String>, Option<TaskUser>> = HashMap::new();
        let mut read = HashSet::new();
        for list in self.reads().task_lists(&self.plugin_manager).await? {
            let id = &list.inner.id;
            if in_view.is_some_and(|shown| !shown.contains(id)) || !read.insert(id.clone()) {
                continue;
            }
            match self.reads().tasks(id).await {
                Ok(tasks) => {
                    let me = match known.entry(self.registry.account_for_task_list(id)) {
                        Entry::Occupied(known) => known.get().clone(),
                        Entry::Vacant(unknown) => {
                            let me = match in_view {
                                Some(_) => self.reads().person_so_far(id),
                                None => {
                                    let reads = self.reads();
                                    let asked = reads.person(id, Lookup::OnlyUnknown).await;
                                    asked.unwrap_or(None)
                                }
                            };
                            unknown.insert(me).clone()
                        }
                    };
                    listed.push(ListedTasks { tasks, me });
                }
                Err(err) => tracing::warn!(list_id = %id, %err, "a task list is left out"),
            }
        }
        Ok(listed)
    }
}
