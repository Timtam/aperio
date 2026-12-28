//! Task list and task commands.

use adapter_local::LocalAdapter;
use cal_core::operation::SavedBy;
use cal_core::{
    ColorLabelId, MemberRight, NewTask, Section, Task, TaskListShare, TaskUser, TasksFeature,
};
use serde::Deserialize;
use std::sync::Arc;
use tauri::{AppHandle, State};

use host_core::builtin_adapters::task_capabilities_for_account;
use host_core::containers::NewTaskList;
use host_core::task_edit::{self, TaskEdit, TaskSaved, TaskToCreate};
use host_core::task_family::{self, FamilyMove, FamilyThere, TaskToCopy};
use host_core::task_status::{
    self, StatusChange, StatusChanged, SubtaskCreated, SubtaskToCreate, TaskDeleted, TaskToDelete,
};
use host_core::task_write::{self, TaskSave};
use plugin_core::PluginManager;
// The row shape is declared once, in host-core, so the desktop and the mobile
// bridge cannot answer with different fields — see `host_core::wire`.
use host_core::wire::TaskListRow;

use super::cache_swr;
use super::reads::read_host;
use super::writes::{containers, task_writes};
use super::{CommandError, CommandResult};
use crate::accounts::{AccountsRepo, AdapterKind};
use crate::cache::{own_person, CacheStore, Lookup};
use crate::db::DbHandle;
use crate::overrides::{apply_color_to_sections, OverridesRepo};
use crate::registry::{AdapterRegistry, LOCAL_ID};

#[derive(Debug, Deserialize)]
pub struct CreateTaskListRequest {
    pub name: String,
    /// Which account to create the list in. `None` / `"local"` ⇒ the
    /// local SQLite store; otherwise routed to that account's adapter
    /// (gated UI-side on its `create_lists` capability).
    #[serde(default)]
    pub account_id: Option<String>,
    /// Optional parent list for nesting (Vikunja / Todoist). Ignored by
    /// flat backends and the local create path.
    #[serde(default)]
    pub parent_id: Option<String>,
    /// Local-only: embed the list in a calendar (CalDAV-VTODO style).
    pub embedded_in_calendar: Option<String>,
    /// Local-only: bind the new list's color to this color-label id.
    /// External providers don't carry a color at create; their binding
    /// is set afterwards via the color override.
    #[serde(default)]
    pub color_label: Option<String>,
}

/// Every task list with its account and what it keeps
/// (`host_core::reads::ReadHost::task_lists`, the phone's `task_lists_json`).
#[tauri::command]
pub async fn list_task_lists(
    app: AppHandle,
    plugin_manager: State<'_, Arc<PluginManager>>,
) -> CommandResult<Vec<TaskListRow>> {
    Ok(read_host(&app).task_lists(&plugin_manager).await?)
}

#[tauri::command]
pub async fn create_task_list(
    app: AppHandle,
    plugin_manager: State<'_, Arc<PluginManager>>,
    db: State<'_, DbHandle>,
    request: CreateTaskListRequest,
) -> CommandResult<TaskListRow> {
    let account = request.account_id.unwrap_or_else(|| LOCAL_ID.to_string());
    let new = NewTaskList {
        name: request.name,
        account: Some(account.clone()),
        parent: request.parent_id,
        embedded_in_calendar: request.embedded_in_calendar,
        colour: request.color_label.map(ColorLabelId),
    };
    let list = containers(&app).create_task_list(new).await?;
    let shared = db.shared();
    let account_kinds: std::collections::HashMap<String, AdapterKind> = AccountsRepo::new(&shared)
        .list()
        .map(|accounts| {
            accounts
                .into_iter()
                .map(|a| (a.id, a.adapter_kind))
                .collect()
        })
        .unwrap_or_default();
    Ok(TaskListRow {
        inner: list,
        task_capabilities: task_capabilities_for_account(&plugin_manager, &account, &account_kinds),
        account_id: account,
    })
}

#[tauri::command]
pub async fn delete_task_list(app: AppHandle, id: String) -> CommandResult<()> {
    Ok(containers(&app).delete_task_list(&id).await?)
}

#[derive(Debug, Deserialize)]
pub struct ReparentTaskListRequest {
    pub id: String,
    /// New parent list id, or `None` to promote to top level.
    pub parent_id: Option<String>,
}

