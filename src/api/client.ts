// Typed wrappers around the Tauri `invoke` boundary.
//
// Every function maps 1:1 to a `#[tauri::command]` defined in
// `src-tauri/src/commands/`. The argument shapes mirror the Rust
// `Request` structs.

import { invoke } from '@tauri-apps/api/core';
import {
  hostCall,
  type Detach,
  localizeBirthdayCalendarName,
  notePersonFound,
  noteSavedEvent,
  type EventSaveOptions,
  type Answered,
  type ContactLoss,
  type GuestAnswer,
  type InvitationReply,
  type MailPlan,
  type MeetingToo,
  type OccurrenceCancel,
  type ReplyOutcome,
  type SeriesRows,
  type SeriesRowsRequest,
  type SeriesSplit,
  type SeriesSplitOutcome,
  type WholeSeries,
  type TapData,
  type FamilyMove,
  type FamilyThere,
  type GroupedEvent,
  type NewTask,
  type StatusChange,
  type StatusChanged,
  type SubtaskCreated,
  type SubtaskToCreate,
  type TaskDeleted,
  type TaskEdit,
  type TaskSave,
  type TaskSaved,
  type TaskToCopy,
  type TaskToCreate,
  type TaskToDelete,
} from '@aperio/shared';
import i18n from '../i18n';
import { notifyDayMarkersChanged } from '../state/dayMarkersChanged';
import type {
  Account,
  AdapterKind,
  AttendeeStatus,
  Calendar,
  CalendarEvent,
  ColorLabel,
  CommandError,
  Contact,
  ContactList,
  ContactPhoto,
  DayLog,
  DayMarker,
  FailedPluginInfo,
  FileImport,
  FreeBusy,
  ImportFormat,
  MemberRight,
  NewContact,
  NewEvent,
  PendingChange,
  PendingChanges,
  PendingLeft,
  PendingNews,
  PluginArchivePreview,
  PluginInfo,
  RemotePluginAnnouncement,
  SearchResults,
  Section,
  SoundConfig,
  Task,
  TaskList,
  TaskListShare,
  TaskUser,
  AccountRefreshErrors,
} from './types';

/** Type guard — a backend error always carries `code` and `message`. */
export function isCommandError(value: unknown): value is CommandError {
  return (
    typeof value === 'object' &&
    value !== null &&
    'code' in value &&
    'message' in value
  );
}

/** Open a URL in the OS default browser / mail client. The backend
 *  re-validates the scheme (only http/https/mailto) before handing it
 *  to the OS — descriptions come from untrusted sources, so this is
 *  never a raw shell open. Rejected URLs surface as a CommandError. */
export async function openExternalUrl(url: string): Promise<void> {
  await invoke('open_external_url', { url });
}

// ── File import (DESIGN-file-import.md) ───────────────────────────────────

/** The formats the enabled plugins read, named in the UI language: the open
 *  dialog's filter. */
export const fileImportFormats = () =>
  hostCall('file_import_formats', { lang: i18n.language });

/** Read the file at `path` through the plugin that reads its format. Nothing
 *  is written. */
export const readImportFile = (path: string) =>
  hostCall('read_import_file', { path });

/** Read a file dropped on the window, which brings its name and bytes but no
 *  path. */
export const readImportContent = (fileName: string, contentBase64: string) =>
  invoke<FileImport>('read_import_content', { fileName, content: contentBase64 });

// ── Calendars ──────────────────────────────────────────────────────────────

/** Every calendar, with a birthday layer named in the UI language — built
 *  HERE, at the single loading boundary, so every consumer (sidebar, pickers,
 *  chip labels) inherits it without knowing the rule. The same function the
 *  mobile wrapper calls. */
export const listCalendars = async () =>
  (await hostCall('list_calendars')).map((cal) =>
    localizeBirthdayCalendarName(cal, (key, vars) => i18n.t(key, vars)),
  );

export const createCalendar = (request: HostCalls['create_calendar']['arguments']) =>
  hostCall('create_calendar', request);

export const deleteCalendar = (id: string) =>
  hostCall('delete_calendar', { id });

// ── Events ─────────────────────────────────────────────────────────────────

export const getEvents = (request: HostCalls['get_events']['arguments']) =>
  hostCall('get_events', request);

/** The cached rows of one series besides its master, whatever their dates, and
 *  how far the cache reaches (decisions 135 and 139). */
export const getSeriesRows = ({ calendar_id, series_id }: SeriesRowsRequest) =>
  hostCall('get_series_rows', { calendar_id, series_id });

/** A series to be written anew — moved to another calendar, copied or
 *  duplicated — with every changed occurrence, under the id `event` has.
 *  `live` asks the provider even where the cache is complete: for a move,
 *  whose original goes. `movesTo` names the calendar such a move goes to:
 *  where the provider cannot be asked and the move can wait, the series comes
 *  as Aperio last read it (`kept`). Rejects where it cannot be read whole. */
export const getWholeSeries = (event: CalendarEvent, live: boolean, movesTo?: string) =>
  hostCall('get_whole_series', {
    event,
    live,
    ...(movesTo === undefined ? {} : { moves_to: movesTo }),
  });

/** Create an event with the zones `request` names, as they are: every caller
 *  names its own (the editors, quick add and a series' tail the core's: E1
 *  for a new event; for a tail its series' while it keeps its kind, a new
 *  event's where an all-day series gets a time of day, none where it becomes
 *  all-day or its calendar stores none; a carved-out occurrence the ones it
 *  stood on, E6, T9; a copy, a duplicate and an import the source's,
 *  decisions 262 and 136a), so nothing stamps one here. */
export const createEvent = (request: EventCreate) =>
  hostCall('create_event', { request });

/** Update an event in place, OR move it to a different calendar.
 *
 *  When the calendar field on the dialog stays unchanged this is a
 *  plain in-place update: the backend issues one PUT (CalDAV) /
 *  PATCH (Graph) / UPDATE (local SQLite) against the existing
 *  resource. When the user picks a different calendar, the backend
 *  routes via a create-on-target + delete-from-source path instead
 *  — a single PUT to the new resource URL with the old ETag's
 *  If-Match would always 412 because the target resource doesn't
 *  yet exist (we hit exactly that on iCloud → iCloud moves before
 *  this hint was wired through).
 *
 *  Callers pass `previousCalendarId` whenever they captured the
 *  event's original location (EventDialog reads it from the loaded
 *  event; MoveCopyDialog has it explicitly). Omit it for an update in
 *  place, where there is no other calendar the event could come from.
 *
 *  `changed` are the changed occurrences a series brings into a calendar that
 *  takes them with it (`PreparedAnew.changed`, `SavedMove.changed`). `before` is
 *  the event as an editor opened it: where somebody else has changed it since,
 *  the core keeps both changes unless they are of the same thing. */
export const updateEvent = async (
  event: CalendarEvent,
  previousCalendarId?: string,
  { changed = [], before, kept }: EventSaveOptions<CalendarEvent> = {},
): Promise<CalendarEvent> => {
  const saved = await hostCall('update_event', {
    event,
    previous_calendar_id: previousCalendarId,
    ...(before ? { before } : {}),
    ...(changed.length > 0 ? { changed_occurrences: changed } : {}),
    ...(kept ? { kept } : {}),
  });
  // A provider may hand the event back under a new id (Exchange folds its
  // ChangeKey into it), a move under a new calendar: whoever holds it by id
  // follows.
  noteSavedEvent(event, saved, previousCalendarId);
  return saved;
};

/** Delete an event. `calendarId` is optional but recommended — the
 *  backend uses it to route the delete to the right adapter when the
 *  event lives on an external account. Omitting it falls back to
 *  "assume local", which is only correct for events the user just
 *  created locally.
 *
 *  An event comes back where its provider cannot take the deletion now: it is kept on this device, and the event stays shown until the
 *  deletion has arrived. */
export const deleteEventById = async (
  id: string,
  calendarId?: string,
  sendCancellations?: boolean,
  { withMeeting }: { withMeeting?: boolean } = {},
): Promise<CalendarEvent | null> => {
  const shown = await hostCall('delete_event', {
    id,
    calendar_id: calendarId,
    send_cancellations: sendCancellations,
    ...(withMeeting ? { with_meeting: withMeeting } : {}),
  });
  return shown ?? null;
};

/** Fetch a single event by id. Pass the owning `calendarId` so an EXTERNAL
 *  event resolves via the SWR snapshot cache (the local store has no row for it);
 *  omitting it, or a local calendar, reads the stored row. `id` is the series
 *  master id for a recurring event. */
export const getEventById = (id: string, calendarId?: string) =>
  hostCall('get_event_by_id', {
    id,
    calendar_id: calendarId,
  });

/** Look up attendee availability through the account that owns `calendarId`.
 *  Best-effort: returns `[]` for local calendars or when the provider can't
 *  answer; a busy provider rejects (decision 270), and the editor says the
 *  check could not be made. `rangeStart`/`rangeEnd` are ISO 8601 strings. */
