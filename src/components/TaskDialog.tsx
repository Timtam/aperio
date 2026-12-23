import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { useTranslation } from 'react-i18next';

import { DescriptionLinks } from './DescriptionLinks';
import { SignatureButton } from './SignatureButton';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { useDateFormat } from '../intl/dateFormat';
import {
  createSection,
  createTask as apiCreateTask,
  deleteSection,
  deleteTask,
  showContextMenu,
  taskListMembers,
  updateSection,
  updateTask,
  type ContextMenuItemRequest,
} from '../api/client';
import {
  assigneeField,
  type AssigneePool,
  assigneePoolErrorMessage,
  assigneesAfterMove,
  autoDateOnStart,
  clampAssignees,
  type CodedError,
  cascadeWaits,
  deletionMayWait,
  effortSuffix,
  eventWriteFailureReason,
  eventWriteLeftover,
  failureOfWrites,
  familyNotAllSentence,
  findOffer,
  fromBackend as recurrenceFromBackend,
  isImportantPriority,
  joinNames,
  movedSentence,
  moveStoppedSentence,
  normalPriority,
  offerOptions,
  offerUsable,
  partlySavedCauseReason,
  pendingEditorNote,
  pendingSuffix,
  planAncestorRecompute,
  planStatusCascade,
  prefillTarget,
  priorityMarker,
  prioritySuffix,
  readFailureSentence,
  selectableTaskLists,
  selfAssignOnStatusChange,
  statusI18nKey,
  statusMarker,
  type StatusWrite,
  stoppedFamily,
  TASK_RECURRENCE_DEFAULT,
  taskAssignmentMode,
  taskPrefillFrom,
  type TaskRecurrenceValue,
  taskTimeLossQuestion,
  toBackend as recurrenceToBackend,
  withLaterForBusy,
  WITHOUT_TIMES,
  writeAfterLanded,
  writeErrorMessage,
  writeNeverLanded,
  writeStatusLanded,
} from '@aperio/shared';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { todayIsoKey } from '../intl/taskDay';
import type {
  Reminder,
  Task,
  TaskEffort,
  TaskPriority,
  TaskStatus,
  TaskUser,
} from '../api/types';
import { useCalendarStore } from '../state/calendarStoreContext';
import type { SectionWrite } from '../state/CalendarStore';
import { sectionColorAfterLanded } from '../state/sectionColor';
import { currentUserForOpened, currentUserForPress } from '../state/currentUser';
import { useViewState } from '../state/viewStateContext';
import { timeInputStep } from '../state/timeStep';
import {
  canAssignSection,
  canMoveTaskBetweenLists,
  canRecur,
  canSetTaskSpan,
  canSetTaskTime,
} from '../state/taskMoves';
import { useDialogState } from '../state/dialogStateContext';
import { useTaskCascadeEnabled } from '../state/taskCascadeContext';
import { useTasks } from '../state/useTasks';
import { deletedOrWaiting, withWaiting } from '../state/waitingWords';
import { useTaskPriorityAction } from '../state/useTaskPriority';
import { useTaskStatusActions } from '../state/useTaskStatusToggle';
import { readLastUsedTaskList, writeLastUsedTaskList } from './lastUsedTaskList';
import { AssigneePicker } from './AssigneePicker';
import { ColorLabelSelect } from './ColorLabelSelect';
import { Modal } from './Modal';
import { ConfirmDialog } from './ConfirmDialog';
import { PendingGlyph } from './PendingGlyph';
import { TitleSuggestBox } from './TitleSuggestBox';
import {
  rankTaskSuggestions,
  useTitleSuggestions,
} from '../state/useTitleSuggestions';
import { RemindersEditor } from './RemindersEditor';
import { SoundPrefField } from './SoundPrefField';
import { TaskRecurrenceSelector } from './TaskRecurrenceSelector';

/** Day presets offered for the per-task "remind me N days before the deadline"
 *  override. `null` (no override) is the implicit default and uses the global
 *  `tasks.deadlineCountdownDays`. */
const DEADLINE_REMINDER_PRESETS = [1, 2, 3, 5, 7, 14] as const;
/** Sentinel value for the "Default (global)" `<option>`; maps to/from `null`.
 *  Zero is safe — "0 days before" is never a real preset. */
const DEADLINE_REMINDER_DEFAULT = 0;

/**
 * Task create / edit dialog (DESIGN.md section 9.9).
 *
 * Phase 4a fields: title, list, status, priority, deadline type
 * (none/scheduled/on/by), date, optional time, description. Sub-tasks,
 * recurrence, color labels, reminders, and sound overrides land in
 * later waves.
 */
export interface TaskDialogProps {
  isOpen: boolean;
  onClose: () => void;
  task: Task | null;
  /** Pre-selected list when creating a new task. */
  defaultListId?: string;
  /** ISO date used to pre-fill scheduled_date when creating. */
  defaultDate?: string;
  /** Pre-fill the title when creating — carries the in-progress title over
   *  from the quick-add dialog's "more details" hand-off. */
  defaultTitle?: string;
  /** An earlier task to fill this one from — the quick-add's hand-off when the
   *  user picked one of its offers. Everything but the dates travels; see
   *  `taskPrefillFrom`. Create only. */
  prefillFrom?: Task | null;
  /** The caller chose `defaultListId` deliberately, so `prefillFrom` must
   *  leave it alone. The quick-add sets it only when its picker was left on
   *  something other than the default it showed (decision 160). */
  targetPinned?: boolean;
}


interface FormState {
  title: string;
  listId: string;
  /** Section id within `listId`, or '' for ungrouped. Only meaningful
   *  when the list's adapter declares the `sections` capability. */
  sectionId: string;
  status: TaskStatus;
  priority: TaskPriority;
  effort: TaskEffort;
  // Two independent date+time slots — replacing the old `deadlineMode`
  // + single date/time fields. Each pair maps directly onto the
  // matching wire fields (`scheduled_*` / `deadline_*`); an empty
  // date string means the slot is unset. Time without date is
  // impossible in the UI (the time input is disabled when the date
  // is empty) and would also fail the DB CHECK constraint.
  scheduledDate: string;
  scheduledTime: string;
  scheduledEndTime: string;
  deadlineDate: string;
  deadlineTime: string;
  /** Per-task override for how many days before the deadline the early
   *  reminder fires. `null` ⇒ use the global `tasks.deadlineCountdownDays`.
   *  Only meaningful while a deadline date is set. */
  deadlineReminderDays: number | null;
  description: string;
  colorLabel: string | null;
  recurrence: TaskRecurrenceValue;
  reminders: Reminder[];
  /** Users this task is assigned to (DESIGN §9.7). */
  assignees: TaskUser[];
}

