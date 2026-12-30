import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { useTranslation } from 'react-i18next';

import {
  followSavedEventId,
  filledNote,
  importList,
  onInvitationSendOffer,
  onSavedEventIdChange,
  openEvent,
  rowToOpen,
  waitingWhenSlow,
  type ReadWait,
  type StepWriteWait,
} from '@aperio/shared';
import type {
  CameIn,
  EventToOpen,
  Filled,
  ImportList,
  InvitationOffer,
  InvitationSendOffer,
  OccurrenceCancel,
  OpenEditor,
  OpenedFile,
} from '@aperio/shared';

import type {
  AccountRow,
  CalendarEvent,
  Contact,
  Section,
  Task,
  TaskCapabilities,
} from '../api/types';
import { findMarkedRegionTarget, focusActiveView } from '../a11y/focusView';
import { isUnderADialog, oweFocus } from '../a11y/openDialog';
import { DialogStateContext } from './dialogStateContext';
import { useQuestions } from './useQuestions';
import type { SettingsTabId } from '../components/SettingsDialog';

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
  | ({
      kind: 'event';
      /** It keeps what was typed, also while another dialog is on top. */
      editor: OpenEditor;
    } & ImportedInto)
  /** Something to read, with only Close: why an event cannot be opened. */
  | { kind: 'notice'; title: string; sentence: string }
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
      accounts: AccountRow[];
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
  /** A calendar file: the list of its appointments, or what there is to say
   *  of it without one. `list` is kept here, as the editor opened from it
   *  takes the dialog's place. */
  | { kind: 'fileImport'; file: OpenedFile; list: ImportList };

/** What an editor needs to know of the file its event is from. */
interface ImportedInto {
  /** What the import says beside it: what the file held that is not taken over, an
   *  invitation set aside. */
  importNote?: string | null;
  /** Told once the event was created, so that the list it came from can mark it. */
  onImported?: (came: CameIn) => void;
}

export interface OpenEditorOptions extends ImportedInto {
  /** The editor takes the place of the dialog on top, as when a quick add goes on in it: the
   *  focus returns to where that one was opened from. */
  replace?: boolean;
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
  /** Open an event a view shows. */
  openEventDialog: (event: CalendarEvent) => void;
  /** Open an editor. How much of a series is meant is asked before it comes up. Answers the
   *  note its form opened with, `false` where no editor did. */
  openEventEditor: (open: EventToOpen, options?: OpenEditorOptions) => Promise<Filled>;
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
  /** Show what is in a calendar file, or why there is nothing. */
  openFileImport: (file: OpenedFile) => void;
  openMoveCopy: (target: MoveCopyTarget) => void;
  /** Open the event-group dialog for one event. */
  openEventGroup: (event: CalendarEvent) => void;
  /** Offer to send a meeting's invitation as a file (E11), an update, or a
   *  cancellation (stage 7). */
  openSendInvitation: (
    payload: InvitationSendOffer<CalendarEvent> | { event: CalendarEvent; offer: 'menu' },
  ) => void;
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
   *  list from `sync_conflicts` on mount + on every
   *  `sync_conflicts` event. */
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
   *  first-launch wizard right after the device has joined a
   *  dataset (and by the accounts panel for the
   *  same repair) when the snapshot brought in account rows that don't yet
   *  have their secrets on this device. The dialog walks the
   *  user through re-attaching credentials per account. */
  openSyncAccountsConnect: (
    accounts: AccountRow[],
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
   * Consumers like `useCalendarView` / `useTasks` watch it as a dependency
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
   * same dialog says `failure(err)`, focused, with only Close (210). Settles
   * after the dialog is gone on success.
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
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const { begin, questionDialog } = useQuestions();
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

  /** What has the focus, to give it back to. */
  const triggerNow = () => {
    const el = document.activeElement;
    const trigger = el instanceof HTMLElement && el !== document.body ? el : null;
    const region = trigger?.closest<HTMLElement>('[data-region]');
    if (trigger && region) triggerRegionsRef.current.set(trigger, region);
    return trigger;
  };

  const push = useCallback((next: DialogMode, trigger = triggerNow()) => {
    triggerStackRef.current.push(trigger);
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

  // The stack as it is now, for what comes back later.
  const stackRef = useRef(stack);
  stackRef.current = stack;
  const openEventEditor = useCallback(
    async (open: EventToOpen, { replace = false, ...imported }: OpenEditorOptions = {}) => {
      // One is asked about already.
      const asker = begin();
      if (asker === null) return false;
      const under = stackRef.current.at(-1);
      const trigger = triggerNow();
      const opens = await openEvent(open, t, language, asker);
      if (opens === null) return false;
      const isStillOnTop = stackRef.current.at(-1) === under;
      if ('why' in opens) {
        const isStored = open.opens === 'row';
        const title = t(isStored ? 'dialogs.event.editTitle' : 'dialogs.event.newTitle');
        push({ kind: 'notice', title, sentence: opens.why });
        return false;
      }
      // The dialog it was to go on from has been closed.
      if (replace && !isStillOnTop) return false;
      const next: DialogMode = { kind: 'event', editor: opens.editor, ...imported };
      if (replace) replaceTop(next);
      else push(next, isStillOnTop ? trigger : undefined);
      return filledNote(opens.editor);
    },
    [begin, push, replaceTop, t, language],
  );
  const openEventDialog = useCallback(
    (event: CalendarEvent) => void openEventEditor(rowToOpen(event)),
    [openEventEditor],
  );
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
      // (see `replaceTop`) so focus returns to the original opener on close.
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
    (file: OpenedFile) =>
      push({ kind: 'fileImport', file, list: importList(file.events.map(({ event }) => event)) }),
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
    (accounts: AccountRow[], reason?: 'restore' | 'repair') =>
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
      // The wait turns into the reason.
      const say = (notice: string, err: unknown): unknown => {
        setStack((s) =>
          s.map((frame) => (ours(frame) ? { kind: 'stepWrite', id, notice } : frame)),
        );
        return err;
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
    // unconditionally so useCalendarView / useTasks refetch on the next
    // tick. Doing it here keeps every existing call site working
    // without remembering to call invalidateData() itself.
    setDataVersion((v) => v + 1);
    // Restore focus on the next animation frame. queueMicrotask was
    // too eager on Chromium — it ran before the React commit that
    // drops `inert` from the shell, so the focus() call hit an inert
    // ancestor and silently landed on <body>. RAF guarantees the
    // DOM has been mutated; we additionally double-check on the
    // next frame and re-focus if the element is no longer the
    // active one (e.g. because useCalendarView re-rendered after a
    // mutation between the two frames).
    const region = target ? triggerRegionsRef.current.get(target) : undefined;
    const restore = () => {
      if (isUnderADialog(target)) {
        oweFocus(restore);
        return;
      }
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
      openEventEditor,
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
      openEventEditor,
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
      {questionDialog}
    </DialogStateContext.Provider>
  );
}

