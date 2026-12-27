import { NativeModule, requireNativeModule } from 'expo';

import { AppVersion, ParsedAttendee, PendingLeft } from './CalFfi.types';

/** Native→JS events the module emits (the external-cache push). `payload` /
 *  `status` are JSON strings (a `CacheUpdatedPayload` / `CacheRefreshStatus`). */
export type CalFfiModuleEvents = {
  onCacheUpdated: (event: { payload: string }) => void;
  onCacheRefreshStatus: (event: { status: string }) => void;
  /** A contact-sync pass finished; `payload` is a `ContactsSyncedPayload` JSON. */
  onContactsSynced: (event: { payload: string }) => void;
  /** The list of the pending changes changed; it is read again. */
  onPendingChanges: () => void;
};

declare class CalFfiModule extends NativeModule<CalFfiModuleEvents> {
  /**
   * Parse an attendee entry (`"Name <email>"` or a bare address) by calling
   * the shared Rust `cal-core` parser through UniFFI. Synchronous.
   */
  parseAttendee(entry: string): ParsedAttendee;

  /** Compare two NAMES — case- and accent-insensitive. Synchronous: safe
   *  inside an `Array.sort` comparator. See `cal_core::compare_names`. */
  compareNames(a: string, b: string, languageTag: string): number;

  /** Compare two TITLES — digit runs by value, case separates. Synchronous.
   *  See `cal_core::compare_titles`. */
  compareTitles(a: string, b: string, languageTag: string): number;

  /** Sort rank of a priority under a scale; 0 sorts first. Synchronous: safe
   *  inside an `Array.sort` comparator. See `cal_core::priority_rank`. */
  priorityRank(priority: string, scale: string): number;

  /** Whether a priority is the TOP one. See
   *  `cal_core::TaskPriority::is_important`. */
  isImportantPriority(priority: string): boolean;

  /** What "important" clears to; `''` means the task carried nothing before.
   *  See `cal_core::normal_priority`. */
  normalPriority(previous: string): string;

  /** Find the online meeting in an event. `sourcesJson` in, a `ConferenceLink`
   *  as JSON or the string `"null"` out. Synchronous. See
   *  `cal_core::conferencing::detect_conference_json`. */
  detectConference(sourcesJson: string): string;

  /** Copies worth offering among one day's rows. `{events[], groups[],
   *  declines[]}` in, a `[{first, second}]` array of POSITIONS in `events`
   *  out. Synchronous — the caller asks during a render. See
   *  `cal_core::group_suggestion`. */
  findGroupSuggestions(inputJson: string): string;

  /** The row that most looks like a copy of an anchor. `{anchor,
   *  candidates[]}` in, the position in `candidates` or `"null"` out.
   *  Synchronous. */
  suggestGroupMate(inputJson: string): string;

  /** Which rows of a window survive the meeting-duplicate filter. The whole
   *  window in, the positions that stay out. Synchronous — the caller asks
   *  during a render. See `cal_core::meeting_events`. */
  withoutDuplicateMeetings(eventsJson: string): string;

  /** The (meeting, appointment) pairs that should become groups. `{events[],
   *  groups[], declines[]}` in, `[{meeting, event, join_url}]` with positions
   *  out. Synchronous. See `cal_core::meeting_link_grouping`. */
  findMeetingLinkPairs(inputJson: string): string;

  /** Fold a join URL to what two spellings of the same link agree on. */
  normalizeJoinUrl(url: string): string;

  /** The zone a series repeats on: the stored name when it is a zone, `''`
   *  when on UTC. Synchronous. See `cal_core::series_clock`. */
  seriesClockZone(tzid: string): string;

  /** tzdata's spelling of the zone a name resolves to; `''` for a name tzdata
   *  does not know. Synchronous. See `cal_core::canonical_zone`. */
  canonicalZone(name: string): string;

  /** Which clock a series' rule is read on: `device-days` for an all-day
   *  series, `zone` for the zone it stores, `utc` otherwise. `''` for the tzid
   *  means none. Synchronous. See `cal_core::expansion_clock`. */
  expansionClock(allDay: boolean, tzid: string): string;

  /** The world zone list's names by position, as JSON. Synchronous. See
   *  `cal_core::zone_list`. */
  zoneLabels(): string;

  /** A search over the world zone list, as JSON. Synchronous. */
  zoneSearch(inputJson: string): string;

  /** Where a stored zone and the device's zone stand in the list, as JSON.
   *  Synchronous. */
  zoneChoice(inputJson: string): string;

  /** Every listed zone's offsets and the list's order, as JSON. Synchronous. */
  zoneOffsets(inputJson: string): string;

  /** The world zone list as groups of zones with the same rules from today on
   *  (decision 118a), the rows above it and every zone's marks, as JSON.
   *  Synchronous. */
  zoneGroups(inputJson: string): string;

  /** Fold each group's members into a single row. `{events[], groups[]}` in,
   *  one row per surviving slot out. Synchronous. See
   *  `cal_core::event_group_fold`. */
  collapseEventGroups(inputJson: string): string;

  /** What carrying an edit to a group's other copies would do. Synchronous —
   *  the editor asks before it offers the question. */
  planCarry(inputJson: string): string;

  /** The fields of the row a carried OCCURRENCE edit creates, or `"null"` when
   *  the instant cannot be read. */
  occurrenceCarryFields(inputJson: string): string;

  /** The fields of the row a carried "this and all following" edit creates, or
   *  `"null"` when the cut point cannot be read. */
  futureCarryFields(inputJson: string): string;

  /** The carried fields laid over a member's own current values. */
  carryOntoFields(inputJson: string): string;

  /** The task view's rows: which group each task lands in, in which order,
   *  under which header, at what depth. Asked while rendering, so synchronous. */
  groupTasks(inputJson: string): string;

  /** The tasks a calendar day shows, with what each chip carries. Asked inside `useMemo`, so synchronous. */
  tasksOnDays(inputJson: string): string;
  /** The two calendar weeks the backlog rail splits its deadlines into. */
  backlogWeeks(inputJson: string): string;
  /** Deadline-carrying items by week, as positions. */
  splitDeadlinesByWeek(inputJson: string): string;

  /** Every i18n key of the task vocabulary, as one table: read once at
   *  install, never asked per chip. */
  taskI18nKeys(): string;

  /** How far every parent's subtasks are, for a whole task list at once. */
  subtaskProgress(inputJson: string): string;

  /** The occurrences of recurring scheduled tasks inside a window: which
   *  input task, on which day, real or projected. */
  expandTaskOccurrences(inputJson: string): string;

  /** The next occurrence of a repeating task after a day, or null. */
  nextTaskOccurrence(inputJson: string): string;

  /** What "move to this day" can be on a source that owns the date. */
  occurrenceMoveTarget(inputJson: string): string;

  /** How many people a list can hold on one task. */
  taskAssignmentMode(inputJson: string): string;

  /** Which of the given assignees a list can hold: positions. */
  clampAssignees(inputJson: string): string;

  /** What a description's signature block says, or null. */
  signatureIn(inputJson: string): string;

  /** The description without its signature block. */
  stripSignature(inputJson: string): string;

  /** The description with a body as its signature block. */
  applySignature(inputJson: string): string;

  /** One question to the day-start rules, and its answer. */
  dayStart(inputJson: string): string;

  /** One question to the task-settings rules, and its answer. */
  taskSettings(inputJson: string): string;

  /** Shifting a recurring series by whole days: the rule a whole-series move
   *  writes, or why it cannot move. */
  seriesShift(inputJson: string): string;

  /** The deleted occurrences a series keeps when "this and all following"
   *  writes it from the cut on: by their place, or by their day. */
  tailExceptions(inputJson: string): string;

  /** A repeat rule in words: the keys and values a sentence is built from,
   *  or why the rule has no sentence. */
  recurrenceSummary(inputJson: string): string;

  /** The calendar week each day is shown in, with its ISO number: one
   *  question for many days. */
  calendarWeeks(inputJson: string): string;