/// Put a local task list below another one, or on the top level
/// (`host_core::containers`). Answers with nothing: the callers read the lists again.
#[tauri::command]
pub async fn reparent_task_list(
    app: AppHandle,
    request: ReparentTaskListRequest,
) -> CommandResult<()> {
    Ok(containers(&app).reparent_task_list(&request.id, request.parent_id.as_deref())?)
}

/// The tasks of one list (`host_core::reads::ReadHost::tasks`, the phone's
/// `tasks_json`).
#[tauri::command]
pub async fn get_tasks(app: AppHandle, list_id: String) -> CommandResult<Vec<Task>> {
    Ok(read_host(&app).tasks(&list_id).await?)
}

/// List the sections (Vikunja buckets / Todoist sections) of one
/// list. Routes by the list's owning account exactly like
/// `get_tasks`: local lists hit the SQLite store, external lists hit
/// the provider adapter and keep its answer in the cache. Section-less
/// backends return an empty list via the `TasksFeature::list_sections`
/// default (the frontend does not ask for their lists). While a wait the
/// provider named holds the list's account, an external list serves what
/// the cache keeps and asks nothing (G1, `sections_unless_held`); `fresh`,
/// the read after a section write at the provider, asks anyway (G2).
#[tauri::command]
pub async fn get_sections(
    adapter: State<'_, LocalAdapter>,
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    db: State<'_, DbHandle>,
    list_id: String,
    fresh: Option<bool>,
) -> CommandResult<Vec<Section>> {
    let account = registry
        .account_for_task_list(&list_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        // Local sections carry their colour binding on the row already.
        return Ok(adapter.list_sections(&list_id).await?);
    }
    let Some(ext) = registry.task_adapter(&account) else {
        return Err(CommandError::from(
            host_core::registry::task_list_not_routable(&list_id),
        ));
    };
    let mut sections = cache_swr::sections_unless_held(
        &cache,
        ext.as_ref(),
        &account,
        &list_id,
        fresh.unwrap_or(false),
    )
    .await?;
    // External sections carry no provider colour — stamp the local
    // override onto `color_label` so the cascade resolves uniformly.
    let shared = db.shared();
    apply_color_to_sections(&OverridesRepo::new(&shared), &mut sections);
    Ok(sections)
}

/// The users who can be ASSIGNED a task in `list_id` — the list's
/// collaborator pool (DESIGN §9.7), feeding the assignee picker. Local
/// lists have no members (returns empty); external lists hit the
/// provider adapter (Vikunja `users/search`, …), whose failure is passed
/// on. A list no account routes is an error too, like `list_sections`:
/// an empty list would make the editor say nobody can be assigned
/// (decision 130), which the host does not know.
#[tauri::command]
pub async fn task_list_members(
    registry: State<'_, Arc<AdapterRegistry>>,
    list_id: String,
) -> CommandResult<Vec<TaskUser>> {
    let account = registry
        .account_for_task_list(&list_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return Ok(Vec::new());
    }
    let Some(ext) = registry.task_adapter(&account) else {
        return Err(CommandError::from(
            host_core::registry::task_list_not_routable(&list_id),
        ));
    };
    Ok(ext.list_task_list_members(&list_id).await?)
}

/// The connected account's own identity ("me") for the account that
/// owns `list_id`, used to mark "assigned to me" in the UI. Local lists
/// (and providers without a user concept) return `None`. A held account
/// answers the person noted last; where none is known, what the user
/// `opened` or pressed (the task editor, a status change while self-assign is
/// on) asks and every
/// other read answers the wait (G1, G14); a
/// lookup that fails answers what was noted (`host_core::cache::own_person`,
/// `Lookup::for_task_user`, stage 1b-1b-5a).
#[tauri::command]
pub async fn task_current_user(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    list_id: String,
    opened: bool,
) -> CommandResult<Option<TaskUser>> {
    let account = registry
        .account_for_task_list(&list_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return Ok(None);
    }
    let Some(ext) = registry.task_adapter(&account) else {
        return Ok(None);
    };
    Ok(own_person(
        &cache,
        ext.as_ref(),
        &account,
        Lookup::for_task_user(opened),
    )
    .await?)
}

