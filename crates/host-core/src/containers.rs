//! What you do to a calendar, a task list, a section or an address book itself:
//! create, rename, colour, move and delete it. What it holds is written by
//! [`crate::event_save`], [`crate::task_write`] and [`crate::contact_save`].
//!
//! One of the local store is written there and told to the other devices, except an
//! address book, which stays on this one. One of an account is written at its
//! provider, which tells everybody itself; what the cache keeps of it is changed too, and
//! read anew.

use std::collections::HashSet;
use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::{
    Calendar, ColorLabelId, ContactList, ContactsFeature, Error, Result, Section, TaskList,
    TasksFeature,
};
use serde::Serialize;
use sync_core::{EventPayload, IdPayload, SyncEvent};
use sync_engine::{change_of, ConflictKind};

use crate::cache::{CacheObserver, CacheStore, CacheUpdatedPayload, SyncScope};
use crate::db::DbHandle;
use crate::event_links::EventLinks;
use crate::event_log::EventLogWriter;
use crate::operations::Operations;
use crate::overrides::{apply_to_task_lists, ContainerKind, OverridesRepo};
use crate::registry::{
    account_not_routable, calendar_not_routable, contact_list_not_routable, task_list_not_routable,
    AdapterRegistry, LOCAL_ID,
};
use crate::task_reminders::forget_list;
use crate::write_notice::WriteNotice;

/// What a change of a container needs of the app.
pub struct ContainerHost<'a> {
    pub db: &'a DbHandle,
    pub local: &'a LocalAdapter,
    pub registry: &'a AdapterRegistry,
    pub cache: &'a CacheStore,
    pub event_log: &'a EventLogWriter,
    pub operations: &'a Operations,
    pub notice: &'a dyn WriteNotice,
    /// The surfaces: they hear of what they did not ask for themselves.
    pub observer: &'a dyn CacheObserver,
}

/// Where a new name of a container counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renamed {
    /// It is Aperio's own.
    Own,
    /// Its provider has it, and everybody sees it there.
    AtTheProvider,
    /// Its provider takes none, so it is called that on this device.
    OnThisDevice,
}

/// `row` as the other devices are told of it.
fn told<T: Serialize>(id: &str, row: &T) -> EventPayload {
    EventPayload::new(id.to_owned(), serde_json::to_value(row).unwrap_or_default())
}

