//! Vikunja Tasks API mapping.
//!
//! Vikunja's data model (since the 2023 schema cleanup):
//!
//!   - **Projects** play the role of Aperio's `TaskList`. Every task
//!     belongs to exactly one project. Projects nest via
//!     `parent_project_id` (the old namespace concept is gone, but
//!     project-under-project nesting replaced it) — we surface that as
//!     `TaskList.parent_id` so the sidebar renders the tree. Projects
//!     carry a `hex_color` which we expose via `TaskList.color`.
//!   - **Buckets** are a project's kanban columns. We map them to
//!     Aperio `Section`s (`list_sections`) and a task's `bucket_id` to
//!     `Task.section_id`. Buckets live on a per-project kanban *view*
//!     in current Vikunja; the lookup degrades to "no sections" on
//!     servers that don't expose the view/bucket endpoints.
//!   - **Tasks** are the data items. Two independent date slots —
//!     `start_date` and `due_date` — map cleanly onto Aperio's
//!     `scheduled_*` / `deadline_*` pair (DESIGN.md §9.7 documents
//!     the alignment).
//!   - **Subtasks** in Vikunja are not a `parent_id` field but a
//!     symmetric `related_tasks` relation with kind `parenttask` /
//!     `subtask`. The adapter maps them both ways: on READ the child's
//!     `related_tasks.parenttask[0]` becomes `Task.parent_id`; on
//!     create/update the relation is set/removed via the dedicated
//!     `PUT/DELETE /tasks/{id}/relations…` endpoints (a separate call —
//!     the task body has no parent field). Vikunja mirrors the inverse
//!     `subtask` entry on the parent automatically.
//!
//! Status mapping (DESIGN.md §9.7):
//!
//!   - Aperio Open        → Vikunja `done = false`, `percent_done = 0`
//!   - Aperio InProgress  → Vikunja `done = false`, `percent_done = 0.5`
//!     — Vikunja has no boolean in-progress state, so it rides
//!     `percent_done`; on read, a not-done task with any progress is
//!     InProgress (so a task nudged to e.g. 50% in Vikunja's own UI
//!     round-trips as InProgress too)
//!   - Aperio Completed          → Vikunja `done = true` (Vikunja
//!     also sets `done_at` + `percent_done = 1` on the server clock)
//!   - Aperio Cancelled          → Vikunja `done = false`, `percent_done = 0`
//!     (Vikunja has no equivalent; the cancelled marker only exists locally)
//!
//! Date semantics:
//!
//!   - Vikunja uses RFC 3339 timestamps with a fixed sentinel of
//!     `"0001-01-01T00:00:00Z"` to mean "no date". We treat any
//!     timestamp before the year 1900 as "unset" on the way in and
//!     emit the sentinel on the way out when a slot is empty.
//!   - `start_date` / `due_date` carry meaningful times in Vikunja's
//!     own UI. We round-trip the local components (date + time) as
//!     UTC-tagged datetimes — same trade-off Outlook makes for
//!     tasks (sharing a task across timezones loses the original
//!     local interpretation, but the round-trip with the SAME user
//!     stays stable).
//!
//! Recurrence maps the shapes Vikunja can store: daily / weekly become a
//! `repeat_after` seconds period (mode 0) and monthly uses Vikunja's
//! monthly mode (mode 1). Yearly, a weekday picker, an explicit
//! day-of-month and the COUNT / UNTIL end modes have no Vikunja
//! equivalent — the adapter declares a restricted `recurrence`
//! capability so the task editor greys those out, and any such rule
//! arriving from elsewhere is dropped with a `tracing::warn` rather than
//! approximated. See `recurrence_from_vikunja` / `recurrence_to_vikunja`.
//!
//! Out of scope for Phase 6g.1 (logged with `tracing::warn` on
//! write so we know the field is being dropped):
//!
//!   - Reminders (Vikunja's `reminders[]` is rich enough — relative
//!     periods, multiple reminders — but Aperio's per-task reminder
//!     edit UI doesn't surface a multi-row editor for it yet).
//!   - Labels (the field is there in `Task`, but Aperio's
//!     ColorLabel system is local-only at the moment).

use cal_core::{
    MemberRight, MovedFrom, NewTask, RecurrenceFrequency, Section, Task, TaskList, TaskListShare,
    TaskPart, TaskPriority, TaskRecurrence, TaskStatus, TaskUser,
};
use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::api::VikunjaClient;
use crate::error::{VikunjaError, VikunjaResult};

// ── Public adapter-side surface ────────────────────────────────────────

/// `GET /projects`. Vikunja lists every project the authenticated
/// user has read access to, including shared ones. The response is
/// paginated via `?page=` + the `X-Pagination-Total-Pages` header;
/// we walk every page so the sidebar sees the full list.
pub async fn list_task_lists(client: &VikunjaClient) -> VikunjaResult<Vec<TaskList>> {
    let mut out = Vec::new();
    let mut page: u32 = 1;
    loop {
        let path = format!("/projects?page={page}&per_page=50");
        // v1: a bare array (short page = last page). v2: the envelope, whose
        // total_pages is the authoritative stop.
        let (entries, total_pages) = client.get_page::<ProjectEntry>(&path).await?;
        if entries.is_empty() {
            break;
        }
        let len = entries.len();
        for entry in entries {
            // Skip Vikunja's pseudo-projects. `GET /projects` also returns
            // the Favorites collection (id -1) once anything is favorited
            // and saved filters (negative ids). They aren't real
            // containers: creating a task in one fails server-side with
            // error 3001 ("This project does not exist"), and a favorited
            // task would also double up (it still lives in its real
            // project, so it'd appear under both ids). Real projects have
            // positive, auto-increment ids.
            if entry.id < 1 {
                continue;
            }
            // Vikunja returns shared / read-only projects through
            // the same endpoint; we currently flag them all
            // writable because the user's API token already
            // captures the access scope (a write against a
            // read-only project surfaces as a 403 at the wire
            // level, which the error mapper routes to
            // `Forbidden`). A future patch can read
            // `is_archived` / the per-user right and flip
            // `read_only` accordingly.
            out.push(map_project(entry));
        }
        // total_pages is authoritative when present; the short-page
        // heuristic only decides when the server gave no count (v1) — a
        // v2 server whose per-page cap is configured below 50 ships
        // short pages that are nonetheless full.
        let stop = match total_pages {
            Some(total) => page >= total,
            None => len < 50,
        };
        if stop {
            break;
        }
        page += 1;
        // Belt-and-braces guard: a misbehaving server shouldn't be
        // able to keep us looping forever.
        if page > 200 {
            tracing::warn!(
                "vikunja list_task_lists stopped after 200 pages — server returned unbounded data",
            );
            break;
        }
    }
    Ok(out)
}

/// `GET /projects/{id}/tasks`. Vikunja's "all tasks in this project"
/// endpoint with the same page-walk logic as `list_task_lists`.
pub async fn get_tasks(client: &VikunjaClient, list_id: &str) -> VikunjaResult<Vec<Task>> {
    let project_id = parse_id(list_id, "task list id")?;
    // Resolve the kanban view once so each task's per-view bucket — which
    // Vikunja ≥0.24 keeps on the view, not on the task — can be stitched
    // back into its section. `None` on section-less / older servers, where
    // `map_task` falls back to the flat `bucket_id`.
    let view = kanban_view(client, project_id).await?;
    let kanban_view_id = view.as_ref().map(|v| v.id);
    // The "done bucket" (DESIGN §8.2) is Vikunja's done-status mechanism, not
    // a user section — a task it filed there on completion must not surface as
    // if it lived in that section, so we blank it out below.
    let done_bucket = view
        .as_ref()
        .map(|v| v.done_bucket_id)
        .filter(|&id| id != 0);
    let done_bucket_str = done_bucket.map(|id| id.to_string());
    let mut out = Vec::new();
    let mut page: u32 = 1;
    loop {
        // `filter_by=done&filter_value=false&filter_value=true` would
        // be a more selective fetch but Aperio displays open + done
        // side by side, so we ask for everything. `expand=buckets` adds
        // the per-view bucket memberships (≥0.24); older servers ignore
        // the unknown param and keep returning the flat `bucket_id`.
        let path = format!("/projects/{project_id}/tasks?page={page}&per_page=50&expand=buckets");
        let (entries, total_pages) = client.get_page::<TaskEntry>(&path).await?;
        if entries.is_empty() {
            break;
        }
        let len = entries.len();
        for entry in entries {
            // Prefer the per-view bucket from the expanded `buckets`
            // array; `map_task` falls back to the flat `bucket_id`.
            let section_override = kanban_view_id.and_then(|vid| {
                entry
                    .buckets
                    .iter()
                    .find(|b| b.project_view_id == vid && b.id != 0)
                    .map(|b| b.id.to_string())
            });
            let mut task = map_task(entry, list_id);
            if let Some(section) = section_override {
                task.section_id = Some(section);
            }
            // Drop the done bucket — it isn't a user section.
            if task.section_id.is_some() && task.section_id.as_deref() == done_bucket_str.as_deref()
            {
                task.section_id = None;
            }
            out.push(task);
        }
        // total_pages is authoritative when present; the short-page
        // heuristic only decides when the server gave no count (v1) — a
        // v2 server whose per-page cap is configured below 50 ships
        // short pages that are nonetheless full.
        let stop = match total_pages {
            Some(total) => page >= total,
            None => len < 50,
        };
        if stop {
            break;
        }
        page += 1;
        if page > 1_000 {
            tracing::warn!(
                project_id,
                "vikunja get_tasks stopped after 1000 pages — server returned unbounded data",
            );
            break;
        }
    }
    Ok(out)
}

/// List a project's kanban buckets as Aperio sections.
///
/// Current Vikunja (≥ 0.22) hangs buckets off a per-project *view* of
/// kind `kanban`, so we resolve that view first, then pull its
/// buckets. The lookup degrades gracefully: a project with no kanban
/// view — or a server that doesn't expose either endpoint — yields no
/// sections rather than an error, matching the `list_sections` default
/// for section-less backends.
pub async fn list_sections(client: &VikunjaClient, list_id: &str) -> VikunjaResult<Vec<Section>> {
    let project_id = parse_id(list_id, "task list id")?;
    let Some(view) = kanban_view(client, project_id).await? else {
        return Ok(Vec::new());
    };
    let path = format!("/projects/{project_id}/views/{}/buckets", view.id);
    let buckets: Vec<BucketEntry> = match get_all_pages(client, &path).await {
        Ok(b) => b,
        Err(err) if err.no_answer() => return Err(err),
        Err(_) => return Ok(Vec::new()),
    };
    // The done bucket is Vikunja's done-status mechanism, not a user section —
    // never offer it as a manageable/pickable section (DESIGN §8.2).
    Ok(buckets
        .into_iter()
        .filter(|b| view.done_bucket_id == 0 || b.id != view.done_bucket_id)
        .map(|b| map_bucket(b, list_id))
        .collect())
}

/// Resolve `(project_id, kanban_view_id)` for a section-management call,
/// erroring if the project has no kanban view — Vikunja ≥0.24 hangs
/// buckets off the view, so without one there's nothing to manage.
/// Every row of a LIST endpoint that is unpaginated on v1 but paginated
/// on v2 (views, buckets, project members/shares). v1 gets the single
/// unparameterised request it always made — byte-identical to the
/// pre-v2 adapter, and safe because a v1 server would ignore page
/// params and answer the full array on every "page". v2 walks
/// `page=`/`per_page=` until the envelope's `total_pages` (or a short
/// page, when the count is missing) says done. `path` must not already
/// carry a query string.
async fn get_all_pages<T: serde::de::DeserializeOwned>(
    client: &VikunjaClient,
    path: &str,
) -> VikunjaResult<Vec<T>> {
    match client.version().await? {
        crate::api::ApiVersion::V1 => client.get_json(path).await,
        crate::api::ApiVersion::V2 => {
            let mut out = Vec::new();
            let mut page: u32 = 1;
            loop {
                let (mut items, total_pages) = client
                    .get_page::<T>(&format!("{path}?page={page}&per_page=50"))
                    .await?;
                if items.is_empty() {
                    break;
                }
                let len = items.len();
                out.append(&mut items);
                let stop = match total_pages {
                    Some(total) => page >= total,
                    None => len < 50,
                };
                if stop || page > 200 {
                    break;
                }
                page += 1;
            }
            Ok(out)
        }
    }
}

async fn section_view(client: &VikunjaClient, list_id: &str) -> VikunjaResult<(i64, KanbanView)> {
    let project_id = parse_id(list_id, "task list id")?;
    let Some(view) = kanban_view(client, project_id).await? else {
        return Err(VikunjaError::Protocol(
            "project has no kanban view — sections can't be managed".into(),
        ));
    };
    Ok((project_id, view))
}

/// Reject a section-management op aimed at the done bucket — renaming or
/// deleting it would silently re-point / clear Vikunja's done mechanism
/// (DESIGN §8.2). `list_sections` already hides it, so this only fires on a
/// stale id or a direct API misuse.
fn reject_done_bucket(view: &KanbanView, bucket_id: i64) -> VikunjaResult<()> {
    if view.done_bucket_id != 0 && bucket_id == view.done_bucket_id {
        return Err(VikunjaError::Protocol(
            "that bucket is Vikunja's done bucket, not a user section".into(),
        ));
    }
    Ok(())
}

/// `PUT /projects/{p}/views/{v}/buckets` with `{ title }` — create a
/// kanban bucket (Aperio section). Color is never sent (it's a local
/// override).
pub async fn create_section(
    client: &VikunjaClient,
    list_id: &str,
    name: &str,
) -> VikunjaResult<Section> {
    let (project_id, view) = section_view(client, list_id).await?;
    let path = format!("/projects/{project_id}/views/{}/buckets", view.id);
    let body = serde_json::json!({ "title": name });
    let entry: BucketEntry = client.create_json(&path, &body).await?;
    Ok(map_bucket(entry, list_id))
}

/// Rename a bucket. v1: `POST …/buckets/{id}` with `{ title }` (partial).
/// v2 offers only `PUT` here — a FULL replace of title, position AND the
/// WIP `limit` — so the current bucket is read first and both other
/// fields are echoed, or the rename would silently reorder the board and
/// drop a user-set WIP limit. A bucket the read-back can't find is an
/// error: replacing blind would do exactly that damage.
pub async fn update_section(
    client: &VikunjaClient,
    list_id: &str,
    section_id: &str,
    new_name: &str,
) -> VikunjaResult<Section> {
    let (project_id, view) = section_view(client, list_id).await?;
    let bucket_id = parse_id(section_id, "section id")?;
    reject_done_bucket(&view, bucket_id)?;
    let path = format!(
        "/projects/{project_id}/views/{}/buckets/{bucket_id}",
        view.id
    );
    match client.version().await? {
        crate::api::ApiVersion::V1 => {
            let body = serde_json::json!({ "title": new_name });
            let entry: BucketEntry = client.post_json(&path, &body).await?;
            Ok(map_bucket(entry, list_id))
        }
        crate::api::ApiVersion::V2 => {
            let list_path = format!("/projects/{project_id}/views/{}/buckets", view.id);
            let buckets: Vec<BucketEntry> = get_all_pages(client, &list_path).await?;
            let Some(current) = buckets.into_iter().find(|b| b.id == bucket_id) else {
                return Err(VikunjaError::Http {
                    status: 404,
                    message: format!("bucket {bucket_id} not found in its kanban view"),
                });
            };
            let body = serde_json::json!({
                "title": new_name,
                "position": current.position,
                "limit": current.limit,
            });
            let entry: BucketEntry = client.put_json(&path, &body).await?;
            Ok(map_bucket(entry, list_id))
        }
    }
}

/// `DELETE /projects/{p}/views/{v}/buckets/{id}` — remove a bucket; its
/// tasks fall back to the view's default bucket at the source.
pub async fn delete_section(
    client: &VikunjaClient,
    list_id: &str,
    section_id: &str,
) -> VikunjaResult<()> {
    let (project_id, view) = section_view(client, list_id).await?;
    let bucket_id = parse_id(section_id, "section id")?;
    reject_done_bucket(&view, bucket_id)?;
    let path = format!(
        "/projects/{project_id}/views/{}/buckets/{bucket_id}",
        view.id
    );
    client.delete(&path).await
}

/// Resolve a project's kanban view (id + default bucket), if it has one.
/// One `GET /projects/{id}/views`; `None` (error swallowed) on servers
/// without the views endpoint, matching `list_sections`' graceful
/// degradation. No answer ([`VikunjaError::no_answer`]) says nothing about the
/// views and is returned.
async fn kanban_view(client: &VikunjaClient, project_id: i64) -> VikunjaResult<Option<KanbanView>> {
    let views: Vec<ViewEntry> =
        match get_all_pages(client, &format!("/projects/{project_id}/views")).await {
            Ok(views) => views,
            Err(err) if err.no_answer() => return Err(err),
            Err(_) => return Ok(None),
        };
    Ok(views
        .into_iter()
        .find(|v| v.view_kind.as_deref() == Some("kanban"))
        .map(|v| KanbanView {
            id: v.id,
            default_bucket_id: v.default_bucket_id,
            done_bucket_id: v.done_bucket_id,
        }))
}

