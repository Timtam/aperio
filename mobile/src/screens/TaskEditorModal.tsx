import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from 'react';
import {
  isSectionGone,
  readErrorMessage,
  sectionsUnread,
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
  Task,
  TaskEffort,
  TaskForm,
  TaskFormChange,
  TaskPriority,
  TaskStatus,
} from '@aperio/shared';
import {
  assigneeField,
  assigneePoolErrorMessage,
  isImportantPriority,
  isToBeCreated,
  newTaskForm,
  offerOptions,
  pendingEditorNote,
  say,
  taskFormChanged,
  taskFormFilled,
  taskFormOf,
  taskFormRepeating,
  taskFormShown,
  taskFormWith,
  type AssigneePool,
} from '@aperio/shared';

import {
  getTaskById,
  taskListMembers,
} from '../api/client';
import { AssigneePicker } from '../components/AssigneePicker';
import { ColorLabelSelect } from '../components/ColorLabelSelect';
import { DateTimeFieldButton } from '../components/DateTimeFieldButton';
import { QuickTimeButton } from '../components/QuickTimeButton';
import { TitleSuggestions } from '../components/TitleSuggestions';
import { useTitleSuggestions } from '../state/useTitleSuggestions';
import { DescriptionLinks } from '../components/DescriptionLinks';
import { SignatureButton } from '../components/SignatureButton';
import { FormScrollView } from '../components/FormScrollView';
import { SelectFieldButton } from '../components/SelectFieldButton';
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
import { currentUserForOpened } from '../state/currentUser';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { useSound } from '../state/useCalendarSettings';
import { useTaskStore } from '../state/taskStoreContext';
import type { RootStackScreenProps } from '../navigation/types';
import { useThemedStyles, type ThemeColors } from '../theme';
import { useListedSections, useSeenSections } from '../state/useSections';
import { useHomes } from '../state/useHomes';
import { useSettings } from '../state/useSettings';
import { useTaskActions } from '../state/useTaskActions';
import { useUnsaved } from '../state/useUnsaved';

// The rich task editor — the RN port of the desktop TaskDialog, with the same
// fields and the same states of the assignee field (`assigneeField`), plus a
// read-only "completed on" line. What a field takes along, what the list keeps
// of it and what is saved is the core's (`cal_core::task_form`). A refused read of
// the assignee pool (`cal_core::ReadRefusal`) is a fact in the core error's
// object, which the host's answer carries whole.
// Every picker is a collapsed SelectFieldButton — one focus stop; the options
// open in a dialog (RN has no native <select>).

