//! Adapter traits.
//!
//! An adapter implements the feature traits ([`CalendarFeature`],
//! [`TasksFeature`], [`ContactsFeature`]) matching the capabilities its plugin
//! manifest declares. Signing in is the host's business (the account forms
//! and the OAuth flow), not a trait method: an adapter is constructed with
//! the credentials it needs.
//!
//! See `DESIGN.md` section 6.1.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::types::{
    AttendeeStatus, Calendar, Contact, ContactList, ContactPhoto, DateRange, Event, FreeBusy,
    MemberRight, NewContact, NewEvent, NewTask, Section, Task, TaskList, TaskListShare, TaskUser,
};

/// An event or a contact that stands at its provider, for a call that changes or
/// deletes it without sending the whole of it.
///
/// `container_id` is the calendar or address book the user saw it in. A provider
/// may hold the same id more than once: a guest's copy of a meeting has the id of
/// the organizer's at Google. An adapter therefore looks for the item there and
/// nowhere else; where it is not, the call fails with [`Error::NotFound`].
///
/// `version` is the one the user saw, the `etag` of its row. A delete goes only to
/// that version: where the provider holds another by now, the adapter deletes
/// nothing and says [`Error::Conflict`], as far as its provider can tell. Without
/// one, and for one occurrence of a series, it deletes whatever stands there.
/// Skipping an occurrence, answering an invitation and a contact's photo write
/// only what they are for, over whatever else changed, and take no notice of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRef {
    pub id: String,
    pub container_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl ItemRef {
    pub fn new(container_id: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            container_id: container_id.into(),
            version: None,
        }
    }

    /// The same item, as the user saw it.
    #[must_use]
    pub fn seen_as(self, version: Option<String>) -> Self {
        Self { version, ..self }
    }

    /// Another item of the same container: the series of an occurrence, say. Its
    /// version is another one.
    #[must_use]
    pub fn sibling(&self, id: impl Into<String>) -> Self {
        Self::new(self.container_id.clone(), id)
    }
}

/// Implemented by adapters whose manifest declares `calendar`.
#[async_trait]
pub trait CalendarFeature: Send + Sync {
    async fn list_calendars(&self) -> Result<Vec<Calendar>>;
    async fn get_events(&self, calendar_id: &str, range: DateRange) -> Result<Vec<Event>>;
    async fn create_event(&self, calendar_id: &str, event: NewEvent) -> Result<Event>;
    /// Write `event` back to its provider.
    ///
    /// Its `etag` is the version the edit was made from. Where the provider holds
    /// another by now, an adapter whose provider can tell writes nothing and says
    /// [`Error::Conflict`]: the host then reads the event again and lays the edit
    /// over what it finds. Without one the event is written as it is.
    ///
    /// # An override id names one occurrence
    ///
    /// An adapter that mints override ids (`{series}::rid::{slot}`, see
    /// [`crate::split_override_id`]) accepts them here and writes that one
    /// occurrence, never its series. It finds the occurrence by its slot,
    /// because the slot stays put when the occurrence is moved. If the
    /// occurrence cannot be found, the call fails. Writing to the series
    /// instead would turn "change this one" into "change all of them", and a
    /// provider keeps no copy of the occurrences it overwrote.
    ///
    /// The event that comes back keeps its override id. Where the provider keeps
    /// no occurrence at the time asked for, as it would pass its neighbour, the
    /// adapter writes nothing and says
    /// [`crate::WriteRefusal::OccurrenceCrossesNeighbour`] (EWS): whether it
    /// leaves its series for that is yours to say, not the adapter's. Callers key
    /// any follow-up write, such as a colour kept on the device, by the id that
    /// came back.
    async fn update_event(&self, event: Event) -> Result<Event>;
    /// Delete an event. When `send_cancellations` is `true` AND the event is
    /// a meeting the connected account organises, scheduling-capable
    /// providers email attendees a cancellation (EWS `SendToAllAndSaveCopy`,
    /// CalDAV RFC 6638, Google `sendUpdates=all`). Adapters without
    /// server-side scheduling ignore the flag.
    ///
    /// An override id (see [`Self::update_event`]) deletes that one
    /// occurrence: the series stays and skips the slot from then on, as after
    /// [`Self::add_event_exdate`]. Moving an event to another calendar ends in
    /// this call on the source, so a changed occurrence moved on its own leaves
    /// its series in place.
    async fn delete_event(&self, event: &ItemRef, send_cancellations: bool) -> Result<()>;

