//! Task lists, their sections and tasks, and the search over everything.

use adapter_local::{SearchFilters, SearchResults};
use cal_core::earlier::Earlier;
use cal_core::operation::{Asked, SavedBy};
use cal_core::question::Step;
use cal_core::{CollationLanguage, ColorLabelId, Event, NewTask, Section, Task};
use host_core::builtin_adapters::task_capabilities_for_account;
use host_core::containers::NewTaskList;
use host_core::overrides::{ContainerKind, OverridesRepo};
use host_core::task_actions::{Said, TaskDone, TaskToChange};
use host_core::task_edit::{TaskEdit, TaskToCreate};
use host_core::task_family::{self, FamilyMove, TaskToCopy};
use host_core::task_status::{StatusChange, SubtaskToCreate, TaskToDelete};
use host_core::task_write::{self, TaskSave};
use host_core::wire::TaskListRow;
use plugin_core::FALLBACK_LANG;
use serde::Serialize;

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { TaskCalls, host;
    /// Every task list with its account and what can be done in it. Asked before
    /// any task or section is.
    Read list_task_lists() -> Vec<TaskListRow> =
        host.reads().task_lists(&host.plugin_manager).await;
    /// Create a task list, on this device where no account is named. `parent_id`
    /// counts at an account whose lists nest; one of this device is put below
    /// another with `reparent_task_list`.
    Send create_task_list(
        name: String,
        account_id: Option<String>,
        parent_id: Option<String>,
        embedded_in_calendar: Option<String>,
        color_label: Option<String>,
    ) -> TaskListRow =
        host.create_task_list(NewTaskList {
            name,
            account: account_id,
            parent: parent_id,
            embedded_in_calendar,
            colour: color_label.map(ColorLabelId),
        })
        .await;
    /// Put a list of this device below another one, or on the top level.
    Send reparent_task_list(id: String, parent_id: Option<String>) -> () =
        host.containers().reparent_task_list(&id, parent_id.as_deref());
    /// Delete a task list, and its tasks with it.
    Send delete_task_list(id: String) -> () = host.containers().delete_task_list(&id).await;

    /// The tasks of one list.
    Read get_tasks(list_id: String) -> Vec<Task> = host.reads().tasks(&list_id).await;
    /// One task of this device by its id.
    Read get_task_by_id(id: String) -> Option<Task> = host.adapter.get_task_by_id(&id);
    /// The subtasks a task takes along when it moves.
    Read task_family(id: String, list_id: String) -> Vec<Task> =
        task_family::task_family(&host.task_writes(), &list_id, &id).await;
    /// Create a task. `asked` is who asks for it, and as what. The task says so
    /// where its provider cannot take it now.
    Send create_task(list_id: String, task: NewTask, asked: Asked) -> Task =
        task_write::create_task(&host.task_writes(), &list_id, task, asked).await;
    /// Save a task. `before` is the task as it was shown when the change began,
    /// `by` who saves: where they hear nothing of it, a save that is turned away
    /// stays among the pending changes.
    Send update_task(task: Task, before: Task, by: SavedBy) -> Task =
        task_write::update_task(&host.task_writes(), TaskSave { task, before, may_wait: true, by })
            .await;
    /// Save a task as its editor has it, with everything that goes along.
    Send save_task(edit: TaskEdit, said: Said) -> Step<TaskDone> =
        Ok::<_, HostError>(host.task_actions().save(edit, &said).await);
    /// Create a task as its editor has it, with the subtasks entered there.
    Send create_task_with_subtasks(new: TaskToCreate, said: Said) -> Step<TaskDone> =
        Ok::<_, HostError>(host.task_actions().create(new, &said).await);
    /// Create a subtask, and have the tasks above it follow.
    Send create_subtask(subtask: SubtaskToCreate) -> TaskDone =
        Ok::<_, HostError>(host.task_actions().add_subtask(subtask).await);
    /// Change the status of a task, and its family's with it.
    Send change_task_status(change: StatusChange) -> TaskDone =
        Ok::<_, HostError>(host.task_actions().press(change).await);
    /// Plan a task, send it back to the backlog, or give it another priority.
    Send change_task(change: TaskToChange) -> TaskDone =
        Ok::<_, HostError>(host.task_actions().change(change).await);
    /// Delete a task, and have those above it follow.
    Send delete_task(deletion: TaskToDelete, said: Said) -> Step<TaskDone> =
        Ok::<_, HostError>(host.task_actions().remove(deletion, &said).await);
    /// Move a task to another list, with its subtasks.
    Send move_family(family: FamilyMove, said: Said) -> Step<TaskDone> =
        Ok::<_, HostError>(host.task_actions().move_to(family, &said).await);
    /// Copy a task: into another list with its subtasks, or beside itself.
    Send copy_task(copy: TaskToCopy, said: Said) -> Step<TaskDone> =
        Ok::<_, HostError>(host.task_actions().copy(copy, &said).await);

    /// The sections of one list, by name, as they are stored on this device. The
    /// provider is asked only for a list that was never read.
    Lookup list_sections(list_id: String, language: String) -> ListedSections =
        Ok::<_, HostError>(host.listed_sections(&list_id, &language).await);
    /// Create a section. `position` and `color_label` count in a list of this
    /// device; a provider is told the name alone.
    Send create_section(
        list_id: String,
        name: String,
        position: u32,
        color_label: Option<String>,
    ) -> Section =
        host.containers()
            .create_section(&list_id, &name, position, color_label.map(ColorLabelId))
            .await;
    Send update_section(section: Section) -> Section =
        host.containers().update_section(section).await;
    /// Delete a section; its tasks stay, in none.
    Send delete_section(id: String, list_id: String) -> () =
        host.containers().delete_section(&list_id, &id).await;
    /// Give a section a colour, or take it away.
    Write set_section_color(
        section_id: String,
        list_id: String,
        color_label_id: Option<String>,
    ) -> () =
        host.containers()
            .set_section_colour(&list_id, &section_id, color_label_id.map(ColorLabelId));

    /// Rename a calendar, a task list or an address book. One whose provider
    /// takes no name is called so on this device.
    Send rename_container(
        container_id: String,
        kind: ContainerKind,
        name: String,
    ) -> RenameOutcome =
        host.containers()
            .rename(&container_id, kind, &name)
            .await
            .map(|synced_to_source| RenameOutcome { synced_to_source });
    /// Forget the name this device gave it: from then on it is called as its
    /// provider calls it.
    Write clear_container_name_override(container_id: String, kind: ContainerKind) -> () =
        OverridesRepo::new(&host.db.shared()).clear(&container_id, kind);
    /// Give a calendar, a task list or an address book a colour, or take it away.
    Write set_container_color_label(
        container_id: String,
        kind: ContainerKind,
        color_label_id: Option<String>,
    ) -> () =
        host.containers().set_colour(&container_id, kind, color_label_id.map(ColorLabelId));

    /// The events and tasks of every account that match.
    Read search(query: String, filters: Option<SearchFilters>) -> SearchResults =
        host.reads().search(&query, &filters.unwrap_or_default());
    /// The earlier events to offer while `title` is typed, the best first. One of them
    /// fills the editor.
    Read earlier_events(title: String, lang: Option<String>) -> Vec<Earlier<Event>> = {
        let lang = lang.as_deref().unwrap_or(FALLBACK_LANG);
        host.reads().earlier_events(&host.plugin_manager, &title, lang).await
    };
    /// The same of tasks.
    Read earlier_tasks(title: String) -> Vec<Earlier<Task>> =
        host.reads().earlier_tasks(&host.plugin_manager, &title).await;
}

