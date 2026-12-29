// Doing something the core asks about (`cal_core::question`).

import type { Choice } from './generated/Choice';
import type { Message } from './generated/Message';
import type { Question } from './generated/Question';

export type { Choice, Question };

/** The answers given so far: the choice taken, by the question's id. */
export type Answers = Record<string, string>;

/** What the core gives back: its next question, or what became of it. */
export type Step<T> =
  | ({ step: 'ask' } & Question)
  | { step: 'refused'; why: Message }
  | ({ step: 'done' } & T);

/** Shows one question; the id of the choice taken, `null` where none was. */
export type Ask = (question: Question) => Promise<string | null>;

/**
 * Start `start` until it is through: with every question answered by `ask`, it is
 * started again with one answer more. `null` where a question was left without an
 * answer: nothing happened then.
 */
export async function through<T>(
  start: (answers: Answers) => Promise<Step<T>>,
  ask: Ask,
): Promise<Exclude<Step<T>, { step: 'ask' }> | null> {
  const answers: Answers = {};
  for (;;) {
    const step = await start({ ...answers });
    if (step.step !== 'ask') return step as Exclude<Step<T>, { step: 'ask' }>;
    const taken = await ask(step);
    if (taken == null) return null;
    answers[step.id] = taken;
  }
}
