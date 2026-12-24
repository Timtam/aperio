import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import { updateTask } from '../api/client';
import type { Task } from '../api/types';
import {
  eventWriteLeftover,
  formatIsoDate,
  isoNextMonday,
  isoToday,
  isoTomorrow,
  writeErrorMessage,
} from '@aperio/shared';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { withWaiting } from '../state/waitingWords';
import { Modal } from './Modal';

/**
 * Plan-task dialog (DESIGN.md §9.3 — "Einplanen aus dem Backlog").
 *
 * Triggered by Shift+D on a focused task. Lets the user pick a
 * scheduled date with three flavours:
 *
 *   - **Quick presets** (Heute / Morgen / Nächste Woche) — radio-button
 *     style buttons, the dominant interaction for backlog grooming
 *   - **Custom date** — native `<input type="date">` for any other
 *     date; tab-accessible, screen reader friendly via aria-label
 *   - **Back to backlog** — clears `scheduled_date` only (KEEPS the
 *     deadline — it's independent data); reopens the task. Status flips
 *     to `Open` if it was anything else.
 *
 * Save dispatches `update_task` against the backend; the dialog
 * doesn't reach into useTasks/useEvents directly — `invalidateData()`
 * bumps the global counter and both hooks refetch.
 *
 * Auto-focus lands on the first quick-preset (Today) — the most
 * frequently-used action. Esc cancels without writing.
 */
export interface PlanTaskDialogProps {
  isOpen: boolean;
  onClose: () => void;
  task: Task | null;
  onPlanned: () => void;
}

type Choice =
  | { kind: 'date'; iso: string }
  | { kind: 'backlog' };

export function PlanTaskDialog({
  isOpen,
  onClose,
  task,
  onPlanned,
}: PlanTaskDialogProps) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const titleId = useId();
  const hintId = useId();
  const todayRef = useRef<HTMLButtonElement>(null);

  // Local custom-date input — preserved across re-renders while the
  // dialog is open so the user can type a partial date, click Today
  // by mistake, click custom again, and find their text.
  const [customDate, setCustomDate] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { notice, showNotice } = useCloseOnlyNotice();

  // Reset on open: preload the custom input with the task's current
  // scheduled date (if any) so editing-after-planning is one keypress
  // less work.
  useEffect(() => {
    if (!isOpen) return;
    setCustomDate(task?.scheduled_date ?? '');
    setError(null);
    queueMicrotask(() => todayRef.current?.focus());
  }, [isOpen, task]);

  const commit = useCallback(
    async (choice: Choice) => {
      if (!task) return;
      setSubmitting(true);
      setError(null);
      try {
        const updated: Task = {
          ...task,
          scheduled_date: choice.kind === 'date' ? choice.iso : null,
          // Picking a specific day drops the per-day time too; the
          // task is being moved as a whole, so the previously planned
          // minute (if any) doesn't transfer to the new date.
          scheduled_time:
            choice.kind === 'date' ? null : task.scheduled_time,
          // "Back to backlog" only UNSCHEDULES — it keeps the deadline. A
          // deadline is independent data (when it's due, not when you planned
          // to do it); a backlog task with a deadline still shows on its
          // deadline day + the backlog deadline rail. (Dropping it here was a
          // data-loss bug.)
          deadline_date: task.deadline_date,
          deadline_time: task.deadline_time,
          ...(choice.kind === 'backlog' && task.status === 'completed'
            ? { status: 'open', completed_at: null }
            : {}),
          // Bump the timestamp so sync engines pick up the change.
          updated_at: new Date().toISOString(),
        };
        const saved = await updateTask(updated, { before: task, mayWait: true });
        const announcement =
          choice.kind === 'date'
            ? t('dialogs.plan.plannedAnnouncement', {
                title: task.title,
                date: formatIsoDate(choice.iso),
              })
            : t('dialogs.plan.backloggedAnnouncement', {
                title: task.title,
              });
        announce(await withWaiting(announcement, [saved], t));
        onPlanned();
        onClose();
      } catch (err) {
        // The plan landed without one of its follow-up steps (273): said in
        // place of the form, which only closes, and the data reloads.
        if (eventWriteLeftover(err)) {
          onPlanned();
          showNotice(writeErrorMessage(err, t));
          return;
        }
        setError(writeErrorMessage(err, t));
      } finally {
        setSubmitting(false);
      }
    },
    [task, t, announce, onPlanned, onClose, showNotice],
  );

  if (!task) return null;

  const todayIso = isoToday();
  const tomorrowIso = isoTomorrow();
  const nextWeekIso = isoNextMonday();

  if (notice) {
    return (
      <CloseOnlyNotice
        title={t('dialogs.plan.title', { title: task.title })}
        sentence={notice}
        onClose={onClose}
      />
    );
  }

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('dialogs.plan.title', { title: task.title })}
      className="modal--form modal--plan"
    >
      <p id={hintId} className="form__hint">
        {t('dialogs.plan.hint')}
      </p>
      {error && (
        <p role="alert" className="form__error">
          {error}
        </p>
      )}
      <div
        className="plan-dialog"
        role="group"
        aria-labelledby={titleId}
        aria-describedby={hintId}
      >
        <h3 id={titleId} className="form__label">
          {t('dialogs.plan.quickPresets')}
        </h3>
        <div className="plan-dialog__presets">
          <button
            ref={todayRef}
            type="button"
            className="form__action"
            onClick={() => void commit({ kind: 'date', iso: todayIso })}
            aria-disabled={submitting || undefined}
          >
            {t('dialogs.plan.today')}
          </button>
          <button
            type="button"
            className="form__action"
            onClick={() => void commit({ kind: 'date', iso: tomorrowIso })}
            aria-disabled={submitting || undefined}
          >
            {t('dialogs.plan.tomorrow')}
          </button>
          <button
            type="button"
            className="form__action"
            onClick={() => void commit({ kind: 'date', iso: nextWeekIso })}
            aria-disabled={submitting || undefined}
          >
            {t('dialogs.plan.nextWeek')}
          </button>
        </div>

        <label className="form__field plan-dialog__custom">
          <span className="form__label">{t('dialogs.plan.customDate')}</span>
          <input
            type="date"
            value={customDate}
            onChange={(e) => setCustomDate(e.target.value)}
            aria-describedby={hintId}
          />
          <button
            type="button"
            className="form__action"
            onClick={() => {
              if (!customDate) {
                setError(t('dialogs.plan.customDateRequired'));
                return;
              }
              void commit({ kind: 'date', iso: customDate });
            }}
            aria-disabled={submitting || undefined}
          >
            {t('dialogs.plan.applyCustom')}
          </button>
        </label>

        <div className="plan-dialog__separator" role="presentation" />

        <button
          type="button"
          className="form__action form__action--secondary"
          onClick={() => void commit({ kind: 'backlog' })}
          aria-disabled={submitting || undefined}
        >
          {t('dialogs.plan.backToBacklog')}
        </button>
      </div>

      <div className="form__actions">
        <button
          type="button"
          onClick={onClose}
          className="form__action"
          aria-disabled={submitting || undefined}
        >
          {t('dialogs.plan.cancel')}
        </button>
      </div>
    </Modal>
  );
}