export const queryFreeBusy = (
  calendarId: string,
  emails: string[],
  rangeStart: string,
  rangeEnd: string,
) =>
  hostCall('query_free_busy', {
      calendar_id: calendarId,
      emails,
      range_start: rangeStart,
      range_end: rangeEnd,
  });

/** What became of an invitation sent as a file (`send_invitation_mail`). */
export type InvitationSent =
  | { kind: 'handed' }
  | { kind: 'abandoned' }
  | { kind: 'saved'; path: string };

/** One mail of a send, and what became of it. */
export interface SentMail extends MailPlan {
  sent: InvitationSent;
}

/** Hand the mails for `event` to the default mail program, one after the
 *  other (DESIGN-invitation-file.md, E2): to its guests, or to `to`, with the
 *  answers going to `replyTo`, and for each changed occurrence a mail of its
 *  own to its guests who are no guest of the series. `occurrence` makes a cancellation one of
 *  that occurrence alone. Where no mail program takes one, the host saves the
 *  file and says where. */
export const sendInvitationMail = (args: {
  event: CalendarEvent;
  replyTo: string;
  subject: string;
  to?: string[];
  cancel?: boolean;
  occurrence?: OccurrenceCancel<CalendarEvent>;
  /** Changed occurrences a delete or a cut took, read before it. */
  gone?: CalendarEvent[];
}) =>
  invoke<SentMail[]>('send_invitation_mail', {
    event: args.event,
    replyTo: args.replyTo,
    subject: args.subject,
    to: args.to ?? null,
    cancel: args.cancel ?? null,
    occurrence: args.occurrence ?? null,
    gone: args.gone ?? null,
  });

/** Who each mail of a send goes to, before anything is written: for the
 *  send dialog to name a guest of single occurrences. */
export const invitationMailPlan = (mail: InvitationToSend) =>
  hostCall('invitation_mail_plan', { mail });

/** The changed occurrences of the series `event`, read as a send reads
 *  them: from the provider wherever the cache is not known to be whole. A
 *  delete or a cut reads them before it (`gone`). */
export const invitationSeriesRows = (event: CalendarEvent) =>
  hostCall('invitation_series_rows', { event });

/** Enter the guests' answers a reply file brought, each at its meeting
 *  (DESIGN-invitation-file.md, stage 6): what became of each, in order. */
export const applyInvitationReplies = (replies: InvitationReply[]) =>
  hostCall('apply_invitation_replies', { replies });

/** The answers of a meeting's guests, for a meeting invited by file; none
 *  for any other. `occurrence` is the slot of an occurrence expanded from
 *  its series, whose own kept answers then count. */
export const invitationGuestAnswers = (event: CalendarEvent, occurrence: string | null) =>
  hostCall('invitation_guest_answers', { event, occurrence });

/** The connected account's email for `calendarId`, or null when the
 *  provider can't report one (local/iCal, or an identity lookup that
 *  failed). Drives the RSVP gate: the user can respond only to a meeting
 *  they're an attendee (not the organizer) of. */
export const calendarCurrentUserEmail = (calendarId: string) =>
  hostCall('calendar_current_user_email', { calendar_id: calendarId });

/** The address of `calendarId`'s account offered among the reply addresses of
 *  an invitation sent as a file: an account waiting out a wait its provider
 *  named answers the address noted last, and is asked only where none is
 *  known (stage 1b-1b-5a). */
export const ownAddressSuggestion = (calendarId: string) =>
  hostCall('own_address_suggestion', { calendar_id: calendarId });

/** Answer an invitation, or one occurrence of a series of them, with `status`;
 *  its organizer is told. Only valid on external calendars where somebody else
 *  organizes the meeting. `seen` is what you had before you (`seenToAnswer`): it is
 *  refused as a conflict where that takes place at another time by now, or not at
 *  all. */
export const respondToEvent = (
  calendarId: string,
  eventId: string,
  status: AttendeeStatus,
  seen: CalendarEvent,
) => hostCall('respond_to_event', { calendar_id: calendarId, event_id: eventId, status, seen });

export const getTaskById = (id: string) =>
  hostCall('get_task_by_id', { id });

/** Append `occurrence` to a recurring event's EXDATE list. Used when
 *  the user deletes or overrides a single occurrence — the master row
 *  stays intact and the expansion engine simply skips that date.
 *  `calendarId` lets the backend route the update to the right
 *  adapter (CalDAV / iCloud / local). The occurrence comes
 *  back where its deletion waits, as an event does from `deleteEventById`;
 *  `withMeeting` deletes a meeting of its own with it. */
export const addEventExdate = async (
  id: string,
  occurrence: string,
  calendarId: string,
  sendCancellations?: boolean,
  { withMeeting }: { withMeeting?: boolean } = {},
): Promise<CalendarEvent | null> => {
  const shown = await hostCall('add_event_exdate', {
    id,
    occurrence,
    calendar_id: calendarId,
    // Only the organizer's "cancel this occurrence + notify attendees" choice
    // passes true; the plain "delete only this occurrence" omits it.
    send_cancellations: sendCancellations,
    ...(withMeeting ? { with_meeting: withMeeting } : {}),
  });
  return shown ?? null;
};

/** One occurrence of a series becomes an event of its own: created first, then its slot
 *  leaves the series. Resolves once the event stands; `original_left_in` says that the
 *  slot is still there (`detachedOccurrenceKeptSentence`), `pending` that the event waits
 *  and its slot with it. */
export const detachOccurrence = (detach: Detach) =>
  hostCall('detach_occurrence', { detach });

/** "This and all following": the new series is created, then the old one ends ahead of it.
 *  Resolves also where that failed halfway (`splitSaid`); it rejects where nothing was
 *  written. */
export const splitSeries = async (split: SeriesSplit): Promise<SeriesSplitOutcome> => {
  const outcome = await hostCall('split_series', { split });
  // The cut may give the old series a new id, as any save of it.
  if (outcome.cut === 'done') noteSavedEvent(split.opened, outcome.head);
  return outcome;
};

// ── Task lists & tasks ─────────────────────────────────────────────────────

export const listTaskLists = () => hostCall('list_task_lists');

export const createTaskList = (request: HostCalls['create_task_list']['arguments']) =>
  hostCall('create_task_list', request);

export const deleteTaskList = (id: string) =>
  hostCall('delete_task_list', { id });

/** Reparent a local task list under `parentId` (or to the top level
 *  when `null`). Local-store only — see the backend command.
 *
 *  Answers with nothing: the row it used to return was a bare
 *  `cal_core::TaskList`, without the `account_id` and capabilities every other
 *  list carries, and no caller read it. Ask `listTaskLists` for a list that
 *  says the whole truth. */
export const reparentTaskList = (id: string, parentId: string | null) =>
  hostCall('reparent_task_list', { id, parent_id: parentId });

export const getTasks = (list_id: string) =>
  hostCall('get_tasks', { list_id });

/** List the sections (Vikunja buckets / Todoist sections) of a list.
 *  Section-less backends return an empty array. While a wait the provider
 *  named holds the list's account, the host serves what it keeps and asks
 *  nothing; `fresh`, the read after a section write, asks anyway. */
export const getSections = (list_id: string, fresh = false) =>
  hostCall('get_sections', { list_id, fresh });

/** Users assignable to a task in this list — its collaborator pool
 *  (DESIGN §9.7). Empty for local lists / providers without sharing. */
export const taskListMembers = (list_id: string) =>
  hostCall('task_list_members', { list_id });

/** The connected account's own identity ("me") for the account that
 *  owns this list. `null` for local lists / providers without users.
 *  `opened`: for what the user opened or pressed (the task editor,
 *  a status change while self-assign is on), which asks a waiting account
 *  that has nothing
 *  noted (G14); every other read answers its wait (G1, stage 1b-1b-5a).
 *  Called through `state/currentUser`, which remembers the answers. */
export const taskCurrentUser = (list_id: string, opened = false) =>
  hostCall('task_current_user', { list_id, opened });

// ── Task-list membership (DESIGN §9.7) ───────────────────────────────────────

/** Editable membership/shares of a list (with rights). Empty for local
 *  lists / non-manageable backends. */
export const taskListShares = (list_id: string) =>
  hostCall('task_list_shares', { list_id });

/** Directory search for users to add to a list (Vikunja). */
export const taskSearchUsers = (list_id: string, query: string) =>
  hostCall('task_search_users', { list_id, query });

/** Add/invite a member. `memberRef` is the provider's add key
 *  (Vikunja username, Todoist email). */
export const taskAddMember = (
  list_id: string,
  member_ref: string,
  right: MemberRight | null,
) =>
  hostCall('task_add_member', {
    list_id,
    member_ref,
    right,
  });

export const taskRemoveMember = (list_id: string, member_ref: string) =>
  hostCall('task_remove_member', {
    list_id,
    member_ref,
  });