export function TaskDialog({
  isOpen,
  onClose,
  task: taskProp,
  defaultListId,
  defaultDate,
  defaultTitle,
  prefillFrom,
  targetPinned,
}: TaskDialogProps) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const fmt = useDateFormat();
  const {
    taskLists,
    selectedTaskListIds,
    colorLabels,
    sectionsByList,
    sectionsWritten,
    sectionsReadFailure,
    loadSections,
  } = useCalendarStore();
  const { showHiddenTaskListTargets, timeStepMinutes } = useViewState();
  const { tasks } = useTasks();
  const { invalidateData } = useDialogState();
  // The task a save created whose staged subtasks did not all follow: it
  // stands, so the editor edits it from then on — its fields go out as an
  // update, and the next Save makes the drafts still left under it (273;
  // Toni, 2026-10-24). Creating it again would make two.
  const [createdTask, setCreatedTask] = useState<Task | null>(null);
  const task = taskProp ?? createdTask;
  // The people the form held on each list it left, in this opening: arrow
  // keys on the list select change the list at every step, and coming back
  // to a list must not cost the people picked there, saved or not.
  const assigneesLeftOn = useRef(new Map<string, TaskUser[]>());
  useEffect(() => {
    if (!isOpen) {
      setCreatedTask(null);
      assigneesLeftOn.current.clear();
    }
  }, [isOpen]);
  // Shared status actions — they own the parent/subtask cascade
  // (taskCascade.ts) and the SR announce. Used both for the listbox
  // Space-toggle and the per-row context menu.
  const { toggle: toggleSubtaskAction, set: setSubtaskAction } =
    useTaskStatusActions();
  const setSubtaskPriority = useTaskPriorityAction();
  // Settings → Tasks → "couple parent and subtask status" + auto-date
  // toggle. The first short-circuits both planners; the second drops
  // the `todayKey` companion-write so a started backlog task isn't
  // auto-pinned to today.
  const {
    enabled: cascadeEnabled,
    autoDate,
    autoSelfAssign,
    priorityScale,
  } = useTaskCascadeEnabled();

  const isEdit = task !== null;
  // Subtask = a task that has a parent. The list dropdown locks
  // for these; their list always tracks their parent's. The flag
  // also drives the cascade decision on save below.
  const isSubtask = task !== null && task.parent_id !== null;
  const subtaskHintId = useId();
  const moveLockHintId = useId();
  const sectionFieldId = useId();
  const sectionUnreadId = useId();
  const assigneeFailureId = useId();
  const assigneeLabelId = useId();

  // Subtasks: children of the task currently being edited. Only
  // meaningful in edit mode — a brand-new task has no id yet, so
  // children can't reference it. Filtering here over the global
  // task list keeps the dialog in sync with TaskView whenever the
  // user (or a sync) mutates a child elsewhere.
  const subtasks = useMemo<Task[]>(() => {
    if (!task) return [];
    return tasks.filter((row) => row.parent_id === task.id);
  }, [tasks, task]);

  // Does the edited task's list support subtasks? Gates the
  // add-subtask affordance. Absent capabilities default to the
  // cal-core-native "subtasks: true", so local + simple backends keep
  // the feature; an adapter that declares `subtasks: false` (e.g. EWS)
  // hides it. Existing children stay visible regardless.
  const supportsSubtasks = useMemo(() => {
    if (!task) return true;
    const list = taskLists.find((l) => l.id === task.list_id);
    return list?.task_capabilities?.subtasks ?? true;
  }, [task, taskLists]);

  const [newSubtaskTitle, setNewSubtaskTitle] = useState('');
  const [subtaskBusy, setSubtaskBusy] = useState(false);
  // Listbox focus: aria-activedescendant index into `subtasks`. The
  // listbox owns the single tab stop; arrow keys move this counter
  // and the option with the matching id lights up as the focused
  // descendant — same pattern TaskView uses.
  const [focusedSubtaskIdx, setFocusedSubtaskIdx] = useState(0);
  const subtaskListId = useId();
  const subtaskItemId = useCallback(
    (i: number) => `${subtaskListId}-item-${i}`,
    [subtaskListId],
  );

  useEffect(() => {
    if (focusedSubtaskIdx >= subtasks.length) {
      setFocusedSubtaskIdx(Math.max(0, subtasks.length - 1));
    }
  }, [subtasks.length, focusedSubtaskIdx]);

  // Deleting the last subtask unmounts the focused listbox <ul> (replaced by the
  // empty note), dropping focus to <body> — out of the modal's role=application.
  // On the non-empty→empty transition, land focus on the still-mounted add-input
  // (a natural, announceable spot) or the empty note, keeping NVDA in the dialog.
  const prevSubtaskLen = useRef(subtasks.length);
  useEffect(() => {
    if (prevSubtaskLen.current > 0 && subtasks.length === 0) {
      // Only repark when focus was actually stranded on <body>/null — a remote
      // deletion of the last subtask (a synced subtasks-supporting list) must
      // NOT steal focus from a field the user is editing. The add-input and the
      // empty note both live inside the subtasks fieldset, which itself unmounts
      // on a subtasks:false list once the last child is gone, so fall through to
      // the always-present section select / title input.
      const active = document.activeElement;
      if (active === document.body || active === null) {
        (
          subtaskInputRef.current ??
          subtaskEmptyRef.current ??
          sectionSelectRef.current ??
          titleInputRef.current
        )?.focus({ preventScroll: true });
      }
    }
    prevSubtaskLen.current = subtasks.length;
  }, [subtasks.length]);

  // Closing the inline section editor (Cancel, save, or Escape) unmounts the
  // focused control; deleting a section unmounts the delete button. Both would
  // drop focus to <body>. Return focus to the stable section <select> whenever
  // the editor closes. The was-open guard keeps this from stealing Modal's
  // open-focus (on mount sectionMode is already null → no-op).
  const [sectionMode, setSectionMode] = useState<'create' | 'rename' | null>(
    null,
  );
  const sectionEditorWasOpen = useRef(false);
  useEffect(() => {
    if (sectionMode !== null) {
      sectionEditorWasOpen.current = true;
    } else if (sectionEditorWasOpen.current) {
      sectionEditorWasOpen.current = false;
      // Only repark when the editor's own control had focus and thus dropped to
      // <body> when it unmounted — NOT when the editor closed as a side effect
      // of a list-picker change (the reset effect sets sectionMode = null on a
      // listId change; focus is then on the list <select>, which we must not
      // steal).
      if (document.activeElement === document.body) {
        sectionSelectRef.current?.focus({ preventScroll: true });
      }
    }
  }, [sectionMode]);
  const initialState = useMemo<FormState>(
    () =>
      buildInitialState(
        task,
        defaultListId,
        defaultDate,
        defaultTitle,
        taskLists,
        selectedTaskListIds,
      ),
    [task, defaultListId, defaultDate, defaultTitle, taskLists, selectedTaskListIds],
  );

  const [form, setForm] = useState<FormState>(initialState);
  const formRef = useRef(form);
  formRef.current = form;
  /** Said under the list picker when an accepted offer's list could not be
   *  used — the task twin of the event editor's calendar note. */
  const [prefillListNote, setPrefillListNote] = useState<string | null>(null);
  /**
   * Earlier tasks with this name, offered while a NEW one is typed.
   *
   * Only while creating: opening an existing task and touching its title must
   * not offer to overwrite it with an older version of itself.
   */
  const titleMatches = useTitleSuggestions(form.title, 'tasks', !isEdit && isOpen);
  const titleOptions = useMemo(
    () =>
      offerOptions(
        rankTaskSuggestions(titleMatches, form.title, offerUsable(taskLists)),
        (task) => task.list_id,
        taskLists,
        (name) => t('suggestions.hintReadOnly', { name }),
      ),
    [titleMatches, form.title, taskLists, t],
  );
  /**
   * Fill the editor from an earlier task.
   *
   * Split out from the suggestion list because the QUICK-ADD hands one in
   * too: picking an offer there opens this editor already filled, instead of
   * filling a one-line capture form the user then has to expand anyway.
   */
  const applyTaskPrefill = useCallback(
    (source: Task, opts: { keepList?: boolean } = {}): string | null => {
      const fill = taskPrefillFrom(source);
      // Where it goes: the offer's list, unless it is a subtask (glued to its
      // parent's list), the caller pinned one, or that list takes no new
      // tasks — which is then SAID, as for appointments (decision 161).
      const target = prefillTarget(
        fill.list_id,
        taskLists,
        isSubtask || opts.keepList === true,
      );
      setForm((prev) => {
        const listId = target.kind === 'offer' ? target.id : prev.listId;
        // A suggestion that moves the form to another list leaves this one:
        // a return through the list field gives back whom the form held
        // here then, never an older set.
        if (listId !== prev.listId) assigneesLeftOn.current.set(prev.listId, prev.assignees);
        return {
          ...prev,
          title: fill.title,
          description: fill.description ?? '',
          priority: fill.priority as FormState['priority'],
          effort: fill.effort as FormState['effort'],
          colorLabel: fill.color_label,
          reminders: fill.reminders as Reminder[],
          recurrence: recurrenceFromBackend(fill.recurrence),
          deadlineReminderDays: fill.deadline_reminder_days,
          // The DAYS stay exactly as they were: what makes this a new task is
          // when it is due, and that came from wherever the user opened the
          // editor. The list travels, though — a task called this belongs where
          // the last one did — unless it is a subtask, which is glued to its
          // parent's list.
          // …unless it is a subtask, glued to its parent's list, or the caller
          // pinned one: the quick-add does that when the user picked a list
          // there instead of leaving its default.
          listId,
        };
      });
      const kept = taskLists.find((l) => l.id === formRef.current.listId)?.name;
      const note =
        target.kind === 'readOnly'
          ? kept
            ? t('dialogs.task.prefillListReadOnlyInto', {
                list: target.name,
                target: kept,
              })
            : t('dialogs.task.prefillListReadOnly', { list: target.name })
          : target.kind === 'unknown'
            ? kept
              ? t('dialogs.task.prefillListUnknownInto', { target: kept })
              : t('dialogs.task.prefillListUnknown')
            : null;
      setPrefillListNote(note);
      return note;
    },
    [isSubtask, taskLists, t],
  );

  const acceptTitleSuggestion = useCallback(
    (key: string) => {
      // By list AND id: two task servers count from the same 1.
      const source = findOffer(titleMatches, key, (task) => task.list_id);
      return source ? applyTaskPrefill(source) : null;
    },
    [titleMatches, applyTaskPrefill],
  );

  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  // Create mode only: subtask titles staged on the form. A brand-new
  // parent has no id yet, so children can't be written until it exists —
  // we collect titles here and create them right after the parent on Save.
  const [draftSubtasks, setDraftSubtasks] = useState<string[]>([]);
  // What the editor says in place of the form once a save landed in part:
  // saving again would write twice what stands (273, 277).
  const { notice, showNotice } = useCloseOnlyNotice();
  // Date inputs for the two optional slots. The "clear" buttons move
  // focus here after wiping the slot (the button itself unmounts once
  // the date is empty, so focus would otherwise fall to <body>).
  const scheduledDateRef = useRef<HTMLInputElement>(null);
  const deadlineDateRef = useRef<HTMLInputElement>(null);
  // The time fields take focus back when only the TIME is cleared — the field
  // stays, so leaving focus on a button that has just vanished would strand it.
  const scheduledTimeRef = useRef<HTMLInputElement>(null);
  const deadlineTimeRef = useRef<HTMLInputElement>(null);
  // The edit-mode "add subtask" input. Focus returns here after each add so the
  // user can keep typing the next subtask (the button blurs to <body> when its
  // title clears — this keeps focus inside the dialog).
  const subtaskInputRef = useRef<HTMLInputElement>(null);
  // The stable section <select>: focus lands here after a section is deleted or
  // the inline section editor closes, so focus never falls to <body>.
  const sectionSelectRef = useRef<HTMLSelectElement>(null);
  // Landing spot when the subtask list empties out (its listbox unmounts).
  const subtaskEmptyRef = useRef<HTMLParagraphElement>(null);
  // Always-present top-of-form field: the last-resort repark target when the
  // whole subtasks fieldset unmounts (a subtasks:false list whose last child is
  // deleted — then the add-input AND the empty note are both gone).
  const titleInputRef = useRef<HTMLInputElement>(null);
  // Tracks whether the user changed the Status field by hand. While false, the
  // sync effect below keeps the field mirroring the live store status (so a
  // subtask cascade shows up in the dropdown); once true, the field is the
  // user's and Save treats the status as an explicit change.
  const statusTouched = useRef(false);
  // Assignee picker data (DESIGN §9.7): the targeted list's member pool
  // + the connected account's own id, loaded per list when open. The pool
  // keeps where its read stands, so a failure is said, not an empty list
  // that hides the field (decision 130); a retry reads it again.
  const [pool, setPool] = useState<AssigneePool>({ status: 'ready', members: [] });
  const [poolRead, setPoolRead] = useState(0);
  const [currentUserId, setCurrentUserId] = useState<string | null>(null);

  // Live mirrors for the pristine check below — refs, so the reset effect
  // reads the CURRENT values without needing them as deps (which would
  // re-run it on every keystroke).
  /** See the twin in EventDialog: cleared by the reset effect, which is the
   *  only thing that can undo a prefill. */
  const prefillApplied = useRef<string | null>(null);
  /** Counts the resets that put the baseline back. The prefill effect lists
   *  it, so it lands again on top of every one: a reset can run before the
   *  prefill's own update has rendered — a store pushing synchronously renders
   *  ahead of the effects' updates — find the form still pristine, and queue
   *  the baseline behind the prefill (Toni's release log, 2026-10-31). */
  const [baselineResets, setBaselineResets] = useState(0);
  /** Which prefill's refusal has been said in this opening; the reset does
   *  not clear it (see the twin in EventDialog). */
  const prefillAnnounced = useRef<string | null>(null);
  const draftSubtasksRef = useRef(draftSubtasks);
  draftSubtasksRef.current = draftSubtasks;
  const newSubtaskTitleRef = useRef(newSubtaskTitle);
  newSubtaskTitleRef.current = newSubtaskTitle;
  // The initialState this dialog last reset to — the baseline the pristine
  // check compares against.
  const appliedInitialRef = useRef<FormState | null>(null);

  useEffect(() => {
    if (!isOpen) return;
    // `initialState` re-derives while the dialog is OPEN whenever its memo
    // inputs churn identity — routinely: every background task-list catalog
    // refresh (CacheSyncListener → refreshTaskLists) rebuilds `taskLists`
    // and the selection Set. Resetting then silently wiped the user's
    // in-progress form back to the defaults (status to 'open', edits gone)
    // with no announcement — a screen-reader user saved a task whose fields
    // had been swapped under them. So: adopt a fresh initialState only
    // while the form is still PRISTINE (byte-identical to the last one we
    // applied, no staged subtasks, nothing typed in the subtask box). Once
    // the user touched anything, their form wins until the dialog closes.
    const baseline = appliedInitialRef.current;
    const firstHydrate = baseline === null;
    const pristine =
      firstHydrate ||
      ((formRef.current === baseline ||
        JSON.stringify(formRef.current) === JSON.stringify(baseline)) &&
        draftSubtasksRef.current.length === 0 &&
        newSubtaskTitleRef.current === '');
    if (!pristine) return;
    // A form back on its baseline may still have left other lists in this
    // opening, so what it held there stays; a reset that moves it to
    // another list leaves this one, like the list field.
    if (!firstHydrate && formRef.current.listId !== initialState.listId) {
      assigneesLeftOn.current.set(formRef.current.listId, formRef.current.assignees);
    }
    appliedInitialRef.current = initialState;
    setForm(initialState);
      // Whatever the prefill put on top of the baseline is gone with it, so
      // it has to be allowed to land again. Without this the prefill latched
      // itself off after its first run and a SECOND reset simply won.
      //
      // That second reset is not hypothetical: React's StrictMode double-
      // invokes passive effects on every mount in dev, and the two effects
      // run in the same commit. Pass one: the reset takes its `firstHydrate`
      // shortcut and queues `setForm(initialState)`; the prefill then queues
      // its own updater on top. Nothing has RENDERED yet, so in pass two
      // `formRef.current` is still the seed object — the pristine test passes
      // by identity — and the reset queues `setForm(initialState)` a third
      // time, now AFTER the prefill's updater. React drains the queue in
      // order and the baseline wins. Only the title survived, because that
      // one rides `defaultTitle` into the baseline rather than through here.
      //
      // Declaration order alone cannot fix that: it orders the two effects
      // within ONE pass, and this is the same effect running twice. Nor is it
      // only StrictMode: a release build re-runs the reset alone, before the
      // prefill's update has rendered, so the prefill has to run again after
      // it (`baselineResets`).
      prefillApplied.current = null;
    setBaselineResets((count) => count + 1);
    statusTouched.current = false;
    setError(null);
    // Only on the first hydrate, as in EventDialog: a later pristine reset
    // re-derives the same form, and a refusal that left it unchanged would
    // otherwise lose its note with nothing to bring it back.
    if (firstHydrate) setPrefillListNote(null);
    setDraftSubtasks([]);
    setNewSubtaskTitle('');
  }, [isOpen, initialState]);

  /**
   * A prefill handed in by the quick-add, applied once per opening.
   *
   * Declared AFTER the reset effect on purpose — see the twin comment in
   * EventDialog. Above it, the reset's `firstHydrate` shortcut wiped the whole
   * prefill in the same commit and left only the title, which arrives
   * separately as `defaultTitle`.
   *
   * `targetPinned` is the quick-add saying it does not want its list touched,
   * because the user chose one there rather than leaving the default.
   */
  useEffect(() => {
    if (!isOpen || isEdit || !prefillFrom) {
      if (!isOpen) {
        prefillApplied.current = null;
        prefillAnnounced.current = null;
      }
      return;
    }
    // No catalog yet: every list would read as unknown, and the latch would
    // keep that refusal (see the twin in EventDialog).
    if (taskLists.length === 0) return;
    if (prefillApplied.current === prefillFrom.id) return;
    prefillApplied.current = prefillFrom.id;
    const note = applyTaskPrefill(prefillFrom, { keepList: targetPinned === true });
    // The fill and the refusal as one sentence, once per opening — see the
    // twin in EventDialog.
    if (note && prefillAnnounced.current !== prefillFrom.id) {
      prefillAnnounced.current = prefillFrom.id;
      announce(`${t('suggestions.applied', { title: prefillFrom.title })} ${note}`);
    }
  }, [
    isOpen,
    isEdit,
    prefillFrom,
    targetPinned,
    taskLists.length,
    applyTaskPrefill,
    announce,
    t,
    baselineResets,
  ]);

  // Mirror a subtask-cascade-updated status into the Status field while the
  // editor is open — the DISPLAY half of the fix (the persistence half is in
  // onSubmit). Matches the mobile editor's `syncParent`. Edit mode only (a
  // brand-new task has no store row), and only until the user changes the field
  // by hand.
  const liveStatus = task
    ? tasks.find((tt) => tt.id === task.id)?.status
    : undefined;
  useEffect(() => {
    if (liveStatus === undefined || statusTouched.current) return;
    setForm((f) => (f.status === liveStatus ? f : { ...f, status: liveStatus }));
  }, [liveStatus]);

  // Section assignment (TASKS-11): the list the form currently targets
  // drives which sections are offered and whether the picker shows at
  // all. Cross-list moves are gated on the *source* list's
  // move_between_projects (Todoist locks it).
  const listForSections = taskLists.find((l) => l.id === form.listId);
  // Google Tasks and Exchange keep whole days: the write goes
  // through, the server drops the time, and the next refresh returns a task
  // with no time and no error. Ask the adapter rather than offering a control
  // whose value cannot survive.
  const timeOfDayStorable = canSetTaskTime(listForSections);
  // The block's end. Rarer than a time — only the local store, CalDAV, Vikunja
  // and Todoist keep one — and meaningless without a start, so it appears only
  // once the day has a time on it.
  const spanStorable = canSetTaskSpan(listForSections);
  const sourceList = task
    ? taskLists.find((l) => l.id === task.list_id)
    : undefined;
  // Create mode: does the target list support subtasks? (Edit mode uses
  // `supportsSubtasks`, keyed off the existing task's list.) Defaults to
  // the cal-core-native "subtasks: true" when capabilities are absent.
  const createSupportsSubtasks = useMemo(
    () =>
      task ? false : (listForSections?.task_capabilities?.subtasks ?? true),
    [task, listForSections],
  );
  // Whether the list the form points at can hold the drafts still staged —
  // in create mode, and in the edit of a task this editor created.
  const draftsFit = listForSections?.task_capabilities?.subtasks ?? true;
  const sectionsEnabled = canAssignSection(listForSections);
  // How many people the TARGET list's source can hold on one task. Gates the
  // picker entirely (`none`) and, above that, whether it offers more than one
  // — a source that keeps a single assignee must not be asked for two, or the
  // second is dropped on write with the save still reporting success.
  const assignmentMode = taskAssignmentMode(listForSections);
  // A list that holds ONE assignee has to trim the form, not just the
  // picker: the form would otherwise still carry both, the save would
  // send both, and the adapter would drop one without saying so. Keyed on the
  // mode alone — the only thing that can make an existing selection too big.
  useEffect(() => {
    if (assignmentMode !== 'single') return;
    setForm((prev) => {
      const trimmed = clampAssignees(assignmentMode, prev.assignees);
      return trimmed.length === prev.assignees.length
        ? prev
        : { ...prev, assignees: trimmed };
    });
  }, [assignmentMode]);
  const canMoveLists = canMoveTaskBetweenLists(sourceList);
  // Lock the list picker when editing a task whose source adapter
  // can't reparent tasks (Todoist). Creation is unaffected — you can
  // always pick the list for a brand-new task.
  const moveLocked = isEdit && !canMoveLists;
  // A list whose sections could not be read still shows the ones written
  // here, so the picker says where the task is filed.
  const sectionsForList = useMemo(
    () => sectionsByList[form.listId] ?? sectionsWritten[form.listId] ?? [],
    [sectionsByList, sectionsWritten, form.listId],
  );
  // Said with the picker, so "No section" is not taken for the task's place.
  const sectionsUnread =
    form.listId in sectionsReadFailure && !(form.listId in sectionsByList)
      ? readFailureSentence('dialogs.task.section.unread', sectionsReadFailure[form.listId], t)
      : null;
  // The edited task's own section, while its list's sections could not be
  // read: offered by id alone, since its name is not known.
  const ownSectionUnread =
    sectionsUnread &&
    task?.section_id &&
    form.listId === task.list_id &&
    !sectionsForList.some((s) => s.id === task.section_id)
      ? task.section_id
      : null;
  // The section picked is one whose name is known: only that one can be
  // renamed or deleted here.
  const sectionKnown = sectionsForList.some((s) => s.id === form.sectionId);
  // The day presets for the per-task early-reminder override, plus the
  // current value spliced in (sorted) when it's a non-null override that
  // isn't one of the presets — e.g. a `10` synced from another device. Keeps
  // the <select> from silently showing the wrong option for a value the user
  // never picked here but that does round-trip on save.
  const deadlineReminderChoices = useMemo(() => {
    const set = new Set<number>(DEADLINE_REMINDER_PRESETS);
    if (form.deadlineReminderDays != null) {
      set.add(form.deadlineReminderDays);
    }
    return [...set].sort((a, b) => a - b);
  }, [form.deadlineReminderDays]);
  // Sections are user-managed (create / rename / delete) on local lists
  // and on providers that declare `manageable_sections` (Todoist,
  // Vikunja). Providers without it expose sections read-only — we just
  // offer the picker. (Local lists report the capability too.)
  const sectionsManageable =
    sectionsEnabled &&
    !!listForSections?.task_capabilities?.manageable_sections;

  // Pull the target list's sections when the picker is relevant.
  useEffect(() => {
    if (isOpen && sectionsEnabled && !(form.listId in sectionsByList)) {
      void loadSections(form.listId);
    }
  }, [isOpen, sectionsEnabled, form.listId, sectionsByList, loadSections]);

  // Load the assignee pool + "me" identity for the targeted list. Empty
  // for local lists / providers without sharing — whose lists hold no
  // assignees, so the field is hidden there anyway. A failed read is kept
  // as such: the field says why, instead of disappearing.
  useEffect(() => {
    if (!isOpen || !form.listId) {
      setPool({ status: 'ready', members: [] });
      setCurrentUserId(null);
      return;
    }
    let cancelled = false;
    setPool({ status: 'loading' });
    void taskListMembers(form.listId)
      .then((m) => {
        if (!cancelled) setPool({ status: 'ready', members: m });
      })
      .catch((error: unknown) => {
        if (!cancelled) setPool({ status: 'failed', error });
      });
    void currentUserForOpened(form.listId)
      .then((u) => {
        if (!cancelled) setCurrentUserId(u?.id ?? null);
      })
      .catch(() => {
        if (!cancelled) setCurrentUserId(null);
      });
    return () => {
      cancelled = true;
    };
  }, [isOpen, form.listId, poolRead]);
  const assignees = assigneeField(assignmentMode, pool);
  // Each state of the field is its own element, so a change of state removes
  // the one that had focus: "Try again" unmounts the moment it is pressed, and
  // the loading note does when the people arrive. Focus then fell to the page,
  // out of the dialog's reach for a screen reader. When focus was in the field
  // and has fallen out, the new state's element takes it — and speaks for
  // itself: the notes carry their sentence, the retry button its failure, the
  // picker's select its label, which it is preferred for over a chip's
  // "Remove". Only focus that fell out is recovered: a blur to nowhere (a
  // click on the dialog's text) leaves the flag set, and taking focus from the
  // list select then let arrow keys meant for the list assign a person.
  const assigneeFieldRef = useRef<HTMLDivElement>(null);
  const focusInAssignees = useRef(false);
  useLayoutEffect(() => {
    if (!focusInAssignees.current) return;
    const field = assigneeFieldRef.current;
    const active = document.activeElement;
    if (!field || (active !== null && active !== document.body)) return;
    const target =
      field.querySelector<HTMLElement>('select') ??
      field.querySelector<HTMLElement>('button, input, [tabindex="0"]');
    target?.focus({ preventScroll: true });
  }, [assignees]);

  // If the chosen section no longer belongs to the selected list (the
  // user switched lists), drop it back to ungrouped.
  useEffect(() => {
    if (
      form.sectionId &&
      form.listId in sectionsByList &&
      !sectionsForList.some((s) => s.id === form.sectionId)
    ) {
      setForm((prev) => ({ ...prev, sectionId: '' }));
    }
  }, [form.sectionId, form.listId, sectionsByList, sectionsForList]);

  // ── Section management (local lists only) ───────────────────────────
  // `sectionMode` reveals an inline name input for create / rename; the
  // commands persist immediately (like subtasks) and reload the list's
  // sections so the picker reflects the change. (`sectionMode` is declared
  // above, next to the focus-return effect that watches it.)
  const [sectionDraft, setSectionDraft] = useState('');
  // Color label bound while creating / editing a section in the inline
  // editor. The section color cascades to its colorless tasks.
  const [sectionColorDraft, setSectionColorDraft] = useState<string | null>(
    null,
  );
  const [sectionBusy, setSectionBusy] = useState(false);
  // A section write's failure, said at the section field rather than in the
  // form's error: the next section write clears it, and the task's own save
  // failure is not touched.
  const [sectionError, setSectionError] = useState<string | null>(null);

  // Reset the inline editor whenever the dialog re-opens or the target
  // list changes (its sections — and thus what's manageable — differ).
  useEffect(() => {
    setSectionMode(null);
    setSectionDraft('');
    setSectionError(null);
  }, [isOpen, form.listId]);

  const submitSection = useCallback(async () => {
    const name = sectionDraft.trim();
    if (!name || sectionBusy) return;
    setSectionBusy(true);
    setSectionError(null);
    // What was written, for the read after it: a read that fails then shows
    // it rather than saying the write failed (decision 277).
    let written: SectionWrite | undefined;
    try {
      if (sectionMode === 'rename' && form.sectionId) {
        const current = sectionsForList.find((s) => s.id === form.sectionId);
        let colorFailure: CodedError | null = null;
        if (current) {
          // Rename via update_section (provider-routed); the colour is a
          // separate, always-local-or-override write so it works for
          // external sections too.
          await updateSection({ ...current, name });
          if (sectionColorDraft !== (current.color_label ?? null)) {
            colorFailure = await sectionColorAfterLanded(
              current.id,
              form.listId,
              sectionColorDraft,
            );
          }
          written = {
            upsert: {
              ...current,
              name,
              color_label: colorFailure ? current.color_label : sectionColorDraft,
            },
          };
          if (!colorFailure) announce(t('dialogs.task.section.renamed', { name }));
        }
        await loadSections(form.listId, written);
        setSectionMode(null);
        setSectionDraft('');
        if (colorFailure) setSectionError(writeErrorMessage(colorFailure, t));
        return;
      }
      const created = await createSection({
        list_id: form.listId,
        name,
        position: sectionsForList.length,
      });
      const colorFailure = sectionColorDraft
        ? await sectionColorAfterLanded(created.id, form.listId, sectionColorDraft)
        : null;
      // Reload BEFORE selecting the new section so the
      // "section gone from list" reset effect sees it as valid and
      // doesn't race-clear the fresh selection. The section stands: a
      // read that fails shows it anyway (277), and the editor closes.
      await loadSections(form.listId, {
        upsert: {
          ...created,
          color_label: colorFailure ? created.color_label : (sectionColorDraft ?? created.color_label),
        },
      });
      setForm((prev) => ({ ...prev, sectionId: created.id }));
      if (colorFailure) setSectionError(writeErrorMessage(colorFailure, t));
      else announce(t('dialogs.task.section.created', { name }));
      setSectionMode(null);
      setSectionDraft('');
      setSectionColorDraft(null);
    } catch (err) {
      setSectionError(writeErrorMessage(err, t));
    } finally {
      setSectionBusy(false);
    }
  }, [
    sectionDraft,
    sectionColorDraft,
    sectionBusy,
    sectionMode,
    form.sectionId,
    form.listId,
    sectionsForList,
    loadSections,
    announce,
    t,
  ]);

  const deleteCurrentSection = useCallback(async () => {
    if (!form.sectionId || sectionBusy) return;
    const current = sectionsForList.find((s) => s.id === form.sectionId);
    setSectionBusy(true);
    setSectionError(null);
    try {
      // Deleting a section only ungroups its tasks (ON DELETE SET NULL),
      // so there's no destructive-confirm — the tasks survive.
      const removed = form.sectionId;
      await deleteSection(removed, form.listId);
      setForm((prev) => ({ ...prev, sectionId: '' }));
      // The section is gone: a read that fails shows that anyway (277).
      await loadSections(form.listId, { remove: removed });
      announce(
        t('dialogs.task.section.deleted', { name: current?.name ?? '' }),
      );
    } catch (err) {
      setSectionError(writeErrorMessage(err, t));
    } finally {
      setSectionBusy(false);
      // The delete button unmounts once form.sectionId clears (the manage
      // buttons hide), so land focus on the stable section <select> — which now
      // reads "Kein Abschnitt" — instead of letting it fall to <body>.
      sectionSelectRef.current?.focus({ preventScroll: true });
    }
  }, [
    form.sectionId,
    form.listId,
    sectionBusy,
    sectionsForList,
    loadSections,
    announce,
    t,
  ]);

  const update = useCallback(
    <K extends keyof FormState>(key: K, value: FormState[K]) => {
      setForm((prev) => ({ ...prev, [key]: value }));
    },
    [],
  );

  // What "not important" means for the task currently in the editor, in the
  // two-level priority system: the value it carried while the box was
  // unticked. Unticking restores THAT, so a `low` that came from a provider
  // is not quietly rewritten to `medium` — both read as normal here, and the
  // rewrite would only be visible somewhere the user is not looking.
  const lastNormalPriority = useRef<TaskPriority>('medium');
  // Re-seed per task. The host keeps this dialog mounted for as long as the
  // open dialog is A task dialog, so opening a different task can reuse the
  // component — and a ref that outlived the switch would write the previous
  // task's priority onto this one. Declared before the tracker below so the
  // live value wins when both fire in the same commit.
  useEffect(() => {
    lastNormalPriority.current = normalPriority(task?.priority);
  }, [task]);
  useEffect(() => {
    if (!isImportantPriority(form.priority)) {
      lastNormalPriority.current = form.priority;
    }
  }, [form.priority]);

  // Clear an optional date slot back to unset. A native `<input
  // type="date">` can't be reliably emptied by keyboard / screen
  // reader, so each slot gets an explicit button that wipes both the
  // date and its companion time, then parks focus on the (now empty)
  // date input and announces the change.
  const clearScheduled = useCallback(() => {
    setForm((prev) => ({
      ...prev,
      scheduledDate: '',
      scheduledTime: '',
      scheduledEndTime: '',
    }));
    scheduledDateRef.current?.focus();
    announce(t('dialogs.task.fields.scheduled.cleared'));
  }, [announce, t]);
  // …and the TIME alone, keeping the day. A task moves from "Tuesday at 14:00"
  // to "some time on Tuesday" often enough that having to clear the whole slot
  // and type the date again was the wrong shape — and a native
  // `<input type="time">` is no more emptiable by keyboard than a date one.
  // Focus stays on the time field: it is still there, just empty, and it is
  // where the user was.
  const clearScheduledTime = useCallback(() => {
    setForm((prev) => ({ ...prev, scheduledTime: '', scheduledEndTime: '' }));
    scheduledTimeRef.current?.focus();
    announce(t('dialogs.task.fields.scheduled.timeCleared'));
  }, [announce, t]);
  const clearDeadline = useCallback(() => {
    // Drop the per-task reminder override alongside the date+time — the
    // override is meaningless without a deadline (mirrors deadlineTime).
    setForm((prev) => ({
      ...prev,
      deadlineDate: '',
      deadlineTime: '',
      deadlineReminderDays: null,
    }));
    deadlineDateRef.current?.focus();
    announce(t('dialogs.task.fields.deadline.cleared'));
  }, [announce, t]);

  const clearDeadlineTime = useCallback(() => {
    // The deadline's reminder override counts in DAYS before the deadline, so
    // it still means something without a time of day — unlike the date, which
    // it cannot survive.
    setForm((prev) => ({ ...prev, deadlineTime: '' }));
    deadlineTimeRef.current?.focus();
    announce(t('dialogs.task.fields.deadline.timeCleared'));
  }, [announce, t]);

  // Subtask mutations apply immediately (not staged with the parent
  // form's Save) so the user can check things off without losing
  // unsaved parent-field edits. Each path bumps dataVersion so
  // useTasks refetches and the inline list refreshes.
  const addSubtask = useCallback(async () => {
    if (!task) return;
    const trimmed = newSubtaskTitle.trim();
    if (!trimmed || subtaskBusy) return;
    // Remember which control triggered the add (the input on the Enter path,
    // the button on the click path) so the finally can tell "focus is still
    // where I left it" from "the user tabbed away during the round-trip".
    const focusAtStart = document.activeElement;
    setSubtaskBusy(true);
    let made = false;
    try {
      const created = await apiCreateTask({
        list_id: task.list_id,
        title: trimmed,
        description: null,
        status: 'open',
        priority: 'medium',
        effort: 'medium',
        scheduled_date: null,
        scheduled_time: null,
        deadline_date: null,
        deadline_time: null,
        // A fresh subtask uses the global countdown (no override).
        deadline_reminder_days: null,
        recurrence: null,
        parent_id: task.id,
        // Keep the subtask in its parent's section so it groups with it.
        section_id: task.section_id,
        color_label: null,
        reminders: [],
        assignees: [],
        sound: null,
      });
      made = true;
      // Cascade-up: if the parent was completed before this new
      // open child appeared, the parent should re-derive to
      // in_progress (or open if no other progress exists). The
      // snapshot we hand the planner has to *include* the freshly
      // created row, since `tasks` is the pre-mutation cache. The
      // subtask stands by then: a failure here is a later step (277).
      const above = await writeAfterLanded('cascade', () =>
        applyAncestorWrites(
          planAncestorRecompute(task.id, [...tasks, created], {
            cascadeEnabled,
            ...(autoDate ? { todayKey: todayIsoKey() } : {}),
          }),
          [...tasks, created],
        ),
      );
      // Clear only if the field still holds what we submitted. The input stays
      // enabled during the round-trip (so the Enter path never blurs to <body>),
      // so a fast user may have started the next title — don't wipe that.
      setNewSubtaskTitle((prev) => (prev.trim() === trimmed ? '' : prev));
      invalidateData();
      const said = t('dialogs.task.subtasks.added', { title: trimmed });
      announce(await withWaiting(said, above, t, { many: true }));
    } catch (err) {
      // A subtask that stands leaves the field, so adding again does not make
      // it twice, and the rows read again (decision 277) — also one whose own
      // create stands in part (a leftover: Vikunja's bucket move or parent
      // link turned away), as the drafts count it.
      if (made || eventWriteLeftover(err)) {
        setNewSubtaskTitle((prev) => (prev.trim() === trimmed ? '' : prev));
      }
      invalidateData();
      // Show inline rather than steal the parent form's error slot.
      announce(writeErrorMessage(err, t));
    } finally {
      setSubtaskBusy(false);
      // Return focus to the (cleared) input so the user keeps typing the next
      // subtask instead of landing on <body> once the button disables itself —
      // but ONLY if they haven't deliberately moved focus elsewhere. Refocus
      // when focus still rests on the triggering control (input on Enter, the
      // now-disabled button on click) or was stranded on <body>; if the user
      // tabbed to another field mid-round-trip, leave their focus alone.
      const active = document.activeElement;
      if (active === focusAtStart || active === document.body || active === null) {
        subtaskInputRef.current?.focus();
      }
    }
  }, [
    task,
    newSubtaskTitle,
    subtaskBusy,
    invalidateData,
    announce,
    t,
    tasks,
    cascadeEnabled,
    autoDate,
  ]);

  // Create mode: stage a subtask title on the form. They're created right
  // after the parent on Save (the parent's id doesn't exist yet here).
  const addDraftSubtask = useCallback(() => {
    const trimmed = newSubtaskTitle.trim();
    if (!trimmed) return;
    setDraftSubtasks((d) => [...d, trimmed]);
    setNewSubtaskTitle('');
    announce(t('dialogs.task.subtasks.added', { title: trimmed }));
  }, [newSubtaskTitle, announce, t]);

  // Subtask status changes go through the shared hook — that gives
  // us the same cascade (recompute parent, propagate further up) we
  // get on every other task surface.
  const toggleSubtaskStatus = useCallback(
    async (subtask: Task) => {
      await toggleSubtaskAction(subtask);
    },
    [toggleSubtaskAction],
  );

  const deleteSubtask = useCallback(
    async (subtask: Task) => {
      try {
        // Recompute ancestors against the post-deletion snapshot:
        // removing the last open child should mark the parent
        // completed (or whatever its other children imply).
        const snapshot = tasks.filter((row) => row.id !== subtask.id);
        const parentId = subtask.parent_id;
        const above = parentId
          ? planAncestorRecompute(parentId, snapshot, {
              cascadeEnabled,
              ...(autoDate ? { todayKey: todayIsoKey() } : {}),
            })
          : [];
        const shown = await deleteTask(subtask, { mayWait: deletionMayWait(above) });
        // The subtask is gone by then, or on its way out: a failure there is a
        // later step (277).
        const saved = await writeAfterLanded('cascade', () =>
          applyAncestorWrites(above, snapshot),
        );
        invalidateData();
        const said = await deletedOrWaiting(
          t('dialogs.task.deleted', { title: subtask.title }),
          shown,
          t,
        );
        announce(await withWaiting(said, saved, t, { many: true }));
      } catch (err) {
        // What landed shows (decision 277).
        invalidateData();
        announce(writeErrorMessage(err, t));
      }
    },
    [invalidateData, announce, t, tasks, cascadeEnabled, autoDate],
  );

  const setSubtaskStatus = useCallback(
    async (subtask: Task, next: TaskStatus) => {
      await setSubtaskAction(subtask, next);
    },
    [setSubtaskAction],
  );

  // Per-subtask context menu (right-click + Shift+F10). Offers status,
  // priority and delete — but not "edit": opening a TaskDialog from
  // inside another TaskDialog would stack modals on the same surface,
  // which is why "edit" lives in TaskView instead. Status and priority
  // are direct context-menu writes (no nested dialog), so they belong
  // here too and match what the calendar/task surfaces offer for any
  // task via useChipContextMenu. Both use CheckMenuItems so the OS
  // draws its own glyph on the active row.
  const openSubtaskMenu = useCallback(
    async (
      subtask: Task,
      position?: { x: number; y: number },
    ) => {
      const items: ContextMenuItemRequest[] = [
        {
          kind: 'submenu',
          label: t('chipMenu.status'),
          items: (
            ['open', 'in_progress', 'completed', 'cancelled'] as TaskStatus[]
          ).map((s) => ({
            kind: 'check' as const,
            id: `status:${s}`,
            label: t(`chipMenu.statusValue.${s}`),
            checked: subtask.status === s,
          })),
        },
        // Two levels means one check row, not a submenu of three: there is
        // no scale to walk, only a mark to set or clear.
        priorityScale === 'two'
          ? {
              kind: 'check' as const,
              id: 'important',
              label: t('chipMenu.important'),
              checked: isImportantPriority(subtask.priority),
            }
          : {
              kind: 'submenu',
              label: t('chipMenu.priority'),
              items: (['low', 'medium', 'high'] as TaskPriority[]).map((p) => ({
                kind: 'check' as const,
                id: `priority:${p}`,
                label: t(`dialogs.task.priority.${p}`),
                checked: subtask.priority === p,
              })),
            },
        { kind: 'separator' },
        { id: 'delete', label: t('chipMenu.delete') },
      ];
      let selected: string | null = null;
      try {
        selected = await showContextMenu(items, position);
      } catch (err) {
        console.warn('show_context_menu failed', err);
      }
      if (selected?.startsWith('status:')) {
        await setSubtaskStatus(subtask, selected.slice('status:'.length) as TaskStatus);
      } else if (selected === 'important') {
        // Clearing falls back to `medium`: the value the task had BEFORE it
        // was marked important is not recorded anywhere, and medium is the
        // neutral middle. (The editor, which watches the field while it is
        // open, can do better and does.)
        await setSubtaskPriority(
          subtask,
          isImportantPriority(subtask.priority) ? normalPriority() : 'high',
        );
      } else if (selected?.startsWith('priority:')) {
        await setSubtaskPriority(
          subtask,
          selected.slice('priority:'.length) as TaskPriority,
        );
      } else if (selected === 'delete') {
        await deleteSubtask(subtask);
      }
    },
    [t, setSubtaskStatus, setSubtaskPriority, deleteSubtask, priorityScale],
  );

  const onSubtaskListKey = useCallback(
    (e: ReactKeyboardEvent) => {
      if (subtasks.length === 0) return;
      switch (e.key) {
        case 'ArrowDown':
          e.preventDefault();
          setFocusedSubtaskIdx((i) =>
            Math.min(i + 1, subtasks.length - 1),
          );
          return;
        case 'ArrowUp':
          e.preventDefault();
          setFocusedSubtaskIdx((i) => Math.max(i - 1, 0));
          return;
        case 'Home':
          e.preventDefault();
          setFocusedSubtaskIdx(0);
          return;
        case 'End':
          e.preventDefault();
          setFocusedSubtaskIdx(subtasks.length - 1);
          return;
        case ' ':
        case 'Spacebar': {
          // Space toggles open/completed — same Space-to-check
          // contract the rest of the app uses for tasks.
          e.preventDefault();
          const sub = subtasks[focusedSubtaskIdx];
          if (sub) void toggleSubtaskStatus(sub);
          return;
        }
        case 'ContextMenu':
        case 'F10': {
          if (e.key === 'F10' && !e.shiftKey) return;
          e.preventDefault();
          const sub = subtasks[focusedSubtaskIdx];
          if (sub) {
            const target = e.currentTarget as HTMLElement;
            const id = subtaskItemId(focusedSubtaskIdx);
            const node = target.ownerDocument?.getElementById(id);
            const rect = node?.getBoundingClientRect();
            void openSubtaskMenu(
              sub,
              rect ? { x: rect.left, y: rect.bottom } : undefined,
            );
          }
          return;
        }
        default:
          return;
      }
    },
    [
      subtasks,
      focusedSubtaskIdx,
      toggleSubtaskStatus,
      openSubtaskMenu,
      subtaskItemId,
    ],
  );

  // Saving a time into a list that keeps whole days loses it: asked first
  // (Toni, 2026-11-30: "Uhrzeit der Aufgabe"). The answer saves without it.
  const [timeLossAsk, setTimeLossAsk] = useState<{
    title: string;
    message: string;
    confirm: string;
  } | null>(null);
  const listSelectRef = useRef<HTMLSelectElement>(null);
  const onSubmit = useCallback(
    async (e: FormEvent, withoutTimes = false) => {
      e.preventDefault();
      if (submitting) return;
      setError(null);

      const trimmedTitle = form.title.trim();
      if (!trimmedTitle) {
        setError(t('dialogs.task.titleRequired'));
        return;
      }
      if (!form.listId) {
        setError(t('dialogs.task.listRequired'));
        return;
      }
      // Don't silently drop staged subtasks: if the user switched the list
      // to one that can't hold subtasks while drafts are pending — creating
      // a task, or editing one this editor created — block the save so they
      // remove them or pick another list, rather than creating a parent with
      // the children lost or made as loose tasks.
      if (draftSubtasks.length > 0 && !draftsFit) {
        setError(t('dialogs.task.subtasks.listNoSubtasks'));
        return;
      }

      if (!withoutTimes) {
        const ask = taskTimeLossQuestion(
          {
            storable: timeOfDayStorable,
            listName: taskLists.find((l) => l.id === form.listId)?.name ?? '',
            task: {
              scheduled_date: form.scheduledDate,
              scheduled_time: form.scheduledTime,
              deadline_date: form.deadlineDate,
              deadline_time: form.deadlineTime,
            },
            // A list change takes the subtasks along, and their times with them.
            moved:
              task !== null && !isSubtask && form.listId !== task.list_id
                ? collectDescendants(task.id, tasks)
                : [],
          },
          t,
        );
        if (ask) {
          setTimeLossAsk(ask);
          return;
        }
      }

      const split = splitDeadline(form);
      // Without its time, as the user answered: written as none rather than
      // left for the server to drop, so the store and the caches agree.
      const {
        scheduled_date,
        scheduled_time,
        scheduled_end_time,
        deadline_date,
        deadline_time,
      } = withoutTimes
        ? { ...split, scheduled_time: null, scheduled_end_time: null, deadline_time: null }
        : split;

      // "Started → pin to today": a task that moves into `in_progress`
      // while it has no scheduled day gets pinned to today, so the
      // carry-over / missed-tasks flow can find it later. The cascade
      // (`attachAutoDate`) applies this to ancestors, but the edited /
      // created task itself is written here separately, so it needs the
      // rule too — otherwise setting a backlog task to "in progress" from
      // the editor never schedules it. Only on the *transition* into
      // in_progress, and only when this save leaves it dateless; an
      // explicit date set in the same edit wins. Gated by the global
      // Settings → Tasks "auto-date on start" toggle.
      const startsInProgress =
        form.status === 'in_progress' &&
        (!isEdit || (task !== null && task.status !== 'in_progress'));
      const rootScheduledDate =
        (startsInProgress
          ? autoDateOnStart(
              form.status,
              scheduled_date,
              autoDate ? todayIsoKey() : undefined,
            )
          : undefined) ?? scheduled_date;

      // The subtasks staged on the form, made under `parent` once it stands.
      // They inherit its section so they group with it, and default to
      // open/medium like the inline add — but a parent in a terminal state
      // passes it down (cascade-down semantics: open children under a
      // completed parent would derive the parent right back to open on the
      // next recompute). One that fails leaves the editor on the parent, as
      // its edit, with the drafts not yet made (273); a subtask that stands
      // without a step of its own is made. `true` when all were made.
      // The family's status writes after a root whose save stood in part
      // with its status: every one attempted; what did not take, as a
      // sentence to follow the root's (`familyNotAllSentence`), empty when
      // every one did. The rows that took go into `kept`: some may wait. The
      // phone says the same.
      const followFamily = async (
        writes: StatusWrite[],
        rows: Task[],
        kept: Task[],
      ): Promise<string> => {
        const { failures, saved } = await tryAncestorWrites(writes, rows);
        kept.push(...saved);
        const family = familyNotAllSentence(failures, t);
        return family ? ` ${family}` : '';
      };

      // `said`: what a list change that came before says first — an
      // original kept, a copy short of a part — so a draft that fails does
      // not swallow it.
      const makeDrafts = async (parent: Task, said: string | null = null): Promise<boolean> => {
        const first = (sentence: string) => (said ? `${said} ${sentence}` : sentence);
        const draftStatus =
          parent.status === 'completed' || parent.status === 'cancelled'
            ? parent.status
            : 'open';
        const left = [...draftSubtasks];
        while (left.length > 0) {
          try {
            await apiCreateTask({
              list_id: parent.list_id,
              title: left[0],
              description: null,
              status: draftStatus,
              priority: 'medium',
              effort: 'medium',
              scheduled_date: null,
              scheduled_time: null,
              deadline_date: null,
              deadline_time: null,
              deadline_reminder_days: null,
              recurrence: null,
              parent_id: parent.id,
              section_id: parent.section_id,
              color_label: null,
              reminders: [],
              assignees: [],
              sound: null,
            });
          } catch (err) {
            invalidateData();
            // A draft that stands without a step of its own is made, and is
            // named by itself: the drafts after it were not sent (Toni,
            // 2026-10-24). So is one that may stand — its answer was lost,
            // say: only one that surely never landed is offered again
            // (review round 17 of #128).
            const leftover = eventWriteLeftover(err) != null;
            const mayStand = !leftover && !writeNeverLanded(err);
            const partly = leftover || mayStand ? left.shift() : undefined;
            const draft =
              partly != null ? t('actions.quotedTitle', { title: partly }) : '';
            const reason = eventWriteFailureReason(err, t);
            const partlyWhy = partlySavedCauseReason(err, t);
            if (left.length === 0) {
              showNotice(
                first(
                  mayStand
                    ? t('dialogs.task.subtasks.draftMayStand', {
                        title: parent.title,
                        draft,
                        reason,
                      })
                    : writeErrorMessage(err, t),
                ),
              );
              return false;
            }
            // The editor edits what stands from here: the form takes the
            // task as it was stored, with what its create derived (a day
            // pinned on start), so saving it changes only what the user
            // changes.
            setForm(
              buildInitialState(
                parent,
                defaultListId,
                defaultDate,
                defaultTitle,
                taskLists,
                selectedTaskListIds,
              ),
            );
            statusTouched.current = false;
            setCreatedTask(parent);
            setDraftSubtasks(left);
            const titles = joinNames(
              left.map((title) => t('actions.quotedTitle', { title })),
              t,
            );
            const message =
              mayStand
                ? t('dialogs.task.subtasks.draftMayStandThenRest', {
                    title: parent.title,
                    draft,
                    reason,
                    count: left.length,
                    titles,
                  })
                : partly != null
                  ? // A draft made in part says why: busy in its own
                    // sentence, any other cause in words (#309).
                    partlyWhy
                    ? t('dialogs.task.subtasks.draftPartlyWhyThenRest', {
                        title: parent.title,
                        draft,
                        reason: partlyWhy,
                        count: left.length,
                        titles,
                      })
                    : t('dialogs.task.subtasks.draftPartlyThenRest', {
                        title: parent.title,
                        draft,
                        count: left.length,
                        titles,
                      })
                  : withLaterForBusy(
                      t('dialogs.task.subtasks.draftsFailed', {
                        title: parent.title,
                        count: left.length,
                        titles,
                        reason,
                      }),
                      err,
                      t,
                    );
            setError(first(message));
            return false;
          }
          left.shift();
        }
        return true;
      };

      // What the family's status writes did not take, after a root whose
      // save stood in part with its status: said after the root's sentence.
      let familyFailed = '';
      // The rows a list change moved, for a failure after them to say what
      // they need said (an original kept, a copy short of a part); and the
      // subtasks still to go, named when it stops before every one went.
      const movedSoFar: Task[] = [];
      // What of the family a status change wrote: some of it may wait, also
      // where the rest failed.
      const familySaved: Task[] = [];
      let subtasksLeft: Task[] = [];
      // Whether the subtasks were to take a new status after the move: a
      // stop before that says so (review rounds 1 and 2).
      let statusLeft = false;
      setSubmitting(true);
      try {
        if (isEdit && task) {
          // Editor self-assign (shared lists): when the user CHANGES the status
          // here, apply the same rule as a check-off to the ROOT — assign me on
          // →in_progress/→completed of an unassigned task, drop only me on →open.
          // Gated on a real status change so editing other fields of an already
          // (un)assigned task never touches ownership.
          // A subtask toggled while THIS editor was open can cascade this task's
          // OWN status in the store (a child → in_progress lifts the parent to
          // in_progress). The Status field follows it live (the `statusTouched`
          // sync effect mirrors the store value into the form). On Save we keep
          // that live value UNLESS the user actually changed the Status field
          // themselves — only then do we overwrite + cascade + self-assign.
          // Gating on `statusTouched` (rather than form-vs-snapshot) is robust
          // against the sync effect's render timing.
          const liveRow = tasks.find((tt) => tt.id === task.id);
          const liveStatusNow = liveRow?.status ?? task.status;
          const statusChanged =
            statusTouched.current && form.status !== liveStatusNow;
          const statusToWrite = statusChanged ? form.status : liveStatusNow;
          const completedAtToWrite =
            statusToWrite === 'completed'
              ? liveRow?.completed_at ??
                task.completed_at ??
                new Date().toISOString()
              : null;
          let rootAssignees = form.assignees;
          if (autoSelfAssign && statusChanged) {
            const me = await currentUserForPress(form.listId);
            rootAssignees =
              selfAssignOnStatusChange(form.status, form.assignees, me, true) ??
              form.assignees;
          }
          const updated: Task = {
            ...task,
            title: trimmedTitle,
            list_id: form.listId,
            // The picker's value: a list change empties it and offers the
            // new list's sections, so on a move it is one of the target's
            // or none (Toni, 2026-12-16).
            section_id: form.sectionId || null,
            status: statusToWrite,
            priority: form.priority,
            effort: form.effort,
            scheduled_date: rootScheduledDate,
            scheduled_time,
            scheduled_end_time,
            deadline_date,
            deadline_time,
            // Per-task reminder override only rides along with a real deadline;
            // a deadline-less task always falls back to the global countdown.
            deadline_reminder_days: deadline_date
              ? form.deadlineReminderDays
              : null,
            recurrence: recurrenceToBackend(form.recurrence),
            description: form.description.trim() || null,
            color_label: form.colorLabel,
            reminders: form.reminders,
            assignees: rootAssignees,
            completed_at: completedAtToWrite,
          };
          // Status cascade: if the user changed the Status dropdown
          // on the form, propagate the change through the family
          // (cascade-down for completed/cancelled; cascade-up for
          // every status). Skip the root write — it goes below with
          // its full field set. The snapshot we hand the planner
          // reflects the *new* status so up-cascade reads a coherent
          // state.
          const snapshot = tasks.map((row) =>
            row.id === task.id ? { ...row, status: form.status } : row,
          );
          const cascadeWrites = statusChanged
            ? planStatusCascade(task.id, form.status, snapshot, {
                cascadeEnabled,
                ...(autoDate ? { todayKey: todayIsoKey() } : {}),
              }).filter((w) => w.taskId !== task.id)
            : [];
          statusLeft = cascadeWrites.length > 0;
          // Pass the *original* list_id as the move hint so the
          // backend can tell an in-place edit (list picker
          // untouched) apart from a cross-list move (picker
          // pointing somewhere new). Without it, a CalDAV-VTODO
          // edit that changes the list would PATCH the wrong
          // resource URL and iCloud-shaped servers reject the
          // precondition with 412 / Conflict — same root cause
          // the event-side `previousCalendarId` hint addresses.
          let saved: Task;
          try {
            saved = await updateTask(updated, {
              before: task,
              previousListId: task.list_id,
              // Neither a move nor what other writes build on can wait (F10).
              mayWait: form.listId === task.list_id && draftSubtasks.length === 0,
            });
          } catch (err) {
            // Its save stood in part with the status — a later step of it
            // (Vikunja's assignees, Google's move) was turned away: the
            // family still follows, every write attempted, as on a
            // check-off; saving again could not, the status being set
            // (review round 17 of #128).
            if (writeStatusLanded(err) && cascadeWrites.length > 0) {
              familyFailed = await followFamily(cascadeWrites, snapshot, familySaved);
            }
            throw err;
          }
          // The rows a list change moved: one whose original the provider
          // was too busy to delete says so (decision 277).
          const moved = movedSoFar;
          moved.push(saved);
          // List-cohabitation: if a parent's list changed, every
          // descendant follows along so the family stays together.
          // Otherwise a subsequent reload would surface a parent in
          // list B with children stranded in list A — exactly the
          // split-state the move/copy invariant prevents elsewhere.
          // The rows the list change moved, by the id the cascade was
          // planned under: it writes each as it stands now, never back on
          // the old list (review round 19 of #128). Mirrors the phone.
          const movedRows = new Map<string, Task>();
          if (
            !isSubtask &&
            form.listId !== task.list_id
          ) {
            const descendants = collectDescendants(task.id, tasks);
            // A move to or from a provider gives each copy a new id: every
            // subtask goes under its parent's new one, as `moveTaskToList`
            // does. Parents come before their subtasks here.
            const newIds = new Map([[task.id, saved.id]]);
            subtasksLeft = descendants;
            for (const child of descendants) {
              // Each descendant's *previous* list is wherever it
              // already lives (task.list_id, captured before the
              // parent's move); the post-move target is the new
              // form.listId.
              // The task itself was saved: a later write's failure never
              // reads as "nothing was changed" (decision 277).
              const row = await writeAfterLanded('subtasks', () =>
                updateTask(
                  // Without its time too, as the user answered for the
                  // family (`taskTimeLossQuestion` named it).
                  {
                    ...child,
                    list_id: form.listId,
                    parent_id:
                      (child.parent_id && newIds.get(child.parent_id)) ?? child.parent_id,
                    // Filed with its parent: a family in two sections is
                    // the same surprise as one in two lists.
                    section_id: form.sectionId || null,
                    assignees: assigneesAfterMove(child, form.listId),
                    ...(withoutTimes ? WITHOUT_TIMES : {}),
                  },
                  { before: child, previousListId: child.list_id },
                ),
              );
              moved.push(row);
              movedRows.set(child.id, row);
              newIds.set(child.id, row.id);
              subtasksLeft = subtasksLeft.slice(1);
            }
            subtasksLeft = [];
          }
          const family = statusChanged
            ? await writeAfterLanded('cascade', () =>
                applyAncestorWrites(cascadeWrites, snapshot, movedRows, familySaved),
              )
            : [];
          const kept =
            form.listId !== task.list_id
              ? movedSentence(
                  moved,
                  (id) => taskLists.find((l) => l.id === id)?.name,
                  t,
                )
              : null;
          // A task this editor created whose subtasks did not all follow:
          // the drafts left are made under it now, and a draft that fails
          // says the move's sentence first.
          if (draftSubtasks.length > 0 && !(await makeDrafts(saved, kept))) return;
          if (kept) {
            invalidateData();
            showNotice(kept);
            return;
          }
          const said = t('dialogs.task.updated', { title: trimmedTitle });
          announce(await withWaiting(said, [saved, ...family], t));
        } else {
          const created = await apiCreateTask({
            list_id: form.listId,
            title: trimmedTitle,
            description: form.description.trim() || null,
            status: form.status,
            priority: form.priority,
            effort: form.effort,
            scheduled_date: rootScheduledDate,
            scheduled_time,
            scheduled_end_time,
            deadline_date,
            deadline_time,
            // Per-task reminder override only rides along with a real deadline;
            // a deadline-less task always falls back to the global countdown.
            deadline_reminder_days: deadline_date
              ? form.deadlineReminderDays
              : null,
            recurrence: recurrenceToBackend(form.recurrence),
            parent_id: null,
            section_id: form.sectionId || null,
            color_label: form.colorLabel,
            reminders: form.reminders,
            assignees: form.assignees,
            sound: null,
          });
          // Remember for next time — only on create, not edit.
          writeLastUsedTaskList(created.list_id);
          if (createSupportsSubtasks && !(await makeDrafts(created))) return;
          announce(t('dialogs.task.created', { title: trimmedTitle }));
        }
        onClose();
      } catch (err) {
        // Something stands that saving again would write twice: a task saved
        // without one of its follow-up steps (273). Said in place of the
        // form, which only closes, and the data reloads. A new task's staged
        // subtasks were never made, and are named so nothing goes unsaid.
        // A list change that failed after its task moved says first what
        // the rows that came back need said: an original kept, a copy short
        // of a part. One stopped at a subtask by a busy provider says busy
        // once and what to do about the subtasks that did not go.
        const failure = moveStoppedSentence(
          movedSoFar,
          err,
          writeErrorMessage(err, t),
          (id) => taskLists.find((l) => l.id === id)?.name,
          t,
          stoppedFamily(subtasksLeft, task?.id ?? '', statusLeft),
        );
        if (eventWriteLeftover(err)) {
          invalidateData();
          // Drafts exist only for a task this editor creates, or created.
          const unmade = draftSubtasks;
          const sentence = await withWaiting(
            `${failure}${familyFailed}`,
            [...movedSoFar, ...familySaved],
            t,
            { many: true },
          );
          showNotice(
            unmade.length > 0
              ? `${sentence} ${t('dialogs.task.subtasks.draftsNotCreated', {
                  count: unmade.length,
                  titles: joinNames(
                    unmade.map((title) => t('actions.quotedTitle', { title })),
                    t,
                  ),
                })}`
              : sentence,
          );
          return;
        }
        setError(failure);
      } finally {
        setSubmitting(false);
      }
    },
    [
      form,
      submitting,
      isEdit,
      task,
      timeOfDayStorable,
      announce,
      onClose,
      t,
      isSubtask,
      tasks,
      cascadeEnabled,
      autoDate,
      autoSelfAssign,
      draftSubtasks,
      createSupportsSubtasks,
      draftsFit,
      invalidateData,
      showNotice,
      taskLists,
      defaultListId,
      defaultDate,
      defaultTitle,
      selectedTaskListIds,
    ],
  );

  const onDelete = useCallback(async () => {
    if (!task) return;
    if (submitting) return;
    setError(null);
    setSubmitting(true);
    try {
      const shown = await deleteTask(task, { mayWait: true });
      const said = t('dialogs.task.deleted', { title: task.title });
      announce(await deletedOrWaiting(said, shown, t));
      onClose();
    } catch (err) {
      setError(writeErrorMessage(err, t));
    } finally {
      setSubmitting(false);
    }
  }, [task, submitting, announce, onClose, t]);

  const title = isEdit
    ? t('dialogs.task.editTitle')
    : t('dialogs.task.newTitle');
  const pendingNote = task && pendingEditorNote(t, task);

  if (notice) {
    return <CloseOnlyNotice title={title} sentence={notice} onClose={onClose} />;
  }

  return (
    <>
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={title}
      className="modal--form"
      dismissOnBackdrop={false}
    >
      <form onSubmit={onSubmit} className="form">
        {pendingNote && <FocusableNote className="form__hint">{pendingNote}</FocusableNote>}
        <TitleSuggestBox
          label={t('dialogs.task.fields.title')}
          value={form.title}
          onChange={(v) => update('title', v)}
          options={titleOptions}
          onAccept={acceptTitleSuggestion}
          inputRef={titleInputRef}
          required
        />

        <label className="form__field">
          <span className="form__label">{t('dialogs.task.fields.list')}</span>
          <select
            ref={listSelectRef}
            value={form.listId}
            onChange={(e) => {
              // The user has answered the question the note asked.
              setPrefillListNote(null);
              assigneesLeftOn.current.set(form.listId, form.assignees);
              update('listId', e.target.value);
              // A section belongs to its list: the one picked here never
              // follows to another, even while that list's sections are
              // still being read, or could not be.
              update('sectionId', '');
              // Nor do its people: the picker offers the new list's members
              // (Toni, 2026-12-16; the phone's `changeList` does the same).
              // Back on a list it left, the form holds whom it held there.
              update('assignees', assigneesLeftOn.current.get(e.target.value) ?? []);
            }}
            required
            // Subtasks must live in the same list as their parent
            // — moving a subtask alone would split a logical
            // unit. The "move/copy with parent" path is the only
            // way to relocate a subtask; the disabled dropdown is
            // accompanied by a hint below so the rule is visible.
            // The picker is also locked when editing a task whose
            // source adapter can't move tasks between projects
            // (Todoist) — see canMoveTaskBetweenLists.
            disabled={isSubtask || moveLocked}
            aria-describedby={
              isSubtask
                ? subtaskHintId
                : moveLocked
                  ? moveLockHintId
                  : undefined
            }
          >
            <option value="" disabled>
              {t('dialogs.task.pickList')}
            </option>
            {/* Offer only lists the user can write to AND still checks in the
                sidebar (`selectableTaskLists` — the task twin of the event
                editor's calendar filter): a read-only list rejects writes, and
                a deselected list is a confusing target. The task being edited
                might itself live on such a list — `currentId` keeps it so the
                picker still matches `form.listId`. */}
            {selectableTaskLists(taskLists, {
              selectedIds: selectedTaskListIds,
              currentId: form.listId,
              includeHidden: showHiddenTaskListTargets,
            }).map((list) => (
              <option key={list.id} value={list.id}>
                {list.name}
              </option>
            ))}
          </select>
          {prefillListNote && (
            <span className="form__hint">{prefillListNote}</span>
          )}
          {isSubtask && (
            <p id={subtaskHintId} className="form__hint">
              {t('dialogs.task.subtaskListLocked')}
            </p>
          )}
          {!isSubtask && moveLocked && (
            <p id={moveLockHintId} className="form__hint">
              {t('dialogs.task.listMoveLocked')}
            </p>
          )}
        </label>

        {assignees !== 'hidden' && (
          <div
            ref={assigneeFieldRef}
            className="form__field"
            role="group"
            // The picker's selects carry the label themselves; named here too,
            // NVDA said "Assigned to" twice on entering them.
            aria-labelledby={assignees === 'picker' ? undefined : assigneeLabelId}
            onFocus={() => {
              focusInAssignees.current = true;
            }}
            onBlur={(e) => {
              // Only a real move away clears it: an element that unmounts
              // blurs with nowhere to go.
              if (
                e.relatedTarget instanceof HTMLElement &&
                !assigneeFieldRef.current?.contains(e.relatedTarget)
              ) {
                focusInAssignees.current = false;
              }
            }}
          >
            <span id={assigneeLabelId} className="form__label">
              {t('dialogs.task.fields.assignees')}
            </span>
            {assignees === 'picker' && pool.status === 'ready' && (
              <AssigneePicker
                members={pool.members}
                value={form.assignees}
                currentUserId={currentUserId}
                mode={assignmentMode}
                onChange={(next) => update('assignees', next)}
                labelledBy={assigneeLabelId}
              />
            )}
            {assignees === 'loading' && (
              <FocusableNote className="form__hint">
                {t('dialogs.task.assignees.loading')}
              </FocusableNote>
            )}
            {assignees === 'empty' && (
              <FocusableNote className="form__hint">
                {t('dialogs.task.assignees.empty')}
              </FocusableNote>
            )}
            {assignees === 'failed' && pool.status === 'failed' && (
              <>
                {/* Read with the button, where focus lands: a static
                    paragraph is invisible to focus-mode traversal. */}
                <p id={assigneeFailureId} className="form__error">
                  {assigneePoolErrorMessage(pool.error, t)}
                </p>
                <button
                  type="button"
                  className="form__action"
                  aria-describedby={assigneeFailureId}
                  onClick={() => setPoolRead((n) => n + 1)}
                >
                  {t('dialogs.task.assignees.retry')}
                </button>
              </>
            )}
          </div>
        )}

        {sectionsEnabled && (
          <div className="form__field">
            <label className="form__label" htmlFor={sectionFieldId}>
              {t('dialogs.task.fields.section')}
            </label>
            <div className="section-field">
              <select
                id={sectionFieldId}
                ref={sectionSelectRef}
                value={form.sectionId}
                onChange={(e) => update('sectionId', e.target.value)}
                disabled={sectionMode !== null}
                aria-describedby={sectionsUnread ? sectionUnreadId : undefined}
              >
                <option value="">{t('dialogs.task.noSection')}</option>
                {sectionsForList.map((section) => (
                  <option key={section.id} value={section.id}>
                    {section.name}
                  </option>
                ))}
                {/* The task's own section, in its own list, where that list
                    could not be read: without it the picker would read "No
                    section" while the save keeps the section. */}
                {ownSectionUnread && (
                  <option value={ownSectionUnread}>
                    {t('dialogs.task.section.unreadCurrent')}
                  </option>
                )}
              </select>
              {/* Manage buttons — local lists only. Hidden while the
                  inline name editor is open. */}
              {sectionsManageable && sectionMode === null && (
                <>
                  <button
                    type="button"
                    className="section-field__button"
                    onClick={() => {
                      setSectionDraft('');
                      setSectionColorDraft(null);
                      setSectionMode('create');
                    }}
                  >
                    {t('dialogs.task.section.add')}
                  </button>
                  {form.sectionId && sectionKnown && (
                    <>
                      <button
                        type="button"
                        className="section-field__button"
                        onClick={() => {
                          const cur = sectionsForList.find(
                            (s) => s.id === form.sectionId,
                          );
                          setSectionDraft(cur?.name ?? '');
                          setSectionColorDraft(cur?.color_label ?? null);
                          setSectionMode('rename');
                        }}
                      >
                        {t('dialogs.task.section.rename')}
                      </button>
                      <button
                        type="button"
                        className="section-field__button section-field__button--danger"
                        onClick={() => void deleteCurrentSection()}
                        disabled={sectionBusy}
                      >
                        {t('dialogs.task.section.delete')}
                      </button>
                    </>
                  )}
                </>
              )}
            </div>
            {sectionsUnread && (
              <p id={sectionUnreadId} className="form__hint form__hint--warning">
                {sectionsUnread}
              </p>
            )}
            {sectionMode !== null && (
              <div className="section-field__edit">
                <input
                  type="text"
                  value={sectionDraft}
                  onChange={(e) => setSectionDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      void submitSection();
                    } else if (e.key === 'Escape') {
                      e.preventDefault();
                      // Stop Escape from bubbling to Modal's handler, which
                      // would close the WHOLE task editor and discard unsaved
                      // field edits. Escape here cancels only the section editor.
                      e.stopPropagation();
                      setSectionMode(null);
                      setSectionDraft('');
                    }
                  }}
                  placeholder={t('dialogs.task.section.namePlaceholder')}
                  aria-label={
                    sectionMode === 'rename'
                      ? t('dialogs.task.section.renameLabel')
                      : t('dialogs.task.section.newLabel')
                  }
                  autoFocus
                  // Intentionally NOT disabled while busy: this input is
                  // autofocused, so a native disable mid-save would blur focus
                  // to <body> and strand it there on the error path. The
                  // submitSection guard already blocks re-entry. Matches the
                  // standalone SectionDialog.
                />
                <ColorLabelSelect
                  value={sectionColorDraft}
                  onChange={setSectionColorDraft}
                  labels={colorLabels}
                  noneLabel={t('dialogs.task.section.noColor')}
                  ariaLabel={t('dialogs.task.section.colorLabel')}
                />
                <button
                  type="button"
                  className="section-field__button"
                  // aria-disabled keeps focus in the dialog through the save;
                  // the submitSection guard blocks a double write / empty name.
                  onClick={() => {
                    if (!sectionBusy && sectionDraft.trim()) void submitSection();
                  }}
                  aria-disabled={sectionBusy || !sectionDraft.trim() || undefined}
                >
                  {sectionMode === 'rename'
                    ? t('dialogs.task.section.save')
                    : t('dialogs.task.section.create')}
                </button>
                <button
                  type="button"
                  className="section-field__button"
                  onClick={() => {
                    setSectionMode(null);
                    setSectionDraft('');
                  }}
                >
                  {t('dialogs.task.section.cancel')}
                </button>
              </div>
            )}
            {sectionError && (
              <p role="alert" className="form__error">
                {sectionError}
              </p>
            )}
          </div>
        )}

        <div className="form__row">
          <label className="form__field">
            <span className="form__label">
              {t('dialogs.task.fields.status')}
            </span>
            <select
              value={form.status}
              onChange={(e) => {
                statusTouched.current = true;
                update('status', e.target.value as TaskStatus);
              }}
            >
              <option value="open">{t('dialogs.task.status.open')}</option>
              <option value="in_progress">
                {t('dialogs.task.status.inProgress')}
              </option>
              <option value="completed">
                {t('dialogs.task.status.completed')}
              </option>
              <option value="cancelled">
                {t('dialogs.task.status.cancelled')}
              </option>
            </select>
          </label>

          {/* Two priority systems, one field. With two levels there is
              nothing to choose BETWEEN — a task is important or it is not —
              so a three-option picker would ask a question with one real
              answer. The checkbox is that question. */}
          {priorityScale === 'two' ? (
            <label className="form__field form__field--inline">
              <input
                type="checkbox"
                checked={isImportantPriority(form.priority)}
                onChange={(e) =>
                  update(
                    'priority',
                    e.target.checked ? 'high' : lastNormalPriority.current,
                  )
                }
              />
              <span>{t('dialogs.task.fields.important')}</span>
            </label>
          ) : (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.task.fields.priority')}
              </span>
              <select
                value={form.priority}
                onChange={(e) =>
                  update('priority', e.target.value as TaskPriority)
                }
              >
                <option value="low">{t('dialogs.task.priority.low')}</option>
                <option value="medium">
                  {t('dialogs.task.priority.medium')}
                </option>
                <option value="high">{t('dialogs.task.priority.high')}</option>
              </select>
            </label>
          )}

          <label className="form__field">
            <span className="form__label">
              {t('dialogs.task.fields.effort')}
            </span>
            <select
              value={form.effort}
              onChange={(e) =>
                update('effort', e.target.value as TaskEffort)
              }
            >
              <option value="small">{t('dialogs.task.effort.small')}</option>
              <option value="medium">
                {t('dialogs.task.effort.medium')}
              </option>
              <option value="large">{t('dialogs.task.effort.large')}</option>
            </select>
          </label>
        </div>

        {/* Read-only "completed on" line for a task that is actually
            recorded as done. Mirrors the providers' completion timestamp
            (set locally on check-off, read back from the server on sync).
            Hidden once the user flips the status away from completed. */}
        {form.status === 'completed' && task?.completed_at && (
          <p className="form__hint task-dialog__completed-at">
            {t('dialogs.task.fields.completedAt', {
              date: fmt.format(new Date(task.completed_at), 'PPPp'),
            })}
          </p>
        )}

        {/* Two independent date+time blocks. Either or both can be
            unset (empty date input). The time input next to each
            date is disabled when the date is empty — a time without
            a day is meaningless and would fail the DB CHECK
            constraint anyway. Clearing the date doesn't clear the
            time field's local string; the save path discards it when
            the date is empty, and restoring the date brings the
            previously-typed time back. */}
        <fieldset className="form__fieldset">
          <legend className="form__label">
            {t('dialogs.task.fields.scheduled.legend')}
          </legend>
          <p className="form__hint">
            {t('dialogs.task.fields.scheduled.hint')}
          </p>
          <div className="form__row">
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.task.fields.scheduled.date')}
              </span>
              <input
                ref={scheduledDateRef}
                type="date"
                value={form.scheduledDate}
                onChange={(e) => update('scheduledDate', e.target.value)}
              />
            </label>
            {timeOfDayStorable && (
              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.task.fields.scheduled.time')}
                </span>
                <input
                  ref={scheduledTimeRef}
                  type="time"
                  value={form.scheduledTime}
                  step={timeInputStep(form.scheduledTime, timeStepMinutes)}
                  onChange={(e) => {
                    // Emptying the field by hand has to clear the end too, or a
                    // stale one waits in the form and reappears the moment a
                    // new time is typed — applied, unannounced, never
                    // re-entered.
                    const value = e.target.value;
                    setForm((prev) => ({
                      ...prev,
                      scheduledTime: value,
                      scheduledEndTime: value === '' ? '' : prev.scheduledEndTime,
                    }));
                  }}
                  disabled={!form.scheduledDate}
                  aria-disabled={!form.scheduledDate || undefined}
                />
              </label>
            )}
          </div>
          {spanStorable && form.scheduledDate !== '' && form.scheduledTime !== '' && (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.task.fields.scheduled.endTime')}
              </span>
              <input
                type="time"
                value={form.scheduledEndTime}
                step={timeInputStep(form.scheduledEndTime, timeStepMinutes)}
                onChange={(e) => update('scheduledEndTime', e.target.value)}
              />
            </label>
          )}
          {!timeOfDayStorable && (
            <p className="form__hint">
              {t('dialogs.task.fields.noTimeOfDay')}
            </p>
          )}
          {timeOfDayStorable && form.scheduledTime && form.scheduledDate && (
            <button
              type="button"
              className="form__inline-clear"
              onClick={clearScheduledTime}
            >
              {t('dialogs.task.fields.scheduled.clearTime')}
            </button>
          )}
          {form.scheduledDate && (
            <button
              type="button"
              className="form__inline-clear"
              onClick={clearScheduled}
            >
              {t('dialogs.task.fields.scheduled.clear')}
            </button>
          )}
        </fieldset>

        <fieldset className="form__fieldset">
          <legend className="form__label">
            {t('dialogs.task.fields.deadline.legend')}
          </legend>
          <p className="form__hint">
            {t('dialogs.task.fields.deadline.hint')}
          </p>
          <div className="form__row">
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.task.fields.deadline.date')}
              </span>
              <input
                ref={deadlineDateRef}
                type="date"
                value={form.deadlineDate}
                onChange={(e) => update('deadlineDate', e.target.value)}
              />
            </label>
            {timeOfDayStorable && (
              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.task.fields.deadline.time')}
                </span>
                <input
                  ref={deadlineTimeRef}
                  type="time"
                  value={form.deadlineTime}
                  step={timeInputStep(form.deadlineTime, timeStepMinutes)}
                  onChange={(e) => update('deadlineTime', e.target.value)}
                  disabled={!form.deadlineDate}
                  aria-disabled={!form.deadlineDate || undefined}
                />
              </label>
            )}
          </div>
          {timeOfDayStorable && form.deadlineTime && form.deadlineDate && (
            <button
              type="button"
              className="form__inline-clear"
              onClick={clearDeadlineTime}
            >
              {t('dialogs.task.fields.deadline.clearTime')}
            </button>
          )}
          {form.deadlineDate && (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.task.fields.deadlineReminder.label')}
              </span>
              <select
                value={form.deadlineReminderDays ?? DEADLINE_REMINDER_DEFAULT}
                onChange={(e) => {
                  const raw = Number(e.target.value);
                  update(
                    'deadlineReminderDays',
                    raw === DEADLINE_REMINDER_DEFAULT ? null : raw,
                  );
                }}
              >
                <option value={DEADLINE_REMINDER_DEFAULT}>
                  {t('dialogs.task.fields.deadlineReminder.default')}
                </option>
                {deadlineReminderChoices.map((days) => (
                  <option key={days} value={days}>
                    {t('dialogs.task.fields.deadlineReminder.option', {
                      count: days,
                    })}
                  </option>
                ))}
              </select>
            </label>
          )}
          {form.deadlineDate && (
            <p className="form__hint">
              {t('dialogs.task.fields.deadlineReminder.hint')}
            </p>
          )}
          {form.deadlineDate && (
            <button
              type="button"
              className="form__inline-clear"
              onClick={clearDeadline}
            >
              {t('dialogs.task.fields.deadline.clear')}
            </button>
          )}
        </fieldset>

        <label className="form__field">
          <span className="form__label">
            {t('dialogs.task.fields.description')}
          </span>
          <textarea
            value={form.description}
            onChange={(e) => update('description', e.target.value)}
            rows={4}
          />
          {/* No binding: signatures bind to calendars, and a task belongs to a
              list. The button asks which one every time rather than guessing —
              a per-list binding can come later if it turns out to be wanted. */}
          <SignatureButton
            boundTo=""
            description={form.description}
            onChange={(next) => update('description', next)}
          />
        </label>
        <DescriptionLinks text={form.description} />

        {/* Hide the recurrence editor entirely for providers that can't
            store a recurrence at all (Google Tasks, Todoist) — offering it
            would just drop the rule silently on save. Providers that DO
            support it (local, CalDAV, Exchange, Vikunja) show it, with the
            finer `recurrence` caps greying out individual unsupported
            shapes. */}
        {canRecur(listForSections) && (
          <TaskRecurrenceSelector
            value={form.recurrence}
            onChange={(recurrence) => update('recurrence', recurrence)}
            capabilities={listForSections?.task_capabilities?.recurrence}
          />
        )}

        <RemindersEditor
          value={form.reminders}
          onChange={(next) => update('reminders', next)}
          mode="task"
        />

        {/* §14.4 per-task sound override. Edit-only — a new task has no
            id to key the pref against; new tasks inherit the list /
            global default. */}
        {isEdit && task && (
          <SoundPrefField prefKey={`sound.item.${task.id}`} />
        )}

        <label className="form__field">
          <span className="form__label">
            {t('dialogs.task.fields.colorLabel')}
          </span>
          <ColorLabelSelect
            value={form.colorLabel}
            onChange={(next) => update('colorLabel', next)}
            labels={colorLabels}
            noneLabel={t('dialogs.task.noColorLabel')}
          />
        </label>

        {isEdit && task && (supportsSubtasks || subtasks.length > 0) && (
          <fieldset className="form__field form__field--subtasks">
            <legend className="form__label">
              {t('dialogs.task.subtasks.heading')}
            </legend>
            {/* Subtasks section (edit mode). Mutations here persist
                immediately (not staged with the parent form): the most
                common use is "tick a subtask off mid-edit", which
                shouldn't be coupled to whether the parent's other
                changes are saved yet. Create mode has its own staged
                variant below (the parent has no id to reference yet). */}
            {subtasks.length === 0 ? (
              <p
                ref={subtaskEmptyRef}
                tabIndex={-1}
                className="subtasks__empty"
                // A focus stop (programmatic only) so, when the last subtask is
                // deleted and the listbox unmounts, focus can land here — with an
                // accessible name — instead of falling to <body>. Used as the
                // fallback target when the add-subtask input isn't rendered.
                aria-label={t('dialogs.task.subtasks.empty')}
              >
                {t('dialogs.task.subtasks.empty')}
              </p>
            ) : (
              <ul
                role="listbox"
                tabIndex={0}
                className="subtasks__list"
                aria-label={t('dialogs.task.subtasks.listAria')}
                aria-activedescendant={subtaskItemId(focusedSubtaskIdx)}
                onKeyDown={onSubtaskListKey}
              >
                {/* One tab stop owns the whole list — focus moves
                    between options via aria-activedescendant. Each
                    row carries aria-checked so AT announces the
                    Space-to-toggle binding correctly. Delete and
                    Status changes live in the per-row context menu
                    (Shift+F10 / right-click). */}
                {subtasks.map((sub, i) => {
                  const focused = i === focusedSubtaskIdx;
                  const isCompleted = sub.status === 'completed';
                  const stateLabel = t(statusI18nKey(sub.status));
                  return (
                    <li
                      key={sub.id}
                      id={subtaskItemId(i)}
                      role="option"
                      aria-selected={focused}
                      aria-checked={isCompleted}
                      aria-label={
                        t('dialogs.task.subtasks.rowLabel', {
                          title: sub.title,
                          state: stateLabel,
                          priority: prioritySuffix(t, sub.priority, priorityScale),
                        }) +
                        effortSuffix(t, sub.effort) +
                        pendingSuffix(t, sub)
                      }
                      className={
                        'subtasks__row' +
                        (focused ? ' subtasks__row--focused' : '')
                      }
                      onClick={() => {
                        setFocusedSubtaskIdx(i);
                        void toggleSubtaskStatus(sub);
                      }}
                      onContextMenu={(ev) => {
                        ev.preventDefault();
                        ev.stopPropagation();
                        setFocusedSubtaskIdx(i);
                        void openSubtaskMenu(sub);
                      }}
                    >
                      <span className="subtasks__check" aria-hidden="true">
                        {statusMarker(sub.status)}
                      </span>
                      <span
                        className={
                          'subtasks__title' +
                          (sub.status === 'completed' ||
                          sub.status === 'cancelled'
                            ? ' subtasks__title--done'
                            : '')
                        }
                      >
                        {sub.title}
                        {priorityMarker(sub.priority, priorityScale) && (
                          <span
                            className="subtasks__priority"
                            aria-hidden="true"
                          >
                            {' '}
                            {priorityMarker(sub.priority, priorityScale)}
                          </span>
                        )}
                        <PendingGlyph task={sub} />
                      </span>
                    </li>
                  );
                })}
              </ul>
            )}
            {supportsSubtasks && (
              <div className="subtasks__add">
                <input
                  ref={subtaskInputRef}
                  type="text"
                  value={newSubtaskTitle}
                  onChange={(e) => setNewSubtaskTitle(e.target.value)}
                  onKeyDown={(e) => {
                    // Enter inside this input adds the subtask without
                    // submitting the parent form — preventDefault
                    // stops the form-submit fallthrough.
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      void addSubtask();
                    }
                  }}
                  placeholder={t('dialogs.task.subtasks.placeholder')}
                  aria-label={t('dialogs.task.subtasks.newAria')}
                  // Intentionally NOT disabled while busy: the addSubtask guard
                  // already blocks re-entry, and keeping it enabled means the
                  // Enter path never blurs focus to <body> mid-round-trip.
                />
                <button
                  type="button"
                  // aria-disabled (not native `disabled`) so a click doesn't
                  // drop focus to <body> during the create round-trip; the
                  // handler re-checks both guard conditions.
                  onClick={() => {
                    if (!subtaskBusy && newSubtaskTitle.trim()) void addSubtask();
                  }}
                  aria-disabled={subtaskBusy || !newSubtaskTitle.trim()}
                  aria-busy={subtaskBusy}
                  className="subtasks__add-button"
                >
                  {t('dialogs.task.subtasks.addButton')}
                </button>
              </div>
            )}
          </fieldset>
        )}

        {(isEdit
          ? draftSubtasks.length > 0
          : createSupportsSubtasks || draftSubtasks.length > 0) && (
          <fieldset className="form__field form__field--subtasks">
            <legend className="form__label">
              {isEdit
                ? t('dialogs.task.subtasks.draftsLeftHeading')
                : t('dialogs.task.subtasks.heading')}
            </legend>
            {/* Create mode: subtasks are staged as titles here and
                written right after the parent on Save (the parent has
                no id yet). They default to open/medium and inherit the
                parent's section, matching the inline edit-mode add. */}
            {draftSubtasks.length === 0 ? (
              <p className="subtasks__empty">
                {t('dialogs.task.subtasks.empty')}
              </p>
            ) : (
              <ul
                className="subtasks__list"
                aria-label={
                  isEdit
                    ? t('dialogs.task.subtasks.draftsLeftHeading')
                    : t('dialogs.task.subtasks.listAria')
                }
              >
                {draftSubtasks.map((title, i) => (
                  <li
                    key={`${i}-${title}`}
                    className="subtasks__row subtasks__row--draft"
                  >
                    <span className="subtasks__title">{title}</span>
                    <button
                      type="button"
                      className="subtasks__remove"
                      onClick={() =>
                        setDraftSubtasks((d) => d.filter((_, j) => j !== i))
                      }
                      aria-label={t('dialogs.task.subtasks.removeAria', {
                        title,
                      })}
                    >
                      ✕
                    </button>
                  </li>
                ))}
              </ul>
            )}
            {!draftsFit ? (
              // List was switched to one that can't hold subtasks while
              // drafts are still staged — warn instead of dropping them.
              <p className="form__hint form__hint--warning">
                {t('dialogs.task.subtasks.listNoSubtasks')}
              </p>
            ) : isEdit ? null : (
              <div className="subtasks__add">
                <input
                  type="text"
                  value={newSubtaskTitle}
                  onChange={(e) => setNewSubtaskTitle(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      addDraftSubtask();
                    }
                  }}
                  placeholder={t('dialogs.task.subtasks.placeholder')}
                  aria-label={t('dialogs.task.subtasks.newAria')}
                />
                <button
                  type="button"
                  onClick={addDraftSubtask}
                  disabled={!newSubtaskTitle.trim()}
                  className="subtasks__add-button"
                >
                  {t('dialogs.task.subtasks.addButton')}
                </button>
              </div>
            )}
          </fieldset>
        )}

        {error && (
          <p role="alert" className="form__error">
            {error}
          </p>
        )}

        <div className="form__actions">
          {isEdit && (
            <button
              type="button"
              onClick={onDelete}
              aria-disabled={submitting || undefined}
              className="form__action form__action--danger"
            >
              {t('dialogs.task.delete')}
            </button>
          )}
          <button
            type="button"
            // aria-disabled (matching the delete button above) instead of native
            // disabled: natively disabling the focused Save/Cancel button blurs
            // focus to <body> for the whole save and strands it there when the
            // save fails. The onClick guard preserves "can't cancel mid-save".
            onClick={() => {
              if (!submitting) onClose();
            }}
            aria-disabled={submitting || undefined}
            className="form__action"
          >
            {t('dialogs.cancel')}
          </button>
          <button
            type="submit"
            // aria-disabled keeps focus on Save through the round-trip; the
            // onSubmit re-entry guard (`if (submitting) return`) already blocks
            // a double write.
            aria-disabled={submitting || undefined}
            className="form__action form__action--primary"
          >
            {isEdit ? t('dialogs.save') : t('dialogs.create')}
          </button>
        </div>
      </form>
    </Modal>
    {timeLossAsk && (
      <ConfirmDialog
        isOpen
        onClose={() => setTimeLossAsk(null)}
        onCancel={() => {
          // No: the time controls are hidden in such a list, and the way to
          // keep the time is another list. A frame later, after the
          // question's Modal has given the focus back to Save.
          requestAnimationFrame(() => listSelectRef.current?.focus());
        }}
        onConfirm={() => {
          setTimeLossAsk(null);
          void onSubmit({ preventDefault: () => {} } as unknown as FormEvent, true);
        }}
        title={timeLossAsk.title}
        message={timeLossAsk.message}
        confirmLabel={timeLossAsk.confirm}
      />
    )}
    </>
  );
}