/// The lowest-`position` bucket of a kanban view — Vikunja's implicit
/// default when the view sets no explicit `default_bucket_id`. `None` if
/// the server doesn't list the buckets. `exclude` (the done bucket, `0` =
/// none) is skipped so we never fall back to filing a task as "done".
async fn leftmost_bucket(
    client: &VikunjaClient,
    project_id: i64,
    view_id: i64,
    exclude: i64,
) -> VikunjaResult<Option<i64>> {
    let buckets: Vec<BucketEntry> = match get_all_pages(
        client,
        &format!("/projects/{project_id}/views/{view_id}/buckets"),
    )
    .await
    {
        Ok(buckets) => buckets,
        Err(err) if err.no_answer() => return Err(err),
        Err(_) => return Ok(None),
    };
    Ok(buckets
        .into_iter()
        .filter(|b| exclude == 0 || b.id != exclude)
        .min_by(|a, b| {
            a.position
                .partial_cmp(&b.position)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|b| b.id))
}

/// A bucket id seen as an Aperio section — `None` for the done bucket, which
/// is Vikunja's done-status mechanism rather than a user section (DESIGN §8.2).
fn open_section(bucket: i64, done_bucket_id: i64) -> Option<i64> {
    (done_bucket_id == 0 || bucket != done_bucket_id).then_some(bucket)
}

/// Read the task's current bucket id *in the given kanban view*
/// (`GET /tasks/{id}?expand=buckets`). `None` when the server doesn't
/// populate it (older Vikunja / no `expand` support / task in no bucket
/// of this view) — callers treat `None` as "can't determine" and skip
/// any move rather than risk placing the task in the wrong bucket.
async fn current_bucket(
    client: &VikunjaClient,
    task_id: i64,
    view_id: i64,
) -> VikunjaResult<Option<i64>> {
    let entry: TaskEntry = match client
        .get_json(&format!("/tasks/{task_id}?expand=buckets"))
        .await
    {
        Ok(entry) => entry,
        Err(err) if err.no_answer() => return Err(err),
        Err(_) => return Ok(None),
    };
    Ok(entry
        .buckets
        .iter()
        .find(|b| b.project_view_id == view_id && b.id != 0)
        .map(|b| b.id))
}

/// Place `task` in its target kanban bucket on Vikunja ≥0.24, where the
/// bucket lives on a per-project kanban *view* and is set via a dedicated
/// endpoint (the task body's `bucket_id` is ignored).
///
/// It first reads the task's current bucket and moves **only when it
/// actually changed**, so an unrelated edit never reorders the card. A
/// `section_id` of `None` maps to the view's default (then leftmost)
/// bucket, since Vikunja kanban has no "ungrouped" state. Degrades
/// silently where it cannot tell what to do — a server without the
/// view/bucket endpoints, or an unreadable current bucket, skips the move.
///
/// Returns the bucket the task is in **after** the call (so the caller
/// reports the real section, not an optimistic guess): the target on a
/// successful move, the unchanged current bucket on a no-op / failed /
/// skipped move, or `None` when it genuinely can't be determined (no
/// kanban view, or the current bucket couldn't be read). No answer
/// ([`VikunjaError::no_answer`]), for the move or the reads before it, is the
/// one error it always returns: the caller knows what that means for its save.
/// With `strict`, a failed move itself is returned whatever its cause, for a
/// caller that names it: an update, and a move's copy
/// ([`NewTask::keep_what_landed`]).
async fn move_task_bucket(
    client: &VikunjaClient,
    task: &Task,
    task_id: i64,
    strict: bool,
) -> VikunjaResult<Option<i64>> {
    let Ok(project_id) = parse_id(&task.list_id, "task list id") else {
        return Ok(None);
    };
    let Some(view) = kanban_view(client, project_id).await? else {
        if task.section_id.is_some() {
            tracing::warn!(
                project_id,
                "vikunja: no kanban view — section change not applied",
            );
        }
        return Ok(None);
    };
    let Some(current) = current_bucket(client, task_id, view.id).await? else {
        // Can't read where the task currently sits → don't risk a wrong
        // move. (Older server / no `expand` support.)
        if task.section_id.is_some() {
            tracing::warn!(
                task_id,
                "vikunja: can't read current bucket — section change not applied",
            );
        }
        return Ok(None);
    };
    let done = view.done_bucket_id;
    // Resolve the bucket the task should sit in. The done bucket is NEVER a
    // valid target — it's Vikunja's done-status mechanism, not a section — so
    // an explicit section pointing at it (the read path filters it, but be
    // defensive), or a default/leftmost that *is* it, falls through to a real
    // open bucket. That fall-through is what lets a reopened task actually
    // leave the done bucket when the project's only/default bucket coincides
    // with it (DESIGN §8.2).
    let explicit = task
        .section_id
        .as_deref()
        .and_then(|s| parse_id(s, "section id").ok())
        .filter(|&b| done == 0 || b != done);
    let target = match explicit {
        Some(b) => b,
        // No (real) section → the view's default open bucket, else the
        // leftmost open bucket; both skip the done bucket.
        None => {
            if view.default_bucket_id != 0 && view.default_bucket_id != done {
                view.default_bucket_id
            } else {
                match leftmost_bucket(client, project_id, view.id, done).await? {
                    Some(b) => b,
                    // Only the done bucket exists — nothing open to move to.
                    None => return Ok(open_section(current, done)),
                }
            }
        }
    };
    if target == current {
        return Ok(open_section(current, done)); // already in the right bucket.
    }
    let path = format!(
        "/projects/{project_id}/views/{}/buckets/{target}/tasks",
        view.id
    );
    let body = serde_json::json!({ "task_id": task_id, "bucket_id": target });
    // Same path both surfaces; only the verb moved (v1 POST → v2 PUT).
    let moved: VikunjaResult<serde_json::Value> = match client.version().await {
        Ok(crate::api::ApiVersion::V1) => client.post_json(&path, &body).await,
        Ok(crate::api::ApiVersion::V2) => client.put_json(&path, &body).await,
        Err(err) => Err(err),
    };
    match moved {
        // `target` is a non-done bucket by construction.
        Ok(_) => Ok(Some(target)),
        Err(err) if strict || err.no_answer() => Err(err),
        Err(err) => {
            tracing::warn!(
                ?err,
                task_id,
                target,
                "vikunja: bucket move failed — task edit preserved",
            );
            // The move didn't apply → the task is still in `current`.
            Ok(open_section(current, done))
        }
    }
}

/// Replace a task's assignee set via `/tasks/{id}/assignees/bulk`
/// (v1 `POST`, v2 `PUT` — same path, same body). Vikunja's bulk endpoint
/// takes the FULL desired list and syncs to it (adds missing, drops
/// extras), so an empty list clears all assignees. `TaskUser.id` is the
/// stringified Vikunja numeric user id; entries that don't parse are
/// skipped.
async fn set_assignees(
    client: &VikunjaClient,
    task_id: i64,
    assignees: &[TaskUser],
) -> VikunjaResult<()> {
    let ids: Vec<serde_json::Value> = assignees
        .iter()
        .filter_map(|a| a.id.parse::<i64>().ok())
        .map(|id| serde_json::json!({ "id": id }))
        .collect();
    let body = serde_json::json!({ "assignees": ids });
    let path = format!("/tasks/{task_id}/assignees/bulk");
    let _: serde_json::Value = match client.version().await? {
        crate::api::ApiVersion::V1 => client.post_json(&path, &body).await?,
        crate::api::ApiVersion::V2 => client.put_json(&path, &body).await?,
    };
    Ok(())
}

/// A later request of a create, `step`, met `err` after the task stood. A
/// create that keeps what landed ([`NewTask::keep_what_landed`], a move's
/// copy) names `part` on the row with the error as it came, and goes on. Any
/// other answers failed people, and a busy Vikunja anywhere, as a later step's
/// error (decision 277). It goes on without a section or a parent and leaves
/// them to the log: a copy makes the task before its subtasks, and an error
/// here would cost it all of them.
fn left_out_or_fail(
    row: &mut Task,
    task: &NewTask,
    part: TaskPart,
    step: &'static str,
    err: VikunjaError,
) -> VikunjaResult<()> {
    if task.keep_what_landed {
        row.left_out
            .push(cal_core::LeftOut::new(part, &crate::to_write_error(err)));
    } else if part == TaskPart::Assignees || matches!(err, VikunjaError::Busy { .. }) {
        return Err(err.after_landed(step));
    } else {
        tracing::warn!(error = %err, step, "Vikunja created the task without this step");
    }
    Ok(())
}

/// `PUT /projects/{id}/tasks`. Vikunja returns the freshly-created
/// task in the response, so we can map it back into Aperio's `Task`
/// directly without a follow-up GET. Assignees are applied afterwards
/// (separate endpoint) since the create body doesn't carry them.
pub async fn create_task(
    client: &VikunjaClient,
    list_id: &str,
    task: NewTask,
) -> VikunjaResult<Task> {
    let project_id = parse_id(list_id, "task list id")?;
    let path = format!("/projects/{project_id}/tasks");
    let body = new_task_to_body(&task);
    let entry: TaskEntry = client.create_json(&path, &body).await?;
    let new_id = entry.id;
    let mut mapped = map_task(entry, list_id);
    // A fresh task has no assignees, so skip the round-trip unless the
    // caller asked for some.
    // The task stands from here: a follow-up's failure leaves it saved in
    // part (decision 277), and creating it again would make a second one. A
    // create that keeps what landed (a move's copy) gets the row back naming
    // the part instead.
    if !task.assignees.is_empty() {
        match set_assignees(client, new_id, &task.assignees).await {
            Ok(()) => mapped.assignees = task.assignees.clone(),
            Err(err) => left_out_or_fail(
                &mut mapped,
                &task,
                TaskPart::Assignees,
                cal_core::ASSIGNEES_STEP,
                err,
            )?,
        }
    }
    // Honour the requested section. A fresh task lands in the view's default
    // bucket, so relocate it the way `update_task` does — otherwise a
    // sectioned task (e.g. a spawned recurring instance, DESIGN §9.12) drifts
    // to the default column. Best-effort: only a busy Vikunja fails the create
    // here, and the done bucket is filtered inside `move_task_bucket`.
    //
    // EXCEPT for a task CREATED as completed — the same guard `update_task`
    // has: Vikunja files a done task into the kanban done bucket, and moving
    // it out of there to the requested section flips it back to NOT done
    // server-side. That silently reopened every "create as completed with a
    // section" save (the create response still claimed done, so the flip
    // only surfaced on the next refresh). A done task's bucket is irrelevant
    // in Aperio, so leave it where Vikunja put it.
    if !matches!(task.status, TaskStatus::Completed) {
        if let Some(requested) = task.section_id.clone() {
            let mut probe = mapped.clone();
            probe.section_id = Some(requested.clone());
            // A move's copy hears why its bucket move failed, whatever the
            // cause; any other create keeps it best-effort.
            match move_task_bucket(client, &probe, new_id, task.keep_what_landed).await {
                Ok(Some(bucket)) => mapped.section_id = Some(bucket.to_string()),
                // The move couldn't be determined; keep the default bucket
                // `map_task` already resolved rather than claim the requested
                // section.
                Ok(None) => {}
                Err(err) => left_out_or_fail(
                    &mut mapped,
                    &task,
                    TaskPart::Section,
                    cal_core::SECTION_STEP,
                    err,
                )?,
            }
            // Filed elsewhere without an error to say — the bucket could not
            // be read, or Vikunja kept the default: a move's copy names it.
            if task.keep_what_landed
                && mapped.section_id.as_deref() != Some(requested.as_str())
                && !mapped
                    .left_out
                    .iter()
                    .any(|left| left.part == TaskPart::Section)
            {
                mapped
                    .left_out
                    .push(cal_core::LeftOut::unexplained(TaskPart::Section));
            }
        }
    } else {
        // Created done: `map_task` may have read `done_at`/`bucket_id` from
        // the create echo, but not every Vikunja version stamps them there.
        // (1) Ensure a completion instant — a Completed row with no
        // `completed_at` mis-sorts the Done group and gives the recurrence
        // spawner no anchor (mirrors the local/CalDAV create stamp + the
        // Todoist adapter's defensive close-stamp). (2) Blank the section:
        // the done task sits in the kanban done bucket, whose id an older
        // flat-bucket server may have echoed as `bucket_id` — the Done group
        // ignores sections, so don't surface the done bucket as one.
        if mapped.completed_at.is_none() {
            mapped.completed_at = Some(chrono::Utc::now());
        }
        mapped.section_id = None;
    }
    // Link the subtask to its parent — Vikunja models subtasks as a
    // `parenttask` RELATION set in a separate call (the create body has no
    // parent field; this used to be dropped with a warn, which silently
    // flattened every subtask created on a Vikunja list). Best-effort like
    // the bucket move: the task itself is already created, so a failed link
    // leaves it visible-but-flat (`parent_id: None` in the returned task)
    // rather than erroring after the fact. A move's copy names it: its subtask
    // would otherwise arrive flat without a word.
    if let Some(parent) = task.parent_id.as_deref() {
        let linked = match parse_id(parent, "parent task id") {
            Ok(parent_id) => set_parent_relation(client, new_id, parent_id).await,
            Err(err) => Err(err),
        };
        match linked {
            Ok(()) => mapped.parent_id = Some(parent.to_string()),
            Err(err) => left_out_or_fail(
                &mut mapped,
                &task,
                TaskPart::Parent,
                cal_core::PARENT_STEP,
                err,
            )?,
        }
    }
    Ok(mapped)
}

/// Update a task: v1 `POST /tasks/{id}` (partial), v2 `PATCH` (JSON Merge
/// Patch). We send every user-visible field so the server's view matches
/// the local one without diffing logic. One semantic gap between the two
/// surfaces needs bridging: v1 decodes the body into a fresh struct and
/// writes ALL columns, so a field the body OMITS came back cleared — merge
/// patch keeps an omitted key instead. The fields our body builder omits
/// WITH clear-intent (the three dates, and a description that emptied out)
/// therefore get an explicit `null` on v2, which is merge patch's removal
/// form, so clearing a deadline or description keeps working. The other
/// skip-serialized fields are omitted precisely so the server keeps them
/// (bucket placement, colour, done_at) — merge patch honours that on its
/// own.
pub async fn update_task(client: &VikunjaClient, task: &Task) -> VikunjaResult<Task> {
    let task_id = parse_id(&task.id, "task id")?;
    let path = format!("/tasks/{task_id}");
    let entry: TaskEntry = match client.version().await? {
        crate::api::ApiVersion::V1 => client.post_json(&path, &task_to_body(task)).await?,
        crate::api::ApiVersion::V2 => {
            let mut body = serde_json::to_value(task_to_body(task))
                .map_err(|e| VikunjaError::Protocol(format!("serialize task body: {e}")))?;
            if let Some(obj) = body.as_object_mut() {
                for key in ["due_date", "start_date", "end_date", "description"] {
                    obj.entry(key.to_string())
                        .or_insert(serde_json::Value::Null);
                }
            }
            client.update_json(&path, &body).await?
        }
    };
    // Sync the assignee set on every update so the picker can both add
    // and clear assignees (the bulk endpoint takes the full list).
    // The fields stand from here: a follow-up's failure leaves the save in
    // part (decision 277).
    set_assignees(client, task_id, &task.assignees)
        .await
        .map_err(|err| err.after_landed(cal_core::ASSIGNEES_STEP))?;
    // Apply a section (kanban bucket) change via the dedicated per-view
    // endpoint — the task body's `bucket_id` is ignored on ≥0.24. A move
    // that fails, a full column included, leaves the save in part like the
    // assignees (TODO B14): otherwise the editor said "saved" and the task
    // stayed in its old section. Only a bucket it cannot determine (no kanban
    // view, an unreadable current bucket) skips the move without a word.
    //
    // EXCEPT when we're completing the task: Vikunja files a done task into
    // its kanban "done bucket", so `current_bucket` reads it there. Since
    // that differs from the task's own section, `move_task_bucket` would move
    // it back to a regular bucket — and moving a task *out* of the done
    // bucket flips it undone again, so it'd reappear as open in its section.
    // A done task's bucket is irrelevant in Aperio (the Done group ignores
    // sections), so leave it where Vikunja put it.
    let effective_section = if matches!(task.status, TaskStatus::Completed) {
        None
    } else {
        move_task_bucket(client, task, task_id, true)
            .await
            .map_err(|err| err.after_landed(cal_core::SECTION_STEP))?
    };
    let mut mapped = map_task(entry, &task.list_id);
    mapped.assignees = task.assignees.clone();
    // Reflect where the task actually ended up — the field PUT doesn't
    // move buckets and its response can't carry the per-view bucket, so
    // `map_task` drops it. `None` means the move couldn't be determined
    // (no kanban view / unreadable current bucket); keep `map_task`'s
    // value rather than optimistically claiming the requested section.
    if let Some(bucket) = effective_section {
        mapped.section_id = Some(bucket.to_string());
    } else if mapped.status != TaskStatus::Completed && task.status == TaskStatus::Completed {
        // A repeating task is open again, on its next turn. Without its section
        // the next save would move it out of there.
        mapped.section_id.clone_from(&task.section_id);
    }
    // Reconcile the parent RELATION (subtasks are relations, not a body
    // field). The update response can't drive this — like the per-view
    // bucket above, Vikunja populates `related_tasks` only on reads, never
    // on the POST echo — so `reconcile_parent` fetches the authoritative
    // state itself. A parent in effect afterwards other than the one asked
    // for leaves the save in part, like the section; the returned value is
    // the parent actually in effect.
    mapped.parent_id = reconcile_parent(client, task_id, task.parent_id.as_deref())
        .await
        .map_err(|err| err.after_landed(cal_core::PARENT_STEP))?;
    Ok(mapped)
}

/// Read the task's current `parenttask` relations from an authoritative
/// `GET /tasks/{id}`. The ReadOne handler is what populates
/// `related_tasks` — update responses echo the request and leave it
/// empty (same reason `current_bucket` does its own GET). `None` when
/// the server refuses the read — callers skip the reconcile rather than
/// guess.
async fn current_parents(client: &VikunjaClient, task_id: i64) -> VikunjaResult<Option<Vec<i64>>> {
    let entry: TaskEntry = match client.get_json(&format!("/tasks/{task_id}")).await {
        Ok(entry) => entry,
        Err(err) if err.no_answer() => return Err(err),
        Err(_) => return Ok(None),
    };
    Ok(Some(
        entry
            .related_tasks
            .map(|r| {
                r.parenttask
                    .iter()
                    .map(|t| t.id)
                    .filter(|&id| id != 0)
                    .collect()
            })
            .unwrap_or_default(),
    ))
}

/// Bring the server's `parenttask` relations in line with `desired` and
/// return the parent that's ACTUALLY in effect afterwards.
///
/// Vikunja doesn't enforce a single parent (its own UI can attach
/// several `parenttask` relations), so every stale parent is unlinked,
/// not just the first. Every step is tried; a failed one is returned
/// when it leaves a parent in effect other than `desired` (TODO B14), so
/// the editor never says "saved" over the old parent. A stale extra
/// parent behind the desired one that will not unlink is only logged:
/// the row reads right. When the authoritative state can't even be read
/// the relations are left untouched and the caller's intent is reported
/// (the overwhelmingly common edit doesn't change the parent). No answer
/// ([`VikunjaError::no_answer`]) is returned at once.
async fn reconcile_parent(
    client: &VikunjaClient,
    task_id: i64,
    desired: Option<&str>,
) -> VikunjaResult<Option<String>> {
    let desired_id = match desired {
        Some(p) => match parse_id(p, "parent task id") {
            Ok(id) => Some(id),
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "Vikunja adapter can't express this parent id — parent left unchanged",
                );
                return Ok(desired.map(str::to_string));
            }
        },
        None => None,
    };
    let Some(current) = current_parents(client, task_id).await? else {
        tracing::warn!(
            task_id,
            "Vikunja adapter can't read the current parent relations — parent left unchanged",
        );
        return Ok(desired.map(str::to_string));
    };
    let mut remaining = current.clone();
    // The first failure, returned when it leaves the wrong parent in effect.
    let mut failed: Option<VikunjaError> = None;
    for old in current {
        if Some(old) == desired_id {
            continue;
        }
        match remove_parent_relation(client, task_id, old).await {
            Ok(()) => remaining.retain(|&p| p != old),
            Err(err) if err.no_answer() => return Err(err),
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "Vikunja adapter could not unlink the task's old parent",
                );
                failed.get_or_insert(err);
            }
        }
    }
    if let Some(new_parent) = desired_id {
        if !remaining.contains(&new_parent) {
            match set_parent_relation(client, task_id, new_parent).await {
                Ok(()) => remaining.push(new_parent),
                Err(err) if err.no_answer() => return Err(err),
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "Vikunja adapter could not link the task to its new parent",
                    );
                    failed.get_or_insert(err);
                }
            }
        }
    }
    let in_effect = remaining.first().copied();
    if in_effect != desired_id {
        if let Some(err) = failed {
            return Err(err);
        }
    }
    // Report what the NEXT READ will report: `map_task` takes the first
    // usable `parenttask` entry, and `remaining` preserves the server's
    // order (the freshly-linked desired parent went to the END). So when
    // a stale parent survived a failed unlink, IT is reported — not the
    // desired one — and the editor stays consistent with the next
    // refresh instead of silently flipping back.
    Ok(in_effect.map(|p| p.to_string()))
}

/// `PUT /tasks/{child}/relations` — link `child` under `parent` via the
/// `parenttask` relation (from the child's perspective: "the other task is
/// my parent"). Vikunja mirrors the inverse `subtask` entry on the parent
/// automatically, so one call establishes the pair. A 409 means the
/// relation already exists (ErrRelationAlreadyExists) — that's the state
/// we wanted, so it counts as success.
async fn set_parent_relation(
    client: &VikunjaClient,
    child_id: i64,
    parent_id: i64,
) -> VikunjaResult<()> {
    let path = format!("/tasks/{child_id}/relations");
    let body = serde_json::json!({
        "task_id": child_id,
        "other_task_id": parent_id,
        "relation_kind": "parenttask",
    });
    let res: VikunjaResult<serde_json::Value> = client.create_json(&path, &body).await;
    match res {
        Ok(_) | Err(VikunjaError::Http { status: 409, .. }) => Ok(()),
        Err(err) => Err(err),
    }
}

/// `DELETE /tasks/{child}/relations/parenttask/{parent}` — unlink `child`
/// from `parent` (Vikunja removes the mirrored `subtask` entry too). A 404
/// means the relation is already gone — also the state we wanted.
async fn remove_parent_relation(
    client: &VikunjaClient,
    child_id: i64,
    parent_id: i64,
) -> VikunjaResult<()> {
    let path = format!("/tasks/{child_id}/relations/parenttask/{parent_id}");
    match client.delete(&path).await {
        Ok(()) | Err(VikunjaError::Http { status: 404, .. }) => Ok(()),
        Err(err) => Err(err),
    }
}

/// `DELETE /tasks/{id}`.
pub async fn delete_task(client: &VikunjaClient, task_id: &str) -> VikunjaResult<()> {
    let id = parse_id(task_id, "task id")?;
    let path = format!("/tasks/{id}");
    client.delete(&path).await
}

/// Rename a project: v1 `POST /projects/{id}` (partial), v2 `PATCH`
/// (merge patch — equally partial). Only the title is sent, to avoid
/// clobbering colour or other project-level fields.
pub async fn rename_task_list(
    client: &VikunjaClient,
    list_id: &str,
    new_name: &str,
) -> VikunjaResult<()> {
    let project_id = parse_id(list_id, "task list id")?;
    let path = format!("/projects/{project_id}");
    let body = serde_json::json!({ "title": new_name });
    let _: serde_json::Value = client.update_json(&path, &body).await?;
    Ok(())
}

/// Create a project (v1 `PUT /projects`, v2 `POST`). `parent_id` nests it under
/// another project (Vikunja's `parent_project_id`); `None` ⇒ top
/// level. Returns the created project mapped to a `TaskList`.
pub async fn create_task_list(
    client: &VikunjaClient,
    name: &str,
    parent_id: Option<&str>,
) -> VikunjaResult<TaskList> {
    let mut body = serde_json::json!({ "title": name });
    if let Some(parent) = parent_id {
        let pid = parse_id(parent, "parent project id")?;
        body["parent_project_id"] = serde_json::json!(pid);
    }
    let created: ProjectEntry = client.create_json("/projects", &body).await?;
    Ok(map_project(created))
}

/// `DELETE /projects/{id}` — remove a project (with its tasks) at the
/// source.
pub async fn delete_task_list(client: &VikunjaClient, list_id: &str) -> VikunjaResult<()> {
    let project_id = parse_id(list_id, "task list id")?;
    let path = format!("/projects/{project_id}");
    client.delete(&path).await
}

/// The users with access to the project, i.e. the valid assignee pool
/// (DESIGN §9.7): v1 `GET /projects/{id}/projectusers`; v2 dropped that
/// endpoint in favour of `GET /projects/{id}/users/search` (empty query =
/// everyone with access, the owner included).
///
/// A failure is an error, not an empty pool. It used to read as "nobody to
/// assign", and the editor hid the field without a word: a token made before
/// Vikunja 2.4 lacks the v2-only permission `users search` (Projects), which
/// Vikunja never adds to an existing token, and every assignee picker went
/// silently missing (decision 130). A 401 here is that — or an expired token;
/// Vikunja answers both alike — so it names the permission this read needs
/// (`cal_core::ReadRefusal::TokenRefused`), and the surfaces say so.
pub async fn list_task_list_members(
    client: &VikunjaClient,
    list_id: &str,
) -> VikunjaResult<Vec<TaskUser>> {
    let project_id = parse_id(list_id, "task list id")?;
    let version = client.version().await?;
    let (path, permission) = match version {
        crate::api::ApiVersion::V1 => (
            format!("/projects/{project_id}/projectusers"),
            "projectusers (projects)",
        ),
        crate::api::ApiVersion::V2 => (
            format!("/projects/{project_id}/users/search"),
            "users search (projects)",
        ),
    };
    // One plain request on both surfaces: v2's `users/search` returns the
    // envelope but declares NO page/per_page params (it is served
    // unpaginated), so walking pages here could only misfire.
    match client.get_page::<VikunjaUser>(&path).await {
        Ok((users, _)) => Ok(users.into_iter().map(map_user).collect()),
        Err(VikunjaError::Http { status: 401, .. }) => {
            warn!(%path, "vikunja refused the token for a list's assignee pool (401)");
            Err(VikunjaError::Refused {
                refusal: cal_core::ReadRefusal::TokenRefused,
                detail: permission.to_string(),
            })
        }
        Err(err) => {
            warn!(%path, %err, "vikunja could not list a list's assignee pool");
            Err(err)
        }
    }
}

/// `GET /user` — the authenticated account's own identity ("me"),
/// used to tell "assigned to me" from "assigned to someone else".
pub async fn current_user(client: &VikunjaClient) -> VikunjaResult<Option<TaskUser>> {
    let u: VikunjaUser = client.get_json("/user").await?;
    Ok(Some(map_user(u)))
}

// ── Membership / sharing (DESIGN §9.7) ──────────────────────────────────
//
// Vikunja keys *project shares* on the USERNAME (add body + remove/right
// path all use it), so the membership `TaskUser.id` carries the username
// — distinct from the assignee path, which keys on the numeric user id
// (the bulk-assignee endpoint wants that). The two never mix: one feeds
// the members dialog, the other the assignee picker.

