// Doing something the core asks about (`cal_core::question`).

import type { Ahead } from './generated/Ahead';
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
  | ({ step: 'ready' } & Ahead)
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

/** Begins a run of questions. */
export interface TakeTurn {
  /** `null` while another one is on, also before its first question is up. */
  (asker: Asker): Asker | null;
  /** For what asks by itself: its first question waits until no other run is on. */
  (asker: Asker, once: 'free'): Asker;
}

/** Lets one run of questions ask at a time. */
export function oneRunAtATime(): TakeTurn {
  let running: Asker | null = null;
  let waiting: (() => void)[] = [];
  function begin(asker: Asker): Asker | null;
  function begin(asker: Asker, once: 'free'): Asker;
  function begin(asker: Asker, once?: 'free'): Asker | null {
    if (running !== null && once === undefined) return null;
    const run: Asker = {
      async ask(question) {
        // The core may ask again after `done`: where the event has changed meanwhile, or once
        // it has looked at a dataset. Another run that is on by then comes first.
        while (running !== null && running !== run) {
          await new Promise<void>((resolve) => waiting.push(resolve));
        }
        running = run;
        return asker.ask(question);
      },
      done() {
        if (running !== run) return;
        running = null;
        asker.done();
        const next = waiting;
        waiting = [];
        next.forEach((goOn) => goOn());
      },
    };
    if (once === undefined) running = run;
    return run;
  }
  return begin;
}

/** Asks in a run that `begin` starts only once there is something to ask: for what is stored
 *  while it is typed, where the next change comes before the last one is through. */
export function asksIfNeeded(begin: () => Asker | null): Asker {
  let run: Asker | null = null;
  return {
    async ask(question) {
      run ??= begin();
      return run === null ? null : run.ask(question);
    },
    done() {
      run?.done();
      run = null;
    },
  };
}

/** `asker`, where the surface shows that it works on it (`working`): nothing does while a
 *  question is open, and the button the focus returns to must not say so. */
export function askedBetween(asker: Asker, working: (is: boolean) => void): Asker {
  return {
    ...asker,
    async ask(question) {
      working(false);
      const answer = await asker.ask(question);
      if (answer !== null) working(true);
      return answer;
    },
  };
}

type Outcome<T> = Exclude<Step<T>, { step: 'ask' } | { step: 'ready' }>;

/**
 * Start `start` until it is through: with every question answered by `asker`, it is
 * started again with one answer more, and with `go` once nothing is left to ask, `inSteps`
 * where it then takes long. `null` where a question was left without an answer: nothing
 * happened then.
 */
export async function through<T>(
  start: (answers: Answers, go: boolean, inSteps: boolean) => Promise<Step<T>>,
  asker: Asker,
): Promise<Outcome<T> | null> {
  const answers: Answers = {};
  let ahead: Ahead | null = null;
  try {
    for (;;) {
      const step: Step<T> = await start({ ...answers }, ahead !== null, ahead?.in_steps === true);
      if (step.step === 'ready') {
        ahead = step;
      } else if (step.step === 'ask') {
        const taken = await asker.ask(step);
        if (taken == null) return null;
        answers[step.id] = taken;
        ahead = step.then ?? null;
      } else {
        return step as Outcome<T>;
      }
      if (ahead) asker.done();
    }
  } finally {
    asker.done();
  }
}