function buildInitialState(
  task: Task | null,
  defaultListId: string | undefined,
  defaultDate: string | undefined,
  defaultTitle: string | undefined,
  taskLists: { id: string; read_only: boolean }[],
  selectedTaskListIds: ReadonlySet<string>,
): FormState {
  if (task) {
    // Direct field-by-field mapping. Each slot is independently
    // optional — a task may have schedule only, deadline only, both
    // (Plan + Soft-Deadline), or neither (backlog).
    return {
      title: task.title,
      listId: task.list_id,
      sectionId: task.section_id ?? '',
      status: task.status,
      priority: task.priority,
      effort: task.effort,
      scheduledDate: task.scheduled_date ?? '',
      scheduledTime: task.scheduled_time?.slice(0, 5) ?? '',
      scheduledEndTime: task.scheduled_end_time?.slice(0, 5) ?? '',
      deadlineDate: task.deadline_date ?? '',
      deadlineTime: task.deadline_time?.slice(0, 5) ?? '',
      deadlineReminderDays: task.deadline_reminder_days,
      description: task.description ?? '',
      colorLabel: task.color_label ?? null,
      recurrence: recurrenceFromBackend(task.recurrence),
      reminders: task.reminders ?? [],
      assignees: task.assignees ?? [],
    };
  }
  // When the caller anchored us on a day, default to a scheduled
  // task on that day. When unset, the task starts dateless (backlog).
  const anchored = defaultDate ? defaultDate.slice(0, 10) : '';
  // Same fallback chain as the event picker: explicit default →
  // last-used (if still selectable) → first selectable (writable +
  // checked in the sidebar, the same set the dropdown offers) →
  // first list at all (degenerate case; submit blocks on it anyway).
  const selectable = selectableTaskLists(taskLists, {
    selectedIds: selectedTaskListIds,
  });
  const lastUsed = readLastUsedTaskList();
  const lastUsedIfValid =
    lastUsed && selectable.some((l) => l.id === lastUsed) ? lastUsed : null;
  const fallbackList =
    defaultListId ??
    lastUsedIfValid ??
    selectable[0]?.id ??
    taskLists[0]?.id ??
    '';
  return {
    title: defaultTitle ?? '',
    listId: fallbackList,
    sectionId: '',
    status: 'open',
    priority: 'medium',
    effort: 'medium',
    scheduledDate: anchored,
    scheduledTime: '',
    scheduledEndTime: '',
    deadlineDate: '',
    deadlineTime: '',
    deadlineReminderDays: null,
    description: '',
    colorLabel: null,
    recurrence: { ...TASK_RECURRENCE_DEFAULT },
    reminders: [],
    assignees: [],
  };
}

