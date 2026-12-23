import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';

import {
  followSavedEventId,
  invitationLocked,
  isProviderOverride,
  isSeriesOccurrence,
  markShownInNotice,
  occurrenceIsoOf,
  occurrenceOfSeries,
  onSavedEventIdChange,
  seriesIdOf,
  type ReadWait,
  type StepWriteWait,
  waitingWhenSlow,
} from '@aperio/shared';
import type {
  CarryableFields,
  CarryScope,
  EventGroup,
  InvitationOffer,
  InvitationSendOffer,
  OccurrenceCancel,
  ReplyOutcome,
  CopyZonesAsked,
  FutureCopiesAsked,
  OccurrenceCopiesAsked,
  ZoneCarry,
  ZoneMove,
} from '@aperio/shared';

import { getEventById, type NewGroupMember } from '../api/client';
import type {
  Account,
  CalendarEvent,
  Contact,
  FileImport,
  ImportedEvent,
  Section,
  Task,
  TaskCapabilities,
} from '../api/types';
import { findMarkedRegionTarget, focusActiveView } from '../a11y/focusView';
import { DialogStateContext } from './dialogStateContext';
import { onInvitationSendOffer } from './invitationSendOffers';
import { useCalendarStore } from './calendarStoreContext';
import type { SettingsTabId } from '../components/SettingsDialog';

/** Which slice of a recurring series an edit applies to. */
export type EventEditScope = 'series' | 'occurrence' | 'this_and_future';

/**
 * Which dialog (if any) is currently open.
 *
 * `event`/`task` carry the row to edit; `null` means "create new". The
 * provider exposes one open/close call per dialog type so callers don't
 * have to know about the internals — the render path picks the right
 * component to show.
 */
export type MoveCopyTarget =
  | {
      kind: 'event';
      event: CalendarEvent;
      /** Optional initial mode for the dialog's Move / Copy radio.
       *  Defaults to `move` to match the historical Shift+M shortcut.
       *  Context-menu callers pass `copy` for "Kopieren nach …". */
      defaultMode?: 'move' | 'copy';
    }
  | { kind: 'task'; task: Task; defaultMode?: 'move' | 'copy' };