/// What became of a new name.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RenameOutcome {
    /// Whether the provider took it. Otherwise it counts on this device alone.
    pub synced_to_source: bool,
}

/// The sections of a list.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ListedSections {
    /// By name. Where the list is `unread`, only those written here.
    pub sections: Vec<Section>,
    /// Why the list was never read, and cannot be now.
    pub unread: Option<HostError>,
}

impl Host {
    async fn listed_sections(&self, list_id: &str, language: &str) -> ListedSections {
        let language = CollationLanguage::from_tag(language);
        let (sections, unread) = self.reads().listed_sections(list_id, language).await;
        ListedSections {
            sections,
            unread: unread.map(HostError::from),
        }
    }

    async fn create_task_list(&self, new: NewTaskList) -> HostResult<TaskListRow> {
        let account = new.account.clone();
        let list = self.containers().create_task_list(new).await?;
        let account = account.unwrap_or_else(|| host_core::registry::LOCAL_ID.to_string());
        let shared = self.db.shared();
        let kinds = host_core::accounts::AccountsRepo::new(&shared)
            .list()
            .unwrap_or_default()
            .into_iter()
            .map(|a| (a.id, a.adapter_kind))
            .collect();
        Ok(TaskListRow {
            inner: list,
            task_capabilities: task_capabilities_for_account(
                &self.plugin_manager,
                &account,
                &kinds,
            ),
            account_id: account,
        })
    }
}