    /// When the people behind `emails` are busy in `range`. One the provider says
    /// nothing about, or reports an error for, has no [`FreeBusy::slots`]; whom the
    /// answer leaves out counts the same. Never an empty list of times: that says they
    /// are free. An error is for a question that failed as a whole.
    async fn get_free_busy(&self, emails: &[&str], range: DateRange) -> Result<Vec<FreeBusy>>;

    /// Append `occurrence` to the recurring event's EXDATE list so
    /// the expansion engine (and the source server) skips just that
    /// one date. The master row stays alive and every other
    /// occurrence keeps appearing — used by Aperio's "delete only
    /// this occurrence" flow on a series.
    ///
    /// When `send_cancellations` is `true` AND the event is a meeting the
    /// connected account organises, scheduling-capable providers notify
    /// attendees that just this occurrence was cancelled (EWS
    /// `SendToAllAndSaveCopy` on the occurrence, Google `sendUpdates=all` on the
    /// instance cancel). CalDAV scheduling is server-driven (RFC 6638), so the
    /// server decides regardless of the flag; adapters without server-side
    /// scheduling ignore it and simply drop the occurrence locally.
    ///
    /// The slot may hold a changed occurrence, an override the provider keeps
    /// apart from the series. That override goes too, however far it was moved
    /// from its slot, or the occurrence the user deleted would stay on screen.
    ///
    /// Default implementation returns `Unsupported`; adapters that own the event
    /// data (local SQLite, CalDAV, …) override it.
    async fn add_event_exdate(
        &self,
        _series: &ItemRef,
        _occurrence: chrono::DateTime<chrono::Utc>,
        _send_cancellations: bool,
    ) -> Result<()> {
        Err(Error::Unsupported(
            "add_event_exdate is not supported on this adapter".into(),
        ))
    }

    /// Rename a calendar at the source. Local adapter does an SQL
    /// UPDATE on its `calendars.name`; CalDAV adapters issue
    /// PROPPATCH with `DAV:displayname` (RFC 4918 §15.2). iCal feed
    /// adapters and any other read-only source leave the default in
    /// place, which the command layer translates into "write a local
    /// override only".
    async fn rename_calendar(&self, _calendar_id: &str, _new_name: &str) -> Result<()> {
        Err(Error::Unsupported(
            "rename_calendar is not supported on this adapter".into(),
        ))
    }

    /// Whether [`Self::get_events_delta`] reaches the provider. An adapter without it
    /// says `false`, so the host reads the whole container and keeps no gap before
    /// a call that asks nobody; `true` merely costs that gap.
    fn offers_changes(&self) -> bool {
        true
    }

    /// Incremental events fetch (CACHE-4). `since_token` is the opaque
    /// cursor returned by a prior call (`None` on the first/bootstrap
    /// call, which should return the full window as a `full_resync`).
    /// Default `Unsupported` — the host falls back to a full
    /// [`CalendarFeature::get_events`]. Delta-capable adapters
    /// (Google syncToken, Graph deltaLink, CalDAV sync-collection,
    /// EWS SyncFolderItems) override it.
    async fn get_events_delta(
        &self,
        _calendar_id: &str,
        _range: DateRange,
        _since_token: Option<&str>,
    ) -> Result<ChangeSet<Event>> {
        Err(Error::Unsupported(
            "get_events_delta is not supported on this adapter".into(),
        ))
    }