export type DialogMode =
  | { kind: 'none' }
  | {
      kind: 'event';
      event: CalendarEvent | null;
      calendarId?: string;
      /** Pre-fill start/end around this date when creating a new event. */
      defaultDate?: string;
      /** Pre-fill the start time (HH:mm) when creating — carries the quick-add's
       *  picked time over the "weitere Details" hand-off. */
      defaultTime?: string;
      /** Pre-fill the title when creating (quick-add → "weitere Details"). */
      defaultTitle?: string;
      /** When editing a recurring occurrence, the scope the up-front prompt
       *  resolved to — the editor opens locked to it. Absent ⇒ the editor's
       *  own default ('occurrence'). */
      initialScope?: EventEditScope;
      /** Someone else's meeting opened from a reminder: the series, showing
       *  this occurrence's times (`EventDialog`). */
      shownOccurrence?: string;
      /** An earlier item to fill the editor from — the quick-add hands one in
       *  when the user picks one of its offers. Create only. */
      prefillFrom?: CalendarEvent | null;
      /** The caller chose this calendar deliberately, so a `prefillFrom`
       *  must not replace it with the older appointment's. The quick-add
       *  sets it only when its picker was left on something other than the
       *  default it showed (decision 160). */
      targetPinned?: boolean;
      /** An appointment read from a file (DESIGN-file-import.md): the editor
       *  creates it, its day and its series included. Create only. */
      importFrom?: ImportedEvent | null;
      /** What the import says beside it: what the file held that is not
       *  taken over, an invitation set aside. */
      importNote?: string | null;
      /** Told once the imported appointment was created, so the list it came
       *  from can mark it. */
      onImported?: (inPart?: boolean) => void;
    }
  | {
      // Outlook-style "this occurrence vs the whole series?" prompt shown
      // before the editor opens for a recurring occurrence. Carries the
      // event so the chosen scope can hand off to the event frame.
      kind: 'eventEditScope';
      event: CalendarEvent;
      /** How often loading the whole series failed. Each failure counts, so
       *  the prompt announces a failed retry again. */
      seriesLoadFailed?: number;
      /** The choice whose load failed — the button focus stays on, which the
       *  failure then describes. */
      seriesLoadFailedScope?: EventEditScope;
    }
  | {
      kind: 'task';
      task: Task | null;
      listId?: string;
      defaultDate?: string;
      /** Pre-fill the title when creating — used by quick-add → "more
       *  details" so the in-progress title isn't lost on the hand-off. */
      defaultTitle?: string;
      /** An earlier item to fill the editor from — the quick-add hands one in
       *  when the user picks one of its offers. Create only. */
      prefillFrom?: Task | null;
      /** The caller chose this list deliberately, so a `prefillFrom` must
       *  not replace it with the older task's. The quick-add sets it only
       *  when its own picker was moved off the default. */
      targetPinned?: boolean;
    }
  | { kind: 'quickAdd'; defaultDate?: string }
  | { kind: 'quickAddTask'; defaultDate?: string }
  | {
      // The day-activation chooser: "Termin oder Aufgabe?" on a calendar
      // day (double-click / Enter). Routes to the matching quick-add,
      // carrying the activated day forward as `defaultDate`.
      kind: 'createChooser';
      defaultDate?: string;
    }
  | { kind: 'settings'; initialTab?: SettingsTabId }
  | { kind: 'search' }
  | { kind: 'reminders' }
  | { kind: 'moveCopy'; target: MoveCopyTarget }
  | {
      // "These events mean the same appointment" — the grouping dialog for one
      // event (DESIGN-event-groups.md).
      kind: 'eventGroup';
      event: CalendarEvent;
    }
  | {
      // "Send the invitation now?" — a meeting whose invitations the user
      // sends as a file, after a save or from a menu
      // (DESIGN-invitation-file.md, E11).
      kind: 'sendInvitation';
      event: CalendarEvent;
      offer: InvitationOffer | 'menu';
      /** A cancellation to these guests only (stage 7). */
      to?: string[];
      /** A cancellation of this one occurrence alone (Toni, 2026-11-29). */
      occurrence?: OccurrenceCancel<CalendarEvent>;
      /** Changed occurrences a delete or a cut took, read before it. */
      gone?: CalendarEvent[];
      /** Those could not be read: their own guests get no cancellation. */
      goneUnread?: boolean;
      /** The send to offer once this one is sent or left. */
      then?: InvitationSendOffer<CalendarEvent> | null;
    }
  | {
      // "Carry this change to the other copies?" — asked AFTER an edit to a
      // grouped event was saved (DESIGN-event-groups.md, Stufe 2).
      kind: 'eventGroupCarry';
      group: EventGroup;
      anchor: { calendar_id: string; event_id: string };
      before: CarryableFields;
      after: CarryableFields;
      scope?: CarryScope;
      occurrence?: string | null;
      /**
       * The row the anchor's edit LEFT BEHIND, when the edit made one.
       *
       * An occurrence edit carves a standalone event out of the series; a
       * "this and all following" edit cuts the series in two and starts a new
       * one. Either way the anchor's new row is outside the group, and so is
       * every copy the carry creates — from that point on the appointment
       * would be back to being read out four times. They are grouped with each
       * other once the carry is done, and this is the anchor's half of it.
       */
      successor?: NewGroupMember | null;
      /** A whole-series save that moved the series onto another zone (stage
       *  13), and each copy's verdict as read before the offer opened, keyed
       *  by `carryTargetKey`. Both or neither, except for "Diesen und alle
       *  folgenden": a zone picked for the tail (3.9d-2) comes without
       *  verdicts, and `future` holds what it does to each copy. */
      zoneMove?: ZoneMove | null;
      zoneVerdicts?: Record<string, ZoneCarry> | null;
      /** A save that changed the event's own zones or gave it times of day
       *  (3.9a), and each copy's verdict on them as read before the offer
       *  opened (`copyZonesBeforeOffer`). */
      copyZones?: CopyZonesAsked | null;
      /** "Nur diesen Termin": what it does to each copy as read before the
       *  offer opened, and whether the changed occurrence's series is
       *  all-day (3.9b, `occurrenceCopiesBeforeOffer`). */
      occurrences?: OccurrenceCopiesAsked | null;
      /** "Diesen und alle folgenden": what it does to each copy from its
       *  cut as read before the offer opened, and whether the tail still
       *  repeats (3.9d, `futureCopiesBeforeOffer`). */
      future?: FutureCopiesAsked | null;
      /** "Send the invitation now?", asked once the carry question is
       *  answered (E11). */
      followUp?: InvitationSendOffer<CalendarEvent> | null;
    }
  | { kind: 'planTask'; task: Task }
  | { kind: 'sectionEdit'; listId: string; section: Section | null }
  | {
      kind: 'taskMembers';
      listId: string;
      listName: string;
      /** Drives the dialog's add control (search vs email) + role/pending
       *  affordances. Absent ⇒ the dialog falls back to search + roles. */
      capabilities?: TaskCapabilities;
    }
  | {
      kind: 'dayStartReview';
      /** The morning pass's sentence, said with the review's first
       *  announcement (`DayStartReviewDialog`). */
      lead?: string;
    }
  | {
      kind: 'contact';
      contact: Contact | null;
      /** Pre-select this contact list when creating a new contact.
       *  Ignored when editing (the contact's own `list_id` wins). */
      listId?: string;
    }
  | { kind: 'syncConflicts' }
  | { kind: 'syncSchemaTooOld'; required: string; running: string }
  | { kind: 'syncStaleResume'; snapshotAt: string }
  | {
      kind: 'syncAccountsConnect';
      accounts: Account[];
      /** Which story the wizard tells: 'restore' = §19.11 credentials
       *  missing after a sync restore (default); 'repair' = credentials
       *  present but rejected (refresh-error surface). */
      reason?: 'restore' | 'repair';
    }
  /** `notificationStep`: whether the wizard asks about the Start menu
   *  shortcut Windows needs before it shows notifications (Windows, and only
   *  while setting up is needed). Decided before it opens, so its step count
   *  stays put. */
  | { kind: 'firstLaunchWizard'; notificationStep: boolean }
  /** A reminder came due while Windows would hide it: offer the Start menu
   *  shortcut, once per app start (`NotificationShortcutHintChecker`). */
  | { kind: 'notificationShortcutHint' }
  /** The "please wait" dialog of a surface that has none of its own — a drop
   *  in the sidebar, Ctrl+D (decisions 227, 265) —, while a series is read
   *  (`reading`) or a write runs, and the notice it turns into when the write
   *  failed (210). `id` tells one wait's frame from any other, so the wait only
   *  ever closes its own. */
  | { kind: 'stepWrite'; id: number; reading?: boolean; notice: string | null }
  /** A calendar file that was read for an import: the list of what it holds
   *  when it holds more than one appointment, or what went wrong. */
  | { kind: 'fileImport'; fileName: string; outcome: FileImportOutcome };

/** What reading a file for an import came to. A reply file's answers are
 *  entered before the dialog opens: `answered` says what became of each, or
 *  `answerFailed` why none could be entered (DESIGN-invitation-file.md,
 *  stage 6). */
export type FileImportOutcome =
  | { read: FileImport; answered?: ReplyOutcome[]; answerFailed?: unknown }
  | { failed: unknown };

/**
 * Optional context the caller can pass when opening a *create* dialog
 * (i.e. when `event` / `task` is null). Editing an existing row never
 * needs these — its fields come from the row itself.
 */
