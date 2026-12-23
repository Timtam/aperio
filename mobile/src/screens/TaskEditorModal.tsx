import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from 'react';
import {
  eventWriteFailureReason,
  partlySavedCauseReason,
  eventWriteLeftover,
  familyNotAllSentence,
  joinNames,
  movedSentence,
  moveStoppedSentence,
  stoppedFamily,
  readErrorMessage,
  withLaterForBusy,
  writeAfterLanded,
  writeErrorMessage,
  writeNeverLanded,
  writeStatusLanded,
} from '@aperio/shared';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Platform,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
  type TextInputInstance,
  type TextInstance,
  type ViewInstance,
} from 'react-native';

import type {
  PriorityScale,
  Reminder,
  Task,
  TaskEffort,
  TaskPriority,
  TaskRecurrenceValue,
  TaskStatus,
  TaskUser,
} from '@aperio/shared';
import {
  TASK_RECURRENCE_DEFAULT,
  fromBackend,
  isImportantPriority,
  normalPriority,
  selectableTaskLists,
  assigneeField,
  assigneesAfterMove,
  assigneePoolErrorMessage,
  clampAssignees,
  oncePerPress,
  selfAssignOnStatusChange,
  taskAssignmentMode,
  taskPrefillFrom,
  findOffer,
  offerOptions,
  offerUsable,
  pendingEditorNote,
  prefillTarget,
  taskTimeLossQuestion,
  WITHOUT_TIMES,
  toBackend,
  type AssigneePool,
  type CurrentUserRead,
} from '@aperio/shared';

import {
  createTask,
  getTaskById,
  getTasks,
  taskListMembers,
  updateTask,
} from '../api/client';
import { AssigneePicker } from '../components/AssigneePicker';
import { ColorLabelSelect } from '../components/ColorLabelSelect';
import { DateTimeFieldButton } from '../components/DateTimeFieldButton';
import { QuickTimeButton } from '../components/QuickTimeButton';
import { TitleSuggestions } from '../components/TitleSuggestions';
import {
  rankTaskSuggestions,
  useTitleSuggestions,
} from '../state/useTitleSuggestions';
import { DescriptionLinks } from '../components/DescriptionLinks';
import { SignatureButton } from '../components/SignatureButton';
import { FormScrollView } from '../components/FormScrollView';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { askNative } from '../components/askNative';
import { RemindersEditor } from '../components/RemindersEditor';
import { SegmentedSelect } from '../components/SegmentedSelect';
import { SoundSelect } from '../components/SoundSelect';
import { SubtaskSection } from '../components/SubtaskSection';
import { TitleField } from '../components/TitleField';
import { SwitchRow } from '../components/SwitchRow';
import { TaskRecurrenceSelector } from '../components/TaskRecurrenceSelector';
import { CloseOnlyNotice } from '../components/CloseOnlyNotice';
import { sayAfterFocusMove, sayAfterFocusMoveEverywhere } from '../a11y/said';
import { useCancelHeader } from '../components/useCancelHeader';
import { useActionHeader } from '../components/useActionHeader';
import { formatLocalDate, formatLocalTime } from '../intl/dateTimeField';
import { useShowHiddenTaskListTargets } from '../settings/hiddenTargets';
import { currentUserForOpened, currentUserForPress } from '../state/currentUser';
import { writeLastUsedTaskList } from '../state/lastUsedTaskList';
import { priorityScaleFor, readTaskBehaviour } from '../state/taskBehaviour';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { useSoundPref } from '../state/useSoundPref';
import { useTaskStore } from '../state/taskStoreContext';
import {
  cascadeEditorStatus,
  editorStatusFollows,
  followEditorStatus,
  collectDescendants,
  recomputeAncestors,
} from '../state/taskToggle';
import { withWaiting } from '../state/waitingWords';
import type { RootStackScreenProps } from '../navigation/types';
import { useThemedStyles, type ThemeColors } from '../theme';

// The rich task editor — a faithful RN port of the desktop TaskDialog, sub-4
// CORE: title, list, section, status, priority, scheduled + deadline date/time,
// description (+ a read-only "completed on" line). Recurrence and reminders are
// sub-4b; assignees (the same field states as the desktop, `assigneeField`),
// per-task sound and colour label came later. Saving is pure JS: it assembles
// a full CreateTaskRequest / Task that round-trips through the existing JSON
// bridge. The assignee pool's read is not quite: its refusal
// (`cal_core::ReadRefusal`, a fact of the core error's object) reaches the
// editor because both native modules
// wrap every host call, `taskListMembersJson` among them, in `hostCoded`.
// Every picker is a collapsed SelectFieldButton — one focus stop; the options
// open in a dialog (RN has no native <select>).

interface FormState {
  title: string;
  listId: string;
  sectionId: string; // '' = ungrouped
  status: TaskStatus;
  priority: TaskPriority;
  effort: TaskEffort;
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
  recurrence: TaskRecurrenceValue;
  reminders: Reminder[];
  colorLabel: string; // '' = no colour
  assignees: TaskUser[]; // empty on local lists / providers without sharing
}

function buildInitialState(
  loaded: Task | null,
  listId: string,
  seed?: { title?: string; scheduledDate?: string },
): FormState {
  if (!loaded) {
    return {
      title: seed?.title ?? '',
      listId,
      sectionId: '',
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      scheduledDate: seed?.scheduledDate ?? '',
      scheduledTime: '',
      scheduledEndTime: '',
      deadlineDate: '',
      deadlineTime: '',
      deadlineReminderDays: null,
      description: '',
      recurrence: { ...TASK_RECURRENCE_DEFAULT },
      reminders: [],
      colorLabel: '',
      assignees: [],
    };
  }
  return {
    title: loaded.title,
    listId: loaded.list_id,
    sectionId: loaded.section_id ?? '',
    status: loaded.status,
    priority: loaded.priority,
    effort: loaded.effort,
    scheduledDate: loaded.scheduled_date ?? '',
    scheduledTime: loaded.scheduled_time ? loaded.scheduled_time.slice(0, 5) : '',
    scheduledEndTime: loaded.scheduled_end_time
      ? loaded.scheduled_end_time.slice(0, 5)
      : '',
    deadlineDate: loaded.deadline_date ?? '',
    deadlineTime: loaded.deadline_time ? loaded.deadline_time.slice(0, 5) : '',
    deadlineReminderDays: loaded.deadline_reminder_days,
    description: loaded.description ?? '',
    recurrence: fromBackend(loaded.recurrence),
    reminders: loaded.reminders ?? [],
    colorLabel: loaded.color_label ?? '',
    assignees: loaded.assignees ?? [],
  };
}

const DATE_RE = /^\d{4}-\d{2}-\d{2}$/;
const TIME_RE = /^\d{2}:\d{2}$/;

/** Day presets offered for the per-task "remind me N days before the deadline"
 *  override. `null` (no override) is the implicit default and uses the global
 *  `tasks.deadlineCountdownDays`. */
const DEADLINE_REMINDER_PRESETS = [1, 2, 3, 5, 7, 14] as const;
/** Sentinel value for the "Default (global)" radio option; maps to/from `null`.
 *  Zero is safe — "0 days before" is never a real preset. */
const DEADLINE_REMINDER_DEFAULT = 0;

/** A day/time pair → stored shape: no date ⇒ both null (the DB CHECK forbids a
 *  time without a date); a `HH:MM` time is stored as `HH:MM:00`. */
function toStored(date: string, time: string): {
  date: string | null;
  time: string | null;
} {
  const d = date.trim();
  if (!d) return { date: null, time: null };
  const t = time.trim();
  return { date: d, time: t ? `${t}:00` : null };
}

/** True when a non-empty date is malformed in shape OR calendar value (month
 *  13, day 32, Feb 30). Empty is valid (the slot is simply unset). Shared by
 *  the scheduled/deadline slots and the recurrence UNTIL date. */
function dateInvalid(date: string): boolean {
  const d = date.trim();
  if (!d) return false;
  if (!DATE_RE.test(d)) return true;
  const [y, m, day] = d.split('-').map(Number);
  const probe = new Date(y, m - 1, day);
  return (
    probe.getFullYear() !== y ||
    probe.getMonth() !== m - 1 ||
    probe.getDate() !== day
  );
}

/** True when a non-empty date/time slot is malformed — guards the bridge from a
 *  value the Rust serde / DB CHECK would reject, so the user gets the localized
 *  message instead of a raw bridge error. Like `toStored`, only judges the time
 *  when a date is present (an orphan time is dropped, not an error). */
function slotInvalid(date: string, time: string): boolean {
  const d = date.trim();
  const t = time.trim();
  if (d) {
    if (dateInvalid(d)) return true;
    if (t) {
      if (!TIME_RE.test(t)) return true;
      const [hh, mm] = t.split(':').map(Number);
      if (hh > 23 || mm > 59) return true;
    }
  }
  return false;
}

