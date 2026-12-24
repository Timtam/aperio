import type { NativeStackScreenProps } from '@react-navigation/native-stack';

import type {
  CarryableFields,
  CarryScope,
  EventGroup,
  InvitationOffer,
  InvitationSendOffer,
  OccurrenceCancel,
  CopyZonesAsked,
  FutureCopiesAsked,
  OccurrenceCopiesAsked,
  ZoneCarry,
  ZoneMove,
} from '@aperio/shared';
import type { FileImport, ImportedEvent, Task } from '@aperio/shared';
import type { CalendarEvent } from '../api/calendar';
import type { NewGroupMember } from '../api/eventGroups';

/** The invitation offer that follows a save (E11): opened after the group
 *  carry where one is asked first, as on the desktop. A cancellation to
 *  removed guests carries the update after it (stage 7). */
export type InvitationFollowUp = InvitationSendOffer<CalendarEvent>;

/**
 * The root native-stack route table. Must be a `type` alias (React Navigation
 * 7's typing pattern), not an interface.
 *
 *   Tasks       — the grouped task list (initial route).
 *   TaskEditor  — create (`taskId: null`) or edit a task; presented as a modal.
 *   Lists       — task-list catalog + selection + creation.
 *   Accounts    — connected-account list + add (non-OAuth kinds) + delete.
 *   Events      — the selected day's events (across calendars) + day nav.
 *   Week        — the anchor week's events + tasks, grouped by day.
 *   Month       — the anchor month's events + tasks, grouped by day.
 *   Agenda      — a ~30-day forward list of events grouped by day.
 *   EventEditor — create (`eventId: null`) or edit an event; presented as a modal.
 *   Sync        — configure the sync target + run a round + read status.
 *   Settings    — app-config hub: language override + links to Accounts / Sync.
 *   Contacts    — address books + their contacts; add / edit / delete.
 *   ContactEditor — create (`contactId: null`) or edit a contact; modal.
 *   Reminders   — read-only overview of upcoming reminder triggers.
 */
