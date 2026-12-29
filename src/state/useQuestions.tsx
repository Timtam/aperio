import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';

import type { Asker, Question } from '@aperio/shared';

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
  const isAsking = useRef(false);
  const answerRef = useRef<((choice: string | null) => void) | null>(null);
  // Where the focus was before the first question. As the next one opens, the one before
  // has gone, and the focus is nowhere.
  const cameFrom = useRef<HTMLElement | null>(null);
  const isFirst = useRef(true);
  const isShown = useRef(false);

  const answer = useCallback((choice: string | null) => {
    const resolve = answerRef.current;
    answerRef.current = null;
    resolve?.(choice);
  }, []);

  const asker = useMemo<Asker>(
    () => ({
      ask: (question) =>
        new Promise((resolve) => {
          // The view is gone and nobody would see it, or another question is up.
          if (!isShown.current || answerRef.current !== null) {
            resolve(null);
            return;
          }
          if (isFirst.current) {
            const focused = document.activeElement;
            cameFrom.current = focused instanceof HTMLElement ? focused : null;
            isFirst.current = false;
          }
          isAsking.current = true;
          answerRef.current = resolve;
          setQuestion(question);
        }),
      done: () => {
        isAsking.current = false;
        setQuestion(null);
      },
    }),
    [],
  );

  const begin = useCallback(() => {
    if (isAsking.current) return null;
    isAsking.current = true;
    isFirst.current = true;
    return asker;
  }, [asker]);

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
