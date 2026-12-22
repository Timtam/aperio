import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type FormEvent,
} from 'react';
import { useTranslation } from 'react-i18next';

import {
  afterLanded,
  eventMoveQuestion,
  eventWriteErrorMessage,
  eventWriteLeftover,
  intoCalendarFailureText,
  intoCalendarRefusalText,
  invitationMoveQuestion,
  isSeriesOccurrence,
  type MovedRow,
  movedSentence,
  movedThenFailedSentence,
  type PreparedAnew,
  readFailureSentence,
  sayingWhenSlow,
  selectableEventCalendars,
  selectableTaskLists,
  taskTimeLossQuestion,
  writeErrorMessage,
  SeriesNotLoadedError,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import {
  createSection as apiCreateSection,
  createTask as apiCreateTask,
} from '../api/client';
import type { CalendarEvent, Task } from '../api/types';
import {
  moveOrCopyEvent,
  moveTaskToList,
  prepareWrite,
  type MoveCopyScope,
} from '../state/moveActions';
import { useCalendarStore } from '../state/calendarStoreContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { ConfirmDialog } from './ConfirmDialog';
import { canAssignSection, canSetTaskTime } from '../state/taskMoves';
import type { MoveCopyTarget } from '../state/DialogState';
import { useDialogState } from '../state/dialogStateContext';
import { useTasks } from '../state/useTasks';
import { useViewState } from '../state/viewStateContext';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { Modal } from './Modal';
import { useStepWriteWait } from './useStepWriteWait';

/**
 * Move / copy a single event or task to a different container.
 *
 * The dialog handles both kinds with one shape:
 *  - For events: pick a target calendar.
 *  - For tasks: pick a target list — and, where the list has them, the
 *    SECTION inside it, which can be created here rather than in a detour
 *    through the editor. Filing something is one thought; it should not need
 *    two dialogs.
 *
 * "Move" within the same container is a no-op; we still show it as a
 * valid choice so the user can confirm without remembering which
 * container the item currently lives in. The list-of-targets filters
 * out the current container only when actually executing.
 *
 * DESIGN.md sections 7.5 / 9.10 describe two-step move semantics
 * (CREATE in target, DELETE in source) for cross-account moves. For
 * the local adapter both rows live in the same database so a single
 * UPDATE suffices — the helper picks the right path automatically.
 */
export interface MoveCopyDialogProps {
  isOpen: boolean;
  onClose: () => void;
  target: MoveCopyTarget;
}

type Mode = 'move' | 'copy';

export function MoveCopyDialog({
  isOpen,
  onClose,
  target,
}: MoveCopyDialogProps) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { invalidateData } = useDialogState();
  // The "please wait" dialog while a series is created in steps (decisions
  // 227, 265), and the sentence that a new series may stand (210).
  const { waitDialog, wait } = useStepWriteWait();
  // What a move or a copy left that doing it again would write twice: a new
  // series that may stand (210), an item without one of its follow-up steps
  // (273), an original the provider was too busy to delete (277).
  const { notice, showNotice } = useCloseOnlyNotice();
  const {
    calendars,
    taskLists,
    selectedCalendarIds,
    selectedTaskListIds,
    sectionsByList,
    sectionsWritten,
    sectionsReadFailure,
    loadSections,
  } = useCalendarStore();
  const { showHiddenCalendarTargets, showHiddenTaskListTargets } =
    useViewState();

  const initialContainerId =
    target.kind === 'event' ? target.event.calendar_id : target.task.list_id;

  // Callers (esp. the chip context menu's "Kopieren nach …" entry)
  // can pre-select either mode. Default stays `move` to match the
  // long-standing Shift+M behaviour.
  // From a calendar Aperio cannot write to, only a copy: a move would have to
  // delete the original there.
  const sourceReadOnly =
    target.kind === 'event' &&
    calendars.find((c) => c.id === target.event.calendar_id)?.read_only === true;
  const [mode, setMode] = useState<Mode>(
    sourceReadOnly ? 'copy' : (target.defaultMode ?? 'move'),
  );
  // Recurring events reach the dialog as expanded occurrences; only then is
  // the "this occurrence vs the whole series" choice meaningful (§7.5).
  const isRecurringOccurrence =
    target.kind === 'event' && isSeriesOccurrence(target.event);
  const [scope, setScope] = useState<MoveCopyScope>('occurrence');
  const [pickedContainerId, setTargetContainerId] = useState(initialContainerId);
  /** The section inside the target list; `''` is "no section". */
  const [targetSectionId, setTargetSectionId] = useState('');
  /** Non-null while the inline "new section" name box is open. */
  const [sectionDraft, setSectionDraft] = useState<string | null>(null);
  const [sectionBusy, setSectionBusy] = useState(false);
  /** A failed "new section", said at its field: the next try clears it, and
   *  the move's own failure is not touched. */
  const [sectionError, setSectionError] = useState<string | null>(null);
  const sectionSelectRef = useRef<HTMLSelectElement>(null);
  const sectionFieldId = useId();
  const sectionUnreadId = useId();
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  // Subtasks travel with their parent — no opt-out. A parent in
  // list A with a subtask left behind in list B would split a
  // logical unit across two containers, which the rest of the app
  // (TaskDialog, TaskView, calendar filter) treats as impossible.
  // The dialog still surfaces a one-line info when children exist
  // so the user knows the move/copy is going to touch more rows
  // than just the focused one.
  const { tasks } = useTasks();
  const children = useMemo(() => {
    if (target.kind !== 'task') return [];
    return tasks.filter((row) => row.parent_id === target.task.id);
  }, [tasks, target]);

  const containers = useMemo(() => {
    // Move / copy targets must accept writes — drop read-only
    // containers (iCal feeds, future shared read-only sources) so
    // the picker never offers a destination the backend would
    // reject with "Unsupported". Also drop containers the sidebar
    // hides / unchecks, matching the editors' target pickers.
    if (target.kind === 'event') {
      return selectableEventCalendars(calendars, {
        selectedIds: selectedCalendarIds,
        // Its own calendar is no target when Aperio cannot write to it.
        currentId: sourceReadOnly ? undefined : initialContainerId,
        includeHidden: showHiddenCalendarTargets,
      }).map((c) => ({ id: c.id, name: c.name }));
    }
    return selectableTaskLists(taskLists, {
      selectedIds: selectedTaskListIds,
      currentId: initialContainerId,
      includeHidden: showHiddenTaskListTargets,
    }).map((l) => ({ id: l.id, name: l.name }));
  }, [
    target.kind,
    calendars,
    taskLists,
    selectedCalendarIds,
    selectedTaskListIds,
    initialContainerId,
    sourceReadOnly,
    showHiddenCalendarTargets,
    showHiddenTaskListTargets,
  ]);
  // Nowhere to put it: only a copy from a calendar Aperio cannot write to has
  // no target at all (any other keeps its own container in the list).
  const noTarget = containers.length === 0;
  // From a calendar Aperio cannot write to, a copy into a calendar that takes
  // it: the first such stands chosen until the user picks another.
  const targetContainerId =
    sourceReadOnly && !containers.some((c) => c.id === pickedContainerId)
      ? (containers[0]?.id ?? '')
      : pickedContainerId;

  // Sections belong to the TARGET list, not the source: what the user is
  // choosing is where the task lands.
  const targetList = useMemo(
    () => taskLists.find((l) => l.id === targetContainerId),
    [taskLists, targetContainerId],
  );
  const sectionsEnabled = target.kind === 'task' && canAssignSection(targetList);
  // Creating one needs the adapter to say it can (local lists, Todoist,
  // Vikunja). A provider that only exposes sections read-only still gets the
  // picker — it just cannot grow a new one from here.
  const sectionsManageable =
    sectionsEnabled && !!targetList?.task_capabilities?.manageable_sections;
  // A list whose sections could not be read still shows the ones made here,
  // so the picker says where the task lands.
  const sectionsForTarget = useMemo(
    () => sectionsByList[targetContainerId] ?? sectionsWritten[targetContainerId] ?? [],
    [sectionsByList, sectionsWritten, targetContainerId],
  );
  // Said with the picker, so its "No section" is not taken for all there is.
  const sectionsUnread =
    targetContainerId in sectionsReadFailure && !(targetContainerId in sectionsByList)
      ? readFailureSentence(
          'dialogs.task.section.unread',
          sectionsReadFailure[targetContainerId],
          t,
        )
      : null;

  useEffect(() => {
    if (!isOpen || !sectionsEnabled) return;
    if (targetContainerId in sectionsByList) return;
    void loadSections(targetContainerId);
  }, [isOpen, sectionsEnabled, targetContainerId, sectionsByList, loadSections]);

  // A section id only means something inside its own list, so switching the
  // target drops the choice rather than carrying a stale one across.
  useEffect(() => {
    setTargetSectionId('');
    setSectionDraft(null);
    setSectionError(null);
  }, [targetContainerId]);

  /**
   * Make a section in the target list and select it.
   *
   * Immediate, like the editor's: the section is a real row the moment it is
   * named, and the move that follows files into it. Position 0 puts a section
   * made in passing at the top, where the thing being filed is about to be.
   */
  const createTargetSection = useCallback(async () => {
    // One at a time: a second Enter while the first is on its way would make
    // the section twice.
    if (sectionBusy) return;
    const name = (sectionDraft ?? '').trim();
    if (!name) {
      setSectionDraft(null);
      sectionSelectRef.current?.focus({ preventScroll: true });
      return;
    }
    setSectionBusy(true);
    setSectionError(null);
    try {
      const created = await apiCreateSection({
        list_id: targetContainerId,
        name,
        position: 0,
      });
      // The section stands: a read that fails shows it anyway (277).
      await loadSections(targetContainerId, { upsert: created });
      setTargetSectionId(created.id);
      announce(t('dialogs.task.section.created', { name: created.name }));
      setSectionDraft(null);
    } catch (err) {
      setSectionError(writeErrorMessage(err, t));
    } finally {
      setSectionBusy(false);
      // Back to the picker, which now holds the new section — the user asked
      // where this lands, and that is the control that answers.
      sectionSelectRef.current?.focus({ preventScroll: true });
    }
  }, [sectionBusy, sectionDraft, targetContainerId, loadSections, announce, t]);

  const itemTitle =
    target.kind === 'event' ? target.event.title : target.task.title;

  // Moving someone else's meeting declines it for the organizer, a new
  // appointment does not carry everything the old one has, and reminders the
  // target calendar does not keep would not arrive there: one question on
  // submit, before anything is written (Toni, 2026-11-30 and 2026-12-22; review
  // round 5: "gleich mit ins Paket").
  const [moveAsk, setMoveAsk] = useState<{
    title: string;
    message: string;
    confirm: string;
    /** The move as asked: this press's own, never a later render's. */
    run: () => Promise<void>;
  } | null>(null);
  // A task with a time moved or copied into a list that keeps whole days
  // loses it: asked first, as the editor does (review round 3, Toni:
  // "gleich mit ins Paket"). The answer writes it, and its subtasks,
  // without times.
  const [timeAsk, setTimeAsk] = useState<{
    title: string;
    message: string;
    confirm: string;
    /** The move as asked: this press's target and subtasks, never a later
     *  render's (review round 4). */
    run: () => Promise<void>;
  } | null>(null);
  // What is written being read for the question: a second press waits for it.
  const preparing = useRef(false);
  const onSubmit = useCallback(
    async (
      e: FormEvent,
      asked: PreparedAnew<CalendarEvent> | null = null,
      withoutTimes = false,
    ) => {
      e.preventDefault();
      // One write at a time: a second Enter while a copy is on its way would
      // write it twice.
      if (submitting) return;
      setError(null);

      if (!targetContainerId) {
        setError(
          t(noTarget ? 'dialogs.moveCopy.noTarget' : 'dialogs.moveCopy.targetRequired'),
        );
        return;
      }

      if (mode === 'move' && targetContainerId === initialContainerId) {
        // Same container, nothing to do. Treat it as a successful
        // no-op so the user gets out of the dialog.
        onClose();
        return;
      }

      const into = calendars.find((c) => c.id === targetContainerId);
      const from = calendars.find((c) => c.id === initialContainerId);
      let prepared = asked;
      if (prepared === null && target.kind === 'event') {
        // The row the write sends, with what it loses: the whole series' from a
        // changed occurrence, not its own (review round 6). Read once at a
        // time, and held like a write: the dialog is not closed under a press
        // that is still on its way (review round 7; decision 210).
        if (preparing.current) return;
        preparing.current = true;
        setSubmitting(true);
        const { event } = target;
        try {
          prepared = await sayingWhenSlow(
            () => prepareWrite(event, { mode, scope, source: from, target: into }),
            () => announce(t('dialogs.event.readingSeries')),
          );
        } catch (err) {
          // Nothing was written: the dialog stays open.
          setError(
            err instanceof SeriesNotLoadedError
              ? t('dialogs.event.seriesLoadFailed', { title: itemTitle })
              : eventWriteErrorMessage(err, t),
          );
          return;
        } finally {
          preparing.current = false;
          setSubmitting(false);
        }
        // A zone the target cannot store is said before anything is asked,
        // and the dialog stays open for another calendar (K2).
        const refused = intoCalendarRefusalText(prepared.refusal, 'copy', t);
        if (refused) {
          setError(refused);
          return;
        }
        const ask = eventMoveQuestion(
          {
            target: into,
            source: from,
            reminders: prepared.row.reminders,
            loss: prepared.loss,
            mode,
            invitation: invitationMoveQuestion(from, event, mode),
          },
          t,
        );
        if (ask) {
          const counted = prepared;
          setMoveAsk({ ...ask, run: () => onSubmit(e, counted) });
          return;
        }
      }

      if (!withoutTimes && target.kind === 'task') {
        const ask = taskTimeLossQuestion(
          {
            storable: canSetTaskTime(targetList),
            listName: targetList?.name ?? '',
            task: target.task,
            moved: children,
            action: mode,
          },
          t,
        );
        if (ask) {
          setTimeAsk({ ...ask, run: () => onSubmit(e, null, true) });
          return;
        }
      }

      setSubmitting(true);
      try {
        let moved: MovedRow[];
        if (target.kind === 'event') {
          const row = await moveOrCopyEvent(target.event, targetContainerId, mode, scope, {
            wait,
            target: into,
            source: from,
            // What was asked about is what is written.
            prepared: prepared ?? undefined,
          });
          moved = row ? [row] : [];
        } else {
          moved = await moveOrCopyTask(
            target.task,
            targetContainerId,
            mode,
            children,
            sectionsEnabled ? targetSectionId || null : null,
            { withoutTimes },
          );
        }
        // A moved task whose copy stands without its people or section says
        // so too.
        const kept = movedSentence(
          moved,
          (id) =>
            (target.kind === 'event' ? calendars : taskLists).find((c) => c.id === id)
              ?.name,
          t,
        );
        if (kept) {
          invalidateData();
          showNotice(kept);
          return;
        }
        announce(
          t(
            mode === 'move'
              ? 'dialogs.moveCopy.moved'
              : 'dialogs.moveCopy.copied',
            { title: itemTitle },
          ),
        );
        onClose();
      } catch (err) {
        // A failed move or copy may still have written at the target: it
        // shows on the next read.
        invalidateData();
        // In words, a provider's refusal included.
        const say = target.kind === 'event' ? eventWriteErrorMessage : writeErrorMessage;
        // A task move that failed at a subtask says first what its rows
        // that came back need said: an original kept, a copy short of a part.
        const failed = movedThenFailedSentence(
          err,
          say(err, t),
          (id) =>
            (target.kind === 'event' ? calendars : taskLists).find((c) => c.id === id)
              ?.name,
          t,
        );
        const refused = intoCalendarFailureText(err, 'copy', t);
        if (err instanceof SeriesNotLoadedError) {
          setError(t('dialogs.event.seriesLoadFailed', { title: itemTitle }));
        } else if (refused) {
          // Refused before anything was written (K2): the dialog stays open.
          setError(refused);
        } else if (eventWriteLeftover(err)) {
          // Something stands — a new series (210), a task without one of its
          // steps (273): said on screen, focused, and only closed. Doing it
          // again would create another.
          showNotice(failed);
        } else {
          setError(failed);
        }
      } finally {
        setSubmitting(false);
      }
    },
    [
      target,
      mode,
      scope,
      targetContainerId,
      noTarget,
      initialContainerId,
      announce,
      onClose,
      itemTitle,
      t,
      children,
      sectionsEnabled,
      targetSectionId,
      targetList,
      submitting,
      wait,
      calendars,
      taskLists,
      invalidateData,
      showNotice,
    ],
  );

  const title = t(
    target.kind === 'event'
      ? 'dialogs.moveCopy.titleEvent'
      : 'dialogs.moveCopy.titleTask',
    { title: itemTitle },
  );

  if (notice) {
    return (
      <CloseOnlyNotice
        title={title}
        sentence={notice}
        onClose={onClose}
        className="modal--form modal--narrow"
      />
    );
  }

  // Not while it writes: closed then, a write in steps would run unseen and
  // what it left would never be said (210).
  const closeUnlessWriting = () => {
    if (!submitting) onClose();
  };

  return (
    <>
    <Modal
      isOpen={isOpen}
      onClose={closeUnlessWriting}
      title={title}
      className="modal--form modal--narrow"
      dismissOnBackdrop={false}
    >
      <form onSubmit={onSubmit} className="form">
        {sourceReadOnly ? (
          <FocusableNote className="form__hint">{t('dialogs.moveCopy.copyOnly')}</FocusableNote>
        ) : (
        <fieldset className="form__field">
          <legend className="form__label">
            {t('dialogs.moveCopy.modeLabel')}
          </legend>
          <label className="form__field form__field--inline">
            <input
              type="radio"
              name="movecopy-mode"
              value="move"
              checked={mode === 'move'}
              onChange={() => setMode('move')}
            />
            <span>{t('dialogs.moveCopy.modeMove')}</span>
          </label>
          <label className="form__field form__field--inline">
            <input
              type="radio"
              name="movecopy-mode"
              value="copy"
              checked={mode === 'copy'}
              onChange={() => setMode('copy')}
            />
            <span>{t('dialogs.moveCopy.modeCopy')}</span>
          </label>
        </fieldset>
        )}

        {isRecurringOccurrence && (
          <fieldset className="form__field">
            <legend className="form__label">
              {t('dialogs.moveCopy.scopeLabel')}
            </legend>
            <label className="form__field form__field--inline">
              <input
                type="radio"
                name="movecopy-scope"
                value="occurrence"
                checked={scope === 'occurrence'}
                onChange={() => setScope('occurrence')}
              />
              <span>{t('dialogs.moveCopy.scopeOccurrence')}</span>
            </label>
            <label className="form__field form__field--inline">
              <input
                type="radio"
                name="movecopy-scope"
                value="series"
                checked={scope === 'series'}
                onChange={() => setScope('series')}
              />
              <span>{t('dialogs.moveCopy.scopeSeries')}</span>
            </label>
          </fieldset>
        )}

        {noTarget ? (
          <FocusableNote className="form__hint">{t('dialogs.moveCopy.noTarget')}</FocusableNote>
        ) : (
          <label className="form__field">
            <span className="form__label">
              {t(
                target.kind === 'event'
                  ? 'dialogs.moveCopy.targetCalendar'
                  : 'dialogs.moveCopy.targetList',
              )}
            </span>
            <select
              value={targetContainerId}
              onChange={(e) => {
                setTargetContainerId(e.target.value);
                // A line about the calendar picked before ("Dieser Kalender
                // …", K2) no longer speaks of this one.
                setError(null);
              }}
              required
            >
              {containers.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                  {c.id === initialContainerId
                    ? ` ${t('dialogs.moveCopy.currentSuffix')}`
                    : ''}
                </option>
              ))}
            </select>
          </label>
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
                value={targetSectionId}
                onChange={(e) => setTargetSectionId(e.target.value)}
                disabled={sectionDraft !== null}
                aria-describedby={sectionsUnread ? sectionUnreadId : undefined}
              >
                <option value="">{t('dialogs.task.noSection')}</option>
                {sectionsForTarget.map((section) => (
                  <option key={section.id} value={section.id}>
                    {section.name}
                  </option>
                ))}
              </select>
              {sectionsManageable && sectionDraft === null && (
                <button
                  type="button"
                  className="section-field__button"
                  onClick={() => setSectionDraft('')}
                >
                  {t('dialogs.task.section.add')}
                </button>
              )}
            </div>
            {sectionsUnread && (
              <p id={sectionUnreadId} className="form__hint form__hint--warning">
                {sectionsUnread}
              </p>
            )}
            {/* Naming it here rather than in a second dialog: filing
                something into a section that does not exist yet is one
                thought, and the detour through the editor was the reason
                people left things unfiled. */}
            {sectionDraft !== null && (
              <div className="section-field__edit">
                <input
                  type="text"
                  value={sectionDraft}
                  autoFocus
                  aria-label={t('dialogs.task.section.nameField')}
                  placeholder={t('dialogs.task.section.namePlaceholder')}
                  onChange={(e) => setSectionDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      // Enter must not submit the surrounding form — that
                      // would move the task before its section exists.
                      e.preventDefault();
                      void createTargetSection();
                    } else if (e.key === 'Escape') {
                      e.preventDefault();
                      e.stopPropagation();
                      setSectionDraft(null);
                      sectionSelectRef.current?.focus({ preventScroll: true });
                    }
                  }}
                />
                <button
                  type="button"
                  className="section-field__button"
                  aria-disabled={sectionBusy || undefined}
                  onClick={() => void createTargetSection()}
                >
                  {t('dialogs.task.section.create')}
                </button>
                <button
                  type="button"
                  className="section-field__button"
                  onClick={() => {
                    setSectionDraft(null);
                    sectionSelectRef.current?.focus({ preventScroll: true });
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

        {target.kind === 'task' && children.length > 0 && (
          <p className="form__hint">
            {/* Subtasks always travel with their parent; the
                checkbox went away once we settled the invariant
                that a task and its children must live in the same
                list. The line still surfaces so the user isn't
                surprised by an N-row mutation. */}
            {t('dialogs.moveCopy.subtasksIncluded', {
              count: children.length,
            })}
          </p>
        )}

        {error && (
          <p role="alert" className="form__error">
            {error}
          </p>
        )}

        <div className="form__actions">
          <button
            type="button"
            onClick={closeUnlessWriting}
            aria-disabled={submitting || undefined}
            className="form__action"
          >
            {t('dialogs.cancel')}
          </button>
          <button
            type="submit"
            aria-disabled={submitting || undefined}
            className="form__action form__action--primary"
          >
            {mode === 'move'
              ? t('dialogs.moveCopy.submitMove')
              : t('dialogs.moveCopy.submitCopy')}
          </button>
        </div>
      </form>
    </Modal>
    {waitDialog}
    {moveAsk && (
      <ConfirmDialog
        isOpen
        onClose={() => setMoveAsk(null)}
        onConfirm={() => {
          // The move as it was asked about: this press's mode, scope and
          // target. Once the question has handed the focus back: a move may
          // open "please wait".
          const { run } = moveAsk;
          setMoveAsk(null);
          requestAnimationFrame(() => requestAnimationFrame(() => void run()));
        }}
        title={moveAsk.title}
        message={moveAsk.message}
        confirmLabel={moveAsk.confirm}
      />
    )}
    {timeAsk && (
      <ConfirmDialog
        isOpen
        onClose={() => setTimeAsk(null)}
        onConfirm={() => {
          const { run } = timeAsk;
          setTimeAsk(null);
          requestAnimationFrame(() => requestAnimationFrame(() => void run()));
        }}
        title={timeAsk.title}
        message={timeAsk.message}
        confirmLabel={timeAsk.confirm}
      />
    )}
    </>
  );
}

/** Returns the moved rows (see `moveTaskToList`); a copy deletes nothing and
 *  returns none. */
async function moveOrCopyTask(
  task: Task,
  targetListId: string,
  mode: Mode,
  children: Task[],
  sectionId: string | null,
  /** Written without times, as the person answered "Ohne Uhrzeit …" for a
   *  list that keeps whole days (`taskTimeLossQuestion`): the task and every
   *  subtask that goes along. */
  options: { withoutTimes?: boolean } = {},
): Promise<Task[]> {
  if (mode === 'move') {
    // Reuses the shared move primitive (see moveActions.ts for the
    // move-hint + child-re-threading rationale).
    return moveTaskToList(task, targetListId, children, sectionId, options);
  }
  const bare = options.withoutTimes === true;

  // Copy: create a fresh parent row, then re-parent each child copy
  // onto the new id. The original parent and its children stay put.
  const newParent = await apiCreateTask({
    list_id: targetListId,
    title: task.title,
    description: task.description,
    status: task.status,
    priority: task.priority,
    effort: task.effort,
    scheduled_date: task.scheduled_date,
    scheduled_time: bare ? null : task.scheduled_time,
    deadline_date: task.deadline_date,
    deadline_time: bare ? null : task.deadline_time,
    deadline_reminder_days: task.deadline_reminder_days,
    recurrence: task.recurrence,
    parent_id: null,
    // The section the user picked in the target list, or none. It used to be
    // unconditionally null, with "another list's sections differ" as the
    // reason — true, and the reason to ASK rather than to decide.
    section_id: sectionId,
    color_label: task.color_label,
    reminders: task.reminders,
    // Copy lands in another list whose members differ — start unassigned.
    assignees: [],
    sound: task.sound,
  });
  // The copy of the task itself stands: a subtask's failure never reads as
  // "nothing was changed" (decision 277).
  try {
    for (const child of children) {
      await apiCreateTask({
        list_id: targetListId,
        title: child.title,
        description: child.description,
        status: child.status,
        priority: child.priority,
        effort: child.effort,
        scheduled_date: child.scheduled_date,
        scheduled_time: bare ? null : child.scheduled_time,
        deadline_date: child.deadline_date,
        deadline_time: bare ? null : child.deadline_time,
        deadline_reminder_days: child.deadline_reminder_days,
        recurrence: child.recurrence,
        parent_id: newParent.id,
        // Children file where their parent does; a family split across
        // sections is the same surprise as one split across lists.
        section_id: sectionId,
        color_label: child.color_label,
        reminders: child.reminders,
        assignees: [],
        sound: child.sound,
      });
    }
  } catch (err) {
    throw afterLanded(err, 'subtasks');
  }
  return [];
}

