import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  canAssignSection,
  canEditSections,
  readErrorMessage,
  sectionAtFirst,
  sectionsUnread,
} from '@aperio/shared';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';

import type { Task } from '@aperio/shared';
import { isSeriesOccurrence } from '@aperio/shared';

import { Calendar, listCalendars } from '../api/calendar';
import {
  getTaskById,
  taskFamily,
} from '../api/client';
import { CloseOnlyNotice } from '../components/CloseOnlyNotice';
import { FormScrollView } from '../components/FormScrollView';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { SegmentedSelect } from '../components/SegmentedSelect';
import { useCancelHeader } from '../components/useCancelHeader';
import { useBringEvent } from '../state/useBringEvent';
import { useShown } from '../state/visibility';
import { useTaskStore } from '../state/taskStoreContext';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import type { RootStackScreenProps } from '../navigation/types';
import { useThemedStyles, type ThemeColors } from '../theme';
import { showSaid } from '../a11y/said';
import { useContainerActions } from '../state/useContainerActions';
import { useListedSections } from '../state/useSections';
import { useHomes } from '../state/useHomes';
import { useTaskActions } from '../state/useTaskActions';

// Move / copy a task to another list or an event to another calendar — the RN
// port of the desktop MoveCopyDialog. Subtasks always travel with their parent
// (the app treats a split family as impossible), so there's no opt-out — just a
// one-line info so an N-row mutation isn't a surprise. A move into the same
// container is a no-op the user can still confirm. Screen-reader-first: mode +
// scope as segmented controls, the target as a labelled radio list with the
// current container marked.


