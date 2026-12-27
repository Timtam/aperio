//! EWS Tasks (`IPF.Task` folder class + `<t:Task>` items) — Phase
//! 6f.2.
//!
//! Tasks are Exchange's standalone "to-do" item type, living in their
//! own folder class (`IPF.Task`) separate from `IPF.Appointment`
//! calendars. Shape compared to CalendarItem:
//!
//!   - Single status enum (`NotStarted`, `InProgress`, `Completed`,
//!     `WaitingOnOthers`, `Deferred`) instead of CalendarItem's
//!     status-via-meeting-response.
//!   - Two independent date slots: `StartDate` (when work begins) and
//!     `DueDate` (when work must be done). Aperio's
//!     `scheduled_date` ↔ `StartDate`, `deadline_date` ↔ `DueDate`
//!     per DESIGN.md §9.7.
//!   - `Importance` (Low / Normal / High) instead of priority on
//!     CalendarItem.
//!   - Single reminder via `ReminderIsSet` + `ReminderDueBy`: a fixed time,
//!     or none of its own (read and written as "at the due date").
//!   - No occurrence/exception split; recurring tasks are a master
//!     row that EWS auto-rolls forward on completion. Aperio sees
//!     each row as a distinct task — there's no occurrence id we'd
//!     need to round-trip.
//!
//! Recurrence round-trips through the same `<t:Recurrence>` machinery the
//! calendar side uses: on read the shared `RecurrenceWalker` parses the
//! subtree into an [`EwsRecurrence`], which converts to an RFC 5545 RRULE
//! and then to the structured `TaskRecurrence`; on write the inverse
//! ([`rrule_to_ews_recurrence`]) splices a `<t:Recurrence>` element into
//! the task body. EWS can't store a yearly interval, so the adapter
//! declares a restricted recurrence capability and the editor greys that
//! out; relative monthly/yearly patterns the model can't hold collapse to
//! their plain frequency on read.
//!
//! ⚠ **UNVERIFIED against a live Exchange server** (no one on the team has
//! an EWS mailbox with tasks to test against). The XML build + parse
//! round-trip is unit-tested, but two things are unconfirmed on real
//! Exchange:
//!   1. **Read:** whether a `FindItem` actually *returns* `task:Recurrence`.
//!      The calendar side documents that `SyncFolderItems` drops complex
//!      properties (Recurrence, …) regardless of `AdditionalProperties` and
//!      needs a `GetItem` enrichment pass — `FindItem` on tasks may behave
//!      the same, in which case writes persist server-side but reads come
//!      back as one-shots. This is the most likely failure.
//!   2. **Write:** whether Exchange accepts `<t:Recurrence>` at the position
//!      we emit it in `<t:Task>` (EWS element-order strictness varies; our
//!      existing field order already deviates from the XSD and is accepted,
//!      which is mild evidence it's lenient).
//! If a recurring EWS task misbehaves — recurrence vanishing on save or
//! never reading back — START HERE: `new_task_to_task_item_xml` /
//! `task_to_update_field_xml` (write), `parse_find_task_item_response`
//! (read), and the `task:Recurrence` request in the FindItem body. The fix
//! for case 1 is a `GetItem` enrichment, like the calendar adapter does.
//!
//! Out of scope for the first cut:
//!
//!   - Subtasks. EWS tasks don't model hierarchy.
//!
//! Date semantics: EWS `StartDate` / `DueDate` are `xs:dateTime`
//! even though task UIs treat them as dates. We write Aperio's
//! local `NaiveDate` + optional `NaiveTime` as UTC-tagged datetimes
//! (the local components literally placed into the UTC slot), which
//! is what Outlook itself does on its task side — sharing a task
//! across timezones DOES lose the original local interpretation,
//! but the round-trip with the SAME user stays stable.

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use quick_xml::events::Event as XmlEvent;
use quick_xml::reader::Reader;

use cal_core::{
    apply_task_extras, decode_payload, encode_payload, extras_for_task, recurrence_needs_extras,
    rrule_to_task_recurrence, task_recurrence_to_rrule, MovedFrom, NewTask, Task, TaskList,
    TaskPriority, TaskStatus,
};

use crate::api::{created_item, EwsClient};
use crate::error::{EwsError, EwsResult};
use crate::mapping::{
    created_under_property_xml, parse_ews_recurrence, parse_first_item_id, rrule_to_ews_recurrence,
    split_calendar_id, EwsRecurrence, RecurrenceWalker,
};
use crate::soap::{delete_task_item, escape_xml};

/// DESIGN §9.12: the Aperio-Extras blob rides an invisible EWS extended
/// property (a custom named property — `PropertySetId` + `PropertyName`),
/// so nothing leaks into the user-facing body. The GUID is arbitrary but
/// stable, so every Aperio client reads/writes the same property.
pub(crate) const APERIO_EXTRAS_PROPSET: &str = "1A9B2C8D-4E6F-4A7B-8C9D-0E1F2A3B4C5D";
const APERIO_EXTRAS_PROPNAME: &str = "AperioExtras";

/// The `<t:ExtendedFieldURI>` that names the Aperio-Extras property — shared
/// by the read shape, the create body, and the update field set.
fn aperio_extras_field_uri() -> String {
    format!(
        r#"<t:ExtendedFieldURI PropertySetId="{APERIO_EXTRAS_PROPSET}" PropertyName="{APERIO_EXTRAS_PROPNAME}" PropertyType="String"/>"#
    )
}

// ── Public adapter-side surface ────────────────────────────────────────

/// Enumerate every task folder in the user's mailbox. Mirrors the
/// CalendarFeature `list_calendars` flow, just with `IPF.Task` as
/// the folder-class restriction.
pub async fn list_task_lists(client: &EwsClient) -> EwsResult<Vec<TaskList>> {
    let body = find_task_folders();
    let xml = client.post_soap(body).await?;
    let folders = parse_find_task_folder_response(&xml)?;
    Ok(folders.into_iter().map(to_task_list).collect())
}

/// Pull every task in `list_id`. EWS doesn't have a CalendarView
/// equivalent for tasks — the date window concept doesn't map onto
/// "to-do without a fixed start" — so we ask for every row in the
/// folder. Large task folders aren't common; if we ever need
/// pagination we'll add `IndexedPageItemView` here.
pub async fn get_tasks(client: &EwsClient, list_id: &str) -> EwsResult<Vec<Task>> {
    let (folder_id, change_key) = split_calendar_id(list_id);
    let body = find_tasks_in_folder(&folder_id, change_key.as_deref());
    let xml = client.post_soap(body).await?;
    let parsed = parse_find_task_item_response(&xml)?;
    parsed
        .into_iter()
        .map(|item| to_task(item, list_id))
        .collect()
}

/// Create a new task in `list_id`. Mirrors `create_event` —
/// build the request payload, post the envelope, harvest the
/// server-assigned ItemId from the response, and synthesize the
/// returned `Task` from the request fields. Saves a follow-up
/// GetItem round-trip.
pub async fn create_task(client: &EwsClient, list_id: &str, task: NewTask) -> EwsResult<Task> {
    let (folder_id, folder_change_key) = split_calendar_id(list_id);
    let item_xml = new_task_to_task_item_xml(&task);
    let envelope = create_task_in_folder(&folder_id, folder_change_key.as_deref(), &item_xml);
    let response = client.post_soap(envelope).await?;
    let item_ref = parse_first_item_id(&response)?;
    Ok(build_task_from_new(
        &task,
        list_id,
        &item_ref.id,
        item_ref.change_key,
    ))
}

/// Under which id the task stands that [`create_task`] made under `key`.
pub async fn created_task_id(
    client: &EwsClient,
    list_id: &str,
    key: &str,
) -> EwsResult<Option<String>> {
    let found = created_item(client, list_id, key).await?;
    Ok(found.map(|item| encode_task_id(&item.id, item.change_key.as_deref())))
}

/// Update an existing task. Every field is set or deleted explicitly
/// so EWS clears anything the user removed — matches Aperio's "what
/// you see is what you get" semantic.
pub async fn update_task(client: &EwsClient, task: &Task) -> EwsResult<Task> {
    let (item_id, change_key) = split_calendar_id(&task.id);
    let (set_xml, delete_xml) = task_to_update_field_xml(task);
    let envelope = update_task_item(&item_id, change_key.as_deref(), &set_xml, &delete_xml);
    let response = client.post_soap(envelope).await?;
    let item_ref = parse_first_item_id(&response)?;
    let new_id = encode_task_id(&item_ref.id, item_ref.change_key.as_deref());
    Ok(Task {
        id: new_id,
        etag: item_ref.change_key,
        updated_at: Utc::now(),
        // resurface_date / series_id inherit from `task` via the spread.
        ..as_read_back(task)
    })
}

/// `task`, just written, as the next read gives it ([`to_task`]): whole days, the
/// repeat as Exchange spells it, and without what an Exchange task does not
/// carry. The host keeps the answer as the server's copy,
/// and would take what goes missing at the next read for somebody else's change.
fn as_read_back(task: &Task) -> Task {
    let reminder = match task_reminder(&task.reminders) {
        TaskReminder::At(at) => Some(cal_core::ReminderKind::Absolute { at }),
        TaskReminder::AtDue => Some(cal_core::ReminderKind::Relative { minutes_before: 0 }),
        TaskReminder::Off => None,
    };
    let reminder = reminder.map(|kind| cal_core::Reminder { kind, sound: None });
    Task {
        scheduled_time: None,
        scheduled_end_time: None,
        deadline_time: None,
        recurrence: task
            .recurrence
            .as_ref()
            .map(|rec| recurrence_read_back(rec, recurrence_start(task)).unwrap_or(rec.clone())),
        parent_id: None,
        section_id: None,
        color_label: None,
        reminders: reminder.into_iter().collect(),
        sound: None,
        assignees: Vec::new(),
        ..task.clone()
    }
}

/// `rec`, written from `start` on, as the next read gives it: with the day it
/// falls on, and every year where it was every other one. `None` where it is not
/// written as a pattern of Exchange's.
fn recurrence_read_back(
    rec: &cal_core::TaskRecurrence,
    start: DateTime<Utc>,
) -> Option<cal_core::TaskRecurrence> {
    if recurrence_needs_extras(rec) {
        return None;
    }
    let written = parse_ews_recurrence(&ews_recurrence_xml(rec, start)?).ok()?;
    rrule_to_task_recurrence(&written.to_rrule())
}

/// The day `task`'s repeat counts from.
fn recurrence_start(task: &Task) -> DateTime<Utc> {
    first_day(
        combine_date_time(task.scheduled_date, task.scheduled_time),
        combine_date_time(task.deadline_date, task.deadline_time),
    )
}