    /// The email address of the connected account's user, when the
    /// provider can report it. Lets the host decide whether the user is
    /// an *attendee* of a meeting (and not its organizer) — the gate for
    /// the RSVP affordance. Default `None` (identity unknown / not
    /// applicable, e.g. local + iCal feeds). Implemented per provider:
    /// CalDAV from the discovered `calendar-user-address`, Graph from
    /// `/me`, Google from the token's userinfo, EWS from the configured
    /// login. A failure to determine it degrades to `None`, never an
    /// error — "unknown identity" simply hides the RSVP buttons.
    async fn current_user_email(&self) -> Result<Option<String>> {
        Ok(None)
    }

    /// RSVP to an invitation: set the connected user's participation
    /// status on `event` to `status`. When `send_response` is `true`
    /// AND the provider schedules server-side, it also emails the reply
    /// to the organizer (EWS `AcceptItem`/`DeclineItem`, Graph
    /// `/accept|/decline`, Google `sendUpdates`, CalDAV iTIP `REPLY`).
    /// Default `Unsupported`; the four external calendar adapters
    /// override it. Only meaningful for an event the user is an attendee
    /// (not organizer) of — the caller gates on
    /// [`current_user_email`](Self::current_user_email).
    async fn respond_to_event(
        &self,
        _event: &ItemRef,
        _status: AttendeeStatus,
        _send_response: bool,
    ) -> Result<()> {
        Err(Error::Unsupported(
            "respond_to_event is not supported on this adapter".into(),
        ))
    }

    /// RSVP to ONE occurrence of a series: the occurrence of `series`
    /// standing in `occurrence` (its slot, the RECURRENCE-ID) gets `status`,
    /// and nothing else of the series does. A decline of one occurrence the
    /// user opened as such declined the whole series (Toni, 2026-11-30).
    ///
    /// Default `Unsupported` — never [`Self::respond_to_event`] on the series:
    /// an adapter that cannot address the one occurrence says so, and the
    /// surface says it in words.
    async fn respond_to_occurrence(
        &self,
        _series: &ItemRef,
        _occurrence: DateTime<Utc>,
        _status: AttendeeStatus,
        _send_response: bool,
    ) -> Result<()> {
        Err(Error::Unsupported(
            "answering a single occurrence is not supported on this calendar".into(),
        ))
    }

    /// Every stored event of the series `master` as the provider holds it
    /// now: the series head and its changed and cancelled occurrences,
    /// wherever in time they lie — the rows a [`Self::get_events`] read of
    /// the whole calendar would return for it, under the same ids. `master`
    /// names the series; its id may be one a save has since re-minted.
    ///
    /// The host reads the series this way before it sends it to its guests as
    /// a file, or copies or duplicates it, whenever its cache cannot vouch for
    /// every row: a cache that holds only a window (Google), and any cache
    /// right after a write, which still shows the rows as they were before it
    /// (DESIGN-invitation-file.md, review rounds 2 and 3). Before a move it
    /// always does, because the original is deleted afterwards. An occurrence
    /// that is missed goes out, or into the new series, at its old time, and
    /// one deleted would come back.
    ///
    /// Default `Unsupported`: the host then refuses to send the file and to
    /// write the series anew rather than guess.
    async fn get_series_rows(&self, _master: &Event) -> Result<Vec<Event>> {
        Err(Error::Unsupported(
            "get_series_rows is not supported on this adapter".into(),
        ))
    }

    /// Move `event_id` from `from_calendar_id` into `to_calendar_id`, another
    /// calendar of the same account, as the provider moves it: one step that
    /// keeps the UID and everything the provider keeps on the event, a
    /// series its changed occurrences (WebDAV `MOVE`, EWS `MoveItem`).
    /// Returns where it now lies and the event as read back there
    /// ([`MovedEvent`]); a read that fails after the move landed is said in
    /// it, never as an error, so the host can carry what it keys by the old
    /// id across all the same. An override id is refused: a move takes the
    /// whole series.
    ///
    /// The host moves a meeting invited by file this way, whose guests know
    /// it by its UID (DESIGN-invitation-file.md). Default `Unsupported`: the
    /// host then creates the event at the target and deletes it at the
    /// source.
    async fn move_event(
        &self,
        _event_id: &str,
        _from_calendar_id: &str,
        _to_calendar_id: &str,
    ) -> Result<MovedEvent> {
        Err(Error::Unsupported(
            "move_event is not supported on this adapter".into(),
        ))
    }