fn vikunja_right_to_member(raw: i32) -> MemberRight {
    match raw {
        2 => MemberRight::Admin,
        1 => MemberRight::Write,
        _ => MemberRight::Read,
    }
}

fn member_right_to_vikunja(right: Option<MemberRight>) -> i32 {
    match right {
        Some(MemberRight::Admin) => 2,
        Some(MemberRight::Write) => 1,
        _ => 0,
    }
}

/// The username Vikunja keys a share on, falling back to the numeric id
/// when the username is absent from the response.
fn member_ref_of(id: i64, username: &Option<String>) -> String {
    username
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| id.to_string())
}

/// Minimal percent-encoder for a query/path segment (no extra dep).
fn encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `GET /projects/{id}/users` — the editable direct user shares (with
/// rights), distinct from `projectusers` (the read-only effective pool).
pub async fn list_task_list_shares(
    client: &VikunjaClient,
    list_id: &str,
) -> VikunjaResult<Vec<TaskListShare>> {
    let project_id = parse_id(list_id, "task list id")?;
    let entries: Vec<ProjectUserEntry> =
        match get_all_pages(client, &format!("/projects/{project_id}/users")).await {
            Ok(e) => e,
            // No answer is none about the members.
            Err(err) if err.no_answer() => return Err(err),
            Err(_) => return Ok(Vec::new()),
        };
    Ok(entries
        .into_iter()
        .map(|e| {
            let display = e
                .name
                .clone()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| e.username.clone().filter(|s| !s.trim().is_empty()))
                .unwrap_or_else(|| format!("User {}", e.id));
            TaskListShare {
                user: TaskUser {
                    id: member_ref_of(e.id, &e.username),
                    name: display,
                    email: e.email.filter(|s| !s.trim().is_empty()),
                },
                right: Some(vikunja_right_to_member(e.permission)),
                pending: false,
            }
        })
        .collect())
}

/// Directory search for users to add as members (`GET /users?s=` on v1,
/// `?q=` on v2 — the one renamed query parameter we use). The
/// returned `TaskUser.id` carries the USERNAME (the membership add key).
///
/// Errors propagate (rather than collapsing to an empty list) so the
/// members dialog can tell "no matches" apart from "the request failed"
/// and surface the latter to the user. A genuine no-match is a `200`
/// with an empty array, which still maps to `Ok(vec![])`.
pub async fn search_users(client: &VikunjaClient, query: &str) -> VikunjaResult<Vec<TaskUser>> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let param = match client.version().await? {
        crate::api::ApiVersion::V1 => "s",
        crate::api::ApiVersion::V2 => "q",
    };
    let (users, _) = client
        .get_page::<VikunjaUser>(&format!("/users?{param}={}", encode_query(query)))
        .await?;
    Ok(users
        .into_iter()
        .filter_map(|u| {
            let username = u.username.clone();
            let mut tu = map_user(u);
            tu.id = member_ref_of(0, &username);
            (tu.id != "0").then_some(tu)
        })
        .collect())
}

/// Body for the share-with-user create on `/projects/{id}/users`. The
/// share is keyed on the USERNAME, which Vikunja resolves server-side
/// via `GetUserByUsername`.
///
/// v1 renamed two body fields over time, and on that surface we send the
/// old + new name for each so current and legacy servers both bind the
/// value (v1 ignores unknown extra fields):
///   - the user key: `user_id` (≤ 0.x) → `username` (current). Sending
///     only `user_id` left `Username` empty on current servers, so the
///     lookup hit error 1005 ("The user does not exist").
///   - the level: `right` (≤ 0.x) → `permission` (current). Sending only
///     `right` left `Permission` at 0 on current servers, so every share
///     was created/updated as Read regardless of the chosen level.
///
/// v2 is the opposite world: its `ProjectUser` schema is strict
/// (`additionalProperties: false`), so the legacy keys would get the
/// whole request REJECTED with 422 — only the current pair goes out.
fn share_user_body(
    member_ref: &str,
    right: Option<MemberRight>,
    version: crate::api::ApiVersion,
) -> serde_json::Value {
    let perm = member_right_to_vikunja(right);
    match version {
        crate::api::ApiVersion::V1 => serde_json::json!({
            "username": member_ref,
            "user_id": member_ref,
            "permission": perm,
            "right": perm,
        }),
        crate::api::ApiVersion::V2 => serde_json::json!({
            "username": member_ref,
            "permission": perm,
        }),
    }
}

/// Body for the change-a-share's-level call on
/// `/projects/{id}/users/{user}`. Same split as [`share_user_body`]:
/// v1 gets `permission` (current) + `right` (legacy), v2's strict schema
/// gets only `permission`.
fn member_permission_body(
    right: MemberRight,
    version: crate::api::ApiVersion,
) -> serde_json::Value {
    let perm = member_right_to_vikunja(Some(right));
    match version {
        crate::api::ApiVersion::V1 => serde_json::json!({ "permission": perm, "right": perm }),
        crate::api::ApiVersion::V2 => serde_json::json!({ "permission": perm }),
    }
}

/// `PUT /projects/{id}/users` — share with a user (by username) at a
/// right level. Immediate; no invitation flow.
pub async fn add_task_list_member(
    client: &VikunjaClient,
    list_id: &str,
    member_ref: &str,
    right: Option<MemberRight>,
) -> VikunjaResult<()> {
    let project_id = parse_id(list_id, "task list id")?;
    let body = share_user_body(member_ref, right, client.version().await?);
    let _: serde_json::Value = client
        .create_json(&format!("/projects/{project_id}/users"), &body)
        .await?;
    Ok(())
}

/// `DELETE /projects/{id}/users/{member}` — revoke a user's share.
pub async fn remove_task_list_member(
    client: &VikunjaClient,
    list_id: &str,
    member_ref: &str,
) -> VikunjaResult<()> {
    let project_id = parse_id(list_id, "task list id")?;
    client
        .delete(&format!(
            "/projects/{project_id}/users/{}",
            encode_query(member_ref)
        ))
        .await
}

/// Change a user's right: v1 `POST /projects/{id}/users/{member}`, v2
/// `PUT` on the same path (v2 offers no PATCH there; the share row only
/// holds the permission, so the replace is harmless).
pub async fn set_task_list_member_right(
    client: &VikunjaClient,
    list_id: &str,
    member_ref: &str,
    right: MemberRight,
) -> VikunjaResult<()> {
    let project_id = parse_id(list_id, "task list id")?;
    let version = client.version().await?;
    let body = member_permission_body(right, version);
    let path = format!("/projects/{project_id}/users/{}", encode_query(member_ref));
    let _: serde_json::Value = match version {
        crate::api::ApiVersion::V1 => client.post_json(&path, &body).await?,
        crate::api::ApiVersion::V2 => client.put_json(&path, &body).await?,
    };
    Ok(())
}

/// A `GET /projects/{id}/users` row: the embedded user fields + the
/// share's `right` (0/1/2).
#[derive(Debug, Deserialize)]
struct ProjectUserEntry {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    email: Option<String>,
    // Vikunja renamed this field `right` → `permission` (model
    // `UserWithPermission`). Accept either so the share level reads back
    // correctly on both current and legacy servers; without this it
    // always defaulted to 0 → every member showed "Read".
    #[serde(default, rename = "permission", alias = "right")]
    permission: i32,
}

// ── JSON wire shapes ───────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ProjectEntry {
    id: i64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    hex_color: Option<String>,
    /// Parent project id for Vikunja's nested-project tree. `0` is
    /// Vikunja's "no parent" sentinel (top-level project); v2 types the
    /// field integer-or-null and marshals a top-level project's parent
    /// as an explicit `null`, which must read as the same sentinel.
    #[serde(default, deserialize_with = "crate::api::null_as_default")]
    parent_project_id: i64,
}

/// One entry of `GET /projects/{id}/views`. We need the kanban view's
/// id and its default bucket; other kinds (`list`, `gantt`, `table`) are
/// ignored.
#[derive(Debug, Deserialize)]
struct ViewEntry {
    id: i64,
    #[serde(default)]
    view_kind: Option<String>,
    /// Bucket that "bucket-less" tasks land in (Vikunja ≥0.24). `0` ⇒
    /// unset, in which case Vikunja uses the leftmost bucket. This is the
    /// target for moving a task to "no section" (Vikunja kanban has no
    /// ungrouped state).
    #[serde(default)]
    default_bucket_id: i64,
    /// Bucket Vikunja treats as "done": marking a task done files it here,
    /// and moving a task out of it flips it back to undone. `0` ⇒ none set.
    /// Aperio must NOT treat it as a user section (DESIGN §8.2).
    #[serde(default)]
    done_bucket_id: i64,
}

/// The kanban view of a project, resolved once before reading or moving
/// a task's bucket (Vikunja ≥0.24 hangs buckets off the view).
struct KanbanView {
    id: i64,
    default_bucket_id: i64,
    /// `0` when the view has no done bucket; see [`ViewEntry::done_bucket_id`].
    done_bucket_id: i64,
}

/// A Vikunja user, as returned inline on a task's `assignees`, by
/// `GET /projects/{id}/projectusers`, and by `GET /user`.
#[derive(Debug, Deserialize)]
struct VikunjaUser {
    id: i64,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    email: Option<String>,
}

/// Map a Vikunja user to Aperio's `TaskUser`. `name` is Vikunja's
/// optional full name; fall back to the username, then a synthetic
/// label, so the picker always shows something readable.
fn map_user(u: VikunjaUser) -> TaskUser {
    let name = u
        .name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| u.username.filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| format!("User {}", u.id));
    TaskUser {
        id: u.id.to_string(),
        name,
        email: u.email.filter(|s| !s.trim().is_empty()),
    }
}

/// A kanban bucket → Aperio section.
#[derive(Debug, Deserialize)]
struct BucketEntry {
    id: i64,
    #[serde(default)]
    title: Option<String>,
    /// Vikunja orders buckets by a float `position`; we collapse it to
    /// the unsigned section order (display order only, exact value is
    /// immaterial).
    #[serde(default)]
    position: f64,
    /// Kanban WIP limit (`0` = unlimited). Not surfaced in Aperio, but
    /// v2's bucket update is a full replace, so a rename must echo it
    /// back or wipe it.
    #[serde(default)]
    limit: i64,
}

/// One per-view bucket membership of a task, returned with
/// `?expand=buckets` (Vikunja ≥0.24, where a task's bucket lives per
/// kanban *view* rather than on the task itself). We pick the entry
/// whose `project_view_id` matches the project's kanban view.
#[derive(Debug, Default, Deserialize)]
struct TaskBucketRef {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    project_view_id: i64,
}

/// Vikunja Task. Fields we don't surface yet (labels, attachments,
/// repeat_after, reminders, related_tasks) are simply not declared —
/// serde tolerates unknown fields by default.
#[derive(Debug, Default, Deserialize, Serialize)]
struct TaskEntry {
    // Skip a zero id on write. The create body (`new_task_to_body`) carries
    // id 0; sending it is at best noise, and `project_id` below is the real
    // hazard. Reads are unaffected (skip_serializing_if only touches writes).
    #[serde(default, skip_serializing_if = "is_zero")]
    id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default)]
    done: bool,
    /// Fraction complete, 0.0..=1.0 (`0` = untouched, `1` = done). Vikunja's
    /// only "in between" signal — a not-done task with `percent_done > 0` is
    /// how Aperio represents `InProgress` here (Vikunja has no boolean
    /// in-progress state). Always serialized so an update can move it back to
    /// 0 when a task returns to Open.
    #[serde(default)]
    percent_done: f64,
    /// RFC 3339 timestamp; Vikunja emits the sentinel
    /// `"0001-01-01T00:00:00Z"` for "no date".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    done_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    due_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start_date: Option<String>,
    /// Vikunja's own end of the planned span. Together with `start_date` it is
    /// the bar its Gantt view draws, and it is the one native home for a task
    /// span among the sources Aperio speaks to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end_date: Option<String>,
    /// Vikunja priority is 0..=5 with 0 = unset. We map 0–1 → Low,
    /// 2–3 → Medium, 4–5 → High, and write Aperio's enum back as
    /// 1 / 3 / 5.
    #[serde(default)]
    priority: i32,
    // CRITICAL: never serialize a zero project_id. The create endpoint is
    // `PUT /projects/{id}/tasks` — the project comes from the URL path — but
    // current Vikunja also binds `project_id` from the request body and lets
    // it WIN over the path. The body builders set this to 0, so sending it
    // pinned every create to project 0 → "project does not exist" (error
    // 3001). Omitting a zero lets the URL define the project; a real value
    // (e.g. a future move) is still sent. Reads are unaffected.
    #[serde(default, skip_serializing_if = "is_zero")]
    project_id: i64,
    /// Kanban bucket the task sits in, mapped to Aperio's section.
    /// `0` ⇒ ungrouped (Vikunja's "no bucket" sentinel). Vikunja
    /// versions that moved buckets fully per-view may omit this on the
    /// task; serde's default keeps such tasks ungrouped. Read-only for
    /// now — skipped on write so an update never disturbs bucket
    /// placement (section write-back isn't wired yet).
    #[serde(default, skip_serializing_if = "is_zero")]
    bucket_id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hex_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updated: Option<String>,
    /// Recurrence period in SECONDS. Paired with `repeat_mode`. `0` ⇒ no
    /// recurrence. Always serialized (no skip) so an update that clears
    /// recurrence sends `0` and actually clears it server-side.
    #[serde(default)]
    repeat_after: i64,
    /// Recurrence mode: `0` repeat `repeat_after` from the due date,
    /// `1` monthly (period ignored), `2` repeat `repeat_after` from the
    /// completion date. Aperio maps daily/weekly → mode 0 and monthly →
    /// mode 1; see `recurrence_from_vikunja` / `recurrence_to_vikunja`.
    #[serde(default)]
    repeat_mode: i32,
    /// Assignees of the task. Read-only on this struct: Vikunja sets
    /// them via the dedicated `…/assignees` endpoints, so we never send
    /// them in the create/update body (`skip_serializing`).
    #[serde(default, skip_serializing)]
    assignees: Option<Vec<VikunjaUser>>,
    /// Per-view bucket memberships, populated with `?expand=buckets`
    /// (Vikunja ≥0.24). Read-only; used to resolve the task's section
    /// for the project's kanban view. Empty on older servers, which use
    /// the flat `bucket_id` above; v2 may serialize the empty set as
    /// `null` (Go nil slice), hence the null-tolerant deserializer.
    #[serde(
        default,
        skip_serializing,
        deserialize_with = "crate::api::null_as_default"
    )]
    buckets: Vec<TaskBucketRef>,
    /// Task relations, grouped by kind (`models.RelatedTaskMap`). Read-only:
    /// we surface the `parenttask` bucket as `Task.parent_id`; writes go
    /// through the dedicated relations endpoints, never the task body.
    #[serde(default, skip_serializing)]
    related_tasks: Option<RelatedTasks>,
}

/// The slice of Vikunja's `related_tasks` map we consume: the child's
/// pointer(s) at its parent. Other relation kinds (blocking, duplicates,
/// …) are unknown fields serde skips.
#[derive(Debug, Default, Deserialize)]
struct RelatedTasks {
    #[serde(default, deserialize_with = "crate::api::null_as_default")]
    parenttask: Vec<RelatedTaskRef>,
}

/// A related task reduced to its id — the full task rides along in the
/// response, but the parent link only needs the identity.
#[derive(Debug, Default, Deserialize)]
struct RelatedTaskRef {
    #[serde(default)]
    id: i64,
}

// ── Mappers ────────────────────────────────────────────────────────────

fn map_project(entry: ProjectEntry) -> TaskList {
    TaskList {
        color_label: None,
        id: entry.id.to_string(),
        name: entry.title.unwrap_or_else(|| "Project".into()),
        // Vikunja's `hex_color` is a 6-char string without the `#`;
        // ContainerColor expects "#RRGGBB". Empty or whitespace
        // means "no colour set".
        color: entry
            .hex_color
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                let raw = s.trim_start_matches('#');
                cal_core::ContainerColor::native(format!("#{raw}"))
            }),
        default_sound: None,
        embedded_in_calendar: None,
        // Vikunja nests projects; surface the parent so the sidebar can
        // build the tree. `0` is the "top-level" sentinel.
        parent_id: (entry.parent_project_id != 0).then(|| entry.parent_project_id.to_string()),
        read_only: false,
    }
}

fn map_bucket(entry: BucketEntry, list_id: &str) -> Section {
    Section {
        id: entry.id.to_string(),
        list_id: list_id.to_string(),
        name: entry.title.unwrap_or_else(|| "Bucket".into()),
        // Vikunja buckets carry no color of their own.
        color_label: None,
        order: entry.position.max(0.0) as u32,
    }
}

const SECONDS_PER_DAY: i64 = 86_400;
const SECONDS_PER_WEEK: i64 = 604_800;

/// Vikunja recurrence → Aperio. Vikunja stores a plain period
/// (`repeat_after` seconds) with a `repeat_mode`; only the shapes Aperio
/// can express survive:
///   - `repeat_mode == 1` → monthly, interval 1 (the day comes from the
///     task's due date).
///   - otherwise a positive `repeat_after` → weekly when it's a whole
///     number of weeks, else daily when it's a whole number of days.
///
/// Sub-day periods, and `repeat_mode == 2`'s "from completion" anchor,
/// have no task-recurrence equivalent and collapse (the anchor is lost).
/// `None` ⇒ no recurrence.
fn recurrence_from_vikunja(repeat_after: i64, repeat_mode: i32) -> Option<TaskRecurrence> {
    let simple = |frequency, interval: i64| {
        Some(TaskRecurrence {
            frequency,
            interval: interval.max(1) as u32,
            day_of_week: None,
            day_of_month: None,
            end: None,
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        })
    };
    if repeat_mode == 1 {
        return simple(RecurrenceFrequency::Monthly, 1);
    }
    if repeat_after <= 0 {
        return None;
    }
    if repeat_after % SECONDS_PER_WEEK == 0 {
        simple(RecurrenceFrequency::Weekly, repeat_after / SECONDS_PER_WEEK)
    } else if repeat_after % SECONDS_PER_DAY == 0 {
        simple(RecurrenceFrequency::Daily, repeat_after / SECONDS_PER_DAY)
    } else {
        // A period that isn't a whole number of days (e.g. an hourly
        // repeat set in Vikunja directly) can't be shown in Aperio's
        // day-granular task recurrence — leave it unset rather than lie.
        None
    }
}

/// Aperio recurrence → Vikunja `(repeat_after_seconds, repeat_mode)`.
/// Returns `None` for shapes Vikunja can't store (yearly). The task
/// recurrence capability greys those out in the UI, so this is a
/// defensive fallback (e.g. a task carrying a yearly rule from another
/// list). Weekday selection, an explicit day-of-month and the COUNT /
/// UNTIL end modes are likewise dropped (also gated off in the UI):
/// Vikunja's monthly mode just repeats on the due date's day.
fn recurrence_to_vikunja(rec: &TaskRecurrence) -> Option<(i64, i32)> {
    let interval = i64::from(rec.interval.max(1));
    match rec.frequency {
        RecurrenceFrequency::Daily => Some((interval * SECONDS_PER_DAY, 0)),
        RecurrenceFrequency::Weekly => Some((interval * SECONDS_PER_WEEK, 0)),
        RecurrenceFrequency::Monthly => Some((0, 1)),
        RecurrenceFrequency::Yearly => None,
    }
}

fn map_task(entry: TaskEntry, list_id: &str) -> Task {
    // Vikunja has no boolean "in progress"; it exposes `percent_done`. A
    // not-done task with any progress reads as InProgress — so Aperio's
    // three-step check-off round-trips (and a task a user nudged to e.g. 50%
    // in Vikunja's own UI shows as InProgress here too).
    let status = if entry.done {
        TaskStatus::Completed
    } else if entry.percent_done >= 1.0 {
        // Finished, but not done. That combination does not describe work in
        // progress — it is what a REPEATING task looks like the moment after
        // it is ticked off.
        //
        // Vikunja's own recurrence handles the tick: it moves the dates
        // forward and flips `done` back to false, so the task comes round
        // again. What it does NOT do is reset `percent_done`, which Aperio
        // wrote as `1.0` on the way in. So the task returned tomorrow reading
        // "not done, 100%" — and the rule below turned every repeating task,
        // forever after its first completion, into an in-progress one.
        //
        // Read as Open, which is what it is: a fresh instance nobody has
        // touched yet. The cost is a task somebody deliberately parked at
        // exactly 100% in Vikunja's own UI without ticking it, which now reads
        // Open rather than InProgress — a rarer thing than a repeating task,
        // and a smaller lie.
        TaskStatus::Open
    } else if entry.percent_done > 0.0 {
        TaskStatus::InProgress
    } else {
        TaskStatus::Open
    };
    let priority = vikunja_priority_to_aperio(entry.priority);
    let scheduled = entry.start_date.as_deref().and_then(parse_vikunja_datetime);
    let planned_end = entry.end_date.as_deref().and_then(parse_vikunja_datetime);
    let deadline = entry.due_date.as_deref().and_then(parse_vikunja_datetime);
    let completed_at = entry.done_at.as_deref().and_then(parse_vikunja_datetime);
    let created_at = entry
        .created
        .as_deref()
        .and_then(parse_vikunja_datetime)
        .unwrap_or_else(Utc::now);
    let updated_at = entry
        .updated
        .as_deref()
        .and_then(parse_vikunja_datetime)
        .unwrap_or(created_at);

    // DESIGN §9.12: the description carries an Aperio-Extras block for fields
    // Vikunja can't store natively. Strip it back out so the user-facing
    // description stays clean, then overlay the carried fields — the bag's
    // recurrence (when present) is authoritative over Vikunja's lossy
    // repeat_after/repeat_mode projection.
    let (clean_description, extras) = cal_core::extras::extract(entry.description.as_deref());
    let mut recurrence = recurrence_from_vikunja(entry.repeat_after, entry.repeat_mode);
    let mut resurface_date = None;
    let mut moved_from = MovedFrom::default();
    let mut series_id = None;
    let mut effort = cal_core::TaskEffort::default();
    let mut deadline_reminder_days = None;
    if let Some(extras) = &extras {
        cal_core::apply_task_extras(
            extras,
            &mut recurrence,
            &mut resurface_date,
            &mut series_id,
            &mut effort,
            &mut deadline_reminder_days,
            &mut moved_from,
        );
    }

    Task {
        left_out: Vec::new(),
        pending: None,
        was: None,
        original_left_in: None,
        assignees: entry
            .assignees
            .unwrap_or_default()
            .into_iter()
            .map(map_user)
            .collect(),
        id: entry.id.to_string(),
        list_id: list_id.to_string(),
        title: entry.title.unwrap_or_default(),
        description: clean_description.filter(|s| !s.is_empty()),
        status,
        priority,
        effort,
        scheduled_date: scheduled.map(|dt| dt.date_naive()),
        scheduled_time: scheduled.map(|dt| dt.time()).filter(non_midnight),
        // A block lives on one day here. An `end_date` on a LATER day is a
        // Gantt bar spanning days, which Aperio's task model has no room for
        // and which would draw as a nonsense block, so only a same-day end is
        // taken and the rest is left where it is rather than truncated.
        scheduled_end_time: match (scheduled, planned_end) {
            (Some(start), Some(end)) if end.date_naive() == start.date_naive() && end > start => {
                Some(end.time())
            }
            _ => None,
        },
        deadline_date: deadline.map(|dt| dt.date_naive()),
        deadline_time: deadline.map(|dt| dt.time()).filter(non_midnight),
        deadline_reminder_days,
        // Reminders are intentionally dropped on read; documented in the
        // module preamble. Recurrence round-trips the shapes Vikunja can
        // store (daily/weekly periods + monthly) plus the on-demand axes
        // carried in the extras block.
        recurrence,
        // Subtask link: the child's `parenttask` relation → parent_id.
        // Vikunja doesn't enforce a single parent, so take the first
        // usable entry rather than giving up on a zero-id placeholder.
        parent_id: entry
            .related_tasks
            .as_ref()
            .and_then(|r| r.parenttask.iter().find(|t| t.id != 0))
            .map(|t| t.id.to_string()),
        resurface_date,
        moved_from,
        series_id,
        // Kanban bucket → section. `0` is Vikunja's "no bucket".
        section_id: (entry.bucket_id != 0).then(|| entry.bucket_id.to_string()),
        color_label: None,
        reminders: Vec::new(),
        sound: None,
        created_at,
        updated_at,
        completed_at,
        // Vikunja doesn't emit an ETag — we rely on the
        // last-writer-wins behaviour the REST API documents.
        etag: None,
    }
}

