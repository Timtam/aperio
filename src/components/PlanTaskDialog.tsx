import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import type { Task } from '../api/types';
import { dayOffers, parseDayKey, type TaskChange } from '@aperio/shared';
import { useDateFormat } from '../intl/dateFormat';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { useSettings } from '../state/useSettings';
import { useTaskActions } from '../state/useTaskActions';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { Modal } from './Modal';

/**
 * Plan-task dialog (DESIGN.md §9.3 — "Einplanen aus dem Backlog").
 *
 * Triggered by Shift+D on a focused task. Lets the user pick a
 * scheduled date with three flavours:
 *
 *   - **Quick presets** (today, tomorrow, the weekend, next week) — each
 *     says its date, the dominant interaction for backlog grooming
 *   - **Custom date** — native `<input type="date">` for any other
 *     date; tab-accessible, screen reader friendly via aria-label
 *   - **Back to backlog** — takes the plan away and keeps the deadline
 *
 * What each makes of the task is the core's (`cal_core::task_change`).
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

export function PlanTaskDialog({
  isOpen,
  onClose,
  task,
  onPlanned,
}: PlanTaskDialogProps) {
  const { t } = useTranslation();
  const fmt = useDateFormat();
  const { weekStartsOn } = useSettings();
  const announce = useAnnouncer();
  const { change } = useTaskActions();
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

  const inWords = useCallback(
    (dayKey: string) => {
      const day = parseDayKey(dayKey);
      return day === null ? dayKey : fmt.format(day, 'PPPP');
    },
    [fmt],
  );

  const commit = useCallback(
    async (choice: TaskChange) => {
      if (!task) return;
      setSubmitting(true);
      setError(null);
      const { said, stands } = await change(task, choice);
      setSubmitting(false);
      if (stands === 'nothing') {
        setError(said);
        return;
      }
      onPlanned();
      // It landed without all of it (273): said in place of the form, which only closes.
      if (stands === 'partly') {
        showNotice(said);
        return;
      }
      announce(said);
      onClose();
    },
    [task, change, announce, onPlanned, onClose, showNotice],
  );

  if (!task) return null;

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
          {dayOffers(weekStartsOn).map(({ name, day }, at) => (
            <button
              key={name}
              ref={at === 0 ? todayRef : undefined}
              type="button"
              className="form__action"
              onClick={() => void commit({ change: 'plan', day })}
              aria-disabled={submitting || undefined}
            >
              {t(`dialogs.quickDate.${name}`, { date: inWords(day) })}
            </button>
          ))}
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
              void commit({ change: 'plan', day: customDate });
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
          onClick={() => void commit({ change: 'to_backlog' })}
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