    /// Whether [`Self::move_event`] moves here: where it does not, an event
    /// that goes to another calendar is written anew, and the surfaces say
    /// beforehand what that loses.
    fn moves_events(&self) -> bool {
        false
    }

    /// Enter `status` as the answer of the guest `address` at `meeting`, a
    /// meeting the account invites to by file, where the provider keeps it:
    /// the answer a guest sent back in a reply file (DESIGN-invitation-file.md,
    /// stage 6). `occurrence` names one occurrence of a series by its slot,
    /// `None` the whole meeting. Silent: nothing is sent to anyone.
    ///
    /// `Ok(true)` when the provider keeps the answer now; `Ok(false)` when it
    /// holds no row to keep it at — the guest is not among the stored ones,
    /// or the occurrence has no changed copy of its own. The host then keeps
    /// the answer itself, as it does on `Unsupported`.
    ///
    /// Default `Unsupported`: a provider that does not keep an answer the
    /// organizer enters (Exchange) leaves this unset, so the host never
    /// believes it kept.
    async fn record_guest_answer(
        &self,
        _meeting: &Event,
        _address: &str,
        _status: AttendeeStatus,
        _occurrence: Option<DateTime<Utc>>,
    ) -> Result<bool> {
        Err(Error::Unsupported(
            "record_guest_answer is not supported on this adapter".into(),
        ))
    }

    /// Under which id the event stands that an earlier [`Self::create_event`] of `event`
    /// may have made in `calendar_id`, found by its [`NewEvent::key`] alone: by its
    /// title and time it could be another. `None`: there is none, so the event may be
    /// created again.
    ///
    /// The host asks where the answer to a create was lost. `Some` says that the event
    /// was made, not that the create came to its end: a series whose deletions and
    /// changed occurrences are written after it may stand without them, and its guests
    /// may have no invitation. The host then hands the id to [`Self::create_event`] as
    /// [`NewEvent::resumes`], so an adapter that answers `Some` for such a series has to
    /// finish it there. An event deleted since, by the user or by a create that
    /// took it back, counts as made where the provider still says so. One moved to
    /// another calendar or, where the provider can only be asked about a span of time,
    /// to another day is not found.
    ///
    /// Default `Unsupported`: the host then does not send the create again by itself.
    async fn created_event_id(
        &self,
        _calendar_id: &str,
        _event: &NewEvent,
    ) -> Result<Option<String>> {
        Err(Error::Unsupported(
            "created_event_id is not supported on this adapter".into(),
        ))
    }
}

/// Where [`CalendarFeature::move_event`] put an event: the id and calendar it
/// has there, which hold as soon as the provider moved it, and the event as
/// read back at that place. The read can fail after the move landed; the move
/// stands all the same (review round 4, finding 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovedEvent {
    pub id: String,
    pub calendar_id: String,
    /// The event read back at its new place; `None` when that read failed.
    #[serde(default)]
    pub event: Option<Event>,
    /// Why the read back failed, as an object ([`crate::Error::to_write_error`]):
    /// logged, and said in words through [`crate::Error::read_back_failed`].
    /// Read as every reader of a plugin's answer reads one
    /// ([`crate::WriteError::parts_of`]): a later revision's kind is internal.
    #[serde(default, deserialize_with = "crate::write_error::read_error")]
    pub read_error: Option<crate::WriteError>,
}

