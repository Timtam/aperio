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
 * take the next key. `onUnasked` is called where the view has gone by the time there is
 * something to ask.
 *
 * `inTurn` starts a run once those before it are through, and resolves with it: a drop during
 * a slow write would otherwise be lost without a word.
 */
export function useQuestions(): {
  begin: (onUnasked?: () => void) => Asker | null;
  inTurn: (run: (asker: Asker) => Promise<unknown>, onUnasked: () => void) => Promise<void>;
  questionDialog: ReactNode;
} {
  /** `turn`: each is read out, also one that is asked again, or that takes the place of
   *  another run's. */
  const [shown, setShown] = useState<{ question: Question; turn: number } | null>(null);
  const turn = useRef(0);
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

  const begin = useCallback((onUnasked?: () => void) => {
    let isFirst = true;
    return takeTurn({
      ask: (question) =>
        new Promise((resolve) => {
          // The view is gone, and nobody would see it.
          if (!isShown.current) {
            onUnasked?.();
            resolve(null);
            return;
          }
          if (isFirst) {
            const focused = document.activeElement;
            const isSomewhere = focused instanceof HTMLElement && focused !== document.body;
            cameFrom.current = isSomewhere ? focused : null;
            isFirst = false;
          }
          answerRef.current = resolve;
          turn.current += 1;
          setShown({ question, turn: turn.current });
        }),
      done: () => setShown(null),
    });
  }, [takeTurn]);

  const last = useRef(Promise.resolve());
  const inTurn = useCallback(
    (run: (asker: Asker) => Promise<unknown>, onUnasked: () => void) => {
      const next = async () => {
        const asker = begin(onUnasked);
        if (asker !== null) await run(asker);
      };
      last.current = last.current.then(next, next);
      return last.current;
    },
    [begin],
  );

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
    inTurn,
    questionDialog: shown && (
      <QuestionDialog
        key={shown.turn}
        question={shown.question}
        onAnswer={answer}
        returnFocusRef={cameFrom}
      />
    ),
  };
}