  /** A question about a series' clock as JSON (`wallOf`, `instantOf`,
   *  `untilOn`), its answer as JSON, `null` for text that names no instant,
   *  date or time (`cal_core::wall_clock`). Synchronous. */
  wallClock(questionJson: string): string;

  /** Changing the clock a series repeats on, as JSON: whether the editors
   *  ask which days to keep, and both answers; `null` for a start that names
   *  no instant (`cal_core::series_clock_change`). Synchronous. */
  seriesClockChange(questionJson: string): string;

  /** Where the changed occurrences (`RECURRENCE-ID`s) of a series moved onto
   *  a new clock now stand, as JSON: the slots that move, from and to; `null`
   *  for a start that names no instant (`cal_core::moved_slots`).
   *  Synchronous. */
  movedSlots(questionJson: string): string;

  /** What one copy of a series gets when the series' zone change is carried
   *  to it, as JSON: unchanged, the copy as written on its new clock, or
   *  refused with a reason (`cal_core::zone_carry`). Synchronous. */
  zoneCarry(questionJson: string): string;

  /** The zone part of an event's form, as JSON: how its edges open, what it
   *  shows, what a save writes and still asks, the device's default, a pick,
   *  a switch, keeping the series' zone, a row going into a calendar and the
   *  zones onto a copy; `null` where an instant is not RFC 3339 or a pick
   *  does not go through
   *  (`cal_core::event_zone_form`); `shared/eventZoneForm.ts` asks it.
   *  Synchronous. */
  eventZoneForm(questionJson: string): string;

  /** What a shell reads from an error a host handed it, as JSON: a
   *  `HandedError` in (its code, where Expo kept it, and its message behind
   *  Expo's words), a `ShellError` out (`cal_core::shell_error`);
   *  `shared/eventWriteError.ts` asks it. Synchronous. */
  shellErrorRead(handedJson: string): string;

  /** What the error a later call of a save met becomes when an earlier call
   *  of it landed, as JSON: an `AfterLandedQuestion` in, the `HandedError` a
   *  host would hand on out (`cal_core::shell_error::after_landed`).
   *  Synchronous. */
  shellAfterLanded(questionJson: string): string;

  /** The parts a repeat rule takes from a `YYYY-MM-DD` day, as JSON, or
   *  `null` for a key that names no day (`cal_core::day_parts`). Synchronous. */
  dayParts(dayKey: string): string;

  // ── Tasks / lists / sections (JSON bridge, sync-logged) ──
  // The full task / list / section domain crosses as a JSON string in the
  // `cal_core` serde shape — identical to the desktop's Tauri payloads. Backed
  // by the Rust `Host`, so every local mutation appends to the sync log and
  // round-trips between devices. The mobile api-client parses these into the
  // shared `@aperio/shared` types; the bridge stays a dumb passthrough so the
  // marshalling lives in one place. Each rejects with the store's typed error
  // message on failure.

  /** All task lists as a JSON `TaskList[]`. */
  taskListsJson(): Promise<string>;
  /** Create a top-level local list; returns the created `TaskList` as JSON. */
  createTaskListJson(name: string): Promise<string>;
  /** Set or clear a list's parent (`null` promotes to top level); returns the
   *  updated `TaskList` as JSON. */
  reparentTaskList(id: string, parentId: string | null): Promise<void>;
  /** Delete a list (its tasks cascade away). Rejects on unknown id. */
  deleteTaskList(id: string): Promise<void>;
  /** Tasks in a list as a JSON `Task[]`, ordered by date then creation time. */
  tasksJson(listId: string): Promise<string>;
  /** One task by id as JSON. Rejects (not found) when absent. */
  taskJson(id: string): Promise<string>;
  /** Create a task from a JSON `NewTask`; returns the created `Task` as JSON. With
   *  `mayWait` one its provider cannot take now comes back as it waits (`pending`).
   *  `askedJson` is who asks for it, and as what: a JSON `{ by, request }` (`Asked`). */
  createTaskJson(
    listId: string,
    newTaskJson: string,
    mayWait: boolean,
    askedJson: string,
  ): Promise<string>;
  /** Update a task from a JSON `Task`; returns the resulting `Task` as JSON.
   *  Completing a recurring task spawns its next instance (DESIGN §9.12).
   *  `beforeJson` is the `Task` as the screen showed it: what differs from it
   *  is what was edited. With `mayWait` a save the provider cannot take now is
   *  kept, and the task comes back with `pending`.
   *  `byJson` is who makes it, a JSON `SavedBy`: where that hears nothing of it,
   *  one that is turned away stays in the list of those. */
  updateTaskJson(
    taskJson: string,
    beforeJson: string,
    mayWait: boolean,
    byJson: string,
  ): Promise<string>;
  /** Delete a task, and have those above it follow. `deletionJson` is a JSON
   *  `TaskToDelete`, the answer a JSON `TaskDeleted`. */
  deleteTaskJson(deletionJson: string): Promise<string>;
  /** The subtasks a task of `listId` takes along when it moves, as a JSON
   *  `Task[]`: each after its parent, not one on its way out. */
  taskFamilyJson(taskId: string, listId: string): Promise<string>;
  /** Move a task with its subtasks to another list. `familyJson` is a JSON
   *  `FamilyMove`, the answer a JSON `FamilyThere`. Rejects only where the task
   *  itself did not move. */
  moveFamilyJson(familyJson: string): Promise<string>;
  /** Copy a task: into another list with its subtasks, or beside itself.
   *  `copyJson` is a JSON `TaskToCopy`, the answer a JSON `FamilyThere`. A copy
   *  its provider cannot take now is kept. */
  copyTaskJson(copyJson: string): Promise<string>;
  /** Change the status of a task and its family's with it. `changeJson` is a
   *  JSON `StatusChange`, the answer a JSON `StatusChanged`. Rejects only where
   *  none of it was written. */
  changeTaskStatusJson(changeJson: string): Promise<string>;
  /** Create a subtask, and have the tasks above it follow. `subtaskJson` is a
   *  JSON `SubtaskToCreate`, the answer a JSON `SubtaskCreated`. */
  createSubtaskJson(subtaskJson: string): Promise<string>;
  /** Save a task as its editor has it, with everything that goes along.
   *  `editJson` is a JSON `TaskEdit`, the answer a JSON `TaskSaved`. Rejects
   *  only where the task itself was not saved. */
  saveTaskJson(editJson: string): Promise<string>;
  /** Create a task as its editor has it, with the subtasks entered there.
   *  `newJson` is a JSON `TaskToCreate`, the answer a JSON `TaskSaved`. Rejects
   *  only where the task itself was not created. */
  createTaskWithSubtasksJson(newJson: string): Promise<string>;
  /** Sections of a list as a JSON `Section[]`. */
  sectionsJson(listId: string): Promise<string>;
  /** Create a section; returns the created `Section` as JSON. */
  createSectionJson(
    listId: string,
    name: string,
    position: number,
    colorLabel: string | null,
  ): Promise<string>;
  /** Update a section from a JSON `Section`; returns it as JSON. */
  updateSectionJson(sectionJson: string): Promise<string>;
  /** Delete a section; its tasks fall back to ungrouped (`section_id` → null).
   *  `listId` (the owning list) routes the delete — omit/null for a local list. */
  deleteSection(id: string, listId: string | null): Promise<void>;

  // ── Accounts (the full engine: external adapters + secrets) ──
  // Backed by the Rust `Host` (statically-embedded adapter plugins + the
  // keychain-bridged SecretStore). Same JSON-passthrough convention as the
  // task bridge; each rejects with the store's typed error message on failure.