/// Result of an incremental ("delta") fetch.
///
/// Returned by the optional `get_*_delta` feature methods. The host
/// applies it to its snapshot cache: upsert `changes`, drop `deletions`,
/// then persist `new_token` for the next round. `full_resync` tells the
/// host the server invalidated the prior token (or this was a first
/// bootstrap with `since_token == None`) and `changes` is the COMPLETE
/// set for the queried scope — the host replaces wholesale rather than
/// merging.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeSet<T> {
    /// Created or updated rows since the token.
    pub changes: Vec<T>,
    /// Native ids removed since the token.
    #[serde(default)]
    pub deletions: Vec<String>,
    /// Opaque token to pass back next time (sync token / deltaLink /
    /// CTag-derived cursor). `None` ⇒ the adapter can't continue
    /// incrementally and the host should treat the next round as cold.
    #[serde(default)]
    pub new_token: Option<String>,
    /// `true` ⇒ `changes` is the full set; replace, don't merge.
    #[serde(default)]
    pub full_resync: bool,
    /// `true` ⇒ `changes` covers the adapter's ENTIRE collection
    /// (folder-complete), not merely the queried `range`. Folder-complete
    /// adapters (EWS `SyncFolderItems`, CalDAV `sync-collection`) keep the
    /// whole folder current via delta, so the host may record an unbounded
    /// cache window and serve any range from the snapshot. Range-scoped
    /// adapters (Google/Graph, which window with `timeMin`/`timeMax`) leave
    /// this `false`, so the host keeps a per-range window. Only consulted on
    /// a full-resync write; ignored on incremental merges.
    #[serde(default)]
    pub complete: bool,
    /// Native ids of resources the adapter KNOWS exist but could not
    /// fetch in this FULL RESYNC — e.g. CalDAV multiget resources the
    /// server refused to serve. `changes` is the full set MINUS these,
    /// so a wholesale replace would silently drop their previously
    /// cached rows; the host preserves those rows instead (and the
    /// adapter withholds `new_token` so a later refresh retries them).
    /// Empty on incremental merges and healthy full fetches.
    #[serde(default)]
    pub unfetched: Vec<String>,
}

/// Manual impl (a derive would bound `T: Default` needlessly).
impl<T> Default for ChangeSet<T> {
    fn default() -> Self {
        Self {
            changes: Vec::new(),
            deletions: Vec::new(),
            new_token: None,
            full_resync: false,
            complete: false,
            unfetched: Vec::new(),
        }
    }
}

/// Implemented by adapters whose manifest declares `tasks`.
#[async_trait]
pub trait TasksFeature: Send + Sync {
    async fn list_task_lists(&self) -> Result<Vec<TaskList>>;
    async fn get_tasks(&self, list_id: &str) -> Result<Vec<Task>>;
    async fn create_task(&self, list_id: &str, task: NewTask) -> Result<Task>;
    async fn update_task(&self, task: Task) -> Result<Task>;
    /// The task and the list it is in; one that is not there is [`crate::Error::NotFound`].
    async fn delete_task(&self, task: &ItemRef) -> Result<()>;

    /// Whether [`Self::list_sections`] reaches the provider, as
    /// [`Self::offers_changes`] says it of the changes.
    fn offers_sections(&self) -> bool {
        true
    }

    /// Enumerate the sections (Vikunja buckets / Todoist sections) of a
    /// single list. Backends without the concept inherit the default
    /// empty list; adapters that model sections (Vikunja, Todoist)
    /// override it. Mirrors the default-`Ok(empty)` shape of the other
    /// optional feature methods.
    async fn list_sections(&self, _list_id: &str) -> Result<Vec<Section>> {
        Ok(vec![])
    }

    /// Rename a task list at the source — same semantics as
    /// `CalendarFeature::rename_calendar`: writable adapters override
    /// to push to the source, read-only adapters leave the default
    /// `Unsupported` and the command layer falls back to a local
    /// override.
    async fn rename_task_list(&self, _list_id: &str, _new_name: &str) -> Result<()> {
        Err(Error::Unsupported(
            "rename_task_list is not supported on this adapter".into(),
        ))
    }

    /// Create a new task list (project) at the source and return the
    /// created row. `parent_id` nests it under another list on backends
    /// with nested projects (Vikunja, Todoist); flat backends ignore
    /// it. Default `Unsupported` — adapters that can create lists
    /// override it. The host only routes here for accounts whose
    /// manifest declares the `create_lists` capability.
    async fn create_task_list(&self, _name: &str, _parent_id: Option<&str>) -> Result<TaskList> {
        Err(Error::Unsupported(
            "create_task_list is not supported on this adapter".into(),
        ))
    }