export const taskSetMemberRight = (
  list_id: string,
  member_ref: string,
  right: MemberRight,
) =>
  hostCall('task_set_member_right', {
    list_id,
    member_ref,
    right,
  });

/** Create a section. On local lists it's stored locally; on external lists
 *  whose provider declares `manageable_sections` (Todoist, Vikunja) the
 *  backend creates it at the provider. The section colour is always a local
 *  concern — set it separately via `setSectionColor`. */
export const createSection = (request: HostCalls['create_section']['arguments']) =>
  hostCall('create_section', request);

export const updateSection = (section: Section) =>
  hostCall('update_section', { section });

export const deleteSection = (id: string, list_id: string) =>
  hostCall('delete_section', { id, list_id });

export interface CreateTaskRequest extends NewTask {
  list_id: string;
}

/** Create a task. One its provider cannot take now is kept on this device, and
 *  comes back with `pending`. */
export const createTask = (
  request: CreateTaskRequest,
  { by = 'you' }: Pick<TaskSave, 'by'> = {},
) => hostCall('create_task', { request, by });

/** Save an edited task. The one way in: it says what the edit was made from,
 *  and who makes it. A task goes to another list with {@link moveFamily}. */
export const updateTask = (
  task: Task,
  { before, by = 'you' }: TaskSave,
) => hostCall('update_task', { task, before, by });

/** Change the status of a task, and of its family with it. Fails only where the
 *  task is not there; what its writes came to is in the answer. */
export const changeTaskStatus = async (change: StatusChange) => {
  const changed = await hostCall('change_task_status', { change });
  notePersonFound(changed.written);
  return changed;
};

/** Save what an editor made of a task, with all it brings along: its family into
 *  another list, their statuses, its new subtasks. Fails only where the task
 *  itself was not saved, or may not have been. */
export const saveTask = async (edit: TaskEdit) => {
  const saved = await hostCall('save_task', { edit });
  notePersonFound(saved.followed);
  return saved;
};

/** Create a task and the subtasks staged with it. Fails as {@link saveTask}. */
export const createTaskWithSubtasks = async (task: TaskToCreate) => {
  const saved = await hostCall('create_task_with_subtasks', { new: task });
  notePersonFound(saved.followed);
  return saved;
};

/** Create a subtask, and have the tasks above it follow. */
export const createSubtask = async (subtask: SubtaskToCreate) => {
  const created = await hostCall('create_subtask', { subtask });
  notePersonFound(created.above);
  return created;
};

/** Delete a task, and have those above it follow. The answer has the task as it
 *  is shown until then where the deletion waits. */
export const deleteTask = async (deletion: TaskToDelete) => {
  const deleted = await hostCall('delete_task', { deletion });
  notePersonFound(deleted.above);
  return deleted;
};

/** Every subtask that goes along when this task goes to another list, whichever
 *  list of its account it is in: each after its parent. */
export const taskFamily = ({ id, list_id: listId }: Pick<Task, 'id' | 'list_id'>) =>
  hostCall('task_family', { id, list_id: listId });

/** Move a task to another list, with every subtask below it. Fails only where
 *  the task itself did not go; a stop at a subtask comes with the answer. */
export const moveFamily = (family: FamilyMove) =>
  hostCall('move_family', { family });

/** Copy a task, into a list with every subtask below it or beside itself on
 *  its own. Fails only where the task itself was not copied. */
export const copyTask = (copy: TaskToCopy) =>
  hostCall('copy_task', { copy });

// ── Day markers ────────────────────────────────────────────────────────────
//
// The vocabulary of things worth noting about a day, and one record per day
// saying which of them applied. Local-only and always synced — no external
// provider models "how was Tuesday".

export const listDayMarkers = () => hostCall('list_day_markers');

export const createDayMarker = async (request: HostCalls['create_day_marker']['arguments']) =>
  announceDayMarkerWrite(hostCall('create_day_marker', request));

/** Write a marker back whole — rename, re-symbol, recolour and reorder are
 *  all this one call. */
export const updateDayMarker = async (marker: DayMarker) =>
  announceDayMarkerWrite(hostCall('update_day_marker', { marker }));

export const deleteDayMarker = async (id: string) =>
  announceDayMarkerWrite(hostCall('delete_day_marker', { id }));

/** One day. An untouched day comes back as an empty log, never null. */
export const getDayLog = (day: string) => hostCall('day_log', { day });

/** Every logged day in an inclusive range — one call per view, not per day. */
export const getDayLogsInRange = (from: string, to: string) =>
  hostCall('day_logs_in_range', { from, to });

export const setDayLog = async (log: DayLog) =>
  announceDayMarkerWrite(hostCall('set_day_log', { log }));

/** Every day-marker write goes through here so no caller can forget it.
 *
 *  Renaming a marker in settings has to reach the day view's summary, which is
 *  a different component tree holding its own copy — and the same signal is
 *  what a sync round raises, so both directions land on one path.
 *
 *  Only on SUCCESS: a failed write changed nothing, and telling everyone to
 *  re-read would make them all repaint the state they already had. */
async function announceDayMarkerWrite<T>(call: Promise<T>): Promise<T> {
  const result = await call;
  notifyDayMarkersChanged();
  return result;
}

// ── Color labels ───────────────────────────────────────────────────────────

export const listColorLabels = () =>
  hostCall('list_color_labels');

export const createColorLabel = (request: HostCalls['create_color_label']['arguments']) =>
  hostCall('create_color_label', request);

/** Resolve a custom one-off color (hex) to a hidden, hex-deduplicated
 *  "ad-hoc" color label and return it. Re-picking the same hex reuses the
 *  same label. Used by the custom-color picker for quick (un-named) colors;
 *  named colors go through `createColorLabel`. */
export const getOrCreateAdHocColorLabel = (hex: string) =>
  invoke<ColorLabel>('get_or_create_ad_hoc_color_label', { hex });

export const updateColorLabel = (label: ColorLabel) =>
  hostCall('update_color_label', { label });

export const deleteColorLabel = (id: string) =>
  hostCall('delete_color_label', { id });

// ── Search ─────────────────────────────────────────────────────────────────

export const search = (query: string, filters?: SearchFilters) =>
  hostCall('search', { query, filters });

// ── Reminders ──────────────────────────────────────────────────────────────

export const listUpcomingReminders = () =>
  invoke<UpcomingReminder[]>('list_upcoming_reminders');

// ── Pending changes ────────────────────────────────────────────────────────

/** What has not reached its provider yet, what needs you, and the last changes
 *  that are over. That it changed arrives as the `pending-changes` event. */
export const pendingChanges = () => hostCall('pending_changes');

/** What is over, or needs you, since this was last asked: each change once. */
export const pendingNews = () => hostCall('pending_news');

/** What is left of the changes, and what of it needs you and was not said yet. */
export const pendingLeft = () => hostCall('pending_left');

/** Send a change now, whatever holds it. The change as it stands then; `null`
 *  where it is not there any more. */
export const retryPendingChange = (id: string) =>
  hostCall('retry_pending_change', { id });

/** Drop a change. `false` where it is on its way or not there any more. */
export const discardPendingChange = (id: string) =>
  hostCall('discard_pending_change', { id });

/** Decide about a change that needs you: yours, or what the provider has. */
export const decidePendingChange = (id: string, keepMine: boolean) =>
  hostCall('decide_pending_change', { id, keep_mine: keepMine });

/** Stop sending the changes of an account, or go on. */
export const pausePendingChanges = (accountId: string, paused: boolean) =>
  hostCall('pause_pending_changes', { account_id: accountId, paused });

// ── Accounts ───────────────────────────────────────────────────────────────

export const listAccounts = (lang?: string) =>
  hostCall('list_accounts', { lang });

/** §19.11 step 8 — accounts whose keychain credentials are
 *  absent on this device. After `acceptRemoteDatasetValues` on a
 *  fresh device, the snapshot has populated the `accounts`
 *  table but the OS keychain is empty for every entry (secrets
 *  are device-local). The wizard reads this to drive the
 *  "Konten verbinden" prompt. Local account always excluded. */
export const listAccountsMissingCredentials = (lang?: string) =>
  hostCall('list_accounts_missing_credentials', { lang });

/** Attach a password / API token to an existing account row
 *  pulled in via the snapshot. Used by the onboarding wizard
 *  for password-based backends (CalDAV, iCal-with-auth, EWS,
 *  Vikunja, Todoist). OAuth backends use their dedicated
 *  reconnect command instead. */
export const setAccountSecret = (accountId: string, secret: string) =>
  hostCall('set_account_secret', { account_id: accountId, secret });

/** Re-run the provider sign-in for an existing account. Opens the system
 *  browser. Works for every adapter that declares an OAuth block — the client,
 *  the tenant and anything else the account was configured with come off the
 *  row and its adapter's schema, host-side. Tokens land in the keychain under
 *  the existing account id, preserving downstream references. */