interface DeadlineFields {
  scheduled_date: string | null;
  scheduled_time: string | null;
  scheduled_end_time: string | null;
  deadline_date: string | null;
  deadline_time: string | null;
}

/**
 * Walk the whole subtree rooted at `parentId` and return every
 * descendant — direct children plus grand-children, recursively.
 * Used by the list-change cascade so a parent moving to a new
 * task list takes its entire family along.
 *
 * Iterative to avoid stack issues on adversarial deep nesting,
 * even though the UI doesn't currently encourage trees beyond two
 * levels.
 */
/**
 * Apply a list of ancestor recompute writes — flips the `status` and
 * `completed_at` of each affected task. The cascade planner produces
 * the writes; this helper just executes them. Iterates the snapshot
 * so each Task object stays canonical (we only change two fields).
 * Gives the saved rows back: some may wait. They go into `kept` too, which
 * holds them where another write failed.
 */
async function applyAncestorWrites(
  writes: StatusWrite[],
  snapshot: Task[],
  since?: Map<string, Task>,
  kept: Task[] = [],
): Promise<Task[]> {
  const { failures, saved } = await tryAncestorWrites(writes, snapshot, since);
  kept.push(...saved);
  if (failures.length > 0) throw failureOfWrites('cascade', failures, saved.length > 0);
  return saved;
}

