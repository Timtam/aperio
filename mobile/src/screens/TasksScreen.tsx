import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  ActivityIndicator,
  Alert,
  FlatList,
  findNodeHandle,
  Pressable,
  RefreshControl,
  StyleSheet,
  Text,
  View,
  type TextInstance,
} from 'react-native';
import AsyncStorage from '@react-native-async-storage/async-storage';

import type { Entry, PriorityScale, Task } from '@aperio/shared';
import {
  idsNow,
  lastingKey,
  assigneeSuffix,
  buildEntries,
  CANCELLED_GROUP_ID,
  DEFERRED_GROUP_ID,
  DONE_GROUP_ID,
  effortSizeModifier,
  effortSuffix,
  pendingSuffix,
  prioritySuffix,
  statusI18nKey,
  statusMarker,
  subtaskProgressSuffix,
  type TaskGroupBy,
  writeErrorMessage,
} from '@aperio/shared';

import {
  expandedA11y,
  selectableCheckState,
  selectableRole,
} from '../a11y/roles';
import { ActionsMenu, type MenuAction } from '../components/ActionsMenu';
import { duplicateTask } from '../api/client';
import { confirmDeleteTask } from '../state/taskDeleteScope';
import { usePullRefresh } from '../state/usePullRefresh';
import { useCurrentDayKey } from '../hooks/useCurrentDayKey';
import { describeDue } from '../intl/describeDue';
import { resolveTaskColor, sectionColorMap } from '../intl/taskColor';
import { useCacheReload } from '../state/cacheObserver';
import { hapticLoadBegin, hapticLoadEnd } from '../state/haptics';
import { useCurrentUserByList } from '../state/currentUser';
import { useTaskStore } from '../state/taskStoreContext';
import { surfaceTaskNow } from '../state/moveActions';
import { priorityScaleFor, readTaskBehaviour } from '../state/taskBehaviour';
import {
  FAILED_FOCUS_WATCH_MS,
  focusAfterFailedAction,
  type FailedAction,
} from '../state/reviewFocus';
import {
  applyTaskToggle,
  checkOffAnnounce,
  checkOffErrorMessage,
  deleteTaskOfFamily,
} from '../state/taskToggle';
import { deletedOrWaiting, withWaiting } from '../state/waitingWords';
import { useTasks } from '../state/useTasks';
import { MagicTapView } from '../components/MagicTapView';
import { PendingGlyph } from '../components/PendingGlyph';
import { useThemedStyles, type ThemeColors } from '../theme';
import { chrome } from '../theme/uiScale';
import type { RootStackScreenProps } from '../navigation/types';

// The grouped tasks tree — a faithful port of the desktop TaskView, adapted to
// the RN per-element + custom-actions a11y idiom (no aria-tree / roving focus).
// Grouping + labels are NOT reimplemented: buildEntries + the status/label
// helpers come from @aperio/shared, exactly as the desktop calls them. Group
// headers (Backlog / per-list / per-section / Upcoming / Done) are collapsible
// buttons; task rows carry the rich shared label + complete/edit/delete (and a
// subtask-collapse action for parents). The rich editor is sub-4, section/list
// management sub-5.

// Only Done + Upcoming collapse state persists (per the desktop); per-list,
// per-section and subtask twisties stay session-local.
const DONE_COLLAPSE_KEY = 'aperio.tasks.doneCollapsed';
const DEFERRED_COLLAPSE_KEY = 'aperio.tasks.deferredCollapsed';
const CANCELLED_COLLAPSE_KEY = 'aperio.tasks.cancelledCollapsed';
const GROUP_BY_KEY = 'aperio.tasks.groupBy';