export const reconnectAccount = (accountId: string, clientSecret?: string) =>
  invoke<void>('reconnect_account', {
    accountId,
    clientSecret: clientSecret ?? null,
  });


export const deleteAccount = (id: string) =>
  hostCall('delete_account', { id });

/** Rename an account (change its user-visible `display_name`). The new
 *  name syncs to other devices via the event log. Returns the updated
 *  row. The local account can be renamed too. */
export const renameAccount = (id: string, newName: string) =>
  hostCall('rename_account', { id, new_name: newName });

/**
 * Run one action the adapter declared on its connect form. Returns the values
 * the form should now carry, keyed by FIELD key — a field the action did not
 * produce is simply absent rather than blanked.
 */
export const runAccountAction = (
  adapter_kind: AdapterKind,
  action_key: string,
  values: Record<string, string | boolean>,
) =>
  hostCall('run_account_action', {
    request: { adapter_kind, action_key, values },
  });

/**
 * Round-trip the entered credentials without persisting anything, for ANY
 * adapter that declares an account schema. Same values the connect call takes,
 * split by the same schema on the Rust side — so a test and a connect cannot
 * disagree about what a field means.
 */
export const testAccount = (
  adapter_kind: AdapterKind,
  values: Record<string, string | boolean>,
  /** Edit form: probe with the stored credential when a secret field is
   *  blank, so testing a changed URL needs no retyped password. */
  account_id?: string,
) =>
  hostCall('test_account', {
    request: { adapter_kind, values, account_id: account_id ?? null },
  });

/** Kick off the Google OAuth dance. The backend opens the system
 *  browser to Google's consent screen and blocks until the user
 *  completes the flow (or hits the 5-min timeout). On success the
 *  refresh + access tokens land in the keychain and the new account
 *  is registered with the adapter registry — the resolved
 *  `Account` row is returned just like a `createAccount` call.
 *
 *  `client_id` and `client_secret` are the matching pair from the
 *  user's Desktop-app OAuth client in their Google Cloud Console.
 *  Google requires both on the token endpoint even though PKCE is
 *  in use — their own docs concede the "secret" isn't actually a
 *  secret for installed apps. See AccountsDialog help text for the
 *  setup walkthrough. */
export const connectGoogleAccount = (
  client_id: string,
  client_secret: string,
  display_name: string,
) =>
  invoke<Account>('connect_google_account', {
    request: { client_id, client_secret, display_name },
  });

/** Kick off the Microsoft OAuth dance. Same shape as Google, but:
 *  - No client_secret (Microsoft honours PKCE-public-client semantics).
 *  - `authority` selects which Microsoft accounts may sign in:
 *    `common` (any), `consumers` (personal MS accounts only),
 *    `organizations` (work/school only), or a specific tenant
 *    GUID. Defaults to `common` when omitted.
 *  - The Azure portal app registration must have the same
 *    "supported account types" setting as the authority you pass. */
export const connectMicrosoftAccount = (
  client_id: string,
  display_name: string,
  authority?: string,
) =>
  invoke<Account>('connect_microsoft_account', {
    request: { client_id, display_name, authority: authority ?? null },
  });

/** The wire shapes for a schema-driven connect form live in `@aperio/shared`:
 *  the mobile app renders the same declaration from the same types. */
export type {
  AccountFormField,
  AccountFormOauth,
  AccountFormSpec,
} from '@aperio/shared';
import type {
  AccountFormSpec,
  EventGroup,
  FeedbackDraft,
  FeedbackFailure,
  FeedbackInfo,
  FeedbackOutcome,
  Reminder,
  SuggestionDecline,
} from '@aperio/shared';

/** Every adapter this build can connect an account for.
 *
 *  Asked of the host rather than written into the UI: which adapters exist is
 *  decided by which plugins are installed, and that can change without the
 *  frontend being rebuilt. The built-in store is included; the device calendar
 *  is not — it exists only where the phone's bridge does, so the mobile host
 *  adds it to its own answer.
 *
 *  `lang` names the kinds. Each adapter names its own, so the answer is only as
 *  good as the language it was asked in — pass `i18n.language`. */
export const listAdapterKinds = (lang?: string) =>
  hostCall('list_adapter_kinds', { lang });

/** The connect form an adapter declares, or `null` when it declares none —
 *  as a plugin without accounts does. */
export const accountFormSpec = (adapter_kind: AdapterKind, lang?: string) =>
  hostCall('account_form_spec', {
    adapter_kind,
    lang,
  });

/** Create an account for any adapter that declares a schema.
 *
 *  `values` is keyed by the schema's field keys. The backend runs the OAuth
 *  sign-in if the schema has one, keeps every declared secret in the platform
 *  keychain, and puts only the non-secret half in the account row. */
export const connectAccount = (request: {
  adapter_kind: AdapterKind;
  display_name: string;
  values: Record<string, string | boolean>;
}) => hostCall('connect_account', { request });

/** Apply the Accounts panel's EDIT form to an existing account: schema-keyed
 *  values, blank secret fields keep the stored credential, and the change
 *  travels (`account.updated` + E2E `credential.set`). */
export const updateAccount = (request: {
  account_id: string;
  display_name?: string;
  values: Record<string, string | boolean>;
}) => hostCall('update_account', request);

/** Create a meeting for an event, write its link into the event, and record the
 *  binding — one call, because doing the three separately is how an event ends
 *  up linking a meeting nobody can delete. Returns the event as saved. */
export const attachMeeting = async (request: {
  event_id: string;
  calendar_id: string;
  account_id: string;
  /** Link the account's permanent room instead of minting a meeting. */
  use_personal_room?: boolean;
  /**
   * Which language the join block is written in. Frozen into the event, so it
   * is decided per meeting rather than followed from the UI.
   */
  invitation_lang?: string;
}): Promise<{ event: CalendarEvent; meeting: Meeting }> => {
  const attached = await hostCall('attach_meeting', {
    request,
  });
  // Writing the link is a save, and it may hand the event back under a new id
  // (Exchange's ChangeKey): whoever holds it by id follows, as after
  // `updateEvent`.
  noteSavedEvent({ id: request.event_id, calendar_id: request.calendar_id }, attached?.event);
  return attached;
};

/** Delete the meeting Aperio created for an event and take its link back out.
 *  What was saved: the event first, then its copies. Nothing when the event had
 *  no meeting of ours. */
export const detachMeeting = async (request: {
  event_id: string;
  calendar_id: string;
}): Promise<CalendarEvent[]> => {
  const saved = await hostCall('detach_meeting', { request });
  // Taking the link out is a save too; see `attachMeeting`.
  noteSavedEvent({ id: request.event_id, calendar_id: request.calendar_id }, saved[0]);
  return saved;
};

// ── Event groups (which events mean the same appointment) ──
//
// Nothing here reaches a provider: grouping two events changes neither of
// them, and ungrouping leaves both exactly as they were.

/** Declare that these events mean the same appointment.
 *
 *  Joins an existing group when exactly one of them is already in one — the
 *  natural "and this one too". Rejects with `event_group_conflict` when two of
 *  them are in DIFFERENT groups, because merging two claims about what an
 *  appointment is cannot be inferred from a request that did not ask for it. */
export const groupEvents = (members: GroupedEvent[]) =>
  hostCall('group_events', { members });

/** Take one event out of its group.
 *
 *  `null` when that dissolved the group (fewer than two members left) or the
 *  event was not grouped at all. */
export const ungroupEvent = (
  calendar_id: string,
  event_id: string,
  /**
   * This is Aperio tidying up its own records, not the user taking something
   * out — so it leaves no "these are not the same appointment" behind.
   *
   * The series carry sets it: a copy it cannot split is taken out of the head
   * group and put straight back into the new one, and recording that as a
   * refusal would bind a pair nobody ruled on, on every device, for good.
   */
  bookkeeping = false,
) =>
  hostCall('ungroup_event', {
    calendar_id,
    event_id,
    bookkeeping,
  });

/** Dissolve a whole group. The events themselves are untouched. */
export const dissolveEventGroup = (group_id: string) =>
  hostCall('dissolve_event_group', { group_id });

/** Record that two events are NOT the same appointment.
 *
 *  Silences the OFFER only — grouping them by hand still works and never
 *  consults this. */
export const declineGroupSuggestion = (
  first: { calendar_id: string; event_id: string },
  second: { calendar_id: string; event_id: string },
) => hostCall('decline_group_suggestion', { first, second });

/** Every pair the user has said is not one appointment. */
export const groupSuggestionDeclines = () =>
  hostCall('group_suggestion_declines');

/** Every private-reminder row. Small by nature — one per event that has one. */
export const listEventLocalReminders = () =>
  hostCall('list_event_local_reminders');

/** Write one event's private reminders. `title`/`starts_at` are the event's
 *  CURRENT signature. An empty list is stored, not deleted. */