/// DESIGN §9.12: fold the Aperio-only fields (on-demand recurrence axes,
/// `resurface_date`, `series_id`) into a visible extras block on the
/// description, and decide what — if anything — to put in Vikunja's own
/// recurrence fields. A plain scheduled rule projects to native
/// `repeat_after/repeat_mode`; anything with a non-native aspect rides the
/// bag instead, so Vikunja's own scheduler doesn't fight Aperio's spawner.
fn vikunja_body_extras(
    description: Option<&str>,
    recurrence: Option<&TaskRecurrence>,
    (resurface_date, moved_from): (Option<NaiveDate>, MovedFrom),
    series_id: Option<&str>,
    effort: cal_core::TaskEffort,
    deadline_reminder_days: Option<i64>,
    op: &str,
) -> (Option<String>, i64, i32) {
    let extras = cal_core::extras_for_task(
        recurrence,
        resurface_date,
        series_id,
        effort,
        deadline_reminder_days,
        moved_from,
    );
    let description = cal_core::extras::embed(description, &extras).filter(|s| !s.is_empty());
    let native = recurrence.filter(|r| !cal_core::recurrence_needs_extras(r));
    let (repeat_after, repeat_mode) = recurrence_body(native, op);
    (description, repeat_after, repeat_mode)
}

/// Vikunja's `percent_done` for an Aperio status. Vikunja has no boolean
/// in-progress state, so InProgress rides `percent_done` (any non-zero
/// fraction reads back as InProgress); Open/Cancelled are 0, Completed is 1
/// (Vikunja also sets it from `done`, but we send it explicitly so an update
/// that moves a task Open ⇄ InProgress ⇄ Completed is deterministic).
///
/// `repeats` is the exception, and it is about what happens AFTER the write.
/// Ticking off a repeating task does not leave it done: Vikunja's recurrence
/// moves the dates forward and flips `done` back to false. It does not touch
/// `percent_done`, so whatever we send survives onto the next instance — and a
/// fresh instance nobody has started must not arrive carrying progress. So a
/// completion that will immediately come round again writes 0.
///
/// It is `done` that records the completion, and `map_task` reads that first;
/// the zero is invisible for as long as the task is actually done.
fn status_percent_done(status: TaskStatus, repeats: bool) -> f64 {
    match status {
        TaskStatus::InProgress => 0.5,
        TaskStatus::Completed if repeats => 0.0,
        TaskStatus::Completed => 1.0,
        TaskStatus::Open | TaskStatus::Cancelled => 0.0,
    }
}

fn new_task_to_body(new: &NewTask) -> TaskEntry {
    let (description, repeat_after, repeat_mode) = vikunja_body_extras(
        new.description.as_deref(),
        new.recurrence.as_ref(),
        (new.resurface_date, new.moved_from),
        new.series_id.as_deref(),
        new.effort,
        new.deadline_reminder_days,
        "create",
    );
    if !new.reminders.is_empty() {
        tracing::warn!(
            "Vikunja adapter dropping reminders on create — Vikunja's reminders[] schema not surfaced yet",
        );
    }
    // NB: `parent_id` is deliberately NOT part of the body — subtasks are
    // relations, linked by `create_task` via `set_parent_relation` after
    // the task exists.
    TaskEntry {
        id: 0,
        title: Some(new.title.clone()),
        description,
        done: matches!(new.status, TaskStatus::Completed),
        percent_done: status_percent_done(new.status, repeat_after != 0),
        done_at: None,
        due_date: combine_date_time(new.deadline_date, new.deadline_time),
        start_date: combine_date_time(new.scheduled_date, new.scheduled_time),
        // Keyed off the END, not the date: `combine_date_time` substitutes
        // midnight for a missing time, so keying off the date shipped an
        // `end_date` at 00:00 on every scheduled task without a block — an end
        // nine hours before its start, in the user's own Vikunja, invisible
        // from inside Aperio because the read guard rejects it again.
        end_date: new
            .scheduled_end_time
            .and_then(|end| combine_date_time(new.scheduled_date, Some(end))),
        priority: aperio_priority_to_vikunja(new.priority),
        project_id: 0,
        bucket_id: 0,
        hex_color: None,
        created: None,
        updated: None,
        repeat_after,
        repeat_mode,
        assignees: None,
        buckets: Vec::new(),
        related_tasks: None,
    }
}

/// Resolve the `(repeat_after, repeat_mode)` to put in a task body.
/// `None` recurrence (and any rule Vikunja can't store) sends `0/0`,
/// which clears recurrence server-side. A set-but-unsupported shape
/// (yearly) only reaches here from a rule that originated elsewhere —
/// the recurrence capability greys it out in the UI — so we drop it with
/// a warn rather than approximate it.
fn recurrence_body(rec: Option<&TaskRecurrence>, op: &str) -> (i64, i32) {
    match rec {
        None => (0, 0),
        Some(r) => recurrence_to_vikunja(r).unwrap_or_else(|| {
            tracing::warn!(
                "Vikunja adapter dropping unsupported recurrence on {op} — only daily / weekly / monthly round-trip",
            );
            (0, 0)
        }),
    }
}

fn task_to_body(task: &Task) -> TaskEntry {
    let (description, repeat_after, repeat_mode) = vikunja_body_extras(
        task.description.as_deref(),
        task.recurrence.as_ref(),
        (task.resurface_date, task.moved_from),
        task.series_id.as_deref(),
        task.effort,
        task.deadline_reminder_days,
        "update",
    );
    if !task.reminders.is_empty() {
        tracing::warn!(
            "Vikunja adapter dropping reminders on update — Vikunja's reminders[] schema not surfaced yet",
        );
    }
    // NB: `parent_id` is deliberately NOT part of the body — subtasks are
    // relations, reconciled by `update_task` via the relations endpoints.
    TaskEntry {
        id: parse_id(&task.id, "task id").unwrap_or(0),
        title: Some(task.title.clone()),
        description,
        done: matches!(task.status, TaskStatus::Completed),
        percent_done: status_percent_done(task.status, repeat_after != 0),
        // We never write `done_at` ourselves — Vikunja sets it
        // server-side when `done` flips to true.
        done_at: None,
        due_date: combine_date_time(task.deadline_date, task.deadline_time),
        start_date: combine_date_time(task.scheduled_date, task.scheduled_time),
        // Keyed off the END, not the date: `combine_date_time` substitutes
        // midnight for a missing time, so keying off the date shipped an
        // `end_date` at 00:00 on every scheduled task without a block — an end
        // nine hours before its start, in the user's own Vikunja, invisible
        // from inside Aperio because the read guard rejects it again.
        end_date: task
            .scheduled_end_time
            .and_then(|end| combine_date_time(task.scheduled_date, Some(end))),
        priority: aperio_priority_to_vikunja(task.priority),
        project_id: parse_id(&task.list_id, "task list id").unwrap_or(0),
        bucket_id: 0,
        hex_color: None,
        created: None,
        updated: None,
        repeat_after,
        repeat_mode,
        assignees: None,
        buckets: Vec::new(),
        related_tasks: None,
    }
}

// ── Priority mapping ───────────────────────────────────────────────────

/// Vikunja 0..=5 → Aperio Low/Medium/High. The thresholds match
/// Vikunja's own UI labelling (Low/Medium/High at 2/3/4 with 0–1
/// shown as "no priority"); we collapse the bottom band to Low so
/// the round-trip preserves the user-visible bucket.
// Vikunja's scale is 0=Unset, 1=Low, 2=Medium, 3=High, 4=Urgent, 5=DO NOW.
// Map by matching LABELS, not by spreading across the range: an earlier
// version mapped Medium→3 and High→5, so an Aperio "Medium" task showed up
// in Vikunja as "High" (and "High" as "DO NOW"). Aperio has three levels, so
// Vikunja's Urgent/DO NOW collapse to High on read (and write back as High);
// Unset reads as Low.
fn vikunja_priority_to_aperio(raw: i32) -> TaskPriority {
    match raw {
        i32::MIN..=1 => TaskPriority::Low,
        2 => TaskPriority::Medium,
        _ => TaskPriority::High,
    }
}

fn aperio_priority_to_vikunja(p: TaskPriority) -> i32 {
    match p {
        TaskPriority::Low => 1,
        TaskPriority::Medium => 2,
        TaskPriority::High => 3,
    }
}

// ── Date handling ──────────────────────────────────────────────────────

/// Parse a Vikunja datetime, returning `None` for the
/// `0001-01-01T00:00:00Z` sentinel Vikunja emits for "unset". We
/// guard with `< 1900` rather than an exact string match because
/// some Vikunja versions emit `+00:00` instead of `Z`.
fn parse_vikunja_datetime(raw: &str) -> Option<DateTime<Utc>> {
    let dt = DateTime::parse_from_rfc3339(raw).ok()?;
    if dt.year() < 1900 {
        return None;
    }
    Some(dt.with_timezone(&Utc))
}

