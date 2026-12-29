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
 *
 * `inTurn` starts a run once those before it are through: a drop during a slow write would
 * otherwise be lost without a word. One about an `item` that has a run already is left out,
 * as it would start from what the item was before. `onUnasked` is called where the view has
 * gone by the time there is something to ask.
 */
export function useQuestions(): {
  begin: () => Asker | null;
  inTurn: (
    item: string,
    run: (asker: Asker) => Promise<unknown>,
    onUnasked: () => void,
  ) => void;
  questionDialog: ReactNode;
} {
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

  const last = useRef<Promise<unknown>>(Promise.resolve());
  const inHand = useRef(new Set<string>());
  const inTurn = useCallback(
    (item: string, run: (asker: Asker) => Promise<unknown>, onUnasked: () => void) => {
      if (inHand.current.has(item)) return;
      inHand.current.add(item);
      const next = async () => {
        const asker = begin();
        if (asker === null) return;
        const ask = (question: Question) => {
          if (isShown.current) return asker.ask(question);
          onUnasked();
          return Promise.resolve(null);
        };
        await run({ ...asker, ask });
      };
      last.current = last.current
        .then(next, next)
        .finally(() => inHand.current.delete(item));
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