  /** All persisted accounts as a JSON `Account[]` (the desktop wire shape). */
  accountsJson(lang: string | null): Promise<string>;
  /**
   * Create an account from a JSON request (`adapter_kind`, `display_name`,
   * `config_json`, optional `secret`); persists the row, stores the secret via
   * the platform keychain, and registers the adapter. Returns the created
   * `Account` as JSON. Rejects for OAuth kinds (a later phase) + on bad config.
   */
  createAccountJson(requestJson: string): Promise<string>;
  /** Probe an adapter that declares a schema, from the form's own values. */
  testAccountValuesJson(requestJson: string): Promise<void>;
  /** Run a declared connect-form action; resolves to the fills as JSON. */
  runAccountActionJson(requestJson: string): Promise<string>;
  /** Delete an account: unregister its adapter, clear its secrets, drop the
   *  row. Rejects when deleting the implicit local account. */
  deleteAccount(accountId: string): Promise<void>;
  /** Rename an account's display name; returns the updated `Account` as JSON.
   *  Rejects on an empty name / unknown id. */
  renameAccountJson(id: string, newName: string): Promise<string>;
  /** Force a FULL cold re-sync of one external account: clear its delta tokens +
   *  cached window across every container, then kick a warm pass so each
   *  re-bootstraps from the provider. Cached rows stay as an offline fallback
   *  until replaced; credentials are untouched. The recovery action for a "stuck"
   *  external cache (a bootstrap that cached an incomplete set as complete). */
  resetAccountSync(accountId: string): Promise<void>;
  /** Run the OS calendar/reminders permission prompt: the add-account "grant
   *  access" step, and at start when `deviceCalendarAccessJson` says to ask.
   *  Resolves `true` iff every requested entity was granted. On iOS it blocks
   *  until the user answers, on a queue of its own. Android does not use it
   *  (the RN layer requests the runtime permission itself); there it would
   *  only report whether READ_CALENDAR is granted. */
  requestDeviceCalendarAccess(
    events: boolean,
    reminders: boolean,
  ): Promise<boolean>;
  /** What the OS allows for the device calendars and reminders, and whether
   *  to ask now (decision 166): a JSON `OsAccessReport`. Asks nobody. */
  deviceCalendarAccessJson(): Promise<string>;
  /** Android: note that Aperio asked for the calendar permission on this
   *  device (decision 172), in a record Auto Backup does not carry, so the
   *  start check asks once per device. A no-op on iOS, which knows itself
   *  whether it asked. */
  noteDeviceCalendarAsked(): void;
  /** External accounts whose required keychain secret is absent (the
   *  credential-repair banner data), as a JSON `Account[]`. */
  listAccountsMissingCredentialsJson(lang: string | null): Promise<string>;
  /** (Re-)store the secret half of a NON-OAuth account's credentials (CalDAV/EWS
   *  password or Vikunja/Todoist API token) and re-register its adapter. Rejects
   *  the local account, OAuth accounts (they must reconnect via OAuth), and an
   *  unknown id. */
  setAccountSecret(accountId: string, secret: string): Promise<void>;

  // ── Calendars + events ──
  // JSON passthrough in the cal_core/desktop wire shape; routing (local vs
  // external account) happens Rust-side in the Host. Rejects with the typed
  // store error (not_found / conflict / auth / …) on failure.

  /** All calendars (local + external) as a JSON `CalendarRow[]`. Also primes
   *  the Host's calendar→account route map, so call it before event ops. */
  listCalendarsJson(): Promise<string>;
  /** Create a local calendar from `{name, color_label?}`; returns the created
   *  `CalendarRow` as JSON. */
  createCalendarJson(requestJson: string): Promise<string>;
  /** Delete a local calendar (its events cascade). */
  deleteCalendar(id: string): Promise<void>;
  /** Events overlapping a range, from `{calendar_id, start, end}` (RFC-3339);
   *  returns a JSON `Event[]`. With `{calendar_id, series_id}` instead it is
   *  the series read (decisions 135 and 139) and answers with a JSON
   *  `SeriesRows` (`{rows, reach}`). Read that through `getSeriesRows`
   *  (src/api/calendar.ts). */
  getEventsJson(requestJson: string): Promise<string>;
  /** A series to be moved or copied, with every changed occurrence, from
   *  `{event, live}`; returns a JSON `WholeSeries` (`{series, rows}`).
   *  Rejects where the series cannot be read whole. */
  wholeSeriesJson(requestJson: string): Promise<string>;
  /** One event by id as JSON (`Event` or `null`). `calendarId` routes the
   *  lookup: a LOCAL calendar (or null) reads the stored row; an EXTERNAL one
   *  reads from the SWR snapshot cache (the adapter has no by-id fetch). */
  getEventByIdJson(id: string, calendarId: string | null): Promise<string>;
  /** Attendee free/busy over a window for the account owning the request's
   *  calendar, as a JSON `FreeBusy[]`. `{calendar_id, emails, range_start,
   *  range_end}`; best-effort → `[]` for local/unroutable/can't-answer, a
   *  rejection for a busy provider (decision 270). */
  queryFreeBusyJson(requestJson: string): Promise<string>;
  /** Write the mails for `{event, reply_to, to?, cancel?, occurrence?}`,
   *  each as a file under the app's cache folder; returns a JSON
   *  `InvitationMailFile[]` (`{path, file_name, mime_type, recipients,
   *  occurrences}`) for the mail composer: the series' guests first, then the
   *  guests of each single changed occurrence. With `plan_only` nothing is
   *  written and the answer is a JSON `MailPlan[]`. Rejects with the
   *  desktop's codes (`invitation_no_uid`, …) for a file the event cannot
   *  carry (DESIGN-invitation-file.md, stage 5, "Dateien für einzelne
   *  Vorkommen"). */
  invitationMailJson(requestJson: string): Promise<string>;
  /** Enter the guests' answers a reply file brought (a JSON
   *  `InvitationReply[]`) at their meetings; what became of each as a JSON
   *  `ReplyOutcome[]`, in order (DESIGN-invitation-file.md, stage 6). */
  applyInvitationRepliesJson(repliesJson: string): Promise<string>;
  /** The answers of a meeting's guests (a JSON `Event`) as a JSON
   *  `GuestAnswer[]`: only for a meeting invited by file, else `[]`.
   *  `occurrence` is the slot of an occurrence expanded from its series. */
  invitationGuestAnswersJson(eventJson: string, occurrence: string | null): Promise<string>;
  /** The formats the enabled plugins read, named in `lang`, as a JSON
   *  `ImportFormat[]`: the document picker's filter (DESIGN-file-import.md). */
  fileImportFormatsJson(lang: string): Promise<string>;
  /** Read the file at `path` (a filesystem path, not a URI) through the plugin
   *  for its format, as a JSON `FileImport`. Nothing is written. Rejects with
   *  the desktop's codes: `unsupported`, `invalid_input` (a too large file
   *  with the read refusal `import-too-large`), `internal`, each a core
   *  error. */
  readImportFileJson(path: string): Promise<string>;
  /** Android only: the calendar file a share or an "open with" brought,
   *  copied into the cache, as JSON `{path, name}` — `null` when there is
   *  none, or it was taken already. iOS hands an opened file to `Linking` as
   *  a `file://` URL instead. */
  takeIncomingFileJson(): Promise<string | null>;
  /** Android only: the `aperio:` link that started the activity (a tap on the
   *  ongoing appointment notification), once per launch — `null` when there
   *  is none, or it was taken already. An activity Android recreates carries
   *  the same intent and gets `null`. iOS reads its launch link from
   *  expo-linking. */
  takeLaunchLink(): Promise<string | null>;
  /** Create an event from `{calendar_id, …NewEvent}`; returns the created
   *  `Event` as JSON. */
  createEventJson(requestJson: string): Promise<string>;
  /** Update an event from a JSON `Event` (its `calendar_id` selects the route).
   *  `previousCalendarId` is the calendar the editor loaded the event FROM; when
   *  it differs from the event's `calendar_id` the bridge treats the save as a
   *  cross-calendar MOVE (create-on-target + best-effort-delete-from-source) so
   *  an external target isn't PUT to a non-existent resource (412). Returns the
   *  resulting `Event` as JSON. */
  updateEventJson(
    eventJson: string,
    previousCalendarId: string | null,
  ): Promise<string>;
  /** Delete an event. `calendarId` is routing-only (null → local);
   *  `sendCancellations` (external only) defaults to false; `withMeeting`: the
   *  event's meeting goes with it. With `mayWait` a deletion its provider cannot
   *  take now is kept: then the event as it is shown until it arrived, as JSON,
   *  and `null` where it is gone. */
  deleteEventJson(
    id: string,
    calendarId: string | null,
    sendCancellations: boolean | null,
    withMeeting: boolean,
    mayWait: boolean,
  ): Promise<string | null>;
  /** Exclude ONE occurrence of a recurring event (append its RFC-3339 instant to
   *  the master's EXDATE) — the "this occurrence only" delete/edit primitive.
   *  `calendarId` routes (a calendar no account claims is local).
   *  `sendCancellations` = the organizer chose to cancel just this occurrence
   *  AND notify attendees (vs a silent skip). `withMeeting`, `mayWait` and what
   *  comes back as for `deleteEventJson`. */
  addEventExdateJson(
    id: string,
    occurrence: string,
    calendarId: string,
    sendCancellations: boolean,
    withMeeting: boolean,
    mayWait: boolean,
  ): Promise<string | null>;
  /** One occurrence of a series becomes an event of its own. `detachJson` is a
   *  `DetachOccurrence`; resolves with the event as `CalendarEvent` JSON, whose
   *  `original_left_in` says that its slot is still in the series. */
  detachOccurrenceJson(detachJson: string): Promise<string>;
  /** "This and all following": `splitJson` is a `SeriesSplit`; resolves with its
   *  `SeriesSplitOutcome` as JSON. */
  splitSeriesJson(splitJson: string): Promise<string>;

