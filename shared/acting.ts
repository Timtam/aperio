// Doing something with the core: it asks what there is to ask, writes, and says what became
// of it. A frontend shows its questions and says its words.

import { writeFailedSaid } from './errors';
import type { Outcome } from './generated/Outcome';
import type { Said } from './generated/Said';
import type { Stands } from './generated/Stands';
import { say } from './say';
import { type Asker, type Step, through } from './steps';

export type { Outcome, Stands };

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** What became of something you did. */
export interface Became<T extends Outcome = Outcome> {
  /** In words; empty where there is nothing to say. */
  said: string;
  /** `nothing`: a form stays open to try again. `partly`: doing it again might make it
   *  twice, so a form only says it and closes. */
  stands: Stands;
  /** All that was answered, unless it was refused or never arrived. */
  answer: T | null;
}

/** What runs a call to its end; it never rejects. */
export interface Acting {
  /** One that asks nothing. */
  done<T extends Outcome>(call: Promise<T>): Promise<Became<T>>;
  /** One that may ask first; `null` where a question was left without an answer, so nothing
   *  happened. `inSteps`: it takes long now that it goes ahead. */
  asked<T extends Outcome>(
    call: (said: Said, inSteps: boolean) => Promise<Step<T>>,
    asker: Asker,
  ): Promise<Became<T> | null>;
}

/** Nothing is ever answered: for a call that is known to ask nothing. */
export const UNASKED: Asker = { ask: () => Promise.resolve(null), done: () => {} };

/** Its words are in `language`. `failedSaid` says why a call never arrived. */
export function acting(
  t: Translate,
  language: string,
  failedSaid = (err: unknown) => writeFailedSaid(err, t),
): Acting {
  const became = <T extends Outcome>(answer: T): Became<T> => ({
    said: say(answer.said, t, language),
    stands: answer.stands,
    answer,
  });
  const failed = (said: string) => ({ said, stands: 'nothing' as const, answer: null });
  return {
    async done(call) {
      try {
        return became(await call);
      } catch (err) {
        return failed(failedSaid(err));
      }
    },
    async asked(call, asker) {
      try {
        const step = await through(
          (answers, go, inSteps) => call({ answers, go }, inSteps),
          asker,
        );
        if (step === null) return null;
        return step.step === 'done' ? became(step) : failed(say(step.why, t, language));
      } catch (err) {
        return failed(failedSaid(err));
      }
    },
  };
}