    /// Delete a task list (project) at the source, with the lists below it:
    /// the user is told so before. Default
    /// `Unsupported`; gated on the `delete_lists` capability host-side.
    async fn delete_task_list(&self, _list_id: &str) -> Result<()> {
        Err(Error::Unsupported(
            "delete_task_list is not supported on this adapter".into(),
        ))
    }

    /// Create a section (Vikunja kanban bucket / Todoist section) in a
    /// list at the source and return the created row. `list_id` is
    /// carried so backends that scope sections under a view (Vikunja's
    /// kanban view) can resolve it. Default `Unsupported`; the host only
    /// routes here for accounts whose manifest declares the
    /// `manageable_sections` capability — local sections go through the
    /// store + event log instead. A section's COLOR is never sent to the
    /// provider (no provider models it); it's a local override.
    async fn create_section(&self, _list_id: &str, _name: &str) -> Result<Section> {
        Err(Error::Unsupported(
            "create_section is not supported on this adapter".into(),
        ))
    }

    /// Rename a section at the source. Reordering is intentionally out of
    /// scope (provider position semantics differ). Default `Unsupported`.
    async fn update_section(
        &self,
        _list_id: &str,
        _section_id: &str,
        _new_name: &str,
    ) -> Result<Section> {
        Err(Error::Unsupported(
            "update_section is not supported on this adapter".into(),
        ))
    }

    /// Delete a section at the source. Its tasks become ungrouped or land in
    /// the provider's default bucket; where the provider deletes them, the
    /// manifest says so (`deletes_tasks_with_section`), and the user is told
    /// before. Default `Unsupported`.
    async fn delete_section(&self, _list_id: &str, _section_id: &str) -> Result<()> {
        Err(Error::Unsupported(
            "delete_section is not supported on this adapter".into(),
        ))
    }

    /// Under which id the task stands that an earlier [`Self::create_task`] may have made in
    /// `list_id` under `key` ([`NewTask::key`]), found by that alone. The host asks where the
    /// answer to a create was lost. `None`: there is none, so the task may be created again.
    ///
    /// Default `Unsupported`: the host then looks for a task that says the same, and asks the
    /// user where one could be it.
    async fn created_task_id(&self, _list_id: &str, _key: &str) -> Result<Option<String>> {
        Err(Error::Unsupported(
            "created_task_id is not supported on this adapter".into(),
        ))
    }

    /// Whether [`Self::get_tasks_delta`] reaches the provider. An adapter without it
    /// says `false`, so the host reads the whole container and keeps no gap before
    /// a call that asks nobody; `true` merely costs that gap.
    fn offers_changes(&self) -> bool {
        true
    }

    /// Incremental tasks fetch (CACHE-4). Same shape as
    /// [`CalendarFeature::get_events_delta`]; default `Unsupported`.
    async fn get_tasks_delta(
        &self,
        _list_id: &str,
        _since_token: Option<&str>,
    ) -> Result<ChangeSet<Task>> {
        Err(Error::Unsupported(
            "get_tasks_delta is not supported on this adapter".into(),
        ))
    }

    /// Enumerate the users who can be ASSIGNED a task in `list_id` — the
    /// list/project's collaborator pool (Vikunja `projectusers`, Todoist
    /// `collaborators`), NOT the global contacts. Feeds the assignee
    /// picker (§9.7). Default empty: backends without shared lists /
    /// assignment inherit "no one to assign to".
    async fn list_task_list_members(&self, _list_id: &str) -> Result<Vec<TaskUser>> {
        Ok(vec![])
    }

    /// Whether [`Self::current_user`] reaches the provider, as
    /// [`Self::offers_changes`] says it of the changes.
    fn offers_current_user(&self) -> bool {
        true
    }

