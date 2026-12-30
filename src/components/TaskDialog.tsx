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
import {
  showContextMenu,
  taskListMembers,
  type ContextMenuItemRequest,
} from '../api/client';
import {
  isSectionGone,
  assigneeField,
  type AssigneePool,
  assigneePoolErrorMessage,
  canEditSections,
  closeEditor,
  effortSuffix,
  idNow,
  isImportantPriority,
  isToBeCreated,
  lastingKey,
  newTaskForm,
  normalPriority,
  offerOptions,
  pendingEditorNote,
  pendingSuffix,
  priorityMarker,
  prioritySuffix,
  sectionsUnread,
  say,
  statusI18nKey,
  statusMarker,
  taskFormChanged,
  taskFormFilled,
  taskFormOf,
  taskFormRepeating,
  taskFormShown,
  taskFormWith,
  type TaskTold,
} from '@aperio/shared';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import type {
  Task,
  TaskEffort,
  TaskForm,
  TaskFormChange,
  TaskPriority,
  TaskStatus,
} from '../api/types';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useContainerActions } from '../state/useContainerActions';
import { currentUserForOpened } from '../state/currentUser';
import { timeInputStep } from '../state/timeStep';
import { useDialogState } from '../state/dialogStateContext';
import { useListedSections, useSeenSections } from '../state/useSections';
import { useHomes } from '../state/useHomes';
import { useSettings } from '../state/useSettings';
import { useTasks } from '../state/useTasks';
import { useQuestions } from '../state/useQuestions';
import { useTaskActions } from '../state/useTaskActions';
import { useTaskDeleteRequest } from '../state/useTaskDeleteRequest';
import { useTaskPriorityAction } from '../state/useTaskPriority';
import { useTaskStatusActions } from '../state/useTaskStatusToggle';
import { AssigneePicker } from './AssigneePicker';
import { ColorLabelSelect } from './ColorLabelSelect';
import { DayField } from './DayField';
import { Modal } from './Modal';
import { PendingGlyph } from './PendingGlyph';
import { TitleSuggestBox } from './TitleSuggestBox';
import { useTitleSuggestions } from '../state/useTitleSuggestions';
import { RemindersEditor } from './RemindersEditor';
import { SoundPrefField } from './SoundPrefField';
import { TaskRecurrenceSelector } from './TaskRecurrenceSelector';

/**
 * Task create / edit dialog (DESIGN.md section 9.9).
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
   *  user picked one of its offers. Create only. */
  prefillFrom?: Task | null;
  /** The caller chose `defaultListId` deliberately, so `prefillFrom` must
   *  leave it alone. The quick-add sets it only when its picker was left on
   *  something other than the default it showed (decision 160). */
  targetPinned?: boolean;
}

/** Whether both say the same of the task. Whom it had in lists it left is no part of that. */
const saySame = (one: TaskForm, other: TaskForm) =>
  JSON.stringify({ ...one, left_on: {} }) === JSON.stringify({ ...other, left_on: {} });