export default function MoveCopyModal({
  route,
  navigation,
}: RootStackScreenProps<'MoveCopy'>) {
  const params = route.params;
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { taskLists, selectedTaskListIds, invalidateData } = useTaskStore();

  const [task, setTask] = useState<Task | null>(null);
  /** How many go along, for the line that says so. */
  const [subtasks, setSubtasks] = useState(0);
  const [calendars, setCalendars] = useState<Calendar[]>([]);
  const [chosenMode, setMode] = useState<'move' | 'copy'>('move');
  const [scope, setScope] = useState<'occurrence' | 'series'>('occurrence');
  // What a move or a copy left that doing it again would write twice: a new
  // series that may stand (210), a task without one of its follow-up steps
  // (273), an original that is still there (277). Said in
  // place of the form, focused, with only Close.
  const { notice, showNotice } = useCloseOnlyNotice();
  // Every way out of the notice is its Close, as in the editor's: the header
  // button says Close, not Cancel — nothing is cancelled any more — and the
  // swipe is off (set with the header, below).
  const closeNotice = useCallback(() => navigation.goBack(), [navigation]);
  const [pickedContainerId, setTargetContainerId] = useState(
    params.kind === 'task' ? params.listId : params.event.calendar_id,
  );
  /** The section inside the target list; `''` is "no section". */
  const [targetSectionId, setTargetSectionId] = useState('');
  /** Non-null while the "new section" name box is open. */
  const [sectionDraft, setSectionDraft] = useState<string | null>(null);
  /** A failed "new section", said at its field: the next try clears it, and
   *  the move's own failure is not touched. */
  const [sectionError, setSectionError] = useState<string | null>(null);
  const sectionBusy = useRef(false);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  // The header: Cancel; Close while the notice is up; and while a move or
  // copy runs the screen is not left (210), as the desktop's dialog is not
  // closed: a write left behind would run unseen, and a series it left that
  // may stand would never be said on screen.
  useCancelHeader(navigation, 'mobile.cancel', {
    writing: submitting,
    close: notice != null ? closeNotice : undefined,
  });

  const initialContainerId =
    params.kind === 'task' ? params.listId : params.event.calendar_id;
  const isRecurringOccurrence =
    params.kind === 'event' && isSeriesOccurrence(params.event);

  // From where Aperio cannot write to, a copy only, into where it can: the
  // first such stands chosen until the user picks another (as on the desktop).
  const sources = params.kind === 'event' ? calendars : taskLists;
  const sourceReadOnly =
    sources.find((source) => source.id === initialContainerId)?.read_only === true;
  const shownCalendars = useShown('calendars', calendars).ids;
  const calendarHomes = useHomes('calendars', calendars, shownCalendars);
  const listHomes = useHomes('tasks', taskLists, selectedTaskListIds);
  const homes = params.kind === 'task' ? listHomes : calendarHomes;
  const containerOptions = useMemo(() => {
    const offered = homes.offered(sourceReadOnly ? undefined : initialContainerId);
    return offered.map(({ id, name }) => ({
      value: id,
      label: id === initialContainerId ? `${name} ${t('dialogs.moveCopy.currentSuffix')}` : name,
    }));
  }, [homes, sourceReadOnly, initialContainerId, t]);
  const mode = sourceReadOnly ? 'copy' : chosenMode;
  const targetContainerId =
    sourceReadOnly && !containerOptions.some((o) => o.value === pickedContainerId)
      ? (containerOptions[0]?.value ?? '')
      : pickedContainerId;
  // Nowhere to put the copy: nothing Aperio can write to is offered.
  const noTarget = sourceReadOnly && containerOptions.length === 0;

  // Load: a task is re-fetched by id (+ how many subtasks it has); event surfaces just
  // need the calendar list (the event itself rode in via params).
  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        if (params.kind === 'task') {
          const loaded = await getTaskById(params.taskId, params.listId);
          if (cancelled) return;
          if (loaded == null) {
            setError(t('mobile.taskMissing'));
            AccessibilityInfo.announceForAccessibility(t('mobile.taskMissing'));
            return;
          }
          setTask(loaded);
          // The move reads them itself, and says what fails.
          const family = await taskFamily(loaded).catch(() => []);
          if (!cancelled) setSubtasks(family.length);
        } else {
          const cals = await listCalendars();
          if (!cancelled) setCalendars(cals);
        }
      } catch (err) {
        if (!cancelled) showSaid(setError, readErrorMessage(err, t));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [params, t]);

  // Sections belong to the TARGET list: what is being chosen is where the
  // task lands, not where it came from.
  const targetList = useMemo(
    () => taskLists.find((l) => l.id === targetContainerId),
    [taskLists, targetContainerId],
  );
  const sectionsEnabled =
    params.kind === 'task' && canAssignSection(targetList);
  const sectionsManageable = sectionsEnabled && canEditSections(targetList);

  // A section id means something only inside its own list, so switching the
  // target drops the choice rather than carrying a stale one across.
  const ownSectionId = sectionAtFirst(task, targetContainerId);
  useEffect(() => setTargetSectionId(ownSectionId), [targetContainerId, ownSectionId]);
  useEffect(() => {
    setSectionDraft(null);
    setSectionError(null);
  }, [targetContainerId]);
  const listed = useListedSections(sectionsEnabled ? targetContainerId : null).value;
  const unread = sectionsUnread(listed, t);

  /**
   * Make a section in the target list and select it.
   *
   * Immediate, like the editor's: the section is a real row the moment it is
   * named, and the move that follows files into it.
   */
  const { saveSection } = useContainerActions();
  const createTargetSection = useCallback(async () => {
    // One at a time: a second press while the first is on its way would make
    // the section twice.
    if (sectionBusy.current) return;
    // Named nothing: left again.
    if (!sectionDraft?.trim()) {
      setSectionDraft(null);
      return;
    }
    sectionBusy.current = true;
    setSectionError(null);
    const saving = saveSection({ list_id: targetContainerId, name: sectionDraft });
    const { said, stands, answer } = await saving;
    sectionBusy.current = false;
    if (answer?.section) setTargetSectionId(answer.section.id);
    if (stands !== 'nothing') setSectionDraft(null);
    if (stands !== 'whole') setSectionError(said);
    AccessibilityInfo.announceForAccessibility(
      stands === 'whole' ? said : t('mobile.error', { message: said }),
    );
  }, [sectionDraft, targetContainerId, saveSection, t]);

  const sectionOptions = useMemo(
    () => [
      { value: '', label: t('dialogs.task.noSection') },
      ...(listed?.sections ?? []).map(({ id, name }) => ({ value: id, label: name })),
    ],
    [listed, t],
  );

  const noTargetWords =
    params.kind === 'event' ? 'dialogs.moveCopy.noTarget' : 'dialogs.moveCopy.noTargetList';

  const itemTitle = params.kind === 'task' ? (task?.title ?? '') : params.event.title;

  const modeOptions = useMemo(
    () => [
      { value: 'move' as const, label: t('dialogs.moveCopy.modeMove') },
      { value: 'copy' as const, label: t('dialogs.moveCopy.modeCopy') },
    ],
    [t],
  );
  const scopeOptions = useMemo(
    () => [
      { value: 'occurrence' as const, label: t('dialogs.moveCopy.scopeOccurrence') },
      { value: 'series' as const, label: t('dialogs.moveCopy.scopeSeries') },
    ],
    [t],
  );

  const { begin, copy, move } = useTaskActions();
  const bringEvent = useBringEvent();
  const submit = useCallback(async () => {
    // One write at a time: a second press while a copy is on its way would
    // write it twice.
    if (submitting) return;
    setError(null);
    if (!targetContainerId) {
      const message = t(noTarget ? noTargetWords : 'dialogs.moveCopy.targetRequired');
      setError(message);
      AccessibilityInfo.announceForAccessibility(message);
      return;
    }
    const goesNowhere =
      targetContainerId === initialContainerId &&
      (!sectionsEnabled || targetSectionId === ownSectionId);
    if (mode === 'move' && goesNowhere) {
      navigation.goBack(); // same container and section — a confirmable no-op
      return;
    }
    const bring = async () => {
      if (params.kind === 'event') {
        const onlyThis = scope === 'occurrence';
        return bringEvent(params.event, { way: mode, into: targetContainerId, onlyThis });
      }
      const asker = task && begin();
      if (!asker) return null;
      const section_id = sectionsEnabled ? targetSectionId || null : null;
      const family = { task, target: { list_id: targetContainerId, section_id } };
      return mode === 'move' ? move(family, asker) : copy(family, asker);
    };
    setSubmitting(true);
    const told = await bring();
    setSubmitting(false);
    // Not as it was asked: the screen stays, for another place.
    if (told === null) return;
    invalidateData();
    if (told.stands === 'partly') {
      showNotice(told.said);
      return;
    }
    AccessibilityInfo.announceForAccessibility(told.said);
    if (told.stands === 'nothing') setError(told.said);
    else navigation.goBack();
  }, [
    targetContainerId,
    noTarget,
    noTargetWords,
    mode,
    scope,
    initialContainerId,
    params,
    task,
    invalidateData,
    navigation,
    t,
    sectionsEnabled,
    targetSectionId,
    ownSectionId,
    submitting,
    begin,
    move,
    copy,
    bringEvent,
    showNotice,
  ]);

  // A task move/copy isn't actionable until its row has loaded.
  const blocked = submitting || (params.kind === 'task' && task == null);

  if (notice != null) {
    return <CloseOnlyNotice title={t('mobile.moveCopy')} sentence={notice} onClose={closeNotice} />;
  }

  return (
    <FormScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      accessibilityViewIsModal
    >
      <Text style={styles.heading} accessibilityRole="header">
        {t(
          params.kind === 'event'
            ? 'dialogs.moveCopy.titleEvent'
            : 'dialogs.moveCopy.titleTask',
          { title: itemTitle },
        )}
      </Text>

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {sourceReadOnly ? (
        <Text style={styles.hint} accessibilityRole="text">
          {t(params.kind === 'event' ? 'dialogs.moveCopy.copyOnly' : 'dialogs.moveCopy.copyOnlyList')}
        </Text>
      ) : (
        <SegmentedSelect<'move' | 'copy'>
          label={t('dialogs.moveCopy.modeLabel')}
          value={mode}
          options={modeOptions}
          onChange={setMode}
        />
      )}

      {isRecurringOccurrence && (
        <SegmentedSelect<'occurrence' | 'series'>
          label={t('dialogs.moveCopy.scopeLabel')}
          value={scope}
          options={scopeOptions}
          onChange={setScope}
        />
      )}

      {noTarget ? (
        <Text style={styles.hint} accessibilityRole="text">
          {t(noTargetWords)}
        </Text>
      ) : containerOptions.length > 0 ? (
        <SelectFieldButton<string>
          label={t(
            params.kind === 'event'
              ? 'dialogs.moveCopy.targetCalendar'
              : 'dialogs.moveCopy.targetList',
          )}
          value={targetContainerId}
          options={containerOptions}
          onChange={(id) => {
            setTargetContainerId(id);
            // A line about the calendar picked before ("Dieser Kalender …",
            // K2) no longer speaks of this one. Mirrors the desktop.
            setError(null);
          }}
        />
      ) : (
        <Text style={styles.hint} accessibilityRole="text">
          {t(
            params.kind === 'event'
              ? 'dialogs.moveCopy.targetCalendar'
              : 'dialogs.moveCopy.targetList',
          )}
        </Text>
      )}

      {sectionsEnabled && (
        <SelectFieldButton<string>
          label={t('dialogs.task.fields.section')}
          value={targetSectionId}
          options={sectionOptions}
          onChange={setTargetSectionId}
        />
      )}
      {unread != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {unread}
        </Text>
      )}

      {/* Naming a section here rather than in a detour through the editor:
          filing something into a section that does not exist yet is one
          thought. */}
      {sectionsManageable && sectionDraft === null && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.task.section.add')}
          onPress={() => setSectionDraft('')}
          style={({ pressed }) => [styles.button, pressed && styles.buttonPressed]}
        >
          <Text style={styles.buttonText}>{t('dialogs.task.section.add')}</Text>
        </Pressable>
      )}
      {sectionsManageable && sectionDraft !== null && (
        <View style={styles.field}>
          <Text style={styles.legend} aria-hidden>{t('dialogs.task.section.nameField')}</Text>
          <TextInput
            style={styles.input}
            value={sectionDraft}
            autoFocus
            accessibilityLabel={t('dialogs.task.section.nameField')}
            placeholder={t('dialogs.task.section.namePlaceholder')}
            returnKeyType="done"
            onChangeText={setSectionDraft}
            onSubmitEditing={() => void createTargetSection()}
          />
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t('dialogs.task.section.create')}
            onPress={() => void createTargetSection()}
            style={({ pressed }) => [styles.button, pressed && styles.buttonPressed]}
          >
            <Text style={styles.buttonText}>
              {t('dialogs.task.section.create')}
            </Text>
          </Pressable>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t('dialogs.task.section.cancel')}
            onPress={() => setSectionDraft(null)}
            style={({ pressed }) => [styles.button, pressed && styles.buttonPressed]}
          >
            <Text style={styles.buttonText}>
              {t('dialogs.task.section.cancel')}
            </Text>
          </Pressable>
        </View>
      )}
      {sectionsManageable && sectionError != null && (
        <Text style={styles.error} accessibilityRole="text">
          {sectionError}
        </Text>
      )}

      {params.kind === 'task' && subtasks > 0 && (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.moveCopy.subtasksIncluded', { count: subtasks })}
        </Text>
      )}

      <View style={styles.buttons}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={
            mode === 'move'
              ? t('dialogs.moveCopy.submitMove')
              : t('dialogs.moveCopy.submitCopy')
          }
          accessibilityState={{ disabled: blocked }}
          disabled={blocked}
          onPress={() => void submit()}
          style={({ pressed }) => [
            styles.button,
            pressed && styles.buttonPressed,
            blocked && styles.buttonDisabled,
          ]}
        >
          <Text style={styles.buttonText}>
            {mode === 'move'
              ? t('dialogs.moveCopy.submitMove')
              : t('dialogs.moveCopy.submitCopy')}
          </Text>
        </Pressable>
        {/* Held while the write runs, as the header's (210). */}
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.cancel')}
          accessibilityState={{ disabled: submitting }}
          disabled={submitting}
          onPress={() => navigation.goBack()}
          style={({ pressed }) => [
            styles.ghostButton,
            pressed && styles.ghostPressed,
            submitting && styles.buttonDisabled,
          ]}
        >
          <Text style={styles.ghostButtonText}>{t('dialogs.cancel')}</Text>
        </Pressable>
      </View>
    </FormScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 20, gap: 18 },
    heading: { fontSize: 20, fontWeight: '700', color: c.textPrimary },
    hint: { fontSize: 14, color: c.textSecondary },
    // The inline "new section" box, borrowed in shape from the editors' fields.
    field: { gap: 8 },
    legend: { fontSize: 15, fontWeight: '600', color: c.textPrimary },
    input: {
      borderWidth: 1,
      borderColor: c.border,
      borderRadius: 8,
      paddingHorizontal: 12,
      paddingVertical: 10,
      fontSize: 16,
      color: c.textPrimary,
      backgroundColor: c.surface,
    },
    buttons: { flexDirection: 'row', gap: 10, marginTop: 8 },
    button: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    buttonPressed: { backgroundColor: c.accentPressed },
    buttonDisabled: { opacity: 0.5 },
    buttonText: { fontSize: 17, fontWeight: '700', color: c.textOnAccent },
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