    /// The identity of the connected account itself ("me"), used to tell
    /// "assigned to me" from "assigned to someone else". Fetched once at
    /// connect time and stored on the account. Default `None`: the local
    /// adapter and any provider without a user concept have no remote
    /// identity.
    async fn current_user(&self) -> Result<Option<TaskUser>> {
        Ok(None)
    }

    /// List the EDITABLE membership/shares of `list_id` (Vikunja
    /// `/projects/{id}/users` with rights; Todoist collaborators +
    /// pending invites). Distinct from `list_task_list_members`, which
    /// returns the read-only effective assignee pool. Default empty.
    async fn list_task_list_shares(&self, _list_id: &str) -> Result<Vec<TaskListShare>> {
        Ok(vec![])
    }

    /// Search the instance/workspace for users to add as members
    /// (Vikunja `/users?s=`). Default empty — backends that invite by
    /// raw email (Todoist) have no user directory to search.
    async fn search_users(&self, _query: &str) -> Result<Vec<TaskUser>> {
        Ok(vec![])
    }

    /// Add a member to `list_id`. `member_ref` is the provider's add
    /// key — a username (Vikunja) or an email (Todoist invite). `right`
    /// applies on backends with roles; ignored where unsupported.
    /// Default `Unsupported`.
    async fn add_task_list_member(
        &self,
        _list_id: &str,
        _member_ref: &str,
        _right: Option<MemberRight>,
    ) -> Result<()> {
        Err(Error::Unsupported(
            "add_task_list_member is not supported on this adapter".into(),
        ))
    }

    /// Remove a member from `list_id`. `member_ref` is the provider's
    /// remove key (Vikunja user id, Todoist email). Default
    /// `Unsupported`.
    async fn remove_task_list_member(&self, _list_id: &str, _member_ref: &str) -> Result<()> {
        Err(Error::Unsupported(
            "remove_task_list_member is not supported on this adapter".into(),
        ))
    }

    /// Change an existing member's right (Vikunja). Default
    /// `Unsupported` — backends without per-share roles (Todoist).
    async fn set_task_list_member_right(
        &self,
        _list_id: &str,
        _member_ref: &str,
        _right: MemberRight,
    ) -> Result<()> {
        Err(Error::Unsupported(
            "set_task_list_member_right is not supported on this adapter".into(),
        ))
    }
}

/// Implemented by adapters whose manifest declares `contacts`.
///
/// Symmetric with `CalendarFeature` / `TasksFeature`: enumerate the
/// address books (`list_contact_lists`), read the contacts in one
/// (`get_contacts`), and full CRUD on individual rows.
///
/// `rename_contact_list` follows the same default-`Unsupported`
/// pattern as `CalendarFeature::rename_calendar` — read-only
/// providers (e.g. Google's "Other contacts") leave it alone and
/// the command layer falls back to a local override.
#[async_trait]
pub trait ContactsFeature: Send + Sync {
    async fn list_contact_lists(&self) -> Result<Vec<ContactList>>;
    async fn get_contacts(&self, list_id: &str) -> Result<Vec<Contact>>;
    /// What the provider finds for a text by itself, in any list of the account,
    /// for the contacts view and the attendees picker. The host adds what it finds
    /// in the books it has stored, so an adapter whose provider has no search of
    /// its own returns an empty list, and none reads its books for this.
    async fn search_contacts(&self, query: &str) -> Result<Vec<Contact>>;
    async fn create_contact(&self, list_id: &str, contact: NewContact) -> Result<Contact>;
    /// Write `contact` back to its provider. Its `etag` is the version the edit was
    /// made from, as for [`CalendarFeature::update_event`]: where the provider holds
    /// another by now, an adapter whose provider can tell writes nothing and says
    /// [`Error::Conflict`]. The host then reads the book again and lays the edit over
    /// what it finds.
    async fn update_contact(&self, contact: Contact) -> Result<Contact>;
    async fn delete_contact(&self, contact: &ItemRef) -> Result<()>;

    async fn rename_contact_list(&self, _list_id: &str, _new_name: &str) -> Result<()> {
        Err(Error::Unsupported(
            "rename_contact_list is not supported on this adapter".into(),
        ))
    }