  // ── Sync (full desktop peer: same engine, statically-embedded adapters) ──
  /** Point this device at an account it ALREADY has, and sync through it — the
   *  sync screen's one verb. Nothing here carries a host, a path or a password;
   *  the account row holds them. Probes the target and clears the compatibility
   *  + encryption gates before writing anything down, so a rejection leaves this
   *  device syncing exactly where it did. */
  selectSyncAccount(accountId: string): Promise<void>;
  /** The orchestrator status as JSON (configured / in_flight / last_synced_at /
   *  e2e_enabled / …). */
  syncStatusJson(): Promise<string>;
  /** Run one sync round (push + fetch + apply); returns the SyncRoundReport as
   *  JSON. Rejects "not configured" until a target is set. `trigger` is the wire
   *  SyncTrigger ("manual"/"app_start"/"periodic"/…) recorded in the sync log. */
  syncNowJson(trigger: string): Promise<string>;
  /** Disconnect the configured sync target: deconfigure the orchestrator and
   *  clear the pointer, so no restore can act on it. A sync-only account goes
   *  with its credentials and device-local half; the built-in store and an
   *  account that also holds calendars stay. The dataset's
   *  encryption key stays; it is not a property of the target. */
  disconnectSync(): Promise<void>;
  /** The account this device syncs through as JSON (`null` or
   *  `{detail, account_id, removes_account}`) for the Settings "connected"
   *  card. */
  getSyncAdapterSummaryJson(): Promise<string>;
  /** Push local pending logs without fetching (RN AppState background); returns
   *  the number of logs pushed. `trigger` ("kick"/"app_exit"/…) is logged. */
  pushNow(trigger: string): Promise<number>;
  /** Recent sync-log rows (newest first) as a JSON `SyncLogEntry[]`, capped at
   *  `limit`. */
  listSyncLogJson(limit: number): Promise<string>;
  /** Drop every sync-log row. */
  clearSyncLog(): Promise<void>;
  /** Run a compaction round now (snapshot + GC old logs); resolves to a JSON
   *  `CompactionReport`. Rejects when no sync target is configured. */
  compactNowJson(): Promise<string>;
  /** The list of the pending changes as a JSON `PendingChanges`. */
  pendingChangesJson(): Promise<string>;
  /** Send a change now, whatever holds it. A JSON `PendingChange` as it stands
   *  then; `null` where it is not there any more. */
  retryPendingChangeJson(id: string): Promise<string>;
  /** Drop a change. `false` where it is on its way or not there any more. */
  discardPendingChange(id: string): Promise<boolean>;
  /** Decide about a change that needs you: yours, or what the provider has.
   *  `false` where it is no question any more, or yours cannot be kept. */
  decidePendingChange(id: string, keepMine: boolean): Promise<boolean>;
  /** Stop sending the changes of an account, or go on. */
  pausePendingChanges(accountId: string, paused: boolean): Promise<void>;
  /** What is over, or needs you, since this was last asked, as a JSON
   *  `PendingNews[]`: each change once. */
  pendingNewsJson(): Promise<string>;
  /** Send the changes that wait for up to `withinMs`, and resolve as soon as
   *  nothing more can go in that time, with what is left. For an app that was
   *  just left, or woken in the background. */
  sendPendingWithin(withinMs: number): Promise<PendingLeft>;
  /** What is left of the pending changes now. */
  pendingLeft(): Promise<PendingLeft>;
  /** Have a job of its own send what waits as soon as there is a network, with
   *  or without the app; resolves to what is left now. Nothing is planned where
   *  nothing waits. `anew` as the app is left: a job planned before gives way;
   *  else one that is there stays. Android only: iOS wakes no app for that. */
  planPendingSend(anew: boolean): Promise<PendingLeft>;
  /** Go on running for a while after the app was left, until
   *  `releaseBackgroundTime` with the number this returns, or for as long as iOS
   *  grants (about half a minute). iOS only. */
  holdBackgroundTime(): number;
  /** The background time is not needed any longer. iOS only. */
  releaseBackgroundTime(id: number): void;
  /** Kick an immediate warm pass over every external account's containers +
   *  in-window events (the manual "refresh now"). Fire-and-forget. */
  refreshExternalCache(): Promise<void>;
  /** The same after a change of ONE account: forced for that account only,
   *  an automatic round for the others (decision 271). Fire-and-forget. */
  refreshAccountCache(accountId: string): Promise<void>;
  /** The same for several accounts in ONE pass, the ids a JSON array: forced
   *  for those, an automatic round for the others. Fire-and-forget. */
  refreshAccountsCacheJson(accountIdsJson: string): Promise<void>;
  /** The OS background round's warm pass: un-forced (a failure needs a second
   *  round before it shows, decision 271), queued so it is never lost. */
  refreshExternalCacheInBackground(): Promise<void>;
  /** The external-cache warm-pass status as JSON `{refreshing, last_refreshed_at}`. */
  getCacheRefreshStatusJson(): Promise<string>;
  /** Per-account refresh-error surface as JSON `AccountRefreshErrors[]` —
   *  every account whose latest container refresh recorded an error (the
   *  silent-staleness warning, e.g. a revoked provider password). */
  refreshErrorsJson(): Promise<string>;
  /** Warm the external cache at launch (the read-only contact directories
   *  included). Fire-and-forget. */
  warmCacheOnForeground(): Promise<void>;
  /** Warm the external cache on the refresh interval's schedule (the timer, a
   *  return to the foreground): the read-only contact directories only when
   *  `contacts.includeReadOnlyOnSync` is on. Fire-and-forget. */
  warmCacheOnInterval(): Promise<void>;
  /** "Sync now" for contacts (§10.5): a contacts-only pass of the cache
   *  refresher. `includeReadOnly`: `null`/`undefined` reads the pref,
   *  `true`/`false` overrides. Resolves `false` when the pass waits behind a
   *  running one (its `contactsSynced` follows). */
  syncContactsNow(includeReadOnly: boolean | null): Promise<boolean>;
  /** Contact-sync status as JSON `{last_synced_at, in_flight,
   *  include_read_only_on_sync}`. */
  getContactsSyncStatusJson(): Promise<string>;
  /** Persist the "also pull read-only directories" toggle. Device-local. */
  setContactsIncludeReadOnlyOnSync(enabled: boolean): Promise<void>;
  /** Drop every external book's contact cache + reset "last synced"; resolves
   *  to the count of accounts invalidated. */
  clearContactsCache(): Promise<number>;
  /** The persisted log level (`error`…`trace`), or the default when unset. */
  getLogLevel(): Promise<string>;
  /** Validate → live-reload the filter → persist (device-local). */
  setLogLevel(level: string): Promise<void>;
  /** Tail of the newest log file (default 500 lines). `null` ⇒ default. */
  getRecentLogs(lines: number | null): Promise<string>;
  /** The full (optionally redacted, default true) log bundle, capped to ~2 MB
   *  for the Share sheet. */
  collectLogs(redact: boolean | null): Promise<string>;
  /** Remove the rotated log files (the active one is kept). */
  clearLogs(): Promise<void>;

