import {
  type RefObject,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  type AccessibilityActionEvent,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';

import type {
  PriorityScale,
  StatusPress,
  Task,
  TaskList,
  TaskPriority,
  TaskStatus,
} from '@aperio/shared';
import {
  effortSuffix,
  goesBy,
  isImportantPriority,
  normalPriority,
  pendingSuffix,
  prioritySuffix,
  readErrorMessage,
  lastingKey,
  statusI18nKey,
  statusMarker,
  eventWriteLeftover,
  todayIsoKey,
  writeErrorMessage,
} from '@aperio/shared';

import { createSubtask, deleteTask, getTasks, updateTask } from '../api/client';
import { useListFocusManager } from '../a11y/useListFocusManager';
import { useCacheReload } from '../state/cacheObserver';
import { FAILED_FOCUS_WATCH_MS } from '../state/reviewFocus';
import { canStoreInProgress } from '../state/taskBehaviour';
import { checkOff, setTaskStatusTo } from '../state/taskToggle';
import { subtaskAdded, taskDeleted, withWaiting } from '../state/waitingWords';
import { useThemedStyles, type ThemeColors } from '../theme';
import { showSaid } from '../a11y/said';
import { PendingGlyph } from './PendingGlyph';

// In-editor subtask management — the RN port of the desktop TaskDialog's
// subtasks fieldset (edit mode). Mutations apply IMMEDIATELY (not staged with
// the parent form's Save), matching the desktop: the common case is "tick a
// subtask off mid-edit", which shouldn't be coupled to the parent's other
// unsaved field edits. Every mutation lets the tasks above follow (so a reopened
// child re-opens a completed parent, etc.; the core's `task_status`) and then
// refetches the owning list's snapshot. Screen-reader-first: each row is a
// button (press toggles done) carrying custom actions for in-progress / cancel /
// change-priority / delete — the mobile analogue of the desktop per-row context
// menu, since TalkBack/VoiceOver have no submenu idiom.

const PRIORITY_CYCLE: TaskPriority[] = ['low', 'medium', 'high'];

function nextPriority(p: TaskPriority): TaskPriority {
  const i = PRIORITY_CYCLE.indexOf(p);
  return PRIORITY_CYCLE[(i + 1) % PRIORITY_CYCLE.length];
}

/** dialogs.task.status.* key for a status (camelCased where the value isn't). */
const STATUS_LABEL_KEY: Record<TaskStatus, string> = {
  open: 'open',
  in_progress: 'inProgress',
  completed: 'completed',
  cancelled: 'cancelled',
};


export function SubtaskSection({
  parentTask,
  list,
  priorityScale,
  onChanged,
  onParentSync,
  endWatchRef,
}: {
  /** The task whose children this section manages (the loaded editor task). */
  parentTask: Task;
  /** The parent's owning list (for the `supports_in_progress` capability + the
   *  per-list cascade/auto-date knobs). */
  list: TaskList | undefined;
  /** The user's priority system, read once by the editor above. */
  priorityScale: PriorityScale;
  /** Bump the editor's data version so the underlying list refetches on close. */
  onChanged: () => void;
  /** Report the parent's fresh state after a mutation so the editor adopts a
   *  cascade-derived status (and doesn't revert it on Save). */
  onParentSync?: (parent: Task) => void;
  /** Filled with what ends the watch after a failed delete: the editor calls
   *  it on every act of the person's outside this section, as the task list
   *  ends its own. */
  endWatchRef?: RefObject<(() => void) | null>;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);

  // Full owning-list snapshot — the cascade planners walk it for ancestors, and
  // the children are filtered from it for display.
  const [all, setAll] = useState<Task[]>([]);
  const [newTitle, setNewTitle] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const subtasks = useMemo(
    () => all.filter((tk) => tk.parent_id === parentTask.id),
    [all, parentTask.id],
  );
  const canInProgress = canStoreInProgress(list);

  // Move SR focus to the new/sibling row after add/remove (RN won't on its own).
  const { registerRow, registerAdd, onAdd, onRemove } = useListFocusManager(subtasks.length);

  const announce = (message: string) => AccessibilityInfo.announceForAccessibility(message);

  // A subtask whose delete failed: watched for a moment, as on the task list
  // (`FAILED_FOCUS_WATCH_MS`) — the re-read is served from the host's cache
  // first, and the refresh it starts may still show the delete landed.
  const goneWatch = useRef<{ id: string; index: number; until: number } | null>(null);
  // `onRemove` changes with the row count; read through a ref, so reading
  // again does not depend on it.
  const removed = useRef(onRemove);
  useEffect(() => {
    removed.current = onRemove;
  }, [onRemove]);
  useEffect(() => {
    if (endWatchRef == null) return;
    endWatchRef.current = () => {
      goneWatch.current = null;
    };
    return () => {
      endWatchRef.current = null;
    };
  }, [endWatchRef]);

  /** Read the list's tasks again; the rows read, or `null` when the read
   *  failed (said in the line). A subtask watched after its failed delete
   *  that the rows no longer hold moves focus on, as a delete that worked
   *  does. */
  const reload = useCallback(async (): Promise<Task[] | null> => {
    try {
      const snap = await getTasks(parentTask.list_id);
      setAll(snap);
      const freshParent = snap.find((tk) => goesBy(tk, parentTask.id));
      if (freshParent) onParentSync?.(freshParent);
      const watch = goneWatch.current;
      if (watch != null) {
        if (Date.now() >= watch.until) {
          goneWatch.current = null;
        } else if (!snap.some((tk) => goesBy(tk, watch.id))) {
          goneWatch.current = null;
          removed.current(watch.index);
        }
      }
      return snap;
    } catch (err) {
      // A read: a busy provider says so, never that nothing was changed.
      showSaid(setError, readErrorMessage(err, t));
      return null;
    }
  }, [parentTask.list_id, parentTask.id, onParentSync, t]);

  useEffect(() => {
    void reload();
  }, [reload]);

  // The host's background refresh of the list reaches the editor too: a write
  // that failed but landed shows once the provider says so, as on the desktop.
  const reloadFromCache = useCallback(() => {
    void reload();
  }, [reload]);
  useCacheReload('tasks', reloadFromCache);

  const add = useCallback(async () => {
    const title = newTitle.trim();
    if (!title || busy) return;
    // Every action ends the watch after a failed delete, as on the task list.
    goneWatch.current = null;
    setBusy(true);
    setError(null);
    try {
      const added = await createSubtask({ parent: parentTask, title, today: todayIsoKey() });
      setNewTitle('');
      onAdd();
      await reload();
      onChanged();
      announce(await subtaskAdded(added, t));
    } catch (err) {
      // One that stands in part (a leftover) leaves the field too, so adding
      // again does not make it twice, and the list reads again (decision 277).
      // Mirrors the desktop.
      if (eventWriteLeftover(err)) setNewTitle('');
      void reload();
      onChanged();
      setError(writeErrorMessage(err, t));
      announce(writeErrorMessage(err, t));
    } finally {
      setBusy(false);
    }
  }, [newTitle, busy, parentTask, onAdd, reload, onChanged, t]);

  /** After a press on a subtask's status, also one that failed: the list reads
   *  again, as one that landed in part is real (decision 277). */
  const pressed = useCallback(
    async (press: StatusPress) => {
      await reload();
      onChanged();
      announce(await press.sentence());
    },
    [reload, onChanged],
  );

  const toggle = useCallback(
    async (sub: Task) => {
      goneWatch.current = null;
      const press = await checkOff(sub, t);
      if (press != null) await pressed(press);
    },
    [pressed, t],
  );

  const setStatus = useCallback(
    async (sub: Task, status: TaskStatus) => {
      goneWatch.current = null;
      const said = t('mobile.subtaskStatusSet', {
        title: sub.title,
        status: t(`dialogs.task.status.${STATUS_LABEL_KEY[status]}`),
      });
      await pressed(await setTaskStatusTo(sub, status, t, said));
    },
    [pressed, t],
  );

  // One rotor action, two behaviours. With three levels it walks the scale;
  // with two there is no scale to walk, so it flips the mark — and clearing
  // lands on `medium`, because what the task was before is not recorded.
  const cyclePriority = useCallback(
    async (sub: Task) => {
      goneWatch.current = null;
      const twoLevel = priorityScale === 'two';
      const next = twoLevel
        ? isImportantPriority(sub.priority)
          ? normalPriority()
          : 'high'
        : nextPriority(sub.priority);
      try {
        const saved = await updateTask(
          { ...sub, priority: next },
          { before: sub, mayWait: true },
        );
        await reload();
        onChanged();
        const said = twoLevel
          ? t(
              isImportantPriority(next) ? 'chipMenu.importantSet' : 'chipMenu.importantCleared',
              { title: sub.title },
            )
          : t('mobile.priorityCycled', {
              priority: t(`dialogs.task.priority.${next}`),
            });
        announce(await withWaiting(said, [saved], t));
      } catch (err) {
        // A save whose answer was lost may have landed: the subtasks read
        // again, as on the desktop (277).
        void reload();
        announce(writeErrorMessage(err, t));
      }
    },
    [reload, onChanged, t, priorityScale],
  );

  const remove = useCallback(
    async (sub: Task, index: number) => {
      goneWatch.current = null;
      try {
        const deleted = await deleteTask({ task: sub, today: todayIsoKey() });
        // Its row stays until a deletion that waits goes: so does focus.
        if (deleted.waits == null) onRemove(index);
        await reload();
        onChanged();
        announce(await taskDeleted(deleted, t('dialogs.task.deleted', { title: sub.title }), t));
      } catch (err) {
        // What landed shows (decision 277). A read in the next moments that no
        // longer holds the subtask moves focus on, as a delete that worked does.
        goneWatch.current = { id: sub.id, index, until: Date.now() + FAILED_FOCUS_WATCH_MS };
        await reload();
        onChanged();
        announce(writeErrorMessage(err, t));
      }
    },
    [onRemove, reload, onChanged, t],
  );

  const onAction = (sub: Task, index: number, event: AccessibilityActionEvent) => {
    switch (event.nativeEvent.actionName) {
      case 'toggle':
        void toggle(sub);
        break;
      case 'inprogress':
        void setStatus(sub, 'in_progress');
        break;
      case 'cancel':
        void setStatus(sub, 'cancelled');
        break;
      case 'priority':
        void cyclePriority(sub);
        break;
      case 'delete':
        void remove(sub, index);
        break;
    }
  };

  return (
    <View style={styles.field}>
      <Text style={styles.legend} accessibilityRole="header">
        {t('dialogs.task.subtasks.heading')}
      </Text>

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {subtasks.length === 0 ? (
        <Text style={styles.empty} accessibilityRole="text">
          {t('dialogs.task.subtasks.empty')}
        </Text>
      ) : (
        <View
          accessibilityRole="list"
          accessibilityLabel={t('dialogs.task.subtasks.heading')}
          style={styles.list}
        >
          {subtasks.map((sub, i) => {
            const done = sub.status === 'completed';
            const actions = [
              { name: 'toggle', label: done ? t('mobile.reopen') : t('mobile.complete') },
            ];
            if (canInProgress && sub.status !== 'in_progress') {
              actions.push({ name: 'inprogress', label: t('dialogs.task.status.inProgress') });
            }
            if (sub.status !== 'cancelled') {
              actions.push({ name: 'cancel', label: t('dialogs.task.status.cancelled') });
            }
            actions.push({
              name: 'priority',
              label:
                priorityScale === 'two'
                  ? t('mobile.toggleImportant')
                  : t('mobile.cyclePriority'),
            });
            actions.push({ name: 'delete', label: t('mobile.delete') });
            return (
              <Pressable
                key={lastingKey(sub)}
                ref={registerRow(i)}
                accessible
                accessibilityRole="button"
                accessibilityLabel={
                  t('dialogs.task.subtasks.rowLabel', {
                    title: sub.title,
                    state: t(statusI18nKey(sub.status)),
                    priority: prioritySuffix(t, sub.priority, priorityScale),
                  }) +
                  effortSuffix(t, sub.effort) +
                  pendingSuffix(t, sub)
                }
                accessibilityHint={t('mobile.subtaskRowHint')}
                accessibilityActions={actions}
                onAccessibilityAction={(e) => onAction(sub, i, e)}
                onPress={() => void toggle(sub)}
                style={({ pressed }) => [styles.row, pressed && styles.pressed]}
              >
                <Text style={styles.marker} importantForAccessibility="no">
                  {statusMarker(sub.status)}
                </Text>
                <Text style={styles.rowTitle} importantForAccessibility="no">
                  <PendingGlyph item={sub} />
                  {sub.title}
                </Text>
              </Pressable>
            );
          })}
        </View>
      )}

      <View style={styles.addRow}>
        <TextInput
          style={styles.input}
          value={newTitle}
          onChangeText={(text) => {
            // Typing is an act too: a row that goes now takes no focus.
            goneWatch.current = null;
            setNewTitle(text);
          }}
          placeholder={t('dialogs.task.subtasks.placeholder')}
          accessibilityLabel={t('dialogs.task.subtasks.newAria')}
          editable={!busy}
          returnKeyType="done"
          onSubmitEditing={() => void add()}
        />
        <Pressable
          ref={registerAdd}
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.task.subtasks.addButton')}
          accessibilityState={{ disabled: busy || newTitle.trim() === '' }}
          disabled={busy || newTitle.trim() === ''}
          onPress={() => void add()}
          style={({ pressed }) => [
            styles.addButton,
            pressed && styles.pressed,
            (busy || newTitle.trim() === '') && styles.addButtonDisabled,
          ]}
        >
          <Text style={styles.addButtonText}>{t('dialogs.task.subtasks.addButton')}</Text>
        </Pressable>
      </View>
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    field: { gap: 8 },
    legend: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    empty: { fontSize: 14, color: c.textSecondary },
    list: { gap: 8 },
    row: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 10,
      paddingVertical: 10,
      paddingHorizontal: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    marker: { fontSize: 16, color: c.textSecondary, width: 20, textAlign: 'center' },
    rowTitle: { flex: 1, fontSize: 16, color: c.textPrimary },
    addRow: { flexDirection: 'row', gap: 10, alignItems: 'center' },
    input: {
      flex: 1,
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.background,
    },
    addButton: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    addButtonDisabled: { opacity: 0.5 },
    addButtonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    pressed: { opacity: 0.7 },
    error: { fontSize: 14, fontWeight: '600', color: c.danger },
  });
