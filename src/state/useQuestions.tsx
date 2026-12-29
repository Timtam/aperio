import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';

import type { Ask, Question } from '@aperio/shared';

import { QuestionDialog } from '../components/QuestionDialog';

/** Shows what the core asks, one question at a time. The caller renders `questionDialog`
 *  once. */
export function useQuestions(): { ask: Ask; questionDialog: ReactNode } {
  const [question, setQuestion] = useState<Question | null>(null);
  const answerRef = useRef<((choice: string | null) => void) | null>(null);

  const answer = useCallback((choice: string | null) => {
    const resolve = answerRef.current;
    answerRef.current = null;
    setQuestion(null);
    resolve?.(choice);
  }, []);

  const ask = useCallback<Ask>(
    (question) =>
      new Promise((resolve) => {
        // Another one still open is left without an answer.
        answerRef.current?.(null);
        answerRef.current = resolve;
        setQuestion(question);
      }),
    [],
  );

  // So is one whose view goes.
  useEffect(() => () => answerRef.current?.(null), []);

  return {
    ask,
    questionDialog: question && (
      <QuestionDialog key={question.id} question={question} onAnswer={answer} />
    ),
  };
}
