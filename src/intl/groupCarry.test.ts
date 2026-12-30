import { beforeEach, describe, expect, it } from 'vitest';

import {
  carryChange,
  installHost,
  type CarryFrontend,
  type ChangeCarried,
  type ChangeToCarry,
  type Question,
  type Step,
} from '@aperio/shared';

import i18n from '../i18n';
import { hostThat } from '@aperio/shared/testing/host';
import { words } from '@aperio/shared/testing/removals';
import { CARRY, COPIES_FOLLOW } from '@aperio/shared/testing/saving';
import { question } from '@aperio/shared/testing/taskActions';

// Taking the other copies of an appointment along: who is asked when, and what goes back to
// the core. What it decides, writes and says is tested there (`host_core::event_carry`).

const de = i18n.getFixedT('de');
const AGAIN = question('again', 'Noch einmal?', 'yes', '„Privat“ konnte nicht geändert werden.');
const REST = { ...CARRY, made: [{}] } as unknown as ChangeToCarry;

/** What the host is asked, and what happens around it, in order. */
let log: unknown[] = [];
const hear = (what: unknown) => void log.push(what);
beforeEach(() => {
  log = [];
});

const done = (text: string, more: Partial<ChangeCarried> = {}): Step<ChangeCarried> => ({
  step: 'done',
  said: words(text),
  next: null,
  rest: null,
  ...more,
});

/** Carries, with one step of `steps` after the other, and `choices` for the questions. */
function carries(steps: (Step<ChangeCarried> | Error)[], choices: (string | null)[]) {
  installHost(
    hostThat({
      carry_change: ({ change, said }) => {
        hear({ whole: change.made.length === 0, ...said });
        const step = steps.shift()!;
        if (step instanceof Error) throw step;
        return step;
      },
    }),
  );
  const frontend: CarryFrontend = {
    asker: {
      ask: async (asked: Question) => {
        hear(`asks ${asked.id}`);
        return choices.shift()!;
      },
      done: () => {},
    },
    wait: async (inSteps, write) => {
      hear(inSteps ? 'waits long' : 'waits');
      return write();
    },
    begins: () => hear('begins'),
  };
  return carryChange(CARRY, de, 'de', frontend);
}

describe('carryChange', () => {
  it('asks once, writes, and gives back what to announce', async () => {
    const asks: Step<ChangeCarried> = { step: 'ask', ...COPIES_FOLLOW, then: { in_steps: true } };
    expect(await carries([asks, done('Geändert.')], ['yes'])).toBe('Geändert.');
    expect(log).toEqual([
      { whole: true, answers: {}, go: false },
      'asks carry',
      'begins',
      'waits long',
      { whole: true, answers: { carry: 'yes' }, go: true },
    ]);
  });

  it('writes nothing where you leave the others as they are', async () => {
    expect(await carries([{ step: 'ask', ...COPIES_FOLLOW }], [null])).toBe('');
    expect(log).toEqual([{ whole: true, answers: {}, go: false }, 'asks carry']);
  });

  it('is silent where no other copy would change', async () => {
    expect(await carries([done('')], [])).toBe('');
    expect(log).toEqual([{ whole: true, answers: {}, go: false }]);
  });

  it('goes on with what is left, and your answer about it', async () => {
    const steps = [done('', { next: AGAIN, rest: REST }), done('Jetzt auch in „Privat“.')];
    expect(await carries(steps, ['yes'])).toBe('Jetzt auch in „Privat“.');
    expect(log).toEqual([
      { whole: true, answers: {}, go: false },
      'asks again',
      'begins',
      { whole: false, answers: { again: 'yes' }, go: false },
    ]);
  });

  it('goes on without an answer too: the core has to put away what is left', async () => {
    const steps = [done('', { next: AGAIN, rest: REST }), done('')];
    expect(await carries(steps, [null])).toBe('');
    expect(log).toEqual([
      { whole: true, answers: {}, go: false },
      'asks again',
      { whole: false, answers: {}, go: false },
    ]);
  });

  it('stops after what is only there to be read', async () => {
    const steps = [done('', { next: { ...AGAIN, choices: [] } })];
    expect(await carries(steps, [null])).toBe('');
    expect(log).toHaveLength(2);
  });

  it('says a call that failed as a whole', async () => {
    const said = await carries([new Error('database is locked')], []);
    expect(said).toContain('database is locked');
  });
});