export interface OpenEventOptions {
  calendarId?: string;
  /** Pre-fill start/end around this date (ISO string). */
  defaultDate?: string;
  /** Pre-fill the start time (HH:mm) — carries the quick-add's picked time over
   *  the "weitere Details" hand-off so the editor keeps it instead of
   *  re-deriving its own default slot. */
  defaultTime?: string;
  /** Pre-fill the title when creating — carries the in-progress title over
   *  from the event quick-add's "weitere Details" hand-off. */
  defaultTitle?: string;
  /** An earlier item to fill the editor from — the quick-add's hand-off when
   *  the user picked one of its offers. Everything but the day travels. */
  prefillFrom?: CalendarEvent | null;
  /** The caller chose `calendarId` deliberately, so a `prefillFrom` must not
   *  replace it with the older appointment's. The quick-add sets it only when
   *  its own picker was moved off the default. */
  targetPinned?: boolean;
  /** An appointment read from a file, which the editor creates as it stands
   *  — its day and series included (DESIGN-file-import.md). */
  importFrom?: ImportedEvent | null;
  /** The import's note beside it. */
  importNote?: string | null;
  /** Told once the imported appointment was created. */
  onImported?: (inPart?: boolean) => void;
  /** Replace the current top dialog frame instead of stacking on top — used by
   *  the quick-add's "weitere Details" hand-off so the editor inherits the
   *  quick-add's trigger and focus returns to the original opener (the
   *  activated calendar grid) when the editor closes. Create hand-off only. */
  replace?: boolean;
}

/** How a reminder's event opens (`openTappedEvent`). */
export interface OpenTappedEventOptions {
  initialScope?: EventEditScope;
  shownOccurrence?: string;
}

export interface OpenTaskOptions {
  listId?: string;
  defaultDate?: string;
  /** Pre-fill the title when creating a new task (quick-add hand-off). */
  defaultTitle?: string;
  /** An earlier item to fill the editor from — the quick-add's hand-off when
   *  the user picked one of its offers. Everything but the day travels. */
  prefillFrom?: Task | null;
  /** The caller chose `listId` deliberately, so a `prefillFrom` must not
   *  replace it with the older task's. The quick-add sets it only when its own
   *  picker was moved off the default. */
  targetPinned?: boolean;
  /** Replace the current top frame instead of stacking — the quick-add-task
   *  "weitere Details" hand-off, so focus returns to the original opener when
   *  the editor closes. Create hand-off only. */
  replace?: boolean;
}

export interface OpenContactOptions {
  /** Pre-select this contact list when creating a new contact. */
  listId?: string;
}

export interface OpenQuickAddOptions {
  /** YYYY-MM-DD the quick-add should anchor to. For an event this pre-fills
   *  the start day; for a task it pre-fills the scheduled day. */
  defaultDate?: string;
  /** Replace the current top dialog frame instead of stacking on top — used by
   *  the create chooser's hand-off so focus still returns to the original
   *  opener (the activated calendar grid) when the quick-add closes. */
  replace?: boolean;
}

