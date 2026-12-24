//! Todoist tasks adapter — Phase 6h.
//!
//! Todoist is a hosted SaaS task manager with a REST API. The
//! adapter serves only tasks and authenticates with
//! a personal API token the user mints in Todoist's UI under
//! Settings → Integrations → Developer. No OAuth dance: Todoist's
//! personal tokens are long-lived until revoked, exactly the shape
//! the keychain's `SecretSlot::ApiToken` was reserved for.
//!
//! Unlike Vikunja (self-hosted, server URL is user-supplied), the
//! Todoist API base URL is fixed (`https://api.todoist.com/rest/v2`)
//! — the plugin's config carries no URL, only the API token.
//!
//! Scope of Phase 6h.1:
//!
//!   - List the user's projects as Aperio task lists (with named-
//!     palette colour mapped to hex)
//!   - Read active tasks per project
//!   - Create / update / delete tasks
//!   - Rename a project
//!
//! See `tasks.rs` for the mapping decisions (status via `/close` +
//! `/reopen`, priority inversion, due / deadline fields, named
//! colours) and the list of fields not yet round-tripped
//! (recurrence, reminders, labels, cross-project moves).

pub mod api;
pub mod error;
pub mod tasks;

use std::time::Duration;

use async_trait::async_trait;
use cal_core::{
    Error as CoreError, MemberRight, NewTask, Result as CoreResult, Section, Task, TaskList,
    TaskListShare, TaskUser, TasksFeature,
};
use tokio::sync::Mutex;

pub use api::TodoistClient;
pub use error::{TodoistError, TodoistResult};

#[derive(Debug)]
pub struct TodoistAdapter {
    client: TodoistClient,
    /// 5-minute listing-cache, same shape as the other adapters.
    task_lists_cache: Mutex<Option<(Vec<TaskList>, chrono::DateTime<chrono::Utc>)>>,
    listing_ttl: chrono::Duration,
}

impl TodoistAdapter {
    /// Build the adapter against the production Todoist API.
    /// `token` is the API token from the user's developer settings.
    pub fn new(token: String) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("reqwest client");
        Self {
            client: TodoistClient::new(token, http),
            task_lists_cache: Mutex::new(None),
            listing_ttl: chrono::Duration::minutes(5),
        }
    }

    async fn cached_task_lists(&self) -> Option<Vec<TaskList>> {
        let guard = self.task_lists_cache.lock().await;
        let (items, ts) = guard.as_ref()?;
        let age = chrono::Utc::now().signed_duration_since(*ts);
        if age >= chrono::Duration::zero() && age < self.listing_ttl {
            Some(items.clone())
        } else {
            None
        }
    }
}

#[async_trait]
impl TasksFeature for TodoistAdapter {
    async fn list_task_lists(&self) -> CoreResult<Vec<TaskList>> {
        if let Some(cached) = self.cached_task_lists().await {
            return Ok(cached);
        }
        let fresh = tasks::list_task_lists(&self.client)
            .await
            .map_err(to_core_error)?;
        *self.task_lists_cache.lock().await = Some((fresh.clone(), chrono::Utc::now()));
        Ok(fresh)
    }

    async fn get_tasks(&self, list_id: &str) -> CoreResult<Vec<Task>> {
        tasks::get_tasks(&self.client, list_id)
            .await
            .map_err(to_core_error)
    }

    async fn list_sections(&self, list_id: &str) -> CoreResult<Vec<Section>> {
        tasks::list_sections(&self.client, list_id)
            .await
            .map_err(to_core_error)
    }

    /// The project's collaborators — the assignee pool for the picker.
    /// `current_user` stays trait-defaulted (`None`): Todoist's REST v2
    /// has no `/user` endpoint, so "assigned to me" highlighting is a
    /// Sync-API follow-up (DESIGN §9.7).
    async fn list_task_list_members(&self, list_id: &str) -> CoreResult<Vec<TaskUser>> {
        tasks::list_task_list_members(&self.client, list_id)
            .await
            .map_err(to_core_error)
    }

    /// Project shares incl. pending invites (Sync API). `search_users`
    /// and `set_task_list_member_right` stay trait-defaulted: Todoist
    /// has no user directory (members are invited by raw email) and no
    /// per-share roles.
    async fn list_task_list_shares(&self, list_id: &str) -> CoreResult<Vec<TaskListShare>> {
        tasks::list_task_list_shares(&self.client, list_id)
            .await
            .map_err(to_core_error)
    }