export type RootStackParamList = {
  Tasks: undefined;
  // `parentId` (when creating) nests the new task under that parent — its list
  // is then locked to the parent's. `initialTitle`/`initialScheduledDate` seed a
  // fresh task with the values typed into the quick-add before "More details …".
  TaskEditor: {
    taskId: string | null;
    listId: string;
    // Set when a tapped reminder or a row of the day-start review opened the
    // editor: a route of its own, so the tap never lands in an editor that is
    // already up (`taskEditorRouteId`).
    tapToken?: string;
    // A sentence to say once the title has the focus: the morning pass's,
    // which the day-start review closed for this editor before saying it.
    // Cleared once said, so a navigation state restored later never says it
    // again. Only on a route of its own (`tapToken`): a reused editor would
    // never read it.
    say?: string;
    parentId?: string | null;
    initialTitle?: string;
    initialScheduledDate?: string;
    // An earlier task to fill this one from — the quick-add's hand-off when
    // the user picks one of its offers. Everything but the dates travels; see
    // `taskPrefillFrom`. Create only.
    prefillFrom?: Task;
    // The caller chose `listId` deliberately, so `prefillFrom` must leave it
    // alone. The quick-add sets it only when its picker was left on something
    // other than the default it showed (decision 160).
    targetPinned?: boolean;
  };
  // One-tap task capture (title + optional day + list); "More details …" hands
  // off to TaskEditor. The mobile twin of the desktop QuickAddTaskDialog.
  // `initialScheduledDate` (YYYY-MM-DD) anchors it to a tapped calendar day.
  QuickAdd: { initialScheduledDate?: string } | undefined;
  // One-tap EVENT capture (title + date/time + calendar); "More details …" hands
  // off to EventEditor. The mobile twin of the desktop QuickAddDialog. `anchor`
  // (YYYY-MM-DD) seeds the day; `calendarId` pre-selects the calendar.
  QuickAddEvent: { calendarId: string; anchor?: string };
  // Plan-from-backlog quick scheduler (Today / Tomorrow / Next Monday / custom /
  // back-to-backlog). The mobile twin of the desktop PlanTaskDialog.
  PlanTask: { taskId: string; listId: string };
  // Move / copy a task to another list or an event to another calendar (with the
  // occurrence-vs-series scope for a recurring event). The mobile twin of the
  // desktop MoveCopyDialog. A task is re-fetched by id; an event carries its full
  // row (an expanded occurrence is synthetic, so there's no id to re-fetch it by).
  MoveCopy:
    | { kind: 'task'; taskId: string; listId: string }
    | { kind: 'event'; event: CalendarEvent };
  // "These events mean the same appointment" (DESIGN-event-groups.md). The
  // anchor rides in whole: the screen needs its title and start as the
  // signature it stores, and re-fetching would only risk a different answer.
  EventGroup: { event: CalendarEvent };
  // Send an invitation as a file (DESIGN-invitation-file.md, stage 5): after a
  // save that has something to tell the guests (`offer`), or from the editor
  // and the event's actions (`'menu'`). The saved event rides in whole, as
  // the desktop's dialog gets it.
  // A cancellation (stage 7) goes to `to` where given — the guests a save
  // removed — and `then` is the send offered once this one is sent or left.
  SendInvitation: {
    event: CalendarEvent;
    offer: InvitationOffer | 'menu';
    to?: string[];
    /** A cancellation of this one occurrence alone (Toni, 2026-11-29). */
    occurrence?: OccurrenceCancel<CalendarEvent>;
    /** Changed occurrences a delete or a cut took, read before it. */
    gone?: CalendarEvent[];
    /** Those could not be read: their own guests get no cancellation. */
    goneUnread?: boolean;
    then?: InvitationFollowUp | null;
  };
  // Carrying an edit of a grouped event to the other copies
  // (DESIGN-event-groups.md, Stufe 2): opened once the editor's question,
  // asked AFTER the save, was answered yes; it carries at once and reports.
  // Everything it needs rides in: re-reading would risk a different carry
  // than the one the question was asked about.
  EventGroupCarry: {
    group: EventGroup;
    anchor: { calendar_id: string; event_id: string };
    before: CarryableFields;
    after: CarryableFields;
    /** Which occurrences the carry is about — `occurrence` writes the edit
     *  into each copy's own matching occurrence (3.9b) and `future` cuts its
     *  series in two, rather than moving its whole series. */
    scope?: CarryScope;
    occurrence?: string | null;
    /** The row the anchor's edit left behind, when it made one. The copies the
     *  carry creates are tied to it afterwards, so an occurrence or
     *  "and all following" edit does not quietly undo the grouping from that
     *  point on. */
    successor?: NewGroupMember | null;
    /** A whole-series save that moved the series onto another zone (stage
     *  13), and each copy's verdict as read before the offer opened, keyed by
     *  `carryTargetKey`. Both or neither, except for "Diesen und alle
     *  folgenden": a zone picked for the tail (3.9d-2) comes without
     *  verdicts, and `future` holds what it does to each copy. Both are plain
     *  data. Mirrors the desktop. */
    zoneMove?: ZoneMove | null;
    zoneVerdicts?: Record<string, ZoneCarry> | null;
    /** A save that changed the event's own zones or gave it times of day
     *  (3.9a), and each copy's verdict on them as read before the question
     *  (`copyZonesBeforeOffer`); plain data. */
    copyZones?: CopyZonesAsked | null;
    /** "Nur diesen Termin": what it does to each copy as read before the
     *  question, and whether the changed occurrence's series is all-day
     *  (3.9b, `occurrenceCopiesBeforeOffer`); plain data. */
    occurrences?: OccurrenceCopiesAsked | null;
    /** "Diesen und alle folgenden": what it does to each copy from its cut
     *  as read before the question, and whether the tail still repeats
     *  (3.9d, `futureCopiesBeforeOffer`); plain data. */
    future?: FutureCopiesAsked | null;
    /** The invitation offer that comes after the carry (E11): the screen
     *  opens it whichever way it is left. */
    followUp?: InvitationFollowUp | null;
  };
  Lists: undefined;
  ListEditor: { listId: string };
  // Manage a shared list's membership (§9.7) — only reachable for lists whose
  // adapter declares `manageable`. `listName` seeds the header before the store
  // resolves.
  TaskMembers: { listId: string; listName: string };
  Accounts: undefined;
  // `anchor` (ISO instant) seeds the initial day/window when arriving from the
  // Day⇄Agenda switcher, so switching views keeps the selected date.
  Events: { anchor?: string } | undefined;
  Week: { anchor?: string } | undefined;
  Month: { anchor?: string } | undefined;
  Agenda: { anchor?: string } | undefined;
  // A ~12-month overview; each month opens the Month view. `anchor` (ISO) seeds
  // the displayed year from the Day⇄…⇄Year switcher.
  Year: { anchor?: string } | undefined;
  // `occurrence` (an RFC-3339 instant) marks that a single occurrence of a
  // recurring series was opened — the editor seeds its dates from it and offers
  // the "this occurrence vs whole series" edit scope.
  EventEditor: {
    eventId: string | null;
    calendarId: string;
    occurrence?: string | null;
    // The occurrence a reminder was for, SHOWN but not edited: only for
    // someone else's meeting, whose form is read-only and whose save writes
    // nothing but its reminders. The editor seeds its times from it there,
    // while delete and scope stay on the series (77a).
    shownOccurrence?: string;
    // Set when a tapped reminder opened the editor: a route of its own, so the
    // tap never lands in an editor that is already up (`importRouteId`).
    tapToken?: string;
    // `anchor` (YYYY-MM-DD) seeds a NEW event's date from the tapped calendar
    // day instead of today (the per-day "+ new event" affordance).
    anchor?: string;
    // `initialTitle` seeds a fresh event with the title typed into the
    // event quick-add before "More details …". It doubles as the name shown in
    // the read-only summary a SYNTHETIC birthday event opens instead of the
    // editor — such an id has no fetchable row behind it.
    initialTitle?: string;
    // `initialTime` (HH:MM) seeds a fresh event's start time — carries the
    // quick-add's picked time over the "More details …" hand-off instead of
    // re-deriving the default slot. Ignored when editing.
    initialTime?: string;
    // The scope the up-front edit prompt resolved to (see eventEditScope). Seeds
    // the editor's edit scope; absent ⇒ 'occurrence'. When set, the editor
    // confirms the scope read-only instead of showing the segmented control.
    initialScope?: 'occurrence' | 'series' | 'this_and_future';
    // An earlier appointment to fill this one from — the quick-add's hand-off
    // when the user picks one of its offers. Everything but the day travels;
    // see `eventPrefillFrom`. Create only.
    prefillFrom?: CalendarEvent;
    // The caller chose `calendarId` deliberately, so `prefillFrom` must leave
    // it alone. The quick-add sets it only when its picker was left on
    // something other than the default it showed (decision 160).
    targetPinned?: boolean;
    // An appointment read from a file (DESIGN-file-import.md): the form, all
    // but the calendar, as the file has it; `importNote` says what the file
    // held besides and was left out. Create only.
    importFrom?: ImportedEvent;
    importNote?: string | null;
    // The import this appointment came from: a list's token and the row's
    // place in the file — the editor tells the list once it is created
    // (`importProgress`) —, or a token of its own for a file of one. Either
    // makes the editor a route of its own (App.tsx, `importRouteId`).
    importToken?: string;
    importIndex?: number;
  };
  // The appointments of a calendar file with more than one (DESIGN-file-
  // import.md): each to open in the editor, or all chosen ones written to one
  // calendar. `token` names this list (`newImportToken`): its route's id, so
  // a second file opens a list of its own, and what the editor tells it.
  FileImport: { fileName: string; read: FileImport; token: string };
  Calendars: undefined;
  CalendarEditor: { calendarId: string };
  Sync: undefined;
  Settings: undefined;
  // General app config (language / first day of week / default reminder sound) —
  // the desktop Settings "General" tab, pushed from the Settings hub.
  General: undefined;
  TaskSettings: undefined;
  ColorLabels: undefined;
  DayMarkers: undefined;
  Signatures: undefined;
  // Diagnostics: the rolling log — detail level, recent lines, redacted export.
  Logs: undefined;
  // Feedback form (host_core::feedback). `withLogs`: opened by "Send logs",
  // with the logs switch on. Its logs are read on a screen of their own; the
  // text travels outside navigation state (state/feedbackLogs.ts).
  Feedback: { withLogs?: boolean } | undefined;
  FeedbackLogs: undefined;
  Contacts: undefined;
  ContactLists: undefined;
  ContactEditor: { contactId: string | null; listId: string };
  // Contacts sync + privacy settings (§10.5/§10.6): manual sync,
  // include-read-only-directories, a pointer to the refresh interval under
  // General, clear cache, provider privacy policies.
  ContactSettings: undefined;
  Reminders: undefined;
  Search: undefined;
  Conflicts: undefined;
  // What has not reached its provider yet, what needs a decision, and the last
  // changes that arrived (DESIGN-write-operations.md §9.4.7).
  PendingChanges: undefined;
  // The same list over whatever is open, for a tap on its notification: a route
  // of its own where an editor lies over one that is still open.
  PendingChangesSheet: { tapToken: string };
};