export const setEventLocalReminders = (payload: {
  calendar_id: string;
  event_id: string;
  reminders: Reminder[];
  title: string;
  starts_at: string;
}) =>
  hostCall('set_event_local_reminders', {
    calendar_id: payload.calendar_id,
    event_id: payload.event_id,
    reminders: payload.reminders,
    title: payload.title,
    starts_at: payload.starts_at,
  });

/** Every group any of these events belongs to — whole, including members
 *  outside the range asked about. */
export const eventGroupsForEvents = (
  events: { calendar_id: string; event_id: string }[],
) => hostCall('event_groups_for_events', { events });

/** Ask about the meeting on an event: is it ours, what does the provider say
 *  about it, and who is really invited. Looks it up by the join link, so it
 *  answers for meetings Aperio did not create. */
export const inspectEventMeeting = (request: {
  event_id: string;
  calendar_id: string;
}) => hostCall('inspect_event_meeting', { request });

/** Take responsibility for a meeting Aperio did not create, so it can also be
 *  removed. Writes nothing to the event — the link is already there. */
export const adoptMeeting = (request: {
  event_id: string;
  calendar_id: string;
  account_id: string;
  meeting_id: string;
  join_url: string;
}) => hostCall('adopt_meeting', { request });

/** The meeting that could be deleted together with its event, `null` where there is
 *  none. `event_id` is the series' own, or one date's. Asks no provider. */
export const meetingBeforeDeletion = (request: { event_id: string; calendar_id: string }) =>
  hostCall('meeting_before_deletion', { request });

/** Drop the override and revert to the source name on the next read. */
export const clearContainerNameOverride = (
  container_id: string,
  kind: ContainerKind,
) =>
  invoke<void>('clear_container_name_override', {
    containerId: container_id,
    kind,
  });

/** Bind (or, with `color_label_id = null`, unbind) a container's color to
 *  a color-label (DESIGN §6.5/§8.2). Local calendars/lists store it on
 *  the synced row; external containers via a host-local override. */
export const setContainerColorLabel = (
  container_id: string,
  kind: ContainerKind,
  color_label_id: string | null,
) =>
  hostCall('set_container_color_label', {
    container_id,
    kind,
    color_label_id,
  });

/** Set / clear a section's color label. Routes host-side: local sections
 *  store the binding on their (synced) row; external sections (Todoist /
 *  Vikunja) store a local color override. `list_id` routes the call. */
export const setSectionColor = (
  section_id: string,
  list_id: string,
  color_label_id: string | null,
) =>
  hostCall('set_section_color', {
    section_id,
    list_id,
    color_label_id,
  });

/** Set / clear the host-local color override for an EXTERNAL event whose
 *  calendar can't store a per-event color (iCloud etc.). No-op for local
 *  events (those keep their color on the row via `update_event`). The
 *  `event_id` is the event's own, a changed occurrence's too. */
export const setEventColor = (
  event_id: string,
  calendar_id: string,
  color_label_id: string | null,
) =>
  hostCall('set_event_color', {
    event_id,
    calendar_id,
    color_label_id,
  });

/** Canonical rename entry point. The backend tries to push the new
 *  name to the source server (CalDAV PROPPATCH, local SQLite UPDATE,
 *  future Google PATCH) and falls back to a local override only when
 *  the adapter doesn't support remote rename. */
export const renameContainer = (
  container_id: string,
  kind: ContainerKind,
  name: string,
) =>
  hostCall('rename_container', {
    container_id,
    kind,
    name,
  });

// ── User preferences (key/value) ─────────────────────────────────────────

/** Read a stored user-pref value. Returns `null` when the key has
 *  never been set — the caller picks a default. Values are opaque
 *  strings; serialise JSON when you need structure. */
export const getUserPref = (key: string) =>
  hostCall('get_user_pref', { key });

/** Upsert a user-pref value. */
export const setUserPref = (key: string, value: string) =>
  hostCall('set_user_pref', { key, value });

/** Drop the stored value (no-op when nothing was set). */
export const deleteUserPref = (key: string) =>
  hostCall('delete_user_pref', { key });

// ── Autostart (launch at OS login, §17.4) ─────────────────────────────

/** Whether Aperio is registered to launch at OS login. The OS registration is
 *  the source of truth; the General settings toggle reflects this value. */
export const autostartIsEnabled = () =>
  invoke<boolean>('autostart_is_enabled');

/** Enable or disable launch-at-login. */
export const autostartSet = (enabled: boolean) =>
  invoke<void>('autostart_set', { enabled });

// ── OS notifications ───────────────────────────────────────────────────

/** Show an OS notification with the system sound (the day-start review,
 *  sync conflicts; reminders are sent by the backend itself). `tap` is what a
 *  click on it opens (`DAY_START_TAP_DATA`); without one a click only shows
 *  the window. */
export const notifySystem = (title: string, body: string, tap?: TapData) =>
  invoke<void>('notify_system', { title, body, tap: tap ?? null });

/** Raised by the backend when a reminder's notification was clicked
 *  (TODO A5, backend `toast`); the page then takes the tap. */
export const REMINDER_TAP_EVENT = 'reminder-tap';

/** What the last click on a reminder's notification asked to open, once:
 *  `reminderTapOf` reads it. A reload of the page gets nothing again. */
export const takeReminderTap = () => invoke<unknown>('take_reminder_tap');

/** Where the Start menu shortcut stands that Windows needs before it shows
 *  Aperio's notifications (backend `notification_shortcut`). `needs_set_up`
 *  is the backend's rule: Windows hides the notifications now, and setting
 *  up would bring them. */
export type NotificationShortcutStatus =
  | {
      kind: 'unsupported' | 'dev_build' | 'not_set_up' | 'foreign' | 'set_up';
      needs_set_up: boolean;
    }
  | { kind: 'points_elsewhere'; target: string; needs_set_up: boolean };

export const notificationShortcutStatus = () =>
  invoke<NotificationShortcutStatus>('notification_shortcut_status');

/** Create the shortcut, or point it at this copy. */
export const notificationShortcutCreate = () =>
  invoke<NotificationShortcutStatus>('notification_shortcut_create');

/** Remove Aperio's shortcut (`conflict` for one Aperio did not make). */
export const notificationShortcutRemove = () =>
  invoke<NotificationShortcutStatus>('notification_shortcut_remove');

/** Raised by the backend when a reminder fired while Windows would hide it. */
export const NOTIFICATION_SHORTCUT_HINT_EVENT = 'notification-shortcut-hint';

/** Whether that hint waits (it may have been raised before the page listened). */
export const notificationShortcutHintPending = () =>
  invoke<boolean>('notification_shortcut_hint_pending');

/** The hint is on screen: not again in this app start. */
export const notificationShortcutHintShown = () =>
  invoke<void>('notification_shortcut_hint_shown');

// ── System tray (close/minimize to tray) ──────────────────────────────

/** Whether the platform/desktop exposes a system tray. The General
 *  settings panel uses this to enable/disable the tray toggles. */
export const trayAvailable = () => invoke<boolean>('tray_available');

/** Close the window — hides to the tray when `window.closeToTray` is on
 *  and a tray exists, otherwise quits. Called by the title-bar X. */
export const requestWindowClose = () =>
  invoke<void>('request_window_close');

/** Whether the window can ask before Aperio quits with changes still to send:
 *  while it can, the `quit-question` event holds the quitting back. */
export const quitQuestionReady = (ready: boolean) =>
  invoke<void>('quit_question_ready', { ready });

/** Quit now, whatever still waits. */
export const quitApp = () => invoke<void>('quit_app');

/** Minimize the window — hides to the tray when `window.minimizeToTray` is
 *  on and a tray exists, otherwise minimizes normally. Called by the
 *  title-bar minimize button. */
export const requestWindowMinimize = () =>
  invoke<void>('request_window_minimize');

/** Push localized labels onto the tray menu items. The frontend calls this
 *  once i18n is ready and on every language change so the tray menu follows
 *  the app language. No-op on platforms without a tray. */
export const setTrayLabels = (show: string, quit: string) =>
  invoke<void>('set_tray_labels', { show, quit });

// ── Custom notification sounds (§14.4) ────────────────────────────────────

/** Import a user-chosen audio file into the content-addressed store and
 *  return its hash + extension. Enforces the ≤5 MB / allowed-format
 *  limits backend-side. */
export const importSound = (path: string) =>
  hostCall('import_sound', { path });

/** List every custom sound currently in the store. */
export const listCustomSounds = () =>
  hostCall('list_custom_sounds');

/** Play a sound once (the SoundPicker's "Test" button). Only `custom`
 *  sources produce audio; system/silent are no-ops. */
export const previewSound = (config: SoundConfig) =>
  invoke<void>('preview_sound', { config });

/** Delete a custom sound from the store by hash (idempotent). */
export const deleteCustomSound = (sha256: string) =>
  hostCall('delete_custom_sound', { sha256 });

