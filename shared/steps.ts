// Doing something the core asks about (`cal_core::question`).

import type { Choice } from './generated/Choice';
import type { Message } from './generated/Message';
import type { Question } from './generated/Question';

export type { Choice, Question };

/** The answers given so far: the choice taken, by the question's id. */
export type Answers = Record<string, string>;

/** What the core gives back: its next question, that it has no other, or what became of
 *  it. */
export type Step<T> =
  | ({ step: 'ask' } & Question)
  | { step: 'ready' }
  | { step: 'refused'; why: Message }
  | ({ step: 'done' } & T);

/** How a frontend asks. */
export interface Asker {
  /** Shows one question; the id of the choice taken, `null` where none was. */
  ask(question: Question): Promise<string | null>;
  /** Nothing more is asked, whatever comes of it. A frontend that would show what is
   *  behind between two questions keeps the last one up until then. */
  done(): void;
}

/**
 * Lets one run of questions ask at a time. What it answers takes the asker of a run, and
 * gives `null` while another one is on, also before its first question is up.
 */
export function oneRunAtATime(): (asker: Asker) => Asker | null {
  let running: Asker | null = null;
  return (asker) => {
    if (running !== null) return null;
    const run: Asker = {
      ask(question) {
        // The core may ask again after `done`, where the event has changed meanwhile.
        if (running !== null && running !== run) return Promise.resolve(null);
        running = run;
        return asker.ask(question);
      },
      done() {
        if (running !== run) return;
        running = null;
        asker.done();
      },
    };
    running = run;
    return run;
  };
}

type Outcome<T> = Exclude<Step<T>, { step: 'ask' } | { step: 'ready' }>;

/**
 * Start `start` until it is through: with every question answered by `asker`, it is
 * started again with one answer more, and with `go` once nothing is left to ask. `null`
 * where a question was left without an answer: nothing happened then.
 */
export async function through<T>(
  start: (answers: Answers, go: boolean) => Promise<Step<T>>,
  asker: Asker,
): Promise<Outcome<T> | null> {
  const answers: Answers = {};
  let go = false;
  try {
    for (;;) {
      const step = await start({ ...answers }, go);
      go = step.step === 'ready';
      if (step.step === 'ready') {
        asker.done();
      } else if (step.step === 'ask') {
        const taken = await asker.ask(step);
        if (taken == null) return null;
        answers[step.id] = taken;
      } else {
        return step as Outcome<T>;
      }
    }
  } finally {
    asker.done();
  }
}