export interface DialogStateValue {
  mode: DialogMode;
  /** Every open dialog, the bottom one first: `mode` is the last. A frame
   *  under the top one (an editor under a write's wait) is still open. Tests
   *  that stub the context may leave it out; readers fall back to `[mode]`. */
  frames?: readonly DialogMode[];
  openEventDialog: (
    event?: CalendarEvent | null,
    options?: OpenEventOptions,
  ) => void;
  /** Resolve the recurring-edit scope prompt: swap the top `eventEditScope`
   *  frame for the event editor locked to `scope` (keeps the opener's
   *  focus-return). The whole series opens the loaded series itself, and so
   *  does "this and all following" on a provider-kept occurrence, at its slot
   *  (126); when the series cannot be loaded the prompt stays, marked
   *  `seriesLoadFailed` for the choice that failed. No-op if the top frame
   *  isn't the scope prompt. */
  chooseEventEditScope: (scope: EventEditScope) => void;
  /** Open an event a reminder named (TODO A5, `resolveReminderTap`), as the
   *  tap rule decided: no scope prompt — an occurrence opens with the scope
   *  as a field of the editor, someone else's meeting as the series showing
   *  `shownOccurrence`'s times. Pushed on top of whatever is open. */
  openTappedEvent: (event: CalendarEvent, options?: OpenTappedEventOptions) => void;
  openTaskDialog: (task?: Task | null, options?: OpenTaskOptions) => void;
  /** Quick-add EVENT. `defaultDate` (YYYY-MM-DD) anchors it to a chosen day
   *  (the day-activation chooser / a calendar day); omit to use the view's
   *  focused day. Expands to the full event editor via "weitere Details". */
  openQuickAdd: (options?: OpenQuickAddOptions) => void;
  /** Quick-add TASK. `defaultDate` (YYYY-MM-DD) schedules it on a chosen day;
   *  omit to start it dateless (backlog). Expands to the full task editor. */
  openQuickAddTask: (options?: OpenQuickAddOptions) => void;
  /** Day-activation chooser ("Termin oder Aufgabe?"). `defaultDate`
   *  (YYYY-MM-DD) is the activated calendar day, carried into the chosen
   *  quick-add. */
  openCreateChooser: (defaultDate?: string) => void;
  /**
   * Open the unified Settings dialog. Pass an `initialTab` to land on a
   * specific category — used by the legacy entry points that used to
   * open `AccountsDialog` / `ColorLabelDialog` directly so they keep
   * working without rewriting every call site.
   */
  openSettings: (initialTab?: SettingsTabId) => void;
  /** Persist the Settings dialog's current tab into its stack frame so a
   *  stacked-dialog round trip (e.g. the reconnect wizard) remounts
   *  Settings on the SAME tab instead of resetting to General. */
  recordSettingsTab: (tab: SettingsTabId) => void;
  /** Convenience: open Settings on the Accounts tab. */
  openAccounts: () => void;
  openSearch: () => void;
  openReminders: () => void;
  /** Show what reading a calendar file came to: the list of its
   *  appointments, or the failure. */
  openFileImport: (fileName: string, outcome: FileImportOutcome) => void;
  openMoveCopy: (target: MoveCopyTarget) => void;
  /** Open the event-group dialog for one event. */
  openEventGroup: (event: CalendarEvent) => void;
  /** Offer to send a meeting's invitation as a file (E11), an update, or a
   *  cancellation (stage 7). */
  openSendInvitation: (
    payload: InvitationSendOffer<CalendarEvent> | { event: CalendarEvent; offer: 'menu' },
  ) => void;
  /** Ask whether a just-saved edit should travel to the group's other copies. */
  openEventGroupCarry: (payload: {
    group: EventGroup;
    anchor: { calendar_id: string; event_id: string };
    before: CarryableFields;
    after: CarryableFields;
    scope?: CarryScope;
    occurrence?: string | null;
    /** The anchor's new row, when the edit made one — see the frame type. */
    successor?: NewGroupMember | null;
    /** A zone move and the copies' verdicts — see the frame type. */
    zoneMove?: ZoneMove | null;
    zoneVerdicts?: Record<string, ZoneCarry> | null;
    /** The copies' verdicts on the event's own zones — see the frame type. */
    copyZones?: CopyZonesAsked | null;
    /** What "Nur diesen Termin" does to each copy — see the frame type. */
    occurrences?: OccurrenceCopiesAsked | null;
    /** What "Diesen und alle folgenden" does to each copy — see the frame
     *  type. */
    future?: FutureCopiesAsked | null;
    followUp?: InvitationSendOffer<CalendarEvent> | null;
  }) => void;
  openPlanTask: (task: Task) => void;
  /** Open the create/rename section dialog. Pass `section=null` (or omit)
   *  to create a new section in `listId`; pass an existing Section to
   *  rename / recolor it. Shared by the task-view section-header menu and
   *  the sidebar list menu so both surfaces reach the same accessible name
   *  editor (the only previous entry point was the task editor's Section
   *  field, which wasn't discoverable). */
  openSectionDialog: (listId: string, section?: Section | null) => void;
  /** Open the task-list membership/sharing dialog (DESIGN §9.7). Pass the
   *  list's `task_capabilities` so the dialog can switch between
   *  search-add (Vikunja) and email-invite (Todoist). */
  openTaskMembers: (
    listId: string,
    listName: string,
    capabilities?: TaskCapabilities,
  ) => void;
  /**
   * Open the unified day-start review (DESIGN.md § 9.5). One dialog
   * with two sections — deadline overruns + schedule slips — replaces
   * the old MissedTasksDialog + CarryOverDialog pair. `lead` is what the
   * morning's pass did, said with the review's first announcement.
   */
  openDayStartReview: (lead?: string) => void;
  /** Open the contact create/edit dialog. Pass `null` (or omit) for
   *  a fresh contact, an existing `Contact` to edit it. */
  openContactDialog: (
    contact?: Contact | null,
    options?: OpenContactOptions,
  ) => void;
  /** Open the §19.3 conflict-resolution dialog. The dialog reads its
   *  list from `list_sync_conflicts` on mount + on every
   *  `sync-conflicts-changed` event. */
  openSyncConflicts: () => void;
  /** Pop the §19.13 "update required" dialog. Non-dismissible —
   *  the user picks "Update" or "Offline fortfahren". Mounted
   *  automatically by `useSync` when the backend latches
   *  `schema_too_old`. */
  openSyncSchemaTooOld: (required: string, running: string) => void;
  /** §19.10 stale-device resume dialog. Mounted by `useSync`
   *  when the backend latches `status.stale_device_since`. The
   *  user clicks Fortfahren → resume command → latch clears. */
  openSyncStaleResume: (snapshotAt: string) => void;
  /** §19.11 step 8 — "Konten verbinden" wizard. Opened by the
   *  first-launch wizard right after a successful
   *  `accept_remote_dataset_values` (and by the accounts panel for the
   *  same repair) when the snapshot brought in account rows that don't yet
   *  have their secrets on this device. The dialog walks the
   *  user through re-attaching credentials per account. */
  openSyncAccountsConnect: (
    accounts: Account[],
    reason?: 'restore' | 'repair',
  ) => void;
  /** §19.11 first-launch wizard. Opened by `FirstLaunchWizardChecker` on a
   *  fresh instance: language → (Windows notifications) → first account →
   *  sync (restore / create / skip). */
  openFirstLaunchWizard: (options: { notificationStep: boolean }) => void;
  /** Offer the Start menu shortcut Windows needs before it shows Aperio's
   *  notifications. Opened by `NotificationShortcutHintChecker`. */
  openNotificationShortcutHint: () => void;
  close: () => void;
  /**
   * Counter that bumps whenever data on the wire might have changed.
   * Consumers like `useEvents` / `useTasks` watch it as a dependency
   * so they refetch after any mutation — including ones that happen
   * outside a globally-tracked dialog (e.g. the DeleteEventScope or
   * Confirm dialogs that live inside a view's local state).
   *
   * `close()` automatically bumps this so the common case (mutate
   * inside a dialog, close the dialog) is covered without every
   * call site remembering. View-level mutation handlers that
   * never open a global dialog (per-row Delete shortcut, in-place
   * status toggle) need to call `invalidateData()` themselves
   * after the await resolves.
   */
  dataVersion: number;
  invalidateData: () => void;
  /**
   * The wait of a surface without a dialog of its own (decisions 227, 265):
   * while a write in steps runs, the "please wait" dialog; when it fails, the
   * same dialog says `failure(err)`, focused, with only Close (210), and the
   * error comes back marked as said (`shownInNotice`). Settles after the
   * dialog is gone on success.
   */
  stepWriteWait: (failure: (err: unknown) => string) => StepWriteWait;
  /**
   * The same dialog while a series is read before a question, where that takes
   * longer than a moment (`waitingWhenSlow`): nothing else is opened meanwhile
   * that the question, or the wait of the write, would land on. A read that
   * fails behind it is said there, as a write in steps says it.
   */
  readWait: (failure: (err: unknown) => string) => ReadWait;
}