/// Combine an Aperio date + optional time into a Vikunja-style
/// RFC 3339 datetime string, returning `None` when the date is
/// absent so the caller's `skip_serializing_if` strips the field
/// entirely. Returning the `0001-01-01` sentinel is the alternative
/// — same wire effect — but omitting the field is cleaner when the
/// API contract supports it (Vikunja does).
fn combine_date_time(date: Option<NaiveDate>, time: Option<NaiveTime>) -> Option<String> {
    let d = date?;
    let t = time.unwrap_or_else(|| NaiveTime::from_hms_opt(0, 0, 0).unwrap());
    let naive = d.and_time(t);
    let utc = Utc.from_utc_datetime(&naive);
    Some(utc.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

fn non_midnight(t: &NaiveTime) -> bool {
    *t != NaiveTime::from_hms_opt(0, 0, 0).unwrap()
}

/// `skip_serializing_if` predicate for the read-only `bucket_id` slot.
fn is_zero(n: &i64) -> bool {
    *n == 0
}

// ── Helpers ────────────────────────────────────────────────────────────

fn parse_id(raw: &str, what: &'static str) -> VikunjaResult<i64> {
    raw.parse::<i64>().map_err(|_| {
        VikunjaError::Config(format!("{what} must be a positive integer, got '{raw}'"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mockito::Server;

    /// A client pinned to the v1 surface. The suite below predates the
    /// version probe and mocks `/api/v1/...` paths verbatim; pinning keeps
    /// every mock exact instead of prefixing a probe response to each test.
    /// The v2 behaviour has its own suite at the bottom of this module.
    fn fixture_client(server_url: &str) -> VikunjaClient {
        VikunjaClient::with_api_version(
            server_url,
            "test-token".into(),
            reqwest::Client::new(),
            crate::api::ApiVersion::V1,
        )
        .expect("fixture client")
    }

    /// A client pinned to the v2 surface — mocks use `/api/v2/...` paths.
    fn fixture_client_v2(server_url: &str) -> VikunjaClient {
        VikunjaClient::with_api_version(
            server_url,
            "test-token".into(),
            reqwest::Client::new(),
            crate::api::ApiVersion::V2,
        )
        .expect("fixture client")
    }

    // ── Priority mapping ───────────────────────────────────────

    #[test]
    fn priority_maps_by_label() {
        // Vikunja: 0 Unset, 1 Low, 2 Medium, 3 High, 4 Urgent, 5 DO NOW.
        assert_eq!(vikunja_priority_to_aperio(0), TaskPriority::Low); // unset → floor
        assert_eq!(vikunja_priority_to_aperio(1), TaskPriority::Low);
        assert_eq!(vikunja_priority_to_aperio(2), TaskPriority::Medium);
        assert_eq!(vikunja_priority_to_aperio(3), TaskPriority::High);
        assert_eq!(vikunja_priority_to_aperio(4), TaskPriority::High); // Urgent → High
        assert_eq!(vikunja_priority_to_aperio(5), TaskPriority::High); // DO NOW → High

        // Aperio's three levels map onto the SAME-labelled Vikunja values —
        // Medium → 2 (Medium), not 3 (which Vikunja labels "High").
        assert_eq!(aperio_priority_to_vikunja(TaskPriority::Low), 1);
        assert_eq!(aperio_priority_to_vikunja(TaskPriority::Medium), 2);
        assert_eq!(aperio_priority_to_vikunja(TaskPriority::High), 3);

        // The three Aperio levels round-trip exactly.
        for p in [TaskPriority::Low, TaskPriority::Medium, TaskPriority::High] {
            assert_eq!(vikunja_priority_to_aperio(aperio_priority_to_vikunja(p)), p);
        }
    }

    // ── Date helpers ───────────────────────────────────────────

    #[test]
    fn parse_drops_sentinel_dates() {
        assert!(parse_vikunja_datetime("0001-01-01T00:00:00Z").is_none());
        assert!(parse_vikunja_datetime("not-a-date").is_none());
    }

    #[test]
    fn parse_accepts_real_dates() {
        let dt = parse_vikunja_datetime("2026-05-22T14:00:00Z").unwrap();
        assert_eq!(dt.year(), 2026);
        assert_eq!(dt.month(), 5);
        assert_eq!(dt.day(), 22);
    }

    #[test]
    fn combine_date_time_emits_iso_for_date_only() {
        let d = Some(NaiveDate::from_ymd_opt(2026, 5, 22).unwrap());
        assert_eq!(
            combine_date_time(d, None).as_deref(),
            Some("2026-05-22T00:00:00Z"),
        );
    }

    #[test]
    fn combine_date_time_includes_time_when_set() {
        let d = Some(NaiveDate::from_ymd_opt(2026, 5, 22).unwrap());
        let t = Some(NaiveTime::from_hms_opt(14, 30, 0).unwrap());
        assert_eq!(
            combine_date_time(d, t).as_deref(),
            Some("2026-05-22T14:30:00Z"),
        );
    }

    #[test]
    fn combine_date_time_returns_none_without_date() {
        assert_eq!(combine_date_time(None, None), None);
        // Time alone is meaningless without a date — Aperio's data
        // model enforces this too via the CHECK constraint, but we
        // defend in depth here.
        let t = Some(NaiveTime::from_hms_opt(14, 30, 0).unwrap());
        assert_eq!(combine_date_time(None, t), None);
    }

    // ── map_project ───────────────────────────────────────────

    #[test]
    fn map_project_carries_hex_color() {
        let list = map_project(ProjectEntry {
            id: 42,
            title: Some("Work".into()),
            hex_color: Some("ff8800".into()),
            parent_project_id: 0,
        });
        assert_eq!(list.id, "42");
        assert_eq!(list.name, "Work");
        assert_eq!(list.color.as_ref().map(|c| c.hex.as_str()), Some("#ff8800"),);
    }

    #[test]
    fn map_project_defaults_title_when_missing() {
        let list = map_project(ProjectEntry {
            id: 1,
            title: None,
            hex_color: None,
            parent_project_id: 0,
        });
        assert_eq!(list.name, "Project");
        assert!(list.color.is_none());
    }

    #[test]
    fn map_project_handles_hex_with_leading_hash() {
        let list = map_project(ProjectEntry {
            id: 1,
            title: Some("Stuff".into()),
            hex_color: Some("#abcdef".into()),
            parent_project_id: 0,
        });
        assert_eq!(list.color.unwrap().hex, "#abcdef");
    }

    // ── the planned block ─────────────────────────────────────

    #[test]
    fn a_same_day_end_date_becomes_the_planned_block() {
        let entry = TaskEntry {
            id: 1,
            title: Some("Deep work".into()),
            start_date: Some("2026-08-12T09:00:00Z".into()),
            end_date: Some("2026-08-12T10:30:00Z".into()),
            ..Default::default()
        };
        let task = map_task(entry, "L1");
        assert_eq!(
            task.scheduled_time,
            Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
        );
        assert_eq!(
            task.scheduled_end_time,
            Some(NaiveTime::from_hms_opt(10, 30, 0).unwrap()),
        );
    }

    #[test]
    fn an_end_date_on_a_later_day_is_left_where_it_is() {
        // A multi-day Gantt bar is a shape this task model has no room for.
        // Truncating it to the first day would misreport the plan, so the
        // block is simply not taken.
        let entry = TaskEntry {
            id: 1,
            title: Some("Sprint".into()),
            start_date: Some("2026-08-12T09:00:00Z".into()),
            end_date: Some("2026-08-15T10:30:00Z".into()),
            ..Default::default()
        };
        assert_eq!(map_task(entry, "L1").scheduled_end_time, None);
    }

    #[test]
    fn a_block_is_written_back_to_end_date() {
        let mut nt = sample_new_task();
        nt.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap());
        nt.scheduled_time = Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        nt.scheduled_end_time = Some(NaiveTime::from_hms_opt(10, 30, 0).unwrap());
        let body = new_task_to_body(&nt);
        assert_eq!(body.end_date.as_deref(), Some("2026-08-12T10:30:00Z"));
    }

    // ── map_task ──────────────────────────────────────────────

    #[test]
    fn map_task_pulls_dates_into_separate_slots() {
        let entry = TaskEntry {
            assignees: None,
            buckets: Vec::new(),
            id: 99,
            title: Some("Submit invoice".into()),
            description: Some("Q2".into()),
            done: false,
            done_at: None,
            due_date: Some("2026-05-25T12:00:00Z".into()),
            start_date: Some("2026-05-22T00:00:00Z".into()),
            priority: 4,
            project_id: 7,
            bucket_id: 0,
            hex_color: None,
            created: Some("2026-05-01T10:00:00Z".into()),
            updated: Some("2026-05-02T11:00:00Z".into()),
            ..Default::default()
        };
        let task = map_task(entry, "7");
        assert_eq!(task.id, "99");
        assert_eq!(task.list_id, "7");
        assert_eq!(task.title, "Submit invoice");
        assert_eq!(task.description.as_deref(), Some("Q2"));
        assert_eq!(task.status, TaskStatus::Open);
        assert_eq!(task.priority, TaskPriority::High);
        assert_eq!(
            task.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 5, 22).unwrap()),
        );
        // Start date had midnight — we drop the time so the UI
        // treats it as a date-only "do it on" marker.
        assert!(task.scheduled_time.is_none());
        assert_eq!(
            task.deadline_date,
            Some(NaiveDate::from_ymd_opt(2026, 5, 25).unwrap()),
        );
        assert_eq!(
            task.deadline_time,
            Some(NaiveTime::from_hms_opt(12, 0, 0).unwrap()),
        );
    }

    #[test]
    fn map_task_marks_completed_when_done() {
        let entry = TaskEntry {
            assignees: None,
            buckets: Vec::new(),
            id: 1,
            title: Some("Done".into()),
            description: None,
            done: true,
            done_at: Some("2026-05-22T15:00:00Z".into()),
            due_date: None,
            start_date: None,
            priority: 0,
            project_id: 1,
            bucket_id: 0,
            hex_color: None,
            created: Some("2026-05-20T10:00:00Z".into()),
            updated: Some("2026-05-22T15:00:00Z".into()),
            ..Default::default()
        };
        let task = map_task(entry, "1");
        assert_eq!(task.status, TaskStatus::Completed);
        assert!(task.completed_at.is_some());
        // Priority 0 collapses to Low (the "no priority" bucket
        // round-trips to a real Aperio value).
        assert_eq!(task.priority, TaskPriority::Low);
    }

    /// A repeating task that has just been ticked off comes back from Vikunja
    /// as "not done, 100%" — the dates moved on, `done` flipped back, and
    /// `percent_done` was left where the completion put it.
    ///
    /// That is a brand-new instance nobody has touched, and it has to read
    /// Open. It used to read InProgress, so every repeating task was marked as
    /// being worked on from its first completion onwards, for good.
    #[test]
    fn map_task_reads_a_repeated_tasks_leftover_progress_as_open() {
        let repeated = TaskEntry {
            id: 8,
            title: Some("Bins out".into()),
            done: false,
            percent_done: 1.0,
            // Weekly — the shape that makes Vikunja re-open the task.
            repeat_after: 7 * 24 * 60 * 60,
            project_id: 1,
            ..Default::default()
        };
        assert_eq!(map_task(repeated, "1").status, TaskStatus::Open);

        // And a NON-repeating row in the same state reads the same way. The
        // rule is about the combination "finished but not done", not about the
        // repeat: it never describes work in progress.
        let stray = TaskEntry {
            id: 9,
            title: Some("Odd".into()),
            done: false,
            percent_done: 1.0,
            project_id: 1,
            ..Default::default()
        };
        assert_eq!(map_task(stray, "1").status, TaskStatus::Open);
    }

    /// Completing a REPEATING task writes zero progress, because the value
    /// outlives the completion: Vikunja reopens the task and keeps whatever
    /// `percent_done` we sent. `done` is what records the completion, and it
    /// is read first.
    #[test]
    fn completing_a_repeating_task_leaves_no_progress_behind() {
        assert_eq!(status_percent_done(TaskStatus::Completed, true), 0.0);
        // A one-off keeps the honest 1.0 — nothing reopens it.
        assert_eq!(status_percent_done(TaskStatus::Completed, false), 1.0);
        // Everything else is unchanged by the repeat.
        assert_eq!(status_percent_done(TaskStatus::InProgress, true), 0.5);
        assert_eq!(status_percent_done(TaskStatus::InProgress, false), 0.5);
        assert_eq!(status_percent_done(TaskStatus::Open, true), 0.0);
    }

    #[test]
    fn map_task_reads_percent_done_as_in_progress() {
        // Vikunja has no boolean in-progress state; a not-done task with any
        // progress reads as InProgress so the three-step check-off round-trips.
        let entry = TaskEntry {
            id: 5,
            title: Some("Doing".into()),
            done: false,
            percent_done: 0.5,
            project_id: 1,
            ..Default::default()
        };
        assert_eq!(map_task(entry, "1").status, TaskStatus::InProgress);

        // `done` wins over any percent: a completed task is Completed even if
        // percent_done is mid-range.
        let done = TaskEntry {
            id: 6,
            title: Some("Finished".into()),
            done: true,
            percent_done: 0.5,
            project_id: 1,
            ..Default::default()
        };
        assert_eq!(map_task(done, "1").status, TaskStatus::Completed);

        // Zero progress + not done = Open.
        let open = TaskEntry {
            id: 7,
            title: Some("Untouched".into()),
            done: false,
            percent_done: 0.0,
            project_id: 1,
            ..Default::default()
        };
        assert_eq!(map_task(open, "1").status, TaskStatus::Open);
    }

    #[test]
    fn body_maps_in_progress_to_percent_done() {
        let mut new = new_task_min("Start it");
        new.status = TaskStatus::InProgress;
        let body = new_task_to_body(&new);
        assert!(!body.done);
        assert!(body.percent_done > 0.0);

        // The update body clears percent back to 0 when a task returns to Open.
        let mut task = task_fixture("9", "1", None);
        task.status = TaskStatus::Open;
        let body = task_to_body(&task);
        assert!(!body.done);
        assert_eq!(body.percent_done, 0.0);

        // Completed → done true.
        let mut task = task_fixture("9", "1", None);
        task.status = TaskStatus::Completed;
        let body = task_to_body(&task);
        assert!(body.done);
    }

    #[test]
    fn map_task_drops_sentinel_dates() {
        let entry = TaskEntry {
            assignees: None,
            buckets: Vec::new(),
            id: 1,
            title: Some("No dates".into()),
            description: None,
            done: false,
            done_at: None,
            due_date: Some("0001-01-01T00:00:00Z".into()),
            start_date: Some("0001-01-01T00:00:00Z".into()),
            priority: 0,
            project_id: 1,
            bucket_id: 0,
            hex_color: None,
            created: None,
            updated: None,
            ..Default::default()
        };
        let task = map_task(entry, "1");
        assert!(task.scheduled_date.is_none());
        assert!(task.deadline_date.is_none());
    }

    #[test]
    fn extras_block_round_trips_backlog_recurrence() {
        use cal_core::{MonthDay, RecurrenceAnchor, RecurrenceEnd, RecurrencePlacement};
        // A seasonal backlog task — no native Vikunja recurrence expresses it.
        let mut task = task_fixture("7", "3", None);
        task.description = Some("Swap shoes".into());
        task.recurrence = Some(TaskRecurrence {
            frequency: RecurrenceFrequency::Yearly,
            interval: 1,
            day_of_week: None,
            day_of_month: None,
            end: Some(RecurrenceEnd::Never),
            anchor: RecurrenceAnchor::FromCompletion,
            placement: RecurrencePlacement::Backlog,
            fixed_dates: Some(vec![
                MonthDay { month: 4, day: 1 },
                MonthDay { month: 10, day: 1 },
            ]),
        });
        task.resurface_date = Some(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap());
        task.series_id = Some("series-shoes".into());

        let body = task_to_body(&task);
        // User text + an Aperio block; native recurrence stays cleared so
        // Vikunja's scheduler doesn't double-spawn the backlog task.
        let desc = body.description.clone().unwrap();
        assert!(desc.starts_with("Swap shoes"));
        assert!(desc.contains("aperio:1:"));
        assert_eq!(body.repeat_after, 0);
        assert_eq!(body.repeat_mode, 0);

        // Read the body back as if the server echoed it.
        let entry = TaskEntry {
            id: 7,
            title: Some("Swap shoes".into()),
            description: body.description,
            repeat_after: body.repeat_after,
            repeat_mode: body.repeat_mode,
            ..Default::default()
        };
        let restored = map_task(entry, "3");
        assert_eq!(restored.description.as_deref(), Some("Swap shoes"));
        assert_eq!(restored.recurrence, task.recurrence);
        assert_eq!(restored.resurface_date, task.resurface_date);
        assert_eq!(restored.series_id.as_deref(), Some("series-shoes"));
    }

    #[test]
    fn plain_scheduled_recurrence_stays_in_native_fields() {
        // A daily rule has no non-native aspect, so it rides Vikunja's own
        // repeat fields and leaves the description block-free.
        let mut task = task_fixture("7", "3", None);
        task.description = Some("Standup".into());
        task.recurrence = Some(TaskRecurrence {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            day_of_week: None,
            day_of_month: None,
            end: None,
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        });
        let body = task_to_body(&task);
        assert_eq!(body.description.as_deref(), Some("Standup"));
        assert!(body.repeat_after > 0, "daily period rides the native field");
    }

    #[test]
    fn recurrence_maps_the_shapes_vikunja_can_store() {
        let rule = |frequency, interval| TaskRecurrence {
            frequency,
            interval,
            day_of_week: None,
            day_of_month: None,
            end: None,
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        };
        // Aperio → Vikunja: daily/weekly become a seconds period (mode 0),
        // monthly uses Vikunja's monthly mode, yearly can't be stored.
        assert_eq!(
            recurrence_to_vikunja(&rule(RecurrenceFrequency::Daily, 3)),
            Some((3 * 86_400, 0)),
        );
        assert_eq!(
            recurrence_to_vikunja(&rule(RecurrenceFrequency::Weekly, 2)),
            Some((2 * 604_800, 0)),
        );
        assert_eq!(
            recurrence_to_vikunja(&rule(RecurrenceFrequency::Monthly, 1)),
            Some((0, 1)),
        );
        assert_eq!(
            recurrence_to_vikunja(&rule(RecurrenceFrequency::Yearly, 1)),
            None,
        );

        // Vikunja → Aperio: mode 1 → monthly; a weekly multiple → weekly;
        // a day multiple → daily; mode 2 keeps the interval (anchor lost);
        // sub-day / none → no recurrence.
        assert_eq!(
            recurrence_from_vikunja(0, 1).map(|r| r.frequency),
            Some(RecurrenceFrequency::Monthly),
        );
        let weekly = recurrence_from_vikunja(2 * 604_800, 0).expect("weekly");
        assert_eq!(weekly.frequency, RecurrenceFrequency::Weekly);
        assert_eq!(weekly.interval, 2);
        let daily = recurrence_from_vikunja(3 * 86_400, 2).expect("daily");
        assert_eq!(daily.frequency, RecurrenceFrequency::Daily);
        assert_eq!(daily.interval, 3);
        assert!(recurrence_from_vikunja(0, 0).is_none());
        assert!(recurrence_from_vikunja(3_600, 0).is_none());
    }

    #[test]
    fn new_task_body_carries_and_clears_recurrence() {
        let mut new = sample_new_task();
        new.recurrence = Some(TaskRecurrence {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            day_of_week: None,
            day_of_month: None,
            end: None,
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        });
        let body = new_task_to_body(&new);
        assert_eq!(body.repeat_after, 86_400);
        assert_eq!(body.repeat_mode, 0);
        // Clearing recurrence sends 0/0 so Vikunja actually drops it.
        new.recurrence = None;
        let cleared = new_task_to_body(&new);
        assert_eq!(cleared.repeat_after, 0);
        assert_eq!(cleared.repeat_mode, 0);
    }

    // ── Body shape (NewTask → wire) ────────────────────────────

    fn sample_new_task() -> NewTask {
        NewTask {
            keep_what_landed: false,
            assignees: Vec::new(),
            title: "Buy bread".into(),
            description: Some("Bakery".into()),
            status: TaskStatus::Open,
            priority: TaskPriority::High,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date: Some(NaiveDate::from_ymd_opt(2026, 5, 22).unwrap()),
            scheduled_time: Some(NaiveTime::from_hms_opt(8, 0, 0).unwrap()),
            scheduled_end_time: None,
            deadline_date: Some(NaiveDate::from_ymd_opt(2026, 5, 23).unwrap()),
            deadline_time: None,
            recurrence: None,
            parent_id: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            key: None,
        }
    }

    #[test]
    fn new_task_body_serialises_both_date_slots() {
        let body = new_task_to_body(&sample_new_task());
        assert_eq!(body.title.as_deref(), Some("Buy bread"));
        assert_eq!(body.start_date.as_deref(), Some("2026-05-22T08:00:00Z"));
        assert_eq!(body.due_date.as_deref(), Some("2026-05-23T00:00:00Z"));
        // sample_new_task() is High → Vikunja 3 ("High"), not 5 ("DO NOW").
        assert_eq!(body.priority, 3);
        assert!(!body.done);
    }

    #[test]
    fn new_task_body_omits_empty_date_slots_on_serialise() {
        let mut nt = sample_new_task();
        nt.scheduled_date = None;
        nt.scheduled_time = None;
        nt.deadline_date = None;
        nt.deadline_time = None;
        let body = new_task_to_body(&nt);
        // Round-trip through serde_json and check the keys aren't
        // present — that's what `skip_serializing_if` guarantees.
        let json = serde_json::to_value(&body).unwrap();
        assert!(json.get("start_date").is_none());
        assert!(json.get("due_date").is_none());
    }

    // ── End-to-end via mockito ────────────────────────────────

    #[tokio::test]
    async fn delete_round_trips_against_200() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("DELETE", "/api/v1/tasks/42")
            .with_status(200)
            .with_body(r#"{"message":"Successfully deleted."}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        delete_task(&client, "42").await.unwrap();
    }

    // ── Member sharing body ────────────────────────────────────

    #[test]
    fn share_body_sends_username_and_permission_keys() {
        // v1: current Vikunja keys the share on `username` + `permission`;
        // older servers read `user_id` + `right`. We send both names for
        // each — sending only the old names left the user unresolved
        // (error 1005) and the level stuck at Read.
        let body = share_user_body(
            "alice",
            Some(MemberRight::Write),
            crate::api::ApiVersion::V1,
        );
        assert_eq!(body["username"], "alice");
        assert_eq!(body["user_id"], "alice");
        assert_eq!(body["permission"], 1);
        assert_eq!(body["right"], 1);

        // v2's strict schema (additionalProperties: false) rejects the
        // legacy keys with 422 — only the current pair may go out.
        let body = share_user_body(
            "alice",
            Some(MemberRight::Write),
            crate::api::ApiVersion::V2,
        );
        assert_eq!(
            body,
            serde_json::json!({ "username": "alice", "permission": 1 }),
        );
    }

    #[test]
    fn permission_body_sends_both_level_keys() {
        let admin = member_permission_body(MemberRight::Admin, crate::api::ApiVersion::V1);
        assert_eq!(admin["permission"], 2);
        assert_eq!(admin["right"], 2);
        let read = member_permission_body(MemberRight::Read, crate::api::ApiVersion::V1);
        assert_eq!(read["permission"], 0);
        assert_eq!(read["right"], 0);

        // v2: `right` would 422 against the strict schema.
        let admin = member_permission_body(MemberRight::Admin, crate::api::ApiVersion::V2);
        assert_eq!(admin, serde_json::json!({ "permission": 2 }));
    }

    #[test]
    fn member_reads_back_permission_field() {
        // A current-server row uses `permission`; a legacy row uses
        // `right`. Both must map to the same level.
        let modern: ProjectUserEntry =
            serde_json::from_str(r#"{"id":3,"username":"bob","permission":2}"#).unwrap();
        assert_eq!(modern.permission, 2);
        let legacy: ProjectUserEntry =
            serde_json::from_str(r#"{"id":3,"username":"bob","right":1}"#).unwrap();
        assert_eq!(legacy.permission, 1);
    }

    #[tokio::test]
    async fn add_member_puts_username_in_body() {
        let mut server = Server::new_async().await;
        let m = server
            .mock("PUT", "/api/v1/projects/7/users")
            // The mock only matches when the request body carries the
            // `username` field — i.e. the 1005 regression is fixed.
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"username":"alice"}"#.into(),
            ))
            .with_status(200)
            .with_body(r#"{"id":1,"username":"alice","right":1}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        add_task_list_member(&client, "7", "alice", Some(MemberRight::Write))
            .await
            .unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn delete_surfaces_404_as_http_error() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("DELETE", "/api/v1/tasks/9999")
            .with_status(404)
            .with_body(r#"{"code":40400,"message":"Task not found"}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let err = delete_task(&client, "9999").await.unwrap_err();
        match err {
            VikunjaError::Http { status, .. } => assert_eq!(status, 404),
            other => panic!("expected Http, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn list_task_lists_decodes_projects() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v1/projects?page=1&per_page=50")
            .with_status(200)
            .with_body(
                r#"[{"id":1,"title":"Inbox","hex_color":""},{"id":2,"title":"Work","hex_color":"ff8800"}]"#,
            )
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let lists = list_task_lists(&client).await.unwrap();
        assert_eq!(lists.len(), 2);
        assert_eq!(lists[0].id, "1");
        assert_eq!(lists[0].name, "Inbox");
        assert!(lists[0].color.is_none());
        assert_eq!(lists[1].id, "2");
        assert_eq!(lists[1].color.as_ref().unwrap().hex, "#ff8800");
    }

    #[tokio::test]
    async fn get_tasks_decodes_response() {
        let mut server = Server::new_async().await;
        // No kanban view → the per-view bucket stitch degrades and we
        // read the flat `bucket_id` (older-server / section-less path).
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body("[]")
            .create_async()
            .await;
        let _m = server
            .mock(
                "GET",
                "/api/v1/projects/3/tasks?page=1&per_page=50&expand=buckets",
            )
            .with_status(200)
            .with_body(
                r#"[{"id":7,"title":"One","done":false,"priority":3,"project_id":3},{"id":8,"title":"Two","done":true,"priority":0,"project_id":3}]"#,
            )
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let tasks = get_tasks(&client, "3").await.unwrap();
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].title, "One");
        assert_eq!(tasks[0].status, TaskStatus::Open);
        // Vikunja priority 3 is "High".
        assert_eq!(tasks[0].priority, TaskPriority::High);
        assert_eq!(tasks[1].status, TaskStatus::Completed);
    }

    #[tokio::test]
    async fn unauthorised_surfaces_as_http_401() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v1/projects?page=1&per_page=50")
            .with_status(401)
            .with_body(r#"{"code":401,"message":"missing or invalid token"}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let err = list_task_lists(&client).await.unwrap_err();
        match err {
            VikunjaError::Http { status, .. } => assert_eq!(status, 401),
            other => panic!("expected Http, got {other:?}"),
        }
    }

    #[test]
    fn parse_id_rejects_garbage() {
        let err = parse_id("not-a-number", "task id").unwrap_err();
        match err {
            VikunjaError::Config(msg) => assert!(msg.contains("task id")),
            other => panic!("expected Config, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn list_task_lists_surfaces_parent_project_id() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v1/projects?page=1&per_page=50")
            .with_status(200)
            .with_body(
                r#"[{"id":1,"title":"Parent","parent_project_id":0},{"id":2,"title":"Child","parent_project_id":1}]"#,
            )
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let lists = list_task_lists(&client).await.unwrap();
        // Top-level project → no parent.
        assert_eq!(lists[0].id, "1");
        assert!(lists[0].parent_id.is_none());
        // Nested project → parent surfaced as the parent project id.
        assert_eq!(lists[1].id, "2");
        assert_eq!(lists[1].parent_id.as_deref(), Some("1"));
    }

    #[tokio::test]
    async fn list_task_lists_skips_pseudo_projects() {
        // Vikunja injects Favorites (id -1) and saved filters (negative
        // ids) into GET /projects. They must be dropped — creating a task
        // in one returns error 3001 ("This project does not exist").
        let mut server = Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v1/projects?page=1&per_page=50")
            .with_status(200)
            .with_body(
                r#"[{"id":-1,"title":"Favorites","parent_project_id":0},{"id":-2,"title":"My filter","parent_project_id":0},{"id":5,"title":"Real","parent_project_id":0}]"#,
            )
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let lists = list_task_lists(&client).await.unwrap();
        assert_eq!(lists.len(), 1, "only the real project should remain");
        assert_eq!(lists[0].id, "5");
        assert_eq!(lists[0].name, "Real");
    }

    #[tokio::test]
    async fn get_tasks_maps_bucket_to_section() {
        let mut server = Server::new_async().await;
        // Older-server / no-kanban-view path: the flat `bucket_id` on the
        // task maps straight to the section.
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body("[]")
            .create_async()
            .await;
        let _m = server
            .mock(
                "GET",
                "/api/v1/projects/3/tasks?page=1&per_page=50&expand=buckets",
            )
            .with_status(200)
            .with_body(
                r#"[{"id":7,"title":"Grouped","project_id":3,"bucket_id":9},{"id":8,"title":"Loose","project_id":3,"bucket_id":0}]"#,
            )
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let tasks = get_tasks(&client, "3").await.unwrap();
        assert_eq!(tasks[0].section_id.as_deref(), Some("9"));
        // bucket_id 0 (or absent) ⇒ ungrouped.
        assert!(tasks[1].section_id.is_none());
    }

    #[tokio::test]
    async fn get_tasks_stitches_per_view_bucket() {
        // ≥0.24: the task carries no flat bucket_id; its bucket comes from
        // the expanded `buckets` array, matched to the project's kanban
        // view (id 11). A bucket from a *different* view must be ignored.
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5}]"#)
            .create_async()
            .await;
        let _m = server
            .mock(
                "GET",
                "/api/v1/projects/3/tasks?page=1&per_page=50&expand=buckets",
            )
            .with_status(200)
            .with_body(
                r#"[{"id":7,"title":"Grouped","project_id":3,"buckets":[{"id":9,"project_view_id":11},{"id":99,"project_view_id":22}]},{"id":8,"title":"Loose","project_id":3,"buckets":[]}]"#,
            )
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let tasks = get_tasks(&client, "3").await.unwrap();
        // Bucket 9 belongs to the kanban view (11); bucket 99 (view 22) is
        // ignored.
        assert_eq!(tasks[0].section_id.as_deref(), Some("9"));
        // No bucket in this view ⇒ ungrouped.
        assert!(tasks[1].section_id.is_none());
    }

    #[tokio::test]
    async fn get_tasks_blanks_the_done_bucket() {
        // Vikunja's done bucket (id 9 here) is a done-status mechanism, not a
        // user section — a task it filed there on completion must read back
        // section-less, not as if it lived in that bucket (DESIGN §8.2).
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(
                r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5,"done_bucket_id":9}]"#,
            )
            .create_async()
            .await;
        let _m = server
            .mock(
                "GET",
                "/api/v1/projects/3/tasks?page=1&per_page=50&expand=buckets",
            )
            .with_status(200)
            .with_body(
                r#"[{"id":7,"title":"Filed done","project_id":3,"buckets":[{"id":9,"project_view_id":11}]},{"id":8,"title":"In a real bucket","project_id":3,"buckets":[{"id":12,"project_view_id":11}]}]"#,
            )
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let tasks = get_tasks(&client, "3").await.unwrap();
        // In the done bucket ⇒ no section.
        assert!(tasks[0].section_id.is_none());
        // In a regular bucket ⇒ that section.
        assert_eq!(tasks[1].section_id.as_deref(), Some("12"));
    }

    #[tokio::test]
    async fn update_task_never_moves_into_the_done_bucket() {
        // A move whose target resolves to the done bucket (id 9) must be
        // skipped — moving a task into the done bucket would mark it done.
        let mut server = Server::new_async().await;
        mount_update_prelude(&mut server).await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(
                r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5,"done_bucket_id":9}]"#,
            )
            .create_async()
            .await;
        let _current = server
            .mock("GET", "/api/v1/tasks/7?expand=buckets")
            .with_status(200)
            .with_body(r#"{"id":7,"buckets":[{"id":5,"project_view_id":11}]}"#)
            .create_async()
            .await;
        let mv = server
            .mock("POST", "/api/v1/projects/3/views/11/buckets/9/tasks")
            .expect(0)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        // section_id "9" == the done bucket → the move is skipped.
        update_task(&client, &task_fixture("7", "3", Some("9")))
            .await
            .unwrap();
        mv.assert_async().await;
    }

    #[tokio::test]
    async fn update_task_reopens_out_of_done_bucket_when_default_is_done() {
        // The pathological case the user hit (buckets deleted down to one):
        // default_bucket_id == done_bucket_id (both 9). A reopened task sits
        // in the done bucket (current 9) with no section; it must be moved to
        // a real OPEN bucket (the leftmost non-done one, 5), not stranded.
        let mut server = Server::new_async().await;
        mount_update_prelude(&mut server).await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(
                r#"[{"id":11,"view_kind":"kanban","default_bucket_id":9,"done_bucket_id":9}]"#,
            )
            .create_async()
            .await;
        let _current = server
            .mock("GET", "/api/v1/tasks/7?expand=buckets")
            .with_status(200)
            .with_body(r#"{"id":7,"buckets":[{"id":9,"project_view_id":11}]}"#)
            .create_async()
            .await;
        // The default == done, so the move target falls back to the leftmost
        // OPEN bucket: 9 is excluded, 5 is the lowest-position survivor.
        let _buckets = server
            .mock("GET", "/api/v1/projects/3/views/11/buckets")
            .with_status(200)
            .with_body(r#"[{"id":9,"position":0},{"id":5,"position":1}]"#)
            .create_async()
            .await;
        let mv = server
            .mock("POST", "/api/v1/projects/3/views/11/buckets/5/tasks")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        // No section, currently in the done bucket → relocated to bucket 5.
        let result = update_task(&client, &task_fixture("7", "3", None))
            .await
            .unwrap();
        mv.assert_async().await;
        assert_eq!(result.section_id.as_deref(), Some("5"));
    }

    #[tokio::test]
    async fn list_sections_hides_the_done_bucket() {
        // The done bucket is a status mechanism, not a user-pickable section —
        // list_sections must not surface it.
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(
                r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5,"done_bucket_id":9}]"#,
            )
            .create_async()
            .await;
        let _buckets = server
            .mock("GET", "/api/v1/projects/3/views/11/buckets")
            .with_status(200)
            .with_body(
                r#"[{"id":5,"title":"To Do","position":0},{"id":9,"title":"Done","position":1},{"id":12,"title":"Doing","position":2}]"#,
            )
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let sections = list_sections(&client, "3").await.unwrap();
        let ids: Vec<&str> = sections.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["5", "12"], "the done bucket (9) is filtered out");
    }

    fn task_fixture(id: &str, list_id: &str, section_id: Option<&str>) -> Task {
        Task {
            left_out: Vec::new(),
            pending: None,
            was: None,
            original_left_in: None,
            assignees: Vec::new(),
            id: id.into(),
            list_id: list_id.into(),
            title: "Edit me".into(),
            description: None,
            status: TaskStatus::Open,
            priority: TaskPriority::Medium,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date: None,
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: None,
            deadline_time: None,
            recurrence: None,
            parent_id: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            section_id: section_id.map(str::to_string),
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            completed_at: None,
            etag: None,
        }
    }

    /// Mounts the field-update PUT + assignee-sync that every
    /// `update_task` issues before the bucket move.
    async fn mount_update_prelude(server: &mut Server) {
        server
            .mock("POST", "/api/v1/tasks/7")
            .with_status(200)
            .with_body(r#"{"id":7,"title":"Edit me","project_id":3}"#)
            .create_async()
            .await;
        server
            .mock("POST", "/api/v1/tasks/7/assignees/bulk")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
    }

    #[tokio::test]
    async fn update_task_moves_bucket_when_section_changed() {
        let mut server = Server::new_async().await;
        mount_update_prelude(&mut server).await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5}]"#)
            .create_async()
            .await;
        // The task currently sits in bucket 9 of the kanban view.
        let _current = server
            .mock("GET", "/api/v1/tasks/7?expand=buckets")
            .with_status(200)
            .with_body(r#"{"id":7,"buckets":[{"id":9,"project_view_id":11}]}"#)
            .create_async()
            .await;
        // …and is moved to bucket 12 (the new section).
        let mv = server
            .mock("POST", "/api/v1/projects/3/views/11/buckets/12/tasks")
            // The body must carry `task_id` (path-redundant `bucket_id`
            // too) — a wrong field name would fail a real server.
            .match_body(mockito::Matcher::Json(
                serde_json::json!({ "task_id": 7, "bucket_id": 12 }),
            ))
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let result = update_task(&client, &task_fixture("7", "3", Some("12")))
            .await
            .unwrap();
        mv.assert_async().await;
        assert_eq!(result.section_id.as_deref(), Some("12"));
    }

    #[tokio::test]
    async fn update_task_skips_move_when_section_unchanged() {
        let mut server = Server::new_async().await;
        mount_update_prelude(&mut server).await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5}]"#)
            .create_async()
            .await;
        let _current = server
            .mock("GET", "/api/v1/tasks/7?expand=buckets")
            .with_status(200)
            .with_body(r#"{"id":7,"buckets":[{"id":9,"project_view_id":11}]}"#)
            .create_async()
            .await;
        // Desired section == current bucket → the move endpoint must NOT
        // be called (no reorder on an unrelated edit).
        let mv = server
            .mock("POST", "/api/v1/projects/3/views/11/buckets/9/tasks")
            .expect(0)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        update_task(&client, &task_fixture("7", "3", Some("9")))
            .await
            .unwrap();
        mv.assert_async().await;
    }

    #[tokio::test]
    async fn update_task_completed_skips_bucket_move() {
        // Vikunja files a done task into its kanban done bucket; moving it
        // back to its section bucket would flip it undone. So completing a
        // task must not touch the kanban bucket at all — the whole move path
        // (views lookup included) is skipped.
        let mut server = Server::new_async().await;
        mount_update_prelude(&mut server).await;
        let views = server
            .mock("GET", "/api/v1/projects/3/views")
            .expect(0)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut done = task_fixture("7", "3", Some("12"));
        done.status = TaskStatus::Completed;
        done.completed_at = Some(Utc::now());
        let answer = update_task(&client, &done).await.unwrap();
        views.assert_async().await;
        // The task repeats, so Vikunja opened it again. The next save names the
        // section the answer has, and would move it out of its own.
        assert_eq!(answer.status, TaskStatus::Open);
        assert_eq!(answer.section_id.as_deref(), Some("12"));
    }

    #[tokio::test]
    async fn update_task_section_none_moves_to_default_bucket() {
        let mut server = Server::new_async().await;
        mount_update_prelude(&mut server).await;
        // Default bucket 5 — the target for "no section" (Vikunja kanban
        // has no ungrouped state).
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5}]"#)
            .create_async()
            .await;
        let _current = server
            .mock("GET", "/api/v1/tasks/7?expand=buckets")
            .with_status(200)
            .with_body(r#"{"id":7,"buckets":[{"id":9,"project_view_id":11}]}"#)
            .create_async()
            .await;
        let mv = server
            .mock("POST", "/api/v1/projects/3/views/11/buckets/5/tasks")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let result = update_task(&client, &task_fixture("7", "3", None))
            .await
            .unwrap();
        mv.assert_async().await;
        // "No section" on Vikunja means the default bucket (there is no
        // ungrouped state), so the task reports that bucket — not `None`.
        assert_eq!(result.section_id.as_deref(), Some("5"));
    }

    #[tokio::test]
    async fn update_task_degrades_without_kanban_view() {
        let mut server = Server::new_async().await;
        mount_update_prelude(&mut server).await;
        // No kanban view → the move is skipped, but the field edit still
        // succeeds.
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body("[]")
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let result = update_task(&client, &task_fixture("7", "3", Some("12")))
            .await
            .unwrap();
        assert_eq!(result.title, "Edit me");
    }

    #[tokio::test]
    async fn list_sections_maps_kanban_buckets() {
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(r#"[{"id":10,"view_kind":"list"},{"id":11,"view_kind":"kanban"}]"#)
            .create_async()
            .await;
        let _buckets = server
            .mock("GET", "/api/v1/projects/3/views/11/buckets")
            .with_status(200)
            .with_body(
                r#"[{"id":21,"title":"To Do","position":1.0},{"id":22,"title":"Doing","position":2.0}]"#,
            )
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let sections = list_sections(&client, "3").await.unwrap();
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].id, "21");
        assert_eq!(sections[0].name, "To Do");
        assert_eq!(sections[0].list_id, "3");
        assert_eq!(sections[1].name, "Doing");
    }

    #[tokio::test]
    async fn list_sections_empty_without_kanban_view() {
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(r#"[{"id":10,"view_kind":"list"}]"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        // No kanban view → no sections, no error.
        assert!(list_sections(&client, "3").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn create_section_puts_bucket_on_kanban_view() {
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(r#"[{"id":11,"view_kind":"kanban","default_bucket_id":21}]"#)
            .create_async()
            .await;
        let m = server
            .mock("PUT", "/api/v1/projects/3/views/11/buckets")
            .match_body(mockito::Matcher::Json(
                serde_json::json!({ "title": "Backlog" }),
            ))
            .with_status(200)
            .with_body(r#"{"id":25,"title":"Backlog","position":3.0}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let section = create_section(&client, "3", "Backlog").await.unwrap();
        m.assert_async().await;
        assert_eq!(section.id, "25");
        assert_eq!(section.name, "Backlog");
        assert_eq!(section.list_id, "3");
    }

    #[tokio::test]
    async fn update_section_renames_bucket() {
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(r#"[{"id":11,"view_kind":"kanban"}]"#)
            .create_async()
            .await;
        let m = server
            .mock("POST", "/api/v1/projects/3/views/11/buckets/22")
            .match_body(mockito::Matcher::Json(
                serde_json::json!({ "title": "Done" }),
            ))
            .with_status(200)
            .with_body(r#"{"id":22,"title":"Done","position":2.0}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let section = update_section(&client, "3", "22", "Done").await.unwrap();
        m.assert_async().await;
        assert_eq!(section.name, "Done");
    }

    #[tokio::test]
    async fn delete_section_deletes_bucket() {
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(r#"[{"id":11,"view_kind":"kanban"}]"#)
            .create_async()
            .await;
        let m = server
            .mock("DELETE", "/api/v1/projects/3/views/11/buckets/22")
            .with_status(200)
            .with_body(r#"{"message":"ok"}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        delete_section(&client, "3", "22").await.unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn create_section_errors_without_kanban_view() {
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body(r#"[{"id":10,"view_kind":"list"}]"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        // No kanban view → managing sections isn't possible.
        assert!(create_section(&client, "3", "Backlog").await.is_err());
    }

    #[tokio::test]
    async fn create_task_list_puts_project_and_maps_it() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("PUT", "/api/v1/projects")
            .with_status(200)
            .with_body(r#"{"id":12,"title":"New Project","parent_project_id":3}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let list = create_task_list(&client, "New Project", Some("3"))
            .await
            .unwrap();
        assert_eq!(list.id, "12");
        assert_eq!(list.name, "New Project");
        assert_eq!(list.parent_id.as_deref(), Some("3"));
    }

    fn new_task_min(title: &str) -> NewTask {
        NewTask {
            keep_what_landed: false,
            title: title.into(),
            description: None,
            status: TaskStatus::Open,
            priority: TaskPriority::Medium,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date: None,
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: None,
            deadline_time: None,
            recurrence: None,
            parent_id: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            assignees: Vec::new(),
            key: None,
        }
    }

    #[test]
    fn create_body_omits_zero_project_and_id() {
        // A zero `project_id` in the body overrode the URL path on current
        // Vikunja, pinning every create to project 0 → error 3001. The
        // create body must carry neither it nor a zero id.
        let body = serde_json::to_value(new_task_to_body(&new_task_min("Play"))).unwrap();
        assert!(
            body.get("project_id").is_none(),
            "zero project_id leaked into the create body: {body}"
        );
        assert!(body.get("id").is_none(), "zero id leaked: {body}");
        assert_eq!(body["title"], "Play");
    }

    #[tokio::test]
    async fn create_task_targets_project_url_without_zero_project_id() {
        let mut server = Server::new_async().await;
        let m = server
            .mock("PUT", "/api/v1/projects/5/tasks")
            // The mock matches only if the body does NOT pin project_id to 0.
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::PartialJsonString(r#"{"title":"Play"}"#.into()),
            ]))
            .with_status(200)
            .with_body(r#"{"id":99,"title":"Play","project_id":5}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let task = create_task(&client, "5", new_task_min("Play"))
            .await
            .unwrap();
        m.assert_async().await;
        assert_eq!(task.id, "99");
        assert_eq!(task.list_id, "5");
    }

    #[tokio::test]
    async fn create_task_completed_with_section_skips_bucket_move() {
        // Vikunja files a task CREATED as done into its kanban done bucket;
        // honouring the requested section would move it out of there, which
        // flips it back to NOT done server-side (the exact reopen hazard the
        // update path guards against). So a create-as-completed must skip
        // the whole move path — views lookup included — and the task stays
        // done where Vikunja put it.
        let mut server = Server::new_async().await;
        server
            .mock("PUT", "/api/v1/projects/5/tasks")
            .with_status(200)
            .with_body(r#"{"id":99,"title":"Done deal","project_id":5,"done":true}"#)
            .create_async()
            .await;
        let views = server
            .mock("GET", "/api/v1/projects/5/views")
            .expect(0)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut new = new_task_min("Done deal");
        new.status = TaskStatus::Completed;
        new.section_id = Some("12".into());
        let task = create_task(&client, "5", new).await.unwrap();
        views.assert_async().await;
        assert_eq!(task.status, TaskStatus::Completed);
        // The create echo omits `done_at` (older Vikunja) — the adapter must
        // still stamp a completion instant so the Done group sorts it and the
        // recurrence spawner has an anchor, and must NOT surface the done
        // bucket as a section.
        assert!(task.completed_at.is_some());
        assert_eq!(task.section_id, None);
    }

    #[tokio::test]
    async fn delete_task_list_hits_delete_endpoint() {
        let mut server = Server::new_async().await;
        let m = server
            .mock("DELETE", "/api/v1/projects/7")
            .with_status(200)
            .with_body(r#"{"message":"Successfully deleted."}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        delete_task_list(&client, "7").await.unwrap();
        m.assert_async().await;
    }

    // ── Subtask relations (parenttask) ─────────────────────────

    #[tokio::test]
    async fn get_tasks_maps_parenttask_relation_to_parent_id() {
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body("[]")
            .create_async()
            .await;
        let _m = server
            .mock(
                "GET",
                mockito::Matcher::Regex(r"^/api/v1/projects/3/tasks.*$".into()),
            )
            .with_status(200)
            .with_body(
                r#"[
                    {"id":5,"title":"Parent","project_id":3},
                    {"id":6,"title":"Child","project_id":3,
                     "related_tasks":{"parenttask":[{"id":5,"title":"Parent"}]}}
                ]"#,
            )
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let tasks = get_tasks(&client, "3").await.unwrap();
        let parent = tasks.iter().find(|t| t.id == "5").unwrap();
        let child = tasks.iter().find(|t| t.id == "6").unwrap();
        assert_eq!(parent.parent_id, None);
        assert_eq!(child.parent_id.as_deref(), Some("5"));
    }

    #[tokio::test]
    async fn create_task_links_subtask_to_its_parent() {
        let mut server = Server::new_async().await;
        let _create = server
            .mock("PUT", "/api/v1/projects/5/tasks")
            .with_status(200)
            .with_body(r#"{"id":99,"title":"Child","project_id":5}"#)
            .create_async()
            .await;
        let relation = server
            .mock("PUT", "/api/v1/tasks/99/relations")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"other_task_id":42,"relation_kind":"parenttask"}"#.into(),
            ))
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut new = new_task_min("Child");
        new.parent_id = Some("42".into());
        let task = create_task(&client, "5", new).await.unwrap();
        relation.assert_async().await;
        assert_eq!(task.parent_id.as_deref(), Some("42"));
    }

    #[tokio::test]
    async fn create_task_survives_a_failed_parent_link() {
        let mut server = Server::new_async().await;
        let _create = server
            .mock("PUT", "/api/v1/projects/5/tasks")
            .with_status(200)
            .with_body(r#"{"id":99,"title":"Child","project_id":5}"#)
            .create_async()
            .await;
        let _relation = server
            .mock("PUT", "/api/v1/tasks/99/relations")
            .with_status(500)
            .with_body(r#"{"message":"boom"}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut new = new_task_min("Child");
        new.parent_id = Some("42".into());
        // Best-effort: the task is created; the failed link reports as flat.
        let task = create_task(&client, "5", new).await.unwrap();
        assert_eq!(task.parent_id, None);
    }

    /// Mount the three mocks every `update_task` round-trip hits: the
    /// field POST (whose echo realistically carries NO `related_tasks` —
    /// Vikunja populates relations only on reads), the assignee sync,
    /// and an empty views listing (no kanban → no bucket traffic).
    async fn mount_update_scaffolding(server: &mut Server) {
        server
            .mock("POST", "/api/v1/tasks/7")
            .with_status(200)
            .with_body(r#"{"id":7,"title":"Edit me","project_id":3}"#)
            .create_async()
            .await;
        server
            .mock("POST", "/api/v1/tasks/7/assignees/bulk")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(200)
            .with_body("[]")
            .create_async()
            .await;
    }

    /// Mount the authoritative ReadOne the reconcile consults for the
    /// task's current `parenttask` relations.
    async fn mount_current_parents(server: &mut Server, parents_json: &str) {
        server
            .mock("GET", "/api/v1/tasks/7")
            .with_status(200)
            .with_body(format!(
                r#"{{"id":7,"title":"Edit me","project_id":3,
                    "related_tasks":{{"parenttask":{parents_json}}}}}"#,
            ))
            .create_async()
            .await;
    }

    #[tokio::test]
    async fn update_task_reparents_via_relations() {
        let mut server = Server::new_async().await;
        mount_update_scaffolding(&mut server).await;
        // The authoritative read reports the CURRENT parent (5)…
        mount_current_parents(&mut server, r#"[{"id":5}]"#).await;
        // …so moving under 8 must unlink 5 and link 8.
        let unlink = server
            .mock("DELETE", "/api/v1/tasks/7/relations/parenttask/5")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let link = server
            .mock("PUT", "/api/v1/tasks/7/relations")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"other_task_id":8,"relation_kind":"parenttask"}"#.into(),
            ))
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut task = task_fixture("7", "3", None);
        task.parent_id = Some("8".into());
        let result = update_task(&client, &task).await.unwrap();
        unlink.assert_async().await;
        link.assert_async().await;
        assert_eq!(result.parent_id.as_deref(), Some("8"));
    }

    #[tokio::test]
    async fn update_task_unparents_via_relation_delete() {
        let mut server = Server::new_async().await;
        mount_update_scaffolding(&mut server).await;
        mount_current_parents(&mut server, r#"[{"id":5}]"#).await;
        let unlink = server
            .mock("DELETE", "/api/v1/tasks/7/relations/parenttask/5")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        // task_fixture has parent_id: None → the server's 5 must be unlinked.
        let result = update_task(&client, &task_fixture("7", "3", None))
            .await
            .unwrap();
        unlink.assert_async().await;
        assert_eq!(result.parent_id, None);
    }

    #[tokio::test]
    async fn update_task_keeps_parent_when_unchanged() {
        let mut server = Server::new_async().await;
        mount_update_scaffolding(&mut server).await;
        mount_current_parents(&mut server, r#"[{"id":5}]"#).await;
        // Matching parents must make NO relation calls — assert the
        // endpoints stay untouched (best-effort would otherwise swallow
        // a stray call without failing the test).
        let no_unlink = server
            .mock("DELETE", "/api/v1/tasks/7/relations/parenttask/5")
            .expect(0)
            .create_async()
            .await;
        let no_link = server
            .mock("PUT", "/api/v1/tasks/7/relations")
            .expect(0)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut task = task_fixture("7", "3", None);
        task.parent_id = Some("5".into());
        let result = update_task(&client, &task).await.unwrap();
        no_unlink.assert_async().await;
        no_link.assert_async().await;
        assert_eq!(result.parent_id.as_deref(), Some("5"));
    }

    #[tokio::test]
    async fn update_task_unlinks_every_stale_parent() {
        let mut server = Server::new_async().await;
        mount_update_scaffolding(&mut server).await;
        // Vikunja allows several parenttask relations; keeping 9 must
        // still unlink the stale 5 — and NOT re-link the already-present 9.
        mount_current_parents(&mut server, r#"[{"id":5},{"id":9}]"#).await;
        let unlink = server
            .mock("DELETE", "/api/v1/tasks/7/relations/parenttask/5")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let no_link = server
            .mock("PUT", "/api/v1/tasks/7/relations")
            .expect(0)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut task = task_fixture("7", "3", None);
        task.parent_id = Some("9".into());
        let result = update_task(&client, &task).await.unwrap();
        unlink.assert_async().await;
        no_link.assert_async().await;
        assert_eq!(result.parent_id.as_deref(), Some("9"));
    }

    /// The core error of a failed update, checked to stand in part at
    /// `step`, a fact of it; its log text is returned.
    fn partly_saved_at(err: VikunjaError, step: &str) -> String {
        let core = crate::to_write_error(err);
        assert!(core.is_partly_saved(), "{core:?}");
        assert!(!core.never_landed(), "{core:?}");
        assert!(core.status_landed(), "{core:?}");
        assert_eq!(core.partly_saved_step(), Some(step), "{core:?}");
        core.message().to_owned()
    }

    #[tokio::test]
    async fn a_parent_left_unchanged_after_an_update_is_partly_saved() {
        let mut server = Server::new_async().await;
        mount_update_scaffolding(&mut server).await;
        mount_current_parents(&mut server, r#"[{"id":5}]"#).await;
        // The unlink of the old parent genuinely fails while the link of
        // the new one succeeds — the server now has BOTH relations, and
        // the next read (map_task takes the FIRST parenttask entry) will
        // report the surviving old parent. The editor used to say "saved"
        // over it (TODO B14); now the save stands in part, with the cause.
        server
            .mock("DELETE", "/api/v1/tasks/7/relations/parenttask/5")
            .with_status(500)
            .with_body(r#"{"message":"boom"}"#)
            .create_async()
            .await;
        let link = server
            .mock("PUT", "/api/v1/tasks/7/relations")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut task = task_fixture("7", "3", None);
        task.parent_id = Some("8".into());
        let err = update_task(&client, &task).await.unwrap_err();
        // Both steps were tried.
        link.assert_async().await;
        let text = partly_saved_at(err, cal_core::PARENT_STEP);
        assert!(
            text.starts_with("partly-saved: parent protocol: "),
            "{text}"
        );
    }

    #[tokio::test]
    async fn a_failed_link_after_an_update_is_partly_saved() {
        let mut server = Server::new_async().await;
        mount_update_scaffolding(&mut server).await;
        mount_current_parents(&mut server, "[]").await;
        server
            .mock("PUT", "/api/v1/tasks/7/relations")
            .with_status(403)
            .with_body(r#"{"message":"forbidden"}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut task = task_fixture("7", "3", None);
        task.parent_id = Some("8".into());
        let err = update_task(&client, &task).await.unwrap_err();
        let text = partly_saved_at(err, cal_core::PARENT_STEP);
        assert_eq!(
            text,
            "partly-saved: parent forbidden: server-refused: HTTP 403: forbidden"
        );
    }

    /// A stale second parent behind the one asked for that will not unlink
    /// is only logged: the row reads the parent asked for, and every edit of
    /// such a task would otherwise say "only partly saved" with nothing
    /// visibly wrong.
    #[tokio::test]
    async fn a_stale_second_parent_that_will_not_unlink_stays_quiet() {
        let mut server = Server::new_async().await;
        mount_update_scaffolding(&mut server).await;
        mount_current_parents(&mut server, r#"[{"id":8},{"id":5}]"#).await;
        let unlink = server
            .mock("DELETE", "/api/v1/tasks/7/relations/parenttask/5")
            .with_status(500)
            .with_body(r#"{"message":"boom"}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut task = task_fixture("7", "3", None);
        task.parent_id = Some("8".into());
        let result = update_task(&client, &task).await.unwrap();
        unlink.assert_async().await;
        assert_eq!(result.parent_id.as_deref(), Some("8"));
    }

    #[tokio::test]
    async fn update_task_treats_already_linked_as_success() {
        let mut server = Server::new_async().await;
        mount_update_scaffolding(&mut server).await;
        // Race: the authoritative read predates a concurrent link, so the
        // PUT answers 409 ErrRelationAlreadyExists — the desired state.
        mount_current_parents(&mut server, "[]").await;
        server
            .mock("PUT", "/api/v1/tasks/7/relations")
            .with_status(409)
            .with_body(r#"{"code":4009,"message":"The task relation already exists."}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut task = task_fixture("7", "3", None);
        task.parent_id = Some("8".into());
        let result = update_task(&client, &task).await.unwrap();
        assert_eq!(result.parent_id.as_deref(), Some("8"));
    }

    #[tokio::test]
    async fn update_task_treats_missing_relation_delete_as_success() {
        let mut server = Server::new_async().await;
        mount_update_scaffolding(&mut server).await;
        mount_current_parents(&mut server, r#"[{"id":5}]"#).await;
        // Someone already removed the relation → 404 is the desired state.
        server
            .mock("DELETE", "/api/v1/tasks/7/relations/parenttask/5")
            .with_status(404)
            .with_body(r#"{"code":4008,"message":"The task relation does not exist."}"#)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let result = update_task(&client, &task_fixture("7", "3", None))
            .await
            .unwrap();
        assert_eq!(result.parent_id, None);
    }

    #[tokio::test]
    async fn update_task_keeps_intent_when_relations_unreadable() {
        let mut server = Server::new_async().await;
        mount_update_scaffolding(&mut server).await;
        // The authoritative read fails → don't guess at unlinks, make no
        // relation calls, and report the caller's intent (the common edit
        // doesn't change the parent at all).
        server
            .mock("GET", "/api/v1/tasks/7")
            .with_status(500)
            .with_body(r#"{"message":"boom"}"#)
            .create_async()
            .await;
        let no_link = server
            .mock("PUT", "/api/v1/tasks/7/relations")
            .expect(0)
            .create_async()
            .await;
        let client = fixture_client(&server.url());
        let mut task = task_fixture("7", "3", None);
        task.parent_id = Some("8".into());
        let result = update_task(&client, &task).await.unwrap();
        no_link.assert_async().await;
        assert_eq!(result.parent_id.as_deref(), Some("8"));
    }

    // ── API v2 end-to-end ─────────────────────────────────────
    //
    // The same adapter logic against the `/api/v2` surface: envelope
    // lists, swapped verbs, merge-patch updates. The client is PINNED to
    // V2 — the detection probe itself is covered in api.rs.

    #[tokio::test]
    async fn v2_list_task_lists_reads_the_envelope_and_trusts_total_pages() {
        let mut server = Server::new_async().await;
        // A FULL page of 50: under v1's "short page = last page" rule the
        // walker would fetch page 2 — the envelope says there is none.
        let rows = (1..=50)
            .map(|i| format!(r#"{{"id":{i},"title":"List {i}","hex_color":""}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let _page1 = server
            .mock("GET", "/api/v2/projects?page=1&per_page=50")
            .with_status(200)
            .with_body(format!(
                r#"{{"items":[{rows}],"total":50,"page":1,"per_page":50,"total_pages":1}}"#
            ))
            .create_async()
            .await;
        let page2 = server
            .mock("GET", "/api/v2/projects?page=2&per_page=50")
            .expect(0)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let lists = list_task_lists(&client).await.unwrap();
        page2.assert_async().await;
        assert_eq!(lists.len(), 50);
        assert_eq!(lists[0].name, "List 1");
    }

    #[tokio::test]
    async fn v2_update_task_patches_and_nulls_the_cleared_fields() {
        let mut server = Server::new_async().await;
        // The fixture has no dates and no description. v1 cleared those by
        // omission (fresh-struct decode); merge patch clears by explicit
        // null — the mock only matches when the nulls really are in the
        // body.
        let patch = server
            .mock("PATCH", "/api/v2/tasks/7")
            // v2 dispatches PATCH semantics by media type — plain
            // application/json is refused (415).
            .match_header("content-type", "application/merge-patch+json")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"title":"Edit me","due_date":null,"start_date":null,"end_date":null,"description":null}"#
                    .into(),
            ))
            .with_status(200)
            .with_body(r#"{"id":7,"title":"Edit me","project_id":3}"#)
            .create_async()
            .await;
        let bulk = server
            .mock("PUT", "/api/v2/tasks/7/assignees/bulk")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let _views = server
            .mock("GET", "/api/v2/projects/3/views?page=1&per_page=50")
            .with_status(200)
            .with_body(r#"{"items":[],"total":0,"page":1,"per_page":50,"total_pages":1}"#)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let result = update_task(&client, &task_fixture("7", "3", None))
            .await
            .unwrap();
        patch.assert_async().await;
        bulk.assert_async().await;
        assert_eq!(result.id, "7");
    }

    #[tokio::test]
    async fn v2_create_task_posts_to_the_project() {
        let mut server = Server::new_async().await;
        let m = server
            .mock("POST", "/api/v2/projects/5/tasks")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"title":"Play"}"#.into(),
            ))
            .with_status(201)
            .with_body(r#"{"id":99,"title":"Play","project_id":5}"#)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let task = create_task(&client, "5", new_task_min("Play"))
            .await
            .unwrap();
        m.assert_async().await;
        assert_eq!(task.id, "99");
    }

    #[tokio::test]
    async fn v2_reparent_posts_the_relation_and_accepts_409() {
        let mut server = Server::new_async().await;
        server
            .mock("PATCH", "/api/v2/tasks/7")
            .with_status(200)
            .with_body(r#"{"id":7,"title":"Edit me","project_id":3}"#)
            .create_async()
            .await;
        server
            .mock("PUT", "/api/v2/tasks/7/assignees/bulk")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        server
            .mock("GET", "/api/v2/projects/3/views?page=1&per_page=50")
            .with_status(200)
            .with_body(r#"{"items":[]}"#)
            .create_async()
            .await;
        // Authoritative parent read: none yet → a link is needed.
        server
            .mock("GET", "/api/v2/tasks/7")
            .with_status(200)
            .with_body(
                r#"{"id":7,"title":"Edit me","project_id":3,"related_tasks":{"parenttask":[]}}"#,
            )
            .create_async()
            .await;
        // The link is a POST on v2 — and a concurrent 409 (problem+json
        // shape) is still the desired state.
        let link = server
            .mock("POST", "/api/v2/tasks/7/relations")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"other_task_id":8,"relation_kind":"parenttask"}"#.into(),
            ))
            .with_status(409)
            .with_body(
                r#"{"type":"about:blank","title":"Conflict","status":409,"detail":"The task relation already exists."}"#,
            )
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let mut task = task_fixture("7", "3", None);
        task.parent_id = Some("8".into());
        let result = update_task(&client, &task).await.unwrap();
        link.assert_async().await;
        assert_eq!(result.parent_id.as_deref(), Some("8"));
    }

    #[tokio::test]
    async fn v2_bucket_rename_replaces_with_position_and_limit_preserved() {
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v2/projects/3/views?page=1&per_page=50")
            .with_status(200)
            .with_body(r#"{"items":[{"id":11,"view_kind":"kanban","default_bucket_id":5}]}"#)
            .create_async()
            .await;
        let _buckets = server
            .mock(
                "GET",
                "/api/v2/projects/3/views/11/buckets?page=1&per_page=50",
            )
            .with_status(200)
            .with_body(r#"{"items":[{"id":9,"title":"Old","position":3.5,"limit":4}]}"#)
            .create_async()
            .await;
        // v2 only offers a FULL-replace PUT here — the current position
        // AND WIP limit must ride along or the rename would reorder the
        // board and lift the limit. Exact-matched so an extra or missing
        // key fails.
        let put = server
            .mock("PUT", "/api/v2/projects/3/views/11/buckets/9")
            .match_body(mockito::Matcher::Json(serde_json::json!({
                "title": "New",
                "position": 3.5,
                "limit": 4,
            })))
            .with_status(200)
            .with_body(r#"{"id":9,"title":"New","position":3.5,"limit":4}"#)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let section = update_section(&client, "3", "9", "New").await.unwrap();
        put.assert_async().await;
        assert_eq!(section.name, "New");
    }

    #[tokio::test]
    async fn v2_bucket_rename_errors_when_the_bucket_cannot_be_read_back() {
        // A blind {title}-only PUT would zero position/limit — when the
        // read-back can't find the bucket, erroring out is the safe move.
        let mut server = Server::new_async().await;
        let _views = server
            .mock("GET", "/api/v2/projects/3/views?page=1&per_page=50")
            .with_status(200)
            .with_body(r#"{"items":[{"id":11,"view_kind":"kanban","default_bucket_id":5}]}"#)
            .create_async()
            .await;
        let _buckets = server
            .mock(
                "GET",
                "/api/v2/projects/3/views/11/buckets?page=1&per_page=50",
            )
            .with_status(200)
            .with_body(r#"{"items":[{"id":8,"title":"Other","position":1.0}]}"#)
            .create_async()
            .await;
        let no_put = server
            .mock("PUT", "/api/v2/projects/3/views/11/buckets/9")
            .expect(0)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let err = update_section(&client, "3", "9", "New").await.unwrap_err();
        no_put.assert_async().await;
        match err {
            VikunjaError::Http { status: 404, .. } => {}
            other => panic!("expected Http 404, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn v2_member_pool_reads_users_search() {
        // v2 dropped `/projects/{id}/projectusers`; the pool comes from
        // `/users/search` with no query.
        let mut server = Server::new_async().await;
        let _m = server
            // No page/per_page: the spec declares none on users/search.
            .mock("GET", "/api/v2/projects/7/users/search")
            .with_status(200)
            .with_body(
                r#"{"items":[{"id":3,"username":"bob"}],"total":1,"page":1,"per_page":50,"total_pages":1}"#,
            )
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let members = list_task_list_members(&client, "7").await.unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].id, "3");
        assert_eq!(members[0].name, "bob");
    }

    /// Decision 130: a token without the v2-only `users search` permission —
    /// every token made before Vikunja 2.4 — gets a 401 here. That used to be
    /// an empty pool, and the editor hid the field without a word.
    #[tokio::test]
    async fn a_refused_token_names_the_permission_the_pool_needs() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v2/projects/7/users/search")
            .with_status(401)
            .with_body(r#"{"code":11,"message":"missing, malformed, expired or otherwise invalid token provided"}"#)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let err = list_task_list_members(&client, "7").await.unwrap_err();
        assert!(
            matches!(
                &err,
                VikunjaError::Refused {
                    refusal: cal_core::ReadRefusal::TokenRefused,
                    detail,
                } if detail == "users search (projects)"
            ),
            "{err:?}"
        );
        // The core reads it as the refusal it is, in the words it always had.
        let core = crate::to_core_error(err);
        assert_eq!(
            (core.code(), core.message()),
            ("forbidden", "token-refused: users search (projects)")
        );
        assert_eq!(
            core.facts().and_then(|facts| facts.read_refusal),
            Some(cal_core::ReadRefusal::TokenRefused)
        );
        assert!(core.never_landed());
    }

    /// Any other failure is an error too, not "nobody to assign".
    #[tokio::test]
    async fn a_failed_pool_is_an_error_not_an_empty_list() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v2/projects/7/users/search")
            .with_status(500)
            .with_body("boom")
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        match list_task_list_members(&client, "7").await {
            Err(VikunjaError::Http { status: 500, .. }) => {}
            other => panic!("expected Http 500, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn v2_search_users_asks_with_q() {
        let mut server = Server::new_async().await;
        let m = server
            .mock("GET", "/api/v2/users?q=ali")
            .with_status(200)
            .with_body(r#"{"items":[{"id":8,"username":"alice"}]}"#)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let users = search_users(&client, "ali").await.unwrap();
        m.assert_async().await;
        assert_eq!(users.len(), 1);
        // search_users keys its results on the USERNAME — the membership
        // add key — not the numeric id.
        assert_eq!(users[0].id, "alice");
    }

    #[tokio::test]
    async fn v2_member_right_change_puts_the_strict_body() {
        let mut server = Server::new_async().await;
        let m = server
            .mock("PUT", "/api/v2/projects/7/users/alice")
            // Exact-matched: the legacy `right` key would 422 against
            // v2's additionalProperties:false schema.
            .match_body(mockito::Matcher::Json(
                serde_json::json!({ "permission": 1 }),
            ))
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        set_task_list_member_right(&client, "7", "alice", MemberRight::Write)
            .await
            .unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn v2_add_member_posts_the_strict_body() {
        let mut server = Server::new_async().await;
        let m = server
            .mock("POST", "/api/v2/projects/7/users")
            // Exact-matched: `user_id`/`right` would 422 on v2.
            .match_body(mockito::Matcher::Json(
                serde_json::json!({ "username": "alice", "permission": 1 }),
            ))
            .with_status(201)
            .with_body(r#"{"id":1,"username":"alice","permission":1}"#)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        add_task_list_member(&client, "7", "alice", Some(MemberRight::Write))
            .await
            .unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn v2_shares_list_reads_the_envelope() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v2/projects/7/users?page=1&per_page=50")
            .with_status(200)
            .with_body(
                r#"{"items":[{"id":3,"username":"bob","permission":2}],"total":1,"page":1,"per_page":50,"total_pages":1}"#,
            )
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let shares = list_task_list_shares(&client, "7").await.unwrap();
        assert_eq!(shares.len(), 1);
        assert_eq!(shares[0].right, Some(MemberRight::Admin));
    }

    #[tokio::test]
    async fn v2_rename_task_list_patches_the_title() {
        let mut server = Server::new_async().await;
        let m = server
            .mock("PATCH", "/api/v2/projects/7")
            .match_header("content-type", "application/merge-patch+json")
            .match_body(mockito::Matcher::Json(serde_json::json!({"title": "New"})))
            .with_status(200)
            .with_body(r#"{"id":7,"title":"New"}"#)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        rename_task_list(&client, "7", "New").await.unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn v2_create_task_list_posts_the_project() {
        let mut server = Server::new_async().await;
        let m = server
            .mock("POST", "/api/v2/projects")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"title":"Play"}"#.into(),
            ))
            .with_status(201)
            .with_body(r#"{"id":12,"title":"Play","hex_color":""}"#)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let list = create_task_list(&client, "Play", None).await.unwrap();
        m.assert_async().await;
        assert_eq!(list.id, "12");
    }

    #[tokio::test]
    async fn v2_moves_the_bucket_with_a_put() {
        // Mirror of update_task_moves_bucket_when_section_changed on the
        // v2 surface: same path and body, but the verb is PUT.
        let mut server = Server::new_async().await;
        server
            .mock("PATCH", "/api/v2/tasks/7")
            .with_status(200)
            .with_body(r#"{"id":7,"title":"Edit me","project_id":3}"#)
            .create_async()
            .await;
        server
            .mock("PUT", "/api/v2/tasks/7/assignees/bulk")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let _views = server
            .mock("GET", "/api/v2/projects/3/views?page=1&per_page=50")
            .with_status(200)
            .with_body(r#"{"items":[{"id":11,"view_kind":"kanban","default_bucket_id":5}]}"#)
            .create_async()
            .await;
        let _current = server
            .mock("GET", "/api/v2/tasks/7?expand=buckets")
            .with_status(200)
            .with_body(r#"{"id":7,"buckets":[{"id":9,"project_view_id":11}]}"#)
            .create_async()
            .await;
        let mv = server
            .mock("PUT", "/api/v2/projects/3/views/11/buckets/12/tasks")
            .match_body(mockito::Matcher::Json(
                serde_json::json!({ "task_id": 7, "bucket_id": 12 }),
            ))
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let result = update_task(&client, &task_fixture("7", "3", Some("12")))
            .await
            .unwrap();
        mv.assert_async().await;
        assert_eq!(result.section_id.as_deref(), Some("12"));
    }

    #[tokio::test]
    async fn v2_walker_continues_past_a_short_page_when_total_pages_says_so() {
        // A server whose per-page cap is configured below 50 ships short
        // pages that are nonetheless full — only the envelope's
        // total_pages may end the walk.
        let mut server = Server::new_async().await;
        let _page1 = server
            .mock("GET", "/api/v2/projects?page=1&per_page=50")
            .with_status(200)
            .with_body(
                r#"{"items":[{"id":1,"title":"A"},{"id":2,"title":"B"}],"total":3,"page":1,"per_page":2,"total_pages":2}"#,
            )
            .create_async()
            .await;
        let page2 = server
            .mock("GET", "/api/v2/projects?page=2&per_page=50")
            .with_status(200)
            .with_body(
                r#"{"items":[{"id":3,"title":"C"}],"total":3,"page":2,"per_page":2,"total_pages":2}"#,
            )
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let lists = list_task_lists(&client).await.unwrap();
        page2.assert_async().await;
        assert_eq!(lists.len(), 3);
        assert_eq!(lists[2].name, "C");
    }

    #[tokio::test]
    async fn v2_null_items_decode_as_an_empty_page() {
        // Go marshals a nil slice as null, and the spec allows it for
        // every list — an empty account must not read as a decode error.
        let mut server = Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v2/projects?page=1&per_page=50")
            .with_status(200)
            .with_body(r#"{"items":null,"total":0,"page":1,"per_page":50,"total_pages":0}"#)
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let lists = list_task_lists(&client).await.unwrap();
        assert!(lists.is_empty());
    }

    #[tokio::test]
    async fn v2_null_parent_project_id_reads_as_top_level() {
        // v2 types parent_project_id integer-or-null and marshals a
        // top-level project's parent as explicit null — the common case,
        // which must not fail the whole listing decode.
        let mut server = Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v2/projects?page=1&per_page=50")
            .with_status(200)
            .with_body(
                r#"{"items":[{"id":1,"title":"Inbox","parent_project_id":null},{"id":2,"title":"Sub","parent_project_id":1}],"total":2,"page":1,"per_page":50,"total_pages":1}"#,
            )
            .create_async()
            .await;
        let client = fixture_client_v2(&server.url());
        let lists = list_task_lists(&client).await.unwrap();
        assert_eq!(lists.len(), 2);
        assert_eq!(lists[0].parent_id, None);
        assert_eq!(lists[1].parent_id.as_deref(), Some("1"));
    }

    #[test]
    fn task_entry_tolerates_null_buckets_and_relations() {
        // The same Go-nil-slice-as-null shape on a task's expand fields.
        let entry: TaskEntry = serde_json::from_str(
            r#"{"id":1,"title":"T","buckets":null,"related_tasks":{"parenttask":null}}"#,
        )
        .unwrap();
        assert!(entry.buckets.is_empty());
        assert!(entry.related_tasks.unwrap().parenttask.is_empty());
    }

    /// A create a busy Vikunja turned away did nothing: a busy provider,
    /// with the wait until its rate limit resets. Without one named, busy all
    /// the same, with none.
    #[tokio::test]
    async fn a_429_to_a_create_is_a_busy_provider() {
        let started = std::time::Instant::now();
        let reset = (chrono::Utc::now() + chrono::Duration::seconds(90)).timestamp();
        for header in [Some(reset.to_string()), None] {
            let mut server = Server::new_async().await;
            let mut put = server
                .mock("PUT", "/api/v1/projects/5/tasks")
                .with_status(429);
            if let Some(reset) = &header {
                put = put.with_header("x-ratelimit-reset", reset);
            }
            put.create_async().await;
            let err = create_task(&fixture_client(&server.url()), "5", new_task_min("Play"))
                .await
                .unwrap_err();
            let core = crate::to_write_error(err);
            assert!(core.is_provider_busy(), "{core:?}");
            match header {
                Some(_) => {
                    let wait = core.provider_wait().expect("a wait").as_secs();
                    // Less by however long the machine took to get here.
                    let least = 88 - started.elapsed().as_secs();
                    assert!((least..=91).contains(&wait), "{wait}");
                }
                None => assert_eq!(core.message(), "provider-busy: http-429"),
            }
        }
    }

    /// A delete answered 429 did nothing either: busy, with the wait named
    /// (its answer has a path of its own).
    #[tokio::test]
    async fn a_busy_delete_names_its_wait() {
        let mut server = Server::new_async().await;
        server
            .mock("DELETE", "/api/v1/tasks/7")
            .with_status(429)
            .with_header("retry-after", "40")
            .create_async()
            .await;
        let err = delete_task(&fixture_client(&server.url()), "7")
            .await
            .unwrap_err();
        assert_eq!(
            crate::to_write_error(err).message(),
            "provider-busy: http-429 wait=40"
        );
    }

    /// An update a busy Vikunja 2.4 turned away (problem+json) did nothing:
    /// busy, with the wait until its limit resets.
    #[tokio::test]
    async fn a_busy_v2_update_names_its_wait() {
        let mut server = Server::new_async().await;
        let started = std::time::Instant::now();
        let reset = (chrono::Utc::now() + chrono::Duration::seconds(30)).timestamp();
        server
            .mock("PATCH", "/api/v2/tasks/7")
            .with_status(429)
            .with_header("content-type", "application/problem+json")
            .with_header("x-ratelimit-reset", &reset.to_string())
            .with_body(r#"{"title":"Too Many Requests","status":429}"#)
            .create_async()
            .await;
        let err = update_task(
            &fixture_client_v2(&server.url()),
            &task_fixture("7", "3", None),
        )
        .await
        .unwrap_err();
        let core = crate::to_write_error(err);
        assert!(core.is_provider_busy(), "{core:?}");
        let wait = core.provider_wait().expect("a wait").as_secs();
        // Less by however long the machine took to get here.
        let least = 28 - started.elapsed().as_secs();
        assert!((least..=31).contains(&wait), "{wait}");
        // Vikunja serves one family: its busy answer is the account's.
        assert_eq!(
            core.busy().map(|busy| busy.reach),
            Some(cal_core::BusyReach::Account)
        );
    }

    /// The task was created; its assignees met a busy server. The change
    /// stands in part (decision 277), and creating it again would make a
    /// second task.
    #[tokio::test]
    async fn busy_assignees_after_a_create_are_partly_saved() {
        let mut server = Server::new_async().await;
        server
            .mock("PUT", "/api/v1/projects/5/tasks")
            .with_status(200)
            .with_body(r#"{"id":99,"title":"Play","project_id":5}"#)
            .create_async()
            .await;
        server
            .mock("POST", "/api/v1/tasks/99/assignees/bulk")
            .with_status(429)
            .with_header("retry-after", "30")
            .create_async()
            .await;
        let mut new = new_task_min("Play");
        new.assignees = vec![cal_core::TaskUser {
            id: "3".into(),
            name: "bob".into(),
            email: None,
        }];
        let err = create_task(&fixture_client(&server.url()), "5", new)
            .await
            .unwrap_err();
        let core = crate::to_write_error(err);
        assert!(core.is_partly_saved(), "{core:?}");
        // The step is the last word: no wait behind it (§9.4.5a).
        assert_eq!(core.provider_wait(), None);
        assert!(!core.message().contains("wait="), "{core:?}");
    }

    /// The task was created; Vikunja turned its people away for another
    /// reason than a busy server. It stands in part all the same, with that
    /// cause behind the step, so the surface says why and closes the editor
    /// (Toni, 2026-12-16).
    #[tokio::test]
    async fn refused_assignees_after_a_create_are_partly_saved_with_their_cause() {
        let mut server = Server::new_async().await;
        server
            .mock("PUT", "/api/v1/projects/5/tasks")
            .with_status(200)
            .with_body(r#"{"id":99,"title":"Play","project_id":5}"#)
            .create_async()
            .await;
        server
            .mock("POST", "/api/v1/tasks/99/assignees/bulk")
            .with_status(403)
            .with_body(r#"{"message":"forbidden"}"#)
            .create_async()
            .await;
        let mut new = new_task_min("Play");
        new.assignees = vec![cal_core::TaskUser {
            id: "3".into(),
            name: "bob".into(),
            email: None,
        }];
        let err = create_task(&fixture_client(&server.url()), "5", new)
            .await
            .unwrap_err();
        let core = crate::to_write_error(err);
        assert!(core.is_partly_saved(), "{core:?}");
        assert!(!core.never_landed(), "{core:?}");
        assert_eq!(core.partly_saved_step(), Some(cal_core::ASSIGNEES_STEP));
        // No rights is the server's refusal, not a sign-in that failed (F7).
        assert_eq!(
            core.message(),
            "partly-saved: assignees forbidden: server-refused: HTTP 403: forbidden"
        );
        // The people went out with the fields, the status too.
        assert!(core.status_landed(), "{core:?}");
    }

    /// The fields landed; the bucket move failed: partly saved, whatever
    /// the cause, a full column as its own refusal (TODO B14). The parent
    /// step after it does not run.
    #[tokio::test]
    async fn a_failed_bucket_move_after_an_update_is_partly_saved() {
        let full = r#"{"code":10004,"message":"You cannot add the task to this bucket as it already exceeded the limit of tasks it can hold."}"#;
        // A busy move is the bare step, its busy meaning kept (review
        // round 1); any other cause follows the step.
        for (status, body, expected) in [
            (429, "{}", "section"),
            (500, r#"{"message":"boom"}"#, "section protocol: "),
            (412, full, "section forbidden: section-full: vikunja-10004"),
        ] {
            let mut server = Server::new_async().await;
            mount_update_prelude(&mut server).await;
            server
                .mock("GET", "/api/v1/projects/3/views")
                .with_status(200)
                .with_body(r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5}]"#)
                .create_async()
                .await;
            server
                .mock("GET", "/api/v1/tasks/7?expand=buckets")
                .with_status(200)
                .with_body(r#"{"id":7,"buckets":[{"id":9,"project_view_id":11}]}"#)
                .create_async()
                .await;
            server
                .mock("POST", "/api/v1/projects/3/views/11/buckets/12/tasks")
                .with_status(status)
                .with_body(body)
                .create_async()
                .await;
            let parent = server
                .mock("GET", "/api/v1/tasks/7")
                .with_status(200)
                .with_body(r#"{"id":7}"#)
                .expect(0)
                .create_async()
                .await;
            let err = update_task(
                &fixture_client(&server.url()),
                &task_fixture("7", "3", Some("12")),
            )
            .await
            .unwrap_err();
            let text = partly_saved_at(err, cal_core::SECTION_STEP);
            let expected = format!("partly-saved: {expected}");
            if status == 429 {
                assert_eq!(text, expected, "{status}: {text}");
            } else {
                assert!(text.starts_with(&expected), "{status}: {text}");
            }
            parent.assert_async().await;
        }
    }

    /// Vikunja refuses a create into a full default bucket on the first
    /// request: nothing was written, and it says so as a full section.
    #[tokio::test]
    async fn a_full_default_bucket_refuses_a_create() {
        let mut server = Server::new_async().await;
        server
            .mock("PUT", "/api/v1/projects/5/tasks")
            .with_status(412)
            .with_body(r#"{"code":10004,"message":"You cannot add the task to this bucket as it already exceeded the limit of tasks it can hold."}"#)
            .create_async()
            .await;
        let err = create_task(&fixture_client(&server.url()), "5", new_task_min("Play"))
            .await
            .unwrap_err();
        let core = crate::to_write_error(err);
        assert!(core.never_landed(), "{core:?}");
        assert_eq!(
            (core.code(), core.message()),
            ("forbidden", "section-full: vikunja-10004")
        );
        assert_eq!(core.refusal(), Some(cal_core::WriteRefusal::SectionFull));
    }

    /// A kanban view a busy server would not list is no answer about it:
    /// the tasks are not read without their sections, which the cache would
    /// store so (decision 270).
    #[tokio::test]
    async fn a_busy_kanban_view_fails_the_task_read() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/api/v1/projects/3/views")
            .with_status(429)
            .with_header("retry-after", "20")
            .create_async()
            .await;
        let err = get_tasks(&fixture_client(&server.url()), "3")
            .await
            .unwrap_err();
        let core = crate::to_core_error(err);
        assert!(core.is_provider_busy());
        assert_eq!(
            core.provider_wait(),
            Some(std::time::Duration::from_secs(20))
        );
    }

    /// Neither is a gateway's word for a Vikunja that is restarting, a page of its
    /// own with a 404 among them. An older server without the endpoint, or a
    /// token that may not read the views, did answer: its tasks are read, without
    /// sections.
    #[tokio::test]
    async fn only_an_answer_leaves_the_tasks_without_their_sections() {
        for (status, body, read) in [
            (401, "", true),
            (404, r#"{"message":"Not Found"}"#, true),
            (404, "404 page not found", false),
            (500, "", true),
            (502, "", false),
            (504, "", false),
        ] {
            let mut server = Server::new_async().await;
            server
                .mock("GET", "/api/v1/projects/3/views")
                .with_status(status)
                .with_body(body)
                .create_async()
                .await;
            server
                .mock(
                    "GET",
                    "/api/v1/projects/3/tasks?page=1&per_page=50&expand=buckets",
                )
                .with_status(200)
                .with_body(r#"[{"id":7,"title":"Play","project_id":3}]"#)
                .create_async()
                .await;
            let client = fixture_client(&server.url());
            assert_eq!(get_tasks(&client, "3").await.is_ok(), read, "{status}");
            let sections = list_sections(&client, "3").await;
            assert_eq!(sections.is_ok(), read, "{status}");
        }
    }

    /// The fields landed, then the connection broke or a gateway answered for
    /// Vikunja, at each read a later step needs: the save stands in part. It
    /// called itself complete, and the section or the parent stayed as it was.
    #[tokio::test]
    async fn a_step_whose_read_got_no_answer_is_not_called_saved() {
        let views = (
            "/api/v1/projects/3/views",
            r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5}]"#,
        );
        let bucket = (
            "/api/v1/tasks/7?expand=buckets",
            r#"{"id":7,"buckets":[{"id":12,"project_view_id":11}]}"#,
        );
        let parents = ("/api/v1/tasks/7", r#"{"id":7}"#);
        for (silent, step) in [
            (views.0, cal_core::SECTION_STEP),
            (bucket.0, cal_core::SECTION_STEP),
            (parents.0, cal_core::PARENT_STEP),
        ] {
            let mut server = Server::new_async().await;
            mount_update_prelude(&mut server).await;
            for (path, body) in [views, bucket, parents] {
                let status = if path == silent { 502 } else { 200 };
                server
                    .mock("GET", path)
                    .with_status(status)
                    .with_body(body)
                    .create_async()
                    .await;
            }
            let client = fixture_client(&server.url());
            let err = update_task(&client, &task_fixture("7", "3", Some("12")))
                .await
                .unwrap_err();
            let text = partly_saved_at(err, step);
            assert!(
                text.starts_with(&format!("partly-saved: {step} ")),
                "{text}"
            );
        }
    }

    /// A plain create goes on without a step that failed, also one no answer
    /// came for: a copy makes the task before its subtasks, and an error here
    /// would cost it all of them. The row does not claim the step. Only a busy
    /// Vikunja stops there, and the task stands in part.
    #[tokio::test]
    async fn a_plain_create_goes_on_without_a_step_that_failed() {
        for (moved, linked) in [(500, 500), (502, 200), (200, 502), (429, 200), (200, 429)] {
            let mut server = Server::new_async().await;
            for (method, path, status, body) in [
                (
                    "PUT",
                    "/api/v1/projects/5/tasks",
                    200,
                    r#"{"id":99,"title":"Play","project_id":5}"#,
                ),
                (
                    "GET",
                    "/api/v1/projects/5/views",
                    200,
                    r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5}]"#,
                ),
                (
                    "GET",
                    "/api/v1/tasks/99?expand=buckets",
                    200,
                    r#"{"id":99,"buckets":[{"id":5,"project_view_id":11}]}"#,
                ),
                (
                    "POST",
                    "/api/v1/projects/5/views/11/buckets/12/tasks",
                    moved,
                    "{}",
                ),
                ("PUT", "/api/v1/tasks/99/relations", linked, "{}"),
            ] {
                server
                    .mock(method, path)
                    .with_status(status)
                    .with_body(body)
                    .create_async()
                    .await;
            }
            let mut new = new_task_min("Play");
            new.section_id = Some("12".into());
            new.parent_id = Some("8".into());
            let created = create_task(&fixture_client(&server.url()), "5", new).await;
            if let Some(step) = match (moved, linked) {
                (429, _) => Some(cal_core::SECTION_STEP),
                (_, 429) => Some(cal_core::PARENT_STEP),
                _ => None,
            } {
                partly_saved_at(created.unwrap_err(), step);
                continue;
            }
            let row = created.unwrap();
            assert_eq!(
                row.section_id.as_deref() == Some("12"),
                moved == 200,
                "{moved}"
            );
            assert_eq!(row.parent_id.is_some(), linked == 200, "{linked}");
        }
    }

    /// Which failures are no answer of Vikunja's.
    #[test]
    fn no_answer_is_busy_a_lost_connection_or_a_gateways() {
        let http = |status| VikunjaError::Http {
            status,
            message: String::new(),
        };
        for silent in [
            VikunjaError::Busy { retry_after: None },
            VikunjaError::Network("reset".into()),
            VikunjaError::Unreached("refused".into()),
            http(502),
            http(503),
            http(504),
        ] {
            assert!(silent.no_answer(), "{silent:?}");
        }
        for said in [
            http(401),
            http(404),
            http(500),
            VikunjaError::Protocol("json".into()),
        ] {
            assert!(!said.no_answer(), "{said:?}");
        }
    }

    /// A write that could not even connect is told apart from one whose answer
    /// was lost, which may have landed.
    #[tokio::test]
    async fn a_write_that_never_left_is_unreached() {
        let task = task_fixture("7", "3", None);
        let err = update_task(&fixture_client("http://127.0.0.1:1"), &task)
            .await
            .unwrap_err();
        let core = crate::to_write_error(err);
        assert_eq!(core.class(), cal_core::ErrorClass::Unreached, "{core:?}");
        let lost = crate::to_write_error(VikunjaError::Network("reset".into()));
        assert_eq!(lost.class(), cal_core::ErrorClass::Network, "{lost:?}");
    }

    /// A write Vikunja turned down whole is its refusal, with its reason; the
    /// same status to a read stays what the sign-in or the answer made it.
    #[test]
    fn a_refused_write_says_so_and_a_refused_read_is_a_sign_in() {
        let http = |status| VikunjaError::Http {
            status,
            message: "no".into(),
        };
        for status in [400u16, 403, 412, 422] {
            let core = crate::to_write_error(http(status));
            let refused = Some(cal_core::WriteRefusal::ServerRefused);
            assert_eq!(core.refusal(), refused, "{status}");
            assert!(core.never_landed(), "{status}");
            assert!(core.message().ends_with(": no"), "{core:?}");
        }
        for (status, class) in [
            (401, cal_core::ErrorClass::Auth),
            (404, cal_core::ErrorClass::NotFound),
            (409, cal_core::ErrorClass::Conflict),
            (500, cal_core::ErrorClass::Protocol),
        ] {
            assert_eq!(crate::to_write_error(http(status)).class(), class);
        }
        let read = crate::to_core_error(http(403));
        assert_eq!(read.class(), cal_core::ErrorClass::Auth);
    }

    /// A busy server is no answer about a list's members.
    #[tokio::test]
    async fn busy_shares_are_an_error_not_an_empty_list() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/api/v1/projects/3/users")
            .with_status(429)
            .with_header("retry-after", "25")
            .create_async()
            .await;
        let err = list_task_list_shares(&fixture_client(&server.url()), "3")
            .await
            .unwrap_err();
        let core = crate::to_core_error(err);
        assert!(core.is_provider_busy());
        assert_eq!(
            core.provider_wait(),
            Some(std::time::Duration::from_secs(25))
        );
    }

    /// A move's copy stood; its people, its section and its parent link met
    /// a server that turned them away. The copy comes back naming all three,
    /// so the move finishes and says what is missing (Toni, 2026-12-16); a
    /// plain create with the same answers fails as partly saved instead.
    #[tokio::test]
    async fn a_moves_copy_comes_back_naming_the_parts_it_stands_without() {
        for keep in [true, false] {
            let mut server = Server::new_async().await;
            server
                .mock("PUT", "/api/v1/projects/5/tasks")
                .with_status(200)
                .with_body(r#"{"id":99,"title":"Play","project_id":5}"#)
                .create_async()
                .await;
            server
                .mock("POST", "/api/v1/tasks/99/assignees/bulk")
                .with_status(429)
                .with_header("retry-after", "30")
                .create_async()
                .await;
            server
                .mock("GET", "/api/v1/projects/5/views")
                .with_status(200)
                .with_body(r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5}]"#)
                .create_async()
                .await;
            server
                .mock("GET", "/api/v1/tasks/99?expand=buckets")
                .with_status(200)
                .with_body(r#"{"id":99,"buckets":[{"id":5,"project_view_id":11}]}"#)
                .create_async()
                .await;
            server
                .mock("POST", "/api/v1/projects/5/views/11/buckets/12/tasks")
                .with_status(429)
                .create_async()
                .await;
            server
                .mock("PUT", "/api/v1/tasks/99/relations")
                .with_status(500)
                .with_body(r#"{"message":"boom"}"#)
                .create_async()
                .await;
            let mut new = new_task_min("Play");
            new.keep_what_landed = keep;
            new.assignees = vec![cal_core::TaskUser {
                id: "3".into(),
                name: "bob".into(),
                email: None,
            }];
            new.section_id = Some("12".into());
            new.parent_id = Some("42".into());
            let result = create_task(&fixture_client(&server.url()), "5", new).await;
            if !keep {
                let core = crate::to_write_error(result.unwrap_err());
                assert!(core.is_partly_saved(), "{core:?}");
                continue;
            }
            let row = result.unwrap();
            let parts: Vec<TaskPart> = row.left_out.iter().map(|left| left.part).collect();
            assert_eq!(
                parts,
                vec![TaskPart::Assignees, TaskPart::Section, TaskPart::Parent]
            );
            // Each said as the error it met, never wrapped as a later step:
            // a busy server where it was busy, the failure's own kind else.
            let busy = |left: &cal_core::LeftOut| {
                let cause = left.cause.as_ref().unwrap();
                cause.class == cal_core::ErrorClass::Forbidden
                    && cause.refusal == Some(cal_core::WriteRefusal::ProviderBusy)
            };
            assert!(busy(&row.left_out[0]), "{:?}", row.left_out[0]);
            assert!(busy(&row.left_out[1]), "{:?}", row.left_out[1]);
            // The copy stands, so nothing waits for its people: the wait
            // Vikunja named is not kept (§9.4.5a).
            assert_eq!(
                row.left_out[0].cause.as_ref().unwrap().text(),
                "provider-busy: http-429"
            );
            let parent = row.left_out[2].cause.as_ref().unwrap();
            assert_eq!(parent.class, cal_core::ErrorClass::Protocol, "{parent:?}");
            assert_eq!(parent.leftover, None, "{parent:?}");
            // The row claims nothing the server did not take.
            assert!(row.assignees.is_empty());
            assert_ne!(row.section_id.as_deref(), Some("12"));
            assert_eq!(row.parent_id, None);
        }
    }

    /// A move's copy whose bucket move Vikunja refused for a reason other
    /// than a busy server (a full column, a bucket gone) names its section
    /// with that reason; one whose buckets could not be read names it
    /// without one. A plain create keeps the move best-effort, as before.
    #[tokio::test]
    async fn a_moves_copy_names_a_section_it_could_not_be_filed_in() {
        let full = r#"{"code":10004,"message":"You cannot add the task to this bucket as it already exceeded the limit of tasks it can hold."}"#;
        for (views_status, move_status, keep, body) in [
            (200, 412, true, r#"{"message":"limit"}"#),
            (200, 412, true, full),
            (200, 412, false, full),
            (500, 200, true, r#"{"message":"limit"}"#),
        ] {
            let mut server = Server::new_async().await;
            server
                .mock("PUT", "/api/v1/projects/5/tasks")
                .with_status(200)
                .with_body(r#"{"id":99,"title":"Play","project_id":5}"#)
                .create_async()
                .await;
            server
                .mock("GET", "/api/v1/projects/5/views")
                .with_status(views_status)
                .with_body(r#"[{"id":11,"view_kind":"kanban","default_bucket_id":5}]"#)
                .create_async()
                .await;
            server
                .mock("GET", "/api/v1/tasks/99?expand=buckets")
                .with_status(200)
                .with_body(r#"{"id":99,"buckets":[{"id":5,"project_view_id":11}]}"#)
                .create_async()
                .await;
            server
                .mock("POST", "/api/v1/projects/5/views/11/buckets/12/tasks")
                .with_status(move_status)
                .with_body(body)
                .create_async()
                .await;
            let mut new = new_task_min("Play");
            new.keep_what_landed = keep;
            new.section_id = Some("12".into());
            let row = create_task(&fixture_client(&server.url()), "5", new)
                .await
                .unwrap();
            let case = (views_status, move_status, keep, body);
            if !keep {
                assert!(row.left_out.is_empty(), "{case:?}: {:?}", row.left_out);
                continue;
            }
            assert_eq!(row.left_out.len(), 1, "{case:?}: {:?}", row.left_out);
            assert_eq!(row.left_out[0].part, TaskPart::Section);
            assert_ne!(row.section_id.as_deref(), Some("12"));
            if move_status == 412 && body == full {
                // A full column is its own refusal, never a conflict.
                let cause = row.left_out[0].cause.as_ref().unwrap();
                assert_eq!(cause.class, cal_core::ErrorClass::Forbidden, "{cause:?}");
                assert_eq!(cause.refusal, Some(cal_core::WriteRefusal::SectionFull));
                assert_eq!(cause.text(), "section-full: vikunja-10004");
            } else if move_status == 412 {
                let cause = row.left_out[0].cause.as_ref().unwrap();
                assert_eq!(cause.refusal, Some(cal_core::WriteRefusal::ServerRefused));
                assert_eq!(cause.text(), "server-refused: HTTP 412: limit");
            } else {
                assert_eq!(row.left_out[0].cause, None);
            }
        }
    }

    /// A move's copy whose parent id Vikunja cannot read names its parent;
    /// a plain create files it flat with a warning, as before.
    #[tokio::test]
    async fn a_moves_copy_names_a_parent_it_could_not_link() {
        for keep in [true, false] {
            let mut server = Server::new_async().await;
            server
                .mock("PUT", "/api/v1/projects/5/tasks")
                .with_status(200)
                .with_body(r#"{"id":99,"title":"Milch","project_id":5}"#)
                .create_async()
                .await;
            let mut new = new_task_min("Milch");
            new.keep_what_landed = keep;
            new.parent_id = Some("local-uuid".into());
            let row = create_task(&fixture_client(&server.url()), "5", new)
                .await
                .unwrap();
            assert_eq!(row.parent_id, None);
            let parts: Vec<TaskPart> = row.left_out.iter().map(|left| left.part).collect();
            assert_eq!(parts, if keep { vec![TaskPart::Parent] } else { vec![] });
        }
    }
}
