import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
} from 'react';
import { useTranslation } from 'react-i18next';

import {
  eventWriteLeftover,
  findOffer,
  offerOptions,
  offerUsable,
  pickedOverOffer,
  selectableTaskLists,
  writeErrorMessage,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { createTask as apiCreateTask } from '../api/client';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { useViewState } from '../state/viewStateContext';
import { readLastUsedTaskList, writeLastUsedTaskList } from './lastUsedTaskList';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { withWaiting } from '../state/waitingWords';
import { Modal } from './Modal';
import { QuickDateButton } from './QuickDateButton';
import { TitleSuggestBox } from './TitleSuggestBox';
import {
  rankTaskSuggestions,
  useTitleSuggestions,
} from '../state/useTitleSuggestions';

/**
 * Quick-add *task* dialog — the task counterpart of {@link QuickAddDialog}.
 *
 * Minimal form for one-tap task capture: title, an optional scheduled day,
 * and the list. Opened via `Alt+N` and the toolbar: the day is the one the
 * calendar has selected (`selectedCalendarDay`); where nothing names a day
 * (the tasks, contacts and year views, the backlog rail) it is empty and the
 * task lands in the backlog.
 * "More details" swaps to the full TaskDialog, carrying the in-progress
 * values along.
 */
export function QuickAddTaskDialog({
  isOpen,
  onClose,
  defaultDate,
}: {
  isOpen: boolean;
  onClose: () => void;
  /** YYYY-MM-DD to schedule the new task on (an activated calendar day).
   *  When omitted the task starts dateless (backlog). */
  defaultDate?: string;
}) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { taskLists, selectedTaskListIds } = useCalendarStore();
  const { showHiddenTaskListTargets } = useViewState();
  const { openTaskDialog, invalidateData } = useDialogState();
  const { notice, showNotice } = useCloseOnlyNotice();

  const initial = useMemo(
    () => buildInitial(taskLists, selectedTaskListIds, defaultDate),
    [taskLists, selectedTaskListIds, defaultDate],
  );

  const [title, setTitle] = useState(initial.title);
  /**
   * Earlier tasks with this name.
   *
   * Picking one does NOT fill the quick-add: it opens the full editor already
   * filled from that task. A one-line capture form has nowhere to put a
   * description, a priority or a repetition, and the whole point of accepting
   * an offer is that all of it comes along.
   */
  const titleMatches = useTitleSuggestions(title, 'tasks', isOpen);
  const titleOptions = useMemo(
    () =>
      offerOptions(
        rankTaskSuggestions(titleMatches, title, offerUsable(taskLists)),
        (task) => task.list_id,
        taskLists,
        (name) => t('suggestions.hintReadOnly', { name }),
      ),
    [titleMatches, title, taskLists, t],
  );
  const [date, setDate] = useState(initial.date);
  const [listId, setListId] = useState(initial.listId);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  // Live mirrors for the pristine check — refs so the reset effect reads the
  // CURRENT fields without listing them as deps.
  const titleRef = useRef(title);
  titleRef.current = title;
  const dateRef = useRef(date);
  dateRef.current = date;
  const listIdRef = useRef(listId);
  listIdRef.current = listId;
  const appliedInitialRef = useRef<Initial | null>(null);
  /**
   * Whether the user MOVED the list picker, recorded when they do it.
   *
   * The event twin's story exactly (see `calendarPickedRef` in
   * QuickAddDialog): this used to be inferred by comparing the picker with the
   * re-derived default, and that default moves on its own — a background
   * catalog refresh, a changed selection. Once it lands on the list the user
   * had picked, the comparison says "untouched" and the offer's list overrules
   * a choice they actually made.
   */
  const listPickedRef = useRef(false);

  // `initial` is a useMemo over the task-list catalog, so it re-derives identity
  // on every background refresh while the dialog is open. Re-applying it then
  // wiped the title the user was typing. The guard is PER FIELD: adopt a
  // re-derived value only for a field the user hasn't touched (its live value
  // still equals the last one we applied), so a late-arriving default list still
  // populates an untouched picker even after the user has typed a title.
  useEffect(() => {
    if (!isOpen) {
      appliedInitialRef.current = null;
      listPickedRef.current = false;
      return;
    }
    const b = appliedInitialRef.current;
    if (b === null) {
      appliedInitialRef.current = { ...initial };
      setTitle(initial.title);
      setDate(initial.date);
      setListId(initial.listId);
      setError(null);
      return;
    }
    if (titleRef.current === b.title) {
      b.title = initial.title;
      setTitle(initial.title);
    }
    if (dateRef.current === b.date) {
      b.date = initial.date;
      setDate(initial.date);
    }
    // A picker the user moved is theirs; a late default must not slide under
    // it, however untouched it looks by value alone.
    if (!listPickedRef.current && listIdRef.current === b.listId) {
      b.listId = initial.listId;
      setListId(initial.listId);
    }
  }, [isOpen, initial]);

  const onSubmit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      const trimmed = title.trim();
      if (!trimmed) {
        setError(t('dialogs.task.titleRequired'));
        return;
      }
      if (!listId) {
        setError(t('dialogs.task.listRequired'));
        return;
      }

      setSubmitting(true);
      try {
        const created = await apiCreateTask(
          {
            list_id: listId,
            title: trimmed,
            description: null,
            status: 'open',
            priority: 'medium',
            effort: 'medium',
            // Empty date → backlog; a chosen day schedules it.
            scheduled_date: date || null,
            scheduled_time: null,
            deadline_date: null,
            deadline_time: null,
            // No per-task countdown override on quick-add → use the global.
            deadline_reminder_days: null,
            recurrence: null,
            parent_id: null,
            section_id: null,
            color_label: null,
            reminders: [],
            assignees: [],
            sound: null,
          },
          { mayWait: true },
        );
        writeLastUsedTaskList(listId);
        const said = t('dialogs.task.created', { title: trimmed });
        announce(await withWaiting(said, [created], t));
        onClose();
      } catch (err) {
        // Something stands that saving again would write twice: an item saved
        // without one of its follow-up steps (273). Said in place of the
        // form, which only closes, and the data reloads.
        if (eventWriteLeftover(err)) {
          invalidateData();
          showNotice(writeErrorMessage(err, t));
          return;
        }
        setError(writeErrorMessage(err, t));
      } finally {
        setSubmitting(false);
      }
    },
    [title, listId, date, announce, onClose, t, invalidateData, showNotice],
  );

  const openFullDialog = useCallback(() => {
    // Hand off by REPLACING the quick-add frame (not close()+push) so the editor
    // inherits the quick-add's trigger and focus returns to the original opener
    // (the calendar grid / task row) when the editor closes.
    openTaskDialog(null, {
      listId: listId || undefined,
      defaultDate: date || undefined,
      // Carry the in-progress title over so it isn't lost on the hand-off.
      defaultTitle: title || undefined,
      replace: true,
    });
  }, [openTaskDialog, listId, date, title]);

  // Writable + checked in the sidebar — the same set TaskDialog offers, plus
  // the current pick so a pre-seeded list never vanishes from its own picker.
  const selectableLists = selectableTaskLists(taskLists, {
    selectedIds: selectedTaskListIds,
    currentId: listId,
    includeHidden: showHiddenTaskListTargets,
  });

  if (notice) {
    return (
      <CloseOnlyNotice
        title={t('dialogs.quickAddTask.title')}
        sentence={notice}
        onClose={onClose}
        className="modal--form modal--narrow"
      />
    );
  }

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('dialogs.quickAddTask.title')}
      className="modal--form modal--narrow"
      dismissOnBackdrop={false}
    >
      <form onSubmit={(e) => void onSubmit(e)} className="form">
        <TitleSuggestBox
          label={t('dialogs.task.fields.title')}
          value={title}
          onChange={setTitle}
          options={titleOptions}
          onAccept={(key) => {
            // By list AND id: two task servers count from the same 1.
            const source = findOffer(titleMatches, key, (task) => task.list_id);
            if (!source) return;
            // `replace`, like "weitere Details": the editor inherits this
            // dialog's frame, so closing it returns focus where the quick-add
            // was opened from rather than to a dialog that is already gone.
            openTaskDialog(null, {
              listId: listId || undefined,
              defaultDate: date || undefined,
              defaultTitle: source.title,
              prefillFrom: source,
              // A list the user moved this dialog's picker to, and left on
              // something other than the default it showed, outranks the one
              // the earlier task lived on (decision 160). Compared with the
              // default AS SHOWN: once picked, the baseline stops following
              // the late defaults (see `listPickedRef`).
              targetPinned: pickedOverOffer(
                listPickedRef.current,
                listId,
                appliedInitialRef.current?.listId,
              ),
              replace: true,
            });
          }}
          required
        />

        <label className="form__field">
          <span className="form__label">
            {t('dialogs.task.fields.scheduled.legend')}
          </span>
          <input
            type="date"
            value={date}
            onChange={(e) => setDate(e.target.value)}
          />
          {/* A task with no date belongs in the backlog, which is the whole
              point of leaving this empty — so the offers sit BESIDE the field
              rather than filling it in for you. */}
          <QuickDateButton onPick={setDate} />
        </label>

        <label className="form__field">
          <span className="form__label">
            {t('dialogs.task.fields.list')}
          </span>
          <select
            value={listId}
            onChange={(e) => {
              listPickedRef.current = true;
              setListId(e.target.value);
            }}
            required
          >
            <option value="" disabled>
              {t('dialogs.task.pickList')}
            </option>
            {selectableLists.map((list) => (
              <option key={list.id} value={list.id}>
                {list.name}
              </option>
            ))}
          </select>
        </label>

        {error && (
          <p role="alert" className="form__error">
            {error}
          </p>
        )}

        <div className="form__actions">
          <button
            type="button"
            onClick={openFullDialog}
            aria-disabled={submitting || undefined}
            className="form__action"
          >
            {t('dialogs.quickAdd.moreDetails')}
          </button>
          <button
            type="button"
            onClick={onClose}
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
            {t('dialogs.create')}
          </button>
        </div>
      </form>
    </Modal>
  );
}

interface Initial {
  title: string;
  date: string;
  listId: string;
}

function buildInitial(
  taskLists: { id: string; read_only: boolean }[],
  selectedTaskListIds: ReadonlySet<string>,
  defaultDate?: string,
): Initial {
  // Default list mirrors TaskDialog: last-used (if still selectable), else the
  // first selectable (writable + checked) list, else any list (degenerate).
  const selectable = selectableTaskLists(taskLists, {
    selectedIds: selectedTaskListIds,
  });
  const lastUsed = readLastUsedTaskList();
  const lastUsedValid =
    lastUsed && selectable.some((l) => l.id === lastUsed) ? lastUsed : null;
  return {
    title: '',
    // Dateless by default → backlog; an activated calendar day schedules it.
    date: defaultDate ?? '',
    listId: lastUsedValid ?? selectable[0]?.id ?? taskLists[0]?.id ?? '',
  };
}
