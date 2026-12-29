//! Which events mean the same appointment.

use cal_core::grouping::{grouping, CalendarNames, Grouping, GroupingOf};
use cal_core::message::{key, words, Message};
use cal_core::question::Step;
use cal_core::{normalized_title, series_master_id, DateRange};
use chrono::Duration;
use host_core::event_groups::{EventGroupsError, NewMember, Removal};
use serde::Serialize;

use crate::call::host_calls;
use crate::{Host, HostResult};

host_calls! {
    GroupCalls, host;

    /// The group of an event, and what else its day shows, of every calendar.
    Read grouping(
        event: GroupingOf,
        language: String,
        device: Option<String>,
    ) -> Grouping =
        host.grouping(event, &language, device.as_deref()).await;
    /// Say that two events mean the same appointment.
    Write group_with(event: GroupingOf, other: GroupingOf) -> Step<Regrouped> =
        host.group_with(&event, &other);
    /// Take an event out of its group.
    Write leave_group(event: GroupingOf) -> Regrouped = host.leave_group(&event);
    /// Dissolve a group. Its events stay as they are.
    Write dissolve_event_group(group_id: String) -> () = host.event_links().dissolve(&group_id);
    /// Say that two events are NOT the same appointment: it is not offered again.
    Write decline_group_suggestion(first: GroupingOf, second: GroupingOf) -> Regrouped =
        host.decline(&first, &second);
}

/// What came of it, in words.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Regrouped {
    pub said: Message,
}

impl Host {
    async fn grouping(
        &self,
        of: GroupingOf,
        language: &str,
        device: Option<&str>,
    ) -> HostResult<Grouping> {
        let reads = self.reads();
        let rows = reads.calendars(&self.plugin_manager, language).await?;
        let ids: Vec<_> = rows.iter().map(|row| row.inner.id.clone()).collect();
        let names = rows.into_iter().map(|row| {
            let name = match row.birthdays {
                Some(layer) => key("birthdays.calendarName").with("list", layer.list_name),
                None => words(row.inner.name),
            };
            (row.inner.id, name.into())
        });
        let calendars = CalendarNames {
            names: names.collect(),
            hidden: &self.visibility()?.hidden_calendars(),
        };
        // The day before the group: a group finds a member that got a new id as its day is
        // read. The day on which the clock goes back is the longest.
        let a_day = Duration::hours(25);
        let around = DateRange::new(of.start - a_day, of.start + a_day);
        let day = self.events_in_view(&ids, around, device).await?;
        let now = self.id_now(&of.calendar_id, &of.event_id)?;
        let held = self.event_links().holding(&of.calendar_id, &now)?;
        let group = held.map(|(group, _)| group);
        Ok(grouping(&of, &now, group, &day, &calendars))
    }

    fn group_with(&self, of: &GroupingOf, other: &GroupingOf) -> HostResult<Step<Regrouped>> {
        let members = [self.member(of)?, self.member(other)?];
        let said = if normalized_title(&of.title) == normalized_title(&other.title) {
            key("dialogs.eventGroup.groupedAlike").with("title", of.title.as_str())
        } else {
            let said = key("dialogs.eventGroup.grouped").with("title", of.title.as_str());
            said.with("other", other.title.as_str())
        };
        let said = said.into();
        match self.event_links().group(&members) {
            Ok(_) => Ok(Step::Done(Regrouped { said })),
            // Only the user can say what the two groups should become.
            Err(EventGroupsError::ConflictingGroups) => Ok(Step::Refused {
                why: key("dialogs.eventGroup.conflict").into(),
            }),
            Err(err) => Err(err.into()),
        }
    }

    fn decline(&self, first: &GroupingOf, second: &GroupingOf) -> HostResult<Regrouped> {
        let place = |of: &GroupingOf| (of.calendar_id.clone(), of.event_id.clone());
        let (first, second) = (place(first), place(second));
        self.event_links()
            .decline_suggestion((&first.0, &first.1), (&second.0, &second.1))?;
        let said = key("dialogs.eventGroup.declined").into();
        Ok(Regrouped { said })
    }

    fn leave_group(&self, of: &GroupingOf) -> HostResult<Regrouped> {
        let now = self.id_now(&of.calendar_id, &of.event_id)?;
        let links = self.event_links();
        if let Some((_, held)) = links.holding(&of.calendar_id, &now)? {
            links.ungroup(&of.calendar_id, &held, Removal::ByUser)?;
        }
        let said = key("dialogs.eventGroup.ungrouped").with("title", of.title.as_str());
        Ok(Regrouped { said: said.into() })
    }

    /// The id the event goes by now, or the one asked for where it is not found.
    fn id_now(&self, calendar_id: &str, event_id: &str) -> HostResult<String> {
        let found = self.reads().event(event_id, Some(calendar_id))?;
        let found = found.filter(|event| event.calendar_id == calendar_id);
        Ok(found.map_or_else(
            || event_id.to_owned(),
            |event| series_master_id(&event.id).to_owned(),
        ))
    }

    /// The event as it joins a group: under the id a group holds it by already. Under
    /// another it would be in two.
    fn member(&self, of: &GroupingOf) -> HostResult<NewMember> {
        let stands = self.reads().event(&of.event_id, Some(&of.calendar_id))?;
        let mut member = NewMember {
            calendar_id: of.calendar_id.clone(),
            event_id: of.event_id.clone(),
            title: of.title.clone(),
            starts_at: of.start.to_rfc3339(),
        };
        if let Some(event) = stands {
            member = NewMember {
                calendar_id: event.calendar_id,
                event_id: event.id,
                title: event.title,
                starts_at: event.start.to_rfc3339(),
            };
        }
        let links = self.event_links();
        if let Some((_, held)) = links.holding(&member.calendar_id, &member.event_id)? {
            member.event_id = held;
        }
        Ok(member)
    }
}