/** A form whose section is gone. */
const notIn = (gone: string | null) => (form: TaskForm) =>
  form.section_id === gone ? { ...form, section_id: null } : form;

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
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const announce = useAnnouncer();
  const {
    taskLists,
    selectedTaskListIds,
    colorLabels,
  } = useCalendarStore();
  const { priorityScale, timeStepMinutes } = useSettings();
  const homes = useHomes('tasks', taskLists, selectedTaskListIds);
  const home = homes.forNew(defaultListId) ?? '';
  const { tasks } = useTasks();
  const { invalidateData } = useDialogState();
  // The task as a save left it whose new subtasks did not all follow: it
  // stands, so the editor edits it from then on — its fields go out as an
  // update, and the next Save makes the drafts still left under it (273;
  // Toni, 2026-10-24). Creating it again would make two, and one that was
  // moved is no longer where it was opened.
  const [savedTask, setSavedTask] = useState<Task | null>(null);
  const opened = savedTask ?? taskProp;
  // By the id its row has now: one made here while its provider could not take
  // it goes by Aperio's own until it stands there, and its subtasks with it.
  const taskId = opened && idNow(opened.id, tasks);
  const task = useMemo(
    () => (opened == null || taskId == null ? null : { ...opened, id: taskId }),
    [opened, taskId],
  );
  useEffect(() => {
    setSavedTask(null);
  }, [isOpen, taskProp?.id]);
  // Shared status actions — one request to the core, which has the family
  // follow, and the SR announce. Used both for the listbox
  // Space-toggle and the per-row context menu.
  const { toggle: toggleSubtaskAction, set: setSubtaskAction } =
    useTaskStatusActions();
  const setSubtaskPriority = useTaskPriorityAction();
  const { requestTaskDelete, taskDeleteDialog } = useTaskDeleteRequest();
  const { addSubtask: addSubtaskTo, save, remove } = useTaskActions();
  const { begin, questionDialog } = useQuestions();

  const isEdit = task !== null;
  const descriptionFieldId = useId();
  const listLockedId = useId();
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
  const initialState = useMemo<TaskForm>(
    () =>
      task ? taskFormOf(task) : newTaskForm(home, { title: defaultTitle, day: defaultDate }),
    [task, home, defaultDate, defaultTitle],
  );

  const [form, setForm] = useState<TaskForm>(initialState);
  /** The form as it would be if nobody had typed anything: closing asks about the rest. */
  const [untouched, setUntouched] = useState<TaskForm>(initialState);
  const formRef = useRef(form);
  formRef.current = form;
  const shown = useMemo(() => taskFormShown(form, task, taskLists), [form, task, taskLists]);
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
  const titleOptions = useMemo(() => offerOptions(titleMatches, t), [titleMatches, t]);
  /**
   * Fill the editor from an earlier task.
   *
   * Split out from the suggestion list because the QUICK-ADD hands one in
   * too: picking an offer there opens this editor already filled, instead of
   * filling a one-line capture form the user then has to expand anyway.
   */
  const applyTaskPrefill = useCallback(
    (source: Task, stays = false): string | null => {
      const filled = (into: TaskForm) => taskFormFilled(into, source, stays, taskLists);
      setForm((prev) => filled(prev).form);
      const { note } = filled(formRef.current);
      const said = note && say(note, t, language);
      setPrefillListNote(said);
      return said;
    },
    [taskLists, t, language],
  );

  const acceptTitleSuggestion = useCallback(
    (key: string) => {
      const source = titleMatches.find((offer) => offer.key === key)?.item;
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
  const appliedInitialRef = useRef<TaskForm | null>(null);
  /** The form it replaced, which may still be the one shown (see the twin in
   *  EventDialog). */
  const replacedFormRef = useRef<TaskForm | null>(null);

  useEffect(() => {
    if (!isOpen) return;
    // `initialState` re-derives while the dialog is OPEN whenever its memo
    // inputs churn identity — routinely: every background task-list catalog
    // refresh (CacheSyncListener → refreshTaskLists) rebuilds `taskLists`
    // and the selection Set. Resetting then silently wiped the user's
    // in-progress form back to the defaults (status to 'open', edits gone)
    // with no announcement — a screen-reader user saved a task whose fields
    // had been swapped under them. So: adopt a fresh initialState only
    // while the form is still PRISTINE (saying the same as the last one we
    // applied, no staged subtasks, nothing typed in the subtask box). Once
    // the user touched anything, their form wins until the dialog closes.
    const baseline = appliedInitialRef.current;
    const firstHydrate = baseline === null;
    const pristine =
      firstHydrate ||
      ((formRef.current === replacedFormRef.current || saySame(formRef.current, baseline)) &&
        draftSubtasksRef.current.length === 0 &&
        newSubtaskTitleRef.current === '');
    if (!pristine) return;
    appliedInitialRef.current = initialState;
    replacedFormRef.current = formRef.current;
    // A form back on its baseline may still have left other lists in this
    // opening, so whom it had there stays; and a reset that moves it to
    // another list leaves this one, like the list field.
    setForm((prev) => {
      if (firstHydrate) return initialState;
      const { left_on } = taskFormWith(prev, { set: 'list', to: initialState.list_id });
      return { ...initialState, left_on };
    });
    setUntouched(initialState);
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
    const note = applyTaskPrefill(prefillFrom, targetPinned === true);
    setUntouched(
      (prev) => taskFormFilled(prev, prefillFrom, targetPinned === true, taskLists).form,
    );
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
    taskLists,
    applyTaskPrefill,
    announce,
    t,
    baselineResets,
  ]);

  // Mirror a subtask-cascade-updated status into the Status field while the
  // editor is open. Saving keeps it by itself (`status_chosen`). Matches the
  // mobile editor's `syncParent`. Edit mode only (a brand-new task has no store
  // row), and only until the user changes the field by hand.
  const liveStatus = task
    ? tasks.find((tt) => tt.id === task.id)?.status
    : undefined;
  useEffect(() => {
    if (liveStatus === undefined) return;
    setForm((f) =>
      f.status_chosen || f.status === liveStatus ? f : { ...f, status: liveStatus },
    );
    // It is stored: another one chosen now is a change.
    setUntouched((f) => (f.status === liveStatus ? f : { ...f, status: liveStatus }));
  }, [liveStatus]);

  // Which sections are offered is the list's that the form is on now.
  const listForSections = taskLists.find((l) => l.id === form.list_id);
  const listed = useListedSections(isOpen && shown.sections ? form.list_id : null).value;
  // Of a list that could not be read the ones written here, so the picker
  // says where the task is filed.
  const sectionsForList = useMemo(() => listed?.sections ?? [], [listed]);
  const unread = sectionsUnread(listed, t);
  // The edited task's own section where its list, as it is kept, does not have it:
  // offered by id alone, since its name is not known.
  const ownSection = task?.list_id === form.list_id ? (task.section_id ?? null) : null;
  const seenSections = useSeenSections(form.list_id, listed);
  const ownSectionUnread =
    ownSection !== null &&
    !seenSections.has(ownSection) &&
    !sectionsForList.some((s) => s.id === ownSection)
      ? ownSection
      : null;
  // The section picked is one whose name is known: only that one can be
  // renamed or deleted here.
  const sectionKnown = sectionsForList.some((s) => s.id === form.section_id);
  const sectionsManageable = shown.sections && canEditSections(listForSections);

  // Load the assignee pool + "me" identity for the targeted list. Empty
  // for local lists / providers without sharing — whose lists hold no
  // assignees, so the field is hidden there anyway. A failed read is kept
  // as such: the field says why, instead of disappearing.
  useEffect(() => {
    if (!isOpen || !form.list_id) {
      setPool({ status: 'ready', members: [] });
      setCurrentUserId(null);
      return;
    }
    let cancelled = false;
    setPool({ status: 'loading' });
    void taskListMembers(form.list_id)
      .then((m) => {
        if (!cancelled) setPool({ status: 'ready', members: m });
      })
      .catch((error: unknown) => {
        if (!cancelled) setPool({ status: 'failed', error });
      });
    void currentUserForOpened(form.list_id)
      .then((u) => {
        if (!cancelled) setCurrentUserId(u?.id ?? null);
      })
      .catch(() => {
        if (!cancelled) setCurrentUserId(null);
      });
    return () => {
      cancelled = true;
    };
  }, [isOpen, form.list_id, poolRead]);
  const assignees = assigneeField(shown.assignment, pool);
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

  // One of another list, or that is not in its list any more, is no place.
  useEffect(() => {
    if (isSectionGone(listed, form.section_id ?? '', { own: ownSection, seen: seenSections })) {
      setForm((prev) => ({ ...prev, section_id: null }));
      setUntouched(notIn(form.section_id));
    }
  }, [form.section_id, listed, ownSection, seenSections]);

  // ── Section management ──────────────────────────────────────────────
  // `sectionMode` reveals an inline name input for create / rename; the
  // commands persist immediately (like subtasks), and the picker shows them. (`sectionMode` is declared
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
  }, [isOpen, form.list_id]);

  const { saveSection, removeSection } = useContainerActions();
  const submitSection = useCallback(async () => {
    if (sectionBusy) return;
    const { list_id, section_id } = form;
    const before =
      sectionMode === 'rename' ? sectionsForList.find((s) => s.id === section_id) : undefined;
    // Gone meanwhile: there is nothing to rename.
    if (sectionMode === 'rename' && !before) {
      setSectionMode(null);
      return;
    }
    setSectionBusy(true);
    setSectionError(null);
    const { said, stands, answer } = await saveSection({
      list_id,
      before,
      name: sectionDraft,
      colour: sectionColorDraft,
    });
    setSectionBusy(false);
    const saved = answer?.section;
    if (saved && !before) setForm((prev) => ({ ...prev, section_id: saved.id }));
    if (stands === 'whole') announce(said);
    else setSectionError(said);
    // What stands is not made again.
    if (stands === 'nothing') return;
    setSectionMode(null);
    setSectionDraft('');
    setSectionColorDraft(null);
  }, [
    sectionDraft,
    sectionColorDraft,
    sectionBusy,
    sectionMode,
    form,
    sectionsForList,
    saveSection,
    announce,
  ]);

  const deleteCurrentSection = useCallback(async () => {
    const section = sectionsForList.find((s) => s.id === form.section_id);
    if (!section || sectionBusy) return;
    const asker = begin();
    if (asker === null) return;
    setSectionBusy(true);
    setSectionError(null);
    const told = await removeSection(section, asker);
    setSectionBusy(false);
    // Left as it is: the question gave the focus back.
    if (told === null) return;
    if (told.stands === 'nothing') setSectionError(told.said);
    else {
      announce(told.said);
      const wentAlong = listForSections?.task_capabilities?.deletes_tasks_with_section ?? false;
      if (wentAlong && task?.section_id === section.id) {
        // The task that is edited was in it.
        onClose();
        return;
      }
      setForm((prev) => ({ ...prev, section_id: null }));
      setUntouched(notIn(section.id));
    }
    // The delete button unmounts once form.section_id clears (the manage
    // buttons hide), so land focus on the stable section <select> — which now
    // reads "Kein Abschnitt" — instead of letting it fall to <body>.
    sectionSelectRef.current?.focus({ preventScroll: true });
  }, [
    form.section_id,
    sectionBusy,
    sectionsForList,
    begin,
    removeSection,
    announce,
    listForSections,
    task,
    onClose,
  ]);

  const update = useCallback(
    <K extends keyof TaskForm>(key: K, value: TaskForm[K]) => {
      setForm((prev) => ({ ...prev, [key]: value }));
    },
    [],
  );
  /** Set a field that takes others along. */
  const step = useCallback(
    (change: TaskFormChange) => setForm((prev) => taskFormWith(prev, change)),
    [],
  );
  const updateDay = useCallback(
    (which: 'planned' | 'deadline', patch: Partial<TaskForm['planned']>) =>
      setForm((prev) => ({ ...prev, [which]: { ...prev[which], ...patch } })),
    [],
  );

  // Clear an optional date slot back to unset. A native `<input
  // type="date">` can't be reliably emptied by keyboard / screen
  // reader, so each slot gets an explicit button that wipes both the
  // date and its companion time, then parks focus on the (now empty)
  // date input and announces the change.
  const clearScheduled = useCallback(() => {
    step({ set: 'not_planned' });
    scheduledDateRef.current?.focus();
    announce(t('dialogs.task.fields.scheduled.cleared'));
  }, [step, announce, t]);
  // …and the TIME alone, keeping the day. A task moves from "Tuesday at 14:00"
  // to "some time on Tuesday" often enough that having to clear the whole slot
  // and type the date again was the wrong shape — and a native
  // `<input type="time">` is no more emptiable by keyboard than a date one.
  // Focus stays on the time field: it is still there, just empty, and it is
  // where the user was.
  const clearScheduledTime = useCallback(() => {
    step({ set: 'time', to: null });
    scheduledTimeRef.current?.focus();
    announce(t('dialogs.task.fields.scheduled.timeCleared'));
  }, [step, announce, t]);
  const clearDeadline = useCallback(() => {
    step({ set: 'no_deadline' });
    deadlineDateRef.current?.focus();
    announce(t('dialogs.task.fields.deadline.cleared'));
  }, [step, announce, t]);

  const clearDeadlineTime = useCallback(() => {
    // The deadline's reminder override counts in DAYS before the deadline, so
    // it still means something without a time of day — unlike the date, which
    // it cannot survive.
    updateDay('deadline', { time: null });
    deadlineTimeRef.current?.focus();
    announce(t('dialogs.task.fields.deadline.timeCleared'));
  }, [updateDay, announce, t]);

  // Subtask mutations apply immediately (not staged with the parent
  // form's Save) so the user can check things off without losing
  // unsaved parent-field edits. Each path bumps dataVersion so
  // useTasks refetches and the inline list refreshes.
  const addSubtask = useCallback(async () => {
    if (!task) return;
    const trimmed = newSubtaskTitle.trim();
    // Not while it saves: that may move the task, or close the editor.
    if (!trimmed || subtaskBusy || submitting) return;
    // Remember which control triggered the add (the input on the Enter path,
    // the button on the click path) so the finally can tell "focus is still
    // where I left it" from "the user tabbed away during the round-trip".
    const focusAtStart = document.activeElement;
    setSubtaskBusy(true);
    // Free for the next title at once, and nothing a save would create again. The
    // input stays enabled during the round-trip, so the Enter path never blurs to
    // <body>.
    setNewSubtaskTitle('');
    try {
      const { said, stands } = await addSubtaskTo(task, trimmed);
      if (stands === 'nothing') setNewSubtaskTitle((next) => (next === '' ? trimmed : next));
      invalidateData();
      // Said rather than put in the parent form's error slot.
      announce(said);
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
  }, [task, newSubtaskTitle, subtaskBusy, submitting, addSubtaskTo, invalidateData, announce]);

  // Create mode: stage a subtask title on the form. They're created right
  // after the parent on Save (the parent's id doesn't exist yet here).
  const addDraftSubtask = useCallback(() => {
    const trimmed = newSubtaskTitle.trim();
    if (!trimmed || submitting) return;
    setDraftSubtasks((d) => [...d, trimmed]);
    setNewSubtaskTitle('');
    announce(t('actions.added', { title: trimmed }));
  }, [newSubtaskTitle, submitting, announce, t]);

  // Subtask status changes go through the shared hook — that gives
  // us the same cascade (recompute parent, propagate further up) we
  // get on every other task surface.
  const toggleSubtaskStatus = useCallback(
    async (subtask: Task) => {
      await toggleSubtaskAction(subtask);
    },
    [toggleSubtaskAction],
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
        requestTaskDelete(subtask);
      }
    },
    [t, setSubtaskStatus, setSubtaskPriority, requestTaskDelete, priorityScale],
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

  const listSelectRef = useRef<HTMLSelectElement>(null);
  /** Said and closed, or read first: what stands only in part, the form's way on, or why
   *  nothing was written. */
  const finish = useCallback(
    ({ said, stands }: TaskTold) => {
      if (stands === 'whole') {
        announce(said);
        onClose();
        return;
      }
      invalidateData();
      if (stands === 'partly') showNotice(said);
      else setError(said);
    },
    [announce, onClose, invalidateData, showNotice],
  );
  /** Those to create with a save, also one that is typed and was not added. */
  const newSubtasks = useMemo(() => {
    const typed = newSubtaskTitle.trim();
    return typed ? [...draftSubtasks, typed] : draftSubtasks;
  }, [draftSubtasks, newSubtaskTitle]);
  const onSubmit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      if (submitting) return;
      setError(null);
      const asker = begin();
      if (asker === null) return;
      setSubmitting(true);
      // The typed one is added with that. Left in its field it could be added once more
      // meanwhile, and it would be hidden where the list takes none.
      setDraftSubtasks(newSubtasks);
      setNewSubtaskTitle('');
      const told = await save({ form, task, subtasks: newSubtasks }, asker);
      setSubmitting(false);
      if (told === null) {
        // Not without its times: the way to keep them is another list. A
        // frame later, after the question has given the focus back to Save.
        requestAnimationFrame(() => listSelectRef.current?.focus());
        return;
      }
      if (told.task === null || told.toCreate.length === 0) {
        finish(told);
        return;
      }
      // The editor edits what stands from here: the form takes the task as it
      // was stored, with what its create derived (a day pinned on start), so
      // saving it changes only what the user changes.
      invalidateData();
      const created = taskFormOf(told.task);
      setForm(({ left_on }) => ({ ...created, left_on }));
      setUntouched(created);
      setSavedTask(told.task);
      setDraftSubtasks(told.toCreate);
      setError(told.said);
    },
    [form, submitting, task, newSubtasks, begin, save, finish, invalidateData],
  );

  const onDelete = useCallback(async () => {
    if (!task || submitting) return;
    const asker = begin();
    if (asker === null) return;
    setError(null);
    setSubmitting(true);
    const told = await remove(task, asker);
    setSubmitting(false);
    if (told !== null) finish(told);
  }, [task, submitting, begin, remove, finish]);

  const renamed =
    sectionMode === 'rename' ? sectionsForList.find(({ id }) => id === form.section_id) : null;
  const isSectionNamed = sectionDraft.trim() !== '' && sectionDraft !== renamed?.name;
  const isSectionColoured = sectionColorDraft !== (renamed?.color_label ?? null);
  const isSectionTyped = sectionMode !== null && (isSectionNamed || isSectionColoured);
  // Not while it saves: what became of that would never be said.
  const close = () => {
    if (submitting) return;
    // The one of now: a day may have settled in it with the key that closes.
    const isChanged = taskFormChanged(formRef.current, untouched, newSubtasks);
    closeEditor(isChanged || isSectionTyped, begin, onClose);
  };

  const title = isEdit
    ? t('dialogs.task.editTitle')
    : t('dialogs.task.newTitle');
  const pendingNote = task && pendingEditorNote(t, task, 'task');

  if (notice) {
    return <CloseOnlyNotice title={title} sentence={notice} onClose={onClose} />;
  }

  return (
    <>
    <Modal
      isOpen={isOpen}
      onClose={close}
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
            value={form.list_id}
            onChange={(e) => {
              // The user has answered the question the note asked.
              setPrefillListNote(null);
              step({ set: 'list', to: e.target.value });
            }}
            required
            disabled={shown.list_locked !== null}
            aria-describedby={shown.list_locked ? listLockedId : undefined}
          >
            <option value="" disabled>
              {t('dialogs.task.pickList')}
            </option>
            {/* Offer only lists the user can write to AND still checks in the
                sidebar (`cal_core::home` — the task twin of the event
                editor's calendar filter): a read-only list rejects writes, and
                a deselected list is a confusing target. The task being edited
                might itself live on such a list — `currentId` keeps it so the
                picker still matches `form.list_id`. */}
            {homes.offered(form.list_id).map((list) => (
              <option key={list.id} value={list.id}>
                {list.name}
              </option>
            ))}
          </select>
          {prefillListNote && (
            <span className="form__hint">{prefillListNote}</span>
          )}
          {shown.list_locked && (
            <p id={listLockedId} className="form__hint">
              {say(shown.list_locked, t)}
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
                value={shown.assignees}
                currentUserId={currentUserId}
                mode={shown.assignment}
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

        {shown.sections && (
          <div className="form__field">
            <label className="form__label" htmlFor={sectionFieldId}>
              {t('dialogs.task.fields.section')}
            </label>
            <div className="section-field">
              <select
                id={sectionFieldId}
                ref={sectionSelectRef}
                value={form.section_id ?? ''}
                onChange={(e) => update('section_id', e.target.value || null)}
                disabled={sectionMode !== null}
                aria-describedby={unread ? sectionUnreadId : undefined}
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
              {/* Hidden while the inline name editor is open. */}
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
                  {form.section_id && sectionKnown && (
                    <>
                      <button
                        type="button"
                        className="section-field__button"
                        onClick={() => {
                          const cur = sectionsForList.find(
                            (s) => s.id === form.section_id,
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
                        aria-disabled={sectionBusy || undefined}
                      >
                        {t('dialogs.task.section.delete')}
                      </button>
                    </>
                  )}
                </>
              )}
            </div>
            {unread && (
              <p id={sectionUnreadId} className="form__hint form__hint--warning">
                {unread}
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
                  // the submitSection guard blocks a double write.
                  onClick={() => void submitSection()}
                  aria-disabled={sectionBusy || undefined}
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
              onChange={(e) => step({ set: 'status', to: e.target.value as TaskStatus })}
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
                onChange={(e) => step({ set: 'important', to: e.target.checked })}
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
                  step({ set: 'priority', to: e.target.value as TaskPriority })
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
        {shown.completed && (
          <p className="form__hint task-dialog__completed-at">
            {say(shown.completed, t, language)}
          </p>
        )}

        {/* Two independent date+time blocks. Either or both can be
            unset (empty date input). The time input next to each
            date is disabled when the date is empty: a time without
            a day means nothing. Clearing the date leaves the time
            standing; it is not saved without a day, and is there
            again once the day is. */}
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
              <DayField
                ref={scheduledDateRef}
                value={form.planned.day}
                onChange={(day) => updateDay('planned', { day })}
              />
            </label>
            {shown.times && (
              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.task.fields.scheduled.time')}
                </span>
                <input
                  ref={scheduledTimeRef}
                  type="time"
                  value={form.planned.time ?? ''}
                  step={timeInputStep(form.planned.time ?? '', timeStepMinutes)}
                  onChange={(e) => step({ set: 'time', to: e.target.value || null })}
                  disabled={!form.planned.day}
                  aria-disabled={!form.planned.day || undefined}
                />
              </label>
            )}
          </div>
          {shown.until && (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.task.fields.scheduled.endTime')}
              </span>
              <input
                type="time"
                value={form.planned.until ?? ''}
                step={timeInputStep(form.planned.until ?? '', timeStepMinutes)}
                onChange={(e) => updateDay('planned', { until: e.target.value || null })}
              />
            </label>
          )}
          {!shown.times && (
            <p className="form__hint">
              {t('dialogs.task.fields.noTimeOfDay')}
            </p>
          )}
          {shown.times && form.planned.time && form.planned.day && (
            <button
              type="button"
              className="form__inline-clear"
              onClick={clearScheduledTime}
            >
              {t('dialogs.task.fields.scheduled.clearTime')}
            </button>
          )}
          {form.planned.day && (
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
              <DayField
                ref={deadlineDateRef}
                value={form.deadline.day}
                onChange={(day) => updateDay('deadline', { day })}
              />
            </label>
            {shown.times && (
              <label className="form__field">
                <span className="form__label">
                  {t('dialogs.task.fields.deadline.time')}
                </span>
                <input
                  ref={deadlineTimeRef}
                  type="time"
                  value={form.deadline.time ?? ''}
                  step={timeInputStep(form.deadline.time ?? '', timeStepMinutes)}
                  onChange={(e) => updateDay('deadline', { time: e.target.value || null })}
                  disabled={!form.deadline.day}
                  aria-disabled={!form.deadline.day || undefined}
                />
              </label>
            )}
          </div>
          {shown.times && form.deadline.time && form.deadline.day && (
            <button
              type="button"
              className="form__inline-clear"
              onClick={clearDeadlineTime}
            >
              {t('dialogs.task.fields.deadline.clearTime')}
            </button>
          )}
          {shown.reminder_days.length > 0 && (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.task.fields.deadlineReminder.label')}
              </span>
              <select
                value={form.deadline_reminder_days ?? ''}
                onChange={(e) =>
                  update(
                    'deadline_reminder_days',
                    e.target.value === '' ? null : Number(e.target.value),
                  )
                }
              >
                {shown.reminder_days.map(({ days, label }) => (
                  <option key={days} value={days ?? ''}>
                    {say(label, t)}
                  </option>
                ))}
              </select>
            </label>
          )}
          {shown.reminder_days.length > 0 && (
            <p className="form__hint">
              {t('dialogs.task.fields.deadlineReminder.hint')}
            </p>
          )}
          {form.deadline.day && (
            <button
              type="button"
              className="form__inline-clear"
              onClick={clearDeadline}
            >
              {t('dialogs.task.fields.deadline.clear')}
            </button>
          )}
        </fieldset>

        <div className="form__field">
          <label className="form__label" htmlFor={descriptionFieldId}>
            {t('dialogs.task.fields.description')}
          </label>
          <textarea
            id={descriptionFieldId}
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
        </div>
        <DescriptionLinks text={form.description} />

        {shown.repeat && (
          <TaskRecurrenceSelector
            value={form.repeat}
            shown={shown.repeat}
            onChange={(repeat) => update('repeat', repeat)}
            onFrequency={(to) => setForm((prev) => taskFormRepeating(prev, to, taskLists))}
            onStep={step}
          />
        )}

        <RemindersEditor
          value={form.reminders}
          onChange={(next) => update('reminders', next)}
          of={{ of: 'task' }}
        />

        {/* §14.4 per-task sound override. Edit-only — a new task has no
            id to key the pref against, nor has one that is still to be
            created; new tasks inherit the list / global default. */}
        {isEdit && task && !isToBeCreated(task) && (
          <SoundPrefField of={{ of: 'item', id: task.id }} />
        )}

        <label className="form__field">
          <span className="form__label">
            {t('dialogs.task.fields.colorLabel')}
          </span>
          <ColorLabelSelect
            value={form.color_label}
            onChange={(next) => update('color_label', next)}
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
                      key={lastingKey(sub)}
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
                        <PendingGlyph item={sub} />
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
                  // handler has the same conditions.
                  onClick={() => {
                    void addSubtask();
                  }}
                  aria-disabled={subtaskBusy || submitting || !newSubtaskTitle.trim()}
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
          : shown.subtasks || draftSubtasks.length > 0) && (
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
                      onClick={() => {
                        if (submitting) return;
                        setDraftSubtasks((d) => d.filter((_, j) => j !== i));
                      }}
                      aria-disabled={submitting || undefined}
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
            {!shown.subtasks ? (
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
                  aria-disabled={submitting || !newSubtaskTitle.trim()}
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
            onClick={close}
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
    {questionDialog}
    {taskDeleteDialog}
    </>
  );
}