/// The start a repeat is written with: Exchange needs one inside its range. A
/// task without a start counts from its deadline, one without either from now.
fn first_day(scheduled: Option<DateTime<Utc>>, deadline: Option<DateTime<Utc>>) -> DateTime<Utc> {
    scheduled.or(deadline).unwrap_or_else(Utc::now)
}

/// Delete a task. A task's `DeleteItem` REQUIRES the `AffectedTaskOccurrences`
/// attribute — EWS rejects it otherwise with `ErrorAffectedTaskOccurrencesRequired`
/// — so it uses the task-specific envelope, NOT the calendar-item one (reusing
/// that is what broke the direct delete + the cross-list move's source-delete).
pub async fn delete_task(client: &EwsClient, task_id: &str) -> EwsResult<()> {
    let (item_id, change_key) = split_calendar_id(task_id);
    let envelope = delete_task_item(&item_id, change_key.as_deref());
    client.post_soap(envelope).await?;
    Ok(())
}

/// Rename a task folder. EWS uses the same `UpdateFolder` operation
/// for any folder type; we just have to send the `<t:TasksFolder>`
/// wrapper inside `SetFolderField` so the server applies the change
/// to the right folder kind.
pub async fn rename_task_list(client: &EwsClient, list_id: &str, new_name: &str) -> EwsResult<()> {
    let (folder_id, _) = split_calendar_id(list_id);
    // Stable list id carries no ChangeKey; UpdateFolder needs one, so
    // harvest a fresh one via FindFolder right before the write.
    let change_key = task_folder_change_key(client, &folder_id).await?;
    let envelope = update_tasks_folder_displayname(&folder_id, change_key.as_deref(), new_name);
    client.post_soap(envelope).await?;
    Ok(())
}

/// Resolve the current ChangeKey for a tasks `folder_id` via
/// FindFolder. The stable task-list id carries only the folder
/// EntryID (the ChangeKey is volatile), so writes that need a
/// ChangeKey harvest a fresh one here.
async fn task_folder_change_key(client: &EwsClient, folder_id: &str) -> EwsResult<Option<String>> {
    let xml = client.post_soap(find_task_folders()).await?;
    let folders = parse_find_task_folder_response(&xml)?;
    Ok(folders
        .into_iter()
        .find(|f| f.folder_id == folder_id)
        .and_then(|f| f.change_key))
}

/// Create a new task folder (`IPF.Task`) under the mailbox root via
/// `CreateFolder`. The server-assigned FolderId + ChangeKey come back
/// in the response and get packed into the cal-core `TaskList.id` the
/// same way the listing path does, so the next round-trip can address
/// the new folder unchanged. `parent_id` is ignored — Aperio models
/// EWS task folders as a flat list (no nested task projects).
pub async fn create_task_list(client: &EwsClient, name: &str) -> EwsResult<TaskList> {
    let envelope = create_tasks_folder(name);
    let xml = client.post_soap(envelope).await?;
    let folder = parse_find_task_folder_response(&xml)?
        .into_iter()
        .next()
        .ok_or_else(|| EwsError::Protocol("CreateFolder response carried no FolderId".into()))?;
    // A CreateFolder response is IdOnly — the server doesn't echo the
    // DisplayName — so stamp the requested name back onto the result.
    let mut list = to_task_list(folder);
    list.name = name.to_string();
    Ok(list)
}

/// Delete a task folder via `DeleteFolder`. We move it to Deleted
/// Items (`MoveToDeletedItems`) rather than hard-deleting it, so a
/// mis-click stays recoverable from the user's mailbox; either way the
/// folder disappears from Aperio's task-list view.
pub async fn delete_task_list(client: &EwsClient, list_id: &str) -> EwsResult<()> {
    let (folder_id, change_key) = split_calendar_id(list_id);
    let envelope = delete_folder(&folder_id, change_key.as_deref());
    client.post_soap(envelope).await?;
    Ok(())
}

// ── SOAP envelope helpers (task-specific) ──────────────────────────────

const ENVELOPE_PRELUDE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Header>
    <t:RequestServerVersion Version="Exchange2013_SP1"/>
  </soap:Header>
  <soap:Body>"#;

const ENVELOPE_EPILOGUE: &str = r#"  </soap:Body>
</soap:Envelope>"#;

fn wrap(body: &str) -> String {
    format!("{ENVELOPE_PRELUDE}\n{body}\n{ENVELOPE_EPILOGUE}")
}

/// SOAP body for `FindFolder`: walk every folder under the user's
/// mailbox root, restricted to `IPF.Task`. `Deep` traversal pulls in
/// subfolders too — users sometimes keep a "Project/Subproject" tree
/// rather than a flat list.
pub fn find_task_folders() -> String {
    let body = r#"    <m:FindFolder Traversal="Deep">
      <m:FolderShape>
        <t:BaseShape>AllProperties</t:BaseShape>
      </m:FolderShape>
      <m:Restriction>
        <t:IsEqualTo>
          <t:FieldURI FieldURI="folder:FolderClass"/>
          <t:FieldURIOrConstant>
            <t:Constant Value="IPF.Task"/>
          </t:FieldURIOrConstant>
        </t:IsEqualTo>
      </m:Restriction>
      <m:ParentFolderIds>
        <t:DistinguishedFolderId Id="msgfolderroot"/>
      </m:ParentFolderIds>
    </m:FindFolder>"#;
    wrap(body)
}

/// SOAP body for `FindItem` with a `Shallow` traversal over a task
/// folder. Default shape plus the task-specific fields we need to
/// reconstruct a cal-core `Task` without per-row GetItem traffic.
///
/// ⚠ It also requests `task:Recurrence`, but it's UNVERIFIED whether
/// `FindItem` returns that complex property on live Exchange — the
/// calendar `SyncFolderItems` drops complex properties and needs a
/// `GetItem` enrichment. If recurring tasks read back as one-shots, this
/// is why; see the module docs.
pub fn find_tasks_in_folder(folder_id: &str, change_key: Option<&str>) -> String {
    let folder_id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:FolderId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(folder_id),
            escape_xml(ck)
        ),
        None => format!(r#"<t:FolderId Id="{}"/>"#, escape_xml(folder_id)),
    };
    let extras_field_uri = aperio_extras_field_uri();
    let body = format!(
        r#"    <m:FindItem Traversal="Shallow">
      <m:ItemShape>
        <t:BaseShape>Default</t:BaseShape>
        <t:AdditionalProperties>
          <t:FieldURI FieldURI="item:Body"/>
          <t:FieldURI FieldURI="item:DateTimeCreated"/>
          <t:FieldURI FieldURI="item:LastModifiedTime"/>
          <t:FieldURI FieldURI="item:Importance"/>
          <t:FieldURI FieldURI="item:ReminderIsSet"/>
          <t:FieldURI FieldURI="item:ReminderDueBy"/>
          <t:FieldURI FieldURI="task:StartDate"/>
          <t:FieldURI FieldURI="task:DueDate"/>
          <t:FieldURI FieldURI="task:CompleteDate"/>
          <t:FieldURI FieldURI="task:Status"/>
          <t:FieldURI FieldURI="task:Recurrence"/>
          {extras_field_uri}
        </t:AdditionalProperties>
      </m:ItemShape>
      <m:ParentFolderIds>
        {folder_id_attr}
      </m:ParentFolderIds>
    </m:FindItem>"#,
    );
    wrap(&body)
}

/// SOAP body for `CreateItem` into a task folder. Wraps the
/// pre-rendered `<t:Task>` payload in the appropriate envelope,
/// pinning `SavedItemFolderId` so the server files the task under
/// the right folder rather than the default one.
fn create_task_in_folder(folder_id: &str, change_key: Option<&str>, task_item_xml: &str) -> String {
    let folder_id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:FolderId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(folder_id),
            escape_xml(ck),
        ),
        None => format!(r#"<t:FolderId Id="{}"/>"#, escape_xml(folder_id)),
    };
    let body = format!(
        r#"    <m:CreateItem MessageDisposition="SaveOnly">
      <m:SavedItemFolderId>
        {folder_id_attr}
      </m:SavedItemFolderId>
      <m:Items>
{task_item_xml}
      </m:Items>
    </m:CreateItem>"#,
    );
    wrap(&body)
}

/// SOAP body for `UpdateItem` against a Task. The envelope is
/// almost identical to `update_calendar_item` — different defaults
/// for the meeting-invitation flags (tasks don't have them) and
/// no need to send meeting cancellations.
fn update_task_item(
    item_id: &str,
    change_key: Option<&str>,
    set_fields_xml: &str,
    delete_fields_xml: &str,
) -> String {
    let id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:ItemId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(item_id),
            escape_xml(ck),
        ),
        None => format!(r#"<t:ItemId Id="{}"/>"#, escape_xml(item_id)),
    };
    let body = format!(
        r#"    <m:UpdateItem ConflictResolution="AlwaysOverwrite"
                   MessageDisposition="SaveOnly">
      <m:ItemChanges>
        <t:ItemChange>
          {id_attr}
          <t:Updates>
{set_fields_xml}{delete_fields_xml}
          </t:Updates>
        </t:ItemChange>
      </m:ItemChanges>
    </m:UpdateItem>"#,
    );
    wrap(&body)
}

/// `UpdateFolder` for the task-folder display name. EWS wants the
/// `<t:TasksFolder>` wrapper (not `<t:CalendarFolder>`) so the
/// server knows which folder type it's mutating.
fn update_tasks_folder_displayname(
    folder_id: &str,
    change_key: Option<&str>,
    new_name: &str,
) -> String {
    let id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:FolderId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(folder_id),
            escape_xml(ck),
        ),
        None => format!(r#"<t:FolderId Id="{}"/>"#, escape_xml(folder_id)),
    };
    let name = escape_xml(new_name);
    let body = format!(
        r#"    <m:UpdateFolder>
      <m:FolderChanges>
        <t:FolderChange>
          {id_attr}
          <t:Updates>
            <t:SetFolderField>
              <t:FieldURI FieldURI="folder:DisplayName"/>
              <t:TasksFolder>
                <t:DisplayName>{name}</t:DisplayName>
              </t:TasksFolder>
            </t:SetFolderField>
          </t:Updates>
        </t:FolderChange>
      </m:FolderChanges>
    </m:UpdateFolder>"#,
    );
    wrap(&body)
}