export default function TaskEditorModal({
  route,
  navigation,
}: RootStackScreenProps<'TaskEditor'>) {
  const { t, i18n } = useTranslation();
  const { begin, save: saveForm } = useTaskActions();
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
    colorLabels,
    invalidateData,
  } = useTaskStore();
  const { priorityScale } = useSettings();

  const [form, setForm] = useState<TaskForm>(() =>
    newTaskForm(listId, {
      title: initialTitle,
      day: initialScheduledDate,
      parent_id: parentId,
    }),
  );
  /** The form as it would be if nobody had typed anything: leaving asks about the rest. */
  const [untouched, setUntouched] = useState(form);
  const [loaded, setLoaded] = useState<Task | null>(null);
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
  // Per-task sound OVERRIDE (§14.4 item level) — set apart from the
  // task, NOT the inline Task.sound (which the reminder resolver ignores).
  // Edit-only: a new task has no id to key the pref on yet, so it inherits the
  // list/global default until re-edited (matches the desktop).
  const itemSound = useSound(
    loaded && !isToBeCreated(loaded) ? { of: 'item', id: loaded.id } : null,
  );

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
  /** Those to create with a save, also one that is typed and was not added. */
  const newSubtasks = useMemo(() => {
    const typed = newSubtaskTitle.trim();
    return typed ? [...draftSubtasks, typed] : draftSubtasks;
  }, [draftSubtasks, newSubtaskTitle]);
  const isChanged = useMemo(
    () => taskFormChanged(form, untouched, newSubtasks),
    [form, untouched, newSubtasks],
  );
  // The notice has its own way out.
  const leave = useUnsaved(isChanged && notice === null);
  const closeNotice = useCallback(() => navigation.goBack(), [navigation]);
  // A Cancel button as the first header element so the user can back out
  // without swiping to the bottom of the form; Close while a notice is up.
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
  // In another language it is not read again: that would take away what was typed.
  const words = useRef(t);
  words.current = t;
  useEffect(() => {
    if (taskIdParam == null) return;
    let cancelled = false;
    void (async () => {
      try {
        const task = await getTaskById(taskIdParam, listId);
        if (cancelled) return;
        if (task == null) {
          const missing = words.current('mobile.taskMissing');
          setError(missing);
          pendingLoadSay.current = missing;
          return;
        }
        setLoaded(task);
        setForm(taskFormOf(task));
        setUntouched(taskFormOf(task));
      } catch (err) {
        if (cancelled) return;
        const message = readErrorMessage(err, words.current);
        setError(message);
        pendingLoadSay.current = message;
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [taskIdParam, listId]);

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

  // Load the selected list's assignable member pool + "me" for the assignee
  // picker. Both come back empty/null for local lists + providers without
  // sharing, whose lists hold no assignees, so this runs for any list; a stale
  // in-flight result from a previous list is ignored. The two are read apart,
  // as on the desktop: "me" failing used to take the pool down with it.
  useEffect(() => {
    const list = form.list_id;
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
  }, [form.list_id, poolRead]);

  // A subtask whose delete failed is watched for a moment (SubtaskSection);
  // every act of the person's elsewhere in the editor ends that, as on the
  // task list, so a row that goes then takes no focus from where they are.
  const endSubtaskWatch = useRef<(() => void) | null>(null);
  const acted = useCallback(() => endSubtaskWatch.current?.(), []);
  useEffect(() => navigation.addListener('blur', acted), [navigation, acted]);

  const update = useCallback(
    <K extends keyof TaskForm>(key: K, value: TaskForm[K]) => {
      acted();
      setForm((f) => ({ ...f, [key]: value }));
    },
    [acted],
  );
  /** Set a field that takes others along. */
  const step = useCallback(
    (change: TaskFormChange) => {
      acted();
      setForm((f) => taskFormWith(f, change));
    },
    [acted],
  );
  const updateDay = useCallback(
    (which: 'planned' | 'deadline', patch: Partial<TaskForm['planned']>) => {
      acted();
      setForm((f) => ({ ...f, [which]: { ...f[which], ...patch } }));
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

  // Adopt a subtask-cascade-updated parent: `loaded` (the persisted truth) takes
  // the new status + completion stamp, and the id its provider gave a new one
  // meanwhile, so that Save goes from them; the form's status follows until you
  // choose one (`status_chosen`). Stable (functional updates), so SubtaskSection's
  // reload can't loop on it.
  const syncParent = useCallback((parent: Task) => {
    setLoaded((prev) =>
      prev == null ||
      (prev.id === parent.id &&
        prev.status === parent.status &&
        prev.completed_at === parent.completed_at)
        ? prev
        : {
            ...prev,
            id: parent.id,
            status: parent.status,
            completed_at: parent.completed_at,
          },
    );
    setForm((f) =>
      f.status_chosen || f.status === parent.status ? f : { ...f, status: parent.status },
    );
    // It is stored: another one chosen now is a change.
    setUntouched((f) => (f.status === parent.status ? f : { ...f, status: parent.status }));
  }, []);

  const clearSlot = useCallback(
    (which: 'scheduled' | 'deadline') => {
      step({ set: which === 'scheduled' ? 'not_planned' : 'no_deadline' });
      AccessibilityInfo.announceForAccessibility(
        t(`dialogs.task.fields.${which}.cleared`),
      );
      const ref = which === 'scheduled' ? scheduledDateRef : deadlineDateRef;
      const tag = findNodeHandle(ref.current);
      if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    },
    [step, t],
  );

  const homes = useHomes('tasks', taskLists, selectedTaskListIds);
  const listOptions = useMemo(
    () => homes.offered(form.list_id).map((l) => ({ value: l.id, label: l.name })),
    [homes, form.list_id],
  );
  /**
   * Earlier tasks with this name, offered while a NEW one is typed.
   *
   * Only while creating: opening an existing task and touching its title must
   * not offer to overwrite it with an older version of itself.
   */
  const titleMatches = useTitleSuggestions(form.title, 'tasks', taskId == null);
  const titleOptions = useMemo(() => offerOptions(titleMatches, t), [titleMatches, t]);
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
    (source: Task, stays = false): string | null => {
      const filled = (into: TaskForm) => taskFormFilled(into, source, stays, taskLists);
      const { note } = filled(form);
      setForm((f) => filled(f).form);
      const said = note && say(note, t, i18n.language);
      setPrefillNote(said);
      return said;
    },
    [form, taskLists, t, i18n.language],
  );

  const acceptTitleSuggestion = useCallback(
    (key: string) => {
      const source = titleMatches.find((offer) => offer.key === key)?.item;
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
    const note = applyTaskPrefill(prefillFrom, targetPinned === true);
    setUntouched(
      (prev) => taskFormFilled(prev, prefillFrom, targetPinned === true, taskLists).form,
    );
    // Queued behind the title field VoiceOver has just been moved to, and
    // behind the quick-add's "filled in", which the phone queues too.
    if (note) {
      AccessibilityInfo.announceForAccessibilityWithOptions(note, { queue: true });
    }
  }, [taskId, prefillFrom, loading, taskLists, targetPinned, applyTaskPrefill]);

  const shown = useMemo(() => taskFormShown(form, loaded, taskLists), [form, loaded, taskLists]);
  // What the "Assigned to" field shows: hidden only where the list cannot
  // hold assignees at all (decision 130).
  const assignees = assigneeField(shown.assignment, pool);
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
  const listed = useListedSections(shown.sections ? form.list_id : null).value;
  const unread = sectionsUnread(listed, t);
  const sectionOptions = useMemo(() => {
    const known = (listed?.sections ?? []).map(({ id, name }) => ({ value: id, label: name }));
    const own = form.section_id;
    // Without it the picker would read "No section" while the save keeps the section.
    const missing =
      own && !known.some(({ value }) => value === own)
        ? [{ value: own, label: t('dialogs.task.section.unreadCurrent') }]
        : [];
    return [{ value: '', label: t('dialogs.task.noSection') }, ...known, ...missing];
  }, [listed, form.section_id, t]);
  // One that is not in its list any more is no place.
  const seenSections = useSeenSections(form.list_id, listed);
  const ownSection = loaded?.list_id === form.list_id ? (loaded.section_id ?? null) : null;
  useEffect(() => {
    if (isSectionGone(listed, form.section_id ?? '', { own: ownSection, seen: seenSections })) {
      setForm((f) => ({ ...f, section_id: null }));
      setUntouched((f) => (f.section_id === form.section_id ? { ...f, section_id: null } : f));
    }
  }, [form.section_id, listed, ownSection, seenSections]);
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
  // Staged ones are seen as long as they are there, also where the list takes
  // none. An edit has no input for them: its subtask manager adds directly.
  const takesDrafts = taskId == null && shown.subtasks;
  const showDraftSubtasks = parentId == null && (takesDrafts || draftSubtasks.length > 0);

  const addDraftSubtask = useCallback(() => {
    const trimmed = newSubtaskTitle.trim();
    // Not while it saves: that closes the editor, and it would be gone.
    if (!trimmed || saving) return;
    setDraftSubtasks((d) => [...d, trimmed]);
    setNewSubtaskTitle('');
    AccessibilityInfo.announceForAccessibility(
      t('actions.added', { title: trimmed }),
    );
  }, [newSubtaskTitle, saving, t]);

  const removeDraftSubtask = useCallback(
    (index: number) => {
      const removed = draftSubtasks[index];
      setDraftSubtasks((d) => d.filter((_, j) => j !== index));
      if (removed) {
        AccessibilityInfo.announceForAccessibility(
          t('actions.deleted', { title: removed }),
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
  // A picker, not a segmented control: seven options are too many for a row of
  // segments, and each would be a stop of its own for a screen reader.
  const deadlineReminderOptions = useMemo(
    () => shown.reminder_days.map(({ days, label }) => ({ value: days ?? 0, label: say(label, t) })),
    [shown.reminder_days, t],
  );

  const blocked = taskId != null && loaded == null;

  const save = useCallback(async () => {
    acted();
    if (blocked) return;
    setError(null);
    const asker = begin();
    if (asker === null) return;
    // The typed one is added with that. Left in its field it could be added once
    // more meanwhile, and it would be hidden where the list takes none.
    setDraftSubtasks(newSubtasks);
    setNewSubtaskTitle('');
    const told = await saveForm({ form, task: loaded, subtasks: newSubtasks }, asker);
    if (told === null) {
      // Not without its times: the time controls are hidden in such a list, and
      // the way to keep the time is another list (as the desktop lands there).
      requestAnimationFrame(() => {
        const tag = findNodeHandle(listButtonRef.current);
        if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
      });
      return;
    }
    if (told.task !== null && told.toCreate.length > 0) {
      // The editor edits what stands from here: the form takes the task as it
      // was stored, with what its create derived (a day pinned on start).
      // Mirrors the desktop.
      const created = taskFormOf(told.task);
      setForm(({ left_on }) => ({ ...created, left_on }));
      setUntouched(created);
      setCreatedTask(told.task);
      setLoaded(told.task);
      setDraftSubtasks(told.toCreate);
    } else if (told.stands === 'partly') {
      showNotice(told.said);
      return;
    }
    AccessibilityInfo.announceForAccessibility(told.said);
    if (told.stands === 'whole') leave(() => navigation.goBack());
    else setError(told.said);
  }, [
    acted,
    begin,
    blocked,
    saveForm,
    form,
    loaded,
    leave,
    navigation,
    newSubtasks,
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
  const pendingNote = loaded && pendingEditorNote(t, loaded, 'task');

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
        value={form.list_id}
        options={listOptions}
        buttonRef={listButtonRef}
        onChange={(next) => {
          // The user has answered the question the note asked.
          setPrefillNote(null);
          step({ set: 'list', to: next });
        }}
        disabled={shown.list_locked !== null}
      />
      {shown.list_locked && (
        <Text style={styles.hint} accessibilityRole="text">
          {say(shown.list_locked, t)}
        </Text>
      )}
      {!shown.list_locked && prefillNote != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {prefillNote}
        </Text>
      )}

      {shown.sections && (
        <SelectFieldButton<string>
          label={t('dialogs.task.fields.section')}
          value={form.section_id ?? ''}
          options={sectionOptions}
          onChange={(v) => update('section_id', v || null)}
        />
      )}
      {unread != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {unread}
        </Text>
      )}

      <ColorLabelSelect
        value={form.color_label ?? ''}
        labels={colorLabels}
        onChange={(v) => update('color_label', v || null)}
      />

      {/* Status is a full picker, not a SegmentedSelect: four options with long
          localized labels ("In Bearbeitung", "Abgebrochen") get truncated in a
          segment row, while each radio renders its full label on its own row. */}
      <SelectFieldButton<TaskStatus>
        label={t('dialogs.task.fields.status')}
        value={form.status}
        options={statusOptions}
        onChange={(to) => step({ set: 'status', to })}
      />
      {shown.completed && (
        <Text style={styles.hint} accessibilityRole="text">
          {say(shown.completed, t, i18n.language)}
        </Text>
      )}

      {/* Two systems, one field: with two levels a task is important or it
          is not, so the question is a switch, not a choice of three. */}
      {priorityScale === 'two' ? (
        <SwitchRow
          label={t('dialogs.task.fields.important')}
          value={isImportantPriority(form.priority)}
          onToggle={() => step({ set: 'important', to: !isImportantPriority(form.priority) })}
        />
      ) : (
        <SegmentedSelect<TaskPriority>
          label={t('dialogs.task.fields.priority')}
          value={form.priority}
          options={priorityOptions}
          onChange={(to) => step({ set: 'priority', to })}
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
        dateValue={form.planned.day ?? ''}
        timeValue={form.planned.time ?? ''}
        onChangeDate={(day) => updateDay('planned', { day })}
        onChangeTime={(v) => step({ set: 'time', to: v || null })}
        onClear={() => clearSlot('scheduled')}
        fieldRef={scheduledDateRef}
        editable={!loading}
        timeStorable={shown.times}
        noTimeLabel={t('dialogs.task.fields.noTimeOfDay')}
        endLabel={shown.until ? t('dialogs.task.fields.scheduled.endTime') : undefined}
        endValue={form.planned.until ?? ''}
        onChangeEnd={(v) => updateDay('planned', { until: v || null })}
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
        dateValue={form.deadline.day ?? ''}
        timeValue={form.deadline.time ?? ''}
        onChangeDate={(day) => updateDay('deadline', { day })}
        onChangeTime={(v) => updateDay('deadline', { time: v || null })}
        onClear={() => clearSlot('deadline')}
        fieldRef={deadlineDateRef}
        editable={!loading}
        timeStorable={shown.times}
        noTimeLabel={t('dialogs.task.fields.noTimeOfDay')}
      />

      {deadlineReminderOptions.length > 0 && (
        <View style={styles.field}>
          <SelectFieldButton<number>
            label={t('dialogs.task.fields.deadlineReminder.label')}
            value={form.deadline_reminder_days ?? 0}
            options={deadlineReminderOptions}
            onChange={(v) => update('deadline_reminder_days', v || null)}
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

      {shown.repeat && (
        <TaskRecurrenceSelector
          value={form.repeat}
          shown={shown.repeat}
          onChange={(repeat) => update('repeat', repeat)}
          onFrequency={(to) => {
            acted();
            setForm((f) => taskFormRepeating(f, to, taskLists));
          }}
          onStep={step}
        />
      )}

      <RemindersEditor
        value={form.reminders}
        onChange={(reminders) => update('reminders', reminders)}
        of={{ of: 'task' }}
      />

      {/* Per-task sound override (§14.4 item level) — edit-only (a new task, or
          one still to be created, has no id to key the pref on yet; it inherits
          until re-edited). */}
      {taskId != null && loaded != null && !isToBeCreated(loaded) && !itemSound.loading && (
        <SoundSelect
          label={t('reminders.sound.label')}
          value={itemSound.value}
          allowInherit
          onChange={itemSound.save}
        />
      )}

      {/* Assignees — wherever the selected list can hold them (external,
          sharing-capable providers); hidden for local lists. While the people
          load, when there are none, or when they could not be read, the field
          says so instead of disappearing (decision 130). */}
      {assignees === 'picker' && pool.status === 'ready' && (
        <AssigneePicker
          members={pool.members}
          value={shown.assignees}
          currentUserId={currentUserId}
          mode={shown.assignment}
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
          newTitle={newSubtaskTitle}
          onNewTitle={setNewSubtaskTitle}
          isSaving={saving}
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
                    accessibilityState={{ disabled: saving }}
                    disabled={saving}
                    onPress={() => removeDraftSubtask(i)}
                    style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
                  >
                    <Text style={styles.ghostButtonText}>{t('mobile.delete')}</Text>
                  </Pressable>
                </View>
              ))}
            </View>
          )}
          {!shown.subtasks && (
            <Text style={styles.hint} accessibilityRole="text">
              {t('dialogs.task.subtasks.listNoSubtasks')}
            </Text>
          )}
          {takesDrafts && (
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
                accessibilityState={{ disabled: saving || newSubtaskTitle.trim() === '' }}
                disabled={saving || newSubtaskTitle.trim() === ''}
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
  // strings, so only the input differs from the desktop's.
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