export default function TasksScreen({
  navigation,
}: RootStackScreenProps<'Tasks'>) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { tasks, loading, taskListById, fetchedVersion } = useTasks();
  const {
    selectedTaskListIds,
    taskLists,
    sectionsByList,
    loadSections,
    colorLabels,
    invalidateData,
    dataVersion,
  } = useTaskStore();
  // Native pull-to-refresh — manual sync + external-cache warm; the list reloads
  // off the resulting cache-update / dataVersion bump.
  const { refreshing, onRefresh } = usePullRefresh();
  // A cross-device sync round applies a peer's task changes to the local store;
  // reload (bump dataVersion) when the sync layer signals a data change, so joined
  // / synced tasks appear without an app restart. Other screens reload via their
  // own useCacheReload; the Tasks screen drives reloads through dataVersion.
  useCacheReload('tasks', invalidateData);

  // Keep the current list on screen while a reload revalidates: blank ONLY the
  // very first load (nothing to show yet). useTasks retains the previous `tasks`
  // until the refetch resolves, so a mutation (delete / complete / edit) or a
  // background tasks-refresh updates in place instead of flashing the loading
  // spinner — matching the calendar views. Set once a load has completed.
  const hasLoadedRef = useRef(false);
  useEffect(() => {
    if (!loading) hasLoadedRef.current = true;
  }, [loading]);

  // Tactile cue while a load runs, via the shared debounced coordinator: a light
  // tap once it's slow enough to notice, a success buzz when it finishes (fast
  // warm loads stay silent; no double-buzz when a background refresh overlaps).
  useEffect(() => {
    if (!loading) return undefined;
    hapticLoadBegin();
    return () => hapticLoadEnd();
  }, [loading]);

  // The shared helpers + buildEntries take a plain (key, vars) => string; adapt
  // i18next's t (whose overload union isn't directly assignable).
  const tr = useCallback(
    (key: string, vars?: Record<string, unknown>): string => t(key, vars) as string,
    [t],
  );

  // Localized, time-free date formatter — Intl approximates the desktop's
  // date-fns 'PP' (no date-fns dependency on mobile).
  const formatDate = useMemo(() => {
    const f = new Intl.DateTimeFormat(i18n.language, {
      year: 'numeric',
      month: 'long',
      day: 'numeric',
    });
    return (iso: string) => f.format(new Date(iso));
  }, [i18n.language]);

  const today = useCurrentDayKey();

  // The synced "show effort as tile size" pref (default on). Hydrated on mount
  // and re-read whenever the screen regains focus, so toggling it in Settings —
  // or a peer's sync — reflects here without an app restart. Purely visual; the
  // SR effort suffix is appended unconditionally below regardless of this flag.
  const [effortSizing, setEffortSizing] = useState(true);
  const [priorityScale, setPriorityScale] = useState<PriorityScale>('three');
  useEffect(() => {
    const read = () =>
      void readTaskBehaviour().then((b) => {
        setEffortSizing(b.visualEffortSizing);
        setPriorityScale(priorityScaleFor(b.twoLevelPriority));
      });
    read();
    const unsubscribe = navigation.addListener('focus', read);
    return unsubscribe;
  }, [navigation]);

  // Collapsed group/subtask ids. Done + Upcoming start collapsed (desktop
  // default); hydrated from storage, which can only EXPAND them (explicit
  // 'false') so a not-yet-loaded read never flickers them open.
  const [folded, setCollapsed] = useState<Set<string>>(
    () => new Set([DONE_GROUP_ID, DEFERRED_GROUP_ID, CANCELLED_GROUP_ID]),
  );
  // A new task folded before its provider named it stays folded.
  const collapsed = useMemo(() => idsNow(folded, tasks), [folded, tasks]);
  if (collapsed !== folded) setCollapsed(collapsed);
  useEffect(() => {
    let cancelledCleanup = false;
    void (async () => {
      const [doneRaw, deferredRaw, cancelledRaw] = await Promise.all([
        AsyncStorage.getItem(DONE_COLLAPSE_KEY),
        AsyncStorage.getItem(DEFERRED_COLLAPSE_KEY),
        AsyncStorage.getItem(CANCELLED_COLLAPSE_KEY),
      ]);
      if (cancelledCleanup) return;
      if (doneRaw === 'false' || deferredRaw === 'false' || cancelledRaw === 'false') {
        setCollapsed((prev) => {
          const next = new Set(prev);
          if (doneRaw === 'false') next.delete(DONE_GROUP_ID);
          if (deferredRaw === 'false') next.delete(DEFERRED_GROUP_ID);
          if (cancelledRaw === 'false') next.delete(CANCELLED_GROUP_ID);
          return next;
        });
      }
    })();
    return () => {
      cancelledCleanup = true;
    };
  }, []);

  // "Group by" mode — state (lifecycle) vs list. Device-local persisted; the
  // async read can only switch to 'list' (mirrors the collapsed hydration so a
  // not-yet-loaded read never flickers the grouping).
  const [groupBy, setGroupBy] = useState<TaskGroupBy>('state');
  useEffect(() => {
    let cancelled = false;
    void (async () => {
      const raw = await AsyncStorage.getItem(GROUP_BY_KEY);
      if (!cancelled && raw === 'list') setGroupBy('list');
    })();
    return () => {
      cancelled = true;
    };
  }, []);
  const changeGroupBy = useCallback((next: TaskGroupBy) => {
    // Every act of the person's ends a failed delete's watch.
    failedFocus.current = null;
    setGroupBy(next);
    void AsyncStorage.setItem(GROUP_BY_KEY, next);
  }, []);

  // Spoken feedback (plain announce, not a live region).
  const announce = useCallback((message: string) => {
    AccessibilityInfo.announceForAccessibility(message);
  }, []);

  // Managed screen-reader focus: rows + headers register their node handles so
  // focus can be restored after a mutation refetch (rows) or a collapse
  // (headers stay mounted). pendingEmptyFocus lands on the empty-state message
  // when a delete empties the list.
  const rowTags = useRef<Record<string, number | null>>({});
  const headerTags = useRef<Record<string, number | null>>({});
  const emptyRef = useRef<TextInstance>(null);
  const pendingFocusId = useRef<string | null>(null);
  // Where focus goes when the pending row no longer shows after the refetch:
  // a check-off that landed in part may or may not have moved it.
  const pendingFocusFallback = useRef<string | null>(null);
  const pendingEmptyFocus = useRef(false);
  // A delete that failed: its row is watched for a moment, as in the
  // day-start review (`focusAfterFailedAction`) — the refresh after the
  // re-read may still take it away, its delete having landed after all.
  const failedFocus = useRef<FailedAction | null>(null);
  // What the watch reads a row's leaving by: a delete by the rows the data
  // holds (a folded-away row is still there), a check-off by the rows showing
  // (one that landed slips into the folded Done group).
  const failedFocusBy = useRef<'data' | 'shown'>('data');
  // The data version last rendered: a failure's re-read reads at the next.
  const versionShown = useRef(dataVersion);
  useEffect(() => {
    versionShown.current = dataVersion;
  }, [dataVersion]);
  // Leaving the screen is an act of the person's too — Lists, Search, another
  // tab: a row that goes while they are elsewhere takes no focus.
  useEffect(
    () =>
      navigation.addListener('blur', () => {
        failedFocus.current = null;
      }),
    [navigation],
  );

  // Long-press action menu — the sighted twin of the rows' SR custom actions
  // (one shared action list feeds both).
  const [menu, setMenu] = useState<{
    title: string;
    actions: MenuAction[];
    onAction: (name: string) => void;
  } | null>(null);

  // Load sections for every list that has tasks so buildEntries can group by
  // section. Mirrors TaskView's sections-loading effect; lazy + sticky.
  const listIdsWithTasks = useMemo(
    () => Array.from(new Set(tasks.map((task) => task.list_id))),
    [tasks],
  );
  useEffect(() => {
    listIdsWithTasks.forEach((listId) => {
      if (!(listId in sectionsByList)) void loadSections(listId);
    });
  }, [listIdsWithTasks, sectionsByList, loadSections]);

  const currentUserByList = useCurrentUserByList(tasks);
  const entries = useMemo(
    () =>
      buildEntries(
        tasks,
        taskListById,
        tr,
        collapsed,
        sectionsByList,
        today,
        currentUserByList,
        groupBy,
        priorityScale,
      ).entries,
    [
      tasks,
      taskListById,
      tr,
      collapsed,
      sectionsByList,
      today,
      currentUserByList,
      groupBy,
      priorityScale,
    ],
  );

  // What the virtualized list renders: only the NON-hidden entries (children of
  // a collapsed group/parent are out of the tree entirely). buildEntries keeps
  // the hidden entries in `entries` for the focus-walk helpers below, so filter
  // here. The FlatList then mounts only the on-screen window — so a list with
  // thousands of (e.g. device-reminder) rows no longer balloons the VoiceOver
  // accessibility tree the way the old all-rows-mounted ScrollView did.
  const visibleEntries = useMemo(
    () => entries.filter((entry) => !entry.hidden),
    [entries],
  );

  // Colour resolution (task own → section → list), matching the desktop. The
  // palette + every section's bound hex feed resolveTaskColor; recolouring a
  // label recolours every task that inherits it, with no per-task write.
  const labelsById = useMemo(
    () => new Map(colorLabels.map((l) => [l.id, l])),
    [colorLabels],
  );
  const sectionColorById = useMemo(
    () => sectionColorMap(Object.values(sectionsByList).flat(), labelsById),
    [sectionsByList, labelsById],
  );

  // Restore focus to a sibling row after a mutation refetch remounts the list.
  useEffect(() => {
    const gone = failedFocus.current;
    if (gone != null) {
      // By the rows the data holds for a delete, not the ones showing: a row
      // the person folded away under its parent or its group is still there.
      // By the rows showing for a check-off, whose row folds into Done.
      const held =
        failedFocusBy.current === 'data'
          ? tasks.map(lastingKey)
          : entries.filter((e) => !e.hidden && !e.group).map((e) => lastingKey(e.task));
      const step = focusAfterFailedAction(gone, held, fetchedVersion, Date.now());
      if (step.kind === 'wait') return;
      failedFocus.current = null;
      if (step.kind === 'move') {
        const tag =
          step.id === EMPTY_FOCUS
            ? findNodeHandle(emptyRef.current)
            : (rowTags.current[step.id] ?? headerTags.current[step.id] ?? null);
        if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
        return;
      }
    }
    if (pendingFocusId.current != null) {
      const id = pendingFocusId.current;
      const fallback = pendingFocusFallback.current;
      pendingFocusId.current = null;
      pendingFocusFallback.current = null;
      pendingEmptyFocus.current = false;
      const tag =
        rowTags.current[id] ??
        headerTags.current[id] ??
        (fallback != null
          ? (rowTags.current[fallback] ?? headerTags.current[fallback])
          : null);
      if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
      return;
    }
    if (pendingEmptyFocus.current) {
      pendingEmptyFocus.current = false;
      const tag = findNodeHandle(emptyRef.current);
      if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    }
  }, [entries, fetchedVersion, tasks]);

  const targetListId = [...selectedTaskListIds][0] ?? taskLists[0]?.id ?? null;

  // Every act of the person's ends the watch after a failure, opening
  // another screen over the list included: its fallback must never pull
  // focus away from where they went on.
  const openEditor = useCallback(
    (task: Task) => {
      failedFocus.current = null;
      navigation.navigate('TaskEditor', { taskId: task.id, listId: task.list_id });
    },
    [navigation],
  );

  // Plan-from-backlog quick scheduler (Today / Tomorrow / Next Monday / custom /
  // back-to-backlog) — the desktop's Shift+D affordance as a row action.
  const openPlan = useCallback(
    (task: Task) => {
      failedFocus.current = null;
      navigation.navigate('PlanTask', { taskId: task.id, listId: task.list_id });
    },
    [navigation],
  );

  // Move / copy the task (and its subtasks) to another list — the desktop's
  // Shift+M affordance as a row action.
  const openMoveCopy = useCallback(
    (task: Task) => {
      failedFocus.current = null;
      navigation.navigate('MoveCopy', {
        kind: 'task',
        taskId: task.id,
        listId: task.list_id,
      });
    },
    [navigation],
  );

  // Bring a deferred task back into the active backlog now (clears its future
  // resurface date) — the desktop's "Ins Backlog holen" chip action.
  const surfaceNow = useCallback(
    async (task: Task) => {
      failedFocus.current = null;
      try {
        const saved = await surfaceTaskNow(task);
        invalidateData();
        const said = t('chipMenu.broughtToBacklog', { title: task.title });
        announce(await withWaiting(said, [saved], t));
      } catch (err) {
        // A save whose answer was lost may have landed: the list reads again,
        // as the desktop's menu does (277).
        invalidateData();
        announce(t('mobile.error', { message: writeErrorMessage(err, t) }));
      }
    },
    [announce, invalidateData, t],
  );

  const newTask = useCallback(() => {
    // No list at all → send the user to create one first. Otherwise open the
    // quick-add (it resolves its own default list — last-used, else first
    // writable — and offers "More details …" for the full editor).
    failedFocus.current = null;
    if (targetListId == null) {
      navigation.navigate('Lists');
      return;
    }
    navigation.navigate('QuickAdd');
  }, [navigation, targetListId]);

  // Create a child task under `task` (same list, locked). buildEntries nests it
  // by parent_id, which round-trips through create.
  const addSubtask = useCallback(
    (task: Task) => {
      failedFocus.current = null;
      navigation.navigate('TaskEditor', {
        taskId: null,
        listId: task.list_id,
        parentId: task.id,
      });
    },
    [navigation],
  );

  const toggleDone = useCallback(
    async (task: Task) => {
      // The check-off honours the synced task-behaviour knobs (mode, status
      // coupling, auto-date) via the shared toggle path; it returns the new
      // status (or null if nothing changed).
      failedFocus.current = null;
      try {
        const done = await applyTaskToggle(task, taskListById.get(task.list_id), tasks);
        if (done == null) return;
        // Keep SR focus sensible after the refetch remounts the list: a task
        // that became completed slips into the (collapsed) Done group, so land
        // focus on a surviving sibling — or the Done header when it was the
        // only visible task; otherwise the row stays visible, so keep focus on
        // it. Set just before the refetch so the pending-focus effect picks it.
        pendingFocusId.current =
          done.status === 'completed'
            ? (focusTargetAfterRemoving(entries, lastingKey(task)) ?? DONE_GROUP_ID)
            : lastingKey(task);
        invalidateData();
        announce(await checkOffAnnounce(t, done, task.title));
      } catch (err) {
        // A check-off that landed in part — the task, not its parent — is
        // real: the rows read again, as on the desktop (decision 277). Focus
        // stays on the row while it shows — never set on it again, which on
        // iOS would speak it over the failure — and goes where a check-off
        // that worked puts it once a read moves the row into Done.
        failedFocusBy.current = 'shown';
        failedFocus.current = {
          acted: [lastingKey(task)],
          fallback: focusTargetAfterRemoving(entries, lastingKey(task)) ?? DONE_GROUP_ID,
          version: versionShown.current + 1,
          until: Date.now() + FAILED_FOCUS_WATCH_MS,
        };
        invalidateData();
        announce(t('mobile.error', { message: await checkOffErrorMessage(err, t) }));
      }
    },
    [announce, entries, invalidateData, t, tasks, taskListById],
  );

  const removeTask = useCallback(
    (task: Task) => {
      const performDelete = async () => {
        // Land focus on a surviving sibling (excluding the deleted task's own
        // subtree, which cascades away with it), or the empty-state message.
        const siblingId = focusTargetAfterRemoving(entries, lastingKey(task));
        failedFocus.current = null;
        if (siblingId) {
          pendingFocusId.current = siblingId;
        } else {
          pendingEmptyFocus.current = true;
        }
        let deleted = false;
        try {
          // A subtask's removal can change the parent's derived status (e.g. the
          // last open child gone → parent completes).
          const { shown, above } = await deleteTaskOfFamily(task, tasks, () => {
            deleted = true;
          });
          if (shown != null) {
            // Its row stays until the deletion goes: so does focus.
            pendingEmptyFocus.current = false;
            pendingFocusId.current = lastingKey(task);
          }
          invalidateData();
          const said = await deletedOrWaiting(
            t('mobile.deleted', { title: task.title }),
            shown,
            t,
          );
          announce(await withWaiting(said, above, t, { many: true }));
        } catch (err) {
          // What landed shows (decision 277). A task that is gone leaves focus
          // to the sibling chosen above; one whose delete failed keeps it
          // while its row shows, and hands it on if a read in the next
          // moments takes the row away after all.
          if (!deleted) {
            pendingFocusId.current = null;
            pendingEmptyFocus.current = false;
            failedFocusBy.current = 'data';
            failedFocus.current = {
              acted: [lastingKey(task)],
              fallback: siblingId ?? EMPTY_FOCUS,
              version: versionShown.current + 1,
              until: Date.now() + FAILED_FOCUS_WATCH_MS,
            };
          }
          invalidateData();
          announce(t('mobile.error', { message: writeErrorMessage(err, t) }));
        }
      };
      // Confirm the irreversible delete — matches the desktop ConfirmDialog.
      // Alert is screen-reader-accessible and moves focus to itself.
      const plainConfirm = () =>
        Alert.alert(
          t('dialogs.confirm.deleteTaskTitle'),
          t('dialogs.confirm.deleteTaskMessage', { title: task.title }),
          [
            { text: t('dialogs.confirm.cancel'), style: 'cancel' },
            {
              text: t('mobile.delete'),
              style: 'destructive',
              onPress: () => void performDelete(),
            },
          ],
        );
      // A recurring DEVICE reminder gets the "only this / this and all following"
      // scope choice (iOS-Reminders parity); everything else takes the plain
      // confirm above.
      confirmDeleteTask(
        task,
        taskLists,
        t,
        (message, outcome) => {
          // Restore SR focus like the plain delete does: a removed task lands on
          // a surviving sibling / the empty state; a skipped one still exists
          // (moved to the next date) so re-focus it directly.
          failedFocus.current = null;
          if (outcome === 'skipped') {
            pendingFocusId.current = lastingKey(task);
          } else {
            const siblingId = focusTargetAfterRemoving(entries, lastingKey(task));
            if (siblingId) {
              pendingFocusId.current = siblingId;
            } else {
              pendingEmptyFocus.current = true;
            }
          }
          invalidateData();
          announce(message);
        },
        (message) => announce(t('mobile.error', { message })),
        plainConfirm,
      );
    },
    [announce, entries, invalidateData, t, tasks, taskLists],
  );

  // Duplicate a task (flat copy in the same list); land SR focus on the copy
  // once the refetch remounts the list.
  const duplicate = useCallback(
    async (task: Task) => {
      failedFocus.current = null;
      try {
        const created = await duplicateTask(task);
        pendingFocusId.current = lastingKey(created);
        invalidateData();
        const said = t('actions.duplicated', { title: task.title });
        announce(await withWaiting(said, [created], t));
      } catch (err) {
        // A copy that stands in part — without its assignees, say — shows,
        // as on the desktop (decision 277); focus stays on the original,
        // which does not move: it is not set again, which on iOS would speak
        // the row over the failure.
        invalidateData();
        announce(t('mobile.error', { message: writeErrorMessage(err, t) }));
      }
    },
    [announce, invalidateData, t],
  );

  // Toggle a group header (sentinel/synthetic id) or a subtask parent (task id).
  const toggleCollapsed = useCallback(
    (id: string, title: string) => {
      // Folding is the person's own act: the watch after a failure ends.
      failedFocus.current = null;
      const willExpand = collapsed.has(id);
      setCollapsed((prev) => {
        const next = new Set(prev);
        if (next.has(id)) next.delete(id);
        else next.add(id);
        if (id === DONE_GROUP_ID) {
          void AsyncStorage.setItem(DONE_COLLAPSE_KEY, String(next.has(id)));
        } else if (id === DEFERRED_GROUP_ID) {
          void AsyncStorage.setItem(DEFERRED_COLLAPSE_KEY, String(next.has(id)));
        } else if (id === CANCELLED_GROUP_ID) {
          void AsyncStorage.setItem(CANCELLED_COLLAPSE_KEY, String(next.has(id)));
        }
        return next;
      });
      announce(
        willExpand
          ? t('mobile.groupExpanded', { name: title })
          : t('mobile.groupCollapsed', { name: title }),
      );
      // The toggled header/row stays mounted (stable key) — only its children
      // unmount — so TalkBack/VoiceOver retain focus on it. We deliberately do
      // NOT force focus back: refocusing the already-focused node re-speaks its
      // title on iOS and would step on the expanded/collapsed announcement.
    },
    [announce, collapsed, t],
  );

  // ONE dispatcher feeds the SR custom actions AND the sighted long-press menu.
  const runAction = useCallback(
    (entry: Entry, name: string) => {
      const task = entry.task;
      switch (name) {
        case 'toggle':
          void toggleDone(task);
          break;
        case 'edit':
          openEditor(task);
          break;
        case 'delete':
          void removeTask(task);
          break;
        case 'duplicate':
          void duplicate(task);
          break;
        case 'plan':
          openPlan(task);
          break;
        case 'moveCopy':
          openMoveCopy(task);
          break;
        case 'surface':
          void surfaceNow(task);
          break;
        case 'addSubtask':
          addSubtask(task);
          break;
        case 'toggleCollapse':
          toggleCollapsed(task.id, task.title);
          break;
      }
    },
    [
      addSubtask,
      duplicate,
      openEditor,
      openPlan,
      openMoveCopy,
      surfaceNow,
      removeTask,
      toggleCollapsed,
      toggleDone,
    ],
  );

  const taskLabel = (task: Task, colourName: string | null): string => {
    // The shared label interpolates the priority suffix; effort is appended
    // after it (always, regardless of the visual-sizing toggle) so a screen
    // reader always hears the task's effort. effortSuffix is '' for medium.
    const base =
      t('views.tasks.optionLabel', {
        title: task.title,
        state: t(statusI18nKey(task.status)),
        priority: prioritySuffix(tr, task.priority, priorityScale),
        progress: subtaskProgressSuffix(tr, task.id, tasks),
        due: describeDue(task, tr, today, formatDate),
        assignee: assigneeSuffix(tr, task.assignees),
      }) + effortSuffix(tr, task.effort);
    // A bound colour is meaningless to a screen reader as a colour, so announce
    // its label NAME instead — only the task's OWN explicit label is named (an
    // inherited section/list tint is a grouping cue, not a per-task signal).
    const colour = colourName ? t('mobile.colorLabelSuffix', { name: colourName }) : '';
    return base + colour + pendingSuffix(tr, task);
  };

  const renderHeader = (entry: Entry) => {
    const id = entry.task.id;
    const isCollapsed = collapsed.has(id);
    return (
      <Pressable
        key={id}
        ref={(node) => {
          headerTags.current[id] = node ? (findNodeHandle(node) ?? null) : null;
        }}
        accessible
        // A VoiceOver/TalkBack HEADING so the group regions (Backlog / lists /
        // sections / Upcoming / Done) are reachable via the headings rotor —
        // swipe-jump between them instead of scrolling through every task. It
        // still toggles on double-tap (onPress) + announces its expanded/
        // collapsed state (via expandedA11y — RN speaks the iOS state word in
        // English regardless of locale, so we localize it ourselves); a header
        // isn't a "button", so it carries the explicit toggle hint itself rather
        // than relying on the native button hint.
        accessibilityRole="header"
        accessibilityLabel={entry.task.title}
        accessibilityHint={t('mobile.groupHeaderHint')}
        {...(entry.hasChildren
          ? expandedA11y(
              !isCollapsed,
              t(isCollapsed ? 'mobile.collapsedState' : 'mobile.expandedState'),
            )
          : {})}
        onPress={() => toggleCollapsed(id, entry.task.title)}
        style={({ pressed }) => [
          styles.header,
          { paddingLeft: 16 + entry.depth * 16 },
          pressed && styles.rowPressed,
        ]}
      >
        <Text style={styles.twisty} importantForAccessibility="no">
          {isCollapsed ? '▸' : '▾'}
        </Text>
        <Text style={styles.headerTitle} importantForAccessibility="no">
          {entry.task.title}
        </Text>
      </Pressable>
    );
  };

  const renderTask = (entry: Entry) => {
    const task = entry.task;
    const done = task.status === 'completed';
    // Visual tile-size by effort (sighted users), only when the synced pref is
    // on. The scale sits one step above the original mapping (tester
    // feedback), so SMALL is the neutral base size — `effortSizeModifier`
    // returns '' for it and no extra style applies. Purely cosmetic — the
    // effort is always in the row's accessibilityLabel via effortSuffix.
    const effortStyle = effortSizing
      ? effortSizeModifier(task.effort) === 'medium'
        ? styles.taskEffortMedium
        : effortSizeModifier(task.effort) === 'large'
          ? styles.taskEffortLarge
          : null
      : null;
    // The task's resolved colour (own label → section → list) — a coloured dot
    // for sighted users; SR users get the OWN label's name in taskLabel().
    const resolved = resolveTaskColor(task, taskListById, labelsById, sectionColorById);
    const taskHex = resolved.hex ?? undefined;
    const actions = [
      { name: 'toggle', label: done ? t('mobile.reopen') : t('mobile.complete') },
      { name: 'edit', label: t('mobile.rename') },
      { name: 'delete', label: t('mobile.delete') },
      { name: 'duplicate', label: t('mobile.duplicate') },
      { name: 'plan', label: t('mobile.plan') },
      { name: 'moveCopy', label: t('mobile.moveCopy') },
    ];
    // "Bring to backlog" — only for a deferred task (a future resurface date);
    // clearing it pulls the task back into the active backlog now.
    if (task.resurface_date != null) {
      actions.push({ name: 'surface', label: t('chipMenu.bringToBacklog') });
    }
    // Offer "Add subtask" wherever the list's adapter supports subtasks —
    // the same capability gate the desktop TaskDialog uses (absent
    // capabilities default to the cal-core-native subtasks: true; EWS
    // declares false). Vikunja links them via task relations now.
    if (taskListById.get(task.list_id)?.task_capabilities?.subtasks ?? true) {
      actions.push({ name: 'addSubtask', label: t('mobile.addSubtask') });
    }
    if (entry.hasChildren) {
      actions.push({
        name: 'toggleCollapse',
        label: collapsed.has(task.id)
          ? t('views.tasks.expand', { title: task.title })
          : t('views.tasks.collapse', { title: task.title }),
      });
    }
    return (
      <Pressable
        key={lastingKey(task)}
        ref={(node) => {
          rowTags.current[lastingKey(task)] = node ? (findNodeHandle(node) ?? null) : null;
        }}
        accessible
        accessibilityRole="button"
        accessibilityLabel={taskLabel(task, resolved.labelName)}
        accessibilityHint={t('mobile.taskHint')}
        {...(entry.hasChildren
          ? expandedA11y(
              !collapsed.has(task.id),
              t(collapsed.has(task.id) ? 'mobile.collapsedState' : 'mobile.expandedState'),
            )
          : {})}
        accessibilityActions={actions}
        onAccessibilityAction={(event) => runAction(entry, event.nativeEvent.actionName)}
        onPress={() => openEditor(task)}
        // Long-press = the sighted twin of the SR custom actions ("wie Rotor"):
        // the same action list opens as a menu.
        onLongPress={() =>
          setMenu({
            title: task.title,
            actions: actions.map((a) =>
              a.name === 'delete' ? { ...a, destructive: true } : a,
            ),
            onAction: (name) => runAction(entry, name),
          })
        }
        style={({ pressed }) => [
          styles.task,
          effortStyle,
          { marginLeft: entry.depth * 16 },
          pressed && styles.rowPressed,
        ]}
      >
        {/* Sighted tap target to complete/reopen the task. The whole row's
            onPress opens the editor, so the status marker needs its own
            Pressable — otherwise tapping it just opened the editor and there was
            no way to check a task off by sight. SR users use the row's "toggle"
            custom action instead, so this stays out of the accessibility tree. */}
        <Pressable
          accessible={false}
          importantForAccessibility="no"
          onPress={() => void toggleDone(task)}
          hitSlop={10}
          style={({ pressed }) => [styles.taskCheckButton, pressed && styles.rowPressed]}
        >
          <Text style={styles.taskCheck} importantForAccessibility="no">
            {statusMarker(task.status)}
          </Text>
        </Pressable>
        {taskHex != null && (
          <View
            accessible={false}
            importantForAccessibility="no"
            style={[styles.colorDot, { backgroundColor: taskHex }]}
          />
        )}
        <View style={styles.taskBody}>
          <Text
            style={[styles.taskTitle, done && styles.taskTitleDone]}
            importantForAccessibility="no"
          >
            <PendingGlyph item={task} />
            {task.title}
          </Text>
          <Text style={styles.taskMeta} importantForAccessibility="no">
            {describeDue(task, tr, today, formatDate)}
          </Text>
        </View>
      </Pressable>
    );
  };

  return (
    // VoiceOver MAGIC TAP (two-finger double-tap) = the screen's primary
    // create action: a new task (same flow as the toolbar button).
    <MagicTapView style={styles.screen} onMagicTap={newTask}>
      <View style={styles.toolbar}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('mobile.newTaskLabel')}
          onPress={newTask}
          style={({ pressed }) => [styles.button, pressed && styles.buttonPressed]}
        >
          {/* Visible text matches the a11y label — the generic "Add" read
              differently from every other view's specific create wording. */}
          <Text style={styles.buttonText}>{t('mobile.newTaskLabel')}</Text>
        </Pressable>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('mobile.listsButtonLabel')}
          onPress={() => navigation.navigate('Lists')}
          style={({ pressed }) => [styles.ghostButton, pressed && styles.rowPressed]}
        >
          <Text style={styles.ghostButtonText}>{t('mobile.listsButtonLabel')}</Text>
        </Pressable>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.search.title')}
          onPress={() => navigation.navigate('Search')}
          style={({ pressed }) => [styles.ghostButton, pressed && styles.rowPressed]}
        >
          <Text style={styles.ghostButtonText}>{t('toolbar.search')}</Text>
        </Pressable>
        {/* Calendar / Contacts / Settings are now bottom tabs, not toolbar
            buttons — the Tasks toolbar keeps only its own actions (Add + Lists). */}
      </View>

      <View style={styles.groupByBar}>
        <Text style={styles.groupByLabel} aria-hidden>
          {t('views.tasks.groupBy.label')}
        </Text>
        {(['state', 'list'] as const).map((mode) => {
          const selected = groupBy === mode;
          return (
            <Pressable
              key={mode}
              accessibilityRole={selectableRole('radio')}
              accessibilityState={selectableCheckState(selected)}
              accessibilityLabel={`${t('views.tasks.groupBy.label')}: ${t(
                `views.tasks.groupBy.${mode}`,
              )}`}
              onPress={() => changeGroupBy(mode)}
              style={({ pressed }) => [
                styles.groupByOption,
                selected && styles.groupByOptionActive,
                pressed && styles.rowPressed,
              ]}
            >
              <Text
                style={[
                  styles.groupByOptionText,
                  selected && styles.groupByOptionTextActive,
                ]}
                importantForAccessibility="no"
              >
                {t(`views.tasks.groupBy.${mode}`)}
              </Text>
            </Pressable>
          );
        })}
      </View>

      {loading && !hasLoadedRef.current ? (
        <View
          style={styles.center}
          accessible
          accessibilityRole="text"
          accessibilityLabel={t('mobile.loadingLabel')}
        >
          <ActivityIndicator />
          <Text style={styles.muted}>{t('mobile.loading')}</Text>
        </View>
      ) : entries.length === 0 ? (
        <Text ref={emptyRef} accessibilityRole="text" style={styles.muted}>
          {t('mobile.empty')}
        </Text>
      ) : (
        <FlatList
          accessibilityRole="list"
          data={visibleEntries}
          keyExtractor={(entry) => lastingKey(entry.task)}
          renderItem={({ item }) =>
            item.group ? renderHeader(item) : renderTask(item)
          }
          contentContainerStyle={styles.list}
          keyboardShouldPersistTaps="handled"
          refreshControl={
            <RefreshControl refreshing={refreshing} onRefresh={onRefresh} />
          }
          // Virtualization budget mirrors the contacts SectionList: keep the
          // mounted window small so the screen-reader tree stays light even with
          // a few thousand rows; the focus-restoration targets (the adjacent
          // sibling after a delete/complete) sit well inside the window.
          initialNumToRender={20}
          windowSize={11}
          // NOT removeClippedSubviews: detaching off-screen rows from the native
          // view tree breaks BACKWARD VoiceOver/TalkBack navigation — a
          // previous-element swipe from the top of the viewport finds no
          // attached row above and escapes the list into the toolbar (forward
          // works because FlatList renders ahead as VoiceOver scrolls down).
          // windowSize alone keeps the a11y tree bounded; the kept window gives
          // backward swipes a buffer so they reveal earlier rows instead of
          // falling out.
          removeClippedSubviews={false}
        />
      )}

      {/* The long-press action menu (one instance for the whole screen). */}
      <ActionsMenu
        visible={menu != null}
        title={menu?.title ?? ''}
        actions={menu?.actions ?? []}
        onAction={menu?.onAction ?? (() => undefined)}
        onClose={() => setMenu(null)}
      />
    </MagicTapView>
  );
}


