//! What is left of the day and what comes next, for the places outside of the views: the
//! app's icon and the widgets on the home screen.

use cal_core::upcoming::{left_today, ListedTasks, Outlook, Upcoming};
use cal_core::{device_zone, CollationLanguage, DateRange};
use chrono::{DateTime, Duration, SubsecRound, Utc};
use host_core::cache::Lookup;
use host_core::meeting_groups::groups_in_view;
use plugin_core::FALLBACK_LANG;

use crate::call::host_calls;
use crate::{Host, HostResult};

host_calls! { OverviewCalls, host;
    /// The appointments and tasks of the next `days` days, soonest first and at most
    /// `limit`. Without the calendars hidden on this device; a task list is never hidden.
    Lookup upcoming_items(
        hidden_calendars: Vec<String>,
        days: u32,
        limit: usize,
        device: Option<String>,
        language: String,
    ) -> Upcoming =
        host.upcoming_items(
            &hidden_calendars,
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
        hidden: &[String],
        reach: Duration,
        limit: usize,
        device: Option<&str>,
        language: CollationLanguage,
    ) -> HostResult<Upcoming> {
        // The widgets read no fraction of a second.
        let now = Utc::now().trunc_subsecs(0);
        let until = now + reach;
        let mut calendars = self.calendars().await?;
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
        Ok(outlook.of(&shown, &calendars, self.listed_tasks().await?))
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
            self.listed_tasks().await?,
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
        let view = view.still_to_come(now);
        let groups = groups_in_view(&self.db, &self.writer, &view);
        view.with_groups(groups, None)
    }

    /// The tasks of every list, and who you are there. A list that cannot be read is left
    /// out.
    async fn listed_tasks(&self) -> HostResult<Vec<ListedTasks>> {
        let mut listed = Vec::new();
        for list in self.reads().task_lists(&self.plugin_manager).await? {
            let id = &list.inner.id;
            match self.reads().tasks(id).await {
                Ok(tasks) => {
                    let me = self.own_person(id, Lookup::for_task_user(false)).await;
                    let me = me.unwrap_or(None);
                    listed.push(ListedTasks { tasks, me });
                }
                Err(err) => tracing::warn!(list_id = %id, %err, "a task list is left out"),
            }
        }
        Ok(listed)
    }
}