  /** Feedback form (host_core::feedback): whether this build can send, and
   *  the system line. Takes and answers JSON of the generated `HostDetails` /
   *  `FeedbackInfo`. */
  feedbackInfoJson(detailsJson: string): Promise<string>;
  /** The redacted log text a feedback message would carry, for the form to
   *  show; the form hands this very text back in the draft. */
  feedbackLogs(): Promise<string>;
  /** What the send would refuse at once, without the network: `FeedbackDraft`
   *  JSON in, a `FeedbackFailure` JSON or `null` out. */
  feedbackCheckJson(draftJson: string): Promise<string>;
  /** Send one message: `FeedbackDraft` + `HostDetails` JSON in, a
   *  `FeedbackOutcome` JSON out. */
  sendFeedbackJson(draftJson: string, detailsJson: string): Promise<string>;
  /** The installed app's own version and build number (EAS assigns the build
   *  at build time, so app.json does not know it). */
  appVersion(): AppVersion;

  /** Write one line into that same rolling log.
   *
   *  The JS layer could read the log but never add to it, which left the
   *  background round — the one path nobody can watch happen — with no way to
   *  say whether the provider warm pass finished or the widget snapshot was
   *  rewritten. `level` takes the same names as the log filter; anything else
   *  is logged at info rather than dropped. */
  logLine(level: string, message: string): Promise<void>;
  /** Count of unresolved sync conflicts (the badge). */
  syncConflictCount(): Promise<number>;
  /** Every unresolved conflict as a JSON `ConflictRecord[]`. */
  listSyncConflictsJson(): Promise<string>;
  /** Resolve conflict `id`: `choice` is `'keep_local' | 'take_remote' |
   *  'save_both'` (save_both rejects — not supported yet). */
  resolveSyncConflict(id: number, choice: string): Promise<void>;

  // ── Reminders ──
  /** Upcoming reminder triggers (local + external) within `horizonMinutes` from
   *  now, as a JSON array of `{item_id, item_kind, title, body, trigger_at}`
   *  sorted ascending — for scheduling ahead-of-time OS local notifications. */
  upcomingRemindersJson(horizonMinutes: number): Promise<string>;
  /** The notification list (`upcomingRemindersJson`'s, each entry with
   *  `absorbed`) AND the Live Activity plan, from ONE reminder scan: JSON
   *  `{reminders, plan}`. `hiddenCalendarsJson` is a JSON array of calendar
   *  ids hidden on this device. An absorbed reminder IS a section of the plan;
   *  a platform may drop it from the notifications only once it has taken the
   *  plan over (DESIGN-live-activities.md). */
  liveActivityPlanJson(horizonMinutes: number, hiddenCalendarsJson: string): Promise<string>;
  /** The "on next app start" reminders due at this opening: a JSON array of
   *  `upcomingRemindersJson`'s entries (`trigger_at` is now), events of the
   *  calendars in `hiddenCalendarsJson` left out. Shown at once, then handed to
   *  `markAppStartRung`: once per device and moment, a series once after each
   *  occurrence, nothing for a done or cancelled task. */
  appStartRemindersJson(hiddenCalendarsJson: string): Promise<string>;
  /** Remember that these entries of `appStartRemindersJson` were shown, so no
   *  later opening rings them again. */
  markAppStartRung(rungJson: string): Promise<void>;

  // ── Live Activities, iOS only (ActivityKit; DESIGN-live-activities.md) ──
  // The rules are in `shared/liveActivityIos.ts`; these only carry them out.
  /** JSON `{available, enabled, canSchedule, previews, build, endedByWake}`:
   *  an iPhone on iOS 17 or later (the widget extension that draws an activity
   *  needs it; an iPad has none), iOS's per-app switch, iOS 26 or later (an
   *  activity can be scheduled ahead), the notification preview setting
   *  (`always`, `whenUnlocked`, `never`) the activity follows on the lock
   *  screen, the app's build, and the ids of the activities the native wake
   *  ended at their end during the last day. */
  liveActivitySupportJson(): Promise<string>;
  /** JSON `[{id, chainKey, state}]` of Aperio's activities, `state` one of
   *  `pending`, `active`, `stale`, `ended`, `dismissed`. */
  liveActivityListJson(): Promise<string>;
  /** Start an activity now, without an alert; `contentJson` is an
   *  `ActivityContent`. Resolves with its id. Throws when iOS refuses. */
  liveActivityStart(chainKey: string, contentJson: string): Promise<string>;
  /** iOS 26: schedule an activity to start at `startAt` (RFC 3339) with an
   *  alert. Resolves with its id. Throws when iOS refuses or is older. */
  liveActivitySchedule(
    chainKey: string,
    contentJson: string,
    startAt: string,
    alertTitle: string,
    alertBody: string,
  ): Promise<string>;
  /** Change a running activity's content. */
  liveActivityUpdate(id: string, contentJson: string): Promise<void>;
  /** End an activity at once (a waiting one never starts). */
  liveActivityEnd(id: string): Promise<void>;
  /** Each activity's end, as JSON `{id: RFC 3339}` (`activityEnds`), replacing
   *  the last one handed over. Only a running Aperio can end an activity: the
   *  native side brings the short background wake-up (`enableBackgroundRefresh`)
   *  forward to the earliest end, where that comes before its interval, and
   *  when woken ends the overdue ones before the round's JS runs. Still a
   *  floor iOS may exceed; it arms nothing while background sync is off. iOS
   *  only. */
  liveActivityEnds(endsJson: string): Promise<void>;

  // ── Live Activities, Android only (an ongoing notification; DESIGN-live-
  //    activities.md, "Android") ──
  /** Hand the plan (`AndroidHandover` JSON) to the native notifier, which from
   *  then on shows and arms everything itself. `rangJson` is a JSON array of
   *  the past reminders Expo still held, and so rang (`rangByExpo`): they
   *  count as rung. Throws when it cannot be handed over; the notifier then
   *  holds nothing, and the reminders stay Expo's. */
  liveActivityHandOver(planJson: string, rangJson: string): Promise<void>;
  /** Switched off: remove the notification, the alarm and the plan. */
  liveActivityClear(): Promise<void>;
  /** JSON `{supported, allowed}`: Android 16 or later can promote the
   *  notification to a Live Update, and whether it may for Aperio. */
  liveActivityPromotionJson(): Promise<string>;
  /** Open the system page that allows the promotion. */
  openLiveActivityPromotionSettings(): Promise<void>;

  // ── Custom reminder sounds (§14.4) ──
  /** Import an audio file (local `path` from the document picker) into the
   *  content-addressed store; returns JSON `{sha256, ext, path}`. Validates
   *  format + size Rust-side. */
  importSoundJson(path: string): Promise<string>;
  /** Every custom sound as JSON `[{sha256, ext, path}]`. */
  listCustomSoundsJson(): Promise<string>;
  /** Absolute on-disk path of a custom sound by hash, or null when not present
   *  locally (used for preview + the Android notification channel). */
  customSoundPath(sha256: string): Promise<string | null>;
  /** Delete a custom sound by hash (idempotent). */
  deleteCustomSound(sha256: string): Promise<void>;
  /** ANDROID: create (once) a NotificationChannel `channelId` whose sound is the
   *  custom audio file at `soundPath` (a FileProvider content URI), so an OS
   *  notification on that channel plays it. iOS: a no-op (the OS can't use a
   *  runtime file as a notification sound). Best-effort — the caller falls back
   *  to the default sound on rejection. */
  ensureCustomSoundChannel(
    channelId: string,
    soundPath: string,
    channelName: string,
  ): Promise<void>;

