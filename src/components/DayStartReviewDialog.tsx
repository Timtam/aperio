import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import {
  dayStartActions,
  lastingKey,
  NOT_READ,
  openReview,
  priorityMarker,
  prioritySuffix,
  type ReviewButton,
  type ReviewRow,
  type ReviewSection,
  reviewSections,
  type ReviewSurface,
  type ReviewTold,
  rowSaid,
  say,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useDialogState } from '../state/dialogStateContext';
import { useQuestions } from '../state/useQuestions';
import { useSettings } from '../state/useSettings';
import { useTaskActions } from '../state/useTaskActions';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { Modal } from './Modal';
import { PendingGlyph } from './PendingGlyph';

export interface DayStartReviewDialogProps {
  onClose: () => void;
  /** What the start of the day did, said with the first words of the review: before it, the
   *  hint the review says on opening would cut it off. */
  lead?: string;
  /** The lead was said. The review comes back from a dialog opened over it, without it. */
  onLeadSaid?: () => void;
}

/**
 * The review of the day (DESIGN.md §9.5): tasks whose deadline or day has passed, each to be
 * decided on, and what you are reminded of today. What it holds and does is the core's
 * (`host_core::day_start`), what it says as you go through it `openReview`'s.
 */
export function DayStartReviewDialog({ onClose, lead, onLeadSaid }: DayStartReviewDialogProps) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const announce = useAnnouncer();
  const { invalidateData, openTaskDialog, dataVersion } = useDialogState();
  const settings = useSettings();
  const { priorityScale } = settings;
  const taskActions = useTaskActions();
  const actions = useMemo(
    () => dayStartActions(t, language, taskActions),
    [t, language, taskActions],
  );
  const { begin, questionDialog } = useQuestions();

  const [shown, setShown] = useState(NOT_READ);
  const surface: ReviewSurface = {
    t,
    actions,
    show: setShown,
    say: announce,
    leadSaid: onLeadSaid,
    close: onClose,
    changed: invalidateData,
  };
  const surfaceNow = useRef(surface);
  useLayoutEffect(() => {
    surfaceNow.current = surface;
  });
  const [review] = useState(() =>
    openReview({ lead: lead ?? '', opensOnHint: true }, () => surfaceNow.current),
  );
  useEffect(() => {
    void review.read();
  }, [review, dataVersion, settings]);
  useEffect(() => () => review.leave(), [review]);
  const { left, notice, isBusy } = shown;

  // The dialog opens by itself, and its first button is deep in a list. The intro is always
  // there, and inside the application body, where a screen reader stays in focus mode.
  const introRef = useRef<HTMLParagraphElement>(null);
  // A row takes its buttons and the focus along, which would leave the application body. It
  // goes to the next row, or to the intro, which tells what the review shows now. A layout
  // effect comes before the last resort of `Modal`.
  const act = (acts: () => Promise<ReviewTold | null>) => void review.act(acts);
  const wasShown = useRef(false);
  const isAsking = questionDialog !== null;
  const wasAsking = useRef(false);
  useLayoutEffect(() => {
    const askedBefore = wasAsking.current;
    wasAsking.current = isAsking;
    const shownBefore = wasShown.current;
    wasShown.current = left !== null;
    // On opening it goes to the intro, and while a question is up it belongs there.
    if (isAsking || !shownBefore) return;
    const repark = () => {
      // Also its close button is a place to stay at, and so is another dialog over it: the
      // question on quitting comes at any time.
      const at = document.activeElement;
      if (at?.closest('[role="dialog"][aria-modal="true"]')) return;
      const dialog = introRef.current?.closest('[role="dialog"]');
      const next = dialog?.querySelector<HTMLElement>('.missed-tasks__actions button');
      (next ?? introRef.current)?.focus({ preventScroll: true });
    };
    if (!askedBefore) {
      repark();
      return;
    }
    // It gives the focus back by itself, unless that row has gone meanwhile.
    const frame = requestAnimationFrame(repark);
    return () => cancelAnimationFrame(frame);
  }, [isAsking, left]);

  if (notice !== null) {
    return (
      <CloseOnlyNotice
        title={t('dialogs.dayStartReview.title')}
        sentence={notice}
        onClose={onClose}
      />
    );
  }
  if (left === null) return null;

  const { reminders, holds } = left;
  const { deadlines, carryOver } = reviewSections(left, t, actions, begin);
  const isOnlyReminders = holds === 'reminders';
  const hint = t(
    isOnlyReminders
      ? 'dialogs.dayStartReview.hintRemindersOnly'
      : 'dialogs.dayStartReview.hint',
  );

  /** A row without its buttons: the one stop of a screen reader on its words. */
  const rowTitle = (row: ReviewRow) => {
    const { task, why } = row;
    const { priority } = task;
    const marker = priorityMarker(priority, priorityScale);
    return (
      <div
        className="missed-tasks__title"
        tabIndex={0}
        aria-label={rowSaid(row, t, language, prioritySuffix(t, priority, priorityScale))}
      >
        <span className="missed-tasks__name" aria-hidden="true">
          {task.title}
        </span>
        <PendingGlyph item={task} />
        {marker && (
          <span className="missed-tasks__priority" aria-hidden="true">
            {marker}
          </span>
        )}
        <span className="missed-tasks__deadline" aria-hidden="true">
          {say(why, t, language)}
        </span>
      </div>
    );
  };

  function button<T>({ label, look, act: acts }: ReviewButton<T>, on: T) {
    return (
      <button
        key={label}
        type="button"
        className={`form__action${look ? ` form__action--${look}` : ''}`}
        onClick={() => act(() => acts(on))}
        aria-disabled={isBusy || undefined}
      >
        {label}
      </button>
    );
  }

  const section = (shows: ReviewSection | null) =>
    shows && (
      <section className="day-start-review__section">
        <h3 className="day-start-review__heading">{shows.heading}</h3>
        <ul className="missed-tasks__list" aria-label={shows.listLabel}>
          {shows.rows.map((row) => (
            <li key={lastingKey(row.task)} className="missed-tasks__row">
              {rowTitle(row)}
              <div className="missed-tasks__actions">
                {shows.each.map((does) => button(does, row.task))}
              </div>
            </li>
          ))}
        </ul>
        <div className="day-start-review__section-actions">
          {shows.all.map((does) => button(does, shows.rows.map(({ task }) => task)))}
        </div>
      </section>
    );

  return (
    <>
      <Modal
        isOpen
        onClose={isOnlyReminders ? review.acknowledge : () => void review.putOff()}
        title={t('dialogs.dayStartReview.title')}
        className="modal--form modal--day-start-review"
        initialFocusRef={introRef}
        // A click beside it is no decision to put the day off.
        dismissOnBackdrop={false}
      >
        {/* A paragraph has no name of its own: without the label NVDA would say the title
            of the dialog alone. */}
        <p ref={introRef} tabIndex={-1} className="form__hint" aria-label={hint}>
          {hint}
        </p>

        {section(deadlines)}

        {reminders.length > 0 && (
          <section className="day-start-review__section day-start-review__section--reminders">
            <h3 className="day-start-review__heading">
              {t('dialogs.dayStartReview.reminders.heading')}
            </h3>
            {reminders.map(({ of, summary, rows }) => (
              <div key={of} className="day-start-review__reminder-group">
                {/* It names the list: a label on that would have it read twice. */}
                <p className="day-start-review__reminder-summary">{say(summary, t, language)}</p>
                <ul className="missed-tasks__list">
                  {rows.map((row) => (
                    <li key={lastingKey(row.task)} className="missed-tasks__row">
                      <button
                        type="button"
                        className="day-start-review__reminder-task"
                        onClick={() => openTaskDialog(row.task)}
                        aria-label={rowSaid(row, t, language)}
                      >
                        <span aria-hidden="true">{row.task.title}</span>
                        <PendingGlyph item={row.task} />
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </section>
        )}

        {section(carryOver)}

        <div className="form__actions">
          {isOnlyReminders ? (
            <button
              type="button"
              className="form__action form__action--primary"
              onClick={review.acknowledge}
            >
              {t('dialogs.dayStartReview.acknowledge')}
            </button>
          ) : (
            <button type="button" className="form__action" onClick={() => void review.putOff()}>
              {t('dialogs.dayStartReview.snooze')}
            </button>
          )}
        </div>
      </Modal>
      {questionDialog}
    </>
  );
}