impl ContainerHost<'_> {
    pub fn create_calendar(&self, name: &str, colour: Option<ColorLabelId>) -> Result<Calendar> {
        let made = self.local.create_calendar(name, None, colour, None)?;
        self.registry.note_calendar_route(&made.id, LOCAL_ID);
        let event = SyncEvent::CalendarCreated(told(&made.id, &made));
        self.event_log.append(event);
        Ok(made)
    }

    /// Delete a calendar of the local store, and its events with it.
    pub fn delete_calendar(&self, id: &str) -> Result<()> {
        self.local.delete_calendar(id)?;
        self.event_log
            .append(SyncEvent::CalendarDeleted(IdPayload { id: id.to_owned() }));
        // Its events may have been in groups, and have had meetings that are now told.
        EventLinks::new(self.db, self.event_log).forget_calendar(id);
        self.operations.look_again();
        // One of its reminders may be the next the scheduling waits for.
        self.notice.changed();
        Ok(())
    }

    /// Create a task list, on the top level of its account.
    pub async fn create_task_list(&self, name: &str, account: &str) -> Result<TaskList> {
        if account == LOCAL_ID {
            let made = self.local.create_task_list(name, None, None, None, None)?;
            let event = SyncEvent::TaskListCreated(told(&made.id, &made));
            self.event_log.append(event);
            return Ok(made);
        }
        let ext = self.registry.task_adapter(account);
        let ext = ext.ok_or_else(|| account_not_routable(account))?;
        let made = ext.create_task_list(name, None).await?;
        // What is written there next finds its account without a read of the listing.
        self.registry.note_task_list_route(&made.id, account);
        let _ = self.cache.write_through_task_list(account, &made);
        Ok(made)
    }

    /// Put a list of the local store below `parent`, or on the top level. A list never
    /// goes below itself or one of its own.
    pub fn reparent_task_list(&self, id: &str, parent: Option<&str>) -> Result<()> {
        if self.account_of(ContainerKind::TaskList, id) != LOCAL_ID {
            return Err(Error::Unsupported(
                "a list of an account is put below another at its provider".into(),
            ));
        }
        let mut seen = HashSet::new();
        let mut above = parent.map(str::to_owned);
        while let Some(list) = above {
            if list == id {
                return Err(Error::InvalidInput(
                    "a task list cannot go below itself".into(),
                ));
            }
            let next = self.local.get_task_list_by_id(&list)?;
            above = next.and_then(|list| list.parent_id);
            if !seen.insert(list) {
                break;
            }
        }
        let before = self.local.get_task_list_by_id(id)?;
        let moved = self.local.reparent_task_list(id, parent)?;
        let change = change_of(ConflictKind::TaskList, id, before.as_ref(), &moved)?;
        self.event_log.append(SyncEvent::TaskListUpdated(change));
        Ok(())
    }

    /// Delete a task list, and its tasks with it.
    pub async fn delete_task_list(&self, id: &str) -> Result<()> {
        // Taken before: the deletion may make the registry forget the list.
        let account = self.account_of(ContainerKind::TaskList, id);
        if account == LOCAL_ID {
            self.local.delete_task_list(id)?;
            self.event_log
                .append(SyncEvent::TaskListDeleted(IdPayload { id: id.to_owned() }));
            self.notice.changed();
            return Ok(());
        }
        let below = self.lists_below(&account, id);
        let twin = self.twin(&account, ContainerKind::TaskList, id);
        self.tasks_of(&account, id)?.delete_task_list(id).await?;
        let gone: Vec<&str> = std::iter::once(id)
            .chain(below.iter().map(|list| &*list.id))
            .collect();
        let _ = self
            .cache
            .write_through_removal(&account, ContainerKind::TaskList, &gone);
        for id in gone {
            if let Err(err) = self.db.with_conn(|c| forget_list(c, id)) {
                tracing::warn!(%err, "the reminders of a deleted list stay");
            }
            self.notice.external_list_removed(id);
        }
        if let Some(calendar) = twin {
            let _ = self.cache.write_through_removal(&account, calendar, &[id]);
            self.notice.external_calendar_removed(id);
            self.tell_twin(&account, calendar);
        }
        self.notice.changed();
        Ok(())
    }

    /// The lists of `account` below its list `id`, as they are called here. Its provider
    /// deletes them with it; one of Aperio's own leaves its own on the top level.
    pub fn lists_below(&self, account: &str, id: &str) -> Vec<TaskList> {
        let mut rest = match account {
            LOCAL_ID => Vec::new(),
            _ => self.cache.read_task_lists(account).unwrap_or_default(),
        };
        apply_to_task_lists(&OverridesRepo::new(&self.db.shared()), &mut rest);
        let mut below: Vec<TaskList> = Vec::new();
        loop {
            let is_below = |list: &TaskList| {
                let above = list.parent_id.as_deref();
                above.is_some_and(|above| above == id || below.iter().any(|one| one.id == above))
            };
            let (more, others): (Vec<_>, Vec<_>) = rest.into_iter().partition(is_below);
            if more.is_empty() {
                return below;
            }
            below.extend(more);
            rest = others;
        }
    }

    /// What the container `id` is at `account` as well: a CalDAV collection can be a calendar
    /// and a task list. What is done with one is done with both.
    pub fn twin(&self, account: &str, kind: ContainerKind, id: &str) -> Option<ContainerKind> {
        let (other, at) = match kind {
            ContainerKind::Calendar => (
                ContainerKind::TaskList,
                self.registry.account_for_task_list(id),
            ),
            ContainerKind::TaskList => (
                ContainerKind::Calendar,
                self.registry.account_for_calendar(id),
            ),
            ContainerKind::ContactList => return None,
        };
        (at.as_deref() == Some(account)).then_some(other)
    }

    /// The containers of `kind` changed at `account` with one of another kind. Whoever did
    /// that reads only its own kind again, and the next pass finds nothing new.
    fn tell_twin(&self, account: &str, kind: ContainerKind) {
        self.observer.cache_updated(&CacheUpdatedPayload {
            scope: SyncScope::from(kind).as_str().to_owned(),
            account_id: account.to_owned(),
            container_id: String::new(),
        });
    }

    /// Create an address book of the local store.
    pub fn create_contact_list(
        &self,
        name: &str,
        colour: Option<ColorLabelId>,
    ) -> Result<ContactList> {
        let made = self.local.create_contact_list(name, None, colour)?;
        self.registry.note_contact_list_route(&made.id, LOCAL_ID);
        Ok(made)
    }

    /// Delete an address book of the local store, and its contacts with it.
    pub fn delete_contact_list(&self, id: &str) -> Result<()> {
        self.local.delete_contact_list(id)?;
        // Its birthdays go too.
        self.notice.contacts_changed();
        Ok(())
    }

    /// Rename a calendar, a task list or an address book. A calendar or list whose provider
    /// takes no names is called so on this device alone.
    pub async fn rename(&self, id: &str, kind: ContainerKind, name: &str) -> Result<Renamed> {
        let account = self.account_of(kind, id);
        if account == LOCAL_ID {
            if kind == ContainerKind::ContactList {
                self.local.rename_contact_list(id, name).await?;
            } else {
                self.change_local(id, kind, |container| match container {
                    Container::Calendar(calendar) => calendar.name = name.to_owned(),
                    Container::TaskList(list) => list.name = name.to_owned(),
                })?;
            }
            Ok(Renamed::Own)
        } else {
            let renamed = self.rename_at_the_provider(&account, id, kind, name).await;
            let shared = self.db.shared();
            let overrides = OverridesRepo::new(&shared);
            match renamed {
                Ok(()) => {}
                Err(Error::Unsupported(_)) if kind != ContainerKind::ContactList => {
                    overrides.set(id, kind, name)?;
                    return Ok(Renamed::OnThisDevice);
                }
                Err(err) => return Err(err),
            }
            // A name given on this device before would hide the new one.
            if let Err(err) = overrides.clear(id, kind) {
                tracing::warn!(?err, container = %id, "could not drop the name given on this device");
            }
            let _ = self.cache.write_through_name(&account, kind, id, name);
            if let Some(twin) = self.twin(&account, kind, id) {
                let _ = self.cache.write_through_name(&account, twin, id, name);
                self.tell_twin(&account, twin);
            }
            Ok(Renamed::AtTheProvider)
        }
    }

    /// Forget the name this device gave a calendar or a list: it is called as its provider
    /// calls it.
    pub fn forget_name(&self, id: &str, kind: ContainerKind) -> Result<()> {
        Ok(OverridesRepo::new(&self.db.shared()).clear(id, kind)?)
    }

    async fn rename_at_the_provider(
        &self,
        account: &str,
        id: &str,
        kind: ContainerKind,
        name: &str,
    ) -> Result<()> {
        match kind {
            ContainerKind::Calendar => {
                let ext = self.registry.calendar_adapter(account);
                let ext = ext.ok_or_else(|| calendar_not_routable(id))?;
                ext.rename_calendar(id, name).await
            }
            ContainerKind::TaskList => self.tasks_of(account, id)?.rename_task_list(id, name).await,
            ContainerKind::ContactList => {
                let ext = self.registry.contact_adapter(account);
                let ext = ext.ok_or_else(|| contact_list_not_routable(id))?;
                ext.rename_contact_list(id, name).await
            }
        }
    }

    /// Give a calendar, a task list or an address book a colour, or take it away. A
    /// calendar and a list of the local store carry it to the other devices; every other
    /// container has it on this device.
    pub fn set_colour(
        &self,
        id: &str,
        kind: ContainerKind,
        colour: Option<ColorLabelId>,
    ) -> Result<()> {
        let is_own = self.account_of(kind, id) == LOCAL_ID;
        if is_own && kind != ContainerKind::ContactList {
            return self.change_local(id, kind, |container| match container {
                Container::Calendar(calendar) => calendar.color_label = colour,
                Container::TaskList(list) => list.color_label = colour,
            });
        }
        if is_own {
            // The one it was created with would show through again.
            self.local.forget_contact_list_colour(id)?;
        }
        let shared = self.db.shared();
        let overrides = OverridesRepo::new(&shared);
        match colour {
            Some(label) => overrides.set_color_label(id, kind, &label.0)?,
            None => overrides.clear_color_label(id, kind)?,
        }
        Ok(())
    }

    /// Create a section of a list, behind the others where the list is local; a provider
    /// orders its own. Its colour is given afterwards ([`Self::set_section_colour`]).
    pub async fn create_section(&self, list_id: &str, name: &str) -> Result<Section> {
        let account = self.account_of(ContainerKind::TaskList, list_id);
        if account == LOCAL_ID {
            let there = self.local.list_sections_sync(list_id)?;
            let last = there.iter().map(|section| section.order).max();
            let position = last.map_or(0, |last| last + 1);
            let made = self.local.create_section(list_id, name, position, None)?;
            let event = SyncEvent::SectionCreated(told(&made.id, &made));
            self.event_log.append(event);
            return Ok(made);
        }
        let ext = self.tasks_of(&account, list_id)?;
        let made = ext.create_section(list_id, name).await?;
        self.keep_section(&account, list_id, &made);
        Ok(made)
    }

    /// Save a section. A provider is told its name; its colour is given on this device
    /// ([`Self::set_section_colour`]).
    pub async fn update_section(&self, section: Section) -> Result<Section> {
        let account = self.account_of(ContainerKind::TaskList, &section.list_id);
        if account == LOCAL_ID {
            let saved = self.local.update_section(section)?;
            let event = SyncEvent::SectionUpdated(told(&saved.id, &saved));
            self.event_log.append(event);
            return Ok(saved);
        }
        let ext = self.tasks_of(&account, &section.list_id)?;
        let saved = ext
            .update_section(&section.list_id, &section.id, &section.name)
            .await?;
        self.keep_section(&account, &section.list_id, &saved);
        Ok(saved)
    }

    /// Whether the provider of a list deletes the tasks of a section with it. Elsewhere they
    /// stay, in none.
    pub fn section_takes_its_tasks(&self, list_id: &str) -> bool {
        let account = self.account_of(ContainerKind::TaskList, list_id);
        account != LOCAL_ID
            && self
                .operations
                .task_capabilities(&account)
                .deletes_tasks_with_section
    }

    pub async fn delete_section(&self, list_id: &str, id: &str) -> Result<()> {
        let account = self.account_of(ContainerKind::TaskList, list_id);
        if account == LOCAL_ID {
            self.local.delete_section(id)?;
            self.event_log
                .append(SyncEvent::SectionDeleted(IdPayload { id: id.to_owned() }));
            return Ok(());
        }
        let ext = self.tasks_of(&account, list_id)?;
        ext.delete_section(list_id, id).await?;
        // Out of what the cache keeps too, so that a read the account gate holds cannot
        // bring it back.
        let takes_tasks = self.section_takes_its_tasks(list_id);
        let _ = self
            .cache
            .write_through_section_removal(&account, list_id, id, takes_tasks);
        if takes_tasks {
            // None of their reminders rings any more.
            self.notice.external_list_written(list_id);
            self.notice.changed();
        }
        Ok(())
    }

    /// [`Self::set_colour`] for a section of `list_id`.
    pub fn set_section_colour(
        &self,
        list_id: &str,
        id: &str,
        colour: Option<ColorLabelId>,
    ) -> Result<()> {
        if self.account_of(ContainerKind::TaskList, list_id) == LOCAL_ID {
            let section = self.local.get_section_by_id(id)?;
            let mut section =
                section.ok_or_else(|| Error::NotFound(format!("section '{id}' not found")))?;
            section.color_label = colour;
            let saved = self.local.update_section(section)?;
            self.event_log
                .append(SyncEvent::SectionUpdated(told(id, &saved)));
            return Ok(());
        }
        let shared = self.db.shared();
        let overrides = OverridesRepo::new(&shared);
        match colour {
            Some(label) => overrides.set_section_color_label(id, &label.0)?,
            None => overrides.clear_section_color_label(id)?,
        }
        Ok(())
    }

    /// The account a container belongs to; one the registry does not know is local.
    pub fn account_of(&self, kind: ContainerKind, id: &str) -> String {
        match kind {
            ContainerKind::Calendar => self.registry.account_for_calendar(id),
            ContainerKind::TaskList => self.registry.account_for_task_list(id),
            ContainerKind::ContactList => self.registry.account_for_contact_list(id),
        }
        .unwrap_or_else(|| LOCAL_ID.to_owned())
    }

    fn tasks_of(&self, account: &str, list_id: &str) -> Result<Arc<dyn TasksFeature>> {
        self.registry
            .task_adapter(account)
            .ok_or_else(|| task_list_not_routable(list_id))
    }

    /// Change a calendar or a task list of the local store, and tell the other devices.
    fn change_local(
        &self,
        id: &str,
        kind: ContainerKind,
        change: impl FnOnce(Container<'_>),
    ) -> Result<()> {
        let event = if kind == ContainerKind::Calendar {
            let before = self.local.get_calendar_by_id(id)?;
            let before = before.ok_or_else(|| calendar_not_routable(id))?;
            let mut calendar = before.clone();
            change(Container::Calendar(&mut calendar));
            let calendar = self.local.update_calendar(calendar)?;
            let change = change_of(ConflictKind::Calendar, id, Some(&before), &calendar)?;
            SyncEvent::CalendarUpdated(change)
        } else {
            let before = self.local.get_task_list_by_id(id)?;
            let before = before.ok_or_else(|| task_list_not_routable(id))?;
            let mut list = before.clone();
            change(Container::TaskList(&mut list));
            let list = self.local.update_task_list(list)?;
            SyncEvent::TaskListUpdated(change_of(ConflictKind::TaskList, id, Some(&before), &list)?)
        };
        self.event_log.append(event);
        Ok(())
    }

    /// Kept as written, so that a read the account gate holds shows the section too, also
    /// after a restart (decision 277).
    fn keep_section(&self, account: &str, list_id: &str, section: &Section) {
        let _ = self.cache.write_through_section(account, list_id, section);
    }
}

/// A container of the local store that the other devices have too.
enum Container<'a> {
    Calendar(&'a mut Calendar),
    TaskList(&'a mut TaskList),
}

#[cfg(test)]
#[path = "containers_tests.rs"]
pub(crate) mod tests;