  // ── User preferences (generic key/value; synced-key whitelist) ──
  /** Read a user preference (opaque string), or null when unset. */
  getUserPref(key: string): Promise<string | null>;
  /** Upsert a user preference. A whitelisted key (locale, week-start, appearance,
   *  sound, default reminders, …) also syncs to the user's other devices. */
  setUserPref(key: string, value: string): Promise<void>;
  /** Delete a user preference (a whitelisted key also syncs the deletion). */
  deleteUserPref(key: string): Promise<void>;

  // ── Day markers (what a day was like; local-only, always synced) ──
  /** The marker vocabulary as a JSON `DayMarker[]`, in the user's order. */
  listDayMarkersJson(): Promise<string>;
  /** Add a marker; returns the created `DayMarker` JSON. */
  createDayMarkerJson(
    name: string,
    symbol: string | null,
    colorLabel: string | null,
  ): Promise<string>;
  /** Write a marker back whole (rename / re-symbol / recolour / reorder). */
  updateDayMarkerJson(markerJson: string): Promise<string>;
  /** Remove a marker. Logged days keep their record; it stops resolving. */
  deleteDayMarker(id: string): Promise<void>;
  /** One day's log as JSON. An untouched day comes back empty, never null. */
  dayLogJson(day: string): Promise<string>;
  /** Every logged day in an inclusive range, as a JSON `DayLog[]`. */
  dayLogsInRangeJson(from: string, to: string): Promise<string>;
  /** Set a day's log; returns it as stored. */
  setDayLogJson(logJson: string): Promise<string>;

  // ── Colour labels (app-wide palette; local-only, always synced) ──
  /** All colour labels (named + ad-hoc) as a JSON `ColorLabel[]`. */
  listColorLabelsJson(): Promise<string>;
  /** Create a named colour label; returns the created `ColorLabel` JSON. */
  createColorLabelJson(name: string, hex: string): Promise<string>;
  /** Update a colour label from a JSON `ColorLabel`; returns the updated one. */
  updateColorLabelJson(labelJson: string): Promise<string>;
  /** Delete a colour label by id. */
  deleteColorLabel(id: string): Promise<void>;

  // ── Event groups (which events mean the same appointment) ──
  /**
   * Declare that these events mean the same appointment. Takes a JSON array of
   * `{calendar_id, event_id, title, starts_at}` and returns the resulting
   * `EventGroup` JSON. The title/start are the SIGNATURE at the time of
   * grouping — kept so a member survives the provider re-minting its id.
   */
  groupEventsJson(membersJson: string): Promise<string>;
  /**
   * Take one event out of its group. Returns the remaining group as JSON, or
   * `null` when that dissolved it or the event was not grouped at all.
   */
  ungroupEventJson(
    calendarId: string,
    eventId: string,
    bookkeeping: boolean,
  ): Promise<string | null>;
  /** Dissolve a whole group; the events themselves are untouched. */
  dissolveEventGroup(groupId: string): Promise<void>;
  /**
   * Every group any of these events belongs to, as a JSON `EventGroup[]`.
   * Takes a JSON array of `{calendar_id, event_id}`; groups come back whole,
   * including members outside the range asked about.
   */
  eventGroupsForEventsJson(eventsJson: string): Promise<string>;
  /** Record that two events are NOT the same appointment. Both refs are JSON
   *  `{calendar_id, event_id}` objects. */
  declineGroupSuggestionJson(firstJson: string, secondJson: string): Promise<void>;
  /** Every declined pair, as a JSON `SuggestionDecline[]`. */
  groupSuggestionDeclinesJson(): Promise<string>;
  /** Every row of reminders Aperio keeps for single events and tells no
   *  provider about, as a JSON `EventLocalReminders[]` (migration 0043). */
  eventLocalRemindersJson(): Promise<string>;
  /** Write one event's private reminders. `remindersJson` is a `Reminder[]`;
   *  `title` and `startsAt` are the event's CURRENT signature, so the row can
   *  find its event again after the provider remints the id. An empty list is
   *  stored, not deleted. Returns the stored row as JSON. */
  setEventLocalRemindersJson(
    calendarId: string,
    eventId: string,
    remindersJson: string,
    title: string,
    startsAt: string,
  ): Promise<string>;
  /**
   * Set (or clear, with `null`) a LOCAL container's bound colour label. `kind`
   * is `'calendar' | 'task_list' | 'contact_list'`. Only local calendars / task
   * lists are supported (the binding rides their synced row); external
   * containers + contact lists (host-local overrides) reject until that path
   * lands.
   */
  setContainerColorLabel(
    containerId: string,
    kind: string,
    colorLabelId: string | null,
  ): Promise<void>;
  /**
   * Rename a LOCAL container. `kind` is `'calendar' | 'task_list' |
   * 'contact_list'`. Only local calendars / task lists are supported (the new
   * name rides their synced row); external containers + contact-list renames
   * (override path) reject until that lands.
   */
  renameContainer(containerId: string, kind: string, name: string): Promise<void>;
  /**
   * Set (or clear, with `null`) a SECTION's colour label. Routed by the owning
   * list's account: a local section carries it on its row, an external section
   * via a host-local override.
   */
  setSectionColor(
    sectionId: string,
    listId: string,
    colorLabelId: string | null,
  ): Promise<void>;
  /**
   * Set (or clear, with `null`) an external EVENT's host-local colour override.
   * A no-op for local / colour-capable calendars (the colour rides update_event
   * there). `eventId` is the series master id.
   */
  setEventColor(
    eventId: string,
    calendarId: string,
    colorLabelId: string | null,
  ): Promise<void>;

  // ── Search ──
  /**
   * Local full-text search over events + tasks; returns a JSON
   * `SearchResults { events, tasks }`. `filtersJson` is a JSON `SearchFilters`
   * or `''` for no filters.
   */
  searchJson(query: string, filtersJson: string): Promise<string>;
  /**
   * Cross-account contact search (local FTS + each external provider's search);
   * returns a JSON `Contact[]`, local hits first.
   */
  searchContactsJson(query: string): Promise<string>;

  // ── Contacts ──
  // JSON passthrough in the cal_core/desktop wire shape; routing (local vs
  // external account) happens Rust-side. Contacts are NOT on the sync event log.
  /** All address books (local + external) as a JSON `ContactListRow[]`. Primes
   *  the route map — call before contact ops. */
  contactListsJson(): Promise<string>;
  /** Contacts in a list as a JSON `Contact[]`, routed to the owning account. */
  contactsJson(listId: string): Promise<string>;
  /** Create a contact from a JSON `NewContact`; returns the created `Contact`. */
  createContactJson(listId: string, contactJson: string): Promise<string>;
  /** Update a contact from a JSON `Contact` (its `list_id` routes); returns it as it
   *  is shown from here on: where its provider cannot take it now, it waits. */
  updateContactJson(contactJson: string): Promise<string>;
  /** What would be lost of a JSON `Contact`, saved over the JSON `Contact` `beforeJson`,
   *  by moving it to its book: a JSON `ContactLoss[]`. */
  contactLossesJson(contactJson: string, beforeJson: string): Promise<string>;
  /** Delete a contact. `listId` (the owning list) routes the delete — omit/null
   *  for a local contact. Where its provider cannot take that now, the contact as
   *  it is shown until then comes back as JSON; `null` where it is gone. */
  deleteContactJson(id: string, listId: string | null): Promise<string | null>;
  /** A contact's avatar as JSON `Option<ContactPhoto>` (`{content_type,
   *  data:<base64>}` or `null`), routed by `listId` (null → local). */
  getContactPhotoJson(id: string, listId: string | null): Promise<string>;
  /** Set/replace a contact's avatar from a JSON `ContactPhoto`
   *  (`{content_type, data:<base64>}`), routed by `listId`. */
  setContactPhotoJson(
    id: string,
    listId: string | null,
    photoJson: string,
  ): Promise<void>;
  /** Remove a contact's avatar, routed by `listId`. */
  deleteContactPhoto(id: string, listId: string | null): Promise<void>;
  /** Create a local address book; returns the created `ContactListRow` as JSON. */
  createContactListJson(name: string): Promise<string>;
  /** Delete a local address book (the seeded default can't be deleted). */
  deleteContactList(id: string): Promise<void>;

