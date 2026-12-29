// Letting the other copies of an appointment follow a change of one of them
// (`host_core::event_carry`). The core decides what each of them gets, asks, writes, and says
// what became of it.

import { writeErrorMessage } from './errors';
import type { Waits } from './eventActions';
import type { ChangeCarried } from './generated/ChangeCarried';
import type { ChangeToCarry } from './generated/ChangeToCarry';
import { hostCall } from './hostCall';
import { say } from './say';
import { type Answers, type Asker, through } from './steps';

type Translate = (key: string, values?: Record<string, unknown>) => string;

export type { ChangeCarried, ChangeToCarry };

/** How a frontend carries a change. */
export interface CarryFrontend {
  asker: Asker;
  /** Shows that it waits while the copies are written. */
  wait: Waits<ChangeCarried>['write'];
  /** Something is written now. */
  begins(): void;
}

/**
 * Ask whether the other copies follow `change`, and let them. Resolves with what is left to
 * announce once nothing is asked any more; empty where you left them as they are.
 *
 * Some may fail, or lose something by it: then it asks again, of those alone.
 */
export async function carryChange(
  change: ChangeToCarry,
  t: Translate,
  language: string,
  { asker, wait, begins }: CarryFrontend,
): Promise<string> {
  let left: ChangeToCarry | null = change;
  let given: Answers = {};
  try {
    while (left !== null) {
      const carrying: ChangeToCarry = left;
      const before = given;
      const step = await through<ChangeCarried>((answers, go, inSteps) => {
        const said = { answers: { ...before, ...answers }, go };
        const call = () => hostCall('carry_change', { change: carrying, said });
        // What failed is tried again as soon as you say so.
        if (go || Object.keys(before).length > 0) begins();
        return go ? wait(inSteps, call) : call();
      }, asker);
      if (step === null) return '';
      if (step.step === 'refused') return say(step.why, t, language);
      const next = step.next ?? null;
      if (next === null) return say(step.said, t, language);
      const taken = await asker.ask(next);
      asker.done();
      given = taken === null ? {} : { [next.id]: taken };
      left = step.rest ?? null;
    }
    return '';
  } catch (err) {
    return writeErrorMessage(err, t);
  }
}