/**
 * Wake the reminder scheduler so it re-scans on the next tick AND
 * drop its external-trigger cache so the next scan re-fans out to
 * every adapter. The frontend calls this after editing things the
 * scheduler reads but doesn't watch directly — most notably the
 * per-calendar "Standard-Hinweise" in Settings → Kalender. Without
 * it, a freshly added default reminder doesn't reach the firing
 * loop until the cache TTL (~5 min) expires.
 *
 * Cheap on the wire: no payload, the scheduler's `Notify` coalesces
 * repeat calls, so it's safe to invoke per-change rather than
 * trying to batch.
 */
export const invalidateReminders = () =>
  invoke<void>('invalidate_reminders');

/**
 * Push the set of HIDDEN (sidebar-unchecked) calendar ids to the reminder
 * scheduler so event reminders on those calendars are suppressed — hiding a
 * calendar silences its reminders too. The visibility lives in localStorage
 * (frontend-only), so the Rust scheduler can't read it; this bridges it. Called
 * on startup + whenever the sidebar selection changes.
 */
export const setReminderHiddenCalendars = (hiddenCalendarIds: string[]) =>
  invoke<void>('set_reminder_hidden_calendars', { hiddenCalendarIds });

/** Push the notification wording to the reminder scheduler. The host fires
 *  reminders from Rust, with the window closed if need be, and has no i18n —
 *  so the words come from here, like the tray's labels. */
export const setReminderLabels = (labels: {
  allDay: string;
  allDayRange: string;
  dayMonth: string;
  months: string[];
}) => invoke<void>('set_reminder_labels', labels);

// ── Native context menu ──────────────────────────────────────────────────

/** One entry in the native context menu. The shape supports four
 *  kinds:
 *
 *    - `text` (default): a plain action row. `id` round-trips through
 *      the OS menu API and identifies what the user picked.
 *    - `check`: a row whose check-mark state is driven by `checked`.
 *      Win32 / NSMenu / GTK draw their own glyph.
 *    - `submenu`: a nested menu with its own `items` array. `label`
 *      is the visible parent text; `id` is unused (the submenu
 *      header itself is never "selected").
 *    - `separator`: a horizontal divider — no id, no label, never
 *      selected.
 *
 *  Backward compat: omitting `kind` is treated as `text`. */
export type ContextMenuItemRequest =
  | { kind?: 'text'; id: string; label: string }
  | { kind: 'check'; id: string; label: string; checked: boolean }
  | { kind: 'submenu'; label: string; items: ContextMenuItemRequest[] }
  | { kind: 'separator' };

/** Show a native OS context menu (Win32 / NSMenu / GTK) anchored
 *  either at the cursor (omit `position`) or at the given
 *  window-logical coordinates. Returns the chosen item's id, or
 *  `null` when the user dismissed without selecting.
 *
 *  Frontend keyboard triggers should pass a position so the menu
 *  appears near the focused row rather than at a stale cursor
 *  location; right-click triggers should omit it and let the OS
 *  pick the cursor. */
export const showContextMenu = (
  items: ContextMenuItemRequest[],
  position?: { x: number; y: number },
) =>
  invoke<string | null>('show_context_menu', {
    request: { items, position: position ?? null },
  });

// ── Contacts (DESIGN.md §10) ────────────────────────────────────────────

export const listContactLists = () =>
  hostCall('list_contact_lists');

export const createContactList = (request: HostCalls['create_contact_list']['arguments']) =>
  hostCall('create_contact_list', request);

export const deleteContactList = (id: string) =>
  hostCall('delete_contact_list', { id });

export const renameContactList = (id: string, newName: string) =>
  hostCall('rename_container', {
    container_id: id,
    kind: 'contact_list',
    name: newName,
  });

export const getContacts = (listId: string) =>
  hostCall('get_contacts', { list_id: listId });

/** Cross-account contacts search. Hits up to 50 rows per source;
 *  the local adapter caps internally, external adapters do
 *  whatever they do. Empty / whitespace queries return an empty
 *  array without a round-trip cost on the local side. */
export const searchContacts = (query: string) =>
  hostCall('search_contacts', { query });

export const createContact = (request: HostCalls['create_contact']['arguments']) =>
  hostCall('create_contact', request);

/** Save an edited contact. `before` is the contact as the editor opened it:
 *  where somebody else changed it since, the edit goes over what stands there
 *  now, unless both changed the same thing. The contact as it is shown from here
 *  on: where its provider cannot take the edit now, it waits, and `pending` says
 *  so.
 *
 *  In another address book than `before` it is moved there: `original_left_in` says where
 *  its original is still in the old one.
 *
 *  `photo` is what the save makes of its photo (`to: null` takes it away). It goes
 *  along only with a contact that is still to be created after the save
 *  (`isToBeCreated`) or that was moved; of any other, `setContactPhoto` writes it
 *  afterwards. */
export const updateContact = (
  contact: Contact,
  before: Contact,
  photo: { to: ContactPhoto | null } | null = null,
) => hostCall('update_contact', { contact, before, photo });

/** What the address book `listId` has no place for of `contact`. */
export const contactLosses = (contact: Contact, before: Contact) =>
  hostCall('contact_losses', { contact, before });

/** Delete a contact. `listId` is an optional routing hint — the
 *  backend uses it to find the owning account without walking
 *  every contact list. Frontend callers always know the list
 *  (they just rendered the row), so always pass it. The contact as it is shown
 *  until then where the deletion waits; `null` where it is gone. */
export const deleteContact = (id: string, listId?: string) =>
  hostCall('delete_contact', {
    id,
    list_id: listId,
  });

/** Pull the avatar bytes for a contact. Returns `null` when the
 *  contact has no photo — the dialog renders the initials
 *  placeholder in that case. */
export const getContactPhoto = (id: string, listId?: string) =>
  hostCall('get_contact_photo', {
    id,
    list_id: listId,
  });

/** Upload (or replace) the contact's avatar. The bytes travel
 *  base64-encoded inside `photo.data`; on the wire the Rust side
 *  custom-serdes them into `Vec<u8>`. */
export const setContactPhoto = (
  id: string,
  photo: ContactPhoto,
  listId?: string,
) =>
  hostCall('set_contact_photo', {
    id,
    list_id: listId,
    photo,
  });

/** Clear the avatar without touching any other field. Idempotent
 *  — calling it on a contact without a photo succeeds silently. */
export const deleteContactPhoto = (id: string, listId?: string) =>
  hostCall('delete_contact_photo', {
    id,
    list_id: listId,
  });

// ── Contact sync (DESIGN.md §10.5) ──────────────────────────

/** "Sync now": a contacts-only pass of the external-data refresh.
 *  `includeReadOnly` is an explicit per-call override: `true`
 *  always pulls the heavy read-only sentinel lists (GAL, Suggested
 *  People, Other Contacts, Workspace Directory), `false` always
 *  skips them, `undefined` (the default) reads the user's persisted
 *  `contacts.includeReadOnlyOnSync` pref so manual and periodic
 *  passes share the same behaviour. Resolves `false` when the pass
 *  waits behind a running one; `contacts-synced` follows either
 *  way. */
export const syncContactsNow = (includeReadOnly?: boolean) =>
  hostCall('sync_contacts_now', {
    include_read_only: includeReadOnly,
  });

/** Persist the "also pull read-only directories" toggle from
 *  Settings → Kontakte. Backend writes
 *  `user_prefs.contacts.includeReadOnlyOnSync`; the scheduler
 *  re-reads on every tick so the new value applies on the next
 *  pass. */
export const setContactsIncludeReadOnlyOnSync = (enabled: boolean) =>
  hostCall('set_contacts_include_read_only_on_sync', { enabled });

export const getContactsSyncStatus = () =>
  hostCall('get_contacts_sync_status');

/** Delete what this device stores of the external address books, but
 *  for a contact with a change that has not arrived, and reset "last
 *  synced" to never. Backs the "Cache leeren" button in Settings →
 *  Kontakte (DESIGN.md §10.6). Answers of how many accounts contacts
 *  were deleted. The books on this device stay. */
export const clearContactsCache = () =>
  hostCall('clear_contacts_cache');

// ── External snapshot cache (CACHE-3) ─────────────────────────────────

/** Status of the background external-cache refresher, generated from
 *  host-core (`cache::CacheRefreshStatus`). `outcome` rides only the status
 *  that ends a run of passes: the accounts left not current, for the
 *  sentence that ends it. */
export type { CacheRefreshStatus } from '@aperio/shared';
import type { CacheRefreshStatus } from '@aperio/shared';

/** Kick an immediate background warm pass (manual "refresh now").
 *  Returns as soon as the pass is queued. */
export const refreshExternalCache = () =>
  hostCall('refresh_external_cache');

/** {@link refreshExternalCache} after a change of one account: forced for that
 *  account only, an automatic round for the others (decision 271). */
export const refreshAccountCache = (accountId: string) =>
  hostCall('refresh_account_cache', { account_id: accountId });

/** Current refresher status — seeds the toolbar indicator on mount. */
export const getCacheRefreshStatus = () =>
  hostCall('get_cache_refresh_status');