/**
 * The bottom-tab shell — the primary navigation (the mobile equivalent of the
 * desktop sidebar). Each tab hosts a native-stack over a subset of
 * `RootStackParamList`:
 *   TasksTab     — Tasks → Lists → TaskEditor (modal).
 *   CalendarTab  — Events → EventEditor (modal).
 *   ContactsTab  — Contacts → ContactEditor (modal).
 *   SettingsTab  — Settings → Accounts / Sync.
 * Cross-navigator `navigation.navigate('SomeScreen')` still resolves via the
 * global augmentation below (React Navigation finds the route in whichever
 * nested stack registers it + switches tabs as needed).
 */
export type RootTabParamList = {
  TasksTab: undefined;
  CalendarTab: undefined;
  ContactsTab: undefined;
  SettingsTab: undefined;
};

/** Per-screen props helper: `RootStackScreenProps<'TaskEditor'>` gives a typed
 *  `route.params` + `navigation`. */
export type RootStackScreenProps<T extends keyof RootStackParamList> =
  NativeStackScreenProps<RootStackParamList, T>;

// Make `useNavigation()` (without an explicit generic) resolve against the root
// param list app-wide — the v7 global augmentation.
declare global {
  // eslint-disable-next-line @typescript-eslint/no-namespace
  namespace ReactNavigation {
    interface RootParamList extends RootStackParamList {}
  }
}