/// SOAP body for `CreateFolder`: create a single `<t:TasksFolder>`
/// with the supplied display name directly under the distinguished
/// `msgfolderroot`. The `<t:TasksFolder>` wrapper (vs `<t:Folder>`)
/// makes EWS stamp the folder class as `IPF.Task`, so it shows up
/// under the `list_task_lists` restriction on the next sync.
fn create_tasks_folder(name: &str) -> String {
    let name = escape_xml(name);
    let body = format!(
        r#"    <m:CreateFolder>
      <m:ParentFolderId>
        <t:DistinguishedFolderId Id="msgfolderroot"/>
      </m:ParentFolderId>
      <m:Folders>
        <t:TasksFolder>
          <t:DisplayName>{name}</t:DisplayName>
        </t:TasksFolder>
      </m:Folders>
    </m:CreateFolder>"#,
    );
    wrap(&body)
}

/// SOAP body for `DeleteFolder` with `DeleteType="MoveToDeletedItems"`
/// — the recoverable delete. EWS moves the whole folder (and the tasks
/// inside it) into Deleted Items.
fn delete_folder(folder_id: &str, change_key: Option<&str>) -> String {
    let id_attr = match change_key {
        Some(ck) => format!(
            r#"<t:FolderId Id="{}" ChangeKey="{}"/>"#,
            escape_xml(folder_id),
            escape_xml(ck),
        ),
        None => format!(r#"<t:FolderId Id="{}"/>"#, escape_xml(folder_id)),
    };
    let body = format!(
        r#"    <m:DeleteFolder DeleteType="MoveToDeletedItems">
      <m:FolderIds>
        {id_attr}
      </m:FolderIds>
    </m:DeleteFolder>"#,
    );
    wrap(&body)
}

// ── Parsers ────────────────────────────────────────────────────────────

/// One task folder pulled from a `FindFolder` response.
#[derive(Debug, Clone)]
pub struct ParsedTaskFolder {
    pub folder_id: String,
    pub change_key: Option<String>,
    pub display_name: String,
}

/// Walk a `FindFolderResponse` body emitted with the IPF.Task
/// restriction and yield one `ParsedTaskFolder` per
/// `<t:TasksFolder>` block.
pub fn parse_find_task_folder_response(xml: &str) -> EwsResult<Vec<ParsedTaskFolder>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    let mut folders = Vec::new();
    let mut inside_folder = false;
    let mut current = ParsedTaskFolder {
        folder_id: String::new(),
        change_key: None,
        display_name: String::new(),
    };
    let mut text_target: Option<&'static str> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) | Ok(XmlEvent::Empty(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"tasksfolder" {
                    inside_folder = true;
                    current = ParsedTaskFolder {
                        folder_id: String::new(),
                        change_key: None,
                        display_name: String::new(),
                    };
                }
                if inside_folder && local == b"folderid" {
                    for a in e.attributes().flatten() {
                        let key = a.key.as_ref();
                        if key.eq_ignore_ascii_case(b"Id") {
                            current.folder_id = String::from_utf8_lossy(&a.value).into_owned();
                        } else if key.eq_ignore_ascii_case(b"ChangeKey") {
                            current.change_key =
                                Some(String::from_utf8_lossy(&a.value).into_owned());
                        }
                    }
                }
                if inside_folder && local == b"displayname" {
                    text_target = Some("name");
                }
            }
            Ok(XmlEvent::End(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"displayname" {
                    text_target = None;
                }
                if local == b"tasksfolder" {
                    if !current.folder_id.is_empty() {
                        folders.push(current.clone());
                    }
                    inside_folder = false;
                }
            }
            Ok(XmlEvent::Text(t)) if text_target == Some("name") => {
                let s = t.unescape().map(|c| c.to_string()).unwrap_or_default();
                current.display_name.push_str(&s);
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => {
                return Err(EwsError::Protocol(format!("xml parse: {err}")));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(folders)
}

/// One task item pulled from a `FindItem` response.
#[derive(Debug, Clone, Default)]
pub struct ParsedTask {
    pub item_id: String,
    pub change_key: Option<String>,
    pub subject: String,
    pub body: Option<String>,
    pub status: Option<String>,
    pub importance: Option<String>,
    pub start_date: Option<DateTime<Utc>>,
    pub due_date: Option<DateTime<Utc>>,
    pub complete_date: Option<DateTime<Utc>>,
    pub reminder_is_set: bool,
    pub reminder_due_by: Option<DateTime<Utc>>,
    pub created: Option<DateTime<Utc>>,
    pub last_modified: Option<DateTime<Utc>>,
    /// Parsed `<t:Recurrence>` subtree, `None` for a one-shot task.
    pub recurrence: Option<EwsRecurrence>,
    /// Raw `aperio:<v>:<b64>` payload from the `AperioExtras` extended
    /// property (DESIGN §9.12), `None` when the property isn't present.
    pub extras_payload: Option<String>,
}

/// Walk a `FindItemResponse` body whose `<t:Items>` carries
/// `<t:Task>` rows, tracking the task-specific fields.
pub fn parse_find_task_item_response(xml: &str) -> EwsResult<Vec<ParsedTask>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    let mut items = Vec::new();
    let mut inside_item = false;
    let mut current = ParsedTask::default();
    let mut text_target: Option<&'static str> = None;
    // Some(_) while inside a `<t:Recurrence>` subtree — events route to the
    // shared walker instead of the flat field map (mirrors the calendar
    // parser), so pattern/range elements don't collide with the task's
    // own `<t:Status>` / date fields.
    let mut recurrence_walker: Option<RecurrenceWalker> = None;
    // Some(_) while inside a `<t:ExtendedProperty>`; `ext_is_aperio` flips on
    // once its `<t:ExtendedFieldURI>` matches the AperioExtras named property.
    let mut in_ext_prop = false;
    let mut ext_is_aperio = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) | Ok(XmlEvent::Empty(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"task" {
                    inside_item = true;
                    current = ParsedTask::default();
                    continue;
                }
                if !inside_item {
                    continue;
                }
                // Inside `<t:Recurrence>`: hand every start to the walker.
                if let Some(walker) = recurrence_walker.as_mut() {
                    walker.observe_start(local.as_slice());
                    continue;
                }
                match local.as_slice() {
                    b"recurrence" => {
                        recurrence_walker = Some(RecurrenceWalker::default());
                    }
                    b"extendedproperty" => {
                        in_ext_prop = true;
                        ext_is_aperio = false;
                    }
                    b"extendedfielduri" if in_ext_prop => {
                        let mut set_ok = false;
                        let mut name_ok = false;
                        for a in e.attributes().flatten() {
                            let key = a.key.as_ref();
                            if key.eq_ignore_ascii_case(b"PropertySetId") {
                                set_ok = a
                                    .value
                                    .eq_ignore_ascii_case(APERIO_EXTRAS_PROPSET.as_bytes());
                            } else if key.eq_ignore_ascii_case(b"PropertyName") {
                                name_ok = a.value.as_ref() == APERIO_EXTRAS_PROPNAME.as_bytes();
                            }
                        }
                        ext_is_aperio = set_ok && name_ok;
                    }
                    b"value" if in_ext_prop && ext_is_aperio => {
                        text_target = Some("extras_value");
                    }
                    b"itemid" => {
                        for a in e.attributes().flatten() {
                            let key = a.key.as_ref();
                            if key.eq_ignore_ascii_case(b"Id") {
                                current.item_id = String::from_utf8_lossy(&a.value).into_owned();
                            } else if key.eq_ignore_ascii_case(b"ChangeKey") {
                                current.change_key =
                                    Some(String::from_utf8_lossy(&a.value).into_owned());
                            }
                        }
                    }
                    b"subject" => text_target = Some("subject"),
                    b"body" => text_target = Some("body"),
                    b"status" => text_target = Some("status"),
                    b"importance" => text_target = Some("importance"),
                    b"startdate" => text_target = Some("start_date"),
                    b"duedate" => text_target = Some("due_date"),
                    b"completedate" => text_target = Some("complete_date"),
                    b"reminderisset" => text_target = Some("reminder_on"),
                    b"reminderdueby" => text_target = Some("reminder_due_by"),
                    b"datetimecreated" => text_target = Some("created"),
                    b"lastmodifiedtime" => text_target = Some("modified"),
                    _ => {}
                }
            }
            Ok(XmlEvent::End(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"task" {
                    if !current.item_id.is_empty() {
                        items.push(std::mem::take(&mut current));
                    }
                    inside_item = false;
                    recurrence_walker = None;
                    continue;
                }
                // Recurrence outer-end → finish the walker (a malformed /
                // unsupported subtree only nukes THIS row's recurrence, never
                // the whole parse). Inner ends route in via observe_end.
                if local.as_slice() == b"recurrence" {
                    if let Some(walker) = recurrence_walker.take() {
                        if let Ok(rec) = walker.finish() {
                            current.recurrence = Some(rec);
                        }
                    }
                    text_target = None;
                    continue;
                }
                if local.as_slice() == b"extendedproperty" {
                    in_ext_prop = false;
                    ext_is_aperio = false;
                    text_target = None;
                    continue;
                }
                if let Some(walker) = recurrence_walker.as_mut() {
                    walker.observe_end_generic();
                    continue;
                }
                text_target = None;
            }
            Ok(XmlEvent::Text(t)) => {
                let raw = match t.unescape() {
                    Ok(c) => c.to_string(),
                    Err(_) => continue,
                };
                let s = raw.trim();
                if s.is_empty() {
                    continue;
                }
                // Recurrence subtree text routes to the walker.
                if let Some(walker) = recurrence_walker.as_mut() {
                    walker.observe_text(s);
                    continue;
                }
                if text_target.is_none() {
                    continue;
                }
                match text_target {
                    Some("subject") => current.subject.push_str(s),
                    Some("body") => {
                        current.body.get_or_insert_with(String::new).push_str(s);
                    }
                    Some("status") => {
                        current.status.get_or_insert_with(String::new).push_str(s);
                    }
                    Some("importance") => {
                        current
                            .importance
                            .get_or_insert_with(String::new)
                            .push_str(s);
                    }
                    Some("start_date") => current.start_date = parse_ews_datetime(s),
                    Some("due_date") => current.due_date = parse_ews_datetime(s),
                    Some("complete_date") => {
                        current.complete_date = parse_ews_datetime(s);
                    }
                    Some("reminder_on") => {
                        current.reminder_is_set = s.eq_ignore_ascii_case("true");
                    }
                    Some("reminder_due_by") => {
                        current.reminder_due_by = parse_ews_datetime(s);
                    }
                    Some("created") => current.created = parse_ews_datetime(s),
                    Some("modified") => current.last_modified = parse_ews_datetime(s),
                    Some("extras_value") => {
                        current
                            .extras_payload
                            .get_or_insert_with(String::new)
                            .push_str(s);
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => {
                return Err(EwsError::Protocol(format!("xml parse: {err}")));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(items)
}

// ── Mappers (parsed ↔ cal-core) ───────────────────────────────────────

/// Translate a parsed folder into a cal-core `TaskList`. The folder
/// id + change key get packed into a single string (separator `|`,
/// same format CalDAV / calendar folders use) so the command layer
/// can pass it back to `get_tasks` unchanged.
pub fn to_task_list(folder: ParsedTaskFolder) -> TaskList {
    // Stable id = folder EntryID only. The folder's ChangeKey is
    // volatile, so embedding it would rotate the id on every folder
    // change and orphan the host cache (see `mapping::to_calendar`).
    // Rename harvests a fresh ChangeKey at write time instead.
    TaskList {
        color_label: None,
        id: folder.folder_id,
        name: if folder.display_name.is_empty() {
            "Tasks".into()
        } else {
            folder.display_name
        },
        color: None,
        default_sound: None,
        embedded_in_calendar: None,
        parent_id: None,
        read_only: false,
    }
}

/// Translate a parsed task into a cal-core `Task`. EWS UTC datetimes
/// are split into date + optional time per the convention documented
/// at the top of this module: a `00:00:00 UTC` time-of-day round-trips
/// as "no time set", anything else surfaces as the explicit time.
pub fn to_task(item: ParsedTask, list_id: &str) -> EwsResult<Task> {
    let id = encode_task_id(&item.item_id, item.change_key.as_deref());

    let status = item
        .status
        .as_deref()
        .map(ews_status_to_task_status)
        .unwrap_or(TaskStatus::Open);
    let priority = item
        .importance
        .as_deref()
        .map(ews_importance_to_priority)
        .unwrap_or(TaskPriority::Medium);

    let (scheduled_date, scheduled_time) = split_ews_date(item.start_date);
    let (deadline_date, deadline_time) = split_ews_date(item.due_date);

    let reminders = if item.reminder_is_set {
        // EWS surfaces a single reminder via `ReminderDueBy` (the
        // absolute time the reminder fires) — model it as
        // `Reminder::Absolute` so reading + writing don't have to
        // guess at the offset from the task's due date.
        if let Some(at) = item.reminder_due_by {
            vec![cal_core::Reminder {
                kind: cal_core::ReminderKind::Absolute { at },
                sound: None,
            }]
        } else {
            // `ReminderIsSet=true` without a `ReminderDueBy`: a reminder
            // with no time of its own, which Exchange takes and keeps
            // (live, 2026-11-08). Read as "at the due date" (relative 0),
            // and written back in this same shape (`task_reminder`), so a
            // save never switches it off.
            vec![cal_core::Reminder {
                kind: cal_core::ReminderKind::Relative { minutes_before: 0 },
                sound: None,
            }]
        }
    } else {
        Vec::new()
    };

    // EWS recurrence → RRULE (the shared EwsRecurrence walker) → the
    // structured TaskRecurrence. Shapes the model can't hold (relative
    // monthly/yearly) collapse to their plain frequency on the way. The
    // AperioExtras property (DESIGN §9.12) then overlays the on-demand axes /
    // resurface_date / series_id, overriding the RRULE-derived recurrence
    // when it carries one.
    let mut recurrence = item
        .recurrence
        .as_ref()
        .and_then(|r| rrule_to_task_recurrence(&r.to_rrule()));
    let mut resurface_date = None;
    let mut moved_from = MovedFrom::default();
    let mut series_id = None;
    let mut effort = cal_core::TaskEffort::default();
    let mut deadline_reminder_days = None;
    if let Some(extras) = item.extras_payload.as_deref().and_then(decode_payload) {
        apply_task_extras(
            &extras,
            &mut recurrence,
            &mut resurface_date,
            &mut series_id,
            &mut effort,
            &mut deadline_reminder_days,
            &mut moved_from,
        );
    }

    Ok(Task {
        left_out: Vec::new(),
        pending: None,
        was: None,
        original_left_in: None,
        assignees: Vec::new(),
        id,
        list_id: list_id.to_string(),
        title: item.subject,
        description: item.body,
        status,
        priority,
        effort,
        scheduled_date,
        scheduled_time,
        // An Exchange task has StartDate and DueDate at day granularity and
        // nothing that gives either a length.
        scheduled_end_time: None,
        deadline_date,
        deadline_time,
        deadline_reminder_days,
        recurrence,
        parent_id: None,
        section_id: None,
        color_label: None,
        reminders,
        sound: None,
        created_at: item.created.unwrap_or_else(Utc::now),
        updated_at: item.last_modified.unwrap_or_else(Utc::now),
        completed_at: item.complete_date,
        etag: item.change_key,
        resurface_date,
        moved_from,
        series_id,
    })
}

/// Build the `<t:Task>` body that goes inside a `CreateItem`
/// envelope. Only the fields Aperio actually models get written;
/// anything missing is omitted (EWS treats absent fields as
/// "unset"). The `Recurrence` element is intentionally NOT emitted
/// in this first cut — recurring tasks would need their own
/// `<t:TaskRecurrence>` shape; a `tracing::warn` flags the drop.
pub fn new_task_to_task_item_xml(task: &NewTask) -> String {
    let mut out = String::new();
    out.push_str("        <t:Task>\n");
    out.push_str(&format!(
        "          <t:Subject>{}</t:Subject>\n",
        escape_xml(&task.title)
    ));
    if let Some(desc) = task.description.as_deref().filter(|s| !s.is_empty()) {
        out.push_str(&format!(
            "          <t:Body BodyType=\"Text\">{}</t:Body>\n",
            escape_xml(desc)
        ));
    }
    out.push_str(&format!(
        "          <t:Importance>{}</t:Importance>\n",
        priority_to_ews_importance(task.priority),
    ));

    // Reminders: EWS supports a single reminder via `ReminderIsSet`
    // + `ReminderDueBy`, written in the shape `to_task` reads back
    // ([`task_reminder`]).
    match task_reminder(&task.reminders) {
        TaskReminder::At(at) => {
            out.push_str("          <t:ReminderIsSet>true</t:ReminderIsSet>\n");
            out.push_str(&format!(
                "          <t:ReminderDueBy>{}</t:ReminderDueBy>\n",
                format_ews_datetime(at),
            ));
        }
        TaskReminder::AtDue => {
            out.push_str("          <t:ReminderIsSet>true</t:ReminderIsSet>\n");
        }
        TaskReminder::Off => {
            out.push_str("          <t:ReminderIsSet>false</t:ReminderIsSet>\n");
        }
    }

    // DESIGN §9.12: the Aperio-Extras blob rides an invisible extended
    // property. It's an ItemType field, so it sits before the TaskType
    // fields (StartDate / DueDate / Recurrence / Status) below.
    if let Some(prop) = aperio_extras_property_xml(
        task.recurrence.as_ref(),
        task.resurface_date,
        task.series_id.as_deref(),
        task.effort,
        task.deadline_reminder_days,
        task.moved_from,
    ) {
        out.push_str("          ");
        out.push_str(&prop);
        out.push('\n');
    }
    // Found by it where the answer to the create gets lost ([`created_task_id`]).
    out.push_str(&created_under_property_xml(task.key.as_deref()));

    if let Some(start) = combine_date_time(task.scheduled_date, task.scheduled_time) {
        out.push_str(&format!(
            "          <t:StartDate>{}</t:StartDate>\n",
            format_ews_datetime(start),
        ));
    }
    if let Some(due) = combine_date_time(task.deadline_date, task.deadline_time) {
        out.push_str(&format!(
            "          <t:DueDate>{}</t:DueDate>\n",
            format_ews_datetime(due),
        ));
    }
    // Recurrence sits before Status in the EWS Task schema. Anchor the
    // pattern at the task's start (or due, or now) — EWS needs a StartDate
    // inside the recurrence range. A backlog/on-demand rule (DESIGN §9.12)
    // has no EWS recurrence expression and rides the extras property above
    // instead, so only a plain scheduled rule emits `<t:Recurrence>`.
    if let Some(rec) = task
        .recurrence
        .as_ref()
        .filter(|r| !recurrence_needs_extras(r))
    {
        let start = first_day(
            combine_date_time(task.scheduled_date, task.scheduled_time),
            combine_date_time(task.deadline_date, task.deadline_time),
        );
        if let Some(rec_xml) = ews_recurrence_xml(rec, start) {
            out.push_str("          ");
            out.push_str(&rec_xml);
            out.push('\n');
        }
    }
    out.push_str(&format!(
        "          <t:Status>{}</t:Status>\n",
        task_status_to_ews(task.status),
    ));

    out.push_str("        </t:Task>");
    out
}

/// Build the `<t:Recurrence>` XML for a task recurrence, anchored at
/// `start` (EWS needs a start inside the range). `None` when the rule
/// can't be expressed in EWS — the recurrence capability greys those out,
/// so this only guards against a stray rule arriving from elsewhere.
///
/// A yearly task names its day and never its month, which is the one it
/// starts in; and Exchange has no interval in a yearly pattern, so a task
/// moved here with "every two years" repeats every year (TODO.md).
fn ews_recurrence_xml(rec: &cal_core::TaskRecurrence, start: DateTime<Utc>) -> Option<String> {
    let first_day = start.date_naive();
    let rule = if rec.frequency == cal_core::RecurrenceFrequency::Yearly {
        let yearly = cal_core::TaskRecurrence {
            interval: 1,
            ..rec.clone()
        };
        format!(
            "{};BYMONTH={}",
            task_recurrence_to_rrule(&yearly),
            first_day.month()
        )
    } else {
        task_recurrence_to_rrule(rec)
    };
    rrule_to_ews_recurrence(&rule, first_day).ok()
}

/// Build the `<t:ExtendedProperty>` element carrying the Aperio-Extras blob
/// (DESIGN §9.12), or `None` when there's nothing to carry. The base64
/// payload is XML-escaped defensively even though it has no XML-special
/// characters.
fn aperio_extras_property_xml(
    recurrence: Option<&cal_core::TaskRecurrence>,
    resurface_date: Option<NaiveDate>,
    series_id: Option<&str>,
    effort: cal_core::TaskEffort,
    deadline_reminder_days: Option<i64>,
    moved_from: MovedFrom,
) -> Option<String> {
    let extras = extras_for_task(
        recurrence,
        resurface_date,
        series_id,
        effort,
        deadline_reminder_days,
        moved_from,
    );
    let payload = encode_payload(&extras)?;
    Some(format!(
        "<t:ExtendedProperty>{}<t:Value>{}</t:Value></t:ExtendedProperty>",
        aperio_extras_field_uri(),
        escape_xml(&payload),
    ))
}

/// Build the `<t:Updates>` body for an `UpdateItem` envelope —
/// returns `(set_fields_xml, delete_fields_xml)`. Every field a
/// task has either gets a `SetItemField` (when the value is
/// present) or a `DeleteItemField` (when the user cleared it).
pub fn task_to_update_field_xml(task: &Task) -> (String, String) {
    let mut set = String::new();
    let mut del = String::new();

    push_set_task_string(&mut set, "item:Subject", "Subject", &task.title);
    match task.description.as_deref().filter(|s| !s.is_empty()) {
        Some(desc) => push_set_task_body(&mut set, desc),
        None => del.push_str(&delete_field_xml("item:Body")),
    }
    push_set_task_raw(
        &mut set,
        "item:Importance",
        "Importance",
        priority_to_ews_importance(task.priority),
    );
    push_set_task_raw(
        &mut set,
        "task:Status",
        "Status",
        task_status_to_ews(task.status),
    );

    match combine_date_time(task.scheduled_date, task.scheduled_time) {
        Some(start) => {
            push_set_task_datetime(&mut set, "task:StartDate", "StartDate", start);
        }
        None => del.push_str(&delete_field_xml("task:StartDate")),
    }
    match combine_date_time(task.deadline_date, task.deadline_time) {
        Some(due) => {
            push_set_task_datetime(&mut set, "task:DueDate", "DueDate", due);
        }
        None => del.push_str(&delete_field_xml("task:DueDate")),
    }

    match task_reminder(&task.reminders) {
        TaskReminder::At(at) => {
            push_set_task_raw(&mut set, "item:ReminderIsSet", "ReminderIsSet", "true");
            push_set_task_datetime(&mut set, "item:ReminderDueBy", "ReminderDueBy", at);
        }
        TaskReminder::AtDue => {
            push_set_task_raw(&mut set, "item:ReminderIsSet", "ReminderIsSet", "true");
            del.push_str(&delete_field_xml("item:ReminderDueBy"));
        }
        TaskReminder::Off => {
            push_set_task_raw(&mut set, "item:ReminderIsSet", "ReminderIsSet", "false");
            del.push_str(&delete_field_xml("item:ReminderDueBy"));
        }
    }

    // Only a plain scheduled rule rides EWS's native recurrence; a
    // backlog/on-demand rule is cleared here and rides the extras property
    // below (DESIGN §9.12).
    match task
        .recurrence
        .as_ref()
        .filter(|r| !recurrence_needs_extras(r))
    {
        Some(rec) => {
            if let Some(rec_xml) = ews_recurrence_xml(rec, recurrence_start(task)) {
                set.push_str(&format!(
                    "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"task:Recurrence\"/>\n              <t:Task>\n                {rec_xml}\n              </t:Task>\n            </t:SetItemField>\n",
                ));
            }
        }
        None => del.push_str(&delete_field_xml("task:Recurrence")),
    }

    // Aperio-Extras extended property: set it when there's something to
    // carry, otherwise delete it so a cleared backlog rule doesn't linger.
    match aperio_extras_property_xml(
        task.recurrence.as_ref(),
        task.resurface_date,
        task.series_id.as_deref(),
        task.effort,
        task.deadline_reminder_days,
        task.moved_from,
    ) {
        Some(prop) => {
            let field_uri = aperio_extras_field_uri();
            set.push_str(&format!(
                "            <t:SetItemField>\n              {field_uri}\n              <t:Task>\n                {prop}\n              </t:Task>\n            </t:SetItemField>\n",
            ));
        }
        None => del.push_str(&format!(
            "            <t:DeleteItemField>\n              {}\n            </t:DeleteItemField>\n",
            aperio_extras_field_uri(),
        )),
    }

    (set, del)
}

// ── Helpers ────────────────────────────────────────────────────────────

/// Same shape as the calendar adapter's id encoding minus the
/// EventIdKind prefix — tasks don't have a Single/Occurrence split,
/// so the kind discriminator isn't needed.
fn encode_task_id(item_id: &str, change_key: Option<&str>) -> String {
    match change_key {
        Some(ck) => format!("{item_id}|{ck}"),
        None => item_id.to_string(),
    }
}

/// Map EWS `<t:Status>` enum values onto Aperio's `TaskStatus`. The
/// EWS `WaitingOnOthers` and `Deferred` states have no direct Aperio
/// equivalent — both map to `open` so the task still surfaces in
/// the day-start review. Round-trip from Aperio: `cancelled` writes
/// as `Deferred` (closest semantic match — "set aside, not actively
/// worked on").
fn ews_status_to_task_status(s: &str) -> TaskStatus {
    match s {
        "NotStarted" => TaskStatus::Open,
        "InProgress" => TaskStatus::InProgress,
        "Completed" => TaskStatus::Completed,
        "Deferred" => TaskStatus::Cancelled,
        "WaitingOnOthers" => TaskStatus::Open,
        _ => TaskStatus::Open,
    }
}

fn task_status_to_ews(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Open => "NotStarted",
        TaskStatus::InProgress => "InProgress",
        TaskStatus::Completed => "Completed",
        TaskStatus::Cancelled => "Deferred",
    }
}

fn ews_importance_to_priority(s: &str) -> TaskPriority {
    match s {
        "Low" => TaskPriority::Low,
        "High" => TaskPriority::High,
        // EWS surfaces "Normal" for the default and the enum has no
        // other defined values — anything unknown falls back to
        // medium for safety.
        _ => TaskPriority::Medium,
    }
}

fn priority_to_ews_importance(p: TaskPriority) -> &'static str {
    match p {
        TaskPriority::Low => "Low",
        TaskPriority::Medium => "Normal",
        TaskPriority::High => "High",
    }
}

/// EWS task dates come back as UTC `xs:dateTime` even when the user
/// only chose a date. Convention (documented at the top of this
/// module): the UTC date is what Aperio shows as the local date, and
/// a UTC time of exactly `00:00:00` means "no time set". Anything
/// non-midnight surfaces as the explicit time-of-day.
fn split_ews_date(dt: Option<DateTime<Utc>>) -> (Option<NaiveDate>, Option<NaiveTime>) {
    match dt {
        Some(d) => {
            let naive = d.naive_utc();
            let date = naive.date();
            let time = naive.time();
            let time_opt = if time == NaiveTime::from_hms_opt(0, 0, 0).unwrap() {
                None
            } else {
                Some(time)
            };
            (Some(date), time_opt)
        }
        None => (None, None),
    }
}

/// Inverse of `split_ews_date`: place the local date + optional time
/// into the UTC slot the EWS field expects. No timezone math —
/// matches Outlook's task semantics where dates are wall-clock
/// without a zone.
fn combine_date_time(date: Option<NaiveDate>, time: Option<NaiveTime>) -> Option<DateTime<Utc>> {
    let d = date?;
    let t = time.unwrap_or_else(|| NaiveTime::from_hms_opt(0, 0, 0).expect("00:00 valid"));
    Some(DateTime::<Utc>::from_naive_utc_and_offset(
        NaiveDateTime::new(d, t),
        Utc,
    ))
}

/// EWS serialises timestamps as `YYYY-MM-DDTHH:MM:SSZ` (with optional
/// fractional seconds). RFC 3339 parsing handles both shapes.
fn parse_ews_datetime(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

fn format_ews_datetime(ts: DateTime<Utc>) -> String {
    ts.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn first_absolute_reminder(reminders: &[cal_core::Reminder]) -> Option<DateTime<Utc>> {
    reminders.iter().find_map(|r| match &r.kind {
        cal_core::ReminderKind::Absolute { at } => Some(*at),
        _ => None,
    })
}

/// The one reminder an Exchange task carries, as the write sends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskReminder {
    /// `ReminderIsSet` with `ReminderDueBy`: a fixed time.
    At(DateTime<Utc>),
    /// `ReminderIsSet` without `ReminderDueBy`: what `to_task` reads as "at
    /// the due date" (relative 0). Live on 2026-11-08 (Toni's Exchange 2019,
    /// `ews-tasks probe`): Exchange takes and keeps that shape. Writing it
    /// back is what keeps the reminder; this write used to send
    /// `ReminderIsSet=false` for it, so every save — ticking off, a priority,
    /// a drag, the silent deadline pin — switched the reminder off, and a new
    /// task with "at due" arrived without one.
    AtDue,
    Off,
}

/// The first fixed time wins, else "at the due date"; any other relative
/// reminder has no place in Exchange's single field and is not sent.
fn task_reminder(reminders: &[cal_core::Reminder]) -> TaskReminder {
    if let Some(at) = first_absolute_reminder(reminders) {
        return TaskReminder::At(at);
    }
    let at_due = reminders.iter().any(|r| {
        matches!(
            r.kind,
            cal_core::ReminderKind::Relative { minutes_before: 0 }
        )
    });
    if at_due {
        TaskReminder::AtDue
    } else {
        TaskReminder::Off
    }
}

fn push_set_task_string(out: &mut String, field_uri: &str, tag: &str, value: &str) {
    out.push_str(&format!(
        "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"{field_uri}\"/>\n              <t:Task>\n                <t:{tag}>{value}</t:{tag}>\n              </t:Task>\n            </t:SetItemField>\n",
        value = escape_xml(value),
    ));
}

fn push_set_task_raw(out: &mut String, field_uri: &str, tag: &str, raw_inner: &str) {
    out.push_str(&format!(
        "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"{field_uri}\"/>\n              <t:Task>\n                <t:{tag}>{raw_inner}</t:{tag}>\n              </t:Task>\n            </t:SetItemField>\n",
    ));
}

fn push_set_task_datetime(out: &mut String, field_uri: &str, tag: &str, value: DateTime<Utc>) {
    push_set_task_raw(out, field_uri, tag, &format_ews_datetime(value));
}

fn push_set_task_body(out: &mut String, value: &str) {
    out.push_str(&format!(
        "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"item:Body\"/>\n              <t:Task>\n                <t:Body BodyType=\"Text\">{value}</t:Body>\n              </t:Task>\n            </t:SetItemField>\n",
        value = escape_xml(value),
    ));
}

fn delete_field_xml(field_uri: &str) -> String {
    format!(
        "            <t:DeleteItemField>\n              <t:FieldURI FieldURI=\"{field_uri}\"/>\n            </t:DeleteItemField>\n",
    )
}

fn build_task_from_new(
    new: &NewTask,
    list_id: &str,
    item_id: &str,
    change_key: Option<String>,
) -> Task {
    let now = Utc::now();
    Task {
        left_out: Vec::new(),
        pending: None,
        was: None,
        original_left_in: None,
        assignees: Vec::new(),
        id: encode_task_id(item_id, change_key.as_deref()),
        list_id: list_id.to_string(),
        title: new.title.clone(),
        description: new.description.clone(),
        status: new.status,
        priority: new.priority,
        effort: new.effort,
        scheduled_date: new.scheduled_date,
        scheduled_time: new.scheduled_time,
        scheduled_end_time: None,
        deadline_date: new.deadline_date,
        deadline_time: new.deadline_time,
        deadline_reminder_days: new.deadline_reminder_days,
        recurrence: new.recurrence.clone(),
        parent_id: new.parent_id.clone(),
        section_id: None,
        color_label: new.color_label.clone(),
        reminders: new.reminders.clone(),
        sound: new.sound.clone(),
        created_at: now,
        updated_at: now,
        completed_at: None,
        etag: change_key,
        resurface_date: new.resurface_date,
        moved_from: new.moved_from,
        series_id: new.series_id.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cal_core::{Reminder, ReminderKind};
    use mockito::Server;

    fn creds() -> crate::auth::BasicCredentials {
        crate::auth::BasicCredentials {
            username: "alice".into(),
            password: "pw".into(),
        }
    }

    fn client_for(server: &Server) -> EwsClient {
        EwsClient::new(
            server.url(),
            creds(),
            reqwest::Client::builder().build().unwrap(),
        )
    }

    // ── Envelope shape ──────────────────────────────────────────────

    #[test]
    fn find_task_folders_body_restricts_to_ipf_task() {
        let body = find_task_folders();
        assert!(body.contains("FindFolder"));
        assert!(body.contains(r#"Traversal="Deep""#));
        assert!(body.contains("IPF.Task"));
        // Must NOT contain IPF.Appointment — that's the calendar
        // restriction and would surface calendars in the task list.
        assert!(!body.contains("IPF.Appointment"));
    }

    #[test]
    fn find_tasks_body_pulls_task_specific_fields() {
        let body = find_tasks_in_folder("FID", Some("FCK"));
        assert!(body.contains(r#"Id="FID""#));
        assert!(body.contains(r#"ChangeKey="FCK""#));
        assert!(body.contains("task:Status"));
        assert!(body.contains("task:StartDate"));
        assert!(body.contains("task:DueDate"));
        assert!(body.contains("item:Importance"));
        assert!(body.contains("item:ReminderDueBy"));
        // Tasks are listed shallow — CalendarView would be wrong here.
        assert!(body.contains(r#"Traversal="Shallow""#));
        assert!(!body.contains("CalendarView"));
    }

    #[test]
    fn update_tasks_folder_displayname_wraps_in_tasksfolder_not_calendar() {
        let body = update_tasks_folder_displayname("FID", Some("FCK"), "Renamed");
        assert!(body.contains("UpdateFolder"));
        assert!(body.contains("<t:TasksFolder>"));
        // Crucial: must NOT use CalendarFolder — EWS rejects the
        // request with ErrorObjectTypeChanged if the wrapper doesn't
        // match the folder's actual type.
        assert!(!body.contains("<t:CalendarFolder>"));
        assert!(body.contains("Renamed"));
    }

    // ── Status / priority mapping ───────────────────────────────────

    #[test]
    fn status_mapping_round_trips_the_four_primary_states() {
        assert_eq!(ews_status_to_task_status("NotStarted"), TaskStatus::Open);
        assert_eq!(
            ews_status_to_task_status("InProgress"),
            TaskStatus::InProgress
        );
        assert_eq!(
            ews_status_to_task_status("Completed"),
            TaskStatus::Completed
        );
        assert_eq!(ews_status_to_task_status("Deferred"), TaskStatus::Cancelled);

        assert_eq!(task_status_to_ews(TaskStatus::Open), "NotStarted");
        assert_eq!(task_status_to_ews(TaskStatus::InProgress), "InProgress");
        assert_eq!(task_status_to_ews(TaskStatus::Completed), "Completed");
        assert_eq!(task_status_to_ews(TaskStatus::Cancelled), "Deferred");
    }

    #[test]
    fn status_mapping_treats_waiting_on_others_as_open() {
        // "WaitingOnOthers" has no Aperio equivalent — surfacing as
        // open keeps the task visible in the day-start review.
        assert_eq!(
            ews_status_to_task_status("WaitingOnOthers"),
            TaskStatus::Open,
        );
        // Unknown / future EWS status values also default to open
        // rather than silently dropping the row.
        assert_eq!(
            ews_status_to_task_status("SomeNewExchangeStatus"),
            TaskStatus::Open,
        );
    }

    #[test]
    fn importance_mapping_round_trips() {
        assert_eq!(ews_importance_to_priority("Low"), TaskPriority::Low);
        assert_eq!(ews_importance_to_priority("Normal"), TaskPriority::Medium);
        assert_eq!(ews_importance_to_priority("High"), TaskPriority::High);
        assert_eq!(priority_to_ews_importance(TaskPriority::Low), "Low");
        assert_eq!(priority_to_ews_importance(TaskPriority::Medium), "Normal");
        assert_eq!(priority_to_ews_importance(TaskPriority::High), "High");
    }

    // ── Date split / combine ────────────────────────────────────────

    #[test]
    fn date_split_treats_midnight_as_no_time() {
        // EWS round-tripped date-only tasks surface as midnight UTC
        // on the wire — we drop the time so the UI shows "date only".
        let dt = Some(
            DateTime::parse_from_rfc3339("2026-05-20T00:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        let (d, t) = split_ews_date(dt);
        assert_eq!(d, Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()));
        assert_eq!(t, None);
    }

    #[test]
    fn date_split_keeps_explicit_time_of_day() {
        let dt = Some(
            DateTime::parse_from_rfc3339("2026-05-20T14:30:00Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        let (d, t) = split_ews_date(dt);
        assert_eq!(d, Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()));
        assert_eq!(t, Some(NaiveTime::from_hms_opt(14, 30, 0).unwrap()));
    }

    #[test]
    fn date_combine_writes_midnight_for_date_only() {
        let combined =
            combine_date_time(Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()), None).unwrap();
        assert_eq!(combined.to_rfc3339(), "2026-05-20T00:00:00+00:00",);
    }

    #[test]
    fn date_combine_writes_explicit_time_when_set() {
        let combined = combine_date_time(
            Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()),
            Some(NaiveTime::from_hms_opt(14, 30, 0).unwrap()),
        )
        .unwrap();
        assert_eq!(combined.to_rfc3339(), "2026-05-20T14:30:00+00:00",);
    }

    #[test]
    fn recurrence_round_trips_through_create_xml_and_parse() {
        use cal_core::{RecurrenceEnd, RecurrenceFrequency, TaskRecurrence};
        let rec = TaskRecurrence {
            frequency: RecurrenceFrequency::Daily,
            interval: 3,
            day_of_week: None,
            day_of_month: None,
            end: Some(RecurrenceEnd::OnDate {
                date: NaiveDate::from_ymd_opt(2026, 6, 30).unwrap(),
            }),
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        };
        let new = NewTask {
            keep_what_landed: false,
            assignees: Vec::new(),
            title: "Water plants".into(),
            description: None,
            status: TaskStatus::Open,
            priority: TaskPriority::Medium,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date: Some(NaiveDate::from_ymd_opt(2026, 5, 21).unwrap()),
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: None,
            deadline_time: None,
            recurrence: Some(rec.clone()),
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            key: None,
        };
        // Write: the `<t:Recurrence>` element lands in the create body.
        let task_xml = new_task_to_task_item_xml(&new);
        assert!(
            task_xml.contains("<t:DailyRecurrence>") && task_xml.contains("<t:EndDateRecurrence>"),
            "create XML must carry the recurrence, got:\n{task_xml}",
        );
        // Read: wrap it in a FindItem response (a row needs an ItemId) and
        // parse it back — the structured recurrence survives the round-trip.
        let envelope = format!(
            "<m:FindItemResponse><m:Items>{}</m:Items></m:FindItemResponse>",
            task_xml.replacen(
                "<t:Task>",
                "<t:Task><t:ItemId Id=\"AAA\" ChangeKey=\"CK\"/>",
                1,
            ),
        );
        let parsed = parse_find_task_item_response(&envelope).expect("parses");
        assert_eq!(parsed.len(), 1, "one task row");
        let task = to_task(parsed.into_iter().next().unwrap(), "list").expect("maps");
        assert_eq!(task.recurrence, Some(rec));
    }

    /// A yearly task names its day, never its month: the one it starts in.
    /// The rule alone says "the 15th of every month", which is no pattern.
    #[test]
    fn a_yearly_task_repeats_in_the_month_it_starts_in() {
        use cal_core::{RecurrenceFrequency, TaskRecurrence};
        let start: DateTime<Utc> = "2026-05-15T00:00:00Z".parse().unwrap();
        let yearly = |interval, day_of_month| TaskRecurrence {
            frequency: RecurrenceFrequency::Yearly,
            interval,
            day_of_week: None,
            day_of_month,
            end: None,
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        };
        // Exchange has no interval in a yearly pattern.
        for rec in [yearly(1, Some(15)), yearly(1, None), yearly(2, Some(15))] {
            let xml = ews_recurrence_xml(&rec, start).expect("a pattern");
            assert!(
                xml.contains("<t:DayOfMonth>15</t:DayOfMonth><t:Month>May</t:Month>"),
                "{rec:?}: {xml}"
            );
        }
    }

    #[test]
    fn backlog_extras_round_trip_through_extended_property() {
        use cal_core::{
            MonthDay, RecurrenceAnchor, RecurrenceEnd, RecurrenceFrequency, RecurrencePlacement,
            TaskRecurrence,
        };
        let rec = TaskRecurrence {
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
        };
        let new = NewTask {
            keep_what_landed: false,
            assignees: Vec::new(),
            title: "Swap shoes".into(),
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
            recurrence: Some(rec.clone()),
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            resurface_date: Some(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()),
            moved_from: Default::default(),
            series_id: Some("series-shoes".into()),
            key: None,
        };
        // Write: the extended property carries the blob; no native recurrence.
        let task_xml = new_task_to_task_item_xml(&new);
        assert!(
            task_xml.contains("<t:ExtendedProperty>")
                && task_xml.contains("AperioExtras")
                && task_xml.contains("aperio:1:"),
            "create XML must carry the extended property, got:\n{task_xml}",
        );
        assert!(
            !task_xml.contains("Recurrence"),
            "a backlog rule must not emit a native recurrence, got:\n{task_xml}",
        );
        // Read: wrap + parse back; the carried fields survive.
        let envelope = format!(
            "<m:FindItemResponse><m:Items>{}</m:Items></m:FindItemResponse>",
            task_xml.replacen(
                "<t:Task>",
                "<t:Task><t:ItemId Id=\"AAA\" ChangeKey=\"CK\"/>",
                1,
            ),
        );
        let parsed = parse_find_task_item_response(&envelope).expect("parses");
        let task = to_task(parsed.into_iter().next().unwrap(), "list").expect("maps");
        assert_eq!(task.recurrence, Some(rec));
        assert_eq!(
            task.resurface_date,
            Some(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()),
        );
        assert_eq!(task.series_id.as_deref(), Some("series-shoes"));
    }

    // ── Parsers ─────────────────────────────────────────────────────

    #[test]
    fn parses_two_task_folders_from_find_folder_response() {
        let xml = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:FindFolderResponse>
      <m:ResponseMessages>
        <m:FindFolderResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:RootFolder>
            <t:Folders>
              <t:TasksFolder>
                <t:FolderId Id="TFA" ChangeKey="TCK1"/>
                <t:DisplayName>Tasks</t:DisplayName>
              </t:TasksFolder>
              <t:TasksFolder>
                <t:FolderId Id="TFB"/>
                <t:DisplayName>Work tasks</t:DisplayName>
              </t:TasksFolder>
            </t:Folders>
          </m:RootFolder>
        </m:FindFolderResponseMessage>
      </m:ResponseMessages>
    </m:FindFolderResponse>
  </s:Body>
</s:Envelope>"#;
        let parsed = parse_find_task_folder_response(xml).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].folder_id, "TFA");
        assert_eq!(parsed[0].change_key.as_deref(), Some("TCK1"));
        assert_eq!(parsed[0].display_name, "Tasks");
        assert_eq!(parsed[1].folder_id, "TFB");
        assert!(parsed[1].change_key.is_none());
    }

    #[test]
    fn parses_task_item_with_full_payload() {
        let xml = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:FindItemResponse>
      <m:ResponseMessages>
        <m:FindItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:RootFolder TotalItemsInView="1">
            <t:Items>
              <t:Task>
                <t:ItemId Id="TID-1" ChangeKey="TCK-1"/>
                <t:Subject>Submit report</t:Subject>
                <t:Body BodyType="Text">Draft + review</t:Body>
                <t:DateTimeCreated>2026-05-19T08:00:00Z</t:DateTimeCreated>
                <t:LastModifiedTime>2026-05-19T09:30:00Z</t:LastModifiedTime>
                <t:Importance>High</t:Importance>
                <t:ReminderIsSet>true</t:ReminderIsSet>
                <t:ReminderDueBy>2026-05-20T08:00:00Z</t:ReminderDueBy>
                <t:StartDate>2026-05-20T00:00:00Z</t:StartDate>
                <t:DueDate>2026-05-22T17:00:00Z</t:DueDate>
                <t:Status>InProgress</t:Status>
              </t:Task>
            </t:Items>
          </m:RootFolder>
        </m:FindItemResponseMessage>
      </m:ResponseMessages>
    </m:FindItemResponse>
  </s:Body>
</s:Envelope>"#;
        let items = parse_find_task_item_response(xml).unwrap();
        assert_eq!(items.len(), 1);
        let it = &items[0];
        assert_eq!(it.item_id, "TID-1");
        assert_eq!(it.subject, "Submit report");
        assert_eq!(it.status.as_deref(), Some("InProgress"));
        assert_eq!(it.importance.as_deref(), Some("High"));
        assert!(it.reminder_is_set);
        assert!(it.start_date.is_some());
        assert!(it.due_date.is_some());
    }

    // ── to_task end-to-end (parsed → cal-core) ──────────────────────

    fn parsed_task_with_reminder() -> ParsedTask {
        ParsedTask {
            item_id: "TID".into(),
            change_key: Some("TCK".into()),
            subject: "Buy bread".into(),
            body: None,
            status: Some("NotStarted".into()),
            importance: Some("Normal".into()),
            start_date: None,
            due_date: Some(
                DateTime::parse_from_rfc3339("2026-05-22T17:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
            ),
            complete_date: None,
            reminder_is_set: true,
            reminder_due_by: Some(
                DateTime::parse_from_rfc3339("2026-05-22T16:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
            ),
            created: None,
            last_modified: None,
            recurrence: None,
            extras_payload: None,
        }
    }

    #[test]
    fn to_task_maps_reminder_due_by_to_absolute_reminder() {
        let task = to_task(parsed_task_with_reminder(), "LIST|LCK").unwrap();
        assert_eq!(task.id, "TID|TCK");
        assert_eq!(task.list_id, "LIST|LCK");
        assert_eq!(task.reminders.len(), 1);
        match &task.reminders[0].kind {
            ReminderKind::Absolute { at } => {
                assert_eq!(at.to_rfc3339(), "2026-05-22T16:00:00+00:00");
            }
            other => panic!("expected Absolute reminder, got {other:?}"),
        }
    }

    #[test]
    fn to_task_drops_time_when_due_date_is_midnight_utc() {
        let mut parsed = parsed_task_with_reminder();
        parsed.due_date = Some(
            DateTime::parse_from_rfc3339("2026-05-22T00:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        let task = to_task(parsed, "LIST|LCK").unwrap();
        assert_eq!(
            task.deadline_date,
            Some(NaiveDate::from_ymd_opt(2026, 5, 22).unwrap()),
        );
        assert_eq!(task.deadline_time, None);
    }

    // ── new_task_to_task_item_xml + task_to_update_field_xml ────────

    fn sample_new_task() -> NewTask {
        NewTask {
            keep_what_landed: false,
            assignees: Vec::new(),
            title: "Submit invoice".into(),
            description: Some("Q2 client work".into()),
            status: TaskStatus::Open,
            priority: TaskPriority::High,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date: Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()),
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: Some(NaiveDate::from_ymd_opt(2026, 5, 22).unwrap()),
            deadline_time: Some(NaiveTime::from_hms_opt(17, 0, 0).unwrap()),
            recurrence: None,
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders: vec![Reminder {
                kind: ReminderKind::Absolute {
                    at: DateTime::parse_from_rfc3339("2026-05-22T16:00:00Z")
                        .unwrap()
                        .with_timezone(&Utc),
                },
                sound: None,
            }],
            sound: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            key: None,
        }
    }

    #[test]
    fn create_task_xml_carries_every_field_we_support() {
        let xml = new_task_to_task_item_xml(&sample_new_task());
        // Wrapper element + each field
        assert!(xml.contains("<t:Task>"));
        assert!(xml.contains("<t:Subject>Submit invoice</t:Subject>"));
        assert!(xml.contains("Q2 client work"));
        assert!(xml.contains("<t:Importance>High</t:Importance>"));
        assert!(xml.contains("<t:Status>NotStarted</t:Status>"));
        assert!(xml.contains("<t:StartDate>2026-05-20T00:00:00Z</t:StartDate>"));
        assert!(xml.contains("<t:DueDate>2026-05-22T17:00:00Z</t:DueDate>"));
        assert!(xml.contains("<t:ReminderIsSet>true</t:ReminderIsSet>"));
        assert!(xml.contains("<t:ReminderDueBy>2026-05-22T16:00:00Z</t:ReminderDueBy>"));
    }

    #[test]
    fn update_task_xml_deletes_cleared_fields() {
        let task = Task {
            left_out: Vec::new(),
            pending: None,
            was: None,
            original_left_in: None,
            assignees: Vec::new(),
            id: "TID|TCK".into(),
            list_id: "LIST|LCK".into(),
            title: "Title only".into(),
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
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            completed_at: None,
            etag: Some("TCK".into()),
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
        };
        let (set, del) = task_to_update_field_xml(&task);
        // Subject + Importance + Status are always set
        assert!(set.contains("item:Subject"));
        assert!(set.contains("item:Importance"));
        // Medium priority maps to the EWS "Normal" importance — assert the
        // rendered value, not just the field URI, so a regression that drops
        // priority (or mismaps it) on task updates is actually caught.
        assert!(set.contains("<t:Importance>Normal</t:Importance>"));
        assert!(set.contains("task:Status"));
        // Body, dates, ReminderDueBy → DeleteItemField since they're
        // cleared
        assert!(del.contains("item:Body"));
        assert!(del.contains("task:StartDate"));
        assert!(del.contains("task:DueDate"));
        assert!(del.contains("item:ReminderDueBy"));
        // ReminderIsSet is set to false (not deleted, because it's a
        // mandatory bool field)
        assert!(set.contains("<t:ReminderIsSet>false</t:ReminderIsSet>"));
    }

    /// A task whose reminder has no time of its own, as Exchange stores it
    /// (live, 2026-11-08: `ReminderIsSet` true, no `ReminderDueBy`).
    fn parsed_task_reminded_at_due() -> ParsedTask {
        ParsedTask {
            reminder_due_by: None,
            ..parsed_task_with_reminder()
        }
    }

    #[test]
    fn a_save_keeps_a_reminder_without_its_own_time() {
        // Before: every save of such a task — ticking it off, a priority, a
        // drag — sent ReminderIsSet=false (live test P1, 2026-11-08).
        let mut task = to_task(parsed_task_reminded_at_due(), "LIST|LCK").unwrap();
        assert_eq!(
            task.reminders
                .iter()
                .map(|r| r.kind.clone())
                .collect::<Vec<_>>(),
            [ReminderKind::Relative { minutes_before: 0 }]
        );
        task.priority = TaskPriority::High;
        let (set, del) = task_to_update_field_xml(&task);
        assert!(
            set.contains("<t:ReminderIsSet>true</t:ReminderIsSet>"),
            "the reminder was switched off:\n{set}"
        );
        assert!(!set.contains("ReminderDueBy"), "{set}");
        assert!(del.contains("item:ReminderDueBy"), "{del}");
    }

    /// The key a task is created under stands with what any item has, as the schema wants it.
    #[test]
    fn a_new_task_carries_its_key() {
        let task = NewTask {
            key: Some("key-7".into()),
            scheduled_date: NaiveDate::from_ymd_opt(2026, 12, 17),
            description: Some("Milk".into()),
            ..sample_new_task()
        };
        let xml = new_task_to_task_item_xml(&task);
        let at = |what: &str| xml.find(what).unwrap_or_else(|| panic!("{what} in {xml}"));
        let key = at("<t:Value>key-7</t:Value>");
        assert!(at("AperioKey") < key && at("<t:Body") < key, "{xml}");
        assert!(key < at("<t:StartDate>"), "{xml}");
        let none = new_task_to_task_item_xml(&sample_new_task());
        assert!(!none.contains("AperioKey"), "{none}");
    }

    #[test]
    fn a_new_task_with_a_reminder_at_due_arrives_with_one() {
        // Before: "at due" (relative 0) went out as ReminderIsSet=false
        // (live test P3, 2026-11-08).
        let task = NewTask {
            reminders: vec![cal_core::Reminder {
                kind: ReminderKind::Relative { minutes_before: 0 },
                sound: None,
            }],
            ..sample_new_task()
        };
        let xml = new_task_to_task_item_xml(&task);
        assert!(
            xml.contains("<t:ReminderIsSet>true</t:ReminderIsSet>"),
            "{xml}"
        );
        assert!(!xml.contains("ReminderDueBy"), "{xml}");
    }

    #[test]
    fn a_fixed_time_wins_and_other_relative_reminders_stay_out() {
        let at = DateTime::parse_from_rfc3339("2026-12-17T07:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let reminder = |kind| cal_core::Reminder { kind, sound: None };
        assert_eq!(
            task_reminder(&[
                reminder(ReminderKind::Relative { minutes_before: 0 }),
                reminder(ReminderKind::Absolute { at }),
            ]),
            TaskReminder::At(at)
        );
        // Exchange's one field cannot hold "30 minutes before due".
        assert_eq!(
            task_reminder(&[reminder(ReminderKind::Relative { minutes_before: 30 })]),
            TaskReminder::Off
        );
        assert_eq!(task_reminder(&[]), TaskReminder::Off);
    }

    // ── End-to-end api flows via mockito ────────────────────────────

    #[tokio::test]
    async fn list_task_lists_round_trips() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:FindFolderResponse>
      <m:ResponseMessages>
        <m:FindFolderResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:RootFolder>
            <t:Folders>
              <t:TasksFolder>
                <t:FolderId Id="TFA" ChangeKey="K1"/>
                <t:DisplayName>Tasks</t:DisplayName>
              </t:TasksFolder>
            </t:Folders>
          </m:RootFolder>
        </m:FindFolderResponseMessage>
      </m:ResponseMessages>
    </m:FindFolderResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("IPF.Task".into()))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let lists = list_task_lists(&client_for(&server)).await.unwrap();
        assert_eq!(lists.len(), 1);
        // Stable id = folder EntryID only; the ChangeKey (K1) is kept
        // out of the identity.
        assert_eq!(lists[0].id, "TFA");
        assert_eq!(lists[0].name, "Tasks");
    }

    #[tokio::test]
    async fn create_task_returns_server_assigned_id() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:CreateItemResponse>
      <m:ResponseMessages>
        <m:CreateItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:Task>
              <t:ItemId Id="NEW-TID" ChangeKey="NEW-TCK"/>
            </t:Task>
          </m:Items>
        </m:CreateItemResponseMessage>
      </m:ResponseMessages>
    </m:CreateItemResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let task = create_task(&client_for(&server), "LIST|LCK", sample_new_task())
            .await
            .unwrap();
        assert_eq!(task.id, "NEW-TID|NEW-TCK");
        assert_eq!(task.list_id, "LIST|LCK");
        assert_eq!(task.etag.as_deref(), Some("NEW-TCK"));
    }

    #[tokio::test]
    async fn update_task_advances_change_key_in_id() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:UpdateItemResponse>
      <m:ResponseMessages>
        <m:UpdateItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:Task>
              <t:ItemId Id="TID" ChangeKey="TCK-V2"/>
            </t:Task>
          </m:Items>
        </m:UpdateItemResponseMessage>
      </m:ResponseMessages>
    </m:UpdateItemResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let starting = Task {
            left_out: Vec::new(),
            pending: None,
            was: None,
            original_left_in: None,
            assignees: Vec::new(),
            id: "TID|TCK-V1".into(),
            list_id: "LIST|LCK".into(),
            title: "Updated".into(),
            description: None,
            status: TaskStatus::Completed,
            priority: TaskPriority::Medium,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date: None,
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: None,
            deadline_time: None,
            recurrence: None,
            parent_id: Some("PARENT".into()),
            section_id: Some("5".into()),
            color_label: None,
            reminders: [10, 0]
                .map(|minutes_before| cal_core::Reminder {
                    kind: cal_core::ReminderKind::Relative { minutes_before },
                    sound: None,
                })
                .to_vec(),
            sound: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            completed_at: None,
            etag: Some("TCK-V1".into()),
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
        };
        let updated = update_task(&client_for(&server), &starting).await.unwrap();
        assert_eq!(updated.id, "TID|TCK-V2");
        assert_eq!(updated.etag.as_deref(), Some("TCK-V2"));
        // The answer is the task as the next read gives it: with the one reminder
        // an Exchange task has, and without what it has no place for.
        assert_eq!(updated.reminders, starting.reminders[1..]);
        assert_eq!((updated.parent_id, updated.section_id), (None, None));
    }

    /// The host compares the answer to a save with the next read: Exchange keeps
    /// whole days, and spells out the day a repeat falls on.
    #[test]
    fn a_save_answers_with_the_days_and_the_repeat_exchange_keeps() {
        use cal_core::{RecurrenceEnd, RecurrenceFrequency, RecurrencePlacement, TaskRecurrence};
        let new = sample_new_task();
        let saved = |rec: &TaskRecurrence| {
            let task = Task {
                scheduled_date: NaiveDate::from_ymd_opt(2026, 5, 21),
                scheduled_time: NaiveTime::from_hms_opt(14, 30, 0),
                deadline_date: NaiveDate::from_ymd_opt(2026, 5, 22),
                deadline_time: NaiveTime::from_hms_opt(9, 0, 0),
                recurrence: Some(rec.clone()),
                ..build_task_from_new(&new, "LIST", "TID", None)
            };
            let answer = as_read_back(&task);
            assert_eq!(answer.scheduled_date, task.scheduled_date);
            assert_eq!(answer.deadline_date, task.deadline_date);
            assert_eq!((answer.scheduled_time, answer.deadline_time), (None, None));
            answer.recurrence.unwrap()
        };
        let plain = TaskRecurrence {
            frequency: RecurrenceFrequency::Weekly,
            interval: 2,
            day_of_week: None,
            day_of_month: None,
            end: Some(RecurrenceEnd::After { occurrences: 4 }),
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        };
        let thursdays = TaskRecurrence {
            day_of_week: Some(vec![cal_core::Weekday::Thursday]),
            ..plain.clone()
        };
        assert_eq!(saved(&plain), thursdays);
        assert_eq!(saved(&thursdays), thursdays);
        let yearly = TaskRecurrence {
            frequency: RecurrenceFrequency::Yearly,
            ..plain.clone()
        };
        let every_year = TaskRecurrence {
            interval: 1,
            day_of_month: Some(21),
            ..yearly.clone()
        };
        assert_eq!(saved(&yearly), every_year);
        // This one Exchange does not repeat itself: it rides along as it is.
        let backlog = TaskRecurrence {
            placement: RecurrencePlacement::Backlog,
            ..plain
        };
        assert_eq!(saved(&backlog), backlog);
    }

    #[tokio::test]
    async fn delete_task_round_trips() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body>
    <m:DeleteItemResponse>
      <m:ResponseMessages>
        <m:DeleteItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
        </m:DeleteItemResponseMessage>
      </m:ResponseMessages>
    </m:DeleteItemResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            // The delete must carry the task id AND AffectedTaskOccurrences (a task
            // delete without it is rejected ErrorAffectedTaskOccurrencesRequired);
            // if the envelope drops it the mock won't match and the test fails.
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex(r#"Id="TID""#.into()),
                mockito::Matcher::Regex("AffectedTaskOccurrences".into()),
            ]))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        delete_task(&client_for(&server), "TID|TCK").await.unwrap();
    }

    #[test]
    fn create_tasks_folder_body_wraps_in_tasksfolder_under_root() {
        let body = create_tasks_folder("Errands & Co");
        assert!(body.contains("CreateFolder"));
        assert!(body.contains("<t:TasksFolder>"));
        // Filed under the mailbox root so it lands as a top-level
        // task list, and stamped IPF.Task by the TasksFolder wrapper.
        assert!(body.contains(r#"<t:DistinguishedFolderId Id="msgfolderroot"/>"#));
        // XML special chars in the name must be escaped.
        assert!(body.contains("Errands &amp; Co"));
        // Must NOT use CalendarFolder — that would create a calendar.
        assert!(!body.contains("<t:CalendarFolder>"));
    }

    #[test]
    fn delete_folder_body_moves_to_deleted_items() {
        let body = delete_folder("FID", Some("FCK"));
        assert!(body.contains("DeleteFolder"));
        assert!(body.contains(r#"DeleteType="MoveToDeletedItems""#));
        assert!(body.contains(r#"Id="FID""#));
        assert!(body.contains(r#"ChangeKey="FCK""#));
    }

    #[tokio::test]
    async fn create_task_list_returns_server_assigned_id() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:CreateFolderResponse>
      <m:ResponseMessages>
        <m:CreateFolderResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Folders>
            <t:TasksFolder>
              <t:FolderId Id="NEW-FID" ChangeKey="NEW-FCK"/>
            </t:TasksFolder>
          </m:Folders>
        </m:CreateFolderResponseMessage>
      </m:ResponseMessages>
    </m:CreateFolderResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("CreateFolder".into()))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let list = create_task_list(&client_for(&server), "Groceries")
            .await
            .unwrap();
        // id is the stable folder EntryID, same as the listing path.
        assert_eq!(list.id, "NEW-FID");
        // Name is stamped from the request (the create response is IdOnly).
        assert_eq!(list.name, "Groceries");
        assert!(list.parent_id.is_none());
    }

    #[tokio::test]
    async fn create_task_list_surfaces_error_response() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body>
    <m:CreateFolderResponse>
      <m:ResponseMessages>
        <m:CreateFolderResponseMessage ResponseClass="Error">
          <m:MessageText>Access is denied.</m:MessageText>
          <m:ResponseCode>ErrorAccessDenied</m:ResponseCode>
        </m:CreateFolderResponseMessage>
      </m:ResponseMessages>
    </m:CreateFolderResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let err = create_task_list(&client_for(&server), "Nope")
            .await
            .unwrap_err();
        assert!(matches!(err, EwsError::Soap { .. }));
    }

    #[tokio::test]
    async fn delete_task_list_round_trips() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body>
    <m:DeleteFolderResponse>
      <m:ResponseMessages>
        <m:DeleteFolderResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
        </m:DeleteFolderResponseMessage>
      </m:ResponseMessages>
    </m:DeleteFolderResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("DeleteFolder".into()),
                mockito::Matcher::Regex(r#"Id="FID""#.into()),
            ]))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        delete_task_list(&client_for(&server), "FID|FCK")
            .await
            .unwrap();
    }
}