/** Every account's currently-failing containers (the silent-staleness
 *  warning surface). Empty when all refreshes are healthy. */
export const getRefreshErrors = () =>
  hostCall('get_refresh_errors');

/** Force a FULL cold re-sync of one external account: clear its delta tokens +
 *  cached window across every container, then kick a warm pass so each
 *  re-bootstraps from the provider. Cached rows stay as an offline fallback
 *  until replaced; credentials are untouched. The recovery action for a "stuck"
 *  external cache (a bootstrap that cached an incomplete set as complete). */
export const resetAccountSync = (accountId: string) =>
  hostCall('reset_account_sync', { account_id: accountId });

// ── Cross-device sync (DESIGN.md §19) ───────────────────

export const syncDeviceName = () => hostCall('sync_device_name');

/** Rename this device; a blank name clears it. Reaches the other devices on
 *  the next sync round — the heartbeat notices the difference and pushes. */
export const setSyncDeviceName = (name: string) =>
  hostCall('set_sync_device_name', { name });

/** Every device registered on the dataset this one syncs through. Rejects with
 *  `not_configured` when this device syncs nowhere. */
export const listSyncDevices = () =>
  hostCall('list_sync_devices');

/** Drop a device's registry entry.
 *
 *  Not a revocation: it removes the claim that the device is still
 *  participating, and one that still runs re-registers on its next round. It
 *  leaves the device's log files alone — the compactor collects those once the
 *  snapshot covers them. Refuses this device's own id. */
export const forgetSyncDevice = (deviceId: string) =>
  hostCall('forget_sync_device', { device_id: deviceId });

// ── Steady-state sync commands ──

export const getSyncStatus = () =>
  hostCall('get_sync_status');

export const getSyncAdapterSummary = () =>
  hostCall('get_sync_adapter_summary');

export const syncNow = () =>
  hostCall('sync_now', { trigger: 'manual' });

/** Stop syncing on this device. A sync-only account goes with its
 *  credentials and its device-local half; the built-in store keeps its row
 *  and its folder, and an account that also holds calendars stays as it is.
 *  Data already on the target stays there, and so does the dataset's
 *  encryption key. */
export const disconnectSync = () => hostCall('disconnect_sync');

/** Point this device at an account it ALREADY has, and sync through it.
 *
 *  The sync settings' one verb. The account was added under Settings →
 *  Accounts (or arrived with a restored dataset), so nothing here carries a
 *  host, a path or a password — the row already holds them.
 *
 *  Probes the target and checks the dataset's compatibility + encryption
 *  before writing anything down, so a refusal leaves this device syncing
 *  exactly where it did. Rejects with a stable `code`:
 *
 *   - `host_key_not_trusted` — confirm the server's fingerprint first, via
 *     [`previewSyncAccountHostKey`] + [`trustSftpHostKey`].
 *   - `plugin_missing` — no loaded plugin serves this account's adapter.
 *   - `auth` — the credential is not in this device's keychain.
 *   - `encryption_required` — the target holds an encrypted dataset this
 *     device has no key for; joining it is the onboarding flow's job.
 *   - `encryption_key_mismatch` — this device holds a key from an earlier
 *     setup that does not open this dataset. Re-send with `passphrase` to
 *     replace it; without one, nothing is changed.
 *   - `decryption_failed` — a `passphrase` was sent and does not open the
 *     dataset either. */
export const selectSyncAccount = (accountId: string, passphrase?: string) =>
  hostCall('select_sync_account', { account_id: accountId, passphrase });

/** What is on the target an account reaches, before it is chosen as the sync
 *  target (`preview_sync_account`): empty, or a dataset with its snapshot
 *  time and devices. Writes nothing; refuses as `selectSyncAccount` would. */
export const previewSyncAccount = (accountId: string) =>
  hostCall('preview_sync_account', { account_id: accountId });

/** Set the one refresh interval (in minutes; "Aktualisierungs-Intervall",
 *  Einstellungen → Allgemein): sync, external data, contacts and reminders,
 *  with or without a sync target. The backend clamps to 1..=1440 and returns
 *  the value actually persisted. */
export const setSyncInterval = (minutes: number) =>
  invoke<number>('set_sync_interval', { minutes });

/** Manual override for the auto-trigger compaction. The auto path
 *  fires inside `syncNow` whenever the §19.10 thresholds breach. */
export const compactNow = () =>
  hostCall('compact_now');

// ── Onboarding flow (§19.11) ──

/** Whether this is a FRESH instance that should be offered the first-launch
 *  wizard: no external account, no sync target configured, and an empty local
 *  store. DATA-based (not a stored flag), so an established install is never
 *  prompted; the frontend pairs it with a device-local "already shown" marker. */
export const isFreshInstance = () => invoke<boolean>('is_fresh_instance');

// The three onboarding calls, asked with an adapter kind and the values the
// shared schema form produced. What joining and starting fresh leave behind on
// success is an account row and this device's pointer at it, so a device
// onboarded through the wizard looks afterwards exactly like one set up later
// in the settings.

/** Probe a remote without committing anything: returns `{kind: 'empty'}` for a
 *  fresh remote or `{kind: 'existing', ...}` with the device list + snapshot
 *  metadata. Rejects with `host_key_not_trusted` for a target whose fingerprint
 *  this device has not confirmed — answer it with [`previewSftpHostKey`] +
 *  [`trustSftpHostKey`] and try again. */
export const previewSyncTargetValues = (
  kind: string,
  values: Record<string, string | boolean>,
) => hostCall('preview_sync_target_values', { kind, values });

/** "Datensatz übernehmen" — pull every remote log (and snapshot if
 *  present), apply locally, register this device in meta.json,
 *  configure the orchestrator. Pass `passphrase` when the preview
 *  shows `e2e_enabled = true`; the backend derives the AES key
 *  via Argon2id and stores it in the OS keychain. */
export const acceptRemoteDatasetValues = (
  kind: string,
  values: Record<string, string | boolean>,
  deviceName: string | null,
  passphrase: string | null = null,
) =>
  hostCall('accept_remote_dataset_values', {
    kind,
    values,
    device_name: deviceName,
    passphrase,
  });

/** "Neu beginnen" — start a fresh dataset naming only this device.
 *  The wizard calls it only after the preview found an empty target;
 *  on one that holds a dataset it would delete that dataset's logs.
 *  Pass `passphrase` to enable E2E
 *  encryption on the fresh dataset; the backend mints fresh KDF
 *  params + stores the derived key in the OS keychain. */
export const adoptLocalDatasetValues = (
  kind: string,
  values: Record<string, string | boolean>,
  deviceName: string | null,
  passphrase: string | null = null,
) =>
  hostCall('adopt_local_dataset_values', {
    kind,
    values,
    device_name: deviceName,
    passphrase,
  });

/** §19.7 — rotate the dataset's E2E passphrase. Verifies the
 *  old passphrase via the wrap (or, on legacy v1 datasets, the
 *  direct-derived key), then rewraps the long-term data key
 *  under a new KEK + fresh salt. The blob ciphertext on the
 *  remote stays untouched, so other devices keep syncing
 *  without interruption — they only need the new passphrase
 *  when they re-onboard. Errors collapse to `auth` on a wrong
 *  current passphrase and `not_configured` when E2E isn't on.
 */
export const changeSyncPassphrase = (
  oldPassphrase: string,
  newPassphrase: string,
) =>
  hostCall('change_sync_passphrase', {
    old_passphrase: oldPassphrase,
    new_passphrase: newPassphrase,
  });

/** §19.7 — turn off end-to-end encryption on the dataset. In
 *  place: re-uploads every log and the snapshot as plaintext via
 *  the bare adapter, then flips meta.json to e2e_enabled=false.
 *  Verifies the current passphrase first so an accidental click
 *  can't strip encryption. **Other devices need to re-onboard
 *  after this completes** — their keychain still holds the old
 *  DEK and they'll fail to decode the new plaintext. The UI
 *  gates this behind an explicit confirmation. */
export const disableSyncEncryption = (currentPassphrase: string) =>
  hostCall('disable_sync_encryption', {
    current_passphrase: currentPassphrase,
  });

/** §19.7 — turn on end-to-end encryption for an existing,
 *  previously-unencrypted dataset. Mirror image of
 *  `disableSyncEncryption`: fetches every log + snapshot via
 *  the plain adapter, pushes them back via an encrypting
 *  wrapper, then flips meta.json to `e2e_enabled = true`. The
 *  passphrase becomes the dataset's KEK; other devices on the
 *  same dataset need to re-onboard with it after this
 *  completes. Maps to `conflict` if the dataset is already
 *  encrypted (race against another device). */
export const enableSyncEncryption = (newPassphrase: string) =>
  hostCall('enable_sync_encryption', {
    new_passphrase: newPassphrase,
  });

