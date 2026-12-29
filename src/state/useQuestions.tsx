import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';

import { oneRunAtATime, type Asker, type Question } from '@aperio/shared';

import { QuestionDialog } from '../components/QuestionDialog';

/**
 * Shows what the core asks, one question at a time. The caller renders `questionDialog`
 * once.
 *
 * `begin` gives the way to ask, for one run of questions; `null` while another is on. A
 * question stays up after its answer until the next one comes or nothing more is asked:
 * between two of them the focus would be in the view behind, which would be read out and
 * take the next key.
 */
export function useQuestions(): { begin: () => Asker | null; questionDialog: ReactNode } {
  const [question, setQuestion] = useState<Question | null>(null);
  const [takeTurn] = useState(oneRunAtATime);
  const answerRef = useRef<((choice: string | null) => void) | null>(null);
  // Where the focus was before the first question. As the next one opens, the one before
  // has gone, and the focus is nowhere.
  const cameFrom = useRef<HTMLElement | null>(null);
  const isShown = useRef(false);

  const answer = useCallback((choice: string | null) => {
    const resolve = answerRef.current;
    answerRef.current = null;
    resolve?.(choice);
  }, []);

  const begin = useCallback(() => {
    let isFirst = true;
    return takeTurn({
      ask: (question) =>
        new Promise((resolve) => {
          // The view is gone, and nobody would see it.
          if (!isShown.current) {
            resolve(null);
            return;
          }
          if (isFirst) {
            const focused = document.activeElement;
            cameFrom.current = focused instanceof HTMLElement ? focused : null;
            isFirst = false;
          }
          answerRef.current = resolve;
          setQuestion(question);
        }),
      done: () => setQuestion(null),
    });
  }, [takeTurn]);

  // A question whose view goes is left without an answer.
  useEffect(() => {
    isShown.current = true;
    return () => {
      isShown.current = false;
      answer(null);
    };
  }, [answer]);

  return {
    begin,
    questionDialog: question && (
      <QuestionDialog
        key={question.id}
        question={question}
        onAnswer={answer}
        returnFocusRef={cameFrom}
      />
    ),
  };
}