/**
 * Dialog navigation is a *stack*, not a single slot.
 *
 * When a dialog opens another dialog — e.g. the user picks a reminder
 * from the Ctrl+Shift+R overview and we open the matching event
 * editor — the new dialog goes on top of the old one. Closing it
 * pops back to the previous dialog, mirroring how a deep navigation
 * link returns to its referrer. Closing the bottom-most dialog
 * restores focus to the view that originally triggered the stack
 * (the listbox in WeekView, the search box, etc.).
 *
 * Only the top entry is rendered. The dialogs below are unmounted
 * while their child is on top and re-mount on pop. That trades a
 * tiny bit of state (focused row index inside reminders / search
 * lists) for a much simpler render path; preserving that state
 * across the round-trip can come later if the UX warrants it.
 *
 * One `triggerStack` entry parallels each mode entry: it stores the
 * DOM element that was focused immediately before the push, so the
 * pop knows where to send focus. When the captured element no
 * longer exists in the DOM and a parent dialog remains (it hosted the
 * element), that dialog's Modal takes over. When the bottom-most
 * dialog closes onto a trigger that is gone, focus goes to the widget
 * the trigger's F6 region marks (`data-region-target`), if that region
 * is still there and marks one, else into the active view.
 */
export function DialogStateProvider({ children }: { children: ReactNode }) {
  // Which calendar a row came from decides whether its editor is read-only
  // (77a). The provider sits inside the calendar store, so it can ask.
  const { calendars } = useCalendarStore();
  const [stack, setStack] = useState<DialogMode[]>([]);
  const [dataVersion, setDataVersion] = useState(0);
  // A group dialog waits under the editor it opened. When the save hands the
  // event back under a new id (Exchange's ChangeKey), the frame follows, so
  // the dialog does not look its event up by the old id and call it
  // ungrouped (Toni's manual round, 2026-11-28).
  useEffect(
    () =>
      onSavedEventIdChange((change) => {
        setStack((frames) => {
          let changed = false;
          const next = frames.map((frame) => {
            if (frame.kind !== 'eventGroup') return frame;
            const event = followSavedEventId(frame.event, change);
            if (event === frame.event) return frame;
            changed = true;
            return { ...frame, event };
          });
          return changed ? next : frames;
        });
      }),
    [],
  );
  // `close`, for the wait above it to call once it is defined.
  const closeRef = useRef<() => void>(() => {});
  // The last id a wait's frame was given.
  const stepWriteIds = useRef(0);
  const invalidateData = useCallback(
    () => setDataVersion((v) => v + 1),
    [],
  );

  // One entry per stack frame: the element that was focused
  // immediately before the push. Lives in a ref so the captures stay
  // synchronous to the event handler.
  const triggerStackRef = useRef<(HTMLElement | null)[]>([]);
  // The F6 region each trigger sat in, read while it is still in the page.
  const triggerRegionsRef = useRef(new WeakMap<HTMLElement, HTMLElement>());

  const captureTrigger = () => {
    const el = document.activeElement;
    const trigger = el instanceof HTMLElement && el !== document.body ? el : null;
    const region = trigger?.closest<HTMLElement>('[data-region]');
    if (trigger && region) triggerRegionsRef.current.set(trigger, region);
    triggerStackRef.current.push(trigger);
  };

  const push = useCallback((next: DialogMode) => {
    captureTrigger();
    setStack((s) => [...s, next]);
  }, []);

  // Swap the top stack frame in place WITHOUT capturing a new trigger, so the
  // replacement inherits the original opener's focus-return target. The create
  // chooser uses this to hand off to a quick-add: closing the quick-add still
  // returns focus to the calendar grid the user activated, not to the
  // now-unmounted chooser button (which would strand focus on <body>).
  const replaceTop = useCallback((next: DialogMode) => {
    setStack((s) => (s.length === 0 ? [next] : [...s.slice(0, -1), next]));
  }, []);

  const mode: DialogMode = useMemo(
    () => (stack.length === 0 ? { kind: 'none' } : stack[stack.length - 1]),
    [stack],
  );

  const openEventDialog = useCallback(
    (event: CalendarEvent | null = null, options?: OpenEventOptions) => {
      // Editing one occurrence of a recurring series: ask up front whether the
      // edit targets this occurrence or the whole series (Outlook-style), then
      // hand off to the editor locked to that scope. Everything else — creating,
      // or editing a non-recurring / master row — opens the editor directly.
      if (event && isSeriesOccurrence(event)) {
        // Someone else's meeting is read-only apart from the answer and the
        // reminders (77a): there is nothing to scope, so the editor opens on
        // the row the view passed in, with the scope it will act on. Without
        // an explicit scope the editor would show no scope field, and its
        // Delete would skip one occurrence without asking — a decline to the
        // organizer from one keypress.
        const readCalendar = calendars.find((c) => c.id === event.calendar_id);
        if (invitationLocked(readCalendar, event)) {
          // A provider override IS the occurrence and is saved by its own id.
          if (isProviderOverride(event)) {
            push({ kind: 'event', event, initialScope: 'occurrence' });
            return;
          }
          // Otherwise the editor acts on the series, so it opens the series —
          // its own start, its own rule — the way the phone does. Showing the
          // occurrence's date under "Ganze Serie" would name a different
          // meeting than the one the buttons act on.
          void getEventById(seriesIdOf(event), event.calendar_id)
            .catch(() => null)
            .then((series) => {
              push({
                kind: 'event',
                event: series ?? event,
                initialScope: 'series',
              });
            });
          return;
        }
        // A calendar Aperio cannot write to opens to be read: no scope to
        // choose, as nothing is saved to the provider. The series shows the
        // occurrence that was opened (Toni, 2026-11-23).
        if (readCalendar?.read_only === true) {
          if (isProviderOverride(event)) {
            push({ kind: 'event', event, initialScope: 'occurrence' });
            return;
          }
          const occurrence = occurrenceIsoOf(event) ?? undefined;
          void getEventById(seriesIdOf(event), event.calendar_id)
            .catch(() => null)
            .then((series) => {
              push({
                kind: 'event',
                event: series ?? event,
                initialScope: 'series',
                shownOccurrence: series ? occurrence : undefined,
              });
            });
          return;
        }
        push({ kind: 'eventEditScope', event });
        return;
      }
      const next: DialogMode = {
        kind: 'event',
        event,
        calendarId: options?.calendarId,
        defaultDate: options?.defaultDate,
        defaultTime: options?.defaultTime,
        defaultTitle: options?.defaultTitle,
        prefillFrom: options?.prefillFrom,
        targetPinned: options?.targetPinned,
        importFrom: options?.importFrom,
        importNote: options?.importNote,
        onImported: options?.onImported,
      };
      // The quick-add "weitere Details" hand-off swaps its own frame for the
      // editor (no new trigger capture, no close()) so the editor inherits the
      // grid trigger and focus returns there on close — matching the
      // createChooser → quick-add and eventEditScope → editor hand-offs.
      if (options?.replace) replaceTop(next);
      else push(next);
    },
    [push, replaceTop, calendars],
  );
  const openTappedEvent = useCallback(
    (event: CalendarEvent, options?: OpenTappedEventOptions) => {
      push({
        kind: 'event',
        event,
        initialScope: options?.initialScope,
        shownOccurrence: options?.shownOccurrence,
      });
    },
    [push],
  );
  // The prompt frame `chooseEventEditScope` answers, read before its update.
  const stackRef = useRef(stack);
  stackRef.current = stack;
  // The prompt whose series is loading. A second press waits for that load:
  // two loads could land in either order, and a failure landing first
  // replaced the prompt the success was meant for.
  const seriesLoadingFor = useRef<DialogMode | null>(null);
  // The choice made last for that prompt. A second press while the series
  // loads changes what opens when it lands: the user changed their mind.
  const seriesLoadScope = useRef<EventEditScope>('series');
  const chooseEventEditScope = useCallback((scope: EventEditScope) => {
    const prompt = stackRef.current[stackRef.current.length - 1];
    if (!prompt || prompt.kind !== 'eventEditScope') return;
    // Swap the scope-prompt frame in place (no new trigger capture) so the
    // editor inherits the opener's focus-return target, mirroring the
    // createChooser → quick-add hand-off. Only while that same prompt is still
    // on top: it may have been dismissed while the series was loading.
    const swap = (next: DialogMode) =>
      setStack((s) =>
        s[s.length - 1] === prompt ? [...s.slice(0, -1), next] : s,
      );
    const { event } = prompt;
    // "This and all following" on an occurrence the provider keeps as a row
    // of its own opens the SERIES at that occurrence's slot, as the phone does
    // (decision 126). The row carries no rule — the repeat field said "does
    // not repeat" — and its own title and times are that one occurrence's:
    // saved as the series from here on, they spread to every later one.
    const slot = isProviderOverride(event) ? occurrenceIsoOf(event) : null;
    if (scope !== 'series' && !(scope === 'this_and_future' && slot)) {
      swap({ kind: 'event', event, initialScope: scope });
      return;
    }
    // The whole series opens as the series — its own start and end, its rule
    // and its exceptions, like a search hit. An occurrence's fields cannot
    // describe the series: saved as the series, they moved its start to that
    // occurrence and the earlier occurrences disappeared. When the series
    // cannot be loaded the prompt stays and says so.
    seriesLoadScope.current = scope;
    if (seriesLoadingFor.current === prompt) return;
    seriesLoadingFor.current = prompt;
    void getEventById(seriesIdOf(event), event.calendar_id)
      .catch(() => null)
      .then((series) => {
        // Only its own: a load for a prompt that was dismissed meanwhile must
        // not unblock the prompt that replaced it.
        const own = seriesLoadingFor.current === prompt;
        if (own) seriesLoadingFor.current = null;
        const chosen = own ? seriesLoadScope.current : scope;
        // The scope rides along, so the editor can name the choice. A series
        // that no longer repeats opens at the slot all the same: the editor
        // finds it gone when it loads it, and says so at the save instead of
        // writing the plain event the series now is (H16, as the phone, H15).
        swap(
          series == null
            ? {
                ...prompt,
                seriesLoadFailed: (prompt.seriesLoadFailed ?? 0) + 1,
                seriesLoadFailedScope: chosen,
              }
            : chosen === 'series' || !slot
              ? { kind: 'event', event: series, initialScope: 'series' }
              : {
                  kind: 'event',
                  event: occurrenceOfSeries(series, slot),
                  initialScope: 'this_and_future',
                },
        );
      });
  }, []);
  const openTaskDialog = useCallback(
    (task: Task | null = null, options?: OpenTaskOptions) => {
      const next: DialogMode = {
        kind: 'task',
        task,
        listId: options?.listId,
        defaultDate: options?.defaultDate,
        defaultTitle: options?.defaultTitle,
        prefillFrom: options?.prefillFrom,
        targetPinned: options?.targetPinned,
      };
      // Quick-add-task "weitere Details" hand-off — replace the frame in place
      // (see openEventDialog) so focus returns to the original opener on close.
      if (options?.replace) replaceTop(next);
      else push(next);
    },
    [push, replaceTop],
  );
  const openQuickAdd = useCallback(
    (options?: OpenQuickAddOptions) => {
      const next: DialogMode = {
        kind: 'quickAdd',
        defaultDate: options?.defaultDate,
      };
      if (options?.replace) replaceTop(next);
      else push(next);
    },
    [push, replaceTop],
  );
  const openQuickAddTask = useCallback(
    (options?: OpenQuickAddOptions) => {
      const next: DialogMode = {
        kind: 'quickAddTask',
        defaultDate: options?.defaultDate,
      };
      if (options?.replace) replaceTop(next);
      else push(next);
    },
    [push, replaceTop],
  );
  const openCreateChooser = useCallback(
    (defaultDate?: string) => push({ kind: 'createChooser', defaultDate }),
    [push],
  );
  const openSettings = useCallback(
    (initialTab?: SettingsTabId) => push({ kind: 'settings', initialTab }),
    [push],
  );
  // Record the Settings dialog's CURRENT tab in its stack frame. Only the
  // top of the stack renders, so pushing another dialog on top (reconnect
  // wizard, OAuth guide) unmounts Settings; on return it remounts from the
  // frame and would otherwise reset to the General tab mid-task.
  const recordSettingsTab = useCallback(
    (tab: SettingsTabId) =>
      setStack((s) =>
        s.some((f) => f.kind === 'settings' && f.initialTab !== tab)
          ? s.map((f) =>
              f.kind === 'settings' ? { ...f, initialTab: tab } : f,
            )
          : s,
      ),
    [],
  );
  const openAccounts = useCallback(
    () => openSettings('accounts'),
    [openSettings],
  );
  const openSearch = useCallback(() => push({ kind: 'search' }), [push]);
  const openFileImport = useCallback(
    (fileName: string, outcome: FileImportOutcome) =>
      push({ kind: 'fileImport', fileName, outcome }),
    [push],
  );
  const openReminders = useCallback(
    () => push({ kind: 'reminders' }),
    [push],
  );
  const openMoveCopy = useCallback(
    (target: MoveCopyTarget) => push({ kind: 'moveCopy', target }),
    [push],
  );
  const openEventGroup = useCallback(
    (event: CalendarEvent) => push({ kind: 'eventGroup', event }),
    [push],
  );
  const openSendInvitation = useCallback(
    (payload: InvitationSendOffer<CalendarEvent> | { event: CalendarEvent; offer: 'menu' }) =>
      push({ kind: 'sendInvitation', ...payload }),
    [push],
  );
  // A delete the user asked for offers the cancellation of a meeting invited
  // by file once it landed, from wherever it was started (stage 7).
  useEffect(() => onInvitationSendOffer(openSendInvitation), [openSendInvitation]);
  const openEventGroupCarry = useCallback(
    (payload: {
      group: EventGroup;
      anchor: { calendar_id: string; event_id: string };
      before: CarryableFields;
      after: CarryableFields;
      scope?: CarryScope;
      occurrence?: string | null;
      /** The anchor's new row, when the edit made one — see the frame type. */
      successor?: NewGroupMember | null;
      zoneMove?: ZoneMove | null;
      zoneVerdicts?: Record<string, ZoneCarry> | null;
      copyZones?: CopyZonesAsked | null;
      occurrences?: OccurrenceCopiesAsked | null;
      future?: FutureCopiesAsked | null;
      followUp?: InvitationSendOffer<CalendarEvent> | null;
    }) => push({ kind: 'eventGroupCarry', ...payload }),
    [push],
  );
  const openPlanTask = useCallback(
    (task: Task) => push({ kind: 'planTask', task }),
    [push],
  );
  const openSectionDialog = useCallback(
    (listId: string, section: Section | null = null) =>
      push({ kind: 'sectionEdit', listId, section }),
    [push],
  );
  const openTaskMembers = useCallback(
    (listId: string, listName: string, capabilities?: TaskCapabilities) =>
      push({ kind: 'taskMembers', listId, listName, capabilities }),
    [push],
  );
  const openDayStartReview = useCallback(
    (lead?: string) => push({ kind: 'dayStartReview', lead }),
    [push],
  );
  const openContactDialog = useCallback(
    (contact: Contact | null = null, options?: OpenContactOptions) => {
      push({
        kind: 'contact',
        contact,
        listId: options?.listId,
      });
    },
    [push],
  );
  const openSyncConflicts = useCallback(
    () => push({ kind: 'syncConflicts' }),
    [push],
  );
  const openSyncSchemaTooOld = useCallback(
    (required: string, running: string) =>
      push({ kind: 'syncSchemaTooOld', required, running }),
    [push],
  );
  const openSyncStaleResume = useCallback(
    (snapshotAt: string) => push({ kind: 'syncStaleResume', snapshotAt }),
    [push],
  );
  const openSyncAccountsConnect = useCallback(
    (accounts: Account[], reason?: 'restore' | 'repair') =>
      push({ kind: 'syncAccountsConnect', accounts, reason }),
    [push],
  );
  const openFirstLaunchWizard = useCallback(
    ({ notificationStep }: { notificationStep: boolean }) =>
      push({ kind: 'firstLaunchWizard', notificationStep }),
    [push],
  );
  const openNotificationShortcutHint = useCallback(
    () => push({ kind: 'notificationShortcutHint' }),
    [push],
  );

  // The wait of a surface without a dialog: pushed while the write runs,
  // replaced by its notice when it fails. Another dialog may open above it
  // meanwhile (a sync prompt, the day-start review): the wait then changes and
  // takes away only its own frame, never the one on top.
  const openWait = useCallback(
    (reading: boolean) => {
      const id = ++stepWriteIds.current;
      const ours = (frame: DialogMode) => frame.kind === 'stepWrite' && frame.id === id;
      push({ kind: 'stepWrite', id, reading, notice: null });
      // The trigger stack runs with the dialog stack and changes at once:
      // this many entries while the wait's frame is on top.
      const depth = triggerStackRef.current.length;
      const close = async () => {
        if (triggerStackRef.current.length > depth) {
          // A dialog above the wait: take the wait out from under it. The
          // dialog above was opened from inside the wait, which is gone now,
          // so the wait's own trigger becomes the one focus returns to.
          triggerStackRef.current.splice(depth, 1);
          setStack((s) => s.filter((frame) => !ours(frame)));
          return;
        }
        closeRef.current();
        // `close` restores focus over two frames; what the caller says next
        // comes after.
        await new Promise<void>((resolve) =>
          requestAnimationFrame(() =>
            requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
          ),
        );
      };
      // The wait turns into the reason, and the error is marked as said.
      const say = (notice: string, err: unknown): unknown => {
        setStack((s) =>
          s.map((frame) => (ours(frame) ? { kind: 'stepWrite', id, notice } : frame)),
        );
        return markShownInNotice(err);
      };
      return { close, say };
    },
    [push],
  );
  const stepWriteWait = useCallback(
    (failure: (err: unknown) => string): StepWriteWait =>
      async (inSteps, write) => {
        if (!inSteps) return write();
        const wait = openWait(false);
        let result;
        try {
          result = await write();
        } catch (err) {
          throw wait.say(failure(err), err);
        }
        await wait.close();
        return result;
      },
    [openWait],
  );
  const readWait = useCallback(
    (failure: (err: unknown) => string): ReadWait =>
      (read) => {
        const depth = triggerStackRef.current.length;
        let wait: ReturnType<typeof openWait> | null = null;
        return waitingWhenSlow(read, {
          show: () => {
            // A dialog opened in that first moment is not covered: it would
            // lose what was typed into it.
            if (triggerStackRef.current.length !== depth) return false;
            wait = openWait(true);
            return true;
          },
          hide: async () => wait?.close(),
          failed: (err) => wait?.say(failure(err), err) ?? err,
        });
      },
    [openWait],
  );

  const close = useCallback(() => {
    const target = triggerStackRef.current.pop() ?? null;
    // The trigger stack is parallel to the dialog stack, so once we've popped
    // this frame's trigger an empty stack means we're returning to the view (no
    // parent dialog underneath). Only then may we fall back to the view; when a
    // parent dialog remains, its own Modal focus handling takes over.
    const returningToView = triggerStackRef.current.length === 0;
    setStack((s) => s.slice(0, -1));
    // Closing a dialog is the canonical "data may have changed" hint
    // — the user just confirmed an edit / create / delete. Bump
    // unconditionally so useEvents / useTasks refetch on the next
    // tick. Doing it here keeps every existing call site working
    // without remembering to call invalidateData() itself.
    setDataVersion((v) => v + 1);
    // Restore focus on the next animation frame. queueMicrotask was
    // too eager on Chromium — it ran before the React commit that
    // drops `inert` from the shell, so the focus() call hit an inert
    // ancestor and silently landed on <body>. RAF guarantees the
    // DOM has been mutated; we additionally double-check on the
    // next frame and re-focus if the element is no longer the
    // active one (e.g. because useEvents re-rendered after a
    // mutation between the two frames).
    const region = target ? triggerRegionsRef.current.get(target) : undefined;
    const restore = () => {
      if (target && document.body.contains(target)) {
        target.focus({ preventScroll: true });
        return;
      }
      // The trigger is null (a GLOBAL shortcut like Alt+N fired while focus was
      // already on <body>) or was unmounted by the post-close re-render. If we're
      // returning to a view, land focus on the view's focusable container instead
      // of leaving it stranded on <body> — which sits OUTSIDE #app-root's
      // role="application" and drops the screen reader out of application mode.
      // When a parent dialog is re-mounting (returningToView false), the saved
      // element being gone is expected — leave it to that Modal's focus handler.
      if (!returningToView) return;
      // A trigger the re-render replaced: the widget its region marks stands in
      // its place — the backlog's list, once a task created from its "empty"
      // line arrives, whichever comes first, the data or these frames (review
      // of #310). Only what the region marks: a region that marks nothing
      // (the empty backlog, the sidebar) leaves it to the view, as before.
      const standIn =
        region?.isConnected && !region.closest('[inert]')
          ? findMarkedRegionTarget(region)
          : null;
      if (standIn) standIn.focus({ preventScroll: true });
      else focusActiveView();
    };
    requestAnimationFrame(() => {
      restore();
      requestAnimationFrame(() => {
        if (document.activeElement !== target) restore();
      });
    });
  }, []);

  closeRef.current = close;

  const value = useMemo<DialogStateValue>(
    () => ({
      mode,
      frames: stack,
      openEventDialog,
      openTappedEvent,
      chooseEventEditScope,
      openTaskDialog,
      openQuickAdd,
      openQuickAddTask,
      openCreateChooser,
      openSettings,
      recordSettingsTab,
      openAccounts,
      openSearch,
      openReminders,
      openFileImport,
      openMoveCopy,
      openEventGroup,
      openSendInvitation,
      openEventGroupCarry,
      openPlanTask,
      openSectionDialog,
      openTaskMembers,
      openDayStartReview,
      openContactDialog,
      openSyncConflicts,
      openSyncSchemaTooOld,
      openSyncStaleResume,
      openSyncAccountsConnect,
      openFirstLaunchWizard,
      openNotificationShortcutHint,
      close,
      dataVersion,
      invalidateData,
      stepWriteWait,
      readWait,
    }),
    [
      mode,
      stack,
      openEventDialog,
      openTappedEvent,
      chooseEventEditScope,
      openTaskDialog,
      openQuickAdd,
      openQuickAddTask,
      openCreateChooser,
      openSettings,
      recordSettingsTab,
      openAccounts,
      openSearch,
      openReminders,
      openFileImport,
      openMoveCopy,
      openEventGroup,
      openSendInvitation,
      openEventGroupCarry,
      openPlanTask,
      openSectionDialog,
      openTaskMembers,
      openDayStartReview,
      openContactDialog,
      openSyncConflicts,
      openSyncSchemaTooOld,
      openSyncStaleResume,
      openSyncAccountsConnect,
      openFirstLaunchWizard,
      openNotificationShortcutHint,
      close,
      dataVersion,
      invalidateData,
      stepWriteWait,
      readWait,
    ],
  );

  return (
    <DialogStateContext.Provider value={value}>
      {children}
    </DialogStateContext.Provider>
  );
}