/** §19.7 — adopt encryption that was activated on another
 *  device. Pure unlock: derives the DEK from the passphrase +
 *  meta's e2e_params, stashes it locally, swaps the in-memory
 *  adapter over to the encrypting wrapper. Triggered from the
 *  cross-device banner that appears when sync_now fails with
 *  `encryption_required` on a previously-unencrypted dataset.
 *  Returns `auth` on a wrong passphrase. */
export const adoptRemoteEncryption = (passphrase: string) =>
  hostCall('adopt_remote_encryption', {
    passphrase,
  });

/** §19.10 stale-device resume. Called from the resume dialog
 *  when the user clicks Fortfahren. Re-pulls the current
 *  snapshot, applies it locally, replays post-snapshot logs,
 *  clears the device's `stale` flag. Returns an OnboardingReport
 *  shape so the dialog can show "12 events applied". */
export const resumeStaleDevice = () =>
  hostCall('resume_stale_device');

// ── Conflict resolution (§19.3) ──

export const listSyncConflicts = () =>
  hostCall('list_sync_conflicts');

export const getSyncConflictsCount = () =>
  hostCall('get_sync_conflicts_count');

export const resolveSyncConflict = (
  id: number,
  choice: ResolutionChoice,
) => hostCall('resolve_sync_conflict', { id, choice });

// ── Sync protocol (§19.9 detailed history) ──

/** Read recent sync rounds from the protocol table, newest first.
 *  `limit` caps the returned set; values above the backend's
 *  retention ceiling (200 rows) are silently clamped. */
export const listSyncLogEntries = (limit?: number) =>
  hostCall('list_sync_log_entries', {
    limit,
  });

/** Drop every row from the protocol table. */
export const clearSyncLog = () => hostCall('clear_sync_log');

// ── Diagnostics log (Settings → Protokolle) ──

/** Log levels the diagnostics filter accepts, least → most verbose. */
export type LogLevel = 'error' | 'warn' | 'info' | 'debug' | 'trace';

/** The persisted diagnostics log level (device-local). */
export const getLogLevel = () => hostCall('get_log_level');

/** Change the live verbosity and persist it. */
export const setLogLevel = (level: LogLevel) =>
  hostCall('set_log_level', { level });

/** Tail of the newest log file for the in-app viewer. */
export const getRecentLogs = (lines?: number) =>
  hostCall('get_recent_logs', { lines });

/** The full (optionally redacted) log bundle as a string — for clipboard. */
export const collectLogs = (redact = true) =>
  hostCall('collect_logs', { redact });

/** Write the (optionally redacted) bundle to a user-chosen path. */
export const exportLogs = (destPath: string, redact = true) =>
  invoke<void>('export_logs', { destPath, redact });

/** Remove rotated log files (the active one is kept). */
export const clearLogs = () => hostCall('clear_logs');

/** The on-disk logs directory path, for display + copy. */
export const logsDirPath = () => invoke<string>('logs_dir_path');

// ── Feedback (host_core::feedback) ──

/** Whether this build can send feedback, and the system line that goes along. */
export const feedbackInfo = () => hostCall('feedback_info', { details: {} });

/** The redacted log text a message would carry, for the form to show. */
export const feedbackLogs = () => hostCall('feedback_logs');

/** What the send would refuse at once, without the network, or `null` when
 *  the draft can go. Asked before the "sending" dialog shows. */
export const feedbackCheck = (draft: FeedbackDraft) =>
  hostCall('feedback_check', { draft });

/** Send one message. Every ending is an outcome, never a thrown error. */
export const sendFeedback = (draft: FeedbackDraft) =>
  hostCall('send_feedback', { draft, details: {} });

// ── SFTP host-key trust dialog (§19.5) ──

/** Read the server's SHA256 host-key fingerprint without
 *  authenticating or pinning. Used by the SyncPanel before it
 *  configures an SFTP adapter so the user can verify the
 *  fingerprint on first use (or refuse a changed one). */
export const previewSftpHostKey = (host: string, port: number) =>
  hostCall('preview_sftp_host_key', { host_name: host, port });

/** The same probe for an account the user is about to sync through, when
 *  [`selectSyncAccount`] refused with `host_key_not_trusted`.
 *
 *  Takes an account id rather than a host and a port because the sync settings
 *  have neither: the row holds them, and WHICH of its fields they are is the
 *  adapter's own `host_key_pin` declaration. Rejects with `invalid_input` for
 *  an account whose protocol does not pin host keys.
 *
 *  Accepting commits through the same [`trustSftpHostKey`] as the connect
 *  form — one pin store, keyed by `host:port`, so a fingerprint confirmed on
 *  either path is confirmed for both. */
export const previewSyncAccountHostKey = (accountId: string) =>
  hostCall('preview_sync_account_host_key', { account_id: accountId });

/** What this device has confirmed about an account's server, WITHOUT touching
 *  the network.
 *
 *  The probe above asks what the server is presenting now; this asks what the
 *  user already decided. That is what a screen offering to REVOKE the decision
 *  needs — asking the network for it would mean the trust cannot be withdrawn
 *  while the server is unreachable, which is exactly when withdrawing it
 *  matters.
 *
 *  `null` when the account's adapter pins no host keys. A `host_port` of `null`
 *  inside a value means the row does not say which server — a different thing,
 *  with a different repair. */
export const syncAccountHostKeyPin = (accountId: string) =>
  hostCall('sync_account_host_key_pin', { account_id: accountId });

/** Pin a host-key fingerprint after the user has confirmed it
 *  in the trust dialog. Overwrites any prior pin for the same
 *  `host:port`, which is how the "key changed; accept new"
 *  flow commits its decision. */
export const trustSftpHostKey = (hostPort: string, fingerprint: string) =>
  hostCall('trust_sftp_host_key', { host_port: hostPort, fingerprint });

/** Drop the pinned fingerprint for a host_port. Used by the
 *  SyncPanel's "Pin vergessen" button — when the user knows the
 *  server's key was rotated, they clear the old pin so the next
 *  connect goes through the first-use trust dialog instead of
 *  firing the mismatch warning. */
export const forgetSftpHostKey = (hostPort: string) =>
  hostCall('forget_sftp_host_key', { host_port: hostPort });

// ── Plugins (§20.10) ──────────────────────────────────────────────

/** Snapshot of every plugin currently loaded into the host's
 *  PluginManager. The Settings → Plugins panel calls this to
 *  render the list. Sorted by id on the backend so re-fetches
 *  produce a stable order. */
export const listPlugins = () => invoke<PluginInfo[]>('list_plugins');

export interface SetPluginEnabledRequest {
  plugin_id: string;
  enabled: boolean;
}

/** Flip a plugin's enabled flag. Persists the new state in
 *  user_prefs + re-syncs the AdapterRegistry (accounts whose
 *  adapter_kind maps to the affected plugin get
 *  unregistered/re-registered in the same gesture). */
export const setPluginEnabled = (request: SetPluginEnabledRequest) =>
  invoke<void>('set_plugin_enabled', { request });

export interface InspectPluginArchiveRequest {
  archive_path: string;
}

/** Preview a `.aperio` archive's manifest without writing
 *  anything to disk. The install dialog uses this to render
 *  the unsigned-warning confirmation. */
export const inspectPluginArchive = (request: InspectPluginArchiveRequest) =>
  invoke<PluginArchivePreview>('inspect_plugin_archive', { request });

export interface InstallPluginArchiveRequest {
  archive_path: string;
}

/** Extract + load a `.aperio` archive. Returns the populated
 *  PluginInfo so the panel can splice it straight into the
 *  list. May return `restart_required` when the plugin id
 *  was already loaded (in-place upgrades need a restart for
 *  v1). */
export const installPluginArchive = (request: InstallPluginArchiveRequest) =>
  invoke<PluginInfo>('install_plugin_archive', { request });

export interface UninstallPluginRequest {
  plugin_id: string;
}

/** Drop a community plugin: drain in-flight calls, unload,
 *  scrub plugins/user/<id>/, clear the disabled flag.
 *  Refuses bundled plugins (`unsupported`) and the active
 *  sync plugin (`active_sync_conflict`). */
export const uninstallPlugin = (request: UninstallPluginRequest) =>
  invoke<void>('uninstall_plugin', { request });

/** Plugins other devices have announced via the cross-device
 *  Event Log (§20.8) but THIS device doesn't have installed
 *  locally. Used to render the "Plugin benötigt" section in
 *  the Settings → Plugins panel. */
export const listRemotePlugins = () =>
  invoke<RemotePluginAnnouncement[]>('list_remote_plugins');

/** Plugin directories the host's PluginManager refused to
 *  load at startup (ABI mismatch, malformed manifest,
 *  dlopen failure, …). Drives the "Konnten nicht geladen
 *  werden"-section of the Settings → Plugins panel. */
export const listFailedPlugins = () =>
  invoke<FailedPluginInfo[]>('list_failed_plugins');

/** The tzdata release the host's zones were built from (decision 104a). */
export const hostTzdataVersion = () => invoke<string>('tzdata_version');
