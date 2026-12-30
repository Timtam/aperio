import { useId, useRef, type RefObject } from 'react';
import { useTranslation } from 'react-i18next';

import { say, type Question } from '@aperio/shared';

import { FocusableNote } from '../a11y/FocusableNote';
import { Modal } from './Modal';

/**
 * A question the core asks (`cal_core::question`), with a button for each of its choices
 * and one that takes none: whoever cancels leaves everything as it is.
 *
 * The first focus is on a choice that takes nothing away, or on Cancel where there is
 * none or the core wants it there, so that nobody deletes by pressing Enter too often. The question itself is read
 * as the dialog opens. One of many sentences, or one that is only there to be read, stands
 * sentence by sentence, each a stop of its own to read it again.
 */
export function QuestionDialog({
  question,
  onAnswer,
  returnFocusRef,
}: {
  question: Question;
  /** The id of the choice taken, `null` where none was. */
  onAnswer: (choice: string | null) => void;
  /** Where the focus was before the first question of a row of them. */
  returnFocusRef?: RefObject<HTMLElement | null>;
}) {
  const { t, i18n } = useTranslation();
  const textId = useId();
  const startRef = useRef<HTMLButtonElement>(null);
  const start = question.leaves_first
    ? null
    : (question.choices.find((choice) => !choice.destructive)?.id ?? null);
  const isLong = question.choices.length > 2;
  const isRead = question.choices.length === 0 || question.text.length > 3;
  const words = (message: Question['text']) => say(message, t, i18n.language);

  return (
    <Modal
      isOpen
      onClose={() => onAnswer(null)}
      title={words(question.title)}
      className={isLong ? 'modal--confirm modal--confirm-wide' : 'modal--confirm'}
      dismissOnBackdrop={false}
      initialFocusRef={startRef}
      returnFocusRef={returnFocusRef}
      describedById={textId}
    >
      {isRead ? (
        <div id={textId}>
          {question.text.map((sentence, at) => (
            <FocusableNote key={at} className="form__message">
              {words([sentence])}
            </FocusableNote>
          ))}
        </div>
      ) : (
        <p id={textId} className="form__message">
          {words(question.text)}
        </p>
      )}
      <div className={isLong ? 'form__actions form__actions--stacked' : 'form__actions'}>
        <button
          ref={start === null ? startRef : undefined}
          type="button"
          onClick={() => onAnswer(null)}
          className="form__action"
        >
          {question.leave ? words(question.leave) : t('dialogs.confirm.cancel')}
        </button>
        {question.choices.map(({ id, label, destructive }) => (
          <button
            key={id}
            ref={id === start ? startRef : undefined}
            type="button"
            onClick={() => onAnswer(id)}
            className={`form__action${destructive ? ' form__action--danger' : ''}`}
          >
            {words(label)}
          </button>
        ))}
      </div>
    </Modal>
  );
}
