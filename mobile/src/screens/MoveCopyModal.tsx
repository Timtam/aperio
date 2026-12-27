import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  eventMoveQuestion,
  eventWriteLeftover,
  familyCopiedSentence,
  familyMovedSentence,
  familyTimeLossQuestion,
  intoCalendarFailureText,
  intoCalendarRefusalText,
  invitationMoveQuestion,
  movedSentence,
  type PreparedAnew,
  readErrorMessage,
  eventWriteErrorMessage,
  SeriesNotLoadedError,
  sectionAtFirst,
  tasksThere,
  writeErrorMessage,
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

import type { Section, Task } from '@aperio/shared';
import { isSeriesOccurrence, selectableTaskLists } from '@aperio/shared';

import { Calendar, listCalendars, type CalendarEvent } from '../api/calendar';
import {
  copyTask,
  createSection,
  getTaskById,
  moveFamily,
  taskFamily,
} from '../api/client';
import { CloseOnlyNotice } from '../components/CloseOnlyNotice';
import { FormScrollView } from '../components/FormScrollView';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { SegmentedSelect } from '../components/SegmentedSelect';
import { useCancelHeader } from '../components/useCancelHeader';
import {
  moveOrCopyEvent,
  prepareWrite,
  type MoveCopyMode,
  type MoveCopyScope,
} from '../state/moveActions';
import {
  useShowHiddenCalendarTargets,
  useShowHiddenTaskListTargets,
} from '../settings/hiddenTargets';
import { useCalendarVisibility } from '../state/calendarVisibility';
import { stepWriteWait, waitForRead } from '../state/stepWriteWait';
import { canAssignSection, canSetTaskTime } from '../state/taskBehaviour';
import { askNative } from '../components/askNative';
import { useTaskStore } from '../state/taskStoreContext';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { withWaiting } from '../state/waitingWords';
import type { RootStackScreenProps } from '../navigation/types';
import { useThemedStyles, type ThemeColors } from '../theme';
import { showSaid } from '../a11y/said';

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
  const { taskLists, selectedTaskListIds, invalidateData, loadSections } = useTaskStore();
  const { hidden: hiddenCalendars } = useCalendarVisibility();
  const showHiddenCalendarTargets = useShowHiddenCalendarTargets();
  const showHiddenTaskListTargets = useShowHiddenTaskListTargets();

  const [task, setTask] = useState<Task | null>(null);
  /** How many go along, for the line that says so. */
  const [subtasks, setSubtasks] = useState(0);
  const [calendars, setCalendars] = useState<Calendar[]>([]);
  const [chosenMode, setMode] = useState<MoveCopyMode>('move');
  const [scope, setScope] = useState<MoveCopyScope>('occurrence');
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
  const [sections, setSections] = useState<Section[]>([]);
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
    () => taskLists.find((l) => l.id === pickedContainerId),
    [taskLists, pickedContainerId],
  );
  const sectionsEnabled =
    params.kind === 'task' && canAssignSection(targetList);
  // Creating one needs the adapter to say it can; a provider that exposes
  // sections read-only still gets the picker.
  const sectionsManageable =
    sectionsEnabled && !!targetList?.task_capabilities?.manageable_sections;

  // A section id means something only inside its own list, so switching the
  // target drops the choice rather than carrying a stale one across.
  const ownSectionId = sectionAtFirst(task, pickedContainerId);
  useEffect(() => setTargetSectionId(ownSectionId), [pickedContainerId, ownSectionId]);
  useEffect(() => {
    setSectionDraft(null);
    setSectionError(null);
    if (!sectionsEnabled) {
      setSections([]);
      return;
    }
    let cancelled = false;
    // Through the store, as every other section picker: a section written
    // here or in the list editor shows over what the host serves until a read
    // shows it (review round 18 of #128). Mirrors the desktop.
    void loadSections(pickedContainerId)
      .then((rows) => {
        if (!cancelled) setSections(rows);
      })
      .catch(() => {
        // No sections offered this round; the move itself still works.
        if (!cancelled) setSections([]);
      });
    return () => {
      cancelled = true;
    };
  }, [pickedContainerId, sectionsEnabled, loadSections]);

  /**
   * Make a section in the target list and select it.
   *
   * Immediate, like the editor's: the section is a real row the moment it is
   * named, and the move that follows files into it. Position 0 puts one made
   * in passing at the top, where the thing being filed is about to be.
   */
  const createTargetSection = useCallback(async () => {
    // One at a time: a second press while the first is on its way would make
    // the section twice.
    if (sectionBusy.current) return;
    const name = (sectionDraft ?? '').trim();
    if (!name) {
      setSectionDraft(null);
      return;
    }
    sectionBusy.current = true;
    setSectionError(null);
    try {
      const created = await createSection({
        list_id: pickedContainerId,
        name,
        position: 0,
      });
      // The section stands (277). The read after it serves the list's kept
      // rows until its refresh lands, or fails: the store lays it over them,
      // there and on every other screen. Offered at the top where it was
      // made, and selected.
      const rows = await loadSections(pickedContainerId, { upsert: created }).catch(
        () => null,
      );
      setSections((prev) => [
        created,
        ...(rows ?? prev).filter((section) => section.id !== created.id),
      ]);
      setTargetSectionId(created.id);
      setSectionDraft(null);
      AccessibilityInfo.announceForAccessibility(
        t('dialogs.task.section.created', { name: created.name }),
      );
    } catch (err) {
      const message = writeErrorMessage(err, t);
      setSectionError(message);
      AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
    } finally {
      sectionBusy.current = false;
    }
  }, [sectionDraft, pickedContainerId, t, loadSections]);

  const sectionOptions = useMemo(
    () => [
      { value: '', label: t('dialogs.task.noSection') },
      ...sections.map((section) => ({ value: section.id, label: section.name })),
    ],
    [sections, t],
  );

  const containerOptions = useMemo(() => {
    // Targets must accept writes AND still be checked in the catalog — the
    // same set the editors' pickers offer (shared `selectableTaskLists` for
    // lists, the hidden-set filter for calendars, both matching desktop).
    const writable =
      params.kind === 'task'
        ? selectableTaskLists(taskLists, {
            selectedIds: selectedTaskListIds,
            includeHidden: showHiddenTaskListTargets,
          }).map((l) => ({ id: l.id, name: l.name }))
        : calendars
            .filter(
              (c) =>
                !c.read_only &&
                (showHiddenCalendarTargets || !hiddenCalendars.has(c.id)),
            )
            .map((c) => ({ id: c.id, name: c.name }));
    return writable.map((c) => ({
      value: c.id,
      label:
        c.id === initialContainerId
          ? `${c.name} ${t('dialogs.moveCopy.currentSuffix')}`
          : c.name,
    }));
  }, [
    params.kind,
    taskLists,
    selectedTaskListIds,
    calendars,
    hiddenCalendars,
    showHiddenCalendarTargets,
    showHiddenTaskListTargets,
    initialContainerId,
    t,
  ]);

  // From a calendar Aperio cannot write to, a copy only, into a calendar that
  // takes it: the first such stands chosen until the user picks another (as
  // on the desktop).
  const sourceReadOnly =
    params.kind === 'event' &&
    calendars.find((c) => c.id === params.event.calendar_id)?.read_only === true;
  const mode: MoveCopyMode = sourceReadOnly ? 'copy' : chosenMode;
  const targetContainerId =
    sourceReadOnly && !containerOptions.some((o) => o.value === pickedContainerId)
      ? (containerOptions[0]?.value ?? '')
      : pickedContainerId;
  // Nowhere to put the copy: no calendar Aperio can write to is offered.
  const noTarget = sourceReadOnly && containerOptions.length === 0;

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

  // A question open: a second press asks nothing more.
  const asking = useRef(false);
  const submit = useCallback(async (
    asked: PreparedAnew<CalendarEvent> | null = null,
    withoutTimes = false,
  ) => {
    // One write at a time: a second press while a copy is on its way would
    // write it twice.
    if (submitting || asking.current) return;
    setError(null);
    if (!targetContainerId) {
      const message = t(noTarget ? 'dialogs.moveCopy.noTarget' : 'dialogs.moveCopy.targetRequired');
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
    // Moving someone else's meeting declines it for the organizer, a new
    // appointment does not carry everything the old one has, and reminders the
    // target calendar does not keep would not arrive there: one question in a
    // native alert, before anything is written (Toni, 2026-11-30 and
    // 2026-12-22; review round 5). The move it asks about is this press's.
    // Mirrors the desktop.
    const into = calendars.find((c) => c.id === targetContainerId);
    const from = calendars.find((c) => c.id === initialContainerId);
    let prepared = asked;
    if (prepared === null && params.kind === 'event') {
      const { event } = params;
      // The row the write sends, with what it loses: the whole series' from a
      // changed occurrence, not its own (review round 6). Held like a write:
      // the screen is not left under a press still on its way (review round 7;
      // decision 210). Mirrors the desktop.
      asking.current = true;
      setSubmitting(true);
      try {
        prepared = await waitForRead(
          { title: t('dialogs.stepWrite.title'), body: t('dialogs.stepWrite.reading') },
          () => prepareWrite(event, { mode, scope, source: from, target: into }),
        );
      } catch (err) {
        // Nothing was written: the screen stays.
        const message =
          err instanceof SeriesNotLoadedError
            ? t('dialogs.event.seriesLoadFailed', { title: itemTitle })
            : eventWriteErrorMessage(err, t);
        setError(message);
        AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
        return;
      } finally {
        asking.current = false;
        setSubmitting(false);
      }
      // A zone the target cannot store, or a series where it takes none, is
      // said before anything is asked: an error line with an announcement, no
      // native question, as it asks for no decision; the screen stays for
      // another calendar (K2). Mirrors the desktop, whose calendars all take a
      // series.
      const refused = prepared.seriesRefused
        ? t('dialogs.event.writeError.seriesNotStorable')
        : intoCalendarRefusalText(prepared.refusal, 'copy', t);
      if (refused) {
        setError(refused);
        AccessibilityInfo.announceForAccessibility(refused);
        return;
      }
      const ask = eventMoveQuestion(
        {
          target: into,
          source: from,
          prepared,
          mode,
          invitation: invitationMoveQuestion(from, event, mode),
        },
        t,
      );
      if (ask) {
        asking.current = true;
        const yes = await askNative(ask, t('dialogs.confirm.cancel'), ask.destructive);
        asking.current = false;
        // What was asked about is what is written.
        if (yes) await submit(prepared);
        return;
      }
    }
    // A task with a time moved or copied into a list that keeps whole days
    // loses it: asked first in a native alert, as the editor does (review
    // round 3). The answer writes it, and its subtasks, without times.
    // Mirrors the desktop.
    if (!withoutTimes && params.kind === 'task' && task != null) {
      const list = taskLists.find((l) => l.id === targetContainerId);
      asking.current = true;
      try {
        const ask = await familyTimeLossQuestion(
          {
            storable: canSetTaskTime(list),
            listName: list?.name ?? '',
            task,
            action: mode,
          },
          () => taskFamily(task),
          t,
        );
        if (ask) {
          const yes = await askNative(ask, t('dialogs.confirm.cancel'));
          asking.current = false;
          if (yes) await submit(null, true);
          return;
        }
      } catch (err) {
        const message = writeErrorMessage(err, t);
        setError(message);
        AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
        return;
      } finally {
        asking.current = false;
      }
    }
    setSubmitting(true);
    try {
      const nameOf = (id: string) =>
        (params.kind === 'event' ? calendars : taskLists).find((c) => c.id === id)?.name;
      // As on the desktop: some of them may wait in the place they went to.
      let moved: (Task | CalendarEvent)[] = [];
      // What must be read: an original that is still there (277), a copy that
      // stands without a part, a stop at a subtask. Said, and only closed —
      // moving it again would make a second copy.
      let more: string | null = null;
      if (params.kind === 'event') {
        const row = await moveOrCopyEvent(params.event, targetContainerId, mode, scope, {
          wait: stepWriteWait,
          target: into,
          source: from,
          prepared: prepared ?? undefined,
        });
        moved = [row];
        more = movedSentence(moved, nameOf, t);
      } else if (task != null) {
        const family = {
          task,
          target: {
            list_id: targetContainerId,
            section_id: sectionsEnabled ? targetSectionId || null : null,
            without_times: withoutTimes,
          },
        };
        const moves = mode === 'move';
        const there = moves ? await moveFamily(family) : await copyTask(family);
        moved = tasksThere(there);
        more = moves ? familyMovedSentence(there, nameOf, t) : familyCopiedSentence(there, t);
      }
      invalidateData();
      if (more != null) {
        showNotice(await withWaiting(more, moved, t));
        return;
      }
      const said = t(mode === 'move' ? 'dialogs.moveCopy.moved' : 'dialogs.moveCopy.copied', {
        title: itemTitle,
      });
      AccessibilityInfo.announceForAccessibility(await withWaiting(said, moved, t));
      navigation.goBack();
    } catch (err) {
      // A failed move or copy may still have written at the target: it shows
      // on the next read.
      invalidateData();
      // Refused before anything was written (K2): the screen stays.
      const refused = intoCalendarFailureText(err, 'copy', t);
      if (refused) {
        setError(refused);
        AccessibilityInfo.announceForAccessibility(refused);
        return;
      }
      const message =
        err instanceof SeriesNotLoadedError
          ? t('dialogs.event.seriesLoadFailed', { title: itemTitle })
          : // In words, a provider's refusal included, as on the desktop.
            params.kind === 'event'
            ? eventWriteErrorMessage(err, t)
            : writeErrorMessage(err, t);
      // Something stands — a new series (210), a task without one of its
      // steps (273): said in place of the form and only closed.
      if (eventWriteLeftover(err)) {
        showNotice(message);
        return;
      }
      setError(message);
      AccessibilityInfo.announceForAccessibility(t('mobile.error', { message }));
    } finally {
      setSubmitting(false);
    }
  }, [
    targetContainerId,
    noTarget,
    mode,
    scope,
    initialContainerId,
    params,
    task,
    itemTitle,
    invalidateData,
    navigation,
    t,
    sectionsEnabled,
    targetSectionId,
    ownSectionId,
    submitting,
    calendars,
    taskLists,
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
          {t('dialogs.moveCopy.copyOnly')}
        </Text>
      ) : (
        <SegmentedSelect<MoveCopyMode>
          label={t('dialogs.moveCopy.modeLabel')}
          value={mode}
          options={modeOptions}
          onChange={setMode}
        />
      )}

      {isRecurringOccurrence && (
        <SegmentedSelect<MoveCopyScope>
          label={t('dialogs.moveCopy.scopeLabel')}
          value={scope}
          options={scopeOptions}
          onChange={setScope}
        />
      )}

      {noTarget ? (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.moveCopy.noTarget')}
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