    /// Invite a member by email (Sync `share_project`). `right` is
    /// ignored — Todoist has no roles.
    async fn add_task_list_member(
        &self,
        list_id: &str,
        member_ref: &str,
        _right: Option<MemberRight>,
    ) -> CoreResult<()> {
        tasks::add_task_list_member(&self.client, list_id, member_ref)
            .await
            .map_err(to_write_error)
    }

    /// Revoke a member / cancel a pending invite (Sync
    /// `delete_collaborator`). `member_ref` is the member's email.
    async fn remove_task_list_member(&self, list_id: &str, member_ref: &str) -> CoreResult<()> {
        tasks::remove_task_list_member(&self.client, list_id, member_ref)
            .await
            .map_err(to_write_error)
    }

    async fn create_task(&self, list_id: &str, task: NewTask) -> CoreResult<Task> {
        tasks::create_task(&self.client, list_id, task)
            .await
            .map_err(to_write_error)
    }

    async fn update_task(&self, task: Task) -> CoreResult<Task> {
        tasks::update_task(&self.client, &task)
            .await
            .map_err(to_write_error)
    }

    async fn delete_task(&self, task_id: &str) -> CoreResult<()> {
        tasks::delete_task(&self.client, task_id)
            .await
            .map_err(to_write_error)
    }

    async fn rename_task_list(&self, list_id: &str, new_name: &str) -> CoreResult<()> {
        tasks::rename_task_list(&self.client, list_id, new_name)
            .await
            .map_err(to_write_error)?;
        *self.task_lists_cache.lock().await = None;
        Ok(())
    }

    async fn create_task_list(&self, name: &str, parent_id: Option<&str>) -> CoreResult<TaskList> {
        let created = tasks::create_task_list(&self.client, name, parent_id)
            .await
            .map_err(to_write_error)?;
        *self.task_lists_cache.lock().await = None;
        Ok(created)
    }

    async fn delete_task_list(&self, list_id: &str) -> CoreResult<()> {
        tasks::delete_task_list(&self.client, list_id)
            .await
            .map_err(to_write_error)?;
        *self.task_lists_cache.lock().await = None;
        Ok(())
    }

    async fn create_section(&self, list_id: &str, name: &str) -> CoreResult<Section> {
        tasks::create_section(&self.client, list_id, name)
            .await
            .map_err(to_write_error)
    }

    async fn update_section(
        &self,
        list_id: &str,
        section_id: &str,
        new_name: &str,
    ) -> CoreResult<Section> {
        tasks::update_section(&self.client, list_id, section_id, new_name)
            .await
            .map_err(to_write_error)
    }

    async fn delete_section(&self, _list_id: &str, section_id: &str) -> CoreResult<()> {
        tasks::delete_section(&self.client, section_id)
            .await
            .map_err(to_write_error)
    }
}

/// [`to_core_error`] for a write. A status with which Todoist turned the write
/// down whole is its refusal, with its reason ([`CoreError::turned_down`]): no
/// rights (403) is no sign-in that failed.
pub(crate) fn to_write_error(err: TodoistError) -> CoreError {
    if let TodoistError::Http { status, message } = &err {
        if let Some(refused) = CoreError::turned_down(*status, message) {
            tracing::warn!(status, %message, "Todoist refused the write");
            return refused;
        }
    }
    to_core_error(err)
}

/// The core's error for a read's failure, and for a write's that Todoist did
/// not turn down whole ([`to_write_error`]).
pub(crate) fn to_core_error(err: TodoistError) -> CoreError {
    use TodoistError::*;
    match err {
        // Throttling: nothing was done, try later (decision 270), with the
        // wait Todoist named (§9.4.5a).
        Busy { retry_after } => {
            tracing::debug!(?retry_after, "todoist is busy");
            CoreError::provider_busy_waiting(
                cal_core::BusyDetail::TooManyRequests,
                cal_core::BusyReach::Account,
                retry_after,
            )
        }
        Network(m) => CoreError::Network(m),
        Unreached(m) => CoreError::unreached(m),
        // A later step failed after an earlier one landed (decision 277):
        // never a refusal, by the core's rule.
        PartlySaved { step, cause } => {
            tracing::debug!(step, %cause, "todoist saved the change in part");
            to_write_error(*cause).after_landed(step)
        }
        Http { status, message } => match status {
            401 | 403 => CoreError::Authentication(message),
            404 => CoreError::NotFound(message),
            409 | 412 => CoreError::Conflict(message),
            _ => CoreError::Protocol(format!("Todoist HTTP {status}: {message}")),
        },
        Protocol(m) => CoreError::Protocol(m),
        Config(m) => CoreError::InvalidInput(m),
    }
}