/// The editable membership/shares of `list_id` (DESIGN §9.7), driving
/// the members dialog. Local / non-manageable backends return empty.
#[tauri::command]
pub async fn task_list_shares(
    registry: State<'_, Arc<AdapterRegistry>>,
    list_id: String,
) -> CommandResult<Vec<TaskListShare>> {
    let account = registry
        .account_for_task_list(&list_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return Ok(Vec::new());
    }
    let Some(ext) = registry.task_adapter(&account) else {
        return Ok(Vec::new());
    };
    Ok(ext.list_task_list_shares(&list_id).await?)
}

/// Search the owning account's user directory for people to add to
/// `list_id` (Vikunja). Empty for backends without a directory.
#[tauri::command]
pub async fn task_search_users(
    registry: State<'_, Arc<AdapterRegistry>>,
    list_id: String,
    query: String,
) -> CommandResult<Vec<TaskUser>> {
    let account = registry
        .account_for_task_list(&list_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return Ok(Vec::new());
    }
    let Some(ext) = registry.task_adapter(&account) else {
        return Ok(Vec::new());
    };
    Ok(ext.search_users(&query).await?)
}

fn route_task_list(
    registry: &AdapterRegistry,
    list_id: &str,
) -> CommandResult<Arc<dyn TasksFeature>> {
    let account = registry
        .account_for_task_list(list_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    registry
        .task_adapter(&account)
        .ok_or_else(|| CommandError::from(host_core::registry::task_list_not_routable(list_id)))
}

/// Add/invite a member to `list_id` (Vikunja username; Todoist email).
#[tauri::command]
pub async fn task_add_member(
    registry: State<'_, Arc<AdapterRegistry>>,
    list_id: String,
    member_ref: String,
    right: Option<MemberRight>,
) -> CommandResult<()> {
    let ext = route_task_list(&registry, &list_id)?;
    Ok(ext
        .add_task_list_member(&list_id, &member_ref, right)
        .await?)
}

/// Remove a member from `list_id`.
#[tauri::command]
pub async fn task_remove_member(
    registry: State<'_, Arc<AdapterRegistry>>,
    list_id: String,
    member_ref: String,
) -> CommandResult<()> {
    let ext = route_task_list(&registry, &list_id)?;
    Ok(ext.remove_task_list_member(&list_id, &member_ref).await?)
}

/// Change a member's right (Vikunja).
#[tauri::command]
pub async fn task_set_member_right(
    registry: State<'_, Arc<AdapterRegistry>>,
    list_id: String,
    member_ref: String,
    right: MemberRight,
) -> CommandResult<()> {
    let ext = route_task_list(&registry, &list_id)?;
    Ok(ext
        .set_task_list_member_right(&list_id, &member_ref, right)
        .await?)
}

#[derive(Debug, Deserialize)]
pub struct CreateTaskRequest {
    pub list_id: String,
    #[serde(flatten)]
    pub task: NewTask,
}

#[tauri::command]
pub async fn get_task_by_id(
    adapter: State<'_, LocalAdapter>,
    id: String,
) -> CommandResult<Option<Task>> {
    Ok(adapter.get_task_by_id(&id)?)
}

/// Create a task: the one write path both hosts share
/// (`host_core::task_write::create_task`, the phone's `create_task_json`). It says
/// so (`pending`) where the provider cannot take it now. `by` as for [`update_task`].
#[tauri::command]
pub async fn create_task(
    app: AppHandle,
    request: CreateTaskRequest,
    by: SavedBy,
) -> CommandResult<Task> {
    let CreateTaskRequest { list_id, task } = request;
    Ok(task_write::create_task(&task_writes(&app), &list_id, task, by.into()).await?)
}

/// Save an edited task: the one write path both hosts share
/// (`host_core::task_write::update_task`). `before` is the task
/// as it was shown when the edit began. The task that comes back says
/// so (`pending`) where the provider cannot take it now. Where `by` hears nothing of
/// it, one that is turned away stays in the list of the pending changes.
#[tauri::command]
pub async fn update_task(
    app: AppHandle,
    task: Task,
    before: Task,
    by: SavedBy,
) -> CommandResult<Task> {
    let host = task_writes(&app);
    let save = TaskSave {
        task,
        before,
        may_wait: true,
        by,
    };
    Ok(task_write::update_task(&host, save).await?)
}

/// Delete a task, and have those above it follow
/// (`host_core::task_status::delete_task`).
#[tauri::command]
pub async fn delete_task(app: AppHandle, deletion: TaskToDelete) -> CommandResult<TaskDeleted> {
    Ok(task_status::delete_task(&task_writes(&app), deletion).await?)
}

/// The subtasks a task of the list `list_id` takes along when it moves
/// (`host_core::task_family::task_family`).
#[tauri::command]
pub async fn task_family(app: AppHandle, id: String, list_id: String) -> CommandResult<Vec<Task>> {
    Ok(task_family::task_family(&task_writes(&app), &list_id, &id).await?)
}

/// Move a task with its subtasks to another list
/// (`host_core::task_family::move_family`).
#[tauri::command]
pub async fn move_family(app: AppHandle, family: FamilyMove) -> CommandResult<FamilyThere> {
    Ok(task_family::move_family(&task_writes(&app), family).await?)
}

/// Copy a task: into another list with its subtasks, or beside itself
/// (`host_core::task_family::copy_task`).
#[tauri::command]
pub async fn copy_task(app: AppHandle, copy: TaskToCopy) -> CommandResult<FamilyThere> {
    Ok(task_family::copy_task(&task_writes(&app), copy).await?)
}

/// Change the status of a task and its family's with it
/// (`host_core::task_status::change_status`).
#[tauri::command]
pub async fn change_task_status(
    app: AppHandle,
    change: StatusChange,
) -> CommandResult<StatusChanged> {
    Ok(task_status::change_status(&task_writes(&app), change).await?)
}

/// Create a subtask, and have the tasks above it follow
/// (`host_core::task_status::create_subtask`).
#[tauri::command]
pub async fn create_subtask(
    app: AppHandle,
    subtask: SubtaskToCreate,
) -> CommandResult<SubtaskCreated> {
    Ok(task_status::create_subtask(&task_writes(&app), subtask).await?)
}

/// Save a task as its editor has it, with everything that goes along
/// (`host_core::task_edit::save_task`).
#[tauri::command]
pub async fn save_task(app: AppHandle, edit: TaskEdit) -> CommandResult<TaskSaved> {
    Ok(task_edit::save_task(&task_writes(&app), edit).await?)
}

/// Create a task as its editor has it, with the subtasks entered there
/// (`host_core::task_edit::create_with_subtasks`).
#[tauri::command]
pub async fn create_task_with_subtasks(
    app: AppHandle,
    new: TaskToCreate,
) -> CommandResult<TaskSaved> {
    Ok(task_edit::create_with_subtasks(&task_writes(&app), new).await?)
}

// ── Section commands ────────────────────────────────────────────────
//
// Sections are an Aperio-managed concept on LOCAL lists: the user creates
// and reorders them, and they propagate cross-device via the `section.*`
// event log. EXTERNAL-provider sections (Vikunja kanban buckets, Todoist
// sections) are managed at the source — these commands route the mutation
// to the provider adapter (no event log; the provider owns its own sync),
// gated UI-side on the `manageable_sections` capability. A section's COLOR
// is never sent to the provider; it's a local override (`set_section_color`).

#[derive(Debug, Deserialize)]
pub struct CreateSectionRequest {
    pub list_id: String,
    pub name: String,
    /// Display order; defaults to 0 (the frontend appends with the
    /// current section count to keep new sections at the bottom).
    /// Local lists only — external providers order their own sections.
    #[serde(default)]
    pub position: u32,
    /// Optional colour-label binding for the new section — cascades to
    /// the section's colourless tasks. `None` ⇒ no colour. Local lists
    /// only; on external lists the colour is set via `set_section_color`.
    #[serde(default)]
    pub color_label: Option<String>,
}

#[tauri::command]
pub async fn create_section(
    app: AppHandle,
    request: CreateSectionRequest,
) -> CommandResult<Section> {
    let colour = request.color_label.map(ColorLabelId);
    let containers = containers(&app);
    Ok(containers
        .create_section(&request.list_id, &request.name, request.position, colour)
        .await?)
}

#[tauri::command]
pub async fn update_section(app: AppHandle, section: Section) -> CommandResult<Section> {
    Ok(containers(&app).update_section(section).await?)
}

#[tauri::command]
pub async fn delete_section(app: AppHandle, id: String, list_id: String) -> CommandResult<()> {
    Ok(containers(&app).delete_section(&list_id, &id).await?)
}