/** [`applyAncestorWrites`]'s writes, every one attempted, as on the phone.
 *  `since`: rows written since the plan, by the id it names them under. */
async function tryAncestorWrites(
  writes: StatusWrite[],
  snapshot: Task[],
  since: Map<string, Task> = new Map(),
): Promise<{ failures: unknown[]; saved: Task[] }> {
  const failures: unknown[] = [];
  const saved: Task[] = [];
  const byId = new Map(snapshot.map((row) => [row.id, row]));
  const waits = cascadeWaits(null, snapshot);
  for (const w of writes) {
    const target = since.get(w.taskId) ?? byId.get(w.taskId);
    if (!target) continue;
    try {
      saved.push(await writeAncestor(target, w, waits.mayWait(w.taskId)));
    } catch (err) {
      failures.push(err);
      waits.failed(w.taskId, err);
    }
  }
  return { failures, saved };
}

/** One planned status write of the family, onto `target` as the snapshot
 *  holds it. */
async function writeAncestor(target: Task, w: StatusWrite, mayWait: boolean): Promise<Task> {
  return updateTask(
    {
      ...target,
      status: w.status,
      completed_at:
        w.status === 'completed' ? (target.completed_at ?? new Date().toISOString()) : null,
      // Honour the planner's auto-date companion write — see the
      // matching block in useTaskStatusToggle.applyCascade.
      scheduled_date:
        w.scheduledDate !== undefined ? w.scheduledDate : target.scheduled_date,
    },
    { before: target, mayWait },
  );
}