  // ── Collaboration: RSVP (§7.3) + task-list members/sharing (§9.7) ──
  // Routed Rust-side to the owning external adapter; reads degrade to empty/null
  // for local + unroutable accounts (the UI hides the affordance), writes reject.
  /** The connected account's email for `calendarId` (RSVP "who am I"), or null
   *  for local/iCal calendars + providers that can't report an identity. */
  calendarCurrentUserEmail(calendarId: string): Promise<string | null>;
  /** The address of `calendarId`'s account offered among the reply addresses:
   *  a held account answers the one noted last, asked only where none is
   *  known (stage 1b-1b-5a). */
  ownAddressSuggestion(calendarId: string): Promise<string | null>;
  /** Answer an invitation with `status` ('accepted' | 'tentative' | 'declined');
   *  its organizer is told. `seenJson` is what you had before you: that event, or the
   *  occurrence you opened. What became of it, an `Answered` as JSON. */
  respondToEventJson(
    calendarId: string,
    eventId: string,
    status: string,
    seenJson: string | null,
  ): Promise<string>;
  /** Users assignable to a task in `listId` (its collaborator pool) as a JSON
   *  `TaskUser[]`. Empty for local lists / providers without sharing. */
  taskListMembersJson(listId: string): Promise<string>;
  /** The connected account's identity ("me") for `listId` as a JSON `TaskUser`
   *  (or `null`) — marks "assigned to me". `null` for local lists. `opened`:
   *  what the user opened or pressed (the task editor, a status change while
   *  self-assign is on) asks a waiting account that has nothing noted; every
   *  other read answers its wait. */
  taskCurrentUserJson(listId: string, opened: boolean): Promise<string>;
  /** The editable membership/shares of `listId` as a JSON `TaskListShare[]`.
   *  Empty for local / non-manageable backends. */
  taskListSharesJson(listId: string): Promise<string>;
  /** Search the owning account's user directory (Vikunja) for people to add to
   *  `listId`; returns a JSON `TaskUser[]`. Empty for backends without one. */
  taskSearchUsersJson(listId: string, query: string): Promise<string>;
  /** Add/invite a member to `listId`. `memberRef` is the provider's add key
   *  (Vikunja username, Todoist email); `right` ('read'|'write'|'admin'), or
   *  null where the backend has no roles. */
  taskAddMember(listId: string, memberRef: string, right: string | null): Promise<void>;
  /** Remove a member from `listId` (`memberRef` = the provider's remove key). */
  taskRemoveMember(listId: string, memberRef: string): Promise<void>;
  /** Change a member's `right` ('read'|'write'|'admin') on `listId` (Vikunja). */
  taskSetMemberRight(listId: string, memberRef: string, right: string): Promise<void>;

  // ── Meetings ─────────────────────────────────────────────────────────────
  /** Create a meeting for an event, write its link into the event, and record
   *  the binding — one call. `requestJson` carries `{event_id, calendar_id,
   *  account_id}`; returns `{event, meeting}` as JSON. */
  attachMeetingJson(requestJson: string): Promise<string>;
  /** Delete the meeting Aperio created for an event and take its link back out
   *  of it and its copies. Returns those events as a JSON array, the opened one
   *  first; empty when the event had no meeting of ours — someone else's link
   *  is not ours to delete. */
  detachMeetingJson(requestJson: string): Promise<string>;
  /** Everything known about the meeting on an event — ours or not, what the
   *  provider says, and who it says is invited. `requestJson` carries
   *  `{event_id, calendar_id}`. */
  inspectEventMeetingJson(requestJson: string): Promise<string>;
  /** Take responsibility for a meeting Aperio did not create. `requestJson`
   *  carries `{event_id, account_id, meeting_id, join_url}`. */
  adoptMeetingJson(requestJson: string): Promise<string>;
  /** Whether to ask about the meeting before its event is deleted: a
   *  `MeetingToo` as JSON, `null` where there is nothing to ask. `requestJson`
   *  carries `{event_id, calendar_id}`. */
  meetingBeforeDeletionJson(requestJson: string): Promise<string>;

  // ── Schema-driven accounts ───────────────────────────────────────────────
  /** Every adapter this build can connect an account for, as JSON — assembled
   *  from the embedded plugins' manifests rather than from a list in the UI. */
  listAdapterKindsJson(lang: string | null): Promise<string>;
  /** The connect form the adapter for `adapterKind` declares in its
   *  `plugin.json`, as JSON, or the literal `null` when it declares none. The
   *  host resolves whether this build carries the provider's OAuth credentials
   *  and reports that as a flag — the UI never sees a credential. */
  accountFormSpecJson(adapterKind: string, lang: string | null): Promise<string>;
  /** Begin a schema-driven OAuth sign-in. `valuesJson` is the form as filled so
   *  far, keyed by the schema's field keys; the host reads the credential pair
   *  out of it and returns `{authorize_url, pkce_verifier, state}`. */
  beginAccountOauthJson(adapterKind: string, valuesJson: string): Promise<string>;
  /** Finish a schema-driven connect: exchange the code when the adapter has an
   *  OAuth block, then create + register the account. `requestJson` carries
   *  `{adapter_kind, display_name, values[, code, pkce_verifier, state,
   *  returned_state]}`. Returns the created `Account` as JSON. */
  connectAccountJson(requestJson: string): Promise<string>;
  /** Begin a re-sign-in for an EXISTING account. Takes only the account id: the
   *  client, the redirect and whether there is a client secret all come off the
   *  account and its adapter's schema, so nothing has to be re-typed or carried
   *  back through the caller. Returns `{authorize_url, pkce_verifier, state}`. */
  beginAccountReconnectJson(accountId: string): Promise<string>;
  /** Finish a re-sign-in: exchange the code and write fresh tokens under the
   *  EXISTING account id, leaving its calendars, colours and overrides in place.
   *  `requestJson` carries `{code, pkce_verifier, state, returned_state}`.
   *  Returns the account as JSON. */
  completeAccountReconnectJson(
    accountId: string,
    requestJson: string,
  ): Promise<string>;

  // ── E2E sync encryption (§19.7) ──
  /** Enable end-to-end encryption on the configured sync target: mint a fresh
   *  passphrase-protected key, write the encrypted dataset (`adopt_local`), and
   *  encrypt every subsequent round. The key is device-local (never synced) — a
   *  second device joins via {@link acceptRemoteDatasetValuesJson} + the passphrase.
   *  Returns the OnboardingReport JSON. */
  enableSyncEncryptionJson(passphrase: string): Promise<string>;
  /** Disable E2E (§19.7): rewrite every log + snapshot as plaintext (stripping
   *  credential events/blocks), flip the meta to plaintext, and drop the device
   *  key. Other devices must re-onboard afterwards. Returns the
   *  `{logs_rewritten, snapshot_rewritten}` report as JSON. */
  disableSyncEncryptionJson(passphrase: string): Promise<string>;
  /** Rotate the E2E passphrase: verify `oldPassphrase`, re-wrap the SAME data
   *  key under a fresh `newPassphrase` KEK + salt, push the updated `meta.json`.
   *  The data key is unchanged, so already-onboarded devices keep working; only
   *  future joins need the new passphrase. Rejects a non-encrypted target. */
  changeSyncPassphraseJson(
    oldPassphrase: string,
    newPassphrase: string,
  ): Promise<void>;
  /** Adopt encryption a peer turned on (§19.7): this device synced the dataset
   *  in plaintext, a peer enabled E2E, and the next round failed with
   *  `encryption_required`. Derives the key from `passphrase` + meta params,
   *  swaps to an encrypting adapter, flips the local pref, and re-emits local
   *  account secrets. The following round then applies the dataset decrypted. */
  adoptRemoteEncryptionJson(passphrase: string): Promise<void>;