/** The focus target meaning the empty-state message, where no row is left:
 *  no task has an empty id. */
const EMPTY_FOCUS = '';

/**
 * The next (or previous) VISIBLE task row to land screen-reader focus on after
 * the row `key` leaves the visible list (deleted, or completed into a collapsed
 * group), each by its `lastingKey`. Excludes the row AND its whole subtree — a
 * parent's subtasks move/cascade away with it, so they're never valid focus
 * targets. Returns `null` when no other visible task remains.
 */
function focusTargetAfterRemoving(entries: Entry[], key: string): string | null {
  const excluded = new Set<string>([key]);
  const idx = entries.findIndex((e) => !e.group && lastingKey(e.task) === key);
  if (idx >= 0) {
    const depth = entries[idx].depth;
    for (let i = idx + 1; i < entries.length; i += 1) {
      if (entries[i].depth <= depth) break;
      if (!entries[i].group) excluded.add(lastingKey(entries[i].task));
    }
  }
  const visible = entries.filter((e) => !e.hidden && !e.group);
  const pos = visible.findIndex((e) => lastingKey(e.task) === key);
  if (pos < 0) return null;
  const keys = visible.map((e) => lastingKey(e.task));
  const survives = (one: string) => !excluded.has(one);
  return keys.slice(pos + 1).find(survives) ?? keys.slice(0, pos).reverse().find(survives) ?? null;
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    toolbar: {
      flexDirection: 'row',
      flexWrap: 'wrap',
      gap: 10,
      paddingHorizontal: 16,
      paddingVertical: 12,
    },
    groupByBar: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 8,
      paddingHorizontal: 16,
      paddingBottom: 8,
    },
    groupByLabel: { fontSize: 14, color: c.textSecondary, marginRight: 4 },
    groupByOption: {
      paddingVertical: chrome(5),
      paddingHorizontal: chrome(11),
      borderRadius: 8,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    groupByOptionActive: { backgroundColor: c.accent, borderColor: c.accent },
    groupByOptionText: { fontSize: 15, fontWeight: '600', color: c.link },
    groupByOptionTextActive: { color: c.textOnAccent },
    list: { gap: chrome(8), padding: chrome(12) },
    button: {
      paddingVertical: chrome(10),
      paddingHorizontal: chrome(13),
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    buttonPressed: { backgroundColor: c.accentPressed },
    buttonText: { fontSize: 15, fontWeight: '700', color: c.textOnAccent },
    ghostButton: {
      paddingVertical: chrome(10),
      paddingHorizontal: chrome(13),
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    ghostButtonText: { fontSize: 15, fontWeight: '600', color: c.link },
    center: { alignItems: 'center', gap: 8, paddingVertical: 24 },
    muted: { fontSize: 15, color: c.textSecondary, padding: 16 },
    header: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 10,
      paddingVertical: 12,
      paddingRight: 16,
      borderRadius: 8,
      backgroundColor: c.surfaceSubtle,
    },
    twisty: { fontSize: 16, width: 18, textAlign: 'center', color: c.textLabel },
    headerTitle: { flex: 1, fontSize: 16, fontWeight: '700', color: c.textPrimary },
    task: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: chrome(10),
      padding: chrome(12),
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    // Effort-driven tile sizing (gated on the visualEffortSizing pref). One
    // step above the original mapping (tester feedback): small uses the base
    // `task` size, medium the former large size, large grew beyond it.
    taskEffortMedium: { paddingVertical: chrome(20), minHeight: chrome(88) },
    taskEffortLarge: { paddingVertical: chrome(28), minHeight: chrome(112) },
    rowPressed: { backgroundColor: c.surfacePressed },
    taskCheckButton: { borderRadius: 8, padding: 4 },
    taskCheck: { fontSize: 20, width: 26, textAlign: 'center', color: c.textPrimary },
    // A small colour dot for the task's bound colour label (sighted users).
    colorDot: {
      width: 12,
      height: 12,
      borderRadius: 6,
      borderWidth: 1,
      borderColor: c.borderOverlay,
    },
    taskBody: { flex: 1 },
    taskTitle: { fontSize: 18, color: c.textPrimary },
    taskTitleDone: { textDecorationLine: 'line-through', color: c.textSecondary },
    taskMeta: { fontSize: 14, color: c.textSecondary, marginTop: 2 },
  });
