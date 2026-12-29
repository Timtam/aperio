//! What was written before, for the title that is being typed ([`cal_core::earlier`]).

use adapter_local::{SearchFilters, SearchKind};
use cal_core::earlier::{earlier_events, earlier_tasks, is_enough, Earlier, Place};
use cal_core::{Event, Task};
use plugin_core::PluginManager;

use crate::reads::ReadHost;

impl ReadHost<'_> {
    /// The events to offer for `title`: of this device, and what is stored of the accounts.
    pub async fn earlier_events(
        &self,
        plugins: &PluginManager,
        title: &str,
        lang: &str,
    ) -> cal_core::Result<Vec<Earlier<Event>>> {
        if !is_enough(title) {
            return Ok(Vec::new());
        }
        let kind = SearchKind::Events;
        let events = SearchFilters {
            kind,
            ..SearchFilters::default()
        };
        let found = self.search(title, &events)?.events;
        let calendars = self.calendars(plugins, lang).await?;
        let calendars = calendars.iter().map(|row| &row.inner);
        Ok(earlier_events(found, title, |id| {
            let calendar = calendars.clone().find(|calendar| calendar.id == id)?;
            Some(Place {
                name: &calendar.name,
                read_only: calendar.read_only,
            })
        }))
    }

    /// The tasks to offer for `title`.
    pub async fn earlier_tasks(
        &self,
        plugins: &PluginManager,
        title: &str,
    ) -> cal_core::Result<Vec<Earlier<Task>>> {
        if !is_enough(title) {
            return Ok(Vec::new());
        }
        let of_status = |statuses: &[&str]| SearchFilters {
            kind: SearchKind::Tasks,
            task_statuses: statuses.iter().map(ToString::to_string).collect(),
            ..SearchFilters::default()
        };
        // Those still to do on their own: a search has a limit, and what is left of every
        // turn of a repeating task can fill it.
        let mut found = self.search(title, &of_status(&["open", "in_progress"]))?;
        found
            .tasks
            .extend(self.search(title, &of_status(&[]))?.tasks);
        let lists = self.task_lists(plugins).await?;
        let lists = lists.iter().map(|row| &row.inner);
        Ok(earlier_tasks(found.tasks, title, |id| {
            let list = lists.clone().find(|list| list.id == id)?;
            Some(Place {
                name: &list.name,
                read_only: list.read_only,
            })
        }))
    }
}
