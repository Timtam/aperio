import {
  type Dispatch,
  type RefObject,
  type SetStateAction,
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
  Task,
  TaskList,
  TaskPriority,
  TaskStatus,
  TaskTold,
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
} from '@aperio/shared';

import { getTasks } from '../api/client';
import { useListFocusManager } from '../a11y/useListFocusManager';
import { useCacheReload } from '../state/cacheObserver';
import { FAILED_FOCUS_WATCH_MS } from '../state/reviewFocus';
import { checkOff } from '../state/taskToggle';
import { useTaskActions } from '../state/useTaskActions';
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

export function SubtaskSection({
  parentTask,
  list,
  priorityScale,
  onChanged,
  onParentSync,
  endWatchRef,
  newTitle,
  onNewTitle,
  isSaving,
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
  /** The title typed for another subtask, which the editor asks about when it is left. */
  newTitle: string;
  onNewTitle: Dispatch<SetStateAction<string>>;
  /** While the editor saves nothing is added: that may move the task, or close the editor. */
  isSaving: boolean;
}) {
  const { t } = useTranslation();
  const { addSubtask, begin, change, press, remove } = useTaskActions();
  const styles = useThemedStyles(makeStyles);

  // Full owning-list snapshot — the cascade planners walk it for ancestors, and
  // the children are filtered from it for display.
  const [all, setAll] = useState<Task[]>([]);
  const [busy, setBusy] = useState(false);
  const cannotAdd = busy || isSaving || newTitle.trim() === '';
  const [error, setError] = useState<string | null>(null);

  const subtasks = useMemo(
    () => all.filter((tk) => tk.parent_id === parentTask.id),
    [all, parentTask.id],
  );
  const canInProgress = list?.task_capabilities?.supports_in_progress ?? true;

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
    if (!title || busy || isSaving) return;
    // Every action ends the watch after a failed delete, as on the task list.
    goneWatch.current = null;
    setBusy(true);
    setError(null);
    // Out of the field at once, and nothing a save would create again. One that
    // stands in part stays out, so adding again does not make it twice (decision
    // 277).
    onNewTitle('');
    const { said, stands } = await addSubtask(parentTask, title);
    if (stands === 'nothing') onNewTitle((next) => (next === '' ? title : next));
    // Focus on its row would be read over what is missing.
    if (stands === 'whole') onAdd();
    await reload();
    onChanged();
    if (stands !== 'whole') setError(said);
    announce(said);
    setBusy(false);
  }, [newTitle, onNewTitle, busy, isSaving, parentTask, addSubtask, onAdd, reload, onChanged]);

  /** After a write to a subtask, also one that failed: the list reads again, as
   *  one that landed in part is real (decision 277). */
  const tell = useCallback(
    async (writing: Promise<TaskTold | null>) => {
      goneWatch.current = null;
      const told = await writing;
      if (told === null) return;
      await reload();
      onChanged();
      if (told.said !== '') announce(told.said);
    },
    [reload, onChanged],
  );

  const toggle = useCallback((sub: Task) => tell(checkOff(sub, { press })), [press, tell]);

  const setStatus = useCallback(
    (sub: Task, status: TaskStatus) => tell(press(sub, status)),
    [press, tell],
  );

  // One rotor action, two behaviours. With three levels it walks the scale;
  // with two there is no scale to walk, so it flips the mark — and clearing
  // lands on `medium`, because what the task was before is not recorded.
  const cyclePriority = useCallback(
    (sub: Task) => {
      const flipped = isImportantPriority(sub.priority) ? normalPriority() : 'high';
      const to = priorityScale === 'two' ? flipped : nextPriority(sub.priority);
      return tell(change(sub, { change: 'priority', to }));
    },
    [change, tell, priorityScale],
  );

  const removeSub = useCallback(
    async (sub: Task, index: number) => {
      const asker = begin();
      if (asker === null) return;
      goneWatch.current = null;
      const told = await remove(sub, asker);
      if (told === null) return;
      if (told.stands === 'nothing') {
        // A read in the next moments that no longer holds the subtask moves
        // focus on, as a delete that worked does.
        goneWatch.current = { id: sub.id, index, until: Date.now() + FAILED_FOCUS_WATCH_MS };
      } else if (told.task === null) {
        // Its row stays until a deletion that waits goes: so does focus.
        onRemove(index);
      }
      await reload();
      onChanged();
      announce(told.said);
    },
    [begin, remove, onRemove, reload, onChanged],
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
        void removeSub(sub, index);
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
            onNewTitle(text);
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
          accessibilityState={{ disabled: cannotAdd }}
          disabled={cannotAdd}
          onPress={() => void add()}
          style={({ pressed }) => [
            styles.addButton,
            pressed && styles.pressed,
            cannotAdd && styles.addButtonDisabled,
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