function collectDescendants(parentId: string, all: Task[]): Task[] {
  const out: Task[] = [];
  const stack: string[] = [parentId];
  // Visit every task at most once — external providers can deliver a
  // parent cycle, which would otherwise loop (and grow `out`) forever.
  const seen = new Set<string>([parentId]);
  while (stack.length > 0) {
    const id = stack.pop()!;
    for (const t of all) {
      if (t.parent_id === id && !seen.has(t.id)) {
        seen.add(t.id);
        out.push(t);
        stack.push(t.id);
      }
    }
  }
  return out;
}

/**
 * Project the form's two date+time pairs onto the wire shape. Both
 * slots are independent: each is "set" only if the date is non-empty.
 * Time without a date silently drops — the UI prevents this, but the
 * helper stays defensive.
 *
 * Time values come in as `HH:MM`; the wire uses `HH:MM:SS`.
 */
function splitDeadline(form: FormState): DeadlineFields {
  const scheduledDate = form.scheduledDate || null;
  const scheduledTime =
    scheduledDate && form.scheduledTime
      ? `${form.scheduledTime}:00`
      : null;
  // A block that ends before it starts is not one. The store drops it too, but
  // saying so here keeps the dialog and the row in agreement.
  const scheduledEndTime =
    scheduledTime && form.scheduledEndTime > form.scheduledTime
      ? `${form.scheduledEndTime}:00`
      : null;
  const deadlineDate = form.deadlineDate || null;
  const deadlineTime =
    deadlineDate && form.deadlineTime
      ? `${form.deadlineTime}:00`
      : null;
  return {
    scheduled_date: scheduledDate,
    scheduled_time: scheduledTime,
    scheduled_end_time: scheduledEndTime,
    deadline_date: deadlineDate,
    deadline_time: deadlineTime,
  };
}

