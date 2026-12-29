import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  type Became,
  type CarryOverDefault,
  containerOffers,
  placesFor,
  type Section,
  sectionsUnread,
  type TaskListOverride,
} from '@aperio/shared';
import {
  AccessibilityInfo,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';

import { useListFocusManager } from '../a11y/useListFocusManager';
import { ColorLabelSelect } from '../components/ColorLabelSelect';
import { FormScrollView } from '../components/FormScrollView';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { SoundSelect } from '../components/SoundSelect';
import { SwitchRow } from '../components/SwitchRow';
import type { RootStackScreenProps } from '../navigation/types';
import { useSound } from '../state/useCalendarSettings';
import { useActing } from '../state/useContainerActions';
import { useTaskStore } from '../state/taskStoreContext';
import { useThemedStyles, type ThemeColors } from '../theme';
import { sayAfterFocusMoveEverywhere, showSaid } from '../a11y/said';
import { useListedSections } from '../state/useSections';
import { useSetSetting, useSettings } from '../state/useSettings';

/** Tri-state mapping for a per-list boolean override: undefined = inherit the
 *  global, true = on, false = off. */
type TriState = 'inherit' | 'on' | 'off';
const toTri = (v: boolean | undefined): TriState =>
  v === undefined ? 'inherit' : v ? 'on' : 'off';
const fromTri = (s: TriState): boolean | undefined =>
  s === 'inherit' ? undefined : s === 'on';

// Manage a single task list: its name, its colour, where it stands, its sections, and
// deleting it. The core says what this list offers of it (`containerOffers`), asks, writes,
// and says what became of it.
//
// Screen-reader-first: the parent picker is a collapsed one-stop picker (selecting
// an option reparents immediately); each section is its own row with Rename +
// Delete; add/remove/rename move SR focus via useListFocusManager; results
// announced.

const TOP_LEVEL = '__top__';

export default function ListEditorModal({
  route,
  navigation,
}: RootStackScreenProps<'ListEditor'>) {
  const { listId } = route.params;
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const {
    taskLists,
    refreshTaskLists,
    invalidateData,
    colorLabels,
  } = useTaskStore();

  const list = taskLists.find((l) => l.id === listId);
  const listed = useListedSections(listId).value;
  const sections = useMemo(() => listed?.sections ?? [], [listed]);
  const unread = sectionsUnread(listed, t);

  const [newSectionName, setNewSectionName] = useState('');
  // What is typed for its name; none while the field shows the one it has.
  const [typedName, setTypedName] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editingName, setEditingName] = useState('');
  // The section being edited also carries its colour ('' = none).
  const [editingColor, setEditingColor] = useState('');
  const { actions, busy, error, act, ask } = useActing();
  // This list's default reminder sound (§14.4 container level), host-local +
  // inheritable. Offered for every list since the sound pref applies to any
  // container's reminders.
  const sound = useSound({ of: 'task_list', id: listId });
  // What this list has of its own; what it has not, it takes from the settings.
  const { listOverrides, finishedInCalendar } = useSettings();
  const own = listOverrides[listId] ?? {};
  const set = useSetSetting();
  const setOwn = (change: TaskListOverride) =>
    set({ set: 'listOverride', to: { listId, own: { ...own, ...change } } });

  // Index of the row currently being renamed, so SR focus can be restored to it
  // on Save/Cancel (a rename doesn't change the row count, so the focus
  // manager's count-keyed effect won't fire on its own).
  const renameIndex = useRef<number | null>(null);
  const pendingRenameFocus = useRef<number | null>(null);

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  // Beside the sections the line stands; here it is said, behind what the opening says.
  useEffect(() => {
    if (unread != null) showSaid(() => {}, unread, unread, true);
  }, [unread]);

  const isOwn = list?.account_id === 'local';
  const offers = useMemo(() => (list ? containerOffers('tasks', list) : []), [list]);
  const name = list?.name ?? '';
  const at = useMemo(() => ({ kind: 'tasks' as const, id: listId, name }), [listId, name]);

  // Where it stands, and wherever else it can go.
  const parentId = list?.parent_id ?? null;
  const parentOptions = useMemo(() => {
    const below = new Set([parentId, ...placesFor(listId, taskLists).below]);
    return [
      { value: TOP_LEVEL, label: t('sidebar.menu.moveToTopLevel') },
      ...taskLists
        .filter((other) => below.has(other.id))
        .map((other) => ({ value: other.id, label: other.name })),
    ];
  }, [listId, parentId, t, taskLists]);

  /** Shows the lists as they are now and says what became of it. Answers whether it stands. */
  const finish = useCallback(
    async (acting: Promise<Became | null>) => {
      const told = await acting;
      if (told === null) return false;
      // It stands, whatever becomes of the look at it.
      await refreshTaskLists().catch(() => {});
      invalidateData();
      if (told.said !== '') announce(told.said);
      return true;
    },
    [announce, invalidateData, refreshTaskLists],
  );
  const moveTo = (value: string) =>
    finish(act(() => actions.moveList(at, value === TOP_LEVEL ? null : value)));
  const setColour = (label: string) => finish(act(() => actions.colour(at, label || null)));
  const renameList = async () => {
    if (typedName === null) return;
    if (await finish(act(() => actions.rename(at, typedName)))) setTypedName(null);
  };

  const focus = useListFocusManager(sections.length);

  // Restore SR focus to the renamed row once it reverts from the TextInput back
  // to its name Text (editingId cleared) — the count is unchanged so the focus
  // manager's own effect won't fire.
  useEffect(() => {
    if (editingId !== null) return;
    const i = pendingRenameFocus.current;
    if (i == null) return;
    pendingRenameFocus.current = null;
    focus.focusRow(i);
  }, [editingId, focus]);

  // The one just made gets the focus, wherever its name puts it.
  const [madeId, setMadeId] = useState<string | null>(null);
  useEffect(() => {
    const index = madeId == null ? -1 : sections.findIndex(({ id }) => id === madeId);
    if (index < 0) return;
    setMadeId(null);
    focus.focusRow(index);
  }, [madeId, sections, focus]);

  const addSection = useCallback(async () => {
    const section = { list_id: listId, name: newSectionName };
    const told = await act(() => actions.saveSection(section));
    if (told === null) return;
    setNewSectionName('');
    setMadeId(told.answer?.section?.id ?? null);
    invalidateData();
    sayAfterFocusMoveEverywhere(told.said);
  }, [act, actions, invalidateData, listId, newSectionName]);

  const saveRename = useCallback(async () => {
    const before = sections.find((s) => s.id === editingId);
    if (before == null) return;
    const section = { list_id: listId, before, name: editingName, colour: editingColor || null };
    const told = await act(() => actions.saveSection(section));
    if (told === null) return;
    pendingRenameFocus.current = renameIndex.current;
    setEditingId(null);
    invalidateData();
    sayAfterFocusMoveEverywhere(told.said);
  }, [act, actions, editingColor, editingId, editingName, invalidateData, listId, sections]);

  const cancelRename = useCallback(() => {
    pendingRenameFocus.current = renameIndex.current;
    setEditingId(null);
  }, []);

  const removeSection = useCallback(
    async (section: Section, index: number) => {
      focus.onRemove(index);
      const told = await ask((asker) => actions.removeSection(section, asker));
      if (told === null) {
        focus.forget();
        return;
      }
      invalidateData();
      sayAfterFocusMoveEverywhere(told.said);
    },
    [actions, ask, focus, invalidateData],
  );

  const removeList = async () => {
    if (await finish(ask((asker) => actions.remove(at, asker)))) navigation.goBack();
  };

  if (list == null) {
    // The list was deleted (e.g. from another device's sync) while this modal
    // was open — nothing to manage.
    return (
      <View style={styles.screen}>
        <Text style={styles.muted} accessibilityRole="text">
          {t('mobile.noLists')}
        </Text>
      </View>
    );
  }

  return (
    <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
      <Text style={styles.title} accessibilityRole="header">
        {list.name}
      </Text>

      {error != null && (
        <Text
          style={styles.error}
          accessibilityRole="text"
          accessibilityLiveRegion="assertive"
        >
          {error}
        </Text>
      )}

      {/* The name of an account's list goes to its provider, or stands on this device
          only; an empty one gives it back the one it has there. */}
      <Text style={styles.heading} accessibilityRole="header">
        {t('mobile.renameListLabel')}
      </Text>
      <View style={styles.addRow}>
        <TextInput
          style={styles.input}
          value={typedName ?? list.name}
          onChangeText={setTypedName}
          accessibilityLabel={t('mobile.renameListLabel')}
          accessibilityHint={isOwn ? undefined : t('mobile.emptyNameHint')}
          editable={!busy}
          returnKeyType="done"
          onSubmitEditing={() => void renameList()}
        />
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ disabled: busy }}
          accessibilityLabel={t('mobile.rename')}
          disabled={busy}
          onPress={() => void renameList()}
          style={({ pressed }) => [styles.addButton, pressed && styles.pressed]}
        >
          <Text style={styles.addButtonText}>{t('mobile.rename')}</Text>
        </Pressable>
      </View>
      {!isOwn && (
        <Text style={styles.muted} importantForAccessibility="no" accessibilityElementsHidden>
          {t('mobile.emptyNameHint')}
        </Text>
      )}

      {/* Where it stands, once there is another list to go below. */}
      {offers.includes('move') && parentOptions.length > 1 && (
        <SelectFieldButton
          label={t('sidebar.menu.moveUnder')}
          value={parentId ?? TOP_LEVEL}
          options={parentOptions}
          onChange={(value) => void moveTo(value)}
          disabled={busy}
        />
      )}

      {/* Real swatches for sighted users, and the name for the screen reader. */}
      <ColorLabelSelect
        value={list.color_label ?? ''}
        labels={colorLabels}
        onChange={(id) => void setColour(id)}
        disabled={busy}
      />

      {/* Default reminder sound (§14.4 container level) — System / Silent / use
          the global default. Host-local + inheritable. */}
      {!sound.loading && (
        <SoundSelect
          label={t('reminders.sound.label')}
          value={sound.value}
          allowInherit
          onChange={sound.save}
          disabled={busy}
        />
      )}

      {/* Show completed tasks from THIS list on the calendar surfaces
          (Day/Week/Month) — host-local, default hide. Mobile twin of the
          desktop's per-list "show completed in calendar" toggle. Native switch
          so VoiceOver announces the on/off change on toggle. */}
      <SwitchRow
        label={t('sidebar.menu.showCompletedInCalendar')}
        value={finishedInCalendar.includes(listId)}
        onToggle={() =>
          set({
            set: 'finishedInCalendar',
            to: { listId, shown: !finishedInCalendar.includes(listId) },
          })
        }
        disabled={busy}
      />

      {/* Per-list task-behaviour overrides (§ Settings → Tasks "Per task list"):
          override the global status-coupling / auto-date / carry-over for THIS
          list. "Global default" inherits. Applies to the check-off path + the
          day-start checkers on every device (synced). */}
      <Text style={styles.heading} accessibilityRole="header">
        {t('dialogs.tasks.perList.heading')}
      </Text>
      <SelectFieldButton<TriState>
        label={t('dialogs.tasks.perList.cascade')}
        value={toTri(own.cascade)}
        options={[
          { value: 'inherit', label: t('dialogs.tasks.perList.inherit') },
          { value: 'on', label: t('dialogs.tasks.perList.on') },
          { value: 'off', label: t('dialogs.tasks.perList.off') },
        ]}
        onChange={(v) => setOwn({ cascade: fromTri(v) })}
        disabled={busy}
      />
      <SelectFieldButton<TriState>
        label={t('dialogs.tasks.perList.autoDate')}
        value={toTri(own.autoDate)}
        options={[
          { value: 'inherit', label: t('dialogs.tasks.perList.inherit') },
          { value: 'on', label: t('dialogs.tasks.perList.on') },
          { value: 'off', label: t('dialogs.tasks.perList.off') },
        ]}
        onChange={(v) => setOwn({ autoDate: fromTri(v) })}
        disabled={busy}
      />
      <SelectFieldButton<string>
        label={t('dialogs.tasks.perList.carryOver')}
        value={own.carryOverDefault ?? 'inherit'}
        options={[
          { value: 'inherit', label: t('dialogs.tasks.perList.inherit') },
          { value: 'ask', label: t('dialogs.tasks.carryOverDefault.options.ask') },
          { value: 'today', label: t('dialogs.tasks.carryOverDefault.options.today') },
          { value: 'backlog', label: t('dialogs.tasks.carryOverDefault.options.backlog') },
        ]}
        onChange={(v) =>
          setOwn({
            carryOverDefault: v === 'inherit' ? undefined : (v as CarryOverDefault),
          })
        }
        disabled={busy}
      />

      {/* Who a shared list is shared with has a screen of its own (§9.7). */}
      {offers.includes('members') && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`${t('mobile.manageMembersLabel')}: ${list.name}`}
          onPress={() =>
            navigation.navigate('TaskMembers', { listId, listName: list.name })
          }
          style={({ pressed }) => [styles.manageMembersButton, pressed && styles.pressed]}
        >
          <Text style={styles.manageMembersText}>{t('mobile.manageMembersLabel')}</Text>
        </Pressable>
      )}

      {offers.includes('sections') && (
        <>
          <Text style={styles.heading} accessibilityRole="header">
            {t('mobile.sectionsHeading')}
          </Text>

          <View style={styles.addRow}>
            <TextInput
              style={styles.input}
              value={newSectionName}
              onChangeText={setNewSectionName}
              placeholder={t('dialogs.task.section.namePlaceholder')}
              accessibilityLabel={t('dialogs.task.section.newLabel')}
              editable={!busy}
              returnKeyType="done"
              onSubmitEditing={() => void addSection()}
            />
            <Pressable
              ref={focus.registerAdd}
              accessibilityRole="button"
              accessibilityState={{ disabled: busy }}
              accessibilityLabel={t('dialogs.task.section.addAction')}
              disabled={busy}
              onPress={() => void addSection()}
              style={({ pressed }) => [styles.addButton, pressed && styles.pressed]}
            >
              <Text style={styles.addButtonText}>
                {t('dialogs.task.section.create')}
              </Text>
            </Pressable>
          </View>

          {unread != null && (
            <Text style={styles.muted} accessibilityRole="text" accessibilityLiveRegion="polite">
              {unread}
            </Text>
          )}
          {sections.length === 0 && unread == null ? (
            <Text style={styles.muted} accessibilityRole="text">
              {t('dialogs.task.noSection')}
            </Text>
          ) : (
            sections.map((section, index) => {
              // A swatch for sighted users, and the name on the row's accessible label.
              const colour = section.color_label
                ? colorLabels.find((l) => l.id === section.color_label)
                : undefined;
              return editingId === section.id ? (
                <View key={section.id} style={styles.sectionEditPanel}>
                  <TextInput
                    style={styles.input}
                    value={editingName}
                    onChangeText={setEditingName}
                    accessibilityLabel={t('dialogs.task.section.renameLabel')}
                    editable={!busy}
                    autoFocus
                    returnKeyType="done"
                    onSubmitEditing={() => void saveRename()}
                  />
                  <ColorLabelSelect
                    value={editingColor}
                    labels={colorLabels}
                    onChange={setEditingColor}
                    disabled={busy}
                  />
                  <View style={styles.editButtons}>
                    <Pressable
                      accessibilityRole="button"
                      accessibilityState={{ disabled: busy }}
                      accessibilityLabel={t('dialogs.task.section.save')}
                      disabled={busy}
                      onPress={() => void saveRename()}
                      style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                    >
                      <Text style={styles.smallButtonText}>
                        {t('dialogs.task.section.save')}
                      </Text>
                    </Pressable>
                    <Pressable
                      accessibilityRole="button"
                      accessibilityLabel={t('dialogs.task.section.cancel')}
                      onPress={cancelRename}
                      style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                    >
                      <Text style={styles.smallButtonText}>
                        {t('dialogs.task.section.cancel')}
                      </Text>
                    </Pressable>
                  </View>
                </View>
              ) : (
                <View key={section.id} style={styles.sectionRow}>
                  {colour != null && (
                    <View
                      accessible={false}
                      importantForAccessibility="no"
                      style={[styles.colorDot, { backgroundColor: colour.hex }]}
                    />
                  )}
                  <Text
                    ref={focus.registerRow(index)}
                    style={styles.sectionName}
                    accessibilityRole="text"
                    accessibilityLabel={
                      colour != null
                        ? `${section.name}${t('mobile.colorLabelSuffix', { name: colour.name })}`
                        : undefined
                    }
                  >
                    {section.name}
                  </Text>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityState={{ disabled: busy }}
                    accessibilityLabel={`${t('mobile.edit')}: ${section.name}`}
                    disabled={busy}
                    onPress={() => {
                      renameIndex.current = index;
                      setEditingId(section.id);
                      setEditingName(section.name);
                      setEditingColor(section.color_label ?? '');
                    }}
                    style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.smallButtonText}>{t('mobile.edit')}</Text>
                  </Pressable>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityState={{ disabled: busy }}
                    accessibilityLabel={`${t('dialogs.task.section.delete')}: ${section.name}`}
                    disabled={busy}
                    onPress={() => void removeSection(section, index)}
                    style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
                  >
                    <Text style={styles.smallButtonText}>
                      {t('dialogs.task.section.delete')}
                    </Text>
                  </Pressable>
                </View>
              );
            })
          )}
        </>
      )}

      {offers.includes('delete') && (
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ disabled: busy }}
          accessibilityLabel={t('dialogs.confirm.deleteTaskListTitle')}
          disabled={busy}
          onPress={() => void removeList()}
          style={({ pressed }) => [styles.deleteButton, pressed && styles.pressed]}
        >
          <Text style={styles.deleteButtonText}>
            {t('dialogs.confirm.deleteTaskListTitle')}
          </Text>
        </Pressable>
      )}
    </FormScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 16 },
    title: { fontSize: 22, fontWeight: '700', color: c.textPrimary },
    heading: { fontSize: 17, fontWeight: '700', color: c.textLabel },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
    muted: { fontSize: 15, color: c.textSecondary },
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
      backgroundColor: c.surface,
    },
    addButton: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      backgroundColor: c.accent,
    },
    addButtonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    sectionRow: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 10,
      paddingVertical: 8,
    },
    // Edit mode stacks the name field, the colour picker and the buttons.
    sectionEditPanel: { gap: 10, paddingVertical: 8 },
    editButtons: { flexDirection: 'row', gap: 10 },
    // The section's bound colour (sighted users); subtle border keeps light
    // colours visible. Matches the task/event/list row dot.
    colorDot: {
      width: 12,
      height: 12,
      borderRadius: 6,
      borderWidth: 1,
      borderColor: c.borderOverlay,
    },
    sectionName: { flex: 1, fontSize: 17, color: c.textPrimary },
    smallButton: {
      paddingVertical: 10,
      paddingHorizontal: 12,
      borderRadius: 8,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    smallButtonText: { fontSize: 15, fontWeight: '600', color: c.accent },
    manageMembersButton: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    manageMembersText: { fontSize: 16, fontWeight: '700', color: c.accent },
    pressed: { opacity: 0.7 },
    deleteButton: {
      marginTop: 8,
      paddingVertical: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
      alignItems: 'center',
    },
    deleteButtonText: { fontSize: 16, fontWeight: '700', color: c.danger },
  });