    /// Whether [`Self::get_contacts_delta`] reaches the provider. An adapter without it
    /// says `false`, so the host reads the whole container and keeps no gap before
    /// a call that asks nobody; `true` merely costs that gap.
    fn offers_changes(&self) -> bool {
        true
    }

    /// Incremental contacts fetch (CACHE-4). Same shape as
    /// [`CalendarFeature::get_events_delta`]; default `Unsupported`.
    async fn get_contacts_delta(
        &self,
        _list_id: &str,
        _since_token: Option<&str>,
    ) -> Result<ChangeSet<Contact>> {
        Err(Error::Unsupported(
            "get_contacts_delta is not supported on this adapter".into(),
        ))
    }

    /// Fetch the photo bytes for a contact. Pulled lazily because
    /// listings carry only the `has_photo` flag — a 1000-contact
    /// `get_contacts` shouldn't haul a megabyte of JPEGs across
    /// the IPC.
    ///
    /// `Ok(None)` ⇒ the contact exists but has no photo (the
    /// listing's `has_photo` would have been `false` anyway, but
    /// returning `None` rather than a `NotFound` keeps the caller
    /// from having to special-case the "stale flag" race).
    ///
    /// `Ok(Some(_))` ⇒ photo bytes plus their MIME content type.
    ///
    /// `Err(NotFound)` ⇒ the contact id itself doesn't exist.
    ///
    /// Adapters that don't model photos at all default to `Ok(None)`
    /// — the frontend renders the no-photo placeholder and the user
    /// sees no error.
    async fn get_contact_photo(&self, _contact_id: &str) -> Result<Option<ContactPhoto>> {
        Ok(None)
    }

    /// `contact`, as a listing of its book has it, with everything its provider holds of it
    /// now. The host asks for it before it moves a contact to another book and deletes it
    /// here, so that nothing is lost that a listing does not tell.
    ///
    /// `Ok(None)` ⇒ a listing tells everything; the host reads the book again instead.
    async fn whole_contact(&self, _contact: &Contact) -> Result<Option<Contact>> {
        Ok(None)
    }

    /// Replace the photo for an existing contact. Adapters that
    /// store photos inline (CardDAV vCard PHOTO) re-PUT the
    /// resource; adapters that store them as side-data (EWS
    /// ContactPicture attachment) issue the provider-specific
    /// attachment write. Default `Unsupported` so adapters that
    /// haven't grown the feature surface a clear error rather
    /// than silently swallowing the write.
    async fn set_contact_photo(&self, _contact: &ItemRef, _photo: ContactPhoto) -> Result<()> {
        Err(Error::Unsupported(
            "set_contact_photo is not supported on this adapter".into(),
        ))
    }

    /// Remove the photo without touching any other field. Same
    /// default-`Unsupported` shape as `set_contact_photo`.
    async fn delete_contact_photo(&self, _contact: &ItemRef) -> Result<()> {
        Err(Error::Unsupported(
            "delete_contact_photo is not supported on this adapter".into(),
        ))
    }

    /// Forget the contacts the adapter keeps in memory, so that the next
    /// `get_contacts` asks the provider: Exchange's company directory takes 39
    /// requests and is kept for a while. Behind "Einstellungen → Kontakte →
    /// Cache leeren" (§10.6). An adapter that reads a book with every call keeps
    /// nothing and inherits the default. The host never calls it for itself: a
    /// book that can be written is not kept.
    async fn invalidate_contacts_cache(&self) -> Result<()> {
        Ok(())
    }

    /// Under which id the contact or the group stands that an earlier
    /// [`Self::create_contact`] may have made in `list_id` under `key`
    /// ([`NewContact::key`]), as [`TasksFeature::created_task_id`] says it of a task.
    async fn created_contact_id(&self, _list_id: &str, _key: &str) -> Result<Option<String>> {
        Err(Error::Unsupported(
            "created_contact_id is not supported on this adapter".into(),
        ))
    }
}