export default function TaskEditorModal({
  route,
  navigation,
}: RootStackScreenProps<'TaskEditor'>) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const {
    taskId: taskIdParam,
    listId,
    parentId,
    initialTitle,
    initialScheduledDate,
    prefillFrom,
    targetPinned,
    say: handedSay,
  } = route.params;
  const {
    taskLists,
    selectedTaskListIds,
    sectionsByList,
    loadSections,
    colorLabels,
    invalidateData,
  } = useTaskStore();
  const showHiddenTaskListTargets = useShowHiddenTaskListTargets();

  const [form, setForm] = useState<FormState>(() =>
    buildInitialState(null, listId, {
      title: initialTitle,
      scheduledDate: initialScheduledDate,
    }),
  );
  const [loaded, setLoaded] = useState<Task | null>(null);
  // The people the form held on each list it left, for the task this editor
  // holds: coming back to a list gives back whom it held there, saved or
  // not. Mirrors the desktop, whose list select changes the list at every
  // arrow step.
  const assigneesLeftOn = useRef(new Map<string, TaskUser[]>());
  // The task a save created whose staged subtasks did not all follow: it
  // stands, so the editor edits it from then on — its fields go out as an
  // update, and the next Save makes the drafts still left under it (273;
  // Toni, 2026-10-24). Creating it again would make two. Mirrors the desktop.
  const [createdTask, setCreatedTask] = useState<Task | null>(null);
  const taskId = taskIdParam ?? createdTask?.id;
  const [loading, setLoading] = useState(taskIdParam != null);
  // A save in flight: the header Save stays in reach after a press, so a
  // second press must not write the task twice; Cancel and the swipe wait for
  // it too, as in the event editor (decision 210).
  const [saving, setSaving] = useState(false);
  const savingRef = useRef(false);
  const [error, setError] = useState<string | null>(null);
  // The selected list's assignable member pool + the connected account's own id
  // ("me"), for the assignee picker. Both empty/null for local lists and
  // providers without sharing — the picker is then hidden (§9.7).
  // Where the read of the list's people stands: a failure is said, not an
  // empty list that hides the field (decision 130). Mirrors the desktop.
  const [pool, setPool] = useState<AssigneePool>({ status: 'ready', members: [] });
  const [poolRead, setPoolRead] = useState(0);
  // "Try again" unmounts the moment it is pressed. Focus goes to the field's
  // label, which stays while the people load, and the outcome is said.
  const assigneesLabelRef = useRef<TextInstance>(null);
  const poolRetried = useRef(false);
  const [currentUserId, setCurrentUserId] = useState<string | null>(null);
  // Create mode only: subtask titles staged on the form, written right after the
  // parent on Save (the parent has no id to reference yet). Edit mode manages
  // real subtasks live via SubtaskSection instead.
  const [draftSubtasks, setDraftSubtasks] = useState<string[]>([]);
  // What the editor says in place of the form once a save landed in part:
  // saving again would write twice what stands (273, 277).
  const { notice, showNotice } = useCloseOnlyNotice();
  const [newSubtaskTitle, setNewSubtaskTitle] = useState('');
  // Which priority system to draw: three levels (the default) or the
  // normal/important pair. Read once — it is a setting, not live data.
  const [priorityScale, setPriorityScale] = useState<PriorityScale>('three');
  useEffect(() => {
    let cancelled = false;
    void readTaskBehaviour().then((b) => {
      if (!cancelled) setPriorityScale(priorityScaleFor(b.twoLevelPriority));
    });
    return () => {
      cancelled = true;
    };
  }, []);
  // What "not important" means for the task in front of us: the value it had
  // while the switch was off. Turning it off again restores THAT rather than
  // writing `medium` over a provider's `low` — a rewrite nobody would see
  // here and everybody would see elsewhere.
  const lastNormalPriority = useRef<TaskPriority>('medium');
  // Re-seed on every task, because this screen is not always a fresh one.
  // Navigating to TaskEditor while TaskEditor is already the current route
  // updates its params instead of pushing, so the component — and this ref —
  // survives the switch. Without the re-seed, unticking "Wichtig" on the new
  // task would write the PREVIOUS task's priority onto it: invisible here,
  // permanent at the provider. Declared before the tracker below so that when
  // both fire in one commit, the live value wins.
  useEffect(() => {
    lastNormalPriority.current = normalPriority(loaded?.priority);
  }, [taskId, loaded]);
  useEffect(() => {
    if (!isImportantPriority(form.priority)) {
      lastNormalPriority.current = form.priority;
    }
  }, [form.priority]);
  // Per-task sound OVERRIDE (§14.4 item level) — a host-local `sound.item.{id}`
  // pref, NOT the inline Task.sound (which the reminder resolver ignores).
  // Edit-only: a new task has no id to key the pref on yet, so it inherits the
  // list/global default until re-edited (matches the desktop).
  const itemSound = useSoundPref(loaded ? `sound.item.${loaded.id}` : null);

  const titleRef = useRef<TextInputInstance | null>(null);
  // The list picker, where a No to "Ohne Uhrzeit speichern?" lands.
  const listButtonRef = useRef<ViewInstance | null>(null);
  const scheduledDateRef = useRef<ViewInstance | null>(null);
  const deadlineDateRef = useRef<ViewInstance | null>(null);

  // Header title (announced on present) reflects the mode.
  const headerTitle = taskId == null ? t('mobile.newTaskLabel') : t('mobile.editTaskLabel');
  useEffect(() => {
    navigation.setOptions({ title: headerTitle });
  }, [navigation, headerTitle]);
  // A Cancel button as the first header element so the user can back out
  // without swiping to the bottom of the form; Close while a notice is up.
  const closeNotice = useCallback(() => navigation.goBack(), [navigation]);
  useCancelHeader(navigation, 'mobile.cancel', {
    close: notice != null ? closeNotice : undefined,
    writing: saving,
  });

  // Every dismissal (Save, Cancel, header back, swipe) bumps the data version so
  // the list refetches — the desktop DialogState.close() behaviour.
  useEffect(() => {
    return () => invalidateData();
  }, [invalidateData]);

  // Edit mode: load the task and prefill. Create mode starts blank, and a task
  // it created is already loaded: read again, it would reset what was typed.
  /** Why the task did not load, to say once the title has the focus. */
  const pendingLoadSay = useRef<string | null>(null);
  /** What the opener handed over to say then (`say`), once. */
  const pendingHandedSay = useRef<string | null>(handedSay ?? null);
  useEffect(() => {
    if (taskIdParam == null) return;
    let cancelled = false;
    void (async () => {
      try {
        const task = await getTaskById(taskIdParam, listId);
        if (cancelled) return;
        if (task == null) {
          setError(t('mobile.taskMissing'));
          pendingLoadSay.current = t('mobile.taskMissing');
          return;
        }
        setLoaded(task);
        assigneesLeftOn.current.clear();
        setForm(buildInitialState(task, listId));
      } catch (err) {
        if (cancelled) return;
        const message = readErrorMessage(err, t);
        setError(message);
        pendingLoadSay.current = message;
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [taskIdParam, listId, t]);

  // Move SR focus into the title field once content is ready (a modal must
  // drive focus explicitly or TalkBack lingers on the trigger row).
  useEffect(() => {
    if (loading) return;
    const tag = findNodeHandle(titleRef.current);
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    // A failed load, said behind the title's read-out: said before it, the
    // focus move cut it off. TalkBack hears the error line's live region.
    const say = pendingLoadSay.current;
    pendingLoadSay.current = null;
    // What the opener handed over comes first, on both platforms: no line
    // carries it. Only an editor of an existing task is handed one.
    const handed = pendingHandedSay.current;
    pendingHandedSay.current = null;
    if (handed != null) {
      // Said once: a navigation state saved with it and restored on the next
      // launch must not say it again.
      navigation.setParams({ say: undefined });
      return sayAfterFocusMoveEverywhere(
        say != null && Platform.OS === 'ios' ? `${handed} ${say}` : handed,
      );
    }
    if (say != null) return sayAfterFocusMove(say);
    // New task: also open the keyboard on the title so the user can start
    // typing immediately (the desktop autofocuses the title). Keyed on the
    // route's task: turning into the edit of a task it created must not pull
    // focus away from what the editor says about it.
    if (taskIdParam == null) titleRef.current?.focus();
  }, [loading, taskIdParam, navigation]);

  // Make sure the selected list's sections are loaded so the section picker can
  // offer them (lazy + sticky in the store).
  useEffect(() => {
    if (form.listId && !(form.listId in sectionsByList)) {
      void loadSections(form.listId);
    }
  }, [form.listId, sectionsByList, loadSections]);

  // Load the selected list's assignable member pool + "me" for the assignee
  // picker. Both come back empty/null for local lists + providers without
  // sharing, whose lists hold no assignees, so this runs for any list; a stale
  // in-flight result from a previous list is ignored. The two are read apart,
  // as on the desktop: "me" failing used to take the pool down with it.
  useEffect(() => {
    const list = form.listId;
    if (!list) {
      setPool({ status: 'ready', members: [] });
      setCurrentUserId(null);
      return;
    }
    let cancelled = false;
    setPool({ status: 'loading' });
    void taskListMembers(list)
      .then((members) => {
        if (!cancelled) setPool({ status: 'ready', members });
      })
      .catch((error: unknown) => {
        if (!cancelled) setPool({ status: 'failed', error });
      });
    void currentUserForOpened(list)
      .then((me) => {
        if (!cancelled) setCurrentUserId(me?.id ?? null);
      })
      .catch(() => {
        if (!cancelled) setCurrentUserId(null);
      });
    return () => {
      cancelled = true;
    };
  }, [form.listId, poolRead]);

  // A subtask whose delete failed is watched for a moment (SubtaskSection);
  // every act of the person's elsewhere in the editor ends that, as on the
  // task list, so a row that goes then takes no focus from where they are.
  const endSubtaskWatch = useRef<(() => void) | null>(null);
  const acted = useCallback(() => endSubtaskWatch.current?.(), []);
  useEffect(() => navigation.addListener('blur', acted), [navigation, acted]);

  const update = useCallback(
    <K extends keyof FormState>(key: K, value: FormState[K]) => {
      acted();
      setForm((f) => ({ ...f, [key]: value }));
    },
    [acted],
  );

  // Stable, because the title field is memoised against the renders the
  // suggestion search causes — a fresh closure here would let every arriving
  // result reach the input again (see `TitleField`).
  const changeTitle = useCallback(
    (v: string) => update('title', v),
    [update],
  );

  // Whether the user has manually picked a status this session. When they
  // haven't, the form's status FOLLOWS a subtask cascade (see syncParent) so
  // ticking a child to completion and then saving the parent doesn't revert the
  // derived status; once they pick a status explicitly, their choice is honoured.
  const statusTouched = useRef(false);
  const changeStatus = useCallback(
    (value: TaskStatus) => {
      acted();
      statusTouched.current = true;
      setForm((f) => ({ ...f, status: value }));
    },
    [acted],
  );

  // Adopt a subtask-cascade-updated parent: `loaded` (the persisted truth) takes
  // the new status + completion stamp so Save's `...loaded` spread round-trips
  // them; the form's status follows only when the user hasn't diverged. Stable
  // (functional updates + a ref) so SubtaskSection's reload can't loop on it.
  const syncParent = useCallback((parent: Task) => {
    setLoaded((prev) =>
      prev == null ||
      (prev.status === parent.status && prev.completed_at === parent.completed_at)
        ? prev
        : { ...prev, status: parent.status, completed_at: parent.completed_at },
    );
    if (!statusTouched.current) {
      setForm((f) => (f.status === parent.status ? f : { ...f, status: parent.status }));
    }
  }, []);

  const changeList = useCallback(
    (nextListId: string) => {
      acted();
      setForm((f) => {
        const secs = sectionsByList[nextListId] ?? [];
        const keep = secs.some((s) => s.id === f.sectionId);
        // A different list means a different member pool, so drop the assignees
        // (the new list's picker re-offers from its own pool). The map write is
        // the same on a repeated call of this updater, so it may run twice.
        assigneesLeftOn.current.set(f.listId, f.assignees);
        return {
          ...f,
          listId: nextListId,
          sectionId: keep ? f.sectionId : '',
          assignees: assigneesLeftOn.current.get(nextListId) ?? [],
        };
      });
      if (!(nextListId in sectionsByList)) void loadSections(nextListId);
    },
    [acted, sectionsByList, loadSections],
  );

  const clearSlot = useCallback(
    (which: 'scheduled' | 'deadline') => {
      acted();
      setForm((f) =>
        which === 'scheduled'
          ? { ...f, scheduledDate: '', scheduledTime: '', scheduledEndTime: '' }
          : // Drop the per-task reminder override alongside the deadline — it
            // is meaningless without a deadline (mirrors deadlineTime).
            { ...f, deadlineDate: '', deadlineTime: '', deadlineReminderDays: null },
      );
      AccessibilityInfo.announceForAccessibility(
        t(`dialogs.task.fields.${which}.cleared`),
      );
      const ref = which === 'scheduled' ? scheduledDateRef : deadlineDateRef;
      const tag = findNodeHandle(ref.current);
      if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    },
    [acted, t],
  );

  // Offer only lists the user can write to AND still checks in the Lists
  // catalog (shared `selectableTaskLists`, mirroring the event editor's
  // calendar picker): a read-only list rejects writes, a deselected list is a
  // confusing target. The task's own list is kept via `currentId` so editing a
  // task on such a list still shows its real home.
  const listOptions = useMemo(
    () =>
      selectableTaskLists(taskLists, {
        selectedIds: selectedTaskListIds,
        currentId: form.listId,
        includeHidden: showHiddenTaskListTargets,
      }).map((l) => ({ value: l.id, label: l.name })),
    [taskLists, selectedTaskListIds, form.listId, showHiddenTaskListTargets],
  );
  /**
   * Earlier tasks with this name, offered while a NEW one is typed.
   *
   * Only while creating: opening an existing task and touching its title must
   * not offer to overwrite it with an older version of itself.
   */
  const titleMatches = useTitleSuggestions(form.title, 'tasks', taskId == null);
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
  /** Said under the list picker when an accepted offer's list could not be
   *  used — the same note the desktop shows (decision 161). */
  const [prefillNote, setPrefillNote] = useState<string | null>(null);
  /**
   * Fill the editor from an earlier task.
   *
   * Split out from the suggestion list because the QUICK-ADD hands one in too:
   * picking an offer there opens this screen already filled, instead of
   * filling a one-line capture form the user then has to expand anyway.
   */
  const applyTaskPrefill = useCallback(
    (source: Task, opts: { keepList?: boolean } = {}): string | null => {
      const fill = taskPrefillFrom(source);
      // Where it goes: the offer's list, unless it is a subtask (glued to its
      // parent's list), the caller pinned one, or that list takes no new
      // tasks — which is then said, as for appointments (decision 161).
      const target = prefillTarget(
        fill.list_id,
        taskLists,
        parentId != null || opts.keepList === true,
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
          colorLabel: fill.color_label ?? '',
          reminders: fill.reminders as Reminder[],
          recurrence: fromBackend(fill.recurrence),
          deadlineReminderDays: fill.deadline_reminder_days,
          // The DAYS stay exactly as they were: what makes this a new task is
          // when it is due, and that came from wherever the editor was opened.
          // The list travels, though — a task called this belongs where the last
          // one did, unless it is a subtask glued to its parent's list.
          // …unless it is a subtask, glued to its parent's list, or the caller
          // pinned one: the quick-add does that when its picker was left on
          // something other than the default it showed (decision 160). A list
          // that takes no new tasks stays behind too, and that is said.
          listId,
        };
      });
      const kept = taskLists.find((l) => l.id === form.listId)?.name;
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
      setPrefillNote(note);
      return note;
    },
    [parentId, taskLists, form.listId, t],
  );

  const acceptTitleSuggestion = useCallback(
    (key: string) => {
      // By list AND id: two task servers count from the same 1.
      const source = findOffer(titleMatches, key, (task) => task.list_id);
      return source ? applyTaskPrefill(source) : null;
    },
    [titleMatches, applyTaskPrefill],
  );

  // A prefill handed in by the quick-add. Once, after the form has its initial
  // state: the day and the list picked over there are already in it, and the
  // prefill leaves the day alone.
  const prefillApplied = useRef(false);
  useEffect(() => {
    if (taskId != null || !prefillFrom || prefillApplied.current || loading) return;
    // No catalog yet: every list would read as unknown, and the latch would
    // keep that refusal. `applyTaskPrefill` changes with the lists.
    if (taskLists.length === 0) return;
    prefillApplied.current = true;
    const note = applyTaskPrefill(prefillFrom, { keepList: targetPinned === true });
    // Queued behind the title field VoiceOver has just been moved to, and
    // behind the quick-add's "filled in", which the phone queues too.
    if (note) {
      AccessibilityInfo.announceForAccessibilityWithOptions(note, { queue: true });
    }
  }, [taskId, prefillFrom, loading, taskLists.length, targetPinned, applyTaskPrefill]);

  const sectionOptions = useMemo(
    () => [
      { value: '', label: t('dialogs.task.noSection') },
      ...(sectionsByList[form.listId] ?? []).map((s) => ({
        value: s.id,
        label: s.name,
      })),
    ],
    [sectionsByList, form.listId, t],
  );
  // Gate affordances on the selected list's adapter capabilities so we never
  // offer a control whose value the backend would silently drop on save (e.g.
  // recurrence on a backend without task recurrence, sections on a flat one).
  // Absent caps default permissive (cal-core-native) — matches the prior
  // always-show behaviour; the Host now stamps real caps on every list.
  const caps = useMemo(
    () => taskLists.find((l) => l.id === form.listId)?.task_capabilities,
    [taskLists, form.listId],
  );
  const canRecur = caps?.task_recurrence ?? true;
  // Google Tasks and Exchange keep whole days: the write is
  // accepted, the server drops the time, and the next refresh returns a task
  // with no time and no error. Do not offer what cannot survive the trip.
  const canSetTime = caps?.task_time_of_day ?? true;
  // The block's end. Only the local store, CalDAV, Vikunja and Todoist keep
  // one, and it is meaningless without a start.
  const canSetSpan = (caps?.task_span ?? false) && canSetTime;
  // How many people the target list's source can hold on one task. Gates the
  // picker entirely (`none`) and, above that, whether it offers more than one
  // — asking for a second assignee a source cannot keep loses it silently.
  const assignmentMode = taskAssignmentMode(
    taskLists.find((l) => l.id === form.listId),
  );
  // What the "Assigned to" field shows: hidden only where the list cannot
  // hold assignees at all (decision 130).
  const assignees = assigneeField(assignmentMode, pool);
  useEffect(() => {
    if (!poolRetried.current || pool.status === 'loading') return;
    poolRetried.current = false;
    // Queued, so the label's own speech does not cut it off.
    AccessibilityInfo.announceForAccessibilityWithOptions(
      pool.status === 'failed'
        ? assigneePoolErrorMessage(pool.error, t)
        : pool.members.length === 0
          ? t('dialogs.task.assignees.empty')
          : t('dialogs.task.assignees.loaded'),
      { queue: true },
    );
    // People arrived: the state that held the cursor is gone, and the
    // picker's label takes it, as the desktop moves focus to the picker.
    if (pool.status === 'ready' && pool.members.length > 0) {
      requestAnimationFrame(() => {
        const tag = findNodeHandle(assigneesLabelRef.current);
        if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
      });
    }
  }, [pool, t]);
  // A list that holds ONE assignee has to trim the form, not just the
  // picker: the form would otherwise still carry both, the save would
  // send both, and the adapter would drop one without saying so.
  useEffect(() => {
    if (assignmentMode !== 'single') return;
    setForm((prev) => {
      const trimmed = clampAssignees(assignmentMode, prev.assignees);
      return trimmed.length === prev.assignees.length
        ? prev
        : { ...prev, assignees: trimmed };
    });
  }, [assignmentMode]);
  // Which repeat SHAPES the source can keep, from the same capabilities block
  // as everything else above. It used to read a `recurrence_capabilities` field
  // the Host stamped from the plugin's TOP-LEVEL `recurrence` — which describes
  // calendar EVENT recurrence, not task recurrence, and which the desktop never
  // sent at all. Vikunja declares only `tasks.recurrence`, so this fell back to
  // full RFC 5545 and offered weekday pickers, day-of-month, count and until
  // for a source that keeps none of them: the save reported success and the
  // server dropped the value.
  const recurrenceCaps = caps?.recurrence;
  // `?? false`, matching `plugin_core`'s `#[serde(default)] pub sections: bool`
  // and this app's own `taskBehaviour.ts:425`. It read `?? true`, so an absent
  // capability block made the editor offer sections while every other reader
  // said the list has none — the two halves of one screen disagreeing about
  // the same list.
  const canSection = caps?.sections ?? false;
  // Colour binds to a LOCAL task on its own row; on an external task it would be
  // a host-local override (a later increment), so only offer it for local lists.
  const isLocalList = useMemo(
    () => taskLists.find((l) => l.id === form.listId)?.account_id === 'local',
    [taskLists, form.listId],
  );
  // The loaded task's OWN list (its children live there) — for the live subtask
  // editor's `supports_in_progress` + per-list cascade resolution.
  const loadedList = useMemo(
    () => (loaded ? taskLists.find((l) => l.id === loaded.list_id) : undefined),
    [loaded, taskLists],
  );
  // Subtasks are offered wherever the list's adapter supports them — the
  // desktop TaskDialog's capability gate (absent capabilities default to the
  // cal-core-native subtasks: true; EWS declares false; Vikunja links them
  // via task relations). Edit mode keys off the LOADED task's list (where
  // its children actually live) so an unsaved list-picker change doesn't hide
  // the live manager; create mode stages drafts against the form's chosen list
  // (but not when creating a subtask — no nested-draft staging).
  const showSubtaskEditor =
    taskId != null &&
    loaded != null &&
    (loadedList?.task_capabilities?.subtasks ?? true);
  // The drafts a created task's subtasks left stay in its edit, without an
  // input of their own: the edit's subtask manager adds directly.
  const showDraftSubtasks =
    parentId == null &&
    (taskId == null ? (caps?.subtasks ?? true) : draftSubtasks.length > 0);

  const addDraftSubtask = useCallback(() => {
    const trimmed = newSubtaskTitle.trim();
    if (!trimmed) return;
    setDraftSubtasks((d) => [...d, trimmed]);
    setNewSubtaskTitle('');
    AccessibilityInfo.announceForAccessibility(
      t('dialogs.task.subtasks.added', { title: trimmed }),
    );
  }, [newSubtaskTitle, t]);

  const removeDraftSubtask = useCallback(
    (index: number) => {
      const removed = draftSubtasks[index];
      setDraftSubtasks((d) => d.filter((_, j) => j !== index));
      if (removed) {
        AccessibilityInfo.announceForAccessibility(
          t('dialogs.task.deleted', { title: removed }),
        );
      }
    },
    [draftSubtasks, t],
  );
  const statusOptions = useMemo(
    () => [
      { value: 'open' as const, label: t('dialogs.task.status.open') },
      { value: 'in_progress' as const, label: t('dialogs.task.status.inProgress') },
      { value: 'completed' as const, label: t('dialogs.task.status.completed') },
      { value: 'cancelled' as const, label: t('dialogs.task.status.cancelled') },
    ],
    [t],
  );
  const priorityOptions = useMemo(
    () => [
      { value: 'low' as const, label: t('dialogs.task.priority.low') },
      { value: 'medium' as const, label: t('dialogs.task.priority.medium') },
      { value: 'high' as const, label: t('dialogs.task.priority.high') },
    ],
    [t],
  );
  const effortOptions = useMemo(
    () => [
      { value: 'small' as const, label: t('dialogs.task.effort.small') },
      { value: 'medium' as const, label: t('dialogs.task.effort.medium') },
      { value: 'large' as const, label: t('dialogs.task.effort.large') },
    ],
    [t],
  );
  // "Default (global)" plus the day presets. Modelled as a picker (not a
  // segmented control) — seven options is too many for a segment row, and each
  // radio is its own focus stop for a screen-reader user.
  const deadlineReminderOptions = useMemo(() => {
    // The day presets, plus the current value spliced in (sorted) when it's a
    // non-null override that isn't a preset — e.g. a `10` synced from another
    // device. Without this the picker announces NOTHING selected for such a
    // value, even though it saves back intact.
    const set = new Set<number>(DEADLINE_REMINDER_PRESETS);
    if (form.deadlineReminderDays != null) {
      set.add(form.deadlineReminderDays);
    }
    const days = [...set].sort((a, b) => a - b);
    return [
      {
        value: DEADLINE_REMINDER_DEFAULT,
        label: t('dialogs.task.fields.deadlineReminder.default'),
      },
      ...days.map((d) => ({
        value: d,
        label: t('dialogs.task.fields.deadlineReminder.option', {
          count: d,
        }),
      })),
    ];
  }, [t, form.deadlineReminderDays]);

  // A subtask must stay in its parent's list (the bridge has no list-move hint)
  // — both when editing an existing subtask and when creating a new one.
  const listLocked = loaded?.parent_id != null || parentId != null;
  const blocked = taskId != null && loaded == null;

  const completedLine = useMemo(() => {
    if (form.status !== 'completed' || !loaded?.completed_at) return null;
    const fmt = new Intl.DateTimeFormat(i18n.language, {
      dateStyle: 'long',
      timeStyle: 'short',
    });
    return t('dialogs.task.fields.completedAt', {
      date: fmt.format(new Date(loaded.completed_at)),
    });
  }, [form.status, loaded, i18n.language, t]);

  const save = useCallback(async (withoutTimes = false) => {
    acted();
    const title = form.title.trim();
    if (!title) {
      setError(t('dialogs.task.titleRequired'));
      AccessibilityInfo.announceForAccessibility(t('dialogs.task.titleRequired'));
      return;
    }
    if (!form.listId) {
      setError(t('dialogs.task.listRequired'));
      AccessibilityInfo.announceForAccessibility(t('dialogs.task.listRequired'));
      return;
    }
    // Don't silently drop staged subtasks: switching the (create-mode) list
    // to one that can't hold them hides the draft section but keeps the
    // drafts — block the save so the user removes them or picks another
    // list, rather than creating flat loose tasks (desktop TaskDialog parity).
    // Also in the edit of a task this editor created, whose drafts are still
    // staged: made on such a list, they would be loose tasks.
    if (draftSubtasks.length > 0 && !(caps?.subtasks ?? true)) {
      setError(t('dialogs.task.subtasks.listNoSubtasks'));
      AccessibilityInfo.announceForAccessibility(
        t('dialogs.task.subtasks.listNoSubtasks'),
      );
      return;
    }
    if (
      slotInvalid(form.scheduledDate, form.scheduledTime) ||
      slotInvalid(form.deadlineDate, form.deadlineTime) ||
      // The recurrence UNTIL date is free-text too; a malformed one would fail
      // serde at the bridge (RecurrenceEnd::OnDate is a NaiveDate). Skipped when
      // the list can't store recurrence (the rule is dropped on save anyway).
      (canRecur &&
        form.recurrence.freq !== 'NONE' &&
        form.recurrence.endMode === 'UNTIL' &&
        dateInvalid(form.recurrence.until))
    ) {
      setError(t('mobile.invalidDateTime'));
      AccessibilityInfo.announceForAccessibility(t('mobile.invalidDateTime'));
      return;
    }
    // Saving a time into a list that keeps whole days loses it: asked first
    // in a native alert (Toni, 2026-11-30: "Uhrzeit der Aufgabe"). The answer
    // saves without it. Mirrors the desktop.
    if (!withoutTimes) {
      // A list change takes the subtasks along, and their times with them
      // (review round 2): read the family the save moves, as it will.
      const movesFamily =
        !canSetTime &&
        loaded != null &&
        loaded.parent_id == null &&
        parentId == null &&
        form.listId !== loaded.list_id;
      let moved: Task[] = [];
      if (movesFamily) {
        try {
          moved = collectDescendants(loaded.id, await getTasks(loaded.list_id));
        } catch {
          // Unread, the save reads it again; the question names the task.
          moved = [];
        }
      }
      const ask = taskTimeLossQuestion(
        {
          storable: canSetTime,
          listName: taskLists.find((l) => l.id === form.listId)?.name ?? '',
          task: {
            scheduled_date: form.scheduledDate,
            scheduled_time: form.scheduledTime,
            deadline_date: form.deadlineDate,
            deadline_time: form.deadlineTime,
          },
          moved,
        },
        t,
      );
      if (ask) {
        // What an earlier press said no longer stands (review round 4).
        setError(null);
        const yes = await askNative(ask, t('dialogs.confirm.cancel'));
        if (yes) await save(true);
        else {
          // No: the time controls are hidden in such a list, and the way to
          // keep the time is another list (as the desktop lands there).
          requestAnimationFrame(() => {
            const tag = findNodeHandle(listButtonRef.current);
            if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
          });
        }
        return;
      }
    }
    // Without its time, as the user answered: written as none rather than
    // left for the server to drop, so the store and the caches agree.
    const sched = withoutTimes
      ? toStored(form.scheduledDate, '')
      : toStored(form.scheduledDate, form.scheduledTime);
    // A block that ends before it starts is not one; the store drops it too,
    // but agreeing here keeps the editor and the row saying the same thing.
    const schedEnd =
      sched.time && form.scheduledEndTime > form.scheduledTime
        ? `${form.scheduledEndTime}:00`
        : null;
    const dead = withoutTimes
      ? toStored(form.deadlineDate, '')
      : toStored(form.deadlineDate, form.deadlineTime);
    const description = form.description.trim() || null;
    setError(null);
    // The staged subtasks not made yet, as the save goes: what a leftover
    // names as never created. Drafts exist only for a task this editor
    // creates, or created.
    let unmade: string[] = [...draftSubtasks];
    // The new task stands, or the staged subtasks of the task this editor
    // created do: whatever fails after them, saving again would make them
    // twice (review rounds 15 and 17 of #128). Said as added or as saved.
    let made: 'added' | 'saved' | null = null;
    // What the family's status writes did not take, after a root whose save
    // stood in part with its status: said after the root's sentence.
    let familyFailed = '';
    // The parents that followed a subtask of this save: some may wait.
    let above: Task[] = [];
    // The rows a list change moved, for a failure after them to say what
    // they need said (an original kept, a copy short of a part); and the
    // subtasks still to go, named when it stops before every one went.
    // Mirrors the desktop.
    const movedSoFar: Task[] = [];
    // What of the family a status change wrote: some of it may wait, also
    // where the rest failed.
    const familySaved: Task[] = [];
    let subtasksLeft: Task[] = [];
    // Whether the subtasks were to take a new status after the move: a stop
    // before that says so. Mirrors the desktop.
    let statusLeft = false;
    // The staged subtasks, made under `parent` once it stands (they default
    // to open/medium and inherit its section, matching the edit-mode add),
    // then the parent's derived status recomputed. A parent in a terminal
    // state passes it down (cascade-down semantics) — otherwise the
    // recompute would derive a completed parent right back to open from its
    // open children. One that fails leaves the editor on the parent, as its
    // edit, with the drafts not yet made (273); a subtask that stands without
    // a step of its own is made. `true` when all were made.
    // `said`: what a list change that came before says first, as on the
    // desktop.
    const makeDrafts = async (
      parent: Task,
      said: string | null = null,
      // The save's reader of me, so its ancestor recompute asks a list once.
      myPerson?: CurrentUserRead,
    ): Promise<boolean> => {
      const first = (sentence: string) => (said ? `${said} ${sentence}` : sentence);
      const draftStatus =
        parent.status === 'completed' || parent.status === 'cancelled'
          ? parent.status
          : 'open';
      const left = [...draftSubtasks];
      unmade = left;
      while (left.length > 0) {
        try {
          await createTask({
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
          // A draft that stands without a step of its own is made, and is
          // named by itself: the drafts after it were not sent. So is one
          // that may stand. Mirrors the desktop.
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
          // The editor edits what stands from here: the form takes the task
          // as it was stored, with what its create derived (a day pinned on
          // start). Mirrors the desktop.
          setForm(buildInitialState(parent, listId));
          setCreatedTask(parent);
          setLoaded(parent);
          setDraftSubtasks(left);
          const titles = joinNames(
            left.map((name) => t('actions.quotedTitle', { title: name })),
            t,
          );
          const message = mayStand
            ? t('dialogs.task.subtasks.draftMayStandThenRest', {
                title: parent.title,
                draft,
                reason,
                count: left.length,
                titles,
              })
            : partly != null
              ? // A draft made in part says why, as on the desktop.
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
          AccessibilityInfo.announceForAccessibility(first(message));
          return false;
        }
        left.shift();
      }
      if (made == null) made = 'saved';
      above = await writeAfterLanded('cascade', async () =>
        recomputeAncestors(parent.id, await getTasks(parent.list_id), myPerson),
      );
      return true;
    };
    try {
      if (taskId == null) {
        const created = await createTask({
          list_id: form.listId,
          title,
          description,
          status: form.status,
          priority: form.priority,
          effort: form.effort,
          scheduled_date: sched.date,
          scheduled_time: sched.time,
          scheduled_end_time: schedEnd,
          deadline_date: dead.date,
          deadline_time: dead.time,
          // Per-task reminder override only rides along with a real deadline;
          // a deadline-less task always falls back to the global countdown.
          deadline_reminder_days: dead.date ? form.deadlineReminderDays : null,
          recurrence: canRecur ? toBackend(form.recurrence) : null,
          parent_id: parentId ?? null,
          section_id: canSection ? form.sectionId || null : null,
          color_label: isLocalList ? form.colorLabel || null : null,
          reminders: form.reminders,
          // Rides through to a sharing-capable external adapter; the local store
          // ignores it (the picker is hidden for local lists, so it's empty there).
          assignees: form.assignees,
          sound: null,
        });
        made = 'added';
        // Write any staged draft subtasks under the freshly-created parent (they
        // default to open/medium and inherit the parent's section, matching the
        // edit-mode add), then recompute the new parent's derived status. The
        // capability re-check backs up the save-time block above. A parent
        // CREATED in a terminal state passes it down (cascade-down semantics)
        // — otherwise the recompute below would derive the fresh completed
        // parent right back to open from its open children.
        // Remember the chosen list so the next quick-add / new-task defaults to
        // it (a top-level create; a subtask's list is locked to its parent's).
        if (parentId == null) await writeLastUsedTaskList(created.list_id);
        if (
          draftSubtasks.length > 0 &&
          (caps?.subtasks ?? true) &&
          !(await makeDrafts(created))
        ) {
          return;
        }
        // Adding a subtask can change the parent's derived status (e.g. an open
        // child re-opens a completed parent). Recompute ancestors against the
        // owning list's post-create snapshot, honouring the coupling knob.
        if (parentId != null) {
          above = await writeAfterLanded('cascade', async () =>
            recomputeAncestors(parentId, await getTasks(created.list_id)),
          );
        }
        AccessibilityInfo.announceForAccessibility(
          await withWaiting(t('mobile.added', { title }), above, t, { many: true }),
        );
      } else if (loaded != null) {
        // A status change, or a (non-subtask) list change, must cascade to the
        // family — capture the list's pre-edit task set before writing the root.
        const listChanged =
          loaded.parent_id == null &&
          parentId == null &&
          form.listId !== loaded.list_id;
        const statusChanged = form.status !== loaded.status;
        const familyTasks =
          listChanged || statusChanged ? await getTasks(loaded.list_id) : [];
        // Only a status the subtasks take is one a stop can leave behind
        // (review round 2): the writes this editor's cascade would make, as
        // the desktop counts its own.
        statusLeft =
          listChanged &&
          statusChanged &&
          (await editorStatusFollows(
            loaded.id,
            form.status,
            form.listId,
            taskLists.find((l) => l.id === form.listId),
            familyTasks.map((row) =>
              row.id === loaded.id ? { ...row, status: form.status } : row,
            ),
          ));
        // Editor self-assign (shared lists): a status change here applies the
        // check-off rule to the ROOT too — assign me on →in_progress/→completed
        // of an unassigned task, drop only me on →open. Gated on a real status
        // change; the family (children) self-assign via cascadeEditorStatus below,
        // with the same reader of me, so the save asks each list once.
        const myPerson = oncePerPress(currentUserForPress);
        let rootAssignees = form.assignees;
        if (statusChanged) {
          const behaviour = await readTaskBehaviour();
          const me = behaviour.autoSelfAssign
            ? await myPerson(form.listId)
            : null;
          rootAssignees =
            selfAssignOnStatusChange(
              form.status,
              form.assignees,
              me,
              behaviour.autoSelfAssign,
            ) ?? form.assignees;
        }
        // Spread ...loaded so store-managed fields (series_id, resurface_date,
        // etag, created_at) AND the not-yet-editable ones (per-task sound)
        // round-trip untouched; the edited fields below (incl. assignees) win.
        // Pass loaded.list_id as the previous list so a list-picker change is
        // detected as a cross-list move (create-on-target + delete-from-source)
        // rather than an in-place PATCH at the wrong resource (412/404 external).
        const root = (): Promise<Task> =>
          updateTask(
          {
            ...loaded,
            title,
            list_id: form.listId,
            // The picker's value: a list change offers the new list's
            // sections, so on a move it is one of the target's or none (Toni,
            // 2026-12-16); a list with no sections drops it.
            section_id: canSection ? form.sectionId || null : null,
            status: form.status,
            priority: form.priority,
            effort: form.effort,
            scheduled_date: sched.date,
            scheduled_time: sched.time,
          scheduled_end_time: schedEnd,
            deadline_date: dead.date,
            deadline_time: dead.time,
            // Per-task reminder override only rides along with a real deadline;
            // a deadline-less task always falls back to the global countdown.
            deadline_reminder_days: dead.date ? form.deadlineReminderDays : null,
            recurrence: canRecur ? toBackend(form.recurrence) : null,
            reminders: form.reminders,
            assignees: rootAssignees,
            description,
            // Local task: the picker drives the colour; external: leave the
            // (override-stamped) value untouched (external colour = later).
            color_label: isLocalList
              ? form.colorLabel || null
              : loaded.color_label,
            completed_at:
              form.status === 'completed'
                ? (loaded.completed_at ?? new Date().toISOString())
                : null,
          },
          {
            before: loaded,
            previousListId: loaded.list_id,
            // Neither a move nor what other writes build on can wait (F10).
            mayWait: form.listId === loaded.list_id && draftSubtasks.length === 0,
          },
        );
        let saved: Task;
        try {
          saved = await root();
        } catch (err) {
          // Its save stood in part with the status — a later step of it
          // (Vikunja's assignees, Google's move) was turned away: the
          // family still follows, as on a check-off; saving again could not,
          // the status being set (review round 17 of #128). Mirrors the
          // desktop.
          if (statusChanged && writeStatusLanded(err)) {
            // As on the desktop (`familyNotAllSentence`).
            let failures: unknown[];
            try {
              failures = await followEditorStatus(
                loaded.id,
                form.status,
                loaded.list_id,
                taskLists.find((l) => l.id === loaded.list_id),
                familyTasks.map((row) =>
                  row.id === loaded.id ? { ...row, status: form.status } : row,
                ),
                familySaved,
                myPerson,
              );
            } catch (planErr) {
              failures = [planErr];
            }
            const family = familyNotAllSentence(failures, t);
            if (family) familyFailed = ` ${family}`;
          }
          throw err;
        }
        // Mirror the desktop TaskDialog: a parent's list change drags its whole
        // family along, and a status change made via the editor cascades through
        // the family (the root was just written above with its full field set).
        // The rows a list change moved: one whose original the provider was
        // too busy to delete says so (decision 277).
        const movedRows = movedSoFar;
        movedRows.push(saved);
        // The same by the id the cascade below is planned under: it writes
        // each as the move returned it, a new id on an external list (review
        // round 20 of #128). Mirrors the desktop.
        const movedById = new Map<string, Task>();
        if (listChanged) {
          // Each subtask goes under its parent's new id, as on the desktop;
          // parents come before their subtasks here.
          const newIds = new Map([[loaded.id, saved.id]]);
          const descendants = collectDescendants(loaded.id, familyTasks);
          subtasksLeft = descendants;
          for (const child of descendants) {
            // The task itself was saved: a later write's failure never reads
            // as "nothing was changed" (decision 277). Mirrors the desktop.
            const row = await writeAfterLanded('subtasks', () =>
              // Without its time too, as the user answered for the family.
              updateTask(
                {
                  ...child,
                  list_id: form.listId,
                  parent_id:
                    (child.parent_id && newIds.get(child.parent_id)) ?? child.parent_id,
                  // Filed with its parent, as on the desktop.
                  section_id: canSection ? form.sectionId || null : null,
                  assignees: assigneesAfterMove(child, form.listId),
                  ...(withoutTimes ? WITHOUT_TIMES : {}),
                },
                { before: child, previousListId: child.list_id },
              ),
            );
            movedRows.push(row);
            movedById.set(child.id, row);
            newIds.set(child.id, row.id);
            subtasksLeft = subtasksLeft.slice(1);
          }
          subtasksLeft = [];
        }
        let family: Task[] = [];
        if (statusChanged) {
          const moved = new Set(
            listChanged
              ? collectDescendants(loaded.id, familyTasks).map((c) => c.id)
              : [],
          );
          // The cascade snapshot reflects the post-edit family (root's new
          // status + new list, moved descendants' new list) so its writes never
          // revert the list move.
          const cascadeSnapshot = familyTasks.map((row) =>
            row.id === loaded.id
              ? { ...row, status: form.status, list_id: form.listId }
              : moved.has(row.id)
                ? { ...row, list_id: form.listId }
                : row,
          );
          family = await writeAfterLanded('cascade', () =>
            cascadeEditorStatus(
              loaded.id,
              form.status,
              form.listId,
              taskLists.find((l) => l.id === form.listId),
              cascadeSnapshot,
              movedById,
              myPerson,
              familySaved,
            ),
          );
        }
        const kept = listChanged
          ? movedSentence(
              movedRows,
              (id) => taskLists.find((l) => l.id === id)?.name,
              t,
            )
          : null;
        // A task this editor created whose subtasks did not all follow: the
        // drafts left are made under it now, and a draft that fails says the
        // move's sentence first.
        if (draftSubtasks.length > 0 && !(await makeDrafts(saved, kept, myPerson))) return;
        if (kept != null) {
          showNotice(kept);
          return;
        }
        AccessibilityInfo.announceForAccessibility(
          await withWaiting(t('mobile.saved', { title }), [saved, ...family, ...above], t),
        );
      } else {
        return;
      }
      navigation.goBack();
    } catch (err) {
      // Something stands that saving again would write twice: a task saved
      // without one of its follow-up steps (273). Said in place of the form,
      // which only closes. A new task's staged subtasks were never made, and
      // are named so nothing goes unsaid.
      // A list change that failed after its task moved says first what the
      // rows that came back need said, as on the desktop; one stopped at a
      // subtask by a busy provider says busy once.
      const failure = moveStoppedSentence(
        movedSoFar,
        err,
        writeErrorMessage(err, t),
        (id) => taskLists.find((l) => l.id === id)?.name,
        t,
        stoppedFamily(subtasksLeft, loaded?.id ?? '', statusLeft),
      );
      if (eventWriteLeftover(err)) {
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
                  unmade.map((name) => t('actions.quotedTitle', { title: name })),
                  t,
                ),
              })}`
            : sentence,
        );
        return;
      }
      // A step after the create failed that came back as no leftover — the
      // later steps all go through `writeAfterLanded`, so this is a safety
      // net: the task stands, and so do its drafts. Said in place of the
      // form, which only closes, so the create is not offered again, with
      // what a list change before it needs said.
      if (made != null) {
        showNotice(
          `${t(made === 'added' ? 'mobile.added' : 'mobile.saved', { title })} ${failure}`,
        );
        return;
      }
      const message = failure;
      setError(message);
      AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
    }
  }, [
    acted,
    canRecur,
    canSection,
    canSetTime,
    caps,
    isLocalList,
    form,
    listId,
    loaded,
    navigation,
    parentId,
    t,
    taskId,
    taskLists,
    draftSubtasks,
    showNotice,
  ]);

  // Save in the header, always on screen: below the fold, with the keyboard
  // open, VoiceOver did not scroll down to it (useActionHeader).
  const saveFromHeader = useCallback(async () => {
    if (savingRef.current) return;
    savingRef.current = true;
    setSaving(true);
    try {
      await save();
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  }, [save]);
  useActionHeader(
    navigation,
    notice == null
      ? { label: t('mobile.save'), onPress: saveFromHeader, disabled: blocked || saving }
      : null,
  );

  if (notice != null) {
    return <CloseOnlyNotice title={headerTitle} sentence={notice} onClose={closeNotice} />;
  }
  const pendingNote = loaded && pendingEditorNote(t, loaded);

  return (
    <FormScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      accessibilityViewIsModal
    >
      {error != null && (
        <Text
          style={styles.error}
          accessibilityRole="text"
          accessibilityLiveRegion="assertive"
        >
          {error}
        </Text>
      )}
      {pendingNote != null && <Text style={styles.hint}>{pendingNote}</Text>}

      <View style={styles.field}>
        <Text style={styles.legend} aria-hidden>{t('dialogs.task.fields.title')}</Text>
        <TitleField
          ref={titleRef}
          style={styles.input}
          value={form.title}
          onChangeText={changeTitle}
          placeholder={t('mobile.newTaskPlaceholder')}
          accessibilityLabel={t('dialogs.task.fields.title')}
          editable={!loading}
          returnKeyType="next"
        />
        <TitleSuggestions
          options={titleOptions}
          onAccept={acceptTitleSuggestion}
          editable={!loading}
        />
      </View>

      <SelectFieldButton<string>
        label={t('dialogs.task.fields.list')}
        value={form.listId}
        options={listOptions}
        buttonRef={listButtonRef}
        onChange={(next) => {
          // The user has answered the question the note asked.
          setPrefillNote(null);
          changeList(next);
        }}
        disabled={listLocked}
      />
      {listLocked && (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.task.subtaskListLocked')}
        </Text>
      )}
      {!listLocked && prefillNote != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {prefillNote}
        </Text>
      )}

      {canSection && (
        <SelectFieldButton<string>
          label={t('dialogs.task.fields.section')}
          value={form.sectionId}
          options={sectionOptions}
          onChange={(v) => update('sectionId', v)}
        />
      )}

      {isLocalList && (
        <ColorLabelSelect
          value={form.colorLabel}
          labels={colorLabels}
          onChange={(v) => update('colorLabel', v)}
        />
      )}

      {/* Status is a full picker, not a SegmentedSelect: four options with long
          localized labels ("In Bearbeitung", "Abgebrochen") get truncated in a
          segment row, while each radio renders its full label on its own row. */}
      <SelectFieldButton<TaskStatus>
        label={t('dialogs.task.fields.status')}
        value={form.status}
        options={statusOptions}
        onChange={changeStatus}
      />
      {completedLine != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {completedLine}
        </Text>
      )}

      {/* Two systems, one field: with two levels a task is important or it
          is not, so the question is a switch, not a choice of three. */}
      {priorityScale === 'two' ? (
        <SwitchRow
          label={t('dialogs.task.fields.important')}
          value={isImportantPriority(form.priority)}
          onToggle={() =>
            update(
              'priority',
              isImportantPriority(form.priority)
                ? lastNormalPriority.current
                : 'high',
            )
          }
        />
      ) : (
        <SegmentedSelect<TaskPriority>
          label={t('dialogs.task.fields.priority')}
          value={form.priority}
          options={priorityOptions}
          onChange={(v) => update('priority', v)}
        />
      )}

      <SegmentedSelect<TaskEffort>
        label={t('dialogs.task.fields.effort')}
        value={form.effort}
        options={effortOptions}
        onChange={(v) => update('effort', v)}
      />

      <DateTimeField
        legend={t('dialogs.task.fields.scheduled.legend')}
        hint={t('dialogs.task.fields.scheduled.hint')}
        dateLabel={t('dialogs.task.fields.scheduled.date')}
        timeLabel={t('dialogs.task.fields.scheduled.time')}
        addDateLabel={t('dialogs.task.fields.scheduled.addDate')}
        clearLabel={t('dialogs.task.fields.scheduled.clear')}
        addTimeLabel={t('dialogs.task.fields.scheduled.addTime')}
        clearTimeLabel={t('dialogs.task.fields.scheduled.clearTime')}
        timeClearedLabel={t('dialogs.task.fields.scheduled.timeCleared')}
        dateValue={form.scheduledDate}
        timeValue={form.scheduledTime}
        onChangeDate={(v) => update('scheduledDate', v)}
        onChangeTime={(v) => update('scheduledTime', v)}
        onClear={() => clearSlot('scheduled')}
        fieldRef={scheduledDateRef}
        editable={!loading}
        timeStorable={canSetTime}
        noTimeLabel={t('dialogs.task.fields.noTimeOfDay')}
        endLabel={canSetSpan ? t('dialogs.task.fields.scheduled.endTime') : undefined}
        endValue={form.scheduledEndTime}
        onChangeEnd={(v) => update('scheduledEndTime', v)}
      />

      <DateTimeField
        legend={t('dialogs.task.fields.deadline.legend')}
        hint={t('dialogs.task.fields.deadline.hint')}
        dateLabel={t('dialogs.task.fields.deadline.date')}
        timeLabel={t('dialogs.task.fields.deadline.time')}
        addDateLabel={t('dialogs.task.fields.deadline.addDate')}
        clearLabel={t('dialogs.task.fields.deadline.clear')}
        addTimeLabel={t('dialogs.task.fields.deadline.addTime')}
        clearTimeLabel={t('dialogs.task.fields.deadline.clearTime')}
        timeClearedLabel={t('dialogs.task.fields.deadline.timeCleared')}
        dateValue={form.deadlineDate}
        timeValue={form.deadlineTime}
        onChangeDate={(v) => update('deadlineDate', v)}
        onChangeTime={(v) => update('deadlineTime', v)}
        onClear={() => clearSlot('deadline')}
        fieldRef={deadlineDateRef}
        editable={!loading}
        timeStorable={canSetTime}
        noTimeLabel={t('dialogs.task.fields.noTimeOfDay')}
      />

      {/* The per-task reminder override only matters when a deadline is set; it
          falls back to the global countdown otherwise, so it stays hidden. */}
      {form.deadlineDate !== '' && (
        <View style={styles.field}>
          <SelectFieldButton<number>
            label={t('dialogs.task.fields.deadlineReminder.label')}
            value={form.deadlineReminderDays ?? DEADLINE_REMINDER_DEFAULT}
            options={deadlineReminderOptions}
            onChange={(v) =>
              update(
                'deadlineReminderDays',
                v === DEADLINE_REMINDER_DEFAULT ? null : v,
              )
            }
            disabled={loading}
          />
          <Text style={styles.hint} accessibilityRole="text">
            {t('dialogs.task.fields.deadlineReminder.hint')}
          </Text>
        </View>
      )}

      <View style={styles.field}>
        <Text style={styles.legend} aria-hidden>{t('dialogs.task.fields.description')}</Text>
        <TextInput
          style={[styles.input, styles.multiline]}
          value={form.description}
          onChangeText={(v) => update('description', v)}
          accessibilityLabel={t('dialogs.task.fields.description')}
          editable={!loading}
          multiline
          numberOfLines={4}
          textAlignVertical="top"
        />
        {/* No binding: signatures bind to calendars, and a task belongs to a
            list. It asks rather than guesses. */}
        <SignatureButton
          boundTo=""
          description={form.description}
          onChange={(next) => update('description', next)}
        />
        <DescriptionLinks text={form.description} />
      </View>

      {canRecur && (
        <TaskRecurrenceSelector
          value={form.recurrence}
          onChange={(recurrence) => update('recurrence', recurrence)}
          capabilities={recurrenceCaps}
        />
      )}

      <RemindersEditor
        mode="task"
        value={form.reminders}
        onChange={(reminders) => update('reminders', reminders)}
      />

      {/* Per-task sound override (§14.4 item level) — edit-only (a new task has
          no id to key the pref on yet; it inherits until re-edited). */}
      {taskId != null && loaded != null && !itemSound.loading && (
        <SoundSelect
          label={t('reminders.sound.label')}
          value={itemSound.value}
          allowInherit
          onChange={(next) => void itemSound.save(next)}
        />
      )}

      {/* Assignees — wherever the selected list can hold them (external,
          sharing-capable providers); hidden for local lists. While the people
          load, when there are none, or when they could not be read, the field
          says so instead of disappearing (decision 130). */}
      {assignees === 'picker' && pool.status === 'ready' && (
        <AssigneePicker
          members={pool.members}
          value={form.assignees}
          currentUserId={currentUserId}
          mode={assignmentMode}
          onChange={(next) => update('assignees', next)}
          labelRef={assigneesLabelRef}
        />
      )}
      {(assignees === 'loading' || assignees === 'empty' || assignees === 'failed') && (
        <View style={styles.field}>
          {/* A plain label, like the picker's own and every other field's. */}
          <Text ref={assigneesLabelRef} style={styles.legend}>
            {t('dialogs.task.fields.assignees')}
          </Text>
          {assignees === 'loading' && (
            <Text style={styles.hint} accessibilityRole="text">
              {t('dialogs.task.assignees.loading')}
            </Text>
          )}
          {assignees === 'empty' && (
            <Text style={styles.hint} accessibilityRole="text">
              {t('dialogs.task.assignees.empty')}
            </Text>
          )}
          {assignees === 'failed' && pool.status === 'failed' && (
            <>
              <Text style={styles.error} accessibilityRole="text">
                {assigneePoolErrorMessage(pool.error, t)}
              </Text>
              <Pressable
                accessibilityRole="button"
                accessibilityLabel={t('dialogs.task.assignees.retry')}
                onPress={() => {
                  poolRetried.current = true;
                  // The label is on screen and stays while the people load:
                  // focus it first, so what follows is said after it rather
                  // than cut off by it.
                  const tag = findNodeHandle(assigneesLabelRef.current);
                  if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
                  AccessibilityInfo.announceForAccessibilityWithOptions(
                    t('dialogs.task.assignees.loading'),
                    { queue: true },
                  );
                  setPoolRead((n) => n + 1);
                }}
                style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
              >
                <Text style={styles.ghostButtonText}>{t('dialogs.task.assignees.retry')}</Text>
              </Pressable>
            </>
          )}
        </View>
      )}

      {/* Subtasks — edit mode manages real children live (mutations persist
          immediately); create mode stages draft titles written on Save. */}
      {showSubtaskEditor && loaded != null && (
        <SubtaskSection
          parentTask={loaded}
          list={loadedList}
          priorityScale={priorityScale}
          onChanged={invalidateData}
          onParentSync={syncParent}
          endWatchRef={endSubtaskWatch}
        />
      )}

      {showDraftSubtasks && (
        <View style={styles.field}>
          <Text style={styles.legend} accessibilityRole="header">
            {taskId == null
              ? t('dialogs.task.subtasks.heading')
              : t('dialogs.task.subtasks.draftsLeftHeading')}
          </Text>
          {draftSubtasks.length === 0 ? (
            <Text style={styles.hint} accessibilityRole="text">
              {t('dialogs.task.subtasks.empty')}
            </Text>
          ) : (
            <View
              accessibilityRole="list"
              accessibilityLabel={
                taskId == null
                  ? t('dialogs.task.subtasks.heading')
                  : t('dialogs.task.subtasks.draftsLeftHeading')
              }
              style={styles.draftList}
            >
              {draftSubtasks.map((title, i) => (
                // Index-keyed: a staged-title list with no reordering.
                <View key={`${i}-${title}`} style={styles.draftRow}>
                  <Text
                    style={styles.draftTitle}
                    accessibilityRole="text"
                    accessibilityLabel={title}
                  >
                    {title}
                  </Text>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('dialogs.task.subtasks.removeAria', { title })}
                    onPress={() => removeDraftSubtask(i)}
                    style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
                  >
                    <Text style={styles.ghostButtonText}>{t('mobile.delete')}</Text>
                  </Pressable>
                </View>
              ))}
            </View>
          )}
          {taskId != null && !(caps?.subtasks ?? true) && (
            <Text style={styles.hint} accessibilityRole="text">
              {t('dialogs.task.subtasks.listNoSubtasks')}
            </Text>
          )}
          {taskId == null && (
            <View style={styles.subtaskAddRow}>
              <TextInput
                style={[styles.input, styles.subtaskInput]}
                value={newSubtaskTitle}
                onChangeText={setNewSubtaskTitle}
                placeholder={t('dialogs.task.subtasks.placeholder')}
                accessibilityLabel={t('dialogs.task.subtasks.newAria')}
                returnKeyType="done"
                onSubmitEditing={addDraftSubtask}
              />
              <Pressable
                accessibilityRole="button"
                accessibilityLabel={t('dialogs.task.subtasks.addButton')}
                accessibilityState={{ disabled: newSubtaskTitle.trim() === '' }}
                disabled={newSubtaskTitle.trim() === ''}
                onPress={addDraftSubtask}
                style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
              >
                <Text style={styles.ghostButtonText}>{t('dialogs.task.subtasks.addButton')}</Text>
              </Pressable>
            </View>
          )}
        </View>
      )}

    </FormScrollView>
  );
}

function DateTimeField({
  legend,
  hint,
  dateLabel,
  timeLabel,
  addDateLabel,
  clearLabel,
  addTimeLabel,
  clearTimeLabel,
  timeClearedLabel,
  dateValue,
  timeValue,
  onChangeDate,
  onChangeTime,
  onClear,
  fieldRef,
  editable,
  timeStorable,
  noTimeLabel,
  endLabel,
  endValue,
  onChangeEnd,
}: {
  legend: string;
  hint: string;
  dateLabel: string;
  timeLabel: string;
  addDateLabel: string;
  clearLabel: string;
  addTimeLabel: string;
  clearTimeLabel: string;
  /** Spoken when the time alone is removed — the day stays, and that is the
   *  point. */
  timeClearedLabel: string;
  dateValue: string;
  timeValue: string;
  onChangeDate: (v: string) => void;
  onChangeTime: (v: string) => void;
  onClear: () => void;
  fieldRef: RefObject<ViewInstance | null>;
  editable: boolean;
  /** Whether the owning source can store a time of day at all. */
  timeStorable: boolean;
  /** Said in place of the time control when it cannot. */
  noTimeLabel: string;
  /** Label for the block's END. Absent ⇒ this source stores no span, and the
   *  control is not offered at all. */
  endLabel?: string;
  endValue?: string;
  onChangeEnd?: (v: string) => void;
}) {
  const styles = useThemedStyles(makeStyles);
  const hasDate = dateValue.trim() !== '';
  const hasTime = timeValue.trim() !== '';
  /**
   * Where focus goes when the TIME alone is removed.
   *
   * Pressing "remove the time" takes that button off the screen — the row it
   * sits in is replaced by the "add a time" one. Without a repark VoiceOver is
   * left on a control that no longer exists and falls back to the top of the
   * screen, which in a long editor means finding your way back down through
   * every field. The button that replaced it is the honest landing place: same
   * spot, and it undoes what was just done.
   */
  const addTimeRef = useRef<ViewInstance>(null);
  const reparkOnAddTime = useRef(false);
  useEffect(() => {
    if (hasTime || !reparkOnAddTime.current) return;
    reparkOnAddTime.current = false;
    const tag = findNodeHandle(addTimeRef.current);
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
  }, [hasTime]);
  // Native date/time pickers (the same compact @expo/ui control the calendar
  // jump-to-date uses), mounted on demand: no day until the user adds one, no
  // time slot until they add that. The form still holds 'YYYY-MM-DD' / 'HH:MM'
  // strings, so save()/toStored() are unchanged — only the input UI differs.
  return (
    <View style={styles.field} ref={fieldRef}>
      {/* A heading, not a duplicate: it introduces the block's day, time and
          hint, and the rotor jumps between the blocks of a long editor. */}
      <Text style={styles.legend} accessibilityRole="header">
        {legend}
      </Text>
      {hint !== '' && (
        <Text style={styles.hint} accessibilityRole="text">
          {hint}
        </Text>
      )}
      {!hasDate ? (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`${legend} – ${addDateLabel}`}
          accessibilityState={{ disabled: !editable }}
          disabled={!editable}
          onPress={() => onChangeDate(formatLocalDate(new Date()))}
          style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
        >
          <Text style={styles.ghostButtonText}>{addDateLabel}</Text>
        </Pressable>
      ) : (
        <>
          <View style={styles.pickerRow}>
            {/* The visible label is folded into the field button's a11y label,
                so it's hidden from the screen reader — one swipe stop, not two. */}
            <Text
              style={styles.pickerLabel}
              accessibilityElementsHidden
              importantForAccessibility="no"
            >
              {`${legend} – ${dateLabel}`}
            </Text>
            <DateTimeFieldButton
              label={`${legend} – ${dateLabel}`}
              mode="date"
              value={dateValue}
              onChange={onChangeDate}
              disabled={!editable}
            />
          </View>
          {!timeStorable ? (
            // Not a disabled control: a greyed-out button still reads as
            // something to reach for, and there is nothing here to reach for.
            <Text style={styles.hint} accessibilityRole="text">
              {noTimeLabel}
            </Text>
          ) : !hasTime ? (
            <Pressable
              ref={addTimeRef}
              accessibilityRole="button"
              accessibilityLabel={`${legend} – ${addTimeLabel}`}
              accessibilityState={{ disabled: !editable }}
              disabled={!editable}
              onPress={() => onChangeTime(formatLocalTime(new Date()))}
              style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
            >
              <Text style={styles.ghostButtonText}>{addTimeLabel}</Text>
            </Pressable>
          ) : (
            <View style={styles.pickerRow}>
              <Text
                style={styles.pickerLabel}
                accessibilityElementsHidden
                importantForAccessibility="no"
              >
                {`${legend} – ${timeLabel}`}
              </Text>
              <DateTimeFieldButton
                label={`${legend} – ${timeLabel}`}
                mode="time"
                value={timeValue}
                onChange={onChangeTime}
                disabled={!editable}
              />
              {editable && (
                <QuickTimeButton value={timeValue} onPick={onChangeTime} />
              )}
              <Pressable
                accessibilityRole="button"
                accessibilityLabel={`${legend} – ${clearTimeLabel}`}
                onPress={() => {
                  reparkOnAddTime.current = true;
                  // The end goes with the start: keeping it would put it back
                  // on the task the moment a new time is added, applied and
                  // unannounced.
                  onChangeEnd?.('');
                  onChangeTime('');
                  // Said out loud: the day stays, and that is the whole point
                  // of removing the time on its own.
                  AccessibilityInfo.announceForAccessibility(timeClearedLabel);
                }}
                style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
              >
                <Text style={styles.ghostButtonText}>{clearTimeLabel}</Text>
              </Pressable>
            </View>
          )}
          {/* The block's END. It hangs off the start, so it appears only once
              there is one — and only where the source can store it. */}
          {hasTime && endLabel !== undefined && onChangeEnd !== undefined && (
            <View style={styles.pickerRow}>
              <Text
                style={styles.pickerLabel}
                accessibilityElementsHidden
                importantForAccessibility="no"
              >
                {`${legend} – ${endLabel}`}
              </Text>
              <DateTimeFieldButton
                label={`${legend} – ${endLabel}`}
                mode="time"
                value={endValue ?? ''}
                onChange={onChangeEnd}
                disabled={!editable}
              />
              {editable && (
                <QuickTimeButton value={endValue ?? ''} onPick={onChangeEnd} />
              )}
            </View>
          )}
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={clearLabel}
            onPress={onClear}
            style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
          >
            <Text style={styles.ghostButtonText}>{clearLabel}</Text>
          </Pressable>
        </>
      )}
    </View>
  );
}


const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 20, gap: 18 },
    field: { gap: 6 },
    legend: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 13, color: c.textSecondary },
    pickerRow: {
      flexDirection: 'row',
      alignItems: 'center',
      justifyContent: 'space-between',
      gap: 12,
      paddingVertical: 4,
      flexWrap: 'wrap',
    },
    pickerLabel: { fontSize: 16, color: c.textPrimary, flexShrink: 1 },
    input: {
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    multiline: { minHeight: 96 },
    draftList: { gap: 8 },
    draftRow: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 10,
      paddingVertical: 8,
      paddingHorizontal: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    draftTitle: { flex: 1, fontSize: 16, color: c.textPrimary },
    subtaskAddRow: { flexDirection: 'row', gap: 10, alignItems: 'center' },
    subtaskInput: { flex: 1 },
    ghostButton: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    ghostPressed: { backgroundColor: c.surfacePressed },
    ghostButtonText: { fontSize: 17, fontWeight: '600', color: c.link },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
  });