  // ── Onboarding: preview + join an existing dataset (§19.11) ──
  /** Probe a sync target WITHOUT committing, asked with `{adapter_kind, values}`
   *  from the shared account-schema form: read its `meta.json` and return a
   *  `SyncPreview` JSON — `{kind:"empty"}` for a fresh target or
   *  `{kind:"existing", e2e_enabled, devices, …}` for one that already holds a
   *  dataset. Side-effect-free; the caller joins an existing dataset or starts
   *  one on an empty target. Refuses with `host_key_not_trusted` for a target
   *  whose fingerprint this device has not confirmed — a step in the flow,
   *  answered with the fingerprint probe and the trust gesture, not a dead end. */
  previewSyncTargetValuesJson(requestJson: string): Promise<string>;
  /** Join an existing dataset reached through the schema form's values: derive
   *  the E2E key from `passphrase` + the dataset's meta params when it's
   *  encrypted (the only way a second device obtains the key for a foreign
   *  encrypted dataset), pull + apply the snapshot + logs, register this device,
   *  then commit the target as an ACCOUNT ROW plus this device's pointer at it,
   *  so a device onboarded here is indistinguishable afterwards from one that
   *  picked the account on the sync screen. Returns the OnboardingReport JSON. */
  acceptRemoteDatasetValuesJson(
    requestJson: string,
    deviceName: string | null,
    passphrase: string | null,
  ): Promise<string>;
  /** Start a fresh dataset on a target reached through the schema form's values;
   *  same commit as its accept twin. A blank passphrase means a PLAINTEXT fresh
   *  dataset, not an error. Returns the OnboardingReport JSON. */
  adoptLocalDatasetValuesJson(
    requestJson: string,
    deviceName: string | null,
    passphrase: string | null,
  ): Promise<string>;
  /** Resume a STALE device (§19.10): re-onboard from the configured target +
   *  clear the latched stale flag. Returns the OnboardingReport JSON. Rejects
   *  when no target is configured. */
  resumeStaleDeviceJson(): Promise<string>;

  // ── SFTP host-key trust (§19.5 TOFU) ──
  /** Probe an SFTP server's SHA256 host-key fingerprint (network) and classify
   *  it against the device pin store. `argsJson` carries `{host, port}`; returns
   *  `{host_port, fingerprint, status}` JSON (status: `{kind:"new"|"unchanged"}`
   *  or `{kind:"changed", stored}`). The caller shows the trust dialog. */
  previewSftpHostKeyJson(argsJson: string): Promise<string>;
  /** The same probe for an ACCOUNT the user is about to sync through, when
   *  `selectSyncAccount` refused. Takes an account id rather than a host and a
   *  port because the sync screen has neither: the row holds them, and WHICH of
   *  its fields they are is the adapter's own `host_key_pin` declaration.
   *
   *  Resolves the JSON `null` — no rejection — for an account whose adapter
   *  declares no host-key pin, and does no network in that case. That is how a
   *  boundary with no error CODE answers "is there a fingerprint to check here
   *  at all". */
  previewSyncAccountHostKeyJson(accountId: string): Promise<string>;
  /** What is on the target an account reaches, as a JSON `SyncPreview`
   *  (empty, or a dataset with its snapshot time, devices and compatibility),
   *  before the user chooses it: the sync screen asks before merging with a
   *  dataset that is already there. Writes nothing; refuses as
   *  `selectSyncAccount` would. Mirrors the desktop `preview_sync_account`. */
  previewSyncAccountJson(accountId: string): Promise<string>;
  /** What this device has confirmed about an account's server, without
   *  touching the network: `null` when the adapter pins no host keys, otherwise
   *  `{host, port, host_port, fingerprint}` with `fingerprint: null` when
   *  nothing is confirmed yet. */
  syncAccountHostKeyPinJson(accountId: string): Promise<string>;
  /** Pin a user-confirmed fingerprint for `hostPort` (first-use or key-change). */
  trustSftpHostKey(hostPort: string, fingerprint: string): Promise<void>;
  /** Drop the pinned fingerprint for `hostPort` (next connect re-prompts). */
  forgetSftpHostKey(hostPort: string): Promise<void>;

  /** What this device calls itself in every other device's list:
   *  `{"configured": string|null, "suggested": string|null}`.
   *
   *  `suggested` is always null from the core — a phone's own name is an OS
   *  question, and the Rust side deliberately does not ask it. The JS wrapper
   *  fills the suggestion in from `expo-constants`. */
  syncDeviceNameJson(): Promise<string>;
  /** Rename this device; a blank name clears it. Reaches the other devices on
   *  the next sync round, when the heartbeat notices the difference. */
  setSyncDeviceName(name: string): Promise<void>;
  /** Every device registered on the dataset this one syncs through, as a JSON
   *  array. A live read of `meta.json`, so it needs a configured target. */
  listSyncDevicesJson(): Promise<string>;
  /** Drop a device's registry entry.
   *
   *  Removes the claim that the device still participates — which is what lets
   *  the compactor collect logs nobody will read — and nothing else. The log
   *  files stay, and a device that still runs re-registers on its next round.
   *  Rejects for this device's own id. */
  forgetSyncDevice(deviceId: string): Promise<void>;

  // ── Widgets ──
  /** Hand the home-screen widgets a fresh snapshot (a `WidgetSnapshot` JSON) and
   *  ask WidgetKit to redraw.
   *
   *  Best-effort by design: it resolves even when there is no container to
   *  write to and no widget on the home screen. Both platforms implement it;
   *  Android needs no App Group, because its widget runs in this same process
   *  under the same uid. */
  writeWidgetSnapshot(json: string): Promise<void>;

  /** Taps queued by a widget button, as a JSON array of
   *  `{id, version, action, itemId, containerId, at}`.
   *
   *  A widget cannot complete a task itself — completion cascades, self-assigns,
   *  advances a series and queues a sync push, none of which an extension can
   *  reach — so it records the request and the app performs it. Resolves to
   *  `[]` when there is nothing queued. */
  pendingWidgetActionsJson(): Promise<string>;

  /** Drop one queued action by its `id`, after ATTEMPTING it. */
  clearWidgetAction(id: string): Promise<void>;

  /** Hand the Siri intents the calendars and task lists they may offer, as a
   *  `{calendars, taskLists}` JSON document of `{id, name}` rows.
   *
   *  iOS ONLY — there is no counterpart on Android, so callers must check the
   *  platform rather than rely on a rejected promise. An intent has to resolve
   *  "which calendar?" before it runs, with no bridge to this layer and no
   *  business opening the database, so it reads the answer from a file the same
   *  way the widget reads its agenda. */
  writeVoicePickers(json: string): Promise<void>;

  /** Arm a second, SHORT background wake-up — `BGAppRefreshTask`, the class iOS
   *  schedules across the day — alongside the long overnight one that
   *  `expo-background-task` asks for.
   *
   *  iOS ONLY; callers must check the platform. `minutes` is a floor the system
   *  is free to exceed, never a schedule. Resolves even when nothing was armed
   *  (Background App Refresh off, identifier not permitted) — an unavailable
   *  convenience is not an error. */
  enableBackgroundRefresh(minutes: number): Promise<void>;

  /** Cancel it, so switching background sync off takes effect at once rather
   *  than after the next wake-up. iOS only. */
  disableBackgroundRefresh(): Promise<void>;
}

export default requireNativeModule<CalFfiModule>('CalFfi');
