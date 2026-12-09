import { useId, useRef } from 'react';

import type { WeekdayQuestionText } from '@aperio/shared';

import { Modal } from './Modal';

export interface WeekdayQuestionDialogProps {
  isOpen: boolean;
  /** The question as `weekdayQuestion` words it (138a). */
  question: WeekdayQuestionText;
  /** "Zeitzone nicht ändern". Asked at a pick, also Escape and the close
   *  button: nothing changes. */
  onKeep: () => void;
  /** "Abbrechen", Escape and the close button, where the question is asked
   *  at a save (H9, `question.cancel`): nothing is saved. */
  onCancel?: () => void;
  /** One of the answers the core can carry out. */
  onAnswer: (answer: 'rule' | 'now') => void;
}

/**
 * The weekday question on the desktop (DESIGN-series-time-zone.md, "Die
 * Wochentag-Frage (15a)", in the wording and order of 138a): asked after a
 * zone was chosen for a stored series whose start falls on another day on the
 * new clock, and at a save that settles such a change a switch left (H9).
 *
 * Not a `ConfirmDialog`: that one closes after every action and styles its
 * confirm button as dangerous, and none of these choices is. Asked at a pick,
 * the buttons are "Zeitzone nicht ändern" first, with the first focus, then
 * the rule's answer and the answer where the events fall now. Asked at a
 * save, "Abbrechen" comes first, with the first focus, and Escape does it;
 * "Zeitzone nicht ändern" follows where keeping the series' zone can be saved
 * (`keep`). An answer the core refuses has no button, and the message says
 * why. The message is every button's description, so it is read with
 * whichever button has the focus. The caller closes the dialog; the Modal
 * then puts the focus back on what opened it.
 */
export function WeekdayQuestionDialog({
  isOpen,
  question,
  onKeep,
  onCancel,
  onAnswer,
}: WeekdayQuestionDialogProps) {
  const firstRef = useRef<HTMLButtonElement>(null);
  const messageId = useId();
  const cancel = question.cancel !== undefined && onCancel !== undefined ? onCancel : null;
  return (
    <Modal
      isOpen={isOpen}
      onClose={cancel ?? onKeep}
      title={question.title}
      initialFocusRef={firstRef}
      className="modal--confirm-wide"
      dismissOnBackdrop={false}
    >
      <p id={messageId} className="form__message">
        {question.message}
      </p>
      <div className="form__actions form__actions--stacked">
        {cancel !== null && (
          <button
            ref={firstRef}
            type="button"
            onClick={cancel}
            className="form__action"
            aria-describedby={messageId}
          >
            {question.cancel}
          </button>
        )}
        {question.keep !== undefined && (
          <button
            ref={cancel === null ? firstRef : undefined}
            type="button"
            onClick={onKeep}
            className="form__action"
            aria-describedby={messageId}
          >
            {question.keep}
          </button>
        )}
        {question.answers.map(({ answer, label }, index) => (
          <button
            key={answer}
            ref={cancel === null && question.keep === undefined && index === 0 ? firstRef : undefined}
            type="button"
            onClick={() => onAnswer(answer)}
            className="form__action"
            aria-describedby={messageId}
          >
            {label}
          </button>
        ))}
      </div>
    </Modal>
  );
}
